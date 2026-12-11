# Anime watch states, personal score and note (plan, 2026-12-11)

Status: approved by the author on 2026-12-11 (score 0-10; Completed shows keep being checked for new seasons). Not implemented yet.

## Why

Manga got reading states in 0.31.0; anime still has only "followed" (plus "Ya lo vi" and the Discover backlog tag).
A dropped or paused show keeps being scraped and keeps filling Pending, and the only way out is unfollowing, which
loses it. Every tracker (AniList, MAL, Mihon) also has a personal score and a note; the app has neither.

## Design

**States** (same set and labels as manga, so both read alike): Watching, Planned, Completed, Paused, Dropped.
- New column `series.watch_status TEXT` (NULL = derived: followed = Watching, "Ya lo vi" = Completed, backlog `want` =
  Planned). Existing rows need no data migration: the value is derived at read time until the user picks one.
- Only Watching shows appear in Pending (the manga rule). Paused and Dropped keep their library row and progress and are
  not scraped by the refresh.
- Completed shows are still checked for a new season (author's decision): the refresh keeps scraping them, and
  - an episode above the highest one seen (sites that keep every season under one slug) puts the show back to Watching,
    so it shows in Pending, and notifies "New season of X";
  - a releasing sequel in the catalog (`Db::releasing_sequel_id` on the show's AniList id) that the user does not follow
    yet shows a "New season airing" chip in the library and the detail page, linking to the sequel, and notifies once
    per sequel (remembered in `settings`, no new table).
- The state is per franchise/AniList id, not per site row, so it follows the show across sites (the per-site scoping
  bug pattern: write it cross-site).
- Library gets the state tabs the manga library has; series detail gets the state chips.
- Notifications follow: only Watching shows notify (this covers the "mute one show" idea for free).

**Score and note**, anime and manga:
- `series.user_score REAL` and `series.user_note TEXT`; `manga.user_score REAL` and `manga.user_note TEXT`.
- Score 0-10 in half steps, shown as a number ("8.5"; author's decision); empty = no score. Note up to 2 000 characters.
- Shown in the detail pages; library sortable by score; statistics get "your average score" and a score distribution.
- Discover can weight its taste profile by the user's own scores (today it uses AniList's).

**Sync** (`sync/doc.rs` `ShowRecord`): add `status`, `score` and `note` as stamped fields merged like `backlog`
(newest stamp wins), bump `SYNC_SCHEMA_VERSION`, and keep reading older documents.

## Steps

1. Migration (main session): the five columns above, additive `ensure_column`.
2. Backend: state rules in refresh/pending/notifications, commands to set state/score/note (anime and manga), sync fields.
3. Frontend: state chips and tabs, score control, note box, library sort, stats panels; i18n es/en/ca.
4. Tests: refresh skips non-Watching shows, cross-site state, sync merge of the new fields, old sync documents.

## Not included

Importing scores from AniList or MAL (possible later with the export/import work).

## Decisions

- Score: a 0-10 number in half steps, not stars.
- Completed shows keep being checked for new seasons (see States).

## Tracks

1. Main session: migration of the five columns.
2. Track A (states): state rules in refresh, Pending, notifications and library; commands; new-season check for
   Completed; sync of `status`, `score` and `note`; state chips and library tabs.
3. Track B (score and note): commands for anime and manga, score control and note box in both detail pages, library sort
   by score, statistics panels, Discover weighting. Merged after A, rebased on it.
