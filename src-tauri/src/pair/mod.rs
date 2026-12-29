//! Two devices of one person in step over the home network, without any account.
//!
//! One device shows a six-digit code and becomes the **host**: it keeps the shared document of
//! `sync/` in a folder of its own. The other types the code and becomes a **client**, whose
//! [`remote::PeerRemote`] reads and writes that document over the network. The merge and its rules
//! are those of a shared folder, so there may be several clients, all through the host.
//!
//! Nothing here knows Tauri nor the database: `commands/pair.rs` joins the pieces.
pub mod discovery;
pub mod remote;
pub mod server;
pub mod wire;

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr};

/// TCP for the documents and UDP for the search.
pub const PORT: u16 = 47615;

pub type Key = [u8; 32];

/// `AOT_PAIR_PORT` lets two copies of the app on one computer be tried together.
pub fn port() -> u16 {
    std::env::var("AOT_PAIR_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(PORT)
}

/// What the screen has words for: `Display` gives the tag it looks for (`lib/pairing.ts`).
#[derive(Debug, Clone, PartialEq)]
pub enum PairError {
    /// The other device is off, away or with the app closed.
    Offline,
    /// No device is showing a code.
    NotFound,
    WrongCode,
    /// The other device does not know this one any more.
    Removed,
    BadAddress,
    Other(String),
}

impl std::fmt::Display for PairError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PairError::Offline => write!(f, "pair:offline"),
            PairError::NotFound => write!(f, "pair:not-found"),
            PairError::WrongCode => write!(f, "pair:wrong-code"),
            PairError::Removed => write!(f, "pair:removed"),
            PairError::BadAddress => write!(f, "pair:bad-address"),
            PairError::Other(e) => write!(f, "{e}"),
        }
    }
}

impl From<PairError> for String {
    fn from(e: PairError) -> String {
        e.to_string()
    }
}

impl From<std::io::Error> for PairError {
    fn from(e: std::io::Error) -> Self {
        PairError::Other(e.to_string())
    }
}

/// The other end, and the key only the two of them have.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Peer {
    pub id: String,
    pub name: String,
    key: String,
    /// Where the host answered last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
}

impl Peer {
    pub fn new(id: String, name: &str, key: &Key) -> Self {
        let key = base64::engine::general_purpose::STANDARD.encode(key);
        Peer { id, name: clean_name(name), key, address: None }
    }

    pub fn key(&self) -> Option<Key> {
        base64::engine::general_purpose::STANDARD.decode(&self.key).ok()?.try_into().ok()
    }
}

/// Who this device is paired with. Never a host and a client at once: there is one shared document.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pairing {
    #[serde(default)]
    pub host: Option<Peer>,
    #[serde(default)]
    pub clients: Vec<Peer>,
}

impl Pairing {
    pub fn is_empty(&self) -> bool {
        self.host.is_none() && self.clients.is_empty()
    }
}

/// A name that came from another computer, to be shown on screen.
pub fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    match name.trim() {
        "" => "AnimeOnTrack".to_string(),
        name => name.to_string(),
    }
}

/// Addresses of a home network or a private one (Tailscale and the like). Nobody else is answered.
pub fn is_local(ip: IpAddr) -> bool {
    let IpAddr::V4(ip) = ip else { return false };
    let shared = u32::from(ip) & 0xffc0_0000 == u32::from(Ipv4Addr::new(100, 64, 0, 0));
    ip.is_private() || ip.is_loopback() || ip.is_link_local() || shared
}

pub fn random_key() -> Result<Key, PairError> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|e| PairError::Other(e.to_string()))?;
    Ok(key)
}

#[cfg(test)]
mod tests;
