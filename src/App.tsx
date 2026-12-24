import { Suspense, lazy, useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { BackLevel, useBackLayer } from "./lib/backStack";
import { UndoToast, type ToastContent } from "./components/UndoToast";
import { UNDO_MS, useMarkUndo } from "./components/useMarkUndo";
import { Onboarding } from "./views/Onboarding";
import { AiringGrid } from "./views/AiringGrid";
import { Pending } from "./views/Pending";
import { ProgressBar } from "./views/ProgressBar";
import { BusyLabel } from "./components/BusyLabel";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { ViewSkeleton } from "./components/ViewSkeleton";
import { WindowControls } from "./views/WindowControls";
import type { QuickAction } from "./views/QuickSearch";
import { useTheme } from "./theme";
import { ShortcutsOverlay } from "./views/ShortcutsOverlay";
import { UpdateBanner } from "./views/UpdateBanner";
import { Tutorial } from "./views/Tutorial";
import { FinishedPrompt } from "./components/FinishedPrompt";
import { FinishedShow } from "./components/FinishedShow";
import { LaunchHost } from "./components/LaunchOverlay";
import {
  TUTORIAL_AFTER_SPLASH_MS,
  readTutorialSeen,
  shouldAutoShowTutorial,
  writeTutorialSeen,
} from "./lib/tutorial";
import { CatalogSectionSwitch } from "./views/CatalogSectionSwitch";
import {
  CATALOG_SECTIONS,
  DEFAULT_CATALOG_SECTION,
  discoverSubViewFor,
  type CatalogSection,
} from "./lib/catalogSection";
import { installSlidingIndicators, tabDirection } from "./lib/slidingIndicator";
import { installInteractionTracker, posterOfLastInteraction, transitionTo } from "./lib/viewTransition";
import { pop } from "./lib/motion";
import { shortcutFor, shouldNavigateToCatalogOnSearch } from "./lib/shortcuts";
import {
  hasSource,
  prepareCatalog,
  refresh,
  rescanAiring,
  mangaPendingCount,
  pendingCount,
  maybeSyncCatalogIncremental,
  linkSeriesToCatalog,
  linkUnlinkedViaAnilist,
  backfillCatalogMetadata,
  refreshCatalogStatus,
  listLibrary,
  syncNow,
} from "./api";
import { notifyNewEpisodes, readNotifyPref, shouldNotify } from "./lib/notify";
import { useT } from "./i18n";
import type { Series, SyncReport } from "./types";
import { isMobile } from "./lib/platform";
import { createAutoSync } from "./lib/autoSync";
import { runCatalogMaintenance, type MaintenanceSteps } from "./lib/catalogMaintenance";
import { useIdlePreload } from "./lib/useIdlePreload";
import type { LibraryImportReport, Manga, Marked } from "./api";
import { useReturnFocus } from "./lib/useReturnFocus";
import { addedMessage } from "./lib/starter";
import { MediaKindSwitch, readKind, writeKind, type MediaKind } from "./views/manga/MediaKindSwitch";
import { MangaDetail } from "./views/manga/MangaDetail";
import { MangaPendingList } from "./views/manga/MangaPending";
import { MangaLibraryView } from "./views/manga/MangaLibraryView";
import { MangaCatalogView } from "./views/manga/MangaCatalogView";
import { MangaReader } from "./views/manga/MangaReader";
import { mangaFormat } from "./lib/mangaFormat";
import "./styles/manga.css";

const loadLibrary = () => import("./views/Library");
// The text reader is only needed once a novel is opened.
const NovelReader = lazy(() => import("./views/NovelReader").then((m) => ({ default: m.NovelReader })));
const Library = lazy(() => loadLibrary().then((m) => ({ default: m.Library })));

const QuickSearch = lazy(() => import("./views/QuickSearch").then((m) => ({ default: m.QuickSearchHost })));

const StarterOverlay = lazy(() => import("./views/StarterOverlay").then((m) => ({ default: m.StarterOverlay })));

const loadDescubrir = () => import("./views/Descubrir");
const Descubrir = lazy(() => loadDescubrir().then((m) => ({ default: m.Descubrir })));

const loadCatalog = () => import("./views/Catalog");
const Catalog = lazy(() => loadCatalog().then((m) => ({ default: m.Catalog })));

// Lazy-loaded to defer heavy 3D graph dependencies (three, react-force-graph-3d)
// until Estadísticas is first visited.
const loadStats = () => import("./views/Stats");
const Stats = lazy(() => loadStats().then((m) => ({ default: m.Stats })));
const loadMangaStats = () => import("./views/manga/MangaStatsView");
const MangaStatsView = lazy(() => loadMangaStats().then((m) => ({ default: m.MangaStatsView })));

const loadSettings = () => import("./views/Settings");
const Settings = lazy(() => loadSettings().then((m) => ({ default: m.Settings })));

// Once the module has loaded, render the component directly: React.lazy would
// still suspend on its first render inside the view transition's flushSync.
let loadedSeriesDetail: (typeof import("./views/SeriesDetail"))["SeriesDetail"] | null = null;
const loadSeriesDetail = () =>
  import("./views/SeriesDetail").then((m) => {
    loadedSeriesDetail = m.SeriesDetail;
    return m;
  });
const SeriesDetail = lazy(() => loadSeriesDetail().then((m) => ({ default: m.SeriesDetail })));
const IDLE_VIEW_PRELOADERS = [
  loadLibrary,
  loadCatalog,
  loadDescubrir,
  loadStats,
  loadMangaStats,
  loadSettings,
  loadSeriesDetail,
] as const;

const TAB_ORDER: readonly string[] = ["pending", "airing", "library", "catalog", "stats", "settings"];

const autoSync = createAutoSync({
  run: syncNow,
  minIntervalMs: 120_000,
});

type View =
  | "loading"
  | "onboarding"
  | "pending"
  | "airing"
  | "library"
  | "stats"
  | "catalog"
  | "settings";

const MAINTENANCE_STEPS: MaintenanceSteps = {
  syncCatalog: maybeSyncCatalogIncremental,
  backfill: backfillCatalogMetadata,
  link: linkSeriesToCatalog,
  refreshStatus: refreshCatalogStatus,
  linkViaAnilist: linkUnlinkedViaAnilist,
};

/** One history entry per manga page opened from a related title: system back returns to the previous page. */
function MangaBackStep({ onBack }: { onBack: () => void }) {
  useBackLayer(true, onBack);
  return null;
}

export default function App() {
  const t = useT();
  const [view, setView] = useState<View>("loading");
  // A series' detail page is an overlay on top of the current tab, not a
  // tab of its own — see the render below. Opening/closing it never
  // touches `view`, so whichever tab was showing underneath is never
  // unmounted and its scroll position needs no restoring at all: it was
  // simply never disturbed.
  const [selected, setSelected] = useState<Series | null>(null);
  const DetailView = loadedSeriesDetail ?? SeriesDetail;
  const selectedRef = useRef(selected);
  selectedRef.current = selected;
  // The poster the detail was opened from, so closing can morph the cover back.
  const openerRef = useRef<Element | null>(null);
  // Warm the detail chunk on the press that will open it.
  useEffect(() => installInteractionTracker(() => void loadSeriesDetail().catch(() => {})), []);
  // Open/close go through a view transition (poster <-> detail cover morph);
  // without support or with reduced motion it is a plain state change.
  const openSeries = useCallback(async (s: Series, opts?: { morph?: boolean }) => {
    // Opening a related series from inside a detail: no card to morph from.
    const from = selectedRef.current || opts?.morph === false ? null : posterOfLastInteraction();
    // The detail must be renderable synchronously inside the transition, or the
    // morph would have no target: wait for the chunk first (instant once cached).
    if (!loadedSeriesDetail) await loadSeriesDetail().catch(() => {});
    openerRef.current = from;
    transitionTo(() => setSelected(s), { from, opens: Boolean(loadedSeriesDetail) });
  }, []);
  const closingRef = useRef(false);
  const closeSeries = useCallback(() => {
    // A second Escape/click while the first close is in flight is ignored.
    if (!selectedRef.current || closingRef.current) return;
    closingRef.current = true;
    const opener = openerRef.current;
    transitionTo(() => setSelected(null), {
      findTo: () => (opener?.isConnected ? opener : null),
      after: () => {
        openerRef.current = null;
        closingRef.current = false;
      },
    });
  }, []);
  const [pending, setPending] = useState(0);
  // Pendientes badge: a quick pop when the count changes (not on the first load).
  const badgeRef = useRef<HTMLSpanElement | null>(null);
  const prevPending = useRef(0);
  // Set by refreshBadge: false only for the very first count load (the startup
  // count landing is not something to celebrate, even when it is 0 -> N later).
  const popOk = useRef(false);
  const countLoaded = useRef(false);
  useEffect(() => {
    if (prevPending.current === pending) return;
    prevPending.current = pending;
    if (popOk.current) pop(badgeRef.current);
  }, [pending]);
  // Short window after a tab switch / first load in which grids stagger their
  // first cards in (CSS: [data-fresh]); and after a Catálogo section switch the
  // direction its content slides from (CSS: [data-sdir]).
  const [fresh, setFresh] = useState(true);
  const [sectionDir, setSectionDir] = useState<"fwd" | "back" | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  useIdlePreload(IDLE_VIEW_PRELOADERS, refreshing);
  const [refreshError, setRefreshError] = useState(false);
  const dismissRefreshError = useCallback(() => setRefreshError(false), []);
  const [airingRefreshSignal, setAiringRefreshSignal] = useState(0);
  // Pendientes' equivalent of `airingRefreshSignal`: bumping it makes the
  // mounted Pending view re-fetch its episode list. The badge alone is not
  // enough — `refreshBadge` only re-counts, so without this the list under
  // the badge kept showing the pre-refresh episodes (stale after startup's
  // background refresh(), after the topbar "Actualizar", and after the
  // SeriesDetail overlay marked episodes seen on top of it).
  const [pendingRefreshSignal, setPendingRefreshSignal] = useState(0);
  // Estadísticas mounts the three.js/d3-force graph, which is expensive to
  // build and re-layout — see docs/superpowers/specs/2026-07-10-stats-graph-cache-design.md.
  // Once visited it stays mounted (hidden via CSS, not unmounted) so
  // switching tabs and back doesn't rebuild the renderer or re-scramble the
  // layout. Lazy: only mounts on first visit, not eagerly at app start.
  // Anime and manga have their own page, each mounted from its own first visit.
  const [statsVisited, setStatsVisited] = useState<Record<MediaKind, boolean>>({ anime: false, manga: false });
  // Catálogo's active sub-section (Explorar / Descubrir / Listas). Kept here,
  // not in the view, so it survives switching tabs and back.
  const [catalogSection, setCatalogSection] = useState<CatalogSection>(DEFAULT_CATALOG_SECTION);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [quickOpen, setQuickOpen] = useState(false);
  const [starterOpen, setStarterOpen] = useState(false);
  const openStarter = useCallback(() => setStarterOpen(true), []);
  const closeStarter = useCallback(() => setStarterOpen(false), []);
  const [toast, setToast] = useState<ToastContent | null>(null);
  // Its chunk loads with the first use and stays: it also holds the sheet it opens.
  const quickUsed = useRef(false);
  quickUsed.current ||= quickOpen;
  const closeQuick = useCallback(() => setQuickOpen(false), []);
  const { theme, setTheme } = useTheme();
  // Manga shares the Pendientes, Biblioteca and Catálogo tabs with anime.
  const [kind, setKind] = useState<MediaKind>(readKind);
  const [mangaId, setMangaIdRaw] = useState<number | null>(null);
  // Manga pages opened from a related title, to go back through (newest last).
  const [mangaTrail, setMangaTrail] = useState<number[]>([]);
  const mangaIdRef = useRef(mangaId);
  mangaIdRef.current = mangaId;
  const mangaTrailRef = useRef(mangaTrail);
  mangaTrailRef.current = mangaTrail;
  /** Open (or close, with null) a manga page from a list: no related history behind it. */
  const setMangaId = useCallback((id: number | null) => {
    setMangaTrail([]);
    setMangaIdRaw(id);
  }, []);
  const openRelatedManga = useCallback((id: number) => {
    const cur = mangaIdRef.current;
    if (cur === id) return;
    if (cur !== null) setMangaTrail((tr) => [...tr, cur]);
    setMangaIdRaw(id);
  }, []);
  /** Open from a card: the poster grows into the detail's cover, as for an anime. */
  const mangaOpenerRef = useRef<Element | null>(null);
  const openManga = useCallback(
    (id: number) => {
      const from = posterOfLastInteraction();
      mangaOpenerRef.current = from;
      transitionTo(() => setMangaId(id), { from, opens: true });
    },
    [setMangaId]
  );
  /** Back from a manga page: to the one it was opened from, else out of the page. */
  const mangaBack = useCallback(() => {
    const tr = mangaTrailRef.current;
    if (tr.length === 0) {
      const opener = mangaOpenerRef.current;
      mangaOpenerRef.current = null;
      transitionTo(() => setMangaIdRaw(null), { findTo: () => (opener?.isConnected ? opener : null) });
      return;
    }
    const rest = tr.slice(0, -1);
    // Kept current here: system back can close several layers before the next render.
    mangaTrailRef.current = rest;
    setMangaTrail(rest);
    setMangaIdRaw(tr[tr.length - 1]);
  }, []);
  const [reading, setReading] = useState<{ manga: Manga; number: string } | null>(null);
  const [mangaVersion, setMangaVersion] = useState(0);
  const mangaChanged = useCallback(() => setMangaVersion((n) => n + 1), []);
  const readManga = useCallback((manga: Manga, number: string) => setReading({ manga, number }), []);
  // Here and not in the reader: closing it must not take the Undo away.
  const readerUndo = useMarkUndo(mangaChanged);
  const offerReaderUndo = readerUndo.offer;
  const onReaderMark = useCallback((marked: Marked) => offerReaderUndo(marked, true), [offerReaderUndo]);
  // The screen under a title page or the reader is still there, but neither Tab nor a screen reader
  // may reach its buttons.
  const covered = selected !== null || mangaId !== null || reading !== null;
  useReturnFocus(covered);
  const readingRef = useRef(false);
  readingRef.current = reading !== null;
  const closeReader = useCallback(() => {
    setReading(null);
    mangaChanged();
  }, [mangaChanged]);
  useEffect(() => {
    const unlisten = listen("manga-refreshed", mangaChanged);
    return () => {
      unlisten.then((off) => off()).catch(() => {});
    };
  }, [mangaChanged]);
  function changeKind(next: MediaKind) {
    setKind(next);
    writeKind(next);
  }
  const [tutorial, setTutorial] = useState<{ tour: MediaKind; from?: number } | null>(null);
  // Read by a refresh that finishes mid-tour: the tour owns the visible tab then.
  const tutorialOpenRef = useRef(tutorial !== null);
  tutorialOpenRef.current = tutorial !== null;
  /** The user's own switch: the first time in manga, its tour. */
  function switchKind(next: MediaKind) {
    changeKind(next);
    if (next === "manga" && !tutorial && shouldAutoShowTutorial({ seen: readTutorialSeen("manga") })) startTutorial("manga");
  }
  const navigateRef = useRef(navigate);
  navigateRef.current = navigate;
  const viewRef = useRef(view);
  viewRef.current = view;
  const startTutorial = useCallback((tour: MediaKind = "anime") => {
    // The manga one shows the switch itself.
    if (tour === "anime") changeKind("anime");
    setTutorial({ tour });
  }, []);
  const showTourTab = useCallback((tab: View, media?: MediaKind) => {
    if (media) changeKind(media);
    if (viewRef.current !== tab || selectedRef.current || mangaIdRef.current !== null) navigateRef.current(tab);
  }, []);
  const closeTutorial = (then: { tour: MediaKind; from?: number } | null = null) => {
    if (tutorial) writeTutorialSeen(tutorial.tour);
    setTutorial(then);
  };
  /** Opens a series known only by its id: the detail needs the full row. */
  const openSeriesById = useCallback(
    (id: number) => {
      listLibrary()
        .then((items) => {
          const hit = items.find((i) => i.series.id === id);
          if (hit) void openSeries(hit.series, { morph: false });
        })
        .catch((err) => console.error("open series by id failed", err));
    },
    [openSeries]
  );

  const kindRef = useRef(kind);
  kindRef.current = kind;
  /** Episodes in the list on screen, as Pending last read it. */
  const listedCount = useRef<number | null>(null);
  const refreshBadge = useCallback(async () => {
    try {
      const asked = kindRef.current;
      const n = await (asked === "manga" ? mangaPendingCount() : pendingCount());
      if (kindRef.current !== asked) return;
      popOk.current = countLoaded.current;
      countLoaded.current = true;
      setPending(n);
      // Something changed since the list was read (a link made in the background).
      if (asked === "anime" && listedCount.current !== null && listedCount.current !== n) {
        setPendingRefreshSignal((v) => v + 1);
      }
    } catch {
      /* no source yet */
    }
  }, []);
  // The list may have been read after the count, with more written in between.
  const onPendingCount = useCallback((n: number) => {
    if (kindRef.current === "manga") return;
    listedCount.current = n;
    popOk.current = countLoaded.current;
    countLoaded.current = true;
    setPending(n);
  }, []);
  // The badge counts what this mode's Pendientes lists. Changing mode is not news: no pop.
  useEffect(() => {
    countLoaded.current = false;
  }, [kind]);
  useEffect(() => {
    void refreshBadge();
  }, [kind, mangaVersion, refreshBadge]);

  // The `onChanged` every view should get: the badge and the Pendientes list
  // are two views of the same data, so they always move together. Passing
  // plain `refreshBadge` anywhere that can change the pending set is what let
  // the two drift apart.
  const onPendingDataChanged = useCallback(async () => {
    await refreshBadge();
    setPendingRefreshSignal((n) => n + 1);
  }, [refreshBadge]);
  // The quick search follows titles over any screen, the season grid and the library included.
  const onQuickChanged = useCallback(() => {
    setAiringRefreshSignal((n) => n + 1);
    return onPendingDataChanged();
  }, [onPendingDataChanged]);

  // Decide first screen: onboarding if no source yet, else pending (+ refresh-on-open).
  // Guarded against React StrictMode's dev-only double-invoke so we don't hit
  // the scraped site twice on startup.
  const startedRef = useRef(false);
  useEffect(() => {
    if (startedRef.current) return;
    startedRef.current = true;
    (async () => {
      try {
        if (!(await hasSource())) return setView("onboarding");
        setView("pending");
        maybeAutoShowTutorial();
        setRefreshing(true);
        setRefreshError(false);
        const n = await refresh().catch(() => {
          setRefreshError(true);
          return 0;
        });
        setRefreshing(false);
        maybeNotify(n);
        // Pending is already mounted by now (it's the first screen), so it has
        // fetched the *pre*-refresh list — reload it, not just the badge.
        await onPendingDataChanged();
        void runCatalogMaintenance(MAINTENANCE_STEPS, onPendingDataChanged);
      } catch (e) {
        console.error("startup failed", e);
        setView("onboarding");
      }
    })();
  }, [onPendingDataChanged]);

  // Keep AniList catalog status fresh while the app is open: re-check every
  // 30 minutes and whenever the window regains visibility. Both rely on the
  // server-side 45-minute throttle and swallow errors.
  useEffect(() => {
    const trigger = () => {
      // New dates only show up if the airing grid re-reads them afterwards.
      void refreshCatalogStatus()
        .then((n) => {
          if (n != null) setAiringRefreshSignal((c) => c + 1);
        })
        .catch(() => {});
    };
    const interval = setInterval(trigger, 30 * 60 * 1000);
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") {
        trigger();
        void autoSync.trigger();
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      clearInterval(interval);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, []);

  useEffect(() => {
    const unlisten = listen<SyncReport>("sync-applied", () => {
      void onPendingDataChanged();
      setAiringRefreshSignal((n) => n + 1);
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [onPendingDataChanged]);

  // The episodes of a show just followed are in: Pendientes has it now.
  useEffect(() => {
    const unlisten = listen("series-episodes", () => void onPendingDataChanged());
    return () => {
      unlisten.then((f) => f());
    };
  }, [onPendingDataChanged]);

  // Several sequels at once arrive as one summary instead of one toast per show.
  useEffect(() => {
    const unlisten = listen<number>("new-seasons", (e) => {
      if (shouldNotify({ newCount: 1, enabled: readNotifyPref(), windowFocused: document.hasFocus() })) {
        void notifyNewEpisodes(1, t("notify.title"), t("notify.newSeasons", { count: e.payload }));
      }
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [t]);

  // A Completed show got a new season (a new episode past its seen ones, or a releasing sequel).
  useEffect(() => {
    const unlisten = listen<string>("new-season", (e) => {
      if (shouldNotify({ newCount: 1, enabled: readNotifyPref(), windowFocused: document.hasFocus() })) {
        void notifyNewEpisodes(1, t("notify.title"), t("notify.newSeason", { title: e.payload }));
      }
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [t]);

  // Everyone who has not seen the tutorial gets it once, existing users
  // updating from a build without it included.
  function maybeAutoShowTutorial() {
    if (!shouldAutoShowTutorial({ seen: readTutorialSeen("anime") })) return;
    // Wait for the startup splash overlay to go away.
    setTimeout(() => startTutorial(), TUTORIAL_AFTER_SPLASH_MS);
  }

  function maybeNotify(n: number) {
    if (
      shouldNotify({
        newCount: n,
        enabled: readNotifyPref(),
        windowFocused: document.hasFocus(),
      })
    ) {
      void notifyNewEpisodes(n, t("notify.title"), t("notify.body", { count: n }));
    }
  }

  async function doRefresh() {
    setRefreshing(true);
    setRefreshError(false);
    try {
      // On the airing tab, also rescan the catalog for new/changed series,
      // not just episodes of series you already follow.
      if (view === "airing") {
        await rescanAiring(true).catch(() => 0);
        setAiringRefreshSignal((n) => n + 1);
      }
      const n = await refresh();
      maybeNotify(n);
    } catch {
      setRefreshError(true);
    } finally {
      setRefreshing(false);
      // Reloads Pendientes as well as its badge — this is the "Actualizar"
      // button, and on the Pendientes tab the whole point is seeing the new
      // episodes appear, not just the count next to the tab change.
      await onPendingDataChanged();
      // On the airing tab, bump the signal once more after refresh() so the
      // grid picks up covers that were downloaded during this refresh cycle
      // (the pre-refresh bump above only gets the airing-listing update;
      // covers are written during refresh(), which runs after that).
      if (view === "airing") setAiringRefreshSignal((n) => n + 1);
      if (view !== "airing" && !tutorialOpenRef.current) navigate("pending");
    }
  }

  useEffect(() => {
    if (view === "stats") setStatsVisited((v) => (v[kind] ? v : { ...v, [kind]: true }));
  }, [view, kind]);

  // Every tab besides Stats fully unmounts on switch (see the render below),
  // which used to reset its scroll to the top — annoying on long lists
  // (Library, Catalog) where switching away and back meant scrolling all the
  // way back down. Remember each tab's own scroll offset (inside its
  // .view-panel, which now owns its own scroll — see the app-shell layout
  // in styles.css) and restore it.
  const scrollPositions = useRef<Partial<Record<View, number>>>({});
  const panelRef = useRef<HTMLDivElement | null>(null);
  // Which way the incoming tab slides in from (see .view-enter in styles.css).
  const [navDir, setNavDir] = useState<"fwd" | "back">("fwd");
  // Sliding pill behind the nav tabs and every .seg control (no per-caller code).
  useEffect(() => installSlidingIndicators(), []);
  // The tab bar can scroll (phone bottom bar at a large font, a narrow desktop window):
  // keep the active tab in sight.
  useEffect(() => {
    document.querySelector(".topbar .tab.active")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [view]);
  useEffect(() => {
    setFresh(true);
    const id = setTimeout(() => setFresh(false), 1200);
    return () => clearTimeout(id);
  }, [view]);
  const sectionTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(sectionTimer.current), []);
  // Section switch inside Catálogo: remember which way it moved so the new
  // content can slide in from that side; cleared once the entrance is over.
  function changeSection(next: CatalogSection) {
    if (next === catalogSection) return;
    clearTimeout(sectionTimer.current);
    setSectionDir(tabDirection(CATALOG_SECTIONS, catalogSection, next));
    setCatalogSection(next);
    sectionTimer.current = setTimeout(() => setSectionDir(null), 500);
  }
  function navigate(next: View) {
    if (panelRef.current) scrollPositions.current[view] = panelRef.current.scrollTop;
    setNavDir(tabDirection(TAB_ORDER, view, next));
    openerRef.current = null;
    clearTimeout(sectionTimer.current);
    setSectionDir(null);
    setSelected(null);
    setMangaId(null);
    setView(next);
  }
  useEffect(() => {
    const target = scrollPositions.current[view];
    if (!target) return;
    // The incoming tab's data (Pending/Library/Catalog...) often fetches and
    // renders after this effect first fires, growing the panel past what it
    // was on the previous paint — a one-shot scroll here would just get
    // overwritten once the real rows land. Keep nudging it back until the
    // panel's height settles, budgeted by wall-clock time rather than a
    // frame count: a Tauri IPC round-trip for a long list can easily take
    // longer than a handful of animation frames.
    const deadline = performance.now() + 5000;
    // Whoever starts scrolling, clicking or typing meanwhile decides where the page is.
    let stopped = false;
    const stop = () => {
      stopped = true;
    };
    const INPUTS = ["wheel", "touchstart", "pointerdown", "keydown"] as const;
    // On capture: the Enter that chose this tab in the quick search is still on its way up.
    INPUTS.forEach((name) => window.addEventListener(name, stop, { passive: true, capture: true }));
    let lastHeight = -1;
    let stableFrames = 0;
    const tick = () => {
      const el = panelRef.current;
      if (!el || stopped) return;
      el.scrollTop = target;
      const h = el.scrollHeight;
      stableFrames = h === lastHeight ? stableFrames + 1 : 0;
      lastHeight = h;
      if (stableFrames < 6 && performance.now() < deadline) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    return () => {
      stop();
      INPUTS.forEach((name) => window.removeEventListener(name, stop, { capture: true }));
    };
  }, [view]);

  // The main site only says where to look first, but its first listing can bring new airing shows
  // and episodes: what is mounted reads again. The user stays in Settings, where the answer is.
  async function onSiteChanged() {
    setStatsVisited((v) => ({ ...v, anime: false }));
    setAiringRefreshSignal((n) => n + 1);
    await onPendingDataChanged();
  }

  // System back (Android) / mouse back (desktop), top first: overlays (each
  // registers its own layer), the series detail, the Descubrir section, then
  // the main view back to Pendientes. At Pendientes with nothing open no
  // history entry is left, so Android's back exits the app.
  useBackLayer(selected !== null, closeSeries);
  useBackLayer(mangaId !== null, () => setMangaId(null));
  useBackLayer(
    view === "catalog" && kind === "anime" && catalogSection !== DEFAULT_CATALOG_SECTION,
    () => changeSection(DEFAULT_CATALOG_SECTION),
    BackLevel.tab
  );
  useBackLayer(
    view !== "pending" && view !== "loading" && view !== "onboarding",
    () => navigate("pending"),
    BackLevel.view
  );

  useEffect(() => {
    function handleKeyDown(e: KeyboardEvent) {
      const target = e.target as HTMLElement | null;
      const tag = target?.tagName?.toUpperCase();
      const targetIsEditable =
        tag === "INPUT" ||
        tag === "TEXTAREA" ||
        tag === "SELECT" ||
        Boolean(target?.isContentEditable);

      const action = shortcutFor({
        key: e.key,
        ctrlKey: e.ctrlKey,
        metaKey: e.metaKey,
        altKey: e.altKey,
        shiftKey: e.shiftKey,
        targetIsEditable,
      });

      if (!action) return;

      switch (action.kind) {
        case "navigate":
          if (view !== "loading" && view !== "onboarding") {
            navigate(action.view);
          }
          break;
        case "refresh":
          if (!refreshing) {
            void doRefresh();
          }
          break;
        case "search":
          if (kind === "anime" && !shouldNavigateToCatalogOnSearch(view, catalogSection)) {
            break;
          }
          e.preventDefault();
          setCatalogSection("explore");
          navigate("catalog");
          requestAnimationFrame(() => {
            requestAnimationFrame(() => {
              const input = document.querySelector<HTMLInputElement>("input[data-shortcut-search]");
              input?.focus();
            });
          });
          break;
        case "quick":
          e.preventDefault();
          if (view !== "loading" && view !== "onboarding" && !tutorialOpenRef.current && !readingRef.current) {
            setShortcutsOpen(false);
            setQuickOpen((prev) => !prev);
          }
          break;
        case "help":
          e.preventDefault();
          setShortcutsOpen((prev) => !prev);
          break;
        case "escape":
          if (shortcutsOpen) {
            e.preventDefault();
            setShortcutsOpen(false);
          } else if (selected) {
            e.preventDefault();
            closeSeries();
          } else if (mangaId !== null) {
            e.preventDefault();
            mangaBack();
          }
          break;
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [view, refreshing, shortcutsOpen, selected, catalogSection, closeSeries, kind, mangaId, mangaBack]);

  // Frameless window: every screen needs *some* draggable strip with the
  // window controls, or the loading/onboarding views (which don't render the
  // main topbar) would leave the user unable to move or close the window.
  const toastAdded = (report: LibraryImportReport) => setToast({ id: Date.now(), message: addedMessage(report, t) });

  const MiniTitleBar = () => isMobile ? null : (
    <div className="titlebar-min" data-tauri-drag-region>
      <WindowControls />
    </div>
  );

  if (view === "loading")
    return (
      <>
        <MiniTitleBar />
        <div className="empty">{t("common.loading")}</div>
      </>
    );

  if (view === "onboarding")
    return (
      <>
        <MiniTitleBar />
        <Onboarding
          onDone={async ({ watching, report }) => {
            if (report) toastAdded(report);
            await refreshBadge();
            // What they are watching fills Pendientes as it is found on the site.
            setView(watching ? "pending" : "airing");
            // A brand-new install never reaches the startup call (hasSource is false first), so
            // without this the catalog would not sync until the next launch.
            // The airing grid is the screen being shown: it needs the covers too.
            const onLinked = async () => {
              setAiringRefreshSignal((n) => n + 1);
              await onPendingDataChanged();
            };
            // The catalogue must be in first: a sync that finds another at it counts as done for 12 h.
            // Then link at once: the maintenance only does it after minutes of paced AniList requests.
            void prepareCatalog()
              .then(linkSeriesToCatalog)
              .then(onLinked)
              .catch((e) => console.error("first link failed", e))
              .then(() => runCatalogMaintenance(MAINTENANCE_STEPS, onLinked));
            // Same once-only rule as the startup path; replayable from Ajustes.
            if (shouldAutoShowTutorial({ seen: readTutorialSeen("anime") })) {
              startTutorial();
            }
          }}
        />
        {/* Onboarding says inline that a scan failed. */}
        <ProgressBar error={refreshError} onDismissError={dismissRefreshError} quietErrors />
      </>
    );

  const preloadCatalogSection = (section: CatalogSection) => {
    if (section === "explore") void loadCatalog();
    else void loadDescubrir();
  };

  const goCatalogSection = (section: CatalogSection) => {
    setCatalogSection(section);
    navigate("catalog");
  };

  const preloadTab = (id: View) => {
    if (id === "library") void loadLibrary();
    else if (id === "catalog") preloadCatalogSection(catalogSection);
    else if (id === "stats") void (kind === "manga" ? loadMangaStats() : loadStats());
    else if (id === "settings") void loadSettings();
  };

  // A plain render helper, not a component: a component type declared in the
  // render body is new every render and would remount the tabs (and the badge,
  // whose pop animation lives on the element).
  const tabIcons: Record<string, React.ReactNode> = {
    pending: (
      <svg className="tab-icon" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <circle cx="12" cy="12" r="10" />
        <polyline points="12 6 12 12 16 14" />
      </svg>
    ),
    airing: (
      <svg className="tab-icon" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <rect x="2" y="7" width="20" height="15" rx="2" ry="2" />
        <polyline points="17 2 12 7 7 2" />
      </svg>
    ),
    library: (
      <svg className="tab-icon" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20" />
        <path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z" />
      </svg>
    ),
    catalog: (
      <svg className="tab-icon" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <circle cx="12" cy="12" r="10" />
        <polygon points="16.24 7.76 14.12 14.12 7.76 16.24 9.88 9.88 16.24 7.76" />
      </svg>
    ),
    stats: (
      <svg className="tab-icon" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <line x1="18" y1="20" x2="18" y2="10" />
        <line x1="12" y1="20" x2="12" y2="4" />
        <line x1="6" y1="20" x2="6" y2="14" />
      </svg>
    ),
    settings: (
      <svg className="tab-icon" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <circle cx="12" cy="12" r="3" />
        <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z" />
      </svg>
    ),
  };

  const refreshWord = t("common.refresh").replace(/^↻\s*/, "");
  const quickActions: QuickAction[] = [
    { id: "pending", label: t("nav.pending"), keys: "1", run: () => navigate("pending") },
    { id: "airing", label: t("nav.airing"), keys: "2", run: () => navigate("airing") },
    { id: "library", label: t("nav.library"), keys: "3", run: () => navigate("library") },
    { id: "catalog", label: t("nav.catalog"), keys: "4", run: () => goCatalogSection("explore") },
    { id: "discover", label: t("nav.discover"), run: () => goCatalogSection("swipe") },
    { id: "starter", label: t("starter.open"), run: openStarter },
    { id: "stats", label: t("nav.stats"), keys: "5", run: () => navigate("stats") },
    { id: "settings", label: t("nav.settings"), keys: "6", run: () => navigate("settings") },
    { id: "refresh", label: refreshWord, keys: "R", run: () => void (refreshing || doRefresh()) },
    {
      id: "theme",
      label: t(theme === "dark" ? "quick.light" : "quick.dark"),
      run: () => setTheme(theme === "dark" ? "light" : "dark"),
    },
    { id: "shortcuts", label: t("quick.shortcuts"), keys: "?", run: () => setShortcutsOpen(true) },
  ];
  const openQuickSeries = (s: Series) => {
    setMangaId(null);
    void openSeries(s, { morph: false });
  };
  const openQuickManga = (id: number) => {
    setSelected(null);
    setMangaId(id);
  };

  const dragProp = isMobile ? undefined : "";
  const KIND_VIEWS: View[] = ["pending", "library", "catalog", "stats"];

  // On a narrow desktop window the long labels give way to the short ones (CSS).
  const tab = (id: View, label: string, short?: string) => (
    <button
      key={id}
      className={`tab ${view === id ? "active" : ""}`}
      data-tour={id}
      onClick={() => navigate(id)}
      onMouseEnter={() => preloadTab(id)}
      onFocus={() => preloadTab(id)}
    >
      {isMobile && tabIcons[id]}
      <span className={`tab-label${short ? " tab-long" : ""}`}>{label}</span>
      {short && <span className="tab-label tab-short">{short}</span>}
      {id === "pending" && pending > 0 && (
        <span className="badge" ref={badgeRef}>
          {/* The bar has no room for more digits in a small window. */}
          {pending > 999 ? "999+" : pending}
        </span>
      )}
    </button>
  );

  const readerToast = <UndoToast toast={readerUndo.toast} duration={UNDO_MS} onClose={readerUndo.close} />;

  return (
    <div className="app-shell">
      {/* Frameless window: the topbar IS the title bar. `data-tauri-drag-region`
          on the bar and the non-interactive areas (brand, spacer) lets the user
          drag the window; double-clicking them maximizes, same as a native bar.
          Interactive children (tabs, buttons) don't carry the attribute, so
          clicks on them never start a drag. */}
      <div className="topbar" data-tauri-drag-region={dragProp} inert={reading !== null}>
        <div className="brand" data-tauri-drag-region={dragProp}>
          <img className="brand-logo" src="/app-icon.png" alt="" width={26} height={26} />
          <span className="brand-name">AnimeOnTrack</span>
        </div>
        <div className="tabs">
          {tab("pending", t("nav.pending"))}
          {tab("airing", t("nav.airing"))}
          {isMobile ? tab("library", t("nav.libraryShort")) : tab("library", t("nav.library"), t("nav.libraryShort"))}
          {tab("catalog", t("nav.catalog"))}
          {isMobile ? tab("stats", t("nav.statsShort")) : tab("stats", t("nav.stats"), t("nav.statsShort"))}
          {tab("settings", isMobile ? t("nav.settingsShort") : t("nav.settings"))}
        </div>
        <div className="spacer" data-tauri-drag-region={dragProp} />
        {!isMobile && (
          <button type="button" className="btn btn-ghost topbar-quick" onClick={() => setQuickOpen(true)} disabled={tutorial !== null} aria-label={t("quick.title")}>
            <span aria-hidden="true">⌕</span>
            <kbd className="shortcuts-key">Ctrl K</kbd>
          </button>
        )}
        {/* Anime or manga applies to these tabs only, and not under an open detail; it sits by
            Refresh, so hiding it moves nothing else. */}
        {KIND_VIEWS.includes(view) && !selected && mangaId === null && !reading && (
          <MediaKindSwitch value={kind} onChange={switchKind} />
        )}
        {/* Where the bar is short of room the words hide and the icon or spinner stays (CSS). */}
        <button
          className="btn btn-primary topbar-refresh"
          onClick={doRefresh}
          disabled={refreshing}
          aria-busy={refreshing}
          aria-label={refreshing ? t("common.refreshing") : refreshWord}
          title={refreshWord}
        >
          <BusyLabel
            busy={refreshing}
            idle={
              <>
                <span aria-hidden="true">↻</span>
                <span className="topbar-word"> {refreshWord}</span>
              </>
            }
            busyText={<span className="topbar-word">{t("common.refreshing")}</span>}
          />
        </button>
        <WindowControls />
      </div>
      <ProgressBar error={refreshError} onDismissError={dismissRefreshError} />

      <div
        className="view-stack"
        data-dir={navDir}
        data-fresh={fresh ? "" : undefined}
        data-sdir={sectionDir ?? undefined}
      >
        {view === "pending" && (
          <div className="view-panel view-enter" ref={panelRef} inert={covered}>
            <ErrorBoundary name="pending" resetKey={kind}>
            {kind === "manga" ? (
              <MangaPendingList
                version={mangaVersion}
                onOpen={openManga}
                onRead={readManga}
                onSearch={() => navigate("catalog")}
                onChanged={mangaChanged}
              />
            ) : (
            <Pending
              onOpenSeries={openSeries}
              onChanged={onPendingDataChanged}
              onCount={onPendingCount}
              refreshSignal={pendingRefreshSignal}
              onGoDiscover={() => goCatalogSection("swipe")}
              onAddSeen={openStarter}
            />
            )}
            </ErrorBoundary>
          </div>
        )}
        {view === "airing" && (
          <div className="view-panel view-enter" ref={panelRef} inert={covered}>
            <ErrorBoundary name="airing">
            <AiringGrid
              onOpenSeries={openSeries}
              refreshSignal={airingRefreshSignal}
              onChanged={onPendingDataChanged}
              onGoPending={() => navigate("pending")}
            />
            </ErrorBoundary>
          </div>
        )}
        {view === "library" && (
          <div className="view-panel view-enter" ref={panelRef} inert={covered}>
            <ErrorBoundary name="library" resetKey={kind}>
            {kind === "manga" ? (
              <MangaLibraryView
                version={mangaVersion}
                onOpen={openManga}
                onRead={readManga}
                onSearch={() => navigate("catalog")}
                onChanged={mangaChanged}
              />
            ) : (
              <Suspense fallback={<ViewSkeleton label={t("common.loading")} />}>
                <Library
                  refreshSignal={airingRefreshSignal}
                  onOpenSeries={openSeries}
                  onGoToListas={() => goCatalogSection("listas")}
                  onGoAiring={() => navigate("airing")}
                  onAddSeen={openStarter}
                />
              </Suspense>
            )}
            </ErrorBoundary>
          </div>
        )}
        {view === "catalog" && (
          <div className="view-panel view-enter" ref={panelRef} inert={covered}>
            <ErrorBoundary name="catalog" resetKey={kind}>
            {kind === "manga" ? (
              <MangaCatalogView version={mangaVersion} onOpen={openManga} onChanged={mangaChanged} />
            ) : (
            <Suspense fallback={<ViewSkeleton label={t("common.loading")} />}>
              {(() => {
                const headExtra = (
                  <CatalogSectionSwitch
                    value={catalogSection}
                    onChange={changeSection}
                    onHover={preloadCatalogSection}
                  />
                );
                return catalogSection === "explore" ? (
                  <Catalog onChanged={onPendingDataChanged} headExtra={headExtra} />
                ) : (
                  <Descubrir
                    onOpenSeries={openSeries}
                    subView={discoverSubViewFor(catalogSection)}
                    onSwitchToSwipe={() => changeSection("swipe")}
                    headExtra={headExtra}
                  />
                );
              })()}
            </Suspense>
            )}
            </ErrorBoundary>
          </div>
        )}
        {statsVisited.manga && (
          <div className="view-panel view-enter" hidden={view !== "stats" || kind !== "manga"} inert={covered}>
            <ErrorBoundary name="manga-stats">
            <Suspense fallback={<ViewSkeleton label={t("common.loading")} />}>
              <MangaStatsView
                active={view === "stats" && kind === "manga" && mangaId === null && !reading}
                version={mangaVersion}
                onOpen={setMangaId}
              />
            </Suspense>
            </ErrorBoundary>
          </div>
        )}
        {statsVisited.anime && (
          <div className="view-panel view-enter" hidden={view !== "stats" || kind !== "anime"} inert={covered}>
            <ErrorBoundary name="stats">
            <Suspense fallback={<ViewSkeleton label={t("common.loading")} />}>
              <Stats
                // Covered by the detail: stop rendering and ignore Escape/back.
                active={view === "stats" && !selected && kind === "anime"}
                onOpenSeries={openSeriesById}
              />
            </Suspense>
            </ErrorBoundary>
          </div>
        )}
        {view === "settings" && (
          <div className="view-panel view-enter" ref={panelRef} inert={covered}>
            <ErrorBoundary name="settings">
            <Suspense fallback={<ViewSkeleton label={t("common.loading")} />}>
              <Settings onSiteChanged={onSiteChanged} onReplayTutorial={startTutorial} onAddSeen={openStarter} />
            </Suspense>
            </ErrorBoundary>
          </div>
        )}

        {mangaId !== null && (
          <div className="view-panel view-enter" inert={selected !== null || reading !== null}>
            {mangaTrail.map((_, i) => (
              <MangaBackStep key={i} onBack={mangaBack} />
            ))}
            <ErrorBoundary name="manga-detail" resetKey={mangaId} onBack={() => setMangaId(null)}>
            <MangaDetail
              key={mangaId}
              anilistId={mangaId}
              version={mangaVersion}
              onBack={mangaBack}
              onOpenManga={openRelatedManga}
              onRead={readManga}
              onChanged={mangaChanged}
            />
            </ErrorBoundary>
          </div>
        )}

        {selected && (
          <div className="view-panel">
            <ErrorBoundary name="series-detail" resetKey={selected.id} onBack={closeSeries}>
            {/* The detail overlay sits on top of whichever tab is showing —
                including Pendientes, whose list it can invalidate by marking
                episodes seen. `onPendingDataChanged` reloads that list
                underneath, so closing the overlay reveals the real state
                instead of the rows it just cleared, and the library and the
                season grid with them. */}
            <Suspense fallback={<ViewSkeleton label={t("common.loading")} />}>
              <DetailView
                series={selected}
                onBack={closeSeries}
                onChanged={onQuickChanged}
                onOpenSeries={openSeries}
              />
            </Suspense>
            </ErrorBoundary>
          </div>
        )}
      </div>
      {quickUsed.current && (
        <Suspense fallback={null}>
          <QuickSearch
            open={quickOpen}
            kind={kind}
            actions={quickActions}
            onClose={closeQuick}
            onOpenSeries={openQuickSeries}
            onOpenManga={openQuickManga}
            onChanged={onQuickChanged}
          />
        </Suspense>
      )}
      {starterOpen && (
        <Suspense fallback={null}>
          <StarterOverlay
            onClose={closeStarter}
            onAdded={(report) => {
              toastAdded(report);
              void onQuickChanged();
            }}
          />
        </Suspense>
      )}
      <UndoToast toast={toast} onClose={() => setToast(null)} />
      {!reading && readerToast}
      <ShortcutsOverlay open={shortcutsOpen} onClose={() => setShortcutsOpen(false)} />
      <UpdateBanner />
      <FinishedPrompt onChanged={onQuickChanged} />
      <FinishedShow onOpenSeries={openQuickSeries} onChanged={onQuickChanged} />
      <LaunchHost />
      {reading && (
        <ErrorBoundary name="manga-reader" fixed onBack={closeReader} backLabel={t("common.close")} resetKey={`${reading.manga.anilist_id}:${reading.number}`}>
          {mangaFormat(reading.manga.country, reading.manga.format) === "novel" ? (
            <Suspense fallback={null}>
              <NovelReader manga={reading.manga} number={reading.number} onClose={closeReader} onChanged={mangaChanged} onMarked={onReaderMark} overlay={readerToast} version={mangaVersion} />
            </Suspense>
          ) : (
            <MangaReader manga={reading.manga} number={reading.number} onClose={closeReader} onChanged={mangaChanged} onMarked={onReaderMark} overlay={readerToast} />
          )}
        </ErrorBoundary>
      )}
      {tutorial && (
        <Tutorial
          key={tutorial.tour}
          tour={tutorial.tour}
          from={tutorial.from}
          view={view}
          media={kind}
          openId={tutorial.tour === "manga" ? mangaId : (selected?.id ?? null)}
          reading={reading !== null}
          onClose={() => closeTutorial()}
          onShowTab={showTourTab}
          onOpen={tutorial.tour === "manga" ? setMangaId : openSeriesById}
          onCloseReader={closeReader}
          onOther={() => closeTutorial({ tour: "manga", from: 1 })}
        />
      )}
    </div>
  );
}
