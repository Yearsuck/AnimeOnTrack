//! HTTP for the text sources: one client per site, paced, retried, size-capped.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};

use super::source::status_error;
use crate::manga::http::{read_capped, BodyError};
use crate::retry::{retry_with_hint, RetryPolicy};
use crate::scraper_engine::is_safe_external_url;

pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// A chapter, or a whole volume on one wiki page, is far below this.
pub const MAX_BODY_BYTES: usize = 5 * 1024 * 1024;
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"));

/// A client that resolves only public addresses and follows only safe redirects.
pub fn build_client(site: &str) -> reqwest::Client {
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
        .unwrap_or_else(|e| panic!("failed to build reqwest client for {site}: {e}"))
}

/// Keeps one site's requests at least `gap` apart.
pub struct Pacer {
    next: Mutex<Option<Instant>>,
    gap: Duration,
}

impl Pacer {
    pub const fn new(gap: Duration) -> Self {
        Self { next: Mutex::new(None), gap }
    }

    pub async fn wait(&self) {
        let wait = {
            let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let at = next.map_or(now, |n| n.max(now));
            *next = Some(at + self.gap);
            at.saturating_duration_since(now)
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

/// Send what `make` builds (GET or POST), retrying 429, 5xx and read errors.
/// A 404 becomes a [`super::source::NotFound`].
pub async fn send_text(site: &str, pacer: &Pacer, make: impl Fn() -> reqwest::RequestBuilder) -> Result<String> {
    send(site, pacer, make, |resp| read_capped(resp, MAX_BODY_BYTES)).await
}

/// [`send_text`] that stops downloading once `marker` has arrived: a table of contents at the
/// top of a page that holds a whole volume.
pub async fn send_text_until(
    site: &str,
    pacer: &Pacer,
    make: impl Fn() -> reqwest::RequestBuilder,
    marker: &str,
) -> Result<String> {
    send(site, pacer, make, |resp| read_until(resp, marker)).await
}

async fn read_until(mut resp: reqwest::Response, marker: &str) -> std::result::Result<String, BodyError> {
    let marker = marker.as_bytes();
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(BodyError::Read)? {
        let from = bytes.len().saturating_sub(marker.len());
        bytes.extend_from_slice(&chunk);
        if bytes[from..].windows(marker.len()).any(|w| w == marker) {
            break;
        }
        if bytes.len() > MAX_BODY_BYTES {
            return Err(BodyError::TooLarge(bytes.len()));
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The longest `Retry-After` waited for; a longer one is told to the user.
const MAX_WAIT: Duration = Duration::from_secs(10);

fn retry_after(resp: &reqwest::Response) -> Option<Duration> {
    resp.headers().get(reqwest::header::RETRY_AFTER)?.to_str().ok()?.trim().parse().ok().map(Duration::from_secs)
}

/// A binary body of at most `cap` bytes.
pub async fn read_bytes(mut resp: reqwest::Response, cap: usize) -> std::result::Result<Vec<u8>, BodyError> {
    let expected = resp.content_length().unwrap_or(0) as usize;
    if expected > cap {
        return Err(BodyError::TooLarge(expected));
    }
    let mut bytes = Vec::with_capacity(expected);
    while let Some(chunk) = resp.chunk().await.map_err(BodyError::Read)? {
        if bytes.len() + chunk.len() > cap {
            return Err(BodyError::TooLarge(bytes.len() + chunk.len()));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// The request loop behind every fetch: paced, retried, `read` turns the answer into a value.
pub async fn send<T, F>(
    site: &str,
    pacer: &Pacer,
    make: impl Fn() -> reqwest::RequestBuilder,
    read: impl Fn(reqwest::Response) -> F,
) -> Result<T>
where
    F: std::future::Future<Output = std::result::Result<T, BodyError>>,
{
    enum E {
        Retry(anyhow::Error, Option<Duration>),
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
            pacer.wait().await;
            let resp = make().send().await.map_err(|e| E::Retry(anyhow!("{site} request failed: {e}"), None))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                let wait = retry_after(&resp);
                return match wait {
                    Some(w) if w > MAX_WAIT => {
                        Err(E::Fatal(anyhow!("{site} asks to wait {} seconds: try again later", w.as_secs())))
                    }
                    _ => Err(E::Retry(anyhow!("{site} HTTP {status}"), wait)),
                };
            }
            if !status.is_success() {
                return Err(E::Fatal(status_error(status, format!("{site} HTTP {status}"))));
            }
            read(resp).await.map_err(|e| match e {
                BodyError::Read(_) => E::Retry(anyhow!("failed reading {site} response: {e}"), None),
                BodyError::TooLarge(_) => E::Fatal(anyhow!("{site} {e}")),
            })
        },
        |e| matches!(e, E::Retry(..)),
        |e| match e {
            E::Retry(_, wait) => *wait,
            E::Fatal(_) => None,
        },
    )
    .await;
    result.map_err(|e| match e {
        E::Retry(err, _) | E::Fatal(err) => err,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_marked_read_stops_at_the_marker_or_the_end() {
        let body = |s: &str| reqwest::Response::from(tauri::http::Response::new(s.as_bytes().to_vec()));
        assert!(read_until(body("<nav>toc</nav><main>"), "</nav>").await.unwrap().contains("toc</nav>"));
        assert_eq!(read_until(body("no marker"), "</nav>").await.unwrap(), "no marker");
    }
}
