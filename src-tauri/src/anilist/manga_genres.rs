//! Genres and format of one manga, to fill `manga.genres` and `manga.format`.

use anyhow::Result;

use super::{post_graphql_as, Priority};

#[derive(Debug, Default, PartialEq)]
pub struct MangaTags {
    pub genres: Vec<String>,
    /// AniList MediaFormat: MANGA, NOVEL or ONE_SHOT.
    pub format: Option<String>,
}

/// Genres and format for a manga; `None` when AniList has no such title.
pub async fn fetch_manga_tags(id: i64) -> Result<Option<MangaTags>> {
    let body = serde_json::json!({
        "query": "query ($id: Int) { Media(id: $id, type: MANGA) { genres format } }",
        "variables": { "id": id },
    });
    match post_graphql_as(body, &format!("manga genres {id}"), Priority::Background).await {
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
    Some(MangaTags { genres, format })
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
}
