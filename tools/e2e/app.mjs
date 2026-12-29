// Starts the packaged app on an off-screen display with a home of its own, and drives it: JS in its windows through
// WebKit's inspector (tools/sandbox/webkit.mjs), real clicks and keys through xdotool.
import { execFile, spawn } from 'node:child_process';
import { existsSync, mkdirSync, openSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DatabaseSync } from 'node:sqlite';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const client = join(root, 'tools/sandbox/webkit.mjs');
export const IDENTIFIER = 'com.animeontrack.sandbox';
export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const run = (file, args, env, timeout = 40_000) =>
  new Promise((resolve) => {
    execFile(file, args, { env: { ...process.env, ...env }, timeout, maxBuffer: 1 << 26 }, (error, stdout, stderr) =>
      resolve({ code: error ? (error.code ?? 1) : 0, stdout, stderr }));
  });

/** Polls until `look` answers something truthy; an error counts as "not yet". */
export async function until(what, look, ms = 10_000) {
  const end = Date.now() + ms;
  let last;
  for (;;) {
    try {
      last = await look();
      if (last) return last;
    } catch (e) {
      last = e.message;
    }
    if (Date.now() > end) throw new Error(`waited ${ms / 1000} s for ${what}; last seen: ${JSON.stringify(last)}`);
    await sleep(150);
  }
}

export class App {
  constructor({ binary, home, port, display }) {
    Object.assign(this, { binary, home, port, display });
    this.data = join(home, '.local/share', IDENTIFIER);
    this.database = join(this.data, 'animeontrack.sqlite');
  }

  async start() {
    mkdirSync(join(this.home, 'Downloads'), { recursive: true });
    if (!this.xvfb) {
      this.xvfb = spawn('Xvfb', [this.display, '-screen', '0', '1440x900x24'], { stdio: 'ignore' });
      await sleep(600);
    }
    const env = {
      ...process.env,
      HOME: this.home,
      XDG_DATA_HOME: join(this.home, '.local/share'),
      DISPLAY: this.display,
      GDK_BACKEND: 'x11',
      WEBKIT_DISABLE_DMABUF_RENDERER: '1',
      WEBKIT_INSPECTOR_HTTP_SERVER: `127.0.0.1:${this.port}`,
      // No sound (OpenAL too: without a sound server, opening it now and then hangs the page), no notifications on the desktop of whoever runs this.
      PULSE_SERVER: 'unix:/nonexistent',
      PIPEWIRE_REMOTE: '/nonexistent',
      GST_PLUGIN_FEATURE_RANK: 'pulsesink:NONE,pipewiresink:NONE,alsasink:NONE,openalsink:NONE',
      DBUS_SESSION_BUS_ADDRESS: 'unix:path=/nonexistent',
      // No network: the answers must not depend on what the sites say today.
      http_proxy: 'http://127.0.0.1:9', https_proxy: 'http://127.0.0.1:9', all_proxy: 'http://127.0.0.1:9',
      HTTP_PROXY: 'http://127.0.0.1:9', HTTPS_PROXY: 'http://127.0.0.1:9', ALL_PROXY: 'http://127.0.0.1:9',
      no_proxy: '127.0.0.1,localhost', NO_PROXY: '127.0.0.1,localhost',
      // Two paired copies find each other here, and not the app of whoever runs this.
      AOT_PAIR_PORT: process.env.AOT_PAIR_PORT ?? '47631',
    };
    delete env.WAYLAND_DISPLAY;
    // On GNOME WebKit asks the desktop for its proxy and ignores the ones above.
    delete env.XDG_CURRENT_DESKTOP;
    delete env.DESKTOP_SESSION;
    delete env.XDG_CONFIG_HOME;
    delete env.XDG_CACHE_HOME;
    const log = openSync(join(this.home, 'app.log'), 'a');
    this.process = spawn(this.binary, [], { env, stdio: ['ignore', log, log] });
    this.gone = new Promise((resolve) => this.process.once('exit', resolve));
    await until('the main window', async () => (await this.windows()).some((w) => w.startsWith('tauri://localhost/ ')), 30_000);
    await until('the page', () => this.js('main', "document.querySelector('#root').childElementCount > 0"), 15_000);
  }

  async stop() {
    this.process?.kill();
    await this.gone;
    this.process = null;
  }

  async close() {
    await this.stop();
    this.xvfb?.kill();
  }

  /** `<address> <title> <socket>` of each window. */
  async windows() {
    const { stdout } = await run('node', [client, 'targets'], { CDP_PORT: this.port });
    return stdout.split('\n').filter(Boolean);
  }

  /** Runs JS in a window (`main`, `player` or a piece of an address) and gives back its value. */
  async js(where, code) {
    const TARGET = where === 'main' ? '^tauri://localhost/$' : where === 'player' ? 'player\\.html' : where;
    const { code: exit, stdout, stderr } = await run('node', [client, 'eval', code, '30000'], { CDP_PORT: this.port, TARGET, MAX: '100000000' });
    const text = stdout.slice(stdout.indexOf('\n') + 1).trim();
    if (exit !== 0) throw new Error((text || stdout || stderr || `exit ${exit}`).slice(0, 600));
    return text ? JSON.parse(text) : undefined;
  }

  invoke(command, args = {}) {
    return this.js('main', `window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)})`);
  }

  xdo(...args) {
    return run('xdotool', args.map(String), { DISPLAY: this.display });
  }

  /** A real click in the middle of what `selector` finds, or at `across` (0..1) of its width. */
  async click(where, selector, { across = 0.5, press = true } = {}) {
    const [x, y] = await until(`${selector} on screen`, () => this.js(where, `(async () => {
      const el = document.querySelector(${JSON.stringify(selector)});
      if (!el) return null;
      el.scrollIntoViewIfNeeded?.();
      const r = el.getBoundingClientRect();
      if (!r.width) return null;
      const win = window.__TAURI__.window.getCurrentWindow();
      const at = await win.innerPosition(), k = await win.scaleFactor();
      return [Math.round(at.x / k + r.left + r.width * ${across}), Math.round(at.y / k + r.top + r.height / 2)];
    })()`));
    // Two moves: the first one may only enter the window.
    await this.xdo('mousemove', x - 3, y, 'sleep', '0.05', 'mousemove', x, y);
    if (press) await this.xdo('click', 1);
  }

  async key(...keys) {
    await this.xdo('key', '--delay', '60', ...keys);
  }

  query(sql, ...args) {
    const db = new DatabaseSync(this.database, { readOnly: true });
    try {
      return db.prepare(sql).all(...args);
    } finally {
      db.close();
    }
  }

  get panics() {
    const file = join(this.data, 'panic.log');
    return existsSync(file) ? readFileSync(file, 'utf8') : '';
  }
}
