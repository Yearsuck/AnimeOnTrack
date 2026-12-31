//! Is a text site's novel the one AniList names? A pure, tolerant title match.
//!
//! Text sites decorate titles ("(LN)", "full version"), respell them ("Highschool", "wo"/"o",
//! "Shoujo"/"Shojo"), swap or drop subtitles, and host fan fiction named after the original
//! ("Mushoku Tensei: Reincarnated as a Beast Race"). The rule that keeps those out: every
//! part of the candidate's title must be a part of a title AniList gives. A part nobody
//! knows is another work. Similarity scores are not used.

/// How sure a match is; the order is the preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    /// Only the part before the subtitle, shared by several AniList titles.
    Base,
    /// The same parts in another order, or two AniList titles joined.
    Parts,
    /// The same title once decorations are gone.
    Decorated,
    Exact,
}

/// Words that describe the edition, not the work.
const DECORATIONS: &[&str] = &[
    "light novel", "web novel", "webnovel", "lightnovel", "novela ligera", "novela web", "full version",
    "full novel", "complete", "completed", "completa", "finalizada", "novel", "novela", "english", "ln", "wn", "nl", "nw",
    "season 1", "temporada 1", "year 1",
];

/// A subtitle holding one of these is a sequel or a side story: its base title is another work.
const SEQUEL_WORDS: &[&str] = &[
    "2", "3", "4", "5", "6", "7", "ii", "iii", "iv", "nd", "2nd", "3rd", "year", "part", "parte", "season",
    "temporada", "arc", "vol", "volume", "progressive", "alternative", "another", "side", "story", "stories",
    "gaiden", "after", "before", "zero", "ex", "ss", "if", "new", "testament", "anthology", "regarding", "acerca",
    "spin", "off", "memory", "episode", "prequel", "sequel", "short", "next", "hen",
];

/// Fewest characters (letters and digits) of a title worth comparing: "SAO" says too little.
const MIN_KEY: usize = 4;
/// Fewest characters of a base title that stands for the whole one.
const MIN_BASE: usize = 10;
/// Fewest characters of a base title worth a search of its own.
const MIN_HEAD: usize = 6;

fn fold_char(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'ē' => 'e',
        'í' | 'ì' | 'î' | 'ï' | 'ī' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ō' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'ū' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        // Full-width Latin letters and digits.
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        _ => c,
    }
}

/// Lower-case words without accents or punctuation. Apostrophes join ("I'm" is "im").
pub(super) fn words(title: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in title.replace('&', " and ").chars().flat_map(char::to_lowercase).map(fold_char) {
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        } else if !matches!(c, '\'' | '’' | '‘' | '`' | '\u{307}') && !word.is_empty() {
            out.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

/// One comparable string: no spaces, no leading article, romaji spellings folded.
fn key_of(words: &[String]) -> String {
    let words = match words.first().map(String::as_str) {
        Some("the" | "a" | "an") if words.len() > 1 => &words[1..],
        _ => words,
    };
    words
        .iter()
        .map(|w| if w == "wo" { "o" } else { w.as_str() })
        .collect::<String>()
        .replace("ou", "o")
        .replace("oo", "o")
        .replace("uu", "u")
}

fn is_number(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit())
}

/// The words without edition words and volume ranges at the end.
fn undecorated(mut words: Vec<String>) -> Vec<String> {
    loop {
        let before = words.len();
        for decoration in DECORATIONS {
            let tail: Vec<&str> = decoration.split(' ').collect();
            if words.len() > tail.len() && words[words.len() - tail.len()..].iter().zip(&tail).all(|(a, b)| a == b) {
                words.truncate(words.len() - tail.len());
            }
        }
        // "Vol. 1", "Volume 1 5".
        let digits = words.iter().rev().take_while(|w| is_number(w)).count();
        if digits > 0 && words.len() > digits + 1 {
            let at = words.len() - digits - 1;
            if matches!(words[at].as_str(), "vol" | "vols" | "volume" | "volumes" | "volumen" | "tomo") {
                words.truncate(at);
            }
        }
        if words.len() == before {
            return words;
        }
    }
}

fn is_decoration(words: &[String]) -> bool {
    let joined = words.join(" ");
    DECORATIONS.contains(&joined.as_str())
}

/// The parts of a title around ": ", " - ", "~", dashes, bars and brackets.
fn parts(title: &str) -> Vec<Vec<String>> {
    let chars: Vec<char> = title.chars().collect();
    let mut out = Vec::new();
    let mut from = 0;
    for (i, c) in chars.iter().enumerate() {
        let before_space = i > 0 && chars[i - 1].is_whitespace();
        let after_space = chars.get(i + 1).is_none_or(|n| n.is_whitespace());
        let splits = match c {
            '~' | '～' | '〜' | '–' | '—' | '―' | '|' | '(' | ')' | '[' | ']' | '【' | '】' | '：' => true,
            // "Re:Zero" and "Fate/Zero" are one name.
            ':' => after_space,
            '/' => before_space && after_space,
            '-' => before_space || after_space,
            _ => false,
        };
        if splits {
            out.push(words(&chars[from..i].iter().collect::<String>()));
            from = i + 1;
        }
    }
    out.push(words(&chars[from..].iter().collect::<String>()));
    out.retain(|p| !p.is_empty() && !is_decoration(p));
    out.into_iter().map(undecorated).collect()
}

#[derive(Debug)]
struct Wanted {
    full: String,
    plain: String,
    parts: Vec<String>,
}

/// The AniList titles, ready to compare candidates with.
#[derive(Debug)]
pub struct TitleMatcher {
    wanted: Vec<Wanted>,
    /// Base titles that stand for the whole work.
    bases: Vec<String>,
}

impl TitleMatcher {
    pub fn new(titles: &[String]) -> Self {
        let mut wanted = Vec::new();
        // (base, subtitle, the subtitle names a sequel)
        let mut split: Vec<(String, String, bool)> = Vec::new();
        for title in titles {
            let all = words(title);
            let full = key_of(&all);
            if full.chars().count() < MIN_KEY {
                continue;
            }
            let parts = parts(title);
            if parts.len() > 1 && parts[0].len() > 1 {
                let rest = parts[1..].concat();
                let sequel = rest.iter().any(|w| SEQUEL_WORDS.contains(&w.as_str()));
                split.push((key_of(&parts[0]), key_of(&rest), sequel));
            }
            wanted.push(Wanted {
                full,
                plain: key_of(&undecorated(all)),
                parts: parts.iter().map(|p| key_of(p)).filter(|k| !k.is_empty()).collect(),
            });
        }
        // "Mushoku Tensei" stands for the novel because AniList puts different subtitles after
        // it. "Chainsaw Man: Buddy Stories" keeps the same one: the base is another work.
        let bases = split
            .iter()
            .filter(|(base, rest, _)| {
                base.chars().count() >= MIN_BASE
                    && split.iter().any(|(b, r, _)| b == base && r != rest)
                    && !split.iter().any(|(b, _, sequel)| b == base && *sequel)
            })
            .map(|(base, _, _)| base.clone())
            .collect();
        Self { wanted, bases }
    }

    /// How `candidate` matches, or `None` when it is (or may be) another work.
    pub fn check(&self, candidate: &str) -> Option<Confidence> {
        let all = words(candidate);
        let full = key_of(&all);
        if full.is_empty() {
            return None;
        }
        if self.wanted.iter().any(|w| w.full == full) {
            return Some(Confidence::Exact);
        }
        let plain = key_of(&undecorated(all));
        let parts: Vec<String> = parts(candidate).iter().map(|p| key_of(p)).filter(|k| !k.is_empty()).collect();
        let single = parts.len() == 1;
        let is_one = |key: &str| self.wanted.iter().any(|w| w.full == key || w.plain == key);
        if is_one(&plain) || (single && is_one(&parts[0])) {
            return Some(Confidence::Decorated);
        }
        let known = |part: &String| is_one(part) || self.wanted.iter().any(|w| w.parts.contains(part));
        if parts.len() > 1 && parts.iter().all(known) {
            let whole = self.wanted.iter().any(|w| {
                parts.contains(&w.plain) || (!w.parts.is_empty() && w.parts.iter().all(|p| parts.contains(p)))
            });
            if whole {
                return Some(Confidence::Parts);
            }
        }
        let base = if single { &parts[0] } else { &plain };
        self.bases.contains(base).then_some(Confidence::Base)
    }

    /// The candidates that match, best first (ties keep the site's order).
    pub fn rank<S: AsRef<str>>(&self, candidates: &[S]) -> Vec<usize> {
        let mut found: Vec<(Confidence, usize)> =
            candidates.iter().enumerate().filter_map(|(i, c)| self.check(c.as_ref()).map(|q| (q, i))).collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        found.into_iter().map(|(_, i)| i).collect()
    }
}

/// A title in Latin letters: the only kind these sites index.
fn is_latin(title: &str) -> bool {
    title.chars().any(char::is_alphabetic) && title.chars().all(|c| !c.is_alphabetic() || (c as u32) < 0x250)
}

/// What to type in a site's search box, likeliest first, at most `max`: the Latin titles
/// (AniList order: English, romaji, synonyms) without punctuation, each long one also by
/// the part before its subtitle, because most sites want every word to be in the title.
pub fn queries(titles: &[String], max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut later: Vec<String> = Vec::new();
    let add = |list: &mut Vec<String>, q: String, seen: &mut Vec<String>| {
        let key = q.to_lowercase();
        if q.chars().filter(|c| c.is_alphanumeric()).count() >= MIN_KEY && !seen.contains(&key) {
            seen.push(key);
            list.push(q);
        }
    };
    let mut seen = Vec::new();
    for title in titles.iter().filter(|t| is_latin(t)) {
        let head = title
            .char_indices()
            .find(|(i, c)| {
                *i > 0
                    && (matches!(c, '~' | '～' | '–' | '—' | '―' | '(' | '[')
                        || (*c == ':' && title[i + 1..].starts_with(' '))
                        || (*c == '-' && title[..*i].ends_with(' ')))
            })
            .map(|(i, _)| title[..i].trim());
        let clean = |t: &str| {
            let spaced: String =
                t.chars().map(|c| if c.is_alphanumeric() || matches!(c, '\'' | '’' | ':' | '-' | '/') { c } else { ' ' }).collect();
            let spaced = spaced.replace('’', "'");
            let words = spaced.split_whitespace().map(|w| w.trim_matches([':', '-', '/'])).filter(|w| !w.is_empty());
            words.collect::<Vec<_>>().join(" ")
        };
        match head.filter(|h| h.chars().filter(|c| c.is_alphanumeric()).count() >= MIN_HEAD) {
            // The head finds the full title too, and more candidates to judge.
            Some(head) => {
                add(&mut out, clean(head), &mut seen);
                add(&mut later, clean(title), &mut seen);
            }
            None => add(&mut out, clean(title), &mut seen),
        }
    }
    out.extend(later);
    out.truncate(max);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Confidence::*;

    fn matcher(titles: &[&str]) -> TitleMatcher {
        TitleMatcher::new(&titles.iter().map(|t| t.to_string()).collect::<Vec<_>>())
    }

    const MUSHOKU: &[&str] = &[
        "Mushoku Tensei: Jobless Reincarnation",
        "Mushoku Tensei: Isekai Ittara Honki Dasu",
        "Mushoku Tensei: In dieser Welt mach ich alles anders",
        "無職転生 ～異世界行ったら本気だす～",
    ];

    #[test]
    fn the_original_is_found_under_its_many_names() {
        let m = matcher(MUSHOKU);
        assert_eq!(m.check("Mushoku Tensei: Jobless Reincarnation"), Some(Exact));
        assert_eq!(m.check("Mushoku Tensei - Jobless Reincarnation (LN)"), Some(Decorated));
        assert_eq!(m.check("Jobless Reincarnation - Mushoku Tensei"), Some(Parts));
        assert_eq!(m.check("Mushoku Tensei full version"), Some(Base));
        assert_eq!(m.check("Mushoku Tensei (WN)"), Some(Base));
        assert_eq!(m.check("Mushoku Tensei"), Some(Base));
        assert_eq!(m.check("無職転生 ~異世界行ったら本気だす~"), Some(Exact));
    }

    #[test]
    fn fan_fiction_and_spin_offs_are_refused() {
        let m = matcher(MUSHOKU);
        for other in [
            "Mushoku Tensei: Reincarnated as a Beast Race",
            "Mushoku Tensei: A New Journey to Another World",
            "Mushoku Tensei: Rudeus Who Became a Beautiful Girl",
            "Mushoku Tensei: the Apostle of God",
            "Mushoku Tensei: Redundant Reincarnation",
            "Mushoku Tensei Redundancy",
            "Jobless Reincarnation",
        ] {
            assert_eq!(m.check(other), None, "{other}");
        }
        let overlord = matcher(&["Overlord", "オーバーロード"]);
        assert_eq!(overlord.check("Overlord LN"), Some(Decorated));
        for other in ["Silver Overlord", "Overlord: The Undead King", "Overlord in Marvel", "Overlord 2"] {
            assert_eq!(overlord.check(other), None, "{other}");
        }
    }

    #[test]
    fn a_sequel_or_side_story_never_takes_the_main_series() {
        let year2 = matcher(&["Classroom of the Elite: Year 2", "Classroom of the Elite 2nd Year", "Youjitsu"]);
        assert_eq!(year2.check("Classroom of the Elite"), None);
        assert_eq!(year2.check("Classroom of the Elite Year 2 (LN)"), Some(Decorated));
        let sao = matcher(&["Sword Art Online: Progressive", "Sword Art Online Progressive", "SAO Progressive"]);
        assert_eq!(sao.check("Sword Art Online"), None);
        let bleach = matcher(&["Bleach: Can't Fear Your Own World", "BLEACH Can't Fear Your Own World"]);
        assert_eq!(bleach.check("Bleach"), None);
        let bloom = matcher(&["Bloom Into You: Regarding Saeki Sayaka", "Bloom Into You: Acerca de Sayaka Saeki"]);
        assert_eq!(bloom.check("Bloom Into You"), None);
        let main = matcher(&["Sword Art Online", "SAO"]);
        assert_eq!(main.check("Sword Art Online: Progressive"), None);
        assert_eq!(main.check("SAO"), None, "too short to tell");
    }

    #[test]
    fn spelling_punctuation_accents_and_articles_do_not_matter() {
        let m = matcher(&["The Irregular at Magic High School", "Mahouka Koukou no Rettousei"]);
        assert_eq!(m.check("Irregular at Magic Highschool"), Some(Exact));
        assert_eq!(m.check("Mahōka Kōkō no Rettōsei"), Some(Exact));
        let m = matcher(&["Dungeon ni Deai wo Motomeru no wa Machigatteiru Darou ka", "So I’m a Spider, So What?"]);
        assert_eq!(m.check("Dungeon ni Deai o Motomeru no wa Machigatteiru Daro ka"), Some(Exact));
        assert_eq!(m.check("So I'm a Spider, So What? (Light Novel)"), Some(Decorated));
        let m = matcher(&["Los diarios de la boticaria"]);
        assert_eq!(m.check("Los Diarios de la Boticaria – Novela Ligera"), Some(Decorated));
    }

    #[test]
    fn two_known_titles_joined_are_one_work() {
        let m = matcher(&["The Apothecary Diaries", "Kusuriya no Hitorigoto"]);
        assert_eq!(m.check("Kusuriya no Hitorigoto (The Apothecary Diaries)"), Some(Parts));
        assert_eq!(m.check("Kusuriya no Hitorigoto – Maomao"), None);
        assert_eq!(m.check("The Apothecary Diaries Vol. 1-5"), Some(Decorated));
    }

    #[test]
    fn the_best_candidate_goes_first() {
        let m = matcher(MUSHOKU);
        let found = ["Mushoku Tensei", "Other", "Mushoku Tensei (LN) - Jobless Reincarnation", "Mushoku Tensei: Jobless Reincarnation"];
        assert_eq!(m.rank(&found), [3, 2, 0]);
        assert!(m.rank(&["", "!!"]).is_empty());
    }

    #[test]
    fn queries_are_latin_unique_and_start_with_the_base_title() {
        let titles: Vec<String> = MUSHOKU.iter().map(|t| t.to_string()).collect();
        assert_eq!(
            queries(&titles, 3),
            ["Mushoku Tensei", "Mushoku Tensei Jobless Reincarnation", "Mushoku Tensei Isekai Ittara Honki Dasu"]
        );
        let titles = ["Re:ZERO -Starting Life in Another World-".to_string(), "So I’m a Spider, So What?".to_string()];
        assert_eq!(
            queries(&titles, 9),
            ["Re:ZERO", "So I'm a Spider So What", "Re:ZERO Starting Life in Another World"]
        );
        assert!(queries(&["無職転生".to_string()], 3).is_empty());
    }
}
