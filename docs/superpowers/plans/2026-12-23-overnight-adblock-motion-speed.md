# Overnight pass: ad blocking, motion, speed, small defects (2026-12-23)

Base: `develop` at `c0d4e31` (v0.39.0). The author asked for free improvements (UI, animation, backend, speed, ad
blocking), all of it merged into `develop`, with no release. No schema migration and no sync-format change in this pass.

## Tracks

### A. Ads inside embedded players (`feature/iframe-ad-blocking`)
Cause of the ads left in Hoshi and Mp4upload (#311): `ad_block.rs` registers its filter with
`AddWebResourceRequestedFilter`, which WebView2 raises only for the main frame and same-origin iframes. Players live in
cross-origin iframes, so none of their requests is checked.
1. Use `AddWebResourceRequestedFilterWithRequestSourceKinds` (fallback to the old call).
2. Register before the first navigation.
3. Evaluate each request against the frame that made it, not the top page.
4. The engine never blocks media, manifests or segments: only the host list may.
5. Pop-up and click-hijack guard in every frame.
6. Check with a request log on real players that ads are cancelled and the video still plays. This gates the merge.

### B. Motion and interface (`feature/fluid-motion`)
Audit the existing helpers first, then improve the most used flows. Transform and opacity only, interruptible, reduced
motion respected. Measured at 940 px and 1280 px, light and dark, in the three languages.

### C. Backend latency (`chore/hot-command-latency`)
Only changes with a before and after number on a copy of the real database.

### D. Small defects listed in #311 (`fix/minor-findings`)
Countdown on finished shows, endless "Updating 0 %" offline, technical error in "Choose another site", clipped search
placeholder, inflated manga pending.

## Result
All merged into `develop` on 2026-12-24, nothing released. From #319 on nothing was in the plan.

| PR | What |
| --- | --- |
| #315 | Track D, the minor findings of #311 (the inflated manga pending stays open) |
| #316 | Track B: fluid motion, quick search (Ctrl+K), next-episode button |
| #317 | Track A: ad blocking inside embedded players |
| #318 | Track C: backend latency |
| #320 | "Dr. STONE" season 2 was linked to season 1 again on every start |
| #319 | Watch progress: resume, and the question at the end of an episode |
| #321 | Skip the intro and the credits (AniSkip) |
| #322 | "Continue watching" on Pending |
| #323 | The year in review |
| #324 | "What do I watch?", a list that fits in the time there is |
| #325 | Title pages lit by their cover |
| #326 | The saga of a title in the order it came out |
| #328 | Resume with JW Player, blank viewer, reload in the credits, a jump in Pending |
| #329 | The viewer opens the server last watched on, and shows the servers' names |
| #330 | The ad buttons in YourUpload's player |
| #331 | Accents in the synopses of TioAnime and MonosChinos |

Measured on a copy of the real library:

- Longest frame, production build: Library "All" 158 to 18 ms, back to Pending from Statistics 67 to 24 ms.
- Requests the ad filter sees on 8 player pages: 383 to 692. Clean and playing: VOE, Mixdrop, Streamtape, Mp4upload, Magi,
  GogoAnime. Not tested: Filemoon and AnimeYT (human check), Doodstream (did not resolve).
- Database layer, release build, ms: startup linking 1300-1650 to 640-870, discover deck 700-840 to 385-420, progress sync
  175-210 to 90-140, insights 300-370 to 230-255.
- Intro and credit times exist for 20 of 25 sampled followed titles.

The release build was tried on a copy of the real database at the end: Continue watching, resume, skip credits, the question at
the end, the next episode, the remembered server, a row of the plan, a title of the saga, the year in review and its picture. That run found the JW Player bug of #328, which headless tests with
a fake video had not.

Left as it was: `Db::open` takes 120-160 ms on the main thread at startup. It is spread over reading every title,
`sync_library_from_series` and `reconcile_completion_across_sites`; what could be saved (about 50 ms) was not worth touching the
code that keeps progress consistent.
