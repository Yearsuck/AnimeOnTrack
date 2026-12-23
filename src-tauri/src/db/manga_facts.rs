//! AniList facts kept only for the manga statistics (tags, authors, first year,
//! popularity, chapter total), plus the details an imported title may lack.

use super::Db;
use anyhow::Result;
use rusqlite::params;

/// Facts older than this are asked for again: a series ends, popularity moves.
const REFRESH_AFTER_DAYS: i64 = 14;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct MangaFacts {
    pub anilist_id: i64,
    pub status: Option<String>,
    pub format: Option<String>,
    pub country: Option<String>,
    pub cover_url: Option<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub authors: Vec<String>,
    pub start_year: Option<i64>,
    pub popularity: Option<i64>,
    pub chapters: Option<i64>,
}

impl Db {
    /// AniList ids of the titles the statistics count (followed, or with something read)
    /// whose facts were never asked for or are old; never-asked first.
    pub fn manga_needing_facts(&self) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT anilist_id FROM manga
             WHERE (facts_checked_at IS NULL OR facts_checked_at < datetime('now', ?1))
               AND (followed=1 OR novel_read>0
                    OR EXISTS (SELECT 1 FROM manga_progress p WHERE p.manga_id=manga.id AND p.read_at IS NOT NULL))
             ORDER BY facts_checked_at IS NOT NULL, facts_checked_at, id",
        )?;
        let ids = stmt
            .query_map([format!("-{REFRESH_AFTER_DAYS} days")], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// Store one answered batch. `asked` ids AniList left out are marked as checked too, so a
    /// deleted entry is not asked for on every refresh. The publishing status follows AniList;
    /// country, format, cover and genres only fill what is missing.
    pub fn store_manga_facts(&self, asked: &[i64], facts: &[MangaFacts]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for f in facts {
            let list = |v: &[String]| serde_json::to_string(v);
            self.conn.execute(
                "UPDATE manga SET status=COALESCE(?2, status), format=COALESCE(format, ?3),
                    country=COALESCE(country, ?4), cover_url=COALESCE(cover_url, ?5),
                    genres=CASE WHEN genres='[]' THEN ?6 ELSE genres END,
                    tags=?7, authors=?8, start_year=?9, popularity=?10, chapters_total=?11
                 WHERE anilist_id=?1",
                params![
                    f.anilist_id,
                    f.status,
                    f.format,
                    f.country,
                    f.cover_url,
                    list(&f.genres)?,
                    list(&f.tags)?,
                    list(&f.authors)?,
                    f.start_year,
                    f.popularity,
                    f.chapters.filter(|n| *n > 0),
                ],
            )?;
        }
        for id in asked {
            self.conn.execute("UPDATE manga SET facts_checked_at=datetime('now') WHERE anilist_id=?1", [id])?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::manga::NewManga;

    fn title(db: &Db, anilist_id: i64, country: Option<&str>) -> i64 {
        db.upsert_manga(&NewManga {
            anilist_id,
            title: format!("T{anilist_id}"),
            title_native: None,
            cover_url: None,
            country: country.map(Into::into),
            status: Some("RELEASING".into()),
        })
        .unwrap()
    }

    #[test]
    fn asks_for_followed_and_read_titles_once_until_they_are_old() {
        let db = Db::open(":memory:").unwrap();
        let a = title(&db, 1, None);
        let b = title(&db, 2, None);
        title(&db, 3, None);
        db.set_manga_followed(a, true).unwrap();
        db.set_manga_read_cascade(b, "1", true).unwrap();
        assert_eq!(db.manga_needing_facts().unwrap(), vec![1, 2]);
        db.store_manga_facts(&[1, 2], &[]).unwrap();
        assert!(db.manga_needing_facts().unwrap().is_empty(), "a title AniList lacks is not asked again");
        db.conn.execute("UPDATE manga SET facts_checked_at=datetime('now','-15 days') WHERE id=?1", [a]).unwrap();
        assert_eq!(db.manga_needing_facts().unwrap(), vec![1]);
    }

    #[test]
    fn fills_what_is_missing_and_updates_the_publishing_status() {
        let db = Db::open(":memory:").unwrap();
        let known = title(&db, 1, Some("KR"));
        let imported = title(&db, 2, None);
        db.set_manga_details(known, &["Action".into()], Some("MANGA")).unwrap();
        let facts = |id| MangaFacts {
            anilist_id: id,
            status: Some("FINISHED".into()),
            format: Some("NOVEL".into()),
            country: Some("JP".into()),
            genres: vec!["Drama".into()],
            tags: vec!["Isekai".into()],
            chapters: Some(0),
            ..Default::default()
        };
        db.store_manga_facts(&[1, 2], &[facts(1), facts(2)]).unwrap();
        let known = db.get_manga(known).unwrap().unwrap();
        assert_eq!((known.country.as_deref(), known.format.as_deref()), (Some("KR"), Some("MANGA")));
        assert_eq!((known.genres, known.status.as_deref()), (vec!["Action".to_string()], Some("FINISHED")));
        let imported = db.get_manga(imported).unwrap().unwrap();
        assert_eq!((imported.country.as_deref(), imported.format.as_deref()), (Some("JP"), Some("NOVEL")));
        assert_eq!(imported.genres, ["Drama"]);
        let total: Option<i64> =
            db.conn.query_row("SELECT chapters_total FROM manga WHERE anilist_id=2", [], |r| r.get(0)).unwrap();
        assert_eq!(total, None, "AniList's 0 means unknown");
    }
}
