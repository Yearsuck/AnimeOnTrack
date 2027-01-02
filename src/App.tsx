import { Suspense, lazy, useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { BackLevel, useBackLayer } from "./lib/backStack";
import { UndoToast, type ToastContent } from "./components/UndoToast";
import { UNDO_MS } from "./components/useMarkUndo";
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
import { MiniTitleBar } from "./app/MiniTitleBar";
import { tabIcons } from "./app/tabIcons";
import { useCatalogSection } from "./app/useCatalogSection";
import { useMangaPages } from "./app/useMangaPages";
import { useMangaReading } from "./app/useMangaReading";
import { usePendingBadge } from "./app/usePendingBadge";
import { useScrollMemory } from "./app/useScrollMemory";
import { loadSeriesDetail, useSeriesDetail } from "./app/useSeriesDetail";
import { CatalogSectionSwitch } from "./views/CatalogSectionSwitch";
import {
  DEFAULT_CATALOG_SECTION,
  discoverSubViewFor,
  type CatalogSection,
} from "./lib/catalogSection";
import { installSlidingIndicators, tabDirection } from "./lib/slidingIndicator";
import { shortcutFor, shouldNavigateToCatalogOnSearch, shortcutsReady } from "./lib/shortcuts";
import {
  hasSource,
  prepareCatalog,
  refresh,
  rescanAiring,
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
import type { LibraryImportReport } from "./api";
import { useReturnFocus } from "./lib/useReturnFocus";
import { stillThere, type Place } from "./lib/refreshReturn";
import { addedMessage } from "./lib/starter";
import { MediaKindSwitch, readKind, writeKind, type MediaKind } from "./views/manga/MediaKindSwitch";
import { MangaDetail } from "./views/manga/MangaDetail";
import { MangaPendingList } from "./views/manga/MangaPending";
import { MangaLibraryView } from "./views/manga/MangaLibraryView";
import { MangaCatalogView } from "./views/manga/MangaCatalogView";
import { MangaReader } from "./views/manga/MangaReader";
import { mangaFormat } from "./lib/mangaFormat";
import { Icon } from "./components/Icon";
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
  const { selected, setSelected, selectedRef, DetailView, openSeries, closeSeries, forgetOpener } = useSeriesDetail();
  // Short window after a tab switch / first load in which grids stagger their
  // first cards in (CSS: [data-fresh]).
  const [fresh, setFresh] = useState(true);
  const [refreshing, setRefreshing] = useState(false);
  useIdlePreload(IDLE_VIEW_PRELOADERS, refreshing);
  const [refreshError, setRefreshError] = useState(false);
  const dismissRefreshError = useCallback(() => setRefreshError(false), []);
  const [airingRefreshSignal, setAiringRefreshSignal] = useState(0);
  // Only the ones that end with the user still on a page, unlike the signal above.
  const [refreshesEnded, setRefreshesEnded] = useState(0);
  // Estadísticas mounts the three.js/d3-force graph, which is expensive to
  // build and re-layout — see docs/superpowers/specs/2026-07-10-stats-graph-cache-design.md.
  // Once visited it stays mounted (hidden via CSS, not unmounted) so
  // switching tabs and back doesn't rebuild the renderer or re-scramble the
  // layout. Lazy: only mounts on first visit, not eagerly at app start.
  // Anime and manga have their own page, each mounted from its own first visit.
  const [statsVisited, setStatsVisited] = useState<Record<MediaKind, boolean>>({ anime: false, manga: false });
  const { catalogSection, setCatalogSection, sectionDir, changeSection, clearSectionDir } = useCatalogSection();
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
  const { mangaId, mangaIdRef, mangaTrail, setMangaId, openRelatedManga, openManga, mangaBack } = useMangaPages();
  const { reading, readingRef, mangaVersion, mangaChanged, readManga, readerUndo, onReaderMark, closeReader } =
    useMangaReading();
  // The screen under a title page or the reader is still there, but neither Tab nor a screen reader
  // may reach its buttons.
  const covered = selected !== null || mangaId !== null || reading !== null;
  useReturnFocus(covered);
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
  const kindRef = useRef(kind);
  kindRef.current = kind;
  const quickOpenRef = useRef(quickOpen);
  quickOpenRef.current = quickOpen;
  const elsewhereRef = useRef({ section: catalogSection, starter: starterOpen });
  elsewhereRef.current = { section: catalogSection, starter: starterOpen };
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

  const { pending, badgeRef, pendingRefreshSignal, refreshBadge, onPendingCount, onPendingDataChanged } =
    usePendingBadge(kind, mangaVersion);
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

  function currentPlace(): Place {
    return {
      view: viewRef.current,
      section: elsewhereRef.current.section,
      kind: kindRef.current,
      detail: selectedRef.current?.id ?? null,
      manga: mangaIdRef.current,
      reading: readingRef.current,
      overlay: quickOpenRef.current || elsewhereRef.current.starter,
    };
  }

  async function doRefresh() {
    const pressed = currentPlace();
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
      // Pendientes is offered only to who is still waiting where they asked for it. Anyone else
      // stays put, and what they are looking at reads again.
      // On the airing tab, bump the signal once more after refresh() so the
      // grid picks up covers that were downloaded during this refresh cycle
      // (the pre-refresh bump above only gets the airing-listing update;
      // covers are written during refresh(), which runs after that).
      if (view !== "airing" && !tutorialOpenRef.current && stillThere(pressed, currentPlace())) {
        navigateRef.current("pending");
      } else {
        setAiringRefreshSignal((n) => n + 1);
        setRefreshesEnded((n) => n + 1);
      }
    }
  }

  useEffect(() => {
    if (view === "stats") setStatsVisited((v) => (v[kind] ? v : { ...v, [kind]: true }));
  }, [view, kind]);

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
  function navigate(next: View) {
    rememberScroll();
    setNavDir(tabDirection(TAB_ORDER, view, next));
    forgetOpener();
    clearSectionDir();
    setSelected(null);
    setMangaId(null);
    setView(next);
  }
  const { panelRef, rememberScroll } = useScrollMemory(view);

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
      if (!shortcutsReady(view, readingRef.current)) {
        // Ctrl K stays ours: the webview has its own use for it.
        if (action.kind === "quick") e.preventDefault();
        // The readers keep their own Escape; this one comes from a screen still loading or failed.
        if (action.kind === "escape" && readingRef.current) {
          e.preventDefault();
          closeReader();
        }
        return;
      }

      switch (action.kind) {
        case "navigate":
          navigate(action.view);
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
          if (!tutorialOpenRef.current) {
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
  }, [view, refreshing, shortcutsOpen, selected, catalogSection, closeSeries, kind, mangaId, mangaBack, closeReader]);

  const toastAdded = (report: LibraryImportReport) => setToast({ id: Date.now(), message: addedMessage(report, t) });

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


  const refreshWord = t("common.refresh");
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

  // A plain render helper, not a component: a component type declared in the
  // render body is new every render and would remount the tabs (and the badge,
  // whose pop animation lives on the element).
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
            <Icon name="search" />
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
                <Icon name="refresh" />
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
              onChanged={refreshBadge}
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
                refreshSignal={refreshesEnded}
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
