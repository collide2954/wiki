//! Offsets in UTF-8 text, with their proofs (D653).
//!
//! The functions work on the bytes of a text. A byte below `0x80` or at
//! `0xC0` and above starts a character. A byte from `0x80` to `0xBF`
//! continues one. A character that starts with `0xF0` or above needs two
//! UTF-16 code units, and each other character needs one.
//!
//! The specifications count from the start of the text: `chars_before`,
//! `utf16_before` and `lines_before` give the number of characters, UTF-16
//! code units and line feeds in the first `i` bytes.

use vstd::prelude::*;

verus! {

/// True when `b` continues a character.
pub open spec fn is_cont(b: u8) -> bool {
    0x80 <= b && b < 0xC0
}

/// True when byte offset `i` is at the start of a character or at the end.
pub open spec fn is_boundary(s: Seq<u8>, i: int) -> bool {
    i == s.len() || (0 <= i < s.len() && !is_cont(s[i]))
}

pub open spec fn utf16_width(b: u8) -> int {
    if is_cont(b) { 0 } else if b >= 0xF0 { 2 } else { 1 }
}

/// The number of characters in the first `i` bytes.
pub open spec fn chars_before(s: Seq<u8>, i: int) -> int
    decreases i,
{
    if i <= 0 { 0 } else { chars_before(s, i - 1) + if is_cont(s[i - 1]) { 0int } else { 1int } }
}

/// The number of UTF-16 code units in the first `i` bytes.
pub open spec fn utf16_before(s: Seq<u8>, i: int) -> int
    decreases i,
{
    if i <= 0 { 0 } else { utf16_before(s, i - 1) + utf16_width(s[i - 1]) }
}

/// The number of line feeds in the first `i` bytes.
pub open spec fn lines_before(s: Seq<u8>, i: int) -> int
    decreases i,
{
    if i <= 0 { 0 } else { lines_before(s, i - 1) + if s[i - 1] == 0x0A { 1int } else { 0int } }
}

proof fn lemma_chars_mono(s: Seq<u8>, i: int, j: int)
    requires 0 <= i <= j,
    ensures chars_before(s, i) <= chars_before(s, j),
    decreases j - i,
{
    if i < j {
        lemma_chars_mono(s, i, j - 1);
    }
}

proof fn lemma_utf16_mono(s: Seq<u8>, i: int, j: int)
    requires 0 <= i <= j,
    ensures utf16_before(s, i) <= utf16_before(s, j),
    decreases j - i,
{
    if i < j {
        lemma_utf16_mono(s, i, j - 1);
    }
}

proof fn lemma_lines_mono(s: Seq<u8>, i: int, j: int)
    requires 0 <= i <= j,
    ensures lines_before(s, i) <= lines_before(s, j),
    decreases j - i,
{
    if i < j {
        lemma_lines_mono(s, i, j - 1);
    }
}

/// Tells whether `b` continues a character.
// Verus has no specification for `Range::contains`, so the comparison stays.
#[allow(clippy::manual_range_contains)]
#[must_use]
pub fn is_cont_byte(b: u8) -> (r: bool)
    ensures r == is_cont(b),
{
    0x80 <= b && b < 0xC0
}

/// Tells whether byte offset `i` is at the start of a character or at the
/// end of the text.
#[must_use]
pub fn is_char_boundary(bytes: &[u8], i: usize) -> (r: bool)
    ensures r == is_boundary(bytes@, i as int),
{
    i == bytes.len() || (i < bytes.len() && !is_cont_byte(bytes[i]))
}

/// The number of characters in the first `byte` bytes.
#[must_use]
pub fn char_offset(bytes: &[u8], byte: usize) -> (r: usize)
    requires byte <= bytes@.len(),
    ensures r == chars_before(bytes@, byte as int),
{
    let mut i: usize = 0;
    let mut count: usize = 0;
    while i < byte
        invariant
            i <= byte,
            byte <= bytes@.len(),
            count == chars_before(bytes@, i as int),
            count <= i,
        decreases byte - i,
    {
        if !is_cont_byte(bytes[i]) {
            count += 1;
        }
        i += 1;
    }
    count
}

/// The byte offset of character number `target`, or `None` when the text
/// has fewer characters.
#[must_use]
pub fn byte_of_char(bytes: &[u8], target: usize) -> (r: Option<usize>)
    ensures
        r matches Some(b) ==> b <= bytes@.len() && is_boundary(bytes@, b as int)
            && chars_before(bytes@, b as int) == target,
        r is None ==> forall|b: int| 0 <= b <= bytes@.len() && is_boundary(bytes@, b)
            ==> chars_before(bytes@, b) != target,
{
    let mut i: usize = 0;
    let mut count: usize = 0;
    while i < bytes.len()
        invariant
            i <= bytes@.len(),
            count == chars_before(bytes@, i as int),
            count <= target,
            count <= i,
        decreases bytes@.len() - i,
    {
        if !is_cont_byte(bytes[i]) {
            if count == target {
                return Some(i);
            }
            count += 1;
        }
        i += 1;
    }
    if count == target {
        return Some(i);
    }
    proof {
        assert forall|b: int| 0 <= b <= bytes@.len() && is_boundary(bytes@, b) implies chars_before(bytes@, b) != target by {
            lemma_chars_mono(bytes@, b, bytes@.len() as int);
        }
    }
    None
}

/// The number of UTF-16 code units in the first `byte` bytes.
#[must_use]
pub fn utf16_offset(bytes: &[u8], byte: usize) -> (r: usize)
    requires
        byte <= bytes@.len(),
        bytes@.len() <= usize::MAX / 2,
    ensures r == utf16_before(bytes@, byte as int),
{
    let mut i: usize = 0;
    let mut count: usize = 0;
    while i < byte
        invariant
            i <= byte,
            byte <= bytes@.len(),
            bytes@.len() <= usize::MAX / 2,
            count == utf16_before(bytes@, i as int),
            count <= 2 * i,
        decreases byte - i,
    {
        let b = bytes[i];
        if !is_cont_byte(b) {
            count += if b >= 0xF0 { 2 } else { 1 };
        }
        i += 1;
    }
    count
}

/// The byte offset of UTF-16 code unit number `target`, or `None` when the
/// text has fewer code units or when `target` falls between the two units of
/// one character.
#[must_use]
pub fn byte_of_utf16(bytes: &[u8], target: usize) -> (r: Option<usize>)
    requires bytes@.len() <= usize::MAX / 2,
    ensures
        r matches Some(b) ==> b <= bytes@.len() && is_boundary(bytes@, b as int)
            && utf16_before(bytes@, b as int) == target,
        r is None ==> forall|b: int| 0 <= b <= bytes@.len() && is_boundary(bytes@, b)
            ==> utf16_before(bytes@, b) != target,
{
    let mut i: usize = 0;
    let mut count: usize = 0;
    while i < bytes.len()
        invariant
            i <= bytes@.len(),
            bytes@.len() <= usize::MAX / 2,
            count == utf16_before(bytes@, i as int),
            count <= target,
            count <= 2 * i,
        decreases bytes@.len() - i,
    {
        let b = bytes[i];
        if !is_cont_byte(b) {
            if count == target {
                return Some(i);
            }
            let width: usize = if b >= 0xF0 { 2 } else { 1 };
            if count + width > target {
                proof {
                    assert(utf16_before(bytes@, i as int + 1) == count + width);
                    assert forall|c: int| 0 <= c <= bytes@.len() && is_boundary(bytes@, c) implies utf16_before(bytes@, c) != target by {
                        if c <= i {
                            lemma_utf16_mono(bytes@, c, i as int);
                        } else {
                            lemma_utf16_mono(bytes@, i as int + 1, c);
                        }
                    }
                }
                return None;
            }
            count += width;
        }
        i += 1;
    }
    if count == target {
        return Some(i);
    }
    proof {
        assert forall|b: int| 0 <= b <= bytes@.len() && is_boundary(bytes@, b) implies utf16_before(bytes@, b) != target by {
            lemma_utf16_mono(bytes@, b, bytes@.len() as int);
        }
    }
    None
}

/// The number of line feeds in the first `byte` bytes, which is the line
/// number of `byte`, counted from zero.
#[must_use]
pub fn line_of(bytes: &[u8], byte: usize) -> (r: usize)
    requires byte <= bytes@.len(),
    ensures r == lines_before(bytes@, byte as int),
{
    let mut i: usize = 0;
    let mut count: usize = 0;
    while i < byte
        invariant
            i <= byte,
            byte <= bytes@.len(),
            count == lines_before(bytes@, i as int),
            count <= i,
        decreases byte - i,
    {
        if bytes[i] == 0x0A {
            count += 1;
        }
        i += 1;
    }
    count
}

/// The byte offset where line number `line` starts, counted from zero, or
/// `None` when the text has fewer lines.
#[must_use]
pub fn line_start(bytes: &[u8], line: usize) -> (r: Option<usize>)
    ensures
        r matches Some(b) ==> b <= bytes@.len() && lines_before(bytes@, b as int) == line
            && (b == 0 || bytes@[b - 1] == 0x0A),
        r is None ==> line > lines_before(bytes@, bytes@.len() as int),
{
    if line == 0 {
        return Some(0);
    }
    let mut i: usize = 0;
    let mut count: usize = 0;
    while i < bytes.len()
        invariant
            i <= bytes@.len(),
            count == lines_before(bytes@, i as int),
            count < line,
            count <= i,
        decreases bytes@.len() - i,
    {
        if bytes[i] == 0x0A {
            count += 1;
            if count == line {
                return Some(i + 1);
            }
        }
        i += 1;
    }
    None
}

} // verus!
