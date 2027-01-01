//! Devilnovels (https://devilnovels.com): a large Spanish WordPress site. Most of it is Chinese and
//! Korean, which AniList does not list, so few of its novels can be followed here.
//!
//! `GET /listado-de-novelas/` is the catalogue (`.pvc-page-title a`). The page `/<novel>/` loads its
//! chapters from `/wp-admin/`, off limits in `robots.txt`, and only links the first and the last
//! one. The list comes from the site's own index instead: `/sitemaps.xml` names about a hundred
//! `post-sitemap<n>.xml` files, newest first, with every chapter of every novel as
//! `/<section>/<chapter>/<post>/`. The site takes seconds to answer each, so [`Archive`] reads only
//! as many as a novel needs and keeps them. The section is not always the slug of the novel: the
//! links of its page tell. A chapter's text is in `article.dv-post-article`.
//!
//! A novel id is its slug, a chapter id `<section>/<chapter>/<post>`. Numbered by position.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use scraper::{ElementRef, Html, Selector};

use super::catalogue::{slug_ok, Cached};
use super::net::{build_client, send_text, Pacer};
use super::source::{ChapterText, NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter};
use super::text::{collapse, extract};

const BASE: &str = "https://devilnovels.com";
const SITE: &str = "Devilnovels";
/// Index files read at the same time.
const PARALLEL: usize = 6;
/// More files than this is not the index this code knows.
const MAX_INDEX_FILES: usize = 400;
/// What was read of the index is good for this long.
const INDEX_TTL: Duration = Duration::from_secs(12 * 60 * 60);
/// A chapter newer than the index makes it be read again, not more often than this.
const INDEX_MIN_AGE: Duration = Duration::from_secs(10 * 60);
/// The count on a novel's page and the posts in the index differ by a few.
const COUNT_SLACK: usize = 3;
/// Novels its `robots.txt` closes.
const CLOSED: [&str; 2] = ["i-shall-seal-the-heavens", "warlock-of-magus-world"];

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| build_client(SITE));
static PACER: Pacer = Pacer::new(Duration::from_millis(100));
static CATALOGUE: Cached<Vec<SourceNovel>> = Cached::new();
static ARCHIVE: tokio::sync::Mutex<Option<Archive>> = tokio::sync::Mutex::const_new(None);

/// The chapters of each section: post number and slug, as the index gives them.
type Index = HashMap<String, Vec<(u64, String)>>;

fn sel(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|e| panic!("bad selector {css}: {e}"))
}

/// `<section>/<chapter>/<post>`, as its three parts.
fn chapter_parts(id: &str) -> Option<(&str, &str, u64)> {
    let mut parts = id.split('/');
    let (section, chapter, post) = (parts.next()?, parts.next()?, parts.next()?);
    let digits = post.len() <= 10 && post.bytes().all(|b| b.is_ascii_digit());
    (parts.next().is_none() && slug_ok(section) && slug_ok(chapter) && digits)
        .then(|| Some((section, chapter, post.parse().ok()?)))?
}

/// The path of a link of this site, without slashes at the ends.
fn path_of(href: &str) -> Option<&str> {
    Some(href.strip_prefix(BASE)?.trim_matches('/')).filter(|p| !p.is_empty())
}

async fn get(path: &str) -> Result<String> {
    let url = format!("{BASE}{path}");
    send_text(SITE, &PACER, || CLIENT.get(&url)).await
}

fn parse_catalogue(html: &str) -> Vec<SourceNovel> {
    Html::parse_document(html)
        .select(&sel(".pvc-page-title a"))
        .filter_map(|a| {
            let slug = path_of(a.value().attr("href")?)?;
            let title = collapse(&a.text().collect::<String>());
            (slug_ok(slug) && !title.is_empty() && !CLOSED.iter().any(|c| slug.starts_with(c))).then(|| SourceNovel { source_novel_id: slug.into(), title })
        })
        .collect()
}

/// A file of the index. One that is gone says nothing about the novel, so it is a plain failure:
/// a "not found" would make the app forget the novel and its chapters.
async fn get_index(path: &str) -> Result<String> {
    get(path).await.map_err(|e| anyhow!("{SITE} index: {e:#}"))
}

async fn fetch_catalogue() -> Result<Vec<SourceNovel>> {
    let novels = parse_catalogue(&get("/listado-de-novelas/").await?);
    if novels.is_empty() {
        bail!("{SITE} catalogue is empty: the site changed");
    }
    Ok(novels)
}

fn locations(xml: &str) -> impl Iterator<Item = &str> {
    xml.split("<loc>").skip(1).filter_map(|rest| path_of(rest.split_once("</loc>")?.0.trim()))
}

fn index_files(xml: &str) -> Vec<String> {
    locations(xml).filter(|p| p.starts_with("post-sitemap") && p.ends_with(".xml")).map(|p| format!("/{p}")).collect()
}

fn add_to_index(index: &mut Index, xml: &str) {
    for (section, chapter, post) in locations(xml).filter_map(chapter_parts) {
        index.entry(section.to_string()).or_default().push((post, chapter.to_string()));
    }
}

/// The part of the index read so far. It stays when a request fails or the caller gives up
/// waiting, so the next try goes on from there.
struct Archive {
    since: Instant,
    files: Vec<String>,
    /// Files already in `index`, from the first.
    read: usize,
    index: Index,
}

impl Archive {
    async fn open() -> Result<Self> {
        let files = index_files(&get_index("/sitemaps.xml").await?);
        if files.is_empty() || files.len() > MAX_INDEX_FILES {
            bail!("{SITE} index has {} files: the site changed", files.len());
        }
        Ok(Self { since: Instant::now(), files, read: 0, index: Index::new() })
    }

    /// Reads the next few files. All of them or none: a missing one would drop chapters in silence.
    async fn read_more(&mut self) -> Result<()> {
        let next = self.files[self.read..].iter().take(PARALLEL).cloned();
        let mut running = tokio::task::JoinSet::new();
        for file in next {
            running.spawn(async move { get_index(&file).await });
        }
        let mut answers = Vec::new();
        while let Some(done) = running.join_next().await {
            answers.push(done??);
        }
        self.read += answers.len();
        for xml in &answers {
            add_to_index(&mut self.index, xml);
        }
        Ok(())
    }
}

/// What the page of a novel says about its chapters.
#[derive(Debug, PartialEq, Eq)]
struct NovelPage {
    /// The section its chapters are filed under.
    section: String,
    /// The post of every chapter it links: at least the first and the last.
    linked: Vec<u64>,
    total: usize,
}

impl NovelPage {
    fn parse(html: &str) -> Option<Self> {
        let doc = Html::parse_document(html);
        let links = sel("a[href]");
        let links: Vec<(&str, u64)> = doc
            .select(&links)
            .filter_map(|a| chapter_parts(path_of(a.value().attr("href")?)?))
            .map(|(section, _, post)| (section, post))
            .collect();
        let count = |section: &str| links.iter().filter(|(s, _)| *s == section).count();
        // The first one on a tie: "start reading" opens the page.
        let most = links.iter().map(|(s, _)| count(s)).max()?;
        let section = links.iter().map(|(s, _)| *s).find(|s| count(s) == most)?;
        let total = html.split_once("TOTAL_CH").and_then(|(_, rest)| {
            let digits: String =
                rest.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        });
        Some(Self {
            section: section.to_string(),
            linked: links.iter().filter(|(s, _)| *s == section).map(|(_, post)| *post).collect(),
            // Without the count, only the whole index will do.
            total: total.unwrap_or(usize::MAX),
        })
    }

    fn has_linked(&self, posts: &[(u64, String)]) -> bool {
        self.linked.iter().all(|post| posts.iter().any(|(p, _)| p == post))
    }

    /// Nothing is missing in `posts`.
    fn is_complete(&self, posts: &[(u64, String)]) -> bool {
        posts.len() >= self.total && self.has_linked(posts)
    }

    /// `known` is the list of last time and nothing came out since.
    fn is_unchanged(&self, known: &[(u64, String)]) -> bool {
        known.len().saturating_add(COUNT_SLACK) >= self.total && self.has_linked(known)
    }
}

/// What the index has of the section and, of `known`, what the index has not. A chapter that was
/// published again keeps its slug with a new post number: the one of the index counts.
fn together(known: &[(u64, String)], index: &Index, section: &str) -> Vec<(u64, String)> {
    let mut posts = index.get(section).cloned().unwrap_or_default();
    let listed = posts.len();
    for old in known {
        if !posts[..listed].iter().any(|p| p.0 == old.0 || p.1 == old.1) {
            posts.push(old.clone());
        }
    }
    posts.sort_by_key(|p| p.0);
    posts.dedup_by_key(|p| p.0);
    posts
}

async fn posts_of(page: &NovelPage, known: Vec<(u64, String)>) -> Result<Vec<(u64, String)>> {
    if page.is_unchanged(&known) {
        return Ok(known);
    }
    loop {
        // Taken again for each batch, so two novels take turns instead of one waiting for the other.
        let mut slot = ARCHIVE.lock().await;
        if slot.as_ref().is_none_or(|a| a.since.elapsed() > INDEX_TTL) {
            *slot = Some(Archive::open().await?);
        }
        let Some(archive) = slot.as_mut() else { continue };
        let posts = together(&known, &archive.index, &page.section);
        if page.is_complete(&posts) {
            return Ok(posts);
        }
        if archive.read < archive.files.len() {
            archive.read_more().await?;
        } else if !page.has_linked(&posts) && archive.since.elapsed() > INDEX_MIN_AGE {
            *slot = None;
        } else {
            // The whole index was read: what only `known` has was taken down.
            let listed = together(&[], &archive.index, &page.section);
            return Ok(if listed.is_empty() || !page.has_linked(&listed) { posts } else { listed });
        }
    }
}

/// How a slug names a kind of row, and how that reads.
const KINDS: [(&str, &str); 9] = [
    ("arco", "Arco"),
    ("capitulo", "Capítulo"),
    ("chapter", "Capítulo"),
    ("cap", "Capítulo"),
    ("prologo", "Prólogo"),
    ("epilogo", "Epílogo"),
    ("interludio", "Interludio"),
    ("historia", "Historia"),
    ("extra", "Extra"),
];

fn kind_name(word: &str) -> Option<&'static str> {
    KINDS.iter().find(|(kind, _)| *kind == word).map(|(_, name)| *name)
}

/// Rows that count something else: "apendice-1" is not chapter 1.
const ASIDES: [&str; 4] = ["apendice", "parte", "resumen", "linea"];

/// The arc and number in a chapter's slug: "re-zero-arco-5-capitulo-12" is (5, 12). A slug that
/// names no kind of row ("ultima-jefa-7") ends in its number; "interludio-1" is not chapter 1.
fn place(slug: &str) -> (Option<u32>, Option<u32>) {
    let words: Vec<&str> = slug.split(['-', '_']).collect();
    let after = |names: &[&str]| {
        words.windows(2).rev().find(|w| names.contains(&w[0])).and_then(|w| w[1].parse::<u32>().ok())
    };
    let bare = !words.iter().any(|w| kind_name(w).is_some() || ASIDES.contains(w));
    let number =
        after(&["capitulo", "chapter", "cap"]).or_else(|| words.last().filter(|_| bare)?.parse().ok());
    (after(&["arco"]), number)
}

/// Reading order. Posts are mostly published in it, but some novels went up backwards or have
/// chapters inserted later, so the numbers decide; a row without one (an interlude) stays after
/// the row of its arc it was published behind. A novel that goes back to chapter 1 without an arc
/// (a new volume) keeps the order of publication. The rules look only at what is already out, so
/// a new chapter does not move the ones before it.
fn in_reading_order(mut posts: Vec<(u64, String)>) -> Vec<(u64, String)> {
    posts.sort_unstable();
    posts.dedup_by_key(|p| p.0);
    let is_prologue = |slug: &str| slug.split(['-', '_']).any(|w| w == "prologo");
    // The one prologue of a novel opens it even if it was published last.
    let only_prologue = posts.iter().filter(|(_, slug)| is_prologue(slug)).count() == 1;
    let mut arc = 0;
    // The last number of each arc.
    let mut last: HashMap<u32, u32> = HashMap::new();
    let mut opened: HashMap<u32, bool> = HashMap::new();
    let mut keys = Vec::with_capacity(posts.len());
    for (_, slug) in &posts {
        let (named, number) = place(slug);
        if is_prologue(slug) && (named.is_some() || only_prologue) {
            keys.push((named.unwrap_or(0), 0));
            continue;
        }
        arc = named.unwrap_or(arc);
        if let Some(number) = number {
            // Chapter 1 again after a later one. "1 parte 2" right behind "1 parte 1" is not that.
            let past_one = opened.entry(arc).or_insert(false);
            if number == 1 && *past_one {
                return posts;
            }
            *past_one |= number > 1 && keys.contains(&(arc, 1));
            last.insert(arc, number);
        }
        keys.push((arc, last.get(&arc).copied().unwrap_or(0)));
    }
    let mut rows: Vec<((u32, u32), (u64, String))> = keys.into_iter().zip(posts).collect();
    rows.sort_by_key(|(key, _)| *key);
    rows.into_iter().map(|(_, post)| post).collect()
}

/// The index has no titles: "tdm-capitulo-12-la-huida" reads "Capítulo 12 la huida".
fn title_of(slug: &str) -> String {
    let words: Vec<&str> = slug.split(['-', '_']).filter(|w| !w.is_empty()).collect();
    let from = words.iter().position(|w| kind_name(w).is_some()).unwrap_or(0);
    words[from..].iter().map(|w| kind_name(w).unwrap_or(w)).collect::<Vec<_>>().join(" ")
}

fn chapters_of(section: &str, posts: Vec<(u64, String)>) -> Vec<SourceNovelChapter> {
    in_reading_order(posts)
        .into_iter()
        .enumerate()
        .map(|(i, (post, slug))| SourceNovelChapter {
            number: (i + 1).to_string(),
            title: Some(title_of(&slug)),
            source_chapter_id: format!("{section}/{slug}/{post}"),
            volume: None,
            published_at: None,
        })
        .collect()
}

fn parse_text(html: &str) -> Result<ChapterText> {
    let doc = Html::parse_document(html);
    let body = doc
        .select(&sel("article.dv-post-article"))
        .next()
        .ok_or_else(|| anyhow!("{SITE} chapter has no text"))?;
    let mut text = extract(body, &["dvam-ad-block"]);
    // A widget the site no longer draws.
    text.paragraphs.retain(|p| p != "[paypal-donation]");
    if text.paragraphs.is_empty() {
        bail!("{SITE} chapter text is empty");
    }
    // The box that asks for donations closes the article.
    if let Some(asks) = body.children().filter_map(ElementRef::wrap).filter(asks_for_money).last() {
        let asked = extract(asks, &[]);
        let lines: Vec<String> = asked.heading.into_iter().chain(asked.paragraphs).collect();
        if text.paragraphs.len() > lines.len() && text.paragraphs.ends_with(&lines) {
            text.paragraphs.truncate(text.paragraphs.len() - lines.len());
        }
    }
    let name = doc
        .select(&sel(r#"meta[property="og:title"]"#))
        .next()
        .and_then(|m| m.value().attr("content"))
        .map(|t| collapse(t.trim_end_matches("- Devilnovels")));
    if text.heading.is_none() {
        text.heading = name.filter(|t| !t.is_empty());
    }
    Ok(text)
}

fn asks_for_money(el: &ElementRef) -> bool {
    el.value().name() == "div" && el.select(&sel(r#"a[href*="paypal."], a[href*="patreon."]"#)).next().is_some()
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Devilnovels;

impl NovelSource for Devilnovels {
    fn id(&self) -> &'static str {
        "devilnovels"
    }

    fn language(&self) -> &'static str {
        "es"
    }

    fn valid_novel_id(&self, id: &str) -> bool {
        slug_ok(id)
    }

    fn valid_chapter_id(&self, id: &str) -> bool {
        chapter_parts(id).is_some()
    }

    async fn find(&self, query: &NovelQuery) -> Result<Option<SourceNovel>> {
        Ok(query.pick_known(self.id(), &CATALOGUE.get(fetch_catalogue).await?))
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>> {
        Ok(super::catalogue::search(self.id(), &CATALOGUE.get(fetch_catalogue).await?, query))
    }

    async fn chapters(&self, source_novel_id: &str, known: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>> {
        if !slug_ok(source_novel_id) {
            bail!("invalid {SITE} novel id");
        }
        let page = get(&format!("/{source_novel_id}/")).await?;
        let page = NovelPage::parse(&page).ok_or_else(|| anyhow!("{SITE} novel page links no chapter"))?;
        let known = known
            .iter()
            .filter_map(|c| chapter_parts(&c.source_chapter_id))
            .filter(|(section, ..)| *section == page.section)
            .map(|(_, slug, post)| (post, slug.to_string()))
            .collect();
        Ok(chapters_of(&page.section, posts_of(&page, known).await?))
    }

    async fn text(&self, source_chapter_id: &str) -> Result<Vec<NamedText>> {
        if chapter_parts(source_chapter_id).is_none() {
            bail!("invalid {SITE} chapter id");
        }
        let text = parse_text(&get(&format!("/{source_chapter_id}/")).await?)?;
        Ok(vec![(source_chapter_id.to_string(), text)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(slugs: &[&str]) -> Vec<String> {
        let posts = slugs.iter().enumerate().map(|(i, s)| (i as u64 + 1, s.to_string())).collect();
        in_reading_order(posts).into_iter().map(|(_, s)| s).collect()
    }

    #[test]
    fn chapters_come_in_reading_order_whatever_the_order_of_publication() {
        assert_eq!(order(&["nfb-capitulo-3", "nfb-capitulo-2", "nfb-capitulo-1", "nfb-capitulo-4"]),
            ["nfb-capitulo-1", "nfb-capitulo-2", "nfb-capitulo-3", "nfb-capitulo-4"]);
        // An interlude stays behind the chapter it came after; arcs start their numbers again.
        assert_eq!(order(&["re-arco-5-capitulo-1", "re-arco-5-interludio", "re-arco-5-capitulo-2", "re-arco-6-capitulo-1"]),
            ["re-arco-5-capitulo-1", "re-arco-5-interludio", "re-arco-5-capitulo-2", "re-arco-6-capitulo-1"]);
        assert_eq!(order(&["jefa-1", "jefa-3", "jefa-2"]), ["jefa-1", "jefa-2", "jefa-3"]);
        // "intermedio 1" is not chapter 1, and a prologue published last still opens the novel.
        assert_eq!(order(&["m-capitulo-85", "m-capitulo-intermedio-1", "m-capitulo-86", "m-prologo-parte-1"]),
            ["m-prologo-parte-1", "m-capitulo-85", "m-capitulo-intermedio-1", "m-capitulo-86"]);
        // Numbers that start again without an arc say nothing: publication decides.
        let restarts = ["a-capitulo-1", "b-capitulo-1", "c-capitulo-1", "d-capitulo-2", "e-capitulo-2"];
        assert_eq!(order(&restarts), restarts);
        let volumes = ["v1-capitulo-1", "v1-capitulo-2", "v1-capitulo-3", "v2-capitulo-1", "v2-capitulo-2"];
        for out in 1..=volumes.len() {
            assert_eq!(order(&volumes[..out]), volumes[..out], "a new chapter moves none before it");
        }
        // An appendix or a side story with its own numbers stays where it came out.
        let extras = ["t-capitulo-1", "t-capitulo-2", "t-apendice-1", "t-apendice-2", "t-capitulo-3", "otra-parte-1", "t-capitulo-4"];
        assert_eq!(order(&extras), extras);
        // An arc opens with its own rows, not beside the number the last one ended in.
        let arcs = ["re-arco-5-prologo", "re-arco-5-capitulo-1", "re-arco-5-capitulo-2", "re-arco-6-interludio", "re-arco-6-capitulo-1", "re-arco-6-capitulo-2"];
        assert_eq!(order(&arcs), arcs);
        assert_eq!(order(&["x-arco-1-capitulo-1", "x-arco-2-capitulo-1", "x-arco-2-prologo"]),
            ["x-arco-1-capitulo-1", "x-arco-2-prologo", "x-arco-2-capitulo-1"]);
    }

    #[test]
    fn a_slug_reads_as_a_title() {
        assert_eq!(title_of("tdm-capitulo-12-la-huida"), "Capítulo 12 la huida");
        assert_eq!(title_of("re-empezando-una-vida-arco-5-capitulo-1"), "Arco 5 Capítulo 1");
        assert_eq!(title_of("la-ultima-jefa-7"), "la ultima jefa 7");
    }

    #[test]
    fn the_index_files_chapters_by_section_and_skips_other_pages() {
        let xml = "<loc>https://devilnovels.com/</loc><loc>\nhttps://devilnovels.com/tdm/tdm-capitulo-1/10/</loc>\
            <loc>https://devilnovels.com/dmca/</loc><loc>https://otra.com/tdm/x/11/</loc>";
        let mut index = Index::new();
        add_to_index(&mut index, xml);
        assert_eq!(index, Index::from([("tdm".to_string(), vec![(10, "tdm-capitulo-1".to_string())])]));
        let files = "<loc>https://devilnovels.com/post-sitemap1.xml</loc><loc>https://devilnovels.com/page-sitemap1.xml</loc>";
        assert_eq!(index_files(files), ["/post-sitemap1.xml"]);
    }

    #[test]
    fn the_page_tells_the_section_when_it_is_not_the_slug() {
        let html = r#"<a href="https://devilnovels.com/dmca/">x</a><a href="https://devilnovels.com/mushoku-tensei/mt-1/5/">Empezar</a>
            <a href="https://devilnovels.com/mushoku-tensei/mt-2/6/">Último</a>"#;
        let page = NovelPage::parse(&format!("{html}<script>var TOTAL_CH  = 3;</script>")).unwrap();
        assert_eq!(page, NovelPage { section: "mushoku-tensei".into(), linked: vec![5, 6], total: 3 });
        assert_eq!(NovelPage::parse(html).unwrap().total, usize::MAX);
        assert_eq!(NovelPage::parse("<a href='/x'>x</a>"), None);
    }

    #[test]
    fn the_index_is_read_only_until_nothing_is_missing() {
        let posts = |ids: &[u64]| ids.iter().map(|p| (*p, format!("c-{p}"))).collect::<Vec<_>>();
        let page = NovelPage { section: "s".into(), linked: vec![1, 9], total: 4 };
        assert!(page.is_complete(&posts(&[1, 3, 5, 9])));
        assert!(!page.is_complete(&posts(&[1, 3, 9])), "one is missing");
        assert!(!page.is_complete(&posts(&[1, 3, 5, 7])), "the newest is missing");
        // The count of the page is a little off: the newest chapter decides.
        assert!(page.is_unchanged(&posts(&[1, 3, 9])));
        assert!(!page.is_unchanged(&posts(&[1, 3, 5, 7])) && !page.is_unchanged(&[]));
        let no_count = NovelPage { total: usize::MAX, ..page };
        assert!(!no_count.is_complete(&posts(&[1, 9])) && !no_count.is_unchanged(&posts(&[1, 9])));
        // What was known joins what the index has, and the index gives the slug.
        let index = Index::from([("s".to_string(), vec![(5, "new".to_string()), (9, "c-9".into())])]);
        assert_eq!(together(&posts(&[1, 5]), &index, "s"), [(1, "c-1".into()), (5, "new".into()), (9, "c-9".into())]);
        // Published again: same slug, another post.
        let index = Index::from([("s".to_string(), vec![(12, "c-5".to_string())])]);
        assert_eq!(together(&posts(&[1, 5]), &index, "s"), [(1, "c-1".into()), (12, "c-5".into())]);
    }

    #[test]
    fn the_novels_closed_to_robots_are_not_offered() {
        let html = r#"<h2 class="pvc-page-title"><a href="https://devilnovels.com/warlock-of-magus-world/">W</a></h2>
            <h2 class="pvc-page-title"><a href="https://devilnovels.com/the-death-mage/">D</a></h2>"#;
        assert_eq!(parse_catalogue(html).iter().map(|n| n.source_novel_id.as_str()).collect::<Vec<_>>(), ["the-death-mage"]);
    }

    #[test]
    fn a_chapter_loses_the_adverts_and_the_donation_box_only() {
        let html = r#"<meta property="og:title" content="Shadow Slave Capitulo 1 - Devilnovels">
            <article class="dv-post-article"><p>Uno</p><div class="dvam-ad-block"><p>Buenas chicos</p></div>
            <div style="border: 1px solid"><p>[Ventana del sistema]</p></div><p>Dos</p><p>[paypal-donation]</p>
            <div style="border: 2px solid #ddd"><h3>Cada Donación</h3><a href="https://www.paypal.com/donate">Donar</a><p>Gracias</p></div></article>"#;
        let t = parse_text(html).unwrap();
        assert_eq!(t.heading.as_deref(), Some("Shadow Slave Capitulo 1"));
        assert_eq!(t.paragraphs, ["Uno", "[Ventana del sistema]", "Dos"]);
        assert!(parse_text("<article class='dv-post-article'></article>").is_err());
    }

    #[test]
    fn ids_are_checked_before_any_request() {
        assert!(chapter_parts("a-b/c-d/12").is_some());
        for bad in ["a/b", "a/b/c", "a/b/1/2", "../b/1", "a/b/12345678901", "a/b/"] {
            assert!(chapter_parts(bad).is_none(), "{bad}");
        }
    }

    #[tokio::test]
    #[ignore = "live network"]
    async fn live_every_alias_reads() {
        let s = Devilnovels;
        let list = CATALOGUE.get(fetch_catalogue).await.unwrap();
        println!("{} novels", list.len());
        for slug in crate::novel::aliases::slugs("devilnovels") {
            assert!(list.iter().any(|n| n.source_novel_id == slug), "{slug} gone");
            let at = std::time::Instant::now();
            let ch = s.chapters(slug, &[]).await.unwrap();
            let took = at.elapsed();
            let again = std::time::Instant::now();
            assert_eq!(s.chapters(slug, &ch).await.unwrap().len(), ch.len());
            println!("{slug}: again in {:?}", again.elapsed());
            for c in [&ch[0], &ch[ch.len() / 2]] {
                let t = s.text(&c.source_chapter_id).await.unwrap();
                println!("{slug}: {} chapters in {took:?}, {:?} {:?} {} paragraphs, ends {:?}", ch.len(), c.title, t[0].1.heading,
                    t[0].1.paragraphs.len(), t[0].1.paragraphs.last());
            }
        }
    }
}
