use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub url: String,
    pub cover_url: Option<String>,
    pub is_airing: bool,
    pub followed: bool,
    /// Unix timestamp of the next episode's release, parsed from the airing
    /// listing's `data-rlsdt` attribute (see `SiteAdapter::parse_airing`).
    /// Only ever fresh for series currently on the airing listing — scan-owned,
    /// like `followed`, and written by `Db::upsert_series`. `None` for series
    /// that have never been seen on the airing listing, or whose card carried
    /// no countdown span.
    #[serde(default)]
    pub next_episode_at: Option<i64>,
    /// The site's own reported episode count for this series (the `.sb` badge
    /// on its airing card), scan-owned like `next_episode_at`. `None` when
    /// the badge is missing or non-numeric (e.g. `"??"`).
    #[serde(default)]
    pub site_episode_count: Option<i64>,
    /// `next_episode_at` was extrapolated by the app (e.g. animeytx: last aired
    /// slot + one week) instead of published by the site. Scan-owned like
    /// `next_episode_at`; an AniList date replaces it and clears the flag.
    #[serde(default)]
    pub next_episode_estimated: bool,
}

/// One airing series plus its parsed first-episode date, for the "Esta
/// temporada" filter (`list_airing_season`). Kept as its own struct rather
/// than adding a field to `Series` — `Series` is the scan-owned shared model
/// with many callers/fixtures, and this timestamp is derived read-side from
/// `episodes.released_at`, not scan-owned. See
/// docs/superpowers/specs/2026-07-13-airing-this-season-design.md.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiringItem {
    pub series: Series,
    /// Unix timestamp (UTC midnight) of the series' lowest-numbered episode's
    /// release date, parsed via `dates::parse_spanish_date`. `None` when the
    /// series has no scraped episodes yet or its first episode's
    /// `released_at` didn't parse — most airing series fall in this bucket
    /// (episodes are only scraped on-demand, see [[project-scraping-scope]]),
    /// so `None` here means "unknown", not "old".
    #[serde(default)]
    pub first_episode_at: Option<i64>,
    /// Wide landscape banner URL (typically from AniList `bannerImage`)
    /// for hero spotlight displays.
    #[serde(default)]
    pub banner_url: Option<String>,
    /// Average score (0-100 scale from AniList catalog) for ranking top anime.
    #[serde(default)]
    pub score: Option<f64>,
    #[serde(default)]
    pub next_episode_estimated: bool,
}

/// The lowest-numbered unseen episode of a followed series (`LibraryItem`'s
/// "resume here" affordance) — same ordering `list_series_episodes` uses
/// (`CAST(number AS INTEGER) ASC, id ASC`), so this can never disagree with
/// what `SeriesDetail` shows as "next".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NextEpisode {
    pub id: i64,
    pub number: String,
    pub title: Option<String>,
    pub url: String,
}

/// A followed series plus its episode counts, for the library view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryItem {
    pub series: Series,
    pub total_episodes: i64,
    pub seen_episodes: i64,
    /// Insertion timestamp (`datetime('now')`, ISO 8601) of the most recently
    /// scraped episode — used to sort "recently active" first. Not the
    /// episode's air date (that's free-text and not reliably sortable).
    pub last_added: Option<String>,
    /// Lowest-numbered unseen episode, or `None` when every episode is seen
    /// (or there are none). Library view's "▶ Episodio n" affordance.
    #[serde(default)]
    pub next_episode: Option<NextEpisode>,
    /// `MAX(episodes.seen_at)` — when the user last marked an episode of
    /// this series seen (not when it was scraped; see `episodes.seen_at`).
    /// Drives "Viendo"/"Completadas" most-recent-first ordering.
    #[serde(default)]
    pub last_watched_at: Option<String>,
    /// Mirrors `series.watched_externally` — set by a catalog "Ya lo vi"
    /// swipe (`decide_catalog_card`'s Seen decision), which never scrapes
    /// episodes. Lets the frontend classify a zero-episode row as
    /// "Completadas" instead of reading it as an empty/errored followed
    /// series. See docs/superpowers/specs/2026-07-12-ya-lo-vi-library-visibility-design.md.
    #[serde(default)]
    pub watched_externally: bool,
    /// `series.kind` ("TV"/"MOVIE"/"Pelicula"/"OVA"/"ONA"/"SPECIAL"/site
    /// quality tags like "4K"/"Blu-Ray"/`None`). Raw/unnormalized — the
    /// frontend buckets the messy values (see the library-filters design
    /// doc), this is just a passthrough of the column.
    #[serde(default)]
    pub kind: Option<String>,
    /// This series' rows from `series_genres`, sorted by genre. Empty when
    /// genres haven't been backfilled yet for this series.
    #[serde(default)]
    pub genres: Vec<String>,
    /// Only populated for series linked to an AniList catalog row
    /// (`anilist_id` set) — scraped-only followed series have no native
    /// studio data and this stays `None`.
    #[serde(default)]
    pub studio: Option<String>,
    /// AniList's total episode count (`anilist_catalog.episodes`), or `None`
    /// when unlinked or still airing without an established episode total.
    #[serde(default)]
    pub catalog_episodes: Option<i64>,
    /// AniList's airing status (`anilist_catalog.status`, e.g. "RELEASING",
    /// "FINISHED", "NOT_YET_RELEASED", "CANCELLED", "HIATUS"), or `None` when
    /// unlinked.
    #[serde(default)]
    pub catalog_status: Option<String>,
    /// The user's explicit watch state (`series.watch_status`) for the show, `None` when it is
    /// derived (the library then classifies it from progress as before).
    #[serde(default)]
    pub watch_status: Option<String>,
    /// AniList id of a RELEASING/HIATUS sequel of a Completed show that the user does not follow.
    #[serde(default)]
    pub new_season_anilist_id: Option<i64>,
    /// The user's own score (0-10, half steps) and note, from the show's canonical group.
    #[serde(default)]
    pub user_score: Option<f64>,
    #[serde(default)]
    pub user_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Episode {
    pub id: i64,
    pub series_id: i64,
    pub number: String,
    pub title: Option<String>,
    pub url: String,
    pub released_at: Option<String>,
    pub seen: bool,
    /// Local filesystem path to the downloaded video file, set by
    /// `download_episode` and cleared when the episode is marked seen
    /// (auto-cleanup) or manually deleted.
    #[serde(default)]
    pub download_path: Option<String>,
    /// Current download state: "downloading", "downloaded", "failed", or
    /// NULL (not downloaded). Drives the UI's download button/badge.
    #[serde(default)]
    pub download_status: Option<String>,
}

/// A completed-anime card scraped off a genre-listing page (a `.bsx` card
/// carrying a `.status.Completed` div). Also doubles as the swipe-mode UI's
/// card payload as-is — the swipe deck shows exactly what the adapter parses
/// off the listing page, no separate shape needed (the frontend calls this
/// same payload a `SwipeCard`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FinishedCard {
    pub title: String,
    pub url: String,
    pub poster_url: Option<String>,
    pub kind: String,
    /// Which genre archive this card was found under — only known/set by
    /// `discover_swipe_card` (which is the one place a genre is picked
    /// before scraping), `None` everywhere else `FinishedCard` is built.
    #[serde(default)]
    pub matched_genre: Option<String>,
}

/// Parsed from a series detail page (`/tv/{slug}/`) — the only place a
/// series' *complete* genre set and authoritative type ("Tipo:") are
/// available; listing cards only imply the one genre archive they were
/// found under.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesDetail {
    pub genres: Vec<String>,
    pub kind: Option<String>,
    pub synopsis: Option<String>,
}

/// Aggregate watch counts for the stats dashboard, all scoped to a single
/// `source_id` and to `followed=1` series (except `backlog_want`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WatchSummary {
    /// Kept for compatibility (still used by the graph/other callers); no
    /// longer drives a "en seguimiento" tile — see `airing_followed`.
    pub followed_series: i64,
    /// Distinct animes among followed/watched-externally series, collapsing
    /// seasons of the same show into one (see `db::franchise_key`).
    #[serde(default)]
    pub distinct_anime: i64,
    pub episodes_watched: i64,
    /// Completion denominator, on the same base as
    /// `episodes_watched + episodes_watched_external` (followed, really seen
    /// or "Ya vistas" franchises; see `Db::get_watch_summary`).
    pub episodes_total: i64,
    /// Episodes attributed to "Ya vistas" (`watched_externally=1`) series via
    /// the catalog's episode count — only the per-franchise remainder above
    /// the real marks (see `Db::get_watch_summary`).
    #[serde(default)]
    pub episodes_watched_external: i64,
    /// "Ya vistas" franchises with neither a catalog episode count nor any
    /// real mark: they add 0 episodes and 0 minutes, so the UI flags them.
    #[serde(default)]
    pub titles_without_episode_data: i64,
    /// Followed series still airing (`followed=1 AND is_airing=1`) — the
    /// "Siguiendo en emisión" tile.
    #[serde(default)]
    pub airing_followed: i64,
    /// Followed series with at least one unseen episode — the real
    /// "Pendientes de ver" backlog.
    #[serde(default)]
    pub pending_to_watch: i64,
    /// The `Quiero ver` wishlist from Descubrir (`backlog_status='want'`),
    /// unrelated to episodes actually pending. Surfaced under its own
    /// unambiguous label.
    pub backlog_want: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenreStat {
    pub genre: String,
    pub count: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenreCardSeries {
    pub title: String,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenreCard {
    /// The genre — or, for `get_tag_cards`, the AniList tag — this card is about.
    pub genre: String,
    /// Watched episodes across every show carrying this label.
    pub count: i64,
    /// How many (canonical) shows carry this label.
    pub show_count: i64,
    /// `count` over the watched episodes of the whole taste corpus (each show
    /// once), 0.0-1.0. Labels overlap, so shares do not sum to 1.
    pub share: f64,
    pub top_series: Vec<GenreCardSeries>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeStat {
    pub kind: String,
    pub count: i64,
}

/// One genre's affinity score (see `Db::get_genre_affinity`), for surfacing
/// "your favorite genres" in the swipe UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenreAffinity {
    pub genre: String,
    pub score: f64,
}

/// One followed series' graph-relevant fields, for the 3D relationship graph
/// (`get_stats_graph`) — the frontend builds the root/hub/link structure from
/// this flat list itself, no hub-aggregation duplicated here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesGraphNode {
    pub id: i64,
    pub title: String,
    pub cover_url: Option<String>,
    pub genres: Vec<String>,
    pub kind: Option<String>,
}

/// One calendar day's episode-marking count, e.g. `{"2026-07-13", 160}` — see
/// `Db::marks_by_day`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DayCount {
    pub day: String,
    pub count: i64,
}

/// One series' watched-episode count, e.g. `{"One Piece: Arco de Elbaph",
/// 114}` — see `Db::top_series_by_episodes_watched`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TitleCount {
    pub title: String,
    pub count: i64,
}

/// A followed series that has gone quiet — no episode marked seen in 90+ days.
/// Returned by `Db::get_dusty_watchlist`. Canonical across sites (deduped via
/// `canon_key`), so the same show followed on two sites appears once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DustyEntry {
    pub title: String,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EraCount {
    pub decade: i32,
    pub count: i64,
}

/// One day's binge record: the calendar day with the highest episode-marking
/// count and that count. Mirrors the day-bucket query in `get_watch_insights`
/// (localtime conversion, see that function's comment for why).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BingeRecord {
    pub day: Option<String>,
    pub count: i64,
    #[serde(default)]
    pub top_series: Vec<String>,
}

/// One hour's episode-marking count, e.g. `{ hour: 14, count: 42 }` — see
/// `Db::get_hourly_distribution`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HourCount {
    pub hour: i64,
    pub count: i64,
}

/// One full calendar year of daily episode-mark counts — the GitHub-style
/// heatmap for Estadísticas. Mirrors the zero-fill principle of
/// `WatchInsights.marks_by_day` but across 365/366 days.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YearlyActivity {
    pub year: i32,
    pub days: Vec<DayCount>,
}

/// Local-only watch metrics for the Estadísticas "Resumen" block — see the
/// design doc `docs/superpowers/specs/2026-07-13-stats-new-metrics-design.md`.
/// Computed entirely from SQLite (no network) via `Db::get_watch_insights`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WatchInsights {
    /// Estimated minutes watched across followed series' seen episodes
    /// (`series.kind` -> `db::minutes_per_episode`).
    pub estimated_minutes_tracked: i64,
    /// Estimated minutes watched across "Ya vistas" (`watched_externally=1`)
    /// series that are linked to a catalog row with a known episode count.
    pub estimated_minutes_external: i64,
    /// Share of `estimated_minutes_tracked` that came from default format
    /// durations rather than known AniList catalog durations (0.0..=1.0).
    /// 0.0 when `estimated_minutes_tracked` is 0.
    pub estimated_minutes_share: f64,
    /// How many "Ya vistas" rows actually contributed to
    /// `estimated_minutes_external` (linked + catalog `episodes` non-NULL).
    pub external_titles_estimated: i64,
    /// Total "Ya vistas" rows, for an honest "{estimated} of {total}" caption.
    pub external_titles_total: i64,
    /// Mean episode count (all episodes, not just seen) across followed
    /// series.
    pub avg_episodes_per_series: f64,
    pub followed_airing: i64,
    pub followed_finished: i64,
    pub discarded: i64,
    pub want: i64,
    pub watched_externally: i64,
    /// Top series by watched-episode count, descending, capped at 8.
    pub top_series: Vec<TitleCount>,
    /// Days (within the last 30) that had at least one episode marked seen,
    /// chronological. Empty if `episodes.seen_at` has no data yet.
    pub marks_by_day: Vec<DayCount>,
    /// `MIN(DATE(seen_at))` across all episodes — earliest date the
    /// "marked seen" data goes back to, for the UI's honesty disclaimer.
    /// `None` when no episode has ever been marked seen.
    pub marks_tracked_since: Option<String>,
    pub backlog_episodes: i64,
    pub backlog_minutes: i64,
    pub top_studios: Vec<TitleCount>,
    pub era_distribution: Vec<EraCount>,
}

/// Mainstream vs underground taste score for Estadísticas — average AniList
/// popularity of followed series linked to the catalog, normalized to 0-10.
/// Uses cross-site canonical dedup via `canon_key` so the same show followed
/// on two sites counts once. Returns `None` when fewer than 3 linked followed
/// series exist (not enough data for a meaningful score).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PopularityBias {
    /// Average AniList popularity (0-700,000 scale) across canonical followed
    /// series that have a catalog link and a non-NULL popularity. `None` when
    /// fewer than 3 such series exist.
    pub average_popularity: Option<f64>,
    /// Normalized to 0-10 using ~70,000 as divisor (700,000 / 10). `None`
    /// mirrors `average_popularity`.
    pub normalized_score: Option<f64>,
    /// Percentile against the AniList catalog (0.0..=100.0): percentage of
    /// catalog titles with non-null popularity whose popularity is strictly
    /// below the user's average popularity. `None` mirrors `average_popularity`.
    pub percentile: Option<f64>,
}

/// Snapshot of cloud-backup state shown in Settings — whether Google
/// credentials were compiled in, whether the user connected their Drive,
/// and the last backup's timestamp/size.
#[derive(serde::Serialize)]
pub struct BackupStatus {
    pub configured: bool,
    pub connected: bool,
    pub last_at: Option<String>,
    pub size_bytes: Option<i64>,
    /// Message from the most recent *failed* backup attempt (manual or the
    /// opportunistic auto-backup after `refresh()`), or `None` if the last
    /// attempt succeeded / none has run yet. Auto-backup failures used to be
    /// swallowed entirely (`let _ = backup_now(...).await;`) — the user had
    /// no way to learn backups had silently stopped working (expired OAuth
    /// grant, Drive quota, network). Cleared on the next successful backup.
    pub last_error: Option<String>,
}

/// Result of importing the canonical library onto the active site: how many
/// stranded entries were searched, how many actually linked, and how many
/// couldn't be resolved (no anilist id, or no confident match on this site).
#[derive(Debug, Clone, Serialize)]
pub struct LibraryImportResult {
    pub total: usize,
    pub linked: usize,
    pub skipped: usize,
}

/// Per-entry progress for the library import (Tauri event
/// `library-import-progress`), so the UI can show "Trayendo X (i/total)".
#[derive(Debug, Clone, Serialize)]
pub struct LibraryImportProgress {
    pub done: usize,
    pub total: usize,
    pub title: String,
}

/// Information about a detected system display for episode playback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitorOption {
    pub id: String,
    pub name: String,
    pub index: usize,
    pub is_primary: bool,
    pub width: u32,
    pub height: u32,
}

fn default_true() -> bool {
    true
}

/// User preference for episode playback display and window state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerSettings {
    pub monitor: Option<String>,
    pub fullscreen: bool,
    /// Clean-player mode: hide everything but the player and a title bar.
    pub clean: bool,
    /// Advanced ad blocking via filter lists.
    #[serde(default = "default_true")]
    pub adblock: bool,
    /// Opening and credits: `off`, a `button`, or `auto`.
    #[serde(default)]
    pub skip: crate::skip_times::SkipMode,
    /// At the end of an episode: `off`, a `button` over the video, or `auto`matically the next one.
    #[serde(default)]
    pub next: crate::skip_times::SkipMode,
    /// Ad and tracker requests refused so far.
    #[serde(default)]
    pub ads_blocked: u64,
}

/// The year in review (`Db::year_recap`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct YearRecap {
    pub year: i32,
    pub episodes: i64,
    pub minutes: i64,
    pub shows: i64,
    /// Episodes marked many at a time: from before, left out of everything else.
    pub noted: i64,
    pub active_days: i64,
    pub longest_streak: i64,
    /// First day of that run.
    pub streak_start: Option<String>,
    /// Episodes in each month.
    pub months: [i64; 12],
    /// Episodes in each day of the year.
    pub days: Vec<i64>,
    /// From Monday.
    pub weekdays: Vec<i64>,
    /// Only the marks made from Pending, which say when it was watched; empty without enough of them.
    pub hours: Vec<i64>,
    pub busiest_day: Option<RecapDay>,
    /// Most episodes of one show in one day.
    pub marathon: Option<RecapMarathon>,
    pub top: Vec<RecapShow>,
    pub favourite: Option<RecapFavourite>,
    pub genres: Vec<RecapGenre>,
    /// Different genres watched, not only the first ones.
    pub genre_count: i64,
    pub studio: Option<RecapStudio>,
    /// Shows whose last episode was watched this year, and those started in it.
    pub finished: i64,
    pub started: i64,
    /// The one that came out longest ago and the least popular one, of the shows watched for real.
    pub oldest: Option<RecapFind>,
    pub gem: Option<RecapFind>,
    /// Best own scores of the shows watched this year.
    pub best_scored: Vec<RecapScored>,
    /// The year before, when there is something to compare with.
    pub previous: Option<RecapBefore>,
    /// Covers of what was watched and read, most watched first.
    pub covers: Vec<String>,
    pub chapters: i64,
    pub manga_titles: i64,
    pub top_manga: Vec<RecapShow>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecapMarathon {
    pub title: String,
    pub cover_url: Option<String>,
    pub day: String,
    pub episodes: i64,
}

/// More about the first show of the list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecapFavourite {
    pub banner_url: Option<String>,
    pub first_day: String,
    pub last_day: String,
    pub days: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecapStudio {
    pub name: String,
    pub shows: i64,
    pub episodes: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecapFind {
    pub title: String,
    pub cover_url: Option<String>,
    /// Year it came out, or people who have it on AniList.
    pub value: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecapScored {
    pub title: String,
    pub cover_url: Option<String>,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecapBefore {
    pub episodes: i64,
    pub minutes: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecapDay {
    pub day: String,
    pub episodes: i64,
    pub shows: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecapShow {
    pub title: String,
    pub cover_url: Option<String>,
    /// Episodes or chapters.
    pub count: i64,
    pub minutes: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecapGenre {
    pub genre: String,
    pub episodes: i64,
}

/// One sync cycle's outcome, returned by [`sync_now`] and stored in
/// `sync_last_report`.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SyncReport {
    pub local_changes: usize,
    pub remote_changes: usize,
    pub applied: usize,
    pub materialized: usize,
    pub skipped: usize,
    pub at: i64,
}

/// Snapshot of device-sync state shown in Settings.
#[derive(serde::Serialize, Clone, Debug)]
pub struct SyncStatus {
    /// `"off"`, `"folder"`, `"drive"` or `"pair"`.
    pub transport: String,
    pub folder: Option<String>,
    pub drive_connected: bool,
    pub device_id: String,
    pub last_at: Option<i64>,
    pub last_error: Option<String>,
    pub last_report: Option<SyncReport>,
    pub running: bool,
}

/// The code on screen for another device to join.
#[derive(serde::Serialize, Clone, Debug)]
pub struct PairCode {
    pub code: String,
    pub seconds_left: u64,
    /// To type by hand when the network does not let the other device find this one.
    pub address: Option<String>,
}

#[derive(serde::Serialize, Clone, Debug)]
pub struct PairDevice {
    pub id: String,
    pub name: String,
    pub online: bool,
}

/// The devices joined with a code (`commands/pair.rs`).
#[derive(serde::Serialize, Clone, Debug)]
pub struct PairStatus {
    /// `"none"`, `"host"` (it showed the code) or `"client"` (it typed it).
    pub role: String,
    pub name: String,
    pub devices: Vec<PairDevice>,
    pub code: Option<PairCode>,
}

/// Extended metadata for Discover list entries, joining series with catalog data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListEntryMeta {
    pub series_id: i64,
    pub anilist_id: Option<i64>,
    pub score: Option<i64>,
    pub format: Option<String>,
    pub status: Option<String>,
    pub episodes: Option<i64>,
    pub start_date: Option<i64>,
    pub studio: Option<String>,
    pub popularity: Option<i64>,
    pub genres: Vec<String>,
    pub cover_url: Option<String>,
    /// It continues a story of which nothing has been watched.
    pub after_unwatched: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_json_roundtrips() {
        let s = Series {
            id: 1,
            slug: "baki-dou".into(),
            title: "Baki-dou".into(),
            url: "https://wwv.animeytx.net/tv/baki-dou/".into(),
            cover_url: Some("https://x/img.jpg".into()),
            is_airing: true,
            followed: false, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let j = serde_json::to_string(&s).unwrap();
        let back: Series = serde_json::from_str(&j).unwrap();
        assert_eq!(s, back);
    }

    #[test]
    fn airing_item_json_roundtrips() {
        let item = AiringItem {
            series: Series {
                id: 1,
                slug: "baki-dou".into(),
                title: "Baki-dou".into(),
                url: "https://wwv.animeytx.net/tv/baki-dou/".into(),
                cover_url: None,
                is_airing: true,
                followed: false,
                next_episode_at: None,
                site_episode_count: None, next_episode_estimated: false,
            },
            first_episode_at: Some(1_780_000_000),
            banner_url: Some("https://s4.anilist.co/banner.jpg".into()),
            score: Some(85.5),
            next_episode_estimated: false,
        };
        let j = serde_json::to_string(&item).unwrap();
        let back: AiringItem = serde_json::from_str(&j).unwrap();
        assert_eq!(item, back);
    }

    #[test]
    fn episode_json_roundtrips() {
        let e = Episode {
            id: 5,
            series_id: 1,
            number: "1x05".into(),
            title: Some("Ep 5".into()),
            url: "https://wwv.animeytx.net/episodio/baki-dou-5/".into(),
            released_at: None,
            seen: false,
            download_path: None,
            download_status: None,
        };
        let j = serde_json::to_string(&e).unwrap();
        let back: Episode = serde_json::from_str(&j).unwrap();
        assert_eq!(e, back);
    }

    #[test]
    fn finished_card_json_roundtrips() {
        let c = FinishedCard {
            title: "Liar Game".into(),
            url: "https://wwv.animeytx.net/tv/liar-game/".into(),
            poster_url: Some("https://x/img.jpg".into()),
            kind: "TV".into(),
            matched_genre: Some("Drama".into()),
        };
        let j = serde_json::to_string(&c).unwrap();
        let back: FinishedCard = serde_json::from_str(&j).unwrap();
        assert_eq!(c, back);
    }

    #[test]
    fn series_graph_node_json_roundtrips() {
        let n = SeriesGraphNode {
            id: 1,
            title: "Baki-dou".into(),
            cover_url: Some("data:image/png;base64,abc".into()),
            genres: vec!["Seinen".into(), "Drama".into()],
            kind: Some("TV".into()),
        };
        let j = serde_json::to_string(&n).unwrap();
        let back: SeriesGraphNode = serde_json::from_str(&j).unwrap();
        assert_eq!(n, back);
    }

    #[test]
    fn series_detail_json_roundtrips() {
        let d = SeriesDetail {
            genres: vec!["Drama".into(), "Seinen".into()],
            kind: Some("TV".into()),
            synopsis: Some("...".into()),
        };
        let j = serde_json::to_string(&d).unwrap();
        let back: SeriesDetail = serde_json::from_str(&j).unwrap();
        assert_eq!(d, back);
    }

    #[test]
    fn list_entry_meta_json_roundtrips() {
        let m = ListEntryMeta {
            series_id: 42,
            anilist_id: Some(101),
            score: Some(85),
            format: Some("TV".into()),
            status: Some("RELEASING".into()),
            episodes: Some(12),
            start_date: Some(1_700_000_000),
            studio: Some("Mappa".into()),
            popularity: Some(50000),
            genres: vec!["Action".into(), "Fantasy".into()],
            cover_url: Some("https://example.com/cover.jpg".into()),
            after_unwatched: true,
        };
        let j = serde_json::to_string(&m).unwrap();
        let back: ListEntryMeta = serde_json::from_str(&j).unwrap();
        assert_eq!(m, back);
    }

    #[test]
    fn player_settings_json_roundtrips() {
        let p = PlayerSettings {
            monitor: Some("DISPLAY1".into()),
            fullscreen: true,
            clean: false,
            adblock: true,
            skip: crate::skip_times::SkipMode::Button,
            next: Default::default(),
            ads_blocked: 0,
        };
        let j = serde_json::to_string(&p).unwrap();
        let back: PlayerSettings = serde_json::from_str(&j).unwrap();
        assert_eq!(p, back);

        // Deserializing without `adblock` defaults to true for backwards compatibility.
        let old_json = r#"{"monitor":"DISPLAY1","fullscreen":true,"clean":false}"#;
        let from_old: PlayerSettings = serde_json::from_str(old_json).unwrap();
        assert_eq!(from_old, p);
    }
}
