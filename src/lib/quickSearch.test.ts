import { describe, expect, it } from "vitest";
import { bestMatches, byMatch, fold, matchScore, moveActive } from "./quickSearch";

const titles = ["Is It Wrong to Try", "Re:ZERO -Starting Life-", "Zero no Tsukaima", "Pokémon", "Horizon Zero"];
const search = (q: string, limit = 9) => bestMatches(titles, (t) => t, q, limit);

describe("quick search", () => {
  it("ignores case, accents and punctuation", () => {
    expect(fold("  Re:ZERO  ")).toBe("re zero");
    expect(search("pokemon")).toEqual(["Pokémon"]);
    expect(search("re zero")).toEqual(["Re:ZERO -Starting Life-"]);
  });

  it("puts titles that start with the text first", () => {
    expect(search("zero")).toEqual(["Zero no Tsukaima", "Re:ZERO -Starting Life-", "Horizon Zero"]);
  });

  it("finds words in any order", () => {
    expect(search("life zero")).toEqual(["Re:ZERO -Starting Life-"]);
  });

  it("keeps titles in other scripts searchable", () => {
    expect(matchScore(fold("進撃の巨人"), fold("巨人"))).toBeGreaterThan(0);
  });

  it("returns nothing for an empty text and respects the limit", () => {
    expect(search("  ")).toEqual([]);
    expect(search("zero", 1)).toHaveLength(1);
  });

  it("orders what the catalog found by its best name, and keeps the rest as it came", () => {
    const found = [
      { title: "Isekai, Another World", en: null },
      { title: "Kuroi Another", en: null },
      { title: "Anaza", en: "Another" },
      { title: "Found by a synonym", en: null },
    ];
    expect(byMatch(found, (a) => [a.title, a.en], "another").map((a) => a.title)).toEqual([
      "Anaza", "Isekai, Another World", "Kuroi Another", "Found by a synonym",
    ]);
  });

  it("wraps the highlighted row", () => {
    expect(moveActive(0, -1, 3)).toBe(2);
    expect(moveActive(2, 1, 3)).toBe(0);
    expect(moveActive(0, 1, 0)).toBe(0);
  });
});
