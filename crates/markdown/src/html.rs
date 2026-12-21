//! Raw HTML: inline tags (`CommonMark` 0.31.2, section 6.6) and HTML blocks
//! (section 4.6). The wiki does not use raw HTML. The `CommonMark` mode needs
//! it for the specification tests.

use crate::scan;

/// Names of the HTML block kind 6.
const BLOCK_NAMES: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && is_ws(b[i]) {
        i += 1;
    }
    i
}

/// The offset after a tag name that starts at `i`, or `None`.
fn tag_name_end(b: &[u8], i: usize) -> Option<usize> {
    if !b.get(i)?.is_ascii_alphabetic() {
        return None;
    }
    let mut j = i + 1;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'-') {
        j += 1;
    }
    Some(j)
}

/// The offset after an attribute value that starts at `i`, or `None`.
fn attr_value_end(b: &[u8], i: usize) -> Option<usize> {
    if let q @ (b'"' | b'\'') = *b.get(i)? {
        scan::find_byte(b, i + 1, q).map(|j| j + 1)
    } else {
        let mut j = i;
        while j < b.len() && !matches!(b[j], b'"' | b'\'' | b'=' | b'<' | b'>' | b'`' | 0..=0x20) {
            j += 1;
        }
        (j > i).then_some(j)
    }
}

/// The length of an open tag at the start of `b`, or `None`.
fn open_tag(bytes: &[u8]) -> Option<usize> {
    if bytes.first() != Some(&b'<') {
        return None;
    }
    let mut pos = tag_name_end(bytes, 1)?;
    loop {
        let name_start = skip_ws(bytes, pos);
        let starts_name = bytes
            .get(name_start)
            .is_some_and(|&c| c.is_ascii_alphabetic() || c == b'_' || c == b':');
        if name_start == pos || !starts_name {
            break;
        }
        let mut name_end = name_start + 1;
        while name_end < bytes.len()
            && (bytes[name_end].is_ascii_alphanumeric()
                || matches!(bytes[name_end], b'_' | b'.' | b':' | b'-'))
        {
            name_end += 1;
        }
        let equals = skip_ws(bytes, name_end);
        pos = if bytes.get(equals) == Some(&b'=') {
            attr_value_end(bytes, skip_ws(bytes, equals + 1))?
        } else {
            name_end
        };
    }
    let mut close = skip_ws(bytes, pos);
    if bytes.get(close) == Some(&b'/') {
        close += 1;
    }
    (bytes.get(close) == Some(&b'>')).then_some(close + 1)
}

/// The length of a closing tag at the start of `b`, or `None`.
fn close_tag(b: &[u8]) -> Option<usize> {
    if !b.starts_with(b"</") {
        return None;
    }
    let k = skip_ws(b, tag_name_end(b, 2)?);
    (b.get(k) == Some(&b'>')).then_some(k + 1)
}

/// The offset after the first `pat` at or after `i`, or `None`.
fn after(b: &[u8], i: usize, pat: &[u8]) -> Option<usize> {
    b.get(i..)?
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|p| i + p + pat.len())
}

/// The length of an inline raw HTML element at the start of `s`: an open
/// tag, a closing tag, a comment, a processing instruction, a declaration
/// or a CDATA section. `None` when there is none.
#[must_use]
pub(crate) fn inline_len(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.starts_with(b"<!-->") {
        return Some(5);
    }
    if b.starts_with(b"<!--->") {
        return Some(6);
    }
    if b.starts_with(b"<!--") {
        return after(b, 4, b"-->");
    }
    if b.starts_with(b"<?") {
        return after(b, 2, b"?>");
    }
    if b.len() >= 9 && b[..9].eq_ignore_ascii_case(b"<![CDATA[") {
        return after(b, 9, b"]]>");
    }
    if b.starts_with(b"<!") && b.get(2).is_some_and(u8::is_ascii_alphabetic) {
        return scan::find_byte(b, 2, b'>').map(|j| j + 1);
    }
    open_tag(b).or_else(|| close_tag(b))
}

/// The HTML block kind, 1 to 7, that a line starting with `s` opens, or
/// `None`. Kind 7 cannot interrupt a paragraph, so the caller checks it.
#[must_use]
pub(crate) fn block_start(s: &str) -> Option<u8> {
    let b = s.as_bytes();
    if b.first() != Some(&b'<') {
        return None;
    }
    for name in ["script", "pre", "textarea", "style"] {
        let n = name.len();
        if b.len() > n
            && b[1..=n].eq_ignore_ascii_case(name.as_bytes())
            && b.get(n + 1).is_none_or(|&c| is_ws(c) || c == b'>')
        {
            return Some(1);
        }
    }
    if b.starts_with(b"<!--") {
        return Some(2);
    }
    if b.starts_with(b"<?") {
        return Some(3);
    }
    if b.starts_with(b"<!") && b.get(2).is_some_and(u8::is_ascii_alphabetic) {
        return Some(4);
    }
    if b.starts_with(b"<![CDATA[") {
        return Some(5);
    }
    let name_start = if b.get(1) == Some(&b'/') { 2 } else { 1 };
    if let Some(end) = tag_name_end(b, name_start) {
        let name = &s[name_start..end];
        if BLOCK_NAMES.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            let rest = &b[end..];
            if rest.is_empty() || is_ws(rest[0]) || rest[0] == b'>' || rest.starts_with(b"/>") {
                return Some(6);
            }
        }
    }
    let tag = open_tag(b).or_else(|| close_tag(b))?;
    (skip_ws(b, tag) == b.len()).then_some(7)
}

/// True when a line holds the end condition of HTML block kind 1 to 5.
#[must_use]
pub(crate) fn block_ends(kind: u8, line: &str) -> bool {
    let b = line.as_bytes();
    match kind {
        1 => {
            let lower = line.to_ascii_lowercase();
            ["</script>", "</pre>", "</textarea>", "</style>"]
                .iter()
                .any(|end| lower.contains(end))
        }
        2 => after(b, 0, b"-->").is_some(),
        3 => after(b, 0, b"?>").is_some(),
        4 => b.contains(&b'>'),
        5 => after(b, 0, b"]]>").is_some(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_elements_have_their_length() {
        let cases = [
            ("<a>", Some(3)),
            ("<a href=\"x\" b='y' c=z d>x", Some(24)),
            ("<a\n/>", Some(5)),
            ("</a >", Some(5)),
            ("<!-->", Some(5)),
            ("<!--->", Some(6)),
            ("<!-- x -->y", Some(10)),
            ("<?php x ?>", Some(10)),
            ("<!DOCTYPE html>", Some(15)),
            ("<![CDATA[x]]>", Some(13)),
            ("<a h=>", None),
            ("<a h='x>", None),
            ("<1>", None),
            ("<a", None),
            ("<!-- x", None),
            ("</a b>", None),
            ("<a b=c=d>", None),
        ];
        for (s, n) in cases {
            assert_eq!(inline_len(s), n, "{s}");
        }
    }

    #[test]
    fn block_kinds_start_and_end() {
        assert_eq!(block_start("<script>"), Some(1));
        assert_eq!(block_start("<PRE"), Some(1));
        assert_eq!(block_start("<preview>"), Some(7));
        assert_eq!(block_start("<!-- x"), Some(2));
        assert_eq!(block_start("<?x"), Some(3));
        assert_eq!(block_start("<!X"), Some(4));
        assert_eq!(block_start("<![CDATA["), Some(5));
        assert_eq!(block_start("</DIV>"), Some(6));
        assert_eq!(block_start("<td/>"), Some(6));
        assert_eq!(block_start("<span> "), Some(7));
        assert_eq!(block_start("<span> x"), None);
        assert_eq!(block_start("x"), None);
        assert!(block_ends(1, "a </STYLE> b"));
        assert!(block_ends(2, "-->"));
        assert!(block_ends(3, "?>"));
        assert!(block_ends(4, ">"));
        assert!(block_ends(5, "]]>"));
        assert!(!block_ends(6, "x"));
        assert!(!block_ends(2, "--"));
    }
}
