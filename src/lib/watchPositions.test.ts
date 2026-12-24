import { describe, expect, it } from "vitest";
import type { PendingGroup } from "../types";
import { clock, leftHalfway } from "./watchPositions";

describe("clock", () => {
  it("writes minutes and seconds, and hours only when there are any", () => {
    expect([0, 59.9, 754, 3600, 3754].map(clock)).toEqual(["0:00", "0:59", "12:34", "1:00:00", "1:02:34"]);
    expect(clock(-3)).toBe("0:00");
  });
});

describe("leftHalfway", () => {
  const group = (series: number, ...episodes: number[]) =>
    ({ series: { id: series }, episodes: episodes.map((id) => ({ id })) }) as unknown as PendingGroup;
  const at = (...ids: number[]) =>
    new Map(ids.map((id) => [id, { episode_id: id, seconds: 700, duration: 1400 }]));
  const ids = (groups: PendingGroup[], known: ReturnType<typeof at>, limit = 4) =>
    leftHalfway(groups, known, limit).map((x) => x.episode.id);

  it("follows the order of the positions, one episode per show", () => {
    const groups = [group(1, 10, 11), group(2, 20), group(3, 30)];
    expect(ids(groups, at(30, 11, 10, 20))).toEqual([30, 11, 20]);
    expect(ids(groups, at(30, 11, 10, 20), 2)).toEqual([30, 11]);
  });

  it("leaves out what is no longer pending", () => {
    expect(ids([group(1, 10)], at(99, 10))).toEqual([10]);
    expect(ids([], at(99))).toEqual([]);
    const downloaded = group(1, 10);
    downloaded.episodes[0].download_status = "downloaded";
    expect(ids([downloaded], at(10)), "opens in the player of the computer").toEqual([]);
  });
});
