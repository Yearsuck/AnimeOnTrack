//! Coverage of the sources over a list of popular titles. Network: run by hand, see `live_coverage`.

use std::time::Instant;

use tokio::task::JoinSet;

use super::kind::SourceKind;
use super::source::{MangaSource, Wanted};
use super::title_match::find_exact;

#[derive(serde::Deserialize)]
struct Title {
    id: i64,
    title: Names,
    #[serde(default)]
    synonyms: Vec<String>,
    #[serde(default, rename = "countryOfOrigin")]
    country: Option<String>,
    #[serde(default, rename = "startDate")]
    start: Option<Start>,
}

#[derive(serde::Deserialize)]
struct Names {
    romaji: Option<String>,
    english: Option<String>,
    native: Option<String>,
}

#[derive(serde::Deserialize)]
struct Start {
    year: Option<i64>,
}

/// `AOT_TITLES=<AniList media list>.json AOT_OUT=<file>.jsonl cargo test --lib live_coverage -- --ignored`,
/// with `AOT_SOURCES=a,b` for some sources and `AOT_PAGES=1` to also open a chapter and its first image,
/// and `AOT_OLD=1` for the matching rule used before.
/// Titles go one after another and at most three sources are asked at once.
#[tokio::test]
#[ignore = "network"]
async fn live_coverage() {
    use std::io::Write;
    let env = |name: &str| std::env::var(name).ok();
    let titles: Vec<Title> = serde_json::from_str(&std::fs::read_to_string(env("AOT_TITLES").unwrap()).unwrap()).unwrap();
    let only = env("AOT_SOURCES");
    let with_pages = env("AOT_PAGES").is_some();
    let mut out = std::fs::File::options().create(true).append(true).open(env("AOT_OUT").unwrap()).unwrap();
    let kinds: Vec<SourceKind> =
        SourceKind::ALL.into_iter().filter(|k| only.as_ref().is_none_or(|o| o.split(',').any(|s| s == k.id()))).collect();
    let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(3));
    for title in titles {
        let mut names: Vec<String> = Vec::new();
        for name in [title.title.english, title.title.romaji].into_iter().flatten().chain(title.synonyms).chain(title.title.native) {
            if !names.iter().any(|n| n.to_lowercase() == name.to_lowercase()) {
                names.push(name);
            }
        }
        let year = title.start.and_then(|s| s.year);
        let mut wanted = Wanted { anilist_id: title.id, titles: names, country: title.country, year, ..Default::default() };
        if env("AOT_OLD").is_none() {
            wanted.add_names(SourceKind::MangaDex.names(&wanted).await.unwrap_or_default());
        }
        let mut tasks = JoinSet::new();
        for kind in kinds.clone() {
            let (wanted, slots) = (wanted.clone(), slots.clone());
            tasks.spawn(async move {
                let _slot = slots.acquire_owned().await;
                let started = Instant::now();
                let row = ask(kind, &wanted, with_pages).await;
                (kind, started.elapsed().as_millis() as u64, row)
            });
        }
        while let Some(done) = tasks.join_next().await {
            let (kind, ms, row) = done.unwrap();
            let line = serde_json::json!({ "id": wanted.anilist_id, "title": wanted.titles[0], "country": wanted.country,
                "source": kind.id(), "ms": ms, "result": row });
            writeln!(out, "{line}").unwrap();
        }
    }
}

async fn ask(kind: SourceKind, wanted: &Wanted, with_pages: bool) -> serde_json::Value {
    let languages = ["es".to_string(), "en".to_string()];
    if std::env::var("AOT_OLD").is_ok() {
        return match exact_match(kind, wanted).await {
            Ok(id) => serde_json::json!({ "found": id.is_some(), "id": id }),
            Err(e) => serde_json::json!({ "error": format!("{e:#}") }),
        };
    }
    let error = |step: &str, e: anyhow::Error| serde_json::json!({ "error": format!("{step}: {e:#}") });
    let found = match kind.find(wanted).await {
        Ok(Some(found)) => found,
        Ok(None) => return serde_json::json!({ "found": false }),
        Err(e) => return error("find", e),
    };
    let chapters = match kind.chapters(&found.source_manga_id, &languages).await {
        Ok(chapters) => chapters,
        Err(e) => return error("chapters", e),
    };
    let readable: Vec<_> = chapters.iter().filter(|c| c.external_url.is_none()).collect();
    let mut row = serde_json::json!({ "found": true, "id": found.source_manga_id, "name": found.title,
        "chapters": chapters.len(), "readable": readable.len() });
    if with_pages {
        if let Some(chapter) = readable.get(readable.len() / 2) {
            row["pages"] = match super::pages::probe(kind, &chapter.source_chapter_id).await {
                Ok((pages, bytes)) => serde_json::json!({ "count": pages, "bytes": bytes }),
                Err(e) => serde_json::json!(format!("{e:#}")),
            };
        }
    }
    row
}

/// The rule before the tolerant matcher, to compare with (`AOT_OLD=1`): the AniList id on
/// MangaDex, elsewhere two searches and an equal normalised name.
async fn exact_match(kind: SourceKind, wanted: &Wanted) -> anyhow::Result<Option<String>> {
    let is_dex = kind == SourceKind::MangaDex;
    for title in wanted.titles.iter().take(if is_dex { 3 } else { 2 }) {
        let hits = kind.candidates(title).await?;
        let hit = hits.into_iter().find(|c| {
            let is_novel = c.kind.as_deref().is_some_and(|k| k.to_lowercase().contains("novel"));
            let names: Vec<&str> = c.names().collect();
            if is_dex { c.anilist_id == Some(wanted.anilist_id) } else { !is_novel && find_exact(&wanted.titles, &names).is_some() }
        });
        if let Some(hit) = hit {
            return Ok(Some(hit.id));
        }
    }
    Ok(None)
}
