import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useLang, useT } from "../i18n";
import type { WatchInsights, WatchSummary, DustyEntry, BingeRecord, HourCount, PopularityBias } from "../types";
import { useFormatNumber, useFormatDecimal } from "../lib/formatNumber";
import {
  getActivityYears,
  getAvgCompletionDays,
  getBingeRecord,
  getDustyWatchlist,
  getHourlyDistribution,
  getYearlyActivity,
} from "../api";
import { formatMinutes } from "./stats/formatMinutes";
import { InsightsLayout, axisDay, type InsightsModel } from "./stats/InsightsLayout";

const HEATMAP = { years: getActivityYears, activity: getYearlyActivity };

// `includesCatalogEstimate`: the minutes already add the "Ya lo vi" remainder, which is
// an estimate by nature, so the figure is approximate even when every real mark has an exact duration.
export function formatTimeWatched(
  t: ReturnType<typeof useT>,
  minutes: number,
  estimatedMinutesShare: number,
  includesCatalogEstimate = false
): string {
  const formatted = formatMinutes(t, minutes);
  return estimatedMinutesShare > 0 || includesCatalogEstimate ? `≈ ${formatted}` : formatted;
}

export function formatTimeWatchedHelp(t: ReturnType<typeof useT>, estimatedMinutesShare: number, n: (v: number) => string): string {
  return estimatedMinutesShare > 0
    ? t("stats.timeWatchedHelp", {
        pct: Math.round(estimatedMinutesShare * 100) < 1 ? "< 1" : n(Math.round(estimatedMinutesShare * 100)),
      })
    : t("stats.timeWatchedExact");
}

export function formatEpisodesWatchedNote(
  t: ReturnType<typeof useT>,
  external: number,
  n: (v: number) => string
): string | null {
  return external > 0 ? t("stats.episodesWatchedHelp", { external: n(external) }) : null;
}

export function formatPopularityPercentile(
  t: ReturnType<typeof useT>,
  percentile: number | null,
  n: (v: number) => string,
  fd: (v: number) => string
): string {
  if (percentile === null) return "—";
  const pctStr = percentile % 1 === 0 ? n(percentile) : fd(percentile);
  return t("stats.popularityPercentile", { pct: pctStr });
}

export function StatsInsights({
  insights,
  summary,
  popularityBias,
  scores,
}: {
  scores: ReactNode;
  insights: WatchInsights;
  summary: WatchSummary;
  popularityBias: PopularityBias | null;
}) {
  const t = useT();
  const n = useFormatNumber();
  const fd = useFormatDecimal();
  const { lang } = useLang();
  const [dusty, setDusty] = useState<DustyEntry[]>([]);
  const [bingeRecord, setBingeRecord] = useState<BingeRecord | null>(null);
  const [hourlyDist, setHourlyDist] = useState<HourCount[] | null>(null);
  const [avgDays, setAvgDays] = useState<number | null>(null);

  // One coordinated fetch, repeated with every load of the page (`insights` is a new object
  // each time): the page stays mounted, so a mount-only fetch would show old habits for ever.
  useEffect(() => {
    let mounted = true;
    Promise.all([
      getDustyWatchlist().catch(() => [] as DustyEntry[]),
      getBingeRecord().catch(() => ({ day: null, count: 0, top_series: [] } as BingeRecord)),
      getHourlyDistribution().catch(() => [] as HourCount[]),
      getAvgCompletionDays().catch(() => null),
    ]).then(([d, b, h, a]) => {
      if (!mounted) return;
      setDusty(d);
      setBingeRecord(b);
      setHourlyDist(h);
      setAvgDays(a);
    });
    return () => {
      mounted = false;
    };
  }, [insights]);

  const model = useMemo((): InsightsModel => {
    // Totals count what the user marked "Ya lo vi" too: the backend already merges the two with
    // `max()` per franchise, so `external` is only the remainder and nothing is counted twice.
    const totalMinutes = insights.estimated_minutes_tracked + insights.estimated_minutes_external;
    // Same base on both sides: real marks plus the "Ya vistas" estimate,
    // over a denominator that includes those titles (see get_watch_summary).
    const credited = summary.episodes_watched + summary.episodes_watched_external;
    const completion =
      summary.episodes_total > 0 ? Math.min(100, Math.round((credited / summary.episodes_total) * 100)) : 0;
    const withoutData = summary.titles_without_episode_data ?? 0;
    const backlogEpisodes = insights.backlog_episodes ?? 0;
    const backlogMinutes = insights.backlog_minutes ?? 0;
    const percentile = popularityBias?.percentile ?? null;

    return {
      loadKey: insights,
      heatmap: HEATMAP,
      hero: [
        {
          label: t("stats.episodesWatched"),
          value: n(credited),
          note: formatEpisodesWatchedNote(t, summary.episodes_watched_external, n),
        },
        {
          label: t("stats.timeWatched"),
          value: formatTimeWatched(t, totalMinutes, insights.estimated_minutes_share, insights.estimated_minutes_external > 0),
          note:
            formatTimeWatchedHelp(t, insights.estimated_minutes_share, n) +
            (insights.estimated_minutes_external > 0
              ? ` · ${t("stats.timeWatchedExternal", { time: formatMinutes(t, insights.estimated_minutes_external) })}`
              : ""),
        },
        {
          label: t("stats.completion"),
          value: `${completion}%`,
          progress: completion,
          note: `${n(credited)} / ${n(summary.episodes_total)}`,
        },
        { label: t("stats.distinctAnime"), value: n(summary.distinct_anime), note: t("stats.distinctAnimeHelp") },
      ],
      caveat:
        withoutData > 0
          ? t(withoutData === 1 ? "stats.titlesWithoutEpisodeDataOne" : "stats.titlesWithoutEpisodeData", {
              n: n(withoutData),
            })
          : null,
      marksByDay: insights.marks_by_day,
      marksSince: insights.marks_tracked_since,
      ledgers: [
        {
          id: "stats-ledger-title",
          title: t("stats.librarySection"),
          figures: [
            { label: t("stats.followedSeries"), value: n(summary.airing_followed) },
            {
              label: t("stats.backlogPending"),
              value: n(summary.pending_to_watch),
              note: t("stats.backlogPendingHelp"),
            },
            { label: t("stats.wishlist"), value: n(summary.backlog_want), note: t("stats.wishlistHelp") },
            {
              label: t("stats.backlog"),
              value:
                backlogEpisodes > 0 || backlogMinutes > 0 ? formatMinutes(t, backlogMinutes) : t("stats.backlogEmpty"),
              note:
                backlogEpisodes > 0
                  ? t(backlogEpisodes === 1 ? "stats.backlogEpisodesOne" : "stats.backlogEpisodes", {
                      n: n(backlogEpisodes),
                    })
                  : undefined,
            },
          ],
        },
      ],
      top: {
        title: t("stats.topSeries"),
        data: insights.top_series.map((s) => ({ name: s.title, count: s.count })),
        empty: t("stats.topSeriesEmpty"),
      },
      rankings: [
        {
          title: t("stats.topStudios"),
          data: (insights.top_studios ?? []).map((s) => ({ name: s.title, count: s.count })),
          empty: t("stats.topStudiosEmpty"),
        },
        {
          title: t("stats.eraDistribution"),
          data: (insights.era_distribution ?? []).map((e) => ({
            name: t("stats.eraDecade", { decade: e.decade }),
            count: e.count,
          })),
          empty: t("stats.eraEmpty"),
        },
      ],
      categories: [
        {
          title: t("stats.funnelHeading"),
          data: [
            { name: t("stats.funnelFollowed"), count: insights.followed_airing + insights.followed_finished },
            { name: t("stats.funnelWant"), count: insights.want },
            { name: t("stats.funnelDiscarded"), count: insights.discarded },
            { name: t("stats.funnelWatched"), count: insights.watched_externally },
          ],
          empty: t("stats.funnelEmpty"),
        },
        {
          title: t("stats.airingVsFinished"),
          data: [
            { name: t("stats.airing"), count: insights.followed_airing },
            { name: t("stats.finished"), count: insights.followed_finished },
          ],
          empty: t("stats.ringsEmpty"),
        },
      ],
      milestones: [
        {
          label: t("stats.bingeRecord"),
          value:
            bingeRecord && bingeRecord.day
              ? t("stats.bingeRecordValue", { count: n(bingeRecord.count), day: axisDay(bingeRecord.day, lang) })
              : t("stats.bingeRecordEmpty"),
          note: bingeRecord?.top_series?.length
            ? t("stats.bingeSeries", { series: bingeRecord.top_series.join(", ") })
            : undefined,
        },
        {
          label: t("stats.completionSpeed"),
          value: avgDays !== null ? t("stats.completionSpeedValue", { days: fd(avgDays) }) : t("stats.completionSpeedEmpty"),
        },
        { label: t("stats.avgEpisodes"), value: fd(insights.avg_episodes_per_series) },
      ],
      hours: hourlyDist,
      popularity: popularityBias && {
        value: formatPopularityPercentile(t, percentile, n, fd),
        percent: percentile !== null ? Math.min(100, Math.max(0, percentile)) : 0,
        label: t("stats.popularityBiasLabel"),
        help: t("stats.popularityBiasHelp"),
      },
      dusty,
    };
  }, [insights, summary, popularityBias, dusty, bingeRecord, hourlyDist, avgDays, t, n, fd, lang]);

  return <InsightsLayout model={model} medium="anime" scores={scores} />;
}
