/** Logic of the manga chapter reader (views/Reader.tsx), kept free of the DOM. */

export type ReaderMode = "paged-rtl" | "strip";
export type PageStep = 1 | -1;

const SWIPE_MIN_PX = 50;
const FLICK_MIN_PX = 20;
/** Pixels per millisecond. */
const FLICK_SPEED = 0.4;

/** Korean and Chinese comics scroll vertically; the rest reads like a book, right to left. */
export function readerMode(country: string | null): ReaderMode {
  return country === "KR" || country === "CN" ? "strip" : "paged-rtl";
}

/** A finger moving up this far is reading on; less is the drift of a tap. */
export const READ_ON_PX = 20;

/** A page this much taller than wide is a slice of a vertical strip: fitted to the screen it is unreadable. */
const STRIP_RATIO = 2.4;

export const isStripPage = (width: number, height: number): boolean => width > 0 && height / width >= STRIP_RATIO;

/** Page step of a key in paged mode; null for keys the reader does not use. */
export function keyStep(key: string, direction: "rtl" | "ltr" = "rtl"): PageStep | null {
  const forward = direction === "rtl" ? "ArrowLeft" : "ArrowRight";
  const back = direction === "rtl" ? "ArrowRight" : "ArrowLeft";
  if (key === forward || key === " " || key === "PageDown") return 1;
  if (key === back || key === "PageUp") return -1;
  return null;
}

/** The screen is three columns: the outer ones turn the page, the middle one is for the controls. */
export function tapZone(x: number, width: number, direction: "rtl" | "ltr" = "rtl"): PageStep | "menu" {
  if (x >= width / 3 && x <= (2 * width) / 3) return "menu";
  const left = x < width / 3;
  return left === (direction === "rtl") ? 1 : -1;
}

/** A page turns on a long enough drag, or a short quick flick. Right to left,
 *  dragging the page to the right brings the next one. */
export function swipeStep(
  dx: number,
  dy: number,
  direction: "rtl" | "ltr" = "rtl",
  elapsedMs = Infinity
): PageStep | null {
  const distance = Math.abs(dx);
  if (distance <= Math.abs(dy)) return null;
  const flick = distance >= FLICK_MIN_PX && distance / Math.max(elapsedMs, 1) >= FLICK_SPEED;
  if (distance < SWIPE_MIN_PX && !flick) return null;
  return dx > 0 === (direction === "rtl") ? 1 : -1;
}

export function clampPage(index: number, count: number): number {
  return Math.max(0, Math.min(index, count - 1));
}

export function preloadIndices(index: number, count: number, ahead = 4): number[] {
  const out: number[] = [];
  for (let i = index + 1; i <= index + ahead && i < count; i++) out.push(i);
  return out;
}

/** A page of one copy of a chapter, out of how many it has. */
export interface Place {
  page: number;
  count: number;
}

/** Where to go on from when a copy is left. One that never loaded says nothing: the earlier place stays. */
export function leftPlace(earlier: Place | null, page: number, count: number): Place | null {
  return count > 0 ? { page, count } : earlier;
}

/** The page of another source's copy of the chapter that is about as far in. */
export function samePlace(page: number, count: number, otherCount: number): number {
  if (count <= 1 || page <= 0) return 0;
  return clampPage(Math.round((page / (count - 1)) * (otherCount - 1)), otherCount);
}

/**
 * Whether the chapter counts as read. Showing the last page is not enough when it was not reached by
 * reading (scrubber, or opened there) or is the only one: then the reader has to go on past it.
 * `readFrom` is the lowest page a reading gesture started from, null before the first one.
 */
export function reachedEnd(index: number, count: number, how: { readFrom: number | null; beyond: boolean }): boolean {
  if (count <= 0 || index !== count - 1) return false;
  return how.beyond || (how.readFrom !== null && how.readFrom < index);
}

/** Returns true once: the first time the chapter has ended (`reachedEnd`). */
export function createFinishTracker(): (ended: boolean) => boolean {
  let done = false;
  return (ended) => {
    if (done || !ended) return false;
    done = true;
    return true;
  };
}

/** One request per page until it is evicted. A failed request stays cached, so
 *  only an explicit retry (evict, then get) asks again. */
export function createPageCache(load: (index: number) => Promise<string>) {
  const entries = new Map<number, Promise<string>>();
  return {
    has: (index: number) => entries.has(index),
    get(index: number): Promise<string> {
      let entry = entries.get(index);
      if (!entry) {
        entry = new Promise<string>((resolve) => resolve(load(index)));
        entries.set(index, entry);
      }
      return entry;
    },
    evict(index: number) {
      entries.delete(index);
    },
  };
}

/** Position of one page inside the strip's scroll container. */
export interface PageBox {
  top: number;
  height: number;
}

/** The page under the middle of the viewport; at the very bottom, the last page
 *  (a short closing page never reaches the middle). */
export function visiblePage(boxes: PageBox[], scrollTop: number, viewport: number, scrollHeight: number): number {
  if (scrollTop + viewport >= scrollHeight - 1) return clampPage(boxes.length - 1, boxes.length);
  const middle = scrollTop + viewport / 2;
  let page = 0;
  for (let i = 0; i < boxes.length && boxes[i].top <= middle; i++) page = i;
  return page;
}

/** Pages on screen or within one viewport of it. */
export function nearPages(boxes: PageBox[], scrollTop: number, viewport: number): number[] {
  const from = scrollTop - viewport;
  const to = scrollTop + 2 * viewport;
  return boxes.flatMap((box, i) => (box.top + box.height > from && box.top < to ? [i] : []));
}

export const MAX_ZOOM = 4;

/** Keeps a page scaled around the centre from being dragged off the screen. */
export function clampPan(x: number, y: number, scale: number, width: number, height: number) {
  const limit = (value: number, size: number) => {
    const max = (size * (scale - 1)) / 2;
    return Math.max(-max, Math.min(max, value));
  };
  return { x: limit(x, width), y: limit(y, height) };
}

/**
 * Where the strip has to be scrolled to so that what is at the top of the screen stays there after
 * the pages above changed height. `before` and `after` are the tops of the pages.
 */
export function keepPlace(before: number[], after: number[], scrollTop: number): number {
  let at = -1;
  while (at + 1 < before.length && before[at + 1] <= scrollTop) at++;
  return at < 0 || at >= after.length ? scrollTop : scrollTop + after[at] - before[at];
}
