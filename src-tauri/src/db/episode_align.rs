use super::*;
use rusqlite::OptionalExtension;

/// Per-row episode alignment against an AniList catalog entry.
///
/// A row is cumulative when its site numbers episodes continuously across
/// multiple seasons (e.g. TioAnime's "27" for Season 3 Ep 3, where offset=24).
/// A row is non-cumulative when its site restarts numbering at 1 for each
/// season (e.g. animeyt's "3").
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowAlign {
    pub offset: i64,
    pub cumulative: bool,
}

/// Format an episode number without trailing ".0" for whole numbers (e.g. 3.0 -> "3", 12.5 -> "12.5").
pub fn format_ep_number(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

impl RowAlign {
    /// Pure constructor holding the alignment decision rule:
    /// A row is CUMULATIVE iff all of:
    /// - `offset > 0`
    /// - row has at least one numeric episode (`row_max` is Some)
    /// - `A` (aired count) is known and > 0 (`aired` is Some and > 0)
    /// - `|m - (offset + A)| < |m - A|` (strictly closer to offset+aired than to aired; ties are NOT cumulative)
    pub fn decide(offset: i64, aired: Option<i64>, row_max: Option<f64>) -> Self {
        let cumulative = if offset > 0 {
            if let (Some(a), Some(m)) = (aired, row_max) {
                if a > 0 {
                    let diff_cum = (m - (offset + a) as f64).abs();
                    let diff_non = (m - a as f64).abs();
                    diff_cum < diff_non
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };
        RowAlign { offset, cumulative }
    }

    /// Map a raw episode number to canonical space:
    /// - If cumulative: `n - offset` if `n > offset`; `None` if `n <= offset` (earlier season).
    /// - Otherwise: identity `Some(n)`.
    pub fn to_canonical(self, n: f64) -> Option<f64> {
        if self.cumulative {
            if n <= self.offset as f64 {
                None
            } else {
                Some(n - self.offset as f64)
            }
        } else {
            Some(n)
        }
    }

    /// Map a canonical episode number back to this row's raw number:
    /// - If cumulative: `c + offset`.
    /// - Otherwise: `c`.
    pub fn to_row(self, c: f64) -> f64 {
        if self.cumulative {
            c + self.offset as f64
        } else {
            c
        }
    }
}

impl Db {
    /// Compute the `RowAlign` for one series row at timestamp `now`.
    /// Rows without an `anilist_id` return `{ offset: 0, cumulative: false }`.
    pub(crate) fn row_align(&self, series_id: i64, now: i64) -> Result<RowAlign> {
        let anilist_id: Option<i64> = self
            .conn
            .query_row(
                "SELECT anilist_id FROM series WHERE id = ?1",
                [series_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();

        let Some(al_id) = anilist_id else {
            return Ok(RowAlign {
                offset: 0,
                cumulative: false,
            });
        };

        let offset = self.episode_offset(al_id)?.unwrap_or(0);

        let aired_count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM anilist_episode_map WHERE anilist_id = ?1 AND air_at IS NOT NULL AND air_at <= ?2",
            rusqlite::params![al_id, now],
            |r| r.get(0),
        )?;
        let aired = if aired_count > 0 { Some(aired_count) } else { None };

        let mut stmt = self
            .conn
            .prepare("SELECT number FROM episodes WHERE series_id = ?1")?;
        let numbers = stmt.query_map([series_id], |r| r.get::<_, String>(0))?;
        let mut row_max: Option<f64> = None;
        for num_res in numbers {
            let num_str = num_res?;
            if let Some(v) = crate::db::episodes::parse_ep_number(&num_str) {
                row_max = Some(match row_max {
                    Some(cur) => if v > cur { v } else { cur },
                    None => v,
                });
            }
        }

        Ok(RowAlign::decide(offset, aired, row_max))
    }
}

/// Episode-map facts for a batch of AniList ids, loaded with two statements so
/// callers that align many rows (Pendientes) avoid the per-row queries of
/// [`Db::row_align`]. Results are identical to `row_align`.
pub(crate) struct AlignPreload {
    offset: std::collections::HashMap<i64, i64>,
    aired: std::collections::HashMap<i64, i64>,
}

impl AlignPreload {
    /// Episode map entries already aired at `now` for `anilist_id`
    /// (`None` when zero, like the per-row query).
    pub(crate) fn aired(&self, anilist_id: i64) -> Option<i64> {
        self.aired.get(&anilist_id).copied().filter(|&c| c > 0)
    }

    /// Same result as `Db::row_align`, from already-loaded data: the row's
    /// `anilist_id` and all of its episode numbers.
    pub(crate) fn row_align<'a>(
        &self,
        anilist_id: Option<i64>,
        numbers: impl Iterator<Item = &'a str>,
    ) -> RowAlign {
        let Some(al_id) = anilist_id else {
            return RowAlign { offset: 0, cumulative: false };
        };
        let offset = self.offset.get(&al_id).copied().unwrap_or(0);
        let mut row_max: Option<f64> = None;
        for n in numbers {
            if let Some(v) = crate::db::episodes::parse_ep_number(n) {
                row_max = Some(match row_max {
                    Some(cur) => if v > cur { v } else { cur },
                    None => v,
                });
            }
        }
        RowAlign::decide(offset, self.aired(al_id), row_max)
    }
}

impl Db {
    /// `row_align` of many rows in three passes, for the statistics and the progress sync,
    /// which align every row with a seen mark (four statements per row, one by one).
    pub(crate) fn row_aligns(
        &self,
        series_ids: &[i64],
        now: i64,
    ) -> Result<std::collections::HashMap<i64, RowAlign>> {
        let mut linked: Vec<(i64, i64)> = Vec::new();
        for chunk in series_ids.chunks(5000) {
            let ids = chunk.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(",");
            let mut stmt = self.conn.prepare(&format!(
                "SELECT id, anilist_id FROM series WHERE id IN ({ids}) AND anilist_id IS NOT NULL"
            ))?;
            for row in stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
                linked.push(row?);
            }
        }
        let anilist_ids: Vec<i64> = linked.iter().map(|&(_, al)| al).collect();
        let preload = self.align_preload(&anilist_ids, now)?;

        // The episode numbers only decide anything for a later season (offset > 0).
        let offset_ids: Vec<i64> = linked
            .iter()
            .filter(|(_, al)| preload.offset.get(al).is_some_and(|&o| o > 0))
            .map(|&(id, _)| id)
            .collect();
        let mut numbers: std::collections::HashMap<i64, Vec<String>> = std::collections::HashMap::new();
        for chunk in offset_ids.chunks(5000) {
            let ids = chunk.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(",");
            let mut stmt = self
                .conn
                .prepare(&format!("SELECT series_id, number FROM episodes WHERE series_id IN ({ids})"))?;
            for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
                let (id, number) = row?;
                numbers.entry(id).or_default().push(number);
            }
        }

        let linked: std::collections::HashMap<i64, i64> = linked.into_iter().collect();
        Ok(series_ids
            .iter()
            .map(|&id| {
                let numbers = numbers.get(&id).into_iter().flatten().map(String::as_str);
                (id, preload.row_align(linked.get(&id).copied(), numbers))
            })
            .collect())
    }

    /// `row_aligns` for the statistics: each row is decided against the episodes aired when its
    /// highest one was added, not today. A row that stopped growing keeps its numbers while more
    /// episodes air, so a decision of today would count the same marks anew weeks later.
    ///
    /// Only for reading. `added_at` is of this computer, so two of them may decide differently:
    /// used for the progress sync, one could un-mark what was seen on the other.
    pub(crate) fn row_aligns_as_listed(
        &self,
        series_ids: &[i64],
        now: i64,
    ) -> Result<std::collections::HashMap<i64, RowAlign>> {
        let mut aligns = self.row_aligns(series_ids, now)?;
        let mut listed = self.conn.prepare(
            "SELECT number, CAST(strftime('%s', added_at) AS INTEGER) FROM episodes WHERE series_id = ?1",
        )?;
        let mut aired = self.conn.prepare(
            "SELECT COUNT(*), COUNT(CASE WHEN m.air_at <= ?2 THEN 1 END)
             FROM anilist_episode_map m JOIN series s ON s.anilist_id = m.anilist_id
             WHERE s.id = ?1 AND m.air_at IS NOT NULL",
        )?;
        // Only a later season is ever decided by its numbers.
        for (id, align) in aligns.iter_mut().filter(|(_, align)| align.offset > 0) {
            let mut highest: Option<(f64, Option<i64>)> = None;
            let rows = listed.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)))?;
            for row in rows {
                let (number, added) = row?;
                let Some(number) = crate::db::episodes::parse_ep_number(&number) else { continue };
                if highest.is_none_or(|(best, _)| number > best) {
                    highest = Some((number, added));
                }
            }
            let Some((number, Some(added))) = highest else { continue };
            let (dated, aired): (i64, i64) =
                aired.query_row([*id, added.min(now)], |r| Ok((r.get(0)?, r.get(1)?)))?;
            // At least one: a site can post an episode hours before its air time.
            let aired = (dated > 0).then_some(aired.max(1));
            *align = RowAlign::decide(align.offset, aired, Some(number));
        }
        Ok(aligns)
    }

    /// Batched equivalent of `episode_offset` + the aired-count query of
    /// `row_align` for every id in `anilist_ids`.
    pub(crate) fn align_preload(&self, anilist_ids: &[i64], now: i64) -> Result<AlignPreload> {
        let mut pre = AlignPreload {
            offset: std::collections::HashMap::new(),
            aired: std::collections::HashMap::new(),
        };
        for chunk in anilist_ids.chunks(5000) {
            let ids = chunk.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(",");
            // Offset comes from the lowest mapped episode (PK is (anilist_id, episode)).
            let mut stmt = self.conn.prepare(&format!(
                "SELECT m.anilist_id, m.episode, m.absolute FROM anilist_episode_map m
                 WHERE m.anilist_id IN ({ids})
                   AND m.episode = (SELECT MIN(episode) FROM anilist_episode_map
                                    WHERE anilist_id = m.anilist_id)"
            ))?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, Option<i64>>(2)?))
            })?;
            for row in rows {
                let (al, ep, abs) = row?;
                if let Some(abs) = abs {
                    pre.offset.insert(al, abs - ep);
                }
            }
            let mut stmt = self.conn.prepare(&format!(
                "SELECT anilist_id, COUNT(*) FROM anilist_episode_map
                 WHERE anilist_id IN ({ids}) AND air_at IS NOT NULL AND air_at <= ?1
                 GROUP BY anilist_id"
            ))?;
            let rows = stmt.query_map([now], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows {
                let (al, c) = row?;
                pre.aired.insert(al, c);
            }
        }
        Ok(pre)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_align_decide_and_conversion_rules() {
        // Must-pass example 1 from spec:
        let cum = RowAlign::decide(24, Some(3), Some(27.0));
        assert_eq!(cum, RowAlign { offset: 24, cumulative: true });

        assert_eq!(RowAlign::decide(24, Some(3), Some(3.0)), RowAlign { offset: 24, cumulative: false });
        assert_eq!(RowAlign::decide(0, Some(3), Some(27.0)), RowAlign { offset: 0, cumulative: false });
        assert_eq!(RowAlign::decide(24, None, Some(27.0)), RowAlign { offset: 24, cumulative: false });
        assert_eq!(RowAlign::decide(24, Some(3), None), RowAlign { offset: 24, cumulative: false });

        // A tie: midpoint between 3 and 27 is 15. |15 - 27| = 12 == |15 - 3| = 12. Must NOT be cumulative.
        assert_eq!(RowAlign::decide(24, Some(3), Some(15.0)), RowAlign { offset: 24, cumulative: false });

        // Conversions
        assert_eq!(cum.to_canonical(27.0), Some(3.0));
        assert_eq!(cum.to_canonical(24.0), None);
        assert_eq!(cum.to_canonical(1.0), None);
        assert_eq!(cum.to_row(3.0), 27.0);

        let non_cum = RowAlign::decide(24, Some(3), Some(3.0));
        assert_eq!(non_cum.to_canonical(3.0), Some(3.0));
        assert_eq!(non_cum.to_canonical(1.0), Some(1.0));
        assert_eq!(non_cum.to_row(3.0), 3.0);
    }

    #[test]
    fn format_ep_number_cases() {
        assert_eq!(format_ep_number(3.0), "3");
        assert_eq!(format_ep_number(27.0), "27");
        assert_eq!(format_ep_number(12.5), "12.5");
        assert_eq!(format_ep_number(0.0), "0");
    }

    #[test]
    fn db_row_align_with_tensei_fixture() {
        let db = Db::open(":memory:").unwrap();
        let now = 1_700_000_000;
        let src_a = db.upsert_source("AnimeYT", "https://animeyt.cc", "animeytx").unwrap();
        let src_b = db.upsert_source("TioAnime", "https://tioanime.com", "tioanime").unwrap();

        let entries = vec![
            crate::anizip::MapEntry { episode: 1, season: 3, absolute: Some(25), air_at: Some(now - 14 * 86400) },
            crate::anizip::MapEntry { episode: 2, season: 3, absolute: Some(26), air_at: Some(now - 7 * 86400) },
            crate::anizip::MapEntry { episode: 3, season: 3, absolute: Some(27), air_at: Some(now) },
            crate::anizip::MapEntry { episode: 4, season: 3, absolute: Some(28), air_at: Some(now + 7 * 86400) },
        ];
        db.replace_episode_map(185756, &entries, now).unwrap();

        let sid_a = db.upsert_series(src_a, &crate::db::test_support::mk_airing("tensei-a", "Tensei", None)).unwrap();
        db.set_anilist_id(sid_a, 185756).unwrap();
        for i in 1..=3 {
            db.insert_episode(&crate::models::Episode {
                id: 0, series_id: sid_a, number: i.to_string(), title: None,
                url: format!("https://a/{i}"), released_at: None, seen: false,
                download_path: None, download_status: None,
            }).unwrap();
        }

        let sid_b = db.upsert_series(src_b, &crate::db::test_support::mk_airing("tensei-b", "Tensei", None)).unwrap();
        db.set_anilist_id(sid_b, 185756).unwrap();
        for i in 1..=27 {
            db.insert_episode(&crate::models::Episode {
                id: 0, series_id: sid_b, number: i.to_string(), title: None,
                url: format!("https://b/{i}"), released_at: None, seen: false,
                download_path: None, download_status: None,
            }).unwrap();
        }

        let align_a = db.row_align(sid_a, now).unwrap();
        assert_eq!(align_a, RowAlign { offset: 24, cumulative: false });

        let align_b = db.row_align(sid_b, now).unwrap();
        assert_eq!(align_b, RowAlign { offset: 24, cumulative: true });

        // Unlinked row returns offset 0, cumulative false
        let sid_unlinked = db.upsert_series(src_a, &crate::db::test_support::mk_airing("unlinked", "Unlinked", None)).unwrap();
        assert_eq!(db.row_align(sid_unlinked, now).unwrap(), RowAlign { offset: 0, cumulative: false });
    }

    #[test]
    fn align_preload_matches_row_align() {
        let db = Db::open(":memory:").unwrap();
        let now = 1_700_000_000;
        let src_a = db.upsert_source("AnimeYT", "https://animeyt.cc", "animeytx").unwrap();
        let mut ids = Vec::new();
        let mut al_ids = vec![777_777]; // no map at all
        for (al, abs_off, aired_all) in [(1i64, Some(24i64), true), (2, None, true), (3, Some(0), false)] {
            let entries: Vec<crate::anizip::MapEntry> = (1..=4)
                .map(|e| crate::anizip::MapEntry {
                    episode: e, season: 2, absolute: abs_off.map(|o| e + o),
                    air_at: if aired_all || e == 1 { Some(now - 86400) } else { Some(now + 86400) },
                })
                .collect();
            db.replace_episode_map(al, &entries, now).unwrap();
            al_ids.push(al);
        }
        // Lowest mapped episode has no absolute while later ones do: offset
        // comes from the lowest row only, so it must stay 0 like episode_offset.
        let entries: Vec<crate::anizip::MapEntry> = (1..=4)
            .map(|e| crate::anizip::MapEntry {
                episode: e, season: 2, absolute: if e == 1 { None } else { Some(e + 12) },
                air_at: Some(now - 86400),
            })
            .collect();
        db.replace_episode_map(4, &entries, now).unwrap();
        al_ids.push(4);
        for (i, (al, max)) in [(Some(1i64), 3), (Some(1), 27), (Some(2), 30), (Some(3), 2), (Some(4), 16), (Some(777_777), 5), (None, 9)]
            .into_iter().enumerate()
        {
            let sid = db.upsert_series(src_a, &crate::db::test_support::mk_airing(&format!("s{i}"), &format!("T{i}"), None)).unwrap();
            if let Some(al) = al { db.set_anilist_id(sid, al).unwrap(); }
            for n in 1..=max {
                db.insert_episode(&crate::models::Episode {
                    id: 0, series_id: sid, number: n.to_string(), title: None,
                    url: format!("u/{i}/{n}"), released_at: None, seen: false,
                    download_path: None, download_status: None,
                }).unwrap();
            }
            ids.push((sid, al, max));
        }
        let pre = db.align_preload(&al_ids, now).unwrap();
        let sids: Vec<i64> = ids.iter().map(|&(sid, ..)| sid).collect();
        let batched = db.row_aligns(&sids, now).unwrap();
        for (sid, al, max) in ids {
            assert_eq!(batched[&sid], db.row_align(sid, now).unwrap(), "batched series {sid}");
            let nums: Vec<String> = (1..=max).map(|n| n.to_string()).collect();
            let got = pre.row_align(al, nums.iter().map(|s| s.as_str()));
            assert_eq!(got, db.row_align(sid, now).unwrap(), "series {sid}");
        }
    }
}
