//! Backslash escapes, link labels and link destinations.

use crate::entity;

/// True for a byte that a backslash can escape: ASCII punctuation.
#[must_use]
pub(crate) fn is_escapable(c: u8) -> bool {
    c.is_ascii_punctuation()
}

/// Replaces backslash escapes and entity references in one pass.
#[must_use]
pub(crate) fn unescape(s: &str) -> String {
    if !s.contains(['\\', '&']) {
        return s.to_owned();
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut plain = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if b.get(i + 1).is_some_and(|&c| is_escapable(c)) => {
                out.push_str(&s[plain..i]);
                out.push(char::from(b[i + 1]));
                i += 2;
                plain = i;
            }
            b'&' => {
                if let Some((text, end)) = entity::decode(s, i) {
                    out.push_str(&s[plain..i]);
                    out.push_str(&text);
                    i = end;
                    plain = i;
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    out.push_str(&s[plain..]);
    out
}

/// Normalizes a link label for matching: strips the brackets, trims,
/// collapses whitespace and folds case.
#[must_use]
pub(crate) fn normalize_label(label: &str) -> String {
    let inner = label
        .strip_prefix('[')
        .and_then(|l| l.strip_suffix(']'))
        .unwrap_or(label);
    let mut out = String::with_capacity(inner.len());
    for word in inner
        .split([' ', '\t', '\r', '\n'])
        .filter(|w| !w.is_empty())
    {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    // Lower case then upper case folds `ẞ` and `ß` to `SS`, as the
    // reference implementation does.
    out.trim().to_lowercase().to_uppercase()
}

/// Percent-encodes the characters of a URL that are not safe in it, and
/// keeps each `%` that starts a valid escape.
#[must_use]
pub(crate) fn normalize_uri(s: &str) -> String {
    const KEEP: &[u8] = b";/?:@&=+$,-_.!~*'()#";
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'%'
            && i + 2 < b.len()
            && b[i + 1].is_ascii_hexdigit()
            && b[i + 2].is_ascii_hexdigit()
        {
            out.push_str(&s[i..i + 3]);
            i += 3;
            continue;
        }
        if c.is_ascii_alphanumeric() || KEEP.contains(&c) {
            out.push(char::from(c));
        } else {
            push_percent(&mut out, c);
        }
        i += 1;
    }
    out
}

/// Appends `%XX` for one byte.
pub(crate) fn push_percent(out: &mut String, c: u8) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    out.push('%');
    out.push(char::from(HEX[usize::from(c >> 4)]));
    out.push(char::from(HEX[usize::from(c & 15)]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescape_handles_escapes_and_entities_in_one_pass() {
        assert_eq!(unescape("a\\*b"), "a*b");
        assert_eq!(unescape("\\&amp;"), "&amp;");
        assert_eq!(unescape("&amp;&lt;"), "&<");
        assert_eq!(unescape("a\\b&c"), "a\\b&c");
        assert_eq!(unescape("plain"), "plain");
    }

    #[test]
    fn labels_fold_case_and_space() {
        assert_eq!(normalize_label("[Foo  \n bar]"), "FOO BAR");
        assert_eq!(normalize_label("[\u{1e9e}]"), normalize_label("[SS]"));
        assert_eq!(normalize_label("[  ]"), "");
    }

    #[test]
    fn uris_keep_safe_characters_and_escapes() {
        assert_eq!(normalize_uri("/a b?c=d#e"), "/a%20b?c=d#e");
        assert_eq!(normalize_uri("%41%zz\u{e4}"), "%41%25zz%C3%A4");
        assert_eq!(normalize_uri("a\"[\\]`"), "a%22%5B%5C%5D%60");
        assert_eq!(normalize_uri("%4"), "%254");
    }
}
