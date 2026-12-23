import { describe, expect, it } from "vitest";
import { normalizeStatus } from "./mangaHome";

describe("normalizeStatus", () => {
  it("keeps known states and defaults the rest to reading", () => {
    expect(normalizeStatus("dropped")).toBe("dropped");
    expect(normalizeStatus("weird")).toBe("reading");
    expect(normalizeStatus(undefined)).toBe("reading");
  });
});
