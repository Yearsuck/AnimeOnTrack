# Speed, downloads, refresh indicator and motion pass (2026-12-06)

Status: wave 1 (T1, T2, T3) and T4a/T4b merged; T5 (startup latency) and the extra download-security track (T6) not started.
Base: `develop` at `ccd1eb4` (v0.27.2).
Findings come from four read-only audits done on 2026-12-06; nothing was measured yet, all
estimates are from reading code. Every track measures before and after in the debug sandbox
(`node tools/sandbox/start.mjs`, `tools/sandbox/cdp.mjs`).

## Tracks

Each track: own worktree and branch off `develop`, atomic commits, own PR into `develop`,
independent read-only review, CI green, then merge `--no-ff`. Workers never run git.
The orchestrating session validates every diff and runs the checks listed in AGENTS.md.

### T1. Stats hero totals include "Ya lo vi" (`fix/stats-ya-lo-vi-totals`)
The backend is already correct (`FranchiseRollup::episodes()` is `real_seen.max(external)`).
The bug is the two hero counters in `src/views/StatsInsights.tsx`:
- "Episodios vistos" (line ~244) shows `summary.episodes_watched` only. Change to
  `episodes_watched + episodes_watched_external`.
- "Tiempo visto" (line ~195) uses `estimated_minutes_tracked` only. Change to
  tracked + `estimated_minutes_external`.
- Reword the side notes to "of which X from Ya lo vi" in es/en/ca
  (`stats.episodesWatchedHelp`, `stats.timeWatchedExternal`).
- Check `estimated_minutes_share` denominator at `db/stats.rs:~1892`.
- Tests: new render or formatter test for the hero total; existing Rust stats tests must stay green.
- Open question: the code comment says the real-only split was deliberate. This reverses it.

### T2. Faster downloads (`fix/download-speed`)
Cause: HLS segments are fetched one at a time (`downloader.rs:376-395`), each fully buffered
before the disk write. Changes, in order of impact:
1. Fetch segments in parallel with an ordered `buffered(8)` stream, keeping per-segment retry,
   cancel check and in-order file writes.
2. Share the static `CLIENT` in `fetch_text` / `fetch_json_text` (`commands/download.rs:~1078-1140`)
   instead of building a client per call.
3. `BufWriter` (256 KB) on the single-file path (`write_body`).
4. Race the first mirrors in `resolve_media` instead of trying them serially.
5. Retry backoff with jitter that does not block the ordered window.
Needs a decision from the owner: `SLOT` Semaphore(1) to 2, and the Windows Defender scan in
`finalize` (safety behaviour, so not changed without a yes).
Verify: time one real HLS episode before and after in the sandbox; cancel and resume still work;
file plays.

### T3. Refresh indicator in a corner (`feature/refresh-corner-indicator`)
Cause of the frenetic bar: full-width sticky strip, a re-render per event, mode flips between
indeterminate sweep and determinate fill, non-monotonic ratio (total jumps 1, N, backlog),
burst events at `scan.rs:971/989`, hide timer reset on every event.
- Replace `.scanbar` with a fixed bottom-right widget: 36 px SVG ring with percent, expands on
  hover or focus into a pill with title, stage and X/Y.
- Smoothing: target ref plus a `requestAnimationFrame` exponential ease (tau about 250 ms),
  monotonic, written to `strokeDashoffset` through a ref, no per-frame React state. Label
  throttled to about 4 updates per second.
- One continuous 0-1 range: listing 0-10 %, series 10-80 %, covers 80-100 %.
- States: running, done (check, hold 900 ms, fade), error (needs a Rust error event or the
  failed `doRefresh` in `App.tsx`). Reduced motion: snap, no spin, opacity fade only.
- Rust: stop sending `total_series` as current in `scan.rs:1254/1301` and the hard-coded total 1.
- i18n: add `progress.stageEpisodes`, `progress.error`, `progress.aria` in es/en/ca.
- Keep `Stats.tsx:118-124` listener and `ProgressTrack` (Catalog sync) working.
- Visual references: look up current ring and toast progress patterns on the web before building;
  load the `animate` and `frontend-design` skills for the worker spec.

### T4. Motion and microinteractions (two tracks, after wave 1)
Pure CSS plus WAAPI, no new dependency (repo already has `pop()`, `usePresence`, `flip.ts`,
View Transitions, `slidingIndicator`). Everything transform and opacity only, gated by the
existing `prefersReducedMotion()`.
- T4a `feature/swipe-deck-gestures`: `Descubrir/SwipeView.tsx` has no pointer gesture today.
  Add pointer-capture drag, tilt and tint following dx/dy, fling on threshold or velocity,
  spring rebound on release, reuse `decide`. Files: `SwipeView.tsx`, `discover.css`.
- T4b `feature/soft-interactions`: global layer in `styles.css`: `@media (hover:hover)` guards,
  `:active` press scale on cards and icon buttons, spring easing token, cover fade-in on load,
  `decoding="async"` on all covers, `React.memo` on `LibraryCard`, Pending row collapse when
  marked seen, preload lazy chunks on idle plus skeleton fallback instead of plain "Loading".
  Optional haptics (`navigator.vibrate`) behind a setting, off by default.

### T5. Startup and hot commands (`chore/startup-latency`, after wave 1)
Move legacy migration and sync pre-checks off the `setup` path (`lib.rs:~141-150`), make hot
read commands `async` with `spawn_blocking`, cache `get_watch_*` behind a version counter.
Measure first with `cdp.mjs probe` and command timings; skip anything that does not move.

## Waves
- Wave 1 (parallel, disjoint files): T1, T2, T3. Only shared surface is the three i18n catalogs
  (different keys, trivial to merge).
- Wave 2 (parallel): T4a, T4b, T5. T4b and T3 both touch `styles.css` in different regions,
  so T4b branches after T3 merges.

## Delegation
Workers via `agy` (`gemini-4-hydrogen-high`) or Claude Sonnet/Haiku subagents, never Opus.
T1 is mostly mechanical (Haiku/Sonnet). T2 and T3 are Sonnet or agy with a written spec.
Specs forbid git writes. Git guard before accepting any worker output.

## Not in scope
Virtualization (catalog is paged at 30 rows), framer-motion or any gesture library, any change
to the real database.

## State log
- 2026-12-06 T1 merged, PR #229. Owner decision: the hero totals include "Ya lo vi" (what the user marked is true). Real data: 4484 real + 8643 external = 13127 episodes.
- 2026-12-06 T2 merged, PR #230. Owner decisions: slot 1 -> 2 (and "go further" than parallelism), Defender scan stays. Sandbox, same HLS episode: 10.3 s on `develop`, 4.2 s warm on the branch. mp4 single file: network noise (33-65 s same file), no conclusion. Review changed the mirror race to keep the preferred-host order. Open: an episode waiting for the host gate holds one of the 2 slots.
- 2026-12-07 T3 merged, PR #231 (2 commits). Review fixed: standalone scans never sent `done`, covers stage jump to 99 %, a11y, hardcoded sizes, banner overlap, `done` on error, chained `rescan_airing` (new `chained` arg), watchdog 90 s. Seen live only for a fast refresh.
- 2026-12-07 T4b merged, PR #233 (2 commits) and T4a merged, PR #234 (2 commits), both by `copilot` workers. T4b review: a syntax error (memo wrapper), touch devices losing hover-only controls, focus-ring clipping. T4a review: 3 HIGH (entry animation replay, decision on the wrong card, click after a cancelled drag), then a stuck `busyRef` when the card is swapped mid-commit. Live sandbox: Pending row collapse 47 px to 0 in about 150 ms with the write persisted; real mouse drag on the swipe card (cancel and commit). Feel not judged by a human.
- agy hit its usage limit during T3 (resets 2026-12-13); T3 was finished by a `copilot` worker in the same worktree. Use copilot or Sonnet subagents until then.

## T6 idea, needs a design before any code (owner asked: more safety even if scans take longer, reuse tools from public repos)
Options to evaluate, in order of fit: (1) pure Rust checks, no third-party binary: stricter container validation (magic bytes, MPEG-TS packet alignment, MP4 box sanity), reject executables/scripts/archives disguised as video, size and duration sanity, per-segment checks while streaming; (2) YARA rules through a Rust crate with rules from a public repo, pinned by commit and hash; (3) ClamAV as an optional external scanner if installed (GPLv2, ~300 MB of signatures, so never bundled); (4) hash lookup against a public malware feed (sends only a file hash, needs an explicit setting). Any bundled or downloaded third-party tool: pinned version, SHA-256 verified, licence compatible with GPL-3.0-or-later, runs as a separate process, off by default until the owner agrees.
