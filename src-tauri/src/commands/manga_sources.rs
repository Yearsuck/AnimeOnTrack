//! Per-title view of the chapter sources, and unlinking a wrong match.

use super::*;
use crate::manga::kind::SourceKind;
use crate::manga::source::MangaSource;

use super::manga::{is_asking, parse_languages, LANGUAGES_SETTING, SOURCE_TIMEOUT};
const MAX_QUERY_CHARS: usize = 200;
const MAX_ID_CHARS: usize = 200;

#[derive(Serialize)]
pub struct MangaSourceState {
    pub source: &'static str,
    /// The title was found there.
    pub found: bool,
    /// Unlinked by the user.
    pub blocked: bool,
    /// The last request to it failed.
    pub failed: bool,
    /// The source was asked for this title at least once (a match or a miss).
    pub searched: bool,
    /// The source has chapters in one of the reader's languages. When not, it is never asked.
    pub serves: bool,
    /// The entry was picked by the user.
    pub manual: bool,
    /// Being asked right now.
    pub asking: bool,
}

/// One entry a source offers for a typed search.
#[derive(Serialize)]
pub struct SourceCandidate {
    pub id: String,
    pub title: String,
}

/// Every source, in order of preference.
#[tauri::command]
pub async fn manga_sources(state: State<'_, AppState>, manga_id: i64) -> Result<Vec<MangaSourceState>, String> {
    Ok(state.with_db(|db| {
        let links = db.manga_source_links(manga_id)?;
        let mangadex = db.get_manga(manga_id)?.and_then(|m| m.mangadex_id);
        let languages = parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref());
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
                    searched: link.is_some_and(|l| l.searched_at.is_some() || l.source_manga_id.is_some())
                        || (kind == SourceKind::MangaDex && mangadex.is_some()),
                    serves: kind.serves(&languages),
                    manual: link.is_some_and(|l| l.manual && l.source_manga_id.is_some()),
                    asking: is_asking(manga_id, kind),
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

fn clean(text: &str, max_chars: usize, what: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > max_chars {
        return Err(format!("invalid {what}"));
    }
    Ok(text.to_string())
}

/// Search one source for a typed `query`: the candidates the user picks the title from.
#[tauri::command]
pub async fn manga_source_search(source: String, query: String) -> Result<Vec<SourceCandidate>, String> {
    let kind = SourceKind::parse(&source).ok_or_else(|| format!("unknown manga source '{source}'"))?;
    let query = clean(&query, MAX_QUERY_CHARS, "search")?;
    let found = tokio::time::timeout(SOURCE_TIMEOUT, kind.search(&query))
        .await
        .map_err(|_| "the source did not answer in time".to_string())?
        .map_err(|e| e.to_string())?;
    Ok(found.into_iter().map(|m| SourceCandidate { id: m.source_manga_id, title: m.title }).collect())
}

/// Take `source_manga_id` as the entry of `source` for the title, as picked by the user.
/// Refused when another followed title already holds that entry. The chapters come with the
/// next refresh of the title.
#[tauri::command]
pub async fn manga_set_source_match(
    state: State<'_, AppState>,
    manga_id: i64,
    source: String,
    source_manga_id: String,
) -> Result<(), String> {
    let kind = SourceKind::parse(&source).ok_or_else(|| format!("unknown manga source '{source}'"))?;
    let id = clean(&source_manga_id, MAX_ID_CHARS, "source entry")?;
    kind.validate_id(&id).map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp();
    let taken = state.with_db(|db| {
        if !db.get_manga(manga_id)?.is_some_and(|m| m.followed) {
            return Err(anyhow::anyhow!("manga {manga_id} is not followed").into());
        }
        Ok(!db.set_manual_source_match(manga_id, kind.id(), &id, now)?)
    })?;
    if taken {
        return Err("that entry already belongs to another followed title".into());
    }
    Ok(())
}
