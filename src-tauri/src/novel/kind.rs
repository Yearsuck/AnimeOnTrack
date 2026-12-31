//! Which text site a novel comes from. `NovelSource` has `async fn`s, so it cannot be a
//! `dyn` object: this enum is the dispatch.

use std::time::Duration;

use anyhow::{bail, Result};

use super::bakatsuki::BakaTsuki;
use super::bunkobon::Bunkobon;
use super::devilnovels::Devilnovels;
use super::libread::LibRead;
use super::lnori::Lnori;
use super::readnovelfull::ReadNovelFull;
use super::saitou::Saitou;
use super::source::{NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter};
use super::tunovelaligera::TuNovelaLigera;

/// One list generates the enum, `ALL` and `with_source!`.
macro_rules! sources {
    ($d:tt $($kind:ident => $source:expr),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum NovelKind {
            $($kind),+
        }

        impl NovelKind {
            /// In order of preference within a language: chapter by chapter and complete first,
            /// whole-volume rows (a big download each) last. Numbers are positions in each site's own
            /// list, so one title is read from one source at a time.
            pub const ALL: [NovelKind; [$(stringify!($kind)),+].len()] = [$(Self::$kind),+];
        }

        /// Runs `$call` on the adapter of `$this`, bound to `$s`.
        macro_rules! with_source {
            ($d this:expr, $d s:ident => $d call:expr) => {
                match $d this {
                    $(NovelKind::$kind => {
                        let $d s = $source;
                        $d call
                    })+
                }
            };
        }
    };
}

// To add a site: write its file, add one line here (by preference within its language) and its
// name in `NOVEL_SOURCE_NAMES` of `src/lib/novelChapters.ts`.
sources! { $
    Lnori => Lnori,
    LibRead => LibRead,
    BakaTsuki => BakaTsuki,
    ReadNovelFull => ReadNovelFull,
    Bunkobon => Bunkobon,
    TuNovelaLigera => TuNovelaLigera,
    Saitou => Saitou,
    Devilnovels => Devilnovels,
}

impl NovelKind {
    pub fn id(self) -> &'static str {
        with_source!(self, s => s.id())
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// The language of every chapter of the site.
    pub fn language(self) -> &'static str {
        with_source!(self, s => s.language())
    }

    pub fn serves(self, languages: &[String]) -> bool {
        languages.iter().any(|l| l == self.language())
    }

    /// How long a chapter may take to arrive.
    pub fn text_timeout(self) -> Duration {
        with_source!(self, s => s.text_timeout())
    }

    /// Fetching the next chapter ahead is cheap: not for a source that limits big downloads.
    pub fn can_prefetch(self) -> bool {
        with_source!(self, s => s.can_prefetch())
    }

    pub fn validate_novel_id(self, id: &str) -> Result<()> {
        let ok = with_source!(self, s => s.valid_novel_id(id));
        if ok { Ok(()) } else { bail!("invalid {} novel id", self.id()) }
    }

    pub fn validate_chapter_id(self, id: &str) -> Result<()> {
        let ok = with_source!(self, s => s.valid_chapter_id(id));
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
    use crate::novel::bunkobon::EPUB_TIMEOUT;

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
    fn each_site_keeps_its_id_language_timeout_and_prefetch() {
        let usual = Duration::from_secs(45);
        let table = [
            (NovelKind::Lnori, "lnori", "en", usual, true),
            (NovelKind::LibRead, "libread", "en", usual, true),
            (NovelKind::BakaTsuki, "bakatsuki", "en", usual, true),
            (NovelKind::ReadNovelFull, "readnovelfull", "en", usual, true),
            (NovelKind::Bunkobon, "bunkobon", "en", EPUB_TIMEOUT, false),
            (NovelKind::TuNovelaLigera, "tunovelaligera", "es", usual, true),
            (NovelKind::Saitou, "saitou", "es", usual, true),
            (NovelKind::Devilnovels, "devilnovels", "es", usual, true),
        ];
        assert_eq!(table.map(|row| row.0), NovelKind::ALL);
        for (kind, id, language, timeout, prefetch) in table {
            assert_eq!(
                (kind.id(), kind.language(), kind.text_timeout(), kind.can_prefetch()),
                (id, language, timeout, prefetch),
                "{kind:?}"
            );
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
