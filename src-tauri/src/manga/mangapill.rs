//! Mangapill (https://mangapill.com): English, carries manhwa. Server-rendered, no API.
//!
//! Search is `GET /search?q=<q>` (cards linking to `/manga/<id>/<slug>`), the series page lists
//! chapters in `div#chapters` as `/chapters/<id>-<n>/<slug>`, and the reader page carries the
//! images in `img.js-page[data-src]`. The image CDN answers 403 without
//! `Referer: https://mangapill.com/`, see [`MangaSource::image_referer`]. The slug in a URL is only cosmetic
//! (the site redirects to the canonical one) but ids keep it to save that redirect.
//!
//! Hits go through `title_match::pick`; the card's subtitle counts as an alternative name.
//! Rows read `Chapter <n>` or, for series with a fan translation next to the official one,
//! `Group 2 Chapter <n>`: when a number comes from both, the plain row wins. The site gives
//! no dates and no page count.

use std::collections::hash_map::{Entry, HashMap};

use anyhow::{bail, Result};
use scraper::{ElementRef, Html, Selector};

use super::http::{Pace, Site};
use super::kind::canonical_number;
use super::source::{Candidate, MangaSource, PageList, SourceChapter};
use crate::scraper_engine::is_safe_external_url;

const SITE: &str = "https://mangapill.com";
const REFERER: &str = "https://mangapill.com/";

static HTTP: Site = Site::new("Mangapill");

fn valid_part(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 200
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

/// `<digits-and-dashes>/<slug>`: the shape of both series (`2/one-piece`) and chapter
/// (`2-11202000/one-piece-chapter-1202`) ids.
fn valid_id(s: &str, numeric_head: impl Fn(&str) -> bool) -> bool {
    match s.split_once('/') {
        Some((head, slug)) => numeric_head(head) && valid_part(slug),
        None => false,
    }
}

fn valid_series(id: &str) -> bool {
    valid_id(id, |h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_digit()))
}

fn valid_chapter(id: &str) -> bool {
    valid_id(id, |h| {
        h.split_once('-').is_some_and(|(a, b)| {
            [a, b].iter().all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
        })
    })
}

/// Whether `id` is a series id this adapter would accept.
pub(crate) fn validate_series_id(id: &str) -> Result<()> {
    if valid_series(id) { Ok(()) } else { bail!("invalid Mangapill id: {id:?}") }
}

fn text_of(e: ElementRef) -> String {
    e.text().collect::<String>().trim().to_string()
}

/// Every search card, in the site's order.
fn parse_search(html: &str) -> Vec<Candidate> {
    let doc = Html::parse_document(html);
    let link = Selector::parse("a.mb-2[href^=\"/manga/\"]").expect("static selector");
    let title = Selector::parse("div.font-black").expect("static selector");
    let alt = Selector::parse("div.text-secondary").expect("static selector");
    let badges = Selector::parse("div.leading-5").expect("static selector");
    let badge = Selector::parse("div.bg-purple-500").expect("static selector");
    let mut out: Vec<Candidate> = Vec::new();
    for a in doc.select(&link) {
        let id = a.value().attr("href").and_then(|h| h.strip_prefix("/manga/")).unwrap_or("");
        if !valid_series(id) || out.iter().any(|c| c.id == id) {
            continue;
        }
        let name = a.select(&title).next().map(text_of).unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let alt_name = a.select(&alt).next().map(text_of).filter(|t| !t.is_empty());
        let card = a.parent().and_then(ElementRef::wrap);
        let kind = card.and_then(|card| card.select(&badge).next().map(text_of)).map(|k| k.to_lowercase());
        // The badges next to the type are the year and the status.
        let year = card.and_then(|card| {
            card.select(&badges).filter_map(|b| text_of(b).parse().ok()).find(|y| (1900..2100).contains(y))
        });
        out.push(Candidate {
            id: id.to_string(),
            title: name,
            alt_titles: alt_name.into_iter().collect(),
            kind,
            year,
            ..Default::default()
        });
    }
    out
}

/// `(number, group)` from "Chapter 12.5" or "Group 2 Chapter 12".
fn parse_label(label: &str) -> Option<(String, Option<String>)> {
    let label = label.trim();
    let at = label.rfind("Chapter ")?;
    let group = label[..at].trim();
    let n = label[at + "Chapter ".len()..].trim();
    let mut parts = n.splitn(2, '.');
    let whole = parts.next()?;
    let frac_ok = parts.next().is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()));
    if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || !frac_ok {
        return None;
    }
    Some((n.to_string(), (!group.is_empty()).then(|| group.to_string())))
}

/// One chapter per number; the row without a group beats a grouped one.
fn parse_chapters(html: &str) -> Vec<SourceChapter> {
    let doc = Html::parse_document(html);
    let row = Selector::parse("#chapters a[href^=\"/chapters/\"]").expect("static selector");
    let mut out: Vec<SourceChapter> = Vec::new();
    // Where each number is in `out`.
    let mut at: HashMap<String, usize> = HashMap::new();
    for a in doc.select(&row) {
        let id = a.value().attr("href").and_then(|h| h.strip_prefix("/chapters/")).unwrap_or("");
        if !valid_chapter(id) {
            continue;
        }
        let Some((number, group_name)) = parse_label(&text_of(a)) else { continue };
        let chapter = SourceChapter {
            source_chapter_id: id.to_string(),
            number,
            language: "en".to_string(),
            group_name,
            external_url: None,
            published_at: None,
            pages: 0,
        };
        match at.entry(canonical_number(&chapter.number)) {
            Entry::Occupied(held) => {
                let held = &mut out[*held.get()];
                if held.group_name.is_some() && chapter.group_name.is_none() {
                    *held = chapter;
                }
            }
            Entry::Vacant(free) => {
                free.insert(out.len());
                out.push(chapter);
            }
        }
    }
    out
}

fn parse_pages(html: &str) -> Vec<String> {
    let doc = Html::parse_document(html);
    let img = Selector::parse("img.js-page[data-src]").expect("static selector");
    doc.select(&img)
        .filter_map(|i| i.value().attr("data-src"))
        .filter(|u| u.starts_with("https://") && is_safe_external_url(u))
        .map(str::to_string)
        .collect()
}

fn search_url(query: &str) -> String {
    format!("{SITE}/search?q={}", urlencoding::encode(query.trim()))
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Mangapill;

impl MangaSource for Mangapill {
    fn id(&self) -> &'static str {
        "mangapill"
    }

    fn language(&self) -> Option<&'static str> {
        Some("en")
    }

    fn validate_id(&self, id: &str) -> Result<()> {
        validate_series_id(id)
    }

    /// The image CDN answers 403 without this `Referer`.
    fn image_referer(&self) -> Option<&'static str> {
        Some(REFERER)
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        Ok(parse_search(&HTTP.get(Pace::Background, "search", &search_url(query)).await?))
    }

    async fn chapters(
        &self,
        source_manga_id: &str,
        languages: &[String],
    ) -> Result<Vec<SourceChapter>> {
        if !valid_series(source_manga_id) {
            bail!("invalid Mangapill manga id");
        }
        if !languages.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case("en")) {
            return Ok(Vec::new());
        }
        let html = HTTP.get(Pace::Background, "chapters", &format!("{SITE}/manga/{source_manga_id}")).await?;
        Ok(parse_chapters(&html))
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        if !valid_chapter(source_chapter_id) {
            bail!("invalid Mangapill chapter id");
        }
        let html = HTTP.get(Pace::Reader, "pages", &format!("{SITE}/chapters/{source_chapter_id}")).await?;
        Ok(PageList { urls: parse_pages(&html) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manga::source::Wanted;
    use crate::manga::title_match::pick;

    const SEARCH: &str = include_str!("../../tests/fixtures/mangapill_search.html");
    const SERIES: &str = include_str!("../../tests/fixtures/mangapill_series.html");
    const CHAPTER: &str = include_str!("../../tests/fixtures/mangapill_chapter.html");

    #[test]
    fn search_reads_ids_titles_alternatives_and_kind() {
        let found = parse_search(SEARCH);
        let ids: Vec<&str> = found.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            ["2/one-piece", "3258/one-piece-digital-colored-comics", "3259/one-piece-party", "8136/solo-leveling-novel"]
        );
        assert_eq!(found[0].title, "One Piece");
        assert_eq!(found[0].kind.as_deref(), Some("manga"));
        assert_eq!(found[3].alt_titles, ["Solo Leveling Official Light Novel"]);
        assert_eq!(found[3].kind.as_deref(), Some("novel"));
    }

    #[test]
    fn only_an_exact_non_novel_title_is_accepted() {
        let found = parse_search(SEARCH);
        let id = |title: &str| pick(&Wanted { titles: vec![title.into()], ..Default::default() }, &found).map(|c| c.id.as_str());
        assert_eq!(id("One Piece"), Some("2/one-piece"));
        assert_eq!(id("One"), None);
        assert_eq!(id("Solo Leveling Novel"), None, "a novel is never matched");
    }

    #[test]
    fn chapters_prefer_the_plain_row_over_a_group_row() {
        let ch = parse_chapters(SERIES);
        let rows: Vec<(&str, &str, Option<&str>)> = ch
            .iter()
            .map(|c| (c.number.as_str(), c.source_chapter_id.as_str(), c.group_name.as_deref()))
            .collect();
        assert_eq!(
            rows,
            [
                ("1197", "2-11197000/one-piece-chapter-1197", None),
                ("1202", "2-11202000/one-piece-chapter-1202", None),
                ("1201", "2-11201000/one-piece-chapter-1201", None),
                ("1151.5", "2-11151500/one-piece-chapter-1151.5", None),
                ("1", "1-10001000/berserk-chapter-1", None),
                ("386", "1-20386000/berserk-chapter-386", Some("Group 2")),
                ("385", "1-20385000/berserk-chapter-385", Some("Group 2")),
            ]
        );
        assert_eq!(ch[0].language, "en");
        assert_eq!(ch[0].published_at, None);
    }

    #[test]
    fn labels_need_a_plain_number() {
        assert_eq!(parse_label("Chapter 12"), Some(("12".into(), None)));
        assert_eq!(parse_label(" Group 2 Chapter 12.5 "), Some(("12.5".into(), Some("Group 2".into()))));
        assert_eq!(parse_label("Chapter 1.2.3"), None);
        assert_eq!(parse_label("Volume 3"), None);
        assert_eq!(parse_label("Chapter "), None);
    }

    #[test]
    fn pages_are_the_reader_images_in_order() {
        let urls = parse_pages(CHAPTER);
        assert_eq!(urls.len(), 3);
        assert!(urls[0].ends_with("/11202000/01a28889-b6e5-7d6b-8836-04379c308b1f/1.jpeg"));
        assert!(urls[2].ends_with("/3.jpeg"));
        let bad = r#"<img class="js-page" data-src="http://a.com/1.jpg"><img class="js-page" data-src="https://10.0.0.1/2.jpg"><img data-src="https://a.com/cover.jpg">"#;
        assert!(parse_pages(bad).is_empty());
    }

    #[test]
    fn ids_are_checked_and_images_need_the_referer() {
        assert!(valid_series("2/one-piece"));
        assert!(!valid_series("2"));
        assert!(!valid_series("a/one-piece"));
        assert!(!valid_series("2/../x"));
        assert!(valid_chapter("2-11202000/one-piece-chapter-1151.5"));
        assert!(!valid_chapter("2/one-piece"));
        assert!(!valid_chapter("2-1/a/b"));
        assert!(validate_series_id("2/one-piece").is_ok());
        assert_eq!(Mangapill.image_referer(), Some("https://mangapill.com/"));
        assert_eq!(search_url("a b"), "https://mangapill.com/search?q=a%20b");
    }

    #[tokio::test]
    async fn invalid_ids_error_without_request() {
        let s = Mangapill;
        assert!(s.chapters("../x", &[]).await.is_err());
        assert!(s.pages("a/b").await.is_err());
        assert!(s.chapters("2/one-piece", &["es".to_string()]).await.unwrap().is_empty());
    }
}
