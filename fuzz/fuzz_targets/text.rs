//! D162, D653: the conversions of `Text` against the standard library.
#![no_main]

use libfuzzer_sys::fuzz_target;
use wiki_text::Text;

fuzz_target!(|s: &str| {
    let t = Text::new(s);
    assert_eq!(t.len_chars(), s.chars().count());
    assert_eq!(t.len_utf16(), s.encode_utf16().count());
    assert_eq!(t.line_count(), s.split('\n').count());
    let mut units = 0;
    for (n, (b, c)) in s.char_indices().enumerate() {
        assert_eq!(t.char_of_byte(b), Some(n));
        assert_eq!(t.byte_of_char(n), Some(b));
        assert_eq!(t.utf16_of_byte(b), Some(units));
        assert_eq!(t.byte_of_utf16(units), Some(b));
        if c.len_utf16() == 2 {
            assert_eq!(t.byte_of_utf16(units + 1), None);
        }
        let p = t.position(b);
        assert_eq!(p.and_then(|p| t.byte_of_position(p)), Some(b));
        units += c.len_utf16();
    }
    for b in 0..=s.len() {
        assert_eq!(t.is_boundary(b), s.is_char_boundary(b));
    }
});
