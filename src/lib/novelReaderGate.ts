/** Rules for when the novel reader may save a position or mark a chapter read. */

import { reachedEnd } from "./novelReaderPrefs";

/** The text on screen belongs to the chapter the reader is on (not to the one it just left). */
export const textIsCurrent = (loadedNumber: string | null, current: string): boolean =>
  loadedNumber !== null && loadedNumber === current;

export interface AutoMarkInput {
  loadedNumber: string | null;
  current: string;
  /** Time of the reader's last wheel, touch, scroll key or drag of the scroll bar; null when none since the last reset. */
  lastInputAt: number | null;
  now: number;
  /** The chapter is already read: re-reading it to the end must not mark it again. */
  isRead: boolean;
  /** Auto-mark already fired for this chapter this session (a failure does not re-arm it). */
  alreadyTried: boolean;
  alreadySent: boolean;
  scrollTop: number;
  clientHeight: number;
  scrollHeight: number;
}

/** A scroll caused by the reader follows their input closely; one caused by layout does not. */
export const INPUT_WINDOW_MS = 300;
export const inputIsRecent = (at: number | null, now: number): boolean =>
  at !== null && now - at >= 0 && now - at <= INPUT_WINDOW_MS;

/**
 * Dragging the scroll bar is scrolling by hand; a press on its track is not, since it jumps to the
 * end at once like the End key. A jump scrolls once, a drag many times while the button is down.
 */
export const barIsDragged = (scrollsWhileHeld: number): boolean => scrollsWhileHeld > 1;

/** A press lands on the bar when it is past the content of the scroller. */
export const onScrollBar = (x: number, left: number, contentWidth: number): boolean => x >= left + contentWidth;

/**
 * Reaching the end marks the chapter read only when it is the chapter on screen, the reader
 * scrolled it themselves (a restored position or a chapter switch does not count), and the
 * end of a text longer than the screen really was reached. Opening never marks.
 */
export function shouldAutoMark(i: AutoMarkInput): boolean {
  return (
    textIsCurrent(i.loadedNumber, i.current) &&
    inputIsRecent(i.lastInputAt, i.now) &&
    !i.isRead &&
    !i.alreadyTried &&
    !i.alreadySent &&
    reachedEnd(i.scrollTop, i.clientHeight, i.scrollHeight)
  );
}

/** A position is saved only for the chapter whose text is placed and on screen. */
export const mayRemember = (loadedNumber: string | null, current: string, hasStage: boolean): boolean =>
  hasStage && textIsCurrent(loadedNumber, current);

/** What the reader shows once the chapter list is known. */
export type ChapterLookup = "loading" | "failed" | "notFound" | "found";
export function lookupState(listLoaded: boolean, listFailed: boolean, hasEntry: boolean): ChapterLookup {
  if (listFailed) return "failed";
  if (!listLoaded) return "loading";
  return hasEntry ? "found" : "notFound";
}

/**
 * Keys that count as the reader scrolling by hand. Only the step keys: Home, End, PageUp,
 * PageDown and Space can jump to the end in one press and would mark (and, by the cascade,
 * mark every earlier chapter of) a chapter that was never read. They still scroll natively.
 */
export const SCROLL_KEYS = new Set(["ArrowUp", "ArrowDown"]);

/** Escape always; the side arrows only when focus is not on a control. */
export function handledKey(key: string, onControl: boolean): "close" | "prev" | "next" | null {
  if (key === "Escape") return "close";
  if (onControl) return null;
  if (key === "ArrowLeft") return "prev";
  if (key === "ArrowRight") return "next";
  return null;
}

/** A key scrolls the text on its own only with the sheet closed and focus inside the stage. */
export const scrollKeyCounts = (key: string, settingsOpen: boolean, focusInStage: boolean): boolean =>
  SCROLL_KEYS.has(key) && !settingsOpen && focusInStage;
