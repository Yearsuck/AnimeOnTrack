import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { Manga, Marked } from "../api";
import { useMarkUndo } from "../components/useMarkUndo";

/** The reader, the Undo it leaves behind and the version that makes the manga lists read again. */
export function useMangaReading() {
  const [reading, setReading] = useState<{ manga: Manga; number: string } | null>(null);
  const [mangaVersion, setMangaVersion] = useState(0);
  const mangaChanged = useCallback(() => setMangaVersion((n) => n + 1), []);
  const readManga = useCallback((manga: Manga, number: string) => setReading({ manga, number }), []);
  // Here and not in the reader: closing it must not take the Undo away.
  const readerUndo = useMarkUndo(mangaChanged);
  const offerReaderUndo = readerUndo.offer;
  const onReaderMark = useCallback((marked: Marked) => offerReaderUndo(marked, true), [offerReaderUndo]);
  const readingRef = useRef(false);
  readingRef.current = reading !== null;
  const closeReader = useCallback(() => {
    setReading(null);
    mangaChanged();
  }, [mangaChanged]);
  useEffect(() => {
    const unlisten = listen("manga-refreshed", mangaChanged);
    return () => {
      unlisten.then((off) => off()).catch(() => {});
    };
  }, [mangaChanged]);
  return { reading, readingRef, mangaVersion, mangaChanged, readManga, readerUndo, onReaderMark, closeReader };
}
