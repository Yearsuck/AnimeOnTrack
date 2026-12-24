//! The year in review: what was watched and read in one calendar year.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::Result;
use chrono::{Datelike, NaiveDate};

use super::stats::{franchise_display_title, known_duration, minutes_per_episode, DeduplicatedSeenEpisode};
use super::Db;
use crate::models::{RecapDay, RecapGenre, RecapShow, YearRecap};

/// More episodes than this marked in the same second were written down, not watched: an import, a
/// show from the past, "seen up to here". They would be most of the year of anyone who set up the
/// app in it, and their day would always be the record.
const WATCHED_AT_ONCE: usize = 4;
const TOP_SHOWS: usize = 5;
const TOP_GENRES: usize = 5;

struct Row {
    title: String,
    minutes: i64,
    cover_url: Option<String>,
}

#[derive(Default)]
struct Show {
    episodes: i64,
    minutes: i64,
    /// Rows it was watched on, with their episodes: the most watched gives the cover.
    rows: BTreeMap<i64, i64>,
}

impl Db {
    pub fn year_recap(&self, year: i32) -> Result<YearRecap> {
        let mut recap = YearRecap { year, ..YearRecap::default() };
        let marks = self.deduplicated_seen_episodes()?;
        let mut at_once: HashMap<&str, usize> = HashMap::new();
        for mark in &marks {
            *at_once.entry(&mark.seen_at).or_default() += 1;
        }
        let (watched, noted): (Vec<_>, Vec<_>) = marks
            .iter()
            .filter(|m| m.local_year == year)
            .partition(|m| at_once[m.seen_at.as_str()] <= WATCHED_AT_ONCE);
        recap.episodes = watched.len() as i64;
        recap.noted = noted.len() as i64;

        let ids: Vec<i64> = watched.iter().map(|m| m.series_id).collect::<BTreeSet<_>>().into_iter().collect();
        let groups: HashMap<i64, &str> = watched.iter().map(|m| (m.series_id, m.group.as_str())).collect();
        let rows = self.recap_rows(&groups)?;
        let mut shows: BTreeMap<String, Show> = BTreeMap::new();
        for mark in &watched {
            let row = &rows[&mark.series_id];
            let show = shows.entry(row.title.clone()).or_default();
            show.episodes += 1;
            show.minutes += row.minutes;
            *show.rows.entry(mark.series_id).or_default() += 1;
        }
        recap.minutes = shows.values().map(|s| s.minutes).sum();
        recap.shows = shows.len() as i64;
        recap.genres = self.recap_genres(&watched, &ids)?;
        fill_days(&mut recap, &watched, &rows);

        let mut ranked: Vec<(String, Show)> = shows.into_iter().collect();
        ranked.sort_by(|(a, x), (b, y)| y.episodes.cmp(&x.episodes).then(y.minutes.cmp(&x.minutes)).then(a.cmp(b)));
        for (title, show) in ranked.into_iter().take(TOP_SHOWS) {
            let row = show.rows.iter().max_by_key(|(id, n)| (**n, -**id)).map(|(id, _)| *id);
            recap.top.push(RecapShow {
                title,
                cover_url: row.and_then(|id| rows[&id].cover_url.clone()),
                count: show.episodes,
                minutes: show.minutes,
            });
        }
        self.fill_manga(&mut recap)?;
        Ok(recap)
    }

    /// Name, minutes of one episode and cover of each row: AniList's when the show is linked, on
    /// this site or another, so that its seasons and sites read the same. Without AniList, the name of
    /// its first row.
    fn recap_rows(&self, groups: &HashMap<i64, &str>) -> Result<HashMap<i64, Row>> {
        let mut stmt = self.conn.prepare(
            "SELECT COALESCE(NULLIF(c.title, ''), s.title), c.duration, COALESCE(c.format, s.kind),
                    COALESCE(NULLIF(c.cover_url, ''), s.cover_url)
             FROM series s LEFT JOIN anilist_catalog c ON c.id = COALESCE(?2, s.anilist_id) WHERE s.id = ?1",
        )?;
        let mut names: HashMap<&str, String> = HashMap::new();
        let ordered: BTreeMap<i64, &str> = groups.iter().map(|(&id, &group)| (id, group)).collect();
        ordered
            .into_iter()
            .map(|(id, group)| {
                let anilist: Option<i64> = group.strip_prefix("al:").and_then(|n| n.parse().ok());
                let row = stmt.query_row((id, anilist), |r| {
                    let (title, format): (String, Option<String>) = (r.get(0)?, r.get(2)?);
                    Ok(Row {
                        title: names.entry(group).or_insert_with(|| franchise_display_title(&title)).clone(),
                        minutes: known_duration(r.get(1)?).unwrap_or_else(|| minutes_per_episode(format.as_deref())),
                        cover_url: r.get(3)?,
                    })
                })?;
                Ok((id, row))
            })
            .collect()
    }

    fn recap_genres(&self, watched: &[&DeduplicatedSeenEpisode], ids: &[i64]) -> Result<Vec<RecapGenre>> {
        let mut genres: HashMap<i64, Vec<String>> = HashMap::new();
        for chunk in ids.chunks(400) {
            genres.extend(self.real_genres_batch(chunk)?);
        }
        let mut counts: BTreeMap<&str, i64> = BTreeMap::new();
        for genre in watched.iter().filter_map(|m| genres.get(&m.series_id)).flatten() {
            *counts.entry(genre).or_default() += 1;
        }
        let mut ranked: Vec<RecapGenre> =
            counts.into_iter().map(|(genre, episodes)| RecapGenre { genre: genre.to_string(), episodes }).collect();
        ranked.sort_by_key(|g| std::cmp::Reverse(g.episodes));
        ranked.truncate(TOP_GENRES);
        Ok(ranked)
    }

    /// Chapters the user marked one by one, like the manga statistics; light novels have no chapters
    /// of that kind.
    fn fill_manga(&self, recap: &mut YearRecap) -> Result<()> {
        let mut stmt = self.conn.prepare(
            "SELECT m.title, m.cover_url, COUNT(*) AS n FROM manga_progress p JOIN manga m ON m.id = p.manga_id
             WHERE p.via = 'user' AND strftime('%Y', p.read_at, 'localtime') = ?1
               AND UPPER(COALESCE(m.format, '')) <> 'NOVEL'
             GROUP BY m.id ORDER BY n DESC, m.title",
        )?;
        let titles = stmt
            .query_map([format!("{:04}", recap.year)], |r| {
                Ok(RecapShow { title: r.get(0)?, cover_url: r.get(1)?, count: r.get(2)?, minutes: 0 })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        recap.chapters = titles.iter().map(|t| t.count).sum();
        recap.top_manga = titles.into_iter().take(TOP_SHOWS).collect();
        Ok(())
    }
}

/// Months, active days, the longest run of them and the fullest one.
fn fill_days(recap: &mut YearRecap, watched: &[&DeduplicatedSeenEpisode], rows: &HashMap<i64, Row>) {
    let mut days: BTreeMap<NaiveDate, Vec<&DeduplicatedSeenEpisode>> = BTreeMap::new();
    for mark in watched {
        if let Ok(day) = mark.local_day.parse::<NaiveDate>() {
            recap.months[day.month0() as usize] += 1;
            days.entry(day).or_default().push(mark);
        }
    }
    recap.active_days = days.len() as i64;
    let mut run = 0;
    let mut last: Option<NaiveDate> = None;
    for day in days.keys() {
        run = if last.and_then(|l| l.succ_opt()) == Some(*day) { run + 1 } else { 1 };
        recap.longest_streak = recap.longest_streak.max(run);
        last = Some(*day);
    }
    // The first of the fullest ones.
    let fullest = days.iter().rev().max_by_key(|(_, marks)| marks.len());
    recap.busiest_day = fullest.map(|(day, marks)| {
        let titles: HashSet<&str> = marks.iter().map(|m| rows[&m.series_id].title.as_str()).collect();
        RecapDay { day: day.to_string(), episodes: marks.len() as i64, shows: titles.len() as i64 }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_support::mk_airing;

    fn mark(db: &Db, series: i64, number: i64, at: &str) {
        db.conn
            .execute(
                "INSERT INTO episodes(series_id, number, url, seen, seen_at) VALUES (?1, ?2, ?3, 1, ?4)",
                rusqlite::params![series, number.to_string(), format!("https://a.example/{series}/{number}"), at],
            )
            .unwrap();
    }

    #[test]
    fn a_year_counts_what_was_watched_and_not_what_was_written_down() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("a", "https://a.example", "animeytx").unwrap();
        let a = db.upsert_series(src, &mk_airing("a", "Alpha", None)).unwrap();
        let b = db.upsert_series(src, &mk_airing("b", "Beta", None)).unwrap();
        // Midday: the same local day in any time zone near the ones the tests run in.
        for (n, at) in [(1, "2025-03-10"), (2, "2025-03-11"), (3, "2025-03-12"), (4, "2025-06-01")] {
            mark(&db, a, n, &format!("{at} 12:00:0{n}"));
        }
        mark(&db, a, 5, "2024-12-20 12:00:00");
        for n in 1..=2 {
            mark(&db, b, n, &format!("2025-06-01 12:30:0{n}"));
        }
        // A whole show from the past.
        for n in 10..=30 {
            mark(&db, b, n, "2025-07-01 12:00:00");
        }
        let r = db.year_recap(2025).unwrap();
        assert_eq!((r.episodes, r.noted, r.shows, r.active_days, r.longest_streak), (6, 21, 2, 4, 3));
        assert_eq!(r.minutes, 6 * 24);
        assert_eq!((r.months[2], r.months[5], r.months[6]), (3, 3, 0));
        assert_eq!(r.top.iter().map(|s| (s.title.as_str(), s.count)).collect::<Vec<_>>(), [("Alpha", 4), ("Beta", 2)]);
        let day = r.busiest_day.unwrap();
        assert_eq!((day.day.as_str(), day.episodes, day.shows), ("2025-06-01", 3, 2));
        assert_eq!(db.year_recap(2024).unwrap().episodes, 1);
        let empty = db.year_recap(2020).unwrap();
        assert!(empty.episodes == 0 && empty.top.is_empty() && empty.busiest_day.is_none());
    }

    #[test]
    fn a_show_marked_on_two_sites_is_one_show_with_its_anilist_name() {
        let db = Db::open(":memory:").unwrap();
        let one = db.upsert_source("a", "https://a.example", "animeytx").unwrap();
        let two = db.upsert_source("b", "https://b.example", "tioanime").unwrap();
        db.conn
            .execute("INSERT INTO anilist_catalog(id, title, url, duration, sort_order) VALUES (7, 'Alpha Saga', 'https://anilist.co/anime/7', 30, 1)", [])
            .unwrap();
        // Same title, only one of them linked.
        let linked = db.upsert_series(one, &mk_airing("a", "ALPHA SAGA!", None)).unwrap();
        let loose = db.upsert_series(two, &mk_airing("b", "alpha saga", None)).unwrap();
        db.conn.execute("UPDATE series SET anilist_id = 7 WHERE id = ?1", [linked]).unwrap();
        mark(&db, loose, 1, "2025-03-10 12:00:00");
        mark(&db, linked, 2, "2025-03-10 13:00:00");
        let r = db.year_recap(2025).unwrap();
        assert_eq!((r.shows, r.minutes, r.busiest_day.unwrap().shows), (1, 60, 1));
        assert_eq!((r.top[0].title.as_str(), r.top[0].count), ("Alpha Saga", 2));
        // Neither of them linked.
        let upper = db.upsert_series(one, &mk_airing("c", "BETA", None)).unwrap();
        let lower = db.upsert_series(two, &mk_airing("d", "Beta", None)).unwrap();
        mark(&db, upper, 1, "2025-03-11 12:00:00");
        mark(&db, lower, 2, "2025-03-11 13:00:00");
        assert_eq!(db.year_recap(2025).unwrap().shows, 2);
    }
}
