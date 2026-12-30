//! The base of every HTTP client that asks a site for something: names resolve to public
//! addresses only and every redirect is checked. The first URL is not: a caller that takes it
//! from outside checks it with `is_safe_external_url`. Each one adds its headers and timeouts.
//!
//! `downloader.rs` keeps a client of its own: an unsafe hop ends the chain there, without
//! being an error.

use crate::scraper_engine::is_safe_external_url;

const MAX_REDIRECTS: usize = 5;

/// A client that resolves names to public addresses only and checks every redirect.
/// Vetting the first URL is not enough: a public host can still answer with a redirect to
/// localhost or to the local network.
pub fn client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .dns_resolver(crate::safe_dns::PublicResolver::shared())
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            match refusal(attempt.previous().len(), attempt.url().as_str()) {
                Some(why) => attempt.error(why),
                None => attempt.follow(),
            }
        }))
}

/// Why a redirect to `url`, after `hops` requests, is not followed.
fn refusal(hops: usize, url: &str) -> Option<&'static str> {
    if hops >= MAX_REDIRECTS {
        Some("too many redirects")
    } else if !is_safe_external_url(url) {
        Some("unsafe redirect")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn only_a_short_chain_of_public_addresses_is_followed() {
        assert_eq!(refusal(1, "https://example.com/a"), None);
        assert_eq!(refusal(4, "https://example.com/a"), None);
        assert_eq!(refusal(5, "https://example.com/a"), Some("too many redirects"));
        for url in ["http://127.0.0.1/", "http://192.168.1.1/", "http://localhost/", "file:///etc/passwd"] {
            assert_eq!(refusal(1, url), Some("unsafe redirect"), "{url}");
        }
    }

    #[tokio::test]
    async fn a_redirect_to_this_computer_fails_the_request() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let _ = socket.read(&mut [0u8; 1024]).await;
                let answer = format!("HTTP/1.1 302 Found\r\nlocation: http://{at}/inside\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
                let _ = socket.write_all(answer.as_bytes()).await;
            }
        });
        let failed = client_builder().build().unwrap().get(format!("http://{at}/")).send().await.unwrap_err();
        let causes = std::iter::successors(std::error::Error::source(&failed), |e| e.source());
        assert!(causes.map(ToString::to_string).any(|cause| cause == "unsafe redirect"), "{failed:?}");
    }
}
