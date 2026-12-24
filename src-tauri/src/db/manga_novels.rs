//! Reading progress of light novels (AniList format NOVEL).
//!
//! A novel has no chapter source, so progress is one counter, `manga.novel_read`, in
//! volumes or in chapters. The unit follows what AniList knows (volumes when it gives a
//! volume total or no totals at all, chapters when it only has a chapter total, as web
//! novels do) unless the user picked one (`novel_unit`). Every change of the counter
//! writes a `manga_novel_log` row with its delta, which is what statistics count.

use super::manga::Manga;
use super::Db;
use anyhow::{bail, Result};
use chrono::NaiveDate;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

/// Upper bound for a typed number: a typo must not store a nonsense counter.
pub(super) const MAX_READ: i64 = 100_000;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NovelProgress {
    pub manga_id: i64,
    pub read: i64,
    /// `volume` or `chapter`: the unit in use (chosen, or derived from the totals).
    pub unit: String,
    /// True when the user picked the unit, false when it comes from the AniList totals.
    pub unit_chosen: bool,
    pub volumes: Option<i64>,
    pub chapters: Option<i64>,
    /// The AniList total for `unit`, when it has one.
    pub total: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NovelItem {
    pub manga: Manga,
    pub progress: NovelProgress,
}

/// The unit shown for a novel: the stored choice, else volumes unless only chapters are known.
pub fn effective_unit(chosen: Option<&str>, volumes: Option<i64>, chapters: Option<i64>) -> &'static str {
    match chosen {
        Some("volume") => "volume",
        Some("chapter") => "chapter",
        _ if volumes.is_none() && chapters.is_some() => "chapter",
        _ => "volume",
    }
}

fn is_novel(format: Option<&str>) -> bool {
    format.is_some_and(|f| f.eq_ignore_ascii_case("NOVEL"))
}

impl Db {
    pub fn novel_progress(&self, manga_id: i64) -> Result<Option<NovelProgress>> {
        let row = self
            .conn
            .query_row(
                "SELECT novel_read, novel_unit, novel_volumes, novel_chapters FROM manga WHERE id=?1",
                [manga_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                    ))
                },
            )
            .optional()?;
        Ok(row.map(|(read, chosen, volumes, chapters)| {
            let unit = effective_unit(chosen.as_deref(), volumes, chapters);
            NovelProgress {
                manga_id,
                read,
                unit: unit.into(),
                unit_chosen: matches!(chosen.as_deref(), Some("volume" | "chapter")),
                volumes,
                chapters,
                total: if unit == "volume" { volumes } else { chapters },
            }
        }))
    }

    /// Sets the counter and logs the change. Returns the new state.
    pub fn set_novel_read(&self, manga_id: i64, value: i64) -> Result<NovelProgress> {
        let tx = self.conn.unchecked_transaction()?;
        self.set_novel_read_in_tx(manga_id, value)?;
        tx.commit()?;
        Ok(self.novel_progress(manga_id)?.expect("row exists"))
    }

    /// The body of [`Self::set_novel_read`] for a caller that already holds a transaction:
    /// the counter, its log row and (when lowered) the read marks it no longer backs.
    pub(crate) fn set_novel_read_in_tx(&self, manga_id: i64, value: i64) -> Result<()> {
        let value = value.clamp(0, MAX_READ);
        let old: i64 = self
            .conn
            .query_row("SELECT novel_read FROM manga WHERE id=?1", [manga_id], |r| r.get(0))
            .optional()?
            .ok_or_else(|| anyhow::anyhow!("unknown manga {manga_id}"))?;
        if value != old {
            if value < old {
                if let Some(p) = self.novel_progress(manga_id)? {
                    self.prune_novel_marks(manga_id, &p.unit, value)?;
                }
            }
            self.conn.execute("UPDATE manga SET novel_read=?1 WHERE id=?2", params![value, manga_id])?;
            self.conn
                .execute("INSERT INTO manga_novel_log (manga_id, delta) VALUES (?1, ?2)", params![manga_id, value - old])?;
        }
        Ok(())
    }

    /// `None` goes back to the unit derived from the totals. The counter is kept as typed.
    pub fn set_novel_unit(&self, manga_id: i64, unit: Option<&str>) -> Result<NovelProgress> {
        if !matches!(unit, None | Some("volume" | "chapter")) {
            bail!("unknown novel unit");
        }
        self.conn.execute("UPDATE manga SET novel_unit=?1 WHERE id=?2", params![unit, manga_id])?;
        self.novel_progress(manga_id)?.ok_or_else(|| anyhow::anyhow!("unknown manga {manga_id}"))
    }

    /// The AniList totals. A zero or missing one is unknown and never replaces a known total.
    pub fn set_novel_totals(&self, manga_id: i64, volumes: Option<i64>, chapters: Option<i64>) -> Result<()> {
        let keep = |v: Option<i64>| v.filter(|n| *n > 0);
        self.conn.execute(
            "UPDATE manga SET novel_volumes=COALESCE(?1, novel_volumes), novel_chapters=COALESCE(?2, novel_chapters) WHERE id=?3",
            params![keep(volumes), keep(chapters), manga_id],
        )?;
        Ok(())
    }

    /// Followed novels with no totals yet whose AniList details were last asked `days` ago or more.
    pub fn novels_missing_totals(&self, days: i64) -> Result<Vec<Manga>> {
        Ok(self
            .followed_manga()?
            .into_iter()
            .filter(|m| is_novel(m.format.as_deref()))
            .filter(|m| {
                self.conn
                    .query_row(
                        "SELECT novel_volumes IS NULL AND novel_chapters IS NULL
                            AND (details_checked_at IS NULL OR details_checked_at < datetime('now', ?2))
                         FROM manga WHERE id=?1",
                        params![m.id, format!("-{days} days")],
                        |r| r.get::<_, bool>(0),
                    )
                    .unwrap_or(false)
            })
            .collect())
    }

    /// Every followed novel with its progress.
    pub fn list_novels(&self) -> Result<Vec<NovelItem>> {
        let mut items = Vec::new();
        for manga in self.followed_manga()?.into_iter().filter(|m| is_novel(m.format.as_deref())) {
            if let Some(progress) = self.novel_progress(manga.id)? {
                items.push(NovelItem { manga, progress });
            }
        }
        Ok(items)
    }

    /// (volumes, chapters) read between `start` and `today` (local days, inclusive).
    /// Per title and day the deltas are summed and floored at 0, so an undo or a lower
    /// number typed never subtracts from another day.
    pub(crate) fn novel_read_between(&self, start: NaiveDate, today: NaiveDate) -> Result<(i64, i64)> {
        let mut stmt = self.conn.prepare(
            "SELECT SUM(l.delta), m.novel_unit, m.novel_volumes, m.novel_chapters
             FROM manga_novel_log l JOIN manga m ON m.id = l.manga_id
             WHERE DATE(l.at, 'localtime') BETWEEN ?1 AND ?2
             GROUP BY l.manga_id, DATE(l.at, 'localtime')",
        )?;
        let rows = stmt.query_map(
            [start.format("%Y-%m-%d").to_string(), today.format("%Y-%m-%d").to_string()],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                ))
            },
        )?;
        let (mut volumes, mut chapters) = (0, 0);
        for row in rows {
            let (net, chosen, v, c) = row?;
            let net = net.max(0);
            if effective_unit(chosen.as_deref(), v, c) == "volume" {
                volumes += net;
            } else {
                chapters += net;
            }
        }
        Ok((volumes, chapters))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::manga::NewManga;

    fn novel(db: &Db, anilist_id: i64) -> i64 {
        let id = db
            .upsert_manga(&NewManga {
                anilist_id,
                title: format!("N{anilist_id}"),
                title_native: None,
                cover_url: None,
                country: Some("JP".into()),
                status: None,
            })
            .unwrap();
        db.set_manga_followed(id, true).unwrap();
        db.set_manga_details(id, &[], Some("NOVEL")).unwrap();
        id
    }

    #[test]
    fn unit_follows_the_totals_unless_chosen() {
        assert_eq!(effective_unit(None, None, None), "volume");
        assert_eq!(effective_unit(None, Some(23), Some(300)), "volume");
        assert_eq!(effective_unit(None, None, Some(300)), "chapter");
        assert_eq!(effective_unit(Some("chapter"), Some(23), None), "chapter");
        assert_eq!(effective_unit(Some("volume"), None, Some(9)), "volume");
    }

    #[test]
    fn a_new_novel_starts_at_zero_with_no_total() {
        let db = Db::open(":memory:").unwrap();
        let id = novel(&db, 1);
        let p = db.novel_progress(id).unwrap().unwrap();
        assert_eq!((p.read, p.unit.as_str(), p.total), (0, "volume", None));
        assert!(db.novel_progress(999).unwrap().is_none());
    }

    #[test]
    fn totals_pick_the_unit_and_zero_means_unknown() {
        let db = Db::open(":memory:").unwrap();
        let id = novel(&db, 1);
        db.set_novel_totals(id, Some(0), Some(300)).unwrap();
        let p = db.novel_progress(id).unwrap().unwrap();
        assert_eq!((p.unit.as_str(), p.total, p.volumes), ("chapter", Some(300), None));
        db.set_novel_totals(id, Some(23), Some(300)).unwrap();
        let p = db.novel_progress(id).unwrap().unwrap();
        assert_eq!((p.unit.as_str(), p.total), ("volume", Some(23)));
        let p = db.set_novel_unit(id, Some("chapter")).unwrap();
        assert_eq!((p.unit.as_str(), p.total, p.unit_chosen), ("chapter", Some(300), true));
        let p = db.set_novel_unit(id, None).unwrap();
        assert_eq!((p.unit.as_str(), p.unit_chosen), ("volume", false));
        assert!(db.set_novel_unit(id, Some("page")).is_err());
    }

    #[test]
    fn a_missing_total_keeps_the_known_one() {
        let db = Db::open(":memory:").unwrap();
        let id = novel(&db, 1);
        db.set_novel_totals(id, Some(23), Some(300)).unwrap();
        db.set_novel_totals(id, None, Some(0)).unwrap();
        let p = db.novel_progress(id).unwrap().unwrap();
        assert_eq!((p.volumes, p.chapters), (Some(23), Some(300)));
        db.set_novel_totals(id, Some(24), None).unwrap();
        assert_eq!(db.novel_progress(id).unwrap().unwrap().volumes, Some(24));
    }

    #[test]
    fn every_change_is_logged_with_its_delta_and_clamped() {
        let db = Db::open(":memory:").unwrap();
        let id = novel(&db, 1);
        db.set_novel_read(id, 7).unwrap();
        db.set_novel_read(id, 7).unwrap(); // no change, no row
        db.set_novel_read(id, 6).unwrap();
        assert_eq!(db.set_novel_read(id, -4).unwrap().read, 0);
        assert_eq!(db.set_novel_read(id, i64::MAX).unwrap().read, MAX_READ);
        let deltas: Vec<i64> = db
            .conn
            .prepare("SELECT delta FROM manga_novel_log ORDER BY rowid")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(deltas, [7, -1, -6, MAX_READ]);
        assert!(db.set_novel_read(999, 1).is_err());
    }

    #[test]
    fn only_followed_novels_are_listed() {
        let db = Db::open(":memory:").unwrap();
        let a = novel(&db, 1);
        let b = db
            .upsert_manga(&NewManga {
                anilist_id: 2,
                title: "M".into(),
                title_native: None,
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap();
        db.set_manga_followed(b, true).unwrap();
        let c = novel(&db, 3);
        db.set_manga_followed(c, false).unwrap();
        let items = db.list_novels().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].manga.id, a);
    }

    #[test]
    fn stats_net_each_day_floor_at_zero_and_split_by_unit() {
        let db = Db::open(":memory:").unwrap();
        let vol = novel(&db, 1);
        let web = novel(&db, 2);
        db.set_novel_totals(web, None, Some(300)).unwrap();
        let log = |id: i64, at: &str, delta: i64| {
            db.conn
                .execute("INSERT INTO manga_novel_log (manga_id, at, delta) VALUES (?1, ?2, ?3)", params![id, at, delta])
                .unwrap();
        };
        // Midday UTC keeps the local day stable on any timezone.
        log(vol, "2026-12-01 12:00:00", 3);
        log(vol, "2026-12-01 12:30:00", -1); // net 2
        log(vol, "2026-12-02 12:00:00", -5); // net floored to 0, does not eat day 1
        log(web, "2026-12-02 12:00:00", 40);
        log(web, "2026-11-01 12:00:00", 99); // outside the window
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(db.novel_read_between(d("2026-11-30"), d("2026-12-05")).unwrap(), (2, 40));
        assert_eq!(db.novel_read_between(d("2026-11-30"), d("2026-11-30")).unwrap(), (0, 0));
    }

    #[test]
    fn totals_are_asked_again_only_for_stale_novels_without_any() {
        let db = Db::open(":memory:").unwrap();
        let id = novel(&db, 1);
        assert_eq!(db.novels_missing_totals(7).unwrap().len(), 1, "never checked");
        db.mark_manga_details_checked(id).unwrap();
        assert!(db.novels_missing_totals(7).unwrap().is_empty(), "checked just now");
        db.conn.execute("UPDATE manga SET details_checked_at=datetime('now','-8 days')", []).unwrap();
        assert_eq!(db.novels_missing_totals(7).unwrap().len(), 1);
        db.set_novel_totals(id, Some(5), None).unwrap();
        assert!(db.novels_missing_totals(7).unwrap().is_empty());
    }
}
