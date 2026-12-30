//! Atsumaru (atsu.moe) as a `MangaSource`: plain JSON, no auth, English chapters.
//!
//! Search is the site's Typesense endpoint, chapters come from `/api/manga/allChapters`
//! and page images from `/api/read/chapter`. Hits carry the AniList id for
//! part of the catalogue, and otherwise go through `title_match::pick`.
//!
//! The `MangaSource::pages` trait method only receives a chapter id, but the reader
//! endpoint also needs the manga id, so `source_chapter_id` is `"<mangaId>~<chapterId>"`. `~` is outside the id alphabet
//! and legal in a file name (the page cache uses the chapter id as a directory).

use std::collections::HashMap;
use anyhow::{anyhow, Result};
use serde::Deserialize;

use super::http::{Pace, Site};
use super::source::{Candidate, MangaSource, PageList, SourceChapter};
use crate::scraper_engine::is_safe_external_url;

const SITE_BASE: &str = "https://atsu.moe";
const CDN_BASE: &str = "https://cdn.atsu.moe";

static HTTP: Site = Site::new("Atsumaru");

pub(crate) fn validate_id(id: &str) -> Result<()> {
    if !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        Ok(())
    } else {
        Err(anyhow!("invalid Atsumaru id: {id:?}"))
    }
}

fn search_url(title: &str) -> String {
    format!(
        "{SITE_BASE}/collections/manga/documents/search?q={}&query_by=title,englishTitle,otherNames&limit=10",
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
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    chapter_count: Option<i64>,
}

pub(crate) fn parse_search(body: &str) -> Result<Vec<Candidate>> {
    let parsed: SearchResponse =
        serde_json::from_str(body).map_err(|e| anyhow!("invalid Atsumaru search JSON: {e}"))?;
    Ok(parsed
        .hits
        .into_iter()
        .map(|h| h.document)
        .map(|d| Candidate {
            id: d.id,
            title: d.title,
            alt_titles: d.english_title.into_iter().chain(d.other_names).collect(),
            kind: d.medium.filter(|m| m.eq_ignore_ascii_case("novel")).or(d.kind),
            chapters: d.chapter_count,
            ..Default::default()
        })
        .collect())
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

// Atsumaru page images are served from the CDN without a `Referer` check.
impl MangaSource for AtsumaruSource {
    fn id(&self) -> &'static str {
        "atsumaru"
    }

    fn language(&self) -> Option<&'static str> {
        Some("en")
    }

    fn validate_id(&self, id: &str) -> Result<()> {
        validate_id(id)
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        parse_search(&HTTP.get(Pace::Background, "search", &search_url(query)).await?)
    }

    async fn chapters(&self, source_manga_id: &str, languages: &[String]) -> Result<Vec<SourceChapter>> {
        validate_id(source_manga_id)?;
        let url = format!("{SITE_BASE}/api/manga/allChapters?mangaId={source_manga_id}");
        let body = HTTP.get(Pace::Background, "chapters", &url).await?;
        parse_chapters(&body, source_manga_id, languages)
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        let (manga_id, chapter_id) = source_chapter_id
            .split_once('~')
            .ok_or_else(|| anyhow!("Atsumaru chapter id must be <mangaId>~<chapterId>"))?;
        validate_id(manga_id)?;
        validate_id(chapter_id)?;
        let url = format!("{SITE_BASE}/api/read/chapter?mangaId={manga_id}&chapterId={chapter_id}");
        parse_pages(&HTTP.get(Pace::Reader, "pages", &url).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manga::source::Wanted;
    use crate::manga::title_match::pick;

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
        let id = |title: &str| pick(&Wanted { titles: vec![title.into()], ..Default::default() }, &hits).map(|c| c.id.as_str());
        assert_eq!(id("カグラバチ"), Some("Q5Mqy"));
        assert_eq!(id("Kagurabachi Side"), None);
        assert_eq!(id("kagurabachi side story"), Some("zzzzz"));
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
        assert_eq!(AtsumaruSource.image_referer(), None);
    }
}
