import { useEffect, useState } from "react";
import type { ScoreStats } from "../api";
import { useT } from "../i18n";
import { formatScore } from "../lib/userScore";
import "../styles/score.css";

/** "Your average score" plus a bar per whole point, for one kind of title. */
export function ScoreStatsCard({
  title,
  fetchStats,
  reloadKey,
}: {
  title: string;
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
    <section className="score-stats stats-card" aria-label={title}>
      <h3 className="section-title">{title}</h3>
      {stats.count === 0 || stats.average == null ? (
        <p className="muted">{t("score.stats.none")}</p>
      ) : (
        <>
          <p className="score-stats-avg">
            {t("score.stats.average", { avg: formatScore(Math.round(stats.average * 10) / 10) })}
            <span className="muted"> · {t("score.stats.count", { count: stats.count })}</span>
          </p>
          <div className="score-bars" role="img" aria-label={t("score.stats.distribution")}>
            {stats.distribution.map((n, i) => (
              <ScoreBar key={i} point={i} count={n} fraction={n / max} />
            ))}
          </div>
        </>
      )}
    </section>
  );
}

function ScoreBar({ point, count, fraction }: { point: number; count: number; fraction: number }) {
  return (
    <>
      <span>{point}</span>
      <span className="score-bar-track">
        <span className="score-bar-fill" style={{ transform: `scaleX(${fraction})` }} />
      </span>
      <span className="muted">{count}</span>
    </>
  );
}
