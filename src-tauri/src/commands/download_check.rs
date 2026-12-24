//! Looks at the files behind what is stored as downloaded: one that is not there, or that is not the
//! episode, stops counting, so that it can be asked for again.

use super::*;
use crate::download_safety::{far_too_short, is_decoy, is_safe_file_in_dir, mp4_seconds, remove_empty_dir_in_dir};
use std::path::Path;
use std::time::Duration;

/// The first screens listen to the queue by then.
const AFTER_STARTING: Duration = Duration::from_secs(5);

/// An episode stored as downloaded: its id, its file and the minutes AniList gives it.
type Stored = (i64, String, Option<i64>);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Wrong {
    /// Moved, renamed or deleted by hand.
    Missing,
    /// What a server shows in place of a deleted video. It is worth nothing: the file goes too.
    Decoy,
    /// Far too short to be the episode, which is no certainty: the file stays.
    TooShort,
}

/// What is wrong with the stored downloads. Nothing is said of a file that cannot be looked for: the
/// folder may be on a disk that is not connected, or empty because the disk is not mounted.
fn wrong_downloads(downloads: &Path, stored: &[Stored]) -> Vec<(i64, String, Wrong)> {
    if !downloads.is_dir() {
        return Vec::new();
    }
    let ours = || stored.iter().filter(|(_, path, _)| Path::new(path).starts_with(downloads));
    let there = |path: &str| Path::new(path).try_exists();
    let any_there = ours().any(|(_, path, _)| there(path).unwrap_or(false));
    ours()
        .filter_map(|(id, path, minutes)| {
            let file = Path::new(path);
            let wrong = match there(path) {
                Ok(false) => (any_there || file.parent().is_some_and(Path::is_dir)).then_some(Wrong::Missing),
                Ok(true) => mp4_seconds(file).and_then(|seconds| match far_too_short(seconds, *minutes) {
                    true if is_decoy(seconds) => Some(Wrong::Decoy),
                    true => Some(Wrong::TooShort),
                    false => None,
                }),
                Err(_) => None,
            };
            Some((*id, path.clone(), wrong?))
        })
        .collect()
}

/// Files are read without holding the database.
fn check(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let downloads = app.path().app_data_dir().map_err(|e| e.to_string())?.join("downloads");
    let stored = state.with_db(|db| Ok(db.stored_downloads()?))?;
    let mut wrong = wrong_downloads(&downloads, &stored);
    if wrong.is_empty() {
        return Ok(());
    }
    state.with_db(|db| {
        // One that changed in the meantime is left alone.
        wrong.retain(|(id, path, _)| db.forget_download(*id, path).unwrap_or(false));
        Ok(())
    })?;
    for (id, path, why) in wrong {
        crate::file_log::info(&format!("download of episode {id} no longer counts: {why:?}"));
        let file = Path::new(&path);
        if why == Wrong::Decoy && is_safe_file_in_dir(&downloads, file) && std::fs::remove_file(file).is_ok() {
            if let Some(parent) = file.parent() {
                remove_empty_dir_in_dir(&downloads, parent);
            }
        }
        super::download::announce_gone(app, id);
    }
    Ok(())
}

/// Checks in the background, after `delay`.
fn spawn_check(app: &AppHandle, delay: Duration) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        if let Err(e) = check(&app) {
            crate::file_log::warn(&format!("downloads not checked: {e}"));
        }
    });
}

pub fn check_downloads_after_starting(app: &AppHandle) {
    spawn_check(app, AFTER_STARTING);
}

/// A file was not there when it was going to be played.
pub(super) fn check_downloads(app: &AppHandle) {
    spawn_check(app, Duration::ZERO);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(seconds_x1000: u32) -> Vec<u8> {
        let boxed = |kind: &[u8; 4], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat();
        let mvhd = [&[0; 12][..], &1000u32.to_be_bytes(), &seconds_x1000.to_be_bytes(), &[0; 80]].concat();
        boxed(b"moov", &boxed(b"mvhd", &mvhd))
    }

    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("aot-check-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }
        fn stored(&self, id: i64, file: &str, content: Option<Vec<u8>>, minutes: Option<i64>) -> Stored {
            let path = self.0.join(file);
            if let Some(content) = content {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, content).unwrap();
            }
            (id, path.to_string_lossy().into_owned(), minutes)
        }
        fn wrong(&self, stored: &[Stored]) -> Vec<(i64, Wrong)> {
            wrong_downloads(&self.0, stored).into_iter().map(|(id, _, wrong)| (id, wrong)).collect()
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_is_not_the_episode_stops_counting() {
        let d = Dir::new("content");
        let stored = [
            d.stored(1, "1/1.mp4", Some(video(281_899)), Some(24)),
            d.stored(2, "1/2.mp4", Some(video(281_890)), Some(24)),
            d.stored(3, "1/3.mp4", Some(video(1_420_000)), Some(24)),
            d.stored(4, "1/4.mp4", Some(video(281_898)), None),
            d.stored(5, "1/5.mp4", Some(video(281_898)), Some(5)),
            d.stored(6, "1/6.ts", Some(vec![0x47; 400]), Some(24)),
            d.stored(7, "1/7.mp4", None, Some(24)),
            d.stored(8, "gone/8.mp4", None, Some(24)),
        ];
        assert_eq!(
            d.wrong(&stored),
            [(1, Wrong::Decoy), (2, Wrong::TooShort), (7, Wrong::Missing), (8, Wrong::Missing)],
        );
    }

    #[test]
    fn nothing_is_missing_when_the_disk_is_not_there() {
        let d = Dir::new("disk");
        let stored = [d.stored(1, "1/1.mp4", None, None), d.stored(2, "2/2.mp4", None, None)];
        assert!(d.wrong(&stored).is_empty(), "an empty folder: the disk may not be mounted");
        std::fs::create_dir(d.0.join("1")).unwrap();
        assert_eq!(d.wrong(&stored), [(1, Wrong::Missing)], "its own folder is there and it is not");
        std::fs::remove_dir_all(&d.0).unwrap();
        assert!(d.wrong(&stored).is_empty(), "no downloads folder");
    }

    #[test]
    fn a_file_outside_the_downloads_folder_is_left_alone() {
        let (d, other) = (Dir::new("in"), Dir::new("out"));
        assert!(d.wrong(&[d.stored(1, "1/1.mp4", Some(video(1_420_000)), None), other.stored(2, "2/2.mp4", None, None)]).is_empty());
    }
}
