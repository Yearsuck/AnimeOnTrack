# Plan 2026-12-23: chapters to read offline, and a faster app

Request of the author: download manga, manhwa and light novels like episodes, and make the app as fast as possible.

## Offline chapters
- [x] Queue, worker, files and cleanup (`commands/reading_downloads.rs`, `db/reading_downloads.rs`, `manga/pages.rs`,
  `novel/cache.rs`).
- [x] Title pages, Pending (per chapter and "the next N of each title"), Settings > storage, manga tour.
- [x] Anime and manga share the panel, the row buttons and the tile menu (`components/downloads/`, `HostMark`).
- [ ] Not tried on Windows or Android.

## Speed
Measured on the release build with a copy of the author's data (about 6,000 series, 22,000 catalogue titles), headless and
with software rendering.

| | before | after |
|---|---|---|
| `list_pending`, `pending_count`, `list_airing`, asked again with nothing written | 15-16 ms each | 1 ms |
| `list_airing_season`, asked again | 16 ms | 1 ms |
| Opening a chapter already on disk (page count + first page) | the source is asked first (174-333 ms measured) | 1-2 ms |
| Opening a new chapter | starts on click | starts when the pointer rests on Read |
| Saving a page | walks the whole cache (up to 500 MB) | walks it every 25 MB written |

What is left is not ours to cut much further: a warm start takes about 1 s from the process to Pending, of which GTK and
WebKitGTK are most, opening the database about 70 ms and the first paint 230 ms; switching tabs takes 60-150 ms, layout and
paint included. The network decides the rest.
