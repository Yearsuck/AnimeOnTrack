//! The reads that go over the whole library, answered from memory (`read_memo.rs`) and worked out
//! again in the background soon after something is written, so that opening a screen does not wait.
//!
//! The background thread reads through a connection of its own: SQLite in WAL mode lets it read
//! while the app writes, and it holds `state.db` only to look at the change counter.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use super::*;
use crate::error::AppError;
use crate::read_memo::key;

pub struct HeavyRead {
    pub name: &'static str,
    /// The answer as JSON. The number is the scope: a site, a year, or nothing.
    run: fn(&AppState, &Db, i64) -> Result<String, AppError>,
}

/// What has aired changes with the minute. The statistics only change with the day, which starts
/// on a quarter of an hour everywhere, and they are most of the work.
const BY_THE_MINUTE: [&str; 6] = ["pending_count", "pending_asc", "pending_desc", "airing_season", "library", "airing"];

impl HeavyRead {
    /// The moment its answer stands for.
    fn now(&self) -> i64 {
        let now = chrono::Utc::now().timestamp();
        if BY_THE_MINUTE.contains(&self.name) { now } else { now - now.rem_euclid(15 * 60) }
    }
}

fn json<T: Serialize>(answer: T) -> Result<String, AppError> {
    serde_json::to_string(&answer).map_err(|e| AppError::Internal(e.to_string()))
}

macro_rules! reads {
    ($($id:ident = $name:literal, |$state:ident, $db:ident, $scope:ident| $run:expr;)*) => {
        $(pub static $id: HeavyRead = HeavyRead { name: $name, run: |$state, $db, $scope| json($run) };)*
        /// In the order they are worked out: the first screen first.
        static ALL: &[&HeavyRead] = &[$(&$id),*];
    };
}

reads! {
    PENDING_COUNT = "pending_count", |_s, db, src| super::library::count_pending(db, src)?;
    PENDING_ASC = "pending_asc", |_s, db, src| super::library::pending_groups(db, src, crate::db::PendingSort::RemainingAsc)?;
    PENDING_DESC = "pending_desc", |_s, db, src| super::library::pending_groups(db, src, crate::db::PendingSort::RemainingDesc)?;
    AIRING_SEASON = "airing_season", |state, db, src| super::scan::airing_season(state, db, src)?;
    LIBRARY = "library", |_s, db, src| db.list_library(src)?;
    AIRING = "airing", |_s, db, src| db.list_airing(src)?;
    MANGA_STATS = "manga_stats", |_s, db, _n| db.manga_stats()?;
    SUMMARY = "summary", |_s, db, _n| db.get_watch_summary()?;
    INSIGHTS = "insights", |_s, db, _n| db.get_watch_insights()?;
    ACTIVITY_YEARS = "activity_years", |_s, db, _n| db.get_activity_years()?;
    YEARLY_ACTIVITY = "yearly_activity", |_s, db, year| db.get_yearly_activity(year as i32)?;
    HOURLY = "hourly", |_s, db, _n| db.get_hourly_distribution()?;
    BINGE = "binge", |_s, db, _n| db.get_binge_record()?;
    AVG_COMPLETION = "avg_completion", |_s, db, _n| db.get_avg_completion_days()?;
    DUSTY = "dusty", |_s, db, _n| db.get_dusty_watchlist()?;
    POPULARITY = "popularity", |_s, db, _n| db.get_popularity_bias()?;
    GENRE_STATS = "genre_stats", |_s, db, _n| db.get_genre_stats()?;
    TYPE_STATS = "type_stats", |_s, db, _n| db.get_type_stats()?;
    GENRE_CARDS = "genre_cards", |_s, db, _n| db.get_genre_cards()?;
    TAG_CARDS = "tag_cards", |_s, db, _n| db.get_tag_cards(super::stats::TAG_CARDS_LIMIT)?;
    GRAPH = "graph", |_s, db, _n| db.get_stats_graph_data()?;
    ANIME_SCORES = "anime_scores", |_s, db, _n| db.anime_score_stats()?;
    FACETS = "facets", |_s, db, _n| super::catalog::facets(db)?;
    TASTE = "taste", |_s, db, _n| super::discover::deck_taste(db)?;
    RECAP = "recap", |_s, db, year| db.year_recap(year as i32)?;
}

/// The answer of `read`, from memory when nothing was written since.
pub fn answer(state: &AppState, read: &'static HeavyRead, scope: i64) -> Result<tauri::ipc::Response, String> {
    Ok(tauri::ipc::Response::new(state.with_db(|db| text(state, db, read, scope))?))
}

/// The same for a command that has the lock already.
pub fn text(state: &AppState, db: &Db, read: &'static HeavyRead, scope: i64) -> Result<String, AppError> {
    state.read_memo.ask(read.name, scope);
    state.read_memo.text(read.name, db, scope, read.now(), || (read.run)(state, db, scope))
}

/// Rings when the database may have changed.
#[derive(Default)]
pub struct Bell {
    rung: Mutex<bool>,
    waiting: Condvar,
}

impl Bell {
    pub fn ring(&self) {
        let mut rung = self.rung.lock().unwrap_or_else(|e| e.into_inner());
        if !*rung {
            *rung = true;
            self.waiting.notify_one();
        }
    }

    /// Waits for a ring, at most `limit`.
    fn wait(&self, limit: Duration) {
        let rung = self.rung.lock().unwrap_or_else(|e| e.into_inner());
        let (mut rung, _) =
            self.waiting.wait_timeout_while(rung, limit, |rung| !*rung).unwrap_or_else(|e| e.into_inner());
        *rung = false;
    }
}

/// A burst of writes is one change.
const SETTLE: Duration = Duration::from_millis(60);
/// What no screen has asked for in this long is left alone.
const WANTED: Duration = Duration::from_secs(5 * 60);
/// The thread works at most one part in this many of the time, however often the database is
/// written to (a start or a catalogue sync does it for minutes)...
const SHARE: u32 = 40;
/// ...but time it did not use counts, up to this much: enough to go over everything a few times.
const SAVED: Duration = Duration::from_secs(3);

/// The working time the thread has left. In debt it waits, and the reads first in the list,
/// those of the first screens, are the first to go on.
struct Budget {
    left: f64,
    since: Instant,
}

impl Budget {
    fn full() -> Self {
        Budget { left: SAVED.as_secs_f64(), since: Instant::now() }
    }

    /// `None` when there is time to work, else how long until there is.
    fn wait(&mut self, now: Instant) -> Option<Duration> {
        let earned = now.saturating_duration_since(self.since).as_secs_f64() / f64::from(SHARE);
        self.left = (self.left + earned).min(SAVED.as_secs_f64());
        self.since = now;
        (self.left <= 0.0).then(|| Duration::from_secs_f64(-self.left * f64::from(SHARE)))
    }

    fn spend(&mut self, worked: Duration) {
        self.left -= worked.as_secs_f64();
    }
}

/// Works out again what has gone stale, one read at a time. Returns when to look again.
fn refresh(state: &AppState, reader: &Db, budget: &mut Budget) -> Result<Duration, AppError> {
    // The answers also change with the minute.
    let mut again = Duration::from_secs(60 - chrono::Utc::now().timestamp().rem_euclid(60) as u64);
    let mut wanted = false;
    for read in ALL {
        let Some(scope) = state.read_memo.asked(read.name, WANTED) else { continue };
        wanted = true;
        let look = || with_lock(&state.db, |db| key(db, scope, read.now()));
        let before = look()?;
        if state.read_memo.is_fresh(read.name, before) {
            continue;
        }
        let started = Instant::now();
        if let Some(wait) = budget.wait(started) {
            again = again.min(wait);
            break;
        }
        let answer = (read.run)(state, reader, scope);
        budget.spend(started.elapsed());
        // One that has to write cannot run here: it is answered when asked for.
        let Ok(answer) = answer else { continue };
        // Read from the data `before` stands for only if nothing was written meanwhile.
        if look()? == before {
            state.read_memo.put(read.name, before, answer);
        } else {
            again = SETTLE;
        }
    }
    Ok(if wanted { again } else { WANTED })
}

/// Starts the thread. What the first screens need is worked out at once.
pub fn spawn(app: AppHandle, database: std::path::PathBuf) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let reader = match Db::open_reader(&database) {
            Ok(db) => db,
            Err(e) => return crate::file_log::warn(&format!("reads are not prepared: {e}")),
        };
        let site = state.source_id.lock().ok().and_then(|id| *id);
        let Some(site) = site else { return wait_for_data(&state, &reader) };
        let year = i64::from(chrono::Datelike::year(&chrono::Local::now()));
        for read in ALL {
            let scope = match read.name {
                "pending_count" | "pending_asc" | "airing_season" | "library" => site,
                "yearly_activity" => year,
                "pending_desc" | "airing" | "recap" => continue,
                _ => 0,
            };
            state.read_memo.ask(read.name, scope);
        }
        wait_for_data(&state, &reader);
    });
}

fn wait_for_data(state: &AppState, reader: &Db) {
    let mut budget = Budget::full();
    loop {
        let again = match refresh(state, reader, &mut budget) {
            Ok(again) => again,
            // The lock is poisoned: the screens say so themselves.
            Err(_) => return,
        };
        reader.let_go_of_pages();
        state.bell.wait(again.max(SETTLE));
        std::thread::sleep(SETTLE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_support::*;

    /// The app's connection and the thread's, on the same file.
    fn app_and_reader(name: &str) -> (AppState, Db, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("aot_reads_{name}_{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(path.to_str().unwrap()).unwrap();
        let src = db.upsert_source("A", "https://a.test", "animeflv").unwrap();
        let sid = db.upsert_series(src, &mk_airing("x", "Show X", None)).unwrap();
        db.set_followed(sid, true).unwrap();
        insert_eps_seen_up_to(&db, sid, 5, 2);
        let reader = Db::open_reader(&path).unwrap();
        (AppState::new(db, Some(src), "animeflv".into()), reader, path)
    }

    fn kept(state: &AppState, read: &HeavyRead, scope: i64) -> bool {
        state.read_memo.is_fresh(read.name, state.with_db(|db| key(db, scope, read.now())).unwrap())
    }

    /// Again if the clock went on to the next minute in between.
    fn settle(state: &AppState, reader: &Db, read: &HeavyRead) {
        for _ in 0..3 {
            refresh(state, reader, &mut Budget::full()).unwrap();
            if kept(state, read, 1) {
                return;
            }
        }
        panic!("{} is not kept", read.name);
    }

    #[test]
    fn what_a_screen_asked_for_is_ready_again_after_a_write() {
        let (state, reader, path) = app_and_reader("write");
        let answer = || state.with_db(|db| state.read_memo.text("pending_count", db, 1, chrono::Utc::now().timestamp(), || panic!("not ready"))).unwrap();
        refresh(&state, &reader, &mut Budget::full()).unwrap();
        assert!(!kept(&state, &PENDING_COUNT, 1), "nobody asked");
        state.read_memo.ask("pending_count", 1);
        settle(&state, &reader, &PENDING_COUNT);
        assert_eq!(answer(), "3");
        let sid = state.with_db(|db| Ok(db.set_seen_cascade(1, "4", true)?)).map(|_| 1).unwrap();
        assert!(!kept(&state, &PENDING_COUNT, sid));
        settle(&state, &reader, &PENDING_COUNT);
        assert_eq!(answer(), "1");
        drop((state, reader));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn the_thread_rests_however_often_something_is_written() {
        let (state, reader, path) = app_and_reader("rest");
        state.read_memo.ask("library", 1);
        let mut budget = Budget::full();
        let start = budget.since;
        budget.spend(SAVED + Duration::from_secs(1));
        let again = refresh(&state, &reader, &mut budget).unwrap();
        assert!(!kept(&state, &LIBRARY, 1) && again <= Duration::from_secs(1) * SHARE);
        assert!(budget.wait(start + Duration::from_secs(1) * (SHARE - 2)).is_some());
        assert!(budget.wait(start + Duration::from_secs(1) * (SHARE + 1)).is_none());
        assert!(budget.wait(start + Duration::from_secs(1_000_000)).is_none());
        assert!(budget.left <= SAVED.as_secs_f64(), "no more than that is saved up");
        drop((state, reader));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn every_read_works_on_a_connection_that_cannot_write() {
        let (state, reader, path) = app_and_reader("all");
        for read in ALL {
            let scope = if matches!(read.name, "recap" | "yearly_activity") { 2026 } else { 1 };
            let there = (read.run)(&state, &reader, scope).unwrap_or_else(|e| panic!("{}: {e}", read.name));
            let here = state.with_db(|db| (read.run)(&state, db, scope)).unwrap();
            // As values: the order of a map's keys is not fixed.
            let value = |json: &str| serde_json::from_str::<serde_json::Value>(json).unwrap();
            assert_eq!(value(&there), value(&here), "{}", read.name);
        }
        drop((state, reader));
        let _ = std::fs::remove_file(path);
    }

    /// `AOT_PERF_DB=<fresh copy> cargo test --release --lib perf_prepared_reads -- --ignored --nocapture`
    #[test]
    #[ignore = "needs AOT_PERF_DB, a copy of a real database"]
    fn perf_prepared_reads() {
        let path = std::env::var("AOT_PERF_DB").expect("AOT_PERF_DB");
        let db = Db::open(&path).unwrap();
        let src = db.get_source_id_for_site("animeytx").unwrap().unwrap_or(1);
        let state = AppState::new(db, Some(src), "animeytx".into());
        let reader = Db::open_reader(path.as_ref()).unwrap();
        let scope = |name: &str| match name {
            "recap" | "yearly_activity" => 2026,
            "pending_count" | "pending_asc" | "pending_desc" | "airing" | "airing_season" | "library" => src,
            _ => 0,
        };
        let ask = |read: &'static HeavyRead| {
            let t = Instant::now();
            answer(&state, read, scope(read.name)).unwrap();
            t.elapsed().as_secs_f64() * 1000.0
        };
        let waited: Vec<f64> = ALL.iter().map(|r| ask(r)).collect();
        state.with_db(|db| Ok(db.set_setting("perf", "1")?)).unwrap();
        let t = Instant::now();
        refresh(&state, &reader, &mut Budget::full()).unwrap();
        println!("all prepared in {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        for (read, before) in ALL.iter().zip(waited) {
            println!("{:<18} {before:>7.1} -> {:>7.3} ms", read.name, ask(read));
        }
    }
}
