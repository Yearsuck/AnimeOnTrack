//! ManhwaWeb (https://manhwaweb.com): Spanish manhwa/manga/manhua, open JSON API.
//!
//! Search `GET /manhwa/library?buscar=<q>&page=0`, detail `GET /manhwa/see/<real_id>`,
//! pages `GET /chapters/see_new/<real_id>-<chapter>_<version>`. The image host
//! (img1mw.xyz) answers 403 without `Referer: https://manhwaweb.com/`, see [`MangaSource::image_referer`].
//! Hits go through `title_match::pick`.
//!
//! A chapter id is the reader slug `<real_id>-<chapter>_<version>`: it carries everything
//! the pages endpoint needs. When a chapter has several versions the first one is used.

use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use serde_json::Value;

use super::http::{Pace, Site};
use super::source::{Candidate, MangaSource, PageList, SourceChapter};
use crate::scraper_engine::is_safe_external_url;

const API_BASE: &str = "https://api.manhwaweb.com";
const REFERER: &str = "https://manhwaweb.com/";

static HTTP: Site = Site::new("ManhwaWeb");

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
    #[serde(default, rename = "_tipo")]
    kind: Option<String>,
    #[serde(default, rename = "_numero_cap")]
    chapters: Option<f64>,
}

/// Every search hit, under its real name or else its Spanish one.
fn parse_search(json: &str) -> Result<Vec<Candidate>> {
    let lib: Library = serde_json::from_str(json).map_err(|e| anyhow!("bad ManhwaWeb search: {e}"))?;
    Ok(lib
        .data
        .into_iter()
        .filter(|item| valid_id(&item.real_id))
        .filter_map(|item| {
            let mut names = [item.the_real_name, item.name_esp]
                .into_iter()
                .flatten()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty());
            Some(Candidate {
                id: item.real_id,
                title: names.next()?,
                alt_titles: names.collect(),
                kind: item.kind,
                chapters: item.chapters.map(|n| n as i64),
                ..Default::default()
            })
        })
        .collect())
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
    // The links of a renamed entry still have its first id, but the pages endpoint wants the
    // current one.
    let first_id = root.get("_id").and_then(Value::as_str).unwrap_or(real_id);
    let own_slug = |slug: &str| {
        let rest = [real_id, first_id].iter().find_map(|id| slug.strip_prefix(id).filter(|s| s.starts_with('-')))?;
        Some(format!("{real_id}{rest}"))
    };
    let mut out: Vec<SourceChapter> = Vec::new();
    for ch in list {
        let Some(number) = ch.get("chapter").and_then(chapter_number) else { continue };
        let Some(version) = ch.get("versions").and_then(Value::as_array).and_then(|v| v.first()) else {
            continue;
        };
        let link = version
            .get("link")
            .and_then(Value::as_str)
            .and_then(|l| l.rsplit('/').next())
            .unwrap_or("");
        let Some(slug) = own_slug(link).filter(|s| valid_id(s)) else { continue };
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
            source_chapter_id: slug,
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

impl MangaSource for ManhwaWeb {
    fn id(&self) -> &'static str {
        "manhwaweb"
    }

    fn language(&self) -> Option<&'static str> {
        Some("es")
    }

    fn validate_id(&self, id: &str) -> Result<()> {
        validate_series_id(id)
    }

    /// The page images need this `Referer` (403 without it). The caller sends it on every
    /// image request for this source.
    fn image_referer(&self) -> Option<&'static str> {
        Some(REFERER)
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        let url = format!("{API_BASE}/manhwa/library?buscar={}&page=0", urlencoding::encode(query));
        parse_search(&HTTP.get(Pace::Background, "search", &url).await?)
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
        let json = HTTP.get(Pace::Background, "chapters", &format!("{API_BASE}/manhwa/see/{source_manga_id}")).await?;
        parse_chapters(&json, source_manga_id)
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        if !valid_id(source_chapter_id) {
            bail!("invalid ManhwaWeb chapter id");
        }
        let json = HTTP.get(Pace::Reader, "pages", &format!("{API_BASE}/chapters/see_new/{source_chapter_id}")).await?;
        Ok(PageList { urls: parse_pages(&json)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manga::source::Wanted;
    use crate::manga::title_match::pick;

    #[test]
    fn candidates_use_the_real_name_else_the_spanish_one_and_skip_bad_ids() {
        let json = r#"{"data":[
            {"real_id":"a-1","the_real_name":" Real ","name_esp":"Esp"},
            {"real_id":"b-2","the_real_name":null,"name_esp":"Solo esp"},
            {"real_id":"../x","the_real_name":"Bad"},
            {"real_id":"c-3"}]}"#;
        let found = parse_search(json).unwrap();
        let pairs: Vec<(&str, &str)> = found.iter().map(|m| (m.id.as_str(), m.title.as_str())).collect();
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
    fn search_reads_names_type_and_chapter_count() {
        let found = parse_search(SEARCH).unwrap();
        let titles = |t: &str| Wanted { titles: vec![t.into()], ..Default::default() };
        assert_eq!(pick(&titles("Kagurabachi"), &found).unwrap().id, "kagurabachi_1708925356257");
        assert_eq!(pick(&titles("Kagura"), &found), None);
        assert_eq!(found[0].chapters, Some(3));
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
    fn a_renamed_entry_reads_under_its_current_id() {
        let json = r#"{"_id":"vinland_saga_16995","real_id":"vinlandsaga188","chapters":[
            {"chapter":1,"versions":[{"link":"https://manhwaweb.com/leer/vinland_saga_16995-1_01"}]}]}"#;
        assert_eq!(parse_chapters(json, "vinlandsaga188").unwrap()[0].source_chapter_id, "vinlandsaga188-1_01");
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
        assert_eq!(ManhwaWeb.image_referer(), Some("https://manhwaweb.com/"));
    }

    #[tokio::test]
    async fn invalid_ids_error_without_request() {
        let s = ManhwaWeb;
        assert!(s.chapters("../x", &[]).await.is_err());
        assert!(s.pages("a/b").await.is_err());
        assert!(s.chapters("kagurabachi_1", &["en".to_string()]).await.unwrap().is_empty());
    }
}
