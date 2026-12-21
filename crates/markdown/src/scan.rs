//! The byte scans of the parser, with their proofs (D653).
//!
//! Each scan starts at an offset in a slice of bytes and returns an offset.
//! Verus proves that the result is in bounds, that it is never before the
//! start, and that it is after the start when the byte at the start matches.
//! So each loop of the parser that uses a scan to move forward ends.

// Verus proves plain comparisons. It has no specification for the
// `contains` method of a range, so the comparisons stay as they are.
#![allow(clippy::manual_range_contains)]

use vstd::prelude::*;

verus! {

/// True for a space or a tab.
pub open spec fn is_space_or_tab(c: u8) -> bool {
    c == 0x20 || c == 0x09
}

/// True for an ASCII digit.
pub open spec fn is_digit(c: u8) -> bool {
    0x30 <= c <= 0x39
}

/// True for an ASCII letter or digit.
pub open spec fn is_alnum(c: u8) -> bool {
    is_digit(c) || (0x41 <= c <= 0x5A) || (0x61 <= c <= 0x7A)
}

/// True for an ASCII hex digit.
pub open spec fn is_hex(c: u8) -> bool {
    is_digit(c) || (0x41 <= c <= 0x46) || (0x61 <= c <= 0x66)
}

/// The offset after the spaces and tabs that start at `i`.
#[must_use]
pub fn skip_spaces_tabs(b: &[u8], i: usize) -> (j: usize)
    requires
        i <= b@.len(),
    ensures
        i <= j <= b@.len(),
        forall|k: int| i <= k < j ==> is_space_or_tab(#[trigger] b@[k]),
        j < b@.len() ==> !is_space_or_tab(b@[j as int]),
        (i < b@.len() && is_space_or_tab(b@[i as int])) ==> j > i,
{
    let mut j = i;
    while j < b.len() && (b[j] == 0x20 || b[j] == 0x09)
        invariant
            i <= j <= b@.len(),
            forall|k: int| i <= k < j ==> is_space_or_tab(#[trigger] b@[k]),
        decreases b@.len() - j,
    {
        j += 1;
    }
    j
}

/// The offset after the run of byte `c` that starts at `i`.
#[must_use]
pub fn run_end(b: &[u8], i: usize, c: u8) -> (j: usize)
    requires
        i <= b@.len(),
    ensures
        i <= j <= b@.len(),
        forall|k: int| i <= k < j ==> #[trigger] b@[k] == c,
        j < b@.len() ==> b@[j as int] != c,
        (i < b@.len() && b@[i as int] == c) ==> j > i,
{
    let mut j = i;
    while j < b.len() && b[j] == c
        invariant
            i <= j <= b@.len(),
            forall|k: int| i <= k < j ==> #[trigger] b@[k] == c,
        decreases b@.len() - j,
    {
        j += 1;
    }
    j
}

/// The first offset at or after `i` that holds byte `c`, or `None`.
#[must_use]
pub fn find_byte(b: &[u8], i: usize, c: u8) -> (r: Option<usize>)
    requires
        i <= b@.len(),
    ensures
        r matches Some(j) ==> i <= j < b@.len() && b@[j as int] == c
            && forall|k: int| i <= k < j ==> #[trigger] b@[k] != c,
        r is None ==> forall|k: int| i <= k < b@.len() ==> #[trigger] b@[k] != c,
{
    let mut j = i;
    while j < b.len()
        invariant
            i <= j <= b@.len(),
            forall|k: int| i <= k < j ==> #[trigger] b@[k] != c,
        decreases b@.len() - j,
    {
        if b[j] == c {
            return Some(j);
        }
        j += 1;
    }
    None
}

/// The offset after at most `max` ASCII digits that start at `i`.
#[must_use]
pub fn digits_end(b: &[u8], i: usize, max: usize) -> (j: usize)
    requires
        i <= b@.len(),
    ensures
        i <= j <= b@.len(),
        j - i <= max,
        forall|k: int| i <= k < j ==> is_digit(#[trigger] b@[k]),
        (j < b@.len() && j - i < max) ==> !is_digit(b@[j as int]),
        (i < b@.len() && max > 0 && is_digit(b@[i as int])) ==> j > i,
{
    let mut j = i;
    while j < b.len() && j - i < max && 0x30 <= b[j] && b[j] <= 0x39
        invariant
            i <= j <= b@.len(),
            j - i <= max,
            forall|k: int| i <= k < j ==> is_digit(#[trigger] b@[k]),
        decreases b@.len() - j,
    {
        j += 1;
    }
    j
}

/// The offset after at most `max` ASCII hex digits that start at `i`.
#[must_use]
pub fn hex_end(b: &[u8], i: usize, max: usize) -> (j: usize)
    requires
        i <= b@.len(),
    ensures
        i <= j <= b@.len(),
        j - i <= max,
        forall|k: int| i <= k < j ==> is_hex(#[trigger] b@[k]),
        (j < b@.len() && j - i < max) ==> !is_hex(b@[j as int]),
        (i < b@.len() && max > 0 && is_hex(b@[i as int])) ==> j > i,
{
    let mut j = i;
    while j < b.len() && j - i < max && is_hex_byte(b[j])
        invariant
            i <= j <= b@.len(),
            j - i <= max,
            forall|k: int| i <= k < j ==> is_hex(#[trigger] b@[k]),
        decreases b@.len() - j,
    {
        j += 1;
    }
    j
}

/// The offset after the ASCII letters and digits that start at `i`.
#[must_use]
pub fn alnum_end(b: &[u8], i: usize) -> (j: usize)
    requires
        i <= b@.len(),
    ensures
        i <= j <= b@.len(),
        forall|k: int| i <= k < j ==> is_alnum(#[trigger] b@[k]),
        j < b@.len() ==> !is_alnum(b@[j as int]),
        (i < b@.len() && is_alnum(b@[i as int])) ==> j > i,
{
    let mut j = i;
    while j < b.len() && is_alnum_byte(b[j])
        invariant
            i <= j <= b@.len(),
            forall|k: int| i <= k < j ==> is_alnum(#[trigger] b@[k]),
        decreases b@.len() - j,
    {
        j += 1;
    }
    j
}

/// True for an ASCII hex digit.
#[must_use]
pub fn is_hex_byte(c: u8) -> (r: bool)
    ensures
        r == is_hex(c),
{
    (0x30 <= c && c <= 0x39) || (0x41 <= c && c <= 0x46) || (0x61 <= c && c <= 0x66)
}

/// True for an ASCII letter or digit.
#[must_use]
pub fn is_alnum_byte(c: u8) -> (r: bool)
    ensures
        r == is_alnum(c),
{
    (0x30 <= c && c <= 0x39) || (0x41 <= c && c <= 0x5A) || (0x61 <= c && c <= 0x7A)
}

/// The offset after one step of a scan loop: the larger of `next` and
/// `i + 1`, but never past the end. The parser takes each step of its
/// inline loop through this function, so the loop ends.
#[must_use]
pub fn step(len: usize, i: usize, next: usize) -> (j: usize)
    requires
        i < len,
    ensures
        i < j <= len,
        (i < next && next <= len) ==> j == next,
{
    if i < next && next <= len { next } else { i + 1 }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn scans_stop_at_the_first_other_byte() {
        let b = b"  \tx###y12a3F!";
        assert_eq!(skip_spaces_tabs(b, 0), 3);
        assert_eq!(skip_spaces_tabs(b, 3), 3);
        assert_eq!(run_end(b, 4, b'#'), 7);
        assert_eq!(find_byte(b, 0, b'y'), Some(7));
        assert_eq!(find_byte(b, 8, b'y'), None);
        assert_eq!(digits_end(b, 8, 9), 10);
        assert_eq!(digits_end(b, 8, 1), 9);
        assert_eq!(hex_end(b, 8, 9), 13);
        assert_eq!(alnum_end(b, 7), 13);
        assert_eq!(step(5, 1, 3), 3);
        assert_eq!(step(5, 1, 1), 2);
        assert_eq!(step(5, 4, 9), 5);
    }

    proptest! {
        #[test]
        fn scans_stay_in_bounds_and_advance(b in proptest::collection::vec(any::<u8>(), 0..40), i in 0usize..41, c in any::<u8>()) {
            let i = i.min(b.len());
            for j in [skip_spaces_tabs(&b, i), run_end(&b, i, c), digits_end(&b, i, 9), hex_end(&b, i, 6), alnum_end(&b, i)] {
                prop_assert!(i <= j && j <= b.len());
            }
            if i < b.len() {
                prop_assert!(run_end(&b, i, b[i]) > i);
                prop_assert_eq!(find_byte(&b, i, b[i]), Some(i));
            }
        }
    }
}
