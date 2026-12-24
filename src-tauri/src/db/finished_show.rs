//! The moment a show ends: every episode AniList gives it has been seen, and no more are coming.

use super::*;
use crate::db::extras::RelatedAnime;

/// What the card at the end of a show needs.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FinishedShow {
    pub series_id: i64,
    pub title: String,
    pub cover_url: Option<String>,
    pub episodes: i64,
    /// From the first episode marked to now; left out when they were all marked on one day.
    pub days: Option<i64>,
    pub user_score: Option<f64>,
    /// The season after it, when it is out and has not been watched.
    pub sequel: Option<RelatedAnime>,
}

impl Db {
    /// The number of episodes of a show whose last one is seen on any site of `sids`, else `None`.
    /// The catalogue can still say "releasing" on the day of the last one, so that counts too. A site
    /// with episodes past the total means the total is not the end (a stale one, or a season that
    /// goes on counting): nothing is said then.
    pub fn finished_total(&self, sids: &[i64]) -> Result<Option<i64>> {
        let now = chrono::Utc::now().timestamp();
        let mut finished = None;
        for &sid in sids {
            let total: Option<i64> = self
                .conn
                .query_row(
                    "SELECT c.episodes FROM series s JOIN anilist_catalog c ON c.id = s.anilist_id
                     WHERE s.id = ?1 AND c.status IN ('FINISHED', 'RELEASING') AND c.episodes > 0",
                    [sid],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(total) = total else { continue };
            let align = self.row_align(sid, now)?;
            let mut stmt = self.conn.prepare_cached("SELECT number, seen FROM episodes WHERE series_id = ?1")?;
            let episodes = stmt.query_map([sid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?;
            for episode in episodes {
                let (number, seen) = episode?;
                let Some(n) = parse_ep_number(&number).and_then(|n| align.to_canonical(n)) else { continue };
                if n >= (total + 1) as f64 {
                    return Ok(None);
                }
                if seen && n >= total as f64 {
                    finished = Some(total);
                }
            }
        }
        Ok(finished)
    }

    /// The card for a show that has just ended, `None` when it has not.
    pub fn finished_show(&self, series_id: i64, sids: &[i64]) -> Result<Option<FinishedShow>> {
        let Some(episodes) = self.finished_total(sids)? else { return Ok(None) };
        let (title, cover_url, anilist_id): (String, Option<String>, Option<i64>) = self.conn.query_row(
            "SELECT COALESCE(c.title, s.title), COALESCE(c.cover_url, s.cover_url), s.anilist_id
             FROM series s LEFT JOIN anilist_catalog c ON c.id = s.anilist_id WHERE s.id = ?1",
            [series_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let mut days = None;
        for &sid in sids {
            let since: Option<i64> = self.conn.query_row(
                "SELECT CAST(julianday('now') - julianday(MIN(seen_at)) AS INTEGER) FROM episodes WHERE series_id = ?1 AND seen = 1",
                [sid],
                |r| r.get(0),
            )?;
            days = days.max(since.filter(|d| *d > 0));
        }
        Ok(Some(FinishedShow {
            series_id,
            title,
            cover_url,
            episodes,
            days,
            user_score: self.get_series_review(series_id)?.user_score,
            sequel: match anilist_id {
                Some(id) => self.unwatched_sequel(id)?,
                None => None,
            },
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_support::*;

    /// A show of `total` episodes, with as many on the site, linked to AniList id 7.
    fn show(status: &str, total: i64) -> (Db, i64) {
        let db = Db::open(":memory:").unwrap();
        let source = db.upsert_source("A", "https://a", "tioanime").unwrap();
        let mut c = catalog_anime_full(7, "Show", &["Drama"], "TV", Some(total), None);
        c.status = Some(status.into());
        db.upsert_catalog_anime(&c, 0).unwrap();
        let sid = db.upsert_series(source, &mk_airing("show", "Show", None)).unwrap();
        db.set_anilist_id(sid, 7).unwrap();
        for n in 1..=total {
            db.insert_episode(&crate::models::Episode {
                id: 0, series_id: sid, number: n.to_string(), title: None, url: format!("https://a/{n}"),
                released_at: None, seen: false, download_path: None, download_status: None,
            })
            .unwrap();
        }
        (db, sid)
    }

    #[test]
    fn a_show_ends_with_its_last_episode_and_not_before() {
        let (db, sid) = show("FINISHED", 3);
        assert_eq!(db.finished_show(sid, &[sid]).unwrap(), None);
        db.set_seen_cascade(sid, "2", true).unwrap();
        assert_eq!(db.finished_show(sid, &[sid]).unwrap(), None);
        db.set_seen_cascade(sid, "3", true).unwrap();
        let card = db.finished_show(sid, &[sid]).unwrap().unwrap();
        assert_eq!((card.title.as_str(), card.episodes, card.days), ("Show", 3, None));
        db.set_seen_cascade(sid, "3", false).unwrap();
        assert_eq!(db.finished_show(sid, &[sid]).unwrap(), None);
    }

    #[test]
    fn the_last_episode_ends_a_show_the_catalogue_still_calls_releasing() {
        let (db, sid) = show("RELEASING", 3);
        db.set_seen_cascade(sid, "2", true).unwrap();
        assert_eq!(db.finished_show(sid, &[sid]).unwrap(), None);
        db.set_seen_cascade(sid, "3", true).unwrap();
        assert!(db.finished_show(sid, &[sid]).unwrap().is_some());
    }

    #[test]
    fn a_site_with_more_episodes_than_the_total_says_nothing() {
        let (db, sid) = show("FINISHED", 5);
        db.conn.execute("UPDATE anilist_catalog SET episodes = 3 WHERE id = 7", []).unwrap();
        db.set_seen_cascade(sid, "3", true).unwrap();
        assert_eq!(db.finished_show(sid, &[sid]).unwrap(), None, "episodes 4 and 5 are waiting");
        db.set_seen_cascade(sid, "5", true).unwrap();
        assert_eq!(db.finished_show(sid, &[sid]).unwrap(), None);
    }

    #[test]
    fn it_counts_the_days_and_offers_the_season_after_it_until_it_is_watched() {
        let (db, sid) = show("FINISHED", 2);
        for (id, title, status, start) in
            [(8, "Show 2", "FINISHED", 200), (9, "Show: the film", "FINISHED", 100), (10, "Show 3", "NOT_YET_RELEASED", 50)]
        {
            let mut c = catalog_anime_full(id, title, &["Drama"], if id == 9 { "MOVIE" } else { "TV" }, Some(12), None);
            c.status = Some(status.into());
            c.start_date = Some(start);
            db.upsert_catalog_anime(&c, id).unwrap();
            db.conn
                .execute("INSERT INTO anilist_catalog_relations VALUES (7, ?1, 'SEQUEL')", [id])
                .unwrap();
        }
        db.set_seen_cascade(sid, "2", true).unwrap();
        db.conn.execute("UPDATE episodes SET seen_at = datetime(seen_at, '-9 days', '-1 hour') WHERE number = '1'", []).unwrap();
        let card = db.finished_show(sid, &[sid]).unwrap().unwrap();
        assert_eq!(card.days, Some(9));
        assert_eq!(card.sequel.unwrap().title, "Show 2", "a season before a film, and only what is out");

        let source = db.upsert_source("A", "https://a", "tioanime").unwrap();
        let second = db.upsert_series(source, &mk_airing("show-2", "Show 2", None)).unwrap();
        db.set_anilist_id(second, 8).unwrap();
        db.set_watched_externally(second, true).unwrap();
        assert_eq!(db.finished_show(sid, &[sid]).unwrap().unwrap().sequel.unwrap().title, "Show: the film");
    }
}
