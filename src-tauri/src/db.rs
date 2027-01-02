use anyhow::Result;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use serde::Deserialize;



/// Add `column` to `table` if it isn't already there. SQLite has no
/// `ALTER TABLE ... ADD COLUMN IF NOT EXISTS`, so this checks `PRAGMA
/// table_info` first — needed because `init_schema` runs on every `Db::open`
/// and must be a no-op on a DB that already has the column (the codebase has
/// no separate migration framework; `series`/`episodes` already shipped
/// before this change, so evolving their schema in place is the existing idiom).
fn ensure_column(conn: &Connection, table: &str, column: &str, coltype: &str) -> Result<()> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let has_column = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .filter_map(|r| r.ok())
        .any(|name| name == column);
    if !has_column {
        conn.execute(&format!("ALTER TABLE {table} ADD COLUMN {column} {coltype}"), [])?;
    }
    Ok(())
}

pub struct Db {
    pub conn: Connection,
    /// Rows written by [`Db::quietly`].
    quiet: std::cell::Cell<i64>,
}

/// SQLite's memory statistics take one process-wide lock on every allocation, and nothing
/// here reads them. Only possible before the first connection opens.
fn configure_sqlite() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: called with the argument type this option documents (one int). When SQLite is
        // already initialised it returns SQLITE_MISUSE and changes nothing.
        unsafe { rusqlite::ffi::sqlite3_config(rusqlite::ffi::SQLITE_CONFIG_MEMSTATUS, 0 as std::ffi::c_int) };
    });
}

impl Db {
    /// A second connection that only reads, for work that must not hold up the app's own.
    pub fn open_reader(path: &std::path::Path) -> Result<Self> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA cache_size = -16000; PRAGMA temp_store = MEMORY;")?;
        Ok(Db { conn, quiet: Default::default() })
    }

    /// Hands back the memory of the pages it keeps: they are read again in no time.
    pub fn let_go_of_pages(&self) {
        let _ = self.conn.execute_batch("PRAGMA shrink_memory;");
    }

    /// Grows with every write but the quiet ones: what was read since is still good.
    pub fn changes(&self) -> Result<i64> {
        Ok(self.total_changes()? - self.quiet.get())
    }

    fn total_changes(&self) -> Result<i64> {
        Ok(self.conn.query_row("SELECT total_changes()", [], |r| r.get(0))?)
    }

    /// For the background jobs that fill in AniList's data a few rows at a time, for minutes:
    /// their writes do not make `read_memo.rs` forget its answers, which change with the
    /// clock anyway. End the job with [`Db::count_quiet_writes`].
    pub fn quietly<T>(&self, write: impl FnOnce(&Db) -> Result<T>) -> Result<T> {
        let before = self.total_changes()?;
        let out = write(self);
        self.quiet.set(self.quiet.get() + self.total_changes()? - before);
        out
    }

    /// From now on the quiet writes count like the others.
    pub fn count_quiet_writes(&self) {
        self.quiet.set(0);
    }

    /// Open a DB at `path` (":memory:" for tests) and ensure schema exists.
    pub fn open(path: &str) -> Result<Self> {
        configure_sqlite();
        let conn = Connection::open(path)?;
        // Wait (up to 5 s) instead of failing instantly with SQLITE_BUSY when
        // another connection holds a lock. It matters when the UI-hang
        // watchdog relaunches the app: the new process opens the database
        // while the dying one may still hold it for a moment.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        if path != ":memory:" {
            // WAL lets readers proceed while a write commits and makes commits
            // cheaper (synchronous=NORMAL is durable under WAL except on power
            // loss). Never fatal: the first switch needs an exclusive lock,
            // which a dying process (watchdog relaunch) may still hold, and the
            // app must open regardless — it just stays in its old mode.
            // No mmap_size: on Windows an I/O error on a mapped page is an
            // access violation that kills the process without a panic.log.
            match conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get::<_, String>(0)) {
                Ok(mode) if mode.eq_ignore_ascii_case("wal") => {}
                Ok(mode) => eprintln!("[db] journal_mode stayed {mode}"),
                Err(e) => eprintln!("[db] could not enable WAL: {e}"),
            }
            // 16 MB: with 8 the reads over the whole library take twice as long, with 32 the same.
            if let Err(e) = conn.execute_batch(
                "PRAGMA synchronous = NORMAL;
                 PRAGMA cache_size = -16000;
                 PRAGMA temp_store = MEMORY;",
            ) {
                eprintln!("[db] pragma tuning failed: {e}");
            }
        }
        let db = Db { conn, quiet: Default::default() };
        db.init_schema()?;
        db.create_web_cache()?;
        db.create_reading_downloads()?;
        db.migrate_animeytx_domain()?;
        db.migrate_animeflv_domain()?;
        db.migrate_aniwaves_domain()?;
        // Never fatal: a failed repair (or its backup) must not stop the app opening.
        let backup = (path != ":memory:").then(|| format!("{path}.before-synthetic-repair"));
        match db.repair_scraped_synthetic_rows(backup.as_deref()) {
            Ok(0) => {}
            Ok(n) => eprintln!("[db] removed {n} episodes scraped onto unlinked catalog rows (backup: {})", backup.as_deref().unwrap_or("none")),
            Err(e) => crate::file_log::warn(&format!("[db] synthetic-row repair skipped: {e}")),
        }
        Ok(db)
    }

    /// AnimeYT moved from `*.animeytx.net` to https://animeyt.cc (Oct 2026), and the old
    /// domain is dead. See `migrate_site_domain`.
    fn migrate_animeytx_domain(&self) -> Result<()> {
        self.migrate_site_domain("animeytx", "animeytx.net", "https://animeyt.cc", "mirror_urls:animeytx")
    }

    /// AnimeFLV moved from `www4.animeflv.net` to a new WordPress site at
    /// https://animeflv.or.at (Oct 2026). Page URLs are rewritten host-first; the
    /// episode links change shape, which the scan's by-number refresh handles.
    fn migrate_animeflv_domain(&self) -> Result<()> {
        self.migrate_site_domain("animeflv", "animeflv.net", "https://animeflv.or.at", "mirror_urls:animeflv")
    }

    /// Aniwaves' `aniwaves.ru` expired and is parked (Dec 2026); the site is now
    /// https://aniwaves.pro on a new engine. Old series paths (`/watch/<slug>-<id>`) do
    /// not exist there, so those series need relinking; this only moves the host.
    fn migrate_aniwaves_domain(&self) -> Result<()> {
        self.migrate_site_domain("aniwaves", "aniwaves.ru", "https://aniwaves.pro", "mirror_urls:aniwaves")
    }

    /// Point everything stored for a site that changed domain at its new one, once and
    /// idempotently: the source's base URL (unique, so skipped when a row for the new URL
    /// already exists), the stored page URLs of its series (the old host prefix is replaced,
    /// the path is kept) and its saved mirror lists. Hosts only; no row, episode or seen
    /// state moves.
    fn migrate_site_domain(&self, site_id: &str, old_marker: &str, new_base: &str, mirror_key: &str) -> Result<()> {
        let has_new: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sources WHERE base_url=?1)",
            [new_base],
            |r| r.get(0),
        )?;
        let old_sources: Vec<(i64, String)> = {
            let mut stmt = self.conn.prepare(
                "SELECT id, base_url FROM sources WHERE site_id=?1 AND base_url LIKE ?2",
            )?;
            let rows = stmt
                .query_map((site_id, format!("%{old_marker}%")), |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for (id, old_base) in old_sources {
            if !has_new {
                self.conn.execute("UPDATE sources SET base_url=?1 WHERE id=?2", (new_base, id))?;
            }
            let old_base = old_base.trim_end_matches('/').to_string();
            self.conn.execute(
                "UPDATE series SET url = ?1 || substr(url, length(?2) + 1)
                 WHERE source_id=?3 AND substr(url, 1, length(?2)) = ?2",
                (new_base, &old_base, id),
            )?;
        }
        for key in [mirror_key, "mirror_urls"] {
            if let Some(raw) = self.get_setting(key)? {
                if raw.contains(old_marker) {
                    let mut seen = std::collections::HashSet::new();
                    let fixed: Vec<String> = raw
                        .lines()
                        .map(|l| if l.contains(old_marker) { new_base.to_string() } else { l.to_string() })
                        .filter(|l| !l.trim().is_empty() && seen.insert(l.trim_end_matches('/').to_string()))
                        .collect();
                    self.set_setting(key, &fixed.join("
"))?;
                }
            }
        }
        Ok(())
    }

    fn init_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS sources (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                base_url TEXT NOT NULL UNIQUE
            );
            CREATE TABLE IF NOT EXISTS series (
                id INTEGER PRIMARY KEY,
                source_id INTEGER NOT NULL REFERENCES sources(id),
                slug TEXT NOT NULL,
                title TEXT NOT NULL,
                url TEXT NOT NULL,
                cover_url TEXT,
                is_airing INTEGER NOT NULL DEFAULT 1,
                followed INTEGER NOT NULL DEFAULT 0,
                UNIQUE(source_id, slug)
            );
            CREATE TABLE IF NOT EXISTS episodes (
                id INTEGER PRIMARY KEY,
                series_id INTEGER NOT NULL REFERENCES series(id),
                number TEXT NOT NULL,
                title TEXT,
                url TEXT NOT NULL,
                released_at TEXT,
                seen INTEGER NOT NULL DEFAULT 0,
                added_at TEXT NOT NULL DEFAULT (datetime('now')),
                UNIQUE(series_id, url)
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "#,
        )?;
        // series.backlog_status: NULL (normal row) | 'want' | 'discarded'.
        // series.kind: free-text type badge ("TV"/"OVA"/"Movie"/etc), same
        // vocabulary as the adapter's FinishedCard.kind — don't validate
        // against an enum, the live site's own vocabulary is inconsistent.
        ensure_column(&self.conn, "series", "backlog_status", "TEXT")?;
        ensure_column(&self.conn, "series", "kind", "TEXT")?;
        // anilist_id: real numeric AniList id for `series` rows created from
        // a catalog swipe decision (slug `anilist-{id}`). Added so the
        // catalog swipe picker can exclude already-decided titles with a
        // plain indexed-friendly `NOT IN` instead of parsing it back out of
        // the slug on every query. Backfilled below from any pre-existing
        // `anilist-{id}` slug so rows written before this column existed
        // still get excluded correctly.
        ensure_column(&self.conn, "series", "anilist_id", "INTEGER")?;
        self.conn.execute(
            "UPDATE series SET anilist_id = CAST(SUBSTR(slug, 9) AS INTEGER)
             WHERE slug LIKE 'anilist-%' AND anilist_id IS NULL",
            [],
        )?;
        // Several catalog queries correlate on `series.anilist_id = c.id` for every
        // catalog row (`stale_status_ids`, `stale_catalog_ids`). Without this index
        // each of the ~22k catalog rows scanned the whole `series` table, twice:
        // `stale_status_ids` took ~220 s on a real library WHILE HOLDING the DB
        // mutex, so the UI (sync commands run on the main thread and wait for
        // that mutex) froze with Windows reporting "not responding". Indexed it
        // is a few milliseconds.
        self.conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_series_anilist_id ON series(anilist_id);
             CREATE INDEX IF NOT EXISTS idx_episodes_url ON episodes(url);
             CREATE INDEX IF NOT EXISTS idx_episodes_series_number ON episodes(series_id, number);",
        )?;
        // watched_externally: set by decide_catalog_card's "seen" decision —
        // "I've watched this outside the app, don't show it to me again,
        // don't put it in my backlog." No episode data backs this (AniList
        // never hosts video), so it's a flag, not real progress tracking.
        ensure_column(&self.conn, "series", "watched_externally", "INTEGER DEFAULT 0")?;
        // next_episode_at: unix timestamp of the next episode's release,
        // parsed from the airing listing's `data-rlsdt`; site_episode_count:
        // the site's own reported episode count (`.sb` badge), NULL when
        // non-numeric (e.g. "??"). Both scan-owned (see `upsert_series`) —
        // added for the scraper-performance skip logic (optimization A) and
        // the airing grid's newest-first default sort. last_checked_at: ISO
        // 8601 timestamp of the last time a followed series NOT on the
        // current airing listing (a finished show) had its episode list
        // actually fetched — gates the `FINISHED_RECHECK` interval in
        // `refresh()` so a completed series isn't re-fetched every refresh.
        ensure_column(&self.conn, "series", "next_episode_at", "INTEGER")?;
        // 1 when `next_episode_at` was extrapolated by the app (e.g. animeytx: last aired + 1 week)
        // rather than published by the site; the UI marks such dates as estimates.
        ensure_column(&self.conn, "series", "next_episode_estimated", "INTEGER NOT NULL DEFAULT 0")?;
        ensure_column(&self.conn, "series", "site_episode_count", "INTEGER")?;
        ensure_column(&self.conn, "series", "last_checked_at", "TEXT")?;
        // last_listed_at: unix timestamp of the last scan whose airing listing
        // contained this row. `sync_status_from_catalog` uses it so a row that
        // spans several seasons on the site (TioAnime keeps one slug for all of
        // them) is not un-aired because it links to a FINISHED early season.
        ensure_column(&self.conn, "series", "last_listed_at", "INTEGER")?;
        // series.carried_seen_number: cross-site follow carry-over (see
        // docs/superpowers/specs/2026-07-12-cross-site-follow-carryover-design.md).
        // When switching sites, a followed series matched by title on the new
        // site gets its follow carried and this set to the highest *seen*
        // episode number from the old site. `refresh()` applies it once (via
        // `set_seen_cascade`) the first time the new site's episodes are
        // fetched, then clears it back to NULL — so it never re-forces "seen".
        ensure_column(&self.conn, "series", "carried_seen_number", "INTEGER")?;
        // The same, counted within the season (`Carried::Canonical`), for a follow carried from
        // a row that numbers on from earlier seasons. Apart from the column above, whose stored
        // values are row numbers and stay so.
        ensure_column(&self.conn, "series", "carried_seen_canonical", "INTEGER")?;
        // episodes.seen_at: ISO 8601 timestamp set by
        // `set_seen_cascade` when an episode is marked seen, cleared (NULL)
        // when un-marked — including every row a cascade touches, not just
        // the one explicitly toggled. Distinct from `added_at` (when the row
        // was scraped): this is when the user actually watched it, and is
        // the only thing that can drive "continue watching, most recent
        // first" in the library view (see the library-redesign design doc).
        ensure_column(&self.conn, "episodes", "seen_at", "TEXT")?;
        // episodes.pending_seen_at: copy of `seen_at` for marks made from
        // Pendientes, the only ones that say when the episode was watched
        // (hourly stats). It counts only while it equals `seen_at`, so
        // un-marking and re-marking elsewhere invalidates it by itself.
        ensure_column(&self.conn, "episodes", "pending_seen_at", "TEXT")?;
        // carried_dates: when episodes were watched according to another computer, while the
        // episode itself is not here (see `watch_dates.rs`).
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS carried_dates (
                series_id INTEGER NOT NULL,
                episode TEXT NOT NULL,
                seen_at TEXT NOT NULL,
                live INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (series_id, episode)
            ) WITHOUT ROWID;",
        )?;
        // Offline downloads: path to the local video file and its current
        // download state ("downloading" | "downloaded" | "failed" | NULL).
        ensure_column(&self.conn, "episodes", "download_path", "TEXT")?;
        ensure_column(&self.conn, "episodes", "download_status", "TEXT")?;
        self.conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_series_next_ep ON series(source_id, is_airing, next_episode_at);",
        )?;
        // site_id: stable adapter slug (e.g. "animeytx") — see
        // `adapter::SiteInfo`/`adapter::adapter_for`. Never the base_url,
        // which changes with every mirror. Before this column existed there
        // was exactly one supported site, so every pre-existing row is
        // backfilled to "animeytx" rather than left NULL (verified via
        // `SELECT * FROM sources` before writing this migration — one row).
        ensure_column(&self.conn, "sources", "site_id", "TEXT")?;
        self.conn.execute(
            "UPDATE sources SET site_id = 'animeytx' WHERE site_id IS NULL",
            [],
        )?;
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS series_genres (
                series_id INTEGER NOT NULL REFERENCES series(id),
                genre TEXT NOT NULL,
                PRIMARY KEY(series_id, genre)
            );
            DROP VIEW IF EXISTS series_effective_genres;
            CREATE VIEW series_effective_genres AS
            SELECT s.id AS series_id, cg.genre
            FROM series s
            JOIN anilist_catalog_genres cg ON s.anilist_id = cg.anilist_id
            UNION
            SELECT s.id AS series_id, ct.tag AS genre
            FROM series s
            JOIN anilist_catalog_tags ct ON s.anilist_id = ct.anilist_id
            WHERE ct.rank >= 50
            UNION
            SELECT sg.series_id, sg.genre
            FROM series_genres sg
            JOIN series s ON s.id = sg.series_id
            WHERE s.anilist_id IS NULL
               OR NOT EXISTS (SELECT 1 FROM anilist_catalog_genres WHERE anilist_id = s.anilist_id);
            "#,
        )?;

        // series_merges: the undo trail for `merge_series_into`.
        //
        // A catalog swipe writes a synthetic `anilist-{id}` series row and
        // pushes its id onto `swipe_history`. The background site-link that
        // follows a "Ya lo vi" decision can find that the matched site slug is
        // ALREADY tracked as a real row, and then folds the synthetic row's
        // flags onto that survivor and deletes the synthetic row. `undo_last_
        // swipe` popped the synthetic id, found nothing to delete, and silently
        // did nothing — leaving a real (possibly followed) series permanently
        // flagged `watched_externally` while the UI reported "Deshecho".
        //
        // Each row here records which flags that specific merge actually
        // *flipped* on the survivor (a flag the survivor already had set is
        // recorded as 0, so an undo never clears something the merge didn't
        // set), plus the synthetic row's title so undo can name what it
        // reverted. Keyed by the now-deleted synthetic id — that's what
        // `swipe_history` holds. Consumed and deleted by `undo_swipe_decision`.
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS series_merges (
                synthetic_id INTEGER PRIMARY KEY,
                survivor_id INTEGER NOT NULL,
                title TEXT NOT NULL,
                set_followed INTEGER NOT NULL DEFAULT 0,
                set_watched_externally INTEGER NOT NULL DEFAULT 0,
                set_backlog_status INTEGER NOT NULL DEFAULT 0,
                merged_at TEXT NOT NULL DEFAULT (datetime('now'))
            );
            "#,
        )?;
        // Local mirror of AniList's catalog (see anilist.rs / sync_anime_catalog)
        // — browsing and Descubrir's "Catálogo completo" source read from this
        // table, not from AniList live, once synced. `sort_order` is kept as
        // the within-sync sequence items were written in, but display
        // ordering reads `popularity` instead — the sync now crawls
        // partitioned by id/date, not by popularity, so `sort_order` no
        // longer encodes popularity (see anilist.rs module docs).
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS anilist_catalog (
                id INTEGER PRIMARY KEY,
                title TEXT NOT NULL,
                cover_url TEXT,
                format TEXT,
                episodes INTEGER,
                average_score INTEGER,
                url TEXT NOT NULL,
                sort_order INTEGER NOT NULL
            );
            -- Write counter bumped by triggers on every anilist_catalog change; it exists
            -- only to key the airing-meta cache (`catalog_meta_version`).
            CREATE TABLE IF NOT EXISTS anilist_catalog_writes (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                n INTEGER NOT NULL
            );
            INSERT OR IGNORE INTO anilist_catalog_writes (id, n) VALUES (1, 0);
            CREATE TRIGGER IF NOT EXISTS anilist_catalog_writes_ins AFTER INSERT ON anilist_catalog
            BEGIN UPDATE anilist_catalog_writes SET n = n + 1 WHERE id = 1; END;
            CREATE TRIGGER IF NOT EXISTS anilist_catalog_writes_upd AFTER UPDATE ON anilist_catalog
            BEGIN UPDATE anilist_catalog_writes SET n = n + 1 WHERE id = 1; END;
            CREATE TRIGGER IF NOT EXISTS anilist_catalog_writes_del AFTER DELETE ON anilist_catalog
            BEGIN UPDATE anilist_catalog_writes SET n = n + 1 WHERE id = 1; END;
            CREATE TABLE IF NOT EXISTS anilist_catalog_genres (
                anilist_id INTEGER NOT NULL REFERENCES anilist_catalog(id),
                genre TEXT NOT NULL,
                PRIMARY KEY(anilist_id, genre)
            );
            CREATE TABLE IF NOT EXISTS anilist_catalog_synonyms (
                anilist_id INTEGER NOT NULL REFERENCES anilist_catalog(id),
                synonym TEXT NOT NULL,
                PRIMARY KEY(anilist_id, synonym)
            );
            CREATE TABLE IF NOT EXISTS anilist_catalog_tags (
                anilist_id INTEGER NOT NULL REFERENCES anilist_catalog(id),
                tag TEXT NOT NULL,
                rank INTEGER NOT NULL,
                PRIMARY KEY(anilist_id, tag)
            );
            CREATE TABLE IF NOT EXISTS anilist_catalog_relations (
                anilist_id INTEGER NOT NULL REFERENCES anilist_catalog(id),
                related_id INTEGER NOT NULL,
                relation_type TEXT NOT NULL,
                PRIMARY KEY(anilist_id, related_id, relation_type)
            );
            CREATE TABLE IF NOT EXISTS anilist_episode_map (
                anilist_id INTEGER NOT NULL,
                episode INTEGER NOT NULL,
                season INTEGER NOT NULL,
                absolute INTEGER,
                air_at INTEGER,
                PRIMARY KEY(anilist_id, episode)
            );
            CREATE TABLE IF NOT EXISTS anilist_episode_map_fetched (
                anilist_id INTEGER PRIMARY KEY,
                fetched_at INTEGER NOT NULL,
                entries INTEGER NOT NULL
            );
            "#,
        )?;
        ensure_column(&self.conn, "anilist_catalog", "popularity", "INTEGER")?;
        // title_romaji/title_english: kept alongside `title` (which collapses
        // to english-or-romaji) so matching.rs's best_match can try both when
        // looking a catalog title up on the scraped site — see
        // `anilist::CatalogAnime`'s field comments. Existing rows backfill on
        // the next incremental sync; NULL until then is expected, not an error.
        ensure_column(&self.conn, "anilist_catalog", "title_romaji", "TEXT")?;
        ensure_column(&self.conn, "anilist_catalog", "title_english", "TEXT")?;
        // AniList's own status vocabulary (RELEASING/NOT_YET_RELEASED/...) —
        // NULL until the next sync backfills it. See
        // db/catalog.rs::random_catalog_anime_in_genre's hide_upcoming param.
        ensure_column(&self.conn, "anilist_catalog", "status", "TEXT")?;
        // AniList's real per-episode minutes, when it has one. NULL for rows
        // synced before this column existed (backfills on the next sync) or
        // when AniList itself has no duration for the title — falls back to
        // db/stats.rs::minutes_per_episode's estimate in that case.
        ensure_column(&self.conn, "anilist_catalog", "duration", "INTEGER")?;
        // First `isMain` studio's name, when AniList has one. NULL for rows
        // synced before this column existed (backfills on the next sync) or
        // when AniList reports no credited studio at all. Co-productions with
        // multiple mains only keep the first — see
        // `anilist::CatalogAnime::studio`'s doc comment.
        ensure_column(&self.conn, "anilist_catalog", "studio", "TEXT")?;
        // Real premiere date (Unix ts, midnight UTC), when AniList has a
        // fully-specified one. NULL for rows synced before this column
        // existed or a fuzzy/partial AniList date — see
        // `anilist::FuzzyDate::to_timestamp`'s doc comment. Used by
        // `db::episodes::airing_season_dates` to answer "aired this season"
        // for airing-site rows with no scraped episode data.
        ensure_column(&self.conn, "anilist_catalog", "start_date", "INTEGER")?;
        // next_airing_at and next_episode: next airing info from AniList.
        // NULL when AniList has none (finished or not scheduled).
        ensure_column(&self.conn, "anilist_catalog", "next_airing_at", "INTEGER")?;
        ensure_column(&self.conn, "anilist_catalog", "next_episode", "INTEGER")?;
        // banner_url: Wide landscape header image from AniList (Media.bannerImage)
        // for airing hero banners and series detail headers.
        ensure_column(&self.conn, "anilist_catalog", "banner_url", "TEXT")?;
        ensure_column(&self.conn, "series", "banner_url", "TEXT")?;
        // metadata_version: which generation of the AniList field set this row
        // was last written with (see `db::catalog::CATALOG_METADATA_VERSION`).
        // `stale_catalog_ids` used to infer staleness from `title_romaji IS
        // NULL`, which silently stopped working the moment a *later* column
        // (`status`/`duration`/`studio`/`start_date`) was added: a row synced
        // in between has a romaji title and NULL everything else, so it looked
        // fresh forever and the metadata backfill never re-fetched it. Worse,
        // a NULL `studio`/`start_date` is legitimate AniList data for plenty
        // of titles, so no combination of "is this column NULL" checks can
        // tell "never fetched" from "genuinely has none". An explicit version
        // stamp can, and it doesn't need rewriting for the next column.
        ensure_column(&self.conn, "anilist_catalog", "metadata_version", "INTEGER NOT NULL DEFAULT 0")?;
        // One-time seeding for databases that predate the column: everything
        // defaults to 0 (= stale), which would put the whole ~22k-row catalog
        // through a >12h paced backfill on the next launch. A row that already
        // carries BOTH a romaji title and a `status` was written by a build
        // that requested the current field set, so stamp it as current and
        // leave only the genuinely-old rows stale — which is exactly the set
        // the old marker was missing. Guarded on `metadata_version = 0` so it
        // never drags a row *back* from a future version.
        self.conn.execute(
            "UPDATE anilist_catalog SET metadata_version = 1
             WHERE metadata_version = 0
               AND title_romaji IS NOT NULL AND title_romaji != ''
               AND status IS NOT NULL",
            [],
        )?;
        self.conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_catalog_popularity ON anilist_catalog(popularity DESC);
             CREATE INDEX IF NOT EXISTS idx_catalog_genre ON anilist_catalog_genres(genre);
             -- The Catálogo genre filter compares with COLLATE NOCASE, which the BINARY
             -- index above cannot serve (deck.rs still does a BINARY `genre = ?`).
             CREATE INDEX IF NOT EXISTS idx_catalog_genre_nocase ON anilist_catalog_genres(genre COLLATE NOCASE);
             CREATE INDEX IF NOT EXISTS idx_catalog_tags_tag_nocase ON anilist_catalog_tags(tag COLLATE NOCASE);
             CREATE INDEX IF NOT EXISTS idx_catalog_relations_related ON anilist_catalog_relations(related_id);",
        )?;
        // series.completion_reconciled: apply-once guard for
        // `reconcile_completion_across_sites`'s airing-zero-progress branch.
        // Before this column existed, "0 episodes seen on this row" was the
        // only signal it used to decide "never watched here, auto-catch-up" —
        // indistinguishable from a user who deliberately un-marked every
        // episode back to zero on purpose. Every refresh() re-ran the
        // reconcile, so a manual reset kept getting silently re-completed on
        // the very next refresh. Now the reconcile only ever acts on a row
        // once (whichever way it resolves — auto-caught-up, real progress
        // left alone, or flagged watched_externally), then never touches it
        // again regardless of what the user does to it afterwards.
        ensure_column(&self.conn, "series", "completion_reconciled", "INTEGER NOT NULL DEFAULT 0")?;
        // series.sync_watermark_applied: the same apply-once problem as
        // completion_reconciled, for `sync_seen_progress_across_sites`. That
        // sync raises a followed row's watermark to match its highest-watermark
        // canonical twin on every refresh — a live snapshot comparison with no
        // memory, so a row the user just manually walked back down (a genuine
        // un-mark) looked identical to "never caught up" and got silently
        // re-raised back to the twin's watermark on the very next refresh.
        // This remembers the watermark the sync itself last set/observed for a
        // row: a live watermark that dropped *below* it means something rolled
        // it back on purpose since, and the sync leaves it alone instead of
        // re-raising — while still resuming normal catch-up once the user
        // shows real forward progress past that point again.
        ensure_column(&self.conn, "series", "sync_watermark_applied", "INTEGER")?;
        // series.sync_rollback_active: `sync_watermark_applied` alone can't
        // tell "still sitting at the watermark I rolled back to" apart from
        // "never rolled back, just haven't needed a push yet" once the
        // rollback cycle above resyncs `sync_watermark_applied` down to the
        // row's own (lower) watermark — both look identical on the next
        // sync (own watermark == applied), and the cascade fired anyway,
        // undoing the rollback one launch later. This flag is set the
        // moment a rollback is first detected and only cleared once the
        // row's own watermark rises past where it stood at that moment —
        // at which point normal cross-site catch-up resumes immediately,
        // even if it hasn't reached the old ceiling yet.
        ensure_column(&self.conn, "series", "sync_rollback_active", "INTEGER NOT NULL DEFAULT 0")?;
        // series.follow_declined_at: the app had no memory of "the user does
        // not want this show followed" — only of "is it followed right now".
        // Two separate mechanisms re-derive a follow from a sibling row with
        // no way to check that: cross-site carry-over (`carry_follow`, a
        // fuzzy title match against another site's still-followed row) and
        // the canonical-library auto-import. Both fire on the very next
        // airing rescan, so unfollowing a show that has a fuzzy-matched
        // sibling elsewhere (confirmed live: two different AniList seasons
        // of the same show, matched via score()'s season-blind
        // same_franchise floor) got silently re-followed — and its old
        // carried watermark re-cascaded seen — one scan later. Stamped by
        // `set_followed_canonical`'s unfollow path on exactly the rows it
        // clears `followed` on, cleared again the moment any of those rows
        // is explicitly re-followed. `carry_follow` refuses to touch a row
        // with this set.
        ensure_column(&self.conn, "series", "follow_declined_at", "TEXT")?;

        // Remembered failures, so a dead page or image is not retried on
        // every refresh (each costs seconds of WebView2/network timeouts).
        // `last_fetch_failed_at`: the episode-list fetch failed (every
        // mirror errored or parsed empty, e.g. a 404); cleared by the next
        // successful fetch. `cover_failed_*`: the cover URL that failed, when,
        // and how many times in a row — a new URL from the site resets it.
        ensure_column(&self.conn, "series", "last_fetch_failed_at", "TEXT")?;
        ensure_column(&self.conn, "series", "cover_failed_url", "TEXT")?;
        ensure_column(&self.conn, "series", "cover_failed_at", "TEXT")?;
        ensure_column(&self.conn, "series", "cover_fail_count", "INTEGER NOT NULL DEFAULT 0")?;

        // Series detail view. `series.synopsis`: the site's own synopsis
        // (usually Spanish), captured whenever its page is parsed anyway.
        // `anilist_media_extras`: on-demand cache of AniList's description
        // and full relation list (JSON) per title, kept out of
        // `anilist_catalog` so a catalog upsert never has to preserve it.
        ensure_column(&self.conn, "series", "synopsis", "TEXT")?;
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS anilist_media_extras (
                anilist_id INTEGER PRIMARY KEY,
                description TEXT,
                relations_json TEXT NOT NULL DEFAULT '[]',
                fetched_at INTEGER NOT NULL
            );",
        )?;
        // Trailer reference as JSON. SQL NULL = never asked (an old row, so
        // the next open refetches); the string "null" = asked, none found.
        ensure_column(&self.conn, "anilist_media_extras", "trailer_json", "TEXT")?;

        // One-shot: `sync_seen_progress_across_sites` used to stamp
        // `sync_watermark_applied` with the requested cross-site ceiling
        // instead of what a cascade could actually reach on a row whose own
        // episode set didn't extend that far — which then read as a
        // rollback nobody performed and permanently suppressed real
        // cross-site catch-up for that row (confirmed live: 162 of 438
        // followed rows in one real library). The fix stops new false
        // latches, but can't retroactively tell a real rollback apart from
        // one of these stale false ones by the data alone, so this clears
        // every latch once: worst case a genuinely-rolled-back row needs one
        // more manual un-mark to be detected again: best case this revives
        // cross-site sync for a large share of already-affected libraries.
        if self.get_setting("sync_rollback_active_reset_v1")?.is_none() {
            self.conn.execute("UPDATE series SET sync_rollback_active=0", [])?;
            self.set_setting("sync_rollback_active_reset_v1", "1")?;
        }

        // Site-agnostic library (docs/cross-site-library-investigation.md,
        // option C). Identity is canonical (AniList id, else normalized title),
        // so the same show followed on two sites is one entry and a site outage
        // never strands your library. Progress is a single seen-watermark,
        // which is lossless because watching is gap-free.
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS anilist_search_misses (
                norm_title TEXT PRIMARY KEY,
                tried_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS library (
                id INTEGER PRIMARY KEY,
                canon_key TEXT NOT NULL UNIQUE,
                anilist_id INTEGER,
                display_title TEXT NOT NULL,
                followed INTEGER NOT NULL DEFAULT 0,
                backlog_status TEXT,
                watched_externally INTEGER NOT NULL DEFAULT 0,
                seen_watermark INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS sync_base (
                canon_key TEXT PRIMARY KEY,
                merged TEXT NOT NULL,
                observed TEXT NOT NULL
            );",
        )?;

        // Manga (see db/manga.rs). Reading is keyed by chapter number because one
        // chapter arrives once per language and scanlation group.
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS manga (
                id INTEGER PRIMARY KEY,
                anilist_id INTEGER NOT NULL UNIQUE,
                mangadex_id TEXT,
                title TEXT NOT NULL,
                title_native TEXT,
                cover_url TEXT,
                country TEXT,
                status TEXT,
                followed INTEGER NOT NULL DEFAULT 0,
                followed_at TEXT,
                last_checked_at INTEGER,
                last_fetch_failed_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS manga_chapters (
                id INTEGER PRIMARY KEY,
                manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
                number TEXT NOT NULL,
                language TEXT NOT NULL,
                source TEXT NOT NULL,
                source_chapter_id TEXT NOT NULL,
                group_name TEXT,
                external_url TEXT,
                published_at INTEGER,
                UNIQUE (source, source_chapter_id)
            );
            CREATE INDEX IF NOT EXISTS idx_manga_chapters_manga ON manga_chapters(manga_id, number);
            CREATE TABLE IF NOT EXISTS manga_progress (
                manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
                number TEXT NOT NULL,
                read_at TEXT,
                last_page INTEGER,
                PRIMARY KEY (manga_id, number)
            );",
        )?;
        // Library status (reading|planned|completed|paused|dropped) and the AniList
        // genre names as a JSON array. Existing rows read as 'reading' / '[]'.
        // `format` is AniList's MediaFormat (MANGA, NOVEL, ONE_SHOT), NULL until filled.
        ensure_column(&self.conn, "manga", "reading_status", "TEXT NOT NULL DEFAULT 'reading'")?;
        ensure_column(&self.conn, "manga", "genres", "TEXT NOT NULL DEFAULT '[]'")?;
        ensure_column(&self.conn, "manga", "format", "TEXT")?;
        // Set once AniList has answered for genres and format, even with nothing.
        ensure_column(&self.conn, "manga", "details_checked_at", "TEXT")?;
        // `user` | `backfill`; NULL = unknown (rows from before this column), never counted in stats.
        ensure_column(&self.conn, "manga_progress", "via", "TEXT")?;
        // Chapter sources besides MangaDex: which entry each title is there (see
        // db/manga_sources.rs). `search_titles` is the JSON list of AniList titles and synonyms.
        ensure_column(&self.conn, "manga", "search_titles", "TEXT")?;
        // Light novels have no chapter source: progress is a counter in volumes or chapters.
        // `novel_unit` is 'volume' | 'chapter', NULL = chosen from the AniList totals;
        // `novel_volumes` / `novel_chapters` are those totals (NULL when AniList has none).
        ensure_column(&self.conn, "manga", "novel_read", "INTEGER NOT NULL DEFAULT 0")?;
        ensure_column(&self.conn, "manga", "novel_unit", "TEXT")?;
        ensure_column(&self.conn, "manga", "novel_volumes", "INTEGER")?;
        ensure_column(&self.conn, "manga", "novel_chapters", "INTEGER")?;
        // One row per change of the counter (`delta` can be negative for an undo or a lower
        // number typed), so statistics can count what was read per day.
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS manga_novel_log (
                manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
                at TEXT NOT NULL DEFAULT (datetime('now')),
                delta INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_manga_novel_log ON manga_novel_log(manga_id, at);",
        )?;
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS manga_source_links (
                manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
                source TEXT NOT NULL,
                source_manga_id TEXT,
                searched_at INTEGER,
                blocked INTEGER NOT NULL DEFAULT 0,
                last_failed_at INTEGER,
                PRIMARY KEY (manga_id, source)
            );",
        )?;
        // 1 when the user picked this source's entry by hand: the automatic rules (forget on
        // 404, the one-shot check) never override it.
        ensure_column(&self.conn, "manga_source_links", "manual", "INTEGER NOT NULL DEFAULT 0")?;
        // Reading light novels in the app (db/novel_reading.rs): which entry of each text
        // source a novel is, the cached chapter lists, and a mark per chapter number read.
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS novel_source_links (
                manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
                source TEXT NOT NULL,
                source_novel_id TEXT,
                searched_at INTEGER,
                blocked INTEGER NOT NULL DEFAULT 0,
                last_failed_at INTEGER,
                manual INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (manga_id, source)
            );
            CREATE INDEX IF NOT EXISTS idx_novel_source_links_entry ON novel_source_links(source, source_novel_id);
            CREATE TABLE IF NOT EXISTS novel_chapters (
                manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
                source TEXT NOT NULL,
                source_chapter_id TEXT NOT NULL,
                number TEXT NOT NULL,
                number_sort REAL NOT NULL,
                position INTEGER NOT NULL,
                title TEXT,
                volume TEXT,
                language TEXT NOT NULL,
                published_at INTEGER,
                PRIMARY KEY (manga_id, source, source_chapter_id)
            );
            CREATE INDEX IF NOT EXISTS idx_novel_chapters_order ON novel_chapters(manga_id, number_sort);
            CREATE TABLE IF NOT EXISTS novel_chapter_read (
                manga_id INTEGER NOT NULL REFERENCES manga(id) ON DELETE CASCADE,
                number TEXT NOT NULL,
                read_at TEXT NOT NULL DEFAULT (datetime('now')),
                PRIMARY KEY (manga_id, number)
            );",
        )?;
        // The user's own state, score and note (plan 2026-12-11-watch-states-and-scores).
        // `series.watch_status` is 'watching' | 'planned' | 'completed' | 'paused' | 'dropped',
        // NULL = derived at read time (followed = watching, "Ya lo vi" = completed, backlog = planned);
        // it is written for every row of the show's group, never only the active site's.
        // `user_score` is 0-10 in half steps, NULL = no score; `user_note` is free text (<= 2000 chars).
        ensure_column(&self.conn, "series", "watch_status", "TEXT")?;
        ensure_column(&self.conn, "series", "user_score", "REAL")?;
        ensure_column(&self.conn, "series", "user_note", "TEXT")?;
        ensure_column(&self.conn, "manga", "user_score", "REAL")?;
        ensure_column(&self.conn, "manga", "user_note", "TEXT")?;
        // What the statistics show and only AniList knows (db/manga_facts.rs), filled in the
        // background. `tags` and `authors` are JSON arrays of names; `chapters_total` is
        // AniList's count for a finished title. NULL = not asked yet, or AniList has none.
        ensure_column(&self.conn, "manga", "tags", "TEXT")?;
        ensure_column(&self.conn, "manga", "authors", "TEXT")?;
        ensure_column(&self.conn, "manga", "start_year", "INTEGER")?;
        ensure_column(&self.conn, "manga", "popularity", "INTEGER")?;
        ensure_column(&self.conn, "manga", "chapters_total", "INTEGER")?;
        ensure_column(&self.conn, "manga", "facts_checked_at", "TEXT")?;
        // Reading activity per day (statistics) without scanning every read mark.
        self.conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_manga_progress_user_read ON manga_progress(read_at) WHERE via='user';",
        )?;

        // One-time repair for the episode-duplication bug. The target sites
        // occasionally move to a new domain (e.g. wwv.animeytx.net began
        // 301-ing to animeyt.cc, with a different URL path shape). Episodes
        // were de-duplicated on their *full URL*, so a domain change made every
        // episode look new: the scan re-inserted a second, unseen copy of every
        // episode — doubling watched series into half-seen/half-unseen and
        // flooding the pending queue with hundreds of bogus episodes.
        //
        // This collapses each (series_id, number) group back to a single row,
        // keeping "seen" if *any* copy in the group was seen (so watched
        // progress is never lost), and keeping the lowest-id row as the
        // survivor. The scan path de-duplicates by number (not URL), so the
        // original domain-change trigger can't recur; the next scan refreshes
        // the survivor's URL to the current domain.
        //
        // It used to be gated behind a one-shot settings flag, which meant a
        // database that grew duplicates *after* that first run — a re-labelled
        // episode number, another domain change, a half-applied restore — kept
        // them forever, with the only cleanup permanently disabled. The query
        // is fully idempotent (on already-deduplicated data the UPDATE re-sets
        // seen rows to seen and the DELETE matches nothing), so the correct gate
        // is "are there any duplicates right now", not "has this ever run". The
        // probe is a single grouped scan of a table that holds thousands of
        // rows, and on the overwhelmingly common no-duplicates path it is the
        // only work done. The old flag is left in place, unread, so a
        // downgrade to an older build still finds it and doesn't re-run.
        let duplicate_groups: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM (
               SELECT 1 FROM episodes GROUP BY series_id, number HAVING COUNT(*) > 1
             )",
            [],
            |r| r.get(0),
        )?;
        if duplicate_groups > 0 {
            eprintln!("[db] collapsing {duplicate_groups} duplicated episode number group(s)");
            self.conn.execute_batch(
                "UPDATE episodes SET seen = 1,
                   seen_at = COALESCE(
                     seen_at,
                     (SELECT MIN(d.seen_at) FROM episodes d
                      WHERE d.series_id = episodes.series_id AND d.number = episodes.number
                        AND d.seen = 1 AND d.seen_at IS NOT NULL),
                     datetime('now')
                   )
                   WHERE id IN (
                     SELECT MIN(id) FROM episodes GROUP BY series_id, number
                     HAVING COUNT(*) > 1 AND MAX(seen) = 1
                   );
                 UPDATE episodes SET
                   download_path = (
                     SELECT d.download_path FROM episodes d
                     WHERE d.series_id = episodes.series_id AND d.number = episodes.number
                       AND (d.download_path IS NOT NULL OR d.download_status IS NOT NULL)
                     ORDER BY (d.download_path IS NOT NULL) DESC, d.id ASC LIMIT 1
                   ),
                   download_status = (
                     SELECT d.download_status FROM episodes d
                     WHERE d.series_id = episodes.series_id AND d.number = episodes.number
                       AND (d.download_path IS NOT NULL OR d.download_status IS NOT NULL)
                     ORDER BY (d.download_path IS NOT NULL) DESC, d.id ASC LIMIT 1
                   )
                   WHERE id IN (
                     SELECT MIN(id) FROM episodes GROUP BY series_id, number
                   )
                   AND download_path IS NULL
                   AND EXISTS (
                     SELECT 1 FROM episodes d
                     WHERE d.series_id = episodes.series_id AND d.number = episodes.number
                       AND (d.download_path IS NOT NULL OR d.download_status IS NOT NULL)
                   );
                 DELETE FROM episodes WHERE id NOT IN (
                   SELECT MIN(id) FROM episodes GROUP BY series_id, number
                 );",
            )?;
        }
        if self.get_setting("episode_dedup_by_number_v1")?.is_none() {
            self.set_setting("episode_dedup_by_number_v1", "1")?;
        }

        // Rebuild the canonical library projection from the current per-site
        // follows. Cheap (hundreds of rows) and idempotent, so running it on
        // every open keeps it in sync while `series` is still the source of
        // truth (phase 1); a later phase makes `library` authoritative and
        // gates this.
        self.sync_library_from_series()?;

        // Push canonical completion back down to the per-site rows: a show
        // marked "Ya lo vi" on one site was being left as followed-but-unwatched
        // on another (a cross-site carry propagated the follow but not the
        // completion), flooding Pendientes with episodes already watched. Runs
        // on every open so the fix applies to existing data and stays applied.
        self.reconcile_completion_across_sites()?;

        Ok(())
    }

    /// Write a consistent single-file copy of the whole database using
    /// SQLite's `VACUUM INTO` — safe to read even with this connection open
    /// (unlike copying the file bytes, which can catch a torn WAL/journal).
    pub fn snapshot_to(&self, path: &str) -> Result<()> {
        // VACUUM INTO refuses to overwrite an existing file.
        let _ = std::fs::remove_file(path);
        self.conn.execute("VACUUM INTO ?1", [path])?;
        Ok(())
    }
}

mod export;
pub mod watch_dates;
mod web_cache;
mod import;
pub use import::ImportReport;
mod starter;
pub use starter::{build_sagas, match_lines, search_sagas, StarterCache, StarterEra, StarterSaga};
mod sources;
mod settings;
mod episodes;
pub(crate) mod manga;
pub(crate) mod manga_novels;
mod manga_facts;
pub use manga_facts::MangaFacts;
mod manga_sources;
pub use manga_sources::SourceLink;
mod recap;
pub(crate) mod manga_stats;
pub(crate) mod novel_reading;
pub(crate) mod reading_downloads;
mod catalog;
pub(crate) mod extras;
pub(crate) mod finished_show;
pub(crate) mod stats;
mod airing;
mod series;
pub(crate) mod watch_state;
pub(crate) mod scores;
pub(crate) mod library;
pub(crate) mod episode_align;
pub mod sync_state;

pub use series::SwipeHistoryRow;
#[cfg(test)]
pub use series::Carried;
pub use catalog::{CatalogAiringMeta, CatalogFilter, SeriesBannerScore};
pub use episodes::{SearchContext, SeenMarks};
pub use airing::{EpisodeSourceCandidate, PendingSort};
pub(crate) use airing::is_csp_displayable_cover;
pub(crate) use episodes::parse_ep_number;
pub use stats::SignatureCounts;

#[cfg(test)]
pub(crate) mod test_support;

#[cfg(test)]
mod tests {
    use super::*;
    use super::test_support::*;
    use super::stats::franchise_key;

    #[test]
    fn animeytx_old_domain_is_migrated_to_animeyt_cc_once() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeYT", "https://wwv.animeytx.net", "animeytx").unwrap();
        let other = db.upsert_source("TioAnime", "https://tioanime.com", "tioanime").unwrap();
        let mk = |slug: &str, url: &str| crate::models::Series {
            id: 0, slug: slug.into(), title: slug.into(), url: url.into(),
            cover_url: None, is_airing: true, followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let sid = db.upsert_series(src, &mk("baki", "https://wwv.animeytx.net/tv/baki/")).unwrap();
        let tid = db.upsert_series(other, &mk("baki-t", "https://tioanime.com/anime/baki")).unwrap();
        db.set_setting("mirror_urls:animeytx", "https://wwv.animeytx.net
https://other.example").unwrap();

        db.migrate_animeytx_domain().unwrap();

        assert_eq!(db.get_source_base_url(src).unwrap().as_deref(), Some("https://animeyt.cc"));
        assert_eq!(db.get_series_url(sid).unwrap().as_deref(), Some("https://animeyt.cc/tv/baki/"));
        assert_eq!(db.get_series_url(tid).unwrap().as_deref(), Some("https://tioanime.com/anime/baki"), "other sites untouched");
        assert_eq!(
            db.get_setting("mirror_urls:animeytx").unwrap().as_deref(),
            Some("https://animeyt.cc
https://other.example")
        );
        // idempotent
        db.migrate_animeytx_domain().unwrap();
        assert_eq!(db.get_series_url(sid).unwrap().as_deref(), Some("https://animeyt.cc/tv/baki/"));
    }

    #[test]
    fn open_adds_watch_state_score_and_note_columns_empty() {
        let dir = std::env::temp_dir().join(format!("aot-watch-cols-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("db.sqlite");
        let path = path.to_str().unwrap();
        let _ = std::fs::remove_file(path);
        {
            let db = Db::open(path).unwrap();
            let src = db.upsert_source("AnimeYT", "https://animeyt.cc", "animeytx").unwrap();
            db.upsert_series(src, &crate::models::Series {
                id: 0, slug: "x".into(), title: "X".into(), url: "https://animeyt.cc/tv/x/".into(),
                cover_url: None, is_airing: true, followed: true, next_episode_at: None, site_episode_count: None,
                next_episode_estimated: false,
            }).unwrap();
        }
        // Opening an existing database again must be a no-op for the new columns.
        let db = Db::open(path).unwrap();
        let (status, score, note): (Option<String>, Option<f64>, Option<String>) = db
            .conn
            .query_row("SELECT watch_status, user_score, user_note FROM series", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap();
        assert_eq!((status, score, note), (None, None, None), "existing rows stay derived, unscored");
        let manga_cols: i64 = db
            .conn
            .query_row(
                "SELECT count(*) FROM pragma_table_info('manga') WHERE name IN ('user_score','user_note')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(manga_cols, 2);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_creates_schema() {
        let db = Db::open(":memory:").unwrap();
        let count: i64 = db
            .conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('sources','series','episodes','settings','series_genres')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 5);
    }

    #[test]
    fn series_table_has_backlog_status_and_kind_columns() {
        let db = Db::open(":memory:").unwrap();
        let mut stmt = db.conn.prepare("PRAGMA table_info(series)").unwrap();
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(cols.contains(&"backlog_status".to_string()));
        assert!(cols.contains(&"kind".to_string()));
    }

    #[test]
    fn migration_is_idempotent_on_an_existing_on_disk_db() {
        let path = std::env::temp_dir().join(format!("aot_migration_test_{}.sqlite", std::process::id()));
        let path_str = path.to_str().unwrap();
        let _ = std::fs::remove_file(&path);
        {
            Db::open(path_str).unwrap();
        }
        // Second open must not error even though backlog_status/kind/series_genres
        // already exist from the first open (ALTER TABLE ADD COLUMN errors if run
        // twice unguarded).
        let db = Db::open(path_str).unwrap();
        let count: i64 = db
            .conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='series_genres'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        let tags_count: i64 = db
            .conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='anilist_catalog_tags'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tags_count, 1);

        let mut stmt = db.conn.prepare("PRAGMA table_info(anilist_catalog)").unwrap();
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(cols.contains(&"next_airing_at".to_string()));
        assert!(cols.contains(&"next_episode".to_string()));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn anilist_id_is_backfilled_from_synthetic_slug_on_migration() {
        let path = std::env::temp_dir().join(format!("aot_anilist_id_migration_test_{}.sqlite", std::process::id()));
        let path_str = path.to_str().unwrap();
        let _ = std::fs::remove_file(&path);
        {
            let db = Db::open(path_str).unwrap();
            let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
            // Simulate a pre-migration row: slug carries the anilist id but
            // the anilist_id column (added by this migration) is unset.
            let s = crate::models::Series {
                id: 0, slug: "anilist-777".into(), title: "Legacy".into(),
                url: "u".into(), cover_url: None, is_airing: false, followed: false, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
            };
            db.upsert_series(src, &s).unwrap();
        }
        // Re-opening re-runs init_schema/migration on the same on-disk DB.
        let db = Db::open(path_str).unwrap();
        let anilist_id: Option<i64> = db
            .conn
            .query_row("SELECT anilist_id FROM series WHERE slug='anilist-777'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(anilist_id, Some(777));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn duplicate_episodes_from_a_domain_change_are_collapsed_keeping_seen() {
        let path = std::env::temp_dir()
            .join(format!("aot_ep_dedup_migration_test_{}.sqlite", std::process::id()));
        let path_str = path.to_str().unwrap();
        let _ = std::fs::remove_file(&path);
        let sid;
        {
            let db = Db::open(path_str).unwrap();
            let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
            sid = db.upsert_series(src, &mk_airing("x", "X", None)).unwrap();
            let ep = |number: &str, url: &str, seen: bool| crate::models::Episode {
                id: 0, series_id: sid, number: number.into(), title: None,
                url: url.into(), released_at: None, seen, download_path: None, download_status: None,
            };
            // The bug's exact shape: episode 1 seen on the old domain, then a
            // second unseen copy on the new domain; episode 2 unseen on both.
            db.insert_episode(&ep("1", "https://wwv.animeytx.net/anime/x-capitulo-1/", true)).unwrap();
            db.insert_episode(&ep("1", "https://animeyt.cc/999/anime/x-capitulo-1/", false)).unwrap();
            db.insert_episode(&ep("2", "https://wwv.animeytx.net/anime/x-capitulo-2/", false)).unwrap();
            db.insert_episode(&ep("2", "https://animeyt.cc/998/anime/x-capitulo-2/", false)).unwrap();
            // Clear the one-time flag so re-opening re-runs the dedup migration.
            db.conn
                .execute("DELETE FROM settings WHERE key='episode_dedup_by_number_v1'", [])
                .unwrap();
        }
        let db = Db::open(path_str).unwrap();
        let mut stmt = db
            .conn
            .prepare("SELECT number, seen FROM episodes WHERE series_id=?1 ORDER BY number")
            .unwrap();
        let rows: Vec<(String, i64)> = stmt
            .query_map([sid], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        // One row per episode; episode 1 stays seen, episode 2 stays unseen.
        assert_eq!(rows, vec![("1".to_string(), 1), ("2".to_string(), 0)]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn duplicate_episodes_migration_preserves_seen_at_and_downloads_when_survivor_unseen() {
        let path = std::env::temp_dir()
            .join(format!("aot_ep_dedup_preserve_test_{}.sqlite", std::process::id()));
        let path_str = path.to_str().unwrap();
        let _ = std::fs::remove_file(&path);
        let sid;
        {
            let db = Db::open(path_str).unwrap();
            let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
            sid = db.upsert_series(src, &mk_airing("x", "X", None)).unwrap();

            // Survivor (lowest id): unseen, no seen_at, no download info
            db.insert_episode(&crate::models::Episode {
                id: 0,
                series_id: sid,
                number: "1".into(),
                title: None,
                url: "https://old.example/x-1/".into(),
                released_at: None,
                seen: false,
                download_path: None,
                download_status: None,
            }).unwrap();

            // Duplicate copy (higher id): seen with real timestamp and downloaded video
            let (ep2_id, _) = db.insert_episode(&crate::models::Episode {
                id: 0,
                series_id: sid,
                number: "1".into(),
                title: None,
                url: "https://new.example/x-1/".into(),
                released_at: None,
                seen: true,
                download_path: Some("C:/downloads/x-1.mp4".into()),
                download_status: Some("downloaded".into()),
            }).unwrap();

            db.conn
                .execute(
                    "UPDATE episodes SET seen_at = '2026-01-03 10:00:00' WHERE id = ?1",
                    [ep2_id],
                )
                .unwrap();
            // insert_episode does not write the download columns.
            db.set_download_status(ep2_id, "downloaded", Some("C:/downloads/x-1.mp4")).unwrap();
        }

        // Re-open: dedup migration runs
        let db = Db::open(path_str).unwrap();
        let mut stmt = db
            .conn
            .prepare("SELECT number, seen, seen_at, download_path, download_status FROM episodes WHERE series_id=?1")
            .unwrap();
        struct EpCheck {
            number: String,
            seen: i64,
            seen_at: Option<String>,
            download_path: Option<String>,
            download_status: Option<String>,
        }
        let rows: Vec<EpCheck> = stmt
            .query_map([sid], |r| {
                Ok(EpCheck {
                    number: r.get(0)?,
                    seen: r.get(1)?,
                    seen_at: r.get(2)?,
                    download_path: r.get(3)?,
                    download_status: r.get(4)?,
                })
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();

        assert_eq!(rows.len(), 1, "exactly one collapsed row remains");
        assert_eq!(rows[0].number, "1");
        assert_eq!(rows[0].seen, 1, "survivor kept seen progress");
        assert_eq!(
            rows[0].seen_at.as_deref(),
            Some("2026-01-03 10:00:00"),
            "survivor inherited the real seen_at timestamp from the seen duplicate"
        );
        assert_eq!(
            rows[0].download_path.as_deref(),
            Some("C:/downloads/x-1.mp4"),
            "survivor preserved the download path"
        );
        assert_eq!(
            rows[0].download_status.as_deref(),
            Some("downloaded"),
            "survivor preserved the download status"
        );

        let _ = std::fs::remove_file(&path);
    }

    /// Duplicates that appear AFTER the first run are cleaned up too. The
    /// one-shot settings flag used to disable the only repair path for the life
    /// of the database, so a later re-labelled episode number or domain change
    /// left the duplicates in place permanently. Note this test never clears
    /// `episode_dedup_by_number_v1` — the whole point is that the flag no
    /// longer gates the cleanup.
    #[test]
    fn duplicates_appearing_after_the_first_run_are_still_collapsed() {
        let path = std::env::temp_dir()
            .join(format!("aot_ep_dedup_rerun_test_{}.sqlite", std::process::id()));
        let path_str = path.to_str().unwrap();
        let _ = std::fs::remove_file(&path);
        let sid;
        {
            // First open: schema created, the dedup marker gets written.
            let db = Db::open(path_str).unwrap();
            let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
            sid = db.upsert_series(src, &mk_airing("x", "X", None)).unwrap();
            assert!(
                db.get_setting("episode_dedup_by_number_v1").unwrap().is_some(),
                "sanity: the legacy one-shot marker is set on the first open"
            );
        }
        {
            // A later domain change duplicates episode 1 (seen on the old
            // domain, unseen on the new one) — exactly the original bug's
            // shape, only happening after the marker already exists.
            let db = Db::open(path_str).unwrap();
            let ep = |url: &str, seen: bool| crate::models::Episode {
                id: 0, series_id: sid, number: "1".into(), title: None,
                url: url.into(), released_at: None, seen, download_path: None, download_status: None,
            };
            db.insert_episode(&ep("https://old.example/x-capitulo-1/", true)).unwrap();
            db.insert_episode(&ep("https://new.example/x-capitulo-1/", false)).unwrap();
        }
        let db = Db::open(path_str).unwrap();
        let rows: Vec<(String, i64)> = db
            .conn
            .prepare("SELECT number, seen FROM episodes WHERE series_id=?1")
            .unwrap()
            .query_map([sid], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(rows, vec![("1".to_string(), 1)], "collapsed to one row, still seen");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn collapsing_one_duplicate_does_not_date_the_other_undated_marks() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("A", "https://a.test", "animeytx").unwrap();
        let sid = db.upsert_series(src, &crate::db::test_support::mk_airing("x", "X", None)).unwrap();
        for (number, url) in [("1", "a"), ("2", "b"), ("2", "c")] {
            db.conn
                .execute("INSERT INTO episodes(series_id, number, url, seen) VALUES (?1, ?2, ?3, 1)", (sid, number, url))
                .unwrap();
        }
        db.init_schema().unwrap();
        let count = |sql: &str| db.conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM episodes"), 2);
        assert_eq!(count("SELECT COUNT(*) FROM episodes WHERE number='1' AND seen_at IS NULL"), 1);
    }

    /// …and the cleanup is a genuine no-op when there is nothing to collapse:
    /// re-opening a healthy database must not touch episode rows (in
    /// particular, must not flip an unseen episode to seen).
    #[test]
    fn dedup_pass_is_a_no_op_on_a_healthy_database() {
        let path = std::env::temp_dir()
            .join(format!("aot_ep_dedup_noop_test_{}.sqlite", std::process::id()));
        let path_str = path.to_str().unwrap();
        let _ = std::fs::remove_file(&path);
        let sid;
        {
            let db = Db::open(path_str).unwrap();
            let src = db.upsert_source("AnimeYT", "b", "animeytx").unwrap();
            sid = db.upsert_series(src, &mk_airing("x", "X", None)).unwrap();
            insert_eps_seen_up_to(&db, sid, 4, 2);
        }
        let db = Db::open(path_str).unwrap();
        let eps = db.list_series_episodes(sid).unwrap();
        assert_eq!(eps.len(), 4, "no rows deleted");
        assert_eq!(
            eps.iter().filter(|e| e.seen).count(),
            2,
            "seen state untouched — 3 and 4 must stay unseen"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn followed_titles_with_watermark_excludes_active_source_and_computes_seen_high_water() {
        let db = Db::open(":memory:").unwrap();
        let src_a = db.upsert_source("A", "a", "animeytx").unwrap();
        let src_b = db.upsert_source("B", "b", "tioanime").unwrap();

        // src_a: one followed with eps 1..5 seen up to 3, one followed with a
        // recap row + nothing seen, and one UN-followed (must be excluded).
        let a1 = db.upsert_series(src_a, &mk_airing("frieren", "Frieren", None)).unwrap();
        db.set_followed(a1, true).unwrap();
        insert_eps_seen_up_to(&db, a1, 5, 3);

        let a2 = db.upsert_series(src_a, &mk_airing("bocchi", "Bocchi the Rock!", None)).unwrap();
        db.set_followed(a2, true).unwrap();
        db.insert_episode(&crate::models::Episode {
            id: 0, series_id: a2, number: "0 | Recap".into(), title: None,
            url: "https://site/a2-recap".into(), released_at: None, seen: false, download_path: None, download_status: None,
        }).unwrap();

        let a3 = db.upsert_series(src_a, &mk_airing("unfollowed", "Unfollowed Show", None)).unwrap();
        let _ = a3;

        // src_b has its own followed series — must NOT come back when we
        // exclude src_b.
        let b1 = db.upsert_series(src_b, &mk_airing("frieren", "Frieren", None)).unwrap();
        db.set_followed(b1, true).unwrap();

        let mut got = db.followed_titles_with_watermark(src_b).unwrap();
        got.sort();
        assert_eq!(
            got,
            vec![("Bocchi the Rock!".to_string(), Carried::Row(0), None), ("Frieren".to_string(), Carried::Row(3), None)]
        );
    }

    #[test]
    fn franchise_key_collapses_seasons_and_parts() {
        // Season suffix collapses onto the base.
        assert_eq!(
            franchise_key("Tensei shitara Slime Datta Ken Temporada 4"),
            franchise_key("Tensei shitara Slime Datta Ken")
        );
        // Roman-numeral season collapses onto the base.
        assert_eq!(franchise_key("Overlord IV"), franchise_key("Overlord"));
        // English "Season N" and "Nth Season" both collapse.
        assert_eq!(franchise_key("Vinland Saga Season 2"), franchise_key("Vinland Saga"));
        assert_eq!(franchise_key("Bocchi the Rock! 2nd Season"), franchise_key("Bocchi the Rock!"));
    }

    #[test]
    fn snapshot_to_produces_valid_sqlite() {
        let db = Db::open(":memory:").unwrap();
        let dir = std::env::temp_dir();
        let out = dir.join(format!("aot_snap_{}.sqlite", std::process::id()));
        db.snapshot_to(out.to_str().unwrap()).unwrap();
        // Re-open the snapshot and integrity-check it.
        let conn = rusqlite::Connection::open(&out).unwrap();
        let ok: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
        assert_eq!(ok, "ok");
        let has_sources: i64 = conn
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='sources'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(has_sources, 1);
        drop(conn);
        std::fs::remove_file(&out).ok();
    }

    #[test]
    fn animeflv_old_domain_is_migrated_to_the_new_site_once() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("AnimeFLV", "https://www4.animeflv.net", "animeflv").unwrap();
        let other = db.upsert_source("TioAnime", "https://tioanime.com", "tioanime").unwrap();
        let mk = |slug: &str, url: &str| crate::models::Series {
            id: 0, slug: slug.into(), title: slug.into(), url: url.into(),
            cover_url: None, is_airing: true, followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let sid = db.upsert_series(src, &mk("dungeon-meshi", "https://www4.animeflv.net/anime/dungeon-meshi")).unwrap();
        let tid = db.upsert_series(other, &mk("dungeon-meshi-t", "https://tioanime.com/anime/dungeon-meshi")).unwrap();
        db.set_setting("mirror_urls:animeflv", "https://www4.animeflv.net
https://other.example").unwrap();

        db.migrate_animeflv_domain().unwrap();

        assert_eq!(db.get_source_base_url(src).unwrap().as_deref(), Some("https://animeflv.or.at"));
        assert_eq!(db.get_series_url(sid).unwrap().as_deref(), Some("https://animeflv.or.at/anime/dungeon-meshi"));
        assert_eq!(db.get_series_url(tid).unwrap().as_deref(), Some("https://tioanime.com/anime/dungeon-meshi"), "other sites untouched");
        assert_eq!(
            db.get_setting("mirror_urls:animeflv").unwrap().as_deref(),
            Some("https://animeflv.or.at
https://other.example")
        );
        db.migrate_animeflv_domain().unwrap();
        assert_eq!(db.get_series_url(sid).unwrap().as_deref(), Some("https://animeflv.or.at/anime/dungeon-meshi"));
    }

    #[test]
    fn aniwaves_parked_domain_moves_to_the_new_one() {
        let db = Db::open(":memory:").unwrap();
        let src = db.upsert_source("Aniwaves", "https://aniwaves.ru", "aniwaves").unwrap();
        db.set_setting("mirror_urls:aniwaves", "https://aniwaves.ru").unwrap();

        db.migrate_aniwaves_domain().unwrap();
        db.migrate_aniwaves_domain().unwrap();

        assert_eq!(db.get_source_base_url(src).unwrap().as_deref(), Some("https://aniwaves.pro"));
        assert_eq!(db.get_setting("mirror_urls:aniwaves").unwrap().as_deref(), Some("https://aniwaves.pro"));
    }

    #[test]
    fn file_database_enables_wal_and_tuned_pragmas() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("aot_wal_test_{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(path.to_str().unwrap()).unwrap();
        let journal_mode: String = db
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(journal_mode.to_lowercase(), "wal");
        let synchronous: i64 = db
            .conn
            .query_row("PRAGMA synchronous", [], |r| r.get(0))
            .unwrap();
        assert_eq!(synchronous, 1);
        drop(db);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(dir.join(format!("aot_wal_test_{}.sqlite-wal", std::process::id())));
        let _ = std::fs::remove_file(dir.join(format!("aot_wal_test_{}.sqlite-shm", std::process::id())));
    }
}
