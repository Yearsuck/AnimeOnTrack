//! The canonical "En emisión" list: one entry per show, over the airing rows of every site.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::models::Series;

const WEEK_SECS: i64 = 7 * 86400;

/// An unfollowed airing row whose last scraped release is older than this has
/// stopped (finished or dropped) even if the site still lists it.
const STALE_AIRING_SECS: i64 = 21 * 86400;

/// The site publishes the last episode some hours or days after its broadcast: a real
/// date of its own that close still counts down to it.
const PUBLISHED_WITHIN_SECS: i64 = 6 * 86400;

/// What AniList says about a row, once its entry is known to be the same season.
#[derive(Default)]
struct CatalogFacts {
    /// AniList format of the linked catalog entry (OVA/SPECIAL/...).
    format: Option<String>,
    /// AniList says the entry is still releasing
    /// or on hiatus, so a stale scraped date alone must not hide it.
    active: bool,
    /// AniList says the entry is over
    /// (FINISHED/CANCELLED): a site still listing it is replaying it.
    ended: bool,
    /// The date of the last episode of this season has passed; the catalog row, synced
    /// before that, still says RELEASING.
    finale_aired: Option<i64>,
    /// This site is already past the entry's total.
    past_total: bool,
    /// The catalog confirms an upcoming episode of this very season.
    upcoming: bool,
    /// A date that replaces the scraped one, and whether it is a guess.
    next: Option<(i64, bool)>,
}

struct AiringRow {
    anilist_id: Option<i64>,
    total_ep: i64,
    catalog: CatalogFacts,
    series: Series,
}

impl CatalogFacts {
    fn read(r: &rusqlite::Row, now: i64) -> rusqlite::Result<Self> {
        if r.get::<_, Option<i64>>("anilist_id")?.is_none() || r.get::<_, Option<String>>("c_title")?.is_none() {
            return Ok(Self::default());
        }
        let site_title: String = r.get("site_title")?;
        let titles: Vec<String> = ["c_title", "c_romaji", "c_english"]
            .into_iter()
            .filter_map(|col| r.get::<_, Option<String>>(col).transpose())
            .collect::<rusqlite::Result<_>>()?;
        let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
        if !crate::matching::season_consistent(&site_title, &refs) {
            return Ok(Self::default());
        }

        let status: Option<String> = r.get("c_status")?;
        let status = status.as_deref();
        let total: Option<i64> = r.get("c_episodes")?;
        let next_episode: Option<i64> = r.get("c_next_episode")?;
        let catalog_next: Option<i64> = r.get("catalog_next")?;
        let scraped_next: Option<i64> = r.get("scraped_next")?;
        let past_total = past_catalog_total(
            total,
            r.get("site_episode_count")?,
            r.get::<_, i64>("scraped_estimated")? != 0,
            r.get("max_ep")?,
        );
        let on_finale = !past_total
            && status == Some("RELEASING")
            // A number past the total means the total is stale, not a finale.
            && next_episode.is_some() && next_episode == total;
        let finale_aired = catalog_next.filter(|&cat| on_finale && cat <= now);

        let next = match catalog_next {
            Some(cat) if cat > now => Some((cat, false)),
            Some(cat)
                if status == Some("RELEASING")
                    && now - cat < WEEK_SECS
                    && !scraped_next.is_some_and(|s| s > now)
                    && finale_aired.is_none() =>
            {
                Some((cat + WEEK_SECS, true))
            }
            _ => None,
        };
        Ok(Self {
            format: r.get("c_format")?,
            active: matches!(status, Some("RELEASING" | "HIATUS")),
            // ...unless the site already lists an episode past AniList's
            // total: a split cour on one site page linked to the finished
            // first cour (site evidence beats the catalog, as in
            // `sync_status_from_catalog`).
            ended: !past_total && matches!(status, Some("FINISHED" | "CANCELLED")),
            finale_aired,
            past_total,
            upcoming: catalog_next.is_some_and(|cat| cat > now),
            next,
        })
    }
}

impl AiringRow {
    fn read(r: &rusqlite::Row, now: i64) -> rusqlite::Result<Self> {
        let catalog = CatalogFacts::read(r, now)?;
        // A scraped date the adapter extrapolated stays an estimate; an AniList date replaces it.
        let (next_episode_at, next_episode_estimated) = match catalog.next {
            Some((at, estimated)) => (Some(at), estimated),
            None => (r.get("scraped_next")?, r.get::<_, i64>("scraped_estimated")? != 0),
        };
        Ok(Self {
            anilist_id: r.get("anilist_id")?,
            total_ep: r.get("total_ep")?,
            catalog,
            series: Series {
                id: r.get("id")?,
                slug: r.get("slug")?,
                title: r.get("title")?,
                url: r.get("url")?,
                cover_url: r.get("cover_url")?,
                is_airing: true,
                followed: r.get::<_, i64>("followed")? != 0,
                next_episode_at,
                site_episode_count: r.get("site_episode_count")?,
                next_episode_estimated,
            },
        })
    }

    /// OVAs, specials, films: never part of the weekly list on their own.
    fn is_side_content(&self) -> bool {
        matches!(self.catalog.format.as_deref(), Some("OVA" | "SPECIAL" | "MUSIC" | "MOVIE"))
            || crate::matching::is_special_title(&self.series.title)
    }
}

/// The rows of one show, by canonical identity, in the order they were read; a group is followed if *any* member is.
fn group_rows(rows: Vec<AiringRow>, group_keys: &HashMap<i64, String>) -> Vec<(String, Vec<AiringRow>)> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<(String, Vec<AiringRow>)> = Vec::new();
    for row in rows {
        // A live-action adaptation has no AniList entry to say whether it is
        // still airing, and this is an anime tracker: unless the user follows
        // it, it does not belong in the airing list.
        if row.anilist_id.is_none() && !row.series.followed && crate::matching::is_live_action(&row.series.title) {
            continue;
        }
        // The catalog bridge only ever upgrades an unlinked row to the `al:` key of
        // the show it demonstrably is; everything else keeps the franchise key so
        // season variants of unlinked rows still collapse ("Temporada 2" vs "2nd Season").
        let key = match group_keys.get(&row.series.id) {
            Some(k) if k.starts_with("al:") => k.clone(),
            _ => match row.anilist_id {
                Some(id) => format!("al:{id}"),
                None => format!("t:{}", crate::matching::franchise_dedup_key(&row.series.title)),
            },
        };
        let at = *index.entry(key.clone()).or_insert_with(|| {
            groups.push((key, Vec::new()));
            groups.len() - 1
        });
        groups[at].1.push(row);
    }
    groups
}

/// The entry of one show, or None when it does not belong in the list.
/// `linked` tells whether AniList can say anything about it.
fn merge_group(group: Vec<AiringRow>, linked: bool, now: i64) -> Option<Series> {
    let any = |test: fn(&AiringRow) -> bool| group.iter().any(test);
    let followed = any(|m| m.series.followed);
    let active = any(|m| m.catalog.active);
    let upcoming = any(|m| m.catalog.upcoming);
    // Freshest `next_episode_at` across every member, not just the
    // representative: a group can pair an up-to-date site with one
    // that's stale or currently unreachable (mirror down, not
    // rescanned recently), and the sort order must reflect whichever
    // site actually saw a new episode most recently, not whichever
    // happens to be active — otherwise a stale active-site member
    // silently drags the whole show to the bottom of the list.
    let freshest_next_episode_at = group.iter().filter_map(|m| m.series.next_episode_at).max();
    // The shown date is estimated only when it comes from a rolled member and no
    // member with a real date (scraped or AniList) confirms the same moment.
    let from_freshest = |est: bool| {
        group.iter().any(|m| {
            m.series.next_episode_estimated == est && m.series.next_episode_at == freshest_next_episode_at
        })
    };
    let next_date_rolled = from_freshest(true) && !from_freshest(false);
    // AniList is the source of truth: a linked, same-season entry it
    // marks FINISHED/CANCELLED is not airing, whatever date the
    // site's listing carries (sites replay or re-date finished shows).
    // Any one site past the total outweighs the others that stop at it.
    let past_total = any(|m| m.catalog.past_total);
    let ended = !past_total && any(|m| m.catalog.ended) && !active;
    let finale = group.iter().filter_map(|m| m.catalog.finale_aired).max().filter(|_| !past_total && !upcoming);
    let finale_on_site = finale.and_then(|aired| {
        let real = group.iter().filter(|m| !m.series.next_episode_estimated);
        real.filter_map(|m| m.series.next_episode_at)
            .filter(|&at| at > now && at < aired + PUBLISHED_WITHIN_SECS)
            .max()
    });

    // A site keeps listing OVAs, "Specials" and shows that stopped
    // weeks ago on its airing page. Hide them at read time (nothing is
    // rewritten) unless the user follows them or AniList confirms an
    // upcoming episode of this season.
    if !followed && !upcoming {
        let stale = !active && freshest_next_episode_at.is_some_and(|t| t < now - STALE_AIRING_SECS);
        // Some sites list as airing shows that ended years ago. AniList settles it for the
        // linked ones; an unlinked one needs a date, or every site ever scanned as the
        // main one would leave its own behind in the list.
        let unproven = !linked && freshest_next_episode_at.is_none();
        if any(AiringRow::is_side_content) || stale || ended || unproven {
            return None;
        }
    }

    let site_episode_count = group.iter().filter_map(|m| m.series.site_episode_count).max();
    // A show airing on several sites is only cover-fetched on
    // whichever one is currently active (see commands/scan.rs's
    // airing_series_needing_cover_fetch — WebView2 scraping is
    // inherently one-active-site-at-a-time), so a representative
    // picked from a site that's never been active would show a
    // blank card forever even once a sibling site's copy has a real
    // photo. Borrow one from any group member before the
    // pick below discards the rest of the group — the
    // representative still decides url/id/episodes (its site is the
    // one you'll actually open), only the cover can come from
    // elsewhere.
    let borrowed_cover = group
        .iter()
        .find(|m| is_csp_displayable_cover(m.series.cover_url.as_deref()))
        .and_then(|m| m.series.cover_url.clone());
    let mut series = group.into_iter().min_by_key(|m| crate::db::series::row_rank(&m.series, m.total_ep))?.series;
    if !is_csp_displayable_cover(series.cover_url.as_deref()) && borrowed_cover.is_some() {
        series.cover_url = borrowed_cover;
    }
    series.followed = followed;
    series.site_episode_count = site_episode_count;
    // Still listed (followed, or its finale just aired), but there is no next episode to
    // count down to: a future date here is a site's own guess.
    let over = (ended || finale.is_some()) && freshest_next_episode_at.is_some_and(|t| t > now);
    series.next_episode_at = if over { finale_on_site.filter(|_| !ended) } else { freshest_next_episode_at };
    series.next_episode_estimated = next_date_rolled && !over;
    Some(series)
}

/// Newest release first, the ones without a date last, then by title.
fn sort_by_release(list: &mut [Series]) {
    list.sort_by(|a, b| {
        let a_null = a.next_episode_at.is_none();
        let b_null = b.next_episode_at.is_none();
        a_null
            .cmp(&b_null)
            .then(b.next_episode_at.cmp(&a.next_episode_at))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
}

impl Db {
    /// The **canonical** "En emisión" list — the union of every site's airing
    /// shows, deduped to one entry per canonical identity (`anilist_id`, else
    /// normalized title), so it's identical whichever site is active (the user's
    /// site-agnostic model: identity from AniList, only the *pending episodes*
    /// come from the active site). Each entry shows **AniList metadata** (its
    /// catalog title and cover) when the show is linked to the catalog, falling
    /// back to the scraped values; `followed` is true if followed on any site.
    ///
    /// The main site has no say here: a show on several sites is represented by the row
    /// with most episodes, and `episode_sources` decides where an episode opens.
    ///
    /// Order: newest-release-first via `next_episode_at` (see the airing-sort
    /// design doc), NULLs last, `title` as a stable tie-break.
    ///
    /// `next_episode_at` is AniList's `next_airing_at` when the series is linked
    /// to a catalog entry of the SAME season (`season_consistent`, the check
    /// `sync_status_from_catalog` applies) and that time is still in the future;
    /// otherwise, if status is RELEASING, the catalog date aired within the last 7
    /// days, and no scraped upcoming date exists, it rolls over to next week so the show
    /// stays in the weekly grid; otherwise the scraped value. A catalog time that has already passed is a
    /// snapshot taken before the episode aired (the site has usually rolled to
    /// next week by then), so it never beats the freshly scraped value.
    ///
    /// The second value holds the ids whose date is an estimate.
    pub fn list_airing_with_rolled(&self) -> Result<(Vec<Series>, HashSet<i64>)> {
        let now = chrono::Utc::now().timestamp();
        let mut stmt = self.conn.prepare(
            "SELECT s.id, s.source_id, s.anilist_id, s.slug, s.url,
                    COALESCE(c.cover_url, s.cover_url) AS cover_url,
                    COALESCE(c.title, s.title) AS title,
                    s.followed, s.next_episode_at AS scraped_next,
                    s.next_episode_estimated AS scraped_estimated,
                    c.next_airing_at AS catalog_next,
                    s.title AS site_title, c.title AS c_title,
                    c.title_romaji AS c_romaji, c.title_english AS c_english,
                    s.site_episode_count, c.format AS c_format, c.status AS c_status,
                    c.episodes AS c_episodes, c.next_episode AS c_next_episode,
                    (SELECT MAX(CAST(e.number AS REAL)) FROM episodes e WHERE e.series_id = s.id) AS max_ep,
                    (SELECT COUNT(*) FROM episodes e WHERE e.series_id = s.id) AS total_ep
             FROM series s LEFT JOIN anilist_catalog c ON c.id = s.anilist_id
             WHERE s.is_airing = 1",
        )?;
        let rows = stmt.query_map([], |r| AiringRow::read(r, now))?.collect::<rusqlite::Result<Vec<_>>>()?;

        // Before the catalogue is here nothing is linked, and that says nothing about a show.
        let catalog_known = rows.iter().any(|r| r.anilist_id.is_some());
        let mut list: Vec<Series> = group_rows(rows, &self.canonical_group_keys()?)
            .into_iter()
            .filter_map(|(key, group)| merge_group(group, key.starts_with("al:") || !catalog_known, now))
            .collect();
        sort_by_release(&mut list);
        let rolled = list.iter().filter(|s| s.next_episode_estimated).map(|s| s.id).collect();
        Ok((list, rolled))
    }
}
