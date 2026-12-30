//! LectorTMO (https://lectortmoo.com): Spanish manga, manhwa and manhua, open JSON API.
//!
//! Search `GET /api/v/mangas?q=<q>`, detail with every chapter `GET /api/v/mangas/<slug>`, pages
//! `GET /api/v/chapters/<slug>`. Images come as `lm://<path>`, which is `<image host>/m/<path>`,
//! and need no `Referer`. It gathers what other Spanish sites publish, so one work can have
//! several entries: `title_match::pick` prefers the longest.

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use serde_json::Value;

use super::http::{Pace, Site};
use super::kind::canonical_number;
use super::source::{Candidate, MangaSource, PageList, SourceChapter};
use crate::scraper_engine::is_safe_external_url;

const API: &str = "https://lectortmoo.com/api/v";
const IMAGES: &str = "https://img.lectortmoo.com/m/";

static HTTP: Site = Site::new("LectorTMO");

fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 250
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Whether `id` is a series id this adapter would accept.
pub(crate) fn validate_series_id(id: &str) -> Result<()> {
    if valid_slug(id) { Ok(()) } else { bail!("invalid LectorTMO id: {id:?}") }
}

#[derive(Debug, Deserialize)]
struct Data<T> {
    data: T,
}

#[derive(Debug, Deserialize)]
struct Entry {
    slug: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    title_en: Option<String>,
    #[serde(default)]
    title_ja: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    release_year: Option<i64>,
    #[serde(default)]
    total_chapters: Option<i64>,
    #[serde(default)]
    chapters: Vec<Chapter>,
}

#[derive(Debug, Deserialize)]
struct Chapter {
    slug: String,
    #[serde(default)]
    number: Value,
    #[serde(default)]
    lang: Option<String>,
    #[serde(default)]
    page_count: Option<i64>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    group_credit: Option<String>,
}

fn parse<T: serde::de::DeserializeOwned>(json: &str, what: &str) -> Result<T> {
    Ok(serde_json::from_str::<Data<T>>(json).map_err(|e| anyhow!("bad LectorTMO {what}: {e}"))?.data)
}

fn to_candidate(entry: Entry) -> Option<Candidate> {
    let clean = |t: Option<String>| t.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    let mut names = [entry.title, entry.title_en, entry.title_ja].into_iter().filter_map(clean);
    valid_slug(&entry.slug).then_some(())?;
    Some(Candidate {
        id: entry.slug,
        title: names.next()?,
        alt_titles: names.collect(),
        kind: entry.kind,
        year: entry.release_year,
        chapters: entry.total_chapters,
        ..Default::default()
    })
}

fn parse_search(json: &str) -> Result<Vec<Candidate>> {
    Ok(parse::<Vec<Entry>>(json, "search")?.into_iter().filter_map(to_candidate).collect())
}

/// Spanish chapters, one per number.
fn parse_chapters(json: &str) -> Result<Vec<SourceChapter>> {
    let mut seen = std::collections::HashSet::new();
    Ok(parse::<Entry>(json, "detail")?
        .chapters
        .into_iter()
        .filter(|c| valid_slug(&c.slug) && c.lang.as_deref().is_none_or(|l| l.starts_with("es")))
        // Listed, but nobody uploaded its pages.
        .filter(|c| c.page_count != Some(0))
        .filter_map(|c| {
            let number = match &c.number {
                Value::String(s) => s.trim().to_string(),
                Value::Number(n) => n.to_string(),
                _ => return None,
            };
            if number.is_empty() || !seen.insert(canonical_number(&number)) {
                return None;
            }
            Some(SourceChapter {
                source_chapter_id: c.slug,
                number,
                language: "es".to_string(),
                group_name: c.group_credit.map(|g| g.trim().to_string()).filter(|g| !g.is_empty()),
                external_url: None,
                published_at: c
                    .published_at
                    .and_then(|d| chrono::DateTime::parse_from_rfc3339(&d).ok())
                    .map(|d| d.timestamp()),
                pages: c.page_count.unwrap_or(0).max(0),
            })
        })
        .collect())
}

#[derive(Debug, Deserialize)]
struct Pages {
    #[serde(default)]
    pages: Vec<String>,
}

fn parse_pages(json: &str) -> Result<Vec<String>> {
    Ok(parse::<Pages>(json, "pages")?
        .pages
        .into_iter()
        .map(|p| p.strip_prefix("lm://").map(|path| format!("{IMAGES}{path}")).unwrap_or(p))
        .filter(|u| u.starts_with("https://") && is_safe_external_url(u))
        .collect())
}

#[derive(Debug, Default, Clone, Copy)]
pub struct LectorTmo;

impl MangaSource for LectorTmo {
    fn id(&self) -> &'static str {
        "lectortmo"
    }

    fn language(&self) -> Option<&'static str> {
        Some("es")
    }

    fn validate_id(&self, id: &str) -> Result<()> {
        validate_series_id(id)
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        let url = format!("{API}/mangas?q={}&per_page=12", urlencoding::encode(query));
        parse_search(&HTTP.get(Pace::Background, "search", &url).await?)
    }

    async fn describe(&self, source_manga_id: &str) -> Result<Option<Candidate>> {
        validate_series_id(source_manga_id)?;
        let json = HTTP.get(Pace::Background, "detail", &format!("{API}/mangas/{source_manga_id}")).await?;
        Ok(to_candidate(parse(&json, "detail")?))
    }

    async fn chapters(&self, source_manga_id: &str, languages: &[String]) -> Result<Vec<SourceChapter>> {
        validate_series_id(source_manga_id)?;
        if !languages.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case("es")) {
            return Ok(Vec::new());
        }
        parse_chapters(&HTTP.get(Pace::Background, "chapters", &format!("{API}/mangas/{source_manga_id}")).await?)
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        if !valid_slug(source_chapter_id) {
            bail!("invalid LectorTMO chapter id");
        }
        let json = HTTP.get(Pace::Reader, "pages", &format!("{API}/chapters/{source_chapter_id}")).await?;
        Ok(PageList { urls: parse_pages(&json)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_reads_type_and_length() {
        let json = r#"{"data":[
            {"slug":"naruto","title":" Naruto ","type":"Manga","total_chapters":722,"adult":false},
            {"slug":"naruto-novela","title":"Naruto (Novela)","type":"Novela","total_chapters":3},
            {"slug":"../x","title":"Bad"},{"slug":"empty","title":null}]}"#;
        let found = parse_search(json).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].title.as_str(), found[0].chapters), ("Naruto", Some(722)));
        assert_eq!(found[1].kind.as_deref(), Some("Novela"));
        assert!(parse_search("<html>").is_err());
    }

    #[test]
    fn chapters_are_spanish_with_pages_and_one_per_number() {
        let json = r#"{"data":{"slug":"x","title":"X","chapters":[
            {"number":"77","slug":"x-77","lang":"es-la","page_count":42,"published_at":"2026-12-16T19:23:23+00:00","group_credit":" Fans "},
            {"number":"77.0","slug":"x-77b","lang":"es"},
            {"number":76.5,"slug":"x-76-5","lang":null,"page_count":null},
            {"number":"76","slug":"x-76","lang":"en"},
            {"number":"75","slug":"x-75","lang":"es","page_count":0}]}}"#;
        let ch = parse_chapters(json).unwrap();
        let rows: Vec<(&str, &str)> = ch.iter().map(|c| (c.number.as_str(), c.source_chapter_id.as_str())).collect();
        assert_eq!(rows, [("77", "x-77"), ("76.5", "x-76-5")]);
        assert_eq!((ch[0].group_name.as_deref(), ch[0].pages, ch[0].published_at), (Some("Fans"), 42, Some(1_797_449_003)));
    }

    #[test]
    fn pages_resolve_the_sites_own_scheme() {
        let json = r#"{"data":{"pages":["lm://a/ch1/001.webp","https://api.example.com/2.webp","http://a.com/3.webp","https://10.0.0.1/4.webp"]}}"#;
        assert_eq!(
            parse_pages(json).unwrap(),
            ["https://img.lectortmoo.com/m/a/ch1/001.webp", "https://api.example.com/2.webp"]
        );
    }
}
