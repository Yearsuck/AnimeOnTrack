//! Streams one resolved media file to disk.
//!
//! Kept free of Tauri and the database so it can be tested against a local
//! socket: the command layer (`commands/download.rs`) decides *what* to fetch
//! and records the outcome, this module only moves bytes safely. A download is
//! written to `<dest>.part` and renamed on success, so an interrupted or
//! cancelled transfer never leaves something that looks like a finished file.

use crate::download_sources::Media;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufWriter};
use tokio::task::JoinSet;

/// Refuse anything larger than this: an episode is a few hundred MB, so a
/// multi-gigabyte answer is not a video the user asked for.
pub const MAX_DOWNLOAD_BYTES: u64 = 6 * 1024 * 1024 * 1024;
/// Refuse any single HLS segment larger than this (hostile or misconfigured stream).
pub const MAX_SEGMENT_BYTES: u64 = 128 * 1024 * 1024;

/// Pure helper to check whether adding `chunk_len` to `current` would exceed `cap`.
pub(crate) fn would_exceed(current: u64, chunk_len: usize, cap: u64) -> bool {
    current.saturating_add(chunk_len as u64) > cap
}
/// A transfer that delivers nothing for this long is abandoned.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36";

#[derive(Debug, PartialEq, Eq)]
pub enum DlError {
    Cancelled,
    Http(u16),
    BadContentType(String),
    TooLarge,
    Stalled,
    Incomplete { got: u64, expected: u64 },
    Net(String),
    Io(String),
    /// The finished file failed the safety checks (not a video, or flagged).
    Rejected(String),
    /// The network is metered and the user has not allowed mobile data.
    Metered,
}

impl std::fmt::Display for DlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DlError::Cancelled => write!(f, "cancelled"),
            DlError::Http(code) => write!(f, "the server answered HTTP {code}"),
            DlError::BadContentType(t) => write!(f, "the server did not send a video (content-type {t})"),
            DlError::TooLarge => write!(f, "the file is larger than the allowed size"),
            DlError::Stalled => write!(f, "the transfer stalled"),
            DlError::Incomplete { got, expected } => {
                write!(f, "the transfer ended early ({got} of {expected} bytes)")
            }
            DlError::Net(e) => write!(f, "network error: {e}"),
            DlError::Io(e) => write!(f, "could not write the file: {e}"),
            DlError::Rejected(why) => write!(f, "the download was discarded: {why}"),
            // Matched by the frontend, which shows the translated message.
            DlError::Metered => write!(f, "METERED_DATA_DISABLED"),
        }
    }
}

/// Shared client: no overall timeout (episodes are big), a connect timeout,
/// and every redirect hop re-checked so a public host cannot bounce us to
/// localhost or the LAN.
static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .dns_resolver(crate::safe_dns::PublicResolver::shared())
        .connect_timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if !crate::scraper_engine::is_safe_external_url(attempt.url().as_str()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
        .expect("failed to build reqwest client for downloads")
});

pub fn client() -> &'static reqwest::Client {
    &CLIENT
}

pub fn browser_user_agent() -> &'static str {
    USER_AGENT
}

/// `<downloads>/<series_id>/<episode_id>`, without an extension: the extension
/// is decided by what the downloaded bytes turn out to be (see `download_safety`).
pub fn episode_file_base(downloads_dir: &Path, series_id: i64, episode_id: i64) -> PathBuf {
    downloads_dir.join(series_id.to_string()).join(episode_id.to_string())
}

/// A name of its own for each transfer: a cancelled one may still be closing its file when the
/// same episode is asked for again.
fn part_path(base: &Path) -> PathBuf {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut name = base.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(format!(".{}.part", COUNT.fetch_add(1, Ordering::Relaxed)));
    base.with_file_name(name)
}

fn final_path(base: &Path, ext: &str) -> PathBuf {
    let mut name = base.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".");
    name.push(ext);
    base.with_file_name(name)
}

fn is_acceptable_content_type(ct: &str) -> bool {
    let ct = ct.trim().to_ascii_lowercase();
    ct.starts_with("video/") || ct.starts_with("application/octet-stream") || ct.starts_with("binary/")
}

/// Download `media` to `<base>.<ext>`, reporting `(bytes_so_far, total_if_known)`
/// as it goes, and return the final path. The body is written to `<base>.part`,
/// and only a complete file that passes `download_safety::inspect` (real video
/// container, no Defender detection) is renamed into place; the extension comes
/// from the content, never from the URL. Anything else is deleted.
/// Production goes through `fetch_to_part` + `finalize_staged` (so the caller can free
/// its transfer slots before the scan); this wrapper keeps the one-call form for tests.
#[cfg(test)]
pub async fn fetch_to_file(
    media: &Media,
    base: &Path,
    cancel: &AtomicBool,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<PathBuf, DlError> {
    let staged = fetch_to_part(media, base, cancel, on_progress).await?;
    finalize_staged(staged).await
}

/// A finished `.part` transfer waiting for `finalize_staged` (container sniff,
/// Defender scan, rename and Mark of the Web). Splitting this out lets the
/// caller release transfer concurrency slots before running the blocking scan.
pub struct StagedPart {
    part: PathBuf,
    base: PathBuf,
    source_url: String,
}

impl StagedPart {
    /// See `download_safety::far_too_short`.
    pub fn far_too_short(&self, episode_minutes: Option<i64>) -> bool {
        crate::download_safety::mp4_seconds(&self.part)
            .is_some_and(|seconds| crate::download_safety::far_too_short(seconds, episode_minutes))
    }

    pub async fn discard(self) {
        let _ = tokio::fs::remove_file(&self.part).await;
    }
}

/// Inspect a finished `.part` file, rename it to `<base>.<ext>` and set Mark
/// of the Web. Deletes the `.part` file on rejection.
pub async fn finalize_staged(staged: StagedPart) -> Result<PathBuf, DlError> {
    finalize(&staged.part, &staged.base, &staged.source_url).await
}

/// `fut`, unless the user cancels first.
pub(crate) async fn or_cancelled<F: std::future::Future>(cancel: &AtomicBool, fut: F) -> Result<F::Output, DlError> {
    tokio::pin!(fut);
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(DlError::Cancelled);
        }
        tokio::select! {
            biased;
            out = &mut fut => return Ok(out),
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
    }
}

/// The answer to a request. A host that takes the connection and then says nothing is given up:
/// it used to hold the queue for ever.
async fn send(request: reqwest::RequestBuilder, cancel: &AtomicBool) -> Result<reqwest::Response, DlError> {
    match or_cancelled(cancel, tokio::time::timeout(STALL_TIMEOUT, request.send())).await? {
        Err(_) => Err(DlError::Stalled),
        Ok(answer) => answer.map_err(|e| DlError::Net(e.to_string())),
    }
}

/// The next piece of a body, `None` at its end.
async fn next_chunk(resp: &mut reqwest::Response, cancel: &AtomicBool) -> Result<Option<Vec<u8>>, DlError> {
    match or_cancelled(cancel, tokio::time::timeout(STALL_TIMEOUT, resp.chunk())).await? {
        Err(_) => Err(DlError::Stalled),
        Ok(Err(e)) => Err(DlError::Net(e.to_string())),
        Ok(Ok(chunk)) => Ok(chunk.map(|c| c.to_vec())),
    }
}

/// Download `media` to a `.part` file without running `finalize` yet.
pub async fn fetch_to_part(
    media: &Media,
    base: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<StagedPart, DlError> {
    if let Some(parent) = base.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| DlError::Io(e.to_string()))?;
    }
    let part = part_path(base);
    match transfer(media, &part, cancel, &mut on_progress).await {
        Ok(()) => Ok(StagedPart { part, base: base.to_path_buf(), source_url: media.url.clone() }),
        Err(e) => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(e)
        }
    }
}

/// Times a transfer that is cut half-way goes on from where it was.
const RESUME_ATTEMPTS: u32 = 3;

async fn request_from(media: &Media, from: u64, cancel: &AtomicBool) -> Result<reqwest::Response, DlError> {
    let mut request = CLIENT
        .get(&media.url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .header(reqwest::header::REFERER, &media.referer)
        .header(reqwest::header::ACCEPT, "video/*,*/*;q=0.8");
    if from > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={from}-"));
    }
    send(request, cancel).await
}

/// The whole body of `media` into `part`.
async fn transfer(
    media: &Media,
    part: &Path,
    cancel: &AtomicBool,
    on_progress: &mut impl FnMut(u64, Option<u64>),
) -> Result<(), DlError> {
    let mut resp = request_from(media, 0, cancel).await?;
    if !resp.status().is_success() {
        return Err(DlError::Http(resp.status().as_u16()));
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    if !is_acceptable_content_type(&content_type) {
        return Err(DlError::BadContentType(content_type));
    }
    let expected = resp.content_length();
    if expected.is_some_and(|n| n > MAX_DOWNLOAD_BYTES) {
        return Err(DlError::TooLarge);
    }

    let mut cipher = media.cipher.map(|k| {
        use ctr::cipher::KeyIvInit;
        let mut iv = [0u8; 16];
        iv[..8].copy_from_slice(&k.nonce);
        ctr::Ctr64BE::<aes::Aes128>::new(&k.key.into(), &iv.into())
    });
    let mut writer = BufWriter::with_capacity(WRITE_BUFFER_BYTES, create_part_file(part).await?);
    let mut written = 0u64;
    let mut resumed = 0;
    loop {
        let cut = loop {
            match next_chunk(&mut resp, cancel).await {
                Ok(Some(mut chunk)) => {
                    if would_exceed(written, chunk.len(), MAX_DOWNLOAD_BYTES) {
                        return Err(DlError::TooLarge);
                    }
                    if let Some(cipher) = &mut cipher {
                        use ctr::cipher::StreamCipher;
                        cipher.apply_keystream(&mut chunk);
                    }
                    written += chunk.len() as u64;
                    writer.write_all(&chunk).await.map_err(|e| DlError::Io(e.to_string()))?;
                    on_progress(written, expected);
                }
                Ok(None) if written > 0 && expected.is_none_or(|n| n == written) => {
                    return writer.flush().await.map_err(|e| DlError::Io(e.to_string()));
                }
                Ok(None) => break DlError::Incomplete { got: written, expected: expected.unwrap_or(0) },
                Err(e @ (DlError::Net(_) | DlError::Stalled)) => break e,
                Err(e) => return Err(e),
            }
        };
        // Half a film is worth asking for the rest; without a length there is no telling.
        if written == 0 || expected.is_none_or(|n| written > n) {
            return Err(cut);
        }
        resp = loop {
            if resumed == RESUME_ATTEMPTS {
                return Err(cut);
            }
            resumed += 1;
            or_cancelled(cancel, tokio::time::sleep(retry_delay(resumed))).await?;
            match request_from(media, written, cancel).await {
                Ok(r) if continues_from(&r, written) => break r,
                // It starts over, or refuses: this address has nothing more to give.
                Ok(_) => return Err(cut),
                Err(DlError::Cancelled) => return Err(DlError::Cancelled),
                Err(_) => {}
            }
        };
    }
}

fn continues_from(resp: &reqwest::Response, from: u64) -> bool {
    resp.status().as_u16() == 206
        && resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|range| range.starts_with(&format!("bytes {from}-")))
}

/// Only public web addresses may be fetched. Unit tests talk to a loopback
/// server, so they get that one exception (compiled out of real builds).
fn url_allowed(url: &str) -> bool {
    #[cfg(test)]
    if url.starts_with("http://127.0.0.1:") {
        return true;
    }
    crate::scraper_engine::is_safe_external_url(url)
}

/// Plain GET of a (small) text resource such as a playlist.
/// Returns `(final_url_after_redirects, text_content)`.
async fn get_text(url: &str, referer: &str) -> Result<(String, String), DlError> {
    const MAX_PLAYLIST_BYTES: usize = 4 * 1024 * 1024;
    if !url_allowed(url) {
        return Err(DlError::Net("the playlist is not a public web address".into()));
    }
    let mut resp = CLIENT
        .get(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .header(reqwest::header::REFERER, referer)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| DlError::Net(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(DlError::Http(resp.status().as_u16()));
    }
    let final_url = resp.url().to_string();
    if !url_allowed(&final_url) {
        return Err(DlError::Net("the playlist redirect is not a public web address".into()));
    }
    if resp.content_length().is_some_and(|n| n > MAX_PLAYLIST_BYTES as u64) {
        return Err(DlError::TooLarge);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| DlError::Net(e.to_string()))? {
        if would_exceed(bytes.len() as u64, chunk.len(), MAX_PLAYLIST_BYTES as u64) {
            return Err(DlError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok((final_url, String::from_utf8_lossy(&bytes).into_owned()))
}

/// Some hosts disguise HLS segments as images (a tiny PNG/JPEG/GIF, served from
/// an ad CDN, with the real MPEG-TS packets appended) to slip past filters.
/// When a segment starts with an image signature, drop everything before the
/// first run of three MPEG-TS sync bytes 188 bytes apart; anything else is
/// returned untouched (and, if it is not video, rejected by the later content check).
fn unwrap_image_segment(data: &[u8]) -> &[u8] {
    let is_image = data.starts_with(&[0x89, b'P', b'N', b'G'])
        || data.starts_with(&[0xFF, 0xD8, 0xFF])
        || data.starts_with(b"GIF8");
    if !is_image {
        return data;
    }
    let last_start = data.len().saturating_sub(188 * 2 + 1);
    for i in 0..last_start {
        if data[i] == 0x47 && data[i + 188] == 0x47 && data[i + 376] == 0x47 {
            return &data[i..];
        }
    }
    data
}

const HLS_WINDOW: usize = 8;
const WRITE_BUFFER_BYTES: usize = 256 * 1024;
const SEGMENT_ATTEMPTS: u32 = 3;
const RETRY_BASE_MS: u64 = 500;
const RETRY_CAP_MS: u64 = 4_000;

/// Exponential backoff base delay before jitter for a 1-based `attempt`,
/// doubling from 500 ms and capped at 4 s.
pub(crate) fn retry_base_delay(attempt: u32) -> Duration {
    let exp = attempt.saturating_sub(1).min(10);
    let ms = RETRY_BASE_MS.saturating_mul(1u64 << exp).min(RETRY_CAP_MS);
    Duration::from_millis(ms)
}

/// Exponential backoff with bounded jitter (`[75%, 100%]` of base) that never
/// exceeds the 4 s cap.
pub(crate) fn retry_delay_with_jitter(attempt: u32, entropy: u64) -> Duration {
    let base_ms = retry_base_delay(attempt).as_millis() as u64;
    let span = base_ms / 4;
    let floor = base_ms.saturating_sub(span);
    let jitter = if span == 0 { 0 } else { entropy % (span + 1) };
    Duration::from_millis(floor.saturating_add(jitter).min(RETRY_CAP_MS))
}

fn retry_delay(attempt: u32) -> Duration {
    let mut buf = [0u8; 8];
    let entropy = if getrandom::fill(&mut buf).is_ok() {
        u64::from_le_bytes(buf)
    } else {
        0
    };
    let delay = retry_delay_with_jitter(attempt, entropy);
    // The tests of cut and flaky transfers go through every retry: they need the order, not the wait.
    if cfg!(test) { delay / 50 } else { delay }
}

/// Bounded in-order reorder buffer for parallel HLS segment downloads.
///
/// Only indices in `[next_index, next_index + window)` are accepted, so at
/// most `window` unwritten completed segments are ever held in memory.
pub(crate) struct ReorderBuffer<T> {
    next_index: usize,
    window: usize,
    pending: BTreeMap<usize, T>,
}

impl<T> ReorderBuffer<T> {
    pub(crate) fn new(window: usize) -> Self {
        Self {
            next_index: 0,
            window: window.max(1),
            pending: BTreeMap::new(),
        }
    }

    pub(crate) fn next_index(&self) -> usize {
        self.next_index
    }

    pub(crate) fn window_end(&self) -> usize {
        self.next_index.saturating_add(self.window)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn can_accept(&self, index: usize) -> bool {
        index >= self.next_index && index < self.window_end()
    }

    pub(crate) fn push(&mut self, index: usize, value: T) -> bool {
        if !self.can_accept(index) || self.pending.contains_key(&index) {
            return false;
        }
        self.pending.insert(index, value);
        true
    }

    pub(crate) fn pop_next(&mut self) -> Option<T> {
        let value = self.pending.remove(&self.next_index)?;
        self.next_index += 1;
        Some(value)
    }
}

/// Fetch one HLS segment into memory so image-wrapped segments can be unwrapped
/// and out-of-order segments can be reordered before writing to disk.
async fn fetch_segment_bytes(
    url: &str,
    referer: &str,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, DlError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(DlError::Cancelled);
    }
    if !url_allowed(url) {
        return Err(DlError::Net("a segment is not a public web address".into()));
    }
    let request = CLIENT
        .get(url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .header(reqwest::header::REFERER, referer);
    let mut resp = send(request, cancel).await?;
    if !resp.status().is_success() {
        return Err(DlError::Http(resp.status().as_u16()));
    }
    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    // Segments are served as video/mp2t, octet-stream or even image/* to
    // dodge filters, so only a text answer (an error page) is refused here;
    // the finished file is sniffed anyway.
    if ct.starts_with("text/") {
        return Err(DlError::BadContentType(ct));
    }
    if resp.content_length().is_some_and(|n| n > MAX_SEGMENT_BYTES) {
        return Err(DlError::TooLarge);
    }
    // Buffer the whole segment (a few MB): an image-wrapped one has to be
    // unwrapped before it is written.
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = next_chunk(&mut resp, cancel).await? {
        if would_exceed(body.len() as u64, chunk.len(), MAX_SEGMENT_BYTES) {
            return Err(DlError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn fetch_segment_with_retry(
    url: String,
    referer: String,
    cancel: Arc<AtomicBool>,
) -> Result<Vec<u8>, DlError> {
    let mut last_err = None;
    for attempt in 1..=SEGMENT_ATTEMPTS {
        match fetch_segment_bytes(&url, &referer, &cancel).await {
            Ok(bytes) => return Ok(bytes),
            // A cancel or a size cap is final; a flaky segment gets retries.
            Err(e @ (DlError::Cancelled | DlError::TooLarge | DlError::Io(_))) => return Err(e),
            Err(e) => {
                last_err = Some(e);
                if attempt < SEGMENT_ATTEMPTS {
                    tokio::time::sleep(retry_delay(attempt)).await;
                    if cancel.load(Ordering::SeqCst) {
                        return Err(DlError::Cancelled);
                    }
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| DlError::Net("segment download failed".into())))
}

async fn abort_and_drain<T: 'static>(join_set: &mut JoinSet<T>, task_cancel: &AtomicBool) {
    task_cancel.store(true, Ordering::SeqCst);
    join_set.abort_all();
    while join_set.join_next().await.is_some() {}
}

/// Download an HLS stream (`.m3u8`) by fetching its segments in a bounded
/// parallel window and writing them strictly in playlist order into one file
/// (no remux: MPEG-TS segments simply concatenate into a playable `.ts`, and
/// fragmented MP4 ones after their header into an `.mp4`).
/// A master playlist picks its best variant first. Encrypted, live or oversized streams are refused with a clear reason.
/// Progress is `(segments_done, Some(total_segments))`.
/// Test-only one-call form of `fetch_hls_to_part` + `finalize_staged`, like `fetch_to_file`.
#[cfg(test)]
pub async fn fetch_hls_to_file(
    playlist_url: &str,
    referer: &str,
    base: &Path,
    cancel: &AtomicBool,
    preferred_height: Option<u32>,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<PathBuf, DlError> {
    let staged = fetch_hls_to_part(
        playlist_url,
        referer,
        base,
        cancel,
        preferred_height,
        on_progress,
    )
    .await?;
    finalize_staged(staged).await
}

/// Download an HLS stream (`.m3u8`) to `<base>.part` without running `finalize` yet.
pub async fn fetch_hls_to_part(
    playlist_url: &str,
    referer: &str,
    base: &Path,
    cancel: &AtomicBool,
    preferred_height: Option<u32>,
    mut on_progress: impl FnMut(u64, Option<u64>),
) -> Result<StagedPart, DlError> {
    use crate::hls::{check_downloadable, parse_playlist, select_variant, Playlist};

    if let Some(parent) = base.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(|e| DlError::Io(e.to_string()))?;
    }

    let mut media_url = playlist_url.to_string();
    let mut parsed = None;
    // A master playlist points at media playlists; one hop is all that is valid.
    for _ in 0..2 {
        let (final_url, text) = or_cancelled(cancel, get_text(&media_url, referer)).await??;
        media_url = final_url;
        match parse_playlist(&text, &media_url) {
            Some(Playlist::Master { variants, separate_audio }) => {
                let Some(chosen) = select_variant(&variants, preferred_height) else {
                    let why = if separate_audio {
                        "this stream cannot be downloaded: the sound is in a separate playlist"
                    } else {
                        "the playlist has no streams"
                    };
                    return Err(DlError::Net(why.into()));
                };
                media_url = chosen.url.clone();
            }
            Some(media @ Playlist::Media { .. }) => {
                parsed = Some(media);
                break;
            }
            None => return Err(DlError::Net("the stream playlist is not valid".into())),
        }
    }
    let Some(Playlist::Media { mut segments, ended, encrypted, init_map, has_byte_ranges }) = parsed else {
        return Err(DlError::Net("the stream playlist is nested too deeply".into()));
    };
    check_downloadable(&segments, ended, encrypted, has_byte_ranges)
        .map_err(|crate::hls::HlsError::NotPlayable(why)| DlError::Net(format!("this stream cannot be downloaded: {why}")))?;
    // The pieces of a fragmented MP4 make one file when its header goes first.
    if let Some(url) = init_map {
        segments.insert(0, crate::hls::Segment { url, duration: 0.0 });
    }

    let part = part_path(base);
    let file = create_part_file(&part).await?;
    let mut writer = BufWriter::with_capacity(WRITE_BUFFER_BYTES, file);
    let total_segments = segments.len() as u64;
    let mut written = 0u64;
    on_progress(0, Some(total_segments));

    let outcome: Result<(), DlError> = async {
        let task_cancel = Arc::new(AtomicBool::new(false));
        let sem = Arc::new(tokio::sync::Semaphore::new(HLS_WINDOW));
        let mut join_set: JoinSet<(usize, Result<Vec<u8>, DlError>)> = JoinSet::new();
        let mut reorder: ReorderBuffer<Vec<u8>> = ReorderBuffer::new(HLS_WINDOW);
        let mut next_to_spawn = 0usize;

        while reorder.next_index() < segments.len() {
            if cancel.load(Ordering::SeqCst) {
                abort_and_drain(&mut join_set, &task_cancel).await;
                return Err(DlError::Cancelled);
            }

            while next_to_spawn < segments.len() && next_to_spawn < reorder.window_end() {
                let idx = next_to_spawn;
                next_to_spawn += 1;
                let seg_url = segments[idx].url.clone();
                let seg_ref = media_url.clone();
                let tc = Arc::clone(&task_cancel);
                let permit_sem = Arc::clone(&sem);
                join_set.spawn(async move {
                    let Ok(_permit) = permit_sem.acquire_owned().await else {
                        return (idx, Err(DlError::Net("segment semaphore closed".into())));
                    };
                    let res = fetch_segment_with_retry(seg_url, seg_ref, tc).await;
                    (idx, res)
                });
            }

            let joined = loop {
                tokio::select! {
                    biased;
                    res = join_set.join_next() => break res,
                    _ = tokio::time::sleep(Duration::from_millis(100)) => {
                        if cancel.load(Ordering::SeqCst) {
                            abort_and_drain(&mut join_set, &task_cancel).await;
                            return Err(DlError::Cancelled);
                        }
                    }
                }
            };

            match joined {
                Some(Ok((idx, Ok(bytes)))) => {
                    if !reorder.push(idx, bytes) {
                        abort_and_drain(&mut join_set, &task_cancel).await;
                        return Err(DlError::Net(format!("unexpected segment index {idx}")));
                    }
                    while let Some(seg_bytes) = reorder.pop_next() {
                        // Every segment must be real video (MPEG-TS, a few stray bytes and a cut last
                        // packet tolerated, or fragmented MP4); one bad segment poisons the file.
                        let Some(payload) = crate::download_safety::segment_payload(unwrap_image_segment(&seg_bytes)) else {
                            abort_and_drain(&mut join_set, &task_cancel).await;
                            return Err(DlError::Rejected("a stream segment is not valid video (unrecognised content)".into()));
                        };
                        if would_exceed(written, payload.len(), MAX_DOWNLOAD_BYTES) {
                            abort_and_drain(&mut join_set, &task_cancel).await;
                            return Err(DlError::TooLarge);
                        }
                        written += payload.len() as u64;
                        if let Err(e) = writer.write_all(payload).await {
                            abort_and_drain(&mut join_set, &task_cancel).await;
                            return Err(DlError::Io(e.to_string()));
                        }
                        on_progress(reorder.next_index() as u64, Some(total_segments));
                    }
                }
                Some(Ok((_idx, Err(e)))) => {
                    abort_and_drain(&mut join_set, &task_cancel).await;
                    return Err(e);
                }
                Some(Err(join_err)) => {
                    abort_and_drain(&mut join_set, &task_cancel).await;
                    return Err(DlError::Net(format!("segment task failed: {join_err}")));
                }
                None => {
                    return Err(DlError::Net("segment download ended unexpectedly".into()));
                }
            }
        }

        if cancel.load(Ordering::SeqCst) {
            return Err(DlError::Cancelled);
        }
        writer.flush().await.map_err(|e| DlError::Io(e.to_string()))?;
        Ok(())
    }
    .await;
    drop(writer);

    match outcome {
        Ok(()) if written == 0 => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(DlError::Incomplete { got: 0, expected: 1 })
        }
        Ok(()) => Ok(StagedPart {
            part,
            base: base.to_path_buf(),
            source_url: playlist_url.to_string(),
        }),
        Err(e) => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(e)
        }
    }
}

/// Inspect the finished `.part` (real container + Defender), then move it to its
/// final name and mark it as downloaded from the Internet. A rejected file is deleted.
async fn finalize(part: &Path, base: &Path, source_url: &str) -> Result<PathBuf, DlError> {
    // Blocking work (reads the head, runs Defender): off the async workers.
    let to_inspect = part.to_path_buf();
    let verdict = tokio::task::spawn_blocking(move || crate::download_safety::inspect(&to_inspect))
        .await
        .map_err(|e| DlError::Io(e.to_string()))?;
    let container = match verdict {
        crate::download_safety::Inspection::Accept(c) => c,
        crate::download_safety::Inspection::Reject(why) => {
            let _ = tokio::fs::remove_file(part).await;
            return Err(DlError::Rejected(why));
        }
    };
    let dest = final_path(base, container.extension());
    if let Err(e) = tokio::fs::rename(part, &dest).await {
        let _ = tokio::fs::remove_file(part).await;
        return Err(DlError::Io(e.to_string()));
    }
    crate::download_safety::mark_of_the_web(&dest, source_url);
    Ok(dest)
}

/// Delete the leftovers of downloads that were cut short (`*.part` files under
/// `downloads_dir`, one level of series folders deep). Run at startup, when no
/// download can be in progress. Returns how many files were removed.
pub fn sweep_partial_downloads(downloads_dir: &Path) -> usize {
    let mut removed = 0;
    let Ok(series_dirs) = std::fs::read_dir(downloads_dir) else { return 0 };
    for dir in series_dirs.flatten() {
        let path = dir.path();
        if !path.is_dir() {
            continue;
        }
        let Ok(files) = std::fs::read_dir(&path) else { continue };
        for f in files.flatten() {
            let p = f.path();
            if p.extension().is_some_and(|e| e == "part") && std::fs::remove_file(&p).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// Create the `.part` file. Deleting another episode of the same series removes
/// the series folder once it is empty, which can happen between our
/// `create_dir_all` and this call: recreate the folder and retry once.
async fn create_part_file(part: &Path) -> Result<tokio::fs::File, DlError> {
    match tokio::fs::File::create(part).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(parent) = part.parent() {
                tokio::fs::create_dir_all(parent).await.map_err(|e| DlError::Io(e.to_string()))?;
            }
            tokio::fs::File::create(part).await.map_err(|e| DlError::Io(e.to_string()))
        }
        r => r.map_err(|e| DlError::Io(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// One-shot HTTP server on a random loopback port that answers a single
    /// request with the given raw response bytes, then closes.
    async fn serve_once(response: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                let _ = sock.write_all(&response).await;
                let _ = sock.shutdown().await;
            }
        });
        format!("http://{addr}/video.mp4")
    }

    fn response(status: &str, content_type: &str, declared_len: usize, body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {declared_len}\r\nConnection: close\r\n\r\n"
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn media(url: String) -> Media {
        Media { url, referer: "https://www.yourupload.com/".into(), host: "yourupload", cipher: None }
    }

    /// A body that passes the content check: an MP4 box header plus filler.
    fn mp4_body(len: usize) -> Vec<u8> {
        let mut v = vec![0, 0, 0, 0x10];
        v.extend_from_slice(b"ftypisom    ");
        v.extend_from_slice(&[0, 0, 0, 0x10]);
        v.extend_from_slice(b"moov");
        v.extend_from_slice(&[0; 8]);
        // mdat box of size 0 runs to the end of the file.
        v.extend_from_slice(&[0, 0, 0, 0]);
        v.extend_from_slice(b"mdat");
        let fill = len.saturating_sub(v.len());
        v.resize(v.len() + fill, 7);
        v
    }

    fn temp_dest(name: &str) -> PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aot_dl_{name}_{}_{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        dir.join("1").join("2")
    }

    fn cleanup(base: &Path) {
        if let Some(root) = base.parent().and_then(|p| p.parent()) {
            let _ = std::fs::remove_dir_all(root);
        }
    }

    fn parts_of(base: &Path) -> usize {
        let Ok(files) = std::fs::read_dir(base.parent().unwrap()) else { return 0 };
        files.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "part")).count()
    }

    fn no_leftovers(base: &Path) -> bool {
        parts_of(base) == 0 && !final_path(base, "mp4").exists() && !final_path(base, "ts").exists()
    }

    #[test]
    fn episode_path_is_series_dir_then_episode_file() {
        let p = episode_file_base(Path::new("/d"), 7, 42);
        assert!(p.ends_with(Path::new("7").join("42")));
        let (one, two) = (part_path(&p), part_path(&p));
        assert!(one != two, "a cancelled transfer must not share its file with the next");
        assert!(one.file_name().unwrap().to_str().unwrap().starts_with("42.") && one.extension().unwrap() == "part");
        assert_eq!(final_path(&p, "ts").file_name().unwrap().to_str().unwrap(), "42.ts");
    }

    #[test]
    fn content_type_gate() {
        assert!(is_acceptable_content_type("video/mp4"));
        assert!(is_acceptable_content_type("Video/MP4; charset=x"));
        assert!(is_acceptable_content_type("application/octet-stream"));
        assert!(!is_acceptable_content_type("text/html; charset=utf-8"));
        assert!(!is_acceptable_content_type(""));
    }

    #[tokio::test]
    async fn downloads_a_whole_body_and_renames_it() {
        let body = mp4_body(100_000);
        let url = serve_once(response("200 OK", "video/mp4", body.len(), &body)).await;
        let base = temp_dest("ok");
        let cancel = AtomicBool::new(false);
        let mut last = (0u64, None);
        let path = fetch_to_file(&media(url), &base, &cancel, |d, t| last = (d, t)).await.unwrap();
        assert_eq!(path, final_path(&base, "mp4"));
        assert_eq!(last, (100_000, Some(100_000)));
        assert_eq!(std::fs::read(&path).unwrap(), body);
        assert_eq!(parts_of(&base), 0);
        cleanup(&base);
    }

    #[tokio::test]
    async fn rejects_an_html_answer_without_creating_the_file() {
        let url = serve_once(response("200 OK", "text/html", 5, b"<html")).await;
        let dest = temp_dest("html");
        let err = fetch_to_file(&media(url), &dest, &AtomicBool::new(false), |_, _| {}).await.unwrap_err();
        assert!(matches!(err, DlError::BadContentType(_)));
        assert!(no_leftovers(&dest));
        cleanup(&dest);
    }

    #[tokio::test]
    async fn rejects_an_http_error_status() {
        let url = serve_once(response("404 Not Found", "text/plain", 0, b"")).await;
        let dest = temp_dest("404");
        let err = fetch_to_file(&media(url), &dest, &AtomicBool::new(false), |_, _| {}).await.unwrap_err();
        assert_eq!(err, DlError::Http(404));
        cleanup(&dest);
    }

    #[tokio::test]
    async fn a_truncated_body_leaves_no_file() {
        // Declares 1000 bytes, sends 10 and closes.
        let url = serve_once(response("200 OK", "video/mp4", 1000, &[1u8; 10])).await;
        let dest = temp_dest("short");
        let err = fetch_to_file(&media(url), &dest, &AtomicBool::new(false), |_, _| {}).await.unwrap_err();
        assert!(matches!(err, DlError::Incomplete { .. } | DlError::Net(_)), "got {err:?}");
        assert!(no_leftovers(&dest));
        cleanup(&dest);
    }

    /// Answers each connection with the next of `answers`; what each request said is returned.
    async fn serve_each(answers: Vec<Vec<u8>>) -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        tokio::spawn(async move {
            for answer in answers {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                log.lock().unwrap().push(String::from_utf8_lossy(&buf[..n]).to_ascii_lowercase());
                let _ = sock.write_all(&answer).await;
                let _ = sock.shutdown().await;
            }
        });
        (format!("http://{addr}/video.mp4"), asked)
    }

    fn rest_of(body: &[u8], from: usize) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Type: video/mp4\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{}\r\nConnection: close\r\n\r\n",
            body.len() - from, body.len() - 1, body.len()
        )
        .into_bytes();
        out.extend_from_slice(&body[from..]);
        out
    }

    #[tokio::test]
    async fn a_transfer_cut_half_way_goes_on_from_there() {
        let body = mp4_body(4000);
        let cut = response("200 OK", "video/mp4", body.len(), &body[..1500]);
        let (url, asked) = serve_each(vec![cut, rest_of(&body, 1500)]).await;
        let dest = temp_dest("resume");
        let done = fetch_to_file(&media(url), &dest, &AtomicBool::new(false), |_, _| {}).await.unwrap();
        assert_eq!(std::fs::read(&done).unwrap(), body);
        assert!(asked.lock().unwrap()[1].contains("range: bytes=1500-"));
        cleanup(&dest);
    }

    #[tokio::test]
    async fn an_encrypted_file_is_decrypted_as_it_comes_even_when_it_is_cut() {
        use ctr::cipher::{KeyIvInit, StreamCipher};
        let key = crate::download_sources::MegaKey { key: [7; 16], nonce: [3; 8] };
        let body = mp4_body(5000);
        let mut sent = body.clone();
        let iv = [3, 3, 3, 3, 3, 3, 3, 3, 0, 0, 0, 0, 0, 0, 0, 0];
        ctr::Ctr64BE::<aes::Aes128>::new(&[7; 16].into(), &iv.into()).apply_keystream(&mut sent);
        let cut = response("200 OK", "application/octet-stream", sent.len(), &sent[..1001]);
        let (url, _) = serve_each(vec![cut, rest_of(&sent, 1001)]).await;
        let dest = temp_dest("mega");
        let media = Media { cipher: Some(key), ..media(url) };
        let done = fetch_to_file(&media, &dest, &AtomicBool::new(false), |_, _| {}).await.unwrap();
        assert_eq!(std::fs::read(&done).unwrap(), body);
        cleanup(&dest);
    }

    #[tokio::test]
    async fn a_silent_host_can_be_cancelled_at_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/video.mp4", listener.local_addr().unwrap());
        let dest = temp_dest("silent");
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            flag.store(true, Ordering::SeqCst);
        });
        let started = std::time::Instant::now();
        let result = fetch_to_file(&media(url), &dest, &cancel, |_, _| {}).await;
        assert_eq!(result.unwrap_err(), DlError::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(no_leftovers(&dest));
        cleanup(&dest);
    }

    #[tokio::test]
    async fn a_cancel_flag_stops_the_transfer_and_cleans_up() {
        let body = mp4_body(50_000);
        let url = serve_once(response("200 OK", "video/mp4", body.len(), &body)).await;
        let dest = temp_dest("cancel");
        let cancel = AtomicBool::new(true);
        let err = fetch_to_file(&media(url), &dest, &cancel, |_, _| {}).await.unwrap_err();
        assert_eq!(err, DlError::Cancelled);
        assert!(no_leftovers(&dest));
        cleanup(&dest);
    }

    #[tokio::test]
    async fn an_executable_served_as_video_is_discarded() {
        let mut body = b"MZ\x90\x00\x03\x00\x00\x00".to_vec();
        body.resize(20_000, 0);
        let url = serve_once(response("200 OK", "video/mp4", body.len(), &body)).await;
        let base = temp_dest("exe");
        let err = fetch_to_file(&media(url), &base, &AtomicBool::new(false), |_, _| {}).await.unwrap_err();
        assert!(matches!(&err, DlError::Rejected(why) if why.contains("not a video")), "got {err:?}");
        assert!(no_leftovers(&base));
        cleanup(&base);
    }

    #[tokio::test]
    async fn the_extension_comes_from_the_content_not_the_url() {
        // MPEG-TS served from a URL that says .mp4 ends up as .ts.
        let mut body = vec![0u8; 188 * 4];
        for i in 0..4 {
            body[i * 188] = 0x47;
        }
        let url = serve_once(response("200 OK", "application/octet-stream", body.len(), &body)).await;
        let base = temp_dest("ts");
        let path = fetch_to_file(&media(url), &base, &AtomicBool::new(false), |_, _| {}).await.unwrap();
        assert_eq!(path, final_path(&base, "ts"));
        assert!(path.is_file());
        cleanup(&base);
    }

    /// Loopback server answering any number of requests from a path -> (content-type, body) table.
    async fn serve_routes(routes: Vec<(&'static str, &'static str, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let routes = routes.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let resp = match routes.iter().find(|(p, _, _)| *p == path) {
                        Some((_, ct, body)) => response("200 OK", ct, body.len(), body),
                        None => response("404 Not Found", "text/plain", 0, b""),
                    };
                    let _ = sock.write_all(&resp).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        format!("http://{addr}")
    }

    fn ts_segment(fill: u8) -> Vec<u8> {
        let mut v = vec![fill; 188 * 3];
        for i in 0..3 {
            v[i * 188] = 0x47;
        }
        v
    }

    fn media_playlist(n: usize) -> Vec<u8> {
        let mut s = String::from("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:6\n#EXT-X-PLAYLIST-TYPE:VOD\n");
        for i in 0..n {
            s.push_str(&format!("#EXTINF:6.0,\nseg{i}.ts\n"));
        }
        s.push_str("#EXT-X-ENDLIST\n");
        s.into_bytes()
    }

    #[tokio::test]
    async fn a_silent_playlist_can_be_cancelled_at_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/p.m3u8", listener.local_addr().unwrap());
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        tokio::spawn(async move {
            let _held = listener.accept().await;
            flag.store(true, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        let base = temp_dest("silent-playlist");
        let work = fetch_hls_to_part(&url, "https://megaplay.su/", &base, &cancel, None, |_, _| {});
        let ended = tokio::time::timeout(Duration::from_secs(5), work).await.expect("still waiting for the playlist");
        assert!(matches!(ended, Err(DlError::Cancelled)));
        cleanup(&base);
    }

    #[tokio::test]
    async fn a_stream_with_its_sound_apart_is_refused() {
        let master = b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720,AUDIO=\"a\"\nhi.m3u8\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"ja\",URI=\"audio.m3u8\"\n".to_vec();
        let url = serve_routes(vec![
            ("/master.m3u8", "application/vnd.apple.mpegurl", master),
            ("/hi.m3u8", "application/vnd.apple.mpegurl", media_playlist(1)),
            ("/seg0.ts", "video/mp2t", ts_segment(1)),
        ])
        .await;
        let base = temp_dest("apart");
        let ended = fetch_hls_to_file(&format!("{url}/master.m3u8"), "https://megaplay.su/", &base, &AtomicBool::new(false), None, |_, _| {}).await;
        assert!(matches!(&ended, Err(DlError::Net(why)) if why.contains("sound")), "{ended:?}");
        cleanup(&base);
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_renamed_leaves_no_part() {
        let base = temp_dest("rename");
        std::fs::create_dir_all(base.parent().unwrap()).unwrap();
        let part = part_path(&base);
        std::fs::write(&part, ts_segment(1).repeat(20)).unwrap();
        // A folder with something in it where the file should go.
        std::fs::create_dir_all(final_path(&base, "ts").join("x")).unwrap();
        let ended = finalize(&part, &base, "https://example.com/v").await;
        assert!(matches!(ended, Err(DlError::Io(_))), "{ended:?}");
        assert!(!part.exists());
        let _ = std::fs::remove_dir_all(base.parent().unwrap());
    }

    #[tokio::test]
    async fn hls_segments_are_joined_into_one_ts_through_a_master_playlist() {
        let master = b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720\nhi.m3u8\n".to_vec();
        let base_url = serve_routes(vec![
            ("/master.m3u8", "application/vnd.apple.mpegurl", master),
            ("/low.m3u8", "application/vnd.apple.mpegurl", media_playlist(1)),
            ("/hi.m3u8", "application/vnd.apple.mpegurl", media_playlist(3)),
            ("/seg0.ts", "video/mp2t", ts_segment(1)),
            ("/seg1.ts", "video/mp2t", ts_segment(2)),
            ("/seg2.ts", "application/octet-stream", ts_segment(3)),
        ])
        .await;
        let base = temp_dest("hls");
        let mut progress = Vec::new();
        let path = fetch_hls_to_file(&format!("{base_url}/master.m3u8"), "https://megaplay.su/", &base, &AtomicBool::new(false), None, |d, t| {
            progress.push((d, t))
        })
        .await
        .unwrap();
        assert_eq!(path, final_path(&base, "ts"));
        let data = std::fs::read(&path).unwrap();
        assert_eq!(data.len(), 188 * 3 * 3, "the 720p variant has three segments");
        assert_eq!(data[1], 1);
        assert_eq!(data[188 * 3 + 1], 2);
        assert_eq!(data[188 * 6 + 1], 3);
        assert_eq!(progress.first(), Some(&(0, Some(3))));
        assert_eq!(progress.last(), Some(&(3, Some(3))));
        cleanup(&base);
    }

    #[tokio::test]
    async fn a_fragmented_mp4_stream_becomes_one_file_with_its_header_first() {
        let boxed = |kind: &[u8; 4], fill: u8| {
            let mut b = vec![0, 0, 0, 24];
            b.extend_from_slice(kind);
            b.extend_from_slice(&[fill; 16]);
            b
        };
        let head = [boxed(b"ftyp", b'a'), boxed(b"moov", 0)].concat();
        let piece = |n| [boxed(b"moof", n), boxed(b"mdat", n)].concat();
        let playlist = b"#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4,\n1.m4s\n#EXTINF:4,\n2.m4s\n#EXT-X-ENDLIST\n".to_vec();
        let base_url = serve_routes(vec![
            ("/i.m3u8", "application/vnd.apple.mpegurl", playlist),
            ("/init.mp4", "video/mp4", head.clone()),
            ("/1.m4s", "video/iso.segment", piece(1)),
            ("/2.m4s", "video/iso.segment", piece(2)),
        ])
        .await;
        let dest = temp_dest("fmp4");
        let done = fetch_hls_to_file(&format!("{base_url}/i.m3u8"), "https://e.example/", &dest, &AtomicBool::new(false), None, |_, _| {})
            .await
            .unwrap();
        assert_eq!(done.extension().unwrap(), "mp4");
        assert_eq!(std::fs::read(&done).unwrap(), [head, piece(1), piece(2)].concat());
        cleanup(&dest);
    }

    #[tokio::test]
    async fn an_encrypted_or_live_stream_is_refused_before_downloading() {
        let enc = b"#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.key\"\n#EXTINF:6.0,\nseg0.ts\n#EXT-X-ENDLIST\n".to_vec();
        let live = b"#EXTM3U\n#EXTINF:6.0,\nseg0.ts\n".to_vec();
        let base_url = serve_routes(vec![
            ("/enc.m3u8", "application/vnd.apple.mpegurl", enc),
            ("/live.m3u8", "application/vnd.apple.mpegurl", live),
            ("/seg0.ts", "video/mp2t", ts_segment(1)),
        ])
        .await;
        for (name, expect) in [("enc", "encrypted stream"), ("live", "live stream")] {
            let base = temp_dest(name);
            let err = fetch_hls_to_file(&format!("{base_url}/{name}.m3u8"), "https://x/", &base, &AtomicBool::new(false), None, |_, _| {})
                .await
                .unwrap_err();
            assert!(matches!(&err, DlError::Net(m) if m.contains(expect)), "got {err:?}");
            assert!(no_leftovers(&base));
            cleanup(&base);
        }
    }

    #[tokio::test]
    async fn a_missing_segment_fails_the_download_and_leaves_nothing() {
        let base_url = serve_routes(vec![
            ("/p.m3u8", "application/vnd.apple.mpegurl", media_playlist(2)),
            ("/seg0.ts", "video/mp2t", ts_segment(1)),
            // seg1.ts is a 404
        ])
        .await;
        let base = temp_dest("hlsmiss");
        let err = fetch_hls_to_file(&format!("{base_url}/p.m3u8"), "https://x/", &base, &AtomicBool::new(false), None, |_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, DlError::Http(404));
        assert!(no_leftovers(&base));
        cleanup(&base);
    }

    #[tokio::test]
    async fn hls_segments_that_are_not_video_are_discarded() {
        let mut exe = b"MZ\x90\x00".to_vec();
        exe.resize(188 * 3, 0);
        let base_url = serve_routes(vec![
            ("/p.m3u8", "application/vnd.apple.mpegurl", media_playlist(1)),
            ("/seg0.ts", "video/mp2t", exe),
        ])
        .await;
        let base = temp_dest("hlsexe");
        let err = fetch_hls_to_file(&format!("{base_url}/p.m3u8"), "https://x/", &base, &AtomicBool::new(false), None, |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(&err, DlError::Rejected(_)), "got {err:?}");
        assert!(no_leftovers(&base));
        cleanup(&base);
    }

    #[tokio::test]
    async fn an_hls_cancel_stops_between_chunks_and_cleans_up() {
        let base_url = serve_routes(vec![
            ("/p.m3u8", "application/vnd.apple.mpegurl", media_playlist(2)),
            ("/seg0.ts", "video/mp2t", ts_segment(1)),
            ("/seg1.ts", "video/mp2t", ts_segment(2)),
        ])
        .await;
        let base = temp_dest("hlscancel");
        let err = fetch_hls_to_file(&format!("{base_url}/p.m3u8"), "https://x/", &base, &AtomicBool::new(true), None, |_, _| {})
            .await
            .unwrap_err();
        assert_eq!(err, DlError::Cancelled);
        assert!(no_leftovers(&base));
        cleanup(&base);
    }

    #[test]
    fn image_wrapped_segments_are_unwrapped_to_the_transport_stream() {
        let mut wrapped = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        wrapped.extend_from_slice(&[0u8; 50]);
        let ts = ts_segment(5);
        wrapped.extend_from_slice(&ts);
        assert_eq!(unwrap_image_segment(&wrapped), &ts[..]);
        // JPEG and GIF headers too.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0];
        jpeg.extend_from_slice(&ts);
        assert_eq!(unwrap_image_segment(&jpeg), &ts[..]);
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&ts);
        assert_eq!(unwrap_image_segment(&gif), &ts[..]);
    }

    #[test]
    fn plain_and_unrecognised_segments_are_left_alone() {
        let ts = ts_segment(1);
        assert_eq!(unwrap_image_segment(&ts), &ts[..]);
        // An image with no transport stream inside stays as it is (and will be rejected later).
        let png_only = vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4];
        assert_eq!(unwrap_image_segment(&png_only), &png_only[..]);
        assert_eq!(unwrap_image_segment(&[]), &[] as &[u8]);
    }

    #[tokio::test]
    async fn an_hls_stream_of_image_wrapped_segments_still_downloads() {
        let wrap = |fill: u8| {
            let mut v = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            v.extend_from_slice(&[0u8; 30]);
            v.extend_from_slice(&ts_segment(fill));
            v
        };
        let base_url = serve_routes(vec![
            ("/p.m3u8", "application/vnd.apple.mpegurl", media_playlist(2)),
            ("/seg0.ts", "image/png", wrap(1)),
            ("/seg1.ts", "image/png", wrap(2)),
        ])
        .await;
        let base = temp_dest("hlsimg");
        let path = fetch_hls_to_file(&format!("{base_url}/p.m3u8"), "https://x/", &base, &AtomicBool::new(false), None, |_, _| {})
            .await
            .unwrap();
        assert_eq!(path, final_path(&base, "ts"));
        let data = std::fs::read(&path).unwrap();
        assert_eq!(data.len(), 188 * 3 * 2);
        assert_eq!(data[0], 0x47);
        assert_eq!(data[1], 1);
        assert_eq!(data[188 * 3 + 1], 2);
        cleanup(&base);
    }

    #[tokio::test]
    async fn hls_master_playlist_obeys_preferred_height() {
        let master = b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720\nhi.m3u8\n".to_vec();
        let base_url = serve_routes(vec![
            ("/master.m3u8", "application/vnd.apple.mpegurl", master),
            ("/low.m3u8", "application/vnd.apple.mpegurl", media_playlist(1)),
            ("/hi.m3u8", "application/vnd.apple.mpegurl", media_playlist(3)),
            ("/seg0.ts", "video/mp2t", ts_segment(1)),
            ("/seg1.ts", "video/mp2t", ts_segment(2)),
            ("/seg2.ts", "application/octet-stream", ts_segment(3)),
        ])
        .await;

        // Preferred 360p picks low variant (1 segment)
        let base_low = temp_dest("hls_360");
        let path_low = fetch_hls_to_file(&format!("{base_url}/master.m3u8"), "https://x/", &base_low, &AtomicBool::new(false), Some(360), |_, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&path_low).unwrap().len(), 188 * 3);
        cleanup(&base_low);

        // Preferred None picks best variant (720p, 3 segments)
        let base_best = temp_dest("hls_best");
        let path_best = fetch_hls_to_file(&format!("{base_url}/master.m3u8"), "https://x/", &base_best, &AtomicBool::new(false), None, |_, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&path_best).unwrap().len(), 188 * 3 * 3);
        cleanup(&base_best);
    }

    #[test]
    fn the_startup_sweep_removes_only_part_files() {
        let base = temp_dest("sweep");
        let series_dir = base.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&series_dir).unwrap();
        std::fs::write(series_dir.join("5.part"), b"half").unwrap();
        std::fs::write(series_dir.join("6.mp4"), b"keep").unwrap();
        std::fs::write(series_dir.join("7.ts"), b"keep").unwrap();
        let root = series_dir.parent().unwrap();
        assert_eq!(sweep_partial_downloads(root), 1);
        assert!(!series_dir.join("5.part").exists());
        assert!(series_dir.join("6.mp4").exists());
        assert!(series_dir.join("7.ts").exists());
        assert_eq!(sweep_partial_downloads(&root.join("missing")), 0);
        cleanup(&base);
    }

    #[test]
    fn would_exceed_checks_caps_accurately_with_saturation() {
        assert!(!would_exceed(100, 50, 150));
        assert!(would_exceed(100, 51, 150));
        assert!(!would_exceed(0, 10, 10));
        assert!(would_exceed(0, 11, 10));
        // The sum saturates at u64::MAX instead of wrapping, so it still exceeds a cap just below it.
        assert!(would_exceed(u64::MAX - 10, 20, u64::MAX - 1));
        assert!(!would_exceed(u64::MAX - 10, 10, u64::MAX));
    }

    #[test]
    fn reorder_buffer_yields_out_of_order_segments_in_playlist_order() {
        let mut buf = ReorderBuffer::new(8);
        let mut written = Vec::new();
        for (idx, val) in [(3, 30u8), (1, 10), (0, 0), (2, 20)] {
            assert!(buf.push(idx, val));
            while let Some(v) = buf.pop_next() {
                written.push(v);
            }
        }
        assert_eq!(written, vec![0, 10, 20, 30]);
        assert_eq!(buf.len(), 0);
        assert_eq!(buf.next_index(), 4);
    }

    #[test]
    fn reorder_buffer_window_of_8_never_holds_more_than_8_unwritten_segments() {
        let mut buf = ReorderBuffer::new(8);
        for idx in 1..8 {
            assert!(buf.push(idx, idx));
        }
        assert_eq!(buf.len(), 7);
        // Index 8 is outside [0, 8) while segment 0 has not arrived.
        assert!(!buf.can_accept(8));
        assert!(!buf.push(8, 8));
        assert_eq!(buf.len(), 7);

        // Even if segment 0 arrives before draining, at most 8 segments are buffered.
        assert!(buf.push(0, 0));
        assert_eq!(buf.len(), 8);
        assert!(!buf.push(8, 8));

        let mut drained = Vec::new();
        while let Some(v) = buf.pop_next() {
            drained.push(v);
        }
        assert_eq!(drained, (0..8).collect::<Vec<_>>());
        assert_eq!(buf.len(), 0);
        assert_eq!(buf.next_index(), 8);
        assert!(buf.can_accept(8));
        assert!(!buf.can_accept(16));
    }

    #[test]
    fn retry_backoff_is_non_decreasing_and_capped_at_4s() {
        let mut prev = Duration::ZERO;
        for attempt in 1..=6 {
            let base = retry_base_delay(attempt);
            assert!(base >= prev, "attempt {attempt}: {base:?} < {prev:?}");
            assert!(base <= Duration::from_secs(4), "attempt {attempt}: {base:?} > 4s");
            prev = base;

            for entropy in [0u64, 1, 7, 999, u64::MAX] {
                let jittered = retry_delay_with_jitter(attempt, entropy);
                assert!(
                    jittered <= Duration::from_secs(4),
                    "attempt {attempt} entropy {entropy}: {jittered:?} > 4s"
                );
                assert!(jittered > Duration::ZERO);
            }
        }
        assert_eq!(retry_base_delay(1), Duration::from_millis(500));
        assert_eq!(retry_base_delay(2), Duration::from_millis(1000));
        assert_eq!(retry_base_delay(3), Duration::from_millis(2000));
        assert_eq!(retry_base_delay(4), Duration::from_secs(4));
        assert_eq!(retry_base_delay(5), Duration::from_secs(4));
        assert_eq!(retry_base_delay(6), Duration::from_secs(4));
    }

    #[tokio::test]
    async fn downloads_body_larger_than_256kb_bufwriter_buffer() {
        let body = mp4_body(600_000);
        let url = serve_once(response("200 OK", "video/mp4", body.len(), &body)).await;
        let base = temp_dest("bufwriter");
        let cancel = AtomicBool::new(false);
        let mut last = (0u64, None);
        let path = fetch_to_file(&media(url), &base, &cancel, |d, t| last = (d, t)).await.unwrap();
        assert_eq!(last, (600_000, Some(600_000)));
        assert_eq!(std::fs::read(&path).unwrap(), body);
        assert_eq!(parts_of(&base), 0);
        cleanup(&base);
    }

    #[tokio::test]
    async fn hls_out_of_order_segments_are_written_in_playlist_order() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                    // Force completion order 3, 1, 0, 2 via staggered delays.
                    let resp = match path.as_str() {
                        "/p.m3u8" => response("200 OK", "application/vnd.apple.mpegurl", media_playlist(4).len(), &media_playlist(4)),
                        "/seg0.ts" => {
                            tokio::time::sleep(Duration::from_millis(80)).await;
                            let b = ts_segment(10);
                            response("200 OK", "video/mp2t", b.len(), &b)
                        }
                        "/seg1.ts" => {
                            tokio::time::sleep(Duration::from_millis(40)).await;
                            let b = ts_segment(20);
                            response("200 OK", "video/mp2t", b.len(), &b)
                        }
                        "/seg2.ts" => {
                            tokio::time::sleep(Duration::from_millis(120)).await;
                            let b = ts_segment(30);
                            response("200 OK", "video/mp2t", b.len(), &b)
                        }
                        "/seg3.ts" => {
                            let b = ts_segment(40);
                            response("200 OK", "video/mp2t", b.len(), &b)
                        }
                        _ => response("404 Not Found", "text/plain", 0, b""),
                    };
                    let _ = sock.write_all(&resp).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        let base_url = format!("http://{addr}");
        let base = temp_dest("hls_ooo");
        let mut progress = Vec::new();
        let path = fetch_hls_to_file(
            &format!("{base_url}/p.m3u8"),
            "https://x/",
            &base,
            &AtomicBool::new(false),
            None,
            |d, t| progress.push((d, t)),
        )
        .await
        .unwrap();
        let data = std::fs::read(&path).unwrap();
        let seg_len = 188 * 3;
        assert_eq!(data.len(), seg_len * 4);
        assert_eq!(data[1], 10);
        assert_eq!(data[seg_len + 1], 20);
        assert_eq!(data[seg_len * 2 + 1], 30);
        assert_eq!(data[seg_len * 3 + 1], 40);
        assert_eq!(progress, vec![(0, Some(4)), (1, Some(4)), (2, Some(4)), (3, Some(4)), (4, Some(4))]);
        cleanup(&base);
    }

    #[tokio::test]
    async fn hls_retries_flaky_segment_and_fails_when_retries_exhausted() {
        use std::sync::atomic::AtomicU32;
        let attempts = std::sync::Arc::new(AtomicU32::new(0));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let attempts_srv = std::sync::Arc::clone(&attempts);
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let attempts_req = std::sync::Arc::clone(&attempts_srv);
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let resp = match path.as_str() {
                        "/p.m3u8" => response("200 OK", "application/vnd.apple.mpegurl", media_playlist(2).len(), &media_playlist(2)),
                        "/p_fail.m3u8" => {
                            let pl = b"#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:6\n#EXTINF:6.0,\nseg0.ts\n#EXTINF:6.0,\nbad500.ts\n#EXT-X-ENDLIST\n".to_vec();
                            response("200 OK", "application/vnd.apple.mpegurl", pl.len(), &pl)
                        }
                        "/seg0.ts" => {
                            let b = ts_segment(1);
                            response("200 OK", "video/mp2t", b.len(), &b)
                        }
                        "/seg1.ts" => {
                            let n = attempts_req.fetch_add(1, Ordering::SeqCst);
                            if n < 2 {
                                response("500 Internal Server Error", "text/plain", 0, b"")
                            } else {
                                let b = ts_segment(2);
                                response("200 OK", "video/mp2t", b.len(), &b)
                            }
                        }
                        _ => response("500 Internal Server Error", "text/plain", 0, b""),
                    };
                    let _ = sock.write_all(&resp).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        let base_url = format!("http://{addr}");

        // Succeeds on 3rd attempt after two 500s.
        let base_ok = temp_dest("hls_retry_ok");
        let path = fetch_hls_to_file(
            &format!("{base_url}/p.m3u8"),
            "https://x/",
            &base_ok,
            &AtomicBool::new(false),
            None,
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
        assert_eq!(std::fs::read(&path).unwrap().len(), 188 * 3 * 2);
        cleanup(&base_ok);

        // Fails whole download if a segment still returns 500 after all retries.
        let base_fail = temp_dest("hls_retry_fail");
        let err = fetch_hls_to_file(
            &format!("{base_url}/p_fail.m3u8"),
            "https://x/",
            &base_fail,
            &AtomicBool::new(false),
            None,
            |_, _| {},
        )
        .await
        .unwrap_err();
        assert_eq!(err, DlError::Http(500));
        assert!(no_leftovers(&base_fail));
        cleanup(&base_fail);
    }

    #[tokio::test]
    async fn hls_cancel_mid_download_aborts_inflight_tasks_and_cleans_up() {
        use std::sync::atomic::AtomicUsize;
        let active_conns = std::sync::Arc::new(AtomicUsize::new(0));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let active_srv = std::sync::Arc::clone(&active_conns);
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let active_req = std::sync::Arc::clone(&active_srv);
                tokio::spawn(async move {
                    struct Dec(std::sync::Arc<AtomicUsize>);
                    impl Drop for Dec {
                        fn drop(&mut self) {
                            self.0.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    active_req.fetch_add(1, Ordering::SeqCst);
                    let _dec = Dec(active_req);
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                    if path == "/p.m3u8" {
                        let pl = media_playlist(4);
                        let _ = sock.write_all(&response("200 OK", "application/vnd.apple.mpegurl", pl.len(), &pl)).await;
                        let _ = sock.shutdown().await;
                    } else if path == "/seg0.ts" {
                        let b = ts_segment(1);
                        let _ = sock.write_all(&response("200 OK", "video/mp2t", b.len(), &b)).await;
                        let _ = sock.shutdown().await;
                    } else {
                        // Hold slow segments open until client aborts and closes the socket.
                        let _ = sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: 10000\r\nConnection: close\r\n\r\n").await;
                        let mut sink = [0u8; 64];
                        let _ = tokio::time::timeout(Duration::from_secs(5), sock.read(&mut sink)).await;
                    }
                });
            }
        });
        let base_url = format!("http://{addr}");
        let base = temp_dest("hls_mid_cancel");
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let cancel_trigger = std::sync::Arc::clone(&cancel);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            cancel_trigger.store(true, Ordering::SeqCst);
        });

        let err = tokio::time::timeout(
            Duration::from_secs(3),
            fetch_hls_to_file(&format!("{base_url}/p.m3u8"), "https://x/", &base, &cancel, None, |_, _| {}),
        )
        .await
        .expect("cancel must abort promptly without waiting for stall timeout")
        .unwrap_err();
        assert_eq!(err, DlError::Cancelled);
        assert!(no_leftovers(&base));
        for _ in 0..20 {
            if active_conns.load(Ordering::SeqCst) == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert_eq!(active_conns.load(Ordering::SeqCst), 0);
        cleanup(&base);
    }
}
