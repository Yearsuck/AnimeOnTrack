import { useEffect, useState, type ReactNode } from "react";
import { useLang, useT } from "../../i18n";
import { formatDay } from "../../lib/intl";
import { useStatsShape } from "../../lib/statsShape";
import type { DayCount, DustyEntry, HourCount } from "../../types";
import { StatsHeatmap, type HeatmapSource } from "../StatsHeatmap";
import { BarChart, CategoryBlock, ShapeToggle, type Datum } from "../StatsRings";
import { STATS_TEXTS, type StatsMedium } from "./texts";

/** One labelled number. `note` undefined = no note line; null = an empty one. */
export interface Figure {
  label: string;
  value: string;
  note?: ReactNode;
  /** 0-100: a progress bar under the value. */
  progress?: number;
}

/** A titled ranking or category block; `empty` shows when there is nothing to draw. */
export interface RankBlock {
  title: string;
  data: Datum[];
  empty: string;
}

/** What the summary tab shows. Each page maps its own data to this; the layout is shared. */
export interface InsightsModel {
  /** Four totals, the first one is the headline. */
  hero: Figure[];
  caveat: string | null;
  /** Changes with every load, so the heatmap follows. */
  loadKey: unknown;
  heatmap: HeatmapSource;
  marksByDay: DayCount[];
  marksSince: string | null;
  ledgers: { id: string; title: string; figures: Figure[] }[];
  top: RankBlock;
  rankings: [RankBlock, RankBlock];
  /** Drawn as bars or rings, the user's choice. */
  categories: [RankBlock, RankBlock];
  milestones: Figure[];
  /** null while loading. */
  hours: HourCount[] | null;
  popularity: { value: string; percent: number; label: string; help: string } | null;
  dusty: DustyEntry[];
}

export function axisDay(iso: string, locale: string): string {
  return formatDay(iso, locale, { day: "numeric", month: "short" });
}

function DayActivityChart({
  data,
  locale,
  emptyLabel,
}: {
  data: { day: string; count: number }[];
  locale: string;
  emptyLabel: string;
}) {
  const [grown, setGrown] = useState(false);
  useEffect(() => {
    const id = requestAnimationFrame(() => setGrown(true));
    return () => cancelAnimationFrame(id);
  }, []);
  const max = Math.max(1, ...data.map((d) => d.count));
  const total = data.reduce((s, d) => s + d.count, 0);
  const labelAt = new Set([0, Math.floor(data.length / 2), data.length - 1]);
  return (
    <div className="dayact">
      <div
        className="dayact-bars"
        role="img"
        aria-label={`${total} — ${emptyLabel}`}
      >
        {data.map((d, i) => {
          const pct = grown ? (d.count / max) * 100 : 0;
          const dayLabel = `${axisDay(d.day, locale)}: ${d.count}`;
          return (
            <div
              className={`dayact-col${d.count > 0 ? " has" : ""}`}
              key={d.day}
              tabIndex={0}
              role="img"
              aria-label={dayLabel}
              title={dayLabel}
            >
              <div className="dayact-fill" style={{ transform: `scaleY(${pct / 100})` }} />
              {labelAt.has(i) && <span className="dayact-tick">{axisDay(d.day, locale)}</span>}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function HourlyDistributionChart({
  data,
  dayLabel,
  nightLabel,
}: {
  data: HourCount[];
  dayLabel: string;
  nightLabel: string;
}) {
  const [grown, setGrown] = useState(false);
  useEffect(() => {
    const id = requestAnimationFrame(() => setGrown(true));
    return () => cancelAnimationFrame(id);
  }, []);
  const max = Math.max(1, ...data.map((d) => d.count));
  const peakHour = data.length > 0 ? data.reduce((a, b) => (a.count > b.count ? a : b)).hour : 0;
  const isDaytime = peakHour >= 6 && peakHour <= 18;
  const label = isDaytime ? dayLabel : nightLabel;

  return (
    <div className="hourly-dist">
      <div className="hourly-dist-bars" role="img" aria-label={`${data.reduce((s, d) => s + d.count, 0)} — ${label}`}>
        {data.map((d) => {
          const pct = grown ? (d.count / max) * 100 : 0;
          const hourLabel = `${d.hour}:00 — ${d.count}`;
          return (
            <div
              className={`hourly-col${d.count > 0 ? " has" : ""}`}
              key={d.hour}
              tabIndex={0}
              role="img"
              aria-label={hourLabel}
              title={hourLabel}
            >
              <div className="hourly-fill" style={{ transform: `scaleY(${pct / 100})` }} />
            </div>
          );
        })}
      </div>
      <div className="hourly-axis" aria-hidden="true">
        {[0, 6, 12, 18].map((hour) => (
          <span key={hour}>{hour}:00</span>
        ))}
      </div>
      <div className="hourly-label">{label}</div>
    </div>
  );
}

function RankSection({ block }: { block: RankBlock }) {
  return (
    <section className="stats-block">
      <h3 className="stats-block-title">{block.title}</h3>
      {block.data.length > 0 ? <BarChart data={block.data} coloured={false} /> : <div className="empty">{block.empty}</div>}
    </section>
  );
}

/** The summary tab of a statistics page, the same for anime and manga. */
export function InsightsLayout({
  model,
  medium,
  scores,
}: {
  model: InsightsModel;
  medium: StatsMedium;
  /** The block of the user's own scores. */
  scores: ReactNode;
}) {
  const t = useT();
  const { lang } = useLang();
  const [shape, setShape] = useStatsShape();
  const [activityTab, setActivityTab] = useState<"year" | "month">("year");
  const texts = STATS_TEXTS[medium];
  const { popularity } = model;
  const hasMarks = model.marksByDay.some((d) => d.count > 0);
  const hasHours = (model.hours ?? []).some((d) => d.count > 0);

  return (
    <div className="stats-insights">
      {/* 1. Hero band: the lifetime log. Totals on top, the year of activity they
          came from underneath, in one surface. It is the only boxed element on the
          tab; everything below sits on the page. */}
      <section className="stats-hero" aria-label={t("stats.insightsHeading")}>
        <dl className="hero-figs">
          {model.hero.map((f, i) => (
            <div className={i === 0 ? "hero-fig hero-fig-lead" : "hero-fig"} key={f.label}>
              <dt className="hero-fig-label">{f.label}</dt>
              <dd className={f.progress === undefined ? "hero-fig-value" : "hero-fig-value hero-fig-value-progress"}>
                {f.value}
              </dd>
              {f.progress !== undefined && (
                <dd className="hero-fig-progress">
                  <div
                    className="progress"
                    role="progressbar"
                    aria-valuenow={f.progress}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-label={f.label}
                  >
                    <span style={{ transform: `scaleX(${f.progress / 100})` }} />
                  </div>
                </dd>
              )}
              {f.note !== undefined && <dd className="hero-fig-note">{f.note}</dd>}
            </div>
          ))}
        </dl>
        {model.caveat && <p className="stats-caveat">{model.caveat}</p>}

        <div className="hero-activity">
          <div className="hero-activity-head">
            <h3 className="section-title">{t(texts.activity)}</h3>
            <div className="seg" role="tablist" aria-label={t(texts.activity)}>
              {(["year", "month"] as const).map((id) => (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={activityTab === id}
                  className={`seg-btn${activityTab === id ? " active" : ""}`}
                  onClick={() => setActivityTab(id)}
                >
                  {t(id === "year" ? "stats.activityTabYear" : "stats.activityTab30Days")}
                </button>
              ))}
            </div>
          </div>

          {activityTab === "year" ? (
            <StatsHeatmap source={model.heatmap} medium={medium} reloadKey={model.loadKey} />
          ) : (
            <div className="stats-30day-wrap">
              {hasMarks ? (
                <>
                  <div className="dayact-wrap">
                    <DayActivityChart data={model.marksByDay} locale={lang} emptyLabel={t(texts.marksHeading)} />
                  </div>
                  {model.marksSince && (
                    <p className="stats-caveat">{t(texts.marksCaveat, { date: model.marksSince })}</p>
                  )}
                </>
              ) : (
                <div className="empty">{t(texts.marksEmpty)}</div>
              )}
            </div>
          )}
        </div>
      </section>

      {/* 2. Library ledger: where the list stands right now. Same figure
          language as the hero, one size down, no surface. */}
      {model.ledgers.map((ledger) => (
        <section className="stats-ledger" aria-labelledby={ledger.id} key={ledger.id}>
          <h3 id={ledger.id} className="stats-block-title">
            {ledger.title}
          </h3>
          <dl className="ledger-figs">
            {ledger.figures.map((f) => (
              <div className="ledger-fig" key={f.label}>
                <dt className="ledger-fig-label">{f.label}</dt>
                <dd className="ledger-fig-value">{f.value}</dd>
                {f.note !== undefined && <dd className="ledger-fig-note">{f.note}</dd>}
              </div>
            ))}
          </dl>
        </section>
      ))}

      {/* 3. Rankings (wide column) beside habits (narrow column). The rule
          between the two columns separates "what" from "how". */}
      <div className="stats-split">
        <div className="stats-main">
          <RankSection block={model.top} />

          <div className="stats-pair">
            {model.rankings.map((block) => (
              <RankSection block={block} key={block.title} />
            ))}
          </div>

          <div className="stats-pair">
            {model.categories.map((block, i) => (
              <section className="stats-block" key={block.title}>
                <div className="stats-block-head">
                  <h3 className="stats-block-title">{block.title}</h3>
                  {i === 0 && <ShapeToggle shape={shape} onChange={setShape} />}
                </div>
                <CategoryBlock data={block.data} shape={shape} emptyMessage={block.empty} coloured={false} />
              </section>
            ))}
          </div>
        </div>

        <aside className="stats-aside">
          <section className="stats-block">
            <h3 className="stats-block-title">{t("stats.milestonesSection")}</h3>
            <dl className="milestones">
              {model.milestones.map((m) => (
                <div className="milestone" key={m.label}>
                  <dt className="milestone-label">{m.label}</dt>
                  <dd className="milestone-value">{m.value}</dd>
                  {m.note !== undefined && <dd className="milestone-note">{m.note}</dd>}
                </div>
              ))}
            </dl>
          </section>

          <section className="stats-block">
            <h3 className="stats-block-title">{t(texts.hoursHeading)}</h3>
            {model.hours === null ? null : hasHours ? (
              <HourlyDistributionChart
                data={model.hours}
                dayLabel={t(texts.hoursDay)}
                nightLabel={t(texts.hoursNight)}
              />
            ) : (
              <div className="empty">{t("stats.hourlyEmpty")}</div>
            )}
          </section>

          {scores}

          {popularity && (
            <section className="stats-block">
              <h3 className="stats-block-title">{t("stats.popularityBiasHeading")}</h3>
              <div className="popbias">
                <div className="popbias-labels">
                  <span className="popbias-low">{t("stats.popularityBiasLow")}</span>
                  <span className="popbias-score">{popularity.value}</span>
                  <span className="popbias-high">{t("stats.popularityBiasHigh")}</span>
                </div>
                <div
                  className="popbias-meter"
                  role="meter"
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={Math.round(popularity.percent * 10) / 10}
                  aria-valuetext={popularity.value}
                  aria-label={popularity.label}
                >
                  <div className="popbias-track">
                    <div className="popbias-fill" style={{ transform: `scaleX(${popularity.percent / 100})` }} />
                    <div className="popbias-marker" style={{ left: `${popularity.percent}%` }} />
                  </div>
                </div>
                <div className="popbias-sub">{popularity.label}</div>
                <p className="stats-caveat">{popularity.help}</p>
              </div>
            </section>
          )}

          {model.dusty.length > 0 && (
            <section className="stats-block">
              <h3 className="stats-block-title">{t("stats.dustyHeading")}</h3>
              <ul className="dusty-list">
                {model.dusty.map((entry) => (
                  <li key={entry.title} className="dusty-item">
                    <span className="dusty-title">{entry.title}</span>
                    <span className="dusty-date">{t("stats.dustyLastSeen", {
                        date: formatDay(entry.last_seen_at, lang, { day: "numeric", month: "short", year: "numeric" }),
                      })}</span>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </aside>
      </div>
    </div>
  );
}
