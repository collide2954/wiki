//! The text of a page, with conversions between kinds of positions.
//!
//! A position is a byte offset, a character offset, a UTF-16 offset or a
//! line and column. The editor counts in UTF-16 code units, and the server
//! keeps byte offsets. Each conversion goes through the proved functions of
//! the `offsets` module.

use crate::offsets;

/// A line and a column, both counted from zero. The column counts
/// characters from the start of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

/// The text of a page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Text {
    text: String,
}

impl Text {
    /// Makes a text.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    /// The text as a string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    fn bytes(&self) -> &[u8] {
        self.text.as_bytes()
    }

    /// The length in bytes.
    #[must_use]
    pub fn len_bytes(&self) -> usize {
        self.text.len()
    }

    /// The length in characters.
    #[must_use]
    pub fn len_chars(&self) -> usize {
        offsets::char_offset(self.bytes(), self.len_bytes())
    }

    /// The length in UTF-16 code units.
    #[must_use]
    pub fn len_utf16(&self) -> usize {
        offsets::utf16_offset(self.bytes(), self.len_bytes())
    }

    /// The number of lines. A text with no line feed has one line.
    #[must_use]
    pub fn line_count(&self) -> usize {
        offsets::line_of(self.bytes(), self.len_bytes()) + 1
    }

    /// Tells whether `byte` is at the start of a character or at the end.
    #[must_use]
    pub fn is_boundary(&self, byte: usize) -> bool {
        offsets::is_char_boundary(self.bytes(), byte)
    }

    /// The character offset of `byte`, or `None` when `byte` is not at a
    /// character boundary.
    #[must_use]
    pub fn char_of_byte(&self, byte: usize) -> Option<usize> {
        self.is_boundary(byte)
            .then(|| offsets::char_offset(self.bytes(), byte))
    }

    /// The byte offset of character number `ch`, or `None` past the end.
    #[must_use]
    pub fn byte_of_char(&self, ch: usize) -> Option<usize> {
        offsets::byte_of_char(self.bytes(), ch)
    }

    /// The UTF-16 offset of `byte`, or `None` when `byte` is not at a
    /// character boundary.
    #[must_use]
    pub fn utf16_of_byte(&self, byte: usize) -> Option<usize> {
        self.is_boundary(byte)
            .then(|| offsets::utf16_offset(self.bytes(), byte))
    }

    /// The byte offset of UTF-16 code unit number `unit`, or `None` past the
    /// end or between the two units of one character.
    #[must_use]
    pub fn byte_of_utf16(&self, unit: usize) -> Option<usize> {
        offsets::byte_of_utf16(self.bytes(), unit)
    }

    /// The byte offset where line `line` starts, or `None` past the last line.
    #[must_use]
    pub fn line_start(&self, line: usize) -> Option<usize> {
        offsets::line_start(self.bytes(), line)
    }

    /// The line and column of `byte`, or `None` when `byte` is not at a
    /// character boundary.
    #[must_use]
    pub fn position(&self, byte: usize) -> Option<Position> {
        if !self.is_boundary(byte) {
            return None;
        }
        let line = offsets::line_of(self.bytes(), byte);
        let start = self.line_start(line)?;
        let column =
            offsets::char_offset(self.bytes(), byte) - offsets::char_offset(self.bytes(), start);
        Some(Position { line, column })
    }

    /// The byte offset of a line and column, or `None` when the line does
    /// not exist or the column is past the end of the line.
    #[must_use]
    pub fn byte_of_position(&self, position: Position) -> Option<usize> {
        let start = self.line_start(position.line)?;
        let end = self
            .line_start(position.line + 1)
            .map_or(self.len_bytes(), |next| next - 1);
        let line = Text::new(&self.text[start..end]);
        line.byte_of_char(position.column).map(|b| start + b)
    }

    /// The text from byte `start` to byte `end`, or `None` when either end
    /// is not at a character boundary or `start` is after `end`.
    #[must_use]
    pub fn slice(&self, start: usize, end: usize) -> Option<&str> {
        crate::range_len(start, end)?;
        (self.is_boundary(start) && self.is_boundary(end)).then(|| &self.text[start..end])
    }
}

#[cfg(test)]
mod tests {
    use super::{Position, Text};
    use proptest::prelude::*;

    const SAMPLE: &str = "a\u{e9}\u{2028}\u{1F600}b\nline \u{1F9EC}\r\n\nend";

    #[test]
    fn lengths_match_the_standard_library() {
        let t = Text::new(SAMPLE);
        assert_eq!(t.len_bytes(), SAMPLE.len());
        assert_eq!(t.len_chars(), SAMPLE.chars().count());
        assert_eq!(t.len_utf16(), SAMPLE.encode_utf16().count());
        assert_eq!(t.line_count(), 4);
        assert_eq!(Text::default().line_count(), 1);
        assert_eq!(t.as_str(), SAMPLE);
    }

    #[test]
    fn positions_and_lines() {
        let t = Text::new("ab\nc\u{e9}d\n");
        assert_eq!(t.position(6), Some(Position { line: 1, column: 2 }));
        assert_eq!(t.position(5), None);
        assert_eq!(t.position(8), Some(Position { line: 2, column: 0 }));
        assert_eq!(t.byte_of_position(Position { line: 1, column: 2 }), Some(6));
        assert_eq!(t.byte_of_position(Position { line: 1, column: 3 }), Some(7));
        assert_eq!(t.byte_of_position(Position { line: 1, column: 4 }), None);
        assert_eq!(t.byte_of_position(Position { line: 3, column: 0 }), None);
        assert_eq!(t.line_start(2), Some(8));
        assert_eq!(t.line_start(3), None);
    }

    #[test]
    fn a_utf16_offset_inside_a_pair_has_no_byte() {
        let t = Text::new("x\u{1F600}y");
        assert_eq!(t.byte_of_utf16(1), Some(1));
        assert_eq!(t.byte_of_utf16(2), None);
        assert_eq!(t.byte_of_utf16(3), Some(5));
        assert_eq!(t.byte_of_utf16(4), Some(6));
        assert_eq!(t.byte_of_utf16(5), None);
    }

    #[test]
    fn slices_respect_boundaries() {
        let t = Text::new("a\u{e9}b");
        assert_eq!(t.slice(1, 3), Some("\u{e9}"));
        assert_eq!(t.slice(2, 3), None);
        assert_eq!(t.slice(3, 1), None);
        assert_eq!(t.slice(0, 9), None);
    }

    fn std_boundaries(s: &str) -> Vec<usize> {
        s.char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(s.len()))
            .collect()
    }

    proptest! {
        #[test]
        fn char_offsets_match_the_standard_library(s in "\\PC{0,40}") {
            let t = Text::new(s.clone());
            for (n, b) in std_boundaries(&s).into_iter().enumerate() {
                prop_assert_eq!(t.char_of_byte(b), Some(n));
                prop_assert_eq!(t.byte_of_char(n), Some(b));
            }
            prop_assert_eq!(t.byte_of_char(s.chars().count() + 1), None);
            for b in 0..=s.len() + 1 {
                prop_assert_eq!(t.is_boundary(b), s.is_char_boundary(b));
            }
        }

        #[test]
        fn utf16_offsets_match_the_standard_library(s in "\\PC{0,40}") {
            let t = Text::new(s.clone());
            for b in std_boundaries(&s) {
                let units = s[..b].encode_utf16().count();
                prop_assert_eq!(t.utf16_of_byte(b), Some(units));
                prop_assert_eq!(t.byte_of_utf16(units), Some(b));
            }
            let mut units = 0;
            for c in s.chars() {
                if c.len_utf16() == 2 {
                    prop_assert_eq!(t.byte_of_utf16(units + 1), None);
                }
                units += c.len_utf16();
            }
            prop_assert_eq!(t.byte_of_utf16(units + 1), None);
        }

        #[test]
        fn lines_match_the_standard_library(s in "[a\u{e9}\u{1F600}\n]{0,40}") {
            let t = Text::new(s.clone());
            let lines: Vec<&str> = s.split('\n').collect();
            prop_assert_eq!(t.line_count(), lines.len());
            let mut start = 0;
            for (n, line) in lines.iter().enumerate() {
                prop_assert_eq!(t.line_start(n), Some(start));
                for (column, (i, _)) in line.char_indices().chain(std::iter::once((line.len(), ' '))).enumerate() {
                    let p = Position { line: n, column };
                    prop_assert_eq!(t.position(start + i), Some(p));
                    prop_assert_eq!(t.byte_of_position(p), Some(start + i));
                }
                start += line.len() + 1;
            }
            prop_assert_eq!(t.line_start(lines.len()), None);
        }
    }
}
