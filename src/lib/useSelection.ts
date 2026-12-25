import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { useBackLayer } from "./backStack";

/** Anything Escape has to close before it gets to the screen itself. The filters docked beside a grid
 *  are not one: they take their own Escape while the focus is in them. */
const LAYERS = '.sheet-backdrop, [aria-modal="true"], .menu-list[data-state="open"]';

/** The selection after a click on a card: it comes in, or goes out if it was there. */
export function toggled<T>(selected: ReadonlyMap<number, T>, id: number, item: T): ReadonlyMap<number, T> {
  const next = new Map(selected);
  if (!next.delete(id)) next.set(id, item);
  return next;
}

export interface Selection<T> {
  /** Cards are being picked: a click selects instead of opening. */
  selecting: boolean;
  selected: ReadonlyMap<number, T>;
  start: () => void;
  /** Picks a card or lets it go; the first one starts selecting. */
  toggle: (id: number, item: T) => void;
  /** Forget the cards and go on selecting: for when the filters change, or what is selected would go
   *  on being acted on without being seen. */
  clear: () => void;
  /** Leave. The keyboard goes to the button that starts it (`SelectToggle`). */
  end: () => void;
}

/** Selecting cards of the grid of `page`. While `busy` acts on them, nothing changes what is selected. */
export function useSelection<T>(busy: boolean, page: RefObject<HTMLElement | null>): Selection<T> {
  const [selecting, setSelecting] = useState(false);
  const [selected, setSelected] = useState<ReadonlyMap<number, T>>(new Map());
  const busyRef = useRef(busy);
  busyRef.current = busy;
  const handBack = useRef(false);

  const start = useCallback(() => setSelecting(true), []);
  // The same map when there was nothing: this runs on every key of a search.
  const clear = useCallback(() => setSelected((was) => (was.size ? new Map() : was)), []);
  const toggle = useCallback((id: number, item: T) => {
    if (busyRef.current) return;
    setSelecting(true);
    setSelected((was) => toggled(was, id, item));
  }, []);
  const end = useCallback(() => {
    // The bar goes away with whatever had the focus in it (a button disabled meanwhile has lost it).
    const focused = document.activeElement;
    handBack.current = !focused || focused === document.body || !!focused.closest(".batch-bar");
    clear();
    setSelecting(false);
  }, [clear]);

  // Once nothing is busy: until then the button is disabled and cannot take the focus.
  useEffect(() => {
    if (selecting || busy || !handBack.current) return;
    handBack.current = false;
    page.current?.querySelector<HTMLElement>("[data-select-toggle]")?.focus();
  }, [selecting, busy, page]);

  // Back on a phone does what Escape does.
  useBackLayer(selecting && !busy, end);
  useEffect(() => {
    if (!selecting || busy) return;
    function onKey(e: KeyboardEvent) {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      // A search box with text keeps its own Escape: it empties it.
      const clearing = e.target instanceof HTMLInputElement && e.target.type === "search" && e.target.value !== "";
      if (clearing || document.querySelector(LAYERS) || page.current?.closest("[inert], [hidden]")) return;
      e.preventDefault();
      end();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [selecting, busy, end, page]);

  return { selecting, selected, start, toggle, clear, end };
}
