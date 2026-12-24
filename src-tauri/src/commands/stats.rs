use super::heavy_reads::{self, answer};
use super::*;

// Every command below is intentionally **not** scoped to the active site —
// Estadísticas reflects the whole library across every site you use, not
// whichever one happens to be active (see `Db::get_watch_summary`'s doc
// comment). `get_genre_stats`/`get_type_stats` here are the Estadísticas
// versions; the swipe deck's own per-site `get_genre_affinity` is unrelated
// and untouched.

#[tauri::command]
pub async fn get_genre_stats(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::GENRE_STATS, 0)
}

#[tauri::command]
pub async fn get_dusty_watchlist(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::DUSTY, 0)
}

#[tauri::command]
pub async fn get_genre_cards(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::GENRE_CARDS, 0)
}

/// How many tag cards "Por género" shows next to the genre cards.
pub(super) const TAG_CARDS_LIMIT: usize = 24;

#[tauri::command]
pub async fn get_tag_cards(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::TAG_CARDS, 0)
}

#[tauri::command]
pub async fn get_type_stats(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::TYPE_STATS, 0)
}

#[tauri::command]
pub async fn get_watch_summary(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::SUMMARY, 0)
}

/// Local watch-insights block for Estadísticas (time watched, funnel, top
/// series, marks-by-day) — pure SQL, no network, see
/// `docs/superpowers/specs/2026-07-13-stats-new-metrics-design.md`.
#[tauri::command]
pub async fn get_watch_insights(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::INSIGHTS, 0)
}

/// Binge record — the single day the user marked the most episodes seen in one
/// sitting. Pure SQL, no network; see `Db::get_binge_record`.
#[tauri::command]
pub async fn get_binge_record(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::BINGE, 0)
}

/// Average days to finish a franchise across finished franchises with real seen episodes.
/// Returns null when no qualifying franchises exist.
#[tauri::command]
pub async fn get_avg_completion_days(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::AVG_COMPLETION, 0)
}

/// Full-year activity heatmap for Estadísticas — GitHub-contributions-style
/// grid with year selector. New additive command; does not touch the existing
/// 30-day chart.
#[tauri::command]
pub async fn get_yearly_activity(state: State<'_, AppState>, year: i32) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::YEARLY_ACTIVITY, i64::from(year))
}

/// Distinct years (local time) that have at least one seen episode, descending.
/// Always includes the current year so the year selector is never empty.
#[tauri::command]
pub async fn get_activity_years(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::ACTIVITY_YEARS, 0)
}

/// Followed series with genres/kind/cover, for the 3D relationship graph.
/// The frontend builds the root/hub/link structure from this flat list.
#[tauri::command]
pub async fn get_stats_graph(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::GRAPH, 0)
}

/// 24-hour distribution of when episodes are marked seen (0-23), zero-filled.
/// Pure SQL, no network — see `Db::get_hourly_distribution`.
#[tauri::command]
pub async fn get_hourly_distribution(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::HOURLY, 0)
}

/// Mainstream vs underground taste score — average AniList popularity of
/// followed series linked to the catalog, normalized to 0-10. Cross-site
/// canonical dedup via `canon_key`. Returns `None` fields when fewer than
/// 3 linked followed series exist.
#[tauri::command]
pub async fn get_popularity_bias(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::POPULARITY, 0)
}

/// The year in review. Memory keeps one year: the screen only ever shows one.
#[tauri::command]
pub async fn get_year_recap(state: State<'_, AppState>, year: i32) -> Result<tauri::ipc::Response, String> {
    answer(&state, &heavy_reads::RECAP, i64::from(year))
}
