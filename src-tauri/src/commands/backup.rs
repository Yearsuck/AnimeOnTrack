use super::*;
use crate::backup;
use tauri_plugin_opener::OpenerExt;

/// Whether Drive is actually usable right now: the stored refresh token must
/// be present **and** decrypt to something non-empty.
///
/// This used to be a bare `is_some()` on the raw setting while `backup_now` and
/// `restore_latest` checked the decrypted value — so after restoring a snapshot
/// taken on another machine or Windows account, where the DPAPI blob no longer
/// decrypts, Settings showed a permanently "connected" Drive whose every backup
/// failed with "Not connected to Google Drive" and no way to reach the
/// reconnect flow. See `backup::connected_refresh_token`.
pub(crate) fn connected_token(db: &crate::db::Db) -> Option<String> {
    backup::connected_refresh_token(db.get_setting("gdrive_refresh_token").ok().flatten())
}

/// Drop a refresh token Google has told us is dead (see
/// `oauth::is_grant_rejected`), so `backup_status` reports `connected: false`
/// and Settings offers "Conectar" instead of retrying a grant that can never
/// succeed again. Only ever called for `invalid_grant` — a network blip or a
/// Drive outage must not cost the user their connection.
///
/// `gdrive_file_id` is deliberately left alone: reconnecting the same account
/// updates that backup instead of creating a second one. For another account,
/// `live_file_id` finds out it is not there.
fn forget_rejected_grant(state: &AppState) {
    let _ = state.with_db(|db| {
        db.delete_setting("gdrive_refresh_token").ok();
        Ok(())
    });
}

/// The remembered file while Drive still has it. Deleted there, or of another account, the id is
/// forgotten so the backup is looked up by name again instead of failing for ever.
pub(crate) async fn live_file_id(state: &AppState, token: &str, known: Option<String>) -> Result<Option<String>, String> {
    let Some(id) = known else { return Ok(None) };
    match backup::drive::get_metadata(token, &id).await {
        Err(e) if backup::drive::is_file_gone(&e) => {
            state.with_db(|db| Ok(backup::drive::forget_gone_file(db, &id)?))?;
            Ok(None)
        }
        _ => Ok(Some(id)),
    }
}

/// `backup::access_token`, plus the cleanup that turns a permanently-dead
/// grant into an honest "not connected" instead of an error the user sees
/// again on every future backup.
pub(crate) async fn access_token_or_disconnect(
    state: &AppState,
    client: &(String, String),
    refresh: &str,
) -> Result<String, String> {
    match backup::access_token(client, refresh).await {
        Ok(token) => Ok(token),
        Err(e) => {
            if backup::oauth::is_grant_rejected(&e) {
                forget_rejected_grant(state);
            }
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn backup_status(state: State<'_, AppState>) -> Result<BackupStatus, String> {
    state.with_db(|db| {
        let refresh = connected_token(db);
        let last_at = db.get_setting("backup_last_at_iso").ok().flatten();
        let size = db
            .get_setting("backup_size_bytes")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok());
        let last_error = db.get_setting("backup_last_error").ok().flatten();
        Ok(BackupStatus {
            configured: backup::configured_client(db).is_some(),
            connected: refresh.is_some(),
            last_at,
            size_bytes: size,
            last_error,
        })
    })
    .map_err(String::from)
}

/// Store (or clear) the Google OAuth client the backup authenticates with, so
/// a user can set Drive up without rebuilding the app. Passing an empty string
/// for either field clears it, falling back to whatever the build was compiled
/// with.
///
/// Changing the client invalidates any existing connection: a refresh token is
/// issued to one specific client id and is meaningless to another, so the
/// stored token and file id are dropped and the user reconnects. Doing that
/// here beats leaving a token behind that fails confusingly on the next
/// backup.
#[tauri::command]
pub async fn set_google_credentials(
    state: State<'_, AppState>,
    client_id: String,
    client_secret: String,
) -> Result<BackupStatus, String> {
    state.with_db(|db| {
        let previous = backup::configured_client(db);
        db.set_setting("google_client_id", client_id.trim())?;
        db.set_setting("google_client_secret", &backup::secure_store::protect(client_secret.trim()))?;
        if backup::configured_client(db) != previous {
            forget_connection(db)?;
        }
        Ok(())
    })?;
    backup_status(state).await
}

#[tauri::command]
pub async fn connect_drive(app: AppHandle, state: State<'_, AppState>) -> Result<BackupStatus, String> {
    let (cid, secret) = state.with_db(|db| {
        backup::configured_client(db)
            .ok_or_else(|| crate::error::AppError::Other("Google credentials not configured".to_string()))
    })?;
    let pkce = backup::oauth::pkce_pair();
    let app_for_open = app.clone();
    let (code, redirect_uri) = backup::oauth::run_loopback_and_get_code(&cid, &pkce.challenge, |url| {
        let _ = app_for_open.opener().open_url(url, None::<&str>);
    })
    .await?;
    let tokens = backup::oauth::exchange_code(&cid, &secret, &code, &pkce.verifier, &redirect_uri).await?;
    let refresh = tokens.refresh_token.ok_or("Google did not return a refresh token")?;
    state.with_db(|db| {
        db.set_setting("gdrive_refresh_token", &backup::secure_store::protect(&refresh))?;
        Ok(())
    })?;
    backup_status(state).await
}

fn forget_connection(db: &crate::db::Db) -> anyhow::Result<()> {
    // Connecting the same account again goes on with this backup without asking.
    if let Some(id) = db.get_setting("gdrive_file_id")? {
        db.set_setting("gdrive_last_file_id", &id)?;
    }
    db.delete_setting("gdrive_refresh_token")?;
    db.delete_setting("gdrive_file_id")
}

#[tauri::command]
pub async fn disconnect_drive(state: State<'_, AppState>) -> Result<BackupStatus, String> {
    state.with_db(|db| {
        Ok(forget_connection(db)?)
    })?;
    backup_status(state).await
}

/// Claim `backup_running` for a backup the user asked for, waiting for the one already uploading:
/// two first backups at once would each create a file in Drive.
async fn claim_backup(running: &std::sync::atomic::AtomicBool) -> Result<crate::commands::follow::RunningGuard<'_>, String> {
    // An upload gives up after `drive::TRANSFER_TIMEOUT` (10 min), so this outlasts one.
    for _ in 0..9000 {
        if !running.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Ok(crate::commands::follow::RunningGuard(running));
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    Err("A backup is already running".to_string())
}

#[tauri::command]
pub async fn backup_now(app: AppHandle, state: State<'_, AppState>) -> Result<BackupStatus, String> {
    {
        let _alone = claim_backup(&state.backup_running).await?;
        upload_backup(&app, &state, true).await?;
    }
    backup_status(state).await
}

/// What the screen turns into "there is a backup from another computer". Kept in `backup_last_error`.
const NOT_OURS: &str = "backup:not-ours";

/// The file in Drive to write over, or `None` to create it. One this install has neither written
/// nor restored may be the only copy of a library that is not here: only the user (`asked`) may
/// replace it.
fn file_to_replace(known: Option<String>, last: Option<String>, found: Option<String>, asked: bool) -> Result<Option<String>, String> {
    match (known, found) {
        (Some(id), _) => Ok(Some(id)),
        (None, Some(id)) if !asked && last.as_ref() != Some(&id) => Err(NOT_OURS.to_string()),
        (None, found) => Ok(found),
    }
}

async fn upload_backup(app: &AppHandle, state: &AppState, asked: bool) -> Result<(), String> {
    let dir = backup_dir(app)?;
    let (client, refresh, sig) = state.with_db(|db| {
        let client = backup::configured_client(db)
            .ok_or_else(|| crate::error::AppError::Other("Google credentials not configured".to_string()))?;
        let refresh = connected_token(db)
            .ok_or_else(|| crate::error::AppError::Other("Not connected to Google Drive".to_string()))?;
        let sig = backup::signature_string(db.signature_counts()?);
        Ok((client, refresh, sig))
    })?;
    let token = access_token_or_disconnect(state, &client, &refresh).await?;
    let (known, last) = state.with_db(|db| Ok((db.get_setting("gdrive_file_id")?, db.get_setting("gdrive_last_file_id")?)))?;
    let known = live_file_id(state, &token, known).await?;
    // Same reason as `restore_latest`: without the by-name lookup, backing up
    // from a second machine (or after a restore, which replaces the settings
    // table with the snapshot's) would upload a *second* file into
    // appDataFolder and the two machines would silently stop converging.
    // A failed lookup stops here, or it would create that second file too.
    let found = if known.is_none() { backup::drive::find_backup_file(&token).await? } else { None };
    let existing = file_to_replace(known, last, found, asked)?;
    let bytes = backup::snapshot_bytes(&state.db, &dir)?;
    let file_id = match existing {
        Some(id) => {
            backup::drive::update_backup(&token, &id, bytes).await?;
            id
        }
        None => backup::drive::create_backup(&token, bytes).await?,
    };
    let meta = backup::drive::get_metadata(&token, &file_id).await.ok();
    state.with_db(|db| {
        db.set_setting("gdrive_file_id", &file_id)?;
        db.set_setting("backup_last_at_unix", &backup_now_unix().to_string())?;
        db.set_setting("backup_last_at_iso", &backup_now_iso())?;
        db.set_setting("backup_signature", &sig)?;
        if let Some(m) = meta.as_ref().and_then(|m| m.size.clone()) {
            db.set_setting("backup_size_bytes", &m).ok();
        }
        // A successful backup clears any previously-recorded failure — the
        // Settings warning banner is about the *current* state, not history.
        db.delete_setting("backup_last_error").ok();
        Ok(())
    })?;
    Ok(())
}

fn backup_now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// Cheap display timestamp; not meant to be parsed back, only shown in the UI.
fn backup_now_iso() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Throttled auto-backup: no-op unless credentials are configured, Drive is
/// connected, AND it's been >=24h since the last backup with a changed
/// signature (`backup::is_auto_backup_due`). Called from the startup spawn in
/// `lib.rs` and opportunistically at the end of `refresh()`. Errors are
/// swallowed by callers — this must never surface to or block the user.
///
/// One at a time, via the same `AtomicBool` + `RunningGuard` pattern as
/// `catalog_sync_running`/`library_import_running`. Both trigger points can be
/// in flight at once (startup spawn, then `refresh()` finishing), and before
/// the *first* backup has ever run neither has a `gdrive_file_id` — so both
/// would call `find_backup_file` (finding nothing), both would call
/// `create_backup`, and Drive would end up with two backup files that never
/// converge again. Skipping the second run costs nothing: the work it wanted
/// done is already happening.
#[tauri::command]
pub async fn auto_backup_if_due(app: AppHandle) -> Result<(), String> {
    use std::sync::atomic::Ordering;

    // The upload is the whole database; the manual button stays available.
    if !crate::metered_data::should_run_background_heavy_work(&app) {
        return Ok(());
    }

    let state = app.state::<AppState>();
    if state.backup_running.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    // Released however this function exits, including every `?` below —
    // otherwise one failure wedges the flag on and no backup ever runs again
    // for the rest of the session.
    let _clear = crate::commands::follow::RunningGuard(&state.backup_running);

    let (last_at, last_sig, cur_sig, connected) = state.with_db(|db| {
        let connected =
            backup::configured_client(db).is_some() && connected_token(db).is_some();
        let last_at = db
            .get_setting("backup_last_at_unix")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok());
        let last_sig = db.get_setting("backup_signature").ok().flatten().unwrap_or_default();
        let cur_sig = backup::signature_string(db.signature_counts()?);
        Ok((last_at, last_sig, cur_sig, connected))
    })?;
    if !connected {
        return Ok(());
    }
    if !backup::is_auto_backup_due(last_at, backup_now_unix(), &last_sig, &cur_sig) {
        return Ok(());
    }
    // Reuse the manual path. A failure here must never propagate to the
    // caller (this runs fire-and-forget after `refresh()`/at startup — see
    // `spawn`/`spawn_episode_backfill`'s doc comments for why those never
    // block their trigger on background work) — but it also must not just
    // vanish: record it so `backup_status`/Settings can tell the user
    // backups have stopped working instead of silently doing nothing on
    // every future cycle (expired OAuth grant, quota, a Drive API change).
    if let Err(e) = upload_backup(&app, &state, false).await {
        let _ = state.with_db(|db| {
            db.set_setting("backup_last_error", &e).ok();
            Ok(())
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{file_to_replace, NOT_OURS};

    #[test]
    fn an_automatic_backup_never_replaces_the_one_of_another_computer() {
        let id = |s: &str| Some(s.to_string());
        // A new install, just connected to the account that holds the only copy of the library.
        assert_eq!(file_to_replace(None, None, id("old"), false), Err(NOT_OURS.to_string()));
        assert_eq!(file_to_replace(None, id("mine"), id("old"), false), Err(NOT_OURS.to_string()));
        assert_eq!(file_to_replace(None, None, id("old"), true), Ok(id("old")), "the button does what it says");
        assert_eq!(file_to_replace(None, id("old"), id("old"), false), Ok(id("old")), "connected again");
        assert_eq!(file_to_replace(id("mine"), None, None, false), Ok(id("mine")));
        assert_eq!(file_to_replace(None, None, None, false), Ok(None), "the first backup of all");
    }

    use crate::commands::follow::RunningGuard;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_backup_asked_for_waits_for_the_one_that_is_running() {
        tauri::async_runtime::block_on(async {
            let running = AtomicBool::new(true);
            let wait = std::time::Duration::from_millis(300);
            assert!(tokio::time::timeout(wait, super::claim_backup(&running)).await.is_err(), "ran beside it");
            running.store(false, Ordering::SeqCst);
            let claimed = super::claim_backup(&running).await.unwrap();
            assert!(running.load(Ordering::SeqCst), "the automatic one must see it taken");
            drop(claimed);
            assert!(!running.load(Ordering::SeqCst));
        });
    }

    /// The concurrency guard `auto_backup_if_due` now claims at its top.
    ///
    /// A full end-to-end test of two overlapping `auto_backup_if_due` calls
    /// isn't reachable from a unit test: the function takes an `AppHandle` and
    /// resolves the managed `AppState` from it, so it needs a running Tauri
    /// app, and its body then talks to Google's OAuth and Drive endpoints.
    /// What *is* testable — and what the fix actually consists of — is the
    /// claim/release protocol itself: the second entrant must be turned away
    /// while the first holds the flag, and the flag must come back on scope
    /// exit so the next trigger isn't wedged out forever.
    #[test]
    fn backup_guard_turns_away_a_second_entrant_and_releases_on_scope_exit() {
        let running = AtomicBool::new(false);

        // First entrant claims the flag.
        assert!(!running.swap(true, Ordering::SeqCst), "first call must get through");
        {
            let _clear = RunningGuard(&running);
            // Second (and third) entrant, before the first has finished: both
            // see the flag set and bail. This is the pair of calls that used
            // to each create their own file in Drive.
            assert!(running.swap(true, Ordering::SeqCst), "overlapping call must be turned away");
            assert!(running.swap(true, Ordering::SeqCst), "still turned away");
        }
        // Guard dropped — the next trigger runs normally.
        assert!(!running.load(Ordering::SeqCst), "the guard must release the flag");
        assert!(!running.swap(true, Ordering::SeqCst), "a later call must get through");
    }

    /// The flag must be released even when the guarded body bails out early,
    /// which `auto_backup_if_due` does on every `?` and on "not connected" /
    /// "not due". Without RAII, one such exit wedges backups off for the whole
    /// session.
    #[test]
    fn backup_guard_releases_on_an_early_return() {
        let running = AtomicBool::new(false);
        fn body(running: &AtomicBool) -> Result<(), &'static str> {
            if running.swap(true, Ordering::SeqCst) {
                return Ok(());
            }
            let _clear = RunningGuard(running);
            Err("not connected")?;
            Ok(())
        }
        assert!(body(&running).is_err());
        assert!(!running.load(Ordering::SeqCst), "early return must still release the flag");
    }
}
