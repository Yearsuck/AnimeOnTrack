//! Timings of the heavy reads on a copy of a real-size database. Writes to that
//! copy (schema setup and the startup passes), so never point it at the live one:
//! `AOT_PERF_DB=<copy> cargo test --release --lib perf_hot_reads -- --ignored --nocapture`
//! `AOT_PERF_DB=<another fresh copy> cargo test --release --lib perf_write_passes -- --ignored --nocapture`
//! `AOT_PERF_DUMP=<file>` (one per test) also writes the full output, to compare two builds.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::time::Instant;

use super::discover::{deck_taste, pick_single_catalog_card, prepare_catalog_deck_setup};
use crate::db::{CatalogFilter, Db, PendingSort};

const RUNS: usize = 7;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Cold is the first call on a freshly opened connection (the OS file cache stays warm).
fn bench<T>(path: &str, name: &str, f: impl Fn(&Db) -> T) {
    let db = Db::open(path).unwrap();
    let t = Instant::now();
    std::hint::black_box(f(&db));
    let cold = ms(t);
    let warm = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            std::hint::black_box(f(&db));
            ms(t)
        })
        .collect();
    println!("{name:<34} cold {cold:>8.1}  warm {:>8.1}", median(warm));
}

#[test]
#[ignore = "needs AOT_PERF_DB, a copy of a real database"]
fn perf_hot_reads() {
    let path = std::env::var("AOT_PERF_DB").expect("AOT_PERF_DB");
    let path = path.as_str();
    let t = Instant::now();
    let db = Db::open(path).unwrap();
    println!("{:<34} {:.1}", "Db::open", ms(t));
    let site = db.get_setting("active_site_id").unwrap().unwrap_or_else(|| "animeytx".into());
    let src = db.get_source_id_for_site(&site).unwrap().unwrap_or(0);
    let known: Vec<&str> = crate::adapter::all_sites().iter().map(|s| s.id).collect();
    let priority = db.get_site_priority(&known).unwrap();
    let languages: Vec<String> = vec!["es".into(), "en".into()];
    let manga_ids: Vec<i64> = db.followed_manga().unwrap().iter().map(|m| m.id).collect();
    drop(db);

    bench(path, "startup: clear_interrupted", |db| db.clear_interrupted_downloads().is_ok());
    bench(path, "list_airing", |db| db.list_airing(src).unwrap());
    bench(path, "season: list_airing_with_rolled", |db| db.list_airing_with_rolled(src).unwrap());
    bench(path, "season: first_episode_dates", |db| db.first_episode_dates(src).unwrap());
    bench(path, "season: meta_rows (locked)", |db| db.catalog_airing_meta_rows().unwrap());
    bench(path, "season: build_meta (unlocked)", |db| {
        Db::build_catalog_airing_meta(db.catalog_airing_meta_rows().unwrap())
    });
    bench(path, "list_pending", |db| db.list_pending(src, PendingSort::RemainingAsc, &priority).unwrap());
    bench(path, "pending_count", |db| db.pending_count(src, &priority).unwrap());
    bench(path, "list_library", |db| db.list_library(src).unwrap());
    bench(path, "get_watch_summary", |db| db.get_watch_summary().unwrap());
    bench(path, "get_watch_insights", |db| db.get_watch_insights().unwrap());
    bench(path, "get_genre_stats", |db| db.get_genre_stats().unwrap());
    bench(path, "get_genre_cards", |db| db.get_genre_cards().unwrap());
    bench(path, "get_tag_cards", |db| db.get_tag_cards(24).unwrap());
    bench(path, "get_type_stats", |db| db.get_type_stats().unwrap());
    bench(path, "get_dusty_watchlist", |db| db.get_dusty_watchlist().unwrap());
    bench(path, "get_binge_record", |db| db.get_binge_record().unwrap());
    bench(path, "get_avg_completion_days", |db| db.get_avg_completion_days().unwrap());
    bench(path, "get_hourly_distribution", |db| db.get_hourly_distribution().unwrap());
    bench(path, "get_popularity_bias", |db| db.get_popularity_bias().unwrap());
    bench(path, "get_stats_graph", |db| db.get_stats_graph_data().unwrap());
    bench(path, "get_activity_years", |db| db.get_activity_years().unwrap());
    bench(path, "get_yearly_activity", |db| db.get_yearly_activity(2026).unwrap());
    bench(path, "deck setup", |db| prepare_catalog_deck_setup(db, deck_taste(db).unwrap()).unwrap().is_some());
    let deck_db = Db::open(path).unwrap();
    let setup = prepare_catalog_deck_setup(&deck_db, deck_taste(&deck_db).unwrap()).unwrap().unwrap();
    drop(deck_db);
    bench(path, "deck pick one card", |db| {
        pick_single_catalog_card(db, &setup, true, &setup.excluded_norm_titles, &HashSet::new()).unwrap()
    });
    let page = |filter: CatalogFilter| {
        move |db: &Db| {
            let got = db.catalog_page(1, 30, &filter).unwrap();
            (got, db.catalog_count().unwrap())
        }
    };
    bench(path, "catalog default", page(CatalogFilter::default()));
    bench(path, "catalog search", page(CatalogFilter { search: Some("dragon".into()), ..Default::default() }));
    bench(path, "catalog genre+score", page(CatalogFilter {
        genres: vec!["Action".into()],
        sort: Some("score_desc".into()),
        ..Default::default()
    }));
    bench(path, "catalog hide_watched", page(CatalogFilter { hide_watched: true, ..Default::default() }));
    bench(path, "facets: genres", |db| db.distinct_catalog_genres().unwrap());
    bench(path, "facets: formats", |db| db.distinct_catalog_formats().unwrap());
    bench(path, "facets: studios", |db| db.distinct_catalog_studios().unwrap());
    bench(path, "manga_library", |db| db.manga_library(&languages).unwrap());
    bench(path, "manga_pending", |db| db.pending_manga(&languages).unwrap());
    bench(path, "manga_chapters (all followed)", |db| {
        manga_ids.iter().map(|id| db.list_manga_chapters(*id).unwrap().len()).max()
    });
    bench(path, "manga_stats", |db| db.manga_stats().unwrap());
    bench(path, "stale_status_ids", |db| db.stale_status_ids().unwrap());
    bench(path, "link: titles (locked)", |db| db.catalog_titles_for_index().unwrap());
    bench(path, "link: titles+index build", |db| {
        crate::matching::CatalogIndex::build(&db.catalog_titles_for_index().unwrap());
    });
    let db = Db::open(path).unwrap();
    let rows = db.catalog_titles_for_index().unwrap();
    let index = crate::matching::CatalogIndex::build(&rows);
    drop(db);
    bench(path, "link: apply (locked, +titles)", |db| {
        db.link_series_to_catalog_with(&index, db.catalog_titles_for_index().unwrap()).unwrap()
    });
    bench(path, "sync_library_from_series", |db| db.sync_library_from_series().unwrap());
    bench(path, "reconcile_completion", |db| db.reconcile_completion_across_sites().unwrap());
    bench(path, "sync_seen_progress", |db| db.sync_seen_progress_across_sites().unwrap());
    bench(path, "sync_status_from_catalog", |db| db.sync_status_from_catalog().unwrap());

    parts(path);

    if let Ok(out) = std::env::var("AOT_PERF_DUMP") {
        dump(path, &out, src, &priority, &languages);
    }
}

fn dump(path: &str, out: &str, src: i64, priority: &[String], languages: &[String]) {
    fn json<T: serde::Serialize>(out: &mut String, name: &str, v: &T) {
        // Through `Value` so map keys come out sorted: hash order differs between runs.
        let v = serde_json::to_value(v).unwrap();
        writeln!(out, "== {name}\n{v:#}").unwrap();
    }
    let db = Db::open(path).unwrap();
    let mut s = String::new();
    json(&mut s, "airing", &db.list_airing(src).unwrap());
    json(&mut s, "pending", &db.list_pending(src, PendingSort::RemainingAsc, priority).unwrap());
    json(&mut s, "pending_count", &db.pending_count(src, priority).unwrap());
    json(&mut s, "library", &db.list_library(src).unwrap());
    json(&mut s, "summary", &db.get_watch_summary().unwrap());
    json(&mut s, "insights", &db.get_watch_insights().unwrap());
    json(&mut s, "genre_stats", &db.get_genre_stats().unwrap());
    json(&mut s, "genre_cards", &db.get_genre_cards().unwrap());
    json(&mut s, "tag_cards", &db.get_tag_cards(24).unwrap());
    json(&mut s, "stats_graph", &db.get_stats_graph_data().unwrap());
    json(&mut s, "manga_library", &db.manga_library(languages).unwrap());
    json(&mut s, "manga_pending", &db.pending_manga(languages).unwrap());
    json(&mut s, "manga_stats", &db.manga_stats().unwrap());
    json(&mut s, "stale_status_ids", &db.stale_status_ids().unwrap());
    json(&mut s, "type_stats", &db.get_type_stats().unwrap());
    json(&mut s, "dusty", &db.get_dusty_watchlist().unwrap());
    json(&mut s, "binge", &db.get_binge_record().unwrap());
    json(&mut s, "avg_completion", &db.get_avg_completion_days().unwrap());
    json(&mut s, "hourly", &db.get_hourly_distribution().unwrap());
    json(&mut s, "popularity_bias", &db.get_popularity_bias().unwrap());
    let years = db.get_activity_years().unwrap();
    for y in &years {
        json(&mut s, "yearly", &db.get_yearly_activity(*y).unwrap());
    }
    json(&mut s, "years", &years);
    json(&mut s, "facet_genres", &db.distinct_catalog_genres().unwrap());
    json(&mut s, "facet_formats", &db.distinct_catalog_formats().unwrap());
    json(&mut s, "facet_studios", &db.distinct_catalog_studios().unwrap());
    let filters = [
        CatalogFilter::default(),
        CatalogFilter { hide_watched: true, ..Default::default() },
        CatalogFilter { search: Some("dragon".into()), ..Default::default() },
        CatalogFilter { search: Some("dragon".into()), hide_watched: true, ..Default::default() },
        CatalogFilter { genres: vec!["Action".into()], sort: Some("score_desc".into()), hide_watched: true, ..Default::default() },
    ];
    for f in &filters {
        for p in [1, 2, 50] {
            json(&mut s, "catalog_page", &db.catalog_page(p, 30, f).unwrap());
        }
    }
    // The deck picks at random, so compare what it is fed rather than its cards.
    fn sorted<V: std::fmt::Debug>(m: &std::collections::HashMap<String, V>) -> std::collections::BTreeMap<&String, &V> {
        m.iter().collect()
    }
    writeln!(s, "== affinity\n{:#?}", sorted(&db.get_genre_affinity_across_sites().unwrap())).unwrap();
    let t = db.get_taste_signals_across_sites().unwrap();
    writeln!(s, "== tags\n{:#?}\n== studios\n{:#?}", sorted(&t.tag_affinity), sorted(&t.studio_affinity)).unwrap();
    let mut engaged: Vec<String> = db.engaged_series_titles().unwrap().into_iter().collect();
    engaged.sort();
    json(&mut s, "engaged", &engaged);
    std::fs::write(out, s).unwrap();
}

/// One pass of the startup writes on a fresh copy, and the rows they leave behind.
#[test]
#[ignore = "needs AOT_PERF_DB, a fresh copy of a real database"]
fn perf_write_passes() {
    let path = std::env::var("AOT_PERF_DB").expect("AOT_PERF_DB");
    let db = Db::open(&path).unwrap();
    let mut s = String::new();
    let t = Instant::now();
    let rows = db.catalog_titles_for_index().unwrap();
    let index = crate::matching::CatalogIndex::build(&rows);
    println!("first: titles+index {:.1}", ms(t));
    let t = Instant::now();
    let linked = db.link_series_to_catalog_with(&index, rows).unwrap();
    println!("first: link apply {:.1}", ms(t));
    writeln!(s, "linked {linked}").unwrap();
    let t = Instant::now();
    db.sync_seen_progress_across_sites().unwrap();
    println!("first: sync_seen_progress {:.1}", ms(t));
    for table in ["series", "episodes", "library", "series_genres", "settings"] {
        writeln!(s, "== {table}").unwrap();
        let mut stmt = db.conn.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let names: Vec<String> = stmt.column_names().iter().map(|n| n.to_string()).collect();
        let mut got = stmt.query([]).unwrap();
        let mut lines = Vec::new();
        while let Some(r) = got.next().unwrap() {
            let mut line = String::new();
            for (i, n) in names.iter().enumerate() {
                // Stamped with the time of the run.
                if n.ends_with("_at") {
                    let set = r.get_ref(i).unwrap() != rusqlite::types::ValueRef::Null;
                    write!(line, "{n}={set};").unwrap();
                } else {
                    write!(line, "{n}={:?};", r.get_ref(i).unwrap()).unwrap();
                }
            }
            lines.push(line);
        }
        lines.sort();
        for l in lines {
            writeln!(s, "{l}").unwrap();
        }
    }
    if let Ok(out) = std::env::var("AOT_PERF_DUMP") {
        std::fs::write(out, s).unwrap();
    }
}

/// Sub-timings of the slow ones, to see where the time goes.
fn parts(path: &str) {
    println!("-- parts");
    bench(path, "affinity across sites", |db| db.get_genre_affinity_across_sites().unwrap());
    bench(path, "taste signals", |db| db.get_taste_signals_across_sites().unwrap());
    bench(path, "engaged titles", |db| db.engaged_series_titles().unwrap());
    bench(path, "canonical_group_keys", |db| db.canonical_group_keys().unwrap());
    bench(path, "franchise_rollups", |db| db.franchise_rollups().unwrap().len());
    bench(path, "franchise_totals", |db| db.canonical_franchise_episode_totals(false).unwrap());
    bench(path, "deduplicated_seen", |db| db.deduplicated_seen_episodes().unwrap().len());
    let ids: Vec<i64> = {
        let db = Db::open(path).unwrap();
        let mut stmt = db.conn.prepare("SELECT DISTINCT series_id FROM episodes WHERE seen=1").unwrap();
        let got = stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        got
    };
    println!("series with seen marks: {}", ids.len());
    bench(path, "row_align each", |db| {
        ids.iter().map(|id| db.row_align(*id, 1_790_000_000).unwrap().offset).sum::<i64>()
    });
}
