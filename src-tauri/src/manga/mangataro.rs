//! MangaTaro (mangataro.org) as a `MangaSource`.
//!
//! Search is a JSON `POST`; the chapter list needs a short-lived token derived from
//! the time (see `token`), valid against the server's clock; page images are plain
//! URLs on mangataro.yachts. A manga is accepted only by exact title match
//! (`title_match::find_exact`) against the AniList titles; similarity is never used.
//! The site gives only relative chapter dates ("3 days ago"), so `published_at` is
//! `None`, and no page count, so `pages` is 0.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use md5::{Digest, Md5};
use reqwest::header::DATE;
use serde::Deserialize;
use serde_json::Value;

use super::http::{is_worth_retrying, read_capped, MAX_BODY_BYTES};
use super::source::{status_error, MAX_CANDIDATES, MangaSource, PageList, SourceChapter, SourceManga};
use super::title_match::find_exact;
use crate::retry::{retry_with_hint, RetryPolicy};
use crate::scraper_engine::is_safe_external_url;

const SITE_BASE: &str = "https://mangataro.org";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MIN_GAP: Duration = Duration::from_millis(500);
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"), " (manga reader)");
const MAX_SEARCH_TITLES: usize = 2;
const PAGE_LIMIT: usize = 500;
const MAX_CHAPTER_PAGES: usize = 20;

static HTTP_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(REQUEST_TIMEOUT)
        .dns_resolver(crate::safe_dns::PublicResolver::shared())
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if !is_safe_external_url(attempt.url().as_str()) {
                attempt.error("unsafe redirect")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .expect("failed to build reqwest client for MangaTaro")
});

/// Next instant a request may start; spaces requests to at most 2 per second.
static NEXT_SLOT: Mutex<Option<Instant>> = Mutex::new(None);

async fn throttle() {
    let wait = {
        let mut next = NEXT_SLOT.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let start = next.map_or(now, |n| n.max(now));
        *next = Some(start + MIN_GAP);
        start.saturating_duration_since(now)
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

/// MangaTaro page images load without a `Referer`.
pub fn image_referer() -> Option<&'static str> {
    None
}

struct Reply {
    status: reqwest::StatusCode,
    /// The server's `Date` header as unix seconds.
    server_time: Option<i64>,
    body: String,
}

/// Send with bounded retries on network errors, 429 and 5xx. Other statuses are
/// returned so the caller can react (403 means a stale token).
async fn send(build: impl Fn() -> reqwest::RequestBuilder, context: &str) -> Result<Reply> {
    let policy = RetryPolicy {
        max_attempts: 3,
        base: Duration::from_secs(1),
        factor: 2.0,
        max_delay: Duration::from_secs(10),
        jitter: 0.2,
    };
    retry_with_hint(
        policy,
        || async {
            throttle().await;
            let resp = build()
                .send()
                .await
                .map_err(|e| anyhow!("MangaTaro request failed ({context}): {e}"))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                return Err(anyhow!("MangaTaro HTTP {status} ({context})"));
            }
            let server_time = resp
                .headers()
                .get(DATE)
                .and_then(|v| v.to_str().ok())
                .and_then(parse_http_date);
            let body = read_capped(resp, MAX_BODY_BYTES).await.map_err(|e| {
                anyhow::Error::new(e).context(format!("failed reading MangaTaro response ({context})"))
            })?;
            Ok(Reply { status, server_time, body })
        },
        is_worth_retrying,
        |_| None,
    )
    .await
}

fn ensure_success(reply: Reply, context: &str) -> Result<String> {
    if reply.status.is_success() {
        Ok(reply.body)
    } else {
        Err(status_error(reply.status, format!("MangaTaro HTTP {} ({context})", reply.status)))
    }
}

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
    let mut reply = send(|| HTTP_CLIENT.get(&url), "chapters").await?;
    if reply.status == reqwest::StatusCode::FORBIDDEN {
        if let Some(server_time) = reply.server_time {
            let url = chapters_url(manga_id, offset, server_time)?;
            reply = send(|| HTTP_CLIENT.get(&url), "chapters").await?;
        }
    }
    ensure_success(reply, "chapters")
}

pub(crate) fn validate_id(id: &str) -> Result<()> {
    if !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit()) {
        Ok(())
    } else {
        Err(anyhow!("invalid MangaTaro id: {id:?}"))
    }
}

fn candidate_titles(titles: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in titles {
        let t = raw.trim();
        if t.is_empty() || out.iter().any(|e| e == t) {
            continue;
        }
        out.push(t.to_string());
        if out.len() >= MAX_SEARCH_TITLES {
            break;
        }
    }
    out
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

/// Search results as (manga, every name the site knows for it).
pub(crate) fn parse_search(body: &str) -> Result<Vec<(SourceManga, Vec<String>)>> {
    let parsed: SearchResponse =
        serde_json::from_str(body).map_err(|e| anyhow!("invalid MangaTaro search JSON: {e}"))?;
    Ok(parsed
        .results
        .into_iter()
        .filter(|r| !r.kind.as_deref().is_some_and(|k| k.to_ascii_lowercase().contains("novel")))
        .filter_map(|r| {
            let id = scalar(&r.id)?;
            let mut names = vec![r.title.clone()];
            names.extend(r.alt_titles.unwrap_or_default());
            Some((SourceManga { source_manga_id: id, title: r.title }, names))
        })
        .collect())
}

/// First result whose title or alias equals one of `wanted` exactly.
pub(crate) fn pick_exact(results: Vec<(SourceManga, Vec<String>)>, wanted: &[String]) -> Option<SourceManga> {
    results
        .into_iter()
        .find(|(_, names)| find_exact(wanted, names).is_some())
        .map(|(manga, _)| manga)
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

impl MangaSource for MangaTaroSource {
    fn id(&self) -> &'static str {
        "mangataro"
    }

    async fn find_by_anilist_id(&self, _anilist_id: i64, titles: &[String]) -> Result<Option<SourceManga>> {
        let url = format!("{SITE_BASE}/auth/search");
        for title in candidate_titles(titles) {
            let payload = serde_json::json!({ "query": title });
            let reply = send(|| HTTP_CLIENT.post(&url).json(&payload), "search").await?;
            let body = ensure_success(reply, "search")?;
            if let Some(found) = pick_exact(parse_search(&body)?, titles) {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceManga>> {
        let url = format!("{SITE_BASE}/auth/search");
        let payload = serde_json::json!({ "query": query.trim() });
        let reply = send(|| HTTP_CLIENT.post(&url).json(&payload), "search").await?;
        let body = ensure_success(reply, "search")?;
        Ok(parse_search(&body)?.into_iter().map(|(manga, _)| manga).take(MAX_CANDIDATES).collect())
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
        let reply = send(|| HTTP_CLIENT.get(&url), "pages").await?;
        parse_pages(&ensure_success(reply, "pages")?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = r#"{"success":true,"query":"kagurabachi","count":1,"results":[{"id":3520,"title":"Kagurabachi","slug":"kagurabachi","alt_titles":["\u30ab\u30b0\u30e9\u30d0\u30c1"],"type":"Manga","status":"Ongoing"}]}"#;

    const CHAPTERS: &str = r#"{"success":true,"chapters":[
        {"id":"715089","chapter":"142","title":"","date":"3 days ago","group_id":null,"language":"en","group_name":null,"url":"https:\/\/mangataro.org\/read\/kagurabachi\/ch142-715089"},
        {"id":"713135","chapter":"141.5","title":"","date":"1 week ago","group_id":null,"language":"FR","group_name":"Team","url":"x"},
        {"id":"3522","chapter":"1","title":"N/A","date":"2 years ago","group_id":null,"language":"en","group_name":null,"url":"x"}],
        "total":3,"offset":0,"limit":500,"has_more":false}"#;

    const PAGES: &str = r#"{"success":true,"chapter_id":715089,"chapter_type":"media","images":["https:\/\/mangataro.yachts\/storage\/chapters\/4b7f344b110d22cf1867cdc913923e86\/001.webp","http:\/\/127.0.0.1\/x.webp"]}"#;

    #[test]
    fn search_matches_title_or_alias_exactly() {
        let wanted = vec!["カグラバチ".to_string()];
        let found = pick_exact(parse_search(SEARCH).unwrap(), &wanted).unwrap();
        assert_eq!(found.source_manga_id, "3520");
        assert_eq!(pick_exact(parse_search(SEARCH).unwrap(), &["Kagura".to_string()]), None);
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
        assert_eq!(image_referer(), None);
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_kagurabachi() {
        let src = MangaTaroSource;
        let found = src
            .find_by_anilist_id(0, &["Kagurabachi".to_string()])
            .await
            .unwrap()
            .expect("Kagurabachi found");
        let chapters = src.chapters(&found.source_manga_id, &["en".to_string()]).await.unwrap();
        println!("{found:?}: {} chapters, first {:?}, last {:?}", chapters.len(), chapters.first(), chapters.last());
        let pages = src.pages(&chapters.last().unwrap().source_chapter_id).await.unwrap();
        println!("last chapter pages: {} first {:?}", pages.urls.len(), pages.urls.first());
        assert!(!chapters.is_empty() && !pages.urls.is_empty());
    }
}
