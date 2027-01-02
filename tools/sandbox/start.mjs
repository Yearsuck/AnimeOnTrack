// Run AnimeOnTrack against a COPY of your real data, isolated from the real app.
//
//   node tools/sandbox/start.mjs            # dev build (hot reload), reuse existing sandbox data
//   node tools/sandbox/start.mjs --fresh    # re-copy the real DB first (discards sandbox state)
//   node tools/sandbox/start.mjs --release  # optimised build, frontend embedded (what users run)
//   node tools/sandbox/start.mjs --no-port  # no debugging port: to use the app by hand (see README)
//   node tools/sandbox/start.mjs --headless # Linux: run on an off-screen Xvfb display
//   node tools/sandbox/start.mjs --empty    # brand-new install: no data copied, own identifier (--fresh wipes it again)
//
// Isolation comes from overriding the Tauri `identifier` (see `--config`): the data dir
// becomes %APPDATA%\com.animeontrack.sandbox and the WebView2 profile is separate too, so
// the real database, cookies and covers are never touched. The WebView2 remote debugging
// port (default 9222) lets tools/sandbox/cdp.mjs call commands and probe responsiveness.
//
// Requires Node >= 22.13 (built-in `node:sqlite` without a flag, with the `readOnly` option; used
// for a consistent read-only copy).
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { cpus, constants, homedir, setPriority } from 'node:os';
import { join } from 'node:path';
import { forgetDownloads, stripCloudSettings } from './sanitize.mjs';

const args = new Set(process.argv.slice(2));
// `--empty` is a first-run simulation with its own data dir, so it never clobbers the copied-data sandbox.
const EMPTY = args.has('--empty');
const SANDBOX_ID = EMPTY ? 'com.animeontrack.sandbox-empty' : 'com.animeontrack.sandbox';
const REAL_ID = 'com.animeontrack.app';
// Linux: `SANDBOX_NAME=a` keeps several sandboxes apart (own data home, Vite port and Xvfb display), so two
// worktrees can run at once. The data home is overridden, so WebKit's cookies and caches are separate too.
const LINUX = process.platform === 'linux';
const NAME = process.env.SANDBOX_NAME ?? '';
const VITE_PORT = process.env.VITE_PORT ?? '1420';
// The app runs once per identifier, which on Linux is held on the session bus: named sandboxes need their own.
const INSTANCE_ID = LINUX && NAME ? `${SANDBOX_ID}-${NAME}` : SANDBOX_ID;
const realHome = LINUX ? (process.env.XDG_DATA_HOME ?? join(homedir(), '.local', 'share')) : process.env.APPDATA;
if (!realHome) { console.error('APPDATA is not set.'); process.exit(1); }
const dataHome = LINUX ? join(realHome, `aot-sandbox${NAME && `-${NAME}`}`) : realHome;

const sandboxDir = join(dataHome, INSTANCE_ID);
const realDb = join(realHome, REAL_ID, 'animeontrack.sqlite');
const sandboxDb = join(sandboxDir, 'animeontrack.sqlite');

async function copyRealDbSanitised() {
  let DatabaseSync;
  try {
    ({ DatabaseSync } = await import('node:sqlite'));
  } catch {
    console.error('node:sqlite is unavailable (needs Node >= 22.13). Refusing to copy the DB without being able to strip the cloud-backup credentials.');
    process.exit(1);
  }
  mkdirSync(sandboxDir, { recursive: true });
  // `VACUUM INTO` writes a consistent snapshot even while the real app is running (a raw file
  // copy can catch a torn journal), and the real DB is opened read-only: never written.
  // Work on a partial file and only rename it into place once sanitised: if anything throws
  // midway, a half-sanitised DB must never be left at `sandboxDb` (the next run would see it
  // exists, skip the copy, and start the app with the Drive credentials still inside).
  const partial = `${sandboxDb}.partial`;
  rmSync(partial, { force: true });
  try {
    const real = new DatabaseSync(realDb, { readOnly: true });
    try { real.exec(`VACUUM INTO '${partial.replace(/'/g, "''")}'`); } finally { real.close(); }
    const copy = new DatabaseSync(partial);
    let removed;
    try {
      // Drops the Google Drive credentials/state so the sandbox can never back up over, or
      // restore from, the real cloud copy (see sanitize.mjs).
      removed = stripCloudSettings(copy);
      forgetDownloads(copy);
    } finally { copy.close(); }
    renameSync(partial, sandboxDb);
    console.log(`[sandbox] copied ${realDb} -> ${sandboxDb} (read-only snapshot; removed ${removed} cloud-backup setting(s))`);
  } catch (e) {
    rmSync(partial, { force: true });
    console.error(`[sandbox] could not create a sanitised copy: ${e.message}`);
    process.exit(1);
  }
}

if (args.has('--fresh') && existsSync(sandboxDir)) {
  try { rmSync(sandboxDir, { recursive: true, force: true }); }
  catch (e) { console.error(`Cannot reset ${sandboxDir} (${e.code}). Is the sandbox app still running? Close it first.`); process.exit(1); }
}
if (!EMPTY && !existsSync(sandboxDb)) {
  if (!existsSync(realDb)) { console.error(`No real DB at ${realDb} to copy.`); process.exit(1); }
  await copyRealDbSanitised();
}

// Passed as a file, not inline JSON: `spawn(..., { shell: true })` does not quote arguments, so
// cmd/npm.cmd on Windows would strip the double quotes of an inline JSON string.
mkdirSync(sandboxDir, { recursive: true });
// The app copies the pre-0.5.5 database over when the data dir has none (`migrate_legacy_app_data`),
// which would turn a first-run simulation into a populated one. An existing zero-byte file is a valid
// empty SQLite database and makes that migration skip.
if (EMPTY && !existsSync(sandboxDb)) writeFileSync(sandboxDb, '');
const configPath = join(sandboxDir, 'tauri-sandbox-config.json');
// Only the identifier is overridden: `$APPDATA` in the asset-protocol scope of tauri.conf.json already
// resolves to <Roaming>/<identifier>, so the sandbox's covers dir is covered by the very same scope.
writeFileSync(configPath, JSON.stringify({
  identifier: INSTANCE_ID,
  ...(VITE_PORT === '1420' ? {} : { build: { devUrl: `http://localhost:${VITE_PORT}`, beforeDevCommand: `npm run dev -- --port ${VITE_PORT}` } }),
}));

const port = process.env.CDP_PORT || '9222';
const NO_PORT = args.has('--no-port');
// NB: this variable REPLACES Tauri's own default WebView2 arguments instead of adding to
// them. Setting only the debugging port made the packaged (release) app's IPC stall
// forever (every command timed out while Rust sat idle) — a pure tooling artifact that
// looks exactly like an app hang. Always keep Tauri's defaults in front of the port.
const TAURI_DEFAULT_WEBVIEW2_ARGS = '--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection';
const WEBVIEW2_ARGS = NO_PORT ? TAURI_DEFAULT_WEBVIEW2_ARGS : `${TAURI_DEFAULT_WEBVIEW2_ARGS} --remote-debugging-port=${port}`;
const env = {
  ...process.env,
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: WEBVIEW2_ARGS,
  RUST_BACKTRACE: '1',
  // WebKitGTK's inspector server (debug builds only): tools/sandbox/webkit.mjs talks to it.
  ...(LINUX ? { XDG_DATA_HOME: dataHome, ...(NO_PORT ? {} : { WEBKIT_INSPECTOR_HTTP_SERVER: `127.0.0.1:${port}` }) } : {}),
  // rustc/cargo default to one job per logical core at normal priority: a release build then
  // pegs every core for ~1.5 min and freezes the whole PC. A third of the cores is plenty.
  CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? String(Math.max(2, Math.floor(cpus().length / 3))),
};
const quoted = `"${configPath}"`;
const tauriArgs = args.has('--release')
  ? ['run', 'tauri', 'build', '--', '--no-bundle', '--config', quoted]
  : ['run', 'tauri', 'dev', '--', '--config', quoted];

console.log(`[sandbox] data dir: ${sandboxDir}\n[sandbox] ${NO_PORT ? 'no debugging port' : `CDP: http://127.0.0.1:${port}  (node tools/sandbox/cdp.mjs targets)`}`);
if (args.has('--release')) {
  console.log('[sandbox] release build only compiles; then run src-tauri/target/release/aot-scaffold.exe with the same env:\n' +
    `          WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="${WEBVIEW2_ARGS}"\n` +
    '          WARNING: this overwrites target/release/aot-scaffold.exe with the SANDBOX identifier baked in;\n' +
    '          rebuild without --config before shipping or installing that binary.\n' +
    '          (use PowerShell Start-Process to detach it)');
}
// `--headless` (Linux): an off-screen display, so the sandbox never covers the desktop.
let xvfb = null;
if (LINUX && args.has('--headless')) {
  const display = process.env.SANDBOX_DISPLAY ?? ':99';
  xvfb = spawn('Xvfb', [display, '-screen', '0', '1440x900x24'], { stdio: 'ignore' });
  Object.assign(env, { DISPLAY: display, GDK_BACKEND: 'x11', WEBKIT_DISABLE_DMABUF_RENDERER: process.env.WEBKIT_DISABLE_DMABUF_RENDERER ?? '1' });
  delete env.WAYLAND_DISPLAY;
  // No sound either: nobody sees which window is playing. GStreamer falls back to a fake sink.
  Object.assign(env, {
    PULSE_SERVER: 'unix:/nonexistent',
    PIPEWIRE_REMOTE: '/nonexistent',
    GST_PLUGIN_FEATURE_RANK: 'pulsesink:NONE,pipewiresink:NONE,alsasink:NONE,openalsink:NONE',
  });
}
const child = spawn('npm', tauriArgs, { env, stdio: 'inherit', shell: true });
// Windows priority classes are inherited by processes spawned later, so setting it on npm
// is enough to keep cargo/rustc/vite from starving the desktop. (`tauri dev` also runs the
// app itself under this class, so measure latency/hangs with --release + a normally started exe.)
try { setPriority(child.pid, constants.priority.PRIORITY_BELOW_NORMAL); } catch { /* best effort */ }
// Forward Ctrl+C so the dev server / app are not orphaned (they would keep :9222 and the profile).
for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, () => child.kill(sig));
child.on('exit', (code) => { xvfb?.kill(); process.exit(code ?? 0); });
