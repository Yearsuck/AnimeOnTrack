import { describe, expect, it } from "vitest";
import type { Manga, MangaLibraryItem, NovelProgress } from "../api";
import { cycleGenre, NO_GENRES } from "./genreFilter";
import {
  applyFilters,
  genreOptions,
  NO_FILTERS,
  parseStored,
  sortItems,
  statusOf,
  tabCounts,
  visibleItems,
  withNovelCounts,
} from "./mangaLibrary";

let n = 0;
function item(over: Partial<Manga> = {}, rest: Partial<MangaLibraryItem> = {}): MangaLibraryItem {
  n += 1;
  const manga: Manga = {
    id: n,
    anilist_id: n,
    mangadex_id: null,
    title: `T${n}`,
    title_native: null,
    cover_url: null,
    country: "JP",
    status: null,
    followed: true,
    last_checked_at: null,
    last_fetch_failed_at: null,
    reading_status: "reading",
    genres: [],
    ...over,
  };
  return { manga, read_count: 0, total: 10, unread: 0, last_read_at: null, next_number: null, ...rest };
}

describe("mangaLibrary helpers", () => {
  it("falls back to reading for an unknown status", () => {
    expect(statusOf(item({ reading_status: "weird" }))).toBe("reading");
    expect(statusOf(item({ reading_status: undefined }))).toBe("reading");
    expect(statusOf(item({ reading_status: "dropped" }))).toBe("dropped");
  });

  it("treats a light novel by the chapters read", () => {
    const manhwa = item({}, { read_count: 1, total: 209, unread: 208 });
    const novel = item({}, { total: 0 });
    const read: NovelProgress = {
      manga_id: novel.manga.id, read: 5, unit: "chapter", unit_chosen: false, volumes: null, chapters: 334, total: 334,
    };
    const all = withNovelCounts([manhwa, novel], new Map([[novel.manga.id, read]]));
    const titles = (list: MangaLibraryItem[]) => list.map((it) => it.manga.title);
    expect(titles(applyFilters(all, { ...NO_FILTERS, onlyNew: true }))).toEqual(titles([manhwa, novel]));
    expect(titles(sortItems(all, "progress"))).toEqual(titles([novel, manhwa]));
    const done = withNovelCounts([novel], new Map([[novel.manga.id, { ...read, read: 334 }]]));
    expect(applyFilters(done, { ...NO_FILTERS, onlyNew: true })).toEqual([]);
  });

  it("counts per tab", () => {
    const c = tabCounts([item(), item({ reading_status: "planned" }), item({ reading_status: "planned" })]);
    expect(c).toMatchObject({ reading: 1, planned: 2, completed: 0, all: 3 });
  });

  it("filters by query, format, genre and new chapters", () => {
    const a = item({ title: "Berserk", genres: ["Action"] }, { unread: 2 });
    const b = item({ title: "Solo Leveling", country: "KR", genres: ["Action", "Fantasy"] });
    const all = [a, b];
    expect(applyFilters(all, { ...NO_FILTERS, query: " bers" })).toEqual([a]);
    expect(applyFilters(all, { ...NO_FILTERS, format: "manhwa" })).toEqual([b]);
    expect(applyFilters(all, { ...NO_FILTERS, genres: cycleGenre(NO_GENRES, "Fantasy") })).toEqual([b]);
    expect(applyFilters(all, { ...NO_FILTERS, onlyNew: true })).toEqual([a]);
    expect(applyFilters(all, NO_FILTERS)).toHaveLength(2);
    const over = item({ status: "FINISHED" });
    const going = item({ status: "HIATUS" });
    expect(applyFilters([over, going], { ...NO_FILTERS, publication: "finished" })).toEqual([over]);
    expect(applyFilters([over, going], { ...NO_FILTERS, publication: "releasing" })).toEqual([going]);
  });

  it("sorts by recent with never-read last", () => {
    const old = item({ title: "B" }, { last_read_at: "2026-01-01" });
    const fresh = item({ title: "A" }, { last_read_at: "2026-02-01" });
    const never = item({ title: "C" });
    expect(sortItems([never, old, fresh], "recent")).toEqual([fresh, old, never]);
  });

  it("sorts by title, unread and progress", () => {
    const a = item({ title: "b" }, { unread: 1, read_count: 9, total: 10 });
    const b = item({ title: "a" }, { unread: 5, read_count: 1, total: 10 });
    expect(sortItems([a, b], "title")).toEqual([b, a]);
    expect(sortItems([a, b], "unread")).toEqual([b, a]);
    expect(sortItems([b, a], "progress")).toEqual([a, b]);
  });

  it("does not mutate the input", () => {
    const list = [item({ title: "z" }), item({ title: "a" })];
    const copy = [...list];
    sortItems(list, "title");
    expect(list).toEqual(copy);
  });

  it("scopes visible items to the tab", () => {
    const r = item();
    const p = item({ reading_status: "planned" });
    expect(visibleItems([r, p], "planned", "title")).toEqual([p]);
    expect(visibleItems([r, p], "all", "title")).toHaveLength(2);
  });

  it("lists genres once, sorted", () => {
    const g = genreOptions([item({ genres: ["B", "A"] }), item({ genres: ["A", "C"] })]);
    expect(g).toEqual(["A", "B", "C"]);
  });

  it("parses stored values defensively", () => {
    expect(parseStored("title", ["recent", "title"] as const, "recent")).toBe("title");
    expect(parseStored("nope", ["recent", "title"] as const, "recent")).toBe("recent");
    expect(parseStored(null, ["recent", "title"] as const, "recent")).toBe("recent");
  });
});
