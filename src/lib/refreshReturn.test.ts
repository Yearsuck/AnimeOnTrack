import { describe, expect, it } from "vitest";
import { stillThere, type Place } from "./refreshReturn";

const at: Place = { view: "library", section: "explore", kind: "anime", detail: null, manga: null, reading: false, overlay: false };

describe("stillThere", () => {
  it("is true when nothing moved", () => {
    expect(stillThere(at, { ...at })).toBe(true);
  });

  it("is false after going to another tab or media kind", () => {
    expect(stillThere(at, { ...at, view: "settings" })).toBe(false);
    expect(stillThere(at, { ...at, section: "swipe" })).toBe(false);
    expect(stillThere(at, { ...at, kind: "manga" })).toBe(false);
  });

  it("is false after opening a title, the reader or an overlay", () => {
    expect(stillThere(at, { ...at, detail: 4 })).toBe(false);
    expect(stillThere(at, { ...at, manga: 7 })).toBe(false);
    expect(stillThere(at, { ...at, reading: true })).toBe(false);
    expect(stillThere(at, { ...at, overlay: true })).toBe(false);
  });

  it("accepts a refresh started from the quick search, closed by then", () => {
    expect(stillThere({ ...at, overlay: true }, at)).toBe(true);
  });

  it("accepts the title page it was pressed over, not another one", () => {
    expect(stillThere({ ...at, detail: 4 }, { ...at, detail: 4 })).toBe(true);
    expect(stillThere({ ...at, detail: 4 }, { ...at, detail: 5 })).toBe(false);
  });
});
