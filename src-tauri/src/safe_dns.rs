//! A DNS resolver for the HTTP clients (see `safe_http.rs`) that drops private, loopback and link-local answers.
//! `is_safe_external_url` only sees literal IPs: a hostname that resolves to an internal
//! address (a hostile mirror, DNS rebinding) is caught here, at connection time.

use std::net::SocketAddr;
use std::sync::Arc;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

use crate::scraper_engine::is_safe_ip;

/// The public addresses among `addrs`.
pub fn public_only(addrs: impl IntoIterator<Item = SocketAddr>) -> Vec<SocketAddr> {
    addrs.into_iter().filter(|a| is_safe_ip(a.ip())).collect()
}

#[derive(Debug, Default, Clone, Copy)]
pub struct PublicResolver;

impl PublicResolver {
    pub fn shared() -> Arc<Self> {
        Arc::new(Self)
    }
}

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public = public_only(found);
            if public.is_empty() {
                let refused: Box<dyn std::error::Error + Send + Sync> =
                    format!("{} resolves only to private addresses", name.as_str()).into();
                return Err(refused);
            }
            let addrs: Addrs = Box::new(public.into_iter());
            Ok(addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn private_loopback_and_link_local_answers_are_dropped() {
        let kept = public_only([
            addr("127.0.0.1:0"),
            addr("10.1.2.3:0"),
            addr("192.168.0.9:0"),
            addr("169.254.169.254:0"),
            addr("100.64.0.1:0"),
            addr("[::1]:0"),
            addr("[fe80::1]:0"),
            addr("[fd00::1]:0"),
            addr("[::ffff:10.0.0.1]:0"),
            addr("93.184.216.34:0"),
            addr("[2606:4700::1111]:0"),
        ]);
        assert_eq!(kept, [addr("93.184.216.34:0"), addr("[2606:4700::1111]:0")]);
    }

    #[test]
    fn a_name_that_resolves_to_localhost_is_refused() {
        let err = tauri::async_runtime::block_on(async {
            PublicResolver.resolve("localhost".parse().unwrap()).await.err()
        });
        assert!(err.is_some());
    }
}
