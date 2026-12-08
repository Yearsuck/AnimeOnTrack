/** Logic of the manga chapter reader (views/Reader.tsx), kept free of the DOM. */

export type ReaderMode = "paged-rtl" | "strip";
export type PageStep = 1 | -1;

const SWIPE_MIN_PX = 50;

/** Korean and Chinese comics scroll vertically; the rest reads like a book, right to left. */
export function readerMode(country: string | null): ReaderMode {
  return country === "KR" || country === "CN" ? "strip" : "paged-rtl";
}

/** Page step of a key in paged mode; null for keys the reader does not use. */
export function keyStep(key: string): PageStep | null {
  if (key === "ArrowLeft" || key === " " || key === "PageDown") return 1;
  if (key === "ArrowRight" || key === "PageUp") return -1;
  return null;
}

/** Right to left: the left half of the page goes forward. */
export function clickStep(x: number, width: number): PageStep {
  return x < width / 2 ? 1 : -1;
}

/** Right to left: dragging the page to the right brings the next one. */
export function swipeStep(dx: number, dy: number): PageStep | null {
  if (Math.abs(dx) < SWIPE_MIN_PX || Math.abs(dx) <= Math.abs(dy)) return null;
  return dx > 0 ? 1 : -1;
}

export function clampPage(index: number, count: number): number {
  return Math.max(0, Math.min(index, count - 1));
}

export function preloadIndices(index: number, count: number, ahead = 2): number[] {
  const out: number[] = [];
  for (let i = index + 1; i <= index + ahead && i < count; i++) out.push(i);
  return out;
}

/** Returns true once: the first time the last page of a non-empty chapter is shown. */
export function createFinishTracker(): (index: number, count: number) => boolean {
  let done = false;
  return (index, count) => {
    if (done || count <= 0 || index !== count - 1) return false;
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
