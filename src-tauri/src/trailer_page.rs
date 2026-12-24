//! The page a trailer is embedded in. YouTube refuses to play inside a page that does not say who
//! it is (error 153), and the packaged app on Linux and macOS lives at `tauri://localhost`, which
//! sends no `Referer`. So the player goes inside a page served from this computer, to this computer.

use crate::anilist::{parse_trailer, Trailer};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static PORT: OnceLock<u16> = OnceLock::new();

/// Address of the page for a trailer. The server starts with the first one and serves nothing else.
pub async fn address(site: String, id: String) -> Result<String, String> {
    let trailer = parse_trailer(Some(site), Some(id)).ok_or("not a trailer")?;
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
    Ok(format!("http://127.0.0.1:{port}/{}/{}", trailer.site, trailer.id))
}

async fn serve(listener: TcpListener) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tauri::async_runtime::spawn(async move {
                    let _ = tokio::time::timeout(Duration::from_secs(5), answer(stream)).await;
                });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

async fn answer(mut stream: TcpStream) -> std::io::Result<()> {
    let mut head = vec![0u8; 4096];
    let mut read = 0;
    while read < head.len() {
        let n = stream.read(&mut head[read..]).await?;
        read += n;
        if n == 0 || head[..read].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let request = String::from_utf8_lossy(&head[..read]).into_owned();
    let (status, body) = match trailer_in(&request) {
        Some(trailer) => ("200 OK", page(&trailer)),
        None => ("404 Not Found", String::new()),
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; \
         frame-src https://www.youtube-nocookie.com https://www.dailymotion.com\r\n\
         Referrer-Policy: strict-origin-when-cross-origin\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

/// The trailer of `GET /<site>/<id> HTTP/1.1`.
fn trailer_in(request: &str) -> Option<Trailer> {
    let path = request.lines().next()?.strip_prefix("GET /")?.split(' ').next()?;
    let (site, id) = path.split_once('/')?;
    parse_trailer(Some(site.to_string()), Some(id.to_string()))
}

/// `site` and `id` only hold what `parse_trailer` lets through.
fn page(trailer: &Trailer) -> String {
    let id = &trailer.id;
    let src = match trailer.site.as_str() {
        "dailymotion" => format!("https://www.dailymotion.com/embed/video/{id}?autoplay=1"),
        _ => format!("https://www.youtube-nocookie.com/embed/{id}?autoplay=1&amp;rel=0"),
    };
    format!(
        "<!doctype html><meta charset=utf-8><title>Trailer</title>\
         <style>html,body,iframe{{margin:0;width:100%;height:100%;border:0;background:#000;overflow:hidden}}</style>\
         <iframe src=\"{src}\" allow=\"autoplay; encrypted-media; picture-in-picture; fullscreen\" allowfullscreen \
         referrerpolicy=\"strict-origin-when-cross-origin\"></iframe>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_trailers_are_served() {
        let ok = trailer_in("GET /youtube/abc_-1 HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        assert!(page(&ok).contains("youtube-nocookie.com/embed/abc_-1?"));
        for bad in ["GET / HTTP/1.1", "GET /youtube/a%22b HTTP/1.1", "POST /youtube/abc HTTP/1.1", "GET /evil/abc HTTP/1.1", ""] {
            assert!(trailer_in(bad).is_none(), "{bad}");
        }
    }

    #[tokio::test]
    async fn the_page_answers_on_this_computer() {
        let url = address("youtube".into(), "abc".into()).await.unwrap();
        assert!(url.starts_with("http://127.0.0.1:") && url.ends_with("/youtube/abc"));
        assert!(reqwest::get(&url).await.unwrap().text().await.unwrap().contains("<iframe"));
        assert!(address("youtube".into(), "a/b".into()).await.is_err());
    }
}
