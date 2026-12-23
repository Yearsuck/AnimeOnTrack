//! Chapter text cached on disk under `<app data>/novel_cache`, least recently read
//! evicted first. One small JSON file per chapter, flat, named by source and a hash of the
//! chapter id (ids can hold slashes and unicode).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

use super::source::ChapterText;

/// Folder under the app data dir.
pub const NOVEL_CACHE_SUBDIR: &str = "novel_cache";
/// Chapters the user downloaded: the same files, never evicted.
pub const NOVEL_DOWNLOADS_SUBDIR: &str = "novel_downloads";
pub const MAX_CACHE_BYTES: u64 = 100 * 1024 * 1024;

static DISK: Mutex<()> = Mutex::new(());

pub fn file_for(root: &Path, source: &str, chapter_id: &str) -> PathBuf {
    let hash: String =
        Sha256::digest(format!("{source}\n{chapter_id}").as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect();
    root.join(format!("{source}-{hash}.json"))
}

fn touch(path: &Path) {
    if let Ok(file) = fs::File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// The cached text, counted as a use. `None` when absent or unreadable.
pub fn read(root: &Path, source: &str, chapter_id: &str) -> Option<ChapterText> {
    let path = file_for(root, source, chapter_id);
    let _disk = DISK.lock().unwrap_or_else(|e| e.into_inner());
    let text: ChapterText = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    touch(&path);
    Some(text)
}

pub fn write(root: &Path, source: &str, chapter_id: &str, text: &ChapterText) -> Result<()> {
    write_capped(root, source, chapter_id, text, MAX_CACHE_BYTES)
}

/// Store a text for good. Returns its size.
pub fn keep(downloads: &Path, source: &str, chapter_id: &str, text: &ChapterText) -> Result<u64> {
    let target = file_for(downloads, source, chapter_id);
    put(downloads, &target, text)?;
    Ok(fs::metadata(&target)?.len())
}

pub fn is_kept(downloads: &Path, source: &str, chapter_id: &str) -> bool {
    file_for(downloads, source, chapter_id).is_file()
}

/// Stop keeping a text: it goes to the cache, or away.
pub fn release(downloads: &Path, cache: &Path, source: &str, chapter_id: &str, to_cache: bool) -> Result<()> {
    let from = file_for(downloads, source, chapter_id);
    if !from.is_file() {
        return Ok(());
    }
    if to_cache {
        fs::create_dir_all(cache)?;
        let to = file_for(cache, source, chapter_id);
        fs::rename(&from, &to)?;
        touch(&to);
        return Ok(());
    }
    fs::remove_file(&from).with_context(|| format!("remove {}", from.display()))
}

fn write_capped(root: &Path, source: &str, chapter_id: &str, text: &ChapterText, cap: u64) -> Result<()> {
    let target = file_for(root, source, chapter_id);
    put(root, &target, text)?;
    let _disk = DISK.lock().unwrap_or_else(|e| e.into_inner());
    evict(root, cap, &target);
    Ok(())
}

fn put(root: &Path, target: &Path, text: &ChapterText) -> Result<()> {
    let bytes = serde_json::to_vec(text)?;
    let _disk = DISK.lock().unwrap_or_else(|e| e.into_inner());
    fs::create_dir_all(root).context("create novel cache dir")?;
    let tmp = target.with_extension("tmp");
    if let Err(e) = fs::write(&tmp, &bytes).and_then(|()| fs::rename(&tmp, target)) {
        let _ = fs::remove_file(&tmp);
        return Err(anyhow::anyhow!("write chapter: {e}"));
    }
    Ok(())
}

/// Delete the least recently used files until `root` holds at most `cap` bytes,
/// never `keep`. Best effort.
fn evict(root: &Path, cap: u64, keep: &Path) {
    let Ok(entries) = fs::read_dir(root) else { return };
    let mut files = Vec::new();
    for entry in entries.flatten() {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aot_novel_cache_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn text(s: &str) -> ChapterText {
        ChapterText { heading: Some("H".into()), paragraphs: vec![s.into()], ..Default::default() }
    }

    fn age(path: &Path, secs: u64) {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn text_round_trips_and_a_miss_is_none() {
        let root = temp_root("round");
        assert_eq!(read(&root, "a", "x/1"), None);
        write(&root, "a", "x/1", &text("hello")).unwrap();
        assert_eq!(read(&root, "a", "x/1"), Some(text("hello")));
        assert_eq!(read(&root, "b", "x/1"), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_least_recently_read_goes_first_and_the_new_file_stays() {
        let root = temp_root("evict");
        write(&root, "a", "old", &text("old")).unwrap();
        write(&root, "a", "mid", &text("mid")).unwrap();
        age(&file_for(&root, "a", "old"), 300);
        age(&file_for(&root, "a", "mid"), 200);
        // Reading "old" makes it the freshest.
        assert!(read(&root, "a", "old").is_some());
        let one = fs::metadata(file_for(&root, "a", "old")).unwrap().len();
        write_capped(&root, "a", "new", &text("new"), one * 2).unwrap();
        assert!(file_for(&root, "a", "new").is_file());
        assert!(file_for(&root, "a", "old").is_file());
        assert!(!file_for(&root, "a", "mid").exists());
        let _ = fs::remove_dir_all(&root);
    }
    #[test]
    fn a_kept_text_survives_the_cache_and_goes_back_to_it() {
        let (downloads, root) = (temp_root("kept"), temp_root("kept_cache"));
        assert!(keep(&downloads, "a", "x", &text("hello")).unwrap() > 0);
        assert!(is_kept(&downloads, "a", "x"));
        release(&downloads, &root, "a", "x", true).unwrap();
        assert!(!is_kept(&downloads, "a", "x"));
        assert_eq!(read(&root, "a", "x"), Some(text("hello")));
        keep(&downloads, "a", "x", &text("hello")).unwrap();
        release(&downloads, &root, "a", "x", false).unwrap();
        assert!(!is_kept(&downloads, "a", "x"));
        release(&downloads, &root, "a", "x", false).unwrap();
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&downloads);
    }
}
