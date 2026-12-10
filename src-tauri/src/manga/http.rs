//! Size-capped reading of the source sites' responses.

use crate::cover_cache::check_payload_limit;

pub const MAX_BODY_BYTES: usize = 5 * 1024 * 1024;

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
