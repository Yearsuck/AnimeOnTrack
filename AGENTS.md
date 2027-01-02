# AGENTS.md

Guidance for coding agents (Claude Code, Codex, agy...) working in this repository.

## What this is

AnimeOnTrack: a Windows and Linux desktop app (Tauri v2 + Rust backend + React/TS frontend) that tracks currently-airing anime scraped from pirate streaming sites. The user follows series; the app detects new episodes and shows them in a pending-to-watch list. Alongside the scraped-site tracking it keeps a full local mirror of the **AniList catalog (~22,000 titles)** for offline browsing, discovery (a swipe deck), and stats, plus optional **Google Drive backup**.

Public, **GPL-3.0-or-later** (`LICENSE`). First release is tagged `v0.1.0`.

Note on names: `productName`/window title/installer are "AnimeOnTrack", but the Cargo package (and the dev binary) is still `aot-scaffold`. The Tauri identifier was `com.ernes.aot-scaffold` until 0.5.5, when it became **`com.animeontrack.app`** (dropping the author's personal name ahead of publicising the repo). Because `app_data_dir()` is derived from the identifier, that move strands the old database — `lib.rs`'s `migrate_legacy_app_data` copies it across on first launch (a copy, never a move; see its doc comment). Windows treats the new identifier as a separate app, so the new build installs *alongside* the old one rather than upgrading it. The dev build and the installed release share the same database.

## Commands

Backend (run from repo root, `src-tauri` is the Cargo package):
```bash
cargo build  --manifest-path src-tauri/Cargo.toml                     # compile
cargo test   --manifest-path src-tauri/Cargo.toml                     # unit tests (models/db/diff/adapter/stats/backup/matching)
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings   # CI gates on this — keep it clean
```
The suite rebuilds in ~10 s after an edit (`[profile.test]` leaves our own crate unoptimised, `[profile.dev]` keeps line-level
debug info only) and runs in ~13 s. The sandbox overrides the Tauri config, which re-runs `build.rs`: give it its own
`CARGO_TARGET_DIR` (`src-tauri/target-sandbox`, ignored) or every switch between running and testing rebuilds the crate.
Rust unit tests are unlikely to hit Windows Application Control / Smart App Control blocking the freshly-built test binary (`os error 4551`, "Una directiva de Control de aplicaciones bloqueó este archivo") — this is a machine-level policy issue unrelated to the code; if it happens, verify via `cargo build` + manual app testing instead of fighting it.

Timings of the heavy reads, on a **copy** of a real database (never the live one; the test writes to it):
`AOT_PERF_DB=<copy> cargo test --release --manifest-path src-tauri/Cargo.toml --lib <name> -- --ignored --nocapture`
with `<name>` = `perf_hot_reads` (reads) or `perf_write_passes` (one pass of the startup writes). Run them one at a
time, each on its own fresh copy (`commands/perf_bench.rs`; `AOT_PERF_DUMP=<file>`, one file per test, writes the
outputs to compare two builds).

Frontend:
```bash
npx tsc --noEmit     # type-check only
npm run build        # tsc + vite build (production bundle to dist/)
node tools/check-css-tokens.mjs   # CI: no colour literals outside :root
node tools/arch-check.mjs          # CI: the layers of the Rust code
```

End to end (Linux; Xvfb, xdotool and ffmpeg):
```bash
npm run test:e2e                  # builds the packaged app and uses it: real windows, videos, clicks and keys (~1.5 min)
npm run test:e2e -- --no-build    # with the binary of the last time
```
`tools/e2e/` (`fixture.mjs` the made-up library, `app.mjs` the driver, `run.mjs` the tests). In a temporary home and without
network, so it neither depends on the sites nor touches anyone's data. Not in CI. Run it after touching the player, Pending,
the main site or the export. Windows opened in a test have no sound server: keep `openalsink` off with the others, or opening
its device hangs the page now and then.

Full app (dev, hot-reload):
```bash
npm run tauri dev
```
This starts Vite on :1420 and launches the Tauri window via `cargo run`. On Windows, kill any previous `aot-scaffold.exe` process before relaunching (Vite's port and the sqlite file can otherwise conflict).

Cargo requires `%USERPROFILE%\.cargo\bin` on `PATH` in a fresh shell (rustup toolchain: `stable-x86_64-pc-windows-msvc`).

The app's SQLite DB lives at `%APPDATA%\com.animeontrack.app\animeontrack.sqlite` (pre-0.5.5 installs: `%APPDATA%\com.ernes.aot-scaffold\`) — useful to inspect directly with `sqlite3` when debugging state (mirrors list, cover_url values, followed flags, catalog rows) without going through the UI.

### Debug sandbox (reproduce bugs without touching your data)

`node tools/sandbox/start.mjs [--fresh|--release|--no-port]` runs the app on a **copy** of the real DB under a separate Tauri identifier (own data dir and WebView2 profile), with the WebView2 remote-debugging port open (Windows Defender can kill the app for it without a word: `--no-port` leaves it out); `tools/sandbox/cdp.mjs` then calls any Tauri command, evals JS, or probes whether the UI/IPC is responsive. See `tools/sandbox/README.md` — notably, `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` *replaces* Tauri's default WebView2 args, and omitting them makes the release app's IPC stall (a tooling artifact that looks like a real hang). A Windows *application hang* (event 1002) never writes `panic.log`; debug it with `cdb -pv -p <pid> -c "~*kn 28; q"` and local symbols.

### CI/CD (GitHub Actions)

- **`.github/workflows/ci.yml`** — on every PR to `main`/`develop` and push to `develop` (not when only `.md` files change; a push to `main` is skipped because it only receives `develop`): a `Rust` matrix job on `windows-latest` and `ubuntu-latest` (clippy `-D warnings --all-targets` and `cargo test --lib`, in parallel jobs) plus a `Frontend` job (`tsc`, `npm run build`). macOS is neither tested nor released since 0.37.0 (stub scraper, long runner queues). CI uses the stable Rust of the runner image, which can differ from the local toolchain and flag lints local `clippy` does not (e.g. `needless_borrows_for_generic_args` on 1.99 vs 1.96) — if CI clippy is red on code you did not touch, check the base before blaming the change. Concurrency `cancel-in-progress` cancels superseded runs. Only `develop` saves the cargo cache (PRs read it). Changing a Cargo profile or dependency makes the next runs cold (9-11 min instead of a few) until `develop` has saved again.
- **`.github/workflows/release.yml`** — on pushing a `v*` tag, `tauri-apps/tauri-action@v1` builds the NSIS `.exe` + MSI on `windows-latest` and publishes them to a GitHub Release. The Android APK builds next to them and is added at the end, only when its signing secrets exist (`docs/android-release.md`). A push to `main` runs the same builds without publishing, to leave the cargo cache there: tags cannot read each other's caches. It also runs every 5 days, because GitHub deletes a cache not used for 7. After a dependency change, let the run on `main` finish before pushing the tag, or the tag compiles from scratch. No other secrets needed (Google Drive creds are entered at runtime, not baked in). To cut a release: bump `version` in `tauri.conf.json` / `package.json` / `Cargo.toml`, then `git tag vX.Y.Z && git push origin vX.Y.Z`.

## Git workflow

Gitflow, commits atómicos y release están en las reglas globales. Aquí cambia solo esto: cada
commit debe compilar y pasar por separado (`cargo check --tests` + `npx tsc --noEmit`); un
release sube la versión en `package.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` y
`src-tauri/tauri.conf.json`, y el push del tag `vX.Y.Z` dispara `release.yml`. Los agentes
delegados (skill `agent-delegation`) nunca ejecutan git; el commit lo hace la sesión que supervisa,
tras validar el diff con los checks de arriba.

## Docs that travel with the code

- **`README.md`**: in the same PR that changes something a user sees (sites, features, platforms, install,
  settings), update the matching README section.
- **`AGENTS.md`** (this file): in the same PR that changes how the code works (architecture, commands,
  build steps, a gotcha you hit), update the matching section here.
- **`STATE.md`**: after every merge into `develop`, every release, and before compacting a conversation,
  rewrite the snapshot: published version, what `develop` has unreleased, what is open (with the PR or plan
  that tracks it). Date it. It is the first file a new session reads.
- Plans live in `docs/superpowers/plans/YYYY-MM-DD-<topic>.md`; note there what was merged and what is left.

## Architecture

### The scraping problem this whole backend is built around

The target sites sit behind Cloudflare, which at times answers plain HTTP with a JS challenge only a browser engine can pass. Since Dec 2026 most of them answer a normal GET, so a page is asked for over plain HTTP first and through a browser window when that is not enough:

- **`page_fetch.rs` (plain HTTP first).** `scraper_engine::fetch_page(app, url, script, accept)` does a GET with a browser User-Agent and keeps the page if `accept` finds content in it; else the browser renders it. A 403/503 or challenge title leaves the host to the browser for 30 min. Requests to one host are spaced (`spacing`: 80 ms, jkanime 400 ms, whose firewall blocks bursts for up to 14 min) and a 429 pauses the host for its `Retry-After` for both paths. An empty page counts as empty only once the same kind of page gave results. An adapter must read what the raw HTML carries (TioAnime: `var episodes`, JKAnime: `var animes`, not what their scripts draw); the paginated lists of jkanime, MonosChinos and AnimeYT (whose page has only the last block of 50) are read natively, whole or not at all: a hole would be filled later as new episodes. `cargo test --lib -- --ignored --nocapture live_sites_over` shows what every site gives without a browser.

- **`src-tauri/src/scraper_engine.rs`** drives a real WebView2 window (via Tauri's `WebviewWindowBuilder`) to a target URL, polls (condition-based, not a fixed sleep) until the page is past the Cloudflare interstitial, then pulls the rendered HTML back to Rust host-side via WebView2's `ICoreWebView2::ExecuteScript` (the `eval()` helper). This is **not** Tauri's page-side IPC — Tauri doesn't inject its IPC into external/remote pages, and exposing it to an untrusted scraped site would be a security hole regardless.
- **`eval()` has one arm per engine**: WebView2 `ExecuteScript` (Windows, deps behind `cfg(windows)`) and WebKitGTK `evaluate_javascript` + `JSCValue::to_json` (Linux, `webkit2gtk`/`javascriptcore-rs` pinned to the versions wry uses). Both return the JSON encoding of the script's value. macOS still has a stub, so only the local (AniList/catalog/stats) side works there. On Linux the viewer ad blocker is two WebKit content filters (`ad_block/webkit.rs`): `BLOCKED_HOSTS`, and the bundled lists compiled once per version in the background (38 MB in `<cache>/content-filters`), and again when WebKitGTK cannot read them after an update of its own. WebKitGTK saves what a page offers for download without asking, so `viewer_guard::deny_downloads` cancels it once for the context all windows share (one handler per window would pile up there). Downloads get no antivirus scan and `secure_store` keeps secrets in plain text. Build deps (Ubuntu): `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev libssl-dev libxdo-dev pkg-config patchelf`; video in the viewer needs GStreamer good/bad/libav (declared in the `.deb`, bundled in the AppImage).
- **Readiness check does not require `document.readyState==='complete'`** — pages carry ad/tracker resources that can keep the `load` event from firing indefinitely, leaving `readyState` stuck at `'interactive'` forever even though the real DOM content is already there. The probe checks `readyState` is `'interactive'` **or** `'complete'`, plus a body-size floor and a title regex excluding known Cloudflare challenge titles ("just a moment", "un momento", etc).
- **`ExecuteScript` does NOT await a returned JS promise** — an unresolved promise just serializes to `null`. Any script passed to `eval()` must be synchronous (or use a poll-for-a-JS-global pattern, not `await`).
- **A page that does not open is known at once on Linux** (`page_failure.rs`, WebKitGTK's `load-failed`: refused connection, bad
  certificate, no network): the scraper gives up on that mirror instead of polling for 40 s. The signal is about the page, not its
  frames, and a stopped load or an answer with an error (403, 404) is not one. WebView2 still waits.
- **View transitions segfault WebKitGTK 2.52 when `WEBKIT_DISABLE_DMABUF_RENDERER=1`** (a usual driver workaround, and what
  the headless sandbox sets): opening any title killed the app. `lib.rs` then removes `startViewTransition` from the page, and
  `lib/viewTransition.ts` changes without the poster morph.
- **Android activity and startup.** The window is created in `setup` after `app.manage` (`lib.rs`): from the config it calls commands while the database is still opening ("state not managed"). `MainActivity` never finishes on back (`moveTaskToBack`) and declares font/density changes in `configChanges`, because Tauri plugins stay bound to the first activity. A JS click does not count as a user gesture, so back skips the history entry it pushed: test the back button with real taps (`adb shell input tap`).
- **Android offline downloads use a narrow FileProvider grant.** `app_data_dir()` is the app's `dataDir` (one level above `files/`, hence `../downloads/` in `file_paths.xml`); the entry added to the FileProvider covers only `downloads/` (the Tauri template already maps external storage and cache) for the external video-player `content://` URI. Android backup is disabled so Keystore-encrypted secrets cannot be restored without their original device key. On metered Android networks, background catalog sync/backfill, ani.zip sync, and starting episode downloads require `allow_metered_data` (default false); the first-run catalog snapshot and user-triggered Catalog sync are exempt. Network-metered detection failures fail closed; desktop behavior is unchanged.
- **Covers are cached on disk, with WebView2 only as the fallback.** `src-tauri/src/cover_cache.rs` downloads a cover straight from its CDN with `reqwest` (browser UA, origin `Referer`, 10s, 5MB cap, `image/*` only, or `application/octet-stream` whose bytes are an image, as Aniwaves serves them; every URL and redirect hop must pass `is_safe_external_url`) into `<app_data>/covers/<sha256>.<ext>`, up to 4 at a time **for the airing rows of every site** (the direct download needs no site state), and `series.cover_url` stores `file:<forward-slash path>` (served through the narrowly scoped asset protocol; the frontend always goes through `resolveCoverUrl`). Only when the direct download fails in a way a browser could get past (Cloudflare 403/503, 404/429, HTML interstitial, network) does `fetch_cover_image` run: navigate a small window directly to the image URL, poll until `document.images[0]` loads, read pixels via `<canvas>.toDataURL()` (no `fetch`/XHR/promises) into a `data:` URI. **That WebView2 path stays strictly one image at a time and capped (20 per refresh for the active site's rows, plus at most 3 for other sites')** — bulk-fetching reads to Cloudflare as scraping abuse and gets rate-limited regardless of cookies. `upsert_series` never overwrites a stored `data:`/`file:` cover with a remote URL; `heal_missing_cached_covers` clears `file:` covers whose file vanished (only for series in a successful listing) so they re-download. For linked series the AniList catalog cover wins in `list_airing`. **The asset-protocol scope in `tauri.conf.json` must be `$APPDATA/covers/**`: `$APPDATA` already resolves to `<Roaming>/<identifier>`, so writing the identifier again made the scope match nothing and every cached cover answered 403** (guarded by `asset_scope_matches_the_covers_dir_under_the_app_data_dir`). Poster components track the *url* that failed (`useCoverFailure`), not a boolean, so a card keyed by series id retries when its cover changes. Known limits: `heal_missing_cached_covers` only repairs rows of the site whose listing just succeeded, so a deleted cache file of an *other* site's series stays on initials until that site is the active one and is refreshed; the small other-site WebView2 budget is stateless (a permanently blocked site can spend up to ~90 s per refresh) and may store a `data:` cover for an unfollowed series.

### One running app

`tauri-plugin-single-instance` is the first plugin (desktop), so a second launch exits before `setup` resets the downloads in progress, sweeps the `.part` files or opens the database; the running app shows its main window, creating it again if it was closed. The lock is per identifier, so the sandbox and the real app do not block each other, but a dev build does not start while the installed release runs (same identifier). `app.restart()` releases the lock before it spawns (`cleanup_before_exit`), and the updater's `process::exit` leaves it to the OS. The watchdog exits only after spawning, so its copy waits for a pipe from the old process to close before it starts (`ui_watchdog::wait_for_relaunching_parent`): any other way of spawning the app from itself needs the same. A launch while the first app is hung and the watchdog has no relaunch left waits up to 10 s and exits: the hung process has to be ended by hand.

### Download safety

`src-tauri/src/download_safety.rs`: a finished `.part` goes through `inspect` (sniff the container, `check_structure` end to end, `contains_executable_stub`, then Defender) before it is renamed. HLS segments go through `segment_payload` while streaming: MPEG-TS is trimmed to start at the first sync byte (resync window 1 KiB) and end on a packet boundary (keeps later segments aligned), at least 80% of packets must carry `0x47`; fragmented-MP4 pieces (init / `.m4s`) pass as they are (only TS is downloadable today, fMP4 init maps are refused earlier). Validation is strict on structure but tolerant of what real hosts leave behind: MP4 must start with `ftyp` (or `moov`/`mdat`/`free`/`wide`/`skip`/`styp`, as old QuickTime files do) and hold `moov`/`moof` + `mdat`, and may end in zero padding, `free`/`skip`/`uuid` boxes or a last box cut off with under 64 KiB left; a TS file may have stray leading bytes, an incomplete last packet and up to 20% damaged packets. Test fixtures for downloader tests must be structurally valid (`mp4_body`, `ts_segment`). No third-party scanner is bundled; YARA/ClamAV/hash-feed options from the T6 plan are not implemented.

### Downloading an episode

`commands/download.rs` is the queue (what waits, runs or stops; `download-progress` events carry `queued|searching|downloading|
downloaded|failed|cancelled`), `commands/download_run.rs` finds the video of one episode, `downloader.rs` moves the bytes and
`download_sources.rs` holds the pure parsers. The order is: every server of the page the episode is on, one after another (a
server that fails while transferring hands over to the next), then the same episode on the other sites already linked, then a
search on every other downloadable site, then a second round after 90 s if some error may pass. Things that bite:

- `transfer` continues with `Range` (3 attempts, only if the answer is a 206 at the right byte) and every wait has a limit: a
  server that never answered used to block the queue at 0 % for ever.
- Cancelling frees the episode at once; the old task sees its own flag and writes to its own `.part`, so the two never mix.
- A server can answer with a perfectly good video that is not the episode (YourUpload's `novideo.mp4`): it is refused by name, and
  so is any MP4 under a quarter of the length AniList gives to an episode (`far_too_short`).
- `commands/download_check.rs` looks at the files behind the rows 5 s after starting, and when one is missing on playing it: a file
  that is gone, that decoy or one far too short stop counting as downloaded. Only the decoy is deleted (`is_decoy`, its exact
  length). Nothing is concluded without the downloads folder, or with it empty: the disk may not be connected.
- Mega is AES-CTR with the key in the link; nothing is sent to it but the file id. Fragmented MP4 over HLS writes the init map first.
- `AOT_URLS="<page> <page>" cargo test --lib live_servers -- --ignored --nocapture` says what each server of a page gives today.
- A tile of Pending shows its download on itself, without words (`DownloadTag`): it fills while the file arrives, a line on the
  edge says it is on disk, a dashed one that it waits, a dot that it failed; the words are in the tooltip. Do not add text there.
  The store is `lib/episodeDownloads.ts`; "Download all" counts `useDownloadsLeft`.

### The player of the downloaded episodes

`commands/local_player.rs` opens one window, label `player`, with a page of its own: `player.html` -> `src/player/` (`Player` loads
an episode and changes to the next, `Screen` is the video and its controls, `logic.ts` the rules, tested). Desktop only: Android
opens the phone's player (`lib/playLocal.ts` decides). Unlike the viewer windows it is a page of the app, so it calls commands
(`capabilities/player.json`). Things that bite:

- WebKit refuses a video of the `asset:` protocol from `tauri://localhost`, and plays it from the `http://localhost` of
  `tauri dev`. So on Linux and macOS `video_server.rs` serves the file on `127.0.0.1`, one at a time under a random name. Test
  playback on a packaged page: `cargo build --features tauri/custom-protocol` after `npm run build`.
- Marking an episode as watched deletes its file (`auto_delete_seen_downloads`) 15 s later, once the Undo is gone
  (`commands/seen.rs`; what waits is kept in the setting `downloads_to_delete` and gone through again at startup). The player
  marks it while it plays: `hold` keeps the file until the episode is left (`leave`), which also asks what was not answered.
- The rules for skipping and for the end are those of `watch_progress.js`, and the position is kept in the same file under the
  address of the episode's page: change both.
- Full screen is the window's (`setFullscreen`), not the page's.
- The browser fires `pause` just before `ended`: look at `video.ended` before taking a pause for the viewer's.
- WebView2 cannot play a `.ts` (a download in pieces): on Windows `open_player` hands it to the computer's
  own player, and `Player` asks it to when the next episode is one (`next_outside`).
- Without its GStreamer plugins WebKitGTK gives no error: black with sound, or the page hangs. `lacksDecoders` asks
  `canPlayType` before the video is opened, and the player says which packages are missing.
- The skip times are looked up when a download ends (`remember_skip_times`) and stay in `web_cache` for when there is no connection.

### Weight on a small computer

Measure the whole process tree, not `aot-scaffold.exe`: most of the memory is WebView2's GPU process. Things that bite:

- An endless CSS animation costs CPU and GPU all the time even at `opacity: 0` (the hidden spinner of `BusyLabel` took 6-9 % of
  a core on every screen). Animate only while it shows. `document.getAnimations()` on a quiet screen must be empty.
- No `backdrop-filter` on something that is always there or repeated in a grid.
- `idle_memory.rs` (Windows) asks WebView2 for `MEMORY_USAGE_TARGET_LEVEL_LOW` after 30 s behind another window, or 3 s after
  being minimised, and back to normal with the focus. The guided tour polls 8 times a second: close it before measuring.

### UI-hang watchdog

`src-tauri/src/ui_watchdog.rs` pings the main thread every 2 s. After 25 s without an answer it appends a line to `hang.log` (next to `panic.log`, with the last 8 scraper-window events from `scraper_engine::describe_window_activity`); if the main thread is still silent after 60 s it relaunches the app. Relaunches are bounded by `hang-relaunch.marker` (one unix timestamp per line): >= 120 s apart and at most 2 in 10 minutes, after which stalls are only logged, so a stall at every start cannot loop. This exists because `WebviewWindowBuilder::build()` runs on the main thread and has been seen to hang forever right after a batch of scraper windows closes; a Windows *application hang* (event 1002) writes no `panic.log`. Synchronous `#[tauri::command]`s also run on the main thread: any that takes `state.db` freezes the window for as long as another holds it, so those are all `async`. The loop forgives wall-clock jumps from suspend/resume. Set `AOT_NO_WATCHDOG=1` when attaching a debugger. Window builds are also spaced >= 250 ms apart.

**Every window is built through `window_build::build_window`** (the scraper's, the viewer's, the player's). Its cause, found on
Windows on 2026-12-24 with `cdb`: the main thread runs what is queued also while it answers a message *sent* by a WebView2
process (full screen, maximise, focus); a WebView2 created in there waits for that process, which waits for the answer. With
hidden windows being built, toggling full screen hung the app in every run. The build is put off while `InSendMessageEx` says so.

On GTK a window has no real outer size or place before its first layout: `outer_size()` answers where it is (0x0). In `setup` use
`inner_size()`, which is the size it was asked for (`window_fit.rs`).

**Confirmed cause of the 0.5.20 refresh freeze (2026-10-02, found with `cdb` on a hung sandbox):** `Db::stale_status_ids` correlated on `series.anilist_id` once per catalog row with no index (22k x 6k, twice = ~220 s) while holding the `state.db` mutex, and the UI's synchronous commands waited on that mutex on the main thread. `idx_series_anilist_id` fixes it and a test pins the plan and the time at real size. Rule: nothing may hold `state.db` for more than a moment, so index every column a per-row subquery touches and test heavy queries at real data size; probe with a DB-backed command (`pending_count`), not one that skips the mutex.

### Ad blocker (viewer windows)

`ad_block.rs`: a request is refused when its host is in `BLOCKED_HOSTS`, or when the `adblock` engine says so and the host is not in `ALLOWED_HOSTS` nor on the domain of a site. The lists never decide on the video itself (`is_playback`: media context, `.m3u8`/`.ts`/`.mp4`...). Things that bite on Windows:

- The players are iframes of another site, and `AddWebResourceRequestedFilter` does not report those: it needs `ICoreWebView2_22` with all source kinds, registered **before** the navigation. So the window is created on `about:blank` and `ad_block::install` sends it to the page. A request is judged against its `Referer` (the iframe), not the page.
- `popup_guard.js` runs in every frame: with pop-ups denied `window.open` answered null, and ad scripts kept their click trap until one opened. It returns a dummy window instead, and hides ad boxes that stay empty.
- `ad_block/lists.rs` downloads the public lists every 4 days (`!#include` and `!#if` are followed: most uBlock rules live in yearly included files) into `<app data>/filters`; `filters/lists.txt.gz` is the fallback and what Linux compiles. The app's own rules are in `filters/aot.txt`; keep video and images out of them. See `filters/README.md`.
- Savefiles plays an ad clip from another host before the episode; `is_preroll` refuses it by its player and the shape of its address.
- `AOT_ADBLOCK_LOG=<file>` writes every request with its verdict, and the navigations, pop-ups and permission prompts: start there when an ad gets through or a player stops. `AOT_ADBLOCK_REPLAY=<file> cargo test --lib replay_a_request_log -- --ignored --nocapture` runs a log through the app's rules and the bundled lists and prints what changes. A log has the addresses of what was watched: do not share it.

### What a viewer window may do

The app's commands answer only to the `main` and `player` windows (`only_app_windows`, `lib.rs`): a new window of the app that
calls commands goes in `may_call`. Viewer windows go only to public web addresses, save no download and get no permission but
autoplay (`viewer_guard.rs`, Windows). `watch_progress` takes no notice of a page that reports an address other than the one its
window shows.

A page that does not open (no connection, the site down) is replaced by `viewer_error.html` with a button to try again, which
it also does by itself when the connection is back (`viewer_error.rs`: `NavigationCompleted` on Windows, `page_failure.rs` on
Linux, where a bad certificate counts too). A page that does answer with an error is left alone: it may be the challenge of
Cloudflare.

### Clean player and click hijacking

Ad scripts listen on `window` in the capture phase and swallow every click to open a pop-up; with pop-ups denied they never let go, so the docked server buttons did nothing (seen on Linux with TioAnime). `clean_player::GUARD_SCRIPT` is injected before any page script and keeps such listeners away from events on `.aot-sw`. Test a change with real clicks (`xdotool` on the sandbox display), `element.click()` alone proves less.

The page is polled every 120 ms for the first 8 seconds (`OPENING`), then every 900 ms. Until the clean player is up a black veil with
a ring (in `GUARD_SCRIPT`) covers the raw page: it takes no clicks, and leaves on a challenge or after 7 s whatever happens.

The layout is `clean_player.js` (tested in `src/lib/cleanPlayerScript.test.ts` over fake elements). Sites style their players with
`!important` too, so every rule is `:root X:not(#aot-x)`, which outranks theirs. The player gets what the title bar and the server bars
leave (`stack`, measured, again on every resize). Between the player root and the video, every wrapper gets `.aot-wrap` (static, so the
video is sized by the player and not by them); an iframe is a centred 16:9 box in there, since the page in it is often sized by its
width alone and ran off the bottom with its controls and subtitles. The server buttons take the app's look (`.aot-skin`) only where the
one in use is marked with `.active`: elsewhere the mark would be lost.

`server_memory.js` (top page only, injected before the guard so that it sees the clicks) opens the server the user last chose
on that site, by name, once `watch_progress.js` has reported 20 s of playing video on it. The name is in the site's own
`localStorage`. Only on the sites with `server_buttons` in their `Viewer` (TioAnime, AnimeFLV, JKAnime, MonosChinos), whose selector must match servers
and nothing else in the bar ("next", "autoplay"). A server that is only a number ("Option 2") is not kept: `nameOf` reads the name
from the title or tooltip. With nothing remembered, a server in `CLOSED` (StreamSB, the first one in about one of five old TioAnime
episodes) gives way to the next one.

### Watch progress of the viewer windows

`watch_progress.js` runs in every frame of a viewer (before the page's scripts), finds the longest video over 5 minutes and posts its position to the top page with `postMessage`; the top page keeps the last one per page (also over a reload, in `sessionStorage`) and `watch_progress.rs` reads that with `eval` every 8 s. There is no other channel: the app's IPC is never exposed to a scraped page, so treat the answer (an address and two numbers) as untrusted (`parse_answer`) and never write to the database from it. A frame that sees a new video, or a new source in the same element, asks the top page for the saved position, so a server change resumes too; it seeks once, only if the video is still under 20 s and lasts the same (3 %), and not before it plays: JW Player goes back to 0 when its play button is pressed.

**The question at the end.** `EndCard` (`watch_progress.rs`) hands the page a question for a followed unseen episode: one button, the
next one (which marks this one as seen; just that when there is none), and a × for not yet (setting `player_next`:
`off|button|auto`). The page draws it as a popover from the start of the closing credits (or 92 %), and in `auto` answers it
after 5 s, while the outline of the box fills. The count starts with the credits only when nothing comes after them, else 7 s
before the end (`auto_next_from`), and stops on a pause. `src/player/EndCard.tsx` is the same box in the app's player: change
both. What is drawn over a video is see-through (`GLASS`, `--pl-glass`) and solid under the pointer. The answer is one of three words in `read()`; Rust accepts it once, only for
the episode it asked about and only when that is at its end, and emits `episode-answered`: `FinishedPrompt` in the main window, which holds
the same question, does the marking and opens the next one on the same screen. So a hostile page can at most answer for the episode
that is open. A window opened in place of another (`replaces`) gets `__PLAY__`: its frames ask the top page once a second whether
to start (`waiting`/`play`), until a video plays, the viewer clicks, a minute passes or the page loads again. Players that load the
video only when their button is pressed (JW, video.js, Plyr, Mega) need that button in the list of `begin`; the visible one is pressed.

Positions are in `<app data>/watch_progress.json` by page address (300, not backed up nor synced), dropped at 92 %, or where the closing credits start when that is known. Crossing it emits `episode-finished` (once per window and page, only for a followed unseen episode), which `components/FinishedPrompt.tsx` turns into a question. `watch_positions` maps the 12 latest to episode ids on every site; `lib/watchPositions.ts` reads them again when the main window gets the focus.

**Skipping the opening.** `follow` looks up the episode by address (`canonical_episode_at`: AniList id and number within the
season; a list that holds a second part, or every season, is walked along the SEQUEL/PREQUEL relations), its MyAnimeList id at ani.zip and its times at AniSkip (`skip_times.rs`, `commands/skip.rs`, both kept in `web_cache`):
once for any video as soon as the window opens, and again with the length of the video once that is known, because there are
several cuts of many episodes with the opening somewhere else (`best_for`; until then the page only trusts times taken on the
same length, `checked`, which a failed second question also sets, and then they are only offered, `verified`; failures are asked again after 2, 8, 30 and 120 s, and an answer without an opening is kept 6 h instead of 7 days). They go to the top page on every read, which passes them to the frame that has the video, which
draws the button. The button is a popover, so that the browser's top layer keeps it over the player, its ads and a full-screen
video, and its clicks are taken on `window` before any listener of the page; the S key does the same from any frame. With a
video 2 to 30 s longer or shorter only the part that is the opening either way is skipped alone (`sure`), and what may be left
of it before and after is offered with the button (`rest`); beyond 30 s the times are ignored,
and so are credits with nothing after them. An automatic skip can be undone for 8 s (once there is no rest of the opening to offer), one over a scene (`mixed`) is never
automatic, and an episode without an opening on AniSkip gets a jump of 1:25 that only shows while the pointer moves. The words
come from the app with `open_episode` (`skip_labels`).
In full screen Chromium makes everything outside the full-screen element inert, popovers too: drawn, but clicks go through to
the player (one pauses, two leave full screen). So `float()` puts the button and the end card inside that element, or takes the
click by position when it is a bare `<video>`. A click that starts where something was pressed under 500 ms ago is the second of a double one: swallowed whole.

### The end of a show

The mark that takes the last episode of a show (`set_seen_cascade` only, never an import or a sync) emits `show-finished`
`{series_ids, card}`; taking it back emits it with `card: null`. `db/finished_show.rs` decides: AniList's total reached on any
row of the group, "releasing" included (the catalogue is a day late), and nothing at all when a site has episodes past that
total. `components/FinishedShow.tsx` waits for somebody to look at the window and `FinishedShowCard.tsx` is what is seen: the
score (saved 400 ms after the last pick) and the next season. It shares its corner with `FinishedPrompt` and the undo message.

### Watch states (anime)

`series.watch_status` (`watching|planned|completed|paused|dropped`, NULL = derived) is the user's state of a show; `db/watch_state.rs` holds every rule. Effective state: the explicit value, else (same AniList id twin first) followed -> watching, `watched_externally` -> completed, backlog `want` -> planned (`EFFECTIVE_STATUS_SQL` / `effective_status`). It is always written to the whole canonical group (`set_watch_status_canonical`; never `WHERE source_id = active`), and any state but Planned follows the show; `set_followed_canonical(false)` clears it. Rules: `refresh` scrapes `list_refreshable` (effective watching or completed; paused/dropped/planned skipped); `merged_pending_episodes_at` only lists groups that are effectively watching (so Pending, its count and the per-series lists agree); the refresh return value (the notification count) only adds shows that are watching after `after_new_episodes`. A completed show with a seen episode that receives an episode above both its highest seen one and its previous highest becomes watching again and emits the `new-season` event; `completed_new_seasons` (via `releasing_sequel_id`, indexed lookups only) finds an unfollowed RELEASING/HIATUS sequel of a completed show, exposed as `new_season_anilist_id` on `LibraryItem` and `get_watch_state`, and `take_new_season_announcements` emits it once per sequel (`new_season_notified:<id>` in `settings`). `LibraryItem.watch_status` is the explicit value only: the Library keeps classifying from progress when it is null (`statusOf` in `Library.tsx`).

Sync: `ShowRecord`/`ShowState` carry stamped `status`, `score` and `note` (schema 2; schema-1 documents still parse). Conflicts resolve to the local change (it is the newest stamp being published); `sync_projection` fills them from `series` (`fill_user_fields`, which also adds Planned/scored shows the library table leaves out) and `apply_sync_ops` writes them to every member row.

The sync base (`sync_base`) is what was last agreed with one document. A base entry counts as "deleted on this device" only when what it observed holds a decision (`ShowState::holds_decision`, the `had_here` rule in `merge.rs`), so a show first seen unfollowed still arrives when it is followed again; one with no AniList id cannot be taken in and is tried once. The `sync_base_file` setting is the id of the Drive file the base was built against (`SyncRemote::identity`). When the file found is another one (another account, or the sync file recreated in the same account) the two sides are joined: score, note and status still go by the newest stamp, everything else starts without a base.

### Estimated next-episode dates

`series.next_episode_estimated` (`Series.next_episode_estimated`, scan-owned like `next_episode_at`) is 1 when the adapter extrapolated the date (animeytx: aired slot + 1 week). `list_airing_with_rolled` keeps it unless an AniList date replaces the scraped one, and ORs it with the rolled-AniList case into the single per-series flag the UI shows as "≈". Any new adapter that guesses a date must set it.

No countdown once every episode is out: `Db::next_air` (detail page) returns nothing for FINISHED/CANCELLED, and neither it nor `list_airing` rolls a date past the last episode (the catalog can still say RELEASING the day after the finale). A next number above the total means a stale total and still rolls. A site's own real date within 6 days of the finale stays: it has not published it yet. One site past the total (`past_catalog_total`; an estimated animeytx badge counts as one less) lifts both rules for the whole show.

### Site adapters (pluggable, 10 implementations)

**`src-tauri/src/adapter/`** defines `trait SiteAdapter` (`airing_url`, `parse_airing`, `parse_series`, search helpers) and the registry (`SITES`, `adapter_for(site_id)`). **Adding a site** is one file with its parser and a `pub const SITE: SiteInfo` (names, domain, request spacing, what the clean player looks for, how its episode pages are read for downloads), plus its line in `SITES`; nothing else has a list of sites in Rust, except the domain moves in `db.rs`. In the front end only the starting picks of `Onboarding.tsx` and the colours of `HostMark.tsx` (one is made up for a site without) name sites. A **video host** is its resolver and its row in `VIDEO_HOSTS` (`download_sources.rs`). The viewer, the downloads and the page requests each match a URL to a site by their own rule (family of domains, exact domain, name inside the host): do not unify them. Ten sites ship: **animeytx, tioanime, animeflv, jkanime, gogoanime, animeland, aniwaves, monoschinos, animefenix, animoratv**. The **library is one, shared by all sites** (rows of a show are grouped by AniList id, else title); see "The main site" below. animeytx targets animeyt.cc (custom `aniyt` theme since Oct 2026: airing = weekly `/horario/` cards `a.aniyt-schedule-card`, episodes `article.aniyt-episode-card` on `/tv/<slug>/`; the old DooPlay selectors stay as a fallback; every season has the same title there and only the address says which, so `best_match_season_aware` reads it off the candidate's URL); animeflv redirects a show it does not have to an episode of one with a similar name, so its `parse_series` refuses the page of an episode (`body.single`); the others have their own parsers. Adapter unit-test fixtures live in `src-tauri/tests/fixtures/`.

### The main site

The site picked in Settings (`state.active_site_id`, "main site" in the UI) only says where to look first: the listing that is
scanned, the first site searched, and where an episode opens (`episode_sources` puts it first, `lib/episodeTarget.ts` asks it).
**No screen may change with it.** Rules that keep it so:

- The reads behind the screens (`list_library`, `list_airing`, `list_pending`, `list_backlog`...) do not take a site. The row that
  stands for a show is chosen by `row_rank` (`db/series.rs`: most episodes, a real row before an `anilist-N` placeholder,
  followed, cover, oldest) and dates, counts and kind come from the whole group (`SiteFacts`).
- A scan links its new rows to AniList before anything else (`link_scanned_rows`, only those rows), or every show is there twice
  until the background pass. A title that finds nothing is tried again with its macrons spelled out (`spell_long_vowels`: ō is "ou"). A follow is carried to a new row only for the same AniList id: by title, season 1 took the follow
  of a season 3 that a site calls the same.
- A command that reads the page of a stored row uses that row's site (`site_of_series`), not the main one.
- Sites list as airing shows that ended years ago. AniList settles it for the linked ones; an unlinked, unfollowed one needs a date
  to be in the airing list, and only the row that stands for a show says whether an unlinked one is airing in the library.
- Switching to a site never scanned creates its source at once, so a failed first scan does not send the app back to onboarding.

Check a change here in the sandbox: read those commands, `set_active_site` and `scan_airing` on a site never used, read again.

### Trailers

YouTube answers error 153 to a frame whose page sends no `Referer`, which is what `tauri://localhost` (the packaged app on
Linux and macOS) does; `npm run tauri dev` is on `http://localhost` and works, so test it on a build. There `TrailerBox` frames a page that
`trailer_page.rs` serves on `127.0.0.1` (trailers only, hence `http://127.0.0.1:*` in `frame-src`).

### Mirror fallback

Sites are periodically cloned/mirrored under different domains with the same content. `src-tauri/src/commands.rs`'s `scrape_via_mirrors()` tries each configured mirror URL in order for a given path, and — critically — falls through to the next mirror on **either** a fetch failure **or** a successful-but-empty parse (a mirror can return HTTP 200 and render fine while being a totally different, incompatible site — this must not be treated as success). `set_mirrors` refuses to let a Settings edit drop the currently-active working site (`sources.base_url`) from the list entirely, since that silently strands every future scan.

### Data flow / DB

SQLite via `rusqlite`, split across **`src-tauri/src/db/`** (`series.rs`, `episodes.rs`, `catalog.rs`, `stats.rs`, `airing.rs`, `settings.rs`, `sources.rs`) with schema/migrations in `db.rs`. The three big reads have their own file, split into steps that work on plain rows after the SQL: `airing/listing.rs` (airing list), `airing/pending.rs` (queue) and `stats/insights.rs`. Tables: `sources`, `series`, `episodes`, `settings` (key/value — mirror list, Google creds/tokens, backup state, sync bookkeeping), `anilist_catalog` (+`anilist_catalog_genres`), `series_genres`. `series.followed` is never touched by the scan/upsert path (`upsert_series` excludes it from its `ON CONFLICT` update) — only the dedicated `set_followed` command changes it, so re-scanning never silently un-follows anything.

Watching is enforced gap-free: `set_seen_cascade(series_id, number, seen)` marks every **earlier** episode seen when marking one seen, and every **later** episode unseen when un-marking one. Both the per-series episode list and the flat pending queue use this cascading command, not a plain single-row toggle. It answers `Marked {changed, undo}`: `undo_seen(undo)` puts every row back with its old date, which nothing else keeps once an episode is un-marked. More than one episode changed means the screen must offer the undo.

The Tauri command surface is split across **`src-tauri/src/commands/`** (`scan.rs`, `follow.rs`, `seen.rs`, `library.rs`, `catalog.rs`, `discover.rs`, `stats.rs`, `mirrors.rs`, `backup.rs`) plus `commands.rs`. **Every registered command in `lib.rs`'s `generate_handler!` must have a matching `api.ts` wrapper, and vice versa** — a call to an unregistered command crashes at runtime. (`auto_backup_if_due` is the one command invoked from Rust, not JS.)

### AniList catalog

`src-tauri/src/anilist.rs` fetches AniList's public GraphQL catalog into `anilist_catalog`. The full ~22k-title catalog is crawled in **date/status partitions** (AniList hard-caps offset pagination at 5000 rows and its `total`/`lastPage` are fake — only `hasNextPage` is trustworthy), paced ~28.6 req/min. `commands::backfill_catalog_metadata` re-fetches rows stored before newer fields existed (`fetch_by_ids`); `commands::link_series_to_catalog` resolves engaged series to catalog rows locally via `matching::CatalogIndex` (exact-match only, no network). Both run fire-and-forget on startup.

AniList requests have three priorities (`post_graphql_as`). The detail view's on-demand request is interactive: it never waits and fails on the first 429 (the UI offers a retry). A request someone waits for (MyAnimeList ids, a user list) does not wait either, but is tried up to three times. Everything else is background: it holds while `RateGate` says so, which happens when fewer than `INTERACTIVE_RESERVE` requests are left in the window, after a 429, and for a few seconds after an interactive request.

### Manga

Identity is AniList (`anilist/manga.rs`), chapters and pages come from ten sites behind the `MangaSource` trait (`manga/mangadex.rs`, `atsumaru.rs`, `mangataro.rs`, `weebcentral.rs`, `mangapill.rs`, `mangakatana.rs`, `mangaoni.rs`, `manhwaweb.rs`, `lectortmo.rs`, `inmanga.rs`; `manga/kind.rs` `SourceKind` dispatches, and `SourceKind::ALL` is also the preference order), state is `db/manga.rs`, commands are `commands/manga.rs`, screens are `src/views/manga/` plus `views/Reader.tsx`. Rules that bite:

- Reading is keyed by **chapter number** (one chapter arrives once per language and group) and is gap-free: pending is everything above the highest number read.
- Numbers go through `db/manga/numbering.rs` when they are read, never when stored: "0.01" is chapter 0 where the title has one
  and no other 0.0x number (download rows too: the screens get the canonical number, `shown_reading_number`),
  and a number past AniList's total of a finished title that one site alone has is an `extra` (listed, never pending). Count with
  `shown_numbers`, not with a `SELECT DISTINCT number`.
- A mark takes other chapters with it, so `manga_set_read` and `novel_mark_read` answer `Marked` (how many, and a number for
  `manga_undo_read`, `commands/manga_undo.rs`): the marks, the novel's counter and log and the released downloads come back as
  they were, and the undo is refused if the marks or the counter changed since. `useMarkUndo` shows it. The reader's own Undo lives in `src/app/useMangaReading.ts`, so that closing the reader keeps it.
- A chapter is finished when its end was reached by reading (`reachedEnd` in `lib/reader.ts`), not when the last page shows: the
  page bar, or opening on the last page, does not count (only going past the end, or reading back and forward again), and a
  single page only when the reader goes past it.
- Matching: an adapter only turns a search into `Candidate`s (`candidates`, plus `describe` for the entry's own page when the search leaves names out); `source::find_by_title` and `title_match` decide. An AniList id decides on its own (MangaDex `links.al`; a coloured edition has the same id, so names break the tie; one without id is ignored; searches ask for safe, suggestive and erotica, which is how Berserk and Vagabond are rated, never pornographic), and another id refuses. Otherwise a name must equal an AniList or MangaDex name once case, accents, punctuation, spacing, "The", edition tags, romanisation and one slip in a long word are out of the way; a title with or without its subtitle needs the same year; novels, other seasons and extra words are other works. Add a pair to the tests in `title_match.rs` before loosening anything. Raise `MATCHER_VERSION` (`commands/manga.rs`) when it finds more: every stored miss is then searched again once.
- What is searched for is `Wanted` (`wanted()` in `commands/manga.rs`): `manga.search_titles` (AniList: English, romaji, synonyms, native), the stored title, country and year from the cached detail page, and, before the first search, MangaDex's names of the same id (`MangaSource::names`), which bring most Spanish titles. A title without `search_titles` (import, sync) asks AniList first (`complete_details`). A miss is searched again after 7 days, or 10 minutes when the user presses Refresh.
- `ask_sources` asks every source in a task of its own (`JoinSet`; trait futures are `Send`) and stores each answer as it comes. `Claim`/`ASKING` keep one question per title and source in flight and feed `MangaSourceState.asking`. `manga_follow` returns at once and checks behind; a check the user asked for emits `manga-refreshed` per source.
- Requests of the site adapters go through `http::Site` (client, 2 requests/s per site, retries, 12 MB cap). `Pace::Reader` (page lists) jumps the background queue and gives up sooner.
- A chapter starts loading before it is opened: `lib/warmChapter.ts` (`warmOnIntent`, on every Read button) gets its page count
  and first pages when the pointer rests on it. The cache is trimmed every 25 MB written, not on every page.
- The reader (`views/manga/MangaReader.tsx`) opens the best row of `readableRows` and, when a copy gives no page list or no first image (`onUnavailable`), goes on with the next one and says so. A row with `external_url` never beats a readable one. In automatic mode, pages 2.4 times taller than wide switch to the vertical strip whatever the country says: `manga.country` can be NULL, and a 720x4000 slice fitted to the window height is unreadable.
- **Offline chapters** (manga and novels): table `reading_downloads` (`db/reading_downloads.rs`, one row per title, number and
  `language`, which is '' for manga and the list language for novels), queue and worker in `commands/reading_downloads.rs`,
  files in `$APPDATA/manga_downloads` (same folder layout as the cache; asset scope of its own) and `novel_downloads`, never
  evicted and never under `downloads/` (the orphan scan walks it). Two titles at a time, one chapter each, three pages at once;
  a chapter is built in `<name>.part` and renamed when whole, so a final folder is always complete. The copy is chosen by
  `copies()`, the same order as `readableRows` (keep them in step). Three failures in a row fail the rest of the title's queue.
  At startup `reconcile` drops rows without files and files without a row. `chapter_page`, `chapter_page_count` and
  `chapter_text` look there before the cache and the site; `manga_chapters` flags the copy on disk (`downloaded`) and adds it
  when its source no longer lists it. Commands that mark chapters read go through `releasing_read`: the row leaves at once, the
  files move to the cache ten minutes later, because the reader may still have them open. In the frontend
  `lib/readingDownloads.ts` is the only store (rows subscribe to their own chapter), `components/downloads/` is shared with anime.
- MangaDex's acceptable use policy: own User-Agent, credit MangaDex and the groups, no hotlinking (pages are downloaded to `$APPDATA/manga_cache`, 500 MB, least recently read first), report each image fetch to MangaDex@Home (never for other sources), 5 requests/s and 40/min for `/at-home/`.
- The chapter check runs detached from `refresh` and emits `manga-refreshed`. Failures are per source: one source failing never backs off a title that another answered, three consecutive failures skip that source for the rest of the run, and the title counts as checked when any source answered.
- Page images carry each source's `Referer`. MangaDex caches pages in `<chapter id>/`, the other sources in `<source>-<hash>/`. Chapter numbers of every source except MangaDex go through `canonical_number`.
- `reading_status` gates the work: the background refresh checks only `reading` titles (the detail screen's Refresh checks any), and only they appear in pending. The other states keep their library row.
- Novels (AniList format `NOVEL`) have no chapter source: no source is queried for them (MangaDex is never asked). Their progress is one counter, `manga.novel_read`, in volumes or chapters (`db/manga_novels.rs`, `commands/manga_novels.rs`, `views/manga/NovelProgress.tsx`). The unit is `volume` when AniList gives a volume total or no totals, `chapter` when it only gives a chapter total (web novels), unless the user set `novel_unit`; switching it keeps the counter. AniList totals (`novel_volumes`/`novel_chapters`) come with the details fill, and novels with none are asked again after 7 days. Every change writes a `manga_novel_log` row with its delta; statistics sum the deltas per title and day, floor each day at 0 and report novel volumes/chapters apart from `chapters_read`. Reaching the total only offers Completed. Novels in `reading` show below the manga in Pending (`NovelPending.tsx`) with the same `PendingBlock`: the counter with +1, then the unread chapters; they are not in `pending_manga`. Novels are read in the app through `views/NovelReader.tsx` (lazy; plain text nodes only, never HTML) fed by `novel_*` commands; the detail screen lists their chapters in `views/manga/NovelChapters.tsx` (volume headings, source panel with the same label logic as manga). Reader prefs and per-chapter scroll live in localStorage (`lib/novelReaderPrefs.ts`); a chapter is marked read only by reaching the end of a scrollable text by hand (wheel, touch, arrows, dragging the scroll bar; not End, PageDown or a press on the track, which jump) or the explicit control, never on open.
- **Adding a manga or novel source** is its file (the trait asks for id, language, id checks and, when they apply, `Referer` or timeouts) and its line in the `sources!` list of `manga/kind.rs` or `novel/kind.rs`, whose order is the order of preference; and its name for the screen in `SOURCE_NAMES` (`src/lib/mangaChapters.ts`) or `NOVEL_SOURCE_NAMES` (`src/lib/novelChapters.ts`). The commands treat MangaDex apart (it finds titles by AniList id).
- Reading novels in the app (the reader is `views/NovelReader.tsx`): text sources behind the `NovelSource` trait (`src/novel/`: `source.rs` types, `matching.rs` titles, `net.rs` client/pacer/retry, `text.rs` HTML to plain paragraphs, `epub.rs` EPUB to one text with sections, `kind.rs` `NovelKind` dispatch, `cache.rs`), one file per site with its endpoints and id format in the header: LNORI, LibRead, Baka-Tsuki, ReadNovelFull, Bunkobon (en), TuNovelaLigera, Saitou Translations and Devilnovels (es). The last two have translated titles and no usable search: `catalogue.rs` keeps their title list for 12 hours and `aliases.rs` maps AniList ids to their slugs (checked by hand; run the ignored `live_every_alias_reads` tests after touching it). AniList has no Chinese or Korean novels, so a site with only those cannot be used. `NovelKind::ALL` is the preference order within a language. Bunkobon rows are whole volumes (10-40 MB EPUBs, rate limited), so they are never fetched ahead.
  - Matching: by AniList id where the site knows it (LNORI, Bunkobon), else `TitleMatcher`: every part of the candidate's title must be part of a title AniList gives (decorations, romaji spellings, accents and part order do not matter). No similarity scores: these sites host fan fiction named after the original. A miss is searched again after 7 days.
  - Chapter numbers are positions in the site's own list, so two sites of one language are never mixed: `merge_chapters` takes, per language, the first source in order that has chapters. Read marks follow the number, not the chapter. The reader sees one language at a time (`novelLanguage`: the one picked, else the first of theirs with at least half the chapters of the longest); with no marks yet, the hand-kept counter says how far they are (`counted`).
  - `novel_chapters` returns the stored list at once and, with `refresh: true`, asks the sources in the background (at most every 5 minutes per title), emitting `novel-chapters` with the manga id as each one answers; `refreshing` tells whether more may come (`lib/useNovelChapters.ts`). The reload that follows an event passes `false` (`lib/novelChapterFeed.ts`): a round nobody answered keeps no throttle, so it would start the next one. `novel_chapter_text` reads the disk cache or the site, then gets the next chapter into the cache.
  - A title from an import or another computer has no `format` nor `search_titles`: `load_complete_novel` asks AniList for them first (`complete_details`). Before that such a title was "not a light novel" and never got a source.
  - Bodies are paragraphs of plain text (no tags, scripts, images, tables) cached as JSON in `$APPDATA/novel_cache` (100 MB, least recently read evicted), returned by the command, not served through the asset protocol. `sections` are the chapters inside a whole-volume text.
  - Tables `novel_source_links` (claim/manual/blocked rules as `manga_source_links`), `novel_chapters` (cached lists) and `novel_chapter_read` (read numbers) live in `db/novel_reading.rs`. `mark_novel_chapter_read` resolves the number to a row of the shown list (unknown numbers are an error), marks it and every earlier row (by `position`) of that language (marks, counter and log row are one transaction; two languages sharing a number share the mark), then only raises `novel_read` through `set_novel_read` (the chapter in `chapter` unit, volumes completed from the first in `volume` unit; `volume` unit on a list with no volumes is an error telling to switch to chapters). Lowering the counter drops the read marks above it. A `volume` unit the user never chose becomes `chapter` when the list has no volumes.
  - An empty fetched chapter list never wipes the cache, and every command taking a `manga_id` requires a NOVEL title. Royal Road, Scribble Hub and FreeWebNovel answer a bot challenge and are not implemented.
- `manga_progress.via` separates real reads from inferred ones. Only the chapter the user marked is `user`; the earlier chapters the cascade marks and the "follow from chapter N" backfill are `backfill`. Only `user` rows are reading activity (days, hours, record, streak, completion speed); the others count in the totals as "read before" (see Manga statistics under Stats).
- Genres and format come from AniList in a background fill (`fill_missing_details`), run after a follow and with the chapter refresh, for followed titles that lack them.
- MangaDex serves the chosen languages, Atsumaru, MangaTaro, Weeb Central, Mangapill and MangaKatana only English, Manga-Oni, ManhwaWeb, LectorTMO and InManga only Spanish. A source is asked only if it serves one of the reader's languages and the title has not unlinked it (`manga_source_links`, `db/manga_sources.rs`).
- Weeb Central and Mangapill (English, both carry manhwa) are server-rendered HTML, parsed with `scraper` against fixtures in `tests/fixtures/{weebcentral,mangapill}_*.html`; Weeb Central ids are ULIDs (`/series/<id>/full-chapter-list`, `/chapters/<id>/images`, images need no `Referer`), its search finds nothing for a query with punctuation (`plain_query`), and only `Chapter <n>` rows are read, or the series' own word when it has none (`Episode 3`, `No. 3`, `# 3`): season rows (`S2 - Chapter 32`, whose counter restarts, so a series like Tower of God yields none) and `Prologue` rows are skipped. Mangapill ids keep the slug (`2/one-piece`, `2-11202000/one-piece-chapter-1202`; the site redirects any slug), its image CDN needs `Referer: https://mangapill.com/`, and when a number exists as `Chapter n` and `Group 2 Chapter n` the plain row wins. Neither site gives page counts; only Weeb Central gives dates.
- A ManhwaWeb entry that was renamed links its chapters under its first id (`_id`), but the pages endpoint wants the current `real_id`. MangaKatana image URLs carry a token that expires (the 10 minute page list), and the chapter page has a one-image decoy array. LectorTMO gives images as `lm://<path>` and gathers several entries per work. InManga keeps chapters whose images are gone (404): the reader falls through. A chapter id of InManga is `<series uuid>/<chapter uuid>`.
- Coverage is measured with `live_coverage` (`manga/coverage.rs`, ignored test, network): a JSON list of AniList media in, one line per title and source out; `AOT_OLD=1` applies the exact rule used until 0.37.0. Left out on 2026-12-22: Asura (challenge page), LeerCapitulo (page list obfuscated; LectorTMO has its chapters), Olympus (no public JSON), Taurus (tiny catalogue).
- The chapter list shows one row per number (`src/lib/mangaChapters.ts`): readable in the app, then language order, then source order. Its source order must match `SourceKind::ALL` (a test in `manga/kind.rs` compares them).
- Unlinking a source deletes its chapters; linking it again only allows it, so the detail screen refreshes right after.
- `manga_sources` reports `searched` and `serves` next to `found`: "Not found" is shown only for a source that was asked and missed (`src/lib/mangaSources.ts`); a source never asked (languages it lacks, AniList titles not fetched yet) reads "not searched yet" / "not for your languages".
- A stored entry whose chapter fetch answers HTTP 404 is forgotten (`forget_manga_source_match`: match and `searched_at` cleared, MangaDex's `manga.mangadex_id` too), so the next refresh searches that source again. Adapters raise 404 as `manga::source::NotFound` (via `status_error`, same message as before); network errors, 403 and 5xx keep the entry. An empty chapter list is not treated as gone: no column counts repeats, and a language filter can legitimately empty it.
- Picking the title by hand: `manga_source_search(source, query)` returns candidates (`MangaSource::search`, at most 10) and `manga_set_source_match` stores the pick through `Db::set_manual_source_match` (`claim_manga_source` first: an entry held by another followed title is refused; it also links the source again if it was unlinked and drops the replaced entry's chapters). The UI then refreshes the title. An answer still out for what the title had before (a pick, or unlink and link again) is not stored: the running check asks that source once more, and does not mark the title checked while a source is still owed a look.
- A new HTTP client that asks a site for something starts from `safe_http::client_builder()` and adds only its headers and timeouts: it checks every redirect and resolves names through `safe_dns::PublicResolver`, which drops loopback, private, link-local, CGNAT and mapped/NAT64/6to4 answers (`scraper_engine::is_safe_ip`); a name with no public address is refused at connect time. Literal IPs and redirects still go through `is_safe_external_url`. MangaDex bodies are read through `http::read_capped` like the other adapters.

### Library export

`commands/library_export.rs` (`export_library(format)`: `json` | `mal` | `csv`) writes to the Downloads dir (fallback `<app_data>/exports`); there is no dialog plugin. `db/export.rs` reads `series` + `manga` **across all sites** (grouped by `canonical_group_keys`, highest seen episode is the raw max, not the aligned watermark) and `library_export.rs` is the pure formatter (XML escaping, CSV quoting + formula guard). No MAL id is stored (no `idMal` column), so every `mal_id` is `None` and the MAL file is empty until one is added; titles without one are counted in `omitted`. Novels add `novel_read`, `novel_unit`, `novel_volumes`, `novel_chapters` to the JSON (only titles that are novels or have progress) and use `novel_read` as the CSV progress. The UI hides the MyAnimeList button until MAL ids are stored (schema change).

`import_library(content)` (`db/import.rs`) merges a JSON export, usually from another computer. It only adds: no unfollow, no unmark, local scores/notes/states win. The file has no episodes, so a show without a row becomes an `anilist-N` placeholder on the active site and its progress waits in `series.carried_seen_number`, a row number (`apply_carried_seen` applies it once episodes exist; linking and merging must keep it); what is sent to another device counts it. A follow carried from a row that numbers on from earlier seasons waits in `series.carried_seen_canonical` instead: the number within the season, 0 or less when only earlier seasons were seen, mapped to the destination row and applied only if it lands above 0. The command then starts the background library import, which links the followed ones. `sync_library_from_series` counts `carried_seen_number` in the watermark, so linking to another site keeps it. Titles with no AniList id go through `CatalogIndex` (exact only); the rest are returned by name. A new export field needs `#[serde(default)]` and its merge rule here.

**Pairing with a code** (`pair/`, `commands/pair.rs`, transport `pair`; screen `views/settings/PairPanel.tsx`). The device that shows
the code is the host: it keeps the shared document in `<app data>/paired` and syncs with it as with a folder; the others are
clients whose `PeerRemote` (a `SyncRemote`) reads and writes that document over TCP 47615, so the merge is the one of `sync/`.
A device is never both. Things that bite:

- Do not turn it into two documents joined by newest stamp: that loses progress, as a conflict is decided by `merge` with the base of
  the last sync (the highest episode wins), and only one document allows that.
- The code goes through SPAKE2 and is worth five guesses, spent **before** each check; the lasting key then protects a Noise
  `NNpsk0` channel. Only private addresses are answered. The keys are in `settings.sync_pairing`, sealed by `secure_store`.
- A client asks every 30 s (`Peek`) and syncs only if the document changed or either side has writes since its last sync
  (`Db::changes`), and every 10 minutes anyway. The host syncs itself before answering `Get` and after a `Put`.
- The other device being off (`pair:offline`) is not recorded as an error. Errors are tags with words in `lib/pairing.ts`.
- Android can only type a code: hosting needs broadcasts it does not deliver to apps by default.
- `AOT_PAIR_PORT` keeps two copies on one computer away from the installed app; `npm run test:e2e` pairs two that way.

**Watch dates** (`db/watch_dates.rs`). The JSON (`watched_on`, `read_on`, `novel_log`) and the device sync (`ShowRecord.dates`)
carry when each episode was watched, by canonical number. They wait in table `carried_dates` while the episode is not here (a
finished show is never looked up on a site), statistics count them from there (`deduplicated_marks`), and `apply_watch_dates`
moves them to the episode once it exists. Of two dates the earliest wins, which also repairs what an import before 1.1.0
stamped with its own day. Progress copied from another site or computer goes through `set_seen_undated`: never stamp it with
now, it would count as a day of watching. Manga does not travel in the device sync, only in the JSON.

### First run

`views/Onboarding.tsx` asks the language and goes on to `views/Starter.tsx` ("what have you seen?") while the site is scanned behind it; the scan is awaited only when saving (`add_titles` needs a source). If no site opens, going back to the language keeps what was marked: both steps stay mounted.

- `prepare_catalog` (`commands/first_run.rs`) imports the published snapshot when onboarding appears. Await it before `runCatalogMaintenance`: a sync that finds another one running returns at once, and `maybe_sync_catalog_incremental` would count that as done for 12 h. `App.tsx` links the scanned series right after it; the maintenance links only after minutes of paced requests.
- `db/starter.rs` groups the catalogue by PREQUEL/SEQUEL into sagas (OVAs and specials only when there is nothing else), off the database lock, kept in `StarterCache`. `lib/starter.ts` turns the marks into titles. "Seen" on a part still coming out follows it with what has aired marked, never "seen".
- `list_import.rs` reads AniList (`MediaListCollection`) and MyAnimeList (`load.json`, 300 a page; an unknown user and a private list both answer 400), or MyAnimeList's export. MyAnimeList ids become AniList ids through `idMal_in`. 0 is "no score".
- Everything is an `AnimeExport` saved by `import_library`. A completed show is `watched_externally` and not followed, or each one would be searched on the site.
- `spawn_library_import` looks up what is followed: shows being watched first, paused and dropped last, `series-episodes` after each one. A call while it runs makes it go again (`library_import_again`). What is being watched and is on
  no site yet is searched on the other sites too, once a session (`looked_everywhere`).

### Related titles and saga

`Db::related_titles` (`db/extras.rs`) gives a title page both rows at once: the saga (everything reachable through the PREQUEL/SEQUEL edges of `anilist_catalog_relations`, read from both ends, by start date, the title itself included, empty under three) and the other relations, without what the saga already shows. It is local except for the relations AniList adds on demand.

### Own score and note

`series.user_score REAL` (0-10 in half steps, NULL = none) and `user_note TEXT` (<= 2000 characters, counted as chars,
empty = NULL), the same two on `manga`. `db/scores.rs` validates (`validate_score`, `normalize_note`) and writes; the
commands are in `commands/scores.rs` (`set_series_score`/`set_series_note`/`set_manga_score`/`set_manga_note`, the
`get_*_review` readers and `anime_score_stats`/`manga_score_stats`), each with a 1:1 wrapper in `api.ts`. Anime writes
**every row of the canonical group** (`canonical_series_ids`), never just the active site's row; reads take any non-null
value of the group, and `list_library` carries `user_score`/`user_note` per group. Stats count one score per canonical
show. The detail pages use `components/ScoreNote.tsx` (debounced save plus save on blur, keyed by title id), statistics
use `components/ScoreStatsCard.tsx`, the library sort is `lib/userScore.ts` `byScore` (unscored last). Taste: a followed
show's weight in `get_genre_affinity_across_sites` and `get_taste_signals_across_sites` is `scores::taste_weight`
(flat +2 unscored, else -1.5 at score 0 to +3 at score 10); AniList's `average_score`
quality term is untouched. Writes bump `total_changes()`, so `read_memo.rs` drops its cached answers.

### Web cache

`commands/web_cache.rs` `cached(app, key, ttl, fetch)` keeps AniList answers (manga shelves, genres, details) in table `web_cache` (1500 rows). A stored answer returns at once; if older than its TTL it is fetched again in the background and event `web-cache-refreshed` (the key) tells the view to reload (`useWebCacheRefresh`). The manga home asks for all its shelves in one aliased GraphQL request (`browse_home`).

### Read memo

`read_memo.rs` keeps the last JSON of the heavy reads (Pending and its count, the library, airing, both statistics pages, the
catalogue's filter lists, the taste behind the deck) until `Db::changes()` moves, the minute changes (a quarter
of an hour for all but Pending, the library and airing, `HeavyRead::now`) or the scope differs. It
relies on the app writing through the single `state.db` connection: a second writing connection would serve stale answers.

`commands/heavy_reads.rs` lists those reads (`reads!`, the first screens first) and, on desktop, works out again in a thread
what has gone stale, through a read-only connection (`Db::open_reader`), so that opening a screen finds the answer ready. A
new heavy read goes in that list and its command calls `answer`; it must not write. The thread only prepares what was asked
for in the last 5 minutes and has one time budget for everything (`SHARE`): a limit per read adds up to half a core
while something writes all the time. Jobs that fill in AniList's data for minutes write through `Db::quietly`, which leaves the
answers standing until the next minute, and end with `count_quiet_writes`. Never use it for something the user did.

### Stats (franchise roll-up)

`db/stats.rs` computes all stats locally (no network). The key subtlety: the scraped site splits long-runners into one `series` row per arc (One Piece, Boruto…), so stats roll up per **franchise** (`franchise_rollups` / `franchise_key`), shared by `get_watch_summary` and `get_watch_insights` so they can't disagree. Real-seen vs "Ya lo vi" catalog-estimate signals are combined by `max()`, never summed (they overlap). A colon in a title only collapses into its base franchise when that base is independently present in the user's own data (so "Re:Zero"/"Code:Breaker" don't collapse to "re"/"code"); day buckets are local-time and zero-filled to a contiguous 30-day spine.

Both statistics pages are one UI: `views/stats/StatsShell.tsx` (title, sub-tabs, loading/error, load on activation) and `InsightsLayout.tsx` (hero, heatmap/30 days, ledgers, rankings, habits), plus `StatsRings` (genre/tag cards, types), `StatsGraph` and `StatsHeatmap`. Each page only maps its data to `InsightsModel` (`StatsInsights.tsx`, `manga/MangaInsights.tsx`); wording that differs by medium lives in `views/stats/texts.ts`. Add a block to the shared layout, not to one page. Anime and manga pages are kept mounted separately from their first visit. The map stops drawing once it has settled and nobody touches it: a renderer left running kept a whole core busy, so anything that moves in it must wake it and let it sleep again.

**Manga statistics** (`db/manga_stats.rs`, `commands/manga_stats.rs`, behind the read memo): chapters of a title are its distinct numbers in the reader's languages plus marked ones, read up to the highest mark; a Completed title is read whole (at least AniList's total). Activity is only `via='user'` marks. Light novels count in volumes or chapters, never added to chapter figures; they join times, cards, title counts, graph and streak (`manga_novel_log`), not the heatmap, 30-day chart, hours or record. Times are estimates (5 min a chapter, 4 for manhwa/manhua, 4 h a volume, 12 min a novel chapter). Tags, authors, start year, popularity and chapter total come from AniList (`anilist/manga_facts.rs`, `db/manga_facts.rs`), asked in batches after the background details fill or with the page's button, and again after 14 days. Graph nodes are keyed by AniList id.

**Year in review** (`db/recap.rs`, `views/stats/YearRecapStory.tsx`, opened from `RecapBanner` on both statistics pages; the past year until the end of February). It counts watched episodes, not written-down ones: more than 4 marks in the same second (an import, "seen up to here") are `noted` and stay out of every figure, which is why its numbers are lower than the heatmap's. Shows are named and grouped by their AniList title; "seasons" started and finished are canonical groups. The hours use only marks made from Pending (`live`). `recapPages` (`lib/recap.ts`) leaves out the pages with nothing to tell and `recapType` picks the trait that stands out; the pages are in `views/stats/recap/pages.tsx` and `--recap-<page>-a/-b` in `recap.css` give each its colours (`--recap-type-*` the last two and the picture). The page turns when the CSS animation of its line ends (`onAnimationEnd`), so pausing is `animation-play-state`. The picture (`recapImage.ts`, post 4:5 and story 9:16) is a canvas; AniList's covers have no CORS header, so `local_cover` puts a copy in the covers cache and the canvas reads that one.

### Google Drive backup

`src-tauri/src/backup/` (+ `commands/backup.rs`). Backs the SQLite DB up to a hidden `appDataFolder` in the user's own Drive (OAuth **Desktop + PKCE**, loopback redirect). The OAuth **client id/secret are entered at runtime** in Settings and stored in the `settings` table (`backup::configured_client`), with compile-time env (`.cargo/config.toml`, gitignored) as a fallback — a Desktop client's secret is non-confidential by design, which is why PKCE is used. Restore stages validated bytes and swaps them in on the next startup **before `Db::open`** (`apply_pending_restore`). Both backup and restore fall back to `drive::find_backup_file` (lookup by name) when no `gdrive_file_id` is stored locally — that's what makes restore-onto-a-new-machine work. A stored id Drive answers 404 to is forgotten (`live_file_id`) and the file is looked up by name again. Only one backup runs at a time (`backup_running`): "Back up now" waits for the one uploading, the automatic one skips. The automatic one uploads when `signature_counts` changed: row and seen counts, the settings the user writes (`settings_hash` lists what it leaves out: add there any new key only the app writes) and the user's own values on rows (`user_data_hash`: follows, watch states, carried progress, scores, notes, manga and novel progress, source links picked or removed by hand). An automatic backup never replaces a file this install has neither written nor restored (`file_to_replace`; Settings says so): right after connecting a new computer that file is the only copy of the library. A restored copy gets this computer's sync identity, not the one it came with (`settle_restored`). Setup steps: `docs/google-drive-setup.md`.

### Frontend structure

`src/api.ts` is the thin typed wrapper over every Tauri `invoke` call (command names and arg casing must match the Rust commands exactly — Tauri maps camelCase JS args to snake_case Rust params). `src/App.tsx` decides what is on screen; what it does not need to know in detail is a hook in `src/app/` (series detail, manga pages, reader, Pendientes badge, Catálogo section, scroll of each tab). `src/views/*.tsx` are one file per screen (Onboarding, AiringGrid, Pending, Library, SeriesDetail, Settings, Catalog, Stats + StatsGraph/StatsInsights/StatsRings, ProgressBar) plus `src/views/Descubrir/` (the swipe-deck discover feature). 

**Anime and manga screens are built from the same components; only the data and the words differ.** Library:
`components/library/` (`LibraryFilterBar`, `GenreFilter`) and `BatchBar`. Pending: `PendingBlock`. Catalogue:
`components/catalog/` (`HeroBanner`, `Shelf`, `FilterDrawer`, `Results`, `useCatalogFilters`). Title page:
`components/detail/` (`DetailFacts`, `DetailGenres`, `StatusChips`, `RelatedRow`), `ScoreSteps` and `SeriesAbout`; both
pages keep one order: state, what to do first, progress, facts, score. Also `SearchField`, `Skeletons`, `LoadFailed` (a
screen that could not be read says so and offers to try again: never an empty state) and `Icon` (`<Icon name>` for every
symbol: a character like ↻ or ▶ changes with the fonts of the computer). Change the shared component, never one mode's screen; `styles/parity-*.css` holds only what one mode has and
the other lacks. The manga catalogue's results are AniList requests (`manga_catalog_page`, `anilist/manga_filter.rs`, kept in
`web_cache`): filters picked in a row are sent as one, and `manga_follow` takes the card's data (`known`) instead of asking again.
In a grid a click opens the title. Selecting is a mode of its own (`lib/useSelection.ts` and `SelectToggle`), with its `BatchBar`
pinned under the grid inside a `.select-stack` (no poster moves). `catalog/catalogView.ts` says what to show while the answer to new
filters is on its way: what was there, dimmed, never as if it were the new results.

**Long lists mount gradually** (`lib/useGradual.ts`, `components/GradualGrid.tsx`): the first rows at once, the rest over the next
frames, sliced from one array of elements so React skips what it already has. Give it a `resetKey` that changes with the tab, sort
and filters. Pending slides its blocks to their new place with `useFlipList` (transform only) after `fadeAway` removes one.
Never call the setter of the gradual count while rendering to start it over: it is worked out from the key. A list read again
goes through `keepSame` (`lib/keepSame.ts`), which gives back the old object for every row that did not change, and the cards
are `memo`: one episode marked draws one card.
`lib/intl.ts` keeps `Intl` formatters: never build one per cell or call `toLocaleDateString` in a list. Quick search (Ctrl+K,
`views/QuickSearch.tsx`, ranking in `lib/quickSearch.ts`) reads the library, the manga library and the local catalogue only.
Measure frames on a production build: React's dev runtime alone makes a big list look 5 times slower.

`src/styles.css` is a single hand-written design system — a full token set (spacing/color/radius/shadow **and** type scale `--fs-*`, weights, motion durations, focus ring), light + dark themes via `data-theme`, on a bundled **Inter variable** font (`@fontsource-variable/inter`, latin + latin-ext only, declared in `styles/fonts.css`, not a CDN). The brand accent is the logo's **red** (`--accent`/`--accent-solid`) in both themes; `--danger` stays a distinct rose. No component library, no Tailwind. What cannot be undone asks in its own place with `components/ConfirmButton.tsx`; what can be, acts at once and offers the undo. Views carry **no static inline styles** — every fixed value is a class/token; only data-driven values (computed widths/colours) are inline.

`src/i18n/` is a dependency-free catalog layer: `catalog/es.ts` is the source of truth for the key set, and `catalog/en.ts` + `catalog/ca.ts` (English, Catalan) are typed against `Messages` so a missing key is a `tsc` error. Counts use `{count|one|other}` in the catalog text (singular only for 1), e.g. `{count} {count|serie|series}`. Adding a language = one `catalog/xx.ts` + one entry each in `LANGS`/`CATALOGS`/`isLang` + a locale in `lib/formatNumber.ts`.

**Wording.** Plain words, the same one for the same thing: a streaming place is a "web" (es, ca) or a "site" (en), never
sitio, fuente or mirror; anime is "show(s)" in English and what was seen is "watched"; failures read "No se ha podido…",
"No s'ha pogut…", "Couldn't…"; Catalan buttons are imperatives (Tanca, Desa); quotes are « » in es and ca, “ ” in en, and a
text that names a button quotes it exactly. Genres are stored and filtered by AniList's English names and shown through
`lib/genreLabel.ts` (also the themes of `distinct_catalog_genres`: a new one there needs its label); other AniList tags stay
in English.

The logo is `src-tauri/app-icon.png` (AOT monogram, red on white, rounded); the full icon set is regenerated from it via `npx tauri icon`. The Windows exe embeds the icon at **compile time** via `build.rs` (`tauri_build`) — changing `icons/icon.ico` may need a forced relink (`touch src-tauri/build.rs`) and a Windows icon-cache refresh for the new icon to show on the taskbar/desktop.

Every screen panel in `App.tsx` sits inside `components/ErrorBoundary.tsx`: a render crash shows a small card (Reload remounts the view, Copy details) and leaves the top bar and tabs alive. `main.tsx` installs `lib/errorReport.ts` global `error`/`unhandledrejection` handlers; there is no frontend-to-file-log command, so they only `console.error`.

**Guided tour** (`views/Tutorial.tsx`, steps in `lib/tutorial.ts`): `TOURS.anime` and `TOURS.manga`, drawn over the app without blocking it. A step rings the first selector found on screen (`data-tour`, `data-series`, `data-item`, class names of Pending and the detail hero: renaming one breaks a step silently, so walk the tour in the sandbox with `--empty` after touching them) and completes on what the user really does: `api.ts` wrappers call `announce` (`lib/userActions.ts`) once the backend accepts the action, or `doneWhen` watches the app state. Each tour is shown once by itself (anime after onboarding or an update, manga on the first switch to that mode).

**Episodes right after following**: `set_followed(true)` spawns a read of that one series page (`spawn_series_episodes`) and emits `series-episodes {series_id, episodes|null}`; `load_series_episodes` does the same on demand for a series page never scanned. `find_episode_sources(episode_id)` asks every other site that lacks this episode at once (25 s each; a site with a list read in the last 30 minutes is skipped) and emits `episode-sources` as rows are linked.

**Opening a title** (`lib/viewTransition.ts`): the picture of the new page is taken when it calls `pageSettled()`, or after
140 ms. A page that opens through it must call that once its first data is on screen, or it appears half drawn and jumps.

**View transitions on Linux**: with `WEBKIT_DISABLE_DMABUF_RENDERER` or `WEBKIT_DISABLE_COMPOSITING_MODE` set (common on VMs and some NVIDIA setups, and in the headless sandbox) WebKitGTK's web process segfaults in a view transition, so `lib.rs` removes the API there and `viewTransition.ts` falls back. Set `WEBKIT_DISABLE_DMABUF_RENDERER=0` to see the transitions in the sandbox.

Scan/refresh progress is pushed from Rust via Tauri events (`refresh-progress` for per-series X/Y progress, `scrape-stage` for sub-steps; `catalog-sync-progress`, `catalog-backfill-progress`), consumed by the relevant views — no polling from the frontend. Pending reloads its list on the last `download-progress` event of each download (`lib/downloadEvents.ts`): "Watch" opens the file or the site depending on the stored state. `App.tsx` guards its startup effect with a `useRef` flag against React StrictMode's dev-only double-invoke, and keeps Stats mounted (hidden via CSS) once visited to preserve the 3D graph's three.js/d3-force state. `refresh` returns an error when the listing scan fails and no series page loads (offline or site down), after starting the manga check; the progress widget shows it without needing hover. Without a listing it stops after a few series pages in a row that do not load (`refresh_plan::give_up`) instead of trying every one. A failed `scan_airing` (and `rescan_airing` outside the refresh button's chain) ends the widget with the same error event, so an offline first run does not sit at 0 % until the inactivity watchdog. A `chained` `scan_airing` (another site follows) stays silent when it fails, and Onboarding hides the widget's error state (`quietErrors`) because it reports failures inline.

<!-- ai-hub:delegation:start -->
## Delegation (orchestrating agents only)

If you are the orchestrating agent (Claude, Codex, ...) and not a dispatched worker (a prompt with
Task and Dispatch IDs): when the work is worth it (more than ~3 files, lots to read, or parallelisable; small edits stay inline) and the model quota is not exhausted, investigate and
implement through `agy` (or `copilot`) workers, following the `agent-delegation` skill
(`~/.claude/skills/agent-delegation/SKILL.md`) on top of Orca `orchestration`. Full rule: `~/Documents/GitHub/ai-hub/rules/delegation.md`.
<!-- ai-hub:delegation:end -->
