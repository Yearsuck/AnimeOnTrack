//! Chapters of manga and light novels downloaded to read offline: the queue, the worker that
//! empties it, and what the screens ask. The table is `db/reading_downloads.rs`; pages are kept
//! by `manga::pages::keep_chapter`, texts by `novel::cache::keep`.

use super::manga::{parse_languages, LANGUAGES_SETTING};
use super::novel_reading::{chapter_text, TextRoots};
use super::*;
use crate::db::manga::{is_prologue, Chapter};
use crate::db::novel_reading::merge_chapters;
use crate::db::reading_downloads::ReadingDownload;
use crate::manga::kind::SourceKind;
use crate::manga::pages::{self, KeepError, Roots};
use crate::manga::source::MangaSource as _;
use crate::novel::cache;
use crate::novel::kind::NovelKind;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::Notify;

/// Emitted on every page, and once more when a download ends or is removed.
const EVENT: &str = "reading-download";
/// Titles downloading at the same time, one chapter each.
const PARALLEL_TITLES: usize = 2;
/// Chapters of a title that fail in a row before the rest of its queue is given up.
const MAX_FAILURES: u32 = 3;
/// Files of a chapter just read stay where they are this long: the reader may have it open.
const RELEASE_AFTER: Duration = Duration::from_secs(10 * 60);
const METERED_RETRY: Duration = Duration::from_secs(60);
const MAX_NUMBERS: usize = 5000;
const METERED: &str = "METERED_DATA_DISABLED";

type Key = (i64, String, String);

static WAKE: Notify = Notify::const_new();
/// The chapters being downloaded, and how to stop each.
static ACTIVE: LazyLock<Mutex<HashMap<Key, Arc<AtomicBool>>>> = LazyLock::new(Default::default);

#[derive(Debug, Clone, Serialize)]
struct Progress {
    manga_id: i64,
    number: String,
    language: String,
    /// `downloading` | `downloaded` | `failed` | `removed`
    status: &'static str,
    done: usize,
    total: usize,
    error: Option<String>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct ReadingBatch {
    pub queued: usize,
    /// Already on disk or in the queue.
    pub already: usize,
    /// No source has a copy that can be read in the app.
    pub unavailable: usize,
}

fn key(row: &ReadingDownload) -> Key {
    (row.manga_id, row.number.clone(), row.language.clone())
}

/// The number the screens follow the row by. Takes the database lock for a prologue's row only:
/// never call it, nor `emit`, inside `with_db`.
fn shown_number(app: &AppHandle, row: &ReadingDownload) -> String {
    if !row.language.is_empty() || !is_prologue(&row.number) {
        return row.number.clone();
    }
    let shown = app.state::<AppState>().with_db(|db| Ok(db.shown_reading_number(row)?));
    shown.unwrap_or_else(|_| row.number.clone())
}

fn emit(app: &AppHandle, row: &ReadingDownload, status: &'static str, done: usize, total: usize) {
    let _ = app.emit(
        EVENT,
        Progress {
            manga_id: row.manga_id,
            number: shown_number(app, row),
            language: row.language.clone(),
            status,
            done,
            total,
            error: row.error.clone(),
        },
    );
}

fn app_data(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path().app_data_dir().map_err(|e| e.to_string())
}

/// The copies of a chapter that can be downloaded, best first: the one the user reads, then the
/// reader's languages, then the order of the sources. The screens open them in the same order
/// (`lib/mangaChapters.ts`).
fn copies<'a>(chapters: &'a [Chapter], number: &str, preferred: Option<&str>, languages: &[String]) -> Vec<&'a Chapter> {
    let mut found: Vec<&Chapter> =
        chapters.iter().filter(|c| c.number == number && c.external_url.is_none()).collect();
    found.sort_by_key(|c| {
        (
            preferred != Some(format!("{}:{}", c.source, c.language).as_str()),
            languages.iter().position(|l| *l == c.language).unwrap_or(languages.len()),
            SourceKind::ALL.iter().position(|k| k.id() == c.source).unwrap_or(SourceKind::ALL.len()),
        )
    });
    found
}

/// The next chapter to download: in the order asked for, one at a time per title.
fn pick<'a>(queue: &'a [ReadingDownload], busy: &HashSet<i64>) -> Option<&'a ReadingDownload> {
    queue.iter().find(|r| r.status == "queued" && !busy.contains(&r.manga_id))
}

/// Give back the files of a row. A chapter that was read goes to the cache, where it is still
/// there for a while; a deleted one goes away.
fn release_files(root: &Path, row: &ReadingDownload, to_cache: bool) -> anyhow::Result<()> {
    let (Some(source), Some(id)) = (row.source.as_deref(), row.source_chapter_id.as_deref()) else {
        return Ok(());
    };
    if row.language.is_empty() {
        let kind = SourceKind::parse(source).ok_or_else(|| anyhow::anyhow!("unknown manga source '{source}'"))?;
        return pages::release_chapter(&Roots::new(root), kind, id, to_cache);
    }
    let roots = TextRoots::new(root);
    cache::release(&roots.downloads, &roots.cache, source, id, to_cache)
}

/// Whether what a `downloaded` row stands for is on disk.
fn has_files(root: &Path, row: &ReadingDownload) -> bool {
    let (Some(source), Some(id)) = (row.source.as_deref(), row.source_chapter_id.as_deref()) else {
        return false;
    };
    if row.language.is_empty() {
        return SourceKind::parse(source).is_some_and(|kind| pages::is_kept(&Roots::new(root), kind, id));
    }
    cache::is_kept(&TextRoots::new(root).downloads, source, id)
}

/// At startup: delete the files no row points at. Returns the rows whose files are gone (a
/// backup restored elsewhere, a folder emptied by hand).
fn reconcile(root: &Path, rows: Vec<ReadingDownload>) -> Vec<ReadingDownload> {
    let mut lost = Vec::new();
    let mut kept: HashSet<std::path::PathBuf> = HashSet::new();
    let mut queued = false;
    for row in rows {
        queued |= row.status == "queued";
        if row.status != "downloaded" {
            continue;
        }
        if !has_files(root, &row) {
            lost.push(row);
            continue;
        }
        let (source, id) = (row.source.as_deref().unwrap_or(""), row.source_chapter_id.as_deref().unwrap_or(""));
        if row.language.is_empty() {
            if let Some(dir) = SourceKind::parse(source).and_then(|k| pages::kept_dir(&Roots::new(root), k, id)) {
                kept.insert(dir);
            }
        } else {
            kept.insert(cache::file_for(&TextRoots::new(root).downloads, source, id));
        }
    }
    for dir in [Roots::new(root).downloads, TextRoots::new(root).downloads] {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            // A chapter cut short goes on from its pages while its row is in the queue.
            if kept.contains(&path) || (queued && path.extension().is_some_and(|e| e == "part")) {
                continue;
            }
            let gone = match entry.file_type() {
                Ok(t) if t.is_dir() => std::fs::remove_dir_all(&path),
                _ => std::fs::remove_file(&path),
            };
            if let Err(e) = gone {
                eprintln!("[reading] leftover {}: {e}", path.display());
            }
        }
    }
    lost
}

/// Downloads what is in the queue, now and from here on.
pub fn spawn_reading_downloads(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Ok(root) = app_data(&app) else { return };
        {
            let app = app.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let state = app.state::<AppState>();
                let cleaned = state.with_db(|db| Ok(db.reading_downloads(None)?)).and_then(|rows| {
                    let lost = reconcile(&root, rows);
                    state.with_db(|db| {
                        for row in &lost {
                            db.remove_reading_download(row.manga_id, &row.number, &row.language)?;
                        }
                        Ok(())
                    })
                });
                if let Err(e) = cleaned {
                    eprintln!("[reading] {}", String::from(e));
                }
            })
            .await;
        }
        let mut busy: HashSet<i64> = HashSet::new();
        let mut failures: HashMap<i64, u32> = HashMap::new();
        let mut jobs = tokio::task::JoinSet::new();
        loop {
            let allowed = crate::metered_data::should_run_background_heavy_work(&app);
            let queue = app.state::<AppState>().with_db(|db| Ok(db.reading_downloads(None)?)).unwrap_or_default();
            while allowed && jobs.len() < PARALLEL_TITLES {
                let Some(row) = pick(&queue, &busy) else { break };
                busy.insert(row.manga_id);
                let cancelled = Arc::new(AtomicBool::new(false));
                ACTIVE.lock_or_recover().insert(key(row), cancelled.clone());
                let (app, row) = (app.clone(), row.clone());
                jobs.spawn(async move { (row.manga_id, download(&app, row, &cancelled).await) });
            }
            let waiting = !allowed && queue.iter().any(|r| r.status == "queued");
            tokio::select! {
                _ = WAKE.notified() => {}
                _ = tokio::time::sleep(METERED_RETRY), if waiting => {}
                Some(ended) = jobs.join_next() => match ended {
                    Ok((manga_id, went)) => {
                        busy.remove(&manga_id);
                        give_up_after(&app, &mut failures, manga_id, went);
                    }
                    // A job that panicked says nothing about its title: start counting again.
                    Err(e) => {
                        eprintln!("[reading] download task: {e}");
                        busy.retain(|id| ACTIVE.lock_or_recover().keys().any(|k| k.0 == *id));
                    }
                },
            }
        }
    });
}

/// Three chapters failing in a row is a site down or no network: the rest of the title would
/// only repeat it.
fn give_up_after(app: &AppHandle, failures: &mut HashMap<i64, u32>, manga_id: i64, went: Result<(), String>) {
    let Err(error) = went else {
        failures.remove(&manga_id);
        return;
    };
    let count = failures.entry(manga_id).or_default();
    *count += 1;
    if *count < MAX_FAILURES {
        return;
    }
    failures.remove(&manga_id);
    let state = app.state::<AppState>();
    let given_up = state.with_db(|db| {
        let queued = db.reading_downloads(Some(manga_id))?.into_iter().filter(|r| r.status == "queued").collect();
        db.fail_queued_reading(manga_id, &error)?;
        Ok::<Vec<ReadingDownload>, _>(queued)
    });
    for mut row in given_up.unwrap_or_default() {
        row.error = Some(error.clone());
        emit(app, &row, "failed", 0, 0);
    }
}

/// Frees the slot however the job ends.
struct ActiveSlot(Key);

impl Drop for ActiveSlot {
    fn drop(&mut self) {
        ACTIVE.lock_or_recover().remove(&self.0);
    }
}

/// One chapter, start to end. `Err` is a failure; being cancelled is not.
async fn download(app: &AppHandle, mut row: ReadingDownload, cancelled: &AtomicBool) -> Result<(), String> {
    let _slot = ActiveSlot(key(&row));
    let root = app_data(app)?;
    emit(app, &row, "downloading", 0, 0);
    let got = if row.language.is_empty() {
        manga_chapter(app, &root, &row, cancelled).await
    } else {
        novel_chapter(app, &root, &row).await
    };
    let failed = match got {
        Ok(copy) => {
            row = ReadingDownload { status: "downloaded".into(), error: None, ..copy };
            None
        }
        Err(KeepError::Cancelled) => {
            // A page that ended as it was being stopped said "downloading" after "removed".
            let gone = |db: &crate::db::Db| Ok(db.reading_download(row.manga_id, &row.number, &row.language)?.is_none());
            if app.state::<AppState>().with_db(gone)? {
                emit(app, &row, "removed", 0, 0);
            }
            return Ok(());
        }
        Err(KeepError::Failed(e)) => {
            let error = format!("{e:#}");
            // The preferred copy stays in `source`, for the next try.
            row = ReadingDownload { status: "failed".into(), error: Some(error.clone()), ..row };
            Some(error)
        }
    };
    let still_wanted = app.state::<AppState>().with_db(|db| Ok(db.finish_reading_download(&row)?))?;
    if !still_wanted {
        // Removed while the last page came in.
        if failed.is_none() {
            release_files(&root, &row, true).map_err(|e| e.to_string())?;
        }
        emit(app, &row, "removed", 0, 0);
        return Ok(());
    }
    emit(app, &row, if failed.is_some() { "failed" } else { "downloaded" }, 0, 0);
    failed.map_or(Ok(()), Err)
}

async fn manga_chapter(
    app: &AppHandle,
    root: &Path,
    row: &ReadingDownload,
    cancelled: &AtomicBool,
) -> Result<ReadingDownload, KeepError> {
    let (chapters, languages) = app
        .state::<AppState>()
        .with_db(|db| {
            let languages = parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref());
            Ok((db.list_manga_chapters(row.manga_id)?, languages))
        })
        .map_err(|e| KeepError::Failed(anyhow::anyhow!(String::from(e))))?;
    let roots = Roots::new(root);
    let mut last = anyhow::anyhow!("no source has this chapter");
    let number = shown_number(app, row);
    for copy in copies(&chapters, &number, row.source.as_deref(), &languages) {
        let Some(kind) = SourceKind::parse(&copy.source) else { continue };
        let id = &copy.source_chapter_id;
        let progress = |done, total| emit(app, row, "downloading", done, total);
        match pages::keep_chapter(kind, &roots, id, cancelled, progress).await {
            Ok(bytes) => {
                return Ok(ReadingDownload {
                    source: Some(copy.source.clone()),
                    source_chapter_id: Some(id.clone()),
                    copy_language: Some(copy.language.clone()),
                    bytes: bytes as i64,
                    ..row.clone()
                })
            }
            Err(stopped) => {
                // The pages that did come are in the cache for the next try.
                if let Err(e) = pages::release_chapter(&roots, kind, id, true) {
                    eprintln!("[reading] {e:#}");
                }
                match stopped {
                    KeepError::Cancelled => return Err(KeepError::Cancelled),
                    KeepError::Failed(e) => {
                        crate::file_log::warn(&format!("[reading] {} chapter {}: {e:#}", copy.source, row.number));
                        last = e;
                    }
                }
            }
        }
    }
    Err(KeepError::Failed(last))
}

async fn novel_chapter(app: &AppHandle, root: &Path, row: &ReadingDownload) -> Result<ReadingDownload, KeepError> {
    let fail = |e: String| KeepError::Failed(anyhow::anyhow!(e));
    let chapter = app
        .state::<AppState>()
        .with_db(|db| {
            let order: Vec<&str> = NovelKind::ALL.iter().map(|k| k.id()).collect();
            let rows = merge_chapters(db.novel_chapter_rows(row.manga_id)?, &order, &[]);
            Ok(rows.into_iter().find(|c| c.language == row.language && c.number == row.number))
        })
        .map_err(|e| fail(e.into()))?
        .ok_or_else(|| fail("no source has this chapter".into()))?;
    let kind = NovelKind::parse(&chapter.source).ok_or_else(|| fail("unknown novel source".into()))?;
    kind.validate_chapter_id(&chapter.source_chapter_id)?;
    let roots = TextRoots::new(root);
    let text = chapter_text(&roots, kind, &chapter.source_chapter_id).await.map_err(fail)?;
    let bytes = cache::keep(&roots.downloads, kind.id(), &chapter.source_chapter_id, &text)?;
    Ok(ReadingDownload {
        source: Some(chapter.source),
        source_chapter_id: Some(chapter.source_chapter_id),
        copy_language: Some(chapter.language),
        bytes: bytes as i64,
        ..row.clone()
    })
}

/// Stop the downloads under way of these rows.
fn cancel(rows: &[ReadingDownload]) {
    let active = ACTIVE.lock_or_recover();
    for row in rows {
        if let Some(cancelled) = active.get(&key(row)) {
            cancelled.store(true, Ordering::SeqCst);
        }
    }
}

/// Remove rows from the queue or from disk, telling the screens.
fn remove(app: &AppHandle, rows: Vec<ReadingDownload>, read: bool) -> Result<(), String> {
    if rows.is_empty() {
        return Ok(());
    }
    app.state::<AppState>().with_db(|db| {
        for row in &rows {
            db.remove_reading_download(row.manga_id, &row.number, &row.language)?;
        }
        Ok(())
    })?;
    cancel(&rows);
    for row in &rows {
        emit(app, row, "removed", 0, 0);
    }
    let root = app_data(app)?;
    let files: Vec<_> = rows.into_iter().filter(|r| r.status == "downloaded").collect();
    if files.is_empty() {
        return Ok(());
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if read {
            tokio::time::sleep(RELEASE_AFTER).await;
        }
        let _ = tauri::async_runtime::spawn_blocking(move || {
            for row in files {
                let again = app
                    .state::<AppState>()
                    .with_db(|db| Ok(db.reading_download(row.manga_id, &row.number, &row.language)?));
                // Asked for again meanwhile: the files are in use.
                if !matches!(again, Ok(None)) {
                    continue;
                }
                if let Err(e) = release_files(&root, &row, read) {
                    eprintln!("[reading] {e:#}");
                }
            }
        })
        .await;
    });
    Ok(())
}

/// Every download of a title goes away with it.
pub(super) fn forget_title(app: &AppHandle, manga_id: i64) -> Result<(), String> {
    let rows = app.state::<AppState>().with_db(|db| Ok(db.reading_downloads(Some(manga_id))?))?;
    remove(app, rows, false)
}

/// Runs `mark` (which marks chapters of the title read) and lets go of the downloads it has
/// just finished, unless the user keeps what is seen.
pub(super) fn releasing_read<T>(
    app: &AppHandle,
    manga_id: i64,
    mark: impl FnOnce(&Db) -> anyhow::Result<T>,
) -> Result<(T, Vec<ReadingDownload>), String> {
    let (value, finished) = app.state::<AppState>().with_db(|db| {
        if !db.get_auto_delete_seen_downloads().unwrap_or(true) {
            return Ok((mark(db)?, Vec::new()));
        }
        let mut before = db.unread_reading_downloads(manga_id)?;
        let value = mark(db)?;
        if !before.is_empty() {
            let after = db.unread_reading_downloads(manga_id)?;
            before.retain(|row| !after.iter().any(|a| key(a) == key(row)));
        }
        Ok((value, before))
    })?;
    if let Err(e) = remove(app, finished.clone(), true) {
        eprintln!("[reading] release: {e}");
    }
    Ok((value, finished))
}

/// Puts back the rows a mark let go of. One whose files have already gone stays gone: it would
/// say "downloaded" with nothing to read.
pub(super) fn restore_downloads(app: &AppHandle, rows: Vec<ReadingDownload>) -> Result<(), String> {
    if rows.is_empty() {
        return Ok(());
    }
    let root = app_data(app)?;
    app.state::<AppState>().with_db(|db| {
        for row in &rows {
            if row.status != "downloaded" || has_files(&root, row) {
                db.restore_reading_download(row)?;
            }
        }
        Ok(())
    })?;
    WAKE.notify_one();
    Ok(())
}

/// Queue chapters of a title. `language` is the list a novel is read in, and absent for manga;
/// `preferred` is the copy the reader picked ("mangadex:es").
#[tauri::command]
pub async fn reading_download(
    app: AppHandle,
    state: State<'_, AppState>,
    manga_id: i64,
    numbers: Vec<String>,
    language: Option<String>,
    preferred: Option<String>,
) -> Result<ReadingBatch, String> {
    if numbers.len() > MAX_NUMBERS {
        return Err("too many chapters at once".into());
    }
    if !crate::metered_data::should_run_background_heavy_work(&app) {
        return Err(METERED.into());
    }
    let language = language.unwrap_or_default();
    let batch = state.with_db(|db| {
        let known: HashSet<String> = if language.is_empty() {
            let chapters = db.list_manga_chapters(manga_id)?;
            chapters.into_iter().filter(|c| c.external_url.is_none()).map(|c| c.number).collect()
        } else {
            let rows = db.novel_chapter_rows(manga_id)?;
            rows.into_iter().filter(|c| c.language == language).map(|c| c.number).collect()
        };
        let mut batch = ReadingBatch::default();
        for number in &numbers {
            if !known.contains(number) {
                batch.unavailable += 1;
            } else if db.queue_reading_download(manga_id, number, &language, preferred.as_deref())? {
                batch.queued += 1;
            } else {
                batch.already += 1;
            }
        }
        Ok(batch)
    })?;
    if batch.queued > 0 {
        WAKE.notify_one();
    }
    Ok(batch)
}

/// Empty the queue of a title, the chapters being downloaded included. What is finished stays.
#[tauri::command]
pub async fn reading_download_stop(
    app: AppHandle,
    state: State<'_, AppState>,
    manga_id: i64,
) -> Result<(), String> {
    // Taken in one go: a chapter finishing meanwhile is not mistaken for a waiting one.
    let rows = state.with_db(|db| Ok(db.take_queued_reading(manga_id)?))?;
    cancel(&rows);
    for row in &rows {
        emit(&app, row, "removed", 0, 0);
    }
    Ok(())
}

/// Queue again every failed chapter of a title. Returns how many.
#[tauri::command]
pub async fn reading_download_retry(
    app: AppHandle,
    state: State<'_, AppState>,
    manga_id: i64,
) -> Result<usize, String> {
    if !crate::metered_data::should_run_background_heavy_work(&app) {
        return Err(METERED.into());
    }
    let queued = state.with_db(|db| Ok(db.retry_failed_reading(manga_id)?))?;
    if queued > 0 {
        WAKE.notify_one();
    }
    Ok(queued)
}

/// The downloads of one title, or of all.
#[tauri::command]
pub async fn reading_downloads(
    state: State<'_, AppState>,
    manga_id: Option<i64>,
) -> Result<Vec<ReadingDownload>, String> {
    Ok(state.with_db(|db| {
        let mut rows = db.reading_downloads(manga_id)?;
        for row in &mut rows {
            row.number = db.shown_reading_number(row)?;
        }
        Ok(rows)
    })?)
}

/// Cancel or delete downloads of a title: those `numbers`, or all that are not in the queue.
#[tauri::command]
pub async fn reading_download_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    manga_id: i64,
    numbers: Option<Vec<String>>,
    language: Option<String>,
) -> Result<(), String> {
    let language = language.unwrap_or_default();
    let rows = state.with_db(|db| {
        let mut picked = Vec::new();
        for row in db.reading_downloads(Some(manga_id))? {
            let wanted = match &numbers {
                Some(numbers) => row.language == language && numbers.contains(&db.shown_reading_number(&row)?),
                None => row.status != "queued",
            };
            if wanted {
                picked.push(row);
            }
        }
        Ok(picked)
    })?;
    remove(&app, rows, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(number: &str, source: &str, language: &str, external: bool) -> Chapter {
        Chapter {
            number: number.into(),
            language: language.into(),
            source: source.into(),
            source_chapter_id: format!("{source}-{language}-{number}"),
            group_name: None,
            external_url: external.then(|| "https://example.com".into()),
            published_at: None,
            downloaded: false,
            extra: false,
        }
    }

    fn row(manga_id: i64, number: &str, status: &str) -> ReadingDownload {
        ReadingDownload {
            manga_id,
            number: number.into(),
            language: String::new(),
            status: status.into(),
            source: None,
            source_chapter_id: None,
            copy_language: None,
            bytes: 0,
            error: None,
        }
    }

    #[test]
    fn copies_follow_the_picked_one_then_the_languages_then_the_sources() {
        let all = [
            chapter("1", "atsumaru", "en", false),
            chapter("1", "mangadex", "en", false),
            chapter("1", "inmanga", "es", false),
            chapter("1", "mangadex", "es", true),
            chapter("2", "mangadex", "es", false),
        ];
        let languages = ["es".to_string(), "en".to_string()];
        let ids = |preferred| {
            copies(&all, "1", preferred, &languages).iter().map(|c| c.source_chapter_id.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(ids(None), ["inmanga-es-1", "mangadex-en-1", "atsumaru-en-1"]);
        assert_eq!(ids(Some("atsumaru:en")), ["atsumaru-en-1", "inmanga-es-1", "mangadex-en-1"]);
        assert!(copies(&all, "3", None, &languages).is_empty());
    }

    #[test]
    fn a_title_downloads_one_chapter_at_a_time() {
        let queue = [row(1, "1", "downloaded"), row(1, "2", "queued"), row(1, "3", "queued"), row(2, "1", "queued")];
        assert_eq!(pick(&queue, &HashSet::new()).unwrap().number, "2");
        assert_eq!(pick(&queue, &HashSet::from([1])).unwrap().manga_id, 2);
        assert!(pick(&queue, &HashSet::from([1, 2])).is_none());
    }
    #[test]
    fn a_file_without_a_row_and_a_row_without_a_file_are_cleaned_at_startup() {
        let root = std::env::temp_dir().join(format!("aot_reading_reconcile_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let roots = Roots::new(&root);
        let chapter = |id: &str| {
            let dir = pages::kept_dir(&roots, SourceKind::MangaOni, id).unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("count"), "1").unwrap();
            dir
        };
        let (kept, orphan) = (chapter("s/1"), chapter("s/9"));
        let on_disk = |number: &str, chapter: &str| ReadingDownload {
            source: Some("mangaoni".into()),
            source_chapter_id: Some(chapter.into()),
            ..row(1, number, "downloaded")
        };

        let lost = reconcile(&root, vec![on_disk("1", "s/1"), on_disk("2", "s/2")]);

        assert_eq!(lost, [on_disk("2", "s/2")]);
        assert!(kept.exists() && !orphan.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
