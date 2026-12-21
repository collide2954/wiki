//! The character classes of `CommonMark` 0.31.2, section 2.1.

use crate::tables::PUNCTUATION;

/// True for a Unicode punctuation character: an ASCII punctuation
/// character, or a character in the general categories P or S.
#[must_use]
pub(crate) fn is_punctuation(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_punctuation();
    }
    let cp = u32::from(c);
    PUNCTUATION
        .binary_search_by(|&(lo, hi)| {
            if hi < cp {
                std::cmp::Ordering::Less
            } else if lo > cp {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// True for a Unicode whitespace character: a character in the general
/// category Zs, or a tab, line feed, form feed or carriage return.
#[must_use]
pub(crate) fn is_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuation_includes_symbols() {
        for c in ['!', '~', '\u{a7}', '\u{2014}', '\u{20ac}', '\u{1f600}'] {
            assert!(is_punctuation(c), "{c:?}");
        }
        for c in ['a', '0', ' ', '\u{e9}', '\u{4e00}'] {
            assert!(!is_punctuation(c), "{c:?}");
        }
    }

    #[test]
    fn whitespace_is_category_zs_and_four_controls() {
        for c in [
            '\t', '\n', '\u{c}', '\r', ' ', '\u{a0}', '\u{2003}', '\u{3000}',
        ] {
            assert!(is_whitespace(c), "{c:?}");
        }
        for c in ['a', '\u{b}', '\u{200b}', '\u{85}'] {
            assert!(!is_whitespace(c), "{c:?}");
        }
    }

    #[test]
    fn punctuation_ranges_are_sorted() {
        assert!(PUNCTUATION.windows(2).all(|w| w[0].1 < w[1].0));
        assert!(PUNCTUATION.iter().all(|&(lo, hi)| lo <= hi));
    }
}
