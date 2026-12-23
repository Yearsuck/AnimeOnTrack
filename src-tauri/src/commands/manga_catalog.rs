//! Manga catalogue browsing (AniList): rails by sort/country/genre, the genre list and title
//! details. Answers are kept in `web_cache`: shown at once, refreshed behind when old.
//! Interactive priority: never waits, fails on the first 429 so the UI offers a retry.

use super::web_cache::{cached, store};
use crate::anilist::manga::{
    browse_home, browse_manga, fetch_manga_detail, fetch_manga_genres, BrowseRail, CatalogManga, MangaDetail,
};
use crate::anilist::manga_filter::{filtered_manga, MangaFilter, MangaPage};
use tauri::AppHandle;

const RAIL_TTL_SECS: i64 = 3 * 60 * 60;
const DETAIL_TTL_SECS: i64 = 24 * 60 * 60;
const GENRES_TTL_SECS: i64 = 30 * 24 * 60 * 60;

/// The rails of the catalogue's first screen ask for all of them in one request, one at a time:
/// the first caller fetches, the others then find theirs stored.
static HOME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

// The number after `rail`/`detail` changes with the stored shape, so older answers are asked again.
fn rail_key(rail: &str, genre: Option<&str>, page: i64) -> String {
    format!("manga:rail2:{rail}:{}:{page}", genre.unwrap_or_default().trim().to_lowercase())
}

/// All home rails in one request; stores every one of them and returns `rail`'s.
async fn fetch_home(app: AppHandle, rail: BrowseRail, started: i64) -> anyhow::Result<Vec<CatalogManga>> {
    use tauri::Manager;
    let _one = HOME.lock().await;
    let key = |r: &BrowseRail| rail_key(r.id(), None, 1);
    // Somebody else's request may have brought this one while waiting for the turn.
    let stored = app.state::<super::AppState>().with_db(|db| Ok(db.web_cache_get(&key(&rail))?)).map_err(anyhow::Error::msg)?;
    if let Some((json, _)) = stored.filter(|(_, at)| *at >= started) {
        return Ok(serde_json::from_str(&json)?);
    }
    let rails = browse_home().await?;
    let mine = rails.iter().find(|(r, _)| *r == rail).map(|(_, items)| items.clone());
    let entries: Vec<(String, Vec<CatalogManga>)> = rails.into_iter().map(|(r, items)| (key(&r), items)).collect();
    store(&app, &entries);
    mine.ok_or_else(|| anyhow::anyhow!("AniList left out the rail {}", rail.id()))
}

#[tauri::command]
pub async fn manga_browse(
    app: AppHandle,
    rail: String,
    page: i64,
    genre: Option<String>,
) -> Result<Vec<CatalogManga>, String> {
    let parsed = BrowseRail::parse(&rail, genre.as_deref()).map_err(|e| e.to_string())?;
    let page = page.max(1);
    let key = rail_key(parsed.id(), genre.as_deref().filter(|_| matches!(parsed, BrowseRail::Genre(_))), page);
    let handle = app.clone();
    cached(&app, key, RAIL_TTL_SECS, move || async move {
        if page == 1 && !matches!(parsed, BrowseRail::Genre(_)) {
            fetch_home(handle, parsed, chrono::Utc::now().timestamp()).await
        } else {
            browse_manga(&parsed, page).await
        }
    })
    .await
}

/// The catalogue's results: any mix of search text, filters and order.
#[tauri::command]
pub async fn manga_catalog_page(app: AppHandle, filter: MangaFilter, page: i64) -> Result<MangaPage, String> {
    let page = page.max(1);
    let key = format!("manga:results:{}:{page}", serde_json::to_string(&filter).map_err(|e| e.to_string())?);
    cached(&app, key, RAIL_TTL_SECS, move || async move { filtered_manga(&filter, page).await }).await
}

#[tauri::command]
pub async fn manga_genres(app: AppHandle) -> Result<Vec<String>, String> {
    cached(&app, "manga:genres".into(), GENRES_TTL_SECS, fetch_manga_genres).await
}

pub(super) fn detail_key(anilist_id: i64) -> String {
    format!("manga:detail2:{anilist_id}")
}

#[tauri::command]
pub async fn manga_detail(app: AppHandle, anilist_id: i64) -> Result<Option<MangaDetail>, String> {
    cached(&app, detail_key(anilist_id), DETAIL_TTL_SECS, move || fetch_manga_detail(anilist_id)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_keys_tell_genres_and_pages_apart() {
        assert_eq!(rail_key("trending", None, 1), "manga:rail2:trending::1");
        assert_ne!(rail_key("genre", Some("Action"), 1), rail_key("genre", Some("Drama"), 1));
        assert_eq!(rail_key("genre", Some(" Action "), 2), rail_key("genre", Some("action"), 2));
    }
}
