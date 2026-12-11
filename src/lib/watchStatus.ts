import type { MessageKey } from "../i18n";

export const WATCH_STATUSES = ["watching", "planned", "completed", "paused", "dropped"] as const;
export type WatchStatus = (typeof WATCH_STATUSES)[number];

export function parseWatchStatus(value: string | null | undefined): WatchStatus | null {
  return (WATCH_STATUSES as readonly string[]).includes(value ?? "") ? (value as WatchStatus) : null;
}

/** i18n key of a state label: the manga wording where it exists (planned, completed, paused, dropped). */
export function watchStatusKey(status: WatchStatus): MessageKey {
  return status === "watching" ? "watch.status.watching" : (`manga.status.${status}` as const);
}
