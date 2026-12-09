//! Strict title matching for sources that do not know AniList ids.
//!
//! MangaDex is matched by its `links.al` field. Other sites only have titles, so a
//! candidate is accepted only when its normalised title equals a normalised AniList
//! title or synonym. Similarity scores are deliberately not used: a wrong series would
//! put another manga's chapters under the user's progress.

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
/// An empty normalised title never matches.
pub fn find_exact<S: AsRef<str>>(wanted: &[String], candidates: &[S]) -> Option<usize> {
    let wanted: Vec<String> = wanted.iter().map(|t| normalize(t)).filter(|t| !t.is_empty()).collect();
    candidates.iter().position(|c| {
        let c = normalize(c.as_ref());
        !c.is_empty() && wanted.contains(&c)
    })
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
}
