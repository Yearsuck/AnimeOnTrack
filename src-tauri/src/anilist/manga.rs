//! Manga search and detail queries against AniList's public GraphQL API.
#![allow(dead_code)]

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};

use super::{post_graphql_as, Priority};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogManga {
    pub id: i64,
    pub title: String,
    pub title_romaji: Option<String>,
    pub title_native: Option<String>,
    pub cover_url: Option<String>,
    pub country: Option<String>,
    pub status: Option<String>,
    pub format: Option<String>,
    pub chapters: Option<i64>,
    pub site_url: Option<String>,
    pub start_year: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OfficialLink {
    pub site: String,
    pub url: String,
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaRelation {
    pub relation_type: String,
    pub id: i64,
    pub media_type: String,
    pub format: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaDetail {
    pub manga: CatalogManga,
    pub description: Option<String>,
    pub official_links: Vec<OfficialLink>,
    pub relations: Vec<MangaRelation>,
}

const MANGA_CARD_FIELDS: &str = r#"id
      isAdult
      title { romaji english native }
      coverImage { large }
      countryOfOrigin
      status
      format
      chapters
      siteUrl
      startDate { year }"#;

fn search_query() -> String {
    format!(
        r#"query ($search: String) {{
  Page(page: 1, perPage: 25) {{
    media(search: $search, type: MANGA, isAdult: false, sort: SEARCH_MATCH) {{
      {MANGA_CARD_FIELDS}
    }}
  }}
}}"#
    )
}

fn detail_query() -> String {
    format!(
        r#"query ($id: Int) {{
  Media(id: $id, type: MANGA) {{
      {MANGA_CARD_FIELDS}
      description(asHtml: false)
      externalLinks {{ site url type language }}
      relations {{ edges {{ relationType node {{ id type format title {{ romaji english }} }} }} }}
  }}
}}"#
    )
}

#[derive(Debug, Deserialize)]
struct RawSearchData {
    #[serde(rename = "Page")]
    page: Option<RawPage>,
}

#[derive(Debug, Deserialize)]
struct RawPage {
    #[serde(default)]
    media: Option<Vec<Option<RawMangaMedia>>>,
}

#[derive(Debug, Deserialize)]
struct RawDetailData {
    #[serde(rename = "Media")]
    media: Option<RawMangaMedia>,
}

#[derive(Debug, Deserialize)]
struct RawMangaMedia {
    id: i64,
    #[serde(rename = "isAdult", default)]
    is_adult: Option<bool>,
    #[serde(default)]
    title: Option<RawMangaTitle>,
    #[serde(rename = "coverImage", default)]
    cover_image: Option<RawCoverImage>,
    #[serde(rename = "countryOfOrigin", default)]
    country_of_origin: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    chapters: Option<i64>,
    #[serde(rename = "siteUrl", default)]
    site_url: Option<String>,
    #[serde(rename = "startDate", default)]
    start_date: Option<RawStartDate>,
    #[serde(default)]
    description: Option<String>,
    #[serde(rename = "externalLinks", default)]
    external_links: Option<Vec<Option<RawExternalLink>>>,
    #[serde(default)]
    relations: Option<RawRelations>,
}

#[derive(Debug, Deserialize)]
struct RawMangaTitle {
    #[serde(default)]
    romaji: Option<String>,
    #[serde(default)]
    english: Option<String>,
    #[serde(default)]
    native: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawCoverImage {
    #[serde(default)]
    large: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawStartDate {
    #[serde(default)]
    year: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct RawExternalLink {
    #[serde(default)]
    site: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(rename = "type", default)]
    link_type: Option<String>,
    #[serde(default)]
    language: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawRelations {
    #[serde(default)]
    edges: Option<Vec<Option<RawRelationEdge>>>,
}

#[derive(Debug, Deserialize)]
struct RawRelationEdge {
    #[serde(rename = "relationType", default)]
    relation_type: Option<String>,
    #[serde(default)]
    node: Option<RawRelationNode>,
}

#[derive(Debug, Deserialize)]
struct RawRelationNode {
    #[serde(default)]
    id: Option<i64>,
    #[serde(rename = "type", default)]
    node_type: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    title: Option<RawRelationTitle>,
}

#[derive(Debug, Deserialize)]
struct RawRelationTitle {
    #[serde(default)]
    romaji: Option<String>,
    #[serde(default)]
    english: Option<String>,
}

fn clean_opt(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn into_catalog_manga(m: RawMangaMedia) -> CatalogManga {
    let (title_romaji, title_english, title_native) = match m.title {
        Some(t) => (
            clean_opt(t.romaji),
            clean_opt(t.english),
            clean_opt(t.native),
        ),
        None => (None, None, None),
    };
    let title = title_english
        .or_else(|| title_romaji.clone())
        .unwrap_or_default();

    CatalogManga {
        id: m.id,
        title,
        title_romaji,
        title_native,
        cover_url: m.cover_image.and_then(|c| clean_opt(c.large)),
        country: clean_opt(m.country_of_origin),
        status: clean_opt(m.status),
        format: clean_opt(m.format),
        chapters: m.chapters,
        site_url: clean_opt(m.site_url),
        start_year: m.start_date.and_then(|d| d.year),
    }
}

fn parse_official_links(raw: Option<Vec<Option<RawExternalLink>>>) -> Vec<OfficialLink> {
    let mut links = Vec::new();
    for link in raw.into_iter().flatten().flatten() {
        if link.link_type.as_deref() != Some("STREAMING") {
            continue;
        }
        let Some(url) = clean_opt(link.url) else {
            continue;
        };
        // Reuse the shared external-URL check (http/https only, no loopback/private hosts).
        if !crate::scraper_engine::is_safe_external_url(&url) {
            continue;
        }
        links.push(OfficialLink {
            site: clean_opt(link.site).unwrap_or_default(),
            url,
            language: clean_opt(link.language),
        });
    }
    links
}

fn parse_relations(raw: Option<RawRelations>) -> Vec<MangaRelation> {
    let mut relations: Vec<MangaRelation> = Vec::new();
    for edge in raw.and_then(|r| r.edges).into_iter().flatten().flatten() {
        let (Some(relation_type), Some(node)) = (clean_opt(edge.relation_type), edge.node) else {
            continue;
        };
        let Some(id) = node.id.filter(|id| *id > 0) else {
            continue;
        };
        let Some(media_type) = clean_opt(node.node_type) else {
            continue;
        };
        if media_type != "ANIME" && media_type != "MANGA" {
            continue;
        }
        if relations
            .iter()
            .any(|r| r.id == id && r.relation_type == relation_type && r.media_type == media_type)
        {
            continue;
        }
        let title = node
            .title
            .and_then(|t| clean_opt(t.english).or_else(|| clean_opt(t.romaji)))
            .unwrap_or_default();
        relations.push(MangaRelation {
            relation_type,
            id,
            media_type,
            format: clean_opt(node.format),
            title,
        });
    }
    relations
}

pub fn parse_manga_search(data: serde_json::Value) -> Result<Vec<CatalogManga>> {
    let parsed: RawSearchData = serde_json::from_value(data)
        .map_err(|e| anyhow!("AniList manga search had an unexpected shape: {e}"))?;
    let Some(page) = parsed.page else {
        return Err(anyhow!("AniList manga search response had null Page"));
    };
    let items = page
        .media
        .into_iter()
        .flatten()
        .flatten()
        .filter(|m| m.is_adult != Some(true))
        .map(into_catalog_manga)
        .collect();
    Ok(items)
}

pub fn parse_manga_detail(data: serde_json::Value) -> Result<Option<MangaDetail>> {
    let parsed: RawDetailData = serde_json::from_value(data)
        .map_err(|e| anyhow!("AniList manga detail had an unexpected shape: {e}"))?;
    let Some(mut media) = parsed.media else {
        return Ok(None);
    };
    if media.is_adult == Some(true) {
        return Ok(None);
    }

    let description = clean_opt(media.description.take());
    let official_links = parse_official_links(media.external_links.take());
    let relations = parse_relations(media.relations.take());
    let manga = into_catalog_manga(media);

    Ok(Some(MangaDetail {
        manga,
        description,
        official_links,
        relations,
    }))
}

pub async fn search_manga(query: &str) -> Result<Vec<CatalogManga>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let body = serde_json::json!({
        "query": search_query(),
        "variables": { "search": trimmed },
    });
    let (data, _) =
        post_graphql_as(body, &format!("manga search '{trimmed}'"), Priority::Interactive).await?;
    parse_manga_search(data)
}

pub async fn fetch_manga_detail(id: i64) -> Result<Option<MangaDetail>> {
    let body = serde_json::json!({
        "query": detail_query(),
        "variables": { "id": id },
    });
    match post_graphql_as(body, &format!("manga detail {id}"), Priority::Interactive).await {
        Ok((data, _)) => parse_manga_detail(data),
        // AniList answers an unknown id with a "Not Found." error rather than
        // `Media: null`; that is a definitive "no such title", not a failure.
        Err(e) if e.to_string().contains("Not Found") => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_parses_fixture_and_falls_back_to_romaji_when_english_is_null() {
        let raw = include_str!("../../tests/fixtures/anilist_manga_search.json");
        let data: serde_json::Value = serde_json::from_str(raw).unwrap();
        let results = parse_manga_search(data).unwrap();
        assert_eq!(results.len(), 2);

        assert_eq!(
            results[0],
            CatalogManga {
                id: 30013,
                title: "One Piece".into(),
                title_romaji: Some("ONE PIECE".into()),
                title_native: Some("ONE PIECE".into()),
                cover_url: Some(
                    "https://s4.anilist.co/file/anilistcdn/media/manga/cover/medium/bx30013-tZVupb.jpg".into()
                ),
                country: Some("JP".into()),
                status: Some("RELEASING".into()),
                format: Some("MANGA".into()),
                chapters: None,
                site_url: Some("https://anilist.co/manga/30013".into()),
                start_year: Some(1997),
            }
        );

        assert_eq!(
            results[1],
            CatalogManga {
                id: 30656,
                title: "Vagabond".into(),
                title_romaji: Some("Vagabond".into()),
                title_native: Some("バガボンド".into()),
                cover_url: Some(
                    "https://s4.anilist.co/file/anilistcdn/media/manga/cover/medium/bx30656-123.jpg".into()
                ),
                country: Some("JP".into()),
                status: Some("HIATUS".into()),
                format: Some("MANGA".into()),
                chapters: Some(327),
                site_url: Some("https://anilist.co/manga/30656".into()),
                start_year: None,
            }
        );
    }

    #[test]
    fn detail_parses_fixture_filters_links_and_keeps_anime_and_manga_relations() {
        let raw = include_str!("../../tests/fixtures/anilist_manga_detail.json");
        let data: serde_json::Value = serde_json::from_str(raw).unwrap();
        let detail = parse_manga_detail(data).unwrap().expect("detail present");

        assert_eq!(detail.manga.id, 30013);
        assert_eq!(detail.manga.title, "One Piece");
        assert_eq!(detail.manga.chapters, None);
        assert_eq!(
            detail.description.as_deref(),
            Some("Gol D. Roger was known as the Pirate King.")
        );

        assert_eq!(
            detail.official_links,
            vec![OfficialLink {
                site: "MANGA Plus".into(),
                url: "https://mangaplus.shueisha.co.jp/titles/100020".into(),
                language: Some("English".into()),
            }]
        );

        assert_eq!(
            detail.relations,
            vec![
                MangaRelation {
                    relation_type: "ADAPTATION".into(),
                    id: 21,
                    media_type: "ANIME".into(),
                    format: Some("TV".into()),
                    title: "ONE PIECE".into(),
                },
                MangaRelation {
                    relation_type: "SIDE_STORY".into(),
                    id: 108771,
                    media_type: "MANGA".into(),
                    format: Some("ONE_SHOT".into()),
                    title: "ROMANCE DAWN".into(),
                },
            ]
        );
    }

    #[test]
    fn detail_returns_none_for_adult_or_null_media() {
        let adult = serde_json::json!({
            "Media": {
                "id": 999,
                "isAdult": true,
                "title": { "romaji": "Adult", "english": null, "native": null }
            }
        });
        assert_eq!(parse_manga_detail(adult).unwrap(), None);
        assert_eq!(
            parse_manga_detail(serde_json::json!({ "Media": null })).unwrap(),
            None
        );
    }

    #[test]
    fn detail_handles_null_chapters_description_and_start_year() {
        let data = serde_json::json!({
            "Media": {
                "id": 42,
                "isAdult": false,
                "title": { "romaji": "Sample Manga", "english": null, "native": null },
                "coverImage": null,
                "countryOfOrigin": "KR",
                "status": "RELEASING",
                "format": "MANGA",
                "chapters": null,
                "siteUrl": "https://anilist.co/manga/42",
                "startDate": { "year": null },
                "description": null,
                "externalLinks": null,
                "relations": null
            }
        });
        let detail = parse_manga_detail(data).unwrap().expect("detail present");
        assert_eq!(detail.manga.title, "Sample Manga");
        assert_eq!(detail.manga.chapters, None);
        assert_eq!(detail.manga.start_year, None);
        assert_eq!(detail.description, None);
        assert!(detail.official_links.is_empty());
        assert!(detail.relations.is_empty());
    }

    #[test]
    fn detail_keeps_http_streaming_link_with_null_language_and_drops_unsafe_urls() {
        let data = serde_json::json!({
            "Media": {
                "id": 77,
                "isAdult": false,
                "title": { "romaji": "Links Test", "english": null, "native": null },
                "externalLinks": [
                    { "site": "Official Reader", "url": "http://example.com/read", "type": "STREAMING", "language": null },
                    { "site": "Twitter", "url": "https://twitter.com/example", "type": "SOCIAL", "language": "Japanese" },
                    { "site": "FTP", "url": "ftp://example.com/file", "type": "STREAMING", "language": null },
                    { "site": "Data", "url": "data:text/html,hi", "type": "STREAMING", "language": null },
                    { "site": "JS", "url": "javascript:void(0)", "type": "STREAMING", "language": null },
                    null
                ]
            }
        });
        let detail = parse_manga_detail(data).unwrap().expect("detail present");
        assert_eq!(
            detail.official_links,
            vec![OfficialLink {
                site: "Official Reader".into(),
                url: "http://example.com/read".into(),
                language: None,
            }]
        );
    }

    #[test]
    fn search_drops_adult_and_null_entries() {
        let data = serde_json::json!({
            "Page": {
                "media": [
                    null,
                    { "id": 1, "isAdult": true, "title": { "romaji": "Hidden", "english": null, "native": null } },
                    { "id": 2, "isAdult": false, "title": { "romaji": "Visible", "english": null, "native": null } }
                ]
            }
        });
        let results = parse_manga_search(data).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].id, 2);
        assert_eq!(results[0].title, "Visible");
    }

    #[tokio::test]
    async fn search_manga_blank_query_returns_empty_without_network() {
        assert!(search_manga("   ").await.unwrap().is_empty());
        assert!(search_manga("").await.unwrap().is_empty());
    }

    #[test]
    fn query_builders_include_required_arguments_and_fields() {
        let sq = search_query();
        assert!(sq.contains("query ($search: String)"));
        assert!(sq.contains("Page(page: 1, perPage: 25)"));
        assert!(sq.contains("media(search: $search, type: MANGA, isAdult: false, sort: SEARCH_MATCH)"));
        assert!(sq.contains(MANGA_CARD_FIELDS));

        let dq = detail_query();
        assert!(dq.contains("query ($id: Int)"));
        assert!(dq.contains("Media(id: $id, type: MANGA)"));
        assert!(dq.contains(MANGA_CARD_FIELDS));
        assert!(dq.contains("description(asHtml: false)"));
        assert!(dq.contains("externalLinks { site url type language }"));
        assert!(dq.contains("relations { edges { relationType node { id type format title { romaji english } } } }"));
    }
}
