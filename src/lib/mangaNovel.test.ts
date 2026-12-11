import { describe, expect, it } from "vitest";
import type { NovelProgress } from "../api";
import { es } from "../i18n/catalog/es";
import { interpolate } from "../i18n";
import { novelDone, novelLibraryText, novelProgressText, parseNovelInput } from "./mangaNovel";

const base: NovelProgress = { manga_id: 1, read: 7, unit: "volume", unit_chosen: false, volumes: 23, chapters: null, total: 23 };
const t = (key: keyof typeof es, params?: Record<string, string | number>) => interpolate(es[key], params);

describe("mangaNovel", () => {
  it("is done only at or past a known total", () => {
    expect(novelDone(base)).toBe(false);
    expect(novelDone({ ...base, read: 23 })).toBe(true);
    expect(novelDone({ ...base, read: 30 })).toBe(true);
    expect(novelDone({ ...base, read: 99, total: null })).toBe(false);
  });

  it("words the progress by unit, with or without a total", () => {
    expect(novelProgressText(t, base)).toBe("Tomo 7 de 23");
    expect(novelProgressText(t, { ...base, unit: "chapter", read: 120, total: 300 })).toBe("Capítulo 120 de 300");
    expect(novelProgressText(t, { ...base, total: null })).toBe("Tomo 7");
  });

  it("words the library form with singular and plural", () => {
    expect(novelLibraryText(t, base)).toBe("7/23 tomos");
    expect(novelLibraryText(t, { ...base, read: 1, total: 1 })).toBe("1/1 tomo");
    expect(novelLibraryText(t, { ...base, total: null, read: 1 })).toBe("1 tomo");
    expect(novelLibraryText(t, { ...base, total: null, read: 0 })).toBe("0 tomos");
  });

  it("accepts only whole non-negative typed numbers", () => {
    expect(parseNovelInput(" 12 ")).toBe(12);
    expect(parseNovelInput("0")).toBe(0);
    for (const bad of ["", "-1", "1.5", "abc", "1234567"]) expect(parseNovelInput(bad)).toBeNull();
  });
});
