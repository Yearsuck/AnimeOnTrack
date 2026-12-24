//! Library export: the user's own data as JSON or CSV.
//!
//! Pure formatting. The rows come from `db/export.rs` (read-only, cross-site).

use crate::db::watch_dates::WatchDates;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimeExport {
    pub title: String,
    pub anilist_id: Option<i64>,
    /// Site ids (`animeflv`, ...) that carry the title.
    pub sites: Vec<String>,
    pub followed: bool,
    /// "Ya lo vi": watched outside the app.
    pub watched_externally: bool,
    /// `want` or `discarded` from the swipe deck.
    pub backlog_status: Option<String>,
    /// Highest episode number marked seen on any site, 0 when none.
    pub highest_seen_episode: f64,
    pub total_episodes: Option<i64>,
    pub last_seen_at: Option<String>,
    /// Explicit watch state, own score and own note; absent in files written before 0.36.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_note: Option<String>,
    /// When each episode was watched, so that the activity, the streaks and the pace are the same
    /// on the other computer; absent in files written before 1.1.0.
    #[serde(default, skip_serializing_if = "WatchDates::is_empty")]
    pub watched_on: WatchDates,
}

/// A change of a novel's counter: when, and by how much.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NovelStep {
    pub at: String,
    pub delta: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaExport {
    pub title: String,
    pub anilist_id: i64,
    pub reading_status: String,
    pub followed: bool,
    /// Highest chapter number read, 0 when none.
    pub highest_chapter_read: f64,
    pub genres: Vec<String>,
    pub format: Option<String>,
    pub last_read_at: Option<String>,
    /// Novel progress, only for novels. `novel_unit` is the unit in use (chosen, else derived from the totals).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub novel_read: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub novel_unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub novel_volumes: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub novel_chapters: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_note: Option<String>,
    /// When each chapter was read; absent in files written before 1.1.0, as `novel_log`.
    #[serde(default, skip_serializing_if = "WatchDates::is_empty")]
    pub read_on: WatchDates,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub novel_log: Vec<NovelStep>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LibraryExport {
    pub anime: Vec<AnimeExport>,
    pub manga: Vec<MangaExport>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Json,
    Csv,
}

impl ExportFormat {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "json" => Some(Self::Json),
            "csv" => Some(Self::Csv),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Csv => "csv",
        }
    }
}

/// What a rendered export contains.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ExportCounts {
    pub anime: usize,
    pub manga: usize,
}

fn num(n: f64) -> String {
    if n.fract() == 0.0 { format!("{}", n as i64) } else { format!("{n}") }
}

fn completed(highest: f64, total: Option<i64>) -> bool {
    total.is_some_and(|t| t > 0 && highest >= t as f64)
}

fn anime_status(a: &AnimeExport) -> Option<&'static str> {
    if a.backlog_status.as_deref() == Some("discarded") && !a.followed && !a.watched_externally {
        return None;
    }
    if a.watched_externally || completed(a.highest_seen_episode, a.total_episodes) {
        return Some("Completed");
    }
    if a.followed {
        return Some("Watching");
    }
    if a.backlog_status.as_deref() == Some("want") {
        return Some("Plan to Watch");
    }
    None
}

pub fn render_json(lib: &LibraryExport, exported_at: &str) -> Result<(String, ExportCounts), String> {
    let doc = serde_json::json!({
        "app": "AnimeOnTrack",
        "version": env!("CARGO_PKG_VERSION"),
        "exported_at": exported_at,
        "anime": lib.anime,
        "manga": lib.manga,
    });
    let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
    Ok((text, ExportCounts { anime: lib.anime.len(), manga: lib.manga.len() }))
}

/// Read a file written by [`render_json`].
pub fn parse_json(text: &str) -> Result<LibraryExport, String> {
    let doc: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{FEFF}')).map_err(|e| format!("not a JSON file: {e}"))?;
    if doc["app"] != "AnimeOnTrack" {
        return Err("not an AnimeOnTrack library export".into());
    }
    serde_json::from_value(doc).map_err(|e| format!("unreadable library export: {e}"))
}

/// True when a spreadsheet would run the cell as a formula: it starts with `= @ TAB CR`,
/// or with `+`/`-` followed by a digit, `(`, `.` or another formula character.
fn looks_like_formula(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some('=' | '@' | '\t' | '\r') => true,
        Some('+' | '-') => matches!(it.next(), Some(c) if c.is_ascii_digit() || matches!(c, '(' | '.' | '=' | '+' | '-' | '@' | '$' | ',')),
        _ => false,
    }
}

/// One cell: quoted when it holds a separator, quote or newline; a formula-looking cell is
/// prefixed with `'` so a spreadsheet never runs a title as a formula.
fn csv_cell(s: &str) -> String {
    let guarded;
    let s = if looks_like_formula(s) {
        guarded = format!("'{s}");
        guarded.as_str()
    } else {
        s
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn render_csv(lib: &LibraryExport) -> (String, ExportCounts) {
    // The BOM makes Excel read the file as UTF-8 instead of the ANSI code page.
    let mut out = String::from(
        "\u{FEFF}type,title,anilist_id,sites,status,followed,watched_externally,backlog,progress,total,unit,last_activity,genres,format\r\n",
    );
    let id = |v: Option<i64>| v.map(|v| v.to_string()).unwrap_or_default();
    for a in &lib.anime {
        let status = anime_status(a).unwrap_or("");
        let cells = [
            "anime".to_string(),
            csv_cell(&a.title),
            id(a.anilist_id),
            csv_cell(&a.sites.join(";")),
            status.to_string(),
            a.followed.to_string(),
            a.watched_externally.to_string(),
            a.backlog_status.clone().unwrap_or_default(),
            num(a.highest_seen_episode),
            id(a.total_episodes),
            String::new(),
            csv_cell(a.last_seen_at.as_deref().unwrap_or("")),
            String::new(),
            String::new(),
        ];
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    for m in &lib.manga {
        let cells = [
            "manga".to_string(),
            csv_cell(&m.title),
            m.anilist_id.to_string(),
            String::new(),
            m.reading_status.clone(),
            m.followed.to_string(),
            String::new(),
            String::new(),
            m.novel_read.map(|n| n.to_string()).unwrap_or_else(|| num(m.highest_chapter_read)),
            id(match m.novel_unit.as_deref() {
                Some("chapter") => m.novel_chapters,
                Some(_) => m.novel_volumes,
                None => None,
            }),
            m.novel_unit.clone().unwrap_or_default(),
            csv_cell(m.last_read_at.as_deref().unwrap_or("")),
            csv_cell(&m.genres.join(";")),
            csv_cell(m.format.as_deref().unwrap_or("")),
        ];
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    (out, ExportCounts { anime: lib.anime.len(), manga: lib.manga.len() })
}

pub fn render(lib: &LibraryExport, format: ExportFormat, exported_at: &str) -> Result<(String, ExportCounts), String> {
    match format {
        ExportFormat::Json => render_json(lib, exported_at),
        ExportFormat::Csv => Ok(render_csv(lib)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anime(title: &str, _mal: Option<i64>) -> AnimeExport {
        AnimeExport {
            title: title.into(),
            anilist_id: Some(1),
            sites: vec!["animeflv".into()],
            followed: true,
            watched_externally: false,
            backlog_status: None,
            highest_seen_episode: 3.0,
            total_episodes: Some(12),
            last_seen_at: Some("2026-12-01 10:00:00".into()),
            watch_status: None,
            user_score: None,
            user_note: None,
            watched_on: Default::default(),
        }
    }

    fn manga(title: &str, _mal: Option<i64>) -> MangaExport {
        MangaExport {
            title: title.into(),
            anilist_id: 9,
            reading_status: "paused".into(),
            followed: true,
            highest_chapter_read: 10.5,
            genres: vec!["Action".into(), "Drama".into()],
            format: Some("MANGA".into()),
            last_read_at: None,
            novel_read: None,
            novel_unit: None,
            novel_volumes: None,
            novel_chapters: None,
            user_score: None,
            user_note: None,
            read_on: Default::default(),
            novel_log: Vec::new(),
        }
    }

    #[test]
    fn empty_library_renders_valid_files() {
        let lib = LibraryExport::default();
        let (json, c) = render_json(&lib, "now").unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["anime"].as_array().unwrap().len(), 0);
        assert_eq!(c, ExportCounts::default());
        let (csv, c) = render_csv(&lib);
        assert_eq!(csv.lines().count(), 1);
        assert_eq!(c, ExportCounts::default());
    }

    #[test]
    fn json_keeps_everything_and_escapes() {
        let lib = LibraryExport { anime: vec![anime("A \"q\" \\ \n<b>", None)], manga: vec![manga("M", None)] };
        let (json, c) = render_json(&lib, "t").unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["anime"][0]["title"], "A \"q\" \\ \n<b>");
        assert_eq!(v["anime"][0]["highest_seen_episode"], 3.0);
        assert_eq!(v["manga"][0]["genres"][1], "Drama");
        assert_eq!((c.anime, c.manga), (1, 1));
    }

    #[test]
    fn anime_status_mapping() {
        let mut a = anime("x", None);
        a.highest_seen_episode = 12.0;
        assert_eq!(anime_status(&a), Some("Completed"));
        a.highest_seen_episode = 0.0;
        a.followed = false;
        a.backlog_status = Some("want".into());
        assert_eq!(anime_status(&a), Some("Plan to Watch"));
        a.backlog_status = Some("discarded".into());
        assert_eq!(anime_status(&a), None);
        a.watched_externally = true;
        assert_eq!(anime_status(&a), Some("Completed"));
    }

    #[test]
    fn csv_starts_with_a_utf8_bom_and_json_does_not() {
        let lib = LibraryExport { anime: vec![anime("Ñandú", None)], manga: vec![] };
        assert!(render_csv(&lib).0.starts_with('\u{FEFF}'));
        assert!(!render_json(&lib, "t").unwrap().0.starts_with('\u{FEFF}'));
    }

    #[test]
    fn only_real_formulas_are_guarded() {
        assert_eq!(csv_cell("-Kimi ni Todoke-"), "-Kimi ni Todoke-");
        assert_eq!(csv_cell("+Plus title"), "+Plus title");
        assert_eq!(csv_cell("-1+2"), "'-1+2");
        assert_eq!(csv_cell("+(1)"), "'+(1)");
        assert_eq!(csv_cell("=1+1"), "'=1+1");
        assert_eq!(csv_cell("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(csv_cell("\tx"), "'\tx");
        assert_eq!(csv_cell("100% Pascal-sensei"), "100% Pascal-sensei");
    }

    #[test]
    fn csv_total_follows_the_novel_unit() {
        let mut m = manga("Web novel", None);
        m.novel_read = Some(4);
        m.novel_unit = Some("chapter".into());
        m.novel_volumes = None;
        m.novel_chapters = Some(300);
        let (csv, _) = render_csv(&LibraryExport { anime: vec![], manga: vec![m] });
        assert!(csv.contains(",4,300,chapter,"), "{csv}");
    }

    #[test]
    fn csv_quotes_and_guards_formulas() {
        let lib = LibraryExport {
            anime: vec![anime("Hello, \"World\"\nline", None), anime("=HYPERLINK(1)", None)],
            manga: vec![manga("M", None)],
        };
        let (csv, c) = render_csv(&lib);
        assert!(csv.contains("\"Hello, \"\"World\"\"\nline\""));
        assert!(csv.contains(",'=HYPERLINK(1),"));
        assert!(csv.contains("manga,M,9,,paused,true,,,10.5,,,,Action;Drama,MANGA\r\n"));
        assert_eq!((c.anime, c.manga), (2, 1));
    }
}
