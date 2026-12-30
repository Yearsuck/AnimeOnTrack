//! Weeb Central (https://weebcentral.com): English, carries manhwa. Server-rendered htmx
//! fragments, no API and no token.
//!
//! Search is `GET /search/data?text=<q>&...` (a list of `article`s linking to
//! `/series/<ULID>/<Slug>`), the chapter list is the fragment `/series/<ULID>/full-chapter-list`
//! and the page images are the fragment `/chapters/<ULID>/images`. The image host answers
//! without a `Referer`. Hits go through
//! `title_match::pick`; the other names and the year are only on the series page.
//!
//! Only rows labelled `Chapter <number>` are read, or, in a series that has none, those of its
//! own word for it (`Episode 139`, `No. 12`, `# 7`). Rows such as `S2 - Chapter 32` (a season
//! counter that restarts at 1, so the number collides with another row) and `Prologue 16`
//! are skipped: a wrong number would put chapters under the wrong progress.

use anyhow::{bail, Result};
use scraper::{Html, Selector};

use super::http::{Pace, Site};
use super::kind::canonical_number;
use super::source::{Candidate, MangaSource, PageList, SourceChapter};
use crate::scraper_engine::is_safe_external_url;

const SITE: &str = "https://weebcentral.com";
const SERIES_PREFIX: &str = "https://weebcentral.com/series/";
const SEARCH_QUERY: &str = "sort=Best+Match&order=Descending&official=Any&display_mode=Minimal+Display";

static HTTP: Site = Site::new("Weeb Central");

/// A series or chapter id: a 26 character ULID.
fn valid_id(s: &str) -> bool {
    s.len() == 26 && s.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

/// Whether `id` is a series id this adapter would accept.
pub(crate) fn validate_series_id(id: &str) -> Result<()> {
    if valid_id(id) { Ok(()) } else { bail!("invalid Weeb Central id: {id:?}") }
}

/// Every `(series id, title)` of a search answer, in the site's order.
fn parse_search(html: &str) -> Vec<Candidate> {
    let doc = Html::parse_fragment(html);
    let article = Selector::parse("article").expect("static selector");
    let link = Selector::parse("a[href]").expect("static selector");
    let heading = Selector::parse("h2").expect("static selector");
    let fact = Selector::parse("section > div").expect("static selector");
    let mut out: Vec<Candidate> = Vec::new();
    for card in doc.select(&article) {
        let Some(href) = card.select(&link).find_map(|a| a.value().attr("href")) else { continue };
        let Some(rest) = href.strip_prefix(SERIES_PREFIX) else { continue };
        let id = rest.split('/').next().unwrap_or("");
        if !valid_id(id) || out.iter().any(|m| m.id == id) {
            continue;
        }
        let title = card
            .select(&heading)
            .next()
            .map(|h| h.text().collect::<String>().trim().to_string())
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        // "Manhwa", "2018" and the status, one `div` each.
        let facts: Vec<String> = card.select(&fact).map(|d| d.text().collect::<String>().trim().to_string()).collect();
        let year = facts.iter().find_map(|f| f.parse().ok().filter(|y| (1900..2100).contains(y)));
        let kind = facts.into_iter().find(|f| f.starts_with("Man") || f.contains("Novel"));
        out.push(Candidate { id: id.to_string(), title, kind, year, ..Default::default() });
    }
    out
}

/// Names, year and type from the series page: `li`s headed by a `strong` label.
fn parse_series(html: &str, id: &str) -> Option<Candidate> {
    let doc = Html::parse_document(html);
    let row = Selector::parse("li").expect("static selector");
    let label = Selector::parse("strong").expect("static selector");
    let name = Selector::parse("ul li").expect("static selector");
    let value = Selector::parse("span, a").expect("static selector");
    let heading = Selector::parse("h1").expect("static selector");
    let text = |e: scraper::ElementRef| e.text().collect::<String>().trim().to_string();
    let title = doc.select(&heading).map(text).find(|t| !t.is_empty())?;
    let mut out = Candidate { id: id.to_string(), title, ..Default::default() };
    for li in doc.select(&row) {
        let Some(head) = li.select(&label).next().map(text) else { continue };
        let first = || li.select(&value).next().map(text);
        if head.starts_with("Associated Name") {
            out.alt_titles = li.select(&name).map(text).filter(|t| !t.is_empty()).collect();
        } else if head.starts_with("Released") {
            out.year = first().and_then(|y| y.parse().ok());
        } else if head.starts_with("Type") {
            out.kind = first();
        }
    }
    Some(out)
}

/// Words that count something else than chapters.
const NOT_CHAPTERS: [&str; 6] = ["Volume", "Vol.", "Season", "Prologue", "Epilogue", "Special"];

/// `("Chapter", "350.5")` out of `Chapter 350.5`; `None` for anything longer or not numbered.
fn label_parts(label: &str) -> Option<(&str, String)> {
    let (word, n) = label.trim().split_once(' ')?;
    if NOT_CHAPTERS.contains(&word) || word.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let n = n.trim();
    let mut parts = n.splitn(2, '.');
    let whole = parts.next()?;
    let frac_ok = parts.next().is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()));
    (!whole.is_empty() && whole.bytes().all(|b| b.is_ascii_digit()) && frac_ok).then(|| (word, n.to_string()))
}

/// What this series calls a chapter: "Chapter" when it is used at all, else its commonest word.
fn chapter_word(labels: &[String]) -> String {
    let words: Vec<&str> = labels.iter().filter_map(|l| label_parts(l)).map(|(word, _)| word).collect();
    let count = |word: &str| words.iter().filter(|w| **w == word).count();
    let commonest = words.iter().copied().max_by_key(|word| count(word)).unwrap_or("Chapter");
    if words.contains(&"Chapter") { "Chapter" } else { commonest }.to_string()
}

/// One chapter per number, newest first as the site lists them.
fn parse_chapters(html: &str) -> Vec<SourceChapter> {
    let doc = Html::parse_fragment(html);
    let row = Selector::parse("a[href^=\"/chapters/\"]").expect("static selector");
    let label = Selector::parse("span.grow > span").expect("static selector");
    let time = Selector::parse("time[datetime]").expect("static selector");
    let text_of = |s: scraper::ElementRef| s.text().collect::<String>();
    let labels: Vec<String> = doc.select(&row).filter_map(|a| a.select(&label).next().map(text_of)).collect();
    let word = chapter_word(&labels);
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<SourceChapter> = Vec::new();
    for a in doc.select(&row) {
        let id = a.value().attr("href").and_then(|h| h.strip_prefix("/chapters/")).unwrap_or("");
        if !valid_id(id) {
            continue;
        }
        let Some(number) = a
            .select(&label)
            .next()
            .and_then(|s| label_parts(&text_of(s)).filter(|(w, _)| *w == word).map(|(_, n)| n))
        else {
            continue;
        };
        if !seen.insert(canonical_number(&number)) {
            continue;
        }
        let published_at = a
            .select(&time)
            .next()
            .and_then(|t| t.value().attr("datetime"))
            .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
            .map(|d| d.timestamp());
        out.push(SourceChapter {
            source_chapter_id: id.to_string(),
            number,
            language: "en".to_string(),
            group_name: None,
            external_url: None,
            published_at,
            pages: 0,
        });
    }
    out
}

fn parse_pages(html: &str) -> Vec<String> {
    let doc = Html::parse_fragment(html);
    let img = Selector::parse("#chapter-images img[src]").expect("static selector");
    doc.select(&img)
        .filter_map(|i| i.value().attr("src"))
        .filter(|u| u.starts_with("https://") && is_safe_external_url(u))
        .map(str::to_string)
        .collect()
}

/// The search finds nothing for a query with punctuation in it, whatever the title says:
/// hyphens and colons become spaces, and of a title cut by an apostrophe the longest run stays
/// ("A Returner's Magic Should Be Special" is found by "Magic Should Be Special").
fn plain_query(query: &str) -> String {
    let runs = query.split(['\'', '\u{2019}', '\u{2018}', '`']).enumerate().map(|(i, run)| {
        let spaced: String = run.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        let words: Vec<&str> = spaced.split_whitespace().collect();
        // The "s", "t" or "m" left by the apostrophe, and an article after it.
        let is_scrap = |w: &&&str| i > 0 && (w.len() == 1 || w.eq_ignore_ascii_case("the"));
        let skip = words.iter().take_while(is_scrap).count();
        words[skip.min(words.len().saturating_sub(1))..].join(" ")
    });
    runs.max_by_key(|run| run.chars().count()).unwrap_or_default()
}

fn search_url(query: &str) -> String {
    format!("{SITE}/search/data?text={}&{SEARCH_QUERY}", urlencoding::encode(&plain_query(query)))
}

#[derive(Debug, Default, Clone, Copy)]
pub struct WeebCentral;

// The image host (hot.planeptune.us) answers without a `Referer`.
impl MangaSource for WeebCentral {
    fn id(&self) -> &'static str {
        "weebcentral"
    }

    fn language(&self) -> Option<&'static str> {
        Some("en")
    }

    fn validate_id(&self, id: &str) -> Result<()> {
        validate_series_id(id)
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        Ok(parse_search(&HTTP.get(Pace::Background, "search", &search_url(query)).await?))
    }

    async fn describe(&self, source_manga_id: &str) -> Result<Option<Candidate>> {
        validate_series_id(source_manga_id)?;
        let html = HTTP.get(Pace::Background, "series", &format!("{SITE}/series/{source_manga_id}")).await?;
        Ok(parse_series(&html, source_manga_id))
    }

    async fn chapters(
        &self,
        source_manga_id: &str,
        languages: &[String],
    ) -> Result<Vec<SourceChapter>> {
        if !valid_id(source_manga_id) {
            bail!("invalid Weeb Central manga id");
        }
        if !languages.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case("en")) {
            return Ok(Vec::new());
        }
        let html = HTTP.get(Pace::Background, "chapters", &format!("{SITE}/series/{source_manga_id}/full-chapter-list")).await?;
        Ok(parse_chapters(&html))
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        if !valid_id(source_chapter_id) {
            bail!("invalid Weeb Central chapter id");
        }
        let html = HTTP.get(Pace::Reader, "pages", &format!("{SITE}/chapters/{source_chapter_id}/images")).await?;
        Ok(PageList { urls: parse_pages(&html) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEARCH: &str = include_str!("../../tests/fixtures/weebcentral_search.html");
    const LIST: &str = include_str!("../../tests/fixtures/weebcentral_chapter_list.html");
    const IMAGES: &str = include_str!("../../tests/fixtures/weebcentral_chapter_images.html");

    #[test]
    fn search_reads_ids_and_titles() {
        let found = parse_search(SEARCH);
        let pairs: Vec<(&str, &str)> =
            found.iter().map(|m| (m.id.as_str(), m.title.as_str())).collect();
        assert_eq!(
            pairs,
            [
                ("01J76XYCPSY3C4BNPBRY8JMCBE", "Solo Leveling"),
                ("01J76XYEJVJ5H6AXPYWS4G0CFV", "Solo Leveling (Volume)"),
                ("01J76XYHERFDX1V9X4A032QT6B", "Solo Leveling: Ragnarok"),
            ]
        );
        assert!(parse_search("<div role=\"alert\">No results</div>").is_empty());
    }

    #[test]
    fn the_series_page_gives_other_names_year_and_type() {
        let html = r#"<h1 class="x">Solo Leveling</h1><ul><li><strong>Author(s): </strong><span><a>GEE</a></span></li>
            <li><strong>Type: </strong><a href="/x">Manhwa</a></li><li><strong>Released: </strong><span>2018</span></li>
            <li><strong>Associated Name(s)</strong><ul class="list-disc"><li>Only I level up</li></ul></li></ul>"#;
        let c = parse_series(html, "ID").unwrap();
        assert_eq!((c.title.as_str(), c.year, c.kind.as_deref()), ("Solo Leveling", Some(2018), Some("Manhwa")));
        assert_eq!(c.alt_titles, ["Only I level up"]);
    }

    #[test]
    fn chapters_read_plain_chapter_rows_only() {
        let ch = parse_chapters(LIST);
        let nums: Vec<&str> = ch.iter().map(|c| c.number.as_str()).collect();
        assert_eq!(nums, ["200", "199", "198", "350.5"], "season rows and prologues are skipped");
        assert_eq!(ch[0].source_chapter_id, "01J76XZ666GREP4DQDKEP1YDZG");
        assert_eq!(ch[0].language, "en");
        assert_eq!(ch[0].published_at, Some(1_725_728_655));
        assert_eq!(ch[0].group_name, None);
    }

    #[test]
    fn rows_that_differ_only_in_number_format_count_once() {
        let row = |id: &str, n: &str| {
            format!(r#"<a href="/chapters/{id}"><span class="grow"><span>Chapter {n}</span></span></a>"#)
        };
        let html = format!(
            "{}{}",
            row("01J76XYCPSY3C4BNPBRY8JMCBE", "12"),
            row("01J76XYEJVJ5H6AXPYWS4G0CFV", "12.0")
        );
        let parsed = parse_chapters(&html);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].source_chapter_id, "01J76XYCPSY3C4BNPBRY8JMCBE");
    }

    #[test]
    fn queries_lose_their_punctuation() {
        assert_eq!(plain_query("Kaguya-sama: Love is War"), "Kaguya sama Love is War");
        assert_eq!(plain_query("A Returner's Magic Should Be Special"), "Magic Should Be Special");
        assert_eq!(plain_query("I\u{2019}m the Max-Level Newbie"), "Max Level Newbie");
        assert_eq!(plain_query("Solo Leveling"), "Solo Leveling");
    }

    #[test]
    fn labels_need_a_plain_number() {
        let number = |label| label_parts(label).map(|(_, n)| n);
        assert_eq!(number(" Chapter 12 "), Some("12".into()));
        assert_eq!(number("Chapter 12.5"), Some("12.5".into()));
        for bad in ["S2 - Chapter 12", "Chapter 12.5.1", "Chapter 12.", "Prologue 3", "Volume 3", "Chapter ", "Chapter"] {
            assert_eq!(number(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_series_with_its_own_word_for_chapters_is_read_too() {
        let word = |labels: &[&str]| chapter_word(&labels.iter().map(|l| l.to_string()).collect::<Vec<_>>());
        assert_eq!(word(&["Episode 2", "Episode 1", "Extra 1"]), "Episode");
        assert_eq!(word(&["Extra 2", "Extra 1", "Chapter 1"]), "Chapter");
        assert_eq!(word(&["S2 - Chapter 2"]), "Chapter");
        let html = r#"<a href="/chapters/01J76XZ98GRB6ERZ63PJWG3XRK"><span class="grow"><span>Episode 139.5</span></span></a>"#;
        assert_eq!(parse_chapters(html)[0].number, "139.5");
    }

    #[test]
    fn pages_are_the_chapter_images_in_order() {
        let urls = parse_pages(IMAGES);
        assert_eq!(urls.len(), 3);
        assert_eq!(urls[0], "https://hot.planeptune.us/manga/Solo-Leveling/0200-001.png");
        assert!(urls[2].ends_with("0200-003.png"));
        let unsafe_html = r#"<section id="chapter-images"><img src="http://a.com/1.jpg"><img src="https://127.0.0.1/2.jpg"><img src="/static/images/broken_image.jpg"></section>"#;
        assert!(parse_pages(unsafe_html).is_empty());
    }

    #[test]
    fn ids_are_ulids_and_images_need_no_referer() {
        assert!(valid_id("01J76XYCPSY3C4BNPBRY8JMCBE"));
        assert!(!valid_id("01J76XYCPSY3C4BNPBRY8JMCB"));
        assert!(!valid_id("01j76xycpsy3c4bnpbry8jmcbe"));
        assert!(!valid_id("../../../../etc/passwd/xxxx"));
        assert_eq!(WeebCentral.image_referer(), None);
        assert!(search_url("a b&c").contains("text=a%20b%20c&"));
    }

    #[tokio::test]
    async fn invalid_ids_error_without_request() {
        let s = WeebCentral;
        assert!(s.chapters("../x", &[]).await.is_err());
        assert!(s.pages("a/b").await.is_err());
        assert!(s.chapters("01J76XYCPSY3C4BNPBRY8JMCBE", &["es".to_string()]).await.unwrap().is_empty());
    }
}
