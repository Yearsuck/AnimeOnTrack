//! The host: hands out the lasting key to whoever has the code, and the document to its clients.
use super::wire::{read_frame, write_frame, Answer, Channel, CodeExchange, Hello, Request, Stream, Welcome, MAGIC, PAIR, SYNC};
use super::{is_local, random_key, Key, PairError, Peer};
use crate::lock_util::LockRecover;
use crate::sync::doc::parse_doc;
use crate::sync::remote::{LocalFolderRemote, RemoteError, SyncRemote};
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub const CODE_LIFE: Duration = Duration::from_secs(10 * 60);
/// A code has a million values, so five guesses are no risk.
const GUESSES: u8 = 5;
const HANDSHAKE: Duration = Duration::from_secs(10);
const IDLE: Duration = Duration::from_secs(60);
const AT_ONCE: usize = 16;

/// The document is written by the host's own sync and by its clients: one at a time.
pub static DOCUMENT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Clone)]
struct Shown {
    code: String,
    until: Instant,
    left: u8,
}

/// The code on screen, if any.
#[derive(Default)]
pub struct Code(Mutex<Option<Shown>>);

impl Code {
    pub const fn none() -> Self {
        Code(Mutex::new(None))
    }

    pub fn show(&self) -> Result<String, PairError> {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).map_err(|e| PairError::Other(e.to_string()))?;
        let code = format!("{:06}", u64::from_be_bytes(bytes) % 1_000_000);
        *self.0.lock_or_recover() = Some(Shown { code: code.clone(), until: Instant::now() + CODE_LIFE, left: GUESSES });
        Ok(code)
    }

    pub fn hide(&self) {
        *self.0.lock_or_recover() = None;
    }

    /// The code and the time it has left.
    pub fn current(&self) -> Option<(String, Duration)> {
        let mut shown = self.0.lock_or_recover();
        if shown.as_ref().is_some_and(|s| s.left == 0 || s.until <= Instant::now()) {
            *shown = None;
        }
        shown.as_ref().map(|s| (s.code.clone(), s.until.saturating_duration_since(Instant::now())))
    }

    /// Spends a guess before it is checked, so that many at once do not get more than their share.
    fn spend(&self, code: &str) -> bool {
        match self.0.lock_or_recover().as_mut() {
            Some(s) if s.code == code && s.left > 0 && s.until > Instant::now() => {
                s.left -= 1;
                true
            }
            _ => false,
        }
    }
}

/// What the host needs from the app.
pub trait Host: Send + Sync + 'static {
    fn me(&self) -> Hello;
    fn code(&self) -> &Code;
    fn key_of(&self, client: &str) -> Option<Key>;
    fn add(&self, client: Peer) -> impl Future<Output = Result<(), PairError>> + Send;
    fn left(&self, client: &str) -> impl Future<Output = ()> + Send;
    fn seen(&self, client: &str);
    /// Changes of this device that are not in the document.
    fn dirty(&self) -> bool;
    /// Syncs this device with the document.
    fn publish(&self) -> impl Future<Output = Result<(), String>> + Send;
    fn folder(&self) -> PathBuf;
}

pub async fn serve<H: Host>(listener: TcpListener, host: Arc<H>) {
    let room = Arc::new(tokio::sync::Semaphore::new(AT_ONCE));
    loop {
        let Ok((stream, from)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        if !is_local(from.ip()) {
            continue;
        }
        let Ok(place) = room.clone().try_acquire_owned() else { continue };
        let host = host.clone();
        tauri::async_runtime::spawn(async move {
            let _ = attend(stream, host).await;
            drop(place);
        });
    }
}

fn late<E>(_: E) -> PairError {
    PairError::Offline
}

pub async fn attend<S: Stream + 'static, H: Host>(mut stream: S, host: Arc<H>) -> Result<(), PairError> {
    let mut start = [0u8; 6];
    tokio::time::timeout(HANDSHAKE, stream.read_exact(&mut start)).await.map_err(late)??;
    if &start[..5] != MAGIC {
        return Ok(());
    }
    match start[5] {
        PAIR => tokio::time::timeout(HANDSHAKE * 3, pair(stream, host)).await.map_err(late)?,
        SYNC => {
            let (client, channel) = tokio::time::timeout(HANDSHAKE, recognise(stream, &host)).await.map_err(late)??;
            requests(client, channel, host).await
        }
        _ => Ok(()),
    }
}

async fn pair<S: Stream, H: Host>(mut stream: S, host: Arc<H>) -> Result<(), PairError> {
    let Some((code, _)) = host.code().current() else { return Ok(()) };
    let theirs = read_frame(&mut stream).await?;
    let (exchange, mine) = CodeExchange::start(&code, true);
    write_frame(&mut stream, &mine).await?;
    let key = exchange.finish(&theirs);
    if !host.code().spend(&code) {
        return Ok(());
    }
    let mut channel = Channel::open(stream, &key?, MAGIC, true).await?;
    let (hello, _): (Hello, _) = channel.receive().await?;
    let lasting = random_key()?;
    host.add(Peer::new(hello.id, &hello.name, &lasting)).await?;
    host.code().hide();
    let me = host.me();
    channel.send(&Welcome { id: me.id, name: me.name, key: lasting }, &[]).await
}

async fn recognise<S: Stream, H: Host>(mut stream: S, host: &Arc<H>) -> Result<(String, Channel<S>), PairError> {
    let id = read_frame(&mut stream).await?;
    let client = String::from_utf8_lossy(&id).into_owned();
    let Some(key) = host.key_of(&client) else {
        stream.write_u8(0).await?;
        return Err(PairError::Removed);
    };
    stream.write_u8(1).await?;
    let channel = Channel::open(stream, &key, &id, true).await?;
    host.seen(&client);
    Ok((client, channel))
}

async fn requests<S: Stream, H: Host>(client: String, mut channel: Channel<S>, host: Arc<H>) -> Result<(), PairError> {
    let folder = LocalFolderRemote::new(host.folder());
    let failed = |error: String| (Answer::Failed { error }, Vec::new());
    loop {
        let (request, body) = tokio::time::timeout(IDLE, channel.receive::<Request>()).await.map_err(late)??;
        // Removed while the connection was open.
        if host.key_of(&client).is_none() {
            return Err(PairError::Removed);
        }
        let mut stored = false;
        let (answer, body) = match request {
            Request::Peek => match folder.get().await {
                Ok(doc) => (Answer::State { etag: doc.map(|(_, etag)| etag), dirty: host.dirty() }, Vec::new()),
                Err(e) => failed(e.to_string()),
            },
            Request::Get => match host.publish().await {
                Err(e) => failed(e),
                Ok(()) => match folder.get().await {
                    Ok(Some((bytes, etag))) => (Answer::Doc { etag: Some(etag) }, bytes),
                    Ok(None) => (Answer::Doc { etag: None }, Vec::new()),
                    Err(e) => failed(e.to_string()),
                },
            },
            Request::Put { if_match } => match parse_doc(&body) {
                Err(e) => failed(e.to_string()),
                Ok(_) => {
                    let _alone = DOCUMENT.lock().await;
                    match folder.put(&body, if_match.as_deref()).await {
                        Ok(etag) => {
                            stored = true;
                            (Answer::Stored { etag }, Vec::new())
                        }
                        Err(RemoteError::Conflict) => (Answer::Conflict, Vec::new()),
                        Err(e) => failed(e.to_string()),
                    }
                }
            },
            Request::Leave => {
                host.left(&client).await;
                (Answer::Bye, Vec::new())
            }
        };
        let last = answer == Answer::Bye;
        // Or removed while the answer waited for a sync.
        if !last && host.key_of(&client).is_none() {
            return Err(PairError::Removed);
        }
        channel.send(&answer, &body).await?;
        if last {
            return Ok(());
        }
        if stored {
            // On its own: the client does not wait for it, and leaving must not cut it short.
            let host = host.clone();
            tauri::async_runtime::spawn(async move {
                let _ = host.publish().await;
            });
        }
    }
}
