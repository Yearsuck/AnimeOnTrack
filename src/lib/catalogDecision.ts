import { decideCatalogCard, startWatching } from "../api";
import type { CatalogAnime } from "../types";
import type { StartResult } from "./startWatchingQueue";

/** What `decide_catalog_card` needs to know about a catalog title. */
export function decideArgs(a: CatalogAnime, decision: "Want" | "Seen") {
  return {
    anilistId: a.id,
    title: a.title,
    url: a.url,
    posterUrl: a.cover_url,
    genres: a.genres,
    format: a.format ?? "",
    decision,
  } as const;
}

/** Follows a catalog title and looks it up on the active site. Never throws. */
export async function startTitle(a: CatalogAnime): Promise<StartResult> {
  try {
    const outcome = await startWatching(await decideCatalogCard(decideArgs(a, "Want")));
    if (outcome.type === "Linked") return "started";
    return outcome.type === "AlreadyLinked" ? "alreadyStarted" : "notFound";
  } catch (e) {
    console.error("start watching failed for", a.id, e);
    return "failed";
  }
}
