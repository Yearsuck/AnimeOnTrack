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
    db.pending_manga().unwrap().into_iter().map(|p| (p.next_number, p.unread)).collect()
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
    assert!(db.pending_manga().unwrap().is_empty());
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
