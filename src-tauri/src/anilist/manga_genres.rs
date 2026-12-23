//! Genres, format and titles of one manga, to fill `manga.genres`, `manga.format` and
//! `manga.search_titles`.

use anyhow::Result;

use super::{post_graphql_as, Priority};

#[derive(Debug, Default, PartialEq)]
pub struct MangaTags {
    pub genres: Vec<String>,
    /// AniList MediaFormat: MANGA, NOVEL or ONE_SHOT.
    pub format: Option<String>,
    /// English, romaji, synonyms and native, without repeats.
    pub titles: Vec<String>,
    /// Volume and chapter totals; light novels count their progress in them.
    pub volumes: Option<i64>,
    pub chapters: Option<i64>,
}

/// Genres, format and titles for a manga; `None` when AniList has no such title.
/// `waiting`: someone is looking at a spinner for it.
pub async fn fetch_manga_tags(id: i64, waiting: bool) -> Result<Option<MangaTags>> {
    let body = serde_json::json!({
        "query": "query ($id: Int) { Media(id: $id, type: MANGA) { genres format volumes chapters title { romaji english native } synonyms } }",
        "variables": { "id": id },
    });
    let priority = if waiting { Priority::Interactive } else { Priority::Background };
    match post_graphql_as(body, &format!("manga genres {id}"), priority).await {
        Ok((data, _)) => Ok(parse_tags(&data)),
        Err(e) if e.to_string().contains("Not Found") => Ok(None),
        Err(e) => Err(e),
    }
}

fn parse_tags(data: &serde_json::Value) -> Option<MangaTags> {
    let media = data.get("Media").filter(|m| !m.is_null())?;
    let genres = media
        .get("genres")
        .and_then(|g| g.as_array())
        .map(|g| g.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let format = media.get("format").and_then(|f| f.as_str()).map(str::to_string);
    let count = |key: &str| media.get(key).and_then(|v| v.as_i64());
    Some(MangaTags { genres, format, titles: parse_titles(media), volumes: count("volumes"), chapters: count("chapters") })
}

/// The adapters only search with the first titles, so the likeliest ones go first.
fn parse_titles(media: &serde_json::Value) -> Vec<String> {
    let title = |key: &str| media.get("title").and_then(|t| t.get(key));
    let synonyms = media.get("synonyms").and_then(|s| s.as_array()).into_iter().flatten();
    let candidates = [title("english"), title("romaji")]
        .into_iter()
        .flatten()
        .chain(synonyms)
        .chain(title("native"));
    let mut titles: Vec<String> = Vec::new();
    for name in candidates.filter_map(|v| v.as_str()).map(str::trim) {
        if !name.is_empty() && !titles.iter().any(|t| t.to_lowercase() == name.to_lowercase()) {
            titles.push(name.to_string());
        }
    }
    titles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_read_and_missing_media_is_none() {
        let data = serde_json::json!({ "Media": { "genres": ["Action", "Drama"], "format": "NOVEL" } });
        let tags = parse_tags(&data).unwrap();
        assert_eq!(tags.genres, ["Action", "Drama"]);
        assert_eq!(tags.format.as_deref(), Some("NOVEL"));
        assert_eq!(parse_tags(&serde_json::json!({ "Media": null })), None);
        assert_eq!(parse_tags(&serde_json::json!({ "Media": { "genres": null } })), Some(MangaTags::default()));
    }

    #[test]
    fn volume_and_chapter_totals_are_read_when_present() {
        let data = serde_json::json!({ "Media": { "format": "NOVEL", "volumes": 23, "chapters": null } });
        let tags = parse_tags(&data).unwrap();
        assert_eq!((tags.volumes, tags.chapters), (Some(23), None));
    }

    #[test]
    fn titles_are_ordered_english_romaji_synonyms_native_without_repeats() {
        let data = serde_json::json!({ "Media": {
            "title": { "romaji": "Romaji", "english": " English ", "native": "Native" },
            "synonyms": ["Other", "english", "", null],
        } });
        assert_eq!(parse_tags(&data).unwrap().titles, ["English", "Romaji", "Other", "Native"]);
        let data = serde_json::json!({ "Media": { "title": { "romaji": "R", "english": null } } });
        assert_eq!(parse_tags(&data).unwrap().titles, ["R"]);
    }
}
