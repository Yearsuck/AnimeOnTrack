import { describe, expect, it } from "vitest";
import { normalizeStatus, tabIndex } from "./mangaHome";

describe("normalizeStatus", () => {
  it("keeps known states and defaults the rest to reading", () => {
    expect(normalizeStatus("dropped")).toBe("dropped");
    expect(normalizeStatus("weird")).toBe("reading");
    expect(normalizeStatus(undefined)).toBe("reading");
  });
});

describe("tabIndex", () => {
  it("falls back to the first tab", () => {
    expect(tabIndex(["a", "b", "c"], "c")).toBe(2);
    expect(tabIndex(["a", "b"], "z")).toBe(0);
  });
});
