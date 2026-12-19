//! Mangapill (https://mangapill.com): English, carries manhwa. Server-rendered, no API.
//!
//! Search is `GET /search?q=<q>` (cards linking to `/manga/<id>/<slug>`), the series page lists
//! chapters in `div#chapters` as `/chapters/<id>-<n>/<slug>`, and the reader page carries the
//! images in `img.js-page[data-src]`. The image CDN answers 403 without
//! `Referer: https://mangapill.com/`, see [`image_referer`]. The slug in a URL is only cosmetic
//! (the site redirects to the canonical one) but ids keep it to save that redirect.
//!
//! A hit is accepted only through [`find_exact`] against the AniList titles (the card's
//! subtitle counts as an alternative name); entries typed `novel` are never matched.
//! Rows read `Chapter <n>` or, for series with a fan translation next to the official one,
//! `Group 2 Chapter <n>`: when a number comes from both, the plain row wins. The site gives
//! no dates and no page count.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use scraper::{ElementRef, Html, Selector};

use super::http::{read_capped, BodyError, MAX_BODY_BYTES};
use super::kind::canonical_number;
use super::source::{status_error, MAX_CANDIDATES, MangaSource, PageList, SourceChapter, SourceManga};
use super::title_match::find_exact;
use crate::retry::{retry_with_hint, RetryPolicy};
use crate::scraper_engine::is_safe_external_url;

const SITE: &str = "https://mangapill.com";
const REFERER: &str = "https://mangapill.com/";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MIN_GAP: Duration = Duration::from_millis(500);
const MAX_SEARCH_TITLES: usize = 2;
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"));

/// The image CDN answers 403 without this `Referer`.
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
        .expect("failed to build reqwest client for Mangapill")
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
                .map_err(|e| E::Retry(anyhow!("Mangapill request failed: {e}")))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                return Err(E::Retry(anyhow!("Mangapill HTTP {status}")));
            }
            if !status.is_success() {
                return Err(E::Fatal(status_error(status, format!("Mangapill HTTP {status}"))));
            }
            read_capped(resp, MAX_BODY_BYTES).await.map_err(|e| match e {
                BodyError::Read(_) => E::Retry(anyhow!("failed reading Mangapill response: {e}")),
                BodyError::TooLarge(_) => E::Fatal(anyhow!("Mangapill {e}")),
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

struct Candidate {
    manga: SourceManga,
    /// Subtitle under the title, usually an alternative name.
    alt: Option<String>,
    /// The type badge: manga, manhwa, manhua, novel...
    kind: Option<String>,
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
    let badge = Selector::parse("div.bg-purple-500").expect("static selector");
    let mut out: Vec<Candidate> = Vec::new();
    for a in doc.select(&link) {
        let id = a.value().attr("href").and_then(|h| h.strip_prefix("/manga/")).unwrap_or("");
        if !valid_series(id) || out.iter().any(|c| c.manga.source_manga_id == id) {
            continue;
        }
        let name = a.select(&title).next().map(text_of).unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let alt_name = a.select(&alt).next().map(text_of).filter(|t| !t.is_empty());
        let kind = a
            .parent()
            .and_then(ElementRef::wrap)
            .and_then(|card| card.select(&badge).next().map(text_of))
            .map(|k| k.to_lowercase());
        out.push(Candidate {
            manga: SourceManga { source_manga_id: id.to_string(), title: name },
            alt: alt_name,
            kind,
        });
    }
    out
}

/// The candidate whose title or subtitle equals an AniList title, never a novel.
fn pick_match(found: &[Candidate], titles: &[String]) -> Option<SourceManga> {
    found.iter().filter(|c| c.kind.as_deref() != Some("novel")).find_map(|c| {
        let names: Vec<&str> = std::iter::once(c.manga.title.as_str()).chain(c.alt.as_deref()).collect();
        find_exact(titles, &names).map(|_| c.manga.clone())
    })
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
        match out.iter_mut().find(|c| canonical_number(&c.number) == canonical_number(&chapter.number)) {
            Some(held) if held.group_name.is_some() && chapter.group_name.is_none() => *held = chapter,
            Some(_) => {}
            None => out.push(chapter),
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

impl Mangapill {
    pub fn new() -> Self {
        Self
    }
}

impl MangaSource for Mangapill {
    fn id(&self) -> &'static str {
        "mangapill"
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
            if let Some(hit) = pick_match(&found, titles) {
                return Ok(Some(hit));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceManga>> {
        let mut found: Vec<SourceManga> =
            parse_search(&get_text(&search_url(query)).await?).into_iter().map(|c| c.manga).collect();
        found.truncate(MAX_CANDIDATES);
        Ok(found)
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
        let html = get_text(&format!("{SITE}/manga/{source_manga_id}")).await?;
        Ok(parse_chapters(&html))
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        if !valid_chapter(source_chapter_id) {
            bail!("invalid Mangapill chapter id");
        }
        let html = get_text(&format!("{SITE}/chapters/{source_chapter_id}")).await?;
        Ok(PageList { urls: parse_pages(&html) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = include_str!("../../tests/fixtures/mangapill_search.html");
    const SERIES: &str = include_str!("../../tests/fixtures/mangapill_series.html");
    const CHAPTER: &str = include_str!("../../tests/fixtures/mangapill_chapter.html");

    #[test]
    fn search_reads_ids_titles_alternatives_and_kind() {
        let found = parse_search(SEARCH);
        let ids: Vec<&str> = found.iter().map(|c| c.manga.source_manga_id.as_str()).collect();
        assert_eq!(
            ids,
            ["2/one-piece", "3258/one-piece-digital-colored-comics", "3259/one-piece-party", "8136/solo-leveling-novel"]
        );
        assert_eq!(found[0].manga.title, "One Piece");
        assert_eq!(found[0].kind.as_deref(), Some("manga"));
        assert_eq!(found[3].alt.as_deref(), Some("Solo Leveling Official Light Novel"));
        assert_eq!(found[3].kind.as_deref(), Some("novel"));
    }

    #[test]
    fn only_an_exact_non_novel_title_is_accepted() {
        let found = parse_search(SEARCH);
        let hit = pick_match(&found, &["One Piece".to_string()]).unwrap();
        assert_eq!(hit.source_manga_id, "2/one-piece");
        assert_eq!(pick_match(&found, &["One".to_string()]), None);
        assert_eq!(
            pick_match(&found, &["Solo Leveling Novel".to_string()]),
            None,
            "a novel is never matched"
        );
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
        assert_eq!(image_referer(), Some("https://mangapill.com/"));
        assert_eq!(search_url("a b"), "https://mangapill.com/search?q=a%20b");
    }

    #[tokio::test]
    async fn invalid_ids_error_without_request() {
        let s = Mangapill::new();
        assert!(s.chapters("../x", &[]).await.is_err());
        assert!(s.pages("a/b").await.is_err());
        assert!(s.chapters("2/one-piece", &["es".to_string()]).await.unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_one_piece() {
        let s = Mangapill::new();
        let m = s.find_by_anilist_id(0, &["One Piece".to_string()]).await.unwrap().expect("found");
        println!("manga: {m:?}");
        let ch = s.chapters(&m.source_manga_id, &["en".to_string()]).await.unwrap();
        println!("chapters: {} first={:?}", ch.len(), ch.first());
        let p = s.pages(&ch[0].source_chapter_id).await.unwrap();
        println!("pages: {} first={:?}", p.urls.len(), p.urls.first());
        assert!(!p.urls.is_empty());
    }
}
