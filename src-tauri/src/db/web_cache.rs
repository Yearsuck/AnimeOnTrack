//! Answers of slow web requests (AniList manga rails and details) kept across launches,
//! so a screen shows the last one at once and refreshes it behind.

use super::Db;
use anyhow::Result;
use rusqlite::OptionalExtension;

/// Rows kept; the least recently fetched go first.
const MAX_ROWS: i64 = 1500;

impl Db {
    pub(crate) fn create_web_cache(&self) -> Result<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS web_cache (
               key TEXT PRIMARY KEY,
               json TEXT NOT NULL,
               fetched_at INTEGER NOT NULL
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS idx_web_cache_fetched ON web_cache(fetched_at);",
        )?;
        Ok(())
    }

    /// The stored JSON and when it was fetched (unix seconds).
    pub fn web_cache_get(&self, key: &str) -> Result<Option<(String, i64)>> {
        Ok(self
            .conn
            .prepare_cached("SELECT json, fetched_at FROM web_cache WHERE key=?1")?
            .query_row([key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    pub fn web_cache_put(&self, entries: &[(String, String)], now: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for (key, json) in entries {
            tx.execute(
                "INSERT INTO web_cache (key, json, fetched_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET json=excluded.json, fetched_at=excluded.fetched_at",
                (key, json, now),
            )?;
        }
        tx.execute(
            "DELETE FROM web_cache WHERE key IN
               (SELECT key FROM web_cache ORDER BY fetched_at DESC LIMIT -1 OFFSET ?1)",
            [MAX_ROWS],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_replaced_and_the_oldest_are_dropped() {
        let db = Db::open(":memory:").unwrap();
        assert_eq!(db.web_cache_get("a").unwrap(), None);
        db.web_cache_put(&[("a".into(), "1".into())], 10).unwrap();
        db.web_cache_put(&[("a".into(), "2".into())], 20).unwrap();
        assert_eq!(db.web_cache_get("a").unwrap(), Some(("2".into(), 20)));
        let many: Vec<(String, String)> = (0..MAX_ROWS).map(|i| (format!("k{i}"), "x".into())).collect();
        db.web_cache_put(&many, 30).unwrap();
        assert_eq!(db.web_cache_get("a").unwrap(), None);
        assert!(db.web_cache_get("k7").unwrap().is_some());
    }
}
