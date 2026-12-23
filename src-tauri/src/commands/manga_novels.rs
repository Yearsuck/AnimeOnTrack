//! Light-novel progress commands, and the AniList volume/chapter totals they count against.

use super::*;
use crate::anilist::manga_genres::fetch_manga_tags;
use crate::db::manga_novels::NovelItem;
use crate::db::manga_novels::NovelProgress;
use crate::db::Db;

/// Novels with no totals are asked again after this many days (AniList fills them in later).
const RETRY_TOTALS_AFTER_DAYS: i64 = 7;

/// Keeps the totals of a novel; other formats have none to keep.
pub(super) fn store_novel_totals(
    db: &Db,
    manga_id: i64,
    format: Option<&str>,
    volumes: Option<i64>,
    chapters: Option<i64>,
) -> anyhow::Result<()> {
    if format.is_some_and(|f| f.eq_ignore_ascii_case("NOVEL")) {
        db.set_novel_totals(manga_id, volumes, chapters)?;
    }
    Ok(())
}

/// Novels followed before totals existed, or whose AniList entry had none yet.
pub(super) async fn fill_novel_totals(state: &AppState) {
    let Ok(novels) = state.with_db(|db| Ok(db.novels_missing_totals(RETRY_TOTALS_AFTER_DAYS)?)) else {
        return;
    };
    for manga in novels {
        match fetch_manga_tags(manga.anilist_id, false).await {
            Ok(tags) => {
                let tags = tags.unwrap_or_default();
                let stored = state.with_db(|db| {
                    db.mark_manga_details_checked(manga.id)?;
                    store_novel_totals(db, manga.id, tags.format.as_deref(), tags.volumes, tags.chapters)?;
                    Ok(())
                });
                if let Err(e) = stored {
                    eprintln!("[manga] novel totals: {}: {e}", manga.id);
                }
            }
            Err(e) => {
                eprintln!("[manga] novel totals: {} ({}): {e}", manga.id, manga.title);
                break;
            }
        }
    }
}

/// Every followed novel with its progress (library cards, pending list).
#[tauri::command]
pub async fn manga_novels(state: State<'_, AppState>) -> Result<Vec<NovelItem>, String> {
    Ok(state.with_db(|db| Ok(db.list_novels()?))?)
}

/// One novel's progress; null for an unknown id.
#[tauri::command]
pub async fn manga_novel_progress(state: State<'_, AppState>, manga_id: i64) -> Result<Option<NovelProgress>, String> {
    Ok(state.with_db(|db| Ok(db.novel_progress(manga_id)?))?)
}

/// Sets the counter (a +1, an undo or a typed number) and returns the new state.
#[tauri::command]
pub async fn manga_novel_set_read(
    state: State<'_, AppState>,
    manga_id: i64,
    value: i64,
) -> Result<NovelProgress, String> {
    Ok(state.with_db(|db| Ok(db.set_novel_read(manga_id, value)?))?)
}

/// `unit` is `volume`, `chapter` or null for the one derived from the totals.
#[tauri::command]
pub async fn manga_novel_set_unit(
    state: State<'_, AppState>,
    manga_id: i64,
    unit: Option<String>,
) -> Result<NovelProgress, String> {
    Ok(state.with_db(|db| Ok(db.set_novel_unit(manga_id, unit.as_deref())?))?)
}
