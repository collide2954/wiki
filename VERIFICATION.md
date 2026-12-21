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

The specifications count from the start of the text. The functions take
any bytes. The `Text` type gives them valid UTF-8 only, and `proptest` tests
and a fuzz target compare each result with the Rust standard library.

## Holes

Each `assume(` and each `external_body` in a crate is a hole. The table gives
the number of holes in each file and the reason for them. `just holes` fails
when the numbers differ.

| File | Holes | Reason |
|:--|:--|:--|
