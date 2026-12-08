import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useT } from "../i18n";
import { useBackLayer } from "../lib/backStack";
import { useFocusTrap } from "../lib/useFocusTrap";
import { shouldSuppressClick } from "../lib/swipeGesture";
import {
  clampPage,
  clickStep,
  createFinishTracker,
  createPageCache,
  keyStep,
  nearPages,
  preloadIndices,
  readerMode,
  swipeStep,
  visiblePage,
  type PageStep,
} from "../lib/reader";
import "../styles/reader.css";

export interface ReaderProps {
  title: string;
  number: string;
  country: string | null;
  initialPage: number;
  loadPageCount: () => Promise<number>;
  /** Resolves to an <img> src. */
  loadPage: (index: number) => Promise<string>;
  onPageChange: (index: number) => void;
  onFinished: () => void;
  onClose: () => void;
}

/** Full-screen chapter reader. Another chapter starts from a clean state. */
export function Reader(props: ReaderProps) {
  return <ChapterReader key={JSON.stringify([props.title, props.number])} {...props} />;
}

function ChapterReader(props: ReaderProps) {
  const { title, number, country, onClose } = props;
  const t = useT();
  const mode = readerMode(country);
  // The host may pass new function identities on every render.
  const propsRef = useRef(props);
  propsRef.current = props;

  const [count, setCount] = useState<number | null>(null);
  const [countFailed, setCountFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [current, setCurrent] = useState(0);
  /** src of each loaded page; null when it failed. */
  const [pages, setPages] = useState<ReadonlyMap<number, string | null>>(new Map());
  /** Pages whose image is actually on screen. */
  const [shown, setShown] = useState<ReadonlySet<number>>(new Set());
  const [cache] = useState(() => createPageCache((i) => propsRef.current.loadPage(i)));
  const [finishes] = useState(createFinishTracker);

  const rootRef = useRef<HTMLDivElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const pageRefs = useRef<(HTMLDivElement | null)[]>([]);
  const reported = useRef<number | null>(null);
  const pointer = useRef<{ x: number; y: number } | null>(null);
  const suppressClick = useRef(false);

  useBackLayer(true, onClose);
  useFocusTrap(true, rootRef, { initialFocus: () => stageRef.current });

  useEffect(() => {
    let cancelled = false;
    setCountFailed(false);
    propsRef.current.loadPageCount().then(
      (n) => {
        if (cancelled) return;
        setCurrent(clampPage(propsRef.current.initialPage, n));
        setCount(n);
      },
      (err) => {
        console.error("reader: page count failed", err);
        if (!cancelled) setCountFailed(true);
      }
    );
    return () => {
      cancelled = true;
    };
  }, [attempt]);

  const setPage = useCallback((index: number, src: string | null) => {
    setPages((prev) => new Map(prev).set(index, src));
  }, []);

  const fetchPage = useCallback(
    (index: number) => {
      cache.get(index).then(
        (src) => {
          new Image().src = src; // warm the browser cache for preloaded pages
          setPage(index, src);
        },
        (err) => {
          console.error("reader: page failed", index, err);
          setPage(index, null);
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
    for (const i of [current, ...preloadIndices(current, count)]) request(i);
    if (reported.current !== current) {
      reported.current = current;
      propsRef.current.onPageChange(current);
    }
  }, [count, current, request]);

  useEffect(() => {
    if (count && shown.has(current) && finishes(current, count)) propsRef.current.onFinished();
  }, [count, current, shown, finishes]);

  const syncStrip = useCallback(() => {
    const stage = stageRef.current;
    if (!stage || !count) return;
    const boxes = pageRefs.current
      .slice(0, count)
      .map((el) => ({ top: el?.offsetTop ?? 0, height: el?.offsetHeight ?? 0 }));
    for (const i of nearPages(boxes, stage.scrollTop, stage.clientHeight)) request(i);
    setCurrent(visiblePage(boxes, stage.scrollTop, stage.clientHeight, stage.scrollHeight));
  }, [count, request]);

  // Strip: open at the initial page. Must run before the first measure below.
  useLayoutEffect(() => {
    if (mode !== "strip" || !count) return;
    const start = clampPage(propsRef.current.initialPage, count);
    if (stageRef.current) stageRef.current.scrollTop = pageRefs.current[start]?.offsetTop ?? 0;
  }, [mode, count]);

  // Strip: measure again whenever page heights or the window change.
  useLayoutEffect(() => {
    if (mode !== "strip") return;
    syncStrip();
    window.addEventListener("resize", syncStrip);
    return () => window.removeEventListener("resize", syncStrip);
  }, [mode, syncStrip, pages, shown]);

  const go = useCallback(
    (step: PageStep) => {
      if (count) setCurrent((i) => clampPage(i + step, count));
    },
    [count]
  );

  // Capture phase: the app's global shortcuts must not act behind the reader.
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      // Tab goes on to the focus trap; modified keys (Alt+Left) to the browser.
      if (e.key === "Tab" || e.ctrlKey || e.metaKey || e.altKey) return;
      e.stopImmediatePropagation();
      if (e.key === "Escape") {
        e.preventDefault();
        propsRef.current.onClose();
        return;
      }
      // The strip scrolls natively; a focused button keeps its own activation.
      if (mode === "strip" || (e.key === " " && e.target instanceof HTMLButtonElement)) return;
      const step = keyStep(e.key);
      if (step === null) return;
      e.preventDefault();
      go(step);
    }
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [mode, go]);

  function onPointerDown(e: React.PointerEvent) {
    suppressClick.current = false;
    // A second finger means pinch zoom, not a swipe.
    pointer.current = e.isPrimary ? { x: e.clientX, y: e.clientY } : null;
  }

  function onPointerUp(e: React.PointerEvent) {
    const start = pointer.current;
    pointer.current = null;
    if (!start || !e.isPrimary) return;
    const dx = e.clientX - start.x;
    const dy = e.clientY - start.y;
    suppressClick.current = shouldSuppressClick(dx, dy);
    const step = swipeStep(dx, dy);
    if (step !== null) go(step);
  }

  function onClick(e: React.MouseEvent<HTMLDivElement>) {
    if (suppressClick.current || (e.target as Element).closest("button")) return;
    const rect = e.currentTarget.getBoundingClientRect();
    go(clickStep(e.clientX - rect.left, rect.width));
  }

  function failure(message: string, retry: () => void) {
    return (
      <div className="reader-state" role="alert">
        <p>{message}</p>
        <button type="button" className="btn btn-primary reader-button" onClick={retry}>
          {t("reader.retry")}
        </button>
      </div>
    );
  }

  const loading = (
    <div className="reader-state" role="status">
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
        onError={() => setPage(index, null)}
      />
    );
  }

  function content() {
    if (countFailed) return failure(t("reader.error"), () => setAttempt((n) => n + 1));
    if (count === null) return loading;
    if (count <= 0) return <div className="reader-state">{t("reader.empty")}</div>;
    if (mode === "paged-rtl") {
      return (
        <div className="reader-page" key={current}>
          {page(current)}
        </div>
      );
    }
    return Array.from({ length: count }, (_, i) => (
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
    ));
  }

  const paged = mode === "paged-rtl" && !!count;

  return (
    <div ref={rootRef} className={`reader reader-${mode}`} role="dialog" aria-modal="true" aria-label={title}>
      <header className="reader-bar">
        <div className="reader-heading">
          <h2 className="reader-title">{title}</h2>
          <span className="reader-chapter">{t("reader.chapter", { number })}</span>
        </div>
        {!!count && (
          <span className="reader-counter tabular" aria-live="polite">
            {t("reader.counter", { page: current + 1, total: count })}
          </span>
        )}
        <button
          type="button"
          className="btn btn-ghost reader-button"
          onClick={onClose}
          aria-label={t("reader.close")}
        >
          ✕
        </button>
      </header>
      <div
        ref={stageRef}
        className="reader-stage"
        tabIndex={-1}
        onScroll={mode === "strip" ? syncStrip : undefined}
        onPointerDown={paged ? onPointerDown : undefined}
        onPointerUp={paged ? onPointerUp : undefined}
        onClick={paged ? onClick : undefined}
      >
        {content()}
      </div>
    </div>
  );
}
