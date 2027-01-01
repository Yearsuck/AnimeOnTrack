//! For the sites without a usable search: their whole list of titles, kept for a while.

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;

use super::aliases;
use super::source::{NovelQuery, SourceNovel, MAX_CANDIDATES};

const TTL: Duration = Duration::from_secs(12 * 60 * 60);

/// A value fetched at most once every [`TTL`]. A failed fetch is not kept.
pub struct Cached<T> {
    value: Mutex<Option<(Instant, Arc<T>)>>,
    /// Held while fetching: a second caller waits for the first one's answer.
    fetching: tokio::sync::Mutex<()>,
}

impl<T> Cached<T> {
    pub const fn new() -> Self {
        Self { value: Mutex::new(None), fetching: tokio::sync::Mutex::const_new(()) }
    }

    fn fresh(&self) -> Option<Arc<T>> {
        let value = self.value.lock().unwrap_or_else(|e| e.into_inner());
        value.as_ref().filter(|(at, _)| at.elapsed() < TTL).map(|(_, v)| v.clone())
    }

    pub async fn get<F: Future<Output = Result<T>>>(&self, fetch: impl FnOnce() -> F) -> Result<Arc<T>> {
        if let Some(value) = self.fresh() {
            return Ok(value);
        }
        let _one = self.fetching.lock().await;
        if let Some(value) = self.fresh() {
            return Ok(value);
        }
        let value = Arc::new(fetch().await?);
        *self.value.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), value.clone()));
        Ok(value)
    }
}

pub fn slug_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 180 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

impl NovelQuery {
    /// The entry of `list` for this novel: the one [`aliases`] names, else the best title match.
    pub fn pick_known(&self, source: &str, list: &[SourceNovel]) -> Option<SourceNovel> {
        let alias = aliases::slug_of(source, self.anilist_id);
        list.iter().find(|n| alias == Some(n.source_novel_id.as_str())).cloned().or_else(|| {
            // An entry known to be another novel is not taken for its title.
            self.pick(list).into_iter().find(|n| aliases::anilist_id_of(source, &n.source_novel_id).is_none())
        })
    }
}

/// The entries whose title, slug or original title holds every word of `query`.
pub fn search(source: &str, list: &[SourceNovel], query: &str) -> Vec<SourceNovel> {
    let fold = |s: &str| super::matching::words(s).join(" ");
    let wanted = super::matching::words(query);
    if wanted.is_empty() {
        return Vec::new();
    }
    list.iter()
        .filter(|n| {
            let original = aliases::original_of(source, &n.source_novel_id).unwrap_or_default();
            let names = fold(&format!("{} {} {original}", n.title, n.source_novel_id));
            wanted.iter().all(|w| names.contains(w.as_str()))
        })
        .take(MAX_CANDIDATES)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn novel(id: &str, title: &str) -> SourceNovel {
        SourceNovel { source_novel_id: id.into(), title: title.into() }
    }

    #[test]
    fn an_alias_goes_before_the_title_and_keeps_others_away() {
        let list = [novel("spy-classroom", "Spy Classroom"), novel("viviendo-con-mi-hermanastra", "Viviendo con mi hermanastra")];
        let pick = |id, title: &str| {
            NovelQuery::new(id, vec![title.into()]).pick_known("saitou", &list).map(|n| n.source_novel_id)
        };
        assert_eq!(pick(126268, "Gimai Seikatsu").as_deref(), Some("viviendo-con-mi-hermanastra"));
        assert_eq!(pick(115935, "Spy Kyoushitsu").as_deref(), Some("spy-classroom"));
        // Another novel with the same name does not take an entry that has an owner.
        assert_eq!(pick(1, "Spy Classroom"), None);
        // An alias the site no longer lists is not invented.
        assert_eq!(NovelQuery::new(126268, vec!["Gimai Seikatsu".into()]).pick_known("saitou", &list[..1]), None);
    }

    #[test]
    fn a_search_by_hand_finds_translated_and_original_titles_without_accents() {
        let list = [novel("viviendo-con-mi-hermanastra", "Viviendo con mi hermanastra"), novel("otra", "Años después")];
        let ids = |q: &str| search("saitou", &list, q).into_iter().map(|n| n.source_novel_id).collect::<Vec<_>>();
        assert_eq!(ids("Hermanastra viviendo"), ["viviendo-con-mi-hermanastra"]);
        assert_eq!(ids("gimai seikatsu"), ["viviendo-con-mi-hermanastra"]);
        assert_eq!(ids("anos despues"), ["otra"]);
        assert!(ids("  ").is_empty() && ids("nada").is_empty());
    }

    #[tokio::test]
    async fn a_value_is_fetched_once_and_a_failure_is_not_kept() {
        let cached: Cached<u8> = Cached::new();
        assert!(cached.get(|| async { anyhow::bail!("down") }).await.is_err());
        assert_eq!(*cached.get(|| async { Ok(1) }).await.unwrap(), 1);
        assert_eq!(*cached.get(|| async { Ok(2) }).await.unwrap(), 1);
    }
}
