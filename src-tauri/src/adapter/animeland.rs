use super::{slug_from_url, text_of, SiteAdapter, SiteInfo, Viewer, REQUEST_GAP};
use crate::models::{Episode, FinishedCard, Series, SeriesDetail};
use anyhow::{anyhow, Result};
use scraper::{ElementRef, Html, Selector};

pub struct AnimelandAdapter;

pub const SITE: SiteInfo = SiteInfo {
    id: "animeland",
    name: "AnimeLand",
    default_base_url: "https://w7.animeland.tv",
    domain: "animeland.tv",
    adapter: &AnimelandAdapter,
    request_gap: REQUEST_GAP,
    viewer: Viewer {
        players: &["#video_frame <", ".video_container"],
        // The second toolbar holds the episode and server pickers.
        switchers: &[".video_container + .tools"],
        ..Viewer::NONE
    },
    downloads: None,
};

// The site was rebuilt in late 2026 (no longer WordPress): plain server-rendered HTML, relative
// links. Fixtures in src-tauri/tests/fixtures (animeland_*.html), captured 2026-12-23.
//
// - Airing listing: the homepage's first list, "Latest Released". Each `figure` links the
//   newest episode (its number is the text of the last link) and, in `cite`, the series.
//   "Upcoming" and "Top Ranking" lists follow, in other sections.
// - Series page `/anime/<slug>`: episodes in `ol li` (`/<slug>-episode-<n>`, `n` with a dash for
//   a decimal), each one repeated for sub and dub; info in the rows of `.anime_info table`.
// - Search `/search?q=`: the same `figure` cards; no hits leaves the `ul` empty.
const BASE: &str = "https://w7.animeland.tv";
const CARD: &str = "main ul li figure";

fn abs(path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        path.to_string()
    } else if let Some(stripped) = path.strip_prefix('/') {
        format!("{BASE}/{stripped}")
    } else {
        format!("{BASE}/{path}")
    }
}

/// Title, series URL and cover of a card.
fn card_info(card: ElementRef) -> Option<(String, String, Option<String>)> {
    let link_sel = Selector::parse("cite a[href^='/anime/']").unwrap();
    let img_sel = Selector::parse("img").unwrap();
    let link = card.select(&link_sel).next()?;
    let url = abs(link.value().attr("href")?);
    let title = link.text().collect::<String>().trim().to_string();
    let title = if title.is_empty() { slug_from_url(&url) } else { title };
    // `src` is a tiny placeholder: the 216 px cover has the same name.
    let cover = card
        .select(&img_sel)
        .next()
        .and_then(|i| i.value().attr("src"))
        .map(|src| abs(&src.replacen("/thumbnail/", "/cover/", 1)));
    Some((title, url, cover))
}

/// The number at the end of an episode URL: `x-episode-13-5` is 13.5.
fn number_in_url(url: &str) -> Option<String> {
    let number = url.rsplit_once("-episode-")?.1.replacen('-', ".", 1);
    number.parse::<f64>().ok().map(|_| number)
}


impl SiteAdapter for AnimelandAdapter {
    fn airing_url(&self, base_url: &str) -> String {
        format!("{}/", base_url.trim_end_matches('/'))
    }

    fn parse_airing(&self, html: &str) -> Result<Vec<Series>> {
        let doc = Html::parse_document(html);
        let list_sel = Selector::parse("main ul").unwrap();
        let card_sel = Selector::parse("li figure").unwrap();
        let episode_sel = Selector::parse("figcaption > a").unwrap();

        let mut out: Vec<Series> = Vec::new();
        for card in doc.select(&list_sel).next().into_iter().flat_map(|list| list.select(&card_sel)) {
            let Some((title, url, cover_url)) = card_info(card) else { continue };
            if out.iter().any(|s| s.url == url) {
                continue;
            }
            out.push(Series {
                id: 0,
                slug: slug_from_url(&url),
                title,
                url,
                cover_url,
                is_airing: true,
                followed: false,
                next_episode_at: None,
                site_episode_count: text_of(card, &episode_sel).and_then(|n| n.parse().ok()),
                next_episode_estimated: false,
            });
        }
        Ok(out)
    }

    fn parse_series(&self, html: &str) -> Result<Vec<Episode>> {
        let doc = Html::parse_document(html);
        let row_sel = Selector::parse("main ol li").unwrap();
        let a_sel = Selector::parse("a").unwrap();
        let time_sel = Selector::parse("time").unwrap();

        let mut out: Vec<Episode> = Vec::new();
        for row in doc.select(&row_sel) {
            let Some(anchor) = row.select(&a_sel).next() else { continue };
            let Some(href) = anchor.value().attr("href") else { continue };
            let url = abs(href);
            // A page that is gone redirects to the homepage, whose "most popular" list has the same
            // shape but links to shows.
            if !url.contains("-episode-") || out.iter().any(|e| e.url == url) {
                continue;
            }
            let number = number_in_url(&url).unwrap_or_else(|| slug_from_url(&url));
            let date = row.select(&time_sel).next().and_then(|t| t.value().attr("datetime"));
            out.push(Episode {
                id: 0,
                series_id: 0,
                number,
                title: None,
                url,
                released_at: date.and_then(|d| d.get(..10)).map(str::to_string),
                seen: false,
                download_path: None,
                download_status: None,
            });
        }
        Ok(out)
    }

    fn parse_series_detail(&self, html: &str) -> Result<SeriesDetail> {
        let doc = Html::parse_document(html);
        let genre_sel = Selector::parse(".anime_info .genres a").unwrap();
        let row_sel = Selector::parse(".anime_info tr").unwrap();
        let label_sel = Selector::parse("th").unwrap();
        let value_sel = Selector::parse("td").unwrap();
        let synopsis_sel = Selector::parse(".anime_info td[colspan] span").unwrap();
        let text = |el: ElementRef| Some(el.text().collect::<String>().trim().to_string()).filter(|t| !t.is_empty());

        let genres = doc.select(&genre_sel).filter_map(text).collect();
        let kind = doc
            .select(&row_sel)
            .find(|row| text_of(*row, &label_sel).is_some_and(|l| l.starts_with("Type")))
            .and_then(|row| row.select(&value_sel).next())
            .and_then(text);
        Ok(SeriesDetail { genres, kind, synopsis: doc.select(&synopsis_sel).next().and_then(text) })
    }

    fn search_url(&self, base_url: &str, query: &str) -> String {
        let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        format!("{}/search?q={}", base_url.trim_end_matches('/'), encoded)
    }

    fn parse_search_results(&self, html: &str) -> Result<Vec<FinishedCard>> {
        let doc = Html::parse_document(html);
        // Every page of the site has the header search box; an empty result only lacks cards.
        let heading_sel = Selector::parse("main h2").unwrap();
        if !doc.select(&heading_sel).any(|h| h.text().collect::<String>().trim_start().starts_with("Search")) {
            return Err(anyhow!("no search heading; not a recognizable animeland page"));
        }
        let card_sel = Selector::parse(CARD).unwrap();
        Ok(doc
            .select(&card_sel)
            .filter_map(card_info)
            .map(|(title, url, poster_url)| FinishedCard { title, url, poster_url, kind: String::new(), matched_genre: None })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn airing_url_is_the_homepage() {
        let a = AnimelandAdapter;
        assert_eq!(a.airing_url("https://w7.animeland.tv/"), "https://w7.animeland.tv/");
        assert_eq!(a.airing_url("https://w7.animeland.tv"), "https://w7.animeland.tv/");
    }

    #[test]
    fn search_url_is_urlencoded_query_string() {
        let a = AnimelandAdapter;
        assert_eq!(a.search_url("https://w7.animeland.tv", "naruto"), "https://w7.animeland.tv/search?q=naruto");
        assert_eq!(
            a.search_url("https://w7.animeland.tv/", "Shingeki no Kyojin"),
            "https://w7.animeland.tv/search?q=Shingeki+no+Kyojin"
        );
    }

    #[test]
    fn parses_airing_fixture() {
        let out = AnimelandAdapter.parse_airing(include_str!("../../tests/fixtures/animeland_airing.html")).unwrap();
        assert_eq!(out.len(), 3);
        let second = &out[1];
        assert_eq!(second.slug, "i-m-dating-a-dark-summoner");
        assert_eq!(second.title, "I'm Dating a Dark Summoner");
        assert_eq!(second.url, "https://w7.animeland.tv/anime/i-m-dating-a-dark-summoner");
        assert_eq!(second.cover_url.as_deref(), Some("https://w7.animeland.tv/cover/i-m-dating-a-dark-summoner.webp"));
        assert_eq!(second.site_episode_count, Some(11));
    }

    #[test]
    fn parses_series_fixture_once_per_episode() {
        let html = include_str!("../../tests/fixtures/animeland_series.html");
        let out = AnimelandAdapter.parse_series(html).unwrap();
        let numbers: Vec<_> = out.iter().map(|e| e.number.as_str()).collect();
        assert_eq!(numbers, ["1", "2"]);
        assert_eq!(out[1].url, "https://w7.animeland.tv/spy-x-family-episode-2");
        assert_eq!(out[1].released_at.as_deref(), Some("2022-04-14"));
        let detail = AnimelandAdapter.parse_series_detail(html).unwrap();
        assert_eq!(detail.genres, ["Action", "Comedy", "Shounen"]);
        assert_eq!(detail.kind.as_deref(), Some("TV Series"));
        assert_eq!(detail.synopsis.as_deref(), Some("A spy, an assassin and a telepath pose as a family."));
    }

    #[test]
    fn the_homepage_a_missing_show_redirects_to_has_no_episodes() {
        let html = r#"<main><ol>
            <li><a href="/anime/one-piece" title="One Piece">One Piece<span>1180</span></a></li>
            <li><a href="/anime/spy-x-family" title="Spy x Family">Spy x Family<span>12</span></a></li>
        </ol></main>"#;
        assert!(AnimelandAdapter.parse_series(html).unwrap().is_empty());
    }

    #[test]
    fn a_fractional_episode_keeps_its_decimal() {
        assert_eq!(number_in_url("https://w7.animeland.tv/show-episode-13-5").as_deref(), Some("13.5"));
        assert_eq!(number_in_url("https://w7.animeland.tv/show-episode-13").as_deref(), Some("13"));
        assert_eq!(number_in_url("https://w7.animeland.tv/show-episode-final"), None);
    }

    #[test]
    fn parses_search_hits_and_an_empty_search() {
        let hits = include_str!("../../tests/fixtures/animeland_search_hits.html");
        let out = AnimelandAdapter.parse_search_results(hits).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].title, "Loving One Piece");
        assert_eq!(out[0].url, "https://w7.animeland.tv/anime/loving-one-piece");
        let empty = include_str!("../../tests/fixtures/animeland_search_empty.html");
        assert!(AnimelandAdapter.parse_search_results(empty).unwrap().is_empty());
        assert!(AnimelandAdapter.parse_search_results("<html><body>not this site</body></html>").is_err());
    }

    #[test]
    fn genre_archive_methods_use_the_trait_defaults() {
        let a = AnimelandAdapter;
        assert_eq!(a.genre_list_url("https://w7.animeland.tv"), "");
        assert_eq!(a.parse_genre_list("<html></html>").unwrap(), Vec::<(String, String)>::new());
        assert_eq!(a.genre_page_url("https://w7.animeland.tv", "action", 1), "");
        assert_eq!(a.parse_finished_page("<html></html>").unwrap(), Vec::<FinishedCard>::new());
        assert_eq!(a.parse_pagination_last_page("<html></html>"), 1);
    }
}
