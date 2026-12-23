//! Which entry of each chapter source a followed manga is, and the AniList titles used
//! to find it there.

use super::Db;
use anyhow::Result;
use rusqlite::{params, OptionalExtension};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceLink {
    pub source: String,
    /// `None`: searched and not there, or never matched.
    pub source_manga_id: Option<String>,
    pub searched_at: Option<i64>,
    /// The user unlinked this source from the title: never search or read it.
    pub blocked: bool,
    pub last_failed_at: Option<i64>,
    /// The user picked this entry by hand: automatic rules never drop it.
    pub manual: bool,
}

impl Db {
    pub fn manga_source_links(&self, manga_id: i64) -> Result<Vec<SourceLink>> {
        let mut stmt = self.conn.prepare(
            "SELECT source, source_manga_id, searched_at, blocked, last_failed_at, manual
             FROM manga_source_links WHERE manga_id=?1",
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
    pub fn save_manga_source_match(&self, manga_id: i64, source: &str, id: Option<&str>, now: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO manga_source_links (manga_id, source, source_manga_id, searched_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(manga_id, source) DO UPDATE SET source_manga_id=excluded.source_manga_id,
                searched_at=excluded.searched_at, last_failed_at=NULL, manual=0",
            params![manga_id, source, id, now],
        )?;
        Ok(())
    }

    /// Take the entry `source_manga_id` of a title-matched source for `manga_id`.
    /// `false` when another followed title already holds it: chapter ids are unique per
    /// source, so a second title would get no chapters. An unfollowed holder is
    /// released (its link and that source's chapters go; it searches again if followed).
    pub fn claim_manga_source(&self, manga_id: i64, source: &str, source_manga_id: &str) -> Result<bool> {
        let holders: Vec<(i64, bool)> = self
            .conn
            .prepare(
                "SELECT l.manga_id, m.followed FROM manga_source_links l JOIN manga m ON m.id=l.manga_id
                 WHERE l.source=?1 AND l.source_manga_id=?2 AND l.manga_id<>?3",
            )?
            .query_map(params![source, source_manga_id, manga_id], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)))?
            .collect::<rusqlite::Result<_>>()?;
        if holders.iter().any(|(_, followed)| *followed) {
            return Ok(false);
        }
        let holders_ids = holders.clone();
        let tx = self.conn.unchecked_transaction()?;
        for (holder, _) in holders {
            self.conn.execute(
                "UPDATE manga_source_links SET source_manga_id=NULL, searched_at=NULL
                 WHERE manga_id=?1 AND source=?2",
                params![holder, source],
            )?;
            self.conn
                .execute("DELETE FROM manga_chapters WHERE manga_id=?1 AND source=?2", params![holder, source])?;
        }
        if source == "mangadex" {
            for (holder, _) in &holders_ids {
                self.conn.execute("UPDATE manga SET mangadex_id=NULL WHERE id=?1", [holder])?;
            }
        }
        tx.commit()?;
        Ok(true)
    }

    /// The stored entry of `source` no longer exists there (it answered 404): forget it so
    /// the next refresh searches the source again instead of asking for it for ever, and
    /// drop its chapters. An entry the user picked by hand is never forgotten.
    /// Returns whether it was.
    pub fn forget_manga_source_match(&self, manga_id: i64, source: &str) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let changed = self.conn.execute(
            "UPDATE manga_source_links SET source_manga_id=NULL, searched_at=NULL
             WHERE manga_id=?1 AND source=?2 AND blocked=0 AND manual=0",
            params![manga_id, source],
        )?;
        if changed > 0 {
            if source == "mangadex" {
                self.conn.execute("UPDATE manga SET mangadex_id=NULL WHERE id=?1", [manga_id])?;
            }
            self.prune_manga_chapters(manga_id, source, &[])?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    /// The user picked `source_manga_id` as the entry of `source` for this title.
    /// `false` when another followed title already holds it (see [`Self::claim_manga_source`]).
    /// Choosing links the source again if it was unlinked, and drops the chapters of the
    /// entry it replaces.
    pub fn set_manual_source_match(&self, manga_id: i64, source: &str, source_manga_id: &str, now: i64) -> Result<bool> {
        if !self.claim_manga_source(manga_id, source, source_manga_id)? {
            return Ok(false);
        }
        let tx = self.conn.unchecked_transaction()?;
        self.save_manga_source_match(manga_id, source, Some(source_manga_id), now)?;
        self.conn.execute(
            "UPDATE manga_source_links SET blocked=0, manual=1 WHERE manga_id=?1 AND source=?2",
            params![manga_id, source],
        )?;
        if source == "mangadex" {
            self.set_manga_source_id(manga_id, source_manga_id)?;
        }
        self.prune_manga_chapters(manga_id, source, &[])?;
        tx.commit()?;
        Ok(true)
    }

    /// Record the outcome of asking one source: `failed_at` is `None` when it answered.
    pub fn mark_manga_source(&self, manga_id: i64, source: &str, failed_at: Option<i64>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO manga_source_links (manga_id, source, last_failed_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(manga_id, source) DO UPDATE SET last_failed_at=excluded.last_failed_at",
            params![manga_id, source, failed_at],
        )?;
        Ok(())
    }

    /// Unlinking removes that source's chapters (reading progress stays, it is keyed by
    /// number). Linking again forgets the match so the next refresh searches anew.
    pub fn set_manga_source_blocked(&self, manga_id: i64, source: &str, blocked: bool) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute(
            "INSERT INTO manga_source_links (manga_id, source, blocked) VALUES (?1, ?2, ?3)
             ON CONFLICT(manga_id, source) DO UPDATE SET blocked=excluded.blocked,
                source_manga_id=NULL, searched_at=NULL, last_failed_at=NULL, manual=0",
            params![manga_id, source, blocked as i64],
        )?;
        if blocked {
            self.conn.execute(
                "DELETE FROM manga_chapters WHERE manga_id=?1 AND source=?2",
                params![manga_id, source],
            )?;
            if source == "mangadex" {
                self.conn.execute("UPDATE manga SET mangadex_id=NULL WHERE id=?1", [manga_id])?;
            }
        } else {
            self.conn.execute("UPDATE manga SET last_checked_at=NULL WHERE id=?1", [manga_id])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Search every miss again, once per matcher `version`: a better matcher can find what an
    /// older one did not.
    pub fn reopen_manga_misses(&self, version: i64) -> Result<()> {
        const DONE: &str = "manga_matcher_version";
        if self.get_setting(DONE)?.is_some_and(|v| v.parse::<i64>().is_ok_and(|v| v >= version)) {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute("UPDATE manga_source_links SET searched_at=NULL WHERE source_manga_id IS NULL", [])?;
        self.set_setting(DONE, &version.to_string())?;
        tx.commit()?;
        Ok(())
    }

    /// The titles AniList knows a manga by; `None` when they have not been fetched.
    pub fn manga_search_titles(&self, manga_id: i64) -> Result<Option<Vec<String>>> {
        let json: Option<Option<String>> = self
            .conn
            .query_row("SELECT search_titles FROM manga WHERE id=?1", [manga_id], |r| r.get(0))
            .optional()?;
        Ok(json.flatten().and_then(|j| serde_json::from_str(&j).ok()))
    }

    /// New titles can match where the old ones did not, so misses are searched again.
    pub fn set_manga_search_titles(&self, manga_id: i64, titles: &[String]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute(
            "UPDATE manga SET search_titles=?1 WHERE id=?2",
            params![serde_json::to_string(titles)?, manga_id],
        )?;
        self.conn.execute(
            "UPDATE manga_source_links SET searched_at=NULL WHERE manga_id=?1 AND source_manga_id IS NULL",
            [manga_id],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::manga::{NewChapter, NewManga};

    fn db_with_manga() -> (Db, i64) {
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

    fn chapter(source: &str, id: &str) -> NewChapter {
        NewChapter {
            number: "1".into(),
            language: "en".into(),
            source: source.into(),
            source_chapter_id: id.into(),
            group_name: None,
            external_url: None,
            published_at: None,
        }
    }

    #[test]
    fn unlinking_drops_only_that_sources_chapters() {
        let (db, id) = db_with_manga();
        db.upsert_manga_chapters(id, &[chapter("mangadex", "a"), chapter("atsumaru", "b")]).unwrap();
        db.save_manga_source_match(id, "atsumaru", Some("x"), 10).unwrap();

        db.set_manga_source_blocked(id, "atsumaru", true).unwrap();

        let left: Vec<String> = db.list_manga_chapters(id).unwrap().into_iter().map(|c| c.source).collect();
        assert_eq!(left, ["mangadex"]);
        let link = &db.manga_source_links(id).unwrap()[0];
        assert!(link.blocked);
        assert_eq!(link.source_manga_id, None);

        db.set_manga_source_blocked(id, "atsumaru", false).unwrap();
        assert!(!db.manga_source_links(id).unwrap()[0].blocked);
    }

    #[test]
    fn an_entry_goes_to_one_followed_title_at_a_time() {
        let (db, first) = db_with_manga();
        let second = db
            .upsert_manga(&NewManga {
                anilist_id: 2,
                title: "B".into(),
                title_native: None,
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap();
        db.set_manga_followed(first, true).unwrap();
        db.set_manga_followed(second, true).unwrap();
        assert!(db.claim_manga_source(first, "atsumaru", "x").unwrap());
        db.save_manga_source_match(first, "atsumaru", Some("x"), 10).unwrap();
        db.upsert_manga_chapters(first, &[chapter("atsumaru", "b")]).unwrap();

        assert!(!db.claim_manga_source(second, "atsumaru", "x").unwrap());
        assert!(db.claim_manga_source(second, "atsumaru", "y").unwrap());

        db.set_manga_followed(first, false).unwrap();
        assert!(db.claim_manga_source(second, "atsumaru", "x").unwrap());
        assert_eq!(db.manga_source_links(first).unwrap()[0].source_manga_id, None);
        assert!(db.list_manga_chapters(first).unwrap().is_empty());
    }

    #[test]
    fn a_forgotten_match_is_searched_again_at_once() {
        let (db, id) = db_with_manga();
        db.save_manga_source_match(id, "atsumaru", Some("x"), 10).unwrap();
        db.set_manga_source_id(id, "dex").unwrap();
        db.save_manga_source_match(id, "mangadex", Some("dex"), 10).unwrap();

        db.upsert_manga_chapters(id, &[chapter("atsumaru", "b")]).unwrap();
        assert!(db.forget_manga_source_match(id, "atsumaru").unwrap());
        assert!(db.forget_manga_source_match(id, "mangadex").unwrap());
        assert!(db.list_manga_chapters(id).unwrap().is_empty(), "its chapters go with it");

        let links = db.manga_source_links(id).unwrap();
        for link in &links {
            assert_eq!((&link.source_manga_id, link.searched_at), (&None, None), "{}", link.source);
        }
        assert_eq!(db.get_manga(id).unwrap().unwrap().mangadex_id, None);
    }

    #[test]
    fn a_manual_pick_links_again_replaces_chapters_and_respects_other_followed_titles() {
        let (db, first) = db_with_manga();
        let second = db
            .upsert_manga(&NewManga {
                anilist_id: 2,
                title: "B".into(),
                title_native: None,
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap();
        db.set_manga_followed(first, true).unwrap();
        db.set_manga_followed(second, true).unwrap();
        db.save_manga_source_match(first, "atsumaru", Some("old"), 10).unwrap();
        db.upsert_manga_chapters(first, &[chapter("atsumaru", "old-1")]).unwrap();
        db.set_manga_source_blocked(first, "atsumaru", true).unwrap();

        assert!(db.set_manual_source_match(first, "atsumaru", "new", 20).unwrap());

        let link = &db.manga_source_links(first).unwrap()[0];
        assert_eq!((link.blocked, link.source_manga_id.as_deref(), link.searched_at), (false, Some("new"), Some(20)));
        assert!(db.list_manga_chapters(first).unwrap().is_empty());
        assert!(!db.set_manual_source_match(second, "atsumaru", "new", 30).unwrap(), "held by a followed title");
        assert!(db.manga_source_links(second).unwrap().is_empty());
    }

    #[test]
    fn a_manual_match_survives_forgetting_until_a_search_or_an_unlink_replaces_it() {
        let (db, id) = db_with_manga();
        assert!(db.set_manual_source_match(id, "atsumaru", "x", 5).unwrap());
        assert!(db.manga_source_links(id).unwrap()[0].manual);

        assert!(!db.forget_manga_source_match(id, "atsumaru").unwrap());
        assert_eq!(db.manga_source_links(id).unwrap()[0].source_manga_id.as_deref(), Some("x"));

        db.save_manga_source_match(id, "atsumaru", Some("y"), 6).unwrap();
        assert!(!db.manga_source_links(id).unwrap()[0].manual, "an automatic match is not manual");

        db.set_manual_source_match(id, "atsumaru", "z", 7).unwrap();
        db.set_manga_source_blocked(id, "atsumaru", true).unwrap();
        db.set_manga_source_blocked(id, "atsumaru", false).unwrap();
        assert!(!db.manga_source_links(id).unwrap()[0].manual);
    }

    #[test]
    fn a_manual_mangadex_pick_sets_the_title_entry() {
        let (db, id) = db_with_manga();
        assert!(db.set_manual_source_match(id, "mangadex", "dex-1", 5).unwrap());
        assert_eq!(db.get_manga(id).unwrap().unwrap().mangadex_id.as_deref(), Some("dex-1"));
    }

    #[test]
    fn a_new_matcher_reopens_misses_once() {
        let (db, id) = db_with_manga();
        let searched = || db.manga_source_links(id).unwrap()[0].searched_at;
        db.save_manga_source_match(id, "atsumaru", None, 10).unwrap();
        db.reopen_manga_misses(2).unwrap();
        assert_eq!(searched(), None);
        db.save_manga_source_match(id, "atsumaru", None, 20).unwrap();
        db.reopen_manga_misses(2).unwrap();
        assert_eq!(searched(), Some(20));
    }

    #[test]
    fn new_titles_reopen_misses_but_not_matches() {
        let (db, id) = db_with_manga();
        db.save_manga_source_match(id, "atsumaru", None, 10).unwrap();
        db.save_manga_source_match(id, "mangaoni", Some("manga/a"), 10).unwrap();
        assert_eq!(db.manga_search_titles(id).unwrap(), None);

        db.set_manga_search_titles(id, &["B".to_string()]).unwrap();

        assert_eq!(db.manga_search_titles(id).unwrap(), Some(vec!["B".to_string()]));
        let links = db.manga_source_links(id).unwrap();
        let searched = |s: &str| links.iter().find(|l| l.source == s).unwrap().searched_at;
        assert_eq!(searched("atsumaru"), None);
        assert_eq!(searched("mangaoni"), Some(10));
    }
}
