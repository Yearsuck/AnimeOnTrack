//! What every source site's requests share: the client, the pacing, bounded retries and
//! size-capped reading.

use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result as AnyResult};

use super::source::status_error;
use crate::cover_cache::check_payload_limit;
use crate::retry::{retry_with_hint, RetryPolicy};
use crate::scraper_engine::is_safe_external_url;

const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"));

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(8))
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
        .expect("failed to build reqwest client for the manga sources")
});

/// Someone is looking at a spinner, or nobody is waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// A chapter being opened: skips the queue of background requests and gives up sooner, so
    /// the reader can fall back to another source.
    Reader,
    Background,
}

impl Pace {
    fn timeout(self) -> Duration {
        Duration::from_secs(if self == Self::Reader { 8 } else { 15 })
    }

    fn policy(self) -> RetryPolicy {
        let (max_attempts, base) = if self == Self::Reader { (2, 300) } else { (3, 1000) };
        RetryPolicy {
            max_attempts,
            base: Duration::from_millis(base),
            factor: 2.0,
            max_delay: Duration::from_secs(10),
            jitter: 0.2,
        }
    }
}

/// When the next request of each pace may start.
#[derive(Default)]
struct Slots {
    reader: Option<Instant>,
    background: Option<Instant>,
}

impl Slots {
    const fn new() -> Self {
        Self { reader: None, background: None }
    }

    /// Reserve a start time. Background requests queue `gap` apart; the reader's go ahead of
    /// them, half a gap apart among themselves, and push the queue back.
    fn reserve(&mut self, pace: Pace, now: Instant, gap: Duration) -> Instant {
        match pace {
            Pace::Reader => {
                let at = self.reader.map_or(now, |t| t.max(now));
                self.reader = Some(at + gap / 2);
                self.background = Some(self.background.map_or(at + gap, |t| t.max(at + gap)));
                at
            }
            Pace::Background => {
                let at = self.background.map_or(now, |t| t.max(now));
                self.background = Some(at + gap);
                at
            }
        }
    }
}

/// An answer that is not worth repeating, whatever its status.
pub struct Reply {
    pub status: reqwest::StatusCode,
    pub headers: reqwest::header::HeaderMap,
    pub body: String,
}

/// One source site: its name in error messages and how far apart its requests go.
pub struct Site {
    name: &'static str,
    gap: Duration,
    slots: Mutex<Slots>,
}

impl Site {
    /// At most two background requests per second.
    pub const fn new(name: &'static str) -> Self {
        Self { name, gap: Duration::from_millis(500), slots: Mutex::new(Slots::new()) }
    }

    async fn wait_turn(&self, pace: Pace) {
        let now = Instant::now();
        let at = self.slots.lock().unwrap_or_else(|e| e.into_inner()).reserve(pace, now, self.gap);
        let wait = at.saturating_duration_since(now);
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }

    /// Send with bounded retries on network errors, 429 and 5xx; any other status is returned.
    pub async fn send(
        &self,
        pace: Pace,
        context: &str,
        build: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
    ) -> AnyResult<Reply> {
        let name = self.name;
        retry_with_hint(
            pace.policy(),
            || async {
                self.wait_turn(pace).await;
                let resp = build(&CLIENT)
                    .timeout(pace.timeout())
                    .send()
                    .await
                    .map_err(|e| anyhow!("{name} request failed ({context}): {}", root_cause(&e)))?;
                let status = resp.status();
                if status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                    return Err(anyhow!("{name} HTTP {status} ({context})"));
                }
                let headers = resp.headers().clone();
                let body = read_capped(resp, MAX_BODY_BYTES)
                    .await
                    .map_err(|e| anyhow::Error::new(e).context(format!("failed reading {name} response ({context})")))?;
                Ok(Reply { status, headers, body })
            },
            is_worth_retrying,
            |_| None,
        )
        .await
    }

    /// The body of a successful answer; a 404 is a [`super::source::NotFound`].
    pub fn body(&self, reply: Reply, context: &str) -> AnyResult<String> {
        if reply.status.is_success() {
            Ok(reply.body)
        } else {
            Err(status_error(reply.status, format!("{} HTTP {} ({context})", self.name, reply.status)))
        }
    }

    pub async fn get(&self, pace: Pace, context: &str, url: &str) -> AnyResult<String> {
        let reply = self.send(pace, context, |client| client.get(url)).await?;
        self.body(reply, context)
    }
}

/// reqwest's own message stops at "error sending request": what went wrong is underneath.
pub fn root_cause(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        return "timed out".into();
    }
    let mut cause: &dyn std::error::Error = err;
    while let Some(next) = cause.source() {
        cause = next;
    }
    cause.to_string()
}

/// Weeb Central lists the 3,800 chapters of Martial Peak in 7 MB of HTML.
pub const MAX_BODY_BYTES: usize = 12 * 1024 * 1024;

#[derive(Debug)]
pub enum BodyError {
    /// Asking again would get the same body: not to be retried.
    TooLarge(usize),
    Read(reqwest::Error),
}

impl std::fmt::Display for BodyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge(size) => write!(f, "response body too large (at least {size} bytes)"),
            Self::Read(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for BodyError {}

/// False for an oversized body, which would only be downloaded again.
pub fn is_worth_retrying(err: &anyhow::Error) -> bool {
    !matches!(err.downcast_ref::<BodyError>(), Some(BodyError::TooLarge(_)))
}

/// The body as UTF-8 text, giving up as soon as it passes `cap` bytes.
pub async fn read_capped(mut resp: reqwest::Response, cap: usize) -> Result<String, BodyError> {
    if let Some(len) = resp.content_length() {
        if len > cap as u64 {
            return Err(BodyError::TooLarge(len as usize));
        }
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(BodyError::Read)? {
        check_payload_limit(bytes.len(), chunk.len(), cap).map_err(BodyError::TooLarge)?;
        bytes.extend_from_slice(&chunk);
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reader_goes_ahead_of_the_background_queue() {
        let gap = Duration::from_millis(500);
        let now = Instant::now();
        let mut slots = Slots::new();
        let queued: Vec<_> = (0..3).map(|_| slots.reserve(Pace::Background, now, gap)).collect();
        assert_eq!(queued, [now, now + gap, now + gap * 2]);
        assert_eq!(slots.reserve(Pace::Reader, now, gap), now);
        assert_eq!(slots.reserve(Pace::Reader, now, gap), now + gap / 2);
        assert_eq!(slots.reserve(Pace::Background, now, gap), now + gap * 3);
        let later = now + gap * 10;
        slots.reserve(Pace::Reader, later, gap);
        assert_eq!(slots.reserve(Pace::Background, later, gap), later + gap);
    }

    fn response(len: usize) -> reqwest::Response {
        reqwest::Response::from(tauri::http::Response::new(vec![b'a'; len]))
    }

    #[tokio::test]
    async fn bodies_are_read_up_to_the_cap() {
        assert_eq!(read_capped(response(8), 8).await.unwrap(), "aaaaaaaa");
        assert!(matches!(read_capped(response(9), 8).await, Err(BodyError::TooLarge(_))));
    }

    #[test]
    fn an_oversized_body_is_recognised_under_added_context() {
        let err = anyhow::Error::new(BodyError::TooLarge(9)).context("reading");
        assert!(!is_worth_retrying(&err));
        assert!(is_worth_retrying(&anyhow::anyhow!("MangaTaro HTTP 503")));
    }
}
