//! Renders a parsed page as HTML (D120).
//!
//! The output follows the reference renderer of `CommonMark`, so the
//! specification examples compare byte for byte. The wiki mode adds wiki
//! links, footnotes and tables, and refuses links to unsafe schemes.

use std::collections::HashMap;
use std::fmt::Write as _;

use wiki_markdown::{Align, Block, Document, Inline, ListKind};

/// How to render a page.
#[derive(Clone, Copy, Debug)]
pub struct Render<'a> {
    /// Write raw HTML as it is. Only the `CommonMark` mode sets this.
    pub raw_html: bool,
    /// Drop links and images whose scheme is not `http`, `https` or
    /// `mailto`, and keep their text.
    pub safe_links: bool,
    /// The wiki pages that do not exist. Links to them get the class `new`.
    pub missing: Option<&'a [String]>,
    /// Give each heading an anchor (D243), and mark links to other sites
    /// with the class `external`.
    pub anchors: bool,
}

/// A heading of a page, for the contents list (D216).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// The heading level, from 1 to 6.
    pub level: u8,
    /// The `id` of the heading. Spaces become underscores, and a repeated
    /// heading gets `_2`, `_3` and so on.
    pub anchor: String,
    /// The text of the heading, with no markup.
    pub text: String,
}

/// A rendered document, in parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// The text of the page.
    pub body: String,
    /// The list of footnotes, or nothing.
    pub notes: String,
    /// The headings, in order.
    pub sections: Vec<Section>,
}

/// Renders a document as one string, the notes after the text.
#[must_use]
pub fn to_html(doc: &Document, render: Render<'_>) -> String {
    let parts = to_parts(doc, render);
    parts.body + &parts.notes
}

/// Renders a document in parts.
#[must_use]
pub fn to_parts(doc: &Document, render: Render<'_>) -> Parts {
    let mut w = Writer {
        out: String::new(),
        render,
        notes: Vec::new(),
        note_refs: HashMap::new(),
        defs: doc
            .footnotes
            .iter()
            .map(|f| (f.label.as_str(), &f.blocks))
            .collect(),
        sections: Vec::new(),
    };
    w.blocks(&doc.blocks, false);
    let body = std::mem::take(&mut w.out);
    w.footnotes();
    Parts {
        body,
        notes: w.out,
        sections: w.sections,
    }
}

struct Writer<'a> {
    out: String,
    render: Render<'a>,
    sections: Vec<Section>,
    /// Footnote labels in the order of their numbers.
    notes: Vec<String>,
    /// For each label: its number and how many references it has.
    note_refs: HashMap<String, (usize, usize)>,
    defs: HashMap<&'a str, &'a Vec<Block>>,
}

impl Writer<'_> {
    fn cr(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with('\n') {
            self.out.push('\n');
        }
    }

    fn esc(&mut self, s: &str) {
        escape(s, &mut self.out);
    }

    fn blocks(&mut self, blocks: &[Block], tight: bool) {
        for b in blocks {
            self.block(b, tight);
        }
    }

    fn block(&mut self, b: &Block, tight: bool) {
        match b {
            Block::Paragraph(inl) => {
                if tight {
                    self.inlines(inl);
                } else {
                    self.cr();
                    self.out.push_str("<p>");
                    self.inlines(inl);
                    self.out.push_str("</p>");
                    self.cr();
                }
            }
            Block::Heading { level, content } => {
                self.cr();
                if self.render.anchors {
                    let anchor = self.anchor(*level, content);
                    let _ = write!(self.out, "<h{level} id=\"");
                    self.esc(&anchor);
                    self.out.push_str("\">");
                } else {
                    let _ = write!(self.out, "<h{level}>");
                }
                self.inlines(content);
                let _ = write!(self.out, "</h{level}>");
                self.cr();
            }
            Block::ThematicBreak => {
                self.cr();
                self.out.push_str("<hr />");
                self.cr();
            }
            Block::CodeBlock { info, literal } => {
                self.cr();
                self.out.push_str("<pre><code");
                if let Some(lang) = info.split_whitespace().next() {
                    self.out.push_str(" class=\"language-");
                    self.esc(lang);
                    self.out.push('"');
                }
                self.out.push('>');
                self.esc(literal);
                self.out.push_str("</code></pre>");
                self.cr();
            }
            Block::HtmlBlock(html) => {
                self.cr();
                if self.render.raw_html {
                    self.out.push_str(html);
                } else {
                    self.esc(html);
                }
                self.cr();
            }
            Block::BlockQuote(inner) => {
                self.cr();
                self.out.push_str("<blockquote>");
                self.cr();
                self.blocks(inner, false);
                self.cr();
                self.out.push_str("</blockquote>");
                self.cr();
            }
            Block::List { kind, tight, items } => self.list(*kind, *tight, items),
            Block::Table {
                align,
                header,
                rows,
            } => self.table(align, header, rows),
        }
    }

    fn list(&mut self, kind: ListKind, tight: bool, items: &[Vec<Block>]) {
        let tag = match kind {
            ListKind::Bullet(_) => "ul",
            ListKind::Ordered { .. } => "ol",
        };
        self.cr();
        match kind {
            ListKind::Ordered { start, .. } if start != 1 => {
                let _ = write!(self.out, "<ol start=\"{start}\">");
            }
            _ => {
                let _ = write!(self.out, "<{tag}>");
            }
        }
        self.cr();
        for item in items {
            self.out.push_str("<li>");
            self.blocks(item, tight);
            self.out.push_str("</li>");
            self.cr();
        }
        self.cr();
        let _ = write!(self.out, "</{tag}>");
        self.cr();
    }

    fn table(&mut self, align: &[Align], header: &[Vec<Inline>], rows: &[Vec<Vec<Inline>>]) {
        self.cr();
        self.out.push_str("<table>\n<thead>\n");
        self.row("th", align, header);
        self.out.push_str("</thead>\n");
        if !rows.is_empty() {
            self.out.push_str("<tbody>\n");
            for row in rows {
                self.row("td", align, row);
            }
            self.out.push_str("</tbody>\n");
        }
        self.out.push_str("</table>\n");
    }

    fn row(&mut self, tag: &str, align: &[Align], cells: &[Vec<Inline>]) {
        self.out.push_str("<tr>\n");
        for (cell, a) in cells.iter().zip(align) {
            let style = match a {
                Align::None => "",
                Align::Left => " style=\"text-align: left\"",
                Align::Center => " style=\"text-align: center\"",
                Align::Right => " style=\"text-align: right\"",
            };
            let _ = write!(self.out, "<{tag}{style}>");
            self.inlines(cell);
            let _ = writeln!(self.out, "</{tag}>");
        }
        self.out.push_str("</tr>\n");
    }

    fn inlines(&mut self, inlines: &[Inline]) {
        for i in inlines {
            self.inline(i);
        }
    }

    fn inline(&mut self, i: &Inline) {
        match i {
            Inline::Text(t) => self.esc(t),
            Inline::SoftBreak => self.out.push('\n'),
            Inline::HardBreak => self.out.push_str("<br />\n"),
            Inline::Code(c) => {
                self.out.push_str("<code>");
                self.esc(c);
                self.out.push_str("</code>");
            }
            Inline::Html(h) => {
                if self.render.raw_html {
                    self.out.push_str(h);
                } else {
                    self.esc(h);
                }
            }
            Inline::Emphasis(c) => self.wrap("em", c),
            Inline::Strong(c) => self.wrap("strong", c),
            Inline::Link {
                destination,
                title,
                content,
            } => {
                if !self.allowed(destination) {
                    self.inlines(content);
                    return;
                }
                self.out.push_str("<a href=\"");
                self.esc(destination);
                self.out.push('"');
                if self.render.anchors && is_web(destination) {
                    self.out.push_str(" class=\"external\" rel=\"nofollow\"");
                }
                if !title.is_empty() {
                    self.out.push_str(" title=\"");
                    self.esc(title);
                    self.out.push('"');
                }
                self.out.push('>');
                self.inlines(content);
                self.out.push_str("</a>");
            }
            Inline::Image {
                destination,
                title,
                content,
            } => {
                if !self.allowed(destination) {
                    let mut alt = String::new();
                    plain(content, self.render.raw_html, &mut alt);
                    self.esc(&alt);
                    return;
                }
                self.out.push_str("<img src=\"");
                self.esc(destination);
                self.out.push_str("\" alt=\"");
                plain(content, self.render.raw_html, &mut self.out);
                self.out.push('"');
                if !title.is_empty() {
                    self.out.push_str(" title=\"");
                    self.esc(title);
                    self.out.push('"');
                }
                self.out.push_str(" />");
            }
            Inline::WikiLink {
                target,
                section,
                content,
            } => self.wiki_link(target, section.as_deref(), content),
            Inline::FootnoteRef(label) => self.note_ref(label),
        }
    }

    fn wrap(&mut self, tag: &str, content: &[Inline]) {
        let _ = write!(self.out, "<{tag}>");
        self.inlines(content);
        let _ = write!(self.out, "</{tag}>");
    }

    fn allowed(&self, url: &str) -> bool {
        !self.render.safe_links || safe_url(url)
    }

    /// Records a heading and returns its anchor. The first of two equal
    /// headings keeps the plain anchor, as wiki links to it expect.
    fn anchor(&mut self, level: u8, content: &[Inline]) -> String {
        let mut text = String::new();
        plain_text(content, &mut text);
        let base: String = text.split_whitespace().collect::<Vec<_>>().join("_");
        let base = if base.is_empty() {
            "section".to_owned()
        } else {
            base
        };
        let mut anchor = base.clone();
        let mut n = 1;
        while self.sections.iter().any(|s| s.anchor == anchor) {
            n += 1;
            anchor = format!("{base}_{n}");
        }
        self.sections.push(Section {
            level,
            anchor: anchor.clone(),
            text: text.split_whitespace().collect::<Vec<_>>().join(" "),
        });
        anchor
    }

    fn wiki_link(&mut self, target: &str, section: Option<&str>, content: &[Inline]) {
        let mut href = String::new();
        if !target.is_empty() {
            href.push_str("/wiki/");
            encode_segment(target, &mut href);
        }
        if let Some(s) = section {
            href.push('#');
            encode_segment(s, &mut href);
        }
        let missing = !target.is_empty()
            && self
                .render
                .missing
                .is_some_and(|m| m.iter().any(|t| t == target));
        self.out.push_str("<a href=\"");
        self.esc(&href);
        self.out.push('"');
        if missing {
            self.out.push_str(" class=\"new\"");
        }
        self.out.push('>');
        if content.is_empty() {
            let text = match section {
                Some(s) if target.is_empty() => s.to_owned(),
                Some(s) => format!("{target}#{s}"),
                None => target.to_owned(),
            };
            self.esc(&text);
        } else {
            self.inlines(content);
        }
        self.out.push_str("</a>");
    }

    fn note_ref(&mut self, label: &str) {
        let next = self.notes.len() + 1;
        let entry = self.note_refs.entry(label.to_owned()).or_insert((next, 0));
        entry.1 += 1;
        let (n, k) = *entry;
        if n == next {
            self.notes.push(label.to_owned());
        }
        let id = if k == 1 {
            format!("note-ref-{n}")
        } else {
            format!("note-ref-{n}-{k}")
        };
        let _ = write!(
            self.out,
            "<sup class=\"note-ref\"><a href=\"#note-{n}\" id=\"{id}\">{n}</a></sup>"
        );
    }

    /// Writes the list of footnotes. A note can cite another note, which
    /// then gets the next number, so the list grows while it is written.
    fn footnotes(&mut self) {
        if self.notes.is_empty() {
            return;
        }
        self.cr();
        self.out.push_str("<section class=\"notes\">\n<ol>\n");
        let mut i = 0;
        while let Some(label) = self.notes.get(i).cloned() {
            i += 1;
            let _ = writeln!(self.out, "<li id=\"note-{i}\">");
            if let Some(blocks) = self.defs.get(label.as_str()).copied() {
                self.blocks(blocks, false);
            }
            self.cr();
            let refs = self.note_refs.get(&label).map_or(0, |e| e.1);
            self.out.push_str("<p class=\"note-back\">");
            for k in 1..=refs {
                let id = if k == 1 {
                    format!("note-ref-{i}")
                } else {
                    format!("note-ref-{i}-{k}")
                };
                let text = if refs == 1 {
                    "Back to the text".to_owned()
                } else {
                    format!("Back to reference {k}")
                };
                if k > 1 {
                    self.out.push(' ');
                }
                let _ = write!(self.out, "<a href=\"#{id}\">{text}</a>");
            }
            self.out.push_str("</p>\n</li>\n");
        }
        self.out.push_str("</ol>\n</section>\n");
    }
}

/// Escapes text for HTML, as the reference renderer does.
fn escape(s: &str, out: &mut String) {
    let mut plain = 0;
    for (i, c) in s.char_indices() {
        let rep = match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            _ => continue,
        };
        out.push_str(&s[plain..i]);
        out.push_str(rep);
        plain = i + 1;
    }
    out.push_str(&s[plain..]);
}

/// Writes inline content as escaped plain text, for the `alt` of an image.
fn plain(inlines: &[Inline], raw_html: bool, out: &mut String) {
    for i in inlines {
        match i {
            Inline::Text(t) | Inline::Code(t) => escape(t, out),
            Inline::Html(h) => {
                if raw_html {
                    out.push_str(h);
                } else {
                    escape(h, out);
                }
            }
            Inline::SoftBreak | Inline::HardBreak => out.push('\n'),
            Inline::Emphasis(c)
            | Inline::Strong(c)
            | Inline::Link { content: c, .. }
            | Inline::Image { content: c, .. } => plain(c, raw_html, out),
            Inline::WikiLink {
                target, content, ..
            } => {
                if content.is_empty() {
                    escape(target, out);
                } else {
                    plain(content, raw_html, out);
                }
            }
            Inline::FootnoteRef(_) => {}
        }
    }
}

/// Writes inline content as unescaped plain text, for a heading anchor.
fn plain_text(inlines: &[Inline], out: &mut String) {
    for i in inlines {
        match i {
            Inline::Text(t) | Inline::Code(t) | Inline::Html(t) => out.push_str(t),
            Inline::SoftBreak | Inline::HardBreak => out.push(' '),
            Inline::Emphasis(c)
            | Inline::Strong(c)
            | Inline::Link { content: c, .. }
            | Inline::Image { content: c, .. } => plain_text(c, out),
            Inline::WikiLink {
                target, content, ..
            } => {
                if content.is_empty() {
                    out.push_str(target);
                } else {
                    plain_text(content, out);
                }
            }
            Inline::FootnoteRef(_) => {}
        }
    }
}

/// True for a link to another site: a URL with the scheme `http` or
/// `https`.
fn is_web(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    })
}

/// True for a URL with no scheme, or with the scheme `http`, `https` or
/// `mailto`. A scheme is a letter and then letters, digits, `+`, `-` or
/// `.`, before a `:`. Other text before a `:` makes a relative URL, as
/// the URL standard says.
fn safe_url(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return true;
    };
    let is_scheme = scheme
        .bytes()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.'));
    !is_scheme
        || ["http", "https", "mailto"]
            .iter()
            .any(|s| s.eq_ignore_ascii_case(scheme))
}

/// Percent-encodes a page title or a section for a URL. Spaces become
/// underscores.
fn encode_segment(s: &str, out: &mut String) {
    for &c in s.as_bytes() {
        match c {
            b' ' => out.push('_'),
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'!'
            | b'$'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b';'
            | b'='
            | b':'
            | b'@' => out.push(char::from(c)),
            _ => {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push('%');
                out.push(char::from(HEX[usize::from(c >> 4)]));
                out.push(char::from(HEX[usize::from(c & 15)]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_urls_have_a_known_scheme_or_none() {
        for u in [
            "/a",
            "a/b:c",
            "#x",
            "http://a",
            "HTTPS://a",
            "mailto:a@b",
            "?q=a:b",
            "foo):",
            ":x",
        ] {
            assert!(safe_url(u), "{u}");
        }
        for u in [
            "javascript:alert(1)",
            "JaVaScRiPt:x",
            "data:text/html,x",
            "vbscript:x",
            "file:///etc",
        ] {
            assert!(!safe_url(u), "{u}");
        }
    }

    #[test]
    fn segments_encode_unsafe_bytes() {
        let mut s = String::new();
        encode_segment("A b?c%\u{e9}&", &mut s);
        assert_eq!(s, "A_b%3Fc%25%C3%A9%26");
    }
}
