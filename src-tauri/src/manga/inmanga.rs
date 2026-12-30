//! InManga (https://inmanga.com): Spanish, mostly Japanese manga.
//!
//! Search is a form `POST /manga/getMangasConsultResult` (cards linking to
//! `/ver/manga/<Name>/<uuid>`), the chapter list `GET /chapter/getall?mangaIdentification=<uuid>`
//! (JSON inside a JSON string) and the page list `GET /chapter/chapterIndexControls?identification=`,
//! whose `img.ImageContainer` ids are the images' names on the CDN. No `Referer` is needed.
//!
//! An image's address needs the series too, so a chapter id is `<series uuid>/<chapter uuid>`.

use anyhow::{anyhow, bail, Result};
use scraper::{Html, Selector};
use serde::Deserialize;

use super::http::{Pace, Site};
use super::source::{Candidate, MangaSource, PageList, SourceChapter};

const SITE: &str = "https://inmanga.com";
const IMAGES: &str = "https://cdn1.intomanga.com/i/m";

static HTTP: Site = Site::new("InManga");

fn valid_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b) || b == b'-')
}

/// Whether `id` is a series id this adapter would accept.
pub(crate) fn validate_series_id(id: &str) -> Result<()> {
    if valid_uuid(id) { Ok(()) } else { bail!("invalid InManga id: {id:?}") }
}

fn parse_search(html: &str) -> Vec<Candidate> {
    let doc = Html::parse_fragment(html);
    let card = Selector::parse("a.manga-result[href]").expect("static selector");
    let heading = Selector::parse("h4.ellipsed-text").expect("static selector");
    doc.select(&card)
        .filter_map(|a| {
            let id = a.value().attr("href")?.rsplit('/').next()?.to_ascii_lowercase();
            let title = a.select(&heading).next()?.text().collect::<String>().trim().to_string();
            (valid_uuid(&id) && !title.is_empty()).then(|| Candidate { id, title, ..Default::default() })
        })
        .collect()
}

#[derive(Debug, Deserialize)]
struct Wrapper {
    data: String,
}

#[derive(Debug, Deserialize)]
struct Chapters {
    #[serde(default)]
    result: Vec<Chapter>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Chapter {
    identification: String,
    number: f64,
    #[serde(default)]
    pages_count: Option<i64>,
    #[serde(default)]
    registration_date: Option<String>,
}

fn parse_chapters(json: &str, series: &str) -> Result<Vec<SourceChapter>> {
    let bad = |e| anyhow!("bad InManga chapters: {e}");
    let inner: Wrapper = serde_json::from_str(json).map_err(bad)?;
    let mut list = serde_json::from_str::<Chapters>(&inner.data).map_err(bad)?.result;
    list.sort_by(|a, b| a.number.total_cmp(&b.number));
    list.dedup_by(|a, b| a.number == b.number);
    Ok(list
        .into_iter()
        .filter_map(|c| {
            let id = c.identification.to_ascii_lowercase();
            valid_uuid(&id).then(|| SourceChapter {
                source_chapter_id: format!("{series}/{id}"),
                number: format!("{}", c.number),
                language: "es".to_string(),
                group_name: None,
                external_url: None,
                // No zone given; only used for ordering and "new" badges.
                published_at: c
                    .registration_date
                    .and_then(|d| chrono::NaiveDateTime::parse_from_str(&d, "%Y-%m-%dT%H:%M:%S%.f").ok())
                    .map(|d| d.and_utc().timestamp()),
                pages: c.pages_count.unwrap_or(0).max(0),
            })
        })
        .collect())
}

fn parse_pages(html: &str, series: &str, chapter: &str) -> Vec<String> {
    let doc = Html::parse_document(html);
    let img = Selector::parse("img.ImageContainer[data-pagenumber]").expect("static selector");
    let mut pages: Vec<(u32, String)> = doc
        .select(&img)
        .filter_map(|i| {
            let id = i.value().attr("id")?.to_ascii_lowercase();
            let page = i.value().attr("data-pagenumber")?.parse().ok()?;
            valid_uuid(&id).then(|| (page, format!("{IMAGES}/{series}/c/{chapter}/o/{id}.jpg")))
        })
        .collect();
    pages.sort_by_key(|(page, _)| *page);
    pages.into_iter().map(|(_, url)| url).collect()
}

#[derive(Debug, Default, Clone, Copy)]
pub struct InManga;

impl MangaSource for InManga {
    fn id(&self) -> &'static str {
        "inmanga"
    }

    fn language(&self) -> Option<&'static str> {
        Some("es")
    }

    fn validate_id(&self, id: &str) -> Result<()> {
        validate_series_id(id)
    }

    async fn candidates(&self, query: &str) -> Result<Vec<Candidate>> {
        let url = format!("{SITE}/manga/getMangasConsultResult");
        let form = [
            ("filter[generes][]", "-1"),
            ("filter[queryString]", query),
            ("filter[skip]", "0"),
            ("filter[take]", "10"),
            ("filter[sortby]", "1"),
            ("filter[broadcastStatus]", "0"),
            ("filter[onlyFavorites]", "false"),
            ("d", ""),
        ];
        let reply = HTTP.send(Pace::Background, "search", |c| c.post(&url).form(&form)).await?;
        Ok(parse_search(&HTTP.body(reply, "search")?))
    }

    async fn chapters(&self, source_manga_id: &str, languages: &[String]) -> Result<Vec<SourceChapter>> {
        validate_series_id(source_manga_id)?;
        if !languages.is_empty() && !languages.iter().any(|l| l.eq_ignore_ascii_case("es")) {
            return Ok(Vec::new());
        }
        let url = format!("{SITE}/chapter/getall?mangaIdentification={source_manga_id}");
        parse_chapters(&HTTP.get(Pace::Background, "chapters", &url).await?, source_manga_id)
    }

    async fn pages(&self, source_chapter_id: &str) -> Result<PageList> {
        let (series, chapter) = source_chapter_id
            .split_once('/')
            .filter(|(s, c)| valid_uuid(s) && valid_uuid(c))
            .ok_or_else(|| anyhow!("invalid InManga chapter id"))?;
        let url = format!("{SITE}/chapter/chapterIndexControls?identification={chapter}");
        let html = HTTP.get(Pace::Reader, "pages", &url).await?;
        Ok(PageList { urls: parse_pages(&html, series, chapter) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERIES: &str = "81459b12-bd95-476e-a078-186e91ca6786";
    const CHAPTER: &str = "8246239e-4354-4879-ad56-df95f3e0f2b1";

    #[test]
    fn search_reads_cards() {
        let html = format!(
            r#"<a href="/ver/manga/Chainsaw-Man/{SERIES}" class="manga-result col-md-4"><h4 class="m0 list-group-item ellipsed-text"><em></em> Chainsaw Man</h4><h4 class="mb0"><span>Finalizado</span></h4></a>
            <a href="/ver/manga/Bad/nope" class="manga-result"><h4 class="ellipsed-text">Bad</h4></a>"#
        );
        let found = parse_search(&html);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), found[0].title.as_str()), (SERIES, "Chainsaw Man"));
    }

    #[test]
    fn chapters_come_sorted_with_the_series_in_their_id() {
        let json = r#"{"data":"{\"success\":true,\"result\":[{\"PagesCount\":14,\"Number\":10.50,\"RegistrationDate\":\"2016-08-01T21:38:10.0459418\",\"Identification\":\"8246239E-4354-4879-AD56-DF95F3E0F2B1\"},{\"PagesCount\":56,\"Number\":1.00,\"RegistrationDate\":null,\"Identification\":\"8D23D3D6-7C59-4223-BFBC-6F87AA8259DD\"}]}"}"#;
        let ch = parse_chapters(json, SERIES).unwrap();
        let numbers: Vec<&str> = ch.iter().map(|c| c.number.as_str()).collect();
        assert_eq!(numbers, ["1", "10.5"]);
        assert_eq!(ch[1].source_chapter_id, format!("{SERIES}/{CHAPTER}"));
        assert_eq!((ch[1].pages, ch[1].published_at), (14, Some(1_470_087_490)));
        assert!(parse_chapters("<html>", SERIES).is_err());
    }

    #[test]
    fn pages_go_by_their_number() {
        let html = r#"<img id="f051b757-1f80-4d31-a53b-10c654368018" data-pagenumber="2" class="ImageContainer" />
            <img id="7685421a-3e1d-424a-8b70-0761e827cec2" data-pagenumber="1" class="ImageContainer" />
            <img id="logo" class="ImageContainer" data-pagenumber="3" />"#;
        assert_eq!(
            parse_pages(html, SERIES, CHAPTER),
            [
                format!("{IMAGES}/{SERIES}/c/{CHAPTER}/o/7685421a-3e1d-424a-8b70-0761e827cec2.jpg"),
                format!("{IMAGES}/{SERIES}/c/{CHAPTER}/o/f051b757-1f80-4d31-a53b-10c654368018.jpg"),
            ]
        );
    }

    #[tokio::test]
    async fn invalid_ids_error_without_request() {
        assert!(InManga.chapters("../x", &[]).await.is_err());
        assert!(InManga.pages(SERIES).await.is_err());
    }
}
