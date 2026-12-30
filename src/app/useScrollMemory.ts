import { useEffect, useRef } from "react";

/** Each tab's own scroll position, kept while it is away. `rememberScroll` goes before the switch. */
export function useScrollMemory<View extends string>(view: View) {
  // Every tab besides Stats fully unmounts on switch (see the render in App.tsx),
  // which used to reset its scroll to the top — annoying on long lists
  // (Library, Catalog) where switching away and back meant scrolling all the
  // way back down. Remember each tab's own scroll offset (inside its
  // .view-panel, which now owns its own scroll — see the app-shell layout
  // in styles.css) and restore it.
  const scrollPositions = useRef<Partial<Record<View, number>>>({});
  const panelRef = useRef<HTMLDivElement | null>(null);
  function rememberScroll() {
    if (panelRef.current) scrollPositions.current[view] = panelRef.current.scrollTop;
  }
  useEffect(() => {
    const target = scrollPositions.current[view];
    if (!target) return;
    // The incoming tab's data (Pending/Library/Catalog...) often fetches and
    // renders after this effect first fires, growing the panel past what it
    // was on the previous paint — a one-shot scroll here would just get
    // overwritten once the real rows land. Keep nudging it back until the
    // panel's height settles, budgeted by wall-clock time rather than a
    // frame count: a Tauri IPC round-trip for a long list can easily take
    // longer than a handful of animation frames.
    const deadline = performance.now() + 5000;
    // Whoever starts scrolling, clicking or typing meanwhile decides where the page is.
    let stopped = false;
    const stop = () => {
      stopped = true;
    };
    const INPUTS = ["wheel", "touchstart", "pointerdown", "keydown"] as const;
    // On capture: the Enter that chose this tab in the quick search is still on its way up.
    INPUTS.forEach((name) => window.addEventListener(name, stop, { passive: true, capture: true }));
    let lastHeight = -1;
    let stableFrames = 0;
    const tick = () => {
      const el = panelRef.current;
      if (!el || stopped) return;
      el.scrollTop = target;
      const h = el.scrollHeight;
      stableFrames = h === lastHeight ? stableFrames + 1 : 0;
      lastHeight = h;
      if (stableFrames < 6 && performance.now() < deadline) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    return () => {
      stop();
      INPUTS.forEach((name) => window.removeEventListener(name, stop, { capture: true }));
    };
  }, [view]);
  return { panelRef, rememberScroll };
}
