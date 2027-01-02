import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useT } from "../i18n";
import { useBackLayer } from "../lib/backStack";
import { useFocusTrap } from "../lib/useFocusTrap";
import { shouldSuppressClick } from "../lib/swipeGesture";
import {
  clampPage,
  clampPan,
  MAX_ZOOM,
  createFinishTracker,
  reachedEnd,
  READ_ON_PX,
  createPageCache,
  isStripPage,
  keepPlace,
  keyStep,
  nearPages,
  preloadIndices,
  swipeStep,
  tapZone,
  visiblePage,
  type PageStep,
} from "../lib/reader";
import { loadPrefs, resolveDirection, resolveMode, savePrefs, type ReaderPrefs } from "../lib/readerPrefs";
import { Icon } from "../components/Icon";
import "../styles/reader.css";

export interface ReaderProps {
  title: string;
  number: string;
  country: string | null;
  /** Preferences are remembered under this key (one per manga). */
  prefsKey: string;
  /** Page to open at, given how many there are. */
  initialPage: (count: number) => number;
  loadPageCount: () => Promise<number>;
  /** Resolves to an <img> src. */
  loadPage: (index: number) => Promise<string>;
  onPageChange: (index: number) => void;
  onFinished: () => void;
  onClose: () => void;
  /** Absent on the last available chapter. */
  nextNumber?: string;
  onNext?: () => void;
  /** Chapter that comes before; undefined on the first one. */
  previousNumber?: string;
  onPrevious?: () => void;
  /** Identifies the copy of the chapter being shown: another one starts from a clean state. */
  copyKey?: string;
  /** Said over the first pages, e.g. that another source is being shown. */
  notice?: string | null;
  /** The chapter's sources, when there is more than one to pick from. */
  sources?: { id: string; label: string }[];
  sourceId?: string;
  /** `page` and `count` are where the reader is in the copy on screen; 0 of 0 before it loads. */
  onPickSource?: (id: string, page: number, count: number) => void;
  /** This copy gives no pages. Returns true when another one takes over. `page` is where the reader was. */
  onUnavailable?: (error: unknown, page: number, count: number) => boolean;
  /** The reader is close to the end: get the next chapter ready. */
  onNearEnd?: () => void;
  /** Shown over the reader, inside its focus: the Undo of a mark. */
  overlay?: ReactNode;
}

/** From this many pages before the end, the next chapter is fetched. */
const NEAR_END = 5;

/** Chromium holds the place by itself when what is above grows; WebKit does not. */
const KEEPS_PLACE = typeof CSS !== "undefined" && CSS.supports("overflow-anchor", "auto");

/** Pages kept ready ahead of the one being read. */
const PRELOAD = 6;

const DOUBLE_TAP_MS = 280;
const DOUBLE_TAP_ZOOM = 2.4;

/** Full-screen chapter reader. Another chapter starts from a clean state. */
export function Reader(props: ReaderProps) {
  return <ChapterReader key={JSON.stringify([props.prefsKey, props.number, props.copyKey ?? null])} {...props} />;
}

function ChapterReader(props: ReaderProps) {
  const { title, number, country, nextNumber, onNext, onClose } = props;
  const t = useT();
  const [prefs, setPrefs] = useState(() => loadPrefs(localStorage, props.prefsKey));
  /** The pages turned out to be slices of a vertical strip. */
  const [tall, setTall] = useState(false);
  const mode = resolveMode(prefs, country, tall);
  const direction = resolveDirection(prefs, country);
  // The host may pass new function identities on every render.
  const propsRef = useRef(props);
  propsRef.current = props;

  const [count, setCount] = useState<number | null>(null);
  const [countError, setCountError] = useState(false);
  const [attempt, setAttempt] = useState(0);
  /** Page on screen. In paged mode, `count` is the end-of-chapter card. */
  const [current, setCurrent] = useState(0);
  const currentRef = useRef(0);
  currentRef.current = current;
  /** src of each loaded page; null when it failed. */
  const [pages, setPages] = useState<ReadonlyMap<number, string | null>>(new Map());
  /** Pages whose image is actually on screen. */
  const [shown, setShown] = useState<ReadonlySet<number>>(new Set());
  const shownRef = useRef(shown);
  shownRef.current = shown;
  const [cache] = useState(() => createPageCache((i) => propsRef.current.loadPage(i)));
  const [finishes] = useState(createFinishTracker);
  /** The lowest page reading went on from, since the chapter opened or the page bar was used. */
  const [readFrom, setReadFrom] = useState<number | null>(null);
  /** The reader went on past the last page. */
  const [beyond, setBeyond] = useState(false);
  const [chrome, setChrome] = useState(true);
  const [settings, setSettings] = useState(false);
  const [drag, setDrag] = useState<number | null>(null);
  const [zoom, setZoom] = useState<{ x: number; y: number; scale: number } | null>(null);

  const rootRef = useRef<HTMLDivElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const pageRefs = useRef<(HTMLDivElement | null)[]>([]);
  const reported = useRef<number | null>(null);
  const nearEnd = useRef(false);
  const pointer = useRef<{ x: number; y: number; at: number; panX: number; panY: number } | null>(null);
  const suppressClick = useRef(false);
  /** The tops of the pages of the strip when they were last measured. */
  const stripTops = useRef<number[]>([]);
  /** Where the finger touched the strip. */
  const touchY = useRef(0);
  /** The highest place of the strip since its scrollbar was pressed; null once something else moves it. */
  const barFrom = useRef<number | null>(null);
  const lastTap = useRef(0);
  const fingers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<{ span: number; x: number; y: number; zoom: { x: number; y: number; scale: number } } | null>(null);
  const tapTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useBackLayer(true, onClose);
  useBackLayer(settings, () => setSettings(false));
  useFocusTrap(true, rootRef, { initialFocus: () => stageRef.current });
  useEffect(() => () => clearTimeout(tapTimer.current), []);

  useEffect(() => {
    let cancelled = false;
    setCountError(false);
    propsRef.current.loadPageCount().then(
      (n) => {
        if (cancelled) return;
        setCurrent(clampPage(propsRef.current.initialPage(n), n));
        setCount(n);
      },
      (err) => {
        console.error("reader: page count failed", err);
        if (!cancelled && !propsRef.current.onUnavailable?.(err, 0, 0)) setCountError(true);
      }
    );
    return () => {
      cancelled = true;
    };
  }, [attempt]);

  const countRef = useRef(count);
  countRef.current = count;
  const setPage = useCallback((index: number, src: string | null, error?: unknown) => {
    if (src === null) {
      // Nothing of this copy has been seen yet and the page wanted is missing: it is no good.
      const wanted = index === clampPage(currentRef.current, countRef.current ?? 1);
      const total = countRef.current ?? 0;
      if (wanted && !shownRef.current.size && propsRef.current.onUnavailable?.(error, index, total)) return;
    }
    setPages((prev) => new Map(prev).set(index, src));
  }, []);

  const fetchPage = useCallback(
    (index: number) => {
      cache.get(index).then(
        (src) => {
          const warm = new Image(); // decoded before it is needed
          warm.onload = () => isStripPage(warm.naturalWidth, warm.naturalHeight) && setTall(true);
          warm.src = src;
          setPage(index, src);
        },
        (err) => {
          console.error("reader: page failed", index, err);
          setPage(index, null, err);
        }
      );
    },
    [cache, setPage]
  );

  const request = useCallback(
    (index: number) => {
      if (!cache.has(index)) fetchPage(index);
    },
    [cache, fetchPage]
  );

  const retryPage = (index: number) => {
    cache.evict(index);
    setPages((prev) => {
      const next = new Map(prev);
      next.delete(index);
      return next;
    });
    fetchPage(index);
    stageRef.current?.focus();
  };

  useEffect(() => {
    if (!count) return;
    const page = clampPage(current, count);
    // The page on screen has the connection to itself; once it is there, a longer head start.
    for (const i of [page, ...preloadIndices(page, count, shown.has(page) ? PRELOAD : 1)]) request(i);
    if (page > 0) request(page - 1);
    // Not before the page on screen is there: it must not compete with the next chapter.
    if (page >= count - NEAR_END && shown.has(page) && !nearEnd.current) {
      nearEnd.current = true;
      propsRef.current.onNearEnd?.();
    }
    if (reported.current !== page) {
      reported.current = page;
      propsRef.current.onPageChange(page);
    }
  }, [count, current, request, shown]);

  useEffect(() => {
    if (!count) return;
    const page = clampPage(current, count);
    const ended = reachedEnd(page, count, { readFrom, beyond: beyond || current >= count });
    if (shown.has(page) && finishes(ended)) propsRef.current.onFinished();
  }, [count, current, shown, readFrom, beyond, finishes]);

  /** Before the page moves: it is where this gesture reads on from. */
  function readingFrom() {
    const page = currentRef.current;
    setReadFrom((from) => Math.min(from ?? page, page));
  }

  /** With nothing on screen the strip cannot scroll, and would pass for its own bottom.
   *  Refs: the key listener outlives renders. */
  function pageOnScreen() {
    const total = countRef.current;
    return !!total && shownRef.current.has(clampPage(currentRef.current, total));
  }

  function atBottom() {
    const stage = stageRef.current;
    return !!stage && stage.scrollTop + stage.clientHeight >= stage.scrollHeight - 1;
  }

  /** A wheel, a finger or a key taking the strip forward. */
  function readingOn() {
    barFrom.current = null;
    if (!pageOnScreen()) return;
    readingFrom();
    if (atBottom()) setBeyond(true);
  }

  /** The End key: a jump, like the page bar, unless there is nowhere left to go. */
  function toTheEnd() {
    barFrom.current = null;
    if (pageOnScreen() && atBottom()) setBeyond(true);
    else setReadFrom(null);
  }

  /** The strip moved. Pulled down to the bottom by its scrollbar, it was read to the end: the press
   *  alone does not say which way it goes. */
  function onStripScroll() {
    syncStrip();
    const top = stageRef.current?.scrollTop ?? 0;
    if (barFrom.current === null) return;
    if (top > barFrom.current && pageOnScreen() && atBottom()) setBeyond(true);
    barFrom.current = Math.min(barFrom.current, top);
  }

  const syncStrip = useCallback(() => {
    const stage = stageRef.current;
    if (!stage || !count) return;
    const boxes = pageRefs.current
      .slice(0, count)
      .map((el) => ({ top: el?.offsetTop ?? 0, height: el?.offsetHeight ?? 0 }));
    stripTops.current = boxes.map((box) => box.top);
    for (const i of nearPages(boxes, stage.scrollTop, stage.clientHeight)) request(i);
    setCurrent(visiblePage(boxes, stage.scrollTop, stage.clientHeight, stage.scrollHeight));
  }, [count, request]);

  // Strip: open where the reader is (first open, or switching from pages).
  useLayoutEffect(() => {
    if (mode !== "strip" || !count) return;
    const start = clampPage(currentRef.current, count);
    if (stageRef.current) stageRef.current.scrollTop = pageRefs.current[start]?.offsetTop ?? 0;
  }, [mode, count]);

  // Strip: measure again whenever page heights or the window change.
  useLayoutEffect(() => {
    if (mode !== "strip") {
      stripTops.current = [];
      return;
    }
    const stage = stageRef.current;
    if (stage && !KEEPS_PLACE) {
      const tops = pageRefs.current.slice(0, stripTops.current.length).map((el) => el?.offsetTop ?? 0);
      const top = keepPlace(stripTops.current, tops, stage.scrollTop);
      if (top !== stage.scrollTop) stage.scrollTop = top;
    }
    syncStrip();
    window.addEventListener("resize", syncStrip);
    return () => window.removeEventListener("resize", syncStrip);
  }, [mode, syncStrip, pages, shown]);

  /** The last position in paged mode: the end card. */
  const end = count ?? 0;

  const turn = useCallback(
    (step: PageStep) => {
      if (!count) return;
      setZoom(null);
      setChrome(false);
      readingFrom();
      setCurrent((i) => clampPage(i + step, count + 1));
    },
    [count]
  );

  function jump(index: number) {
    if (!count) return;
    const target = clampPage(index, count);
    barFrom.current = null;
    setZoom(null);
    setReadFrom(null);
    setBeyond(false);
    setCurrent(target);
    if (mode === "strip" && stageRef.current) {
      stageRef.current.scrollTop = pageRefs.current[target]?.offsetTop ?? 0;
    }
  }

  // Capture phase: the app's global shortcuts must not act behind the reader.
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      // Tab goes on to the focus trap; modified keys (Alt+Left) to the browser.
      if (e.key === "Tab" || e.ctrlKey || e.metaKey || e.altKey) return;
      // Controls keep their own arrows and activation.
      const onControl = e.target instanceof HTMLButtonElement || e.target instanceof HTMLInputElement;
      e.stopImmediatePropagation();
      if (e.key === "Escape") {
        e.preventDefault();
        if (settings) setSettings(false);
        else propsRef.current.onClose();
        return;
      }
      if (onControl || settings) return;
      if (mode === "strip") {
        const stage = stageRef.current;
        const step = e.key === " " || e.key === "PageDown" ? 1 : e.key === "PageUp" ? -1 : 0;
        if (e.key === "End") toTheEnd();
        else if (step > 0 || e.key === "ArrowDown") readingOn();
        if (!stage || !step) return; // arrows scroll natively
        e.preventDefault();
        stage.scrollBy({ top: step * stage.clientHeight * 0.85, behavior: prefs.animate ? "smooth" : "auto" });
        return;
      }
      const step = keyStep(e.key, direction);
      if (step === null) return;
      e.preventDefault();
      turn(step);
    }
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [mode, direction, settings, prefs.animate, turn]);

  /** Distance between two fingers and the point halfway. */
  function span() {
    const [p, q] = [...fingers.current.values()];
    return { span: Math.hypot(p.x - q.x, p.y - q.y), x: (p.x + q.x) / 2, y: (p.y + q.y) / 2 };
  }

  function onPointerDown(e: React.PointerEvent) {
    if ((e.target as Element).closest("button")) return;
    if (e.isPrimary) fingers.current.clear();
    fingers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (fingers.current.size === 2) {
      // A second finger turns the gesture into a pinch.
      pinch.current = { ...span(), zoom: zoom ?? { x: 0, y: 0, scale: 1 } };
      pointer.current = null;
      suppressClick.current = true;
      setDrag(null);
      return;
    }
    suppressClick.current = false;
    pointer.current = { x: e.clientX, y: e.clientY, at: e.timeStamp, panX: zoom?.x ?? 0, panY: zoom?.y ?? 0 };
  }

  function onPointerMove(e: React.PointerEvent) {
    if (!fingers.current.has(e.pointerId)) return;
    fingers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    const { clientWidth: width, clientHeight: height } = e.currentTarget;
    const began = pinch.current;
    if (began && fingers.current.size === 2) {
      const now = span();
      const scale = Math.max(1, Math.min(MAX_ZOOM, (began.zoom.scale * now.span) / Math.max(began.span, 1)));
      // The spot between the fingers stays between the fingers.
      const box = e.currentTarget.getBoundingClientRect();
      const grow = scale / began.zoom.scale;
      const middle = { x: box.left + width / 2, y: box.top + height / 2 };
      const pan = clampPan(
        now.x - middle.x - (began.x - middle.x - began.zoom.x) * grow,
        now.y - middle.y - (began.y - middle.y - began.zoom.y) * grow,
        scale,
        width,
        height
      );
      setZoom({ ...pan, scale });
      return;
    }
    const start = pointer.current;
    if (!start) return;
    const dx = e.clientX - start.x;
    const dy = e.clientY - start.y;
    if (zoom) {
      // Keeps the release even over a bar, once it is a drag rather than a tap.
      if (shouldSuppressClick(dx, dy)) e.currentTarget.setPointerCapture(e.pointerId);
      setZoom({ ...clampPan(start.panX + dx, start.panY + dy, zoom.scale, width, height), scale: zoom.scale });
      return;
    }
    if (Math.abs(dx) <= Math.abs(dy)) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    // Resist where there is no page to bring in.
    const towards = dx > 0 === (direction === "rtl") ? 1 : -1;
    const blocked = (towards === 1 && current >= end) || (towards === -1 && current <= 0);
    setDrag(blocked ? dx * 0.25 : dx);
  }

  function lift(pointerId: number) {
    fingers.current.delete(pointerId);
    if (pinch.current && fingers.current.size < 2) {
      pinch.current = null;
      setZoom((z) => (z && z.scale > 1.05 ? z : null));
    }
  }

  function onPointerUp(e: React.PointerEvent) {
    lift(e.pointerId);
    const start = pointer.current;
    pointer.current = null;
    setDrag(null);
    if (!start) return;
    const dx = e.clientX - start.x;
    const dy = e.clientY - start.y;
    suppressClick.current = shouldSuppressClick(dx, dy);
    if (zoom) return;
    const step = swipeStep(dx, dy, direction, e.timeStamp - start.at);
    if (step !== null) turn(step);
  }

  function onPointerCancel(e: React.PointerEvent) {
    lift(e.pointerId);
    pointer.current = null;
    setDrag(null);
  }

  function onClick(e: React.MouseEvent<HTMLDivElement>) {
    if (suppressClick.current || (e.target as Element).closest("button")) return;
    if (mode === "strip") {
      setChrome((v) => !v);
      return;
    }
    const rect = e.currentTarget.getBoundingClientRect();
    const zone = zoom ? "menu" : tapZone(e.clientX - rect.left, rect.width, direction);
    if (zone !== "menu") {
      turn(zone);
      return;
    }
    // Middle: one tap shows the controls, two zoom in or out.
    clearTimeout(tapTimer.current);
    if (e.timeStamp - lastTap.current < DOUBLE_TAP_MS) {
      lastTap.current = 0;
      const pan = clampPan(
        (rect.width / 2 - (e.clientX - rect.left)) * (DOUBLE_TAP_ZOOM - 1),
        (rect.height / 2 - (e.clientY - rect.top)) * (DOUBLE_TAP_ZOOM - 1),
        DOUBLE_TAP_ZOOM,
        rect.width,
        rect.height
      );
      setZoom(zoom ? null : { ...pan, scale: DOUBLE_TAP_ZOOM });
      return;
    }
    lastTap.current = e.timeStamp;
    tapTimer.current = setTimeout(() => setChrome((v) => !v), DOUBLE_TAP_MS);
  }

  function change(next: Partial<ReaderPrefs>) {
    const merged = { ...prefs, ...next };
    setPrefs(merged);
    setZoom(null);
    setCurrent((i) => (count ? clampPage(i, count) : i));
    savePrefs(localStorage, props.prefsKey, merged);
  }

  function failure(message: string, retry: () => void) {
    return (
      <div className="reader-state" role="alert">
        <p>{message}</p>
        <button type="button" className="btn btn-primary reader-button" onClick={retry}>
          {t("reader.retry")}
        </button>
        {!!props.sources && props.sources.length > 1 && (
          <button type="button" className="btn btn-ghost reader-button" onClick={() => setSettings(true)}>
            {t("reader.otherSource")}
          </button>
        )}
      </div>
    );
  }

  const loading = (
    <div className="reader-state" role="status">
      <span className="reader-spinner" aria-hidden="true" />
      {t("reader.loading")}
    </div>
  );

  function page(index: number) {
    const src = pages.get(index);
    if (src === null) return failure(t("reader.pageError"), () => retryPage(index));
    if (src === undefined) return loading;
    return (
      <img
        className="reader-image"
        src={src}
        alt={t("reader.pageAlt", { page: index + 1 })}
        draggable={false}
        onLoad={() => setShown((prev) => (prev.has(index) ? prev : new Set(prev).add(index)))}
        onError={() => {
          console.error("reader: page is not an image", index);
          setPage(index, null);
        }}
      />
    );
  }

  const endCard = (
    <div className="reader-end">
      <p>{t("reader.finished", { number })}</p>
      {onNext && nextNumber !== undefined ? (
        <button type="button" className="btn btn-primary reader-button" onClick={() => {
            // Going on is finishing it, however the last page was reached.
            if (finishes(true)) propsRef.current.onFinished();
            onNext();
          }}
        >
          {t("reader.next", { number: nextNumber })}
        </button>
      ) : (
        <p className="reader-chapter">{t("reader.caughtUp")}</p>
      )}
      <button type="button" className="btn btn-ghost reader-button" onClick={onClose}>
        {t("reader.close")}
      </button>
    </div>
  );

  /** Only the page on screen and its neighbours exist; they slide into each other. */
  function track(total: number) {
    const sign = direction === "rtl" ? -1 : 1;
    const slots = [current - 1, current, current + 1].filter((i) => i >= 0 && i <= total);
    return slots.map((i) => {
      const x = `calc(${(i - current) * sign * 100}% + ${drag ?? 0}px)`;
      const zoomed = zoom && i === current ? ` translate(${zoom.x}px, ${zoom.y}px) scale(${zoom.scale})` : "";
      return (
        <div
          key={i}
          className="reader-slot"
          style={{ transform: `translate3d(${x}, 0, 0)${zoomed}` }}
          aria-hidden={i !== current}
          // A neighbour must not take focus or clicks.
          inert={i !== current}
        >
          {i === total ? endCard : page(i)}
        </div>
      );
    });
  }

  function content() {
    if (countError) return failure(t("reader.error"), () => setAttempt((n) => n + 1));
    if (count === null) return loading;
    if (count <= 0) return <div className="reader-state">{t("reader.empty")}</div>;
    if (mode === "paged") return track(count);
    return (
      <>
        {Array.from({ length: count }, (_, i) => (
          <div
            key={i}
            ref={(el) => {
              pageRefs.current[i] = el;
            }}
            // Pages keep a tall placeholder until their image has a height.
            className={`reader-page ${shown.has(i) && pages.get(i) ? "reader-page-shown" : ""}`}
          >
            {page(i)}
          </div>
        ))}
        {endCard}
      </>
    );
  }

  const shownPage = count ? clampPage(current, count) : 0;
  const paged = mode === "paged";
  const bars = chrome || !count || settings;

  function option<K extends keyof ReaderPrefs>(key: K, value: ReaderPrefs[K], label: string) {
    const current = key === "direction" ? direction : prefs[key];
    return (
      <button
        type="button"
        className={`seg-btn${current === value ? " active" : ""}`}
        aria-pressed={current === value}
        onClick={() => change({ [key]: value })}
      >
        {label}
      </button>
    );
  }

  /** On the side its chapter is at, as the pages go. */
  const toRight = !paged || direction === "ltr";
  function chapterButton(which: "previous" | "next", side: "left" | "right") {
    const to = which === "next" ? nextNumber : props.previousNumber;
    return (
      <button
        type="button"
        className="btn btn-ghost reader-button"
        // Until a page is on screen its shape may still turn the reader round, and the arrows with it.
        disabled={to === undefined || !shown.size}
        aria-label={t(which === "next" ? "novel.nextAria" : "novel.prevAria")}
        title={to === undefined ? undefined : t("reader.chapter", { number: to })}
        onClick={which === "next" ? onNext : props.onPrevious}
      >
        <Icon name={side} />
      </button>
    );
  }

  return (
    <div
      ref={rootRef}
      className={`reader reader-${mode}${prefs.animate ? " reader-animate" : ""}${drag !== null || zoom ? " reader-dragging" : ""}`}
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      <header className={`reader-bar reader-top${bars ? "" : " reader-hidden"}`}>
        <button type="button" className="btn btn-ghost reader-button" onClick={onClose} aria-label={t("reader.close")}>
          <Icon name="left" />
        </button>
        <div className="reader-heading">
          <h2 className="reader-title">{title}</h2>
          <span className="reader-chapter">{t("reader.chapter", { number })}</span>
        </div>
        <button
          type="button"
          className="btn btn-ghost reader-button"
          onClick={() => setSettings((v) => !v)}
          aria-expanded={settings}
        >
          {t("reader.settings")}
        </button>
      </header>
      <div
        ref={stageRef}
        className="reader-stage"
        tabIndex={-1}
        onScroll={paged ? undefined : onStripScroll}
        // Reading on: the bars step aside (a tap brings them back). Not on scroll,
        // which also fires when the strip positions itself.
        onTouchStart={paged ? undefined : (e) => (touchY.current = e.touches[0].clientY)}
        onTouchMove={
          paged
            ? undefined
            : (e) => {
                setChrome(false);
                if (touchY.current - e.touches[0].clientY > READ_ON_PX) readingOn();
              }
        }
        onWheel={
          paged
            ? undefined
            : (e) => {
                setChrome(false);
                if (e.deltaY > 0) readingOn();
              }
        }
        // Past the client width is the scrollbar: dragging it is reading too.
        onPointerDown={
          paged
            ? onPointerDown
            : (e) => {
                if (e.nativeEvent.offsetX < e.currentTarget.clientWidth || !pageOnScreen()) return;
                readingFrom();
                barFrom.current = e.currentTarget.scrollTop;
              }
        }
        onPointerMove={paged ? onPointerMove : undefined}
        onPointerUp={paged ? onPointerUp : undefined}
        onPointerCancel={paged ? onPointerCancel : undefined}
        onClick={count ? onClick : undefined}
      >
        {content()}
      </div>
      {/* Said of the copy on screen: with nothing on it there is nothing to say. */}
      {props.notice && shown.size > 0 && bars && !settings && (
        <p className="reader-notice" role="status">
          {props.notice}
        </p>
      )}
      {!!count && (
        <footer className={`reader-bar reader-bottom${bars ? "" : " reader-hidden"}`}>
          {chapterButton(toRight ? "previous" : "next", "left")}
          <input
            type="range"
            className="reader-scrubber"
            dir={paged ? direction : "ltr"}
            min={1}
            max={count}
            value={shownPage + 1}
            onChange={(e) => jump(Number(e.target.value) - 1)}
            aria-label={t("reader.pageAlt", { page: shownPage + 1 })}
          />
          <span className="reader-counter tabular" aria-live="polite">
            {t("reader.counter", { page: shownPage + 1, total: count })}
          </span>
          {chapterButton(toRight ? "next" : "previous", "right")}
        </footer>
      )}
      {props.overlay}
      {settings && (
        <div className="reader-sheet-backdrop" onClick={() => setSettings(false)}>
          <div className="reader-sheet" role="group" aria-label={t("reader.settings")} onClick={(e) => e.stopPropagation()}>
            <div className="reader-chapter">{t("reader.mode")}</div>
            <div className="seg reader-seg">
              {option("mode", "auto", t("reader.modeAuto"))}
              {option("mode", "paged", t("reader.modePaged"))}
              {option("mode", "strip", t("reader.modeStrip"))}
            </div>
            {paged && (
              <>
                <div className="reader-chapter">{t("reader.direction")}</div>
                <div className="seg reader-seg">
                  {option("direction", "rtl", t("reader.rtl"))}
                  {option("direction", "ltr", t("reader.ltr"))}
                </div>
              </>
            )}
            {!!props.sources && props.sources.length > 1 && (
              <>
                <div className="reader-chapter">{t("reader.source")}</div>
                <div className="reader-sources">
                  {props.sources.map((source) => (
                    <button
                      key={source.id}
                      type="button"
                      className={`seg-btn${source.id === props.sourceId ? " active" : ""}`}
                      aria-pressed={source.id === props.sourceId}
                      onClick={() => {
                        setSettings(false);
                        props.onPickSource?.(source.id, current, count ?? 0);
                      }}
                    >
                      {source.label}
                    </button>
                  ))}
                </div>
              </>
            )}
            <label className="reader-toggle">
              {t("reader.animate")}
              <input type="checkbox" checked={prefs.animate} onChange={(e) => change({ animate: e.target.checked })} />
            </label>
          </div>
        </div>
      )}
    </div>
  );
}
