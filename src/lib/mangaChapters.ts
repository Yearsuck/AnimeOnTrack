/** One chapter per number, out of the rows that arrive per language and group. */

import type { Chapter } from "../api";

export interface ChapterEntry {
  number: string;
  value: number;
  read: boolean;
  /** Not left to read: see `Chapter.extra`. */
  extra: boolean;
  /** The row to open. */
  chapter: Chapter;
}

export const chapterValue = (number: string): number => Number.parseFloat(number) || 0;

/** Proper names, in the backend's source preference order (`SourceKind::ALL`). */
export const SOURCE_NAMES: Record<string, string> = {
  mangadex: "MangaDex",
  atsumaru: "Atsumaru",
  mangataro: "MangaTaro",
  weebcentral: "Weeb Central",
  mangapill: "Mangapill",
  mangakatana: "MangaKatana",
  mangaoni: "Manga-Oni",
  manhwaweb: "ManhwaWeb",
  lectortmo: "LectorTMO",
  inmanga: "InManga",
};
const SOURCE_ORDER = Object.keys(SOURCE_NAMES);

export const sourceName = (source: string): string => SOURCE_NAMES[source] ?? source;

/** A copy on disk, then one readable in the app over a link out, the reader's languages and the source. */
function rank(c: Chapter, languages: string[]): number {
  const language = languages.indexOf(c.language);
  const source = SOURCE_ORDER.indexOf(c.source);
  return (
    (c.downloaded ? -50_000 : 0) +
    (c.external_url ? 10_000 : 0) +
    (language < 0 ? languages.length : language) * 100 +
    (source < 0 ? SOURCE_ORDER.length : source)
  );
}

/**
 * Every row of one chapter that opens in the app, best first: the order the reader falls back
 * through when a source gives no pages. `preferred` is the source remembered for the title, behind
 * a copy on disk; `picked` right now in the reader, ahead of it.
 */
export function readableRows(
  chapters: Chapter[],
  number: string,
  languages: string[],
  preferred?: string | null,
  picked = false
): Chapter[] {
  const bonus = picked ? 100_000 : 20_000;
  const score = (c: Chapter) => rank(c, languages) - (preferred && rowSource(c) === preferred ? bonus : 0);
  return chapters.filter((c) => c.number === number && !c.external_url).sort((a, b) => score(a) - score(b));
}

/** What a picked source is remembered by: a site can carry more than one language. */
export const rowSource = (c: Chapter): string => `${c.source}:${c.language}`;

/** Newest first. */
export function chapterList(chapters: Chapter[], read: string[], languages: string[]): ChapterEntry[] {
  const best = new Map<string, Chapter>();
  for (const c of chapters) {
    const held = best.get(c.number);
    if (!held || rank(c, languages) < rank(held, languages)) best.set(c.number, c);
  }
  const done = new Set(read);
  return [...best.values()]
    .map((chapter) => ({ number: chapter.number, value: chapterValue(chapter.number), read: done.has(chapter.number), extra: chapter.extra, chapter }))
    .sort((a, b) => b.value - a.value);
}

/** The lowest unread chapter; extras are not waited for. */
export function nextUnread(list: ChapterEntry[]): ChapterEntry | undefined {
  for (let i = list.length - 1; i >= 0; i--) if (!list[i].read && !list[i].extra) return list[i];
  return undefined;
}

/** The chapter that follows `number`, whether read or not; an extra only if read before. */
export function chapterAfter(list: ChapterEntry[], number: string): ChapterEntry | undefined {
  const value = chapterValue(number);
  for (let i = list.length - 1; i >= 0; i--) if (list[i].value > value && (list[i].read || !list[i].extra)) return list[i];
  return undefined;
}

/** The chapter that comes before `number`; an extra only if read before. */
export function chapterBefore(list: ChapterEntry[], number: string): ChapterEntry | undefined {
  const value = chapterValue(number);
  return list.find((c) => c.value < value && (c.read || !c.extra));
}

export const parseLanguages = (setting: string): string[] => setting.split(",").filter(Boolean);
