//! The text of an EPUB: the ZIP container, the package file and its reading order. Only what
//! a book needs to be read as plain paragraphs; images, styles and fonts are never unpacked.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::io::Read;

use anyhow::{anyhow, bail, Context, Result};
use flate2::read::DeflateDecoder;
use scraper::{Html, Selector};

use super::source::{ChapterText, TextSection};
use super::text::{collapse, extract, is_front_matter, repeats_heading, MAX_CHARS};

/// Largest single text file unpacked (a whole volume in one file is about 1 MB).
const MAX_ENTRY_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 10_000;
/// And all of them together: a small file can unpack to far more than any book.
const MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
struct Entry {
    method: u16,
    packed: usize,
    offset: usize,
}

/// A ZIP archive in memory, read through its central directory.
struct Archive<'a> {
    bytes: &'a [u8],
    entries: HashMap<String, Entry>,
    /// Bytes that may still be unpacked.
    left: Cell<u64>,
}

fn le16(b: &[u8], at: usize) -> Result<usize> {
    let s = b.get(at..at + 2).ok_or_else(|| anyhow!("the EPUB is cut short"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]) as usize)
}

fn le32(b: &[u8], at: usize) -> Result<usize> {
    let s = b.get(at..at + 4).ok_or_else(|| anyhow!("the EPUB is cut short"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

impl<'a> Archive<'a> {
    fn open(bytes: &'a [u8]) -> Result<Self> {
        let from = bytes.len().saturating_sub(65_557);
        let end = bytes[from..]
            .windows(4)
            .rposition(|w| w == b"PK\x05\x06")
            .map(|i| from + i)
            .ok_or_else(|| anyhow!("not an EPUB, or an incomplete one"))?;
        let count = le16(bytes, end + 10)?.min(MAX_ENTRIES);
        let mut at = le32(bytes, end + 16)?;
        let mut entries = HashMap::new();
        for _ in 0..count {
            if bytes.get(at..at + 4) != Some(b"PK\x01\x02") {
                bail!("the EPUB's file list is damaged");
            }
            let (name_len, extra, comment) = (le16(bytes, at + 28)?, le16(bytes, at + 30)?, le16(bytes, at + 32)?);
            let name = bytes.get(at + 46..at + 46 + name_len).ok_or_else(|| anyhow!("the EPUB is cut short"))?;
            let entry =
                Entry { method: le16(bytes, at + 10)? as u16, packed: le32(bytes, at + 20)?, offset: le32(bytes, at + 42)? };
            entries.insert(String::from_utf8_lossy(name).into_owned(), entry);
            at += 46 + name_len + extra + comment;
        }
        Ok(Self { bytes, entries, left: Cell::new(MAX_TOTAL_BYTES) })
    }

    fn text(&self, name: &str) -> Result<String> {
        let entry = self.entries.get(name).ok_or_else(|| anyhow!("the EPUB has no {name}"))?;
        // The local header repeats the name and may have an extra field of another length.
        let data = entry.offset + 30 + le16(self.bytes, entry.offset + 26)? + le16(self.bytes, entry.offset + 28)?;
        let packed = self
            .bytes
            .get(data..data.saturating_add(entry.packed))
            .ok_or_else(|| anyhow!("the EPUB is cut short"))?;
        let limit = MAX_ENTRY_BYTES.min(self.left.get());
        if limit == 0 {
            bail!("the EPUB unpacks to far too much");
        }
        let mut out = Vec::new();
        match entry.method {
            0 => out.extend_from_slice(&packed[..packed.len().min(limit as usize)]),
            8 => {
                DeflateDecoder::new(packed).take(limit).read_to_end(&mut out).context("unpack the EPUB")?;
            }
            other => bail!("the EPUB uses compression {other}, which is not supported"),
        }
        self.left.set(self.left.get().saturating_sub(out.len() as u64));
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

fn sel(css: &str) -> Selector {
    Selector::parse(css).unwrap_or_else(|e| panic!("bad selector {css}: {e}"))
}

/// `href` (percent-encoded, relative to the folder of `base`) as an archive name.
fn resolve(base: &str, href: &str) -> String {
    let href = href.split('#').next().unwrap_or_default();
    let href = urlencoding::decode(href).map(|h| h.into_owned()).unwrap_or_else(|_| href.to_string());
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for part in href.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

struct Package {
    /// The text files, in reading order.
    spine: Vec<String>,
    /// Contents titles by file.
    titles: HashMap<String, String>,
}

fn read_package(zip: &Archive) -> Result<Package> {
    let container = Html::parse_fragment(&zip.text("META-INF/container.xml")?);
    let opf_name = container
        .select(&sel("rootfile"))
        .find_map(|r| r.value().attr("full-path"))
        .ok_or_else(|| anyhow!("the EPUB names no package file"))?
        .to_string();
    let opf = Html::parse_fragment(&zip.text(&opf_name)?);
    let mut files: HashMap<&str, String> = HashMap::new();
    let mut contents: Option<String> = None;
    for item in opf.select(&sel("item")) {
        let el = item.value();
        let (Some(id), Some(href)) = (el.attr("id"), el.attr("href")) else { continue };
        let name = resolve(&opf_name, href);
        let is_ncx = el.attr("media-type") == Some("application/x-dtbncx+xml");
        let is_nav = el.attr("properties").is_some_and(|p| p.split(' ').any(|w| w == "nav"));
        if is_ncx || (is_nav && contents.is_none()) {
            contents = Some(name.clone());
        }
        files.insert(id, name);
    }
    let spine = opf
        .select(&sel("itemref"))
        .filter(|r| r.value().attr("linear") != Some("no"))
        .filter_map(|r| files.get(r.value().attr("idref")?).cloned())
        .collect::<Vec<_>>();
    // A file named again and again would be unpacked and parsed again and again.
    let mut listed = HashSet::new();
    let spine = spine.into_iter().filter(|file| listed.insert(file.clone())).collect();
    let titles = contents.map(|name| read_titles(zip, &name)).unwrap_or_default();
    Ok(Package { spine, titles })
}

/// Titles from an NCX (`navLabel` before `content src`) or a navigation page (`nav a`).
fn read_titles(zip: &Archive, name: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(xml) = zip.text(name) else { return out };
    let doc = Html::parse_fragment(&xml);
    let mut label = String::new();
    for el in doc.select(&sel("navlabel, content, nav a")) {
        let (title, href) = match el.value().name() {
            "navlabel" => {
                label = collapse(&el.text().collect::<String>());
                continue;
            }
            "content" => (std::mem::take(&mut label), el.value().attr("src")),
            _ => (collapse(&el.text().collect::<String>()), el.value().attr("href")),
        };
        if let (Some(href), false) = (href, title.is_empty()) {
            out.entry(resolve(name, href)).or_insert(title);
        }
    }
    out
}

/// XHTML allows `<title/>` and `<script/>`, which an HTML parser reads as "everything after
/// this is inside": only the body is parsed, without self-closed scripts.
fn body_of(xhtml: &str) -> String {
    let body = xhtml.find("<body").map_or(xhtml, |at| &xhtml[at..]);
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(at) = rest.find("<script") {
        let Some(end) = rest[at..].find('>').map(|e| at + e) else { break };
        out.push_str(&rest[..at]);
        rest = if rest[..end].ends_with('/') {
            &rest[end + 1..]
        } else {
            rest[end..].find("</script>").map_or("", |e| &rest[end + e + 9..])
        };
    }
    out.push_str(rest);
    out
}

/// The whole book as one text, with a section per chapter of its table of contents.
pub fn read_book(bytes: &[u8]) -> Result<ChapterText> {
    let zip = Archive::open(bytes)?;
    let package = read_package(&zip)?;
    let mut book = ChapterText::default();
    let mut chars = 0;
    let mut skipping = false;
    for file in &package.spine {
        let title = package.titles.get(file);
        if let Some(title) = title {
            skipping = is_front_matter(title);
        }
        if skipping || chars >= MAX_CHARS {
            continue;
        }
        let Ok(xhtml) = zip.text(file) else { continue };
        let mut part = extract(Html::parse_fragment(&body_of(&xhtml)).root_element(), &[]);
        let heading = title.cloned().or(part.heading.clone());
        if let (Some(own), true) = (&part.heading, title.is_some()) {
            if !repeats_heading(title.map(String::as_str), own) {
                part.paragraphs.insert(0, own.clone());
            }
        }
        while part.paragraphs.first().is_some_and(|p| repeats_heading(heading.as_deref(), p)) {
            part.paragraphs.remove(0);
        }
        if part.paragraphs.is_empty() {
            continue;
        }
        if let Some(title) = heading {
            book.sections.push(TextSection { title, start: book.paragraphs.len() });
        }
        chars += part.paragraphs.iter().map(|p| p.chars().count()).sum::<usize>();
        book.paragraphs.append(&mut part.paragraphs);
    }
    if book.paragraphs.is_empty() {
        bail!("this volume has no text: it may be a scan");
    }
    Ok(book)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use flate2::write::DeflateEncoder;
    use std::io::Write;

    /// A ZIP with every file deflated.
    pub(crate) fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, content) in files {
            let mut enc = DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(content.as_bytes()).unwrap();
            let packed = enc.finish().unwrap();
            let offset = out.len() as u32;
            let sizes = [(packed.len() as u32).to_le_bytes(), (content.len() as u32).to_le_bytes()].concat();
            let lens = |extra: u16| [(name.len() as u16).to_le_bytes(), extra.to_le_bytes()].concat();
            out.extend(b"PK\x03\x04\x14\0\0\0\x08\0\0\0\0\0\0\0\0\0");
            out.extend(&sizes);
            out.extend(lens(3));
            out.extend(name.as_bytes());
            out.extend(b"xyz");
            out.extend(&packed);
            directory.extend(b"PK\x01\x02\x14\0\x14\0\0\0\x08\0\0\0\0\0\0\0\0\0");
            directory.extend(&sizes);
            directory.extend(lens(0));
            directory.extend([0u8; 10]);
            directory.extend(offset.to_le_bytes());
            directory.extend(name.as_bytes());
        }
        let (start, len, n) = (out.len() as u32, directory.len() as u32, (files.len() as u16).to_le_bytes());
        out.extend(directory);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend([n, n].concat());
        out.extend(len.to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    pub(crate) fn sample() -> Vec<u8> {
        zip(&[
            ("META-INF/container.xml", r#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="x"/></rootfiles></container>"#),
            ("OEBPS/content.opf", r#"<package><manifest><item id="c" href="Text/cover.xhtml" media-type="application/xhtml+xml"/>
                <item id="a" href="Text/ch%201.xhtml" media-type="application/xhtml+xml"/><item id="b" href="Text/ch1b.xhtml" media-type="application/xhtml+xml"/>
                <item id="d" href="Text/ch2.xhtml" media-type="application/xhtml+xml"/><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/></manifest>
                <spine toc="ncx"><itemref idref="c"/><itemref idref="a"/><itemref idref="b"/><itemref idref="d"/></spine></package>"#),
            ("OEBPS/toc.ncx", r##"<ncx><docTitle><text>Book</text></docTitle><navMap><navPoint><navLabel><text>Color Inserts</text></navLabel><content src="Text/cover.xhtml"/></navPoint>
                <navPoint><navLabel><text>Chapter 1: The Start</text></navLabel><content src="Text/ch%201.xhtml#top"/></navPoint>
                <navPoint><navLabel><text>Chapter 2: The End</text></navLabel><content src="Text/ch2.xhtml"/></navPoint></navMap></ncx>"##),
            ("OEBPS/Text/cover.xhtml", "<html><body><p>Art by X</p></body></html>"),
            ("OEBPS/Text/ch 1.xhtml", "<html><head><title/><script src='x.js'/></head><body><h1>Chapter 1:</h1><p>The Start</p><p>One.</p></body></html>"),
            ("OEBPS/Text/ch1b.xhtml", "<html><head><title/></head><body><p>Still one.</p><script>evil()</script></body></html>"),
            ("OEBPS/Text/ch2.xhtml", "<html><body><p>Two.</p></body></html>"),
        ])
    }

    #[test]
    fn a_file_listed_twice_is_read_once_and_unpacking_has_a_limit() {
        let data = zip(&[
            ("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="c.opf"/></rootfiles></container>"#),
            ("c.opf", r#"<package><manifest><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="a"/></spine></package>"#),
            ("a.xhtml", "<html><body><p>One.</p></body></html>"),
        ]);
        assert_eq!(read_book(&data).unwrap().paragraphs, ["One."]);
        let archive = Archive::open(&data).unwrap();
        archive.left.set(5);
        assert_eq!(archive.text("a.xhtml").unwrap().len(), 5);
        assert!(archive.text("a.xhtml").is_err());
    }

    #[test]
    fn a_book_is_read_in_order_with_its_chapters_as_sections() {
        let book = read_book(&sample()).unwrap();
        assert_eq!(book.paragraphs, ["One.", "Still one.", "Two."]);
        let sections: Vec<(&str, usize)> = book.sections.iter().map(|s| (s.title.as_str(), s.start)).collect();
        assert_eq!(sections, [("Chapter 1: The Start", 0), ("Chapter 2: The End", 2)]);
    }

    #[test]
    fn a_damaged_file_is_an_error_not_a_panic() {
        let good = sample();
        assert!(read_book(b"").is_err());
        assert!(read_book(b"<html>not a book</html>").is_err());
        assert!(read_book(&good[..good.len() / 2]).is_err());
        for at in (0..good.len()).step_by(7) {
            let mut bad = good.clone();
            bad[at] ^= 0xff;
            let _ = read_book(&bad);
        }
    }

    #[test]
    fn names_resolve_against_the_package_folder() {
        assert_eq!(resolve("OEBPS/content.opf", "Text/a%20b.html#x"), "OEBPS/Text/a b.html");
        assert_eq!(resolve("OEBPS/nav/toc.ncx", "../Text/a.html"), "OEBPS/Text/a.html");
        assert_eq!(resolve("content.opf", "a.html"), "a.html");
    }
}
