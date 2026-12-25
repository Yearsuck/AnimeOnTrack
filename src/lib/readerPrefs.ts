/** How the reader shows a chapter. Remembered per manga on this device. */

import { readerMode } from "./reader";

export type ModeChoice = "auto" | "paged" | "strip";
export type Direction = "rtl" | "ltr";

export interface ReaderPrefs {
  mode: ModeChoice;
  /** Absent until chosen: the country decides (`resolveDirection`). */
  direction?: Direction;
  animate: boolean;
  /** Chapter source picked by hand (`source:language`), a property of the work like the mode. */
  source?: string | null;
}

export const DEFAULT_PREFS: ReaderPrefs = { mode: "auto", animate: true };

const KEY = "aot.readerPrefs";

type Store = Pick<Storage, "getItem" | "setItem">;

function parse(raw: unknown): Partial<ReaderPrefs> {
  if (!raw || typeof raw !== "object") return {};
  const { mode, direction, chosenDirection, animate, source } = raw as Record<string, unknown>;
  const out: Partial<ReaderPrefs> = {};
  if (mode === "auto" || mode === "paged" || mode === "strip") out.mode = mode;
  if (chosenDirection === "rtl" || chosenDirection === "ltr") out.direction = chosenDirection;
  // Stored before as `direction`, where "rtl" was also the default and says nothing.
  else if (direction === "ltr") out.direction = direction;
  if (typeof animate === "boolean") out.animate = animate;
  if (typeof source === "string") out.source = source;
  return out;
}

function readAll(store: Store): Record<string, unknown> {
  try {
    const parsed: unknown = JSON.parse(store.getItem(KEY) ?? "{}");
    return parsed && typeof parsed === "object" ? (parsed as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

/** This manga's choices; what was never chosen for it follows the last choice made anywhere. */
export function loadPrefs(store: Store, mangaKey: string): ReaderPrefs {
  const all = readAll(store);
  const last = parse(all.last);
  // Mode, direction and source are properties of the work, so another manga's never carry over.
  delete last.mode;
  delete last.direction;
  delete last.source;
  return { ...DEFAULT_PREFS, ...last, ...parse(all[mangaKey]) };
}

export function savePrefs(store: Store, mangaKey: string, prefs: ReaderPrefs): void {
  try {
    const { direction, ...rest } = prefs;
    const stored = { ...rest, chosenDirection: direction };
    store.setItem(KEY, JSON.stringify({ ...readAll(store), last: stored, [mangaKey]: stored }));
  } catch {
    /* private mode or full storage: the choice lasts for this chapter only */
  }
}

/** Japanese comics read right to left; Korean and Chinese ones left to right. */
export function resolveDirection(prefs: ReaderPrefs, country: string | null): Direction {
  return prefs.direction ?? (country === "KR" || country === "CN" || country === "TW" ? "ltr" : "rtl");
}

/** `tall`: the pages themselves are vertical strips, whatever the country says (or when it is unknown). */
export function resolveMode(prefs: ReaderPrefs, country: string | null, tall = false): "paged" | "strip" {
  if (prefs.mode !== "auto") return prefs.mode;
  if (tall) return "strip";
  return readerMode(country) === "strip" ? "strip" : "paged";
}
