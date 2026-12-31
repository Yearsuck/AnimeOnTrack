//! Downloads of episodes for watching offline: the queue and its commands. How one episode is
//! found and fetched is in `download_run.rs`.

use super::download_run::run_download;
use super::*;
use crate::downloader::DlError;
use crate::lock_util::LockRecover;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};

/// What a download in the queue is doing.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Queued,
    /// Looking for a site and a server that has it.
    Searching,
    Downloading,
}

struct Active {
    cancel: Arc<AtomicBool>,
    stage: Stage,
    percent: Option<u8>,
}

/// The downloads that are queued or running, by episode id. An entry belongs to the task that
/// holds its `cancel` flag: one that was cancelled is out of here at once, so the episode can be
/// asked for again while the old task is still letting go.
static ACTIVE: LazyLock<Mutex<HashMap<i64, Active>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Serialize, Clone)]
pub struct DownloadProgress {
    episode_id: i64,
    /// A `Stage`, or how it ended: `downloaded` | `failed` | `cancelled`.
    status: &'static str,
    /// `None` while queued or searching, and when the server does not say how big the file is.
    percent: Option<u8>,
}

fn emit(app: &AppHandle, episode_id: i64, status: &'static str, percent: Option<u8>) {
    let _ = app.emit("download-progress", DownloadProgress { episode_id, status, percent });
}

/// Its file no longer counts: the screens read the episode again.
pub(super) fn announce_gone(app: &AppHandle, episode_id: i64) {
    emit(app, episode_id, "cancelled", None);
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::Queued => "queued",
            Stage::Searching => "searching",
            Stage::Downloading => "downloading",
        }
    }
}

/// Records and announces how far a download is. A cancelled task says nothing more.
pub(super) fn note(app: &AppHandle, episode_id: i64, cancel: &Arc<AtomicBool>, stage: Stage, percent: Option<u8>) {
    {
        let mut active = ACTIVE.lock_or_recover();
        let Some(entry) = active.get_mut(&episode_id).filter(|a| Arc::ptr_eq(&a.cancel, cancel)) else { return };
        if (entry.stage, entry.percent) == (stage, percent) {
            return;
        }
        (entry.stage, entry.percent) = (stage, percent);
    }
    emit(app, episode_id, stage.name(), percent);
}

/// How far each download in the queue is, for a screen that opens in the middle of them.
#[tauri::command]
pub fn active_downloads() -> Vec<DownloadProgress> {
    ACTIVE
        .lock_or_recover()
        .iter()
        .map(|(&episode_id, a)| DownloadProgress { episode_id, status: a.stage.name(), percent: a.percent })
        .collect()
}

/// Download an episode's video for offline viewing.
///
/// Returns as soon as the download is queued; progress and the outcome arrive
/// as `download-progress` events and in the episode row's `download_status`.
#[tauri::command]
pub async fn download_episode(
    app: AppHandle,
    _state: State<'_, AppState>,
    episode_id: i64,
) -> Result<(), String> {
    if !crate::metered_data::should_run_background_heavy_work(&app) {
        return Err("METERED_DATA_DISABLED".into());
    }
    enqueue(&app, episode_id).map(|_| ())
}

/// Best-effort DB write for the spawned task (which returns `()`): a poisoned
/// lock skips the write and is logged instead of panicking.
fn task_db_write(state: &AppState, episode_id: i64, f: impl FnOnce(&Db)) {
    if let Err(e) = state.with_db(|db| {
        f(db);
        Ok(())
    }) {
        crate::file_log::warn(&format!(
            "download: DB write skipped for episode {episode_id}: {e}"
        ));
    }
}

/// Puts an episode in the queue. `false` when it is there already or its file is on disk.
fn enqueue(app: &AppHandle, episode_id: i64) -> Result<bool, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = ACTIVE.lock_or_recover();
        if active.contains_key(&episode_id) {
            return Ok(false);
        }
        active.insert(episode_id, Active { cancel: cancel.clone(), stage: Stage::Queued, percent: None });
    }
    // From here on the entry leaves the queue whatever happens to the task.
    let entry = ActiveEntry(episode_id, cancel);
    let wanted = app.state::<AppState>().with_db(|db| {
        if db.get_episode(episode_id)?.download_status.as_deref() == Some("downloaded") {
            return Ok(false);
        }
        db.set_download_status(episode_id, "downloading", None)?;
        forget_deletion(db, episode_id);
        Ok(true)
    })?;
    if !wanted {
        return Ok(false);
    }
    emit(app, episode_id, Stage::Queued.name(), None);

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Dropped only AFTER the row is updated: a finished file is always covered by
        // either ACTIVE or the row, so the orphan scan never treats it as stray.
        let entry = entry;
        let (work_app, cancel) = (app.clone(), entry.1.clone());
        let work = tauri::async_runtime::spawn(async move { run_download(&work_app, episode_id, &cancel).await });
        let outcome = work.await.unwrap_or_else(|e| Err(DlError::Net(format!("download task panicked: {e}"))));
        let state = app.state::<AppState>();
        match outcome {
            Ok(path) => {
                // The flag is read while holding the DB lock and right before the row is
                // written, so a cancel that lands any earlier is always honoured.
                let committed = state.with_db(|db| {
                    if entry.1.load(Ordering::SeqCst) {
                        return Ok(false);
                    }
                    db.set_download_status(episode_id, "downloaded", Some(&path))?;
                    Ok(true)
                });
                match committed {
                    Ok(true) => {
                        crate::file_log::info(&format!("download finished: episode {episode_id}"));
                        off_the_queue(entry, async {
                            emit(&app, episode_id, "downloaded", Some(100));
                            remember_skip_times(&app, episode_id).await;
                        })
                        .await;
                    }
                    Ok(false) => discard_file(&app, episode_id, &path),
                    Err(e) => {
                        crate::file_log::warn(&format!("download: DB write failed for episode {episode_id}: {e}"));
                        emit(&app, episode_id, "failed", None);
                    }
                }
            }
            // `stop` has already cleared the row and told the screens.
            Err(_) if entry.1.load(Ordering::SeqCst) => {}
            Err(e) => {
                task_db_write(&state, episode_id, |db| {
                    let _ = db.set_download_status(episode_id, "failed", None);
                });
                crate::file_log::warn(&format!("download failed: episode {episode_id}: {e}"));
                emit(&app, episode_id, "failed", None);
            }
        }
    });
    Ok(true)
}

/// Leaves the queue and then does `after`, which may wait on the network: an episode that is
/// already stored must not count as running meanwhile.
async fn off_the_queue<F: std::future::Future>(entry: ActiveEntry, after: F) -> F::Output {
    drop(entry);
    after.await
}

/// The files and rows of a series whose running downloads were just stopped. The rows are read
/// here, after stopping: one may have finished in the meantime. Counts the episodes cleaned up.
/// Files are removed without holding the database.
fn delete_series_files(state: &AppState, series_id: i64, stopped: &[i64], base: Option<&std::path::Path>) -> Result<u32, String> {
    let mut cleaned = 0u32;
    for ep in state.with_db(|db| Ok(db.list_series_episodes(series_id)?))? {
        if ep.download_path.is_none() && ep.download_status.is_none() {
            // `stop` already cleared its row.
            cleaned += u32::from(stopped.contains(&ep.id));
            continue;
        }
        if let Some(path) = &ep.download_path {
            let p = std::path::Path::new(path);
            let can_delete = match base {
                Some(base) => crate::download_safety::is_safe_file_in_dir(base, p),
                None => p.is_file(),
            };
            if can_delete {
                match std::fs::remove_file(p) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        // Still open elsewhere (e.g. the video player): keep the
                        // row so the file stays reachable instead of orphaned.
                        crate::file_log::warn(&format!("could not remove download of episode {}: {e}", ep.id));
                        continue;
                    }
                }
            }
        }
        state.with_db(|db| Ok(db.clear_download_columns(&[ep.id])?))?;
        cleaned += 1;
    }
    Ok(cleaned)
}

/// The downloads of the last run that will not be started: left as failed, to be asked for again.
fn fail_unresumed(db: &Db, episode_ids: &[i64]) {
    for &id in episode_ids {
        if let Err(e) = db.set_download_status(id, "failed", None) {
            crate::file_log::warn(&format!("download not marked as failed: episode {id}: {e}"));
        }
    }
}

/// The file of a download cancelled while it was being checked, unless the same episode was asked
/// for again and that one owns it now.
fn discard_file(app: &AppHandle, episode_id: i64, path: &str) {
    let kept = app
        .state::<AppState>()
        .with_db(|db| Ok(db.downloaded_paths(&[episode_id])?))
        .map_or(true, |paths| paths.iter().any(|(_, p)| p == path));
    let Ok(dir) = app.path().app_data_dir().map(|d| d.join("downloads")) else { return };
    let file = std::path::Path::new(path);
    if !kept && crate::download_safety::is_safe_file_in_dir(&dir, file) {
        let _ = std::fs::remove_file(file);
        if let Some(parent) = file.parent() {
            crate::download_safety::remove_empty_dir_in_dir(&dir, parent);
        }
    }
}

/// Takes the episode out of `ACTIVE` when dropped, if the entry is still this task's.
struct ActiveEntry(i64, Arc<AtomicBool>);
impl Drop for ActiveEntry {
    fn drop(&mut self) {
        let mut active = ACTIVE.lock_or_recover();
        if active.get(&self.0).is_some_and(|a| Arc::ptr_eq(&a.cancel, &self.1)) {
            active.remove(&self.0);
        }
    }
}

/// Episode ids with a download task running right now.
pub(crate) fn active_episode_ids() -> std::collections::HashSet<i64> {
    ACTIVE.lock_or_recover().keys().copied().collect()
}

/// Takes these episodes out of the queue: their rows are free and the screens know at once, while
/// each task lets go and removes its own partial file. Never call while holding `state.db`.
pub(crate) fn stop(app: &AppHandle, episode_ids: &[i64]) {
    let stopped: Vec<i64> = {
        let mut active = ACTIVE.lock_or_recover();
        episode_ids
            .iter()
            .copied()
            .filter(|id| active.remove(id).map(|a| a.cancel.store(true, Ordering::SeqCst)).is_some())
            .collect()
    };
    let state = app.state::<AppState>();
    for &id in &stopped {
        task_db_write(&state, id, |db| {
            // One that ended just before the flag was set keeps its file.
            if db.get_episode(id).is_ok_and(|e| e.download_status.as_deref() != Some("downloaded")) {
                let _ = db.clear_download_columns(&[id]);
            }
        });
        emit(app, id, "cancelled", None);
    }
}

/// Goes on with the downloads that were in the queue when the app was closed.
pub fn resume_downloads(app: AppHandle, episode_ids: Vec<i64>) {
    if episode_ids.is_empty() {
        return;
    }
    if !crate::metered_data::should_run_background_heavy_work(&app) {
        // Their rows were cleared at startup: without this the queue would be forgotten.
        task_db_write(&app.state::<AppState>(), episode_ids[0], |db| fail_unresumed(db, &episode_ids));
        for id in episode_ids {
            emit(&app, id, "failed", None);
        }
        return;
    }
    tauri::async_runtime::spawn(async move {
        for id in episode_ids {
            if let Err(e) = enqueue(&app, id) {
                crate::file_log::warn(&format!("download not resumed: episode {id}: {e}"));
            }
        }
    });
}

#[derive(Serialize)]
pub struct DownloadBatch {
    /// Episodes put in the queue just now.
    pub queued: u32,
}

/// Queue every episode of a series that is still unwatched and not yet
/// downloaded, oldest first.
#[tauri::command]
pub async fn download_pending(
    app: AppHandle,
    state: State<'_, AppState>,
    series_id: i64,
) -> Result<DownloadBatch, String> {
    if !crate::metered_data::should_run_background_heavy_work(&app) {
        return Err("METERED_DATA_DISABLED".into());
    }
    let episodes = state.with_db(|db| Ok(db.list_series_episodes(series_id)?))?;
    enqueue_unseen(&app, episodes)
}

/// Queue everything the pending list shows, in the order it shows it by default.
#[tauri::command]
pub async fn download_all_pending(app: AppHandle, state: State<'_, AppState>) -> Result<DownloadBatch, String> {
    if !crate::metered_data::should_run_background_heavy_work(&app) {
        return Err("METERED_DATA_DISABLED".into());
    }
    let episodes = state.with_db(|db| {
        let known: Vec<&str> = crate::adapter::all_sites().iter().map(|s| s.id).collect();
        let priority = db.get_site_priority(&known)?;
        let rows = db.list_pending(crate::db::PendingSort::RemainingAsc, &priority)?;
        Ok(rows.into_iter().map(|(_, episode)| episode).collect::<Vec<_>>())
    })?;
    enqueue_unseen(&app, episodes)
}

/// Whatever site the episodes are on: one the app cannot download from is looked for on the others.
fn enqueue_unseen(app: &AppHandle, episodes: Vec<Episode>) -> Result<DownloadBatch, String> {
    let mut queued = 0;
    for episode in episodes.iter().filter(|e| !e.seen) {
        queued += u32::from(enqueue(app, episode.id)?);
    }
    Ok(DownloadBatch { queued })
}

/// Delete every downloaded file of a series (and cancel its running or queued
/// downloads) without touching the episodes' watched state. Returns how many
/// episodes were cleaned up.
#[tauri::command]
pub async fn delete_series_downloads(
    app: AppHandle,
    state: State<'_, AppState>,
    series_id: i64,
) -> Result<u32, String> {
    let (episodes, downloads_dir) = {
        state.with_db(|db| {
            let eps = db.list_series_episodes(series_id)?;
            let dir = app.path().app_data_dir().ok().map(|d| d.join("downloads"));
            Ok((eps, dir))
        })?
    };
    let running = active_episode_ids();
    let running: Vec<i64> = episodes.iter().map(|e| e.id).filter(|id| running.contains(id)).collect();
    stop(&app, &running);
    let cleaned = delete_series_files(&state, series_id, &running, downloads_dir.as_deref())?;
    if let Some(ref base) = downloads_dir {
        let series_dir = base.join(series_id.to_string());
        crate::download_safety::remove_empty_dir_in_dir(base, &series_dir);
    }
    Ok(cleaned)
}

/// The file of a downloaded episode, only if it is where the app keeps them.
pub(crate) fn downloaded_file(app: &AppHandle, state: &AppState, episode_id: i64) -> Result<String, String> {
    let path = state.with_db(|db| {
        db.downloaded_paths(&[episode_id])?
            .into_iter()
            .next()
            .map(|(_, p)| p)
            .ok_or_else(|| crate::error::AppError::Other("this episode is not downloaded".to_string()))
    })?;
    let downloads = app.path().app_data_dir().map_err(|e| e.to_string())?.join("downloads");
    let file = std::path::PathBuf::from(&path);
    if !file.starts_with(&downloads) || !file.is_file() {
        super::download_check::check_downloads(app);
        return Err("the downloaded file is missing".into());
    }
    Ok(path)
}

/// Open a downloaded episode with the system's default video player.
/// Only files inside the app's own downloads folder are ever opened.
#[tauri::command]
pub async fn play_download(
    app: AppHandle,
    state: State<'_, AppState>,
    episode_id: i64,
) -> Result<(), String> {
    let path = downloaded_file(&app, &state, episode_id)?;
    #[cfg(target_os = "android")]
    {
        let webfetch = app
            .try_state::<tauri_plugin_webfetch::WebFetch<tauri::Wry>>()
            .ok_or_else(|| "webfetch plugin not registered".to_string())?;
        webfetch.open_downloaded_video(&path)
    }
    #[cfg(not(target_os = "android"))]
    {
        use tauri_plugin_opener::OpenerExt;
        app.opener().open_path(&path, None::<&str>).map_err(|e| e.to_string())
    }
}

/// Cancel a queued or running download.
#[tauri::command]
pub async fn cancel_download(app: AppHandle, state: State<'_, AppState>, episode_id: i64) -> Result<(), String> {
    stop(&app, &[episode_id]);
    // A row without a task (it died with the app) is only cleared.
    Ok(state.with_db(|db| {
        if db.get_episode(episode_id)?.download_status.as_deref() != Some("downloaded") {
            db.clear_download_columns(&[episode_id])?;
        }
        Ok(())
    })?)
}

/// Cancel everything that is queued or running. Answers how many there were.
#[tauri::command]
pub async fn cancel_all_downloads(app: AppHandle, state: State<'_, AppState>) -> Result<usize, String> {
    let ids: Vec<i64> = ACTIVE.lock_or_recover().keys().copied().collect();
    stop(&app, &ids);
    state.with_db(|db| Ok(db.clear_unfinished_downloads(&ids)?))?;
    Ok(ids.len())
}

/// Delete a downloaded episode's file and clear its DB state.
#[tauri::command]
pub async fn delete_download(
    app: AppHandle,
    state: State<'_, AppState>,
    episode_id: i64,
) -> Result<(), String> {
    // Otherwise it would finish later and bring the file back.
    stop(&app, &[episode_id]);
    let (paths, downloads_dir) = {
        state.with_db(|db| {
            let paths = db.downloaded_paths(&[episode_id]).unwrap_or_default();
            let dir = app.path().app_data_dir().ok().map(|d| d.join("downloads"));
            Ok((paths, dir))
        })?
    };
    for (_, path) in &paths {
        let p = std::path::Path::new(path);
        let can_delete = match &downloads_dir {
            Some(base) => crate::download_safety::is_safe_file_in_dir(base, p),
            None => p.is_file(),
        };
        if can_delete {
            match std::fs::remove_file(p) {
                Ok(()) => {
                    if let Some(parent) = p.parent() {
                        if let Some(base) = &downloads_dir {
                            crate::download_safety::remove_empty_dir_in_dir(base, parent);
                        } else {
                            let _ = std::fs::remove_dir(parent);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    // File is already gone, ok
                }
                Err(e) => {
                    return Err(format!("could not remove file {path}: {e}"));
                }
            }
        }
        // A path outside the downloads dir is never ours to delete; only the
        // row is cleared below, exactly as before.
    }
    state.with_db(|db| Ok(db.clear_download_columns(&[episode_id])?))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series_stub() -> crate::models::Series {
        crate::models::Series {
            id: 0, slug: "t".into(), title: "T".into(), url: "u1".into(), cover_url: None, is_airing: false,
            followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        }
    }

    fn insert_episodes(db: &Db, series_id: i64, n: usize) -> Vec<i64> {
        (1..=n)
            .map(|i| {
                db.insert_episode(&crate::models::Episode {
                    id: 0, series_id, number: i.to_string(), title: None, url: format!("u/{i}"),
                    released_at: None, seen: false, download_path: None, download_status: None,
                })
                .unwrap()
                .0
            })
            .collect()
    }

    fn show(n: usize) -> (Db, i64, Vec<i64>) {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("s", "b", "animeytx").unwrap();
        let sid = db.upsert_series(src, &series_stub()).unwrap();
        let ids = insert_episodes(&db, sid, n);
        (db, sid, ids)
    }

    #[tokio::test]
    async fn a_finished_download_leaves_the_queue_before_what_follows() {
        let cancel = Arc::new(AtomicBool::new(false));
        ACTIVE.lock_or_recover().insert(-41, Active { cancel: cancel.clone(), stage: Stage::Downloading, percent: None });
        let listed = off_the_queue(ActiveEntry(-41, cancel), async { active_episode_ids().contains(&-41) }).await;
        assert!(!listed);
    }

    #[test]
    fn deleting_a_series_removes_the_file_of_one_that_had_just_finished() {
        let (db, sid, ids) = show(1);
        let root = std::env::temp_dir().join(format!("aot-series-del-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("1.mp4");
        std::fs::write(&file, b"x").unwrap();
        db.set_download_status(ids[0], "downloaded", Some(&file.to_string_lossy())).unwrap();
        let state = AppState::new(db, None, "animeytx".into());
        assert_eq!(delete_series_files(&state, sid, &ids, Some(root.parent().unwrap())).unwrap(), 1);
        assert!(!file.exists());
        assert_eq!(state.with_db(|db| Ok(db.get_episode(ids[0])?)).unwrap().download_status, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_cannot_be_resumed_is_left_to_retry() {
        let (db, _, ids) = show(2);
        fail_unresumed(&db, &ids);
        for id in ids {
            assert_eq!(db.get_episode(id).unwrap().download_status.as_deref(), Some("failed"));
        }
    }
}
