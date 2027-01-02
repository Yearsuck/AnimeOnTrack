//! Fuzzy title matching between AniList catalog titles (romaji/english) and
//! site search-result titles (Spanish/romaji, with noise like "Sub Español",
//! season suffixes, punctuation). Pure, no I/O — see
//! `commands::link_catalog_series` for the caller that feeds it real search
//! results.

use std::collections::{HashMap, HashSet};

/// One candidate title scraped off a search-results page.
pub struct TitleCandidate<'a> {
    pub title: &'a str,
    /// The candidate's source URL: `best_match_season_aware` reads the season off it.
    pub url: &'a str,
}

/// The winning candidate's index into the slice passed to `best_match`, plus
/// its score (for logging/debugging — callers don't need to re-derive it).
#[derive(Debug, Clone, PartialEq)]
pub struct MatchResult {
    pub index: usize,
    pub score: f64,
}

/// Below this score, `best_match` reports no match at all rather than a weak
/// guess — a wrong automatic link (real site URL, real episodes) is worse
/// than leaving a title unlinked, since `NoMatch` has a manual retry escape
/// hatch and a wrong link doesn't. Tuned against the fixture-driven test
/// cases in this module: decoys (different season, different show, unrelated
/// title with one shared word) score well below this, and true matches
/// (identical after normalization, or same title plus a stripped-off noise
/// suffix) always land above it.
pub const MATCH_THRESHOLD: f64 = 0.72;

/// Lowercase, strip accents, collapse punctuation/whitespace to single
/// spaces, then strip a short trailing noise-token set the site appends to
/// otherwise-clean titles ("Sub Español", "Latino", "Castellano", "HD",
/// "Online"). Not a general slugifier — just enough to make "Attack on
/// Titan" and "Attack on Titan Sub Español" compare equal.
///
/// Public (not just an internal `best_match` helper) because `db.rs` reuses
/// it to compare site-series titles against catalog titles for the
/// Descubrir-deck engaged-title exclusion (see
/// `db::engaged_series_titles`/`db::random_catalog_anime_in_genre`) — those
/// callers want the exact same normalization `best_match` uses internally,
/// not a second slightly-different implementation.
pub fn normalize_title(s: &str) -> String {
    strip_noise_suffixes(normalize_title_strict(s))
}

/// `normalize_title` **without** the trailing noise-suffix strip: lowercase,
/// accent-free, punctuation collapsed to single spaces, nothing dropped.
///
/// Callers that must not let the noise list do their matching for them use
/// this. `db::upsert_series`'s title fallback is the motivating one: under the
/// lenient `normalize_title`, two genuinely separate listing cards on the same
/// site that differ only by a noise token ("Naruto" and "Naruto Latino") compare
/// *equal*, and the fallback merged the second card onto the first row —
/// overwriting its slug/url/cover. Under this strict form they stay distinct,
/// while a re-scraped card whose title is byte-identical still matches.
pub fn normalize_title_strict(s: &str) -> String {
    // Every grouping of the library runs this over thousands of titles, nearly all plain ASCII.
    if s.is_ascii() {
        return collapse(s.len(), s.bytes().map(|b| b.to_ascii_lowercase() as char));
    }
    let lower = crate::genres::strip_accents(s).to_lowercase();
    collapse(lower.len(), lower.chars())
}

/// Letters and digits, with one space for whatever lies between them.
fn collapse(capacity: usize, chars: impl Iterator<Item = char>) -> String {
    let mut out = String::with_capacity(capacity);
    let mut gap = false;
    for c in chars {
        if !c.is_alphanumeric() {
            gap = true;
            continue;
        }
        if gap && !out.is_empty() {
            out.push(' ');
        }
        gap = false;
        out.push(c);
    }
    out
}

/// Is `s` made up of **nothing but** the noise tokens `normalize_title` strips
/// ("sub espanol", "latino", "castellano", "hd", "online")? Used to judge the
/// tail that one slug adds over another: a tail that is purely noise means the
/// two slugs describe two separate listing cards for (nominally) the same show,
/// not one card whose slug drifted. Empty input is not noise, it's nothing.
pub fn is_all_noise(s: &str) -> bool {
    let normalized = normalize_title_strict(s);
    !normalized.is_empty() && strip_noise_suffixes(normalized).is_empty()
}

/// Short, explicit noise-suffix list (see `normalize`'s doc comment). Order
/// doesn't matter — every suffix is retried after each successful strip, so
/// "... Sub Español HD" strips both in either order.
const NOISE_SUFFIXES: &[&str] = &["sub espanol", "latino", "castellano", "hd", "online"];

fn strip_noise_suffixes(mut current: String) -> String {
    loop {
        let mut stripped_any = false;
        for suffix in NOISE_SUFFIXES {
            if let Some(rest) = current.strip_suffix(suffix) {
                // Only a real word-boundary strip: either nothing precedes it,
                // or it's preceded by the space our own normalization always
                // inserts between words. Prevents e.g. stripping "hd" out of
                // a hypothetical title that happens to end in "...ahd" (no
                // boundary) — can't happen after our alnum-only collapse
                // anyway, but keep the check explicit rather than relying on
                // that invariant silently.
                if rest.is_empty() || rest.ends_with(' ') {
                    let kept = rest.trim_end().len();
                    current.truncate(kept);
                    stripped_any = true;
                    break;
                }
            }
        }
        if !stripped_any {
            break;
        }
    }
    current
}

/// One `anilist_catalog` row reduced to what local (no-network) linking needs.
pub struct CatalogTitleRow {
    pub id: i64,
    /// AniList's display title plus its romaji/english variants when stored.
    /// All are indexed, so a site row matches whichever spelling it uses.
    pub titles: Vec<String>,
    /// Alternative titles AniList lists. Indexed for exact/squashed lookups
    /// only, and never over a key a primary title owns: a popular remake that
    /// lists the original's name as a synonym must not steal it, and synonyms
    /// add no fuzzy candidates (too noisy). Kept apart from `titles`, which
    /// season checks read.
    pub synonyms: Vec<String>,
    /// Tiebreaker when several catalog rows normalize to the same title —
    /// remakes, shorts and specials routinely share a show's exact name, and
    /// the popular one is the entry a user means. Missing popularity reads
    /// as 0.
    pub popularity: i64,
}

/// Normalized-title -> AniList id lookup table, built once per linking run.
///
/// Deliberately exact-match only, no fuzzy scoring: this runs unattended over
/// every unlinked series at once, and `MATCH_THRESHOLD`'s "a wrong automatic
/// link is worse than no link" reasoning applies far harder here than it does
/// to `best_match`, which scores a handful of candidates the user just
/// searched for. Coverage comes instead from trying several reduced forms of
/// the site title (see `lookup`), each of which is still an exact match.
pub struct CatalogIndex {
    by_normalized_title: HashMap<String, (i64, i64)>,
    /// Exact squashed-title -> (id, popularity) table for matching titles
    /// that differ from catalog entries only by whitespace or punctuation.
    by_squashed_title: HashMap<String, (i64, i64)>,
    /// Parallel arrays for the fuzzy fallback: every catalog title's normalized
    /// form with its `(id, popularity)`. Indexed by position.
    fuzzy_titles: Vec<(String, i64, i64)>,
    /// Inverted token -> positions in `fuzzy_titles`, so a fuzzy lookup only
    /// scores catalog titles that share a real word with the query instead of
    /// all ~22k of them.
    token_index: HashMap<String, Vec<u32>>,
}

/// Minimum score for the fuzzy catalog fallback to *auto-link* a series.
/// Stricter than `MATCH_THRESHOLD` (which scores a handful of candidates the
/// user just searched): here it runs unattended over every unlinked row, and a
/// wrong automatic link is worse than none. 0.84 clears the 0.9 season-suffix
/// bonus ("…2nd Season" vs "…Temporada 2") and near-exact romaji/English
/// variants, while rejecting loose partial overlaps.
const FUZZY_LINK_THRESHOLD: f64 = 0.84;

/// Tokens shorter than this are skipped in the token index — anime romaji is
/// full of particles ("no", "wa", "de", "ni") that would bloat postings and
/// match everything. Distinctive words are longer.
const MIN_INDEX_TOKEN_LEN: usize = 4;

/// Minimum key length for the squashed exact-match tier in `CatalogIndex`.
/// Titles whose squashed key is shorter than this (e.g. "Nana", "Given", "Hero",
/// "K") are excluded from squashed matching to prevent false links on short,
/// ambiguous names.
pub const MIN_SQUASHED_KEY_LEN: usize = 6;

/// Fold Unicode apostrophes and quotation marks to ASCII single/double quotes,
/// so variant quotes (curly ’, ‘, modifier letter apostrophes ʼ, fullwidth ＇, “ ”)
/// don't prevent titles differing only by punctuation from matching.
pub(crate) fn fold_quotes(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            // Single quotes / apostrophes / modifier letter apostrophes / primes / accents
            '\'' | '‘' | '’' | '‚' | '‛' | '′' | '‵' | 'ʻ' | 'ʼ' | 'ʽ' | 'ʾ' | 'ʿ' | 'ˈ'
            | 'ˊ' | 'ˋ' | '´' | '`' | '＇' | '❛' | '❜' => '\'',
            // Double quotes / primes / guillemets / ornaments
            '"' | '“' | '”' | '„' | '‟' | '″' | '‶' | '«' | '»' | '＂' | '❝' | '❞' => '"',
            other => other,
        })
        .collect()
}

/// The title with its long vowels in letters, as AniList writes them ("Satō" is "Satou"). None when it has none.
pub fn spell_long_vowels(title: &str) -> Option<String> {
    let mut spelled = String::with_capacity(title.len() + 8);
    for c in title.chars() {
        match c {
            'ā' => spelled.push_str("aa"),
            'ī' => spelled.push_str("ii"),
            'ū' => spelled.push_str("uu"),
            'ē' => spelled.push_str("ei"),
            'ō' => spelled.push_str("ou"),
            'Ā' => spelled.push_str("Aa"),
            'Ī' => spelled.push_str("Ii"),
            'Ū' => spelled.push_str("Uu"),
            'Ē' => spelled.push_str("Ei"),
            'Ō' => spelled.push_str("Ou"),
            c => spelled.push(c),
        }
    }
    (spelled != title).then_some(spelled)
}

/// Squashed normalization: `normalize_title` with all whitespace removed,
/// plus Unicode apostrophes/quotes folded. Used as a second-tier exact lookup
/// in `CatalogIndex` to bridge titles differing only by spacing or punctuation
/// (e.g. "Dogulwang" vs "Dogul Wang", "Let’s Go" vs "Let's Go").
pub fn squashed_title(s: &str) -> String {
    let folded = fold_quotes(s);
    normalize_title(&folded)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

impl CatalogIndex {
    pub fn build(rows: &[CatalogTitleRow]) -> Self {
        let mut by_normalized_title: HashMap<String, (i64, i64)> = HashMap::new();
        let mut by_squashed_title: HashMap<String, (i64, i64)> = HashMap::new();
        let mut fuzzy_titles: Vec<(String, i64, i64)> = Vec::new();
        let mut token_index: HashMap<String, Vec<u32>> = HashMap::new();
        for row in rows {
            for title in &row.titles {
                let key = normalize_title(title);
                if key.is_empty() {
                    continue;
                }
                by_normalized_title
                    .entry(key.clone())
                    .and_modify(|existing| {
                        // Higher popularity wins; equal popularity resolves to
                        // the lower id so a run is reproducible regardless of
                        // the order rows came out of SQLite.
                        if row.popularity > existing.1
                            || (row.popularity == existing.1 && row.id < existing.0)
                        {
                            *existing = (row.id, row.popularity);
                        }
                    })
                    .or_insert((row.id, row.popularity));

                let squashed = squashed_title(title);
                if squashed.chars().count() >= MIN_SQUASHED_KEY_LEN {
                    by_squashed_title
                        .entry(squashed)
                        .and_modify(|existing| {
                            if row.popularity > existing.1
                                || (row.popularity == existing.1 && row.id < existing.0)
                            {
                                *existing = (row.id, row.popularity);
                            }
                        })
                        .or_insert((row.id, row.popularity));
                }

                let pos = fuzzy_titles.len() as u32;
                for tok in key.split_whitespace().filter(|t| t.len() >= MIN_INDEX_TOKEN_LEN) {
                    let postings = token_index.entry(tok.to_string()).or_default();
                    if postings.last() != Some(&pos) {
                        postings.push(pos);
                    }
                }
                fuzzy_titles.push((key, row.id, row.popularity));
            }
        }
        for row in rows {
            for syn in &row.synonyms {
                let key = normalize_title(syn);
                if !key.is_empty() {
                    by_normalized_title.entry(key).or_insert((row.id, row.popularity));
                }
                let squashed = squashed_title(syn);
                if squashed.chars().count() >= MIN_SQUASHED_KEY_LEN {
                    by_squashed_title.entry(squashed).or_insert((row.id, row.popularity));
                }
            }
        }
        Self { by_normalized_title, by_squashed_title, fuzzy_titles, token_index }
    }

    /// Best fuzzy catalog id for any of `queries`, or `None` when nothing clears
    /// `FUZZY_LINK_THRESHOLD`. Only catalog titles sharing a ≥4-char word with
    /// the query are scored (via `token_index`), so this stays cheap even over
    /// the whole catalog. A candidate whose extracted season number matches the
    /// query's always outranks one that doesn't, regardless of raw score or
    /// popularity — `score()`'s `same_franchise` floor treats every season of a
    /// show as an equally valid ≥0.9 match (by design, for callers that only
    /// care about franchise identity), which without this tie-break meant a
    /// "... Temporada 2" query reliably linked to season 1's AniList entry
    /// instead of season 2's: season 1 is usually both more popular and a
    /// tighter raw string match (nothing to explain away but the suffix
    /// itself), while season 2's title diverges more on wording ("2nd Season"
    /// vs "Temporada 2") despite being the actually-correct target. Only
    /// applied when both sides have an extractable number — an ambiguous side
    /// (no season marker at all, or one with no number like "The Final
    /// Season") doesn't get penalized, since that's not a real signal either
    /// way. Below that, ties break toward the more popular row, same as
    /// before — remakes and shorts reuse a show's words, and the popular
    /// entry is the one meant.
    pub fn fuzzy_lookup(&self, queries: &[&str]) -> Option<i64> {
        let mut best: Option<(bool, f64, i64, i64)> = None; // (season_match, score, popularity, id)
        for q in queries {
            let qn = normalize_title(q);
            if qn.is_empty() {
                continue;
            }
            let q_season = extract_season_number(&qn);
            // Candidate positions: union of postings for the query's real words.
            let mut seen: HashSet<u32> = HashSet::new();
            for tok in qn.split_whitespace().filter(|t| t.len() >= MIN_INDEX_TOKEN_LEN) {
                if let Some(postings) = self.token_index.get(tok) {
                    seen.extend(postings.iter().copied());
                }
            }
            for pos in seen {
                let (cand_norm, id, pop) = &self.fuzzy_titles[pos as usize];
                let s = link_score(&qn, cand_norm);
                if s < FUZZY_LINK_THRESHOLD {
                    continue;
                }
                let season_match = match (q_season, extract_season_number(cand_norm)) {
                    (Some(a), Some(b)) => a == b,
                    _ => true,
                };
                let better = match &best {
                    None => true,
                    Some((best_match, bs, bpop, _)) => {
                        (season_match && !best_match)
                            || (season_match == *best_match && (s > *bs || (s == *bs && pop > bpop)))
                    }
                };
                if better {
                    best = Some((season_match, s, *pop, *id));
                }
            }
        }
        best.map(|(_, _, _, id)| id)
    }

    /// First `candidates` entry with an exact normalized hit, so callers pass
    /// their forms most-specific first (the raw site title, then progressively
    /// reduced ones like the franchise base name).
    ///
    /// Lookup tiers:
    /// 1. Normal exact normalized key (`normalize_title`).
    /// 2. Squashed exact key (`squashed_title`), with all whitespace removed
    ///    and Unicode apostrophes/quotes folded, consulted AFTER normal exact
    ///    and BEFORE fuzzy lookup. Squashed keys shorter than 6 characters
    ///    are rejected to prevent over-eager links on short/ambiguous titles.
    pub fn lookup(&self, candidates: &[&str]) -> Option<i64> {
        // Tier 1: exact normalized match across candidates.
        if let Some(id) = candidates.iter().find_map(|candidate| {
            let key = normalize_title(candidate);
            if key.is_empty() {
                return None;
            }
            self.by_normalized_title.get(&key).map(|(id, _)| *id)
        }) {
            return Some(id);
        }

        // Tier 2: squashed exact match across candidates.
        candidates.iter().find_map(|candidate| {
            let key = squashed_title(candidate);
            if key.chars().count() < MIN_SQUASHED_KEY_LEN {
                return None;
            }
            self.by_squashed_title.get(&key).map(|(id, _)| *id)
        })
    }

    /// Whether the index holds no titles at all — every catalog title
    /// normalized to nothing, or the catalog was empty. Part of the type's
    /// public surface (asserted by tests); `#[allow]` because the production
    /// caller happens to check emptiness a different way.
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.by_normalized_title.is_empty()
    }
}

pub(crate) fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }
    let mut dp = vec![0usize; m + 1];
    for (j, cell) in dp.iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        let mut prev_diag = dp[0];
        dp[0] = i;
        for j in 1..=m {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let deletion = dp[j] + 1;
            let insertion = dp[j - 1] + 1;
            let substitution = prev_diag + cost;
            prev_diag = dp[j];
            dp[j] = deletion.min(insertion).min(substitution);
        }
    }
    dp[m]
}

/// 1.0 for identical strings, trending toward 0.0 as edit distance grows
/// relative to the longer string's length.
fn levenshtein_ratio(a: &str, b: &str) -> f64 {
    let max_len = a.chars().count().max(b.chars().count());
    if max_len == 0 {
        return 1.0;
    }
    1.0 - (levenshtein(a, b) as f64 / max_len as f64)
}

/// Jaccard similarity over whitespace-split token sets.
fn jaccard(a: &str, b: &str) -> f64 {
    let sa: HashSet<&str> = a.split_whitespace().collect();
    let sb: HashSet<&str> = b.split_whitespace().collect();
    if sa.is_empty() && sb.is_empty() {
        return 1.0;
    }
    let intersection = sa.intersection(&sb).count();
    let union = sa.union(&sb).count();
    if union == 0 {
        0.0
    } else {
        intersection as f64 / union as f64
    }
}

/// Season/part marker words: tokens that denote a later season/part of the
/// *same* show rather than a distinct work. Deliberately excludes "movie",
/// "ova", "special", "arc"/"saga" — those name different content, and treating
/// them as season markers would import the wrong episodes.
const SEASON_MARKERS: &[&str] =
    &["season", "temporada", "part", "parte", "cour", "final", "the", "stage"];
const ROMAN_NUMERALS: &[&str] = &["ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];

fn is_ascii_int(t: &str) -> bool {
    !t.is_empty() && t.chars().all(|c| c.is_ascii_digit())
}

/// Spelled-out ordinal words ("second".."sixth", Spanish "segunda".."sexta" / "segundo".."sexto").
/// Deliberately excludes "first"/"primera" so franchise bases like "Initial D First Stage"
/// remain distinct from "Initial D Second Stage" without merging distinct works.
pub(crate) fn spelled_ordinal_num(t: &str) -> Option<u32> {
    match t {
        "second" | "segunda" | "segundo" => Some(2),
        "third" | "tercera" | "tercero" => Some(3),
        "fourth" | "cuarta" | "cuarto" => Some(4),
        "fifth" | "quinta" | "quinto" => Some(5),
        "sixth" | "sexta" | "sexto" => Some(6),
        _ => None,
    }
}

/// Drop trailing season/part markers from `tokens`, testing each token's
/// normalized form via `normalize` (identity for already-normalized input —
/// see `franchise_base` — or real normalization for raw display tokens, as
/// `db::stats::franchise_display_title` needs).
///
/// Single home for logic that used to be byte-for-byte duplicated here and in
/// `db::stats` — the same char-boundary panic on multi-byte titles (roman
/// numerals, Cyrillic, fullwidth, fractions) had to be fixed independently in
/// both copies once already; a future change to the marker list only needs
/// to happen in one place now.
///
/// Drops marker words ("season", "temporada", "part", "final", "the", …),
/// ordinals ("2nd", "second"..), Roman numerals ("ii".."x"), and a bare integer **only
/// when a marker word immediately precedes it** ("... part 2" → the 2 goes;
/// "steins gate 0" → the 0 stays, because no marker precedes it, so it's part
/// of the title of a distinct work). Order-aware on purpose — a token *set*
/// can't tell "Part 2" (same show, later part) from "Steins;Gate 0" (a
/// different work).
pub(crate) fn strip_season_markers(
    mut tokens: Vec<&str>,
    normalize: impl Fn(&str) -> String,
) -> Vec<&str> {
    let is_marker = |t: &str| SEASON_MARKERS.contains(&t);
    let is_int = is_ascii_int;
    let is_ordinal = |t: &str| {
        if spelled_ordinal_num(t).is_some() {
            return true;
        }
        // char-boundary safe: use strip_suffix instead of byte indexing.
        // Titles can contain multi-byte Unicode (roman numerals, Cyrillic,
        // superscripts, fullwidth, fractions). Byte-slicing panics on non-char
        // boundaries; in #[tauri::command] paths on the main thread this aborts
        // the whole process (FAST_FAIL_FATAL_APP_EXIT).
        let Some(head) = t
            .strip_suffix("st")
            .or_else(|| t.strip_suffix("nd"))
            .or_else(|| t.strip_suffix("rd"))
            .or_else(|| t.strip_suffix("th"))
        else {
            return false;
        };
        !head.is_empty() && head.chars().all(|c| c.is_ascii_digit())
    };
    // A trailing 4-digit year (1900–2099) is a re-release tag ("Fruits Basket
    // (2019)", "Hunter x Hunter 2011"), not a distinct work — strip it so year
    // variants reduce to the same base.
    let is_year = |t: &str| t.len() == 4 && is_int(t) && (t.starts_with("19") || t.starts_with("20"));

    let mut popped_any = false;
    while let Some(&last) = tokens.last() {
        let normalized = normalize(last);
        if is_marker(&normalized) || is_ordinal(&normalized) || ROMAN_NUMERALS.contains(&normalized.as_str())
            || is_year(&normalized)
        {
            tokens.pop();
            popped_any = true;
            continue;
        }
        if is_int(&normalized) {
            let introduced_by_marker =
                tokens.len() >= 2 && is_marker(&normalize(tokens[tokens.len() - 2]));
            if introduced_by_marker {
                tokens.pop(); // the number
                tokens.pop(); // its preceding marker word
                popped_any = true;
                continue;
            }
        }
        // Delimiters or connectors between/before season markers (e.g. "&" or "-"
        // in "... - 2nd & 3rd STAGE") — only strip when season markers have been popped.
        if popped_any
            && (normalized.is_empty()
                || normalized == "-"
                || normalized == "&"
                || normalized == "and"
                || normalized == "y")
        {
            tokens.pop();
            continue;
        }
        break;
    }
    tokens
}

/// Best-effort trailing season NUMBER a normalized title encodes: "temporada
/// 2"/"season 2" -> `Some(2)`, "2nd season" -> `Some(2)`, a bare trailing
/// roman numeral ("iii") -> `Some(3)`, no season indicator at all -> `Some(1)`
/// (the convention an unsuffixed title means season 1). Returns `None` only
/// when a season marker is clearly present but doesn't resolve to a number
/// ("the final season") — that case must stay ambiguous rather than default
/// to 1, or a "Final Season" query could wrongly outrank the correct entry
/// against an unrelated season-1 title that happens to share more surface
/// text. Used by `CatalogIndex::fuzzy_lookup` to break ties `score()`'s
/// season-blind `same_franchise` floor can't.
pub fn extract_season_number(normalized_title: &str) -> Option<u32> {
    let tokens: Vec<&str> = normalized_title.split_whitespace().collect();
    let is_marker = |t: &str| SEASON_MARKERS.contains(&t);
    let is_explicit_marker = |t: &str| is_marker(t) && t != "the";
    let roman_num = |t: &str| ROMAN_NUMERALS.iter().position(|r| *r == t).map(|i| i as u32 + 2);
    let ordinal_num = |t: &str| -> Option<u32> {
        if let Some(n) = spelled_ordinal_num(t) {
            return Some(n);
        }
        let head = t
            .strip_suffix("st")
            .or_else(|| t.strip_suffix("nd"))
            .or_else(|| t.strip_suffix("rd"))
            .or_else(|| t.strip_suffix("th"))?;
        (!head.is_empty() && head.chars().all(|c| c.is_ascii_digit()))
            .then(|| head.parse().ok())
            .flatten()
    };

    // Explicit marker/number pairs are authoritative even when a title also
    // contains an unrelated Roman numeral ("Act II Temporada 2").
    for i in 0..tokens.len().saturating_sub(1) {
        if !is_explicit_marker(tokens[i]) {
            continue;
        }
        if is_ascii_int(tokens[i + 1]) {
            if let Ok(n) = tokens[i + 1].parse() {
                return Some(n);
            }
        }
        if let Some(n) = spelled_ordinal_num(tokens[i + 1]) {
            return Some(n);
        }
    }
    for i in 0..tokens.len().saturating_sub(1) {
        if !is_explicit_marker(tokens[i + 1]) {
            continue;
        }
        if let Some(n) = ordinal_num(tokens[i]) {
            let multi_range = (i >= 1 && ordinal_num(tokens[i - 1]).is_some())
                || (i >= 2
                    && (tokens[i - 1] == "and" || tokens[i - 1] == "to" || tokens[i - 1] == "y")
                    && ordinal_num(tokens[i - 2]).is_some());
            if !multi_range {
                return Some(n);
            }
        }
    }

    let &last = tokens.last()?;
    if let Some(n) = roman_num(last) {
        return Some(n);
    }
    if let Some(n) = spelled_ordinal_num(last) {
        return Some(n);
    }
    if tokens.len() >= 2 {
        let prev = tokens[tokens.len() - 2];
        // "... 2nd Season" / "... Second Season": ordinal immediately before the marker word.
        if is_marker(last) {
            if let Some(n) = ordinal_num(prev) {
                // A multi-ordinal range like "... 2nd 3rd stage" names an arc or
                // stage span, not a single season number.
                let multi_range = tokens.len() >= 3 && (
                    ordinal_num(tokens[tokens.len() - 3]).is_some()
                    || (tokens.len() >= 4
                        && (tokens[tokens.len() - 3] == "and"
                            || tokens[tokens.len() - 3] == "to"
                            || tokens[tokens.len() - 3] == "y")
                        && ordinal_num(tokens[tokens.len() - 4]).is_some())
                );
                if !multi_range {
                    return Some(n);
                }
            }
        }
        // "... Temporada 2" / "... Part 2": marker word immediately before
        // a plain integer.
        if is_ascii_int(last) && is_marker(prev) {
            if let Ok(n) = last.parse() {
                return Some(n);
            }
        }
        // "... Temporada Segunda": marker word immediately before spelled ordinal.
        if is_marker(prev) {
            if let Some(n) = spelled_ordinal_num(last) {
                return Some(n);
            }
        }
    }
    if tokens.iter().any(|&t| (is_marker(t) && t != "the") || roman_num(t).is_some()) {
        None
    } else {
        Some(1)
    }
}

/// Extract a season from a raw title, including a Roman numeral or integer
/// immediately before a subtitle colon.
pub(crate) fn extract_season_number_from_title(title: &str) -> Option<u32> {
    let normalized = normalize_title(title);
    extract_season_number(&normalized).or_else(|| {
        title
            .split_once(':')
            .and_then(|(head, _)| extract_season_number(&normalize_title(head)))
    })
}

/// The "franchise base" of a normalized title: the same title with any
/// trailing season/part markers stripped — see `strip_season_markers`. Input
/// is already normalized, so tokens are tested as-is (identity closure).
pub(crate) fn franchise_base(norm: &str) -> String {
    strip_season_markers(norm.split_whitespace().collect(), |t| t.to_string()).join(" ")
}

/// Do two normalized titles reduce to the same franchise base — i.e. are they
/// the same show differing only by a season/part/year suffix? Guarded so the
/// shared base is substantial: either **≥2 tokens** ("attack on titan") or a
/// single token of **≥4 chars** ("bleach", "overlord"). This still admits the
/// many one-word franchises with numbered seasons while rejecting a bare short
/// word ("one", "the", a lone roman numeral) that could collapse unrelated
/// shows. An empty base (two pure season markers) never matches.
///
/// Also accepts bases where subtitle and main-title clauses are transposed
/// across a colon (e.g. "Steel Ball Run: JoJo no Kimyou na Bouken" vs
/// "JoJo no Kimyou na Bouken: Steel Ball Run") when both bases share the
/// identical multiset of tokens (sorted token vectors equal) and have at least
/// 4 tokens.
fn same_franchise(a: &str, b: &str) -> bool {
    let ba = franchise_base(a);
    let bb = franchise_base(b);
    let tokens = ba.split_whitespace().count();
    if ba.is_empty() || (tokens < 2 && ba.chars().count() < 4) {
        return false;
    }
    if ba == bb {
        return true;
    }
    // Subtitle / main-title clauses transposed across a colon or spacing difference:
    // if both franchise bases share the identical multiset of tokens, they describe
    // the same show with clause order inverted. Guarded by >= 4 tokens so short
    // ambiguous titles never collapse.
    if tokens >= 4 {
        let mut ta: Vec<&str> = ba.split_whitespace().collect();
        let mut tb: Vec<&str> = bb.split_whitespace().collect();
        if ta.len() == tb.len() {
            ta.sort_unstable();
            tb.sort_unstable();
            if ta == tb {
                return true;
            }
        }
    }
    false
}

/// A key for deduping *unlinked* (no `anilist_id`) rows of the same show across
/// sites in the airing/library unions. Normalizes, strips trailing season/part
/// markers (so "…2nd Season" and "…Temporada 2" collapse), then removes all
/// whitespace (so romanization spacing differences — "Yarikomi-zuki" vs
/// "Yarikomizuki", "Dai Dai Dai" vs "Daidaidai" — collapse too). Two rows with
/// the same key are treated as the same show. Empty only for a title that
/// normalizes to nothing.
pub fn franchise_dedup_key(title: &str) -> String {
    franchise_base(&normalize_title(title)).split_whitespace().collect()
}

/// One title is a strict token-prefix of the other, and the extra tail is a
/// **distinguishing** subtitle/sequel rather than a season/part/year suffix —
/// the pattern of a *different* work that reuses the base name: "Steins;Gate"
/// vs "Steins;Gate 0", "Digimon Adventure" vs "Digimon Adventure 02", "Mobile
/// Suit Gundam" vs "Mobile Suit Gundam Wing". We block these outright, because
/// the raw blend scores a one-word extension high (≈0.76) and would silently
/// import the wrong episodes into a followed show — whereas a miss is harmless
/// (the user re-follows). The test is order-aware: the tail is "distinguishing"
/// exactly when stripping season/part/year markers from the longer title does
/// **not** collapse it back to the shorter one, so a genuine season suffix
/// ("…Final Season", "…Part 2", "…2011") is *not* caught and still matches.
pub(crate) fn distinct_extension(a: &str, b: &str) -> bool {
    let ta: Vec<&str> = a.split_whitespace().collect();
    let tb: Vec<&str> = b.split_whitespace().collect();
    let (short, long, long_norm) = if ta.len() <= tb.len() { (&ta, &tb, b) } else { (&tb, &ta, a) };
    if short.is_empty() || long.len() <= short.len() {
        return false; // not a strict extension
    }
    if short[..] != long[..short.len()] {
        return false; // the shorter title is not a leading token-prefix
    }
    // Distinguishing unless the extra tail is a pure season/part/year suffix.
    franchise_base(long_norm) != short.join(" ")
}

/// Combined score for one (normalized query, normalized candidate) pair.
/// Exact normalized equality short-circuits to 1.0. Otherwise it's the better
/// of a **base** blend (token-Jaccard + Levenshtein, for typos/word-order/
/// partial overlaps) and a **0.9 season-suffix bonus** when the two titles
/// share a franchise base — the same show differing only by a season/part
/// suffix (`same_franchise`), which is the dominant reason library shows
/// failed to match across sites. The bonus is order-aware, so it lifts
/// "Attack on Titan" ↔ "…Final Season" without ever collapsing distinct works
/// like "Steins;Gate" ↔ "Steins;Gate 0" or "…Gundam" ↔ "…Gundam Wing" — which
/// a `distinct_extension` guard actively holds below the threshold even though
/// the raw blend would otherwise pass them.
fn score(query_norm: &str, candidate_norm: &str) -> f64 {
    if query_norm == candidate_norm {
        return 1.0;
    }
    // Distinct name-reusing work ("…Gate" vs "…Gate 0", "…Gundam" vs
    // "…Gundam Wing") → never a match, no matter how high the blend scores. A
    // wrong library merge is silent data corruption; a miss is harmless.
    if distinct_extension(query_norm, candidate_norm) {
        return 0.0;
    }
    let base = jaccard(query_norm, candidate_norm) * 0.6 + levenshtein_ratio(query_norm, candidate_norm) * 0.4;
    // Same show, different season/part suffix → a strong (but sub-exact) score,
    // the fix for cross-site/library matches that a full-set overlap missed.
    if same_franchise(query_norm, candidate_norm) {
        base.max(0.9)
    } else {
        base
    }
}

/// `score` as far as `fuzzy_lookup` cares: exact from `FUZZY_LINK_THRESHOLD` up, 0 below it.
/// The linking pass scores thousands of candidates per unlinked title and the edit distance is
/// the slow part, so it is skipped when even a perfect one could not reach the threshold.
fn link_score(query_norm: &str, candidate_norm: &str) -> f64 {
    let best_blend = jaccard(query_norm, candidate_norm) * 0.6 + 0.4;
    if best_blend < FUZZY_LINK_THRESHOLD && !same_franchise(query_norm, candidate_norm) {
        return 0.0;
    }
    score(query_norm, candidate_norm)
}

/// Best candidate for any of `queries` (try romaji, then english — callers
/// pass whichever titles they have), or `None` if nothing clears
/// `MATCH_THRESHOLD`. Each candidate is scored against every query and the
/// max is taken, so a candidate need only match one of the queries well.
pub fn best_match(queries: &[&str], candidates: &[TitleCandidate]) -> Option<MatchResult> {
    let normalized_queries: Vec<String> = queries.iter().map(|q| normalize_title(q)).collect();
    let mut best: Option<MatchResult> = None;
    for (index, candidate) in candidates.iter().enumerate() {
        let candidate_norm = normalize_title(candidate.title);
        let candidate_score = normalized_queries
            .iter()
            .map(|q| score(q, &candidate_norm))
            .fold(0.0_f64, f64::max);
        if candidate_score >= MATCH_THRESHOLD
            && best.as_ref().is_none_or(|b| candidate_score > b.score)
        {
            best = Some(MatchResult { index, score: candidate_score });
        }
    }
    best
}

/// Fold romanization differences between AniList titles and scraped site titles:
/// maps "ou" -> "o" (e.g. "koukou" -> "kokou" / "koko") and collapses consecutive
/// duplicate letters (e.g. "haikyuu" -> "haikyu"). Char-safe, never slices byte indices.
pub(crate) fn fold_romanization(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut step1 = String::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == 'o' && i + 1 < chars.len() && chars[i + 1] == 'u' {
            step1.push('o');
            i += 2;
        } else {
            step1.push(chars[i]);
            i += 1;
        }
    }
    let mut result = String::with_capacity(step1.len());
    let mut prev: Option<char> = None;
    for c in step1.chars() {
        if let Some(p) = prev {
            if c.is_alphabetic() && c == p {
                continue;
            }
        }
        result.push(c);
        prev = Some(c);
    }
    result
}

/// The tokens of a site title joined without spaces, with the word "movie" and the integer
/// right after it ("Movie 3") left out: the site's numbering of a film, which AniList's
/// title does not carry.
fn squash_without_movie_number(tokens: &[&str]) -> String {
    let mut out = String::new();
    let mut skip_number = false;
    for t in tokens {
        if *t == "movie" {
            skip_number = true;
            continue;
        }
        if skip_number && is_ascii_int(t) {
            skip_number = false;
            continue;
        }
        skip_number = false;
        out.push_str(t);
    }
    out
}

/// Score a query-candidate pair under season-aware rules: combines plain `score()`,
/// romanization-folded score, and whitespace-squashed comparison with optional `movie`
/// token ignoring.
fn score_pair_season_aware(query_norm: &str, candidate_norm: &str) -> f64 {
    // Distinct name-reusing work ("Steins;Gate" vs "Steins;Gate 0") never matches,
    // on either raw or folded strings.
    if distinct_extension(query_norm, candidate_norm) {
        return 0.0;
    }
    let s_plain = score(query_norm, candidate_norm);

    let q_fold = fold_romanization(query_norm);
    let c_fold = fold_romanization(candidate_norm);
    let s_fold = if distinct_extension(&q_fold, &c_fold) {
        0.0
    } else {
        score(&q_fold, &c_fold)
    };

    // Squashed comparison: also compare with whitespace removed and with a
    // leading/trailing token `movie` ignored when the query lacks it
    // ("gomi suteba no kessen" ~ "movie gomisuteba no kessen").
    let mut s_squash = 0.0;
    let q_tokens: Vec<&str> = query_norm.split_whitespace().collect();
    let c_tokens: Vec<&str> = candidate_norm.split_whitespace().collect();
    let q_has_movie = q_tokens.contains(&"movie");
    let c_has_movie = c_tokens.contains(&"movie");

    let q_squash: String = query_norm.chars().filter(|c| !c.is_whitespace()).collect();
    let c_squash: String = candidate_norm.chars().filter(|c| !c.is_whitespace()).collect();
    let q_fold_squash = fold_romanization(&q_squash);
    let c_fold_squash = fold_romanization(&c_squash);

    if !q_squash.is_empty() && q_squash.chars().count() >= MIN_SQUASHED_KEY_LEN {
        if q_squash == c_squash || q_fold_squash == c_fold_squash {
            s_squash = 1.0;
        } else if !q_has_movie && c_has_movie {
            let c_no_movie = squash_without_movie_number(&c_tokens);
            let c_no_movie_fold = fold_romanization(&c_no_movie);
            if q_squash == c_no_movie || q_fold_squash == c_no_movie_fold {
                s_squash = 1.0;
            }
        }
    }

    s_plain.max(s_fold).max(s_squash)
}

/// Season-aware candidate matcher for catalog->site linking (`link_series_core`).
///
/// Same contract as `best_match` (returns index of winning candidate and max score >= MATCH_THRESHOLD),
/// but:
/// 1. VETO: skips candidates whose `extract_season_number` differs from the query when either
///    is >= 2 (so query "haikyuu 2nd season" never takes candidate "haikyuu", and query
///    "haikyuu" never takes candidate "haikyuu second season"). Also vetoes a "Final Season"
///    candidate against an unmarked / season-1 query (and vice-versa). A trailing bare digit
///    ("konosuba 2") counts as the season when the other side names one of 2 or higher.
/// 2. Romanization folding: collapses duplicate letters and maps "ou" -> "o", taking the
///    better of the plain and folded score.
/// 3. Squash: compares titles with whitespace stripped and candidate `movie` tokens ignored
///    when the query lacks it ("gomi suteba no kessen" ~ "movie gomisuteba no kessen").
pub fn best_match_season_aware(
    queries: &[&str],
    candidates: &[TitleCandidate],
) -> Option<MatchResult> {
    let normalized_queries: Vec<String> = queries.iter().map(|q| normalize_title(q)).collect();
    let mut best: Option<MatchResult> = None;

    for (index, candidate) in candidates.iter().enumerate() {
        let mut candidate_norm = normalize_title(candidate.title);
        // Some sites give every season the same name and tell them apart only in the address
        // ("sousou-no-frieren-temporada-2").
        if !title_has_season_marker(candidate.title) {
            if let Some(n) = season_from_slug(candidate.url).filter(|n| *n >= 2) {
                candidate_norm.push_str(&format!(" season {n}"));
            }
        }
        let mut candidate_best_score = 0.0_f64;

        for q in &normalized_queries {
            // Season VETO:
            let mut q_season = extract_season_number(q);
            let mut c_season = extract_season_number(&candidate_norm);
            // "Konosuba 2" is a second season too, when the other side says so in words. Alone,
            // a trailing number may be part of the name.
            let later = |season: Option<u32>| season.is_some_and(|n| n >= 2);
            // "Movie 2" counts films, not seasons.
            let bare = |t: &str| {
                let before = t.split_whitespace().rev().nth(1);
                trailing_bare_digit_season(t).filter(|_| !matches!(before, Some("movie" | "film" | "ova" | "oad" | "special")))
            };
            if q_season == Some(1) && later(c_season) {
                q_season = bare(q).or(q_season);
            } else if c_season == Some(1) && later(q_season) {
                c_season = bare(&candidate_norm).or(c_season);
            }

            if let (Some(qn), Some(cn)) = (q_season, c_season) {
                if (qn >= 2 || cn >= 2) && qn != cn {
                    continue;
                }
            }

            // Final season veto: "Final Season" vs plain Season 1 are different seasons.
            let q_final = q.split_whitespace().any(|t| t == "final");
            let c_final = candidate_norm.split_whitespace().any(|t| t == "final");
            // A "Final Season" title only names the same work as another "Final Season"
            // title, and two final-season titles must agree on their part number.
            if q_final != c_final || (q_final && q_season != c_season) {
                continue;
            }

            let s = score_pair_season_aware(q, &candidate_norm);
            if s > candidate_best_score {
                candidate_best_score = s;
            }
        }

        if candidate_best_score >= MATCH_THRESHOLD
            && best.as_ref().is_none_or(|b| candidate_best_score > b.score)
        {
            best = Some(MatchResult {
                index,
                score: candidate_best_score,
            });
        }
    }

    // Films that differ only by their "Movie N" would all squash to the same key, and the
    // first one listed would win silently. When no query names a movie, that is ambiguity:
    // better a miss (retried by hand) than the wrong film.
    if let Some(b) = &best {
        let queries_name_a_movie = normalized_queries.iter().any(|q| q.split_whitespace().any(|t| t == "movie"));
        if !queries_name_a_movie {
            let key = |norm: &str| {
                let tokens: Vec<&str> = norm.split_whitespace().collect();
                tokens.contains(&"movie").then(|| squash_without_movie_number(&tokens))
            };
            if let Some(winner) = key(&normalize_title(candidates[b.index].title)) {
                let same = candidates
                    .iter()
                    .filter(|c| key(&normalize_title(c.title)).as_deref() == Some(winner.as_str()))
                    .count();
                if same > 1 {
                    return None;
                }
            }
        }
    }

    best
}

/// Extract an explicit season number from a slug or URL path (e.g. `temporada-2`,
/// `2nd-season`, `part-2`). Bare numbers without a season marker word do NOT
/// count (`steins-gate-0`, `86`, `capitulo-5` -> None).
pub fn season_from_slug(slug_or_url: &str) -> Option<u32> {
    let lower = slug_or_url.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();

    let primary_markers = ["temporada", "season"];
    let secondary_markers = ["part", "parte", "cour"];

    let parse_ordinal = |t: &str| -> Option<u32> {
        if let Some(n) = spelled_ordinal_num(t) {
            return Some(n);
        }
        let head = t
            .strip_suffix("st")
            .or_else(|| t.strip_suffix("nd"))
            .or_else(|| t.strip_suffix("rd"))
            .or_else(|| t.strip_suffix("th"))?;
        if !head.is_empty() && head.chars().all(|c| c.is_ascii_digit()) {
            head.parse().ok()
        } else {
            None
        }
    };

    let parse_roman = |t: &str| -> Option<u32> {
        ROMAN_NUMERALS.iter().position(|r| *r == t).map(|i| i as u32 + 2)
    };

    let parse_num = |t: &str| -> Option<u32> {
        if is_ascii_int(t) {
            t.parse::<u32>().ok().filter(|&n| n >= 1)
        } else if let Some(n) = parse_ordinal(t) {
            Some(n)
        } else {
            parse_roman(t)
        }
    };

    let check_markers = |markers: &[&str]| -> Option<u32> {
        for (i, &t) in tokens.iter().enumerate() {
            if markers.contains(&t) {
                // marker followed by number/ordinal/roman
                if i + 1 < tokens.len() {
                    if let Some(n) = parse_num(tokens[i + 1]) {
                        return Some(n);
                    }
                }
                // number/ordinal preceding marker
                if i > 0 {
                    if let Some(n) = parse_num(tokens[i - 1]) {
                        return Some(n);
                    }
                }
            }
        }
        None
    };

    // A Roman numeral ending the slug ("mob-psycho-100-iii"), or just before an
    // episode suffix ("...-iii-capitulo-4"), names the season. "v" and "x" are
    // left out: as a last slug word they are usually part of a name.
    let terminal_roman = || -> Option<u32> {
        let end = tokens
            .iter()
            .position(|t| matches!(*t, "capitulo" | "episodio" | "episode" | "ep"))
            .unwrap_or(tokens.len());
        let last = *tokens[..end].last()?;
        if matches!(last, "v" | "x") { None } else { parse_roman(last) }
    };

    check_markers(&primary_markers)
        .or_else(|| check_markers(&secondary_markers))
        .or_else(terminal_roman)
}

/// Does the title carry an explicit season or stage indicator (e.g. "Season 2",
/// "Temporada 2", "Part 2", Roman numeral "II", ordinals "2nd", "Second")?
/// Unmarked titles ("Black Clover") return false.
pub fn title_has_season_marker(title: &str) -> bool {
    let has_marker_in_tokens = |toks: &[&str]| {
        toks.iter().any(|&t| {
            (SEASON_MARKERS.contains(&t) && t != "the")
                || ROMAN_NUMERALS.contains(&t)
                || spelled_ordinal_num(t).is_some()
        }) || toks.last().is_some_and(|&last| {
            last.strip_suffix("st")
                .or_else(|| last.strip_suffix("nd"))
                .or_else(|| last.strip_suffix("rd"))
                .or_else(|| last.strip_suffix("th"))
                .is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_digit()))
        })
    };
    let norm = normalize_title(title);
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    has_marker_in_tokens(&tokens)
        || title.split_once(':').is_some_and(|(head, _)| {
            let head_norm = normalize_title(head);
            let head_tokens: Vec<&str> = head_norm.split_whitespace().collect();
            has_marker_in_tokens(&head_tokens)
        })
}

/// Effective season number: explicit title season if the title has a marker,
/// otherwise slug season marker, otherwise fallback to title convention.
pub fn effective_season(title: &str, slug: &str) -> Option<u32> {
    if title_has_season_marker(title) {
        extract_season_number_from_title(title)
    } else if let Some(s) = season_from_slug(slug) {
        Some(s)
    } else {
        extract_season_number_from_title(title)
    }
}

/// Bare trailing integer N in 2..=9 as the last whitespace-delimited token of a
/// normalized title. Returns None for bare 0, 1, or >= 10 ("Mob Psycho 100" -> None).
pub fn trailing_bare_digit_season(title: &str) -> Option<u32> {
    let norm = normalize_title(title);
    let last = norm.split_whitespace().last()?;
    if let Ok(n) = last.parse::<u32>() {
        if (2..=9).contains(&n) {
            return Some(n);
        }
    }
    None
}

/// Is the series' own season compatible with the catalog entry's titles?
///
/// - `Some(n >= 2)` (explicit later season): some entry title must encode the
///   same number, or be an ambiguous "... Final Season" title (those resolve to
///   no number at all). An entry with no titles never matches.
/// - `Some(1)` / unmarked: must not be a later-season entry, i.e. some entry
///   title is plain season 1 or ambiguous. Without this an unmarked finished
///   season-1 row fuzzy-linked to a RELEASING "... 2nd Season" would flip to
///   airing. An empty list stays consistent (nothing to contradict).
/// - `None` (ambiguous marker): a "... Final Season" title needs an entry that
///   is itself a "Final Season" (otherwise it would join the plain season-1
///   entry); any other ambiguous title ("The Promised Neverland") has no season
///   claim to check and is consistent.
pub fn season_consistent_with_slug(series_title: &str, series_slug: &str, catalog_titles: &[&str]) -> bool {
    let series_norm = normalize_title(series_title);
    let series_explicit = title_has_season_marker(series_title) || season_from_slug(series_slug).is_some();
    let catalog_explicit = catalog_titles.iter().any(|&ct| {
        title_has_season_marker(ct) || extract_season_number_from_title(ct).is_some_and(|n| n >= 2)
    });
    let s = {
        let eff = effective_season(series_title, series_slug);
        if catalog_explicit && eff.is_none_or(|n| n <= 1) {
            trailing_bare_digit_season(series_title).or(eff)
        } else {
            eff
        }
    };
    let catalog_title_season = |ct: &str| -> Option<u32> {
        let base_s = extract_season_number_from_title(ct);
        if series_explicit && base_s.is_none_or(|n| n <= 1) {
            trailing_bare_digit_season(ct).or(base_s)
        } else {
            base_s
        }
    };
    let seasons = || catalog_titles.iter().map(|&ct| catalog_title_season(ct));
    let is_final_season_entry = |ct: &str| {
        let norm = normalize_title(ct);
        extract_season_number(&norm).is_none() && norm.split_whitespace().any(|t| t == "final")
    };
    let slug_has_final = || {
        series_slug
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|t| t.eq_ignore_ascii_case("final"))
    };
    match s {
        None if series_norm.split_whitespace().any(|t| t == "final") || slug_has_final() => {
            catalog_titles.is_empty() || catalog_titles.iter().any(|&ct| is_final_season_entry(ct))
        }
        None => true,
        Some(1) => catalog_titles.is_empty() || seasons().any(|c| c.is_none_or(|n| n <= 1)),
        Some(s_num) => {
            seasons().any(|c| c == Some(s_num)) || catalog_titles.iter().any(|&ct| is_final_season_entry(ct))
        }
    }
}

pub fn season_consistent(series_title: &str, catalog_titles: &[&str]) -> bool {
    season_consistent_with_slug(series_title, "", catalog_titles)
}

/// Stricter companion of `season_consistent_with_slug` for a match whose title came from
/// another site and will be used to fetch a specific episode: when the site's
/// own title carries a season/stage marker, the AniList title must name the
/// SAME one. `season_consistent` lets any unmarked or ambiguous site title
/// through, so "Steel Ball Run ... 2nd & 3rd STAGE" (ambiguous range) would be
/// accepted for the "1st STAGE" entry and its episode 1 stored as ours. A
/// reject here only costs a missed fallback; a wrong accept stores the wrong
/// episode.
pub fn season_markers_compatible_with_slug(site_title: &str, site_slug: &str, catalog_titles: &[&str]) -> bool {
    if !season_consistent_with_slug(site_title, site_slug, catalog_titles) {
        return false;
    }
    let site_norm = normalize_title(site_title);
    let tokens: Vec<&str> = site_norm.split_whitespace().collect();
    let title_has_markers = strip_season_markers(tokens.clone(), normalize_title).len() != tokens.len();
    let slug_season = season_from_slug(site_slug);
    if !title_has_markers && slug_season.is_none() {
        return true; // no marker of its own: season_consistent already decided
    }
    let site_explicit = title_has_markers || slug_season.is_some();
    let catalog_numbers: Vec<Option<u32>> = catalog_titles
        .iter()
        .map(|ct| {
            let n = extract_season_number(&normalize_title(ct));
            if site_explicit && n.is_none_or(|num| num <= 1) {
                trailing_bare_digit_season(ct).or(n)
            } else {
                n
            }
        })
        .collect();
    let site_season = if title_has_markers {
        extract_season_number(&site_norm)
    } else {
        slug_season
    };
    match site_season {
        // Season 1 may be unmarked on the catalog side.
        Some(1) => catalog_numbers.iter().any(|c| c.is_none_or(|n| n == 1)),
        Some(n) => catalog_numbers.contains(&Some(n)),
        // Ambiguous marker (a range, "Final"): the catalog title must be ambiguous too.
        None => catalog_numbers.iter().all(|c| c.is_none()),
    }
}

/// Checks if the title contains the words "live" and "action" as consecutive tokens.
pub fn is_live_action(title: &str) -> bool {
    let norm = normalize_title(title);
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    for i in 0..tokens.len().saturating_sub(1) {
        if tokens[i] == "live" && tokens[i + 1] == "action" {
            return true;
        }
    }
    false
}

/// Side content that a site lists next to the weekly shows but that is not an
/// ongoing series: OVAs/OADs, "Specials", recaps, movies, PVs and "Episode 0".
/// Used to keep them out of the airing list unless the user follows them.
pub fn is_special_title(title: &str) -> bool {
    let norm = normalize_title_strict(title);
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    // Only a trailing marker counts ("... Season 3 Specials"); "Special" in the
    // middle is part of a real title ("A Returner's Magic Should Be Special").
    let last = tokens.iter().rev().find(|t| !t.chars().all(|c| c.is_ascii_digit()));
    if last.is_some_and(|t| matches!(*t, "special" | "specials" | "ova" | "oad" | "recap" | "movie" | "pv")) {
        return true;
    }
    if tokens.iter().any(|t| matches!(*t, "ova" | "oad")) {
        return true;
    }
    tokens.windows(2).any(|w| w[0] == "episode" && w[1] == "0")
}

/// Split a site title like "Crowned in a Hundred Days (Bai Ri Cheng Wang) Temporada 2"
/// into the text outside the parentheses and the text inside them, each keeping
/// the trailing season suffix. Sites often glue the English and the romanized
/// name together this way, and AniList search finds nothing for the glued form.
fn title_parts(title: &str) -> (String, Option<String>) {
    let mut outside = String::new();
    let mut inside = String::new();
    let mut tail = String::new();
    let mut depth = 0usize;
    let mut closed = false;
    for c in title.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    closed = true;
                    inside.push(' ');
                }
            }
            _ if depth > 0 => inside.push(c),
            _ => {
                outside.push(c);
                if closed {
                    tail.push(c);
                }
            }
        }
    }
    let collapse = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let outside = collapse(&outside);
    let inner = collapse(&inside);
    let full_inside = collapse(&format!("{inside} {tail}"));
    // A second spelling only when the parenthetical is a real name: two words
    // or ~6 letters, never a year or a label like "TV", "Dub" or "Hen".
    let letters = inner.chars().filter(|c| c.is_alphanumeric()).count();
    let is_name = closed
        && !inner.chars().all(|c| c.is_ascii_digit() || !c.is_alphanumeric())
        && (inner.split_whitespace().count() >= 2 || letters >= 6);
    (outside, is_name.then_some(full_inside))
}

/// Every spelling of a site title worth comparing against catalog titles,
/// normalized: the whole title, the part outside the parentheses and the
/// parenthetical (each keeping a trailing season suffix).
pub fn title_variants_norm(title: &str) -> Vec<String> {
    let (outside, inside) = title_parts(title);
    std::iter::once(title.to_string())
        .chain(std::iter::once(outside))
        .chain(inside)
        .map(|v| normalize_title(&v))
        .filter(|v| !v.is_empty())
        .collect()
}

/// Queries to send to AniList for one site title, best first: the title without
/// its parenthetical, then the parenthetical on its own. Season markers are
/// rewritten to the "Season N" form AniList's English titles use.
pub fn search_queries(title: &str) -> Vec<String> {
    let season = extract_season_number(&normalize_title(title));
    let (outside, inside) = title_parts(title);
    let shape = |text: &str| -> String {
        let tokens: Vec<&str> = text.split_whitespace().collect();
        let base = strip_season_markers(tokens, normalize_title).join(" ");
        match season {
            Some(n) if n >= 2 && !base.is_empty() => format!("{base} Season {n}"),
            _ => base,
        }
    };
    let mut out: Vec<String> = Vec::new();
    for text in std::iter::once(outside).chain(inside) {
        let q = shape(&text);
        if !q.is_empty() && !out.contains(&q) {
            out.push(q);
        }
    }
    out
}

/// Pick the AniList entry a site title means among search results, or `None`.
/// High confidence only: a wrong link is worse than none (it imports another
/// season's status and progress), and a miss is simply retried in 14 days.
pub fn pick_search_candidate(series_title: &str, candidates: &[crate::anilist::CatalogAnime]) -> Option<i64> {
    let variants = title_variants_norm(series_title);
    // The parenthetical alone (what `title_variants_norm` lists last), if the title has one.
    let inner_variant = title_parts(series_title).1.map(|v| normalize_title(&v));
    if variants.is_empty() {
        return None;
    }

    let series_norm = normalize_title(series_title);
    let series_season = extract_season_number(&series_norm);
    let series_tokens: Vec<&str> = series_norm.split_whitespace().collect();
    // A movie/OVA/special entry is only acceptable when the site title says so.
    let wants_side_story = series_tokens.iter().any(|t| {
        matches!(*t, "movie" | "pelicula" | "film" | "ova" | "oad" | "special" | "specials" | "especial")
    });
    let is_la_series = is_live_action(series_title);
    let mut scored: Vec<(f64, i64)> = Vec::new();

    for cand in candidates {
        let side_story = matches!(cand.format.as_deref(), Some("MOVIE" | "OVA" | "SPECIAL" | "TV_SPECIAL"));
        if cand.format.as_deref() == Some("MUSIC") || (side_story && !wants_side_story) {
            continue;
        }

        let mut primary: Vec<&str> = vec![cand.title.as_str()];
        primary.extend(cand.title_romaji.as_deref());
        primary.extend(cand.title_english.as_deref());

        if is_la_series != primary.iter().any(|t| is_live_action(t)) {
            continue;
        }
        if !season_consistent(series_title, &primary) {
            continue;
        }
        let primary_norm: Vec<String> = primary.iter().map(|t| normalize_title(t)).collect();
        // An unmarked (or ambiguous) series must not take an entry that only
        // exists as a later season.
        if matches!(series_season, None | Some(1))
            && primary_norm.iter().all(|t| extract_season_number(t).is_some_and(|n| n >= 2))
        {
            continue;
        }

        // Same franchise AND same season number is the same show spelled with
        // a different season word ("Temporada 2" / "Season 2"), so it counts as
        // exact; `score` alone caps that case at 0.9.
        let pair_score = |v: &str, t: &str| {
            let same_season = extract_season_number(v).is_some_and(|n| extract_season_number(t) == Some(n));
            if same_season && same_franchise(v, t) { 1.0 } else { score(v, t) }
        };
        let best_primary = variants
            .iter()
            .flat_map(|v| primary_norm.iter().map(move |t| pair_score(v, t)))
            .fold(0.0_f64, f64::max);
        // A parenthetical that is exactly the subtitle of one of the entry's own
        // titles ("Tears of the Azure Sea" for "... the Movie: Tears of the
        // Azure Sea") names the work as well as the whole title does.
        let subtitle_exact = inner_variant.as_ref().is_some_and(|v| {
            v.split_whitespace().count() >= 3
                && primary.iter().any(|t| {
                    t.rsplit_once(':').is_some_and(|(_, tail)| normalize_title(tail) == *v)
                })
        });
        let exact_primary = best_primary >= 1.0 || subtitle_exact;
        // Movies/OVAs/specials are only linked on an exact title: their names
        // are the most reused ones.
        if side_story && !exact_primary {
            continue;
        }
        // Synonyms only count as an exact match: they are loose by nature (a
        // sequel often lists the franchise's short name), so no fuzzy scoring.
        let exact_synonym = cand
            .synonyms
            .iter()
            .map(|syn| normalize_title(syn))
            .any(|syn| variants.contains(&syn));
        // A different work reusing the base name ("Foo: Subtitle" for "Foo")
        // is rejected unless one of the entry's own titles is the exact name.
        if !exact_primary
            && variants.iter().any(|v| primary_norm.iter().any(|t| distinct_extension(v, t)))
        {
            continue;
        }

        let best = if exact_synonym || subtitle_exact { best_primary.max(1.0) } else { best_primary };
        if best >= 0.9 {
            scored.push((best, cand.id));
        }
    }

    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
    let (top_score, top_id) = *scored.first()?;
    let clear_margin = scored.get(1).is_none_or(|(second, _)| top_score >= second + 0.1 - 1e-9);
    (top_score >= 0.95 && clear_margin).then_some(top_id)
}

#[cfg(test)]
mod tests {

    #[test]
    fn is_special_title_flags_side_content_only() {
        for t in [
            "Tensei shitara Slime Datta Ken 3rd Season Specials",
            "Long Zu Episode 0",
            "Mahou Shoujo Noble Rose THE ANIMATION OVA",
            "Some Show Recap",
            "Some Show: The Movie",
        ] {
            assert!(is_special_title(t), "{t}");
        }
        for t in ["Tensei shitara Dragon no Tamago datta", "One Piece", "Re:Zero 2nd Season", "Episode 05 Club", "Specialist Hunters", "A Returner Magic Should Be Special Season 2"] {
            assert!(!is_special_title(t), "{t}");
        }
    }
    use super::*;

    fn search_cand(id: i64, title: &str, romaji: Option<&str>, format: &str, synonyms: &[&str]) -> crate::anilist::CatalogAnime {
        crate::anilist::CatalogAnime {
            id,
            title: title.to_string(),
            title_romaji: romaji.map(str::to_string),
            title_english: None,
            synonyms: synonyms.iter().map(|s| s.to_string()).collect(),
            cover_url: None,
            banner_url: None,
            format: Some(format.to_string()),
            genres: vec![],
            episodes: None,
            average_score: None,
            popularity: None,
            url: String::new(),
            status: None,
            duration: None,
            studio: None,
            start_date: None,
            next_airing_at: None,
            next_episode: None,
            tags: vec![],
            relations: vec![],
        }
    }

    #[test]
    fn search_queries_split_the_parenthetical_and_rewrite_the_season() {
        assert_eq!(search_queries("Tomb Raider King (Dogulwang)"), vec!["Tomb Raider King", "Dogulwang"]);
        assert_eq!(
            search_queries("The Beginning After the End (Saikyou no Ousama) Temporada 2"),
            vec!["The Beginning After the End Season 2", "Saikyou no Ousama Season 2"]
        );
        assert_eq!(search_queries("Plain Title"), vec!["Plain Title"]);
        // labels and years in parentheses are not a second name
        assert_eq!(search_queries("Kaijuu Sekai Seifuku (TV)"), vec!["Kaijuu Sekai Seifuku"]);
        assert_eq!(search_queries("Fruits Basket (2019)"), vec!["Fruits Basket"]);
        assert_eq!(search_queries("Foo 2nd Season"), vec!["Foo Season 2"]);
    }

    #[test]
    fn pick_matches_the_inner_romaji_and_exact_synonyms() {
        let c = search_cand(213484, "Crowned in a Hundred Days", Some("Bai Ri Cheng Wang"), "ONA", &[]);
        assert_eq!(pick_search_candidate("Crowned in a Hundred Days (Bai Ri Cheng Wang)", &[c]), Some(213484));
        let c = search_cand(7, "Hyakunichi Kakumei", None, "TV", &["Bai Ri Cheng Wang"]);
        assert_eq!(pick_search_candidate("Bai Ri Cheng Wang", &[c]), Some(7));
    }

    #[test]
    fn pick_takes_the_right_season_and_never_a_wrong_one() {
        let s1 = search_cand(1, "Show", None, "TV", &[]);
        let s2 = search_cand(2, "Show Season 2", None, "TV", &[]);
        assert_eq!(pick_search_candidate("Show Temporada 2", &[s1.clone(), s2.clone()]), Some(2));
        assert_eq!(pick_search_candidate("Show Temporada 2", std::slice::from_ref(&s1)), None);
        // an unmarked title must not take an entry that is only a later season
        assert_eq!(pick_search_candidate("Show", &[s2]), None);
        assert_eq!(pick_search_candidate("Show", &[s1]), Some(1));
    }

    #[test]
    fn pick_rejects_a_sequel_that_lists_the_short_name_as_a_synonym() {
        let sequel = search_cand(9, "Foo: The Next Chapter", None, "TV", &["Foo"]);
        assert_eq!(pick_search_candidate("Foo", &[sequel]), None);
        // but a long official title is fine when another of its titles is the exact name
        let long = search_cand(3, "Ascendance of a Bookworm", Some("Honzuki no Gekokujou: Shisho ni Naru Tame ni wa"), "TV", &[]);
        let mut long = long;
        long.title_english = Some("Honzuki no Gekokujou".to_string());
        assert_eq!(pick_search_candidate("Honzuki no Gekokujou", &[long]), Some(3));
    }

    #[test]
    fn pick_links_a_movie_by_the_subtitle_in_its_parenthetical() {
        // Real case: the site calls it "Tensei shitara Slime Datta Ken Movie 2: Soukai no
        // Namida-hen (Tears of the Azure Sea)", AniList "...the Movie: Tears of the Azure Sea".
        let movie = search_cand(
            182206,
            "That Time I Got Reincarnated as a Slime the Movie: Tears of the Azure Sea",
            Some("Tensei Shitara Slime Datta Ken: Soukai no Namida-hen"),
            "MOVIE",
            &[],
        );
        let site = "Tensei shitara Slime Datta Ken Movie 2: Soukai no Namida-hen (Tears of the Azure Sea)";
        assert_eq!(pick_search_candidate(site, std::slice::from_ref(&movie)), Some(182206));
        // a two-word subtitle is too generic to be proof
        let other = search_cand(9, "Foo the Movie: Blue Sea", None, "MOVIE", &[]);
        assert_eq!(pick_search_candidate("Foo Movie (Blue Sea)", std::slice::from_ref(&other)), None);
    }

    #[test]
    fn pick_filters_by_format_and_live_action() {
        let special = search_cand(4, "Show Specials", None, "SPECIAL", &[]);
        assert_eq!(pick_search_candidate("Show", std::slice::from_ref(&special)), None);
        assert_eq!(pick_search_candidate("Show Specials", &[special]), Some(4));
        let music = search_cand(5, "Show", None, "MUSIC", &[]);
        assert_eq!(pick_search_candidate("Show", &[music]), None);
        let anime = search_cand(6, "Show", None, "TV", &[]);
        assert_eq!(pick_search_candidate("Show: Live Action", &[anime]), None);
    }

    #[test]
    fn pick_needs_a_unique_clear_winner() {
        let a = search_cand(1, "Show", None, "TV", &[]);
        let b = search_cand(2, "Show", None, "ONA", &[]);
        assert_eq!(pick_search_candidate("Show", &[a, b]), None, "two equally good entries");
        let c = search_cand(3, "Something Else Entirely", None, "TV", &[]);
        assert_eq!(pick_search_candidate("Show", &[c]), None);
    }

    #[test]
    fn normalize_title_is_public_and_pins_a_known_normalization() {
        // Task 5 (discover-exclude-followed) needs this normalizer outside
        // this module (db.rs, comparing site-series titles against catalog
        // titles) — pin that it's callable as `normalize_title` and that
        // running it twice on the same input is idempotent/stable.
        assert_eq!(normalize_title("Overlord IV"), normalize_title("Overlord IV"));
        assert_eq!(normalize_title("Overlord IV"), "overlord iv");
    }

    #[test]
    fn normalize_strips_accents_case_and_punctuation() {
        assert_eq!(normalize_title("Shingeki no Kyojin"), "shingeki no kyojin");
        assert_eq!(normalize_title("ATTACK ON TITAN"), "attack on titan");
        assert_eq!(normalize_title("Shingeki no Kyojin: The Final Season"), "shingeki no kyojin the final season");
        assert_eq!(normalize_title("Ataque a los Titanes"), "ataque a los titanes");
    }

    #[test]
    fn normalize_strips_trailing_noise_tokens() {
        assert_eq!(normalize_title("Shingeki no Kyojin Sub Español"), "shingeki no kyojin");
        assert_eq!(normalize_title("Baki-dou Latino"), "baki dou");
        assert_eq!(normalize_title("One Piece HD"), "one piece");
        assert_eq!(normalize_title("Naruto Online"), "naruto");
        // Multiple stacked suffixes strip in one normalize_title() call.
        assert_eq!(normalize_title("Bleach Sub Español HD"), "bleach");
    }

    #[test]
    fn plain_titles_normalise_as_accented_ones_do() {
        // The trailing "é" takes the general path: same words, same answer.
        for title in ["  Re:ZERO -Starting Life- (2nd) ", "K-On!!", "86", "...", "", "a  b"] {
            let general = normalize_title_strict(&format!("{title} é"));
            assert_eq!(general.trim_end_matches('e').trim_end(), normalize_title_strict(title), "{title:?}");
        }
    }

    #[test]
    fn normalize_title_strict_keeps_the_noise_suffix() {
        // The strict form is what `upsert_series`'s title fallback compares on:
        // these two titles are DIFFERENT cards and must not compare equal.
        assert_eq!(normalize_title_strict("Naruto Latino"), "naruto latino");
        assert_ne!(normalize_title_strict("Naruto"), normalize_title_strict("Naruto Latino"));
        // …while the lenient form still collapses them (that's its job).
        assert_eq!(normalize_title("Naruto"), normalize_title("Naruto Latino"));
        // Everything else about the normalization is identical.
        assert_eq!(normalize_title_strict("Shingeki no Kyojin!"), "shingeki no kyojin");
        assert_eq!(normalize_title_strict("ATTACK ON TITAN"), "attack on titan");
    }

    #[test]
    fn is_all_noise_recognizes_pure_noise_tails() {
        assert!(is_all_noise("latino"));
        assert!(is_all_noise("Sub Español"));
        assert!(is_all_noise("sub-espanol-hd"));
        assert!(is_all_noise("HD"));
        // A real word (even next to noise) is not pure noise.
        assert!(!is_all_noise("shippuden"));
        assert!(!is_all_noise("shippuden-latino"));
        assert!(!is_all_noise("2"));
        assert!(!is_all_noise(""));
    }

    #[test]
    fn normalize_does_not_strip_noise_words_that_are_not_trailing() {
        // "hd" only strips as a genuine trailing token; a title that merely
        // contains "hd"-like substrings mid-string must survive untouched.
        assert_eq!(normalize_title("High and Low"), "high and low");
    }

    #[test]
    fn best_match_picks_the_exact_title_among_decoys() {
        let candidates = vec![
            TitleCandidate { title: "Shingeki no Kyojin Sub Español", url: "u1" },
            TitleCandidate { title: "Shingeki no Kyojin: The Final Season", url: "u2" },
            TitleCandidate { title: "Shingeki no Bahamut", url: "u3" },
        ];
        let result = best_match(&["Shingeki no Kyojin"], &candidates).expect("expected a match");
        assert_eq!(result.index, 0);
        assert_eq!(result.score, 1.0);
    }

    #[test]
    fn best_match_returns_none_below_threshold() {
        let candidates = vec![
            TitleCandidate { title: "Monster Musume", url: "u1" },
            TitleCandidate { title: "Kaiju No. 8", url: "u2" },
        ];
        assert_eq!(best_match(&["Monster"], &candidates), None);
    }

    #[test]
    fn best_match_falls_back_to_english_query_when_romaji_does_not_match() {
        let candidates = vec![
            TitleCandidate { title: "Attack on Titan", url: "u1" },
            TitleCandidate { title: "Totally Unrelated Show", url: "u2" },
        ];
        let result =
            best_match(&["Shingeki no Kyojin", "Attack on Titan"], &candidates).expect("expected a match");
        assert_eq!(result.index, 0);
        assert_eq!(result.score, 1.0);
    }

    #[test]
    fn best_match_prefers_the_higher_scoring_candidate() {
        let candidates = vec![
            TitleCandidate { title: "Kaiju No. 8", url: "u1" },
            TitleCandidate { title: "Baki-dou Sub Español", url: "u2" },
        ];
        let result = best_match(&["Baki-dou"], &candidates).expect("expected a match");
        assert_eq!(result.index, 1);
    }

    #[test]
    fn best_match_empty_candidates_is_none() {
        assert_eq!(best_match(&["Anything"], &[]), None);
    }

    fn catalog_row(id: i64, popularity: i64, titles: &[&str]) -> CatalogTitleRow {
        CatalogTitleRow {
            id,
            titles: titles.iter().map(|t| t.to_string()).collect(),
            synonyms: Vec::new(),
            popularity,
        }
    }

    #[test]
    fn a_synonym_never_steals_a_key_a_primary_title_owns() {
        // A popular remake lists the original's name as a synonym.
        let mut remake = catalog_row(1, 9000, &["Remake"]);
        remake.synonyms = vec!["Original Show".into()];
        let original = catalog_row(2, 10, &["Original Show"]);
        let index = CatalogIndex::build(&[remake, original]);
        assert_eq!(index.lookup(&["Original Show"]), Some(2));
    }

    #[test]
    fn a_synonym_matches_when_no_primary_title_does() {
        let mut row = catalog_row(1, 10, &["Hyakunichi Kakumei"]);
        row.synonyms = vec!["Bai Ri Cheng Wang".into()];
        let index = CatalogIndex::build(&[row]);
        assert_eq!(index.lookup(&["Bai Ri Cheng Wang"]), Some(1));
    }

    #[test]
    fn catalog_index_matches_any_stored_title_variant() {
        let rows = vec![catalog_row(16498, 700, &["Attack on Titan", "Shingeki no Kyojin"])];
        let index = CatalogIndex::build(&rows);
        assert_eq!(index.lookup(&["Shingeki no Kyojin"]), Some(16498));
        assert_eq!(index.lookup(&["ATTACK ON TITAN"]), Some(16498), "normalization is case-insensitive");
        assert_eq!(index.lookup(&["Attack on Titan Sub Español"]), Some(16498), "site noise suffix stripped");
    }

    #[test]
    fn catalog_index_prefers_the_popular_row_when_titles_collide() {
        // Remakes/shorts routinely reuse a show's exact name; the popular
        // entry is the one a user means.
        let rows = vec![
            catalog_row(999, 12, &["Hunter x Hunter"]),
            catalog_row(11061, 500_000, &["Hunter x Hunter"]),
        ];
        assert_eq!(CatalogIndex::build(&rows).lookup(&["Hunter x Hunter"]), Some(11061));
    }

    #[test]
    fn catalog_index_collision_is_order_independent() {
        let a = catalog_row(999, 12, &["Hunter x Hunter"]);
        let b = catalog_row(11061, 500_000, &["Hunter x Hunter"]);
        let forward = CatalogIndex::build(&[
            catalog_row(a.id, a.popularity, &["Hunter x Hunter"]),
            catalog_row(b.id, b.popularity, &["Hunter x Hunter"]),
        ]);
        let reversed = CatalogIndex::build(&[b, a]);
        assert_eq!(forward.lookup(&["Hunter x Hunter"]), reversed.lookup(&["Hunter x Hunter"]));
    }

    #[test]
    fn catalog_index_tries_candidates_most_specific_first() {
        let rows = vec![
            catalog_row(21, 600_000, &["ONE PIECE"]),
            catalog_row(459, 1000, &["One Piece Film: Red"]),
        ];
        let index = CatalogIndex::build(&rows);
        // The exact title wins over the more general fallback form.
        assert_eq!(index.lookup(&["One Piece Film: Red", "One Piece"]), Some(459));
        // A site arc row has no exact entry and falls through to the base name.
        assert_eq!(index.lookup(&["One Piece: Arco de Elbaph", "One Piece"]), Some(21));
    }

    #[test]
    fn catalog_index_reports_no_match_rather_than_a_guess() {
        let rows = vec![catalog_row(21, 600_000, &["ONE PIECE"])];
        let index = CatalogIndex::build(&rows);
        assert_eq!(index.lookup(&["Totally Different Show"]), None);
        // A near-miss is still a miss — this index never fuzzy-matches.
        assert_eq!(index.lookup(&["One Piece Film"]), None);
    }

    #[test]
    fn fuzzy_lookup_links_cross_language_and_season_variants() {
        let rows = vec![
            catalog_row(209983, 5000, &["Hell Mode: Yarikomizuki no Gamer wa Hai Settei no Isekai de Musou suru"]),
            catalog_row(21, 900000, &["One Piece"]),
        ];
        let index = CatalogIndex::build(&rows);
        // Season-suffix variant a site adds ("Temporada 2") still resolves.
        assert_eq!(
            index.fuzzy_lookup(&["Hell Mode: Yarikomizuki no Gamer wa Hai Settei no Isekai de Musou suru Temporada 2"]),
            Some(209983)
        );
        // A completely different show is not force-linked.
        assert_eq!(index.fuzzy_lookup(&["Totally Unrelated Mecha Show"]), None);
    }

    #[test]
    fn franchise_dedup_key_collapses_season_and_spacing_variants() {
        // Season marker in two languages → same key.
        assert_eq!(
            franchise_dedup_key("Hell Mode: Yarikomizuki no Gamer 2nd Season"),
            franchise_dedup_key("Hell Mode: Yarikomizuki no Gamer Temporada 2"),
        );
        // Romanization spacing differences → same key.
        assert_eq!(
            franchise_dedup_key("Kimi no Koto ga Dai Dai Daisuki"),
            franchise_dedup_key("Kimi no Koto ga Daidaidaisuki"),
        );
        // A distinguishing sequel word is NOT a season marker → distinct keys.
        assert_ne!(franchise_dedup_key("Naruto"), franchise_dedup_key("Naruto Shippuden"));
    }

    #[test]
    fn fuzzy_lookup_does_not_link_a_mere_word_overlap() {
        let rows = vec![catalog_row(21, 900000, &["One Piece"])];
        let index = CatalogIndex::build(&rows);
        // Shares the word "piece" but is a different work — must stay unlinked.
        assert_eq!(index.fuzzy_lookup(&["A Piece of Cake at the Bakery"]), None);
    }

    #[test]
    fn catalog_index_ignores_titles_that_normalize_to_nothing() {
        let rows = vec![catalog_row(1, 0, &["", "   ", "!!!"])];
        let index = CatalogIndex::build(&rows);
        assert!(index.is_empty());
        assert_eq!(index.lookup(&[""]), None);
    }

    // ---- Corpus: does one title match the other, as the library importer sees
    // it? `best_match` with a single candidate returns Some iff the pair clears
    // MATCH_THRESHOLD, so this is exactly the "are these the same show?"
    // decision the importer makes.
    fn same_show(a: &str, b: &str) -> bool {
        best_match(&[a], &[TitleCandidate { title: b, url: "u" }]).is_some()
    }

    /// Recall corpus: pairs that ARE the same show and MUST match. These are
    /// the real-world variants a cross-site library import trips over — season
    /// and part suffixes (both worded and Roman), punctuation, romaji↔spelling
    /// noise, and year re-releases.
    const SHOULD_MATCH: &[(&str, &str)] = &[
        // Worded season / part / final-season suffixes.
        ("Attack on Titan", "Attack on Titan Final Season"),
        ("Attack on Titan", "Attack on Titan The Final Season"),
        ("Shingeki no Kyojin", "Shingeki no Kyojin The Final Season"),
        ("Jujutsu Kaisen", "Jujutsu Kaisen 2nd Season"),
        ("Spy x Family", "Spy x Family Part 2"),
        ("Spy x Family", "Spy x Family Season 2"),
        ("Demon Slayer", "Demon Slayer Season 3"),
        ("Kimetsu no Yaiba", "Kimetsu no Yaiba Season 2"),
        ("The Rising of the Shield Hero", "The Rising of the Shield Hero Season 2"),
        ("Kaguya-sama: Love is War", "Kaguya-sama Love is War Season 3"),
        ("My Hero Academia", "My Hero Academia Season 6"),
        ("Black Clover", "Black Clover Season 4"),
        ("Fire Force", "Fire Force Season 2"),
        ("The Promised Neverland", "The Promised Neverland Season 2"),
        ("Dr. Stone", "Dr. Stone Season 3"),
        ("Made in Abyss", "Made in Abyss Season 2"),
        ("Re:Zero", "Re:Zero Season 2"),
        ("Vinland Saga", "Vinland Saga Season 2"),
        ("Tokyo Revengers", "Tokyo Revengers Season 2"),
        ("Chainsaw Man", "Chainsaw Man Part 2"),
        // (Sword Art Online is intentionally absent: "online" is a site
        // noise-suffix that normalize_title strips, a separate normalizer quirk
        // outside this metric's scope.)
        ("The Eminence in Shadow", "The Eminence in Shadow 2nd Season"),
        ("Classroom of the Elite", "Classroom of the Elite Season 3"),
        ("Dr. Stone", "Dr. Stone Final Season"),
        ("Bocchi the Rock", "Bocchi the Rock Season 2"),
        // Roman-numeral season markers.
        ("Overlord", "Overlord IV"),
        ("Mob Psycho 100", "Mob Psycho 100 II"),
        ("Saekano", "Saekano II"),
        ("Konosuba", "Konosuba III"),
        ("Golden Kamuy", "Golden Kamuy IV"),
        // Cour split with a marker word in front of the number.
        ("Chainsaw Man", "Chainsaw Man Cour 2"),
        // Year re-release (4-digit → never treated as a distinct sequel).
        ("Hunter x Hunter", "Hunter x Hunter (2011)"),
        ("Fruits Basket", "Fruits Basket (2019)"),
        ("Bleach", "Bleach 2004"),
        // Punctuation / casing / spacing only.
        ("Fullmetal Alchemist: Brotherhood", "Fullmetal Alchemist Brotherhood"),
        ("Kaguya-sama wa Kokurasetai", "Kaguya sama wa Kokurasetai"),
        ("Kono Subarashii Sekai ni Shukufuku wo!", "Kono Subarashii Sekai ni Shukufuku wo"),
        ("That Time I Got Reincarnated as a Slime", "That Time I Got Reincarnated as a Slime"),
        ("JOJO'S BIZARRE ADVENTURE", "jojo's bizarre adventure"),
        // Site noise suffixes (stripped by normalize_title before scoring).
        ("One Piece", "One Piece Sub Español"),
        ("Naruto Shippuden", "Naruto Shippuden HD"),
        ("Boruto", "Boruto Latino"),
        // Worded season on a longer base.
        ("Rurouni Kenshin", "Rurouni Kenshin Season 2"),
        ("Dragon Ball Super", "Dragon Ball Super Season 2"),
        ("One Punch Man", "One Punch Man Season 2"),
        ("Haikyuu", "Haikyuu Season 4"),
        ("Mushoku Tensei", "Mushoku Tensei Part 2"),
        ("Mushoku Tensei", "Mushoku Tensei Season 2"),
        ("Oshi no Ko", "Oshi no Ko 2nd Season"),
        ("Frieren Beyond Journey's End", "Frieren Beyond Journey's End Season 2"),
        ("The Apothecary Diaries", "The Apothecary Diaries Season 2"),
        ("Solo Leveling", "Solo Leveling Season 2"),
        ("Blue Lock", "Blue Lock Season 2"),
        ("Dandadan", "Dandadan Season 2"),
        ("Wind Breaker", "Wind Breaker Season 2"),
        ("Tower of God", "Tower of God Season 2"),
        ("Kaiju No. 8", "Kaiju No. 8 Season 2"),
        ("Delicious in Dungeon", "Delicious in Dungeon Season 2"),
        ("My Hero Academia", "My Hero Academia Final Season"),
        ("Jujutsu Kaisen", "Jujutsu Kaisen Season 2"),
        ("Attack on Titan", "Attack on Titan Season 2"),
        ("JoJo no Kimyou na Bouken: Steel Ball Run - 2nd & 3rd STAGE", "Steel Ball Run: JoJo no Kimyou na Bouken"),
    ];

    /// Safety corpus: pairs that share tokens but are DIFFERENT works, and must
    /// NOT match — a false merge silently imports the wrong episodes. The nasty
    /// ones are name-reusing sequels ("Steins;Gate 0"), same-prefix distinct
    /// shows ("Fate/Zero" vs "Fate/stay night"), and short titles that overlap
    /// on one common word.
    const SHOULD_NOT_MATCH: &[(&str, &str)] = &[
        // Name-reusing distinct sequels — the bare-number trap.
        ("Steins;Gate", "Steins;Gate 0"),
        ("Digimon Adventure", "Digimon Adventure 02"),
        ("Ghost in the Shell", "Ghost in the Shell 2"),
        ("Psycho-Pass", "Psycho-Pass 2"),
        ("Initial D", "Initial D 2"),
        // Same franchise prefix, genuinely different works.
        ("Fate/Zero", "Fate/stay night"),
        ("Fate/stay night", "Fate/Apocrypha"),
        ("Fate/Zero", "Fate/Grand Order"),
        ("Code Geass", "Code:Breaker"),
        ("Mobile Suit Gundam", "Mobile Suit Gundam Wing"),
        ("Gundam Seed", "Gundam Wing"),
        ("Persona 4", "Persona 5"),
        ("Digimon Adventure", "Digimon Tamers"),
        ("Digimon Adventure", "Digimon Frontier"),
        ("Precure", "Heartcatch Precure"),
        ("JoJo no Kimyou na Bouken: Stone Ocean", "Steel Ball Run: JoJo no Kimyou na Bouken"),
        ("Initial D First Stage", "Initial D Second Stage"),
        // Share exactly one common word — must never carry a match.
        ("Attack on Titan", "Attack No. 1"),
        ("One Piece", "One Punch Man"),
        ("One Piece", "One Room"),
        ("Black Clover", "Black Lagoon"),
        ("Black Butler", "Black Clover"),
        ("Fire Force", "Fairy Tail"),
        ("Blue Lock", "Blue Exorcist"),
        ("Blue Period", "Blue Lock"),
        ("Dragon Ball", "Dragon Quest"),
        ("Sword Art Online", "Sword of the Stranger"),
        ("Tokyo Ghoul", "Tokyo Revengers"),
        ("Tokyo Ghoul", "Tokyo Mew Mew"),
        ("Monster", "Monster Musume"),
        ("Bakemonogatari", "Nisemonogatari"),
        ("Golden Kamuy", "Golden Boy"),
        ("Hell's Paradise", "Hell Girl"),
        ("The Seven Deadly Sins", "The Ancient Magus' Bride"),
        // Completely unrelated titles.
        ("Naruto", "Bleach"),
        ("Death Note", "Code Geass"),
        ("Cowboy Bebop", "Samurai Champloo"),
        ("Spy x Family", "Sky Wizards Academy"),
        ("Chainsaw Man", "Chained Soldier"),
        ("Jujutsu Kaisen", "Jubei-chan"),
        ("Demon Slayer", "Demon King Daimao"),
        ("Made in Abyss", "Maid Sama"),
        ("High School DxD", "High School of the Dead"),
        ("Boku no Hero Academia", "Boku no Pico"),
        ("Gundam Seed", "Gundam Seed Destiny"),
    ];

    #[test]
    fn corpus_recall_same_show_variants_match() {
        let misses: Vec<_> = SHOULD_MATCH
            .iter()
            .filter(|(a, b)| !same_show(a, b))
            .collect();
        assert!(
            misses.is_empty(),
            "these same-show pairs failed to match (recall gap): {misses:#?}"
        );
    }

    #[test]
    fn corpus_safety_distinct_works_do_not_match() {
        let false_merges: Vec<_> = SHOULD_NOT_MATCH
            .iter()
            .filter(|(a, b)| same_show(a, b))
            .collect();
        assert!(
            false_merges.is_empty(),
            "these DISTINCT works were wrongly merged (unsafe false positives): {false_merges:#?}"
        );
    }

    #[test]
    fn corpus_is_large_and_symmetric() {
        // The user asked for a 100+ title check; keep it honest.
        assert!(
            SHOULD_MATCH.len() + SHOULD_NOT_MATCH.len() >= 100,
            "corpus shrank below 100 pairs"
        );
        // Matching must not depend on argument order.
        for (a, b) in SHOULD_MATCH.iter().chain(SHOULD_NOT_MATCH) {
            assert_eq!(same_show(a, b), same_show(b, a), "asymmetric verdict for ({a:?}, {b:?})");
        }
    }

    /// Regression guard for the char-boundary panic that aborted the whole
    /// process. Each title is copied verbatim out of the live `anilist_catalog`
    /// / `series` tables, and each normalizes to a token whose `len() - 2` byte
    /// index falls **inside** a multi-byte character — exactly what the old
    /// `is_ordinal` (`&t[t.len() - 2..]`) sliced on, panicking. Because
    /// `franchise_base` is reached from synchronous `#[tauri::command]`s, which
    /// Tauri runs on the main thread from a COM/FFI callback, that panic could
    /// not unwind and aborted the process (Windows 0xC0000409,
    /// FAST_FAIL_FATAL_APP_EXIT) — the "app closes when the sync finishes" bug.
    ///
    /// The multi-byte char has to be in the **trailing** token: the strip loop
    /// inspects `tokens.last()` and breaks at the first token that is not a
    /// marker, so a title like "Episodeⁿ | Kuusou" (multi-byte in a leading
    /// token) never reached `is_ordinal` and never panicked. A regression test
    /// built on those would pass just as happily against the buggy code.
    ///
    /// The second field is the ASCII core that must survive the reduction, so
    /// the assertion is specific per title rather than an any-of-these chain
    /// that a single title could satisfy on behalf of all six.
    const MULTIBYTE_TITLES: &[(&str, &str)] = &[
        // Real catalog rows. Ⅱ = U+2161, lowercasing to ⅱ (U+2171): the whole
        // trailing token is one 3-byte char, so the old `&t[t.len() - 2..]`
        // sliced straight through the middle of it.
        ("Long Sword Ⅱ", "longsword"),
        ("The Morose Mononokean Ⅱ", "mononokean"),
        ("Zhu Dick: Guguai Dao Da Maoxian Ⅰ", "maoxian"),
        // Same shape, other scripts present in the catalog, moved into the
        // trailing position so they actually exercise the loop: fullwidth Ａ
        // (U+FF21), superscript ⁿ (U+207F), vulgar fraction ⅐ (U+2150).
        ("Galaxy Angel Ａ", "angel"),
        ("Kuusou Episodeⁿ", "kuusou"),
        ("Tom Thumb 00⅐", "thumb"),
    ];

    #[test]
    fn multibyte_titles_do_not_panic_in_franchise_dedup_key() {
        for (title, core) in MULTIBYTE_TITLES {
            // Not panicking IS the assertion here — the old byte-slicing
            // version aborted the process on every one of these.
            let key = franchise_dedup_key(title);
            assert!(
                key.contains(core),
                "expected {core:?} to survive in {title:?} -> {key:?}"
            );
        }
    }

    #[test]
    fn multibyte_titles_do_not_panic_in_normalize_title() {
        for (title, _) in MULTIBYTE_TITLES {
            // normalize_title itself is char-safe, but pin it over these exact
            // inputs so a regression there (or in anything it calls) is caught.
            let norm = normalize_title(title);
            assert!(!norm.is_empty(), "normalize_title reduced {title:?} to empty");
        }
    }

    #[test]
    fn distinct_extension_guard_is_targeted() {
        // Fires: a distinguishing tail (bare number or a subtitle word).
        assert!(distinct_extension("steins gate", "steins gate 0"));
        assert!(distinct_extension("digimon adventure", "digimon adventure 02"));
        assert!(distinct_extension("mobile suit gundam", "mobile suit gundam wing"));
        // Does not fire: a pure season index (number after a marker)…
        assert!(!distinct_extension("spy x family", "spy x family part 2"));
        assert!(!distinct_extension("spy x family", "spy x family season 2"));
        // …a 4-digit year…
        assert!(!distinct_extension("hunter x hunter", "hunter x hunter 2011"));
        // …a Roman-numeral / worded season…
        assert!(!distinct_extension("overlord", "overlord iv"));
        assert!(!distinct_extension("attack on titan", "attack on titan final season"));
        // …and not when neither is a prefix of the other.
        assert!(!distinct_extension("fate zero", "fate stay night"));
    }

    #[test]
    fn squashed_title_folds_quotes_and_removes_whitespace() {
        assert_eq!(squashed_title("Dogul Wang"), "dogulwang");
        assert_eq!(squashed_title("Dogulwang"), "dogulwang");
        assert_eq!(squashed_title("Let’s Go Kaiki-gumi"), "letsgokaikigumi");
        assert_eq!(squashed_title("Let's Go Kaiki-gumi"), "letsgokaikigumi");
        assert_eq!(
            squashed_title("Hanaori-san wa Tensei shitemo Kenka ga Shitai"),
            "hanaorisanwatenseishitemokenkagashitai"
        );
        assert_eq!(
            squashed_title("Hanaori-san wa Tensei Shite mo Kenka ga Shitai"),
            "hanaorisanwatenseishitemokenkagashitai"
        );
        assert_eq!(
            squashed_title("Himekishi wa Barbaroi no Yome"),
            "himekishiwabarbaroinoyome"
        );
        assert_eq!(
            squashed_title("Hime Kishi wa Barbaroi no Yome"),
            "himekishiwabarbaroinoyome"
        );
        assert_eq!(
            squashed_title("Ichijouma Mankitsugurashi!"),
            "ichijoumamankitsugurashi"
        );
        assert_eq!(
            squashed_title("Ichijouma Mankitsu Gurashi!"),
            "ichijoumamankitsugurashi"
        );
        assert_eq!(
            squashed_title("Tai-Ari deshita. Ojousama wa Kakutou Game nante Shinai"),
            "taiarideshitaojousamawakakutougamenanteshinai"
        );
        assert_eq!(
            squashed_title("Taiari deshita: Ojousama wa Kakutou Game nante Shinai"),
            "taiarideshitaojousamawakakutougamenanteshinai"
        );
    }

    #[test]
    fn catalog_index_squashed_lookup_matches_airing_diff_examples() {
        let rows = vec![
            catalog_row(184356, 12000, &["Dogul Wang"]),
            catalog_row(199066, 8000, &["Hanaori-san wa Tensei Shite mo Kenka ga Shitai"]),
            catalog_row(300, 5000, &["Let's Go Kaiki-gumi"]),
            catalog_row(400, 7000, &["Hime Kishi wa Barbaroi no Yome"]),
            catalog_row(500, 6000, &["Ichijouma Mankitsu Gurashi!"]),
            catalog_row(600, 9000, &["Taiari deshita: Ojousama wa Kakutou Game nante Shinai"]),
        ];
        let index = CatalogIndex::build(&rows);

        // 1. Dogulwang -> Dogul Wang (id 184356)
        assert_eq!(index.lookup(&["Dogulwang"]), Some(184356));

        // 2. Hanaori-san wa Tensei shitemo Kenka ga Shitai -> ... Shite mo ... (199066)
        assert_eq!(
            index.lookup(&["Hanaori-san wa Tensei shitemo Kenka ga Shitai"]),
            Some(199066)
        );

        // 3. "Let’s Go Kaiki-gumi" (curly apostrophe) -> "Let's Go Kaiki-gumi"
        assert_eq!(index.lookup(&["Let’s Go Kaiki-gumi"]), Some(300));

        // 4. Himekishi wa Barbaroi no Yome
        assert_eq!(index.lookup(&["Himekishi wa Barbaroi no Yome"]), Some(400));

        // 5. Ichijouma Mankitsugurashi!
        assert_eq!(index.lookup(&["Ichijouma Mankitsugurashi!"]), Some(500));

        // 6. Tai-Ari deshita. Ojousama wa Kakutou Game nante Shinai
        assert_eq!(
            index.lookup(&["Tai-Ari deshita. Ojousama wa Kakutou Game nante Shinai"]),
            Some(600)
        );
    }

    #[test]
    fn catalog_index_squashed_lookup_rejects_keys_shorter_than_6_chars() {
        let rows = vec![
            catalog_row(10, 1000, &["Hero"]),
            catalog_row(20, 2000, &["Given"]),
            catalog_row(30, 3000, &["K"]),
        ];
        let index = CatalogIndex::build(&rows);

        // Short / ambiguous variations (< 6 chars) must stay unlinked under squashed lookup:
        // "He ro" (squashes to "hero", 4 chars < 6)
        assert_eq!(index.lookup(&["He ro"]), None);
        // "Gi ven" (squashes to "given", 5 chars < 6)
        assert_eq!(index.lookup(&["Gi ven"]), None);

        // Exact match in Tier 1 still works for short titles (unchanged behaviour)
        assert_eq!(index.lookup(&["Hero"]), Some(10));
        assert_eq!(index.lookup(&["Given"]), Some(20));
        assert_eq!(index.lookup(&["K"]), Some(30));
    }

    #[test]
    fn catalog_index_squashed_lookup_respects_popularity_and_lowest_id_tiebreak() {
        // Remakes/collisions in squashed space: higher popularity wins
        let rows_pop = vec![
            catalog_row(1, 100, &["Dogul Wang"]),
            catalog_row(2, 5000, &["Dogulwang"]),
        ];
        let index_pop = CatalogIndex::build(&rows_pop);
        assert_eq!(index_pop.lookup(&["Dogu lwang"]), Some(2));

        // Equal popularity: lowest id wins
        let rows_id = vec![
            catalog_row(42, 1000, &["Dogul Wang"]),
            catalog_row(15, 1000, &["Dogulwang"]),
        ];
        let index_id = CatalogIndex::build(&rows_id);
        assert_eq!(index_id.lookup(&["Dogu lwang"]), Some(15));
    }

    #[test]
    fn catalog_index_lookup_consults_exact_tier_before_squashed_tier() {
        // Row 1 has an exact normalized match with lower popularity.
        // Row 2 squashes to the same key but has much higher popularity.
        // Exact normalized tier must win over squashed tier.
        let rows = vec![
            catalog_row(10, 100, &["Dogulwang"]),
            catalog_row(20, 999_999, &["Dogul Wang"]),
        ];
        let index = CatalogIndex::build(&rows);
        assert_eq!(index.lookup(&["Dogulwang"]), Some(10));
    }

    #[test]
    fn test_season_consistent() {
        // an unmarked series must not trust a later-season-only entry
        assert!(!season_consistent("Some Show", &["Some Show 2nd Season"]));
        assert!(season_consistent("Some Show", &["Some Show 2nd Season", "Some Show"]));
        // explicit later season accepts an ambiguous "Final Season" entry
        assert!(season_consistent("Shingeki no Kyojin Temporada 4", &["Attack on Titan: The Final Season"]));

        assert!(!season_consistent("Kanojo, Okarishimasu Temporada 5", &["Kanojo, Okarishimasu"]));
        assert!(season_consistent("Kanojo, Okarishimasu Temporada 5", &["Kanojo, Okarishimasu 5th Season"]));
        assert!(!season_consistent("Hanazakari no Kimitachi e Temporada 2", &["Hanazakari no Kimitachi e"]));
        assert!(season_consistent("Hanazakari no Kimitachi e Temporada 2", &["Hanazakari no Kimitachi e 2nd Season"]));
        assert!(season_consistent("Hanazakari no Kimitachi e 2nd Season", &["Hanazakari no Kimitachi e 2nd Season"]));
        assert!(season_consistent("Some Title", &[]));
        assert!(season_consistent("Temporada 1", &[]));
        assert!(season_consistent("Dr. STONE SCIENCE FUTURE Cour 3", &["Dr. Stone: Science Future Part 3"]));
    }

    #[test]
    fn test_extract_season_number_explicit_pairs_anywhere_in_title() {
        let cases = [
            ("Clevatess Temporada 2: Majuu no Ou to Itsuwari no Yuusha Denshou", Some(2)),
            ("Diamond no Ace: Act II Temporada 2", Some(2)),
            ("Re:Zero 2nd Season", Some(2)),
            ("Re:Zero Season 3: Shuugetsu-hen", Some(3)),
            ("Jujutsu Kaisen 2nd Season: Shibuya Jihen", Some(2)),
            ("Dr. STONE SCIENCE FUTURE Cour 3", Some(3)),
            ("Haikyuu Second Season: Tokyo Arc", Some(2)),
            ("Haikyuu Temporada Segunda: Tokyo Arc", Some(2)),
            ("Kami no Tou: Ouji no Kikan", Some(1)),
            ("Clevatess II: Majuu no Ou to Itsuwari no Yuusha Denshou", None),
        ];
        for (title, expected) in cases {
            assert_eq!(extract_season_number(&normalize_title(title)), expected, "{title}");
        }
    }

    #[test]
    fn test_season_consistent_for_subtitle_seasons() {
        assert!(!season_consistent(
            "Clevatess Temporada 2: Majuu no Ou to Itsuwari no Yuusha Denshou",
            &["Clevatess"]
        ));
        assert!(season_consistent(
            "Clevatess Temporada 2: Majuu no Ou to Itsuwari no Yuusha Denshou",
            &["Clevatess II: Majuu no Ou to Itsuwari no Yuusha Denshou"]
        ));
        assert!(!season_consistent(
            "Diamond no Ace: Act II Temporada 2",
            &["Diamond no Ace", "Ace of the Diamond"]
        ));
    }

    #[test]
    fn test_is_live_action() {
        assert!(is_live_action("One Piece: Live Action (2023)"));
        assert!(!is_live_action("One Piece: Gyojin Tou-hen (2024)"));
    }

    #[test]
    fn test_distinct_extension_rejects_sequels() {
        // Must reject distinct sequels/movies that reuse the base name
        assert!(distinct_extension(&normalize_title("Steins;Gate"), &normalize_title("Steins;Gate 0")));
        assert!(distinct_extension(&normalize_title("Digimon Adventure"), &normalize_title("Digimon Adventure 02")));
        assert!(distinct_extension(&normalize_title("Mobile Suit Gundam"), &normalize_title("Mobile Suit Gundam Wing")));
        assert!(distinct_extension(&normalize_title("Naruto"), &normalize_title("Naruto Shippuden")));
        assert!(distinct_extension(&normalize_title("Sword Art Online"), &normalize_title("Sword Art Online The Movie Ordinal Scale")));

        // Genuine season suffixes are not distinct extensions
        assert!(!distinct_extension(&normalize_title("Attack on Titan"), &normalize_title("Attack on Titan Final Season")));
        assert!(!distinct_extension(&normalize_title("My Hero Academia"), &normalize_title("My Hero Academia Season 2")));
    }

    #[test]
    fn test_strip_season_markers_multi_ordinal_stage_suffix() {
        assert_eq!(
            franchise_base("jojo no kimyou na bouken steel ball run 2nd 3rd stage"),
            "jojo no kimyou na bouken steel ball run"
        );
        let raw = vec![
            "JoJo", "no", "Kimyou", "na", "Bouken:", "Steel", "Ball", "Run", "-", "2nd", "&",
            "3rd", "STAGE",
        ];
        let stripped = strip_season_markers(raw, normalize_title);
        assert_eq!(
            stripped.join(" "),
            "JoJo no Kimyou na Bouken: Steel Ball Run"
        );
        assert_eq!(
            extract_season_number("jojo no kimyou na bouken steel ball run 2nd 3rd stage"),
            None
        );
    }

    #[test]
    fn test_steel_ball_run_matches_and_distinct_seasons_rejected() {
        assert!(same_franchise(
            "jojo no kimyou na bouken steel ball run 2nd 3rd stage",
            "steel ball run jojo no kimyou na bouken"
        ));

        let candidates = vec![
            TitleCandidate { title: "Steel Ball Run: JoJo no Kimyou na Bouken", url: "u1" },
            TitleCandidate { title: "JoJo no Kimyou na Bouken: Stone Ocean", url: "u2" },
        ];
        let m = best_match(
            &["JoJo no Kimyou na Bouken: Steel Ball Run - 2nd & 3rd STAGE"],
            &candidates,
        )
        .expect("expected Steel Ball Run to match");
        assert_eq!(m.index, 0);
        assert!(m.score >= 0.9, "expected score >= 0.9, got {}", m.score);

        let sbr_cand = vec![TitleCandidate {
            title: "Steel Ball Run: JoJo no Kimyou na Bouken",
            url: "u1",
        }];
        assert_eq!(
            best_match(&["JoJo no Kimyou na Bouken: Stone Ocean"], &sbr_cand),
            None
        );

        assert!(!same_franchise(
            "initial d first stage",
            "initial d second stage"
        ));
        let second_stage = vec![TitleCandidate {
            title: "Initial D Second Stage",
            url: "u1",
        }];
        assert_eq!(
            best_match(&["Initial D First Stage"], &second_stage),
            None
        );

        let sg0 = vec![TitleCandidate {
            title: "Steins;Gate 0",
            url: "u1",
        }];
        assert_eq!(best_match(&["Steins;Gate"], &sg0), None);
    }

    fn season_markers_compatible(site_title: &str, catalog_titles: &[&str]) -> bool {
        season_markers_compatible_with_slug(site_title, "", catalog_titles)
    }

    #[test]
    fn season_markers_compatible_rejects_a_different_stage_or_season() {
        let first = ["JoJo no Kimyou na Bouken: Steel Ball Run - 1st STAGE"];
        // the 2nd & 3rd stage entry of the same franchise is NOT the 1st stage
        assert!(!season_markers_compatible(
            "Steel Ball Run: JoJo no Kimyou na Bouken - 2nd & 3rd STAGE",
            &first
        ));
        // an unmarked site title for the 1st stage is fine
        assert!(season_markers_compatible("Steel Ball Run: JoJo no Kimyou na Bouken", &first));
        // same numbered season on both sides
        assert!(season_markers_compatible("Some Show 2nd Season", &["Some Show 2nd Season"]));
        // a marked later season never matches the plain/first entry
        assert!(!season_markers_compatible("Some Show 2nd Season", &["Some Show"]));
        // season 1 spelled out on the site, unmarked in the catalog
        assert!(season_markers_compatible("Some Show Season 1", &["Some Show"]));
        // the range entry matches its own range entry
        assert!(season_markers_compatible(
            "Steel Ball Run 2nd & 3rd STAGE",
            &["JoJo: Steel Ball Run - 2nd & 3rd STAGE"]
        ));
    }

    #[test]
    fn test_extract_season_number_spelled_ordinals() {
        assert_eq!(extract_season_number("haikyuu second season"), Some(2));
        assert_eq!(extract_season_number("haikyuu third season"), Some(3));
        assert_eq!(extract_season_number("haikyuu fourth season"), Some(4));
        assert_eq!(extract_season_number("haikyuu fifth season"), Some(5));
        assert_eq!(extract_season_number("haikyuu sixth season"), Some(6));
        assert_eq!(extract_season_number("haikyuu segunda temporada"), Some(2));
        assert_eq!(extract_season_number("haikyuu tercera temporada"), Some(3));
        assert_eq!(extract_season_number("haikyuu cuarta temporada"), Some(4));
    }

    #[test]
    fn test_strip_season_markers_spelled_ordinals() {
        let tokens = vec!["haikyuu", "second", "season"];
        assert_eq!(
            strip_season_markers(tokens, normalize_title),
            vec!["haikyuu"]
        );
        assert_eq!(franchise_base("haikyuu second season"), "haikyuu");
        assert_eq!(franchise_base("haikyuu third season"), "haikyuu");
    }

    #[test]
    fn test_fold_romanization() {
        assert_eq!(fold_romanization("haikyuu"), "haikyu");
        assert_eq!(fold_romanization("haikyu"), "haikyu");
        assert_eq!(fold_romanization("koukou"), "koko");
        assert_eq!(fold_romanization("kokou"), "koko");
        assert_eq!(fold_romanization("karasuno koukou"), "karasuno koko");
        assert_eq!(fold_romanization("steins gate 0"), "steins gate 0");
    }

    #[test]
    fn test_haikyuu_must_pass_examples_table() {
        let site_titles = [
            "Haikyuu!!",
            "Haikyuu!! Third Season",
            "Haikyuu!! Movie: Gomisuteba no Kessen",
            "Haikyuu!!: vs. Akaten",
            "Haikyuu!! Second Season",
            "Haikyuu!!: Riku vs. Kuu",
            "Haikyuu!!: To the Top",
        ];
        let candidates: Vec<TitleCandidate> = site_titles
            .iter()
            .map(|t| TitleCandidate { title: t, url: "" })
            .collect();

        let must_pass: &[(&[&str], &str)] = &[
            (&["Haikyuu!!", "HAIKYU!!"], "Haikyuu!!"),
            (
                &["Haikyuu!! 2nd Season", "HAIKYU!! 2nd Season"],
                "Haikyuu!! Second Season",
            ),
            (
                &[
                    "Haikyuu!!: Karasuno Koukou VS Shiratorizawa Gakuen Koukou",
                    "HAIKYU!! 3rd Season",
                ],
                "Haikyuu!! Third Season",
            ),
            (&["HAIKYU!!"], "Haikyuu!!"),
            (
                &["Haikyuu!! TO THE TOP", "HAIKYU!! TO THE TOP"],
                "Haikyuu!!: To the Top",
            ),
            (
                &["Haikyuu!! Riku VS Kuu", "HAIKYU!! LAND VS. AIR"],
                "Haikyuu!!: Riku vs. Kuu",
            ),
            (
                &["Haikyuu!!: VS Akaten", "HAIKYU!!: VS Failing Marks"],
                "Haikyuu!!: vs. Akaten",
            ),
            (
                &[
                    "Haikyuu!!: Gomi Suteba no Kessen",
                    "HAIKYU!! The Dumpster Battle",
                ],
                "Haikyuu!! Movie: Gomisuteba no Kessen",
            ),
        ];

        for (queries, expected_title) in must_pass {
            let res = best_match_season_aware(queries, &candidates)
                .unwrap_or_else(|| panic!("expected match for queries {queries:?}"));
            assert_eq!(
                candidates[res.index].title, *expected_title,
                "wrong match for queries {queries:?}"
            );
        }
    }

    #[test]
    fn test_must_not_happen_season_aware() {
        let site_titles = [
            "Haikyuu!!",
            "Haikyuu!! Third Season",
            "Haikyuu!! Movie: Gomisuteba no Kessen",
            "Haikyuu!!: vs. Akaten",
            "Haikyuu!! Second Season",
            "Haikyuu!!: Riku vs. Kuu",
            "Haikyuu!!: To the Top",
        ];
        let site_candidates: Vec<TitleCandidate> = site_titles
            .iter()
            .map(|t| TitleCandidate { title: t, url: "" })
            .collect();

        // 1. ["Haikyuu!! 2nd Season"] against ["Haikyuu!!"] only -> None
        let h1 = vec![TitleCandidate {
            title: "Haikyuu!!",
            url: "",
        }];
        assert_eq!(
            best_match_season_aware(&["Haikyuu!! 2nd Season"], &h1),
            None,
            "season 2 query must not match season 1 candidate"
        );

        // 2. ["Haikyuu!! TO THE TOP Part 2", "Haikyuu!! TO THE TOP 2"] against 7-title site list -> None
        assert_eq!(
            best_match_season_aware(
                &["Haikyuu!! TO THE TOP Part 2", "Haikyuu!! TO THE TOP 2"],
                &site_candidates
            ),
            None,
            "to the top part 2 is not in the site list"
        );

        // 3. ["Steins;Gate"] against ["Steins;Gate 0"] -> None
        let sg0 = vec![TitleCandidate {
            title: "Steins;Gate 0",
            url: "",
        }];
        assert_eq!(
            best_match_season_aware(&["Steins;Gate"], &sg0),
            None,
            "steins;gate must not match distinct sequel steins;gate 0"
        );

        // 4. ["Initial D First Stage"] vs existing second-stage candidates -> None
        let second_stage = vec![TitleCandidate {
            title: "Initial D Second Stage",
            url: "",
        }];
        assert_eq!(
            best_match_season_aware(&["Initial D First Stage"], &second_stage),
            None,
            "initial d first stage must not match second stage"
        );

        // 5. ["Attack on Titan"] against ["Attack on Titan Final Season"] -> None (season veto)
        let aot_final = vec![TitleCandidate {
            title: "Attack on Titan Final Season",
            url: "",
        }];
        assert_eq!(
            best_match_season_aware(&["Attack on Titan"], &aot_final),
            None,
            "plain attack on titan query must not match final season candidate"
        );
    }

    #[test]
    fn season_aware_reads_the_season_off_the_address_when_every_card_has_the_same_name() {
        // animeyt.cc, 2026-12-24.
        let cands = ["sousou-no-frieren-temporada-2", "sousou-no-frieren"].map(|slug| TitleCandidate {
            title: "Sousou no Frieren",
            url: slug,
        });
        let pick = |q: &[&str]| best_match_season_aware(q, &cands).map(|m| m.index);
        assert_eq!(pick(&["Sousou no Frieren 2nd Season", "Frieren: Beyond Journey’s End Season 2"]), Some(0));
        assert_eq!(pick(&["Sousou no Frieren", "Frieren: Beyond Journey’s End"]), Some(1));
        assert_eq!(pick(&["Sousou no Frieren 3rd Season"]), None);
    }

    #[test]
    fn season_aware_final_season_never_crosses_a_numbered_season() {
        let s2 = vec![TitleCandidate { title: "Attack on Titan Season 2", url: "" }];
        assert_eq!(best_match_season_aware(&["Attack on Titan: The Final Season"], &s2), None);
        let fin = vec![TitleCandidate { title: "Attack on Titan Final Season", url: "" }];
        assert_eq!(best_match_season_aware(&["Attack on Titan Season 2"], &fin), None);
        let fin_p1 = vec![TitleCandidate { title: "Attack on Titan Final Season", url: "" }];
        assert_eq!(
            best_match_season_aware(&["Attack on Titan Final Season Part 2"], &fin_p1),
            None
        );
        assert!(best_match_season_aware(&["Attack on Titan: The Final Season"], &fin).is_some());
    }

    #[test]
    fn a_spelled_ordinal_inside_a_title_does_not_make_it_season_ambiguous() {
        assert_eq!(extract_season_number("the third prince"), Some(1));
        let s2 = vec![TitleCandidate { title: "The Third Prince Season 2", url: "" }];
        assert_eq!(best_match_season_aware(&["The Third Prince"], &s2), None);
    }

    #[test]
    fn season_aware_matches_a_site_movie_title_that_carries_a_movie_number() {
        // monoschinos titles the Haikyuu films "Movie 3: ..." / "Movie 4: ..."; AniList's romaji has no number.
        let site = [
            "Haikyuu!!",
            "Haikyuu!! Movie 3: Sainou to Sense",
            "Haikyuu!! Movie 4: Concept no Tatakai",
            "Haikyuu!!: Riku vs. Kuu",
        ];
        let cands: Vec<TitleCandidate> = site.iter().map(|t| TitleCandidate { title: t, url: "" }).collect();
        let pick = |q: &[&str]| best_match_season_aware(q, &cands).map(|m| site[m.index]);
        assert_eq!(pick(&["Haikyuu!!: Sainou to Sense", "Haikyu!! The Movie: Talent and Sense"]), Some("Haikyuu!! Movie 3: Sainou to Sense"));
        assert_eq!(pick(&["Haikyuu!!: Concept no Tatakai", "Haikyu!! The Movie: Battle of Concepts"]), Some("Haikyuu!! Movie 4: Concept no Tatakai"));
        // the two films must not be swapped
        assert_ne!(pick(&["Haikyuu!!: Sainou to Sense"]), Some("Haikyuu!! Movie 4: Concept no Tatakai"));
        // a movie number must not make an unrelated movie match
        assert_eq!(best_match_season_aware(&["Gintama: The Movie"], &[TitleCandidate { title: "Haikyuu!! Movie 3: Sainou to Sense", url: "" }]), None);
    }

    #[test]
    fn season_aware_refuses_to_pick_between_films_that_differ_only_by_their_movie_number() {
        let site = [
            "Code Geass Movie 1 Hangyaku no Lelouch",
            "Code Geass Movie 2 Hangyaku no Lelouch",
            "Code Geass Movie 3 Hangyaku no Lelouch",
        ];
        let cands: Vec<TitleCandidate> = site.iter().map(|t| TitleCandidate { title: t, url: "" }).collect();
        assert_eq!(best_match_season_aware(&["Code Geass: Hangyaku no Lelouch"], &cands), None);
        // a query that names the movie number still resolves
        let m = best_match_season_aware(&["Code Geass Movie 2 Hangyaku no Lelouch"], &cands).expect("exact");
        assert_eq!(site[m.index], "Code Geass Movie 2 Hangyaku no Lelouch");
        // one film only: still resolved without its number
        let one = [TitleCandidate { title: "Code Geass Movie 1 Hangyaku no Lelouch", url: "" }];
        assert!(best_match_season_aware(&["Code Geass: Hangyaku no Lelouch"], &one).is_some());
    }

    #[test]
    fn test_season_from_slug() {
        assert_eq!(season_from_slug("black-clover-temporada-2"), Some(2));
        // A terminal Roman numeral is a season too (also before an episode suffix).
        assert_eq!(season_from_slug("mob-psycho-100-iii"), Some(3));
        assert_eq!(season_from_slug("youjo-senki-ii"), Some(2));
        assert_eq!(season_from_slug("https://site/ver/mob-psycho-100-iii-capitulo-4/"), Some(3));
        assert_eq!(season_from_slug("hunter-x-hunter"), None);
        assert_eq!(season_from_slug("black-clover-2nd-season"), Some(2));
        assert_eq!(season_from_slug("shingeki-season-3"), Some(3));
        assert_eq!(season_from_slug("bleach-part-2"), Some(2));
        assert_eq!(season_from_slug("black-clover"), None);
        assert_eq!(season_from_slug("black-clover-tv"), None);
        assert_eq!(season_from_slug("steins-gate-0"), None);
        assert_eq!(
            season_from_slug("https://animeyt.cc/116571/anime/black-clover-temporada-2-capitulo-1/"),
            Some(2)
        );
        assert_eq!(season_from_slug("black-clover-capitulo-5"), None);
    }

    #[test]
    fn test_season_consistent_with_slug() {
        assert!(!season_consistent_with_slug(
            "Black Clover",
            "black-clover-temporada-2",
            &["Black Clover"]
        ));
        assert!(season_consistent_with_slug(
            "Black Clover",
            "black-clover-temporada-2",
            &["Black Clover Season 2"]
        ));
        assert!(season_consistent_with_slug(
            "Black Clover",
            "black-clover",
            &["Black Clover"]
        ));
        assert!(season_consistent_with_slug(
            "Black Clover Season 2",
            "black-clover-temporada-2",
            &["Black Clover Season 2"]
        ));
        assert!(season_consistent_with_slug(
            "Farming Life in Another World 2",
            "isekai-nonbiri-nouka-temporada-2",
            &["Farming Life in Another World 2"]
        ));
        assert!(!season_consistent_with_slug(
            "Mob Psycho 100",
            "mob-psycho-temporada-2",
            &["Mob Psycho 100"]
        ));
        assert_eq!(trailing_bare_digit_season("Mob Psycho 100"), None);
        assert_eq!(
            trailing_bare_digit_season("Farming Life in Another World 2"),
            Some(2)
        );
        assert_eq!(trailing_bare_digit_season("Steins;Gate 0"), None);
    }
}

#[cfg(test)]
mod link_score_tests {
    use super::*;

    #[test]
    fn link_score_agrees_with_score_from_the_threshold_up() {
        let titles = [
            "Attack on Titan", "Attack on Titan Season 2", "Attack on Titan The Final Season",
            "Shingeki no Kyojin", "Steins;Gate", "Steins;Gate 0", "Overlord III", "Overlord",
            "JoJo no Kimyou na Bouken: Steel Ball Run", "Steel Ball Run: JoJo no Kimyou na Bouken",
            "Hell Mode Yarikomizuki no Gamer", "Hell Mode Yarikomizuki no Gamer Temporada 2",
            "One Piece", "One Piece Fan Letter", "Fruits Basket (2019)", "Fruits Basket",
        ];
        for a in titles {
            for b in titles {
                let (a, b) = (normalize_title(a), normalize_title(b));
                let (full, short) = (score(&a, &b), link_score(&a, &b));
                if full >= FUZZY_LINK_THRESHOLD {
                    assert_eq!(full, short, "{a} / {b}");
                } else {
                    assert!(short < FUZZY_LINK_THRESHOLD, "{a} / {b}");
                }
            }
        }
    }
}
