// Where each unfinished episode was left in the viewer windows. One list for the whole app, read
// again whenever this window gets the focus back: that is when the viewer comes from watching.
import { useSyncExternalStore } from "react";
import { watchPositions } from "../api";
import { watchTarget } from "./watchTarget";
import type { Episode, PendingGroup, Series, WatchPosition } from "../types";

let positions: ReadonlyMap<number, WatchPosition> = new Map();
const listeners = new Set<() => void>();
let reading: Promise<void> | null = null;

/** Never rejects. */
export function readWatchPositions(): Promise<void> {
  reading ??= watchPositions()
    .then((all) => {
      positions = new Map(all.map((p) => [p.episode_id, p]));
      listeners.forEach((l) => l());
    })
    .catch((e) => console.error("watchPositions failed", e))
    .finally(() => (reading = null));
  return reading;
}

function subscribe(listener: () => void) {
  if (listeners.size === 0) {
    window.addEventListener("focus", readWatchPositions);
    void readWatchPositions();
  }
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0) window.removeEventListener("focus", readWatchPositions);
  };
}

export function useWatchPosition(episodeId: number): WatchPosition | undefined {
  return useSyncExternalStore(subscribe, () => positions.get(episodeId));
}

/** Every known position, last watched first. */
export function useWatchPositions(): ReadonlyMap<number, WatchPosition> {
  return useSyncExternalStore(subscribe, () => positions);
}

/** The pending episodes left halfway, last watched first, one per show. Not the downloaded ones:
 *  the player of the computer opens those, from the start. */
export function leftHalfway(
  groups: readonly PendingGroup[],
  known: ReadonlyMap<number, WatchPosition>,
  limit: number,
): { series: Series; episode: Episode; position: WatchPosition }[] {
  if (known.size === 0) return [];
  const byEpisode = new Map(groups.flatMap((g) => g.episodes.map((episode) => [episode.id, { series: g.series, episode }])));
  const shows = new Set<number>();
  const out = [];
  for (const [id, position] of known) {
    const found = byEpisode.get(id);
    if (!found || shows.has(found.series.id) || watchTarget(found.episode) === "download") continue;
    shows.add(found.series.id);
    out.push({ ...found, position });
    if (out.length === limit) break;
  }
  return out;
}

/** 754 -> "12:34", 3754 -> "1:02:34". */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  return hours > 0 ? `${hours}:${two(minutes)}:${two(s % 60)}` : `${minutes}:${two(s % 60)}`;
}
