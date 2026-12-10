/** Reading states, in the order the selector shows them. */
export const MANGA_STATUSES = ["reading", "planned", "completed", "paused", "dropped"] as const;
export type MangaStatus = (typeof MANGA_STATUSES)[number];

/** Anything the backend does not know maps to the default ("reading"). */
export function normalizeStatus(value: string | null | undefined): MangaStatus {
  return (MANGA_STATUSES as readonly string[]).includes(value ?? "") ? (value as MangaStatus) : "reading";
}

/** How many pending series get a big card; the rest go into the compact list. */
export const HERO_COUNT = 4;

/** Splits the pending list into big cards and compact rows, keeping the order. */
export function splitPending<T>(items: T[], heroCount = HERO_COUNT): { hero: T[]; rest: T[] } {
  return { hero: items.slice(0, heroCount), rest: items.slice(heroCount) };
}

/** Index of the active tab (0 when it is not among the visible ones), for the sliding indicator. */
export function tabIndex(tabs: readonly string[], active: string): number {
  return Math.max(0, tabs.indexOf(active));
}
