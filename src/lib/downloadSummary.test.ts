import { expect, it } from "vitest";
import { summarizeDownloads } from "./downloadSummary";

it("counts the download states of a series", () => {
  const states = [null, "failed", "downloaded", "downloading"] as const;
  const episodes = [...states.map((download_status) => ({ seen: false, download_status })), { seen: true, download_status: null }];
  // A failed one can be asked for again.
  expect(summarizeDownloads(episodes)).toEqual({ downloaded: 1, active: 1, failed: 1, pending: 2 });
  expect(summarizeDownloads([])).toEqual({ downloaded: 0, active: 0, failed: 0, pending: 0 });
});
