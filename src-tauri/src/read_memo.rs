//! Last answer of the heavy read commands (library, Pending, airing, stats), kept until the data
//! changes. The key is SQLite's `total_changes()` (the app writes through one
//! connection, so any write bumps it) less the writes of `Db::quietly`, a caller-chosen scope, and the current
//! minute (or quarter of an hour), because these answers also depend on the clock (what has aired).
//!
//! `commands/heavy_reads.rs` works them out again in the background, so a screen seldom waits.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::db::Db;
use crate::error::AppError;

#[derive(Clone, Copy, PartialEq)]
pub struct Key {
    changes: i64,
    minute: i64,
    scope: i64,
}

#[derive(Default)]
pub struct ReadMemo {
    slots: Mutex<HashMap<&'static str, (Key, String)>>,
    /// The scope each one was last asked for with, and when.
    asked: Mutex<HashMap<&'static str, (i64, Instant)>>,
}

/// Room for an answer being worked out, as of the data it was read from.
pub struct Ticket(&'static str, Key);

pub fn key(db: &Db, scope: i64, now: i64) -> Result<Key, AppError> {
    Ok(Key { changes: db.changes()?, minute: now.div_euclid(60), scope })
}

impl ReadMemo {
    /// Notes that a screen wants `name`: it is worth having ready.
    pub fn ask(&self, name: &'static str, scope: i64) {
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).insert(name, (scope, Instant::now()));
    }

    /// The scope `name` was asked for with, unless that was longer than `within` ago.
    pub fn asked(&self, name: &str, within: Duration) -> Option<i64> {
        let asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        asked.get(name).filter(|(_, at)| at.elapsed() < within).map(|(scope, _)| *scope)
    }

    pub fn is_fresh(&self, name: &str, key: Key) -> bool {
        self.slots.lock().unwrap_or_else(|e| e.into_inner()).get(name).is_some_and(|(k, _)| *k == key)
    }

    pub fn put(&self, name: &'static str, key: Key, json: String) {
        self.slots.lock().unwrap_or_else(|e| e.into_inner()).insert(name, (key, json));
    }

    /// For an answer finished after the db lock is released: the one kept, or the ticket to
    /// [`store`](Self::store) it with. Call it with the lock held, before reading.
    pub fn find(&self, name: &'static str, db: &Db, scope: i64, now: i64) -> Result<Result<String, Ticket>, AppError> {
        let key = key(db, scope, now)?;
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        Ok(match slots.get(name) {
            Some((k, json)) if *k == key => Ok(json.clone()),
            _ => Err(Ticket(name, key)),
        })
    }

    pub fn store<T: Serialize>(&self, Ticket(name, key): Ticket, answer: &T) -> Result<String, AppError> {
        let json = serde_json::to_string(answer).map_err(|e| AppError::Internal(e.to_string()))?;
        self.slots.lock().unwrap_or_else(|e| e.into_inner()).insert(name, (key, json.clone()));
        Ok(json)
    }

    /// The JSON `compute()` gives, from memory when nothing was written since.
    /// Call it with the db lock held, so no write can slip in between.
    pub fn text(
        &self,
        name: &'static str,
        db: &Db,
        scope: i64,
        now: i64,
        compute: impl FnOnce() -> Result<String, AppError>,
    ) -> Result<String, AppError> {
        let before = key(db, scope, now)?;
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, json)) = slots.get(name).filter(|(k, _)| *k == before) {
            return Ok(json.clone());
        }
        let json = compute()?;
        // Keyed after computing: a read that had to write must not miss next time.
        slots.insert(name, (key(db, scope, now)?, json.clone()));
        Ok(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn ask(memo: &ReadMemo, db: &Db, scope: i64, now: i64, runs: &Cell<i32>) -> String {
        memo.text("x", db, scope, now, || {
            runs.set(runs.get() + 1);
            Ok(runs.get().to_string())
        })
        .unwrap()
    }

    #[test]
    fn an_answer_finished_later_counts_for_the_data_it_was_read_from() {
        let db = Db::open(":memory:").unwrap();
        let memo = ReadMemo::default();
        let Err(ticket) = memo.find("y", &db, 1, 60).unwrap() else { panic!("nothing kept yet") };
        assert_eq!(memo.store(ticket, &7).unwrap(), "7");
        assert_eq!(memo.find("y", &db, 1, 61).unwrap().ok().as_deref(), Some("7"));
        assert!(memo.find("y", &db, 2, 61).unwrap().is_err(), "another scope");
        let Err(ticket) = memo.find("z", &db, 1, 60).unwrap() else { panic!("nothing kept yet") };
        db.set_setting("k", "v").unwrap();
        memo.store(ticket, &8).unwrap();
        assert!(memo.find("z", &db, 1, 60).unwrap().is_err(), "written to meanwhile");
    }

    #[test]
    fn repeats_are_served_from_memory_until_something_is_written() {
        let db = Db::open(":memory:").unwrap();
        let memo = ReadMemo::default();
        let runs = Cell::new(0);
        assert_eq!(ask(&memo, &db, 1, 0, &runs), "1");
        assert_eq!(ask(&memo, &db, 1, 59, &runs), "1");
        db.set_setting("k", "v").unwrap();
        assert_eq!(ask(&memo, &db, 1, 59, &runs), "2");
    }

    #[test]
    fn a_quiet_write_shows_with_the_next_minute_or_when_its_job_ends() {
        let db = Db::open(":memory:").unwrap();
        let memo = ReadMemo::default();
        let runs = Cell::new(0);
        assert_eq!(ask(&memo, &db, 1, 0, &runs), "1");
        db.quietly(|db| db.set_setting("k", "v")).unwrap();
        assert_eq!(ask(&memo, &db, 1, 59, &runs), "1");
        assert_eq!(ask(&memo, &db, 1, 60, &runs), "2");
        db.count_quiet_writes();
        assert_eq!(ask(&memo, &db, 1, 60, &runs), "3");
        db.quietly(|db| db.set_setting("k", "w")).unwrap();
        db.set_setting("k", "x").unwrap();
        assert_eq!(ask(&memo, &db, 1, 60, &runs), "4");
    }

    #[test]
    fn a_new_minute_or_another_scope_recomputes() {
        let db = Db::open(":memory:").unwrap();
        let memo = ReadMemo::default();
        let runs = Cell::new(0);
        assert_eq!(ask(&memo, &db, 1, 0, &runs), "1");
        assert_eq!(ask(&memo, &db, 1, 60, &runs), "2");
        assert_eq!(ask(&memo, &db, 2, 60, &runs), "3");
    }

    #[test]
    fn a_failure_is_not_remembered() {
        let db = Db::open(":memory:").unwrap();
        let memo = ReadMemo::default();
        let failed: Result<String, AppError> =
            memo.text("x", &db, 0, 0, || Err(AppError::Internal("no".into())));
        assert!(failed.is_err());
        assert_eq!(memo.text("x", &db, 0, 0, || Ok("7".into())).unwrap(), "7");
    }
}
