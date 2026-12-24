import { listPending } from "../api";
import type { Episode, PendingGroup, Series } from "../types";
import { episodeTarget } from "./episodeTarget";
import { launchEpisode } from "./launchEpisode";
import { resolveCoverUrl } from "./posterFallback";

export interface NextUp {
  series: Series;
  episode: Episode;
}

/**
 * What to play of a title just started: its first episode left. By row, or by name when the start
 * merged that row into the one the site already had.
 */
export function nextUp(groups: readonly PendingGroup[], seriesId: number, title: string): NextUp | null {
  const group = groups.find((g) => g.series.id === seriesId) ?? groups.find((g) => g.series.title === title);
  return group?.episodes.length ? { series: group.series, episode: group.episodes[0] } : null;
}

export const findNextUp = (seriesId: number, title: string): Promise<NextUp | null> =>
  listPending()
    .then((groups) => nextUp(groups, seriesId, title))
    .catch((e) => {
      console.error("listPending failed", e);
      return null;
    });

/** Opens it on the user's preferred site for it. */
export async function playNextUp(
  { series, episode }: { series: Series; episode: Pick<Episode, "id" | "url" | "number"> },
  origin?: Element | null,
): Promise<void> {
  const { url } = await episodeTarget(episode);
  await launchEpisode({
    url,
    origin,
    title: series.title,
    episode: episode.number,
    cover: resolveCoverUrl(series.cover_url),
  });
}
