//! The user's watch state of an anime (`series.watch_status`): Watching, Planned,
//! Completed, Paused, Dropped. NULL means "derived": followed -> watching, "Ya lo vi"
//! (`watched_externally`) -> completed, backlog `want` -> planned. The state belongs to the
//! show, not to one site row, so it is always written to the whole canonical group.
use super::*;

pub const WATCH_STATUSES: [&str; 5] = ["watching", "planned", "completed", "paused", "dropped"];

pub fn is_watch_status(s: &str) -> bool {
    WATCH_STATUSES.contains(&s)
}

/// The one rule for a row's effective state, as SQL over `series s`. A row without an
/// explicit state borrows the one a twin row (same AniList id) carries, so a follow carried
/// to a new site never "un-pauses" the show.
pub const EFFECTIVE_STATUS_SQL: &str = "COALESCE(s.watch_status,
    (SELECT t.watch_status FROM series t WHERE t.anilist_id = s.anilist_id AND s.anilist_id IS NOT NULL
        AND t.watch_status IS NOT NULL ORDER BY t.id LIMIT 1),
    CASE WHEN s.followed=1 THEN 'watching'
         WHEN s.watched_externally=1 THEN 'completed'
         WHEN s.backlog_status='want' THEN 'planned' END)";

/// The same rule over an already-loaded group: the first explicit state, else derived from the flags.
pub fn effective_status<'a>(
    explicit: impl IntoIterator<Item = Option<&'a str>>,
    followed: bool,
    watched_externally: bool,
    want: bool,
) -> Option<String> {
    if let Some(s) = explicit.into_iter().flatten().next() {
        return Some(s.to_string());
    }
    if followed {
        Some("watching".into())
    } else if watched_externally {
        Some("completed".into())
    } else if want {
        Some("planned".into())
    } else {
        None
    }
}

/// `parse_ep_number` packs "SxE" as S*100000+E; such numbers never mean "the next episode".
const PACKED_EPISODE_NUMBER: f64 = 100_000.0;

/// What a refresh learned about a show after inserting new episodes.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct NewEpisodeEffect {
    /// The show is Watching now: its new episodes count for notifications.
    pub notify: bool,
    /// A Completed show got an episode past its highest seen one and went back to Watching.
    pub new_season: bool,
}

/// `settings` key of the cached map "AniList id of a Completed show -> AniList id of its
/// releasing, unfollowed sequel" (JSON object). Only `refresh` writes it.
pub const NEW_SEASON_MAP_KEY: &str = "new_season_map";
/// Set once the first check has recorded the sequels that already existed, without announcing them.
pub const NEW_SEASON_SEEDED_KEY: &str = "new_season_seeded";
/// More announcements than this in one refresh collapse into one summary notification.
pub const NEW_SEASON_SUMMARY_OVER: usize = 3;

/// A Completed show (AniList-linked) whose sequel the new-season check should look up.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSeasonCandidate {
    pub anilist_id: i64,
    pub title: String,
}

impl Db {
    /// Effective state of the show `series_id` belongs to; `None` when it is not tracked at all.
    pub fn effective_watch_status(&self, series_id: i64) -> Result<Option<String>> {
        let ids = self.canonical_series_ids(series_id)?;
        let mut explicit: Vec<Option<String>> = Vec::new();
        let (mut followed, mut watched, mut want) = (false, false, false);
        for id in ids {
            let r = self.conn.query_row(
                "SELECT watch_status, followed, watched_externally, backlog_status FROM series WHERE id=?1",
                [id],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, i64>(1)? != 0,
                        r.get::<_, i64>(2)? != 0,
                        r.get::<_, Option<String>>(3)?,
                    ))
                },
            )?;
            explicit.push(r.0);
            followed |= r.1;
            watched |= r.2;
            want |= r.3.as_deref() == Some("want");
        }
        Ok(effective_status(explicit.iter().map(|o| o.as_deref()), followed, watched, want))
    }

    /// Set (`Some`) or clear (`None` = derived) the state of the whole canonical group.
    /// Anything but Planned follows the show when it is not followed yet.
    pub fn set_watch_status_canonical(&self, series_id: i64, status: Option<&str>) -> Result<usize> {
        if let Some(s) = status {
            if !is_watch_status(s) {
                return Err(anyhow::anyhow!("unknown watch status: {s}"));
            }
        }
        let ids = self.canonical_series_ids(series_id)?;
        let ids = if ids.is_empty() { vec![series_id] } else { ids };
        let tx = self.conn.unchecked_transaction()?;
        if status.is_some_and(|s| s != "planned") {
            let any_followed: bool = self.conn.query_row(
                &format!(
                    "SELECT EXISTS(SELECT 1 FROM series WHERE id IN ({}) AND followed=1)",
                    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
                ),
                [],
                |r| r.get(0),
            )?;
            if !any_followed {
                self.set_followed_canonical(series_id, true)?;
            }
        }
        let mut n = 0;
        for id in &ids {
            n += self.conn.execute("UPDATE series SET watch_status=?1 WHERE id=?2", (status, id))?;
        }
        tx.commit()?;
        Ok(n)
    }

    /// Followed rows of `source_id` a refresh should scrape: effective state Watching or
    /// Completed (Completed keeps looking for a new season). Paused, Dropped and Planned are skipped.
    pub fn list_refreshable(&self, source_id: i64) -> Result<Vec<crate::models::Series>> {
        let sql = format!(
            "SELECT s.id, s.slug, s.title, s.url, s.cover_url, s.is_airing, s.followed, s.next_episode_at,
                    s.site_episode_count, s.next_episode_estimated
             FROM series s
             WHERE s.source_id=?1 AND s.followed=1 AND s.slug NOT LIKE 'anilist-%'
               AND {EFFECTIVE_STATUS_SQL} IN ('watching','completed')
             ORDER BY s.title"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt
            .query_map([source_id], Self::row_to_series)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// AniList ids of what the user has paused, dropped or completed.
    pub fn shelved_anilist_ids(&self) -> Result<std::collections::HashSet<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT anilist_id FROM series
             WHERE anilist_id IS NOT NULL AND watch_status IN ('paused', 'dropped', 'completed')",
        )?;
        let ids = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// Is the show on no site yet, only a placeholder?
    pub fn on_no_site(&self, anilist_id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM series WHERE anilist_id=?1 AND slug NOT LIKE 'anilist-%')",
            [anilist_id],
            |r| r.get(0),
        )?)
    }

    /// Highest parsed episode number of a row (0-based sentinel `None` when it has none).
    pub fn max_episode_number_of(&self, series_id: i64) -> Result<Option<f64>> {
        let mut stmt = self.conn.prepare("SELECT number FROM episodes WHERE series_id=?1")?;
        let nums = stmt.query_map([series_id], |r| r.get::<_, String>(0))?;
        let mut best: Option<f64> = None;
        for n in nums {
            if let Some(v) = super::episodes::parse_ep_number(&n?) {
                best = Some(best.map_or(v, |b| b.max(v)));
            }
        }
        Ok(best)
    }

    /// Call after a refresh inserted episodes into `series_id`; `before_max` is the row's highest
    /// episode number before the insert. A Completed show with seen episodes whose new episode is
    /// above its highest seen one goes back to Watching (a new season under the same slug).
    pub fn after_new_episodes(&self, series_id: i64, before_max: Option<f64>) -> Result<NewEpisodeEffect> {
        let mut status = self.effective_watch_status(series_id)?;
        let mut effect = NewEpisodeEffect::default();
        if status.as_deref() == Some("completed") {
            let mut stmt = self.conn.prepare("SELECT number, seen FROM episodes WHERE series_id=?1")?;
            let rows = stmt
                .query_map([series_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut max_seen: Option<f64> = None;
            for (n, seen) in &rows {
                if *seen {
                    if let Some(v) = super::episodes::parse_ep_number(n) {
                        max_seen = Some(max_seen.map_or(v, |m| m.max(v)));
                    }
                }
            }
            if let Some(ms) = max_seen {
                // A new season shows up as the next whole episode(s): not a special (13.5), not a
                // season-packed number ("2x05" = 200005) and not a jump of more than 2.
                // No previous episode (first scrape of the row) means nothing is "new" yet.
                let floor = before_max.map_or(ms, |b| b.max(ms));
                let has_new = before_max.is_some()
                    && floor < PACKED_EPISODE_NUMBER
                    && rows
                        .iter()
                        .filter_map(|(n, _)| super::episodes::parse_ep_number(n))
                        .any(|v| v.fract() == 0.0 && v < PACKED_EPISODE_NUMBER && v > floor && v <= floor + 2.0);
                if has_new {
                    self.set_watch_status_canonical(series_id, Some("watching"))?;
                    status = Some("watching".into());
                    effect.new_season = true;
                }
            }
        }
        effect.notify = status.as_deref() == Some("watching");
        Ok(effect)
    }

    /// Completed shows with an AniList id, one per id: one scan of `series`, no catalog work.
    pub fn completed_new_season_candidates(&self) -> Result<Vec<NewSeasonCandidate>> {
        struct Row {
            anilist_id: i64,
            title: String,
            explicit: Option<String>,
            followed: bool,
            watched: bool,
            want: bool,
        }
        let mut stmt = self.conn.prepare(
            "SELECT anilist_id, title, watch_status, followed, watched_externally, backlog_status
             FROM series
             WHERE anilist_id IS NOT NULL
               AND (watch_status IS NOT NULL OR followed=1 OR watched_externally=1)
             ORDER BY id ASC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Row {
                    anilist_id: r.get(0)?,
                    title: r.get(1)?,
                    explicit: r.get(2)?,
                    followed: r.get::<_, i64>(3)? != 0,
                    watched: r.get::<_, i64>(4)? != 0,
                    want: r.get::<_, Option<String>>(5)?.as_deref() == Some("want"),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut by_id: std::collections::BTreeMap<i64, Vec<Row>> = std::collections::BTreeMap::new();
        for r in rows {
            by_id.entry(r.anilist_id).or_default().push(r);
        }
        let mut out = Vec::new();
        for (al, group) in by_id {
            let st = effective_status(
                group.iter().map(|r| r.explicit.as_deref()),
                group.iter().any(|r| r.followed),
                group.iter().any(|r| r.watched),
                group.iter().any(|r| r.want),
            );
            if st.as_deref() == Some("completed") {
                let title = group.iter().map(|r| r.title.clone()).min_by_key(|t| t.chars().count()).unwrap_or_default();
                out.push(NewSeasonCandidate { anilist_id: al, title });
            }
        }
        Ok(out)
    }

    /// The RELEASING/HIATUS sequel of `anilist_id` that no followed row has. Relations walk only
    /// (a few primary-key lookups): never the title scan, so it is safe under the `state.db` lock.
    pub fn unfollowed_releasing_sequel(&self, anilist_id: i64) -> Result<Option<i64>> {
        let Some(seq) = self.releasing_sequel_via_relations(anilist_id)? else { return Ok(None) };
        Ok(if self.is_anilist_followed(seq)? { None } else { Some(seq) })
    }

    fn is_anilist_followed(&self, anilist_id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM series WHERE anilist_id=?1 AND followed=1)",
            [anilist_id],
            |r| r.get(0),
        )?)
    }

    pub fn save_new_season_map(&self, map: &std::collections::BTreeMap<i64, i64>) -> Result<()> {
        let obj: std::collections::BTreeMap<String, i64> = map.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        self.set_setting(NEW_SEASON_MAP_KEY, &serde_json::to_string(&obj)?)
    }

    /// The cached map written by the last refresh, minus sequels followed since then.
    pub fn load_new_season_map(&self) -> Result<std::collections::HashMap<i64, i64>> {
        let raw = self.get_setting(NEW_SEASON_MAP_KEY)?.unwrap_or_default();
        let obj: std::collections::HashMap<String, i64> = serde_json::from_str(&raw).unwrap_or_default();
        let mut out = std::collections::HashMap::new();
        for (k, seq) in obj {
            if let Ok(al) = k.parse::<i64>() {
                if !self.is_anilist_followed(seq)? {
                    out.insert(al, seq);
                }
            }
        }
        Ok(out)
    }

    /// Sequels of `map` not announced yet (`new_season_notified:<sequel>` unset). The first call
    /// ever only records the sequels that already exist, silently, and returns nothing.
    /// The caller emits the notifications, then calls `mark_new_seasons_notified`.
    pub fn unannounced_new_seasons(&self, map: &std::collections::BTreeMap<i64, i64>) -> Result<Vec<(i64, i64)>> {
        if self.get_setting(NEW_SEASON_SEEDED_KEY)?.is_none() {
            let seqs: Vec<i64> = map.values().copied().collect();
            self.mark_new_seasons_notified(&seqs)?;
            // Seeded only once the catalog has relation rows: before that the map is empty by
            // lack of data, and sequels found after the first catalog sync are not "fresh".
            let has_relations: bool =
                self.conn.query_row("SELECT EXISTS(SELECT 1 FROM anilist_catalog_relations)", [], |r| r.get(0))?;
            if has_relations {
                self.set_setting(NEW_SEASON_SEEDED_KEY, "1")?;
            }
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        for (&al, &seq) in map {
            if self.get_setting(&format!("new_season_notified:{seq}"))?.is_none() {
                out.push((al, seq));
            }
        }
        Ok(out)
    }

    pub fn mark_new_seasons_notified(&self, sequels: &[i64]) -> Result<()> {
        for seq in sequels {
            self.set_setting(&format!("new_season_notified:{seq}"), "1")?;
        }
        Ok(())
    }

    /// `new_season_anilist_id` of the show `series_id` belongs to, read from the cached map and
    /// only while the show is still Completed. Never walks the catalog.
    pub fn new_season_for_series(&self, series_id: i64) -> Result<Option<i64>> {
        if self.effective_watch_status(series_id)?.as_deref() != Some("completed") {
            return Ok(None);
        }
        let mut al: Option<i64> = None;
        for id in self.canonical_series_ids(series_id)? {
            al = self
                .conn
                .query_row("SELECT anilist_id FROM series WHERE id=?1", [id], |r| r.get::<_, Option<i64>>(0))
                .ok()
                .flatten();
            if al.is_some() {
                break;
            }
        }
        let Some(al) = al else { return Ok(None) };
        Ok(self.load_new_season_map()?.get(&al).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_support::*;

    fn mk(slug: &str, title: &str) -> crate::models::Series {
        let mut s = mk_airing(slug, title, None);
        s.is_airing = true;
        s
    }

    fn ep(db: &Db, sid: i64, n: &str, seen: bool) {
        db.insert_episode(&crate::models::Episode {
            id: 0, series_id: sid, number: n.into(), title: None, url: format!("u/{sid}/{n}"),
            released_at: None, seen, download_path: None, download_status: None,
        })
        .unwrap();
        if seen {
            db.set_seen_cascade(sid, n, true).unwrap();
        }
    }

    fn two_sites(db: &Db) -> (i64, i64, i64) {
        let a = db.upsert_source("A", "https://a", "animeytx").unwrap();
        let b = db.upsert_source("B", "https://b", "tioanime").unwrap();
        let ra = db.upsert_series(a, &mk("x", "Show X")).unwrap();
        let rb = db.upsert_series(b, &mk("x", "Show X")).unwrap();
        db.set_anilist_id(ra, 7).unwrap();
        db.set_anilist_id(rb, 7).unwrap();
        (a, ra, rb)
    }

    fn status_of(db: &Db, id: i64) -> Option<String> {
        db.conn.query_row("SELECT watch_status FROM series WHERE id=?1", [id], |r| r.get(0)).unwrap()
    }

    #[test]
    fn effective_state_is_derived_until_set() {
        let db = Db::open(":memory:").unwrap();
        let (_, ra, _) = two_sites(&db);
        assert_eq!(db.effective_watch_status(ra).unwrap(), None);
        db.set_followed_canonical(ra, true).unwrap();
        assert_eq!(db.effective_watch_status(ra).unwrap().as_deref(), Some("watching"));
        db.set_followed_canonical(ra, false).unwrap();
        db.set_watched_externally(ra, true).unwrap();
        assert_eq!(db.effective_watch_status(ra).unwrap().as_deref(), Some("completed"));
        db.set_watched_externally(ra, false).unwrap();
        db.set_backlog_status(ra, Some("want")).unwrap();
        assert_eq!(db.effective_watch_status(ra).unwrap().as_deref(), Some("planned"));
    }

    #[test]
    fn setting_the_state_writes_every_site_row_and_follows() {
        let db = Db::open(":memory:").unwrap();
        let (_, ra, rb) = two_sites(&db);
        db.set_watch_status_canonical(ra, Some("paused")).unwrap();
        assert_eq!(status_of(&db, ra).as_deref(), Some("paused"));
        assert_eq!(status_of(&db, rb).as_deref(), Some("paused"));
        let followed: i64 = db.conn.query_row("SELECT followed FROM series WHERE id=?1", [rb], |r| r.get(0)).unwrap();
        assert_eq!(followed, 1);
        assert!(db.set_watch_status_canonical(ra, Some("bogus")).is_err());
        // back to derived
        db.set_watch_status_canonical(rb, None).unwrap();
        assert_eq!(status_of(&db, ra), None);
        assert_eq!(db.effective_watch_status(ra).unwrap().as_deref(), Some("watching"));
    }

    #[test]
    fn planned_does_not_follow_and_unfollow_clears_the_state() {
        let db = Db::open(":memory:").unwrap();
        let (_, ra, rb) = two_sites(&db);
        db.set_watch_status_canonical(ra, Some("planned")).unwrap();
        let followed: i64 = db.conn.query_row("SELECT followed FROM series WHERE id=?1", [ra], |r| r.get(0)).unwrap();
        assert_eq!(followed, 0);
        db.set_watch_status_canonical(ra, Some("dropped")).unwrap();
        db.set_followed_canonical(rb, false).unwrap();
        assert_eq!(status_of(&db, ra), None);
        assert_eq!(status_of(&db, rb), None);
    }

    #[test]
    fn refresh_scrapes_only_watching_and_completed_rows() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("A", "https://a", "animeytx").unwrap();
        let mut ids = Vec::new();
        for (i, st) in [None, Some("watching"), Some("completed"), Some("paused"), Some("dropped"), Some("planned")]
            .into_iter()
            .enumerate()
        {
            let id = db.upsert_series(src, &mk(&format!("s{i}"), &format!("Show {i}"))).unwrap();
            db.set_followed(id, true).unwrap();
            if let Some(st) = st {
                db.conn.execute("UPDATE series SET watch_status=?1 WHERE id=?2", (st, id)).unwrap();
            }
            ids.push(id);
        }
        let got: Vec<i64> = db.list_refreshable(src).unwrap().into_iter().map(|s| s.id).collect();
        assert_eq!(got, vec![ids[0], ids[1], ids[2]]);
    }

    #[test]
    fn only_watching_shows_are_pending_across_sites() {
        let db = Db::open(":memory:").unwrap();
        let (a, ra, rb) = two_sites(&db);
        db.set_followed_canonical(ra, true).unwrap();
        ep(&db, ra, "1", false);
        ep(&db, rb, "1", false);
        let prio = vec!["animeytx".to_string(), "tioanime".to_string()];
        assert_eq!(db.pending_count(a, &prio).unwrap(), 1);
        for st in ["paused", "dropped", "completed", "planned"] {
            db.set_watch_status_canonical(ra, Some(st)).unwrap();
            assert_eq!(db.pending_count(a, &prio).unwrap(), 0, "{st}");
            assert!(db.list_pending(a, PendingSort::RemainingAsc, &prio).unwrap().is_empty(), "{st}");
        }
        db.set_watch_status_canonical(ra, Some("watching")).unwrap();
        assert_eq!(db.pending_count(a, &prio).unwrap(), 1);
    }

    #[test]
    fn completed_show_with_an_episode_past_the_seen_ones_goes_back_to_watching() {
        let db = Db::open(":memory:").unwrap();
        let (_, ra, rb) = two_sites(&db);
        ep(&db, ra, "1", true);
        ep(&db, ra, "2", true);
        db.set_watch_status_canonical(ra, Some("completed")).unwrap();
        let before = db.max_episode_number_of(ra).unwrap();
        ep(&db, ra, "3", false);
        let effect = db.after_new_episodes(ra, before).unwrap();
        assert!(effect.new_season && effect.notify);
        assert_eq!(status_of(&db, rb).as_deref(), Some("watching"));
    }

    #[test]
    fn completed_show_with_no_seen_episodes_is_not_flipped() {
        let db = Db::open(":memory:").unwrap();
        let (_, ra, _) = two_sites(&db);
        db.set_watched_externally(ra, true).unwrap();
        let before = db.max_episode_number_of(ra).unwrap();
        ep(&db, ra, "1", false);
        let effect = db.after_new_episodes(ra, before).unwrap();
        assert!(!effect.new_season && !effect.notify);
        assert_eq!(db.effective_watch_status(ra).unwrap().as_deref(), Some("completed"));
    }

    #[test]
    fn paused_show_never_notifies() {
        let db = Db::open(":memory:").unwrap();
        let (_, ra, _) = two_sites(&db);
        db.set_watch_status_canonical(ra, Some("paused")).unwrap();
        ep(&db, ra, "1", false);
        let effect = db.after_new_episodes(ra, None).unwrap();
        assert!(!effect.notify && !effect.new_season);
    }

    #[test]
    fn releasing_sequel_of_a_completed_show_is_announced_once_until_followed() {
        let db = Db::open(":memory:").unwrap();
        let (_, ra, _) = two_sites(&db);
        db.upsert_catalog_anime(&catalog_anime(7, "Show X", &[]), 0).unwrap();
        db.upsert_catalog_anime(&catalog_anime(8, "Show X Season 2", &[]), 1).unwrap();
        db.conn.execute("UPDATE anilist_catalog SET status='FINISHED', start_date=20200101 WHERE id=7", []).unwrap();
        db.conn.execute("UPDATE anilist_catalog SET status='RELEASING', start_date=20240101, format='TV' WHERE id=8", []).unwrap();
        db.conn.execute(
            "INSERT INTO anilist_catalog_relations(anilist_id, related_id, relation_type) VALUES (7, 8, 'SEQUEL')",
            [],
        )
        .unwrap();
        assert!(db.completed_new_season_candidates().unwrap().is_empty(), "not completed yet");
        db.set_watch_status_canonical(ra, Some("completed")).unwrap();
        let cands = db.completed_new_season_candidates().unwrap();
        assert_eq!(cands.iter().map(|c| c.anilist_id).collect::<Vec<_>>(), vec![7]);
        assert_eq!(db.unfollowed_releasing_sequel(7).unwrap(), Some(8));
        let map: std::collections::BTreeMap<i64, i64> = [(7, 8)].into();
        // Nothing is cached yet: detail and library show no chip until a refresh ran.
        assert_eq!(db.new_season_for_series(ra).unwrap(), None);
        db.save_new_season_map(&map).unwrap();
        assert_eq!(db.new_season_for_series(ra).unwrap(), Some(8));
        db.conn.execute("DELETE FROM settings WHERE key='new_season_seeded'", []).unwrap();
        // First run seeds silently, later runs announce once.
        assert!(db.unannounced_new_seasons(&map).unwrap().is_empty(), "first run is silent");
        assert!(db.unannounced_new_seasons(&map).unwrap().is_empty());
        let map2: std::collections::BTreeMap<i64, i64> = [(7, 8), (9, 10)].into();
        let fresh = db.unannounced_new_seasons(&map2).unwrap();
        assert_eq!(fresh, vec![(9, 10)]);
        db.mark_new_seasons_notified(&[10]).unwrap();
        assert!(db.unannounced_new_seasons(&map2).unwrap().is_empty(), "once per sequel");
        // a paused show shows no chip even with a cached sequel
        db.set_watch_status_canonical(ra, Some("paused")).unwrap();
        assert_eq!(db.new_season_for_series(ra).unwrap(), None);
        db.set_watch_status_canonical(ra, Some("completed")).unwrap();
        // following the sequel removes the chip
        let src = db.upsert_source("C", "https://c", "jkanime").unwrap();
        let seq = db.upsert_series(src, &mk("x2", "Show X Season 2")).unwrap();
        db.set_anilist_id(seq, 8).unwrap();
        db.set_followed_canonical(seq, true).unwrap();
        assert_eq!(db.new_season_for_series(ra).unwrap(), None);
    }

    fn flips(db: &Db, ra: i64, seen: &[&str], new: &str) -> bool {
        for n in seen {
            ep(db, ra, n, true);
        }
        db.set_watch_status_canonical(ra, Some("completed")).unwrap();
        let before = db.max_episode_number_of(ra).unwrap();
        ep(db, ra, new, false);
        db.after_new_episodes(ra, before).unwrap().new_season
    }

    #[test]
    fn only_the_next_whole_episode_flips_a_completed_show() {
        for (seen, new, expect) in [
            (vec!["11", "12"], "13", true),
            (vec!["11", "12"], "14", true),
            (vec!["11", "12"], "15", false),
            (vec!["11", "12"], "13.5", false),
            (vec!["11", "12"], "12.5", false),
            (vec!["1x11", "1x12"], "1x13", false),
            (vec!["11", "12"], "2x01", false),
        ] {
            let db = Db::open(":memory:").unwrap();
            let (_, ra, _) = two_sites(&db);
            assert_eq!(flips(&db, ra, &seen, new), expect, "{seen:?} + {new}");
        }
    }

    #[test]
    fn the_twin_status_pick_is_the_lowest_id_row() {
        let db = Db::open(":memory:").unwrap();
        let (a, ra, rb) = two_sites(&db);
        let rc = db.upsert_series(a, &mk("y", "Show X Again")).unwrap();
        db.set_anilist_id(rc, 7).unwrap();
        db.set_followed(rc, true).unwrap();
        db.conn.execute("UPDATE series SET watch_status='paused' WHERE id=?1", [rb]).unwrap();
        db.conn.execute("UPDATE series SET watch_status='dropped' WHERE id=?1", [ra]).unwrap();
        let sql = format!("SELECT {EFFECTIVE_STATUS_SQL} FROM series s WHERE s.id=?1");
        let got: Option<String> = db.conn.query_row(&sql, [rc], |r| r.get(0)).unwrap();
        assert_eq!(got.as_deref(), Some("dropped"), "ra < rb");
    }

    #[test]
    fn new_season_check_stays_cheap_at_real_size() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("A", "https://a", "animeytx").unwrap();
        let tx = db.conn.unchecked_transaction().unwrap();
        for i in 1..=22_000i64 {
            tx.execute(
                "INSERT INTO anilist_catalog (id, title, cover_url, format, episodes, average_score, url, sort_order, status, start_date)
                 VALUES (?1, ?2, NULL, 'TV', 12, 70, ?3, ?1, ?4, ?5)",
                (i, format!("Title {i}"), format!("https://anilist.co/anime/{i}"),
                 if i % 200 == 0 { "RELEASING" } else { "FINISHED" }, 20_000_000 + i),
            )
            .unwrap();
        }
        // 300 completed shows; a third have a relations row, the rest would hit the LIKE scan.
        for i in 1..=300i64 {
            tx.execute(
                "INSERT INTO series (source_id, slug, title, url, is_airing, anilist_id, followed, watch_status)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5, 1, 'completed')",
                (src, format!("c{i}"), format!("Title {i}"), format!("https://x/{i}"), i),
            )
            .unwrap();
            if i % 3 == 0 {
                tx.execute(
                    "INSERT INTO anilist_catalog_relations(anilist_id, related_id, relation_type) VALUES (?1, ?2, 'SEQUEL')",
                    (i, i + 200 - i % 200),
                )
                .unwrap();
            }
        }
        tx.commit().unwrap();

        let started = std::time::Instant::now();
        let cands = db.completed_new_season_candidates().unwrap();
        assert_eq!(cands.len(), 300);
        let mut found = 0;
        for c in &cands {
            if db.unfollowed_releasing_sequel(c.anilist_id).unwrap().is_some() {
                found += 1;
            }
        }
        let took = started.elapsed();
        assert!(found > 0);
        // The title-LIKE fallback would scan 22k rows 200 times; relations lookups take milliseconds.
        assert!(took < std::time::Duration::from_secs(2), "new-season check took {took:?}");
    }

    #[test]
    fn first_listing_of_a_row_never_flips_a_completed_show() {
        let db = Db::open(":memory:").unwrap();
        let (_, ra, _) = two_sites(&db);
        ep(&db, ra, "1", true);
        ep(&db, ra, "10", true);
        db.set_watch_status_canonical(ra, Some("completed")).unwrap();
        ep(&db, ra, "11", false);
        assert!(!db.after_new_episodes(ra, None).unwrap().new_season);
    }

    #[test]
    fn seeding_waits_for_catalog_relations() {
        let db = Db::open(":memory:").unwrap();
        let empty = std::collections::BTreeMap::new();
        assert!(db.unannounced_new_seasons(&empty).unwrap().is_empty());
        assert!(db.get_setting(NEW_SEASON_SEEDED_KEY).unwrap().is_none(), "no relations yet");
        db.upsert_catalog_anime(&catalog_anime(1, "A", &[]), 0).unwrap();
        db.conn
            .execute("INSERT INTO anilist_catalog_relations(anilist_id, related_id, relation_type) VALUES (1, 2, 'SEQUEL')", [])
            .unwrap();
        let map: std::collections::BTreeMap<i64, i64> = [(1, 2)].into();
        assert!(db.unannounced_new_seasons(&map).unwrap().is_empty(), "seeded silently");
        assert!(db.get_setting(NEW_SEASON_SEEDED_KEY).unwrap().is_some());
    }
}
