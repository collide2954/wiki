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

## Holes

Each `assume(` and each `external_body` in a crate is a hole. The table gives
the number of holes in each file and the reason for them. `just holes` fails
when the numbers differ.

| File | Holes | Reason |
|:--|:--|:--|
