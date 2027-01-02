import { describe, expect, it, vi } from "vitest";
import { isDownloadOver, isDownloading, onDownloadsEnd } from "./downloadEvents";

describe("isDownloadOver", () => {
  it("is false for the progress of a running download", () => {
    expect(isDownloadOver({ status: "downloading" })).toBe(false);
  });

  it("is true however the download ends", () => {
    for (const status of ["downloaded", "failed", "cancelled"] as const) {
      expect(isDownloadOver({ status })).toBe(true);
    }
  });
});

describe("isDownloading", () => {
  it("looks at every episode of every show", () => {
    const done = { episodes: [{ download_status: "downloaded" as const }, { download_status: null }] };
    expect(isDownloading([done])).toBe(false);
    expect(isDownloading([done, { episodes: [{ download_status: "downloading" as const }] }])).toBe(true);
    expect(isDownloading([])).toBe(false);
  });
});

describe("onDownloadsEnd", () => {
  const end = { episode_id: 1, status: "cancelled" as const, percent: null };

  it("reads once for many downloads ending together, and not after it is stopped", () => {
    vi.useFakeTimers();
    const reload = vi.fn();
    const ends = onDownloadsEnd(reload);
    for (let i = 0; i < 20; i++) ends.event(end);
    ends.event({ ...end, status: "downloading" });
    vi.runAllTimers();
    expect(reload).toHaveBeenCalledTimes(1);
    ends.event(end);
    ends.stop();
    vi.runAllTimers();
    expect(reload).toHaveBeenCalledTimes(1);
    vi.useRealTimers();
  });
});
