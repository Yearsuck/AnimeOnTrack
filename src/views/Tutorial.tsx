import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { setWatchStatus } from "../api";
import { useT, type MessageKey } from "../i18n";
import { isMobile } from "../lib/platform";
import {
  OPEN_MENU,
  TUTORIAL_STEPS,
  clampStep,
  missingPlace,
  placeCard,
  type Box,
  type TourState,
  type TourView,
} from "../lib/tutorial";
import { onUserAction } from "../lib/userActions";
import { watchStatusKey } from "../lib/watchStatus";
import "../styles/tutorial.css";

const PAD = 6;
/** Lists load, menus open and rows fold away: the ring follows by looking again this often. */
const TRACK_MS = 120;

interface TutorialProps {
  view: string;
  openSeriesId: number | null;
  onClose: () => void;
  onShowTab: (tab: TourView) => void;
  /** Opens the detail page of a series of the user. */
  onOpenSeries: (seriesId: number) => void;
}

function boxOf(selectors: string[]): { el: HTMLElement; box: Box } | null {
  for (const selector of selectors) {
    for (const el of document.querySelectorAll<HTMLElement>(selector)) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        return { el, box: { x: r.left - PAD, y: r.top - PAD, w: r.width + PAD * 2, h: r.height + PAD * 2 } };
      }
    }
  }
  return null;
}

const sameBox = (a: Box | null, b: Box | null) =>
  a === b || (a !== null && b !== null && a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h);

/**
 * First-run tour done on the real app: each step rings something and waits until the user really
 * does it. The app stays usable; only the card and the ring are drawn over it.
 */
export function Tutorial({ view, openSeriesId, onClose, onShowTab, onOpenSeries }: TutorialProps) {
  const t = useT();
  const [index, setIndex] = useState(0);
  const [practiceId, setPracticeId] = useState<number | null>(null);
  const [practiceTitle, setPracticeTitle] = useState<string | null>(null);
  /** Episodes found per followed series; null when its page could not be read. */
  const [arrived, setArrived] = useState<Record<number, number | null>>({});
  const [box, setBox] = useState<Box | null>(null);
  /** The open menu: the card keeps clear of all of it, not only of the ringed entry. */
  const [menu, setMenu] = useState<Box | null>(null);
  const menuOpen = menu !== null;
  const [corner, setCorner] = useState({ x: 0, y: 0 });
  const cardRef = useRef<HTMLDivElement>(null);
  const primaryRef = useRef<HTMLButtonElement>(null);

  const step = TUTORIAL_STEPS[index];
  const total = TUTORIAL_STEPS.length;
  const last = index === total - 1;
  const state: TourState = { view, openSeriesId, practiceId };
  const stateRef = useRef(state);
  stateRef.current = state;
  const missing = missingPlace(step, state);

  const next = useCallback(() => setIndex((i) => clampStep(i + 1)), []);
  const back = useCallback(() => setIndex((i) => clampStep(i - 1)), []);

  useEffect(() => {
    if (step.goes && step.view) onShowTab(step.view);
  }, [step, onShowTab]);

  useEffect(
    () =>
      onUserAction((action) => {
        if (action.kind === "follow" && action.followed) {
          setPracticeId(action.seriesId);
          setPracticeTitle(titleOnCard(action.seriesId));
        }
        if (step.doneOn?.(action, stateRef.current)) next();
      }),
    [step, next]
  );

  const reached = step.doneWhen?.(state) ?? false;
  useEffect(() => {
    if (reached) next();
  }, [reached, next]);

  useEffect(() => {
    const unlisten = listen<{ series_id: number; episodes: number | null }>("series-episodes", (e) =>
      setArrived((all) => ({ ...all, [e.payload.series_id]: e.payload.episodes }))
    );
    return () => void unlisten.then((off) => off()).catch(() => {});
  }, []);

  // The ring follows its element; the element is brought into view once per step.
  useEffect(() => {
    let shown = false;
    const track = () => {
      const s = stateRef.current;
      const found = missingPlace(step, s) || !step.targets ? null : boxOf(step.targets(s));
      if (found && !shown) {
        shown = true;
        const { box: b } = found;
        if (b.y < 0 || b.y + b.h > window.innerHeight) {
          found.el.scrollIntoView({ block: b.h > window.innerHeight * 0.6 ? "start" : "center" });
        }
      }
      setBox((prev) => (sameBox(prev, found?.box ?? null) ? prev : found?.box ?? null));
      const list = boxOf([OPEN_MENU])?.box ?? null;
      setMenu((prev) => (sameBox(prev, list) ? prev : list));
    };
    track();
    const timer = setInterval(track, TRACK_MS);
    window.addEventListener("scroll", track, true);
    window.addEventListener("resize", track);
    return () => {
      clearInterval(timer);
      window.removeEventListener("scroll", track, true);
      window.removeEventListener("resize", track);
    };
  }, [step]);

  const waiting = step.id === "episodes" && practiceId !== null && !(practiceId in arrived);
  const none = step.id === "episodes" && practiceId !== null && practiceId in arrived && !arrived[practiceId];

  // On a phone the card stays at the edge the ring is not at (CSS); elsewhere it goes beside it.
  useLayoutEffect(() => {
    const card = cardRef.current;
    if (!card || isMobile) return;
    const at = placeCard(menu ?? box, { w: card.offsetWidth, h: card.offsetHeight }, { w: window.innerWidth, h: window.innerHeight });
    setCorner((prev) => (prev.x === at.x && prev.y === at.y ? prev : at));
  }, [box, menu, index, missing, waiting, none]);

  // Steps the user only reads take the focus; on the others it must stay in the app.
  const reads = !step.doneOn && !step.doneWhen;
  useEffect(() => {
    if (reads) primaryRef.current?.focus({ preventScroll: true });
    else if (cardRef.current?.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
  }, [index, reads]);

  const title = practiceTitle ?? t("tutorial.yourSeries");
  const titleKey = step.id === "pendingTab" && practiceId === null ? "tutorial.pendingTab.titleSkipped" : step.titleKey;
  let bodyKey: MessageKey = step.bodyKey;
  if (missing === "view") bodyKey = "tutorial.lostView";
  else if (missing === "detail") bodyKey = "tutorial.lostDetail";
  else if (waiting) bodyKey = "tutorial.episodes.waiting";
  else if (none) bodyKey = "tutorial.episodes.none";
  else if (step.id === "pendingTab" && practiceId === null) bodyKey = "tutorial.pendingTab.bodySkipped";
  else if (step.id === "sites" && menuOpen) bodyKey = "tutorial.sites.open";
  else if (step.id === "catalog" && isMobile) bodyKey = "tutorial.catalog.bodyMobile";
  const body = t(bodyKey, { title, dropped: t(watchStatusKey("dropped")), paused: t(watchStatusKey("paused")) });

  async function keep() {
    if (openSeriesId !== null) await setWatchStatus(openSeriesId, "watching").catch(console.error);
    next();
  }

  /** Skipping a step that only moves to another place still goes there, or the next one has nothing to show. */
  function skip() {
    if (step.id === "pendingTab") onShowTab("pending");
    else if (step.id === "openDetail" && practiceId !== null) onOpenSeries(practiceId);
    next();
  }

  let primary: { label: MessageKey; onClick: () => void; quiet?: boolean };
  if (missing === "view" && step.view) {
    const target = step.view;
    primary = { label: "tutorial.takeMe", onClick: () => onShowTab(target) };
  } else if (missing === "detail" && practiceId !== null) {
    primary = { label: "tutorial.openIt", onClick: () => onOpenSeries(practiceId) };
  } else if (index === 0) primary = { label: "tutorial.begin", onClick: next };
  else if (last) primary = { label: "tutorial.start", onClick: onClose };
  else if (none) primary = { label: "tutorial.followAnother", onClick: () => setIndex(TUTORIAL_STEPS.findIndex((s) => s.id === "follow")) };
  else if (step.id === "unfollow") primary = { label: "tutorial.keep", onClick: () => void keep() };
  else if (reads) primary = { label: "tutorial.next", onClick: next };
  else primary = { label: "tutorial.skipStep", onClick: skip, quiet: true };

  return (
    <div className="tour" data-placed={box ? "" : undefined}>
      {box ? (
        <div
          className="tutorial-ring"
          aria-hidden="true"
          style={{ transform: `translate(${box.x}px, ${box.y}px)`, width: box.w, height: box.h }}
        />
      ) : (
        <div className="tour-dim" aria-hidden="true" data-solid={index === 0 || last ? "" : undefined} />
      )}
      <div
        ref={cardRef}
        className="tutorial-card"
        role="dialog"
        aria-labelledby="tutorial-title"
        aria-describedby="tutorial-body"
        data-step={step.id}
        data-low={box && box.y + box.h / 2 < window.innerHeight / 2 ? "" : undefined}
        style={isMobile ? undefined : { transform: `translate(${corner.x}px, ${corner.y}px)` }}
      >
        <div className="tour-head">
          <span
            className="tour-progress"
            role="progressbar"
            aria-label={t("tutorial.progressAria", { current: index + 1, total })}
            aria-valuemin={1}
            aria-valuemax={total}
            aria-valuenow={index + 1}
          >
            <span style={{ transform: `scaleX(${(index + 1) / total})` }} />
          </span>
          <button type="button" className="tour-exit" onClick={onClose} aria-label={t("tutorial.exit")} title={t("tutorial.exit")}>
            ✕
          </button>
        </div>
        <div className="tutorial-step" key={step.id} aria-live="polite">
          <h2 id="tutorial-title" className="tutorial-title">
            {t(titleKey, { title })}
          </h2>
          <p id="tutorial-body" className="tutorial-body">
            {body}
          </p>
        </div>
        <div className="tutorial-actions">
          {index > 1 && !last && (
            <button type="button" className="btn btn-ghost btn-sm" onClick={back}>
              {t("tutorial.back")}
            </button>
          )}
          {index === 0 && (
            <button type="button" className="btn btn-ghost" onClick={onClose}>
              {t("tutorial.skip")}
            </button>
          )}
          <span className="spacer" />
          {!waiting && (
            <button
              ref={primaryRef}
              type="button"
              className={`btn ${primary.quiet ? "btn-ghost btn-sm" : "btn-primary"}`}
              onClick={primary.onClick}
            >
              {t(primary.label)}
            </button>
          )}
          {(none || missing !== null) && (
            <button type="button" className="btn btn-ghost btn-sm" onClick={next}>
              {t("tutorial.skipStep")}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

function titleOnCard(seriesId: number): string | null {
  return document.querySelector(`[data-card="${seriesId}"] .card-title`)?.textContent ?? null;
}
