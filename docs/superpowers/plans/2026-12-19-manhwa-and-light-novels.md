# Plan 2026-12-19: read manhwa and light novels in the app

Status: **proposed, no code until the author approves the decisions below.**
Previous plans: `2026-12-09-manga-sources-research.md` (chapter sources), `2026-12-10-manga-sources-wiring.md`.

## Where things stand
- **Manhwa already opens in the reader.** AniList identity comes from a KR browse rail (`anilist/manga.rs`,
  `countryOfOrigin: "KR"`); chapters come from MangaDex (any language it holds) and ManhwaWeb (Spanish). What is missing is
  breadth: no English manhwa-only site and no Olympus.
- **Light novels have progress only.** `db/manga_novels.rs` keeps one counter (`novel_read`); no source is queried for
  `format: NOVEL` and there is no text reader.

## Probe, 2026-12-19 (plain GET, Chrome user-agent, home pages only)
| Site | Result |
|---|---|
| Mangapill, Weeb Central, Asura Scans, Flame Comics | 200 with content. Manhwa-heavy; the first two were already the picks in the sources research. |
| olympusbiblioteca.com / olympusxyz.com | Home answers 200 but the API host it points to (`panel.olympusxyz.com`) did not resolve. **Unverified**; re-check by hand before building. |
| Wuxiaworld | 200, 16 KB (probably a JS shell). Official English translations, mostly paid. Not checked further. |
| Royal Road, Scribble Hub, FreeWebNovel | 403 to plain GET (Cloudflare). Need the WebView2 scraper or are out. |
| Ranobes | 503. |

Not measured: chapter lists, image/text extraction, Spanish novel sources (none probed). AniList novel ids are the
identity; a text site has no AniList id, so matching is by title like the four non-MangaDex sources.

## Phase 1: more manhwa (S, reuses everything)
One `MangaSource` per site behind the existing trait, `SourceKind::ALL` order, `canonical_number`, same cache, same
unlink and manual-pick rules. Order: Weeb Central and Mangapill (English), then Olympus (Spanish) if its API is back.
Every adapter's client goes through `safe_dns::PublicResolver`; domain editable in Settings. Add the new sources to
`src/lib/mangaChapters.ts` and `mangaSources.ts` so source order and "not for your languages" stay in step.

## Phase 2: light novel reader (L)
1. **Source trait for text.** A `NovelSource` (search, chapter list, chapter body as sanitised paragraphs), kept apart
   from `MangaSource` because pages are text, not image URLs. Bodies are stripped to a small allow-list of tags before
   they reach the WebView (no scripts, no remote images).
2. **Storage.** Chapter text cached on disk next to `manga_cache` with its own cap and least-recently-read eviction.
   Progress stays the existing counter plus a per-chapter read mark; reading a chapter in the reader writes the same
   `manga_novel_log` delta as the manual +1, so statistics need no change.
3. **Reader view.** A text mode in `views/Reader.tsx` (or a sibling): font size, line height, width, theme follows the
   app, resume at the last paragraph, previous/next chapter.
4. **Sources.** English first; Spanish needs its own research (not started). Sites behind Cloudflare use the
   existing WebView2 scraper, one page at a time, never in bulk.
5. **Legal and safety.** Credit the site and translator group on the chapter screen, no hotlinking, rate limits per site.

## Decisions for the author
1. Order: manhwa first (recommended, small and reuses the reader), then novels.
2. Novel sources: pick one English site to start with; the probe only shows Wuxiaworld answers without Cloudflare, and
   it is mostly paid. A realistic start may be a Cloudflare site through WebView2, which is slower and more fragile.
3. Spanish novels: research as a separate step before committing to any adapter.

## Progress
- 2026-12-19: plan written; nothing built.
- 2026-12-19 (phase 2, backend only, uncommitted in a worktree): `src-tauri/src/novel/` (`NovelSource` trait, sanitiser to plain paragraphs, disk cache `novel_cache` 100 MB), three sources verified with real requests and saved as trimmed fixtures (`tests/fixtures/novel_*`): Baka-Tsuki (en, MediaWiki API), ReadNovelFull (en), TuNovelaLigera (es, Madara). Tables `novel_source_links`, `novel_chapters`, `novel_chapter_read`; commands `novel_sources`, `novel_set_source`, `novel_chapters`, `novel_chapter_text`, `novel_mark_read`, `novel_source_search`, `novel_set_source_match` with 1:1 wrappers in `api.ts`. Reading marks the chapter and the earlier ones and raises the existing novel counter. Not done: the reader view (step 3), Spanish sources other than TuNovelaLigera (novelasligera.com answered 200 with a JS "Redirecting... Loading" shell and no content to a plain GET; skynovels.net answered 302 from Cloudflare), Cloudflare-protected English sites (Royal Road, Scribble Hub, FreeWebNovel: 403), Wuxiaworld (JS shell, mostly paid, not checked further). Known limits: chapter numbers are list positions, so a site inserting a chapter mid-list shifts them; Baka-Tsuki side stories outside a `Volume` heading are not listed and many of its projects are abandoned (no links); TuNovelaLigera anti-copy markup is only dropped when the page's own CSS hides its class off-screen.
- 2026-12-19 (phase 2, reader view, frontend only, uncommitted in a worktree): `views/NovelReader.tsx` (lazy, plain-text paragraphs, font size / line height / column width in localStorage, resume scroll per chapter, prev/next, left/right/escape, mark read on reaching the end of a scrollable text or the explicit button), `views/manga/NovelChapters.tsx` on the novel detail screen (volume groups, read marks, refresh, sources panel with unlink/relink and pick by hand), helpers in `lib/novelChapters.ts`, `lib/novelSources.ts`, `lib/novelReaderPrefs.ts` with vitest tests, strings in es/en/ca. Checked: `tsc`, `npm run build`, `npm test`. Not checked: layout, keyboard, theming, Android back and safe areas (never rendered). Known limits: chapters of one number in two languages show as one row (first language wins); there is no way to unmark a chapter read (no backend command).
