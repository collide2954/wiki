//! The text model of the wiki: positions, ranges and their proofs (D653).
//!
//! The functions in the `verus!` block carry specifications that Verus proves
//! (D652, D653). Each specification has a plain English line in
//! `VERIFICATION.md` (D655), and `proptest` tests check the same
//! specifications (D657).

mod offsets;
mod text;

pub use offsets::{
    byte_of_char, byte_of_utf16, char_offset, is_char_boundary, is_cont_byte, line_of, line_start,
    utf16_offset,
};
pub use text::{Position, Text};

use vstd::prelude::*;

verus! {

/// Returns the offset `len` bytes after `start`, or `None` when that offset
/// does not fit in `usize`.
#[must_use]
pub fn checked_end(start: usize, len: usize) -> (end: Option<usize>)
    ensures
        end matches Some(e) ==> e == start + len,
        end is None ==> start + len > usize::MAX,
{
    start.checked_add(len)
}

/// Returns the length of the half-open range `start..end`, or `None` when
/// `start` is after `end`.
#[must_use]
pub fn range_len(start: usize, end: usize) -> (len: Option<usize>)
    ensures
        len matches Some(l) ==> start <= end && l == end - start,
        len is None ==> start > end,
{
    if start <= end {
        Some(end - start)
    } else {
        None
    }
}

/// Tells whether `pos` is inside the half-open range `start..end`.
#[must_use]
pub fn range_contains(start: usize, end: usize, pos: usize) -> (inside: bool)
    ensures
        inside == (start <= pos && pos < end),
{
    start <= pos && pos < end
}

} // verus!

#[cfg(test)]
mod tests {
    use super::{checked_end, range_contains, range_len};
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn checked_end_matches_its_specification(start: usize, len: usize) {
            let wide = u128::try_from(start).unwrap_or(u128::MAX) + u128::try_from(len).unwrap_or(u128::MAX);
            match checked_end(start, len) {
                Some(end) => prop_assert_eq!(u128::try_from(end).unwrap_or(u128::MAX), wide),
                None => prop_assert!(wide > u128::try_from(usize::MAX).unwrap_or(u128::MAX)),
            }
        }

        #[test]
        fn range_len_matches_its_specification(start: usize, end: usize) {
            match range_len(start, end) {
                Some(len) => {
                    prop_assert!(start <= end);
                    prop_assert_eq!(start + len, end);
                }
                None => prop_assert!(start > end),
            }
        }

        #[test]
        fn range_contains_matches_its_specification(start: usize, end: usize, pos: usize) {
            prop_assert_eq!(range_contains(start, end, pos), start <= pos && pos < end);
        }
    }
}
