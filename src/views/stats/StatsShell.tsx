import { Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import { BusyLabel } from "../../components/BusyLabel";
import { ViewSkeleton } from "../../components/ViewSkeleton";
import { useT } from "../../i18n";
import { BackLevel, useBackLayer } from "../../lib/backStack";
import { isMobile } from "../../lib/platform";
import { RecapBanner } from "./RecapBanner";
import "../../styles/stats.css";

export type StatsTab = "resumen" | "grafo" | "generos";

/** The graph chunk (three.js) is only wanted by one tab: fetched on the way to it. */
export const loadStatsGraph = () => import("../StatsGraph");

/** For `memo` on a statistics page: both stay mounted once visited, and a hidden one has no reason
 *  to render again with every change of the app. It catches up when it is shown. */
export function stillHidden(before: { active: boolean }, now: { active: boolean }): boolean {
  return !before.active && !now.active;
}

/**
 * The frame of a statistics page (anime and manga): title, sub-tabs, loading and error
 * states, and when to load. The page stays mounted once visited so the 3D graph keeps
 * its state; a graph is only built the first time its tab is opened.
 */
export function StatsShell<T>({
  active,
  load: fetchData,
  reloadKey,
  fill,
  fillLabels,
  summary,
  graph,
  genres,
}: {
  active: boolean;
  load: () => Promise<T>;
  /** Changes when the data changed under a visible page (a scan or refresh ended). */
  reloadKey?: unknown;
  /** The head button: fetch from AniList what the cards and the graph lack. */
  fill: () => Promise<unknown>;
  fillLabels: { idle: string; busy: string };
  summary: (data: T) => ReactNode;
  graph: (data: T, active: boolean) => ReactNode;
  genres: (data: T) => ReactNode;
}) {
  const t = useT();
  const [data, setData] = useState<T | null>(null);
  const [view, setView] = useState<StatsTab>("resumen");
  const [graphOpened, setGraphOpened] = useState(false);
  const [filling, setFilling] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // System back returns to the first sub-tab before leaving Stats (only while
  // Stats is the visible tab: it stays mounted, hidden, once visited).
  useBackLayer(active && view !== "resumen", () => setView("resumen"), BackLevel.tab);

  // Id of the newest load: several triggers can overlap, and only the last one started counts.
  const loadSeq = useRef(0);

  // Never throws: a failure is shown with a retry, and what was loaded stays on screen.
  async function load() {
    const seq = ++loadSeq.current;
    try {
      const next = await fetchData();
      if (seq !== loadSeq.current) return;
      setData(next);
      setError(null);
    } catch (e) {
      if (seq === loadSeq.current) setError(String(e));
    }
  }

  // Loads on mount, on every return to the page (follow, seen and reclassify changes made
  // elsewhere emit no event) and when the data changes while it is visible. A hidden page
  // waits: its next activation loads anyway.
  useEffect(() => {
    if (active || !data) void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, reloadKey]);

  const open = (tab: StatsTab) => {
    if (tab === "grafo") setGraphOpened(true);
    setView(tab);
  };

  async function runFill() {
    setFilling(true);
    try {
      await fill();
      await load();
    } catch (e) {
      setError(String(e));
    } finally {
      setFilling(false);
    }
  }

  const tabs: { id: StatsTab; label: string }[] = [
    { id: "resumen", label: t("stats.insightsHeading") },
    { id: "grafo", label: t("stats.tabGraph") },
    { id: "generos", label: t("stats.byGenre") },
  ];
  const preloadGraph = () => void loadStatsGraph().catch(() => undefined);

  // Desktop: in the page head. Phone: sticky below the app bar, clear of the bottom nav.
  const subTabs = (
    <div className={isMobile ? "tabs stats-subtabs" : "tabs"} role="tablist">
      {tabs.map(({ id, label }) => (
        <button
          key={id}
          type="button"
          role="tab"
          aria-selected={view === id}
          className={`tab ${view === id ? "active" : ""}`}
          onClick={() => open(id)}
          onPointerEnter={id === "grafo" ? preloadGraph : undefined}
          onFocus={id === "grafo" ? preloadGraph : undefined}
        >
          {label}
        </button>
      ))}
    </div>
  );
  const panel = (id: StatsTab) => (view === id ? "tab-panel" : "tab-panel hidden");

  return (
    <div className="page stats-page">
      <div className="page-head">
        <h2 className="page-title">{t("nav.stats")}</h2>
        {!isMobile && subTabs}
        <div className="spacer" />
        <button className="btn btn-ghost" onClick={runFill} disabled={filling} aria-busy={filling}>
          <BusyLabel busy={filling} idle={fillLabels.idle} busyText={fillLabels.busy} />
        </button>
      </div>

      {isMobile && <div className="stats-subtabs-sticky">{subTabs}</div>}

      {error && (
        <div className="notice notice-danger" role="alert">
          <p>{t("stats.loadError", { msg: error })}</p>
          <button className="btn" onClick={load}>
            {t("stats.retry")}
          </button>
        </div>
      )}

      {data === null && !error && (
        <div className="stats-hero stats-hero-skeleton" role="status" aria-label={t("stats.loading")}>
          <div className="hero-figs">
            {[0, 1, 2, 3].map((i) => (
              <div className={i === 0 ? "hero-fig hero-fig-lead" : "hero-fig"} key={i}>
                <div className="skeleton skeleton-hero-label" />
                <div className="skeleton skeleton-hero-val" />
                <div className="skeleton skeleton-hero-sub" />
              </div>
            ))}
          </div>
          <div className="hero-activity">
            <div className="skeleton skeleton-hero-heatmap" />
          </div>
        </div>
      )}

      {data !== null && view === "resumen" && <RecapBanner active={active} />}
      {data !== null && (
        <>
          <div className={panel("resumen")}>{summary(data)}</div>
          <div className={panel("grafo")}>
            {graphOpened && (
              <Suspense fallback={<ViewSkeleton label={t("stats.loading")} />}>
                <div className="series-block">{graph(data, active && view === "grafo")}</div>
              </Suspense>
            )}
          </div>
          <div className={panel("generos")}>{genres(data)}</div>
        </>
      )}
    </div>
  );
}
