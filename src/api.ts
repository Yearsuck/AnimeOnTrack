import { announce } from "./lib/userActions";
import type { DownloadEvent } from "./lib/downloadEvents";
import { invoke } from "@tauri-apps/api/core";
import type {
  PlayerEpisode,
  PlayerTimes,
  WatchPosition,
  AnimeExtras,
  SeriesSiteInfo,
  Series,
  AiringItem,
  BingeRecord,
  DayCount,
  Episode,
  EpisodeSource,
  PendingGroup,
  LibraryItem,
  GenreStat,
  EraCount,
  TitleCount,
  TypeStat,
  WatchSummary,
  WatchInsights,
  DustyEntry,
  PopularityBias,
  YearlyActivity,
  YearRecap,
  SeriesGraphNode,
  SwipeCard,
  SwipeDecision,
  GenreAffinity,
  CatalogAnime,
  CatalogPage,
  CatalogFilter,
  CatalogFacets,
  LinkOutcome,
  SiteSummary,
  SiteSwitchResult,
  Classification,
  SwipeHistoryItem,
  DeckBans,
  BackupStatus,
  SyncTransport,
  SyncStatus,
  SyncReport,
  PairStatus,
  HourCount,
  GenreCard,
  MonitorOption,
  PlayerSettings,
  SkipMode,
  EndLabels,
  ErrorLabels,
  ListEntryMeta,
  NextAir,
  DownloadBatch,
} from "./types";

export const scanAiring = (baseUrl: string, chained = false) =>
  invoke<Series[]>("scan_airing", { baseUrl, chained });

export const listAiring = () => invoke<Series[]>("list_airing");
// Cheap startup check (one mutex read): is a source configured yet?
export const hasSource = () => invoke<boolean>("has_source");

// Same series/order as listAiring, each paired with its parsed first-episode
// date (when known) — feeds AiringGrid's "Esta temporada" filter.
export const listAiringSeason = () => invoke<AiringItem[]>("list_airing_season");

export const setFollowed = (seriesId: number, followed: boolean) =>
  announce(invoke<void>("set_followed", { seriesId, followed }), { media: "anime", kind: "follow", id: seriesId, followed });

/** Reads a show's episodes from its site now; how many it has. */
export const loadSeriesEpisodes = (seriesId: number) => invoke<number>("load_series_episodes", { seriesId });

/** Watch state of an anime: effective (explicit or derived) plus the "new season airing" sequel id. */
export interface WatchState {
  status: string | null;
  new_season_anilist_id: number | null;
}

/** Sets the state on every site's row of the show; null goes back to derived. */
export const setWatchStatus = (seriesId: number, status: string | null) =>
  announce(invoke<void>("set_watch_status", { seriesId, status }), { media: "anime", kind: "status", id: seriesId, status });

export const getWatchState = (seriesId: number) => invoke<WatchState>("get_watch_state", { seriesId });

// force=true ignores the skip rules and re-fetches every followed series
// (Settings' "Forzar recomprobación completa" escape hatch).
export const refresh = (force = false) => invoke<number>("refresh", { force });

export const listPending = (sort?: "remaining_asc" | "remaining_desc") =>
  invoke<PendingGroup[]>("list_pending", { sort: sort ?? null });

export const pendingCount = () => invoke<number>("pending_count");

export const openEpisode = (
  url: string,
  options?: {
    monitor?: string | null;
    fullscreen?: boolean | null;
    replaces?: string | null;
    /** Words of the skip button, which the page of the viewer window draws. */
    skipLabels?: { op: string; recap: string; ed: string; back: string; jump: string; end: EndLabels; error: ErrorLabels };
  }
) =>
  invoke<void>("open_episode", {
    url,
    monitor: options?.monitor ?? null,
    fullscreen: options?.fullscreen ?? null,
    replaces: options?.replaces ?? null,
    skipLabels: options?.skipLabels ?? null,
  });
export const watchPositions = () => invoke<WatchPosition[]>("watch_positions");

export const episodeSources = (episodeId: number) =>
  invoke<EpisodeSource[]>("episode_sources", { episodeId });

/** Asks the other sites for the episode's show; `episode-sources` (episode id) fires as each has it. */
export const findEpisodeSources = (episodeId: number) =>
  invoke<EpisodeSource[]>("find_episode_sources", { episodeId });

export const listMonitors = () => invoke<MonitorOption[]>("list_monitors");

export const getPlayerSettings = () => invoke<PlayerSettings>("get_player_settings");

/** Address of a page of this computer with the trailer in it. */
export const trailerPage = (site: string, id: string) => invoke<string>("trailer_page", { site, id });

export const setPlayerSettings = (
  monitor: string | null,
  fullscreen: boolean,
  clean: boolean,
  adblock?: boolean,
  skip?: SkipMode,
  next?: SkipMode
) => invoke<void>("set_player_settings", { monitor, fullscreen, clean, adblock: adblock ?? null, skip: skip ?? null, next: next ?? null });

export const getAllowMeteredData = () => invoke<boolean>("get_allow_metered_data");

export const setAllowMeteredData = (allowed: boolean) =>
  invoke<void>("set_allow_metered_data", { allowed });


export const setSeen = (episodeId: number, seen: boolean) =>
  invoke<void>("set_seen", { episodeId, seen });

/** What a mark took, and the number that undoes it. */
export interface Marked {
  changed: number;
  undo: number;
}

/** `changed` episodes: marking one takes the earlier ones, un-marking the later ones. `undo` is for `undoSeen`;
 *  passed as `joins` to a second mark of the same show, one undo takes both back. */
export const setSeenCascade = (seriesId: number, number: string, seen: boolean, fromPending = false, joins?: number) =>
  announce(invoke<Marked>("set_seen_cascade", { seriesId, number, seen, fromPending, joins }), { media: "anime", kind: "seen", id: seriesId, seen });

/** Undoes one `setSeenCascade`, dates included. Fails if the show was marked again since. */
export const undoSeen = (undo: number) => invoke<void>("undo_seen", { undo });

export const listEpisodes = (seriesId: number) =>
  invoke<Episode[]>("list_episodes", { seriesId });

// `chained`: `refresh` runs right after, so this call must not send the final progress event.
export const rescanAiring = (chained = false) => invoke<Series[]>("rescan_airing", { chained });

export const getMirrors = () => invoke<string[]>("get_mirrors");

export const setMirrors = (urls: string[]) => invoke<void>("set_mirrors", { urls });

export const getSitePriority = () => invoke<string[]>("get_site_priority");

export const setSitePriority = (order: string[]) =>
  invoke<void>("set_site_priority", { order });

export const listSites = () => invoke<SiteSummary[]>("list_sites");

export const getActiveSite = () => invoke<SiteSummary>("get_active_site");

// Switches the active site's mirrors/source bookkeeping. Does NOT itself
// scan the airing listing — callers follow up with scanAiring(result.site
// .default_base_url), same as a fresh install's first scan.
export const setActiveSite = (siteId: string) =>
  invoke<SiteSwitchResult>("set_active_site", { siteId });

export const listLibrary = () => invoke<LibraryItem[]>("list_library");

export const getGenreStats = () => invoke<GenreStat[]>("get_genre_stats");

export const getGenreCards = () => invoke<GenreCard[]>("get_genre_cards");

export const getTagCards = () => invoke<GenreCard[]>("get_tag_cards");

export const getTypeStats = () => invoke<TypeStat[]>("get_type_stats");

export const getWatchSummary = () => invoke<WatchSummary>("get_watch_summary");

export const getWatchInsights = () => invoke<WatchInsights>("get_watch_insights");

export const getDustyWatchlist = () => invoke<DustyEntry[]>("get_dusty_watchlist");

export const getAvgCompletionDays = () => invoke<number | null>("get_avg_completion_days");

export const getPopularityBias = () => invoke<PopularityBias>("get_popularity_bias");

export const getYearlyActivity = (year: number) =>
  invoke<YearlyActivity>("get_yearly_activity", { year });

export const getYearRecap = (year: number) => invoke<YearRecap>("get_year_recap", { year });

/** A copy on disk (`file:`) of a remote cover, whose pixels a page may read. */
export const localCover = (url: string) => invoke<string>("local_cover", { url });

/** Saves the picture of the year in review (PNG in base64) and returns where. */
export const saveRecapImage = (year: number, png: string) => invoke<string>("save_recap_image", { year, png });

export const getActivityYears = () => invoke<number[]>("get_activity_years");

export const getStatsGraph = () => invoke<SeriesGraphNode[]>("get_stats_graph");

export const getBingeRecord = () => invoke<BingeRecord>("get_binge_record");

export const getHourlyDistribution = () => invoke<HourCount[]>("get_hourly_distribution");

export const backfillGenres = () => invoke<number>("backfill_genres");

export const discoverSwipeCard = () => invoke<SwipeCard | null>("discover_swipe_card");

export const decideSwipe = (seriesUrl: string, decision: SwipeDecision) =>
  invoke<void>("decide_swipe", { seriesUrl, decision });

// Resolves to the title of the decision that was actually reversed, or null
// when nothing was (empty history, or a row already gone). Only show an
// "undone" confirmation on a non-null result — a Ya-lo-vi decision whose
// background site-link merged it into an existing series is reversed on that
// survivor, and before this returned anything the UI reported success even
// when the undo had done nothing at all.
export const undoLastSwipe = () => invoke<string | null>("undo_last_swipe");

// Up to 5 most-recent swipe decisions still live in the DB, newest first —
// the Descubrir history strip. `undo_swipe_entry` returns a specific one to
// the deck (hard-deletes its row); reclassification uses `reclassifySeries`.
export const listSwipeHistory = () =>
  invoke<SwipeHistoryItem[]>("list_swipe_history");

export const undoSwipeEntry = (seriesId: number) =>
  invoke<void>("undo_swipe_entry", { seriesId });

// Deck genre/type bans (global). Persisted in settings; the next
// discover_catalog_card call reads them fresh.
export const getDeckBans = () => invoke<DeckBans>("get_deck_bans");

export const setDeckBans = (
  genres: string[],
  formats: string[],
  hideUpcoming: boolean,
  minStartDate: number | null,
  maxStartDate: number | null,
  minScore: number | null = null,
) => invoke<void>("set_deck_bans", { genres, formats, hideUpcoming, minStartDate, maxStartDate, minScore });

export const getDiscoverNiche = () => invoke<number>("get_discover_niche");

export const setDiscoverNiche = (value: number) =>
  invoke<void>("set_discover_niche", { value });

export const startWatching = (seriesId: number) =>
  invoke<LinkOutcome>("start_watching", { seriesId });

export const listBacklog = (status: "want" | "discarded") =>
  invoke<Series[]>("list_backlog", { status });

export const promoteDiscarded = (seriesId: number) =>
  invoke<void>("promote_discarded", { seriesId });

export const deleteSeries = (seriesId: number) =>
  invoke<void>("delete_series", { seriesId });

export const setBacklogStatus = (seriesId: number, status: "want" | "discarded" | null) =>
  invoke<void>("set_backlog_status", { seriesId, status });

// The universal "de-classify / move between lists" inverse — clears
// followed/backlog_status/watched_externally then applies `to`. Pure-local,
// never scrapes, never touches episodes/seen rows.
export const reclassifySeries = (seriesId: number, to: Classification) =>
  announce(invoke<void>("reclassify_series", { seriesId, to }), { media: "anime", kind: "follow", id: seriesId, followed: false });

export const listWatchedExternally = () =>
  invoke<Series[]>("list_watched_externally");

export const getSeriesGenres = (seriesId: number) =>
  invoke<string[]>("get_series_genres", { seriesId });

export const getSeriesGenresBatch = (seriesIds: number[]) =>
  invoke<Record<number, string[]>>("get_series_genres_batch", { seriesIds });

export const getListEntryMeta = (seriesIds: number[]) =>
  invoke<ListEntryMeta[]>("get_list_entry_meta", { seriesIds });


export const getTopGenres = (limit: number) =>
  invoke<GenreAffinity[]>("get_top_genres", { limit });

export const getAnimeCatalog = (page: number, filter?: CatalogFilter) =>
  invoke<CatalogPage>("get_anime_catalog", { page, filter: filter ?? null });

export const getCatalogFacets = () => invoke<CatalogFacets>("get_catalog_facets");

export const syncAnimeCatalog = (forceFull = false) =>
  invoke<number>("sync_anime_catalog", { forceFull });

// Fire-and-forget throttled incremental catalog sync, called on app
// startup so `anilist_catalog.start_date` backfills for "Esta temporada"
// without requiring the user to visit Catálogo and click Sync manually.
export const maybeSyncCatalogIncremental = () =>
  invoke<number | null>("maybe_sync_catalog_incremental");

// Resolves engaged-but-unlinked series to their AniList catalog row against
// the local catalog only — no network. Returns how many were newly linked.
export const linkSeriesToCatalog = () => invoke<number>("link_series_to_catalog");
export const linkUnlinkedViaAnilist = () => invoke<number>("link_unlinked_via_anilist");

// Cross-site library import: for every followed series not yet on the active
// site, search+link it there and replay its watched watermark. Paced/live
// scraping — emits "library-import-progress" ({done,total,title}) per series.
export const importLibraryToActiveSite = () =>
  invoke<{ total: number; linked: number; skipped: number }>("import_library_to_active_site");

// Launch the app's own uninstaller (Windows/NSIS) and quit. Resolves before
// exit begins; on a dev/unpacked build it rejects with a "no uninstaller"
// message instead. Irreversible — the caller must confirm first.
export const uninstallApp = () => invoke<void>("uninstall_app");

// Re-fetches catalog rows synced before duration/romaji/studio/start_date
// existed. Long-running (paced against AniList's rate limit) but resumable —
// emits "catalog-backfill-progress" ({ done, total }) per 50-row batch.
export const backfillCatalogMetadata = () =>
  invoke<number>("backfill_catalog_metadata");

export const refreshCatalogStatus = () =>
  invoke<number | null>("refresh_catalog_status");

export const getCatalogInfoForSeries = (seriesId: number) =>
  invoke<CatalogAnime | null>("get_catalog_info_for_series", { seriesId });
export const getCatalogAnime = (anilistId: number) =>
  invoke<CatalogAnime | null>("get_catalog_anime", { anilistId });

export const getSeriesSiteInfo = (seriesId: number) =>
  invoke<SeriesSiteInfo>("get_series_site_info", { seriesId });

export const getAnimeExtras = (anilistId: number, retry = false) =>
  invoke<AnimeExtras>("get_anime_extras", { anilistId, retry });

export const exportCatalogSnapshot = () => invoke<string>("export_catalog_snapshot");

export const getNextAir = (anilistId: number) =>
  invoke<NextAir | null>("get_next_air", { anilistId });

export const discoverCatalogCard = (recommended: boolean) =>
  invoke<SwipeCard | null>("discover_catalog_card", { recommended });

export const discoverCatalogCards = (recommended: boolean, count: number) =>
  invoke<SwipeCard[]>("discover_catalog_cards", { recommended, count });

export const decideCatalogCard = (params: {
  anilistId: number;
  title: string;
  url: string;
  posterUrl: string | null;
  genres: string[];
  format: string;
  decision: SwipeDecision;
}) => invoke<number>("decide_catalog_card", params);

export const linkCatalogSeries = (seriesId: number) =>
  invoke<LinkOutcome>("link_catalog_series", { seriesId });

export const backupStatus = () => invoke<BackupStatus>("backup_status");
export const connectDrive = () => invoke<BackupStatus>("connect_drive");
export const disconnectDrive = () => invoke<BackupStatus>("disconnect_drive");
export const backupNow = () => invoke<BackupStatus>("backup_now");
export const restoreLatest = () => invoke<void>("restore_latest");

export const syncStatus = () => invoke<SyncStatus>("sync_status");
export const setSyncTransport = (transport: SyncTransport, folder: string | null = null) =>
  invoke<SyncStatus>("set_sync_transport", { transport, folder });
export const syncNow = () => invoke<SyncReport>("sync_now");

// Two devices joined with a code, over the home network (PairPanel).
export const pairStatus = () => invoke<PairStatus>("pair_status");
export const pairShowCode = () => invoke<PairStatus>("pair_show_code");
export const pairHideCode = () => invoke<PairStatus>("pair_hide_code");
export const pairJoin = (code: string, address: string | null) =>
  invoke<PairStatus>("pair_join", { code, address });
export const pairRemove = (id: string) => invoke<PairStatus>("pair_remove", { id });

// Stores the Google OAuth client the backup authenticates with, so Drive can
// be set up without rebuilding. Passing empty strings clears it back to
// whatever the build was compiled with.
export const setGoogleCredentials = (clientId: string, clientSecret: string) =>
  invoke<BackupStatus>("set_google_credentials", { clientId, clientSecret });

// Offline downloads
export const downloadEpisode = (episodeId: number) =>
  announce(invoke<void>("download_episode", { episodeId }), { media: "anime", kind: "download", id: episodeId });

/** How far each download in the queue is. */
export const activeDownloads = () => invoke<DownloadEvent[]>("active_downloads");

export const downloadPending = (seriesId: number) =>
  invoke<DownloadBatch>("download_pending", { seriesId });

export const downloadAllPending = () =>
  invoke<DownloadBatch>("download_all_pending");

export const deleteSeriesDownloads = (seriesId: number) =>
  invoke<number>("delete_series_downloads", { seriesId });

export const playDownload = (episodeId: number) =>
  invoke<void>("play_download", { episodeId });

/** The same episode in the player of the app; desktop only. `replaces`: the window to close. */
export const openPlayer = (episodeId: number, replaces?: string | null) =>
  invoke<void>("open_player", { episodeId, replaces: replaces ?? null });

export const playerEpisode = (episodeId: number) =>
  invoke<PlayerEpisode>("player_episode", { episodeId });

export const playerTimes = (episodeId: number, duration: number) =>
  invoke<PlayerTimes>("player_times", { episodeId, duration });

export const savePlayerPosition = (
  episodeId: number,
  position: { seconds: number; duration: number; finished: boolean; ask: boolean },
) => invoke<void>("save_player_position", { episodeId, ...position });

/** Empties the queue: the running ones too. Answers how many there were. */
export const cancelAllDownloads = () => invoke<number>("cancel_all_downloads");

export const cancelDownload = (episodeId: number) =>
  invoke<void>("cancel_download", { episodeId });

export const deleteDownload = (episodeId: number) =>
  invoke<void>("delete_download", { episodeId });

export const getDownloadsSize = () =>
  invoke<number>("get_downloads_size");

export const clearAllDownloads = () =>
  invoke<number>("clear_all_downloads");

export const getSeriesBanner = (seriesId: number) =>
  invoke<string | null>("get_series_banner", { seriesId });

export const exportDiagnostics = () => invoke<string>("export_diagnostics");
export type LibraryExportFormat = "json" | "csv";
export interface LibraryExportResult {
  path: string;
  counts: { anime: number; manga: number };
}
export const exportLibrary = (format: LibraryExportFormat) =>
  invoke<LibraryExportResult>("export_library", { format });
export interface LibraryImportReport {
  anime: number;
  manga: number;
  skipped: number;
  skipped_titles: string[];
}
export const importLibraryFile = (content: string) =>
  invoke<LibraryImportReport>("import_library", { content });
// The first run: a list from another site, and the "what have you seen?" cards.
/** A title as the library import takes it (`AnimeExport` in the backend). */
export interface ListTitle {
  title: string;
  anilist_id: number | null;
  sites: string[];
  followed: boolean;
  watched_externally: boolean;
  backlog_status: string | null;
  highest_seen_episode: number;
  total_episodes: number | null;
  last_seen_at: string | null;
  watch_status?: string | null;
  user_score?: number | null;
  user_note?: string | null;
}
export interface StarterEntry {
  id: number;
  title: string;
  format: string | null;
  year: number | null;
  episodes: number | null;
  releasing: boolean;
  aired: number;
  mine: "seen" | "following" | "want" | null;
}
export interface StarterSaga {
  id: number;
  title: string;
  cover_url: string | null;
  entries: StarterEntry[];
}
export type StarterEra = "all" | "y2020" | "y2010" | "y2000" | "older" | "movies";
export type ListService = "anilist" | "mal";
/** Resolves once there is a catalogue to search in (or none could be had): how many titles it has. */
export const prepareCatalog = () => invoke<number>("prepare_catalog");
export const starterSagas = (query: string, era: StarterEra, page: number) =>
  invoke<StarterSaga[]>("starter_sagas", { query, era, page });
/** The first `unsure` found only look like a line of the text. */
export const matchTitles = (text: string) =>
  invoke<{ found: StarterSaga[]; unsure: number; missing: string[] }>("match_titles", { text });
export const fetchUserList = (service: ListService, user: string) =>
  invoke<ListTitle[]>("fetch_user_list", { service, user });
export const readMalExport = (content: string) => invoke<ListTitle[]>("read_mal_export", { content });
export const addTitles = (anime: ListTitle[]) => invoke<LibraryImportReport>("add_titles", { anime });
export const revealInFolder = (path: string) =>
  invoke<void>("reveal_in_folder", { path });

export interface OrphanFile {
  path: string;
  size_bytes: number;
}

export interface StorageReport {
  downloads_bytes: number;
  sqlite_bytes: number;
  covers_bytes: number;
  logs_bytes: number;
  orphan_bytes: number;
  /** Downloaded manga and novel chapters. */
  reading_bytes: number;
}

export const scanDownloadOrphans = () =>
  invoke<OrphanFile[]>("scan_download_orphans");

export const deleteDownloadOrphans = (paths: string[]) =>
  invoke<number>("delete_download_orphans", { paths });

export const getStorageReport = () =>
  invoke<StorageReport>("get_storage_report");

export const getAutoDeleteSeenDownloads = () =>
  invoke<boolean>("get_auto_delete_seen_downloads");

export const setAutoDeleteSeenDownloads = (enabled: boolean) =>
  invoke<void>("set_auto_delete_seen_downloads", { enabled });

export const getDownloadQuality = () =>
  invoke<string>("get_download_quality");

export const setDownloadQuality = (quality: string) =>
  invoke<void>("set_download_quality", { quality });


export interface CatalogManga {
  id: number;
  title: string;
  title_romaji: string | null;
  title_native: string | null;
  cover_url: string | null;
  country: string | null;
  status: string | null;
  format: string | null;
  chapters: number | null;
  site_url: string | null;
  start_year: number | null;
  average_score?: number | null;
  genres?: string[];
  banner_url?: string | null;
  volumes?: number | null;
}

export interface OfficialLink {
  site: string;
  url: string;
  language: string | null;
}

export interface MangaRelation {
  relation_type: string;
  id: number;
  media_type: string;
  format: string | null;
  title: string;
  cover_url?: string | null;
  year?: number | null;
}

export interface MangaDetail {
  manga: CatalogManga;
  description: string | null;
  official_links: OfficialLink[];
  relations: MangaRelation[];
  author?: string | null;
  tags?: { name: string; rank: number }[];
}

export interface Manga {
  id: number;
  anilist_id: number;
  mangadex_id: string | null;
  title: string;
  title_native: string | null;
  cover_url: string | null;
  country: string | null;
  status: string | null;
  followed: boolean;
  last_checked_at: number | null;
  last_fetch_failed_at: number | null;
  reading_status: string;
  genres: string[];
  format?: string | null;
  user_score?: number | null;
  user_note?: string | null;
}

export interface Chapter {
  number: string;
  language: string;
  source: string;
  source_chapter_id: string;
  group_name: string | null;
  external_url: string | null;
  published_at: number | null;
  /** This copy is on disk. */
  downloaded: boolean;
  /** Past the end of a finished title on one site only: listed, never pending. */
  extra: boolean;
}

export interface PendingManga {
  manga: Manga;
  next_number: string;
  /** Every unread chapter number, lowest first. */
  numbers: string[];
  unread: number;
  /** Distinct chapter numbers in the chosen languages, as in the library. */
  read_count: number;
  total: number;
}

export interface MangaLibraryItem {
  manga: Manga;
  read_count: number;
  total: number;
  unread: number;
  last_read_at: string | null;
  next_number: string | null;
}

export interface MangaChapters {
  chapters: Chapter[];
  read: string[];
}

export const mangaSearch = (query: string) =>
  invoke<CatalogManga[]>("manga_search", { query });

export type MangaRail = "trending" | "popular" | "manhwa" | "manhua" | "new" | "novel" | "genre";

/** One page of a catalogue rail; `genre` is only for the `genre` rail. */
export const mangaBrowse = (rail: MangaRail, page: number, genre: string | null = null) =>
  invoke<CatalogManga[]>("manga_browse", { rail, page, genre });

/** Dates are `YYYYMMDD`, scores 0-100. */
export interface MangaCatalogFilter {
  search: string | null;
  genres: string[];
  format: string | null;
  status: string | null;
  min_score: number | null;
  max_score: number | null;
  from_date: number | null;
  to_date: number | null;
  sort: string | null;
}

/** One page of the catalogue narrowed by search text and filters. */
export const mangaCatalogPage = (filter: MangaCatalogFilter, page: number) =>
  invoke<{ items: CatalogManga[]; has_next_page: boolean }>("manga_catalog_page", { filter, page });

export const mangaGenres = () => invoke<string[]>("manga_genres");

export const mangaDetail = (anilistId: number) =>
  invoke<MangaDetail | null>("manga_detail", { anilistId });

/** `known`: the catalogue card it is followed from, which saves asking AniList again. */
export const mangaFollow = (
  anilistId: number,
  lastRead: string | null = null,
  status: string | null = null,
  known: CatalogManga | null = null
) =>
  announce(invoke<Manga>("manga_follow", { anilistId, lastRead, status, known }), (manga) =>
    // A planned title has no chapters yet: to whoever listens it only got a state.
    status === "planned"
      ? { media: "manga", kind: "status", id: manga.id, status }
      : { media: "manga", kind: "follow", id: manga.id, followed: true, manga }
  );

export const mangaSetStatus = (mangaId: number, status: string) =>
  announce(invoke<void>("manga_set_status", { mangaId, status }), { media: "manga", kind: "status", id: mangaId, status });

export const mangaUnfollow = (mangaId: number) =>
  announce(invoke<void>("manga_unfollow", { mangaId }), { media: "manga", kind: "follow", id: mangaId, followed: false });

export const mangaListFollowed = () => invoke<Manga[]>("manga_list_followed");

export const mangaLibrary = () => invoke<MangaLibraryItem[]>("manga_library");

export const mangaPending = () => invoke<PendingManga[]>("manga_pending");

/** Chapters left to read, for the badge of Pendientes. */
export const mangaPendingCount = () => invoke<number>("manga_pending_count");

export const mangaChapters = (mangaId: number) =>
  invoke<MangaChapters>("manga_chapters", { mangaId });

// Resolves to the number of new chapter numbers.
export const mangaRefresh = (mangaId: number) =>
  invoke<number>("manga_refresh", { mangaId });

export const mangaSetRead = (mangaId: number, number: string, read: boolean) =>
  announce(invoke<Marked>("manga_set_read", { mangaId, number, read }), { media: "manga", kind: "seen", id: mangaId, seen: read });

/** Undoes one `mangaSetRead` or `novelMarkRead`. Fails if the title was marked again since. */
export const mangaUndoRead = (undo: number) => invoke<void>("manga_undo_read", { undo });

export const mangaSetPage = (mangaId: number, number: string, page: number) =>
  invoke<void>("manga_set_page", { mangaId, number, page });

export const mangaLastPage = (mangaId: number, number: string) =>
  invoke<number | null>("manga_last_page", { mangaId, number });

export const mangaChapterPageCount = (source: string, chapterId: string) =>
  invoke<number>("manga_chapter_page_count", { source, chapterId });

// Resolves to the path of the cached image file.
export const mangaChapterPage = (source: string, chapterId: string, index: number) =>
  invoke<string>("manga_chapter_page", { source, chapterId, index });

export interface ReadingDownload {
  manga_id: number;
  number: string;
  /** The list a novel is read in; "" for manga. */
  language: string;
  status: "queued" | "downloaded" | "failed";
  /** The copy on disk; in a queued row, the preferred one (`source:language`). */
  source: string | null;
  source_chapter_id: string | null;
  copy_language: string | null;
  bytes: number;
  error: string | null;
}

export interface ReadingBatch {
  queued: number;
  /** Already on disk or in the queue. */
  already: number;
  /** No source has a copy that opens in the app. */
  unavailable: number;
}

/** Queue chapters to read offline; `reading-download` events tell how each one goes. */
export const readingDownload = (
  mangaId: number,
  numbers: string[],
  language: string | null = null,
  preferred: string | null = null
) =>
  announce(invoke<ReadingBatch>("reading_download", { mangaId, numbers, language, preferred }), {
    media: "manga",
    kind: "download",
    id: mangaId,
  });

/** The downloads of one title, or of all. */
export const readingDownloads = (mangaId: number | null = null) =>
  invoke<ReadingDownload[]>("reading_downloads", { mangaId });

/** Cancel or delete those `numbers` of a title, or everything it has outside the queue. */
export const readingDownloadDelete = (mangaId: number, numbers: string[] | null = null, language: string | null = null) =>
  invoke<void>("reading_download_delete", { mangaId, numbers, language });

/** Empties the queue of a title; finished chapters stay. */
export const readingDownloadStop = (mangaId: number) => invoke<void>("reading_download_stop", { mangaId });

/** Queues the failed chapters of a title again. */
export const readingDownloadRetry = (mangaId: number) => invoke<number>("reading_download_retry", { mangaId });

export interface MangaSourceState {
  source: string;
  found: boolean;
  blocked: boolean;
  failed: boolean;
  /** Asked for this title at least once (a match or a miss). */
  searched: boolean;
  /** Has chapters in one of the reader's languages; when not, it is never asked. */
  serves: boolean;
  /** The entry was picked by the user. */
  manual: boolean;
  /** Being asked right now; `manga-refreshed` tells when it has answered. */
  asking: boolean;
}

export interface MangaSourceCandidate {
  id: string;
  title: string;
}

/** Search one source with a typed query: the entries to pick the title from. */
export const mangaSourceSearch = (source: string, query: string) =>
  invoke<MangaSourceCandidate[]>("manga_source_search", { source, query });

/** Take a candidate as that source's entry for the title; chapters come with the next refresh. */
export const mangaSetSourceMatch = (mangaId: number, source: string, sourceMangaId: string) =>
  invoke<void>("manga_set_source_match", { mangaId, source, sourceMangaId });

export const mangaSources = (mangaId: number) =>
  invoke<MangaSourceState[]>("manga_sources", { mangaId });

export const mangaSetSource = (mangaId: number, source: string, enabled: boolean) =>
  invoke<void>("manga_set_source", { mangaId, source, enabled });

/** A novel counted in volumes has `volumes`; every other title has `chapters`. */
export interface MangaGraphNode extends SeriesGraphNode {
  chapters: number;
  volumes: number;
}

/** `Db::manga_stats`: what counts and what does not is explained in db/manga_stats.rs. */
export interface MangaStats {
  chapters_read: number;
  /** The part of `chapters_read` with no known reading day. */
  chapters_before: number;
  chapters_total: number;
  titles_read: number;
  titles_without_data: number;
  /** Estimated, light novels included. */
  minutes_read: number;
  minutes_before: number;
  /** Light novels, apart from the chapter figures. */
  novels: {
    titles: number;
    reading: number;
    volumes: number;
    chapters: number;
    minutes: number;
    volumes_30d: number;
    chapters_30d: number;
  };
  library_size: number;
  titles_with_unread: number;
  backlog_chapters: number;
  backlog_minutes: number;
  avg_chapters_per_title: number;
  funnel: Record<"reading" | "planned" | "completed" | "paused" | "dropped", number>;
  publishing: number;
  finished: number;
  top_titles: TitleCount[];
  top_authors: TitleCount[];
  eras: EraCount[];
  marks_by_day: DayCount[];
  marks_tracked_since: string | null;
  record: BingeRecord;
  hours: HourCount[];
  avg_completion_days: number | null;
  streak_current: number;
  streak_best: number;
  popularity_median: number | null;
  dusty: DustyEntry[];
  genres: GenreCard[];
  tags: GenreCard[];
  kinds: TypeStat[];
  /** `id` is the AniList id. */
  graph: MangaGraphNode[];
}

export const mangaStats = () => invoke<MangaStats>("manga_stats");

export const mangaActivityYears = () => invoke<number[]>("manga_activity_years");

export const mangaYearlyActivity = (year: number) =>
  invoke<YearlyActivity>("manga_yearly_activity", { year });

/** Asks AniList for the tags, authors and years the statistics lack; returns how many titles were asked for. */
export const fillMangaFacts = () => invoke<number>("fill_manga_facts");

export type NovelUnit = "volume" | "chapter";

export interface NovelProgress {
  manga_id: number;
  read: number;
  unit: NovelUnit;
  /** True when the user picked the unit; false when it comes from the AniList totals. */
  unit_chosen: boolean;
  volumes: number | null;
  chapters: number | null;
  /** AniList total for `unit`, when it has one. */
  total: number | null;
}

export interface NovelItem {
  manga: Manga;
  progress: NovelProgress;
}

/** Every followed light novel with its progress. */
export const mangaNovels = () => invoke<NovelItem[]>("manga_novels");

export const mangaNovelProgress = (mangaId: number) =>
  invoke<NovelProgress | null>("manga_novel_progress", { mangaId });

/** Sets the counter (+1, undo or a typed number); the answer is the new state. */
export const mangaNovelSetRead = (mangaId: number, value: number) =>
  invoke<NovelProgress>("manga_novel_set_read", { mangaId, value });

/** `null` goes back to the unit derived from the AniList totals. */
export const mangaNovelSetUnit = (mangaId: number, unit: NovelUnit | null) =>
  invoke<NovelProgress>("manga_novel_set_unit", { mangaId, unit });

export const mangaGetLanguages = () => invoke<string>("manga_get_languages");

export const mangaSetLanguages = (languages: string) =>
  invoke<void>("manga_set_languages", { languages });

// ---- Own score and note (anime and manga) ----

export interface UserReview {
  user_score: number | null;
  user_note: string | null;
}

export interface ScoreStats {
  count: number;
  average: number | null;
  /** Titles per whole point, index 0..=10. */
  distribution: number[];
}

export const setSeriesScore = (seriesId: number, score: number | null) =>
  invoke<void>("set_series_score", { seriesId, score });
export const setSeriesNote = (seriesId: number, note: string | null) =>
  invoke<void>("set_series_note", { seriesId, note });
export const getSeriesReview = (seriesId: number) =>
  invoke<UserReview>("get_series_review", { seriesId });
export const setMangaScore = (mangaId: number, score: number | null) =>
  invoke<void>("set_manga_score", { mangaId, score });
export const setMangaNote = (mangaId: number, note: string | null) =>
  invoke<void>("set_manga_note", { mangaId, note });
export const getMangaReview = (mangaId: number) =>
  invoke<UserReview>("get_manga_review", { mangaId });
export const animeScoreStats = () => invoke<ScoreStats>("anime_score_stats");
export const mangaScoreStats = () => invoke<ScoreStats>("manga_score_stats");

// ---- Reading light novels (text sources, see commands/novel_reading.rs) ----

export interface NovelSourceState {
  source: string;
  /** Language of every chapter of the site: "en" or "es". */
  language: string;
  found: boolean;
  blocked: boolean;
  failed: boolean;
  searched: boolean;
  /** The site's language is one of the reader's languages; when not, it is never asked. */
  serves: boolean;
  /** The entry was picked by the user. */
  manual: boolean;
}

export interface NovelCandidate {
  id: string;
  title: string;
}

export interface NovelChapter {
  source: string;
  /** Pass this to `novelChapterText`. */
  source_chapter_id: string;
  /** Position in the site's list (1-based); the key of the read marks. */
  number: string;
  title: string | null;
  volume: string | null;
  language: string;
  published_at: number | null;
}

export interface NovelChapterList {
  /** One row per number within a language, languages in the reader's order. */
  chapters: NovelChapter[];
  /** Numbers already read. */
  read: string[];
  /** The counter kept by hand, for a novel followed before it was read here. */
  counted: number;
  counted_unit: NovelUnit;
  /** Sources are still being asked: the `novel-chapters` event tells when there is more. */
  refreshing: boolean;
}

/** A titled part of a text that is a whole volume. */
export interface NovelSection {
  title: string;
  /** Index of its first paragraph. */
  start: number;
}

export interface NovelChapterText {
  source: string;
  language: string;
  number: string;
  title: string | null;
  volume: string | null;
  /** The chapter's own heading, when the text opens with one. */
  heading: string | null;
  /** Plain text only: render as text nodes, never as HTML. */
  paragraphs: string[];
  sections: NovelSection[];
}

export const novelSources = (mangaId: number) =>
  invoke<NovelSourceState[]>("novel_sources", { mangaId });

/** `enabled = false` unlinks the source and removes its chapters (read marks stay). */
export const novelSetSource = (mangaId: number, source: string, enabled: boolean) =>
  invoke<void>("novel_set_source", { mangaId, source, enabled });

/** The stored list, at once; the sources are asked in the background (at most every 5 minutes per title). */
export const novelChapters = (mangaId: number) =>
  invoke<NovelChapterList>("novel_chapters", { mangaId });

export const novelChapterText = (mangaId: number, chapterId: string) =>
  invoke<NovelChapterText>("novel_chapter_text", { mangaId, chapterId });

/** Marks the chapter and every earlier one read and raises the novel counter. */
export const novelMarkRead = (mangaId: number, chapterNumber: string, language?: string) =>
  invoke<Marked>("novel_mark_read", { mangaId, chapterNumber, language });

export const novelSourceSearch = (source: string, query: string) =>
  invoke<NovelCandidate[]>("novel_source_search", { source, query });

export const novelSetSourceMatch = (mangaId: number, source: string, sourceNovelId: string) =>
  invoke<void>("novel_set_source_match", { mangaId, source, sourceNovelId });