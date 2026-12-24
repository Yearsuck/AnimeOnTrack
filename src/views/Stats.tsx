import { lazy, memo, useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  getGenreCards,
  getTagCards,
  getTypeStats,
  getWatchSummary,
  getWatchInsights,
  getPopularityBias,
  getStatsGraph,
  backfillGenres,
  listLibrary,
  animeScoreStats,
} from "../api";
import { useT } from "../i18n";
import type { LibraryItem, SeriesGraphNode } from "../types";
import { StatsRings } from "./StatsRings";
import { StatsInsights } from "./StatsInsights";
import { ScoreStatsCard } from "../components/ScoreStatsCard";
import { StatsShell, loadStatsGraph, stillHidden } from "./stats/StatsShell";

const StatsGraph = lazy(() => loadStatsGraph().then((m) => ({ default: m.StatsGraph })));

async function loadAnimeStats() {
  const [summary, insights, popularityBias, genres, tags, types, graph, library] = await Promise.all([
    getWatchSummary(),
    getWatchInsights(),
    getPopularityBias(),
    getGenreCards(),
    getTagCards(),
    getTypeStats(),
    getStatsGraph(),
    listLibrary().catch(() => [] as LibraryItem[]),
  ]);
  return { summary, insights, popularityBias, genres, tags, types, graph, library };
}

export const Stats = memo(function Stats({
  active,
  onOpenSeries,
}: {
  active: boolean;
  onOpenSeries?: (seriesId: number) => void;
}) {
  const t = useT();
  // A scan that ends while Estadísticas is visible (the same `refresh-progress` event the
  // progress bar listens to): the one change a return to the tab would not catch.
  const [scans, setScans] = useState(0);
  useEffect(() => {
    const un = listen<{ done?: boolean }>("refresh-progress", (e) => {
      if (e.payload.done === true) setScans((n) => n + 1);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  return (
    <StatsShell
      active={active}
      load={loadAnimeStats}
      reloadKey={scans}
      fill={backfillGenres}
      fillLabels={{ idle: t("stats.backfillButton"), busy: t("stats.backfilling") }}
      summary={(d) => (
        <>
          <StatsInsights insights={d.insights} summary={d.summary} popularityBias={d.popularityBias} />
          <ScoreStatsCard title={t("score.stats.titleAnime")} fetchStats={animeScoreStats} reloadKey={active} />
        </>
      )}
      graph={(d, visible) => (
        <AnimeGraph series={d.graph} library={d.library} active={visible} onOpenSeries={onOpenSeries} />
      )}
      genres={(d) => <StatsRings genres={d.genres} tags={d.tags} types={d.types} />}
    />
  );
}, stillHidden);

function AnimeGraph({
  series,
  library,
  active,
  onOpenSeries,
}: {
  series: SeriesGraphNode[];
  library: LibraryItem[];
  active: boolean;
  onOpenSeries?: (seriesId: number) => void;
}) {
  const watched = useMemo(
    () =>
      new Map(
        library.map((item) => [
          item.series.id,
          item.seen_episodes > 0
            ? item.seen_episodes
            : item.watched_externally
            ? Math.max(item.total_episodes, 0)
            : 0,
        ])
      ),
    [library]
  );
  return <StatsGraph seriesList={series} active={active} onOpenSeries={onOpenSeries} watchedEpisodes={watched} />;
}

export default Stats;
