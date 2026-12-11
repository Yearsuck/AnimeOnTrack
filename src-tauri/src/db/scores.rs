//! The user's own score (0-10, half steps) and note, for anime (`series`) and manga.
//!
//! No schema of its own: the columns live on `series` and `manga`. Anime writes every
//! row of the show's canonical group (one show = one score, whatever site's row the user
//! opened it from); reads take any non-null value of the group, as the rows are
//! written together.

use super::Db;
use anyhow::{bail, Result};
use rusqlite::params;
use serde::Serialize;

pub const NOTE_MAX_CHARS: usize = 2000;

/// `None` clears the score. Must be 0..=10 in steps of 0.5.
pub fn validate_score(score: Option<f64>) -> Result<Option<f64>> {
    let Some(s) = score else { return Ok(None) };
    if !s.is_finite() || !(0.0..=10.0).contains(&s) {
        bail!("score must be between 0 and 10");
    }
    if (s * 2.0).fract() != 0.0 {
        bail!("score must be a multiple of 0.5");
    }
    Ok(Some(s))
}

/// Empty (or whitespace only) becomes `None`; more than 2000 characters (not bytes) is refused.
pub fn normalize_note(note: Option<String>) -> Result<Option<String>> {
    let Some(n) = note else { return Ok(None) };
    if n.trim().is_empty() {
        return Ok(None);
    }
    if n.chars().count() > NOTE_MAX_CHARS {
        bail!("note is longer than {NOTE_MAX_CHARS} characters");
    }
    Ok(Some(n))
}

/// Taste weight of a followed show: a flat +2 when unscored, else scaled by the user's
/// own score from -1.5 (score 0, like a discard) to +3.0 (score 10); about +2 at 7.5.
pub fn taste_weight(user_score: Option<f64>) -> f64 {
    match user_score {
        Some(s) => -1.5 + s.clamp(0.0, 10.0) * 0.45,
        None => 2.0,
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct UserReview {
    pub user_score: Option<f64>,
    pub user_note: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ScoreStats {
    /// Number of scored titles (one per show, not per site row).
    pub count: i64,
    pub average: Option<f64>,
    /// Titles per whole point, index 0..=10 (a 8.5 counts in 8, a 10 in 10).
    pub distribution: Vec<i64>,
}

pub fn score_stats(scores: &[f64]) -> ScoreStats {
    let mut distribution = vec![0i64; 11];
    for s in scores {
        distribution[(s.floor() as usize).min(10)] += 1;
    }
    let average = if scores.is_empty() {
        None
    } else {
        Some((scores.iter().sum::<f64>() / scores.len() as f64 * 100.0).round() / 100.0)
    };
    ScoreStats { count: scores.len() as i64, average, distribution }
}

impl Db {
    pub fn set_series_score(&self, series_id: i64, score: Option<f64>) -> Result<()> {
        let score = validate_score(score)?;
        for sid in self.canonical_series_ids(series_id)? {
            self.conn.execute("UPDATE series SET user_score=?1 WHERE id=?2", params![score, sid])?;
        }
        Ok(())
    }

    pub fn set_series_note(&self, series_id: i64, note: Option<String>) -> Result<()> {
        let note = normalize_note(note)?;
        for sid in self.canonical_series_ids(series_id)? {
            self.conn.execute("UPDATE series SET user_note=?1 WHERE id=?2", params![note, sid])?;
        }
        Ok(())
    }

    pub fn get_series_review(&self, series_id: i64) -> Result<UserReview> {
        let mut out = UserReview::default();
        for sid in self.canonical_series_ids(series_id)? {
            let (s, n): (Option<f64>, Option<String>) = self.conn.query_row(
                "SELECT user_score, user_note FROM series WHERE id=?1",
                [sid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            out.user_score = out.user_score.or(s);
            out.user_note = out.user_note.or(n);
        }
        Ok(out)
    }

    pub fn set_manga_score(&self, manga_id: i64, score: Option<f64>) -> Result<()> {
        let score = validate_score(score)?;
        self.conn.execute("UPDATE manga SET user_score=?1 WHERE id=?2", params![score, manga_id])?;
        Ok(())
    }

    pub fn set_manga_note(&self, manga_id: i64, note: Option<String>) -> Result<()> {
        let note = normalize_note(note)?;
        self.conn.execute("UPDATE manga SET user_note=?1 WHERE id=?2", params![note, manga_id])?;
        Ok(())
    }

    pub fn get_manga_review(&self, manga_id: i64) -> Result<UserReview> {
        Ok(self.conn.query_row(
            "SELECT user_score, user_note FROM manga WHERE id=?1",
            [manga_id],
            |r| Ok(UserReview { user_score: r.get(0)?, user_note: r.get(1)? }),
        )?)
    }

    /// Anime scores, one per canonical show.
    pub fn anime_score_stats(&self) -> Result<ScoreStats> {
        let keys = self.canonical_group_keys()?;
        let mut stmt = self.conn.prepare("SELECT id, user_score FROM series WHERE user_score IS NOT NULL ORDER BY id")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut per_show: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
        for (id, s) in rows {
            let key = keys.get(&id).cloned().unwrap_or_else(|| format!("id:{id}"));
            per_show.entry(key).or_insert(s);
        }
        let scores: Vec<f64> = per_show.into_values().collect();
        Ok(score_stats(&scores))
    }

    pub fn manga_score_stats(&self) -> Result<ScoreStats> {
        let mut stmt = self.conn.prepare("SELECT user_score FROM manga WHERE user_score IS NOT NULL")?;
        let scores = stmt.query_map([], |r| r.get::<_, f64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(score_stats(&scores))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_rules() {
        assert_eq!(validate_score(None).unwrap(), None);
        assert_eq!(validate_score(Some(8.5)).unwrap(), Some(8.5));
        assert_eq!(validate_score(Some(0.0)).unwrap(), Some(0.0));
        assert!(validate_score(Some(10.5)).is_err());
        assert!(validate_score(Some(-0.5)).is_err());
        assert!(validate_score(Some(7.3)).is_err());
        assert!(validate_score(Some(f64::NAN)).is_err());
    }

    #[test]
    fn note_rules_count_chars_not_bytes() {
        assert_eq!(normalize_note(Some("  ".into())).unwrap(), None);
        assert_eq!(normalize_note(Some(String::new())).unwrap(), None);
        assert_eq!(normalize_note(Some("hola".into())).unwrap().as_deref(), Some("hola"));
        let ok = "ñ".repeat(2000);
        assert!(normalize_note(Some(ok)).unwrap().is_some());
        assert!(normalize_note(Some("a".repeat(2001))).is_err());
    }

    #[test]
    fn stats_average_and_buckets() {
        let s = score_stats(&[8.5, 8.0, 10.0, 0.5]);
        assert_eq!(s.count, 4);
        assert_eq!(s.average, Some(6.75));
        assert_eq!(s.distribution[8], 2);
        assert_eq!(s.distribution[10], 1);
        assert_eq!(s.distribution[0], 1);
        assert_eq!(score_stats(&[]).average, None);
    }

    #[test]
    fn taste_weight_scales_with_score() {
        assert_eq!(taste_weight(None), 2.0);
        assert!(taste_weight(Some(10.0)) > 2.0);
        assert!(taste_weight(Some(2.0)) < 0.0);
    }

    #[test]
    fn manga_score_and_note_roundtrip() {
        let db = Db::open(":memory:").unwrap();
        let id = db
            .upsert_manga(&crate::db::manga::NewManga {
                anilist_id: 1,
                title: "T".into(),
                title_native: None,
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap();
        db.set_manga_score(id, Some(9.5)).unwrap();
        db.set_manga_note(id, Some("good".into())).unwrap();
        let r = db.get_manga_review(id).unwrap();
        assert_eq!((r.user_score, r.user_note.as_deref()), (Some(9.5), Some("good")));
        assert!(db.set_manga_score(id, Some(11.0)).is_err());
        db.set_manga_score(id, None).unwrap();
        db.set_manga_note(id, Some(String::new())).unwrap();
        assert_eq!(db.get_manga_review(id).unwrap(), UserReview::default());
        assert_eq!(db.manga_score_stats().unwrap().count, 0);
    }

    #[test]
    fn anime_score_writes_every_site_row_and_counts_once() {
        let db = Db::open(":memory:").unwrap();
        let a = db.upsert_source("A", "https://a", "animeytx").unwrap();
        let b = db.upsert_source("B", "https://b", "tioanime").unwrap();
        let mk = |slug: &str, title: &str| crate::models::Series {
            id: 0, slug: slug.into(), title: title.into(), url: format!("u-{slug}"),
            cover_url: None, is_airing: true, followed: true, next_episode_at: None,
            site_episode_count: None, next_episode_estimated: false,
        };
        let sa = db.upsert_series(a, &mk("op-a", "ONE PIECE")).unwrap();
        db.set_anilist_id(sa, 21).unwrap();
        let sb = db.upsert_series(b, &mk("op-b", "One Piece")).unwrap();
        db.set_anilist_id(sb, 21).unwrap();
        db.set_series_score(sb, Some(9.0)).unwrap();
        db.set_series_note(sa, Some("great".into())).unwrap();
        for id in [sa, sb] {
            let r = db.get_series_review(id).unwrap();
            assert_eq!((r.user_score, r.user_note.as_deref()), (Some(9.0), Some("great")));
        }
        let st = db.anime_score_stats().unwrap();
        assert_eq!((st.count, st.average), (1, Some(9.0)));
        db.set_series_score(sa, None).unwrap();
        assert_eq!(db.anime_score_stats().unwrap().count, 0);
    }
}
