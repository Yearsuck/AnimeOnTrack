import type { YearRecap } from "../types";

/** The year to look back on: until the end of February, the one that has just ended. */
export function recapYear(today: Date): number {
  return today.getMonth() < 2 ? today.getFullYear() - 1 : today.getFullYear();
}

/** Less than this says nothing about a year. */
export function worthARecap(r: YearRecap): boolean {
  return r.episodes >= 10 || r.chapters >= 10;
}

export type RecapPage =
  | "intro"
  | "time"
  | "calendar"
  | "rhythm"
  | "marathon"
  | "shows"
  | "favourite"
  | "genres"
  | "scored"
  | "finds"
  | "manga"
  | "type"
  | "end";

/** Fewer chapters than this are not worth a page. */
export const MANGA_WORTH = 5;

const sum = (numbers: number[]) => numbers.reduce((a, b) => a + b, 0);

/** The pages that have something to tell. */
export function recapPages(r: YearRecap): RecapPage[] {
  const pages: [RecapPage, boolean][] = [
    ["intro", true],
    ["time", r.episodes > 0],
    ["calendar", r.active_days >= 2],
    ["rhythm", sum(r.weekdays) >= 10],
    ["marathon", r.marathon !== null],
    ["shows", r.top.length >= 2],
    ["favourite", r.favourite !== null && (r.top[0]?.count ?? 0) >= 5],
    ["genres", r.genres.length >= 3],
    ["scored", r.best_scored.length > 0],
    ["finds", [r.studio, r.oldest, r.gem].filter(Boolean).length >= 2],
    ["manga", r.chapters >= MANGA_WORTH && r.top_manga.length > 0],
    ["type", worthARecap(r)],
    ["end", true],
  ];
  return pages.filter(([, told]) => told).map(([page]) => page);
}

export type RecapType = "night" | "marathon" | "constant" | "loyal" | "explorer" | "reader";

/** Share of the marks with an hour made between midnight and five. */
export function nightShare(hours: number[]): number {
  const all = sum(hours);
  return all > 0 ? sum(hours.slice(0, 5)) / all : 0;
}

/** What stands out most of how someone watched: each trait is 1 when it is a clear case. */
export function recapType(r: YearRecap): RecapType {
  const traits: [RecapType, number][] = [
    ["night", nightShare(r.hours) / 0.3],
    ["marathon", (r.marathon?.episodes ?? 0) / 10],
    ["constant", Math.max(r.active_days / 180, r.longest_streak / 30)],
    ["loyal", r.episodes > 0 ? (r.top[0]?.count ?? 0) / r.episodes / 0.4 : 0],
    ["explorer", r.shows / 40],
    ["reader", r.chapters / (r.episodes * 3 + 30)],
  ];
  return traits.reduce((best, trait) => (trait[1] > best[1] ? trait : best))[0];
}

/** Per cent more (or less) than the year before; null when that one is too small to compare. */
export function comparedToBefore(r: YearRecap): number | null {
  const before = r.previous?.episodes ?? 0;
  return before >= 10 ? Math.round(((r.episodes - before) / before) * 100) : null;
}

/** Days of the year in columns of weeks, from Monday: `empty` places before the first one, and how
 *  strong each day is, from 0 to 4. */
export function calendarOf(year: number, days: number[]): { empty: number; levels: number[] } {
  const max = Math.max(1, ...days);
  return {
    empty: (new Date(year, 0, 1).getDay() + 6) % 7,
    levels: days.map((n) => (n === 0 ? 0 : Math.max(1, Math.ceil((n / max) * 4)))),
  };
}

/** Column (from 0) where each month starts in that calendar. */
export function monthColumns(year: number, empty: number): number[] {
  const start = new Date(year, 0, 1).getTime();
  return Array.from({ length: 12 }, (_, m) =>
    Math.floor((Math.round((new Date(year, m, 1).getTime() - start) / 86_400_000) + empty) / 7),
  );
}

/** Day `n` of the year (from 0), or of the run that starts at `iso`. */
export function dayAfter(iso: string, n: number): string {
  const d = new Date(`${iso}T12:00:00`);
  d.setDate(d.getDate() + n);
  const two = (x: number) => String(x).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
}

/** Index of the biggest number, the first of them. */
export function biggest(numbers: number[]): number {
  return numbers.indexOf(Math.max(...numbers));
}

/** Text cut to `max` as `width` measures it, with an ellipsis. */
export function fitText(text: string, max: number, width: (s: string) => number): string {
  if (width(text) <= max) return text;
  let end = text.length;
  while (end > 1 && width(`${text.slice(0, end).trimEnd()}…`) > max) end--;
  return `${text.slice(0, end).trimEnd()}…`;
}
