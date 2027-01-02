//! Read-only snapshot of everything the user owns, for `library_export`.
//! Cross-site on purpose: never scoped to the active source.
//!
//! Two steps so the `state.db` lock stays short: `export_raw` only reads rows
//! (lock held), `RawExport::build` groups and shapes them (no DB, lock free).

use super::episodes::{canonical_keys_from_rows, parse_ep_number, SeriesKeyRow};
use super::manga_novels::effective_unit;
use super::Db;
use super::watch_dates::{WatchDates, WatchMark};
use crate::library_export::{AnimeExport, LibraryExport, MangaExport, NovelStep};
use anyhow::Result;
use std::collections::{BTreeSet, HashMap};

/// `parse_ep_number` encodes `NxM` as `N * 100000 + M`; this is the episode part only.
fn episode_part(n: f64) -> f64 {
    n % 100_000.0
}

struct AnimeRow {
    id: i64,
    anilist_id: Option<i64>,
    title: String,
    site: Option<String>,
    followed: bool,
    watched_externally: bool,
    backlog: Option<String>,
    catalog_title: Option<String>,
    total: Option<i64>,
    carried: Option<i64>,
    watch_status: Option<String>,
    user_score: Option<f64>,
    user_note: Option<String>,
}

struct MangaRow {
    id: i64,
    anilist_id: i64,
    title: String,
    reading_status: String,
    followed: bool,
    genres: String,
    format: Option<String>,
    novel_read: Option<i64>,
    novel_unit: Option<String>,
    novel_volumes: Option<i64>,
    novel_chapters: Option<i64>,
    user_score: Option<f64>,
    user_note: Option<String>,
}

/// Plain rows read under the DB lock; nothing here touches SQLite.
pub struct RawExport {
    /// (id, anilist_id, title, catalog title) of every series, for the canonical grouping.
    series_keys: Vec<SeriesKeyRow>,
    anime: Vec<AnimeRow>,
    /// (series_id, number, seen_at) of every seen episode.
    seen: Vec<(i64, String, Option<String>)>,
    manga: Vec<MangaRow>,
    /// (manga_id, number, read_at) of every read chapter.
    read: Vec<(i64, String, WatchMark)>,
    /// Series id -> its dates, by canonical episode number.
    dates: HashMap<i64, WatchDates>,
    novel_log: HashMap<i64, Vec<NovelStep>>,
}

impl Db {
    /// Convenience for tests and callers that do not care about lock time.
    #[cfg(test)]
    pub fn export_library(&self) -> Result<LibraryExport> {
        Ok(self.export_raw()?.build())
    }

    pub fn export_raw(&self) -> Result<RawExport> {
        let series_keys = self.series_key_rows()?;
        let mut stmt = self.conn.prepare(
            "SELECT s.id, s.anilist_id, s.title, src.site_id, s.followed, s.watched_externally,
                    s.backlog_status, c.title, c.episodes,
                    NULLIF(MAX(COALESCE(s.carried_seen_number, 0), COALESCE(s.carried_seen_canonical, 0)), 0),
                    s.watch_status, s.user_score, s.user_note
             FROM series s
             JOIN sources src ON src.id = s.source_id
             LEFT JOIN anilist_catalog c ON c.id = s.anilist_id
             WHERE s.followed=1 OR s.watched_externally=1 OR s.backlog_status IS NOT NULL
                OR s.watch_status IS NOT NULL OR s.user_score IS NOT NULL OR s.user_note IS NOT NULL
                OR s.carried_seen_number IS NOT NULL OR s.carried_seen_canonical IS NOT NULL
                OR EXISTS (SELECT 1 FROM episodes e WHERE e.series_id=s.id AND e.seen=1)
             ORDER BY s.id",
        )?;
        let anime = stmt
            .query_map([], |r| {
                Ok(AnimeRow {
                    id: r.get(0)?,
                    anilist_id: r.get(1)?,
                    title: r.get(2)?,
                    site: r.get(3)?,
                    followed: r.get::<_, i64>(4)? != 0,
                    watched_externally: r.get::<_, Option<i64>>(5)?.unwrap_or(0) != 0,
                    backlog: r.get(6)?,
                    catalog_title: r.get(7)?,
                    total: r.get(8)?,
                    carried: r.get(9)?,
                    watch_status: r.get(10)?,
                    user_score: r.get(11)?,
                    user_note: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut ep = self.conn.prepare("SELECT series_id, number, seen_at FROM episodes WHERE seen=1")?;
        let seen = ep
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut p = self.conn.prepare("SELECT manga_id, number, read_at, COALESCE(via = 'user', 0) FROM manga_progress WHERE read_at IS NOT NULL")?;
        let read = p
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, WatchMark { at: r.get(2)?, live: r.get(3)? })))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut stmt = self.conn.prepare(
            "SELECT id, anilist_id, title, reading_status, followed, genres, format,
                    novel_read, novel_unit, novel_volumes, novel_chapters, user_score, user_note FROM manga
             ORDER BY title COLLATE NOCASE",
        )?;
        let manga = stmt
            .query_map([], |r| {
                Ok(MangaRow {
                    id: r.get(0)?,
                    anilist_id: r.get(1)?,
                    title: r.get(2)?,
                    reading_status: r.get(3)?,
                    followed: r.get::<_, i64>(4)? != 0,
                    genres: r.get(5)?,
                    format: r.get(6)?,
                    novel_read: r.get(7)?,
                    novel_unit: r.get(8)?,
                    novel_volumes: r.get(9)?,
                    novel_chapters: r.get(10)?,
                    user_score: r.get(11)?,
                    user_note: r.get(12)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut log = self.conn.prepare("SELECT manga_id, at, delta FROM manga_novel_log ORDER BY at, rowid")?;
        let mut novel_log: HashMap<i64, Vec<NovelStep>> = HashMap::new();
        for row in log.query_map([], |r| Ok((r.get(0)?, NovelStep { at: r.get(1)?, delta: r.get(2)? })))? {
            let (id, step) = row?;
            novel_log.entry(id).or_default().push(step);
        }
        let dates = self.watch_dates_by_series()?;
        Ok(RawExport { series_keys, anime, seen, manga, read, dates, novel_log })
    }
}

impl RawExport {
    pub fn build(self) -> LibraryExport {
        let group_keys = canonical_keys_from_rows(self.series_keys);
        LibraryExport {
            anime: build_anime(self.anime, self.seen, self.dates, &group_keys),
            manga: build_manga(self.manga, self.read, self.novel_log),
        }
    }
}

fn build_anime(
    rows: Vec<AnimeRow>,
    seen_rows: Vec<(i64, String, Option<String>)>,
    mut dates: HashMap<i64, WatchDates>,
    group_keys: &HashMap<i64, String>,
) -> Vec<AnimeExport> {
    let mut seen: HashMap<i64, (f64, Option<String>)> = HashMap::new();
    for (sid, number, at) in seen_rows {
        let slot = seen.entry(sid).or_insert((0.0, None));
        if let Some(n) = parse_ep_number(&number) {
            slot.0 = slot.0.max(episode_part(n));
        }
        if at.is_some() && at > slot.1 {
            slot.1 = at;
        }
    }

    let mut order: Vec<String> = Vec::new();
    let mut grouped: HashMap<String, AnimeExport> = HashMap::new();
    for row in rows {
        let key = group_keys
            .get(&row.id)
            .cloned()
            .unwrap_or_else(|| super::library::canon_key(row.anilist_id, &row.title));
        let (hi, at) = seen.get(&row.id).cloned().unwrap_or((0.0, None));
        let title = row.catalog_title.clone().unwrap_or_else(|| row.title.clone());
        let entry = grouped.entry(key.clone()).or_insert_with(|| {
            order.push(key.clone());
            AnimeExport {
                title: title.clone(),
                anilist_id: row.anilist_id,
                sites: Vec::new(),
                followed: false,
                watched_externally: false,
                backlog_status: None,
                highest_seen_episode: 0.0,
                total_episodes: row.total,
                last_seen_at: None,
                watch_status: None,
                user_score: None,
                user_note: None,
                watched_on: WatchDates::new(),
            }
        });
        for (episode, mark) in dates.remove(&row.id).unwrap_or_default() {
            super::watch_dates::keep_earliest(&mut entry.watched_on, &episode, mark);
        }
        entry.followed |= row.followed;
        // Progress waiting for the episode list (an imported or carried follow) counts too.
        entry.highest_seen_episode = entry.highest_seen_episode.max(row.carried.unwrap_or(0) as f64);
        entry.watch_status = entry.watch_status.take().or(row.watch_status.clone());
        entry.user_score = entry.user_score.or(row.user_score);
        entry.user_note = entry.user_note.take().or(row.user_note.clone());
        entry.watched_externally |= row.watched_externally;
        // `want` outranks `discarded`, as in the library.
        if row.backlog.as_deref() == Some("want") || entry.backlog_status.is_none() {
            entry.backlog_status = row.backlog.clone().or(entry.backlog_status.take());
        }
        entry.anilist_id = entry.anilist_id.or(row.anilist_id);
        entry.total_episodes = entry.total_episodes.or(row.total);
        if let Some(site) = row.site {
            if !entry.sites.contains(&site) {
                entry.sites.push(site);
            }
        }
        entry.highest_seen_episode = entry.highest_seen_episode.max(hi);
        if at.is_some() && at > entry.last_seen_at {
            entry.last_seen_at = at;
        }
        if row.catalog_title.is_none() && title.chars().count() < entry.title.chars().count() {
            entry.title = title;
        }
    }
    let mut out: Vec<AnimeExport> = order.into_iter().filter_map(|k| grouped.remove(&k)).collect();
    out.sort_by_key(|a| a.title.to_lowercase());
    out
}

fn build_manga(
    rows: Vec<MangaRow>,
    read_rows: Vec<(i64, String, WatchMark)>,
    mut novel_log: HashMap<i64, Vec<NovelStep>>,
) -> Vec<MangaExport> {
    let mut read: HashMap<i64, (f64, Option<String>)> = HashMap::new();
    let mut read_on: HashMap<i64, WatchDates> = HashMap::new();
    for (id, number, mark) in read_rows {
        let at = Some(mark.at.clone());
        read_on.entry(id).or_default().insert(number.clone(), mark);
        let slot = read.entry(id).or_insert((0.0, None));
        if let Some(n) = parse_ep_number(&number) {
            slot.0 = slot.0.max(n);
        }
        if at > slot.1 {
            slot.1 = at;
        }
    }
    let mut seen_ids = BTreeSet::new();
    let logged: BTreeSet<i64> = novel_log.keys().copied().collect();
    rows.into_iter()
        // Unfollowing only clears the flag: what the user wrote or counted is still theirs.
        .filter(|m| {
            m.followed
                || read.contains_key(&m.id)
                || m.user_score.is_some()
                || m.user_note.is_some()
                || m.novel_read.unwrap_or(0) > 0
                || logged.contains(&m.id)
        })
        .filter(|m| seen_ids.insert(m.anilist_id))
        .map(|m| {
            let (hi, at) = read.get(&m.id).cloned().unwrap_or((0.0, None));
            // Only titles that are novels or have novel progress carry the fields.
            let is_novel = m.format.as_deref() == Some("NOVEL") || m.novel_read.unwrap_or(0) > 0;
            let keep = |v: Option<i64>| if is_novel { v } else { None };
            // The unit in use (chosen, else derived from the totals), same rule as the novel screen.
            let unit = effective_unit(m.novel_unit.as_deref(), m.novel_volumes, m.novel_chapters);
            MangaExport {
                title: m.title,
                anilist_id: m.anilist_id,
                reading_status: m.reading_status,
                followed: m.followed,
                highest_chapter_read: hi,
                genres: serde_json::from_str(&m.genres).unwrap_or_default(),
                format: m.format,
                last_read_at: at,
                novel_read: keep(m.novel_read),
                novel_unit: if is_novel { Some(unit.to_string()) } else { None },
                novel_volumes: keep(m.novel_volumes),
                novel_chapters: keep(m.novel_chapters),
                user_score: m.user_score,
                user_note: m.user_note,
                read_on: read_on.remove(&m.id).unwrap_or_default(),
                novel_log: novel_log.remove(&m.id).unwrap_or_default(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_support::*;
    use crate::db::manga::NewManga;

    #[test]
    fn empty_db_exports_nothing() {
        let db = Db::open(":memory:").unwrap();
        let lib = db.export_library().unwrap();
        assert!(lib.anime.is_empty() && lib.manga.is_empty());
    }

    #[test]
    fn exports_across_sites_not_just_the_active_one() {
        let db = Db::open(":memory:").unwrap();
        let a = db.upsert_source("A", "https://a.test", "animeflv").unwrap();
        let b = db.upsert_source("B", "https://b.test", "tioanime").unwrap();
        let s1 = db.upsert_series(a, &mk_airing("x", "Show X", None)).unwrap();
        let s2 = db.upsert_series(b, &mk_airing("x2", "Show X", None)).unwrap();
        for s in [s1, s2] {
            db.set_anilist_id(s, 77).unwrap();
            db.set_followed(s, true).unwrap();
        }
        insert_eps_seen_up_to(&db, s1, 5, 2);
        insert_eps_seen_up_to(&db, s2, 5, 4);
        let other = db.upsert_series(b, &mk_airing("w", "Wanted", None)).unwrap();
        db.set_backlog_status(other, Some("want")).unwrap();
        let ext = db.upsert_series(b, &mk_airing("e", "Watched Elsewhere", None)).unwrap();
        db.set_watched_externally(ext, true).unwrap();
        db.upsert_series(b, &mk_airing("n", "Untouched", None)).unwrap();

        let lib = db.export_library().unwrap();
        assert_eq!(lib.anime.len(), 3);
        let x = lib.anime.iter().find(|a| a.anilist_id == Some(77)).unwrap();
        assert_eq!(x.highest_seen_episode, 4.0);
        assert_eq!(x.sites.len(), 2);
        assert!(x.followed);
        let w = lib.anime.iter().find(|a| a.title == "Wanted").unwrap();
        assert_eq!(w.backlog_status.as_deref(), Some("want"));
        assert!(lib.anime.iter().find(|a| a.title == "Watched Elsewhere").unwrap().watched_externally);
    }

    fn novel(db: &Db, anilist_id: i64, format: &str) -> i64 {
        let id = db
            .upsert_manga(&NewManga {
                anilist_id,
                title: format!("T{anilist_id}"),
                title_native: None,
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap();
        db.set_manga_followed(id, true).unwrap();
        db.set_manga_details(id, &[], Some(format)).unwrap();
        id
    }

    #[test]
    fn novel_progress_is_exported_for_novels_only() {
        let db = Db::open(":memory:").unwrap();
        let n = novel(&db, 6, "NOVEL");
        db.conn
            .execute("UPDATE manga SET novel_read=3, novel_unit='volume', novel_volumes=9 WHERE id=?1", [n])
            .unwrap();
        novel(&db, 7, "MANGA");
        let lib = db.export_library().unwrap();
        let nv = lib.manga.iter().find(|m| m.anilist_id == 6).unwrap();
        assert_eq!(nv.novel_read, Some(3));
        assert_eq!(nv.novel_unit.as_deref(), Some("volume"));
        assert_eq!((nv.novel_volumes, nv.novel_chapters), (Some(9), None));
        let plain = lib.manga.iter().find(|m| m.anilist_id == 7).unwrap();
        assert_eq!((plain.novel_read, plain.novel_volumes), (None, None));
        let json = crate::library_export::render_json(&lib, "t").unwrap().0;
        assert!(json.contains("novel_read") && json.matches("novel_read").count() == 1);
    }

    #[test]
    fn an_unfollowed_manga_with_a_score_note_or_novel_progress_is_exported() {
        let db = Db::open(":memory:").unwrap();
        let ids: Vec<i64> = (1..=5).map(|n| novel(&db, n, "NOVEL")).collect();
        for id in &ids {
            db.set_manga_followed(*id, false).unwrap();
        }
        db.conn.execute("UPDATE manga SET user_score=8 WHERE id=?1", [ids[0]]).unwrap();
        db.conn.execute("UPDATE manga SET user_note='good' WHERE id=?1", [ids[1]]).unwrap();
        db.conn.execute("UPDATE manga SET novel_read=5 WHERE id=?1", [ids[2]]).unwrap();
        db.conn
            .execute("INSERT INTO manga_novel_log (manga_id, at, delta) VALUES (?1, '2026-01-01 00:00:00', 1)", [ids[3]])
            .unwrap();
        let mut got: Vec<i64> = db.export_library().unwrap().manga.iter().map(|m| m.anilist_id).collect();
        got.sort();
        assert_eq!(got, vec![1, 2, 3, 4], "only the untouched one stays out");
    }

    #[test]
    fn exports_manga_progress_and_details() {
        let db = Db::open(":memory:").unwrap();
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
        db.set_manga_details(id, &["Action".into()], Some("MANGA")).unwrap();
        db.set_manga_read_cascade(id, "7.5", true).unwrap();
        let lib = db.export_library().unwrap();
        assert_eq!(lib.manga.len(), 1);
        let m = &lib.manga[0];
        assert_eq!((m.reading_status.as_str(), m.highest_chapter_read), ("paused", 7.5));
        assert_eq!(m.genres, vec!["Action".to_string()]);
        assert_eq!(m.format.as_deref(), Some("MANGA"));
    }

    #[test]
    fn season_encoded_episode_exports_the_episode_part() {
        let db = Db::open(":memory:").unwrap();
        let a = db.upsert_source("A", "https://a.test", "animeflv").unwrap();
        let s = db.upsert_series(a, &mk_airing("x", "Show X", None)).unwrap();
        db.set_followed(s, true).unwrap();
        db.conn
            .execute(
                "INSERT INTO episodes(series_id, number, url, seen, seen_at) VALUES (?1, '1x05', 'https://a.test/e', 1, '2026-01-01 00:00:00')",
                [s],
            )
            .unwrap();
        let lib = db.export_library().unwrap();
        assert_eq!(lib.anime[0].highest_seen_episode, 5.0);
    }

    #[test]
    fn web_novel_with_only_a_chapter_total_exports_the_chapter_unit() {
        let db = Db::open(":memory:").unwrap();
        let n = novel(&db, 8, "NOVEL");
        db.conn
            .execute("UPDATE manga SET novel_read=4, novel_unit=NULL, novel_volumes=NULL, novel_chapters=300 WHERE id=?1", [n])
            .unwrap();
        let lib = db.export_library().unwrap();
        let m = &lib.manga[0];
        assert_eq!(m.novel_unit.as_deref(), Some("chapter"));
        let (csv, _) = crate::library_export::render_csv(&lib);
        assert!(csv.contains(",4,300,chapter,"), "{csv}");
    }
}
