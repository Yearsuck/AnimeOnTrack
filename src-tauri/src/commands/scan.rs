use crate::lock_util::LockRecover;
use super::*;
use crate::error::AppError;

/// Prefix for the per-site cached genre-archive list
/// (`genre_list:{site_id}`) — see `ensure_genre_list`.
const GENRE_LIST_KEY_PREFIX: &str = "genre_list";

pub fn load_genre_list(db: &Db, site_id: &str) -> Result<Vec<(String, String)>, String> {
    let key = format!("{GENRE_LIST_KEY_PREFIX}:{site_id}");
    let raw = db.get_setting(&key).map_err(|e| e.to_string())?;
    match raw {
        Some(s) => serde_json::from_str(&s).map_err(|e| e.to_string()),
        None => Ok(Vec::new()),
    }
}

pub fn save_genre_list(db: &Db, site_id: &str, list: &[(String, String)]) -> Result<(), String> {
    let key = format!("{GENRE_LIST_KEY_PREFIX}:{site_id}");
    let raw = serde_json::to_string(list).map_err(|e| e.to_string())?;
    db.set_setting(&key, &raw).map_err(|e| e.to_string())
}

/// Cached genre (slug, name) list, scraped once per install (per site) and
/// reused after (mirrors the `mirror_urls` settings-cache pattern already
/// used elsewhere). A site with no genre archive (`genre_list_url` returning
/// `""`, the trait default) always scrapes an empty list, caches it, and
/// `discover_swipe_card`'s caller sees `Ok(vec![])` — same "no genres" error
/// path as an actual scrape failure would hit.
pub async fn ensure_genre_list(
    app: &AppHandle,
    db_mirrors: &[String],
    state: &State<'_, AppState>,
    a: &dyn SiteAdapter,
    site_id: &str,
) -> Result<Vec<(String, String)>, String> {
    let cached = state.with_db(|db| load_genre_list(db, site_id).map_err(AppError::Other))?;
    if !cached.is_empty() {
        return Ok(cached);
    }
    let (_scraped, pairs, _mirror) = scrape_via_mirrors(app, db_mirrors, &a.genre_list_url(""), true, |scraped| {
        a.parse_genre_list(&scraped.html)
    })
    .await?;
    state.with_db(|db| save_genre_list(db, site_id, &pairs).map_err(AppError::Other))?;
    Ok(pairs)
}

pub fn path_of(url: &str) -> Result<String, String> {
    let u = url::Url::parse(url).map_err(|_| format!("url inválida: {url}"))?;
    Ok(format!("{}{}", u.path(), u.query().map(|q| format!("?{q}")).unwrap_or_default()))
}

/// Rewrite `url`'s scheme+host to `mirror`'s, keeping its path and query.
///
/// Three adapters (tioanime, animeflv, animeland) resolve relative `href`s
/// against a hardcoded default-domain constant instead of the mirror that
/// actually served the page they're parsing — `scrape_via_mirrors` can fall
/// through to a configured fallback mirror while those adapters keep baking
/// in their own default domain regardless. Applied uniformly right after a
/// scrape succeeds (not inside the adapters), so every site's page/episode
/// URLs always match the mirror that actually served them, whether or not
/// that particular adapter has the bug. Left unchanged (falls back to the
/// original `url`) when `url` doesn't parse — never worse than before.
pub fn rebase_to_mirror(url: &str, mirror: &str) -> String {
    match path_of(url) {
        Ok(path) => format!("{}{}", mirror.trim_end_matches('/'), path),
        Err(_) => url.to_string(),
    }
}

/// `url`'s host (plus port, when it carries one), or `None` when it isn't an
/// absolute URL with a host — which covers both a malformed value and a
/// `data:` URI. Used to decide whether a scraped `cover_url` was resolved
/// against the same domain as the page it came from.
fn host_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?.to_string();
    Some(match u.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

/// Rebase one scanned series onto the mirror that actually served the listing:
/// its page URL **and** its `cover_url`.
///
/// The cover matters just as much as the page URL and was previously left
/// behind: `tioanime`/`animeflv`/`animeland` build `cover_url` through the very
/// same `abs()` helper (and therefore the same hardcoded default-domain
/// constant) that produces the relative-href page URLs `rebase_to_mirror`
/// exists to correct. After a mirror fallback every page/episode URL pointed at
/// the working mirror while every cover still pointed at the dead default
/// domain, so `fetch_cover_image` burned its full timeout per followed series,
/// every refresh, against a host that cannot answer.
///
/// The cover is only rewritten when it is served from the **same host as the
/// series page itself** — that is exactly the "resolved against the adapter's
/// BASE constant" case. A cover on a separate image CDN (a different host from
/// the page) is genuinely hosted elsewhere and must be left alone; blindly
/// pointing it at the mirror would break a cover that works today. `data:`
/// URIs (an already-fetched image) have no host and are never touched.
///
/// Order matters: the cover decision is made against `s.url` as the adapter
/// emitted it, *before* that URL is itself rewritten.
pub fn rebase_series_to_mirror(s: &mut Series, mirror: &str) {
    if let Some(cover) = s.cover_url.as_deref() {
        let page_host = host_of(&s.url);
        if page_host.is_some() && host_of(cover) == page_host {
            s.cover_url = Some(rebase_to_mirror(cover, mirror));
        }
    }
    s.url = rebase_to_mirror(&s.url, mirror);
}

/// Fetch and parse a series detail page, falling through mirrors the same
/// way every other scrape does. An empty genre list is treated the same as
/// "page loaded but didn't parse" (see `scrape_via_mirrors`'s doc comment) —
/// it means this mirror's detail-page markup didn't match, not that the
/// series genuinely has zero genres.
pub async fn fetch_series_detail(
    app: &AppHandle,
    mirrors: &[String],
    series_url: &str,
    a: &dyn SiteAdapter,
) -> Result<SeriesDetail, String> {
    let path = path_of(series_url)?;
    let (_scraped, details, _mirror) = scrape_via_mirrors(app, mirrors, &path, true, |scraped| {
        let d = a.parse_series_detail(&scraped.html)?;
        if d.genres.is_empty() {
            Err(anyhow::anyhow!("no genres parsed (likely wrong/incompatible mirror)"))
        } else {
            Ok(vec![d])
        }
    })
    .await?;
    details.into_iter().next().ok_or_else(|| "empty series detail page".to_string())
}

/// Backfill one series' genres/kind if it has no `series_genres` rows yet
/// and is not linked to AniList.
/// Returns true if a fetch was attempted (regardless of success) — used by
/// the caller to decide whether to apply the polite inter-series delay.
/// Locks `db` only for the short sync checks/writes, never across the
/// network `.await`, same discipline `refresh()`'s loop already follows.
pub async fn backfill_series_genre_if_missing(
    app: &AppHandle,
    db: &Mutex<Db>,
    mirrors: &[String],
    series: &Series,
    a: &dyn SiteAdapter,
) -> bool {
    // Poisoned lock: same fallback as a DB error here (`false`), which skips the backfill.
    let needs = crate::commands::with_lock(db, |db| Ok(db.series_needs_genre_backfill(series.id).unwrap_or(false)))
        .unwrap_or_else(|e| {
            eprintln!("[scan] backfill genre check for series {}: {e}", series.id);
            false
        });
    if !needs {
        return false;
    }
    if let Ok(detail) = fetch_series_detail(app, mirrors, &series.url, a).await {
        if let Err(e) = crate::commands::with_lock(db, |db| {
            let _ = db.insert_series_genres(series.id, &detail.genres);
            if let Some(kind) = &detail.kind {
                let _ = db.set_kind(series.id, kind);
            }
            if let Some(text) = &detail.synopsis {
                let _ = db.set_series_synopsis(series.id, text);
            }
            Ok(())
        }) {
            eprintln!("[scan] backfill genre write for series {} skipped: {e}", series.id);
        }
    }
    true
}

pub async fn fetch_episode_list_for(
    app: &AppHandle,
    mirrors: &[String],
    series_url: &str,
    a: &dyn SiteAdapter,
) -> Result<Vec<Episode>, String> {
    let path = path_of(series_url)?;
    let (_scraped, mut eps, working_mirror) = scrape_via_mirrors_with_script(
        app,
        mirrors,
        &path,
        true,
        a.episode_fetch_script(),
        |scraped| a.parse_series(scraped.extra.as_deref().unwrap_or(&scraped.html)),
    )
    .await?;
    for e in &mut eps {
        e.url = rebase_to_mirror(&e.url, &working_mirror);
    }
    Ok(eps)
}

pub fn slug_from_url(url: &str) -> String {
    url.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string()
}

/// One complete scan of the site's "en emisión" listing across **every** page,
/// with each card's page URL and cover rebased onto the mirror that actually
/// served it. Returns the deduped series plus that working mirror.
///
/// Shared by `scan_airing`/`rescan_airing` (via `scan_airing_via_mirrors`) and
/// by `refresh()`. `refresh()` used to run its own single-page
/// `a.airing_url("")` fetch instead, which made the two paths disagree about
/// what "on the current listing" means: on a paginating site (TioAnime's
/// directory is ~5 pages of 20) every followed series from page 2 onwards
/// looked absent from the listing to `crate::refresh_plan::should_fetch_series`, so it fell into the
/// slow off-listing bucket (`OFF_LISTING_RECHECK_SECS`, one recheck a day)
/// rather than the on-listing badge/countdown fast path — delaying real new
/// episodes by up to a day for most of the library. One implementation, one
/// definition of "on the listing".
async fn scrape_airing_listing(
    app: &AppHandle,
    mirrors: &[String],
    a: &dyn SiteAdapter,
) -> Result<(Vec<Series>, String, bool), String> {
    emit_refresh_progress(app, 0, 0, "Escaneando listado de estrenos", false);
    // Walk every page of the airing listing, not just the first. Some sites
    // paginate their "en emisión" directory (TioAnime: ~5 pages of 20), so a
    // single-page scan silently dropped every followed show past page 1 from
    // the airing grid. Page 1 must succeed (real content) and picks the working
    // mirror; later pages are fetched from that mirror and an empty/failed page
    // is the natural end of pagination, not a scan failure. `airing_page_url`'s
    // default is a single page, so non-paginating sites behave exactly as before.
    const MAX_AIRING_PAGES: u32 = 25;
    let page1_path = a.airing_page_url("", 1).unwrap_or_else(|| a.airing_url(""));
    let (_scraped, mut series, working_mirror) =
        scrape_via_mirrors(app, mirrors, &page1_path, false, |scraped| a.parse_airing(&scraped.html)).await?;
    for s in &mut series {
        rebase_series_to_mirror(s, &working_mirror);
    }
    let mut seen_slugs: std::collections::HashSet<String> =
        series.iter().map(|s| s.slug.clone()).collect();
    let page_mirrors = vec![working_mirror.clone()];
    // `complete`: the walk ended on its own terms (no next page / an empty page /
    // a page with nothing new), not on a failed page or the page cap. Only a
    // complete listing may be used to conclude that a show is NOT listed.
    let mut complete = false;
    for page in 2..=MAX_AIRING_PAGES {
        let Some(path) = a.airing_page_url("", page) else {
            complete = true;
            break;
        };
        emit_refresh_progress(app, 0, 0, &format!("Escaneando estrenos (página {page})"), false);
        // Wrap the parse in a one-element Vec so scrape_via_mirrors doesn't read
        // an empty page as a mirror failure (same trick as search_site): an
        // empty page is the end of pagination, handled right below.
        let fetched = scrape_via_mirrors(app, &page_mirrors, &path, false, |scraped| {
            a.parse_airing(&scraped.html).map(|v| vec![v])
        })
        .await;
        let Ok((_s, mut pages, page_mirror)) = fetched else { break };
        let Some(page_series) = pages.pop() else { break };
        if page_series.is_empty() {
            complete = true;
            break;
        }
        let mut added = 0;
        for mut s in page_series {
            rebase_series_to_mirror(&mut s, &page_mirror);
            if seen_slugs.insert(s.slug.clone()) {
                series.push(s);
                added += 1;
            }
        }
        // A page with no *new* series (a site that clamps `p` to the last page
        // and re-serves it) also ends the walk — avoids looping to the cap.
        if added == 0 {
            complete = true;
            break;
        }
    }
    emit_refresh_progress(app, 0, 0, "Listado completo", false);
    Ok((series, working_mirror, complete))
}

/// The index over the titles of the local catalogue, built without holding the database.
pub(super) async fn catalog_index(
    state: &State<'_, AppState>,
) -> Result<(crate::matching::CatalogIndex, Vec<crate::matching::CatalogTitleRow>), String> {
    let rows = state.with_db(|db| Ok(db.catalog_titles_for_index()?))?;
    tauri::async_runtime::spawn_blocking(move || (crate::matching::CatalogIndex::build(&rows), rows))
        .await
        .map_err(|e| e.to_string())
}

async fn scan_airing_via_mirrors(
    app: &AppHandle,
    state: &State<'_, AppState>,
    mirrors: Vec<String>,
    a: &dyn SiteAdapter,
    site_id: &str,
) -> Result<Vec<Series>, String> {
    let (series, working_mirror, listing_complete) = scrape_airing_listing(app, &mirrors, a).await?;
    // Cover images are intentionally NOT fetched here: doing it for every
    // series on the airing list (~150 at once) reads as scraping abuse to
    // Cloudflare and gets rate-limited regardless of session validity. Covers
    // are fetched one at a time in `refresh`, only for followed series.

    let site_name = adapter::all_sites()
        .iter()
        .find(|s| s.id == site_id)
        .map(|s| s.name)
        .unwrap_or(site_id);

    let (index, catalog) = catalog_index(state).await?;
    let airing = state.with_db(|db| {
        save_mirrors(db, site_id, &mirrors).map_err(AppError::Other)?;
        let src = db
            .upsert_source(site_name, &working_mirror, site_id)?;
        let mut upserted_ids: Vec<i64> = Vec::with_capacity(series.len());
        for s in &series {
            upserted_ids.push(db.upsert_series(src, s)?);
        }
        // Before anything is compared with the other sites: by title alone season 1 took the follow
        // of a season 3 called the same, and every show was there twice until the next pass.
        db.link_scanned_rows(&upserted_ids, &index, catalog)?;
        if listing_complete {
            let listed: std::collections::HashSet<&str> = series.iter().map(|s| s.slug.as_str()).collect();
            if let Err(e) = db.mark_unlisted_not_airing(src, &listed) {
                eprintln!("[scan] mark_unlisted_not_airing failed: {e}");
            }
        }
        // Cross-site follow carry-over: a series followed on ANOTHER site that
        // matches (by title) one just scanned here inherits the follow + a
        // progress watermark, so switching sites doesn't strand your library. The
        // watermark is applied later, once refresh() fetches this site's episode
        // list (see refresh + db::carry_follow). Matching is title-based and
        // conservative (matching::MATCH_THRESHOLD) — a wrong carry would falsely
        // follow + mark-seen the wrong show.
        let followed_elsewhere = db
            .followed_titles_with_watermark(src)?;
        if !followed_elsewhere.is_empty() {
            let new_site_anilist = db
                .anilist_ids_for_series(&upserted_ids)?;
            for (idx, watermark) in plan_carryover(&series, &new_site_anilist, &followed_elsewhere) {
                db.carry_follow(upserted_ids[idx], watermark)?;
            }
        }
        // Keep completion consistent across sites right after a switch/scan: a
        // show completed elsewhere shouldn't resurface as unwatched-pending here.
        db.reconcile_completion_across_sites()?;
        // And ordinary per-episode progress too — carry_follow above only ever
        // fires once (the first time a site gains the follow); a show followed
        // on two sites for a while needs its watermark re-checked on every
        // switch/scan, not just at first-follow, or episodes watched on the
        // other site keep reappearing as pending here.
        db.sync_seen_progress_across_sites()?;
        // A site's own scrape never un-airs a show once scraped as airing (see
        // sync_status_from_catalog's doc comment) — AniList's synced
        // status is the only signal that actually catches a real finish.
        db.sync_status_from_catalog()?;

        *state.source_id.lock_or_recover() = Some(src);
        Ok(db.list_airing()?)
    })?;

    // Auto-import the whole library onto this site on every airing (re)scan —
    // the airing-page carry-over above only reaches the ~airing overlap, so
    // finished follows from other sites still need the paced per-series search
    // that `spawn_library_import` runs in the background. Fire-and-forget: the
    // airing list returns now; the import (a no-op once the library is fully
    // resolved) runs behind it, guarded against overlapping scans.
    spawn_library_import(app.clone());
    // Same reasoning, for episodes: a show carried over (or already followed)
    // on this site may never have had its episode list actually fetched if
    // this site only just became active — refresh() is the only place that
    // normally happens, and it only runs at app startup or on a manual
    // "Actualizar" against whichever site is active then. Fire-and-forget,
    // paced, guarded against overlap — see `spawn_episode_backfill`.
    spawn_episode_backfill(app.clone());
    Ok(airing)
}

/// First-run scan: seed the mirror list with `base_url` (kept first if new),
/// then scan the airing list trying every configured mirror in order. Always
/// scans the currently-active site (`state.active_site_id`) — after a
/// Settings site switch, that's already been updated before this is called.
/// `chained` is set when the caller tries another site if this one fails.
#[tauri::command]
pub async fn scan_airing(
    app: AppHandle,
    state: State<'_, AppState>,
    base_url: String,
    chained: Option<bool>,
) -> Result<Vec<Series>, String> {
    let _keep_alive = crate::scraper_engine::keep_alive::scan_keep_alive(&app);
    let site_id = get_active_site_id(&state);
    let a = get_active_adapter(&state)?;
    let existing = state.with_db(|db| load_mirrors(db, &site_id).map_err(AppError::Other))?;
    let mirrors = with_mirror(existing, &base_url);
    let result = scan_airing_via_mirrors(&app, &state, mirrors, a.as_ref(), &site_id).await;
    // A failed scan (offline, site down) must end the widget now, not leave it at 0 % until its
    // inactivity watchdog.
    emit_scan_end(&app, result.is_ok(), scan_airing_chained(result.is_ok(), chained.unwrap_or(false)));
    result
}

/// Re-scan the airing list using only the mirrors already configured in
/// Settings for the active site (no new URL supplied). `chained` is set by the
/// refresh button, which runs `refresh` right after: only the last of the two
/// may send the final `done` event, or the progress indicator would finish and
/// restart.
#[tauri::command]
pub async fn rescan_airing(
    app: AppHandle,
    state: State<'_, AppState>,
    chained: Option<bool>,
) -> Result<Vec<Series>, String> {
    let site_id = get_active_site_id(&state);
    let a = get_active_adapter(&state)?;
    let mirrors = state.with_db(|db| load_mirrors(db, &site_id).map_err(AppError::Other))?;
    let result = scan_airing_via_mirrors(&app, &state, mirrors, a.as_ref(), &site_id).await;
    emit_scan_end(&app, result.is_ok(), chained.unwrap_or(false));
    result
}

/// Whether a source is configured: one mutex read, so startup can pick
/// onboarding vs Pendientes without running the whole airing query.
fn source_configured(source_id: &std::sync::Mutex<Option<i64>>) -> Result<bool, crate::error::AppError> {
    crate::commands::with_lock(source_id, |s| Ok(s.is_some()))
}

#[tauri::command]
pub async fn has_source(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(source_configured(&state.source_id)?)
}

#[cfg(test)]
mod has_source_tests {
    use super::source_configured;
    use std::sync::Mutex;

    #[test]
    fn reports_whether_a_source_is_set() {
        assert!(!source_configured(&Mutex::new(None)).unwrap());
        assert!(source_configured(&Mutex::new(Some(3))).unwrap());
    }

    #[test]
    fn poisoned_lock_is_an_error_not_a_panic() {
        let m = std::sync::Arc::new(Mutex::new(Some(1)));
        let m2 = m.clone();
        let _ = std::thread::spawn(move || {
            let _g = m2.lock().unwrap();
            panic!("poison");
        })
        .join();
        assert!(source_configured(&m).is_err());
    }
}

#[tauri::command]
pub async fn list_airing(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    super::heavy_reads::answer(&state, &super::heavy_reads::AIRING, 0)
}

/// Cached value when `version` matches the stored key.
fn meta_cache_get<M>(
    cache: &std::sync::Mutex<Option<(i64, std::sync::Arc<M>)>>,
    version: i64,
) -> Result<Option<std::sync::Arc<M>>, AppError> {
    with_lock(cache, |c| {
        Ok(match c {
            Some((v, m)) if *v == version => Some(m.clone()),
            _ => None,
        })
    })
}

fn meta_cache_put<M>(
    cache: &std::sync::Mutex<Option<(i64, std::sync::Arc<M>)>>,
    version: i64,
    meta: std::sync::Arc<M>,
) -> Result<(), AppError> {
    let mut g = cache
        .lock()
        .map_err(|_| AppError::Internal("airing meta cache lock poisoned".into()))?;
    *g = Some((version, meta));
    Ok(())
}

/// Same series/order as `list_airing`, each paired with a real premiere date
/// (when known) for the frontend's "Esta temporada" filter. See
/// docs/superpowers/specs/2026-07-13-airing-this-season-design.md and its
/// 2026-07 addendum: a scraped first episode (`db::first_episode_dates`) is
/// preferred when present — day-accurate, from the actual episode — with a
/// fallback to the locally-synced AniList catalog's `start_date`
/// (`db::catalog::build_catalog_airing_meta`) so unfollowed/unopened
/// airing series (which have no scraped episode data at all) still resolve a
/// verdict instead of being silently excluded. The catalog fallback requires
/// a Catálogo sync to have populated `start_date`; still `None` when neither
/// source has a date (title not found in the synced catalog, or synced
/// before this field existed).
///
/// The lock covers only the reads: normalising ~22k catalog titles into the
/// lookup maps runs after it is released, off the async runtime.
#[tauri::command]
pub async fn list_airing_season(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    let now = chrono::Utc::now().timestamp();
    state.read_memo.ask("airing_season", 0);
    let ticket = match state.with_db(|db| state.read_memo.find("airing_season", db, 0, now))? {
        Ok(json) => return Ok(tauri::ipc::Response::new(json)),
        Err(ticket) => ticket,
    };
    let (series, rolled, first_dates, version, cached, banners_and_scores) = {
        state.with_db(|db| {
            let (series, rolled) = db.list_airing_with_rolled()?;
            let first_dates = db.first_episode_dates()?;
            let version = db.catalog_meta_version()?;
            // Hit: the cached maps. Miss: the raw rows to build them from.
            let cached = match meta_cache_get(&state.airing_meta_cache, version)? {
                Some(meta) => Ok(meta),
                None => Err(db.catalog_airing_meta_rows()?),
            };
            let airing_ids: Vec<i64> = series.iter().map(|s| s.id).collect();
            let banners_and_scores = db.series_banners_and_scores(&airing_ids)?;
            Ok((series, rolled, first_dates, version, cached, banners_and_scores))
        })?
    };
    let meta = match cached {
        Ok(meta) => meta,
        Err(rows) => {
            let built = std::sync::Arc::new(
                tauri::async_runtime::spawn_blocking(move || {
                    Db::build_catalog_airing_meta(rows)
                })
                .await
                .map_err(|e| e.to_string())?,
            );
            meta_cache_put(&state.airing_meta_cache, version, built.clone())?;
            built
        }
    };
    let items = airing_items(series, &rolled, &first_dates, &meta, &banners_and_scores);
    Ok(tauri::ipc::Response::new(state.read_memo.store(ticket, &items)?))
}

/// The same answer read in one go, for the background thread: `db` is its own connection.
pub(super) fn airing_season(state: &AppState, db: &Db) -> Result<Vec<AiringItem>, AppError> {
    let (series, rolled) = db.list_airing_with_rolled()?;
    let first_dates = db.first_episode_dates()?;
    let version = db.catalog_meta_version()?;
    let meta = match meta_cache_get(&state.airing_meta_cache, version)? {
        Some(meta) => meta,
        None => {
            let built = std::sync::Arc::new(Db::build_catalog_airing_meta(db.catalog_airing_meta_rows()?));
            meta_cache_put(&state.airing_meta_cache, version, built.clone())?;
            built
        }
    };
    let ids: Vec<i64> = series.iter().map(|s| s.id).collect();
    let banners_and_scores = db.series_banners_and_scores(&ids)?;
    Ok(airing_items(series, &rolled, &first_dates, &meta, &banners_and_scores))
}

fn airing_items(
    series: Vec<Series>,
    rolled: &std::collections::HashSet<i64>,
    first_dates: &std::collections::HashMap<i64, String>,
    meta: &crate::db::CatalogAiringMeta,
    banners_and_scores: &crate::db::SeriesBannerScore,
) -> Vec<AiringItem> {
    series
        .into_iter()
        .map(|mut s| {
            let scraped = first_dates
                .get(&s.id)
                .and_then(|raw| parse_spanish_date(raw))
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|dt| dt.and_utc().timestamp());
            let norm = crate::matching::normalize_title(&s.title);
            let first_episode_at = scraped
                .or_else(|| meta.start_dates.get(&norm).copied());
            // If series cover is not CSP-displayable, fall back to AniList catalog cover
            if !crate::db::is_csp_displayable_cover(s.cover_url.as_deref()) {
                if let Some(cat_cover) = meta.covers.get(&norm) {
                    s.cover_url = Some(cat_cover.clone());
                }
            }
            let (series_banner, series_score) = banners_and_scores
                .get(&s.id)
                .cloned()
                .unwrap_or((None, None));
            let banner_url = series_banner
                .or_else(|| meta.banners.get(&norm).cloned());
            let score = series_score
                .or_else(|| meta.scores.get(&norm).copied());
            let next_episode_estimated = rolled.contains(&s.id);
            AiringItem {
                series: s,
                first_episode_at,
                banner_url,
                score,
                next_episode_estimated,
            }
        })
        .collect()
}

/// Retrieve or fetch on-demand the wide banner URL for a series from AniList.
/// Checks the local DB first; if absent, queries AniList GraphQL by ID or title search,
/// caches it in SQLite, and returns the banner URL.
#[tauri::command]
pub async fn get_series_banner(
    state: State<'_, AppState>,
    series_id: i64,
) -> Result<Option<String>, String> {
    let (cached_banner, title, anilist_id) = {
        state.with_db(|db| {
            let cached = db.get_series_banner(series_id)?;
            let (title, anilist_id) = db.get_series_title_and_anilist_id(series_id)?;
            Ok((cached, title, anilist_id))
        })?
    };

    if let Some(banner) = cached_banner {
        return Ok(Some(banner));
    }

    match crate::anilist::fetch_banner_by_id_or_title(anilist_id, Some(&title)).await {
        Ok(Some(banner_url)) => {
            state.with_db(|db| {
                let _ = db.set_series_banner(series_id, &banner_url);
                Ok(())
            })?;
            Ok(Some(banner_url))
        }
        Ok(None) => Ok(None),
        Err(e) => {
            eprintln!("[anilist] banner query failed for series {series_id} ({title}): {e}");
            Ok(None)
        }
    }
}

/// Backfill genres/kind for every followed series still missing
/// `series_genres` rows (not just the one-per-refresh-cycle `refresh()`
/// does). Same politeness delay between series as `refresh()`. Returns the
/// count of series that actually gained genres.
#[tauri::command]
pub async fn backfill_genres(app: AppHandle, state: State<'_, AppState>) -> Result<i64, String> {
    let src = get_source_id(&state)?;
    let site_id = get_active_site_id(&state);
    let a = get_active_adapter(&state)?;
    let (candidates, mirrors) = {
        state.with_db(|db| {
            let followed = db.list_followed(src)?;
            let mut candidates = Vec::new();
            for s in followed {
                if db.series_needs_genre_backfill(s.id)? {
                    candidates.push(s);
                }
            }
            Ok((candidates, load_mirrors(db, &site_id).map_err(AppError::Other)?))
        })?
    };
    let total = candidates.len();
    let mut filled = 0i64;
    for (idx, s) in candidates.into_iter().enumerate() {
        emit_refresh_progress(&app, idx, total, &s.title, false);
        if backfill_series_genre_if_missing(&app, &state.db, &mirrors, &s, a.as_ref()).await {
            let got = state.with_db(|db| Ok(!db.series_needs_genre_backfill(s.id)?))?;
            if got {
                filled += 1;
            }
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        }
    }
    emit_refresh_progress(&app, total, total, "Completado", true);
    Ok(filled)
}

/// How many series' episode-list pages to fetch concurrently in refresh().
/// Cover images stay strictly one-at-a-time regardless (see the cover-fetch
/// comment below) — this only parallelizes the plain HTML episode-list
/// fetch, not the thing CLAUDE.md specifically calls out as abuse-prone.
///
/// Kept equal to `scraper_engine::SCRAPE_CONCURRENCY` (raised together to 4
/// on 2026-08-14): the semaphore there is the real ceiling, so a larger
/// value here would just queue behind it, and a smaller one would leave
/// permits unused. The `chunk` match below has one `tokio::join!` arm per
/// size up to this value — raising it further needs a matching arm.
const REFRESH_CONCURRENCY: usize = 4;

/// Episodes, working mirror, page path and the page's synopsis (if parsed).
type FetchedSeries = (Vec<Episode>, String, String, Option<String>);

/// Fetch one series' episode list across mirrors. `None` means "skip, keep
/// cached data" (malformed stored URL, or every mirror failed/mismatched) —
/// same not-an-error semantics `refresh()`'s loop always had here.
async fn fetch_series_episodes(
    app: &AppHandle,
    mirrors: &[String],
    a: &dyn SiteAdapter,
    series_url: &str,
) -> Option<FetchedSeries> {
    let path = match url::Url::parse(series_url) {
        Ok(u) => format!("{}{}", u.path(), u.query().map(|q| format!("?{q}")).unwrap_or_default()),
        Err(_) => return None,
    };
    match scrape_via_mirrors_with_script(app, mirrors, &path, false, a.episode_fetch_script(), |scraped| {
        a.parse_series(scraped.extra.as_deref().unwrap_or(&scraped.html))
    })
    .await
    {
        Ok((scraped, mut eps, working_mirror)) => {
            for e in &mut eps {
                e.url = rebase_to_mirror(&e.url, &working_mirror);
            }
            // The series page is already in hand: keep its synopsis for the
            // detail view (no extra request). Parse failures just mean none.
            let synopsis = a.parse_series_detail(&scraped.html).ok().and_then(|d| d.synopsis);
            Some((eps, working_mirror, path, synopsis))
        }
        Err(_) => None,
    }
}

/// Fire the site catch-up in the background after a site switch/scan: first
/// catalog-link + finished-status correction (local-only, no network — see
/// `run_episode_backfill`'s inner comment for why this must NOT run
/// synchronously on the calling command), then the episode backfill so
/// followed shows with zero episodes on this site (see
/// `Db::followed_series_without_episodes`'s doc comment for why that
/// happens — mainly a site that became active mid-session) catch up
/// automatically instead of sitting empty until the user happens to have
/// this site active at app startup or clicks "Actualizar". Same
/// fire-and-forget, guarded-against-overlap shape as `spawn_library_import`.
pub fn spawn_episode_backfill(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run_episode_backfill(app).await {
            eprintln!("[scrape] episode backfill after site switch failed: {e}");
        }
    });
}

struct BackfillTarget {
    id: i64,
    slug: String,
    title: String,
    url: String,
    anilist_id: Option<i64>,
}

async fn run_episode_backfill(app: AppHandle) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    use tauri::Manager;
    const PACED: std::time::Duration = std::time::Duration::from_millis(1500);

    let state = app.state::<AppState>();
    // Only one backfill at a time — same reasoning as library_import_running:
    // an overlapping run would double the Cloudflare-facing request rate.
    // ...and never next to the episode-source fallback resolver: both drive WebView2
    // scraper windows, and only one may run at a time.
    if state.episode_fallback_running.load(Ordering::SeqCst) {
        return Ok(());
    }
    if state.episode_backfill_running.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let _clear = crate::commands::follow::RunningGuard(&state.episode_backfill_running);

    let (index, rows) = catalog_index(&state).await?;
    let (a, mirrors, needing) = state.with_db(|db| {
        let src = get_source_id(&state).map_err(AppError::Other)?;
        let a = get_active_adapter(&state).map_err(AppError::Other)?;
        let site_id = get_active_site_id(&state);
        let mirrors = load_mirrors(db, &site_id).map_err(AppError::Other)?;
        // Linking every unlinked row + the finished-status correction it feeds
        // are here (a scan links only its own rows, `link_scanned_rows`), off the synchronous scan_airing_via_mirrors path:
        // series_needing_catalog_link's `OR s.is_airing=1` clause matches
        // nearly every scraped row across all 6 sites (is_airing defaults to
        // true and almost nothing ever flips it — the exact gap
        // sync_status_from_catalog exists to close), thousands of
        // rows, not the "small, targeted" set its own doc comment assumes.
        // Running that synchronously on every site switch blocked the async
        // runtime long enough to crash the app — confirmed live 2026-08-14.
        // Local-only (no network) so it's safe to run before the paced
        // network loop below, not after.
        db.link_series_to_catalog_with(&index, rows)?;
        db.sync_status_from_catalog()?;
        let needing_raw = db.followed_series_without_episodes(src)?;
        let mut needing = Vec::with_capacity(needing_raw.len());
        for s in needing_raw {
            let anilist_id = db
                .get_series_for_link(s.id)?
                .and_then(|info| info.anilist_id);
            needing.push(BackfillTarget {
                id: s.id,
                slug: s.slug,
                title: s.title,
                url: s.url,
                anilist_id,
            });
        }
        Ok((a, mirrors, needing))
    })?;

    for s in needing {
        let Some((eps, working_mirror, path, synopsis)) =
            fetch_series_episodes(&app, &mirrors, a.as_ref(), &s.url).await
        else {
            continue;
        };
        // Per-series error isolation, exactly as `refresh()`'s own loop does
        // it (see the comment there): one series' data problem must never
        // abort the sweep for every series still queued behind it. A bare
        // `?` here did precisely that — and worse than in `refresh()`, since
        // this runs fire-and-forget in the background, so the failure was
        // invisible apart from one line on stderr and the remaining followed
        // series simply stayed at zero episodes until the next site switch
        // happened to reach them.
        let db_result: Result<(), AppError> = state.with_db(|db| {
            let new_url = format!("{working_mirror}{path}");
            let new_url = (new_url != s.url).then_some(new_url.as_str());
            if let Some(text) = &synopsis {
                let _ = db.set_series_synopsis(s.id, text);
            }
            if !apply_backfill_writes(db, s.id, s.anilist_id, &s.slug, new_url, &eps).map_err(AppError::Other)? {
                eprintln!(
                    "[backfill] series {} ({}) identity changed after fetch, skipping write",
                    s.id, s.title
                );
                return Ok(());
            }
            Ok(())
        });
        if let Err(e) = db_result {
            eprintln!("[backfill] series {} ({}): DB update failed, skipping to next series: {e}", s.id, s.title);
        }
        tokio::time::sleep(PACED).await;
    }
    Ok(())
}

/// The DB-write half of `run_episode_backfill`, guarded on the target
/// `series` row still having its expected identity.
///
/// Returns `false` when the row is gone or its identity changed — skipping
/// the write is the correct answer to avoid overwriting a deleted/reused rowid.
fn apply_backfill_writes(
    db: &Db,
    series_id: i64,
    expected_anilist_id: Option<i64>,
    expected_slug: &str,
    new_url: Option<&str>,
    eps: &[Episode],
) -> Result<bool, String> {
    if !db
        .series_still_is(series_id, expected_anilist_id, expected_slug)
        .map_err(|e| e.to_string())?
    {
        return Ok(false);
    }
    // A never-fetched series has no known episode numbers yet, so
    // this is always the full list — same insert path `refresh()`
    // uses, so a later real refresh() sees these as already-known
    // and doesn't duplicate them. One transaction for the whole list
    // — see `apply_episode_diff`'s doc comment.
    let before_max = db.max_episode_number_of(series_id).map_err(|e| e.to_string())?;
    if db.apply_episode_diff(series_id, new_url, eps).map_err(|e| e.to_string())? > 0 {
        db.after_new_episodes(series_id, before_max).map_err(|e| e.to_string())?;
    }
    db.apply_carried_seen(series_id).map_err(|e| e.to_string())?;
    Ok(true)
}

/// What `series-episodes` tells the views: the episodes of a show were read (`None`: they could not be).
#[derive(Clone, serde::Serialize)]
struct SeriesEpisodes {
    series_id: i64,
    episodes: Option<i64>,
}

/// Read one show's episode list now, from its own site. Returns how many it has.
async fn read_series_episodes(app: &AppHandle, series_id: i64) -> Result<i64, String> {
    use tauri::Manager;
    let state = app.state::<AppState>();
    let found = state.with_db(|db| {
        let row = db.conn.query_row(
            "SELECT s.slug, s.title, s.url, s.anilist_id, COALESCE(so.site_id, '')
             FROM series s LEFT JOIN sources so ON so.id = s.source_id WHERE s.id=?1",
            [series_id],
            |r| {
                Ok((
                    BackfillTarget { id: series_id, slug: r.get(0)?, title: r.get(1)?, url: r.get(2)?, anilist_id: r.get(3)? },
                    r.get::<_, String>(4)?,
                ))
            },
        )?;
        let mirrors = load_mirrors(db, &row.1).map_err(AppError::Other)?;
        Ok((row.0, row.1, mirrors))
    })?;
    let (s, site_id, mirrors) = found;
    // A catalog row has no page on any site until it is linked.
    let (false, Some(a)) = (s.slug.starts_with("anilist-"), adapter::adapter_for(&site_id)) else { return Ok(0) };
    let (eps, working_mirror, path, synopsis) = fetch_series_episodes(app, &mirrors, a.as_ref(), &s.url)
        .await
        .ok_or_else(|| format!("no se pudo leer la página de {}", s.title))?;
    state.with_db(|db| {
        let new_url = format!("{working_mirror}{path}");
        let new_url = (new_url != s.url).then_some(new_url.as_str());
        if apply_backfill_writes(db, s.id, s.anilist_id, &s.slug, new_url, &eps).map_err(AppError::Other)? {
            if let Some(text) = &synopsis {
                let _ = db.set_series_synopsis(s.id, text);
            }
        }
        Ok(())
    })?;
    Ok(eps.len() as i64)
}

/// Read a show's episodes on demand: the detail page of a show nobody has scanned yet, or whose
/// first episodes are not here.
#[tauri::command]
pub async fn load_series_episodes(app: AppHandle, state: State<'_, AppState>, series_id: i64) -> Result<i64, String> {
    let read = read_series_episodes(&app, series_id).await?;
    // What was seen on another site is seen among the ones that have just come.
    state.with_db(|db| Ok(db.sync_seen_progress_across_sites()?))?;
    Ok(read)
}

/// Following a show puts its episodes in Pendientes at once instead of at the next refresh.
pub fn spawn_series_episodes(app: AppHandle, series_id: i64) {
    tauri::async_runtime::spawn(async move {
        let read = read_series_episodes(&app, series_id).await;
        if let Err(e) = &read {
            eprintln!("[follow] series {series_id}: {e}");
        }
        let _ = app.emit("series-episodes", SeriesEpisodes { series_id, episodes: read.ok() });
    });
}

/// Try direct image cache download first. Only on Cloudflare bot/WAF blocks (403/503),
/// fall back to WebView2 canvas grab (`fetch_cover_image`).
async fn fetch_single_cover_with_fallback(
    app: &AppHandle,
    remote: &str,
    id: i64,
    title: &str,
    context: &str,
) -> Option<String> {
    match crate::cover_cache::cache_cover_image(app, remote).await {
        Ok(path) => {
            let normalized = path.display().to_string().replace('\\', "/");
            Some(format!("file:{normalized}"))
        }
        Err(err) if err.should_fallback_to_webview() => {
            match fetch_cover_image(app, remote).await {
                Ok(data_uri) => {
                    if crate::cover_cache::is_placeholder_data_uri(&data_uri) {
                        eprintln!("[cover] series {id} ({title}): {context} webview fallback returned a placeholder");
                        None
                    } else {
                        Some(data_uri)
                    }
                }
                Err(e) => {
                    eprintln!("[cover] series {id} ({title}): {context} webview fallback failed: {e}");
                    None
                }
            }
        }
        Err(e) => {
            eprintln!("[cover] series {id} ({title}): {context} direct download failed: {e}");
            None
        }
    }
}

/// For each followed series: decide (from one fresh airing-listing fetch)
/// whether its episode page can even have changed, and scrape only the ones
/// that can (falling back across mirrors), inserting new episodes. Returns
/// count of new episodes.
///
/// Optimization A of the scraper-performance design: the airing listing
/// already carries, for every series on it, the next-release timestamp
/// (`data-rlsdt`) and the site's episode count (`.sb`), so a refresh with no
/// new episodes anywhere needs 1 page fetch instead of ~119. See
/// `crate::refresh_plan::should_fetch_series` for the exact skip rules and their correctness
/// reasoning. `force: true` (the "Forzar recomprobación completa" Settings
/// action) ignores every skip rule — the user's escape hatch, and the
/// A/B-verification path for the skip logic itself.
/// Returns how many new episodes belong to shows the user is watching (Paused, Dropped, Planned
/// and not-flipped Completed shows add nothing): it feeds the notification and the force-refresh message.
#[tauri::command]
pub async fn refresh(app: AppHandle, state: State<'_, AppState>, force: bool) -> Result<i64, String> {
    let _keep_alive = crate::scraper_engine::keep_alive::scan_keep_alive(&app);
    let refresh_started = std::time::Instant::now();
    let src = get_source_id(&state)?;
    let site_id = get_active_site_id(&state);
    let a = get_active_adapter(&state)?;
    let mirrors = state.with_db(|db| load_mirrors(db, &site_id).map_err(AppError::Other))?;

    // One fresh airing-listing scan up front — the skip decisions below are
    // only sound against metadata from *this* scan, never a stale one, so
    // this scan deliberately doesn't consult any cache. On failure (all
    // mirrors down) fall back to fetching every followed series, exactly
    // like the pre-skip-logic refresh.
    //
    // This is the SAME full-pagination walk `scan_airing` performs (see
    // `scrape_airing_listing`), not a page-1-only fetch: `crate::refresh_plan::should_fetch_series`
    // treats "absent from the listing" as a much slower recheck bucket, so a
    // partial listing silently demoted every followed series on page 2+ and
    // delayed their new episodes by up to a day.
    let listing_slugs: Option<std::collections::HashSet<String>> =
        match scrape_airing_listing(&app, &mirrors, a.as_ref()).await {
            Ok((series, _working_mirror, listing_complete)) => {
                // One synchronous lock scope, one transaction, no await while
                // the lock is held (see `Db::persist_listing`).
                state.with_db(|db| Ok(db.persist_listing(src, &series, listing_complete)?))?;
                Some(series.into_iter().map(|s| s.slug).collect())
            }
            Err(e) => {
                eprintln!("[scrape] refresh: airing-listing scan failed ({e}); falling back to fetching every followed series");
                None
            }
        };

    // Re-read followed AFTER the listing upserts so next_episode_at /
    // site_episode_count are this scan's values, not last week's. One query
    // each for every followed series' max episode number / last-checked age
    // (see `Db::max_episode_numbers_for_source`'s doc comment); a series
    // absent from a map falls back to the old per-series defaults (0, None).
    let (followed, max_numbers, checked_ages, failed_ages, linked_ids) = state.with_db(|db| {
        // Local-only, no network: catch up any followed show whose watermark
        // on this site fell behind progress made on another (same reason as
        // scan_airing_via_mirrors — see sync_seen_progress_across_sites).
        db.sync_seen_progress_across_sites()?;
        db.sync_status_from_catalog()?;
        Ok((
            // Watching and Completed only: Paused, Dropped and Planned shows are not scraped.
            db.list_refreshable(src)?,
            db.max_episode_numbers_for_source(src)?,
            db.last_checked_ages_for_source(src)?,
            db.fetch_failure_ages_for_source(src)?,
            db.followed_linked_series_ids(src)?,
        ))
    })?;
    let total_series = followed.len();
    let now_unix = chrono::Utc::now().timestamp();

    // Pure skip/fetch decision (see `crate::refresh_plan`).
    let plan = crate::refresh_plan::plan_refresh(
        &crate::refresh_plan::RefreshInputs {
            listing_scanned: listing_slugs.is_some(),
            series: followed
                .iter()
                .map(|s| crate::refresh_plan::SeriesInput {
                    id: s.id,
                    on_listing: listing_slugs.as_ref().is_some_and(|set| set.contains(&s.slug)),
                    next_episode_at: s.next_episode_at,
                    site_episode_count: s.site_episode_count,
                    db_max_episode_number: max_numbers.get(&s.id).copied().unwrap_or(0),
                    checked_age_secs: checked_ages.get(&s.id).copied().flatten(),
                    failed_age_secs: failed_ages.get(&s.id).copied(),
                })
                .collect(),
        },
        now_unix,
        force,
    );
    let fetch_ids: std::collections::HashSet<i64> = plan.to_fetch.iter().copied().collect();

    // Partition into skip/fetch. Coalesce skipped series into one progress
    // event after the loop so a large skipped set cannot emit a tight burst;
    // X/Y still covers ALL followed series, not just the fetched ones.
    //
    // A skipped series (typically: already finished, no longer airing) never
    // goes through the fetch loop below, which is the only place a cover
    // gets converted from its scraped remote url to a fetched `data:` URI.
    // The frontend's CSP only allows `data:`/`asset:` images, not arbitrary
    // remote hosts, so a series whose cover never gets picked up here simply
    // never shows an image at all — for a library where most followed shows
    // have already finished airing, that's most of the library. `cover_backlog`
    // collects those so a bounded pass after the main loop can clear it.
    let mut to_fetch: Vec<Series> = Vec::new();
    let mut cover_backlog: Vec<Series> = Vec::new();
    // Series whose cover was already attempted (direct + WebView2 fallback)
    // earlier in this refresh, so the airing-listing phases below never
    // retry the same URL — a second WebView2 grab of one image per cycle.
    let mut cover_attempted: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let mut idx = 0usize;
    let mut last_skipped_title = None;
    for s in followed {
        if fetch_ids.contains(&s.id) {
            to_fetch.push(s);
        } else {
            idx += 1;
            last_skipped_title = Some(s.title.clone());
            if !linked_ids.contains(&s.id)
                && s.cover_url.as_deref().is_some_and(|u| !crate::db::is_csp_displayable_cover(Some(u)))
            {
                cover_backlog.push(s);
            }
        }
    }
    if let Some(title) = last_skipped_title {
        emit_refresh_progress(&app, idx, total_series, &title, false);
    }
    let skipped = total_series - to_fetch.len();
    eprintln!(
        "[scrape] refresh: {skipped} skipped, {} to fetch (force={force}, listing_scanned={})",
        to_fetch.len(),
        listing_slugs.is_some()
    );

    let mut total_new = 0i64;
    let mut new_season_titles: Vec<String> = Vec::new();
    let mut series_fetched = 0usize;
    let mut series_tried = 0usize;
    for chunk in to_fetch.chunks(REFRESH_CONCURRENCY) {
        for s in chunk {
            emit_refresh_progress(&app, idx, total_series, &s.title, false);
            idx += 1;
        }

        // Fetch this chunk's episode-list pages concurrently (plain HTML,
        // not the image-bulk case CLAUDE.md warns about) — everything after
        // this (DB writes, cover fetch, genre backfill) stays sequential
        // per series below, so cover images never overlap.
        // `tokio::join!` is fixed-arity, hence one arm per chunk size up to
        // REFRESH_CONCURRENCY; the trailing arm is the sequential fallback
        // for a final short chunk (and would also cover a raised ceiling
        // correctly, just without the parallelism).
        let fetched: Vec<Option<FetchedSeries>> = match chunk {
            [s0, s1, s2, s3] => {
                let (r0, r1, r2, r3) = tokio::join!(
                    fetch_series_episodes(&app, &mirrors, a.as_ref(), &s0.url),
                    fetch_series_episodes(&app, &mirrors, a.as_ref(), &s1.url),
                    fetch_series_episodes(&app, &mirrors, a.as_ref(), &s2.url),
                    fetch_series_episodes(&app, &mirrors, a.as_ref(), &s3.url),
                );
                vec![r0, r1, r2, r3]
            }
            [s0, s1, s2] => {
                let (r0, r1, r2) = tokio::join!(
                    fetch_series_episodes(&app, &mirrors, a.as_ref(), &s0.url),
                    fetch_series_episodes(&app, &mirrors, a.as_ref(), &s1.url),
                    fetch_series_episodes(&app, &mirrors, a.as_ref(), &s2.url),
                );
                vec![r0, r1, r2]
            }
            [s0, s1] => {
                let (r0, r1) = tokio::join!(
                    fetch_series_episodes(&app, &mirrors, a.as_ref(), &s0.url),
                    fetch_series_episodes(&app, &mirrors, a.as_ref(), &s1.url),
                );
                vec![r0, r1]
            }
            _ => {
                let mut v = Vec::with_capacity(chunk.len());
                for s in chunk {
                    v.push(fetch_series_episodes(&app, &mirrors, a.as_ref(), &s.url).await);
                }
                v
            }
        };

        for (s, result) in chunk.iter().zip(fetched) {
            let Some((eps, working_mirror, path, synopsis)) = result else {
                state.with_db(|db| {
                    let _ = db.set_last_fetch_failed_at(s.id);
                    Ok(())
                })?;
                continue;
            };
            series_fetched += 1;
            // A per-series DB error (a data-integrity problem this
            // particular series' scraped page happens to trip, a locked
            // file, whatever) must never abort the whole cycle — the other
            // series in `to_fetch` are still waiting, and bailing here used
            // to kill every one of them along with this one, silently
            // freezing the frontend's progress bar on whatever number it
            // last reached. Log and move on to the next series instead.
            let db_result: Result<(), AppError> = state.with_db(|db| {
                let new_url = format!("{working_mirror}{path}");
                let new_url = (new_url != s.url).then_some(new_url.as_str());
                // De-duplicate by episode number, not URL (the site may have
                // moved to a new domain, so a URL-keyed diff would re-insert
                // every episode as a new unseen duplicate) — see
                // `apply_episode_diff`'s doc comment for why this is one
                // transaction instead of a loop of individually committed
                // statements.
                let before_max = db.max_episode_number_of(s.id)?;
                let inserted = db.apply_episode_diff(s.id, new_url, &eps)?;
                if inserted > 0 {
                    // Only a Watching show notifies; a Completed one that got an episode past
                    // its highest seen goes back to Watching ("New season of X").
                    let effect = db.after_new_episodes(s.id, before_max)?;
                    if effect.notify {
                        total_new += inserted;
                    }
                    if effect.new_season {
                        new_season_titles.push(s.title.clone());
                    }
                }
                if let Some(text) = &synopsis {
                    let _ = db.set_series_synopsis(s.id, text);
                }

                // Apply-once cross-site progress carry-over: if this series'
                // follow was carried from another site, mark every episode up
                // to the carried watermark seen now that its episode list has
                // been fetched, then clear the marker so it never re-fires.
                // Kept outside the transaction above — set_seen_cascade opens
                // its own (SQLite doesn't nest transactions on one connection).
                db.apply_carried_seen(s.id)?;
                Ok(())
            });
            if let Err(e) = db_result {
                eprintln!("[refresh] series {} ({}): DB update failed, skipping to next series: {e}", s.id, s.title);
                continue;
            }

            // One cover fetch per followed series per refresh — never in
            // bulk, never concurrent with another cover fetch (this inner
            // loop is sequential). Skip once it's already a fetched data:
            // URI or local file: path; a failure here just leaves the remote
            // (broken) url in place to retry next time, it never blocks episode updates.
            // AniList-linked series are also skipped: the catalog cover always
            // wins for them, so fetching site covers is wasted work.
            // fetch_cover_image itself is timeout-bounded end to end — see
            // its doc comment — so this can never stall the whole cycle.
            if !linked_ids.contains(&s.id) {
                if let Some(remote) = &s.cover_url {
                    if !crate::db::is_csp_displayable_cover(Some(remote)) {
                        cover_attempted.insert(s.id);
                        if let Some(cover) = fetch_single_cover_with_fallback(&app, remote, s.id, &s.title, "followed").await {
                            state.with_db(|db| {
                                let _ = db.update_series_cover(s.id, &cover);
                                Ok(())
                            })?;
                        }
                    }
                }
            }

            // One genre/kind backfill per followed series per refresh —
            // only for series that don't already have series_genres rows.
            // A failure here is silent and never blocks episode updates.
            backfill_series_genre_if_missing(&app, &state.db, &mirrors, s, a.as_ref()).await;
        }

        series_tried += chunk.len();
        if crate::refresh_plan::give_up(listing_slugs.is_some(), series_tried, series_fetched) {
            break;
        }

        // The per-host spacing lives in `page_fetch`; this only leaves the database free between chunks.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    // Return before the cover phases (their WebView2 fallbacks only time out
    // offline) with an error event: `done` would show a success check.
    if crate::refresh_plan::reached_nothing(listing_slugs.is_some(), series_fetched) {
        // The manga check, backup and sync do not depend on the anime site.
        spawn_after_refresh(&app, force);
        emit_refresh_failed(&app);
        return Err("no se pudo conectar con la web".into());
    }

    // Clear the cover backlog collected above — bounded and self-limiting:
    // a series drops out of it for good the first time this succeeds, so
    // this only ever does real work for series that still need it (a large
    // one-time pass right after upgrading past the readiness-check bug that
    // made every cover fetch fail, then near-zero on every refresh after).
    let backlog_total = cover_backlog.len();
    for (i, s) in cover_backlog.iter().enumerate() {
        emit_refresh_progress(&app, i, backlog_total, &format!("Descargando carátulas: {}", s.title), false);
        if let Some(remote) = &s.cover_url {
            if !crate::db::is_csp_displayable_cover(Some(remote)) {
                cover_attempted.insert(s.id);
                if let Some(cover) = fetch_single_cover_with_fallback(&app, remote, s.id, &s.title, "backlog").await {
                    state.with_db(|db| {
                        let _ = db.update_series_cover(s.id, &cover);
                        Ok(())
                    })?;
                }
            }
        }
    }

    // Covers for currently-airing series (unfollowed + followed, not AniList-linked
    // which already display fine via the catalog's own cover).
    // Spans ALL sites: the direct reqwest download needs no site state (it talks
    // to the image CDN directly, not through the site's Cloudflare session), so
    // there is no reason to restrict phase A to the active site.
    // Restructured in two phases:
    // Phase A: direct reqwest downloads, max 4 concurrent via Semaphore; spans
    //          every site. Collect rows whose failure a browser could get past
    //          (`should_fallback_to_webview`), split by whether the row belongs
    //          to the active site (the shared WebView2 profile surely holds its
    //          Cloudflare cookies) or to another site (maybe not).
    // Phase B: strictly sequential WebView2 fallback: active-site rows capped at
    //          20 per refresh, then at most OTHER_SITE_WEBVIEW_FALLBACK_CAP rows
    //          of other sites, so missing cookies can never stall a whole cycle
    //          on 30 s timeouts.
    const AIRING_COVER_BATCH_LIMIT: i64 = 60;
    const AIRING_WEBVIEW_FALLBACK_CAP: usize = 20;
    // Rows of OTHER sites whose direct download failed get a much smaller
    // WebView2 budget: the shared profile only holds Cloudflare cookies for
    // domains the user has actually visited, and a fetch without them burns
    // its whole 30 s timeout, so a large budget could stall the refresh. A few
    // per cycle is enough to heal them over successive refreshes when the
    // cookies are there (images served from the site's own domain, e.g.
    // animeflv.net/uploads, which the plain HTTP client cannot even reach).
    const OTHER_SITE_WEBVIEW_FALLBACK_CAP: usize = 3;

    let airing_needing = state.with_db(|db| {
        // No source_id argument: the query now spans all sites.
        // Only AnimeFLV series pages are parsed for a missing cover (see below).
        let null_cover_source = (site_id == "animeflv").then_some(src);
        Ok(db.airing_series_needing_cover_fetch(AIRING_COVER_BATCH_LIMIT, null_cover_source)?)
    })?;

    // NULL-cover rows need to discover a remote poster before the existing
    // direct-download/cache pipeline can run. AnimeFLV is the one adapter that
    // contributes rows from an airing sidebar without a poster; fetch only for
    // the active site, reusing the normal mirrored series-page path.
    // Each lookup loads a whole series page, so only a few per refresh: the
    // backlog drains over successive refreshes (rows are picked at random).
    const NULL_COVER_PAGE_FETCH_CAP: usize = 6;
    let mut null_cover_fetches = 0usize;
    let mut resolved_airing_needing: Vec<(i64, String, String, i64)> = Vec::new();
    for (id, title, cover, row_src, series_url) in airing_needing {
        if let Some(remote) = cover {
            resolved_airing_needing.push((id, title, remote, row_src));
        } else if row_src == src && site_id == "animeflv" && null_cover_fetches < NULL_COVER_PAGE_FETCH_CAP {
            null_cover_fetches += 1;
            let path = match url::Url::parse(&series_url) {
                Ok(u) => u.path().to_string(),
                Err(_) => {
                    state.with_db(|db| {
                        let _ = db.record_cover_failure(id, &series_url);
                        Ok(())
                    })?;
                    continue;
                }
            };
            match scrape_via_mirrors(&app, &mirrors, &path, true, |scraped| {
                match crate::adapter::animeflv::parse_series_cover_html(&scraped.html) {
                    Some(cover) => Ok(vec![cover]),
                    None => Err(anyhow::anyhow!("animeflv series page has no cover")),
                }
            })
            .await
            {
                Ok((_scraped, covers, working_mirror)) => {
                    if let Some(remote) = covers.into_iter().next() {
                        let remote = rebase_to_mirror(&remote, &working_mirror);
                        // Persist it so a failed download backs off on this URL
                        // instead of re-loading the series page every refresh.
                        state.with_db(|db| {
                            let _ = db.set_missing_cover_url(id, &remote);
                            Ok(())
                        })?;
                        resolved_airing_needing.push((id, title, remote, row_src));
                    } else {
                        state.with_db(|db| {
                            let _ = db.record_cover_failure(id, &series_url);
                            Ok(())
                        })?;
                    }
                }
                Err(_) => {
                    state.with_db(|db| {
                        let _ = db.record_cover_failure(id, &series_url);
                        Ok(())
                    })?;
                }
            }
        }
    }

    // (id, title, remote_url) of rows the browser might get past: active-site
    // rows (generous cap) and other-site rows (small cap).
    let mut cf_blocked: Vec<(i64, String, String)> = Vec::new();
    let mut cf_blocked_other: Vec<(i64, String, String)> = Vec::new();
    let airing_needing: Vec<(i64, String, String, i64)> =
        resolved_airing_needing.into_iter().filter(|(id, _, _, _)| !cover_attempted.contains(id)).collect();
    if !airing_needing.is_empty() {
        let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(4));
        let mut tasks = Vec::with_capacity(airing_needing.len());

        for (id, title, remote, row_src) in airing_needing {
            let sem = sem.clone();
            let app_handle = app.clone();
            tasks.push(tauri::async_runtime::spawn(async move {
                let _permit = sem.acquire().await.ok();
                let res = crate::cover_cache::cache_cover_image(&app_handle, &remote).await;
                // Carry row_src so the result handler can decide whether the
                // WebView2 fallback is applicable (active site only).
                (id, title, remote, row_src, res)
            }));
        }

        let airing_cover_total = tasks.len();
        let mut airing_cover_current = 0;
        for task in tasks {
            if let Ok((id, title, remote, row_src, res)) = task.await {
                airing_cover_current += 1;
                emit_refresh_progress(
                    &app,
                    airing_cover_current,
                    airing_cover_total,
                    &format!("Descargando carátulas: {title}"),
                    false,
                );
                match res {
                    Ok(path) => {
                        let normalized = path.display().to_string().replace('\\', "/");
                        let file_url = format!("file:{normalized}");
                        state.with_db(|db| {
                            let _ = db.update_series_cover(id, &file_url);
                            Ok(())
                        })?;
                    }
                    Err(ref err) if err.should_fallback_to_webview() => {
                        if row_src == src {
                            // Active-site row: Cloudflare cookies in the shared
                            // WebView2 profile may let the browser through —
                            // queue for the sequential phase-B fallback.
                            cf_blocked.push((id, title, remote));
                        } else {
                            // Other-site row: only a small WebView2 budget (see
                            // OTHER_SITE_WEBVIEW_FALLBACK_CAP) — log why it got here.
                            eprintln!(
                                "[cover] airing series {id} ({title}): direct download failed ({err}); \
                                 queued for the small other-site WebView2 fallback (source {row_src}, active is {src})"
                            );
                            cf_blocked_other.push((id, title, remote));
                        }
                    }
                    Err(err) => {
                        eprintln!("[cover] airing series {id} ({title}): direct download failed: {err}");
                        state.with_db(|db| {
                            let _ = db.record_cover_failure(id, &remote);
                            Ok(())
                        })?;
                    }
                }
            }
        }
    }

    // Phase B: strictly sequential WebView2 fallback for covers the direct download
    // could not get, capped (see the constants above) to avoid tripping Cloudflare
    // rate limits or stalling the refresh.
    // Active-site rows first (cap 20), then at most a few rows of other sites.
    let webview_queue: Vec<_> = cf_blocked
        .into_iter()
        .take(AIRING_WEBVIEW_FALLBACK_CAP)
        .chain(cf_blocked_other.into_iter().take(OTHER_SITE_WEBVIEW_FALLBACK_CAP))
        .collect();
    let webview_total = webview_queue.len();
    for (i, (id, title, remote)) in webview_queue.into_iter().enumerate() {
        emit_refresh_progress(
            &app,
            i + 1,
            webview_total,
            &format!("Descargando carátulas: {title}"),
            false,
        );
        match fetch_cover_image(&app, &remote).await {
            Ok(data_uri) => {
                if crate::cover_cache::is_placeholder_data_uri(&data_uri) {
                    eprintln!("[cover] airing series {id} ({title}): webview fallback returned a placeholder");
                    state.with_db(|db| {
                        let _ = db.record_cover_failure(id, &remote);
                        Ok(())
                    })?;
                } else {
                    state.with_db(|db| {
                        let _ = db.update_series_cover(id, &data_uri);
                        Ok(())
                    })?;
                }
            }
            Err(e) => {
                eprintln!("[cover] airing series {id} ({title}): webview fallback failed: {e}");
                state.with_db(|db| {
                    let _ = db.record_cover_failure(id, &remote);
                    Ok(())
                })?;
            }
        }
    }

    if let Err(e) = check_new_seasons(&app, &state).await {
        eprintln!("[refresh] new-season check failed: {e}");
    }
    for title in new_season_titles {
        let _ = app.emit("new-season", title);
    }

    spawn_after_refresh(&app, force);

    emit_refresh_progress(&app, 0, 0, "Completado", true);
    eprintln!(
        "[scrape] refresh() wall time: {:?} for {total_series} followed series ({skipped} skipped), {total_new} new episodes",
        refresh_started.elapsed()
    );

    crate::commands::fallback::spawn_episode_fallback(app.clone());

    Ok(total_new)
}

/// Looks for releasing sequels of Completed shows (relations walk only, never the title scan),
/// caches the result for the library and detail page, and announces each sequel once. The first
/// run only records what already exists. More than `NEW_SEASON_SUMMARY_OVER` fresh sequels
/// become one summary event. Every step takes its own short `state.db` lock.
async fn check_new_seasons(app: &AppHandle, state: &State<'_, AppState>) -> Result<(), AppError> {
    use crate::db::watch_state::NEW_SEASON_SUMMARY_OVER;
    let candidates = state.with_db(|db| Ok(db.completed_new_season_candidates()?))?;
    let mut map = std::collections::BTreeMap::new();
    let mut titles = std::collections::HashMap::new();
    for c in candidates {
        if let Some(seq) = state.with_db(|db| Ok(db.unfollowed_releasing_sequel(c.anilist_id)?))? {
            map.insert(c.anilist_id, seq);
            titles.insert(c.anilist_id, c.title);
        }
    }
    state.with_db(|db| Ok(db.save_new_season_map(&map)?))?;
    let fresh = state.with_db(|db| Ok(db.unannounced_new_seasons(&map)?))?;
    if fresh.len() > NEW_SEASON_SUMMARY_OVER {
        let _ = app.emit("new-seasons", fresh.len());
    } else {
        for (al, _) in &fresh {
            let _ = app.emit("new-season", titles.get(al).cloned().unwrap_or_default());
        }
    }
    // Emitted first, recorded after: a crash in between repeats a notification, never loses one.
    let seqs: Vec<i64> = fresh.iter().map(|(_, seq)| *seq).collect();
    state.with_db(|db| Ok(db.mark_new_seasons_notified(&seqs)?))?;
    Ok(())
}

/// Detached work that follows every refresh, failed or not.
fn spawn_after_refresh(app: &AppHandle, force: bool) {
    crate::commands::spawn_manga_refresh(app.clone(), force);

    // Opportunistic cloud backup (throttled 24h, only if changed & connected)
    // — fire-and-forget so a slow/failed upload never delays this command's
    // return to the UI.
    {
        let app2 = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = auto_backup_if_due(app2).await;
        });
    }

    // Opportunistic device sync after every refresh.
    {
        let app3 = app.clone();
        tauri::async_runtime::spawn(async move {
            crate::commands::sync::auto_sync(app3).await;
        });
    }
}

/// All episodes of a series (progress view), oldest first.
#[tauri::command]
pub async fn list_episodes(state: State<'_, AppState>, series_id: i64) -> Result<Vec<Episode>, String> {
    Ok(state.with_db(|db| Ok(db.list_series_episodes(series_id)?))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- rebase_series_to_mirror (cover_url stranded on a dead mirror) ----

    fn scanned(url: &str, cover: Option<&str>) -> Series {
        Series {
            id: 0,
            slug: "x".into(),
            title: "X".into(),
            url: url.into(),
            cover_url: cover.map(str::to_string),
            is_airing: true,
            followed: false,
            next_episode_at: None,
            site_episode_count: None, next_episode_estimated: false,
        }
    }

    /// The bug: tioanime/animeflv/animeland resolve BOTH the card href and the
    /// poster `src` against their hardcoded default-domain constant, so after a
    /// mirror fallback the page URL was corrected and the cover was not —
    /// leaving `fetch_cover_image` to burn its whole timeout on a dead host,
    /// once per followed series, on every refresh.
    #[test]
    fn rebase_moves_a_same_host_cover_onto_the_working_mirror() {
        let mut s = scanned(
            "https://tioanime.com/anime/some-show",
            Some("https://tioanime.com/uploads/portadas/1234.jpg"),
        );
        rebase_series_to_mirror(&mut s, "https://tioanime.xyz/");
        assert_eq!(s.url, "https://tioanime.xyz/anime/some-show");
        assert_eq!(
            s.cover_url.as_deref(),
            Some("https://tioanime.xyz/uploads/portadas/1234.jpg")
        );
    }

    /// A cover's query string is part of its identity on some sites
    /// (animeland's `?xxx` cache-buster) and must survive the rebase.
    #[test]
    fn rebase_keeps_a_covers_query_string() {
        let mut s = scanned(
            "https://w7.animeland.tv/anime/re-monster",
            Some("https://w7.animeland.tv/Thumbs/Re-Monster.jpg?xxx"),
        );
        rebase_series_to_mirror(&mut s, "https://w8.animeland.tv");
        assert_eq!(
            s.cover_url.as_deref(),
            Some("https://w8.animeland.tv/Thumbs/Re-Monster.jpg?xxx")
        );
    }

    /// A cover genuinely hosted elsewhere (a separate image CDN) is NOT the
    /// hardcoded-default-domain case and works fine as-is — pointing it at the
    /// mirror would break a cover that currently loads.
    #[test]
    fn rebase_leaves_a_cover_on_another_host_alone() {
        let mut s = scanned(
            "https://jkanime.net/yami-shibai-17/",
            Some("https://cdn.jkanime.net/assets/images/animes/image/yami-shibai-17.jpg"),
        );
        rebase_series_to_mirror(&mut s, "https://jkanime.org");
        assert_eq!(s.url, "https://jkanime.org/yami-shibai-17/");
        assert_eq!(
            s.cover_url.as_deref(),
            Some("https://cdn.jkanime.net/assets/images/animes/image/yami-shibai-17.jpg"),
            "a CDN-hosted cover is not the relative-href case and must survive untouched"
        );
    }

    /// An already-fetched cover is stored inline as a `data:` URI (it has no
    /// host at all) — rebasing one would destroy the image.
    #[test]
    fn rebase_never_touches_a_fetched_data_uri_cover() {
        let mut s = scanned("https://tioanime.com/anime/x", Some("data:image/png;base64,AAAA"));
        rebase_series_to_mirror(&mut s, "https://tioanime.xyz");
        assert_eq!(s.cover_url.as_deref(), Some("data:image/png;base64,AAAA"));
        // …and a series with no cover at all stays that way.
        let mut none = scanned("https://tioanime.com/anime/x", None);
        rebase_series_to_mirror(&mut none, "https://tioanime.xyz");
        assert_eq!(none.cover_url, None);
    }

    /// A page URL that doesn't parse leaves everything as-is rather than
    /// producing a nonsense cover (`rebase_to_mirror`'s own fallback rule).
    #[test]
    fn rebase_is_a_no_op_when_the_page_url_has_no_host() {
        let mut s = scanned("not a url", Some("https://tioanime.com/x.jpg"));
        rebase_series_to_mirror(&mut s, "https://tioanime.xyz");
        assert_eq!(s.url, "not a url");
        assert_eq!(s.cover_url.as_deref(), Some("https://tioanime.com/x.jpg"));
    }

    fn ep(number: &str) -> Episode {
        Episode {
            id: 0,
            series_id: 0,
            number: number.into(),
            title: None,
            url: format!("https://site.example/ep/{number}"),
            released_at: None,
            seen: false,
            download_path: None,
            download_status: None,
        }
    }

    fn insert_test_series(db: &Db, src: i64, slug: &str) -> i64 {
        let s = Series {
            id: 0,
            slug: slug.into(),
            title: slug.into(),
            url: format!("https://site.example/{slug}"),
            cover_url: None,
            is_airing: false,
            followed: true,
            next_episode_at: None,
            site_episode_count: None, next_episode_estimated: false,
        };
        db.upsert_series(src, &s).unwrap()
    }

    #[test]
    fn apply_backfill_writes_applies_episodes_to_matching_row() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "show-1");
        db.set_anilist_id(sid, 42).unwrap();
        db.conn
            .execute("UPDATE series SET carried_seen_number=1 WHERE id=?1", [sid])
            .unwrap();

        let written = apply_backfill_writes(
            &db,
            sid,
            Some(42),
            "show-1",
            Some("https://site.example/show-1/rebased"),
            &[ep("1"), ep("2")],
        )
        .unwrap();

        assert!(written, "matching identity must apply writes");
        let eps = db.list_series_episodes(sid).unwrap();
        assert_eq!(eps.len(), 2);
        assert!(eps[0].seen, "carried seen watermark must mark episode 1 seen");
        assert!(!eps[1].seen, "episode 2 must remain unseen");
        let url: String = db
            .conn
            .query_row("SELECT url FROM series WHERE id=?1", [sid], |r| r.get(0))
            .unwrap();
        assert_eq!(url, "https://site.example/show-1/rebased");
    }

    #[test]
    fn apply_backfill_writes_skips_when_row_deleted() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "show-1");

        db.delete_series(sid).unwrap();

        let written = apply_backfill_writes(&db, sid, None, "show-1", None, &[ep("1")]).unwrap();
        assert!(!written, "deleted row must be skipped");
    }

    #[test]
    fn apply_backfill_writes_skips_when_rowid_reused() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid_a = insert_test_series(&db, src, "show-a");
        db.set_anilist_id(sid_a, 10).unwrap();

        db.delete_series(sid_a).unwrap();

        let sid_b = insert_test_series(&db, src, "show-b");
        db.set_anilist_id(sid_b, 20).unwrap();
        assert_eq!(sid_b, sid_a, "SQLite must reuse the rowid of the deleted row");

        // Stale scrape finishes for show-a with expected identity 10/"show-a":
        let written = apply_backfill_writes(
            &db,
            sid_a,
            Some(10),
            "show-a",
            Some("https://site.example/show-a/new"),
            &[ep("1"), ep("2")],
        )
        .unwrap();

        assert!(!written, "stale backfill scrape must report false");
        let eps = db.list_series_episodes(sid_b).unwrap();
        assert_eq!(eps.len(), 0, "no episodes should be inserted for reused rowid");
        let url: String = db
            .conn
            .query_row("SELECT url FROM series WHERE id=?1", [sid_b], |r| r.get(0))
            .unwrap();
        assert_eq!(
            url, "https://site.example/show-b",
            "url must not be overwritten by stale backfill"
        );
    }
}

#[cfg(test)]
mod airing_meta_cache_tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn cache_reused_for_same_version_and_rebuilt_after_change() {
        let cache: Mutex<Option<(i64, Arc<u32>)>> = Mutex::new(None);
        let mut builds = 0;
        let mut get = |v: i64| {
            if let Some(m) = meta_cache_get(&cache, v).unwrap() {
                return m;
            }
            builds += 1;
            let m = Arc::new(builds);
            meta_cache_put(&cache, v, m.clone()).unwrap();
            m
        };
        assert_eq!(*get(1), 1);
        assert_eq!(*get(1), 1);
        assert_eq!(*get(2), 2);
        assert_eq!(*get(2), 2);
        assert_eq!(builds, 2);
    }
}
