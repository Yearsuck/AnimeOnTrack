//! ReadNovelFull (https://readnovelfull.com): English web novels and translated light novels.
//!
//! Search `GET /novel-list/search?keyword=<q>` (rows `h3.novel-title a` -> `/<slug>.html`),
//! the novel page carries `#rating[data-novel-id]`, the whole chapter list is
//! `GET /ajax/chapter-archive?novelId=<id>` (`ul.list-chapter li a`), and a chapter page
//! holds its text in `#chr-content`. A novel id is the slug; a chapter id is
//! `<slug>/<chapter-slug>` (the URL path without `.html`). Chapters are numbered by the
//! "Chapter N" in their title, else by position.

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use scraper::{Html, Selector};

use super::net::{build_client, send_text, Pacer};
use super::source::{
    format_number, ChapterText, NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter, MAX_CANDIDATES,
};
use super::text::{collapse, extract};

const BASE: &str = "https://readnovelfull.com";
const MAX_QUERIES: usize = 3;

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| build_client("ReadNovelFull"));
static PACER: Pacer = Pacer::new(Duration::from_millis(800));

fn sel(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|e| panic!("bad selector {css}: {e}"))
}

fn slug_ok(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 200
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

pub(crate) fn valid_novel_id(id: &str) -> bool {
    slug_ok(id)
}

pub(crate) fn valid_chapter_id(id: &str) -> bool {
    id.split_once('/').is_some_and(|(novel, chapter)| slug_ok(novel) && slug_ok(chapter))
}

async fn get(path: &str) -> Result<String> {
    let url = format!("{BASE}{path}");
    send_text("ReadNovelFull", &PACER, || CLIENT.get(&url)).await
}

fn parse_search(html: &str) -> Vec<SourceNovel> {
    let doc = Html::parse_document(html);
    let link = sel("h3.novel-title a");
    doc.select(&link)
        .filter_map(|a| {
            let slug = a.value().attr("href")?.strip_prefix('/')?.strip_suffix(".html")?;
            if !slug_ok(slug) {
                return None;
            }
            let title = collapse(&a.text().collect::<String>());
            let title = if title.is_empty() { a.value().attr("title").map(collapse)? } else { title };
            (!title.is_empty()).then(|| SourceNovel { source_novel_id: slug.to_string(), title })
        })
        .collect()
}

fn parse_novel_id(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    let id = doc.select(&sel("#rating[data-novel-id]")).next()?.value().attr("data-novel-id")?.to_string();
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && id.len() <= 12).then_some(id)
}

/// The number after "chapter" in a title ("Chapter 12.5 - X" gives 12.5).
fn number_in_title(title: &str) -> Option<f64> {
    let lower = title.to_lowercase();
    let at = lower.find("chapter")? + "chapter".len();
    let rest = lower[at..].trim_start_matches(|c: char| !c.is_ascii_digit() && (c.is_whitespace() || c == '-' || c == ':' || c == '.'));
    let mut digits = String::new();
    for c in rest.chars() {
        if c.is_ascii_digit() || (c == '.' && !digits.contains('.')) {
            digits.push(c);
        } else {
            break;
        }
    }
    digits.trim_end_matches('.').parse::<f64>().ok().filter(|n| n.is_finite() && *n >= 0.0)
}

fn parse_archive(html: &str) -> Vec<SourceNovelChapter> {
    let doc = Html::parse_fragment(html);
    let link = sel("ul.list-chapter li a");
    let mut out: Vec<SourceNovelChapter> = Vec::new();
    for (index, a) in doc.select(&link).enumerate() {
        let Some(path) = a.value().attr("href").and_then(|h| h.strip_prefix('/')).and_then(|h| h.strip_suffix(".html"))
        else {
            continue;
        };
        if !valid_chapter_id(path) || out.iter().any(|c| c.source_chapter_id == path) {
            continue;
        }
        let title = {
            let t = collapse(&a.text().collect::<String>());
            if t.is_empty() { a.value().attr("title").map(collapse).unwrap_or_default() } else { t }
        };
        let used = |n: &str, out: &[SourceNovelChapter]| out.iter().any(|c| c.number == n);
        let parsed = number_in_title(&title).map(format_number).filter(|n| !used(n, &out));
        // Never drop a chapter for a number clash: fall back to a unique one.
        let number = parsed.unwrap_or_else(|| {
            let mut n = (index + 1).to_string();
            let mut k = 0;
            while used(&n, &out) {
                k += 1;
                n = format!("{}.{k}", index + 1);
            }
            n
        });
        out.push(SourceNovelChapter {
            source_chapter_id: path.to_string(),
            number,
            title: Some(title).filter(|t| !t.is_empty()),
            volume: None,
            published_at: None,
        });
    }
    out
}

fn parse_text(html: &str) -> Result<ChapterText> {
    let doc = Html::parse_document(html);
    let body = doc.select(&sel("#chr-content")).next().ok_or_else(|| anyhow!("ReadNovelFull chapter has no text"))?;
    let mut text = extract(body, &[]);
    text.heading = doc
        .select(&sel(".chr-title"))
        .next()
        .map(|t| collapse(&t.text().collect::<String>()))
        .filter(|t| !t.is_empty())
        .or(text.heading);
    if text.paragraphs.is_empty() {
        bail!("ReadNovelFull chapter text is empty");
    }
    Ok(text)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ReadNovelFull;

impl NovelSource for ReadNovelFull {
    fn id(&self) -> &'static str {
        "readnovelfull"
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
        for term in query.queries(MAX_QUERIES) {
            let found = parse_search(&get(&format!("/novel-list/search?keyword={}", urlencoding::encode(&term))).await?);
            if let Some(novel) = query.pick(&found).into_iter().next() {
                return Ok(Some(novel));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>> {
        let mut found =
            parse_search(&get(&format!("/novel-list/search?keyword={}", urlencoding::encode(query.trim()))).await?);
        found.truncate(MAX_CANDIDATES);
        Ok(found)
    }

    async fn chapters(&self, source_novel_id: &str, _: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>> {
        if !valid_novel_id(source_novel_id) {
            bail!("invalid ReadNovelFull novel id");
        }
        let page = get(&format!("/{source_novel_id}.html")).await?;
        let id = parse_novel_id(&page).ok_or_else(|| anyhow!("ReadNovelFull novel page has no id"))?;
        Ok(parse_archive(&get(&format!("/ajax/chapter-archive?novelId={id}")).await?))
    }

    async fn text(&self, source_chapter_id: &str) -> Result<Vec<NamedText>> {
        if !valid_chapter_id(source_chapter_id) {
            bail!("invalid ReadNovelFull chapter id");
        }
        let text = parse_text(&get(&format!("/{source_chapter_id}.html")).await?)?;
        Ok(vec![(source_chapter_id.to_string(), text)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = include_str!("../../tests/fixtures/novel_rnf_search.html");
    const NOVEL: &str = include_str!("../../tests/fixtures/novel_rnf_novel.html");
    const ARCHIVE: &str = include_str!("../../tests/fixtures/novel_rnf_archive.html");
    const CHAPTER: &str = include_str!("../../tests/fixtures/novel_rnf_chapter.html");

    #[test]
    fn search_rows_give_slug_and_title() {
        let found = parse_search(SEARCH);
        assert_eq!(found.len(), 3);
        assert_eq!(found[1].source_novel_id, "silver-overlord-v1");
        assert_eq!(found[1].title, "Silver Overlord");
        let pick = |t: &str| NovelQuery::new(0, vec![t.into()]).pick(&found);
        assert_eq!(pick("silver overlord")[0], found[1]);
        assert!(pick("Overlord").is_empty());
    }

    #[test]
    fn the_novel_id_comes_from_the_rating_block() {
        assert_eq!(parse_novel_id(NOVEL).as_deref(), Some("417"));
        assert_eq!(parse_novel_id("<html></html>"), None);
        assert_eq!(parse_novel_id(r#"<div id="rating" data-novel-id="4;x"></div>"#), None);
    }

    #[test]
    fn the_archive_is_numbered_by_title_then_position() {
        let ch = parse_archive(ARCHIVE);
        let nums: Vec<&str> = ch.iter().map(|c| c.number.as_str()).collect();
        assert_eq!(nums, ["1", "2", "3", "4", "4.5", "6"]);
        assert_eq!(ch[0].source_chapter_id, "silver-overlord/chapter-1-i-am-liqiang");
        assert_eq!(ch[0].title.as_deref(), Some("Chapter 1 I am Liqiang"));
        assert_eq!(ch[5].source_chapter_id, "silver-overlord/prologue-the-start");
    }

    #[test]
    fn a_number_clash_keeps_the_chapter_with_a_unique_number() {
        let html = r#"<ul class="list-chapter"><li><a href="/n/chapter-1.html">Chapter 1</a></li>
            <li><a href="/n/chapter-1-b.html">Chapter 1 again</a></li><li><a href="/n/extra.html">Extra</a></li></ul>"#;
        let ch = parse_archive(html);
        assert_eq!(ch.len(), 3);
        let mut nums: Vec<&str> = ch.iter().map(|c| c.number.as_str()).collect();
        nums.sort();
        nums.dedup();
        assert_eq!(nums.len(), 3);
    }

    #[test]
    fn titles_give_their_chapter_number() {
        assert_eq!(number_in_title("Chapter 12 - The End"), Some(12.0));
        assert_eq!(number_in_title("Chapter 12.5: Extra"), Some(12.5));
        assert_eq!(number_in_title("Chapter: 7"), Some(7.0));
        assert_eq!(number_in_title("Prologue"), None);
        assert_eq!(number_in_title("Chapter Zero"), None);
    }

    #[test]
    fn chapter_text_is_plain_paragraphs_without_scripts_images_or_ads() {
        let t = parse_text(CHAPTER).unwrap();
        assert_eq!(t.heading.as_deref(), Some("Chapter 1 I am Liqiang"));
        assert_eq!(t.paragraphs.len(), 5);
        assert!(t.paragraphs[0].starts_with("It was seven o'clock at night\u{2014}exactly dinner time."));
        assert!(t.paragraphs.iter().all(|p| !p.contains("evil") && !p.contains('<')));
    }

    #[test]
    fn ids_are_checked_before_any_request() {
        assert!(valid_novel_id("silver-overlord-v1"));
        assert!(!valid_novel_id("../x"));
        assert!(valid_chapter_id("a/chapter-1.x"));
        assert!(!valid_chapter_id("a/b/c"));
        assert!(!valid_chapter_id("a"));
        assert!(!valid_chapter_id("a/.."));
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_silver_overlord() {
        let s = ReadNovelFull;
        let n = s.search("silver overlord").await.unwrap();
        println!("{n:?}");
        let ch = s.chapters("silver-overlord-v1", &[]).await.unwrap();
        println!("{} chapters", ch.len());
        let (_, t) = s.text(&ch[0].source_chapter_id).await.unwrap().remove(0);
        assert!(!t.paragraphs.is_empty());
    }
}
