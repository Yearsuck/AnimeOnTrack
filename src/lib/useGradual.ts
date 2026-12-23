import { startTransition, useEffect, useState } from "react";

/** How many of `total` to show next, `step` more than `shown`. */
export function nextShown(shown: number, step: number, total: number): number {
  return Math.min(total, shown + step);
}

/**
 * How many rows of a long list to mount now: `first` at once, then `step` more per frame until all
 * `total` are there. Mounting hundreds of cards in one go froze the window for most of a second.
 * The rows end up in the page all the same, so scrolling, tabbing and restoring a scroll position
 * work as with the whole list. A new `resetKey` (another tab, sort or filter) starts over.
 *
 * Slice an array of elements that stays the same between two steps: React skips the rows it
 * already has.
 */
export function useGradual(total: number, resetKey: string, first = 24, step = 24): number {
  const [state, setState] = useState({ key: resetKey, shown: first });
  let shown = state.shown;
  if (state.key !== resetKey) {
    shown = first;
    setState({ key: resetKey, shown });
  }
  useEffect(() => {
    if (shown >= total) return;
    const frame = requestAnimationFrame(() =>
      startTransition(() =>
        setState((s) => (s.key === resetKey ? { key: resetKey, shown: nextShown(s.shown, step, total) } : s))
      )
    );
    return () => cancelAnimationFrame(frame);
  }, [shown, total, resetKey, step]);
  return Math.min(shown, total);
}
