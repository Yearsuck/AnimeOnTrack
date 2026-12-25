//! Followed manga, their chapters and what has been read.
//!
//! Reading is recorded by chapter **number**, not by chapter row: one chapter
//! arrives once per language and scanlation group. As with episodes, reading is
//! gap-free, so what is pending is everything above the highest number read —
//! which also holds for chapters that are only fetched later.

// Wired to commands in the next change.
#![allow(dead_code)]

use super::{parse_ep_number, Db};
use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::{BTreeSet, HashSet};

#[derive(Debug, Clone)]
pub struct NewManga {
    pub anilist_id: i64,
    pub title: String,
    pub title_native: Option<String>,
    pub cover_url: Option<String>,
    pub country: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Manga {
    pub id: i64,
    pub anilist_id: i64,
    pub mangadex_id: Option<String>,
    pub title: String,
    pub title_native: Option<String>,
    pub cover_url: Option<String>,
    pub country: Option<String>,
    pub status: Option<String>,
    pub followed: bool,
    pub last_checked_at: Option<i64>,
    pub last_fetch_failed_at: Option<i64>,
    pub reading_status: String,
    pub genres: Vec<String>,
    pub format: Option<String>,
    /// The user's own score (0-10, half steps) and note.
    pub user_score: Option<f64>,
    pub user_note: Option<String>,
}

pub const READING_STATUSES: [&str; 5] = ["reading", "planned", "completed", "paused", "dropped"];

#[derive(Debug, Clone, Serialize)]
pub struct MangaLibraryItem {
    pub manga: Manga,
    pub read_count: i64,
    pub total: i64,
    pub unread: i64,
    pub last_read_at: Option<String>,
    pub next_number: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewChapter {
    pub number: String,
    pub language: String,
    pub source: String,
    pub source_chapter_id: String,
    pub group_name: Option<String>,
    pub external_url: Option<String>,
    pub published_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Chapter {
    pub number: String,
    pub language: String,
    pub source: String,
    pub source_chapter_id: String,
    pub group_name: Option<String>,
    pub external_url: Option<String>,
    pub published_at: Option<i64>,
    /// This copy is on disk.
    pub downloaded: bool,
    /// Past the end of a finished title on one site only: listed, never pending.
    pub extra: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingManga {
    pub manga: Manga,
    pub next_number: String,
    /// Every unread chapter number, lowest first (`next_number` is the first).
    pub numbers: Vec<String>,
    pub unread: i64,
    pub read_count: i64,
    pub total: i64,
}

const MANGA_COLUMNS: &str = "id, anilist_id, mangadex_id, title, title_native, cover_url, country, status,
    followed, last_checked_at, last_fetch_failed_at, reading_status, genres, format,
    user_score, user_note";

fn manga_from_row(r: &rusqlite::Row) -> rusqlite::Result<Manga> {
    Ok(Manga {
        id: r.get(0)?,
        anilist_id: r.get(1)?,
        mangadex_id: r.get(2)?,
        title: r.get(3)?,
        title_native: r.get(4)?,
        cover_url: r.get(5)?,
        country: r.get(6)?,
        status: r.get(7)?,
        followed: r.get::<_, i64>(8)? != 0,
        last_checked_at: r.get(9)?,
        last_fetch_failed_at: r.get(10)?,
        reading_status: r.get(11)?,
        genres: serde_json::from_str(&r.get::<_, String>(12)?).unwrap_or_default(),
        format: r.get(13)?,
        user_score: r.get(14)?,
        user_note: r.get(15)?,
    })
}

/// One row per followed manga, with its chapter rows (number, source and language, split by
/// U+001E) and read numbers joined by U+001F.
fn library_sql() -> String {
    format!(
            "SELECT {cols},
                    (SELECT MAX(read_at) FROM manga_progress p WHERE p.manga_id=manga.id AND p.read_at IS NOT NULL),
                    (SELECT group_concat(number || char(30) || source || char(30) || language, char(31))
                        FROM manga_chapters c WHERE c.manga_id=manga.id),
                    (SELECT group_concat(number, char(31)) FROM manga_progress p
                        WHERE p.manga_id=manga.id AND p.read_at IS NOT NULL),
                    CASE WHEN status='FINISHED' THEN chapters_total END
             FROM manga WHERE followed=1 ORDER BY title COLLATE NOCASE",
            cols = MANGA_COLUMNS
    )
}

/// The shown numbers of a title split at the highest one read. An unread extra is in neither part.
struct Unread {
    /// Lowest first.
    numbers: Vec<String>,
    read: usize,
}

impl Unread {
    fn of(shown: Vec<(String, bool)>, watermark: Option<f64>) -> Self {
        let (mut numbers, mut read) = (Vec::new(), 0);
        for (number, extra) in shown {
            if watermark.is_some_and(|w| order(&number) <= w) {
                read += 1;
            } else if !extra {
                numbers.push(number);
            }
        }
        numbers.sort_by(|a, b| order(a).total_cmp(&order(b)));
        Unread { numbers, read }
    }
}

/// Reading order. A number with no leading digits sorts first, as a oneshot would.
fn order(number: &str) -> f64 {
    parse_ep_number(number).unwrap_or(0.0)
}

impl Db {
    /// Insert or refresh a title's AniList metadata; never changes `followed`.
    pub fn upsert_manga(&self, m: &NewManga) -> Result<i64> {
        let id = self.conn.query_row(
            "INSERT INTO manga (anilist_id, title, title_native, cover_url, country, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(anilist_id) DO UPDATE SET title=excluded.title, title_native=excluded.title_native,
                cover_url=excluded.cover_url, country=excluded.country, status=excluded.status
             RETURNING id",
            params![m.anilist_id, m.title, m.title_native, m.cover_url, m.country, m.status],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn get_manga(&self, id: i64) -> Result<Option<Manga>> {
        let sql = format!("SELECT {MANGA_COLUMNS} FROM manga WHERE id=?1");
        Ok(self.conn.query_row(&sql, [id], manga_from_row).optional()?)
    }

    pub fn followed_manga(&self) -> Result<Vec<Manga>> {
        let sql = format!("SELECT {MANGA_COLUMNS} FROM manga WHERE followed=1 ORDER BY title COLLATE NOCASE");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], manga_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn set_manga_followed(&self, id: i64, followed: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE manga SET followed=?1,
                followed_at = CASE WHEN ?1=1 THEN COALESCE(followed_at, datetime('now')) ELSE NULL END
             WHERE id=?2",
            params![followed as i64, id],
        )?;
        Ok(())
    }

    pub fn set_manga_status(&self, id: i64, status: &str) -> Result<()> {
        if !READING_STATUSES.contains(&status) {
            anyhow::bail!("invalid reading status '{status}'");
        }
        self.conn.execute("UPDATE manga SET reading_status=?1 WHERE id=?2", params![status, id])?;
        Ok(())
    }

    /// Store the AniList genres and format; an empty list or a missing format keeps what is there.
    pub fn set_manga_details(&self, id: i64, genres: &[String], format: Option<&str>) -> Result<()> {
        let json = serde_json::to_string(genres)?;
        self.conn.execute(
            "UPDATE manga SET genres=CASE WHEN ?1='[]' THEN genres ELSE ?1 END, format=COALESCE(?2, format)
             WHERE id=?3",
            params![json, format, id],
        )?;
        Ok(())
    }

    /// AniList answered for this title's genres and format, even with nothing.
    pub fn mark_manga_details_checked(&self, id: i64) -> Result<()> {
        self.conn.execute("UPDATE manga SET details_checked_at=datetime('now') WHERE id=?1", [id])?;
        Ok(())
    }

    /// Followed manga lacking what AniList is asked for: genres and format, or search titles.
    pub fn followed_manga_missing_details(&self) -> Result<Vec<Manga>> {
        let sql = format!(
            "SELECT {MANGA_COLUMNS} FROM manga WHERE followed=1 AND (details_checked_at IS NULL OR search_titles IS NULL) ORDER BY title COLLATE NOCASE"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], manga_from_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Every followed manga with its reading counts, in one pass. `total` is the
    /// number of distinct chapter numbers; `unread` is the numbers above the highest
    /// number read (reading is gap-free). Numeric order is applied in Rust, as
    /// chapter numbers are text. Only chapters in `languages` count.
    pub fn manga_library(&self, languages: &[String]) -> Result<Vec<MangaLibraryItem>> {
        let sql = library_sql();
        let split = |s: Option<String>| -> Vec<String> {
            s.map(|s| s.split('\u{1f}').map(str::to_string).collect()).unwrap_or_default()
        };
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map([], |r| {
                let lists = (r.get::<_, Option<String>>(16)?, r.get(17)?, r.get(18)?, r.get(19)?);
                Ok((manga_from_row(r)?, lists))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .map(|(manga, (last_read_at, chapters, read, total))| {
                let chapters: Vec<(String, String, String)> = split(chapters)
                    .iter()
                    .filter_map(|row| {
                        let mut parts = row.split('\u{1e}').map(str::to_string);
                        Some((parts.next()?, parts.next()?, parts.next()?))
                    })
                    .collect();
                let read = split(read);
                let watermark = read.iter().map(|n| order(n)).reduce(f64::max);
                let left = Unread::of(shown_numbers(&chapters, total, languages), watermark);
                MangaLibraryItem {
                    // Not `read.len()`: marks in other languages would exceed `total`.
                    read_count: left.read as i64,
                    total: (left.read + left.numbers.len()) as i64,
                    unread: left.numbers.len() as i64,
                    next_number: left.numbers.first().cloned(),
                    last_read_at,
                    manga,
                }
            })
            .collect())
    }

    pub fn set_manga_source_id(&self, id: i64, mangadex_id: &str) -> Result<()> {
        self.conn.execute("UPDATE manga SET mangadex_id=?1 WHERE id=?2", params![mangadex_id, id])?;
        Ok(())
    }

    /// Record the outcome of a chapter check at `now` (unix seconds).
    pub fn mark_manga_checked(&self, id: i64, now: i64, ok: bool) -> Result<()> {
        let sql = if ok {
            "UPDATE manga SET last_checked_at=?1, last_fetch_failed_at=NULL WHERE id=?2"
        } else {
            "UPDATE manga SET last_fetch_failed_at=?1 WHERE id=?2"
        };
        self.conn.execute(sql, params![now, id])?;
        Ok(())
    }

    /// Make every followed manga due for a chapter check again.
    pub fn forget_manga_checks(&self) -> Result<()> {
        self.conn.execute("UPDATE manga SET last_checked_at=NULL, last_fetch_failed_at=NULL", [])?;
        Ok(())
    }

    /// Store fetched chapters and return how many chapter numbers are new.
    pub fn upsert_manga_chapters(&self, manga_id: i64, chapters: &[NewChapter]) -> Result<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let known: Vec<String> = self
            .conn
            .prepare("SELECT DISTINCT number FROM manga_chapters WHERE manga_id=?1")?
            .query_map([manga_id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        {
            let mut insert = self.conn.prepare(
                "INSERT INTO manga_chapters
                    (manga_id, number, language, source, source_chapter_id, group_name, external_url, published_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(source, source_chapter_id) DO UPDATE SET number=excluded.number,
                    group_name=excluded.group_name, external_url=excluded.external_url",
            )?;
            for c in chapters {
                insert.execute(params![
                    manga_id, c.number, c.language, c.source, c.source_chapter_id, c.group_name,
                    c.external_url, c.published_at
                ])?;
            }
        }
        // Counted as they are read: a prologue of a known chapter 0 or an extra is not news.
        let rows = self.chapter_rows(manga_id)?;
        let numbering = Numbering::of(
            rows.iter().map(|r| (r.0.as_str(), r.1.as_str())),
            self.finished_chapters_total(manga_id)?,
        );
        let known: HashSet<&str> = known.iter().map(|n| numbering.canonical(n)).collect();
        let added = chapters
            .iter()
            .map(|c| numbering.canonical(&c.number))
            .filter(|n| !known.contains(n) && !numbering.is_extra(n))
            .collect::<HashSet<_>>()
            .len();
        self.read_up_to_watermark(manga_id)?;
        tx.commit()?;
        Ok(added)
    }

    /// Drop this title's chapters of `source` that are not in `keep`: a source can change
    /// ids (Atsumaru switches scanlation) and the old ones are dead. Call it only after a
    /// successful fetch that returned something. Reading progress is keyed by number and
    /// is not touched.
    pub fn prune_manga_chapters(&self, manga_id: i64, source: &str, keep: &[&str]) -> Result<usize> {
        let keep = serde_json::to_string(keep)?;
        Ok(self.conn.execute(
            "DELETE FROM manga_chapters WHERE manga_id=?1 AND source=?2
             AND source_chapter_id NOT IN (SELECT value FROM json_each(?3))",
            params![manga_id, source, keep],
        )?)
    }

    /// Chapters that appear below the highest one read were read before they were
    /// known: record them, so unmarking one keeps the earlier ones read.
    /// They are `via='backfill'`: there is no real read moment for them, and
    /// "follow from chapter N" marks N before any chapter exists, so this is what
    /// fills 1..N-1 and must not count in statistics.
    fn read_up_to_watermark(&self, manga_id: i64) -> Result<()> {
        let Some(top) = self.read_manga_numbers(manga_id)?.pop() else {
            return Ok(());
        };
        let read_at: String = self.conn.query_row(
            "SELECT read_at FROM manga_progress WHERE manga_id=?1 AND number=?2",
            params![manga_id, top],
            |r| r.get(0),
        )?;
        let numbers = self.chapter_numbers(manga_id)?;
        for n in numbers.iter().filter(|n| order(n) <= order(&top)) {
            self.conn.execute(
                "INSERT INTO manga_progress (manga_id, number, read_at, via) VALUES (?1, ?2, ?3, 'backfill')
                 ON CONFLICT(manga_id, number) DO UPDATE SET
                    via=CASE WHEN read_at IS NULL THEN excluded.via ELSE via END,
                    read_at=COALESCE(read_at, excluded.read_at)",
                params![manga_id, n, read_at],
            )?;
        }
        Ok(())
    }

    /// AniList's chapter count, only once the title is finished.
    fn finished_chapters_total(&self, manga_id: i64) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row("SELECT chapters_total FROM manga WHERE id=?1 AND status='FINISHED'", [manga_id], |r| r.get(0))
            .optional()?
            .flatten())
    }

    /// (number, source, language) of every stored chapter row.
    fn chapter_rows(&self, manga_id: i64) -> Result<Vec<(String, String, String)>> {
        let rows = self
            .conn
            .prepare("SELECT number, source, language FROM manga_chapters WHERE manga_id=?1")?
            .query_map([manga_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// How `number` of a title is read. Cheap for any that is not a prologue's.
    pub(crate) fn canonical_chapter(&self, manga_id: i64, number: &str) -> Result<String> {
        if !is_prologue(number) {
            return Ok(number.to_string());
        }
        let rows = self.chapter_rows(manga_id)?;
        let numbering = Numbering::of(rows.iter().map(|r| (r.0.as_str(), r.1.as_str())), None);
        Ok(numbering.canonical(number).to_string())
    }

    /// Every chapter number of a title, as it is read.
    fn chapter_numbers(&self, manga_id: i64) -> Result<BTreeSet<String>> {
        let rows = self.chapter_rows(manga_id)?;
        let numbering = Numbering::of(rows.iter().map(|r| (r.0.as_str(), r.1.as_str())), None);
        Ok(rows.iter().map(|r| numbering.canonical(&r.0).to_string()).collect())
    }

    /// Every stored chapter row, in reading order.
    pub fn list_manga_chapters(&self, manga_id: i64) -> Result<Vec<Chapter>> {
        let mut stmt = self.conn.prepare(
            "SELECT number, language, source, source_chapter_id, group_name, external_url, published_at
             FROM manga_chapters WHERE manga_id=?1 ORDER BY language, published_at",
        )?;
        let mut rows = stmt
            .query_map([manga_id], |r| {
                Ok(Chapter {
                    number: r.get(0)?,
                    language: r.get(1)?,
                    source: r.get(2)?,
                    source_chapter_id: r.get(3)?,
                    group_name: r.get(4)?,
                    external_url: r.get(5)?,
                    published_at: r.get(6)?,
                    downloaded: false,
                    extra: false,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let numbering = Numbering::of(
            rows.iter().map(|c| (c.number.as_str(), c.source.as_str())),
            self.finished_chapters_total(manga_id)?,
        );
        for row in &mut rows {
            row.number = numbering.canonical(&row.number).to_string();
            row.extra = numbering.is_extra(&row.number);
        }
        rows.sort_by(|a, b| order(&a.number).total_cmp(&order(&b.number)));
        Ok(rows)
    }

    pub fn read_manga_numbers(&self, manga_id: i64) -> Result<Vec<String>> {
        let mut numbers: Vec<String> = self
            .conn
            .prepare("SELECT number FROM manga_progress WHERE manga_id=?1 AND read_at IS NOT NULL")?
            .query_map([manga_id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        numbers.sort_by(|a, b| order(a).total_cmp(&order(b)));
        Ok(numbers)
    }

    /// Marking read also reads every earlier chapter; unmarking also unreads every later one.
    pub fn set_manga_read_cascade(&self, manga_id: i64, number: &str, read: bool) -> Result<()> {
        self.set_manga_read_cascade_via(manga_id, number, read, "user")
    }

    /// `via` records where a read mark came from, so statistics count only real reads.
    /// Only the chapter the user marked gets `via`; the earlier ones the gap-free cascade
    /// reads with it are `backfill`, because jumping ahead usually means they were read
    /// before (the same rule as the anime hourly chart). "Followed from chapter N" is
    /// `backfill` throughout.
    pub fn set_manga_read_cascade_via(&self, manga_id: i64, number: &str, read: bool, via: &str) -> Result<()> {
        let target = order(number);
        let tx = self.conn.unchecked_transaction()?;
        let mut numbers: BTreeSet<String> = if read {
            self.chapter_numbers(manga_id)?
        } else {
            self.conn
                .prepare("SELECT number FROM manga_progress WHERE manga_id=?1")?
                .query_map([manga_id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        // The clicked number counts even when no chapter row exists for it yet.
        numbers.insert(number.to_string());
        for n in numbers {
            let value = order(&n);
            if read && value <= target {
                self.conn.execute(
                    "INSERT INTO manga_progress (manga_id, number, read_at, via) VALUES (?1, ?2, datetime('now'), ?3)
                     ON CONFLICT(manga_id, number) DO UPDATE SET
                        via=CASE WHEN read_at IS NULL THEN excluded.via ELSE via END,
                        read_at=COALESCE(read_at, excluded.read_at)",
                    params![manga_id, n, if n == number { via } else { "backfill" }],
                )?;
            } else if !read && value >= target {
                self.conn.execute(
                    "DELETE FROM manga_progress WHERE manga_id=?1 AND number=?2",
                    params![manga_id, n],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_manga_last_page(&self, manga_id: i64, number: &str, page: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO manga_progress (manga_id, number, last_page) VALUES (?1, ?2, ?3)
             ON CONFLICT(manga_id, number) DO UPDATE SET last_page=excluded.last_page",
            params![manga_id, number, page],
        )?;
        Ok(())
    }

    pub fn get_manga_last_page(&self, manga_id: i64, number: &str) -> Result<Option<i64>> {
        let page = self
            .conn
            .query_row(
                "SELECT last_page FROM manga_progress WHERE manga_id=?1 AND number=?2",
                params![manga_id, number],
                |r| r.get::<_, Option<i64>>(0),
            )
            .optional()?;
        Ok(page.flatten())
    }

    /// Followed manga being read (status 'reading') with unread chapters.
    /// Every figure follows [`Db::manga_library`]: only chapters in `languages`.
    pub fn pending_manga(&self, languages: &[String]) -> Result<Vec<PendingManga>> {
        let mut pending = Vec::new();
        for manga in self.followed_manga()?.into_iter().filter(|m| m.reading_status == "reading") {
            let watermark = self.read_manga_numbers(manga.id)?.last().map(|n| order(n));
            let rows = self.chapter_rows(manga.id)?;
            let total = self.finished_chapters_total(manga.id)?;
            let left = Unread::of(shown_numbers(&rows, total, languages), watermark);
            if let Some(next) = left.numbers.first() {
                pending.push(PendingManga {
                    next_number: next.clone(),
                    unread: left.numbers.len() as i64,
                    read_count: left.read as i64,
                    total: (left.read + left.numbers.len()) as i64,
                    numbers: left.numbers,
                    manga,
                });
            }
        }
        Ok(pending)
    }
}

mod marks;
pub use marks::MangaMarks;
mod numbering;
pub(crate) use numbering::{is_prologue, shown_numbers, Numbering};

#[cfg(test)]
mod tests;
