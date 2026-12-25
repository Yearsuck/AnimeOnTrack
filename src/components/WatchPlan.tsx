import { useEffect, useState } from "react";
import { useLang, useT } from "../i18n";
import { listEpisodes } from "../api";
import { LOCALE_BY_LANG } from "../lib/formatNumber";
import { dateFormat } from "../lib/intl";
import { resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import { PLAN_LENGTHS, planNow, planTimes, planWatch, type PlanItem } from "../lib/watchPlan";
import { useWatchPositions } from "../lib/watchPositions";
import type { Episode, PendingGroup, Series } from "../types";
import { CheckMark } from "./CheckMark";
import { Icon } from "./Icon";
import "../styles/watch-plan.css";

type OnWatch = (series: Series, episode: Episode, origin: Element) => void;

// Kept while the app runs: going to another tab in the middle of the evening must not lose it.
let kept: { length: number; plan: PlanItem[] } | null = null;

export const hasWatchPlan = () => kept !== null;
export const dropWatchPlan = () => {
  kept = null;
};

/** "How long do you have?": a list of pending episodes that fits, with the time each one starts. */
export function WatchPlan({ groups, onWatch }: { groups: PendingGroup[]; onWatch: OnWatch }) {
  const t = useT();
  const { lang } = useLang();
  const positions = useWatchPositions();
  const [state, setState] = useState(() => kept ?? { length: 60, plan: planWatch(groups, positions, 60) });
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    kept = state;
  }, [state]);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(timer);
  }, []);

  // Out of Pending without having been watched (its show was paused, dropped...): out of the plan.
  useEffect(() => {
    let cancelled = false;
    for (const { episode, pending } of planNow(state.plan, groups, new Map())) {
      if (pending) continue;
      listEpisodes(episode.series_id)
        .then((all) => {
          if (cancelled || all.some((e) => e.number === episode.number && e.seen)) return;
          setState((s) => ({ ...s, plan: s.plan.filter((i) => i.episode.id !== episode.id) }));
        })
        .catch((e) => console.error("listEpisodes failed", e));
    }
    return () => {
      cancelled = true;
    };
    // Only when Pending changes: the plan itself is made of what is in it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [groups]);

  function make(length: number) {
    setNow(Date.now());
    setState({ length, plan: planWatch(groups, positions, length) });
  }

  const { length } = state;
  const plan = planNow(state.plan, groups, positions);
  const { starts, end } = planTimes(plan, now);
  const left = starts.filter((s) => s !== null).length;
  const hour = (ms: number) => dateFormat(LOCALE_BY_LANG[lang], { hour: "2-digit", minute: "2-digit" }).format(ms);

  return (
    <section className="plan" aria-labelledby="plan-title">
      <div className="plan-head">
        <h3 id="plan-title" className="section-title">
          {t("plan.question")}
        </h3>
        <div className="seg" role="group" aria-labelledby="plan-title">
          {PLAN_LENGTHS.map((m) => (
            <button
              key={m}
              type="button"
              className={`seg-btn${m === length ? " active" : ""}`}
              aria-pressed={m === length}
              onClick={() => make(m)}
            >
              {m < 60 ? t("plan.minutes", { count: m }) : t("plan.hours", { count: m / 60 })}
            </button>
          ))}
        </div>
        <div className="spacer" />
        {plan.length > 0 && (
          <button type="button" className="btn btn-sm" onClick={() => make(length)}>
            {t("plan.again")}
          </button>
        )}
      </div>
      {plan.length > 0 && (
        <ol className="plan-list">
          {plan.map((item, i) => (
            <li key={item.episode.id}>
              <PlanRow
                {...item}
                start={starts[i] === null ? null : hour(starts[i])}
                next={starts[i] !== null && starts.findIndex((s) => s !== null) === i}
                onWatch={onWatch}
              />
            </li>
          ))}
        </ol>
      )}
      <p className="muted plan-foot">
        {/* Not the time: it moves on by itself and would be read aloud every minute. */}
        <span role="status">
          {plan.length === 0 ? t("plan.nothing") : left === 0 ? t("plan.finished") : t("plan.count", { count: left })}
        </span>
        {left > 0 && ` ${t("plan.ends", { time: hour(end) })}`}
      </p>
    </section>
  );
}

function PlanRow({
  series,
  episode,
  minutes,
  start,
  next,
  onWatch,
}: PlanItem & { start: string | null; next: boolean; onWatch: OnWatch }) {
  const t = useT();
  const cover = resolveCoverUrl(series.cover_url);
  const [coverFailed, markCoverFailed] = useCoverFailure(series.cover_url);
  const done = start === null;
  return (
    <button
      type="button"
      className={`plan-row${done ? " done" : ""}${next ? " next" : ""}`}
      aria-disabled={done}
      onClick={(e) => {
        if (!done) onWatch(series, episode, e.currentTarget);
      }}
    >
      <span className="plan-time">{done ? <CheckMark /> : start}</span>
      <span className="plan-cover">
        {cover && !coverFailed && <img src={cover} alt="" width={36} height={51} onError={markCoverFailed} />}
      </span>
      <span className="plan-main">
        <span className="plan-title" title={series.title}>{series.title}</span>
        <span className="plan-text">
          {done && <span className="sr-only">{t("plan.seen")} · </span>}
          {t("common.episodeNumber", { number: episode.number })} · {t("plan.minutes", { count: minutes })}
        </span>
      </span>
      {next && <span className="plan-go"><Icon name="play" /> {t("common.watch")}</span>}
    </button>
  );
}
