//! "What have you seen?": the local catalogue grouped by saga, most popular first, so that a new
//! user can mark years of watching in a few clicks. A card is a saga, not a season.

use super::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct StarterEntry {
    pub id: i64,
    pub title: String,
    pub format: Option<String>,
    pub year: Option<i64>,
    pub episodes: Option<i64>,
    /// Still coming out: it is followed instead of marked as seen.
    pub releasing: bool,
    /// Episodes already out of a releasing one, 0 when unknown.
    pub aired: i64,
    /// What the user has it as: `seen`, `following` or `want`.
    pub mine: Option<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct StarterSaga {
    /// The entry that gives the card its name and cover.
    pub id: i64,
    pub title: String,
    pub cover_url: Option<String>,
    /// In order of release.
    pub entries: Vec<StarterEntry>,
    #[serde(skip)]
    popularity: i64,
    #[serde(skip)]
    names: Vec<String>,
}

/// Which part of the catalogue to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StarterEra {
    All,
    Y2020,
    Y2010,
    Y2000,
    Older,
    Movies,
}

pub struct StarterRow {
    id: i64,
    title: String,
    romaji: Option<String>,
    english: Option<String>,
    cover_url: Option<String>,
    format: Option<String>,
    episodes: Option<i64>,
    popularity: i64,
    status: String,
    start_date: Option<i64>,
    next_airing_at: Option<i64>,
    next_episode: Option<i64>,
}

pub struct StarterRows {
    rows: Vec<StarterRow>,
    links: Vec<(i64, i64)>,
    synonyms: HashMap<i64, Vec<String>>,
}

const WEEK: i64 = 7 * 86_400;

fn aired(r: &StarterRow, now: i64) -> i64 {
    let (Some(next), Some(at)) = (r.next_episode, r.next_airing_at) else { return 0 };
    let since = if now >= at { (now - at) / WEEK + 1 } else { 0 };
    let out = (next - 1 + since).max(0);
    r.episodes.map_or(out, |total| out.min(total))
}

fn year(ts: Option<i64>) -> Option<i64> {
    use chrono::Datelike;
    ts.and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|d| d.year() as i64)
}

fn is_extra(r: &StarterRow) -> bool {
    matches!(r.format.as_deref(), Some("OVA" | "SPECIAL"))
}

/// Pure: slow enough (22k rows) to be done without the database lock.
pub fn build_sagas(data: StarterRows, now: i64) -> Vec<StarterSaga> {
    let StarterRows { rows, links, mut synonyms } = data;
    let place: HashMap<i64, usize> = rows.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
    let mut parent: Vec<usize> = (0..rows.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for (a, b) in links {
        if let (Some(&a), Some(&b)) = (place.get(&a), place.get(&b)) {
            let (a, b) = (root(&mut parent, a), root(&mut parent, b));
            parent[a] = b;
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..rows.len() {
        groups.entry(root(&mut parent, i)).or_default().push(i);
    }
    let mut sagas: Vec<StarterSaga> = groups
        .into_values()
        .filter_map(|members| {
            let mut members: Vec<&StarterRow> = members.into_iter().map(|i| &rows[i]).collect();
            // Extras are noise next to a series, and the work itself when there is nothing else.
            if members.iter().any(|r| !is_extra(r)) {
                members.retain(|r| !is_extra(r));
            }
            members.sort_by_key(|r| (r.start_date.unwrap_or(i64::MAX), r.id));
            let face = members.iter().max_by_key(|r| (r.popularity, -r.id))?;
            let mut names: Vec<String> = Vec::new();
            for r in &members {
                let own = [Some(&r.title), r.romaji.as_ref(), r.english.as_ref()];
                let more = synonyms.remove(&r.id).unwrap_or_default();
                for name in own.into_iter().flatten().chain(&more) {
                    let name = crate::matching::normalize_title_strict(name);
                    if !name.is_empty() && !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            Some(StarterSaga {
                id: face.id,
                title: face.title.clone(),
                cover_url: face.cover_url.clone(),
                popularity: face.popularity,
                names,
                entries: members
                    .iter()
                    .map(|r| StarterEntry {
                        id: r.id,
                        title: r.title.clone(),
                        format: r.format.clone(),
                        year: year(r.start_date),
                        episodes: r.episodes,
                        releasing: r.status != "FINISHED" && r.status != "CANCELLED",
                        aired: aired(r, now),
                        mine: None,
                    })
                    .collect(),
            })
        })
        .collect();
    sagas.sort_by_key(|s| (-s.popularity, s.id));
    sagas
}

impl StarterSaga {
    fn in_era(&self, era: StarterEra) -> bool {
        let first = self.entries.iter().filter_map(|e| e.year).min();
        let between = |from: i64, to: i64| first.is_some_and(|y| (from..to).contains(&y));
        match era {
            StarterEra::All => true,
            StarterEra::Y2020 => between(2020, 3000),
            StarterEra::Y2010 => between(2010, 2020),
            StarterEra::Y2000 => between(2000, 2010),
            StarterEra::Older => between(0, 2000),
            StarterEra::Movies => self.entries.iter().all(|e| e.format.as_deref() == Some("MOVIE")),
        }
    }

    /// 0 for the exact name, 1 for the start of one, 2 for a name with every word; `None` if none has them.
    fn rank(&self, query: &str) -> Option<u8> {
        self.names
            .iter()
            .filter_map(|n| {
                if n == query {
                    Some(0)
                } else if n.starts_with(query) {
                    Some(1)
                } else {
                    query.split(' ').all(|w| n.contains(w)).then_some(2)
                }
            })
            .min()
    }
}

/// The sagas that match, best first: `query` over any name (also the Spanish ones AniList lists).
pub fn search_sagas<'a>(sagas: &'a [StarterSaga], query: &str, era: StarterEra) -> Vec<&'a StarterSaga> {
    let query = crate::matching::normalize_title_strict(query);
    let in_era = sagas.iter().filter(|s| s.in_era(era));
    if query.is_empty() {
        return in_era.collect();
    }
    let mut hits: Vec<(u8, &StarterSaga)> = in_era.filter_map(|s| Some((s.rank(&query)?, s))).collect();
    // Stable: popularity still decides within a rank.
    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter().map(|(_, s)| s).collect()
}

/// What a pasted list matches.
#[derive(Default)]
pub struct Matches<'a> {
    pub found: Vec<&'a StarterSaga>,
    /// The found ones whose name only looks like the line.
    pub unsure: HashSet<i64>,
    /// The lines nothing matches.
    pub missing: Vec<String>,
}

/// A list pasted from notes or a spreadsheet, one title per line. Each saga once.
pub fn match_lines<'a>(sagas: &'a [StarterSaga], text: &str) -> Matches<'a> {
    let mut out = Matches::default();
    let mut taken = HashSet::new();
    for line in text.lines().map(clean_line).take(1000) {
        // The part before the first separator is tried too: "Death Note, 37 episodes, 9/10".
        let head = line.split(['\t', ';', '|', ',', '(']).next().unwrap_or("").trim();
        // A rule of dashes or dots has no name in it, and an empty query would match everything.
        let names: Vec<String> = [line, head]
            .into_iter()
            .map(crate::matching::normalize_title_strict)
            .filter(|n| n.chars().count() > 1)
            .collect();
        if names.is_empty() {
            continue;
        }
        let hit = names
            .iter()
            .flat_map(|n| sagas.iter().filter_map(move |s| Some((s.rank(n)?, n.chars().count(), s))))
            .min_by_key(|(rank, _, _)| *rank);
        let Some((rank, length, saga)) = hit else {
            out.missing.push(line.to_string());
            continue;
        };
        let sure = rank == 0 || (rank == 1 && length >= 5);
        if taken.insert(saga.id) {
            out.found.push(saga);
            if !sure {
                out.unsure.insert(saga.id);
            }
        } else if sure {
            out.unsure.remove(&saga.id);
        }
    }
    out
}

/// Without the bullet or the number of a list. "86" and "91 Days" keep theirs.
fn clean_line(line: &str) -> &str {
    let line = line.trim().trim_start_matches(['-', '*', '•', '·', '–', '✓', '✔', ' ', '\t']);
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    match line[digits..].strip_prefix(['.', ')']) {
        Some(rest) if digits > 0 && rest.starts_with(' ') => rest.trim(),
        _ => line.trim(),
    }
}

impl Db {
    /// Everything released, for [`build_sagas`].
    pub fn starter_rows(&self) -> Result<StarterRows> {
        let rows = self
            .conn
            .prepare(
                "SELECT id, title, title_romaji, title_english, cover_url, format, episodes, COALESCE(popularity, 0),
                        status, start_date, next_airing_at, next_episode
                 FROM anilist_catalog
                 WHERE status IS NOT NULL AND status <> 'NOT_YET_RELEASED' AND COALESCE(format, '') <> 'MUSIC'",
            )?
            .query_map([], |r| {
                Ok(StarterRow {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    romaji: r.get(2)?,
                    english: r.get(3)?,
                    cover_url: r.get(4)?,
                    format: r.get(5)?,
                    episodes: r.get(6)?,
                    popularity: r.get(7)?,
                    status: r.get(8)?,
                    start_date: r.get(9)?,
                    next_airing_at: r.get(10)?,
                    next_episode: r.get(11)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let links = self
            .conn
            .prepare("SELECT anilist_id, related_id FROM anilist_catalog_relations WHERE relation_type IN ('PREQUEL', 'SEQUEL')")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut synonyms: HashMap<i64, Vec<String>> = HashMap::new();
        let mut stmt = self.conn.prepare("SELECT anilist_id, synonym FROM anilist_catalog_synonyms")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (id, name) = row?;
            synonyms.entry(id).or_default().push(name);
        }
        Ok(StarterRows { rows, links, synonyms })
    }

    /// AniList id of what is already in the user's lists, and as what.
    pub fn starter_mine(&self) -> Result<HashMap<i64, String>> {
        let sql = format!(
            "SELECT s.anilist_id, {} FROM series s
             WHERE s.anilist_id IS NOT NULL
               AND (s.followed=1 OR s.watched_externally=1 OR s.backlog_status='want' OR s.watch_status IS NOT NULL)",
            super::watch_state::EFFECTIVE_STATUS_SQL
        );
        let mut mine: HashMap<i64, String> = HashMap::new();
        for row in self.conn.prepare(&sql)?.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)))? {
            let (id, status) = row?;
            let state = match status.as_deref() {
                Some("completed") => "seen",
                Some("planned") => "want",
                Some(_) => "following",
                None => continue,
            };
            mine.insert(id, state.to_string());
        }
        Ok(mine)
    }
}

/// The sagas of the last catalogue seen: grouping it again for each letter typed would be felt.
#[derive(Default)]
pub struct StarterCache(std::sync::Mutex<Option<Kept>>);

struct Kept {
    version: i64,
    count: i64,
    at: std::time::Instant,
    sagas: Arc<Vec<StarterSaga>>,
}

/// A first run updates the catalogue in the background for minutes, a few rows at a time.
const STALE_OK: std::time::Duration = std::time::Duration::from_secs(120);

impl StarterCache {
    /// `version` and `count` are the catalogue's change counter and size.
    pub fn get(&self, version: i64, count: i64) -> Option<Arc<Vec<StarterSaga>>> {
        let kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        kept.as_ref()
            .filter(|k| k.version == version || (k.at.elapsed() < STALE_OK && (count - k.count).abs() < 300))
            .map(|k| k.sagas.clone())
    }

    pub fn put(&self, version: i64, count: i64, sagas: Vec<StarterSaga>) -> Arc<Vec<StarterSaga>> {
        let sagas = Arc::new(sagas);
        let kept = Kept { version, count, at: std::time::Instant::now(), sagas: sagas.clone() };
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(kept);
        sagas
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, title: &str, format: &str, status: &str, year: i64, popularity: i64) -> StarterRow {
        StarterRow {
            id,
            title: title.into(),
            romaji: None,
            english: None,
            cover_url: None,
            format: Some(format.into()),
            episodes: Some(12),
            popularity,
            status: status.into(),
            start_date: Some((year - 1970) * 31_557_600 + 86_400),
            next_airing_at: None,
            next_episode: None,
        }
    }

    fn sample() -> Vec<StarterSaga> {
        let rows = vec![
            row(3, "Titan 2", "TV", "FINISHED", 2017, 50),
            row(1, "Titan", "TV", "FINISHED", 2013, 100),
            row(2, "Titan OVA", "OVA", "FINISHED", 2014, 10),
            row(4, "Titan Final", "TV", "RELEASING", 2020, 40),
            row(5, "Death Note", "TV", "FINISHED", 2006, 90),
            row(6, "Hellsing Ultimate", "OVA", "FINISHED", 2006, 30),
            row(7, "Your Name.", "MOVIE", "FINISHED", 2016, 95),
        ];
        let synonyms = HashMap::from([(1, vec!["Ataque a los Titanes".to_string()])]);
        build_sagas(StarterRows { rows, links: vec![(1, 2), (2, 3), (3, 4), (4, 3)], synonyms }, 0)
    }

    fn ids(found: &[&StarterSaga]) -> Vec<i64> {
        found.iter().map(|s| s.id).collect()
    }

    #[test]
    fn a_saga_is_one_card_in_order_without_its_extras() {
        let sagas = sample();
        assert_eq!(sagas.iter().map(|s| s.id).collect::<Vec<_>>(), [1, 7, 5, 6], "by popularity");
        assert_eq!(sagas[0].entries.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 3, 4]);
        assert!(sagas[0].entries[2].releasing && !sagas[0].entries[0].releasing);
        assert_eq!(sagas[3].entries.len(), 1, "an OVA with no series is the work itself");
    }

    #[test]
    fn search_reads_every_name_and_the_era_is_that_of_the_first_part() {
        let sagas = sample();
        assert_eq!(ids(&search_sagas(&sagas, "ataque titanes", StarterEra::All)), [1]);
        assert_eq!(ids(&search_sagas(&sagas, "titan 2", StarterEra::All)), [1]);
        assert_eq!(ids(&search_sagas(&sagas, "", StarterEra::Y2010)), [1, 7]);
        assert_eq!(ids(&search_sagas(&sagas, "", StarterEra::Movies)), [7]);
        assert_eq!(ids(&search_sagas(&sagas, "", StarterEra::Y2020)), [0; 0]);
    }

    #[test]
    fn a_pasted_list_finds_titles_and_says_what_is_missing() {
        let sagas = sample();
        let text = "- Ataque a los titanes\n2. death note, 37 eps, 9/10\n\nTitan 2\n* Your Name (2016)\nNo existe esto";
        let got = match_lines(&sagas, text);
        assert_eq!(ids(&got.found), [1, 5, 7], "a second part of a saga already found adds nothing");
        assert_eq!(got.missing, ["No existe esto"]);
        assert!(got.unsure.is_empty());
        assert_eq!(clean_line("86"), "86");
        assert_eq!(clean_line("91 Days"), "91 Days");
        assert_eq!(clean_line("12) Monster"), "Monster");
    }

    #[test]
    fn a_pasted_line_with_no_title_is_skipped_and_a_loose_match_is_not_sure() {
        let sagas = sample();
        let got = match_lines(&sagas, "...\n=====\n-\nYour\nUltimate Hellsing\nDeath");
        assert_eq!(ids(&got.found), [7, 6, 5]);
        assert_eq!(got.unsure, [7, 6].into(), "a short start of a name, or its words in another order");
        assert!(got.missing.is_empty());
        assert!(match_lines(&sagas, "titan ataque\nTitan").unsure.is_empty(), "a later line can settle it");
    }

    #[test]
    fn the_episodes_out_grow_a_week_at_a_time_up_to_the_total() {
        let mut r = row(1, "x", "TV", "RELEASING", 2026, 1);
        (r.next_episode, r.next_airing_at) = (Some(5), Some(1000));
        assert_eq!(aired(&r, 999), 4);
        assert_eq!(aired(&r, 1000), 5);
        assert_eq!(aired(&r, 1000 + WEEK), 6);
        assert_eq!(aired(&r, 1000 + 100 * WEEK), 12);
    }

    #[test]
    fn what_the_user_has_is_told_apart() {
        use crate::db::test_support::*;
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("A", "https://a.test", "animeflv").unwrap();
        let add = |slug: &str, id: i64| {
            let sid = db.upsert_series(src, &mk_airing(slug, slug, None)).unwrap();
            db.set_anilist_id(sid, id).unwrap();
            sid
        };
        db.set_watched_externally(add("a", 1), true).unwrap();
        db.set_followed(add("b", 2), true).unwrap();
        db.set_backlog_status(add("c", 3), Some("want")).unwrap();
        add("d", 4);
        let mine = db.starter_mine().unwrap();
        assert_eq!((mine[&1].as_str(), mine[&2].as_str(), mine[&3].as_str()), ("seen", "following", "want"));
        assert!(!mine.contains_key(&4));
        assert!(db.starter_rows().unwrap().rows.is_empty());
    }
}
