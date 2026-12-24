// "I have an hour": a list of pending episodes that fits in it.
import type { Episode, PendingGroup, Series, WatchPosition } from "../types";
import { watchTarget } from "./watchTarget";

export interface PlanItem {
  series: Series;
  episode: Episode;
  minutes: number;
}

/** Offered lengths, in minutes. */
export const PLAN_LENGTHS = [30, 60, 120, 180] as const;

function shuffled<T>(items: readonly T[], random: () => number): T[] {
  const out = [...items];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

/** What is left of an episode: less than all of it when it was left halfway. Not for a downloaded
 *  one, which the player of the computer opens from the start. */
export function minutesLeft(episode: Episode, whole: number, known: ReadonlyMap<number, WatchPosition>): number {
  const at = watchTarget(episode) === "download" ? undefined : known.get(episode.id);
  return Math.max(1, at ? Math.ceil((at.duration - at.seconds) / 60) : whole);
}

/** What was left halfway comes first, then one episode of each show in random order, then a second
 *  one of each, and so on. The episodes of a show always go in order. */
export function planWatch(
  groups: readonly PendingGroup[],
  known: ReadonlyMap<number, WatchPosition>,
  minutes: number,
  random: () => number = Math.random,
): PlanItem[] {
  const order = [...known.keys()]; // last watched first
  const halfway = (g: PendingGroup) =>
    g.episodes.length > 0 && watchTarget(g.episodes[0]) !== "download" ? order.indexOf(g.episodes[0].id) : -1;
  const started = groups.filter((g) => halfway(g) >= 0).sort((a, b) => halfway(a) - halfway(b));
  const plan: PlanItem[] = [];
  let left = minutes;
  let shows = [...started, ...shuffled(groups.filter((g) => halfway(g) < 0), random)];
  for (let round = 0; shows.length > 0; round++) {
    shows = shows.filter(({ series, episodes, episode_minutes }) => {
      const episode = episodes[round];
      if (!episode) return false;
      const takes = minutesLeft(episode, episode_minutes, known);
      // The next one of this show has to wait for this one, so the show is out.
      if (takes > left) return false;
      left -= takes;
      plan.push({ series, episode, minutes: takes });
      return true;
    });
  }
  return plan;
}

/** The plan as Pending is now: an episode may have been downloaded, half watched, or be offered by
 *  another site under another id. `pending` is false when it is not in the list any more. */
export function planNow(plan: readonly PlanItem[], groups: readonly PendingGroup[], known: ReadonlyMap<number, WatchPosition>) {
  const byId = new Map(groups.flatMap((g) => g.episodes.map((episode) => [episode.id, { g, episode }])));
  return plan.map((item) => {
    let found = byId.get(item.episode.id);
    if (!found) {
      const g = groups.find((x) => x.series.id === item.series.id) ?? groups.find((x) => x.series.title === item.series.title);
      const episode = g?.episodes.find((e) => e.number === item.episode.number);
      if (g && episode) found = { g, episode };
    }
    if (!found) return { ...item, pending: false };
    const { g, episode } = found;
    return { series: g.series, episode, minutes: minutesLeft(episode, g.episode_minutes, known), pending: true };
  });
}

/** When each episode starts, and when the last one ends, in ms. Those already watched take no time. */
export function planTimes(plan: readonly { minutes: number; pending: boolean }[], now: number) {
  let at = now;
  const starts = plan.map((item) => {
    if (!item.pending) return null;
    const start = at;
    at += item.minutes * 60_000;
    return start;
  });
  return { starts, end: at };
}
