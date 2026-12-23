//! Chapter page images cached on disk, served to the reader through the asset
//! protocol (MangaDex forbids hotlinking).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256};

use super::kind::SourceKind;
use super::mangadex::{report_page_fetch, validate_id};
use super::source::{MangaSource, PageList};
use crate::cover_cache::{check_payload_limit, extension_from_content_type};
use crate::scraper_engine::is_safe_external_url;

/// Folder under the app data dir. The asset-protocol scope in `tauri.conf.json`
/// must stay `$APPDATA/<this>/**`.
pub const MANGA_CACHE_SUBDIR: &str = "manga_cache";
/// Chapters the user downloaded: the same layout, in a folder nothing is evicted from.
pub const MANGA_DOWNLOADS_SUBDIR: &str = "manga_downloads";

const MAX_PAGE_BYTES: usize = 20 * 1024 * 1024;
const MAX_CACHE_BYTES: u64 = 500 * 1024 * 1024;
/// The cache is walked and trimmed once per this much written, not on every page.
const TRIM_EVERY_BYTES: u64 = 25 * 1024 * 1024;
/// Pages of one chapter downloaded at a time.
const PARALLEL_PAGES: usize = 3;
const PAGE_TIMEOUT: Duration = Duration::from_secs(30);
/// At-home page URLs expire, so a list is not reused for longer than this.
const PAGE_LIST_TTL: Duration = Duration::from_secs(10 * 60);
const PAGE_EXTENSIONS: [&str; 5] = ["jpg", "png", "webp", "gif", "avif"];
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"));

static HTTP_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(PAGE_TIMEOUT)
        // A host that is down must fail fast: the reader is waiting to try another source.
        .connect_timeout(Duration::from_secs(6))
        .read_timeout(Duration::from_secs(10))
        .dns_resolver(crate::safe_dns::PublicResolver::shared())
        // reqwest adds a Referer on redirects unless told not to. One set on the
        // request itself (see `page_request`) is still carried across hops.
        .referer(false)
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
        .expect("failed to build reqwest client for manga pages")
});

type PageLists = HashMap<String, (Instant, Vec<String>)>;

static PAGE_LISTS: LazyLock<Mutex<PageLists>> = LazyLock::new(Default::default);

/// What a page download does differently per source.
#[derive(Clone, Copy)]
struct PageOptions {
    referer: Option<&'static str>,
    /// MangaDex@Home asks for a report of every fetch; no other site may get it.
    report: bool,
}

impl PageOptions {
    fn of(source: SourceKind) -> Self {
        Self { referer: source.image_referer(), report: source == SourceKind::MangaDex }
    }
}

/// Held while writing and evicting, so eviction never sees another page's
/// half-written file or removes a directory that is about to be written into.
static DISK: Mutex<()> = Mutex::new(());

/// The chapter folders under the app data dir.
pub struct Roots {
    pub cache: PathBuf,
    pub downloads: PathBuf,
}

impl Roots {
    pub fn new(app_data: &Path) -> Self {
        Self { cache: app_data.join(MANGA_CACHE_SUBDIR), downloads: app_data.join(MANGA_DOWNLOADS_SUBDIR) }
    }
}

/// How many pages a chapter has. One already on disk answers without its source.
pub async fn chapter_page_count(source: SourceKind, roots: &Roots, chapter_id: &str) -> Result<usize> {
    if let Some(count) = saved_count(&cache_dir(&roots.downloads, source.id(), chapter_id)?) {
        return Ok(count);
    }
    let cached = cache_dir(&roots.cache, source.id(), chapter_id)?;
    if let Some(count) = saved_count(&cached).filter(|_| saved_page(&cached, 0).is_some()) {
        return Ok(count);
    }
    count_from(&source, &roots.cache, chapter_id).await
}

fn saved_count(dir: &Path) -> Option<usize> {
    fs::read_to_string(dir.join("count")).ok()?.parse().ok().filter(|n| *n > 0)
}

fn saved_page(dir: &Path, index: usize) -> Option<PathBuf> {
    PAGE_EXTENSIONS
        .iter()
        .map(|ext| dir.join(format!("{index}.{ext}")))
        .find(|path| fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0))
}

/// Where a chapter's pages are cached: one flat folder level, which is all `evict` walks.
/// MangaDex ids are folder names as they are; other sites' ids can hold slashes.
fn cache_dir(root: &Path, source: &str, chapter_id: &str) -> Result<PathBuf> {
    if source == "mangadex" || source == "fake" {
        validate_id(chapter_id)?;
        return Ok(root.join(chapter_id));
    }
    if chapter_id.is_empty() {
        return Err(anyhow!("empty chapter id"));
    }
    let hash: String = Sha256::digest(chapter_id.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    Ok(root.join(format!("{source}-{hash}")))
}

/// The count is also kept on disk, so a cached chapter opens without the source.
async fn count_from<S: MangaSource>(source: &S, root: &Path, chapter_id: &str) -> Result<usize> {
    let dir = cache_dir(root, source.id(), chapter_id)?;
    let saved = dir.join("count");
    match page_list(source, chapter_id).await {
        Ok(urls) => {
            let _disk = DISK.lock().unwrap_or_else(|e| e.into_inner());
            let _ = fs::create_dir_all(&dir);
            let _ = fs::write(&saved, urls.len().to_string());
            Ok(urls.len())
        }
        Err(err) => saved_count(&dir).ok_or(err),
    }
}

/// Mark a cached file as just used, so eviction removes unread pages first.
fn touch(path: &Path) {
    if let Ok(file) = fs::File::options().write(true).open(path) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
}

/// Path of page `index` (0-based), fetching it if it is not on disk.
pub async fn chapter_page(source: SourceKind, roots: &Roots, chapter_id: &str, index: usize) -> Result<PathBuf> {
    if let Some(path) = saved_page(&cache_dir(&roots.downloads, source.id(), chapter_id)?, index) {
        return Ok(path);
    }
    page_from(&source, PageOptions::of(source), &roots.cache, chapter_id, index).await
}

/// Why a chapter download stopped.
#[derive(Debug)]
pub enum KeepError {
    Cancelled,
    Failed(anyhow::Error),
}

impl From<anyhow::Error> for KeepError {
    fn from(e: anyhow::Error) -> Self {
        Self::Failed(e)
    }
}

/// Download a whole chapter to keep it, telling `progress` (pages done, total). Pages of a
/// download that was cut short, or in the cache, are not fetched again. Returns its size.
pub async fn keep_chapter(
    source: SourceKind,
    roots: &Roots,
    chapter_id: &str,
    cancelled: &AtomicBool,
    progress: impl Fn(usize, usize),
) -> Result<u64, KeepError> {
    keep_from(&source, PageOptions::of(source), roots, chapter_id, cancelled, progress).await
}

async fn keep_from<S: MangaSource>(
    source: &S,
    options: PageOptions,
    roots: &Roots,
    chapter_id: &str,
    cancelled: &AtomicBool,
    progress: impl Fn(usize, usize),
) -> Result<u64, KeepError> {
    let kept = cache_dir(&roots.downloads, source.id(), chapter_id)?;
    if saved_count(&kept).is_some() {
        return Ok(folder_bytes(&kept));
    }
    let cached = cache_dir(&roots.cache, source.id(), chapter_id)?;
    // Filled apart and renamed at the end: a folder with its final name is a whole chapter.
    let part = part_dir(&kept);
    fs::create_dir_all(&part).context("create chapter folder")?;

    let mut urls = page_list(source, chapter_id).await?;
    let total = urls.len();
    let missing = |i: &usize| {
        if saved_page(&part, *i).is_some() {
            return false;
        }
        let copied = saved_page(&cached, *i)
            .is_some_and(|from| from.file_name().is_some_and(|name| copy_into(&from, &part.join(name)).is_ok()));
        !copied
    };
    let mut left: Vec<usize> = (0..total).filter(missing).rev().collect();
    let mut done = total - left.len();
    progress(done, total);

    let mut retried = false;
    let mut running = tokio::task::JoinSet::new();
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return Err(KeepError::Cancelled);
        }
        while running.len() < PARALLEL_PAGES {
            let Some(index) = left.pop() else { break };
            let url = urls.get(index).cloned().ok_or_else(|| anyhow!("the source changed the chapter"))?;
            running.spawn(async move { (index, download(&url, options).await) });
        }
        let Some(answer) = running.join_next().await else { break };
        let (index, page) = answer.map_err(|e| anyhow!("page task failed: {e}"))?;
        match page {
            Ok((bytes, ext)) => {
                write_page(&part.join(format!("{index}.{ext}")), &bytes)?;
                done += 1;
                progress(done, total);
            }
            Err(err) if retried => return Err(err.into()),
            // The page addresses expire: ask for them again, once.
            Err(_) => {
                retried = true;
                page_lists().remove(&list_key(source.id(), chapter_id));
                urls = page_list(source, chapter_id).await?;
                left.push(index);
            }
        }
    }

    fs::write(part.join("count"), total.to_string()).context("write chapter count")?;
    fs::rename(&part, &kept).context("finish chapter folder")?;
    Ok(folder_bytes(&kept))
}

/// The folder of a downloaded chapter.
pub fn kept_dir(roots: &Roots, source: SourceKind, chapter_id: &str) -> Option<PathBuf> {
    cache_dir(&roots.downloads, source.id(), chapter_id).ok()
}

/// Whether a chapter is whole in the downloads folder.
pub fn is_kept(roots: &Roots, source: SourceKind, chapter_id: &str) -> bool {
    cache_dir(&roots.downloads, source.id(), chapter_id).is_ok_and(|dir| saved_count(&dir).is_some())
}

/// Stop keeping a chapter, whole or half downloaded. With `to_cache` its pages go to the cache;
/// otherwise they are deleted.
pub fn release_chapter(roots: &Roots, source: SourceKind, chapter_id: &str, to_cache: bool) -> Result<()> {
    let kept = cache_dir(&roots.downloads, source.id(), chapter_id)?;
    let _disk = DISK.lock().unwrap_or_else(|e| e.into_inner());
    for dir in [part_dir(&kept), kept] {
        if !dir.is_dir() {
            continue;
        }
        if to_cache {
            let cached = cache_dir(&roots.cache, source.id(), chapter_id)?;
            fs::create_dir_all(&cached).context("create chapter cache dir")?;
            for file in fs::read_dir(&dir)?.flatten() {
                let to = cached.join(file.file_name());
                if fs::rename(file.path(), &to).is_ok() {
                    touch(&to);
                }
            }
        }
        fs::remove_dir_all(&dir).with_context(|| format!("remove {}", dir.display()))?;
    }
    Ok(())
}

/// Where a chapter is put together before it is whole.
fn part_dir(kept: &Path) -> PathBuf {
    kept.with_extension("part")
}

fn folder_bytes(dir: &Path) -> u64 {
    let Ok(files) = fs::read_dir(dir) else { return 0 };
    files.flatten().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
}

fn copy_into(from: &Path, to: &Path) -> std::io::Result<()> {
    let tmp = to.with_extension("tmp");
    fs::copy(from, &tmp)?;
    fs::rename(&tmp, to)
}

fn write_page(target: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = target.with_extension("tmp");
    fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, target)).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        anyhow!("write page: {e}")
    })
}

async fn page_from<S: MangaSource>(
    source: &S,
    options: PageOptions,
    root: &Path,
    chapter_id: &str,
    index: usize,
) -> Result<PathBuf> {
    let dir = cache_dir(root, source.id(), chapter_id)?;
    if let Some(path) = saved_page(&dir, index) {
        touch(&path);
        return Ok(path);
    }

    let mut retried = false;
    let (bytes, ext) = loop {
        let urls = page_list(source, chapter_id).await?;
        let url = urls
            .get(index)
            .ok_or_else(|| anyhow!("page {index} out of range ({} pages)", urls.len()))?;
        match download(url, options).await {
            Ok(page) => break page,
            Err(err) => {
                page_lists().remove(&list_key(source.id(), chapter_id));
                if retried {
                    return Err(err);
                }
                retried = true;
            }
        }
    };

    store(root, &dir.join(format!("{index}.{ext}")), &bytes)
}

fn page_lists() -> std::sync::MutexGuard<'static, PageLists> {
    PAGE_LISTS.lock().unwrap_or_else(|e| e.into_inner())
}

fn list_key(source: &str, chapter_id: &str) -> String {
    format!("{source}:{chapter_id}")
}

fn is_fresh(fetched: Instant, now: Instant) -> bool {
    now.saturating_duration_since(fetched) < PAGE_LIST_TTL
}

async fn page_list<S: MangaSource>(source: &S, chapter_id: &str) -> Result<Vec<String>> {
    let key = list_key(source.id(), chapter_id);
    if let Some((fetched, urls)) = page_lists().get(&key) {
        if is_fresh(*fetched, Instant::now()) {
            return Ok(urls.clone());
        }
    }
    let PageList { urls } = source.pages(chapter_id).await?;
    // A source that answers with nothing is not a chapter with no pages: keep the old count.
    if urls.is_empty() {
        return Err(anyhow!("source returned no pages"));
    }
    let now = Instant::now();
    let mut lists = page_lists();
    lists.retain(|_, (fetched, _)| is_fresh(*fetched, now));
    lists.insert(key, (now, urls.clone()));
    Ok(urls)
}

fn page_extension(content_type: &str) -> Option<&'static str> {
    extension_from_content_type(content_type).filter(|ext| PAGE_EXTENSIONS.contains(ext))
}

/// A server that does not say what it sends; the bytes decide then.
fn is_generic_content_type(content_type: &str) -> bool {
    let mime = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(mime.as_str(), "" | "application/octet-stream" | "binary/octet-stream")
}

/// Whether the body is worth downloading at all.
fn may_be_image(content_type: &str) -> bool {
    is_generic_content_type(content_type) || page_extension(content_type).is_some()
}

fn page_ext(content_type: &str, bytes: &[u8]) -> Option<&'static str> {
    if is_generic_content_type(content_type) {
        sniff_image(bytes)
    } else {
        page_extension(content_type)
    }
}

pub(crate) fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else if is_avif(bytes) {
        Some("avif")
    } else {
        None
    }
}

/// An ISO media file whose `ftyp` box names an AVIF brand, as major or compatible one.
fn is_avif(bytes: &[u8]) -> bool {
    if bytes.get(4..8) != Some(b"ftyp") {
        return false;
    }
    let size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let Some(brands) = bytes.get(8..size.min(bytes.len())) else {
        return false;
    };
    // The second word is the minor version, not a brand.
    brands.as_chunks::<4>().0.iter().enumerate().any(|(i, brand)| i != 1 && matches!(brand, b"avif" | b"avis"))
}

fn page_request(url: &str, referer: Option<&str>) -> reqwest::RequestBuilder {
    let request = HTTP_CLIENT.get(url);
    match referer {
        Some(referer) => request.header(reqwest::header::REFERER, referer),
        None => request,
    }
}

/// Download one page image; for MangaDex, report the attempt to MangaDex@Home.
async fn download(url: &str, options: PageOptions) -> Result<(Vec<u8>, &'static str)> {
    if !is_safe_external_url(url) {
        return Err(anyhow!("unsafe or private page URL"));
    }

    let started = Instant::now();
    let mut bytes = Vec::new();
    let mut cache_hit = false;
    let result = fetch_image(url, options.referer, &mut bytes, &mut cache_hit).await;

    if options.report {
        let (url, success, len) = (url.to_string(), result.is_ok(), bytes.len() as u64);
        let duration_ms = started.elapsed().as_millis() as u64;
        // Spawned so a slow report endpoint never delays the page.
        tauri::async_runtime::spawn(async move {
            report_page_fetch(&url, success, len, duration_ms, cache_hit).await;
        });
    }

    result.map(|ext| (bytes, ext))
}

/// How many pages a chapter has and the size of its first image, without the cache.
#[cfg(test)]
pub(super) async fn probe(source: SourceKind, chapter_id: &str) -> Result<(usize, usize)> {
    let urls = page_list(&source, chapter_id).await?;
    let (bytes, _) = download(&urls[0], PageOptions::of(source)).await?;
    Ok((urls.len(), bytes.len()))
}

async fn fetch_image(
    url: &str,
    referer: Option<&str>,
    bytes: &mut Vec<u8>,
    cache_hit: &mut bool,
) -> Result<&'static str> {
    let mut resp = page_request(url, referer).send().await.context("page request failed")?;

    *cache_hit = resp
        .headers()
        .get("x-cache")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("HIT"));

    if !resp.status().is_success() {
        return Err(anyhow!("page HTTP status {}", resp.status()));
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let unsupported = || anyhow!("unsupported page content type: {content_type:?}");
    if !may_be_image(&content_type) {
        return Err(unsupported());
    }

    let too_large = |size| anyhow!("page exceeds {MAX_PAGE_BYTES} bytes ({size})");
    if let Some(len) = resp.content_length() {
        if len > MAX_PAGE_BYTES as u64 {
            return Err(too_large(len as usize));
        }
    }
    while let Some(chunk) = resp.chunk().await.context("page download interrupted")? {
        check_payload_limit(bytes.len(), chunk.len(), MAX_PAGE_BYTES).map_err(too_large)?;
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Err(anyhow!("page is 0 bytes"));
    }
    page_ext(&content_type, bytes).ok_or_else(unsupported)
}

/// Write beside the target and rename into place (a non-empty file counts as
/// complete), then trim the cache.
fn store(root: &Path, target: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let _disk = DISK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = target.parent().context("page path has no parent")?;
    fs::create_dir_all(dir).context("create chapter cache dir")?;
    if let Err(e) = write_page(target, bytes) {
        // A concurrent request for this page already put it there.
        if !target.is_file() {
            return Err(e);
        }
    }
    // Starts full, so the first page of a run trims what an earlier one left.
    static UNTRIMMED: AtomicU64 = AtomicU64::new(TRIM_EVERY_BYTES);
    let written = bytes.len() as u64;
    if UNTRIMMED.fetch_add(written, Ordering::Relaxed) + written >= TRIM_EVERY_BYTES {
        UNTRIMMED.store(0, Ordering::Relaxed);
        evict(root, MAX_CACHE_BYTES, target);
    }
    Ok(target.to_path_buf())
}

/// Delete the oldest files until `root` holds at most `cap` bytes, never `keep`,
/// then drop empty chapter directories. Best effort: errors are skipped.
fn evict(root: &Path, cap: u64, keep: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    let mut files = Vec::new();
    for entry in dirs.iter().filter_map(|dir| fs::read_dir(dir).ok()).flatten().flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if let (true, Ok(modified)) = (meta.is_file(), meta.modified()) {
            files.push((modified, meta.len(), entry.path()));
        }
    }

    let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
    files.sort();
    for (_, len, path) in files {
        if total <= cap {
            break;
        }
        if path != keep && fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
    for dir in dirs {
        // Fails, as intended, on a directory that still has files.
        let _ = fs::remove_dir(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manga::source::{Candidate, SourceChapter};
    use std::sync::atomic::AtomicUsize;
    use std::time::SystemTime;

    const NO_OPTIONS: PageOptions = PageOptions { referer: None, report: false };

    /// Serves a fixed page list and counts how often it was asked for it.
    struct FakeSource {
        urls: Vec<String>,
        calls: AtomicUsize,
        fail: bool,
    }

    impl FakeSource {
        fn new(urls: &[&str]) -> Self {
            Self {
                urls: urls.iter().map(|u| u.to_string()).collect(),
                calls: AtomicUsize::new(0),
                fail: false,
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl MangaSource for FakeSource {
        fn id(&self) -> &'static str {
            "fake"
        }

        async fn candidates(&self, _: &str) -> Result<Vec<Candidate>> {
            Ok(Vec::new())
        }

        async fn chapters(&self, _: &str, _: &[String]) -> Result<Vec<SourceChapter>> {
            Ok(Vec::new())
        }

        async fn pages(&self, _: &str) -> Result<PageList> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.fail {
                return Err(anyhow!("source unavailable"));
            }
            Ok(PageList {
                urls: self.urls.clone(),
            })
        }
    }

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aot_manga_pages_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn put(path: &Path, len: usize, age_secs: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; len]).unwrap();
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(age_secs))
            .unwrap();
    }

    #[test]
    fn eviction_removes_oldest_first_keeps_the_new_file_and_drops_empty_dirs() {
        let root = temp_root("evict");
        let kept = root.join("aa").join("0.jpg");
        let oldest = root.join("bb").join("0.jpg");
        let middle = root.join("cc").join("0.jpg");
        let newest = root.join("cc").join("1.jpg");
        // The just-written file carries the oldest mtime on purpose.
        put(&kept, 10, 400);
        put(&oldest, 10, 300);
        put(&middle, 10, 200);
        put(&newest, 10, 100);

        evict(&root, 25, &kept);

        assert!(kept.is_file());
        assert!(!oldest.exists());
        assert!(!middle.exists());
        assert!(newest.is_file());
        assert!(!root.join("bb").exists());
        assert!(root.join("cc").is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn bad_chapter_id_errors_and_creates_nothing() {
        let root = temp_root("bad_id");
        let source = FakeSource::new(&["https://example.com/1.jpg"]);

        assert!(page_from(&source, NO_OPTIONS, &root, "../x", 0).await.is_err());

        assert_eq!(source.calls(), 0);
        assert!(!root.exists());
    }

    #[tokio::test]
    async fn cached_file_is_returned_without_calling_the_source() {
        let root = temp_root("cached");
        let file = root.join("abc-1").join("2.png");
        put(&file, 4, 0);
        let source = FakeSource::new(&[]);

        let got = page_from(&source, NO_OPTIONS, &root, "abc-1", 2).await.unwrap();

        assert_eq!(got, file);
        assert_eq!(source.calls(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn failed_download_refetches_the_page_list_once() {
        let root = temp_root("retry");
        // Refused by the safety check, so no request leaves the machine.
        let source = FakeSource::new(&["http://127.0.0.1/1.jpg"]);

        assert!(page_from(&source, NO_OPTIONS, &root, "abc-2", 0).await.is_err());

        assert_eq!(source.calls(), 2);
        assert!(!root.exists());
    }

    #[tokio::test]
    async fn page_list_is_reused_and_a_bad_index_is_not_retried() {
        let root = temp_root("list");
        let source = FakeSource::new(&["https://example.com/1.jpg", "https://example.com/2.jpg"]);

        assert_eq!(page_list(&source, "abc-3").await.unwrap().len(), 2);
        assert!(page_from(&source, NO_OPTIONS, &root, "abc-3", 2).await.is_err());

        assert_eq!(source.calls(), 1);
    }

    #[tokio::test]
    async fn a_cache_hit_counts_as_use() {
        let root = temp_root("touch");
        let file = root.join("abc-4").join("0.jpg");
        put(&file, 4, 1000);

        page_from(&FakeSource::new(&[]), NO_OPTIONS, &root, "abc-4", 0).await.unwrap();

        let age = SystemTime::now().duration_since(fs::metadata(&file).unwrap().modified().unwrap()).unwrap_or_default();
        assert!(age < Duration::from_secs(60));
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn the_page_count_survives_the_source_being_unavailable() {
        let root = temp_root("count");
        let online = FakeSource::new(&["https://example.com/1.jpg", "https://example.com/2.jpg"]);
        assert_eq!(count_from(&online, &root, "abc-5").await.unwrap(), 2);
        page_lists().remove(&list_key("fake", "abc-5"));

        let offline = FakeSource { fail: true, ..FakeSource::new(&[]) };
        assert_eq!(count_from(&offline, &root, "abc-5").await.unwrap(), 2);
        assert!(count_from(&offline, &root, "abc-6").await.is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn an_empty_page_list_keeps_the_saved_count() {
        let root = temp_root("empty");
        let full = FakeSource::new(&["https://example.com/1.jpg", "https://example.com/2.jpg"]);
        assert_eq!(count_from(&full, &root, "abc-7").await.unwrap(), 2);
        page_lists().remove(&list_key("fake", "abc-7"));

        let empty = FakeSource::new(&[]);
        assert_eq!(count_from(&empty, &root, "abc-7").await.unwrap(), 2);
        assert!(count_from(&empty, &root, "abc-8").await.is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn page_list_expires_after_ten_minutes() {
        let fetched = Instant::now();
        assert!(is_fresh(fetched, fetched + Duration::from_secs(599)));
        assert!(!is_fresh(fetched, fetched + Duration::from_secs(600)));
    }

    const AVIF: &[u8] = b"\0\0\0\x1cftypavif\0\0\0\0avifmif1miaf";

    #[test]
    fn generic_content_types_are_recognised_by_their_first_bytes() {
        let cases: [(&[u8], &str); 7] = [
            (b"\xff\xd8\xff\xe0", "jpg"),
            (b"\x89PNG\r\n\x1a\n", "png"),
            (b"RIFF\x10\0\0\0WEBPVP8 ", "webp"),
            (b"GIF87a", "gif"),
            (b"GIF89a", "gif"),
            (AVIF, "avif"),
            (b"\0\0\0\x18ftypmif1\0\0\0\0mif1avif", "avif"),
        ];
        for content_type in ["", "application/octet-stream", "Binary/Octet-Stream; x=1"] {
            for (bytes, ext) in cases {
                assert_eq!(page_ext(content_type, bytes), Some(ext), "{content_type} {ext}");
            }
            assert_eq!(page_ext(content_type, b"<!DOCTYPE html><html>"), None);
            assert_eq!(page_ext(content_type, b"\0\0\0\x18ftypheic\0\0\0\0mif1heic"), None);
            // A brand past the end of the box does not count.
            assert_eq!(page_ext(content_type, b"\0\0\0\x10ftypmif1\0\0\0\0avif"), None);
        }
        // A declared type that is not an image stays rejected, whatever the bytes say.
        assert_eq!(page_ext("text/html", b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(page_ext("image/bmp", b"BM"), None);
        assert_eq!(page_ext("image/avif", AVIF), Some("avif"));
        assert!(may_be_image("application/octet-stream"));
        assert!(!may_be_image("text/html; charset=utf-8"));
    }

    #[test]
    fn only_mangadex_is_reported_and_only_its_pages_go_without_referer() {
        for kind in SourceKind::ALL {
            let options = PageOptions::of(kind);
            assert_eq!(options.report, kind == SourceKind::MangaDex);
            assert_eq!(options.referer, kind.image_referer());
        }
        assert_eq!(PageOptions::of(SourceKind::MangaDex).referer, None);
    }

    #[test]
    fn page_requests_carry_the_referer_of_the_source() {
        let sent = |referer| {
            let request = page_request("https://example.com/1.jpg", referer).build().unwrap();
            request.headers().get(reqwest::header::REFERER).map(|v| v.to_str().unwrap().to_string())
        };
        assert_eq!(sent(Some("https://manhwaweb.com/")).as_deref(), Some("https://manhwaweb.com/"));
        assert_eq!(sent(None), None);
    }

    #[test]
    fn only_the_supported_image_types_are_accepted() {
        assert_eq!(page_extension("image/jpeg"), Some("jpg"));
        assert_eq!(page_extension("image/png"), Some("png"));
        assert_eq!(page_extension("image/webp"), Some("webp"));
        assert_eq!(page_extension("image/gif"), Some("gif"));
        assert_eq!(page_extension("text/html"), None);
        assert_eq!(page_extension("image/avif"), Some("avif"));
        assert_eq!(page_extension(""), None);
    }

    #[test]
    fn other_sources_get_a_flat_folder_per_chapter() {
        let root = Path::new("r");
        let a = cache_dir(root, "mangaoni", "slug/1").unwrap();
        assert_eq!(a.parent(), Some(root));
        assert_ne!(a, cache_dir(root, "mangaoni", "slug/2").unwrap());
        assert_eq!(cache_dir(root, "mangadex", "abc-1").unwrap(), root.join("abc-1"));
        assert!(cache_dir(root, "mangadex", "../x").is_err());
    }

    fn roots(name: &str) -> (PathBuf, Roots) {
        let root = temp_root(name);
        let roots = Roots::new(&root);
        (root, roots)
    }

    #[tokio::test]
    async fn a_kept_chapter_takes_what_is_already_on_disk_and_moves_back_to_the_cache() {
        let (root, roots) = roots("keep");
        let source = FakeSource::new(&["http://127.0.0.1/0.jpg", "http://127.0.0.1/1.jpg", "http://127.0.0.1/2.jpg"]);
        let cached = cache_dir(&roots.cache, "fake", "abc-9").unwrap();
        let kept = cache_dir(&roots.downloads, "fake", "abc-9").unwrap();
        put(&cached.join("0.jpg"), 4, 0);
        put(&cached.join("2.png"), 4, 0);
        put(&part_dir(&kept).join("1.jpg"), 4, 0);

        let told = Mutex::new(Vec::new());
        let go = AtomicBool::new(false);
        let bytes = keep_from(&source, NO_OPTIONS, &roots, "abc-9", &go, |done, total| {
            told.lock().unwrap().push((done, total));
        })
        .await
        .unwrap();

        assert_eq!(bytes, 13, "three pages and the count");
        assert_eq!(*told.lock().unwrap(), [(3, 3)]);
        assert_eq!(saved_count(&kept), Some(3));
        assert_eq!(saved_page(&kept, 2), Some(kept.join("2.png")));
        assert!(!part_dir(&kept).exists());
        // Asking again does nothing.
        assert_eq!(keep_from(&source, NO_OPTIONS, &roots, "abc-9", &go, |_, _| {}).await.unwrap(), 13);
        assert_eq!(source.calls(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_failed_or_cancelled_chapter_is_never_taken_for_whole() {
        let (root, roots) = roots("keep_fail");
        // Refused by the safety check, so no request leaves the machine.
        let source = FakeSource::new(&["http://127.0.0.1/0.jpg", "http://127.0.0.1/1.jpg"]);
        let kept = cache_dir(&roots.downloads, "fake", "abc-10").unwrap();
        put(&part_dir(&kept).join("0.jpg"), 4, 0);

        let go = AtomicBool::new(false);
        let failed = keep_from(&source, NO_OPTIONS, &roots, "abc-10", &go, |_, _| {}).await;
        assert!(matches!(failed, Err(KeepError::Failed(_))));
        assert_eq!(source.calls(), 2, "the page list is asked again once");
        assert!(saved_page(&part_dir(&kept), 0).is_some() && !kept.exists());

        let stop = AtomicBool::new(true);
        let stopped = keep_from(&source, NO_OPTIONS, &roots, "abc-10", &stop, |_, _| {}).await;
        assert!(matches!(stopped, Err(KeepError::Cancelled)));
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn a_downloaded_chapter_is_read_without_its_source_until_released() {
        let (root, roots) = roots("offline");
        let (kind, id) = (SourceKind::MangaOni, "slug/1");
        let kept = kept_dir(&roots, kind, id).unwrap();
        put(&kept.join("0.webp"), 4, 0);
        fs::write(kept.join("count"), "1").unwrap();

        assert!(is_kept(&roots, kind, id));
        assert_eq!(chapter_page_count(kind, &roots, id).await.unwrap(), 1);
        assert_eq!(chapter_page(kind, &roots, id, 0).await.unwrap(), kept.join("0.webp"));

        release_chapter(&roots, kind, id, true).unwrap();
        assert!(!is_kept(&roots, kind, id));
        // Still there for a while, now from the cache.
        assert_eq!(chapter_page_count(kind, &roots, id).await.unwrap(), 1);
        assert!(chapter_page(kind, &roots, id, 0).await.unwrap().starts_with(&roots.cache));
        let _ = fs::remove_dir_all(&root);
    }

    /// `$APPDATA` already includes the app identifier (see AGENTS.md).
    #[test]
    fn asset_scope_matches_the_page_dirs_under_the_app_data_dir() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json"))
            .expect("tauri.conf.json is valid JSON");
        let scope = conf["app"]["security"]["assetProtocol"]["scope"].as_array().expect("scope is an array");
        for dir in [MANGA_CACHE_SUBDIR, MANGA_DOWNLOADS_SUBDIR] {
            let pattern = format!("$APPDATA/{dir}/**");
            assert!(scope.iter().any(|s| s.as_str() == Some(pattern.as_str())), "{pattern}");
        }
    }
}
