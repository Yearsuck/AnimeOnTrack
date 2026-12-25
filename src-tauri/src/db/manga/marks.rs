//! What a title had read before a mark, so that one Undo puts all of it back.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use rusqlite::params;

use crate::db::Db;

#[derive(Debug, Clone, PartialEq)]
struct Mark {
    read_at: Option<String>,
    via: Option<String>,
    last_page: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MangaMarks {
    pub manga_id: i64,
    rows: BTreeMap<String, Mark>,
}

impl MangaMarks {
    fn read(&self) -> BTreeSet<&str> {
        self.rows.iter().filter(|(_, m)| m.read_at.is_some()).map(|(n, _)| n.as_str()).collect()
    }
}

impl Db {
    pub fn manga_marks(&self, manga_id: i64) -> Result<MangaMarks> {
        let rows = self
            .conn
            .prepare("SELECT number, read_at, via, last_page FROM manga_progress WHERE manga_id=?1")?
            .query_map([manga_id], |r| {
                Ok((r.get(0)?, Mark { read_at: r.get(1)?, via: r.get(2)?, last_page: r.get(3)? }))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(MangaMarks { manga_id, rows })
    }

    /// How many chapters of the lists in `languages` went from unread to read or back.
    pub fn manga_chapters_changed(&self, before: &MangaMarks, languages: &[String]) -> Result<usize> {
        let after = self.manga_marks(before.manga_id)?;
        let rows = self.chapter_rows(before.manga_id)?;
        let shown: BTreeSet<String> =
            super::shown_numbers(&rows, None, languages).into_iter().map(|(n, _)| n).collect();
        Ok(before.read().symmetric_difference(&after.read()).filter(|n| shown.contains(**n)).count())
    }

    /// Whether the read marks are still as `marks` found them. A page saved since does not count,
    /// nor a chapter that a site brought since and was filled in as read (`read_up_to_watermark`).
    pub fn manga_marks_stand(&self, marks: &MangaMarks) -> Result<bool> {
        let now = self.manga_marks(marks.manga_id)?;
        let was = marks.read();
        let same = |n: &str| {
            let of = |m: &MangaMarks| m.rows.get(n).map(|mark| (mark.read_at.clone(), mark.via.clone()));
            of(&now) == of(marks)
        };
        let filled_in = |n: &str| now.rows[n].via.as_deref() == Some("backfill");
        Ok(was.iter().all(|n| same(n)) && now.read().iter().all(|n| was.contains(n) || filled_in(n)))
    }

    /// Every read mark back as `manga_marks` found it, date and origin included. A page saved
    /// since then stays, and a chapter that arrived since is read if it is below the last one read.
    pub fn restore_manga_marks(&self, marks: &MangaMarks) -> Result<()> {
        let id = marks.manga_id;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE manga_progress SET read_at=NULL, via=NULL WHERE manga_id=?1", [id])?;
        for (number, m) in &marks.rows {
            tx.execute(
                "INSERT INTO manga_progress (manga_id, number, read_at, via, last_page) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(manga_id, number) DO UPDATE SET read_at=excluded.read_at, via=excluded.via,
                    last_page=COALESCE(last_page, excluded.last_page)",
                params![id, number, m.read_at, m.via, m.last_page],
            )?;
        }
        tx.execute("DELETE FROM manga_progress WHERE manga_id=?1 AND read_at IS NULL AND last_page IS NULL", [id])?;
        self.read_up_to_watermark(id)?;
        tx.commit()?;
        Ok(())
    }
}
