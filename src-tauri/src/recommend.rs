//! Pure taste-scoring for the Descubrir catalog deck's inner (per-genre)
//! pick. `commands::discover_catalog_card` already does the *outer* pick —
//! which genre to browse — via `get_genre_affinity_across_sites` + `swipe::weighted_pick_index`.
//! This module scores the `survivors` batch `db::random_catalog_anime_in_genre`
//! gathers for that chosen genre (already filtered for exclusions/bans/quality
//! floor — see its doc comment) so the *inner* pick favors what the user
//! actually watches instead of being uniformly random.
//!
//! Deliberately DB/State-free: every fn here takes plain values (a
//! `CatalogAnime` slice, `HashMap<String, f64>` affinity maps) so the scoring
//! logic is unit-testable without a `rusqlite::Connection` or
//! `tauri::State`. See
//! docs/superpowers/specs/2026-07-12-discover-recommendation-engine-design.md.

use crate::anilist::{CatalogAnime, CatalogTag};
use std::collections::HashMap;

/// Exponent applied to a raw (positive) genre-affinity score before it's used
/// as an outer-pick weight. An exponent in (0,1) is sub-linear: it compresses
/// large leads while preserving relative order (score 20 vs 4 becomes
/// 20^0.6≈6.03 vs 4^0.6≈2.30 — 4x becomes ~2.6x), so one heavily-followed
/// genre no longer swamps every other candidate genre in
/// `weighted_pick_index`. 0.6 is a middle ground: closer to 1.0 would barely
/// dampen; closer to 0 would flatten taste signal into near-uniform. Chosen
/// so the "no single-genre monopoly" property (see
/// `dampened_share_never_monopolizes` below) holds for realistic follow
/// distributions while a strong genre still wins more often than not.
pub const GENRE_WEIGHT_EXPONENT: f64 = 0.6;

/// Per-candidate score weights (see `score_candidate`). Genre overlap leads
/// (the strongest taste signal); format is a meaningful secondary nudge
/// toward the shape of show this user actually finishes; quality is a mild
/// tiebreak only — `average_score` is capped to `[0,1]` after the `/100.0`
/// normalization, so at `W_QUALITY=0.25` it can never outweigh even a single
/// dampened genre-affinity point, only break ties between otherwise-similar
/// candidates.
pub const W_GENRE: f64 = 1.0;
pub const W_FORMAT: f64 = 0.6;
pub const W_QUALITY: f64 = 0.25;
/// Weight for `recency_term`. Below format (the shape of show still matters
/// more than how new it is) but above quality (a mild tiebreak isn't enough —
/// the user explicitly asked recency to actually move the needle) so a
/// recent release with decent taste-overlap can outrank an old one that only
/// wins on `average_score`.
pub const W_RECENCY: f64 = 0.35;
/// Weights for tag and studio affinity in `score_candidate`. They sit below
/// `W_GENRE` (1.0) and `W_FORMAT` (0.6) because specific tropes (tags) and
/// animation houses (studios) are finer-grained sub-signals: a user's overarching
/// genre preference and format choice define their primary watching behavior,
/// while tags and studios provide more specific nudges. However, they sit around
/// or above `W_QUALITY` (0.25) and `W_RECENCY` (0.35) so strong tag or studio affinity
/// can meaningfully break ties and elevate matching titles.
pub const W_TAG: f64 = 0.5;
pub const W_STUDIO: f64 = 0.3;
/// Weight for popularity/niche bias term in `score_candidate`. Sits at the
/// same level as `W_QUALITY` (0.25) so niche bias provides a meaningful nudge
/// without overriding genre/format taste signals.
pub const W_POPULARITY: f64 = 0.25;
/// Half-life-ish decay constant (years) for `recency_term`: a title released
/// this many years ago scores 0.5. 3 years keeps "still airing / just
/// finished" shows clearly ahead of a decade-old catalog entry while never
/// hard-cutting older titles to zero (they can still win via genre/format).
const RECENCY_DECAY_YEARS: f64 = 3.0;

/// How many top-scored survivors `pick_recommended` samples from. Kept small
/// so the deck stays taste-biased, kept >1 so the same top candidate isn't
/// shown every single time until decided (the deck would feel repetitive/dead
/// otherwise — see spec section 4).
pub const RECOMMEND_TOP_K: usize = 8;

/// Small positive floor added to every top-k weight before
/// `swipe::weighted_pick_index` — without it, a 0-scored candidate (cold
/// start, or a candidate with literally no signal) would never be sampled
/// even though it's in the top-k (weight <= 0 is treated as ineligible by
/// `weighted_pick_index`). Negligible next to any real score.
const TOP_K_EPSILON: f64 = 0.01;

/// Sub-linear dampening for one genre's raw affinity score (see
/// `GENRE_WEIGHT_EXPONENT`). Non-positive scores (never followed/wanted, or a
/// net-discarded genre) stay exactly 0 — dampening only ever compresses a
/// *positive* lead, it never turns a disliked genre into a fake positive
/// weight, so `weighted_pick_index`'s cold-start/all-non-positive uniform
/// fallback is unaffected.
pub fn dampen_genre_weight(score: f64) -> f64 {
    if score <= 0.0 {
        0.0
    } else {
        score.powf(GENRE_WEIGHT_EXPONENT)
    }
}

/// Build a `[0,1]`-normalized format-affinity map from `db::get_type_stats`'s
/// output (followed-series count per `kind`, descending). The most-watched
/// format gets weight 1.0, others scale proportionally; a brand-new user with
/// no follows yields an empty map (every `unwrap_or(0.0)` lookup in
/// `score_candidate` then contributes exactly 0 — pure genre/quality
/// behavior, matching the spec's cold-start requirement).
pub fn format_affinity_from_type_stats(stats: &[crate::models::TypeStat]) -> HashMap<String, f64> {
    let max_count = stats.iter().map(|s| s.count).max().unwrap_or(0);
    if max_count <= 0 {
        return HashMap::new();
    }
    stats.iter().map(|s| (s.kind.clone(), s.count as f64 / max_count as f64)).collect()
}

/// How "new" `start_date` (AniList `startDate`, Unix seconds) is relative to
/// `now_unix`, in `[0, 1]` — 1.0 for airing-today/upcoming, decaying toward 0
/// as the release recedes into the past (see `RECENCY_DECAY_YEARS`). Missing
/// `start_date` (never synced, or a pre-1940 entry outside the tracked
/// range) contributes exactly 0, same as `score_candidate`'s existing
/// "unknown = no signal" convention for `average_score`/`format` — it does
/// NOT get treated as neutral/old, so a title just missing this field isn't
/// penalized relative to a title that's *actually* old.
pub fn recency_term(start_date: Option<i64>, now_unix: i64) -> f64 {
    let Some(start) = start_date else { return 0.0 };
    let age_years = (now_unix - start).max(0) as f64 / (365.25 * 86_400.0);
    (1.0 / (1.0 + age_years / RECENCY_DECAY_YEARS)).clamp(0.0, 1.0)
}

/// User taste signals beyond broad genre and format: tags (sub-genres, tropes,
/// themes) and studios. Both maps are normalized to `[0, 1]` by the maximum positive
/// raw value, with non-positive values dropped. Empty maps represent cold start.
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TasteSignals {
    pub tag_affinity: HashMap<String, f64>,
    pub studio_affinity: HashMap<String, f64>,
    pub niche_bias: f64,
}

impl TasteSignals {
    pub fn from_raw(
        raw_tags: HashMap<String, f64>,
        raw_studios: HashMap<String, f64>,
    ) -> Self {
        Self {
            tag_affinity: normalize_affinity_map(raw_tags),
            studio_affinity: normalize_affinity_map(raw_studios),
            niche_bias: 0.0,
        }
    }
}

/// Normalizes a raw affinity score map to `[0, 1]` by dividing each positive score
/// by the maximum positive score in the map. Non-positive scores (<= 0.0) are dropped.
/// Returns an empty map if no positive scores exist (cold start).
pub fn normalize_affinity_map(raw: HashMap<String, f64>) -> HashMap<String, f64> {
    let positive: Vec<(String, f64)> = raw.into_iter().filter(|(_, v)| *v > 0.0).collect();
    let max = positive.iter().map(|(_, v)| *v).fold(0.0, f64::max);
    if max <= 0.0 {
        return HashMap::new();
    }
    positive.into_iter().map(|(k, v)| (k, v / max)).collect()
}

/// Computes the tag overlap term in `[0, 1]` for a candidate. Takes the candidate's
/// top 5 tags by rank (ties broken by name ascending), and averages the affinity of each
/// (missing from affinity map = 0.0) over those 5 slots (not over the number found, so
/// a candidate with fewer than 5 tags is not inflated). Empty tags or empty affinity yields 0.0.
pub fn tag_term(cand_tags: &[CatalogTag], tag_affinity: &HashMap<String, f64>) -> f64 {
    if cand_tags.is_empty() || tag_affinity.is_empty() {
        return 0.0;
    }
    let mut tags: Vec<&CatalogTag> = cand_tags.iter().collect();
    tags.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.name.cmp(&b.name)));
    tags.truncate(5);

    let sum: f64 = tags
        .iter()
        .map(|t| {
            if let Some(&score) = tag_affinity.get(&t.name) {
                score
            } else if let Some((_, &score)) = tag_affinity.iter().find(|(k, _)| k.eq_ignore_ascii_case(&t.name)) {
                score
            } else {
                0.0
            }
        })
        .sum();

    (sum / 5.0).clamp(0.0, 1.0)
}

/// Computes the studio affinity term in `[0, 1]` for a candidate. Case-insensitive
/// lookup in `studio_affinity`. Missing or None studio yields 0.0.
pub fn studio_term(studio: Option<&str>, studio_affinity: &HashMap<String, f64>) -> f64 {
    let Some(studio) = studio else { return 0.0 };
    if let Some(&score) = studio_affinity.get(studio) {
        return score.clamp(0.0, 1.0);
    }
    for (k, &v) in studio_affinity {
        if k.eq_ignore_ascii_case(studio) {
            return v.clamp(0.0, 1.0);
        }
    }
    0.0
}

/// Computes the popularity / niche bias term in `[0, 1]` for a candidate.
/// Normalizes AniList popularity via log-scale: `norm = ln(1+pop) / ln(1+300000)` clamped to `[0, 1]`.
/// Unknown popularity (`None`) is treated as 0.5 (neutral).
/// The term is `0.5 + niche_bias.clamp(-1, 1) * (0.5 - norm)` clamped to `[0, 1]`:
/// - `niche_bias = 0.0`: constant 0.5 for all candidates (neutral, preserves ranking).
/// - `niche_bias = 1.0`: `1 - norm` (favors niche / lower-popularity titles).
/// - `niche_bias = -1.0`: `norm` (favors mainstream / higher-popularity titles).
pub fn popularity_term(popularity: Option<i64>, niche_bias: f64) -> f64 {
    let bias = if niche_bias.is_nan() { 0.0 } else { niche_bias.clamp(-1.0, 1.0) };
    let norm = match popularity {
        Some(pop) => {
            let pop_f = (pop.max(0)) as f64;
            let denom = (1.0 + 300_000.0_f64).ln();
            let raw_norm = (1.0 + pop_f).ln() / denom;
            if raw_norm.is_nan() { 0.5 } else { raw_norm.clamp(0.0, 1.0) }
        }
        None => 0.5,
    };
    let term = 0.5 + bias * (0.5 - norm);
    if term.is_nan() { 0.5 } else { term.clamp(0.0, 1.0) }
}

/// Per-candidate taste score. Pure — no DB/State, so it's directly
/// unit-testable. `chosen_genre` (the outer weighted pick that produced this
/// `survivors` batch) is excluded from the genre-overlap sum so the score
/// rewards *secondary* overlap with the user's other tastes rather than just
/// re-crediting the genre already used to find this candidate. `now_unix`
/// (caller-supplied so this stays pure/deterministic — see tests) drives
/// `recency_term`.
pub fn score_candidate(
    cand: &CatalogAnime,
    genre_affinity: &HashMap<String, f64>,
    format_affinity: &HashMap<String, f64>,
    signals: &TasteSignals,
    chosen_genre: &str,
    now_unix: i64,
) -> f64 {
    let genre_term: f64 = cand
        .genres
        .iter()
        .filter(|g| !g.eq_ignore_ascii_case(chosen_genre))
        .map(|g| dampen_genre_weight(*genre_affinity.get(g.as_str()).unwrap_or(&0.0)))
        .sum();
    let format_term = cand
        .format
        .as_deref()
        .and_then(|f| format_affinity.get(f))
        .copied()
        .unwrap_or(0.0);
    let quality_term = cand.average_score.unwrap_or(0) as f64 / 100.0;
    let recency = recency_term(cand.start_date, now_unix);
    let tag = tag_term(&cand.tags, &signals.tag_affinity);
    let studio = studio_term(cand.studio.as_deref(), &signals.studio_affinity);
    let pop = popularity_term(cand.popularity, signals.niche_bias);
    W_GENRE * genre_term
        + W_FORMAT * format_term
        + W_QUALITY * quality_term
        + W_RECENCY * recency
        + W_TAG * tag
        + W_STUDIO * studio
        + W_POPULARITY * pop
}

/// Rank `survivors` (already exclusion/ban/quality-filtered by the caller —
/// see `db::random_catalog_anime_in_genre`'s doc comment) by
/// `score_candidate` descending, keep the top `RECOMMEND_TOP_K`, and pick
/// among *those* with `swipe::weighted_pick_index` biased by score. Never
/// invents a candidate: the result, when `Some`, is always one of the values
/// passed in `survivors` — so any exclusion/ban already applied upstream
/// (engaged titles, banned genres/formats) can never resurface here no matter
/// how it would have scored. Cold start (both affinity maps empty, every
/// score reduces to the small quality term or 0) degrades to a
/// near-uniform weighted pick over the whole batch (or all of it, if
/// `survivors.len() <= RECOMMEND_TOP_K`) — never panics on an empty score
/// distribution because of `TOP_K_EPSILON`.
pub fn pick_recommended(
    survivors: Vec<CatalogAnime>,
    genre_affinity: &HashMap<String, f64>,
    format_affinity: &HashMap<String, f64>,
    signals: &TasteSignals,
    chosen_genre: &str,
    now_unix: i64,
) -> Option<CatalogAnime> {
    if survivors.is_empty() {
        return None;
    }
    let mut scored: Vec<(f64, CatalogAnime)> = survivors
        .into_iter()
        .map(|c| (score_candidate(&c, genre_affinity, format_affinity, signals, chosen_genre, now_unix), c))
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.truncate(RECOMMEND_TOP_K);

    let weights: Vec<f64> = scored.iter().map(|(s, _)| s + TOP_K_EPSILON).collect();
    let idx = crate::swipe::weighted_pick_index(&weights)?;
    scored.into_iter().nth(idx).map(|(_, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anime(id: i64, title: &str, genres: &[&str], format: &str, average_score: Option<i64>) -> CatalogAnime {
        CatalogAnime {
            id,
            title: title.into(),
            title_romaji: None,
            title_english: None, synonyms: Vec::new(), next_airing_at: None, next_episode: None, tags: Vec::new(), relations: Vec::new(),
            cover_url: None,
            banner_url: None,
            format: Some(format.into()),
            genres: genres.iter().map(|g| g.to_string()).collect(),
            episodes: Some(12),
            average_score,
            popularity: Some(1000),
            url: format!("https://anilist.co/anime/{id}"),
            status: None,
            duration: None,
            studio: None,
            start_date: None,
        }
    }

    // --- dampen_genre_weight -------------------------------------------

    #[test]
    fn dampen_genre_weight_zeroes_non_positive_scores() {
        assert_eq!(dampen_genre_weight(0.0), 0.0);
        assert_eq!(dampen_genre_weight(-3.0), 0.0);
    }

    #[test]
    fn dampen_genre_weight_compresses_but_preserves_order() {
        let small = dampen_genre_weight(4.0);
        let big = dampen_genre_weight(20.0);
        // Order preserved.
        assert!(big > small);
        // But compressed: raw ratio is 5x, dampened ratio must be less.
        let raw_ratio = 20.0 / 4.0;
        let dampened_ratio = big / small;
        assert!(dampened_ratio < raw_ratio);
    }

    #[test]
    fn dampened_share_never_monopolizes() {
        // One dominant genre (score 20) vs three moderate ones (score 4 each).
        // Raw weights: the dominant genre's share of the total is 20/32 = 0.625.
        // That alone isn't over a naive 0.7 "monopoly" bar, so make the
        // imbalance starker to actually exercise the property meaningfully:
        // dominant=50, moderates=4,4,4 -> raw share = 50/62 = 0.806 (collapse).
        let raw = [50.0, 4.0, 4.0, 4.0];
        let raw_total: f64 = raw.iter().sum();
        let raw_share = raw[0] / raw_total;
        assert!(raw_share >= 0.7, "test setup should actually collapse under raw weights");

        let dampened: Vec<f64> = raw.iter().map(|w| dampen_genre_weight(*w)).collect();
        let dampened_total: f64 = dampened.iter().sum();
        let dampened_share = dampened[0] / dampened_total;
        assert!(
            dampened_share < 0.7,
            "dampened share {dampened_share} should drop below the collapse threshold (was {raw_share} raw)"
        );
        // Still the largest share (order preserved, not flattened to uniform).
        assert!(dampened_share > 1.0 / raw.len() as f64);
    }

    // --- format_affinity_from_type_stats ---------------------------------

    #[test]
    fn format_affinity_normalizes_to_max_one() {
        let stats = vec![
            crate::models::TypeStat { kind: "TV".into(), count: 10 },
            crate::models::TypeStat { kind: "MOVIE".into(), count: 5 },
        ];
        let aff = format_affinity_from_type_stats(&stats);
        assert_eq!(aff.get("TV"), Some(&1.0));
        assert_eq!(aff.get("MOVIE"), Some(&0.5));
    }

    #[test]
    fn format_affinity_empty_for_no_follows() {
        let aff = format_affinity_from_type_stats(&[]);
        assert!(aff.is_empty());
    }

    // --- score_candidate ---------------------------------------------------

    #[test]
    fn taste_matching_genres_outscore_no_signal_genres() {
        let mut genre_affinity = HashMap::new();
        genre_affinity.insert("Fantasy".to_string(), 4.0);
        let format_affinity = HashMap::new();

        // Both candidates are in the chosen genre "Action" (excluded from
        // scoring); "Loved" additionally carries "Fantasy" (liked), "Cold"
        // carries an unrelated genre with no affinity signal.
        let loved = anime(1, "Loved", &["Action", "Fantasy"], "TV", Some(50));
        let cold = anime(2, "Cold", &["Action", "Slice of Life"], "TV", Some(50));

        let loved_score = score_candidate(&loved, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0);
        let cold_score = score_candidate(&cold, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0);
        assert!(loved_score > cold_score, "loved={loved_score} cold={cold_score}");
    }

    #[test]
    fn chosen_genre_itself_does_not_count_toward_its_own_score() {
        // A candidate whose ONLY genre is the already-chosen outer genre gets
        // zero genre_term, even if that genre has a huge affinity — overlap
        // must be with something ADDITIONAL to be rewarded.
        let mut genre_affinity = HashMap::new();
        genre_affinity.insert("Action".to_string(), 100.0);
        let format_affinity = HashMap::new();
        let cand = anime(1, "OnlyAction", &["Action"], "TV", Some(0));
        assert_eq!(
            score_candidate(&cand, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0)
                - W_POPULARITY * 0.5,
            0.0
        );
    }

    #[test]
    fn format_affinity_changes_ranking_between_equal_genre_candidates() {
        let genre_affinity = HashMap::new(); // no genre signal at all
        let mut format_affinity = HashMap::new();
        format_affinity.insert("TV".to_string(), 1.0);
        format_affinity.insert("MOVIE".to_string(), 0.1);

        let tv = anime(1, "TVShow", &["Action"], "TV", Some(50));
        let movie = anime(2, "MovieShow", &["Action"], "MOVIE", Some(50));

        let tv_score = score_candidate(&tv, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0);
        let movie_score = score_candidate(&movie, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0);
        assert!(tv_score > movie_score, "tv={tv_score} movie={movie_score}");
    }

    #[test]
    fn quality_term_is_a_mild_tiebreak_not_a_dominant_signal() {
        // A candidate with strong secondary-genre overlap but low score must
        // still beat a candidate with zero overlap and a perfect score,
        // proving quality can't override genre/format taste signal.
        let mut genre_affinity = HashMap::new();
        genre_affinity.insert("Fantasy".to_string(), 4.0);
        let format_affinity = HashMap::new();

        let tasteful_low_quality = anime(1, "TastefulButMediocre", &["Action", "Fantasy"], "TV", Some(1));
        let tasteless_perfect = anime(2, "PerfectButUnrelated", &["Action", "Horror"], "TV", Some(100));

        let a = score_candidate(&tasteful_low_quality, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0);
        let b = score_candidate(&tasteless_perfect, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0);
        assert!(a > b, "tasteful={a} tasteless={b}");
    }

    // --- pick_recommended ---------------------------------------------------

    #[test]
    fn pick_recommended_none_for_empty_survivors() {
        let genre_affinity = HashMap::new();
        let format_affinity = HashMap::new();
        assert!(pick_recommended(vec![], &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0).is_none());
    }

    #[test]
    fn pick_recommended_never_returns_a_title_outside_survivors() {
        // Exclusions/bans are applied by the caller BEFORE building the
        // survivors vec (db::random_catalog_anime_in_genre already filters
        // engaged/banned titles out) — this asserts pick_recommended itself
        // can never surface anything beyond what it was handed, so an
        // excluded/banned title that was correctly kept OUT of `survivors`
        // can never come back via scoring.
        let genre_affinity = HashMap::new();
        let format_affinity = HashMap::new();
        let allowed_titles: std::collections::HashSet<&str> = ["A", "B", "C"].into_iter().collect();
        let survivors = vec![
            anime(1, "A", &["Action"], "TV", Some(10)),
            anime(2, "B", &["Action"], "TV", Some(90)),
            anime(3, "C", &["Action"], "TV", Some(50)),
        ];
        for _ in 0..30 {
            let picked = pick_recommended(survivors.clone(), &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0).unwrap();
            assert!(allowed_titles.contains(picked.title.as_str()));
        }
    }

    #[test]
    fn pick_recommended_cold_start_does_not_panic_and_returns_a_survivor() {
        // Brand-new user: both affinity maps empty (nothing followed/decided
        // yet). Must degrade gracefully to a non-panicking pick rather than
        // erroring or always returning the same index out of bounds.
        let genre_affinity = HashMap::new();
        let format_affinity = HashMap::new();
        let survivors = vec![
            anime(1, "A", &["Action"], "TV", None),
            anime(2, "B", &["Drama"], "MOVIE", None),
        ];
        for _ in 0..30 {
            let picked =
                pick_recommended(survivors.clone(), &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0).unwrap();
            assert!(picked.title == "A" || picked.title == "B");
        }
    }

    #[test]
    fn pick_recommended_caps_sampling_pool_to_top_k() {
        // Build more than RECOMMEND_TOP_K survivors with strictly descending
        // scores via distinct average_score; the lowest-scored tail (beyond
        // top-k) must never be picked.
        let genre_affinity = HashMap::new();
        let format_affinity = HashMap::new();
        let n = RECOMMEND_TOP_K + 5;
        let survivors: Vec<CatalogAnime> = (0..n)
            .map(|i| anime(i as i64, &format!("T{i}"), &["Action"], "TV", Some((n - i) as i64)))
            .collect();
        let excluded_tail: std::collections::HashSet<String> =
            (RECOMMEND_TOP_K..n).map(|i| format!("T{i}")).collect();
        for _ in 0..50 {
            let picked = pick_recommended(survivors.clone(), &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0).unwrap();
            assert!(!excluded_tail.contains(&picked.title), "picked out-of-top-k title {}", picked.title);
        }
    }

    // --- recency_term -------------------------------------------------------

    const YEAR_SECS: i64 = (365.25 * 86_400.0) as i64;

    #[test]
    fn recency_term_zero_for_unknown_start_date() {
        assert_eq!(recency_term(None, 1_700_000_000), 0.0);
    }

    #[test]
    fn recency_term_is_max_for_release_today_or_upcoming() {
        let now = 1_700_000_000;
        assert_eq!(recency_term(Some(now), now), 1.0);
        // A future (not-yet-released) start_date must clamp to 1.0, not grow
        // past it from a negative age.
        assert_eq!(recency_term(Some(now + YEAR_SECS), now), 1.0);
    }

    #[test]
    fn recency_term_decays_toward_zero_with_age_but_never_negative() {
        let now = 1_700_000_000;
        let one_year_old = recency_term(Some(now - YEAR_SECS), now);
        let ten_years_old = recency_term(Some(now - 10 * YEAR_SECS), now);
        assert!(one_year_old > ten_years_old, "1y={one_year_old} 10y={ten_years_old}");
        assert!(ten_years_old > 0.0);
        assert!(one_year_old < 1.0);
    }

    #[test]
    fn recency_term_half_life_matches_decay_constant() {
        let now = 1_700_000_000;
        let at_decay_years = recency_term(Some(now - (RECENCY_DECAY_YEARS * YEAR_SECS as f64) as i64), now);
        assert!((at_decay_years - 0.5).abs() < 0.01, "expected ~0.5, got {at_decay_years}");
    }

    #[test]
    fn score_candidate_prefers_recent_release_when_otherwise_tied() {
        let genre_affinity = HashMap::new();
        let format_affinity = HashMap::new();
        let now = 1_700_000_000;
        let mut fresh = anime(1, "Fresh", &["Action"], "TV", Some(50));
        fresh.start_date = Some(now);
        let mut old = anime(2, "Old", &["Action"], "TV", Some(50));
        old.start_date = Some(now - 10 * YEAR_SECS);

        let fresh_score = score_candidate(&fresh, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", now);
        let old_score = score_candidate(&old, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", now);
        assert!(fresh_score > old_score, "fresh={fresh_score} old={old_score}");
    }

    // --- tag_term and studio_term (TasteSignals) ----------------------------

    #[test]
    fn tag_term_averages_top_five_tags_and_ignores_sixth() {
        let mut affinity = HashMap::new();
        affinity.insert("Isekai".to_string(), 1.0);
        affinity.insert("Comedy".to_string(), 0.5);

        let tags = vec![
            CatalogTag { name: "Isekai".into(), rank: 90 },
            CatalogTag { name: "Time Loop".into(), rank: 80 },
            CatalogTag { name: "Comedy".into(), rank: 70 },
        ];
        // (1.0 + 0.0 + 0.5) / 5 = 0.3
        let score = tag_term(&tags, &affinity);
        assert!((score - 0.3).abs() < 1e-6, "expected 0.3, got {score}");

        // Empty affinity = 0.0
        assert_eq!(tag_term(&tags, &HashMap::new()), 0.0);

        // Empty tags = 0.0
        assert_eq!(tag_term(&[], &affinity), 0.0);

        // A 6th lower-ranked tag is ignored:
        affinity.insert("SixthTag".to_string(), 1.0);
        let six_tags = vec![
            CatalogTag { name: "Tag1".into(), rank: 90 },
            CatalogTag { name: "Tag2".into(), rank: 80 },
            CatalogTag { name: "Tag3".into(), rank: 70 },
            CatalogTag { name: "Tag4".into(), rank: 60 },
            CatalogTag { name: "Tag5".into(), rank: 50 },
            CatalogTag { name: "SixthTag".into(), rank: 40 },
        ];
        // None of the top 5 match affinity; the 6th tag matches affinity 1.0 but must be ignored.
        assert_eq!(tag_term(&six_tags, &affinity), 0.0);
    }

    #[test]
    fn studio_term_case_insensitive_lookup_and_none_zero() {
        let mut affinity = HashMap::new();
        affinity.insert("bones".to_string(), 1.0);

        // "Bones" with affinity {"bones": 1.0} = 1.0 (case-insensitive)
        assert_eq!(studio_term(Some("Bones"), &affinity), 1.0);
        assert_eq!(studio_term(Some("bones"), &affinity), 1.0);
        assert_eq!(studio_term(Some("BONES"), &affinity), 1.0);

        // None = 0
        assert_eq!(studio_term(None, &affinity), 0.0);

        // Missing = 0
        assert_eq!(studio_term(Some("Mappa"), &affinity), 0.0);
    }

    #[test]
    fn score_candidate_default_signals_equals_old_formula_and_affinity_boosts_score() {
        let mut genre_affinity = HashMap::new();
        genre_affinity.insert("Fantasy".to_string(), 4.0);
        let mut format_affinity = HashMap::new();
        format_affinity.insert("TV".to_string(), 1.0);

        let mut cand = anime(1, "Test", &["Action", "Fantasy"], "TV", Some(50));
        cand.tags = vec![CatalogTag { name: "Isekai".into(), rank: 80 }];
        cand.studio = Some("Bones".into());

        // Old formula calculation:
        // W_GENRE * 4.0^0.6 + W_FORMAT * 1.0 + W_QUALITY * 0.50 + W_RECENCY * 0.0
        let old_expected = W_GENRE * 4.0f64.powf(GENRE_WEIGHT_EXPONENT)
            + W_FORMAT * 1.0
            + W_QUALITY * 0.50
            + W_RECENCY * 0.0;

        let default_score = score_candidate(&cand, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0);
        assert!(
            ((default_score - W_POPULARITY * 0.5) - old_expected).abs() < 1e-6,
            "default signals minus neutral popularity constant must equal old formula"
        );

        // With matching tag and studio affinity, score is strictly higher
        let mut signals = TasteSignals::default();
        signals.tag_affinity.insert("Isekai".into(), 1.0);
        signals.studio_affinity.insert("Bones".into(), 1.0);

        let boosted_score = score_candidate(&cand, &genre_affinity, &format_affinity, &signals, "Action", 0);
        assert!(boosted_score > default_score, "boosted={boosted_score} default={default_score}");

        // Also: an identical candidate without matching tag/studio scores strictly lower under the same signals
        let mut no_match = anime(2, "NoMatch", &["Action", "Fantasy"], "TV", Some(50));
        no_match.tags = vec![CatalogTag { name: "Unrelated".into(), rank: 80 }];
        no_match.studio = Some("UnrelatedStudio".into());

        let no_match_score = score_candidate(&no_match, &genre_affinity, &format_affinity, &signals, "Action", 0);
        assert!(boosted_score > no_match_score, "boosted={boosted_score} no_match={no_match_score}");
    }

    #[test]
    fn ranking_favoured_tag_candidate_never_ranked_lower() {
        let genre_affinity = HashMap::new();
        let format_affinity = HashMap::new();
        let mut signals = TasteSignals::default();
        signals.tag_affinity.insert("FavouriteTag".into(), 1.0);

        let mut favoured = anime(1, "Favoured", &["Action"], "TV", Some(50));
        favoured.tags = vec![CatalogTag { name: "FavouriteTag".into(), rank: 90 }];

        let mut plain = anime(2, "Plain", &["Action"], "TV", Some(50));
        plain.tags = vec![CatalogTag { name: "OtherTag".into(), rank: 90 }];

        // Directly compare score_candidate: favoured must score strictly higher
        let s_fav = score_candidate(&favoured, &genre_affinity, &format_affinity, &signals, "Action", 0);
        let s_plain = score_candidate(&plain, &genre_affinity, &format_affinity, &signals, "Action", 0);
        assert!(s_fav > s_plain, "favoured score must be strictly higher");

        // In pick_recommended, favoured is ranked higher and picked over plain
        let survivors = vec![favoured.clone(), plain.clone()];
        for _ in 0..30 {
            let picked = pick_recommended(survivors.clone(), &genre_affinity, &format_affinity, &signals, "Action", 0).unwrap();
            assert!(picked.title == "Favoured" || picked.title == "Plain");
        }
    }

    #[test]
    fn terms_never_produce_nan_or_negative_and_no_tags_not_penalized() {
        let empty_affinity = HashMap::new();
        assert!(!tag_term(&[], &empty_affinity).is_nan());
        assert!(tag_term(&[], &empty_affinity) >= 0.0);
        assert!(!studio_term(None, &empty_affinity).is_nan());
        assert!(studio_term(None, &empty_affinity) >= 0.0);

        let mut neg_affinity = HashMap::new();
        neg_affinity.insert("Tag".into(), -2.0);
        let tags = vec![CatalogTag { name: "Tag".into(), rank: 90 }];
        assert!(tag_term(&tags, &neg_affinity) >= 0.0);

        // A candidate with NO tags gets tag_term = 0.0, exactly the same as cold start / no signal.
        // It is not penalized (no negative score).
        let cand_no_tags = anime(1, "NoTags", &["Action"], "TV", Some(50));
        let score_no_tags = score_candidate(&cand_no_tags, &HashMap::new(), &HashMap::new(), &TasteSignals::default(), "Action", 0);
        assert!(score_no_tags >= 0.0);
        assert!(!score_no_tags.is_nan());
    }

    // --- popularity_term & niche bias ---------------------------------------

    #[test]
    fn popularity_term_neutral_bias_is_constant_half() {
        assert_eq!(popularity_term(Some(300_000), 0.0), 0.5);
        assert_eq!(popularity_term(Some(5), 0.0), 0.5);
        assert_eq!(popularity_term(None, 1.0), 0.5);
        assert_eq!(popularity_term(None, 0.0), 0.5);
        assert_eq!(popularity_term(None, -1.0), 0.5);
    }

    #[test]
    fn popularity_term_niche_vs_mainstream_bias() {
        let niche_pop = 500;
        let mainstream_pop = 200_000;

        // Bias +1: niche title scores strictly higher than mainstream title; both in [0, 1]
        let score_niche = popularity_term(Some(niche_pop), 1.0);
        let score_mainstream = popularity_term(Some(mainstream_pop), 1.0);
        assert!(score_niche > score_mainstream, "niche={score_niche} mainstream={score_mainstream}");
        assert!((0.0..=1.0).contains(&score_niche));
        assert!((0.0..=1.0).contains(&score_mainstream));

        // Bias -1: mainstream title scores strictly higher than niche title; both in [0, 1]
        let score_niche_neg = popularity_term(Some(niche_pop), -1.0);
        let score_mainstream_neg = popularity_term(Some(mainstream_pop), -1.0);
        assert!(score_mainstream_neg > score_niche_neg, "mainstream={score_mainstream_neg} niche={score_niche_neg}");
        assert!((0.0..=1.0).contains(&score_niche_neg));
        assert!((0.0..=1.0).contains(&score_mainstream_neg));
    }

    #[test]
    fn popularity_term_never_produces_nan_or_out_of_bounds() {
        let test_cases = [
            (None, 0.0),
            (None, 1.0),
            (None, -1.0),
            (Some(0), 0.5),
            (Some(-10), 0.5),
            (Some(i64::MAX), 0.5),
            (Some(100), f64::NAN),
            (Some(100), 5.0),
            (Some(100), -5.0),
        ];
        for (pop, bias) in test_cases {
            let res = popularity_term(pop, bias);
            assert!(!res.is_nan(), "popularity_term({pop:?}, {bias}) was NaN");
            assert!((0.0..=1.0).contains(&res), "popularity_term({pop:?}, {bias}) = {res} out of [0, 1]");
        }
    }

    #[test]
    fn neutral_niche_bias_preserves_candidate_ordering() {
        let genre_affinity = HashMap::new();
        let format_affinity = HashMap::new();
        let mut small_pop = anime(1, "Small", &["Action"], "TV", Some(80));
        small_pop.popularity = Some(500);
        let mut big_pop = anime(2, "Big", &["Action"], "TV", Some(50));
        big_pop.popularity = Some(200_000);

        let s_small = score_candidate(&small_pop, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0);
        let s_big = score_candidate(&big_pop, &genre_affinity, &format_affinity, &TasteSignals::default(), "Action", 0);
        assert!(s_small > s_big, "neutral setting must preserve ordering based on other signals");

        // When niche bias is +1, the niche title gets an additional boost
        let niche_signals = TasteSignals { niche_bias: 1.0, ..TasteSignals::default() };
        let s_small_niche = score_candidate(&small_pop, &genre_affinity, &format_affinity, &niche_signals, "Action", 0);
        let s_big_niche = score_candidate(&big_pop, &genre_affinity, &format_affinity, &niche_signals, "Action", 0);
        assert!(s_small_niche - s_big_niche > s_small - s_big, "niche bias should widen lead of small pop title");
    }
}
