import { useMemo, type ReactNode } from "react";
import { mangaActivityYears, mangaYearlyActivity, type MangaStats } from "../../api";
import { useLang, useT } from "../../i18n";
import { useFormatDecimal, useFormatNumber } from "../../lib/formatNumber";
import { popularityPercent } from "../../lib/mangaStats";
import { formatMinutes } from "../stats/formatMinutes";
import { InsightsLayout, axisDay, type InsightsModel } from "../stats/InsightsLayout";

const HEATMAP = { years: mangaActivityYears, activity: mangaYearlyActivity };
const STATUSES = ["reading", "planned", "completed", "paused", "dropped"] as const;

/** The manga data in the shape of the shared summary tab. */
export function MangaInsights({ stats: s, scores }: { stats: MangaStats; scores: ReactNode }) {
  const t = useT();
  const n = useFormatNumber();
  const fd = useFormatDecimal();
  const { lang } = useLang();

  const model = useMemo((): InsightsModel => {
    const time = (minutes: number) => (minutes > 0 ? `≈ ${formatMinutes(t, minutes)}` : formatMinutes(t, 0));
    const lines = (...parts: (string | false)[]) => parts.filter(Boolean).join(" · ");
    const { novels } = s;
    const nothingRead = s.titles_read === 0;
    const completion = s.chapters_total > 0 ? Math.round((s.chapters_read / s.chapters_total) * 100) : 0;
    const novelAmounts = [
      novels.volumes > 0 && t("mangaStats.volumes", { count: n(novels.volumes) }),
      novels.chapters > 0 && t("mangaStats.chapters", { count: n(novels.chapters) }),
    ].filter((x): x is string => !!x);
    const novelText = novelAmounts.length === 2 ? t("mangaStats.and", { a: novelAmounts[0], b: novelAmounts[1] }) : novelAmounts[0];
    const libraryBlocks = s.library_size > 0;

    return {
      loadKey: s,
      heatmap: HEATMAP,
      hero: [
        {
          label: t("mangaStats.chaptersRead"),
          value: n(s.chapters_read),
          note: lines(
            s.chapters_before > 0 && t("mangaStats.readBefore", { count: n(s.chapters_before) }),
            !!novelText && t("mangaStats.plusNovels", { novels: novelText })
          ),
        },
        {
          label: t("mangaStats.timeRead"),
          value: time(s.minutes_read),
          note: lines(t("mangaStats.timeHelp"), novels.titles > 0 && t("mangaStats.timeHelpNovels")),
        },
        {
          label: t("mangaStats.completion"),
          value: `${completion}%`,
          progress: completion,
          note: t("mangaStats.completionNote", { read: n(s.chapters_read), total: n(s.chapters_total) }),
        },
        { label: t("mangaStats.titlesRead"), value: n(s.titles_read), note: t("mangaStats.titlesReadHelp") },
      ],
      caveat: nothingRead
        ? t("mangaStats.empty")
        : s.titles_without_data > 0
        ? t("mangaStats.titlesWithoutData", { count: n(s.titles_without_data) })
        : null,
      marksByDay: s.marks_by_day,
      marksSince: s.marks_tracked_since,
      ledgers: [
        {
          id: "manga-ledger-library",
          title: t("stats.librarySection"),
          figures: [
            {
              label: t("mangaStats.reading"),
              value: n(s.funnel.reading),
              note: t("mangaStats.readingHelp", { total: n(s.library_size) }),
            },
            { label: t("mangaStats.unread"), value: n(s.titles_with_unread), note: t("mangaStats.unreadHelp") },
            { label: t("mangaStats.planned"), value: n(s.funnel.planned), note: t("mangaStats.plannedHelp") },
            {
              label: t("stats.backlog"),
              value: s.backlog_chapters > 0 ? time(s.backlog_minutes) : t("stats.backlogEmpty"),
              note: s.backlog_chapters > 0 ? t("mangaStats.backlogNote", { count: n(s.backlog_chapters) }) : undefined,
            },
          ],
        },
        ...(novels.titles > 0
          ? [
              {
                id: "manga-ledger-novels",
                title: t("mangaStats.novelsSection"),
                figures: [
                  {
                    label: t("mangaStats.novels"),
                    value: n(novels.titles),
                    note: t("mangaStats.novelsReading", { count: n(novels.reading) }),
                  },
                  {
                    label: t("mangaStats.novelVolumes"),
                    value: n(novels.volumes),
                    note: t("mangaStats.last30", { count: n(novels.volumes_30d) }),
                  },
                  {
                    label: t("mangaStats.novelChapters"),
                    value: n(novels.chapters),
                    note: t("mangaStats.last30", { count: n(novels.chapters_30d) }),
                  },
                  { label: t("mangaStats.novelTime"), value: time(novels.minutes), note: t("mangaStats.timeHelpNovels") },
                ],
              },
            ]
          : []),
      ],
      top: {
        title: t("mangaStats.top"),
        data: s.top_titles.map((x) => ({ name: x.title, count: x.count })),
        empty: t("mangaStats.topEmpty"),
      },
      rankings: [
        {
          title: t("mangaStats.authors"),
          data: s.top_authors.map((x) => ({ name: x.title, count: x.count })),
          empty: t("mangaStats.authorsEmpty"),
        },
        {
          title: t("stats.eraDistribution"),
          data: s.eras.map((e) => ({ name: t("stats.eraDecade", { decade: e.decade }), count: e.count })),
          empty: t("mangaStats.eraEmpty"),
        },
      ],
      categories: [
        {
          title: t("mangaStats.funnel"),
          data: libraryBlocks ? STATUSES.map((id) => ({ name: t(`manga.status.${id}`), count: s.funnel[id] })) : [],
          empty: t("mangaStats.libraryEmpty"),
        },
        {
          title: t("mangaStats.publishingVsFinished"),
          data: libraryBlocks
            ? [
                { name: t("mangaStats.publishing"), count: s.publishing },
                { name: t("mangaStats.finished"), count: s.finished },
              ]
            : [],
          empty: t("mangaStats.libraryEmpty"),
        },
      ],
      milestones: [
        {
          label: t("mangaStats.record"),
          value: s.record.day
            ? t("mangaStats.recordValue", { count: n(s.record.count), day: axisDay(s.record.day, lang) })
            : t("mangaStats.recordEmpty"),
          note: s.record.top_series.length ? t("stats.bingeSeries", { series: s.record.top_series.join(", ") }) : undefined,
        },
        {
          label: t("mangaStats.streak"),
          value: t("mangaStats.streakValue", { count: n(s.streak_current) }),
          note: s.streak_best > 0 ? t("mangaStats.streakBest", { count: n(s.streak_best) }) : undefined,
        },
        {
          label: t("mangaStats.completionSpeed"),
          value:
            s.avg_completion_days !== null
              ? t("stats.completionSpeedValue", { days: fd(s.avg_completion_days) })
              : t("mangaStats.completionEmpty"),
        },
        { label: t("mangaStats.avgChapters"), value: fd(s.avg_chapters_per_title) },
      ],
      hours: s.hours,
      // Under three titles there is no median: no section rather than an empty meter.
      popularity:
        s.popularity_median === null
          ? null
          : {
              value: t("mangaStats.popularityValue", { count: n(s.popularity_median) }),
              percent: popularityPercent(s.popularity_median),
              label: t("mangaStats.popularityLabel"),
              help: t("mangaStats.popularityHelp"),
            },
      dusty: s.dusty,
    };
  }, [s, t, n, fd, lang]);

  return <InsightsLayout model={model} medium="manga" scores={scores} />;
}
