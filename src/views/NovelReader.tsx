import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import {
  novelChapterText,
  novelMarkRead,
  type Manga,
  type Marked,
  type NovelChapterText,
} from "../api";
import { useT } from "../i18n";
import { useBackLayer } from "../lib/backStack";
import { chapterHeading, entryAfter, entryBefore, markedThrough, novelEntries, novelSourceName } from "../lib/novelChapters";
import {
  NOVEL_LIMITS,
  DEFAULT_NOVEL_PREFS,
  clampPref,
  browserStore,
  loadNovelPrefs,
  loadScroll,
  saveNovelPrefs,
  saveScroll,
  scrollFraction,
  type NovelPrefs,
} from "../lib/novelReaderPrefs";
import { barIsDragged, handledKey, lookupState, mayRemember, onScrollBar, scrollKeyCounts, shouldAutoMark } from "../lib/novelReaderGate";
import { useFocusTrap } from "../lib/useFocusTrap";
import { useNovelChapters } from "../lib/useNovelChapters";
import { Icon } from "../components/Icon";
import "../styles/reader.css";
import "../styles/novel-reader.css";

type Load = { state: "loading" } | { state: "error" } | { state: "ready"; text: NovelChapterText; number: string };

/** Full-screen text reader for one light novel chapter. Plain text nodes only, never HTML. */
export function NovelReader({
  manga,
  number,
  onClose,
  onChanged,
  onMarked,
  overlay,
  version,
}: {
  manga: Pick<Manga, "id" | "title">;
  number: string;
  onClose: () => void;
  onChanged: () => void;
  onMarked: (marked: Marked) => void;
  /** Shown over the reader, inside its focus: the Undo of a mark. */
  overlay?: ReactNode;
  /** Moves when marks change, also by an Undo. */
  version: number;
}) {
  const t = useT();
  const { list, setList, failed: listFailed, load: reloadList, entries, language } = useNovelChapters(manga.id);
  const [current, setCurrent] = useState(number);
  const [load, setLoad] = useState<Load>({ state: "loading" });
  const [attempt, setAttempt] = useState(0);
  const [prefs, setPrefs] = useState<NovelPrefs>(() => loadNovelPrefs(browserStore()));
  const [settings, setSettings] = useState(false);
  const [chrome, setChrome] = useState(true);
  /** The chapter whose last mark-read attempt failed. */
  const [markErrorFor, setMarkErrorFor] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  /** Chapters already sent as read during this session of the reader. */
  const sent = useRef(new Set<string>());
  /** Chapters the end-of-text auto-mark already tried this session; a failure does not re-arm it. */
  const autoTried = useRef(new Set<string>());
  const onChangedRef = useRef(onChanged);
  onChangedRef.current = onChanged;

  useBackLayer(true, () => closeRef.current());
  useBackLayer(settings, () => setSettings(false));
  useFocusTrap(true, rootRef, { initialFocus: () => stageRef.current });

  const entry = entries.find((e) => e.number === current);
  const prev = entryBefore(entries, current);
  const next = entryAfter(entries, current);
  const chapterId = entry?.chapter.source_chapter_id;
  const listLoaded = list !== null;
  // Not found only once every source has answered.
  const lookup = lookupState(listLoaded && (!!entry || !list.refreshing), listFailed, !!entry);

  const seenVersion = useRef(version);
  useEffect(() => {
    if (seenVersion.current === version) return;
    seenVersion.current = version;
    // What was taken back can be marked again.
    sent.current.clear();
    void reloadList(false);
  }, [version, reloadList]);

  // Depends on the chapter, not on the list object: marking read replaces the list.
  useEffect(() => {
    if (!listLoaded || !chapterId) return;
    let cancelled = false;
    setLoad({ state: "loading" });
    setMarkErrorFor(null);
    novelChapterText(manga.id, chapterId).then(
      (text) => !cancelled && setLoad({ state: "ready", text, number: current }),
      (err) => {
        console.error("novel reader: text failed", err);
        if (!cancelled) setLoad({ state: "error" });
      }
    );
    return () => {
      cancelled = true;
    };
    // `current` is fixed by `chapterId`: both change together.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [manga.id, chapterId, listLoaded, attempt]);

  // The text on screen counts only while it is the current chapter's.
  const loadedNumber = load.state === "ready" ? load.number : null;
  const ready = loadedNumber === current;
  const readyRef = useRef(false);
  readyRef.current = ready;
  /** The reader scrolled since the text was placed; a restored position is not that. */
  const lastInput = useRef<number | null>(null);
  /** Scrolls since the button went down on the scroll bar; null while it is not held. */
  const barScrolls = useRef<number | null>(null);
  const pendingSave = useRef<{ chapter: string; fraction: number } | null>(null);

  // Resume where this chapter was left, once its text is on screen.
  useLayoutEffect(() => {
    const stage = stageRef.current;
    if (!stage || !ready) return;
    const f = loadScroll(browserStore(), manga.id, current);
    lastInput.current = null;
    stage.scrollTop = f * Math.max(0, stage.scrollHeight - stage.clientHeight);
  }, [ready, manga.id, current]);

  const remember = useCallback(() => {
    const stage = stageRef.current;
    if (!stage || !mayRemember(loadedNumber, current, true)) return;
    pendingSave.current = null;
    saveScroll(browserStore(), manga.id, current, scrollFraction(stage.scrollTop, stage.clientHeight, stage.scrollHeight));
  }, [manga.id, current, loadedNumber]);
  // The DOM may be gone by unmount: flush from the last position seen while scrolling.
  useEffect(
    () => () => {
      clearTimeout(saveTimer.current);
      const p = pendingSave.current;
      if (p) saveScroll(browserStore(), manga.id, p.chapter, p.fraction);
    },
    [manga.id]
  );
  // A resize reflows the text and may clamp the scroll: that is not the reader scrolling.
  useEffect(() => {
    const onResize = () => {
      lastInput.current = null;
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const closeRef = useRef(onClose);
  closeRef.current = () => {
    remember();
    onClose();
  };
  const close = useCallback(() => closeRef.current(), []);

  const markRead = useCallback(
    (chapterNumber: string) => {
      if (sent.current.has(chapterNumber)) return;
      sent.current.add(chapterNumber);
      novelMarkRead(manga.id, chapterNumber, language).then(
        (marked) => {
          onMarked(marked);
          setList((l) => (l ? { ...l, read: markedThrough(novelEntries(l, language), chapterNumber).filter((e) => e.read).map((e) => e.number) } : l));
          setMarkErrorFor((f) => (f === chapterNumber ? null : f));
          onChangedRef.current();
        },
        (err) => {
          console.error("novel reader: mark read failed", err);
          sent.current.delete(chapterNumber);
          setMarkErrorFor(chapterNumber);
        }
      );
    },
    [manga.id, language, setList, onMarked]
  );

  function onScroll() {
    const stage = stageRef.current;
    if (!stage || !readyRef.current) return;
    if (barScrolls.current !== null && barIsDragged(++barScrolls.current)) lastInput.current = performance.now();
    clearTimeout(saveTimer.current);
    saveTimer.current = setTimeout(remember, 250);
    pendingSave.current = {
      chapter: current,
      fraction: scrollFraction(stage.scrollTop, stage.clientHeight, stage.scrollHeight),
    };
    if (
      shouldAutoMark({
        loadedNumber,
        current,
        lastInputAt: lastInput.current,
        now: performance.now(),
        isRead: !!entry?.read,
        alreadyTried: autoTried.current.has(current),
        alreadySent: sent.current.has(current),
        scrollTop: stage.scrollTop,
        clientHeight: stage.clientHeight,
        scrollHeight: stage.scrollHeight,
      })
    )
    {
      autoTried.current.add(current);
      markRead(current);
    }
  }

  const go = useCallback(
    (target: string | undefined) => {
      if (!target) return;
      remember();
      clearTimeout(saveTimer.current);
      // The old text must stop counting at once, before the new one arrives.
      readyRef.current = false;
      lastInput.current = null;
      setLoad({ state: "loading" });
      setCurrent(target);
    },
    [remember]
  );

  // Capture phase: the app's global shortcuts must not act behind the reader.
  const goRef = useRef(go);
  goRef.current = go;
  const stepRef = useRef({ prev: prev?.number, next: next?.number, settings });
  stepRef.current = { prev: prev?.number, next: next?.number, settings };
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Tab" || e.ctrlKey || e.metaKey || e.altKey) return;
      const onControl = e.target instanceof HTMLButtonElement || e.target instanceof HTMLInputElement;
      if (scrollKeyCounts(e.key, stepRef.current.settings, !onControl && !!stageRef.current?.contains(e.target as Node)))
        lastInput.current = performance.now();
      const action = handledKey(e.key, onControl || stepRef.current.settings);
      if (!action) return;
      e.stopImmediatePropagation();
      e.preventDefault();
      if (action === "close") {
        if (stepRef.current.settings) setSettings(false);
        else closeRef.current();
      } else goRef.current(action === "prev" ? stepRef.current.prev : stepRef.current.next);
    }
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  // The bar may be let go anywhere, and not every engine tells: a key or a move without the button ends it too.
  useEffect(() => {
    const letGo = (e: Event) => {
      if (e.type !== "pointermove" || !(e as PointerEvent).buttons) barScrolls.current = null;
    };
    const events = ["pointerup", "pointercancel", "pointermove", "keydown", "blur"];
    for (const name of events) window.addEventListener(name, letGo, true);
    return () => {
      for (const name of events) window.removeEventListener(name, letGo, true);
    };
  }, []);

  function change(key: keyof NovelPrefs, value: number) {
    const next = { ...prefs, [key]: clampPref(key, value) };
    lastInput.current = null;
    setPrefs(next);
    saveNovelPrefs(browserStore(), next);
  }
  function reset() {
    lastInput.current = null;
    setPrefs(DEFAULT_NOVEL_PREFS);
    saveNovelPrefs(browserStore(), DEFAULT_NOVEL_PREFS);
  }

  const text = ready && load.state === "ready" ? load.text : null;
  const titles = new Map(text?.sections.map((section) => [section.start, section.title]));
  const isRead = !!entry?.read;
  const heading = text?.heading ?? text?.title ?? entry?.chapter.title ?? null;
  const style = {
    "--novel-size": `${prefs.fontSize}px`,
    "--novel-leading": String(prefs.lineHeight),
    "--novel-width": `${prefs.width}ch`,
  } as CSSProperties;

  function slider(key: keyof NovelPrefs, label: string) {
    const { min, max, step } = NOVEL_LIMITS[key];
    return (
      <label className="novel-setting">
        <span className="reader-chapter">
          {label} <span className="tabular">{prefs[key]}</span>
        </span>
        <input type="range" min={min} max={max} step={step} value={prefs[key]} onChange={(e) => change(key, Number(e.target.value))} />
      </label>
    );
  }

  function body() {
    if (lookup === "notFound") {
      return (
        <div className="reader-state" role="alert">
          <p>{t("novel.chapterNotFound", { number: current })}</p>
          <button type="button" className="btn btn-primary" onClick={close}>
            {t("common.close")}
          </button>
        </div>
      );
    }
    if (lookup === "failed" || load.state === "error") {
      return (
        <div className="reader-state" role="alert">
          <p>{t("reader.error")}</p>
          <button type="button" className="btn btn-primary" onClick={() => {
              if (listFailed) void reloadList();
              setAttempt((n) => n + 1);
            }}>
            {t("reader.retry")}
          </button>
        </div>
      );
    }
    if (!text) {
      return (
        <div className="reader-state" role="status">
          <span className="reader-spinner" aria-hidden="true" />
          <p>{t("reader.loading")}</p>
        </div>
      );
    }
    return (
      <article className="novel-text-column">
        {heading && <h1 className="novel-heading">{heading}</h1>}
        {!text.paragraphs.length && <p className="novel-empty">{t("novel.empty")}</p>}
        {text.sections.length > 1 && (
          <nav className="novel-toc" aria-label={t("novel.contents")}>
            {text.sections.map((section) => (
              <button
                key={section.start}
                type="button"
                className="btn btn-ghost btn-sm"
                onClick={() => document.getElementById(`novel-section-${section.start}`)?.scrollIntoView()}
              >
                {section.title}
              </button>
            ))}
          </nav>
        )}
        {text.paragraphs.map((p, i) => (
          <Fragment key={i}>
            {titles.has(i) && (
              <h2 id={`novel-section-${i}`} className="novel-section-title">
                {titles.get(i)}
              </h2>
            )}
            <p className="novel-paragraph">{p}</p>
          </Fragment>
        ))}
        <footer className="novel-end">
          <p className="novel-credit">{t("novel.credit", { source: novelSourceName(text.source) })}</p>
          {markErrorFor === current && <p role="alert">{t("novel.markFailed")}</p>}
          <p>{t("novel.end", { number: current })}</p>
          <div className="novel-end-actions">
            <button
              type="button"
              className="btn"
              disabled={isRead && markErrorFor !== current}
              onClick={() => markRead(current)}
            >
              {t(isRead ? "novel.markedRead" : "novel.markRead")}
            </button>
            {next && (
              <button type="button" className="btn btn-primary" onClick={() => go(next.number)}>
                {t("reader.next", { number: next.number })}
              </button>
            )}
          </div>
        </footer>
      </article>
    );
  }

  return (
    <div ref={rootRef} className="reader novel-reader" role="dialog" aria-modal="true" aria-label={manga.title} style={style}>
      {overlay}
      <header className={`reader-bar reader-top${chrome || settings || !text ? "" : " reader-hidden"}`}>
        <button type="button" className="btn btn-ghost reader-button" onClick={close} aria-label={t("reader.close")}>
          <Icon name="left" />
        </button>
        <div className="reader-heading">
          <h2 className="reader-title">{manga.title}</h2>
          <span className="reader-chapter">
            {(entry && chapterHeading(entry)) ?? t("reader.chapter", { number: current })}
          </span>
        </div>
        <button type="button" className="btn btn-ghost reader-button" disabled={!text || isRead} onClick={() => markRead(current)}>
          {t(isRead ? "novel.markedRead" : "novel.markRead")}
        </button>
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
        className="reader-stage novel-stage"
        tabIndex={-1}
        onScroll={onScroll}
        onPointerDown={(e) => {
          const stage = e.currentTarget;
          const bar = onScrollBar(e.clientX, stage.getBoundingClientRect().left, stage.clientWidth);
          barScrolls.current = bar && e.button === 0 ? 0 : null;
        }}
        onTouchMove={() => {
          lastInput.current = performance.now();
          setChrome(false);
        }}
        onWheel={() => {
          lastInput.current = performance.now();
          setChrome(false);
        }}
        onClick={(e) => {
          if (!(e.target instanceof HTMLElement && e.target.closest("button"))) setChrome((v) => !v);
        }}
      >
        {body()}
      </div>
      <footer className={`reader-bar reader-bottom${chrome || settings || !text ? "" : " reader-hidden"}`}>
        <button type="button" className="btn btn-ghost reader-button" disabled={!prev} aria-label={t("novel.prevAria")} onClick={() => go(prev?.number)}>
          <Icon name="left" /> {t("novel.prev")}
        </button>
        <span className="reader-counter tabular" aria-live="polite">
          {t("reader.chapter", { number: current })}
        </span>
        <button type="button" className="btn btn-ghost reader-button" disabled={!next} aria-label={t("novel.nextAria")} onClick={() => go(next?.number)}>
          {t("novel.next")} <Icon name="right" />
        </button>
      </footer>
      {settings && (
        <div className="reader-sheet-backdrop" onClick={() => setSettings(false)}>
          <div className="reader-sheet" role="group" aria-label={t("reader.settings")} onClick={(e) => e.stopPropagation()}>
            {slider("fontSize", t("novel.fontSize"))}
            {slider("lineHeight", t("novel.lineHeight"))}
            {slider("width", t("novel.width"))}
            <button type="button" className="btn btn-sm" onClick={reset}>
              {t("novel.reset")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
