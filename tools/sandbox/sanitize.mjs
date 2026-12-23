// Settings that make the app talk to YOUR Google Drive: the OAuth client id/secret and tokens
// (`google_*`), the remembered backup file id (`gdrive_*`), the backup bookkeeping such as the
// "changed since last backup" signature (`backup_*`), and device-sync transport settings
// (`sync_*`). On startup the app runs an opportunistic cloud backup and sync, so a sandbox copy
// that kept them could upload sandbox data over the real cloud backup/sync file, or restore from
// it. The sandbox DB must never carry them.
//
// `_` is a LIKE wildcard, so it is escaped; `ESCAPE '\'` makes the prefixes exact.
export const CLOUD_SETTING_PATTERNS = ['google\\_%', 'gdrive\\_%', 'backup\\_%', 'sync\\_%'];

/** Delete every cloud-backup setting from an open `node:sqlite` DatabaseSync. Returns how many. */
export function stripCloudSettings(db) {
  const del = db.prepare("DELETE FROM settings WHERE key LIKE ? ESCAPE '\\'");
  let removed = 0;
  for (const pattern of CLOUD_SETTING_PATTERNS) removed += Number(del.run(pattern).changes);
  return removed;
}

/** Forget downloaded files: the paths point into the REAL downloads folder. Returns how many. */
export function forgetDownloads(db) {
  return Number(db.prepare('UPDATE episodes SET download_path=NULL, download_status=NULL WHERE download_path IS NOT NULL OR download_status IS NOT NULL').run().changes);
}
