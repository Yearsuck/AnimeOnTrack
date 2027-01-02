import { useCallback, useEffect, useRef, useState } from "react";
import { mangaPendingCount, pendingCount } from "../api";
import { pop } from "../lib/motion";
import type { MediaKind } from "../views/manga/MediaKindSwitch";

/** The count on the Pendientes tab and the signal that makes its list read again. */
export function usePendingBadge(kind: MediaKind, mangaVersion: number) {
  const [pending, setPending] = useState(0);
  // Pendientes badge: a quick pop when the count changes (not on the first load).
  const badgeRef = useRef<HTMLSpanElement | null>(null);
  const prevPending = useRef(0);
  // Set by refreshBadge: false only for the very first count load (the startup
  // count landing is not something to celebrate, even when it is 0 -> N later).
  const popOk = useRef(false);
  const countLoaded = useRef(false);
  useEffect(() => {
    if (prevPending.current === pending) return;
    prevPending.current = pending;
    if (popOk.current) pop(badgeRef.current);
  }, [pending]);
  // Pendientes' equivalent of `airingRefreshSignal`: bumping it makes the
  // mounted Pending view re-fetch its episode list. The badge alone is not
  // enough — `refreshBadge` only re-counts, so without this the list under
  // the badge kept showing the pre-refresh episodes (stale after startup's
  // background refresh(), after the topbar "Actualizar", and after the
  // SeriesDetail overlay marked episodes seen on top of it).
  const [pendingRefreshSignal, setPendingRefreshSignal] = useState(0);
  const kindRef = useRef(kind);
  kindRef.current = kind;
  /** Episodes in the list on screen, as Pending last read it. */
  const listedCount = useRef<number | null>(null);
  const refreshBadge = useCallback(async () => {
    try {
      const asked = kindRef.current;
      const n = await (asked === "manga" ? mangaPendingCount() : pendingCount());
      if (kindRef.current !== asked) return;
      popOk.current = countLoaded.current;
      countLoaded.current = true;
      setPending(n);
      // Something changed since the list was read (a link made in the background).
      if (asked === "anime" && listedCount.current !== null && listedCount.current !== n) {
        setPendingRefreshSignal((v) => v + 1);
      }
    } catch {
      /* no source yet */
    }
  }, []);
  // The list may have been read after the count, with more written in between.
  const onPendingCount = useCallback((n: number) => {
    if (kindRef.current === "manga") return;
    listedCount.current = n;
    popOk.current = countLoaded.current;
    countLoaded.current = true;
    setPending(n);
  }, []);
  // The badge counts what this mode's Pendientes lists. Changing mode is not news: no pop.
  useEffect(() => {
    countLoaded.current = false;
  }, [kind]);
  useEffect(() => {
    void refreshBadge();
  }, [kind, mangaVersion, refreshBadge]);

  // The `onChanged` every view should get: the badge and the Pendientes list
  // are two views of the same data, so they always move together. Passing
  // plain `refreshBadge` anywhere that can change the pending set is what let
  // the two drift apart. The one exception is Pendientes itself: it reads its own
  // list first, so it only needs the count (`refreshBadge`).
  const onPendingDataChanged = useCallback(async () => {
    await refreshBadge();
    setPendingRefreshSignal((n) => n + 1);
  }, [refreshBadge]);
  return { pending, badgeRef, pendingRefreshSignal, refreshBadge, onPendingCount, onPendingDataChanged };
}
