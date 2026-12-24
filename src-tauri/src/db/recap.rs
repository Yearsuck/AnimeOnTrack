//! The year in review: what was watched and read in one calendar year.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::Result;
use chrono::{Datelike, NaiveDate};

use super::stats::{franchise_display_title, known_duration, minutes_per_episode, DeduplicatedSeenEpisode};
use super::Db;
use crate::models::{
    RecapBefore, RecapDay, RecapFavourite, RecapFind, RecapGenre, RecapMarathon, RecapScored, RecapShow, RecapStudio,
    YearRecap,
};

/// More episodes than this marked in the same second were written down, not watched: an import, a
/// show from the past, "seen up to here". They would be most of the year of anyone who set up the
/// app in it, and their day would always be the record.
const WATCHED_AT_ONCE: usize = 4;
const TOP_SHOWS: usize = 5;
const TOP_GENRES: usize = 5;

const TOP_SCORED: usize = 3;
const WALL_COVERS: usize = 40;
/// Fewer marks with their hour say nothing about when someone watches anime.
const HOURS_WORTH: i64 = 10;
/// Episodes to have seen of a show for it to be a find, and not one tried and left.
const WATCHED_FOR_REAL: i64 = 3;

struct Row {
    title: String,
    minutes: i64,
    cover_url: Option<String>,
    banner_url: Option<String>,
    studio: Option<String>,
    year: Option<i64>,
    popularity: Option<i64>,
    /// Episodes of the season, on AniList.
    total: Option<i64>,
    score: Option<f64>,
}

#[derive(Default)]
struct Show {
    episodes: i64,
    minutes: i64,
    /// Rows it was watched on, with their episodes: the most watched gives the cover.
    rows: BTreeMap<i64, i64>,
}

impl Show {
    fn main_row(&self) -> i64 {
        self.rows.iter().max_by_key(|(id, n)| (**n, -**id)).map(|(id, _)| *id).unwrap_or_default()
    }
}

/// What was watched one by one in `year`, and how much was written down many at a time.
fn watched_in<'a>(
    marks: &'a [DeduplicatedSeenEpisode],
    at_once: &HashMap<&str, usize>,
    year: i32,
) -> (Vec<&'a DeduplicatedSeenEpisode>, i64) {
    let (watched, noted): (Vec<_>, Vec<_>) = marks
        .iter()
        .filter(|m| m.local_year == year)
        .partition(|m| at_once[m.seen_at.as_str()] <= WATCHED_AT_ONCE);
    (watched, noted.len() as i64)
}

impl Db {
    pub fn year_recap(&self, year: i32) -> Result<YearRecap> {
        let mut recap = YearRecap { year, ..YearRecap::default() };
        let marks = self.deduplicated_seen_episodes()?;
        let mut at_once: HashMap<&str, usize> = HashMap::new();
        for mark in &marks {
            *at_once.entry(&mark.seen_at).or_default() += 1;
        }
        let (watched, noted) = watched_in(&marks, &at_once, year);
        let (before, _) = watched_in(&marks, &at_once, year - 1);
        recap.episodes = watched.len() as i64;
        recap.noted = noted;

        let ids: Vec<i64> = watched.iter().map(|m| m.series_id).collect::<BTreeSet<_>>().into_iter().collect();
        let groups: HashMap<i64, &str> =
            watched.iter().chain(&before).map(|m| (m.series_id, m.group.as_str())).collect();
        let rows = self.recap_rows(&groups)?;
        if !before.is_empty() {
            recap.previous = Some(RecapBefore {
                episodes: before.len() as i64,
                minutes: before.iter().map(|m| rows[&m.series_id].minutes).sum(),
            });
        }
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
        self.fill_genres(&mut recap, &watched, &ids)?;
        fill_days(&mut recap, &watched, &rows);
        fill_seasons(&mut recap, &marks, &watched, &rows);

        let mut ranked: Vec<(String, Show)> = shows.into_iter().collect();
        ranked.sort_by(|(a, x), (b, y)| y.episodes.cmp(&x.episodes).then(y.minutes.cmp(&x.minutes)).then(a.cmp(b)));
        fill_shows(&mut recap, &ranked, &rows);
        if let Some((title, show)) = ranked.first() {
            let days: BTreeSet<&str> = watched
                .iter()
                .filter(|m| rows[&m.series_id].title == *title)
                .map(|m| m.local_day.as_str())
                .collect();
            recap.favourite = Some(RecapFavourite {
                banner_url: rows[&show.main_row()].banner_url.clone(),
                first_day: days.first().map(|d| d.to_string()).unwrap_or_default(),
                last_day: days.last().map(|d| d.to_string()).unwrap_or_default(),
                days: days.len() as i64,
            });
        }
        for (title, show) in ranked.into_iter().take(TOP_SHOWS) {
            recap.top.push(RecapShow {
                title,
                cover_url: rows[&show.main_row()].cover_url.clone(),
                count: show.episodes,
                minutes: show.minutes,
            });
        }
        self.fill_manga(&mut recap)?;
        Ok(recap)
    }

    /// Name, minutes of one episode, cover and the rest of each row: AniList's when the show is linked, on
    /// this site or another, so that its seasons and sites read the same. Without AniList, the name of
    /// its first row.
    fn recap_rows(&self, groups: &HashMap<i64, &str>) -> Result<HashMap<i64, Row>> {
        let mut stmt = self.conn.prepare(
            "SELECT COALESCE(NULLIF(c.title, ''), s.title), c.duration, COALESCE(c.format, s.kind),
                    COALESCE(NULLIF(c.cover_url, ''), s.cover_url), NULLIF(c.banner_url, ''),
                    NULLIF(c.studio, ''), CAST(strftime('%Y', c.start_date, 'unixepoch') AS INTEGER),
                    c.popularity, c.episodes, s.user_score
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
                        banner_url: r.get(4)?,
                        studio: r.get(5)?,
                        year: r.get(6)?,
                        popularity: r.get(7)?,
                        total: r.get(8)?,
                        score: r.get(9)?,
                    })
                })?;
                Ok((id, row))
            })
            .collect()
    }

    fn fill_genres(&self, recap: &mut YearRecap, watched: &[&DeduplicatedSeenEpisode], ids: &[i64]) -> Result<()> {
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
        recap.genre_count = ranked.len() as i64;
        ranked.truncate(TOP_GENRES);
        recap.genres = ranked;
        Ok(())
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
        recap.manga_titles = titles.len() as i64;
        recap.covers.extend(titles.iter().filter_map(|t| t.cover_url.clone()));
        recap.covers.truncate(WALL_COVERS);
        recap.top_manga = titles.into_iter().take(TOP_SHOWS).collect();
        Ok(())
    }
}

/// Months, active days, the longest run of them and the fullest one.
fn fill_days(recap: &mut YearRecap, watched: &[&DeduplicatedSeenEpisode], rows: &HashMap<i64, Row>) {
    let mut days: BTreeMap<NaiveDate, Vec<&DeduplicatedSeenEpisode>> = BTreeMap::new();
    let leap = NaiveDate::from_ymd_opt(recap.year, 2, 29).is_some();
    recap.days = vec![0; if leap { 366 } else { 365 }];
    recap.weekdays = vec![0; 7];
    recap.hours = vec![0; 24];
    for mark in watched {
        if let Ok(day) = mark.local_day.parse::<NaiveDate>() {
            recap.months[day.month0() as usize] += 1;
            recap.days[day.ordinal0() as usize] += 1;
            recap.weekdays[day.weekday().num_days_from_monday() as usize] += 1;
            if mark.live {
                recap.hours[(mark.local_hour.clamp(0, 23)) as usize] += 1;
            }
            days.entry(day).or_default().push(mark);
        }
    }
    if recap.hours.iter().sum::<i64>() < HOURS_WORTH {
        recap.hours.clear();
    }
    recap.active_days = days.len() as i64;
    let mut run = 0;
    let mut last: Option<NaiveDate> = None;
    for day in days.keys() {
        run = if last.and_then(|l| l.succ_opt()) == Some(*day) { run + 1 } else { 1 };
        if run > recap.longest_streak {
            recap.longest_streak = run;
            recap.streak_start = (*day - chrono::Duration::days(run - 1)).to_string().into();
        }
        last = Some(*day);
    }
    // The first of the fullest ones.
    let fullest = days.iter().rev().max_by_key(|(_, marks)| marks.len());
    recap.busiest_day = fullest.map(|(day, marks)| {
        let titles: HashSet<&str> = marks.iter().map(|m| rows[&m.series_id].title.as_str()).collect();
        RecapDay { day: day.to_string(), episodes: marks.len() as i64, shows: titles.len() as i64 }
    });
}

/// Seasons finished and started, and the longest sitting of one show.
fn fill_seasons(
    recap: &mut YearRecap,
    marks: &[DeduplicatedSeenEpisode],
    watched: &[&DeduplicatedSeenEpisode],
    rows: &HashMap<i64, Row>,
) {
    let mut finished: HashSet<&str> = HashSet::new();
    let mut sittings: BTreeMap<(&str, &str), (i64, i64)> = BTreeMap::new();
    for mark in watched {
        let row = &rows[&mark.series_id];
        if row.total.is_some_and(|n| n > 0 && mark.episode == n.to_string()) {
            finished.insert(&mark.group);
        }
        let sitting = sittings.entry((&mark.local_day, &row.title)).or_insert((0, mark.series_id));
        sitting.0 += 1;
    }
    recap.finished = finished.len() as i64;
    // The first of the longest ones.
    let longest = sittings.iter().rev().max_by_key(|(_, (n, _))| *n);
    recap.marathon = longest.filter(|(_, (n, _))| *n >= WATCHED_FOR_REAL).map(|((day, title), (episodes, sid))| RecapMarathon {
        title: title.to_string(),
        cover_url: rows[sid].cover_url.clone(),
        day: day.to_string(),
        episodes: *episodes,
    });
    let mut first: HashMap<&str, &str> = HashMap::new();
    for mark in marks {
        let at = first.entry(&mark.group).or_insert(&mark.seen_at);
        *at = (*at).min(&mark.seen_at);
    }
    let started: HashSet<&str> =
        watched.iter().filter(|m| first[m.group.as_str()] == m.seen_at).map(|m| m.group.as_str()).collect();
    recap.started = started.len() as i64;
}

/// Studio, finds, best scores and the wall of covers. `ranked`: most watched first.
fn fill_shows(recap: &mut YearRecap, ranked: &[(String, Show)], rows: &HashMap<i64, Row>) {
    let mut studios: BTreeMap<&str, (i64, i64)> = BTreeMap::new();
    for (_, show) in ranked {
        if let Some(name) = rows[&show.main_row()].studio.as_deref() {
            let studio = studios.entry(name).or_default();
            studio.0 += 1;
            studio.1 += show.episodes;
        }
    }
    recap.studio = studios
        .into_iter()
        .max_by_key(|(name, n)| (n.1, n.0, std::cmp::Reverse(*name)))
        .map(|(name, (shows, episodes))| RecapStudio { name: name.to_string(), shows, episodes });

    let find = |value: fn(&Row) -> Option<i64>| {
        ranked
            .iter()
            .filter(|(_, show)| show.episodes >= WATCHED_FOR_REAL)
            .filter_map(|(title, show)| {
                let row = &rows[&show.main_row()];
                let value = value(row).filter(|v| *v > 0)?;
                Some(RecapFind { title: title.clone(), cover_url: row.cover_url.clone(), value })
            })
            .min_by_key(|f| f.value)
    };
    recap.oldest = find(|row| row.year);
    recap.gem = find(|row| row.popularity);

    let mut scored: Vec<RecapScored> = ranked
        .iter()
        .filter_map(|(title, show)| {
            // Several seasons are one show here: its best one.
            let best = show.rows.keys().filter_map(|id| rows[id].score.map(|s| (s, id)));
            let (score, id) = best.max_by(|a, b| a.0.total_cmp(&b.0))?;
            Some(RecapScored { title: title.clone(), cover_url: rows[id].cover_url.clone(), score })
        })
        .collect();
    // A stable sort: of two alike, the most watched.
    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    scored.truncate(TOP_SCORED);
    recap.best_scored = scored;

    let mut seen = HashSet::new();
    let covers = ranked.iter().filter_map(|(_, show)| rows[&show.main_row()].cover_url.clone());
    // A picture kept as text would be sent forty times over.
    recap.covers = covers.filter(|c| !c.starts_with("data:") && seen.insert(c.clone())).take(WALL_COVERS).collect();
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
        assert_eq!(r.streak_start.as_deref(), Some("2025-03-10"));
        assert_eq!((r.days.len(), r.days.iter().sum::<i64>(), r.days[68]), (365, 6, 1));
        assert_eq!(r.weekdays, [1, 1, 1, 0, 0, 0, 3], "10 March 2025 is a Monday, 1 June a Sunday");
        assert!(r.hours.is_empty(), "none marked from Pending");
        assert_eq!(r.previous.as_ref().unwrap().episodes, 1);
        assert_eq!((r.started, r.finished), (1, 0), "Alpha comes from the year before");
        assert_eq!(r.favourite.as_ref().unwrap().days, 4);
        assert!(r.marathon.is_none(), "two in a day are not a marathon");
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

    #[test]
    fn finds_scores_studio_and_the_longest_sitting() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("a", "https://a.example", "animeytx").unwrap();
        for (id, title, start, popularity, studio, episodes) in [
            (1, "Classic", 946_728_000, 900_000, "Old Hands", 4),
            (2, "Rarity", 1_735_732_800, 300, "New Hands", 12),
            (3, "Tried Once", 100_000_000, 5, "Nobody", 12),
        ] {
            db.conn
                .execute(
                    "INSERT INTO anilist_catalog(id, title, url, start_date, popularity, studio, episodes, cover_url, sort_order)
                     VALUES (?1, ?2, 'u', ?3, ?4, ?5, ?6, 'https://c.example/' || ?1, ?1)",
                    rusqlite::params![id, title, start, popularity, studio, episodes],
                )
                .unwrap();
        }
        let row = |id: i64, title: &str| {
            let sid = db.upsert_series(src, &mk_airing(&format!("s{id}"), title, None)).unwrap();
            db.set_anilist_id(sid, id).unwrap();
            sid
        };
        let (classic, rarity, tried) = (row(1, "Classic"), row(2, "Rarity"), row(3, "Tried Once"));
        for n in 1..=4 {
            mark(&db, classic, n, &format!("2025-05-01 1{n}:00:00"));
        }
        for n in 1..=3 {
            mark(&db, rarity, n, &format!("2025-05-0{} 12:00:00", n + 1));
        }
        mark(&db, tried, 1, "2025-05-09 12:00:00");
        db.conn.execute("UPDATE series SET user_score = 9.5 WHERE id = ?1", [rarity]).unwrap();
        db.conn.execute("UPDATE episodes SET pending_seen_at = seen_at", []).unwrap();
        let r = db.year_recap(2025).unwrap();
        assert_eq!((r.oldest.as_ref().unwrap().title.as_str(), r.oldest.as_ref().unwrap().value), ("Classic", 2000));
        assert_eq!((r.gem.as_ref().unwrap().title.as_str(), r.gem.as_ref().unwrap().value), ("Rarity", 300));
        assert_eq!(r.studio.as_ref().map(|s| (s.name.as_str(), s.shows, s.episodes)), Some(("Old Hands", 1, 4)));
        let marathon = r.marathon.as_ref().unwrap();
        assert_eq!((marathon.title.as_str(), marathon.day.as_str(), marathon.episodes), ("Classic", "2025-05-01", 4));
        assert_eq!(r.best_scored.iter().map(|s| (s.title.as_str(), s.score)).collect::<Vec<_>>(), [("Rarity", 9.5)]);
        assert_eq!((r.finished, r.started), (1, 3), "the four episodes of the classic");
        assert_eq!(r.covers, ["https://c.example/1", "https://c.example/2", "https://c.example/3"]);
        assert!(r.hours.is_empty(), "eight are too few");
        for n in 5..=6 {
            mark(&db, rarity, n, &format!("2025-06-0{n} 12:00:00"));
        }
        db.conn.execute("UPDATE episodes SET pending_seen_at = seen_at", []).unwrap();
        assert_eq!(db.year_recap(2025).unwrap().hours.iter().sum::<i64>(), 10);
    }
}
