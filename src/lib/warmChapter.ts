/** Gets a chapter ready before it is opened: how many pages it has, and the first ones on disk. */

import { mangaChapterPage, mangaChapterPageCount, mangaChapters, mangaGetLanguages, type Chapter } from "../api";
import { parseLanguages, readableRows } from "./mangaChapters";
import { loadPrefs } from "./readerPrefs";

const WARM_PAGES = 3;
/** Resting on a button this long is meaning to press it; passing over it is not. */
const REST_MS = 120;

export async function warmCopy({ source, source_chapter_id: id }: Pick<Chapter, "source" | "source_chapter_id">): Promise<void> {
  const count = await mangaChapterPageCount(source, id);
  await Promise.all(Array.from({ length: Math.min(count, WARM_PAGES) }, (_, i) => mangaChapterPage(source, id, i)));
}

const warmed = new Set<string>();

async function warmChapter(manga: { id: number; anilist_id: number }, number: string): Promise<void> {
  const key = `${manga.id}|${number}`;
  if (warmed.has(key)) return;
  warmed.add(key);
  try {
    const [{ chapters }, languages] = await Promise.all([mangaChapters(manga.id), mangaGetLanguages()]);
    const { source } = loadPrefs(localStorage, String(manga.anilist_id));
    const copy = readableRows(chapters, number, parseLanguages(languages), source)[0];
    if (copy) await warmCopy(copy);
  } catch (err) {
    // Only a head start: opening the chapter asks again and reports what fails.
    warmed.delete(key);
    console.warn("chapter not warmed", err);
  }
}

/** Handlers for a "read" button: resting on it, or pressing it, starts getting the chapter. */
export function warmOnIntent(manga: { id: number; anilist_id: number }, number: string) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const cancel = () => clearTimeout(timer);
  return {
    onPointerEnter: () => {
      cancel();
      timer = setTimeout(() => void warmChapter(manga, number), REST_MS);
    },
    onPointerLeave: cancel,
    onPointerDown: () => {
      cancel();
      void warmChapter(manga, number);
    },
  };
}
