// End-to-end tests: the packaged app, with real windows, videos, clicks and keys. Linux only.
//
//   npm run test:e2e              build the app (minutes the first time) and test it
//   npm run test:e2e -- --no-build    the binary there is
//   npm run test:e2e -- --keep        leave the data of the run to look at it
//
// Needs Xvfb, xdotool and ffmpeg. Everything is made up and in a temporary home, without network: it never reads or
// writes the library of whoever runs it.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { App, IDENTIFIER, sleep, until } from './app.mjs';
import { ALPHA, BETA, CREDITS, DELTA, LENGTH, OPENING, fill, makeVideo } from './fixture.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const args = new Set(process.argv.slice(2));
if (process.platform !== 'linux') { console.error('Linux only.'); process.exit(1); }
for (const tool of ['Xvfb', 'xdotool', 'ffmpeg']) {
  if (spawnSync('which', [tool]).status !== 0) { console.error(`${tool} is not installed.`); process.exit(1); }
}
const target = join(root, 'src-tauri/target-sandbox');
const binary = join(target, 'debug/aot-scaffold');
if (!args.has('--no-build')) {
  const show = { cwd: root, stdio: 'inherit' };
  execFileSync('npm', ['run', 'build'], show);
  // The packaged page (tauri://localhost), which is not the one of `tauri dev`: videos and trailers differ.
  execFileSync('cargo', ['build', '--manifest-path', 'src-tauri/Cargo.toml', '--features', 'tauri/custom-protocol'], {
    ...show, env: { ...process.env, TAURI_CONFIG: JSON.stringify({ identifier: IDENTIFIER }), CARGO_TARGET_DIR: target },
  });
}

const work = mkdtempSync(join(tmpdir(), 'aot-e2e-'));
const app = new App({ binary, home: join(work, 'a'), port: 9331, display: ':131' });
const other = new App({ binary, home: join(work, 'b'), port: 9332, display: ':132' });
const screens = new App({ binary, home: join(work, 'c'), port: 9333, display: ':133' });
const desk = new App({ binary, home: join(work, 'd'), port: 9334, display: ':134' });
const laptop = new App({ binary, home: join(work, 'e'), port: 9335, display: ':135' });
const results = [];
async function test(name, body) {
  const from = Date.now();
  try {
    await body();
    results.push([name, null]);
    console.log(`  ok    ${name} (${((Date.now() - from) / 1000).toFixed(1)} s)`);
  } catch (e) {
    results.push([name, e]);
    console.log(`  FAIL  ${name}\n        ${String(e.message).replaceAll('\n', '\n        ')}`);
  }
}

// --- What the tests look at.
const settle = (a, lang = 'en') => a.js('main', `(() => {
  for (const [k, v] of Object.entries({ 'aot.lang': ${JSON.stringify(lang)}, 'aot.tutorial.seen': '1', 'aot.tutorial.manga.seen': '1', 'aot.autoUpdateCheck': 'false' })) localStorage.setItem(k, v);
  setTimeout(() => location.reload(), 50);
})()`).then(() => sleep(900));
const pending = () => app.js('main', "[...document.querySelectorAll('.split-main[data-ep]')].map((b) => Number(b.dataset.ep))");
const player = () => app.js('player', `(() => {
  const v = document.querySelector('.pl-video'), text = (s) => document.querySelector(s)?.innerText.trim() ?? null;
  return { t: v?.currentTime, d: v?.duration, paused: v?.paused, rate: v?.playbackRate, volume: v?.volume, muted: v?.muted,
    id: Number(new URLSearchParams(location.search).get('id')), title: text('.pl-title'), number: text('.pl-number'),
    skip: text('.pl-skip'), end: text('.pl-end'), counting: !!document.querySelector('.pl-end.counting'), marks: document.querySelectorAll('.pl-mark').length, broken: text('.pl-broken') };
})()`);
const playing = (id) => until(`episode ${id} playing`, async () => { const p = await player(); return p.id === id && p.t > 0.3 && !p.paused && p; }, 25_000);
const at = (t) => app.js('player', `document.querySelector('.pl-video').currentTime = ${t}`);
const hasPlayer = async () => (await app.windows()).some((w) => w.includes('player.html'));
const closePlayer = async () => {
  if (await hasPlayer()) await app.js('player', '(setTimeout(() => window.__TAURI__.window.getCurrentWindow().close(), 30), 1)');
  await until('the player closed', async () => !(await hasPlayer()));
};
const open = (id) => app.invoke('open_player', { episodeId: id, replaces: null }).then(() => playing(id));
const seen = (id) => app.query('SELECT seen FROM episodes WHERE id = ?', id)[0].seen === 1;
const file = (series, id, kind = 'mp4') => existsSync(join(app.data, 'downloads', String(series), `${id}.${kind}`));
const settings = async (change) => {
  const { ads_blocked, ...now } = await app.invoke('get_player_settings');
  await app.invoke('set_player_settings', { ...now, ...change });
};
const question = () => app.js('main', "document.querySelector('.finished')?.innerText ?? null");

console.log('Making the videos and the first start...');
const video = join(work, 'video.mp4');
let failed = true;
try {
  makeVideo(video);
  // The app makes its own database; the shows go in once it is closed.
  await app.start();
  await app.stop();
  fill(app, video);
  await screens.start();
  await screens.stop();
  fill(screens, video);
  await app.start();
  await settle(app);

  // The screens on an app of their own, while the player is tested on the other.
  const alongside = (async () => {
    await screens.start();
    await settle(screens);
    await test('no screen changes with it', async () => {
      const reads = [['list_pending', { sort: null }], ['pending_count'], ['list_library'], ['list_airing'], ['list_airing_season'],
        ['list_backlog', { status: 'want' }], ['get_watch_summary'], ['get_genre_stats']];
      const all = async () => { const out = {}; for (const [name, a] of reads) out[name] = JSON.stringify(await screens.invoke(name, a)); return out; };
      const before = await all();
      for (const siteId of ['jkanime', 'monoschinos', 'animeytx', 'gogoanime', 'tioanime']) {
        await screens.invoke('set_active_site', { siteId });
        const now = await all();
        for (const name in before) assert.equal(now[name], before[name], `${name} changed with ${siteId}`);
      }
    });
    await test('but it is the first one where an episode opens', async () => {
      await screens.invoke('set_active_site', { siteId: 'jkanime' });
      const sources = await screens.invoke('episode_sources', { episodeId: ALPHA[0] });
      assert.deepEqual(sources.map((s) => s.site_id), ['jkanime', 'tioanime']);
      await screens.invoke('set_active_site', { siteId: 'tioanime' });
      assert.equal((await screens.invoke('episode_sources', { episodeId: ALPHA[0] }))[0].site_id, 'tioanime');
    });

    await test('every screen opens in the three languages, for anime and manga', async () => {
      for (const lang of ['es', 'ca', 'en']) {
        await settle(screens, lang);
        await until('the tabs', () => screens.js('main', "document.querySelectorAll('.tabs > .tab').length > 3"));
        const bad = await screens.js('main', `(async () => {
          const wait = (ms) => new Promise((r) => setTimeout(r, ms)), out = [];
          window.addEventListener('error', (e) => out.push('error: ' + e.message));
          window.addEventListener('unhandledrejection', (e) => out.push('rejected: ' + e.reason));
          const modes = [...document.querySelectorAll('.topbar button')].filter((b) => /^(Anime|Manga)$/.test(b.textContent));
          for (const mode of [modes[1], modes[0]]) {
            mode?.click();
            await wait(350);
            const n = document.querySelectorAll('.tabs > .tab').length;
            for (let i = 0; i < n; i++) {
              const tab = document.querySelectorAll('.tabs > .tab')[i];
              tab.click();
              await wait(450);
              const where = mode?.textContent + ' ' + tab.textContent;
              if (document.querySelector('.error-card')) out.push(where + ': broken');
              const text = document.querySelector('#root').innerText;
              if (text.length < 80) out.push(where + ': empty');
              const key = text.match(/\\b(nav|common|player|watch|pending|settings|library|download|catalog|stats)\\.[a-z][A-Za-z]+\\b/);
              if (key) out.push(where + ': ' + key[0]);
            }
          }
          document.querySelector('.tabs > .tab').click();
          return out;
        })()`);
        assert.deepEqual(bad, [], lang);
      }
    });
  })();
  alongside.catch(() => {});

  // Two computers of the same person, on the same network.
  const pairing = (async () => {
    const both = [desk, laptop];
    await Promise.all(both.map(async (a) => {
      await a.start();
      await a.stop();
      fill(a, video);
      await a.start();
      await settle(a);
      await a.js('main', "localStorage.setItem('aot.settings.tab', 'data')");
    }));
    const seen = (a) => a.query('SELECT id FROM episodes WHERE seen = 1 ORDER BY id').map((r) => r.id);
    const has = (a, ...ids) => ids.every((id) => seen(a).includes(id));
    const press = (a, words) => a.js('main', `(() => {
      const b = [...document.querySelectorAll('.settings-panel button')].find((b) => b.textContent.trim() === ${JSON.stringify(words)} && !b.disabled);
      b?.setAttribute('data-e2e', ${JSON.stringify(words)});
      return !!b;
    })()`);
    const click = async (a, words) => {
      await until(`the button ${words}`, () => press(a, words));
      await a.click('main', `[data-e2e="${words}"]`);
    };
    const panel = (a) => a.js('main', "document.querySelector('.pair-panel')?.innerText ?? ''");
    const type = async (a, code) => {
      await a.click('main', '.pair-code-input');
      await a.key('ctrl+a');
      await a.xdo('type', '--delay', '40', code);
      await click(a, 'Connect');
    };

    await test('a code joins two computers, and each gets what the other had', async () => {
      await desk.invoke('set_seen_cascade', { seriesId: 1, number: '2', seen: true });
      await laptop.invoke('set_seen_cascade', { seriesId: 2, number: '1', seen: true });
      for (const a of both) {
        await a.click('main', '.tabs > .tab:last-child');
        await click(a, 'With a code');
      }
      await click(desk, 'Show a code');
      const code = await until('the code', () => desk.js('main', "document.querySelector('.pair-code')?.textContent.replace(/\\D/g, '')"));
      assert.match(code, /^\d{6}$/);
      await click(laptop, 'Type a code');
      await type(laptop, code === '000000' ? '111111' : '000000');
      await until('the wrong code to be refused', async () => (await panel(laptop)).includes('That is not the code'));
      await type(laptop, code);
      for (const a of both) {
        await until('both connected', async () => (await panel(a)).includes('Connected'), 20_000);
        await until('what the other had', () => has(a, ALPHA[0], ALPHA[1], BETA[0]), 20_000);
      }
    });
    await test('what is marked on either arrives by itself', async () => {
      await desk.invoke('set_seen_cascade', { seriesId: 1, number: '3', seen: true });
      await until('the mark of the host', () => has(laptop, ALPHA[2]), 65_000);
      await laptop.invoke('set_seen_cascade', { seriesId: 2, number: '2', seen: true });
      await until('the mark of the client', () => has(desk, BETA[1]), 45_000);
    });
    await test('after closing both they are still joined; taken off on one, the other knows', async () => {
      await Promise.all(both.map((a) => a.stop()));
      await laptop.start();
      // The other one is off: nothing to complain about.
      await assert.rejects(laptop.invoke('sync_now'), /pair:offline/);
      assert.equal((await laptop.invoke('sync_status')).last_error, null);
      await desk.start();
      await laptop.invoke('sync_now');
      const [host] = (await laptop.invoke('pair_status')).devices;
      await laptop.invoke('pair_remove', { id: host.id });
      await until('the host to forget it', async () => (await desk.invoke('pair_status')).role === 'none');
      assert.equal((await desk.invoke('sync_status')).transport, 'off');
      assert.ok(has(laptop, ALPHA[2], BETA[1]) && has(desk, ALPHA[2], BETA[1]), 'each keeps what it had');
    });
  })();
  pairing.catch(() => {});


  await test('shows each pending episode once, named as in the catalogue', async () => {
    await until('the list', async () => (await pending()).length >= 9);
    assert.deepEqual((await pending()).sort(), [...ALPHA, ...BETA, 301, ...DELTA].sort());
    const titles = await app.js('main', "[...document.querySelectorAll('.pending-title')].map((x) => x.textContent)");
    assert.deepEqual(titles.sort(), ['Alpha of the Catalogue', 'Beta of the Catalogue', 'Delta of the Catalogue', 'Gamma of the Catalogue']);
    assert.equal(await app.invoke('pending_count'), 9);
  });
  await test('"Download all" counts only what is not on disk', async () => {
    const text = await app.js('main', "[...document.querySelectorAll('button')].map((b) => b.textContent).find((x) => /download all/i.test(x))");
    assert.match(text, /\(3\)/);
  });
  await test('a downloaded tile says so without words', async () => {
    const tiles = await app.js('main', "[...document.querySelectorAll('.dl-tile')].map((x) => [x.className, x.textContent, x.title])");
    assert.equal(tiles.length, 6);
    for (const [look, text, title] of tiles) {
      assert.match(look, /downloaded/);
      assert.equal(text, '');
      assert.ok(title);
    }
  });

  await test('Watch on a downloaded episode plays it in the app', async () => {
    await app.click('main', `[data-ep="${ALPHA[0]}"]`);
    const p = await playing(ALPHA[0]);
    assert.equal(p.title, 'Alpha of the Catalogue');
    assert.match(p.number, /1/);
    assert.ok(Math.abs(p.d - LENGTH) < 1);
  });
  await test('marks the opening and the credits, and skips the opening with a click', async () => {
    await until('the marks', async () => (await player()).marks === 2);
    await at(OPENING[0] + 5);
    await until('the button', async () => /Skip intro/.test((await player()).skip ?? ''));
    await app.click('player', '.pl-skip');
    const p = await until('the jump', async () => { const p = await player(); return p.t >= OPENING[1] - 0.5 && p; });
    assert.ok(p.t < OPENING[1] + 5, `at ${p.t}`);
  });
  await test('S skips too', async () => {
    await at(OPENING[0] + 5);
    await until('the button', async () => (await player()).skip);
    await app.key('s');
    await until('the jump', async () => (await player()).t >= OPENING[1] - 0.5);
  });
  await test('the timeline: a picture under the pointer, and a click goes there', async () => {
    await app.click('player', '.pl-line', { across: 0.5, press: false });
    await until('the picture', () => app.js('player', "document.querySelector('.pl-preview video.ready')?.currentTime > 190"), 15_000);
    await app.click('player', '.pl-line', { across: 0.5 });
    const p = await until('half of it', async () => { const p = await player(); return p.t > 195 && p; });
    assert.ok(p.t < 210, `at ${p.t}`);
  });
  await test('the keys: pause, go on, forward, volume, mute and speed', async () => {
    await app.key('space');
    const stopped = await until('the pause', async () => { const p = await player(); return p.paused && p; });
    await app.key('Right');
    await until('5 seconds more', async () => { const p = await player(); return Math.abs(p.t - stopped.t - 5) < 0.6 && p.paused; });
    await app.key('5');
    await until('the half', async () => Math.abs((await player()).t - LENGTH / 2) < 1);
    await app.key('Down');
    await until('less volume', async () => (await player()).volume < 0.97);
    await app.key('m');
    await until('no sound', async () => (await player()).muted);
    await app.key('m', 'plus', 'k');
    const p = await until('playing faster', async () => { const p = await player(); return !p.paused && p; });
    assert.equal(p.rate, 1.25);
    assert.equal(p.muted, false);
    await app.key('minus');
  });
  await test('leaves the controls out of the way while it plays', async () => {
    await app.xdo('mousemove', 700, 400);
    await until('hidden', () => app.js('player', "getComputedStyle(document.querySelector('.pl-controls')).opacity === '0'"), 8000);
    await app.xdo('mousemove', 720, 420);
    await until('back', () => app.js('player', "getComputedStyle(document.querySelector('.pl-controls')).opacity === '1'"));
    assert.equal(await app.js('player', 'document.getAnimations().length'), 0, 'something is still moving');
  });
  await test('closed halfway, goes on from there through "Continue watching"', async () => {
    await at(220);
    await sleep(1500);
    await closePlayer();
    await app.js('main', "window.dispatchEvent(new Event('focus'))");
    await app.click('main', '.continue-card');
    const p = await playing(ALPHA[0]);
    assert.ok(p.t >= 214 && p.t < 224, `at ${p.t}`);
  });
  await test('started again and closed, does not go back to where it was before', async () => {
    await app.key('0');
    await until('the start', async () => (await player()).t < 5);
    await sleep(1000);
    await closePlayer();
    const p = await open(ALPHA[0]);
    assert.ok(p.t < 10, `at ${p.t}`);
  });
  await test('closed at the end without an answer, asks in the main window', async () => {
    await at(CREDITS + 3);
    await until('the question over the video', async () => /Next episode/.test((await player()).end ?? ''));
    assert.equal(await question(), null, 'not twice at once');
    await closePlayer();
    assert.match(await until('the question', question), /episode 1/);
    await app.js('main', "[...document.querySelectorAll('.finished button')].at(-1).click()");
    await until('the question gone', async () => !(await question()));
    assert.equal(seen(ALPHA[0]), false, '"Not yet" marked it');
  });
  await test('skips by itself, and that can be undone', async () => {
    await settings({ skip: 'auto' });
    await open(ALPHA[0]);
    await until('the marks', async () => (await player()).marks === 2);
    await at(OPENING[0] - 1);
    await until('the jump', async () => (await player()).t >= OPENING[1] - 0.5);
    await app.click('player', '.pl-skip');
    const p = await until('back in the opening', async () => { const p = await player(); return p.t < OPENING[1] - 10 && p; });
    await sleep(1500);
    assert.ok((await player()).t < p.t + 5, 'it skipped again');
    await settings({ skip: 'button' });
  });
  // A watched file goes 15 s after the mark, once the Undo is gone.
  const DELETED = 30_000;
  await test('marked in the main window, its file waits until the player leaves it', async () => {
    await app.invoke('set_seen_cascade', { seriesId: 1, number: '1', seen: true, fromPending: true });
    assert.equal(seen(ALPHA[0]), true);
    assert.equal(file(1, ALPHA[0]), true, 'deleted while it plays');
    await at(300);
    await until('still playing', async () => { const p = await player(); return p.t > 301 && !p.broken; });
    await sleep(17_000);
    assert.equal(file(1, ALPHA[0]), true, 'deleted while it plays');
    // Unmarked again: it has to stay for good.
    await app.invoke('set_seen_cascade', { seriesId: 1, number: '1', seen: false, fromPending: false });
    await closePlayer();
    await sleep(500);
    assert.equal(file(1, ALPHA[0]), true, 'deleted though it is not seen');
  });
  await test('"Next episode" marks it, deletes its file and goes on in the same window', async () => {
    await open(ALPHA[0]);
    await until('the marks', async () => (await player()).marks === 2);
    await at(CREDITS + 3);
    await until('the question', async () => (await player()).end);
    await app.click('player', '.pl-end-go');
    const p = await playing(ALPHA[1]);
    assert.match(p.number, /2/);
    assert.equal(seen(ALPHA[0]), true);
    await until('the file deleted', () => !file(1, ALPHA[0]), DELETED);
    assert.equal(file(1, ALPHA[1]), true);
    await until('Pending up to date', async () => !(await pending()).includes(ALPHA[0]));
    assert.equal(await question(), null);
  });
  await test('nobody has timed episode 2: one jump of 1:25', async () => {
    await at(20);
    await app.xdo('mousemove', 700, 400, 'sleep', '0.1', 'mousemove', 720, 410);
    await until('the jump', async () => /1:25/.test((await player()).skip ?? ''));
    await app.key('s');
    await until('ahead', async () => (await player()).t > 100);
    assert.equal((await player()).skip, null, 'offered twice');
  });
  await test('goes on by itself after the countdown, which a pause stops', async () => {
    await settings({ next: 'auto' });
    await closePlayer();
    await open(ALPHA[1]);
    await at(LENGTH - 6.5);
    await until('the count', async () => (await player()).counting);
    await app.key('k');
    await until('no count', async () => { const p = await player(); return p.paused && p.end && !p.counting; });
    await closePlayer();
    await app.js('main', "[...document.querySelectorAll('.finished button')].at(-1)?.click()");
    await open(ALPHA[1]);
    await at(LENGTH - 6.5);
    await until('episode 3', async () => (await player()).id === ALPHA[2], 20_000);
    await playing(ALPHA[2]);
    assert.equal(seen(ALPHA[1]), true);
    await settings({ next: 'button' });
  });
  await test('a .ts plays, moves and, at 1.5x, goes on by itself once it is over', async () => {
    await settings({ next: 'auto' });
    await closePlayer();
    const first = await open(DELTA[0]);
    assert.ok(Math.abs(first.d - LENGTH) < 2, `lasts ${first.d}`);
    await at(200);
    await until('the middle', async () => { const p = await player(); return p.t > 201 && p.t < 215 && !p.broken; });
    await app.key('plus', 'plus');
    await until('1.5x', async () => (await player()).rate === 1.5);
    // The video is over before the count is.
    await at(LENGTH - 8);
    await until('episode 2', async () => (await player()).id === DELTA[1], 25_000);
    const p = await playing(DELTA[1]);
    assert.equal(p.rate, 1.5);
    assert.equal(seen(DELTA[0]), true);
    await until('the file deleted', () => !file(5, DELTA[0], 'ts'), DELETED);
    assert.equal(file(5, DELTA[1]), true);
    await app.key('minus', 'minus');
    await until('1x', async () => (await player()).rate === 1);
    await settings({ next: 'button' });
    await closePlayer();
    await open(ALPHA[2]);
  });
  await test('the next one is not downloaded: opens its site in place of the player', async () => {
    await app.xdo('mousemove', 700, 400);
    await app.key('n');
    await until('the player closed', async () => !(await hasPlayer()), 15_000);
    const labels = await app.js('main', 'window.__TAURI__.window.getAllWindows().then((all) => all.map((w) => w.label))');
    assert.equal(labels.filter((l) => l.startsWith('viewer-')).length, 1, labels.join());
    assert.equal(seen(ALPHA[2]), false, 'going on is not having seen it');
    await app.stop();
    await app.start();
  });
  await test('a damaged file says so and offers the other ways', async () => {
    await app.invoke('open_player', { episodeId: BETA[0], replaces: null });
    const p = await until('the message', async () => { const p = await player(); return p.broken && p; }, 15_000);
    assert.match(p.broken, /computer's player/);
    assert.match(p.broken, /on the site/);
    await closePlayer();
  });
  await test('a missing file is an error, not an empty window', async () => {
    rmSync(join(app.data, 'downloads/2', `${BETA[0]}.mp4`));
    await assert.rejects(app.invoke('open_player', { episodeId: BETA[0], replaces: null }), /missing/);
    assert.equal(await hasPlayer(), false);
  });
  await test('serves only the video on screen, and nothing once closed', async () => {
    await open(ALPHA[2]);
    const url = await app.js('player', "document.querySelector('.pl-video').currentSrc");
    assert.match(url, /^http:\/\/127\.0\.0\.1:\d+\/[0-9a-f]{32}$/);
    const part = await fetch(url, { headers: { Range: 'bytes=4-7' } });
    assert.deepEqual([part.status, await part.text()], [206, 'ftyp']);
    assert.equal((await fetch(new URL('/', url))).status, 404);
    await closePlayer();
    assert.equal((await fetch(url)).status, 404);
  });

  await alongside;
  await pairing;
  await test('keeps everything after closing and opening it', async () => {
    const before = await app.invoke('list_pending', { sort: null });
    await app.stop();
    await app.start();
    assert.deepEqual(await app.invoke('list_pending', { sort: null }), before);
    assert.equal((await app.invoke('get_player_settings')).next, 'button');
  });
  await test('the JSON takes progress and dates to another computer', async () => {
    const { path } = await app.invoke('export_library', { format: 'json' });
    assert.ok(path.startsWith(work), path);
    await other.start();
    await other.stop();
    fill(other, video);
    // The other computer knows the shows and has seen nothing.
    await other.start();
    assert.equal(other.query('SELECT COUNT(*) AS n FROM episodes WHERE seen = 1')[0].n, 0);
    await other.invoke('import_library', { content: readFileSync(path, 'utf8') });
    const marks = (a) => a.query("SELECT number, substr(seen_at, 1, 10) AS day FROM episodes WHERE series_id = 1 AND seen = 1 ORDER BY id").map((x) => ({ ...x }));
    await until('the marks', () => marks(other).length === 2);
    assert.deepEqual(marks(other), marks(app));
    assert.ok(marks(app).every((m) => m.day));
  });
  await test('nothing panicked', () => {
    assert.equal(app.panics, '');
    assert.equal(other.panics, '');
    for (const a of [screens, desk, laptop]) assert.equal(a.panics, '');
  });
  failed = results.some(([, e]) => e);
} finally {
  await app.close();
  for (const a of [other, screens, desk, laptop]) if (a.xvfb) await a.close();
  if (args.has('--keep') || failed) {
    console.log(`Data of the run: ${work}`);
    if (existsSync(app.data)) console.log(`  ${readdirSync(app.data).join('  ')}`);
  } else rmSync(work, { recursive: true, force: true });
}
const bad = results.filter(([, e]) => e).length;
console.log(`\n${results.length - bad} passed, ${bad} failed`);
process.exit(failed ? 1 : 0);
