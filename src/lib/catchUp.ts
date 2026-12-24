import type { Episode } from "../types";

type Target = Pick<Episode, "series_id" | "number">;
type SetSeen = (seriesId: number, number: string, seen: boolean, fromPending?: boolean) => Promise<unknown>;

/**
 * "Ponerme al día": mark every pending episode of a series seen (`eps` ascending).
 * Only the latest counts for the hourly chart, like the manga rule: the earlier
 * ones are marked through the cascade WITHOUT the Pending origin, then the latest
 * is marked from Pending (every earlier one is already seen, so only it is stamped).
 */
export async function catchUp(eps: Target[], setSeenCascade: SetSeen): Promise<void> {
  if (eps.length < 2) return;
  const first = eps[0];
  const before = eps[eps.length - 2];
  const last = eps[eps.length - 1];
  try {
    await setSeenCascade(before.series_id, before.number, true, false);
    await setSeenCascade(last.series_id, last.number, true, true);
  } catch (e) {
    // Do not leave a half catch-up behind (step 1 can also leave sibling rows seen).
    await setSeenCascade(first.series_id, first.number, false, false).catch(() => {});
    throw e;
  }
}

type ListEpisodes = (seriesId: number) => Promise<Pick<Episode, "number" | "seen">[]>;

/**
 * Undo is safe only while the highest seen episode is still the catch-up's last:
 * unmarking `first` cascades over every later episode, so anything marked since
 * (a newer episode) would be wiped too.
 */
export async function canUndoCatchUp(eps: Target[], listEpisodes: ListEpisodes): Promise<boolean> {
  if (eps.length === 0) return false;
  const last = parseFloat(eps[eps.length - 1].number);
  if (Number.isNaN(last)) return false;
  for (const sid of new Set(eps.map((e) => e.series_id))) {
    const rows = await listEpisodes(sid);
    if (rows.some((r) => r.seen && parseFloat(r.number) > last)) return false;
  }
  return true;
}

/**
 * Unmarking the first pending episode cascades every later one back to unseen,
 * which is exactly the state before the catch-up (the earlier ones stay seen).
 * Returns false (and changes nothing) when state moved on since the catch-up.
 */
export async function undoCatchUp(
  eps: Target[],
  setSeenCascade: SetSeen,
  listEpisodes: ListEpisodes,
): Promise<boolean> {
  if (!(await canUndoCatchUp(eps, listEpisodes))) return false;
  await setSeenCascade(eps[0].series_id, eps[0].number, false, false);
  return true;
}
