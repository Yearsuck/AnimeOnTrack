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

/// One list generates the enum, `ALL` and `dispatch!`.
macro_rules! sources {
    ($d:tt $($kind:ident => $source:expr),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum SourceKind {
            $($kind),+
        }

        impl SourceKind {
            /// In order of preference when two sources carry the same chapter and language.
            pub const ALL: [SourceKind; [$(stringify!($kind)),+].len()] = [$(Self::$kind),+];
        }

        macro_rules! dispatch {
            ($d this:ident, $d bound:ident => $d call:expr) => {
                match $d this {
                    $(SourceKind::$kind => {
                        let $d bound = $source;
                        $d call
                    })+
                }
            };
        }
    };
}

// To add a site: write its file, add one line here (the order is the order of preference)
// and its name in `SOURCE_NAMES` of `src/lib/mangaChapters.ts`.
sources! { $
    MangaDex => MangaDex,
    Atsumaru => AtsumaruSource,
    MangaTaro => MangaTaroSource,
    WeebCentral => WeebCentral,
    Mangapill => Mangapill,
    MangaKatana => MangaKatana,
    MangaOni => MangaOni,
    ManhwaWeb => ManhwaWeb,
    LectorTmo => LectorTmo,
    InManga => InManga,
}

impl SourceKind {
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Whether the site can have chapters in any of `languages`.
    pub fn serves(self, languages: &[String]) -> bool {
        self.language().is_none_or(|only| languages.iter().any(|language| language == only))
    }
}

impl MangaSource for SourceKind {
    fn id(&self) -> &'static str {
        dispatch!(self, source => source.id())
    }

    fn language(&self) -> Option<&'static str> {
        dispatch!(self, source => source.language())
    }

    fn validate_id(&self, id: &str) -> Result<()> {
        dispatch!(self, source => source.validate_id(id))
    }

    fn image_referer(&self) -> Option<&'static str> {
        dispatch!(self, source => source.image_referer())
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
    fn each_site_keeps_its_id_language_and_referer() {
        let table = [
            (SourceKind::MangaDex, "mangadex", None, None),
            (SourceKind::Atsumaru, "atsumaru", Some("en"), None),
            (SourceKind::MangaTaro, "mangataro", Some("en"), None),
            (SourceKind::WeebCentral, "weebcentral", Some("en"), None),
            (SourceKind::Mangapill, "mangapill", Some("en"), Some("https://mangapill.com/")),
            (SourceKind::MangaKatana, "mangakatana", Some("en"), None),
            (SourceKind::MangaOni, "mangaoni", Some("es"), None),
            (SourceKind::ManhwaWeb, "manhwaweb", Some("es"), Some("https://manhwaweb.com/")),
            (SourceKind::LectorTmo, "lectortmo", Some("es"), None),
            (SourceKind::InManga, "inmanga", Some("es"), None),
        ];
        assert_eq!(table.map(|row| row.0), SourceKind::ALL);
        for (kind, id, language, referer) in table {
            assert_eq!((kind.id(), kind.language(), kind.image_referer()), (id, language, referer), "{kind:?}");
            assert_eq!(kind.is_spanish(), language == Some("es"), "{kind:?}");
        }
    }

    #[test]
    fn a_site_of_many_languages_serves_any_and_the_others_only_theirs() {
        assert!(SourceKind::MangaDex.serves(&["fr".into()]));
        assert!(!SourceKind::Atsumaru.serves(&["es".into()]));
    }

    #[test]
    fn the_frontend_names_the_same_sources_in_the_same_order() {
        let ts = include_str!("../../../src/lib/mangaChapters.ts");
        let (_, rest) = ts.split_once("SOURCE_NAMES: Record<string, string> = {").expect("SOURCE_NAMES");
        let (body, _) = rest.split_once('}').expect("end of SOURCE_NAMES");
        let keys: Vec<&str> = body.lines().filter_map(|line| line.split_once(':')).map(|(key, _)| key.trim()).collect();
        assert_eq!(keys, SourceKind::ALL.map(|kind| kind.id()));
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
