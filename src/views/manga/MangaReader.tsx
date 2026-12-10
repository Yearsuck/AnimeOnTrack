import { useCallback, useEffect, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import {
  mangaChapterPage,
  mangaChapterPageCount,
  mangaChapters,
  mangaGetLanguages,
  mangaLastPage,
  mangaSetPage,
  mangaSetRead,
  openEpisode,
  type Manga,
} from "../../api";
import { chapterAfter, chapterList, parseLanguages, type ChapterEntry } from "../../lib/mangaChapters";
import { Reader } from "../Reader";

/** Connects the reader to the stored chapters of one manga. */
export function MangaReader({
  manga,
  number,
  onClose,
  onChanged,
}: {
  manga: Manga;
  number: string;
  onClose: () => void;
  onChanged: () => void;
}) {
  const [list, setList] = useState<ChapterEntry[] | null>(null);
  /** Chapter on screen and the page it opens at; changes only once both are known. */
  const [at, setAt] = useState<{ number: string; page: number } | null>(null);

  useEffect(() => {
    let cancelled = false;
    Promise.all([mangaChapters(manga.id), mangaGetLanguages()]).then(
      ([data, languages]) => !cancelled && setList(chapterList(data.chapters, data.read, parseLanguages(languages))),
      (err) => {
        console.error("manga reader: chapters failed", err);
        if (!cancelled) onClose();
      }
    );
    return () => {
      cancelled = true;
    };
  }, [manga.id]);

  const show = useCallback(
    (target: string) =>
      mangaLastPage(manga.id, target)
        .catch(() => null)
        .then((page) => setAt({ number: target, page: page ?? 0 })),
    [manga.id]
  );

  useEffect(() => {
    show(number);
  }, [number, show]);

  const current = at?.number ?? number;
  const entry = list?.find((c) => c.number === current);
  const next = list ? chapterAfter(list, current) : undefined;
  const chapterId = entry?.chapter.source_chapter_id ?? "";
  const source = entry?.chapter.source ?? "";

  const finished = useCallback(() => {
    // A finished chapter reopens at its start.
    mangaSetPage(manga.id, current, 0)
      .then(() => mangaSetRead(manga.id, current, true))
      .then(onChanged)
      .catch((err) => console.error("manga reader: mark read failed", err));
  }, [manga.id, current, onChanged]);

  // Chapters that live on an official site open there instead, however they were chosen.
  const external = entry?.chapter.external_url;
  useEffect(() => {
    if (!external) return;
    openEpisode(external).catch((err) => console.error("open chapter failed", err));
    onClose();
  }, [external]);

  if (!entry || !at || external) return null;

  return (
    <Reader
      title={manga.title}
      number={current}
      country={manga.country}
      prefsKey={String(manga.anilist_id)}
      initialPage={at.page}
      loadPageCount={() => mangaChapterPageCount(source, chapterId)}
      loadPage={async (index) => convertFileSrc(await mangaChapterPage(source, chapterId, index))}
      onPageChange={(page) => {
        mangaSetPage(manga.id, current, page).catch(() => {});
      }}
      onFinished={finished}
      onClose={onClose}
      nextNumber={next?.number}
      onNext={next ? () => show(next.number) : undefined}
    />
  );
}
