import { describe, expect, it } from "vitest";
import { DEFAULT_PREFS, loadPrefs, resolveMode, savePrefs } from "./readerPrefs";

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

  it("remembers per manga and carries direction and animation, not mode, to others", () => {
    const store = memory();
    savePrefs(store, "1", { mode: "strip", direction: "ltr", animate: false });
    expect(loadPrefs(store, "1")).toEqual({ mode: "strip", direction: "ltr", animate: false });
    expect(loadPrefs(store, "2")).toEqual({ mode: "auto", direction: "ltr", animate: false });
  });

  it("resolves auto by country and keeps an explicit choice", () => {
    expect(resolveMode(DEFAULT_PREFS, "JP")).toBe("paged");
    expect(resolveMode(DEFAULT_PREFS, "KR")).toBe("strip");
    expect(resolveMode({ ...DEFAULT_PREFS, mode: "paged" }, "KR")).toBe("paged");
    expect(resolveMode(DEFAULT_PREFS, null, true)).toBe("strip");
    expect(resolveMode({ ...DEFAULT_PREFS, mode: "paged" }, null, true)).toBe("paged");
  });
});
