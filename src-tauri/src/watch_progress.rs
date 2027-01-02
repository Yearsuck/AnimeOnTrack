//! How far each episode opened in a viewer window has been watched.
//!
//! The page has no way to call the app (Tauri's IPC is not exposed to scraped sites), so
//! `watch_progress.js` leaves the position in the window's own page and the app reads it now and
//! then. A page can answer whatever it likes, an address and two numbers: at worst a video resumes
//! somewhere else or the app asks "did you finish it?". Nothing is ever marked as seen from it.
//!
//! Kept in `<app data>/watch_progress.json`, by address, for this computer only.

#![cfg_attr(mobile, allow(dead_code))]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};

use crate::skip_times::{Segment, SkipMode};

const READ_EVERY: Duration = Duration::from_secs(8);
/// Until the video shows up: the opening is often in its first seconds.
const FIRST_READS_EVERY: Duration = Duration::from_millis(1500);
const MAX_ENTRIES: usize = 300;
/// Shares of the video: less than the first is not started, from the second on only credits are left.
const STARTED_SECONDS: f64 = 60.0;
const FINISHED: f64 = 0.92;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Position {
    /// Seconds watched and length of the video.
    pub t: f64,
    pub d: f64,
    /// Unix time of the last change.
    pub at: i64,
}

impl Position {
    /// `credits`: where the closing credits start, when known.
    fn is_finished(&self, credits: Option<f64>) -> bool {
        self.t >= credits.unwrap_or(self.d * FINISHED)
    }
}

/// `None` until the file is read.
static POSITIONS: Mutex<Option<HashMap<String, Position>>> = Mutex::new(None);

fn file_in(data_dir: &Path) -> PathBuf {
    data_dir.join("watch_progress.json")
}

fn with_positions<T>(data_dir: &Path, f: impl FnOnce(&mut HashMap<String, Position>) -> T) -> T {
    let mut guard = POSITIONS.lock().unwrap_or_else(|e| e.into_inner());
    let positions = guard.get_or_insert_with(|| {
        std::fs::read(file_in(data_dir))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    });
    f(positions)
}

fn write(data_dir: &Path, positions: &HashMap<String, Position>) -> anyhow::Result<()> {
    let path = file_in(data_dir);
    let partial = path.with_extension("partial");
    std::fs::write(&partial, serde_json::to_vec(positions)?)?;
    std::fs::rename(&partial, &path)?;
    Ok(())
}

/// The page address without its fragment, as the script reports it.
fn key_of(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

/// Whether two addresses are one page of one site, whatever mirror serves it.
fn same_page(a: &str, b: &str) -> bool {
    let page = |u: &str| {
        let u = url::Url::parse(u).ok()?;
        Some((u.path().trim_end_matches('/').to_string(), u.query().map(str::to_string)))
    };
    page(a).is_some_and(|p| page(b) == Some(p))
}

/// Whether the address a page reports is the one its window really shows. Without this a page
/// could name an episode of any site, and answer "watched" for it. (One of its own it still can,
/// with `pushState`, which is how some sites change episode.)
fn is_shown_by(reported: &str, window: &str) -> bool {
    let origin = |u: &str| url::Url::parse(u).ok().map(|u| u.origin().ascii_serialization());
    same_page(reported, window) && origin(reported) == origin(window)
}

impl Position {
    /// A finished (or restarted) address keeps a mark at 0: forgetting it would bring back an
    /// older minute of the same episode on another site.
    pub fn is_over(&self) -> bool {
        self.t == 0.0
    }
}

/// Notes a position: a finished episode starts from the beginning next time.
fn note(positions: &mut HashMap<String, Position>, url: &str, position: Position, finished: bool) {
    if finished {
        positions.insert(url.to_string(), Position { t: 0.0, ..position });
    } else if position.t >= STARTED_SECONDS {
        positions.insert(url.to_string(), position);
    }
    // Counted apart: finished episodes must not push out the ones left halfway.
    for over in [false, true] {
        while positions.values().filter(|p| p.is_over() == over).count() > MAX_ENTRIES {
            let oldest = positions.iter().filter(|(_, p)| p.is_over() == over).min_by_key(|(_, p)| p.at);
            let Some(oldest) = oldest.map(|(url, _)| url.clone()) else { break };
            positions.remove(&oldest);
        }
    }
}

/// Last watched first, the finished ones too (`is_over`): they stand for older minutes elsewhere.
pub fn recent(data_dir: &Path, limit: usize) -> Vec<(String, Position)> {
    let mut all: Vec<_> = with_positions(data_dir, |p| p.iter().map(|(u, p)| (u.clone(), p.clone())).collect());
    all.sort_by_key(|(_, p): &(String, Position)| std::cmp::Reverse(p.at));
    all.truncate(limit);
    all
}

/// The script for a window that opens `url`, with where that episode was left. `same_episode` are
/// its addresses on other sites: the last one watched counts (the script only resumes
/// a video that lasts the same). `play`: start by itself, the next episode of the one just watched.
pub fn script_for(data_dir: &Path, url: &str, same_episode: &[String], play: bool) -> String {
    let url = key_of(url);
    let saved = saved(data_dir, url, same_episode).map(|p| serde_json::json!({ "url": url, "t": p.t, "d": p.d }));
    let saved = saved.unwrap_or(serde_json::Value::Null).to_string();
    include_str!("watch_progress.js").replace("__PLAY__", &play.to_string()).replace("__SAVED__", &saved)
}

/// Where the episode was left, on whatever of its addresses it was watched last.
pub fn saved(data_dir: &Path, url: &str, same_episode: &[String]) -> Option<Position> {
    with_positions(data_dir, |p| {
        let all = same_episode.iter().map(String::as_str).chain([url]).filter_map(|u| p.get(key_of(u)));
        all.max_by_key(|p| p.at).filter(|p| !p.is_over()).cloned()
    })
}

/// Keeps where a downloaded episode is, under the address of its page.
pub fn store(data_dir: &Path, url: &str, seconds: f64, duration: f64, finished: bool) -> anyhow::Result<()> {
    let position = Position { t: seconds, d: duration, at: chrono::Utc::now().timestamp() };
    // The player resumes before it plays, so being near the start means someone went back to it.
    let from_the_start = position.t < STARTED_SECONDS;
    with_positions(data_dir, |positions| {
        // A look at the start of a copy never watched says nothing of the minute left elsewhere.
        if from_the_start && !finished && !positions.contains_key(key_of(url)) {
            return Ok(());
        }
        note(positions, key_of(url), position, finished || from_the_start);
        write(data_dir, positions)
    })
}

const READ_SCRIPT: &str =
    "(function(){var p=window.__aotProgress,r=p&&p.read&&p.read();return r?JSON.stringify(r):''})()";

/// What the page answered to `READ_SCRIPT` (the engine wraps the text in JSON once more).
fn parse_answer(answer: &str, now: i64) -> Option<(String, Position, Option<Choice>)> {
    #[derive(Deserialize)]
    struct Answer {
        url: String,
        t: f64,
        d: f64,
        #[serde(default)]
        choice: Option<String>,
    }
    let text: String = serde_json::from_str(answer).ok()?;
    let Answer { url, t, d, choice } = serde_json::from_str(&text).ok()?;
    let sane = (0.0..=86_400.0).contains(&t) && (300.0..=86_400.0).contains(&d) && t <= d + 1.0;
    let web = url.starts_with("https://") || url.starts_with("http://");
    (sane && web && url.len() < 2000).then(|| {
        let choice = choice.as_deref().and_then(Choice::parse);
        (key_of(&url).to_string(), Position { t, d, at: now }, choice)
    })
}

/// What the viewer answered over the video at the end of the episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Choice {
    Next,
    Seen,
    No,
}

impl Choice {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "next" => Some(Self::Next),
            "seen" => Some(Self::Seen),
            "no" => Some(Self::No),
            _ => None,
        }
    }
}

/// The same question is in the main window: it does what was answered here, as if it were there.
#[derive(Debug, Clone, Serialize)]
struct EndAnswer {
    episode: FinishedEpisode,
    choice: Choice,
}

/// The question at the end of the episode a window shows.
#[derive(Default)]
struct EndCard {
    url: String,
    /// Followed and not seen yet; anything else gets no question.
    episode: Option<FinishedEpisode>,
    mode: SkipMode,
    asked: bool,
    answered: bool,
}

impl EndCard {
    fn for_episode(app: &tauri::AppHandle, url: &str, window: &str) -> Self {
        let state = app.state::<crate::commands::AppState>();
        let found = state.with_db(|db| Ok((db.finished_episode(url)?, db.get_player_next()?)));
        let (mut episode, mode) = found.unwrap_or_default();
        if let Some(episode) = &mut episode {
            episode.window = window.to_string();
        }
        Self { url: url.to_string(), episode, mode, asked: false, answered: false }
    }
}

/// The end of an episode, for the question at its end.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FinishedEpisode {
    pub series_id: i64,
    pub number: String,
    pub title: String,
    pub cover_url: Option<String>,
    pub next_number: Option<String>,
    pub next_url: Option<String>,
    pub next_episode_id: Option<i64>,
    /// The next one is on disk: it opens in the player of the app.
    pub next_downloaded: bool,
    /// The window it was watched in, closed when the next one opens.
    pub window: String,
}

/// An episode as the player of the downloaded ones needs it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WatchedEpisode {
    #[serde(flatten)]
    pub episode: FinishedEpisode,
    pub url: String,
    /// Followed and not seen yet: there is something to ask at its end.
    pub asks: bool,
}

/// Without an answer by then the lookup was lost.
const NO_ANSWER: Duration = Duration::from_secs(60);
/// Waits after each failure: the first ones short, for an opening in the first minutes.
const RETRY_AFTER: [Duration; 4] =
    [Duration::from_secs(2), Duration::from_secs(8), Duration::from_secs(30), Duration::from_secs(120)];

type Found = Option<(Vec<Segment>, SkipMode)>;

#[derive(Debug, Clone, Default)]
enum Answer {
    #[default]
    Waiting,
    Failed(std::time::Instant),
    Found(Vec<Segment>, SkipMode),
}

/// Whether to ask again a question asked at `asked_at` that has failed `failures` times before.
fn asks_again(answer: &Answer, asked_at: std::time::Instant, failures: usize, now: std::time::Instant) -> bool {
    let Some(wait) = RETRY_AFTER.get(failures) else { return false };
    match answer {
        Answer::Found(..) => false,
        Answer::Failed(at) => now >= *at + *wait,
        Answer::Waiting => now >= asked_at + NO_ANSWER,
    }
}

/// One question to AniSkip, asked apart: the position does not wait for it.
#[derive(Default)]
struct Lookup {
    /// Address of the episode and length of the video asked for.
    asked: Option<(String, i64)>,
    asked_at: Option<std::time::Instant>,
    failures: usize,
    answer: Arc<Mutex<Answer>>,
}

impl Lookup {
    fn ask(&mut self, app: &tauri::AppHandle, url: &str, length: i64) {
        let now = std::time::Instant::now();
        let same = self.asked.as_ref().is_some_and(|(u, l)| u == url && *l == length);
        let failures = match self.asked_at {
            Some(at) if same && asks_again(&self.answer(), at, self.failures, now) => self.failures + 1,
            Some(_) if same => return,
            _ => 0,
        };
        // A new cell: an answer on its way is for the episode before.
        *self = Self { asked: Some((url.to_string(), length)), asked_at: Some(now), failures, answer: Arc::default() };
        let (app, url, cell) = (app.clone(), url.to_string(), self.answer.clone());
        tauri::async_runtime::spawn(async move {
            let answer = match crate::commands::skip_segments(&app, &url, length).await {
                Ok((segments, mode)) => Answer::Found(segments, mode),
                Err(e) => {
                    crate::file_log::info(&format!("[skip times] {e}"));
                    Answer::Failed(std::time::Instant::now())
                }
            };
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = answer;
        });
    }

    fn answer(&self) -> Answer {
        self.answer.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn found(&self) -> Found {
        match self.answer() {
            Answer::Found(segments, mode) => Some((segments, mode)),
            _ => None,
        }
    }

    /// It has failed at least once: what there is has to do meanwhile.
    fn failed(&self) -> bool {
        self.failures > 0 || matches!(self.answer(), Answer::Failed(_))
    }
}

/// The times of the episode a window shows. Asked for any video as soon as the window opens, so
/// that an opening in the first seconds is in time, and again once the length of this one is known.
#[derive(Default)]
struct Skips {
    any: Lookup,
    like_this: Lookup,
}

struct Times {
    segments: Vec<Segment>,
    mode: SkipMode,
    /// Nothing better is about to arrive.
    checked: bool,
    /// AniSkip answered for a video of this length: only then may one of another length skip alone.
    verified: bool,
}

impl Skips {
    fn look_up(&mut self, app: &tauri::AppHandle, url: &str, duration: Option<f64>) {
        self.any.ask(app, url, 0);
        if let Some(d) = duration {
            self.like_this.ask(app, url, d.round() as i64);
        }
    }

    /// `None` until there is an answer, or when the viewer does not want any.
    fn get(&self, duration: Option<f64>) -> Option<Times> {
        let any = self.any.found();
        let exact = duration.and_then(|_| self.like_this.found());
        let mode = exact.as_ref().or(any.as_ref())?.1;
        if mode == SkipMode::Off {
            return None;
        }
        let verified = exact.is_some();
        let checked = verified || (duration.is_some() && self.like_this.failed());
        let (any, exact) = (any.map(|a| a.0).unwrap_or_default(), exact.map(|e| e.0).unwrap_or_default());
        let segments = match duration {
            Some(d) => crate::skip_times::best_for(&exact, &any, d),
            None => any,
        };
        Some(Times { segments, mode, checked, verified })
    }
}

async fn hand_over(win: &tauri::WebviewWindow, shown: &str, times: &Times) {
    if let Some(script) = crate::skip_times::script_for(shown, &times.segments, times.mode, times.checked, times.verified) {
        let _ = crate::scraper_engine::eval(win, &script, 5).await;
    }
}

/// Reads the position of `win` until it closes.
pub fn follow(win: tauri::WebviewWindow, opened: String) {
    tauri::async_runtime::spawn(async move {
        let app = win.app_handle().clone();
        let Ok(data_dir) = app.path().app_data_dir() else { return };
        let mut last: Option<(String, Position)> = None;
        let mut card = EndCard::default();
        let mut skips = Skips::default();
        skips.look_up(&app, key_of(&opened), None);
        let mut length: Option<f64> = None;
        // Reads left at the quick pace once the video is there.
        let mut quick = 20u32;
        loop {
            // Quick until the times are in the page.
            // Near the end, too: an answer given over the video should not wait.
            let ending = last.as_ref().is_some_and(|(_, p)| p.t > p.d * 0.85) && card.episode.is_some() && !card.answered;
            let every = if last.is_some() && quick == 0 && !ending { READ_EVERY } else { FIRST_READS_EVERY };
            tokio::time::sleep(every).await;
            let Ok(answer) = crate::scraper_engine::eval(&win, READ_SCRIPT, 5).await else {
                // A page too busy to answer is asked again; a closed window is not.
                if app.get_webview_window(win.label()).is_none() {
                    return;
                }
                continue;
            };
            let Some((shown, position, choice)) = parse_answer(&answer, chrono::Utc::now().timestamp()) else {
                // No video yet: the page keeps the times for when there is one.
                if last.is_none() {
                    skips.look_up(&app, key_of(&opened), None);
                    if let Some(times) = skips.get(None) {
                        hand_over(&win, &opened, &times).await;
                    }
                }
                continue;
            };
            // The page speaks for itself only: the window's address is the app's to read.
            if !win.url().is_ok_and(|u| is_shown_by(&shown, u.as_str())) {
                continue;
            }
            // A mirror that moved the window to another domain still shows the episode opened.
            let url = if same_page(&shown, &opened) { key_of(&opened).to_string() } else { shown.clone() };
            // A player that is still loading changes its mind about the length by a few tenths.
            let d = length.filter(|l| (l - position.d).abs() < 1.5).unwrap_or(position.d);
            length = Some(d);
            skips.look_up(&app, &url, length);
            let times = skips.get(length);
            // Every time: the page forgets them when it loads again.
            if let Some(times) = &times {
                hand_over(&win, &shown, times).await;
            }
            quick = if times.as_ref().is_some_and(|t| t.verified) { 0 } else { quick.saturating_sub(1) };
            let credits = times.as_ref().and_then(|t| crate::skip_times::credits_start(&t.segments, position.d));
            let finished = position.is_finished(credits);
            if card.url != url {
                card = EndCard::for_episode(&app, &url, win.label());
            }
            if let Some(episode) = card.episode.clone().filter(|_| card.mode != SkipMode::Off) {
                let segments = times.as_ref().map(|t| t.segments.as_slice()).unwrap_or_default();
                let auto = (card.mode == SkipMode::Auto)
                    .then(|| crate::skip_times::auto_next_from(segments, position.d));
                let from = credits.unwrap_or(position.d * FINISHED);
                let next = episode.next_number.as_deref();
                if let Some(script) = crate::skip_times::end_script(&shown, &episode.number, next, from, auto) {
                    let _ = crate::scraper_engine::eval(&win, &script, 5).await;
                }
                // Only where the episode really is at its end, once.
                if let Some(choice) = choice.filter(|_| finished && !card.answered) {
                    card.answered = true;
                    let _ = app.emit("episode-answered", EndAnswer { episode, choice });
                }
            }
            if last.as_ref().is_some_and(|(u, p)| *u == url && p.t == position.t) {
                continue; // paused
            }
            let stored = with_positions(&data_dir, |positions| {
                note(positions, &url, position.clone(), finished);
                write(&data_dir, positions)
            });
            if let Err(e) = stored {
                eprintln!("[watch_progress] {e}");
            }
            if finished && !card.asked && !card.answered {
                card.asked = true;
                if let Some(episode) = &card.episode {
                    let _ = app.emit("episode-finished", episode.clone());
                }
            }
            last = Some((url, position));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: f64, at: i64) -> Position {
        Position { t, d: 1400.0, at }
    }

    #[test]
    fn a_failed_lookup_is_tried_again_in_seconds_and_not_forever() {
        let start = std::time::Instant::now();
        let after = |s| start + Duration::from_secs(s);
        let failed = Answer::Failed(start);
        assert!(!asks_again(&failed, start, 0, after(1)) && asks_again(&failed, start, 0, after(2)));
        assert!(!asks_again(&failed, start, 1, after(7)) && asks_again(&failed, start, 1, after(8)));
        assert!(!asks_again(&failed, start, RETRY_AFTER.len(), after(9999)));
        assert!(!asks_again(&Answer::Waiting, start, 0, after(20)), "still on its way");
        assert!(asks_again(&Answer::Waiting, start, 0, after(60)));
        assert!(!asks_again(&Answer::Found(Vec::new(), SkipMode::Auto), start, 0, after(9999)));
    }

    #[test]
    fn a_position_is_kept_between_the_start_and_the_credits() {
        let mut p = HashMap::new();
        note(&mut p, "u", at(20.0, 1), false);
        assert!(p.is_empty(), "barely started");
        note(&mut p, "u", at(700.0, 2), false);
        assert_eq!(p["u"].t, 700.0);
        assert!(!at(1280.0, 3).is_finished(None) && at(1290.0, 3).is_finished(None));
        assert!(at(1280.0, 3).is_finished(Some(1270.0)) && !at(1320.0, 3).is_finished(Some(1330.0)));
        note(&mut p, "u", at(1310.0, 3), true);
        assert!(p["u"].is_over(), "finished: the next time starts over");
    }

    #[test]
    fn only_the_newest_positions_are_kept() {
        let mut p = HashMap::new();
        for i in 0..MAX_ENTRIES as i64 + 5 {
            note(&mut p, &format!("u{i}"), at(700.0, i), false);
        }
        assert_eq!(p.len(), MAX_ENTRIES);
        assert!(!p.contains_key("u4") && p.contains_key("u5"));
        for i in 0..MAX_ENTRIES as i64 + 5 {
            note(&mut p, &format!("done{i}"), at(1390.0, 1000 + i), true);
        }
        assert_eq!(p.len(), 2 * MAX_ENTRIES);
        assert!(p.contains_key("u5") && !p.contains_key("done4"), "finished ones do not push out the others");
    }

    #[test]
    fn a_page_can_only_answer_a_sane_pair_of_numbers() {
        let answer = |json: &str| parse_answer(&serde_json::to_string(json).unwrap(), 9);
        let (url, p, choice) = answer(r#"{"url":"https://a.example/ep/1#x","t":700.5,"d":1400}"#).unwrap();
        assert_eq!(choice, None);
        let with = |c: &str| answer(&format!(r#"{{"url":"https://a.example/1","t":1390,"d":1400,"choice":"{c}"}}"#)).unwrap().2;
        assert_eq!((with("next"), with("seen"), with("delete")), (Some(Choice::Next), Some(Choice::Seen), None));
        assert_eq!((url.as_str(), p.t, p.d, p.at), ("https://a.example/ep/1", 700.5, 1400.0, 9));
        for bad in [
            "",
            r#"{"url":"https://a.example/","t":-1,"d":1400}"#,
            r#"{"url":"https://a.example/","t":5000,"d":1400}"#,
            r#"{"url":"https://a.example/","t":10,"d":30}"#,
            r#"{"url":"https://a.example/","t":10,"d":9e99}"#,
            r#"{"url":"file:///c:/x","t":700,"d":1400}"#,
            r#"{"url":"https://a.example/","t":"700","d":1400}"#,
        ] {
            assert_eq!(answer(bad), None, "{bad}");
        }
        assert_eq!(parse_answer("null", 9), None);
    }

    #[test]
    fn a_mirror_shows_the_same_page() {
        assert!(same_page("https://b.example/ver/x-1", "https://a.example/ver/x-1/#top"));
        assert!(!same_page("https://a.example/ver/x-2", "https://a.example/ver/x-1"));
        assert!(!same_page("https://a.example/ver?id=2", "https://a.example/ver?id=1"));
        assert!(!same_page("not an address", "not an address"));
    }

    #[test]
    fn a_page_cannot_speak_for_another_address() {
        let window = "https://a.example/ver/x-1";
        assert!(is_shown_by("https://a.example/ver/x-1/#t", window));
        for other in ["https://a.example/ver/x-2", "https://b.example/ver/x-1", "http://a.example/ver/x-1", "x"] {
            assert!(!is_shown_by(other, window), "{other}");
        }
    }

    #[test]
    fn positions_survive_a_restart_and_reach_the_script() {
        let dir = std::env::temp_dir().join(format!("aot-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut saved = HashMap::new();
        note(&mut saved, "https://a.example/ep/1", at(700.0, 1), false);
        note(&mut saved, "https://a.example/ep/2", at(300.0, 2), false);
        write(&dir, &saved).unwrap();
        *POSITIONS.lock().unwrap() = None;
        assert_eq!(recent(&dir, 1)[0].0, "https://a.example/ep/2");
        assert!(script_for(&dir, "https://a.example/ep/1#top", &[], false).contains(r#""t":700.0"#));
        assert!(script_for(&dir, "https://a.example/ep/9", &[], true).trim_end().ends_with("(null, true);"));
        let elsewhere = script_for(&dir, "https://b.example/2", &["https://a.example/ep/2".into()], false);
        assert!(elsewhere.contains(r#""t":300.0"#) && elsewhere.contains(r#""url":"https://b.example/2""#));
        let older_here = script_for(&dir, "https://a.example/ep/1", &["https://a.example/ep/2".into()], false);
        assert!(older_here.contains(r#""t":300.0"#), "the last one watched, wherever");
        // A downloaded one, under the address of its page.
        store(&dir, "https://a.example/ep/3#x", 500.0, 1400.0, false).unwrap();
        assert_eq!(super::saved(&dir, "https://a.example/ep/3", &[]).unwrap().t, 500.0);
        store(&dir, "https://a.example/ep/3", 12.0, 1400.0, false).unwrap();
        assert!(super::saved(&dir, "https://a.example/ep/3", &[]).is_none(), "gone back to the start");
        store(&dir, "https://a.example/ep/3", 500.0, 1400.0, false).unwrap();
        store(&dir, "https://a.example/ep/3", 1390.0, 1400.0, true).unwrap();
        assert!(super::saved(&dir, "https://a.example/ep/3", &[]).is_none(), "finished");
        // Left halfway on one site, then finished on another: the older minute is over too.
        let elsewhere = ["https://a.example/ep/4".to_string()];
        store(&dir, &elsewhere[0], 700.0, 1400.0, false).unwrap();
        store(&dir, "https://b.example/4", 1390.0, 1400.0, true).unwrap();
        assert_eq!(super::saved(&dir, "https://b.example/4", &elsewhere), None, "finished elsewhere");
        // A few seconds of another copy leave it alone.
        let first = ["https://a.example/ep/5".to_string()];
        store(&dir, &first[0], 700.0, 1400.0, false).unwrap();
        store(&dir, "https://b.example/5", 10.0, 1300.0, false).unwrap();
        assert_eq!(super::saved(&dir, "https://b.example/5", &first).map(|p| p.t), Some(700.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
