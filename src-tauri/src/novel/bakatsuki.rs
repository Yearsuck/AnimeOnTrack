//! Baka-Tsuki (https://www.baka-tsuki.org/project): fan translations of Japanese light
//! novels, a MediaWiki. English.
//!
//! Search `api.php?action=query&list=search&srsearch=<q>&srnamespace=0`; a project page is
//! read with `action=parse&prop=wikitext`: each `===Volume N ...===` heading is followed by
//! bullets linking one wiki page per chapter (`[[Hyouka:Volume 1 Chapter 1|1 - Letter]]`),
//! and a chapter's text is `action=parse&prop=text` of that page. A volume without chapter
//! bullets but with a `[[X|Full Text]]` link in its heading is one chapter (the whole
//! volume page). Projects marked abandoned/licensed have the volumes without links and so
//! no chapters: that is reported as an empty list. Chapters are numbered 1.. in project
//! order (the wiki has no numbering of its own); `volume` carries the volume number.
//! Side stories outside a `Volume` heading are not listed.

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde_json::Value;

use super::net::{build_client, send_text, Pacer};
use super::source::{
    status_error, ChapterText, NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter, MAX_CANDIDATES,
};
use super::text::extract;

const API: &str = "https://www.baka-tsuki.org/project/api.php";
const MAX_QUERIES: usize = 3;

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| build_client("Baka-Tsuki"));
static PACER: Pacer = Pacer::new(Duration::from_millis(700));

async fn api_get(query: &str) -> Result<Value> {
    let url = format!("{API}?{query}&format=json&formatversion=2");
    let body = send_text("Baka-Tsuki", &PACER, || CLIENT.get(&url)).await?;
    let json: Value = serde_json::from_str(&body).map_err(|e| anyhow!("bad Baka-Tsuki answer: {e}"))?;
    if let Some(err) = json.get("error") {
        return Err(api_error(err));
    }
    Ok(json)
}

/// The error of a MediaWiki `error` object: a page that does not exist is a 404.
fn api_error(err: &Value) -> anyhow::Error {
    let code = err.get("code").and_then(Value::as_str).unwrap_or("error");
    let message = format!("Baka-Tsuki {code}");
    if code == "missingtitle" {
        return status_error(reqwest::StatusCode::NOT_FOUND, format!("{message} (404)"));
    }
    anyhow!(message)
}

/// A wiki page title we are willing to put in a query: no markup, bounded.
pub(crate) fn valid_id(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty()
        && id.chars().count() <= 200
        && !id.chars().any(|c| c.is_control() || "<>[]{}|#\\".contains(c))
}

/// Pages of the main namespace that look like a novel project.
fn parse_search(json: &str) -> Result<Vec<SourceNovel>> {
    let root: Value = serde_json::from_str(json).map_err(|e| anyhow!("bad Baka-Tsuki search: {e}"))?;
    Ok(root
        .pointer("/query/search")
        .and_then(Value::as_array)
        .map(|hits| {
            hits.iter()
                .filter(|h| h.get("ns").and_then(Value::as_i64) == Some(0))
                .filter_map(|h| h.get("title").and_then(Value::as_str))
                .filter(|t| valid_id(t))
                .map(|t| SourceNovel { source_novel_id: t.to_string(), title: t.to_string() })
                .collect()
        })
        .unwrap_or_default())
}

/// Text of `[[target|label]]` links in `line`, in order. External links are ignored.
fn wiki_links(line: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else { break };
        let inner = &after[..end];
        let (target, label) = inner.split_once('|').unwrap_or((inner, inner));
        out.push((target.trim().to_string(), label.trim().to_string()));
        rest = &after[end + 2..];
    }
    out
}

/// "Volume 12.5 - Title" or "Volume 3: Title" gives "12.5"; anything else `None`.
fn volume_number(heading: &str) -> Option<String> {
    let text = heading.trim().trim_start_matches(['\'', ' ']);
    let rest = text.strip_prefix("Volume").or_else(|| text.strip_prefix("volume"))?;
    let digits: String = rest.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let digits = digits.trim_end_matches('.');
    (!digits.is_empty()).then(|| digits.to_string())
}

fn is_page_target(target: &str) -> bool {
    let lower = target.to_lowercase();
    valid_id(target)
        && !["file:", "image:", "category:", "media:", "special:", "template:", "talk:"]
            .iter()
            .any(|p| lower.starts_with(p))
        && !lower.contains("illustration")
        && !lower.contains("registration")
}

/// Chapters of a project page, from its wikitext.
fn parse_chapters(wikitext: &str) -> Vec<SourceNovelChapter> {
    let mut out: Vec<SourceNovelChapter> = Vec::new();
    let mut volume: Option<(String, Option<String>)> = None; // (number, full text page)
    let mut had_chapter = false;
    let close = |volume: &mut Option<(String, Option<String>)>, had: bool, out: &mut Vec<SourceNovelChapter>| {
        if let Some((number, Some(full))) = volume.take() {
            if !had && !out.iter().any(|c| c.source_chapter_id == full) {
                let n = out.len() + 1;
                out.push(SourceNovelChapter {
                    source_chapter_id: full,
                    number: n.to_string(),
                    title: Some(format!("Volume {number}")),
                    volume: Some(number),
                    published_at: None,
                });
            }
        }
    };
    for line in wikitext.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('=') && trimmed.ends_with('=') && trimmed.len() > 2 {
            close(&mut volume, had_chapter, &mut out);
            had_chapter = false;
            let title = trimmed.trim_matches('=').trim();
            if let Some(number) = volume_number(title) {
                let full = wiki_links(title)
                    .into_iter()
                    .find(|(t, l)| l.eq_ignore_ascii_case("full text") && is_page_target(t))
                    .map(|(t, _)| t);
                volume = Some((number, full));
            }
            continue;
        }
        let Some((number, _)) = volume.as_ref() else { continue };
        if !trimmed.trim_start_matches([':', ' ']).starts_with('*') {
            continue;
        }
        for (target, label) in wiki_links(trimmed) {
            if !is_page_target(&target) || out.iter().any(|c| c.source_chapter_id == target) {
                continue;
            }
            had_chapter = true;
            let n = out.len() + 1;
            out.push(SourceNovelChapter {
                source_chapter_id: target,
                number: n.to_string(),
                title: Some(label).filter(|l| !l.is_empty()),
                volume: Some(number.clone()),
                published_at: None,
            });
        }
    }
    close(&mut volume, had_chapter, &mut out);
    out
}

fn parse_wikitext(json: &str) -> Result<String> {
    let root: Value = serde_json::from_str(json).map_err(|e| anyhow!("bad Baka-Tsuki page: {e}"))?;
    root.pointer("/parse/wikitext")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| anyhow!("Baka-Tsuki page has no wikitext"))
}

fn parse_text(json: &str) -> Result<ChapterText> {
    let root: Value = serde_json::from_str(json).map_err(|e| anyhow!("bad Baka-Tsuki page: {e}"))?;
    let html = root
        .pointer("/parse/text")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("Baka-Tsuki page has no text"))?;
    let doc = scraper::Html::parse_fragment(html);
    Ok(extract(doc.root_element(), &[]))
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BakaTsuki;

impl NovelSource for BakaTsuki {
    fn id(&self) -> &'static str {
        "bakatsuki"
    }

    fn language(&self) -> &'static str {
        "en"
    }

    fn valid_novel_id(&self, id: &str) -> bool {
        valid_id(id)
    }

    fn valid_chapter_id(&self, id: &str) -> bool {
        valid_id(id)
    }

    async fn find(&self, query: &NovelQuery) -> Result<Option<SourceNovel>> {
        for term in query.queries(MAX_QUERIES) {
            let json = api_get(&format!(
                "action=query&list=search&srnamespace=0&srlimit=10&srsearch={}",
                urlencoding::encode(&term)
            ))
            .await?;
            let found = parse_search(&json.to_string())?;
            if let Some(novel) = query.pick(&found).into_iter().next() {
                return Ok(Some(novel));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>> {
        let json = api_get(&format!(
            "action=query&list=search&srnamespace=0&srlimit=10&srsearch={}",
            urlencoding::encode(query.trim())
        ))
        .await?;
        let mut found = parse_search(&json.to_string())?;
        found.truncate(MAX_CANDIDATES);
        Ok(found)
    }

    async fn chapters(&self, source_novel_id: &str, _: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>> {
        if !valid_id(source_novel_id) {
            bail!("invalid Baka-Tsuki page");
        }
        let json = api_get(&format!(
            "action=parse&prop=wikitext&redirects=1&page={}",
            urlencoding::encode(source_novel_id)
        ))
        .await?;
        Ok(parse_chapters(&parse_wikitext(&json.to_string())?))
    }

    async fn text(&self, source_chapter_id: &str) -> Result<Vec<NamedText>> {
        if !valid_id(source_chapter_id) {
            bail!("invalid Baka-Tsuki page");
        }
        let json = api_get(&format!(
            "action=parse&prop=text&redirects=1&disableeditsection=1&page={}",
            urlencoding::encode(source_chapter_id)
        ))
        .await?;
        Ok(vec![(source_chapter_id.to_string(), parse_text(&json.to_string())?)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::novel::source::is_not_found;

    const SEARCH: &str = include_str!("../../tests/fixtures/novel_baka_search.json");
    const PROJECT: &str = include_str!("../../tests/fixtures/novel_baka_project.json");
    const CHAPTER: &str = include_str!("../../tests/fixtures/novel_baka_chapter.json");

    #[test]
    fn search_lists_main_namespace_pages() {
        let found = parse_search(SEARCH).unwrap();
        assert!(!found.is_empty());
        assert!(found.iter().any(|n| n.title == "Hyouka"));
        assert!(found.iter().all(|n| n.source_novel_id == n.title));
        assert_eq!(NovelQuery::new(0, vec!["Hyouka".into()]).pick(&found)[0].title, "Hyouka");
    }

    #[test]
    fn a_project_page_gives_chapters_in_volume_order() {
        let chapters = parse_chapters(&parse_wikitext(PROJECT).unwrap());
        let ids: Vec<&str> = chapters.iter().map(|c| c.source_chapter_id.as_str()).collect();
        // Volume 1: nine chapters and the afterword; Volume 2 skips its illustrations page;
        // the Updates bullets and the registration link are not chapters.
        assert_eq!(chapters.len(), 10 + 3 + 1);
        assert_eq!(ids[0], "Hyouka:Volume 1 Chapter 1");
        assert_eq!(ids[9], "Hyouka:Volume 1 Afterword");
        assert_eq!(ids[10], "Hyouka:Volume 2 Chapter 0");
        assert!(!ids.iter().any(|i| i.contains("Illustrations") || i.contains("Registration")));
        assert_eq!(chapters[0].number, "1");
        assert_eq!(chapters[0].title.as_deref(), Some("1 - Letter from Benares"));
        assert_eq!(chapters[0].volume.as_deref(), Some("1"));
        assert_eq!(chapters[10].volume.as_deref(), Some("2"));
        assert_eq!(chapters[12].number, "13");
    }

    #[test]
    fn a_volume_with_only_a_full_text_link_is_one_chapter() {
        let chapters = parse_chapters(&parse_wikitext(PROJECT).unwrap());
        let last = chapters.last().unwrap();
        assert_eq!(last.source_chapter_id, "Hyouka:Volume 7");
        assert_eq!(last.title.as_deref(), Some("Volume 7"));
        assert_eq!(last.volume.as_deref(), Some("7"));
    }

    #[test]
    fn an_abandoned_project_without_links_has_no_chapters() {
        let wiki = "{{Abandoned}}\n==The series==\n\n===Volume 1: The Undead King ===\n===Volume 2: The Dark Warrior ===\n";
        assert!(parse_chapters(wiki).is_empty());
    }

    #[test]
    fn volume_numbers_are_read_from_headings() {
        assert_eq!(volume_number("Volume 1 - Hyouka").as_deref(), Some("1"));
        assert_eq!(volume_number("Volume 3: X").as_deref(), Some("3"));
        assert_eq!(volume_number("Volume 12.5").as_deref(), Some("12.5"));
        assert_eq!(volume_number("Short Stories"), None);
        assert_eq!(volume_number("Volume"), None);
    }

    #[test]
    fn chapter_text_keeps_paragraphs_and_drops_the_nav_table() {
        let text = parse_text(CHAPTER).unwrap();
        assert_eq!(text.heading.as_deref(), Some("1 - Letter from Banaras"));
        assert_eq!(text.paragraphs[0], "Dear Houtarou,");
        assert!(text.paragraphs.len() > 10);
        assert!(text.paragraphs.iter().all(|p| !p.contains("Return to") && !p.contains('<')));
        assert_eq!(text.paragraphs.last().map(String::as_str), Some("Tomoe"));
    }

    #[test]
    fn a_missing_page_is_not_found() {
        let missing = serde_json::json!({"code": "missingtitle", "info": "x"});
        assert!(is_not_found(&api_error(&missing)));
        let other = serde_json::json!({"code": "badtitle"});
        assert!(!is_not_found(&api_error(&other)));
    }

    #[test]
    fn markup_is_refused_in_ids() {
        assert!(valid_id("Hyouka:Volume 1 Chapter 1"));
        assert!(!valid_id("a|b"));
        assert!(!valid_id("[[x]]"));
        assert!(!valid_id(""));
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_hyouka() {
        let s = BakaTsuki;
        let n = s.find(&NovelQuery::new(0, vec!["Hyouka".into()])).await.unwrap().expect("found");
        let ch = s.chapters(&n.source_novel_id, &[]).await.unwrap();
        println!("{} chapters, first {:?}", ch.len(), ch.first());
        let (_, t) = s.text(&ch[0].source_chapter_id).await.unwrap().remove(0);
        println!("{:?} {} paragraphs", t.heading, t.paragraphs.len());
        assert!(!t.paragraphs.is_empty());
    }
}
