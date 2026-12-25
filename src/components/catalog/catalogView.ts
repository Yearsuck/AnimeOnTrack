/** What the last answer on screen was for; null before the first one. */
export type Answered = "browse" | "results" | null;

export interface CatalogView {
  show: "failed" | "skeleton" | "browse" | "results";
  /** The rows shown answer an earlier question: dim them and put no count on them. */
  stale: boolean;
}

/**
 * What the catalogue (anime and manga) puts on screen while the answer to the current filters
 * is on its way: whatever was there, never old rows passed off as the new results.
 */
export function catalogView({
  browse,
  answered,
  current,
  failed,
}: {
  /** The filters ask for the browse screen. */
  browse: boolean;
  answered: Answered;
  /** The answer on screen is the one for the current filters. */
  current: boolean;
  /** The request for the current filters failed. */
  failed: boolean;
}): CatalogView {
  if (current) return { show: browse ? "browse" : "results", stale: false };
  if (failed) return { show: "failed", stale: false };
  if (answered === null) return { show: "skeleton", stale: false };
  // The browse screen reads its own rows: it needs no answer to come back to.
  if (browse) return { show: "browse", stale: false };
  return { show: answered, stale: true };
}
