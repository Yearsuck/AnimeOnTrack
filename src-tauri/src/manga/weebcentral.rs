//! Weeb Central (https://weebcentral.com): English, carries manhwa. Server-rendered htmx
//! fragments, no API and no token.
//!
//! Search is `GET /search/data?text=<q>&...` (a list of `article`s linking to
//! `/series/<ULID>/<Slug>`), the chapter list is the fragment `/series/<ULID>/full-chapter-list`
//! and the page images are the fragment `/chapters/<ULID>/images`. The image host answers
//! without a `Referer`, see [`image_referer`]. A hit is accepted only through [`find_exact`]
//! against the AniList titles.
//!
//! Only rows labelled `Chapter <number>` are read. Rows such as `S2 - Chapter 32` (a season
//! counter that restarts at 1, so the number collides with another row) and `Prologue 16`
//! are skipped: a wrong number would put chapters under the wrong progress.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use scraper::{Html, Selector};

use super::http::{read_capped, BodyError, MAX_BODY_BYTES};
use super::kind::canonical_number;
use super::source::{status_error, MAX_CANDIDATES, MangaSource, PageList, SourceChapter, SourceManga};
use super::title_match::find_exact;
use crate::retry::{retry_with_hint, RetryPolicy};
use crate::scraper_engine::is_safe_external_url;

const SITE: &str = "https://weebcentral.com";
const SERIES_PREFIX: &str = "https://weebcentral.com/series/";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MIN_GAP: Duration = Duration::from_millis(500);
const MAX_SEARCH_TITLES: usize = 2;
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"));
const SEARCH_QUERY: &str = "sort=Best+Match&order=Descending&official=Any&display_mode=Minimal+Display";

/// The image host (hot.planeptune.us) answers without a `Referer`.
pub fn image_referer() -> Option<&'static str> {
    None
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
        .expect("failed to build reqwest client for Weeb Central")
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
                .map_err(|e| E::Retry(anyhow!("Weeb Central request failed: {e}")))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                return Err(E::Retry(anyhow!("Weeb Central HTTP {status}")));
            }
            if !status.is_success() {
                return Err(E::Fatal(status_error(status, format!("Weeb Central HTTP {status}"))));
            }
            read_capped(resp, MAX_BODY_BYTES).await.map_err(|e| match e {
                BodyError::Read(_) => E::Retry(anyhow!("failed reading Weeb Central response: {e}")),
                BodyError::TooLarge(_) => E::Fatal(anyhow!("Weeb Central {e}")),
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

/// A series or chapter id: a 26 character ULID.
fn valid_id(s: &str) -> bool {
    s.len() == 26 && s.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

/// Whether `id` is a series id this adapter would accept.
pub(crate) fn validate_series_id(id: &str) -> Result<()> {
    if valid_id(id) { Ok(()) } else { bail!("invalid Weeb Central id: {id:?}") }
}

/// Every `(series id, title)` of a search answer, in the site's order.
fn parse_search(html: &str) -> Vec<SourceManga> {
    let doc = Html::parse_fragment(html);
    let article = Selector::parse("article").expect("static selector");
    let link = Selector::parse("a[href]").expect("static selector");
    let heading = Selector::parse("h2").expect("static selector");
    let mut out: Vec<SourceManga> = Vec::new();
    for card in doc.select(&article) {
        let Some(href) = card.select(&link).find_map(|a| a.value().attr("href")) else { continue };
        let Some(rest) = href.strip_prefix(SERIES_PREFIX) else { continue };
        let id = rest.split('/').next().unwrap_or("");
        if !valid_id(id) || out.iter().any(|m| m.source_manga_id == id) {
            continue;
        }
        let title = card
            .select(&heading)
            .next()
            .map(|h| h.text().collect::<String>().trim().to_string())
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        out.push(SourceManga { source_manga_id: id.to_string(), title });
    }
    out
}

/// "200" or "350.5" out of a `Chapter <number>` label; anything else is `None`.
fn label_number(label: &str) -> Option<String> {
    let n = label.trim().strip_prefix("Chapter ")?.trim();
    let mut parts = n.splitn(2, '.');
    let whole = parts.next()?;
    let frac_ok = parts.next().is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()));
    (!whole.is_empty() && whole.bytes().all(|b| b.is_ascii_digit()) && frac_ok).then(|| n.to_string())
}

/// One chapter per number, newest first as the site lists them.
fn parse_chapters(html: &str) -> Vec<SourceChapter> {
    let doc = Html::parse_fragment(html);
    let row = Selector::parse("a[href^=\"/chapters/\"]").expect("static selector");
    let label = Selector::parse("span.grow > span").expect("static selector");
    let time = Selector::parse("time[datetime]").expect("static selector");
    let mut out: Vec<SourceChapter> = Vec::new();
    for a in doc.select(&row) {
        let id = a.value().attr("href").and_then(|h| h.strip_prefix("/chapters/")).unwrap_or("");
        if !valid_id(id) {
            continue;
        }
        let Some(number) = a
            .select(&label)
            .next()
            .and_then(|s| label_number(&s.text().collect::<String>()))
        else {
            continue;
        };
        if out.iter().any(|c| canonical_number(&c.number) == canonical_number(&number)) {
            continue;
        }
        let published_at = a
            .select(&time)
            .next()
            .and_then(|t| t.value().attr("datetime"))
            .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
            .map(|d| d.timestamp());
        out.push(SourceChapter {
            source_chapter_id: id.to_string(),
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

fn parse_pages(html: &str) -> Vec<String> {
    let doc = Html::parse_fragment(html);
    let img = Selector::parse("#chapter-images img[src]").expect("static selector");
    doc.select(&img)
        .filter_map(|i| i.value().attr("src"))
        .filter(|u| u.starts_with("https://") && is_safe_external_url(u))
        .map(str::to_string)
        .collect()
}

fn search_url(query: &str) -> String {
    format!("{SITE}/search/data?text={}&{SEARCH_QUERY}", urlencoding::encode(query.trim()))
}

#[derive(Debug, Default, Clone, Copy)]
pub struct WeebCentral;

impl WeebCentral {
    pub fn new() -> Self {
        Self
    }
}

impl MangaSource for WeebCentral {
    fn id(&self) -> &'static str {
        "weebcentral"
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
            let found = parse_search(&get_text(&search_url(term)).await?);
            let names: Vec<&str> = found.iter().map(|m| m.title.as_str()).collect();
            if let Some(i) = find_exact(titles, &names) {
                return Ok(Some(found[i].clone()));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceManga>> {
        let mut found = parse_search(&get_text(&search_url(query)).await?);
        found.truncate(MAX_CANDIDATES);
        Ok(found)
    }

    async fn chapters(
        &self,
        source_manga_id: &str,
        languages: &[String],
    ) -> Result<Vec<SourceChapter>> {
        if !valid_id(source_manga_id) {
            bail!("invalid Weeb Central manga id");
        }
        if !languages.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case("en")) {
            return Ok(Vec::new());
        }
        let html = get_text(&format!("{SITE}/series/{source_manga_id}/full-chapter-list")).await?;
        Ok(parse_chapters(&html))
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        if !valid_id(source_chapter_id) {
            bail!("invalid Weeb Central chapter id");
        }
        let html = get_text(&format!("{SITE}/chapters/{source_chapter_id}/images")).await?;
        Ok(PageList { urls: parse_pages(&html) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = include_str!("../../tests/fixtures/weebcentral_search.html");
    const LIST: &str = include_str!("../../tests/fixtures/weebcentral_chapter_list.html");
    const IMAGES: &str = include_str!("../../tests/fixtures/weebcentral_chapter_images.html");

    #[test]
    fn search_reads_ids_and_titles() {
        let found = parse_search(SEARCH);
        let pairs: Vec<(&str, &str)> =
            found.iter().map(|m| (m.source_manga_id.as_str(), m.title.as_str())).collect();
        assert_eq!(
            pairs,
            [
                ("01J76XYCPSY3C4BNPBRY8JMCBE", "Solo Leveling"),
                ("01J76XYEJVJ5H6AXPYWS4G0CFV", "Solo Leveling (Volume)"),
                ("01J76XYHERFDX1V9X4A032QT6B", "Solo Leveling: Ragnarok"),
            ]
        );
        assert!(parse_search("<div role=\"alert\">No results</div>").is_empty());
    }

    #[test]
    fn only_an_exact_title_is_accepted() {
        let found = parse_search(SEARCH);
        let names: Vec<&str> = found.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(find_exact(&["Solo Leveling".to_string()], &names), Some(0));
        assert_eq!(find_exact(&["Solo".to_string()], &names), None);
    }

    #[test]
    fn chapters_read_plain_chapter_rows_only() {
        let ch = parse_chapters(LIST);
        let nums: Vec<&str> = ch.iter().map(|c| c.number.as_str()).collect();
        assert_eq!(nums, ["200", "199", "198", "350.5"], "season rows and prologues are skipped");
        assert_eq!(ch[0].source_chapter_id, "01J76XZ666GREP4DQDKEP1YDZG");
        assert_eq!(ch[0].language, "en");
        assert_eq!(ch[0].published_at, Some(1_725_728_655));
        assert_eq!(ch[0].group_name, None);
    }

    #[test]
    fn rows_that_differ_only_in_number_format_count_once() {
        let row = |id: &str, n: &str| {
            format!(r#"<a href="/chapters/{id}"><span class="grow"><span>Chapter {n}</span></span></a>"#)
        };
        let html = format!(
            "{}{}",
            row("01J76XYCPSY3C4BNPBRY8JMCBE", "12"),
            row("01J76XYEJVJ5H6AXPYWS4G0CFV", "12.0")
        );
        let parsed = parse_chapters(&html);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].source_chapter_id, "01J76XYCPSY3C4BNPBRY8JMCBE");
    }

    #[test]
    fn labels_need_a_plain_number() {
        assert_eq!(label_number(" Chapter 12 "), Some("12".into()));
        assert_eq!(label_number("Chapter 12.5"), Some("12.5".into()));
        assert_eq!(label_number("S2 - Chapter 12"), None);
        assert_eq!(label_number("Chapter 12.5.1"), None);
        assert_eq!(label_number("Chapter 12."), None);
        assert_eq!(label_number("Prologue 3"), None);
        assert_eq!(label_number("Chapter "), None);
    }

    #[test]
    fn pages_are_the_chapter_images_in_order() {
        let urls = parse_pages(IMAGES);
        assert_eq!(urls.len(), 3);
        assert_eq!(urls[0], "https://hot.planeptune.us/manga/Solo-Leveling/0200-001.png");
        assert!(urls[2].ends_with("0200-003.png"));
        let unsafe_html = r#"<section id="chapter-images"><img src="http://a.com/1.jpg"><img src="https://127.0.0.1/2.jpg"><img src="/static/images/broken_image.jpg"></section>"#;
        assert!(parse_pages(unsafe_html).is_empty());
    }

    #[test]
    fn ids_are_ulids_and_images_need_no_referer() {
        assert!(valid_id("01J76XYCPSY3C4BNPBRY8JMCBE"));
        assert!(!valid_id("01J76XYCPSY3C4BNPBRY8JMCB"));
        assert!(!valid_id("01j76xycpsy3c4bnpbry8jmcbe"));
        assert!(!valid_id("../../../../etc/passwd/xxxx"));
        assert_eq!(image_referer(), None);
        assert!(search_url("a b&c").contains("text=a%20b%26c&"));
    }

    #[tokio::test]
    async fn invalid_ids_error_without_request() {
        let s = WeebCentral::new();
        assert!(s.chapters("../x", &[]).await.is_err());
        assert!(s.pages("a/b").await.is_err());
        assert!(s.chapters("01J76XYCPSY3C4BNPBRY8JMCBE", &["es".to_string()]).await.unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_solo_leveling() {
        let s = WeebCentral::new();
        let m = s
            .find_by_anilist_id(0, &["Solo Leveling".to_string()])
            .await
            .unwrap()
            .expect("found");
        println!("manga: {m:?}");
        let ch = s.chapters(&m.source_manga_id, &["en".to_string()]).await.unwrap();
        println!("chapters: {} first={:?}", ch.len(), ch.first());
        let p = s.pages(&ch[0].source_chapter_id).await.unwrap();
        println!("pages: {} first={:?}", p.urls.len(), p.urls.first());
        assert!(!p.urls.is_empty());
    }
}
