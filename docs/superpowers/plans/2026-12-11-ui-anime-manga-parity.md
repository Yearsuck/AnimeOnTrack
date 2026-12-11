# Anime/Manga UI parity: structural unification (plan, not started)

Status: **awaiting approval.** Source: UI audit of 2026-12-11 (three static auditors plus a runtime pass
on an isolated instance). The quick fixes from that audit ship on `fix/ui-audit-parity`; this plan covers
what was left out because it rewrites most manga views.

## Why

Manga re-implemented the anime building blocks instead of reusing them, so the two halves of the app
look like two apps: different card, grid, chip, search, progress bar, list rows and detail header.
The rule we want: structure identical, only domain semantics differ (Episodios vs Capítulos/Volúmenes,
player/trailer vs reader).

## Divergences to remove (anime class = target)

| Area | Anime | Manga today |
|---|---|---|
| Page shell | `.page` + `.page-head` (title row, 20px inset, max-width) | `.mlib`, `.mcat`, `.mstats`, bare fragment in `MangaPending` |
| Card | `PosterCard` (`.card`, border, `--radius`, `.card-body`, `--fs-base` title, min-height) | `.manga-card` / `.mlib-card`, borderless, `--radius-sm`, `--fs-sm` |
| Grid | `.grid` minmax(150px), 18px gap | `.manga-grid` minmax(112px), `--sp-3` |
| Card menu | `.card-menu-wrap`, hidden until hover | `.mlib-menu`, always visible |
| Badges / quick action | `.chip`, `.lib-ep-pill`, `.poster-action` | `.manga-tag`, `.mlib-badge`; no "Cap N" pill, no hover +1 |
| Progress | `.progress` / `ProgressTrack` | four variants (`.mlib-bar-track`, `.mh-bar`, `.manga-progress-fill`…) |
| Pending | `.series-block.pending-block`, sort + count header | `.mh-card` hero + `.manga-rows`, no header |
| Filter bar / search | `.filter-bar`, `.filter-row`, `.search` with icon, tri-state genres | `.mlib-bar`, `.manga-search` without icon, single-select genre |
| Genre chips | `.chip-toggle`, `.tag` | `.mcat-chip`, `.md-chip` |
| Detail header | `.detail-hero-grid`, `.detail-facts`, `.detail-back`, entrance anim, mobile shrink | `.md-hero`, `.md-facts`, `.manga-back`, 720px cap |
| Chapter list | `.series-block` + `.ep-row` + `.check` | `.manga-chapter-list li` + `.manga-tick` |
| Stats | `.page.stats-page`, stats tiles | `.mstats-kpi`, no header |
| Skeleton | `.skeleton.skeleton-poster` | `.manga-cover.loading::before`, `--manga-shimmer` |
| Mobile | `mobile.css` covers `.page`, `.grid`, `.detail-*`, `.pending-*` | only `.md-tab`; manga breakpoints 600/640/900 |

## Order (one PR each, after the watch-states work merges)

The watch-states/score plan (`2026-12-11-watch-states-and-scores.md`) edits `Library.tsx`, `Pending.tsx`,
`SeriesDetail.tsx`, `MangaDetail.tsx`, the stats views, the state chips/tabs and the i18n catalogs. Start
only after it is merged, so the two do not conflict.

1. Page shell + grid + card: manga views through `.page`/`.page-head` and `PosterCard` (add a `progressLabel`
   prop for "Cap N"/"Vol N"); delete `.manga-card`/`.mlib-card` rules.
2. Filter bar, search, genre chips: reuse the anime filter components (`components/filters/`).
3. Progress: one `ProgressTrack` everywhere.
4. Pending: manga rows as `.pending-block` with the same header.
5. Detail: manga detail on `.detail-hero-grid`/`.detail-facts`/`.detail-back`; chapter list on `.ep-row`/`.check`.
6. Stats tiles + mobile coverage, then delete the dead manga CSS.

## Verification per step

`npx tsc --noEmit`, vitest, `node tools/check-css-tokens.mjs`, `node tools/contrast-check.mjs`, and a
side-by-side screenshot of the anime and manga screen at 1440x900 and 390x844 on the sandbox.
