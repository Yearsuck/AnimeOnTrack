//! The client: joins with the code, and then reads and writes the document of the host.
use super::wire::{read_frame, write_frame, Answer, Channel, CodeExchange, Hello, Request, Welcome, MAGIC, PAIR, SYNC};
use super::{discovery, is_local, PairError, Peer};
use crate::lock_util::LockRecover;
use crate::sync::remote::{RemoteError, SyncRemote};
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// How many of the devices that answer a search get the code, each of them one guess at it.
const TRIES: usize = 5;
const CONNECT: Duration = Duration::from_secs(2);
const HANDSHAKE: Duration = Duration::from_secs(10);
/// The tests only wait it out, to see that nobody answers.
const SEARCH: Duration = Duration::from_millis(if cfg!(test) { 250 } else { 2500 });
/// The host syncs its own changes before it answers.
const ANSWER: Duration = Duration::from_secs(90);

/// `192.168.1.20` or `192.168.1.20:5000`, of a private network.
pub fn parse_address(text: &str, port: u16) -> Result<SocketAddr, PairError> {
    let text = text.trim();
    let address = text.parse::<SocketAddr>().or_else(|_| text.parse::<IpAddr>().map(|ip| SocketAddr::new(ip, port)));
    address.ok().filter(|a| is_local(a.ip())).ok_or(PairError::BadAddress)
}

async fn dial(address: SocketAddr, kind: u8) -> Result<TcpStream, PairError> {
    let connected = tokio::time::timeout(CONNECT, TcpStream::connect(address)).await;
    let mut stream = connected.map_err(|_| PairError::Offline)?.map_err(|_| PairError::Offline)?;
    let _ = stream.set_nodelay(true);
    let mut start = MAGIC.to_vec();
    start.push(kind);
    stream.write_all(&start).await?;
    Ok(stream)
}

/// Pairs with the device that shows `code`: the one at `address`, or whichever answers.
pub async fn join(code: &str, me: Hello, address: Option<SocketAddr>, port: u16) -> Result<Peer, PairError> {
    let addresses = match address {
        Some(address) => vec![address],
        None => discovery::find(None, port, SEARCH).await?,
    };
    let mut worst = PairError::NotFound;
    for address in addresses.into_iter().take(TRIES) {
        let tried = tokio::time::timeout(HANDSHAKE * 3, join_at(code, &me, address)).await;
        match tried.unwrap_or(Err(PairError::Offline)) {
            Ok(host) => return Ok(host),
            // More telling than the silence of another device.
            Err(PairError::WrongCode) => worst = PairError::WrongCode,
            Err(e) if worst == PairError::NotFound => worst = e,
            Err(_) => {}
        }
    }
    Err(worst)
}

async fn join_at(code: &str, me: &Hello, address: SocketAddr) -> Result<Peer, PairError> {
    let mut stream = dial(address, PAIR).await?;
    let (exchange, mine) = CodeExchange::start(code, false);
    // It hangs up at once when it shows no code.
    write_frame(&mut stream, &mine).await.map_err(|_| PairError::NotFound)?;
    let theirs = read_frame(&mut stream).await.map_err(|_| PairError::NotFound)?;
    let key = exchange.finish(&theirs)?;
    // And here when the code is another one.
    let mut channel = Channel::open(stream, &key, MAGIC, false).await.map_err(|_| PairError::WrongCode)?;
    channel.send(me, &[]).await?;
    let (welcome, _): (Welcome, _) = channel.receive().await?;
    let mut host = Peer::new(welcome.id, &welcome.name, &welcome.key);
    host.address = Some(address.to_string());
    Ok(host)
}

/// The document of the host, over one connection.
pub struct PeerRemote {
    channel: tokio::sync::Mutex<Channel<TcpStream>>,
    pub address: SocketAddr,
    /// The version of the document this client saw last.
    etag: Mutex<Option<String>>,
}

impl PeerRemote {
    /// Where it was last time, or else wherever it is now.
    pub async fn connect(host: &Peer, me: &str, port: u16) -> Result<Self, PairError> {
        let last = host.address.as_deref().and_then(|a| parse_address(a, port).ok());
        let mut removed = false;
        if let Some(address) = last {
            match Self::connect_at(host, me, address).await {
                Ok(remote) => return Ok(remote),
                // Another device may have that address today, so the network is asked all the same.
                Err(e) => {
                    crate::file_log::info(&format!("[pair] not at its last address: {e}"));
                    removed = e == PairError::Removed;
                }
            }
        }
        match discovery::find(Some(&host.id), port, SEARCH).await?.first() {
            Some(address) => Self::connect_at(host, me, *address).await,
            // Where no search gets through (Tailscale), that answer is all there will ever be.
            None if removed => Err(PairError::Removed),
            None => Err(PairError::Offline),
        }
    }

    async fn connect_at(host: &Peer, me: &str, address: SocketAddr) -> Result<Self, PairError> {
        let key = host.key().ok_or(PairError::Removed)?;
        let open = async {
            let mut stream = dial(address, SYNC).await?;
            write_frame(&mut stream, me.as_bytes()).await?;
            if stream.read_u8().await? == 0 {
                return Err(PairError::Removed);
            }
            Channel::open(stream, &key, me.as_bytes(), false).await
        };
        let channel = tokio::time::timeout(HANDSHAKE, open).await.map_err(|_| PairError::Offline)?;
        let channel = channel.map_err(|e| if e == PairError::Removed { e } else { PairError::Offline })?;
        Ok(PeerRemote { channel: tokio::sync::Mutex::new(channel), address, etag: Mutex::new(None) })
    }

    async fn ask(&self, request: Request, body: &[u8]) -> Result<(Answer, Vec<u8>), PairError> {
        let mut channel = self.channel.lock().await;
        let exchange = async {
            channel.send(&request, body).await?;
            channel.receive::<Answer>().await
        };
        match tokio::time::timeout(ANSWER, exchange).await {
            Ok(Ok((Answer::Failed { error }, _))) => Err(PairError::Other(error)),
            Ok(Ok(answer)) => Ok(answer),
            // Switched off or out of reach half way.
            Ok(Err(_)) | Err(_) => Err(PairError::Offline),
        }
    }

    /// The version of the document, and whether the host has changes to put in it.
    pub async fn peek(&self) -> Result<(Option<String>, bool), PairError> {
        match self.ask(Request::Peek, &[]).await? {
            (Answer::State { etag, dirty }, _) => Ok((etag, dirty)),
            _ => Err(unexpected()),
        }
    }

    pub async fn leave(&self) -> Result<(), PairError> {
        self.ask(Request::Leave, &[]).await.map(|_| ())
    }

    pub fn last_etag(&self) -> Option<String> {
        self.etag.lock_or_recover().clone()
    }
}

fn unexpected() -> PairError {
    PairError::Other("the other device answered something else: update AnimeOnTrack on both".into())
}

fn as_remote(e: PairError) -> RemoteError {
    RemoteError::Other(e.to_string())
}

impl SyncRemote for PeerRemote {
    async fn get(&self) -> Result<Option<(Vec<u8>, String)>, RemoteError> {
        match self.ask(Request::Get, &[]).await.map_err(as_remote)? {
            (Answer::Doc { etag }, bytes) => {
                *self.etag.lock_or_recover() = etag.clone();
                Ok(etag.map(|etag| (bytes, etag)))
            }
            _ => Err(as_remote(unexpected())),
        }
    }

    async fn put(&self, bytes: &[u8], if_match: Option<&str>) -> Result<String, RemoteError> {
        let request = Request::Put { if_match: if_match.map(str::to_string) };
        match self.ask(request, bytes).await.map_err(as_remote)? {
            (Answer::Stored { etag }, _) => {
                *self.etag.lock_or_recover() = Some(etag.clone());
                Ok(etag)
            }
            (Answer::Conflict, _) => Err(RemoteError::Conflict),
            _ => Err(as_remote(unexpected())),
        }
    }
}
