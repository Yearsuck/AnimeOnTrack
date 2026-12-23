//! Filtered manga catalogue: the same filters the anime catalogue answers from its local
//! mirror, asked to AniList. Only the arguments in use are declared, because AniList treats a
//! null one as a filter.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::manga::{parse_page, CatalogManga, BROWSE_PER_PAGE, MANGA_CARD_FIELDS};
use super::{post_graphql_as, Priority};

/// Dates are `YYYYMMDD`; scores 0-100, both ends included.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MangaFilter {
    pub search: Option<String>,
    pub genres: Vec<String>,
    /// `manga` | `manhwa` | `manhua` | `novel` | `oneshot`
    pub format: Option<String>,
    pub status: Option<String>,
    pub min_score: Option<i64>,
    pub max_score: Option<i64>,
    pub from_date: Option<i64>,
    pub to_date: Option<i64>,
    /// `popularity` (default) | `trending` | `score_desc` | `score_asc` | `newest` | `oldest` | `title`
    pub sort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaPage {
    pub items: Vec<CatalogManga>,
    pub has_next_page: bool,
}

fn sort_of(filter: &MangaFilter) -> &'static str {
    match filter.sort.as_deref() {
        Some("trending") => "TRENDING_DESC",
        Some("score_desc") => "SCORE_DESC",
        Some("score_asc") => "SCORE",
        Some("newest") => "START_DATE_DESC",
        Some("oldest") => "START_DATE",
        Some("title") => "TITLE_ROMAJI",
        _ if filter.search.as_deref().is_some_and(|s| !s.trim().is_empty()) => "SEARCH_MATCH",
        _ => "POPULARITY_DESC",
    }
}

/// AniList takes one `countryOfOrigin` per query, so manhua asks for two lists.
fn countries(format: Option<&str>) -> &'static [&'static str] {
    match format {
        Some("manga") => &["JP"],
        Some("manhwa") => &["KR"],
        Some("manhua") => &["CN", "TW"],
        _ => &[],
    }
}

fn request(filter: &MangaFilter, page: i64) -> serde_json::Value {
    let mut decl = vec!["$page: Int".to_string()];
    let mut args = vec!["type: MANGA".to_string(), "isAdult: false".to_string()];
    let mut vars = json!({ "page": page.max(1) });
    let mut add = |name: &str, kind: &str, arg: &str, value: serde_json::Value| {
        decl.push(format!("${name}: {kind}"));
        args.push(format!("{arg}: ${name}"));
        vars[name] = value;
    };
    if let Some(text) = filter.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        add("search", "String", "search", json!(text));
    }
    if !filter.genres.is_empty() {
        add("genres", "[String]", "genre_in", json!(filter.genres));
    }
    if let Some(status) = filter.status.as_deref().filter(|s| !s.is_empty()) {
        add("status", "MediaStatus", "status", json!(status));
    }
    // AniList's comparisons are strict.
    if let Some(min) = filter.min_score {
        add("minScore", "Int", "averageScore_greater", json!(min - 1));
    }
    if let Some(max) = filter.max_score {
        add("maxScore", "Int", "averageScore_lesser", json!(max + 1));
    }
    if let Some(from) = filter.from_date {
        add("from", "FuzzyDateInt", "startDate_greater", json!(from - 1));
    }
    if let Some(to) = filter.to_date {
        add("to", "FuzzyDateInt", "startDate_lesser", json!(to + 1));
    }
    match filter.format.as_deref() {
        Some("novel") => args.push("format: NOVEL".into()),
        Some("oneshot") => args.push("format: ONE_SHOT".into()),
        // Novels have a country too, but they are their own format here.
        Some("manga" | "manhwa" | "manhua") => args.push("format_not: NOVEL".into()),
        _ => {}
    }
    args.push(format!("sort: {}", sort_of(filter)));
    let args = args.join(", ");
    let list = |alias: &str, country: &str| {
        format!(
            "  {alias}: Page(page: $page, perPage: {BROWSE_PER_PAGE}) {{ pageInfo {{ hasNextPage }} media({args}{country}) {{ ...card }} }}\n"
        )
    };
    let countries = countries(filter.format.as_deref());
    let pages: String = if countries.is_empty() {
        list("p0", "")
    } else {
        countries.iter().enumerate().map(|(i, c)| list(&format!("p{i}"), &format!(", countryOfOrigin: \"{c}\""))).collect()
    };
    json!({
        "query": format!("query ({}) {{\n{pages}}}\nfragment card on Media {{\n      {MANGA_CARD_FIELDS}\n}}", decl.join(", ")),
        "variables": vars,
    })
}

/// Puts two lists back in the order AniList gave each of them.
fn merge(mut lists: Vec<Vec<(i64, CatalogManga)>>, sort: &str) -> Vec<CatalogManga> {
    if lists.len() < 2 {
        return lists.pop().unwrap_or_default().into_iter().map(|(_, m)| m).collect();
    }
    let mut all: Vec<(i64, CatalogManga)> = lists.into_iter().flatten().collect();
    match sort {
        "SCORE_DESC" => all.sort_by_key(|(_, m)| std::cmp::Reverse(m.average_score)),
        "SCORE" => all.sort_by_key(|(_, m)| m.average_score),
        "START_DATE_DESC" => all.sort_by_key(|(_, m)| std::cmp::Reverse(m.start_year)),
        "START_DATE" => all.sort_by_key(|(_, m)| m.start_year),
        "TITLE_ROMAJI" => all.sort_by_key(|(_, m)| m.title_romaji.as_deref().unwrap_or(&m.title).to_lowercase()),
        _ => all.sort_by_key(|(popularity, _)| std::cmp::Reverse(*popularity)),
    }
    all.into_iter().map(|(_, m)| m).collect()
}

fn parse(mut data: serde_json::Value, sort: &str) -> Result<MangaPage> {
    let mut lists = Vec::new();
    let mut has_next_page = false;
    for alias in ["p0", "p1"] {
        let page = data[alias].take();
        if alias == "p1" && page.is_null() {
            continue;
        }
        has_next_page |= page["pageInfo"]["hasNextPage"].as_bool().unwrap_or(false);
        lists.push(parse_page(json!({ "Page": page }))?);
    }
    Ok(MangaPage { items: merge(lists, sort), has_next_page })
}

pub async fn filtered_manga(filter: &MangaFilter, page: i64) -> Result<MangaPage> {
    let (data, _) = post_graphql_as(request(filter, page), "manga results", Priority::Interactive).await?;
    parse(data, sort_of(filter))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(filter: &MangaFilter) -> String {
        request(filter, 1)["query"].as_str().unwrap().to_string()
    }

    #[test]
    fn only_the_filters_in_use_are_sent() {
        let plain = query(&MangaFilter::default());
        assert!(plain.contains("query ($page: Int)") && plain.contains("sort: POPULARITY_DESC"));
        assert!(!plain.contains("genre_in") && !plain.contains("startDate_") && !plain.contains("countryOfOrigin:"));
        assert_eq!(plain.matches('{').count(), plain.matches('}').count());

        let filter = MangaFilter {
            genres: vec!["Action".into()],
            status: Some("FINISHED".into()),
            min_score: Some(80),
            from_date: Some(20200101),
            to_date: Some(20291231),
            sort: Some("newest".into()),
            ..Default::default()
        };
        let sent = request(&filter, 3);
        assert_eq!(sent["variables"]["minScore"], 79);
        assert_eq!(sent["variables"]["from"], 20200100);
        assert_eq!(sent["variables"]["to"], 20291232);
        assert_eq!(sent["variables"]["page"], 3);
        let text = sent["query"].as_str().unwrap();
        assert!(text.contains("$status: MediaStatus") && text.contains("sort: START_DATE_DESC"));
    }

    #[test]
    fn a_search_sorts_by_match_unless_another_order_was_chosen() {
        let mut filter = MangaFilter { search: Some(" berserk ".into()), ..Default::default() };
        assert!(query(&filter).contains("sort: SEARCH_MATCH"));
        assert_eq!(request(&filter, 1)["variables"]["search"], "berserk");
        filter.sort = Some("score_desc".into());
        assert!(query(&filter).contains("sort: SCORE_DESC"));
    }

    #[test]
    fn formats_map_to_country_and_novels_stay_apart() {
        let of = |f: &str| query(&MangaFilter { format: Some(f.into()), ..Default::default() });
        assert!(of("manhwa").contains("countryOfOrigin: \"KR\"") && of("manhwa").contains("format_not: NOVEL"));
        assert!(of("manhua").contains("p1: Page") && of("manhua").contains("countryOfOrigin: \"TW\""));
        assert!(of("novel").contains("format: NOVEL") && !of("novel").contains("countryOfOrigin:"));
    }

    #[test]
    fn two_lists_are_merged_in_the_chosen_order() {
        let list = |id: i64, score: i64, next: bool| {
            json!({ "pageInfo": { "hasNextPage": next }, "media": [{ "id": id, "averageScore": score, "title": { "romaji": "T" } }] })
        };
        let page = parse(json!({ "p0": list(1, 70, false), "p1": list(2, 90, true) }), "SCORE_DESC").unwrap();
        assert_eq!(page.items.iter().map(|m| m.id).collect::<Vec<_>>(), [2, 1]);
        assert!(page.has_next_page);
        assert!(parse(json!({}), "SCORE_DESC").is_err());
    }

    #[tokio::test]
    #[ignore = "asks AniList"]
    async fn live_genres_narrow_and_the_page_parses() {
        let filter = MangaFilter {
            genres: vec!["Action".into(), "Romance".into()],
            format: Some("manhwa".into()),
            status: Some("RELEASING".into()),
            min_score: Some(70),
            ..Default::default()
        };
        let page = filtered_manga(&filter, 1).await.unwrap();
        assert!(!page.items.is_empty());
        for m in &page.items {
            println!("{} {:?} {:?} {:?}", m.title, m.genres, m.country, m.average_score);
            assert_eq!(m.country.as_deref(), Some("KR"));
        }
    }
}
