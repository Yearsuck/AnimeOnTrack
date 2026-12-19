//! Reading light novels in the app: text sources, chapter lists, chapter text, read marks.
//!
//! The DB lock is only taken before and after the network calls, never across them.

use super::*;
use super::manga::{parse_languages, LANGUAGES_SETTING, SOURCE_TIMEOUT};
use crate::db::manga::Manga;
use crate::db::manga_novels::NovelProgress;
use crate::db::novel_reading::{merge_chapters, NovelChapterRow};
use crate::db::SourceLink;
use crate::novel::cache::{self, NOVEL_CACHE_SUBDIR};
use crate::novel::kind::NovelKind;
use crate::novel::source::{is_not_found, ChapterText};
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Instant;

const MAX_QUERY_CHARS: usize = 200;
const MAX_ID_CHARS: usize = 200;
/// A title a source did not have is searched there again after this long.
const RESEARCH_AFTER_SECS: i64 = 7 * 24 * 60 * 60;
/// The chapter lists are not asked again for a title within this time.
const REFRESH_TTL: std::time::Duration = std::time::Duration::from_secs(5 * 60);

static LAST_REFRESH: LazyLock<Mutex<HashMap<i64, Instant>>> = LazyLock::new(Default::default);
/// Most titles the throttle remembers; older stamps are dropped first.
const MAX_STAMPS: usize = 512;

#[derive(Serialize)]
pub struct NovelSourceState {
    pub source: &'static str,
    /// The language of every chapter of the site (`en` or `es`).
    pub language: &'static str,
    /// The title was found there.
    pub found: bool,
    /// Unlinked by the user.
    pub blocked: bool,
    /// The last request to it failed.
    pub failed: bool,
    /// The source was asked for this title at least once (a match or a miss).
    pub searched: bool,
    /// The site is in one of the reader's languages. When not, it is never asked.
    pub serves: bool,
    /// The entry was picked by the user.
    pub manual: bool,
}

/// One entry a source offers for a typed search.
#[derive(Serialize)]
pub struct NovelCandidate {
    pub id: String,
    pub title: String,
}

/// The chapter list of a novel: one row per number within a language, from the first
/// source (in preference order) that has chapters in it, and the numbers already read.
#[derive(Serialize)]
pub struct NovelChapterList {
    pub chapters: Vec<NovelChapterRow>,
    pub read: Vec<String>,
}

/// A chapter ready to read: plain paragraphs only.
#[derive(Serialize)]
pub struct NovelChapterText {
    pub source: String,
    pub language: String,
    pub number: String,
    pub title: Option<String>,
    pub volume: Option<String>,
    /// The chapter's own heading when the text opens with one.
    pub heading: Option<String>,
    pub paragraphs: Vec<String>,
}

fn clean(text: &str, max_chars: usize, what: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > max_chars {
        return Err(format!("invalid {what}"));
    }
    Ok(text.to_string())
}

fn kind_of(source: &str) -> Result<NovelKind, String> {
    NovelKind::parse(source).ok_or_else(|| format!("unknown novel source '{source}'"))
}

fn cache_root(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join(NOVEL_CACHE_SUBDIR))
}

fn load_novel(state: &AppState, manga_id: i64) -> Result<Manga, String> {
    let manga = state
        .with_db(|db| Ok(db.get_manga(manga_id)?))?
        .ok_or_else(|| format!("manga {manga_id} not found"))?;
    if !manga.format.as_deref().is_some_and(|f| f.eq_ignore_ascii_case("NOVEL")) {
        return Err(format!("{} is not a light novel", manga.title));
    }
    Ok(manga)
}

/// What to do with one source for one title.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Plan {
    Skip,
    Search,
    Fetch(String),
}

fn plan_source(link: Option<&SourceLink>, serves: bool, now: i64) -> Plan {
    if !serves || link.is_some_and(|l| l.blocked) {
        return Plan::Skip;
    }
    match link {
        Some(l) if l.source_manga_id.is_some() => Plan::Fetch(l.source_manga_id.clone().unwrap_or_default()),
        Some(l) if l.searched_at.is_some_and(|at| now - at < RESEARCH_AFTER_SECS) => Plan::Skip,
        _ => Plan::Search,
    }
}

/// What asking one source came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Skipped,
    Answered,
    Failed,
}

/// The stamp of a round in progress. It stays only if [`RefreshGuard::finish`] sees an
/// answer: an early return, a dropped future, all-failed or all-skipped rounds forget it.
struct RefreshGuard {
    manga_id: i64,
    keep: bool,
}

impl RefreshGuard {
    fn finish(mut self, outcomes: &[Outcome]) {
        self.keep = outcomes.contains(&Outcome::Answered);
    }
}

impl Drop for RefreshGuard {
    fn drop(&mut self) {
        if !self.keep {
            forget_stamp(self.manga_id);
        }
    }
}

/// What a result fetched before an await was fetched for.
#[derive(Debug, Clone, Copy)]
enum Fetched<'a> {
    /// The chapters of this stored entry.
    Chapters(&'a str),
    /// A search for an entry.
    Search,
}

/// A result may still be stored only if the link is what it was when the request went out:
/// not blocked meanwhile, the same entry for a chapter fetch (a block then unblock clears
/// it), still without an entry for a search (a hand pick or an earlier match took over).
fn link_allows(link: Option<&SourceLink>, what: Fetched) -> bool {
    match (what, link) {
        (Fetched::Search, None) => true,
        (Fetched::Search, Some(l)) => !l.blocked && !l.manual && l.source_manga_id.is_none(),
        (Fetched::Chapters(_), None) => false,
        (Fetched::Chapters(id), Some(l)) => !l.blocked && l.source_manga_id.as_deref() == Some(id),
    }
}

fn current_link(db: &crate::db::Db, manga_id: i64, source: &str) -> anyhow::Result<Option<SourceLink>> {
    Ok(db.novel_source_links(manga_id)?.into_iter().find(|l| l.source == source))
}

async fn bounded<T>(what: &str, fut: impl std::future::Future<Output = anyhow::Result<T>>) -> anyhow::Result<T> {
    tokio::time::timeout(SOURCE_TIMEOUT, fut)
        .await
        .map_err(|_| anyhow::anyhow!("{what} did not answer in time"))?
}

/// Ask one source about one title and cache its chapters. Failures are recorded per source
/// and never stop the others.
async fn refresh_source(
    state: &AppState,
    manga: &Manga,
    kind: NovelKind,
    link: Option<SourceLink>,
    titles: &[String],
    serves: bool,
) -> Outcome {
    let now = chrono::Utc::now().timestamp();
    let id = match plan_source(link.as_ref(), serves, now) {
        Plan::Skip => return Outcome::Skipped,
        Plan::Fetch(id) => id,
        Plan::Search => match bounded("search", kind.find(titles)).await {
            Ok(found) => {
                let claimed = state.with_db(|db| {
                    let id = found.as_ref().map(|n| n.source_novel_id.as_str());
                    // The user may have blocked or hand-picked the source while we waited.
                    if !link_allows(current_link(db, manga.id, kind.id())?.as_ref(), Fetched::Search) {
                        return Ok(None);
                    }
                    let taken = match id {
                        Some(id) => db.claim_novel_source(manga.id, kind.id(), id)?,
                        None => false,
                    };
                    db.save_novel_source_match(manga.id, kind.id(), id.filter(|_| taken), now)?;
                    db.mark_novel_source(manga.id, kind.id(), None)?;
                    Ok(taken.then(|| id.map(str::to_string)).flatten())
                });
                match claimed.ok().flatten() {
                    Some(id) => id,
                    None => return Outcome::Answered,
                }
            }
            Err(e) => {
                eprintln!("[novel] {} search {}: {e}", kind.id(), manga.title);
                let _ = state.with_db(|db| Ok(db.mark_novel_source(manga.id, kind.id(), Some(now))?));
                return Outcome::Failed;
            }
        },
    };
    match bounded("chapters", kind.chapters(&id)).await {
        Ok(chapters) => {
            let stored = state.with_db(|db| {
                if !link_allows(current_link(db, manga.id, kind.id())?.as_ref(), Fetched::Chapters(&id)) {
                    return Ok(());
                }
                db.replace_novel_chapters(manga.id, kind.id(), kind.language(), &chapters)?;
                db.mark_novel_source(manga.id, kind.id(), None)?;
                Ok(())
            });
            if let Err(e) = stored {
                eprintln!("[novel] {} store {}: {e}", kind.id(), manga.title);
                return Outcome::Failed;
            }
            Outcome::Answered
        }
        Err(e) if is_not_found(&e) => {
            let _ = state.with_db(|db| Ok(db.forget_novel_source_match(manga.id, kind.id(), &id)?));
            Outcome::Answered
        }
        Err(e) => {
            eprintln!("[novel] {} chapters {}: {e}", kind.id(), manga.title);
            let _ = state.with_db(|db| Ok(db.mark_novel_source(manga.id, kind.id(), Some(now))?));
            Outcome::Failed
        }
    }
}

/// `true` (and the title is stamped) when it may refresh now; `false` while a refresh of it
/// ran within [`REFRESH_TTL`], so two concurrent calls never both go to the network.
fn begin_refresh(manga_id: i64) -> Option<RefreshGuard> {
    let mut stamps = LAST_REFRESH.lock().unwrap_or_else(|e| e.into_inner());
    if stamps.get(&manga_id).is_some_and(|at| at.elapsed() < REFRESH_TTL) {
        return None;
    }
    if stamps.len() >= MAX_STAMPS {
        stamps.retain(|_, at| at.elapsed() < REFRESH_TTL);
        if stamps.len() >= MAX_STAMPS {
            stamps.clear();
        }
    }
    stamps.insert(manga_id, Instant::now());
    Some(RefreshGuard { manga_id, keep: false })
}

fn forget_stamp(manga_id: i64) {
    LAST_REFRESH.lock().unwrap_or_else(|e| e.into_inner()).remove(&manga_id);
}

fn chapter_list(state: &AppState, manga_id: i64) -> Result<NovelChapterList, String> {
    Ok(state.with_db(|db| {
        let languages = parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref());
        let order: Vec<&str> = NovelKind::ALL.iter().map(|k| k.id()).collect();
        let chapters = merge_chapters(db.novel_chapter_rows(manga_id)?, &order, &languages);
        Ok(NovelChapterList { chapters, read: db.novel_read_numbers(manga_id)? })
    })?)
}

/// Every text source, in order of preference, and what it knows of the title.
#[tauri::command]
pub async fn novel_sources(state: State<'_, AppState>, manga_id: i64) -> Result<Vec<NovelSourceState>, String> {
    load_novel(&state, manga_id)?;
    Ok(state.with_db(|db| {
        let links = db.novel_source_links(manga_id)?;
        let languages = parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref());
        Ok(NovelKind::ALL
            .into_iter()
            .map(|kind| {
                let link = links.iter().find(|l| l.source == kind.id());
                NovelSourceState {
                    source: kind.id(),
                    language: kind.language(),
                    found: link.is_some_and(|l| l.source_manga_id.is_some()),
                    blocked: link.is_some_and(|l| l.blocked),
                    failed: link.is_some_and(|l| l.last_failed_at.is_some()),
                    searched: link.is_some_and(|l| l.searched_at.is_some() || l.source_manga_id.is_some()),
                    serves: kind.serves(&languages),
                    manual: link.is_some_and(|l| l.manual && l.source_manga_id.is_some()),
                }
            })
            .collect())
    })?)
}

/// `enabled = false` unlinks the source and removes its chapters; read marks stay.
#[tauri::command]
pub async fn novel_set_source(
    state: State<'_, AppState>,
    manga_id: i64,
    source: String,
    enabled: bool,
) -> Result<(), String> {
    let kind = kind_of(&source)?;
    load_novel(&state, manga_id)?;
    state.with_db(|db| Ok(db.set_novel_source_blocked(manga_id, kind.id(), !enabled)?))?;
    forget_stamp(manga_id);
    Ok(())
}

/// Refreshes the chapter lists from the sources (at most every 5 minutes per title) and
/// returns the merged list: per language the chapters of the first source that has any,
/// one row per number, in reading order, languages in the reader's order.
#[tauri::command]
pub async fn novel_chapters(state: State<'_, AppState>, manga_id: i64) -> Result<NovelChapterList, String> {
    let manga = load_novel(&state, manga_id)?;
    let cached = chapter_list(&state, manga_id)?;
    let Some(guard) = begin_refresh(manga_id) else {
        return Ok(cached);
    };
    let (links, titles, languages) = state.with_db(|db| {
        Ok((
            db.novel_source_links(manga_id)?,
            db.manga_search_titles(manga_id)?,
            parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref()),
        ))
    })?;
    let titles = titles
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| std::iter::once(manga.title.clone()).chain(manga.title_native.clone()).collect());
    let [a, b, c] = NovelKind::ALL;
    let link_of = |kind: NovelKind| links.iter().find(|l| l.source == kind.id()).cloned();
    let outcomes = tokio::join!(
        refresh_source(&state, &manga, a, link_of(a), &titles, a.serves(&languages)),
        refresh_source(&state, &manga, b, link_of(b), &titles, b.serves(&languages)),
        refresh_source(&state, &manga, c, link_of(c), &titles, c.serves(&languages)),
    );
    guard.finish(&[outcomes.0, outcomes.1, outcomes.2]);
    chapter_list(&state, manga_id)
}

/// The text of one chapter (`chapter_id` is a `source_chapter_id` of the list), from the
/// disk cache or the source. Never returns markup.
#[tauri::command]
pub async fn novel_chapter_text(
    app: AppHandle,
    state: State<'_, AppState>,
    manga_id: i64,
    chapter_id: String,
) -> Result<NovelChapterText, String> {
    let chapter_id = clean(&chapter_id, MAX_ID_CHARS, "chapter")?;
    load_novel(&state, manga_id)?;
    let row = state
        .with_db(|db| Ok(db.novel_chapter_row(manga_id, &chapter_id)?))?
        .ok_or_else(|| "unknown chapter: refresh the chapter list".to_string())?;
    let kind = kind_of(&row.source)?;
    kind.validate_chapter_id(&chapter_id).map_err(|e| e.to_string())?;
    let root = cache_root(&app)?;
    let text: ChapterText = match cache::read(&root, kind.id(), &chapter_id) {
        Some(text) => text,
        None => {
            let text = bounded("chapter", kind.text(&chapter_id)).await.map_err(|e| e.to_string())?;
            if let Err(e) = cache::write(&root, kind.id(), &chapter_id, &text) {
                eprintln!("[novel] cache {chapter_id}: {e}");
            }
            text
        }
    };
    Ok(NovelChapterText {
        source: row.source,
        language: row.language,
        number: row.number,
        title: row.title,
        volume: row.volume,
        heading: text.heading,
        paragraphs: text.paragraphs,
    })
}

/// Marks the chapter (a number of the list) and every earlier one read, and raises the
/// novel counter to match (chapters read, or volumes completed in `volume` unit).
#[tauri::command]
pub async fn novel_mark_read(
    state: State<'_, AppState>,
    manga_id: i64,
    chapter_number: String,
) -> Result<NovelProgress, String> {
    let number = clean(&chapter_number, 20, "chapter number")?;
    load_novel(&state, manga_id)?;
    Ok(state.with_db(|db| {
        let languages = parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref());
        let order: Vec<&str> = NovelKind::ALL.iter().map(|k| k.id()).collect();
        Ok(db.mark_novel_chapter_read(manga_id, &number, &order, &languages)?)
    })?)
}

/// Search one source for a typed `query`: the entries to pick the title from.
#[tauri::command]
pub async fn novel_source_search(source: String, query: String) -> Result<Vec<NovelCandidate>, String> {
    let kind = kind_of(&source)?;
    let query = clean(&query, MAX_QUERY_CHARS, "search")?;
    let found = bounded("source", kind.search(&query)).await.map_err(|e| e.to_string())?;
    Ok(found.into_iter().map(|n| NovelCandidate { id: n.source_novel_id, title: n.title }).collect())
}

/// Take `source_novel_id` as the entry of `source` for the title, as picked by the user.
/// Refused when another followed title holds that entry. Chapters come with the next
/// `novel_chapters` call.
#[tauri::command]
pub async fn novel_set_source_match(
    state: State<'_, AppState>,
    manga_id: i64,
    source: String,
    source_novel_id: String,
) -> Result<(), String> {
    let kind = kind_of(&source)?;
    let id = clean(&source_novel_id, MAX_ID_CHARS, "source entry")?;
    load_novel(&state, manga_id)?;
    kind.validate_novel_id(&id).map_err(|e| e.to_string())?;
    let now = chrono::Utc::now().timestamp();
    let taken = state.with_db(|db| {
        if !db.get_manga(manga_id)?.is_some_and(|m| m.followed) {
            return Err(anyhow::anyhow!("manga {manga_id} is not followed").into());
        }
        Ok(!db.set_manual_novel_source_match(manga_id, kind.id(), &id, now)?)
    })?;
    if taken {
        return Err("that entry already belongs to another followed title".into());
    }
    forget_stamp(manga_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(id: Option<&str>, searched_at: Option<i64>, blocked: bool) -> SourceLink {
        SourceLink {
            source: "s".into(),
            source_manga_id: id.map(str::to_string),
            searched_at,
            blocked,
            last_failed_at: None,
            manual: false,
        }
    }

    #[test]
    fn a_source_is_searched_once_a_week_and_read_when_matched() {
        let now = 10 * RESEARCH_AFTER_SECS;
        assert_eq!(plan_source(None, true, now), Plan::Search);
        assert_eq!(plan_source(None, false, now), Plan::Skip);
        assert_eq!(plan_source(Some(&link(None, Some(now - 10), false)), true, now), Plan::Skip);
        assert_eq!(plan_source(Some(&link(None, Some(now - RESEARCH_AFTER_SECS - 1), false)), true, now), Plan::Search);
        assert_eq!(plan_source(Some(&link(Some("x"), Some(now), false)), true, now), Plan::Fetch("x".into()));
        assert_eq!(plan_source(Some(&link(Some("x"), None, true)), true, now), Plan::Skip);
    }

    #[test]
    fn queries_and_ids_are_bounded() {
        assert!(clean("  ", 10, "q").is_err());
        assert!(clean("abcdef", 3, "q").is_err());
        assert_eq!(clean(" ab ", 3, "q").unwrap(), "ab");
        assert!(kind_of("mangadex").is_err());
        assert_eq!(kind_of("bakatsuki").unwrap(), NovelKind::BakaTsuki);
    }

    #[test]
    fn the_refresh_stamp_stays_only_after_an_answered_round_and_stays_bounded() {
        use Outcome::*;
        let id = 9_000_001;
        let guard = begin_refresh(id).unwrap();
        assert!(begin_refresh(id).is_none());
        drop(guard); // an early return or a dropped future
        let guard = begin_refresh(id).unwrap();
        guard.finish(&[Failed, Skipped, Failed]);
        let guard = begin_refresh(id).unwrap();
        guard.finish(&[Skipped, Skipped, Skipped]);
        let guard = begin_refresh(id).unwrap();
        guard.finish(&[Failed, Answered, Skipped]);
        assert!(begin_refresh(id).is_none());
        forget_stamp(id);
        for n in 0..(MAX_STAMPS as i64 * 2) {
            std::mem::forget(begin_refresh(9_100_000 + n));
        }
        assert!(LAST_REFRESH.lock().unwrap().len() <= MAX_STAMPS);
    }

    #[test]
    fn an_in_flight_result_is_stored_only_if_the_link_is_what_it_was() {
        let mut l = link(Some("x"), Some(1), false);
        assert!(link_allows(Some(&l), Fetched::Chapters("x")));
        assert!(!link_allows(Some(&l), Fetched::Chapters("y")));
        assert!(!link_allows(None, Fetched::Chapters("x")));
        assert!(!link_allows(Some(&l), Fetched::Search));
        l.manual = true;
        assert!(link_allows(Some(&l), Fetched::Chapters("x")));
        l.blocked = true;
        assert!(!link_allows(Some(&l), Fetched::Chapters("x")));
        // Block then unblock cleared the id: the stale chapters are refused.
        let cleared = link(None, None, false);
        assert!(!link_allows(Some(&cleared), Fetched::Chapters("x")));
        assert!(link_allows(Some(&cleared), Fetched::Search));
        assert!(link_allows(None, Fetched::Search));
    }
}
