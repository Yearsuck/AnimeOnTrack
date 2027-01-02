mod ad_block;
mod adapter;
mod anilist;
mod anizip;
mod backup;
mod catalog_snapshot;
mod clean_player;
mod commands;
mod dates;
mod extras_guard;
mod lock_util;
mod db;
mod diff;
mod domain_breaker;
mod error;
mod download_safety;
mod download_sources;
mod downloader;
mod file_log;
mod genres;
mod hls;
mod html_cache;
#[cfg(windows)]
mod idle_memory;
mod manga;
mod novel;
mod library_export;
mod list_import;
mod matching;
mod metered_data;
mod models;
mod page_fetch;
#[cfg(target_os = "linux")]
mod page_failure;
mod pair;
mod player;
mod read_memo;
mod recommend;
mod retry;
mod refresh_plan;
mod safe_dns;
mod safe_http;
mod scraper_engine;
mod swipe;
mod sync;
mod trailer_page;
mod video_server;
mod viewer_error;
mod viewer_guard;
mod cover_cache;
#[cfg(desktop)]
mod ui_watchdog;
mod skip_times;
mod watch_progress;
mod window_build;
mod window_fit;

use commands::AppState;
use tauri::Manager;

/// The app-data directory name used before 0.5.5, when the Tauri identifier
/// still carried the author's own name (`com.ernes.aot-scaffold`).
const LEGACY_APP_DATA_DIR: &str = "com.ernes.aot-scaffold";

/// One-time carry-over of the database from the pre-0.5.5 app-data directory.
///
/// Changing the Tauri identifier moves `app_data_dir()`, which would
/// otherwise strand an existing install's whole library — the exact reason
/// the identifier had been pinned until now (see CLAUDE.md). This copies the
/// old database across the first time the new location is empty.
///
/// Deliberately a **copy, not a move**: the old directory is left untouched
/// so a mistake here is recoverable by simply reinstalling the old build,
/// and so the two installs (which Windows treats as separate apps, since the
/// identifier is part of the product code) can't corrupt each other by
/// sharing one file. Does nothing when the new location already has a
/// database, so it never overwrites real data on later launches — including
/// the case where the user has since used the app and the *old* copy is now
/// the stale one.
fn migrate_legacy_app_data(new_dir: &std::path::Path) {
    let db_name = "animeontrack.sqlite";
    if new_dir.join(db_name).exists() {
        return;
    }
    // The legacy directory is a sibling of the new one — same parent
    // (%APPDATA% on Windows), different identifier-derived name.
    let Some(legacy_dir) = new_dir.parent().map(|p| p.join(LEGACY_APP_DATA_DIR)) else {
        return;
    };
    let legacy_db = legacy_dir.join(db_name);
    if !legacy_db.exists() {
        return;
    }
    match std::fs::copy(&legacy_db, new_dir.join(db_name)) {
        Ok(bytes) => eprintln!("[migrate] carried {bytes} bytes over from {LEGACY_APP_DATA_DIR}"),
        // Non-fatal: the app still opens, just with an empty library, and
        // the legacy file is still sitting there to retry or recover from.
        Err(e) => file_log::warn(&format!("[migrate] could not carry over the legacy database: {e}")),
    }
}

/// Append every panic (message + location) to `panic.log` next to the
/// database, on top of the default stderr behaviour.
///
/// A release build is a `windows_subsystem = "windows"` binary with no
/// console, so a panic message goes nowhere. That matters far more here than
/// in a normal Rust program: synchronous `#[tauri::command]`s run on the main
/// thread, invoked from the WebView2/COM callback, and a panic there cannot
/// unwind across the FFI boundary — the runtime aborts the process instead
/// (Windows exception `0xC0000409`, `FAST_FAIL_FATAL_APP_EXIT`). To the user
/// that is "the app just closed", with nothing to go on but a crash dump.
///
/// This is diagnosis, not a fix: the panic still aborts. It only means the
/// next one names its own file and line instead of costing a dump analysis.
fn install_panic_log(dir: &std::path::Path) {
    let log_path = dir.join("panic.log");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        let when = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown location".to_string());
        let _ = crate::commands::rotate_log_if_exceeds(&log_path, 512 * 1024);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = writeln!(f, "[{when}] panic at {location}: {info}");
        }
        crate::file_log::error(&format!("panic at {location}: {info}"));
        previous(info);
    }));
}

/// Whether the user turned off WebKitGTK's GPU path, as is common on virtual machines and some
/// NVIDIA setups.
#[cfg(target_os = "linux")]
fn software_rendering(var: impl Fn(&str) -> Option<String>) -> bool {
    ["WEBKIT_DISABLE_DMABUF_RENDERER", "WEBKIT_DISABLE_COMPOSITING_MODE"]
        .iter()
        .any(|name| var(name).is_some_and(|v| !v.is_empty() && v != "0"))
}

/// Without the GPU path WebKitGTK's web process segfaults in a view transition (seen on 2.50 when
/// opening a series), which leaves a blank window. The frontend already works without the API.
#[cfg(target_os = "linux")]
fn no_view_transitions<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("no-view-transitions")
        .js_init_script("delete Document.prototype.startViewTransition;".to_string())
        .build()
}

/// The app's commands are for its own two windows. A viewer window holds a scraped page, which
/// could load the app's own address and be taken for a local one.
fn may_call(window: &str) -> bool {
    window == "main" || window == commands::PLAYER_WINDOW
}

fn only_app_windows<R: tauri::Runtime>(
    handler: impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if may_call(invoke.message.webview_ref().label()) {
            return handler(invoke);
        }
        invoke.resolver.reject("not allowed from this window");
        true
    }
}

/// What the main window needs each time it is created.
fn prepare_main_window(main_win: &tauri::WebviewWindow) {
    window_fit::fit_window_to_work_area(main_win);
    #[cfg(windows)]
    idle_memory::watch(main_win);
    #[cfg(target_os = "linux")]
    viewer_guard::deny_downloads(main_win);
}

/// The app was launched again: its window comes to the front. It may have been closed while the
/// player or a viewer window kept the process alive, and then it is created again.
#[cfg(desktop)]
fn show_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }
    // Still starting: `setup` has the window on the way.
    if app.try_state::<AppState>().is_none() {
        return;
    }
    let app = app.clone();
    // A build cannot be waited for on the main thread, where this runs.
    std::thread::spawn(move || {
        let builder_app = app.clone();
        let built = window_build::build_window(&app, move || {
            let config = builder_app.config().app.windows.first().ok_or_else(|| anyhow::anyhow!("no window configured"))?;
            Ok(tauri::WebviewWindowBuilder::from_config(&builder_app, config)?.build()?)
        });
        match built {
            Ok(win) => prepare_main_window(&win),
            Err(e) => file_log::warn(&format!("could not open the main window again: {e}")),
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(desktop)]
    ui_watchdog::wait_for_relaunching_parent();
    let builder = tauri::Builder::default();
    // First: a second launch ends here, before it resets the running downloads, deletes their
    // `.part` files or opens the database that the first one is writing.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| show_main_window(app)));
    let builder = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init());
    // Updater and process-restart exist only on desktop.
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init());
    #[cfg(target_os = "linux")]
    let builder = if software_rendering(|name| std::env::var(name).ok()) {
        builder.plugin(no_view_transitions())
    } else {
        builder
    };
    // The scraper's Android backend (see scraper_engine::android).
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_webfetch::init());
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    // Android serves IPC while `setup` is still opening the database, so a window
    // created from the config calls commands before `AppState` is managed
    // ("state not managed"): the app hung on loading and then showed onboarding.
    #[cfg(mobile)]
    {
        context.config_mut().app.windows[0].create = false;
    }
    builder
        .setup(|app| {
            let dir = app.path().app_data_dir().expect("app data dir");
            std::fs::create_dir_all(&dir).ok();
            // Before anything that can panic below.
            install_panic_log(&dir);
            file_log::init(&dir);
            file_log::info(&format!("start v{}", env!("CARGO_PKG_VERSION")));
            // Carry the database over from the pre-0.5.5 app-data directory,
            // which was keyed on the old `com.ernes.aot-scaffold` identifier.
            // Runs before everything below, so the rest of startup sees a
            // populated directory exactly as if it had always been here.
            migrate_legacy_app_data(&dir);
            // If a validated restore was staged by `restore_latest` on the
            // previous run, swap it in now, before the DB connection is
            // opened (Windows won't let us touch the file while it's held
            // open). Never leaves the app unopenable — any inconsistency
            // just clears the marker and falls through to the existing DB.
            backup::apply_pending_restore(&dir);
            let db_path = dir.join("animeontrack.sqlite");
            let db = db::Db::open(db_path.to_str().unwrap()).expect("open db");
            // Nothing can be downloading at startup: reset rows left "downloading" by a
            // crash or a close mid-transfer, and remove their half-written files.
            let interrupted = db.clear_interrupted_downloads().unwrap_or_default();
            let _ = downloader::sweep_partial_downloads(&dir.join("downloads"));
            // Restore the active site from settings (installs that predate
            // multi-site support have no such key — default to the one site
            // that ever existed before this), then the most recent source
            // row tagged with that site, if that site has ever been scanned.
            let active_site_id = db
                .get_setting("active_site_id")
                .ok()
                .flatten()
                .unwrap_or_else(|| "animeytx".to_string());
            let source_id: Option<i64> = db.get_source_id_for_site(&active_site_id).ok().flatten();
            crate::ad_block::set_engine_enabled(db.get_player_adblock().unwrap_or(true));
            app.manage(AppState::new(db, source_id, active_site_id));
            // On a phone it would only cost battery.
            #[cfg(desktop)]
            commands::heavy_reads::spawn(app.handle().clone(), db_path);
            // Only now may the page exist (see `context` above).
            #[cfg(mobile)]
            tauri::WebviewWindowBuilder::from_config(app.handle(), &app.config().app.windows[0])?.build()?;

            // On Android, retrieve the wrapped data key from Android KeyStore via
            // the WebFetch plugin, install it into secure_store, and upgrade any
            // legacy plaintext secrets in the database.
            #[cfg(target_os = "android")]
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let key = handle
                        .try_state::<tauri_plugin_webfetch::WebFetch<tauri::Wry>>()
                        .ok_or_else(|| "webfetch plugin not registered".to_string())
                        .and_then(|webfetch| webfetch.secrets_key())
                        .and_then(|b64| backup::secure_store::install_data_key(&b64));
                    if let Err(e) = key {
                        backup::secure_store::mark_data_key_unavailable();
                        file_log::info(&format!("[secure_store] no secrets key: {e}"));
                        return;
                    }
                    let Some(state) = handle.try_state::<AppState>() else { return };
                    for key in ["google_client_secret", "gdrive_refresh_token"] {
                        let Some(v) = state.db.lock().ok().and_then(|db| db.get_setting(key).ok().flatten()) else {
                            continue;
                        };
                        if !backup::secure_store::needs_upgrade(&v) {
                            continue;
                        }
                        // Sealed outside the lock; written only if nobody saved a new
                        // value meanwhile, or this would restore the old secret.
                        let sealed = backup::secure_store::protect(&v);
                        if let Ok(db) = state.db.lock() {
                            if db.get_setting(key).ok().flatten().as_deref() == Some(v.as_str()) {
                                if let Err(e) = db.set_setting(key, &sealed) {
                                    file_log::info(&format!("[secure_store] could not upgrade {key}: {e}"));
                                }
                            }
                        }
                    }
                });
            }

            // Adjust initial main-window size and position if it sits behind
            // the Windows taskbar or off-screen on the current display.
            if let Some(main_win) = app.get_webview_window("main") {
                prepare_main_window(&main_win);
            }

            // Start the main-thread liveness watchdog. It posts a tiny
            // closure via run_on_main_thread every 2 s; if the main thread
            // does not acknowledge within 25 s the stall is logged to
            // hang.log (and the process is relaunched if the relaunch guard
            // allows it). Must be started after AppState is managed so the
            // app handle is fully set up. `dir` is still in scope here
            // (only borrowed, not moved) so .clone() is safe.
            #[cfg(desktop)]
            ui_watchdog::start(app.handle().clone(), dir.clone());

            // Opportunistic startup cloud backup: silently does nothing
            // unless Google credentials are configured, Drive is connected,
            // and the throttle (24h + changed signature) says it's due.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let _ = commands::auto_backup_if_due(handle).await;
            });

            // Delayed auto-sync: let startup work (catalog link, library
            // rebuild) finish before the first sync.
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                    commands::auto_sync(handle).await;
                });
            }

            commands::spawn_pairing(app.handle().clone());
            anizip::spawn_sync(app.handle().clone());
            commands::spawn_reading_downloads(app.handle().clone());
            // Asked before the line below drops them from what waits.
            let interrupted = app
                .state::<AppState>()
                .with_db(|db| Ok(commands::still_wanted(db, interrupted)))
                .unwrap_or_default();
            // Seen episodes whose files were still waiting for the Undo to pass.
            commands::delete_marked_downloads(app.handle(), None);
            commands::resume_downloads(app.handle().clone(), interrupted);
            commands::check_downloads_after_starting(app.handle());
            ad_block::init_engine_in_background(app.handle().clone());

            Ok(())
        })
        .invoke_handler(only_app_windows(tauri::generate_handler![
            commands::scan_airing,
            commands::list_airing,
            commands::load_series_episodes,
            commands::find_episode_sources,
            commands::has_source,
            commands::prepare_catalog,
            commands::starter_sagas,
            commands::match_titles,
            commands::fetch_user_list,
            commands::read_mal_export,
            commands::add_titles,
            commands::list_airing_season,
            commands::get_series_banner,
            commands::list_library,
            commands::get_genre_stats,
            commands::get_genre_cards,
            commands::get_tag_cards,
            commands::get_type_stats,
            commands::get_watch_summary,
            commands::get_watch_insights,
            commands::get_dusty_watchlist,
            commands::get_binge_record,
            commands::get_avg_completion_days,
            commands::get_year_recap,
            commands::save_recap_image,
            commands::local_cover,
            commands::get_yearly_activity,
            commands::get_activity_years,
            commands::get_stats_graph,
            commands::get_hourly_distribution,
            commands::get_popularity_bias,
            commands::backfill_genres,
            commands::set_followed,
            commands::set_watch_status,
            commands::get_watch_state,
            commands::refresh,
            commands::list_pending,
            commands::pending_count,
            commands::open_episode,
            commands::watch_positions,
            commands::trailer_page,
            commands::episode_sources,
            commands::list_monitors,
            commands::get_player_settings,
            commands::set_player_settings,
            commands::set_seen_cascade,
            commands::undo_seen,

            commands::list_episodes,
            commands::rescan_airing,
            commands::get_mirrors,
            commands::set_mirrors,
            commands::get_site_priority,
            commands::set_site_priority,
            commands::list_sites,
            commands::get_active_site,
            commands::set_active_site,
            commands::start_watching,
            commands::undo_last_swipe,
            commands::list_backlog,
            commands::list_watched_externally,
            commands::promote_discarded,
            commands::delete_series,
            commands::set_backlog_status,
            commands::reclassify_series,
            commands::get_list_entry_meta,

            commands::get_anime_catalog,
            commands::get_catalog_facets,
            commands::sync_anime_catalog,
            commands::maybe_sync_catalog_incremental,
            commands::backfill_catalog_metadata,
            commands::refresh_catalog_status,
            commands::link_series_to_catalog,
            commands::link_unlinked_via_anilist,
            commands::import_library_to_active_site,
            commands::get_catalog_info_for_series,
            commands::get_catalog_anime,
            commands::get_series_site_info,
            commands::get_anime_extras,
            commands::discover_catalog_card,
            commands::discover_catalog_cards,
            commands::decide_catalog_card,
            commands::link_catalog_series,
            commands::list_swipe_history,
            commands::undo_swipe_entry,
            commands::get_deck_bans,
            commands::set_deck_bans,
            commands::get_discover_niche,
            commands::get_next_air,
            commands::export_catalog_snapshot,
            commands::set_discover_niche,
            commands::backup_status,
            commands::set_google_credentials,
            commands::connect_drive,
            commands::disconnect_drive,
            commands::backup_now,
            commands::restore_latest,
            commands::auto_backup_if_due,
            commands::uninstall_app,
            commands::download_episode,
            commands::play_download,
            commands::open_player,
            commands::player_episode,
            commands::player_times,
            commands::save_player_position,
            commands::get_allow_metered_data,
            commands::set_allow_metered_data,
            commands::download_pending,
            commands::download_all_pending,
            commands::delete_series_downloads,
            commands::cancel_download,
            commands::cancel_all_downloads,
            commands::active_downloads,
            commands::delete_download,
            commands::export_diagnostics,
            commands::export_library,
            commands::import_library,
            commands::reveal_in_folder,
            commands::scan_download_orphans,
            commands::delete_download_orphans,
            commands::get_storage_report,
            commands::get_auto_delete_seen_downloads,
            commands::set_auto_delete_seen_downloads,
            commands::get_download_quality,
            commands::set_download_quality,
            commands::sync_status,
            commands::set_sync_transport,
            commands::sync_now,
            commands::pair_status,
            commands::pair_show_code,
            commands::pair_hide_code,
            commands::pair_join,
            commands::pair_remove,
            commands::manga_detail,
            commands::manga_browse,
            commands::manga_catalog_page,
            commands::manga_genres,
            commands::manga_follow,
            commands::manga_unfollow,
            commands::manga_list_followed,
            commands::manga_pending,
            commands::manga_pending_count,
            commands::manga_set_status,
            commands::manga_library,
            commands::manga_chapters,
            commands::manga_refresh,
            commands::manga_set_read,
            commands::manga_undo_read,
            commands::manga_set_page,
            commands::manga_last_page,
            commands::manga_chapter_page_count,
            commands::manga_chapter_page,
            commands::reading_download,
            commands::reading_downloads,
            commands::reading_download_delete,
            commands::reading_download_stop,
            commands::reading_download_retry,
            commands::manga_sources,
            commands::manga_set_source,
            commands::manga_source_search,
            commands::manga_set_source_match,
            commands::manga_get_languages,
            commands::manga_set_languages,
            commands::manga_stats,
            commands::manga_activity_years,
            commands::manga_yearly_activity,
            commands::fill_manga_facts,
            commands::set_series_score,
            commands::set_series_note,
            commands::get_series_review,
            commands::set_manga_score,
            commands::set_manga_note,
            commands::get_manga_review,
            commands::anime_score_stats,
            commands::manga_score_stats,
            commands::manga_novels,
            commands::manga_novel_progress,
            commands::manga_novel_set_read,
            commands::manga_novel_set_unit,
            commands::novel_sources,
            commands::novel_set_source,
            commands::novel_chapters,
            commands::novel_chapter_text,
            commands::novel_mark_read,
            commands::novel_source_search,
            commands::novel_set_source_match,
        ]))
        .run(context)
        .expect("error while running tauri application");
}

#[cfg(test)]
mod window_tests {
    #[test]
    fn only_the_app_windows_call_commands() {
        assert!(super::may_call("main") && super::may_call("player"));
        for other in ["viewer-1", "scraper-1", "cover-1", "Main", ""] {
            assert!(!super::may_call(other), "{other}");
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod rendering_tests {
    use super::software_rendering;

    #[test]
    fn the_gpu_path_counts_as_off_only_when_a_variable_turns_it_off() {
        let with = |name: &'static str, value: &'static str| {
            software_rendering(move |n| (n == name).then(|| value.to_string()))
        };
        assert!(with("WEBKIT_DISABLE_DMABUF_RENDERER", "1"));
        assert!(with("WEBKIT_DISABLE_COMPOSITING_MODE", "1"));
        assert!(!with("WEBKIT_DISABLE_DMABUF_RENDERER", "0"));
        assert!(!with("WEBKIT_DISABLE_DMABUF_RENDERER", ""));
        assert!(!with("OTHER", "1"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release build has no console: what is not in `aot.log` is lost.
    #[test]
    fn a_failed_legacy_copy_is_written_to_the_log() {
        let root = std::env::temp_dir().join(format!("aot-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // A folder where the old database should be: it exists and cannot be copied.
        std::fs::create_dir_all(root.join(LEGACY_APP_DATA_DIR).join("animeontrack.sqlite")).unwrap();
        std::fs::create_dir_all(root.join("new")).unwrap();
        // The one test that starts the log, which is global: other tests may add lines to it.
        file_log::init(&root);
        migrate_legacy_app_data(&root.join("new"));
        let log = std::fs::read_to_string(root.join("aot.log")).unwrap_or_default();
        assert!(log.contains("WARN [migrate] could not carry over"), "{log}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
