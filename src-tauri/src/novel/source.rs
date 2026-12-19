use anyhow::Result;
use serde::{Deserialize, Serialize};

pub use crate::manga::source::{is_not_found, status_error, MAX_CANDIDATES};

/// A novel as a text site names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceNovel {
    pub source_novel_id: String,
    pub title: String,
}

/// One chapter of a source's list, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceNovelChapter {
    /// What `NovelSource::text` needs to fetch the body.
    pub source_chapter_id: String,
    /// Reading order, 1-based; a decimal only when the site numbers its chapters that way.
    pub number: String,
    pub title: Option<String>,
    /// The volume it belongs to, when the site groups chapters by volume.
    pub volume: Option<String>,
    pub published_at: Option<i64>,
}

/// A chapter body: plain text only, nothing for the WebView to execute or fetch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterText {
    pub heading: Option<String>,
    pub paragraphs: Vec<String>,
}

/// Source abstraction for resolving a novel, listing its chapters and reading their text.
#[allow(async_fn_in_trait)]
pub trait NovelSource {
    fn id(&self) -> &'static str;

    /// The novel whose title equals one of the AniList `titles` (strict, never by similarity).
    async fn find(&self, titles: &[String]) -> Result<Option<SourceNovel>>;

    /// What the site finds for a free-text `query`, best first, at most [`MAX_CANDIDATES`].
    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>>;

    async fn chapters(&self, source_novel_id: &str) -> Result<Vec<SourceNovelChapter>>;

    async fn text(&self, source_chapter_id: &str) -> Result<ChapterText>;
}

/// The distinct non-empty titles, at most `max`, to search a site with.
pub fn search_terms(titles: &[String], max: usize) -> Vec<&String> {
    let mut terms: Vec<&String> = Vec::new();
    for t in titles {
        if !t.trim().is_empty() && !terms.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            terms.push(t);
        }
        if terms.len() == max {
            break;
        }
    }
    terms
}

/// "5" for 5.0, "5.5" for 5.5.
pub fn format_number(n: f64) -> String {
    if n.fract() == 0.0 { format!("{}", n as i64) } else { format!("{n}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_are_distinct_non_empty_and_capped() {
        let t: Vec<String> = ["A", " ", "a", "B", "C"].iter().map(|s| s.to_string()).collect();
        assert_eq!(search_terms(&t, 2), vec!["A", "B"]);
    }

    #[test]
    fn numbers_drop_a_zero_fraction() {
        assert_eq!(format_number(5.0), "5");
        assert_eq!(format_number(5.5), "5.5");
    }
}
