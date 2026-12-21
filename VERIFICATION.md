# Verification

Verus proves the functions in the `verus!` blocks of the crates. This file
gives each specification in plain English. Brett approves a specification
before its proof is written. Each proved function also has `proptest` tests
against the same specification.

`just proofs` runs Verus. The pinned version and the SHA-256 of its archive
are in the `justfile`.

## Specifications

| Crate | Function | Specification | Approved |
|:--|:--|:--|:--|
| `wiki-text` | `checked_end` | The result is the start plus the length. The result is empty when that sum does not fit in `usize`. | No |
| `wiki-text` | `range_len` | The result is the end minus the start. The result is empty when the start is after the end. | No |
| `wiki-text` | `range_contains` | The result is true when the start is at or before the position and the position is before the end. | No |
| `wiki-text` | `is_cont_byte` | The result is true when the byte is from `0x80` to `0xBF`, so it continues a character. | No |
| `wiki-text` | `is_char_boundary` | The result is true when the offset is at the end of the text, or at a byte that starts a character. | No |
| `wiki-text` | `char_offset` | The result is the number of characters in the bytes before the offset. | No |
| `wiki-text` | `byte_of_char` | The result is a boundary with exactly that number of characters before it. The result is empty when no boundary has that number. | No |
| `wiki-text` | `utf16_offset` | The result is the number of UTF-16 code units in the bytes before the offset. A character that starts with `0xF0` or above counts as two units. | No |
| `wiki-text` | `byte_of_utf16` | The result is a boundary with exactly that number of UTF-16 code units before it. The result is empty when no boundary has that number, for example inside a pair of units. | No |
| `wiki-text` | `line_of` | The result is the number of line feeds in the bytes before the offset. | No |
| `wiki-text` | `line_start` | The result is an offset with exactly that number of line feeds before it. The offset is at the start of the text or just after a line feed. The result is empty when the text has fewer line feeds. | No |
| `wiki-markdown` | `skip_spaces_tabs` | The result is at or after the start and at or before the end. Each byte before it is a space or a tab, and the byte at it is not. The result is after the start when the byte at the start is a space or a tab. | No |
| `wiki-markdown` | `run_end` | The result is at or after the start and at or before the end. Each byte before it is the given byte, and the byte at it is not. The result is after the start when the byte at the start is the given byte. | No |
| `wiki-markdown` | `find_byte` | The result is the first offset at or after the start that holds the given byte. The result is empty when no such offset exists. | No |
| `wiki-markdown` | `digits_end` | The result is at most the given count after the start. Each byte before it is a digit of the American Standard Code for Information Interchange (ASCII). It stops at the first other byte. The result is after the start when the count is not zero and the byte at the start is a digit. | No |
| `wiki-markdown` | `hex_end` | The same as `digits_end`, for ASCII hex digits. | No |
| `wiki-markdown` | `alnum_end` | The same as `run_end`, for ASCII letters and digits. | No |
| `wiki-markdown` | `is_hex_byte` | The result is true for an ASCII hex digit. | No |
| `wiki-markdown` | `is_alnum_byte` | The result is true for an ASCII letter or digit. | No |
| `wiki-markdown` | `step` | The result is after the given offset and at or before the length. It is the next offset that the parser gives, when that offset is after the given one and in bounds. | No |
| `wiki-diff` | `push_step` | The steps fit both texts before and after the call. The step moves the end of the steps by one token in the old text, the new text or both. A kept step needs equal tokens at the two ends. | No |
| `wiki-diff` | `edit_script` | The steps are an edit script of the two texts. Each kept step joins equal tokens. The steps cover each token of the two texts once, in order, and end at the end of both. Matches that do not fit are ignored. | No |

The specifications of `wiki-text` count from the start of the text. The
functions take any bytes. The `Text` type gives them valid UTF-8 only, and `proptest` tests
and a fuzz target compare each result with the Rust standard library.

The proof of `wiki-diff` covers the script that the diff gives. The choice
of matches has no proof. `proptest` tests check that the kept and removed
parts give back the old text. They also check that the kept and added
parts give back the new text.

The scans of `wiki-markdown` are the loops of the parser that move forward
through a line. The parser takes each step of its inline loop through
`step`, so that loop ends. The CommonMark specification tests and a fuzz
target check the parser as a whole.

## Holes

Each `assume(` and each `external_body` in a crate is a hole. The table gives
the number of holes in each file and the reason for them. `just holes` fails
when the numbers differ.

| File | Holes | Reason |
|:--|:--|:--|
