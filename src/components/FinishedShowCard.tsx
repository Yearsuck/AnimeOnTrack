import { useEffect, useRef, useState } from "react";
import { setSeriesScore } from "../api";
import { useT } from "../i18n";
import { initials, resolveCoverUrl, useCoverFailure } from "../lib/posterFallback";
import { usePresence } from "../lib/usePresence";
import { formatScore } from "../lib/userScore";
import { announce } from "../lib/userActions";
import type { FinishedShow } from "../types";
import { Icon } from "./Icon";
import "../styles/finished-show.css";

const EXIT_MS = 200;
const STAYS_MS = 14_000;
/** Once scored there is nothing left to answer, only the score to see. */
const SCORED_MS = 4000;
/** The arrows walk through the scores: only the one they stop at is saved. */
const SAVE_AFTER_MS = 400;
const SCORES = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

/** The end of a show: what it was, the score while it is fresh, and the season after it. */
export default function FinishedShowCard({
  show,
  onClose,
  onOpenSequel,
  onChanged,
}: {
  show: FinishedShow;
  onClose: () => void;
  onOpenSequel: (origin: Element) => void;
  onChanged: () => void;
}) {
  const t = useT();
  const [open, setOpen] = useState(true);
  const presence = usePresence(open, EXIT_MS);
  const [score, setScore] = useState(show.user_score);
  const [scored, setScored] = useState(false);
  const [failed, setFailed] = useState(false);
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const held = hovered || focused;
  const saved = useRef(show.user_score);
  const waiting = useRef<{ value: number; timer: number } | null>(null);
  const saving = useRef(0);
  const cover = resolveCoverUrl(show.cover_url);
  const [coverFailed, markCoverFailed] = useCoverFailure(show.cover_url);

  useEffect(() => {
    if (!open || held) return;
    const timer = setTimeout(() => setOpen(false), scored ? SCORED_MS : STAYS_MS);
    return () => clearTimeout(timer);
  }, [open, held, scored, score]);

  const gone = presence === "hidden";
  const close = useRef(onClose);
  close.current = onClose;
  useEffect(() => {
    if (gone) close.current();
  }, [gone]);

  function rate(value: number) {
    setScore(value);
    setFailed(false);
    if (waiting.current) window.clearTimeout(waiting.current.timer);
    waiting.current = { value, timer: window.setTimeout(() => void save(), SAVE_AFTER_MS) };
  }

  async function save() {
    if (!waiting.current) return;
    const { value, timer } = waiting.current;
    window.clearTimeout(timer);
    waiting.current = null;
    const turn = ++saving.current;
    try {
      await announce(setSeriesScore(show.series_id, value), { media: "anime", kind: "score", id: show.series_id });
      saved.current = value;
      if (turn !== saving.current) return;
      setScored(true);
      onChanged();
    } catch (e) {
      console.error("saving the score failed", e);
      if (turn !== saving.current || waiting.current) return;
      setScore(saved.current);
      setFailed(true);
    }
  }

  // Closed before the wait was over: what was picked still counts.
  const flush = useRef(save);
  flush.current = save;
  useEffect(() => () => void flush.current(), []);

  function openSequel(origin: Element) {
    onOpenSequel(origin);
    setOpen(false);
  }

  const facts = [t("finished.episodes", { count: show.episodes })];
  if (show.days) facts.push(t("finished.days", { count: show.days }));
  return (
    <>
      {presence !== "hidden" && (
        <section
          className={`fshow${presence === "leaving" ? " leaving" : ""}`}
          aria-label={t("finished.title")}
          onMouseEnter={() => setHovered(true)}
          onMouseLeave={() => setHovered(false)}
          onFocus={(e) => setFocused(e.target.matches(":focus-visible"))}
          onBlur={() => setFocused(false)}
        >
          <div className="fshow-cover">
            <div className="fshow-art">
              {cover && !coverFailed ? (
                <img src={cover} alt="" width={92} height={134} onError={markCoverFailed} />
              ) : (
                <span aria-hidden="true">{initials(show.title)}</span>
              )}
            </div>
            <svg className="fshow-tick" viewBox="0 0 32 32" aria-hidden="true">
              <circle cx="16" cy="16" r="15" />
              <path d="M9.5 16.5 14 21l8.5-9.5" pathLength="1" />
            </svg>
          </div>
          <div className="fshow-main">
            <p className="fshow-kicker">
              {t("finished.title")}
            </p>
            <p className="fshow-name">
              {show.title}
            </p>
            <p className="fshow-facts">
              {facts.join(" · ")}
            </p>
            <fieldset className="fshow-score">
              <legend>
                {t("score.label")}
                {score != null && <strong>{formatScore(score)}</strong>}
              </legend>
              <div className="fshow-steps">
                {SCORES.map((n) => (
                  <label key={n} title={String(n)} className={score != null && n <= Math.floor(score) ? "on" : undefined}>
                    <input
                      type="radio"
                      name="fshow-score"
                      aria-label={String(n)}
                      checked={score === n}
                      onChange={() => rate(n)}
                    />
                    <span />
                  </label>
                ))}
              </div>
              {failed && (
                <p className="fshow-error" role="alert">
                  {t("score.error")}
                </p>
              )}
            </fieldset>
            {show.sequel && (
              <button
                type="button"
                className="btn btn-sm btn-ghost fshow-next"
               
                onClick={(e) => openSequel(e.currentTarget)}
              >
                <span>{t("finished.sequel", { title: show.sequel.title })}</span>
              </button>
            )}
          </div>
          <button type="button" className="fshow-close" aria-label={t("common.close")} onClick={() => setOpen(false)}>
            <Icon name="close" />
          </button>
        </section>
      )}
    </>
  );
}
