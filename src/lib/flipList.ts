import { useLayoutEffect, useRef, type RefObject } from "react";
import { prefersReducedMotion } from "./motion";

export interface Point {
  left: number;
  top: number;
}

/**
 * The slide that makes an item seem to come from where it was, or null when it did not move or
 * neither place is on screen (sliding hundreds of rows nobody sees only costs frames).
 */
export function slideFrom(before: Point | undefined, now: Point, scrollTop: number, viewHeight: number): Point | null {
  if (!before) return null;
  const left = before.left - now.left;
  const top = before.top - now.top;
  if (Math.abs(left) < 1 && Math.abs(top) < 1) return null;
  const visible = (y: number) => y > scrollTop - viewHeight * 0.5 && y < scrollTop + viewHeight * 1.5;
  return visible(before.top) || visible(now.top) ? { left, top } : null;
}

const DURATION_MS = 280;

/** Where the children are, with whatever is above the list counted: it can come and go too. */
function placesOf(list: HTMLElement): [HTMLElement, Point][] {
  const items = [...list.querySelectorAll<HTMLElement>(":scope > [data-series]")];
  const above = items[0]?.offsetParent === list ? list.offsetTop : 0;
  return items.map((el) => [el, { left: el.offsetLeft, top: el.offsetTop + above }]);
}

/**
 * Slides the children of `ref` to their new place when `order` changes (one left, or the sort
 * changed) instead of letting them jump. Children are told apart by `data-series`. Transform only;
 * a new change starts from where the running slide is.
 */
export function useFlipList(ref: RefObject<HTMLElement | null>, order: string): void {
  const places = useRef(new Map<string, Point>());
  useLayoutEffect(() => {
    const list = ref.current;
    if (!list) {
      places.current.clear();
      return;
    }
    const scroller = list.closest(".view-panel");
    const scrollTop = scroller?.scrollTop ?? 0;
    const viewHeight = scroller?.clientHeight ?? window.innerHeight;
    const still = prefersReducedMotion();
    const next = new Map<string, Point>();
    // Offsets ignore a running transform, so all are read first and in one layout.
    const items = placesOf(list);
    for (const [el, place] of items) next.set(el.dataset.series!, place);
    for (const [el, place] of items) {
      const slide = still ? null : slideFrom(places.current.get(el.dataset.series!), place, scrollTop, viewHeight);
      if (!slide || typeof el.animate !== "function") continue;
      const running = new DOMMatrixReadOnly(getComputedStyle(el).transform);
      el.getAnimations().filter((a) => a.id === "flip-list").forEach((a) => a.cancel());
      el.animate(
        [{ transform: `translate(${slide.left + running.e}px, ${slide.top + running.f}px)` }, { transform: "none" }],
        { id: "flip-list", duration: DURATION_MS, easing: "cubic-bezier(0.16, 1, 0.3, 1)" }
      );
    }
    places.current = next;
  }, [ref, order]);

  // A block that grows or shrinks (more episodes shown, a resized window) moves the ones below
  // without a slide, and so does what opens or closes above the list: note where they are now, or
  // the next slide would start from the old place.
  useLayoutEffect(() => {
    const list = ref.current;
    if (!list || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      for (const [el, place] of placesOf(list)) places.current.set(el.dataset.series!, place);
    });
    observer.observe(list);
    if (list.parentElement) observer.observe(list.parentElement);
    return () => observer.disconnect();
  }, [ref]);
}
