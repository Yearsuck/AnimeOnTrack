//! Anime lists kept on AniList or MyAnimeList, read by user name (public lists only) or from
//! MyAnimeList's export file, as rows of this app's own library import (`AnimeExport`).

use crate::library_export::AnimeExport;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// The user, or their public list, does not exist. The frontend turns it into words.
pub const NOT_FOUND: &str = "list-not-found";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListState {
    Watching,
    Completed,
    Planned,
    Paused,
    Dropped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListEntry {
    pub anilist_id: Option<i64>,
    pub mal_id: Option<i64>,
    pub title: String,
    pub state: ListState,
    pub progress: i64,
    /// 0-10; both sites send 0 for "no score".
    pub score: f64,
    pub total: Option<i64>,
}

impl ListEntry {
    pub fn into_export(self) -> AnimeExport {
        use ListState::*;
        let planned = self.state == Planned;
        let completed = self.state == Completed;
        AnimeExport {
            title: self.title,
            anilist_id: self.anilist_id,
            sites: Vec::new(),
            // A completed show is not followed: following it would search it on the sites.
            followed: !planned && !completed,
            watched_externally: completed,
            backlog_status: planned.then(|| "want".to_string()),
            highest_seen_episode: if completed {
                self.progress.max(self.total.unwrap_or(0)) as f64
            } else if planned {
                0.0
            } else {
                self.progress as f64
            },
            total_episodes: self.total,
            last_seen_at: None,
            watch_status: match self.state {
                Paused => Some("paused".into()),
                Dropped => Some("dropped".into()),
                _ => None,
            },
            // The app keeps half points.
            user_score: (self.score > 0.0).then(|| (self.score * 2.0).round() / 2.0),
            user_note: None,
            watched_on: Default::default(),
        }
    }
}

/// The user name in what was typed: a name, or the address of a profile or a list.
pub fn user_name(typed: &str) -> Option<String> {
    let typed = typed.trim().trim_start_matches('@');
    let name = match typed.split_once("://").map(|(_, rest)| rest).or(typed.contains('/').then_some(typed)) {
        Some(address) => {
            let mut parts = address.split(['/', '?', '#']).filter(|p| !p.is_empty());
            parts.find(|p| matches!(*p, "user" | "profile" | "animelist"))?;
            parts.next()?
        }
        None => typed,
    };
    let ok = !name.is_empty() && name.chars().count() <= 40 && !name.chars().any(|c| c.is_control() || c == '/');
    ok.then(|| name.to_string())
}

// ---------- AniList ----------

pub const ANILIST_QUERY: &str = "query ($name: String, $chunk: Int) { MediaListCollection(userName: $name, type: ANIME, chunk: $chunk, perChunk: 500) { hasNextChunk lists { entries { status progress score(format: POINT_10_DECIMAL) media { id idMal episodes title { romaji english } } } } } }";

/// One answer of [`ANILIST_QUERY`]: its entries (a custom list repeats them) and whether more follow.
pub fn parse_anilist(data: &Value) -> (Vec<ListEntry>, bool) {
    let list = &data["MediaListCollection"];
    let entries = list["lists"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|l| l["entries"].as_array().into_iter().flatten())
        .filter_map(|e| {
            let media = &e["media"];
            let state = match e["status"].as_str()? {
                "CURRENT" => ListState::Watching,
                // Seen whole at least once.
                "COMPLETED" | "REPEATING" => ListState::Completed,
                "PLANNING" => ListState::Planned,
                "PAUSED" => ListState::Paused,
                "DROPPED" => ListState::Dropped,
                _ => return None,
            };
            let title = media["title"]["english"].as_str().or(media["title"]["romaji"].as_str())?;
            Some(ListEntry {
                anilist_id: Some(media["id"].as_i64()?),
                mal_id: media["idMal"].as_i64(),
                title: title.to_string(),
                state,
                progress: e["progress"].as_i64().unwrap_or(0),
                score: e["score"].as_f64().unwrap_or(0.0),
                total: media["episodes"].as_i64(),
            })
        })
        .collect();
    (entries, list["hasNextChunk"].as_bool().unwrap_or(false))
}

pub async fn fetch_anilist(name: &str) -> Result<Vec<ListEntry>> {
    let mut all: Vec<ListEntry> = Vec::new();
    let mut seen = HashSet::new();
    for chunk in 1..=40 {
        let data = match crate::anilist::user_list_chunk(ANILIST_QUERY, name, chunk).await {
            Ok(data) => data,
            // "User not found", and "Private User" for a list its owner hides.
            Err(e) if e.to_string().contains("not found") || e.to_string().contains("rivate") => bail!(NOT_FOUND),
            Err(e) => return Err(e),
        };
        let (entries, more) = parse_anilist(&data);
        all.extend(entries.into_iter().filter(|e| seen.insert(e.anilist_id)));
        if !more {
            break;
        }
    }
    Ok(all)
}

// ---------- MyAnimeList ----------

fn mal_state(raw: &str) -> Option<ListState> {
    Some(match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "watching" => ListState::Watching,
        "2" | "completed" => ListState::Completed,
        "3" | "on-hold" => ListState::Paused,
        "4" | "dropped" => ListState::Dropped,
        "6" | "plan to watch" => ListState::Planned,
        _ => return None,
    })
}

const MAL_PAGE: usize = 300;

/// A title that is only digits ("86") comes as a number.
fn text_of(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string).or_else(|| v.as_i64().map(|n| n.to_string())).filter(|s| !s.is_empty())
}

/// The entries of a page, and how many rows it had: one of an unknown state still fills the page.
pub fn parse_mal_page(body: &str) -> Result<(Vec<ListEntry>, usize)> {
    let rows: Vec<Value> = serde_json::from_str(body)?;
    let entries = rows
        .iter()
        .filter_map(|r| {
            Some(ListEntry {
                anilist_id: None,
                mal_id: Some(r["anime_id"].as_i64()?),
                title: text_of(&r["anime_title_eng"]).or_else(|| text_of(&r["anime_title"]))?,
                state: mal_state(&r["status"].as_i64()?.to_string())?,
                progress: r["num_watched_episodes"].as_i64().unwrap_or(0),
                score: r["score"].as_f64().unwrap_or(0.0),
                total: r["anime_num_episodes"].as_i64().filter(|n| *n > 0),
            })
        })
        .collect();
    Ok((entries, rows.len()))
}

pub async fn fetch_mal(name: &str) -> Result<Vec<ListEntry>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(format!("AnimeOnTrack/{}", env!("CARGO_PKG_VERSION")))
        .build()?;
    let mut all = Vec::new();
    for page in 0..60 {
        let url = format!(
            "https://myanimelist.net/animelist/{}/load.json?status=7&offset={}",
            urlencoding::encode(name),
            page * MAL_PAGE
        );
        let response = client.get(&url).send().await?;
        let status = response.status();
        // An unknown user and a hidden list both answer 400.
        if matches!(status.as_u16(), 400 | 403 | 404) && page == 0 {
            bail!(NOT_FOUND);
        }
        if !status.is_success() {
            return Err(anyhow!("MyAnimeList answered {status}"));
        }
        let (entries, rows) = parse_mal_page(&crate::manga::http::read_capped(response, 8 * 1024 * 1024).await?)?;
        all.extend(entries);
        if rows < MAL_PAGE {
            break;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    Ok(all)
}

/// MyAnimeList's own export (`animelist_*.xml`). A flat file of a known shape: each field is read
/// by its tag, with no XML parser.
pub fn parse_mal_export(xml: &str) -> Result<Vec<ListEntry>> {
    fn field<'a>(row: &'a str, tag: &str) -> Option<&'a str> {
        let (_, rest) = row.split_once(&format!("<{tag}>"))?;
        let (value, _) = rest.split_once(&format!("</{tag}>"))?;
        let value = value.trim();
        Some(value.strip_prefix("<![CDATA[").and_then(|v| v.strip_suffix("]]>")).unwrap_or(value).trim())
    }
    if !xml.contains("<myanimelist>") {
        bail!("not a MyAnimeList export");
    }
    Ok(xml
        .split("<anime>")
        .skip(1)
        .filter_map(|row| {
            let number = |tag| field(row, tag).and_then(|v| v.parse::<i64>().ok());
            Some(ListEntry {
                anilist_id: None,
                mal_id: Some(number("series_animedb_id")?),
                title: field(row, "series_title")?.to_string(),
                state: mal_state(field(row, "my_status")?)?,
                progress: number("my_watched_episodes").unwrap_or(0),
                score: number("my_score").unwrap_or(0) as f64,
                total: number("series_episodes").filter(|n| *n > 0),
            })
        })
        .collect())
}

/// Give each entry its AniList id. One AniList does not know keeps none and is matched by title.
pub async fn resolve_mal_ids(entries: &mut [ListEntry]) -> Result<()> {
    let ids: Vec<i64> = entries.iter().filter(|e| e.anilist_id.is_none()).filter_map(|e| e.mal_id).collect();
    let mut known: HashMap<i64, i64> = HashMap::new();
    for chunk in ids.chunks(500) {
        known.extend(crate::anilist::fetch_ids_by_mal(chunk).await?);
    }
    for e in entries.iter_mut().filter(|e| e.anilist_id.is_none()) {
        e.anilist_id = e.mal_id.and_then(|id| known.get(&id).copied());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_taken_from_what_people_paste() {
        for typed in [
            "Some One",
            " @Some One ",
            "https://anilist.co/user/Some One/animelist",
            "myanimelist.net/profile/Some One",
            "https://myanimelist.net/animelist/Some One?status=7",
        ] {
            assert_eq!(user_name(typed).as_deref(), Some("Some One"), "{typed}");
        }
        for typed in ["", "  ", "https://anilist.co/anime/1", "a/b"] {
            assert_eq!(user_name(typed), None, "{typed}");
        }
    }

    #[test]
    fn anilist_entries_keep_state_progress_and_score() {
        let entry = |id: i64, status: &str, progress: i64, score: f64| {
            serde_json::json!({"status": status, "progress": progress, "score": score,
                "media": {"id": id, "idMal": 7, "episodes": 24, "title": {"romaji": "R", "english": null}}})
        };
        let data = serde_json::json!({"MediaListCollection": {"hasNextChunk": true, "lists": [
            {"entries": [entry(1, "COMPLETED", 24, 8.7), entry(2, "CURRENT", 5, 0.0)]},
            {"entries": [entry(3, "PLANNING", 0, 0.0), entry(4, "DROPPED", 3, 2.0), entry(5, "REPEATING", 2, 0.0)]},
        ]}});
        let (entries, more) = parse_anilist(&data);
        assert!(more);
        let rows: Vec<AnimeExport> = entries.into_iter().map(ListEntry::into_export).collect();
        assert!(rows[0].watched_externally && !rows[0].followed, "a finished show is not looked up on the sites");
        assert_eq!((rows[0].highest_seen_episode, rows[0].user_score), (24.0, Some(8.5)));
        assert!(rows[1].followed && rows[1].user_score.is_none(), "0 means no score");
        assert_eq!(rows[1].highest_seen_episode, 5.0);
        assert_eq!((rows[2].backlog_status.as_deref(), rows[2].followed), (Some("want"), false));
        assert_eq!((rows[3].watch_status.as_deref(), rows[3].followed), (Some("dropped"), true));
        assert_eq!((rows[4].watched_externally, rows[4].highest_seen_episode), (true, 24.0));
    }

    #[test]
    fn a_mal_page_reads_numeric_titles_and_unknown_totals() {
        let body = r#"[
            {"status":1,"score":9,"num_watched_episodes":623,"anime_title":"One Piece","anime_title_eng":"","anime_num_episodes":0,"anime_id":21},
            {"status":2,"score":0,"num_watched_episodes":11,"anime_title":86,"anime_title_eng":86,"anime_num_episodes":11,"anime_id":41457},
            {"status":9,"anime_title":"?","anime_id":1}
        ]"#;
        let (rows, counted) = parse_mal_page(body).unwrap();
        assert!(counted >= rows.len());
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].title.as_str(), rows[0].total, rows[0].state), ("One Piece", None, ListState::Watching));
        assert_eq!((rows[1].title.as_str(), rows[1].state), ("86", ListState::Completed));
    }

    #[test]
    fn a_mal_export_file_is_read() {
        let xml = "<?xml version=\"1.0\"?>\n<myanimelist>\n<myinfo><user_name>x</user_name></myinfo>
            <anime>\n<series_animedb_id>1535</series_animedb_id>\n<series_title><![CDATA[Death Note]]></series_title>
            <series_episodes>37</series_episodes><my_watched_episodes>37</my_watched_episodes>
            <my_score>9</my_score><my_status>Completed</my_status></anime>
            <anime><series_animedb_id>21</series_animedb_id><series_title><![CDATA[One Piece]]></series_title>
            <series_episodes>0</series_episodes><my_watched_episodes>4</my_watched_episodes>
            <my_score>0</my_score><my_status>On-Hold</my_status></anime></myanimelist>";
        let rows = parse_mal_export(xml).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].title.as_str(), rows[0].mal_id, rows[0].score), ("Death Note", Some(1535), 9.0));
        assert_eq!((rows[1].state, rows[1].total), (ListState::Paused, None));
        assert!(parse_mal_export("<html></html>").is_err());
    }

    /// `AOT_ANILIST_USER=.. AOT_MAL_USER=.. cargo test --lib live_user_lists -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "network"]
    async fn live_user_lists() {
        if let Ok(name) = std::env::var("AOT_ANILIST_USER") {
            let at = std::time::Instant::now();
            println!("anilist: {} entries in {:?}", fetch_anilist(&name).await.unwrap().len(), at.elapsed());
        }
        if let Ok(name) = std::env::var("AOT_MAL_USER") {
            let at = std::time::Instant::now();
            let mut rows = fetch_mal(&name).await.unwrap();
            println!("mal: {} entries in {:?}", rows.len(), at.elapsed());
            resolve_mal_ids(&mut rows).await.unwrap();
            let missing: Vec<&str> = rows.iter().filter(|r| r.anilist_id.is_none()).map(|r| r.title.as_str()).collect();
            println!("resolved in {:?}, {} unknown to AniList: {missing:?}", at.elapsed(), missing.len());
        }
        assert_eq!(fetch_anilist("zzqqnouser99817").await.unwrap_err().to_string(), NOT_FOUND);
        assert_eq!(fetch_mal("zzqqnouser99817").await.unwrap_err().to_string(), NOT_FOUND);
    }
}
