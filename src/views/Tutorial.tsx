import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { mangaPending, mangaSetStatus, mangaSources, setWatchStatus } from "../api";
import { Chip } from "../components/Chip";
import { useT, type MessageKey } from "../i18n";
import { isMobile } from "../lib/platform";
import { currentPlayback, savePlayback, type Playback } from "../lib/playbackChoice";
import {
  OPEN_MENU,
  missingPlace,
  placeCard,
  readTutorialSeen,
  stepBefore,
  stepsOf,
  type Box,
  type TourState,
  type TourView,
} from "../lib/tutorial";
import { onUserAction, type Media } from "../lib/userActions";
import { watchStatusKey } from "../lib/watchStatus";
import { Icon } from "../components/Icon";
import "../styles/tutorial.css";

const PAD = 6;
/** Lists load, menus open and rows fold away: the ring follows by looking again this often. */
const TRACK_MS = 120;
/** A page that is still loading pushes the element away: it is brought back during this long. */
const SETTLE_MS = 3000;

interface TutorialProps {
  tour: Media;
  /** Step to start at: a tour that follows another one skips its welcome. */
  from?: number;
  view: string;
  media: Media;
  /** The open detail page: a series id, or the AniList id of a manga. */
  openId: number | null;
  reading: boolean;
  onClose: () => void;
  /** `media`: the mode to leave the tab in. */
  onShowTab: (tab: TourView, media?: Media) => void;
  onOpen: (openId: number) => void;
  onCloseReader: () => void;
  /** Go on with the other tour. */
  onOther: () => void;
}

interface Practice {
  id: number;
  /** What its detail page opens by. */
  openId: number;
  title: string | null;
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
export function Tutorial(props: TutorialProps) {
  const { tour, view, media, openId, reading, onClose, onShowTab, onOpen, onCloseReader, onOther } = props;
  const t = useT();
  const steps = useMemo(() => stepsOf(tour, !isMobile), [tour]);
  const [index, setIndex] = useState(props.from ?? 0);
  const [practice, setPractice] = useState<Practice | null>(null);
  const practiceId = practice?.id ?? null;
  /** Episodes or chapters found per followed title; null when there are none. */
  const [arrived, setArrived] = useState<Record<number, number | null>>({});
  const [box, setBox] = useState<Box | null>(null);
  /** The open menu: the card keeps clear of all of it, not only of the ringed entry. */
  const [menu, setMenu] = useState<Box | null>(null);
  const menuOpen = menu !== null;
  const [corner, setCorner] = useState({ x: 0, y: 0 });
  const [playback, setPlayback] = useState<Playback>({ skip: true, next: true });
  const [saveFailed, setSaveFailed] = useState(false);
  const saving = useRef(false);
  const cardRef = useRef<HTMLDivElement>(null);
  const primaryRef = useRef<HTMLButtonElement>(null);

  const step = steps[index];
  const total = steps.length;
  const last = index === total - 1;
  const state: TourState = { view, media, openId, reading, practiceId };
  const stateRef = useRef(state);
  stateRef.current = state;
  const missing = missingPlace(step, state, tour);

  const next = useCallback(() => setIndex((i) => Math.min(i + 1, steps.length - 1)), [steps]);
  const back = useCallback(() => setIndex((i) => stepBefore(steps, i, stateRef.current)), [steps]);

  // Seen again: what was chosen, not the suggestion of the first time.
  useEffect(() => {
    if (readTutorialSeen(tour)) currentPlayback().then(setPlayback, (e) => console.error("reading how to play failed", e));
  }, [tour]);

  useEffect(() => {
    if (step.goes && step.view) onShowTab(step.view, step.anyMedia ? undefined : tour);
  }, [step, tour, onShowTab]);

  useEffect(
    () =>
      onUserAction((action) => {
        if (action.media !== tour) return;
        if (action.kind === "follow" && action.followed) {
          const { id, manga } = action;
          setPractice({ id, openId: manga?.anilist_id ?? id, title: manga?.title ?? titleOnCard(id) });
        }
        if (step.doneOn?.(action, stateRef.current)) next();
      }),
    [step, tour, next]
  );

  const reached = step.doneWhen?.(state) ?? false;
  useEffect(() => {
    if (reached) next();
    // `index`: two steps in a row can be done already.
  }, [reached, index, next]);

  useEffect(() => {
    const unlisten = listen<{ series_id: number; episodes: number | null }>("series-episodes", (e) =>
      setArrived((all) => ({ ...all, [e.payload.series_id]: e.payload.episodes }))
    );
    return () => void unlisten.then((off) => off()).catch(() => {});
  }, []);

  // A manga's chapters come in source by source: there are none only once nobody is being asked.
  useEffect(() => {
    if (tour !== "manga" || practiceId === null) return;
    let live = true;
    const look = () =>
      Promise.all([mangaSources(practiceId), mangaPending()]).then(([sources, pending]) => {
        if (!live) return;
        const found = pending.find((p) => p.manga.id === practiceId)?.unread ?? 0;
        if (found > 0 || !sources.some((s) => s.asking)) setArrived((all) => ({ ...all, [practiceId]: found || null }));
      }, console.error);
    void look();
    const unlisten = listen("manga-refreshed", look);
    return () => {
      live = false;
      void unlisten.then((off) => off()).catch(() => {});
    };
  }, [tour, practiceId]);

  // The ring follows its element, which is brought into view until the page settles or the user scrolls.
  useEffect(() => {
    let settled = Number.POSITIVE_INFINITY;
    const userScrolls = () => (settled = 0);
    const track = () => {
      const s = stateRef.current;
      const found = missingPlace(step, s, tour) || !step.targets ? null : boxOf(step.targets(s));
      if (found && settled === Number.POSITIVE_INFINITY) settled = performance.now() + SETTLE_MS;
      if (found && performance.now() < settled) {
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
    window.addEventListener("wheel", userScrolls, { passive: true });
    window.addEventListener("touchmove", userScrolls, { passive: true });
    return () => {
      clearInterval(timer);
      window.removeEventListener("scroll", track, true);
      window.removeEventListener("resize", track);
      window.removeEventListener("wheel", userScrolls);
      window.removeEventListener("touchmove", userScrolls);
    };
  }, [step, tour]);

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
  const reads = step.reads || (!step.doneOn && !step.doneWhen);
  useEffect(() => {
    if (reads) primaryRef.current?.focus({ preventScroll: true });
    else if (cardRef.current?.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
  }, [index, reads]);

  const title = practice?.title ?? t("tutorial.yourSeries");
  const titleKey = step.id === "pendingTab" && practiceId === null ? "tutorial.pendingTab.titleSkipped" : step.titleKey;
  let bodyKey: MessageKey = step.bodyKey;
  if (missing === "view") bodyKey = "tutorial.lostView";
  else if (missing === "detail") bodyKey = "tutorial.lostDetail";
  else if (waiting) bodyKey = tour === "manga" ? "tutorial.manga.episodes.waiting" : "tutorial.episodes.waiting";
  else if (none) bodyKey = tour === "manga" ? "tutorial.manga.episodes.none" : "tutorial.episodes.none";
  else if (step.id === "pendingTab" && practiceId === null) bodyKey = "tutorial.pendingTab.bodySkipped";
  else if (step.id === "sites" && menuOpen) bodyKey = "tutorial.sites.open";
  else if (step.id === "catalog" && isMobile) bodyKey = "tutorial.catalog.bodyMobile";
  const states =
    tour === "manga"
      ? { dropped: t("manga.status.dropped"), paused: t("manga.status.paused") }
      : { dropped: t(watchStatusKey("dropped")), paused: t(watchStatusKey("paused")) };
  const body = t(bodyKey, { title, start: t("mangaCat.startReading"), settings: t("reader.settings"), ...states });

  async function keep() {
    if (tour === "manga") {
      if (practiceId !== null) await mangaSetStatus(practiceId, "reading").catch(console.error);
    } else if (openId !== null) await setWatchStatus(openId, "watching").catch(console.error);
    next();
  }

  async function choosePlayback() {
    if (saving.current) return;
    saving.current = true;
    try {
      await savePlayback(playback);
    } catch (e) {
      console.error("saving how to play failed", e);
      return setSaveFailed(true);
    } finally {
      saving.current = false;
    }
    setSaveFailed(false);
    next();
  }

  /** Nothing to open: every step on a detail page would be empty. */
  function pastDetail() {
    setIndex((i) => steps.findIndex((s, at) => at > i && !s.detail));
  }

  /** Skipping a step that only moves to another place still goes there, or the next one has nothing to show. */
  function skip() {
    if (step.id === "mode") onShowTab("catalog", tour);
    else if (step.id === "closeReader") onCloseReader();
    else if (step.id === "pendingTab") onShowTab("pending", tour);
    else if (step.id === "openDetail") {
      const first = step.targets && boxOf(step.targets(state))?.el;
      if (practice) onOpen(practice.openId);
      else if (first) first.click();
      else return pastDetail();
    } else if (missing === "detail") return pastDetail();
    next();
  }

  let primary: { label: MessageKey; onClick: () => void; quiet?: boolean };
  if (missing === "view" && step.view) {
    const target = step.view;
    primary = { label: "tutorial.takeMe", onClick: () => onShowTab(target, tour) };
  } else if (missing === "detail" && practice) {
    primary = { label: "tutorial.openIt", onClick: () => onOpen(practice.openId) };
  } else if (missing === "detail") primary = { label: "tutorial.skipStep", onClick: skip, quiet: true };
  else if (index === 0) primary = { label: "tutorial.begin", onClick: next };
  else if (last) {
    primary = tour === "anime" ? { label: "tutorial.goManga", onClick: onOther } : { label: "tutorial.manga.start", onClick: onClose };
  }
  else if (none) primary = { label: tour === "manga" ? "tutorial.manga.followAnother" : "tutorial.followAnother", onClick: () => setIndex(steps.findIndex((s) => s.id === "follow")) };
  else if (step.id === "unfollow") primary = { label: tour === "manga" ? "tutorial.manga.keep" : "tutorial.keep", onClick: () => void keep() };
  else if (step.playback) primary = { label: "tutorial.next", onClick: () => void choosePlayback() };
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
            <Icon name="close" />
          </button>
        </div>
        <div className="tutorial-step" key={step.id} aria-live="polite">
          <h2 id="tutorial-title" className="tutorial-title">
            {t(titleKey, { title })}
          </h2>
          <p id="tutorial-body" className="tutorial-body">
            {body}
          </p>
          {step.playback && (
            <>
              {(["skip", "next"] as const).map((what) => (
                <div key={what} className="tour-choice" role="group" aria-labelledby={`tour-choice-${what}`}>
                  <span id={`tour-choice-${what}`}>
                    {t(what === "skip" ? "tutorial.playback.skip" : "tutorial.playback.next")}
                  </span>
                  {[true, false].map((yes) => (
                    <Chip
                      key={String(yes)}
                      active={playback[what] === yes}
                      aria-pressed={playback[what] === yes}
                      onClick={() => setPlayback((all) => ({ ...all, [what]: yes }))}
                    >
                      {t(yes ? "tutorial.playback.yes" : "tutorial.playback.no")}
                    </Chip>
                  ))}
                </div>
              ))}
              <p className="tour-note" role={saveFailed ? "alert" : undefined}>
                {t(saveFailed ? "settings.saveError" : "tutorial.playback.hint")}
              </p>
            </>
          )}
        </div>
        <div className="tutorial-actions">
          {index > 1 && !last && (
            <button type="button" className="btn btn-ghost btn-sm" onClick={back}>
              {t("tutorial.back")}
            </button>
          )}
          {last && tour === "anime" && (
            <button type="button" className="btn btn-ghost" onClick={onClose}>
              {t("tutorial.start")}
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
          {(none || (saveFailed && step.playback) || (missing !== null && !primary.quiet)) && (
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
