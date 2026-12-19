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
const list = (chapters: NovelChapter[], read: string[] = []): NovelChapterList => ({ chapters, read });

describe("novelEntries", () => {
  it("sorts oldest first, numerically", () => {
    const e = novelEntries(list([ch("10"), ch("2"), ch("1")]));
    expect(e.map((x) => x.number)).toEqual(["1", "2", "10"]);
  });
  it("keeps the first row of a repeated number and flags read marks", () => {
    const e = novelEntries(list([ch("1", null, "es"), ch("1", null, "en"), ch("2")], ["1"]));
    expect(e).toHaveLength(2);
    expect(e[0].chapter.language).toBe("es");
    expect(e[0].read).toBe(true);
    expect(e[1].read).toBe(false);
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
