//! Manga reading statistics command.

use super::*;
use crate::db::manga_stats::MangaStats;

/// One bounded set of indexed queries; async so it never runs on the main thread.
#[tauri::command]
pub async fn manga_stats(state: State<'_, AppState>, days: Option<i64>) -> Result<MangaStats, String> {
    Ok(state.with_db(|db| Ok(db.manga_stats(days)?))?)
}
