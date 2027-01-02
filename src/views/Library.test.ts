import { describe, it, expect } from "vitest";
import { bulkRemovable, unfollowedAs, byAiring, progressPct, statusOf, progressRatio, pendingCount } from "./Library";
import type { LibraryItem } from "../types";

const item = (
  seen: number,
  total: number,
  airing = false,
  catalogEpisodes?: number | null,
  catalogStatus?: string | null
) =>
  ({
    seen_episodes: seen,
    total_episodes: total,
    watched_externally: false,
    series: { is_airing: airing },
    catalog_episodes: catalogEpisodes,
    catalog_status: catalogStatus,
  }) as unknown as LibraryItem;

describe("progressPct", () => {
  it("clamps to 0..100 and handles zero total", () => {
    expect(progressPct(15, 12)).toBe(100);
    expect(progressPct(-1, 12)).toBe(0);
    expect(progressPct(3, 0)).toBe(0);
    expect(progressPct(6, 12)).toBe(50);
  });
});

describe("statusOf explicit state", () => {
  it("an explicit state beats the progress-derived one", () => {
    expect(statusOf({ ...item(12, 12), watch_status: "paused" })).toBe("paused");
    expect(statusOf({ ...item(0, 12), watch_status: "dropped" })).toBe("dropped");
    expect(statusOf({ ...item(0, 12), watch_status: "planned" })).toBe("plan");
    expect(statusOf({ ...item(12, 12), watch_status: "watching" })).toBe("watching");
  });
  it("null or unknown falls back to the derived state", () => {
    expect(statusOf({ ...item(12, 12), watch_status: null })).toBe("completed");
    expect(statusOf({ ...item(0, 12), watch_status: "reading" })).toBe("plan");
  });
});

describe("statusOf", () => {
  it("seen > total on a finished series is completed", () => {
    expect(statusOf(item(13, 12))).toBe("completed");
    expect(statusOf(item(12, 12))).toBe("completed");
  });
  it("airing caught-up stays watching; zero seen is plan", () => {
    expect(statusOf(item(13, 12, true))).toBe("watching");
    expect(statusOf(item(0, 12))).toBe("plan");
  });
  it("partially scraped finished series stays watching when catalog says more episodes", () => {
    const itm = item(6, 6, false, 12, "FINISHED");
    expect(statusOf(itm)).toBe("watching");
    expect(progressRatio(itm)).toBe(0.5);
    expect(pendingCount(itm)).toBe(6);
  });
  it("fully scraped series whose site still says airing is completed when catalog says FINISHED", () => {
    const itm = item(12, 12, true, 12, "FINISHED");
    expect(statusOf(itm)).toBe("completed");
    expect(progressRatio(itm)).toBe(1);
    expect(pendingCount(itm)).toBe(0);
  });
  it("series without catalog fields falls back to site airing and total", () => {
    const itm = item(6, 6, false);
    expect(statusOf(itm)).toBe("completed");
    expect(progressRatio(itm)).toBe(1);
    expect(pendingCount(itm)).toBe(0);
  });
});

describe("bulkRemovable", () => {
  it("leaves alone what is only there for its watched mark", () => {
    const row = (id: number, followed: boolean, watched_externally: boolean) =>
      ({ watched_externally, series: { id, followed } }) as unknown as LibraryItem;
    const items = [row(1, true, false), row(2, false, true), row(3, true, true), row(4, false, false)];
    expect(bulkRemovable(items, [1, 2, 3, 4])).toEqual([1, 3, 4]);
    expect([1, 3, 4].map((id) => unfollowedAs(items, id))).toEqual(["None", "WatchedExternally", "None"]);
  });
});

describe("byAiring", () => {
  it("goes by the catalogue, like the tabs", () => {
    const out = item(0, 0, false, null, "RELEASING");
    const over = item(1, 1, true, 1, "FINISHED");
    expect(byAiring([out, over], "airing")).toEqual([out]);
    expect(byAiring([out, over], "finished")).toEqual([over]);
    expect(byAiring([out, over], "all")).toEqual([out, over]);
  });
});
