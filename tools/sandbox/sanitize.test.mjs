// Run with: node --test "tools/sandbox/*.test.mjs"
import test from 'node:test';
import assert from 'node:assert/strict';
import { DatabaseSync } from 'node:sqlite';
import { forgetDownloads, stripCloudSettings } from './sanitize.mjs';

test('strips only the Google Drive / backup / sync settings', () => {
  const db = new DatabaseSync(':memory:');
  db.exec('CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT)');
  const insert = db.prepare('INSERT INTO settings VALUES (?, ?)');
  const doomed = ['google_client_id', 'google_client_secret', 'google_refresh_token', 'gdrive_file_id', 'backup_signature', 'backup_last_at', 'sync_device_id', 'sync_folder_path'];
  // Look-alikes that must survive: `_` is a LIKE wildcard, and a prefix match must not be a substring match.
  const kept = ['active_site_id', 'banned_genres', 'mirror_urls:animeytx', 'googleish', 'gdrivefoo', 'my_backup_note', 'catalog_sync_state', 'syncish'];
  for (const k of [...doomed, ...kept]) insert.run(k, 'v');

  assert.equal(stripCloudSettings(db), doomed.length);
  const left = db.prepare('SELECT key FROM settings ORDER BY key').all().map((r) => r.key).sort();
  assert.deepEqual(left, [...kept].sort());
  db.close();
});

test('is a no-op on a DB without cloud settings', () => {
  const db = new DatabaseSync(':memory:');
  db.exec('CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT)');
  db.prepare('INSERT INTO settings VALUES (?, ?)').run('active_site_id', 'tioanime');
  assert.equal(stripCloudSettings(db), 0);
  db.close();
});

test('forgets the downloaded files and keeps the episodes', () => {
  const db = new DatabaseSync(':memory:');
  db.exec('CREATE TABLE episodes (id INTEGER, seen INTEGER, download_path TEXT, download_status TEXT)');
  db.exec("INSERT INTO episodes VALUES (1, 1, 'C:/real/a.mp4', 'done'), (2, 0, NULL, 'failed'), (3, 1, NULL, NULL)");
  assert.equal(forgetDownloads(db), 2);
  const rows = db.prepare('SELECT seen, download_path p, download_status s FROM episodes ORDER BY id').all();
  assert.deepEqual(rows.map((r) => [r.seen, r.p, r.s]), [[1, null, null], [0, null, null], [1, null, null]]);
  db.close();
});
