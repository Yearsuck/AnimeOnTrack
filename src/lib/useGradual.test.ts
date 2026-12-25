import { describe, expect, it } from "vitest";
import { nextShown, shownFor } from "./useGradual";

describe("nextShown", () => {
  it("adds a step at a time and stops at the end", () => {
    expect(nextShown(24, 24, 60)).toBe(48);
    expect(nextShown(48, 24, 60)).toBe(60);
  });
  it("never asks for more rows than the list has", () => {
    expect(nextShown(24, 24, 3)).toBe(3);
  });
});

describe("shownFor", () => {
  it("keeps the count of the list on screen", () => {
    expect(shownFor({ key: "all", shown: 72 }, "all", 24)).toBe(72);
  });
  it("starts over for another list, whatever the old one had", () => {
    expect(shownFor({ key: "watching", shown: 120 }, "all", 24)).toBe(24);
  });
});
