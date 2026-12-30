use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::matching::{queries, TitleMatcher};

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
    /// The chapters inside a text that is a whole volume, for the reader's contents list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<TextSection>,
}

/// A titled part of a long text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextSection {
    pub title: String,
    /// Index of its first paragraph.
    pub start: usize,
}

/// The novel to look for: its AniList id, for the sites that know it, and its titles.
pub struct NovelQuery {
    pub anilist_id: i64,
    pub titles: Vec<String>,
    pub matcher: TitleMatcher,
}

impl NovelQuery {
    pub fn new(anilist_id: i64, titles: Vec<String>) -> Self {
        let matcher = TitleMatcher::new(&titles);
        Self { anilist_id, titles, matcher }
    }

    /// What to type in a search box, at most `max` requests' worth.
    pub fn queries(&self, max: usize) -> Vec<String> {
        queries(&self.titles, max)
    }

    /// The matching candidates, best first.
    pub fn pick(&self, found: &[SourceNovel]) -> Vec<SourceNovel> {
        let names: Vec<&str> = found.iter().map(|n| n.title.as_str()).collect();
        self.matcher.rank(&names).into_iter().map(|i| found[i].clone()).collect()
    }
}

/// A chapter id with its text.
pub type NamedText = (String, ChapterText);

/// Source abstraction for resolving a novel, listing its chapters and reading their text.
#[allow(async_fn_in_trait)]
pub trait NovelSource {
    fn id(&self) -> &'static str;

    /// The language of every chapter of the site.
    fn language(&self) -> &'static str;

    /// Whether `id` is a well-formed novel id of the site.
    fn valid_novel_id(&self, id: &str) -> bool;

    /// Whether `id` is a well-formed chapter id of the site.
    fn valid_chapter_id(&self, id: &str) -> bool;

    /// How long a chapter may take to arrive.
    fn text_timeout(&self) -> Duration {
        Duration::from_secs(45)
    }

    /// Whether fetching the next chapter ahead is cheap.
    fn can_prefetch(&self) -> bool {
        true
    }

    /// The novel of `query`, by its AniList id or by title (see [`super::matching`]).
    async fn find(&self, query: &NovelQuery) -> Result<Option<SourceNovel>>;

    /// What the site finds for a free-text `query`, best first, at most [`MAX_CANDIDATES`].
    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>>;

    /// The whole chapter list. `known` is the list stored last time, for a site that needs a
    /// request per volume and never changes a volume once it is out.
    async fn chapters(&self, source_novel_id: &str, known: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>>;

    /// The text of the chapter, first, and of any other chapter that came in the same answer.
    async fn text(&self, source_chapter_id: &str) -> Result<Vec<NamedText>>;
}

/// "5" for 5.0, "5.5" for 5.5.
pub fn format_number(n: f64) -> String {
    if n.fract() == 0.0 { format!("{}", n as i64) } else { format!("{n}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_drop_a_zero_fraction() {
        assert_eq!(format_number(5.0), "5");
        assert_eq!(format_number(5.5), "5.5");
    }
}
