//! Merge a library export (`library_export`) into this database. Only ever adds: it never
//! unfollows, unmarks or overwrites a value the user already has here.
//!
//! The file holds no episodes. A show without a row gets an `anilist-N` placeholder on the
//! active site, and its progress waits in `carried_seen_number` until the episode list exists.

use super::manga::{NewManga, READING_STATUSES};
use super::scores::{normalize_note, validate_score};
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

impl Db {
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
            rows = vec![sid];
        }

        let seen = a.highest_seen_episode.floor() as i64;
        let status = a.watch_status.as_deref().filter(|s| WATCH_STATUSES.contains(s));
        let backlog = a.backlog_status.as_deref().filter(|s| matches!(*s, "want" | "discarded"));
        for sid in rows {
            if a.followed {
                self.conn.execute("UPDATE series SET followed=1, follow_declined_at=NULL WHERE id=?1", [sid])?;
            }
            if a.watched_externally {
                self.set_watched_externally(sid, true)?;
            }
            if a.followed || a.watched_externally {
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
                params![sid, status, score_of(a.user_score), note_of(&a.user_note)],
            )?;
            if seen > 0 {
                self.conn.execute(
                    "UPDATE series SET carried_seen_number=MAX(COALESCE(carried_seen_number, 0), ?2) WHERE id=?1",
                    params![sid, seen],
                )?;
                self.apply_carried_seen(sid)?;
            }
        }
        Ok(true)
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
                m.novel_read.unwrap_or(0).max(0),
                m.novel_unit.as_deref().filter(|u| matches!(*u, "volume" | "chapter")),
                m.novel_volumes,
                m.novel_chapters,
                score_of(m.user_score),
                note_of(&m.user_note),
            ],
        )?;
        if m.highest_chapter_read > 0.0 {
            // `backfill`: it was not read today, so statistics must not count it.
            self.set_manga_read_cascade_via(id, &m.highest_chapter_read.to_string(), true, "backfill")?;
        }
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

    /// Watch dates cannot travel: the file has no episodes to hang them on.
    fn undated(mut lib: LibraryExport) -> LibraryExport {
        lib.anime.iter_mut().for_each(|a| a.last_seen_at = None);
        lib.manga.iter_mut().for_each(|m| m.last_read_at = None);
        lib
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
}
