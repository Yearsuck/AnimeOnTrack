import { episodeSources } from "../api";
import type { Episode } from "../types";

/** Where an episode opens: on the main site if it has it, else on the first of the user's order. */
export async function episodeTarget(episode: Pick<Episode, "id" | "url">): Promise<{ url: string; site: string | null }> {
  const [first] = await episodeSources(episode.id).catch(() => []);
  return { url: first?.url || episode.url, site: first?.site_name ?? null };
}
