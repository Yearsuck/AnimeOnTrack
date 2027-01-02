// What the player decides, apart from the video itself. The rules are those of the viewer windows
// (`src-tauri/src/watch_progress.js`): change them in both.
import type { PlayerEpisode, PlayerTimes, SkipSegment } from "../types";

/** Nearly every opening lasts 90 seconds. */
export const JUMP = 85;
export const STEP = 10;
export const RATES = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2] as const;
/** Share of the video from which only the credits are left, when nobody has timed them. */
const FINISHED = 0.92;

export type SkipKind = SkipSegment["kind"] | "jump";
export interface Skip {
  kind: SkipKind;
  to: number;
  /** Runs over a scene: offered, never skipped by itself. */
  mixed: boolean;
  /** It is the opening whichever end the difference with the timed video is at. */
  sure: boolean;
  /** What may be left of it after that part. */
  rest: boolean;
}

/** From where to where a segment goes in a video of this length. Timed on one a bit longer or
 *  shorter, only the part that is the opening either way. */
export function spanOf(s: SkipSegment, duration: number): [number, number] | null {
  const off = duration - s.length;
  if (!(Math.abs(off) <= 30)) return null;
  const close = Math.abs(off) <= 2;
  const from = close ? s.start : s.start + Math.max(0, off);
  const to = Math.min(duration, close ? s.end : s.end + Math.min(0, off));
  return to - from < 5 ? null : [from, to];
}

export function skipAt(times: PlayerTimes | null, duration: number, t: number, jumped: boolean): Skip | null {
  if (!times || times.skip === "off") return null;
  for (const s of times.segments) {
    const span = spanOf(s, duration);
    // Nothing after it: the question at the end comes instead.
    if (!span || span[1] > duration - 5) continue;
    const [from, to] = span;
    const found = { kind: s.kind, to, mixed: s.mixed, sure: false, rest: false };
    const off = duration - s.length;
    const close = Math.abs(off) <= 2;
    if (t >= from && t < to - 3) return { ...found, sure: close || times.verified };
    if (close) continue;
    if (t >= s.start + Math.min(0, off) && t < from) return found;
    const rest = s.end + Math.max(0, off);
    if (rest <= duration - 5 && t >= to - 3 && t < rest - 3) return { ...found, to: rest, rest: true };
  }
  const untimed = !times.segments.some((s) => s.kind === "op");
  if (untimed && !jumped && t > 3 && t < Math.min(600, duration * 0.4)) return { kind: "jump", to: t + JUMP, mixed: false, sure: false, rest: false };
  return null;
}

/** Whether the question at the end shows. Credits with a scene after them are offered first: the
 *  card takes the place of the skip button, and there would be no way to skip them. Less than 10
 *  seconds is no scene: there the next episode counts down from the credits (`auto_next_from`). */
export function cardShows(ask: boolean, end: PlayerEpisode["end"], skip: Skip | null, duration: number): boolean {
  return ask && end !== "off" && !(skip?.kind === "ed" && skip.to <= duration - 10);
}

/** Where the episode is over but for its credits. */
export function endOf(times: PlayerTimes | null, duration: number): number {
  return times?.credits ?? duration * FINISHED;
}

/** Where to go on, a little before it was left; null to start from the beginning. */
export function resumeAt(leftAt: [number, number] | null, duration: number): number | null {
  if (!leftAt) return null;
  const [t, d] = leftAt;
  const same = Math.abs(duration - d) < Math.max(30, d * 0.03);
  return same && t >= 60 && t < duration ? t - 5 : null;
}

/** Where the next episode is watched: in this player, in the computer's own or on its site. */
export function nextIn(info: Pick<PlayerEpisode, "next_downloaded" | "next_outside">): "here" | "outside" | "site" {
  if (!info.next_downloaded) return "site";
  return info.next_outside ? "outside" : "here";
}

export type Action =
  | { do: "toggle" | "mute" | "full" | "window" | "skip" | "next" }
  | { do: "seek" | "volume" | "rate"; by: number }
  | { do: "go"; share: number };

export interface Key {
  key: string;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  repeat: boolean;
}

/** What a key does, as in the players people know. */
export function actionOf(e: Key): Action | null {
  if (e.ctrlKey || e.altKey || e.metaKey) return null;
  const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  switch (key) {
    case "ArrowLeft":
      return { do: "seek", by: -5 };
    case "ArrowRight":
      return { do: "seek", by: 5 };
    case "j":
      return { do: "seek", by: -STEP };
    case "l":
      return { do: "seek", by: STEP };
    case "ArrowUp":
      return { do: "volume", by: 0.05 };
    case "ArrowDown":
      return { do: "volume", by: -0.05 };
  }
  // Held down, these would go on and off.
  if (e.repeat) return null;
  switch (key) {
    case " ":
    case "k":
      return { do: "toggle" };
    case "m":
      return { do: "mute" };
    case "f":
      return { do: "full" };
    case "Escape":
      return { do: "window" };
    case "s":
      return { do: "skip" };
    case "n":
      return { do: "next" };
    case "<":
    case "-":
      return { do: "rate", by: -1 };
    case ">":
    case "+":
      return { do: "rate", by: 1 };
    case "Home":
      return { do: "go", share: 0 };
  }
  return /^[0-9]$/.test(key) ? { do: "go", share: Number(key) / 10 } : null;
}

export function rateAfter(rate: number, by: number): number {
  const at = RATES.findIndex((r) => r >= rate);
  return RATES[Math.min(RATES.length - 1, Math.max(0, (at < 0 ? RATES.length - 1 : at) + by))];
}

export const clamp = (n: number, low: number, high: number) => Math.min(high, Math.max(low, n));

/** What every download is made of: H.264 and AAC. */
const DOWNLOAD_TYPE = 'video/mp4; codecs="avc1.640028, mp4a.40.2"';

/**
 * Whether this computer lacks what it takes to play a download. WebKitGTK plays with the GStreamer
 * plugins it finds, and without them there is no error to wait for: the picture stays black with
 * the sound on, or the page hangs. So ask before opening the video.
 */
export const lacksDecoders = (canPlayType: (type: string) => string) => canPlayType(DOWNLOAD_TYPE) === "";
