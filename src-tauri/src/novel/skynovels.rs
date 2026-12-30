//! SkyNovels (https://www.skynovels.net): Spanish translations of light and web novels, over
//! the JSON API its own site uses.
//!
//! `GET /api/novels?&q&limit=100&page=<n>` is the catalogue (about 760 novels, 8 pages) with
//! the original titles in `nvl_titlealternative`; `GET /api/novel/<id>/reading?&q` lists the
//! volumes and their chapters; `GET /api/novel-chapter/<id>` is the text, in Markdown.
//! Chapters reserved for paying members (`isVip`) are left out.
//!
//! A novel id is `<id>`, a chapter id the chapter's own number. The site restarts its
//! numbering, so chapters are numbered by position.

use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use serde_json::Value;

use super::matching::Confidence;
use super::net::{build_client, send_text, Pacer};
use super::source::{
    status_error, ChapterText, NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter, MAX_CANDIDATES,
};
use super::text::collapse;

const API: &str = "https://api.skynovels.net/api";
const SITE: &str = "SkyNovels";
const CATALOG_TTL: Duration = Duration::from_secs(12 * 60 * 60);
const MAX_PAGES: i64 = 30;

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| build_client(SITE));
static PACER: Pacer = Pacer::new(Duration::from_millis(300));
static CATALOG: Mutex<Option<(Instant, Arc<Vec<Entry>>)>> = Mutex::new(None);

#[derive(Debug, Clone)]
struct Entry {
    id: String,
    title: String,
    alternative: String,
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 10 && id.bytes().all(|b| b.is_ascii_digit())
}

async fn get(path: &str) -> Result<Value> {
    let url = format!("{API}{path}");
    let body = send_text(SITE, &PACER, || CLIENT.get(&url)).await?;
    serde_json::from_str(&without_lone_surrogates(&body)).map_err(|e| anyhow!("bad SkyNovels answer: {e}"))
}

/// Bytes of the zero-width characters `s` starts with, written as they are or escaped.
fn invisible_len(s: &str) -> usize {
    const ESCAPED: [&str; 4] = ["\\u200b", "\\u200c", "\\u200d", "\\u2060"];
    let mut len = 0;
    loop {
        let rest = &s[len..];
        len += match rest.chars().next() {
            Some(c @ ('\u{200b}'..='\u{200d}' | '\u{2060}')) => c.len_utf8(),
            _ if ESCAPED.iter().any(|e| rest.get(..6).is_some_and(|r| r.eq_ignore_ascii_case(e))) => 6,
            _ => return len,
        };
    }
}

/// Half a `\ud83d\ude00` pair is not valid JSON. The site cuts some emoji in half, and puts
/// zero-width characters between the halves of the letters in its credit line: those are joined.
fn without_lone_surrogates(json: &str) -> String {
    let unit = |s: &str| {
        let hex = s.strip_prefix("\\u")?.get(..4)?;
        u16::from_str_radix(hex, 16).ok()
    };
    let mut out = String::with_capacity(json.len());
    let mut rest = json;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let (Some(0xd800..=0xdbff), Some(after)) = (unit(rest), rest.get(6..)) {
            let gap = invisible_len(after);
            if unit(&after[gap..]).is_some_and(|u| (0xdc00..=0xdfff).contains(&u)) {
                out.push_str(&rest[..6]);
                out.push_str(&after[gap..gap + 6]);
                rest = &after[gap + 6..];
                continue;
            }
        }
        // An escape is two bytes, a `\uXXXX` one six.
        let (keep, len) = match unit(rest) {
            Some(0xd800..=0xdfff) => (false, 6),
            Some(_) => (true, 6),
            None => (true, 1 + rest[1..].chars().next().map_or(0, char::len_utf8)),
        };
        out.push_str(if keep { &rest[..len] } else { "\\ufffd" });
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

fn text_of(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).map(collapse).unwrap_or_default()
}

fn parse_catalog(json: &Value) -> Vec<Entry> {
    json.get("novels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|n| {
            let id = n.get("id")?.as_i64()?.to_string();
            let title = text_of(n, "nvl_title");
            (!title.is_empty()).then(|| Entry { id, title, alternative: text_of(n, "nvl_titlealternative") })
        })
        .collect()
}

async fn catalog() -> Result<Arc<Vec<Entry>>> {
    let cached = CATALOG.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some((at, entries)) = &cached {
        if at.elapsed() < CATALOG_TTL {
            return Ok(entries.clone());
        }
    }
    let first = get("/novels?&q&limit=100&page=1").await?;
    let pages = first.get("totalPages").and_then(Value::as_i64).unwrap_or(1).min(MAX_PAGES);
    let mut entries = parse_catalog(&first);
    for page in 2..=pages {
        entries.extend(parse_catalog(&get(&format!("/novels?&q&limit=100&page={page}")).await?));
    }
    if entries.is_empty() {
        bail!("SkyNovels catalogue is empty: the API changed");
    }
    let entries = Arc::new(entries);
    *CATALOG.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), entries.clone()));
    Ok(entries)
}

/// The names in a free-text list: split at bars, then every run of comma pieces, because a
/// title can hold a comma ("I'm a Spider, So What?").
fn names(list: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in list.split(['/', '|', ';']) {
        let pieces: Vec<&str> = part.split(',').take(8).collect();
        for from in 0..pieces.len() {
            for to in from..pieces.len() {
                let name = pieces[from..=to].join(",").trim().to_string();
                if !name.is_empty() {
                    out.push(name);
                }
            }
        }
    }
    out
}

/// How well an entry fits: its title, or one of its original titles (which must be whole).
fn fit(query: &NovelQuery, entry: &Entry) -> Option<Confidence> {
    let own = query.matcher.check(&entry.title);
    let other = names(&entry.alternative)
        .iter()
        .filter_map(|n| query.matcher.check(n))
        .filter(|c| *c >= Confidence::Decorated)
        .max();
    own.max(other)
}

fn parse_chapters(json: &Value) -> Vec<SourceNovelChapter> {
    let novel = json.get("novel").map(|n| n.get(0).unwrap_or(n)).unwrap_or(&Value::Null);
    let mut out: Vec<SourceNovelChapter> = Vec::new();
    let volumes: Vec<&Value> = novel.get("volumes").and_then(Value::as_array).into_iter().flatten().collect();
    for volume in volumes {
        let label = volume_label(&text_of(volume, "vlm_title"));
        for c in volume.get("chapters").and_then(Value::as_array).into_iter().flatten() {
            let vip = c.get("isVip").is_some_and(|v| v.as_str() == Some("1") || v.as_i64() == Some(1));
            let Some(id) = c.get("id").and_then(Value::as_i64).filter(|_| !vip) else { continue };
            let published_at = c
                .get("createdAt")
                .and_then(Value::as_str)
                .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
                .map(|d| d.timestamp());
            out.push(SourceNovelChapter {
                source_chapter_id: id.to_string(),
                number: (out.len() + 1).to_string(),
                title: Some(text_of(c, "chp_index_title")).filter(|t| !t.is_empty()),
                volume: label.clone(),
                published_at,
            });
        }
    }
    out
}

/// "MT - Volumen 01" gives "1"; a title without a number is kept out (it is not a volume).
fn volume_label(title: &str) -> Option<String> {
    let lower = title.to_lowercase();
    let at = lower.find("vol")?;
    let digits: String =
        lower[at..].chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let n: f64 = digits.trim_end_matches('.').parse().ok()?;
    Some(super::source::format_number(n))
}

/// A Markdown line as plain text: images go, links keep their label, marks are dropped.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line.trim().trim_start_matches(['#', '>']).trim_start();
    while let Some(at) = rest.find('[') {
        let image = rest[..at].ends_with('!');
        let escaped = rest[..at].ends_with('\\');
        let link = rest[at..].find("](").and_then(|m| rest[at + m..].find(')').map(|e| (at + m, at + m + e)));
        match link {
            Some((label_end, end)) if !escaped => {
                out.push_str(rest[..at].trim_end_matches('!'));
                if !image {
                    out.push_str(&rest[at + 1..label_end]);
                }
                rest = &rest[end + 1..];
            }
            _ => {
                out.push_str(&rest[..=at]);
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    let bare = out.replace("**", "").replace("__", "").replace('\\', "");
    let bare = bare.trim();
    // "*thought*" is emphasis; "***" and "* * *" are scene breaks.
    let marks_only = !bare.chars().any(char::is_alphanumeric);
    collapse(&if marks_only { bare.to_string() } else { bare.replace('*', "") })
}

fn parse_text(json: &Value) -> Result<ChapterText> {
    let chapter = json.get("chapter").map(|c| c.get(0).unwrap_or(c)).unwrap_or(&Value::Null);
    let content = chapter.get("chp_content").and_then(Value::as_str).unwrap_or_default();
    // The editor also lets HTML line breaks through.
    let content = content.replace("<br>", "\n").replace("<br/>", "\n").replace("<br />", "\n");
    let paragraphs: Vec<String> = content.lines().map(plain).filter(|p| !p.is_empty()).collect();
    if paragraphs.is_empty() {
        return Err(status_error(reqwest::StatusCode::NOT_FOUND, "SkyNovels chapter has no text (404)".into()));
    }
    let heading = Some(text_of(chapter, "chp_title")).filter(|t| !t.is_empty());
    Ok(ChapterText { heading, paragraphs, ..Default::default() })
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SkyNovels;

impl NovelSource for SkyNovels {
    fn id(&self) -> &'static str {
        "skynovels"
    }

    fn language(&self) -> &'static str {
        "es"
    }

    fn valid_novel_id(&self, id: &str) -> bool {
        valid_id(id)
    }

    fn valid_chapter_id(&self, id: &str) -> bool {
        valid_id(id)
    }

    async fn find(&self, query: &NovelQuery) -> Result<Option<SourceNovel>> {
        let entries = catalog().await?;
        let best = entries
            .iter()
            .rev()
            .filter_map(|e| fit(query, e).map(|c| (c, e)))
            .max_by_key(|(c, _)| *c)
            .map(|(_, e)| SourceNovel { source_novel_id: e.id.clone(), title: e.title.clone() });
        Ok(best)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>> {
        let wanted: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
        Ok(catalog()
            .await?
            .iter()
            .filter(|e| {
                let names = format!("{} {}", e.title, e.alternative).to_lowercase();
                wanted.iter().all(|w| names.contains(w))
            })
            .take(MAX_CANDIDATES)
            .map(|e| SourceNovel { source_novel_id: e.id.clone(), title: e.title.clone() })
            .collect())
    }

    async fn chapters(&self, source_novel_id: &str, _: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>> {
        if !valid_id(source_novel_id) {
            bail!("invalid SkyNovels novel id");
        }
        Ok(parse_chapters(&get(&format!("/novel/{source_novel_id}/reading?&q")).await?))
    }

    async fn text(&self, source_chapter_id: &str) -> Result<Vec<NamedText>> {
        if !valid_id(source_chapter_id) {
            bail!("invalid SkyNovels chapter id");
        }
        let text = parse_text(&get(&format!("/novel-chapter/{source_chapter_id}")).await?)?;
        Ok(vec![(source_chapter_id.to_string(), text)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_an_emoji_does_not_spoil_the_chapter() {
        let json = r#"{"a":"\ud83d\ude00 ok \ud83d, \\ud83d"}"#;
        let v: Value = serde_json::from_str(&without_lone_surrogates(json)).unwrap();
        assert_eq!(v["a"], "\u{1f600} ok \u{fffd}, \\ud83d");
        let split = "{\"a\":\"\\ud835\u{200c}\\u200b\\udc43 \\ud835\u{200c}x\"}";
        let v: Value = serde_json::from_str(&without_lone_surrogates(split)).unwrap();
        assert_eq!(v["a"], "\u{1d443} \u{fffd}\u{200c}x");
    }

    fn query(titles: &[&str]) -> NovelQuery {
        NovelQuery::new(1, titles.iter().map(|t| t.to_string()).collect())
    }

    fn entry(title: &str, alternative: &str) -> Entry {
        Entry { id: "1".into(), title: title.into(), alternative: alternative.into() }
    }

    #[test]
    fn a_translated_title_is_found_by_its_original_names() {
        let spider = entry("Soy una araña, ¿y qué?", "Kumo Desu ga, Nani ka?, I'm a Spider, So What?");
        assert_eq!(fit(&query(&["So I'm a Spider, So What?", "Kumo desu ga, Nani ka?"]), &spider), Some(Confidence::Exact));
        let mushoku = entry("Mushoku Tensei", "Mushoku Tensei: jobless reincarnation ");
        let wanted = query(&["Mushoku Tensei: Jobless Reincarnation", "Mushoku Tensei: Isekai Ittara Honki Dasu"]);
        assert_eq!(fit(&wanted, &mushoku), Some(Confidence::Exact));
        assert_eq!(fit(&wanted, &entry("Mago Mujeriego", "Womanizing Mage / W.M.")), None);
    }

    #[test]
    fn chapters_keep_their_volume_and_skip_the_paid_ones() {
        let json = serde_json::json!({ "novel": [{ "volumes": [
            { "vlm_title": "MT - Volumen 01", "chapters": [
                { "id": 140577, "chp_index_title": "MT - Prologo", "chp_number": 1, "isVip": "0", "createdAt": "2026-02-04T03:56:17.000Z" },
                { "id": 140590, "chp_index_title": "MT - Capítulo 01", "chp_number": 2, "isVip": "1" } ] },
            { "vlm_title": "Extras", "chapters": [{ "id": 3, "chp_index_title": "Extra", "isVip": 0 }] }
        ] }] });
        let ch = parse_chapters(&json);
        assert_eq!(ch.len(), 2);
        assert_eq!((ch[0].number.as_str(), ch[0].volume.as_deref()), ("1", Some("1")));
        assert_eq!(ch[0].published_at, Some(1_770_177_377));
        assert_eq!((ch[1].source_chapter_id.as_str(), ch[1].volume.as_deref()), ("3", None));
    }

    #[test]
    fn markdown_becomes_plain_paragraphs() {
        let json = serde_json::json!({ "chapter": [{ "chp_title": "Capitulo 0", "chp_content":
            "## Inicio\r\n\r\n**Me** *presento*.\r\n\r\n![foto](https://x/y.png)\r\n\r\n\\[Sistema\\] ve a [aquí](https://z)\r\n\r\n* * *\r\n<br>Fin" }] });
        let t = parse_text(&json).unwrap();
        assert_eq!(t.heading.as_deref(), Some("Capitulo 0"));
        assert_eq!(t.paragraphs, ["Inicio", "Me presento.", "[Sistema] ve a aquí", "* * *", "Fin"]);
        assert!(parse_text(&serde_json::json!({ "chapter": [{ "chp_content": "" }] })).is_err());
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_mushoku_tensei() {
        let s = SkyNovels;
        let q = query(&["Mushoku Tensei: Jobless Reincarnation", "Mushoku Tensei: Isekai Ittara Honki Dasu"]);
        let n = s.find(&q).await.unwrap().expect("found");
        let ch = s.chapters(&n.source_novel_id, &[]).await.unwrap();
        let t = s.text(&ch[0].source_chapter_id).await.unwrap();
        println!("{n:?} {} chapters, {:?} {} paragraphs", ch.len(), t[0].1.heading, t[0].1.paragraphs.len());
    }
}
