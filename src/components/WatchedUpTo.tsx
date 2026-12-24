import { useT } from "../i18n";
import { clock, useWatchPosition } from "../lib/watchPositions";

/** Where an episode was left: the time next to its label and a bar along the bottom of its row
 *  (the row is `position: relative`). Nothing when it was not started. */
export function WatchedUpTo({ episodeId }: { episodeId: number }) {
  const t = useT();
  const position = useWatchPosition(episodeId);
  if (!position) return null;
  const at = clock(position.seconds);
  return (
    <>
      <span className="watched-tag" title={t("watch.leftAt", { at, total: clock(position.duration) })}>
        {at}
      </span>
      <span className="watched-bar" aria-hidden="true" style={{ transform: `scaleX(${position.seconds / position.duration})` }} />
    </>
  );
}
