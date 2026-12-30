use crate::download_sources::Server;
use crate::models::{Episode, FinishedCard, Series, SeriesDetail};
use anyhow::Result;
use std::time::Duration;

pub mod animeflv;
pub mod animefenix;
pub mod animeland;
pub mod animeytx;
pub mod animoratv;
pub mod aniwaves;
pub mod gogoanime;
pub mod jkanime;
pub mod monoschinos;
pub mod tioanime;

/// Everything the app knows about one supported site. Each one is the `SITE` of its adapter's
/// file, and a new site is that file plus its line in [`SITES`].
///
/// "Which site is this URL of" has a different answer for the viewer, the downloads and the page
/// requests (mirrors count or not), so each of them does its own matching over these values.
pub struct SiteInfo {
    /// The stable slug stored in `sources.site_id` and in the per-site `mirror_urls:{id}` settings
    /// key. Never the base URL, which changes with every mirror.
    pub id: &'static str,
    pub name: &'static str,
    pub default_base_url: &'static str,
    /// The domain without subdomains: the ad blocker always lets it through, and an episode link
    /// is read for its download only on it.
    pub domain: &'static str,
    pub adapter: &'static dyn SiteAdapter,
    /// Space between two requests to the site or to a mirror of it.
    pub request_gap: Duration,
    pub viewer: Viewer,
    /// `None` while the app cannot read the players of its episode pages.
    pub downloads: Option<Downloads>,
}

/// What most sites take without complaint.
pub const REQUEST_GAP: Duration = Duration::from_millis(80);

/// What the clean player looks for in an episode page. A selector ending in `<` means "the parent
/// of the first match" (used when only a child, e.g. an iframe, is identifiable).
pub struct Viewer {
    /// Candidate player roots, tried in order; first one with a real size wins.
    pub players: &'static [&'static str],
    /// Server / mirror switcher roots that stay visible (docked at the bottom).
    pub switchers: &'static [&'static str],
    /// The buttons that change server, on the sites with several of them that have a name. Not the
    /// whole switcher: it can also hold "next episode" or "autoplay", which must never be pressed
    /// by itself.
    pub server_buttons: Option<&'static str>,
    /// The player is rendered client-side, so the stored episode fixture does
    /// not contain it (used by the fixture tests only); `anchor` is a selector that IS in the fixture instead.
    #[cfg_attr(not(test), allow(dead_code))]
    pub dynamic: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub anchor: &'static str,
}

impl Viewer {
    /// The base of the others.
    const NONE: Viewer = Viewer { players: &[], switchers: &[], server_buttons: None, dynamic: false, anchor: "" };
}

/// How the downloader reads the episode pages of a site.
pub struct Downloads {
    /// Domains of the same site besides [`SiteInfo::domain`].
    pub other_domains: &'static [&'static str],
    /// The players an episode page fetched without running scripts already names.
    pub servers: fn(&str) -> Vec<Server>,
    /// The page counts as read only when it names a player the app can use, not just any.
    pub only_supported: bool,
    /// The address of a page that lists more servers and, often, the video itself.
    pub container: Option<fn(&str) -> Option<String>>,
    /// The address of the site's one player: there are no servers to choose from.
    pub own_player: Option<fn(&str) -> Option<String>>,
}

impl Downloads {
    const fn from_servers(servers: fn(&str) -> Vec<Server>) -> Self {
        Downloads { other_domains: &[], servers, only_supported: false, container: None, own_player: None }
    }
}

/// In the order the Settings selector shows them.
static SITES: [SiteInfo; 10] = [
    animeytx::SITE,
    tioanime::SITE,
    animeflv::SITE,
    jkanime::SITE,
    gogoanime::SITE,
    animeland::SITE,
    aniwaves::SITE,
    monoschinos::SITE,
    animefenix::SITE,
    animoratv::SITE,
];

pub fn all_sites() -> &'static [SiteInfo] {
    &SITES
}

/// The adapter of a stable site slug (`sources.site_id`), `None` for an unknown one.
pub fn adapter_for(site_id: &str) -> Option<&'static dyn SiteAdapter> {
    all_sites().iter().find(|s| s.id == site_id).map(|s| s.adapter)
}

/// A site-specific parser. HTML is fetched by the scraper engine; the adapter
/// only turns HTML into domain models.
pub trait SiteAdapter: Send + Sync {
    /// Absolute URL of the "currently airing" listing.
    fn airing_url(&self, base_url: &str) -> String;
    /// Absolute URL of page `page` (1-based) of the airing listing, or `None`
    /// when the site has no such page. The default is a **single page**: page 1
    /// is `airing_url`, and there is no page 2 — correct for sites whose airing
    /// listing fits one page. Sites whose airing directory paginates (e.g.
    /// TioAnime's `?p=N`) override this so the scan walks every page instead of
    /// only the first; `scan_airing` stops at the first `None` or first empty
    /// page. See `parse_airing` for how each page's HTML is parsed.
    fn airing_page_url(&self, base_url: &str, page: u32) -> Option<String> {
        (page <= 1).then(|| self.airing_url(base_url))
    }
    /// Parse the airing-list HTML into series (id/followed unset -> 0/false).
    fn parse_airing(&self, html: &str) -> Result<Vec<Series>>;
    /// Parse a series page HTML into its episodes (id/series_id/seen unset).
    fn parse_series(&self, html: &str) -> Result<Vec<Episode>>;

    /// Homepage URL — there is no dedicated "all genres" index page on this
    /// site, so genre discovery scrapes whatever links the homepage has.
    ///
    /// Genre-archive method (see the other four below): default `""` for
    /// sites with no such archive.
    fn genre_list_url(&self, _base_url: &str) -> String {
        String::new()
    }
    /// `(slug, display_name)` pairs from `a[href*="/genres/"]`, deduped by
    /// slug (the homepage links to a genre many times over: once per series
    /// card plus its own nav).
    ///
    /// Genre-archive method: default `Ok(vec![])` for sites with no genre
    /// archive at all — see the trait-level doc comment on why these five
    /// have default impls instead of being required.
    fn parse_genre_list(&self, _html: &str) -> Result<Vec<(String, String)>> {
        Ok(vec![])
    }
    /// `page=1` maps to the bare `/genres/{slug}/` (no `/page/1/` suffix) —
    /// confirmed that's how the site's own pagination links behave.
    ///
    /// Genre-archive method: default `""`.
    fn genre_page_url(&self, _base_url: &str, _genre_slug: &str, _page: u32) -> String {
        String::new()
    }
    /// Cards from a genre-listing page, filtered to only those carrying a
    /// `.status.Completed` div (the finished/not-finished signal — ongoing
    /// cards don't have a `.status` div at all, rather than a different
    /// class value).
    ///
    /// Genre-archive method: default `Ok(vec![])`.
    fn parse_finished_page(&self, _html: &str) -> Result<Vec<FinishedCard>> {
        Ok(vec![])
    }
    /// Highest page number found in `.pagination`, or 1 if there's no
    /// pagination element at all (a genre with a single page of results).
    ///
    /// Genre-archive method: default `1`.
    fn parse_pagination_last_page(&self, _html: &str) -> u32 {
        1
    }
    /// Full genre tag list, authoritative type, and synopsis from a series
    /// detail page (`/tv/{slug}/`) — this is the only place a series'
    /// *complete* genre set is available; listing cards only imply the
    /// genre archive they were found under.
    fn parse_series_detail(&self, html: &str) -> Result<SeriesDetail>;

    /// Search-results URL for a free-text query (URL-encoded by the impl).
    fn search_url(&self, base_url: &str, query: &str) -> String;
    /// Cards from a search-results page. Same card shape as a genre listing.
    /// `Ok(vec![])` is a legitimate "zero results for this query" answer,
    /// not a failure — only a page that doesn't look like this site's search
    /// results at all (wrong/incompatible mirror) is `Err`. See
    /// `commands::search_site` for why this distinction matters: unlike
    /// every other scrape in this codebase, a search's caller must not treat
    /// "parsed empty" as "this mirror failed".
    fn parse_search_results(&self, html: &str) -> Result<Vec<FinishedCard>>;

    /// Extra JS run in-page, once the normal readiness poll passes and the
    /// plain page HTML has already been captured, whose result becomes
    /// `ScrapeResult.extra` — what `parse_series` receives instead of `html`
    /// when present. Exists for jkanime.net: its episode list isn't in the
    /// series page's HTML at all, it's fetched client-side via a paginated
    /// JSON AJAX endpoint requiring a CSRF token (see `jkanime.rs`). The
    /// script pulls the numeric anime id and token straight out of the page
    /// it's already sitting on, so it needs no `base_url` of its own — every
    /// other site's episode list is already in the plain page HTML, so this
    /// defaults to `None` (no extra step, zero behavior change).
    fn episode_fetch_script(&self) -> Option<&'static str> {
        None
    }
}

// --- Shared parsing helpers ---------------------------------------------
//
// `slug_from_url`, `text_of` and `digits_in` used to be copy-pasted
// near-verbatim into every one of the six adapter files. That duplication is
// exactly what let the `digits_in` bug below (see its own doc comment) go
// unfixed in three places at once, and is the same root cause the
// URL-staleness bug in `commands::scan::rebase_to_mirror`'s doc comment
// describes for `abs()`. One copy here, used by every adapter.

/// The last path segment of a URL, with any trailing slash removed — the
/// site's own slug for a series/episode.
pub(crate) fn slug_from_url(url: &str) -> String {
    url.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string()
}

/// An address as it appears in a page, resolved against the site's `base`. A protocol-relative
/// one (`//cdn.example/x.jpg`) keeps its own host.
pub(crate) fn absolute(base: &str, url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        url.to_string()
    } else if let Some(rest) = url.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        format!("{base}/{}", url.strip_prefix('/').unwrap_or(url))
    }
}

/// Sort ascending by episode number, comparing numerically where possible, one row per number.
pub(crate) fn sort_and_dedup(episodes: &mut Vec<Episode>) {
    let value = |e: &Episode| e.number.parse::<f64>().unwrap_or(f64::MAX);
    episodes.sort_by(|a, b| value(a).total_cmp(&value(b)).then_with(|| a.number.cmp(&b.number)));
    episodes.dedup_by(|a, b| a.number == b.number);
}

/// Title and URL of a card: the link's `title`, else the text of `title_sel`, else the slug.
pub(crate) fn card_link(
    card: scraper::ElementRef,
    link_sel: &scraper::Selector,
    title_sel: &scraper::Selector,
) -> Option<(String, String)> {
    let link = card.select(link_sel).next()?.value();
    let url = link.attr("href")?.to_string();
    let title = link
        .attr("title")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| text_of(card, title_sel))
        .unwrap_or_else(|| slug_from_url(&url));
    Some((title, url))
}

/// First element matching `sel` under `el`, as trimmed text — `None` if
/// absent or empty after trimming.
pub(crate) fn text_of(el: scraper::ElementRef, sel: &scraper::Selector) -> Option<String> {
    el.select(sel)
        .next()
        .map(|n| n.text().collect::<String>().trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The first number in `s`, e.g. "Episodio 12" -> "12", "Episodio 13.5" ->
/// "13.5". Falls back to the whole trimmed string if there are no digits at
/// all (never panics, never produces an empty episode number silently).
///
/// Deliberately the *first contiguous run*, not every digit character in the
/// string concatenated together: the latter turned "Episode 12 (1080p)" into
/// "121080" and "1x12" into "112" — real-looking labels this could plausibly
/// see from a markup change — instead of the actual episode number.
///
/// A single `.` **between two digit runs** is part of the number, not a
/// separator. Fractional episode numbers ("13.5", "10.5" — half-episodes,
/// recaps and specials, which all of these sites number that way) are real,
/// distinct episodes. Taking only the leading integer run collapsed
/// "Episodio 13.5" into "13" — the number the *real* episode 13 already owns.
/// Confirmed live on series 5006 ("Shingeki no Kyojin", tioanime): the diff
/// then classifies the half-episode as an already-known number, so
/// `refresh_episode_meta` rewrites episode 13's `url` to the half-episode's
/// href (corrupting it), the half-episode is never stored as its own row, and
/// the next scan hits `UNIQUE(series_id, url)` on the pair forever after.
/// Keeping the decimal makes it its own comparable value — `db::episodes::
/// parse_ep_number` already reads "13.5" as 13.5, so the seen-cascade orders
/// it correctly. `jkanime` (JSON `number` field) and `animeflv`
/// (`input.mseen[data-number]`) already carry the decimal through verbatim
/// and never went through this helper, which is why only tioanime/animeland
/// ever showed the bug.
///
/// Anything past a *second* `.` is still dropped ("2026.01.15" -> "2026.01"):
/// one decimal point is a number, two are a date.
pub(crate) fn digits_in(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let Some(start) = chars.iter().position(|c| c.is_ascii_digit()) else {
        return s.trim().to_string();
    };
    let mut end = start;
    while end < chars.len() && chars[end].is_ascii_digit() {
        end += 1;
    }
    // Only a '.' immediately followed by another digit continues the number —
    // a trailing "13." (end of a phrase) stays "13".
    if end + 1 < chars.len() && chars[end] == '.' && chars[end + 1].is_ascii_digit() {
        end += 1;
        while end < chars.len() && chars[end].is_ascii_digit() {
            end += 1;
        }
    }
    chars[start..end].iter().collect()
}

#[cfg(test)]
mod helper_tests {
    use super::*;

    #[test]
    fn digits_in_takes_the_first_run_not_every_digit_concatenated() {
        assert_eq!(digits_in("Episodio 12"), "12");
        assert_eq!(digits_in("Episode 12 (1080p)"), "12");
        assert_eq!(digits_in("1x12"), "1");
    }

    #[test]
    fn digits_in_falls_back_to_trimmed_input_with_no_digits() {
        assert_eq!(digits_in("  Especial  "), "Especial");
    }

    /// The series-5006 regression: a fractional episode label must NOT
    /// collapse onto the integer episode that shares its leading digits.
    #[test]
    fn digits_in_keeps_a_fractional_episode_number_distinct() {
        assert_eq!(digits_in("Episodio 13.5"), "13.5");
        assert_eq!(digits_in("Episodio 13"), "13");
        assert_ne!(
            digits_in("Episodio 13.5"),
            digits_in("Episodio 13"),
            "13.5 and 13 are different episodes and must never share a number"
        );
        assert_eq!(digits_in("Capitulo 10.5 (Recap)"), "10.5");
    }

    /// The decimal is only part of the number when a digit actually follows
    /// it — punctuation must not leak into an episode number.
    #[test]
    fn digits_in_stops_at_a_dot_that_is_not_followed_by_a_digit() {
        assert_eq!(digits_in("Episodio 13. Final"), "13");
        assert_eq!(digits_in("Episodio 13."), "13");
    }

    #[test]
    fn digits_in_takes_at_most_one_decimal_point() {
        assert_eq!(digits_in("2026.01.15"), "2026.01");
    }
}

// The five genre-archive methods above (`genre_list_url`, `parse_genre_list`,
// `genre_page_url`, `parse_finished_page`, `parse_pagination_last_page`)
// exist because AnimeYT has genre archives with a `.status.Completed`
// finished/not-finished marker on listing cards. They are ONLY consumed by
// `discover_swipe_card`/`decide_swipe` (commands.rs), which the catalog-swipe
// work already disconnected from the UI — the swipe deck now reads the local
// AniList catalog, not a live site scrape. A site with no equivalent
// "genre archive" concept (most sites: episode list + search only) should
// just not override these; contorting a site's real layout to fake a genre
// archive would be worse than admitting the concept doesn't apply there.
// (Removing these five from the trait outright, now that the swipe-from-site
// path is confirmed dead, is a follow-up cleanup — not done here to keep this
// change a pure additive refactor.)

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_for_animeytx_resolves() {
        assert!(adapter_for("animeytx").is_some());
    }

    #[test]
    fn adapter_for_unknown_site_is_none() {
        assert!(adapter_for("not-a-real-site").is_none());
    }

    #[test]
    fn every_site_is_complete() {
        for (i, site) in all_sites().iter().enumerate() {
            assert!(!all_sites()[..i].iter().any(|s| s.id == site.id), "{} twice", site.id);
            let url = url::Url::parse(site.default_base_url).unwrap();
            let host = url.host_str().unwrap();
            assert!(host == site.domain || host.ends_with(&format!(".{}", site.domain)), "{} is not on {}", site.id, site.domain);
            assert!(site.adapter.airing_url(site.default_base_url).starts_with("https://"), "{}", site.id);
        }
    }

    #[test]
    fn what_differs_between_sites() {
        let ids = |which: fn(&SiteInfo) -> bool| all_sites().iter().filter(|s| which(s)).map(|s| s.id).collect::<Vec<_>>();
        assert_eq!(ids(|s| s.request_gap != REQUEST_GAP), ["jkanime"]);
        assert_eq!(ids(|s| s.downloads.is_none()), ["animeland", "aniwaves", "animoratv"]);
        assert_eq!(ids(|s| s.downloads.as_ref().is_some_and(|d| d.only_supported)), ["animeytx", "animefenix"]);
        assert_eq!(ids(|s| s.downloads.as_ref().is_some_and(|d| d.container.is_some())), ["animeytx"]);
        assert_eq!(ids(|s| s.downloads.as_ref().is_some_and(|d| d.own_player.is_some())), ["gogoanime"]);
        assert_eq!(ids(|s| s.viewer.server_buttons.is_some()), ["tioanime", "animeflv", "jkanime", "monoschinos"]);
    }

    /// A trait object built from the genre-archive-less default impls must
    /// behave like "no genre archive" everywhere those methods are consulted
    /// — a struct that implements only the required methods proves the
    /// defaults compile and return the documented values.
    struct BareAdapter;
    impl SiteAdapter for BareAdapter {
        fn airing_url(&self, base_url: &str) -> String {
            format!("{base_url}/airing")
        }
        fn parse_airing(&self, _html: &str) -> Result<Vec<Series>> {
            Ok(vec![])
        }
        fn parse_series(&self, _html: &str) -> Result<Vec<Episode>> {
            Ok(vec![])
        }
        fn parse_series_detail(&self, _html: &str) -> Result<SeriesDetail> {
            Ok(SeriesDetail { genres: vec![], kind: None, synopsis: None })
        }
        fn search_url(&self, base_url: &str, query: &str) -> String {
            format!("{base_url}/search?q={query}")
        }
        fn parse_search_results(&self, _html: &str) -> Result<Vec<FinishedCard>> {
            Ok(vec![])
        }
    }

    #[test]
    fn genre_archive_methods_default_to_empty_and_page_one() {
        let a = BareAdapter;
        assert_eq!(a.genre_list_url("https://x"), "");
        assert_eq!(a.parse_genre_list("<html></html>").unwrap(), Vec::<(String, String)>::new());
        assert_eq!(a.genre_page_url("https://x", "slug", 2), "");
        assert_eq!(a.parse_finished_page("<html></html>").unwrap(), Vec::<crate::models::FinishedCard>::new());
        assert_eq!(a.parse_pagination_last_page("<html></html>"), 1);
    }
}
