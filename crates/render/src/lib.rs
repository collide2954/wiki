//! Turns page text into HTML.
//!
//! At step S1 the page text is plain paragraphs. A blank line ends a
//! paragraph. The parser of D120 replaces this in step S3.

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

/// Renders plain paragraphs. Each run of lines between blank lines becomes
/// one `<p>` element. The lines in a paragraph join with a space.
#[must_use]
pub fn paragraphs(text: &str) -> Html {
    let mut html = String::with_capacity(text.len() + text.len() / 8);
    let mut current: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim).chain(std::iter::once("")) {
        if line.is_empty() {
            if !current.is_empty() {
                html.push_str("<p>");
                escape_into(&current.join(" "), &mut html);
                html.push_str("</p>\n");
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    Html(html)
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
    use super::{Html, paragraphs};
    use proptest::prelude::*;

    #[test]
    fn blank_lines_end_paragraphs() {
        let html = paragraphs("One\nline two\n\n\n  Two  \n");
        assert_eq!(html, Html("<p>One line two</p>\n<p>Two</p>\n".to_owned()));
    }

    #[test]
    fn empty_text_gives_no_paragraphs() {
        assert_eq!(paragraphs(" \n\n").as_str(), "");
    }

    #[test]
    fn markup_is_escaped() {
        let html = paragraphs("<script>alert('x') & \"y\"</script>");
        assert_eq!(
            html.as_str(),
            "<p>&lt;script&gt;alert(&#39;x&#39;) &amp; &quot;y&quot;&lt;/script&gt;</p>\n"
        );
    }

    proptest! {
        #[test]
        fn no_markup_from_the_text_survives(text in "\\PC*") {
            let html = paragraphs(&text);
            let inner = html.as_str().replace("<p>", "").replace("</p>", "");
            prop_assert!(!inner.contains('<') && !inner.contains('>') && !inner.contains('"'));
        }
    }
}
