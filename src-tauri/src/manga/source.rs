use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceManga {
    pub source_manga_id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceChapter {
    pub source_chapter_id: String,
    pub number: String,
    pub language: String,
    pub group_name: Option<String>,
    pub external_url: Option<String>,
    pub published_at: Option<i64>,
    pub pages: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageList {
    pub urls: Vec<String>,
}

/// Most candidates a manual search returns.
pub const MAX_CANDIDATES: usize = 10;

/// A source answered HTTP 404 for something it was asked to read: the entry is gone, as
/// opposed to the network or the site failing. Carried inside the `anyhow` error so the
/// message stays as it was.
#[derive(Debug)]
pub struct NotFound(pub String);

impl std::fmt::Display for NotFound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotFound {}

/// The error for a non-success `status` from `site`: a [`NotFound`] for 404.
pub fn status_error(status: reqwest::StatusCode, message: String) -> anyhow::Error {
    if status == reqwest::StatusCode::NOT_FOUND {
        anyhow::Error::new(NotFound(message))
    } else {
        anyhow::anyhow!(message)
    }
}

/// Whether `err` (under any added context) is a 404.
pub fn is_not_found(err: &anyhow::Error) -> bool {
    err.downcast_ref::<NotFound>().is_some()
}

/// Source abstraction for resolving manga, listing chapters, and fetching page URLs.
#[allow(async_fn_in_trait)]
pub trait MangaSource {
    fn id(&self) -> &'static str;

    async fn find_by_anilist_id(
        &self,
        anilist_id: i64,
        titles: &[String],
    ) -> Result<Option<SourceManga>>;

    /// What the site finds for a free-text `query`, best first and capped: the candidates
    /// the user picks from when the automatic title match found nothing.
    async fn search(&self, query: &str) -> Result<Vec<SourceManga>>;

    async fn chapters(
        &self,
        source_manga_id: &str,
        languages: &[String],
    ) -> Result<Vec<SourceChapter>>;

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_404_is_not_found_and_the_message_is_kept() {
        let gone = status_error(reqwest::StatusCode::NOT_FOUND, "Site HTTP 404 Not Found (chapters)".into());
        assert!(is_not_found(&gone));
        assert!(is_not_found(&gone.context("more")));
        let down = status_error(reqwest::StatusCode::FORBIDDEN, "Site HTTP 403".into());
        assert!(!is_not_found(&down));
        assert_eq!(down.to_string(), "Site HTTP 403");
        assert!(!is_not_found(&anyhow::anyhow!("request failed")));
        assert_eq!(
            status_error(reqwest::StatusCode::NOT_FOUND, "x".into()).to_string(),
            "x"
        );
    }
}
