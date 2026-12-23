import type { MangaSourceState } from "../api";

export type SourceLabel = "unlinked" | "searching" | "failed" | "found" | "notForLanguages" | "notSearched" | "notFound";

/**
 * What to tell the reader about one source of a title. "Not found" only when the source was
 * really asked: a source never asked (languages it lacks, titles not fetched yet) is not a miss.
 */
export function sourceLabel(
  state: Pick<MangaSourceState, "blocked" | "failed" | "found" | "serves" | "searched"> & { asking?: boolean }
): SourceLabel {
  if (state.blocked) return "unlinked";
  if (state.asking) return "searching";
  if (state.failed) return "failed";
  if (state.found) return "found";
  if (!state.serves) return "notForLanguages";
  if (!state.searched) return "notSearched";
  return "notFound";
}
