import type { CatalogManga } from "../api";

export type RailId = "popular" | "trending" | "manhwa" | "manhua" | "new" | "novel";
export const RAILS: readonly RailId[] = ["popular", "trending", "manhwa", "manhua", "new", "novel"];

/** Appends a page, keeping the first copy of any id (rails can shift between pages). */
export function mergePage(prev: CatalogManga[], next: CatalogManga[]): CatalogManga[] {
  const seen = new Set(prev.map((m) => m.id));
  return [...prev, ...next.filter((m) => !seen.has(m.id))];
}

/**
 * Page sizes differ per rail (manhua merges two countries), so only an empty page
 * or one with nothing new marks the end.
 */
export function hasMorePages(prev: CatalogManga[], next: CatalogManga[]): boolean {
  return mergePage(prev, next).length > prev.length;
}

/** AniList scores are 0-100; shown as 8.6. Null when there is none. */
export function scoreLabel(average: number | null | undefined): string | null {
  if (average == null || average <= 0) return null;
  return (average / 10).toFixed(1);
}
