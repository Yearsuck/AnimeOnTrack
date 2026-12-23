export interface MaintenanceSteps {
  syncCatalog: () => Promise<unknown>;
  backfill: () => Promise<unknown>;
  link: () => Promise<unknown>;
  refreshStatus: () => Promise<unknown>;
  linkViaAnilist: () => Promise<unknown>;
}

/**
 * Fire-and-forget catalog maintenance, none of which blocks the UI. A failed step does not stop
 * the others. Deliberately sequential: the AniList-facing steps are each paced at ~28.6 req/min
 * against a 30/min cap, so overlapping them would just earn 429s.
 *
 * `onLinked` runs after each linking step: a series takes its cover from the catalog once it is
 * linked, so a list read before that keeps showing initials. It runs even if nothing new was
 * linked here, because the backend's own backfill may have linked the same rows first.
 */
export async function runCatalogMaintenance(steps: MaintenanceSteps, onLinked: () => unknown) {
  // Backfills anilist_catalog.start_date so "Esta temporada" can resolve unfollowed airing
  // shows too. Throttled server-side.
  await steps.syncCatalog().catch(() => {});
  // Refills the columns that predate the first full catalog crawl (duration, romaji,
  // studio...). Self-throttling: once no rows are stale it returns immediately, and an
  // interrupted run simply picks up where it left off on the next launch.
  await steps.backfill().catch(() => {});
  // Local and instant, but it needs the backfilled romaji titles to match well, so it goes
  // right after the backfill.
  await steps.link().catch(() => {});
  onLinked();
  // Paced AniList refresh of airing/recent statuses (~20s of requests, once per 45 min): after
  // the local linking so it never delays it.
  await steps.refreshStatus().catch(() => {});
  // Last: ~1 request per unlinked title, so it never delays the steps above.
  await steps.linkViaAnilist().catch(() => {});
  onLinked();
}
