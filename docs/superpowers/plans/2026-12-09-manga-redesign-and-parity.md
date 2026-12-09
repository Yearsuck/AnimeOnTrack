# Manga: redesign and parity with anime (library, catalogue, statistics)

Status: **plan, awaiting the author's approval. No code written.**
Date: 2026-12-09. Asked by the author: the manga UI is not good enough ("hay que mejorarlo mucho"), manga needs reading statuses, and the Library, Catalogue and Statistics screens must work for manga too. New sources to evaluate: MangaFire, manga-oni.com, manhwaweb.com, comix.li, and the list at everythingmoe.com/section/manga. The name comes later.

Mockups (Claude Design, private): https://claude.ai/artifact/Tsus8do3CZd7rpAxEpj3kT (Pending, Library, Catalogue, Statistics, Detail, phone).

## What is wrong today

Manga is a thin layer: `MangaLists.tsx` draws one pending list, one flat grid and a search box. The anime side has status tabs, filters (format, genre, status), sorting, selection, a discovery catalogue, franchise statistics and a graph. Manga has none of it, and the visual language (rows with a button each, plain covers) is far from the anime screens.

## Design decisions

1. **Cover first.** Covers carry the information: format tag, unread badge, thin read-progress bar at the base. Same tokens and component classes as anime, no new colour literals (the CSS ratchet stays at its baseline).
2. **Pending** becomes "Seguir leyendo": large cards for the series with new chapters (progress bar, Leer, +1), then a compact list for the rest.
3. **Library** gets the five reading states as tabs with counts: Leyendo, Planificado, Completado, En pausa, Dropeado; filters for format, genre, chapter language and "with new chapters"; search; sort.
4. **Catalogue** for manga: search plus rails (popular, trending, manhwa in progress, new releases) and genre chips, all from AniList; a "Seguir" button on the featured card and on a long press / secondary action on cards.
5. **Statistics** for manga: chapters read (30 days / year / all), series in progress, estimated time, a per-day heatmap, genres, format split, most read.
6. **Detail**: hero tinted from the cover, status selector, facts (score, read, new, languages), tabs Capítulos / Detalles / Relacionados / Dónde leer.
7. **Phone**: same screens, bottom bar, 44 px targets, +1 with Undo above the bar.

## Data work (backend)

| # | Change | Notes |
|---|---|---|
| D1 | `manga.reading_status` column (`reading`, `planned`, `completed`, `paused`, `dropped`), migration with default `reading`; commands `manga_set_status`, include status in `manga_list_followed`. | Following with no chapter picked = `reading`. "Planificado" must not trigger the chapter refresh budget (cheap rows). Auto-complete when the last chapter of a finished series is read: suggested, not forced. |
| D2 | Library payload: per manga read count, total, unread, last read, so covers can show the bar and badge without N calls. | One query, indexed on `manga_id`. Test at real size. |
| D3 | Catalogue commands from AniList: trending, popular, releasing by country (KR/CN/JP), newly released, genre list. | AniList rate gate (interactive priority). Cache per rail for the session. |
| D4 | Statistics: chapters per day, per genre, per format, most read, streak. | Needs a trustworthy "read at": today `manga_progress.read_at` is also set by the backfill when the author follows from chapter N. Add a column `via` (`user`, `backfill`) or a nullable `marked_at` and count only user marks, like the anime hourly chart. Existing rows: unknown, start empty. |
| D5 | Genres on followed manga (from AniList detail), stored once. | Needed for filters and statistics. |

## Frontend work

F1 shared pieces (`MangaCard`, `StatusTabs`, `FilterBar`, `Rail`), F2 Pending, F3 Library, F4 Catalogue, F5 Statistics, F6 Detail, F7 phone pass, F8 reader polish (HUD with chapter picker and fit mode, configurable strip gap, double-page mode in landscape).

## Tracks and waves

- **Wave 1 (parallel, no shared files):** D1+D2+D5 (db/manga.rs, commands), D3 (anilist/manga.rs), D4 migration and queries (db/stats-side file for manga).
- **Wave 2 (parallel after Wave 1 lands):** F2+F1, F3, F4, F5 (each its own view file; shared `MangaCard` first).
- **Wave 3:** F6, F7, F8, then an interaction test pass in the Windows sandbox and the Android emulator at 1440x900 and 390x844.
- **Sources (independent track):** see below.

Each track: own worktree and branch, implementation, independent review, fixes, CI green, merge into `develop` with `--no-ff`. Delegation: Antigravity quota is out until 2026-12-15 and Copilot returns 403, so Sonnet subagents.

## Sources (phase 2b)

Research notes: `2026-12-09-manga-sources-research.md`, plus the sites the author named (MangaFire, manga-oni.com, manhwaweb.com, comix.li) and the everythingmoe list, probed in a second pass (results appended there). Rules: one `MangaSource` implementation per site, base URL editable, images fetched by the backend with the site's Referer and cached under the same rules, a source is added only if a plain request returns the data or its JSON API does; no embedded browser scraping for manga unless a site gives no other way (the author decides).

## Not verified / risks

- The mockups use drawn gradients instead of real covers and were not checked on a device.
- Statistics depend on D4: until it ships, manga stats start empty.
- Genre filters need D5 data for already followed titles: a one-time background fill.
- MangaFire scrambles page images and asks for a token; if the probe confirms it, it is the most expensive source and the last to build.

## Decisions needed from the author

1. Approve this plan (or change the tabs/sections above).
2. Which sources, in order, from the probe results.
3. Whether "Planificado" manga should appear in Pending (default: no, only in the Library tab).

## API contract (fixed so backend and frontend tracks run in parallel)

Rust structs are `serde::Serialize`, snake_case; `api.ts` wrappers use camelCase args. Existing types: `Manga`, `CatalogManga`, `PendingManga`, `MangaDetail` (see `src/api.ts`).

**D1 + D2 + D5 (track B1: `db.rs` migration, `db/manga.rs`, `commands/manga.rs`)**
- Migration: `manga.reading_status TEXT NOT NULL DEFAULT 'reading'` (values `reading|planned|completed|paused|dropped`), `manga.genres TEXT NOT NULL DEFAULT '[]'` (JSON array of AniList genre names, fill from the detail fetch on follow and by a background fill for existing rows).
- `Manga` gains `reading_status: string` and `genres: string[]`.
- `manga_set_status(manga_id: i64, status: String) -> ()` (validates the value).
- `manga_library() -> Vec<MangaLibraryItem>`: `{ manga: Manga, read_count: i64, total: i64, unread: i64, last_read_at: Option<String>, next_number: Option<String> }`. One query, no N+1. `total` = distinct chapter numbers in the user's languages.
- `manga_follow` takes an optional `status` (default `reading`). `planned` rows do not consume the chapter-refresh budget.
- `manga_pending` excludes everything but `reading`.

**D3 (track B2: `anilist/manga.rs`, new `commands/manga_catalog.rs`)**
- `manga_browse(rail: String, page: i64, genre: Option<String>) -> Vec<CatalogManga>`; rails: `trending`, `popular`, `manhwa`, `manhua`, `new`, `genre` (needs `genre`). 24 items per page, interactive AniList priority, session cache per (rail, page, genre).
- `manga_genres() -> Vec<String>` (AniList genre collection, cached).
- `CatalogManga` gains `average_score: Option<i64>`, `chapters: Option<i64>`, `status: Option<String>`, `format: Option<String>` if missing.

**D4 (track B3: new `db/manga_stats.rs`, `commands/manga_stats.rs`, migration for `manga_progress.via`)**
- `manga_progress.via TEXT` (`user` | `backfill`, NULL for old rows = not counted). Backfill from "followed from chapter N" writes `backfill`; every user mark writes `user`.
- `manga_stats(days: Option<i64>) -> MangaStats`: `{ chapters_read: i64, series_in_progress: i64, library_size: i64, unread_total: i64, caught_up_pct: f64, streak_current: i64, streak_best: i64, per_day: Vec<{date: String, count: i64}> (local-time buckets, zero-filled over the range, 182 days when `days` is None), genres: Vec<{name: String, count: i64}> (top 8), formats: Vec<{name: String, count: i64}> (manga/manhwa/manhua by country), top: Vec<{title: String, count: i64}> (top 5) }`. Only `via='user'` counts; a series' genres come from `manga.genres`.

**Frontend tracks** write their own `api.ts` wrappers and types exactly per this contract (append inside the manga section of `api.ts`, nothing else), and code against them. Strings go through i18n (es source, en, ca). No new colour literals outside `:root`.
