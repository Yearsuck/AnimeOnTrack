/**
 * What every episode in the download queue is doing right now. One copy for the whole app, filled
 * when the first screen needs it and kept up to date by `download-progress`: a row subscribes to
 * its own episode only. Whether an episode is on disk is in its own row (`download_status`).
 */

import { useCallback, useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { activeDownloads } from "../api";
import type { DownloadState } from "../components/downloads/DownloadControl";
import type { Episode } from "../types";
import { isDownloadOver, type DownloadEvent } from "./downloadEvents";

export interface LiveDownload {
  status: "queued" | "searching" | "downloading";
  /** Null while there is nothing to measure. */
  percent: number | null;
}

type Live = ReadonlyMap<number, LiveDownload>;

export function applyDownloadEvent(live: Live, event: DownloadEvent): Live {
  const next = new Map(live);
  const { episode_id, status, percent } = event;
  if (isDownloadOver(event)) next.delete(episode_id);
  else next.set(episode_id, { status, percent } as LiveDownload);
  return next;
}

/** What to show of an episode: the queue knows better than its row, which only says "in it". */
export function downloadStateOf(row: Episode["download_status"], live: LiveDownload | undefined): DownloadState {
  if (row === "downloaded") return row;
  if (live) return live.status;
  return row === "downloading" ? "queued" : (row ?? "none");
}

/** Episodes neither on disk nor in the queue: what "download all" would add. */
export const downloadsLeft = (groups: readonly { episodes: Pick<Episode, "id" | "download_status">[] }[], live: Live): number =>
  groups.reduce(
    (sum, { episodes }) =>
      sum + episodes.filter((e) => ["none", "failed"].includes(downloadStateOf(e.download_status, live.get(e.id)))).length,
    0,
  );

let live: Live = new Map();
const listeners = new Set<() => void>();
let started = false;

function publish(next: Live) {
  live = next;
  for (const tell of listeners) tell();
}

function start() {
  if (started) return;
  started = true;
  // Listening first: an event that arrives before the answer is newer than it.
  let heard: DownloadEvent[] | null = [];
  listen<DownloadEvent>("download-progress", ({ payload }) => {
    heard?.push(payload);
    publish(applyDownloadEvent(live, payload));
  })
    .then(activeDownloads)
    .then((queue) => publish([...queue, ...(heard ?? [])].reduce(applyDownloadEvent, new Map() as Live)))
    .catch((err) => console.error("download queue not read", err))
    .finally(() => {
      heard = null;
    });
}

function subscribe(tell: () => void) {
  start();
  listeners.add(tell);
  return () => void listeners.delete(tell);
}

export function useEpisodeDownload(episode: Pick<Episode, "id" | "download_status">) {
  const item = useSyncExternalStore(subscribe, useCallback(() => live.get(episode.id), [episode.id]));
  return { state: downloadStateOf(episode.download_status, item), percent: item?.percent ?? null };
}

export const useDownloadsLeft = (groups: Parameters<typeof downloadsLeft>[0]): number =>
  useSyncExternalStore(subscribe, useCallback(() => downloadsLeft(groups, live), [groups]));

/** How many are queued or on their way, whatever show they are of. */
export const useDownloadsActive = (): number => useSyncExternalStore(subscribe, () => live.size);
