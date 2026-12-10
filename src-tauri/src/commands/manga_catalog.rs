//! Manga catalogue browsing (AniList): rails by sort/country/genre and the genre list.
//! Interactive priority: never waits, fails on the first 429 so the UI offers a retry.

use crate::anilist::manga::{browse_manga, fetch_manga_genres, BrowseRail, CatalogManga};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const CACHE_TTL: Duration = Duration::from_secs(10 * 60);

/// Small session cache with a TTL; std only.
struct TtlCache<K, V> {
    entries: Mutex<HashMap<K, (Instant, V)>>,
}

impl<K: std::hash::Hash + Eq, V: Clone> TtlCache<K, V> {
    fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn get(&self, key: &K, now: Instant) -> Option<V> {
        let map = self.entries.lock().ok()?;
        let (at, v) = map.get(key)?;
        (now.saturating_duration_since(*at) < CACHE_TTL).then(|| v.clone())
    }

    fn put(&self, key: K, value: V, now: Instant) {
        if let Ok(mut map) = self.entries.lock() {
            map.retain(|_, (at, _)| now.saturating_duration_since(*at) < CACHE_TTL);
            map.insert(key, (now, value));
        }
    }
}

type BrowseKey = (BrowseRail, i64);

fn browse_cache() -> &'static TtlCache<BrowseKey, Vec<CatalogManga>> {
    static C: std::sync::OnceLock<TtlCache<BrowseKey, Vec<CatalogManga>>> =
        std::sync::OnceLock::new();
    C.get_or_init(TtlCache::new)
}

fn genres_cache() -> &'static TtlCache<(), Vec<String>> {
    static C: std::sync::OnceLock<TtlCache<(), Vec<String>>> = std::sync::OnceLock::new();
    C.get_or_init(TtlCache::new)
}

#[tauri::command]
pub async fn manga_browse(
    rail: String,
    page: i64,
    genre: Option<String>,
) -> Result<Vec<CatalogManga>, String> {
    let rail = BrowseRail::parse(&rail, genre.as_deref()).map_err(|e| e.to_string())?;
    let page = page.max(1);
    let key = (rail, page);
    if let Some(hit) = browse_cache().get(&key, Instant::now()) {
        return Ok(hit);
    }
    let items = browse_manga(&key.0, page)
        .await
        .map_err(|e| e.to_string())?;
    browse_cache().put(key, items.clone(), Instant::now());
    Ok(items)
}

#[tauri::command]
pub async fn manga_genres() -> Result<Vec<String>, String> {
    if let Some(hit) = genres_cache().get(&(), Instant::now()) {
        return Ok(hit);
    }
    let genres = fetch_manga_genres().await.map_err(|e| e.to_string())?;
    genres_cache().put((), genres.clone(), Instant::now());
    Ok(genres)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_returns_fresh_entries_and_expires_old_ones() {
        let c: TtlCache<i64, i64> = TtlCache::new();
        let t0 = Instant::now();
        assert_eq!(c.get(&1, t0), None);
        c.put(1, 10, t0);
        assert_eq!(c.get(&1, t0 + Duration::from_secs(599)), Some(10));
        assert_eq!(c.get(&1, t0 + Duration::from_secs(601)), None);
        assert_eq!(c.get(&2, t0), None);
    }
}
