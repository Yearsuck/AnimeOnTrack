# Wiring the four manga sources (2026-12-10)

Approved by the author on 2026-12-10 ("conecta fuentes"). Not a release: 0.31.0 is proposed after
the merge and waits for an explicit yes.

## Goal

Followed manga get chapters from MangaDex, Atsumaru and MangaTaro (English), Manga-Oni and
ManhwaWeb (Spanish), merged by chapter number.

## Contracts (first commit)

- `manga::kind::SourceKind` is the dispatch (`ALL` is also the preference order), with
  `parse`, `serves(languages)`, `image_referer()` and `MangaSource`. `canonical_number` gives one
  spelling per chapter number.
- Table `manga_source_links` and column `manga.search_titles`; methods in `db/manga_sources.rs`.
- `manga.mangadex_id` stays the MangaDex match.
- Commands: `manga_chapter_page(source, chapterId, index)`,
  `manga_chapter_page_count(source, chapterId)`, `manga_sources(mangaId)`,
  `manga_set_source(mangaId, source, enabled)`.
- Page cache: MangaDex keeps `<chapter id>/`, other sources use `<source>-<hash>/`.

## Tracks (parallel, no shared files)

**A, page download and adapters** (`manga/pages.rs`, `manga/{atsumaru,mangaoni,mangataro,manhwaweb}.rs`,
`cover_cache.rs`): send each source's `Referer`; report to MangaDex@Home only for MangaDex; accept
`avif`; recognise images served with a generic content type by their first bytes; cap the size of
every adapter response body; check the live image `Content-Type` of each site.

**B, refresh** (`commands/manga.rs`, `anilist/manga_genres.rs`, `db/manga.rs`): ask every source that
`serves` the languages and is not blocked, concurrently per title; a miss is searched again after 7
days; failures are per source, and one source failing never backs off a title that another answered;
three consecutive failures skip that source for the rest of the run; the title counts as checked when
any source answered. Chapter numbers of every source except MangaDex go through `canonical_number`.
`search_titles` (romaji, English, native, synonyms) is filled from AniList for followed titles that
lack it, including ones followed before this change, and before their first search.

**C, screens and docs** (`views/manga/MangaDetail.tsx`, `lib/mangaChapters.ts`, i18n, styles,
`README.md`, `AGENTS.md`): source name on each chapter row; preference between rows of one chapter is
readable in the app, then language order, then `SourceKind::ALL` order; a list of sources on the title
with unlink and link again.

## Not included

Picking a title by hand on a source (ManhwaWeb lists some series only under Spanish titles);
MangaFire and Comix (signed requests).

## Done when

Sandbox on `--fresh`: each source shows chapters and renders page 1 for one title; one title from two
sources has no duplicate numbers; a source that fails does not stop the others.
