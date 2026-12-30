use super::{slug_from_url, text_of, SiteAdapter, SiteInfo, Viewer, REQUEST_GAP};
use crate::models::{Episode, FinishedCard, Series, SeriesDetail};
use anyhow::{anyhow, Result};
use scraper::{ElementRef, Html, Selector};

pub struct AniwavesAdapter;

pub const SITE: SiteInfo = SiteInfo {
    id: "aniwaves",
    name: "Aniwaves",
    default_base_url: "https://aniwaves.pro",
    domain: "aniwaves.pro",
    adapter: &AniwavesAdapter,
    request_gap: REQUEST_GAP,
    viewer: Viewer {
        players: &[".player-container"],
        switchers: &[".player-controls-container"],
        // Player and servers are rendered by JS after load (the fixture has only the static shell).
        dynamic: true,
        anchor: "#app-wrapper",
        ..Viewer::NONE
    },
    downloads: None,
};

// Selectors confirmed against real captured HTML in src-tauri/tests/fixtures/
// (aniwaves_*.html, aniwaves_episodes.json), trimmed from https://aniwaves.pro.
//
// The site left aniwaves.ru (registration expired) for aniwaves.pro, a different
// engine: server-rendered Qwik behind Cloudflare, with new ids and paths.
// Old `/watch/<slug>-<id>` URLs answer 404 there.
//
// Rebuilt again in late 2026: `/title/...` paths redirect to `/watch/<id>-<slug>` (series) and
// `/watch/<id>-<slug>/ep-<episode id>`. Fixtures captured 2026-12-23.
//
// - Airing listing: `/search?status=currently_airing&sortby=field_update`. Listing and search
//   share one card: `a[href^=/watch/]` holding an `img` (its `alt` is the title), a "CC N"
//   badge (latest subbed episode) and the type in the last `span`.
// - Series page: `h1`, "Type:" label, genres as `a[href^=/search?genres=]`, synopsis in the
//   paragraph after the `h1`.
// - Episodes: the page only renders the last 30, so they come from the GraphQL endpoint the
//   page uses (`POST /z2/`), natively in `page_fetch` or through `episode_fetch_script`. The
//   server caps the first page at 60 and the rest at 120.
//   `date_create` is the site's import date, not the air date, so it is ignored.
// - Search: `/search?keyword=<query>`; an empty result says "No results found".
const BASE: &str = "https://aniwaves.pro";
const CARD: &str = "a[href^='/watch/']";
/// The episode list of a series, one page of it.
pub const EPISODES_QUERY: &str = "query get_q01($select: AnimesEpisodesList_Select){get_q01(select:$select){paging{total pages} items{data{ep_index ep_sub_index epPath}}}}";

/// Posters live on an image CDN, so an absolute http(s) cover keeps its host.
fn cover_abs(src: &str) -> String {
    let lower = src.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        src.to_string()
    } else {
        format!("{BASE}/{}", src.trim_start_matches('/'))
    }
}

/// Absolute URL for a scraped href. Relative paths resolve against `BASE`; an
/// absolute http(s) href is kept only when it points at the site's own host,
/// so a scraped page cannot plant an off-site URL (`None` drops it).
fn abs(path: &str) -> Option<String> {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let rest = path.split_once("://")?.1;
        let host = rest.split(['/', '?', '#']).next()?;
        let base_host = BASE.split_once("://")?.1;
        return host.eq_ignore_ascii_case(base_host).then(|| path.to_string());
    }
    if path.starts_with("//") || path.contains("://") {
        return None;
    }
    Some(format!("{BASE}/{}", path.trim_start_matches('/')))
}

/// Extra JS run in-page once the page is interactive, returning every episode of
/// the series as one GraphQL response. ExecuteScript cannot await promises
/// host-side, so synchronous XHR is mandatory. Any failed page yields `{}`: a
/// partial list is never returned.
const EPISODE_FETCH_SCRIPT: &str = r#"(function(){
    try {
        var m = location.pathname.match(/^\/(?:title|watch)\/(\d+)/);
        if (!m) return '{}';
        var query = 'query get_q01($select: AnimesEpisodesList_Select){get_q01(select:$select){paging{total pages} items{data{ep_index ep_sub_index epPath}}}}';
        var items = [];
        var pages = 1;
        for (var page = 1; page <= pages; page++) {
            if (page > 30) return '{}';
            var xhr = new XMLHttpRequest();
            xhr.open('POST', '/z2/', false);
            xhr.setRequestHeader('Content-Type', 'application/json');
            xhr.send(JSON.stringify({query: query, variables: {select: {ani_id: m[1], page: page, init: 120, size: 120}}}));
            if (xhr.status !== 200) return '{}';
            var list = JSON.parse(xhr.responseText).data.get_q01;
            pages = list.paging.pages;
            items = items.concat(list.items);
        }
        return JSON.stringify({data: {get_q01: {items: items}}});
    } catch (e) {
        return '{}';
    }
})()"#;

/// Title, absolute URL and poster of a listing/search card; `None` for the other links to a
/// series on the page.
fn card_info(card: ElementRef) -> Option<(String, String, Option<String>)> {
    let img_sel = Selector::parse("img[alt]").unwrap();
    let url = abs(card.value().attr("href")?.trim())?;
    let img = card.select(&img_sel).next()?;
    let title = img.value().attr("alt")?.trim().to_string();
    if title.is_empty() {
        return None;
    }
    let cover = img.value().attr("src").map(str::trim).filter(|s| !s.is_empty()).map(cover_abs);
    Some((title, url, cover))
}

impl SiteAdapter for AniwavesAdapter {
    fn airing_url(&self, base_url: &str) -> String {
        format!(
            "{}/search?status=currently_airing&sortby=field_update",
            base_url.trim_end_matches('/')
        )
    }

    // 24 cards per page; the scan stops at the first empty one.
    fn airing_page_url(&self, base_url: &str, page: u32) -> Option<String> {
        let first = self.airing_url(base_url);
        Some(if page <= 1 { first } else { format!("{first}&page={page}") })
    }

    fn parse_airing(&self, html: &str) -> Result<Vec<Series>> {
        let doc = Html::parse_document(html);
        let card_sel = Selector::parse(CARD).unwrap();
        let span_sel = Selector::parse("span").unwrap();

        let mut out = Vec::new();
        for card in doc.select(&card_sel) {
            let Some((title, url, cover_url)) = card_info(card) else {
                continue;
            };
            let site_episode_count = card
                .select(&span_sel)
                .find_map(|s| s.text().collect::<String>().trim().strip_prefix("CC ")?.parse::<i64>().ok());
            out.push(Series {
                id: 0,
                slug: slug_from_url(&url),
                title,
                url,
                cover_url,
                is_airing: true,
                followed: false,
                next_episode_at: None,
                site_episode_count,
                next_episode_estimated: false,
            });
        }
        Ok(out)
    }

    fn parse_series(&self, json: &str) -> Result<Vec<Episode>> {
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(json) else {
            return Ok(vec![]);
        };
        let Some(items) = parsed.pointer("/data/get_q01/items").and_then(|i| i.as_array()) else {
            return Ok(vec![]);
        };

        let mut out = Vec::new();
        for item in items {
            let data = &item["data"];
            let (Some(index), Some(path)) = (data["ep_index"].as_f64(), data["epPath"].as_str()) else {
                continue;
            };
            let Some(url) = abs(path) else { continue };
            // Same label the site shows: "124", or "124.125" for a special.
            let number = match data["ep_sub_index"].as_i64() {
                Some(sub) if sub > 0 => format!("{index}.{sub}"),
                _ => index.to_string(),
            };
            out.push(Episode {
                id: 0,
                series_id: 0,
                number,
                title: None,
                url,
                released_at: None,
                seen: false,
                download_path: None,
                download_status: None,
            });
        }
        Ok(out)
    }

    fn parse_series_detail(&self, html: &str) -> Result<SeriesDetail> {
        let doc = Html::parse_document(html);
        let genre_sel = Selector::parse("a[href^='/search?genres=']").unwrap();
        let label_sel = Selector::parse("div").unwrap();
        let span_sel = Selector::parse("span").unwrap();
        let synopsis_sel = Selector::parse("h1 ~ p").unwrap();

        let mut genres = Vec::new();
        for a in doc.select(&genre_sel) {
            // The site writes them in lower case.
            let name = a.text().collect::<String>();
            let mut chars = name.trim().chars();
            let name: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
            if !name.is_empty() && !genres.contains(&name) {
                genres.push(name);
            }
        }
        let kind = doc
            .select(&label_sel)
            .find(|d| d.text().next().is_some_and(|t| t.trim() == "Type:"))
            .and_then(|d| text_of(d, &span_sel));
        let synopsis = doc
            .select(&synopsis_sel)
            .next()
            .map(|el| el.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty());

        Ok(SeriesDetail { genres, kind, synopsis })
    }

    fn search_url(&self, base_url: &str, query: &str) -> String {
        let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        format!("{}/search?keyword={encoded}", base_url.trim_end_matches('/'))
    }

    fn parse_search_results(&self, html: &str) -> Result<Vec<FinishedCard>> {
        let doc = Html::parse_document(html);
        let card_sel = Selector::parse(CARD).unwrap();
        let kind_sel = Selector::parse("span").unwrap();

        let mut out = Vec::new();
        for card in doc.select(&card_sel) {
            let Some((title, url, poster_url)) = card_info(card) else {
                continue;
            };
            out.push(FinishedCard {
                title,
                url,
                poster_url,
                kind: card.select(&kind_sel).last().map(|k| k.text().collect::<String>().trim().to_string()).unwrap_or_default(),
                matched_genre: None,
            });
        }
        if out.is_empty() && !html.contains("No results found") {
            return Err(anyhow!("no cards and no \"No results found\"; not a recognizable search page"));
        }
        Ok(out)
    }

    fn episode_fetch_script(&self) -> Option<&'static str> {
        Some(EPISODE_FETCH_SCRIPT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_url_encodes_query() {
        let a = AniwavesAdapter;
        assert_eq!(
            a.search_url("https://aniwaves.pro/", "Shingeki no Kyojin"),
            "https://aniwaves.pro/search?keyword=Shingeki+no+Kyojin"
        );
    }

    #[test]
    fn airing_url_lists_currently_airing_by_update() {
        let a = AniwavesAdapter;
        assert_eq!(
            a.airing_url("https://aniwaves.pro/"),
            "https://aniwaves.pro/search?status=currently_airing&sortby=field_update"
        );
    }

    #[test]
    fn airing_listing_walks_every_page() {
        let a = AniwavesAdapter;
        let base = "https://aniwaves.pro";
        assert_eq!(a.airing_page_url(base, 1), Some(a.airing_url(base)));
        assert_eq!(a.airing_page_url(base, 3), Some(format!("{}&page=3", a.airing_url(base))));
    }

    #[test]
    fn parses_airing_fixture() {
        let html = include_str!("../../tests/fixtures/aniwaves_updated.html");
        let out = AniwavesAdapter.parse_airing(html).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out[1].slug, "98551-dark-machine-the-animation");
        assert_eq!(out[1].title, "DARK MACHINE: The Animation");
        assert_eq!(out[1].url, "https://aniwaves.pro/watch/98551-dark-machine-the-animation");
        assert!(out[1].cover_url.as_deref().unwrap().starts_with("https://aniwaves.pro/media/"));
        assert_eq!(out[1].site_episode_count, Some(11));
        assert!(out.iter().all(|s| s.is_airing && s.next_episode_at.is_none()));
    }

    #[test]
    fn parses_search_hits_fixture() {
        let html = include_str!("../../tests/fixtures/aniwaves_search_hits.html");
        let out = AniwavesAdapter.parse_search_results(html).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].title, "Black Clover 2nd Season");
        assert_eq!(out[0].url, "https://aniwaves.pro/watch/98981-black-clover-2nd-season");
        assert_eq!(out[0].kind, "TV");
        assert!(out[0].poster_url.is_some());
    }

    #[test]
    fn parses_search_empty_fixture_as_zero_results() {
        let html = include_str!("../../tests/fixtures/aniwaves_search_empty.html");
        assert!(AniwavesAdapter.parse_search_results(html).unwrap().is_empty());
    }

    #[test]
    fn parse_search_results_errs_on_unrecognizable_page() {
        let err = AniwavesAdapter.parse_search_results("<html><body><p>parked</p></body></html>");
        assert!(err.is_err());
    }

    #[test]
    fn parses_episodes_json_fixture() {
        let json = include_str!("../../tests/fixtures/aniwaves_episodes.json");
        let out = AniwavesAdapter.parse_series(json).unwrap();
        let numbers: Vec<&str> = out.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, ["1", "2", "124", "124.125", "1222"]);
        assert_eq!(out[0].url, "https://aniwaves.pro/title/88516/31912809-episode-1");
        assert_eq!(out[3].url, "https://aniwaves.pro/title/88516/32110288-episode-124-125");
        // The site only has its own import date, not the air date.
        assert!(out.iter().all(|e| e.released_at.is_none() && e.title.is_none() && !e.seen));
    }

    #[test]
    fn parse_series_handles_malformed_and_error_json_gracefully() {
        let a = AniwavesAdapter;
        for bad in ["", "not json", "{}", r#"{"errors":[{"message":"x"}]}"#, r#"{"data":{"get_q01":null}}"#] {
            assert_eq!(a.parse_series(bad).unwrap(), vec![], "{bad}");
        }
    }

    #[test]
    fn parses_series_detail_fixture() {
        let html = include_str!("../../tests/fixtures/aniwaves_series.html");
        let d = AniwavesAdapter.parse_series_detail(html).unwrap();
        assert_eq!(d.genres, ["Action", "Fantasy", "Adventure", "Comedy", "Shounen"]);
        assert_eq!(d.kind.as_deref(), Some("TV"));
        assert!(d.synopsis.unwrap().starts_with("As tyranny"));
    }

    #[test]
    fn episode_fetch_script_is_present_and_synchronous() {
        let s = AniwavesAdapter.episode_fetch_script().unwrap();
        assert!(s.contains("'/z2/'") && s.contains("get_q01"));
        assert!(s.contains("false") && !s.contains("await ") && !s.contains("Promise"));
    }

    #[test]
    fn abs_keeps_relative_and_same_host_only() {
        assert_eq!(abs("/title/1-x").as_deref(), Some("https://aniwaves.pro/title/1-x"));
        assert_eq!(abs("https://aniwaves.pro/title/1-x").as_deref(), Some("https://aniwaves.pro/title/1-x"));
        assert_eq!(abs("https://evil.example/title/1-x"), None);
        assert_eq!(abs("https://aniwaves.pro.evil.example/x"), None);
        assert_eq!(abs("//evil.example/x"), None);
        assert_eq!(abs("javascript:alert(1)").as_deref(), Some("https://aniwaves.pro/javascript:alert(1)"));
    }

    #[test]
    fn episode_fetch_script_gives_up_instead_of_returning_a_partial_list() {
        let s = AniwavesAdapter.episode_fetch_script().unwrap();
        assert!(s.contains("if (page > 30) return '{}'"));
        assert!(!s.contains("page <= 30"));
    }

    #[test]
    fn genre_archive_methods_use_the_trait_defaults() {
        let a = AniwavesAdapter;
        assert_eq!(a.genre_list_url("https://aniwaves.pro"), "");
        assert_eq!(a.parse_genre_list("<html></html>").unwrap(), Vec::<(String, String)>::new());
        assert_eq!(a.genre_page_url("https://aniwaves.pro", "action", 1), "");
        assert_eq!(a.parse_finished_page("<html></html>").unwrap(), Vec::<FinishedCard>::new());
        assert_eq!(a.parse_pagination_last_page("<html></html>"), 1);
    }
}
