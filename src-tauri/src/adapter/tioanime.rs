use super::{digits_in, slug_from_url, text_of, Downloads, SiteAdapter, SiteInfo, Viewer, REQUEST_GAP};
use crate::download_sources::parse_tioanime_servers;
use crate::models::{Episode, FinishedCard, Series, SeriesDetail};
use anyhow::Result;
use scraper::{Html, Selector};

pub struct TioanimeAdapter;

pub const SITE: SiteInfo = SiteInfo {
    id: "tioanime",
    name: "TioAnime",
    default_base_url: "https://tioanime.com",
    domain: "tioanime.com",
    adapter: &TioanimeAdapter,
    request_gap: REQUEST_GAP,
    viewer: Viewer {
        players: &["#video-container"],
        switchers: &["#episode-options"],
        server_buttons: Some("#episode-options a"),
        ..Viewer::NONE
    },
    downloads: Some(Downloads::from_servers(parse_tioanime_servers)),
};

// Selectors confirmed against real captured HTML (src-tauri/tests/fixtures,
// captured live 2026-07-11 via scraper_engine::fetch_html against
// https://tioanime.com — NOT a DooPlay site like AnimeYT, `.bsx`/`.eplister`
// do not exist here).
//
// - Airing listing: `/directorio?status=1` (the "En emisión" filter on the
//   site's own directory browser — confirmed from the `<select id="status">`
//   options on `/directorio`; `status=2` is "Finalizado"). Cards are
//   `ul.animes li article.anime`, each a single `<a href="/anime/{slug}">`
//   wrapping a poster `<img src>` and an `<h3 class="title">`. No countdown
//   or episode-count badge of any kind is present on these cards — unlike
//   AnimeYT's `.bsx` (`data-rlsdt`/`.sb`), so `next_episode_at` and
//   `site_episode_count` are always `None` here; the airing-grid sort for
//   this site falls back to title order (see the design spec, task 8).
// - A series page (`/anime/{slug}`) carries BOTH the episode list AND the
//   genres/kind/synopsis, so `series.html`/`series_detail.html` are the same
//   captured fixture, matching the spec's explicit allowance for that case.
//   Episode rows are `.episodes-list li`; the episode number is parsed out
//   of the `p span` "Episodio N" text (no dedicated number-only element like
//   AnimeYT's `.epl-num`), and the release-relative-date is the *sibling*
//   `span` directly under `.flex-grow-1` (a CSS child combinator distinguishes
//   it from the nested "Episodio N" span — both are plain `<span>`s).
//   Per-episode titles don't exist on this site (the row repeats the SERIES
//   title, not an episode-specific one), so `Episode.title` is always `None`.
// - Genres: `.genres a` text. Kind: `.meta .anime-type-peli` text (e.g.
//   "TV") — confirmed only present on the *detail* page's `.meta` block;
//   listing/search cards carry no type badge at all (the "Pelicula" badge
//   seen on the homepage's movie rail is a different, unrelated section).
//   Synopsis: `.sinopsis` text.
// - Search: `/directorio?q={query}` reuses the exact same `ul.animes`
//   listing markup as the airing/status filter (confirmed live against both
//   a hit and a genuine zero-result query) — including on a zero-hit
//   search, where the `ul.animes` container is present but empty, same
//   "container present but empty = zero results, container absent entirely
//   = wrong/incompatible mirror" contract AnimeYT's `.listupd` uses.
// - No genre-archive concept confirmed on this site distinct from the plain
//   directory filter above (no separate finished-vs-ongoing marker at the
//   *listing* card level, only on the detail page's `.status` button, which
//   isn't reachable without an extra fetch per card) — the five genre-archive
//   trait methods are left at their default (no-op) implementations.
//
// KNOWN LIMITATION (not raised by the design spec, found while implementing):
// every `href`/`src` captured on this site is relative ("/anime/slug",
// "/uploads/portadas/x.jpg"), unlike AnimeYT's site markup which already
// emits absolute URLs. `SiteAdapter::parse_*` has no `base_url` parameter to
// resolve these against, so this adapter resolves them against the fixed
// `BASE` constant below (the default mirror) rather than whatever mirror
// actually served the page. In practice this only matters if a *second*
// tioanime mirror is ever configured and used instead of the default — until
// then `BASE` and the working mirror are the same domain. A real fix would
// thread the working mirror into every parse_* call; out of scope here
// (AnimeYT never hit this because its own markup happens to already be
// absolute).
const BASE: &str = "https://tioanime.com";
const CARD: &str = "ul.animes li article.anime";
const EP_ROW: &str = ".episodes-list li";

/// The JSON array a page script assigns with `var <name> = [...];`.
fn script_array<T: serde::de::DeserializeOwned>(html: &str, name: &str) -> Option<Vec<T>> {
    let declaration = format!("var {name} = ");
    let start = html.find(&declaration)? + declaration.len();
    let mut values = serde_json::Deserializer::from_str(&html[start..]).into_iter::<Vec<T>>();
    values.next()?.ok()
}

/// The episode list as the page carries it (`anime_info`, `episodes`, `episodes_details`), before
/// its script draws the rows: complete, and there without running anything.
fn episodes_from_script(html: &str) -> Option<Vec<Episode>> {
    let info: Vec<serde_json::Value> = script_array(html, "anime_info")?;
    let slug = info.get(1)?.as_str().filter(|s| !s.is_empty())?;
    let numbers: Vec<serde_json::Number> = script_array(html, "episodes")?;
    if numbers.is_empty() {
        return None;
    }
    let details: Vec<String> = script_array(html, "episodes_details").unwrap_or_default();
    Some(
        numbers
            .iter()
            .enumerate()
            .map(|(i, number)| Episode {
                id: 0,
                series_id: 0,
                number: number.to_string(),
                title: None,
                url: abs(&format!("/ver/{slug}-{number}")),
                released_at: details.get(i).cloned(),
                seen: false,
                download_path: None,
                download_status: None,
            })
            .collect(),
    )
}

fn abs(path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        path.to_string()
    } else if let Some(stripped) = path.strip_prefix('/') {
        format!("{BASE}/{stripped}")
    } else {
        format!("{BASE}/{path}")
    }
}


impl SiteAdapter for TioanimeAdapter {
    fn airing_url(&self, base_url: &str) -> String {
        format!("{}/directorio?status=1", base_url.trim_end_matches('/'))
    }

    /// TioAnime's "En emisión" directory paginates with `&p=N` (~20 cards per
    /// page, ~5 pages) — confirmed live: `?status=1&p=2` returns a completely
    /// different set of shows than page 1, and `p` past the last page returns an
    /// empty `ul.animes`, which `scan_airing` uses as the natural stop. Without
    /// this, only the first 20 airing series were ever scraped and every
    /// followed show on pages 2+ silently vanished from the airing grid.
    fn airing_page_url(&self, base_url: &str, page: u32) -> Option<String> {
        Some(format!("{}/directorio?status=1&p={}", base_url.trim_end_matches('/'), page.max(1)))
    }

    fn parse_airing(&self, html: &str) -> Result<Vec<Series>> {
        let doc = Html::parse_document(html);
        let container_sel = Selector::parse("ul.animes").unwrap();
        if doc.select(&container_sel).next().is_none() {
            return Err(anyhow::anyhow!(
                "no ul.animes container found; not a recognizable airing listing page"
            ));
        }
        let card_sel = Selector::parse(CARD).unwrap();
        let a_sel = Selector::parse("a").unwrap();
        let title_sel = Selector::parse(".title").unwrap();
        let img_sel = Selector::parse("img").unwrap();

        let mut out = Vec::new();
        for card in doc.select(&card_sel) {
            let Some(anchor) = card.select(&a_sel).next() else { continue };
            let Some(href) = anchor.value().attr("href") else { continue };
            let url = abs(href);
            let title = text_of(card, &title_sel).unwrap_or_else(|| slug_from_url(&url));
            let cover_url = card
                .select(&img_sel)
                .next()
                .and_then(|i| i.value().attr("src"))
                .map(abs);
            out.push(Series {
                id: 0,
                slug: slug_from_url(&url),
                title,
                url,
                cover_url,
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

    fn parse_series(&self, html: &str) -> Result<Vec<Episode>> {
        if let Some(episodes) = episodes_from_script(html) {
            return Ok(episodes);
        }
        let doc = Html::parse_document(html);
        let row_sel = Selector::parse(EP_ROW).unwrap();
        let a_sel = Selector::parse("a").unwrap();
        let num_sel = Selector::parse("p span").unwrap();
        let date_sel = Selector::parse(".flex-grow-1 > span").unwrap();

        let mut out = Vec::new();
        for row in doc.select(&row_sel) {
            let Some(anchor) = row.select(&a_sel).next() else { continue };
            let Some(href) = anchor.value().attr("href") else { continue };
            let url = abs(href.trim());
            let number = text_of(row, &num_sel)
                .map(|s| digits_in(&s))
                .unwrap_or_else(|| slug_from_url(&url));
            let released_at = text_of(row, &date_sel);
            out.push(Episode {
                id: 0,
                series_id: 0,
                number,
                // No per-episode title on this site — the row repeats the
                // series title, not an episode-specific one.
                title: None,
                url,
                released_at,
                seen: false,
                download_path: None,
                download_status: None,
            });
        }
        Ok(out)
    }

    fn parse_series_detail(&self, html: &str) -> Result<SeriesDetail> {
        let doc = Html::parse_document(html);
        let genres_sel = Selector::parse(".genres a").unwrap();
        let kind_sel = Selector::parse(".meta .anime-type-peli").unwrap();
        let synopsis_sel = Selector::parse(".sinopsis").unwrap();

        let genres = doc
            .select(&genres_sel)
            .map(|a| a.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let kind = doc
            .select(&kind_sel)
            .next()
            .map(|el| el.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty());
        let synopsis = doc
            .select(&synopsis_sel)
            .next()
            .map(|el| el.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty());

        Ok(SeriesDetail { genres, kind, synopsis })
    }

    fn search_url(&self, base_url: &str, query: &str) -> String {
        let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        format!("{}/directorio?q={}", base_url.trim_end_matches('/'), encoded)
    }

    fn parse_search_results(&self, html: &str) -> Result<Vec<FinishedCard>> {
        let doc = Html::parse_document(html);
        // Same `ul.animes` container as the airing/status listing (confirmed
        // live against both a hit and a genuine zero-hit query) — present
        // but empty (no `.anime` article children) for a real zero-hit
        // search, absent entirely only for a page that doesn't look like
        // this site's directory layout at all (wrong/incompatible mirror).
        let container_sel = Selector::parse("ul.animes").unwrap();
        if doc.select(&container_sel).next().is_none() {
            return Err(anyhow::anyhow!(
                "no ul.animes container found; not a recognizable directory/search page"
            ));
        }
        let card_sel = Selector::parse(CARD).unwrap();
        let a_sel = Selector::parse("a").unwrap();
        let title_sel = Selector::parse(".title").unwrap();
        let img_sel = Selector::parse("img").unwrap();

        let mut out = Vec::new();
        for card in doc.select(&card_sel) {
            let Some(anchor) = card.select(&a_sel).next() else { continue };
            let Some(href) = anchor.value().attr("href") else { continue };
            let url = abs(href);
            let title = text_of(card, &title_sel).unwrap_or_else(|| slug_from_url(&url));
            let poster_url = card.select(&img_sel).next().and_then(|i| i.value().attr("src")).map(abs);
            // Search/directory cards carry no type badge at all on this site
            // (unlike the homepage's separate movie rail) — kind is always
            // empty here, same "unwrap_or_default" discipline AnimeYT uses
            // for its own occasionally-missing `.typez`.
            out.push(FinishedCard { title, url, poster_url, kind: String::new(), matched_genre: None });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_episodes_of_a_page_whose_script_has_not_run() {
        let html = r#"<ul class="episodes-list"></ul><script>
            var anime_info = ["3180","dr-stone","Dr. Stone"];
            var episodes = [3,2.5,1];
            var episodes_details = ["Hace 1 dia","Hace 2 dias","Hace 9 dias"];</script>"#;
        let episodes = TioanimeAdapter.parse_series(html).unwrap();
        let got: Vec<_> = episodes.iter().map(|e| (e.number.as_str(), e.url.as_str())).collect();
        assert_eq!(
            got,
            [
                ("3", "https://tioanime.com/ver/dr-stone-3"),
                ("2.5", "https://tioanime.com/ver/dr-stone-2.5"),
                ("1", "https://tioanime.com/ver/dr-stone-1"),
            ]
        );
        assert_eq!(episodes[1].released_at.as_deref(), Some("Hace 2 dias"));
        let none = html.replace("[3,2.5,1]", "[]");
        assert!(TioanimeAdapter.parse_series(&none).unwrap().is_empty());
    }
    #[test]
    fn parse_airing_rejects_unrecognizable_and_accepts_empty_listing() {
        assert!(TioanimeAdapter.parse_airing("<html><body>error</body></html>").is_err());
        assert!(TioanimeAdapter.parse_airing("").is_err());
        let empty = TioanimeAdapter.parse_airing("<html><body><ul class=\"animes\"></ul></body></html>").unwrap();
        assert!(empty.is_empty(), "a recognizable ul.animes with 0 cards must parse to Ok(vec![])");
    }


    #[test]
    fn airing_pages_use_the_p_param() {
        let a = TioanimeAdapter;
        assert_eq!(a.airing_page_url("https://tioanime.com", 1).as_deref(), Some("https://tioanime.com/directorio?status=1&p=1"));
        assert_eq!(a.airing_page_url("https://tioanime.com/", 3).as_deref(), Some("https://tioanime.com/directorio?status=1&p=3"));
        // Always Some — the scan stops on an empty page, not on None.
        assert!(a.airing_page_url("https://tioanime.com", 99).is_some());
    }

    #[test]
    fn airing_url_uses_the_status_filter() {
        let a = TioanimeAdapter;
        assert_eq!(a.airing_url("https://tioanime.com/"), "https://tioanime.com/directorio?status=1");
        assert_eq!(a.airing_url("https://tioanime.com"), "https://tioanime.com/directorio?status=1");
    }

    #[test]
    fn search_url_is_urlencoded_query_string() {
        let a = TioanimeAdapter;
        assert_eq!(a.search_url("https://tioanime.com", "naruto"), "https://tioanime.com/directorio?q=naruto");
        assert_eq!(
            a.search_url("https://tioanime.com/", "Shingeki no Kyojin"),
            "https://tioanime.com/directorio?q=Shingeki+no+Kyojin"
        );
    }

    #[test]
    fn parses_airing_fixture() {
        let html = include_str!("../../tests/fixtures/tioanime_airing.html");
        let out = TioanimeAdapter.parse_airing(html).unwrap();
        assert!(!out.is_empty(), "expected at least one series");
        for s in &out {
            assert!(!s.url.is_empty());
            assert!(s.url.starts_with("https://tioanime.com/anime/"), "url not absolute: {}", s.url);
            assert!(!s.slug.is_empty());
            assert!(!s.title.is_empty());
            assert!(s.is_airing);
            // Confirmed live: this site's listing cards carry no
            // countdown/episode-count signal at all.
            assert_eq!(s.next_episode_at, None);
            assert_eq!(s.site_episode_count, None);
        }
        let first = &out[0];
        assert_eq!(first.slug, "super-no-ura-de-yani-suu-futari");
        assert_eq!(first.title, "Super no Ura de Yani Suu Futari");
        assert!(first.cover_url.as_deref().unwrap().contains("uploads/portadas"));
    }

    #[test]
    fn parses_series_fixture() {
        let html = include_str!("../../tests/fixtures/tioanime_series.html");
        let out = TioanimeAdapter.parse_series(html).unwrap();
        assert!(!out.is_empty(), "expected at least one episode");
        let first = &out[0];
        assert_eq!(first.number, "1");
        assert_eq!(first.title, None, "this site has no per-episode title");
        assert_eq!(first.url, "https://tioanime.com/ver/youjo-senki-ii-1");
        assert_eq!(first.released_at.as_deref(), Some("Hace 2 dias"));
        for e in &out {
            assert!(!e.url.is_empty());
            assert!(!e.number.is_empty());
        }
    }

    /// Series 5006 ("Shingeki no Kyojin"), confirmed live: the site lists a
    /// half-episode as "Episodio 13.5" under its own `/ver/...-13.5` href.
    /// `digits_in` used to reduce that to "13" — the exact number the real
    /// episode 13 already owns — which made the diff treat the half-episode
    /// as already-known, rewrite episode 13's url onto the half-episode's
    /// href, and then clash on `UNIQUE(series_id, url)` on every later scan.
    /// The two must parse to different numbers.
    #[test]
    fn parses_a_fractional_episode_as_its_own_number() {
        let html = r#"<html><body><ul class="episodes-list list-unstyled">
            <li><a href="/ver/shingeki-no-kyojin-13"><div class="flex-grow-1">
                <p>Shingeki no Kyojin <span>Episodio 13</span></p><span>Hace 8 dias</span>
            </div></a></li>
            <li><a href="/ver/shingeki-no-kyojin-13.5"><div class="flex-grow-1">
                <p>Shingeki no Kyojin <span>Episodio 13.5</span></p><span>Hace 2 dias</span>
            </div></a></li>
        </ul></body></html>"#;
        let out = TioanimeAdapter.parse_series(html).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].number, "13");
        assert_eq!(out[1].number, "13.5");
        assert_ne!(out[0].number, out[1].number, "13 and 13.5 must not collapse together");
        assert_eq!(out[1].url, "https://tioanime.com/ver/shingeki-no-kyojin-13.5");
    }

    #[test]
    fn parses_series_detail_fixture() {
        let html = include_str!("../../tests/fixtures/tioanime_series_detail.html");
        let d = TioanimeAdapter.parse_series_detail(html).unwrap();
        assert_eq!(d.genres, vec!["Acción".to_string(), "Fantasía".to_string(), "Militar".to_string()]);
        assert_eq!(d.kind.as_deref(), Some("TV"));
        assert!(d.synopsis.unwrap().contains("Segunda temporada"));
    }

    #[test]
    fn parses_search_hits_fixture() {
        let html = include_str!("../../tests/fixtures/tioanime_search_hits.html");
        let out = TioanimeAdapter.parse_search_results(html).unwrap();
        assert!(!out.is_empty(), "the 'naruto' search fixture must have hits");
        assert!(out.iter().any(|c| c.title == "Naruto"));
        for c in &out {
            assert!(!c.url.is_empty());
            assert!(c.url.starts_with("https://tioanime.com/anime/"));
        }
    }

    #[test]
    fn parses_search_empty_fixture_as_zero_results_not_an_error() {
        let html = include_str!("../../tests/fixtures/tioanime_search_empty.html");
        let out = TioanimeAdapter.parse_search_results(html).unwrap();
        assert!(out.is_empty(), "a genuine zero-hit search must parse to Ok(vec![]), not Err");
    }

    #[test]
    fn parse_search_results_errs_on_unrecognizable_page() {
        let err = TioanimeAdapter.parse_search_results("<html><body>not this site</body></html>");
        assert!(err.is_err(), "a page with no ul.animes at all must be treated as a broken/wrong mirror");
    }

    #[test]
    fn genre_archive_methods_use_the_trait_defaults() {
        // This site has no genre-archive concept distinct from the plain
        // directory filter — confirmed live, no separate finished/ongoing
        // marker at the listing-card level. The adapter deliberately does
        // NOT override these; this test locks that in.
        let a = TioanimeAdapter;
        assert_eq!(a.genre_list_url("https://tioanime.com"), "");
        assert_eq!(a.parse_genre_list("<html></html>").unwrap(), Vec::<(String, String)>::new());
        assert_eq!(a.genre_page_url("https://tioanime.com", "accion", 1), "");
        assert_eq!(a.parse_finished_page("<html></html>").unwrap(), Vec::<FinishedCard>::new());
        assert_eq!(a.parse_pagination_last_page("<html></html>"), 1);
    }
}
