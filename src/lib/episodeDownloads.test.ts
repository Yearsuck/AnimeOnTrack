import { describe, expect, it } from "vitest";
import { applyDownloadEvent, downloadsLeft, downloadStateOf } from "./episodeDownloads";

describe("the download queue", () => {
  it("follows an episode from the queue to its end", () => {
    let live = applyDownloadEvent(new Map(), { episode_id: 1, status: "queued", percent: null });
    live = applyDownloadEvent(live, { episode_id: 1, status: "downloading", percent: 40 });
    expect(live.get(1)).toEqual({ status: "downloading", percent: 40 });
    // The first server failed and another one is being looked for: not stuck at 40.
    live = applyDownloadEvent(live, { episode_id: 1, status: "searching", percent: null });
    expect(live.get(1)).toEqual({ status: "searching", percent: null });
    for (const status of ["downloaded", "failed", "cancelled"] as const) {
      expect(applyDownloadEvent(live, { episode_id: 1, status, percent: null }).size).toBe(0);
    }
  });

  it("shows what the queue says over what the row says, except a file on disk", () => {
    const live = { status: "searching", percent: null } as const;
    expect(downloadStateOf(null, live)).toBe("searching");
    expect(downloadStateOf("failed", live)).toBe("searching");
    expect(downloadStateOf("downloaded", live)).toBe("downloaded");
    expect(downloadStateOf("downloading", undefined)).toBe("queued");
    expect([downloadStateOf("failed", undefined), downloadStateOf(undefined, undefined)]).toEqual(["failed", "none"]);
  });

  it("counts what is left to download: not what is on disk nor in the queue", () => {
    const row = (id: number, download_status: "downloaded" | "downloading" | "failed" | null) => ({ id, download_status });
    const groups = [
      { episodes: [row(1, "downloaded"), row(2, "downloading"), row(3, "failed"), row(4, null)] },
      { episodes: [row(5, null), row(6, "downloaded")] },
    ];
    expect(downloadsLeft(groups, new Map())).toBe(3);
    // One was just added to the queue, and the list has not been read again.
    expect(downloadsLeft(groups, new Map([[5, { status: "queued", percent: null } as const]]))).toBe(2);
  });
});
