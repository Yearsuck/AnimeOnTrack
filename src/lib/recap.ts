import type { YearRecap } from "../types";

/** The year to look back on: until the end of February, the one that has just ended. */
export function recapYear(today: Date): number {
  return today.getMonth() < 2 ? today.getFullYear() - 1 : today.getFullYear();
}

/** Less than this says nothing about a year. */
export function worthARecap(r: YearRecap): boolean {
  return r.episodes >= 10 || r.chapters >= 10;
}

export type RecapPage = "intro" | "time" | "shows" | "months" | "genres" | "manga" | "end";

/** The pages that have something to tell. */
export function recapPages(r: YearRecap): RecapPage[] {
  const pages: [RecapPage, boolean][] = [
    ["intro", true],
    ["time", r.episodes > 0],
    ["shows", r.top.length >= 2],
    ["months", r.months.filter((n) => n > 0).length >= 2],
    ["genres", r.genres.length >= 3],
    ["manga", r.chapters > 0 && r.top_manga.length > 0],
    ["end", true],
  ];
  return pages.filter(([, told]) => told).map(([page]) => page);
}

/** Index of the month with most episodes, the first of them. */
export function bestMonth(months: number[]): number {
  return months.indexOf(Math.max(...months));
}

/** Text cut to `max` as `width` measures it, with an ellipsis. */
export function fitText(text: string, max: number, width: (s: string) => number): string {
  if (width(text) <= max) return text;
  let end = text.length;
  while (end > 1 && width(`${text.slice(0, end).trimEnd()}…`) > max) end--;
  return `${text.slice(0, end).trimEnd()}…`;
}
