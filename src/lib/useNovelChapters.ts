import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { novelChapters, type NovelChapterList } from "../api";
import { followNovelChapters } from "./novelChapterFeed";
import { novelEntries, novelLanguage, novelLanguages } from "./novelChapters";
import { browserStore, loadNovelLanguage, saveNovelLanguage } from "./novelReaderPrefs";

/** The chapter list of a novel, kept up to date while its sources answer. */
export function useNovelChapters(mangaId: number) {
  const [list, setList] = useState<NovelChapterList | null>(null);
  const [failed, setFailed] = useState(false);
  const [chosen, setChosen] = useState(() => loadNovelLanguage(browserStore(), mangaId));
  const latest = useRef(0);

  /** `refresh: false` only reads what is stored: no source is asked. */
  const load = useCallback(async (refresh = true) => {
    const mine = ++latest.current;
    setFailed(false);
    try {
      const data = await novelChapters(mangaId, refresh);
      if (mine === latest.current) setList(data);
    } catch (err) {
      console.error("novel chapters failed", err);
      if (mine === latest.current) setFailed(true);
    }
  }, [mangaId]);

  useEffect(() => {
    setChosen(loadNovelLanguage(browserStore(), mangaId));
    setList(null);
    const stop = followNovelChapters(
      mangaId,
      (refresh) => void load(refresh),
      (on) => listen<number>("novel-chapters", (e) => on(e.payload))
    );
    return () => {
      latest.current++;
      stop();
    };
  }, [mangaId, load]);

  const languages = useMemo(() => (list ? novelLanguages(list) : []), [list]);
  const language = useMemo(() => (list ? novelLanguage(list, chosen) : undefined), [list, chosen]);
  const entries = useMemo(() => (list ? novelEntries(list, language) : []), [list, language]);
  const setLanguage = useCallback(
    (next: string) => {
      setChosen(next);
      saveNovelLanguage(browserStore(), mangaId, next);
    },
    [mangaId]
  );

  return { list, setList, failed, load, entries, languages, language, setLanguage };
}
