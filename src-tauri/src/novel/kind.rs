//! Which text site a novel comes from. `NovelSource` has `async fn`s, so it cannot be a
//! `dyn` object: this enum is the dispatch.

use anyhow::{bail, Result};

use super::bakatsuki::BakaTsuki;
use super::readnovelfull::ReadNovelFull;
use super::source::{ChapterText, NovelSource, SourceNovel, SourceNovelChapter};
use super::tunovelaligera::TuNovelaLigera;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NovelKind {
    BakaTsuki,
    ReadNovelFull,
    TuNovelaLigera,
}

impl NovelKind {
    /// In order of preference. Chapter numbers are positions in each site's own list, so
    /// two sites of one language are never mixed: the first that has chapters wins.
    pub const ALL: [NovelKind; 3] = [Self::BakaTsuki, Self::ReadNovelFull, Self::TuNovelaLigera];

    pub fn id(self) -> &'static str {
        match self {
            Self::BakaTsuki => "bakatsuki",
            Self::ReadNovelFull => "readnovelfull",
            Self::TuNovelaLigera => "tunovelaligera",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// The language of every chapter of the site.
    pub fn language(self) -> &'static str {
        match self {
            Self::BakaTsuki | Self::ReadNovelFull => "en",
            Self::TuNovelaLigera => "es",
        }
    }

    pub fn serves(self, languages: &[String]) -> bool {
        languages.iter().any(|l| l == self.language())
    }

    pub fn validate_novel_id(self, id: &str) -> Result<()> {
        let ok = match self {
            Self::BakaTsuki => super::bakatsuki::valid_id(id),
            Self::ReadNovelFull => super::readnovelfull::valid_novel_id(id),
            Self::TuNovelaLigera => super::tunovelaligera::valid_novel_id(id),
        };
        if ok { Ok(()) } else { bail!("invalid {} novel id", self.id()) }
    }

    pub fn validate_chapter_id(self, id: &str) -> Result<()> {
        let ok = match self {
            Self::BakaTsuki => super::bakatsuki::valid_id(id),
            Self::ReadNovelFull => super::readnovelfull::valid_chapter_id(id),
            Self::TuNovelaLigera => super::tunovelaligera::valid_chapter_id(id),
        };
        if ok { Ok(()) } else { bail!("invalid {} chapter id", self.id()) }
    }

    pub async fn find(self, titles: &[String]) -> Result<Option<SourceNovel>> {
        match self {
            Self::BakaTsuki => BakaTsuki.find(titles).await,
            Self::ReadNovelFull => ReadNovelFull.find(titles).await,
            Self::TuNovelaLigera => TuNovelaLigera.find(titles).await,
        }
    }

    pub async fn search(self, query: &str) -> Result<Vec<SourceNovel>> {
        match self {
            Self::BakaTsuki => BakaTsuki.search(query).await,
            Self::ReadNovelFull => ReadNovelFull.search(query).await,
            Self::TuNovelaLigera => TuNovelaLigera.search(query).await,
        }
    }

    pub async fn chapters(self, source_novel_id: &str) -> Result<Vec<SourceNovelChapter>> {
        match self {
            Self::BakaTsuki => BakaTsuki.chapters(source_novel_id).await,
            Self::ReadNovelFull => ReadNovelFull.chapters(source_novel_id).await,
            Self::TuNovelaLigera => TuNovelaLigera.chapters(source_novel_id).await,
        }
    }

    pub async fn text(self, source_chapter_id: &str) -> Result<ChapterText> {
        match self {
            Self::BakaTsuki => BakaTsuki.text(source_chapter_id).await,
            Self::ReadNovelFull => ReadNovelFull.text(source_chapter_id).await,
            Self::TuNovelaLigera => TuNovelaLigera.text(source_chapter_id).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_languages_gate() {
        for kind in NovelKind::ALL {
            assert_eq!(NovelKind::parse(kind.id()), Some(kind));
        }
        assert_eq!(NovelKind::parse("mangadex"), None);
        let es = vec!["es".to_string()];
        assert!(NovelKind::TuNovelaLigera.serves(&es));
        assert!(!NovelKind::BakaTsuki.serves(&es));
    }

    #[test]
    fn each_site_checks_its_own_ids() {
        assert!(NovelKind::BakaTsuki.validate_chapter_id("Hyouka:Volume 1 Chapter 1").is_ok());
        assert!(NovelKind::BakaTsuki.validate_chapter_id("a|b").is_err());
        assert!(NovelKind::ReadNovelFull.validate_chapter_id("a/b").is_ok());
        assert!(NovelKind::ReadNovelFull.validate_chapter_id("a").is_err());
        assert!(NovelKind::TuNovelaLigera.validate_novel_id("../x").is_err());
    }
}
