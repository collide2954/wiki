//! Entity and numeric character references (`CommonMark` 0.31.2, section 2.5).

use crate::scan;
use crate::tables::ENTITIES;

/// Decodes the reference that starts with `&` at offset `i`. Returns the
/// characters and the offset after the `;`, or `None` when no valid
/// reference starts there.
#[must_use]
pub(crate) fn decode(text: &str, at: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&b'&') {
        return None;
    }
    let name_start = at + 1;
    if bytes.get(name_start) == Some(&b'#') {
        let (digits_end, radix, first) = match bytes.get(name_start + 1) {
            Some(b'x' | b'X') => (scan::hex_end(bytes, name_start + 2, 6), 16, name_start + 2),
            _ => (
                scan::digits_end(bytes, name_start + 1, 7),
                10,
                name_start + 1,
            ),
        };
        if digits_end == first || bytes.get(digits_end) != Some(&b';') {
            return None;
        }
        let code = u32::from_str_radix(&text[first..digits_end], radix).ok()?;
        let c = match code {
            0 => '\u{fffd}',
            _ => char::from_u32(code).unwrap_or('\u{fffd}'),
        };
        return Some((c.to_string(), digits_end + 1));
    }
    let name_end = scan::alnum_end(bytes, name_start);
    if name_end == name_start
        || name_end - name_start > 32
        || !bytes[name_start].is_ascii_alphabetic()
        || bytes.get(name_end) != Some(&b';')
    {
        return None;
    }
    let name = &text[name_start..name_end];
    let index = ENTITIES
        .binary_search_by(|(entry, _)| entry.cmp(&name))
        .ok()?;
    Some((ENTITIES[index].1.to_owned(), name_end + 1))
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn named_and_numeric_references_decode() {
        assert_eq!(decode("&amp;", 0), Some(("&".to_owned(), 5)));
        assert_eq!(
            decode("x&ngE;y", 1),
            Some(("\u{2267}\u{338}".to_owned(), 6))
        );
        assert_eq!(decode("&#35;", 0), Some(("#".to_owned(), 5)));
        assert_eq!(decode("&#X22;", 0), Some(("\"".to_owned(), 6)));
        assert_eq!(decode("&#0;", 0), Some(("\u{fffd}".to_owned(), 4)));
        assert_eq!(decode("&#xD800;", 0), Some(("\u{fffd}".to_owned(), 8)));
    }

    #[test]
    fn bad_references_do_not_decode() {
        for s in [
            "&nosuch;",
            "&amp",
            "&#;",
            "&#x;",
            "&#12345678;",
            "&#xabcdef0;",
            "&1a;",
            "x",
            "&",
        ] {
            assert_eq!(decode(s, 0), None, "{s}");
        }
    }

    #[test]
    fn entity_names_are_sorted() {
        assert!(super::ENTITIES.windows(2).all(|w| w[0].0 < w[1].0));
    }
}
