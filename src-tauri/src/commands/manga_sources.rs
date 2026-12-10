//! Per-title view of the chapter sources, and unlinking a wrong match.

use super::*;
use crate::manga::kind::SourceKind;
use crate::manga::source::MangaSource;

#[derive(Serialize)]
pub struct MangaSourceState {
    pub source: &'static str,
    /// The title was found there.
    pub found: bool,
    /// Unlinked by the user.
    pub blocked: bool,
    /// The last request to it failed.
    pub failed: bool,
}

/// Every source, in order of preference.
#[tauri::command]
pub async fn manga_sources(state: State<'_, AppState>, manga_id: i64) -> Result<Vec<MangaSourceState>, String> {
    Ok(state.with_db(|db| {
        let links = db.manga_source_links(manga_id)?;
        let mangadex = db.get_manga(manga_id)?.and_then(|m| m.mangadex_id);
        Ok(SourceKind::ALL
            .into_iter()
            .map(|kind| {
                let link = links.iter().find(|l| l.source == kind.id());
                MangaSourceState {
                    source: kind.id(),
                    found: link.is_some_and(|l| l.source_manga_id.is_some())
                        || (kind == SourceKind::MangaDex && mangadex.is_some()),
                    blocked: link.is_some_and(|l| l.blocked),
                    failed: link.is_some_and(|l| l.last_failed_at.is_some()),
                }
            })
            .collect())
    })?)
}

/// `enabled = false` unlinks the source and removes its chapters.
#[tauri::command]
pub async fn manga_set_source(
    state: State<'_, AppState>,
    manga_id: i64,
    source: String,
    enabled: bool,
) -> Result<(), String> {
    let kind = SourceKind::parse(&source).ok_or_else(|| format!("unknown manga source '{source}'"))?;
    Ok(state.with_db(|db| Ok(db.set_manga_source_blocked(manga_id, kind.id(), !enabled)?))?)
}
