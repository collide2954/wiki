//! Turns page text into HTML.
//!
//! The text is Markdown with the wiki extensions. The parser of D120 reads
//! it, and the module `markdown` writes the HTML.

mod markdown;

pub use markdown::{Render, to_html};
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

/// Renders a wiki page. Raw HTML in the text is shown as text, links to
/// unsafe schemes lose their link, and wiki links to the pages in
/// `missing` get the class `new`.
#[must_use]
pub fn page(text: &str, missing: &[String]) -> Html {
    let doc = wiki_markdown::parse(text, Options::wiki());
    Html(to_html(
        &doc,
        Render {
            raw_html: false,
            safe_links: true,
            missing: Some(missing),
        },
    ))
}

/// The targets of the wiki links in a page, each once.
#[must_use]
pub fn links(text: &str) -> Vec<String> {
    wiki_markdown::wiki_links(&wiki_markdown::parse(text, Options::wiki()))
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

#[cfg(test)]
mod tests {
    use super::{commonmark, links, page};
    use proptest::prelude::*;

    fn wiki(text: &str) -> String {
        page(text, &[]).as_str().to_owned()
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
            html.as_str(),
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
        assert_eq!(wiki("a\n---"), "<h2>a</h2>\n");
        assert!(wiki("| a |\n|---|").contains("<table>"));
        assert!(!wiki("| a |\n|---|").contains("<tbody>"));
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
