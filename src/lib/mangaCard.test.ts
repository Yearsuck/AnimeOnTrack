import { describe, expect, it } from "vitest";
import { fuzzyDate, mangaMetaLine } from "./mangaCard";

const t = ((key: string, p?: { count?: number }) => (p ? `${key}:${p.count}` : key)) as Parameters<typeof mangaMetaLine>[0];

describe("manga card texts", () => {
  it("shows the chapter count, else that it is still coming out", () => {
    expect(mangaMetaLine(t, { chapters: 139, status: "FINISHED", average_score: 85 })).toBe("mangaCat.chapters:139 · 85%");
    expect(mangaMetaLine(t, { chapters: null, status: "RELEASING", average_score: null })).toBe("mangaCat.releasing");
    expect(mangaMetaLine(t, { chapters: null, status: "FINISHED" })).toBe("");
  });

  it("turns a date control's value into AniList's number", () => {
    expect(fuzzyDate(Date.UTC(2020, 0, 1) / 1000)).toBe(20200101);
    expect(fuzzyDate(Date.UTC(1999, 11, 31) / 1000)).toBe(19991231);
    expect(fuzzyDate(null)).toBeNull();
  });
});
