# Plan 2026-12-22: novels and manhwa that read, more titles found, speed, manga/anime parity

Request of the author: light novels and manhwa do not open or load chapters, many manga are not found, the app must be
far faster, manga and anime must look like one app, and manga statistics must match the anime ones.

## Findings (measured 2026-12-22 on a copy of the author's data)
- The followed novel (Mushoku Tensei, AniList 85470) has **no row in `novel_source_links`** and no `novel_cache`: no
  text source was ever recorded as asked. Two suspects: `load_novel` rejects a row whose `format` is still NULL (right
  after following), and the screen does not retry; and errors only go to stderr, never to `aot.log` or the screen.
- Solo Leveling: MangaDex has only external links (24 of 24 rows), Mangapill and ManhwaWeb miss, four sources have it.
  No `manga_cache` directory exists: no page was ever cached, so opening a chapter fails before the first image.
- `manga.country` is NULL for followed titles, so a manhwa is labelled manga and opens in right-to-left paged mode
  instead of the vertical strip.
- Title matching is exact against at most a few search titles: "Mushoku Tensei full version" (libread.com) or a
  subtitle/edition suffix never matches. MangaDex answers a browser User-Agent with a challenge page (our own is fine).
- The manga catalogue has no local cache: six AniList rails are loaded one after another on every visit, and the detail
  screen asks AniList every time. Anime reads a local mirror.

## Probed sites (plain GET, 2026-12-22)
| Site | Result |
|---|---|
| api.comick.dev | JSON. `/v1.0/search?q=`, `/comic/<slug>` has `links.al` = **AniList id** (exact match), `/comic/<hid>/chapters?lang=en|es-419|es`. Whether pages are served is unchecked. |
| mangakatana.com, mangahere.cc / fanfox.net, asurascans.com (`/browse?search=`), flamecomics.xyz, toonily.com, manhuaplus.com, mangaread.org, dynasty-scans.com | 200 |
| leercapitulo.co, inmanga.com, olympusxyz.com (es) | 200, search API unknown |
| libread.com (`POST /search searchkey=`), freewebnovel.com, novelfull.net / novelfull.com (`/search?keyword=`), novelhall.com, wuxiaworld.site, jnovels.com, lnori.com, noveldex.io (`/api/series`) | 200 |
| api.skynovels.net (`/api/novels?&q`) (es), cclawtranslations.home.blog | 200 |
| mangafire.to | JS shell |
| zonatmo, lectortmo, mangapark, novelcool, kaliscan | no connection |
| royalroad, ranobes, novelupdates, lightnovelpub, novelasligeras.net, mangasnosekai | 403 (Cloudflare): leave out |

## Tracks (one worktree each; the supervising session commits and merges)
1. **novels**: `src/novel/`, `commands/novel_reading.rs`, `db/novel_reading.rs`, novel views.
2. **manga-sources**: `src/manga/`, `commands/manga.rs`, `db/manga_sources.rs`, reader page loading.
3. **manga-stats**: `db/manga_stats.rs`, `MangaStatsView`, shared statistics components.
4. **parity-ui**: manga library, catalogue, detail, pending against the anime screens.
5. **speed**: database, startup, refresh, manga AniList cache, bundle.

## Progress

- 2026-12-23, manga-sources: done and merged. Ten sources (MangaKatana, LectorTMO and InManga are
  new), one tolerant matcher, all sources asked at once, the reader moves to the next source by itself. On 60 titles,
  readable title/source pairs went from 316 to 464 and titles readable in Spanish from 42 to 57 (English 60 of 60 both
  times). MangaDex entries rated erotica (Berserk, Vagabond) are asked for since 2026-12-23.
- 2026-12-23: all five tracks are merged into `Yearsuck/upgrades`, plus the guided tours (anime and manga) and the
  shorter flow around them. Novels use the shared pending block. Left: the decisions and unchecked platforms listed in
  `STATE.md`.
