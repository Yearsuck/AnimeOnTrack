import { useEffect, useMemo, useState } from "react";
import { mangaScoreStats, mangaStats, type MangaStats } from "../../api";
import { ScoreStatsCard } from "../../components/ScoreStatsCard";
import { useLang, useT } from "../../i18n";
import { useFormatNumber } from "../../lib/formatNumber";
import { STATS_RANGES, heatCells, rangeDays, type StatsRange } from "../../lib/mangaDiscover";
import { BarChart } from "../StatsRings";
import "../../styles/manga-stats.css";
import "../../styles/parity-pending.css";

const RING_SIZE = 120;
const RING_STROKE = 12;
const RING_R = (RING_SIZE - RING_STROKE) / 2;
const RING_C = 2 * Math.PI * RING_R;

function HeroFig({ label, value, sub, lead }: { label: string; value: string; sub?: string; lead?: boolean }) {
  return (
    <div className={lead ? "hero-fig hero-fig-lead" : "hero-fig"}>
      <span className="hero-fig-label">{label}</span>
      <b className="hero-fig-value">{value}</b>
      {sub && <span className="hero-fig-note">{sub}</span>}
    </div>
  );
}

function LedgerFig({ label, value }: { label: string; value: string }) {
  return (
    <div className="ledger-fig">
      <dt className="ledger-fig-label">{label}</dt>
      <dd className="ledger-fig-value">{value}</dd>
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
      <div className="mstats-legend muted" aria-hidden="true">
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
    <div className="page stats-page manga-stats-page">
      <div className="page-head">
        <h2 className="page-title">{t("nav.stats")}</h2>
        <div className="spacer" />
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
        <div className="stats-hero stats-hero-skeleton" role="status" aria-label={t("common.loading")} aria-busy="true">
          <div className="hero-figs">
            {[0, 1, 2, 3].map((i) => (
              <div className={i === 0 ? "hero-fig hero-fig-lead" : "hero-fig"} key={i} aria-hidden="true">
                <div className="skeleton skeleton-hero-label" />
                <div className="skeleton skeleton-hero-val" />
                <div className="skeleton skeleton-hero-sub" />
              </div>
            ))}
          </div>
        </div>
      )}

      {data && (
        <div className="stats-insights">
          <div className="stats-hero">
            <div className="hero-figs">
              <HeroFig lead label={t("mangaStats.kpiRead")} value={n(data.chapters_read)} />
              <HeroFig
                label={t("mangaStats.kpiInProgress")}
                value={n(data.series_in_progress)}
                sub={t("mangaStats.kpiInProgressSub", { total: n(data.library_size) })}
              />
              <HeroFig label={t("mangaStats.kpiUnread")} value={n(data.unread_total)} sub={t("mangaStats.kpiUnreadSub")} />
              <HeroFig label={t("mangaStats.kpiCaughtUp")} value={`${pct} %`} />
            </div>
          </div>

          {data.novel_volumes_read + data.novel_chapters_read > 0 && (
            <section className="stats-ledger mstats-ledger">
              <dl className="ledger-figs">
                {data.novel_volumes_read > 0 && <LedgerFig label={t("mangaStats.novelVolumes")} value={n(data.novel_volumes_read)} />}
                {data.novel_chapters_read > 0 && <LedgerFig label={t("mangaStats.novelChapters")} value={n(data.novel_chapters_read)} />}
              </dl>
            </section>
          )}

          {noReads && range === "all" && (
            <div className="empty stats-note" role="note">
              <strong>{t("mangaStats.emptyTitle")}</strong>
              <p className="muted">{t("mangaStats.emptyBody")}</p>
            </div>
          )}

          <div className="stats-pair stats-row">
            <section className="stats-block">
              <h3 className="stats-block-title">{t("mangaStats.perDay")}</h3>
              {noReads ? (
                <p className="muted">{t("mangaStats.noneInRange")}</p>
              ) : (
                <Heatmap days={data.per_day} />
              )}
              <p className="muted">
                {t("mangaStats.streak", { current: data.streak_current, best: data.streak_best })}
              </p>
            </section>
            <section className="stats-block mstats-ringpanel">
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
                <h3 className="stats-block-title">{t("mangaStats.kpiCaughtUp")}</h3>
                <p className="muted">
                  {t("mangaStats.caughtUpHelp", { pct, unread: n(data.unread_total) })}
                </p>
              </div>
            </section>
          </div>

          <div className="stats-pair stats-row">
            <section className="stats-block">
              <h3 className="stats-block-title">{t("mangaStats.genres")}</h3>
              {data.genres.length ? <BarChart data={data.genres} /> : <p className="muted">{t("mangaStats.noneInRange")}</p>}
            </section>
            <section className="stats-block">
              <h3 className="stats-block-title">{t("mangaStats.formats")}</h3>
              {formats.length ? <BarChart data={formats} /> : <p className="muted">{t("mangaStats.noneInRange")}</p>}
              <h3 className="stats-block-title mstats-sub">{t("mangaStats.top")}</h3>
              {data.top.length ? (
                <ol className="mstats-top">
                  {data.top.map((item) => (
                    <li key={item.title}>
                      <span>{item.title}</span>
                      <span className="muted">{t("mangaStats.topCount", { count: n(item.count) })}</span>
                    </li>
                  ))}
                </ol>
              ) : (
                <p className="muted">{t("mangaStats.noneInRange")}</p>
              )}
            </section>
          </div>
        </div>
      )}

      <ScoreStatsCard title={t("score.stats.titleManga")} fetchStats={mangaScoreStats} reloadKey={version} />
    </div>
  );
}
