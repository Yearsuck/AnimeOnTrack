//! Manga reading statistics, and the background fill of the AniList facts they show.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::anilist::manga_facts::{fetch_manga_facts, BATCH};
use crate::models::YearlyActivity;

/// Everything the manga statistics page shows but the yearly heatmap. Kept in memory until
/// something is written (see `read_memo.rs`).
#[tauri::command]
pub async fn manga_stats(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    let now = chrono::Utc::now().timestamp();
    let json = state.with_db(|db| state.read_memo.json("manga_stats", db, 0, now, || Ok(db.manga_stats()?)))?;
    Ok(tauri::ipc::Response::new(json))
}

#[tauri::command]
pub async fn manga_activity_years(state: State<'_, AppState>) -> Result<Vec<i32>, String> {
    Ok(state.with_db(|db| Ok(db.manga_activity_years()?))?)
}

#[tauri::command]
pub async fn manga_yearly_activity(state: State<'_, AppState>, year: i32) -> Result<YearlyActivity, String> {
    Ok(state.with_db(|db| Ok(db.manga_yearly_activity(year)?))?)
}

/// The button of the page: fill the missing facts now and say how many titles were asked for.
#[tauri::command]
pub async fn fill_manga_facts(state: State<'_, AppState>) -> Result<usize, String> {
    fill_facts(&state).await.map_err(|e| e.to_string())
}

static FILLING_FACTS: AtomicBool = AtomicBool::new(false);

/// Ask AniList, in batches, for the facts of the titles that lack them. Runs after the
/// background details fill, so opening the page never waits for the network.
pub(super) async fn fill_facts(state: &AppState) -> anyhow::Result<usize> {
    if FILLING_FACTS.swap(true, Ordering::SeqCst) {
        return Ok(0);
    }
    let result = async {
        let ids = state.with_db(|db| Ok(db.manga_needing_facts()?))?;
        for batch in ids.chunks(BATCH) {
            let facts = fetch_manga_facts(batch).await?;
            state.with_db(|db| Ok(db.store_manga_facts(batch, &facts)?))?;
        }
        Ok(ids.len())
    }
    .await;
    FILLING_FACTS.store(false, Ordering::SeqCst);
    if let Err(e) = &result {
        crate::file_log::warn(&format!("manga facts from AniList: {e}"));
    }
    result
}
