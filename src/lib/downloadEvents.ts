import type { Episode } from "../types";

/** Payload of the backend's `download-progress` event. */
export interface DownloadEvent {
  episode_id: number;
  status: "queued" | "searching" | "downloading" | "downloaded" | "failed" | "cancelled";
  percent: number | null;
}

/** The last event of a download: the episode's stored state has just changed. */
export function isDownloadOver(event: Pick<DownloadEvent, "status">): boolean {
  return event.status === "downloaded" || event.status === "failed" || event.status === "cancelled";
}

/** Whether any episode of the list is still queued or downloading. */
export function isDownloading(groups: { episodes: Pick<Episode, "download_status">[] }[]): boolean {
  return groups.some((g) => g.episodes.some((e) => e.download_status === "downloading"));
}
