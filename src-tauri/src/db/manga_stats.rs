//! Manga statistics, computed locally from `manga_progress`.
//!
//! Only rows with `via = 'user'` count: `via` is NULL for rows from before the column
//! existed (unknown, never counted) and `backfill` for "followed from chapter N".
//! `read_at` is UTC (`datetime('now')`), so every bucket converts to 'localtime' first,
//! like the anime stats; the day spine is built with calendar-date arithmetic
//! (`NaiveDate`), never "24h steps", so DST changes cannot skip or repeat a day.

use super::{parse_ep_number, Db};
use anyhow::Result;
use chrono::{Duration, NaiveDate};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

const DEFAULT_DAYS: i64 = 182;
const MAX_DAYS: i64 = 3660;

#[derive(Debug, Serialize, PartialEq)]
pub struct DayCount {
    pub date: String,
    pub count: i64,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct NameCount {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct TitleCount {
    pub title: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct MangaStats {
    pub chapters_read: i64,
    /// Light novels, kept apart from `chapters_read`: volumes and chapters read in the period.
    pub novel_volumes_read: i64,
    pub novel_chapters_read: i64,
    pub series_in_progress: i64,
    pub library_size: i64,
    pub unread_total: i64,
    pub caught_up_pct: f64,
    pub streak_current: i64,
    pub streak_best: i64,
    pub per_day: Vec<DayCount>,
    pub genres: Vec<NameCount>,
    pub formats: Vec<NameCount>,
    pub top: Vec<TitleCount>,
}

fn top_n(map: HashMap<String, i64>, n: usize) -> Vec<(String, i64)> {
    let mut v: Vec<_> = map.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

/// (current, best) streak over a set of days. The current streak may end today or
/// yesterday (today's reading is not over yet).
fn streaks(days: &[NaiveDate], today: NaiveDate) -> (i64, i64) {
    let (mut best, mut run) = (0i64, 0i64);
    let mut prev: Option<NaiveDate> = None;
    for &d in days {
        run = if prev.is_some_and(|p| p + Duration::days(1) == d) { run + 1 } else { 1 };
        best = best.max(run);
        prev = Some(d);
    }
    let current = match days.last() {
        Some(&last) if last == today || last + Duration::days(1) == today => run,
        _ => 0,
    };
    (current, best)
}

impl Db {
    pub fn manga_stats(&self, days: Option<i64>) -> Result<MangaStats> {
        self.manga_stats_at(days, chrono::Local::now().date_naive())
    }

    pub(crate) fn manga_stats_at(&self, days: Option<i64>, today: NaiveDate) -> Result<MangaStats> {
        let days = days.unwrap_or(DEFAULT_DAYS).clamp(1, MAX_DAYS);
        let start = today - Duration::days(days - 1);

        // Distinct local days with a user read, all time (streaks ignore the window).
        let mut per_day_all: BTreeMap<NaiveDate, i64> = BTreeMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT DATE(read_at, 'localtime') AS d, COUNT(*) FROM manga_progress
                 WHERE via='user' AND read_at IS NOT NULL GROUP BY d",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows {
                let (d, n) = row?;
                if let Some(d) = d.and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok()) {
                    *per_day_all.entry(d).or_insert(0) += n;
                }
            }
        }
        let day_list: Vec<NaiveDate> = per_day_all.keys().copied().collect();
        let (streak_current, streak_best) = streaks(&day_list, today);

        let mut per_day = Vec::with_capacity(days as usize);
        let mut chapters_read = 0;
        for i in 0..days {
            let d = start + Duration::days(i);
            let count = per_day_all.get(&d).copied().unwrap_or(0);
            chapters_read += count;
            per_day.push(DayCount { date: d.format("%Y-%m-%d").to_string(), count });
        }

        // `genres` arrives with the library work; before then the part is empty.
        let has_genres = self
            .conn
            .prepare("PRAGMA table_info(manga)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .any(|c| c == "genres");
        let genres_col = if has_genres { "COALESCE(m.genres, '[]')" } else { "'[]'" };
        let mut genres: HashMap<String, i64> = HashMap::new();
        let mut formats: HashMap<String, i64> = HashMap::new();
        let mut top: HashMap<String, i64> = HashMap::new();
        {
            let sql = format!(
                "SELECT m.title, m.country, {genres_col}, COUNT(*) FROM manga_progress p
                 JOIN manga m ON m.id = p.manga_id
                 WHERE p.via='user' AND p.read_at IS NOT NULL
                   AND DATE(p.read_at, 'localtime') BETWEEN ?1 AND ?2
                 GROUP BY m.id"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(
                [start.format("%Y-%m-%d").to_string(), today.format("%Y-%m-%d").to_string()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                },
            )?;
            for row in rows {
                let (title, country, genre_json, n) = row?;
                *top.entry(title).or_insert(0) += n;
                let format = match country.as_deref() {
                    Some("JP") => Some("manga"),
                    Some("KR") => Some("manhwa"),
                    Some("CN") | Some("TW") => Some("manhua"),
                    _ => None,
                };
                if let Some(f) = format {
                    *formats.entry(f.to_string()).or_insert(0) += n;
                }
                for g in serde_json::from_str::<Vec<String>>(&genre_json).unwrap_or_default() {
                    *genres.entry(g).or_insert(0) += n;
                }
            }
        }

        // Library numbers use the same rule as `pending_manga`: unread = distinct chapter
        // numbers above the highest one read. Two queries for all followed series.
        let mut chapters: HashMap<i64, Vec<f64>> = HashMap::new();
        {
            // The chosen chapter languages, as on the pending and library screens.
            let setting = self.get_setting("manga_languages")?.unwrap_or_else(|| "es,en".into());
            let languages = serde_json::to_string(&setting.split(',').collect::<Vec<_>>())?;
            let mut stmt = self.conn.prepare(
                "SELECT DISTINCT c.manga_id, c.number FROM manga_chapters c
                 JOIN manga m ON m.id = c.manga_id WHERE m.followed=1 AND m.reading_status='reading'
                 AND c.language IN (SELECT value FROM json_each(?1))",
            )?;
            for row in stmt.query_map([languages], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                let (id, n) = row?;
                chapters.entry(id).or_default().push(parse_ep_number(&n).unwrap_or(0.0));
            }
        }
        let mut watermark: HashMap<i64, f64> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT p.manga_id, p.number FROM manga_progress p
                 JOIN manga m ON m.id = p.manga_id WHERE m.followed=1 AND p.read_at IS NOT NULL",
            )?;
            for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                let (id, n) = row?;
                let v = parse_ep_number(&n).unwrap_or(0.0);
                watermark.entry(id).and_modify(|w| *w = w.max(v)).or_insert(v);
            }
        }
        // The library counts every followed title; the reading figures only the ones being read.
        let library_size: i64 = self.conn.query_row("SELECT COUNT(*) FROM manga WHERE followed=1", [], |r| r.get(0))?;
        let followed: Vec<i64> = self
            .conn
            .prepare("SELECT id FROM manga WHERE followed=1 AND reading_status='reading'")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let (mut unread_total, mut in_progress, mut with_chapters, mut caught_up) = (0i64, 0i64, 0i64, 0i64);
        for id in &followed {
            let w = watermark.get(id).copied();
            let nums = chapters.get(id).map(Vec::as_slice).unwrap_or(&[]);
            let unread = nums.iter().filter(|n| w.is_none_or(|w| **n > w)).count() as i64;
            unread_total += unread;
            if !nums.is_empty() {
                with_chapters += 1;
                if unread == 0 {
                    caught_up += 1;
                }
            }
            if w.is_some() && unread > 0 {
                in_progress += 1;
            }
        }
        // Share of followed series that have chapters and no unread ones.
        let caught_up_pct = if with_chapters == 0 {
            0.0
        } else {
            (caught_up as f64 / with_chapters as f64 * 1000.0).round() / 10.0
        };

        let pairs = |v: Vec<(String, i64)>| v.into_iter().map(|(name, count)| NameCount { name, count }).collect();
        let (novel_volumes_read, novel_chapters_read) = self.novel_read_between(start, today)?;
        Ok(MangaStats {
            chapters_read,
            novel_volumes_read,
            novel_chapters_read,
            series_in_progress: in_progress,
            library_size,
            unread_total,
            caught_up_pct,
            streak_current,
            streak_best,
            per_day,
            genres: pairs(top_n(genres, 8)),
            formats: pairs(top_n(formats, 3)),
            top: top_n(top, 5).into_iter().map(|(title, count)| TitleCount { title, count }).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::manga::{NewChapter, NewManga};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn mk(db: &Db, anilist_id: i64, title: &str, country: &str, genres: Option<&str>) -> i64 {
        let id = db
            .upsert_manga(&NewManga {
                anilist_id,
                title: title.into(),
                title_native: None,
                cover_url: None,
                country: Some(country.into()),
                status: None,
            })
            .unwrap();
        db.set_manga_followed(id, true).unwrap();
        if let Some(g) = genres {
            // The column is added by the library work; the fixture adds it when missing.
            let _ = db.conn.execute("ALTER TABLE manga ADD COLUMN genres TEXT NOT NULL DEFAULT '[]'", []);
            db.conn.execute("UPDATE manga SET genres=?1 WHERE id=?2", rusqlite::params![g, id]).unwrap();
        }
        id
    }

    fn chapters(db: &Db, id: i64, nums: &[&str]) {
        let list: Vec<_> = nums
            .iter()
            .map(|n| NewChapter {
                number: (*n).into(),
                language: "es".into(),
                source: "mangadex".into(),
                source_chapter_id: format!("{id}-{n}"),
                group_name: None,
                external_url: None,
                published_at: None,
            })
            .collect();
        db.upsert_manga_chapters(id, &list).unwrap();
    }

    fn read(db: &Db, id: i64, n: &str, at: &str, via: Option<&str>) {
        db.conn
            .execute(
                "INSERT INTO manga_progress (manga_id, number, read_at, via) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![id, n, at, via],
            )
            .unwrap();
    }

    #[test]
    fn counts_only_user_reads_and_zero_fills_the_spine() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", "JP", None);
        read(&db, a, "1", "2026-06-10 12:00:00", Some("user"));
        read(&db, a, "2", "2026-06-10 12:05:00", Some("user"));
        read(&db, a, "3", "2026-06-10 12:05:00", Some("backfill"));
        read(&db, a, "4", "2026-06-10 12:05:00", None);
        let s = db.manga_stats_at(Some(7), d("2026-06-12")).unwrap();
        assert_eq!(s.chapters_read, 2);
        assert_eq!(s.per_day.len(), 7);
        assert_eq!(s.per_day[0].date, "2026-06-06");
        assert_eq!(s.per_day[6].date, "2026-06-12");
        assert_eq!(s.per_day.iter().map(|x| x.count).sum::<i64>(), 2);
        assert_eq!(s.per_day[4], DayCount { date: "2026-06-10".into(), count: 2 });
        assert_eq!(db.manga_stats_at(None, d("2026-06-12")).unwrap().per_day.len(), 182);
    }

    #[test]
    fn spine_has_one_bucket_per_calendar_day_across_dst_changes() {
        let db = Db::open(":memory:").unwrap();
        // Spans the 2026 spring-forward (Mar 29) and fall-back (Oct 25) weekends in Europe.
        for (today, days) in [("2026-04-02", 10), ("2026-10-28", 10), ("2026-11-02", 182)] {
            let s = db.manga_stats_at(Some(days), d(today)).unwrap();
            assert_eq!(s.per_day.len() as i64, days);
            for w in s.per_day.windows(2) {
                assert_eq!(d(&w[0].date) + Duration::days(1), d(&w[1].date));
            }
            assert_eq!(s.per_day.last().unwrap().date, today);
        }
    }

    #[test]
    fn streaks_current_may_end_yesterday_and_best_spans_all_time() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", "JP", None);
        // Noon UTC keeps the local date equal to the UTC date in any timezone but +/-12.
        for (i, day) in ["2026-05-01", "2026-05-02", "2026-05-03", "2026-05-04", "2026-06-09", "2026-06-10"]
            .iter()
            .enumerate()
        {
            read(&db, a, &i.to_string(), &format!("{day} 12:00:00"), Some("user"));
        }
        let s = db.manga_stats_at(Some(30), d("2026-06-11")).unwrap();
        assert_eq!((s.streak_current, s.streak_best), (2, 4));
        let s = db.manga_stats_at(Some(30), d("2026-06-13")).unwrap();
        assert_eq!(s.streak_current, 0);
    }

    #[test]
    fn groups_genres_formats_and_top() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", "JP", Some(r#"["Action","Drama"]"#));
        let b = mk(&db, 2, "B", "KR", Some(r#"["Action"]"#));
        let c = mk(&db, 3, "C", "TW", Some("[]"));
        for n in 1..=3 {
            read(&db, a, &n.to_string(), "2026-06-10 12:00:00", Some("user"));
        }
        read(&db, b, "1", "2026-06-10 12:00:00", Some("user"));
        read(&db, c, "1", "2026-06-10 12:00:00", Some("user"));
        let s = db.manga_stats_at(Some(7), d("2026-06-12")).unwrap();
        assert_eq!(s.genres[0], NameCount { name: "Action".into(), count: 4 });
        assert_eq!(s.genres[1], NameCount { name: "Drama".into(), count: 3 });
        let f: Vec<_> = s.formats.iter().map(|x| (x.name.as_str(), x.count)).collect();
        assert_eq!(f, vec![("manga", 3), ("manhua", 1), ("manhwa", 1)]);
        assert_eq!(s.top[0], TitleCount { title: "A".into(), count: 3 });
    }

    #[test]
    fn missing_genres_column_gives_an_empty_genre_list() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", "JP", None);
        read(&db, a, "1", "2026-06-10 12:00:00", Some("user"));
        let s = db.manga_stats_at(Some(7), d("2026-06-12")).unwrap();
        assert!(s.genres.is_empty());
        assert_eq!(s.chapters_read, 1);
    }

    #[test]
    fn library_numbers_follow_the_pending_rule() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", "JP", None);
        let b = mk(&db, 2, "B", "JP", None);
        let _empty = mk(&db, 3, "C", "JP", None);
        chapters(&db, a, &["1", "2", "3", "4"]);
        chapters(&db, b, &["1", "2"]);
        db.set_manga_read_cascade(a, "2", true).unwrap();
        db.set_manga_read_cascade(b, "2", true).unwrap();
        let s = db.manga_stats_at(Some(7), chrono::Local::now().date_naive()).unwrap();
        assert_eq!(s.library_size, 3);
        assert_eq!(s.unread_total, 2);
        assert_eq!(s.series_in_progress, 1);
        assert_eq!(s.caught_up_pct, 50.0);
        assert_eq!(s.chapters_read, 2); // one marked chapter per series; the cascade is not reading
    }

    #[test]
    fn follow_backfill_is_not_counted_and_a_user_mark_is() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", "JP", None);
        chapters(&db, a, &["1", "2", "3", "4", "5"]);
        db.set_manga_read_cascade_via(a, "3", true, "backfill").unwrap();
        let today = chrono::Local::now().date_naive();
        assert_eq!(db.manga_stats_at(Some(7), today).unwrap().chapters_read, 0);
        db.set_manga_read_cascade(a, "4", true).unwrap();
        // Only chapter 4 is new: 1-3 keep their backfill origin.
        assert_eq!(db.manga_stats_at(Some(7), today).unwrap().chapters_read, 1);
    }

    #[test]
    fn jumping_ahead_counts_only_the_chapter_marked() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", "JP", None);
        chapters(&db, a, &["1", "2", "3", "4", "5"]);
        db.set_manga_read_cascade(a, "5", true).unwrap();
        assert_eq!(db.manga_stats(Some(7)).unwrap().chapters_read, 1);
    }

    #[test]
    fn following_from_a_chapter_before_any_chapter_is_known_counts_nothing() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", "JP", None);
        db.set_manga_read_cascade_via(a, "3", true, "backfill").unwrap();
        chapters(&db, a, &["1", "2", "3", "4", "5"]);
        assert_eq!(db.read_manga_numbers(a).unwrap(), vec!["1", "2", "3"]);
        let s = db.manga_stats(Some(7)).unwrap();
        assert_eq!(s.chapters_read, 0);
    }

    #[test]
    fn reads_near_midnight_utc_land_on_their_local_day() {
        use chrono::TimeZone;
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", "JP", None);
        // Both sides of UTC midnight, in winter and summer time: the expected bucket is
        // whatever the OS timezone says, so the test holds on any machine.
        let stamps = ["2026-01-15 23:30:00", "2026-07-15 00:30:00"];
        for (i, at) in stamps.iter().enumerate() {
            read(&db, a, &i.to_string(), at, Some("user"));
        }
        let s = db.manga_stats_at(Some(365), d("2026-12-01")).unwrap();
        for at in stamps {
            let utc = chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H:%M:%S").unwrap();
            let local = chrono::Local.from_utc_datetime(&utc).date_naive().format("%Y-%m-%d").to_string();
            assert_eq!(s.per_day.iter().find(|x| x.date == local).unwrap().count, 1, "{at}");
        }
    }

    #[test]
    fn old_rows_without_via_start_empty_and_the_column_migrates_idempotently() {
        let dir = std::env::temp_dir().join(format!("aot-manga-via-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.sqlite");
        let path = path.to_str().unwrap();
        {
            let db = Db::open(path).unwrap();
            db.conn.execute_batch("ALTER TABLE manga_progress DROP COLUMN via;").unwrap();
            let a = mk(&db, 1, "A", "JP", None);
            db.conn
                .execute("INSERT INTO manga_progress (manga_id, number, read_at) VALUES (?1, '1', datetime('now'))", [a])
                .unwrap();
        }
        let db = Db::open(path).unwrap();
        drop(db);
        let db = Db::open(path).unwrap();
        let s = db.manga_stats(Some(7)).unwrap();
        assert_eq!(s.chapters_read, 0);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stays_fast_with_fifty_thousand_progress_rows() {
        let db = Db::open(":memory:").unwrap();
        let tx = db.conn.unchecked_transaction().unwrap();
        for m in 0..200 {
            let id = mk(&db, 1000 + m, &format!("M{m}"), "JP", None);
            for n in 0..250 {
                tx.execute(
                    "INSERT INTO manga_progress (manga_id, number, read_at, via)
                     VALUES (?1, ?2, datetime('now', ?3), 'user')",
                    rusqlite::params![id, n.to_string(), format!("-{} days", (m * 7 + n) % 400)],
                )
                .unwrap();
                for lang in ["es", "en"] {
                    tx.execute(
                        "INSERT INTO manga_chapters (manga_id, number, language, source, source_chapter_id)
                         VALUES (?1, ?2, ?3, 'mangadex', ?4)",
                        rusqlite::params![id, n.to_string(), lang, format!("{id}-{n}-{lang}")],
                    )
                    .unwrap();
                }
            }
        }
        tx.commit().unwrap();
        let t = std::time::Instant::now();
        let s = db.manga_stats(None).unwrap();
        let elapsed = t.elapsed();
        println!("manga_stats at 50k progress / 100k chapter rows: {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_secs(2), "took {elapsed:?}");
        assert_eq!(s.per_day.len(), 182);
        assert!(s.chapters_read > 0);
    }
}
