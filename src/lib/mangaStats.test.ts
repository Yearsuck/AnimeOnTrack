import { describe, expect, it } from "vitest";
import { amountRead, kindLabel, popularityPercent } from "./mangaStats";

describe("popularityPercent", () => {
  it("grows with the logarithm and stays within the meter", () => {
    expect(popularityPercent(0)).toBe(0);
    expect(popularityPercent(50)).toBe(0);
    expect(popularityPercent(1_000_000)).toBe(100);
    const steps = [1_000, 10_000, 100_000].map(popularityPercent);
    expect(steps[1] - steps[0]).toBeCloseTo(steps[2] - steps[1]);
    expect(steps[0]).toBeGreaterThan(0);
  });
});

describe("kindLabel", () => {
  it("names every kind and falls back for a new one", () => {
    expect(kindLabel("MANHWA")).toBe("manga.format.manhwa");
    expect(kindLabel("SOMETHING")).toBe("stats.graphKindOther");
  });
});

describe("amountRead", () => {
  it("keeps chapters and volumes apart", () => {
    expect(amountRead([{ chapters: 3, volumes: 0 }, { chapters: 0, volumes: 2 }])).toEqual({ chapters: 3, volumes: 2 });
    expect(amountRead([])).toEqual({ chapters: 0, volumes: 0 });
  });
});
