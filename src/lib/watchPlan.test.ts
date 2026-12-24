import { describe, expect, it } from "vitest";
import type { PendingGroup, WatchPosition } from "../types";
import { planNow, planTimes, planWatch } from "./watchPlan";

const group = (id: number, minutes: number, episodes: number[]) =>
  ({
    series: { id },
    episode_minutes: minutes,
    episodes: episodes.map((e) => ({ id: e, series_id: id, number: String(e) })),
  }) as unknown as PendingGroup;
const at = (...p: [number, number, number][]) =>
  new Map(p.map(([episode_id, seconds, duration]) => [episode_id, { episode_id, seconds, duration } as WatchPosition]));
const ids = (plan: ReturnType<typeof planWatch>) => plan.map((p) => p.episode.id);
const last = () => 0.999; // keeps the order given

describe("planWatch", () => {
  it("takes one episode of each show, then a second one, while they fit", () => {
    const groups = [group(1, 24, [11, 12, 13]), group(2, 24, [21])];
    expect(ids(planWatch(groups, new Map(), 120, last))).toEqual([11, 21, 12, 13]);
    expect(ids(planWatch(groups, new Map(), 60, last))).toEqual([11, 21]);
  });

  it("leaves out what is too long and still fills the time with the rest", () => {
    expect(ids(planWatch([group(1, 100, [11]), group(2, 24, [21])], new Map(), 60, last))).toEqual([21]);
    expect(planWatch([group(1, 100, [11])], new Map(), 60, last)).toEqual([]);
    expect(planWatch([], new Map(), 60, last)).toEqual([]);
  });

  it("starts with what was left halfway and counts only what is left of it", () => {
    const plan = planWatch([group(1, 24, [11]), group(2, 24, [21])], at([21, 1200, 1440]), 30, last);
    expect(plan.map((p) => [p.episode.id, p.minutes])).toEqual([[21, 4], [11, 24]]);
  });

  it("never offers an episode before the previous one of its show", () => {
    // 12 is halfway but 11 is still pending.
    expect(ids(planWatch([group(1, 24, [11, 12])], at([12, 1200, 1440]), 60, last))).toEqual([11, 12]);
    // Both are: what is left of 11, not all of it.
    const both = planWatch([group(1, 24, [11, 12])], at([12, 1200, 1440], [11, 1080, 1440]), 60, last);
    expect(both.map((p) => [p.episode.id, p.minutes])).toEqual([[11, 6], [12, 4]]);
  });
});

describe("planNow", () => {
  const plan = planWatch([group(1, 20, [11, 12]), group(2, 24, [21])], new Map(), 120, last);

  it("knows what has left Pending and skips it in the times", () => {
    const now = planNow(plan, [group(1, 20, [12]), group(2, 24, [21])], new Map());
    expect(now.map((i) => [i.episode.id, i.pending])).toEqual([[11, false], [21, true], [12, true]]);
    const min = 60_000;
    expect(planTimes(now, 0)).toEqual({ starts: [null, 0, 24 * min], end: 44 * min });
  });

  it("follows an episode that another site offers now, and what has been watched of it", () => {
    const swapped = group(2, 24, [99]);
    swapped.episodes[0].number = "1";
    const mine = [{ ...plan[1], episode: { ...plan[1].episode, number: "1" } }];
    const [item] = planNow(mine, [swapped], at([99, 1200, 1440]));
    expect([item.episode.id, item.pending, item.minutes]).toEqual([99, true, 4]);
  });
});
