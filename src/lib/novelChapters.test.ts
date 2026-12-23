import { describe, expect, it } from "vitest";
import type { NovelChapter, NovelChapterList } from "../api";
import {
  chapterHeading,
  entryAfter,
  entryBefore,
  firstUnread,
  groupByVolume,
  markedThrough,
  novelEntries,
  novelLanguage,
  novelLanguages,
  novelSourceName,
} from "./novelChapters";

const ch = (number: string, volume: string | null = null, language = "en", title: string | null = null): NovelChapter => ({
  source: "readnovelfull",
  source_chapter_id: `id-${language}-${number}`,
  number,
  title,
  volume,
  language,
  published_at: null,
});
const list = (chapters: NovelChapter[], read: string[] = []): NovelChapterList => ({
  chapters,
  read,
  counted: 0,
  counted_unit: "chapter",
  refreshing: false,
});

describe("novelEntries", () => {
  it("sorts oldest first, numerically", () => {
    const e = novelEntries(list([ch("10"), ch("2"), ch("1")]));
    expect(e.map((x) => x.number)).toEqual(["1", "2", "10"]);
  });
  it("keeps the first row of a repeated number and flags read marks", () => {
    const e = novelEntries(list([ch("1"), ch("1"), ch("2")], ["1"]));
    expect(e).toHaveLength(2);
    expect(e[0].read).toBe(true);
    expect(e[1].read).toBe(false);
  });
  it("never mixes two languages, whose numbers mean different chapters", () => {
    const data = list([ch("1", null, "es"), ch("1", null, "en"), ch("2", null, "en"), ch("3", null, "en")]);
    expect(novelLanguages(data)).toEqual([
      { language: "es", count: 1 },
      { language: "en", count: 3 },
    ]);
    // Spanish comes first but is far behind; a choice wins while it has chapters.
    expect(novelLanguage(data)).toBe("en");
    expect(novelLanguage(data, "es")).toBe("es");
    expect(novelLanguage(data, "ca")).toBe("en");
    expect(novelEntries(data, "es").map((x) => x.number)).toEqual(["1"]);
    expect(novelEntries(data)).toHaveLength(3);
  });
  it("starts where the counter kept by hand says, until something is marked", () => {
    const rows = [ch("1", "1"), ch("2", "1"), ch("3", "2"), ch("4")];
    const read = (l: NovelChapterList) => novelEntries(l).filter((e) => e.read).map((e) => e.number);
    expect(read({ ...list(rows), counted: 3 })).toEqual(["1", "2", "3"]);
    expect(read({ ...list(rows), counted: 1, counted_unit: "volume" })).toEqual(["1", "2"]);
    expect(read({ ...list(rows, ["1"]), counted: 3 })).toEqual(["1"]);
  });
  it("is empty for no chapters", () => {
    expect(novelEntries(list([]))).toEqual([]);
  });
});

describe("groupByVolume", () => {
  it("groups consecutive chapters and starts a new group on a change", () => {
    const g = groupByVolume(novelEntries(list([ch("1", "1"), ch("2", "1"), ch("3", "2"), ch("4", null), ch("5", "2")])));
    expect(g.map((x) => [x.volume, x.entries.map((e) => e.number)])).toEqual([
      ["1", ["1", "2"]],
      ["2", ["3"]],
      [null, ["4"]],
      ["2", ["5"]],
    ]);
  });
  it("treats a blank volume as none", () => {
    expect(groupByVolume(novelEntries(list([ch("1", "  ")])))[0].volume).toBeNull();
  });
});

describe("neighbours", () => {
  const e = novelEntries(list([ch("1"), ch("2"), ch("4")]));
  it("finds next and previous by value, even across gaps", () => {
    expect(entryAfter(e, "2")?.number).toBe("4");
    expect(entryBefore(e, "4")?.number).toBe("2");
    expect(entryAfter(e, "3")?.number).toBe("4");
  });
  it("is undefined at the ends", () => {
    expect(entryAfter(e, "4")).toBeUndefined();
    expect(entryBefore(e, "1")).toBeUndefined();
  });
  it("finds the first unread", () => {
    expect(firstUnread(novelEntries(list([ch("1"), ch("2")], ["1"])))?.number).toBe("2");
    expect(firstUnread(novelEntries(list([ch("1")], ["1"])))).toBeUndefined();
  });
});

describe("misc", () => {
  it("marks through a number", () => {
    const e = markedThrough(novelEntries(list([ch("1"), ch("2"), ch("3")])), "2");
    expect(e.map((x) => x.read)).toEqual([true, true, false]);
  });
  it("heading falls back to null when the title is blank", () => {
    expect(chapterHeading({ chapter: ch("1", null, "en", "  ") })).toBeNull();
    expect(chapterHeading({ chapter: ch("1", null, "en", "Prologue") })).toBe("Prologue");
  });
  it("names sources, unknown ids pass through", () => {
    expect(novelSourceName("bakatsuki")).toBe("Baka-Tsuki");
    expect(novelSourceName("zzz")).toBe("zzz");
  });
});
