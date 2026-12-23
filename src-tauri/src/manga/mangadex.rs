use std::collections::{BTreeMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use reqwest::header::RETRY_AFTER;
use serde::{Deserialize, Serialize};

use super::http::{read_capped, MAX_BODY_BYTES};
use super::source::{find_by_title, status_error, Candidate, MangaSource, PageList, SourceChapter, SourceManga, Wanted, MAX_CANDIDATES};
use crate::retry::{retry_with_hint, RetryPolicy};
use crate::scraper_engine::is_safe_external_url;

const API_BASE: &str = "https://api.mangadex.org";
const REPORT_URL: &str = "https://api.mangadex.network/report";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"));

const OVERALL_LIMIT: usize = 5;
const OVERALL_WINDOW: Duration = Duration::from_secs(1);
const AT_HOME_LIMIT: usize = 40;
const AT_HOME_WINDOW: Duration = Duration::from_secs(60);
const FEED_PAGE_LIMIT: i64 = 500;
const MAX_FEED_PAGES: usize = 40;
const MAX_SEARCH_TITLES: usize = 3;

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
        .expect("failed to build reqwest client for MangaDex")
});

static RATE_GATE: Mutex<RateGate> = Mutex::new(RateGate::new());

/// Pure sliding-window rate limiter enforcing MangaDex's 5 req/s overall cap
/// and 40 req/min `/at-home/server/` cap. Takes explicit `Instant`s so tests
/// never sleep.
#[derive(Debug, Default)]
pub(crate) struct RateGate {
    overall: VecDeque<Instant>,
    at_home: VecDeque<Instant>,
}

impl RateGate {
    pub const fn new() -> Self {
        Self {
            overall: VecDeque::new(),
            at_home: VecDeque::new(),
        }
    }

    /// Check whether a request can run at `now`. Returns `Duration::ZERO` and
    /// records the slot if allowed; otherwise returns the wait duration without
    /// consuming any slot.
    pub fn try_acquire(&mut self, now: Instant, is_at_home: bool) -> Duration {
        Self::prune(&mut self.overall, now, OVERALL_WINDOW);
        Self::prune(&mut self.at_home, now, AT_HOME_WINDOW);

        let overall_wait = Self::wait_for(&self.overall, now, OVERALL_LIMIT, OVERALL_WINDOW);
        let at_home_wait = if is_at_home {
            Self::wait_for(&self.at_home, now, AT_HOME_LIMIT, AT_HOME_WINDOW)
        } else {
            Duration::ZERO
        };

        let wait = overall_wait.max(at_home_wait);
        if wait.is_zero() {
            self.overall.push_back(now);
            if is_at_home {
                self.at_home.push_back(now);
            }
        }
        wait
    }

    fn prune(queue: &mut VecDeque<Instant>, now: Instant, window: Duration) {
        while let Some(&front) = queue.front() {
            if now
                .checked_duration_since(front)
                .is_some_and(|elapsed| elapsed >= window)
            {
                queue.pop_front();
            } else {
                break;
            }
        }
    }

    fn wait_for(
        queue: &VecDeque<Instant>,
        now: Instant,
        limit: usize,
        window: Duration,
    ) -> Duration {
        if queue.len() < limit {
            return Duration::ZERO;
        }
        let Some(&front) = queue.front() else {
            return Duration::ZERO;
        };
        front
            .checked_add(window)
            .map_or(Duration::ZERO, |ready_at| ready_at.saturating_duration_since(now))
    }
}

async fn acquire_slot(is_at_home: bool) {
    loop {
        let wait = {
            let mut gate = RATE_GATE.lock().unwrap_or_else(|e| e.into_inner());
            gate.try_acquire(Instant::now(), is_at_home)
        };
        if wait.is_zero() {
            return;
        }
        tokio::time::sleep(wait).await;
    }
}

/// How long a 429 asks to wait: `Retry-After` in seconds, else MangaDex's own
/// `X-RateLimit-Retry-After`, a unix timestamp.
fn parse_retry_after(headers: &reqwest::header::HeaderMap, now: u64) -> Option<Duration> {
    let number = |name: &str| headers.get(name)?.to_str().ok()?.trim().parse::<u64>().ok();
    number(RETRY_AFTER.as_str())
        .or_else(|| number("x-ratelimit-retry-after").map(|at| at.saturating_sub(now)))
        .map(Duration::from_secs)
}

async fn get_text(url: &str, is_at_home: bool, context: &str) -> Result<String> {
    enum FetchError {
        RateLimited(Option<Duration>),
        Fatal(anyhow::Error),
    }

    let policy = RetryPolicy {
        max_attempts: 4,
        base: Duration::from_secs(1),
        factor: 2.0,
        max_delay: Duration::from_secs(60),
        jitter: 0.2,
    };

    let result = retry_with_hint(
        policy,
        || async {
            acquire_slot(is_at_home).await;
            // Page lists are asked for by someone opening a chapter, who can read it elsewhere.
            let timeout = if is_at_home { Duration::from_secs(8) } else { REQUEST_TIMEOUT };
            let resp = HTTP_CLIENT
                .get(url)
                .timeout(timeout)
                .send()
                .await
                .map_err(|e| FetchError::Fatal(anyhow!("MangaDex request failed ({context}): {e}")))?;

            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let now = chrono::Utc::now().timestamp().max(0) as u64;
                let retry_after = parse_retry_after(resp.headers(), now);
                return Err(FetchError::RateLimited(retry_after));
            }
            if !status.is_success() {
                return Err(FetchError::Fatal(status_error(
                    status,
                    format!("MangaDex HTTP {status} ({context})"),
                )));
            }

            read_capped(resp, MAX_BODY_BYTES).await.map_err(|e| {
                FetchError::Fatal(anyhow!("failed reading MangaDex response ({context}): {e}"))
            })
        },
        |e| matches!(e, FetchError::RateLimited(_)),
        |e| match e {
            FetchError::RateLimited(wait) => *wait,
            FetchError::Fatal(_) => None,
        },
    )
    .await;

    match result {
        Ok(body) => Ok(body),
        Err(FetchError::RateLimited(_)) => Err(anyhow!("MangaDex rate-limited ({context})")),
        Err(FetchError::Fatal(err)) => Err(err),
    }
}

pub(crate) fn validate_id(id: &str) -> Result<()> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    if valid {
        Ok(())
    } else {
        Err(anyhow!("invalid MangaDex id: {id:?}"))
    }
}

/// "erotica" is how MangaDex rates violent or nude seinen (Berserk, Vagabond); "pornographic" is
/// never asked for.
const CONTENT_RATINGS: &str = "contentRating[]=safe&contentRating[]=suggestive&contentRating[]=erotica";

fn search_url(title: &str) -> String {
    format!(
        "{API_BASE}/manga?title={}&limit=20&order[relevance]=desc&{CONTENT_RATINGS}",
        urlencoding::encode(title)
    )
}

fn expand_languages(languages: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in languages {
        let lang = raw.trim().to_ascii_lowercase();
        if lang.is_empty() {
            continue;
        }
        if lang == "es" {
            for code in ["es", "es-la"] {
                if !out.iter().any(|existing: &String| existing.as_str() == code) {
                    out.push(code.to_string());
                }
            }
        } else if !out.contains(&lang) {
            out.push(lang);
        }
    }
    out
}

fn feed_url(source_manga_id: &str, languages: &[String], offset: i64) -> String {
    let lang_params: String = languages
        .iter()
        .map(|lang| format!("translatedLanguage[]={}", urlencoding::encode(lang)))
        .collect::<Vec<_>>()
        .join("&");
    format!(
        "{API_BASE}/manga/{source_manga_id}/feed?{lang_params}&order[chapter]=asc&limit={FEED_PAGE_LIMIT}&offset={offset}&includes[]=scanlation_group&includeFuturePublishAt=0&{CONTENT_RATINGS}"
    )
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    data: Vec<MangaEntry>,
}

#[derive(Debug, Deserialize)]
struct MangaEntry {
    id: String,
    attributes: MangaAttributes,
}

#[derive(Debug, Deserialize)]
struct MangaAttributes {
    #[serde(default)]
    title: Option<BTreeMap<String, Option<String>>>,
    #[serde(default, rename = "altTitles")]
    alt_titles: Vec<BTreeMap<String, Option<String>>>,
    #[serde(default, rename = "originalLanguage")]
    original_language: Option<String>,
    #[serde(default)]
    year: Option<i64>,
    #[serde(default)]
    links: Option<serde_json::Value>,
}

impl MangaAttributes {
    fn anilist_id(&self) -> Option<i64> {
        self.links.as_ref()?.get("al")?.as_str()?.trim().parse().ok()
    }
}

fn pick_title(titles: &BTreeMap<String, Option<String>>) -> String {
    if let Some(Some(en)) = titles.get("en") {
        let trimmed = en.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    for val in titles.values().flatten() {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    String::new()
}

/// The languages whose names other sites use: English, Spanish, the original and its spelling
/// in Latin script.
fn is_useful_name(language: &str) -> bool {
    matches!(language, "en" | "es" | "es-la" | "ja" | "ko" | "zh" | "zh-hk") || language.ends_with("-ro")
}

/// `(language, name)` of the entry with this AniList id.
fn parse_names(body: &str, anilist_id: i64) -> Result<Vec<(String, String)>> {
    let parsed: SearchResponse = serde_json::from_str(body)
        .map_err(|e| anyhow!("invalid MangaDex search JSON: {e}"))?;
    let mut names = Vec::new();
    for a in parsed.data.into_iter().map(|e| e.attributes).filter(|a| a.anilist_id() == Some(anilist_id)) {
        for (language, name) in a.title.into_iter().chain(a.alt_titles).flatten() {
            let name = name.unwrap_or_default().trim().to_string();
            if is_useful_name(&language) && !name.is_empty() {
                names.push((language, name));
            }
        }
    }
    Ok(names)
}

/// Every hit of a search, with its other names and its AniList id when it has one.
pub(crate) fn parse_search(body: &str) -> Result<Vec<Candidate>> {
    let parsed: SearchResponse = serde_json::from_str(body)
        .map_err(|e| anyhow!("invalid MangaDex search JSON: {e}"))?;
    if parsed.result.as_deref() == Some("error") {
        return Err(anyhow!("MangaDex search response reported error"));
    }
    Ok(parsed
        .data
        .into_iter()
        .map(|entry| {
            let a = entry.attributes;
            let names = a.title.iter().chain(&a.alt_titles).flat_map(|t| t.values().flatten());
            Candidate {
                id: entry.id,
                title: a.title.as_ref().map(pick_title).unwrap_or_default(),
                alt_titles: names.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect(),
                kind: match a.original_language.as_deref() {
                    Some("ko") => Some("manhwa".into()),
                    Some("zh" | "zh-hk") => Some("manhua".into()),
                    Some("ja") => Some("manga".into()),
                    _ => None,
                },
                year: a.year,
                chapters: None,
                anilist_id: a.anilist_id(),
            }
        })
        .filter(|c| !c.title.is_empty())
        .collect())
}

/// A coloured edition without AniList id: the original has its own entry with the id.
fn is_unlinked_colouring(c: &Candidate) -> bool {
    let title = c.title.to_lowercase();
    c.anilist_id.is_none() && ["colored", "coloured", "full color"].iter().any(|w| title.contains(w))
}

#[derive(Debug, Deserialize)]
struct FeedResponse {
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    data: Vec<ChapterEntry>,
    #[serde(default)]
    limit: i64,
    #[serde(default)]
    offset: i64,
    #[serde(default)]
    total: i64,
}

#[derive(Debug, Deserialize)]
struct ChapterEntry {
    id: String,
    attributes: ChapterAttributes,
    #[serde(default)]
    relationships: Option<Vec<Option<Relationship>>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChapterAttributes {
    #[serde(default)]
    chapter: Option<String>,
    #[serde(default)]
    translated_language: Option<String>,
    #[serde(default)]
    external_url: Option<String>,
    #[serde(default)]
    is_unavailable: Option<bool>,
    #[serde(default)]
    publish_at: Option<String>,
    #[serde(default)]
    pages: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct Relationship {
    #[serde(rename = "type", default)]
    rel_type: Option<String>,
    #[serde(default)]
    attributes: Option<RelationshipAttributes>,
}

#[derive(Debug, Deserialize)]
struct RelationshipAttributes {
    #[serde(default)]
    name: Option<String>,
}

fn extract_group_name(relationships: Option<&[Option<Relationship>]>) -> Option<String> {
    let rels = relationships?;
    let mut names = Vec::new();
    for rel in rels.iter().flatten() {
        if rel.rel_type.as_deref() != Some("scanlation_group") {
            continue;
        }
        let Some(name) = rel
            .attributes
            .as_ref()
            .and_then(|a| a.name.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !names.iter().any(|existing: &String| existing.as_str() == name) {
            names.push(name.to_string());
        }
    }
    if names.is_empty() {
        None
    } else {
        Some(names.join(", "))
    }
}

pub(crate) struct ParsedFeedPage {
    pub chapters: Vec<SourceChapter>,
    pub next_offset: Option<i64>,
}

pub(crate) fn parse_feed_page(body: &str) -> Result<ParsedFeedPage> {
    let parsed: FeedResponse = serde_json::from_str(body)
        .map_err(|e| anyhow!("invalid MangaDex feed JSON: {e}"))?;
    if parsed.result.as_deref() == Some("error") {
        return Err(anyhow!("MangaDex feed response reported error"));
    }

    let raw_empty = parsed.data.is_empty();
    let mut chapters = Vec::new();
    for entry in parsed.data {
        let attrs = entry.attributes;
        if attrs.is_unavailable == Some(true) {
            continue;
        }

        let pages = attrs.pages.unwrap_or(0);
        let external_url = match attrs
            .external_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(url) => {
                if is_safe_external_url(url) {
                    Some(url.to_string())
                } else {
                    // External chapters do not serve MangaDex-hosted pages even when
                    // `pages` is non-zero; dropping keeps unreadable stubs out.
                    continue;
                }
            }
            None => None,
        };

        if pages <= 0 && external_url.is_none() {
            continue;
        }

        let number = attrs
            .chapter
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("0")
            .to_string();

        let language = match attrs
            .translated_language
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
        {
            lang if lang.eq_ignore_ascii_case("es-la") => "es".to_string(),
            lang => lang.to_ascii_lowercase(),
        };

        let group_name = extract_group_name(entry.relationships.as_deref());
        let published_at = attrs
            .publish_at
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|dt| dt.timestamp());

        chapters.push(SourceChapter {
            source_chapter_id: entry.id,
            number,
            language,
            group_name,
            external_url,
            published_at,
            pages,
        });
    }

    let next_offset = if !raw_empty
        && parsed.limit > 0
        && parsed.offset >= 0
        && parsed.offset.saturating_add(parsed.limit) < parsed.total
    {
        Some(parsed.offset.saturating_add(parsed.limit))
    } else {
        None
    };

    Ok(ParsedFeedPage {
        chapters,
        next_offset,
    })
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AtHomeResponse {
    #[serde(default)]
    result: Option<String>,
    base_url: String,
    chapter: AtHomeChapter,
}

#[derive(Debug, Deserialize)]
struct AtHomeChapter {
    hash: String,
    #[serde(default)]
    data: Vec<String>,
}

fn is_safe_https_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    parsed.scheme() == "https"
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && is_safe_external_url(raw)
}

fn is_safe_path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains('/')
        && !segment.contains('\\')
        && !segment.contains('?')
        && !segment.contains('#')
}

pub(crate) fn parse_at_home_pages(body: &str) -> Result<PageList> {
    let parsed: AtHomeResponse = serde_json::from_str(body)
        .map_err(|e| anyhow!("invalid MangaDex at-home JSON: {e}"))?;
    if parsed.result.as_deref() == Some("error") {
        return Err(anyhow!("MangaDex at-home response reported error"));
    }

    let base = parsed.base_url.trim().trim_end_matches('/');
    if !is_safe_https_url(base) {
        return Err(anyhow!("unsafe MangaDex at-home baseUrl"));
    }

    let hash = parsed.chapter.hash.trim();
    if !is_safe_path_segment(hash) {
        return Err(anyhow!("invalid MangaDex chapter hash"));
    }

    let mut urls = Vec::with_capacity(parsed.chapter.data.len());
    for file in &parsed.chapter.data {
        let file = file.trim();
        if !is_safe_path_segment(file) {
            return Err(anyhow!("invalid MangaDex page filename"));
        }
        let url = format!("{base}/data/{hash}/{file}");
        if !is_safe_https_url(&url) {
            return Err(anyhow!("unsafe MangaDex page URL"));
        }
        urls.push(url);
    }

    Ok(PageList { urls })
}

#[derive(Debug, Default, Clone, Copy)]
pub struct MangaDex;

impl MangaDex {
    pub fn new() -> Self {
        Self
    }
}

impl MangaSource for MangaDex {
    fn id(&self) -> &'static str {
        "mangadex"
    }

    /// MangaDex entries carry their AniList id, which decides; the few without one go by title.
    async fn find(&self, wanted: &Wanted) -> Result<Option<SourceManga>> {
        find_by_title(self, wanted, MAX_SEARCH_TITLES).await
    }

    async fn names(&self, wanted: &Wanted) -> Result<Vec<(String, String)>> {
        for title in wanted.search_terms(false, 2) {
            let names = parse_names(&get_text(&search_url(&title), false, "manga names").await?, wanted.anilist_id)?;
            if !names.is_empty() {
                return Ok(names);
            }
        }
        Ok(Vec::new())
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        let mut found = parse_search(&get_text(&search_url(query), false, "manga search").await?)?;
        found.retain(|c| !is_unlinked_colouring(c));
        Ok(found)
    }

    /// By hand every edition can be picked, also the ones `find` leaves out.
    async fn search(&self, query: &str) -> Result<Vec<SourceManga>> {
        let found = parse_search(&get_text(&search_url(query.trim()), false, "manga search").await?)?;
        Ok(found.iter().take(MAX_CANDIDATES).map(Candidate::to_manga).collect())
    }

    async fn chapters(
        &self,
        source_manga_id: &str,
        languages: &[String],
    ) -> Result<Vec<SourceChapter>> {
        validate_id(source_manga_id)?;
        let langs = expand_languages(languages);
        if langs.is_empty() {
            return Ok(Vec::new());
        }

        let mut all = Vec::new();
        let mut offset = 0i64;
        for _ in 0..MAX_FEED_PAGES {
            let url = feed_url(source_manga_id, &langs, offset);
            let body = get_text(&url, false, "manga feed").await?;
            let page = parse_feed_page(&body)?;
            all.extend(page.chapters);
            match page.next_offset {
                Some(next) if next > offset => offset = next,
                _ => break,
            }
        }
        Ok(all)
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        validate_id(source_chapter_id)?;
        let url = format!("{API_BASE}/at-home/server/{source_chapter_id}");
        let body = get_text(&url, true, "at-home server").await?;
        parse_at_home_pages(&body)
    }
}

pub(crate) fn should_report_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    host != "mangadex.org" && !host.ends_with(".mangadex.org")
}

/// Report a page image fetch to MangaDex@Home's telemetry endpoint, skipping
/// `mangadex.org` hosts and ignoring any request or server error.
pub async fn report_page_fetch(
    url: &str,
    success: bool,
    bytes: u64,
    duration_ms: u64,
    cached: bool,
) {
    if !should_report_url(url) {
        return;
    }

    #[derive(Serialize)]
    struct ImageReport<'a> {
        url: &'a str,
        success: bool,
        bytes: u64,
        duration: u64,
        cached: bool,
    }

    let payload = ImageReport {
        url,
        success,
        bytes,
        duration: duration_ms,
        cached,
    };

    let _ = HTTP_CLIENT.post(REPORT_URL).json(&payload).send().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manga::title_match::pick;

    fn found(json: &str, anilist_id: i64, title: &str) -> Option<(String, String)> {
        let wanted = Wanted { anilist_id, titles: vec![title.into()], ..Default::default() };
        pick(&wanted, &parse_search(json).unwrap()).map(|c| (c.id.clone(), c.title.clone()))
    }

    #[test]
    fn the_anilist_id_decides_whatever_the_title() {
        let json = include_str!("../../tests/fixtures/mangadex_search_chainsaw.json");
        let hit = ("a77742b1-befd-49a4-bff5-1ad4e6b0ef7b".to_string(), "Chainsaw Man".to_string());
        assert_eq!(found(json, 105778, "Something else"), Some(hit.clone()));
        assert_ne!(found(json, 1, "Chainsaw Man"), Some(hit), "the same title under another id is another work");
        assert!(parse_search(json).unwrap().iter().all(|c| !c.title.is_empty() && !c.id.is_empty()));
    }

    #[test]
    fn names_come_from_the_exact_entry_in_useful_languages() {
        let json = r#"{ "result": "ok", "data": [
            { "id": "a", "attributes": { "title": { "ko-ro": "Sinui Tap" }, "links": { "al": "85143" },
              "altTitles": [{ "es-la": "Torre de Dios" }, { "ru": "x" }, { "en": " Tower of God " }] } },
            { "id": "b", "attributes": { "title": { "en": "Other" }, "links": { "al": "1" } } }] }"#;
        let names = parse_names(json, 85143).unwrap();
        let names: Vec<(&str, &str)> = names.iter().map(|(l, n)| (l.as_str(), n.as_str())).collect();
        assert_eq!(names, [("ko-ro", "Sinui Tap"), ("es-la", "Torre de Dios"), ("en", "Tower of God")]);
    }

    #[test]
    fn an_entry_without_anilist_id_goes_by_title() {
        let json = r#"{ "result": "ok", "data": [{ "id": "abcdef12-0000-0000-0000-000000000000", "attributes": {
            "title": { "ja-ro": "Dandadan", "es": "Dan Da Dan" }, "altTitles": [{ "en": "Dan-da-dan" }],
            "originalLanguage": "ja", "year": 2021, "links": null } }] }"#;
        assert_eq!(found(json, 132029, "DAN DA DAN").unwrap().1, "Dan Da Dan");
        assert_eq!(found(json, 132029, "Other"), None);
        let c = &parse_search(json).unwrap()[0];
        assert_eq!((c.kind.as_deref(), c.year, c.anilist_id), (Some("manga"), Some(2021), None));
    }

    #[test]
    fn an_unlinked_coloured_edition_does_not_stand_in_for_the_original() {
        let c = |title: &str, anilist_id| Candidate { title: title.into(), anilist_id, ..Default::default() };
        assert!(is_unlinked_colouring(&c("Vagabond (Hong Kong Colored Version)", None)));
        assert!(!is_unlinked_colouring(&c("Kimetsu no Yaiba (Official Colored)", Some(87216))));
        assert!(!is_unlinked_colouring(&c("Vagabond", None)));
    }

    #[test]
    fn search_returns_none_when_no_entry_matches_including_null_links() {
        let json = include_str!("../../tests/fixtures/mangadex_search_no_match.json");
        assert_eq!(found(json, 105778, "Nothing like it"), None);
    }

    #[test]
    fn feed_parses_normalizes_and_filters_chapters() {
        let json = include_str!("../../tests/fixtures/mangadex_feed.json");
        let page = parse_feed_page(json).unwrap();
        assert_eq!(page.next_offset, None);
        assert_eq!(page.chapters.len(), 4);

        let expected_ext_ts = chrono::DateTime::parse_from_rfc3339("2026-03-25T01:08:35+00:00")
            .unwrap()
            .timestamp();
        assert_eq!(
            page.chapters[0],
            SourceChapter {
                source_chapter_id: "ecb54ce4-da4e-4322-9c57-04a818284d53".to_string(),
                number: "232".to_string(),
                language: "es".to_string(),
                group_name: Some("MangaPlus".to_string()),
                external_url: Some("https://mangaplus.shueisha.co.jp/viewer/2012736".to_string()),
                published_at: Some(expected_ext_ts),
                pages: 1,
            }
        );

        // `es-la` normalizes to `es`.
        assert_eq!(page.chapters[1].source_chapter_id, "11111111-1111-1111-1111-111111111111");
        assert_eq!(page.chapters[1].language, "es");
        assert_eq!(page.chapters[1].group_name.as_deref(), Some("ScanLatam"));

        // `chapter: null` oneshot becomes `"0"`.
        assert_eq!(page.chapters[2].source_chapter_id, "22222222-2222-2222-2222-222222222222");
        assert_eq!(page.chapters[2].number, "0");
        assert_eq!(page.chapters[2].language, "en");
        assert_eq!(page.chapters[2].group_name, None);

        // External chapter with `pages: 0` and safe URL is kept.
        assert_eq!(page.chapters[3].source_chapter_id, "66666666-6666-6666-6666-666666666666");
        assert_eq!(
            page.chapters[3].external_url.as_deref(),
            Some("https://mangaplus.shueisha.co.jp/viewer/2012737")
        );
        assert_eq!(page.chapters[3].group_name.as_deref(), Some("MangaPlus"));
    }

    #[test]
    fn feed_pagination_computes_next_offset() {
        let json = r#"{
            "result": "ok",
            "data": [{
                "id": "11111111-1111-1111-1111-111111111111",
                "attributes": { "chapter": "1", "translatedLanguage": "en", "pages": 10 }
            }],
            "limit": 500,
            "offset": 0,
            "total": 543
        }"#;
        let page = parse_feed_page(json).unwrap();
        assert_eq!(page.next_offset, Some(500));

        let empty_page = r#"{"result":"ok","data":[],"limit":500,"offset":0,"total":543}"#;
        assert_eq!(parse_feed_page(empty_page).unwrap().next_offset, None);
    }

    #[test]
    fn expand_languages_requests_both_es_and_es_la() {
        assert_eq!(expand_languages(&["es".to_string()]), vec!["es", "es-la"]);
        assert_eq!(
            expand_languages(&["es".to_string(), "en".to_string(), "es-la".to_string()]),
            vec!["es", "es-la", "en"]
        );
        assert!(expand_languages(&["   ".to_string()]).is_empty());
    }

    #[test]
    fn at_home_parses_data_urls_in_order() {
        let json = include_str!("../../tests/fixtures/mangadex_at_home.json");
        let list = parse_at_home_pages(json).unwrap();
        assert_eq!(
            list,
            PageList {
                urls: vec![
                    "https://cmdxd98sb0x3yprd.mangadex.network/data/290a152dc9baa5b0e14d246fb72d9e94/1-aaa.jpg".to_string(),
                    "https://cmdxd98sb0x3yprd.mangadex.network/data/290a152dc9baa5b0e14d246fb72d9e94/2-bbb.jpg".to_string(),
                ],
            }
        );
    }

    #[test]
    fn at_home_rejects_non_https_and_unsafe_urls() {
        let http_base = r#"{
            "result": "ok",
            "baseUrl": "http://cmdxd98sb0x3yprd.mangadex.network",
            "chapter": { "hash": "290a152dc9baa5b0e14d246fb72d9e94", "data": ["1.jpg"] }
        }"#;
        assert!(parse_at_home_pages(http_base).is_err());

        let loopback = r#"{
            "result": "ok",
            "baseUrl": "https://127.0.0.1",
            "chapter": { "hash": "290a152dc9baa5b0e14d246fb72d9e94", "data": ["1.jpg"] }
        }"#;
        assert!(parse_at_home_pages(loopback).is_err());

        let traversal = r#"{
            "result": "ok",
            "baseUrl": "https://cmdxd98sb0x3yprd.mangadex.network",
            "chapter": { "hash": "290a152dc9baa5b0e14d246fb72d9e94", "data": ["../1.jpg"] }
        }"#;
        assert!(parse_at_home_pages(traversal).is_err());
    }

    #[test]
    fn rate_gate_enforces_overall_and_at_home_limits_without_sleeping() {
        let mut gate = RateGate::new();
        let t0 = Instant::now();

        for _ in 0..5 {
            assert_eq!(gate.try_acquire(t0, false), Duration::ZERO);
        }
        assert_eq!(gate.try_acquire(t0, false), Duration::from_secs(1));
        assert_eq!(
            gate.try_acquire(t0 + Duration::from_millis(999), false),
            Duration::from_millis(1)
        );
        assert_eq!(
            gate.try_acquire(t0 + Duration::from_secs(1), false),
            Duration::ZERO
        );

        let mut at_home_gate = RateGate::new();
        for sec in 0..8u64 {
            let t = t0 + Duration::from_secs(sec);
            for _ in 0..5 {
                assert_eq!(at_home_gate.try_acquire(t, true), Duration::ZERO);
            }
        }
        // 41st at-home request within 60s must wait until t0 + 60s.
        assert_eq!(
            at_home_gate.try_acquire(t0 + Duration::from_secs(8), true),
            Duration::from_secs(52)
        );
        // Overall rate is clear at t0 + 8s, so non-at-home requests still pass.
        assert_eq!(
            at_home_gate.try_acquire(t0 + Duration::from_secs(8), false),
            Duration::ZERO
        );
        assert_eq!(
            at_home_gate.try_acquire(t0 + Duration::from_secs(59), true),
            Duration::from_secs(1)
        );
        assert_eq!(
            at_home_gate.try_acquire(t0 + Duration::from_secs(60), true),
            Duration::ZERO
        );
    }

    #[test]
    fn report_decision_skips_mangadex_org_and_allows_others() {
        assert!(!should_report_url("https://uploads.mangadex.org/data/h/1.jpg"));
        assert!(!should_report_url("https://mangadex.org/data/h/1.jpg"));
        assert!(!should_report_url("https://UPLOADS.MANGADEX.ORG./data/h/1.jpg"));
        assert!(should_report_url("https://x.mangadex.network/data/h/1.jpg"));
        assert!(should_report_url("https://evilmangadex.org/data/h/1.jpg"));
        assert!(!should_report_url("not-a-url"));
    }

    #[tokio::test]
    async fn invalid_ids_error_without_request() {
        let dex = MangaDex::new();
        assert!(dex.pages("../x").await.is_err());
        assert!(dex.chapters("../x", &["en".to_string()]).await.is_err());

        assert!(validate_id("e896c48c-3150-437d-ba57-d8567eb399ae").is_ok());
        assert!(validate_id("").is_err());
        assert!(validate_id(&"a".repeat(65)).is_err());
        assert!(validate_id("abc/def").is_err());
    }

    #[test]
    fn urls_ask_for_relevant_matches_and_only_released_chapters() {
        assert!(search_url("Monster").contains("order[relevance]=desc"));
        assert!(feed_url("abc", &["en".to_string()], 0).contains("includeFuturePublishAt=0"));
        for url in [search_url("Berserk"), feed_url("abc", &["en".to_string()], 0)] {
            assert!(url.contains("contentRating[]=erotica") && !url.contains("pornographic"), "{url}");
        }
    }

    #[test]
    fn retry_after_reads_mangadex_timestamp_header() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-ratelimit-retry-after", "1030".parse().unwrap());
        assert_eq!(parse_retry_after(&headers, 1000), Some(Duration::from_secs(30)));
        assert_eq!(parse_retry_after(&headers, 2000), Some(Duration::ZERO));
    }

    #[test]
    fn retry_after_parses_seconds_and_ignores_invalid() {
        let mut headers = reqwest::header::HeaderMap::new();
        assert_eq!(parse_retry_after(&headers, 0), None);

        headers.insert(RETRY_AFTER, " 12 ".parse().unwrap());
        assert_eq!(parse_retry_after(&headers, 0), Some(Duration::from_secs(12)));

        headers.insert(RETRY_AFTER, "invalid".parse().unwrap());
        assert_eq!(parse_retry_after(&headers, 0), None);
    }
}
