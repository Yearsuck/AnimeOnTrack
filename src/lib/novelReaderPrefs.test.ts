import { describe, expect, it } from "vitest";
import {
  DEFAULT_NOVEL_PREFS,
  clampPref,
  isScrollable,
  loadNovelPrefs,
  loadScroll,
  reachedEnd,
  saveNovelPrefs,
  saveScroll,
  scrollFraction,
} from "./novelReaderPrefs";

function memory(initial: Record<string, string> = {}) {
  const data = { ...initial };
  return {
    data,
    getItem: (k: string) => data[k] ?? null,
    setItem: (k: string, v: string) => {
      data[k] = v;
    },
  };
}

describe("prefs", () => {
  it("defaults when nothing or junk is stored", () => {
    expect(loadNovelPrefs(memory())).toEqual(DEFAULT_NOVEL_PREFS);
    expect(loadNovelPrefs(memory({ "aot.novelReaderPrefs": "{nope" }))).toEqual(DEFAULT_NOVEL_PREFS);
    expect(loadNovelPrefs(memory({ "aot.novelReaderPrefs": "[1]" }))).toEqual(DEFAULT_NOVEL_PREFS);
  });
  it("round-trips and clamps stored values", () => {
    const m = memory();
    saveNovelPrefs(m, { fontSize: 22, lineHeight: 1.5, width: 70 });
    expect(loadNovelPrefs(m)).toEqual({ fontSize: 22, lineHeight: 1.5, width: 70 });
    m.data["aot.novelReaderPrefs"] = JSON.stringify({ fontSize: 500, lineHeight: "x", width: 1 });
    expect(loadNovelPrefs(m)).toEqual({ fontSize: 32, lineHeight: DEFAULT_NOVEL_PREFS.lineHeight, width: 40 });
  });
  it("clampPref snaps to the step and rejects NaN", () => {
    expect(clampPref("lineHeight", 1.74)).toBe(1.7);
    expect(clampPref("fontSize", NaN)).toBe(DEFAULT_NOVEL_PREFS.fontSize);
  });
});

describe("scroll memory", () => {
  it("is per title and chapter, default 0", () => {
    const m = memory();
    saveScroll(m, 1, "5", 0.4);
    expect(loadScroll(m, 1, "5")).toBe(0.4);
    expect(loadScroll(m, 1, "6")).toBe(0);
    expect(loadScroll(m, 2, "5")).toBe(0);
  });
  it("keeps only the most recent entries", () => {
    const m = memory();
    for (let i = 0; i < 230; i++) saveScroll(m, 1, String(i), 0.5);
    expect(Object.keys(JSON.parse(m.data["aot.novelScroll"]))).toHaveLength(200);
    expect(loadScroll(m, 1, "0")).toBe(0);
    expect(loadScroll(m, 1, "229")).toBe(0.5);
  });
  it("computes fractions", () => {
    expect(scrollFraction(500, 500, 1500)).toBe(0.5);
    expect(scrollFraction(0, 800, 800)).toBe(0);
    expect(scrollFraction(5000, 500, 1500)).toBe(1);
  });
});

describe("end of chapter", () => {
  it("never counts as reached when the text fits the screen", () => {
    expect(isScrollable(800, 820)).toBe(false);
    expect(reachedEnd(0, 800, 820)).toBe(false);
  });
  it("is reached near the bottom of a long text", () => {
    expect(reachedEnd(0, 800, 3000)).toBe(false);
    expect(reachedEnd(2170, 800, 3000)).toBe(true);
  });
});
