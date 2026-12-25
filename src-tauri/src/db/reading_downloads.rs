//! Chapters of manga and light novels kept on disk to read offline. One row per chapter
//! number; the files live in `manga_downloads` / `novel_downloads` (see `reading_files.rs`).

use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use super::manga::Chapter;
use super::Db;

/// `language` is the list the number belongs to: every language of a novel numbers its chapters
/// its own way. It is '' for manga, whose numbers mean the same everywhere.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReadingDownload {
    pub manga_id: i64,
    pub number: String,
    pub language: String,
    /// `queued` | `downloaded` | `failed`
    pub status: String,
    /// The copy on disk. In a queued row, the site and language the user prefers ("mangadex:es").
    pub source: Option<String>,
    pub source_chapter_id: Option<String>,
    pub copy_language: Option<String>,
    pub bytes: i64,
    pub error: Option<String>,
}

const COLUMNS: &str = "manga_id, number, language, status, source, source_chapter_id, copy_language, bytes, error";

fn from_row(r: &rusqlite::Row) -> rusqlite::Result<ReadingDownload> {
    Ok(ReadingDownload {
        manga_id: r.get(0)?,
        number: r.get(1)?,
        language: r.get(2)?,
        status: r.get(3)?,
        source: r.get(4)?,
        source_chapter_id: r.get(5)?,
        copy_language: r.get(6)?,
        bytes: r.get(7)?,
        error: r.get(8)?,
    })
}

impl Db {
    pub(super) fn create_reading_downloads(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS reading_downloads (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
                number TEXT NOT NULL,
                language TEXT NOT NULL DEFAULT '',
                status TEXT NOT NULL,
                source TEXT,
                source_chapter_id TEXT,
                copy_language TEXT,
                bytes INTEGER NOT NULL DEFAULT 0,
                error TEXT,
                UNIQUE (manga_id, number, language)
            );",
        )?;
        Ok(())
    }

    /// Put a chapter in the queue. False when it is already there or on disk; a failed one
    /// goes to the end of the queue.
    pub fn queue_reading_download(
        &self,
        manga_id: i64,
        number: &str,
        language: &str,
        preferred: Option<&str>,
    ) -> Result<bool> {
        self.conn.execute(
            "DELETE FROM reading_downloads WHERE manga_id=?1 AND number=?2 AND language=?3 AND status='failed'",
            params![manga_id, number, language],
        )?;
        let added = self.conn.execute(
            "INSERT OR IGNORE INTO reading_downloads (manga_id, number, language, status, source)
             VALUES (?1, ?2, ?3, 'queued', ?4)",
            params![manga_id, number, language, preferred],
        )?;
        Ok(added > 0)
    }

    /// Put a removed row back as it was, unless the chapter was asked for again.
    pub fn restore_reading_download(&self, row: &ReadingDownload) -> Result<()> {
        self.conn.execute(
            &format!("INSERT OR IGNORE INTO reading_downloads ({COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"),
            params![
                row.manga_id,
                row.number,
                row.language,
                row.status,
                row.source,
                row.source_chapter_id,
                row.copy_language,
                row.bytes,
                row.error
            ],
        )?;
        Ok(())
    }

    /// Every row, or those of one title, in the order they were asked for.
    pub fn reading_downloads(&self, manga_id: Option<i64>) -> Result<Vec<ReadingDownload>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM reading_downloads WHERE ?1 IS NULL OR manga_id=?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map([manga_id], from_row)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Point out the copies on disk among `chapters`, adding those their source no longer lists.
    pub fn add_downloaded_chapters(&self, manga_id: i64, chapters: &mut Vec<Chapter>) -> Result<()> {
        for row in self.reading_downloads(Some(manga_id))? {
            let (Some(source), Some(id)) = (row.source, row.source_chapter_id) else { continue };
            if row.status != "downloaded" || !row.language.is_empty() {
                continue;
            }
            match chapters.iter_mut().find(|c| c.source == source && c.source_chapter_id == id) {
                Some(chapter) => chapter.downloaded = true,
                None => chapters.push(Chapter {
                    number: row.number,
                    language: row.copy_language.unwrap_or_default(),
                    source,
                    source_chapter_id: id,
                    group_name: None,
                    external_url: None,
                    published_at: None,
                    downloaded: true,
                    extra: false,
                }),
            }
        }
        Ok(())
    }

    pub fn reading_download(&self, manga_id: i64, number: &str, language: &str) -> Result<Option<ReadingDownload>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM reading_downloads WHERE manga_id=?1 AND number=?2 AND language=?3"
        );
        Ok(self.conn.query_row(&sql, params![manga_id, number, language], from_row).optional()?)
    }

    /// False when the row is gone: cancelled meanwhile.
    pub fn finish_reading_download(&self, row: &ReadingDownload) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE reading_downloads SET status=?4, source=?5, source_chapter_id=?6, copy_language=?7, bytes=?8, error=?9
             WHERE manga_id=?1 AND number=?2 AND language=?3",
            params![
                row.manga_id,
                row.number,
                row.language,
                row.status,
                row.source,
                row.source_chapter_id,
                row.copy_language,
                row.bytes,
                row.error
            ],
        )?;
        Ok(changed > 0)
    }

    /// Fail what a title still has in the queue: its sources stopped answering.
    pub fn fail_queued_reading(&self, manga_id: i64, error: &str) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE reading_downloads SET status='failed', error=?2 WHERE manga_id=?1 AND status='queued'",
            params![manga_id, error],
        )?)
    }

    pub fn remove_reading_download(&self, manga_id: i64, number: &str, language: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM reading_downloads WHERE manga_id=?1 AND number=?2 AND language=?3",
            params![manga_id, number, language],
        )?;
        Ok(())
    }

    /// The rows of a title whose chapter is not read yet, by the marks of its kind.
    pub fn unread_reading_downloads(&self, manga_id: i64) -> Result<Vec<ReadingDownload>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM reading_downloads d WHERE manga_id=?1 AND NOT EXISTS (
                SELECT 1 FROM manga_progress p
                WHERE d.language='' AND p.manga_id=d.manga_id AND p.number=d.number AND p.read_at IS NOT NULL
             ) AND NOT EXISTS (
                SELECT 1 FROM novel_chapter_read n
                WHERE d.language<>'' AND n.manga_id=d.manga_id AND n.number=d.number
             ) ORDER BY id"
        ))?;
        let rows = stmt.query_map([manga_id], from_row)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::manga::NewManga;

    fn db_with_title() -> (Db, i64) {
        let db = Db::open(":memory:").unwrap();
        let id = db
            .upsert_manga(&NewManga {
                anilist_id: 1,
                title: "A".into(),
                title_native: None,
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap();
        (db, id)
    }

    #[test]
    fn a_chapter_is_queued_once_and_a_failed_one_again_at_the_end() {
        let (db, id) = db_with_title();
        assert!(db.queue_reading_download(id, "1", "", Some("mangadex:es")).unwrap());
        assert!(!db.queue_reading_download(id, "1", "", None).unwrap());
        assert!(db.queue_reading_download(id, "2", "", None).unwrap());
        assert!(db.queue_reading_download(id, "1", "en", None).unwrap(), "another list of a novel");
        let mut first = db.reading_download(id, "1", "").unwrap().unwrap();
        assert_eq!((first.status.as_str(), first.source.as_deref()), ("queued", Some("mangadex:es")));
        first.status = "failed".into();
        first.error = Some("HTTP 500".into());
        assert!(db.finish_reading_download(&first).unwrap());
        assert!(db.queue_reading_download(id, "1", "", None).unwrap());
        let order: Vec<_> = db.reading_downloads(Some(id)).unwrap().into_iter().map(|d| (d.number, d.language)).collect();
        assert_eq!(order, [("2".into(), "".into()), ("1".into(), "en".into()), ("1".into(), String::new())]);
        assert!(db.reading_downloads(Some(id + 1)).unwrap().is_empty());
        assert_eq!(db.reading_downloads(None).unwrap().len(), 3);
    }

    #[test]
    fn a_cancelled_row_cannot_be_finished_and_a_dead_title_leaves_the_queue() {
        let (db, id) = db_with_title();
        db.queue_reading_download(id, "1", "", None).unwrap();
        let row = db.reading_download(id, "1", "").unwrap().unwrap();
        db.remove_reading_download(id, "1", "").unwrap();
        assert!(!db.finish_reading_download(&ReadingDownload { status: "downloaded".into(), ..row }).unwrap());
        db.queue_reading_download(id, "2", "", None).unwrap();
        db.queue_reading_download(id, "3", "", None).unwrap();
        assert_eq!(db.fail_queued_reading(id, "down").unwrap(), 2);
        assert!(db.reading_downloads(None).unwrap().iter().all(|d| d.status == "failed"));
    }

    #[test]
    fn unread_downloads_follow_the_marks_of_each_kind() {
        let (db, id) = db_with_title();
        for (number, language) in [("1", ""), ("2", ""), ("1", "es"), ("2", "es")] {
            db.queue_reading_download(id, number, language, None).unwrap();
        }
        db.set_manga_read_cascade(id, "1", true).unwrap();
        db.conn.execute("INSERT INTO novel_chapter_read (manga_id, number) VALUES (?1, '2')", [id]).unwrap();
        let left: Vec<_> =
            db.unread_reading_downloads(id).unwrap().into_iter().map(|d| (d.number, d.language)).collect();
        assert_eq!(left, [("2".to_string(), String::new()), ("1".to_string(), "es".to_string())]);
    }
}
