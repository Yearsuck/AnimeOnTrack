import { lazy, useCallback, useEffect, useRef, useState } from "react";
import { installInteractionTracker, posterOfLastInteraction, transitionTo } from "../lib/viewTransition";
import type { Series } from "../types";

// Once the module has loaded, render the component directly: React.lazy would
// still suspend on its first render inside the view transition's flushSync.
let loadedSeriesDetail: (typeof import("../views/SeriesDetail"))["SeriesDetail"] | null = null;
export const loadSeriesDetail = () =>
  import("../views/SeriesDetail").then((m) => {
    loadedSeriesDetail = m.SeriesDetail;
    return m;
  });
const SeriesDetail = lazy(() => loadSeriesDetail().then((m) => ({ default: m.SeriesDetail })));

/** The series page open over the current tab, and the way in and out of it. */
export function useSeriesDetail() {
  // A series' detail page is an overlay on top of the current tab, not a
  // tab of its own — see the render in App.tsx. Opening/closing it never
  // touches `view`, so whichever tab was showing underneath is never
  // unmounted and its scroll position needs no restoring at all: it was
  // simply never disturbed.
  const [selected, setSelected] = useState<Series | null>(null);
  const DetailView = loadedSeriesDetail ?? SeriesDetail;
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  // The poster the detail was opened from, so closing can morph the cover back.
  const openerRef = useRef<Element | null>(null);

  // Warm the detail chunk on the press that will open it.
  useEffect(() => installInteractionTracker(() => void loadSeriesDetail().catch(() => {})), []);
  // Open/close go through a view transition (poster <-> detail cover morph);
  // without support or with reduced motion it is a plain state change.
  const openSeries = useCallback(async (s: Series, opts?: { morph?: boolean }) => {
    // Opening a related series from inside a detail: no card to morph from.
    const from = selectedRef.current || opts?.morph === false ? null : posterOfLastInteraction();
    // The detail must be renderable synchronously inside the transition, or the
    // morph would have no target: wait for the chunk first (instant once cached).
    if (!loadedSeriesDetail) await loadSeriesDetail().catch(() => {});
    openerRef.current = from;
    transitionTo(() => setSelected(s), { from, opens: Boolean(loadedSeriesDetail) });
  }, []);
  const closingRef = useRef(false);
  const closeSeries = useCallback(() => {
    // A second Escape/click while the first close is in flight is ignored.
    if (!selectedRef.current || closingRef.current) return;
    closingRef.current = true;
    const opener = openerRef.current;
    transitionTo(() => setSelected(null), {
      findTo: () => (opener?.isConnected ? opener : null),
      after: () => {
        openerRef.current = null;
        closingRef.current = false;
      },
    });
  }, []);
  /** Changing tab closes the detail with no card to go back to. */
  const forgetOpener = useCallback(() => {
    openerRef.current = null;
  }, []);
  return { selected, setSelected, selectedRef, DetailView, openSeries, closeSeries, forgetOpener };
}
