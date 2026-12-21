//! D162: the range functions of the text model against plain arithmetic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use wiki_text::{checked_end, range_contains, range_len};

fuzz_target!(|input: (usize, usize, usize)| {
    let (a, b, c) = input;
    assert_eq!(checked_end(a, b), a.checked_add(b));
    assert_eq!(range_len(a, b), b.checked_sub(a));
    assert_eq!(range_contains(a, b, c), (a..b).contains(&c));
});
