//! Opening and credits times of an episode in a viewer window (`crate::skip_times`).

use super::*;
use crate::skip_times::{fetch_mal_id, fetch_segments, good_for_secs, Segment, SkipMode};
use tauri::Manager;

const DAY: i64 = 24 * 60 * 60;

/// The times known for the episode at `url`, on a video of `length` seconds (0: any); empty when it is not linked to AniList, nobody has
/// timed it, or the viewer does not want them.
#[cfg_attr(mobile, allow(dead_code))]
pub(crate) async fn skip_segments(app: &AppHandle, url: &str, length: i64) -> Result<(Vec<Segment>, SkipMode), String> {
    let state = app.state::<AppState>();
    let (mode, episode) = state.with_db(|db| Ok((db.get_player_skip()?, db.canonical_episode_at(url)?)))?;
    let Some((anilist_id, number)) = episode.filter(|_| mode != SkipMode::Off) else {
        return Ok((Vec::new(), mode));
    };
    let mal = known(app, format!("mal:{anilist_id}"), |_| 30 * DAY, fetch_mal_id(anilist_id)).await?;
    let Some(mal) = mal else { return Ok((Vec::new(), mode)) };
    let timed = async { Ok(Some(fetch_segments(mal, number, length).await?).filter(|s| !s.is_empty())) };
    let segments = known(app, format!("skip:{mal}:{number}:{length}"), |s: &Vec<Segment>| good_for_secs(s), timed).await?;
    Ok((segments.unwrap_or_default(), mode))
}

/// The stored answer while it is recent, else `fetch`'s, else the stored one however old. "Nobody
/// knows yet" is not stored: a new episode gets its times within hours.
async fn known<T: Serialize + serde::de::DeserializeOwned>(
    app: &AppHandle,
    key: String,
    ttl_secs: impl Fn(&T) -> i64,
    fetch: impl std::future::Future<Output = anyhow::Result<Option<T>>>,
) -> Result<Option<T>, String> {
    let stored = app.state::<AppState>().with_db(|db| Ok(db.web_cache_get(&key)?))?;
    let stored = stored.and_then(|(json, at)| Some((serde_json::from_str::<T>(&json).ok()?, at)));
    let stored = match stored {
        Some((value, at)) if (0..ttl_secs(&value)).contains(&(chrono::Utc::now().timestamp() - at)) => return Ok(Some(value)),
        other => other.map(|(value, _)| value),
    };
    match fetch.await {
        Ok(Some(value)) => {
            web_cache::store(app, &[(key, &value)]);
            Ok(Some(value))
        }
        Ok(None) => Ok(stored),
        Err(e) => stored.map(Some).ok_or_else(|| e.to_string()),
    }
}
