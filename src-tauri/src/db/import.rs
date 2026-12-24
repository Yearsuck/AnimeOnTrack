//! Merge a library export (`library_export`) into this database. Only ever adds: it never
//! unfollows, unmarks or overwrites a value the user already has here.
//!
//! The file holds no episode list. A show without a row gets an `anilist-N` placeholder on the
//! active site, and its progress waits in `carried_seen_number` until the episodes exist; the
//! dates they were watched on wait in `carried_dates` (`watch_dates.rs`).

use super::manga::{NewManga, READING_STATUSES};
use super::manga_novels::MAX_READ;
use super::scores::{normalize_note, validate_score};
use super::watch_dates::{clean_date, WatchDates, WatchMark};
use super::Db;
use crate::library_export::{AnimeExport, LibraryExport, MangaExport};
use crate::matching::CatalogIndex;
use crate::models::Series;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct ImportReport {
    pub anime: usize,
    pub manga: usize,
    /// Anime with no AniList id that nothing here matches by title.
    pub skipped: usize,
    /// The skipped ones the user followed or watched, to add by hand.
    pub skipped_titles: Vec<String>,
}

const WATCH_STATUSES: [&str; 5] = ["watching", "planned", "completed", "paused", "dropped"];

fn score_of(v: Option<f64>) -> Option<f64> {
    validate_score(v).ok().flatten()
}

fn note_of(v: &Option<String>) -> Option<String> {
    normalize_note(v.clone()).ok().flatten()
}

/// The dates of a show. A file of before 1.1.0 only says when its last episode was watched.
fn dates_of(a: &AnimeExport) -> WatchDates {
    match &a.last_seen_at {
        Some(at) if a.watched_on.is_empty() && a.highest_seen_episode > 0.0 => {
            let last = super::episode_align::format_ep_number(a.highest_seen_episode);
            WatchDates::from([(last, WatchMark { at: at.clone(), live: false })])
        }
        _ => a.watched_on.clone(),
    }
}

impl Db {
    /// When each chapter was read. A mark the reader made on that chapter says more than one that
    /// was filled in, and of two alike the first one stays.
    fn import_manga_dates(&self, id: i64, m: &MangaExport) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (number, mark) in &m.read_on {
            if number.parse::<f64>().is_ok_and(|n| n.abs() > MAX_READ as f64) {
                continue;
            }
            let Some(at) = clean_date(&mark.at) else { continue };
            self.conn.execute(
                "INSERT INTO manga_progress (manga_id, number, read_at, via) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(manga_id, number) DO UPDATE SET
                    read_at = CASE
                        WHEN read_at IS NULL OR (excluded.via='user' AND COALESCE(via, '')<>'user') THEN excluded.read_at
                        WHEN via='user' AND excluded.via<>'user' THEN read_at
                        ELSE MIN(read_at, excluded.read_at) END,
                    via = CASE WHEN read_at IS NULL OR excluded.via='user' THEN excluded.via ELSE via END",
                params![id, number, at, if mark.live { "user" } else { "backfill" }],
            )?;
        }
        for step in &m.novel_log {
            let Some(at) = clean_date(&step.at) else { continue };
            self.conn.execute(
                "INSERT INTO manga_novel_log (manga_id, at, delta) SELECT ?1, ?2, ?3
                 WHERE NOT EXISTS (SELECT 1 FROM manga_novel_log WHERE manga_id=?1 AND at=?2 AND delta=?3)",
                // Statistics add these up: SQLite fails the whole query on an overflow.
                params![id, at, step.delta.clamp(-MAX_READ, MAX_READ)],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn import_library(&self, source_id: i64, lib: &LibraryExport) -> Result<ImportReport> {
        let mut report = ImportReport::default();
        // Built only if a file has shows without an AniList id.
        let index = match lib.anime.iter().any(|a| a.anilist_id.is_none()) {
            true => Some(CatalogIndex::build(&self.catalog_titles_for_index()?)),
            false => None,
        };
        // One commit for the thousands of anime rows.
        let tx = self.conn.unchecked_transaction()?;
        for a in &lib.anime {
            if self.import_anime(source_id, a, index.as_ref())? {
                report.anime += 1;
            } else {
                report.skipped += 1;
                if a.followed || a.watched_externally || a.highest_seen_episode > 0.0 {
                    report.skipped_titles.push(a.title.clone());
                }
            }
        }
        tx.commit()?;
        // The manga writers open their own transactions.
        for m in &lib.manga {
            self.import_manga(m)?;
            report.manga += 1;
        }
        self.sync_library_from_series()?;
        Ok(report)
    }

    fn series_ids(&self, sql: &str, value: &dyn rusqlite::ToSql) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare_cached(sql)?;
        let ids = stmt.query_map([value], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// False when the show cannot be identified.
    fn import_anime(&self, source_id: i64, a: &AnimeExport, index: Option<&CatalogIndex>) -> Result<bool> {
        let mut anilist_id = a.anilist_id;
        let mut rows = match anilist_id {
            Some(id) => self.series_ids("SELECT id FROM series WHERE anilist_id=?1", &id)?,
            None => self.series_ids("SELECT id FROM series WHERE title=?1 COLLATE NOCASE", &a.title)?,
        };
        if rows.is_empty() {
            if anilist_id.is_none() {
                anilist_id = index.and_then(|i| i.lookup(&[&a.title]));
            }
            let Some(id) = anilist_id else { return Ok(false) };
            let sid = self.upsert_series(
                source_id,
                &Series {
                    id: 0,
                    slug: format!("anilist-{id}"),
                    title: a.title.clone(),
                    url: format!("https://anilist.co/anime/{id}"),
                    cover_url: None,
                    is_airing: false,
                    followed: false,
                    next_episode_at: None,
                    site_episode_count: None,
                    next_episode_estimated: false,
                },
            )?;
            self.set_anilist_id(sid, id)?;
            self.conn.execute(
                "UPDATE series SET kind=(SELECT format FROM anilist_catalog WHERE id=?2) WHERE id=?1 AND kind IS NULL",
                [sid, id],
            )?;
            rows = vec![sid];
        }

        // The file can say any number.
        let seen = (a.highest_seen_episode.floor() as i64).min(MAX_READ);
        let dates = dates_of(a);
        let status = a.watch_status.as_deref().filter(|s| WATCH_STATUSES.contains(s));
        let backlog = a.backlog_status.as_deref().filter(|s| matches!(*s, "want" | "discarded"));
        let (kept, followed_here) = self.state_here(&rows, status)?;
        for sid in rows {
            if a.followed && (!kept || followed_here) {
                self.conn.execute("UPDATE series SET followed=1, follow_declined_at=NULL WHERE id=?1", [sid])?;
            }
            if a.watched_externally && !kept {
                self.set_watched_externally(sid, true)?;
            }
            if kept {
                // The shelf it is on here is the user's.
            } else if a.followed || a.watched_externally {
                self.set_backlog_status(sid, None)?;
            } else if backlog.is_some() {
                self.conn.execute(
                    "UPDATE series SET backlog_status=?2 WHERE id=?1 AND followed=0
                        AND COALESCE(watched_externally, 0)=0 AND backlog_status IS NULL",
                    params![sid, backlog],
                )?;
            }
            self.conn.execute(
                "UPDATE series SET watch_status=COALESCE(watch_status, ?2),
                    user_score=COALESCE(user_score, ?3), user_note=COALESCE(user_note, ?4)
                 WHERE id=?1",
                params![sid, status.filter(|_| !kept), score_of(a.user_score), note_of(&a.user_note)],
            )?;
            if seen > 0 {
                self.conn.execute(
                    "UPDATE series SET carried_seen_number=MAX(COALESCE(carried_seen_number, 0), ?2) WHERE id=?1",
                    params![sid, seen],
                )?;
                self.apply_carried_seen(sid)?;
                self.carry_watch_dates(sid, &dates)?;
            }
        }
        Ok(true)
    }

    /// Whether the user already gave the show a state here, which the file must not change, and
    /// whether they follow it. A plan to watch it still gives way to having started it, not to
    /// having left it.
    fn state_here(&self, rows: &[i64], status: Option<&str>) -> Result<(bool, bool)> {
        let left = matches!(status, Some("paused" | "dropped"));
        let (mut kept, mut followed_here) = (false, false);
        for sid in rows {
            let (followed, classified, want): (bool, bool, bool) = self.conn.query_row(
                "SELECT followed=1, watch_status IS NOT NULL OR COALESCE(watched_externally, 0)=1,
                    COALESCE(backlog_status, '')='want' FROM series WHERE id=?1",
                [sid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            followed_here |= followed;
            kept |= followed || classified || (want && left);
        }
        Ok((kept, followed_here))
    }

    fn import_manga(&self, m: &MangaExport) -> Result<()> {
        let existing: Option<(i64, bool)> = self
            .conn
            .query_row("SELECT id, followed FROM manga WHERE anilist_id=?1", [m.anilist_id], |r| {
                Ok((r.get(0)?, r.get::<_, i64>(1)? != 0))
            })
            .optional()?;
        let (id, followed_here) = match existing {
            Some(found) => found,
            None => {
                let new = NewManga {
                    anilist_id: m.anilist_id,
                    title: m.title.clone(),
                    title_native: None,
                    cover_url: None,
                    country: None,
                    status: None,
                };
                (self.upsert_manga(&new)?, false)
            }
        };
        if m.followed && !followed_here {
            self.set_manga_followed(id, true)?;
            // The reading state of a title already followed here is the user's; keep it.
            if READING_STATUSES.contains(&m.reading_status.as_str()) {
                self.set_manga_status(id, &m.reading_status)?;
            }
        }
        self.set_manga_details(id, &m.genres, m.format.as_deref())?;
        self.conn.execute(
            "UPDATE manga SET novel_read=MAX(novel_read, ?2), novel_unit=COALESCE(novel_unit, ?3),
                novel_volumes=COALESCE(novel_volumes, ?4), novel_chapters=COALESCE(novel_chapters, ?5),
                user_score=COALESCE(user_score, ?6), user_note=COALESCE(user_note, ?7)
             WHERE id=?1",
            params![
                id,
                m.novel_read.unwrap_or(0).clamp(0, MAX_READ),
                m.novel_unit.as_deref().filter(|u| matches!(*u, "volume" | "chapter")),
                m.novel_volumes.map(|n| n.clamp(0, MAX_READ)),
                m.novel_chapters.map(|n| n.clamp(0, MAX_READ)),
                score_of(m.user_score),
                note_of(&m.user_note),
            ],
        )?;
        if m.highest_chapter_read > 0.0 {
            // `backfill`: it was not read today, so statistics must not count it.
            let highest = m.highest_chapter_read.min(MAX_READ as f64);
            self.set_manga_read_cascade_via(id, &highest.to_string(), true, "backfill")?;
        }
        self.import_manga_dates(id, m)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_support::*;
    use crate::library_export::{parse_json, render_json};

    fn site(db: &Db) -> i64 {
        db.upsert_source("A", "https://a.test", "animeflv").unwrap()
    }

    fn one(db: &Db, sql: &str) -> i64 {
        db.conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn episodes(db: &Db, sid: i64, total: i64) {
        insert_eps_seen_up_to(db, sid, total, 0);
    }

    /// The one date that comes from the episodes themselves, which a fresh install does not have.
    fn undated(mut lib: LibraryExport) -> LibraryExport {
        lib.anime.iter_mut().for_each(|a| a.last_seen_at = None);
        lib
    }

    /// Show 77 with three episodes, seen on three days; the first one from Pending.
    fn old_pc() -> Db {
        let db = Db::open(":memory:").unwrap();
        let src = site(&db);
        let sid = db.upsert_series(src, &mk_airing("x", "Show X", None)).unwrap();
        db.set_anilist_id(sid, 77).unwrap();
        db.set_followed(sid, true).unwrap();
        insert_eps_seen_up_to(&db, sid, 5, 3);
        for (number, at) in [("1", "2026-03-01 20:00:00"), ("2", "2026-03-04 20:00:00"), ("3", "2026-03-09 20:00:00")] {
            db.conn.execute("UPDATE episodes SET seen_at=?2 WHERE number=?1", [number, at]).unwrap();
        }
        db.conn.execute("UPDATE episodes SET pending_seen_at=seen_at WHERE number='1'", []).unwrap();
        db
    }

    fn file_of(db: &Db) -> LibraryExport {
        parse_json(&render_json(&db.export_library().unwrap(), "t").unwrap().0).unwrap()
    }

    fn days(db: &Db) -> Vec<(String, i64)> {
        let year = db.get_yearly_activity(2026).unwrap();
        year.days.into_iter().filter(|d| d.count > 0).map(|d| (d.day, d.count)).collect()
    }

    fn one_each(days: [&str; 3]) -> Vec<(String, i64)> {
        days.map(|d| (d.to_string(), 1)).into()
    }

    #[test]
    fn the_days_travel_even_before_the_episodes_are_known() {
        let expected = one_each(["2026-03-01", "2026-03-04", "2026-03-09"]);
        let old = old_pc();
        assert_eq!(days(&old), expected);

        let new = Db::open(":memory:").unwrap();
        let src = site(&new);
        new.import_library(src, &file_of(&old)).unwrap();
        assert_eq!(days(&new), expected, "no episode yet");
        assert_eq!(new.get_watch_insights().unwrap().marks_tracked_since.as_deref(), Some("2026-03-01"));
        assert_eq!(new.get_hourly_distribution().unwrap().iter().map(|h| h.count).sum::<i64>(), 1);
        assert_eq!(file_of(&new).anime[0].watched_on, file_of(&old).anime[0].watched_on, "and on to a third one");

        // The site is read: the placeholder becomes a real row and gets its episodes.
        let placeholder = one(&new, "SELECT id FROM series WHERE slug='anilist-77'");
        let real = new.upsert_series(src, &mk_airing("real", "Another Name", None)).unwrap();
        new.merge_series_into(real, placeholder).unwrap();
        episodes(&new, real, 5);
        new.apply_carried_seen(real).unwrap();
        assert_eq!(days(&new), expected);
        assert_eq!(one(&new, "SELECT COUNT(*) FROM carried_dates"), 0);
        assert_eq!(one(&new, "SELECT COUNT(*) FROM episodes WHERE pending_seen_at=seen_at"), 1);

        // And back: the old computer learns what was seen on the new one.
        new.set_seen_cascade(real, "4", true).unwrap();
        new.conn.execute("UPDATE episodes SET seen_at='2026-04-01 20:00:00' WHERE number='4'", []).unwrap();
        old.import_library(one(&old, "SELECT id FROM sources"), &file_of(&new)).unwrap();
        assert_eq!(days(&old).last().unwrap(), &("2026-04-01".to_string(), 1));
        assert_eq!(days(&old).len(), 4);
    }

    #[test]
    fn a_later_file_repairs_the_dates_an_earlier_import_made_up() {
        let new = Db::open(":memory:").unwrap();
        let src = site(&new);
        let sid = new.upsert_series(src, &mk_airing("x", "Show X", None)).unwrap();
        new.set_anilist_id(sid, 77).unwrap();
        insert_eps_seen_up_to(&new, sid, 5, 3);
        new.conn.execute("UPDATE episodes SET seen_at='2026-12-21 15:03:00' WHERE seen=1", []).unwrap();
        new.import_library(src, &file_of(&old_pc())).unwrap();
        assert_eq!(days(&new), one_each(["2026-03-01", "2026-03-04", "2026-03-09"]));
    }

    #[test]
    fn progress_without_dates_is_not_dated_today() {
        let mut file = file_of(&old_pc());
        file.anime[0].watched_on.clear();
        let new = Db::open(":memory:").unwrap();
        let src = site(&new);
        let sid = new.upsert_series(src, &mk_airing("x", "Show X", None)).unwrap();
        new.set_anilist_id(sid, 77).unwrap();
        episodes(&new, sid, 5);
        new.import_library(src, &file).unwrap();
        assert_eq!(one(&new, "SELECT COUNT(*) FROM episodes WHERE seen=1"), 3);
        assert_eq!(days(&new), [("2026-03-09".to_string(), 1)], "only the last one, which an old file does say");
    }

    #[test]
    fn unmarking_forgets_the_dates_and_nonsense_is_ignored() {
        let new = Db::open(":memory:").unwrap();
        let src = site(&new);
        let mut file = file_of(&old_pc());
        file.anime[0].watched_on.insert("2".into(), WatchMark { at: "soon".into(), live: false });
        file.anime[0].watched_on.insert("3".into(), WatchMark { at: "2099-01-01 00:00:00".into(), live: false });
        new.import_library(src, &file).unwrap();
        assert_eq!(one(&new, "SELECT COUNT(*) FROM carried_dates"), 1);
        let sid = one(&new, "SELECT id FROM series");
        new.set_seen_cascade(sid, "1", false).unwrap();
        assert_eq!(one(&new, "SELECT COUNT(*) FROM carried_dates"), 0);
    }

    #[test]
    fn chapters_and_novel_steps_keep_their_days() {
        let old = Db::open(":memory:").unwrap();
        site(&old);
        let new_manga = |anilist_id: i64| NewManga {
            anilist_id,
            title: format!("T{anilist_id}"),
            title_native: None,
            cover_url: None,
            country: None,
            status: None,
        };
        let id = old.upsert_manga(&new_manga(5)).unwrap();
        old.set_manga_followed(id, true).unwrap();
        old.set_manga_read_cascade(id, "1", true).unwrap();
        old.set_manga_read_cascade(id, "2", true).unwrap();
        old.conn.execute("UPDATE manga_progress SET read_at='2026-05-0'||number||' 10:00:00'", []).unwrap();
        old.conn
            .execute("INSERT INTO manga_novel_log (manga_id, at, delta) VALUES (?1, '2026-05-03 10:00:00', 2)", [id])
            .unwrap();
        let file = file_of(&old);
        let new = Db::open(":memory:").unwrap();
        let src = site(&new);
        for _ in 0..2 {
            new.import_library(src, &file).unwrap();
        }
        let read = "SELECT COUNT(*) FROM manga_progress WHERE via='user' AND read_at LIKE '2026-05-0%'";
        assert_eq!(one(&new, read), 2);
        assert_eq!(one(&new, "SELECT SUM(delta) FROM manga_novel_log"), 2, "a second import adds nothing");
        assert_eq!(file_of(&new).manga, file.manga);
    }

    #[test]
    fn absurd_numbers_in_a_file_are_bounded() {
        let db = Db::open(":memory:").unwrap();
        let src = site(&db);
        let mut file = file_of(&old_pc());
        file.anime[0].highest_seen_episode = 1e300;
        file.manga = vec![serde_json::from_value(serde_json::json!({
            "anilist_id": 9, "title": "N", "highest_chapter_read": 1e300, "novel_read": i64::MAX,
            "novel_chapters": i64::MAX, "read_on": {"1e300": {"at": "2026-05-01 10:00:00", "live": true}}, "followed": true, "reading_status": "reading", "genres": [],
            "novel_log": [{"at": "2026-05-01 10:00:00", "delta": i64::MAX}, {"at": "2026-05-02 10:00:00", "delta": i64::MAX}]
        }))
        .unwrap()];
        db.import_library(src, &file).unwrap();
        assert_eq!(one(&db, "SELECT SUM(delta) FROM manga_novel_log"), 2 * MAX_READ);
        assert_eq!(one(&db, "SELECT MAX(novel_read, novel_chapters) FROM manga"), MAX_READ);
        assert_eq!(one(&db, "SELECT MAX(carried_seen_number) FROM series"), MAX_READ);
        assert_eq!(one(&db, "SELECT CAST(MAX(CAST(number AS REAL)) AS INTEGER) FROM manga_progress"), MAX_READ);
    }

    fn other_pc() -> LibraryExport {
        let db = Db::open(":memory:").unwrap();
        let src = site(&db);
        let watching = db.upsert_series(src, &mk_airing("x", "Show X", None)).unwrap();
        db.set_anilist_id(watching, 77).unwrap();
        db.set_followed(watching, true).unwrap();
        insert_eps_seen_up_to(&db, watching, 5, 3);
        db.conn.execute("UPDATE series SET user_score=8.5, user_note='good' WHERE id=?1", [watching]).unwrap();
        let wanted = db.upsert_series(src, &mk_airing("w", "Wanted", None)).unwrap();
        db.set_anilist_id(wanted, 88).unwrap();
        db.set_backlog_status(wanted, Some("want")).unwrap();
        let id = db
            .upsert_manga(&NewManga {
                anilist_id: 5,
                title: "Berserk".into(),
                title_native: None,
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap();
        db.set_manga_followed(id, true).unwrap();
        db.set_manga_status(id, "paused").unwrap();
        db.set_manga_read_cascade(id, "7.5", true).unwrap();
        let json = render_json(&db.export_library().unwrap(), "t").unwrap().0;
        parse_json(&json).unwrap()
    }

    #[test]
    fn a_fresh_install_gets_the_whole_library_back_and_exports_it_again() {
        let lib = other_pc();
        let db = Db::open(":memory:").unwrap();
        let src = site(&db);
        let report = db.import_library(src, &lib).unwrap();
        assert_eq!(report, ImportReport { anime: 2, manga: 1, ..Default::default() });
        assert_eq!(undated(db.export_library().unwrap()), undated(lib.clone()));
        db.import_library(src, &lib).unwrap();
        assert_eq!(undated(db.export_library().unwrap()), undated(lib), "importing twice changes nothing");
    }

    #[test]
    fn progress_lands_when_the_episodes_arrive_even_after_a_merge() {
        let db = Db::open(":memory:").unwrap();
        let src = site(&db);
        db.import_library(src, &other_pc()).unwrap();
        let placeholder = one(&db, "SELECT id FROM series WHERE slug='anilist-77'");
        let real = db.upsert_series(src, &mk_airing("real", "Another Name", None)).unwrap();
        db.merge_series_into(real, placeholder).unwrap();
        db.apply_carried_seen(real).unwrap();
        episodes(&db, real, 5);
        db.apply_carried_seen(real).unwrap();
        assert_eq!(one(&db, "SELECT COUNT(*) FROM episodes WHERE seen=1"), 3);
    }

    #[test]
    fn it_marks_existing_episodes_and_never_takes_anything_away() {
        let db = Db::open(":memory:").unwrap();
        let src = site(&db);
        let sid = db.upsert_series(src, &mk_airing("x", "Show X", None)).unwrap();
        db.set_anilist_id(sid, 77).unwrap();
        insert_eps_seen_up_to(&db, sid, 5, 4);
        db.conn.execute("UPDATE series SET user_score=3 WHERE id=?1", [sid]).unwrap();
        db.import_library(src, &other_pc()).unwrap();
        assert_eq!(one(&db, "SELECT COUNT(*) FROM episodes WHERE seen=1"), 4);
        assert_eq!(one(&db, "SELECT followed FROM series WHERE anilist_id=77"), 1);
        assert_eq!(one(&db, "SELECT CAST(user_score AS INTEGER) FROM series WHERE anilist_id=77"), 3);
    }

    #[test]
    fn a_state_given_here_is_not_changed_by_an_older_list() {
        use crate::list_import::{ListEntry, ListState};
        let db = Db::open(":memory:").unwrap();
        let src = site(&db);
        let show = |id: i64| {
            let sid = db.upsert_series(src, &mk_airing(&format!("s{id}"), &format!("Show {id}"), None)).unwrap();
            db.set_anilist_id(sid, id).unwrap();
            sid
        };
        for id in [1, 2, 7] {
            db.set_followed(show(id), true).unwrap();
        }
        db.set_watched_externally(show(3), true).unwrap();
        for id in [4, 5, 6] {
            db.set_backlog_status(show(id), Some("want")).unwrap();
        }
        let states = [
            (1, ListState::Dropped),
            (2, ListState::Completed),
            (3, ListState::Watching),
            (4, ListState::Dropped),
            (5, ListState::Watching),
            (6, ListState::Completed),
            (7, ListState::Watching),
        ];
        let anime = states.map(|(id, state)| {
            let entry = ListEntry {
                anilist_id: Some(id),
                mal_id: None,
                title: format!("Show {id}"),
                state,
                progress: 2,
                score: 9.0,
                total: Some(12),
            };
            entry.into_export()
        });
        db.import_library(src, &LibraryExport { anime: anime.into(), manga: Vec::new() }).unwrap();
        let sql = format!("SELECT {} FROM series s WHERE s.anilist_id=?1", crate::db::watch_state::EFFECTIVE_STATUS_SQL);
        let of = |id: i64| db.conn.query_row(&sql, [id], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!([1, 2, 3, 4].map(of), ["watching", "watching", "completed", "planned"], "kept");
        assert_eq!([5, 6, 7].map(of), ["watching", "completed", "watching"], "a plan gives way to having seen it");
        assert_eq!(one(&db, "SELECT followed FROM series WHERE anilist_id=3"), 0);
        assert_eq!(one(&db, "SELECT COUNT(*) FROM series WHERE user_score=9"), 7, "what is missing is still filled in");
    }

    #[test]
    fn rejects_other_files_and_counts_unknown_titles() {
        assert!(parse_json("{}").is_err());
        assert!(parse_json("nope").is_err());
        let mut lib = other_pc();
        lib.anime[0].anilist_id = None;
        lib.anime[0].title = "Nobody Knows This".into();
        let db = Db::open(":memory:").unwrap();
        let report = db.import_library(site(&db), &lib).unwrap();
        assert_eq!((report.anime, report.skipped), (1, 1));
        assert_eq!(report.skipped_titles, ["Nobody Knows This"]);
    }

    #[test]
    fn a_list_from_another_site_lands_in_the_right_shelves() {
        use crate::list_import::{ListEntry, ListState};
        let db = Db::open(":memory:").unwrap();
        let src = site(&db);
        let entry = |id: i64, state: ListState, progress: i64| ListEntry {
            anilist_id: Some(id),
            mal_id: None,
            title: format!("Show {id}"),
            state,
            progress,
            score: 0.0,
            total: Some(12),
        };
        let anime = [
            entry(1, ListState::Completed, 12),
            entry(2, ListState::Watching, 4),
            entry(3, ListState::Planned, 0),
            entry(4, ListState::Paused, 9),
            entry(5, ListState::Dropped, 1),
        ];
        let anime = anime.into_iter().map(ListEntry::into_export).collect();
        let report = db.import_library(src, &LibraryExport { anime, manga: Vec::new() }).unwrap();
        assert_eq!((report.anime, report.skipped), (5, 0));
        let mine = db.starter_mine().unwrap();
        let of = |id: i64| mine[&id].as_str();
        assert_eq!([of(1), of(2), of(3), of(4)], ["seen", "following", "want", "following"]);
        let to_look_up: Vec<_> =
            db.library_entries_missing_on_site(src).unwrap().into_iter().filter_map(|e| e.anilist_id).collect();
        assert!(!to_look_up.contains(&1) && to_look_up.contains(&2), "only what is followed is searched on the site");
        assert_eq!(db.shelved_anilist_ids().unwrap(), [4, 5].into());
        assert_eq!(db.not_in_catalog(&[1, 2]).unwrap(), [1, 2]);
    }
}
