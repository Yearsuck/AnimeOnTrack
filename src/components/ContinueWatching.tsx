import { useT } from "../i18n";
import { resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import { leftHalfway, useWatchPositions } from "../lib/watchPositions";
import type { Episode, PendingGroup, Series, WatchPosition } from "../types";
import "../styles/watched.css";

const MOST = 4;

type OnWatch = (series: Series, episode: Episode, origin: Element) => void;

/** The episodes left halfway, above the pending list: one click goes on from the same minute. */
export function ContinueWatching({ groups, onWatch }: { groups: PendingGroup[]; onWatch: OnWatch }) {
  const t = useT();
  const left = leftHalfway(groups, useWatchPositions(), MOST);
  if (left.length === 0) return null;
  return (
    <section className="continue" aria-labelledby="continue-watching">
      <h3 id="continue-watching" className="section-title">
        {t("watch.continue")}
      </h3>
      <ul className="continue-list">
        {left.map((item) => (
          <li key={item.episode.id}>
            <Card {...item} onWatch={onWatch} />
          </li>
        ))}
      </ul>
    </section>
  );
}

function Card({
  series,
  episode,
  position,
  onWatch,
}: {
  series: Series;
  episode: Episode;
  position: WatchPosition;
  onWatch: OnWatch;
}) {
  const t = useT();
  const cover = resolveCoverUrl(series.cover_url);
  const [coverFailed, markCoverFailed] = useCoverFailure(series.cover_url);
  const minutes = Math.max(1, Math.round((position.duration - position.seconds) / 60));
  return (
    <button type="button" className="continue-card" onClick={(e) => onWatch(series, episode, e.currentTarget)}>
      <span className="continue-cover">
        {cover && !coverFailed && <img src={cover} alt="" width={48} height={68} onError={markCoverFailed} />}
      </span>
      <span className="continue-main">
        <span className="continue-title" title={series.title}>{series.title}</span>
        <span className="continue-text">
          {t("common.episodeNumber", { number: episode.number })} · {t("watch.minutesLeft", { count: minutes })}
        </span>
      </span>
      <svg className="continue-play" viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
        <path d="M8 5.5v13l10.5-6.5z" fill="currentColor" />
      </svg>
      <span
        className="watched-bar"
        aria-hidden="true"
        style={{ transform: `scaleX(${position.seconds / position.duration})` }}
      />
    </button>
  );
}
