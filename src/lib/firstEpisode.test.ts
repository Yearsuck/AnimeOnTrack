import { describe, expect, it } from "vitest";
import type { PendingGroup } from "../types";
import { nextUp } from "./firstEpisode";

const group = (id: number, title: string, numbers: string[]) =>
  ({ series: { id, title }, episodes: numbers.map((number) => ({ number })), episode_minutes: 24 }) as unknown as PendingGroup;

describe("nextUp", () => {
  const groups = [group(1, "Steins;Gate", ["3", "4"]), group(2, "Monster", ["1"]), group(3, "Empty", [])];
  it("is the first episode left of the row", () => {
    expect(nextUp(groups, 2, "Other name")?.episode.number).toBe("1");
  });
  it("falls back to the name when the start merged the row into another", () => {
    expect(nextUp(groups, 99, "Steins;Gate")?.episode.number).toBe("3");
  });
  it("is nothing when there is nothing left", () => {
    expect(nextUp(groups, 3, "Empty")).toBeNull();
    expect(nextUp(groups, 99, "Nobody")).toBeNull();
  });
});
