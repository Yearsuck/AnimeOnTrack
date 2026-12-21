use super::*;
use crate::db::ImportReport;
use crate::library_export::{parse_json, render, ExportCounts, ExportFormat};
use chrono::Local;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct LibraryExportResult {
    /// The file actually written (the UI shows it as is).
    pub path: String,
    pub counts: ExportCounts,
}

fn write_into(dir: &Path, file: &str, text: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(file);
    if let Err(e) = std::fs::write(&path, text) {
        // A write that failed halfway must not leave a truncated export behind.
        let _ = std::fs::remove_file(&path);
        return Err(format!("cannot write export: {e}"));
    }
    Ok(path)
}

/// Write the whole library (every site, never the active one only) as `json` or `csv`
/// into the user's Downloads folder; where that is missing or not writable (Android can
/// report a path the app cannot use) retry in `<app_data>/exports`. Returns the real path.
/// Read-only on the DB; the lock is held only to read the rows.
#[tauri::command]
pub async fn export_library(
    app: AppHandle,
    state: State<'_, AppState>,
    format: String,
) -> Result<LibraryExportResult, String> {
    let format = ExportFormat::parse(&format).ok_or_else(|| format!("unknown export format: {format}"))?;
    let raw = state.with_db(|db| Ok(db.export_raw()?))?;
    let lib = raw.build();
    let now = Local::now();
    let (text, counts) = render(&lib, format, &now.to_rfc3339())?;

    let file = format!("{}.{}", now.format("animeontrack-library-%Y%m%d-%H%M%S"), format.extension());
    let downloads = app.path().download_dir().ok();
    let fallback = app.path().app_data_dir().map_err(|e| e.to_string())?.join("exports");
    let path = tauri::async_runtime::spawn_blocking(move || -> Result<PathBuf, String> {
        if let Some(dir) = downloads {
            if let Ok(p) = write_into(&dir, &file, &text) {
                return Ok(p);
            }
        }
        write_into(&fallback, &file, &text)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(LibraryExportResult { path: path.to_string_lossy().into_owned(), counts })
}

/// Merge a JSON file written by `export_library` (possibly on another computer) into this
/// library. It only adds: nothing is unfollowed, unmarked or overwritten. Followed shows
/// the active site does not have yet are linked in the background, which is also when
/// their episode progress lands.
#[tauri::command]
pub async fn import_library(
    app: AppHandle,
    state: State<'_, AppState>,
    content: String,
) -> Result<ImportReport, String> {
    let lib = parse_json(&content)?;
    let source_id = get_source_id(&state)?;
    let report = state.with_db(|db| Ok(db.import_library(source_id, &lib)?))?;
    crate::commands::follow::spawn_library_import(app);
    Ok(report)
}
