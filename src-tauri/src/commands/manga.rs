//! Manga commands: AniList identity, chapters from several sources, reading progress.

use super::manga_undo::{keep_for_undo, Before};
use super::*;
use crate::anilist::manga::CatalogManga;
use crate::anilist::manga_genres::fetch_manga_tags;
use super::manga_novels::{fill_novel_totals, store_novel_totals};
use crate::db::SourceLink;
use crate::db::manga::{Chapter, Manga, MangaLibraryItem, NewChapter, NewManga, PendingManga, READING_STATUSES};
use crate::manga::kind::{canonical_number, SourceKind};
use crate::manga::pages;
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Duration;
use tauri::{Emitter, Manager};
use tokio::task::JoinSet;
use crate::manga::source::{is_not_found, MangaSource, SourceChapter, SourceManga, Wanted};

pub(super) const LANGUAGES_SETTING: &str = "manga_languages";
const FAILURE_BACKOFF_SECS: i64 = 6 * 60 * 60;
const RECHECK_AFTER_SECS: i64 = 60 * 60;
/// A title a source did not have is searched there again after this long.
const RESEARCH_AFTER_SECS: i64 = 7 * 24 * 60 * 60;
/// The same when the user asks: they press Refresh because something is missing.
const RESEARCH_ASKED_SECS: i64 = 10 * 60;
/// Raise it when the matcher finds titles it used to miss: every miss is then searched again.
const MATCHER_VERSION: i64 = 2;
/// Something that keeps failing is down: stop instead of timing out on every title.
const MAX_CONSECUTIVE_FAILURES: u32 = 3;
/// One answer someone is waiting for must come within this long, or the source failed.
pub(super) const SOURCE_TIMEOUT: Duration = if cfg!(test) { Duration::from_millis(200) } else { Duration::from_secs(20) };
/// The same for a whole check (searches and chapters): each source is stored as it answers, so
/// a slow one holds nobody up.
const CHECK_TIMEOUT: Duration = if cfg!(test) { Duration::from_millis(200) } else { Duration::from_secs(45) };
/// How long the searches wait for MangaDex's names of a title.
const NAMES_TIMEOUT: Duration = Duration::from_secs(5);
static REFRESHING: AtomicBool = AtomicBool::new(false);
/// One details fill at a time: a follow and a refresh would fetch the same rows.
static FILLING: AtomicBool = AtomicBool::new(false);

/// Sources being asked right now for a title, so nobody asks them twice and the screen can
/// say "searching".
static ASKING: LazyLock<Mutex<HashSet<(i64, SourceKind)>>> = LazyLock::new(Default::default);

fn asking() -> std::sync::MutexGuard<'static, HashSet<(i64, SourceKind)>> {
    ASKING.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn is_asking(manga_id: i64, kind: SourceKind) -> bool {
    asking().contains(&(manga_id, kind))
}

/// The sources one check has taken for a title; dropping it releases what is left.
struct Claim {
    manga_id: i64,
    kinds: Vec<SourceKind>,
}

impl Claim {
    /// Those of `kinds` that nobody is asking about this title.
    fn take(manga_id: i64, kinds: &[SourceKind]) -> Self {
        let mut held = asking();
        Self { manga_id, kinds: kinds.iter().copied().filter(|kind| held.insert((manga_id, *kind))).collect() }
    }

    fn release(&self, kind: SourceKind) {
        if self.kinds.contains(&kind) {
            asking().remove(&(self.manga_id, kind));
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.kinds.iter().for_each(|kind| self.release(*kind));
    }
}

#[derive(Serialize)]
pub struct MangaChapters {
    pub chapters: Vec<Chapter>,
    pub read: Vec<String>,
}

pub(super) fn parse_languages(setting: Option<&str>) -> Vec<String> {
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

fn to_new_chapter(kind: SourceKind, c: SourceChapter) -> NewChapter {
    NewChapter {
        // MangaDex numbers stay as they come: stored reading progress is keyed by them.
        number: if kind == SourceKind::MangaDex { c.number } else { canonical_number(&c.number) },
        language: c.language,
        source: kind.id().into(),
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

/// What to ask one source about one title.
#[derive(Debug, Clone, PartialEq)]
enum Action {
    /// Its entry there is known: get the chapters.
    Fetch(String),
    /// Look the title up first.
    Search,
}

/// The entry of the source the title is linked to. MangaDex's is kept on the title itself.
fn stored_id<'a>(kind: SourceKind, manga: &'a Manga, link: Option<&'a SourceLink>) -> Option<&'a str> {
    if kind == SourceKind::MangaDex {
        manga.mangadex_id.as_deref()
    } else {
        link.and_then(|l| l.source_manga_id.as_deref())
    }
}

/// The sources in these links that have never been asked for what the title is now: no
/// entry, no miss, no failure.
fn open_sources<'a>(
    links: &'a [SourceLink],
    manga: &'a Manga,
    languages: &'a [String],
) -> impl Iterator<Item = SourceKind> + 'a {
    links.iter().filter_map(move |link| {
        SourceKind::parse(&link.source).filter(|&kind| {
            kind.serves(languages)
                && !link.blocked
                && stored_id(kind, manga, Some(link)).is_none()
                && link.searched_at.is_none()
                && link.last_failed_at.is_none()
        })
    })
}

/// `None`: leave this source alone. A miss is searched again after `research_after` seconds.
fn plan_source(
    kind: SourceKind,
    link: Option<&SourceLink>,
    languages: &[String],
    manga: &Manga,
    now: i64,
    research_after: i64,
) -> Option<Action> {
    if !kind.serves(languages) || link.is_some_and(|l| l.blocked) {
        return None;
    }
    if let Some(id) = stored_id(kind, manga, link) {
        return Some(Action::Fetch(id.into()));
    }
    let recent = link.and_then(|l| l.searched_at).is_some_and(|at| now - at < research_after);
    (!recent).then_some(Action::Search)
}

/// The title as AniList knows it. Without AniList's titles (it did not answer) the stored ones
/// are searched: a hit is a hit, and a miss is searched again once the titles arrive.
fn wanted(db: &Db, manga: &Manga) -> anyhow::Result<Wanted> {
    let mut titles = db.manga_search_titles(manga.id)?.unwrap_or_default();
    for title in std::iter::once(&manga.title).chain(&manga.title_native) {
        if !titles.iter().any(|t| t.to_lowercase() == title.to_lowercase()) {
            titles.push(title.clone());
        }
    }
    // Seen on the title's page, when it has been opened.
    let detail = db
        .web_cache_get(&super::manga_catalog::detail_key(manga.anilist_id))?
        .and_then(|(json, _)| serde_json::from_str::<serde_json::Value>(&json).ok())
        .unwrap_or_default();
    let country = || detail["manga"]["country"].as_str().map(str::to_string);
    Ok(Wanted {
        anilist_id: manga.anilist_id,
        titles,
        country: manga.country.clone().or_else(country),
        year: detail["manga"]["start_year"].as_i64(),
        ..Default::default()
    })
}

/// Consecutive failures of each source during one background run.
#[derive(Default)]
struct Breaker([u32; SourceKind::ALL.len()]);

impl Breaker {
    fn is_down(&self, kind: SourceKind) -> bool {
        self.0[kind as usize] >= MAX_CONSECUTIVE_FAILURES
    }

    fn record(&mut self, kind: SourceKind, ok: bool) {
        let failures = &mut self.0[kind as usize];
        *failures = if ok { 0 } else { *failures + 1 };
    }
}

/// What one source answered.
struct Outcome {
    kind: SourceKind,
    /// The result of a search: `Some(None)` when the source does not have the title.
    found: Option<Option<String>>,
    chapters: Result<Vec<SourceChapter>, String>,
    /// The stored entry answered 404: it is gone from the source, not just unreachable.
    gone: bool,
}

/// The network part of one source, bounded by [`CHECK_TIMEOUT`]. No DB access here.
async fn ask_source<S: MangaSource>(
    kind: SourceKind,
    source: &S,
    action: Action,
    wanted: &Wanted,
    languages: &[String],
) -> Outcome {
    match tokio::time::timeout(CHECK_TIMEOUT, ask_source_unbounded(kind, source, action, wanted, languages)).await {
        Ok(outcome) => outcome,
        Err(_) => Outcome {
            kind,
            found: None,
            gone: false,
            chapters: Err(format!("no answer in {} s", CHECK_TIMEOUT.as_secs_f32().max(1.0).round())),
        },
    }
}

async fn ask_source_unbounded<S: MangaSource>(
    kind: SourceKind,
    source: &S,
    action: Action,
    wanted: &Wanted,
    languages: &[String],
) -> Outcome {
    let (id, found) = match action {
        Action::Fetch(id) => (id, None),
        Action::Search => match source.find(wanted).await {
            Ok(Some(SourceManga { source_manga_id: id, .. })) => (id.clone(), Some(Some(id))),
            Ok(None) => return Outcome { kind, found: Some(None), chapters: Ok(Vec::new()), gone: false },
            Err(e) => return Outcome { kind, found: None, chapters: Err(e.to_string()), gone: false },
        },
    };
    let (chapters, gone) = match source.chapters(&id, languages).await {
        Ok(list) => (Ok(list), false),
        // Only the stored entry counts: a freshly found one that 404s is not a stale match.
        Err(e) => (Err(e.to_string()), found.is_none() && is_not_found(&e)),
    };
    Outcome { kind, found, chapters, gone }
}

/// A title-matched source's answer that must not be taken: the entry already belongs to
/// another followed title, or a one-shot would get a whole series. It becomes "not here".
/// Returns whether it was rejected.
fn reject_wrong_match(db: &Db, manga: &Manga, outcome: &mut Outcome, manual: bool) -> anyhow::Result<bool> {
    // An entry the user picked is theirs to judge: a one-shot may well have many chapters there.
    if outcome.kind == SourceKind::MangaDex || manual {
        return Ok(false);
    }
    let one_shot = manga.format.as_deref() == Some("ONE_SHOT");
    let many = matches!(&outcome.chapters, Ok(list) if list.iter().map(|c| c.number.as_str()).collect::<HashSet<_>>().len() > 1);
    if one_shot && outcome.found.is_some() && outcome.chapters.is_err() {
        // Unknown whether this is a series: do not match it yet.
        outcome.found = None;
        return Ok(false);
    }
    let held = match &outcome.found {
        Some(Some(id)) => !db.claim_manga_source(manga.id, outcome.kind.id(), id)?,
        _ => false,
    };
    if held || (one_shot && many) {
        outcome.found = Some(None);
        outcome.chapters = Ok(Vec::new());
        return Ok(true);
    }
    Ok(false)
}

/// Store one source's match, failure and chapters; returns how many chapter numbers are new.
/// A wrong match in `outcome` is first turned into "not here". `None`, with nothing stored:
/// the answer is stale, the source was unlinked or the title's entry is no longer the one
/// `asked` was planned on.
fn record(db: &Db, manga_id: i64, asked: &Action, outcome: &mut Outcome, now: i64) -> anyhow::Result<Option<usize>> {
    // Read again: the user may have unlinked a source while it was being asked.
    let links = db.manga_source_links(manga_id)?;
    let manga = db.get_manga(manga_id)?;
    let source = outcome.kind.id();
    let link = links.iter().find(|l| l.source == source);
    if link.is_some_and(|l| l.blocked) {
        return Ok(None);
    }
    if let Some(manga) = &manga {
        let planned_on = match asked {
            Action::Fetch(id) => Some(id.as_str()),
            Action::Search => None,
        };
        if stored_id(outcome.kind, manga, link) != planned_on {
            return Ok(None);
        }
    }
    let manual = link.is_some_and(|l| l.manual);
    if let Some(manga) = &manga {
        if reject_wrong_match(db, manga, outcome, manual)? {
            db.prune_manga_chapters(manga_id, source, &[])?;
        }
    }
    if let Some(found) = &outcome.found {
        db.save_manga_source_match(manga_id, source, found.as_deref(), now)?;
        if let (SourceKind::MangaDex, Some(id)) = (outcome.kind, found) {
            db.set_manga_source_id(manga_id, id)?;
        }
    }
    // Searched again on the next refresh, not asked for the same dead entry for ever.
    // One 404 is a failure; a second in a row (the first left `last_failed_at`) is a gone
    // entry. A hand-picked entry stays and is only reported as failing.
    if outcome.gone && !manual && link.is_some_and(|l| l.last_failed_at.is_some()) {
        db.forget_manga_source_match(manga_id, source)?;
    }
    // After the match: saving one clears the failure.
    db.mark_manga_source(manga_id, source, outcome.chapters.is_err().then_some(now))?;
    let Ok(list) = &outcome.chapters else { return Ok(Some(0)) };
    let chapters: Vec<NewChapter> = list.iter().cloned().map(|c| to_new_chapter(outcome.kind, c)).collect();
    let added = db.upsert_manga_chapters(manga_id, &chapters)?;
    if !chapters.is_empty() {
        // After the upsert, so a changed id does not count as a new number.
        let ids: Vec<&str> = chapters.iter().map(|c| c.source_chapter_id.as_str()).collect();
        db.prune_manga_chapters(manga_id, source, &ids)?;
    }
    Ok(Some(added))
}

/// How the check of one title went.
#[derive(Debug, Default)]
struct Checked {
    added: usize,
    /// Sources that have the title and gave its chapters.
    answered: usize,
    /// Sources that answered but do not have the title.
    absent: usize,
    /// MangaDex, the one exact match, failed.
    mangadex_failed: bool,
    errors: Vec<String>,
    /// A source was skipped for failing too often in this run.
    held_back: bool,
    /// The user changed a source while the check ran and nothing was stored for it.
    owed: bool,
}

impl Checked {
    /// What to record for the title: checked, failed, or `None` when nothing was asked
    /// only because its sources are down.
    fn verdict(&self) -> Option<bool> {
        if self.answered > 0 {
            Some(true)
        } else if !self.errors.is_empty() && (self.mangadex_failed || self.absent == 0) {
            // Nobody has the title, and the source that would know could not say.
            Some(false)
        } else if self.absent > 0 {
            Some(true)
        } else {
            (!self.held_back).then_some(true)
        }
    }

    /// What `mark_manga_checked` gets.
    /// Nothing while a source is still owed a look: marking would hide it until the next
    /// due check, and undo the reset that relinking makes.
    fn mark(&self) -> Option<bool> {
        self.verdict().filter(|_| !self.owed)
    }

    /// The new chapter numbers; an error only when every source asked failed.
    fn result(&self) -> Result<usize, String> {
        if self.verdict() == Some(false) {
            Err(self.errors.join("; "))
        } else {
            Ok(self.added)
        }
    }
}

/// Ask `sources` about one title, all at once, and store each answer as it comes.
/// `released` hears of every source that is done with, and whether something was stored.
/// The DB lock is only taken before and after the network calls, never across them.
async fn ask_sources<S: MangaSource + Send + 'static>(
    db: &Mutex<Db>,
    manga: &Manga,
    sources: Vec<(SourceKind, S)>,
    mut breaker: Option<&mut Breaker>,
    (now, research_after): (i64, i64),
    released: &(dyn Fn(SourceKind, bool) + Sync),
) -> Result<Checked, String> {
    let mut checked = Checked::default();
    // MangaDex and the rest have no light novels: do not spend request budget on them.
    if !has_chapter_source(manga.format.as_deref()) {
        return Ok(checked);
    }
    let (links, mut wanted, languages) = with_lock(db, |db| {
        Ok((
            db.manga_source_links(manga.id)?,
            wanted(db, manga)?,
            parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref()),
        ))
    })?;
    let mut asked = Vec::new();
    for (kind, source) in sources {
        let link = links.iter().find(|l| l.source == kind.id());
        let action = plan_source(kind, link, &languages, manga, now, research_after);
        let is_down = action.is_some() && breaker.as_ref().is_some_and(|b| b.is_down(kind));
        checked.held_back |= is_down;
        match action.filter(|_| !is_down) {
            Some(action) => asked.push((kind, source, action)),
            None => released(kind, false),
        }
    }
    // Open already and not asked now (down, or left out): opened by something else than this
    // check, so it does not keep the title from being marked.
    let open_before: HashSet<SourceKind> = open_sources(&links, manga, &languages)
        .filter(|kind| !asked.iter().any(|(asked, ..)| asked == kind))
        .collect();
    // MangaDex knows the exact work and what it is called in Spanish, which AniList often does
    // not: a second for its names saves many searches that would miss. Without them, go on.
    if asked.iter().any(|(kind, _, action)| *kind != SourceKind::MangaDex && *action == Action::Search) {
        if let Some((_, dex, _)) = asked.iter().find(|(kind, ..)| *kind == SourceKind::MangaDex) {
            if let Ok(Ok(names)) = tokio::time::timeout(NAMES_TIMEOUT, dex.names(&wanted)).await {
                wanted.add_names(names);
            }
        }
    }
    let spawn = |tasks: &mut JoinSet<(S, Action, Outcome)>, kind, source: S, action: Action| {
        let (wanted, languages) = (wanted.clone(), languages.clone());
        tasks.spawn(async move {
            let outcome = ask_source(kind, &source, action.clone(), &wanted, &languages).await;
            (source, action, outcome)
        });
    };
    let mut tasks = JoinSet::new();
    for (kind, source, action) in asked {
        spawn(&mut tasks, kind, source, action);
    }
    let mut asked_again = HashSet::new();
    while let Some(answer) = tasks.join_next().await {
        let (source, action, mut outcome) = match answer {
            Ok(answered) => answered,
            Err(e) => {
                checked.errors.push(format!("a source crashed: {e}"));
                continue;
            }
        };
        let Some(added) = with_lock(db, |db| Ok(record(db, manga.id, &action, &mut outcome, now)?))? else {
            // The answer is to a question that no longer stands: ask what stands now, once.
            let kind = outcome.kind;
            let action = with_lock(db, |db| {
                let links = db.manga_source_links(manga.id)?;
                let link = links.iter().find(|l| l.source == kind.id());
                let manga = db.get_manga(manga.id)?;
                Ok(manga.and_then(|m| plan_source(kind, link, &languages, &m, now, research_after)))
            })?;
            match action {
                Some(action) if asked_again.insert(kind) => spawn(&mut tasks, kind, source, action),
                action => {
                    checked.owed |= action.is_some();
                    released(kind, true);
                }
            }
            continue;
        };
        checked.added += added;
        match (&outcome.chapters, &outcome.found) {
            (Ok(_), Some(None)) => checked.absent += 1,
            (Ok(_), _) => checked.answered += 1,
            (Err(e), _) => {
                checked.errors.push(format!("{}: {e}", outcome.kind.id()));
                checked.mangadex_failed |= outcome.kind == SourceKind::MangaDex;
            }
        }
        if let Some(breaker) = breaker.as_deref_mut() {
            breaker.record(outcome.kind, outcome.chapters.is_ok());
        }
        released(outcome.kind, true);
    }
    // A source relinked after this check was done with it has not been asked yet.
    checked.owed |= with_lock(db, |db| {
        let links = db.manga_source_links(manga.id)?;
        let Some(manga) = db.get_manga(manga.id)? else { return Ok(false) };
        let owed = open_sources(&links, &manga, &languages).any(|kind| !open_before.contains(&kind));
        Ok(owed)
    })?;
    Ok(checked)
}

/// Ask the claimed sources about one title and record the outcome for the refresh backoff.
/// `asked`: the user is waiting for it, so the screens hear of every source that answers.
async fn check_chapters(
    app: &AppHandle,
    manga: &Manga,
    claim: Claim,
    breaker: Option<&mut Breaker>,
    asked: bool,
) -> Result<usize, String> {
    let state = app.state::<AppState>();
    let mut manga = manga.clone();
    // An imported or synced title is only a name: without AniList's titles and format most
    // sources would be searched for the wrong thing.
    if has_chapter_source(manga.format.as_deref()) && state.with_db(|db| Ok(db.manga_search_titles(manga.id)?))?.is_none() {
        match complete_details(&state, &manga, asked).await {
            Ok(_) => manga = load_manga(&state, manga.id)?,
            Err(e) => crate::file_log::warn(&format!("[manga] details: {} ({}): {e}", manga.id, manga.title)),
        }
    }
    let now = chrono::Utc::now().timestamp();
    let sources = claim.kinds.iter().map(|kind| (*kind, *kind)).collect();
    let research_after = if asked { RESEARCH_ASKED_SECS } else { RESEARCH_AFTER_SECS };
    let released = |kind, stored| {
        claim.release(kind);
        if asked && stored {
            let _ = app.emit("manga-refreshed", ());
        }
    };
    let checked = ask_sources(&state.db, &manga, sources, breaker, (now, research_after), &released).await?;
    for error in &checked.errors {
        crate::file_log::warn(&format!("[manga] chapters: {} ({}): {error}", manga.id, manga.title));
    }
    if let Some(ok) = checked.mark() {
        state.with_db(|db| Ok(db.mark_manga_checked(manga.id, now, ok)?))?;
    }
    checked.result()
}

/// Check followed manga in the background, so the anime refresh that starts it
/// never waits for them. Emits `manga-refreshed` when done.
pub(crate) fn spawn_manga_refresh(app: AppHandle, force: bool) {
    if REFRESHING.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        refresh_followed_manga(&app, force).await;
        REFRESHING.store(false, Ordering::SeqCst);
        let _ = app.emit("manga-refreshed", ());
        // New chapters reach the screen first; genres can take a request per title.
        spawn_manga_details_fill(app);
    });
}

/// Fill missing genres, formats and titles without making the caller wait.
fn spawn_manga_details_fill(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        fill_missing_details(&app).await;
        // Failures are logged there; the next refresh tries again.
        let _ = fill_facts(&app.state::<AppState>()).await;
        let _ = app.emit("manga-refreshed", ());
    });
}

/// Check every followed manga that is due, one at a time. Failures are only logged.
async fn refresh_followed_manga(app: &AppHandle, force: bool) {
    let state = app.state::<AppState>();
    let followed = match state.with_db(|db| {
        db.reopen_manga_misses(MATCHER_VERSION)?;
        Ok(db.followed_manga()?)
    }) {
        Ok(followed) => followed,
        Err(e) => {
            crate::file_log::error(&format!("[manga] refresh: could not list followed manga: {e}"));
            return;
        }
    };
    let now = chrono::Utc::now().timestamp();
    let mut breaker = Breaker::default();
    for manga in followed {
        if manga.reading_status != "reading" || !has_chapter_source(manga.format.as_deref()) {
            continue;
        }
        if !is_due(manga.last_checked_at, manga.last_fetch_failed_at, now, force) {
            continue;
        }
        // Its failures are already in the log.
        let _ = check_chapters(app, &manga, Claim::take(manga.id, &SourceKind::ALL), Some(&mut breaker), false).await;
    }
}

/// Fill genres, format and search titles of followed manga that lack them, at background
/// priority, then look the newly titled ones up on the sources that match by title.
/// Stops after [`MAX_CONSECUTIVE_FAILURES`] failures in a row. Each title is asked for once.
async fn fill_missing_details(app: &AppHandle) {
    let state = &*app.state::<AppState>();
    if FILLING.swap(true, Ordering::SeqCst) {
        return;
    }
    let titled = fill_details(state).await;
    fill_novel_totals(state).await;
    search_titled(state, &titled).await;
    FILLING.store(false, Ordering::SeqCst);
}

/// Ask AniList for the genres, format, totals and search titles of `manga` and store them.
/// `true` when it had no search titles before. `waiting`: someone is looking at a spinner.
pub(super) async fn complete_details(state: &AppState, manga: &Manga, waiting: bool) -> Result<bool, String> {
    let tags = fetch_manga_tags(manga.anilist_id, waiting).await.map_err(|e| e.to_string())?;
    // A title AniList does not know is marked too, so it is not asked for again.
    let tags = tags.unwrap_or_default();
    let mut titles = tags.titles;
    if titles.is_empty() {
        titles = std::iter::once(manga.title.clone()).chain(manga.title_native.clone()).collect();
    }
    Ok(state.with_db(|db| {
        db.set_manga_details(manga.id, &tags.genres, tags.format.as_deref())?;
        db.mark_manga_details_checked(manga.id)?;
        store_novel_totals(db, manga.id, tags.format.as_deref(), tags.volumes, tags.chapters)?;
        // Storing titles reopens the misses, so only the first time.
        if db.manga_search_titles(manga.id)?.is_some() {
            return Ok(false);
        }
        db.set_manga_search_titles(manga.id, &titles)?;
        Ok(true)
    })?)
}

/// Returns the ids that got their search titles in this pass.
async fn fill_details(state: &AppState) -> Vec<i64> {
    let mut titled = Vec::new();
    let Ok(missing) = state.with_db(|db| Ok(db.followed_manga_missing_details()?)) else {
        return titled;
    };
    let mut failures = 0;
    for manga in missing {
        match complete_details(state, &manga, false).await {
            Ok(first_titles) => {
                failures = 0;
                if first_titles {
                    titled.push(manga.id);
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
    titled
}

/// The first search on the sources that need AniList titles. MangaDex is left out: it
/// has just been checked, and a failure here must not back a title off.
async fn search_titled(state: &AppState, ids: &[i64]) {
    let kinds: Vec<SourceKind> = SourceKind::ALL.into_iter().filter(|k| *k != SourceKind::MangaDex).collect();
    let mut breaker = Breaker::default();
    for &id in ids {
        let Ok(manga) = load_manga(state, id) else {
            continue;
        };
        if !manga.followed || manga.reading_status != "reading" {
            continue;
        }
        let now = chrono::Utc::now().timestamp();
        let claim = Claim::take(id, &kinds);
        let sources = claim.kinds.iter().map(|kind| (*kind, *kind)).collect();
        let released = |kind, _| claim.release(kind);
        let checked =
            ask_sources(&state.db, &manga, sources, Some(&mut breaker), (now, RESEARCH_AFTER_SECS), &released).await;
        let stored = checked.and_then(|checked| {
            for error in &checked.errors {
                crate::file_log::warn(&format!("[manga] chapters: {id} ({}): {error}", manga.title));
            }
            if checked.answered + checked.absent > 0 && !checked.owed {
                state.with_db(|db| Ok(db.mark_manga_checked(id, now, true)?))?;
            }
            Ok(())
        });
        if let Err(e) = stored {
            crate::file_log::warn(&format!("[manga] chapters: {id} ({}): {e}", manga.title));
        }
    }
}

#[tauri::command]
pub async fn manga_follow(
    app: AppHandle,
    state: State<'_, AppState>,
    anilist_id: i64,
    last_read: Option<String>,
    status: Option<String>,
    known: Option<CatalogManga>,
) -> Result<Manga, String> {
    let status = status.unwrap_or_else(|| "reading".into());
    if !READING_STATUSES.contains(&status.as_str()) {
        return Err(format!("invalid reading status '{status}'"));
    }
    let detail = match known.filter(|m| m.id == anilist_id) {
        // Followed from a catalogue card, which already holds the title: several at once would
        // run into AniList's rate limit.
        Some(card) => card,
        // The page it is followed from has just shown (and stored) this same answer.
        None => super::manga_catalog::manga_detail(app.clone(), anilist_id)
            .await?
            .ok_or_else(|| format!("AniList has no manga {anilist_id}"))?
            .manga,
    };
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
    let claim = (status == "reading").then(|| Claim::take(id, &SourceKind::ALL));
    let followed = manga.clone();
    // Following answers at once; the chapters come in behind, source by source. The claim is
    // taken before returning, so the page already says it is searching.
    tauri::async_runtime::spawn(async move {
        if let Some(claim) = claim {
            let _ = check_chapters(&app, &followed, claim, None, true).await;
            let _ = app.emit("manga-refreshed", ());
        }
        spawn_manga_details_fill(app);
    });
    Ok(manga)
}

#[tauri::command]
pub async fn manga_unfollow(app: AppHandle, state: State<'_, AppState>, manga_id: i64) -> Result<(), String> {
    state.with_db(|db| Ok(db.set_manga_followed(manga_id, false)?))?;
    super::reading_downloads::forget_title(&app, manga_id)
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

/// Chapters left to read, for the badge of Pendientes.
#[tauri::command]
pub async fn manga_pending_count(state: State<'_, AppState>) -> Result<i64, String> {
    Ok(manga_pending(state).await?.iter().map(|p| p.unread).sum())
}

#[tauri::command]
pub async fn manga_chapters(state: State<'_, AppState>, manga_id: i64) -> Result<MangaChapters, String> {
    Ok(state.with_db(|db| {
        let mut chapters = db.list_manga_chapters(manga_id)?;
        db.add_downloaded_chapters(manga_id, &mut chapters)?;
        Ok(MangaChapters {
            chapters,
            read: db.read_manga_numbers(manga_id)?,
        })
    })?)
}

#[tauri::command]
pub async fn manga_refresh(app: AppHandle, state: State<'_, AppState>, manga_id: i64) -> Result<usize, String> {
    let manga = load_manga(&state, manga_id)?;
    let claim = Claim::take(manga_id, &SourceKind::ALL);
    if claim.kinds.is_empty() {
        // A check of this title is already running: its answers show as they come.
        return Ok(0);
    }
    let result = check_chapters(&app, &manga, claim, None, true).await;
    // A title still without search titles gets them, and its first search elsewhere.
    spawn_manga_details_fill(app);
    result
}

#[tauri::command]
pub async fn manga_set_read(
    app: AppHandle,
    manga_id: i64,
    number: String,
    read: bool,
) -> Result<Marked, String> {
    let ((before, after, changed), released) = super::reading_downloads::releasing_read(&app, manga_id, |db| {
        let languages = parse_languages(db.get_setting(LANGUAGES_SETTING)?.as_deref());
        let before = db.manga_marks(manga_id)?;
        db.set_manga_read_cascade(manga_id, &number, read)?;
        let changed = db.manga_chapters_changed(&before, &languages)?;
        Ok((before, db.manga_marks(manga_id)?, changed))
    })?;
    Ok(Marked { changed, undo: keep_for_undo(Before::Manga(before), Before::Manga(after), released) })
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
    pages::chapter_page_count(source_kind(&source)?, &page_roots(&app)?, &chapter_id)
        .await
        .map_err(|e| e.to_string())
}

fn source_kind(source: &str) -> Result<SourceKind, String> {
    SourceKind::parse(source).ok_or_else(|| format!("unknown manga source '{source}'"))
}

fn page_roots(app: &AppHandle) -> Result<pages::Roots, String> {
    Ok(pages::Roots::new(&app.path().app_data_dir().map_err(|e| e.to_string())?))
}

/// Path of one cached page image, for the frontend to open through the asset protocol.
#[tauri::command]
pub async fn manga_chapter_page(
    app: AppHandle,
    source: String,
    chapter_id: String,
    index: usize,
) -> Result<String, String> {
    let path = pages::chapter_page(source_kind(&source)?, &page_roots(&app)?, &chapter_id, index)
        .await
        .map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manga::source::PageList;
    use std::sync::Arc;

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

    fn source_chapter(id: &str, number: &str) -> SourceChapter {
        SourceChapter {
            source_chapter_id: id.into(),
            number: number.into(),
            language: "es".into(),
            group_name: Some("Group".into()),
            external_url: Some("https://example.com/c".into()),
            published_at: Some(123),
            pages: 20,
        }
    }

    #[test]
    fn chapter_mapping_keeps_the_source_fields() {
        let c = to_new_chapter(SourceKind::MangaDex, source_chapter("abc", "10.5"));
        assert_eq!(c.source, "mangadex");
        assert_eq!(c.source_chapter_id, "abc");
        assert_eq!(c.number, "10.5");
        assert_eq!(c.language, "es");
        assert_eq!(c.group_name.as_deref(), Some("Group"));
        assert_eq!(c.external_url.as_deref(), Some("https://example.com/c"));
        assert_eq!(c.published_at, Some(123));
    }

    #[test]
    fn only_other_sources_have_their_numbers_respelled() {
        let dex = to_new_chapter(SourceKind::MangaDex, source_chapter("a", "0142"));
        assert_eq!(dex.number, "0142");
        let other = to_new_chapter(SourceKind::Atsumaru, source_chapter("b", "142.0"));
        assert_eq!((other.source.as_str(), other.number.as_str()), ("atsumaru", "142"));
    }

    fn link(source_manga_id: Option<&str>, searched_at: Option<i64>, blocked: bool) -> SourceLink {
        SourceLink {
            source: "atsumaru".into(),
            source_manga_id: source_manga_id.map(str::to_string),
            searched_at,
            blocked,
            last_failed_at: None,
            manual: false,
        }
    }

    fn manga(mangadex_id: Option<&str>) -> Manga {
        let db = Db::open(":memory:").unwrap();
        let id = follow(&db);
        if let Some(dex) = mangadex_id {
            db.set_manga_source_id(id, dex).unwrap();
        }
        db.get_manga(id).unwrap().unwrap()
    }

    fn follow(db: &Db) -> i64 {
        let id = db
            .upsert_manga(&NewManga {
                anilist_id: 1,
                title: "Title".into(),
                title_native: Some("Native".into()),
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap();
        db.set_manga_followed(id, true).unwrap();
        id
    }

    #[test]
    fn a_source_is_fetched_searched_or_left_alone() {
        let en = ["en".to_string()];
        let es = ["es".to_string()];
        let m = manga(None);
        let plan = |kind, link: Option<&SourceLink>, languages: &[String]| {
            plan_source(kind, link, languages, &m, NOW, RESEARCH_AFTER_SECS)
        };
        let atsu = SourceKind::Atsumaru;
        assert_eq!(plan(atsu, None, &en), Some(Action::Search));
        assert_eq!(plan(atsu, None, &es), None, "no chapters in this language");
        let stored = link(Some("x"), Some(NOW), false);
        assert_eq!(plan(atsu, Some(&stored), &en), Some(Action::Fetch("x".into())));
        assert_eq!(plan(atsu, Some(&link(Some("x"), Some(NOW), true)), &en), None);
        let recent = link(None, Some(NOW - 6 * 24 * HOUR), false);
        assert_eq!(plan(atsu, Some(&recent), &en), None);
        assert_eq!(
            plan_source(atsu, Some(&recent), &en, &m, NOW, RESEARCH_ASKED_SECS),
            Some(Action::Search),
            "the user asked for it"
        );
        assert_eq!(plan(atsu, Some(&link(None, Some(NOW - 8 * 24 * HOUR), false)), &en), Some(Action::Search));
        assert_eq!(plan(atsu, Some(&link(None, None, false)), &en), Some(Action::Search), "it only failed");
        let dex = plan_source(SourceKind::MangaDex, None, &en, &manga(Some("d1")), NOW, RESEARCH_AFTER_SECS);
        assert_eq!(dex, Some(Action::Fetch("d1".into())), "MangaDex keeps its entry on the title");
    }

    #[test]
    fn the_wanted_work_has_every_known_title_and_what_its_page_said() {
        let (db, manga) = titled_db();
        let db = db.into_inner().unwrap();
        let w = wanted(&db, &manga).unwrap();
        assert_eq!(w.titles, ["English", "Title", "Native"]);
        assert_eq!((w.anilist_id, w.country, w.year), (1, None, None));
        let detail = r#"{"manga":{"country":"KR","start_year":2018}}"#;
        db.web_cache_put(&[(super::super::manga_catalog::detail_key(1), detail.into())], NOW).unwrap();
        let w = wanted(&db, &manga).unwrap();
        assert_eq!((w.country.as_deref(), w.year), (Some("KR"), Some(2018)));
    }

    #[test]
    fn a_source_is_claimed_once_per_title_until_it_answers() {
        // Ids no other test uses: the claims are global.
        let first = Claim::take(-10, &[SourceKind::MangaDex, SourceKind::Atsumaru]);
        assert_eq!(Claim::take(-10, &SourceKind::ALL).kinds.len(), SourceKind::ALL.len() - 2);
        assert!(!is_asking(-10, SourceKind::Mangapill), "a dropped claim is released");
        assert!(!is_asking(-11, SourceKind::MangaDex));
        first.release(SourceKind::MangaDex);
        assert!(!is_asking(-10, SourceKind::MangaDex) && is_asking(-10, SourceKind::Atsumaru));
        drop(first);
        assert!(!is_asking(-10, SourceKind::Atsumaru));
    }

    #[test]
    fn three_failures_in_a_row_take_a_source_out() {
        let mut breaker = Breaker::default();
        let kind = SourceKind::MangaOni;
        for ok in [false, false, true, false, false] {
            breaker.record(kind, ok);
        }
        assert!(!breaker.is_down(kind));
        breaker.record(kind, false);
        assert!(breaker.is_down(kind));
        assert!(!breaker.is_down(SourceKind::MangaDex));
    }

    /// `found`: what a search answers. `numbers`: its chapters, or `None` when the request fails.
    #[derive(Clone)]
    struct Fake {
        kind: SourceKind,
        found: Result<Option<&'static str>, ()>,
        numbers: Option<Vec<&'static str>>,
        asked: Arc<AtomicBool>,
        /// Never answers.
        hangs: bool,
        /// The chapters of a stored entry answer 404.
        gone: bool,
        /// What the user does while a request is out.
        during: Option<Arc<dyn Fn() + Send + Sync>>,
    }

    impl Fake {
        fn meanwhile(&self) {
            self.asked.store(true, Ordering::SeqCst);
            if let Some(during) = &self.during {
                during();
            }
        }
    }

    impl MangaSource for Fake {
        fn id(&self) -> &'static str {
            self.kind.id()
        }

        fn language(&self) -> Option<&'static str> {
            self.kind.language()
        }

        fn validate_id(&self, id: &str) -> anyhow::Result<()> {
            self.kind.validate_id(id)
        }

        async fn find(&self, _: &Wanted) -> anyhow::Result<Option<SourceManga>> {
            self.meanwhile();
            if self.hangs {
                std::future::pending::<()>().await;
            }
            match self.found {
                Ok(id) => Ok(id.map(|id| SourceManga { source_manga_id: id.into(), title: "T".into() })),
                Err(()) => Err(anyhow::anyhow!("search down")),
            }
        }

        async fn candidates(&self, _: &str) -> anyhow::Result<Vec<crate::manga::source::Candidate>> {
            Ok(Vec::new())
        }

        async fn chapters(&self, _: &str, _: &[String]) -> anyhow::Result<Vec<SourceChapter>> {
            self.meanwhile();
            if self.gone {
                return Err(anyhow::Error::new(crate::manga::source::NotFound("Fake HTTP 404".into())));
            }
            let numbers = self.numbers.as_ref().ok_or_else(|| anyhow::anyhow!("chapters down"))?;
            Ok(numbers.iter().map(|n| source_chapter(&format!("{}-{n}", self.id()), n)).collect())
        }

        async fn pages(&self, _: &str) -> anyhow::Result<PageList> {
            unimplemented!()
        }
    }

    /// Every source answers "not here" unless `set` changes it.
    fn fakes(set: impl Fn(&mut Fake)) -> [Fake; SourceKind::ALL.len()] {
        SourceKind::ALL.map(|kind| {
            let mut fake = Fake {
                kind,
                found: Ok(None),
                numbers: Some(vec![]),
                asked: Arc::default(),
                hangs: false,
                gone: false,
                during: None,
            };
            set(&mut fake);
            fake
        })
    }

    fn titled_db() -> (Mutex<Db>, Manga) {
        let db = Db::open(":memory:").unwrap();
        let id = follow(&db);
        db.set_manga_search_titles(id, &["English".to_string()]).unwrap();
        let manga = db.get_manga(id).unwrap().unwrap();
        (Mutex::new(db), manga)
    }

    fn run(db: &Mutex<Db>, manga: &Manga, sources: &[Fake; SourceKind::ALL.len()], breaker: Option<&mut Breaker>) -> Checked {
        let sources = sources.iter().map(|s| (s.kind, s.clone())).collect();
        let times = (NOW, RESEARCH_AFTER_SECS);
        tauri::async_runtime::block_on(ask_sources(db, manga, sources, breaker, times, &|_, _| {})).unwrap()
    }

    /// `action` on the title, made while a request is out: the first `times` requests only.
    fn while_asked(
        db: &Arc<Mutex<Db>>,
        times: usize,
        action: impl Fn(&Db) + Send + Sync + 'static,
    ) -> (Arc<dyn Fn() + Send + Sync>, Arc<std::sync::atomic::AtomicUsize>) {
        let (db, requests) = (db.clone(), Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        let seen = requests.clone();
        let during = move || {
            if seen.fetch_add(1, Ordering::SeqCst) < times {
                action(&db.lock().unwrap());
            }
        };
        (Arc::new(during), requests)
    }

    fn atsumaru_meanwhile(during: &Arc<dyn Fn() + Send + Sync>) -> [Fake; SourceKind::ALL.len()] {
        fakes(|f| {
            if f.kind == SourceKind::Atsumaru {
                (f.found, f.numbers, f.during) = (Ok(Some("a")), Some(vec!["1"]), Some(during.clone()));
            }
        })
    }

    #[test]
    fn a_title_picked_while_the_source_was_asked_is_read_in_the_same_check() {
        let (db, manga) = titled_db();
        let db = Arc::new(db);
        let id = manga.id;
        let (pick, requests) = while_asked(&db, 1, move |db| {
            assert!(db.set_manual_source_match(id, "atsumaru", "b", NOW).unwrap());
        });
        let checked = run(&db, &manga, &atsumaru_meanwhile(&pick), None);

        assert_eq!(atsumaru_entry(&db, id).as_deref(), Some("b"));
        assert_eq!(chapter_ids(&db, id), ["atsumaru-1"]);
        assert_eq!(requests.load(Ordering::SeqCst), 3, "the search and its chapters, then the pick's");
        assert_eq!((checked.answered, checked.absent), (1, SourceKind::ALL.len() - 1));
        assert_eq!(checked.mark(), Some(true));
    }

    #[test]
    fn a_source_relinked_while_its_entry_was_read_is_searched_again() {
        let (db, manga) = titled_db();
        let db = Arc::new(db);
        let id = manga.id;
        run(&db, &manga, &only_atsumaru(Some(vec!["1"])), None);
        let (relink, requests) = while_asked(&db, 1, move |db| {
            db.set_manga_source_blocked(id, "atsumaru", true).unwrap();
            db.set_manga_source_blocked(id, "atsumaru", false).unwrap();
        });
        let checked = run(&db, &manga, &atsumaru_meanwhile(&relink), None);

        assert_eq!(atsumaru_entry(&db, id).as_deref(), Some("a"));
        assert_eq!(chapter_ids(&db, id), ["atsumaru-1"]);
        assert_eq!(requests.load(Ordering::SeqCst), 3, "chapters, then search and chapters");
        assert_eq!(checked.answered, 1);
    }

    #[test]
    fn a_source_changed_again_is_left_for_the_next_check() {
        let (db, manga) = titled_db();
        let db = Arc::new(db);
        let id = manga.id;
        let picks = std::sync::atomic::AtomicUsize::new(0);
        let (pick, requests) = while_asked(&db, usize::MAX, move |db| {
            let entry = format!("b{}", picks.fetch_add(1, Ordering::SeqCst));
            db.set_manual_source_match(id, "atsumaru", &entry, NOW).unwrap();
        });
        let checked = run(&db, &manga, &atsumaru_meanwhile(&pick), None);

        assert_eq!(requests.load(Ordering::SeqCst), 3, "one more round and no other");
        assert_eq!((checked.answered, checked.absent), (0, SourceKind::ALL.len() - 1));
        assert_eq!(checked.mark(), None);
    }

    #[test]
    fn a_source_unlinked_while_it_was_asked_does_not_count() {
        let (db, manga) = titled_db();
        let db = Arc::new(db);
        let id = manga.id;
        let (unlink, requests) = while_asked(&db, 1, move |db| {
            db.set_manga_source_blocked(id, "atsumaru", true).unwrap();
        });
        let checked = run(&db, &manga, &atsumaru_meanwhile(&unlink), None);

        assert_eq!(requests.load(Ordering::SeqCst), 2, "not asked again");
        assert_eq!((checked.answered, checked.absent), (0, SourceKind::ALL.len() - 1));
    }

    #[test]
    fn a_check_does_not_mark_over_a_source_relinked_while_it_ran() {
        let (db, manga) = titled_db();
        let db = Arc::new(db);
        let id = manga.id;
        db.lock().unwrap().set_manga_source_blocked(id, "mangapill", true).unwrap();
        let (relink, _) = while_asked(&db, 1, move |db| {
            db.set_manga_source_blocked(id, "mangapill", false).unwrap();
        });
        let checked = run(&db, &manga, &atsumaru_meanwhile(&relink), None);

        assert_eq!(checked.mark(), None);
    }

    /// A miss that a better matcher or new titles opened again: nothing was relinked.
    fn reopen_miss(db: &Mutex<Db>, manga_id: i64, source: &str) {
        let db = db.lock().unwrap();
        db.save_manga_source_match(manga_id, source, None, NOW).unwrap();
        db.set_manga_search_titles(manga_id, &["English".to_string()]).unwrap();
    }

    #[test]
    fn a_reopened_miss_of_a_source_that_is_down_does_not_keep_the_title_unmarked() {
        let (db, manga) = titled_db();
        reopen_miss(&db, manga.id, "atsumaru");
        let mut breaker = Breaker::default();
        for _ in 0..3 {
            breaker.record(SourceKind::Atsumaru, false);
        }
        let checked = run(&db, &manga, &fakes(|_| {}), Some(&mut breaker));

        assert_eq!(checked.mark(), Some(true));
    }

    #[test]
    fn a_reopened_miss_of_a_source_left_out_does_not_keep_the_title_unmarked() {
        let (db, manga) = titled_db();
        reopen_miss(&db, manga.id, "mangadex");
        let sources = fakes(|_| {}).into_iter().filter(|s| s.kind != SourceKind::MangaDex);
        let sources = sources.map(|s| (s.kind, s)).collect();
        let times = (NOW, RESEARCH_AFTER_SECS);
        let checked =
            tauri::async_runtime::block_on(ask_sources(&db, &manga, sources, None, times, &|_, _| {})).unwrap();

        assert_eq!(checked.mark(), Some(true));
    }

    #[test]
    fn one_failing_source_does_not_fail_the_title() {
        let (db, manga) = titled_db();
        let sources = fakes(|f| match f.kind {
            SourceKind::MangaDex => (f.found, f.numbers) = (Ok(Some("d")), Some(vec!["1", "2"])),
            SourceKind::Atsumaru => (f.found, f.numbers) = (Ok(Some("a")), Some(vec!["2.0", "3"])),
            SourceKind::MangaTaro => f.found = Err(()),
            SourceKind::MangaOni => (f.found, f.numbers) = (Ok(Some("o")), None),
            _ => {}
        });
        let checked = run(&db, &manga, &sources, None);

        assert_eq!(checked.verdict(), Some(true));
        assert_eq!(checked.result(), Ok(3), "chapter 2 from two sources is one number");
        let db = db.lock().unwrap();
        assert_eq!(db.get_manga(manga.id).unwrap().unwrap().mangadex_id.as_deref(), Some("d"));
        let links = db.manga_source_links(manga.id).unwrap();
        let link = |s: &str| links.iter().find(|l| l.source == s).unwrap();
        assert_eq!(link("atsumaru").source_manga_id.as_deref(), Some("a"));
        assert_eq!(link("atsumaru").last_failed_at, None);
        assert_eq!(link("mangataro").last_failed_at, Some(NOW));
        assert_eq!(link("mangataro").searched_at, None, "a failure is not a miss");
        assert_eq!(link("mangaoni").source_manga_id.as_deref(), Some("o"), "the match is kept");
        assert_eq!(link("mangaoni").last_failed_at, Some(NOW));
        assert_eq!(link("manhwaweb").searched_at, Some(NOW));
    }

    #[test]
    fn a_stored_entry_that_answers_404_is_searched_again() {
        let (db, manga) = titled_db();
        run(&db, &manga, &only_atsumaru(Some(vec!["1"])), None);
        let link = |db: &Mutex<Db>| {
            db.lock().unwrap().manga_source_links(manga.id).unwrap().into_iter().find(|l| l.source == "atsumaru").unwrap()
        };
        assert_eq!(link(&db).source_manga_id.as_deref(), Some("a"));

        let gone = fakes(|f| f.gone = f.kind == SourceKind::Atsumaru);
        let checked = run(&db, &manga, &gone, None);
        assert!(checked.errors.iter().any(|e| e.starts_with("atsumaru:")));
        let first = link(&db);
        assert_eq!((first.source_manga_id.as_deref(), first.last_failed_at), (Some("a"), Some(NOW)), "one 404 is a failure");
        assert_eq!(db.lock().unwrap().list_manga_chapters(manga.id).unwrap().len(), 1);

        run(&db, &manga, &gone, None);
        let after = link(&db);
        assert_eq!((after.source_manga_id, after.searched_at, after.last_failed_at), (None, None, Some(NOW)));
        assert!(db.lock().unwrap().list_manga_chapters(manga.id).unwrap().is_empty(), "its chapters go");

        // It is looked up again, and a new entry replaces the dead one.
        let again = fakes(|f| {
            if f.kind == SourceKind::Atsumaru {
                (f.found, f.numbers) = (Ok(Some("b")), Some(vec!["1"]));
            }
        });
        run(&db, &manga, &again, None);
        assert_eq!(link(&db).source_manga_id.as_deref(), Some("b"));
    }

    #[test]
    fn a_hand_picked_entry_is_never_forgotten() {
        let (db, manga) = titled_db();
        assert!(db.lock().unwrap().set_manual_source_match(manga.id, "atsumaru", "a", NOW).unwrap());
        let gone = fakes(|f| f.gone = f.kind == SourceKind::Atsumaru);
        for _ in 0..3 {
            let checked = run(&db, &manga, &gone, None);
            assert!(checked.errors.iter().any(|e| e.starts_with("atsumaru:")), "reported as a failure");
        }
        let links = db.lock().unwrap().manga_source_links(manga.id).unwrap();
        let link = links.iter().find(|l| l.source == "atsumaru").unwrap();
        assert_eq!((link.source_manga_id.as_deref(), link.manual, link.last_failed_at), (Some("a"), true, Some(NOW)));
    }

    #[test]
    fn a_network_failure_keeps_the_stored_entry() {
        let (db, manga) = titled_db();
        run(&db, &manga, &only_atsumaru(Some(vec!["1"])), None);
        run(&db, &manga, &only_atsumaru(None), None);
        let links = db.lock().unwrap().manga_source_links(manga.id).unwrap();
        let link = links.iter().find(|l| l.source == "atsumaru").unwrap();
        assert_eq!(link.source_manga_id.as_deref(), Some("a"));
    }

    #[test]
    fn a_title_fails_only_when_every_asked_source_failed() {
        let (db, manga) = titled_db();
        let checked = run(&db, &manga, &fakes(|f| f.found = Err(())), None);
        assert_eq!(checked.verdict(), Some(false));
        assert!(checked.result().unwrap_err().contains("mangadex: search down"));
    }

    #[test]
    fn a_source_that_is_down_is_not_asked_and_the_title_is_not_marked() {
        let (db, manga) = titled_db();
        let mut breaker = Breaker::default();
        for kind in SourceKind::ALL {
            for _ in 0..3 {
                breaker.record(kind, false);
            }
        }
        let sources = fakes(|_| {});
        let checked = run(&db, &manga, &sources, Some(&mut breaker));
        assert_eq!(checked.verdict(), None);
        assert!(sources.iter().all(|s| !s.asked.load(Ordering::SeqCst)));
    }

    #[test]
    fn nothing_to_ask_counts_as_checked() {
        let (db, manga) = titled_db();
        run(&db, &manga, &fakes(|_| {}), None);
        let again = fakes(|_| {});
        let checked = run(&db, &manga, &again, None);
        assert_eq!(checked.verdict(), Some(true));
        assert!(again.iter().all(|s| !s.asked.load(Ordering::SeqCst)), "misses wait seven days");
    }

    #[test]
    fn a_source_unlinked_while_it_was_being_asked_stores_nothing() {
        let (db, manga) = titled_db();
        // The plan is made, then the user unlinks before the answer is stored.
        let mut outcome = Outcome {
            kind: SourceKind::Atsumaru,
            found: Some(Some("a".into())),
            chapters: Ok(vec![source_chapter("x", "1")]),
            gone: false,
        };
        db.lock().unwrap().set_manga_source_blocked(manga.id, "atsumaru", true).unwrap();
        record(&db.lock().unwrap(), manga.id, &Action::Search, &mut outcome, NOW).unwrap();
        let db = db.lock().unwrap();
        assert!(db.list_manga_chapters(manga.id).unwrap().is_empty());
        assert_eq!(db.manga_source_links(manga.id).unwrap()[0].source_manga_id, None);
    }

    fn answer(kind: SourceKind, found: Option<&str>, chapters: Result<Vec<SourceChapter>, String>) -> Outcome {
        Outcome { kind, found: found.map(|id| Some(id.into())), chapters, gone: false }
    }

    #[test]
    fn a_late_answer_does_not_replace_a_title_picked_by_hand() {
        let late = [
            (Action::Search, answer(SourceKind::Atsumaru, Some("a"), Ok(vec![source_chapter("x", "1")]))),
            (Action::Search, Outcome { found: Some(None), ..answer(SourceKind::Atsumaru, None, Ok(Vec::new())) }),
            (Action::Search, answer(SourceKind::Atsumaru, None, Err("search down".into()))),
            (Action::Fetch("a".into()), answer(SourceKind::Atsumaru, None, Ok(vec![source_chapter("x", "1")]))),
        ];
        for (asked, mut outcome) in late {
            let (db, manga) = titled_db();
            let db = db.lock().unwrap();
            assert!(db.set_manual_source_match(manga.id, "atsumaru", "b", NOW).unwrap());
            record(&db, manga.id, &asked, &mut outcome, NOW).unwrap();
            let link = db.manga_source_links(manga.id).unwrap().into_iter().find(|l| l.source == "atsumaru").unwrap();
            assert_eq!((link.source_manga_id.as_deref(), link.manual, link.last_failed_at), (Some("b"), true, None));
            assert!(db.list_manga_chapters(manga.id).unwrap().is_empty(), "{asked:?}");
        }
    }

    #[test]
    fn a_mangadex_entry_kept_only_on_the_title_still_gets_its_chapters() {
        let (db, manga) = titled_db();
        let db = db.lock().unwrap();
        db.set_manga_source_id(manga.id, "d").unwrap();
        let mut outcome = answer(SourceKind::MangaDex, None, Ok(vec![source_chapter("x", "1")]));
        record(&db, manga.id, &Action::Fetch("d".into()), &mut outcome, NOW).unwrap();
        assert_eq!(db.list_manga_chapters(manga.id).unwrap().len(), 1);
    }

    /// Atsumaru has the title as entry "a" with these chapters; nobody else does.
    fn only_atsumaru(numbers: Option<Vec<&'static str>>) -> [Fake; SourceKind::ALL.len()] {
        fakes(|f| {
            if f.kind == SourceKind::Atsumaru {
                (f.found, f.numbers) = (Ok(Some("a")), numbers.clone());
            }
        })
    }

    fn second_title(db: &Mutex<Db>) -> Manga {
        let db = db.lock().unwrap();
        let id = db
            .upsert_manga(&NewManga {
                anilist_id: 2,
                title: "Other".into(),
                title_native: None,
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap();
        db.set_manga_followed(id, true).unwrap();
        db.set_manga_search_titles(id, &["English".to_string()]).unwrap();
        db.get_manga(id).unwrap().unwrap()
    }

    fn atsumaru_entry(db: &Mutex<Db>, manga_id: i64) -> Option<String> {
        let links = db.lock().unwrap().manga_source_links(manga_id).unwrap();
        links.into_iter().find(|l| l.source == "atsumaru").and_then(|l| l.source_manga_id)
    }

    fn chapter_ids(db: &Mutex<Db>, manga_id: i64) -> Vec<String> {
        let chapters = db.lock().unwrap().list_manga_chapters(manga_id).unwrap();
        chapters.into_iter().map(|c| c.source_chapter_id).collect()
    }

    #[test]
    fn an_entry_held_by_a_followed_title_is_not_found_for_another() {
        let (db, first) = titled_db();
        run(&db, &first, &only_atsumaru(Some(vec!["1"])), None);
        let second = second_title(&db);

        let checked = run(&db, &second, &only_atsumaru(Some(vec!["1"])), None);

        assert_eq!(checked.added, 0);
        assert_eq!(atsumaru_entry(&db, second.id), None);
        assert!(chapter_ids(&db, second.id).is_empty());
        assert_eq!(atsumaru_entry(&db, first.id).as_deref(), Some("a"));
        assert_eq!(chapter_ids(&db, first.id), ["atsumaru-1"]);
    }

    #[test]
    fn an_entry_held_by_an_unfollowed_title_moves_to_the_new_one() {
        let (db, first) = titled_db();
        run(&db, &first, &only_atsumaru(Some(vec!["1"])), None);
        db.lock().unwrap().set_manga_followed(first.id, false).unwrap();
        let second = second_title(&db);

        let checked = run(&db, &second, &only_atsumaru(Some(vec!["1"])), None);

        assert_eq!(checked.added, 1);
        assert_eq!(chapter_ids(&db, second.id), ["atsumaru-1"]);
        assert_eq!(atsumaru_entry(&db, first.id), None, "it is searched again if followed again");
    }

    #[test]
    fn a_one_shot_does_not_take_a_series_from_a_title_matched_source() {
        let (db, manga) = titled_db();
        db.lock().unwrap().set_manga_details(manga.id, &[], Some("ONE_SHOT")).unwrap();
        let manga = db.lock().unwrap().get_manga(manga.id).unwrap().unwrap();

        let checked = run(&db, &manga, &only_atsumaru(Some(vec!["1", "2"])), None);

        assert_eq!(checked.added, 0);
        assert_eq!(atsumaru_entry(&db, manga.id), None);
        assert!(chapter_ids(&db, manga.id).is_empty());
    }

    #[test]
    fn a_one_shot_takes_a_single_chapter_entry() {
        let (db, manga) = titled_db();
        db.lock().unwrap().set_manga_details(manga.id, &[], Some("ONE_SHOT")).unwrap();
        let manga = db.lock().unwrap().get_manga(manga.id).unwrap().unwrap();

        assert_eq!(run(&db, &manga, &only_atsumaru(Some(vec!["1"])), None).added, 1);
        assert_eq!(atsumaru_entry(&db, manga.id).as_deref(), Some("a"));
    }

    #[test]
    fn rows_a_source_no_longer_lists_are_removed_but_never_on_an_empty_or_failed_fetch() {
        let (db, manga) = titled_db();
        run(&db, &manga, &only_atsumaru(Some(vec!["1", "2"])), None);
        db.lock().unwrap().set_manga_read_cascade(manga.id, "2", true).unwrap();
        let manga = db.lock().unwrap().get_manga(manga.id).unwrap().unwrap();

        run(&db, &manga, &only_atsumaru(None), None);
        run(&db, &manga, &only_atsumaru(Some(vec![])), None);
        assert_eq!(chapter_ids(&db, manga.id), ["atsumaru-1", "atsumaru-2"]);

        run(&db, &manga, &only_atsumaru(Some(vec!["1"])), None);
        assert_eq!(chapter_ids(&db, manga.id), ["atsumaru-1"]);
        assert_eq!(db.lock().unwrap().read_manga_numbers(manga.id).unwrap(), ["1", "2"]);
    }

    #[test]
    fn a_source_that_never_answers_counts_as_failed() {
        let (db, manga) = titled_db();
        let sources = fakes(|f| match f.kind {
            SourceKind::MangaDex => (f.found, f.numbers) = (Ok(Some("d")), Some(vec!["1"])),
            SourceKind::Atsumaru => f.hangs = true,
            _ => {}
        });
        let mut breaker = Breaker::default();

        let checked = run(&db, &manga, &sources, Some(&mut breaker));

        assert_eq!(checked.result(), Ok(1));
        assert!(checked.errors[0].starts_with("atsumaru: "), "{:?}", checked.errors);
        let links = db.lock().unwrap().manga_source_links(manga.id).unwrap();
        assert_eq!(links.iter().find(|l| l.source == "atsumaru").unwrap().last_failed_at, Some(NOW));
    }

    #[test]
    fn mangadex_failing_while_the_others_lack_the_title_is_a_failure() {
        let (db, manga) = titled_db();
        let sources = fakes(|f| {
            if f.kind == SourceKind::MangaDex {
                f.found = Err(());
            }
        });
        let checked = run(&db, &manga, &sources, None);
        assert_eq!(checked.verdict(), Some(false));
        assert!(checked.result().is_err());
    }
}
