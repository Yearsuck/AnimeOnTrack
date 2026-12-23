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
    #[serde(default)]
    pub average_score: Option<i64>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub banner_url: Option<String>,
    #[serde(default)]
    pub volumes: Option<i64>,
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
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub year: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaDetail {
    pub manga: CatalogManga,
    pub description: Option<String>,
    pub official_links: Vec<OfficialLink>,
    pub relations: Vec<MangaRelation>,
    /// Who wrote it (the anime detail shows the studio in the same place).
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub tags: Vec<MangaTag>,
}

/// Shaped like the anime catalogue's tags, so one panel draws both.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaTag {
    pub name: String,
    pub rank: i64,
}

pub(super) const MANGA_CARD_FIELDS: &str = r#"id
      isAdult
      title { romaji english native }
      coverImage { large }
      countryOfOrigin
      status
      format
      chapters
      siteUrl
      startDate { year }
      averageScore
      genres
      bannerImage
      volumes
      popularity"#;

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
      relations {{ edges {{ relationType node {{ id type format title {{ romaji english }} coverImage {{ large }} startDate {{ year }} }} }} }}
      staff(sort: RELEVANCE, perPage: 4) {{ edges {{ role node {{ name {{ full }} }} }} }}
      tags {{ name rank isMediaSpoiler }}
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
    #[serde(rename = "averageScore", default)]
    average_score: Option<i64>,
    #[serde(default)]
    genres: Option<Vec<Option<String>>>,
    #[serde(rename = "bannerImage", default)]
    banner_image: Option<String>,
    #[serde(default)]
    volumes: Option<i64>,
    #[serde(default)]
    staff: Option<RawStaff>,
    #[serde(default)]
    tags: Option<Vec<RawTag>>,
    #[serde(default)]
    popularity: Option<i64>,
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
struct RawStaff {
    #[serde(default)]
    edges: Option<Vec<Option<RawStaffEdge>>>,
}

#[derive(Debug, Deserialize)]
struct RawStaffEdge {
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    node: Option<RawStaffNode>,
}

#[derive(Debug, Deserialize)]
struct RawStaffNode {
    #[serde(default)]
    name: Option<RawStaffName>,
}

#[derive(Debug, Deserialize)]
struct RawStaffName {
    #[serde(default)]
    full: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawTag {
    name: String,
    #[serde(default)]
    rank: Option<i64>,
    #[serde(rename = "isMediaSpoiler", default)]
    is_media_spoiler: Option<bool>,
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
    #[serde(rename = "coverImage", default)]
    cover_image: Option<RawCoverImage>,
    #[serde(rename = "startDate", default)]
    start_date: Option<RawStartDate>,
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
        average_score: m.average_score,
        genres: m.genres.into_iter().flatten().filter_map(clean_opt).collect(),
        banner_url: clean_opt(m.banner_image),
        volumes: m.volumes,
    }
}

/// The writer: the first credit for the story, else the first one listed.
fn parse_author(raw: Option<RawStaff>) -> Option<String> {
    let credits: Vec<(String, String)> = raw
        .and_then(|s| s.edges)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.role.unwrap_or_default(), clean_opt(e.node?.name?.full)?)))
        .collect();
    let story = credits.iter().find(|(role, _)| role.contains("Story") || role.contains("Original Creator"));
    story.or(credits.first()).map(|(_, name)| name.clone())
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
            cover_url: node.cover_image.and_then(|c| clean_opt(c.large)),
            year: node.start_date.and_then(|d| d.year),
        });
    }
    relations
}

pub fn parse_manga_search(data: serde_json::Value) -> Result<Vec<CatalogManga>> {
    Ok(parse_page(data)?.into_iter().map(|(_, m)| m).collect())
}

/// A page of results with each title's popularity, used to merge queries.
pub(super) fn parse_page(data: serde_json::Value) -> Result<Vec<(i64, CatalogManga)>> {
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
        .map(|m| (m.popularity.unwrap_or(0), into_catalog_manga(m)))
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
    let author = parse_author(media.staff.take());
    let tags = media.tags.take().into_iter().flatten()
        .filter(|t| t.is_media_spoiler != Some(true))
        .map(|t| MangaTag { name: t.name, rank: t.rank.unwrap_or(0) })
        .collect();
    let manga = into_catalog_manga(media);

    Ok(Some(MangaDetail {
        manga,
        description,
        official_links,
        relations,
        author,
        tags,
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

/// Items per browse page.
pub const BROWSE_PER_PAGE: i64 = 24;

/// A catalogue rail. `Genre` carries its genre.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum BrowseRail {
    Trending,
    Popular,
    Manhwa,
    Manhua,
    New,
    /// Light novels: `type: MANGA` on AniList, `format: NOVEL`.
    Novel,
    Genre(String),
}

impl BrowseRail {
    pub fn parse(rail: &str, genre: Option<&str>) -> Result<Self> {
        Ok(match rail {
            "trending" => Self::Trending,
            "popular" => Self::Popular,
            "manhwa" => Self::Manhwa,
            "manhua" => Self::Manhua,
            "new" => Self::New,
            "novel" => Self::Novel,
            "genre" => {
                let g = genre.map(str::trim).filter(|g| !g.is_empty());
                match g {
                    Some(g) => Self::Genre(g.to_string()),
                    None => return Err(anyhow!("manga browse rail 'genre' needs a genre")),
                }
            }
            other => return Err(anyhow!("unknown manga browse rail '{other}'")),
        })
    }

    /// The name `parse` takes.
    pub fn id(&self) -> &'static str {
        match self {
            Self::Trending => "trending",
            Self::Popular => "popular",
            Self::Manhwa => "manhwa",
            Self::Manhua => "manhua",
            Self::New => "new",
            Self::Novel => "novel",
            Self::Genre(_) => "genre",
        }
    }

    /// The `media(...)` filter arguments for this rail. `$genre` and
    /// `$startFrom` are declared only for the rails that use them.
    fn media_args(&self) -> &'static str {
        match self {
            Self::Trending => "sort: TRENDING_DESC",
            Self::Popular => "sort: POPULARITY_DESC",
            Self::Manhwa => "countryOfOrigin: \"KR\", status: RELEASING, sort: POPULARITY_DESC",
            Self::Manhua => "status: RELEASING, sort: POPULARITY_DESC",
            Self::New => "status: RELEASING, startDate_greater: $startFrom, sort: START_DATE_DESC",
            Self::Novel => "format: NOVEL, sort: POPULARITY_DESC",
            Self::Genre(_) => "genre_in: [$genre], sort: POPULARITY_DESC",
        }
    }

    fn extra_var_decl(&self) -> &'static str {
        match self {
            Self::New => ", $startFrom: FuzzyDateInt",
            Self::Genre(_) => ", $genre: String",
            _ => "",
        }
    }
}

/// AniList takes one `countryOfOrigin` per query, so manhua needs two.
fn browse_queries(rail: &BrowseRail) -> Vec<String> {
    match rail {
        BrowseRail::Manhua => ["CN", "TW"]
            .iter()
            .map(|c| browse_query(rail, &format!("countryOfOrigin: \"{c}\", ")))
            .collect(),
        _ => vec![browse_query(rail, "")],
    }
}

fn browse_query(rail: &BrowseRail, country: &str) -> String {
    format!(
        r#"query ($page: Int{decl}) {{
  Page(page: $page, perPage: {BROWSE_PER_PAGE}) {{
    media(type: MANGA, isAdult: false, {country}{args}) {{
      {MANGA_CARD_FIELDS}
    }}
  }}
}}"#,
        decl = rail.extra_var_decl(),
        args = rail.media_args(),
    )
}

/// `YYYYMMDD` for AniList's FuzzyDateInt.
fn fuzzy_date(date: chrono::NaiveDate) -> i64 {
    use chrono::Datelike;
    i64::from(date.year()) * 10_000 + i64::from(date.month()) * 100 + i64::from(date.day())
}

fn browse_variables(rail: &BrowseRail, page: i64, today: chrono::NaiveDate) -> serde_json::Value {
    let mut vars = serde_json::json!({ "page": page.max(1) });
    match rail {
        BrowseRail::New => {
            let from = today - chrono::Duration::days(90);
            vars["startFrom"] = serde_json::json!(fuzzy_date(from));
        }
        BrowseRail::Genre(g) => vars["genre"] = serde_json::json!(g),
        _ => {}
    }
    vars
}

const GENRE_QUERY: &str = "query { GenreCollection }";

pub fn parse_genre_collection(data: serde_json::Value) -> Result<Vec<String>> {
    #[derive(Deserialize)]
    struct Raw {
        #[serde(rename = "GenreCollection")]
        genres: Option<Vec<Option<String>>>,
    }
    let parsed: Raw = serde_json::from_value(data)
        .map_err(|e| anyhow!("AniList genre collection had an unexpected shape: {e}"))?;
    let Some(genres) = parsed.genres else {
        return Err(anyhow!("AniList genre collection was null"));
    };
    Ok(genres
        .into_iter()
        .flatten()
        .map(|g| g.trim().to_string())
        .filter(|g| !g.is_empty() && !g.eq_ignore_ascii_case("Hentai"))
        .collect())
}

/// Merge several result pages, most popular first, one entry per id.
fn merge_by_popularity(pages: Vec<Vec<(i64, CatalogManga)>>) -> Vec<CatalogManga> {
    let mut all: Vec<(i64, CatalogManga)> = pages.into_iter().flatten().collect();
    all.sort_by_key(|(popularity, _)| std::cmp::Reverse(*popularity));
    let mut seen = std::collections::HashSet::new();
    all.into_iter()
        .filter(|(_, m)| seen.insert(m.id))
        .map(|(_, m)| m)
        .collect()
}

/// One page of a rail. Manhua merges a CN and a TW page, so it can hold up to
/// twice `BROWSE_PER_PAGE`; truncating would lose titles between pages.
pub async fn browse_manga(rail: &BrowseRail, page: i64) -> Result<Vec<CatalogManga>> {
    let today = chrono::Local::now().date_naive();
    let variables = browse_variables(rail, page, today);
    let mut pages = Vec::new();
    for query in browse_queries(rail) {
        let body = serde_json::json!({ "query": query, "variables": variables });
        let (data, _) =
            post_graphql_as(body, &format!("manga browse {rail:?}"), Priority::Interactive).await?;
        pages.push(parse_page(data)?);
    }
    Ok(merge_by_popularity(pages))
}

/// The first page of every rail of the catalogue's first screen.
const HOME_RAILS: [BrowseRail; 6] = [
    BrowseRail::Trending,
    BrowseRail::Popular,
    BrowseRail::Manhwa,
    BrowseRail::Manhua,
    BrowseRail::New,
    BrowseRail::Novel,
];

/// One aliased `Page` per rail (two for manhua, one per country), so they cost one request.
fn home_query() -> String {
    let mut pages = String::new();
    for rail in &HOME_RAILS {
        let countries: &[&str] = if *rail == BrowseRail::Manhua { &["CN", "TW"] } else { &[""] };
        for country in countries {
            let filter = if country.is_empty() { String::new() } else { format!("countryOfOrigin: \"{country}\", ") };
            pages.push_str(&format!(
                "  {}{country}: Page(page: 1, perPage: {BROWSE_PER_PAGE}) {{ media(type: MANGA, isAdult: false, {filter}{}) {{ ...card }} }}\n",
                rail.id(),
                rail.media_args(),
            ));
        }
    }
    format!("query ($startFrom: FuzzyDateInt) {{\n{pages}}}\nfragment card on Media {{\n      {MANGA_CARD_FIELDS}\n}}")
}

fn parse_home(mut data: serde_json::Value) -> Result<Vec<(BrowseRail, Vec<CatalogManga>)>> {
    let mut page = |alias: String| -> Result<Vec<(i64, CatalogManga)>> {
        parse_page(serde_json::json!({ "Page": data[&alias].take() }))
    };
    HOME_RAILS
        .iter()
        .map(|rail| {
            let items = if *rail == BrowseRail::Manhua {
                merge_by_popularity(vec![page("manhuaCN".into())?, page("manhuaTW".into())?])
            } else {
                page(rail.id().into())?.into_iter().map(|(_, m)| m).collect()
            };
            Ok((rail.clone(), items))
        })
        .collect()
}

pub async fn browse_home() -> Result<Vec<(BrowseRail, Vec<CatalogManga>)>> {
    let variables = browse_variables(&BrowseRail::New, 1, chrono::Local::now().date_naive());
    let body = serde_json::json!({ "query": home_query(), "variables": { "startFrom": variables["startFrom"] } });
    let (data, _) = post_graphql_as(body, "manga home rails", Priority::Interactive).await?;
    parse_home(data)
}

pub async fn fetch_manga_genres() -> Result<Vec<String>> {
    let body = serde_json::json!({ "query": GENRE_QUERY });
    let (data, _) = post_graphql_as(body, "manga genres", Priority::Interactive).await?;
    parse_genre_collection(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_query_asks_every_rail_once_and_its_answer_is_split_back() {
        let query = home_query();
        assert_eq!(query.matches("Page(page: 1").count(), 7);
        assert_eq!(query.matches('{').count(), query.matches('}').count());
        assert!(query.contains("manhuaTW: Page") && query.contains("countryOfOrigin: \"TW\""));
        let page = |id: i64, popularity: i64| serde_json::json!({ "media": [{ "id": id, "popularity": popularity, "title": { "romaji": "T" } }] });
        let data = serde_json::json!({
            "trending": page(1, 1), "popular": page(2, 1), "manhwa": page(3, 1), "manhuaCN": page(4, 1),
            "manhuaTW": page(5, 9), "new": page(6, 1), "novel": page(7, 1),
        });
        let rails = parse_home(data).unwrap();
        let ids = |rail: BrowseRail| -> Vec<i64> {
            rails.iter().find(|(r, _)| *r == rail).unwrap().1.iter().map(|m| m.id).collect()
        };
        assert_eq!(ids(BrowseRail::Manhua), [5, 4]);
        assert_eq!(ids(BrowseRail::Novel), [7]);
        assert!(parse_home(serde_json::json!({ "trending": null })).is_err());
    }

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
                average_score: None,
                genres: vec![],
                banner_url: None,
                volumes: None,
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
                average_score: None,
                genres: vec![],
                banner_url: None,
                volumes: None,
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
                    cover_url: None,
                    year: None,
                },
                MangaRelation {
                    relation_type: "SIDE_STORY".into(),
                    id: 108771,
                    media_type: "MANGA".into(),
                    format: Some("ONE_SHOT".into()),
                    title: "ROMANCE DAWN".into(),
                    cover_url: None,
                    year: None,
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
    fn detail_carries_author_tags_banner_and_related_covers() {
        let data = serde_json::json!({ "Media": {
            "id": 1, "title": { "romaji": "T" }, "genres": ["Action", null], "bannerImage": "https://x/b.jpg", "volumes": 12,
            "staff": { "edges": [
                { "role": "Art", "node": { "name": { "full": "Drawer" } } },
                { "role": "Story", "node": { "name": { "full": "Writer" } } }
            ] },
            "tags": [{ "name": "Pirates", "rank": 97 }, { "name": "Twist", "rank": 90, "isMediaSpoiler": true }],
            "relations": { "edges": [{ "relationType": "ADAPTATION", "node": {
                "id": 2, "type": "ANIME", "title": { "romaji": "A" }, "coverImage": { "large": "https://x/c.jpg" }, "startDate": { "year": 1999 }
            } }] }
        } });
        let detail = parse_manga_detail(data).unwrap().unwrap();
        assert_eq!(detail.author.as_deref(), Some("Writer"));
        assert_eq!(detail.tags, vec![MangaTag { name: "Pirates".into(), rank: 97 }]);
        assert_eq!((detail.manga.genres.len(), detail.manga.volumes), (1, Some(12)));
        assert_eq!(detail.relations[0].cover_url.as_deref(), Some("https://x/c.jpg"));
        assert_eq!(detail.relations[0].year, Some(1999));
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

    #[test]
    fn browse_rails_parse_and_genre_needs_a_genre() {
        assert_eq!(BrowseRail::parse("trending", None).unwrap(), BrowseRail::Trending);
        assert_eq!(BrowseRail::parse("manhwa", None).unwrap(), BrowseRail::Manhwa);
        assert_eq!(
            BrowseRail::parse("genre", Some(" Action ")).unwrap(),
            BrowseRail::Genre("Action".into())
        );
        assert_eq!(BrowseRail::parse("novel", None).unwrap(), BrowseRail::Novel);
        assert!(BrowseRail::parse("genre", None).is_err());
        assert!(BrowseRail::parse("genre", Some("  ")).is_err());
        assert!(BrowseRail::parse("bogus", None).is_err());
    }

    #[test]
    fn browse_queries_use_the_right_sort_and_filters_and_never_adult() {
        let q = |r: BrowseRail| browse_queries(&r).join("
");
        assert!(q(BrowseRail::Trending).contains("sort: TRENDING_DESC"));
        assert!(q(BrowseRail::Popular).contains("sort: POPULARITY_DESC"));
        let kr = q(BrowseRail::Manhwa);
        assert!(kr.contains("countryOfOrigin: \"KR\"") && kr.contains("status: RELEASING"));
        let cn = browse_queries(&BrowseRail::Manhua);
        assert_eq!(cn.len(), 2);
        assert!(cn[0].contains("countryOfOrigin: \"CN\""));
        assert!(cn[1].contains("countryOfOrigin: \"TW\""));
        let novel = q(BrowseRail::Novel);
        assert!(novel.contains("format: NOVEL, sort: POPULARITY_DESC"));
        let new = q(BrowseRail::New);
        assert!(new.contains("START_DATE_DESC") && new.contains("startDate_greater: $startFrom"));
        assert!(new.contains("$startFrom: FuzzyDateInt"));
        let g = q(BrowseRail::Genre("Action".into()));
        assert!(g.contains("genre_in: [$genre]") && g.contains("$genre: String"));
        for r in [BrowseRail::Trending, BrowseRail::New, BrowseRail::Genre("x".into())] {
            let s = q(r);
            assert!(s.contains("type: MANGA, isAdult: false"));
            assert!(!s.contains("format_in"));
            assert!(s.contains("perPage: 24"));
            assert!(s.contains("averageScore"));
        }
    }

    #[test]
    fn browse_variables_carry_page_genre_and_a_90_day_window() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        let v = browse_variables(&BrowseRail::New, 0, today);
        assert_eq!(v["page"], 1);
        assert_eq!(v["startFrom"], 20260910);
        let v = browse_variables(&BrowseRail::Genre("Drama".into()), 3, today);
        assert_eq!(v["page"], 3);
        assert_eq!(v["genre"], "Drama");
        assert!(browse_variables(&BrowseRail::Trending, 2, today).get("startFrom").is_none());
    }

    #[test]
    fn browse_parses_average_score_and_drops_adult() {
        let data = serde_json::json!({
            "Page": { "media": [
                { "id": 5, "isAdult": false, "averageScore": 87, "countryOfOrigin": "KR",
                  "title": { "romaji": "Solo", "english": "Solo Leveling", "native": null } },
                { "id": 6, "isAdult": true, "averageScore": 90,
                  "title": { "romaji": "No", "english": null, "native": null } }
            ] }
        });
        let r = parse_manga_search(data).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].average_score, Some(87));
        assert_eq!(r[0].title, "Solo Leveling");
    }

    #[test]
    fn cn_and_kr_items_keep_their_country() {
        let data = serde_json::json!({
            "Page": { "media": [
                { "id": 1, "countryOfOrigin": "CN", "title": { "romaji": "Manhua" } },
                { "id": 2, "countryOfOrigin": "KR", "title": { "romaji": "Manhwa" } }
            ] }
        });
        let r = parse_manga_search(data).unwrap();
        assert_eq!(r[0].country.as_deref(), Some("CN"));
        assert_eq!(r[1].country.as_deref(), Some("KR"));
    }

    #[test]
    fn merge_orders_by_popularity_and_dedupes_by_id() {
        let page = |items: serde_json::Value| {
            parse_page(serde_json::json!({ "Page": { "media": items } })).unwrap()
        };
        let merged = merge_by_popularity(vec![
            page(serde_json::json!([{ "id": 1, "popularity": 50 }, { "id": 2, "popularity": 10 }])),
            page(serde_json::json!([{ "id": 3, "popularity": 30 }, { "id": 1, "popularity": 50 }])),
        ]);
        let ids: Vec<i64> = merged.iter().map(|m| m.id).collect();
        assert_eq!(ids, vec![1, 3, 2]);
    }

    #[test]
    fn genre_collection_drops_hentai_and_blanks() {
        let data = serde_json::json!({
            "GenreCollection": ["Action", "Hentai", null, " ", "Drama", "hentai"]
        });
        assert_eq!(parse_genre_collection(data).unwrap(), vec!["Action", "Drama"]);
        assert!(parse_genre_collection(serde_json::json!({ "GenreCollection": null })).is_err());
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
        assert!(dq.contains("title { romaji english } coverImage { large } startDate { year } } } }"));
        assert_eq!(dq.matches('{').count(), dq.matches('}').count());
    }
}
