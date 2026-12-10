import type { CatalogManga, MangaStatDay } from "../api";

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

export type StatsRange = "7d" | "30d" | "year" | "all";
export const STATS_RANGES: readonly StatsRange[] = ["7d", "30d", "year", "all"];

export function rangeDays(range: StatsRange): number | null {
  switch (range) {
    case "7d":
      return 7;
    case "30d":
      return 30;
    case "year":
      return 365;
    default:
      return null;
  }
}

/** 0 = nothing read, 1..4 = share of the busiest day. */
export function heatLevel(count: number, max: number): 0 | 1 | 2 | 3 | 4 {
  if (count <= 0 || max <= 0) return 0;
  return Math.min(4, Math.max(1, Math.ceil((count / max) * 4))) as 1 | 2 | 3 | 4;
}

export interface HeatCell {
  date: string | null;
  count: number;
  level: 0 | 1 | 2 | 3 | 4;
}

/**
 * Lays days out column per week (Monday first): blank cells pad the first week
 * so every row is a weekday. Dates are local `YYYY-MM-DD`.
 */
export function heatCells(days: MangaStatDay[]): HeatCell[] {
  if (!days.length) return [];
  const max = Math.max(0, ...days.map((d) => d.count));
  const first = new Date(`${days[0].date}T00:00:00`);
  const lead = Number.isNaN(first.getTime()) ? 0 : (first.getDay() + 6) % 7;
  const cells: HeatCell[] = Array.from({ length: lead }, () => ({ date: null, count: 0, level: 0 }));
  for (const d of days) cells.push({ date: d.date, count: d.count, level: heatLevel(d.count, max) });
  return cells;
}
