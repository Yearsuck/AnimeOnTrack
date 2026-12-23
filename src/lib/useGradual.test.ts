import { describe, expect, it } from "vitest";
import { nextShown } from "./useGradual";

describe("nextShown", () => {
  it("adds a step at a time and stops at the end", () => {
    expect(nextShown(24, 24, 60)).toBe(48);
    expect(nextShown(48, 24, 60)).toBe(60);
  });
  it("never asks for more rows than the list has", () => {
    expect(nextShown(24, 24, 3)).toBe(3);
  });
});
