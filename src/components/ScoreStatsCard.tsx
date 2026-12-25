import { useEffect, useState } from "react";
import type { ScoreStats } from "../api";
import { useT } from "../i18n";
import { formatScore } from "../lib/userScore";

/** "Your average score" and a column per whole point, for one kind of title. */
export function ScoreStatsCard({
  fetchStats,
  reloadKey,
}: {
  fetchStats: () => Promise<ScoreStats>;
  /** Changes when the data may have changed (tab shown again, library refreshed). */
  reloadKey?: unknown;
}) {
  const t = useT();
  const [stats, setStats] = useState<ScoreStats | null>(null);

  useEffect(() => {
    let cancelled = false;
    fetchStats().then(
      (s) => !cancelled && setStats(s),
      () => undefined
    );
    return () => {
      cancelled = true;
    };
    // `fetchStats` is a stable api wrapper; reload is driven by `reloadKey`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reloadKey]);

  if (!stats) return null;
  const max = Math.max(1, ...stats.distribution);
  return (
    <section className="stats-block">
      <h3 className="stats-block-title">{t("score.stats.title")}</h3>
      {stats.count === 0 || stats.average == null ? (
        <p className="empty">{t("score.stats.none")}</p>
      ) : (
        <div className="hourly-dist score-hist">
          <div className="hourly-dist-bars" role="img" aria-label={t("score.stats.distribution")}>
            {stats.distribution.map((n, point) => (
              <div className={`hourly-col${n > 0 ? " has" : ""}`} key={point} title={`${point}: ${n}`}>
                <div className="hourly-fill" style={{ transform: `scaleY(${n / max})` }} />
              </div>
            ))}
          </div>
          <div className="hourly-axis" aria-hidden="true">
            {stats.distribution.map((_, point) => (
              <span key={point}>{point}</span>
            ))}
          </div>
          <div className="hourly-label">
            {t("score.stats.average", { avg: formatScore(Math.round(stats.average * 10) / 10) })}
            {" · "}
            {t("score.stats.count", { count: stats.count })}
          </div>
        </div>
      )}
    </section>
  );
}
