import { useCallback, useRef, useState } from "react";
import { posterOfLastInteraction, transitionTo } from "../lib/viewTransition";

/** The manga page open over the current tab, with the ones it was reached from. */
export function useMangaPages() {
  const [mangaId, setMangaIdRaw] = useState<number | null>(null);
  // Manga pages opened from a related title, to go back through (newest last).
  const [mangaTrail, setMangaTrail] = useState<number[]>([]);
  const mangaIdRef = useRef(mangaId);
  mangaIdRef.current = mangaId;
  const mangaTrailRef = useRef(mangaTrail);
  mangaTrailRef.current = mangaTrail;
  /** Open (or close, with null) a manga page from a list: no related history behind it. */
  const setMangaId = useCallback((id: number | null) => {
    setMangaTrail([]);
    setMangaIdRaw(id);
  }, []);
  const openRelatedManga = useCallback((id: number) => {
    const cur = mangaIdRef.current;
    if (cur === id) return;
    if (cur !== null) setMangaTrail((tr) => [...tr, cur]);
    setMangaIdRaw(id);
  }, []);
  /** Open from a card: the poster grows into the detail's cover, as for an anime. */
  const mangaOpenerRef = useRef<Element | null>(null);
  const openManga = useCallback(
    (id: number) => {
      const from = posterOfLastInteraction();
      mangaOpenerRef.current = from;
      transitionTo(() => setMangaId(id), { from, opens: true });
    },
    [setMangaId]
  );
  /** Back from a manga page: to the one it was opened from, else out of the page. */
  const mangaBack = useCallback(() => {
    const tr = mangaTrailRef.current;
    if (tr.length === 0) {
      const opener = mangaOpenerRef.current;
      mangaOpenerRef.current = null;
      transitionTo(() => setMangaIdRaw(null), { findTo: () => (opener?.isConnected ? opener : null) });
      return;
    }
    const rest = tr.slice(0, -1);
    // Kept current here: system back can close several layers before the next render.
    mangaTrailRef.current = rest;
    setMangaTrail(rest);
    setMangaIdRaw(tr[tr.length - 1]);
  }, []);
  return { mangaId, mangaIdRef, mangaTrail, setMangaId, openRelatedManga, openManga, mangaBack };
}
