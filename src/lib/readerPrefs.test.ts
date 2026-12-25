import { describe, expect, it } from "vitest";
import { DEFAULT_PREFS, loadPrefs, resolveDirection, resolveMode, savePrefs } from "./readerPrefs";

function memory(initial?: string) {
  const data = new Map<string, string>();
  if (initial !== undefined) data.set("aot.readerPrefs", initial);
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
  };
}

describe("reader preferences", () => {
  it("starts from the defaults, also with broken storage", () => {
    expect(loadPrefs(memory(), "1")).toEqual(DEFAULT_PREFS);
    expect(loadPrefs(memory("not json"), "1")).toEqual(DEFAULT_PREFS);
    expect(loadPrefs(memory('{"1":{"mode":"sideways","animate":3}}'), "1")).toEqual(DEFAULT_PREFS);
  });

  it("remembers per manga and carries animation, not mode or direction, to others", () => {
    const store = memory();
    savePrefs(store, "1", { mode: "strip", direction: "ltr", animate: false });
    expect(loadPrefs(store, "1")).toEqual({ mode: "strip", direction: "ltr", animate: false });
    expect(loadPrefs(store, "2")).toEqual({ mode: "auto", animate: false });
  });

  it("resolves auto by country and keeps an explicit choice", () => {
    expect(resolveMode(DEFAULT_PREFS, "JP")).toBe("paged");
    expect(resolveMode(DEFAULT_PREFS, "KR")).toBe("strip");
    expect(resolveMode({ ...DEFAULT_PREFS, mode: "paged" }, "KR")).toBe("paged");
    expect(resolveMode(DEFAULT_PREFS, null, true)).toBe("strip");
    expect(resolveMode({ ...DEFAULT_PREFS, mode: "paged" }, null, true)).toBe("paged");
  });
});

describe("reading direction", () => {
  it("follows the country until it is chosen", () => {
    for (const country of ["KR", "CN", "TW"]) expect(resolveDirection(DEFAULT_PREFS, country)).toBe("ltr");
    expect(resolveDirection(DEFAULT_PREFS, "JP")).toBe("rtl");
    expect(resolveDirection(DEFAULT_PREFS, null)).toBe("rtl");
    expect(resolveDirection({ ...DEFAULT_PREFS, direction: "rtl" }, "KR")).toBe("rtl");
  });

  it("is chosen for one title, not for the others", () => {
    const store = memory();
    savePrefs(store, "1", { ...DEFAULT_PREFS, direction: "rtl" });
    expect(loadPrefs(store, "1").direction).toBe("rtl");
    expect(loadPrefs(store, "2").direction).toBeUndefined();
  });

  it("does not take the old default for a choice", () => {
    const old = memory('{"1":{"direction":"rtl"},"2":{"direction":"ltr"}}');
    expect(loadPrefs(old, "1").direction).toBeUndefined();
    expect(loadPrefs(old, "2").direction).toBe("ltr");
  });
});
