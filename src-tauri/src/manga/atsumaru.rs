//! Atsumaru (atsu.moe) as a `MangaSource`: plain JSON, no auth, English chapters.
//!
//! Search is the site's Typesense endpoint, chapters come from `/api/manga/allChapters`
//! and page images from `/api/read/chapter`. A manga is accepted only by exact title
//! match (`title_match::find_exact`) against the AniList titles; similarity is never used.
//!
//! The `MangaSource::pages` trait method only receives a chapter id, but the reader
//! endpoint also needs the manga id, so `source_chapter_id` is `"<mangaId>~<chapterId>"`. `~` is outside the id alphabet
//! and legal in a file name (the page cache uses the chapter id as a directory).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use serde::Deserialize;

use super::http::{read_capped, BodyError, MAX_BODY_BYTES};
use super::source::{status_error, MAX_CANDIDATES, MangaSource, PageList, SourceChapter, SourceManga};
use super::title_match::find_exact;
use crate::retry::{retry_with_hint, RetryPolicy};
use crate::scraper_engine::is_safe_external_url;

const SITE_BASE: &str = "https://atsu.moe";
const CDN_BASE: &str = "https://cdn.atsu.moe";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MIN_GAP: Duration = Duration::from_millis(500);
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"), " (manga reader)");
const MAX_SEARCH_TITLES: usize = 2;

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
        .expect("failed to build reqwest client for Atsumaru")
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

/// Atsumaru page images are served from the CDN without a `Referer` check.
pub fn image_referer() -> Option<&'static str> {
    None
}

async fn get_text(url: &str, context: &str) -> Result<String> {
    enum FetchError {
        Retry(String),
        Fatal(anyhow::Error),
    }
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
            let resp = HTTP_CLIENT
                .get(url)
                .send()
                .await
                .map_err(|e| FetchError::Retry(format!("Atsumaru request failed ({context}): {e}")))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                return Err(FetchError::Retry(format!("Atsumaru HTTP {status} ({context})")));
            }
            if !status.is_success() {
                return Err(FetchError::Fatal(status_error(status, format!("Atsumaru HTTP {status} ({context})"))));
            }
            read_capped(resp, MAX_BODY_BYTES).await.map_err(|e| match e {
                BodyError::Read(_) => FetchError::Retry(format!("failed reading Atsumaru response ({context}): {e}")),
                BodyError::TooLarge(_) => FetchError::Fatal(anyhow!("Atsumaru {e} ({context})")),
            })
        },
        |e| matches!(e, FetchError::Retry(_)),
        |_| None,
    )
    .await
    .map_err(|e| match e {
        FetchError::Retry(msg) => anyhow!(msg),
        FetchError::Fatal(err) => err,
    })
}

pub(crate) fn validate_id(id: &str) -> Result<()> {
    if !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        Ok(())
    } else {
        Err(anyhow!("invalid Atsumaru id: {id:?}"))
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

fn search_url(title: &str) -> String {
    format!(
        "{SITE_BASE}/collections/manga/documents/search?q={}&query_by=title,englishTitle,otherNames&limit=5",
        urlencoding::encode(title)
    )
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    hits: Vec<Hit>,
}

#[derive(Debug, Deserialize)]
struct Hit {
    document: Document,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    english_title: Option<String>,
    #[serde(default)]
    other_names: Vec<String>,
    /// "Comic" or "Novel"; novels share titles with their comic adaptations.
    #[serde(default)]
    medium: Option<String>,
    #[serde(default)]
    chapter_count: Option<i64>,
}

/// Comic search hits as (manga, every name the site knows for it), most chapters first
/// so that two entries with the same exact title resolve the same way every time.
pub(crate) fn parse_search(body: &str) -> Result<Vec<(SourceManga, Vec<String>)>> {
    let parsed: SearchResponse =
        serde_json::from_str(body).map_err(|e| anyhow!("invalid Atsumaru search JSON: {e}"))?;
    let mut docs: Vec<Document> = parsed
        .hits
        .into_iter()
        .map(|h| h.document)
        .filter(|d| !d.medium.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("novel")))
        .collect();
    docs.sort_by(|a, b| b.chapter_count.cmp(&a.chapter_count).then(a.id.cmp(&b.id)));
    Ok(docs
        .into_iter()
        .map(|d| {
            let mut names = vec![d.title.clone()];
            names.extend(d.english_title);
            names.extend(d.other_names);
            (SourceManga { source_manga_id: d.id, title: d.title }, names)
        })
        .collect())
}

/// First hit whose title or alias equals one of `wanted` exactly.
pub(crate) fn pick_exact(hits: Vec<(SourceManga, Vec<String>)>, wanted: &[String]) -> Option<SourceManga> {
    hits.into_iter()
        .find(|(_, names)| find_exact(wanted, names).is_some())
        .map(|(manga, _)| manga)
}

#[derive(Debug, Deserialize)]
struct ChaptersResponse {
    #[serde(default)]
    chapters: Vec<RawChapter>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawChapter {
    id: String,
    #[serde(default)]
    number: Option<serde_json::Number>,
    #[serde(default)]
    created_at: Option<i64>,
    #[serde(default)]
    page_count: Option<i64>,
    #[serde(default)]
    scanlation_manga_id: Option<String>,
}

fn number_string(n: &serde_json::Number) -> String {
    match n.as_f64() {
        Some(f) if f.fract() == 0.0 && f.abs() < 1e9 => format!("{}", f as i64),
        Some(f) => format!("{f}"),
        None => n.to_string(),
    }
}

/// The site lists one entry per scanlation source, so a number can repeat. Keep the
/// source with the most chapters as primary and use others only for numbers it lacks.
pub(crate) fn parse_chapters(body: &str, source_manga_id: &str, languages: &[String]) -> Result<Vec<SourceChapter>> {
    let parsed: ChaptersResponse =
        serde_json::from_str(body).map_err(|e| anyhow!("invalid Atsumaru chapters JSON: {e}"))?;
    // Chapters are English; an explicit language filter without "en" matches nothing.
    if !languages.is_empty() && !languages.iter().any(|l| l.trim().eq_ignore_ascii_case("en")) {
        return Ok(Vec::new());
    }
    let mut per_source: HashMap<&str, usize> = HashMap::new();
    for c in &parsed.chapters {
        *per_source.entry(c.scanlation_manga_id.as_deref().unwrap_or("")).or_default() += 1;
    }
    let mut ranked: Vec<(&str, usize)> = per_source.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let rank = |c: &RawChapter| {
        let s = c.scanlation_manga_id.as_deref().unwrap_or("");
        ranked.iter().position(|(id, _)| *id == s).unwrap_or(usize::MAX)
    };

    let mut best: Vec<(String, f64, usize, &RawChapter)> = Vec::new();
    for c in &parsed.chapters {
        let Some(n) = c.number.as_ref() else { continue };
        let key = number_string(n);
        let value = n.as_f64().unwrap_or(0.0);
        let r = rank(c);
        match best.iter_mut().find(|(k, ..)| *k == key) {
            Some(slot) => {
                if r < slot.2 {
                    *slot = (key, value, r, c);
                }
            }
            None => best.push((key, value, r, c)),
        }
    }
    best.sort_by(|a, b| a.1.total_cmp(&b.1));
    Ok(best
        .into_iter()
        .map(|(number, _, _, c)| SourceChapter {
            source_chapter_id: format!("{source_manga_id}~{}", c.id),
            number,
            language: "en".to_string(),
            group_name: None,
            external_url: None,
            published_at: c.created_at.map(|ms| ms / 1000),
            pages: c.page_count.unwrap_or(0).max(0),
        })
        .collect())
}

#[derive(Debug, Deserialize)]
struct ReadResponse {
    #[serde(rename = "readChapter")]
    read_chapter: ReadChapter,
}

#[derive(Debug, Deserialize)]
struct ReadChapter {
    #[serde(default)]
    pages: Vec<ReadPage>,
}

#[derive(Debug, Deserialize)]
struct ReadPage {
    image: String,
}

pub(crate) fn parse_pages(body: &str) -> Result<PageList> {
    let parsed: ReadResponse =
        serde_json::from_str(body).map_err(|e| anyhow!("invalid Atsumaru reader JSON: {e}"))?;
    let urls = parsed
        .read_chapter
        .pages
        .into_iter()
        .map(|p| {
            if p.image.starts_with("http") {
                p.image
            } else {
                format!("{CDN_BASE}{}", p.image)
            }
        })
        .filter(|u| is_safe_external_url(u))
        .collect();
    Ok(PageList { urls })
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AtsumaruSource;

impl MangaSource for AtsumaruSource {
    fn id(&self) -> &'static str {
        "atsumaru"
    }

    async fn find_by_anilist_id(&self, _anilist_id: i64, titles: &[String]) -> Result<Option<SourceManga>> {
        for title in candidate_titles(titles) {
            let body = get_text(&search_url(&title), "search").await?;
            if let Some(found) = pick_exact(parse_search(&body)?, titles) {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceManga>> {
        let body = get_text(&search_url(query.trim()), "search").await?;
        Ok(parse_search(&body)?.into_iter().map(|(manga, _)| manga).take(MAX_CANDIDATES).collect())
    }

    async fn chapters(&self, source_manga_id: &str, languages: &[String]) -> Result<Vec<SourceChapter>> {
        validate_id(source_manga_id)?;
        let url = format!("{SITE_BASE}/api/manga/allChapters?mangaId={source_manga_id}");
        let body = get_text(&url, "chapters").await?;
        parse_chapters(&body, source_manga_id, languages)
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        let (manga_id, chapter_id) = source_chapter_id
            .split_once('~')
            .ok_or_else(|| anyhow!("Atsumaru chapter id must be <mangaId>~<chapterId>"))?;
        validate_id(manga_id)?;
        validate_id(chapter_id)?;
        let url = format!("{SITE_BASE}/api/read/chapter?mangaId={manga_id}&chapterId={chapter_id}");
        parse_pages(&get_text(&url, "pages").await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = r#"{"facet_counts":[],"found":2,"hits":[
        {"document":{"chapterCount":146,"id":"Q5Mqy","otherNames":["kagurabachi","Kagura Bowl","カグラバチ"],"title":"Kagurabachi"}},
        {"document":{"chapterCount":3,"id":"zzzzz","englishTitle":"Kagurabachi Side Story","otherNames":[],"title":"Other"}},
        {"document":{"chapterCount":1648,"id":"novel","medium":"Novel","otherNames":[],"title":"Kagurabachi"}}]}"#;

    const CHAPTERS: &str = r#"{"chapters":[
        {"id":"c140b","scanlationMangaId":"B","title":"Chapter 140","number":140,"createdAt":1795262592838,"index":1,"pageCount":15,"progress":null},
        {"id":"c140a","scanlationMangaId":"A","title":"Chapter 140","number":140,"createdAt":1795262592838,"index":1,"pageCount":15,"progress":null},
        {"id":"c139a","scanlationMangaId":"A","title":"Chapter 139","number":139,"createdAt":1794655395830,"index":0,"pageCount":14,"progress":null},
        {"id":"c139b","scanlationMangaId":"B","title":"Chapter 139.5","number":139.5,"createdAt":1794655395830,"index":0,"pageCount":4,"progress":null},
        {"id":"c137a","scanlationMangaId":"A","title":"Chapter 137","number":137,"createdAt":1793000000000,"index":0,"pageCount":14,"progress":null},
        {"id":"c136a","scanlationMangaId":"A","title":"Chapter 136","number":136,"createdAt":1792000000000,"index":0,"pageCount":14,"progress":null},
        {"id":"c138b","scanlationMangaId":"B","title":"Chapter 138","number":138,"createdAt":1794000000000,"index":0,"pageCount":14,"progress":null}]}"#;

    const READ: &str = r#"{"readChapter":{"id":"SUAEEg","number":140,"pages":[
        {"id":"SUAEEg-0","image":"/static/pages/SUAEEg/8b3eb28a32fc17a6.avif","number":0},
        {"id":"SUAEEg-1","image":"/static/pages/SUAEEg/d79573232c89ed1b.avif","number":1}]}}"#;

    #[test]
    fn search_matches_title_or_alias_exactly() {
        let hits = parse_search(SEARCH).unwrap();
        let wanted = vec!["カグラバチ".to_string()];
        assert_eq!(pick_exact(hits, &wanted).unwrap().source_manga_id, "Q5Mqy");
        let hits = parse_search(SEARCH).unwrap();
        assert_eq!(pick_exact(hits, &["Kagurabachi Side".to_string()]), None);
        let hits = parse_search(SEARCH).unwrap();
        let side = pick_exact(hits, &["kagurabachi side story".to_string()]).unwrap();
        assert_eq!(side.source_manga_id, "zzzzz");
    }

    #[test]
    fn chapters_prefer_biggest_source_and_keep_fractions() {
        let en = vec!["en".to_string()];
        let out = parse_chapters(CHAPTERS, "Q5Mqy", &en).unwrap();
        let numbers: Vec<&str> = out.iter().map(|c| c.number.as_str()).collect();
        assert_eq!(numbers, ["136", "137", "138", "139", "139.5", "140"]);
        assert_eq!(out[5].source_chapter_id, "Q5Mqy~c140a");
        assert_eq!(out[5].published_at, Some(1795262592));
        assert_eq!(out[5].pages, 15);
        assert_eq!(out[5].language, "en");
        assert!(out[5].group_name.is_none() && out[5].external_url.is_none());
    }

    #[test]
    fn chapters_respect_language_filter() {
        let es = vec!["es".to_string()];
        assert!(parse_chapters(CHAPTERS, "Q5Mqy", &es).unwrap().is_empty());
        assert_eq!(parse_chapters(CHAPTERS, "Q5Mqy", &[]).unwrap().len(), 6);
    }

    #[test]
    fn pages_resolve_against_cdn() {
        let list = parse_pages(READ).unwrap();
        assert_eq!(list.urls[0], "https://cdn.atsu.moe/static/pages/SUAEEg/8b3eb28a32fc17a6.avif");
        assert_eq!(list.urls.len(), 2);
    }

    #[test]
    fn ids_are_validated() {
        assert!(validate_id("Q5Mqy").is_ok());
        assert!(validate_id("a/b").is_err());
        assert!(validate_id("").is_err());
    }

    #[test]
    fn no_referer_needed() {
        assert_eq!(image_referer(), None);
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_kagurabachi() {
        let src = AtsumaruSource;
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
