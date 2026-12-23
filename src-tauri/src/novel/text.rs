//! Chapter HTML to plain paragraphs. Only text survives: tags, attributes, scripts,
//! styles, images and tables are all dropped, so what reaches the WebView cannot run
//! anything or fetch anything.

use scraper::{ElementRef, Node};

use super::source::ChapterText;

/// Most characters a chapter keeps (a whole light-novel volume on one wiki page fits).
pub const MAX_CHARS: usize = 600_000;
/// Most paragraphs a chapter keeps.
pub const MAX_PARAGRAPHS: usize = 20_000;

/// Elements whose whole subtree is dropped.
const SKIPPED: &[&str] = &[
    "script", "style", "noscript", "iframe", "object", "embed", "svg", "canvas", "form", "input", "button",
    "select", "textarea", "img", "picture", "video", "audio", "figure", "table", "nav", "aside", "head",
    "template", "link", "meta",
];
/// Elements that end the current paragraph.
const BLOCKS: &[&str] = &[
    "p", "div", "li", "ul", "ol", "dl", "dt", "dd", "blockquote", "pre", "section", "article", "tr", "hr",
    "h1", "h2", "h3", "h4", "h5", "h6", "center",
];
/// Class names that mark chrome or noise (MediaWiki and the like) on any site.
const SKIPPED_CLASSES: &[&str] =
    &["thumb", "gallery", "reference", "mw-editsection", "toc", "noprint", "navbox", "references"];

#[derive(Default)]
struct Collector {
    blocks: Vec<(bool, String)>,
    current: String,
    heading: bool,
    chars: usize,
    done: bool,
}

impl Collector {
    fn flush(&mut self) {
        let text = collapse(&self.current);
        self.current.clear();
        if text.is_empty() {
            return;
        }
        self.chars += text.chars().count();
        self.blocks.push((self.heading, text));
        if self.chars >= MAX_CHARS || self.blocks.len() >= MAX_PARAGRAPHS {
            self.done = true;
        }
    }
}

/// Trim and turn every run of whitespace (non-breaking spaces too) into one space.
pub fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_hidden(el: &scraper::node::Element, extra_classes: &[&str]) -> bool {
    if el.attr("hidden").is_some() || el.attr("aria-hidden") == Some("true") {
        return true;
    }
    if let Some(style) = el.attr("style") {
        let style: String = style.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        if style.contains("display:none") || style.contains("-9999px") || style.contains("visibility:hidden") {
            return true;
        }
    }
    el.classes().any(|c| SKIPPED_CLASSES.contains(&c))
        || extra_classes.iter().any(|set| !set.is_empty() && set.split('.').all(|c| el.classes().any(|k| k == c)))
}

/// Deepest element nesting followed (deeper subtrees are dropped, not recursed into).
const MAX_DEPTH: usize = 256;

fn walk(el: ElementRef, out: &mut Collector, extra_classes: &[&str], depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for child in el.children() {
        if out.done {
            return;
        }
        match child.value() {
            Node::Text(t) => out.current.push_str(t),
            Node::Element(e) => {
                let name = e.name();
                if SKIPPED.contains(&name) || is_hidden(e, extra_classes) {
                    continue;
                }
                let Some(child_el) = ElementRef::wrap(child) else { continue };
                if name == "br" {
                    out.flush();
                } else if BLOCKS.contains(&name) {
                    out.flush();
                    let was = out.heading;
                    out.heading = name.len() == 2 && name.starts_with('h') && name != "hr";
                    walk(child_el, out, extra_classes, depth + 1);
                    out.flush();
                    out.heading = was;
                } else {
                    walk(child_el, out, extra_classes, depth + 1);
                }
            }
            _ => {}
        }
    }
}

/// The text under `root` as paragraphs. A heading that opens the text becomes `heading`;
/// later headings stay as ordinary paragraphs. `extra_classes` are site-specific class
/// names to drop (hidden anti-copy markup).
pub fn extract(root: ElementRef, extra_classes: &[&str]) -> ChapterText {
    let mut out = Collector::default();
    walk(root, &mut out, extra_classes, 0);
    out.flush();
    let mut blocks = out.blocks.into_iter();
    let mut text = ChapterText::default();
    let mut first = true;
    for (is_heading, block) in blocks.by_ref() {
        if first && is_heading {
            text.heading = Some(block);
        } else {
            text.paragraphs.push(block);
        }
        first = false;
    }
    text
}

/// The class sets that a page's own CSS hides off-screen (`left: -9999px`): sites plant
/// text in them to poison copying. A set is the classes of one compound selector joined by
/// `.` (`p.a.b` gives `a.b`); an element is hidden only when it has all of them.
pub fn hidden_classes(html: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(pos) = html[from..].find("-9999px") {
        let at = from + pos;
        from = at + 1;
        // Only a declaration of `left` counts.
        let Some(open) = html[..at].rfind('{') else { continue };
        let body: String = html[open..at].chars().filter(|c| !c.is_whitespace()).collect();
        let Some(prefix) = body.strip_suffix("left:") else { continue };
        if !(prefix.ends_with('{') || prefix.ends_with(';')) {
            continue;
        }
        let before = &html[..open];
        let start = before.rfind('}').map_or(0, |i| i + 1);
        for selector in before[start..].split(',') {
            // Only the last compound selector (the element hidden) counts; `.a .b` hides `b`.
            let last = selector.split(|c: char| c.is_whitespace() || c == '>' || c == '+' || c == '~').rfind(|p| !p.is_empty());
            let Some(last) = last else { continue };
            let names: Vec<String> = last
                .split('.')
                .skip(1)
                .map(|part| part.chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect::<String>())
                .filter(|n| !n.is_empty())
                .collect();
            // `p.a.b` hides only an element that has both classes: one entry, joined by '.'.
            let set = names.join(".");
            if !set.is_empty() && !found.contains(&set) {
                found.push(set);
            }
        }
    }
    found
}

/// Pages of a book that hold no story text.
pub fn is_front_matter(title: &str) -> bool {
    let t = title.to_lowercase();
    const WHOLE: &[&str] = &["cover", "insert", "inserts", "contents", "toc", "credits", "map", "maps", "navigation"];
    const PART: &[&str] = &[
        "color insert", "illustration", "title page", "copyright", "table of contents", "gallery", "newsletter",
        "about the author", "color page", "start of content", "landmarks",
    ];
    WHOLE.contains(&t.as_str()) || PART.iter().any(|w| t.contains(w))
}

/// `paragraph` is the heading again, whole or its "Chapter 1:" part.
pub fn repeats_heading(heading: Option<&str>, paragraph: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let (Some(heading), p) = (heading.map(plain), plain(paragraph)) else { return false };
    paragraph.chars().count() <= 200 && (p.is_empty() || heading == p || (p.len() > 3 && heading.starts_with(&p)) || (p.len() > 5 && heading.ends_with(&p)))
}

/// "Volume 4.5" and "Vol. 4.5: Title" give "4.5".
pub fn volume_number(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    let at = lower.rfind("vol")?;
    let rest = lower[at..].trim_start_matches(|c: char| c.is_alphabetic() || c == '.' || c.is_whitespace());
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let digits = digits.trim_end_matches('.');
    (!digits.is_empty()).then(|| digits.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use scraper::Html;

    fn run(html: &str) -> ChapterText {
        let doc = Html::parse_fragment(html);
        extract(doc.root_element(), &[])
    }

    #[test]
    fn only_text_survives() {
        let t = run(r#"<h2>Title</h2><p>One <b>bold</b>  &amp; <a href="http://x">link</a></p><script>evil()</script>
            <img src="http://evil/x.png"><p style="display:none">hidden</p><p>Two<br>three</p><table><tr><td>nav</td></tr></table>"#);
        assert_eq!(t.heading.as_deref(), Some("Title"));
        assert_eq!(t.paragraphs, ["One bold & link", "Two", "three"]);
    }

    #[test]
    fn whitespace_and_nbsp_collapse_and_empties_go() {
        let t = run("<p>a\u{a0}\u{a0} b\n\tc</p><p>  </p><p><br></p>");
        assert_eq!(t.paragraphs, ["a b c"]);
        assert_eq!(t.heading, None);
    }

    #[test]
    fn a_later_heading_stays_a_paragraph_and_wiki_chrome_is_dropped() {
        let t = run(r#"<p>first</p><h3>Part 2</h3><p>x<sup class="reference">[1]</sup></p><div class="thumb">caption</div>"#);
        assert_eq!(t.heading, None);
        assert_eq!(t.paragraphs, ["first", "Part 2", "x"]);
    }

    #[test]
    fn a_class_hidden_by_the_page_css_is_found_and_dropped() {
        let css = "<style>.Zzz   {\n position: absolute;\n left: -9999px;\n }</style>";
        let names = hidden_classes(css);
        assert_eq!(names, ["Zzz"]);
        let doc = Html::parse_fragment(r#"<p>real</p><p class="Zzz">poison</p>"#);
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        assert_eq!(extract(doc.root_element(), &refs).paragraphs, ["real"]);
    }

    #[test]
    fn descendant_selectors_hide_only_the_last_class_and_tag_qualified_ones_count() {
        assert_eq!(hidden_classes(".a .b{left:-9999px}"), ["b"]);
        assert_eq!(hidden_classes("p.Zzz { position:absolute; left: -9999px; }"), ["Zzz"]);
        assert_eq!(hidden_classes(".x{top:0}.y{margin-left:-9999px}"), Vec::<String>::new());
        let doc = Html::parse_fragment(r#"<p>real</p><p class="Zzz">poison</p>"#);
        assert_eq!(extract(doc.root_element(), &["Zzz"]).paragraphs, ["real"]);
    }

    #[test]
    fn a_compound_selector_hides_only_elements_with_all_its_classes() {
        let sets = hidden_classes("p.a.b{left:-9999px}");
        assert_eq!(sets, ["a.b"]);
        let doc = Html::parse_fragment(r#"<p class="a">keep a</p><p class="b">keep b</p><p class="a b">poison</p>"#);
        let refs: Vec<&str> = sets.iter().map(String::as_str).collect();
        assert_eq!(extract(doc.root_element(), &refs).paragraphs, ["keep a", "keep b"]);
    }

    #[test]
    fn deep_nesting_does_not_overflow_the_stack() {
        let html = format!("<p>top</p>{}deep{}", "<div>".repeat(5000), "</div>".repeat(5000));
        let t = std::thread::Builder::new().stack_size(2 << 20).spawn(move || run(&html)).unwrap().join().unwrap();
        assert_eq!(t.paragraphs, ["top"]);
    }

    #[test]
    fn the_size_is_capped() {
        let long = format!("<p>{}</p>", "a".repeat(10)).repeat(MAX_PARAGRAPHS + 50);
        assert_eq!(run(&long).paragraphs.len(), MAX_PARAGRAPHS);
    }
}
