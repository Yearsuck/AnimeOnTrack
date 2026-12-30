//! MangaKatana (https://mangakatana.com): English, carries manhwa and manhua. Server-rendered.
//!
//! Search is `GET /?search=<q>&search_by=book_name` (hits in `#book_list`; a single hit
//! redirects to its page, no hit is an empty body), the series page `/manga/<slug>.<id>` has the
//! other names and the chapter table, and the chapter page keeps its image list in a script
//! array. Image URLs carry a token that expires; the image host needs no `Referer`.

use anyhow::{anyhow, bail, Result};
use scraper::{ElementRef, Html, Selector};

use super::http::{Pace, Site};
use super::kind::canonical_number;
use super::source::{Candidate, MangaSource, PageList, SourceChapter};
use crate::scraper_engine::is_safe_external_url;

const SITE: &str = "https://mangakatana.com";
const SERIES_PREFIX: &str = "https://mangakatana.com/manga/";

static HTTP: Site = Site::new("MangaKatana");

fn valid_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// `<slug>.<number>`: `solo-leveling.21708`.
fn valid_series(id: &str) -> bool {
    valid_part(id)
        && id.rsplit_once('.').is_some_and(|(slug, n)| {
            !slug.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
        })
}

/// `<series id>/c<number>`: `solo-leveling.21708/c200`.
fn valid_chapter(id: &str) -> bool {
    id.split_once('/').is_some_and(|(series, chapter)| {
        valid_series(series) && valid_part(chapter) && chapter.starts_with(['c', 'v']) && !chapter.contains("..")
    })
}

/// Whether `id` is a series id this adapter would accept.
pub(crate) fn validate_series_id(id: &str) -> Result<()> {
    if valid_series(id) { Ok(()) } else { bail!("invalid MangaKatana id: {id:?}") }
}

fn text_of(e: ElementRef) -> String {
    e.text().collect::<String>().trim().to_string()
}

/// The site has no type field, only genres named after it.
fn kind_of(genres: impl Iterator<Item = String>) -> Option<String> {
    genres.into_iter().find(|g| matches!(g.as_str(), "Manhwa" | "Manhua"))
}

fn parse_search(html: &str) -> Vec<Candidate> {
    if html.trim().is_empty() {
        return Vec::new();
    }
    let doc = Html::parse_document(html);
    let item = Selector::parse("#book_list .item").expect("static selector");
    let link = Selector::parse("h3.title > a[href]").expect("static selector");
    let genre = Selector::parse(".genres a").expect("static selector");
    let mut out: Vec<Candidate> = Vec::new();
    for card in doc.select(&item) {
        let Some(a) = card.select(&link).next() else { continue };
        let id = a.value().attr("href").and_then(|h| h.strip_prefix(SERIES_PREFIX)).unwrap_or("");
        let title = text_of(a);
        if !valid_series(id) || title.is_empty() || out.iter().any(|c| c.id == id) {
            continue;
        }
        let kind = kind_of(card.select(&genre).map(text_of));
        out.push(Candidate { id: id.to_string(), title, kind, ..Default::default() });
    }
    if out.is_empty() {
        out.extend(parse_series(html));
    }
    out
}

/// Names and type from a series page.
fn parse_series(html: &str) -> Option<Candidate> {
    let doc = Html::parse_document(html);
    let canonical = Selector::parse("link[rel=canonical]").expect("static selector");
    let heading = Selector::parse("h1.heading").expect("static selector");
    let alt = Selector::parse(".alt_name").expect("static selector");
    let genre = Selector::parse(".info .genres a").expect("static selector");
    let id = doc.select(&canonical).next()?.value().attr("href")?.strip_prefix(SERIES_PREFIX)?;
    let title = doc.select(&heading).next().map(text_of).filter(|t| !t.is_empty())?;
    valid_series(id).then(|| Candidate {
        id: id.to_string(),
        title,
        alt_titles: doc
            .select(&alt)
            .next()
            .map(text_of)
            .unwrap_or_default()
            .split(';')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect(),
        kind: kind_of(doc.select(&genre).map(text_of)),
        ..Default::default()
    })
}

/// "12.5" out of "Vol.3 Chapter 12.5: The end".
fn label_number(label: &str) -> Option<String> {
    let rest = &label[label.find("Chapter ")? + "Chapter ".len()..];
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
    let number = rest[..end].trim_end_matches('.');
    (number.parse::<f64>().is_ok()).then(|| number.to_string())
}

/// One chapter per number, newest first as the site lists them.
fn parse_chapters(html: &str, series: &str) -> Vec<SourceChapter> {
    let doc = Html::parse_document(html);
    let row = Selector::parse(".chapters tr").expect("static selector");
    let link = Selector::parse(".chapter a[href]").expect("static selector");
    let time = Selector::parse(".update_time").expect("static selector");
    let prefix = format!("{SERIES_PREFIX}{series}/");
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<SourceChapter> = Vec::new();
    for tr in doc.select(&row) {
        let Some(a) = tr.select(&link).next() else { continue };
        let slug = a.value().attr("href").and_then(|h| h.strip_prefix(&prefix)).unwrap_or("");
        let id = format!("{series}/{slug}");
        let Some(number) = label_number(&text_of(a)).filter(|_| valid_chapter(&id)) else { continue };
        if !seen.insert(canonical_number(&number)) {
            continue;
        }
        let published_at = tr
            .select(&time)
            .next()
            .and_then(|t| chrono::NaiveDate::parse_from_str(&text_of(t), "%b-%d-%Y").ok())
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .map(|d| d.and_utc().timestamp());
        out.push(SourceChapter {
            source_chapter_id: id,
            number,
            language: "en".to_string(),
            group_name: None,
            external_url: None,
            published_at,
            pages: 0,
        });
    }
    out
}

/// The longest array of image URLs assigned in a script: the page also has a one-image decoy,
/// and the names change.
fn parse_pages(html: &str) -> Vec<String> {
    let mut best: Vec<String> = Vec::new();
    for part in html.split("=['https://").skip(1) {
        let Some(end) = part.find("];") else { continue };
        let urls: Vec<String> = format!("'https://{}", &part[..end])
            .split(',')
            .map(|u| u.trim().trim_matches('\'').to_string())
            .filter(|u| u.starts_with("https://") && is_safe_external_url(u))
            .collect();
        if urls.len() > best.len() {
            best = urls;
        }
    }
    best
}

fn search_url(query: &str) -> String {
    format!("{SITE}/?search={}&search_by=book_name", urlencoding::encode(query.trim()))
}

#[derive(Debug, Default, Clone, Copy)]
pub struct MangaKatana;

impl MangaSource for MangaKatana {
    fn id(&self) -> &'static str {
        "mangakatana"
    }

    fn language(&self) -> Option<&'static str> {
        Some("en")
    }

    fn validate_id(&self, id: &str) -> Result<()> {
        validate_series_id(id)
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        Ok(parse_search(&HTTP.get(Pace::Background, "search", &search_url(query)).await?))
    }

    async fn describe(&self, source_manga_id: &str) -> Result<Option<Candidate>> {
        validate_series_id(source_manga_id)?;
        let html = HTTP.get(Pace::Background, "series", &format!("{SERIES_PREFIX}{source_manga_id}")).await?;
        Ok(parse_series(&html))
    }

    async fn chapters(&self, source_manga_id: &str, languages: &[String]) -> Result<Vec<SourceChapter>> {
        validate_series_id(source_manga_id)?;
        if !languages.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case("en")) {
            return Ok(Vec::new());
        }
        let html = HTTP.get(Pace::Background, "chapters", &format!("{SERIES_PREFIX}{source_manga_id}")).await?;
        Ok(parse_chapters(&html, source_manga_id))
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        if !valid_chapter(source_chapter_id) {
            bail!("invalid MangaKatana chapter id");
        }
        let html = HTTP.get(Pace::Reader, "pages", &format!("{SERIES_PREFIX}{source_chapter_id}")).await?;
        let urls = parse_pages(&html);
        if urls.is_empty() {
            return Err(anyhow!("MangaKatana page has no image list"));
        }
        Ok(PageList { urls })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = r#"<div id="book_list">
        <div class="item"><h3 class="title"><a href="https://mangakatana.com/manga/solo-leveling.21708" target="_blank">Solo Leveling</a><span> - Update chapter 200</span></h3>
        <div class="genres"><a href="/genre/action">Action</a><a href="/genre/manhwa">Manhwa</a></div></div>
        <div class="item"><h3 class="title"><a href="https://mangakatana.com/manga/solo-leveling-ragnarok.27366">Solo Leveling: Ragnarok</a></h3></div>
        </div><div class="item"><h3 class="title"><a href="https://mangakatana.com/manga/blue-lock.22750">Blue Lock</a></h3></div>"#;

    const SERIES: &str = r#"<head><link rel="canonical" href="https://mangakatana.com/manga/solo-leveling.21708" /></head>
        <div class="info"><h1 class="heading">Solo Leveling</h1><div class="alt_name">나 혼자만 레벨업 ; Only I Level Up</div>
        <div class="genres"><a>Webtoon</a><a>Manhwa</a></div></div>
        <div class="chapters"><table><tbody>
        <tr><td><div class="chapter"><a href="https://mangakatana.com/manga/solo-leveling.21708/c200">Chapter 200: Side Story 21 [END]</a></div></td><td><div class="update_time">May-31-2023</div></td></tr>
        <tr><td><div class="chapter"><a href="https://mangakatana.com/manga/solo-leveling.21708/c10.5">Vol.2 Chapter 10.5</a></div></td><td><div class="update_time">2 days ago</div></td></tr>
        <tr><td><div class="chapter"><a href="https://mangakatana.com/manga/solo-leveling.21708/c10.50">Chapter 10.50</a></div></td><td></td></tr>
        <tr><td><div class="chapter"><a href="https://mangakatana.com/manga/other.1/c3">Chapter 3</a></div></td><td></td></tr>
        <tr><td><div class="chapter"><a href="https://mangakatana.com/manga/solo-leveling.21708/notice">Notice</a></div></td><td></td></tr>
        </tbody></table></div>"#;

    #[test]
    fn search_reads_only_the_result_list() {
        let found = parse_search(SEARCH);
        let ids: Vec<&str> = found.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["solo-leveling.21708", "solo-leveling-ragnarok.27366"]);
        assert_eq!((found[0].title.as_str(), found[0].kind.as_deref()), ("Solo Leveling", Some("Manhwa")));
        assert_eq!(found[1].kind, None);
        assert!(parse_search("").is_empty());
    }

    #[test]
    fn a_single_hit_lands_on_its_page() {
        let found = parse_search(SERIES);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "solo-leveling.21708");
        assert_eq!(found[0].alt_titles, ["나 혼자만 레벨업", "Only I Level Up"]);
        assert_eq!(found[0].kind.as_deref(), Some("Manhwa"));
    }

    #[test]
    fn chapters_are_one_per_number_of_this_series() {
        let ch = parse_chapters(SERIES, "solo-leveling.21708");
        let rows: Vec<(&str, &str)> = ch.iter().map(|c| (c.number.as_str(), c.source_chapter_id.as_str())).collect();
        assert_eq!(rows, [("200", "solo-leveling.21708/c200"), ("10.5", "solo-leveling.21708/c10.5")]);
        assert_eq!(ch[0].published_at, Some(1_685_491_200));
        assert_eq!(ch[1].published_at, None);
    }

    #[test]
    fn pages_are_the_long_array_not_the_decoy() {
        let html = "var ytaw=['https://i1.mangakatana.com/token/a/0.jpg',];\n var thzq=['https://i1.mangakatana.com/token/a/0.jpg','https://i1.mangakatana.com/token/b%3A/1.jpg',];function k(){}";
        assert_eq!(
            parse_pages(html),
            ["https://i1.mangakatana.com/token/a/0.jpg", "https://i1.mangakatana.com/token/b%3A/1.jpg"]
        );
        assert!(parse_pages("var a=['https://10.0.0.1/0.jpg',];").is_empty());
        assert!(parse_pages("<html></html>").is_empty());
    }

    #[test]
    fn ids_are_checked() {
        assert!(valid_series("solo-leveling.21708"));
        assert!(!valid_series("solo-leveling") && !valid_series("../x.1") && !valid_series(".1"));
        assert!(valid_chapter("solo-leveling.21708/c10.5"));
        assert!(!valid_chapter("solo-leveling.21708/../x") && !valid_chapter("solo-leveling.21708"));
    }
}
