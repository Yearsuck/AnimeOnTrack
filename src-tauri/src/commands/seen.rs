use crate::lock_util::LockRecover;
use super::*;
use rusqlite::OptionalExtension;

/// Open an episode or info page in a visible, app-owned WebView2 window
/// (separate from the user's browser — see `AppWindowPlayer`); on Android the
/// system browser instead (`BrowserPlayer`). Does NOT mark
/// it seen — the user marks seen/unseen explicitly via `set_seen_cascade`.
///
/// `async` on purpose: creating a WebView2 window from a *synchronous* command
/// produced a blank window that closed itself (and an earlier main-thread-
/// dispatch attempt deadlocked the UI). Async commands run on Tauri's runtime,
/// the same context `scraper_engine` builds its windows from successfully.
#[tauri::command]
pub async fn open_episode(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    monitor: Option<String>,
    fullscreen: Option<bool>,
    replaces: Option<String>,
    skip_labels: Option<crate::skip_times::SkipLabels>,
) -> Result<(), String> {
    // The address was scraped from a site: on a phone it goes to the system, which would follow
    // `intent:` or `file:` as well.
    if !crate::scraper_engine::is_safe_external_url(&url) {
        return Err("not a public web address".into());
    }
    if let Some(labels) = skip_labels {
        crate::skip_times::set_labels(labels);
    }
    // The next episode opens as the one before was being watched.
    #[cfg(desktop)]
    let (monitor, fullscreen) = {
        let (screen, full) = screen_of(episode_window(&app, replaces.as_deref()).as_ref());
        (monitor.or(screen), fullscreen.or(full))
    };
    let (eff_monitor, eff_fullscreen, eff_clean) = {
        state.with_db(|db| {
            let mon = monitor.or_else(|| db.get_player_monitor().ok().flatten());
            let fs = fullscreen.unwrap_or_else(|| db.get_player_fullscreen().unwrap_or(false));
            let clean = db.get_player_clean().unwrap_or(true);
            Ok((mon, fs, clean))
        })?
    };

    let ep = Episode {
        id: 0,
        series_id: 0,
        number: String::new(),
        title: None,
        url,
        released_at: None,
        seen: false,
        download_path: None,
        download_status: None,
    };
    // On a phone an app window is the whole screen: the scraped page covered the
    // app with no close button and the back key did nothing (seen on the
    // emulator), so the only way out was killing the app. The system browser has
    // its own back navigation.
    #[cfg(mobile)]
    let player = crate::player::BrowserPlayer;
    #[cfg(desktop)]
    let player = AppWindowPlayer;
    player
        .open_with_options(&app, &ep, eff_monitor.as_deref(), eff_fullscreen, eff_clean, replaces.is_some())
        .map_err(|e| e.to_string())?;
    // On a phone the episode went to the system browser: there is no window to close.
    #[cfg(mobile)]
    let _ = replaces;
    // "Watch the next one": the finished episode would go on sounding behind it.
    #[cfg(desktop)]
    if let Some(win) = episode_window(&app, replaces.as_deref()) {
        let _ = win.close();
    }
    Ok(())
}

/// The window an episode is being watched in: never another one of the app.
#[cfg(desktop)]
pub(crate) fn episode_window(app: &AppHandle, label: Option<&str>) -> Option<tauri::WebviewWindow> {
    label
        .filter(|l| l.starts_with("viewer-") || *l == local_player::WINDOW)
        .and_then(|l| app.get_webview_window(l))
}

/// The screen a window is on, and whether it fills it.
#[cfg(desktop)]
pub(crate) fn screen_of(win: Option<&tauri::WebviewWindow>) -> (Option<String>, Option<bool>) {
    let full = win.and_then(|w| w.is_fullscreen().ok()).filter(|f| *f);
    let screen = win.and_then(|w| w.current_monitor().ok().flatten()).and_then(|m| m.name().cloned());
    (screen, full)
}

/// Address of a page of this computer with the trailer in it (`crate::trailer_page`).
#[tauri::command]
pub async fn trailer_page(site: String, id: String) -> Result<String, String> {
    crate::trailer_page::address(site, id).await
}

/// How far an unseen episode was watched in a viewer window.
#[derive(serde::Serialize)]
pub struct WatchPosition {
    pub episode_id: i64,
    pub seconds: f64,
    pub duration: f64,
}

/// The latest episodes left halfway, on every site that has them, last watched first.
#[tauri::command]
pub async fn watch_positions(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<WatchPosition>, String> {
    const LATEST: usize = 12;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let (urls, positions): (Vec<_>, Vec<_>) = crate::watch_progress::recent(&data_dir, usize::MAX).into_iter().unzip();
    // The finished ones are looked up too, on top of those asked for.
    let limit = LATEST + positions.iter().filter(|p| p.is_over()).count();
    let ids = state.with_db(|db| Ok(db.episode_ids_at(&urls, limit)?)).map_err(|e| e.to_string())?;
    Ok(halfway(ids, positions, LATEST))
}

/// `ids` and `positions` go address by address, last watched first.
fn halfway(ids: Vec<Vec<i64>>, positions: Vec<crate::watch_progress::Position>, limit: usize) -> Vec<WatchPosition> {
    let mut out = Vec::new();
    // Watched on two sites: the last one counts, and those come first.
    let mut told = std::collections::HashSet::new();
    let mut shown = 0;
    for (ids, position) in ids.into_iter().zip(positions) {
        let new: Vec<i64> = ids.into_iter().filter(|id| told.insert(*id)).collect();
        if position.is_over() || new.is_empty() {
            continue;
        }
        out.extend(new.into_iter().map(|episode_id| WatchPosition { episode_id, seconds: position.t, duration: position.d }));
        shown += 1;
        if shown == limit {
            break;
        }
    }
    out
}

/// Lists all currently connected/available displays/monitors on the system.
#[tauri::command]
pub async fn list_monitors(app: AppHandle) -> Result<Vec<crate::models::MonitorOption>, String> {
    let monitors = app.available_monitors().map_err(|e| e.to_string())?;
    let primary = app.primary_monitor().ok().flatten();
    let result = monitors
        .into_iter()
        .enumerate()
        .map(|(idx, m)| {
            let is_primary = primary
                .as_ref()
                .map(|p| p.name() == m.name() && p.position() == m.position())
                .unwrap_or(false);
            let name = m.name().cloned().unwrap_or_else(|| format!("Display {}", idx + 1));
            let id = m.name().cloned().unwrap_or_else(|| format!("index-{}", idx));
            crate::models::MonitorOption {
                id,
                name,
                index: idx,
                is_primary,
                width: m.size().width,
                height: m.size().height,
            }
        })
        .collect();
    Ok(result)
}

/// Retrieves stored player playback preferences (target monitor and fullscreen).
#[tauri::command]
pub async fn get_player_settings(state: State<'_, AppState>) -> Result<crate::models::PlayerSettings, String> {
    Ok(state.with_db(|db| {
        let monitor = db.get_player_monitor()?;
        let fullscreen = db.get_player_fullscreen()?;
        let clean = db.get_player_clean()?;
        let adblock = db.get_player_adblock()?;
        let ads_blocked = db.get_ads_blocked()?.saturating_add(crate::ad_block::blocked_count());
        Ok(crate::models::PlayerSettings { monitor, fullscreen, clean, adblock, skip: db.get_player_skip()?, next: db.get_player_next()?, ads_blocked })
    })?)
}

/// Persists player playback preferences (target monitor and fullscreen).
#[tauri::command]
pub async fn set_player_settings(
    state: State<'_, AppState>,
    monitor: Option<String>,
    fullscreen: bool,
    clean: bool,
    adblock: Option<bool>,
    skip: Option<crate::skip_times::SkipMode>,
    next: Option<crate::skip_times::SkipMode>,
) -> Result<(), String> {
    Ok(state.with_db(|db| {
        db.set_player_monitor(monitor.as_deref())?;
        db.set_player_fullscreen(fullscreen)?;
        db.set_player_clean(clean)?;
        if let Some(adblock) = adblock {
            db.set_player_adblock(adblock)?;
            crate::ad_block::set_engine_enabled(adblock);
        }
        if let Some(skip) = skip {
            db.set_player_skip(skip)?;
        }
        if let Some(next) = next {
            db.set_player_next(next)?;
        }
        Ok(())
    })?)
}

/// A streaming site source for an episode.
#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct EpisodeSource {
    pub episode_id: i64,
    pub site_id: String,
    pub site_name: String,
    pub url: String,
}

/// Helper to get a human-friendly display name for a site slug.
fn site_display_name(site_id: &str) -> String {
    crate::adapter::all_sites()
        .iter()
        .find(|s| s.id == site_id)
        .map(|s| s.name.to_string())
        .unwrap_or_else(|| site_id.to_string())
}

/// Pure ordering of episode sources:
/// 1. De-duplicates by `site_id` (keeping the first occurrence).
/// 2. Sorts:
///    - Active site first (if present).
///    - Then by position in the configured `priority` list.
///    - Then unknown sites (not in `priority`) ordered alphabetically by `site_id`.
///
/// Stable sort.
pub(crate) fn order_sources(
    list: Vec<EpisodeSource>,
    active: &str,
    priority: &[String],
) -> Vec<EpisodeSource> {
    let mut deduped = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in list {
        if seen.insert(item.site_id.clone()) {
            deduped.push(item);
        }
    }

    fn key<'a>(s: &'a EpisodeSource, active: &str, priority: &[String]) -> (u8, usize, &'a str) {
        if !active.is_empty() && s.site_id == active {
            (0, 0, "")
        } else if let Some(pos) = priority.iter().position(|p| p == &s.site_id) {
            (1, pos, "")
        } else {
            (2, 0, s.site_id.as_str())
        }
    }
    deduped.sort_by(|a, b| key(a, active, priority).cmp(&key(b, active, priority)));

    deduped
}

/// Assemble sources for `episode_id` by querying its row from the database
/// (its url and site_id) plus any sibling episodes in the same canonical group.
/// Returns an empty Vec if the episode id does not exist.
pub fn assemble_episode_sources(db: &crate::db::Db, episode_id: i64) -> Result<Vec<EpisodeSource>, String> {
    let clicked: Option<(String, String)> = db
        .conn
        .query_row(
            "SELECT COALESCE(so.site_id, ''), e.url
             FROM episodes e
             JOIN series s ON s.id = e.series_id
             LEFT JOIN sources so ON so.id = s.source_id
             WHERE e.id = ?1",
            [episode_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;

    let (clicked_site_id, clicked_url) = match clicked {
        Some(v) => v,
        None => return Ok(vec![]),
    };

    let mut sources = Vec::new();
    sources.push(EpisodeSource {
        episode_id,
        site_id: clicked_site_id.clone(),
        site_name: site_display_name(&clicked_site_id),
        url: clicked_url,
    });

    let siblings = db.sibling_episodes(episode_id).map_err(|e| e.to_string())?;
    for sib in siblings.into_iter().filter(|s| !s.site_id.is_empty()) {
        sources.push(EpisodeSource {
            episode_id: sib.episode_id,
            site_id: sib.site_id.clone(),
            site_name: site_display_name(&sib.site_id),
            url: sib.url,
        });
    }

    Ok(sources)
}

/// Retrieves all compatible site sources for an episode, with the active site
/// first, followed by priority order.
#[tauri::command]
pub async fn episode_sources(
    state: State<'_, AppState>,
    episode_id: i64,
) -> Result<Vec<EpisodeSource>, String> {
    let active = state.active_site_id.lock_or_recover().clone();
    let found = state.with_db(|db| {
        let sources = assemble_episode_sources(db, episode_id).map_err(crate::error::AppError::Other)?;
        if sources.is_empty() {
            return Ok(None);
        }
        let known: Vec<&str> = crate::adapter::all_sites().iter().map(|s| s.id).collect();
        let priority = db.get_site_priority(&known)?;
        Ok(Some((sources, priority)))
    })?;
    let Some((sources, priority)) = found else {
        return Ok(vec![]);
    };
    Ok(order_sources(sources, &active, &priority))
}


/// Mark an episode seen/unseen, cascading to keep watching gap-free: marking
/// seen also marks every earlier episode of the series seen; marking unseen
/// also marks every later one unseen. When marking seen, the downloaded video
/// files of the episodes it flips are deleted from disk once the Undo is gone,
/// if auto-delete is enabled in settings. `joins` is the `undo` of an earlier mark of the show that
/// is one action with this one: both are undone together, with that number.
#[tauri::command]
pub async fn set_seen_cascade(
    app: AppHandle,
    state: State<'_, AppState>,
    series_id: i64,
    number: String,
    seen: bool,
    from_pending: Option<bool>,
    joins: Option<u64>,
) -> Result<Marked, String> {
    let (losing, finished, sids, marked) = state.with_db(|db| {
        let mut sids = db
            .canonical_series_ids(series_id)
            .unwrap_or_else(|_| vec![series_id]);
        if sids.is_empty() {
            sids.push(series_id);
        }
        // Collect the IDs that will flip to seen BEFORE the cascade runs, so we
        // know which downloads to clean up afterwards.
        let affected_ids = if seen {
            let mut ids = Vec::new();
            let now = chrono::Utc::now().timestamp();
            let clicked_align = db.row_align(series_id, now).ok();
            let canonical = crate::db::parse_ep_number(&number)
                .and_then(|n| clicked_align.as_ref()?.to_canonical(n));
            if let Some(c) = canonical {
                for &sid in &sids {
                    if let Ok(align) = db.row_align(sid, now) {
                        let num_str = crate::db::episode_align::format_ep_number(align.to_row(c));
                        if let Ok(ep_ids) = db.episode_ids_in_cascade(sid, &num_str, true) {
                            ids.extend(ep_ids);
                        }
                    }
                }
            } else if let Ok(ep_ids) = db.episode_ids_in_cascade(series_id, &number, true) {
                ids.extend(ep_ids);
            }
            ids
        } else {
            vec![]
        };
        let losing = if db.get_auto_delete_seen_downloads().unwrap_or(true) {
            downloads_to_lose(db, affected_ids)
        } else {
            Vec::new()
        };
        let was_finished = db.finished_total(&sids).ok().flatten().is_some();
        let before = db.seen_marks(&sids)?;
        if seen && from_pending == Some(true) {
            db.set_seen_cascade_from_pending(series_id, &sids, &number)?;
        } else {
            db.set_seen_cascade_in(series_id, &sids, &number, seen)?;
        }
        // Only the mark that ends the show tells it; taking that mark back withdraws its card.
        let finished = match (was_finished, seen) {
            (false, true) => db.finished_show(series_id, &sids).ok().flatten().map(Some),
            (true, false) => Some(None),
            _ => None,
        };
        let changed = db.seen_marks(&sids)?.changed_since(&before);
        let marked = Marked { changed, undo: keep_for_undo(before, joins) };
        delete_later(db, &losing, marked.undo);
        Ok((losing, finished, sids, marked))
    })?;
    if let Some(card) = finished {
        let _ = app.emit("show-finished", serde_json::json!({ "series_ids": sids, "card": card }));
    }

    if !losing.is_empty() {
        let (app, mark) = (app.clone(), marked.undo);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(DELETE_AFTER).await;
            delete_marked_downloads(&app, Some(mark));
        });
    }
    Ok(marked)
}

/// What `set_seen_cascade` did.
#[derive(serde::Serialize)]
pub struct Marked {
    /// How many episodes or chapters changed.
    pub(super) changed: usize,
    /// For `undo_seen` or `manga_undo_read`.
    pub(super) undo: u64,
}

/// The marks of each show as they were before the last clicks, dates included: an un-marking leaves
/// those nowhere else. Until the app closes.
static BEFORE_MARKS: std::sync::Mutex<Vec<(u64, crate::db::SeenMarks)>> = std::sync::Mutex::new(Vec::new());
const UNDOS_KEPT: usize = 5;

fn keep_for_undo(marks: crate::db::SeenMarks, joins: Option<u64>) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let mut kept = BEFORE_MARKS.lock_or_recover();
    // What the first of the two found covers the second, unless somebody marked the show in between.
    let last_of_show = kept.iter().rev().find(|(_, before)| before.sids.iter().any(|sid| marks.sids.contains(sid)));
    if let Some((id, _)) = last_of_show.filter(|(id, _)| Some(*id) == joins) {
        return *id;
    }
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    kept.push((id, marks));
    if kept.len() > UNDOS_KEPT {
        kept.remove(0);
    }
    id
}

/// The marks to go back to, unless the show was marked again since (in the player, for instance):
/// that would be undone with it.
fn take_undo(id: u64) -> Option<crate::db::SeenMarks> {
    let mut kept = BEFORE_MARKS.lock_or_recover();
    let at = kept.iter().position(|(kept_id, _)| *kept_id == id)?;
    let touched_since = kept[at + 1..].iter().any(|(_, later)| later.sids.iter().any(|sid| kept[at].1.sids.contains(sid)));
    (!touched_since).then(|| kept.remove(at).1)
}

/// Undoes one `set_seen_cascade`, by the number it answered.
#[tauri::command]
pub async fn undo_seen(app: AppHandle, state: State<'_, AppState>, undo: u64) -> Result<(), String> {
    let Some(marks) = take_undo(undo) else {
        return Err("nothing to undo".into());
    };
    state.with_db(|db| {
        db.restore_seen_marks(&marks)?;
        if db.finished_total(&marks.sids)?.is_none() {
            let _ = app.emit("show-finished", serde_json::json!({ "series_ids": &marks.sids, "card": null }));
        }
        Ok(())
    })?;
    Ok(())
}

/// Hard-delete a series row outright — used for "Eliminar del todo" on
/// discarded backlog rows, which never have episodes so this is always
/// safe there. Also cleans up any downloaded files and the series directory.
#[tauri::command]
pub async fn delete_series(
    app: AppHandle,
    state: State<'_, AppState>,
    series_id: i64,
) -> Result<(), String> {
    let running: Vec<i64> = {
        state.with_db(|db| {
            Ok(db
                .list_series_episodes(series_id)?
                .into_iter()
                .filter(|e| e.download_status.as_deref() == Some("downloading"))
                .map(|e| e.id)
                .collect())
        })?
    };
    // A running download would otherwise finish into a folder of a series
    // that no longer exists, leaving an orphan behind.
    crate::commands::download::stop(&app, &running);
    let (paths, downloads_dir) = {
        state.with_db(|db| {
            let paths = db.series_downloaded_paths(series_id).unwrap_or_default();
            db.delete_series(series_id)?;
            let dir = app.path().app_data_dir().ok().map(|d| d.join("downloads"));
            Ok((paths, dir))
        })?
    };
    if let Some(ref dir) = downloads_dir {
        crate::commands::storage::delete_series_files_and_dir(dir, series_id, &paths);
    }
    Ok(())
}

/// Longer than the screens offer Undo (10 s, as `UNDO_MS` in `src/components/useMarkUndo.ts`): a
/// deleted file cannot be brought back. The toast waits while the pointer is on it, which the margin
/// only covers in part.
const DELETE_AFTER: std::time::Duration = std::time::Duration::from_secs(15);

/// Setting with the downloads of marked episodes that wait to be deleted, as `episode:mark` pairs.
/// Stored, so that closing the app within the wait does not leave the files for ever.
const WAITING: &str = "downloads_to_delete";

fn waiting(db: &crate::db::Db) -> Vec<(i64, u64)> {
    let stored = db.get_setting(WAITING).ok().flatten().unwrap_or_default();
    stored
        .split(',')
        .filter_map(|pair| pair.split_once(':'))
        .filter_map(|(id, mark)| Some((id.parse().ok()?, mark.parse().ok()?)))
        .collect()
}

fn keep_waiting(db: &crate::db::Db, list: &[(i64, u64)]) {
    let stored: Vec<String> = list.iter().map(|(id, mark)| format!("{id}:{mark}")).collect();
    if let Err(e) = db.set_setting(WAITING, &stored.join(",")) {
        crate::file_log::warn(&format!("download: could not keep what waits to be deleted: {e}"));
    }
}

fn has_or_gets_file(e: &crate::models::Episode) -> bool {
    e.download_path.is_some() || e.download_status.as_deref() == Some("downloading")
}

/// Of the episodes a mark covers, those it is about to flip and that have a file or are getting it.
/// One seen before stays out: Undo leaves it seen, and its file would go anyway.
fn downloads_to_lose(db: &crate::db::Db, ids: Vec<i64>) -> Vec<i64> {
    ids.into_iter()
        .filter(|id| db.get_episode(*id).is_ok_and(|e| !e.seen && has_or_gets_file(&e)))
        .collect()
}

/// A later mark of the same episode takes it over, so that its own Undo has the whole wait.
fn delete_later(db: &crate::db::Db, ids: &[i64], mark: u64) {
    if ids.is_empty() {
        return;
    }
    let mut list = waiting(db);
    list.retain(|(id, _)| !ids.contains(id));
    list.extend(ids.iter().map(|id| (*id, mark)));
    keep_waiting(db, &list);
}

/// The episode was asked for again: the new file is not the one that was waiting.
pub(crate) fn forget_deletion(db: &crate::db::Db, episode_id: i64) {
    let mut list = waiting(db);
    let before = list.len();
    list.retain(|(id, _)| *id != episode_id);
    if list.len() != before {
        keep_waiting(db, &list);
    }
}

/// Of the downloads cut off by closing the app, those to go on with: not one whose file was waiting
/// to be deleted. Asked before `delete_due`, which forgets an episode with no file.
pub(crate) fn still_wanted(db: &crate::db::Db, interrupted: Vec<i64>) -> Vec<i64> {
    if !db.get_auto_delete_seen_downloads().unwrap_or(true) {
        return interrupted;
    }
    let waiting = waiting(db);
    interrupted
        .into_iter()
        .filter(|id| !(waiting.iter().any(|(marked, _)| marked == id) && db.get_episode(*id).is_ok_and(|e| e.seen)))
        .collect()
}

/// Deletes what waits for `mark` or was left by an earlier one (`None`: all, at startup) and is still
/// seen. Answers the episodes left without their file.
fn delete_due(db: &crate::db::Db, mark: Option<u64>, dir: Option<&std::path::Path>) -> Vec<i64> {
    let (due, mut rest): (Vec<_>, Vec<_>) =
        waiting(db).into_iter().partition(|(_, of)| mark.is_none_or(|mark| *of <= mark));
    if due.is_empty() {
        return Vec::new();
    }
    let auto_delete = db.get_auto_delete_seen_downloads().unwrap_or(true);
    let seen: Vec<i64> = due
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| auto_delete && db.get_episode(*id).is_ok_and(|e| e.seen))
        .collect();
    // The one on screen in the player goes when it is left.
    let gone = cleanup_downloads(db, &local_player::hold(seen.clone()), dir);
    // Still on screen, still downloading or open in another program: the next mark or start tries again.
    let left = |id: &i64| seen.contains(id) && !gone.contains(id) && db.get_episode(*id).is_ok_and(|e| has_or_gets_file(&e));
    rest.extend(due.into_iter().filter(|(id, _)| left(id)));
    keep_waiting(db, &rest);
    gone
}

/// `delete_due`, and the screens read those episodes again.
pub(crate) fn delete_marked_downloads(app: &AppHandle, mark: Option<u64>) {
    let dir = app.path().app_data_dir().ok().map(|d| d.join("downloads"));
    match app.state::<AppState>().with_db(|db| Ok(delete_due(db, mark, dir.as_deref()))) {
        Ok(gone) => gone.into_iter().for_each(|id| super::download::announce_gone(app, id)),
        Err(e) => crate::file_log::warn(&format!("download: seen episodes not cleaned up: {e}")),
    }
}

/// Delete downloaded video files from disk and clear their DB columns.
/// Best-effort: a missing file is not an error (the column is still cleared
/// to avoid an orphaned "downloaded" state forever). Also removes parent
/// series folder if it becomes empty. Answers the episodes it cleared.
pub(crate) fn cleanup_downloads(
    db: &crate::db::Db,
    episode_ids: &[i64],
    downloads_dir: Option<&std::path::Path>,
) -> Vec<i64> {
    match db.downloaded_paths(episode_ids) {
        Ok(paths) => {
            let mut cleaned = Vec::new();
            for (id, path) in &paths {
                let p = std::path::Path::new(path);
                let can_delete = match downloads_dir {
                    Some(dir) => crate::download_safety::is_safe_file_in_dir(dir, p),
                    None => p.is_file(),
                };
                if can_delete {
                    match std::fs::remove_file(p) {
                        Ok(()) => {
                            cleaned.push(*id);
                            if let Some(parent) = p.parent() {
                                if let Some(dir) = downloads_dir {
                                    crate::download_safety::remove_empty_dir_in_dir(dir, parent);
                                } else {
                                    let _ = std::fs::remove_dir(parent);
                                }
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                            cleaned.push(*id);
                        }
                        Err(e) => {
                            eprintln!("[download] failed to delete {path}: {e}");
                        }
                    }
                } else if !p.exists() {
                    cleaned.push(*id);
                }
            }
            if !cleaned.is_empty() {
                if let Err(e) = db.clear_download_columns(&cleaned) {
                    eprintln!("[download] failed to clear download columns: {e}");
                }
            }
            cleaned
        }
        Err(e) => {
            eprintln!("[download] failed to query download paths: {e}");
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_episode_finished_elsewhere_is_not_left_halfway() {
        let at = |t: f64| crate::watch_progress::Position { t, d: 1400.0, at: 1 };
        let ids = vec![vec![2, 1], vec![1, 2], vec![3], vec![4]];
        let shown = halfway(ids, vec![at(0.0), at(700.0), at(300.0), at(200.0)], 1);
        assert_eq!(shown.iter().map(|p| p.episode_id).collect::<Vec<_>>(), [3]);
    }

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

    /// A show with downloaded episodes 1 to `n`. Their ids are far from the ones the player's test
    /// puts on screen.
    fn downloaded(name: &str, n: usize) -> (Db, i64, std::path::PathBuf, Vec<(i64, std::path::PathBuf)>) {
        let root = std::env::temp_dir().join(format!("aot-later-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("s", "b", "animeytx").unwrap();
        let sid = db.upsert_series(src, &series_stub()).unwrap();
        insert_episodes(&db, sid, n);
        db.conn.execute("UPDATE episodes SET id = id + 7000", []).unwrap();
        let dir = root.join(sid.to_string());
        std::fs::create_dir_all(&dir).unwrap();
        let mut files = Vec::new();
        for i in 1..=n as i64 {
            let file = dir.join(format!("{i}.mp4"));
            std::fs::write(&file, b"x").unwrap();
            db.set_download_status(7000 + i, "downloaded", Some(&file.to_string_lossy())).unwrap();
            files.push((7000 + i, file));
        }
        (db, sid, root, files)
    }

    fn mark(db: &Db, sid: i64, number: &str, tag: u64) {
        let ids = downloads_to_lose(db, db.episode_ids_in_cascade(sid, number, true).unwrap());
        db.set_seen_cascade(sid, number, true).unwrap();
        delete_later(db, &ids, tag);
    }

    #[test]
    fn a_marked_download_goes_only_after_the_undo_window() {
        let (db, sid, root, files) = downloaded("window", 1);
        mark(&db, sid, "1", 1);
        assert!(files[0].1.exists(), "Undo could not bring it back");
        assert_eq!(delete_due(&db, Some(1), Some(&root)), [files[0].0]);
        assert!(!files[0].1.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_mark_taken_back_keeps_every_file() {
        let (db, sid, root, files) = downloaded("undo", 2);
        // Seen before this mark: its file was kept, and Undo cannot give it back.
        db.set_seen_cascade(sid, "1", true).unwrap();
        let before = db.seen_marks(&[sid]).unwrap();
        mark(&db, sid, "2", 1);
        db.restore_seen_marks(&before).unwrap();
        delete_due(&db, Some(1), Some(&root));
        assert!(files[0].1.exists() && files[1].1.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_second_mark_has_its_own_window_and_a_new_download_is_kept() {
        let (db, sid, root, files) = downloaded("again", 2);
        mark(&db, sid, "1", 1);
        db.set_seen_cascade(sid, "1", false).unwrap();
        mark(&db, sid, "1", 2);
        delete_due(&db, Some(1), Some(&root));
        assert!(files[0].1.exists(), "the first timer is not the second mark's");
        // Deleted by hand and asked for again within the window.
        forget_deletion(&db, files[0].0);
        delete_due(&db, Some(2), Some(&root));
        assert!(files[0].1.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_could_not_be_deleted_yet_is_tried_again() {
        let (db, sid, root, files) = downloaded("retry", 3);
        // One that cannot be removed, as a file open in another program on Windows, and one on its way.
        std::fs::remove_file(&files[0].1).unwrap();
        std::fs::create_dir(&files[0].1).unwrap();
        db.clear_download_columns(&[files[1].0]).unwrap();
        db.set_download_status(files[1].0, "downloading", None).unwrap();
        mark(&db, sid, "2", 1);
        assert!(delete_due(&db, Some(1), Some(&root)).is_empty());

        std::fs::remove_dir(&files[0].1).unwrap();
        std::fs::write(&files[0].1, b"x").unwrap();
        db.set_download_status(files[1].0, "downloaded", Some(&files[1].1.to_string_lossy())).unwrap();
        mark(&db, sid, "3", 2);
        assert_eq!(delete_due(&db, Some(2), Some(&root)).len(), 3);
        assert!(files.iter().all(|(_, file)| !file.exists()));
        assert!(waiting(&db).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn closing_inside_the_window_leaves_the_deletion_for_the_next_start() {
        let (db, sid, root, files) = downloaded("closed", 2);
        // Watched before and downloaded again on purpose.
        db.set_seen_cascade(sid, "1", true).unwrap();
        mark(&db, sid, "2", 1);
        assert_eq!(delete_due(&db, None, Some(&root)), [files[1].0]);
        assert!(files[0].1.exists() && !files[1].1.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_download_marked_seen_and_cut_off_is_not_started_again() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("s", "b", "animeytx").unwrap();
        let sid = db.upsert_series(src, &series_stub()).unwrap();
        let ids = insert_episodes(&db, sid, 3);
        // Watched before and asked for again on purpose.
        db.set_seen_cascade(sid, "1", true).unwrap();
        for id in [ids[0], ids[1], ids[2]] {
            db.set_download_status(id, "downloading", None).unwrap();
        }
        mark(&db, sid, "2", 1);
        // The app closes here, and the next start does this in order.
        let interrupted = db.clear_interrupted_downloads().unwrap();
        assert_eq!(still_wanted(&db, interrupted.clone()), [ids[0], ids[2]]);
        // With the setting off a marked episode keeps its file, so it goes on.
        db.set_auto_delete_seen_downloads(false).unwrap();
        assert_eq!(still_wanted(&db, interrupted.clone()), interrupted);
    }

    #[test]
    fn two_marks_that_are_one_action_have_one_undo() {
        let db = Db::open(":memory:").unwrap();
        let marks = |sids: &[i64]| db.seen_marks(sids).unwrap();
        let first = keep_for_undo(marks(&[901, 902]), None);
        assert_eq!(keep_for_undo(marks(&[901, 902]), Some(first)), first);
        // Marks in other shows do not push it out before its time: it takes one place, not two.
        for sid in 911..915 {
            keep_for_undo(marks(&[sid]), None);
        }
        assert!(take_undo(first).is_some());
        assert!(take_undo(first).is_none());

        // The show was marked by somebody else between the two: they are no longer one action.
        let first = keep_for_undo(marks(&[901]), None);
        keep_for_undo(marks(&[901]), None);
        let second = keep_for_undo(marks(&[901]), Some(first));
        assert_ne!(second, first);
        assert!(take_undo(first).is_none());
        assert!(take_undo(second).is_some());
    }

    #[test]
    fn cleanup_downloads_deletes_file_and_clears_db() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let s = crate::models::Series {
            id: 0, slug: "test".into(), title: "Test".into(),
            url: "https://site/tv/test/".into(), cover_url: None, is_airing: false, followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let sid = db.upsert_series(src, &s).unwrap();

        let (ep_id, _) = db.insert_episode(&crate::models::Episode {
            id: 0, series_id: sid, number: "1".into(), title: None,
            url: "https://site/test-1".into(), released_at: None, seen: false,
            download_path: None, download_status: None,
        }).unwrap();

        // Create a fake downloaded file on disk
        let temp_file = std::env::temp_dir().join(format!("aot_seen_dl_test_{}.mp4", ep_id));
        std::fs::write(&temp_file, b"video-content").unwrap();
        assert!(temp_file.exists());

        db.set_download_status(ep_id, "downloaded", Some(temp_file.to_str().unwrap())).unwrap();

        // Call cleanup_downloads
        cleanup_downloads(&db, &[ep_id], None);

        // Verify the file was removed from disk
        assert!(!temp_file.exists(), "Downloaded file should be deleted upon cleanup");

        // Verify the DB columns were cleared
        let ep = db.get_episode(ep_id).unwrap();
        assert!(ep.download_path.is_none());
        assert!(ep.download_status.is_none());
    }

    #[test]
    fn cascade_deletes_downloaded_files_up_to_number() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let s = crate::models::Series {
            id: 0, slug: "test-cascade".into(), title: "Test Cascade".into(),
            url: "https://site/tv/test-cascade/".into(), cover_url: None, is_airing: false, followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let sid = db.upsert_series(src, &s).unwrap();

        // Create 3 episodes: 1, 2, 3
        let mut ep_ids = Vec::new();
        let mut temp_files = Vec::new();
        for num in ["1", "2", "3"] {
            let (ep_id, _) = db.insert_episode(&crate::models::Episode {
                id: 0, series_id: sid, number: num.to_string(), title: None,
                url: format!("https://site/test-{}", num), released_at: None, seen: false,
                download_path: None, download_status: None,
            }).unwrap();
            ep_ids.push(ep_id);

            let temp_file = std::env::temp_dir().join(format!("aot_cascade_dl_test_{}_{}.mp4", sid, num));
            std::fs::write(&temp_file, b"content").unwrap();
            assert!(temp_file.exists());
            db.set_download_status(ep_id, "downloaded", Some(temp_file.to_str().unwrap())).unwrap();
            temp_files.push(temp_file);
        }

        // Collect affected IDs before cascade
        let affected_ids = db.episode_ids_in_cascade(sid, "3", true).unwrap();
        assert_eq!(affected_ids.len(), 3);
        db.set_seen_cascade(sid, "3", true).unwrap();
        cleanup_downloads(&db, &affected_ids, None);

        // All 3 files should be deleted from disk
        for file in &temp_files {
            assert!(!file.exists(), "File {:?} should have been deleted", file);
        }

        // All 3 episodes should have cleared download columns and seen=true
        for ep_id in &ep_ids {
            let ep = db.get_episode(*ep_id).unwrap();
            assert!(ep.seen);
            assert!(ep.download_path.is_none());
            assert!(ep.download_status.is_none());
        }
    }

    #[test]
    fn cleanup_downloads_removes_series_dir_when_it_becomes_empty() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = db.upsert_series(src, &crate::models::Series {
            id: 0, slug: "test-dir-clean".into(), title: "Test Dir Clean".into(),
            url: "https://site/tv/test-dir-clean/".into(), cover_url: None, is_airing: false, followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        }).unwrap();

        let (ep_id, _) = db.insert_episode(&crate::models::Episode {
            id: 0, series_id: sid, number: "1".into(), title: None,
            url: "https://site/test-1".into(), released_at: None, seen: false,
            download_path: None, download_status: None,
        }).unwrap();

        let temp_root = std::env::temp_dir().join(format!("aot_dl_dir_test_{}", sid));
        let series_dir = temp_root.join(sid.to_string());
        std::fs::create_dir_all(&series_dir).unwrap();
        let ep_file = series_dir.join(format!("{}.mp4", ep_id));
        std::fs::write(&ep_file, b"video").unwrap();

        db.set_download_status(ep_id, "downloaded", Some(ep_file.to_str().unwrap())).unwrap();

        cleanup_downloads(&db, &[ep_id], Some(&temp_root));

        assert!(!ep_file.exists());
        assert!(!series_dir.exists(), "Series folder should be removed when empty");
        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn cleanup_downloads_preserves_series_dir_when_other_episodes_remain() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = db.upsert_series(src, &crate::models::Series {
            id: 0, slug: "test-dir-keep".into(), title: "Test Dir Keep".into(),
            url: "https://site/tv/test-dir-keep/".into(), cover_url: None, is_airing: false, followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        }).unwrap();

        let (ep1, _) = db.insert_episode(&crate::models::Episode {
            id: 0, series_id: sid, number: "1".into(), title: None,
            url: "https://site/test-1".into(), released_at: None, seen: false,
            download_path: None, download_status: None,
        }).unwrap();
        let (ep2, _) = db.insert_episode(&crate::models::Episode {
            id: 0, series_id: sid, number: "2".into(), title: None,
            url: "https://site/test-2".into(), released_at: None, seen: false,
            download_path: None, download_status: None,
        }).unwrap();

        let temp_root = std::env::temp_dir().join(format!("aot_dl_dir_keep_{}", sid));
        let series_dir = temp_root.join(sid.to_string());
        std::fs::create_dir_all(&series_dir).unwrap();
        let file1 = series_dir.join(format!("{}.mp4", ep1));
        let file2 = series_dir.join(format!("{}.mp4", ep2));
        std::fs::write(&file1, b"vid1").unwrap();
        std::fs::write(&file2, b"vid2").unwrap();

        db.set_download_status(ep1, "downloaded", Some(file1.to_str().unwrap())).unwrap();
        db.set_download_status(ep2, "downloaded", Some(file2.to_str().unwrap())).unwrap();

        // Cleanup only ep1
        cleanup_downloads(&db, &[ep1], Some(&temp_root));

        assert!(!file1.exists());
        assert!(file2.exists());
        assert!(series_dir.exists(), "Series folder should remain when other files are present");
        let _ = std::fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn order_sources_active_first_and_priority() {
        let list = vec![
            EpisodeSource { episode_id: 1, site_id: "tioanime".into(), site_name: "TioAnime".into(), url: "u1".into() },
            EpisodeSource { episode_id: 2, site_id: "animeflv".into(), site_name: "AnimeFLV".into(), url: "u2".into() },
            EpisodeSource { episode_id: 3, site_id: "animeytx".into(), site_name: "AnimeYT".into(), url: "u3".into() },
        ];
        let priority = vec!["animeytx".into(), "tioanime".into(), "animeflv".into()];
        let ordered = order_sources(list, "animeflv", &priority);
        let ids: Vec<&str> = ordered.iter().map(|s| s.site_id.as_str()).collect();
        assert_eq!(ids, vec!["animeflv", "animeytx", "tioanime"]);
    }

    #[test]
    fn order_sources_active_absent_pure_priority() {
        let list = vec![
            EpisodeSource { episode_id: 1, site_id: "tioanime".into(), site_name: "TioAnime".into(), url: "u1".into() },
            EpisodeSource { episode_id: 2, site_id: "animeytx".into(), site_name: "AnimeYT".into(), url: "u2".into() },
        ];
        let priority = vec!["animeytx".into(), "tioanime".into(), "animeflv".into()];
        let ordered = order_sources(list, "jkanime", &priority);
        let ids: Vec<&str> = ordered.iter().map(|s| s.site_id.as_str()).collect();
        assert_eq!(ids, vec!["animeytx", "tioanime"]);
    }

    #[test]
    fn order_sources_deduplicates_by_site_id_keeping_first() {
        let list = vec![
            EpisodeSource { episode_id: 1, site_id: "tioanime".into(), site_name: "TioAnime 1".into(), url: "u1".into() },
            EpisodeSource { episode_id: 2, site_id: "tioanime".into(), site_name: "TioAnime 2".into(), url: "u2".into() },
            EpisodeSource { episode_id: 3, site_id: "animeflv".into(), site_name: "AnimeFLV".into(), url: "u3".into() },
        ];
        let priority = vec!["tioanime".into(), "animeflv".into()];
        let ordered = order_sources(list, "tioanime", &priority);
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].episode_id, 1);
        assert_eq!(ordered[0].site_id, "tioanime");
        assert_eq!(ordered[1].episode_id, 3);
        assert_eq!(ordered[1].site_id, "animeflv");
    }

    #[test]
    fn order_sources_unknown_sites_after_known_ordered_by_site_id() {
        let list = vec![
            EpisodeSource { episode_id: 1, site_id: "zzz_unknown".into(), site_name: "ZZZ".into(), url: "u1".into() },
            EpisodeSource { episode_id: 2, site_id: "tioanime".into(), site_name: "TioAnime".into(), url: "u2".into() },
            EpisodeSource { episode_id: 3, site_id: "aaa_unknown".into(), site_name: "AAA".into(), url: "u3".into() },
        ];
        let priority = vec!["tioanime".into()];
        let ordered = order_sources(list, "none", &priority);
        let ids: Vec<&str> = ordered.iter().map(|s| s.site_id.as_str()).collect();
        assert_eq!(ids, vec!["tioanime", "aaa_unknown", "zzz_unknown"]);
    }

    #[test]
    fn assemble_episode_sources_includes_clicked_and_siblings() {
        let db = Db::open(":memory:").unwrap();
        let src_a = db.upsert_source("AnimeYT", "https://animeyt.cc", "animeytx").unwrap();
        let src_b = db.upsert_source("TioAnime", "https://tioanime.com", "tioanime").unwrap();

        let s_a = crate::models::Series {
            id: 0, slug: "frieren-yt".into(), title: "Sousou no Frieren".into(),
            url: "https://animeyt.cc/tv/frieren/".into(), cover_url: None, is_airing: true, followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let sid_a = db.upsert_series(src_a, &s_a).unwrap();

        let s_b = crate::models::Series {
            id: 0, slug: "frieren-tio".into(), title: "Sousou no Frieren".into(),
            url: "https://tioanime.com/anime/frieren".into(), cover_url: None, is_airing: true, followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let sid_b = db.upsert_series(src_b, &s_b).unwrap();

        // Link both series to the same anilist_id
        db.conn.execute("UPDATE series SET anilist_id = 154587 WHERE id IN (?1, ?2)", [sid_a, sid_b]).unwrap();

        let (ep_a, _) = db.insert_episode(&crate::models::Episode {
            id: 0, series_id: sid_a, number: "3".into(), title: None,
            url: "https://animeyt.cc/tv/frieren-3/".into(), released_at: None, seen: false,
            download_path: None, download_status: None,
        }).unwrap();

        let (ep_b, _) = db.insert_episode(&crate::models::Episode {
            id: 0, series_id: sid_b, number: "3".into(), title: None,
            url: "https://tioanime.com/ver/frieren-3".into(), released_at: None, seen: false,
            download_path: None, download_status: None,
        }).unwrap();

        let sources = assemble_episode_sources(&db, ep_a).unwrap();
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].episode_id, ep_a);
        assert_eq!(sources[0].site_id, "animeytx");
        assert_eq!(sources[0].site_name, "AnimeYT");
        assert_eq!(sources[0].url, "https://animeyt.cc/tv/frieren-3/");

        assert_eq!(sources[1].episode_id, ep_b);
        assert_eq!(sources[1].site_id, "tioanime");
        assert_eq!(sources[1].site_name, "TioAnime");
        assert_eq!(sources[1].url, "https://tioanime.com/ver/frieren-3");

        // Unknown episode id returns empty vec
        let unknown = assemble_episode_sources(&db, 99999).unwrap();
        assert!(unknown.is_empty());
    }
}

