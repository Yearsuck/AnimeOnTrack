// Drives the sandboxed app on Linux through WebKitGTK's inspector server (what cdp.mjs is for WebView2).
//
// Usage: node tools/sandbox/webkit.mjs targets
//        node tools/sandbox/webkit.mjs eval "<js expression>" [timeoutMs]          (awaits promises)
//        node tools/sandbox/webkit.mjs invoke <command> '<json args>' [timeoutMs]
//        node tools/sandbox/webkit.mjs shot <file.png>                             (the visible viewport)
//
// TARGET=<regex> picks another window by its URL (the episode viewer: TARGET=tioanime).
// Port: CDP_PORT (default 9222). Needs Node >= 22. Exit codes as cdp.mjs: 1 threw, 2 no app, 3 timeout.
import { writeFileSync } from 'node:fs';

const PORT = process.env.CDP_PORT || 9222;
const [, , mode, a, b, c] = process.argv;
if (!['targets', 'eval', 'invoke', 'shot'].includes(mode) || (mode !== 'targets' && !a)) {
  console.error('usage: webkit.mjs targets | eval "<js>" [ms] | invoke <command> \'<json>\' [ms] | shot <file.png>');
  process.exit(1);
}
let html;
try {
  html = await (await fetch(`http://127.0.0.1:${PORT}/`)).text();
} catch {
  console.error(`Nothing is listening on 127.0.0.1:${PORT}. Start the sandbox first.`);
  process.exit(2);
}
const targets = [...html.matchAll(/<div class="targetname">(.*?)<\/div><div class="targeturl">(.*?)<\/div>[\s\S]*?(socket\/[^'"&?]+)/g)]
  .map(([, title, url, socket]) => ({ title, url, socket }));
if (mode === 'targets') {
  for (const t of targets) console.log(t.url, t.title, t.socket);
  if (!targets.length) console.log(html.slice(0, 3000));
  process.exit(0);
}
const wanted = process.env.TARGET ? new RegExp(process.env.TARGET) : /localhost:\d+|tauri:|tauri\.localhost/;
const page = targets.find((t) => wanted.test(t.url));
if (!page) { console.error(`no page target matches ${wanted}`); process.exit(2); }

const ws = new WebSocket(`ws://127.0.0.1:${PORT}/${page.socket}`);
let inner = 0;
let outer = 0;
const waiting = new Map();
let ready;
const targetId = new Promise((resolve) => { ready = resolve; });
ws.onmessage = (m) => {
  const msg = JSON.parse(m.data);
  // The page sits behind a "Target" wrapper: its messages travel as strings.
  if (msg.method === 'Target.targetCreated' && msg.params.targetInfo.type === 'page') ready(msg.params.targetInfo.targetId);
  if (msg.method !== 'Target.dispatchMessageFromTarget') return;
  const reply = JSON.parse(msg.params.message);
  waiting.get(reply.id)?.(reply);
  waiting.delete(reply.id);
};
await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = reject; });
const send = async (method, params) => {
  const target = await targetId;
  return new Promise((resolve) => {
    const id = ++inner;
    waiting.set(id, resolve);
    ws.send(JSON.stringify({ id: ++outer, method: 'Target.sendMessageToTarget', params: { targetId: target, message: JSON.stringify({ id, method, params }) } }));
  });
};

const timeout = Number((mode === 'invoke' ? c : b) || 60000);
setTimeout(() => { console.log(`TIMEOUT after ${timeout}ms`); process.exit(3); }, timeout);
const t0 = Date.now();

if (mode === 'shot') {
  const size = await send('Runtime.evaluate', { expression: '[innerWidth, innerHeight]', returnByValue: true });
  const [width, height] = size.result.result.value;
  const shot = await send('Page.snapshotRect', { x: 0, y: 0, width, height, coordinateSystem: 'Viewport' });
  if (!shot.result?.dataURL) { console.error(JSON.stringify(shot)); process.exit(1); }
  writeFileSync(a, Buffer.from(shot.result.dataURL.split(',')[1], 'base64'));
  console.log(`${a} ${width}x${height}`);
  process.exit(0);
}
const code = mode === 'eval' ? a : `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(a)}, ${JSON.stringify(JSON.parse(b || '{}'))})`;
// WebKit's evaluate does not await: the settled value is parked on `window` and polled.
const slot = `__sandbox_${Date.now()}`;
const started = await send('Runtime.evaluate', {
  expression: `(async () => (${code}))().then((v) => { window.${slot} = { v: v === undefined ? null : v }; }, (e) => { window.${slot} = { e: String(e?.stack ?? e?.message ?? e) }; }), 0`,
  returnByValue: true,
});
if (started.result?.wasThrown || started.error) { console.log(JSON.stringify(started.result?.result?.description ?? started.error)); process.exit(1); }
for (;;) {
  const reply = await send('Runtime.evaluate', { expression: `JSON.stringify(window.${slot}) ?? ''`, returnByValue: true });
  const text = reply.result?.result?.value;
  if (text) {
    await send('Runtime.evaluate', { expression: `delete window.${slot}`, returnByValue: true });
    const out = JSON.parse(text);
    console.log(`done in ${Date.now() - t0}ms`);
    console.log(out.e !== undefined ? out.e : JSON.stringify(out.v, null, 1)?.slice(0, Number(process.env.MAX || 3000)));
    process.exit(out.e !== undefined ? 1 : 0);
  }
  await new Promise((resolve) => setTimeout(resolve, 25));
}
