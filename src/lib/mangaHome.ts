/** Reading states, in the order the selector shows them. */
export const MANGA_STATUSES = ["reading", "planned", "completed", "paused", "dropped"] as const;
export type MangaStatus = (typeof MANGA_STATUSES)[number];

/** Anything the backend does not know maps to the default ("reading"). */
export function normalizeStatus(value: string | null | undefined): MangaStatus {
  return (MANGA_STATUSES as readonly string[]).includes(value ?? "") ? (value as MangaStatus) : "reading";
}

/** Index of the active tab (0 when it is not among the visible ones), for the sliding indicator. */
export function tabIndex(tabs: readonly string[], active: string): number {
  return Math.max(0, tabs.indexOf(active));
}
