//! Saitou Translations (https://saitoutl.com): Spanish fan translations of Japanese light novels.
//!
//! `GET /buscar` is the catalogue (`a.obra`, `.obra__titulo`); its searches (`/buscar?…`) are off
//! limits in `robots.txt`, so titles are compared here. What that page leaves out comes from the
//! sitemap, by slug. `GET /novela/<slug>` lists every chapter (`a.cap`) under its volume
//! (`details.vol`), and `GET /novela/<slug>/capitulo-<n>` has the text in `.lector__texto`.
//! The titles are translated: [`super::aliases`] says which AniList novel each one is.
//!
//! A novel id is the slug, a chapter id `<slug>/capitulo-<n>`. Rows that only hold pictures are
//! left out, so chapters are numbered by position.

use std::sync::LazyLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use scraper::{ElementRef, Html, Selector};

use super::catalogue::{slug_ok, Cached};
use super::net::{build_client, send_text, Pacer};
use super::source::{
    status_error, ChapterText, NamedText, NovelQuery, NovelSource, SourceNovel, SourceNovelChapter,
};
use super::text::{collapse, extract, volume_number};

const BASE: &str = "https://saitoutl.com";
const SITE: &str = "Saitou Translations";

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| build_client(SITE));
static PACER: Pacer = Pacer::new(Duration::from_millis(500));
static CATALOGUE: Cached<Vec<SourceNovel>> = Cached::new();

fn sel(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|e| panic!("bad selector {css}: {e}"))
}

fn text_of(el: ElementRef) -> String {
    collapse(&el.text().collect::<String>())
}

pub(crate) fn valid_chapter_id(id: &str) -> bool {
    id.split_once('/').is_some_and(|(novel, chapter)| {
        let number = chapter.strip_prefix("capitulo-").unwrap_or_default();
        slug_ok(novel) && !number.is_empty() && number.len() <= 6 && number.bytes().all(|b| b.is_ascii_digit())
    })
}

async fn get(path: &str) -> Result<String> {
    let url = format!("{BASE}{path}");
    send_text(SITE, &PACER, || CLIENT.get(&url)).await
}

fn parse_catalogue(html: &str) -> Vec<SourceNovel> {
    let title = sel(".obra__titulo");
    Html::parse_document(html)
        .select(&sel("a.obra"))
        .filter_map(|a| {
            let slug = a.value().attr("href")?.strip_prefix("/novela/")?;
            let title = text_of(a.select(&title).next()?);
            (slug_ok(slug) && !title.is_empty()).then(|| SourceNovel { source_novel_id: slug.into(), title })
        })
        .collect()
}

/// The slugs of the novel pages of the sitemap (chapters are one level deeper).
fn parse_sitemap(xml: &str) -> Vec<String> {
    let prefix = format!("<loc>{BASE}/novela/");
    xml.split(prefix.as_str())
        .skip(1)
        .filter_map(|rest| rest.split_once("</loc>"))
        .map(|(slug, _)| slug)
        .filter(|slug| slug_ok(slug))
        .map(str::to_string)
        .collect()
}

async fn fetch_catalogue() -> Result<Vec<SourceNovel>> {
    let mut novels = parse_catalogue(&get("/buscar").await?);
    for slug in parse_sitemap(&get("/sitemap.xml").await?) {
        if !novels.iter().any(|n| n.source_novel_id == slug) {
            let title = slug.replace('-', " ");
            novels.push(SourceNovel { source_novel_id: slug, title });
        }
    }
    if novels.is_empty() {
        bail!("{SITE} catalogue is empty: the site changed");
    }
    Ok(novels)
}

/// Rows with pictures and no text to read.
fn only_pictures(title: &str) -> bool {
    let title = title.to_lowercase();
    title.contains("ilustraci") || title == "portada" || title.starts_with("galería") || title.starts_with("galeria")
}

fn parse_chapters(slug: &str, html: &str) -> Vec<SourceNovelChapter> {
    let (number, title) = (sel(".vol__num"), sel(".cap__titulo"));
    let doc = Html::parse_document(html);
    let mut rows: Vec<SourceNovelChapter> = Vec::new();
    for a in doc.select(&sel("a.cap")) {
        let Some(id) = a.value().attr("href").and_then(|h| h.strip_prefix("/novela/")) else { continue };
        let title = a.select(&title).next().map(text_of).unwrap_or_default();
        if !valid_chapter_id(id)
            || !id.starts_with(&format!("{slug}/"))
            || only_pictures(&title)
            || rows.iter().any(|c| c.source_chapter_id == id)
        {
            continue;
        }
        let volume = a
            .ancestors()
            .filter_map(ElementRef::wrap)
            .find(|e| e.value().name() == "details")
            .and_then(|v| v.select(&number).next())
            .and_then(|n| volume_number(&format!("vol {}", text_of(n))));
        rows.push(SourceNovelChapter {
            source_chapter_id: id.to_string(),
            number: (rows.len() + 1).to_string(),
            title: Some(title).filter(|t| !t.is_empty()),
            volume,
            published_at: None,
        });
    }
    rows
}

fn parse_text(html: &str) -> Result<ChapterText> {
    let doc = Html::parse_document(html);
    let body =
        doc.select(&sel(".lector__texto")).next().ok_or_else(|| anyhow!("{SITE} chapter has no text"))?;
    let mut text = extract(body, &[]);
    if text.paragraphs.is_empty() {
        return Err(status_error(reqwest::StatusCode::NOT_FOUND, format!("{SITE} chapter holds only pictures")));
    }
    if let Some(title) = doc.select(&sel(".lector__titulo")).next().map(text_of).filter(|t| !t.is_empty()) {
        // A heading inside the text opens it, under the title of the chapter.
        if let Some(inner) = text.heading.replace(title) {
            if Some(&inner) != text.heading.as_ref() {
                text.paragraphs.insert(0, inner);
            }
        }
    }
    Ok(text)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Saitou;

impl NovelSource for Saitou {
    fn id(&self) -> &'static str {
        "saitou"
    }

    fn language(&self) -> &'static str {
        "es"
    }

    fn valid_novel_id(&self, id: &str) -> bool {
        slug_ok(id)
    }

    fn valid_chapter_id(&self, id: &str) -> bool {
        valid_chapter_id(id)
    }

    async fn find(&self, query: &NovelQuery) -> Result<Option<SourceNovel>> {
        Ok(query.pick_known(self.id(), &CATALOGUE.get(fetch_catalogue).await?))
    }

    async fn search(&self, query: &str) -> Result<Vec<SourceNovel>> {
        Ok(super::catalogue::search(self.id(), &CATALOGUE.get(fetch_catalogue).await?, query))
    }

    async fn chapters(&self, source_novel_id: &str, _: &[SourceNovelChapter]) -> Result<Vec<SourceNovelChapter>> {
        if !slug_ok(source_novel_id) {
            bail!("invalid {SITE} novel id");
        }
        Ok(parse_chapters(source_novel_id, &get(&format!("/novela/{source_novel_id}")).await?))
    }

    async fn text(&self, source_chapter_id: &str) -> Result<Vec<NamedText>> {
        if !valid_chapter_id(source_chapter_id) {
            bail!("invalid {SITE} chapter id");
        }
        let text = parse_text(&get(&format!("/novela/{source_chapter_id}")).await?)?;
        Ok(vec![(source_chapter_id.to_string(), text)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOVEL: &str = r#"<details class="vol" open=""><summary class="vol__cab"><span class="vol__num">1</span>
        <strong>Volumen 1</strong></summary>
        <a class="cap" href="/novela/spy/capitulo-1"><span class="cap__num">1</span><span class="cap__titulo">Ilustraciones</span></a>
        <a class="cap" href="/novela/spy/capitulo-2"><span class="cap__num">2</span><span class="cap__titulo">Prólogo: Asignación</span></a>
        <a class="cap" href="/novela/otra/capitulo-9"><span class="cap__titulo">De otra novela</span></a></details>
        <details class="vol"><summary><span class="vol__num">4.5</span></summary>
        <a class="cap" href="/novela/spy/capitulo-10"><span class="cap__titulo">Capítulo 1</span></a>
        <a class="cap" href="/novela/spy/capitulo-10"><span class="cap__titulo">Repetido</span></a></details>"#;

    #[test]
    fn chapters_keep_their_volume_and_picture_rows_are_left_out() {
        let rows = parse_chapters("spy", NOVEL);
        let got: Vec<_> = rows
            .iter()
            .map(|c| (c.source_chapter_id.as_str(), c.number.as_str(), c.title.as_deref().unwrap(), c.volume.as_deref().unwrap()))
            .collect();
        assert_eq!(got, [("spy/capitulo-2", "1", "Prólogo: Asignación", "1"), ("spy/capitulo-10", "2", "Capítulo 1", "4.5")]);
    }

    #[test]
    fn the_catalogue_reads_titles_and_the_sitemap_only_novel_pages() {
        let html = r#"<a class="obra" href="/novela/spy"><h3 class="obra__titulo">Spy  Classroom</h3></a>
            <a class="obra" href="/a/grupo"><h3 class="obra__titulo">Grupo</h3></a>"#;
        assert_eq!(parse_catalogue(html), [SourceNovel { source_novel_id: "spy".into(), title: "Spy Classroom".into() }]);
        let xml = "<loc>https://saitoutl.com/novela/a-b</loc><loc>https://saitoutl.com/novela/a-b/capitulo-1</loc><loc>https://saitoutl.com/tops</loc>";
        assert_eq!(parse_sitemap(xml), ["a-b"]);
    }

    #[test]
    fn a_chapter_keeps_its_title_and_the_heading_inside_and_pictures_are_not_text() {
        let html = r#"<h1 class="lector__titulo">Prólogo</h1><div class="lector__texto"><h2>Parte 1</h2><p>Uno <em>dos</em></p><img src="x"></div>"#;
        let t = parse_text(html).unwrap();
        assert_eq!((t.heading.as_deref(), t.paragraphs), (Some("Prólogo"), vec!["Parte 1".to_string(), "Uno dos".into()]));
        assert!(parse_text(r#"<div class="lector__texto"><img src="x"></div>"#).is_err());
        assert!(parse_text("<p>otra cosa</p>").is_err());
    }

    #[test]
    fn ids_are_checked_before_any_request() {
        assert!(valid_chapter_id("spy-classroom/capitulo-12"));
        for bad in ["spy", "spy/capitulo-", "spy/capitulo-1a", "spy/otro-1", "../capitulo-1", "a/b/capitulo-1"] {
            assert!(!valid_chapter_id(bad), "{bad}");
        }
    }

    /// Every alias still exists, and each of those novels gives a list and a readable text.
    #[tokio::test]
    #[ignore = "live network"]
    async fn live_every_alias_reads() {
        let s = Saitou;
        let list = CATALOGUE.get(fetch_catalogue).await.unwrap();
        println!("{} novels", list.len());
        let mut bad = Vec::new();
        for slug in crate::novel::aliases::slugs("saitou") {
            if !list.iter().any(|n| n.source_novel_id == slug) {
                bad.push(format!("{slug}: gone"));
                continue;
            }
            let ch = s.chapters(slug, &[]).await.unwrap();
            let mid = &ch[ch.len() / 2];
            match s.text(&mid.source_chapter_id).await {
                Ok(t) => println!("{slug}: {} chapters, {:?} {} paragraphs", ch.len(), mid.title, t[0].1.paragraphs.len()),
                Err(e) => bad.push(format!("{slug} {:?}: {e}", mid.source_chapter_id)),
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
