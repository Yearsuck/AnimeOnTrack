//! Title matching for sources that do not know AniList ids.
//!
//! MangaDex is matched by its `links.al` field; the other sites only have titles. A wrong
//! series would put another manga's chapters under the user's progress, so [`pick`] accepts:
//! - a name equal to an AniList title or synonym, once spelling is taken out of the way
//!   (case, accents, punctuation, spaces, "The", "(Official)", romanisation, one typo in a
//!   long word);
//! - a title with or without its subtitle, only when the year and the kind of work agree.
//!
//! Extra words are otherwise another work ("Solo Leveling: Ragnarok"), and so are novels and
//! later seasons listed apart, whose chapter numbers start again.

use super::source::{Candidate, Wanted};
use crate::genres::strip_accents;
use crate::matching::{fold_romanization, levenshtein};

/// Lower case, letters and digits only, single spaces. "Re:Zero!" and "re zero" agree.
pub fn normalize(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut gap = true;
    for c in title.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            gap = false;
        } else if !gap {
            out.push(' ');
            gap = true;
        }
    }
    out.trim_end().to_string()
}

/// Index of the first candidate whose normalised title equals one of `wanted`.
/// An empty normalised title never matches. The strict measure of `coverage.rs`.
#[cfg(test)]
pub fn find_exact<S: AsRef<str>>(wanted: &[String], candidates: &[S]) -> Option<usize> {
    let wanted: Vec<String> = wanted.iter().map(|t| normalize(t)).filter(|t| !t.is_empty()).collect();
    candidates.iter().position(|c| {
        let c = normalize(c.as_ref());
        !c.is_empty() && wanted.contains(&c)
    })
}

/// Scores of a name against a title. Only [`ACCEPT`] and above is taken without more evidence.
const SAME_ID: i32 = 1000;
const SAME: i32 = 100;
const SAME_WORK: i32 = 95;
const SAME_SPELLING: i32 = 90;
const TYPO: i32 = 85;
const SUBTITLE: i32 = 60;
const ACCEPT: i32 = 80;

/// Words that say how a work is published, not which work it is.
const EDITION_WORDS: [&str; 23] = [
    "official", "oficial", "colored", "coloured", "color", "colour", "colores", "full", "fan", "webtoon",
    "manhwa", "manhua", "manga", "comic", "comics", "uncensored", "digital", "version", "translation", "scan",
    "es", "en", "espanol",
];
/// Words that name another kind of work; a comic is never one of these.
const NOVEL_WORDS: [&str; 5] = ["novel", "novela", "wn", "ln", "novels"];

/// A title reduced to what tells works apart.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    /// Lower case, no accents, no punctuation, no leading article nor edition words.
    words: String,
    /// `words` without spaces and with one romanisation.
    loose: String,
    /// 1 when the title names no season.
    season: u32,
    /// What comes before a subtitle, reduced the same way.
    base: Option<String>,
    novel: bool,
    /// Edition words were dropped ("Naruto Full Color").
    edition: bool,
}

fn plain(text: &str) -> String {
    // "Don't" and "Dont" are one word; other punctuation separates.
    let text: String = strip_accents(text).chars().filter(|c| !matches!(c, '\'' | '\u{2019}' | '\u{2018}' | '`')).collect();
    let text: String = text
        .chars()
        .map(|c| match c {
            '\u{101}' | '\u{100}' | '\u{e3}' => 'a',
            '\u{113}' | '\u{112}' => 'e',
            '\u{12b}' | '\u{12a}' => 'i',
            '\u{14d}' | '\u{14c}' | '\u{f5}' => 'o',
            '\u{16b}' | '\u{16a}' => 'u',
            '\u{e7}' | '\u{c7}' => 'c',
            other => other,
        })
        .collect();
    normalize(&text.replace('&', " and "))
}

/// "L3vel1ng" is how some sites keep a title out of takedown searches.
fn unleet(word: &str) -> String {
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    let digits = word.chars().filter(|c| c.is_ascii_digit()).count();
    if digits == 0 || letters < 3 || letters < digits {
        return word.to_string();
    }
    word.chars()
        .map(|c| match c {
            '0' => 'o',
            '1' => 'i',
            '3' => 'e',
            '4' => 'a',
            '5' => 's',
            '7' => 't',
            other => other,
        })
        .collect()
}

/// Words, the season they name, whether they say "novel" and whether an edition was dropped.
fn reduce(text: &str) -> (Vec<String>, u32, bool, bool) {
    // Only a bracketed tag, or the end of the title, can be an edition: "Comic Girls" is a name.
    let mut outside = String::new();
    let mut edition = false;
    let mut novel = false;
    let mut rest = text;
    while let Some(open) = rest.find(['(', '[', '\u{3010}']) {
        let Some(len) = rest[open..].find([')', ']', '\u{3011}']) else { break };
        let close = open + len;
        let close_len = rest[close..].chars().next().map_or(1, char::len_utf8);
        let open_len = rest[open..].chars().next().map_or(1, char::len_utf8);
        let inside = plain(&rest[open + open_len..close]);
        outside.push_str(&rest[..open]);
        if inside.split(' ').any(|w| NOVEL_WORDS.contains(&w)) {
            novel = true;
        } else if !inside.is_empty() && inside.split(' ').all(|w| EDITION_WORDS.contains(&w)) {
            edition = true;
        } else {
            outside.push(' ');
            outside.push_str(&inside);
        }
        outside.push(' ');
        rest = &rest[close + close_len..];
    }
    outside.push_str(rest);
    let mut words: Vec<String> = plain(&outside).split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect();
    let season = take_season(&mut words);
    while words.len() > 1 && words.last().is_some_and(|w| NOVEL_WORDS.contains(&w.as_str())) {
        novel = true;
        words.pop();
    }
    let trailing = ["official", "oficial", "colored", "coloured", "webtoon", "uncensored", "manhwa", "manhua", "manga"];
    while words.len() > 1 && words.last().is_some_and(|w| trailing.contains(&w.as_str())) {
        edition = true;
        words.pop();
    }
    if words.len() > 2 && words.ends_with(&["full".to_string(), "color".to_string()]) {
        edition = true;
        words.truncate(words.len() - 2);
    }
    if words.len() > 1 && matches!(words[0].as_str(), "the" | "a" | "an") {
        words.remove(0);
    }
    (words, season, novel, edition)
}

/// Remove a season at the end of `words`: "season 2", "2nd season", "s2", "temporada 2".
fn take_season(words: &mut Vec<String>) -> u32 {
    let number = |w: &str| -> Option<u32> {
        let digits = w.strip_suffix("st").or(w.strip_suffix("nd")).or(w.strip_suffix("rd")).or(w.strip_suffix("th"));
        digits.unwrap_or(w).parse().ok().filter(|n| (1..=20).contains(n))
    };
    let is_word = |w: &str| matches!(w, "season" | "temporada");
    let n = words.len();
    if n > 2 {
        let (a, b) = (words[n - 2].as_str(), words[n - 1].as_str());
        let found = if is_word(a) { number(b) } else if is_word(b) { number(a) } else { None };
        if let Some(season) = found {
            words.truncate(n - 2);
            return season;
        }
    }
    if n > 1 {
        let short = words[n - 1].strip_prefix('s').filter(|d| d.len() <= 2).and_then(|d| d.parse().ok());
        if let Some(season) = short.filter(|s: &u32| (1..=20).contains(s)) {
            words.pop();
            return season;
        }
    }
    1
}

impl Key {
    fn of(title: &str) -> Self {
        let (words, season, novel, edition) = reduce(title);
        let words = words.join(" ");
        let base = [": ", " - ", " \u{2013} ", " \u{2014} ", " ~", " \u{ff5e}", "\u{ff1a}"]
            .iter()
            .filter_map(|sep| title.find(sep))
            .min()
            .map(|at| reduce(&title[..at]).0.join(" "))
            .filter(|base| !base.is_empty() && *base != words);
        let loose = words.split(' ').map(unleet).collect::<Vec<_>>().join(" ");
        let loose = fold_romanization(&loose.replace(" wo ", " o ")).replace(' ', "");
        Self { words, loose, season, base, novel, edition }
    }
}

/// Same words, but for one letter (two in a very long word) of words long enough for a slip.
fn is_typo(a: &str, b: &str) -> bool {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    if a.len() != b.len() || a.iter().map(|w| w.chars().count()).sum::<usize>() < 12 {
        return false;
    }
    let mut slips = 0;
    for (x, y) in a.iter().zip(&b) {
        if x == y {
            continue;
        }
        let digits = |w: &str| w.chars().any(|c| c.is_ascii_digit());
        let shortest = x.chars().count().min(y.chars().count());
        // Short words carry the meaning (hero/zero), and a number is never a slip.
        if shortest < 6 || digits(x) || digits(y) {
            return false;
        }
        slips += levenshtein(x, y);
        if slips > if shortest > 9 { 2 } else { 1 } {
            return false;
        }
    }
    slips > 0
}

fn compare(wanted: &Key, name: &Key) -> i32 {
    if wanted.words.is_empty() || name.words.is_empty() || wanted.season != name.season {
        return 0;
    }
    let edition = if name.edition == wanted.edition { 0 } else { SAME - SAME_WORK };
    if wanted.words == name.words {
        SAME - edition
    } else if wanted.loose == name.loose && wanted.loose.chars().count() >= 4 {
        SAME_SPELLING - edition
    } else if is_typo(&wanted.words, &name.words) {
        TYPO - edition
    } else if wanted.base.as_ref() == Some(&name.words) || name.base.as_ref() == Some(&wanted.words) {
        SUBTITLE
    } else {
        0
    }
}

/// `true`/`false` when both sides say what kind of comic it is.
fn same_kind(wanted: &Wanted, candidate: &Candidate) -> Option<bool> {
    let kind = candidate.kind.as_deref()?.to_lowercase();
    let site = if kind.contains("manhwa") {
        "KR"
    } else if kind.contains("manhua") {
        "CN"
    } else if kind.contains("manga") {
        "JP"
    } else {
        return None;
    };
    let country = wanted.country.as_deref()?;
    Some(site == if country == "TW" || country == "HK" { "CN" } else { country })
}

fn is_novel_kind(candidate: &Candidate) -> bool {
    candidate.kind.as_deref().is_some_and(|k| {
        let k = plain(k);
        k.split(' ').any(|w| NOVEL_WORDS.contains(&w))
    })
}

/// How sure it is that `candidate` is the wanted work; 0 when it is not.
fn score(wanted: &Wanted, keys: &[Key], candidate: &Candidate) -> i32 {
    if candidate.anilist_id.is_some_and(|id| id != wanted.anilist_id) || is_novel_kind(candidate) {
        return 0;
    }
    // MangaDex gives a coloured edition the same id: the names settle which one it is.
    let sure = if candidate.anilist_id == Some(wanted.anilist_id) { SAME_ID } else { 0 };
    let mut best = 0;
    for name in candidate.names().map(Key::of) {
        if name.novel {
            // The title itself says it is the novel; an alternative name may be shared with it.
            if sure == 0 && name == Key::of(&candidate.title) {
                return 0;
            }
            continue;
        }
        for (i, key) in keys.iter().enumerate() {
            // "OP" as a synonym matches too much; as the title itself it is what it is.
            if i > 1 && key.words.is_ascii() && key.words.len() <= 3 {
                continue;
            }
            best = best.max(compare(key, &name));
        }
    }
    let years = wanted.year.zip(candidate.year).map(|(a, b)| (a - b).abs());
    let kinds = same_kind(wanted, candidate);
    if best == SUBTITLE && sure == 0 {
        let agreed = years == Some(0) && kinds != Some(false);
        return if agreed { ACCEPT } else { SUBTITLE };
    }
    if best > 0 {
        // Sites get years and kinds wrong, so these only settle ties, or sink a spelling guess.
        if years.is_some_and(|d| d > 2) {
            best -= if best >= SAME_WORK { 5 } else { 15 };
        }
        if kinds == Some(false) {
            best -= 3;
        }
    }
    sure + best
}

/// The accepted candidate, surest first; between equals the one with most chapters, then the
/// site's own order.
pub fn pick<'a>(wanted: &Wanted, candidates: &'a [Candidate]) -> Option<&'a Candidate> {
    let keys = wanted.keys();
    candidates
        .iter()
        .enumerate()
        .map(|(i, c)| (score(wanted, &keys, c), c.chapters.unwrap_or(0), std::cmp::Reverse(i), c))
        .filter(|(score, ..)| *score >= ACCEPT)
        .max_by_key(|(score, chapters, order, _)| (*score, *chapters, *order))
        .map(|(.., c)| c)
}

/// Candidates worth opening to learn their other names, in the site's order: the site returned
/// them for one of the wanted titles, and nothing rules them out yet.
pub fn worth_opening<'a>(wanted: &Wanted, candidates: &'a [Candidate], max: usize) -> Vec<&'a Candidate> {
    candidates
        .iter()
        .filter(|c| !is_novel_kind(c) && !Key::of(&c.title).novel && c.anilist_id.is_none_or(|id| id == wanted.anilist_id))
        .filter(|c| same_kind(wanted, c) != Some(false))
        .take(max)
        .collect()
}

impl Wanted {
    fn keys(&self) -> Vec<Key> {
        self.titles.iter().map(|t| Key::of(t)).filter(|k| !k.words.is_empty()).collect()
    }

    /// What to type in a site's search box, likeliest first: the first two titles in Latin
    /// script, what they say before a subtitle, one distinctive word (a site that writes the
    /// punctuation another way misses the whole title), the other titles, and last the native
    /// one. With `spanish`, the Spanish title goes right after the first one.
    pub fn search_terms(&self, spanish: bool, max: usize) -> Vec<String> {
        let is_latin = |t: &str| t.chars().filter(|c| c.is_alphabetic()).all(|c| strip_accents(&c.to_string()).is_ascii());
        let latin: Vec<&String> = self.titles.iter().filter(|t| !t.trim().is_empty() && is_latin(t)).collect();
        let mut terms: Vec<String> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let mut add = |term: &str| {
            let term = term.trim().trim_matches(['[', ']', '(', ')', '"']).trim();
            let key = plain(term);
            if !key.is_empty() && !seen.contains(&key) {
                seen.push(key);
                terms.push(term.to_string());
            }
        };
        let main = &latin[..latin.len().min(2)];
        main.iter().take(1).for_each(|t| add(t));
        if spanish {
            let guess = latin.iter().skip(1).find(|t| looks_spanish(t)).map(|t| t.as_str());
            self.spanish.first().map(String::as_str).or(guess).into_iter().for_each(&mut add);
        }
        main.iter().for_each(|t| add(t));
        if spanish {
            self.spanish.iter().take(3).for_each(|t| add(t));
        }
        for title in main {
            let words: Vec<&str> = title.split_whitespace().collect();
            let base = [": ", " - ", " ~"].iter().filter_map(|s| title.find(s)).min().map(|at| &title[..at]);
            if let Some(base) = base.filter(|b| b.len() >= 4) {
                add(base);
            } else if words.len() > 6 {
                add(&words[..4].join(" "));
            }
        }
        main.iter().filter_map(|t| distinctive_word(t)).take(1).for_each(&mut add);
        latin.iter().for_each(|t| add(t));
        self.titles.iter().filter(|t| !is_latin(t)).for_each(|t| add(t));
        terms.truncate(max);
        terms
    }
}

/// The longest word of a title with punctuation in it: "Kaiju" for "Kaiju No.8".
fn distinctive_word(title: &str) -> Option<&str> {
    if title.chars().all(|c| c.is_alphanumeric() || c == ' ') {
        return None;
    }
    let words = title.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 5);
    // The first of the longest, not the last.
    words.rev().max_by_key(|w| w.chars().count())
}

fn looks_spanish(title: &str) -> bool {
    let lower = format!(" {} ", title.to_lowercase());
    lower.contains('\u{f1}')
        || [" el ", " la ", " los ", " las ", " de ", " del ", " en ", " un ", " una ", " y ", " que ", " mi "]
            .iter()
            .filter(|w| lower.contains(*w))
            .count()
            >= 1
            && ![" the ", " of ", " no ", " ni ", " le ", " et "].iter().any(|w| lower.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuation_and_case_do_not_matter() {
        assert_eq!(normalize("Re:Zero -Starting Life-"), "re zero starting life");
        assert_eq!(normalize("  Kagurabachi!! "), "kagurabachi");
    }

    #[test]
    fn exact_titles_match_synonyms_too() {
        let wanted = vec!["Kagurabachi".to_string(), "カグラバチ".to_string()];
        let found = ["Kagurabachi 2", "kagurabachi"];
        assert_eq!(find_exact(&wanted, &found), Some(1));
    }

    #[test]
    fn similar_is_not_enough() {
        let wanted = vec!["One Piece".to_string()];
        assert_eq!(find_exact(&wanted, &["One Piece Party", "One Pieces"]), None);
    }

    #[test]
    fn empty_titles_never_match() {
        assert_eq!(find_exact(&["!!!".to_string()], &["???"]), None);
    }

    fn wanted(titles: &[&str]) -> Wanted {
        Wanted {
            anilist_id: 7,
            titles: titles.iter().map(|t| t.to_string()).collect(),
            country: Some("KR".into()),
            year: Some(2018),
            ..Default::default()
        }
    }

    fn named(title: &str) -> Candidate {
        Candidate { id: title.into(), title: title.into(), ..Default::default() }
    }

    fn picked(wanted: &Wanted, candidates: &[Candidate]) -> Option<String> {
        pick(wanted, candidates).map(|c| c.title.clone())
    }

    #[test]
    fn spelling_does_not_tell_works_apart() {
        for (title, name) in [
            ("Solo Leveling", "SOLO  LEVELING!"),
            ("Solo Leveling", "Solo Leveling (Official)"),
            ("Solo Leveling", "Solo Leveling [Colored]"),
            ("The Beginning After the End", "Beginning After the End"),
            ("Re:Zero kara Hajimeru", "ReZero Kara Hajimeru"),
            ("Shingeki no Kyojin", "Shingeki no Kyoujin"),
            ("Omniscient Reader's Viewpoint", "Omniscient Readers Viewpoint"),
            ("Dr. STONE", "Dr.Stone"),
            ("Pok\u{e9}mon Adventures", "Pokemon Adventures"),
            ("Tower of God", "Tower of God Season 1"),
            ("Mercenary Enrollment", "Mercenary Enrolment"),
            ("Jujutsu Kaisen", "Jujutsu Kaisen Manga"),
            ("Solo Leveling", "Solo L3vel1ng"),
            ("Jūjutsu Kaisen", "Jujutsu Kaisen"),
        ] {
            assert_eq!(picked(&wanted(&[title]), &[named(name)]).as_deref(), Some(name), "{title} / {name}");
        }
    }

    #[test]
    fn other_works_are_refused() {
        for (title, name) in [
            ("Solo Leveling", "Solo Leveling: Ragnarok"),
            ("Solo Leveling: Ragnarok", "Solo Leveling"),
            ("Solo Leveling", "Solo Leveling Novel"),
            ("Solo Leveling", "Solo leveling (Novela)"),
            ("Tower of God", "Tower of God Season 2"),
            ("One Piece", "One Piece Party"),
            ("One Piece", "One Pieces"),
            ("My Hero Academia", "My Zero Academia"),
            ("Naruto", "Boruto"),
            ("Mob Psycho 100", "Mob Psycho 101"),
            ("Boruto: Naruto Next Generations", "Naruto"),
        ] {
            assert_eq!(picked(&wanted(&[title]), &[named(name)]), None, "{title} / {name}");
        }
    }

    #[test]
    fn a_subtitle_needs_the_year_and_the_kind_to_agree() {
        let w = wanted(&["Nano Machine: The Demonic Cult"]);
        let mut c = named("Nano Machine");
        assert_eq!(picked(&w, &[c.clone()]), None);
        c.year = Some(2018);
        assert!(pick(&w, &[c.clone()]).is_some());
        c.kind = Some("Manga".into());
        assert_eq!(picked(&w, &[c]), None);
    }

    #[test]
    fn other_names_ids_and_kinds_count() {
        let w = wanted(&["Solo Leveling", "Na Honjaman Level Up", "\u{b098} \u{d63c}\u{c790}\u{b9cc} \u{b808}\u{bca8}\u{c5c5}"]);
        let mut other = named("I Level Up Alone");
        other.alt_titles = vec!["\u{b098} \u{d63c}\u{c790}\u{b9cc} \u{b808}\u{bca8}\u{c5c5}".into()];
        assert!(pick(&w, &[other]).is_some());
        let mut novel = named("Solo Leveling");
        novel.kind = Some("Light Novel".into());
        assert_eq!(picked(&w, &[novel]), None);
        let mut wrong_id = named("Solo Leveling");
        wrong_id.anilist_id = Some(8);
        assert_eq!(picked(&w, &[wrong_id]), None);
        let mut right_id = named("Whatever");
        right_id.anilist_id = Some(7);
        assert!(pick(&w, std::slice::from_ref(&right_id)).is_some());
        let mut coloured = named("Solo Leveling (Official Colored)");
        coloured.anilist_id = Some(7);
        let mut plain = named("Solo Leveling");
        plain.anilist_id = Some(7);
        assert_eq!(picked(&w, &[right_id, coloured, plain]).as_deref(), Some("Solo Leveling"));
    }

    #[test]
    fn the_surest_candidate_wins_then_the_longest() {
        let w = wanted(&["Naruto"]);
        let mut short = named("Naruto");
        short.id = "short".into();
        short.chapters = Some(3);
        let mut long = short.clone();
        long.id = "long".into();
        long.chapters = Some(700);
        let mut coloured = named("Naruto (Full Color)");
        coloured.chapters = Some(900);
        assert_eq!(pick(&w, &[coloured, short, long]).unwrap().id, "long");
    }

    #[test]
    fn a_short_synonym_does_not_match() {
        assert_eq!(picked(&wanted(&["One Piece", "One Piece JP", "OP"]), &[named("OP")]), None);
        assert!(pick(&wanted(&["Ao"]), &[named("AO")]).is_some());
    }

    #[test]
    fn searches_go_from_the_likeliest_title() {
        let w = wanted(&[
            "Re:ZERO -Starting Life-: Chapter 1",
            "Re:Zero",
            "\u{4e00}",
            "Empezar de cero en otro mundo",
            "Other",
        ]);
        let first = "Re:ZERO -Starting Life-: Chapter 1";
        assert_eq!(
            w.search_terms(false, 9),
            [first, "Re:Zero", "Re:ZERO -Starting Life-", "Starting", "Empezar de cero en otro mundo", "Other", "\u{4e00}"]
        );
        assert_eq!(w.search_terms(true, 3), [first, "Empezar de cero en otro mundo", "Re:Zero"]);
        let mut named = w.clone();
        named.add_names(vec![("es-la".into(), "Zero".into()), ("en".into(), "Re:zero".into())]);
        assert_eq!(named.search_terms(true, 3), [first, "Zero", "Re:Zero"], "a name known to be Spanish beats a guess");
        assert_eq!(named.titles.len(), w.titles.len() + 1);
        assert_eq!(wanted(&["\u{4e00}"]).search_terms(false, 3), ["\u{4e00}"]);
        assert_eq!(wanted(&["[Oshi no Ko]"]).search_terms(false, 3), ["Oshi no Ko"]);
        assert_eq!(wanted(&["Kaiju No.8"]).search_terms(false, 3), ["Kaiju No.8", "Kaiju"]);
    }
}
