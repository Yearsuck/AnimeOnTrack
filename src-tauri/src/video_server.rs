//! Hands the player the file of the episode on screen over HTTP. WebKit, the engine on Linux and
//! macOS, refuses a video of the `asset:` protocol in a page of the packaged app, which lives at
//! `tauri://localhost` (from the `http://localhost` of `tauri dev` it plays: test it on a build).
//!
//! It listens on this computer only, and serves one file at a time under an address nobody can
//! guess.

#![cfg_attr(any(windows, mobile), allow(dead_code))]

use crate::lock_util::LockRecover;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static PORT: OnceLock<u16> = OnceLock::new();
/// Name in the address, and the file behind it.
static SERVED: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);

/// Address of `file` until the next one, or until `forget`.
pub async fn address(file: &Path) -> Result<String, String> {
    let port = match PORT.get() {
        Some(port) => *port,
        None => {
            let listener = TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
            let port = listener.local_addr().map_err(|e| e.to_string())?.port();
            // Two at once: the first stays, the other listener is dropped here.
            if PORT.set(port).is_ok() {
                tauri::async_runtime::spawn(serve(listener));
            }
            *PORT.get().unwrap_or(&port)
        }
    };
    let mut served = SERVED.lock_or_recover();
    let name = match served.as_ref() {
        Some((name, path)) if path == file => name.clone(),
        _ => {
            let name = secret()?;
            *served = Some((name.clone(), file.to_path_buf()));
            name
        }
    };
    Ok(format!("http://127.0.0.1:{port}/{name}"))
}

pub fn forget() {
    *SERVED.lock_or_recover() = None;
}

fn secret() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

async fn serve(listener: TcpListener) {
    loop {
        match listener.accept().await {
            // No limit to the whole answer: a paused video leaves it waiting.
            Ok((stream, _)) => {
                tauri::async_runtime::spawn(async move {
                    let _ = answer(stream).await;
                });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

async fn answer(mut stream: TcpStream) -> std::io::Result<()> {
    let mut head = vec![0u8; 8192];
    let mut read = 0;
    let request = async {
        while read < head.len() {
            let n = stream.read(&mut head[read..]).await?;
            read += n;
            if n == 0 || head[..read].windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        std::io::Result::Ok(())
    };
    tokio::time::timeout(Duration::from_secs(5), request).await??;
    let request = String::from_utf8_lossy(&head[..read]).into_owned();
    let file = SERVED.lock_or_recover().as_ref().filter(|(name, _)| asked_for(&request) == Some(name)).map(|(_, p)| p.clone());
    let opened = match file {
        Some(path) => tokio::fs::File::open(&path).await.ok().map(|f| (f, kind_of(&path))),
        None => None,
    };
    let Some((mut file, kind)) = opened else {
        return refuse(&mut stream, "404 Not Found", "").await;
    };
    let size = file.metadata().await?.len();
    let (status, from, to) = match range_in(&request) {
        None => ("200 OK", 0, size),
        Some(range) => match range.within(size) {
            Some((from, to)) => ("206 Partial Content", from, to),
            None => {
                let whole = format!("Content-Range: bytes */{size}\r\n");
                return refuse(&mut stream, "416 Range Not Satisfiable", &whole).await;
            }
        },
    };
    let part = if status.starts_with("206") { format!("Content-Range: bytes {from}-{}/{size}\r\n", to - 1) } else { String::new() };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{part}Accept-Ranges: bytes\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        to - from
    );
    stream.write_all(head.as_bytes()).await?;
    file.seek(SeekFrom::Start(from)).await?;
    let mut rest = file.take(to - from);
    let mut chunk = vec![0u8; 128 * 1024];
    loop {
        let n = rest.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        stream.write_all(&chunk[..n]).await?;
    }
    stream.shutdown().await
}

async fn refuse(stream: &mut TcpStream, status: &str, more: &str) -> std::io::Result<()> {
    let answer = format!("HTTP/1.1 {status}\r\n{more}Content-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(answer.as_bytes()).await?;
    stream.shutdown().await
}

/// The name in `GET /<name> HTTP/1.1`.
fn asked_for(request: &str) -> Option<&str> {
    request.lines().next()?.strip_prefix("GET /")?.split(' ').next()
}

fn kind_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("ts") => "video/mp2t",
        Some("mkv") => "video/x-matroska",
        _ => "video/mp4",
    }
}

/// `bytes=from-to`, either of them missing. Of several ranges, which players do not ask for, none.
#[derive(Debug, PartialEq)]
struct Range(Option<u64>, Option<u64>);

fn range_in(request: &str) -> Option<Range> {
    let value = request.lines().skip(1).find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim().eq_ignore_ascii_case("range").then(|| value.trim())
    })?;
    let (from, to) = value.strip_prefix("bytes=")?.split_once('-')?;
    let number = |text: &str| if text.is_empty() { Some(None) } else { text.parse().ok().map(Some) };
    match (number(from)?, number(to)?) {
        (None, None) => None,
        (from, to) => Some(Range(from, to)),
    }
}

impl Range {
    /// First byte and the one after the last.
    fn within(&self, size: u64) -> Option<(u64, u64)> {
        let (from, to) = match *self {
            Range(Some(from), to) => (from, to.map_or(size, |t| t.saturating_add(1).min(size))),
            Range(None, last) => (size.saturating_sub(last?), size),
        };
        (from < to).then_some((from, to))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_stay_within_the_file() {
        let range = |text: &str| range_in(&format!("GET /x HTTP/1.1\r\nrange: {text}\r\n\r\n"));
        assert_eq!(range("bytes=5-9").unwrap().within(100), Some((5, 10)));
        assert_eq!(range("bytes=5-").unwrap().within(100), Some((5, 100)));
        assert_eq!(range("bytes=-10").unwrap().within(100), Some((90, 100)));
        assert_eq!(range("bytes=90-900").unwrap().within(100), Some((90, 100)));
        assert_eq!(range("bytes=100-").unwrap().within(100), None);
        assert_eq!(range("bytes=9-5").unwrap().within(100), None);
        for bad in ["bytes=-", "bytes=a-b", "bytes=0-1,5-6", "lines=1-2"] {
            assert_eq!(range(bad), None, "{bad}");
        }
        assert_eq!(range_in("GET /x HTTP/1.1\r\n\r\n"), None);
    }

    #[tokio::test]
    async fn only_the_episode_on_screen_is_served() {
        let file = std::env::temp_dir().join(format!("aot-video-{}.mp4", std::process::id()));
        std::fs::write(&file, b"0123456789").unwrap();
        let url = address(&file).await.unwrap();
        assert!(url.starts_with("http://127.0.0.1:"));
        assert_eq!(address(&file).await.unwrap(), url, "the preview asks for the same one");
        let get = |url: String, range: Option<&'static str>| async move {
            let mut request = reqwest::Client::new().get(url);
            if let Some(range) = range {
                request = request.header("Range", range);
            }
            let answer = request.send().await.unwrap();
            (answer.status().as_u16(), answer.text().await.unwrap())
        };
        assert_eq!(get(url.clone(), None).await, (200, "0123456789".into()));
        assert_eq!(get(url.clone(), Some("bytes=3-5")).await, (206, "345".into()));
        assert_eq!(get(url.clone(), Some("bytes=50-")).await.0, 416);
        assert_eq!(get(format!("{url}0"), None).await.0, 404);
        forget();
        assert_eq!(get(url, None).await.0, 404, "the player was closed");
        let _ = std::fs::remove_file(&file);
    }
}
