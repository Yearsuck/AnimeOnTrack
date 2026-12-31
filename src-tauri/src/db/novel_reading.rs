//! Reading light novels in the app: which entry of each text source a novel is, the
//! cached chapter lists, and the chapters read.
//!
//! Source links follow the rules of `manga_sources` (one followed title per entry, a
//! hand-picked entry is never dropped by the automatic rules, a blocked source is never
//! asked). Reading a chapter marks it and every earlier one, then raises the existing
//! counter (`manga.novel_read`) through [`Db::set_novel_read`], so its `manga_novel_log`
//! delta and the statistics need no change.

use super::manga_sources::SourceLink;
use super::Db;
use crate::novel::source::SourceNovelChapter;
use anyhow::Result;
use rusqlite::params;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// One cached chapter of one source.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NovelChapterRow {
    pub source: String,
    pub source_chapter_id: String,
    pub number: String,
    #[serde(skip)]
    pub number_sort: f64,
    /// Place in the source's own list: the order and cascade key (numbers can tie or
    /// repeat when a site mixes "Side Story" rows with numbered ones).
    #[serde(skip)]
    pub position: i64,
    pub title: Option<String>,
    pub volume: Option<String>,
    pub language: String,
    pub published_at: Option<i64>,
}

/// Per language, the rows of the first source in `order` that has any: chapter numbers are
/// positions in each site's own list, so two sources of one language never mix. Rows come
/// back by language (in `languages` order) and reading order.
pub fn merge_chapters(rows: Vec<NovelChapterRow>, order: &[&str], languages: &[String]) -> Vec<NovelChapterRow> {
    let mut out = Vec::new();
    let mut seen_languages: Vec<&str> = languages.iter().map(String::as_str).collect();
    for row in &rows {
        if !seen_languages.contains(&row.language.as_str()) {
            seen_languages.push(&row.language);
        }
    }
    for language in seen_languages {
        let chosen = order
            .iter()
            .find(|source| rows.iter().any(|r| r.language == language && r.source == **source))
            .copied();
        let Some(chosen) = chosen else { continue };
        let mut picked: Vec<NovelChapterRow> =
            rows.iter().filter(|r| r.language == language && r.source == chosen).cloned().collect();
        picked.sort_by_key(|r| r.position);
        let mut numbers = HashSet::new();
        picked.retain(|r| numbers.insert(r.number.clone()));
        out.extend(picked);
    }
    out
}

/// Highest volume V such that every chapter of volumes 1..=V that the rows know of is read,
/// as a whole number. `None` when no row carries a volume.
pub fn completed_volumes(rows: &[NovelChapterRow], read: &HashSet<String>) -> Option<i64> {
    let mut volumes: Vec<(f64, bool)> = Vec::new();
    for row in rows {
        let Some(v) = row.volume.as_deref().and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0) else {
            continue;
        };
        let done = read.contains(&row.number);
        match volumes.iter_mut().find(|(n, _)| *n == v) {
            Some(entry) => entry.1 &= done,
            None => volumes.push((v, done)),
        }
    }
    if volumes.is_empty() {
        return None;
    }
    volumes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut completed = 0;
    for (v, done) in volumes {
        if !done {
            break;
        }
        completed = v.floor() as i64;
    }
    Some(completed)
}

impl Db {
    pub fn novel_source_links(&self, manga_id: i64) -> Result<Vec<SourceLink>> {
        let mut stmt = self.conn.prepare(
            "SELECT source, source_novel_id, searched_at, blocked, last_failed_at, manual
             FROM novel_source_links WHERE manga_id=?1",
        )?;
        let rows = stmt
            .query_map([manga_id], |r| {
                Ok(SourceLink {
                    source: r.get(0)?,
                    source_manga_id: r.get(1)?,
                    searched_at: r.get(2)?,
                    blocked: r.get::<_, i64>(3)? != 0,
                    last_failed_at: r.get(4)?,
                    manual: r.get::<_, i64>(5)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Record a search at `now`: the entry found, or `None` when the source has no such title.
    pub fn save_novel_source_match(&self, manga_id: i64, source: &str, id: Option<&str>, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO novel_source_links (manga_id, source, source_novel_id, searched_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(manga_id, source) DO UPDATE SET source_novel_id=excluded.source_novel_id,
                searched_at=excluded.searched_at, last_failed_at=NULL, manual=0",
            params![manga_id, source, id, now],
        )?;
        Ok(())
    }

    /// Take `source_novel_id` of `source` for `manga_id`. `false` when another followed
    /// title holds it. An unfollowed holder is released (its link and that source's
    /// chapters go).
    pub fn claim_novel_source(&self, manga_id: i64, source: &str, source_novel_id: &str) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let taken = self.claim_novel_source_in_tx(manga_id, source, source_novel_id)?;
        tx.commit()?;
        Ok(taken)
    }

    /// [`Self::claim_novel_source`] for a caller that already holds a transaction.
    fn claim_novel_source_in_tx(&self, manga_id: i64, source: &str, source_novel_id: &str) -> Result<bool> {
        let holders: Vec<(i64, bool)> = self
            .conn
            .prepare(
                "SELECT l.manga_id, m.followed FROM novel_source_links l JOIN manga m ON m.id=l.manga_id
                 WHERE l.source=?1 AND l.source_novel_id=?2 AND l.manga_id<>?3",
            )?
            .query_map(params![source, source_novel_id, manga_id], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)))?
            .collect::<rusqlite::Result<_>>()?;
        if holders.iter().any(|(_, followed)| *followed) {
            return Ok(false);
        }
        for (holder, _) in holders {
            self.conn.execute(
                "UPDATE novel_source_links SET source_novel_id=NULL, searched_at=NULL WHERE manga_id=?1 AND source=?2",
                params![holder, source],
            )?;
            self.conn
                .execute("DELETE FROM novel_chapters WHERE manga_id=?1 AND source=?2", params![holder, source])?;
        }
        Ok(true)
    }

    /// The stored entry no longer exists (404): forget it so the next refresh searches
    /// again, and drop its chapters. A hand-picked or blocked entry is kept, and so is a link
    /// that no longer holds `expected_id`.
    pub fn forget_novel_source_match(&self, manga_id: i64, source: &str, expected_id: &str) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let changed = self.conn.execute(
            "UPDATE novel_source_links SET source_novel_id=NULL, searched_at=NULL
             WHERE manga_id=?1 AND source=?2 AND blocked=0 AND manual=0 AND source_novel_id=?3",
            params![manga_id, source, expected_id],
        )?;
        if changed > 0 {
            self.conn
                .execute("DELETE FROM novel_chapters WHERE manga_id=?1 AND source=?2", params![manga_id, source])?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    /// The user picked `source_novel_id` for `source`. `false` when another followed title
    /// holds it. Links the source again if it was unlinked and drops the replaced entry's chapters.
    pub fn set_manual_novel_source_match(
        &self,
        manga_id: i64,
        source: &str,
        source_novel_id: &str,
        now: i64,
    ) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        if !self.claim_novel_source_in_tx(manga_id, source, source_novel_id)? {
            return Ok(false);
        }
        self.save_novel_source_match(manga_id, source, Some(source_novel_id), now)?;
        self.conn.execute(
            "UPDATE novel_source_links SET blocked=0, manual=1 WHERE manga_id=?1 AND source=?2",
            params![manga_id, source],
        )?;
        self.conn
            .execute("DELETE FROM novel_chapters WHERE manga_id=?1 AND source=?2", params![manga_id, source])?;
        tx.commit()?;
        Ok(true)
    }

    /// Record the outcome of asking one source: `failed_at` is `None` when it answered.
    pub fn mark_novel_source(&self, manga_id: i64, source: &str, failed_at: Option<i64>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO novel_source_links (manga_id, source, last_failed_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(manga_id, source) DO UPDATE SET last_failed_at=excluded.last_failed_at",
            params![manga_id, source, failed_at],
        )?;
        Ok(())
    }

    /// Unlinking removes that source's chapters (read marks stay: they are keyed by number).
    /// The entry, search stamp and manual flag are reset only when the block really flips.
    pub fn set_novel_source_blocked(&self, manga_id: i64, source: &str, blocked: bool) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute(
            "INSERT INTO novel_source_links (manga_id, source, blocked) VALUES (?1, ?2, ?3)
             ON CONFLICT(manga_id, source) DO UPDATE SET
                source_novel_id=CASE WHEN blocked<>excluded.blocked THEN NULL ELSE source_novel_id END,
                searched_at=CASE WHEN blocked<>excluded.blocked THEN NULL ELSE searched_at END,
                last_failed_at=CASE WHEN blocked<>excluded.blocked THEN NULL ELSE last_failed_at END,
                manual=CASE WHEN blocked<>excluded.blocked THEN 0 ELSE manual END,
                blocked=excluded.blocked",
            params![manga_id, source, blocked as i64],
        )?;
        if blocked {
            self.conn
                .execute("DELETE FROM novel_chapters WHERE manga_id=?1 AND source=?2", params![manga_id, source])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Replace the cached chapters of `source` for this title.
    pub fn replace_novel_chapters(
        &self,
        manga_id: i64,
        source: &str,
        language: &str,
        chapters: &[SourceNovelChapter],
    ) -> Result<()> {
        // An empty list is not "gone" (like manga): keep what is cached.
        if chapters.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        self.conn
            .execute("DELETE FROM novel_chapters WHERE manga_id=?1 AND source=?2", params![manga_id, source])?;
        let mut insert = self.conn.prepare(
            "INSERT OR IGNORE INTO novel_chapters
             (manga_id, source, source_chapter_id, number, number_sort, position, title, volume, language, published_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        )?;
        for (position, c) in chapters.iter().enumerate() {
            let sort = c.number.parse::<f64>().ok().filter(|n| n.is_finite()).unwrap_or(position as f64 + 1.0);
            insert.execute(params![
                manga_id,
                source,
                c.source_chapter_id,
                c.number,
                sort,
                position as i64,
                c.title,
                c.volume,
                language,
                c.published_at
            ])?;
        }
        drop(insert);
        tx.commit()?;
        Ok(())
    }

    /// Every cached chapter of every source for this title.
    pub fn novel_chapter_rows(&self, manga_id: i64) -> Result<Vec<NovelChapterRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT source, source_chapter_id, number, number_sort, title, volume, language, published_at, position
             FROM novel_chapters WHERE manga_id=?1 ORDER BY number_sort, position",
        )?;
        let rows = stmt
            .query_map([manga_id], |r| {
                Ok(NovelChapterRow {
                    source: r.get(0)?,
                    source_chapter_id: r.get(1)?,
                    number: r.get(2)?,
                    number_sort: r.get(3)?,
                    title: r.get(4)?,
                    volume: r.get(5)?,
                    language: r.get(6)?,
                    published_at: r.get(7)?,
                    position: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The cached row of a chapter id, whichever source it belongs to.
    pub fn novel_chapter_row(&self, manga_id: i64, source_chapter_id: &str) -> Result<Option<NovelChapterRow>> {
        Ok(self
            .novel_chapter_rows(manga_id)?
            .into_iter()
            .find(|r| r.source_chapter_id == source_chapter_id))
    }

    /// The chapter numbers read, as stored.
    pub fn novel_read_numbers(&self, manga_id: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT number FROM novel_chapter_read WHERE manga_id=?1")?;
        let rows = stmt.query_map([manga_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(rows)
    }

    /// The sources whose chapters are shown for this title, by preference: the ones the app
    /// asks, then any it no longer does (its site closed) that has chapters downloaded here,
    /// which can still be read and deleted.
    pub fn novel_source_order(&self, manga_id: i64) -> Result<Vec<String>> {
        let mut order: Vec<String> =
            crate::novel::kind::NovelKind::ALL.iter().map(|k| k.id().to_string()).collect();
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT source FROM reading_downloads
             WHERE manga_id=?1 AND status='downloaded' AND source IS NOT NULL ORDER BY source",
        )?;
        for source in stmt.query_map([manga_id], |r| r.get::<_, String>(0))? {
            let source = source?;
            if !order.contains(&source) {
                order.push(source);
            }
        }
        Ok(order)
    }

    /// The list the user sees for every language, by reading order of each source.
    fn shown_all(&self, manga_id: i64) -> Result<Vec<NovelChapterRow>> {
        let rows = self.novel_chapter_rows(manga_id)?;
        // The known sources in preference order, then any other name found.
        let mut order: Vec<&str> = crate::novel::kind::NovelKind::ALL.iter().map(|k| k.id()).collect();
        let mut others: Vec<&str> =
            rows.iter().map(|r| r.source.as_str()).filter(|s| !order.contains(s)).collect();
        others.sort_unstable();
        others.dedup();
        order.extend(others);
        Ok(merge_chapters(rows.clone(), &order, &[]))
    }

    /// Drop the read marks a lowered counter no longer backs, over the shown list of each
    /// language by position: the rows past the first `value` in `chapter` unit, the rows
    /// whose volume (a row without one takes the previous row's) is above `value` in
    /// `volume` unit. Must run inside the caller's transaction.
    pub(crate) fn prune_novel_marks(&self, manga_id: i64, unit: &str, value: i64) -> Result<()> {
        let shown = self.shown_all(manga_id)?;
        let mut keep: HashSet<&str> = HashSet::new();
        let mut drop: Vec<&str> = Vec::new();
        let mut rank: HashMap<&str, i64> = HashMap::new();
        let mut volume: HashMap<&str, f64> = HashMap::new();
        for r in &shown {
            let n = rank.entry(&r.language).or_insert(0);
            let kept = if unit == "volume" {
                let v = volume.entry(&r.language).or_insert(0.0);
                if let Some(own) = r.volume.as_deref().and_then(|v| v.parse::<f64>().ok()) {
                    *v = own;
                }
                v.floor() <= value as f64
            } else {
                *n < value
            };
            *n += 1;
            if kept { keep.insert(&r.number) } else { drop.push(&r.number); false };
        }
        for number in drop.into_iter().filter(|n| !keep.contains(n)) {
            self.conn
                .execute("DELETE FROM novel_chapter_read WHERE manga_id=?1 AND number=?2", params![manga_id, number])?;
        }
        Ok(())
    }

    /// Mark chapter `number` and every earlier one (by position) of the list the user sees
    /// (`merge_chapters` of the cached rows with `order` and `languages`), in the language of
    /// the first row with that number, then raise the novel counter to match: chapters read
    /// up to it in `chapter` unit, completed volumes in `volume` unit. Marks, counter and log
    /// row are one transaction. The counter only goes up from here (undo stays with
    /// `set_novel_read`). An unknown number is an error. With no volumes in the list, a unit
    /// the user never chose becomes `chapter`; a chosen `volume` unit is an error.
    /// Marks are keyed by number only, so two languages sharing a number share the mark.
    pub fn mark_novel_chapter_read(
        &self,
        manga_id: i64,
        number: &str,
        order: &[&str],
        languages: &[String],
    ) -> Result<super::manga_novels::NovelProgress> {
        let number = number.trim();
        let Some(progress) = self.novel_progress(manga_id)? else {
            anyhow::bail!("unknown manga {manga_id}");
        };
        let shown = merge_chapters(self.novel_chapter_rows(manga_id)?, order, languages);
        let wanted: Option<f64> = number.parse().ok().filter(|n: &f64| n.is_finite());
        let target = shown
            .iter()
            .find(|r| r.number == number)
            .or_else(|| shown.iter().find(|r| wanted.is_some_and(|w| r.number.parse::<f64>().ok() == Some(w))))
            .ok_or_else(|| anyhow::anyhow!("unknown chapter number {number:?}: refresh the chapter list"))?;
        // Only the target's language: its numbering is its own.
        let list: Vec<&NovelChapterRow> = shown.iter().filter(|r| r.language == target.language).collect();
        let has_volumes =
            list.iter().any(|r| r.volume.as_deref().and_then(|v| v.parse::<f64>().ok()).is_some_and(|v| v > 0.0));
        let mut by_volume = progress.unit == "volume";
        let mut switch_to_chapters = false;
        if by_volume && !has_volumes {
            // Persist `chapter` only when nothing says volumes: never chosen, the counter has
            // not started (it would have been in volumes) and no cached list has a volume.
            let any_volumes = self.novel_chapter_rows(manga_id)?.iter().any(|r| {
                r.volume.as_deref().and_then(|v| v.parse::<f64>().ok()).is_some_and(|v| v > 0.0)
            });
            if progress.unit_chosen || progress.read > 0 || any_volumes {
                anyhow::bail!("this source gives no volumes: switch the unit to chapters");
            }
            by_volume = false;
            switch_to_chapters = true;
        }
        let rank = list.iter().position(|r| r.source_chapter_id == target.source_chapter_id).unwrap_or(0);
        let tx = self.conn.unchecked_transaction()?;
        if switch_to_chapters {
            self.conn.execute("UPDATE manga SET novel_unit='chapter' WHERE id=?1", [manga_id])?;
        }
        for r in &list[..=rank] {
            self.conn.execute(
                "INSERT OR IGNORE INTO novel_chapter_read (manga_id, number) VALUES (?1, ?2)",
                params![manga_id, r.number],
            )?;
        }
        let counter = if by_volume {
            let read: HashSet<String> = self.novel_read_numbers(manga_id)?.into_iter().collect();
            let rows: Vec<NovelChapterRow> = list.iter().map(|r| (*r).clone()).collect();
            completed_volumes(&rows, &read)
        } else {
            Some(rank as i64 + 1)
        };
        if let Some(value) = counter.filter(|v| *v > progress.read) {
            self.set_novel_read_in_tx(manga_id, value)?;
        }
        tx.commit()?;
        Ok(self.novel_progress(manga_id)?.expect("row exists"))
    }
}

/// What a novel had read before a mark: chapter numbers, the counter and its log.
#[derive(Debug, Clone, PartialEq)]
pub struct NovelMarks {
    pub manga_id: i64,
    /// Number to the moment it was read.
    read: BTreeMap<String, String>,
    counter: i64,
    unit: Option<String>,
    last_log: i64,
}

impl Db {
    pub fn novel_marks(&self, manga_id: i64) -> Result<NovelMarks> {
        let (counter, unit) =
            self.conn.query_row("SELECT novel_read, novel_unit FROM manga WHERE id=?1", [manga_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let last_log = self.conn.query_row("SELECT COALESCE(MAX(rowid), 0) FROM manga_novel_log", [], |r| r.get(0))?;
        let read = self
            .conn
            .prepare("SELECT number, read_at FROM novel_chapter_read WHERE manga_id=?1")?
            .query_map([manga_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(NovelMarks { manga_id, read, counter, unit, last_log })
    }

    /// How many chapters one mark took: what the counter moved when it counts chapters (the
    /// chapters below it may have had no mark of their own), else the new marks.
    pub fn novel_chapters_changed(&self, before: &NovelMarks) -> Result<usize> {
        let after = self.novel_marks(before.manga_id)?;
        let by_counter = self.novel_progress(before.manga_id)?.is_some_and(|p| p.unit == "chapter");
        if by_counter && after.counter > before.counter {
            return Ok((after.counter - before.counter) as usize);
        }
        let read = |m: &NovelMarks| m.read.keys().cloned().collect::<BTreeSet<_>>();
        Ok(read(before).symmetric_difference(&read(&after)).count())
    }

    /// Whether the title still stands as `marks` found it. The log's end is every novel's.
    pub fn novel_marks_stand(&self, marks: &NovelMarks) -> Result<bool> {
        let now = self.novel_marks(marks.manga_id)?;
        Ok((&now.read, now.counter, &now.unit) == (&marks.read, marks.counter, &marks.unit))
    }

    pub fn restore_novel_marks(&self, marks: &NovelMarks) -> Result<()> {
        let id = marks.manga_id;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM novel_chapter_read WHERE manga_id=?1", [id])?;
        for (number, read_at) in &marks.read {
            tx.execute(
                "INSERT INTO novel_chapter_read (manga_id, number, read_at) VALUES (?1, ?2, ?3)",
                params![id, number, read_at],
            )?;
        }
        tx.execute(
            "UPDATE manga SET novel_read=?2, novel_unit=?3 WHERE id=?1",
            params![id, marks.counter, marks.unit],
        )?;
        // The log is the day's reading in the statistics: what is undone was not read.
        tx.execute("DELETE FROM manga_novel_log WHERE manga_id=?1 AND rowid>?2", params![id, marks.last_log])?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::manga::NewManga;

    fn db_with_novels(n: i64) -> (Db, Vec<i64>) {
        let db = Db::open(":memory:").unwrap();
        let ids = (1..=n)
            .map(|i| {
                db.upsert_manga(&NewManga {
                    anilist_id: i,
                    title: format!("N{i}"),
                    title_native: None,
                    cover_url: None,
                    country: Some("JP".into()),
                    status: None,
                })
                .unwrap()
            })
            .collect();
        (db, ids)
    }

    const ORDER: &[&str] = &["a", "b"];

    fn en() -> Vec<String> {
        vec!["en".to_string(), "es".to_string()]
    }

    fn chapter(id: &str, number: &str, volume: Option<&str>) -> SourceNovelChapter {
        SourceNovelChapter {
            source_chapter_id: id.into(),
            number: number.into(),
            title: Some(format!("T{number}")),
            volume: volume.map(str::to_string),
            published_at: None,
        }
    }

    fn row(source: &str, language: &str, number: &str) -> NovelChapterRow {
        NovelChapterRow {
            source: source.into(),
            source_chapter_id: format!("{source}-{number}"),
            number: number.into(),
            number_sort: number.parse().unwrap(),
            position: number.parse::<f64>().unwrap() as i64,
            title: None,
            volume: None,
            language: language.into(),
            published_at: None,
        }
    }

    #[test]
    fn merge_takes_the_preferred_source_per_language_and_never_mixes_two() {
        let rows = vec![
            row("readnovelfull", "en", "1"),
            row("readnovelfull", "en", "2"),
            row("bakatsuki", "en", "2"),
            row("bakatsuki", "en", "1"),
            row("tunovelaligera", "es", "1"),
        ];
        let order = ["bakatsuki", "readnovelfull", "tunovelaligera"];
        let merged = merge_chapters(rows.clone(), &order, &["es".to_string(), "en".to_string()]);
        let got: Vec<(&str, &str)> = merged.iter().map(|r| (r.language.as_str(), r.source.as_str())).collect();
        assert_eq!(got, [("es", "tunovelaligera"), ("en", "bakatsuki"), ("en", "bakatsuki")]);
        assert_eq!(merged[1].number, "1");
        assert_eq!(merged[2].number, "2");
        // Without bakatsuki's rows (an abandoned project) the next source takes over.
        let rows: Vec<_> = rows.into_iter().filter(|r| r.source != "bakatsuki").collect();
        let merged = merge_chapters(rows, &order, &["en".to_string()]);
        assert!(merged.iter().filter(|r| r.language == "en").all(|r| r.source == "readnovelfull"));
    }

    #[test]
    fn completed_volumes_count_from_the_first_and_stop_at_a_gap() {
        let mut rows = Vec::new();
        for (v, n) in [("1", "1"), ("1", "2"), ("2", "3"), ("2", "4"), ("3", "5")] {
            let mut r = row("s", "en", n);
            r.volume = Some(v.into());
            rows.push(r);
        }
        let read = |ns: &[&str]| ns.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        assert_eq!(completed_volumes(&rows, &read(&["1", "2", "3"])), Some(1));
        assert_eq!(completed_volumes(&rows, &read(&["1", "2", "3", "4"])), Some(2));
        assert_eq!(completed_volumes(&rows, &read(&["3", "4"])), Some(0));
        assert_eq!(completed_volumes(&[row("s", "en", "1")], &read(&["1"])), None);
    }

    #[test]
    fn chapters_are_replaced_per_source_and_listed_in_reading_order() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.replace_novel_chapters(id, "a", "en", &[chapter("a2", "2", None), chapter("a1", "1", None)]).unwrap();
        db.replace_novel_chapters(id, "b", "es", &[chapter("b2", "2", Some("1"))]).unwrap();
        db.replace_novel_chapters(id, "a", "en", &[chapter("a1", "1", None), chapter("a3", "3", None)]).unwrap();
        let rows = db.novel_chapter_rows(id).unwrap();
        let ids: Vec<&str> = rows.iter().map(|r| r.source_chapter_id.as_str()).collect();
        // Reading order: by number, then position .
        assert_eq!(ids, ["a1", "b2", "a3"]);
        assert_eq!(db.novel_chapter_row(id, "b2").unwrap().unwrap().language, "es");
        assert!(db.novel_chapter_row(id, "zz").unwrap().is_none());
    }

    #[test]
    fn a_closed_site_is_listed_last_and_only_while_something_of_it_is_downloaded() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        let known = crate::novel::kind::NovelKind::ALL.len();
        assert_eq!(db.novel_source_order(id).unwrap().len(), known);
        db.conn
            .execute(
                "INSERT INTO reading_downloads (manga_id, number, language, status, source, source_chapter_id)
                 VALUES (?1,'1','es','downloaded','closed','c1'), (?1,'2','es','failed','other','o2'),
                        (?1,'3','es','downloaded','tunovelaligera','t3')",
                [id],
            )
            .unwrap();
        let order = db.novel_source_order(id).unwrap();
        assert_eq!((order.len(), order.last().map(String::as_str)), (known + 1, Some("closed")));

        let order: Vec<&str> = order.iter().map(String::as_str).collect();
        db.replace_novel_chapters(id, "closed", "es", &[chapter("c1", "1", None)]).unwrap();
        db.set_novel_unit(id, Some("chapter")).unwrap();
        assert_eq!(db.mark_novel_chapter_read(id, "1", &order, &["es".to_string()]).unwrap().read, 1);
    }

    #[test]
    fn reading_a_chapter_marks_the_earlier_ones_and_feeds_the_counter_and_its_log() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("chapter")).unwrap();
        let chapters: Vec<_> = (1..=5).map(|n| chapter(&format!("c{n}"), &n.to_string(), None)).collect();
        db.replace_novel_chapters(id, "a", "en", &chapters).unwrap();

        let p = db.mark_novel_chapter_read(id, "3", ORDER, &en()).unwrap();
        assert_eq!(p.read, 3);
        let mut read = db.novel_read_numbers(id).unwrap();
        read.sort();
        assert_eq!(read, ["1", "2", "3"]);

        // Re-reading an earlier chapter never lowers the counter; reading on raises it.
        assert_eq!(db.mark_novel_chapter_read(id, "2", ORDER, &en()).unwrap().read, 3);
        assert_eq!(db.mark_novel_chapter_read(id, "5", ORDER, &en()).unwrap().read, 5);

        let deltas: Vec<i64> = db
            .conn
            .prepare("SELECT delta FROM manga_novel_log WHERE manga_id=?1 ORDER BY rowid")
            .unwrap()
            .query_map([id], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(deltas, [3, 2]);
        assert!(db.mark_novel_chapter_read(id, "x", ORDER, &en()).is_err());
    }

    #[test]
    fn undo_gives_back_the_marks_the_counter_and_its_log() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        let chapters: Vec<_> = (1..=5).map(|n| chapter(&format!("c{n}"), &n.to_string(), None)).collect();
        db.replace_novel_chapters(id, "a", "en", &chapters).unwrap();
        db.mark_novel_chapter_read(id, "1", ORDER, &en()).unwrap();
        db.conn.execute("UPDATE novel_chapter_read SET read_at='2026-01-01 00:00:00' WHERE manga_id=?1", [id]).unwrap();
        let before = db.novel_marks(id).unwrap();

        db.mark_novel_chapter_read(id, "4", ORDER, &en()).unwrap();
        assert_eq!(db.novel_chapters_changed(&before).unwrap(), 3);
        db.restore_novel_marks(&before).unwrap();

        // Dates included.
        assert_eq!(db.novel_marks(id).unwrap(), before);
        assert_eq!(db.novel_read_numbers(id).unwrap(), ["1"]);
        assert_eq!(db.novel_progress(id).unwrap().unwrap().read, 1);
    }

    #[test]
    fn in_volume_unit_the_counter_is_the_completed_volumes() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("volume")).unwrap();
        db.replace_novel_chapters(
            id,
            "a",
            "en",
            &[
                chapter("c1", "1", Some("1")),
                chapter("c2", "2", Some("1")),
                chapter("c3", "3", Some("2")),
            ],
        )
        .unwrap();
        assert_eq!(db.mark_novel_chapter_read(id, "1", ORDER, &en()).unwrap().read, 0);
        assert_eq!(db.mark_novel_chapter_read(id, "2", ORDER, &en()).unwrap().read, 1);
        assert_eq!(db.mark_novel_chapter_read(id, "3", ORDER, &en()).unwrap().read, 2);
    }

    #[test]
    fn a_manual_pick_is_kept_by_the_404_rule_and_an_entry_has_one_followed_holder() {
        let (db, ids) = db_with_novels(2);
        let (a, b) = (ids[0], ids[1]);
        db.set_manga_followed(a, true).unwrap();
        db.set_manga_followed(b, true).unwrap();
        assert!(db.set_manual_novel_source_match(a, "s", "x", 1).unwrap());
        assert!(!db.set_manual_novel_source_match(b, "s", "x", 1).unwrap());
        assert!(!db.forget_novel_source_match(a, "s", "x").unwrap());
        assert_eq!(db.novel_source_links(a).unwrap()[0].source_manga_id.as_deref(), Some("x"));
        assert!(db.novel_source_links(a).unwrap()[0].manual);

        // An automatic match is forgotten on a 404, with its chapters.
        db.save_novel_source_match(b, "t", Some("y"), 2).unwrap();
        db.replace_novel_chapters(b, "t", "en", &[chapter("t1", "1", None)]).unwrap();
        assert!(db.forget_novel_source_match(b, "t", "y").unwrap());
        assert!(db.novel_chapter_rows(b).unwrap().is_empty());
        assert_eq!(db.novel_source_links(b).unwrap()[0].source_manga_id, None);

        // An unfollowed holder is released.
        db.set_manga_followed(a, false).unwrap();
        assert!(db.set_manual_novel_source_match(b, "s", "x", 3).unwrap());
        assert_eq!(db.novel_source_links(a).unwrap()[0].source_manga_id, None);
    }

    #[test]
    fn blocking_a_source_drops_its_chapters_and_keeps_the_read_marks() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("chapter")).unwrap();
        db.replace_novel_chapters(id, "a", "en", &[chapter("c1", "1", None)]).unwrap();
        db.mark_novel_chapter_read(id, "1", ORDER, &en()).unwrap();
        db.set_novel_source_blocked(id, "a", true).unwrap();
        assert!(db.novel_chapter_rows(id).unwrap().is_empty());
        assert!(db.novel_source_links(id).unwrap()[0].blocked);
        assert_eq!(db.novel_read_numbers(id).unwrap(), ["1"]);
        db.set_novel_source_blocked(id, "a", false).unwrap();
        assert!(!db.novel_source_links(id).unwrap()[0].blocked);
    }

    fn many(db: &Db, id: i64, source: &str, list: &[(&str, &str, Option<&str>)]) {
        let cs: Vec<_> = list.iter().map(|(i, n, v)| chapter(i, n, *v)).collect();
        db.replace_novel_chapters(id, source, "en", &cs).unwrap();
    }

    #[test]
    fn marks_and_cascade_only_touch_the_shown_source() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("chapter")).unwrap();
        many(&db, id, "a", &[("a1", "1", None), ("a2", "2", None)]);
        many(&db, id, "b", &[("b1", "1", None), ("b2", "2", None), ("b3", "3", None)]);
        db.mark_novel_chapter_read(id, "2", ORDER, &en()).unwrap();
        let mut read = db.novel_read_numbers(id).unwrap();
        read.sort();
        assert_eq!(read, ["1", "2"]); // b's chapter 3 is not in the shown list
        assert!(db.mark_novel_chapter_read(id, "3", ORDER, &en()).is_err());
    }

    #[test]
    fn volumes_use_only_the_shown_source() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("volume")).unwrap();
        many(&db, id, "a", &[("a1", "1", Some("1")), ("a2", "2", Some("1"))]);
        // b is never shown, its volume 2 chapter must not block volume 1.
        many(&db, id, "b", &[("b9", "9", Some("2"))]);
        assert_eq!(db.mark_novel_chapter_read(id, "2", ORDER, &en()).unwrap().read, 1);
    }

    #[test]
    fn an_unknown_number_is_rejected_and_an_equal_one_stores_the_rows_own_string() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("chapter")).unwrap();
        many(&db, id, "a", &[("a1", "1", None), ("a3", "3", None)]);
        assert!(db.mark_novel_chapter_read(id, "2", ORDER, &en()).is_err());
        db.mark_novel_chapter_read(id, "03", ORDER, &en()).unwrap();
        db.mark_novel_chapter_read(id, "3.0", ORDER, &en()).unwrap();
        let mut read = db.novel_read_numbers(id).unwrap();
        read.sort();
        assert_eq!(read, ["1", "3"]);
    }

    #[test]
    fn lowering_the_counter_drops_the_marks_above_it() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("chapter")).unwrap();
        let list: Vec<_> = (1..=10).map(|n| (format!("c{n}"), n.to_string())).collect();
        let cs: Vec<_> = list.iter().map(|(i, n)| chapter(i, n, None)).collect();
        db.replace_novel_chapters(id, "a", "en", &cs).unwrap();
        db.mark_novel_chapter_read(id, "10", ORDER, &en()).unwrap();
        db.set_novel_read(id, 3).unwrap();
        assert_eq!(db.novel_read_numbers(id).unwrap().len(), 3);
        assert_eq!(db.mark_novel_chapter_read(id, "5", ORDER, &en()).unwrap().read, 5);
    }

    #[test]
    fn volume_unit_without_volumes_is_an_error_and_marks_nothing() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("volume")).unwrap();
        many(&db, id, "a", &[("a1", "1", None)]);
        assert!(db.mark_novel_chapter_read(id, "1", ORDER, &en()).is_err());
        assert!(db.novel_read_numbers(id).unwrap().is_empty());
    }

    #[test]
    fn an_empty_list_keeps_the_cache() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        many(&db, id, "a", &[("a1", "1", None)]);
        db.replace_novel_chapters(id, "a", "en", &[]).unwrap();
        assert_eq!(db.novel_chapter_rows(id).unwrap().len(), 1);
    }

    #[test]
    fn relinking_a_never_blocked_source_keeps_a_manual_match() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_manga_followed(id, true).unwrap();
        assert!(db.set_manual_novel_source_match(id, "s", "x", 5).unwrap());
        db.set_novel_source_blocked(id, "s", false).unwrap();
        let l = &db.novel_source_links(id).unwrap()[0];
        assert_eq!(l.source_manga_id.as_deref(), Some("x"));
        assert!(l.manual && l.searched_at == Some(5));
        // A real 1 -> 0 flip resets the entry.
        db.set_novel_source_blocked(id, "s", true).unwrap();
        db.set_novel_source_blocked(id, "s", false).unwrap();
        assert_eq!(db.novel_source_links(id).unwrap()[0].source_manga_id, None);
    }

    #[test]
    fn another_language_neither_cascades_nor_blocks_volumes() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("volume")).unwrap();
        many(&db, id, "a", &[("a1", "1", Some("1")), ("a2", "2", Some("1"))]);
        let es = [chapter("e1", "1", Some("1")), chapter("e2", "2", Some("2")), chapter("e3", "3", Some("2"))];
        db.replace_novel_chapters(id, "b", "es", &es).unwrap();
        // "2" resolves to the first language (en); es chapter 3 stays unread.
        assert_eq!(db.mark_novel_chapter_read(id, "2", ORDER, &en()).unwrap().read, 1);
        let mut read = db.novel_read_numbers(id).unwrap();
        read.sort();
        assert_eq!(read, ["1", "2"]);
        // Reading on in es counts the es volumes only.
        assert_eq!(db.mark_novel_chapter_read(id, "3", ORDER, &["es".to_string()]).unwrap().read, 2);
    }

    #[test]
    fn order_and_cascade_follow_position_not_the_parsed_number() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("chapter")).unwrap();
        many(&db, id, "a", &[("c1", "1", None), ("c2", "2", None), ("s", "Side Story", None), ("c3", "3", None)]);
        // "Side Story" sorts as position+1 = 3, tying with chapter "3": it must not mark it.
        assert_eq!(db.mark_novel_chapter_read(id, "Side Story", ORDER, &en()).unwrap().read, 3);
        let mut read = db.novel_read_numbers(id).unwrap();
        read.sort();
        assert_eq!(read, ["1", "2", "Side Story"]);
        assert_eq!(db.mark_novel_chapter_read(id, "3", ORDER, &en()).unwrap().read, 4);
        // Lowering the counter keeps the first N rows by position, side story included.
        db.set_novel_read(id, 3).unwrap();
        let mut read = db.novel_read_numbers(id).unwrap();
        read.sort();
        assert_eq!(read, ["1", "2", "Side Story"]);
        db.set_novel_read(id, 2).unwrap();
        assert_eq!(db.novel_read_numbers(id).unwrap().len(), 2);
    }

    #[test]
    fn a_volume_prune_covers_chapters_without_a_volume() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        db.set_novel_unit(id, Some("volume")).unwrap();
        many(&db, id, "a", &[("c1", "1", Some("1")), ("c2", "2", Some("2")), ("c3", "3", None), ("c4", "4", Some("3"))]);
        db.mark_novel_chapter_read(id, "4", ORDER, &en()).unwrap();
        db.set_novel_read(id, 1).unwrap();
        // Chapter 3 has no volume: it follows chapter 2 (volume 2) and goes with it.
        assert_eq!(db.novel_read_numbers(id).unwrap(), ["1"]);
    }

    #[test]
    fn an_unchosen_unit_falls_back_to_chapters_when_the_list_has_no_volumes() {
        let (db, ids) = db_with_novels(1);
        let id = ids[0];
        many(&db, id, "a", &[("c1", "1", None), ("c2", "2", None)]);
        let p = db.mark_novel_chapter_read(id, "2", ORDER, &en()).unwrap();
        assert_eq!((p.read, p.unit.as_str()), (2, "chapter"));
    }

    #[test]
    fn a_refused_manual_pick_changes_nothing() {
        let (db, ids) = db_with_novels(2);
        db.set_manga_followed(ids[0], true).unwrap();
        db.set_manga_followed(ids[1], true).unwrap();
        assert!(db.set_manual_novel_source_match(ids[0], "s", "x", 1).unwrap());
        assert!(!db.set_manual_novel_source_match(ids[1], "s", "x", 2).unwrap());
        assert!(db.novel_source_links(ids[1]).unwrap().is_empty());
        assert_eq!(db.novel_source_links(ids[0]).unwrap()[0].source_manga_id.as_deref(), Some("x"));
    }

    #[test]
    fn forgetting_needs_the_id_that_was_fetched() {
        let (db, ids) = db_with_novels(1);
        db.save_novel_source_match(ids[0], "t", Some("y"), 1).unwrap();
        assert!(!db.forget_novel_source_match(ids[0], "t", "other").unwrap());
        assert!(db.forget_novel_source_match(ids[0], "t", "y").unwrap());
    }

    #[test]
    fn the_chapter_fallback_needs_a_fresh_counter_and_no_volumes_anywhere() {
        let (db, ids) = db_with_novels(2);
        // A counter already running (in volumes) refuses and writes nothing.
        let id = ids[0];
        many(&db, id, "a", &[("c1", "1", None), ("c2", "2", None)]);
        db.set_novel_read(id, 1).unwrap();
        assert!(db.mark_novel_chapter_read(id, "2", ORDER, &en()).is_err());
        assert!(db.novel_read_numbers(id).unwrap().is_empty());
        assert!(!db.novel_progress(id).unwrap().unwrap().unit_chosen);
        // A volume-bearing list that is not the shown one also refuses, unit untouched.
        let id = ids[1];
        many(&db, id, "a", &[("c1", "1", None)]);
        many(&db, id, "b", &[("b1", "1", Some("1"))]);
        assert!(db.mark_novel_chapter_read(id, "1", ORDER, &en()).is_err());
        assert!(db.novel_read_numbers(id).unwrap().is_empty());
        assert!(!db.novel_progress(id).unwrap().unwrap().unit_chosen);
    }
}
