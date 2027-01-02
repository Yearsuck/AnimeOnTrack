use super::*;

/// A followed canonical show that lacks episodes on all tracked sites, or is
/// behind what AniList says has aired.
#[derive(Debug, Clone, PartialEq)]
pub struct EpisodeSourceCandidate {
    pub canon_key: String,
    pub anilist_id: Option<i64>,
    pub title: String,
    pub known_rows: Vec<(i64 /*series id*/, String /*site_id*/, String /*series url*/)>,
}

/// Ordering for the pending queue, by how many episodes each series still
/// has left to watch. `RemainingAsc` = fewest-left first (quick wins).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PendingSort {
    RemainingAsc,
    RemainingDesc,
}

/// Whether a site row shows an episode past AniList's `total`: a split cour kept on one site
/// page, so the catalog entry being over says nothing about the page. An estimated row's badge is
/// the number after an episode that already aired (animeytx), not an episode that exists.
pub(crate) fn past_catalog_total(total: Option<i64>, badge: Option<i64>, estimated: bool, max_ep: Option<f64>) -> bool {
    let Some(total) = total else { return false };
    let badge = badge.map(|n| n - i64::from(estimated));
    badge.is_some_and(|n| n > total) || max_ep.is_some_and(|n| n > total as f64)
}

/// Whether `cover_url` is something the frontend's CSP (`img-src 'self'
/// data: asset: https://asset.localhost https://*.anilist.co`) will actually
/// render, rather than silently block — a `data:` URI (fetched by
/// `refresh()`), a local cached cover (`file:` path served via the `asset:`
/// protocol), or an AniList CDN URL (already resolved through
/// `anilist_catalog.cover_url` by `list_airing`'s own COALESCE). Anything
/// else is a scraped site's raw remote thumbnail.
pub(crate) fn is_csp_displayable_cover(cover_url: Option<&str>) -> bool {
    let Some(u) = cover_url else { return false };
    if u.starts_with("data:") || u.starts_with("file:") || u.starts_with("asset:") {
        return true;
    }
    url::Url::parse(u)
        .ok()
        .and_then(|parsed| parsed.host_str().map(|h| h.to_ascii_lowercase()))
        .is_some_and(|host| host == "anilist.co" || host.ends_with(".anilist.co"))
}

impl Db {
    /// Whether any airing site row linked to `anilist_id`, of the same season, is past the
    /// catalog total: the override `list_airing` applies, for callers that know only the id.
    pub(crate) fn site_past_catalog_total(&self, anilist_id: i64) -> Result<bool> {
        let mut stmt = self.conn.prepare(
            "SELECT c.episodes, c.title, c.title_romaji, c.title_english, s.title,
                    s.site_episode_count, s.next_episode_estimated,
                    (SELECT MAX(CAST(e.number AS REAL)) FROM episodes e WHERE e.series_id = s.id)
             FROM series s JOIN anilist_catalog c ON c.id = s.anilist_id
             WHERE s.anilist_id = ?1 AND s.is_airing = 1",
        )?;
        let mut rows = stmt.query([anilist_id])?;
        while let Some(r) = rows.next()? {
            let titles: [Option<String>; 3] = [r.get(1)?, r.get(2)?, r.get(3)?];
            let refs: Vec<&str> = titles.iter().flatten().map(String::as_str).collect();
            if crate::matching::season_consistent(&r.get::<_, String>(4)?, &refs)
                && past_catalog_total(r.get(0)?, r.get(5)?, r.get::<_, i64>(6)? != 0, r.get(7)?)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn list_airing(&self) -> Result<Vec<crate::models::Series>> {
        Ok(self.list_airing_with_rolled()?.0)
    }
}

/// Compute the AniList-derived upper bound on aired canonical episode numbers.
///
/// Returns `Some(cap)` when AniList provides airing information (status, total episodes,
/// upcoming episode countdown, or episode air dates in `anilist_episode_map`), or `None`
/// when no AniList data is available (in which case no cap is applied, preserving existing
/// behaviour).
///
/// Rules:
/// - If no AniList catalog data is present (status, episodes, and next_episode are all None),
///   the episode map alone is not trusted without catalog presence: return `None`.
/// - `next_aired`: if `next_episode` is `Some(n)`, then `n` when `next_airing_at <= now`
///   (stale catalog entry whose air date has passed), else `n - 1`.
/// - If `status == Some("FINISHED")` and `episodes == Some(t)` with `t > 0`:
///   `cap = max(t, map_aired, next_aired)`.
/// - Otherwise: `cap = max(map_aired, next_aired)` when a countdown is known, else `None`
///   (the map alone undercounts when ani.zip lacks dates, so it never sets a cap by itself).
///
/// `now` and `next_airing_at` are unix seconds.
pub(crate) fn anilist_aired_cap(
    status: Option<&str>,
    episodes: Option<i64>,
    next_episode: Option<i64>,
    next_airing_at: Option<i64>,
    map_aired: Option<i64>,
    now: i64,
) -> Option<f64> {
    if status.is_none() && episodes.is_none() && next_episode.is_none() {
        return None;
    }

    // A catalog row whose countdown is already in the past is stale: episode
    // `n` has aired, and if the row was not refreshed for weeks, later ones
    // have too. Assume the usual weekly cadence so a stale row never hides an
    // episode that is really out.
    let next_aired = next_episode.map(|n| match next_airing_at {
        Some(ts) if ts <= now => n + (now - ts) / (7 * 86_400),
        _ => n - 1,
    });

    let known_map = map_aired.filter(|&c| c > 0);
    let known_next = next_aired.filter(|&c| c > 0);

    if status == Some("FINISHED") {
        if let Some(t) = episodes.filter(|&c| c > 0) {
            let mut cap = t;
            if let Some(m) = known_map {
                cap = cap.max(m);
            }
            if let Some(n) = known_next {
                cap = cap.max(n);
            }
            return Some(cap as f64);
        }
    }

    // The episode map only RAISES a countdown-based cap: it counts dated
    // entries only, and ani.zip often lacks dates for some aired episodes, so
    // on its own it undercounts and would hide episodes that are out.
    match (known_map, known_next) {
        (Some(m), Some(n)) => Some(m.max(n) as f64),
        (None, Some(n)) => Some(n as f64),
        (_, None) => None,
    }
}

impl Db {

    /// Returns followed canonical shows with no row that has episodes on ANY site
    /// (old rule), or followed releasing shows behind what AniList says has aired,
    /// minus those with a fresh miss marker.
    pub fn shows_needing_episode_source(&self, now: i64) -> Result<Vec<EpisodeSourceCandidate>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.id, COALESCE(src.site_id, '') AS site_id, s.url, s.anilist_id, s.title,
                    c.title AS catalog_title, s.followed,
                    COUNT(e.id) AS total_ep,
                    COALESCE(MAX(CAST(e.number AS INTEGER)), 0) AS max_ep,
                    c.status AS catalog_status,
                    c.next_episode AS catalog_next_episode,
                    s.watched_externally, s.watch_status
             FROM series s
             LEFT JOIN sources src ON src.id = s.source_id
             LEFT JOIN anilist_catalog c ON c.id = s.anilist_id
             LEFT JOIN episodes e ON e.series_id = s.id
             GROUP BY s.id"
        )?;
        struct Row {
            id: i64,
            site_id: String,
            url: String,
            anilist_id: Option<i64>,
            title: String,
            catalog_title: Option<String>,
            followed: bool,
            total_ep: i64,
            max_ep: i64,
            catalog_status: Option<String>,
            catalog_next_episode: Option<i64>,
            watched_ext: bool,
            watch_status: Option<String>,
        }
        let rows = stmt.query_map([], |r| Ok(Row {
            id: r.get(0)?,
            site_id: r.get(1)?,
            url: r.get(2)?,
            anilist_id: r.get(3)?,
            title: r.get(4)?,
            catalog_title: r.get(5)?,
            followed: r.get::<_, i64>(6)? != 0,
            total_ep: r.get(7)?,
            max_ep: r.get(8)?,
            catalog_status: r.get(9)?,
            catalog_next_episode: r.get(10)?,
            watched_ext: r.get::<_, i64>(11)? != 0,
            watch_status: r.get(12)?,
        }))?.collect::<rusqlite::Result<Vec<_>>>()?;

        let mut groups: std::collections::HashMap<String, Vec<Row>> = std::collections::HashMap::new();

        // normalized catalog title -> AniList id (lowest id wins, so grouping is deterministic)
        let mut tkey_to_anilist: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
        for r in &rows {
            if let (Some(al_id), Some(cat_title)) = (r.anilist_id, &r.catalog_title) {
                let tkey = format!("t:{}", crate::matching::normalize_title(cat_title));
                tkey_to_anilist.entry(tkey).and_modify(|id| *id = (*id).min(al_id)).or_insert(al_id);
            }
        }

        for r in rows {
            let key = match r.anilist_id {
                Some(id) => format!("al:{id}"),
                None => {
                    let tkey = format!("t:{}", crate::matching::normalize_title(&r.title));
                    if let Some(al_id) = tkey_to_anilist.get(&tkey).copied() {
                        format!("al:{al_id}")
                    } else {
                        tkey
                    }
                }
            };
            groups.entry(key).or_default().push(r);
        }

        let mut candidates = Vec::new();
        for (key, group) in groups {
            if !group.iter().any(|r| r.followed) {
                continue; // Not followed
            }
            if group.iter().any(|r| r.watched_ext) {
                continue; // Watched externally
            }
            // `refresh` skips these, so they fall behind AniList by choice.
            let explicit = group.iter().filter(|r| r.watch_status.is_some()).min_by_key(|r| r.id);
            let state = super::watch_state::effective_status(
                [explicit.and_then(|r| r.watch_status.as_deref())], true, false, false,
            );
            if matches!(state.as_deref(), Some("paused" | "dropped" | "planned")) {
                continue;
            }
            if self.has_recent_episode_fallback_miss(&key, now)? {
                continue; // Fresh miss marker
            }

            // Must be linked to a catalog entry
            if !key.starts_with("al:") {
                continue;
            }

            let valid_rep = group.iter().find(|r| r.anilist_id.is_some() && !r.watched_ext);
            let rep = match valid_rep {
                Some(r) => r,
                None => continue,
            };

            let no_episodes_anywhere = group.iter().all(|r| r.total_ep == 0);
            if no_episodes_anywhere {
                let valid_status = rep.catalog_status.as_deref() == Some("RELEASING") ||
                                   rep.catalog_status.as_deref() == Some("FINISHED") ||
                                   rep.catalog_status.as_deref() == Some("HIATUS");
                if valid_status {
                    candidates.push(EpisodeSourceCandidate {
                        canon_key: key,
                        anilist_id: rep.anilist_id,
                        title: rep.title.clone(),
                        known_rows: Vec::new(),
                    });
                }
            } else {
                if rep.catalog_status.as_deref() != Some("RELEASING") {
                    continue;
                }
                let next_ep = match rep.catalog_next_episode {
                    Some(n) => n,
                    None => continue,
                };
                let expected = next_ep - 1;
                if expected <= 0 {
                    continue;
                }
                let max_ep = group.iter().map(|r| r.max_ep).max().unwrap_or(0);
                if max_ep < expected {
                    let mut known_rows: Vec<(i64, String, String)> = group.iter()
                        .filter(|r| !r.url.trim().is_empty())
                        .map(|r| (r.id, r.site_id.clone(), r.url.clone()))
                        .collect();
                    known_rows.sort_by_key(|r| r.0);
                    candidates.push(EpisodeSourceCandidate {
                        canon_key: key,
                        anilist_id: rep.anilist_id,
                        title: rep.title.clone(),
                        known_rows,
                    });
                }
            }
        }

        // Sort for stable tests
        candidates.sort_by(|a, b| a.title.cmp(&b.title));

        Ok(candidates)
    }

    /// Unseen episodes of currently-followed series only, merged across
    /// all sites by priority order.
    pub fn pending_count(&self, priority: &[String]) -> Result<i64> {
        let shows = self.merged_pending_episodes(priority)?;
        let count: usize = shows.iter().map(|(_, eps)| eps.len()).sum();
        Ok(count as i64)
    }

    /// Unseen episodes of currently-followed series, merged across all sites
    /// by priority order, grouped and ordered.
    pub fn list_pending(
        &self,
        sort: PendingSort,
        priority: &[String],
    ) -> Result<Vec<(crate::models::Series, crate::models::Episode)>> {
        let shows = self.merged_pending_episodes(priority)?;
        if shows.is_empty() {
            return Ok(vec![]);
        }

        let rep_ids: Vec<i64> = shows.iter().map(|(rep_id, _)| *rep_id).collect();
        let all_ep_ids: Vec<i64> = shows.iter().flat_map(|(_, eps)| eps.iter().copied()).collect();

        let mut reps_by_id = std::collections::HashMap::new();
        for chunk in rep_ids.chunks(5000) {
            let ids_str = chunk.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT s.id, s.slug, COALESCE(c.title, s.title) AS title, s.url,
                        COALESCE(
                            c.cover_url,
                            CASE WHEN s.cover_url LIKE 'file:%' OR s.cover_url LIKE 'data:%' OR s.cover_url LIKE 'https://%anilist.co%' THEN s.cover_url ELSE NULL END,
                            s.cover_url
                        ) AS cover_url,
                        s.is_airing, s.followed,
                        s.next_episode_at, s.site_episode_count, s.next_episode_estimated
                 FROM series s
                 LEFT JOIN anilist_catalog c ON c.id = s.anilist_id
                 WHERE s.id IN ({ids_str})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map([], |r| {
                Ok(crate::models::Series {
                    id: r.get(0)?,
                    slug: r.get(1)?,
                    title: r.get(2)?,
                    url: r.get(3)?,
                    cover_url: r.get(4)?,
                    is_airing: r.get::<_, i64>(5)? != 0,
                    followed: true,
                    next_episode_at: r.get(7)?,
                    site_episode_count: r.get(8)?,
                    next_episode_estimated: r.get::<_, i64>(9)? != 0,
                })
            })?;
            for s in rows {
                let s = s?;
                reps_by_id.insert(s.id, s);
            }
        }

        let mut episodes_by_id = std::collections::HashMap::new();
        for chunk in all_ep_ids.chunks(5000) {
            let ids_str = chunk.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT id, series_id, number, title, url, released_at, seen, download_path, download_status
                 FROM episodes WHERE id IN ({ids_str})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map([], |r| {
                Ok(crate::models::Episode {
                    id: r.get(0)?,
                    series_id: r.get(1)?,
                    number: r.get(2)?,
                    title: r.get(3)?,
                    url: r.get(4)?,
                    released_at: r.get(5)?,
                    seen: r.get::<_, i64>(6)? != 0,
                    download_path: r.get(7)?,
                    download_status: r.get(8)?,
                })
            })?;
            for ep in rows {
                let ep = ep?;
                episodes_by_id.insert(ep.id, ep);
            }
        }

        struct ShowGroup {
            series: crate::models::Series,
            remaining: usize,
            episodes: Vec<crate::models::Episode>,
        }

        let mut show_groups = Vec::new();
        for (rep_id, ep_ids) in shows {
            let Some(series) = reps_by_id.get(&rep_id).cloned() else {
                continue;
            };
            let mut episodes = Vec::new();
            for ep_id in ep_ids {
                if let Some(ep) = episodes_by_id.get(&ep_id).cloned() {
                    episodes.push(ep);
                }
            }
            episodes.sort_by(|a, b| {
                let num_a = crate::db::episodes::parse_ep_number(&a.number);
                let num_b = crate::db::episodes::parse_ep_number(&b.number);
                match (num_a, num_b) {
                    (Some(va), Some(vb)) => va.partial_cmp(&vb).unwrap_or(std::cmp::Ordering::Equal),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => a.number.cmp(&b.number),
                }
                .then_with(|| a.id.cmp(&b.id))
            });
            let remaining = episodes.len();
            show_groups.push(ShowGroup {
                series,
                remaining,
                episodes,
            });
        }

        show_groups.sort_by(|a, b| {
            let rem_cmp = match sort {
                PendingSort::RemainingAsc => a.remaining.cmp(&b.remaining),
                PendingSort::RemainingDesc => b.remaining.cmp(&a.remaining),
            };
            rem_cmp
                .then_with(|| a.series.title.cmp(&b.series.title))
                .then_with(|| a.series.id.cmp(&b.series.id))
        });

        let mut out = Vec::new();
        for group in show_groups {
            for ep in group.episodes {
                out.push((group.series.clone(), ep));
            }
        }

        Ok(out)
    }
}

mod listing;
mod pending;

#[cfg(test)]
mod tests;
