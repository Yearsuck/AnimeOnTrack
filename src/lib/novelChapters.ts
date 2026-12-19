/** Chapter list of a light novel: one row per number, oldest first, grouped by volume. */

import type { NovelChapter, NovelChapterList } from "../api";

export interface NovelEntry {
  number: string;
  value: number;
  read: boolean;
  /** The row to open. */
  chapter: NovelChapter;
}

export interface VolumeGroup {
  /** null: chapters the site does not file under a volume. */
  volume: string | null;
  entries: NovelEntry[];
}

/** Proper names of the novel sources, by backend id. */
export const NOVEL_SOURCE_NAMES: Record<string, string> = {
  bakatsuki: "Baka-Tsuki",
  readnovelfull: "ReadNovelFull",
  tunovelaligera: "TuNovelaLigera",
};

export const novelSourceName = (source: string): string => NOVEL_SOURCE_NAMES[source] ?? source;

const value = (number: string): number => Number.parseFloat(number) || 0;

/**
 * One entry per number (read marks are keyed by number alone), the first row wins because the
 * backend lists the reader's languages first. Oldest first: a novel is read forwards.
 */
export function novelEntries(list: NovelChapterList): NovelEntry[] {
  const done = new Set(list.read);
  const seen = new Set<string>();
  const out: NovelEntry[] = [];
  for (const chapter of list.chapters) {
    if (seen.has(chapter.number)) continue;
    seen.add(chapter.number);
    out.push({ number: chapter.number, value: value(chapter.number), read: done.has(chapter.number), chapter });
  }
  return out.sort((a, b) => a.value - b.value);
}

/** Consecutive chapters of one volume share a group; a volume change starts a new one. */
export function groupByVolume(entries: NovelEntry[]): VolumeGroup[] {
  const groups: VolumeGroup[] = [];
  for (const entry of entries) {
    const volume = entry.chapter.volume?.trim() || null;
    const last = groups[groups.length - 1];
    if (last && last.volume === volume) last.entries.push(entry);
    else groups.push({ volume, entries: [entry] });
  }
  return groups;
}

/** The chapter after `number` (in reading order), read or not. */
export function entryAfter(entries: NovelEntry[], number: string): NovelEntry | undefined {
  const v = value(number);
  return entries.find((e) => e.value > v);
}

export function entryBefore(entries: NovelEntry[], number: string): NovelEntry | undefined {
  const v = value(number);
  for (let i = entries.length - 1; i >= 0; i--) if (entries[i].value < v) return entries[i];
  return undefined;
}

/** The first chapter not read yet. */
export function firstUnread(entries: NovelEntry[]): NovelEntry | undefined {
  return entries.find((e) => !e.read);
}

/** Title of a chapter row; a site that gives none falls back to the caller's "Chapter n". */
export function chapterHeading(entry: Pick<NovelEntry, "chapter">): string | null {
  return entry.chapter.title?.trim() || null;
}

/** The same list with `number` and everything before it marked read (what the backend does). */
export function markedThrough(entries: NovelEntry[], number: string): NovelEntry[] {
  const v = value(number);
  return entries.map((e) => (e.value <= v ? { ...e, read: true } : e));
}
