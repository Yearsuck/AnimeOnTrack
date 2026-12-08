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

/// Source abstraction for resolving manga, listing chapters, and fetching page URLs.
#[allow(async_fn_in_trait)]
pub trait MangaSource {
    fn id(&self) -> &'static str;

    async fn find_by_anilist_id(
        &self,
        anilist_id: i64,
        titles: &[String],
    ) -> Result<Option<SourceManga>>;

    async fn chapters(
        &self,
        source_manga_id: &str,
        languages: &[String],
    ) -> Result<Vec<SourceChapter>>;

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList>;
}
