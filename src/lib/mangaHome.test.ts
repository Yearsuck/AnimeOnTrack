import { describe, expect, it } from "vitest";
import { normalizeStatus, splitPending, tabIndex } from "./mangaHome";

describe("normalizeStatus", () => {
  it("keeps known states and defaults the rest to reading", () => {
    expect(normalizeStatus("dropped")).toBe("dropped");
    expect(normalizeStatus("weird")).toBe("reading");
    expect(normalizeStatus(undefined)).toBe("reading");
  });
});

describe("splitPending", () => {
  it("puts the first ones in hero and keeps the order", () => {
    expect(splitPending([1, 2, 3, 4, 5, 6], 4)).toEqual({ hero: [1, 2, 3, 4], rest: [5, 6] });
    expect(splitPending([1], 4)).toEqual({ hero: [1], rest: [] });
  });
});

describe("tabIndex", () => {
  it("falls back to the first tab", () => {
    expect(tabIndex(["a", "b", "c"], "c")).toBe(2);
    expect(tabIndex(["a", "b"], "z")).toBe(0);
  });
});
