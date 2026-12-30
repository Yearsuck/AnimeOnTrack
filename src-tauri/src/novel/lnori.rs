//! LNORI (https://lnori.com): the official English translations of Japanese light novels.
//!
//! `GET /library` is the whole catalogue in one page (about 900 series): `article.card` with
//! `data-t` (title), a link to `/series/<id>/<slug>` and, for many, a link to
//! `anilist.co/manga/<id>`, which makes the match exact. The series page lists its volumes in
//! JSON-LD (`hasPart`: name, `/book/<id>/<slug>`). A volume is one page: a table of contents
//! (`#toc-list`, in its first kilobytes, so only those are downloaded for the chapter list)
//! and one `section.chapter#pageNN` per file of the book. A contents entry runs until the
//! next one. Pages are static and cached for a month.
//!
//! A novel id is `<id>/<slug>`, a chapter id `<book id>/<book slug>/pageNN`. Numbers are
//! positions over all volumes.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;

use super::net::{build_client, send_text, send_text_until, Pacer};
use super::source::{
    status_error, ChapterText, NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter, MAX_CANDIDATES,
};
use super::text::{collapse, extract, is_front_matter, repeats_heading, volume_number};

const BASE: &str = "https://lnori.com";
const SITE: &str = "LNORI";
/// The catalogue page is big and changes a few times a week.
const LIBRARY_TTL: Duration = Duration::from_secs(12 * 60 * 60);

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| build_client(SITE));
static PACER: Pacer = Pacer::new(Duration::from_millis(250));
static LIBRARY: Mutex<Option<(Instant, Arc<Vec<Card>>)>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Card {
    /// `<id>/<slug>`
    id: String,
    title: String,
    anilist_id: Option<i64>,
}

fn sel(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|e| panic!("bad selector {css}: {e}"))
}

fn slug_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 300 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn number_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 10 && s.bytes().all(|b| b.is_ascii_digit())
}

pub(crate) fn valid_novel_id(id: &str) -> bool {
    id.split_once('/').is_some_and(|(n, slug)| number_ok(n) && slug_ok(slug))
}

pub(crate) fn valid_chapter_id(id: &str) -> bool {
    id.rsplit_once('/').is_some_and(|(book, page)| valid_novel_id(book) && slug_ok(page))
}

async fn get(path: &str) -> Result<String> {
    let url = format!("{BASE}{path}");
    send_text(SITE, &PACER, || CLIENT.get(&url)).await
}

fn unescape(text: &str) -> String {
    collapse(&Html::parse_fragment(text).root_element().text().collect::<String>())
}

/// The value of `name="..."` in `html`.
fn attr<'a>(html: &'a str, name: &str) -> Option<&'a str> {
    let start = html.find(&format!("{name}=\""))? + name.len() + 2;
    Some(&html[start..start + html[start..].find('"')?])
}

/// The catalogue. Plain string search: the page is almost 2 MB and each card is regular.
fn parse_library(html: &str) -> Vec<Card> {
    html.split("<article class=\"card\"")
        .skip(1)
        .filter_map(|card| {
            let id = attr(&card[card.find("href=\"/series/")?..], "href")?.strip_prefix("/series/")?;
            let title = unescape(attr(card, "data-t")?);
            let anilist_id = card
                .split_once("anilist.co/manga/")
                .and_then(|(_, rest)| rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
            (valid_novel_id(id) && !title.is_empty()).then(|| Card { id: id.to_string(), title, anilist_id })
        })
        .collect()
}

async fn library() -> Result<Arc<Vec<Card>>> {
    let cached = LIBRARY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some((at, cards)) = &cached {
        if at.elapsed() < LIBRARY_TTL {
            return Ok(cards.clone());
        }
    }
    let cards = Arc::new(parse_library(&get("/library").await?));
    if cards.is_empty() {
        bail!("LNORI catalogue is empty: the page changed");
    }
    *LIBRARY.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), cards.clone()));
    Ok(cards)
}

#[derive(Debug, PartialEq, Eq)]
struct Book {
    /// `<id>/<slug>`
    path: String,
    volume: Option<String>,
}

fn parse_books(html: &str) -> Vec<Book> {
    let mut out: Vec<Book> = Vec::new();
    let doc = Html::parse_document(html);
    for script in doc.select(&sel(r#"script[type="application/ld+json"]"#)) {
        let Ok(json) = serde_json::from_str::<Value>(&script.text().collect::<String>()) else { continue };
        for part in json.get("hasPart").and_then(Value::as_array).into_iter().flatten() {
            let Some((_, path)) = part.get("url").and_then(Value::as_str).and_then(|u| u.split_once("/book/")) else {
                continue;
            };
            if valid_novel_id(path) && !out.iter().any(|b| b.path == path) {
                let name = part.get("name").and_then(Value::as_str).unwrap_or_default();
                out.push(Book { path: path.to_string(), volume: volume_number(name) });
            }
        }
    }
    if out.is_empty() {
        for a in doc.select(&sel(r#"a[href^="/book/"]"#)) {
            let path = a.value().attr("href").unwrap_or_default().trim_start_matches("/book/");
            if valid_novel_id(path) && !out.iter().any(|b| b.path == path) {
                out.push(Book { path: path.to_string(), volume: volume_number(&path.replace('-', " ")) });
            }
        }
    }
    out
}

/// (page id, title) of every contents entry, in order.
fn parse_toc(doc: &Html) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for a in doc.select(&sel("#toc-list a")) {
        let page = a.value().attr("href").unwrap_or_default().trim_start_matches('#');
        let title = collapse(&a.text().collect::<String>());
        if slug_ok(page) && !title.is_empty() && !out.iter().any(|(p, _)| p == page) {
            out.push((page.to_string(), title));
        }
    }
    out
}

/// The chapters of one volume (numbers are given later, over the whole series).
fn volume_chapters(book: &Book, html: &str) -> Vec<SourceNovelChapter> {
    let toc = parse_toc(&Html::parse_document(html));
    let story: Vec<_> = toc.iter().filter(|(_, t)| !is_front_matter(t)).collect();
    let rows = if story.is_empty() { toc.iter().collect() } else { story };
    rows.into_iter()
        .map(|(page, title)| SourceNovelChapter {
            source_chapter_id: format!("{}/{page}", book.path),
            number: String::new(),
            title: Some(title.clone()),
            volume: book.volume.clone(),
            published_at: None,
        })
        .collect()
}

/// The text of every contents entry of a volume, by page id.
fn parse_book(html: &str) -> Vec<(String, ChapterText)> {
    let doc = Html::parse_document(html);
    let starts = parse_toc(&doc);
    let mut out: Vec<(String, ChapterText)> = Vec::new();
    let mut capitals = HashSet::new();
    for section in doc.select(&sel("section.chapter")) {
        capitals.extend(section.select(&sel("p")).filter_map(drop_capital));
        let page = section.value().attr("id").unwrap_or_default();
        if starts.iter().any(|(p, _)| p == page) {
            out.push((page.to_string(), ChapterText::default()));
        }
        let Some((page, text)) = out.last_mut() else { continue };
        append(text, section);
        if text.heading.is_none() {
            text.heading = starts.iter().find(|(p, _)| p == page).map(|(_, t)| t.clone());
        }
    }
    for (_, text) in &mut out {
        // The book repeats its chapter title under the page's own heading.
        while text.paragraphs.first().is_some_and(|p| repeats_heading(text.heading.as_deref(), p)) {
            text.paragraphs.remove(0);
        }
    }
    out.retain(|(_, t)| !t.paragraphs.is_empty());
    part_drop_capitals(&mut out, &capitals);
    out
}

/// The first word of a paragraph whose first letter has an element of its own, with nothing
/// between them, and could be a word by itself: "Iwas", but also "It".
fn drop_capital(p: ElementRef) -> Option<String> {
    let mut parts = p.text().filter(|t| !t.trim().is_empty());
    let capital = parts.next()?.trim_start();
    if !matches!(capital.trim_start_matches(OPENING), "I" | "A" | "O") {
        return None;
    }
    let word = first_word(parts.next()?);
    word.starts_with(char::is_alphabetic).then(|| format!("{capital}{word}"))
}

const OPENING: [char; 4] = ['\u{201c}', '\u{2018}', '"', '\''];

fn first_word(text: &str) -> &str {
    &text[..text.find(|c| !is_word_char(c)).unwrap_or(text.len())]
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || matches!(c, '\'' | '\u{2019}')
}

/// Puts back the space some volumes lose after a drop capital. The markup of "I was" and "It was"
/// is the same, so the rest of the volume tells: "was" is a word in it and "iwas" is not.
fn part_drop_capitals(chapters: &mut [(String, ChapterText)], capitals: &HashSet<String>) {
    if capitals.is_empty() {
        return;
    }
    let start = |p: &str| capitals.iter().find(|c| p.strip_prefix(c.as_str()).is_some_and(|rest| !rest.starts_with(is_word_char))).cloned();
    let mut words = HashSet::new();
    for p in chapters.iter().flat_map(|(_, t)| &t.paragraphs) {
        let rest = start(p).map_or(p.as_str(), |c| &p[c.len()..]);
        words.extend(rest.split(|c| !is_word_char(c)).filter(|w| !w.is_empty()).map(str::to_lowercase));
    }
    for p in chapters.iter_mut().flat_map(|(_, t)| &mut t.paragraphs) {
        let Some(joined) = start(p) else { continue };
        let word = joined.trim_start_matches(OPENING);
        // The capital is one of I, A, O: one byte. Counted before lowering the case, which can change the length.
        let after_capital = joined.len() - word.len() + 1;
        let word = word.to_lowercase();
        if !words.contains(&word) && words.contains(&word[1..]) {
            p.insert(after_capital, ' ');
        }
    }
}

fn append(text: &mut ChapterText, section: ElementRef) {
    let more = extract(section, &[]);
    match (&text.heading, more.heading) {
        (None, Some(h)) if text.paragraphs.is_empty() => text.heading = Some(h),
        (_, Some(h)) => text.paragraphs.push(h),
        _ => {}
    }
    text.paragraphs.extend(more.paragraphs);
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Lnori;

impl NovelSource for Lnori {
    fn id(&self) -> &'static str {
        "lnori"
    }

    fn language(&self) -> &'static str {
        "en"
    }

    fn valid_novel_id(&self, id: &str) -> bool {
        valid_novel_id(id)
    }

    fn valid_chapter_id(&self, id: &str) -> bool {
        valid_chapter_id(id)
    }

    async fn find(&self, query: &NovelQuery) -> Result<Option<SourceNovel>> {
        let cards = library().await?;
        let novel = |c: &Card| SourceNovel { source_novel_id: c.id.clone(), title: c.title.clone() };
        if let Some(card) = cards.iter().find(|c| c.anilist_id == Some(query.anilist_id)) {
            return Ok(Some(novel(card)));
        }
        // A card with another AniList id is another work, whatever its title.
        let open: Vec<SourceNovel> = cards.iter().filter(|c| c.anilist_id.is_none()).map(novel).collect();
        Ok(query.pick(&open).into_iter().next())
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>> {
        let wanted: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
        Ok(library()
            .await?
            .iter()
            .filter(|c| wanted.iter().all(|w| c.title.to_lowercase().contains(w)))
            .take(MAX_CANDIDATES)
            .map(|c| SourceNovel { source_novel_id: c.id.clone(), title: c.title.clone() })
            .collect())
    }

    async fn chapters(&self, source_novel_id: &str, known: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>> {
        if !valid_novel_id(source_novel_id) {
            bail!("invalid LNORI novel id");
        }
        let books = parse_books(&get(&format!("/series/{source_novel_id}")).await?);
        if books.is_empty() {
            bail!("LNORI series page lists no volumes");
        }
        let mut out = Vec::new();
        // The pacer spaces the starts; the answers may overlap.
        let mut volumes = Vec::new();
        for book in books {
            let prefix = format!("{}/", book.path);
            let kept: Vec<SourceNovelChapter> =
                known.iter().filter(|c| c.source_chapter_id.starts_with(&prefix)).cloned().collect();
            volumes.push(tauri::async_runtime::spawn(async move {
                if !kept.is_empty() {
                    return Ok(kept);
                }
                let url = format!("{BASE}/book/{}", book.path);
                let head = send_text_until(SITE, &PACER, || CLIENT.get(&url), "<main").await?;
                anyhow::Ok(volume_chapters(&book, &head))
            }));
        }
        for volume in volumes {
            out.extend(volume.await.map_err(|e| anyhow!("LNORI volume: {e}"))??);
        }
        for (i, chapter) in out.iter_mut().enumerate() {
            chapter.number = (i + 1).to_string();
        }
        Ok(out)
    }

    async fn text(&self, source_chapter_id: &str) -> Result<Vec<NamedText>> {
        if !valid_chapter_id(source_chapter_id) {
            bail!("invalid LNORI chapter id");
        }
        let (book, page) = source_chapter_id.rsplit_once('/').ok_or_else(|| anyhow!("invalid LNORI chapter id"))?;
        let html = get(&format!("/book/{book}")).await?;
        let mut texts = parse_book(&html);
        let Some(at) = texts.iter().position(|(p, _)| p == page) else {
            return Err(status_error(reqwest::StatusCode::NOT_FOUND, "this LNORI chapter has no text (404)".into()));
        };
        texts.swap(0, at);
        Ok(texts.into_iter().map(|(p, t)| (format!("{book}/{p}"), t)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARY: &str = include_str!("../../tests/fixtures/novel_lnori_library.html");
    const SERIES: &str = include_str!("../../tests/fixtures/novel_lnori_series.html");
    const BOOK: &str = include_str!("../../tests/fixtures/novel_lnori_book.html");

    #[test]
    fn the_catalogue_gives_ids_titles_and_anilist_links() {
        let cards = parse_library(LIBRARY);
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[0].id, "3343/re-zero-starting-life-in-another-world");
        assert_eq!(cards[0].anilist_id, Some(85737));
        assert_eq!(cards[2].title, "Heroine? Saint? No, I'm an All-Works Maid");
        assert_eq!(cards[2].anilist_id, None);
    }

    #[test]
    fn the_series_page_lists_volumes_in_order_with_their_number() {
        let books = parse_books(SERIES);
        assert_eq!(books.len(), 3);
        assert_eq!(books[0].path, "12020/mushoku-tensei-jobless-reincarnation-vol-1");
        assert_eq!(books[2].volume.as_deref(), Some("4.5"));
        assert_eq!(volume_number("Echo"), None);
        assert_eq!(volume_number("Last Round Arthurs, Vol. 5: Once King"), Some("5".into()));
    }

    #[test]
    fn a_volume_lists_its_story_pages_only() {
        let book = Book { path: "12020/m-vol-1".into(), volume: Some("1".into()) };
        let head = BOOK.split("<main").next().unwrap();
        let rows = volume_chapters(&book, head);
        let titles: Vec<&str> = rows.iter().filter_map(|c| c.title.as_deref()).collect();
        assert_eq!(titles, ["Prologue", "Chapter 1: Is This Another World?", "Afterword"]);
        assert_eq!(rows[0].source_chapter_id, "12020/m-vol-1/page04");
        assert!(valid_chapter_id(&rows[0].source_chapter_id));
    }

    #[test]
    fn an_entry_runs_to_the_next_one_and_drops_the_repeated_title() {
        let texts = parse_book(BOOK);
        let ids: Vec<&str> = texts.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(ids, ["page04", "page05", "page07"]);
        let (_, prologue) = &texts[0];
        assert_eq!(prologue.heading.as_deref(), Some("Prologue"));
        assert_eq!(prologue.paragraphs, ["I was a thirty-four-year-old man.", "That was the end of it."]);
        let (_, one) = &texts[1];
        assert_eq!(one.heading.as_deref(), Some("Chapter 1: Is This Another World?"));
        // page06 is not in the contents: it continues page05.
        assert_eq!(one.paragraphs, ["First page.", "Second page."]);
    }

    #[test]
    fn a_drop_capital_is_parted_only_from_another_word() {
        let texts = parse_book(include_str!("../../tests/fixtures/novel_lnori_dropcap.html"));
        let first: Vec<&str> = texts.iter().map(|(_, t)| t.paragraphs[0].as_str()).collect();
        assert_eq!(
            first,
            [
                "I was late for the lighthouse.",
                "I WAS STILL LATE.",
                "It was raining on the pier.",
                "\u{201c}A boat!\u{201d} she said.",
                "After the storm, nothing moved.",
                "The lamp went out.",
                "I\u{2019}m the keeper now.",
                "Inkwells do not float.",
                "I had the key.",
            ]
        );
    }

    #[test]
    fn ids_are_checked_before_any_request() {
        assert!(valid_novel_id("3336/mushoku-tensei"));
        assert!(!valid_novel_id("3336"));
        assert!(!valid_novel_id("../x"));
        assert!(!valid_chapter_id("3336/mushoku-tensei"));
        assert!(!valid_chapter_id("1/a/b/../c"));
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_mushoku_tensei() {
        let s = Lnori;
        let n = s.find(&NovelQuery::new(85470, vec![])).await.unwrap().expect("found");
        let start = Instant::now();
        let ch = s.chapters(&n.source_novel_id, &[]).await.unwrap();
        println!("{n:?} {} chapters in {:?}", ch.len(), start.elapsed());
        let t = s.text(&ch[1].source_chapter_id).await.unwrap();
        println!("{} chapters in one answer; {:?} {:?}", t.len(), t[0].1.heading, &t[0].1.paragraphs[..3]);
        assert!(ch.len() > 200);
    }
}
