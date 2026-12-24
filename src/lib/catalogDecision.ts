import { decideCatalogCard, startWatching } from "../api";
import type { CatalogAnime } from "../types";
import { findNextUp, type NextUp } from "./firstEpisode";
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
  return (await startAndFind(a)).result;
}

/** The same, and the episode to play now. Never throws. */
export async function startAndFind(a: CatalogAnime): Promise<{ result: StartResult; next: NextUp | null }> {
  try {
    const id = await decideCatalogCard(decideArgs(a, "Want"));
    const outcome = await startWatching(id);
    if (outcome.type !== "Linked" && outcome.type !== "AlreadyLinked") return { result: "notFound", next: null };
    return {
      result: outcome.type === "Linked" ? "started" : "alreadyStarted",
      next: await findNextUp(id, a.title),
    };
  } catch (e) {
    console.error("start watching failed for", a.id, e);
    return { result: "failed", next: null };
  }
}
