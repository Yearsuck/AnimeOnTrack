//! What gets a new user going: the catalogue at launch, their list from another site, and the
//! "what have you seen?" cards.

use super::*;
use crate::db::{build_sagas, match_lines, search_sagas, ImportReport, StarterEra, StarterSaga};
use crate::library_export::{AnimeExport, LibraryExport};
use crate::list_import::{self, ListEntry};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// With an empty catalogue, get the ready-made one now instead of after the first scan: the first
/// screens search in it. Resolves once there is one (or it could not be had): the count.
#[tauri::command]
pub async fn prepare_catalog(app: AppHandle, state: State<'_, AppState>) -> Result<i64, String> {
    // Someone else (a sync, or an earlier call of this) may be at it.
    for _ in 0..600 {
        if !state.catalog_sync_running.swap(true, Ordering::SeqCst) {
            let _clear = crate::commands::follow::RunningGuard(&state.catalog_sync_running);
            let _ = super::catalog::try_snapshot_bootstrap(&app, &state).await;
            break;
        }
        if state.with_db(|db| Ok(db.catalog_count()?))? > super::catalog::BOOTSTRAP_MAX_EXISTING
            && state.with_db(|db| Ok(db.get_setting("catalog_sync_state")?.is_some()))?
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Ok(state.with_db(|db| Ok(db.catalog_count()?))?)
}

async fn sagas(state: &State<'_, AppState>) -> Result<Arc<Vec<StarterSaga>>, String> {
    let (version, count) = state.with_db(|db| Ok((db.catalog_meta_version()?, db.catalog_count()?)))?;
    if let Some(kept) = state.starter_cache.get(version, count) {
        return Ok(kept);
    }
    let rows = state.with_db(|db| Ok(db.starter_rows()?))?;
    let built = tauri::async_runtime::spawn_blocking(move || build_sagas(rows, chrono::Utc::now().timestamp()))
        .await
        .map_err(|e| e.to_string())?;
    Ok(state.starter_cache.put(version, count, built))
}

/// The cards with what the user already has marked on them.
fn with_mine(state: &State<'_, AppState>, found: Vec<StarterSaga>) -> Result<Vec<StarterSaga>, String> {
    let mine = state.with_db(|db| Ok(db.starter_mine()?))?;
    Ok(found
        .into_iter()
        .map(|mut saga| {
            saga.entries.iter_mut().for_each(|e| e.mine = mine.get(&e.id).cloned());
            saga
        })
        .collect())
}

const PAGE: usize = 60;

#[tauri::command]
pub async fn starter_sagas(
    state: State<'_, AppState>,
    query: String,
    era: StarterEra,
    page: usize,
) -> Result<Vec<StarterSaga>, String> {
    let all = sagas(&state).await?;
    let found = search_sagas(&all, &query, era).into_iter().skip(page * PAGE).take(PAGE).cloned().collect();
    with_mine(&state, found)
}

#[derive(Serialize)]
pub struct MatchedLines {
    /// The unsure ones first.
    pub found: Vec<StarterSaga>,
    /// How many of them only look like a line of the text.
    pub unsure: usize,
    pub missing: Vec<String>,
}

/// A pasted list, one title per line.
#[tauri::command]
pub async fn match_titles(state: State<'_, AppState>, text: String) -> Result<MatchedLines, String> {
    let all = sagas(&state).await?;
    let (found, unsure, missing) = tauri::async_runtime::spawn_blocking(move || {
        let mut got = match_lines(&all, &text);
        got.found.sort_by_key(|s| !got.unsure.contains(&s.id));
        (got.found.into_iter().cloned().collect::<Vec<_>>(), got.unsure.len(), got.missing)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(MatchedLines { found: with_mine(&state, found)?, unsure, missing })
}

/// Fill the gaps of a list read elsewhere: AniList ids, and the catalogue rows it needs.
async fn finish_list(state: &State<'_, AppState>, mut entries: Vec<ListEntry>) -> Result<Vec<AnimeExport>, String> {
    list_import::resolve_mal_ids(&mut entries).await.map_err(|e| e.to_string())?;
    let ids: Vec<i64> = entries.iter().filter_map(|e| e.anilist_id).collect();
    let unknown = state.with_db(|db| Ok(db.not_in_catalog(&ids)?))?;
    for chunk in unknown.chunks(500) {
        // Without them the titles still come in, only with no cover until the next sync.
        let Ok(rows) = crate::anilist::fetch_by_ids_multi(chunk).await else { break };
        state.with_db(|db| {
            let first = db.catalog_count()?;
            let items: Vec<_> = rows.iter().zip(first..).collect();
            Ok(db.upsert_catalog_anime_batch(&items)?)
        })?;
    }
    Ok(entries.into_iter().map(ListEntry::into_export).collect())
}

/// Reads the public list of a user of `anilist` or `mal`. It saves nothing: see [`add_titles`].
#[tauri::command]
pub async fn fetch_user_list(
    state: State<'_, AppState>,
    service: String,
    user: String,
) -> Result<Vec<AnimeExport>, String> {
    let name = list_import::user_name(&user).ok_or(list_import::NOT_FOUND)?;
    let entries = match service.as_str() {
        "anilist" => list_import::fetch_anilist(&name).await,
        "mal" => list_import::fetch_mal(&name).await,
        other => return Err(format!("unknown list service: {other}")),
    };
    finish_list(&state, entries.map_err(|e| e.to_string())?).await
}

/// Reads the file MyAnimeList exports (already unzipped). It saves nothing either.
#[tauri::command]
pub async fn read_mal_export(state: State<'_, AppState>, content: String) -> Result<Vec<AnimeExport>, String> {
    let entries = list_import::parse_mal_export(&content).map_err(|e| e.to_string())?;
    finish_list(&state, entries).await
}

/// Adds many titles at once, by the rules of a library import: it only adds. What is being watched
/// is then looked up on the site in the background.
#[tauri::command]
pub async fn add_titles(
    app: AppHandle,
    state: State<'_, AppState>,
    anime: Vec<AnimeExport>,
) -> Result<ImportReport, String> {
    let source_id = get_source_id(&state)?;
    let lib = LibraryExport { anime, manga: Vec::new() };
    let report = state.with_db(|db| Ok(db.import_library(source_id, &lib)?))?;
    crate::commands::follow::spawn_library_import(app);
    Ok(report)
}
