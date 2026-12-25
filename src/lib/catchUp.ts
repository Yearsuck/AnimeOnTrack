import type { Episode } from "../types";

type Target = Pick<Episode, "series_id" | "number">;
type SetSeen = (seriesId: number, number: string, seen: boolean, fromPending?: boolean, joins?: number) => Promise<{ undo: number }>;
type UndoSeen = (undo: number) => Promise<void>;

/**
 * "Ponerme al día": mark every pending episode of a series seen (`eps` ascending).
 * Only the latest counts for the hourly chart, like the manga rule: the earlier
 * ones are marked through the cascade WITHOUT the Pending origin, then the latest
 * is marked from Pending (every earlier one is already seen, so only it is stamped).
 * Answers the one number that undoes it all, or null when there was nothing to mark.
 */
export async function catchUp(eps: Target[], setSeenCascade: SetSeen, undoSeen: UndoSeen): Promise<number | null> {
  if (eps.length < 2) return null;
  const before = eps[eps.length - 2];
  const last = eps[eps.length - 1];
  const first = await setSeenCascade(before.series_id, before.number, true, false);
  try {
    return (await setSeenCascade(last.series_id, last.number, true, true, first.undo)).undo;
  } catch (e) {
    // Do not leave a half catch-up behind.
    await undoSeen(first.undo).catch(() => {});
    throw e;
  }
}
