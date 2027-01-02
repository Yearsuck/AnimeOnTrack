//! The player of the downloaded episodes: a window of the app (`player.html`, `src/player/`).
//!
//! Its page is the app's own, so unlike the viewer windows it calls commands. There is one window:
//! opening another episode uses it again.

use super::*;
use crate::lock_util::LockRecover;
use crate::skip_times::{auto_next_from, best_for, credits_start, Segment, SkipMode};
use crate::watch_progress::WatchedEpisode;
use std::sync::Mutex;
use tauri::{Emitter, Manager};

pub(crate) const WINDOW: &str = "player";

/// The episode on screen in the player.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Open {
    episode_id: i64,
    /// At its end and nobody has said yet whether it was watched.
    ask: bool,
    /// Marked as seen while it plays: its file goes when it is left.
    delete: bool,
}

static OPEN: Mutex<Option<Open>> = Mutex::new(None);

/// Takes out of `ids` the episode the player is showing, whose file has to wait until it is left.
pub(crate) fn hold(ids: Vec<i64>) -> Vec<i64> {
    let mut open = OPEN.lock_or_recover();
    let Some(open) = open.as_mut().filter(|o| ids.contains(&o.episode_id)) else { return ids };
    open.delete = true;
    ids.into_iter().filter(|id| *id != open.episode_id).collect()
}

/// The player goes on to another episode, or closes. What was left to ask is asked in the main
/// window, as with the viewer windows.
fn leave(app: &AppHandle, next: Option<i64>) {
    let left = {
        let mut open = OPEN.lock_or_recover();
        if open.is_some_and(|o| Some(o.episode_id) == next) {
            return;
        }
        std::mem::replace(&mut *open, next.map(|episode_id| Open { episode_id, ..Default::default() }))
    };
    let Some(left) = left.filter(|o| o.ask || o.delete) else { return };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let downloads = app.path().app_data_dir().ok().map(|d| d.join("downloads"));
        let watched = state.with_db(|db| {
            let gone = if left.delete { delete_left(db, left.episode_id, downloads.as_deref())? } else { Vec::new() };
            Ok((db.watched_episode(left.episode_id)?, gone))
        });
        let (watched, gone) = watched.unwrap_or_default();
        // The screens still show it as downloaded.
        gone.into_iter().for_each(|id| super::download::announce_gone(&app, id));
        if let Some(WatchedEpisode { episode, .. }) = watched.filter(|w| left.ask && w.asks) {
            let _ = app.emit("episode-finished", episode);
        }
    });
}

/// Deletes the file of the episode just left, if it still counts as watched. Answers what went.
fn delete_left(db: &crate::db::Db, episode_id: i64, downloads: Option<&std::path::Path>) -> anyhow::Result<Vec<i64>> {
    // Unmarked again in the meantime: it stays.
    let seen = db.get_episode(episode_id)?.seen;
    let gone = if seen { cleanup_downloads(db, &[episode_id], downloads) } else { Vec::new() };
    // One that could not be deleted stays listed, to be tried again.
    if !seen || !gone.is_empty() {
        forget_deletion(db, episode_id);
    }
    Ok(gone)
}

/// WebView2 has no MPEG-TS (what a download in pieces leaves): on Windows it goes straight to the
/// computer's own player. GStreamer plays it, so on Linux it is like any other.
fn plays_here(file: &str) -> bool {
    !cfg!(windows) || !file.to_ascii_lowercase().ends_with(".ts")
}

/// Opens a downloaded episode in the player of the app. `replaces`: the window of the episode
/// before, closed once this one is open.
#[tauri::command]
pub async fn open_player(
    app: AppHandle,
    state: State<'_, AppState>,
    episode_id: i64,
    replaces: Option<String>,
) -> Result<(), String> {
    let file = downloaded_file(&app, &state, episode_id)?;
    #[cfg(mobile)]
    {
        let _ = (file, replaces);
        Err("there is no player window on a phone".into())
    }
    #[cfg(desktop)]
    {
        if !plays_here(&file) {
            use tauri_plugin_opener::OpenerExt;
            app.opener().open_path(&file, None::<&str>).map_err(|e| e.to_string())?;
            // The episode before would go on playing behind it.
            if let Some(win) = app.get_webview_window(WINDOW) {
                let _ = win.close();
            }
        } else if let Some(win) = app.get_webview_window(WINDOW) {
            let mut url = win.url().map_err(|e| e.to_string())?;
            url.set_query(Some(&format!("id={episode_id}")));
            win.navigate(url).map_err(|e| e.to_string())?;
            let _ = win.unminimize();
            let _ = win.set_focus();
        } else {
            let old = episode_window(&app, replaces.as_deref());
            let (screen, _) = screen_of(old.as_ref());
            let (monitor, fullscreen) =
                state.with_db(|db| Ok((screen.or(db.get_player_monitor()?), db.get_player_fullscreen()?)))?;
            let page = tauri::WebviewUrl::App(format!("player.html?id={episode_id}").into());
            let builder_app = app.clone();
            let win = crate::window_build::build_window(&app, move || {
                Ok(tauri::WebviewWindowBuilder::new(&builder_app, WINDOW, page)
                    .title("AnimeOnTrack")
                    .inner_size(1280.0, 720.0)
                    .min_inner_size(480.0, 270.0)
                    .background_color(tauri::window::Color(0, 0, 0, 255))
                    .visible(false)
                    .build()?)
            })
            .map_err(|e| e.to_string())?;
            let handle = app.clone();
            win.on_window_event(move |event| {
                if matches!(event, tauri::WindowEvent::Destroyed) {
                    crate::video_server::forget();
                    leave(&handle, None);
                }
            });
            let monitors = app.available_monitors().unwrap_or_default();
            let target = crate::player::resolve_target_monitor(&app, &monitors, monitor.as_deref());
            crate::player::place(&win, target, fullscreen);
            let _ = win.show();
            let _ = win.set_focus();
        }
        if let Some(old) = episode_window(&app, replaces.as_deref()).filter(|w| w.label() != WINDOW) {
            let _ = old.close();
        }
        Ok(())
    }
}

/// What the player shows of an episode.
#[derive(Debug, Serialize)]
pub struct PlayerEpisode {
    #[serde(flatten)]
    watched: WatchedEpisode,
    path: String,
    /// Address of the video where the engine does not take the file itself (`crate::video_server`).
    stream: Option<String>,
    /// Where it was left: seconds and length of that video.
    left_at: Option<(f64, f64)>,
    /// What to do at the end of it.
    end: SkipMode,
    /// The next one is downloaded and this player cannot show it (`plays_here`).
    next_outside: bool,
}

/// The episode the player is going to show; the one before is left.
#[tauri::command]
pub async fn player_episode(app: AppHandle, state: State<'_, AppState>, episode_id: i64) -> Result<PlayerEpisode, String> {
    let path = downloaded_file(&app, &state, episode_id)?;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let (mut watched, elsewhere, end) = state.with_db(|db| {
        let watched = db
            .watched_episode(episode_id)?
            .ok_or_else(|| crate::error::AppError::Other("this episode does not exist".to_string()))?;
        let elsewhere = db.same_episode_elsewhere(&watched.url)?;
        Ok((watched, elsewhere, db.get_player_next()?))
    })?;
    leave(&app, Some(episode_id));
    let next = watched.episode.next_episode_id.filter(|_| watched.episode.next_downloaded);
    let next = next.and_then(|id| downloaded_file(&app, &state, id).ok());
    // Its file may be gone: then it is on its site.
    watched.episode.next_downloaded = next.is_some();
    let next_outside = next.is_some_and(|file| !plays_here(&file));
    let stream = if cfg!(windows) { None } else { Some(crate::video_server::address(std::path::Path::new(&path)).await?) };
    let left_at = crate::watch_progress::saved(&data_dir, &watched.url, &elsewhere).map(|p| (p.t, p.d));
    Ok(PlayerEpisode { watched, path, stream, left_at, end, next_outside })
}

/// Opening and credits of the video in the player.
#[derive(Debug, Serialize)]
pub struct PlayerTimes {
    segments: Vec<Segment>,
    /// AniSkip answered for a video of this length.
    verified: bool,
    skip: SkipMode,
    /// Where the episode is over but for its credits, when known.
    credits: Option<f64>,
    /// From when the next one may start by itself.
    next_from: f64,
}

#[tauri::command]
pub async fn player_times(app: AppHandle, state: State<'_, AppState>, episode_id: i64, duration: f64) -> Result<PlayerTimes, String> {
    let (url, mode) = state.with_db(|db| Ok((db.get_episode(episode_id)?.url, db.get_player_skip()?)))?;
    let (exact, general) =
        tokio::join!(skip_segments(&app, &url, duration.round() as i64), skip_segments(&app, &url, 0));
    if let (Err(e), Err(_)) = (&exact, &general) {
        crate::file_log::info(&format!("[skip times] {e}"));
    }
    let verified = exact.is_ok();
    let (exact, general) = (exact.map(|a| a.0).unwrap_or_default(), general.map(|a| a.0).unwrap_or_default());
    let segments = best_for(&exact, &general, duration);
    Ok(PlayerTimes {
        credits: credits_start(&segments, duration),
        next_from: auto_next_from(&segments, duration),
        verified,
        skip: mode,
        segments,
    })
}

/// Looks the times up while there is a connection, for an episode that may be watched without one.
pub(crate) async fn remember_skip_times(app: &AppHandle, episode_id: i64) {
    let Ok(url) = app.state::<AppState>().with_db(|db| Ok(db.get_episode(episode_id)?.url)) else { return };
    let _ = skip_segments(app, &url, 0).await;
}

/// Where the player is. `finished`: only the credits are left, so the next time starts over.
/// `ask`: the question at the end is waiting for an answer.
#[tauri::command]
pub async fn save_player_position(
    app: AppHandle,
    state: State<'_, AppState>,
    episode_id: i64,
    seconds: f64,
    duration: f64,
    finished: bool,
    ask: bool,
) -> Result<(), String> {
    if !(0.0..=86_400.0).contains(&duration) || !(0.0..=duration + 1.0).contains(&seconds) {
        return Err("not a position".into());
    }
    if let Some(open) = OPEN.lock_or_recover().as_mut().filter(|o| o.episode_id == episode_id) {
        open.ask = ask;
    }
    let url = state.with_db(|db| Ok(db.get_episode(episode_id)?.url))?;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    crate::watch_progress::store(&data_dir, &url, seconds, duration, finished).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_sends_a_ts_to_another_player() {
        assert!(plays_here("downloads/1/2.mp4"));
        assert_eq!(plays_here("downloads/1/2.TS"), !cfg!(windows));
    }

    #[test]
    fn the_file_on_screen_waits_to_be_deleted() {
        *OPEN.lock_or_recover() = None;
        assert_eq!(hold(vec![1, 2]), [1, 2], "nothing open");
        *OPEN.lock_or_recover() = Some(Open { episode_id: 2, ..Default::default() });
        assert_eq!(hold(vec![1, 3]), [1, 3]);
        assert!(!OPEN.lock_or_recover().unwrap().delete);
        assert_eq!(hold(vec![1, 2]), [1]);
        assert!(OPEN.lock_or_recover().unwrap().delete);
        *OPEN.lock_or_recover() = None;
    }

    #[test]
    fn leaving_an_episode_answers_the_file_it_deleted() {
        let file = std::env::temp_dir().join(format!("aot-left-{}.mp4", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        let db = crate::db::Db::open(":memory:").unwrap();
        let source = db.upsert_source("s", "b", "animeytx").unwrap();
        let series = crate::models::Series {
            id: 0, slug: "t".into(), title: "T".into(), url: "u1".into(), cover_url: None, is_airing: false,
            followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let series_id = db.upsert_series(source, &series).unwrap();
        let episode = crate::models::Episode {
            id: 0, series_id, number: "1".into(), title: None, url: "u/1".into(),
            released_at: None, seen: false, download_path: None, download_status: None,
        };
        let id = db.insert_episode(&episode).unwrap().0;
        db.set_download_status(id, "downloaded", Some(&file.to_string_lossy())).unwrap();

        assert!(delete_left(&db, id, None).unwrap().is_empty(), "not seen: it stays");
        db.set_seen_cascade(series_id, "1", true).unwrap();
        assert_eq!(delete_left(&db, id, None).unwrap(), [id]);
        assert!(!file.exists());
    }
}
