import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { useT } from "../../i18n";
import { useBackLayer } from "../../lib/backStack";
import { prefersReducedMotion } from "../../lib/motion";
import { resolveCoverUrl } from "../../lib/posterFallback";
import { recapPages, recapType } from "../../lib/recap";
import { useFocusTrap } from "../../lib/useFocusTrap";
import type { YearRecap } from "../../types";
import { RecapEnd } from "./recap/RecapEnd";
import { RecapPageView } from "./recap/pages";
import { Icon } from "../../components/Icon";
import "../../styles/recap.css";

/** The year in review, full screen, one page at a time. The pages turn by themselves until someone
 *  stops them; keys, clicks on the sides or the dots turn them too. */
export function YearRecapStory({ recap, onClose }: { recap: YearRecap; onClose: () => void }) {
  const t = useT();
  const pages = useMemo(() => recapPages(recap), [recap]);
  const [at, setAt] = useState(0);
  const [playing, setPlaying] = useState(() => !prefersReducedMotion());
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

  const picture = page === "favourite" ? resolveCoverUrl(recap.favourite?.banner_url ?? recap.top[0]?.cover_url ?? null) : null;
  const wall = page === "intro" || page === "end";
  return createPortal(
    <div
      ref={dialog}
      className="recap"
      role="dialog"
      // A click on the page leaves the focus here, where the keys are heard.
      tabIndex={-1}
      aria-modal="true"
      aria-label={t("recap.title", { year: recap.year })}
      data-page={page}
      data-type={recapType(recap)}
      onKeyDown={(e) => {
        if (e.key === "ArrowRight") go(at + 1);
        else if (e.key === "ArrowLeft") go(at - 1);
        else if (e.key === " " && !(e.target instanceof HTMLButtonElement)) setPlaying((p) => !p);
      }}
    >
      <div key={`scene-${page}`} className="recap-scene" aria-hidden="true">
        {picture && <img className="recap-banner-art" src={picture} alt="" />}
        {wall && <Wall covers={recap.covers} />}
        {page === "type" && <div className="recap-rays" />}
      </div>
      <div className="recap-top">
        <div className={playing ? "recap-dots" : "recap-dots paused"}>
          {pages.map((p, i) => (
            <button
              key={p}
              type="button"
              className={i < at ? "recap-dot done" : "recap-dot"}
              aria-label={t("recap.page", { page: i + 1, total: pages.length })}
              aria-current={i === at ? "step" : undefined}
              onClick={() => go(i)}
            >
              {/* The line that fills is the clock: when it is full the page turns. */}
              {i === at && <i onAnimationEnd={() => go(at + 1)} />}
            </button>
          ))}
        </div>
        <button
          type="button"
          className="recap-close"
          aria-label={t(playing ? "recap.pause" : "recap.play")}
          title={t(playing ? "recap.pause" : "recap.play")}
          onClick={() => setPlaying((p) => !p)}
        >
          <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true" fill="currentColor">
            {playing ? <path d="M7 5h4v14H7zM13 5h4v14h-4z" /> : <path d="M8 5l11 7-11 7z" />}
          </svg>
        </button>
        <button type="button" className="recap-close" aria-label={t("common.close")} onClick={onClose}>
          <Icon name="close" />
        </button>
      </div>
      <div className="recap-live" aria-live="polite">
        <div key={page} className={`recap-page recap-page-${page}`}>
          {page === "end" ? <RecapEnd recap={recap} /> : <RecapPageView page={page} recap={recap} />}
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
        <Icon name="left" />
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
        <Icon name="right" />
      </button>
    </div>,
    document.body,
  );
}

/** Everything of the year, as a wall of posters: repeated until it is full. */
function Wall({ covers }: { covers: string[] }) {
  const own = covers.map(resolveCoverUrl).filter((c) => c !== null);
  if (own.length < 4) return null;
  return (
    <div className="recap-wall">
      {Array.from({ length: 40 }, (_, i) => (
        <img key={i} src={own[i % own.length]} alt="" style={{ "--i": i % 10 } as CSSProperties} />
      ))}
    </div>
  );
}
