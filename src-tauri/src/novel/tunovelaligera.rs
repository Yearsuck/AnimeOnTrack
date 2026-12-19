//! TuNovelaLigera (https://tunovelaligera.com): Spanish fan translations of light novels,
//! a WordPress site with the Madara theme.
//!
//! Search `GET /?s=<q>&post_type=wp-manga` (rows `.c-tabs-item__content .post-title a` ->
//! `/novelas/<slug>/`), the chapter list is `POST /novelas/<slug>/ajax/chapters/` (HTML,
//! `li.wp-manga-chapter`, newest first, grouped under `li.parent` volumes), and a chapter
//! is `GET /novelas/<slug>/<volume>/<chapter>/` with its text in `.reading-content`.
//! A novel id is the slug; a chapter id is the path after `/novelas/` (without slashes at
//! the ends). The site has no chapter numbers: they are the 1-based position, oldest first.
//! The page CSS hides a class off-screen (`left: -9999px`) that the site may fill with
//! anti-copy text; [`hidden_classes`] drops it.

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use scraper::{ElementRef, Html, Selector};

use super::net::{build_client, send_text, Pacer};
use super::source::{
    search_terms, ChapterText, NovelSource, SourceNovel, SourceNovelChapter, MAX_CANDIDATES,
};
use super::text::{collapse, extract, hidden_classes};
use crate::dates::parse_spanish_date;
use crate::manga::title_match::find_exact;

const BASE: &str = "https://tunovelaligera.com";
const MAX_SEARCH_TITLES: usize = 2;

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| build_client("TuNovelaLigera"));
static PACER: Pacer = Pacer::new(Duration::from_millis(1000));

fn sel(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|e| panic!("bad selector {css}: {e}"))
}

fn seg_ok(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 200
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub(crate) fn valid_novel_id(id: &str) -> bool {
    seg_ok(id)
}

/// `<slug>/<chapter>` or `<slug>/<volume>/<chapter>`.
pub(crate) fn valid_chapter_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('/').collect();
    (2..=3).contains(&parts.len()) && parts.iter().all(|p| seg_ok(p))
}

/// The path after `/novelas/` of a link of this site, without slashes at the ends.
fn novel_path(href: &str) -> Option<String> {
    let path = href.strip_prefix(BASE).unwrap_or(href);
    let path = path.split(['?', '#']).next()?.strip_prefix("/novelas/")?;
    Some(path.trim_matches('/').to_string()).filter(|p| !p.is_empty())
}

fn parse_search(html: &str) -> Vec<SourceNovel> {
    let doc = Html::parse_document(html);
    let link = sel(".c-tabs-item__content .post-title a");
    doc.select(&link)
        .filter_map(|a| {
            let slug = novel_path(a.value().attr("href")?)?;
            if !valid_novel_id(&slug) {
                return None;
            }
            let title = collapse(&a.text().collect::<String>());
            (!title.is_empty()).then_some(SourceNovel { source_novel_id: slug, title })
        })
        .collect()
}

/// "Overlord LN" is the novel "Overlord": the site tags light novels with a trailing LN.
fn without_ln(title: &str) -> String {
    let t = title.trim();
    let lower = t.to_lowercase();
    for suffix in [" (ln)", " ln"] {
        if let (true, Some(head)) = (lower.ends_with(suffix), t.get(..t.len().saturating_sub(suffix.len()))) {
            return head.trim_end().to_string();
        }
    }
    t.to_string()
}

fn volume_label(text: &str) -> Option<String> {
    let t = collapse(text);
    let rest = t.strip_prefix("Volumen").or_else(|| t.strip_prefix("Volume")).map(str::trim).unwrap_or(&t);
    Some(rest.to_string()).filter(|r| !r.is_empty())
}

/// The volume list item (`li.parent`) a chapter sits in, as its label.
fn volume_of(chapter: ElementRef) -> Option<String> {
    let parent = chapter
        .ancestors()
        .filter_map(ElementRef::wrap)
        .find(|e| e.value().name() == "li" && e.value().classes().any(|c| c == "parent"))?;
    let label = parent.select(&sel("a")).next()?;
    volume_label(&label.text().collect::<String>())
}

fn parse_chapters(html: &str) -> Vec<SourceNovelChapter> {
    let doc = Html::parse_fragment(html);
    let item = sel("li.wp-manga-chapter");
    let link = sel("a");
    let date = sel(".chapter-release-date i");
    let mut rows: Vec<SourceNovelChapter> = Vec::new();
    // The site lists the newest first, volume by volume: reversed, it is reading order.
    for li in doc.select(&item).collect::<Vec<_>>().into_iter().rev() {
        let Some(a) = li.select(&link).next() else { continue };
        let Some(id) = a.value().attr("href").and_then(novel_path) else { continue };
        if !valid_chapter_id(&id) || rows.iter().any(|c| c.source_chapter_id == id) {
            continue;
        }
        let title = collapse(&a.text().collect::<String>());
        let published_at = li
            .select(&date)
            .next()
            .and_then(|d| parse_spanish_date(&collapse(&d.text().collect::<String>())))
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .map(|dt| dt.and_utc().timestamp());
        rows.push(SourceNovelChapter {
            source_chapter_id: id,
            number: (rows.len() + 1).to_string(),
            title: Some(title).filter(|t| !t.is_empty()),
            volume: volume_of(li),
            published_at,
        });
    }
    rows
}

fn parse_text(html: &str) -> Result<ChapterText> {
    let hidden = hidden_classes(html);
    let hidden: Vec<&str> = hidden.iter().map(String::as_str).collect();
    let doc = Html::parse_document(html);
    let body = doc
        .select(&sel(".reading-content .text-left"))
        .next()
        .or_else(|| doc.select(&sel(".reading-content")).next())
        .ok_or_else(|| anyhow!("TuNovelaLigera chapter has no text"))?;
    let mut text = extract(body, &hidden);
    text.heading = doc
        .select(&sel("#chapter-heading"))
        .next()
        .map(|h| collapse(&h.text().collect::<String>()))
        .filter(|h| !h.is_empty());
    if text.paragraphs.is_empty() {
        bail!("TuNovelaLigera chapter text is empty");
    }
    Ok(text)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct TuNovelaLigera;

impl NovelSource for TuNovelaLigera {
    fn id(&self) -> &'static str {
        "tunovelaligera"
    }

    async fn find(&self, titles: &[String]) -> Result<Option<SourceNovel>> {
        for term in search_terms(titles, MAX_SEARCH_TITLES) {
            let url = format!("{BASE}/?s={}&post_type=wp-manga", urlencoding::encode(term));
            let found = parse_search(&send_text("TuNovelaLigera", &PACER, || CLIENT.get(&url)).await?);
            let names: Vec<String> = found.iter().map(|n| without_ln(&n.title)).collect();
            if let Some(i) = find_exact(titles, &names) {
                return Ok(Some(found[i].clone()));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>> {
        let url = format!("{BASE}/?s={}&post_type=wp-manga", urlencoding::encode(query.trim()));
        let mut found = parse_search(&send_text("TuNovelaLigera", &PACER, || CLIENT.get(&url)).await?);
        found.truncate(MAX_CANDIDATES);
        Ok(found)
    }

    async fn chapters(&self, source_novel_id: &str) -> Result<Vec<SourceNovelChapter>> {
        if !valid_novel_id(source_novel_id) {
            bail!("invalid TuNovelaLigera novel id");
        }
        let url = format!("{BASE}/novelas/{source_novel_id}/ajax/chapters/");
        let html = send_text("TuNovelaLigera", &PACER, || CLIENT.post(&url)).await?;
        Ok(parse_chapters(&html))
    }

    async fn text(&self, source_chapter_id: &str) -> Result<ChapterText> {
        if !valid_chapter_id(source_chapter_id) {
            bail!("invalid TuNovelaLigera chapter id");
        }
        let url = format!("{BASE}/novelas/{source_chapter_id}/");
        parse_text(&send_text("TuNovelaLigera", &PACER, || CLIENT.get(&url)).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = include_str!("../../tests/fixtures/novel_tnl_search.html");
    const CHAPTERS: &str = include_str!("../../tests/fixtures/novel_tnl_chapters.html");
    const CHAPTER: &str = include_str!("../../tests/fixtures/novel_tnl_chapter.html");

    #[test]
    fn search_rows_give_the_slug_without_the_query_string() {
        let found = parse_search(SEARCH);
        let pairs: Vec<(&str, &str)> =
            found.iter().map(|n| (n.source_novel_id.as_str(), n.title.as_str())).collect();
        assert_eq!(pairs, [("silver-overlord", "Silver Overlord"), ("overlord-ln", "Overlord LN")]);
    }

    #[test]
    fn a_trailing_ln_tag_does_not_stop_an_exact_match() {
        let names: Vec<String> = parse_search(SEARCH).iter().map(|n| without_ln(&n.title)).collect();
        assert_eq!(find_exact(&["Overlord".to_string()], &names), Some(1));
        assert_eq!(find_exact(&["Silver".to_string()], &names), None);
        assert_eq!(without_ln("Gate (LN)"), "Gate");
        assert_eq!(without_ln("Online"), "Online");
    }

    #[test]
    fn chapters_are_reversed_into_reading_order_with_volume_and_date() {
        let ch = parse_chapters(CHAPTERS);
        let ids: Vec<&str> = ch.iter().map(|c| c.source_chapter_id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "overlord-ln/volumen-7/capitulo-5-epilogo",
                "overlord-ln/volumen-7/palabras-final",
                "overlord-ln/volumen-8/historia-2-2-parte-4",
                "overlord-ln/volumen-8/historia-2-3-palabras-fnales",
            ]
        );
        assert_eq!(ch[0].number, "1");
        assert_eq!(ch[3].number, "4");
        assert_eq!(ch[0].title.as_deref(), Some("Capítulo 5 - Epilogo"));
        assert_eq!(ch[0].volume.as_deref(), Some("7"));
        assert_eq!(ch[3].volume.as_deref(), Some("8"));
        // 2018-09-03 00:00 UTC
        assert_eq!(ch[0].published_at, Some(1_535_932_800));
    }

    #[test]
    fn chapter_text_drops_the_hidden_poison_image_and_script() {
        let t = parse_text(CHAPTER).unwrap();
        assert_eq!(t.heading.as_deref(), Some("Overlord LN - Palabras final"));
        assert_eq!(t.paragraphs.len(), 4);
        assert_eq!(t.paragraphs[0], "Palabras Finales");
        assert!(t.paragraphs.iter().all(|p| !p.contains("sponsor") && !p.contains("alert")));
    }

    #[test]
    fn ids_are_checked_before_any_request() {
        assert!(valid_novel_id("overlord-ln"));
        assert!(!valid_novel_id("a/b"));
        assert!(valid_chapter_id("a/b"));
        assert!(valid_chapter_id("a/b/c"));
        assert!(!valid_chapter_id("a"));
        assert!(!valid_chapter_id("a/../c"));
        assert!(!valid_chapter_id("a/b/c/d"));
        assert!(!valid_novel_id("%2e%2e"));
        assert!(!valid_chapter_id("a/%2e%2e"));
    }

    #[test]
    fn links_of_other_sites_are_not_novel_paths() {
        assert_eq!(novel_path("https://tunovelaligera.com/novelas/a/b/").as_deref(), Some("a/b"));
        assert_eq!(novel_path("https://tunovelaligera.com/otra/a/"), None);
        assert_eq!(novel_path("javascript:void(0)"), None);
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_overlord() {
        let s = TuNovelaLigera;
        let n = s.find(&["Overlord".to_string()]).await.unwrap().expect("found");
        let ch = s.chapters(&n.source_novel_id).await.unwrap();
        println!("{} chapters, first {:?}", ch.len(), ch.first());
        let t = s.text(&ch[0].source_chapter_id).await.unwrap();
        assert!(!t.paragraphs.is_empty());
    }
}
