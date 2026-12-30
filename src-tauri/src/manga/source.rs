use std::future::Future;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::title_match::{pick, worth_opening};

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

/// What a source is searched for: a manga as AniList knows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wanted {
    pub anilist_id: i64,
    /// English, romaji, synonyms and native, then the names MangaDex adds.
    pub titles: Vec<String>,
    /// Those known to be Spanish: what a Spanish site most likely calls it.
    pub spanish: Vec<String>,
    /// AniList's country of origin: JP, KR, CN, TW.
    pub country: Option<String>,
    pub year: Option<i64>,
}

impl Wanted {
    /// Add `(language, title)` names from another catalogue, after the ones already there.
    pub fn add_names(&mut self, names: Vec<(String, String)>) {
        for (language, name) in names {
            if language.starts_with("es") && !self.spanish.contains(&name) {
                self.spanish.push(name.clone());
            }
            if !self.titles.iter().any(|t| t.to_lowercase() == name.to_lowercase()) {
                self.titles.push(name);
            }
        }
    }
}

/// One search hit with everything the site says that helps to tell which work it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Candidate {
    pub id: String,
    pub title: String,
    pub alt_titles: Vec<String>,
    /// The site's own word: Manga, Manhwa, Novel...
    pub kind: Option<String>,
    pub year: Option<i64>,
    pub chapters: Option<i64>,
    pub anilist_id: Option<i64>,
}

impl Candidate {
    pub fn names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.title.as_str()).chain(self.alt_titles.iter().map(String::as_str))
    }

    pub(super) fn to_manga(&self) -> SourceManga {
        SourceManga { source_manga_id: self.id.clone(), title: self.title.clone() }
    }
}

/// Most candidates a manual search returns.
pub const MAX_CANDIDATES: usize = 10;
/// Searches and entries opened, at most, before a title counts as missing from a source.
const MAX_SEARCHES: usize = 6;
const MAX_OPENED: usize = 3;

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
/// Every source is asked in a task of its own, hence the `Send` futures.
pub trait MangaSource: Sync {
    fn id(&self) -> &'static str;

    /// The language of the site's chapters; `None` when it has many.
    fn language(&self) -> Option<&'static str>;

    /// Whether `id` is a well-formed entry id of the site.
    fn validate_id(&self, id: &str) -> Result<()>;

    /// The `Referer` the site's image host demands, if any.
    fn image_referer(&self) -> Option<&'static str> {
        None
    }

    /// The site's search, in its own order.
    fn candidates(&self, query: &str) -> impl Future<Output = Result<Vec<Candidate>>> + Send;

    /// The site's own page of an entry, for sites whose search leaves the other names out.
    fn describe(&self, _source_manga_id: &str) -> impl Future<Output = Result<Option<Candidate>>> + Send {
        async { Ok(None) }
    }

    /// `(language, name)` this source knows the exact work by, for the others to search with.
    fn names(&self, _wanted: &Wanted) -> impl Future<Output = Result<Vec<(String, String)>>> + Send {
        async { Ok(Vec::new()) }
    }

    /// Titles the site lists in Spanish are searched in Spanish first.
    fn is_spanish(&self) -> bool {
        self.language() == Some("es")
    }

    /// The entry of `wanted`, or `None` when the site does not have it.
    fn find(&self, wanted: &Wanted) -> impl Future<Output = Result<Option<SourceManga>>> + Send {
        find_by_title(self, wanted, MAX_SEARCHES)
    }

    /// What the site finds for a free-text `query`, best first and capped: the candidates
    /// the user picks from when the automatic title match found nothing.
    fn search(&self, query: &str) -> impl Future<Output = Result<Vec<SourceManga>>> + Send {
        async move { Ok(self.candidates(query.trim()).await?.iter().take(MAX_CANDIDATES).map(Candidate::to_manga).collect()) }
    }

    fn chapters(
        &self,
        source_manga_id: &str,
        languages: &[String],
    ) -> impl Future<Output = Result<Vec<SourceChapter>>> + Send;

    fn pages(&self, source_chapter_id: &str) -> impl Future<Output = Result<PageList>> + Send;
}

/// Search `source` with at most `searches` of the wanted titles, opening the entries whose
/// names the search leaves out.
pub async fn find_by_title<S: MangaSource + ?Sized>(
    source: &S,
    wanted: &Wanted,
    searches: usize,
) -> Result<Option<SourceManga>> {
    let mut opened: Vec<String> = Vec::new();
    for term in wanted.search_terms(source.is_spanish(), searches) {
        let found = source.candidates(&term).await?;
        if let Some(hit) = pick(wanted, &found) {
            return Ok(Some(hit.to_manga()));
        }
        // The site may have matched a name it does not show in the results.
        for near in worth_opening(wanted, &found, MAX_OPENED) {
            if opened.len() >= MAX_OPENED || opened.contains(&near.id) {
                continue;
            }
            opened.push(near.id.clone());
            match source.describe(&near.id).await? {
                Some(full) if pick(wanted, std::slice::from_ref(&full)).is_some() => {
                    return Ok(Some(full.to_manga()));
                }
                Some(_) => {}
                None => break,
            }
        }
    }
    Ok(None)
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
