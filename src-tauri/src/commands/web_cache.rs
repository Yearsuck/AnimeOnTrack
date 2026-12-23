//! Stale-while-revalidate for slow web answers: whatever is stored is returned at once, an
//! old answer is fetched again behind it, and `web-cache-refreshed` (the key) tells the screen.

use super::*;
use serde::de::DeserializeOwned;
use std::collections::HashSet;
use std::future::Future;
use std::sync::LazyLock;
use tauri::{Emitter, Manager};

/// Refreshes in flight, so opening a screen twice asks once.
static REFRESHING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

#[derive(Debug, PartialEq)]
enum Hit<T> {
    Fresh(T),
    Stale(T),
    Miss,
}

/// An answer this version cannot read counts as a miss.
fn lookup<T: DeserializeOwned>(stored: Option<(String, i64)>, now: i64, ttl_secs: i64) -> Hit<T> {
    match stored.and_then(|(json, at)| Some((serde_json::from_str(&json).ok()?, at))) {
        Some((value, at)) if (0..ttl_secs).contains(&(now - at)) => Hit::Fresh(value),
        Some((value, _)) => Hit::Stale(value),
        None => Hit::Miss,
    }
}

pub(super) fn store<T: Serialize>(app: &AppHandle, entries: &[(String, T)]) {
    let rows: Vec<(String, String)> =
        entries.iter().filter_map(|(key, value)| Some((key.clone(), serde_json::to_string(value).ok()?))).collect();
    let now = chrono::Utc::now().timestamp();
    if let Err(e) = app.state::<AppState>().with_db(|db| Ok(db.web_cache_put(&rows, now)?)) {
        crate::file_log::error(&format!("[web cache] not stored: {e}"));
    }
}

/// The stored answer for `key`, or `fetch`'s when there is none yet. `fetch` stores nothing.
pub(super) async fn cached<T, F, Fut>(app: &AppHandle, key: String, ttl_secs: i64, fetch: F) -> Result<T, String>
where
    T: Serialize + DeserializeOwned + Clone + Send + Sync + 'static,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = anyhow::Result<T>> + Send,
{
    let stored = app.state::<AppState>().with_db(|db| Ok(db.web_cache_get(&key)?))?;
    match lookup(stored, chrono::Utc::now().timestamp(), ttl_secs) {
        Hit::Fresh(value) => Ok(value),
        Hit::Stale(value) => {
            if REFRESHING.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone()) {
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    let fetched = fetch().await;
                    REFRESHING.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                    match fetched {
                        Ok(value) => {
                            store(&app, &[(key.clone(), value)]);
                            let _ = app.emit("web-cache-refreshed", &key);
                        }
                        Err(e) => crate::file_log::info(&format!("[web cache] {key} not refreshed: {e}")),
                    }
                });
            }
            Ok(value)
        }
        Hit::Miss => {
            let value = fetch().await.map_err(|e| e.to_string())?;
            store(app, &[(key, value.clone())]);
            Ok(value)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_answer_is_still_served_and_an_unreadable_one_is_not() {
        assert_eq!(lookup::<i64>(None, 100, 10), Hit::Miss);
        assert_eq!(lookup::<i64>(Some(("7".into(), 95)), 100, 10), Hit::Fresh(7));
        assert_eq!(lookup::<i64>(Some(("7".into(), 80)), 100, 10), Hit::Stale(7));
        // A clock set back must not keep an answer fresh for ever.
        assert_eq!(lookup::<i64>(Some(("7".into(), 200)), 100, 10), Hit::Stale(7));
        assert_eq!(lookup::<i64>(Some(("{}".into(), 95)), 100, 10), Hit::Miss);
    }
}
