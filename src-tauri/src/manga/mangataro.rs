//! MangaTaro (mangataro.org) as a `MangaSource`.
//!
//! Search is a JSON `POST`; the chapter list needs a short-lived token derived from
//! the time (see `token`), valid against the server's clock; page images are plain
//! URLs on mangataro.yachts. Hits go through `title_match::pick`.
//! The site gives only relative chapter dates ("3 days ago"), so `published_at` is
//! `None`, and no page count, so `pages` is 0.

use anyhow::{anyhow, Result};
use md5::{Digest, Md5};
use reqwest::header::DATE;
use serde::Deserialize;
use serde_json::Value;

use super::http::{Pace, Site};
use super::source::{Candidate, MangaSource, PageList, SourceChapter};
use crate::scraper_engine::is_safe_external_url;

const SITE_BASE: &str = "https://mangataro.org";
const PAGE_LIMIT: usize = 500;
const MAX_CHAPTER_PAGES: usize = 20;

static HTTP: Site = Site::new("MangaTaro");

fn parse_http_date(value: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc2822(value).ok().map(|d| d.timestamp())
}

/// First 16 hex chars of `md5(epoch + "mng_ch_" + UTC yyyyMMddHH)`.
fn token(epoch: i64) -> Option<String> {
    let hour = chrono::DateTime::from_timestamp(epoch, 0)?.format("%Y%m%d%H");
    let digest = Md5::digest(format!("{epoch}mng_ch_{hour}").as_bytes());
    Some(digest.iter().take(8).map(|b| format!("{b:02x}")).collect())
}

fn chapters_url(manga_id: &str, offset: usize, epoch: i64) -> Result<String> {
    let tok = token(epoch).ok_or_else(|| anyhow!("invalid clock value {epoch}"))?;
    Ok(format!(
        "{SITE_BASE}/auth/manga-chapters?manga_id={manga_id}&offset={offset}&limit={PAGE_LIMIT}&order=DESC&_t={tok}&_ts={epoch}"
    ))
}

/// One page of the chapter list, retrying once on 403 with the server's clock.
async fn fetch_chapter_page(manga_id: &str, offset: usize) -> Result<String> {
    let url = chapters_url(manga_id, offset, chrono::Utc::now().timestamp())?;
    let mut reply = HTTP.send(Pace::Background, "chapters", |c| c.get(&url)).await?;
    if reply.status == reqwest::StatusCode::FORBIDDEN {
        let server_time = reply.headers.get(DATE).and_then(|v| v.to_str().ok()).and_then(parse_http_date);
        if let Some(server_time) = server_time {
            let url = chapters_url(manga_id, offset, server_time)?;
            reply = HTTP.send(Pace::Background, "chapters", |c| c.get(&url)).await?;
        }
    }
    HTTP.body(reply, "chapters")
}

pub(crate) fn validate_id(id: &str) -> Result<()> {
    if !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit()) {
        Ok(())
    } else {
        Err(anyhow!("invalid MangaTaro id: {id:?}"))
    }
}

/// The site mixes numbers and strings for ids and chapter numbers.
fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_string()).filter(|s| !s.is_empty()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    results: Vec<SearchResult>,
}

#[derive(Debug, Deserialize)]
struct SearchResult {
    id: Value,
    #[serde(default)]
    title: String,
    #[serde(default)]
    alt_titles: Option<Vec<String>>,
    /// "Manga", "Manhua", "Manhwa"...; novels are never a match.
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

pub(crate) fn parse_search(body: &str) -> Result<Vec<Candidate>> {
    let parsed: SearchResponse =
        serde_json::from_str(body).map_err(|e| anyhow!("invalid MangaTaro search JSON: {e}"))?;
    Ok(parsed
        .results
        .into_iter()
        .filter_map(|r| {
            Some(Candidate {
                id: scalar(&r.id)?,
                title: r.title,
                alt_titles: r.alt_titles.unwrap_or_default(),
                kind: r.kind,
                ..Default::default()
            })
        })
        .collect())
}

#[derive(Debug, Deserialize)]
struct ChaptersResponse {
    #[serde(default)]
    success: Option<bool>,
    #[serde(default)]
    chapters: Vec<RawChapter>,
    #[serde(default)]
    has_more: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct RawChapter {
    id: Value,
    #[serde(default)]
    chapter: Value,
    #[serde(default)]
    language: Option<String>,
    #[serde(default)]
    group_name: Option<String>,
}

pub(crate) struct ChapterPage {
    pub chapters: Vec<SourceChapter>,
    pub has_more: bool,
    /// Entries the site returned, before the language filter.
    pub received: usize,
}

pub(crate) fn parse_chapter_page(body: &str, languages: &[String]) -> Result<ChapterPage> {
    let parsed: ChaptersResponse =
        serde_json::from_str(body).map_err(|e| anyhow!("invalid MangaTaro chapters JSON: {e}"))?;
    if parsed.success == Some(false) {
        return Err(anyhow!("MangaTaro chapters response reported failure"));
    }
    let received = parsed.chapters.len();
    let has_more = parsed.has_more.unwrap_or(received >= PAGE_LIMIT);
    let chapters = parsed
        .chapters
        .into_iter()
        .filter_map(|c| {
            let language = c.language.unwrap_or_default().trim().to_ascii_lowercase();
            if !languages.is_empty() && !languages.iter().any(|l| l.trim().eq_ignore_ascii_case(&language)) {
                return None;
            }
            Some(SourceChapter {
                source_chapter_id: scalar(&c.id)?,
                number: scalar(&c.chapter)?,
                language,
                group_name: c.group_name.map(|g| g.trim().to_string()).filter(|g| !g.is_empty()),
                external_url: None,
                published_at: None,
                pages: 0,
            })
        })
        .collect();
    Ok(ChapterPage { chapters, has_more, received })
}

#[derive(Debug, Deserialize)]
struct ContentResponse {
    #[serde(default)]
    images: Vec<String>,
}

pub(crate) fn parse_pages(body: &str) -> Result<PageList> {
    let parsed: ContentResponse =
        serde_json::from_str(body).map_err(|e| anyhow!("invalid MangaTaro reader JSON: {e}"))?;
    Ok(PageList {
        urls: parsed.images.into_iter().filter(|u| is_safe_external_url(u)).collect(),
    })
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MangaTaroSource;

// MangaTaro page images load without a `Referer`.
impl MangaSource for MangaTaroSource {
    fn id(&self) -> &'static str {
        "mangataro"
    }

    fn language(&self) -> Option<&'static str> {
        Some("en")
    }

    fn validate_id(&self, id: &str) -> Result<()> {
        validate_id(id)
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        let url = format!("{SITE_BASE}/auth/search");
        let payload = serde_json::json!({ "query": query });
        let reply = HTTP.send(Pace::Background, "search", |c| c.post(&url).json(&payload)).await?;
        parse_search(&HTTP.body(reply, "search")?)
    }

    async fn chapters(&self, source_manga_id: &str, languages: &[String]) -> Result<Vec<SourceChapter>> {
        validate_id(source_manga_id)?;
        let mut out = Vec::new();
        let mut offset = 0;
        for _ in 0..MAX_CHAPTER_PAGES {
            let page = parse_chapter_page(&fetch_chapter_page(source_manga_id, offset).await?, languages)?;
            out.extend(page.chapters);
            if !page.has_more || page.received == 0 {
                break;
            }
            offset += page.received;
        }
        // The site is asked newest first; the app lists oldest first.
        out.reverse();
        Ok(out)
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        validate_id(source_chapter_id)?;
        let url = format!("{SITE_BASE}/auth/chapter-content?chapter_id={source_chapter_id}");
        parse_pages(&HTTP.get(Pace::Reader, "pages", &url).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manga::source::Wanted;
    use crate::manga::title_match::pick;

    const SEARCH: &str = r#"{"success":true,"query":"kagurabachi","count":1,"results":[{"id":3520,"title":"Kagurabachi","slug":"kagurabachi","alt_titles":["\u30ab\u30b0\u30e9\u30d0\u30c1"],"type":"Manga","status":"Ongoing"}]}"#;

    const CHAPTERS: &str = r#"{"success":true,"chapters":[
        {"id":"715089","chapter":"142","title":"","date":"3 days ago","group_id":null,"language":"en","group_name":null,"url":"https:\/\/mangataro.org\/read\/kagurabachi\/ch142-715089"},
        {"id":"713135","chapter":"141.5","title":"","date":"1 week ago","group_id":null,"language":"FR","group_name":"Team","url":"x"},
        {"id":"3522","chapter":"1","title":"N/A","date":"2 years ago","group_id":null,"language":"en","group_name":null,"url":"x"}],
        "total":3,"offset":0,"limit":500,"has_more":false}"#;

    const PAGES: &str = r#"{"success":true,"chapter_id":715089,"chapter_type":"media","images":["https:\/\/mangataro.yachts\/storage\/chapters\/4b7f344b110d22cf1867cdc913923e86\/001.webp","http:\/\/127.0.0.1\/x.webp"]}"#;

    #[test]
    fn search_matches_title_or_alias_exactly() {
        let hits = parse_search(SEARCH).unwrap();
        let id = |title: &str| pick(&Wanted { titles: vec![title.into()], ..Default::default() }, &hits).map(|c| c.id.as_str());
        assert_eq!(id("カグラバチ"), Some("3520"));
        assert_eq!(id("Kagura"), None);
    }

    #[test]
    fn chapters_filter_by_language() {
        let page = parse_chapter_page(CHAPTERS, &["en".to_string()]).unwrap();
        let numbers: Vec<&str> = page.chapters.iter().map(|c| c.number.as_str()).collect();
        assert_eq!(numbers, ["142", "1"]);
        assert_eq!((page.received, page.has_more), (3, false));
        assert_eq!(page.chapters[0].source_chapter_id, "715089");

        let fr = parse_chapter_page(CHAPTERS, &["fr".to_string()]).unwrap();
        assert_eq!(fr.chapters[0].number, "141.5");
        assert_eq!(fr.chapters[0].language, "fr");
        assert_eq!(fr.chapters[0].group_name.as_deref(), Some("Team"));
    }

    #[test]
    fn token_matches_the_site_formula() {
        // md5("1800000000mng_ch_2027011508")
        assert_eq!(token(1_800_000_000).unwrap(), "c7f917ad72d0b668");
    }

    #[test]
    fn server_date_header_parses() {
        assert_eq!(parse_http_date("Wed, 09 Dec 2026 21:14:12 GMT"), Some(1_796_850_852));
    }

    #[test]
    fn pages_drop_unsafe_urls() {
        let list = parse_pages(PAGES).unwrap();
        assert_eq!(list.urls.len(), 1);
        assert!(list.urls[0].ends_with("/001.webp"));
    }

    #[test]
    fn ids_are_validated() {
        assert!(validate_id("3520").is_ok());
        assert!(validate_id("3520&x=1").is_err());
    }

    #[test]
    fn no_referer_needed() {
        assert_eq!(MangaTaroSource.image_referer(), None);
    }
}
