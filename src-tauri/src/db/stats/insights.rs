//! The statistics screen's insights: minutes, funnel, top shows, the last 30 days, and what the
//! engaged franchises say about backlog, studios and eras.

use super::*;
use chrono::NaiveDate;

const TOP: usize = 8;

/// A series row the user has engaged with: followed, "Ya lo vi" or with a seen episode.
struct EngagedRow {
    title: String,
    anilist_id: Option<i64>,
    source_id: i64,
    watched_externally: bool,
    kind: Option<String>,
    available: i64,
    seen_cnt: i64,
    catalog_format: Option<String>,
    catalog_duration: Option<i64>,
    studio: Option<String>,
    start_date: Option<i64>,
    /// The row's effective watch state (`EFFECTIVE_STATUS_SQL`).
    status: Option<String>,
}

#[derive(Clone, Default)]
struct EngagedFranchise {
    per_site: HashMap<i64, (i64, i64)>, // source_id -> (available, seen)
    // Minutes per episode: the longest AniList duration among its rows,
    // else the longest format estimate (deterministic, row order must
    // not decide the price of a franchise's remaining episodes).
    catalog_minutes: Option<i64>,
    non_movie_catalog_minutes: Option<i64>,
    estimate_minutes: i64,
    non_movie_estimate_minutes: Option<i64>,
    any_watching: bool,
    any_external: bool,
    studios: HashSet<String>,
    start_dates: Vec<i64>,
}

impl EngagedFranchise {
    fn add(&mut self, row: EngagedRow) {
        let fmt = row.catalog_format.as_deref().or(row.kind.as_deref());
        let estimate = minutes_per_episode(fmt);
        let is_movie_or_music = matches!(
            fmt.map(|f| f.trim().to_uppercase()).as_deref(),
            Some("MOVIE") | Some("PELICULA") | Some("PELÍCULA") | Some("MUSIC")
        );

        self.any_watching |= row.status.as_deref() == Some("watching");
        self.any_external |= row.watched_externally;
        self.studios.extend(row.studio.filter(|studio| !studio.trim().is_empty()));
        self.start_dates.extend(row.start_date);
        // A paused, dropped, completed or planned row leaves nothing to watch. A row with no
        // state (a site that is not followed) does count: what was seen there is seen.
        if row.status.as_deref().is_none_or(|status| status == "watching") {
            self.add_site(row.source_id, row.available, row.seen_cnt);
        }

        // A non-positive AniList duration is missing data, not a
        // zero-minute episode (see `known_duration`).
        let catalog_duration = known_duration(row.catalog_duration);
        self.catalog_minutes = self.catalog_minutes.max(catalog_duration);
        if !is_movie_or_music {
            self.non_movie_catalog_minutes = self.non_movie_catalog_minutes.max(catalog_duration);
            self.non_movie_estimate_minutes = self.non_movie_estimate_minutes.max(Some(estimate));
        }
        self.estimate_minutes = self.estimate_minutes.max(estimate);
    }

    fn add_site(&mut self, source_id: i64, available: i64, seen: i64) {
        let bucket = self.per_site.entry(source_id).or_insert((0, 0));
        bucket.0 += available;
        bucket.1 += seen;
    }

    fn absorb(&mut self, child: &Self) {
        for (&source_id, &(available, seen)) in &child.per_site {
            self.add_site(source_id, available, seen);
        }
        self.any_watching |= child.any_watching;
        self.any_external |= child.any_external;
        self.catalog_minutes = self.catalog_minutes.max(child.catalog_minutes);
        self.non_movie_catalog_minutes = self.non_movie_catalog_minutes.max(child.non_movie_catalog_minutes);
        self.non_movie_estimate_minutes = self.non_movie_estimate_minutes.max(child.non_movie_estimate_minutes);
        self.estimate_minutes = self.estimate_minutes.max(child.estimate_minutes);
        self.studios.extend(child.studios.iter().cloned());
        self.start_dates.extend(&child.start_dates);
    }

    /// Episodes left to watch and their minutes.
    ///
    /// Sites are mirrors of the same episodes, so the most
    /// any site has minus the most any site has been marked (the
    /// roll-up's `real_seen` convention). A "Ya lo vi" franchise is
    /// claimed as watched: no backlog even if its scraped rows are unseen.
    fn backlog(&self) -> (i64, i64) {
        if !self.any_watching || self.any_external {
            return (0, 0);
        }
        let most_available = self.per_site.values().map(|&(avail, _)| avail).max().unwrap_or(0);
        let most_seen = self.per_site.values().map(|&(_, seen)| seen).max().unwrap_or(0);
        let remaining = (most_available - most_seen).max(0);
        // A TV member without a stored duration is priced at the TV estimate,
        // never at a movie member's runtime.
        let per_episode = match self.non_movie_estimate_minutes {
            Some(tv_estimate) => self.non_movie_catalog_minutes.unwrap_or(tv_estimate),
            None => self.catalog_minutes.unwrap_or(self.estimate_minutes),
        };
        (remaining, remaining * per_episode)
    }

    /// The decade its first entry started in.
    fn decade(&self) -> Option<i32> {
        let first = *self.start_dates.iter().min()?;
        let year = chrono::DateTime::from_timestamp(first, 0)?.year();
        Some((year / 10) * 10)
    }
}

/// The biggest counts first, then by title.
fn top_titles(titles: impl Iterator<Item = (String, i64)>) -> Vec<crate::models::TitleCount> {
    let mut top: Vec<_> = titles.map(|(title, count)| crate::models::TitleCount { title, count }).collect();
    top.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.title.cmp(&b.title)));
    top.truncate(TOP);
    top
}

fn top_studios(franchises: &[EngagedFranchise]) -> Vec<crate::models::TitleCount> {
    let mut counts: HashMap<&str, i64> = HashMap::new();
    for studio in franchises.iter().flat_map(|f| &f.studios) {
        *counts.entry(studio).or_insert(0) += 1;
    }
    top_titles(counts.into_iter().map(|(studio, count)| (studio.to_string(), count)))
}

fn era_distribution(franchises: &[EngagedFranchise]) -> Vec<crate::models::EraCount> {
    let mut counts: std::collections::BTreeMap<i32, i64> = std::collections::BTreeMap::new();
    for decade in franchises.iter().filter_map(EngagedFranchise::decade) {
        *counts.entry(decade).or_insert(0) += 1;
    }
    counts.into_iter().map(|(decade, count)| crate::models::EraCount { decade, count }).collect()
}

/// Episodes marked on each of the last 30 days, `today` included.
///
/// `seen_at` is stamped with SQLite's `datetime('now')`, i.e. UTC, so
/// every bucket here converts to 'localtime' first. Without it an
/// episode marked at 00:30 in Spain (UTC+1/+2) lands on the previous
/// calendar day — and the late evening is exactly when this app is
/// used, so the misattribution is the common case, not an edge one.
///
/// `seen=1 AND seen_at IS NOT NULL` is the file-wide predicate for
/// "really watched, on a known day". `set_seen_cascade`
/// writes the two together today, so the flag alone and the timestamp
/// alone happen to agree — but they are two columns, and the day
/// buckets used to trust only the timestamp while the hourly and dusty
/// queries required both. One write that clears `seen` without clearing
/// `seen_at` and the same screen would contradict itself.
///
/// Both ends of the window are bounded, exactly like `get_yearly_activity`
/// constrains its query to the year its spine covers. The lower bound
/// alone let a future-dated `seen_at` — clock skew, or a backup restored
/// from a machine whose clock ran ahead — be counted by this query and
/// then land in no bucket at all, since the spine only spans
/// `today-29..=today`: the chart's own total silently disagreed with a
/// raw count of the rows it claimed to be counting.
fn marks_by_day(marks: &[DeduplicatedSeenEpisode], today: NaiveDate) -> Vec<crate::models::DayCount> {
    let day_name = |date: NaiveDate| date.format("%Y-%m-%d").to_string();
    let min_day = day_name(today - chrono::Days::new(29));
    let max_day = day_name(today);

    let mut counted_days: HashMap<&str, i64> = HashMap::new();
    for ep in marks {
        if ep.local_day >= min_day && ep.local_day <= max_day {
            *counted_days.entry(&ep.local_day).or_insert(0) += 1;
        }
    }

    // Zero-filled 30-day spine. SQL only emits days that have marks, and a
    // consumer plotting that array directly draws inactive days as if they
    // never existed, silently compressing the timeline. Handing back an
    // explicit `count: 0` for every quiet day makes the shape honest and
    // means no caller has to reconstruct the calendar.
    (0..30)
        .rev()
        .filter_map(|offset| today.checked_sub_days(chrono::Days::new(offset)))
        .map(|date| {
            let day = day_name(date);
            let count = counted_days.get(day.as_str()).copied().unwrap_or(0);
            crate::models::DayCount { day, count }
        })
        .collect()
}

impl Db {
    /// Local-only watch metrics for the Estadísticas "Resumen" block — see
    /// `docs/superpowers/specs/2026-07-13-stats-new-metrics-design.md`. Pure
    /// SQL against the local DB; never touches the network. Time uses
    /// AniList's real per-episode `duration` when a series is linked to a
    /// synced catalog row that has one, falling back to `minutes_per_episode`'s
    /// format/kind-based estimate otherwise (unsynced/unlinked rows, or rows
    /// synced before `duration` existed).
    pub fn get_watch_insights(&self) -> Result<crate::models::WatchInsights> {
        // Both minute figures come off the same franchise roll-up that
        // `get_watch_summary` uses, so the two screens can never disagree.
        // "Tracked" is the minutes behind really-marked episodes; "external"
        // is only the *remainder* a "Ya lo vi" catalog estimate adds on top of
        // those, never a parallel total that would double-count the overlap
        // (see `FranchiseRollup`).
        let rollups = self.franchise_rollups()?;
        let estimated_minutes_tracked: i64 = rollups.iter().map(|r| r.real_minutes).sum();
        let estimated_minutes_external: i64 =
            rollups.iter().map(|r| r.extra_external_minutes()).sum();
        let estimated_tracked_default: i64 = rollups.iter().map(|r| r.real_minutes_estimated).sum();
        let estimated_minutes_share = if estimated_minutes_tracked > 0 {
            estimated_tracked_default as f64 / estimated_minutes_tracked as f64
        } else {
            0.0
        };
        // "Estimated" means a catalog episode count was available for the
        // franchise, not that it happened to exceed the real marks. Counting
        // only the ones with a nonzero remainder made the "X of Y" ratio
        // understate itself: a franchise whose real marks already cover its
        // catalog total is fully accounted for, not missing data.
        let external_titles_estimated =
            rollups.iter().filter(|r| r.external_episodes > 0).count() as i64;

        // Counted off the *same* roll-up as the numerator, post parent-merge.
        // It used to be a separate pass that grouped the raw
        // `watched_externally` rows by bare `franchise_key`, i.e. before
        // `merge_into_parent_franchises` ran — so two colon-qualified arcs of
        // one franchise ("One Piece: Wano", "One Piece: Arco de Elbaph"), both
        // swiped "Ya lo vi" and both carrying catalog data, merged into one
        // estimated franchise while still counting as two totals: "1 de 2 con
        // datos" when the real answer is 1 of 1.
        let external_titles_total = rollups.iter().filter(|r| r.has_external).count() as i64;

        // Mean episode count (all episodes, not just seen) across followed
        // franchises (canonical across sites). NULL/empty reads as 0.0.
        let followed_eps = self.canonical_franchise_episode_totals(true)?;
        let avg_episodes_per_series = if followed_eps.is_empty() {
            0.0
        } else {
            followed_eps.iter().sum::<i64>() as f64 / followed_eps.len() as f64
        };

        // Canonical (cross-site-deduped) funnel counts — see
        // `get_watch_summary`'s doc comment for why this never reads the
        // `library` table. Kept consistent with `get_watch_summary`'s own
        // `airing_followed`/`backlog_want`/`watched_externally`-shaped counts
        // so the two screens can't disagree with each other either.
        // One canonical pass, not two independent counts: `series.is_airing` is
        // per-site and the rows of one cross-site show disagree whenever only
        // one of the sites has been rescanned, which put that show in both
        // buckets at once. See `followed_airing_split`.
        let (followed_airing, followed_finished) = self.followed_airing_split()?;
        let discarded = self.distinct_canon_count(
            "SELECT anilist_id, title FROM series WHERE backlog_status='discarded'",
        )?;
        let want = self.distinct_canon_count(
            "SELECT anilist_id, title FROM series WHERE backlog_status='want'",
        )?;
        let watched_externally = self.distinct_canon_count(
            "SELECT anilist_id, title FROM series WHERE watched_externally=1",
        )?;

        // One row per franchise, not per `series` row: the scraped site models
        // long-runners like One Piece as several distinct `series` rows (one
        // per arc/saga), so a plain per-series ranking reported one arc's own
        // seen-count (e.g. 114) under that arc's name ("One Piece: Arco de
        // Elbaph") as if it were the whole show. The roll-up credits the
        // franchise with `episodes()` — real marks, or the bigger "Ya lo vi"
        // catalog total when there is one — and labels it with
        // `franchise_display_title` ("One Piece").
        let top_series =
            top_titles(rollups.iter().filter(|r| r.episodes() > 0).map(|r| (r.display_title.clone(), r.episodes())));

        let marks_by_day =
            marks_by_day(&self.deduplicated_seen_episodes()?, chrono::Local::now().date_naive());
        let marks_tracked_since: Option<String> = self.conn.query_row(
            "SELECT DATE(MIN(at), 'localtime') FROM (
                SELECT MIN(seen_at) AS at FROM episodes WHERE seen = 1 AND seen_at IS NOT NULL
                UNION ALL SELECT MIN(seen_at) FROM carried_dates)",
            [],
            |r| r.get(0),
        )?;

        let engaged = self.engaged_franchises()?;
        let (backlog_episodes, backlog_minutes) = engaged
            .iter()
            .map(EngagedFranchise::backlog)
            .fold((0, 0), |total, left| (total.0 + left.0, total.1 + left.1));

        Ok(crate::models::WatchInsights {
            estimated_minutes_tracked,
            estimated_minutes_external,
            estimated_minutes_share,
            external_titles_estimated,
            external_titles_total,
            avg_episodes_per_series,
            followed_airing,
            followed_finished,
            discarded,
            want,
            watched_externally,
            top_series,
            marks_by_day,
            marks_tracked_since,
            backlog_episodes,
            backlog_minutes,
            top_studios: top_studios(&engaged),
            era_distribution: era_distribution(&engaged),
        })
    }

    /// The engaged rows of every site, one entry per franchise.
    fn engaged_franchises(&self) -> Result<Vec<EngagedFranchise>> {
        let rows = self.engaged_rows()?;
        let aliases = franchise_key_aliases(
            &rows.iter().map(|row| (row.anilist_id, franchise_key(&row.title))).collect::<Vec<_>>(),
        );
        let canonical = |key: String| aliases.get(&key).cloned().unwrap_or(key);

        let mut grouped: HashMap<String, EngagedFranchise> = HashMap::new();
        let mut parent_of: HashMap<String, String> = HashMap::new();
        for row in rows {
            let key = canonical(franchise_key(&row.title));
            if let Some(parent) = franchise_parent_key(&row.title).map(canonical) {
                if parent != key {
                    record_parent_candidate(&mut parent_of, &key, parent);
                }
            }
            grouped.entry(key).or_default().add(row);
        }
        Ok(merge_into_parent_groups(grouped, &parent_of, EngagedFranchise::absorb))
    }

    fn engaged_rows(&self) -> Result<Vec<EngagedRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT s.title, s.anilist_id, s.source_id, s.watched_externally, s.kind,
                    (SELECT COUNT(*) FROM episodes e WHERE e.series_id=s.id) AS available,
                    (SELECT COUNT(*) FROM episodes e WHERE e.series_id=s.id AND e.seen=1) AS seen_cnt,
                    c.format, c.duration, c.studio, c.start_date, {}
             FROM series s
             LEFT JOIN anilist_catalog c ON c.id = s.anilist_id
             WHERE s.followed = 1 OR EXISTS (SELECT 1 FROM episodes e WHERE e.series_id=s.id AND e.seen=1) OR s.watched_externally=1",
            super::super::watch_state::EFFECTIVE_STATUS_SQL
        ))?;
        let rows = stmt.query_map([], |r| {
            Ok(EngagedRow {
                title: r.get(0)?,
                anilist_id: r.get(1)?,
                source_id: r.get(2)?,
                watched_externally: r.get::<_, i64>(3)? != 0,
                kind: r.get(4)?,
                available: r.get(5)?,
                seen_cnt: r.get(6)?,
                catalog_format: r.get(7)?,
                catalog_duration: r.get(8)?,
                studio: r.get(9)?,
                start_date: r.get(10)?,
                status: r.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
