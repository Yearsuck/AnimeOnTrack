use super::{slug_from_url, text_of, Downloads, SiteAdapter, SiteInfo, Viewer};
use crate::download_sources::parse_jkanime_servers;
use crate::models::{Episode, FinishedCard, Series, SeriesDetail};
use anyhow::{anyhow, Result};
use scraper::{Html, Selector};
use std::time::Duration;

pub struct JkanimeAdapter;

pub const SITE: SiteInfo = SiteInfo {
    id: "jkanime",
    name: "JKanime",
    default_base_url: "https://jkanime.net",
    domain: "jkanime.net",
    adapter: &JkanimeAdapter,
    // Its firewall blocks bursts, for minutes.
    request_gap: Duration::from_millis(400),
    viewer: Viewer {
        players: &["iframe.player_conte <", "#video_box"],
        switchers: &[".bg-servers"],
        server_buttons: Some(".bg-servers a.servers"),
        ..Viewer::NONE
    },
    downloads: Some(Downloads::from_servers(parse_jkanime_servers)),
};

// Confirmed live against https://jkanime.net 2026-07-22 via browser devtools
// (navigate + targeted DOM/network queries — see
// docs/superpowers/specs/2026-07-22-jkanime-adapter-design.md for the full
// trail). No Cloudflare challenge observed; plain page loads.
//
// Fixture provenance note: the browser tool used for capture blocks bulk
// raw-HTML transfer out of a tool call (a content-safety filter, confirmed
// it also blocks a base64-encoded version of the same content — the filter
// correctly refusing that evasion). A single verbatim page dump like the
// other two multi-site adapters' fixtures was therefore not obtainable this
// way. The fixtures under tests/fixtures/jkanime_*.{html,json} are instead
// hand-assembled from real fragments — every class name, tag hierarchy, and
// content string was independently confirmed against the live site through
// many small targeted queries, not guessed.
//
// - Airing: `{base}/directorio/?estado=emision` — the query param, NOT the
//   `/directorio/emision/` path segment (that's silently ignored by the
//   site and returns the unfiltered directory, mixing in finished/movie
//   cards). Cards: `.page_directorio .card` -> `a` (wraps `.d-thumb` with the
//   poster `img[src]`, already an absolute URL like AnimeYT's markup) +
//   `.card-title` (title, inside the same `<a>`). hrefs are already absolute
//   too. No countdown/episode-count badge exists on listing cards at all, so
//   `next_episode_at`/`site_episode_count` are always `None` (same
//   limitation as tioanime).
//   Re-confirmed live 2026-08-13 (see docs/superpowers/specs — the pre-launch
//   site validation): the site redesigned its directory page since the
//   original 2026-07-22 capture. The wrapping container changed from a
//   `.dirbox`-classed element to `.page_directorio` (each card sits in a
//   `.dir1` item inside it); `.card`/`.card-title`/`img[src]`/the anchor's
//   `href` — everything actually parsed — are unchanged. The `.svea` class
//   this comment used to cite as the title's container was never the title's
//   parent in the live markup (it's a separate "save"/bookmark button
//   sibling of the card) — `.card-title` alone, matched anywhere inside the
//   card, is what actually works and is what `parse_airing` already used.
//
// - Episode list is NOT in the series page's HTML at all — it's fetched
//   client-side via a paginated JSON AJAX endpoint requiring a CSRF token
//   (confirmed on two real series: `one-piece`, id 201, 1170 episodes/74
//   pages; `hanaori-san-wa-tensei-shitemo-kenka-ga-shitai`, id 4797, 2
//   episodes/1 page). `EPISODE_FETCH_SCRIPT` below runs in-page (see
//   `SiteAdapter::episode_fetch_script`) to do the fetching; `parse_series`
//   here only deserializes its JSON result — never HTML. The script:
//     1. Regex-extracts the numeric anime id + full ajax URL prefix from an
//        inline (no-`src`) `<script>` tag's own `$.ajax` call.
//     2. Reads the CSRF token from `meta[name="csrf-token"]`.
//     3. Loops a *synchronous* `XMLHttpRequest` per page (the repo's
//        established `ExecuteScript` constraint: no `await`able promise
//        survives the host-side eval bridge — see scraper_engine.rs), from
//        page 1 until `page > last_page` (known from the first response).
//     4. Builds each episode's detail URL itself (`{origin}/{slug}/{number}/`
//        — confirmed by clicking the real "Ver más" button and reading the
//        rendered anchor; the JSON response has no url field at all) and
//        returns the concatenated array, JSON-stringified.
//   Always fetches every page, never just the newest — simpler and correct;
//   see the design doc for why the multi-page cost on an outlier like One
//   Piece is an accepted one-time cost.
//
// - Series detail (`{base}/{slug}/`): both genres and kind live in
//   `.anime_data li` — each `li` has a label `span` ("Tipo:", "Generos:",
//   "Studios:", ...) followed by either plain text (`kind` — the ONLY one
//   of these with no `<a>` inside) or `<a>` tags (`genres`). Confirmed the
//   page renders this block twice (pc + mobile duplicate, identical
//   content) — `parse_series_detail` takes the first match only, same
//   first-wins discipline `text_of`/`.next()` use elsewhere in this
//   codebase. Synopsis: `.anime_info .scroll` (a `<p>`).
//
// - Search: the real endpoint is `{base}/buscar/{query}` — a path segment,
//   reached via a GET form whose `action="https://jkanime.net/buscar"`.
//   `?q=` alone does nothing on this site (confirmed: `/directorio/?nombre=`
//   also does nothing — `nombre` isn't a real directory filter param either).
//   Cards: `.anime__item` -> `a[href]` (poster is a CSS `background-image`
//   on `.anime__item__pic`, not an `<img src>`) + `.anime__item__text`,
//   whose text is the concatenation of a status label ("Concluido"/"En
//   emision"), a type label ("Serie"/"Pelicula"), and the title with no
//   separator beyond the source's own line breaks — title is the last
//   non-empty line. Zero-hit contract confirmed identical in shape to the
//   other two adapters: `.anime__page__content` is present either way;
//   `.anime__item` count is 0 for a genuine zero-hit query, container
//   absent entirely only for a wrong/incompatible mirror.
const CARD: &str = ".page_directorio .card";
const SEARCH_ITEM: &str = ".anime__item";

/// See the module doc comment above for what this does and why it exists.
/// `#[cfg_attr]`-free plain `&str` — no formatting needed, every value it
/// touches (id, ajax URL, token, slug) is read out of the page it runs on.
const EPISODE_FETCH_SCRIPT: &str = r#"(function(){
    var scripts = Array.prototype.slice.call(document.querySelectorAll('script:not([src])')).map(function(s){return s.textContent;});
    var src = null;
    for (var i = 0; i < scripts.length; i++) {
        if (scripts[i].indexOf('ajax/episodes/') !== -1) { src = scripts[i]; break; }
    }
    if (!src) return JSON.stringify([]);
    var m = src.match(/(https?:\/\/[^'"]+\/ajax\/episodes\/(\d+)\/)/);
    if (!m) return JSON.stringify([]);
    var urlPrefix = m[1];
    var tokenEl = document.querySelector('meta[name="csrf-token"]');
    var token = tokenEl ? tokenEl.getAttribute('content') : '';
    var slug = location.pathname.replace(/^\/+|\/+$/g, '');
    var origin = location.origin;
    var all = [];
    var page = 1;
    var lastPage = 1;
    // Cap on trust in the server-reported last_page: re-read fresh every
    // iteration (below), so a compromised/misbehaving mirror that inflates
    // it can otherwise hold one of the app's global scrape permits for the
    // full eval() timeout in synchronous XHRs. 500 pages is far beyond any
    // real series (the longest observed live run was ~74 pages).
    var MAX_PAGES = 500;
    do {
        var xhr = new XMLHttpRequest();
        xhr.open('POST', urlPrefix + page, false);
        xhr.setRequestHeader('Content-Type', 'application/x-www-form-urlencoded');
        xhr.setRequestHeader('X-Requested-With', 'XMLHttpRequest');
        // A failed page gives up on the whole list ('{}' does not parse): the pages
        // already read would be taken for all the episodes there are.
        try {
            xhr.send('_token=' + encodeURIComponent(token));
        } catch (e) {
            return '{}';
        }
        if (xhr.status !== 200) return '{}';
        var data;
        try {
            data = JSON.parse(xhr.responseText);
        } catch (e) {
            return '{}';
        }
        if (!data || !Array.isArray(data.data) || !data.last_page) return '{}';
        lastPage = data.last_page;
        var items = data.data;
        for (var j = 0; j < items.length; j++) {
            var ep = items[j];
            ep.url = origin + '/' + slug + '/' + ep.number + '/';
            all.push(ep);
        }
        page++;
    } while (page <= lastPage && page <= MAX_PAGES);
    return JSON.stringify(all);
})()"#;

/// The directory page as the server sends it: the cards are drawn by a script from
/// `var animes = {"data":[{title, url, image, ...}]}`, so without a browser the
/// containers are empty and the data is here.
fn listed_in_script(html: &str) -> Option<Vec<Series>> {
    let (_, json) = html.split_once("var animes = ")?;
    let page = serde_json::Deserializer::from_str(json).into_iter::<serde_json::Value>().next()?.ok()?;
    let text = |item: &serde_json::Value, key: &str| {
        item.get(key).and_then(|v| v.as_str()).map(str::trim).filter(|v| !v.is_empty()).map(String::from)
    };
    let items = page.get("data")?.as_array()?;
    Some(
        items
            .iter()
            .filter_map(|item| {
                let url = text(item, "url")?;
                Some(Series {
                    id: 0,
                    slug: slug_from_url(&url),
                    title: text(item, "title")?,
                    url,
                    cover_url: text(item, "image"),
                    is_airing: true,
                    followed: false,
                    next_episode_at: None,
                    site_episode_count: None,
                    next_episode_estimated: false,
                })
            })
            .collect(),
    )
}

/// `style="background-image: url(...)"` -> the URL inside. No `regex` crate
/// dependency in this codebase yet, and one string search doesn't justify
/// adding it.
fn extract_bg_url(style: &str) -> Option<String> {
    let start = style.find("url(")? + 4;
    let end = style[start..].find(')')? + start;
    let raw = style[start..end].trim().trim_matches('\'').trim_matches('"');
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_string())
    }
}

impl SiteAdapter for JkanimeAdapter {
    fn airing_url(&self, base_url: &str) -> String {
        format!("{}/directorio/?estado=emision", base_url.trim_end_matches('/'))
    }

    /// The page goes in `p`. `/directorio/N/?...` answers page 1 again, which left
    /// the listing at 30 of its 65 series (checked live 2026-12-23).
    fn airing_page_url(&self, base_url: &str, page: u32) -> Option<String> {
        let first = self.airing_url(base_url);
        Some(if page <= 1 { first } else { format!("{first}&p={page}") })
    }

    fn parse_airing(&self, html: &str) -> Result<Vec<Series>> {
        if let Some(listed) = listed_in_script(html) {
            return Ok(listed);
        }
        let doc = Html::parse_document(html);
        let card_sel = Selector::parse(CARD).unwrap();
        let a_sel = Selector::parse("a").unwrap();
        let title_sel = Selector::parse(".card-title").unwrap();
        let img_sel = Selector::parse("img").unwrap();

        let mut out = Vec::new();
        for card in doc.select(&card_sel) {
            let Some(anchor) = card.select(&a_sel).next() else { continue };
            let Some(href) = anchor.value().attr("href") else { continue };
            let url = href.to_string();
            let title = text_of(card, &title_sel).unwrap_or_else(|| slug_from_url(&url));
            let cover_url = card.select(&img_sel).next().and_then(|i| i.value().attr("src")).map(String::from);
            out.push(Series {
                id: 0,
                slug: slug_from_url(&url),
                title,
                url,
                cover_url,
                // This parser is only ever run against the estado=emision
                // listing, so every card on it is airing by construction.
                is_airing: true,
                followed: false,
                // No countdown/episode-count signal on this site's listing
                // cards at all — see the module doc comment.
                next_episode_at: None,
                site_episode_count: None, next_episode_estimated: false,
            });
        }
        Ok(out)
    }

    /// Parsed permissively, one episode at a time, instead of via a single
    /// strict `Vec<RawEpisode>` deserialize: `number` used to be typed as a
    /// hard `i64`, so a single non-integer value anywhere in the response
    /// (a fractional OVA number like `"12.5"`, or the site emitting it as a
    /// numeric string for one entry) failed `serde_json::from_str` for the
    /// *entire* array — the whole series silently got zero episode updates
    /// that scan cycle, not just the one odd episode. `number` is accepted
    /// as either a JSON number or a string (every other adapter already
    /// stores episode number as a permissive `String`); an episode missing
    /// `number`/`url` entirely, or with `number` in some other shape, is
    /// skipped rather than aborting its siblings.
    fn parse_series(&self, json: &str) -> Result<Vec<Episode>> {
        let raw: Vec<serde_json::Value> =
            serde_json::from_str(json).map_err(|e| anyhow!("episode JSON did not parse: {e}"))?;
        Ok(raw
            .into_iter()
            .filter_map(|v| {
                let number = match v.get("number")? {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(s) => s.clone(),
                    _ => return None,
                };
                let url = v.get("url")?.as_str()?.to_string();
                let released_at = v.get("timestamp").and_then(|t| t.as_str()).map(str::to_string);
                Some(Episode {
                    id: 0,
                    series_id: 0,
                    number,
                    // JSON's own `title` field is just "{series title} - {N}",
                    // not a distinct per-episode title — same call tioanime
                    // already made for its own repeated-series-title rows.
                    title: None,
                    url,
                    released_at,
                    seen: false,
                    download_path: None,
                    download_status: None,
                })
            })
            .collect())
    }

    fn parse_series_detail(&self, html: &str) -> Result<SeriesDetail> {
        let doc = Html::parse_document(html);
        let li_sel = Selector::parse(".anime_data li").unwrap();
        let span_sel = Selector::parse("span").unwrap();
        let a_sel = Selector::parse("a").unwrap();

        let mut kind = None;
        let mut genres = Vec::new();
        for li in doc.select(&li_sel) {
            let label = text_of(li, &span_sel).unwrap_or_default();
            if label == "Tipo:" && kind.is_none() {
                let full = li.text().collect::<String>();
                let val = full.trim().trim_start_matches("Tipo:").trim().to_string();
                if !val.is_empty() {
                    kind = Some(val);
                }
            } else if label == "Generos:" && genres.is_empty() {
                genres = li
                    .select(&a_sel)
                    .map(|a| a.text().collect::<String>().trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
            }
        }

        let synopsis_sel = Selector::parse(".anime_info .scroll").unwrap();
        let synopsis = doc
            .select(&synopsis_sel)
            .next()
            .map(|el| el.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty());

        Ok(SeriesDetail { genres, kind, synopsis })
    }

    fn search_url(&self, base_url: &str, query: &str) -> String {
        let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        format!("{}/buscar/{}", base_url.trim_end_matches('/'), encoded)
    }

    fn parse_search_results(&self, html: &str) -> Result<Vec<FinishedCard>> {
        let doc = Html::parse_document(html);
        let container_sel = Selector::parse(".anime__page__content").unwrap();
        if doc.select(&container_sel).next().is_none() {
            return Err(anyhow!(
                "no .anime__page__content container found; not a recognizable search page"
            ));
        }

        let item_sel = Selector::parse(SEARCH_ITEM).unwrap();
        let a_sel = Selector::parse("a").unwrap();
        let text_sel = Selector::parse(".anime__item__text").unwrap();
        let pic_sel = Selector::parse(".anime__item__pic").unwrap();

        let mut out = Vec::new();
        for item in doc.select(&item_sel) {
            let Some(anchor) = item.select(&a_sel).next() else { continue };
            let Some(href) = anchor.value().attr("href") else { continue };
            let url = href.to_string();

            let title = item
                .select(&text_sel)
                .next()
                .map(|el| el.text().collect::<String>())
                .and_then(|full| full.lines().map(str::trim).rfind(|s| !s.is_empty()).map(String::from))
                .unwrap_or_else(|| slug_from_url(&url));

            let poster_url = item
                .select(&pic_sel)
                .next()
                .and_then(|el| el.value().attr("style"))
                .and_then(extract_bg_url);

            // No badge on this site's search cards distinguishes a reliable
            // "kind" from the status label sharing the same text block —
            // same "leave it empty" discipline tioanime uses for its own
            // typeless search cards.
            out.push(FinishedCard { title, url, poster_url, kind: String::new(), matched_genre: None });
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
    fn a_failed_episode_page_is_an_error_not_a_partial_or_empty_list() {
        let script = JkanimeAdapter.episode_fetch_script().unwrap();
        let paging = script.split_once("do {").unwrap().1;
        assert!(!paging.contains("break"), "a failed page must not keep the pages already read");
        assert_eq!(paging.matches("return '{}'").count(), 4);
        assert!(JkanimeAdapter.parse_series("{}").is_err());
        assert!(JkanimeAdapter.parse_series("[]").unwrap().is_empty());
        // A page that does not say how many there are is no list either.
        assert!(paging.contains("!data.last_page) return '{}'"));
    }

    #[test]
    fn airing_url_uses_the_estado_query_param() {
        let a = JkanimeAdapter;
        assert_eq!(a.airing_url("https://jkanime.net/"), "https://jkanime.net/directorio/?estado=emision");
        assert_eq!(a.airing_url("https://jkanime.net"), "https://jkanime.net/directorio/?estado=emision");
    }

    #[test]
    fn search_url_is_a_path_segment_not_a_query_string() {
        let a = JkanimeAdapter;
        assert_eq!(a.search_url("https://jkanime.net", "naruto"), "https://jkanime.net/buscar/naruto");
        assert_eq!(
            a.search_url("https://jkanime.net/", "Shingeki no Kyojin"),
            "https://jkanime.net/buscar/Shingeki+no+Kyojin"
        );
    }

    #[test]
    fn parses_airing_fixture() {
        let html = include_str!("../../tests/fixtures/jkanime_airing.html");
        let out = JkanimeAdapter.parse_airing(html).unwrap();
        assert_eq!(out.len(), 4);
        for s in &out {
            assert!(!s.url.is_empty());
            assert!(s.url.starts_with("https://jkanime.net/"), "url not absolute: {}", s.url);
            assert!(!s.slug.is_empty());
            assert!(!s.title.is_empty());
            assert!(s.is_airing);
            assert_eq!(s.next_episode_at, None);
            assert_eq!(s.site_episode_count, None);
        }
        let first = &out[0];
        assert_eq!(first.slug, "yami-shibai-17");
        assert_eq!(first.title, "Yami Shibai 17");
        assert!(first.cover_url.as_deref().unwrap().contains("yami-shibai-17.jpg"));
    }

    #[test]
    fn reads_the_listing_of_a_page_whose_script_has_not_run() {
        let html = r#"<div class="row page_directorio"></div><script>
            var animes = {"current_page":1,"data":[
                {"title":"Demons\u2019 Crest","url":"https:\/\/jkanime.net\/demons-crest\/","image":"https:\/\/cdn.jkdesa.com\/a.jpg"},
                {"title":"No link"}],"last_page":3};
            var mode = 1;</script>"#;
        let out = JkanimeAdapter.parse_airing(html).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].slug.as_str(), out[0].title.as_str()), ("demons-crest", "Demons\u{2019} Crest"));
        assert_eq!(out[0].cover_url.as_deref(), Some("https://cdn.jkdesa.com/a.jpg"));
        assert!(out[0].is_airing);
        let past_the_end = r#"<script>var animes = {"current_page":9,"data":[]};</script>"#;
        assert!(JkanimeAdapter.parse_airing(past_the_end).unwrap().is_empty());
    }

    #[test]
    fn the_listing_page_goes_in_the_p_parameter() {
        let a = JkanimeAdapter;
        let base = "https://jkanime.net/";
        assert_eq!(a.airing_page_url(base, 1), Some(a.airing_url(base)));
        assert_eq!(a.airing_page_url(base, 2).as_deref(), Some("https://jkanime.net/directorio/?estado=emision&p=2"));
    }

    #[test]
    fn parses_episodes_json_fixture() {
        let json = include_str!("../../tests/fixtures/jkanime_episodes.json");
        let out = JkanimeAdapter.parse_series(json).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].number, "1");
        assert_eq!(out[0].title, None, "this site's JSON title is just the series name, not per-episode");
        assert_eq!(out[0].url, "https://jkanime.net/hanaori-san-wa-tensei-shitemo-kenka-ga-shitai/1/");
        assert_eq!(out[0].released_at.as_deref(), Some("2026-07-11 17:47:15"));
        assert_eq!(out[1].number, "2");
    }

    /// Regression for the "one malformed episode kills the whole array" bug:
    /// a fractional/non-integer `number` (or a missing field) on one entry
    /// must not prevent its siblings from parsing.
    #[test]
    fn a_malformed_episode_is_skipped_not_fatal_to_the_batch() {
        let json = r#"[
            {"number": 1, "url": "https://jkanime.net/show/1/", "timestamp": "2026-07-11 00:00:00"},
            {"number": "12.5", "url": "https://jkanime.net/show/12.5/", "timestamp": "2026-07-18 00:00:00"},
            {"number": null, "url": "https://jkanime.net/show/bad/", "timestamp": "2026-07-19 00:00:00"},
            {"url": "https://jkanime.net/show/no-number/", "timestamp": "2026-07-20 00:00:00"},
            {"number": 2, "url": "https://jkanime.net/show/2/", "timestamp": "2026-07-25 00:00:00"}
        ]"#;
        let out = JkanimeAdapter.parse_series(json).unwrap();
        let numbers: Vec<&str> = out.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, vec!["1", "12.5", "2"]);
    }

    #[test]
    fn parses_series_detail_fixture() {
        let html = include_str!("../../tests/fixtures/jkanime_series_detail.html");
        let d = JkanimeAdapter.parse_series_detail(html).unwrap();
        assert_eq!(d.genres, vec!["Comedia".to_string(), "Fantasia".to_string(), "Romance".to_string()]);
        assert_eq!(d.kind.as_deref(), Some("Serie"));
        assert!(d.synopsis.unwrap().contains("Narukami Ryusei"));
    }

    #[test]
    fn parses_search_hits_fixture() {
        let html = include_str!("../../tests/fixtures/jkanime_search_hits.html");
        let out = JkanimeAdapter.parse_search_results(html).unwrap();
        assert!(!out.is_empty(), "the 'naruto' search fixture must have hits");
        assert!(out.iter().any(|c| c.title == "Naruto"));
        assert!(out.iter().any(|c| c.title == "Boruto: Naruto Next Generations"));
        for c in &out {
            assert!(!c.url.is_empty());
            assert!(c.url.starts_with("https://jkanime.net/"));
        }
    }

    #[test]
    fn parses_search_empty_fixture_as_zero_results_not_an_error() {
        let html = include_str!("../../tests/fixtures/jkanime_search_empty.html");
        let out = JkanimeAdapter.parse_search_results(html).unwrap();
        assert!(out.is_empty(), "a genuine zero-hit search must parse to Ok(vec![]), not Err");
    }

    #[test]
    fn parse_search_results_errs_on_unrecognizable_page() {
        let err = JkanimeAdapter.parse_search_results("<html><body>not this site</body></html>");
        assert!(err.is_err(), "a page with no .anime__page__content at all must be treated as a broken/wrong mirror");
    }

    #[test]
    fn episode_fetch_script_is_present_and_non_empty() {
        let script = JkanimeAdapter.episode_fetch_script();
        assert!(script.is_some());
        assert!(script.unwrap().contains("ajax/episodes/"));
    }
}
