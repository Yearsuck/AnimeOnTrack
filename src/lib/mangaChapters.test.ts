import { describe, expect, it } from "vitest";
import type { Chapter } from "../api";
import { chapterAfter, chapterBefore, chapterList, nextUnread, readableRows } from "./mangaChapters";

const row = (number: string, language: string, id: string, external: string | null = null): Chapter => ({
  number,
  language,
  source: "mangadex",
  source_chapter_id: id,
  group_name: null,
  external_url: external,
  published_at: null,
  downloaded: false, extra: false,
});

describe("chapter list", () => {
  const rows = [
    row("2", "es", "es2", "https://example.com/2"),
    row("2", "en", "en2"),
    row("10.5", "es", "es105"),
    row("1", "en", "en1"),
    row("1", "es", "es1"),
  ];

  it("keeps one row per number, newest first, preferring in-app over language", () => {
    const list = chapterList(rows, ["1"], ["es", "en"]);
    expect(list.map((c) => c.number)).toEqual(["10.5", "2", "1"]);
    expect(list.map((c) => c.chapter.source_chapter_id)).toEqual(["es105", "en2", "es1"]);
    expect(list.map((c) => c.read)).toEqual([false, false, true]);
  });

  it("finds the next to read and the one that follows", () => {
    const list = chapterList(rows, ["1"], ["es", "en"]);
    expect(nextUnread(list)?.number).toBe("2");
    expect(chapterAfter(list, "2")?.number).toBe("10.5");
    expect(chapterAfter(list, "10.5")).toBeUndefined();
    expect(chapterBefore(list, "10.5")?.number).toBe("2");
    expect(chapterBefore(list, "1")).toBeUndefined();
    expect(nextUnread([])).toBeUndefined();
  });
});

describe("a downloaded copy", () => {
  const rows = [row("1", "es", "es1"), { ...row("1", "en", "en1"), downloaded: true }];
  const first = (...args: [string?, boolean?]) => readableRows(rows, "1", ["es", "en"], ...args)[0].source_chapter_id;

  it("opens before any other, unless another is picked in the reader", () => {
    expect(chapterList(rows, [], ["es", "en"])[0].chapter.source_chapter_id).toBe("en1");
    expect(first()).toBe("en1");
    expect(first("mangadex:es")).toBe("en1");
    expect(first("mangadex:es", true)).toBe("es1");
  });
});

describe("rows of one chapter from several sources", () => {
  const from = (source: string, language: string, external: string | null = null): Chapter => ({
    ...row("1", language, `${source}-${language}`, external),
    source,
  });
  const pick = (rows: Chapter[], languages: string[]) => chapterList(rows, [], languages)[0].chapter.source_chapter_id;

  it("prefers a row readable in the app over source order", () => {
    expect(pick([from("mangadex", "en", "https://example.com"), from("manhwaweb", "es")], ["en", "es"])).toBe("manhwaweb-es");
  });

  it("prefers the reader's language over source order", () => {
    expect(pick([from("mangadex", "en"), from("manhwaweb", "es")], ["es", "en"])).toBe("manhwaweb-es");
  });

  it("falls back to the source order whatever order the rows arrive in", () => {
    const en = ["mangataro", "atsumaru", "mangadex"].map((s) => from(s, "en"));
    expect(pick(en, ["en"])).toBe("mangadex-en");
    expect(pick(en.slice(0, 2), ["en"])).toBe("atsumaru-en");
    expect(pick([from("manhwaweb", "es"), from("mangaoni", "es")], ["es"])).toBe("mangaoni-es");
  });

  it("lists what the reader can fall back to: same language first, links out never", () => {
    const rows = [
      from("mangadex", "en", "https://example.com"),
      from("weebcentral", "en"),
      from("atsumaru", "en"),
      from("mangaoni", "es"),
    ];
    const ids = (preferred?: string) => readableRows(rows, "1", ["es", "en"], preferred).map((c) => c.source_chapter_id);
    expect(ids()).toEqual(["mangaoni-es", "atsumaru-en", "weebcentral-en"]);
    expect(ids("weebcentral:en")).toEqual(["weebcentral-en", "mangaoni-es", "atsumaru-en"]);
    expect(readableRows(rows, "2", ["es"])).toEqual([]);
  });
});

describe("extras", () => {
  const rows = (read: string[]) =>
    chapterList(
      [
        { number: "1", extra: false },
        { number: "2", extra: true },
        { number: "3", extra: false },
      ].map((c) => ({ ...c, language: "es", source: "mangadex", source_chapter_id: c.number, group_name: null, external_url: null, published_at: null, downloaded: false })),
      read,
      ["es"]
    );

  it("are never the next one to read, unless read before", () => {
    expect(nextUnread(rows(["1"]))?.number).toBe("3");
    expect(chapterAfter(rows([]), "1")?.number).toBe("3");
    expect(chapterAfter(rows(["2"]), "1")?.number).toBe("2");
    expect(chapterBefore(rows([]), "3")?.number).toBe("1");
    expect(chapterBefore(rows(["2"]), "3")?.number).toBe("2");
  });
});
