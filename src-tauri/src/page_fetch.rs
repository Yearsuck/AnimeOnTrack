//! Pages of the anime sites over plain HTTP, tried before a browser window. Most sites answer
//! a normal GET today (0.3 s against several seconds for a window); the ones that answer a
//! challenge, or whose content only exists after scripts run, still go through the browser.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use scraper::{Html, Selector};
use tokio::sync::Semaphore;

use crate::lock_util::LockRecover;
use crate::manga::http::read_capped;
use crate::scraper_engine::{is_safe_external_url, ScrapeResult};

const USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
const TIMEOUT: Duration = Duration::from_secs(15);
/// A site that answered with a challenge is left to the browser for this long.
const BLOCKED_FOR: Duration = Duration::from_secs(30 * 60);
/// Same floor as the browser's readiness check: less than this is not a real page.
const MIN_HTML_CHARS: usize = 3000;
const MAX_HTML_BYTES: usize = 8 * 1024 * 1024;
/// Far beyond any real series; the page count comes from the site and is not trusted.
const MAX_EPISODE_PAGES: u64 = 500;

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let mut headers = reqwest::header::HeaderMap::new();
    let mut set = |name: &'static str, value: &'static str| {
        headers.insert(name, reqwest::header::HeaderValue::from_static(value));
    };
    set("accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8");
    set("accept-language", "es-ES,es;q=0.9,en;q=0.8");
    crate::safe_http::client_builder()
        .user_agent(USER_AGENT)
        .default_headers(headers)
        .connect_timeout(Duration::from_secs(8))
        .timeout(TIMEOUT)
        .build()
        .expect("failed to build reqwest client for site pages")
});

/// Space between two requests to one host. A mirror carries the name of its site.
fn spacing(host: &str) -> Duration {
    let gaps = crate::adapter::all_sites().iter().filter(|s| host.contains(s.id)).map(|s| s.request_gap);
    gaps.max().unwrap_or(crate::adapter::REQUEST_GAP)
}

/// Waits for this host's turn.
async fn take_turn(host: &str) {
    let wait = {
        let mut hosts = HOSTS.lock_or_recover();
        let now = Instant::now();
        let turn = hosts.next_turn.get(host).copied().filter(|at| *at > now).unwrap_or(now);
        hosts.next_turn.insert(host.to_string(), turn + spacing(host));
        turn - now
    };
    tokio::time::sleep(wait).await;
}

/// Remembers that the host asked for fewer requests: neither this nor the browser should
/// insist until then.
fn note_rate_limited(host: &str, headers: &reqwest::header::HeaderMap) {
    let secs = headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok())
        .unwrap_or(60)
        .clamp(10, 30 * 60);
    HOSTS.lock_or_recover().paused.insert(host.to_string(), Instant::now() + Duration::from_secs(secs));
}

/// Requests in flight over every site.
static PERMITS: Semaphore = Semaphore::const_new(6);

#[derive(Default)]
struct Hosts {
    blocked: HashMap<String, Instant>,
    /// Hosts that answered 429, until when.
    paused: HashMap<String, Instant>,
    next_turn: HashMap<String, Instant>,
    /// Page groups (see [`page_group`]) whose plain HTML has given results.
    works: HashMap<String, Instant>,
}

static HOSTS: LazyLock<Mutex<Hosts>> = LazyLock::new(Default::default);

fn host_of(url: &str) -> String {
    crate::domain_breaker::host_key(url)
}

/// Pages built by the same template of a site: `/anime/x` and `/anime/y`, or
/// `/directorio?p=1` and `/directorio?p=2`. A bare `/slug/` belongs to the root group.
fn page_group(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else { return url.to_string() };
    let mut segments = parsed.path_segments().into_iter().flatten().filter(|s| !s.is_empty());
    let first = segments.next().unwrap_or_default();
    let group = if segments.next().is_some() || parsed.query().is_some() { first } else { "" };
    format!("{}/{group}", parsed.host_str().unwrap_or_default().to_lowercase())
}

/// The outcome of a plain request.
pub enum Plain {
    Page(ScrapeResult),
    /// Only the browser can tell.
    UseBrowser,
    /// The site is unreachable: the browser would only take longer to say so.
    Unreachable(anyhow::Error),
}

fn is_challenge_title(html: &str) -> bool {
    let head = &html[..html.len().min(8000).min(html.floor_char_boundary(8000))];
    let lower = head.to_lowercase();
    let Some(start) = lower.find("<title") else { return false };
    let title = lower[start..].split("</title").next().unwrap_or_default();
    ["just a moment", "un momento", "checking your browser", "verificando", "attention required", "bad gateway", "gateway time-out", "service unavailable"]
        .iter()
        .any(|t| title.contains(t))
}

/// The machine has no route out (cable out, Wi-Fi off). A refused connection is not this: that
/// server is there, and the browser may still get through.
fn is_network_down(error: &(dyn std::error::Error + 'static)) -> bool {
    use std::io::ErrorKind;
    std::iter::successors(Some(error), |e| e.source()).any(|e| {
        e.downcast_ref::<std::io::Error>().is_some_and(|io| {
            matches!(io.kind(), ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable | ErrorKind::NetworkDown)
        })
    })
}

fn unreachable(e: &reqwest::Error) -> bool {
    if e.is_timeout() || is_network_down(e) {
        return true;
    }
    // A failed TLS handshake is left to the browser, which accepts older servers.
    let mut source: Option<&dyn std::error::Error> = std::error::Error::source(e);
    while let Some(err) = source {
        if err.to_string().contains("dns error") {
            return true;
        }
        source = err.source();
    }
    false
}

/// `url` over plain HTTP. With `episodes`, also the paginated episode list of the sites that
/// load it from script, in the shape their in-page script returns.
pub async fn get(url: &str, episodes: bool) -> Plain {
    let host = host_of(url);
    if HOSTS.lock_or_recover().paused.get(&host).is_some_and(|until| *until > Instant::now()) {
        return Plain::Unreachable(anyhow!("{host} asked for fewer requests, waiting"));
    }
    if HOSTS.lock_or_recover().blocked.get(&host).is_some_and(|at| at.elapsed() < BLOCKED_FOR) {
        return Plain::UseBrowser;
    }
    if !is_safe_external_url(url) {
        return Plain::UseBrowser;
    }
    let Ok(_permit) = PERMITS.acquire().await else { return Plain::UseBrowser };
    take_turn(&host).await;
    let resp = match CLIENT.get(url).send().await {
        Ok(resp) => resp,
        Err(e) if unreachable(&e) => return Plain::Unreachable(anyhow!("{host} did not answer: {e}")),
        Err(_) => return Plain::UseBrowser,
    };
    let status = resp.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        note_rate_limited(&host, resp.headers());
        return Plain::Unreachable(anyhow!("{host} asked for fewer requests"));
    }
    if matches!(status.as_u16(), 403 | 503) {
        HOSTS.lock_or_recover().blocked.insert(host, Instant::now());
        return Plain::UseBrowser;
    }
    if !status.is_success() {
        return Plain::UseBrowser;
    }
    let json = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("json"));
    let cookies = cookie_header(resp.headers());
    let final_url = resp.url().clone();
    let Ok(html) = read_capped(resp, MAX_HTML_BYTES).await else { return Plain::UseBrowser };
    if is_challenge_title(&html) {
        HOSTS.lock_or_recover().blocked.insert(host, Instant::now());
        return Plain::UseBrowser;
    }
    if json || html.len() < MIN_HTML_CHARS {
        return Plain::UseBrowser;
    }
    let extra = if episodes {
        match episode_list(&html, &final_url, &cookies).await {
            Ok(Some(list)) => Some(list),
            Ok(None) => return Plain::UseBrowser,
            Err(e) => {
                eprintln!("[page] episode list of {url}: {e}");
                if HOSTS.lock_or_recover().paused.contains_key(&host) {
                    return Plain::Unreachable(e);
                }
                return Plain::UseBrowser;
            }
        }
    } else {
        None
    };
    Plain::Page(ScrapeResult { html, extra })
}

/// A page of this group gave results over plain HTTP.
pub fn note_works(url: &str) {
    HOSTS.lock_or_recover().works.insert(page_group(url), Instant::now());
}

/// Whether an empty result can be believed: the same kind of page has worked before, so
/// this one really is empty (the page after the last of a listing, a search with no hits).
pub fn is_trusted(url: &str) -> bool {
    HOSTS.lock_or_recover().works.contains_key(&page_group(url))
}

/// The session cookies of a response as a request header.
fn cookie_header(headers: &reqwest::header::HeaderMap) -> String {
    headers
        .get_all(reqwest::header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok()?.split(';').next())
        .collect::<Vec<_>>()
        .join("; ")
}

/// What the page says about where its episodes are.
#[derive(Debug, PartialEq)]
enum EpisodeApi {
    /// jkanime: `POST <prefix><page>` with the page's CSRF token.
    Jkanime { prefix: String, token: String },
    /// MonosChinos: `GET <url>` describes the pages.
    MonosChinos { url: String },
    /// Aniwaves: a GraphQL page of the list by the id in the page's own URL.
    Aniwaves { url: String, id: String },
    /// AnimeYT: the page has the last block of 50 and `GET <url>?block=<n>` the ones before it.
    AnimeYt { url: String, id: u64, earlier: u64 },
}

fn episode_api(html: &str, base: &url::Url) -> Option<EpisodeApi> {
    if base.host_str().is_some_and(|h| h.contains("aniwaves")) {
        let mut path = base.path_segments()?;
        let series = path.next().filter(|s| matches!(*s, "watch" | "title")).and_then(|_| path.next())?;
        let id: String = series.chars().take_while(char::is_ascii_digit).collect();
        return (!id.is_empty()).then(|| Some(EpisodeApi::Aniwaves { url: base.join("/z2/").ok()?.into(), id }))?;
    }
    if let Some(at) = html.find("/ajax/episodes/") {
        let start = html[..at].rfind(['\'', '"', '`'])? + 1;
        let id: String = html[at + "/ajax/episodes/".len()..].chars().take_while(char::is_ascii_digit).collect();
        let prefix = format!("{}/ajax/episodes/{id}/", &html[start..at]);
        let prefix = base.join(&prefix).ok()?;
        if id.is_empty() || prefix.host_str() != base.host_str() {
            return None;
        }
        let doc = Html::parse_document(html);
        let meta = Selector::parse(r#"meta[name="csrf-token"]"#).ok()?;
        let token = doc.select(&meta).next().and_then(|m| m.value().attr("content")).unwrap_or_default().to_string();
        return Some(EpisodeApi::Jkanime { prefix: prefix.to_string(), token });
    }
    if html.contains("data-abismo-episode-browser") {
        let doc = Html::parse_document(html);
        let browser = Selector::parse("[data-abismo-episode-browser]").ok()?;
        let browser = doc.select(&browser).next()?.value();
        let number = |name| browser.attr(name).and_then(|v| v.parse::<u64>().ok());
        let url = base.join(browser.attr("data-endpoint")?).ok()?;
        if url.host_str() != base.host_str() {
            return None;
        }
        let earlier = number("data-blocks")?.saturating_sub(1).min(MAX_EPISODE_PAGES);
        return Some(EpisodeApi::AnimeYt { url: url.into(), id: number("data-anime-id")?, earlier });
    }
    if html.contains("caplist") {
        let doc = Html::parse_document(html);
        let list = Selector::parse(".caplist[data-ajax]").ok()?;
        let url = doc.select(&list).next()?.value().attr("data-ajax")?;
        return Some(EpisodeApi::MonosChinos { url: base.join(url).ok()?.to_string() });
    }
    None
}

async fn json_of(request: reqwest::RequestBuilder, page: &url::Url, cookies: &str) -> Result<serde_json::Value> {
    let mut request = request.header("x-requested-with", "XMLHttpRequest").header("referer", page.as_str());
    if !cookies.is_empty() {
        request = request.header("cookie", cookies);
    }
    let host = host_of(page.as_str());
    take_turn(&host).await;
    let resp = request.send().await?;
    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        note_rate_limited(&host, resp.headers());
    }
    if !resp.status().is_success() {
        bail!("HTTP {}", resp.status());
    }
    Ok(serde_json::from_str(&read_capped(resp, MAX_HTML_BYTES).await?)?)
}

/// Every page or an error: a partial list would be taken for the whole one.
async fn all_pages<F, Fut>(pages: std::ops::RangeInclusive<u64>, fetch: F) -> Result<Vec<serde_json::Value>>
where
    F: Fn(u64) -> Fut,
    Fut: std::future::Future<Output = Result<serde_json::Value>>,
{
    let mut out = Vec::new();
    let pages: Vec<u64> = pages.collect();
    for chunk in pages.chunks(4) {
        let mut chunk = chunk.iter().map(|p| fetch(*p));
        let (a, b, c, d) = (chunk.next(), chunk.next(), chunk.next(), chunk.next());
        let run = |f: Option<Fut>| async move {
            match f {
                Some(f) => f.await.map(Some),
                None => Ok(None),
            }
        };
        let (a, b, c, d) = tokio::try_join!(run(a), run(b), run(c), run(d))?;
        out.extend([a, b, c, d].into_iter().flatten());
    }
    Ok(out)
}

/// `None` when the page has no list this can read.
async fn episode_list(html: &str, page: &url::Url, cookies: &str) -> Result<Option<String>> {
    match episode_api(html, page) {
        None => Ok(None),
        Some(EpisodeApi::Jkanime { prefix, token }) => {
            let fetch = |n: u64| {
                let form = [("_token", token.clone())];
                json_of(CLIENT.post(format!("{prefix}{n}")).form(&form), page, cookies)
            };
            let first = fetch(1).await?;
            let Some(last) = jkanime_last_page(&first) else {
                return Ok(None);
            };
            let last = last.min(MAX_EPISODE_PAGES);
            let mut all = vec![first];
            if last > 1 {
                all.extend(all_pages(2..=last, fetch).await?);
            }
            let slug = page.path().trim_matches('/');
            let origin = page.origin().ascii_serialization();
            Ok(Some(serde_json::Value::Array(jkanime_items(all, &origin, slug)?).to_string()))
        }
        Some(EpisodeApi::Aniwaves { url, id }) => {
            let fetch = |n: u64| {
                let body = serde_json::json!({
                    "query": crate::adapter::aniwaves::EPISODES_QUERY,
                    "variables": { "select": { "ani_id": id, "page": n, "init": 120, "size": 120 } },
                });
                json_of(CLIENT.post(&url).json(&body), page, cookies)
            };
            let first = fetch(1).await?;
            let Some(last) = first.pointer("/data/get_q01/paging/pages").and_then(|p| p.as_u64()) else {
                return Ok(None);
            };
            let mut all = vec![first];
            if last > 1 {
                all.extend(all_pages(2..=last.min(MAX_EPISODE_PAGES), fetch).await?);
            }
            let mut items = Vec::new();
            for mut page in all {
                match page.pointer_mut("/data/get_q01/items").and_then(|i| i.as_array_mut()) {
                    Some(list) => items.append(list),
                    None => bail!("a page of the episode list has no items"),
                }
            }
            Ok(Some(serde_json::json!({ "data": { "get_q01": { "items": items } } }).to_string()))
        }
        Some(EpisodeApi::AnimeYt { url, id, earlier }) => {
            let mut whole = html.to_string();
            if earlier > 0 {
                let fetch = |n: u64| {
                    let query = [("anime_id", id.to_string()), ("block", n.to_string()), ("order", "ASC".to_string())];
                    json_of(CLIENT.get(&url).query(&query), page, cookies)
                };
                for block in all_pages(0..=earlier - 1, fetch).await? {
                    whole.push_str(block["html"].as_str().ok_or_else(|| anyhow!("a block of the episode list has no episodes"))?);
                }
            }
            Ok(Some(whole))
        }
        Some(EpisodeApi::MonosChinos { url }) => {
            let index = json_of(CLIENT.get(&url), page, cookies).await?;
            let per_page = index["perpage"].as_u64().filter(|n| *n > 0);
            let total = index["eps"].as_array().map(|e| e.len() as u64);
            let (Some(per_page), Some(total), Some(list)) = (per_page, total, index["paginate_url"].as_str()) else {
                return Ok(None);
            };
            let list = page.join(list)?;
            if list.host_str() != page.host_str() {
                bail!("episode list on another host");
            }
            let pages = total.div_ceil(per_page).min(MAX_EPISODE_PAGES);
            if pages == 0 {
                return Ok(None);
            }
            let all = all_pages(1..=pages, |n| {
                let mut url = list.clone();
                url.set_query(Some(&format!("p={n}")));
                json_of(CLIENT.get(url), page, cookies)
            })
            .await?;
            let caps = monoschinos_caps(all)?;
            Ok(Some(serde_json::json!({ "caps": caps }).to_string()))
        }
    }
}

/// The items of every page, each with its episode URL, as the in-page script builds them.
fn jkanime_items(pages: Vec<serde_json::Value>, origin: &str, slug: &str) -> Result<Vec<serde_json::Value>> {
    let mut items = Vec::new();
    for mut page in pages {
        let Some(list) = page["data"].as_array_mut() else {
            bail!("a page of the episode list has no episodes");
        };
        for mut item in std::mem::take(list) {
            let number = match &item["number"] {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            if let Some(fields) = item.as_object_mut() {
                fields.insert("url".into(), format!("{origin}/{slug}/{number}/").into());
            }
            items.push(item);
        }
    }
    Ok(items)
}

/// How many pages the list has. An answer without it cannot be told apart from a partial list,
/// so it is not read as a single page.
fn jkanime_last_page(first: &serde_json::Value) -> Option<u64> {
    first["last_page"].as_u64()
}

fn monoschinos_caps(pages: Vec<serde_json::Value>) -> Result<Vec<serde_json::Value>> {
    let mut caps = Vec::new();
    for mut page in pages {
        match page["caps"].as_array_mut() {
            Some(list) => caps.append(list),
            None => bail!("a page of the episode list has no episodes"),
        }
    }
    Ok(caps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_without_network_does_not_need_the_browser_to_say_so() {
        #[derive(Debug)]
        struct Connect(std::io::Error);
        impl std::fmt::Display for Connect {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("client error (Connect)")
            }
        }
        impl std::error::Error for Connect {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        use std::io::ErrorKind;
        let connect = |kind| Connect(std::io::Error::from(kind));
        assert!(is_network_down(&connect(ErrorKind::NetworkUnreachable)));
        assert!(is_network_down(&connect(ErrorKind::HostUnreachable)));
        // A server that is there and says no is still worth the browser.
        assert!(!is_network_down(&connect(ErrorKind::ConnectionRefused)));
        assert!(!is_network_down(&connect(ErrorKind::InvalidData)));
    }

    #[test]
    fn jkanime_and_its_mirrors_are_asked_slowly() {
        for (host, millis) in [("jkanime.net", 400), ("www.jkanime.example", 400), ("tioanime.com", 80), ("other.example", 80)] {
            assert_eq!(spacing(host), Duration::from_millis(millis), "{host}");
        }
    }

    #[tokio::test]
    async fn requests_to_one_host_are_spaced() {
        let started = Instant::now();
        for _ in 0..3 {
            take_turn("spacing.test").await;
        }
        assert!(started.elapsed() >= Duration::from_millis(160));
    }

    #[tokio::test]
    async fn a_rate_limited_host_is_left_alone() {
        note_rate_limited("limited.test", &reqwest::header::HeaderMap::new());
        assert!(matches!(get("https://limited.test/x", false).await, Plain::Unreachable(_)));
    }

    #[test]
    fn pages_of_one_template_share_a_group() {
        assert_eq!(page_group("https://A.com/anime/x"), page_group("https://a.com/anime/y"));
        assert_eq!(page_group("https://a.com/directorio?p=1"), page_group("https://a.com/directorio?p=9"));
        assert_ne!(page_group("https://a.com/anime/x"), page_group("https://a.com/directorio?p=9"));
        assert_eq!(page_group("https://a.com/one-piece/"), page_group("https://a.com/naruto/"));
    }

    #[test]
    fn a_challenge_is_recognised_by_its_title_only() {
        assert!(is_challenge_title("<html><head><title>Just a moment...</title>"));
        assert!(!is_challenge_title("<title>One Piece</title><p>just a moment"));
        assert!(!is_challenge_title("ñ".repeat(9000).as_str()));
    }

    #[test]
    fn the_episode_endpoint_is_read_from_the_page_and_stays_on_its_host() {
        let base = url::Url::parse("https://jkanime.net/one-piece/").unwrap();
        let html = r#"<meta name="csrf-token" content="tok"><script>$.post('https://jkanime.net/ajax/episodes/12/' + p)</script>"#;
        assert_eq!(
            episode_api(html, &base),
            Some(EpisodeApi::Jkanime { prefix: "https://jkanime.net/ajax/episodes/12/".into(), token: "tok".into() })
        );
        assert_eq!(episode_api(&html.replace("jkanime.net/ajax", "evil.example/ajax"), &base), None);
        let list = r#"<div class="caplist" data-ajax="/ajax/caps/7"></div>"#;
        assert_eq!(
            episode_api(list, &base),
            Some(EpisodeApi::MonosChinos { url: "https://jkanime.net/ajax/caps/7".into() })
        );
        assert_eq!(episode_api("<p>nothing</p>", &base), None);
        let blocks = r#"<section data-abismo-episode-browser data-anime-id="86" data-blocks="4" data-endpoint="https://jkanime.net/wp-json/b"></section>"#;
        assert_eq!(
            episode_api(blocks, &base),
            Some(EpisodeApi::AnimeYt { url: "https://jkanime.net/wp-json/b".into(), id: 86, earlier: 3 })
        );
        assert_eq!(episode_api(&blocks.replace("jkanime.net/wp", "evil.example/wp"), &base), None);
    }

    #[test]
    fn jkanime_items_get_their_episode_url() {
        let pages = vec![serde_json::json!({ "data": [{ "number": 1 }] }), serde_json::json!({ "data": [{ "number": "2" }] })];
        let items = jkanime_items(pages, "https://jkanime.net", "x").unwrap();
        assert_eq!(items[0]["url"], "https://jkanime.net/x/1/");
        assert_eq!(items[1]["url"], "https://jkanime.net/x/2/");
    }

    #[test]
    fn a_page_without_its_list_fails_the_whole_episode_list() {
        let page = || serde_json::json!({ "data": [{ "number": 1 }], "caps": [{ "episodio": 1 }] });
        let bad = || serde_json::json!({ "message": "slow down" });
        assert!(jkanime_items(vec![page(), bad()], "https://jkanime.net", "x").is_err());
        assert!(monoschinos_caps(vec![page(), bad()]).is_err());
        assert_eq!(monoschinos_caps(vec![page(), page()]).unwrap().len(), 2);
        assert_eq!(jkanime_last_page(&serde_json::json!({ "last_page": 3 })), Some(3));
        assert_eq!(jkanime_last_page(&page()), None);
    }

    #[tokio::test]
    async fn every_page_is_fetched_in_order_and_one_failure_fails_the_list() {
        let ok = all_pages(1..=6, |n| async move { Ok(serde_json::json!(n)) }).await.unwrap();
        assert_eq!(ok, (1..=6).map(|n| serde_json::json!(n)).collect::<Vec<_>>());
        let bad = all_pages(1..=6, |n| async move { if n == 5 { bail!("no") } else { Ok(serde_json::json!(n)) } }).await;
        assert!(bad.is_err());
    }

    /// Which sites give their listing and episode lists without a browser. Run by hand:
    /// `cargo test --lib live_sites_over_plain_http -- --ignored --nocapture`.
    #[tokio::test]
    #[ignore = "network"]
    async fn live_sites_over_plain_http() {
        let mut tasks = Vec::new();
        for site in crate::adapter::all_sites() {
            tasks.push(tokio::spawn(async move {
                let Some(a) = crate::adapter::adapter_for(site.id) else { return };
                let page = |url: String, episodes: bool| async move {
                    match get(&url, episodes).await {
                        Plain::Page(p) => Ok(p),
                        Plain::UseBrowser => Err(format!("{url}: browser")),
                        Plain::Unreachable(e) => Err(format!("{url}: {e}")),
                    }
                };
                let listing = match page(a.airing_url(site.default_base_url), false).await {
                    Ok(p) => a.parse_airing(&p.html).unwrap_or_default(),
                    Err(e) => return println!("{}: listing {e}", site.id),
                };
                println!("{}: {} airing", site.id, listing.len());
                let search = page(a.search_url(site.default_base_url, "one piece"), false).await;
                let found = search.map(|p| a.parse_search_results(&p.html).unwrap_or_default());
                let long = match &found {
                    Ok(f) => f.iter().max_by_key(|s| s.title.eq_ignore_ascii_case("one piece")).map(|s| s.url.clone()),
                    Err(_) => None,
                };
                println!("{}: search {:?}", site.id, found.map(|f| f.len()));
                for url in listing.iter().take(2).map(|s| s.url.clone()).chain(long) {
                    match page(url.clone(), a.episode_fetch_script().is_some()).await {
                        Ok(p) => {
                            let eps = a.parse_series(p.extra.as_deref().unwrap_or(&p.html)).unwrap_or_default();
                            let max = eps.iter().filter_map(|e| e.number.parse::<f64>().ok()).fold(0.0, f64::max);
                            println!("{}: {} episodes, highest {max}: {url}", site.id, eps.len());
                        }
                        Err(e) => println!("{}: series {e}", site.id),
                    }
                }
            }));
        }
        for t in tasks {
            t.await.unwrap();
        }
    }
}
