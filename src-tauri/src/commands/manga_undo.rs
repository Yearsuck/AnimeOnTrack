//! Undo of a mark that took several chapters at once (manga and light novels).

use super::reading_downloads::restore_downloads;
use super::*;
use crate::db::manga::MangaMarks;
use crate::db::novel_reading::NovelMarks;
use crate::db::reading_downloads::ReadingDownload;
use crate::lock_util::LockRecover;

pub(super) enum Before {
    Manga(MangaMarks),
    Novel(NovelMarks),
}

impl Before {
    fn manga_id(&self) -> i64 {
        match self {
            Before::Manga(m) => m.manga_id,
            Before::Novel(m) => m.manga_id,
        }
    }
}

struct Kept {
    id: u64,
    before: Before,
    /// As the mark left it.
    after: Before,
    /// Downloads the mark let go of.
    released: Vec<ReadingDownload>,
}

/// The last marks, as they were before each. Until the app closes.
static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
const UNDOS_KEPT: usize = 8;

pub(super) fn keep_for_undo(before: Before, after: Before, released: Vec<ReadingDownload>) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut kept = KEPT.lock_or_recover();
    kept.push(Kept { id, before, after, released });
    if kept.len() > UNDOS_KEPT {
        kept.remove(0);
    }
    id
}

/// Refused when the title was marked again since: that would be undone with it.
fn take_undo(id: u64) -> Option<Kept> {
    let mut kept = KEPT.lock_or_recover();
    let at = kept.iter().position(|k| k.id == id)?;
    let manga_id = kept[at].before.manga_id();
    let touched_since = kept[at + 1..].iter().any(|later| later.before.manga_id() == manga_id);
    (!touched_since).then(|| kept.remove(at))
}

/// Puts the marks back, unless something else touched them since (the novel counter's +1, say):
/// that would be undone with it.
fn undo_marks(db: &Db, before: &Before, after: &Before) -> anyhow::Result<bool> {
    let stands = match after {
        Before::Manga(marks) => db.manga_marks_stand(marks)?,
        Before::Novel(marks) => db.novel_marks_stand(marks)?,
    };
    if stands {
        match before {
            Before::Manga(marks) => db.restore_manga_marks(marks)?,
            Before::Novel(marks) => db.restore_novel_marks(marks)?,
        }
    }
    Ok(stands)
}

/// Undoes one `manga_set_read` or `novel_mark_read`, by the number it answered.
#[tauri::command]
pub async fn manga_undo_read(app: AppHandle, state: State<'_, AppState>, undo: u64) -> Result<(), String> {
    let Some(kept) = take_undo(undo) else {
        return Err("nothing to undo".into());
    };
    if !state.with_db(|db| Ok(undo_marks(db, &kept.before, &kept.after)?))? {
        return Err("nothing to undo".into());
    }
    restore_downloads(&app, kept.released)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::manga::NewManga;

    #[test]
    fn a_later_mark_of_the_same_title_takes_the_undo_away() {
        let db = Db::open(":memory:").unwrap();
        let title = |anilist_id| {
            db.upsert_manga(&NewManga {
                anilist_id,
                title: "A".into(),
                title_native: None,
                cover_url: None,
                country: None,
                status: None,
            })
            .unwrap()
        };
        let (a, b) = (title(1), title(2));
        let marks = |id| Before::Manga(db.manga_marks(id).unwrap());
        let keep = |id| keep_for_undo(marks(id), marks(id), Vec::new());
        let first = keep(a);
        let other = keep(b);
        let second = keep(a);
        assert!(take_undo(first).is_none());
        assert!(take_undo(other).is_some());
        assert!(take_undo(second).is_some());
        assert!(take_undo(second).is_none());
    }

    #[test]
    fn a_change_made_since_the_mark_refuses_the_undo() {
        let db = Db::open(":memory:").unwrap();
        let title = |anilist_id| {
            let id = db
                .upsert_manga(&NewManga {
                    anilist_id,
                    title: "A".into(),
                    title_native: None,
                    cover_url: None,
                    country: None,
                    status: None,
                })
                .unwrap();
            db.set_manga_details(id, &[], Some("NOVEL")).unwrap();
            id
        };
        let (a, b) = (title(1), title(2));
        let novel = |id| Before::Novel(db.novel_marks(id).unwrap());
        let mark = || {
            let before = novel(a);
            db.set_novel_read(a, 3).unwrap();
            (before, novel(a))
        };

        let (before, after) = mark();
        db.set_novel_read(b, 1).unwrap();
        assert!(undo_marks(&db, &before, &after).unwrap(), "another novel's log");

        let (before, after) = mark();
        db.set_novel_read(a, 4).unwrap();
        assert!(!undo_marks(&db, &before, &after).unwrap(), "+1 since");
        assert_eq!(db.novel_progress(a).unwrap().unwrap().read, 4);

        db.set_novel_read(a, 0).unwrap();
        let (before, after) = mark();
        db.set_novel_unit(a, Some("chapter")).unwrap();
        assert!(!undo_marks(&db, &before, &after).unwrap(), "unit changed since");

        let manga = |id| Before::Manga(db.manga_marks(id).unwrap());
        let before = manga(b);
        db.set_manga_read_cascade(b, "1", true).unwrap();
        let after = manga(b);
        db.set_manga_last_page(b, "2", 5).unwrap();
        assert!(undo_marks(&db, &before, &after).unwrap(), "a page saved on another chapter");
        let before = manga(b);
        db.set_manga_read_cascade(b, "1", true).unwrap();
        let after = manga(b);
        db.set_manga_read_cascade(b, "2", true).unwrap();
        assert!(!undo_marks(&db, &before, &after).unwrap(), "marked since");
    }
}
