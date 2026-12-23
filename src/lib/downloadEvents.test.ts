import { describe, expect, it } from "vitest";
import { isDownloadOver, isDownloading } from "./downloadEvents";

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
