use crate::lock_util::LockRecover;
use super::*;

fn push_swipe_history(state: &State<'_, AppState>, sid: i64) {
    push_history(&mut state.swipe_history.lock_or_recover(), sid);
}

#[derive(serde::Deserialize)]
pub enum SwipeDecision {
    Seen,
    Want,
    Discard,
}

/// Pick a random cached-or-fresh (genre, page) pair, scrape it if not
/// already buffered this session, filter out anything already decided,
/// shuffle, and pop one card. `Ok(None)` means the freshly-scraped page (or
/// buffer) had nothing left after filtering — a normal "everything on this
/// page was already decided" case, not an error; the frontend just calls
/// again.
///
/// Not wired to the Section B genre/format bans (`get_banned_genres`/
/// `get_banned_formats`): Descubrir.tsx only calls the catalog-deck path
/// (`discover_catalog_card`/`decide_catalog_card`) — this site-scraped swipe
/// deck has no live caller in the current UI, so extending it here would be
/// speculative scope creep. See the design spec's "Out of scope".
#[tauri::command]
pub async fn discover_swipe_card(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<FinishedCard>, String> {
    let src = get_source_id(&state)?;
    let site_id = get_active_site_id(&state);
    let a = get_active_adapter(&state)?;
    let mirrors = {
        state.with_db(|db| load_mirrors(db, &site_id).map_err(crate::error::AppError::Other))?
    };
    let genres = ensure_genre_list(&app, &mirrors, &state, a.as_ref(), &site_id).await?;
    if genres.is_empty() {
        return Err("no se encontraron géneros; reintenta el escaneo".into());
    }
    // Taste-weighted genre pick: bias toward genres this user actually
    // follows/wants over ones they've discarded, instead of picking
    // uniformly at random. Falls back to uniform whenever every genre nets
    // <= 0 (nothing decided yet), so a fresh profile still discovers freely.
    let affinity = {
        state.with_db(|db| Ok(db.get_genre_affinity(src)?))?
    };
    let weights: Vec<f64> = genres
        .iter()
        .map(|(_, name)| *affinity.get(name).unwrap_or(&0.0))
        .collect();
    let pick = weighted_pick_index(&weights).unwrap();
    let (slug, name) = &genres[pick];

    let last_page = state.swipe_last_page.lock_or_recover().get(slug).copied().unwrap_or(1);
    let page = pick_index(last_page as usize).map(|i| i as u32 + 1).unwrap_or(1);

    let known = {
        state.with_db(|db| Ok(db.known_series_urls(src)?))?
    };

    let buffered = state.swipe_buffer.lock_or_recover().remove(&(slug.clone(), page));
    let mut cards = match buffered {
        Some(cards) => undecided_cards(cards, &known),
        None => {
            let path = a.genre_page_url("", slug, page);
            let (scraped, raw_cards, _mirror) =
                scrape_via_mirrors(&app, &mirrors, &path, true, |scraped| a.parse_finished_page(&scraped.html))
                    .await?;
            state
                .swipe_last_page
                .lock_or_recover()
                .insert(slug.clone(), a.parse_pagination_last_page(&scraped.html));
            let mut fresh = undecided_cards(raw_cards, &known);
            shuffle(&mut fresh);
            fresh
        }
    };

    let Some(mut card) = cards.pop() else {
        return Ok(None);
    };
    if !cards.is_empty() {
        state.swipe_buffer.lock_or_recover().insert((slug.clone(), page), cards);
    }
    card.matched_genre = Some(name.clone());
    state.swipe_served.lock_or_recover().insert(card.url.clone(), card.clone());
    Ok(Some(card))
}

#[tauri::command]
pub async fn decide_swipe(
    app: AppHandle,
    state: State<'_, AppState>,
    series_url: String,
    decision: SwipeDecision,
) -> Result<(), String> {
    let src = get_source_id(&state)?;
    let site_id = get_active_site_id(&state);
    let a = get_active_adapter(&state)?;
    let card = state
        .swipe_served
        .lock_or_recover()
        .remove(&series_url)
        .ok_or_else(|| "unknown swipe card; call discover_swipe_card first".to_string())?;

    let series = Series {
        id: 0,
        slug: slug_from_url(&card.url),
        title: card.title.clone(),
        url: card.url.clone(),
        cover_url: card.poster_url.clone(),
        is_airing: false,
        followed: false, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
    };

    let sid = match decision {
        SwipeDecision::Discard => {
            state.with_db(|db| {
                let sid = db.upsert_series(src, &series)?;
                db.set_kind(sid, &card.kind)?;
                db.set_backlog_status(sid, Some("discarded"))?;
                Ok(sid)
            })?
        }
        SwipeDecision::Want => {
            let mirrors = {
                state.with_db(|db| load_mirrors(db, &site_id).map_err(crate::error::AppError::Other))?
            };
            let detail = fetch_series_detail(&app, &mirrors, &card.url, a.as_ref()).await?;
            state.with_db(|db| {
                let sid = db.upsert_series(src, &series)?;
                db.set_kind(sid, detail.kind.as_deref().unwrap_or(&card.kind))?;
                db.insert_series_genres(sid, &detail.genres)?;
                if let Some(text) = &detail.synopsis {
                    db.set_series_synopsis(sid, text)?;
                }
                db.set_backlog_status(sid, Some("want"))?;
                Ok(sid)
            })?
        }
        SwipeDecision::Seen => {
            let mirrors = {
                state.with_db(|db| load_mirrors(db, &site_id).map_err(crate::error::AppError::Other))?
            };
            let detail = fetch_series_detail(&app, &mirrors, &card.url, a.as_ref()).await?;
            let eps = fetch_episode_list_for(&app, &mirrors, &card.url, a.as_ref()).await?;
            state.with_db(|db| {
                let sid = db.upsert_series(src, &series)?;
                db.set_followed(sid, true)?;
                db.set_kind(sid, detail.kind.as_deref().unwrap_or(&card.kind))?;
                db.insert_series_genres(sid, &detail.genres)?;
                if let Some(text) = &detail.synopsis {
                    db.set_series_synopsis(sid, text)?;
                }
                for mut e in eps {
                    e.series_id = sid;
                    e.seen = true;
                    db.insert_episode(&e)?;
                }
                Ok(sid)
            })?
        }
    };
    push_swipe_history(&state, sid);
    Ok(())
}

/// Undo the most recent decide_swipe/decide_catalog_card call (Ctrl+Z) by
/// popping it off the front of `swipe_history` and reversing it — see
/// `db::undo_swipe_decision`, which hard-deletes the row the decision created
/// or, when the background site-link already merged that row into an existing
/// site series, reverts exactly the flags the merge set on that survivor.
/// Calling this with nothing left to undo is a no-op, not an error.
///
/// Returns the title of what was actually undone, or `None` when nothing was
/// (empty history, or an entry whose row is already gone and left no merge
/// trail). The frontend only shows its "Deshecho" toast on `Some` — it used to
/// read the title out of the history strip instead, which named the *previous*
/// card whenever the real one had been merged away, i.e. it claimed a
/// successful undo in exactly the case that silently did nothing.
///
/// For reaching further back than just the most recent, see `undo_swipe_entry`.
#[tauri::command]
pub async fn undo_last_swipe(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let sid = state.swipe_history.lock_or_recover().pop_front();
    let Some(sid) = sid else { return Ok(None) };
    state
        .with_db(|db| Ok(db.undo_swipe_decision(sid)?))
        .map_err(String::from)
}

/// One entry in the swipe-history strip — a still-live `series` row from
/// `swipe_history`, with its decision derived live from the row's current
/// classification flags (not stored separately, so a `reclassify_series`
/// call in between is reflected automatically on the next read).
#[derive(Serialize, Clone)]
pub struct SwipeHistoryItem {
    pub series_id: i64,
    pub title: String,
    pub poster_url: Option<String>,
    /// The row's `series.url` — the frontend uses this to clear the card
    /// from its client-side decided-set (`decidedUrlsRef`) when it
    /// legitimately returns to the deck via `returnToDeck`. See the design
    /// spec's Fix 1.
    pub url: String,
    /// "seen" | "want" | "discard" | "none", derived from the row's live
    /// `watched_externally`/`backlog_status` — see `decision_for_history_row`.
    pub decision: String,
}

fn decision_for_history_row(row: &crate::db::SwipeHistoryRow) -> String {
    if row.watched_externally {
        "seen".to_string()
    } else {
        match row.backlog_status.as_deref() {
            Some("want") => "want".to_string(),
            Some("discarded") => "discard".to_string(),
            _ => "none".to_string(),
        }
    }
}

/// Up to `SWIPE_HISTORY_CAP` most-recent swipe decisions still live in the
/// DB, most-recent first — the Descubrir history strip's data source. An id
/// in `swipe_history` whose row was already deleted (a prior undo/return-to-
/// deck) is silently skipped rather than erroring, so the deque self-heals
/// instead of requiring bookkeeping on every deletion path.
#[tauri::command]
pub async fn list_swipe_history(state: State<'_, AppState>) -> Result<Vec<SwipeHistoryItem>, String> {
    let ids: Vec<i64> = state.swipe_history.lock_or_recover().iter().copied().collect();
    state
        .with_db(|db| {
            let mut out = Vec::with_capacity(ids.len());
            for sid in ids {
                if let Some(row) = db.get_series_for_history(sid)? {
                    out.push(SwipeHistoryItem {
                        series_id: sid,
                        title: row.title.clone(),
                        poster_url: row.poster_url.clone(),
                        url: row.url.clone(),
                        decision: decision_for_history_row(&row),
                    });
                }
            }
            Ok(out)
        })
        .map_err(String::from)
}

/// Return a specific past card to the deck: hard-delete its series row (so
/// the catalog picker's `anilist_id NOT IN (...)` exclusion no longer
/// applies) and drop it from `swipe_history`. Unlike `undo_last_swipe`, this
/// targets an arbitrary entry in the history strip, not just the front —
/// "undo this one" rather than "undo my last action". A no-op (not an
/// error) if `series_id` isn't in the history or its row is already gone.
///
/// Shares `db::undo_swipe_decision` with `undo_last_swipe` so a merged-away
/// decision is reversed the same way here (the history strip can't currently
/// show one — `list_swipe_history` skips ids whose row is gone — but the two
/// undo paths must not diverge in how they undo).
#[tauri::command]
pub async fn undo_swipe_entry(state: State<'_, AppState>, series_id: i64) -> Result<(), String> {
    state.swipe_history.lock_or_recover().retain(|&id| id != series_id);
    state
        .with_db(|db| Ok(db.undo_swipe_decision(series_id)?))
        .map_err(String::from)?;
    Ok(())
}

/// The Descubrir deck's user-configured genre/format bans (Section B) — see
/// `db::{get_banned_genres, get_banned_formats}`. Global (not per-site).
#[derive(Serialize, Clone)]
pub struct DeckBans {
    pub genres: Vec<String>,
    pub formats: Vec<String>,
    pub hide_upcoming: bool,
    /// Whether `hide_upcoming` can actually take effect right now — `false`
    /// means no catalog sync has run since the `status` column was added,
    /// so every row is NULL-status and the exclusion is a silent no-op (see
    /// `Db::has_synced_catalog_status`). The frontend shows a warning when
    /// `hide_upcoming` is on but this is `false`.
    pub status_data_synced: bool,
    /// Raw stored bound (Unix seconds), `None` = unbounded ("since forever")
    /// — never defaulted here, unlike `max_start_date`. See
    /// `discover_catalog_card`'s doc comment for why the default lives there
    /// instead of in the getter.
    pub min_start_date: Option<i64>,
    /// Raw stored bound (Unix seconds), `None` here just means "not
    /// explicitly set" — the frontend and `discover_catalog_card` both treat
    /// `None` as "today", but *today* changes daily, so freezing that into a
    /// stored default at save time would be wrong.
    pub max_start_date: Option<i64>,
    /// Minimum score floor (0-100 scale), `None` = unbounded (all scores).
    pub min_score: Option<i64>,
}

/// Read the current deck bans for the Descubrir "Filtros" sub-view.
#[tauri::command]
pub async fn get_deck_bans(state: State<'_, AppState>) -> Result<DeckBans, String> {
    state
        .with_db(|db| {
            let genres = db.get_banned_genres()?;
            let formats = db.get_banned_formats()?;
            let hide_upcoming = db.get_hide_upcoming_releases()?;
            let status_data_synced = db.has_synced_catalog_status()?;
            let min_start_date = db.get_deck_min_start_date()?;
            let max_start_date = db.get_deck_max_start_date()?;
            let min_score = db.get_deck_min_score()?;
            Ok(DeckBans { genres, formats, hide_upcoming, status_data_synced, min_start_date, max_start_date, min_score })
        })
        .map_err(String::from)
}

/// Persist the deck bans. Takes effect on the very next `discover_catalog_card`
/// call — no cache to invalidate, `discover_catalog_card` reads the settings
/// table fresh every time it's called.
#[tauri::command]
pub async fn set_deck_bans(
    state: State<'_, AppState>,
    genres: Vec<String>,
    formats: Vec<String>,
    hide_upcoming: bool,
    min_start_date: Option<i64>,
    max_start_date: Option<i64>,
    min_score: Option<i64>,
) -> Result<(), String> {
    state
        .with_db(|db| {
            db.set_banned_genres(&genres)?;
            db.set_banned_formats(&formats)?;
            db.set_hide_upcoming_releases(hide_upcoming)?;
            db.set_deck_min_start_date(min_start_date)?;
            db.set_deck_max_start_date(max_start_date)?;
            db.set_deck_min_score(min_score)?;
            Ok(())
        })
        .map_err(String::from)
}

/// Read the current discover niche/cult bias setting.
#[tauri::command]
pub async fn get_discover_niche(state: State<'_, AppState>) -> Result<f64, String> {
    state
        .with_db(|db| Ok(db.get_discover_niche()?))
        .map_err(String::from)
}

/// Persist the discover niche/cult bias setting in [-1.0, 1.0].
#[tauri::command]
pub async fn set_discover_niche(state: State<'_, AppState>, value: f64) -> Result<(), String> {
    state
        .with_db(|db| Ok(db.set_discover_niche(value)?))
        .map_err(String::from)
}


/// Bounded retry count for `discover_catalog_card`'s genre pick: if the
/// weighted-picked genre turns out to have no undecided candidate left
/// (everything in it already decided), try the next-best genre instead of
/// immediately declaring the deck exhausted.
const MAX_GENRE_ATTEMPTS: usize = 5;

/// Genres eligible for the catalog deck: every synced genre except those
/// in the user's own banned-genre list (Section B, `get_banned_genres`).
/// Filtering is purely user-driven; there is no hardcoded baseline exclusion.
/// Factored out of `discover_catalog_card` so the filter is unit-testable
/// without a `State<AppState>`.
fn filter_candidate_genres(all_genres: Vec<String>, banned_genres: &[String]) -> Vec<String> {
    all_genres
        .into_iter()
        .filter(|g| !banned_genres.iter().any(|b| b.eq_ignore_ascii_case(g)))
        .collect()
}

/// Everything a deck refill needs that does not change from one card to the next.
/// `discover_catalog_cards` builds it once per batch; computing it per card (affinity,
/// type stats, taste signals, then normalising every engaged title) cost ~250 ms a
/// card in recommended mode, and the deck asks for ten at a time.
pub(super) struct CatalogDeckSetup {
    affinity: HashMap<String, f64>,
    format_affinity: HashMap<String, f64>,
    taste_signals: crate::recommend::TasteSignals,
    banned_genres: Vec<String>,
    banned_formats: Vec<String>,
    hide_upcoming: bool,
    min_start_date: Option<i64>,
    max_start_date: Option<i64>,
    min_score: Option<i64>,
    candidates: Vec<String>,
    pub(super) excluded_norm_titles: HashSet<String>,
}

/// What the user's library says about their taste: most of the time a deck takes to set up,
/// so it is kept ready (`heavy_reads::TASTE`). Empty in "Aleatorio" and for a new user.
#[derive(Default, Serialize, serde::Deserialize)]
pub(super) struct DeckTaste {
    /// Cross-site, unlike `discover_swipe_card`'s per-site pick: the AniList
    /// catalog itself is site-agnostic (candidates are excluded globally via
    /// `engaged_series_titles`/`anilist_id NOT IN series`), so scoring which genre
    /// to recommend from it with only the active site's follow/want/discard signal
    /// reset the user's whole taste profile on every site switch.
    affinity: HashMap<String, f64>,
    format_affinity: HashMap<String, f64>,
    /// Tags and studios.
    signals: crate::recommend::TasteSignals,
}

pub(super) fn deck_taste(db: &Db) -> Result<DeckTaste, crate::error::AppError> {
    let mut signals = db.get_taste_signals_across_sites()?;
    signals.niche_bias = db.get_discover_niche()?;
    Ok(DeckTaste {
        affinity: db.get_genre_affinity_across_sites()?,
        format_affinity: crate::recommend::format_affinity_from_type_stats(&db.get_type_stats()?),
        signals,
    })
}

fn kept_taste(state: &AppState, db: &Db, recommended: bool) -> Result<DeckTaste, crate::error::AppError> {
    if !recommended {
        return Ok(DeckTaste::default());
    }
    let json = super::heavy_reads::text(state, db, &super::heavy_reads::TASTE, 0)?;
    serde_json::from_str(&json).map_err(|e| crate::error::AppError::Internal(e.to_string()))
}

pub(super) fn prepare_catalog_deck_setup(db: &Db, taste: DeckTaste) -> Result<Option<CatalogDeckSetup>, String> {
    let DeckTaste { affinity, format_affinity, signals: taste_signals } = taste;
    // Candidate-genre filter: only the user's own banned-genre list. Filtering is purely
    // user-driven; there is no hardcoded baseline exclusion.
    let banned_genres = db.get_banned_genres().map_err(|e| e.to_string())?;
    let banned_formats = db.get_banned_formats().map_err(|e| e.to_string())?;
    let hide_upcoming = db.get_hide_upcoming_releases().map_err(|e| e.to_string())?;
    let min_start_date = db.get_deck_min_start_date().map_err(|e| e.to_string())?;
    // `max_start_date` defaults to "today" (end of the current UTC day) when never
    // explicitly set — a moving target, not a value frozen when the setting was read.
    // `min_start_date` gets no such substitution: unbounded really does mean unbounded.
    let max_start_date = db.get_deck_max_start_date().map_err(|e| e.to_string())?.or_else(|| {
        chrono::Utc::now()
            .date_naive()
            .and_hms_opt(23, 59, 59)
            .map(|dt| dt.and_utc().timestamp())
    });
    let min_score = db.get_deck_min_score().map_err(|e| e.to_string())?;
    let candidates = filter_candidate_genres(
        db.distinct_catalog_genres().map_err(|e| e.to_string())?,
        &banned_genres,
    );
    if candidates.is_empty() {
        return Ok(None);
    }

    // Titles of series the user has already engaged with (followed/want/discarded/
    // watched-externally), normalized so a followed *site*-scraped series (almost always
    // anilist_id=NULL) still blocks a same-titled catalog entry from being re-offered.
    let excluded_norm_titles: HashSet<String> = db
        .engaged_series_titles()
        .map_err(|e| e.to_string())?
        .iter()
        .map(|t| crate::matching::normalize_title(t))
        .collect();

    Ok(Some(CatalogDeckSetup {
        affinity,
        format_affinity,
        taste_signals,
        banned_genres,
        banned_formats,
        hide_upcoming,
        min_start_date,
        max_start_date,
        min_score,
        candidates,
        excluded_norm_titles,
    }))
}

/// A Descubrir deck card plus the catalog row it was picked from, so the deck
/// can show the title's facts (year, episodes, score, studio, genres, banner)
/// without another round trip. Serialized flat: the card's own fields stay
/// where the frontend already reads them, `catalog` is added beside them.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DeckCard {
    #[serde(flatten)]
    pub card: FinishedCard,
    pub catalog: crate::anilist::CatalogAnime,
}

/// One card from `setup`, skipping `excluded_norm_titles` / `excluded_ids` (a batch passes
/// what it already picked, which is not persisted yet). A pool of candidate genres still
/// worth trying: a genre that yields nothing undecided is dropped so a retry never
/// re-picks the same exhausted genre.
pub(super) fn pick_single_catalog_card(
    db: &Db,
    setup: &CatalogDeckSetup,
    recommended: bool,
    excluded_norm_titles: &HashSet<String>,
    excluded_ids: &HashSet<i64>,
) -> Result<Option<(FinishedCard, crate::anilist::CatalogAnime)>, String> {
    let mut pool: Vec<usize> = (0..setup.candidates.len()).collect();
    for _ in 0..MAX_GENRE_ATTEMPTS.min(setup.candidates.len()) {
        if pool.is_empty() {
            break;
        }
        let pool_weights: Vec<f64> = pool
            .iter()
            .map(|&i| crate::recommend::dampen_genre_weight(*setup.affinity.get(&setup.candidates[i]).unwrap_or(&0.0)))
            .collect();
        let Some(pick_in_pool) = weighted_pick_index(&pool_weights) else { break };
        let genre_idx = pool[pick_in_pool];
        let genre = &setup.candidates[genre_idx];

        if let Some(anime) = db
            .random_catalog_anime_in_genre_with_signals_and_excluded_ids(
                genre,
                &setup.banned_formats,
                // Not just the outer genre pick (`filter_candidate_genres`): the ban list
                // also has to reach the card-level query, or a title tagged both an
                // allowed genre and a banned one still lands on the deck.
                &setup.banned_genres,
                excluded_norm_titles,
                excluded_ids,
                &setup.affinity,
                &setup.format_affinity,
                &setup.taste_signals,
                recommended,
                setup.hide_upcoming,
                setup.min_start_date,
                setup.max_start_date,
                setup.min_score,
            )
            .map_err(|e| e.to_string())?
        {
            let card = FinishedCard {
                title: anime.title.clone(),
                url: anime.url.clone(),
                poster_url: anime.cover_url.clone(),
                kind: anime.format.clone().unwrap_or_default(),
                matched_genre: Some(genre.clone()),
            };
            return Ok(Some((card, anime)));
        }
        pool.remove(pick_in_pool);
    }
    Ok(None)
}

/// Pick a taste-weighted genre (mirroring `discover_swipe_card`'s scheme:
/// `get_genre_affinity` + `weighted_pick_index`, uniform fallback when
/// nothing's been decided yet — but see the dampening note below) and ask
/// the DB for a taste-scored undecided, quality-floored catalog entry in it
/// (`recommend::pick_recommended`, see
/// docs/superpowers/specs/2026-07-12-discover-recommendation-engine-design.md).
/// Local + instant (no live AniList call per swipe, so no rate-limit
/// exposure from normal browsing). Catalog cards carry no episode data
/// (AniList is metadata-only), so they're decided through
/// `decide_catalog_card` rather than `decide_swipe`, which assumes a
/// scraped-site URL it can fetch an episode list from.
///
/// The outer genre-pick weights are run through
/// `recommend::dampen_genre_weight` (sub-linear, `w' = max(0,score)^0.6`)
/// before `weighted_pick_index` — raw affinity sums let one heavily-followed
/// genre swamp every other candidate; dampening compresses that lead without
/// flipping the order, so the deck still favors the user's top genre without
/// collapsing into showing only that genre. Cold start (nothing
/// followed/decided) still degrades to `weighted_pick_index`'s uniform
/// fallback: dampening never turns a non-positive score into a positive one.
///
/// `Ok(None)` means the deck is genuinely exhausted: every candidate genre
/// either has zero synced titles passing the quality floor or every one of
/// them has already been decided, and `MAX_GENRE_ATTEMPTS` genre picks in a
/// row all came up empty.
/// `recommended` selects the deck mode (see `DiscoverModeToggle` on the
/// frontend, persisted in localStorage `aot.discoverMode`): `true` is the
/// taste-weighted behavior documented above, unchanged. `false` ("Aleatorio")
/// builds **empty** affinity maps instead — which makes the outer genre pick
/// degrade to `weighted_pick_index`'s uniform fallback (all-dampened weights
/// are 0, same cold-start path) — and threads `recommended` into
/// `random_catalog_anime_in_genre` so the inner per-candidate pick bypasses
/// scoring too. Empty maps ALONE are not enough for the inner pick: with
/// `recommended=true` `score_candidate`'s quality term stays active even with
/// empty genre/format maps, still biasing toward high `average_score` — see
/// docs/superpowers/specs/2026-07-13-discover-recommendation-toggle-design.md.
#[tauri::command]
pub async fn discover_catalog_card(
    state: State<'_, AppState>,
    recommended: bool,
) -> Result<Option<DeckCard>, String> {
    let _ = get_source_id(&state)?;
    state
        .with_db(|db| {
            let Some(setup) = prepare_catalog_deck_setup(db, kept_taste(&state, db, recommended)?).map_err(crate::error::AppError::Other)? else {
                return Ok(None);
            };
            let res = pick_single_catalog_card(
                db,
                &setup,
                recommended,
                &setup.excluded_norm_titles,
                &HashSet::new(),
            )
            .map_err(crate::error::AppError::Other)?;
            Ok(res.map(|(card, catalog)| DeckCard { card, catalog }))
        })
        .map_err(String::from)
}

/// Up to `count` (clamped to 1..=20) distinct catalog cards for the deck in ONE call: the
/// per-batch setup runs once and the db lock is taken once, instead of `count` separate
/// `discover_catalog_card` calls each repeating it. Returns what it found when it hits
/// a few empty picks in a row (the deck is running out of undecided candidates).
#[tauri::command]
pub async fn discover_catalog_cards(
    state: State<'_, AppState>,
    recommended: bool,
    count: u32,
) -> Result<Vec<DeckCard>, String> {
    let _ = get_source_id(&state)?;
    state
        .with_db(|db| {
        let Some(setup) = prepare_catalog_deck_setup(db, kept_taste(&state, db, recommended)?).map_err(crate::error::AppError::Other)? else {
            return Ok(Vec::new());
        };
        let count = count.clamp(1, 20);
        let mut cards = Vec::with_capacity(count as usize);
        let mut excluded_titles = setup.excluded_norm_titles.clone();
        let mut excluded_ids = HashSet::new();

        // One pick can come back empty without the deck being exhausted: it samples a few
        // random genres, and a small one (every title already picked or decided) is a miss.
        // Keep going until `count` cards, giving up after a few misses in a row — which is
        // what the old one-call-per-card deck did implicitly by asking again.
        const MAX_CONSECUTIVE_MISSES: u32 = 3;
        let mut misses = 0;
        while cards.len() < count as usize && misses < MAX_CONSECUTIVE_MISSES {
            let Some((card, anime)) = pick_single_catalog_card(
                db,
                &setup,
                recommended,
                &excluded_titles,
                &excluded_ids,
            )
            .map_err(crate::error::AppError::Other)? else {
                misses += 1;
                continue;
            };
            misses = 0;
            excluded_ids.insert(anime.id);
            for t in [Some(&anime.title), anime.title_romaji.as_ref(), anime.title_english.as_ref()].into_iter().flatten() {
                excluded_titles.insert(crate::matching::normalize_title(t));
            }
            cards.push(DeckCard { card, catalog: anime });
        }

        Ok(cards)
        })
        .map_err(String::from)
}

/// Decide on a catalog-sourced card: Discard, Want, or Seen. Stores a
/// `series` row keyed by a synthetic `anilist-{id}` slug so it coexists with
/// scraped-site rows without colliding, and records the real numeric
/// `anilist_id` too (see its column comment in `db::init_schema`) so the
/// catalog picker can exclude it directly. Pushes onto `swipe_history` the
/// same way `decide_swipe` does so `undo_last_swipe`/`list_swipe_history`/
/// `undo_swipe_entry` all work uniformly across both sources.
///
/// `Seen` means "I've watched this outside the app" — AniList has no
/// episode list to mark, so unlike `decide_swipe`'s `Seen` (which fetches
/// and marks every episode watched) this just sets `watched_externally=1`
/// and clears `followed`/`backlog_status`, so the title is excluded from
/// future decks without pretending we have real watch progress for it.
// Tauri command: the arguments are the invoke payload's named fields, which
// the frontend passes individually — a struct here would just be deserialized
// from the same shape.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn decide_catalog_card(
    state: State<'_, AppState>,
    anilist_id: i64,
    title: String,
    url: String,
    poster_url: Option<String>,
    genres: Vec<String>,
    format: String,
    decision: SwipeDecision,
) -> Result<i64, String> {
    let src = get_source_id(&state)?;
    state
        .with_db(|db| {
        let series = Series {
            id: 0,
            slug: format!("anilist-{anilist_id}"),
            title,
            url,
            cover_url: poster_url,
            is_airing: false,
            followed: false, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let sid = db.upsert_series(src, &series)?;
        db.set_anilist_id(sid, anilist_id)?;
        db.set_kind(sid, &format)?;
        db.insert_series_genres(sid, &genres)?;
        match decision {
            SwipeDecision::Discard => {
                db.set_backlog_status(sid, Some("discarded"))?;
            }
            SwipeDecision::Want => {
                db.set_backlog_status(sid, Some("want"))?;
            }
            SwipeDecision::Seen => {
                db.set_backlog_status(sid, None)?;
                db.set_followed(sid, false)?;
                db.set_watched_externally(sid, true)?;
            }
        }
        push_swipe_history(&state, sid);
        Ok(sid)
        })
        .map_err(String::from)
}

pub fn to_candidates(cards: &[FinishedCard]) -> Vec<crate::matching::TitleCandidate<'_>> {
    cards.iter().map(|c| crate::matching::TitleCandidate { title: &c.title, url: &c.url }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_candidate_genres_drops_only_user_bans_case_insensitively() {
        let all = vec![
            "Action".to_string(),
            "Hentai".to_string(),  // no longer baseline-excluded
            "ecchi".to_string(),   // no longer baseline-excluded
            "Horror".to_string(),  // user-banned below
            "Drama".to_string(),
        ];
        let out = filter_candidate_genres(all, &["horror".to_string()]);
        assert_eq!(out, vec!["Action".to_string(), "Hentai".to_string(), "ecchi".to_string(), "Drama".to_string()]);
    }

    #[test]
    fn filter_candidate_genres_no_longer_excludes_hentai_ecchi_by_default() {
        let all = vec!["Hentai".to_string(), "Ecchi".to_string(), "Action".to_string()];
        let result = filter_candidate_genres(all, &[]);
        assert_eq!(result, vec!["Hentai".to_string(), "Ecchi".to_string(), "Action".to_string()]);
    }

    #[test]
    fn decision_for_history_row_derives_from_live_flags() {
        let seen = crate::db::SwipeHistoryRow {
            title: "S".into(), poster_url: None, url: "u".into(),
            backlog_status: None, watched_externally: true,
        };
        assert_eq!(decision_for_history_row(&seen), "seen");
        let want = crate::db::SwipeHistoryRow {
            title: "W".into(), poster_url: None, url: "u".into(),
            backlog_status: Some("want".into()), watched_externally: false,
        };
        assert_eq!(decision_for_history_row(&want), "want");
        let disc = crate::db::SwipeHistoryRow {
            title: "D".into(), poster_url: None, url: "u".into(),
            backlog_status: Some("discarded".into()), watched_externally: false,
        };
        assert_eq!(decision_for_history_row(&disc), "discard");
        let none = crate::db::SwipeHistoryRow {
            title: "N".into(), poster_url: None, url: "u".into(),
            backlog_status: None, watched_externally: false,
        };
        assert_eq!(decision_for_history_row(&none), "none");
    }

    #[test]
    fn deck_card_serializes_the_card_flat_with_its_catalog_row() {
        let catalog = crate::db::test_support::catalog_anime(7, "Frieren", &["Fantasy"]);
        let card = FinishedCard {
            title: "Frieren".into(),
            url: catalog.url.clone(),
            poster_url: None,
            kind: "TV".into(),
            matched_genre: Some("Fantasy".into()),
        };
        let v = serde_json::to_value(DeckCard { card, catalog }).unwrap();
        assert_eq!(v["title"], "Frieren");
        assert_eq!(v["kind"], "TV");
        assert_eq!(v["catalog"]["id"], 7);
        assert_eq!(v["catalog"]["genres"][0], "Fantasy");
    }

    #[test]
    fn discover_catalog_cards_count_clamping() {
        assert_eq!(0u32.clamp(1, 20), 1);
        assert_eq!(100u32.clamp(1, 20), 20);
        assert_eq!(5u32.clamp(1, 20), 5);
        assert_eq!(1u32.clamp(1, 20), 1);
        assert_eq!(20u32.clamp(1, 20), 20);
    }
}

#[tauri::command]
pub async fn get_list_entry_meta(
    state: State<'_, AppState>,
    series_ids: Vec<i64>,
) -> Result<Vec<crate::models::ListEntryMeta>, String> {
    state
        .with_db(|db| Ok(db.list_entry_meta(&series_ids)?))
        .map_err(String::from)
}

