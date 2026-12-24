import type { Episode } from "../types";

export interface DownloadSummary {
  downloaded: number;
  active: number;
  failed: number;
  /** Unwatched and neither on disk nor in the queue: what "download pending" would add. */
  pending: number;
}

/** The download states of a series' episodes, for its downloads panel. */
export function summarizeDownloads(episodes: Pick<Episode, "seen" | "download_status">[]): DownloadSummary {
  const sum = { downloaded: 0, active: 0, failed: 0, pending: 0 };
  for (const { seen, download_status } of episodes) {
    if (download_status === "downloaded") sum.downloaded++;
    else if (download_status === "downloading") sum.active++;
    else {
      if (download_status === "failed") sum.failed++;
      if (!seen) sum.pending++;
    }
  }
  return sum;
}
