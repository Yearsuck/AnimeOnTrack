//! LibRead (https://libread.com): a large English library of translated web and light novels.
//!
//! Search is `POST /search` (`searchkey=<q>`, rows `h3.tit a`). The novel page `/libread/<slug>`
//! carries the original language and forty chapters (`#idData`); the next forty are at
//! `/libread/<slug>/<page>`, listed by `#indexselect`. A chapter page holds its text in
//! `#article`. AniList's novels are all Japanese, so an entry of another language is refused:
//! the site also hosts fan fiction and Chinese novels under the same names.
//!
//! A novel id is the slug, a chapter id `<slug>/<chapter>`. Chapters are numbered by position.

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{bail, Result};
use scraper::{Html, Selector};

use super::matching::Confidence;
use super::net::{build_client, send_text, Pacer};
use super::source::{ChapterText, NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter, MAX_CANDIDATES};
use super::text::{collapse, extract};

const BASE: &str = "https://libread.com";
const SITE: &str = "LibRead";
const MAX_QUERIES: usize = 3;
/// Entries of one title worth opening to compare.
const MAX_OPENED: usize = 3;
/// Pages of forty chapters.
const MAX_LIST_PAGES: usize = 60;

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| build_client(SITE));
static PACER: Pacer = Pacer::new(Duration::from_millis(350));

fn sel(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|e| panic!("bad selector {css}: {e}"))
}

fn slug_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 250 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub(crate) fn valid_novel_id(id: &str) -> bool {
    slug_ok(id)
}

pub(crate) fn valid_chapter_id(id: &str) -> bool {
    id.split_once('/').is_some_and(|(novel, chapter)| slug_ok(novel) && slug_ok(chapter))
}

async fn get(path: &str) -> Result<String> {
    let url = format!("{BASE}/libread/{path}");
    send_text(SITE, &PACER, || CLIENT.get(&url)).await
}

async fn search_site(query: &str) -> Result<Vec<SourceNovel>> {
    let url = format!("{BASE}/search");
    let html = send_text(SITE, &PACER, || CLIENT.post(&url).form(&[("searchkey", query)])).await?;
    Ok(parse_search(&html))
}

fn parse_search(html: &str) -> Vec<SourceNovel> {
    let doc = Html::parse_document(html);
    doc.select(&sel("h3.tit a"))
        .filter_map(|a| {
            let slug = a.value().attr("href")?.strip_prefix("/libread/")?;
            let title = collapse(a.value().attr("title").unwrap_or(&a.text().collect::<String>()));
            (slug_ok(slug) && !title.is_empty()).then(|| SourceNovel { source_novel_id: slug.to_string(), title })
        })
        .collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Page {
    /// The page names a language that is not Japanese.
    foreign: bool,
    /// Pages of the chapter list.
    pages: usize,
    /// Chapters in the whole list.
    total: usize,
    chapters: Vec<SourceNovelChapter>,
}

fn parse_page(slug: &str, html: &str) -> Page {
    let doc = Html::parse_document(html);
    let foreign = doc
        .select(&sel(r#".item [title="Original Language"] + .right"#))
        .next()
        .map(|e| collapse(&e.text().collect::<String>()).to_lowercase())
        .is_some_and(|l| !l.is_empty() && !l.contains("japan"));
    let ranges: Vec<String> = doc.select(&sel("#indexselect option")).map(|o| o.text().collect::<String>()).collect();
    let prefix = format!("/libread/{slug}/");
    let chapters: Vec<SourceNovelChapter> = doc
        .select(&sel("#idData a"))
        .filter_map(|a| {
            let chapter = a.value().attr("href")?.strip_prefix(&prefix)?;
            slug_ok(chapter).then(|| SourceNovelChapter {
                source_chapter_id: format!("{slug}/{chapter}"),
                number: String::new(),
                title: Some(collapse(&a.text().collect::<String>())).filter(|t| !t.is_empty()),
                volume: None,
                published_at: None,
            })
        })
        .collect();
    let last = ranges.last().and_then(|r| r.rsplit('.').next()?.trim().parse().ok()).unwrap_or(chapters.len());
    Page { foreign, pages: ranges.len().max(1), total: last, chapters }
}

fn parse_text(html: &str) -> Result<ChapterText> {
    let doc = Html::parse_document(html);
    let Some(body) = doc.select(&sel("#article")).next() else { bail!("LibRead chapter has no text") };
    let mut text = extract(body, &["reader-ad-skip"]);
    if text.heading.is_none() {
        text.heading = doc
            .select(&sel("span.chapter"))
            .next()
            .map(|t| collapse(&t.text().collect::<String>()))
            .filter(|t| !t.is_empty());
    }
    if text.paragraphs.is_empty() {
        bail!("LibRead chapter text is empty");
    }
    Ok(text)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct LibRead;

impl NovelSource for LibRead {
    fn id(&self) -> &'static str {
        "libread"
    }

    fn language(&self) -> &'static str {
        "en"
    }

    fn valid_novel_id(&self, id: &str) -> bool {
        valid_novel_id(id)
    }

    fn valid_chapter_id(&self, id: &str) -> bool {
        valid_chapter_id(id)
    }

    async fn find(&self, query: &NovelQuery) -> Result<Option<SourceNovel>> {
        let mut opened: Vec<String> = Vec::new();
        // The site can hold several versions of one novel: the exact title, else the longest.
        let mut best: Option<((bool, usize), SourceNovel)> = None;
        for term in query.queries(MAX_QUERIES) {
            for novel in query.pick(&search_site(&term).await?) {
                if opened.contains(&novel.source_novel_id) || opened.len() >= MAX_OPENED {
                    continue;
                }
                opened.push(novel.source_novel_id.clone());
                let page = parse_page(&novel.source_novel_id, &get(&novel.source_novel_id).await?);
                if page.foreign || page.total == 0 {
                    continue;
                }
                let exact = query.matcher.check(&novel.title) == Some(Confidence::Exact);
                if best.as_ref().is_none_or(|(rank, _)| (exact, page.total) > *rank) {
                    best = Some(((exact, page.total), novel));
                }
            }
            if best.is_some() {
                break;
            }
        }
        Ok(best.map(|(_, n)| n))
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>> {
        let mut found = search_site(query.trim()).await?;
        found.truncate(MAX_CANDIDATES);
        Ok(found)
    }

    async fn chapters(&self, source_novel_id: &str, _: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>> {
        if !valid_novel_id(source_novel_id) {
            bail!("invalid LibRead novel id");
        }
        let first = parse_page(source_novel_id, &get(source_novel_id).await?);
        let mut out = first.chapters;
        for page in 2..=first.pages.min(MAX_LIST_PAGES) {
            let more = parse_page(source_novel_id, &get(&format!("{source_novel_id}/{page}")).await?).chapters;
            for chapter in more {
                if !out.iter().any(|c| c.source_chapter_id == chapter.source_chapter_id) {
                    out.push(chapter);
                }
            }
        }
        for (i, chapter) in out.iter_mut().enumerate() {
            chapter.number = (i + 1).to_string();
        }
        Ok(out)
    }

    async fn text(&self, source_chapter_id: &str) -> Result<Vec<NamedText>> {
        if !valid_chapter_id(source_chapter_id) {
            bail!("invalid LibRead chapter id");
        }
        Ok(vec![(source_chapter_id.to_string(), parse_text(&get(source_chapter_id).await?)?)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOVEL: &str = include_str!("../../tests/fixtures/novel_libread_novel.html");

    #[test]
    fn search_rows_give_slug_and_title() {
        let html = r#"<h3 class="tit"><a href="/libread/m-full-version-1" title="M full version">M</a></h3>
            <h3 class="tit"><span></span> Genres</h3><h3 class="tit"><a href="/other/x" title="X">X</a></h3>"#;
        let found = parse_search(html);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].source_novel_id.as_str(), found[0].title.as_str()), ("m-full-version-1", "M full version"));
    }

    #[test]
    fn the_novel_page_gives_language_length_and_its_forty_chapters_only() {
        let page = parse_page("mushoku-tensei-full-version-120828", NOVEL);
        assert!(!page.foreign);
        assert_eq!((page.pages, page.total), (7, 277));
        // The "latest chapters" box above the list is not part of it.
        let ids: Vec<&str> = page.chapters.iter().map(|c| c.source_chapter_id.as_str()).collect();
        assert_eq!(
            ids,
            ["mushoku-tensei-full-version-120828/chapter-01", "mushoku-tensei-full-version-120828/chapter-02"]
        );
        assert!(parse_page("x", &NOVEL.replace("Japanese Novel", "Chinese Novel")).foreign);
        assert!(!parse_page("x", "<html></html>").foreign, "an unnamed language is not a refusal");
    }

    #[test]
    fn the_text_drops_the_ad_boxes() {
        let html = r#"<div class="txt"><div id="article"><h4>Chapter 1: A</h4><p> One.</p><div class="reader-ad-skip skiptranslate"><div>Ad text</div></div><p>Two.</p></div></div>"#;
        let t = parse_text(html).unwrap();
        assert_eq!(t.heading.as_deref(), Some("Chapter 1: A"));
        assert_eq!(t.paragraphs, ["One.", "Two."]);
        assert!(parse_text("<html></html>").is_err());
    }

    #[test]
    fn ids_are_checked_before_any_request() {
        assert!(valid_novel_id("overlord-1"));
        assert!(!valid_novel_id("../x"));
        assert!(valid_chapter_id("overlord-1/chapter-01"));
        assert!(!valid_chapter_id("overlord-1"));
        assert!(!valid_chapter_id("a/b/c"));
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_mushoku_tensei() {
        let s = LibRead;
        let q = NovelQuery::new(
            85470,
            vec!["Mushoku Tensei: Jobless Reincarnation".into(), "Mushoku Tensei: Isekai Ittara Honki Dasu".into()],
        );
        let n = s.find(&q).await.unwrap().expect("found");
        let ch = s.chapters(&n.source_novel_id, &[]).await.unwrap();
        let t = s.text(&ch[0].source_chapter_id).await.unwrap();
        println!("{n:?} {} chapters, {:?} {} paragraphs", ch.len(), t[0].1.heading, t[0].1.paragraphs.len());
        assert!(ch.len() > 200);
    }
}
