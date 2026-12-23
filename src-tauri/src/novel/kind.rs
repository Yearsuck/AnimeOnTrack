//! Which text site a novel comes from. `NovelSource` has `async fn`s, so it cannot be a
//! `dyn` object: this enum is the dispatch.

use std::time::Duration;

use anyhow::{bail, Result};

use super::bakatsuki::BakaTsuki;
use super::bunkobon::{Bunkobon, EPUB_TIMEOUT};
use super::libread::LibRead;
use super::lnori::Lnori;
use super::readnovelfull::ReadNovelFull;
use super::skynovels::SkyNovels;
use super::source::{NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter};
use super::tunovelaligera::TuNovelaLigera;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NovelKind {
    Lnori,
    LibRead,
    BakaTsuki,
    ReadNovelFull,
    Bunkobon,
    TuNovelaLigera,
    SkyNovels,
}

/// Runs `$call` on the adapter of `$kind`, bound to `$s`.
macro_rules! with_source {
    ($kind:expr, $s:ident => $call:expr) => {
        match $kind {
            NovelKind::Lnori => { let $s = Lnori; $call }
            NovelKind::LibRead => { let $s = LibRead; $call }
            NovelKind::BakaTsuki => { let $s = BakaTsuki; $call }
            NovelKind::ReadNovelFull => { let $s = ReadNovelFull; $call }
            NovelKind::Bunkobon => { let $s = Bunkobon; $call }
            NovelKind::TuNovelaLigera => { let $s = TuNovelaLigera; $call }
            NovelKind::SkyNovels => { let $s = SkyNovels; $call }
        }
    };
}

impl NovelKind {
    /// In order of preference within a language: chapter by chapter and complete first,
    /// whole-volume rows (a big download each) last. Numbers are positions in each site's own
    /// list, so one title is read from one source at a time.
    pub const ALL: [NovelKind; 7] = [
        Self::Lnori,
        Self::LibRead,
        Self::BakaTsuki,
        Self::ReadNovelFull,
        Self::Bunkobon,
        Self::TuNovelaLigera,
        Self::SkyNovels,
    ];

    pub fn id(self) -> &'static str {
        with_source!(self, s => s.id())
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// The language of every chapter of the site.
    pub fn language(self) -> &'static str {
        match self {
            Self::Lnori | Self::LibRead | Self::BakaTsuki | Self::ReadNovelFull | Self::Bunkobon => "en",
            Self::TuNovelaLigera | Self::SkyNovels => "es",
        }
    }

    pub fn serves(self, languages: &[String]) -> bool {
        languages.iter().any(|l| l == self.language())
    }

    /// How long a chapter may take to arrive.
    pub fn text_timeout(self) -> Duration {
        match self {
            // A whole EPUB with its pictures.
            Self::Bunkobon => EPUB_TIMEOUT,
            _ => Duration::from_secs(45),
        }
    }

    /// Fetching the next chapter ahead is cheap: not for a source that limits big downloads.
    pub fn can_prefetch(self) -> bool {
        self != Self::Bunkobon
    }

    pub fn validate_novel_id(self, id: &str) -> Result<()> {
        let ok = match self {
            Self::Lnori => super::lnori::valid_novel_id(id),
            Self::LibRead => super::libread::valid_novel_id(id),
            Self::BakaTsuki => super::bakatsuki::valid_id(id),
            Self::ReadNovelFull => super::readnovelfull::valid_novel_id(id),
            Self::Bunkobon => super::bunkobon::valid_id(id),
            Self::TuNovelaLigera => super::tunovelaligera::valid_novel_id(id),
            Self::SkyNovels => super::skynovels::valid_id(id),
        };
        if ok { Ok(()) } else { bail!("invalid {} novel id", self.id()) }
    }

    pub fn validate_chapter_id(self, id: &str) -> Result<()> {
        let ok = match self {
            Self::Lnori => super::lnori::valid_chapter_id(id),
            Self::LibRead => super::libread::valid_chapter_id(id),
            Self::BakaTsuki => super::bakatsuki::valid_id(id),
            Self::ReadNovelFull => super::readnovelfull::valid_chapter_id(id),
            Self::Bunkobon => super::bunkobon::valid_id(id),
            Self::TuNovelaLigera => super::tunovelaligera::valid_chapter_id(id),
            Self::SkyNovels => super::skynovels::valid_id(id),
        };
        if ok { Ok(()) } else { bail!("invalid {} chapter id", self.id()) }
    }

    pub async fn find(self, query: &NovelQuery) -> Result<Option<SourceNovel>> {
        with_source!(self, s => s.find(query).await)
    }

    pub async fn search(self, query: &str) -> Result<Vec<SourceNovel>> {
        with_source!(self, s => s.search(query).await)
    }

    pub async fn chapters(self, id: &str, known: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>> {
        with_source!(self, s => s.chapters(id, known).await)
    }

    pub async fn text(self, source_chapter_id: &str) -> Result<Vec<NamedText>> {
        with_source!(self, s => s.text(source_chapter_id).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_languages_gate() {
        for (i, kind) in NovelKind::ALL.into_iter().enumerate() {
            assert_eq!(NovelKind::parse(kind.id()), Some(kind));
            assert!(!NovelKind::ALL[..i].iter().any(|k| k.id() == kind.id()));
        }
        assert_eq!(NovelKind::parse("mangadex"), None);
        let es = vec!["es".to_string()];
        assert!(NovelKind::TuNovelaLigera.serves(&es));
        assert!(!NovelKind::BakaTsuki.serves(&es));
        for language in ["en", "es"] {
            assert!(NovelKind::ALL.iter().any(|k| k.language() == language));
        }
    }

    #[test]
    fn each_site_checks_its_own_ids() {
        assert!(NovelKind::BakaTsuki.validate_chapter_id("Hyouka:Volume 1 Chapter 1").is_ok());
        assert!(NovelKind::BakaTsuki.validate_chapter_id("a|b").is_err());
        assert!(NovelKind::ReadNovelFull.validate_chapter_id("a/b").is_ok());
        assert!(NovelKind::ReadNovelFull.validate_chapter_id("a").is_err());
        assert!(NovelKind::TuNovelaLigera.validate_novel_id("../x").is_err());
        for kind in NovelKind::ALL {
            for bad in ["", "../../etc|", "a?b=c#<x>"] {
                assert!(kind.validate_novel_id(bad).is_err() && kind.validate_chapter_id(bad).is_err(), "{kind:?} {bad}");
            }
        }
    }
}
