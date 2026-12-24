// Where each unfinished episode was left in the viewer windows. One list for the whole app, read
// again whenever this window gets the focus back: that is when the viewer comes from watching.
import { useSyncExternalStore } from "react";
import { watchPositions } from "../api";
import type { WatchPosition } from "../types";

let positions: ReadonlyMap<number, WatchPosition> = new Map();
const listeners = new Set<() => void>();
let reading = false;

export async function readWatchPositions(): Promise<void> {
  if (reading) return;
  reading = true;
  try {
    positions = new Map((await watchPositions()).map((p) => [p.episode_id, p]));
    listeners.forEach((l) => l());
  } catch (e) {
    console.error("watchPositions failed", e);
  } finally {
    reading = false;
  }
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

/** 754 -> "12:34", 3754 -> "1:02:34". */
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  return hours > 0 ? `${hours}:${two(minutes)}:${two(s % 60)}` : `${minutes}:${two(s % 60)}`;
}
