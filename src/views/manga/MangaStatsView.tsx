import { lazy, memo, useCallback, useMemo } from "react";
import { fillMangaFacts, mangaScoreStats, mangaStats, type MangaStats } from "../../api";
import { ScoreStatsCard } from "../../components/ScoreStatsCard";
import { useT } from "../../i18n";
import { useFormatNumber } from "../../lib/formatNumber";
import { amountRead, kindLabel } from "../../lib/mangaStats";
import { StatsRings } from "../StatsRings";
import { StatsShell, loadStatsGraph, stillHidden } from "../stats/StatsShell";
import { MangaInsights } from "./MangaInsights";

const StatsGraph = lazy(() => loadStatsGraph().then((m) => ({ default: m.StatsGraph })));

/** Estadísticas in manga mode: the anime page, fed by `Db::manga_stats`. */
export const MangaStatsView = memo(function MangaStatsView({
  active,
  version,
  onOpen,
}: {
  active: boolean;
  version?: number;
  /** Opens a title by its AniList id. */
  onOpen: (anilistId: number) => void;
}) {
  const t = useT();
  return (
    <StatsShell
      active={active}
      load={mangaStats}
      reloadKey={version}
      fill={fillMangaFacts}
      fillLabels={{ idle: t("mangaStats.fill"), busy: t("stats.backfilling") }}
      summary={(s) => (
        <>
          <MangaInsights stats={s} />
          <ScoreStatsCard title={t("score.stats.titleManga")} fetchStats={mangaScoreStats} reloadKey={s} />
        </>
      )}
      graph={(s, visible) => <MangaGraph titles={s.graph} active={visible} onOpen={onOpen} />}
      genres={(s) => (
        <StatsRings
          medium="manga"
          genres={s.genres}
          tags={s.tags}
          types={s.kinds.map((k) => ({ kind: t(kindLabel(k.kind)), count: k.count }))}
        />
      )}
    />
  );
}, stillHidden);

function MangaGraph({
  titles,
  active,
  onOpen,
}: {
  titles: MangaStats["graph"];
  active: boolean;
  onOpen: (anilistId: number) => void;
}) {
  const t = useT();
  const n = useFormatNumber();
  const byId = useMemo(() => new Map(titles.map((x) => [x.id, x])), [titles]);
  const read = useMemo(() => new Map(titles.map((x) => [x.id, x.chapters + x.volumes])), [titles]);
  const amountOf = useCallback(
    (ids: number[]) => {
      const { chapters, volumes } = amountRead(ids.flatMap((id) => byId.get(id) ?? []));
      const parts = [t("mangaStats.chapters", { count: n(chapters) }), t("mangaStats.volumes", { count: n(volumes) })];
      if (volumes === 0) return parts[0];
      return chapters === 0 ? parts[1] : t("mangaStats.and", { a: parts[0], b: parts[1] });
    },
    [byId, t, n]
  );
  return (
    <StatsGraph
      seriesList={titles}
      active={active}
      onOpenSeries={onOpen}
      watchedEpisodes={read}
      medium="manga"
      amountOf={amountOf}
    />
  );
}
