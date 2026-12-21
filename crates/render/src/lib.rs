//! Turns page text into HTML.
//!
//! The text is Markdown with the wiki extensions. The parser of D120 reads
//! it, and the module `markdown` writes the HTML.

mod chart;
mod diff;
mod facts;
mod markdown;

pub use chart::{Point, history_chart, size_text};
pub use diff::diff_html;
pub use facts::FactBox;
pub use markdown::{Parts, Render, Section, to_html, to_parts};
use wiki_markdown::Options;

use std::fmt::Write as _;

/// HTML that this crate made. Each character of the source text is escaped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Html(String);

impl Html {
    /// The HTML as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A rendered wiki page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The text of the page.
    pub body: Html,
    /// The list of footnotes. It is empty when the page has no notes.
    pub notes: Html,
    /// The headings of the page, in order.
    pub sections: Vec<Section>,
}

impl Page {
    /// The text of the page and its notes with no markup, for search. Each
    /// tag becomes a space, and runs of white space become one space.
    #[must_use]
    pub fn text(&self) -> String {
        let mut out = String::new();
        for html in [&self.body, &self.notes] {
            let mut rest = html.as_str();
            while let Some(lt) = rest.find('<') {
                unescape_into(&rest[..lt], &mut out);
                out.push(' ');
                rest = &rest[lt..];
                // The links back from a note are not text of the page.
                if rest.starts_with("<p class=\"note-back\">") {
                    rest = rest.find("</p>").map_or("", |end| &rest[end..]);
                }
                // The renderer escapes each `>` in text and attributes, so the
                // first one ends the tag.
                rest = rest.find('>').map_or("", |gt| &rest[gt + 1..]);
            }
            unescape_into(rest, &mut out);
            out.push(' ');
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The headings for the contents list. A page with fewer than three
    /// headings has no contents list (D216).
    #[must_use]
    pub fn contents(&self) -> &[Section] {
        if self.sections.len() < 3 {
            &[]
        } else {
            &self.sections
        }
    }
}

/// A parsed wiki page. The server asks the store which of its links have no
/// page, and then renders it, with one parse.
#[derive(Debug, Clone)]
pub struct Parsed(wiki_markdown::Document);

impl Parsed {
    /// Parses the text of a wiki page.
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self(wiki_markdown::parse(text, Options::wiki()))
    }

    /// The targets of the wiki links, each once.
    #[must_use]
    pub fn links(&self) -> Vec<String> {
        wiki_markdown::wiki_links(&self.0)
    }

    /// Renders the page. Raw HTML in the text is shown as text, links to
    /// unsafe schemes lose their link, and wiki links to the pages in
    /// `missing` get the class `new`. Each heading gets an anchor, and each
    /// link to another site gets the class `external`.
    #[must_use]
    pub fn render(&self, missing: &[String]) -> Page {
        let parts = to_parts(
            &self.0,
            Render {
                raw_html: false,
                safe_links: true,
                missing: Some(missing),
                anchors: true,
            },
        );
        Page {
            body: Html(parts.body),
            notes: Html(parts.notes),
            sections: parts.sections,
        }
    }
}

/// Parses and renders a wiki page. See [`Parsed::render`].
#[must_use]
pub fn page(text: &str, missing: &[String]) -> Page {
    Parsed::new(text).render(missing)
}

/// The targets of the wiki links in a page, each once.
#[must_use]
pub fn links(text: &str) -> Vec<String> {
    Parsed::new(text).links()
}

/// Renders plain `CommonMark`, with raw HTML, as the specification does.
#[must_use]
pub fn commonmark(text: &str) -> Html {
    let doc = wiki_markdown::parse(text, Options::commonmark());
    Html(to_html(
        &doc,
        Render {
            raw_html: true,
            safe_links: false,
            missing: None,
            anchors: false,
        },
    ))
}

/// Escapes the five characters that HTML gives a meaning to.
pub fn escape_into(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => {
                let _ = out.write_char(c);
            }
        }
    }
}

/// Reverses `escape_into`.
fn unescape_into(html: &str, out: &mut String) {
    let mut rest = html;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let (c, len) = [
            ("&amp;", '&'),
            ("&lt;", '<'),
            ("&gt;", '>'),
            ("&quot;", '"'),
            ("&#39;", '\''),
        ]
        .iter()
        .find(|(e, _)| rest.starts_with(e))
        .map_or(('&', 1), |(e, c)| (*c, e.len()));
        out.push(c);
        rest = &rest[len..];
    }
    out.push_str(rest);
}

#[cfg(test)]
mod tests {
    use super::{commonmark, links, page};
    use proptest::prelude::*;

    #[test]
    fn the_text_of_a_page_has_no_markup() {
        let parsed = super::Parsed::new(
            "# Title\n\nA *strong* <b> & \"quoted\" 'word' [[Other page|link]].[^n]\n\n\
             | A | B |\n|--|--|\n| 1 | 2 |\n\n[^n]: The note.\n",
        );
        assert_eq!(
            parsed.render(&[]).text(),
            "Title A strong <b> & \"quoted\" 'word' link . 1 A B 1 2 The note."
        );
    }

    proptest! {
        #[test]
        fn the_text_of_any_page_has_no_tag(s in "\\PC{0,80}") {
            let text = super::Parsed::new(&s).render(&[]).text();
            let plain: String = s.chars().filter(|c| !c.is_whitespace()).collect();
            for c in text.chars().filter(|c| *c == '<') {
                prop_assert!(plain.contains(c), "{text:?}");
            }
        }
    }

    fn wiki(text: &str) -> String {
        let p = page(text, &[]);
        format!("{}{}", p.body.as_str(), p.notes.as_str())
    }

    #[test]
    fn raw_html_is_text_in_the_wiki() {
        assert_eq!(
            wiki("<script>alert('x')</script>"),
            "<p>&lt;script&gt;alert('x')&lt;/script&gt;</p>\n"
        );
        assert_eq!(commonmark("<b>x</b>").as_str(), "<p><b>x</b></p>\n");
    }

    #[test]
    fn unsafe_links_lose_their_link() {
        assert_eq!(wiki("[a](javascript:alert(1))"), "<p>a</p>\n");
        assert_eq!(wiki("![a *b*](data:x)"), "<p>a b</p>\n");
        assert_eq!(wiki("[a](/b)"), "<p><a href=\"/b\">a</a></p>\n");
    }

    #[test]
    fn wiki_links_point_at_pages() {
        let missing = ["Gone page".to_owned()];
        let html = page(
            "[[Main page]] [[Gone_page|*gone*]] [[A#Two words]] [[#Top]]",
            &missing,
        );
        assert_eq!(
            html.body.as_str(),
            "<p><a href=\"/wiki/Main_page\">Main page</a> \
             <a href=\"/wiki/Gone_page\" class=\"new\"><em>gone</em></a> \
             <a href=\"/wiki/A#Two_words\">A#Two words</a> \
             <a href=\"#Top\">Top</a></p>\n"
        );
        assert_eq!(links("[[B]] [[A]] [[B|again]] [[#x]] `[[C]]`"), ["B", "A"]);
    }

    #[test]
    fn bad_wiki_links_stay_text() {
        for text in ["[[]]", "[[a/b]]", "[[a\nb]]", "[[a]", "[[<a>]]", "[[a[b]]"] {
            assert!(!wiki(text).contains("<a "), "{text}");
        }
    }

    #[test]
    fn footnotes_are_numbered_in_order_of_use() {
        let html = wiki(
            "A[^b] B[^a] C[^b] D[^none].\n\n[^a]: Note *a*.\n[^b]: Note b[^c].\n\n    more\n[^c]: Note c.\n[^a]: Again.\n[^unused]: Never.\n",
        );
        assert_eq!(
            html,
            "<p>A<sup class=\"note-ref\"><a href=\"#note-1\" id=\"note-ref-1\">1</a></sup> \
             B<sup class=\"note-ref\"><a href=\"#note-2\" id=\"note-ref-2\">2</a></sup> \
             C<sup class=\"note-ref\"><a href=\"#note-1\" id=\"note-ref-1-2\">1</a></sup> D[^none].</p>\n\
             <section class=\"notes\">\n<ol>\n\
             <li id=\"note-1\">\n<p>Note b<sup class=\"note-ref\"><a href=\"#note-3\" id=\"note-ref-3\">3</a></sup>.</p>\n<p>more</p>\n\
             <p class=\"note-back\"><a href=\"#note-ref-1\">Back to reference 1</a> <a href=\"#note-ref-1-2\">Back to reference 2</a></p>\n</li>\n\
             <li id=\"note-2\">\n<p>Note <em>a</em>.</p>\n<p class=\"note-back\"><a href=\"#note-ref-2\">Back to the text</a></p>\n</li>\n\
             <li id=\"note-3\">\n<p>Note c.</p>\n<p class=\"note-back\"><a href=\"#note-ref-3\">Back to the text</a></p>\n</li>\n\
             </ol>\n</section>\n"
        );
    }

    #[test]
    fn tables_have_a_header_and_rows() {
        let html =
            wiki("Text\n| A | B | C |\n|:--|:-:|--:|\n| 1 | [[P|x]] |\n2 | 3 \\| 4 | 5 | 6\n> q");
        assert_eq!(
            html,
            "<p>Text</p>\n<table>\n<thead>\n<tr>\n\
             <th style=\"text-align: left\">A</th>\n<th style=\"text-align: center\">B</th>\n<th style=\"text-align: right\">C</th>\n\
             </tr>\n</thead>\n<tbody>\n<tr>\n\
             <td style=\"text-align: left\">1</td>\n<td style=\"text-align: center\"><a href=\"/wiki/P\">x</a></td>\n<td style=\"text-align: right\"></td>\n\
             </tr>\n<tr>\n\
             <td style=\"text-align: left\">2</td>\n<td style=\"text-align: center\">3 | 4</td>\n<td style=\"text-align: right\">5</td>\n\
             </tr>\n</tbody>\n</table>\n<blockquote>\n<p>q</p>\n</blockquote>\n"
        );
        assert_eq!(wiki("| a |\n| - | - |"), "<p>| a |\n| - | - |</p>\n");
        assert_eq!(wiki("a\n---"), "<h2 id=\"a\">a</h2>\n");
        assert!(wiki("| a |\n|---|").contains("<table>"));
        assert!(!wiki("| a |\n|---|").contains("<tbody>"));
    }

    #[test]
    fn headings_get_anchors_and_make_the_contents() {
        let p = page(
            "# One *two*\n\n## [[Linked page|Linked]]  here\n\n### One two\n\n## One two\n\n## \"Q\" `c`\n\n#\n",
            &[],
        );
        assert_eq!(
            p.body.as_str(),
            "<h1 id=\"One_two\">One <em>two</em></h1>\n\
             <h2 id=\"Linked_here\"><a href=\"/wiki/Linked_page\">Linked</a>  here</h2>\n\
             <h3 id=\"One_two_2\">One two</h3>\n\
             <h2 id=\"One_two_3\">One two</h2>\n\
             <h2 id=\"&quot;Q&quot;_c\">&quot;Q&quot; <code>c</code></h2>\n\
             <h1 id=\"section\"></h1>\n"
        );
        let contents: Vec<(u8, &str, &str)> = p
            .contents()
            .iter()
            .map(|s| (s.level, s.anchor.as_str(), s.text.as_str()))
            .collect();
        assert_eq!(
            contents,
            [
                (1, "One_two", "One two"),
                (2, "Linked_here", "Linked here"),
                (3, "One_two_2", "One two"),
                (2, "One_two_3", "One two"),
                (2, "\"Q\"_c", "\"Q\" c"),
                (1, "section", ""),
            ]
        );
        assert_eq!(page("# A\n# B\n", &[]).contents(), []);
        assert_eq!(page("# A\n# B\n# C\n", &[]).contents().len(), 3);
        assert_eq!(
            page("# A ![x *y*](/i) [l](/u)\nb\\\nc\n# d<b>", &[]).sections[0].text,
            "A x y l"
        );
        assert_eq!(commonmark("# a").as_str(), "<h1>a</h1>\n");
    }

    #[test]
    fn links_to_other_sites_are_marked() {
        assert_eq!(
            wiki("[a](https://x.org) [b](HTTP://y) [c](/z) [d](mailto:e@f) [e](./http:g)"),
            "<p><a href=\"https://x.org\" class=\"external\" rel=\"nofollow\">a</a> \
             <a href=\"HTTP://y\" class=\"external\" rel=\"nofollow\">b</a> \
             <a href=\"/z\">c</a> <a href=\"mailto:e@f\">d</a> <a href=\"./http:g\">e</a></p>\n"
        );
        assert_eq!(
            commonmark("[a](https://x.org)").as_str(),
            "<p><a href=\"https://x.org\">a</a></p>\n"
        );
    }

    #[test]
    fn notes_come_apart_from_the_text() {
        let p = page("A[^n].\n\n[^n]: Note.\n", &[]);
        assert!(p.body.as_str().starts_with("<p>A<sup"));
        assert!(!p.body.as_str().contains("<section"));
        assert!(p.notes.as_str().starts_with("<section class=\"notes\">"));
        assert_eq!(page("A.", &[]).notes.as_str(), "");
    }

    proptest! {
        #[test]
        fn no_markup_from_the_text_survives_in_the_wiki(text in "\\PC*") {
            let html = wiki(&text);
            let lower = html.to_lowercase();
            prop_assert!(!lower.contains("<script"));
            prop_assert!(!lower.contains("href=\"javascript:"));
            prop_assert!(!lower.contains("<img src=\"javascript:"));
        }
    }
}
