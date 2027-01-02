use super::*;
use crate::error::AppError;
use tauri::{AppHandle, Emitter, Manager};
use std::sync::atomic::Ordering;
use crate::models::Series;
use crate::scraper_engine::fetch_page;
use crate::commands::follow::search_site;
use crate::commands::discover::to_candidates;
use rusqlite::OptionalExtension;

const FALLBACK_PACED: std::time::Duration = std::time::Duration::from_millis(2500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SiteOutcome {
    FoundEpisodes,
    DefinitiveMiss,
    TransientError,
}

pub(crate) fn decide_show_miss(outcomes: &[SiteOutcome]) -> bool {
    if outcomes.is_empty() {
        return false;
    }
    outcomes.iter().all(|&o| o == SiteOutcome::DefinitiveMiss)
}

pub fn spawn_episode_fallback(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run_episode_fallback(app).await {
            crate::file_log::warn(&format!("[fallback] episode fallback failed: {e}"));
        }
    });
}

async fn run_episode_fallback(app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    // Bail out early if a backfill is running (only one scraper at a time).
    // Do not block it by swapping `episode_backfill_running`.
    if state.episode_backfill_running.load(Ordering::SeqCst) {
        eprintln!("[fallback] skipped: the episode backfill is running");
        return Ok(());
    }

    // Use our own lock to prevent parallel fallback runs.
    if state.episode_fallback_running.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let _clear = crate::commands::follow::RunningGuard(&state.episode_fallback_running);

    let (_active_source_id, active_site_id, candidates) = state.with_db(|db| {
        let src = get_source_id(&state).map_err(AppError::Other)?;
        let site_id = get_active_site_id(&state);

        let now = chrono::Utc::now().timestamp();
        let candidates = db.shows_needing_episode_source(now)?;

        Ok((src, site_id, candidates))
    })?;

    if candidates.is_empty() {
        eprintln!("[fallback] no followed show needs another episode source");
        return Ok(());
    }
    eprintln!("[fallback] {} show(s) need an episode source (resolving up to 3)", candidates.len());

    let all_sites = crate::adapter::all_sites();

    // A candidate whose last attempt was under ATTEMPT_COOLDOWN_SECS ago goes to the back of
    // the line: a show that keeps failing (dead domain, Cloudflare) must not starve the rest.
    let now_ts = chrono::Utc::now().timestamp();
    let mut fresh: Vec<_> = Vec::new();
    let mut recent: Vec<_> = Vec::new();
    state.with_db(|db| {
        for c in candidates {
            if db.recently_attempted_episode_fallback(&c.canon_key, now_ts).unwrap_or(false) {
                recent.push(c);
            } else {
                fresh.push(c);
            }
        }
        Ok(())
    })?;
    fresh.extend(recent);
    for candidate in fresh.into_iter().take(3) {
        state.with_db(|db| {
            let _ = db.record_episode_fallback_attempt(&candidate.canon_key, now_ts);
            Ok(())
        })?;
        let mut found_episodes = false;
        let mut had_refetch_error = false;

        let priority = state.with_db(|db| {
            let known: Vec<&str> = all_sites.iter().map(|s| s.id).collect();
            Ok(db.get_site_priority(&known).unwrap_or_default())
        })?;

        let expected = state.with_db(|db| Ok(expected_episode_for_candidate(db, &candidate).unwrap_or(0)))?;

        // 1. For candidate with known_rows, FIRST refetch each known row of a site
        // other than the already-fresh ones, in site_priority order.
        if !candidate.known_rows.is_empty() {
            let rows = rows_to_refresh(&candidate.known_rows, &priority, &active_site_id);
            for (series_id, site_id, url) in rows {
                if crate::domain_breaker::is_open(&url) {
                    continue;
                }

                let a = match crate::adapter::adapter_for(&site_id) {
                    Some(adapter) => adapter,
                    None => continue,
                };

                let scraped = match fetch_page(&app, &url, a.episode_fetch_script(), |page| has_episodes(a, page)).await {
                    Ok(s) => {
                        crate::domain_breaker::record_success(&url);
                        s
                    }
                    Err(e) => {
                        crate::domain_breaker::record_failure(&url);
                        eprintln!("[fallback] refetch failed for {} on {}: {e}", candidate.title, site_id);
                        had_refetch_error = true;
                        tokio::time::sleep(FALLBACK_PACED).await;
                        continue;
                    }
                };

                let episodes = match a.parse_series(scraped.extra.as_deref().unwrap_or(&scraped.html)) {
                    Ok(e) => e,
                    Err(e) => {
                        eprintln!("[fallback] parse failed for {} on {}: {e}", candidate.title, site_id);
                        had_refetch_error = true;
                        tokio::time::sleep(FALLBACK_PACED).await;
                        continue;
                    }
                };

                state.with_db(|db| {
                    let _ = db.apply_episode_diff(series_id, None, &episodes);
                    let _ = db.sync_seen_progress_across_sites();
                    Ok(())
                })?;

                let current_max = state.with_db(|db| Ok(max_episode_for_candidate(db, &candidate).unwrap_or(0)))?;

                if expected > 0 && current_max >= expected {
                    found_episodes = true;
                    break;
                }

                tokio::time::sleep(FALLBACK_PACED).await;
            }
        }

        let mut outcomes = Vec::new();

        // 2. Only if still behind, continue with existing search over sites_to_try
        if !found_episodes {
            let titles = state.with_db(|db| Ok(ShowTitles::of(db, &candidate)?))?;

            // Get misses for this candidate
            let site_misses = state.with_db(|db| {
                let now = chrono::Utc::now().timestamp();
                let mut misses = Vec::new();
                for site in all_sites {
                    if db.has_recent_episode_fallback_site_miss(&candidate.canon_key, site.id, now).unwrap_or(false) {
                        misses.push(site.id.to_string());
                    }
                }
                Ok(misses)
            })?;

            let sites_to_try = next_sites_to_try(all_sites, &active_site_id, &site_misses, &priority);
            let sites_to_try: Vec<&crate::adapter::SiteInfo> = sites_to_try
                .into_iter()
                .filter(|s| !candidate.known_rows.iter().any(|(_, site_id, _)| site_id == s.id))
                .collect();

            for site in sites_to_try {
                let Some(outcome) = try_site(&app, &candidate, site, &titles).await else { continue };

                outcomes.push(outcome);

                eprintln!("[fallback] '{}' on {}: {:?}", candidate.title, site.id, outcome);
                if outcome == SiteOutcome::DefinitiveMiss {
                    let now = chrono::Utc::now().timestamp();
                    state.with_db(|db| {
                        let _ = db.record_episode_fallback_site_miss(&candidate.canon_key, site.id, now);
                        Ok(())
                    })?;
                }

                tokio::time::sleep(FALLBACK_PACED).await;

                if outcome == SiteOutcome::FoundEpisodes {
                    let current_max = state.with_db(|db| Ok(max_episode_for_candidate(db, &candidate).unwrap_or(0)))?;
                    if expected <= 0 || current_max >= expected {
                        found_episodes = true;
                        break;
                    }
                }
            }
        }

        if !found_episodes && should_record_group_miss(had_refetch_error, &outcomes, !candidate.known_rows.is_empty()) {
            let now = chrono::Utc::now().timestamp();
            state.with_db(|db| {
                let _ = db.record_episode_fallback_miss(&candidate.canon_key, now);
                Ok(())
            })?;
        }
    }

    Ok(())
}


/// The names a show is searched by.
struct ShowTitles {
    title: String,
    romaji: Option<String>,
    english: Option<String>,
}

impl ShowTitles {
    fn of(db: &crate::db::Db, candidate: &crate::db::EpisodeSourceCandidate) -> anyhow::Result<Self> {
        let known = match candidate.anilist_id {
            Some(id) => db.get_catalog_titles(id)?,
            None => None,
        };
        let (title, romaji, english) = known.unwrap_or((candidate.title.clone(), None, None));
        Ok(Self { title, romaji, english })
    }

    fn primary(&self) -> &str {
        self.romaji.as_deref().unwrap_or(&self.title)
    }
}

/// Look for `candidate` on one site and keep its episodes. `None`: the site was not asked
/// (no adapter, or its domain is failing).
async fn try_site(
    app: &AppHandle,
    candidate: &crate::db::EpisodeSourceCandidate,
    site: &crate::adapter::SiteInfo,
    titles: &ShowTitles,
) -> Option<SiteOutcome> {
    let a = crate::adapter::adapter_for(site.id)?;
    let mirrors = app
        .state::<AppState>()
        .with_db(|db| {
            Ok(mirrors_or_default(crate::commands::mirrors::load_mirrors(db, site.id), site.default_base_url))
        })
        .ok()?;
    if mirrors.first().is_some_and(|m| crate::domain_breaker::is_open(m)) {
        return None;
    }
    Some(find_on_site(app, candidate, site, titles, a, &mirrors).await)
}

/// The card of a search that is this show: by what was searched for, and failing that by its
/// other titles. When any of them names a later part, one that does not must not bring the first
/// season back: it only counts for a card that carries it word for word and that extends the
/// show's name ("X: Subtitle" for "X 2nd Season").
fn pick_card(cards: &[crate::matching::TitleCandidate], query: &str, others: &[&str]) -> Option<crate::matching::MatchResult> {
    use crate::matching::{fold_romanization, franchise_base, normalize_title, season_from_slug};
    let titles = || std::iter::once(query).chain(others.iter().copied());
    fn later_season(t: &str) -> Option<u32> {
        crate::matching::extract_season_number_from_title(t).filter(|n| *n >= 2)
    }
    let seasons: Vec<u32> = titles().filter_map(later_season).collect();
    let names_a_later_part = |t: &&str| {
        later_season(t).is_some()
            // "X 2" next to "X Season 2". With no title to repeat it, a number may be part of the name.
            || crate::matching::trailing_bare_digit_season(t).is_some_and(|n| seasons.contains(&n))
            || normalize_title(t).split_whitespace().any(|w| w == "final")
    };
    let (later, unmarked): (Vec<&str>, Vec<&str>) = titles().partition(names_a_later_part);
    let tried = if later.is_empty() { &unmarked } else { &later };
    if let Some(found) = tried.iter().find_map(|t| crate::matching::best_match_season_aware(&[t], cards)) {
        return Some(found);
    }
    // Folded, as the show's titles may not be romanized alike ("Haikyuu", "Haikyu").
    let bases: Vec<String> = later.iter().map(|t| fold_romanization(&franchise_base(&normalize_title(t)))).collect();
    let extends_a_base = |name: &str| {
        let name = fold_romanization(name);
        bases.iter().any(|base| name.strip_prefix(base.as_str()).is_some_and(|tail| tail.starts_with(' ')))
    };
    unmarked
        .iter()
        .map(|t| normalize_title(t))
        .filter(|name| extends_a_base(name))
        .find_map(|name| {
            let named = || cards.iter().enumerate().filter(|(_, c)| normalize_title(c.title) == name);
            named().find(|(_, c)| season_from_slug(c.url).is_some_and(|n| seasons.contains(&n))).or_else(|| named().next())
        })
        .map(|(index, _)| crate::matching::MatchResult { index, score: 1.0 })
}

async fn find_on_site(
    app: &AppHandle,
    candidate: &crate::db::EpisodeSourceCandidate,
    site: &crate::adapter::SiteInfo,
    titles: &ShowTitles,
    a: &dyn crate::adapter::SiteAdapter,
    mirrors: &[String],
) -> SiteOutcome {
    let state = app.state::<AppState>();
    let ShowTitles { title, romaji, english } = titles;
    let primary_query = titles.primary();
    let mut cards = match search_site(app, mirrors, primary_query, a).await {
        Ok(c) => c,
        // Cloudflare, network, "no web configured": the site may well have it.
        Err(_) => return SiteOutcome::TransientError,
    };

    let others: Vec<&str> = [Some(title), romaji.as_ref(), english.as_ref()].into_iter().flatten().map(String::as_str).collect();
    let mut best = pick_card(&to_candidates(&cards), primary_query, &others);
    if best.is_none() {
        if let Some(eng) = english {
            if !eng.eq_ignore_ascii_case(primary_query) {
                tokio::time::sleep(FALLBACK_PACED).await;
                if let Ok(c) = search_site(app, mirrors, eng, a).await {
                    cards = c;
                    best = pick_card(&to_candidates(&cards), primary_query, &others);
                }
            }
        }
    }

    if let Some(m) = best {
        let matched = cards[m.index].clone();

        let mut all_refs = vec![title.as_str()];
        if let Some(r) = romaji {
            all_refs.push(r.as_str());
        }
        if let Some(e) = english {
            all_refs.push(e.as_str());
        }

        // new_slug bound above
        let new_slug = crate::commands::scan::slug_from_url(&matched.url);
        if !crate::matching::season_markers_compatible_with_slug(&matched.title, &new_slug, &all_refs) {
            return SiteOutcome::DefinitiveMiss;
        }

        let is_live_action_db = crate::matching::is_live_action(title.as_str()) ||
            romaji.as_ref().map(|r| crate::matching::is_live_action(r.as_str())).unwrap_or(false) ||
            english.as_ref().map(|e| crate::matching::is_live_action(e.as_str())).unwrap_or(false);
        if crate::matching::is_live_action(&matched.title) != is_live_action_db {
            return SiteOutcome::DefinitiveMiss;
        }

        let matched_norm = crate::matching::normalize_title(&matched.title);
        let is_distinct = crate::matching::distinct_extension(&crate::matching::normalize_title(title.as_str()), &matched_norm) ||
            romaji.as_ref().map(|r| crate::matching::distinct_extension(&crate::matching::normalize_title(r.as_str()), &matched_norm)).unwrap_or(false) ||
            english.as_ref().map(|e| crate::matching::distinct_extension(&crate::matching::normalize_title(e.as_str()), &matched_norm)).unwrap_or(false);

        if is_distinct {
            return SiteOutcome::DefinitiveMiss;
        }

        // Match found, fetch episodes
        let scraped = match fetch_page(app, &matched.url, a.episode_fetch_script(), |page| has_episodes(a, page)).await {
            Ok(s) => s,
            Err(_) => return SiteOutcome::TransientError,
        };

        let episodes = match a.parse_series(scraped.extra.as_deref().unwrap_or(&scraped.html)) {
            Ok(e) => e,
            Err(_) => return SiteOutcome::TransientError,
        };

        if episodes.is_empty() {
            return SiteOutcome::DefinitiveMiss; // Skip if still 0 episodes
        }

        let (detail, kind) = if candidate.anilist_id.is_some() {
            (None, matched.kind.clone())
        } else {
            let d = match a.parse_series_detail(&scraped.html) {
                Ok(d) => d,
                Err(_) => return SiteOutcome::TransientError,
            };
            let k = d.kind.clone().unwrap_or(matched.kind.clone());
            (Some(d), k)
        };

        // new_slug bound above

        let is_releasing = if let Some(al_id) = candidate.anilist_id {
            // Poisoned lock: same as a failed query (status None -> false).
            state
                .with_db(|db| {
                    let status: Option<String> = db.conn.query_row("SELECT status FROM anilist_catalog WHERE id=?1", [al_id], |r| r.get(0)).ok();
                    Ok(status.as_deref() == Some("RELEASING") || status.as_deref() == Some("HIATUS"))
                })
                .unwrap_or_else(|e| {
                    crate::file_log::warn(&format!("[fallback] releasing-status lookup skipped: {e}"));
                    false
                })
        } else { false };

        // Poisoned lock: same as a failed DB step.
        let step_result = state.with_db(|db| {
            let step = ResolverStep {
                site,
                mirrors,
                matched: &matched,
                candidate,
                detail: detail.as_ref(),
                episodes: &episodes,
                new_slug: &new_slug,
                kind: &kind,
                is_releasing,
            };
            Ok(perform_resolver_db_step(db, &step))
        });
        let (target_id, written) = match step_result {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => return SiteOutcome::TransientError,
            Err(e) => {
                crate::file_log::warn(&format!("[fallback] resolver DB step skipped: {e}"));
                return SiteOutcome::TransientError;
            }
        };

        if written {
            // Poisoned lock: skip the carried-seen step (episodes are already written).
            if let Err(e) = state.with_db(|db| {
                if let Some(n) = db.take_carried_seen_number(target_id).unwrap_or(None) {
                    let matched_season = crate::matching::effective_season(&matched.title, &new_slug);
                    let cand_season = crate::matching::effective_season(&candidate.title, "");
                    if !matches!((matched_season, cand_season), (Some(a), Some(b)) if a != b) {
                        let _ = db.set_seen_undated(target_id, &n.to_string());
                    }
                }
                let _ = db.apply_watch_dates(target_id);
                let _ = db.sync_seen_progress_across_sites();
                Ok(())
            }) {
                crate::file_log::warn(&format!("[fallback] carried-seen step skipped: {e}"));
            }
            return SiteOutcome::FoundEpisodes;
        }
        SiteOutcome::TransientError
    } else {
        SiteOutcome::DefinitiveMiss
    }
}

/// Longest the "choose site" menu waits for one site.
const ON_DEMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(25);

/// How long a site's stored list of a show is trusted when it lacks the episode: only the active
/// site is refreshed, so the lists of the others get old.
const STALE_LIST_SECS: i64 = 30 * 60;

/// The show of `episode_id` and the sites it could also be on: those that do not have the
/// episode, unless their list was just read or they already missed the show in the last days.
fn sites_to_ask(
    db: &crate::db::Db,
    episode_id: i64,
    active_site_id: &str,
    now: i64,
) -> anyhow::Result<Option<(crate::db::EpisodeSourceCandidate, Vec<&'static crate::adapter::SiteInfo>)>> {
    let Some((series_id, title)) = db
        .conn
        .query_row(
            "SELECT s.id, s.title FROM episodes e JOIN series s ON s.id = e.series_id WHERE e.id=?1",
            [episode_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let Some(canon_key) = db.canonical_group_keys()?.remove(&series_id) else { return Ok(None) };
    let mut anilist_id = None;
    let mut taken: Vec<String> = crate::commands::seen::assemble_episode_sources(db, episode_id)
        .map_err(anyhow::Error::msg)?
        .into_iter()
        .map(|s| s.site_id)
        .collect();
    for id in db.canonical_series_ids(series_id)? {
        let (al, site, episodes): (Option<i64>, Option<String>, bool) = db.conn.query_row(
            "SELECT s.anilist_id, so.site_id, EXISTS(SELECT 1 FROM episodes e WHERE e.series_id = s.id)
             FROM series s LEFT JOIN sources so ON so.id = s.source_id WHERE s.id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        anilist_id = anilist_id.or(al);
        if let (Some(site), true) = (site, episodes) {
            if db.last_checked_age_secs(id)?.is_some_and(|age| age < STALE_LIST_SECS) {
                taken.push(site);
            }
        }
    }
    let all = crate::adapter::all_sites();
    for site in all {
        if db.has_recent_episode_fallback_site_miss(&canon_key, site.id, now)? {
            taken.push(site.id.to_string());
        }
    }
    let known: Vec<&str> = all.iter().map(|s| s.id).collect();
    let priority = db.get_site_priority(&known)?;
    let sites = next_sites_to_try(all, active_site_id, &taken, &priority);
    Ok(Some((crate::db::EpisodeSourceCandidate { canon_key, anilist_id, title, known_rows: Vec::new() }, sites)))
}

/// Ask every other site for the show of an episode, all at once, and return the sites it can
/// be watched on. `episode-sources` (the episode id) is emitted as each one is found.
#[tauri::command]
pub async fn find_episode_sources(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    episode_id: i64,
) -> Result<Vec<crate::commands::EpisodeSource>, String> {
    use std::collections::HashSet;
    use std::sync::{LazyLock, Mutex};
    static RUNNING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

    let active = get_active_site_id(&state);
    let now = chrono::Utc::now().timestamp();
    let found = state.with_db(|db| {
        let Some((candidate, sites)) = sites_to_ask(db, episode_id, &active, now)? else { return Ok(None) };
        let titles = ShowTitles::of(db, &candidate)?;
        Ok(Some((candidate, titles, sites)))
    })?;
    if let Some((candidate, titles, sites)) = found {
        let key = candidate.canon_key.clone();
        if RUNNING.lock().unwrap_or_else(|e| e.into_inner()).insert(key.clone()) {
            let show = std::sync::Arc::new((candidate, titles));
            let mut tasks = tokio::task::JoinSet::new();
            for site in sites {
                let (app, show) = (app.clone(), show.clone());
                tasks.spawn(async move {
                    let outcome = tokio::time::timeout(ON_DEMAND_TIMEOUT, try_site(&app, &show.0, site, &show.1)).await;
                    (site.id, outcome.ok().flatten())
                });
            }
            while let Some(done) = tasks.join_next().await {
                let Ok((site_id, outcome)) = done else { continue };
                match outcome {
                    Some(SiteOutcome::FoundEpisodes) => {
                        let _ = app.emit("episode-sources", episode_id);
                    }
                    Some(SiteOutcome::DefinitiveMiss) => {
                        let _ = state.with_db(|db| Ok(db.record_episode_fallback_site_miss(&key, site_id, now)?));
                    }
                    _ => {}
                }
            }
            RUNNING.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
        }
    }
    crate::commands::episode_sources(state, episode_id).await
}

struct ResolverStep<'a> {
    site: &'a crate::adapter::SiteInfo,
    mirrors: &'a [String],
    matched: &'a crate::models::FinishedCard,
    candidate: &'a crate::db::EpisodeSourceCandidate,
    detail: Option<&'a crate::models::SeriesDetail>,
    episodes: &'a [crate::models::Episode],
    new_slug: &'a str,
    kind: &'a str,
    is_releasing: bool,
}

fn perform_resolver_db_step(
    db: &crate::db::Db,
    step: &ResolverStep<'_>,
) -> anyhow::Result<(i64, bool)> {
    // The search takes seconds: a show unfollowed meanwhile must not come back.
    if let Some(id) = step.candidate.anilist_id {
        let dropped: bool = db.conn.query_row(
            "SELECT COUNT(*) > 0 AND SUM(followed) = 0 FROM series WHERE anilist_id=?1",
            [id],
            |r| Ok(r.get::<_, Option<bool>>(0)?.unwrap_or(false)),
        )?;
        if dropped {
            return Ok((0, false));
        }
    }
    let site_source_id = match db.get_source_id_for_site(step.site.id)? {
        Some(id) => id,
        None => {
            let working = step.mirrors.iter().find(|m| step.matched.url.starts_with(*m)).cloned().unwrap_or_else(|| step.site.default_base_url.to_string());
            db.upsert_source(step.site.name, &working, step.site.id)?
        }
    };

    // To prevent clobbering, we'll fetch existing row if any.
    // upsert_series uses title fallback, so we just use upsert_series but with the existing is_airing/next_episode_at/site_episode_count.
    // Wait, SQLite doesn't export the title fallback easily, let's just do query_row.
    let existing_id: Option<i64> = db.conn.query_row(
        "SELECT id FROM series WHERE source_id=?1 AND slug=?2",
        (site_source_id, step.new_slug),
        |r| r.get(0),
    ).optional()?;

    let (is_airing, next_episode_at, site_episode_count, next_episode_estimated) = if let Some(id) = existing_id {
        db.conn.query_row(
            "SELECT is_airing, next_episode_at, site_episode_count, next_episode_estimated FROM series WHERE id=?1",
            [id],
            |r| Ok((r.get::<_, i64>(0)? != 0, r.get::<_, Option<i64>>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, i64>(3)? != 0)),
        )?
    } else {
        (step.is_releasing, None, None, false)
    };

    let series = Series {
        id: 0,
        slug: step.new_slug.to_string(),
        title: step.matched.title.clone(),
        url: step.matched.url.clone(),
        cover_url: step.matched.poster_url.clone(),
        is_airing,
        followed: true, // we force followed since it's canonical
        next_episode_at,
        site_episode_count,
        next_episode_estimated,
    };

    // The fallback re-upserts a row the site's airing listing did not necessarily show; keep
    // `last_listed_at` as the last real scan left it so the status sync's grace window is honest.
    let prev_listed: Option<i64> = match existing_id {
        Some(id) => db.conn.query_row("SELECT last_listed_at FROM series WHERE id=?1", [id], |r| r.get(0))?,
        None => None,
    };
    let sid = db.upsert_series(site_source_id, &series)?;
    db.conn.execute("UPDATE series SET last_listed_at=?1 WHERE id=?2", (prev_listed, sid))?;
    if let Some(al_id) = step.candidate.anilist_id {
        let _ = db.set_anilist_id(sid, al_id);
    }

    let kind_to_write = if let Some(al_id) = step.candidate.anilist_id {
        db.conn
            .query_row("SELECT format FROM anilist_catalog WHERE id=?1", [al_id], |r| r.get(0))
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                db.conn
                    .query_row("SELECT COALESCE(kind, '') FROM series WHERE id=?1", [sid], |r| r.get(0))
                    .unwrap_or_default()
            })
    } else {
        step.kind.to_string()
    };

    db.relink_series(sid, step.new_slug, &step.matched.url, step.matched.poster_url.as_deref(), &kind_to_write)?;
    if step.candidate.anilist_id.is_none() {
        if let Some(detail) = step.detail {
            db.replace_series_genres(sid, &detail.genres)?;
        }
    }
    db.apply_episode_diff(sid, None, step.episodes)?;
    db.set_followed_canonical(sid, true)?;

    Ok((sid, true))
}

pub(crate) fn next_sites_to_try<'a>(
    all_sites: &'a [crate::adapter::SiteInfo],
    active_site_id: &str,
    misses: &[String],
    priority: &[String],
) -> Vec<&'a crate::adapter::SiteInfo> {
    let mut sites: Vec<&'a crate::adapter::SiteInfo> = all_sites
        .iter()
        .filter(|s| s.id != active_site_id && !misses.iter().any(|m| m == s.id))
        .collect();
    sites.sort_by_key(|s| {
        priority
            .iter()
            .position(|p| p == s.id)
            .unwrap_or(usize::MAX)
    });
    sites
}

pub(crate) fn mirrors_or_default(loaded: Result<Vec<String>, String>, default_url: &str) -> Vec<String> {
    match loaded {
        Ok(v) if !v.is_empty() => v,
        _ => vec![default_url.to_string()],
    }
}

/// The addresses to read a page of `site_id` from. Only the main site and a switched-to one save
/// theirs; a show linked on another site is read from that site's default.
pub(crate) fn mirrors_of_site(db: &Db, site_id: &str) -> Vec<String> {
    let info = crate::adapter::all_sites().iter().find(|s| s.id == site_id);
    mirrors_or_default(crate::commands::mirrors::load_mirrors(db, site_id), info.map_or("", |s| s.default_base_url))
}

pub(crate) fn rows_to_refresh(
    known_rows: &[(i64, String, String)],
    priority: &[String],
    active_site: &str,
) -> Vec<(i64, String, String)> {
    let mut seen_sites = std::collections::HashSet::new();
    let mut candidate_rows = Vec::new();

    // Highest id first: split-arc shows keep several rows per site and the newest arc is the
    // one that can hold the missing episode.
    let mut newest_first: Vec<&(i64, String, String)> = known_rows.iter().collect();
    newest_first.sort_by_key(|row| std::cmp::Reverse(row.0));
    for row in newest_first {
        if row.1 == active_site {
            continue;
        }
        if seen_sites.insert(row.1.clone()) {
            candidate_rows.push(row.clone());
        }
    }

    candidate_rows.sort_by_key(|row| {
        priority
            .iter()
            .position(|p| p == &row.1)
            .unwrap_or(usize::MAX)
    });

    candidate_rows
}

pub(crate) fn should_record_group_miss(
    had_refetch_error: bool,
    outcomes: &[SiteOutcome],
    has_known_rows: bool,
) -> bool {
    if had_refetch_error {
        return false;
    }
    if outcomes.is_empty() {
        return has_known_rows;
    }
    decide_show_miss(outcomes)
}

fn max_episode_for_candidate(
    db: &crate::db::Db,
    candidate: &crate::db::EpisodeSourceCandidate,
) -> rusqlite::Result<i64> {
    let mut max_ep: i64 = 0;
    if let Some(al_id) = candidate.anilist_id {
        let ep: i64 = db.conn.query_row(
            "SELECT COALESCE(MAX(CAST(e.number AS INTEGER)), 0)
             FROM episodes e
             JOIN series s ON s.id = e.series_id
             WHERE s.anilist_id = ?1",
            [al_id],
            |r| r.get(0),
        )?;
        max_ep = max_ep.max(ep);
    }
    for (sid, _, _) in &candidate.known_rows {
        let ep: i64 = db.conn.query_row(
            "SELECT COALESCE(MAX(CAST(number AS INTEGER)), 0) FROM episodes WHERE series_id = ?1",
            [sid],
            |r| r.get(0),
        )?;
        max_ep = max_ep.max(ep);
    }
    Ok(max_ep)
}

fn expected_episode_for_candidate(
    db: &crate::db::Db,
    candidate: &crate::db::EpisodeSourceCandidate,
) -> Option<i64> {
    let al_id = candidate.anilist_id?;
    let next_ep: Option<i64> = db.conn.query_row(
        "SELECT next_episode FROM anilist_catalog WHERE id = ?1",
        [al_id],
        |r| r.get(0),
    ).ok().flatten();
    next_ep.map(|n| n - 1).filter(|&exp| exp > 0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sequel_query_picks_the_sequel_card_and_not_the_first_season() {
        let card = |title| crate::matching::TitleCandidate { title, url: "" };
        let pick = |cards: &[_], query, others: &[&str]| super::pick_card(cards, query, others).map(|m| m.index);
        let both = [card("Jigokuraku"), card("Jigokuraku Season 2")];
        assert_eq!(pick(&both, "Jigokuraku 2nd Season", &[]), Some(1));
        // Only another of the show's titles names the season.
        let third = [card("Jigokuraku Season 3")];
        assert_eq!(pick(&third, "Jigokuraku", &["Jigokuraku Season 3"]), Some(0));
        // A title without the season must not bring the first one back.
        assert_eq!(pick(&[card("Jigokuraku")], "Jigokuraku 2nd Season", &["Jigokuraku"]), None);
    }

    #[test]
    fn a_bare_number_in_the_query_is_the_season_the_card_names() {
        let pick = |title, url, query| super::pick_card(&[crate::matching::TitleCandidate { title, url }], query, &[]).map(|m| m.index);
        let query = "Kono Subarashii Sekai ni Shukufuku wo! 2";
        assert_eq!(pick("Kono Subarashii Sekai ni Shukufuku wo! Season 2", "", query), Some(0));
        assert_eq!(pick("Kono Subarashii Sekai ni Shukufuku wo! Temporada 2", "", query), Some(0));
        let url = "https://x.test/kono-subarashii-sekai-ni-shukufuku-wo-temporada-2";
        assert_eq!(pick(query, url, query), Some(0));
        assert_eq!(pick("Kono Subarashii Sekai ni Shukufuku wo! Season 3", "", query), None);
        // A number that is part of the name is no season.
        assert_eq!(pick("Mob Psycho 100 Season 2", "", "Mob Psycho 100"), None);
        assert_eq!(pick("Steins;Gate Season 2", "", "Steins;Gate 0"), None);
        assert_eq!(pick("Kono Subarashii Sekai ni Shukufuku wo! Season 2", "", "Kono Subarashii Sekai ni Shukufuku wo! Movie 2"), None);
    }

    #[test]
    fn a_number_that_repeats_the_named_season_is_that_season_too() {
        let card = |title| crate::matching::TitleCandidate { title, url: "" };
        let pick = |cards: &[_]| {
            super::pick_card(cards, "Boku no Hero Academia 2", &["My Hero Academia Season 2"]).map(|m| m.index)
        };
        assert_eq!(pick(&[card("Boku no Hero Academia"), card("Boku no Hero Academia 2")]), Some(1));
        assert_eq!(pick(&[card("Boku no Hero Academia Temporada 2")]), Some(0));
        assert_eq!(pick(&[card("Boku no Hero Academia")]), None);
    }

    #[test]
    fn a_title_that_names_the_season_goes_before_the_one_that_does_not() {
        let card = |title| crate::matching::TitleCandidate { title, url: "" };
        let pick = |cards: &[_], query, others: &[&str]| super::pick_card(cards, query, others).map(|m| m.index);
        let both = [card("Jigokuraku"), card("Jigokuraku Season 3")];
        assert_eq!(pick(&both, "Jigokuraku", &["Jigokuraku Season 3"]), Some(1));
        assert_eq!(pick(&both[..1], "Jigokuraku", &["Jigokuraku Season 3"]), None);
    }

    #[test]
    fn a_name_of_its_own_is_accepted_when_a_card_carries_it_exactly() {
        let card = |title| crate::matching::TitleCandidate { title, url: "" };
        let pick = |cards: &[_], query, others: &[&str]| super::pick_card(cards, query, others).map(|m| m.index);
        let cards = [card("Jigokuraku"), card("Jigokuraku: Paradise")];
        assert_eq!(pick(&cards, "Jigokuraku 2nd Season", &["Jigokuraku: Paradise"]), Some(1));
        // Another name altogether may just as well be the first season's.
        assert_eq!(pick(&[card("Hell's Paradise")], "Jigokuraku 2nd Season", &["Hell's Paradise"]), None);
        // The two names may be romanized in different ways.
        let koukou = "Haikyuu!!: Karasuno Koukou VS Shiratorizawa Gakuen Koukou";
        assert_eq!(pick(&[card("Haikyuu!!"), card(koukou)], koukou, &["HAIKYU!! 3rd Season"]), Some(1));
        // Of two cards with that name, the one whose address is of the season.
        let same = |url| crate::matching::TitleCandidate { title: "Jigokuraku: Paradise", url };
        let two = [same("https://x.test/jigokuraku-paradise"), same("https://x.test/jigokuraku-paradise-temporada-2")];
        assert_eq!(pick(&two, "Jigokuraku 2nd Season", &["Jigokuraku: Paradise"]), Some(1));
    }

    #[test]
    fn a_site_that_never_saved_mirrors_is_read_from_its_default_address() {
        let db = crate::db::Db::open(":memory:").unwrap();
        assert_eq!(super::mirrors_of_site(&db, "monoschinos"), ["https://monoschinos.st"]);
    }

    use super::*;
    use crate::adapter::SiteInfo;

    fn site(id: &'static str, default_base_url: &'static str) -> SiteInfo {
        SiteInfo { id, default_base_url, ..crate::adapter::tioanime::SITE }
    }

    #[test]
    fn asks_only_the_sites_that_may_add_a_source() {
        let db = crate::db::Db::open(":memory:").unwrap();
        let add = |site: &str, slug: &str, episodes: bool| {
            let src = db.upsert_source(site, &format!("https://{site}.test"), site).unwrap();
            db.conn
                .execute(
                    "INSERT INTO series (source_id, slug, title, url, followed, anilist_id) VALUES (?1, ?2, 'Frieren', 'u', 1, 7)",
                    (src, slug),
                )
                .unwrap();
            let id = db.conn.last_insert_rowid();
            if episodes {
                db.conn.execute("INSERT INTO episodes (series_id, number, url) VALUES (?1, '1', ?2)", (id, slug)).unwrap();
            }
            id
        };
        let first = add("tioanime", "a", true);
        let second = add("jkanime", "b", true);
        add("animeflv", "c", false);
        let episode: i64 =
            db.conn.query_row("SELECT id FROM episodes WHERE series_id=?1", [first], |r| r.get(0)).unwrap();
        let ids = |db: &crate::db::Db, now: i64| {
            let (show, sites) = sites_to_ask(db, episode, "tioanime", now).unwrap().unwrap();
            assert_eq!(show.anilist_id, Some(7));
            sites.iter().map(|s| s.id).collect::<Vec<_>>()
        };
        let asked = ids(&db, 1_000);
        assert!(!asked.contains(&"tioanime") && !asked.contains(&"jkanime"));
        assert!(asked.contains(&"animeflv") && asked.contains(&"gogoanime"));
        let key = db.canonical_group_keys().unwrap().remove(&first).unwrap();
        db.record_episode_fallback_site_miss(&key, "gogoanime", 1_000).unwrap();
        assert!(!ids(&db, 1_001).contains(&"gogoanime"));
        assert!(sites_to_ask(&db, 999_999, "tioanime", 0).unwrap().is_none());

        // An episode only one site has: the other list may be old, so it is read again, once.
        db.conn.execute("INSERT INTO episodes (series_id, number, url) VALUES (?1, '2', 'a2')", [first]).unwrap();
        let newer = db.conn.last_insert_rowid();
        let asks_jkanime = || {
            let (_, sites) = sites_to_ask(&db, newer, "tioanime", 1_000).unwrap().unwrap();
            sites.iter().any(|s| s.id == "jkanime")
        };
        assert!(asks_jkanime());
        db.set_last_checked_at(second).unwrap();
        assert!(!asks_jkanime());
    }

    #[test]
    fn test_next_sites_to_try_skips_active_and_misses() {
        let sites = vec![
            site("a", ""),
            site("b", ""),
            site("c", ""),
            site("d", ""),
        ];

        // Active is "b", misses is ["d"]
        let to_try = next_sites_to_try(&sites, "b", &["d".to_string()], &[]);

        let ids: Vec<&str> = to_try.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["a", "c"]);
    }

    #[test]
    fn test_next_sites_to_try_orders_by_priority() {
        let sites = vec![
            site("a", ""),
            site("b", ""),
            site("c", ""),
            site("d", ""),
        ];
        let priority = vec!["d".to_string(), "c".to_string(), "a".to_string(), "b".to_string()];
        let to_try = next_sites_to_try(&sites, "b", &["d".to_string()], &priority);
        let ids: Vec<&str> = to_try.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["c", "a"]);
    }

    #[test]
    fn test_next_sites_to_try_empty_priority_uses_registry_order() {
        let sites = vec![
            site("a", ""),
            site("b", ""),
            site("c", ""),
            site("d", ""),
        ];
        let to_try = next_sites_to_try(&sites, "b", &["d".to_string()], &[]);
        let ids: Vec<&str> = to_try.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["a", "c"]);
    }

    #[test]
    fn test_next_sites_to_try_site_missing_from_priority_goes_last() {
        let sites = vec![
            site("a", ""),
            site("b", ""),
            site("c", ""),
            site("d", ""),
        ];
        let priority = vec!["c".to_string()];
        let to_try = next_sites_to_try(&sites, "b", &[], &priority);
        let ids: Vec<&str> = to_try.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["c", "a", "d"]);
    }

    #[test]
    fn test_next_sites_to_try_never_returns_active_or_misses_even_with_high_priority() {
        let sites = vec![
            site("a", ""),
            site("b", ""),
            site("c", ""),
            site("d", ""),
        ];
        let priority = vec!["b".to_string(), "c".to_string(), "d".to_string(), "a".to_string()];
        let to_try = next_sites_to_try(&sites, "b", &["c".to_string()], &priority);
        let ids: Vec<&str> = to_try.iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["d", "a"]);
    }

    #[test]
    fn test_mirrors_or_default() {
        assert_eq!(mirrors_or_default(Ok(vec!["a".to_string(), "b".to_string()]), "def"), vec!["a", "b"]);
        assert_eq!(mirrors_or_default(Ok(vec![]), "def"), vec!["def"]);
        assert_eq!(mirrors_or_default(Err("err".to_string()), "def"), vec!["def"]);
    }

    #[test]
    fn test_perform_resolver_db_step_reuses_source_and_does_not_clobber() {
        let db = Db::open(":memory:").unwrap();

        let site = site("testsite", "https://test.com");
        let mirrors = vec!["https://custom.test.com".to_string(), "https://test.com".to_string()];

        // Setup existing source with custom URL
        db.upsert_source("TestSite", "https://custom.test.com", "testsite").unwrap();

        // Setup existing series with some scan-owned fields
        let src_id = db.get_source_id_for_site("testsite").unwrap().unwrap();
        let existing = Series {
            id: 0,
            slug: "test-show".into(),
            title: "Test Show".into(),
            url: "https://custom.test.com/test-show".into(),
            cover_url: None,
            is_airing: true, // Will test that this is NOT overwritten by is_releasing = false
            followed: false,
            next_episode_at: Some(12345), // Should not be clobbered
            site_episode_count: Some(10), next_episode_estimated: false, // Should not be clobbered
        };
        db.upsert_series(src_id, &existing).unwrap();

        let matched = crate::models::FinishedCard {
            title: "Test Show".into(),
            url: "https://custom.test.com/test-show".into(),
            poster_url: None,
            kind: "TV".into(),
            matched_genre: None,
        };

        let candidate = crate::db::EpisodeSourceCandidate {
            canon_key: "test-show".into(),
            anilist_id: Some(999),
            title: "Test Show".into(),
            known_rows: vec![],
        };

        let detail = crate::models::SeriesDetail { genres: vec!["Action".into()], kind: Some("TV".into()), synopsis: None };
        let episodes = vec![];

        let step = ResolverStep {
            site: &site,
            mirrors: &mirrors,
            matched: &matched,
            candidate: &candidate,
            detail: Some(&detail),
            episodes: &episodes,
            new_slug: "test-show",
            kind: "TV",
            is_releasing: false,
        };
        let (sid, written) = perform_resolver_db_step(&db, &step).unwrap();

        assert!(written);

        // Check source wasn't duplicated (only one source row should exist)
        let source_count: i64 = db.conn.query_row("SELECT count(*) FROM sources", [], |r| r.get(0)).unwrap();
        assert_eq!(source_count, 1);

        // Linked candidate: site genres are not written (AniList source of truth)
        let site_genres_count: i64 = db.conn.query_row("SELECT count(*) FROM series_genres WHERE series_id=?1", [sid], |r| r.get(0)).unwrap();
        assert_eq!(site_genres_count, 0, "linked series must not have site genres written");

        // Check scan-owned fields weren't clobbered
        let (is_airing, next, count): (i64, Option<i64>, Option<i64>) = db.conn.query_row(
            "SELECT is_airing, next_episode_at, site_episode_count FROM series WHERE id=?1",
            [sid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        ).unwrap();

        assert_eq!(is_airing, 1);
        assert_eq!(next, Some(12345));
        assert_eq!(count, Some(10));
    }

    #[test]
    fn test_perform_resolver_db_step_writes_genres_for_unlinked_candidate() {
        let db = Db::open(":memory:").unwrap();

        let site = site("testsite", "https://test.com");
        let mirrors = vec!["https://test.com".to_string()];

        let matched = crate::models::FinishedCard {
            title: "Unlinked Show".into(),
            url: "https://test.com/unlinked-show".into(),
            poster_url: None,
            kind: "OVA".into(),
            matched_genre: None,
        };

        let candidate = crate::db::EpisodeSourceCandidate {
            canon_key: "unlinked-show".into(),
            anilist_id: None,
            title: "Unlinked Show".into(),
            known_rows: vec![],
        };

        let detail = crate::models::SeriesDetail { genres: vec!["Sci-Fi".into()], kind: Some("OVA".into()), synopsis: None };
        let episodes = vec![];

        let step = ResolverStep {
            site: &site,
            mirrors: &mirrors,
            matched: &matched,
            candidate: &candidate,
            detail: Some(&detail),
            episodes: &episodes,
            new_slug: "unlinked-show",
            kind: "OVA",
            is_releasing: false,
        };
        let (sid, written) = perform_resolver_db_step(&db, &step).unwrap();

        assert!(written);
        assert_eq!(db.list_series_genres(sid).unwrap(), vec!["Sci-Fi".to_string()]);
        let kind: String = db.conn.query_row("SELECT kind FROM series WHERE id=?1", [sid], |r| r.get(0)).unwrap();
        assert_eq!(kind, "OVA");
    }

    #[test]
    fn test_decide_show_miss_logic() {
        assert!(!decide_show_miss(&[]));
        assert!(decide_show_miss(&[SiteOutcome::DefinitiveMiss]));
        assert!(decide_show_miss(&[SiteOutcome::DefinitiveMiss, SiteOutcome::DefinitiveMiss]));
        assert!(!decide_show_miss(&[SiteOutcome::DefinitiveMiss, SiteOutcome::TransientError]));
        assert!(!decide_show_miss(&[SiteOutcome::TransientError]));
        assert!(!decide_show_miss(&[SiteOutcome::FoundEpisodes]));
        assert!(!decide_show_miss(&[SiteOutcome::FoundEpisodes, SiteOutcome::DefinitiveMiss]));
    }

    #[test]
    fn test_rows_to_refresh_orders_by_priority_and_dedups_sites_and_skips_active() {
        let known_rows = vec![
            (1, "active_site".to_string(), "https://active/show".to_string()),
            (2, "site_b".to_string(), "https://b/show".to_string()),
            (3, "site_c".to_string(), "https://c/show".to_string()),
            (4, "site_b".to_string(), "https://b/show_duplicate".to_string()),
        ];
        let priority = vec!["site_c".to_string(), "site_b".to_string()];
        let out = rows_to_refresh(&known_rows, &priority, "active_site");

        assert_eq!(out.len(), 2, "active site skipped and duplicate site_b deduped to its newest row");
        assert_eq!(out[0], (3, "site_c".to_string(), "https://c/show".to_string()));
        assert_eq!(out[1], (4, "site_b".to_string(), "https://b/show_duplicate".to_string()));
    }

    #[test]
    fn test_rows_to_refresh_empty_priority_and_missing_priority() {
        let known_rows = vec![
            (10, "site_x".to_string(), "https://x".to_string()),
            (20, "site_y".to_string(), "https://y".to_string()),
            (30, "site_z".to_string(), "https://z".to_string()),
        ];
        // Priority only mentions site_y
        let priority = vec!["site_y".to_string()];
        let out = rows_to_refresh(&known_rows, &priority, "other");
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].1, "site_y", "prioritized site comes first");
        // The rest follow the newest row first
        assert_eq!(out[1].1, "site_z");
        assert_eq!(out[2].1, "site_x");

        // Empty priority: newest row (highest id) first
        let out_empty = rows_to_refresh(&known_rows, &[], "other");
        assert_eq!(out_empty.len(), 3);
        assert_eq!(out_empty[0].1, "site_z");
        assert_eq!(out_empty[1].1, "site_y");
        assert_eq!(out_empty[2].1, "site_x");
    }

    #[test]
    fn test_refetch_failure_never_writes_miss_marker() {
        // Must NOT happen: A refetch failure writes a miss marker.
        assert!(!should_record_group_miss(true, &[SiteOutcome::DefinitiveMiss], true));
        assert!(!should_record_group_miss(true, &[], true));

        // When all refetches succeeded without errors, and all remaining sites were DefinitiveMiss (or no other sites):
        assert!(should_record_group_miss(false, &[SiteOutcome::DefinitiveMiss], true));
        assert!(should_record_group_miss(false, &[], true));

        // Transient error on search:
        assert!(!should_record_group_miss(false, &[SiteOutcome::TransientError], true));
    }
}
