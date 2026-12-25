//! One rule for the chapter numbers the sites disagree on, applied wherever chapters are read.
//! Nothing stored is rewritten.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::db::parse_ep_number;

/// What the stored rows of one title say about its numbers.
#[derive(Debug, Default)]
pub(crate) struct Numbering {
    /// The title has a chapter 0 and one prologue number, so a site's "0.01" is that same chapter.
    folds_prologue: bool,
    /// Numbers past the end of a finished title that a single site has: not to be left pending.
    extras: HashSet<String>,
}

impl Numbering {
    /// `rows` are every (number, source) of the title, in all languages. `total` is AniList's
    /// chapter count, only for a finished title.
    pub(crate) fn of<'a>(rows: impl Iterator<Item = (&'a str, &'a str)> + Clone, total: Option<i64>) -> Self {
        let has_zero = rows.clone().any(|(n, _)| parse_ep_number(n) == Some(0.0));
        // Two of them ("0.01" and "0.02") are chapters of their own.
        let mut prologues = rows.clone().filter(|(n, _)| is_prologue(n)).filter_map(|(n, _)| parse_ep_number(n));
        let first = prologues.next();
        let folds_prologue = has_zero && prologues.all(|v| Some(v) == first);
        let mut numbering = Numbering { folds_prologue, extras: HashSet::new() };
        let Some(total) = total.filter(|t| *t > 0) else { return numbering };

        let mut sources: BTreeMap<&str, HashSet<&str>> = BTreeMap::new();
        for (number, source) in rows {
            sources.entry(numbering.canonical(number)).or_default().insert(source);
        }
        let value = |n: &str| parse_ep_number(n).unwrap_or(0.0);
        // Only strictly past the total: a number at or under it may be a real chapter counted
        // otherwise. A title counted from 0 ends at total - 1, so that is "reaching the end".
        let total = total as f64;
        let counts_from_zero: HashSet<&str> =
            sources.iter().filter(|(n, _)| value(n) == 0.0).flat_map(|(_, s)| s.iter().copied()).collect();
        let reach: HashSet<&str> = sources
            .iter()
            .flat_map(|(n, s)| s.iter().map(move |source| (value(n), *source)))
            .filter(|(v, source)| *v >= total || (*v >= total - 1.0 && counts_from_zero.contains(source)))
            .map(|(_, source)| source)
            .collect();
        let extras = sources
            .iter()
            .filter(|(n, s)| value(n) > total && s.len() == 1)
            // Only when another site reaches the end: alone, a site may well be right.
            .filter(|(_, s)| reach.iter().any(|other| !s.contains(other)))
            .map(|(n, _)| n.to_string())
            .collect();
        numbering.extras = extras;
        numbering
    }

    /// The number a stored row is read as.
    pub(crate) fn canonical<'a>(&self, number: &'a str) -> &'a str {
        if self.folds_prologue && is_prologue(number) {
            "0"
        } else {
            number
        }
    }

    pub(crate) fn is_extra(&self, number: &str) -> bool {
        self.extras.contains(number)
    }
}

pub(crate) fn is_prologue(number: &str) -> bool {
    number.starts_with("0.0") && parse_ep_number(number).is_some_and(|v| v > 0.0)
}

/// The numbers of a title in `languages`, each once, with whether it is an extra.
/// `rows` are (number, source, language).
pub(crate) fn shown_numbers(
    rows: &[(String, String, String)],
    total: Option<i64>,
    languages: &[String],
) -> Vec<(String, bool)> {
    let numbering = Numbering::of(rows.iter().map(|r| (r.0.as_str(), r.1.as_str())), total);
    let mut seen: HashMap<&str, bool> = HashMap::new();
    for (number, _, language) in rows {
        if languages.contains(language) {
            let number = numbering.canonical(number);
            seen.insert(number, numbering.is_extra(number));
        }
    }
    seen.into_iter().map(|(n, extra)| (n.to_string(), extra)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(sources: &[(&'static str, &[&'static str])]) -> Vec<(&'static str, &'static str)> {
        sources.iter().flat_map(|(source, numbers)| numbers.iter().map(move |n| (*n, *source))).collect()
    }

    fn of(rows: &[(&'static str, &'static str)], total: Option<i64>) -> Numbering {
        Numbering::of(rows.iter().copied(), total)
    }

    #[test]
    fn a_prologue_is_chapter_zero_only_when_there_is_one() {
        let with = rows(&[("a", &["0", "1"]), ("b", &["0.01", "1"])]);
        assert_eq!(of(&with, None).canonical("0.01"), "0");
        assert_eq!(of(&with, None).canonical("0.5"), "0.5");
        let without = rows(&[("b", &["0.01", "1"])]);
        assert_eq!(of(&without, None).canonical("0.01"), "0.01");
    }

    #[test]
    fn two_prologues_are_chapters_of_their_own() {
        let two = rows(&[("a", &["0", "1"]), ("b", &["0.01", "0.02"])]);
        for number in ["0.01", "0.02"] {
            assert_eq!(of(&two, None).canonical(number), number);
        }
        let one_twice = rows(&[("a", &["0", "0.01"]), ("b", &["0.010"])]);
        assert_eq!(of(&one_twice, None).canonical("0.01"), "0");
    }

    #[test]
    fn past_the_total_of_a_finished_title_one_site_alone_is_an_extra() {
        let all = rows(&[
            ("a", &["0", "1", "2", "3"]),
            ("b", &["0", "1", "2", "2.5", "3"]),
            ("c", &["0.01", "3.5", "4"]),
            ("d", &["4.5"]),
            ("e", &["4.6"]),
            ("f", &["4.6"]),
        ]);
        let n = of(&all, Some(4));
        assert!(n.is_extra("4.5"));
        // At or under the total, or on two sites.
        for kept in ["0", "2.5", "3", "3.5", "4", "4.6"] {
            assert!(!n.is_extra(kept), "{kept}");
        }
        assert!(!of(&all, None).is_extra("4.5"), "a title still coming out has no end");
    }

    #[test]
    fn a_site_on_its_own_loses_nothing() {
        let alone = rows(&[("a", &["1", "2", "3", "4"])]);
        assert!(!of(&alone, Some(2)).is_extra("3"));
        // The others stop short of the end: no telling who is wrong.
        let short = rows(&[("a", &["1", "2", "3"]), ("b", &["1"])]);
        assert!(!of(&short, Some(2)).is_extra("3"));
    }
}
