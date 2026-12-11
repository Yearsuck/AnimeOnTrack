import type { MangaLibraryItem } from "../api";
import { mangaFormat, type MangaFormat } from "./mangaFormat";
import { MANGA_STATUSES, normalizeStatus, type MangaStatus } from "./mangaHome";
import { readFraction } from "./mangaProgress";
import { byScore } from "./userScore";

export { MANGA_STATUSES, type MangaStatus };
export type MangaTab = MangaStatus | "all";
export type MangaSort = "recent" | "title" | "unread" | "progress" | "score";

export const MANGA_TABS: readonly MangaTab[] = [...MANGA_STATUSES, "all"];
export const MANGA_SORTS: readonly MangaSort[] = ["recent", "title", "unread", "progress", "score"];

export interface MangaLibraryFilters {
  query: string;
  format: MangaFormat | "all";
  genre: string;
  onlyNew: boolean;
}

export const NO_FILTERS: MangaLibraryFilters = { query: "", format: "all", genre: "all", onlyNew: false };

export function statusOf(item: MangaLibraryItem): MangaStatus {
  return normalizeStatus(item.manga.reading_status);
}

export function filtersActive(f: MangaLibraryFilters): boolean {
  return f.query.trim() !== "" || f.format !== "all" || f.genre !== "all" || f.onlyNew;
}

/** Everything except the status tab, so tab counts never promise rows the grid will not show. */
export function applyFilters(items: MangaLibraryItem[], f: MangaLibraryFilters): MangaLibraryItem[] {
  const q = f.query.trim().toLowerCase();
  return items.filter((it) => {
    const m = it.manga;
    if (q && !`${m.title} ${m.title_native ?? ""}`.toLowerCase().includes(q)) return false;
    if (f.format !== "all" && mangaFormat(m.country, m.format) !== f.format) return false;
    if (f.genre !== "all" && !(m.genres ?? []).includes(f.genre)) return false;
    if (f.onlyNew && it.unread <= 0) return false;
    return true;
  });
}

export function tabCounts(items: MangaLibraryItem[]): Record<MangaTab, number> {
  const c: Record<MangaTab, number> = { reading: 0, planned: 0, completed: 0, paused: 0, dropped: 0, all: items.length };
  for (const it of items) c[statusOf(it)] += 1;
  return c;
}

const byTitle = (a: MangaLibraryItem, b: MangaLibraryItem) => a.manga.title.localeCompare(b.manga.title);

// Most recently read first; never-read rows (null) go last, title breaks ties.
function byRecent(a: MangaLibraryItem, b: MangaLibraryItem): number {
  if (a.last_read_at == null && b.last_read_at == null) return byTitle(a, b);
  if (a.last_read_at == null) return 1;
  if (b.last_read_at == null) return -1;
  return b.last_read_at.localeCompare(a.last_read_at) || byTitle(a, b);
}

export function sortItems(items: MangaLibraryItem[], sort: MangaSort): MangaLibraryItem[] {
  const list = [...items];
  switch (sort) {
    case "title":
      return list.sort(byTitle);
    case "score":
      return list.sort(byScore((it: MangaLibraryItem) => it.manga.user_score, byRecent));
    case "unread":
      return list.sort((a, b) => b.unread - a.unread || byRecent(a, b));
    case "progress":
      return list.sort(
        (a, b) => readFraction(b.read_count, b.total) - readFraction(a.read_count, a.total) || byRecent(a, b)
      );
    default:
      return list.sort(byRecent);
  }
}

export function visibleItems(
  items: MangaLibraryItem[],
  tab: MangaTab,
  sort: MangaSort
): MangaLibraryItem[] {
  return sortItems(tab === "all" ? items : items.filter((it) => statusOf(it) === tab), sort);
}

/** Sorted, unique genres across the library. */
export function genreOptions(items: MangaLibraryItem[]): string[] {
  const set = new Set<string>();
  for (const it of items) for (const g of it.manga.genres ?? []) set.add(g);
  return [...set].sort((a, b) => a.localeCompare(b));
}

/** Caps the chip row but keeps the active genre visible. */
export function visibleGenres(all: string[], active: string, showAll: boolean, cap = 12): string[] {
  if (showAll || all.length <= cap) return all;
  const head = all.slice(0, cap);
  if (active !== "all" && !head.includes(active) && all.includes(active)) return [...head.slice(0, cap - 1), active];
  return head;
}

export function readOutOfTotal(item: MangaLibraryItem): string {
  // No chapter list (novels, titles not being read): nothing to count.
  return item.total ? `${item.read_count} / ${item.total}` : "";
}

/** Same stored value as the anime library: unknown or unreadable falls back. */
export function parseStored<T extends string>(raw: string | null, allowed: readonly T[], fallback: T): T {
  return raw && (allowed as readonly string[]).includes(raw) ? (raw as T) : fallback;
}
