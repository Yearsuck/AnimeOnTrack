import { describe, expect, it } from "vitest";
import type { MangaLibraryItem, NovelProgress } from "../api";
import { mangaPill, mangaProgressCounts } from "./mangaPill";

function item(over: Partial<MangaLibraryItem> = {}): MangaLibraryItem {
  return {
    manga: { id: 1, anilist_id: 1, title: "T" } as MangaLibraryItem["manga"],
    read_count: 0,
    total: 0,
    unread: 0,
    last_read_at: null,
    next_number: null,
    ...over,
  };
}

function novel(over: Partial<NovelProgress> = {}): NovelProgress {
  return { manga_id: 1, read: 0, unit: "volume", unit_chosen: false, volumes: 10, chapters: null, total: 10, ...over };
}

describe("mangaPill", () => {
  it("chapter pill from the next chapter number", () => {
    expect(mangaPill(item({ next_number: "12", read_count: 11 }))).toEqual({ kind: "chapter", number: "12" });
  });
  it("novel in volume unit reads the counter as volumes", () => {
    expect(mangaPill(item(), novel({ read: 3, unit: "volume" }))).toEqual({ kind: "volume", number: "3" });
  });
  it("novel in chapter unit reads the counter as chapters", () => {
    expect(mangaPill(item(), novel({ read: 120, unit: "chapter", total: null }))).toEqual({
      kind: "chapter",
      number: "120",
    });
  });
  it("chapter 0 (a prologue) is a real chapter; an empty number is not", () => {
    expect(mangaPill(item({ next_number: "0" }))).toEqual({ kind: "chapter", number: "0" });
    expect(mangaPill(item({ next_number: "" }))).toBeNull();
  });
  it("nothing read gives no pill", () => {
    expect(mangaPill(item())).toBeNull();
    expect(mangaPill(item(), novel({ read: 0 }))).toBeNull();
  });
});

describe("mangaProgressCounts", () => {
  it("uses real chapter counts", () => {
    expect(mangaProgressCounts(item({ read_count: 3, total: 12 }))).toEqual({ value: 3, max: 12 });
  });
  it("novels use their own counter and total", () => {
    expect(mangaProgressCounts(item(), novel({ read: 4, total: 10 }))).toEqual({ value: 4, max: 10 });
  });
  it("novel without total has no max", () => {
    expect(mangaProgressCounts(item(), novel({ read: 4, total: null }))).toEqual({ value: 0, max: 0 });
  });
});
