import { describe, expect, it } from "vitest";
import { readFraction } from "./mangaProgress";

describe("readFraction", () => {
  it("is a clamped ratio", () => {
    expect(readFraction(3, 12)).toBe(0.25);
    expect(readFraction(0, 0)).toBe(0);
    expect(readFraction(9, 4)).toBe(1);
    expect(readFraction(-1, 4)).toBe(0);
  });
});
