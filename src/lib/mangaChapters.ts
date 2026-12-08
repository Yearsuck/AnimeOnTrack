/** One chapter per number, out of the rows that arrive per language and group. */

import type { Chapter } from "../api";

export interface ChapterEntry {
  number: string;
  value: number;
  read: boolean;
  /** The row to open. */
  chapter: Chapter;
}

export const chapterValue = (number: string): number => Number.parseFloat(number) || 0;

/** A page readable in the app beats a link out; then the reader's language order. */
function rank(c: Chapter, languages: string[]): number {
  const language = languages.indexOf(c.language);
  return (c.external_url ? 100 : 0) + (language < 0 ? languages.length : language);
}

/** Newest first. */
export function chapterList(chapters: Chapter[], read: string[], languages: string[]): ChapterEntry[] {
  const best = new Map<string, Chapter>();
  for (const c of chapters) {
    const held = best.get(c.number);
    if (!held || rank(c, languages) < rank(held, languages)) best.set(c.number, c);
  }
  const done = new Set(read);
  return [...best.values()]
    .map((chapter) => ({ number: chapter.number, value: chapterValue(chapter.number), read: done.has(chapter.number), chapter }))
    .sort((a, b) => b.value - a.value);
}

/** The lowest unread chapter. */
export function nextUnread(list: ChapterEntry[]): ChapterEntry | undefined {
  for (let i = list.length - 1; i >= 0; i--) if (!list[i].read) return list[i];
  return undefined;
}

/** The chapter that follows `number`, whether read or not. */
export function chapterAfter(list: ChapterEntry[], number: string): ChapterEntry | undefined {
  const value = chapterValue(number);
  for (let i = list.length - 1; i >= 0; i--) if (list[i].value > value) return list[i];
  return undefined;
}

export const parseLanguages = (setting: string): string[] => setting.split(",").filter(Boolean);
