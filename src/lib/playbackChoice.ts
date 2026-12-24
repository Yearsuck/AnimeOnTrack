import { getPlayerSettings, setPlayerSettings } from "../api";
import type { SkipMode } from "../types";

/** What the tour asks: skip the opening, and go on to the next episode, without a click. */
export interface Playback {
  skip: boolean;
  next: boolean;
}

/** "No" leaves the button, or nothing when that was chosen in Settings. */
export function modeFor(yes: boolean, current: SkipMode): SkipMode {
  if (yes) return "auto";
  return current === "auto" ? "button" : current;
}

export async function currentPlayback(): Promise<Playback> {
  const now = await getPlayerSettings();
  return { skip: now.skip === "auto", next: now.next === "auto" };
}

export async function savePlayback({ skip, next }: Playback): Promise<void> {
  const now = await getPlayerSettings();
  await setPlayerSettings(now.monitor, now.fullscreen, now.clean, now.adblock, modeFor(skip, now.skip), modeFor(next, now.next));
}
