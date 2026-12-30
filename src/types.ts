export interface Series {
  id: number;
  slug: string;
  title: string;
  url: string;
  cover_url: string | null;
  is_airing: boolean;
  followed: boolean;
  /** Unix timestamp (seconds) of the next episode's release, from the airing
   *  listing's countdown; null when the card has none / never scanned. */
  next_episode_at: number | null;
  /** The site's own episode-count badge; null when non-numeric ("??"). */
  site_episode_count: number | null;
  score?: number | null;
  /** `next_episode_at` was extrapolated (animeytx: last aired slot + 1 week, or an expired
   *  AniList date rolled forward); the UI prefixes it with "≈". An AniList date clears it. */
  next_episode_estimated?: boolean;
  format?: string | null;
  start_date?: number | null;
}

// One airing series plus its parsed first-episode date, for the "Esta
// temporada" filter. Most airing series won't have one — episodes are only
// scraped on-demand (followed/opened), not for the whole catalog — so
// `first_episode_at: null` means "unknown", not "old".
export interface AiringItem {
  series: Series;
  /** Unix timestamp (seconds) of the series' first scraped episode's release
   *  date, or null when unknown (no scraped episodes / unparseable date). */
  first_episode_at: number | null;
  /** Wide landscape banner URL from AniList (Media.bannerImage) */
  banner_url?: string | null;
  /** Average score (0-100 scale from AniList catalog) */
  score?: number | null;
  next_episode_estimated?: boolean;
}

export interface Episode {
  id: number;
  series_id: number;
  number: string;
  title: string | null;
  url: string;
  released_at: string | null;
  seen: boolean;
  /** Local filesystem path to the downloaded video file. */
  download_path?: string | null;
  /** "downloading" | "downloaded" | "failed" | null */
  download_status?: "downloading" | "downloaded" | "failed" | null;
}

export interface EpisodeSource {
  episode_id: number;
  site_id: string;
  site_name: string;
  url: string;
}

export interface PendingGroup {
  series: Series;
  episodes: Episode[];
  /** Length of one episode; an estimate when AniList does not say. */
  episode_minutes: number;
}

export interface NextEpisode {
  id: number;
  number: string;
  title: string | null;
  url: string;
}

export interface LibraryItem {
  series: Series;
  total_episodes: number;
  seen_episodes: number;
  last_added: string | null;
  /** Lowest-numbered unseen episode, or null when fully seen (or none exist). */
  next_episode: NextEpisode | null;
  /** MAX(episodes.seen_at) — when the user last marked an episode seen. */
  last_watched_at: string | null;
  /** Mirrors series.watched_externally — a catalog "Ya lo vi" swipe, which
   *  never scrapes episodes (total_episodes stays 0). */
  watched_externally: boolean;
  /** Raw series.kind ("TV"/"MOVIE"/"Pelicula"/"OVA"/"ONA"/"SPECIAL"/site
   *  quality tags/null) — unnormalized, see normalizeKind() in Library.tsx. */
  kind: string | null;
  /** This series' genres from series_genres, sorted. */
  genres: string[];
  /** Only populated for series linked to an AniList catalog row (anilist_id
   *  set) — scraped-only followed series have no native studio data and this
   *  stays null. */
  studio: string | null;
  catalog_episodes?: number | null;
  catalog_status?: string | null;
  /** The user's explicit watch state (watching/planned/completed/paused/dropped);
   *  null/absent = derived, the library then classifies from progress. */
  watch_status?: string | null;
  /** AniList id of a releasing sequel of this Completed show the user does not follow. */
  new_season_anilist_id?: number | null;
  /** The user's own score (0-10, half steps) and note. */
  user_score?: number | null;
  user_note?: string | null;
}

export interface GenreStat {
  genre: string;
  count: number;
}

export interface GenreCardSeries {
  title: string;
  cover_url: string | null;
}

export interface GenreCard {
  /** The genre, or the AniList tag for `getTagCards`. */
  genre: string;
  /** Watched episodes (manga: chapters read) across every show carrying this label. */
  count: number;
  /** Manga only: novel volumes read, for novels counted in volumes. */
  volumes?: number;
  show_count: number;
  /** count / watched episodes of the whole taste corpus, 0-1 (labels overlap). */
  share: number;
  top_series: GenreCardSeries[];
}

export interface TypeStat {
  kind: string;
  count: number;
}

export interface WatchSummary {
  followed_series: number;
  distinct_anime: number;
  episodes_watched: number;
  episodes_total: number;
  episodes_watched_external: number;
  /** "Ya vistas" titles with no catalog episode count and no real marks (add 0). */
  titles_without_episode_data: number;
  airing_followed: number;
  pending_to_watch: number;
  backlog_want: number;
}

export interface SeriesGraphNode {
  id: number;
  title: string;
  cover_url: string | null;
  genres: string[];
  kind: string | null;
}

export interface DayCount {
  day: string;
  count: number;
}

export interface TitleCount {
  title: string;
  count: number;
}

export interface DustyEntry {
  title: string;
  last_seen_at: string;
}

export interface BingeRecord {
  day: string | null;
  count: number;
  top_series: string[];
}

export interface HourCount {
  hour: number;
  count: number;
}

export interface EraCount {
  decade: number;
  count: number;
}

export interface WatchInsights {
  estimated_minutes_tracked: number;
  estimated_minutes_external: number;
  estimated_minutes_share: number;
  external_titles_estimated: number;
  external_titles_total: number;
  avg_episodes_per_series: number;
  followed_airing: number;
  followed_finished: number;
  discarded: number;
  want: number;
  watched_externally: number;
  top_series: TitleCount[];
  marks_by_day: DayCount[];
  marks_tracked_since: string | null;
  backlog_episodes: number;
  backlog_minutes: number;
  top_studios: TitleCount[];
  era_distribution: EraCount[];
}

export interface PopularityBias {
  average_popularity: number | null;
  normalized_score: number | null;
  percentile: number | null;
}

export interface YearlyActivity {
  year: number;
  days: DayCount[];
}

export interface SwipeCard {
  title: string;
  url: string;
  poster_url: string | null;
  kind: string;
  matched_genre: string | null;
  /** The catalog row the deck picked this card from (facts, genres, banner). */
  catalog?: CatalogAnime | null;
}

export type SwipeDecision = "Seen" | "Want" | "Discard";

// One entry in the Descubrir swipe-history strip. `decision` is derived live
// from the row's classification flags on the backend ("seen"|"want"|
// "discard"|"none"), so a reclassify in between is reflected on next read.
export interface SwipeHistoryItem {
  series_id: number;
  title: string;
  poster_url: string | null;
  // series.url — lets Descubrir.tsx clear this card from its client-side
  // decided-set (decidedUrlsRef) when it legitimately returns to the deck.
  url: string;
  decision: "seen" | "want" | "discard" | "none";
}

// The Descubrir deck's user-configured genre/format bans (global, not
// per-site). No hardcoded baseline exclusion — purely user-driven.
export interface DeckBans {
  genres: string[];
  formats: string[];
  hide_upcoming: boolean;
  status_data_synced: boolean;
  min_start_date: number | null;
  max_start_date: number | null;
  min_score: number | null;
}

export type LinkOutcome =
  | { type: "Linked"; url: string; episodes: number }
  | { type: "NoMatch" }
  | { type: "AlreadyLinked" };

// Mirrors the backend's `Classification` enum (src-tauri/src/commands.rs) —
// the target state for `reclassify_series`, the universal "de-classify /
// move between lists" inverse. Plain Rust variant names on the wire, same
// convention as `SwipeDecision`.
export type Classification = "None" | "Want" | "Discarded" | "WatchedExternally";

export interface GenreAffinity {
  genre: string;
  score: number;
}

export interface SiteSummary {
  id: string;
  name: string;
  default_base_url: string;
}

export interface SiteSwitchResult {
  site: SiteSummary;
  is_first_time: boolean;
}

export interface CatalogAnime {
  id: number;
  title: string;
  cover_url: string | null;
  banner_url?: string | null;
  format: string | null;
  genres: string[];
  episodes: number | null;
  average_score: number | null;
  popularity: number | null;
  url: string;
  /** The first isMain studio's name, when AniList has one; co-productions
   *  with multiple mains only keep the first — an approximation, not
   *  exhaustive credit data. */
  studio: string | null;
  title_romaji?: string | null;
  title_english?: string | null;
  /** AniList's vocabulary: RELEASING / FINISHED / NOT_YET_RELEASED /
   *  CANCELLED / HIATUS. */
  status?: string | null;
  /** Minutes per episode. */
  duration?: number | null;
  /** Premiere date, unix seconds (midnight UTC). */
  start_date?: number | null;
  next_airing_at?: number | null;
  next_episode?: number | null;
  tags?: CatalogTag[];
}

export interface CatalogTag {
  name: string;
  rank: number;
}

export interface SeriesSiteInfo {
  site_name: string | null;
  /** The site's own synopsis (usually Spanish). */
  synopsis: string | null;
}

export interface RelatedAnime {
  anilist_id: number;
  /** AniList relation type as-is (PREQUEL, SEQUEL, SIDE_STORY, ...). */
  relation_type: string;
  title: string;
  cover_url: string | null;
  format: string | null;
  year: number | null;
  /** Known to be out: AniList says so, or its date has passed. */
  released: boolean;
  url: string;
  /** The user's own row for this title, to open it here; null if none. */
  series: Series | null;
  followed: boolean;
  watched: boolean;
}

/** A show seen to its end (event `show-finished`; null takes it back). */
export interface FinishedShow {
  series_id: number;
  title: string;
  cover_url: string | null;
  episodes: number;
  /** Since the first episode marked; null when it was all on one day. */
  days: number | null;
  user_score: number | null;
  /** Out and not watched yet. */
  sequel: RelatedAnime | null;
}

export interface AnimeExtras {
  /** Raw AniList markup — always go through parseDescription. */
  description: string | null;
  relations: RelatedAnime[];
  /** The title with its prequels and sequels, as they came out; empty under three. */
  saga: RelatedAnime[];
  /** Validated by the backend; only youtube / dailymotion. */
  trailer: Trailer | null;
  /** AniList could not be asked: offer a retry instead of "no synopsis". */
  unavailable: boolean;
}

export interface Trailer {
  site: "youtube" | "dailymotion";
  id: string;
}

export interface CatalogPage {
  items: CatalogAnime[];
  has_next_page: boolean;
  total_synced: number;
  total_matching: number;
}

export interface CatalogFilter {
  search?: string;
  genres?: string[];
  format?: string;
  min_score?: number;
  max_score?: number;
  min_start_date?: number;
  max_start_date?: number;
  status?: string;
  sort?: string;
  episodes?: string;
  studio?: string;
  hide_watched?: boolean;
}

export interface CatalogFacets {
  genres: string[];
  formats: string[];
  studios: string[];
}

export interface CatalogSyncProgress {
  synced: number;
  total: number;
}

export interface BackupStatus {
  configured: boolean;
  connected: boolean;
  last_at: string | null;
  size_bytes: number | null;
  last_error: string | null;
}

export type SyncTransport = "off" | "folder" | "drive" | "pair";

export interface SyncReport {
  local_changes: number;
  remote_changes: number;
  applied: number;
  materialized: number;
  skipped: number;
  at: number;
}

export interface PairDevice {
  id: string;
  name: string;
  online: boolean;
}

/** Devices joined with a code. The host showed it; a client typed it. */
export interface PairStatus {
  role: "none" | "host" | "client";
  name: string;
  devices: PairDevice[];
  code: { code: string; seconds_left: number; address: string | null } | null;
}

export interface SyncStatus {
  transport: SyncTransport;
  folder: string | null;
  drive_connected: boolean;
  device_id: string;
  last_at: number | null;
  last_error: string | null;
  last_report: SyncReport | null;
  running: boolean;
}

export interface MonitorOption {
  id: string;
  name: string;
  index: number;
  is_primary: boolean;
  width: number;
  height: number;
}

/** Opening and credits in the viewer windows. */
export type SkipMode = "off" | "button" | "auto";

export interface PlayerSettings {
  monitor: string | null;
  fullscreen: boolean;
  clean: boolean;
  adblock: boolean;
  skip: SkipMode;
  /** At the end of an episode. */
  next: SkipMode;
  ads_blocked: number;
}

export interface ListEntryMeta {
  series_id: number;
  anilist_id: number | null;
  score: number | null;
  format: string | null;
  status: string | null;
  episodes: number | null;
  start_date: number | null;
  studio: string | null;
  popularity: number | null;
  genres: string[];
  cover_url: string | null;
  /** It continues a story of which nothing has been watched. */
  after_unwatched: boolean;
}

export interface NextAir {
  episode: number;
  air_at: number;
  estimated: boolean;
}

export interface DownloadBatch {
  queued: number;
}

/** How far an unseen episode was watched in a viewer window. */
export interface WatchPosition {
  episode_id: number;
  seconds: number;
  duration: number;
}

/** Payload of `episode-finished`: the end of an episode in a viewer window. */
export interface FinishedEpisode {
  series_id: number;
  number: string;
  title: string;
  cover_url: string | null;
  next_number: string | null;
  next_url: string | null;
  next_episode_id: number | null;
  /** The next one is on disk: it opens in the player of the app. */
  next_downloaded: boolean;
  window: string;
}

/** An episode in the player of the downloaded ones (`player_episode`). */
export interface PlayerEpisode extends FinishedEpisode {
  url: string;
  path: string;
  /** Address of the video where the engine does not take the file itself (Linux, macOS). */
  stream: string | null;
  /** Followed and not seen: there is something to ask at its end. */
  asks: boolean;
  /** Seconds, and length of the video it was left in. */
  left_at: [number, number] | null;
  end: SkipMode;
  /** The next one is downloaded, but only the computer's own player can show it (a `.ts` on Windows). */
  next_outside: boolean;
}

export interface SkipSegment {
  kind: "op" | "ed" | "recap";
  start: number;
  end: number;
  /** Length of the video it was timed on. */
  length: number;
  mixed: boolean;
}

export interface PlayerTimes {
  segments: SkipSegment[];
  /** AniSkip answered for a video of this length: only then may times of another length skip alone. */
  verified: boolean;
  skip: SkipMode;
  credits: number | null;
  /** From when the next episode may start by itself. */
  next_from: number;
}

/** Payload of `episode-answered`: the question at the end, answered over the video. */
export interface EndAnswer {
  episode: FinishedEpisode;
  choice: "next" | "seen" | "no";
}

/** Words of that question, which the page of the viewer window draws. */
export interface EndLabels {
  title: string;
  next: string;
  seen: string;
  no: string;
}

/** Words of the page a viewer window shows when its site does not open. */
export interface ErrorLabels {
  title: string;
  text: string;
  retry: string;
}

export interface RecapShow {
  title: string;
  cover_url: string | null;
  /** Episodes or chapters. */
  count: number;
  minutes: number;
}

/** The year in review (`Db::year_recap`). */
export interface YearRecap {
  year: number;
  episodes: number;
  minutes: number;
  shows: number;
  /** Episodes marked many at a time: from before, left out of everything else. */
  noted: number;
  active_days: number;
  longest_streak: number;
  /** First day of that run. */
  streak_start: string | null;
  months: number[];
  /** One per day of the year. */
  days: number[];
  /** From Monday. */
  weekdays: number[];
  /** By hour of the day; empty when too few marks say when it was. */
  hours: number[];
  busiest_day: { day: string; episodes: number; shows: number } | null;
  /** Most episodes of one show in a day. */
  marathon: { title: string; cover_url: string | null; day: string; episodes: number } | null;
  top: RecapShow[];
  /** More about the first of `top`. */
  favourite: { banner_url: string | null; first_day: string; last_day: string; days: number } | null;
  genres: { genre: string; episodes: number }[];
  genre_count: number;
  studio: { name: string; shows: number; episodes: number } | null;
  finished: number;
  started: number;
  /** `value`: the year it came out. */
  oldest: RecapFind | null;
  /** `value`: people who have it on AniList. */
  gem: RecapFind | null;
  best_scored: { title: string; cover_url: string | null; score: number }[];
  previous: { episodes: number; minutes: number } | null;
  /** What was watched and read, most watched first. */
  covers: string[];
  chapters: number;
  manga_titles: number;
  top_manga: RecapShow[];
}

export interface RecapFind {
  title: string;
  cover_url: string | null;
  value: number;
}
