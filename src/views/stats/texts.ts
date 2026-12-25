import type { MessageKey } from "../../i18n";

/** Which statistics page a shared block is drawn for. */
export type StatsMedium = "anime" | "manga";

/** The wording that differs between watching and reading; everything else is shared. */
export const STATS_TEXTS = {
  anime: {
    activity: "stats.activitySection",
    marksHeading: "stats.marksHeading",
    marksCaveat: "stats.marksCaveat",
    marksEmpty: "stats.marksEmpty",
    yearSummary: "stats.heatmapYearSummary",
    bestDay: "stats.heatmapBestDay",
    dayUnits: "stats.heatmapEpisodes",
    hoursHeading: "stats.hourlyHeading",
    hoursDay: "stats.hourlyDaytime",
    hoursNight: "stats.hourlyNight",
    cardShareHelp: "stats.genreCardsShareHelp",
    cardShare: "stats.genreCardsShare",
    genresHint: "stats.genreCardsHint",
    tagsHint: "stats.tagsHint",
    tagsEmpty: "stats.tagsEmpty",
    graphLegendHelp: "stats.graphLegendHelp",
    graphTop: "stats.graphTopShows",
    graphOpen: "stats.graphOpenSeries",
    graphCount: "stats.graphSeriesCount",
  },
  manga: {
    activity: "mangaStats.activity",
    marksHeading: "mangaStats.marksHeading",
    marksCaveat: "mangaStats.marksCaveat",
    marksEmpty: "mangaStats.marksEmpty",
    yearSummary: "mangaStats.yearSummary",
    bestDay: "mangaStats.bestDay",
    dayUnits: "mangaStats.dayUnits",
    hoursHeading: "mangaStats.hoursHeading",
    hoursDay: "mangaStats.hoursDay",
    hoursNight: "mangaStats.hoursNight",
    cardShareHelp: "mangaStats.cardShareHelp",
    cardShare: "mangaStats.cardShare",
    genresHint: "mangaStats.genresHint",
    tagsHint: "mangaStats.tagsHint",
    tagsEmpty: "mangaStats.tagsEmpty",
    graphLegendHelp: "mangaStats.graphLegendHelp",
    graphTop: "mangaStats.graphTop",
    graphOpen: "mangaStats.graphOpen",
    graphCount: "common.titleCount",
  },
} as const satisfies Record<StatsMedium, Record<string, MessageKey>>;
