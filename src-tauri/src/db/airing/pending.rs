//! What is left to watch: one merged queue per canonical show, over the rows of every site.

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};

use super::*;
use crate::db::episode_align::{AlignPreload, RowAlign};
use crate::db::episodes::parse_ep_number;

struct Row {
    id: i64,
    anilist_id: Option<i64>,
    title: String,
    catalog_title: Option<String>,
    watched_externally: bool,
    followed: bool,
    site_id: Option<String>,
    synthetic: bool,
    catalog_status: Option<String>,
    catalog_episodes: Option<i64>,
    catalog_next_episode: Option<i64>,
    catalog_next_airing_at: Option<i64>,
    watch_status: Option<String>,
}

struct Episode {
    id: i64,
    series_id: i64,
    number: String,
    seen: bool,
}

/// A row that can lend its episodes to the show.
struct Member<'a> {
    row: &'a Row,
    episodes: &'a [Episode],
    align: RowAlign,
    rank: usize,
}

/// A chosen pending episode: (episode id, owning series id, ranking score).
type ChosenEpisode = (i64, i64, (usize, i64, i64));

fn site_rank(site_id: Option<&str>, priority: &[String]) -> usize {
    match site_id {
        Some(s) => priority.iter().position(|p| p == s).unwrap_or(priority.len()),
        None => priority.len(),
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum EpKey {
    Numeric(u64), // f64::to_bits()
    Text(String),
}

impl EpKey {
    fn cmp_key(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (EpKey::Numeric(a), EpKey::Numeric(b)) => {
                let fa = f64::from_bits(*a);
                let fb = f64::from_bits(*b);
                fa.partial_cmp(&fb).unwrap_or(std::cmp::Ordering::Equal)
            }
            (EpKey::Numeric(_), EpKey::Text(_)) => std::cmp::Ordering::Less,
            (EpKey::Text(_), EpKey::Numeric(_)) => std::cmp::Ordering::Greater,
            (EpKey::Text(a), EpKey::Text(b)) => a.cmp(b),
        }
    }
}

/// Rows by canonical identity: AniList id, else normalized title.
fn group_canonically(rows: Vec<Row>) -> HashMap<String, Vec<Row>> {
    let title_key = |title: &str| format!("t:{}", crate::matching::normalize_title(title));

    // normalized catalog title -> AniList id (lowest id wins, so grouping is deterministic)
    let mut tkey_to_anilist: HashMap<String, i64> = HashMap::new();
    for r in &rows {
        if let (Some(al_id), Some(cat_title)) = (r.anilist_id, &r.catalog_title) {
            tkey_to_anilist
                .entry(title_key(cat_title))
                .and_modify(|id| *id = (*id).min(al_id))
                .or_insert(al_id);
        }
    }

    let mut groups: HashMap<String, Vec<Row>> = HashMap::new();
    for r in rows {
        let tkey = title_key(&r.title);
        let key = match r.anilist_id.or_else(|| tkey_to_anilist.get(&tkey).copied()) {
            Some(id) => format!("al:{id}"),
            None => tkey,
        };
        groups.entry(key).or_default().push(r);
    }
    groups
}

/// Only an effectively Watching show is pending: paused, dropped, planned and completed
/// shows keep their library row and progress but leave the queue. So does one that is over
/// and marked "Ya lo vi".
fn is_pending_show(group: &[Row]) -> bool {
    let watching = group.iter().any(|r| r.followed)
        && group.iter().find_map(|r| r.watch_status.as_deref()).is_none_or(|s| s == "watching");
    let over = matches!(
        group.iter().find_map(|r| r.catalog_status.as_deref()),
        Some("FINISHED" | "CANCELLED")
    );
    watching && !(over && group.iter().any(|r| r.watched_externally))
}

/// AniList aired cap (read-time only). Groups linked to an AniList id compute a cap
/// from the catalog's episode count, upcoming episode countdown, and/or episode map.
fn group_cap(key: &str, group: &[Row], preload: &AlignPreload, now: i64) -> Option<f64> {
    let anilist_id = group
        .iter()
        .find_map(|r| r.anilist_id)
        .or_else(|| key.strip_prefix("al:").and_then(|s| s.parse::<i64>().ok()))?;
    anilist_aired_cap(
        group.iter().find_map(|r| r.catalog_status.as_deref()),
        group.iter().find_map(|r| r.catalog_episodes),
        group.iter().find_map(|r| r.catalog_next_episode),
        group.iter().find_map(|r| r.catalog_next_airing_at),
        preload.aired(anilist_id),
        now,
    )
}

impl<'a> Member<'a> {
    fn new(
        row: &'a Row,
        episodes: &'a HashMap<i64, Vec<Episode>>,
        preload: &AlignPreload,
        priority: &[String],
    ) -> Self {
        let episodes = episodes.get(&row.id).map_or(&[][..], Vec::as_slice);
        Self {
            row,
            episodes,
            align: preload.row_align(row.anilist_id, episodes.iter().map(|e| e.number.as_str())),
            rank: site_rank(row.site_id.as_deref(), priority),
        }
    }

    fn canonical(&self, ep: &Episode) -> Option<f64> {
        parse_ep_number(&ep.number).and_then(|n| self.align.to_canonical(n))
    }

    /// A row whose lowest episode is already past the cap numbers
    /// the season differently (cumulative numbering with an unknown
    /// offset, e.g. 13-24 for a 12-episode entry): the cap does not
    /// describe it, so it is not applied to that row at all.
    fn obeys(&self, cap: f64) -> bool {
        self.episodes.iter().filter_map(|e| self.canonical(e)).fold(f64::INFINITY, f64::min).floor() <= cap
    }

    /// The unseen episodes above `watermark` and within `cap`.
    fn pending(&self, watermark: f64, cap: Option<f64>) -> impl Iterator<Item = (EpKey, &Episode)> {
        let cap = cap.filter(|&cap| self.obeys(cap));
        self.episodes.iter().filter(|ep| !ep.seen).filter_map(move |ep| {
            if parse_ep_number(&ep.number).is_none() {
                return Some((EpKey::Text(ep.number.trim().to_string()), ep));
            }
            // Episodes whose canonical number is None (earlier-season numbers of a cumulative row) are never pending
            let canon = self.canonical(ep)?;
            let shown = canon > watermark && cap.is_none_or(|cap| canon.floor() <= cap);
            shown.then_some((EpKey::Numeric(canon.to_bits()), ep))
        })
    }
}

/// The highest canonical episode number that is seen=1 over all members (0.0 if none).
fn watermark(members: &[Member]) -> f64 {
    members
        .iter()
        .flat_map(|m| m.episodes.iter().filter(|ep| ep.seen).filter_map(|ep| m.canonical(ep)))
        .fold(0.0, f64::max)
}

/// For each distinct canonical episode number above the watermark that exists unseen in some member, choose the
/// member whose site ranks first in priority (rank of the member's sources.site_id;
/// unknown site = last; ties by lowest series id). That member's episode row is the chosen one.
fn choose_episodes(members: &[Member], cap: Option<f64>) -> HashMap<EpKey, ChosenEpisode> {
    let watermark = watermark(members);
    let mut best: HashMap<EpKey, ChosenEpisode> = HashMap::new();
    for m in members {
        for (key, ep) in m.pending(watermark, cap) {
            let score = (m.rank, m.row.id, ep.id);
            if best.get(&key).is_none_or(|(_, _, current)| score < *current) {
                best.insert(key, (ep.id, m.row.id, score));
            }
        }
    }
    best
}

/// The series that stands for the show and its pending episodes in order; None when nothing is left.
fn pending_of_show(members: &[Member], cap: Option<f64>) -> Option<(i64, Vec<i64>)> {
    let best = choose_episodes(members, cap);
    if best.is_empty() {
        return None;
    }

    // Representative series = the member that owns the most chosen episodes,
    // ties broken by priority rank then id.
    let mut member_chosen_counts: std::collections::HashMap<i64, usize> =
        std::collections::HashMap::new();
    for (_, series_id, _) in best.values() {
        *member_chosen_counts.entry(*series_id).or_default() += 1;
    }
    let representative = members.iter().min_by_key(|m| {
        let count = member_chosen_counts.get(&m.row.id).copied().unwrap_or(0);
        (Reverse(count), m.rank, m.row.id)
    })?;

    let mut chosen: Vec<(EpKey, ChosenEpisode)> = best.into_iter().collect();
    chosen.sort_by(|(a, _), (b, _)| a.cmp_key(b));
    Some((representative.row.id, chosen.into_iter().map(|(_, (episode_id, _, _))| episode_id).collect()))
}

impl Db {
    pub(super) fn merged_pending_episodes(&self, priority: &[String]) -> Result<Vec<(i64, Vec<i64>)>> {
        self.merged_pending_episodes_at(priority, chrono::Utc::now().timestamp())
    }

    pub(crate) fn merged_pending_episodes_at(
        &self,
        priority: &[String],
        now: i64,
    ) -> Result<Vec<(i64, Vec<i64>)>> {
        let mut groups = group_canonically(self.pending_rows()?);
        groups.retain(|_, group| is_pending_show(group));

        let rows = || groups.values().flatten();
        let candidate_ids: Vec<i64> = rows().filter(|r| !r.watched_externally).map(|r| r.id).collect();
        if candidate_ids.is_empty() {
            return Ok(vec![]);
        }
        let episodes = self.episodes_by_series(&candidate_ids)?;

        // Episode-map facts for every AniList id involved, in two statements
        // (replaces the per-group and per-member lookups).
        let align_ids: BTreeSet<i64> = rows().filter_map(|r| r.anilist_id).collect();
        let preload = self.align_preload(&align_ids.into_iter().collect::<Vec<_>>(), now)?;

        Ok(groups
            .iter()
            .filter_map(|(key, group)| {
                let members: Vec<Member> = group
                    .iter()
                    .filter(|r| !r.watched_externally && !r.synthetic)
                    .map(|r| Member::new(r, &episodes, &preload, priority))
                    .collect();
                pending_of_show(&members, group_cap(key, group, &preload, now))
            })
            .collect())
    }

    fn pending_rows(&self) -> Result<Vec<Row>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.id, s.source_id, s.anilist_id, s.title, c.title AS catalog_title,
                    s.watched_externally, s.followed, so.site_id, s.slug,
                    c.status, c.episodes, c.next_episode, c.next_airing_at, s.watch_status
             FROM series s
             LEFT JOIN sources so ON so.id = s.source_id
             LEFT JOIN anilist_catalog c ON c.id = s.anilist_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Row {
                id: r.get(0)?,
                anilist_id: r.get(2)?,
                title: r.get(3)?,
                catalog_title: r.get(4)?,
                watched_externally: r.get::<_, i64>(5)? != 0,
                followed: r.get::<_, i64>(6)? != 0,
                site_id: r.get(7)?,
                synthetic: r.get::<_, String>(8)?.starts_with("anilist-"),
                catalog_status: r.get(9)?,
                catalog_episodes: r.get(10)?,
                catalog_next_episode: r.get(11)?,
                catalog_next_airing_at: r.get(12)?,
                watch_status: r.get(13)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    fn episodes_by_series(&self, series_ids: &[i64]) -> Result<HashMap<i64, Vec<Episode>>> {
        let mut by_series: HashMap<i64, Vec<Episode>> = HashMap::new();
        for chunk in series_ids.chunks(5000) {
            let ids_str = chunk.iter().map(|id| id.to_string()).collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT id, series_id, number, seen FROM episodes WHERE series_id IN ({ids_str})"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let episodes = stmt.query_map([], |r| {
                Ok(Episode {
                    id: r.get(0)?,
                    series_id: r.get(1)?,
                    number: r.get(2)?,
                    seen: r.get::<_, i64>(3)? != 0,
                })
            })?;
            for ep in episodes {
                let ep = ep?;
                by_series.entry(ep.series_id).or_default().push(ep);
            }
        }
        Ok(by_series)
    }
}
