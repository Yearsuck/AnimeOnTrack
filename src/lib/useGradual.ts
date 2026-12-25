import { startTransition, useEffect, useState } from "react";

/** How many of `total` to show next, `step` more than `shown`. */
export function nextShown(shown: number, step: number, total: number): number {
  return Math.min(total, shown + step);
}

export interface Gradual {
  key: string;
  shown: number;
}

/** A state left over from another `resetKey` counts as not started. */
export function shownFor(state: Gradual, resetKey: string, first: number): number {
  return state.key === resetKey ? state.shown : first;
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
  const [state, setState] = useState<Gradual>({ key: resetKey, shown: first });
  // The reset is derived here and stored from an effect. Stored during render it was lost when a
  // step still pending from the previous list was applied after it: that brought the old key
  // back and the new list stayed at `first` rows.
  const shown = shownFor(state, resetKey, first);
  useEffect(() => {
    if (state.key !== resetKey) setState({ key: resetKey, shown: first });
  }, [state.key, resetKey, first]);
  useEffect(() => {
    if (shown >= total) return;
    const frame = requestAnimationFrame(() =>
      startTransition(() =>
        setState((s) => (s.key === resetKey ? { key: resetKey, shown: nextShown(s.shown, step, total) } : s))
      )
    );
    return () => cancelAnimationFrame(frame);
  }, [shown, total, resetKey, first, step]);
  return Math.min(shown, total);
}
