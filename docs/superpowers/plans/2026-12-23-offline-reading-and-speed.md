# Plan 2026-12-23: chapters to read offline, and a faster app

Request of the author: download manga, manhwa and light novels like episodes, and make the app as fast as possible.

## Offline chapters
- [x] Queue, worker, files and cleanup (`commands/reading_downloads.rs`, `db/reading_downloads.rs`, `manga/pages.rs`,
  `novel/cache.rs`).
- [x] Title pages, Pending (per chapter and "the next N of each title"), Settings > storage, manga tour.
- [x] Anime and manga share the panel, the row buttons and the tile menu (`components/downloads/`, `HostMark`).
- [ ] Not tried on Windows or Android.

## Speed
Measured on a copy of the author's data; numbers in the PR.
