use crate::lock_util::LockRecover;
use crate::adapter::{self, SiteAdapter};
use crate::backup as backup_lib;
use crate::dates::parse_spanish_date;
use crate::db::Db;
use crate::models::{
    AiringItem, BackupStatus, Episode, FinishedCard, GenreAffinity, Series, SeriesDetail,
};
#[cfg(desktop)]
use crate::player::AppWindowPlayer;
use crate::player::EpisodePlayer;
use crate::scraper_engine::{fetch_cover_image, fetch_page, is_safe_external_url, ScrapeResult};
use crate::swipe::{pick_index, shuffle, undecided_cards, weighted_pick_index};
use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

pub mod heavy_reads;
mod backup;
pub use backup::*;

mod stats;
pub use stats::*;

mod library;
pub use library::*;

mod seen;
pub use seen::*;

mod catalog;
pub use catalog::*;

mod discover;
pub use discover::*;

mod follow;
pub use follow::*;

mod mirrors;
pub use mirrors::*;

mod priority;
pub use priority::*;

mod scan;
pub use scan::*;

mod sync;
pub use sync::*;

mod pair;
pub use pair::*;

mod maintenance;
pub use maintenance::*;

mod fallback;
pub use fallback::*;

mod download;
mod download_check;
mod download_run;
pub use download_check::check_downloads_after_starting;
pub use download::*;

mod diagnostics;
pub use diagnostics::*;

mod first_run;
pub use first_run::*;
mod library_export;
pub use library_export::*;
mod storage;
pub use storage::*;

mod web_cache;
mod skip;
mod local_player;
pub use local_player::*;
pub(crate) use local_player::WINDOW as PLAYER_WINDOW;
#[cfg_attr(mobile, allow(unused_imports))]
pub(crate) use skip::skip_segments;
mod manga;
pub use manga::*;

mod manga_novels;
pub use manga_novels::*;
mod manga_stats;
pub use manga_stats::*;
mod scores;
pub use scores::*;
mod manga_catalog;
pub use manga_catalog::*;
mod manga_sources;
pub use manga_sources::*;
mod novel_reading;
pub use novel_reading::*;
mod manga_undo;
pub use manga_undo::*;
mod reading_downloads;
pub use reading_downloads::*;

/// What a refresh is doing. The words are the frontend's (`refreshTitle` in `lib/progress.ts`).
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum RefreshPhase {
    /// Reading the airing list.
    Listing,
    /// The whole airing list has been read.
    Listed,
    /// Reading the page of a show.
    Series,
    /// Downloading the cover of a show.
    Covers,
    Done,
    Failed,
}

#[derive(Serialize, Clone)]
struct RefreshProgress {
    phase: RefreshPhase,
    current: usize,
    total: usize,
    /// The page of the list, from the second on.
    page: Option<u32>,
    done: bool,
    /// The show, in the phases that go show by show; else a text in Spanish, for whoever does not
    /// look at `phase` yet.
    title: String,
    error: bool,
}

impl RefreshProgress {
    fn new(phase: RefreshPhase, current: usize, total: usize, title: String) -> Self {
        let done = matches!(phase, RefreshPhase::Done);
        Self { phase, current, total, page: None, done, title, error: matches!(phase, RefreshPhase::Failed) }
    }

    fn listing(page: u32) -> Self {
        let title = if page > 1 { format!("Escaneando estrenos (página {page})") } else { "Escaneando listado de estrenos".into() };
        Self { page: (page > 1).then_some(page), ..Self::new(RefreshPhase::Listing, 0, 0, title) }
    }

    fn listed() -> Self {
        Self::new(RefreshPhase::Listed, 0, 0, "Listado completo".into())
    }

    fn series(current: usize, total: usize, title: &str) -> Self {
        Self::new(RefreshPhase::Series, current, total, title.into())
    }

    fn covers(current: usize, total: usize, title: &str) -> Self {
        Self::new(RefreshPhase::Covers, current, total, title.into())
    }

    fn done(current: usize, total: usize) -> Self {
        Self::new(RefreshPhase::Done, current, total, "Completado".into())
    }

    fn emit(self, app: &AppHandle) {
        let _ = app.emit("refresh-progress", self);
    }
}

/// Terminal event of a failed run: without it the widget stays "running" until
/// its inactivity watchdog, and a caller other than the topbar shows no error.
fn emit_refresh_failed(app: &AppHandle) {
    RefreshProgress::new(RefreshPhase::Failed, 0, 0, String::new()).emit(app);
}

#[derive(Debug, PartialEq)]
enum ScanEnd {
    Done,
    Failed,
}

/// The terminal event an airing scan owes the progress widget. A chained one owes none.
fn scan_end(ok: bool, chained: bool) -> Option<ScanEnd> {
    (!chained).then_some(if ok { ScanEnd::Done } else { ScanEnd::Failed })
}

/// Whether a `scan_airing` owes no final event: a failed attempt with another site to try. A
/// success always ends the widget, since no further scan follows it.
fn scan_airing_chained(ok: bool, has_fallback: bool) -> bool {
    has_fallback && !ok
}

fn emit_scan_end(app: &AppHandle, ok: bool, chained: bool) {
    match scan_end(ok, chained) {
        Some(ScanEnd::Done) => RefreshProgress::done(0, 0).emit(app),
        Some(ScanEnd::Failed) => emit_refresh_failed(app),
        None => {}
    }
}

pub struct AppState {
    pub db: Mutex<Db>,
    pub source_id: Mutex<Option<i64>>,
    /// Stable slug (`adapter::SiteInfo::id`) of the currently-active site —
    /// the single source of truth `adapter_for`/per-site mirror keys read
    /// from. Decoupled from `source_id` (the DB row, which may still be
    /// `None` the very first time a newly-selected site is scanned).
    /// Restored at startup from the `active_site_id` setting, defaulting to
    /// `"animeytx"` for installs that predate multi-site support.
    pub active_site_id: Mutex<String>,
    /// Short-TTL rendered-HTML cache (optimization C, see `html_cache.rs`)
    /// consulted by `scrape_via_mirrors` — makes re-scraping a page just
    /// fetched by another flow (refresh → discover/link/backfill) free
    /// within the TTL. Never used for refresh()'s own fetches, whose whole
    /// point is checking for *changes*.
    pub html_cache: Mutex<crate::html_cache::HtmlCache>,
    /// Last mirror base URL that actually worked, per site_id — see
    /// `remember_working_mirror`/`prioritize_mirror`. In-memory session state,
    /// never persisted: on restart every site re-probes from the top of its
    /// configured mirror list.
    pub sticky_mirror: Mutex<HashMap<String, String>>,
    /// Cards from a (genre, page) fetch not yet shown this session — lets
    /// discover_swipe_card serve ~10 swipes off one HTTP fetch instead of one
    /// fetch per swipe.
    pub swipe_buffer: Mutex<HashMap<(String, u32), Vec<FinishedCard>>>,
    /// Highest page number seen so far for each genre slug this session.
    pub swipe_last_page: Mutex<HashMap<String, u32>>,
    /// Cards handed out by discover_swipe_card, keyed by url, so decide_swipe
    /// (which only receives a url) can look up the card data to persist.
    pub swipe_served: Mutex<HashMap<String, FinishedCard>>,
    /// series.ids written by `decide_swipe`/`decide_catalog_card`, most
    /// recent at the front, capped at `SWIPE_HISTORY_CAP`. `undo_last_swipe`
    /// (Ctrl+Z) pops the front; `list_swipe_history`/`undo_swipe_entry` let
    /// the UI reach further back than just the most recent. Session-only
    /// "fix my last few misclicks" safety net (see the design spec) — not
    /// persisted across app restarts, not an audit log.
    pub swipe_history: Mutex<VecDeque<i64>>,
    /// Set while a library import (manual or the auto-import fired after an
    /// airing scan) is running, so overlapping scans can't launch a second
    /// concurrent per-series scrape sweep of the same site — that would double
    /// the Cloudflare-facing request rate. A plain flag (not a queue): once one
    /// import is in flight, later triggers no-op, and the next scan after it
    /// finishes picks up whatever is still missing.
    pub library_import_running: std::sync::atomic::AtomicBool,
    /// Asked for while one was running: what was added meanwhile is not in its list, so it goes again.
    pub library_import_again: std::sync::atomic::AtomicBool,
    /// AniList ids the library import has already searched for on every site.
    pub looked_everywhere: std::sync::Mutex<std::collections::HashSet<i64>>,
    /// Same one-at-a-time guard as `library_import_running`, for the
    /// post-scan episode backfill (`spawn_episode_backfill`) — a separate
    /// flag because the two background jobs do unrelated work and either can
    /// legitimately still be running when the other's scan trigger fires.
    pub episode_backfill_running: std::sync::atomic::AtomicBool,
    /// Same one-at-a-time guard, for the fallback resolver.
    pub episode_fallback_running: std::sync::atomic::AtomicBool,
    /// Same one-at-a-time guard, for the AniList catalog sync
    /// (`sync_anime_catalog`/`maybe_sync_catalog_incremental`) — without it,
    /// the manual "Sync" button pressed within the auto-incremental sync's
    /// startup throttle window ran both concurrently: interleaved
    /// read-modify-write updates to `catalog_sync_state` could clobber each
    /// other, and both burned AniList's shared ~30 req/min budget at once.
    pub catalog_sync_running: std::sync::atomic::AtomicBool,
    /// Same one-at-a-time guard, for the automatic cloud backup
    /// (`auto_backup_if_due`, fired both at startup and after every
    /// `refresh()`). Two overlapping runs before the first backup has ever
    /// happened both see no `gdrive_file_id`, both fail to find an existing
    /// file, and both create one — leaving two files in Drive that never
    /// converge again.
    pub backup_running: std::sync::atomic::AtomicBool,
    /// Failure memory + in-flight dedupe for `get_anime_extras`.
    pub extras_guard: crate::extras_guard::ExtrasGuard,
    /// Normalized catalog lookup maps for `list_airing_season`, keyed by
    /// `Db::catalog_meta_version`; rebuilt only when the catalog changed.
    pub airing_meta_cache: Mutex<Option<(i64, std::sync::Arc<crate::db::CatalogAiringMeta>)>>,
    /// Library and stats answers, reused until something is written.
    pub read_memo: crate::read_memo::ReadMemo,
    /// Wakes the thread that keeps `read_memo` up to date.
    pub bell: heavy_reads::Bell,
    /// The catalogue grouped by saga, for "what have you seen?".
    pub starter_cache: crate::db::StarterCache,
}

/// Run `f` under `m`'s lock. A poisoned mutex (a previous holder panicked,
/// possibly mid-write) yields `AppError::Internal` instead of panicking the
/// calling command. We deliberately do NOT recover with `into_inner`: the
/// guarded data may be half-updated, so refusing is safer than continuing.
pub(crate) fn with_lock<D, T>(
    m: &Mutex<D>,
    f: impl FnOnce(&D) -> Result<T, crate::error::AppError>,
) -> Result<T, crate::error::AppError> {
    let guard = m
        .lock()
        .map_err(|_| crate::error::AppError::Internal("database lock poisoned".into()))?;
    f(&guard)
}

impl AppState {
    pub fn new(db: Db, source_id: Option<i64>, active_site_id: String) -> Self {
        AppState {
            db: Mutex::new(db),
            source_id: Mutex::new(source_id),
            active_site_id: Mutex::new(active_site_id),
            swipe_buffer: Mutex::new(HashMap::new()),
            swipe_last_page: Mutex::new(HashMap::new()),
            swipe_served: Mutex::new(HashMap::new()),
            swipe_history: Mutex::new(VecDeque::new()),
            html_cache: Mutex::new(crate::html_cache::HtmlCache::default()),
            sticky_mirror: Mutex::new(HashMap::new()),
            library_import_running: std::sync::atomic::AtomicBool::new(false),
            episode_backfill_running: std::sync::atomic::AtomicBool::new(false),
            episode_fallback_running: std::sync::atomic::AtomicBool::new(false),
            catalog_sync_running: std::sync::atomic::AtomicBool::new(false),
            backup_running: std::sync::atomic::AtomicBool::new(false),
            extras_guard: crate::extras_guard::ExtrasGuard::default(),
            airing_meta_cache: Mutex::new(None),
            read_memo: crate::read_memo::ReadMemo::default(),
            bell: Default::default(),
            starter_cache: crate::db::StarterCache::default(),
            library_import_again: std::sync::atomic::AtomicBool::new(false),
            looked_everywhere: Default::default(),
        }
    }

    /// Run `f` with the DB locked; see [`with_lock`] for poison handling.
    pub fn with_db<T>(
        &self,
        f: impl FnOnce(&Db) -> Result<T, crate::error::AppError>,
    ) -> Result<T, crate::error::AppError> {
        let answer = with_lock(&self.db, f);
        self.bell.ring();
        answer
    }
}

#[tauri::command]
pub async fn get_allow_metered_data(state: State<'_, AppState>) -> Result<bool, String> {
    state
        .with_db(|db| Ok(db.get_allow_metered_data()?))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_allow_metered_data(state: State<'_, AppState>, allowed: bool) -> Result<(), String> {
    state
        .with_db(|db| {
            db.set_allow_metered_data(allowed)?;
            Ok(())
        })
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod with_lock_tests {
    use super::*;
    use crate::error::AppError;
    use std::sync::Arc;

    #[test]
    fn ok_path_runs_closure() {
        let m = Mutex::new(5);
        assert_eq!(with_lock(&m, |v| Ok(*v + 1)).unwrap(), 6);
    }

    #[test]
    fn poisoned_lock_returns_internal_err() {
        let m = Arc::new(Mutex::new(1));
        let m2 = Arc::clone(&m);
        let _ = std::thread::spawn(move || {
            let _g = m2.lock().unwrap();
            panic!("poison it");
        })
        .join();
        let r: Result<i32, AppError> = with_lock(&m, |v| Ok(*v));
        assert!(matches!(r, Err(AppError::Internal(_))));
    }
}

/// How many recent swipe decisions `swipe_history` remembers.
const SWIPE_HISTORY_CAP: usize = 5;

/// Move `sid` to the front of `history` (removing any earlier copy first, so
/// a re-decided id is never held twice — see
/// `push_history_dedups_a_repeated_id_instead_of_holding_it_twice`), evicting
/// the oldest entry past `SWIPE_HISTORY_CAP`. Factored out as a plain
/// function over `VecDeque` (no `State<AppState>`) so it's unit-testable
/// directly.
fn push_history(history: &mut VecDeque<i64>, sid: i64) {
    history.retain(|&id| id != sid);
    history.push_front(sid);
    history.truncate(SWIPE_HISTORY_CAP);
}

/// The active site's adapter, looked up from `state.active_site_id`. `Err`
/// only if `active_site_id` somehow holds a slug `adapter::adapter_for`
/// doesn't recognize (can't happen through normal use — `set_active_site`
/// only ever writes a slug from `all_sites()`).
fn get_active_adapter(state: &State<AppState>) -> Result<&'static dyn SiteAdapter, String> {
    let site_id = state.active_site_id.lock_or_recover().clone();
    adapter::adapter_for(&site_id).ok_or_else(|| format!("sitio desconocido: {site_id}"))
}

/// The adapter and addresses of the site a stored row is on: its page is of no use to the parser
/// of the main site. A row without one goes by the main site.
fn site_of_series(db: &Db, state: &State<AppState>, series_id: i64) -> Result<(&'static dyn SiteAdapter, Vec<String>), String> {
    let site_id = db
        .series_site_id(series_id)
        .map_err(|e| e.to_string())?
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| get_active_site_id(state));
    let a = adapter::adapter_for(&site_id).ok_or_else(|| format!("sitio desconocido: {site_id}"))?;
    let info = adapter::all_sites().iter().find(|s| s.id == site_id);
    let mirrors = fallback::mirrors_or_default(load_mirrors(db, &site_id), info.map_or("", |s| s.default_base_url));
    Ok((a, mirrors))
}

fn get_active_site_id(state: &State<AppState>) -> String {
    state.active_site_id.lock_or_recover().clone()
}

fn get_source_id(state: &State<AppState>) -> Result<i64, String> {
    state
        .source_id
        .lock_or_recover()
        .ok_or_else(|| "no source configured; run scan_airing first".to_string())
}

fn normalize(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

/// Add `url` to the front of `mirrors` if not already present (case-insensitive),
/// otherwise leave the existing order alone.
fn with_mirror(mirrors: Vec<String>, url: &str) -> Vec<String> {
    let url = normalize(url);
    if mirrors.iter().any(|m| m.eq_ignore_ascii_case(&url)) {
        mirrors
    } else {
        let mut out = vec![url];
        out.extend(mirrors);
        out
    }
}

/// Move `sticky` to the front of `mirrors` if it's still one of the
/// configured entries, otherwise leave the order alone (the user may have
/// removed it from Settings since it last worked — never reintroduce a
/// mirror that isn't configured anymore).
fn prioritize_mirror(mirrors: &[String], sticky: &str) -> Vec<String> {
    let Some(matched) = mirrors.iter().find(|m| m.eq_ignore_ascii_case(sticky)) else {
        return mirrors.to_vec();
    };
    let mut out = vec![matched.clone()];
    out.extend(mirrors.iter().filter(|m| !m.eq_ignore_ascii_case(sticky)).cloned());
    out
}

/// Match `mirror` against the configured mirrors of all known sites by host/origin,
/// returning the owning `site_id` if one matches.
pub fn site_for_mirror<S: AsRef<str>>(mirror: &str, site_mirrors: &[(S, Vec<String>)]) -> Option<String> {
    let mirror_host = url::Url::parse(mirror)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_lowercase()));
    let mirror_norm = mirror.trim_end_matches('/');

    for (site_id, mirrors) in site_mirrors {
        for m in mirrors {
            if let Some(ref mh) = mirror_host {
                if let Ok(u) = url::Url::parse(m) {
                    if let Some(uh) = u.host_str() {
                        if uh.eq_ignore_ascii_case(mh) {
                            return Some(site_id.as_ref().to_string());
                        }
                    }
                }
            }
            if m.trim_end_matches('/').eq_ignore_ascii_case(mirror_norm) {
                return Some(site_id.as_ref().to_string());
            }
        }
    }
    None
}

fn site_for_mirror_or_active(state: &AppState, mirror: &str) -> String {
    let active = state.active_site_id.lock_or_recover().clone();
    let all_mirrors: Vec<(&'static str, Vec<String>)> = {
        // Read-only (mirror settings), so a poisoned DB lock is recovered here rather than
        // failing the lookup: the one exception to lock_util's rule for the DB mutex.
        let db = state.db.lock_or_recover();
        crate::adapter::all_sites()
            .iter()
            .map(|s| {
                let mut list = load_mirrors(&db, s.id).unwrap_or_default();
                if list.is_empty() {
                    list.push(s.default_base_url.to_string());
                }
                (s.id, list)
            })
            .collect()
    };
    site_for_mirror(mirror, &all_mirrors).unwrap_or(active)
}

/// Remember `mirror` as the last one that actually worked for its owning site
/// (derived from configured mirrors, falling back to active site), so the next
/// `scrape_via_mirrors` call tries it first instead of restarting from the top
/// of the configured list every time.
fn remember_working_mirror(app: &AppHandle, mirror: &str) {
    let state = app.state::<AppState>();
    let site_id = site_for_mirror_or_active(&state, mirror);
    state.sticky_mirror.lock_or_recover().insert(site_id, mirror.to_string());
}

/// Try `path` (e.g. "/anime-en-emision/" or "/tv/some-series/") against each
/// mirror in order, returning the first scrape that ALSO parses to something
/// non-empty via `parse`, along with the mirror that worked.
///
/// A mirror can fail two different ways: the page doesn't load at all (network
/// error, Cloudflare doesn't clear), or the page loads fine but isn't actually
/// this site (e.g. a URL that turns out to be a different, incompatible anime
/// site rather than a same-layout clone) — our selectors then find nothing.
/// Both must fall through to the next mirror, or one bad entry anywhere in the
/// list can break every scan, even when a perfectly good mirror is right below
/// it.
///
/// Thin wrapper over `scrape_via_mirrors_with_script` for the common case
/// (no adapter episode script needed) — see that function for the full doc.
async fn scrape_via_mirrors<T>(
    app: &AppHandle,
    mirrors: &[String],
    path: &str,
    use_cache: bool,
    parse: impl Fn(&ScrapeResult) -> Result<Vec<T>, anyhow::Error>,
) -> Result<(ScrapeResult, Vec<T>, String), String> {
    scrape_via_mirrors_with_script(app, mirrors, path, use_cache, None, parse).await
}

/// Whether a fetched series page gave its episodes.
pub(crate) fn has_episodes(a: &dyn SiteAdapter, page: &ScrapeResult) -> bool {
    a.parse_series(page.extra.as_deref().unwrap_or(&page.html)).is_ok_and(|eps| !eps.is_empty())
}

/// Same as `scrape_via_mirrors`, plus an adapter's optional
/// `episode_fetch_script` (see `SiteAdapter`) threaded through to
/// `fetch_page` — the only two call sites that need episode
/// data (`fetch_episode_list_for`, `fetch_series_episodes`) pass one; every
/// other call site passes `None`, which is byte-identical to the pre-jkanime
/// fetch path.
///
/// `use_cache: true` consults the app-wide short-TTL HTML cache before
/// opening a scraper window (and every successful fetch populates it either
/// way). Callers whose purpose is *detecting change* — refresh()'s listing
/// scan and per-series fetches, the user-triggered airing rescan — must pass
/// `false`: serving them minutes-old HTML would silently defeat the check
/// they exist to perform. A cached page that no longer parses non-empty
/// falls through to a real fetch rather than failing the mirror. A cache hit
/// never carries `extra` (it was never re-run through the page) — for a site
/// with an episode script, that means `parse` sees `extra: None` and falls
/// back to parsing plain `html`, which never has the episode data, so the
/// parse comes back empty and this naturally falls through to a real fetch.
async fn scrape_via_mirrors_with_script<T>(
    app: &AppHandle,
    mirrors: &[String],
    path: &str,
    use_cache: bool,
    extra_script: Option<&str>,
    parse: impl Fn(&ScrapeResult) -> Result<Vec<T>, anyhow::Error>,
) -> Result<(ScrapeResult, Vec<T>, String), String> {
    if mirrors.is_empty() {
        return Err("no hay ninguna web configurada".into());
    }
    let sticky = {
        let state = app.state::<AppState>();
        let site_id = mirrors
            .first()
            .map(|m| site_for_mirror_or_active(&state, m))
            .unwrap_or_else(|| get_active_site_id(&state));
        let remembered = state.sticky_mirror.lock_or_recover().get(&site_id).cloned();
        remembered
    };
    let ordered = match &sticky {
        Some(m) => prioritize_mirror(mirrors, m),
        None => mirrors.to_vec(),
    };
    let ordered = crate::domain_breaker::order_for_attempt(&ordered);
    let mut last_err = String::new();
    for mirror in &ordered {
        let url = format!("{mirror}{path}");
        if use_cache {
            let cached = {
                let state = app.state::<AppState>();
                let mut cache = state.html_cache.lock_or_recover();
                cache.get(&url, std::time::Instant::now())
            };
            if let Some(html) = cached {
                let scraped = ScrapeResult { html, extra: None };
                if let Ok(items) = parse(&scraped) {
                    if !items.is_empty() {
                        remember_working_mirror(app, mirror);
                        return Ok((scraped, items, mirror.clone()));
                    }
                }
                // Cached HTML didn't satisfy this parse — fall through to a
                // real fetch below instead of treating the mirror as broken.
            }
        }
        match fetch_page(app, &url, extra_script, |page| parse(page).is_ok_and(|items| !items.is_empty())).await {
            Ok(scraped) => {
                crate::domain_breaker::record_success(&url);
                match parse(&scraped) {
                    Ok(items) if !items.is_empty() => {
                        let state = app.state::<AppState>();
                        let mut cache = state.html_cache.lock_or_recover();
                        cache.put(&url, scraped.html.clone(), std::time::Instant::now());
                        remember_working_mirror(app, mirror);
                        return Ok((scraped, items, mirror.clone()));
                    }
                    Ok(_) => {
                        last_err = format!(
                            "{mirror}: la página cargó pero no encajaba con este sitio (¿no es un mirror real?)"
                        )
                    }
                    Err(e) => last_err = format!("{mirror}: {e}"),
                }
            }
            Err(e) => {
                crate::domain_breaker::record_failure(&url);
                last_err = format!("{mirror}: {e}");
            }
        }
    }
    Err(format!("ninguna web funcionó; último error: {last_err}"))
}


/// The currently-active site (`state.active_site_id`), for the Settings
/// selector's initial value.
#[tauri::command]
pub async fn get_active_site(state: State<'_, AppState>) -> Result<SiteSummary, String> {
    let site_id = get_active_site_id(&state);
    adapter::all_sites()
        .iter()
        .find(|s| s.id == site_id)
        .map(SiteSummary::from)
        .ok_or_else(|| format!("sitio activo desconocido: {site_id}"))
}






// ---------------------------------------------------------------------------
// Cloud backup (Google Drive appDataFolder) — see src/backup/. reqwest here
// only ever talks to accounts.google.com/oauth2.googleapis.com/googleapis.com
// (a normal API), never the scraped site; backup/ never imports
// scraper_engine.
// ---------------------------------------------------------------------------

pub(crate) fn backup_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path().app_data_dir().map_err(|e| format!("app_data_dir: {e}"))
}

#[tauri::command]
pub async fn restore_latest(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let dir = backup_dir(&app)?;
    let (client, refresh, file_id) = {
        let db = crate::lock_util::lock_or_err(&state.db)?;
        let client = backup_lib::configured_client(&db)
            .ok_or("Google credentials not configured")?;
        let refresh =
            crate::commands::backup::connected_token(&db).ok_or("Not connected to Google Drive")?;
        let file_id = db.get_setting("gdrive_file_id").ok().flatten();
        (client, refresh, file_id)
    };
    let token =
        crate::commands::backup::access_token_or_disconnect(&state, &client, &refresh).await?;
    // Falling back to a lookup by name is what makes "restore onto a new
    // machine" — the whole point of the feature — actually work: a fresh
    // install has an empty settings table, so `gdrive_file_id` is only ever
    // present on the machine that uploaded the backup in the first place.
    let file_id = match file_id {
        Some(id) => id,
        None => backup_lib::drive::find_backup_file(&token)
            .await?
            .ok_or("No backup found in Drive yet")?,
    };
    let bytes = backup_lib::drive::download_backup(&token, &file_id).await?;
    backup_lib::stage_restore(&bytes, &dir)?; // validates before staging
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_scan_ends_the_progress_widget_unless_a_refresh_follows() {
        assert_eq!(scan_end(true, false), Some(ScanEnd::Done));
        assert_eq!(scan_end(false, false), Some(ScanEnd::Failed));
        assert_eq!(scan_end(true, true), None);
        assert_eq!(scan_end(false, true), None);
    }

    #[test]
    fn a_first_run_attempt_with_a_fallback_stays_quiet_only_when_it_fails() {
        assert_eq!(scan_end(false, scan_airing_chained(false, true)), None);
        assert_eq!(scan_end(false, scan_airing_chained(false, false)), Some(ScanEnd::Failed));
        assert_eq!(scan_end(true, scan_airing_chained(true, true)), Some(ScanEnd::Done));
    }

    #[test]
    fn push_history_keeps_most_recent_at_front_and_caps_at_five() {
        let mut h = VecDeque::new();
        for sid in 1..=7 {
            push_history(&mut h, sid);
        }
        // Newest first, oldest two (1 and 2) evicted past the cap of 5.
        let got: Vec<i64> = h.iter().copied().collect();
        assert_eq!(got, vec![7, 6, 5, 4, 3]);
        assert_eq!(h.len(), SWIPE_HISTORY_CAP);
    }

    #[test]
    fn push_history_dedups_a_repeated_id_instead_of_holding_it_twice() {
        // Re-deciding the same series id (a card the reappearance race let a
        // concurrent picker re-serve, then the user swiped again) must move
        // it to the front WITHOUT leaving a second copy behind — a duplicate
        // sid is what made the "Últimas clasificadas" strip render the same
        // title twice (list_swipe_history has no dedup of its own).
        let mut h = VecDeque::new();
        push_history(&mut h, 10);
        push_history(&mut h, 20);
        push_history(&mut h, 10);
        assert_eq!(h.iter().copied().collect::<Vec<i64>>(), vec![10, 20]);
        assert_eq!(h.len(), 2, "10 must appear exactly once, not twice");
    }

    #[test]
    fn prioritize_mirror_moves_the_known_working_one_to_the_front() {
        let mirrors = vec!["https://a.example".to_string(), "https://b.example".to_string(), "https://c.example".to_string()];
        let got = prioritize_mirror(&mirrors, "https://c.example");
        assert_eq!(got, vec!["https://c.example", "https://a.example", "https://b.example"]);
    }

    #[test]
    fn prioritize_mirror_is_case_insensitive_and_does_not_duplicate() {
        let mirrors = vec!["https://a.example".to_string(), "https://B.example".to_string()];
        let got = prioritize_mirror(&mirrors, "https://b.example");
        assert_eq!(got, vec!["https://B.example", "https://a.example"]);
    }

    #[test]
    fn prioritize_mirror_leaves_order_alone_when_the_sticky_one_is_gone() {
        // The user may have removed a previously-working mirror from Settings
        // since it was remembered — must not reintroduce it.
        let mirrors = vec!["https://a.example".to_string(), "https://b.example".to_string()];
        let got = prioritize_mirror(&mirrors, "https://removed.example");
        assert_eq!(got, mirrors);
    }


    #[test]
    fn site_for_mirror_matches_configured_mirror_by_host_or_url() {
        let sites = vec![
            ("animeytx", vec!["https://animeyt.cc".to_string(), "https://mirror1.animeyt.cc".to_string()]),
            ("tioanime", vec!["https://tioanime.com".to_string(), "https://tioanime.net/".to_string()]),
        ];

        // Exact match
        assert_eq!(site_for_mirror("https://animeyt.cc", &sites), Some("animeytx".to_string()));
        // With trailing slash vs without
        assert_eq!(site_for_mirror("https://tioanime.com/", &sites), Some("tioanime".to_string()));
        assert_eq!(site_for_mirror("https://tioanime.net", &sites), Some("tioanime".to_string()));
        // Case insensitive host
        assert_eq!(site_for_mirror("https://TIOANIME.COM", &sites), Some("tioanime".to_string()));
        // Match with path
        assert_eq!(site_for_mirror("https://mirror1.animeyt.cc/horario", &sites), Some("animeytx".to_string()));
        // Unmatched mirror
        assert_eq!(site_for_mirror("https://unknown-mirror.example", &sites), None);
    }
}

#[cfg(test)]
mod perf_bench;
