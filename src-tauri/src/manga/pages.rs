//! Chapter page images cached on disk, served to the reader through the asset
//! protocol (MangaDex forbids hotlinking).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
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

const MAX_PAGE_BYTES: usize = 20 * 1024 * 1024;
const MAX_CACHE_BYTES: u64 = 500 * 1024 * 1024;
const PAGE_TIMEOUT: Duration = Duration::from_secs(30);
/// At-home page URLs expire, so a list is not reused for longer than this.
const PAGE_LIST_TTL: Duration = Duration::from_secs(10 * 60);
const PAGE_EXTENSIONS: [&str; 4] = ["jpg", "png", "webp", "gif"];
const USER_AGENT: &str = concat!("AnimeOnTrack/", env!("CARGO_PKG_VERSION"));

static HTTP_CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(PAGE_TIMEOUT)
        // reqwest adds a Referer on redirects unless told not to.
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

/// Held while writing and evicting, so eviction never sees another page's
/// half-written file or removes a directory that is about to be written into.
static DISK: Mutex<()> = Mutex::new(());

pub async fn chapter_page_count(source: SourceKind, root: &Path, chapter_id: &str) -> Result<usize> {
    count_from(&source, root, chapter_id).await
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
        Err(err) => fs::read_to_string(&saved).ok().and_then(|s| s.parse().ok()).ok_or(err),
    }
}

/// Mark a cached file as just used, so eviction removes unread pages first.
fn touch(path: &Path) {
    if let Ok(file) = fs::File::options().write(true).open(path) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
}

/// Path of page `index` (0-based) under `root`, downloading it if not cached.
pub async fn chapter_page(
    source: SourceKind,
    root: &Path,
    chapter_id: &str,
    index: usize,
) -> Result<PathBuf> {
    page_from(&source, root, chapter_id, index).await
}

async fn page_from<S: MangaSource>(
    source: &S,
    root: &Path,
    chapter_id: &str,
    index: usize,
) -> Result<PathBuf> {
    let dir = cache_dir(root, source.id(), chapter_id)?;
    let cached = PAGE_EXTENSIONS
        .iter()
        .map(|ext| dir.join(format!("{index}.{ext}")))
        .find(|path| fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0));
    if let Some(path) = cached {
        touch(&path);
        return Ok(path);
    }

    let mut retried = false;
    let (bytes, ext) = loop {
        let urls = page_list(source, chapter_id).await?;
        let url = urls
            .get(index)
            .ok_or_else(|| anyhow!("page {index} out of range ({} pages)", urls.len()))?;
        match download(url).await {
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
    let now = Instant::now();
    let mut lists = page_lists();
    lists.retain(|_, (fetched, _)| is_fresh(*fetched, now));
    lists.insert(key, (now, urls.clone()));
    Ok(urls)
}

fn page_extension(content_type: &str) -> Option<&'static str> {
    extension_from_content_type(content_type).filter(|ext| PAGE_EXTENSIONS.contains(ext))
}

/// Download one page image and report the attempt to MangaDex@Home.
async fn download(url: &str) -> Result<(Vec<u8>, &'static str)> {
    if !is_safe_external_url(url) {
        return Err(anyhow!("unsafe or private page URL"));
    }

    let started = Instant::now();
    let mut bytes = Vec::new();
    let mut cache_hit = false;
    let result = fetch_image(url, &mut bytes, &mut cache_hit).await;

    let (url, success, len) = (url.to_string(), result.is_ok(), bytes.len() as u64);
    let duration_ms = started.elapsed().as_millis() as u64;
    // Spawned so a slow report endpoint never delays the page.
    tauri::async_runtime::spawn(async move {
        report_page_fetch(&url, success, len, duration_ms, cache_hit).await;
    });

    result.map(|ext| (bytes, ext))
}

async fn fetch_image(url: &str, bytes: &mut Vec<u8>, cache_hit: &mut bool) -> Result<&'static str> {
    let mut resp = HTTP_CLIENT.get(url).send().await.context("page request failed")?;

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
        .unwrap_or("");
    let ext = page_extension(content_type)
        .ok_or_else(|| anyhow!("unsupported page content type: {content_type:?}"))?;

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
    Ok(ext)
}

/// Write beside the target and rename into place (a non-empty file counts as
/// complete), then trim the cache.
fn store(root: &Path, target: &Path, bytes: &[u8]) -> Result<PathBuf> {
    let _disk = DISK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = target.parent().context("page path has no parent")?;
    fs::create_dir_all(dir).context("create chapter cache dir")?;
    let tmp = target.with_extension("tmp");
    if let Err(e) = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, target)) {
        let _ = fs::remove_file(&tmp);
        // A concurrent request for this page already put it there.
        if !target.is_file() {
            return Err(anyhow!("write page to cache: {e}"));
        }
    }
    evict(root, MAX_CACHE_BYTES, target);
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
    use crate::manga::source::{SourceChapter, SourceManga};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::SystemTime;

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

        async fn find_by_anilist_id(&self, _: i64, _: &[String]) -> Result<Option<SourceManga>> {
            Ok(None)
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

        assert!(page_from(&source, &root, "../x", 0).await.is_err());

        assert_eq!(source.calls(), 0);
        assert!(!root.exists());
    }

    #[tokio::test]
    async fn cached_file_is_returned_without_calling_the_source() {
        let root = temp_root("cached");
        let file = root.join("abc-1").join("2.png");
        put(&file, 4, 0);
        let source = FakeSource::new(&[]);

        let got = page_from(&source, &root, "abc-1", 2).await.unwrap();

        assert_eq!(got, file);
        assert_eq!(source.calls(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn failed_download_refetches_the_page_list_once() {
        let root = temp_root("retry");
        // Refused by the safety check, so no request leaves the machine.
        let source = FakeSource::new(&["http://127.0.0.1/1.jpg"]);

        assert!(page_from(&source, &root, "abc-2", 0).await.is_err());

        assert_eq!(source.calls(), 2);
        assert!(!root.exists());
    }

    #[tokio::test]
    async fn page_list_is_reused_and_a_bad_index_is_not_retried() {
        let root = temp_root("list");
        let source = FakeSource::new(&["https://example.com/1.jpg", "https://example.com/2.jpg"]);

        assert_eq!(page_list(&source, "abc-3").await.unwrap().len(), 2);
        assert!(page_from(&source, &root, "abc-3", 2).await.is_err());

        assert_eq!(source.calls(), 1);
    }

    #[tokio::test]
    async fn a_cache_hit_counts_as_use() {
        let root = temp_root("touch");
        let file = root.join("abc-4").join("0.jpg");
        put(&file, 4, 1000);

        page_from(&FakeSource::new(&[]), &root, "abc-4", 0).await.unwrap();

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

    #[test]
    fn page_list_expires_after_ten_minutes() {
        let fetched = Instant::now();
        assert!(is_fresh(fetched, fetched + Duration::from_secs(599)));
        assert!(!is_fresh(fetched, fetched + Duration::from_secs(600)));
    }

    #[test]
    fn only_the_supported_image_types_are_accepted() {
        assert_eq!(page_extension("image/jpeg"), Some("jpg"));
        assert_eq!(page_extension("image/png"), Some("png"));
        assert_eq!(page_extension("image/webp"), Some("webp"));
        assert_eq!(page_extension("image/gif"), Some("gif"));
        assert_eq!(page_extension("text/html"), None);
        assert_eq!(page_extension("image/avif"), None);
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

    /// `$APPDATA` already includes the app identifier (see AGENTS.md).
    #[test]
    fn asset_scope_matches_the_manga_cache_dir_under_the_app_data_dir() {
        let conf: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json"))
            .expect("tauri.conf.json is valid JSON");
        let pattern = format!("$APPDATA/{MANGA_CACHE_SUBDIR}/**");
        assert!(conf["app"]["security"]["assetProtocol"]["scope"]
            .as_array()
            .expect("scope is an array")
            .iter()
            .any(|s| s.as_str() == Some(pattern.as_str())));
    }
}
