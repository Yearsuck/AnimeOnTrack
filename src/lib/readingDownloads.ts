/**
 * What is downloaded, or on its way, of every manga and light novel. One copy for the whole app,
 * filled from the table and kept up to date by `reading-download`: a row subscribes to its own
 * chapter only, so the pages coming in redraw nothing else.
 */

import { useCallback, useSyncExternalStore } from "react";
import { listen } from "@tauri-apps/api/event";
import { readingDownloads, type ReadingDownload } from "../api";

export type ReadingStatus = "queued" | "downloading" | "downloaded" | "failed";

export interface ReadingItem {
  manga_id: number;
  number: string;
  /** The list a novel is read in; "" for manga. */
  language: string;
  status: ReadingStatus;
  /** Pages, while downloading; 0 when not known. */
  done: number;
  total: number;
  error: string | null;
}

/** Payload of the backend's `reading-download` event. */
export interface ReadingDownloadEvent extends Omit<ReadingItem, "status"> {
  status: "downloading" | "downloaded" | "failed" | "removed";
}

export type ReadingItems = ReadonlyMap<string, ReadingItem>;

export const readingKey = (mangaId: number, number: string, language = ""): string => `${mangaId}|${language}|${number}`;

const keyOf = (item: Pick<ReadingItem, "manga_id" | "number" | "language">) =>
  readingKey(item.manga_id, item.number, item.language);

export function applyEvent(items: ReadingItems, event: ReadingDownloadEvent): ReadingItems {
  const next = new Map(items);
  const { status, ...rest } = event;
  if (status === "removed") next.delete(keyOf(event));
  else next.set(keyOf(event), { ...rest, status });
  return next;
}

/** The table says `queued` until a chapter ends: how far one is only comes with the events. */
export function applyRows(items: ReadingItems, rows: ReadingDownload[]): ReadingItems {
  return new Map(
    rows.map((row) => {
      const key = keyOf(row);
      const held = items.get(key);
      if (row.status === "queued" && held?.status === "downloading") return [key, held];
      const { manga_id, number, language, status, error } = row;
      return [key, { manga_id, number, language, status, error, done: 0, total: 0 }];
    })
  );
}

export const percentOf = ({ done, total }: Pick<ReadingItem, "done" | "total">): number | null =>
  total > 0 ? Math.round((done * 100) / total) : null;

export interface ReadingSummary {
  downloaded: number;
  /** Queued or downloading. */
  active: number;
  failed: number;
}

export function summarize(items: ReadingItems, mangaId?: number): ReadingSummary {
  const sum = { downloaded: 0, active: 0, failed: 0 };
  for (const item of items.values()) {
    if (mangaId !== undefined && item.manga_id !== mangaId) continue;
    if (item.status === "downloaded") sum.downloaded++;
    else if (item.status === "failed") sum.failed++;
    else sum.active++;
  }
  return sum;
}

/** Of `numbers`, those neither on disk nor on their way, in the same order. */
export function notDownloaded(items: ReadingItems, mangaId: number, numbers: string[], language = ""): string[] {
  return numbers.filter((number) => {
    const status = items.get(readingKey(mangaId, number, language))?.status;
    return !status || status === "failed";
  });
}

/** How many of the next chapters to offer at once, given how many are left. */
export const batchSizes = (left: number): number[] => [5, 10, 25, 50].filter((n) => n < left);

let items: ReadingItems = new Map();
const listeners = new Set<() => void>();
let started = false;
let loading = false;
let again = false;

function publish(next: ReadingItems) {
  items = next;
  for (const tell of listeners) tell();
}

/** Read the table again. An event that arrives meanwhile is newer than the answer: ask once more. */
export async function reloadReadingDownloads(): Promise<void> {
  if (loading) {
    again = true;
    return;
  }
  loading = true;
  try {
    do {
      again = false;
      const rows = await readingDownloads();
      if (!again) publish(applyRows(items, rows));
    } while (again);
  } catch (err) {
    console.error("reading downloads failed", err);
  } finally {
    loading = false;
  }
}

function start() {
  if (started) return;
  started = true;
  listen<ReadingDownloadEvent>("reading-download", ({ payload }) => {
    if (loading) again = true;
    publish(applyEvent(items, payload));
  })
    .catch((err) => console.error("reading download events failed", err))
    .finally(() => void reloadReadingDownloads());
}

function subscribe(tell: () => void) {
  start();
  listeners.add(tell);
  return () => void listeners.delete(tell);
}

export const currentReadingItems = (): ReadingItems => items;

export function useReadingItem(mangaId: number, number: string, language = ""): ReadingItem | undefined {
  const key = readingKey(mangaId, number, language);
  return useSyncExternalStore(subscribe, useCallback(() => items.get(key), [key]));
}

/** The counts of one title, or of everything. */
export function useReadingSummary(mangaId?: number): ReadingSummary {
  // A string, so an event of another title gives the same snapshot and redraws nothing.
  const packed = useSyncExternalStore(
    subscribe,
    useCallback(() => Object.values(summarize(items, mangaId)).join("/"), [mangaId])
  );
  const [downloaded, active, failed] = packed.split("/").map(Number);
  return { downloaded, active, failed };
}
