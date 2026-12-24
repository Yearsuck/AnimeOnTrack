// What the tests start from: four made-up shows and the videos of the downloaded episodes.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

/** Seconds of every video; the opening and the credits of the first episode. */
export const LENGTH = 400;
export const OPENING = [60, 150];
export const CREDITS = 350;

export const ALPHA = [101, 102, 103, 104];
export const BETA = [201, 202];
export const GAMMA = [301];
/** Its first episode is a `.ts`, what a download in pieces leaves. */
export const DELTA = [501, 502];

export function makeVideo(file) {
  execFileSync('ffmpeg', ['-loglevel', 'error', '-y',
    '-f', 'lavfi', '-i', `testsrc2=size=320x180:rate=8:duration=${LENGTH}`,
    '-f', 'lavfi', '-i', `sine=frequency=330:duration=${LENGTH}`,
    '-c:v', 'libx264', '-preset', 'ultrafast', '-g', '16', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '48k', file]);
  execFileSync('ffmpeg', ['-loglevel', 'error', '-y', '-i', file, '-c', 'copy', '-f', 'mpegts', file.replace(/mp4$/, 'ts')]);
}

/** Fills the database the app has just created. */
export function fill(app, video) {
  const db = new DatabaseSync(app.database);
  const now = Math.floor(Date.now() / 1000);
  const add = (table, row) =>
    db.prepare(`INSERT OR REPLACE INTO ${table} (${Object.keys(row)}) VALUES (${Object.keys(row).map(() => '?')})`).run(...Object.values(row));
  add('sources', { id: 1, name: 'TioAnime', base_url: 'https://tioanime.com', site_id: 'tioanime' });
  add('sources', { id: 2, name: 'JKanime', base_url: 'https://jkanime.net', site_id: 'jkanime' });
  add('settings', { key: 'active_site_id', value: 'tioanime' });

  const show = (id, source, slug, title, anilist) => add('series', {
    id, source_id: source, slug, title, url: `https://e2e.invalid/${slug}`, is_airing: 1, followed: 1, anilist_id: anilist,
  });
  const catalog = (id, title) => add('anilist_catalog', {
    id, title, url: `https://anilist.co/anime/${id}`, sort_order: id, format: 'TV', episodes: 12, status: 'RELEASING', duration: 24,
  });
  catalog(1001, 'Alpha of the Catalogue');
  catalog(1002, 'Beta of the Catalogue');
  catalog(1003, 'Gamma of the Catalogue');
  catalog(1004, 'Delta of the Catalogue');
  show(1, 1, 'alpha', 'Alpha as the site says', 1001);
  show(2, 1, 'beta', 'Beta as the site says', 1002);
  show(3, 2, 'gamma', 'Gamma as the site says', 1003);
  show(5, 1, 'delta', 'Delta as the site says', 1004);
  // Alpha is on the other site too: one show, not two.
  show(4, 2, 'alpha-jk', 'Alpha elsewhere', 1001);

  const episode = (id, series, site, slug, number, file) => add('episodes', {
    id, series_id: series, number: String(number), url: `${site}/ver/${slug}-${number}`,
    download_path: file ?? null, download_status: file ? 'downloaded' : null,
  });
  const file = (series, id, bytes, kind = 'mp4') => {
    const dir = join(app.data, 'downloads', String(series));
    mkdirSync(dir, { recursive: true });
    const path = join(dir, `${id}.${kind}`);
    if (bytes) writeFileSync(path, bytes);
    else copyFileSync(video.replace(/mp4$/, kind), path);
    return path;
  };
  const tio = 'https://tioanime.com';
  ALPHA.forEach((id, i) => episode(id, 1, tio, 'alpha', i + 1, i < 3 ? file(1, id) : null));
  episode(BETA[0], 2, tio, 'beta', 1, file(2, BETA[0], Buffer.alloc(200_000, 7)));
  episode(BETA[1], 2, tio, 'beta', 2);
  episode(GAMMA[0], 3, 'https://jkanime.net', 'gamma', 1);
  episode(DELTA[0], 5, tio, 'delta', 1, file(5, DELTA[0], null, 'ts'));
  episode(DELTA[1], 5, tio, 'delta', 2, file(5, DELTA[1]));
  [401, 402].forEach((id, i) => episode(id, 4, 'https://jkanime.net', 'alpha', i + 1));

  // What AniSkip would say, as if it had been asked today.
  const known = (key, value) => add('web_cache', { key, json: JSON.stringify(value), fetched_at: now });
  known('mal:1001', 5001);
  const times = [
    { kind: 'op', start: OPENING[0], end: OPENING[1], length: LENGTH, mixed: false },
    { kind: 'ed', start: CREDITS, end: LENGTH, length: LENGTH, mixed: false },
  ];
  known('skip:5001:1:0', times);
  known(`skip:5001:1:${LENGTH}`, times);
  db.close();
}
