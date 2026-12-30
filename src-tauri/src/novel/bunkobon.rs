//! Bunkobon (https://bunkobon.moe): an archive of Japanese light novels, official English and
//! fan translations, with a public API meant for clients (`/api/documentation`).
//!
//! `POST /api/catalog/match` finds a series by its AniList id; `GET /api/series?id&lang` lists
//! its volumes; `GET /api/reader-epub?id&lang` is a volume as an EPUB (10 to 40 MB, mostly
//! pictures). EPUBs are limited to a burst of 5 and then one every 10 seconds, so only the
//! volume being read is fetched and each chapter row is a whole volume, with its chapters as
//! sections of the text. `lang` is `en` (official) or `ut` (fan translation).
//!
//! A novel id is `<lang>/<series id>`, a chapter id `<lang>/<book id>`.

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde_json::Value;

use super::net::{build_client, read_bytes, send, send_text, Pacer};
use super::source::{is_not_found, NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter, MAX_CANDIDATES};
use super::text::{collapse, volume_number};

const BASE: &str = "https://bunkobon.moe";
const SITE: &str = "Bunkobon";
const MAX_EPUB_BYTES: usize = 120 * 1024 * 1024;
/// A volume over a slow line; the client's own timeout is for pages.
pub const EPUB_TIMEOUT: Duration = Duration::from_secs(180);
const LANGS: [&str; 2] = ["en", "ut"];

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| build_client(SITE));
static PACER: Pacer = Pacer::new(Duration::from_millis(400));
/// Its own pace, inside the documented one after the burst.
static EPUB_PACER: Pacer = Pacer::new(Duration::from_secs(2));

pub(crate) fn valid_id(id: &str) -> bool {
    id.split_once('/').is_some_and(|(lang, n)| {
        LANGS.contains(&lang) && !n.is_empty() && n.len() <= 12 && n.bytes().all(|b| b.is_ascii_digit())
    })
}

fn json(body: &str) -> Result<Value> {
    serde_json::from_str(body).map_err(|e| anyhow!("bad Bunkobon answer: {e}"))
}

/// An id the API gives as a number or as a string.
fn id_of(v: &Value) -> Option<String> {
    let id = v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_string))?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

async fn series(lang: &str, id: &str) -> Result<Value> {
    let url = format!("{BASE}/api/series?id={id}&lang={lang}");
    json(&send_text(SITE, &PACER, || CLIENT.get(&url)).await?)
}

/// The series id of the first match, with its title.
fn parse_match(json: &Value) -> Option<(String, String)> {
    let hit = json.get("matches")?.get(0)?;
    if hit.get("matched").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let series = hit.get("series")?;
    Some((id_of(series.get("id")?)?, collapse(series.get("title")?.as_str()?)))
}

fn parse_catalog(json: &Value) -> Vec<SourceNovel> {
    json.get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let lang = i.get("lang").and_then(Value::as_str).filter(|l| LANGS.contains(l))?;
            let title = collapse(i.get("title")?.as_str()?);
            let id = id_of(i.get("ranobedbId")?)?;
            (!title.is_empty()).then(|| SourceNovel { source_novel_id: format!("{lang}/{id}"), title })
        })
        .collect()
}

fn parse_volumes(lang: &str, json: &Value) -> Vec<SourceNovelChapter> {
    let mut out: Vec<SourceNovelChapter> = Vec::new();
    for book in json.get("books").and_then(Value::as_array).into_iter().flatten() {
        let Some(id) = book.get("id").and_then(id_of) else { continue };
        let title = book.get("title").and_then(Value::as_str).map(collapse).filter(|t| !t.is_empty());
        out.push(SourceNovelChapter {
            source_chapter_id: format!("{lang}/{id}"),
            number: (out.len() + 1).to_string(),
            volume: title.as_deref().and_then(volume_number),
            title,
            published_at: None,
        });
    }
    out
}

async fn search_catalog(query: &str) -> Result<Vec<SourceNovel>> {
    let url = format!("{BASE}/api/catalog?exclude_cat=jp&limit=20&q={}", urlencoding::encode(query.trim()));
    Ok(parse_catalog(&json(&send_text(SITE, &PACER, || CLIENT.get(&url)).await?)?))
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Bunkobon;

impl NovelSource for Bunkobon {
    fn id(&self) -> &'static str {
        "bunkobon"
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

    fn text_timeout(&self) -> Duration {
        // A whole EPUB with its pictures.
        EPUB_TIMEOUT
    }

    /// Fetching the next chapter ahead is cheap: not for a source that limits big downloads.
    fn can_prefetch(&self) -> bool {
        false
    }

    async fn find(&self, query: &NovelQuery) -> Result<Option<SourceNovel>> {
        let url = format!("{BASE}/api/catalog/match");
        let title = query.titles.first().cloned().unwrap_or_default();
        let body = serde_json::json!({ "entries": [{ "anilistId": query.anilist_id, "title": title }] });
        let answer = json(&send_text(SITE, &PACER, || CLIENT.post(&url).json(&body)).await?)?;
        if let Some((id, title)) = parse_match(&answer) {
            // The match does not say in which languages; it may exist only in Japanese.
            for lang in LANGS {
                match series(lang, &id).await {
                    Ok(found) => {
                        // The API may match by title alone: another AniList id is another work.
                        let other = found.get("anilist_id").and_then(Value::as_i64).is_some_and(|a| a != query.anilist_id);
                        if other && query.matcher.check(&title).is_none() {
                            break;
                        }
                        if !parse_volumes(lang, &found).is_empty() {
                            return Ok(Some(SourceNovel { source_novel_id: format!("{lang}/{id}"), title }));
                        }
                    }
                    Err(e) if is_not_found(&e) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        for term in query.queries(2) {
            if let Some(found) = query.pick(&search_catalog(&term).await?).into_iter().next() {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>> {
        let mut found = search_catalog(query).await?;
        found.truncate(MAX_CANDIDATES);
        for novel in &mut found {
            if novel.source_novel_id.starts_with("ut/") {
                novel.title.push_str(" (fan translation)");
            }
        }
        Ok(found)
    }

    async fn chapters(&self, source_novel_id: &str, _: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>> {
        if !valid_id(source_novel_id) {
            bail!("invalid Bunkobon series id");
        }
        let (lang, id) = source_novel_id.split_once('/').unwrap_or_default();
        Ok(parse_volumes(lang, &series(lang, id).await?))
    }

    async fn text(&self, source_chapter_id: &str) -> Result<Vec<NamedText>> {
        if !valid_id(source_chapter_id) {
            bail!("invalid Bunkobon volume id");
        }
        let (lang, id) = source_chapter_id.split_once('/').unwrap_or_default();
        let url = format!("{BASE}/api/reader-epub?id={id}&lang={lang}");
        let make = || CLIENT.get(&url).timeout(EPUB_TIMEOUT);
        let bytes = send(SITE, &EPUB_PACER, make, |resp| read_bytes(resp, MAX_EPUB_BYTES)).await?;
        let text = tauri::async_runtime::spawn_blocking(move || super::epub::read_book(&bytes))
            .await
            .map_err(|e| anyhow!("Bunkobon volume: {e}"))??;
        Ok(vec![(source_chapter_id.to_string(), text)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_match_gives_the_series_and_a_miss_nothing() {
        let hit = serde_json::json!({ "matches": [{ "matched": true, "series": { "id": "3336", "lang": "en", "title": "Mushoku Tensei" } }] });
        assert_eq!(parse_match(&hit), Some(("3336".into(), "Mushoku Tensei".into())));
        assert_eq!(parse_match(&serde_json::json!({ "matches": [{ "matched": false }] })), None);
        assert_eq!(parse_match(&serde_json::json!({})), None);
    }

    #[test]
    fn every_volume_is_one_row() {
        let json = serde_json::json!({ "books": [{ "id": 12020, "title": "Mushoku Tensei Vol. 1" }, { "id": "12", "title": "Extra Book" }] });
        let rows = parse_volumes("en", &json);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].source_chapter_id.as_str(), rows[0].volume.as_deref()), ("en/12020", Some("1")));
        assert_eq!((rows[1].number.as_str(), rows[1].volume.as_deref()), ("2", None));
    }

    #[test]
    fn raw_japanese_is_not_offered() {
        let json = serde_json::json!({ "items": [
            { "lang": "jp", "ranobedbId": 1, "title": "日本語" }, { "lang": "ut", "ranobedbId": 2, "title": "Hyouka" } ] });
        let found = parse_catalog(&json);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].source_novel_id, "ut/2");
    }

    #[test]
    fn ids_are_checked_before_any_request() {
        assert!(valid_id("en/12020"));
        assert!(!valid_id("jp/1"));
        assert!(!valid_id("en/1&x=2"));
        assert!(!valid_id("12020"));
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_mushoku_tensei() {
        let s = Bunkobon;
        let n = s.find(&NovelQuery::new(85470, vec!["Mushoku Tensei".into()])).await.unwrap().expect("found");
        let ch = s.chapters(&n.source_novel_id, &[]).await.unwrap();
        let t = s.text(&ch[0].source_chapter_id).await.unwrap();
        println!("{n:?} {} volumes, {} paragraphs, {:?}", ch.len(), t[0].1.paragraphs.len(), t[0].1.sections);
    }
}
