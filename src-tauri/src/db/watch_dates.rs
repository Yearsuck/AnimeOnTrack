//! When each episode was watched, carried between computers.
//!
//! An import or a sync brings dates for shows whose episodes may not be known here yet (or ever:
//! a finished show is not looked up on the site). They wait in `carried_dates` by canonical episode
//! number, statistics count them from there, and [`Db::apply_watch_dates`] moves each one to its
//! episode as soon as that exists. When two computers disagree the earliest date wins.

use super::episode_align::RowAlign;
use super::stats::{canonical_episode_label, EARLIER_SEASON};
use super::Db;
use anyhow::Result;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// One dated mark. `live` is a mark that says when it was watched: made from Pending for an
/// episode, on that very chapter for a manga.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchMark {
    /// UTC, `YYYY-MM-DD HH:MM:SS`.
    pub at: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
}

/// Canonical episode number (as text) -> when.
pub type WatchDates = BTreeMap<String, WatchMark>;

const FORMAT: &str = "%Y-%m-%d %H:%M:%S";

/// A date written by someone else, in the form the database uses; `None` when it makes no sense.
pub fn clean_date(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches('Z');
    let at = chrono::NaiveDateTime::parse_from_str(text, FORMAT)
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f"))
        .ok()?;
    let latest = chrono::Utc::now().naive_utc() + chrono::Duration::days(1);
    let earliest = chrono::NaiveDate::from_ymd_opt(1990, 1, 1)?.and_hms_opt(0, 0, 0)?;
    (at >= earliest && at <= latest).then(|| at.format(FORMAT).to_string())
}

/// Adds a mark, keeping the earliest date of the two.
pub fn keep_earliest(dates: &mut WatchDates, episode: &str, mark: WatchMark) {
    match dates.get_mut(episode) {
        Some(known) if known.at < mark.at => {}
        Some(known) if known.at == mark.at => known.live |= mark.live,
        Some(known) => *known = mark,
        None => {
            dates.insert(episode.to_string(), mark);
        }
    }
}

impl Db {
    /// Every dated mark of every row, waiting ones included.
    pub fn watch_dates_by_series(&self) -> Result<HashMap<i64, WatchDates>> {
        let mut stmt = self.conn.prepare(
            "SELECT series_id, number, seen_at, COALESCE(pending_seen_at = seen_at, 0)
             FROM episodes WHERE seen=1 AND seen_at IS NOT NULL",
        )?;
        let rows: Vec<(i64, String, WatchMark)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, WatchMark { at: r.get(2)?, live: r.get(3)? })))?
            .collect::<rusqlite::Result<_>>()?;
        let mut ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
        ids.sort_unstable();
        ids.dedup();
        let aligns = self.row_aligns(&ids, chrono::Utc::now().timestamp())?;
        let mut out: HashMap<i64, WatchDates> = HashMap::new();
        for (sid, number, mark) in rows {
            let align = aligns.get(&sid).copied().unwrap_or(RowAlign { offset: 0, cumulative: false });
            let label = canonical_episode_label(align, &number);
            if !label.starts_with(EARLIER_SEASON) {
                keep_earliest(out.entry(sid).or_default(), &label, mark);
            }
        }
        let mut stmt = self.conn.prepare("SELECT series_id, episode, seen_at, live FROM carried_dates")?;
        let waiting = stmt.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, WatchMark { at: r.get(2)?, live: r.get(3)? }))
        })?;
        for row in waiting {
            let (sid, episode, mark) = row?;
            keep_earliest(out.entry(sid).or_default(), &episode, mark);
        }
        Ok(out)
    }

    /// The same, by show: one list for all its rows (`canonical_group_keys`).
    pub fn watch_dates_by_show(&self, group_keys: &HashMap<i64, String>) -> Result<HashMap<String, WatchDates>> {
        let mut out: HashMap<String, WatchDates> = HashMap::new();
        for (sid, dates) in self.watch_dates_by_series()? {
            let Some(key) = group_keys.get(&sid) else { continue };
            let show = out.entry(key.clone()).or_default();
            for (episode, mark) in dates {
                keep_earliest(show, &episode, mark);
            }
        }
        Ok(out)
    }

    /// Dates from another computer for one row. Call it after its progress was raised: an episode
    /// that is here and not seen gets no date.
    pub fn carry_watch_dates(&self, series_id: i64, dates: &WatchDates) -> Result<()> {
        if dates.is_empty() {
            return Ok(());
        }
        let mut insert = self.conn.prepare_cached(
            "INSERT INTO carried_dates (series_id, episode, seen_at, live) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(series_id, episode) DO UPDATE SET
                live = CASE WHEN excluded.seen_at < seen_at THEN excluded.live ELSE live END,
                seen_at = MIN(seen_at, excluded.seen_at)",
        )?;
        for (episode, mark) in dates {
            if let Some(at) = clean_date(&mark.at) {
                insert.execute(params![series_id, episode, at, mark.live])?;
            }
        }
        self.apply_watch_dates(series_id)
    }

    /// Give the waiting dates to the episodes that are here now.
    pub fn apply_watch_dates(&self, series_id: i64) -> Result<()> {
        let mut stmt =
            self.conn.prepare_cached("SELECT episode, seen_at, live FROM carried_dates WHERE series_id=?1")?;
        let waiting: WatchDates = stmt
            .query_map([series_id], |r| Ok((r.get(0)?, WatchMark { at: r.get(1)?, live: r.get(2)? })))?
            .collect::<rusqlite::Result<_>>()?;
        if waiting.is_empty() {
            return Ok(());
        }
        let align = self.row_align(series_id, chrono::Utc::now().timestamp())?;
        let mut stmt = self.conn.prepare_cached("SELECT id, number, seen FROM episodes WHERE series_id=?1")?;
        let episodes: Vec<(i64, String, bool)> = stmt
            .query_map([series_id], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut date = self.conn.prepare_cached(
            "UPDATE episodes SET seen_at=?2, pending_seen_at=CASE WHEN ?3 THEN ?2 ELSE pending_seen_at END
             WHERE id=?1 AND (seen_at IS NULL OR seen_at >= ?2)",
        )?;
        let mut done = self.conn.prepare_cached("DELETE FROM carried_dates WHERE series_id=?1 AND episode=?2")?;
        for (id, number, seen) in episodes {
            let label = canonical_episode_label(align, &number);
            let Some(mark) = waiting.get(&label) else { continue };
            if seen {
                date.execute(params![id, mark.at, mark.live])?;
            }
            done.execute(params![series_id, label])?;
        }
        Ok(())
    }

    /// Un-marking an episode also forgets the dates that wait for the ones after it.
    pub(crate) fn forget_carried_dates_from(&self, series_id: i64, number: f64) -> Result<()> {
        let mut stmt = self.conn.prepare_cached("SELECT episode FROM carried_dates WHERE series_id=?1")?;
        let waiting: Vec<String> =
            stmt.query_map([series_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        if waiting.is_empty() {
            return Ok(());
        }
        let align = self.row_align(series_id, chrono::Utc::now().timestamp())?;
        let from = align.to_canonical(number).unwrap_or(0.0);
        for episode in waiting {
            if super::episodes::parse_ep_number(&episode).is_some_and(|n| n >= from) {
                self.conn.execute(
                    "DELETE FROM carried_dates WHERE series_id=?1 AND episode=?2",
                    params![series_id, episode],
                )?;
            }
        }
        Ok(())
    }

    /// Progress copied to a row from the same show on another site: its episodes were watched when
    /// they were watched there, not now.
    pub(crate) fn date_from_twins(&self, series_id: i64, twins: &[i64]) -> Result<()> {
        let now = chrono::Utc::now().timestamp();
        let mut known = WatchDates::new();
        let mut stmt = self.conn.prepare_cached(
            "SELECT number, seen_at FROM episodes WHERE series_id=?1 AND seen=1 AND seen_at IS NOT NULL",
        )?;
        for &twin in twins.iter().filter(|&&t| t != series_id) {
            let align = self.row_align(twin, now)?;
            let marks = stmt.query_map([twin], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for mark in marks {
                let (number, at) = mark?;
                keep_earliest(&mut known, &canonical_episode_label(align, &number), WatchMark { at, live: false });
            }
        }
        if known.is_empty() {
            return Ok(());
        }
        let align = self.row_align(series_id, now)?;
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id, number FROM episodes WHERE series_id=?1 AND seen=1 AND seen_at IS NULL")?;
        let undated: Vec<(i64, String)> =
            stmt.query_map([series_id], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        for (id, number) in undated {
            if let Some(mark) = known.get(&canonical_episode_label(align, &number)) {
                self.conn.execute("UPDATE episodes SET seen_at=?2 WHERE id=?1", params![id, mark.at])?;
            }
        }
        Ok(())
    }
}
