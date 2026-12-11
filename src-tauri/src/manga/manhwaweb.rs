//! ManhwaWeb (https://manhwaweb.com): Spanish manhwa/manga/manhua, open JSON API.
//!
//! Search `GET /manhwa/library?buscar=<q>&page=0`, detail `GET /manhwa/see/<real_id>`,
//! pages `GET /chapters/see_new/<real_id>-<chapter>_<version>`. The image host
//! (img1mw.xyz) answers 403 without `Referer: https://manhwaweb.com/`, see [`image_referer`].
//! A hit is accepted only through [`find_exact`] against the AniList titles.
//!
//! A chapter id is the reader slug `<real_id>-<chapter>_<version>`: it carries everything
//! the pages endpoint needs. When a chapter has several versions the first one is used.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use serde_json::Value;

use super::http::{read_capped, BodyError, MAX_BODY_BYTES};
use super::source::{status_error, MAX_CANDIDATES, MangaSource, PageList, SourceChapter, SourceManga};
use super::title_match::find_exact;
use crate::retry::{retry_with_hint, RetryPolicy};
use crate::scraper_engine::is_safe_external_url;

const API_BASE: &str = "https://api.manhwaweb.com";
const REFERER: &str = "https://manhwaweb.com/";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MIN_GAP: Duration = Duration::from_millis(500);
const MAX_SEARCH_TITLES: usize = 2;
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"));

/// The page images need this `Referer` (403 without it). The caller sends it on every
/// image request for this source.
pub fn image_referer() -> Option<&'static str> {
    Some(REFERER)
}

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
        .expect("failed to build reqwest client for ManhwaWeb")
});

static NEXT_SLOT: Mutex<Option<Instant>> = Mutex::new(None);

/// Keeps requests at least `MIN_GAP` apart (2 per second at most).
async fn acquire_slot() {
    let wait = {
        let mut next = NEXT_SLOT.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let at = next.map_or(now, |n| n.max(now));
        *next = Some(at + MIN_GAP);
        at.saturating_duration_since(now)
    };
    if !wait.is_zero() {
        tokio::time::sleep(wait).await;
    }
}

async fn get_text(url: &str) -> Result<String> {
    enum E {
        Retry(anyhow::Error),
        Fatal(anyhow::Error),
    }
    let policy = RetryPolicy {
        max_attempts: 3,
        base: Duration::from_secs(1),
        factor: 2.0,
        max_delay: Duration::from_secs(10),
        jitter: 0.2,
    };
    let result = retry_with_hint(
        policy,
        || async {
            acquire_slot().await;
            let resp = HTTP_CLIENT
                .get(url)
                .send()
                .await
                .map_err(|e| E::Retry(anyhow!("ManhwaWeb request failed: {e}")))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                return Err(E::Retry(anyhow!("ManhwaWeb HTTP {status}")));
            }
            if !status.is_success() {
                return Err(E::Fatal(status_error(status, format!("ManhwaWeb HTTP {status}"))));
            }
            read_capped(resp, MAX_BODY_BYTES).await.map_err(|e| match e {
                BodyError::Read(_) => E::Retry(anyhow!("failed reading ManhwaWeb response: {e}")),
                BodyError::TooLarge(_) => E::Fatal(anyhow!("ManhwaWeb {e}")),
            })
        },
        |e| matches!(e, E::Retry(_)),
        |_| None,
    )
    .await;
    result.map_err(|e| match e {
        E::Retry(err) | E::Fatal(err) => err,
    })
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 200
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

/// Whether `id` is a series id this adapter would accept.
pub(crate) fn validate_series_id(id: &str) -> Result<()> {
    if valid_id(id) { Ok(()) } else { bail!("invalid ManhwaWeb id: {id:?}") }
}

#[derive(Debug, Deserialize)]
struct Library {
    #[serde(default)]
    data: Vec<LibraryItem>,
}

#[derive(Debug, Deserialize)]
struct LibraryItem {
    real_id: String,
    #[serde(default)]
    the_real_name: Option<String>,
    #[serde(default)]
    name_esp: Option<String>,
}

/// Every search hit, under its real name or else its Spanish one.
fn parse_candidates(json: &str) -> Result<Vec<SourceManga>> {
    let lib: Library = serde_json::from_str(json).map_err(|e| anyhow!("bad ManhwaWeb search: {e}"))?;
    Ok(lib
        .data
        .into_iter()
        .filter(|item| valid_id(&item.real_id))
        .filter_map(|item| {
            let title = [item.the_real_name, item.name_esp]
                .into_iter()
                .flatten()
                .map(|t| t.trim().to_string())
                .find(|t| !t.is_empty())?;
            Some(SourceManga { source_manga_id: item.real_id, title })
        })
        .collect())
}

/// Search hits whose real name or Spanish name equals an AniList title.
fn parse_search_match(json: &str, titles: &[String]) -> Result<Option<SourceManga>> {
    let lib: Library = serde_json::from_str(json).map_err(|e| anyhow!("bad ManhwaWeb search: {e}"))?;
    for item in lib.data {
        if !valid_id(&item.real_id) {
            continue;
        }
        let names: Vec<&str> = [item.the_real_name.as_deref(), item.name_esp.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        if let Some(i) = find_exact(titles, &names) {
            return Ok(Some(SourceManga {
                source_manga_id: item.real_id.clone(),
                title: names[i].to_string(),
            }));
        }
    }
    Ok(None)
}

/// "142" for 142 or 142.0, "58.1" for 58.1.
fn chapter_number(v: &Value) -> Option<String> {
    if let Some(i) = v.as_i64() {
        return Some(i.to_string());
    }
    let f = v.as_f64()?;
    if !f.is_finite() || f < 0.0 {
        return None;
    }
    Some(if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f}") })
}

/// One chapter per number, using the first version.
fn parse_chapters(json: &str, real_id: &str) -> Result<Vec<SourceChapter>> {
    let root: Value = serde_json::from_str(json).map_err(|e| anyhow!("bad ManhwaWeb detail: {e}"))?;
    let Some(list) = root.get("chapters").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out: Vec<SourceChapter> = Vec::new();
    for ch in list {
        let Some(number) = ch.get("chapter").and_then(chapter_number) else { continue };
        let Some(version) = ch.get("versions").and_then(Value::as_array).and_then(|v| v.first()) else {
            continue;
        };
        let slug = version
            .get("link")
            .and_then(Value::as_str)
            .and_then(|l| l.rsplit('/').next())
            .unwrap_or("");
        if !slug.starts_with(&format!("{real_id}-")) || !valid_id(slug) {
            continue;
        }
        if out.iter().any(|c| c.number == number) {
            continue;
        }
        let group_name = version
            .get("joint")
            .and_then(Value::as_array)
            .and_then(|j| j.iter().find_map(|g| g.get("name").and_then(Value::as_str)))
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string);
        let published_at = version
            .get("create")
            .and_then(Value::as_i64)
            .filter(|ms| *ms > 0)
            .map(|ms| ms / 1000);
        out.push(SourceChapter {
            source_chapter_id: slug.to_string(),
            number,
            language: "es".to_string(),
            group_name,
            external_url: None,
            published_at,
            pages: 0,
        });
    }
    Ok(out)
}

fn parse_pages(json: &str) -> Result<Vec<String>> {
    let root: Value = serde_json::from_str(json).map_err(|e| anyhow!("bad ManhwaWeb pages: {e}"))?;
    Ok(root
        .get("img")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .filter(|u| u.starts_with("https://") && is_safe_external_url(u))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default())
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ManhwaWeb;

impl ManhwaWeb {
    pub fn new() -> Self {
        Self
    }
}

impl MangaSource for ManhwaWeb {
    fn id(&self) -> &'static str {
        "manhwaweb"
    }

    async fn find_by_anilist_id(
        &self,
        _anilist_id: i64,
        titles: &[String],
    ) -> Result<Option<SourceManga>> {
        let mut terms: Vec<&String> = Vec::new();
        for t in titles {
            if !t.trim().is_empty() && !terms.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                terms.push(t);
            }
            if terms.len() == MAX_SEARCH_TITLES {
                break;
            }
        }
        for term in terms {
            let url = format!(
                "{API_BASE}/manhwa/library?buscar={}&page=0",
                urlencoding::encode(term)
            );
            if let Some(found) = parse_search_match(&get_text(&url).await?, titles)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceManga>> {
        let url = format!("{API_BASE}/manhwa/library?buscar={}&page=0", urlencoding::encode(query.trim()));
        let mut found = parse_candidates(&get_text(&url).await?)?;
        found.truncate(MAX_CANDIDATES);
        Ok(found)
    }

    async fn chapters(
        &self,
        source_manga_id: &str,
        languages: &[String],
    ) -> Result<Vec<SourceChapter>> {
        if !valid_id(source_manga_id) {
            bail!("invalid ManhwaWeb manga id");
        }
        if !languages.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case("es")) {
            return Ok(Vec::new());
        }
        let json = get_text(&format!("{API_BASE}/manhwa/see/{source_manga_id}")).await?;
        parse_chapters(&json, source_manga_id)
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        if !valid_id(source_chapter_id) {
            bail!("invalid ManhwaWeb chapter id");
        }
        let json = get_text(&format!("{API_BASE}/chapters/see_new/{source_chapter_id}")).await?;
        Ok(PageList { urls: parse_pages(&json)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_use_the_real_name_else_the_spanish_one_and_skip_bad_ids() {
        let json = r#"{"data":[
            {"real_id":"a-1","the_real_name":" Real ","name_esp":"Esp"},
            {"real_id":"b-2","the_real_name":null,"name_esp":"Solo esp"},
            {"real_id":"../x","the_real_name":"Bad"},
            {"real_id":"c-3"}]}"#;
        let found = parse_candidates(json).unwrap();
        let pairs: Vec<(&str, &str)> = found.iter().map(|m| (m.source_manga_id.as_str(), m.title.as_str())).collect();
        assert_eq!(pairs, [("a-1", "Real"), ("b-2", "Solo esp")]);
    }

    const SEARCH: &str = r#"{"data":[{"_id":"x","_imagen":"https://img1mw.xyz/c.webp","_numero_cap":3,"the_real_name":"Kagurabachi Gaiden","name_esp":"Kagurabachi Gaiden","real_id":"kagurabachi-gaiden_1"},{"_id":"kagurabachi_1708925356257","_imagen":"https://img1mw.xyz/c.webp","_numero_cap":142,"_tipo":"manga","the_real_name":"Kagurabachi","name_esp":"Kagurabachi","real_id":"kagurabachi_1708925356257"}],"next":false}"#;

    const SEE: &str = r#"{"real_id":"kagurabachi_1708925356257","chapters":[
{"chapter":142,"img":[],"versions":[{"link":"https://manhwaweb.com/leer/kagurabachi_1708925356257-142_01","joint":[{"_id":1,"tipo":"uploader","name":"Kiss Shot"}],"create":1796657420194}]},
{"chapter":58.1,"versions":[{"link":"https://manhwaweb.com/leer/kagurabachi_1708925356257-58.1_01","joint":[],"create":1708925374896},{"link":"https://manhwaweb.com/leer/kagurabachi_1708925356257-58.1_02","joint":[],"create":1}]},
{"chapter":1.0,"versions":[{"link":"https://manhwaweb.com/leer/kagurabachi_1708925356257-1_01","joint":[],"create":0}]},
{"chapter":2,"versions":[]},
{"chapter":3,"versions":[{"link":"https://manhwaweb.com/leer/other_9-3_01"}]}
]}"#;

    #[test]
    fn search_accepts_only_exact_titles() {
        let found = parse_search_match(SEARCH, &["Kagurabachi".to_string()]).unwrap().unwrap();
        assert_eq!(found.source_manga_id, "kagurabachi_1708925356257");
        assert_eq!(found.title, "Kagurabachi");
        assert_eq!(parse_search_match(SEARCH, &["Kagura".to_string()]).unwrap(), None);
    }

    #[test]
    fn chapters_encode_page_id_and_skip_bad_rows() {
        let ch = parse_chapters(SEE, "kagurabachi_1708925356257").unwrap();
        let nums: Vec<&str> = ch.iter().map(|c| c.number.as_str()).collect();
        assert_eq!(nums, ["142", "58.1", "1"]);
        assert_eq!(ch[0].source_chapter_id, "kagurabachi_1708925356257-142_01");
        assert_eq!(ch[0].group_name.as_deref(), Some("Kiss Shot"));
        assert_eq!(ch[0].published_at, Some(1_796_657_420));
        assert_eq!(ch[1].source_chapter_id, "kagurabachi_1708925356257-58.1_01");
        assert_eq!(ch[1].group_name, None);
        assert_eq!(ch[2].published_at, None);
        assert_eq!(ch[2].language, "es");
    }

    #[test]
    fn pages_keep_only_safe_https_urls() {
        let json = r#"{"name":"K","chapter":1,"img":["https://img1mw.xyz/manhwas/k/chapter_1/ver_01/001.jpg","http://img1mw.xyz/2.jpg","https://127.0.0.1/3.jpg"]}"#;
        assert_eq!(
            parse_pages(json).unwrap(),
            vec!["https://img1mw.xyz/manhwas/k/chapter_1/ver_01/001.jpg"]
        );
        assert!(parse_pages(r#"{"img":null}"#).unwrap().is_empty());
    }

    #[test]
    fn image_host_needs_the_referer() {
        assert_eq!(image_referer(), Some("https://manhwaweb.com/"));
    }

    #[tokio::test]
    async fn invalid_ids_error_without_request() {
        let s = ManhwaWeb::new();
        assert!(s.chapters("../x", &[]).await.is_err());
        assert!(s.pages("a/b").await.is_err());
        assert!(s.chapters("kagurabachi_1", &["en".to_string()]).await.unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_kagurabachi() {
        let s = ManhwaWeb::new();
        let titles = vec!["Kagurabachi".to_string(), "カグラバチ".to_string()];
        let m = s.find_by_anilist_id(0, &titles).await.unwrap().expect("found");
        println!("manga: {m:?}");
        let ch = s.chapters(&m.source_manga_id, &["es".to_string()]).await.unwrap();
        println!("chapters: {} last={:?}", ch.len(), ch.last());
        let latest = ch
            .iter()
            .max_by(|a, b| a.number.parse::<f64>().unwrap().total_cmp(&b.number.parse::<f64>().unwrap()))
            .unwrap();
        let p = s.pages(&latest.source_chapter_id).await.unwrap();
        println!("pages of {}: {} first={:?}", latest.number, p.urls.len(), p.urls.first());
        assert!(!p.urls.is_empty());
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_manhua_titles() {
        let s = ManhwaWeb::new();
        for t in [
            "Soul Land",
            "Battle Through the Heavens",
            "Batalla A Través De Los Cielos",
            "Tales of Demons and Gods",
        ] {
            let m = s.find_by_anilist_id(0, &[t.to_string()]).await.unwrap();
            let n = match &m {
                Some(m) => s.chapters(&m.source_manga_id, &[]).await.unwrap().len(),
                None => 0,
            };
            println!("{t}: {m:?} chapters={n}");
        }
    }
}
