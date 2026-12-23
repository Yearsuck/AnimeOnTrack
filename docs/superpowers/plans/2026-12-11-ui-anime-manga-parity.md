# Anime/Manga UI parity: structural unification

Status: **approved, foundation implemented, tracks pending.** Source: UI audit of 2026-12-11. The quick
fixes from that audit shipped on `fix/ui-audit-parity`; this plan covers what rewrites most manga views.

## Why

Manga re-implemented the anime building blocks instead of reusing them, so the two halves of the app
look like two apps. Rule: structure identical, only domain semantics differ (Episodios vs
Capítols/Volums, player/trailer vs reader).

## Decisions (author, binding)

- **D1**: the planned state is labelled "Por empezar" / "Not started" / "Per començar" everywhere. Changed:
  `manga.status.planned`, `library.planToWatch` (unused key), `library.goPlan` (en only; es/ca already matched).
- **D2**: progress bars are green (`--success`). `ProgressTrack` fill and indeterminate sweep use it; the
  anime `.progress` was already green. Only current `ProgressTrack` user: the Catalog sync bar.

## Divergences (anime class = target). Re-checked 2026-12-11

Verdict: valid / changed / done.

| Area | Verdict | Anime target |
|---|---|---|
| Page shell | valid | `.page` > `.page-head` > `h2.page-title`; manga uses `.mlib`, `.mcat`, `.mstats`, bare fragment in pending |
| Card | valid | `PosterCard`; manga `.mlib-card` / `.manga-card.mcat-card` |
| Grid | valid | `.grid`; manga `.manga-grid` (defined 3x in manga.css) |
| Card menu | valid | `.card-menu-wrap` (hover-only); manga `.mlib-menu` |
| Badges / quick action | valid | `.chip.lib-ep-pill`, `.poster-badge`; foundation adds `MangaPosterCard` (pill top-left like anime, format in the meta line) |
| Progress | valid | `ProgressTrack` (green) is the single target; foundation fixed colour and aria |
| Pending | valid | `.series-block.pending-block` + header |
| Filter bar / search | changed | anime now has `.filter-bar.lib-filters > .filter-row`, `.search` with icon, collapsible panel, tri-state genres; status tabs `.seg.lib-tabs` already share classes with `.mlib-tabs` |
| Genre chips | valid | `.chip-toggle`; `.mcat-chip` left in catalog |
| Detail header | valid | `.detail-back`, `.detail-hero-grid`, `.detail-facts` |
| Chapter list | valid | `.series-block` + `.ep-row` + `.check` |
| Stats | valid | `.page.stats-page`, stats tiles; `ScoreStatsCard` already shared |
| Skeleton | valid | `.skeleton.skeleton-poster` |
| Mobile | valid | `mobile.css` coverage |
| Status chips | done (foundation) | `.md-status`/`.md-chip` are shared with anime `WatchStateChips`; moved to `styles/status-chips.css`, same class names |
| `related-nav.css`, `ScoreNote`, `ScoreStatsCard` | done | already shared |

## Progress
- Foundation: merged (#286).
- Track B, detail: merged (#287).
- Track C, pending + stats: merged (#288).
- Track A, library + catalog: merged (#291).
- Cleanup: merged (#292). Plan complete.

Left on purpose: the manga search narrows when the filter bar holds more controls, the manga empty state keeps its
"Ir al catálogo" button, and about 40 i18n keys with no literal reference were not touched (some use template keys). Open, unverified: in #291's
check two anime shelves of the mobile Catálogo stayed on skeletons (it also happens loading anime alone, probably the
QA instance's AniList budget; it did not recur in the last check of #292, though that PR's description does not record it).

Lesson from B and C: their first versions had unscoped rules (`.pending-block .pending-eps`,
`.detail-main .md-status`) that also restyled anime screens. Every rule in a `parity-*.css` sheet must sit under
the view's manga-only root class (`.manga-detail-page`, `.manga-pending-page`, `.manga-stats-page`), and each
track is measured against the anime baseline before merge (B and C were measured together with the rail fix,
merged uncommitted in the QA worktree, and the results went into each PR before it merged).

## Structure: foundation, 3 parallel tracks, cleanup

**Foundation (this PR, merged first)** owns every shared file so tracks never edit them:
`PosterCard.tsx` (`formatText`, optional `genres`, `onActivate(poster)`, `key={src}` fix for the stale
`complete` race), `styles.css` (`.ptrack` colour), `styles/status-chips.css`,
`src/views/manga/MangaPosterCard.tsx`, `src/lib/mangaPill.ts` (+ tests), and every i18n key the tracks need
(`manga.chPill`, `manga.volPill`, `mlib.progressAria`, `mlib.progressAriaVolumes`).

**Track A: library + catalog** (`MangaLibraryView`, `MangaCatalogView`, `manga-library.css`,
`manga-catalog.css`, `lib/mangaLibrary.ts`): `.page`/`.page-head`, anime filter bar, `.grid`,
`MangaPosterCard`, `Chip`/`.chip-toggle`, skeleton. Keep genre single-select first (tri-state is a
behaviour change). `rememberCover` selector moves from `.manga-cover` to the `.poster` the card passes.

**Track B: detail** (`MangaDetail`, `NovelProgress`, `manga.css` detail parts, `manga-novel.css`):
`.detail-back`, `.detail-hero-grid`, `.detail-facts`, `ProgressTrack`, `.ep-row`/`.check`, shared status chips.

**Track C: pending + stats** (`MangaPending`, `MangaStatsView`, `manga-home.css` `.mh-*`,
`manga-stats.css`): `.page`/`.page-head`, `.series-block.pending-block`, stats tiles. Manga pending keeps
its own semantics (one next chapter per title, +1, novels as compact rows).

**Cleanup PR (last)**: deletes the dead manga CSS (`.mlib*`, `.mcat-*`, `.manga-grid`, `.manga-meta`,
`.manga-enter`, `.mh-*` leftovers), `MangaCover.tsx` if unused, and unused i18n keys.

### Rules for the tracks

- Only switch markup to the anime classes/components. **Do not delete or restyle shared manga CSS**
  (`manga.css`, `manga-home.css`, ...): other tracks still use it; the cleanup PR removes it.
- Do not edit `PosterCard.tsx`, `ProgressTrack.tsx`, `styles.css`, `status-chips.css` or the i18n catalogs;
  ask for the change in the foundation instead. Keep view props stable so `App.tsx` stays untouched.
- `MangaCover.tsx` stays until the cleanup PR (pending thumbs and catalog feature still use it).

## Verification per step

`npx tsc --noEmit`, `npm test`, `node tools/check-css-tokens.mjs`, `node tools/contrast-check.mjs`,
`npm run build`, and a side-by-side screenshot of the anime and manga screen at 1440x900 and 390x844 on the sandbox.

## Second pass (2026-12-23, branch `work/parity-ui`)

The first pass gave manga the anime *classes*; each screen was still its own markup, and it had drifted. This pass makes
both modes render the same *components* (list in `AGENTS.md`, "Frontend structure").

What was different and now is not:

- **Pending**: manga showed one next chapter with +1 and a bar. Now a grid of chapters per title, with check, read, catch-up,
  sort and undo, folded after eight.
- **Library**: manga had its own filter bar with everything open, single-choice genres and no selection mode.
- **Catalogue**: manga had a small featured card, a genre chip row and no filters. Now the same hero, shelves, results grid
  with selection, and filter drawer (status, genres, format, score, dates, order), answered by AniList.
- **Title page**: manga had tabs, raw AniList status codes and related titles as text. Now one page with banner, links, state
  chips, facts, genres, progress, score, synopsis and related covers; sources in a folding panel over the chapter list.

Defects fixed on the way, in both modes: selects and number spinners were white on dark (Linux), the score placeholder was
cut, and opening a title crashed WebKitGTK when its DMABUF renderer is off (`AGENTS.md`).

Left out: novel rows in Pending (`NovelPendingList`) keep their compact form; no custom lists for manga, because anime has
none (its "Listas" are the swipe decisions).
