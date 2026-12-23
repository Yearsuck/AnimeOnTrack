//! Which site a chapter comes from. `MangaSource` has `async fn`s, so it cannot be a
//! `dyn` object: this enum is the dispatch.

use anyhow::Result;

use super::atsumaru::AtsumaruSource;
use super::inmanga::InManga;
use super::lectortmo::LectorTmo;
use super::mangadex::MangaDex;
use super::mangakatana::MangaKatana;
use super::mangaoni::MangaOni;
use super::mangataro::MangaTaroSource;
use super::mangapill::Mangapill;
use super::manhwaweb::ManhwaWeb;
use super::weebcentral::WeebCentral;
use super::source::{Candidate, MangaSource, PageList, SourceChapter, SourceManga, Wanted};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    MangaDex,
    Atsumaru,
    MangaTaro,
    WeebCentral,
    Mangapill,
    MangaKatana,
    MangaOni,
    ManhwaWeb,
    LectorTmo,
    InManga,
}

impl SourceKind {
    /// In order of preference when two sources carry the same chapter and language.
    pub const ALL: [SourceKind; 10] = [
        Self::MangaDex,
        Self::Atsumaru,
        Self::MangaTaro,
        Self::WeebCentral,
        Self::Mangapill,
        Self::MangaKatana,
        Self::MangaOni,
        Self::ManhwaWeb,
        Self::LectorTmo,
        Self::InManga,
    ];

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Whether the site can have chapters in any of `languages`.
    pub fn serves(self, languages: &[String]) -> bool {
        let only = match self {
            Self::MangaDex => return true,
            Self::Atsumaru | Self::MangaTaro | Self::WeebCentral | Self::Mangapill | Self::MangaKatana => "en",
            Self::MangaOni | Self::ManhwaWeb | Self::LectorTmo | Self::InManga => "es",
        };
        languages.iter().any(|language| language == only)
    }

    /// Whether `id` is a well-formed entry id of this site, as its own adapter checks it.
    pub fn validate_id(self, id: &str) -> Result<()> {
        match self {
            Self::MangaDex => super::mangadex::validate_id(id),
            Self::Atsumaru => super::atsumaru::validate_id(id),
            Self::MangaTaro => super::mangataro::validate_id(id),
            Self::WeebCentral => super::weebcentral::validate_series_id(id),
            Self::Mangapill => super::mangapill::validate_series_id(id),
            Self::MangaKatana => super::mangakatana::validate_series_id(id),
            Self::MangaOni => super::mangaoni::validate_series_id(id),
            Self::ManhwaWeb => super::manhwaweb::validate_series_id(id),
            Self::LectorTmo => super::lectortmo::validate_series_id(id),
            Self::InManga => super::inmanga::validate_series_id(id),
        }
    }

    /// The `Referer` the site's image host demands, if any.
    pub fn image_referer(self) -> Option<&'static str> {
        match self {
            Self::MangaDex => None,
            Self::Atsumaru => super::atsumaru::image_referer(),
            Self::MangaTaro => super::mangataro::image_referer(),
            Self::WeebCentral => super::weebcentral::image_referer(),
            Self::Mangapill => super::mangapill::image_referer(),
            Self::MangaKatana => super::mangakatana::image_referer(),
            Self::MangaOni => super::mangaoni::image_referer(),
            Self::ManhwaWeb => super::manhwaweb::image_referer(),
            Self::LectorTmo => super::lectortmo::image_referer(),
            Self::InManga => super::inmanga::image_referer(),
        }
    }
}

macro_rules! dispatch {
    ($self:ident, $source:ident => $call:expr) => {
        match $self {
            SourceKind::MangaDex => {
                let $source = MangaDex::new();
                $call
            }
            SourceKind::Atsumaru => {
                let $source = AtsumaruSource;
                $call
            }
            SourceKind::MangaTaro => {
                let $source = MangaTaroSource;
                $call
            }
            SourceKind::WeebCentral => {
                let $source = WeebCentral::new();
                $call
            }
            SourceKind::Mangapill => {
                let $source = Mangapill::new();
                $call
            }
            SourceKind::MangaOni => {
                let $source = MangaOni::new();
                $call
            }
            SourceKind::ManhwaWeb => {
                let $source = ManhwaWeb::new();
                $call
            }
            SourceKind::MangaKatana => {
                let $source = MangaKatana;
                $call
            }
            SourceKind::LectorTmo => {
                let $source = LectorTmo;
                $call
            }
            SourceKind::InManga => {
                let $source = InManga;
                $call
            }
        }
    };
}

impl MangaSource for SourceKind {
    fn id(&self) -> &'static str {
        match self {
            Self::MangaDex => "mangadex",
            Self::Atsumaru => "atsumaru",
            Self::MangaTaro => "mangataro",
            Self::WeebCentral => "weebcentral",
            Self::Mangapill => "mangapill",
            Self::MangaKatana => "mangakatana",
            Self::MangaOni => "mangaoni",
            Self::ManhwaWeb => "manhwaweb",
            Self::LectorTmo => "lectortmo",
            Self::InManga => "inmanga",
        }
    }

    fn is_spanish(&self) -> bool {
        dispatch!(self, source => source.is_spanish())
    }

    async fn names(&self, wanted: &Wanted) -> Result<Vec<(String, String)>> {
        dispatch!(self, source => source.names(wanted).await)
    }

    async fn find(&self, wanted: &Wanted) -> Result<Option<SourceManga>> {
        dispatch!(self, source => source.find(wanted).await)
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        dispatch!(self, source => source.candidates(query).await)
    }

    async fn describe(&self, source_manga_id: &str) -> Result<Option<Candidate>> {
        dispatch!(self, source => source.describe(source_manga_id).await)
    }

    async fn chapters(&self, source_manga_id: &str, languages: &[String]) -> Result<Vec<SourceChapter>> {
        dispatch!(self, source => source.chapters(source_manga_id, languages).await)
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        dispatch!(self, source => source.pages(source_chapter_id).await)
    }
}

/// One spelling per chapter number ("142.0" and "0142" are "142"): reading progress is
/// keyed by this string, so two sources must agree on it. Anything else is kept.
pub fn canonical_number(number: &str) -> String {
    let number = number.trim();
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return number.to_string();
    }
    match number.parse::<f64>() {
        Ok(value) => format!("{value}"),
        Err(_) => number.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for kind in SourceKind::ALL {
            assert_eq!(SourceKind::parse(kind.id()), Some(kind));
        }
        assert_eq!(SourceKind::parse("x"), None);
    }

    #[test]
    fn sources_are_asked_only_for_languages_they_have() {
        let es = ["es".to_string()];
        assert!(SourceKind::MangaDex.serves(&es));
        assert!(SourceKind::ManhwaWeb.serves(&es));
        assert!(!SourceKind::Atsumaru.serves(&es));
        let en = ["en".to_string()];
        assert!(SourceKind::WeebCentral.serves(&en) && SourceKind::Mangapill.serves(&en));
        assert!(!SourceKind::WeebCentral.serves(&es) && !SourceKind::Mangapill.serves(&es));
    }

    #[test]
    fn entry_ids_are_checked_by_the_sites_own_rules() {
        assert!(SourceKind::Atsumaru.validate_id("abc_1-x").is_ok());
        assert!(SourceKind::Atsumaru.validate_id("../x").is_err());
        assert!(SourceKind::MangaDex.validate_id("not a uuid").is_err());
        assert!(SourceKind::MangaOni.validate_id("manga/kagurabachi").is_ok());
        assert!(SourceKind::MangaOni.validate_id("kagurabachi").is_err());
        assert!(SourceKind::ManhwaWeb.validate_id("a-1").is_ok());
        assert!(SourceKind::ManhwaWeb.validate_id("a/b").is_err());
        assert!(SourceKind::MangaTaro.validate_id("").is_err());
        assert!(SourceKind::WeebCentral.validate_id("01J76XYCPSY3C4BNPBRY8JMCBE").is_ok());
        assert!(SourceKind::WeebCentral.validate_id("2/one-piece").is_err());
        assert!(SourceKind::Mangapill.validate_id("2/one-piece").is_ok());
        assert!(SourceKind::Mangapill.validate_id("one-piece").is_err());
    }

    #[test]
    fn only_mangapill_images_need_a_referer_among_the_new_sources() {
        assert_eq!(SourceKind::WeebCentral.image_referer(), None);
        assert_eq!(SourceKind::Mangapill.image_referer(), Some("https://mangapill.com/"));
    }

    #[test]
    fn numbers_have_one_spelling() {
        assert_eq!(canonical_number("142.0"), "142");
        assert_eq!(canonical_number("0142"), "142");
        assert_eq!(canonical_number("10.50"), "10.5");
        assert_eq!(canonical_number(" 7 "), "7");
        assert_eq!(canonical_number("Extra"), "Extra");
        assert_eq!(canonical_number("1.2.3"), "1.2.3");
    }
}
