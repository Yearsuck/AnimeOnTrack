import { useEffect, useMemo, useState } from "react";
import { mangaScoreStats, mangaStats, type MangaStats } from "../../api";
import { ScoreStatsCard } from "../../components/ScoreStatsCard";
import { useLang, useT } from "../../i18n";
import { useFormatNumber } from "../../lib/formatNumber";
import { STATS_RANGES, heatCells, rangeDays, type StatsRange } from "../../lib/mangaDiscover";
import { BarChart } from "../StatsRings";
import "../../styles/manga-stats.css";

const RING_SIZE = 120;
const RING_STROKE = 12;
const RING_R = (RING_SIZE - RING_STROKE) / 2;
const RING_C = 2 * Math.PI * RING_R;

function Kpi({ label, value, sub }: { label: string; value: string; sub?: string }) {
  return (
    <div className="mstats-kpi">
      <span className="manga-meta">{label}</span>
      <b>{value}</b>
      {sub && <span className="manga-meta">{sub}</span>}
    </div>
  );
}

function Heatmap({ days }: { days: MangaStats["per_day"] }) {
  const t = useT();
  const { lang } = useLang();
  const cells = useMemo(() => heatCells(days), [days]);
  const fmt = (iso: string) => new Date(`${iso}T00:00:00`).toLocaleDateString(lang, { day: "numeric", month: "short" });
  return (
    <>
      <div className="mstats-heat" role="img" aria-label={t("mangaStats.perDay")}>
        {cells.map((c, i) =>
          c.date ? (
            <i
              key={c.date}
              className="mstats-cell"
              data-level={c.level}
              title={t("mangaStats.cellAria", { date: fmt(c.date), count: c.count })}
            />
          ) : (
            <i key={`pad${i}`} className="mstats-cell pad" aria-hidden="true" />
          )
        )}
      </div>
      <div className="mstats-legend manga-meta" aria-hidden="true">
        <span>{t("mangaStats.less")}</span>
        {[0, 1, 2, 3, 4].map((l) => (
          <i key={l} className="mstats-cell" data-level={l} />
        ))}
        <span>{t("mangaStats.more")}</span>
      </div>
    </>
  );
}

export function MangaStatsView({ version }: { version?: number }) {
  const t = useT();
  const n = useFormatNumber();
  const [range, setRange] = useState<StatsRange>("30d");
  const [data, setData] = useState<MangaStats | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let cancelled = false;
    setFailed(false);
    mangaStats(rangeDays(range)).then(
      (stats) => !cancelled && setData(stats),
      (err) => {
        if (cancelled) return;
        console.error("manga stats failed", err);
        setFailed(true);
      }
    );
    return () => {
      cancelled = true;
    };
  }, [range, attempt, version]);

  const formats = useMemo(
    () =>
      (data?.formats ?? []).map((f) => ({
        name: ["manga", "manhwa", "manhua"].includes(f.name) ? t(`manga.format.${f.name as "manga"}`) : f.name,
        count: f.count,
      })),
    [data, t]
  );

  const pct = data ? Math.round(Math.min(100, Math.max(0, data.caught_up_pct))) : 0;
  const noReads = !!data && data.chapters_read === 0;

  return (
    <div className="mstats">
      <div className="seg mstats-range" role="group" aria-label={t("mangaStats.rangeAria")}>
        {STATS_RANGES.map((r) => (
          <button
            key={r}
            type="button"
            className={`seg-btn${range === r ? " active" : ""}`}
            aria-pressed={range === r}
            onClick={() => {
              if (r === range) return;
              setData(null);
              setRange(r);
            }}
          >
            {t(`mangaStats.range.${r}`)}
          </button>
        ))}
      </div>

      {failed && (
        <div className="empty" role="alert">
          <p>{t("manga.loadFailed")}</p>
          <button type="button" className="btn btn-primary" onClick={() => setAttempt((x) => x + 1)}>
            {t("reader.retry")}
          </button>
        </div>
      )}
      {!data && !failed && (
        <div className="mstats-kpis" role="status" aria-label={t("common.loading")} aria-busy="true">
          {[0, 1, 2, 3].map((i) => (
            <div key={i} className="mstats-kpi mstats-skeleton" aria-hidden="true" />
          ))}
        </div>
      )}

      {data && (
        <>
          <div className="mstats-kpis">
            <Kpi label={t("mangaStats.kpiRead")} value={n(data.chapters_read)} />
            <Kpi
              label={t("mangaStats.kpiInProgress")}
              value={n(data.series_in_progress)}
              sub={t("mangaStats.kpiInProgressSub", { total: n(data.library_size) })}
            />
            <Kpi
              label={t("mangaStats.kpiUnread")}
              value={n(data.unread_total)}
              sub={t("mangaStats.kpiUnreadSub")}
            />
            <Kpi label={t("mangaStats.kpiCaughtUp")} value={`${pct} %`} />
          </div>

          {data.novel_volumes_read + data.novel_chapters_read > 0 && (
            <div className="mstats-kpis mstats-novels">
              {data.novel_volumes_read > 0 && <Kpi label={t("mangaStats.novelVolumes")} value={n(data.novel_volumes_read)} />}
              {data.novel_chapters_read > 0 && <Kpi label={t("mangaStats.novelChapters")} value={n(data.novel_chapters_read)} />}
            </div>
          )}

          {noReads && range === "all" && (
            <div className="mstats-empty" role="note">
              <strong>{t("mangaStats.emptyTitle")}</strong>
              <p className="manga-meta">{t("mangaStats.emptyBody")}</p>
            </div>
          )}

          <div className="mstats-two">
            <section className="mstats-panel">
              <h2>{t("mangaStats.perDay")}</h2>
              {noReads ? (
                <p className="manga-meta">{t("mangaStats.noneInRange")}</p>
              ) : (
                <Heatmap days={data.per_day} />
              )}
              <p className="manga-meta">
                {t("mangaStats.streak", { current: data.streak_current, best: data.streak_best })}
              </p>
            </section>
            <section className="mstats-panel mstats-ringpanel">
              <svg
                className="mstats-ring"
                viewBox={`0 0 ${RING_SIZE} ${RING_SIZE}`}
                width={RING_SIZE}
                height={RING_SIZE}
                role="img"
                aria-label={`${t("mangaStats.kpiCaughtUp")}: ${pct} %`}
              >
                <circle className="mstats-ring-track" cx={RING_SIZE / 2} cy={RING_SIZE / 2} r={RING_R} strokeWidth={RING_STROKE} />
                <circle
                  className="mstats-ring-fill"
                  cx={RING_SIZE / 2}
                  cy={RING_SIZE / 2}
                  r={RING_R}
                  strokeWidth={RING_STROKE}
                  strokeDasharray={RING_C}
                  strokeDashoffset={RING_C * (1 - pct / 100)}
                  transform={`rotate(-90 ${RING_SIZE / 2} ${RING_SIZE / 2})`}
                />
                <text x="50%" y="50%" textAnchor="middle" dominantBaseline="central" className="mstats-ring-text">
                  {pct} %
                </text>
              </svg>
              <div>
                <h2>{t("mangaStats.kpiCaughtUp")}</h2>
                <p className="manga-meta">
                  {t("mangaStats.caughtUpHelp", { pct, unread: n(data.unread_total) })}
                </p>
              </div>
            </section>
          </div>

          <div className="mstats-two">
            <section className="mstats-panel">
              <h2>{t("mangaStats.genres")}</h2>
              {data.genres.length ? <BarChart data={data.genres} /> : <p className="manga-meta">{t("mangaStats.noneInRange")}</p>}
            </section>
            <section className="mstats-panel">
              <h2>{t("mangaStats.formats")}</h2>
              {formats.length ? <BarChart data={formats} /> : <p className="manga-meta">{t("mangaStats.noneInRange")}</p>}
              <h2 className="mstats-sub">{t("mangaStats.top")}</h2>
              {data.top.length ? (
                <ol className="mstats-top">
                  {data.top.map((item) => (
                    <li key={item.title}>
                      <span>{item.title}</span>
                      <span className="manga-meta">{t("mangaStats.topCount", { count: n(item.count) })}</span>
                    </li>
                  ))}
                </ol>
              ) : (
                <p className="manga-meta">{t("mangaStats.noneInRange")}</p>
              )}
            </section>
          </div>
        </>
      )}

      <ScoreStatsCard title={t("score.stats.titleManga")} fetchStats={mangaScoreStats} reloadKey={version} />
    </div>
  );
}
