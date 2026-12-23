//! The AniList facts the manga statistics show, up to [`BATCH`] titles per request.

use anyhow::Result;
use serde_json::Value;

use super::{post_graphql_as, Priority};
use crate::db::MangaFacts;

/// AniList's page size limit.
pub const BATCH: usize = 50;
/// Same floor as the anime tag cards: below it a tag is barely about the title.
const TAG_MIN_RANK: i64 = 50;
const MAX_AUTHORS: usize = 4;

const QUERY: &str = "query ($ids: [Int]) { Page(page: 1, perPage: 50) { media(id_in: $ids, type: MANGA) {
    id status format countryOfOrigin chapters popularity genres
    startDate { year } coverImage { large } tags { name rank isMediaSpoiler }
    staff(perPage: 8, sort: [RELEVANCE]) { edges { role node { name { full } } } } } } }";

/// Titles AniList does not have are simply missing from the answer.
pub async fn fetch_manga_facts(ids: &[i64]) -> Result<Vec<MangaFacts>> {
    let body = serde_json::json!({ "query": QUERY, "variables": { "ids": ids } });
    let (data, _) = post_graphql_as(body, &format!("manga facts x{}", ids.len()), Priority::Background).await?;
    Ok(parse_facts(&data))
}

fn parse_facts(data: &Value) -> Vec<MangaFacts> {
    data.pointer("/Page/media").and_then(Value::as_array).into_iter().flatten().filter_map(parse_one).collect()
}

fn parse_one(media: &Value) -> Option<MangaFacts> {
    let text = |path: &str| media.pointer(path).and_then(Value::as_str).map(str::to_string);
    let list = |path: &str| media.pointer(path).and_then(Value::as_array).into_iter().flatten();
    let tags = list("/tags")
        .filter(|t| t["rank"].as_i64().unwrap_or(0) >= TAG_MIN_RANK && t["isMediaSpoiler"] != true)
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect();
    let mut authors: Vec<String> = Vec::new();
    for edge in list("/staff/edges").filter(|e| is_author(e["role"].as_str().unwrap_or(""))) {
        if let Some(name) = edge.pointer("/node/name/full").and_then(Value::as_str).map(str::trim) {
            if !name.is_empty() && authors.len() < MAX_AUTHORS && !authors.iter().any(|a| a == name) {
                authors.push(name.to_string());
            }
        }
    }
    Some(MangaFacts {
        anilist_id: media["id"].as_i64()?,
        status: text("/status"),
        format: text("/format"),
        country: text("/countryOfOrigin"),
        cover_url: text("/coverImage/large"),
        genres: list("/genres").filter_map(|g| g.as_str().map(str::to_string)).collect(),
        tags,
        authors,
        start_year: media.pointer("/startDate/year").and_then(Value::as_i64),
        popularity: media["popularity"].as_i64(),
        chapters: media["chapters"].as_i64(),
    })
}

/// "Story & Art", "Story", "Art", "Original Creator", "Illustration (vol 1)"... but not
/// assistants, translators, letterers or editors.
fn is_author(role: &str) -> bool {
    let role = role.to_lowercase();
    ["story", "art", "original", "illustration"].iter().any(|r| {
        role.strip_prefix(r).is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphabetic()))
    }) && !role.contains("assist")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_are_read_and_only_authors_and_relevant_tags_stay() {
        let staff = |role: &str, name: &str| serde_json::json!({ "role": role, "node": { "name": { "full": name } } });
        let data = serde_json::json!({ "Page": { "media": [{
            "id": 105398, "status": "FINISHED", "format": "MANGA", "countryOfOrigin": "KR", "chapters": 201,
            "popularity": 300000, "genres": ["Action"], "startDate": { "year": 2018 },
            "coverImage": { "large": "https://x/c.jpg" },
            "tags": [
                { "name": "Dungeon", "rank": 95, "isMediaSpoiler": false },
                { "name": "Time Loop", "rank": 80, "isMediaSpoiler": true },
                { "name": "School", "rank": 20, "isMediaSpoiler": false }
            ],
            "staff": { "edges": [
                staff("Original Story", "Chugong"), staff("Art", "Sung-Rak Jang"), staff("Story & Art", "Chugong"),
                staff("Assistant (Art)", "Helper"), staff("Art Assistant", "Helper 2"),
                staff("Translator (English)", "Someone"), staff("Article", "Nobody")
            ] }
        }, { "id": 2, "tags": null, "staff": null, "startDate": null, "chapters": null }] } });
        let facts = parse_facts(&data);
        assert_eq!(facts.len(), 2);
        assert_eq!(facts[0].tags, ["Dungeon"]);
        assert_eq!(facts[0].authors, ["Chugong", "Sung-Rak Jang"]);
        assert_eq!((facts[0].start_year, facts[0].chapters, facts[0].popularity), (Some(2018), Some(201), Some(300000)));
        assert_eq!(facts[1], MangaFacts { anilist_id: 2, ..Default::default() });
        assert!(parse_facts(&serde_json::json!({ "Page": null })).is_empty());
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_facts() {
        let facts = fetch_manga_facts(&[105398, 85470]).await.unwrap();
        println!("{facts:#?}");
        assert_eq!(facts.len(), 2);
        assert!(facts.iter().all(|f| !f.tags.is_empty() && !f.authors.is_empty() && f.start_year.is_some()));
    }
}
