//! Manga statistics: the manga side of `stats.rs`, computed locally in one pass over the
//! library, the read marks and the known chapters.
//!
//! What counts:
//! - **Reading activity** (days, hours, record, streak, completion speed) is only
//!   `via='user'` marks. `backfill` marks ("followed from chapter N", the chapters a jump
//!   ahead cascades over) and marks from before the column existed (`via` NULL) are read,
//!   but not on a known day: they only add to the totals, as "read before", like the
//!   anime page does with "Ya lo vi".
//! - **Chapters** of a title are its known numbers in the reader's languages plus any
//!   number marked. Reading is gap-free, so everything up to the highest mark is read.
//!   A title set to Completed is read whole (at least AniList's chapter total).
//! - **Light novels** count in their own unit (volumes or chapters) and never add to the
//!   chapter figures. Only times, genre/tag cards and title counts mix both.
//!
//! `read_at` is UTC (`datetime('now')`), so every bucket converts to 'localtime' first; the
//! day spines are built with calendar-date arithmetic, so DST cannot skip or repeat a day.

use crate::db::manga::Numbering;
use super::manga_novels::effective_unit;
use super::stats::{rank_cards, CardShow};
use super::{parse_ep_number, Db};
use crate::models::{BingeRecord, DayCount, DustyEntry, EraCount, GenreCard, HourCount, TitleCount, TypeStat, YearlyActivity};
use anyhow::Result;
use chrono::{Datelike, Days, NaiveDate};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

// Reading speed is not measured, so times are estimates: a ~20 page chapter, a vertical
// strip chapter, and ~230 words per minute for a 55,000 word volume or a web novel chapter.
const MINUTES_PER_CHAPTER: i64 = 5;
const MINUTES_PER_STRIP_CHAPTER: i64 = 4;
const MINUTES_PER_NOVEL_VOLUME: i64 = 240;
const MINUTES_PER_NOVEL_CHAPTER: i64 = 12;

const TOP_LIMIT: usize = 8;
const TAG_CARDS_LIMIT: usize = 24;
const DUSTY_AFTER_DAYS: u64 = 90;
const DUSTY_LIMIT: usize = 12;
/// Fewer titles than this say nothing about taste (same rule as the anime popularity).
const POPULARITY_MIN_TITLES: usize = 3;

#[derive(Debug, Default, Serialize)]
pub struct ReadingFunnel {
    pub reading: i64,
    pub planned: i64,
    pub completed: i64,
    pub paused: i64,
    pub dropped: i64,
}

#[derive(Debug, Default, Serialize)]
pub struct NovelTotals {
    pub titles: i64,
    pub reading: i64,
    pub volumes: i64,
    pub chapters: i64,
    pub minutes: i64,
    pub volumes_30d: i64,
    pub chapters_30d: i64,
}

/// A genre or tag card. `card.count` is chapters (novel chapters included); the ranking and
/// `card.share` use the estimated reading time, the one unit novels in volumes share.
#[derive(Debug, Serialize)]
pub struct MangaCard {
    #[serde(flatten)]
    pub card: GenreCard,
    pub volumes: i64,
}

/// One title of the 3D graph. `id` is the AniList id, which is what opens a manga page.
#[derive(Debug, Serialize)]
pub struct MangaGraphNode {
    pub id: i64,
    pub title: String,
    pub cover_url: Option<String>,
    pub genres: Vec<String>,
    pub kind: Option<&'static str>,
    /// Chapters read; a novel counted in volumes has `volumes` instead.
    pub chapters: i64,
    pub volumes: i64,
}

#[derive(Debug, Serialize)]
pub struct MangaStats {
    pub chapters_read: i64,
    /// The part of `chapters_read` with no known reading day.
    pub chapters_before: i64,
    pub chapters_total: i64,
    pub titles_read: i64,
    /// Completed titles with no known chapter count: they add no chapters and no time.
    pub titles_without_data: i64,
    /// Estimated reading time of everything read, novels included.
    pub minutes_read: i64,
    pub minutes_before: i64,
    pub novels: NovelTotals,
    pub library_size: i64,
    pub titles_with_unread: i64,
    pub backlog_chapters: i64,
    pub backlog_minutes: i64,
    pub avg_chapters_per_title: f64,
    pub funnel: ReadingFunnel,
    pub publishing: i64,
    pub finished: i64,
    pub top_titles: Vec<TitleCount>,
    pub top_authors: Vec<TitleCount>,
    pub eras: Vec<EraCount>,
    pub marks_by_day: Vec<DayCount>,
    pub marks_tracked_since: Option<String>,
    pub record: BingeRecord,
    pub hours: Vec<HourCount>,
    pub avg_completion_days: Option<f64>,
    /// Consecutive days with something read, novels included.
    pub streak_current: i64,
    pub streak_best: i64,
    /// Median AniList popularity; `None` with fewer than three titles that have one.
    pub popularity_median: Option<i64>,
    pub dusty: Vec<DustyEntry>,
    pub genres: Vec<MangaCard>,
    pub tags: Vec<MangaCard>,
    pub kinds: Vec<TypeStat>,
    pub graph: Vec<MangaGraphNode>,
}

/// (current, best) streak over a sorted set of days. The current streak may end today or
/// yesterday (today's reading is not over yet).
fn streaks(days: &BTreeSet<NaiveDate>, today: NaiveDate) -> (i64, i64) {
    let (mut best, mut run) = (0i64, 0i64);
    let mut prev: Option<NaiveDate> = None;
    for &d in days {
        run = if prev.and_then(|p| p.succ_opt()) == Some(d) { run + 1 } else { 1 };
        best = best.max(run);
        prev = Some(d);
    }
    let current = match prev {
        Some(last) if last == today || last.succ_opt() == Some(today) => run,
        _ => 0,
    };
    (current, best)
}

fn iso(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

fn ranked(counts: HashMap<String, i64>, limit: usize) -> Vec<TitleCount> {
    let mut v: Vec<_> = counts.into_iter().map(|(title, count)| TitleCount { title, count }).collect();
    v.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.title.cmp(&b.title)));
    v.truncate(limit);
    v
}

/// What a title is: its AniList format when that says more than "manga", else its country.
/// `None` while neither is known.
fn title_kind(format: Option<&str>, country: Option<&str>) -> Option<&'static str> {
    match (format.map(str::to_uppercase).as_deref(), country) {
        (Some("NOVEL"), _) => Some("NOVEL"),
        (Some("ONE_SHOT"), _) => Some("ONE_SHOT"),
        (_, Some("KR")) => Some("MANHWA"),
        (_, Some("CN" | "TW" | "HK")) => Some("MANHUA"),
        (_, Some("JP")) => Some("MANGA"),
        _ => None,
    }
}

struct Title {
    id: i64,
    anilist_id: i64,
    title: String,
    cover_url: Option<String>,
    kind: Option<&'static str>,
    status: Option<String>,
    followed: bool,
    reading_status: String,
    genres: Vec<String>,
    tags: Vec<String>,
    authors: Vec<String>,
    start_year: Option<i64>,
    popularity: Option<i64>,
    chapters_total: i64,
    /// (counter, counts volumes, total in that unit) of a light novel.
    novel: Option<(i64, bool, Option<i64>)>,
}

impl Title {
    /// In the library as Completed: the user says it is read, marks or not.
    fn completed(&self) -> bool {
        self.followed && self.reading_status == "completed"
    }
}

/// The read marks of one title.
#[derive(Default)]
struct Marks {
    /// Every number read, and whether the user marked that very chapter.
    numbers: HashMap<String, bool>,
    watermark: Option<f64>,
    first_user_day: Option<NaiveDate>,
    last_user_day: Option<NaiveDate>,
    last_day: Option<NaiveDate>,
}

/// What was read of one title.
#[derive(Default, Clone, Copy)]
struct Credit {
    chapters: i64,
    user_chapters: i64,
    total: i64,
    unread: i64,
    known: i64,
    volumes: i64,
    novel_chapters: i64,
    minutes: i64,
    minutes_before: i64,
}

impl Credit {
    fn anything_read(&self) -> bool {
        self.chapters + self.volumes + self.novel_chapters > 0
    }
}

fn credit(title: &Title, marks: Option<&Marks>, known: &[String]) -> Credit {
    if let Some((read, in_volumes, total)) = title.novel {
        let read = if title.completed() { read.max(total.unwrap_or(0)) } else { read };
        let minutes = read * if in_volumes { MINUTES_PER_NOVEL_VOLUME } else { MINUTES_PER_NOVEL_CHAPTER };
        let (volumes, novel_chapters) = if in_volumes { (read, 0) } else { (0, read) };
        return Credit { volumes, novel_chapters, minutes, ..Credit::default() };
    }
    let order = |n: &str| parse_ep_number(n).unwrap_or(0.0);
    let watermark = marks.and_then(|m| m.watermark);
    let marked = marks.map(|m| &m.numbers);
    let unread = known.iter().filter(|n| watermark.is_none_or(|w| order(n) > w)).count() as i64;
    let marked_only = marked.map_or(0, |m| {
        let known: HashSet<&str> = known.iter().map(String::as_str).collect();
        m.keys().filter(|n| !known.contains(n.as_str())).count()
    }) as i64;
    let mut c = Credit {
        chapters: known.len() as i64 - unread + marked_only,
        user_chapters: marked.map_or(0, |m| m.values().filter(|user| **user).count()) as i64,
        total: known.len() as i64 + marked_only,
        unread,
        known: known.len() as i64,
        ..Credit::default()
    };
    if title.completed() {
        c.total = c.total.max(title.chapters_total);
        c.chapters = c.total;
        c.unread = 0;
    }
    let per_chapter = minutes_per_chapter(title.kind);
    c.minutes = c.chapters * per_chapter;
    c.minutes_before = (c.chapters - c.user_chapters) * per_chapter;
    c
}

fn minutes_per_chapter(kind: Option<&str>) -> i64 {
    match kind {
        Some("MANHWA" | "MANHUA") => MINUTES_PER_STRIP_CHAPTER,
        _ => MINUTES_PER_CHAPTER,
    }
}

impl Db {
    pub fn manga_stats(&self) -> Result<MangaStats> {
        self.manga_stats_at(chrono::Local::now().date_naive())
    }

    fn stats_titles(&self) -> Result<Vec<Title>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, anilist_id, title, cover_url, format, country, status, followed, reading_status,
                    genres, tags, authors, start_year, popularity, chapters_total,
                    novel_read, novel_unit, novel_volumes, novel_chapters
             FROM manga ORDER BY id",
        )?;
        let json = |s: Option<String>| -> Vec<String> {
            s.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
        };
        let rows = stmt.query_map([], |r| {
            let format: Option<String> = r.get(4)?;
            let country: Option<String> = r.get(5)?;
            let kind = title_kind(format.as_deref(), country.as_deref());
            let novel = if kind == Some("NOVEL") {
                let (volumes, chapters): (Option<i64>, Option<i64>) = (r.get(17)?, r.get(18)?);
                let in_volumes = effective_unit(r.get::<_, Option<String>>(16)?.as_deref(), volumes, chapters) == "volume";
                Some((r.get(15)?, in_volumes, if in_volumes { volumes } else { chapters }))
            } else {
                None
            };
            Ok(Title {
                id: r.get(0)?,
                anilist_id: r.get(1)?,
                title: r.get(2)?,
                cover_url: r.get(3)?,
                kind,
                status: r.get(6)?,
                followed: r.get::<_, i64>(7)? != 0,
                reading_status: r.get(8)?,
                genres: json(r.get(9)?),
                tags: json(r.get(10)?),
                authors: json(r.get(11)?),
                start_year: r.get(12)?,
                popularity: r.get(13)?,
                chapters_total: r.get::<_, Option<i64>>(14)?.unwrap_or(0),
                novel,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Distinct chapter numbers per title in the chosen languages, as the library counts them.
    /// With each title's numbering, for its read marks.
    fn stats_known_chapters(&self) -> Result<HashMap<i64, (Vec<String>, Numbering)>> {
        let setting = self.get_setting("manga_languages")?.unwrap_or_else(|| "es,en".into());
        let languages: Vec<String> = setting.split(',').map(str::to_string).collect();
        let totals: HashMap<i64, i64> = self
            .conn
            .prepare("SELECT id, chapters_total FROM manga WHERE status='FINISHED' AND chapters_total > 0")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut stmt = self.conn.prepare("SELECT manga_id, number, source, language FROM manga_chapters")?;
        let mut rows: HashMap<i64, Vec<(String, String, String)>> = HashMap::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))? {
            let (id, row) = row?;
            rows.entry(id).or_default().push(row);
        }
        // Extras are left out: what was read of them counts through its mark.
        let known = rows
            .into_iter()
            .map(|(id, rows)| {
                let shown = super::manga::shown_numbers(&rows, totals.get(&id).copied(), &languages);
                let mut numbers: Vec<String> = shown.into_iter().filter(|(_, extra)| !extra).map(|(n, _)| n).collect();
                numbers.sort_unstable();
                let numbering = Numbering::of(rows.iter().map(|r| (r.0.as_str(), r.1.as_str())), None);
                (id, (numbers, numbering))
            })
            .collect();
        Ok(known)
    }

    pub(crate) fn manga_stats_at(&self, today: NaiveDate) -> Result<MangaStats> {
        let titles = self.stats_titles()?;
        let known = self.stats_known_chapters()?;
        let novels: HashSet<i64> = titles.iter().filter(|t| t.novel.is_some()).map(|t| t.id).collect();

        // --- Read marks: per title, per day and per hour ---
        let mut marks: HashMap<i64, Marks> = HashMap::new();
        let mut by_day: BTreeMap<NaiveDate, HashMap<i64, i64>> = BTreeMap::new();
        let mut hours = [0i64; 24];
        {
            let mut stmt = self.conn.prepare(
                "SELECT manga_id, number, COALESCE(via='user', 0), strftime('%Y-%m-%d%H', read_at, 'localtime')
                 FROM manga_progress WHERE read_at IS NOT NULL",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let id: i64 = r.get(0)?;
                if novels.contains(&id) {
                    continue;
                }
                let number: String = r.get(1)?;
                let user: bool = r.get(2)?;
                let stamp: Option<String> = r.get(3)?;
                let (day, hour) = match &stamp {
                    Some(s) => (NaiveDate::parse_from_str(&s[..10], "%Y-%m-%d").ok(), s[10..].parse::<usize>().ok()),
                    None => (None, None),
                };
                let m = marks.entry(id).or_default();
                let value = parse_ep_number(&number).unwrap_or(0.0);
                m.watermark = Some(m.watermark.map_or(value, |w| w.max(value)));
                m.last_day = m.last_day.max(day);
                let number = known.get(&id).map_or(number.as_str(), |(_, n)| n.canonical(&number));
                *m.numbers.entry(number.to_string()).or_default() |= user;
                let Some(day) = day.filter(|_| user) else { continue };
                m.first_user_day = Some(m.first_user_day.map_or(day, |d| d.min(day)));
                m.last_user_day = m.last_user_day.max(Some(day));
                *by_day.entry(day).or_default().entry(id).or_insert(0) += 1;
                if let Some(slot) = hour.and_then(|h| hours.get_mut(h)) {
                    *slot += 1;
                }
            }
        }
        // Days a novel counter went up: they keep a streak alive and date the last reading.
        let mut reading_days: BTreeSet<NaiveDate> = by_day.keys().copied().collect();
        {
            let mut stmt = self.conn.prepare(
                "SELECT manga_id, DATE(at, 'localtime') AS d FROM manga_novel_log GROUP BY manga_id, d HAVING SUM(delta)>0",
            )?;
            for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)))? {
                let (id, day) = row?;
                let Some(day) = day.and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok()) else { continue };
                reading_days.insert(day);
                let m = marks.entry(id).or_default();
                m.last_day = m.last_day.max(Some(day));
            }
        }
        let (streak_current, streak_best) = streaks(&reading_days, today);

        // --- One pass over the titles ---
        let name_of: HashMap<i64, &str> = titles.iter().map(|t| (t.id, t.title.as_str())).collect();
        let start_30d = today.checked_sub_days(Days::new(29)).unwrap_or(today);
        let dusty_before = today.checked_sub_days(Days::new(DUSTY_AFTER_DAYS)).unwrap_or(today);
        let (volumes_30d, chapters_30d) = self.novel_read_between(start_30d, today)?;
        let mut s = MangaStats {
            chapters_read: 0,
            chapters_before: 0,
            chapters_total: 0,
            titles_read: 0,
            titles_without_data: 0,
            minutes_read: 0,
            minutes_before: 0,
            novels: NovelTotals { volumes_30d, chapters_30d, ..NovelTotals::default() },
            library_size: 0,
            titles_with_unread: 0,
            backlog_chapters: 0,
            backlog_minutes: 0,
            avg_chapters_per_title: 0.0,
            funnel: ReadingFunnel::default(),
            publishing: 0,
            finished: 0,
            top_titles: Vec::new(),
            top_authors: Vec::new(),
            eras: Vec::new(),
            marks_by_day: Vec::new(),
            marks_tracked_since: by_day.keys().next().copied().map(iso),
            record: BingeRecord { day: None, count: 0, top_series: Vec::new() },
            hours: hours.iter().enumerate().map(|(h, n)| HourCount { hour: h as i64, count: *n }).collect(),
            avg_completion_days: None,
            streak_current,
            streak_best,
            popularity_median: None,
            dusty: Vec::new(),
            genres: Vec::new(),
            tags: Vec::new(),
            kinds: Vec::new(),
            graph: Vec::new(),
        };
        let mut authors: HashMap<String, i64> = HashMap::new();
        let mut kinds: HashMap<String, i64> = HashMap::new();
        let mut eras: BTreeMap<i32, i64> = BTreeMap::new();
        let mut popularity: Vec<i64> = Vec::new();
        let mut sizes: Vec<i64> = Vec::new();
        let mut spans: Vec<i64> = Vec::new();
        let mut genre_cards = CardBuilder::default();
        let mut tag_cards = CardBuilder::default();

        for t in &titles {
            let m = marks.get(&t.id);
            let c = credit(t, m, known.get(&t.id).map_or(&[], |k| k.0.as_slice()));
            let planned = t.reading_status == "planned";
            if t.followed {
                s.library_size += 1;
                match t.reading_status.as_str() {
                    "planned" => s.funnel.planned += 1,
                    "completed" => s.funnel.completed += 1,
                    "paused" => s.funnel.paused += 1,
                    "dropped" => s.funnel.dropped += 1,
                    _ => s.funnel.reading += 1,
                }
                match t.status.as_deref() {
                    Some("RELEASING" | "HIATUS") => s.publishing += 1,
                    Some("FINISHED" | "CANCELLED") => s.finished += 1,
                    _ => {}
                }
                if t.novel.is_none() && c.total > 0 {
                    sizes.push(c.total);
                }
                s.graph.push(MangaGraphNode {
                    id: t.anilist_id,
                    title: t.title.clone(),
                    cover_url: t.cover_url.clone(),
                    genres: t.genres.clone(),
                    kind: t.kind,
                    chapters: c.chapters + c.novel_chapters,
                    volumes: c.volumes,
                });
                if t.reading_status == "reading" {
                    let mut waiting = c.unread > 0;
                    if c.unread > 0 {
                        s.titles_with_unread += 1;
                        s.backlog_chapters += c.unread;
                        s.backlog_minutes += c.unread * minutes_per_chapter(t.kind);
                    }
                    if let Some((read, _, total)) = t.novel {
                        s.novels.reading += 1;
                        waiting = total.is_none_or(|n| read < n);
                    }
                    // Started, then left alone with something still to read.
                    if let Some(day) = m.and_then(|m| m.last_day).filter(|d| waiting && c.anything_read() && *d < dusty_before) {
                        s.dusty.push(DustyEntry { title: t.title.clone(), last_seen_at: iso(day) });
                    }
                }
            }
            // The rest is about what the user reads: planned titles only count once started.
            if !c.anything_read() && (!t.followed || planned) {
                continue;
            }
            s.chapters_read += c.chapters;
            s.chapters_before += c.chapters - c.user_chapters;
            s.chapters_total += c.total;
            s.minutes_read += c.minutes;
            s.minutes_before += c.minutes_before;
            s.titles_read += i64::from(c.anything_read() || t.completed());
            if t.novel.is_some() {
                s.novels.titles += 1;
                s.novels.volumes += c.volumes;
                s.novels.chapters += c.novel_chapters;
                s.novels.minutes += c.minutes;
            } else {
                if t.completed() && c.total == 0 {
                    s.titles_without_data += 1;
                }
                if c.chapters > 0 {
                    s.top_titles.push(TitleCount { title: t.title.clone(), count: c.chapters });
                }
                // Finished by the user: said so, or everything of an ended title is read.
                let ended = matches!(t.status.as_deref(), Some("FINISHED" | "CANCELLED"));
                if t.completed() || (ended && c.known > 0 && c.unread == 0) {
                    if let Some((first, last)) = m.and_then(|m| m.first_user_day.zip(m.last_user_day)) {
                        // One day is a bulk mark, not a completion time (as in the anime stats).
                        spans.extend(Some((last - first).num_days()).filter(|d| *d > 0));
                    }
                }
            }
            for author in &t.authors {
                *authors.entry(author.clone()).or_insert(0) += 1;
            }
            if let Some(kind) = t.kind {
                *kinds.entry(kind.to_string()).or_insert(0) += 1;
            }
            if let Some(year) = t.start_year.and_then(|y| i32::try_from(y).ok()) {
                *eras.entry(year / 10 * 10).or_insert(0) += 1;
            }
            popularity.extend(t.popularity);
            genre_cards.add(&t.genres, t, &c);
            tag_cards.add(&t.tags, t, &c);
        }

        s.top_titles.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.title.cmp(&b.title)));
        s.top_titles.truncate(TOP_LIMIT);
        s.top_authors = ranked(authors, TOP_LIMIT);
        s.kinds = ranked(kinds, usize::MAX).into_iter().map(|k| TypeStat { kind: k.title, count: k.count }).collect();
        s.eras = eras.into_iter().map(|(decade, count)| EraCount { decade, count }).collect();
        s.dusty.sort_by(|a, b| a.last_seen_at.cmp(&b.last_seen_at).then_with(|| a.title.cmp(&b.title)));
        s.dusty.truncate(DUSTY_LIMIT);
        s.genres = genre_cards.finish(s.minutes_read, None);
        s.tags = tag_cards.finish(s.minutes_read, Some(TAG_CARDS_LIMIT));
        s.graph.sort_by(|a, b| a.title.cmp(&b.title));
        if !sizes.is_empty() {
            s.avg_chapters_per_title = sizes.iter().sum::<i64>() as f64 / sizes.len() as f64;
        }
        if !spans.is_empty() {
            s.avg_completion_days = Some(spans.iter().sum::<i64>() as f64 / spans.len() as f64);
        }
        if popularity.len() >= POPULARITY_MIN_TITLES {
            popularity.sort_unstable();
            s.popularity_median = Some(popularity[popularity.len() / 2]);
        }

        // Latest day wins a tie, as in the anime record.
        let total = |titles: &HashMap<i64, i64>| titles.values().sum::<i64>();
        if let Some((day, read)) = by_day.iter().max_by_key(|(day, read)| (total(read), **day)) {
            let names = read.iter().map(|(id, n)| (name_of.get(id).copied().unwrap_or("").to_string(), *n));
            s.record = BingeRecord {
                day: Some(iso(*day)),
                count: total(read),
                top_series: ranked(names.collect(), 3).into_iter().map(|t| t.title).collect(),
            };
        }
        s.marks_by_day = spine(start_30d, 30, |day| by_day.get(&day).map_or(0, total));
        Ok(s)
    }

    /// Local years with a chapter read, newest first; always holds the current one.
    pub fn manga_activity_years(&self) -> Result<Vec<i32>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT CAST(strftime('%Y', p.read_at, 'localtime') AS INTEGER) FROM manga_progress p
             JOIN manga m ON m.id = p.manga_id
             WHERE p.via='user' AND p.read_at IS NOT NULL AND UPPER(COALESCE(m.format, '')) <> 'NOVEL'",
        )?;
        let mut years: BTreeSet<i32> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        years.insert(chrono::Local::now().year());
        Ok(years.into_iter().rev().collect())
    }

    /// Chapters read on every day of one local calendar year, zero-filled.
    pub fn manga_yearly_activity(&self, year: i32) -> Result<YearlyActivity> {
        let start = NaiveDate::from_ymd_opt(year, 1, 1).ok_or_else(|| anyhow::anyhow!("invalid year {year}"))?;
        let days = if start.leap_year() { 366 } else { 365 };
        // A day of margin on each side in UTC lets the index narrow the scan before the
        // conversion to local time decides.
        let (from, to) = (start - Days::new(1), start + Days::new(days + 1));
        let mut stmt = self.conn.prepare(
            "SELECT DATE(p.read_at, 'localtime') AS d, COUNT(*) FROM manga_progress p
             JOIN manga m ON m.id = p.manga_id
             WHERE p.via='user' AND p.read_at >= ?1 AND p.read_at < ?2 AND UPPER(COALESCE(m.format, '')) <> 'NOVEL'
             GROUP BY d",
        )?;
        let counts: HashMap<String, i64> = stmt
            .query_map([iso(from), iso(to)], |r| Ok((r.get::<_, Option<String>>(0)?.unwrap_or_default(), r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(YearlyActivity { year, days: spine(start, days, |day| counts.get(&iso(day)).copied().unwrap_or(0)) })
    }
}

/// `days` consecutive calendar days from `start`, quiet ones included.
fn spine(start: NaiveDate, days: u64, count: impl Fn(NaiveDate) -> i64) -> Vec<DayCount> {
    (0..days)
        .filter_map(|i| start.checked_add_days(Days::new(i)))
        .map(|day| DayCount { day: iso(day), count: count(day) })
        .collect()
}

/// Gathers what each genre (or tag) holds, then ranks it with the anime card rules.
#[derive(Default)]
struct CardBuilder {
    shows: HashMap<String, Vec<CardShow>>,
    /// label -> (chapters, novel volumes)
    counts: HashMap<String, (i64, i64)>,
}

impl CardBuilder {
    fn add(&mut self, labels: &[String], title: &Title, c: &Credit) {
        for label in labels.iter().collect::<HashSet<_>>() {
            self.shows.entry(label.clone()).or_default().push((title.title.clone(), title.cover_url.clone(), c.minutes));
            let n = self.counts.entry(label.clone()).or_default();
            n.0 += c.chapters + c.novel_chapters;
            n.1 += c.volumes;
        }
    }

    fn finish(self, minutes: i64, limit: Option<usize>) -> Vec<MangaCard> {
        rank_cards(self.shows, minutes, limit)
            .into_iter()
            .map(|mut card| {
                let (chapters, volumes) = self.counts.get(&card.genre).copied().unwrap_or_default();
                card.count = chapters;
                MangaCard { card, volumes }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::manga::{NewChapter, NewManga};
    use crate::db::MangaFacts;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn today() -> NaiveDate {
        chrono::Local::now().date_naive()
    }

    fn mk(db: &Db, anilist_id: i64, title: &str, country: Option<&str>) -> i64 {
        let id = db
            .upsert_manga(&NewManga {
                anilist_id,
                title: title.into(),
                title_native: None,
                cover_url: None,
                country: country.map(Into::into),
                status: None,
            })
            .unwrap();
        db.set_manga_followed(id, true).unwrap();
        id
    }

    fn novel(db: &Db, anilist_id: i64, volumes: Option<i64>, chapters: Option<i64>) -> i64 {
        let id = mk(db, anilist_id, &format!("N{anilist_id}"), Some("JP"));
        db.set_manga_details(id, &["Fantasy".into()], Some("NOVEL")).unwrap();
        db.set_novel_totals(id, volumes, chapters).unwrap();
        id
    }

    fn chapters(db: &Db, id: i64, nums: &[&str]) {
        let list: Vec<_> = nums
            .iter()
            .map(|n| NewChapter {
                number: (*n).into(),
                language: "es".into(),
                source: "mangadex".into(),
                source_chapter_id: format!("{id}-{n}"),
                group_name: None,
                external_url: None,
                published_at: None,
            })
            .collect();
        db.upsert_manga_chapters(id, &list).unwrap();
    }

    fn read(db: &Db, id: i64, n: &str, at: &str, via: Option<&str>) {
        db.conn
            .execute(
                "INSERT INTO manga_progress (manga_id, number, read_at, via) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![id, n, at, via],
            )
            .unwrap();
    }

    fn set(db: &Db, id: i64, column: &str, value: &str) {
        db.conn.execute(&format!("UPDATE manga SET {column}=?1 WHERE id=?2"), rusqlite::params![value, id]).unwrap();
    }

    #[test]
    fn an_empty_library_gives_zeroes_and_full_spines() {
        let db = Db::open(":memory:").unwrap();
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_read, s.titles_read, s.minutes_read, s.library_size), (0, 0, 0, 0));
        assert_eq!((s.marks_by_day.len(), s.hours.len()), (30, 24));
        assert_eq!((s.record.day, s.avg_completion_days, s.popularity_median), (None, None, None));
        assert!(s.genres.is_empty() && s.graph.is_empty() && s.dusty.is_empty());
        assert_eq!(db.manga_activity_years().unwrap(), vec![today().year()]);
        assert_eq!(db.manga_yearly_activity(2024).unwrap().days.len(), 366);
    }

    #[test]
    fn a_followed_title_with_no_reads_and_no_country_is_shown_without_reading() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", None);
        db.set_manga_details(a, &["Action".into()], None).unwrap();
        chapters(&db, a, &["1", "2"]);
        let s = db.manga_stats().unwrap();
        assert_eq!((s.library_size, s.chapters_read, s.chapters_total, s.titles_read), (1, 0, 2, 0));
        assert_eq!((s.titles_with_unread, s.backlog_chapters, s.backlog_minutes), (1, 2, 10));
        assert!(s.kinds.is_empty(), "an unknown country is not guessed");
        assert_eq!((s.graph[0].id, s.graph[0].kind, s.graph[0].chapters), (1, None, 0));
        assert_eq!((s.genres[0].card.show_count, s.genres[0].card.count, s.genres[0].card.share), (1, 0, 0.0));
    }

    #[test]
    fn old_marks_of_a_zero_and_its_prologue_count_once() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", Some("JP"));
        chapters(&db, a, &["0", "0.01", "1"]);
        read(&db, a, "0", "2026-06-10 12:00:00", Some("user"));
        read(&db, a, "0.01", "2026-06-10 12:05:00", Some("backfill"));
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_read, s.chapters_before, s.chapters_total), (1, 0, 2));
    }

    #[test]
    fn only_user_marks_are_activity_and_the_rest_was_read_before() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", Some("JP"));
        chapters(&db, a, &["1", "2", "3", "4", "5"]);
        read(&db, a, "1", "2026-06-10 12:00:00", None);
        read(&db, a, "2", "2026-06-10 12:05:00", Some("backfill"));
        read(&db, a, "3", "2026-06-10 12:05:00", Some("user"));
        read(&db, a, "4", "2026-06-11 12:05:00", Some("user"));
        let s = db.manga_stats_at(d("2026-06-12")).unwrap();
        assert_eq!((s.chapters_read, s.chapters_before, s.chapters_total), (4, 2, 5));
        assert_eq!((s.minutes_read, s.minutes_before), (20, 10));
        assert_eq!(s.marks_by_day.iter().map(|x| x.count).sum::<i64>(), 2);
        assert_eq!(s.marks_by_day[27], DayCount { day: "2026-06-10".into(), count: 1 });
        assert_eq!(s.marks_by_day[29].day, "2026-06-12");
        assert_eq!(s.marks_tracked_since.as_deref(), Some("2026-06-10"));
        assert_eq!(s.hours.iter().map(|h| h.count).sum::<i64>(), 2);
        // A tie goes to the latest day.
        assert_eq!((s.record.day.as_deref(), s.record.count), (Some("2026-06-11"), 1));
        assert_eq!(s.record.top_series, ["A"]);
        let year = db.manga_yearly_activity(2026).unwrap();
        assert_eq!((year.days.len(), year.days.iter().map(|x| x.count).sum::<i64>()), (365, 2));
        assert_eq!(db.manga_activity_years().unwrap().last(), Some(&2026));
    }

    #[test]
    fn reading_is_gap_free_and_follows_the_chosen_languages() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", Some("JP"));
        chapters(&db, a, &["1", "2", "3", "4"]);
        db.set_manga_read_cascade(a, "3", true).unwrap();
        // Fetched after the mark: below the highest one read, so it is read too.
        chapters(&db, a, &["2.5"]);
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_read, s.chapters_before, s.chapters_total, s.backlog_chapters), (4, 3, 5, 1));
        db.set_setting("manga_languages", "en").unwrap();
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_read, s.chapters_total, s.backlog_chapters), (4, 4, 0), "only the marks are left");
    }

    #[test]
    fn a_completed_title_is_read_whole() {
        let db = Db::open(":memory:").unwrap();
        let (a, b, c) = (mk(&db, 1, "A", Some("KR")), mk(&db, 2, "B", None), mk(&db, 3, "C", None));
        chapters(&db, a, &["1", "2"]);
        set(&db, a, "chapters_total", "10");
        for id in [a, b, c] {
            db.set_manga_status(id, "completed").unwrap();
        }
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_read, s.chapters_before, s.chapters_total, s.minutes_read), (10, 10, 10, 40));
        assert_eq!((s.titles_read, s.titles_without_data, s.backlog_chapters), (3, 2, 0));
        // Unfollowing withdraws the claim.
        db.set_manga_followed(a, false).unwrap();
        assert_eq!(db.manga_stats().unwrap().chapters_read, 0);
    }

    #[test]
    fn planned_titles_count_in_the_funnel_only_until_started() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", Some("JP"));
        chapters(&db, a, &["1", "2"]);
        db.set_manga_status(a, "planned").unwrap();
        let s = db.manga_stats().unwrap();
        assert_eq!((s.funnel.planned, s.chapters_total, s.kinds.len(), s.backlog_chapters), (1, 0, 0, 0));
        db.set_manga_read_cascade(a, "1", true).unwrap();
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_total, s.kinds.len()), (2, 1));
    }

    #[test]
    fn novels_keep_their_own_units() {
        let db = Db::open(":memory:").unwrap();
        let v = novel(&db, 1, Some(20), None);
        let c = novel(&db, 2, None, Some(300));
        db.set_novel_read(v, 3).unwrap();
        db.set_novel_read(c, 50).unwrap();
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_read, s.chapters_total, s.titles_read), (0, 0, 2));
        assert_eq!((s.novels.titles, s.novels.reading, s.novels.volumes, s.novels.chapters), (2, 2, 3, 50));
        assert_eq!((s.novels.volumes_30d, s.novels.chapters_30d), (3, 50));
        assert_eq!((s.novels.minutes, s.minutes_read), (3 * 240 + 50 * 12, 3 * 240 + 50 * 12));
        assert!(s.top_titles.is_empty(), "a novel never ranks against chapters");
        assert_eq!(s.kinds, vec![TypeStat { kind: "NOVEL".into(), count: 2 }]);
        assert_eq!((s.genres[0].card.count, s.genres[0].volumes, s.genres[0].card.share), (50, 3, 1.0));
        assert_eq!((s.streak_current, s.record.count), (1, 0));
        // Completed counts up to the known total.
        db.set_manga_status(v, "completed").unwrap();
        assert_eq!(db.manga_stats().unwrap().novels.volumes, 20);
    }

    #[test]
    fn kinds_authors_eras_and_cards_come_from_the_facts() {
        let db = Db::open(":memory:").unwrap();
        for (i, (country, year, pop)) in [("JP", 1997, 10), ("KR", 2018, 30), ("TW", 2019, 20)].into_iter().enumerate() {
            let id = mk(&db, i as i64 + 1, &format!("T{i}"), Some(country));
            chapters(&db, id, &["1", "2", "3"]);
            db.set_manga_read_cascade(id, &(3 - i).to_string(), true).unwrap();
            db.store_manga_facts(
                &[i as i64 + 1],
                &[MangaFacts {
                    anilist_id: i as i64 + 1,
                    status: Some(if i == 0 { "HIATUS" } else { "FINISHED" }.into()),
                    genres: vec!["Action".into()],
                    tags: if i == 0 { vec!["Pirates".into()] } else { vec![] },
                    authors: vec!["Shared".into(), format!("Own {i}")],
                    start_year: Some(year),
                    popularity: Some(pop),
                    ..Default::default()
                }],
            )
            .unwrap();
        }
        let s = db.manga_stats().unwrap();
        let kinds: Vec<_> = s.kinds.iter().map(|k| (k.kind.as_str(), k.count)).collect();
        assert_eq!(kinds, [("MANGA", 1), ("MANHUA", 1), ("MANHWA", 1)]);
        assert_eq!(s.top_authors[0], TitleCount { title: "Shared".into(), count: 3 });
        assert_eq!(s.eras, [EraCount { decade: 1990, count: 1 }, EraCount { decade: 2010, count: 2 }]);
        assert_eq!((s.publishing, s.finished, s.popularity_median), (1, 2, Some(20)));
        assert_eq!(s.top_titles[0], TitleCount { title: "T0".into(), count: 3 });
        assert_eq!((s.genres[0].card.count, s.genres[0].card.show_count), (6, 3));
        assert_eq!((s.tags[0].card.genre.as_str(), s.tags[0].card.count), ("Pirates", 3));
        assert_eq!(s.avg_chapters_per_title, 3.0);
    }

    #[test]
    fn dusty_is_started_unfinished_and_quiet_for_ninety_days() {
        let db = Db::open(":memory:").unwrap();
        let now = d("2026-12-01");
        let title = |id: i64, name: &str, read_n: Option<&str>, at: &str| {
            let m = mk(&db, id, name, Some("JP"));
            chapters(&db, m, &["1", "2"]);
            if let Some(n) = read_n {
                read(&db, m, n, at, Some("user"));
            }
            m
        };
        title(1, "Old", Some("1"), "2026-03-01 12:00:00");
        title(2, "Older", Some("1"), "2026-02-01 12:00:00");
        title(3, "Up to date", Some("2"), "2026-02-01 12:00:00");
        title(4, "Recent", Some("1"), "2026-11-01 12:00:00");
        title(5, "Never started", None, "");
        let paused = title(6, "Paused", Some("1"), "2026-02-01 12:00:00");
        db.set_manga_status(paused, "paused").unwrap();
        let s = db.manga_stats_at(now).unwrap();
        let names: Vec<_> = s.dusty.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(names, ["Older", "Old"]);
        assert_eq!(s.dusty[1].last_seen_at, "2026-03-01");
    }

    #[test]
    fn completion_time_needs_a_finished_title_read_on_more_than_one_day() {
        let db = Db::open(":memory:").unwrap();
        let title = |id: i64, status: &str, reads: &[(&str, &str)]| {
            let m = mk(&db, id, &format!("T{id}"), Some("JP"));
            chapters(&db, m, &["1", "2"]);
            set(&db, m, "status", status);
            for (n, at) in reads {
                read(&db, m, n, at, Some("user"));
            }
        };
        title(1, "FINISHED", &[("1", "2026-05-01 12:00:00"), ("2", "2026-05-11 12:00:00")]);
        title(2, "FINISHED", &[("1", "2026-05-01 12:00:00"), ("2", "2026-05-01 12:30:00")]);
        title(3, "RELEASING", &[("1", "2026-05-01 12:00:00"), ("2", "2026-05-31 12:00:00")]);
        title(4, "FINISHED", &[("1", "2026-05-01 12:00:00")]);
        assert_eq!(db.manga_stats_at(d("2026-06-12")).unwrap().avg_completion_days, Some(10.0));
    }

    #[test]
    fn spines_have_one_bucket_per_calendar_day_across_dst_changes() {
        let db = Db::open(":memory:").unwrap();
        // Around the 2026 spring-forward (Mar 29) and fall-back (Oct 25) weekends in Europe.
        for now in ["2026-04-02", "2026-10-28"] {
            let s = db.manga_stats_at(d(now)).unwrap();
            assert_eq!(s.marks_by_day.len(), 30);
            assert!(s.marks_by_day.windows(2).all(|w| d(&w[0].day).succ_opt() == Some(d(&w[1].day))));
            assert_eq!(s.marks_by_day[29].day, now);
        }
    }

    #[test]
    fn streaks_current_may_end_yesterday_and_best_spans_all_time() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", Some("JP"));
        // Noon UTC keeps the local date equal to the UTC date in any timezone but +/-12.
        for (i, day) in ["2026-05-01", "2026-05-02", "2026-05-03", "2026-05-04", "2026-06-09", "2026-06-10"]
            .iter()
            .enumerate()
        {
            read(&db, a, &i.to_string(), &format!("{day} 12:00:00"), Some("user"));
        }
        let s = db.manga_stats_at(d("2026-06-11")).unwrap();
        assert_eq!((s.streak_current, s.streak_best), (2, 4));
        assert_eq!(db.manga_stats_at(d("2026-06-13")).unwrap().streak_current, 0);
    }

    #[test]
    fn reads_near_midnight_utc_land_on_their_local_day() {
        use chrono::TimeZone;
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", Some("JP"));
        // Both sides of UTC midnight, in winter and summer time, and across the year: the
        // expected bucket is whatever the OS timezone says, so the test holds anywhere.
        for (i, at) in ["2026-01-15 23:30:00", "2026-07-15 00:30:00", "2025-12-31 23:30:00"].iter().enumerate() {
            read(&db, a, &i.to_string(), at, Some("user"));
            let utc = chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H:%M:%S").unwrap();
            let local = chrono::Local.from_utc_datetime(&utc).date_naive();
            let year = db.manga_yearly_activity(local.year()).unwrap();
            assert_eq!(year.days.iter().find(|x| x.day == iso(local)).unwrap().count, 1, "{at}");
        }
    }

    #[test]
    fn jumping_ahead_and_following_from_a_chapter_are_not_activity() {
        let db = Db::open(":memory:").unwrap();
        let a = mk(&db, 1, "A", Some("JP"));
        db.set_manga_read_cascade_via(a, "3", true, "backfill").unwrap();
        chapters(&db, a, &["1", "2", "3", "4", "5"]);
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_read, s.chapters_before, s.streak_current), (3, 3, 0));
        db.set_manga_read_cascade(a, "5", true).unwrap();
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_read, s.chapters_before, s.streak_current), (5, 4, 1));
    }

    #[test]
    fn old_rows_without_via_start_empty_and_the_column_migrates_idempotently() {
        let dir = std::env::temp_dir().join(format!("aot-manga-via-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.sqlite");
        let path = path.to_str().unwrap();
        {
            let db = Db::open(path).unwrap();
            db.conn
                .execute_batch("DROP INDEX idx_manga_progress_user_read; ALTER TABLE manga_progress DROP COLUMN via;")
                .unwrap();
            let a = mk(&db, 1, "A", Some("JP"));
            db.conn
                .execute("INSERT INTO manga_progress (manga_id, number, read_at) VALUES (?1, '1', datetime('now'))", [a])
                .unwrap();
        }
        drop(Db::open(path).unwrap());
        let db = Db::open(path).unwrap();
        let s = db.manga_stats().unwrap();
        assert_eq!((s.chapters_read, s.chapters_before, s.streak_current), (1, 1, 0));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stays_fast_with_fifty_thousand_progress_rows() {
        let db = Db::open(":memory:").unwrap();
        let tx = db.conn.unchecked_transaction().unwrap();
        for m in 0..200 {
            let id = mk(&db, 1000 + m, &format!("M{m}"), Some("JP"));
            for n in 0..250 {
                tx.execute(
                    "INSERT INTO manga_progress (manga_id, number, read_at, via)
                     VALUES (?1, ?2, datetime('now', ?3), 'user')",
                    rusqlite::params![id, n.to_string(), format!("-{} days", (m * 7 + n) % 400)],
                )
                .unwrap();
                for lang in ["es", "en"] {
                    tx.execute(
                        "INSERT INTO manga_chapters (manga_id, number, language, source, source_chapter_id)
                         VALUES (?1, ?2, ?3, 'mangadex', ?4)",
                        rusqlite::params![id, n.to_string(), lang, format!("{id}-{n}-{lang}")],
                    )
                    .unwrap();
                }
            }
        }
        tx.commit().unwrap();
        let t = std::time::Instant::now();
        let s = db.manga_stats().unwrap();
        let stats = t.elapsed();
        let t = std::time::Instant::now();
        db.manga_yearly_activity(today().year()).unwrap();
        println!("50k progress / 100k chapter rows: stats {stats:?}, year {:?}", t.elapsed());
        assert!(stats < std::time::Duration::from_secs(5), "took {stats:?}");
        assert_eq!(s.chapters_read, 50_000);
    }
}
