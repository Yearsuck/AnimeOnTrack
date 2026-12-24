use crate::lock_util::LockRecover;
use super::*;

/// Followed series with episode counts, for the library view.
#[tauri::command]
pub async fn list_library(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    let src = get_source_id(&state)?;
    let now = chrono::Utc::now().timestamp();
    let json = state.with_db(|db| {
        state.read_memo.json("library", db, src, now, || Ok(db.list_library(src)?))
    })?;
    Ok(tauri::ipc::Response::new(json))
}

/// Pending queue grouped per series, ordered by episodes-remaining per series. `sort` is the
/// JS-side string `"remaining_asc"` | `"remaining_desc"`; anything else
/// (incl. `None`) defaults to ascending (fewest-left first).
#[tauri::command]
pub async fn list_pending(
    state: State<'_, AppState>,
    sort: Option<String>,
) -> Result<tauri::ipc::Response, String> {
    let (name, sort) = match sort.as_deref() {
        Some("remaining_desc") => ("pending_desc", crate::db::PendingSort::RemainingDesc),
        _ => ("pending_asc", crate::db::PendingSort::RemainingAsc),
    };
    let src = state.source_id.lock_or_recover().unwrap_or(0);
    let now = chrono::Utc::now().timestamp();
    let json = state.with_db(|db| {
        state.read_memo.json(name, db, src, now, || {
            let known: Vec<&str> = crate::adapter::all_sites().iter().map(|s| s.id).collect();
            let priority = db.get_site_priority(&known)?;
            let mut groups = group_pending(db.list_pending(src, sort, &priority)?);
            let ids: Vec<i64> = groups.iter().map(|g| g.series.id).collect();
            let minutes = db.episode_minutes(&ids)?;
            for g in &mut groups {
                g.episode_minutes = minutes.get(&g.series.id).copied().unwrap_or(24);
            }
            Ok(groups)
        })
    })?;
    Ok(tauri::ipc::Response::new(json))
}

#[derive(serde::Serialize)]
pub struct PendingGroup {
    pub series: Series,
    pub episodes: Vec<Episode>,
    /// Length of one episode, estimated from the format when AniList does not say.
    pub episode_minutes: i64,
}

/// Groups the flat queue by series id, so each series (and its cover) is sent once.
/// Groups keep first-appearance order and episodes keep the queue's order.
fn group_pending(rows: Vec<(Series, Episode)>) -> Vec<PendingGroup> {
    let mut groups: Vec<PendingGroup> = Vec::new();
    let mut index = std::collections::HashMap::new();
    for (series, episode) in rows {
        let i = *index.entry(series.id).or_insert_with(|| {
            groups.push(PendingGroup { series, episodes: Vec::new(), episode_minutes: 0 });
            groups.len() - 1
        });
        groups[i].episodes.push(episode);
    }
    groups
}

#[tauri::command]
pub async fn pending_count(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    let src = state.source_id.lock_or_recover().unwrap_or(0);
    let now = chrono::Utc::now().timestamp();
    let json = state.with_db(|db| {
        state.read_memo.json("pending_count", db, src, now, || {
            let known: Vec<&str> = crate::adapter::all_sites().iter().map(|s| s.id).collect();
            let priority = db.get_site_priority(&known)?;
            Ok(db.pending_count(src, &priority)?)
        })
    })?;
    Ok(tauri::ipc::Response::new(json))
}

/// Series with the given backlog status ('want' or 'discarded'), for the
/// swipe mode's "Listas" sub-view.
#[tauri::command]
pub async fn list_backlog(state: State<'_, AppState>, status: String) -> Result<Vec<Series>, String> {
    let src = get_source_id(&state)?;
    Ok(state.with_db(|db| Ok(db.list_backlog(src, &status)?))?)
}

/// Series marked "watched outside the app" (the catalog "Ya lo vi" swipe),
/// for the Listas view's "Ya vistas" sub-list — mirrors `list_backlog`.
#[tauri::command]
pub async fn list_watched_externally(state: State<'_, AppState>) -> Result<Vec<Series>, String> {
    let src = get_source_id(&state)?;
    Ok(state.with_db(|db| Ok(db.list_watched_externally(src)?))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(series_id: i64, episode_id: i64) -> (Series, Episode) {
        let series = Series {
            id: series_id, slug: String::new(), title: format!("Show {series_id}"), url: String::new(),
            cover_url: None, is_airing: true, followed: true, next_episode_at: None, site_episode_count: None, next_episode_estimated: false,
        };
        let episode = Episode {
            id: episode_id, series_id, number: episode_id.to_string(), title: None, url: String::new(),
            released_at: None, seen: false, download_path: None, download_status: None,
        };
        (series, episode)
    }

    #[test]
    fn group_pending_keeps_first_appearance_order_and_merges_split_series() {
        let groups = group_pending(vec![row(7, 1), row(7, 2), row(3, 3), row(7, 4)]);
        let got: Vec<(i64, Vec<i64>)> = groups
            .iter()
            .map(|g| (g.series.id, g.episodes.iter().map(|e| e.id).collect()))
            .collect();
        assert_eq!(got, vec![(7, vec![1, 2, 4]), (3, vec![3])]);
        assert!(group_pending(vec![]).is_empty());
    }

    #[test]
    fn an_episode_lasts_what_anilist_says_or_what_its_format_usually_does() {
        let db = crate::db::Db::open(":memory:").unwrap();
        let src = db.upsert_source("a", "https://a.example", "animeytx").unwrap();
        let add = |id: i64, format: &str, duration: Option<i64>| {
            let show = Series { slug: format!("s{id}"), url: format!("https://a.example/{id}"), ..row(id, 0).0 };
            let series = db.upsert_series(src, &show).unwrap();
            db.conn
                .execute(
                    "INSERT INTO anilist_catalog(id, title, url, format, duration, sort_order) VALUES (?1, 'x', 'https://a.example', ?2, ?3, 1)",
                    (id, format, duration),
                )
                .unwrap();
            db.conn.execute("UPDATE series SET anilist_id = ?1 WHERE id = ?2", [id, series]).unwrap();
            series
        };
        let ids = [add(1, "TV", Some(12)), add(2, "MOVIE", Some(0)), add(3, "TV", None)];
        let minutes = db.episode_minutes(&ids).unwrap();
        assert_eq!(ids.map(|id| minutes[&id]), [12, 100, 24]);
    }
}
