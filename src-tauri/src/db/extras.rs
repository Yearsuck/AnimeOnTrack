//! Data for the series detail view's info section that the catalog sync does
//! not carry: the site's own synopsis, the AniList description/relations
//! cache, and the "Relacionados" row (related titles joined to the user's own
//! series rows so a card can be opened and marked followed/watched).

use super::*;
use crate::anilist::{MediaExtras, RelatedMedia};
use std::collections::{HashMap, HashSet};

/// Longest site synopsis kept. Real ones are a paragraph or two; this only
/// guards against a selector that matched a whole page of text.
const MAX_SYNOPSIS_CHARS: usize = 4000;

/// More than the longest saga there is; the nearest ones are kept.
const MAX_SAGA: usize = 60;

/// One related title for the detail view.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RelatedAnime {
    pub anilist_id: i64,
    /// AniList's vocabulary as-is (`PREQUEL`, `SIDE_STORY`, ...); the
    /// frontend translates it.
    pub relation_type: String,
    pub title: String,
    pub cover_url: Option<String>,
    pub format: Option<String>,
    pub year: Option<i64>,
    /// Known to be out: AniList says so, or its date has passed.
    pub released: bool,
    pub url: String,
    /// The user's own row for this title (any site), to open it in the
    /// detail view. `None` when the title has never been seen in the app.
    pub series: Option<crate::models::Series>,
    pub followed: bool,
    /// Marked "Ya lo vi" or Completed, or every scraped episode seen.
    pub watched: bool,
}

/// Display order: the watch order first (prequel, sequel), then the parent
/// show and the extras, then the loosely related.
fn relation_rank(relation_type: &str) -> u8 {
    match relation_type {
        "PREQUEL" => 0,
        "SEQUEL" => 1,
        "PARENT" => 2,
        "SIDE_STORY" => 3,
        "SPIN_OFF" => 4,
        "ALTERNATIVE" => 5,
        "SUMMARY" => 6,
        "COMPILATION" => 7,
        "CONTAINS" => 8,
        "CHARACTER" => 9,
        "OTHER" => 10,
        _ => 11,
    }
}

fn year_of(ts: Option<i64>) -> Option<i64> {
    use chrono::Datelike;
    ts.and_then(|t| chrono::DateTime::from_timestamp(t, 0)).map(|d| d.year() as i64)
}

impl Db {
    /// Store the site's synopsis for a series. Blank text is ignored, so a
    /// page whose synopsis selector stopped matching never erases a good one.
    pub fn set_series_synopsis(&self, series_id: i64, synopsis: &str) -> Result<()> {
        let trimmed = synopsis.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let capped: String = trimmed.chars().take(MAX_SYNOPSIS_CHARS).collect();
        self.conn.execute("UPDATE series SET synopsis=?1 WHERE id=?2", (capped, series_id))?;
        Ok(())
    }

    /// The site synopsis of this row, else of a canonical twin on another
    /// site (the same show is often only parsed on one of them).
    pub fn series_synopsis(&self, series_id: i64) -> Result<Option<String>> {
        let own: Option<String> = self
            .conn
            .query_row("SELECT synopsis FROM series WHERE id=?1", [series_id], |r| r.get(0))
            .optional()?
            .flatten();
        if own.is_some() {
            return Ok(own);
        }
        for id in self.canonical_series_ids(series_id)? {
            if id == series_id {
                continue;
            }
            let s: Option<String> =
                self.conn.query_row("SELECT synopsis FROM series WHERE id=?1", [id], |r| r.get(0)).optional()?.flatten();
            if s.is_some() {
                return Ok(s);
            }
        }
        Ok(None)
    }

    /// Id of the site a series row was scraped from (the caller maps it to a
    /// display name).
    pub fn series_site_id(&self, series_id: i64) -> Result<Option<String>> {
        let site_id: Option<String> = self
            .conn
            .query_row(
                "SELECT so.site_id FROM series s JOIN sources so ON so.id = s.source_id WHERE s.id=?1",
                [series_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        Ok(site_id)
    }

    /// Cached AniList extras and when they were fetched (unix seconds).
    pub fn cached_media_extras(&self, anilist_id: i64) -> Result<Option<(MediaExtras, i64)>> {
        type Row = (Option<String>, String, i64, Option<String>);
        let row: Option<Row> = self
            .conn
            .query_row(
                "SELECT description, relations_json, fetched_at, trailer_json FROM anilist_media_extras WHERE anilist_id=?1",
                [anilist_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        Ok(row.map(|(description, json, fetched_at, trailer_json)| {
            let relations: Vec<RelatedMedia> = serde_json::from_str(&json).unwrap_or_default();
            // A row written before the trailer column existed was never asked
            // about trailers: report it as infinitely old so it is refetched
            // (the stale copy still serves if that fails).
            let (trailer, fetched_at) = match trailer_json {
                // Re-validated on read: the value ends up in an iframe URL and a
                // restored backup is as untrusted as the network.
                Some(j) => {
                    let stored: Option<crate::anilist::Trailer> = serde_json::from_str(&j).unwrap_or(None);
                    (stored.and_then(|t| crate::anilist::parse_trailer(Some(t.site), Some(t.id))), fetched_at)
                }
                None => (None, 0),
            };
            (MediaExtras { description, relations, trailer }, fetched_at)
        }))
    }

    /// Cache a fetch result. `None` (AniList has no such title) is stored as
    /// an empty entry so the next open does not ask again.
    pub fn store_media_extras(&self, anilist_id: i64, extras: Option<&MediaExtras>, now: i64) -> Result<()> {
        let (description, relations, trailer) = match extras {
            Some(e) => (e.description.clone(), serde_json::to_string(&e.relations)?, serde_json::to_string(&e.trailer)?),
            None => (None, "[]".to_string(), "null".to_string()),
        };
        self.conn.execute(
            "INSERT INTO anilist_media_extras(anilist_id, description, relations_json, fetched_at, trailer_json) VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(anilist_id) DO UPDATE SET description=excluded.description,
                relations_json=excluded.relations_json, fetched_at=excluded.fetched_at,
                trailer_json=excluded.trailer_json",
            (anilist_id, description, relations, now, trailer),
        )?;
        Ok(())
    }

    /// Related titles of `anilist_id`, and its saga. The related ones: the fetched relation list
    /// (every type) merged with the PREQUEL/SEQUEL edges the catalog sync stored, so the
    /// row still works offline or before the first fetch. Local catalog data
    /// (larger cover, canonical title) wins over the fetched node's, and each
    /// entry is joined to the user's own series rows. Ordered prequel →
    /// sequel → the rest, then by year. What is in the saga is not repeated here.
    pub fn related_titles(
        &self,
        anilist_id: i64,
        fetched: &[RelatedMedia],
    ) -> Result<(Vec<RelatedAnime>, Vec<RelatedAnime>)> {
        let links = self.story_links()?;
        let mut edges: Vec<RelatedMedia> = fetched.to_vec();
        for (id, rel) in links.get(&anilist_id).into_iter().flatten() {
            if !edges.iter().any(|e| e.id == *id) {
                edges.push(unfetched(*id, rel));
            }
        }
        // One entry per title, keeping its most specific relation.
        edges.sort_by_key(|e| relation_rank(&e.relation_type));
        let mut seen_ids = HashSet::new();
        edges.retain(|e| e.id != anilist_id && seen_ids.insert(e.id));
        if edges.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }

        // al:{id} -> member series ids, from the library's identity bridge.
        let mut members: HashMap<i64, Vec<i64>> = HashMap::new();
        for (sid, key) in self.canonical_group_keys()? {
            if let Some(al) = key.strip_prefix("al:").and_then(|n| n.parse::<i64>().ok()) {
                members.entry(al).or_default().push(sid);
            }
        }

        let saga = self.saga(anilist_id, &edges, &links, &members)?;
        edges.retain(|e| !saga.iter().any(|s| s.anilist_id == e.id));
        let mut out = Vec::with_capacity(edges.len());
        for e in edges {
            out.extend(self.related_card(e, &members)?.map(|(card, _)| card));
        }
        out.sort_by(|a, b| {
            relation_rank(&a.relation_type)
                .cmp(&relation_rank(&b.relation_type))
                .then(a.year.unwrap_or(i64::MAX).cmp(&b.year.unwrap_or(i64::MAX)))
                .then(a.anilist_id.cmp(&b.anilist_id))
        });
        Ok((out, saga))
    }

    /// PREQUEL and SEQUEL edges of the catalog, read from both ends: only one of the two titles may
    /// have been synced with its relations.
    fn story_links(&self) -> Result<HashMap<i64, Vec<(i64, &'static str)>>> {
        let mut stmt = self.conn.prepare(
            "SELECT anilist_id, related_id, relation_type FROM anilist_catalog_relations
             WHERE relation_type IN ('PREQUEL', 'SEQUEL')",
        )?;
        let mut links: HashMap<i64, Vec<(i64, &'static str)>> = HashMap::new();
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (from, to): (i64, i64) = (r.get(0)?, r.get(1)?);
            let (there, back) =
                if r.get_ref(2)?.as_str()? == "PREQUEL" { ("PREQUEL", "SEQUEL") } else { ("SEQUEL", "PREQUEL") };
            links.entry(from).or_default().push((to, there));
            links.entry(to).or_default().push((from, back));
        }
        Ok(links)
    }

    /// Everything reachable by going to the prequel or the sequel, the title itself included, in the
    /// order it came out. Empty when it would say no more than the related titles do.
    fn saga(
        &self,
        anilist_id: i64,
        edges: &[RelatedMedia],
        links: &HashMap<i64, Vec<(i64, &'static str)>>,
        members: &HashMap<i64, Vec<i64>>,
    ) -> Result<Vec<RelatedAnime>> {
        let is_story = |e: &&RelatedMedia| matches!(e.relation_type.as_str(), "PREQUEL" | "SEQUEL");
        let mut found = vec![unfetched(anilist_id, "SELF")];
        found.extend(edges.iter().filter(is_story).cloned());
        let mut ids: HashSet<i64> = found.iter().map(|e| e.id).collect();
        let mut next = 0;
        while next < found.len() && found.len() < MAX_SAGA {
            for (id, rel) in links.get(&found[next].id).into_iter().flatten() {
                if ids.insert(*id) {
                    found.push(unfetched(*id, rel));
                }
            }
            next += 1;
        }
        let mut cards = Vec::with_capacity(found.len());
        for e in found.into_iter().take(MAX_SAGA) {
            cards.extend(self.related_card(e, members)?);
        }
        if cards.len() < 3 || !cards.iter().any(|(c, _)| c.anilist_id == anilist_id) {
            return Ok(Vec::new());
        }
        // Without a full date: after the rest, and what is only announced after what is out.
        cards.sort_by_key(|(c, start)| (start.unwrap_or(i64::MAX), !c.released, c.anilist_id));
        Ok(cards.into_iter().map(|(card, _)| card).collect())
    }

    /// The next title of the story that is out and has not been watched, a season before a film.
    pub fn unwatched_sequel(&self, anilist_id: i64) -> Result<Option<RelatedAnime>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT related_id FROM anilist_catalog_relations WHERE anilist_id = ?1 AND relation_type = 'SEQUEL'
             UNION SELECT anilist_id FROM anilist_catalog_relations WHERE related_id = ?1 AND relation_type = 'PREQUEL'",
        )?;
        let ids: Vec<i64> = stmt.query_map([anilist_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let mut out = Vec::new();
        for id in ids {
            let mut rows = self.conn.prepare_cached("SELECT id FROM series WHERE anilist_id = ?1")?;
            let sids: Vec<i64> = rows.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            let card = self.related_card(unfetched(id, "SEQUEL"), &HashMap::from([(id, sids)]))?;
            out.extend(card.filter(|(c, _)| c.released && !c.watched));
        }
        out.sort_by_key(|(c, start)| (c.format.as_deref() != Some("TV"), start.unwrap_or(i64::MAX), c.anilist_id));
        Ok(out.into_iter().next().map(|(card, _)| card))
    }

    /// A related title joined to the catalog and to the user's own rows, with the day it came out.
    /// `None` for a stored edge to a title neither synced nor fetched.
    fn related_card(
        &self,
        e: RelatedMedia,
        members: &HashMap<i64, Vec<i64>>,
    ) -> Result<Option<(RelatedAnime, Option<i64>)>> {
        type LocalRow = (String, Option<String>, Option<String>, Option<i64>, String, Option<String>);
        let local: Option<LocalRow> = self
            .conn
            .prepare_cached("SELECT title, cover_url, format, start_date, url, status FROM anilist_catalog WHERE id=?1")?
            .query_row([e.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .optional()?;
        let (title, cover_url, format, start, url, status) = match local {
            Some((t, c, f, sd, u, st)) => (t, c.or(e.cover_url), f.or(e.format), sd, u, st),
            None => (e.title, e.cover_url, e.format, None, format!("https://anilist.co/anime/{}", e.id), None),
        };
        let released = match status.as_deref() {
            Some("FINISHED" | "RELEASING" | "HIATUS") => true,
            Some(_) => false,
            None => start.is_some_and(|s| s <= chrono::Utc::now().timestamp()),
        };
        if title.trim().is_empty() {
            return Ok(None);
        }

        let mut followed = false;
        let mut watched = false;
        // (followed, seen episodes, -id) picks the row to open.
        let mut best: Option<((bool, i64, i64), i64)> = None;
        for &sid in members.get(&e.id).map(|v| v.as_slice()).unwrap_or(&[]) {
            let (f, w, total, seen): (bool, bool, i64, i64) = self
                .conn
                .prepare_cached(
                    "SELECT s.followed, COALESCE(s.watched_externally, 0) OR COALESCE(s.watch_status, '')='completed',
                            (SELECT COUNT(*) FROM episodes WHERE series_id=s.id),
                            (SELECT COUNT(*) FROM episodes WHERE series_id=s.id AND seen=1)
                     FROM series s WHERE s.id=?1",
                )?
                .query_row([sid], |r| Ok((r.get::<_, i64>(0)? != 0, r.get::<_, i64>(1)? != 0, r.get(2)?, r.get(3)?)))?;
            followed |= f;
            watched |= w || (total > 0 && seen == total);
            let score = (f, seen, -sid);
            if best.is_none_or(|(b, _)| score > b) {
                best = Some((score, sid));
            }
        }
        let series = match best {
            Some((_, sid)) => {
                Some(self.conn.query_row("SELECT * FROM series WHERE id=?1", [sid], Self::row_to_series)?)
            }
            None => None,
        };
        let card = RelatedAnime {
            anilist_id: e.id,
            relation_type: e.relation_type,
            title,
            cover_url,
            format,
            year: year_of(start).or(e.year),
            released,
            url,
            series,
            followed,
            watched,
        };
        Ok(Some((card, start)))
    }
}

/// An edge of the catalog, whose title and cover are read from there.
fn unfetched(id: i64, relation: &str) -> RelatedMedia {
    RelatedMedia { id, relation_type: relation.into(), title: String::new(), cover_url: None, format: None, year: None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anilist::Trailer;
    use crate::db::test_support::*;

    fn rel(id: i64, t: &str, title: &str) -> RelatedMedia {
        RelatedMedia { id, relation_type: t.into(), title: title.into(), cover_url: None, format: Some("TV".into()), year: None }
    }

    #[test]
    fn synopsis_is_stored_trimmed_never_blanked_and_shared_with_a_twin() {
        let db = Db::open(":memory:").unwrap();
        let a = db.upsert_source("AnimeYT", "a", "animeytx").unwrap();
        let b = db.upsert_source("TioAnime", "b", "tioanime").unwrap();
        let sa = db.upsert_series(a, &mk_airing("x-a", "Show X", None)).unwrap();
        let sb = db.upsert_series(b, &mk_airing("x-b", "Show X", None)).unwrap();
        assert_eq!(db.series_synopsis(sa).unwrap(), None);

        db.set_series_synopsis(sa, "  Una historia.  ").unwrap();
        db.set_series_synopsis(sa, "   ").unwrap();
        assert_eq!(db.series_synopsis(sa).unwrap().as_deref(), Some("Una historia."));
        assert_eq!(db.series_synopsis(sb).unwrap().as_deref(), Some("Una historia."), "twin on another site");

        let long: String = "ñ".repeat(MAX_SYNOPSIS_CHARS + 10);
        db.set_series_synopsis(sb, &long).unwrap();
        assert_eq!(db.series_synopsis(sb).unwrap().unwrap().chars().count(), MAX_SYNOPSIS_CHARS);
    }

    #[test]
    fn site_name_comes_from_the_source_site_id() {
        let db = Db::open(":memory:").unwrap();
        let a = db.upsert_source("whatever", "a", "tioanime").unwrap();
        let s = db.upsert_series(a, &mk_airing("x", "X", None)).unwrap();
        assert_eq!(db.series_site_id(s).unwrap().as_deref(), Some("tioanime"));
    }

    #[test]
    fn media_extras_cache_round_trips_and_caches_a_miss() {
        let db = Db::open(":memory:").unwrap();
        assert_eq!(db.cached_media_extras(5).unwrap(), None);
        let e = MediaExtras {
            description: Some("Desc".into()),
            relations: vec![rel(6, "SEQUEL", "Six")],
            trailer: Some(Trailer { site: "youtube".into(), id: "abc123".into() }),
        };
        db.store_media_extras(5, Some(&e), 100).unwrap();
        assert_eq!(db.cached_media_extras(5).unwrap(), Some((e, 100)));
        db.store_media_extras(5, None, 200).unwrap();
        assert_eq!(
            db.cached_media_extras(5).unwrap(),
            Some((MediaExtras { description: None, relations: vec![], trailer: None }, 200))
        );
    }

    #[test]
    fn media_extras_row_without_trailer_answer_is_stale_but_a_confirmed_none_is_not() {
        let db = Db::open(":memory:").unwrap();
        // A confirmed "no trailer" is stored as the JSON string "null" and keeps its age.
        let none = MediaExtras { description: Some("D".into()), relations: vec![], trailer: None };
        db.store_media_extras(7, Some(&none), 500).unwrap();
        let stored: Option<String> =
            db.conn.query_row("SELECT trailer_json FROM anilist_media_extras WHERE anilist_id=7", [], |r| r.get(0)).unwrap();
        assert_eq!(stored.as_deref(), Some("null"));
        assert_eq!(db.cached_media_extras(7).unwrap(), Some((none, 500)));
        // A row from before the column existed (SQL NULL) reads as fetched at 0, so it is refetched.
        db.conn
            .execute(
                "INSERT INTO anilist_media_extras(anilist_id, description, relations_json, fetched_at) VALUES(8, 'Old', '[]', 900)",
                [],
            )
            .unwrap();
        assert_eq!(
            db.cached_media_extras(8).unwrap(),
            Some((MediaExtras { description: Some("Old".into()), relations: vec![], trailer: None }, 0))
        );
        // A stored trailer is re-validated on read (a restored backup is untrusted).
        db.conn
            .execute(
                "INSERT INTO anilist_media_extras(anilist_id, description, relations_json, fetched_at, trailer_json) VALUES(9, NULL, '[]', 900, '{\"site\":\"youtube\",\"id\":\"../x?y\"}')",
                [],
            )
            .unwrap();
        assert_eq!(db.cached_media_extras(9).unwrap().unwrap().0.trailer, None);
    }

    #[test]
    fn related_anime_orders_merges_local_edges_and_marks_the_users_rows() {
        let db = Db::open(":memory:").unwrap();
        // Base 10 with a locally stored PREQUEL edge to 9 (synced) and to 99
        // (never synced, never fetched: dropped).
        let mut base = catalog_anime(10, "Base", &[]);
        base.relations = vec![
            crate::anilist::CatalogRelation { related_id: 9, relation_type: "PREQUEL".into() },
            crate::anilist::CatalogRelation { related_id: 99, relation_type: "PREQUEL".into() },
        ];
        db.upsert_catalog_anime(&base, 0).unwrap();
        let mut prequel = catalog_anime(9, "Base Prequel", &[]);
        prequel.cover_url = Some("https://local/9".into());
        db.upsert_catalog_anime(&prequel, 1).unwrap();

        let src = db.upsert_source("AnimeYT", "a", "animeytx").unwrap();
        let p = db.upsert_series(src, &mk_airing("prequel", "Base Prequel", None)).unwrap();
        db.set_anilist_id(p, 9).unwrap();
        db.set_followed(p, true).unwrap();
        insert_eps_seen_up_to(&db, p, 3, 3);

        let fetched = vec![
            rel(12, "SPIN_OFF", "Spin"),
            rel(11, "SEQUEL", "Base 2"),
            RelatedMedia { cover_url: Some("https://remote/9".into()), ..rel(9, "PREQUEL", "Remote Title") },
            rel(10, "OTHER", "Self loop"),
        ];
        let (out, saga) = db.related_titles(10, &fetched).unwrap();
        assert_eq!(saga.iter().map(|r| r.anilist_id).collect::<Vec<_>>(), vec![9, 10, 11]);
        let ids: Vec<i64> = out.iter().map(|r| r.anilist_id).collect();
        assert_eq!(ids, vec![12]);

        let pre = &saga[0];
        assert_eq!(pre.relation_type, "PREQUEL");
        assert_eq!(pre.title, "Base Prequel", "local catalog title wins");
        assert_eq!(pre.cover_url.as_deref(), Some("https://local/9"));
        assert!(pre.followed && pre.watched);
        // Announced for this year is not out, whatever its date says; Completed is watched.
        db.conn.execute("UPDATE anilist_catalog SET status='NOT_YET_RELEASED', start_date=1 WHERE id=9", []).unwrap();
        db.conn.execute("UPDATE episodes SET seen=0", []).unwrap();
        let card = |db: &Db| db.related_titles(10, &fetched).unwrap().1.into_iter().find(|c| c.anilist_id == 9).unwrap();
        assert_eq!((card(&db).released, card(&db).watched), (false, false));
        db.conn.execute("UPDATE series SET watch_status='completed'", []).unwrap();
        assert!(card(&db).watched);
        assert_eq!(pre.series.as_ref().map(|s| s.id), Some(p));

        let seq = &saga[2];
        assert_eq!(seq.title, "Base 2");
        assert_eq!(seq.url, "https://anilist.co/anime/11");
        assert!(!seq.followed && !seq.watched && seq.series.is_none());
    }

    #[test]
    fn a_saga_is_the_whole_chain_in_the_order_it_came_out() {
        let db = Db::open(":memory:").unwrap();
        // 1 -> 2 -> 3 -> 4, and only some of the edges stored; 4 has no date yet.
        let year = |y: i32| chrono::NaiveDate::from_ymd_opt(y, 6, 1).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        for (id, start, sequel) in [(1, Some(year(2010)), Some(2)), (2, Some(year(2015)), Some(3)), (3, Some(year(2012)), None), (4, None, None)] {
            let mut a = catalog_anime(id, &format!("Part {id}"), &[]);
            a.start_date = start;
            a.relations = sequel
                .map(|related_id| crate::anilist::CatalogRelation { related_id, relation_type: "SEQUEL".into() })
                .into_iter()
                .collect();
            if id == 4 {
                a.relations = vec![crate::anilist::CatalogRelation { related_id: 3, relation_type: "PREQUEL".into() }];
            }
            db.upsert_catalog_anime(&a, id).unwrap();
        }
        assert_eq!(db.related_titles(1, &[]).unwrap().1.iter().map(|r| r.released).collect::<Vec<_>>(), [true, true, true, false]);
        for id in 1..=4 {
            let (related, saga) = db.related_titles(id, &[rel(50, "SPIN_OFF", "Spin")]).unwrap();
            // 3 came out before 2, which tells what comes before it.
            assert_eq!(saga.iter().map(|r| r.anilist_id).collect::<Vec<_>>(), vec![1, 3, 2, 4]);
            assert_eq!(related.iter().map(|r| r.anilist_id).collect::<Vec<_>>(), vec![50], "not twice");
        }
        // Two titles are what the related ones already show.
        db.conn.execute("DELETE FROM anilist_catalog_relations WHERE anilist_id IN (2, 4)", []).unwrap();
        let (related, saga) = db.related_titles(1, &[]).unwrap();
        assert!(saga.is_empty());
        assert_eq!(related.iter().map(|r| r.anilist_id).collect::<Vec<_>>(), vec![2]);
    }
}
