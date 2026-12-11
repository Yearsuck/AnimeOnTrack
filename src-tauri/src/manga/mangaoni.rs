//! Manga-Oni (https://manga-oni.com): Spanish, server-rendered scanlation aggregator.
//!
//! No API: search is `GET /buscar?q=`, the series page lists chapters in `div#c_list`, and
//! the reader page hides its image list in a script variable (`unicap`, see
//! [`parse_unicap`]). The image host works without a `Referer`, see [`image_referer`].
//! Many fan-made entries share the search results, so a hit is accepted only through
//! [`find_exact`] against the AniList titles.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use base64::Engine;
use scraper::{Html, Selector};

use super::http::{read_capped, BodyError, MAX_BODY_BYTES};
use super::source::{status_error, MAX_CANDIDATES, MangaSource, PageList, SourceChapter, SourceManga};
use super::title_match::find_exact;
use crate::retry::{retry_with_hint, RetryPolicy};
use crate::scraper_engine::is_safe_external_url;

const SITE: &str = "https://manga-oni.com";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MIN_GAP: Duration = Duration::from_millis(500);
const MAX_SEARCH_TITLES: usize = 2;
/// Series live under a path per type. `novela` is left out: those are text novels, and they
/// often share title and slug with the comic.
const SERIES_KINDS: [&str; 5] = ["manga", "manhwa", "manhua", "one-shot", "doujinshi"];
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"));

/// Manga-Oni's image host serves pages without a `Referer`, so none is needed.
pub fn image_referer() -> Option<&'static str> {
    None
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
        .expect("failed to build reqwest client for Manga-Oni")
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
                .map_err(|e| E::Retry(anyhow!("Manga-Oni request failed: {e}")))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                return Err(E::Retry(anyhow!("Manga-Oni HTTP {status}")));
            }
            if !status.is_success() {
                return Err(E::Fatal(status_error(status, format!("Manga-Oni HTTP {status}"))));
            }
            read_capped(resp, MAX_BODY_BYTES).await.map_err(|e| match e {
                BodyError::Read(_) => E::Retry(anyhow!("failed reading Manga-Oni response: {e}")),
                BodyError::TooLarge(_) => E::Fatal(anyhow!("Manga-Oni {e}")),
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
        && s.len() <= 200
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        && s != "."
        && s != ".."
}

/// `(type, slug)` from a series id `<type>/<slug>`.
fn split_series_id(id: &str) -> Option<(&str, &str)> {
    id.split_once('/')
        .filter(|(k, s)| SERIES_KINDS.contains(k) && valid_part(s))
}

/// Whether `id` is a series id this adapter would accept.
pub(crate) fn validate_series_id(id: &str) -> anyhow::Result<()> {
    split_series_id(id).map(|_| ()).ok_or_else(|| anyhow!("invalid Manga-Oni id: {id:?}"))
}

/// Series id `<type>/<slug>` from `https://manga-oni.com/<type>/<slug>/`.
fn series_id_from_href(href: &str) -> Option<String> {
    let path = href.strip_prefix(SITE)?.trim_matches('/');
    split_series_id(path).map(|_| path.to_string())
}

/// `(series id, title)` pairs from a search page, de-duplicated by id.
fn parse_search(html: &str) -> Vec<(String, String)> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse("a[href]").expect("static selector");
    let mut out: Vec<(String, String)> = Vec::new();
    for a in doc.select(&sel) {
        let title = a.text().collect::<String>().trim().to_string();
        let Some(slug) = a.value().attr("href").and_then(series_id_from_href) else { continue };
        if title.is_empty() || out.iter().any(|(s, _)| *s == slug) {
            continue;
        }
        out.push((slug, title));
    }
    out
}

fn parse_date(s: &str) -> Option<i64> {
    // The site shows no zone; treated as UTC (only used for ordering and "new" badges).
    chrono::NaiveDateTime::parse_from_str(s.trim(), "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|d| d.and_utc().timestamp())
}

/// Chapters from the series page. The id is `<slug>/<reader id>`.
fn parse_chapters(html: &str, slug: &str) -> Vec<SourceChapter> {
    let doc = Html::parse_document(html);
    let list = Selector::parse("div#c_list a").expect("static selector");
    let num = Selector::parse("span[data-num]").expect("static selector");
    let mut out: Vec<SourceChapter> = Vec::new();
    for a in doc.select(&list) {
        let Some(href) = a.value().attr("href") else { continue };
        let Some(rest) = href.split("/lector/").nth(1) else { continue };
        let mut parts = rest.split('/').filter(|p| !p.is_empty());
        let (Some(s), Some(id)) = (parts.next(), parts.next()) else { continue };
        if s != slug || !valid_part(id) {
            continue;
        }
        let Some(span) = a.select(&num).next() else { continue };
        let number = span.value().attr("data-num").unwrap_or("").trim().to_string();
        if number.is_empty() || out.iter().any(|c| c.number == number) {
            continue;
        }
        out.push(SourceChapter {
            source_chapter_id: format!("{slug}/{id}"),
            number,
            language: "es".to_string(),
            // Joint releases read "Name%sep%123": keep the name.
            group_name: span
                .value()
                .attr("data-user")
                .and_then(|u| u.split("%sep%").next())
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .map(str::to_string),
            external_url: None,
            published_at: span.value().attr("datetime").and_then(parse_date),
            pages: 0,
        });
    }
    out
}

/// Decodes the reader's `unicap = '<base64>'`: drop the last `len % 4` characters, decode,
/// get `<baseUrl>||["001.webp?up=..", ..]||`. Returns full image URLs.
fn parse_unicap(html: &str) -> Result<Vec<String>> {
    let at = html.find("unicap").ok_or_else(|| anyhow!("Manga-Oni reader has no unicap"))?;
    let after = &html[at + "unicap".len()..];
    let after = after.trim_start().strip_prefix('=').ok_or_else(|| anyhow!("unicap not assigned"))?;
    let after = after.trim_start();
    let quote = after.chars().next().filter(|c| *c == '\'' || *c == '"');
    let quote = quote.ok_or_else(|| anyhow!("unicap is not a string"))?;
    let body = &after[1..];
    let end = body.find(quote).ok_or_else(|| anyhow!("unterminated unicap"))?;
    let raw = &body[..end];
    let cut = raw.len() - raw.len() % 4;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&raw.as_bytes()[..cut])
        .map_err(|e| anyhow!("bad unicap base64: {e}"))?;
    let text = String::from_utf8(bytes).map_err(|e| anyhow!("unicap is not utf-8: {e}"))?;
    let mut parts = text.split("||");
    let (Some(base), Some(files)) = (parts.next(), parts.next()) else {
        bail!("unicap has no separator");
    };
    let files: Vec<String> = serde_json::from_str(files).map_err(|e| anyhow!("bad unicap list: {e}"))?;
    let base = if base.ends_with('/') { base.to_string() } else { format!("{base}/") };
    if !base.starts_with("https://") || !is_safe_external_url(&base) {
        bail!("unsafe Manga-Oni image host");
    }
    Ok(files
        .into_iter()
        .filter(|f| !f.is_empty() && !f.starts_with('/') && !f.contains("://"))
        .map(|f| format!("{base}{f}"))
        .collect())
}

#[derive(Debug, Default, Clone, Copy)]
pub struct MangaOni;

impl MangaOni {
    pub fn new() -> Self {
        Self
    }
}

impl MangaSource for MangaOni {
    fn id(&self) -> &'static str {
        "mangaoni"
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
            let url = format!("{SITE}/buscar?q={}", urlencoding::encode(term));
            let hits = parse_search(&get_text(&url).await?);
            let names: Vec<&str> = hits.iter().map(|(_, t)| t.as_str()).collect();
            if let Some(i) = find_exact(titles, &names) {
                return Ok(Some(SourceManga {
                    source_manga_id: hits[i].0.clone(),
                    title: hits[i].1.clone(),
                }));
            }
        }
        Ok(None)
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceManga>> {
        let url = format!("{SITE}/buscar?q={}", urlencoding::encode(query.trim()));
        Ok(parse_search(&get_text(&url).await?)
            .into_iter()
            .map(|(id, title)| SourceManga { source_manga_id: id, title })
            .take(MAX_CANDIDATES)
            .collect())
    }

    async fn chapters(
        &self,
        source_manga_id: &str,
        languages: &[String],
    ) -> Result<Vec<SourceChapter>> {
        let (kind, slug) = split_series_id(source_manga_id)
            .ok_or_else(|| anyhow!("invalid Manga-Oni manga id"))?;
        if !languages.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case("es")) {
            return Ok(Vec::new());
        }
        let html = get_text(&format!("{SITE}/{kind}/{slug}/")).await?;
        Ok(parse_chapters(&html, slug))
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        let (slug, id) = source_chapter_id
            .split_once('/')
            .filter(|(s, i)| valid_part(s) && valid_part(i))
            .ok_or_else(|| anyhow!("invalid Manga-Oni chapter id"))?;
        let html = get_text(&format!("{SITE}/lector/{slug}/{id}/")).await?;
        Ok(PageList { urls: parse_unicap(&html)? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = r#"<div class="_135yj"><a href="https://manga-oni.com/manga/kagurabachi/" itemprop="url" class="_1A2Dc _38LRT">
<div><img src="https://oni.ntr-files.online/public/archivos/mangas/kagurabachi/cover.jpg" alt="Kagurabachi"></div></a>
<div class="_2NNxg"><a href="https://manga-oni.com/manga/kagurabachi/" class="_1A2Dc _2uHIS">Kagurabachi</a></div></div>
<div><a href="https://manga-oni.com/manga/kagurabachi-fan/" class="x">Kagurabachi Fan Edition</a></div>
<div class="_2NNxg"><a href="https://manga-oni.com/manhua/tales-of-demons-and-gods/" class="_1A2Dc _2uHIS">Tales of demons and gods</a></div>
<div class="_2NNxg"><a href="https://manga-oni.com/novela/tales-of-demons-and-gods/" class="_1A2Dc _2uHIS">Tales of Demons and Gods</a></div>"#;

    const SERIES: &str = r#"<div id="c_list" style="min-height: 330px;">
<a href="https://manga-oni.com/lector/kagurabachi/836051/cascada/" class=""><div class="entry-title"><span class="timeago" data-user="NatsuruMeguru%sep%499" data-num="142" datetime="2026-12-06 16:22:07"></span><h3 class="entry-title-h2">Capítulo 142 </h3></div></a>
<a href="https://manga-oni.com/lector/kagurabachi/832924/" class=""><div class="entry-title"><span class="timeago" data-user="" data-num="141.5" datetime=""></span></div></a>
<a href="https://manga-oni.com/lector/other/1/" class=""><div class="entry-title"><span data-num="9"></span></div></a>
</div>"#;

    /// A real reader payload (Kagurabachi 142), trimmed to its first two pages.
    const REAL_PAYLOAD: &str = r#"https://oni.ntr-files.online/public/archivos/mangas/kagurabachi/836051/||["001.webp?up=20261206162458","002.webp?up=20261206162458"]||"#;

    fn unicap_page(payload: &str) -> String {
        let b64 = base64::engine::general_purpose::STANDARD.encode(payload);
        // The site appends junk that the `len % 4` cut removes.
        format!("<script>var x = 1; unicap = '{b64}XYZ';</script>")
    }

    #[test]
    fn search_lists_unique_slugs_with_titles() {
        let hits = parse_search(SEARCH);
        // Novels are dropped, the manhua is kept.
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0], ("manga/kagurabachi".to_string(), "Kagurabachi".to_string()));
        assert_eq!(hits[2].0, "manhua/tales-of-demons-and-gods");
        let names: Vec<&str> = hits.iter().map(|(_, t)| t.as_str()).collect();
        // The fan edition is present but exact matching skips it.
        assert_eq!(find_exact(&["Kagurabachi".to_string()], &names), Some(0));
        assert_eq!(find_exact(&["Kagurabachi Fan".to_string()], &names), None);
    }

    #[test]
    fn chapters_read_number_uploader_and_date() {
        let ch = parse_chapters(SERIES, "kagurabachi");
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].source_chapter_id, "kagurabachi/836051");
        assert_eq!(ch[0].number, "142");
        assert_eq!(ch[0].group_name.as_deref(), Some("NatsuruMeguru"));
        assert_eq!(ch[0].published_at, Some(1_796_574_127));
        assert_eq!(ch[0].language, "es");
        assert_eq!(ch[1].number, "141.5");
        assert_eq!(ch[1].group_name, None);
        assert_eq!(ch[1].published_at, None);
    }

    #[test]
    fn unicap_decodes_after_dropping_trailing_junk() {
        let urls = parse_unicap(&unicap_page(REAL_PAYLOAD)).unwrap();
        assert_eq!(
            urls,
            vec![
                "https://oni.ntr-files.online/public/archivos/mangas/kagurabachi/836051/001.webp?up=20261206162458",
                "https://oni.ntr-files.online/public/archivos/mangas/kagurabachi/836051/002.webp?up=20261206162458",
            ]
        );
    }

    #[test]
    fn unicap_rejects_missing_or_unsafe() {
        assert!(parse_unicap("<html></html>").is_err());
        assert!(parse_unicap(&unicap_page(r#"http://127.0.0.1/||["a.webp"]"#)).is_err());
        assert!(parse_unicap(&unicap_page("no separator")).is_err());
    }

    #[test]
    fn referer_is_not_needed() {
        assert_eq!(image_referer(), None);
    }

    #[tokio::test]
    async fn invalid_ids_error_without_request() {
        let s = MangaOni::new();
        assert!(s.chapters("../x", &["es".to_string()]).await.is_err());
        assert!(s.pages("a/../b").await.is_err());
        assert!(s.pages("noslash").await.is_err());
        assert!(s.chapters("novela/x", &[]).await.is_err());
        assert!(s.chapters("manga/kagurabachi", &["en".to_string()]).await.unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_kagurabachi() {
        let s = MangaOni::new();
        let titles = vec!["Kagurabachi".to_string(), "カグラバチ".to_string()];
        let m = s.find_by_anilist_id(0, &titles).await.unwrap().expect("found");
        println!("manga: {m:?}");
        let ch = s.chapters(&m.source_manga_id, &["es".to_string()]).await.unwrap();
        println!("chapters: {} first={:?}", ch.len(), ch.first());
        let p = s.pages(&ch[0].source_chapter_id).await.unwrap();
        println!("pages: {} first={:?}", p.urls.len(), p.urls.first());
        assert!(!p.urls.is_empty());
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_manhua_titles() {
        let s = MangaOni::new();
        for t in [
            "Soul Land",
            "Combat Continent",
            "Battle Through the Heavens",
            "Dou Po Cang Qiong",
            "Tales of Demons and Gods",
        ] {
            let m = s.find_by_anilist_id(0, &[t.to_string()]).await.unwrap();
            let n = match &m {
                Some(m) => s.chapters(&m.source_manga_id, &[]).await.unwrap().len(),
                None => 0,
            };
            println!("{t}: {m:?} chapters={n}");
        }
    }
}
