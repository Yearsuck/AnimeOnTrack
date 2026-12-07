//! Last answer of the heavy read commands (library, stats), kept until the data
//! changes. The key is SQLite's `total_changes()` (the app writes through one
//! connection, so any write bumps it), a caller-chosen scope, and the current
//! minute, because these answers also depend on the clock (what has aired).

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;

use crate::db::Db;
use crate::error::AppError;

#[derive(Clone, Copy, PartialEq)]
struct Key {
    changes: i64,
    minute: i64,
    scope: i64,
}

#[derive(Default)]
pub struct ReadMemo {
    slots: Mutex<HashMap<&'static str, (Key, String)>>,
}

impl ReadMemo {
    /// The JSON of `compute()`, from memory when nothing was written since.
    /// Call it with the db lock held, so no write can slip in between.
    pub fn json<T: Serialize>(
        &self,
        name: &'static str,
        db: &Db,
        scope: i64,
        now: i64,
        compute: impl FnOnce() -> Result<T, AppError>,
    ) -> Result<String, AppError> {
        let key = |db: &Db| -> Result<Key, AppError> {
            let changes = db.conn.query_row("SELECT total_changes()", [], |r| r.get(0))?;
            Ok(Key { changes, minute: now.div_euclid(60), scope })
        };
        let before = key(db)?;
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, json)) = slots.get(name).filter(|(k, _)| *k == before) {
            return Ok(json.clone());
        }
        let json = serde_json::to_string(&compute()?).map_err(|e| AppError::Internal(e.to_string()))?;
        // Keyed after computing: a read that had to write must not miss next time.
        slots.insert(name, (key(db)?, json.clone()));
        Ok(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn ask(memo: &ReadMemo, db: &Db, scope: i64, now: i64, runs: &Cell<i32>) -> String {
        memo.json("x", db, scope, now, || {
            runs.set(runs.get() + 1);
            Ok(runs.get())
        })
        .unwrap()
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
            memo.json::<i32>("x", &db, 0, 0, || Err(AppError::Internal("no".into())));
        assert!(failed.is_err());
        assert_eq!(memo.json("x", &db, 0, 0, || Ok(7)).unwrap(), "7");
    }
}
