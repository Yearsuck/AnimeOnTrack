//! The user's own score and note (anime and manga) and their statistics.
//! Quick writes of one or a few rows; the stats are bounded indexed queries.

use super::*;
use crate::db::scores::{ScoreStats, UserReview};

#[tauri::command]
pub async fn set_series_score(state: State<'_, AppState>, series_id: i64, score: Option<f64>) -> Result<(), String> {
    Ok(state.with_db(|db| Ok(db.set_series_score(series_id, score)?))?)
}

#[tauri::command]
pub async fn set_series_note(state: State<'_, AppState>, series_id: i64, note: Option<String>) -> Result<(), String> {
    Ok(state.with_db(|db| Ok(db.set_series_note(series_id, note)?))?)
}

#[tauri::command]
pub async fn get_series_review(state: State<'_, AppState>, series_id: i64) -> Result<UserReview, String> {
    Ok(state.with_db(|db| Ok(db.get_series_review(series_id)?))?)
}

#[tauri::command]
pub async fn set_manga_score(state: State<'_, AppState>, manga_id: i64, score: Option<f64>) -> Result<(), String> {
    Ok(state.with_db(|db| Ok(db.set_manga_score(manga_id, score)?))?)
}

#[tauri::command]
pub async fn set_manga_note(state: State<'_, AppState>, manga_id: i64, note: Option<String>) -> Result<(), String> {
    Ok(state.with_db(|db| Ok(db.set_manga_note(manga_id, note)?))?)
}

#[tauri::command]
pub async fn get_manga_review(state: State<'_, AppState>, manga_id: i64) -> Result<UserReview, String> {
    Ok(state.with_db(|db| Ok(db.get_manga_review(manga_id)?))?)
}

#[tauri::command]
pub async fn anime_score_stats(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    super::heavy_reads::answer(&state, &super::heavy_reads::ANIME_SCORES, 0)
}

#[tauri::command]
pub async fn manga_score_stats(state: State<'_, AppState>) -> Result<ScoreStats, String> {
    Ok(state.with_db(|db| Ok(db.manga_score_stats()?))?)
}
