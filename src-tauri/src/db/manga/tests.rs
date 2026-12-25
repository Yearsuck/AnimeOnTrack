use super::*;

fn mk_manga(anilist_id: i64, title: &str) -> NewManga {
    NewManga {
        anilist_id,
        title: title.into(),
        title_native: None,
        cover_url: None,
        country: Some("JP".into()),
        status: Some("RELEASING".into()),
    }
}

fn mk_chapter(number: &str, language: &str, source_chapter_id: &str) -> NewChapter {
    NewChapter {
        number: number.into(),
        language: language.into(),
        source: "mangadex".into(),
        source_chapter_id: source_chapter_id.into(),
        group_name: None,
        external_url: None,
        published_at: None,
    }
}

fn followed(db: &Db, numbers: &[&str]) -> i64 {
    let id = db.upsert_manga(&mk_manga(1, "A")).unwrap();
    db.set_manga_followed(id, true).unwrap();
    let chapters: Vec<_> = numbers.iter().map(|n| mk_chapter(n, "es", &format!("c{n}"))).collect();
    db.upsert_manga_chapters(id, &chapters).unwrap();
    id
}

fn pending(db: &Db) -> Vec<(String, i64)> {
    db.pending_manga(&["es".to_string(), "en".to_string()]).unwrap().into_iter().map(|p| (p.next_number, p.unread)).collect()
}

#[test]
fn an_existing_database_gains_the_manga_tables_and_keeps_its_data() {
    let dir = std::env::temp_dir().join(format!("aot-manga-migration-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.sqlite");
    let path = path.to_str().unwrap();
    {
        let db = Db::open(path).unwrap();
        db.set_setting("kept", "yes").unwrap();
        db.conn.execute_batch("DROP TABLE manga_progress; DROP TABLE manga_chapters; DROP TABLE manga;").unwrap();
    }
    let db = Db::open(path).unwrap();
    assert_eq!(db.get_setting("kept").unwrap().as_deref(), Some("yes"));
    db.upsert_manga(&mk_manga(1, "A")).unwrap();
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn upsert_refreshes_metadata_without_unfollowing() {
    let db = Db::open(":memory:").unwrap();
    let id = db.upsert_manga(&mk_manga(1, "A")).unwrap();
    db.set_manga_followed(id, true).unwrap();
    db.set_manga_source_id(id, "dex-1").unwrap();

    assert_eq!(db.upsert_manga(&mk_manga(1, "A, renamed")).unwrap(), id);

    let m = db.get_manga(id).unwrap().unwrap();
    assert_eq!(m.title, "A, renamed");
    assert!(m.followed);
    assert_eq!(m.mangadex_id.as_deref(), Some("dex-1"));
}

#[test]
fn pruning_drops_the_other_ids_of_one_source_and_keeps_progress() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1", "2"]);
    let mut other = mk_chapter("2", "es", "x2");
    other.source = "atsumaru".into();
    db.upsert_manga_chapters(id, &[other]).unwrap();
    db.set_manga_read_cascade(id, "2", true).unwrap();

    assert_eq!(db.prune_manga_chapters(id, "mangadex", &["c1"]).unwrap(), 1);

    let left: Vec<String> = db.list_manga_chapters(id).unwrap().into_iter().map(|c| c.source_chapter_id).collect();
    assert_eq!(left, ["c1", "x2"]);
    assert_eq!(db.read_manga_numbers(id).unwrap(), ["1", "2"]);
}

#[test]
fn only_unseen_chapter_numbers_count_as_new() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1"]);
    let added = db
        .upsert_manga_chapters(id, &[mk_chapter("1", "en", "c1-en"), mk_chapter("2", "es", "c2"), mk_chapter("2", "en", "c2-en")])
        .unwrap();
    assert_eq!(added, 1, "chapter 1 in another language is not new, and chapter 2 counts once");
    assert_eq!(db.list_manga_chapters(id).unwrap().len(), 4);
    assert_eq!(pending(&db), vec![("1".to_string(), 2)]);
}

#[test]
fn marking_a_chapter_read_reads_every_earlier_one_including_decimals() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["9", "10", "10.5", "11"]);

    db.set_manga_read_cascade(id, "10.5", true).unwrap();
    assert_eq!(db.read_manga_numbers(id).unwrap(), vec!["9", "10", "10.5"]);
    assert_eq!(pending(&db), vec![("11".to_string(), 1)]);

    db.set_manga_read_cascade(id, "10", false).unwrap();
    assert_eq!(db.read_manga_numbers(id).unwrap(), vec!["9"]);
    assert_eq!(pending(&db), vec![("10".to_string(), 3)]);
}

#[test]
fn a_starting_chapter_given_before_any_chapter_is_known_still_holds() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &[]);
    db.set_manga_read_cascade(id, "120", true).unwrap();
    db.upsert_manga_chapters(id, &[mk_chapter("119", "es", "a"), mk_chapter("120", "es", "b"), mk_chapter("121", "es", "c")]).unwrap();
    assert_eq!(pending(&db), vec![("121".to_string(), 1)]);
}

#[test]
fn chapters_fetched_below_the_starting_chapter_arrive_read_and_survive_an_unmark() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &[]);
    db.set_manga_read_cascade(id, "120", true).unwrap();
    db.upsert_manga_chapters(id, &[mk_chapter("99", "es", "a"), mk_chapter("100", "es", "b"), mk_chapter("121", "es", "c")]).unwrap();
    assert_eq!(db.read_manga_numbers(id).unwrap(), vec!["99", "100", "120"]);

    db.set_manga_read_cascade(id, "100", false).unwrap();
    assert_eq!(db.read_manga_numbers(id).unwrap(), vec!["99"]);
    assert_eq!(pending(&db), vec![("100".to_string(), 2)]);
}

#[test]
fn the_last_page_is_remembered_without_marking_the_chapter_read() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1", "2"]);
    db.set_manga_last_page(id, "1", 7).unwrap();
    assert_eq!(db.get_manga_last_page(id, "1").unwrap(), Some(7));
    assert!(db.read_manga_numbers(id).unwrap().is_empty());
    assert_eq!(pending(&db), vec![("1".to_string(), 2)]);

    db.set_manga_read_cascade(id, "1", true).unwrap();
    assert_eq!(db.get_manga_last_page(id, "1").unwrap(), Some(7), "reading keeps the page");
}

#[test]
fn unfollowed_manga_are_not_pending() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1"]);
    db.set_manga_followed(id, false).unwrap();
    assert!(db.pending_manga(&["es".to_string()]).unwrap().is_empty());
    assert!(db.followed_manga().unwrap().is_empty());
}

#[test]
fn a_successful_check_clears_the_last_failure() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &[]);
    db.mark_manga_checked(id, 100, false).unwrap();
    assert_eq!(db.get_manga(id).unwrap().unwrap().last_fetch_failed_at, Some(100));
    db.mark_manga_checked(id, 200, true).unwrap();
    let m = db.get_manga(id).unwrap().unwrap();
    assert_eq!((m.last_checked_at, m.last_fetch_failed_at), (Some(200), None));
}

#[test]
fn chapters_and_progress_are_found_by_index() {
    let db = Db::open(":memory:").unwrap();
    for sql in ["SELECT * FROM manga_chapters WHERE manga_id=1", "SELECT * FROM manga_progress WHERE manga_id=1"] {
        let plan: String = db.conn.query_row(&format!("EXPLAIN QUERY PLAN {sql}"), [], |r| r.get(3)).unwrap();
        assert!(plan.contains("USING"), "{plan}");
    }
}

fn langs(l: &[&str]) -> Vec<String> {
    l.iter().map(|s| s.to_string()).collect()
}

#[test]
fn status_defaults_to_reading_validates_and_gates_pending() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1", "2"]);
    assert_eq!(db.get_manga(id).unwrap().unwrap().reading_status, "reading");
    assert!(db.get_manga(id).unwrap().unwrap().genres.is_empty());
    assert_eq!(pending(&db).len(), 1);
    for s in ["planned", "completed", "paused", "dropped"] {
        db.set_manga_status(id, s).unwrap();
        assert!(pending(&db).is_empty(), "{s}");
    }
    assert!(db.set_manga_status(id, "bogus").is_err());
    db.set_manga_status(id, "reading").unwrap();
    assert_eq!(pending(&db).len(), 1);
}

#[test]
fn genres_and_format_round_trip_and_missing_ones_are_listed() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1"]);
    assert_eq!(db.followed_manga_missing_details().unwrap().len(), 1);
    db.set_manga_details(id, &["Action".into(), "Drama".into()], None).unwrap();
    db.set_manga_details(id, &[], Some("NOVEL")).unwrap();
    assert_eq!(db.followed_manga_missing_details().unwrap().len(), 1, "AniList not asked yet");
    db.mark_manga_details_checked(id).unwrap();
    assert_eq!(db.followed_manga_missing_details().unwrap().len(), 1, "titles still missing");
    db.set_manga_search_titles(id, &["A".to_string()]).unwrap();
    let m = db.get_manga(id).unwrap().unwrap();
    assert_eq!(m.genres, ["Action", "Drama"]);
    assert_eq!(m.format.as_deref(), Some("NOVEL"));
    assert!(db.followed_manga_missing_details().unwrap().is_empty());
}

#[test]
fn an_existing_manga_table_gains_status_and_genres() {
    let dir = std::env::temp_dir().join(format!("aot-manga-status-migration-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.sqlite");
    let path = path.to_str().unwrap();
    {
        let db = Db::open(path).unwrap();
        db.conn.execute_batch("DROP TABLE manga_progress; DROP TABLE manga_chapters; DROP TABLE manga;").unwrap();
        db.conn
            .execute_batch(
                "CREATE TABLE manga (id INTEGER PRIMARY KEY, anilist_id INTEGER NOT NULL UNIQUE, mangadex_id TEXT,
                    title TEXT NOT NULL, title_native TEXT, cover_url TEXT, country TEXT, status TEXT,
                    followed INTEGER NOT NULL DEFAULT 0, followed_at TEXT, last_checked_at INTEGER,
                    last_fetch_failed_at INTEGER);
                 INSERT INTO manga (anilist_id, title, followed) VALUES (7, 'Old', 1);",
            )
            .unwrap();
    }
    let db = Db::open(path).unwrap();
    let m = db.followed_manga().unwrap().pop().unwrap();
    assert_eq!((m.reading_status.as_str(), m.genres.len(), m.format), ("reading", 0, None));
    drop(Db::open(path).unwrap()); // idempotent
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn library_counts_are_right_and_respect_languages() {
    let db = Db::open(":memory:").unwrap();
    let a = db.upsert_manga(&mk_manga(1, "A")).unwrap();
    db.set_manga_followed(a, true).unwrap();
    let mut chapters = vec![mk_chapter("1", "es", "a1"), mk_chapter("2", "es", "a2"), mk_chapter("2", "en", "a2en")];
    chapters.push(mk_chapter("3", "es", "a3"));
    chapters.push(mk_chapter("4", "en", "a4"));
    db.upsert_manga_chapters(a, &chapters).unwrap();
    db.set_manga_read_cascade(a, "2", true).unwrap();
    let b = db.upsert_manga(&mk_manga(2, "B")).unwrap();
    db.set_manga_followed(b, true).unwrap();
    let c = db.upsert_manga(&mk_manga(3, "C")).unwrap(); // not followed
    db.upsert_manga_chapters(c, &[mk_chapter("1", "es", "c1")]).unwrap();

    let lib = db.manga_library(&langs(&["es"])).unwrap();
    assert_eq!(lib.len(), 2);
    let item = &lib[0];
    assert_eq!(item.manga.title, "A");
    assert_eq!((item.read_count, item.total, item.unread), (2, 3, 1));
    assert_eq!(item.next_number.as_deref(), Some("3"));
    assert!(item.last_read_at.is_some());
    let empty = &lib[1];
    assert_eq!((empty.read_count, empty.total, empty.unread), (0, 0, 0));
    assert!(empty.next_number.is_none() && empty.last_read_at.is_none());

    let both = db.manga_library(&langs(&["es", "en"])).unwrap();
    assert_eq!((both[0].total, both[0].unread, both[0].next_number.as_deref()), (4, 2, Some("3")));
}

#[test]
fn library_is_one_statement_without_per_row_scans_at_size() {
    let db = Db::open(":memory:").unwrap();
    for m in 0..40 {
        let id = db.upsert_manga(&mk_manga(m + 1, &format!("M{m}"))).unwrap();
        db.set_manga_followed(id, true).unwrap();
        let chapters: Vec<_> = (1..=100).map(|n| mk_chapter(&n.to_string(), "es", &format!("{m}-{n}"))).collect();
        db.upsert_manga_chapters(id, &chapters).unwrap();
        db.set_manga_read_cascade(id, "50", true).unwrap();
    }
    let langs = langs(&["es", "en"]);
    let start = std::time::Instant::now();
    let lib = db.manga_library(&langs).unwrap();
    assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
    assert_eq!(lib.len(), 40);
    assert!(lib.iter().all(|i| (i.read_count, i.total, i.unread) == (50, 100, 50)));

    // The plan of the statement `manga_library` really runs. Rows name the aliases
    // (`c` chapters, `p` progress), and every access to them must use an index.
    let plan: Vec<String> = db
        .conn
        .prepare(&format!("EXPLAIN QUERY PLAN {}", library_sql()))
        .unwrap()
        .query_map([], |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let touches: Vec<&String> = plan
        .iter()
        .filter(|line| {
            let mut words = line.split_whitespace();
            matches!(words.next(), Some("SCAN" | "SEARCH"))
                && matches!(words.next(), Some("c" | "p" | "manga_chapters" | "manga_progress"))
        })
        .collect();
    assert!(touches.len() >= 3, "{plan:#?}");
    assert!(touches.iter().all(|line| line.starts_with("SEARCH ")), "{plan:#?}");
}

#[test]
fn progress_counts_use_only_the_chosen_languages() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1", "2", "3"]);
    db.upsert_manga_chapters(id, &[mk_chapter("0.5", "en", "e05"), mk_chapter("4", "en", "e4")]).unwrap();
    db.set_manga_read_cascade(id, "2", true).unwrap();
    let es = ["es".to_string()];

    let pending = db.pending_manga(&es).unwrap();
    assert_eq!((pending[0].read_count, pending[0].total), (2, 3));
    assert_eq!(pending[0].numbers, [pending[0].next_number.clone()]);

    let item = &db.manga_library(&es).unwrap()[0];
    assert_eq!((item.read_count, item.total, item.unread), (2, 3, 1), "the mark on 0.5 (en) does not count");
}

#[test]
fn a_chapter_from_several_sources_counts_once() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1", "2"]);
    let mut other = mk_chapter("2", "es", "other-2");
    other.source = "mangaoni".into();
    assert_eq!(db.upsert_manga_chapters(id, &[other]).unwrap(), 0);

    let item = &db.manga_library(&["es".to_string()]).unwrap()[0];
    assert_eq!((item.total, item.unread), (2, 2));
    assert_eq!(pending(&db), vec![("1".to_string(), 2)]);
    assert_eq!(db.pending_manga(&["es".to_string()]).unwrap()[0].total, 2);
}

fn source_chapter(number: &str, source: &str) -> NewChapter {
    NewChapter { source: source.into(), ..mk_chapter(number, "es", &format!("{source}-{number}")) }
}

#[test]
fn a_prologue_of_a_known_zero_or_an_extra_is_not_a_new_chapter() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["0", "1", "2"]);
    db.conn.execute("UPDATE manga SET status='FINISHED', chapters_total=2 WHERE id=?1", [id]).unwrap();
    let new = [source_chapter("0.01", "b"), source_chapter("3", "b")];
    assert_eq!(db.upsert_manga_chapters(id, &new).unwrap(), 0);
}

fn finished_with_extras(db: &Db) -> i64 {
    let id = followed(db, &[]);
    let rows: Vec<_> = [("a", "0"), ("a", "1"), ("a", "2"), ("b", "0"), ("b", "1"), ("c", "0.01"), ("c", "2"), ("c", "3.5")]
        .iter()
        .map(|(source, number)| source_chapter(number, source))
        .collect();
    db.upsert_manga_chapters(id, &rows).unwrap();
    db.conn.execute("UPDATE manga SET status='FINISHED', chapters_total=3 WHERE id=?1", [id]).unwrap();
    id
}

#[test]
fn a_prologue_and_an_extra_past_the_end_are_not_pending() {
    let db = Db::open(":memory:").unwrap();
    let id = finished_with_extras(&db);
    assert_eq!(pending(&db), [("0".to_string(), 3)]);
    let library = db.manga_library(&["es".to_string()]).unwrap();
    assert_eq!((library[0].total, library[0].unread), (3, 3));
    let listed = db.list_manga_chapters(id).unwrap();
    assert!(listed.iter().all(|c| c.number != "0.01"));
    assert!(listed.iter().filter(|c| c.extra).map(|c| c.number.as_str()).eq(["3.5"]));
    db.set_manga_read_cascade(id, "2", true).unwrap();
    assert_eq!(db.read_manga_numbers(id).unwrap(), ["0", "1", "2"]);
    assert!(pending(&db).is_empty());
    // Read on purpose, it counts.
    db.set_manga_read_cascade(id, "3.5", true).unwrap();
    let library = db.manga_library(&["es".to_string()]).unwrap();
    assert_eq!((library[0].total, library[0].read_count), (4, 4));
}

#[test]
fn undo_gives_back_every_mark_with_its_date_and_origin() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1", "2", "3", "4"]);
    let es = ["es".to_string()];
    db.set_manga_read_cascade(id, "2", true).unwrap();
    db.conn.execute("UPDATE manga_progress SET read_at='2020-01-01 00:00:00' WHERE number='2'", []).unwrap();
    db.set_manga_last_page(id, "3", 7).unwrap();

    // Ticking the last one takes two; un-ticking the first takes all four.
    let before = db.manga_marks(id).unwrap();
    db.set_manga_read_cascade(id, "4", true).unwrap();
    assert_eq!(db.manga_chapters_changed(&before, &es).unwrap(), 2);
    db.restore_manga_marks(&before).unwrap();
    assert_eq!(db.manga_marks(id).unwrap(), before);

    db.set_manga_read_cascade(id, "1", false).unwrap();
    assert_eq!(db.manga_chapters_changed(&before, &es).unwrap(), 2);
    db.restore_manga_marks(&before).unwrap();
    assert_eq!(db.manga_marks(id).unwrap(), before);

    // A page saved after the mark is not lost.
    db.set_manga_read_cascade(id, "4", true).unwrap();
    db.set_manga_last_page(id, "4", 3).unwrap();
    db.restore_manga_marks(&before).unwrap();
    assert_eq!(db.get_manga_last_page(id, "4").unwrap(), Some(3));
    assert_eq!(db.read_manga_numbers(id).unwrap(), ["1", "2"]);
}

#[test]
fn chapters_that_a_site_brings_after_a_mark_do_not_take_its_undo_away() {
    let db = Db::open(":memory:").unwrap();
    let id = followed(&db, &["1", "2", "3", "4"]);
    db.set_manga_read_cascade(id, "2", true).unwrap();
    let before = db.manga_marks(id).unwrap();
    db.set_manga_read_cascade(id, "4", true).unwrap();
    let after = db.manga_marks(id).unwrap();

    db.upsert_manga_chapters(id, &[mk_chapter("1.5", "es", "x"), mk_chapter("3.5", "es", "y")]).unwrap();
    assert_eq!(db.read_manga_numbers(id).unwrap(), ["1", "1.5", "2", "3", "3.5", "4"]);
    assert!(db.manga_marks_stand(&after).unwrap());
    db.restore_manga_marks(&before).unwrap();
    assert_eq!(db.read_manga_numbers(id).unwrap(), ["1", "1.5", "2"]);
}
