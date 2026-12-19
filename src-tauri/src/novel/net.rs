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
            pacer.wait().await;
            let resp = make().send().await.map_err(|e| E::Retry(anyhow!("{site} request failed: {e}")))?;
            let status = resp.status();
            if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                return Err(E::Retry(anyhow!("{site} HTTP {status}")));
            }
            if !status.is_success() {
                return Err(E::Fatal(status_error(status, format!("{site} HTTP {status}"))));
            }
            read_capped(resp, MAX_BODY_BYTES).await.map_err(|e| match e {
                BodyError::Read(_) => E::Retry(anyhow!("failed reading {site} response: {e}")),
                BodyError::TooLarge(_) => E::Fatal(anyhow!("{site} {e}")),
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
