//! Manga commands: AniList identity, MangaDex chapters, reading progress.

use super::*;
use crate::anilist::manga::{fetch_manga_detail, search_manga, CatalogManga, MangaDetail};
use crate::anilist::manga_genres::fetch_manga_tags;
use crate::db::manga::{Chapter, Manga, MangaLibraryItem, NewChapter, NewManga, PendingManga, READING_STATUSES};
use crate::manga::kind::SourceKind;
use crate::manga::mangadex::MangaDex;
use crate::manga::pages;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, Manager};
use crate::manga::source::{MangaSource, SourceChapter};

const LANGUAGES_SETTING: &str = "manga_languages";
const FAILURE_BACKOFF_SECS: i64 = 6 * 60 * 60;
const RECHECK_AFTER_SECS: i64 = 60 * 60;
/// A source that keeps failing is down: stop instead of timing out on every title.
const MAX_CONSECUTIVE_FAILURES: u32 = 3;
static REFRESHING: AtomicBool = AtomicBool::new(false);
/// One details fill at a time: a follow and a refresh would fetch the same rows.
static FILLING: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
pub struct MangaChapters {
    pub chapters: Vec<Chapter>,
    pub read: Vec<String>,
}

fn parse_languages(setting: Option<&str>) -> Vec<String> {
    let mut languages: Vec<String> = Vec::new();
    for raw in setting.unwrap_or_default().split(',') {
        let language = raw.trim();
        if matches!(language, "es" | "en") && !languages.iter().any(|l| l == language) {
            languages.push(language.to_string());
        }
    }
    if languages.is_empty() {
        languages = vec!["es".into(), "en".into()];
    }
    languages
}

fn is_due(last_checked_at: Option<i64>, last_failed_at: Option<i64>, now: i64, force: bool) -> bool {
    let within = |at: Option<i64>, window: i64| at.is_some_and(|at| now - at < window);
    force || !(within(last_failed_at, FAILURE_BACKOFF_SECS) || within(last_checked_at, RECHECK_AFTER_SECS))
}

fn has_chapter_source(format: Option<&str>) -> bool {
    format != Some("NOVEL")
}

fn to_new_chapter(c: SourceChapter) -> NewChapter {
    NewChapter {
        number: c.number,
        language: c.language,
        source: "mangadex".into(),
        source_chapter_id: c.source_chapter_id,
        group_name: c.group_name,
        external_url: c.external_url,
        published_at: c.published_at,
    }
}

fn load_manga(state: &AppState, manga_id: i64) -> Result<Manga, String> {
    state
        .with_db(|db| Ok(db.get_manga(manga_id)?))?
        .ok_or_else(|| format!("manga {manga_id} not found"))
}

/// Fetch and store the chapters; returns how many chapter numbers are new.
/// The DB lock is only taken between network calls, never across one.
async fn fetch_chapters(state: &AppState, manga: &Manga) -> Result<usize, String> {
    // MangaDex has no light novels: do not spend its request budget on them.
    if !has_chapter_source(manga.format.as_deref()) {
        return Ok(0);
    }
    let source = MangaDex::new();
    let source_id = match &manga.mangadex_id {
        Some(id) => id.clone(),
        None => {
            let titles: Vec<String> =
                std::iter::once(manga.title.clone()).chain(manga.title_native.clone()).collect();
            let found = source
                .find_by_anilist_id(manga.anilist_id, &titles)
                .await
                .map_err(|e| e.to_string())?;
            let Some(found) = found else {
                return Ok(0);
            };
            state.with_db(|db| Ok(db.set_manga_source_id(manga.id, &found.source_manga_id)?))?;
            found.source_manga_id
        }
    };
    let setting = state.with_db(|db| Ok(db.get_setting(LANGUAGES_SETTING)?))?;
    let chapters: Vec<NewChapter> = source
        .chapters(&source_id, &parse_languages(setting.as_deref()))
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(to_new_chapter)
        .collect();
    Ok(state.with_db(|db| Ok(db.upsert_manga_chapters(manga.id, &chapters)?))?)
}

/// [`fetch_chapters`], recording the outcome for the refresh backoff.
async fn check_chapters(state: &AppState, manga: &Manga) -> Result<usize, String> {
    let result = fetch_chapters(state, manga).await;
    let now = chrono::Utc::now().timestamp();
    state.with_db(|db| Ok(db.mark_manga_checked(manga.id, now, result.is_ok())?))?;
    result
}

/// Check followed manga in the background, so the anime refresh that starts it
/// never waits for them. Emits `manga-refreshed` when done.
pub(crate) fn spawn_manga_refresh(app: AppHandle, force: bool) {
    if REFRESHING.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        refresh_followed_manga(&app.state::<AppState>(), force).await;
        REFRESHING.store(false, Ordering::SeqCst);
        let _ = app.emit("manga-refreshed", ());
        // New chapters reach the screen first; genres can take a request per title.
        spawn_manga_details_fill(app);
    });
}

/// Fill missing genres and formats without making the caller wait.
fn spawn_manga_details_fill(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        fill_missing_details(&app.state::<AppState>()).await;
        let _ = app.emit("manga-refreshed", ());
    });
}

/// Check every followed manga that is due, one at a time. Failures are only logged.
async fn refresh_followed_manga(state: &AppState, force: bool) {
    let followed = match state.with_db(|db| Ok(db.followed_manga()?)) {
        Ok(followed) => followed,
        Err(e) => {
            eprintln!("[manga] refresh: could not list followed manga: {e}");
            return;
        }
    };
    let now = chrono::Utc::now().timestamp();
    let mut failures = 0;
    for manga in followed {
        if manga.reading_status != "reading" || !has_chapter_source(manga.format.as_deref()) {
            continue;
        }
        if !is_due(manga.last_checked_at, manga.last_fetch_failed_at, now, force) {
            continue;
        }
        match check_chapters(state, &manga).await {
            Ok(_) => failures = 0,
            Err(e) => {
                eprintln!("[manga] refresh: {} ({}): {e}", manga.id, manga.title);
                failures += 1;
                if failures >= MAX_CONSECUTIVE_FAILURES {
                    break;
                }
            }
        }
    }
}

/// Fill `genres` and `format` of followed manga that lack them, at background priority.
/// Stops after [`MAX_CONSECUTIVE_FAILURES`] failures in a row. Each title is asked for once.
async fn fill_missing_details(state: &AppState) {
    if FILLING.swap(true, Ordering::SeqCst) {
        return;
    }
    fill_details(state).await;
    FILLING.store(false, Ordering::SeqCst);
}

async fn fill_details(state: &AppState) {
    let Ok(missing) = state.with_db(|db| Ok(db.followed_manga_missing_details()?)) else {
        return;
    };
    let mut failures = 0;
    for manga in missing {
        match fetch_manga_tags(manga.anilist_id).await {
            Ok(tags) => {
                failures = 0;
                // A title AniList does not know is marked too, so it is not asked for again.
                let (genres, format) = tags.map(|t| (t.genres, t.format)).unwrap_or_default();
                let stored = state.with_db(|db| {
                    db.set_manga_details(manga.id, &genres, format.as_deref())?;
                    Ok(db.mark_manga_details_checked(manga.id)?)
                });
                if let Err(e) = stored {
                    eprintln!("[manga] genres: {}: {e}", manga.id);
                }
            }
            Err(e) => {
                eprintln!("[manga] genres: {} ({}): {e}", manga.id, manga.title);
                failures += 1;
                if failures >= MAX_CONSECUTIVE_FAILURES {
                    break;
                }
            }
        }
    }
}

#[tauri::command]
pub async fn manga_search(query: String) -> Result<Vec<CatalogManga>, String> {
    search_manga(&query).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn manga_detail(anilist_id: i64) -> Result<Option<MangaDetail>, String> {
    fetch_manga_detail(anilist_id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn manga_follow(
    app: AppHandle,
    state: State<'_, AppState>,
    anilist_id: i64,
    last_read: Option<String>,
    status: Option<String>,
) -> Result<Manga, String> {
    let status = status.unwrap_or_else(|| "reading".into());
    if !READING_STATUSES.contains(&status.as_str()) {
        return Err(format!("invalid reading status '{status}'"));
    }
    let detail = fetch_manga_detail(anilist_id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("AniList has no manga {anilist_id}"))?
        .manga;
    // The detail payload has no genres: the detached fill below gets them, so
    // following never waits on a background-priority AniList request.
    let format = detail.format;
    let new = NewManga {
        anilist_id: detail.id,
        title: detail.title,
        title_native: detail.title_native,
        cover_url: detail.cover_url,
        country: detail.country,
        status: detail.status,
    };
    let id = state.with_db(|db| {
        let id = db.upsert_manga(&new)?;
        db.set_manga_followed(id, true)?;
        db.set_manga_status(id, &status)?;
        db.set_manga_details(id, &[], format.as_deref())?;
        if let Some(number) = last_read.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            db.set_manga_read_cascade_via(id, number, true, "backfill")?;
        }
        Ok(id)
    })?;
    let manga = load_manga(&state, id)?;
    // A planned title is not read yet: its chapters arrive at the first refresh
    // after its status becomes `reading`.
    if status == "reading" {
        if let Err(e) = check_chapters(&state, &manga).await {
            eprintln!("[manga] follow: {id} ({}): {e}", manga.title);
        }
    }
    let result = load_manga(&state, id);
    spawn_manga_details_fill(app);
    result
}

#[tauri::command]
pub async fn manga_unfollow(state: State<'_, AppState>, manga_id: i64) -> Result<(), String> {
    Ok(state.with_db(|db| Ok(db.set_manga_followed(manga_id, false)?))?)
}

#[tauri::command]
pub async fn manga_list_followed(state: State<'_, AppState>) -> Result<Vec<Manga>, String> {
    Ok(state.with_db(|db| Ok(db.followed_manga()?))?)
}

#[tauri::command]
pub async fn manga_set_status(state: State<'_, AppState>, manga_id: i64, status: String) -> Result<(), String> {
    Ok(state.with_db(|db| Ok(db.set_manga_status(manga_id, &status)?))?)
}

#[tauri::command]
pub async fn manga_library(state: State<'_, AppState>) -> Result<Vec<MangaLibraryItem>, String> {
    Ok(state.with_db(|db| {
        let languages = parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref());
        Ok(db.manga_library(&languages)?)
    })?)
}

#[tauri::command]
pub async fn manga_pending(state: State<'_, AppState>) -> Result<Vec<PendingManga>, String> {
    Ok(state.with_db(|db| {
        let languages = parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref());
        Ok(db.pending_manga(&languages)?)
    })?)
}

#[tauri::command]
pub async fn manga_chapters(state: State<'_, AppState>, manga_id: i64) -> Result<MangaChapters, String> {
    Ok(state.with_db(|db| {
        Ok(MangaChapters {
            chapters: db.list_manga_chapters(manga_id)?,
            read: db.read_manga_numbers(manga_id)?,
        })
    })?)
}

#[tauri::command]
pub async fn manga_refresh(state: State<'_, AppState>, manga_id: i64) -> Result<usize, String> {
    let manga = load_manga(&state, manga_id)?;
    check_chapters(&state, &manga).await
}

#[tauri::command]
pub async fn manga_set_read(
    state: State<'_, AppState>,
    manga_id: i64,
    number: String,
    read: bool,
) -> Result<(), String> {
    Ok(state.with_db(|db| Ok(db.set_manga_read_cascade(manga_id, &number, read)?))?)
}

#[tauri::command]
pub async fn manga_set_page(
    state: State<'_, AppState>,
    manga_id: i64,
    number: String,
    page: i64,
) -> Result<(), String> {
    Ok(state.with_db(|db| Ok(db.set_manga_last_page(manga_id, &number, page)?))?)
}

#[tauri::command]
pub async fn manga_last_page(
    state: State<'_, AppState>,
    manga_id: i64,
    number: String,
) -> Result<Option<i64>, String> {
    Ok(state.with_db(|db| Ok(db.get_manga_last_page(manga_id, &number)?))?)
}

/// The chapter languages, in the reader's order of preference.
#[tauri::command]
pub async fn manga_get_languages(state: State<'_, AppState>) -> Result<String, String> {
    let setting = state.with_db(|db| Ok(db.get_setting(LANGUAGES_SETTING)?))?;
    Ok(parse_languages(setting.as_deref()).join(","))
}

#[tauri::command]
pub async fn manga_set_languages(state: State<'_, AppState>, languages: String) -> Result<(), String> {
    let value = parse_languages(Some(&languages)).join(",");
    state.with_db(|db| Ok(db.set_setting(LANGUAGES_SETTING, &value)?))?;
    // Chapters in a newly chosen language appear at the next refresh, not after the hour's wait.
    state.with_db(|db| Ok(db.forget_manga_checks()?))?;
    Ok(())
}

#[tauri::command]
pub async fn manga_chapter_page_count(app: AppHandle, source: String, chapter_id: String) -> Result<usize, String> {
    pages::chapter_page_count(source_kind(&source)?, &cache_root(&app)?, &chapter_id)
        .await
        .map_err(|e| e.to_string())
}

fn source_kind(source: &str) -> Result<SourceKind, String> {
    SourceKind::parse(source).ok_or_else(|| format!("unknown manga source '{source}'"))
}

fn cache_root(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join(pages::MANGA_CACHE_SUBDIR))
}

/// Path of one cached page image, for the frontend to open through the asset protocol.
#[tauri::command]
pub async fn manga_chapter_page(
    app: AppHandle,
    source: String,
    chapter_id: String,
    index: usize,
) -> Result<String, String> {
    let path = pages::chapter_page(source_kind(&source)?, &cache_root(&app)?, &chapter_id, index)
        .await
        .map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3600;
    const NOW: i64 = 1_000_000;

    #[test]
    fn languages_come_from_the_setting_and_only_es_and_en_count() {
        assert_eq!(parse_languages(None), ["es", "en"]);
        assert_eq!(parse_languages(Some("en")), ["en"]);
        assert_eq!(parse_languages(Some("en, fr, es")), ["en", "es"]);
        assert_eq!(parse_languages(Some("")), ["es", "en"]);
        assert_eq!(parse_languages(Some("fr")), ["es", "en"]);
    }

    #[test]
    fn a_manga_is_due_unless_it_failed_or_was_checked_recently() {
        assert!(!is_due(None, Some(NOW - HOUR), NOW, false));
        assert!(is_due(None, Some(NOW - 7 * HOUR), NOW, false));
        assert!(!is_due(Some(NOW - 600), None, NOW, false));
        assert!(is_due(None, None, NOW, false));
        assert!(is_due(Some(NOW - 600), Some(NOW - HOUR), NOW, true));
    }

    #[test]
    fn light_novels_have_no_chapter_source() {
        assert!(!has_chapter_source(Some("NOVEL")));
        assert!(has_chapter_source(Some("MANGA")));
        assert!(has_chapter_source(Some("ONE_SHOT")));
        assert!(has_chapter_source(None));
    }

    #[test]
    fn chapter_mapping_keeps_the_source_fields() {
        let c = to_new_chapter(SourceChapter {
            source_chapter_id: "abc".into(),
            number: "10.5".into(),
            language: "es".into(),
            group_name: Some("Group".into()),
            external_url: Some("https://example.com/c".into()),
            published_at: Some(123),
            pages: 20,
        });
        assert_eq!(c.source, "mangadex");
        assert_eq!(c.source_chapter_id, "abc");
        assert_eq!(c.number, "10.5");
        assert_eq!(c.language, "es");
        assert_eq!(c.group_name.as_deref(), Some("Group"));
        assert_eq!(c.external_url.as_deref(), Some("https://example.com/c"));
        assert_eq!(c.published_at, Some(123));
    }
}
