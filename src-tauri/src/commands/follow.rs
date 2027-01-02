use super::*;
use super::discover::to_candidates;
use crate::adapter::SiteInfo;
use crate::error::AppError;

/// One search-results page, wrapped so a genuine "zero hits" answer can be
/// told apart from "this mirror's page didn't parse at all". See
/// `search_site`'s doc comment for why this indirection exists.
struct SearchOutcome {
    cards: Vec<FinishedCard>,
}

/// Do two titles name DIFFERENT definite seasons ("Overlord IV" vs "Overlord")?
/// Deliberately weaker than `season_markers_compatible`: that one is built for
/// matching a site title against a whole set of catalog synonyms and rejects
/// ambiguous pairs ("The Final Season" vs "Season 4", "First Season" vs the
/// unmarked title) that a cross-site carry-over should still accept. Only a
/// conflict between two explicit season numbers blocks the carry.
fn seasons_conflict(a: &str, b: &str) -> bool {
    let x = crate::matching::extract_season_number(&crate::matching::normalize_title(a));
    let y = crate::matching::extract_season_number(&crate::matching::normalize_title(b));
    matches!((x, y), (Some(p), Some(q)) if p != q)
}

/// Pure carry-over planner: for each newly-scanned series, find the best
/// title match among series followed on OTHER sites and, if it clears
/// `matching::MATCH_THRESHOLD`, return `(index into new_site_series, watermark)`
/// so the caller can carry the follow + progress onto that row. Nothing below
/// the threshold carries (a false match would wrongly follow + mark a show
/// seen). Already-followed rows are handled by `db::carry_follow`'s
/// `followed=0` guard, not here. Split out pure so the matching behaviour is
/// unit-testable without a DB/scrape.
///
/// The mapping is **one-to-one in both directions**. One best match per
/// new-site series comes free from `best_match`; the other direction has to be
/// enforced here. Several rows on the new site routinely clear the threshold
/// against the *same* followed title — this codebase already carries guards
/// for exactly that shape, since the sites split long-runners into one card per
/// arc/season and `matching::score` deliberately treats every season of a show
/// as a ≥0.9 match ("Overlord" vs "Overlord IV", "One Piece" vs its arc rows).
/// Carrying onto all of them followed *and* cascade-marked-seen a pile of
/// seasons the user never watched, off one follow. Only the single
/// best-scoring row per followed title is carried; ties resolve to the
/// earliest-scanned row so the plan is deterministic. Pairs naming two different explicit
/// seasons are skipped (`seasons_conflict`) so that a followed Season 1 watermark is not
/// carried onto a lone Season 4 row on the new site. Pairs that are not the same AniList id
/// are also skipped, unless the followed show has none.
pub fn plan_carryover<W: Copy>(
    new_site_series: &[Series],
    new_site_anilist: &[Option<i64>],
    followed_elsewhere: &[(String, W, Option<i64>)],
) -> Vec<(usize, W)> {
    if followed_elsewhere.is_empty() {
        return Vec::new();
    }
    let candidates: Vec<crate::matching::TitleCandidate> = followed_elsewhere
        .iter()
        .map(|(title, _, _)| crate::matching::TitleCandidate { title, url: "" })
        .collect();
    // followed-title index -> (best new-site index so far, its score).
    let mut best_per_followed: std::collections::HashMap<usize, (usize, f64)> =
        std::collections::HashMap::new();
    for (i, s) in new_site_series.iter().enumerate() {
        let Some(m) = crate::matching::best_match(&[&s.title], &candidates) else { continue };
        let (followed_title, _, followed_anilist) = &followed_elsewhere[m.index];
        let new_anilist = new_site_anilist.get(i).copied().flatten();
        // A title is not enough when AniList knows the followed show: a row it could not be linked
        // to (`link_scanned_rows`) is left to the library import, which looks it up.
        if followed_anilist.is_some() && new_anilist != *followed_anilist {
            continue;
        }
        if seasons_conflict(&s.title, followed_title) {
            continue;
        }
        // A site that titles every season the same ("Black Clover") still names
        // the season in its slug: never carry season 1's watermark onto it.
        if !crate::matching::title_has_season_marker(&s.title) {
            let slug_season = crate::matching::season_from_slug(&s.slug);
            let followed_season = crate::matching::effective_season(followed_title, "");
            if matches!((slug_season, followed_season), (Some(a), Some(b)) if a != b) {
                continue;
            }
        }
        match best_per_followed.get(&m.index) {
            // `>=` keeps the earlier row on a tie (deterministic ordering).
            Some((_, best_score)) if *best_score >= m.score => {}
            _ => {
                best_per_followed.insert(m.index, (i, m.score));
            }
        }
    }
    let mut out: Vec<(usize, W)> = best_per_followed
        .into_iter()
        .map(|(followed_idx, (series_idx, _))| (series_idx, followed_elsewhere[followed_idx].1))
        .collect();
    // HashMap iteration order is not stable; sort so the plan (and therefore
    // the order `carry_follow` is applied in) is reproducible.
    // One entry per new-site row, so the row index alone orders them.
    out.sort_unstable_by_key(|p| p.0);
    out
}

#[tauri::command]
pub async fn set_followed(
    app: AppHandle,
    state: State<'_, AppState>,
    series_id: i64,
    followed: bool,
) -> Result<(), String> {
    // Canonical: following is an AniList-level fact, applied across every site
    // that has the show, so "seguidos" stay identical when you switch sites.
    state.with_db(|db| {
        db.set_followed_canonical(series_id, followed)?;
        Ok(())
    })?;
    if followed {
        crate::commands::scan::spawn_series_episodes(app, series_id);
    }
    Ok(())
}

/// The user's watch state of a show, as the detail page shows it.
#[derive(serde::Serialize)]
pub struct WatchState {
    /// Effective state (explicit, else derived from follow / "Ya lo vi" / backlog), `None` = untracked.
    pub status: Option<String>,
    /// AniList id of a releasing sequel of this Completed show the user does not follow yet.
    pub new_season_anilist_id: Option<i64>,
}

/// Set the watch state of the whole canonical group (every site), or clear it (`None` = derived).
/// Anything but Planned follows the show; unfollowing clears the state.
#[tauri::command]
pub async fn set_watch_status(
    app: AppHandle,
    state: State<'_, AppState>,
    series_id: i64,
    status: Option<String>,
) -> Result<(), String> {
    let unread = state.with_db(|db| {
        db.set_watch_status_canonical(series_id, status.as_deref())?;
        Ok(status.as_deref() == Some("watching") && db.list_series_episodes(series_id)?.is_empty())
    })?;
    if unread {
        crate::commands::scan::spawn_series_episodes(app, series_id);
    }
    Ok(())
}

#[tauri::command]
pub async fn get_watch_state(state: State<'_, AppState>, series_id: i64) -> Result<WatchState, String> {
    Ok(state.with_db(|db| {
        Ok(WatchState {
            status: db.effective_watch_status(series_id)?,
            new_season_anilist_id: db.new_season_for_series(series_id)?,
        })
    })?)
}

/// Move a discarded row back to 'want'. If it never had its detail page
/// fetched (the common case — discard never fetches), fetch it now so the
/// row has genres before it shows up as a normal "want" backlog item; if it
/// already has genres (e.g. a previously-"want" row that got discarded),
/// just flip the status.
#[tauri::command]
pub async fn promote_discarded(
    app: AppHandle,
    state: State<'_, AppState>,
    series_id: i64,
) -> Result<(), String> {
    let found = state.with_db(|db| {
        let Some(info) = db.get_series_for_link(series_id)? else { return Ok(None) };
        let needs_detail = db.series_needs_genre_backfill(series_id)?;
        let Some(url) = db.get_series_url(series_id)? else { return Ok(None) };
        Ok(Some((needs_detail, url, site_of_series(db, &state, series_id), info)))
    })?;
    let Some((needs_detail, series_url, site, info)) = found else {
        return Err("series not found".to_string());
    };
    let (a, mirrors) = site?;
    let detail = if needs_detail {
        Some(fetch_series_detail(&app, &mirrors, &series_url, a).await?)
    } else {
        None
    };
    if !state.with_db(|db| {
        apply_promote_discarded_writes(db, series_id, info.anilist_id, &info.slug, detail.as_ref())
    })? {
        eprintln!(
            "[promote_discarded] series {} identity changed after fetch, skipping write",
            series_id
        );
        return Ok(());
    }
    Ok(())
}

fn apply_promote_discarded_writes(
    db: &Db,
    series_id: i64,
    expected_anilist_id: Option<i64>,
    expected_slug: &str,
    detail: Option<&SeriesDetail>,
) -> Result<bool, AppError> {
    if !db.series_still_is(series_id, expected_anilist_id, expected_slug)? {
        return Ok(false);
    }
    if let Some(detail) = detail {
        db.insert_series_genres(series_id, &detail.genres)?;
        if let Some(kind) = &detail.kind {
            db.set_kind(series_id, kind)?;
        }
        if let Some(text) = &detail.synopsis {
            db.set_series_synopsis(series_id, text)?;
        }
    }
    db.set_backlog_status(series_id, Some("want"))?;
    Ok(true)
}

/// Promote a `backlog_status='want'` row to an ordinary followed series.
///
/// Two shapes of "want" row reach here:
///
/// - A **catalog** row (synthetic `anilist-{id}` slug, AniList URL, no
///   episodes): its `url` points at anilist.co, so there is nothing to scrape
///   there. It must be **linked to the real site first** — this is one of the
///   three (and only three) explicit link triggers in the design spec, fired
///   because the user pressed "Empezar a ver". If the matcher can't find it on
///   the site (`NoMatch`), the row is left untouched in the backlog and the
///   outcome is returned so the UI can show "No encontrado" instead of
///   silently creating a followed-but-untrackable series. Linking already
///   scrapes and inserts the episode list, so no separate episode fetch runs.
/// - A **site** row (real slug/URL from the old per-site swipe deck, `anilist_id`
///   NULL): unchanged behaviour — fetch its episode list, follow, clear the
///   backlog status.
///
/// `refresh()` already scans all followed rows regardless of `is_airing`, so
/// no changes are needed there. Returns a `LinkOutcome` so the caller can
/// distinguish a successful start from a `NoMatch` that left the row as-is.
#[tauri::command]
pub async fn start_watching(
    app: AppHandle,
    state: State<'_, AppState>,
    series_id: i64,
) -> Result<LinkOutcome, String> {
    let info = state.with_db(|db| {
        let status = db.get_backlog_status(series_id)?;
        if status.as_deref() != Some("want") {
            return Ok(Err("series is not in the 'want' backlog".to_string()));
        }
        Ok(Ok(db.get_series_for_link(series_id)?))
    })??;
    let info = info.ok_or_else(|| "series not found".to_string())?;

    // Catalog row (anilist-backed) with no real site episodes yet: link it
    // before following. A NoMatch leaves the row exactly as it is.
    let has_episodes = state.with_db(|db| Ok(!db.list_series_episodes(series_id)?.is_empty()))?;
    if info.anilist_id.is_some() && !has_episodes {
        let (outcome, resulting_id) = link_series_core(&app, &state, series_id, true).await?;
        let Some(target_id) = resulting_id else {
            // NoMatch — do not follow; hand the outcome back so the UI can
            // surface "No encontrado" and keep the row in the backlog.
            return Ok(outcome);
        };
        // Canonical, not per-row: see `Db::set_followed_canonical`'s doc
        // comment — this is the exact "start_watching" path the per-site
        // follow-inconsistency bug lived in (a series already scraped-but-
        // unfollowed on another site stayed unfollowed there after being
        // started here).
        state.with_db(|db| {
            db.set_followed_canonical(target_id, true)?;
            db.set_backlog_status(target_id, None)?;
            Ok(())
        })?;
        return Ok(outcome);
    }

    // Site row: fetch its episode list (all unseen), follow, clear backlog.
    let found = state.with_db(|db| {
        let Some(url) = db.get_series_url(series_id)? else { return Ok(None) };
        Ok(Some((url, site_of_series(db, &state, series_id))))
    })?;
    let Some((series_url, site)) = found else {
        return Err("series not found".to_string());
    };
    let (a, mirrors) = site?;
    let eps = fetch_episode_list_for(&app, &mirrors, &series_url, a).await?;
    let episode_count = eps.len() as i64;
    let linked = state.with_db(|db| {
        // Same in-flight-delete race as `apply_link_writes` guards: this scrape
        // takes seconds, during which the row can be removed from Listas (or
        // undone from the history strip). Writing episodes to a dead id would
        // leave orphan `episodes` rows behind, which no cascade cleans up.
        // Also guards against rowid reuse: verify the row still has the same identity.
        if !db.series_still_is(series_id, info.anilist_id, &info.slug)? {
            return Ok(false);
        }
        // De-duplicate by number, not URL (a domain change makes every URL look
        // new). Episodes already present — e.g. scraped by an earlier airing scan,
        // possibly already marked seen — are refreshed in place, never re-inserted
        // as unseen duplicates. See db.rs's episode-dedup migration. One
        // transaction for the whole list — see `apply_episode_diff`'s doc comment.
        db.apply_episode_diff(series_id, None, &eps)?;
        db.set_followed_canonical(series_id, true)?;
        db.set_backlog_status(series_id, None)?;
        Ok(true)
    })?;
    if !linked {
        return Ok(LinkOutcome::NoMatch);
    }
    Ok(LinkOutcome::Linked { url: series_url, episodes: episode_count })
}

/// Set (or clear, with `status: None`) a series' backlog status directly —
/// used by the Listas view's "Descartar" action on a "want" row, which
/// is transitioning a series already in the DB, not
/// inserting a fresh one from a swipe card.
#[tauri::command]
pub async fn set_backlog_status(
    state: State<'_, AppState>,
    series_id: i64,
    status: Option<String>,
) -> Result<(), String> {
    Ok(state.with_db(|db| Ok(db.set_backlog_status(series_id, status.as_deref())?))?)
}

/// The four non-scraping classification states a series can be moved
/// between — see the state table in
/// docs/superpowers/specs/2026-07-11-reversibility-classifications-design.md.
/// Plain Rust variant names on the wire (no serde rename), same convention
/// as `SwipeDecision`.
#[derive(serde::Deserialize)]
pub enum Classification {
    None,
    Want,
    Discarded,
    WatchedExternally,
}

/// The body of `reclassify_series`, factored out (in the `switch_site_core`
/// style) so it can be unit-tested against an in-memory `Db` without a
/// `State<AppState>`. Clears all three classification signals
/// (`followed`/`backlog_status`/`watched_externally`) then applies `to` —
/// reusing the existing `db.set_*` methods rather than raw SQL, so this
/// stays in sync with their semantics. Deliberately does **not** scrape and
/// does **not** touch `episodes`/seen rows: the one target this can't reach
/// (Want -> actively Watching for a catalog stub with no episodes) needs a
/// scrape and stays on `start_watching`, unchanged.
///
/// Genuinely atomic, not just single-thread-safe: opens a real SQL
/// transaction around the `db.set_*` calls below (they all execute against
/// the same `db.conn`, so this covers them without duplicating their SQL),
/// so a crash between two of them can't leave a partial classification —
/// the `state.db` mutex alone only ever protected against another *thread*
/// interleaving, not a process crash mid-sequence.
fn reclassify_series_core(db: &Db, series_id: i64, to: Classification) -> Result<(), AppError> {
    let tx = db.conn.unchecked_transaction()?;
    // Canonical unfollow — the mirror image of `start_watching`'s canonical
    // follow. Without this, unfollowing on one site left a sibling row
    // followed via `set_followed_canonical` elsewhere still marked followed.
    db.set_followed_canonical(series_id, false)?;
    db.set_backlog_status(series_id, None)?;
    db.set_watched_externally(series_id, false)?;
    match to {
        Classification::None => {}
        Classification::Want => db.set_backlog_status(series_id, Some("want"))?,
        Classification::Discarded => db.set_backlog_status(series_id, Some("discarded"))?,
        Classification::WatchedExternally => db.set_watched_externally(series_id, true)?,
    }
    tx.commit()?;
    Ok(())
}

/// Move a series between the four non-scraping classification states in one
/// atomic step — the universal "de-classify / move between lists" inverse
/// (Library "Dejar de seguir"/"Mover a Quiero ver", SeriesDetail "Dejar de
/// seguir", Descubrir Listas "Quitar de la lista" and the "Ya vistas"
/// sub-list). Held under a single `state.db` lock so nothing else can
/// interleave a partial state. Never scrapes, never touches episodes/seen.
#[tauri::command]
pub async fn reclassify_series(
    state: State<'_, AppState>,
    series_id: i64,
    to: Classification,
) -> Result<(), String> {
    Ok(state.with_db(|db| reclassify_series_core(db, series_id, to))?)
}

/// Search the configured site (with mirror fallback) for `query`.
///
/// Deliberately does **not** reuse `scrape_via_mirrors`'s "parsed empty ->
/// try next mirror" semantics as-is: for every other scrape in this codebase,
/// an empty parse legitimately signals "wrong/incompatible mirror", because
/// there's always *something* to find on a real airing/genre/series page.
/// A search is different — zero results for a query is a completely normal,
/// correct answer, and treating it as mirror failure would make `search_site`
/// silently keep trying (and eventually exhaust) every configured mirror any
/// time a title genuinely isn't on the site, plus misreport a real failure as
/// "not found" instead of surfacing the actual error.
///
/// The fix: wrap the parsed cards in a one-element `Vec<SearchOutcome>` before
/// handing it to `scrape_via_mirrors`. That vec is non-empty (so
/// `scrape_via_mirrors` accepts the mirror as "worked") whether the page had
/// 0 or 50 result cards on it — only `parse_search_results` itself returning
/// `Err` (page doesn't look like this site's layout at all) makes
/// `scrape_via_mirrors` fall through to the next mirror.
pub async fn search_site(
    app: &AppHandle,
    mirrors: &[String],
    query: &str,
    a: &dyn SiteAdapter,
) -> Result<Vec<FinishedCard>, String> {
    let path = a.search_url("", query);
    let (_scraped, mut outcomes, _mirror) = scrape_via_mirrors(app, mirrors, &path, true, |scraped| {
        a.parse_search_results(&scraped.html).map(|cards| vec![SearchOutcome { cards }])
    })
    .await?;
    Ok(outcomes.pop().map(|o| o.cards).unwrap_or_default())
}

/// Result of `link_catalog_series` — serde-tagged so the frontend can
/// distinguish "linked, here's the episode count", "searched but nothing
/// cleared the match threshold", and "this row wasn't a synthetic catalog
/// row to begin with" without stringly-typed error parsing.
#[derive(Serialize)]
#[serde(tag = "type")]
pub enum LinkOutcome {
    Linked { url: String, episodes: i64 },
    NoMatch,
    AlreadyLinked,
}

/// Search the site for a synthetic catalog-swipe row's title and, on a
/// confident match, rewrite the row into a real, fully-tracked series (real
/// site URL/slug, scraped episode list, site genres/kind) — see the design
/// spec (`docs/superpowers/specs/2026-07-10-discover-site-link-search-design.md`)
/// for the full rationale. Politeness: on the active site at most 7 searches
/// (usually 1-3: it stops at the first hit) plus one fetch of the matched
/// series page; when the active site has no match, each other site gets at
/// most `LINK_FALLBACK_MAX_QUERIES` searches (worst case about 22 scrapes for
/// one click, typically a few). No batching, no background sweep of the existing backlog
/// (out of scope, see the spec).
#[tauri::command]
pub async fn link_catalog_series(
    app: AppHandle,
    state: State<'_, AppState>,
    series_id: i64,
) -> Result<LinkOutcome, String> {
    let (outcome, _resulting_id) = link_series_core(&app, &state, series_id, true).await?;
    Ok(outcome)
}

/// Bring the canonical library onto the **active** site — the site-agnostic
/// library's resolution step (docs/cross-site-library-investigation.md). For
/// every followed library entry not already present on the active site, this
/// searches the site for it, links it (real slug/url + scraped episodes), marks
/// it followed, and replays the entry's `seen_watermark` so your watched
/// progress carries over. So after switching sites you press this once and your
/// whole library — not just the airing overlap the scan already carries — shows
/// up on the new site.
///
/// Only entries with an `anilist_id` are resolvable (that's the search query
/// source); a few without one, and any the site simply doesn't host, are
/// reported as skipped rather than guessed. **Paced** at ~1 series / 2 s and
/// **user-initiated** — this is real per-series scraping, so it must never run
/// as a silent bulk crawl (Cloudflare). Emits `library-import-progress`.
/// Clears `library_import_running` on drop, so the flag is released on every
/// exit path of `library_import_pass` (early `?` errors included).
/// RAII reset for a "one at a time" `AtomicBool` guard (see
/// `library_import_running`/`episode_backfill_running` on `AppState`) — flips
/// it back to `false` however the guarded scope is left (early `?` return or
/// normal completion), so one error can't wedge it on and block every future
/// run for the rest of the session.
pub(crate) struct RunningGuard<'a>(pub(crate) &'a std::sync::atomic::AtomicBool);
impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

#[tauri::command]
pub async fn import_library_to_active_site(
    app: AppHandle,
) -> Result<crate::models::LibraryImportResult, String> {
    run_library_import(app).await
}

/// Fire the library import in the background after an airing scan, so bringing
/// the whole library onto the active site happens automatically on every
/// (re)scan of the emission — not only when the user presses the Settings
/// button. Fire-and-forget: the airing list returns to the UI immediately
/// while the paced per-series scraping runs behind it, emitting the same
/// `library-import-progress` events the manual path does. The
/// `library_import_running` guard inside `library_import_pass` makes a second
/// overlapping scan a no-op instead of a doubled scrape sweep, and once the
/// library is fully resolved the missing set is empty so this costs nothing.
pub fn spawn_library_import(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run_library_import(app).await {
            crate::file_log::warn(&format!("[library] auto-import after scan failed: {e}"));
        }
    });
}

/// The manual command and the automatic import both come through here: passes until none of them
/// left anything asked for meanwhile undone.
async fn run_library_import(app: AppHandle) -> Result<crate::models::LibraryImportResult, String> {
    use crate::models::LibraryImportResult;
    use std::sync::atomic::Ordering;
    use tauri::Manager;
    let add = |a: LibraryImportResult, b: LibraryImportResult| LibraryImportResult {
        total: a.total + b.total,
        linked: a.linked + b.linked,
        skipped: a.skipped + b.skipped,
    };
    let state = app.state::<AppState>();
    let mut sum = LibraryImportResult { total: 0, linked: 0, skipped: 0 };
    loop {
        state.library_import_again.store(false, Ordering::SeqCst);
        let pass = library_import_pass(app.clone()).await;
        // Set by a call that found this one running: what it added is not in the list just done.
        if !state.library_import_again.load(Ordering::SeqCst) || state.library_import_running.load(Ordering::SeqCst) {
            return pass.map(|last| add(sum, last));
        }
        match pass {
            Ok(done) => sum = add(sum, done),
            Err(e) => crate::file_log::warn(&format!("[library] import pass failed, starting the next: {e}")),
        }
    }
}

/// The library's progress on a row just linked to this site. Those episodes were watched some
/// other time, so they get no date of today; the dates known on other sites are copied.
fn replay_watermark(db: &Db, series_id: i64, watermark: f64) -> Result<(), AppError> {
    if watermark > 0.0 {
        let now = chrono::Utc::now().timestamp();
        let align = db.row_align(series_id, now)?;
        let row_number = crate::db::episode_align::format_ep_number(align.to_row(watermark));
        db.set_seen_undated(series_id, &row_number)?;
        db.date_from_twins(series_id, &db.canonical_series_ids(series_id)?)?;
    }
    Ok(())
}

/// One pass over what is missing on the active site. Takes an
/// owned `AppHandle` (not a `State`) so it can run detached in a spawned task;
/// resolves the managed `AppState` internally, exactly like
/// `auto_backup_if_due`.
async fn library_import_pass(app: AppHandle) -> Result<crate::models::LibraryImportResult, String> {
    use std::sync::atomic::Ordering;
    use tauri::Emitter;
    use tauri::Manager;
    // On top of the spacing `page_fetch` keeps between the requests to a host.
    const PACED: std::time::Duration = std::time::Duration::from_millis(600);

    let state = app.state::<AppState>();

    // Only one import at a time — an overlapping scan must not launch a second
    // concurrent per-series scrape of the same site (Cloudflare). `swap` claims
    // the flag atomically; if it was already set, bail as a no-op result.
    if state.library_import_running.swap(true, Ordering::SeqCst) {
        state.library_import_again.store(true, Ordering::SeqCst);
        return Ok(crate::models::LibraryImportResult { total: 0, linked: 0, skipped: 0 });
    }
    // Clear the flag no matter how we leave this function (any `?` early
    // return, or normal completion) — otherwise one error would wedge the
    // guard on and block every future import for the whole session.
    let _clear = RunningGuard(&state.library_import_running);

    let src = get_source_id(&state)?;
    let mut missing = state.with_db(|db| {
        // Rebuild the projection first so follows made this session are included.
        db.sync_library_from_series()?;
        Ok(db.library_entries_missing_on_site(src)?)
    })?;
    // What is being watched first: a list brought from another site can hold hundreds left halfway.
    let shelved = state.with_db(|db| Ok(db.shelved_anilist_ids()?))?;
    missing.sort_by_key(|e| e.anilist_id.is_some_and(|id| shelved.contains(&id)));
    let total = missing.len();
    let mut linked = 0usize;
    let mut skipped = 0usize;

    for (i, entry) in missing.into_iter().enumerate() {
        let _ = app.emit(
            "library-import-progress",
            crate::models::LibraryImportProgress { done: i, total, title: entry.display_title.clone() },
        );
        let Some(anilist_id) = entry.anilist_id else {
            skipped += 1;
            continue;
        };
        // A synthetic anilist-keyed row for `link_series_core` to resolve — the
        // same shape a catalog swipe creates. Its URL is a placeholder; linking
        // rewrites it to the real site URL.
        let sid = state.with_db(|db| {
            let series = Series {
                id: 0,
                slug: format!("anilist-{anilist_id}"),
                title: entry.display_title.clone(),
                url: format!("https://anilist.co/anime/{anilist_id}"),
                cover_url: None,
                is_airing: false,
                followed: false,
                next_episode_at: None,
                site_episode_count: None, next_episode_estimated: false,
            };
            let sid = db.upsert_series(src, &series)?;
            db.set_anilist_id(sid, anilist_id)?;
            Ok(sid)
        })?;
        // What is being watched and is on no site yet is looked for on the others too, once a session:
        // without that it has no episode at all. For the rest the aim is only to bring it to this site.
        let everywhere = !shelved.contains(&anilist_id)
            && state.with_db(|db| Ok(db.on_no_site(anilist_id)?))?
            && state.looked_everywhere.lock().unwrap_or_else(|e| e.into_inner()).insert(anilist_id);
        let linked_to = link_series_core(&app, &state, sid, everywhere).await;
        if everywhere && linked_to.is_err() {
            // The active site did not answer, so the others were not asked.
            state.looked_everywhere.lock().unwrap_or_else(|e| e.into_inner()).remove(&anilist_id);
        }
        match linked_to {
            Ok((outcome, Some(target_id))) => {
                state.with_db(|db| {
                    db.set_followed_canonical(target_id, true)?;
                    db.set_backlog_status(target_id, None)?;
                    replay_watermark(db, target_id, entry.seen_watermark)?;
                    Ok(())
                })?;
                linked += 1;
                // Pendientes fills as they arrive, not at the end.
                if let LinkOutcome::Linked { episodes, .. } = outcome {
                    let _ = app.emit("series-episodes", serde_json::json!({ "series_id": target_id, "episodes": episodes }));
                }
            }
            // NoMatch on this site, or a scrape error. The placeholder row
            // created above is now an unreachable orphan (its url points at
            // anilist.co, there is nothing to scrape there) AND, because it
            // carries the entry's `anilist_id` on this source, it used to make
            // `library_entries_missing_on_site` report the entry as already
            // present here — so this series was never retried on this site
            // again, for the life of the database, while the dead rows
            // accumulated. Drop it so the next import sees the entry as still
            // missing and tries again. Guarded inside
            // `delete_orphan_synthetic_series`: only an untouched placeholder
            // is ever deleted.
            Ok((_, None)) | Err(_) => {
                if let Err(e) = state.with_db(|db| Ok(db.delete_orphan_synthetic_series(sid)?)) {
                    crate::file_log::warn(&format!("[library] could not clean up failed import placeholder {sid}: {e}"));
                }
                skipped += 1;
            }
        }
        tokio::time::sleep(PACED).await;
    }

    state.with_db(|db| Ok(db.sync_library_from_series()?))?;
    let _ = app.emit(
        "library-import-progress",
        crate::models::LibraryImportProgress { done: total, total, title: String::new() },
    );
    Ok(crate::models::LibraryImportResult { total, linked, skipped })
}

/// Queries a fallback site gets: its franchise base ("Haikyuu!!") returns every entry of
/// the franchise on a substring-searching site, and the matcher picks the right one.
const LINK_FALLBACK_MAX_QUERIES: usize = 2;

/// Every site except the active one, in `site_priority` order. NO cap on purpose:
/// `site_priority` appends the sites the user never ranked (the newest adapters) at the END,
/// so any fixed cap silently stops reaching them as soon as one more site is registered (it
/// did: a cap of 8 broke at the 10th site). Politeness is the per-site query cap below.
/// Pure and unit-tested.
fn link_fallback_sites<'a>(
    all_sites: &'a [SiteInfo],
    active_site_id: &str,
    priority: &[String],
) -> Vec<&'a SiteInfo> {
    super::fallback::next_sites_to_try(all_sites, active_site_id, &[], priority)
}

/// Strip the trailing season/part marker words of a title.
fn strip_season(q: &str) -> String {
    crate::matching::strip_season_markers(q.split_whitespace().collect(), crate::matching::normalize_title)
        .join(" ")
        .trim()
        .to_string()
}

/// The franchise name of a title: the part before the first colon when that is a real
/// word ("Haikyuu!!: Gomi Suteba no Kessen" -> "Haikyuu!!"), season markers stripped.
/// A short head ("Re:Zero" -> "Re") is not a name, so the whole title is used then.
fn franchise_query(q: &str) -> String {
    if let Some((head, _)) = q.split_once(':') {
        let head = strip_season(head);
        if head.chars().filter(|c| c.is_alphanumeric()).count() >= 4 {
            return head;
        }
    }
    strip_season(q)
}

pub(super) fn dedup_queries(raw: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for q in raw {
        if !q.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&q)) {
            out.push(q);
        }
    }
    out
}

/// The query rounds for the ACTIVE site, best first, de-duplicated
/// case-insensitively: the title as AniList writes it, its season-stripped form,
/// its franchise name, then the same for the english title, and the subtitle
/// after the first colon.
///
/// The stripped rounds are not optional. The sites filter their search by
/// substring, so "Haikyuu!! 2nd Season" returns NOTHING on tioanime while
/// "Haikyuu!!" returns all seven entries; the matcher then picks the right
/// season out of the cards (`best_match_season_aware` vetoes the wrong ones).
pub(super) fn link_search_queries(title: &str, romaji: Option<&str>, english: Option<&str>) -> Vec<String> {
    let primary = romaji.unwrap_or(title);
    let mut raw: Vec<String> = vec![primary.to_string(), strip_season(primary), franchise_query(primary)];
    if let Some(eng) = english {
        raw.push(eng.to_string());
        raw.push(strip_season(eng));
        raw.push(franchise_query(eng));
    }
    // Scraped sites frequently index the subtitle as the primary series title
    // (e.g. "Steel Ball Run: JoJo no Kimyou na Bouken"), whereas AniList romaji
    // places the franchise name before the colon.
    if let Some((_, sub)) = primary.split_once(':') {
        let cleaned = strip_season(sub);
        if cleaned.split_whitespace().count() >= 2 {
            raw.push(cleaned);
        }
    }
    dedup_queries(raw)
}

/// The (few) queries for a FALLBACK site: franchise names only, see
/// `LINK_FALLBACK_MAX_QUERIES`. Titles with no colon fall back to their
/// season-stripped form, so a one-word franchise costs one search.
fn link_fallback_queries(title: &str, romaji: Option<&str>, english: Option<&str>) -> Vec<String> {
    let primary = romaji.unwrap_or(title);
    let mut raw = vec![franchise_query(primary)];
    if let Some(eng) = english {
        raw.push(franchise_query(eng));
    }
    let mut out = dedup_queries(raw);
    out.truncate(LINK_FALLBACK_MAX_QUERIES);
    out
}

/// Search one site (adapter + mirror list) round by round and return the first
/// card that clears `best_match_season_aware`, scored against the romaji,
/// english and display titles together. Stops at the first hit, so a title the
/// site spells like the first query costs one scrape, not four.
pub(super) async fn search_series_for_link(
    app: &AppHandle,
    mirrors: &[String],
    a: &dyn SiteAdapter,
    queries: &[String],
    title: &str,
    romaji: Option<&str>,
    english: Option<&str>,
) -> Result<Option<FinishedCard>, String> {
    let primary = romaji.unwrap_or(title);
    let mut scored: Vec<&str> = vec![primary];
    if let Some(eng) = english {
        if !scored.contains(&eng) {
            scored.push(eng);
        }
    }
    if !scored.contains(&title) {
        scored.push(title);
    }
    for query in queries {
        let cards = search_site(app, mirrors, query, a).await?;
        if let Some(m) = crate::matching::best_match_season_aware(&scored, &to_candidates(&cards)) {
            return Ok(Some(cards[m.index].clone()));
        }
    }
    Ok(None)
}

/// The shared body behind both `link_catalog_series` (fire-and-forget from a
/// `Seen` swipe / manual retry) and `start_watching` (which must link an
/// unlinked catalog row *before* following it). Returns the outcome plus the
/// canonical row id the caller should act on afterwards — that's the same
/// `series_id` for an in-place relink or `AlreadyLinked`, the *existing*
/// row's id when a slug collision merged the synthetic row away (the
/// synthetic `series_id` no longer exists after that), and `None` for
/// `NoMatch` (nothing to follow).
async fn link_series_core(
    app: &AppHandle,
    state: &State<'_, AppState>,
    series_id: i64,
    allow_fallback: bool,
) -> Result<(LinkOutcome, Option<i64>), String> {
    let site_id = get_active_site_id(state);
    let a = get_active_adapter(state)?;
    let (mirrors, info) = state.with_db(|db| {
        let mirrors = load_mirrors(db, &site_id);
        if mirrors.is_err() {
            return Ok((mirrors, None));
        }
        Ok((mirrors, db.get_series_for_link(series_id)?))
    })?;
    let mirrors = mirrors?;
    let info = info.ok_or_else(|| "series not found".to_string())?;
    // See SeriesForLink::already_linked_to_site's doc comment for why this
    // checks more than just `anilist_id.is_some()`.
    if info.already_linked_to_site() {
        return Ok((LinkOutcome::AlreadyLinked, Some(series_id)));
    }
    let anilist_id = info.anilist_id.unwrap();
    let (title, romaji, english) = state
        .with_db(|db| Ok(db.get_catalog_titles(anilist_id)?))?
        .ok_or_else(|| "catalog entry not found for this anilist_id".to_string())?;

    let active_match = search_series_for_link(
        app,
        &mirrors,
        a,
        &link_search_queries(&title, romaji.as_deref(), english.as_deref()),
        &title,
        romaji.as_deref(),
        english.as_deref(),
    )
    .await?;

    let (matched, adapter, target_source_id, is_fallback) = match active_match {
        Some(hit) => (hit, a, info.source_id, false),
        // The library import mostly brings entries that are on another site already onto the
        // ACTIVE one: no fallback for those.
        None if !allow_fallback => return Ok((LinkOutcome::NoMatch, None)),
        None => {
            let all_sites = crate::adapter::all_sites();
            let priority = state
                .with_db(|db| {
                    let known: Vec<&str> = all_sites.iter().map(|s| s.id).collect();
                    Ok(db.get_site_priority(&known).unwrap_or_default())
                })?;
            let fallback_sites = link_fallback_sites(all_sites, &site_id, &priority);
            let mut found: Option<(FinishedCard, &'static dyn SiteAdapter, i64)> = None;

            for site in fallback_sites {
                let fallback_adapter = match crate::adapter::adapter_for(site.id) {
                    Some(adapter) => adapter,
                    None => continue,
                };
                let fallback_mirrors = state.with_db(|db| {
                    Ok(super::fallback::mirrors_or_default(load_mirrors(db, site.id), site.default_base_url))
                })?;
                if fallback_mirrors.first().map(|m| crate::domain_breaker::is_open(m)).unwrap_or(false) {
                    continue;
                }
                match search_series_for_link(
                    app,
                    &fallback_mirrors,
                    fallback_adapter,
                    &link_fallback_queries(&title, romaji.as_deref(), english.as_deref()),
                    &title,
                    romaji.as_deref(),
                    english.as_deref(),
                )
                .await
                {
                    Ok(Some(hit)) => {
                        let x_source_id = state.with_db(|db| {
                            Ok(match db.get_source_id_for_site(site.id)? {
                                Some(id) => id,
                                None => {
                                    let working = fallback_mirrors
                                        .iter()
                                        .find(|m| hit.url.starts_with(*m))
                                        .cloned()
                                        .unwrap_or_else(|| site.default_base_url.to_string());
                                    db.upsert_source(site.name, &working, site.id)?
                                }
                            })
                        })?;
                        found = Some((hit, fallback_adapter, x_source_id));
                        break;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        eprintln!("[fallback] link search failed on {}: {e}", site.id);
                    }
                }
            }

            match found {
                Some((hit, adapter, x_source_id)) => (hit, adapter, x_source_id, true),
                None => return Ok((LinkOutcome::NoMatch, None)),
            }
        }
    };

    let new_slug = slug_from_url(&matched.url);

    // Slug collision: the matched site series may already be tracked (e.g.
    // it's on the airing list). Merge onto that existing row instead of
    // touching slug/url at all — no extra scrape needed, the existing row
    // already has real episodes/genres from its own normal scrape.
    //
    // One lock for the existence check, the lookup and the merge together:
    // `undo_swipe_decision` takes the same mutex, so this can't observe the
    // row and then merge a row that undo deleted in between (see
    // `apply_link_writes`).
    let merged = state.with_db(|db| {
        if !db.series_still_is(series_id, info.anilist_id, &info.slug)? {
            return Ok(Some((LinkOutcome::NoMatch, None)));
        }
        if let Some(existing_id) = db.find_series_id_by_slug(target_source_id, &new_slug, series_id)? {
            db.merge_series_into(existing_id, series_id)?;
            db.apply_carried_seen(existing_id)?;
            let episodes = db.list_series_episodes(existing_id)?.len() as i64;
            let url = db.get_series_url(existing_id)?.unwrap_or(matched.url.clone());
            return Ok(Some((LinkOutcome::Linked { url, episodes }, Some(existing_id))));
        }
        Ok(None)
    })?;
    if let Some(result) = merged {
        return Ok(result);
    }

    // No collision: fetch the matched series page once for the episode list.
    // Detail parse (genres/kind) is skipped: this series is linked to AniList,
    // which is the source of truth for all facts about the anime.
    let scraped =
        fetch_page(app, &matched.url, adapter.episode_fetch_script(), |page| has_episodes(adapter, page)).await.map_err(|e| e.to_string())?;
    let episodes = adapter
        .parse_series(scraped.extra.as_deref().unwrap_or(&scraped.html))
        .map_err(|e| e.to_string())?;

    let episode_count = episodes.len() as i64;
    let written = state.with_db(|db| {
        if !db.series_still_is(series_id, info.anilist_id, &info.slug)? {
            Ok(false)
        } else {
            if is_fallback {
                db.set_series_source(series_id, target_source_id, &new_slug, &matched.url)?;
            }
            apply_link_writes(
                db,
                series_id,
                info.anilist_id,
                &info.slug,
                &new_slug,
                &matched.url,
                matched.poster_url.as_deref(),
                None,
                None,
                &episodes,
                info.watched_externally,
            )
        }
    })?;
    if !written {
        // The user undid the decision while the scrape above was running.
        // Nothing to link, and nothing was written. `NoMatch` (rather than a
        // dedicated outcome) so the frontend's link-status line resolves and
        // clears instead of hanging on "Buscando…" forever; the swipe it
        // belonged to no longer exists either way.
        return Ok((LinkOutcome::NoMatch, None));
    }

    Ok((LinkOutcome::Linked { url: matched.url, episodes: episode_count }, Some(series_id)))
}

/// The DB-write half of a successful (non-merge) link, guarded on the target
/// `series` row still having its expected identity.
///
/// **The guard is the point.** `link_series_core` scrapes before it writes,
/// and that scrape takes seconds; a `Seen` swipe fires it in the background
/// while the deck stays interactive, so the user can perfectly well press
/// undo (or "Devolver al mazo") in the meantime — which hard-deletes the very
/// row this is about to write episodes to. The schema declares no
/// `ON DELETE CASCADE`, so `apply_episode_diff` against a dead id inserts
/// orphan `episodes` rows with no parent, and several stats queries read
/// `episodes` without joining `series`, so those orphans permanently inflate
/// episode totals, the 30-day heatmap and the binge record with a show the
/// user explicitly un-decided.
///
/// Also guards against SQLite rowid reuse: if row X was deleted and another
/// card swiped before this scrape returns, SQLite can reuse rowid X for the
/// new series; verifying `expected_anilist_id` / `expected_slug` guarantees
/// we never overwrite the new anime's metadata and episodes.
///
/// Returns `false` when the row is gone or its identity changed — a silent
/// no-op is the correct answer, not an error: the decision this link belonged
/// to was already reversed, so there is nothing left to link. Callers must hold
/// the `db` mutex across this call (as `link_series_core` does): `undo_swipe_decision`
/// takes the same mutex, which is what makes check-then-write atomic against
/// it. It can't be one SQL transaction because `apply_episode_diff` opens its
/// own and SQLite rejects nesting.
#[allow(clippy::too_many_arguments)]
fn apply_link_writes(
    db: &Db,
    series_id: i64,
    expected_anilist_id: Option<i64>,
    expected_slug: &str,
    slug: &str,
    url: &str,
    cover_url: Option<&str>,
    kind: Option<&str>,
    genres: Option<&[String]>,
    episodes: &[Episode],
    watched_externally: bool,
) -> Result<bool, AppError> {
    if !db.series_still_is(series_id, expected_anilist_id, expected_slug)? {
        return Ok(false);
    }
    let existing_kind: String = db
        .conn
        .query_row("SELECT COALESCE(kind, '') FROM series WHERE id=?1", [series_id], |r| r.get(0))?;
    let effective_kind = kind.unwrap_or(&existing_kind);
    db.relink_series(series_id, slug, url, cover_url, effective_kind)?;
    if let Some(genres) = genres {
        db.replace_series_genres(series_id, genres)?;
    }
    // De-duplicate by number (see the follow path above / db.rs migration): a
    // re-link after a domain change must refresh links, not duplicate
    // episodes. One transaction for the whole list — see
    // `apply_episode_diff`'s doc comment.
    db.apply_episode_diff(series_id, None, episodes)?;
    db.apply_carried_seen(series_id)?;
    if watched_externally {
        db.mark_all_episodes_seen(series_id)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert_test_series(db: &Db, src: i64, slug: &str) -> i64 {
        let s = crate::models::Series {
            id: 0, slug: slug.into(), title: slug.into(), url: format!("u-{slug}"),
            cover_url: None, is_airing: false, followed: false, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        db.upsert_series(src, &s).unwrap()
    }

    #[test]
    fn replayed_library_progress_is_not_dated_today() {
        use crate::db::test_support::*;
        let db = Db::open(":memory:").unwrap();
        let a = db.upsert_source("AnimeYT", "a", "animeytx").unwrap();
        let b = db.upsert_source("TioAnime", "b", "tioanime").unwrap();
        let old = db.upsert_series(a, &mk_airing("show", "Show", None)).unwrap();
        db.set_anilist_id(old, 7).unwrap();
        insert_eps_seen_up_to(&db, old, 3, 1);
        db.conn.execute("UPDATE episodes SET seen_at='2020-01-02 03:04:05' WHERE series_id=?1 AND number='1'", [old]).unwrap();
        let new = db.upsert_series(b, &mk_airing("show", "Show", None)).unwrap();
        db.set_anilist_id(new, 7).unwrap();
        insert_eps_seen_up_to(&db, new, 3, 0);

        replay_watermark(&db, new, 2.0).unwrap();

        let mut stmt = db.conn.prepare("SELECT seen, seen_at FROM episodes WHERE series_id=?1 ORDER BY id").unwrap();
        let got: Vec<(bool, Option<String>)> =
            stmt.query_map([new], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert_eq!(got, [(true, Some("2020-01-02 03:04:05".to_string())), (true, None), (false, None)]);
    }

    /// Watching -> None ("Dejar de seguir"): `followed` clears and no
    /// backlog/watched-externally signal is left behind.
    #[test]
    fn reclassify_series_core_watching_to_none_clears_followed() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "a");
        db.set_followed(sid, true).unwrap();

        reclassify_series_core(&db, sid, Classification::None).unwrap();

        assert!(!db.list_followed(src).unwrap().iter().any(|f| f.id == sid));
        assert_eq!(db.get_backlog_status(sid).unwrap(), None);
    }

    /// Watching -> Want ("Mover a Quiero ver"): unfollows and lands in the
    /// 'want' backlog in the same atomic step.
    #[test]
    fn reclassify_series_core_watching_to_want() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "a");
        db.set_followed(sid, true).unwrap();

        reclassify_series_core(&db, sid, Classification::Want).unwrap();

        assert!(!db.list_followed(src).unwrap().iter().any(|f| f.id == sid));
        assert_eq!(db.get_backlog_status(sid).unwrap().as_deref(), Some("want"));
    }

    /// Want -> None ("Quitar de la lista"): clears backlog_status without
    /// discarding (distinct from Want -> Discarded).
    #[test]
    fn reclassify_series_core_want_to_none() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "a");
        db.set_backlog_status(sid, Some("want")).unwrap();

        reclassify_series_core(&db, sid, Classification::None).unwrap();

        assert_eq!(db.get_backlog_status(sid).unwrap(), None);
    }

    /// WatchedExternally -> None ("Ya no la he visto"): clears the flag so
    /// the row is unclassified again (reappears in future decks).
    #[test]
    fn reclassify_series_core_watched_externally_to_none() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "a");
        db.set_watched_externally(sid, true).unwrap();

        reclassify_series_core(&db, sid, Classification::None).unwrap();

        assert!(db.list_watched_externally().unwrap().iter().all(|s| s.id != sid));
    }

    /// WatchedExternally -> Want ("Mover a Quiero ver" from Ya vistas).
    #[test]
    fn reclassify_series_core_watched_externally_to_want() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "a");
        db.set_watched_externally(sid, true).unwrap();

        reclassify_series_core(&db, sid, Classification::Want).unwrap();

        assert!(db.list_watched_externally().unwrap().iter().all(|s| s.id != sid));
        assert_eq!(db.get_backlog_status(sid).unwrap().as_deref(), Some("want"));
    }

    /// Any -> WatchedExternally applies the flag and clears whatever else
    /// was set (defensive: reclassify always fully clears first).
    #[test]
    fn reclassify_series_core_want_to_watched_externally() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "a");
        db.set_backlog_status(sid, Some("want")).unwrap();

        reclassify_series_core(&db, sid, Classification::WatchedExternally).unwrap();

        assert_eq!(db.get_backlog_status(sid).unwrap(), None);
        assert!(db.list_watched_externally().unwrap().iter().any(|s| s.id == sid));
    }

    /// Reclassify is a pure local state move: it must never touch
    /// `episodes` rows (seen/unseen), even when unfollowing a series with
    /// watched history.
    #[test]
    fn reclassify_series_core_never_touches_episodes() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "a");
        db.set_followed(sid, true).unwrap();
        db.insert_episode(&crate::models::Episode {
            id: 0, series_id: sid, number: "1".into(), title: None,
            url: "e1".into(), released_at: None, seen: false,
            download_path: None, download_status: None,
        }).unwrap();
        db.set_seen_cascade(sid, "1", true).unwrap();

        reclassify_series_core(&db, sid, Classification::Want).unwrap();

        let eps = db.list_series_episodes(sid).unwrap();
        assert_eq!(eps.len(), 1);
        assert!(eps[0].seen, "episode seen state must survive a reclassify");
    }

    fn ep(number: &str) -> Episode {
        Episode {
            id: 0, series_id: 0, number: number.into(), title: None,
            url: format!("https://site.example/ep/{number}"), released_at: None, seen: false,
            download_path: None, download_status: None,
        }
    }

    /// The happy path still writes: slug/url/kind rewritten and every scraped
    /// episode inserted.
    #[test]
    fn apply_link_writes_relinks_and_inserts_episodes_for_a_live_row() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "anilist-77");

        let written = apply_link_writes(
            &db, sid, None, "anilist-77", "real-slug", "https://site.example/real-slug", None, Some("TV"),
            Some(&["Action".to_string()]), &[ep("1"), ep("2")], false,
        )
        .unwrap();

        assert!(written);
        assert_eq!(db.list_series_episodes(sid).unwrap().len(), 2);
        assert_eq!(db.get_series_url(sid).unwrap().as_deref(), Some("https://site.example/real-slug"));
    }

    /// Regression (orphan `episodes` rows): undo races the background link.
    /// The user swipes "Ya lo vi", the fire-and-forget `link_catalog_series`
    /// starts scraping, the user presses undo — which hard-deletes the series
    /// row — and only then does the scrape come back. Writing episodes now
    /// would leave rows in `episodes` whose `series_id` has no parent (the
    /// schema has no `ON DELETE CASCADE`), and the stats queries that read
    /// `episodes` without joining `series` would count them forever.
    #[test]
    fn apply_link_writes_is_a_silent_no_op_after_undo_deleted_the_row() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "anilist-88");

        // Exactly what `undo_last_swipe`/`undo_swipe_entry` do to the row.
        assert_eq!(db.undo_swipe_decision(sid).unwrap().as_deref(), Some("anilist-88"));
        assert!(!db.series_exists(sid).unwrap());

        let written = apply_link_writes(
            &db, sid, None, "anilist-88", "real-slug", "https://site.example/real-slug", None, Some("TV"),
            Some(&["Action".to_string()]), &[ep("1"), ep("2"), ep("3")], true,
        )
        .unwrap();

        assert!(!written, "the link must report that it wrote nothing");
        let orphans: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM episodes WHERE series_id=?1", [sid], |r| r.get(0))
            .unwrap();
        assert_eq!(orphans, 0, "orphan episode rows were inserted for a deleted series");
        let any_orphan: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM episodes e
                 WHERE NOT EXISTS (SELECT 1 FROM series s WHERE s.id = e.series_id)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(any_orphan, 0, "the episodes table must have no parentless rows at all");
        // The genre table has no cascade either.
        let genres: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM series_genres WHERE series_id=?1", [sid], |r| r.get(0))
            .unwrap();
        assert_eq!(genres, 0);
    }

    /// Linked series linking to a site preserves its existing AniList genres and kind
    /// (skip genre/kind writes).
    #[test]
    fn apply_link_writes_for_linked_series_preserves_existing_genres_and_kind() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "anilist-77");
        db.set_anilist_id(sid, 77).unwrap();
        db.set_kind(sid, "TV").unwrap();
        db.insert_series_genres(sid, &["Action".to_string(), "Adventure".to_string()]).unwrap();

        let written = apply_link_writes(
            &db, sid, Some(77), "anilist-77", "real-slug", "https://site.example/real-slug", None, None,
            None, &[ep("1"), ep("2")], false,
        )
        .unwrap();

        assert!(written);
        let genres = db.list_series_genres(sid).unwrap();
        assert_eq!(genres, vec!["Action".to_string(), "Adventure".to_string()]);
        let kind: String = db.conn.query_row("SELECT kind FROM series WHERE id=?1", [sid], |r| r.get(0)).unwrap();
        assert_eq!(kind, "TV");
    }

    /// Regression: rowid reuse after delete must not allow a stale link scrape
    /// to overwrite the new row that inherited the same id.
    #[test]
    fn apply_link_writes_is_silent_no_op_when_rowid_was_reused_by_different_series() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid_a = insert_test_series(&db, src, "anilist-1");
        db.set_anilist_id(sid_a, 1).unwrap();

        // sid_a was deleted (e.g. user undid swipe while scrape was in flight).
        db.delete_series(sid_a).unwrap();

        // Next swipe inserts a different series; SQLite reuses sid_a's rowid.
        let sid_b = insert_test_series(&db, src, "anilist-2");
        db.set_anilist_id(sid_b, 2).unwrap();
        assert_eq!(sid_b, sid_a, "SQLite must reuse the rowid of the deleted row");

        // Stale scrape for series 1 finishes and tries to write to sid_a.
        let written = apply_link_writes(
            &db,
            sid_a,
            Some(1),
            "anilist-1",
            "scraped-show-1",
            "https://site.example/scraped-show-1",
            None,
            Some("TV"),
            Some(&["Action".to_string()]),
            &[ep("1"), ep("2")],
            false,
        )
        .unwrap();

        assert!(!written, "stale link scrape must report that it wrote nothing");
        // Verify sid_b (the new series) was NOT touched:
        let episodes = db.list_series_episodes(sid_b).unwrap();
        assert_eq!(episodes.len(), 0, "episodes must not be written to reused rowid");
        let (slug, anilist_id): (String, Option<i64>) = db
            .conn
            .query_row("SELECT slug, anilist_id FROM series WHERE id=?1", [sid_b], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(slug, "anilist-2", "slug must not be overwritten by stale scrape");
        assert_eq!(anilist_id, Some(2), "anilist_id must remain that of the new series");
    }

    #[test]
    fn apply_promote_discarded_writes_updates_matching_row() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid = insert_test_series(&db, src, "show-a");
        db.set_backlog_status(sid, Some("discarded")).unwrap();

        let detail = SeriesDetail {
            genres: vec!["Sci-Fi".into()],
            kind: Some("TV".into()),
            synopsis: None,
        };
        let written = apply_promote_discarded_writes(&db, sid, None, "show-a", Some(&detail)).unwrap();
        assert!(written);
        assert_eq!(db.get_backlog_status(sid).unwrap().as_deref(), Some("want"));
        let genres = db.list_series_genres(sid).unwrap();
        assert_eq!(genres, vec!["Sci-Fi"]);
        let kind: String = db.conn.query_row("SELECT kind FROM series WHERE id=?1", [sid], |r| r.get(0)).unwrap();
        assert_eq!(kind, "TV");
    }

    #[test]
    fn apply_promote_discarded_writes_skips_when_rowid_reused() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
        let sid_a = insert_test_series(&db, src, "show-a");
        db.set_backlog_status(sid_a, Some("discarded")).unwrap();

        db.delete_series(sid_a).unwrap();

        let sid_b = insert_test_series(&db, src, "show-b");
        db.set_backlog_status(sid_b, Some("discarded")).unwrap();
        assert_eq!(sid_b, sid_a);

        let detail = SeriesDetail {
            genres: vec!["Sci-Fi".into()],
            kind: Some("TV".into()),
            synopsis: None,
        };
        // Stale scrape for show-a finishes:
        let written = apply_promote_discarded_writes(&db, sid_a, None, "show-a", Some(&detail)).unwrap();
        assert!(!written);
        // show-b remains discarded and has no genres:
        assert_eq!(db.get_backlog_status(sid_b).unwrap().as_deref(), Some("discarded"));
        assert!(db.list_series_genres(sid_b).unwrap().is_empty());
    }

    fn scanned(title: &str) -> Series {
        Series {
            id: 0,
            slug: title.to_lowercase().replace(' ', "-"),
            title: title.to_string(),
            url: format!("https://site.example/tv/{}/", title.to_lowercase().replace(' ', "-")),
            cover_url: None,
            is_airing: true,
            followed: false,
            next_episode_at: None,
            site_episode_count: None, next_episode_estimated: false,
        }
    }

    #[test]
    fn plan_carryover_matches_exact_title_and_returns_its_watermark() {
        let new_site = vec![scanned("Frieren Sub Español"), scanned("Totally Unrelated Show")];
        let followed = vec![("Frieren".to_string(), 12i64, None), ("Some Other".to_string(), 3, None)];
        let out = plan_carryover(&new_site, &vec![None; new_site.len()], &followed);
        // Only the Frieren card matches; it carries index 0 with watermark 12.
        assert_eq!(out, vec![(0usize, 12i64)]);
    }

    #[test]
    fn plan_carryover_does_not_carry_a_decoy_below_threshold() {
        let new_site = vec![scanned("Kaiju No. 8")];
        let followed = vec![("Monster Musume".to_string(), 5i64, None)];
        assert!(plan_carryover(&new_site, &vec![None; new_site.len()], &followed).is_empty());
    }

    #[test]
    fn plan_carryover_picks_the_best_of_several_followed_titles() {
        let new_site = vec![scanned("Overlord IV")];
        // A near-miss decoy and the true match; best_match must choose the
        // exact-after-normalization one and return ITS watermark (7), not the
        // decoy's.
        let followed = vec![
            ("Overlord".to_string(), 39i64, None),      // shorter, lower score
            ("Overlord IV".to_string(), 7i64, None),    // exact normalized match
        ];
        let out = plan_carryover(&new_site, &vec![None; new_site.len()], &followed);
        assert_eq!(out, vec![(0usize, 7i64)]);
    }

    /// The season-aware carryover: several rows on the newly-scanned site can clear
    /// MATCH_THRESHOLD against ONE followed title, because `matching::score`
    /// treats every season/part of a show as a ≥0.9 match by design and the
    /// sites split long-runners into one card per season/arc. A season-blind carry
    /// would carry a followed Season 1 onto a lone Season 4 row and cascade-mark
    /// it seen. Only exact/same-season matches clear `season_markers_compatible`.
    #[test]
    fn plan_carryover_carries_only_the_best_match_per_followed_title() {
        let new_site = vec![
            scanned("Overlord IV"),    // season variant, scores 0.9
            scanned("Overlord"),       // exact match, scores 1.0
            scanned("Overlord II"),    // another season variant, scores 0.9
        ];
        let followed = vec![("Overlord".to_string(), 39i64, None)];
        // Season variants alone must NOT carry onto an unmarked/season-1 followed title.
        assert!(plan_carryover(&[scanned("Overlord IV")], &[None], &followed).is_empty());
        assert!(plan_carryover(&[scanned("Overlord II")], &[None], &followed).is_empty());
        // Only the exact/same-season row carries in isolation.
        assert_eq!(
            plan_carryover(&[scanned("Overlord")], &[None], &followed),
            vec![(0usize, 39i64)]
        );
        let out = plan_carryover(&new_site, &vec![None; new_site.len()], &followed);
        assert_eq!(out, vec![(1usize, 39i64)], "only the exact 'Overlord' row carries");
    }

    #[test]
    fn plan_carryover_still_carries_ambiguous_season_naming_across_sites() {
        let final_s = scanned("Attack on Titan The Final Season");
        let followed = vec![("Attack on Titan Season 4".to_string(), 12i64, None)];
        assert_eq!(plan_carryover(std::slice::from_ref(&final_s), &[None], &followed), vec![(0usize, 12i64)]);
    }

    #[test]
    fn plan_carryover_carries_exact_season_variants_when_followed() {
        let s4 = scanned("Overlord IV");
        let followed_s4 = vec![("Overlord IV".to_string(), 7i64, None)];
        assert_eq!(
            plan_carryover(std::slice::from_ref(&s4), &[None], &followed_s4),
            vec![(0usize, 7i64)],
            "Overlord IV carries onto followed Overlord IV"
        );

        let s2 = scanned("Some Show 2nd Season");
        let followed_s2 = vec![("Some Show 2nd Season".to_string(), 15i64, None)];
        assert_eq!(
            plan_carryover(std::slice::from_ref(&s2), &[None], &followed_s2),
            vec![(0usize, 15i64)],
            "Some Show 2nd Season carries onto followed Some Show 2nd Season"
        );
    }

    /// The narrowing is per followed title, not global: two genuinely different
    /// followed shows still each carry onto their own best row, with their own
    /// watermarks.
    #[test]
    fn plan_carryover_still_carries_one_row_for_each_distinct_followed_title() {
        let new_site = vec![scanned("Frieren"), scanned("Bleach"), scanned("Bleach Sub Español")];
        let followed = vec![("Frieren".to_string(), 12i64, None), ("Bleach".to_string(), 4i64, None)];
        let out = plan_carryover(&new_site, &vec![None; new_site.len()], &followed);
        // Frieren -> index 0 (12); Bleach -> index 1, the exact row, not the
        // noise-suffixed duplicate at index 2 (both normalize to "bleach", a
        // 1.0 tie, so the earlier row wins deterministically).
        assert_eq!(out, vec![(0usize, 12i64), (1usize, 4i64)]);
    }

    #[test]
    fn plan_carryover_does_not_carry_across_a_season_only_the_slug_names() {
        // animeyt titles both seasons "Black Clover"; only the slug says season 2.
        let mut s2 = scanned("Black Clover");
        s2.slug = "black-clover-temporada-2".to_string();
        let followed = vec![("Black Clover".to_string(), 170i64, None)];
        assert!(plan_carryover(&[s2], &[None], &followed).is_empty());
        // The season-1 row (no slug marker) still carries.
        assert_eq!(plan_carryover(&[scanned("Black Clover")], &[None], &followed), vec![(0usize, 170i64)]);
    }

    #[test]
    fn plan_carryover_empty_when_nothing_followed_elsewhere() {
        let new_site = vec![scanned("Anything")];
        assert!(plan_carryover(&new_site, &vec![None; new_site.len()], &[] as &[(String, i64, Option<i64>)]).is_empty());
    }

    #[test]
    fn plan_carryover_vetoes_conflicting_anilist_ids() {
        let new_site = vec![scanned("Show X")];
        let followed = vec![("Show X".to_string(), 10i64, Some(100))];

        // new-site 200 vs followed 100 -> conflicting, must be empty
        assert!(plan_carryover(&new_site, &[Some(200)], &followed).is_empty());

        // new-site None vs followed 100 -> the library would show it twice
        assert!(plan_carryover(&new_site, &[None], &followed).is_empty());

        // Both 100 -> carried
        assert_eq!(
            plan_carryover(&new_site, &[Some(100)], &followed),
            vec![(0usize, 10i64)]
        );
    }

    /// A new main site is scanned: its rows are the shows the library has already, not new ones.
    #[test]
    fn the_rows_of_a_first_scan_join_the_shows_they_are() {
        use crate::db::test_support::*;
        let db = crate::db::Db::open(":memory:").unwrap();
        let a = db.upsert_source("AnimeYT", "a", "animeytx").unwrap();
        let b = db.upsert_source("TioAnime", "b", "tioanime").unwrap();
        for (id, title) in [(1, "Noble Skill"), (3, "Noble Skill Season 3"), (9, "Blue Flag")] {
            db.upsert_catalog_anime(&catalog_anime(id, title, &[]), 0).unwrap();
        }
        // This site calls every season the same.
        let third = db.upsert_series(a, &mk_airing("noble-skill-3", "Noble Skill", None)).unwrap();
        db.set_anilist_id(third, 3).unwrap();
        let blue = db.upsert_series(a, &mk_airing("blue-flag", "Blue Flag", None)).unwrap();
        db.set_anilist_id(blue, 9).unwrap();
        for id in [third, blue] {
            db.set_followed(id, true).unwrap();
        }
        let before = db.list_library().unwrap().len();

        let scanned = [mk_airing("noble-skill", "Noble Skill", None), mk_airing("blue-flag", "Blue Flag", None)];
        let ids: Vec<i64> = scanned.iter().map(|s| db.upsert_series(b, s).unwrap()).collect();
        let untouched = db.upsert_series(b, &mk_airing("other", "Noble Skill Season 3", None)).unwrap();
        let rows = db.catalog_titles_for_index().unwrap();
        let index = crate::matching::CatalogIndex::build(&rows);
        assert_eq!(db.link_scanned_rows(&ids, &index, rows).unwrap(), 2);
        let linked = db.anilist_ids_for_series(&[ids[0], ids[1], untouched]).unwrap();
        assert_eq!(linked, [Some(1), Some(9), None]);

        let followed = db.followed_titles_with_watermark(b).unwrap();
        let plan = plan_carryover(&scanned, &linked[..2], &followed);
        assert_eq!(plan, [(1, crate::db::Carried::Row(0))], "season 1 does not take the follow of season 3");
        for (at, seen) in plan {
            db.carry_follow(ids[at], seen).unwrap();
        }
        assert_eq!(db.list_library().unwrap().len(), before, "nothing new in the library");
    }

    #[test]
    fn long_vowels_written_with_a_macron_are_linked() {
        use crate::db::test_support::*;
        let db = crate::db::Db::open(":memory:").unwrap();
        let site = db.upsert_source("MonosChinos", "m", "monoschinos").unwrap();
        for (id, title) in [(1, "Shiotaiou no Satou-san ga Ore ni dake Amai"), (2, "Yuusha no Kuzu"), (3, "Yuusha no Kuzu 2")] {
            db.upsert_catalog_anime(&catalog_anime(id, title, &[]), 0).unwrap();
        }
        let titles = ["Shiotaiō no Satō-san ga Ore ni Dake Amai", "Yūsha no Kuzu Temporada 2", "Kōkō no Kuzu"];
        let ids: Vec<i64> = titles.iter().map(|t| db.upsert_series(site, &mk_airing(t, t, None)).unwrap()).collect();
        let rows = db.catalog_titles_for_index().unwrap();
        let index = crate::matching::CatalogIndex::build(&rows);
        db.link_scanned_rows(&ids, &index, rows).unwrap();
        assert_eq!(db.anilist_ids_for_series(&ids).unwrap(), [Some(1), Some(3), None]);
    }

    #[test]
    fn test_link_fallback_sites_excludes_active_and_orders_by_priority_and_reaches_the_unranked_sites() {
        let all_sites = crate::adapter::all_sites();
        assert!(all_sites.len() >= 8, "test assumes full 8-site registry");

        let active_site_id = "tioanime";
        let priority = vec![
            "aniwaves".to_string(),
            "jkanime".to_string(),
            "tioanime".to_string(),
        ];

        let fallbacks = link_fallback_sites(all_sites, active_site_id, &priority);

        // 1. Every other site is reachable, including the ones the user never ranked
        //    (the newest adapters sit at the END of the priority list).
        assert_eq!(fallbacks.len(), all_sites.len() - 1);
        for newest in ["aniwaves", "monoschinos"] {
            assert!(fallbacks.iter().any(|s| s.id == newest), "{newest} must be reachable");
        }

        // 2. Excludes active site
        assert!(fallbacks.iter().all(|s| s.id != "tioanime"));

        // 3. Orders by priority: aniwaves first, then jkanime
        assert_eq!(fallbacks[0].id, "aniwaves");
        assert_eq!(fallbacks[1].id, "jkanime");

        // 4. Unknown ids sort last in stable order (next site by all_sites order)
        let expected_third = all_sites
            .iter()
            .find(|s| s.id != "tioanime" && s.id != "aniwaves" && s.id != "jkanime")
            .unwrap();
        assert_eq!(fallbacks[2].id, expected_third.id);
    }

    #[test]
    fn link_search_queries_strip_the_season_so_substring_search_sites_still_answer() {
        // tioanime answers "Haikyuu!!" with seven entries but "Haikyuu!! 2nd Season" with none.
        let q = link_search_queries("HAIKYU!! 2nd Season", Some("Haikyuu!! 2nd Season"), Some("HAIKYU!! 2nd Season"));
        assert_eq!(q[0], "Haikyuu!! 2nd Season");
        assert!(q.iter().any(|x| x == "Haikyuu!!"), "romaji base missing: {q:?}");
        assert!(q.iter().any(|x| x == "HAIKYU!!") || q.len() >= 2, "english base missing: {q:?}");
        // no empty and no case-insensitive duplicates
        assert!(q.iter().all(|x| !x.is_empty()));
        let lower: std::collections::HashSet<String> = q.iter().map(|x| x.to_lowercase()).collect();
        assert_eq!(lower.len(), q.len());
    }

    #[test]
    fn link_search_queries_keep_the_colon_subtitle_round() {
        let q = link_search_queries(
            "JoJo no Kimyou na Bouken: Steel Ball Run",
            Some("JoJo no Kimyou na Bouken: Steel Ball Run"),
            None,
        );
        assert!(q.iter().any(|x| x == "Steel Ball Run"), "{q:?}");
    }

    #[test]
    fn link_search_queries_do_not_repeat_an_unmarked_title() {
        let q = link_search_queries("Monster", Some("Monster"), Some("Monster"));
        assert_eq!(q, vec!["Monster".to_string()]);
    }

    #[test]
    fn franchise_query_takes_the_name_before_the_colon_without_the_season() {
        assert_eq!(franchise_query("Haikyuu!!: Gomi Suteba no Kessen"), "Haikyuu!!");
        assert_eq!(franchise_query("Haikyuu!! 2nd Season"), "Haikyuu!!");
        assert_eq!(franchise_query("HAIKYU!! The Dumpster Battle"), "HAIKYU!! The Dumpster Battle");
        // a head that is too short to be a name ("Re") keeps the whole title
        assert_eq!(franchise_query("Re:Zero kara Hajimeru Isekai Seikatsu"), "Re:Zero kara Hajimeru Isekai Seikatsu");
    }

    #[test]
    fn fallback_sites_get_at_most_two_franchise_queries() {
        let q = link_fallback_queries(
            "HAIKYU!! The Dumpster Battle",
            Some("Haikyuu!!: Gomi Suteba no Kessen"),
            Some("HAIKYU!! The Dumpster Battle"),
        );
        assert_eq!(q, vec!["Haikyuu!!".to_string(), "HAIKYU!! The Dumpster Battle".to_string()]);
        assert!(q.len() <= LINK_FALLBACK_MAX_QUERIES);
        // a title with no marker and no colon costs a single search
        assert_eq!(link_fallback_queries("Monster", Some("Monster"), Some("Monster")), vec!["Monster".to_string()]);
    }

    #[test]
    fn active_site_queries_include_the_franchise_name_of_a_subtitled_movie() {
        let q = link_search_queries(
            "HAIKYU!! The Dumpster Battle",
            Some("Haikyuu!!: Gomi Suteba no Kessen"),
            Some("HAIKYU!! The Dumpster Battle"),
        );
        assert!(q.iter().any(|x| x == "Haikyuu!!"), "{q:?}");
    }
}
