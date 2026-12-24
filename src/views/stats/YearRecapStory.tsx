import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { saveRecapImage } from "../../api";
import { useLang, useT } from "../../i18n";
import { useBackLayer } from "../../lib/backStack";
import { useFormatNumber } from "../../lib/formatNumber";
import { dateFormat, formatDay } from "../../lib/intl";
import { prefersReducedMotion } from "../../lib/motion";
import { resolveCoverUrl, useCoverFailure } from "../../lib/posterFallback";
import { bestMonth, recapPages, type RecapPage } from "../../lib/recap";
import { useFocusTrap } from "../../lib/useFocusTrap";
import type { RecapShow, YearRecap } from "../../types";
import { drawRecap, pngOf } from "./recapImage";
import "../../styles/recap.css";

const COUNT_MS = 1100;

/** The order things come in: `--i` times a short step. */
const step = (i: number) => ({ "--i": i }) as CSSProperties;

/** Counts up from zero once, when its page opens. */
function Count({ value }: { value: number }) {
  const format = useFormatNumber();
  const [shown, setShown] = useState(() => (prefersReducedMotion() ? value : 0));
  useEffect(() => {
    if (prefersReducedMotion()) return;
    let frame = 0;
    const start = performance.now();
    const tick = (now: number) => {
      const left = 1 - Math.min(1, (now - start) / COUNT_MS);
      setShown(Math.round(value * (1 - left ** 4)));
      if (left > 0) frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [value]);
  return (
    <>
      <span aria-hidden="true">{format(shown)}</span>
      <span className="sr-only">{format(value)}</span>
    </>
  );
}

function Cover({ show, className }: { show: RecapShow; className: string }) {
  const src = resolveCoverUrl(show.cover_url);
  const [failed, markFailed] = useCoverFailure(show.cover_url);
  return <span className={className}>{src && !failed && <img src={src} alt="" onError={markFailed} />}</span>;
}

/** The year in review, full screen, one page at a time: keys, clicks on the sides or the dots. */
export function YearRecapStory({ recap, onClose }: { recap: YearRecap; onClose: () => void }) {
  const t = useT();
  const pages = useMemo(() => recapPages(recap), [recap]);
  const [at, setAt] = useState(0);
  const dialog = useRef<HTMLDivElement>(null);
  const next = useRef<HTMLButtonElement>(null);
  const page = pages[at];
  const go = (to: number) => setAt(Math.max(0, Math.min(pages.length - 1, to)));

  useBackLayer(true, onClose);
  // The screens behind listen for keys on `window`. Before the focus trap, whose Escape closes this
  // and would take the listener away first.
  useEffect(() => {
    const keep = (e: globalThis.KeyboardEvent) => e.stopPropagation();
    document.addEventListener("keydown", keep);
    return () => document.removeEventListener("keydown", keep);
  }, []);
  useFocusTrap(true, dialog, { onEscape: onClose, initialFocus: () => next.current });

  const backdrop = resolveCoverUrl((recap.top[at % Math.max(1, recap.top.length)] ?? recap.top_manga[0])?.cover_url);
  return createPortal(
    <div
      ref={dialog}
      className="recap"
      role="dialog"
      // A click on the page leaves the focus here, where the keys are heard.
      tabIndex={-1}
      aria-modal="true"
      aria-label={t("recap.title", { year: recap.year })}
      onKeyDown={(e) => {
        if (e.key === "ArrowRight") go(at + 1);
        else if (e.key === "ArrowLeft") go(at - 1);
      }}
    >
      {backdrop && <img key={backdrop} className="recap-backdrop" src={backdrop} alt="" />}
      <div className="recap-top">
        <div className="recap-dots">
          {pages.map((p, i) => (
            <button
              key={p}
              type="button"
              className={i <= at ? "recap-dot done" : "recap-dot"}
              aria-label={t("recap.page", { page: i + 1, total: pages.length })}
              aria-current={i === at ? "step" : undefined}
              onClick={() => go(i)}
            />
          ))}
        </div>
        <button type="button" className="recap-close" aria-label={t("common.close")} onClick={onClose}>
          ✕
        </button>
      </div>
      <div className="recap-live" aria-live="polite">
        <div key={page} className="recap-page">
          <Page page={page} recap={recap} />
        </div>
      </div>
      {/* Not `disabled`: the focused one would stop hearing the keys. */}
      <button
        type="button"
        className="recap-side prev"
        aria-label={t("recap.previous")}
        aria-disabled={at === 0}
        tabIndex={at === 0 ? -1 : undefined}
        onClick={() => go(at - 1)}
      >
        <span>‹</span>
      </button>
      <button
        ref={next}
        type="button"
        className="recap-side next"
        aria-label={t("recap.next")}
        aria-disabled={at === pages.length - 1}
        tabIndex={at === pages.length - 1 ? -1 : undefined}
        onClick={() => go(at + 1)}
      >
        <span>›</span>
      </button>
    </div>,
    document.body,
  );
}

function Page({ page, recap }: { page: RecapPage; recap: YearRecap }) {
  switch (page) {
    case "intro":
      return <Intro recap={recap} />;
    case "time":
      return <Time recap={recap} />;
    case "shows":
      return <Shows recap={recap} />;
    case "months":
      return <Months recap={recap} />;
    case "genres":
      return <Genres recap={recap} />;
    case "manga":
      return <Manga recap={recap} />;
    case "end":
      return <End recap={recap} />;
  }
}

function Intro({ recap }: { recap: YearRecap }) {
  const t = useT();
  const covers = [...recap.top, ...recap.top_manga].map((s) => resolveCoverUrl(s.cover_url)).filter((c) => c !== null);
  return (
    <>
      <p className="recap-lead" style={step(0)}>
        {t("recap.introLead")}
      </p>
      {/* Every digit is a window onto a cover. */}
      <h2 className="recap-year" aria-label={String(recap.year)}>
        {[...String(recap.year)].map((digit, i) => (
          <span
            key={i}
            aria-hidden="true"
            style={{
              ...step(i + 1),
              backgroundImage: covers.length > 0 ? `url("${covers[i % covers.length]}")` : undefined,
            }}
          >
            {digit}
          </span>
        ))}
      </h2>
      <p className="recap-text" style={step(6)}>
        {t("recap.introText")}
      </p>
    </>
  );
}

function Time({ recap }: { recap: YearRecap }) {
  const t = useT();
  const format = useFormatNumber();
  const hours = Math.round(recap.minutes / 60);
  return (
    <>
      <p className="recap-lead" style={step(0)}>
        {t("recap.timeLead", { year: recap.year })}
      </p>
      <p className="recap-huge" style={step(1)}>
        <Count value={recap.episodes} />
      </p>
      <p className="recap-text" style={step(2)}>
        {t("recap.timeText", { count: recap.episodes, shows: recap.shows })}
      </p>
      <dl className="recap-figures" style={step(4)}>
        <Figure value={format(recap.active_days)} label={t("recap.activeDays", { count: recap.active_days })} />
        <Figure value={format(recap.longest_streak)} label={t("recap.streak", { count: recap.longest_streak })} />
        <Figure value={format(hours)} label={t("recap.hours", { count: hours })} />
      </dl>
      {recap.noted > 0 && (
        <p className="recap-note" style={step(7)}>
          {t("recap.noted", { count: recap.noted })}
        </p>
      )}
    </>
  );
}

function Figure({ value, label }: { value: string; label: string }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </div>
  );
}

function Ranking({ shows, lead, count }: { shows: RecapShow[]; lead: string; count: (n: number) => string }) {
  const [first, ...rest] = shows;
  return (
    <>
      <p className="recap-lead" style={step(0)}>
        {lead}
      </p>
      <div className="recap-ranking">
        <div className="recap-first" style={step(1)}>
          <Cover show={first} className="recap-cover big" />
          <strong>{first.title}</strong>
          <span>{count(first.count)}</span>
        </div>
        {rest.length > 0 && (
          <ol start={2}>
            {rest.map((show, i) => (
              <li key={i} style={step(i + 3)}>
                <b>{i + 2}</b>
                <Cover show={show} className="recap-cover" />
                <span className="recap-show">
                  <strong>{show.title}</strong>
                  <span>{count(show.count)}</span>
                </span>
              </li>
            ))}
          </ol>
        )}
      </div>
    </>
  );
}

function Shows({ recap }: { recap: YearRecap }) {
  const t = useT();
  return <Ranking shows={recap.top} lead={t("recap.showsLead")} count={(n) => t("recap.episodes", { count: n })} />;
}

function Manga({ recap }: { recap: YearRecap }) {
  const t = useT();
  return (
    <Ranking
      shows={recap.top_manga}
      lead={t("recap.mangaLead", { count: recap.chapters })}
      count={(n) => t("recap.chapters", { count: n })}
    />
  );
}

/** Bars whose height or width is a share of the biggest. */
const share = (n: number, max: number) => ({ "--share": max > 0 ? n / max : 0 }) as CSSProperties;

function Months({ recap }: { recap: YearRecap }) {
  const t = useT();
  const { lang } = useLang();
  const best = bestMonth(recap.months);
  const max = recap.months[best];
  const month = (i: number, style: "long" | "narrow") =>
    dateFormat(lang, { month: style }).format(new Date(recap.year, i, 1));
  const day = recap.busiest_day;
  return (
    <>
      <p className="recap-lead" style={step(0)}>
        {t("recap.monthsLead")}
      </p>
      <p className="recap-big" style={step(1)}>
        {month(best, "long")}
      </p>
      <ol className="recap-months">
        {recap.months.map((n, i) => (
          <li
            key={i}
            className={i === best ? "best" : undefined}
            style={{ ...step(i / 2 + 2), ...share(n, max) }}
            aria-label={`${month(i, "long")}: ${t("recap.episodes", { count: n })}`}
          >
            <i>
              <b />
            </i>
            <span aria-hidden="true">{month(i, "narrow")}</span>
          </li>
        ))}
      </ol>
      {day && (
        <p className="recap-text" style={step(9)}>
          {t("recap.busiestDay", {
            day: formatDay(day.day, lang, { day: "numeric", month: "long" }),
            count: day.episodes,
            shows: day.shows,
          })}
        </p>
      )}
    </>
  );
}

function Genres({ recap }: { recap: YearRecap }) {
  const t = useT();
  const max = recap.genres[0].episodes;
  return (
    <>
      <p className="recap-lead" style={step(0)}>
        {t("recap.genresLead")}
      </p>
      <p className="recap-big" style={step(1)}>
        {recap.genres[0].genre}
      </p>
      <ol className="recap-genres">
        {recap.genres.map((g, i) => (
          <li key={g.genre} style={{ ...step(i + 2), ...share(g.episodes, max) }}>
            <span>{g.genre}</span>
            <i>
              <b />
            </i>
            <span>{t("recap.episodes", { count: g.episodes })}</span>
          </li>
        ))}
      </ol>
    </>
  );
}

function End({ recap }: { recap: YearRecap }) {
  const t = useT();
  const format = useFormatNumber();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [drawn, setDrawn] = useState(false);
  const [saved, setSaved] = useState<{ ok: boolean; text: string } | null>(null);
  const [saving, setSaving] = useState(false);

  const anime = recap.top.length > 0;
  const figures: [string, string][] = [];
  if (recap.episodes > 0) {
    figures.push([format(recap.episodes), t("recap.imageEpisodes", { count: recap.episodes })]);
    figures.push([`${format(Math.round(recap.minutes / 60))} h`, t("recap.imageHours")]);
    figures.push([format(recap.shows), t("recap.imageShows", { count: recap.shows })]);
  }
  if (recap.chapters > 0) figures.push([format(recap.chapters), t("recap.imageChapters", { count: recap.chapters })]);
  else figures.push([format(recap.longest_streak), t("recap.imageStreak", { count: recap.longest_streak })]);

  useEffect(() => {
    if (!canvas.current) return;
    drawRecap(canvas.current, recap, {
      heading: t("recap.imageHeading"),
      figures,
      topHeading: t(anime ? "recap.showsLead" : "recap.imageManga"),
      counts: (anime ? recap.top : recap.top_manga).map((s) =>
        t(anime ? "recap.episodes" : "recap.chapters", { count: s.count }),
      ),
    }).then(
      () => setDrawn(true),
      (e) => {
        console.error("drawing the recap failed", e);
        setSaved({ ok: false, text: t("recap.drawFailed") });
      },
    );
    // The words and figures only change with the recap or the language.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [recap, t]);

  async function save() {
    if (!canvas.current || !drawn || saving) return;
    setSaving(true);
    try {
      const path = await saveRecapImage(recap.year, pngOf(canvas.current));
      setSaved({ ok: true, text: t("recap.saved", { path }) });
    } catch (e) {
      console.error("saving the recap failed", e);
      setSaved({ ok: false, text: t("recap.saveFailed") });
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="recap-share">
      <canvas ref={canvas} className="recap-image" role="img" aria-label={t("recap.title", { year: recap.year })} style={step(0)} />
      <div className="recap-share-side">
        <p className="recap-big" style={step(1)}>
          {t("recap.endLead", { year: recap.year })}
        </p>
        <p className="recap-text" style={step(2)}>
          {t("recap.endText")}
        </p>
        <Reveal i={3}>
          <button type="button" className="btn btn-primary" aria-disabled={!drawn || saving} onClick={() => void save()}>
            {t("recap.save")}
          </button>
        </Reveal>
        <p className="recap-note" role="status">
          {saved?.text}
        </p>
      </div>
    </div>
  );
}

function Reveal({ i, children }: { i: number; children: ReactNode }) {
  return (
    <div className="recap-reveal" style={step(i)}>
      {children}
    </div>
  );
}
