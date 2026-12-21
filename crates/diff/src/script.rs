//! The edit script, with its proof (D659).
//!
//! An edit script walks two token sequences, `a` (the old text) and `b`
//! (the new text), from start to end. Each step keeps one token of both,
//! deletes one token of `a`, or inserts one token of `b`. Verus proves that
//! the script of `edit_script` consumes all of `a` and all of `b`, and that
//! each kept token is the same in both. The proof holds for any list of
//! matches: a match that does not fit is ignored.

// The proof names the two texts `a` and `b`, as the literature of diffs
// does, and a `proof` block is not a statement that takes a semicolon.
#![allow(clippy::many_single_char_names, clippy::semicolon_if_nothing_returned)]

use vstd::prelude::*;

verus! {

/// One step of an edit script.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    /// The token is in both texts.
    Keep,
    /// The token is in the old text only.
    Delete,
    /// The token is in the new text only.
    Insert,
}

/// The positions in `a` and `b` after the steps of `ops`.
pub open spec fn ends(ops: Seq<Op>) -> (int, int)
    decreases ops.len(),
{
    if ops.len() == 0 {
        (0, 0)
    } else {
        let (i, j) = ends(ops.drop_last());
        match ops.last() {
            Op::Keep => (i + 1, j + 1),
            Op::Delete => (i + 1, j),
            Op::Insert => (i, j + 1),
        }
    }
}

/// Each step of `ops` is in bounds, and each kept token is the same in
/// `a` and `b`.
pub open spec fn steps_fit(ops: Seq<Op>, a: Seq<u32>, b: Seq<u32>) -> bool
    decreases ops.len(),
{
    if ops.len() == 0 {
        true
    } else {
        let (i, j) = ends(ops.drop_last());
        steps_fit(ops.drop_last(), a, b) && match ops.last() {
            Op::Keep => 0 <= i < a.len() && 0 <= j < b.len() && a[i] == b[j],
            Op::Delete => 0 <= i < a.len(),
            Op::Insert => 0 <= j < b.len(),
        }
    }
}

/// `ops` is a complete edit script from `a` to `b`.
pub open spec fn is_script(ops: Seq<Op>, a: Seq<u32>, b: Seq<u32>) -> bool {
    steps_fit(ops, a, b) && ends(ops) == (a.len() as int, b.len() as int)
}

proof fn lemma_push(ops: Seq<Op>, op: Op)
    ensures
        ops.push(op).drop_last() == ops,
        ops.push(op).last() == op,
{
    assert(ops.push(op).drop_last() =~= ops);
}

/// Adds one step and keeps the walk in bounds.
fn push_step(
    ops: &mut Vec<Op>,
    op: Op,
    Ghost(a): Ghost<Seq<u32>>,
    Ghost(b): Ghost<Seq<u32>>,
    Ghost(i): Ghost<int>,
    Ghost(j): Ghost<int>,
)
    requires
        steps_fit(old(ops)@, a, b),
        ends(old(ops)@) == (i, j),
        match op {
            Op::Keep => 0 <= i < a.len() && 0 <= j < b.len() && a[i] == b[j],
            Op::Delete => 0 <= i < a.len(),
            Op::Insert => 0 <= j < b.len(),
        },
    ensures
        steps_fit(final(ops)@, a, b),
        ends(final(ops)@) == match op {
            Op::Keep => (i + 1, j + 1),
            Op::Delete => (i + 1, j),
            Op::Insert => (i, j + 1),
        },
{
    let ghost before = ops@;
    ops.push(op);
    proof {
        lemma_push(before, op);
    }
}

/// The edit script from `a` to `b` that keeps the tokens of `matches`.
/// The matches must rise in both texts and name equal tokens; a match
/// that does not is ignored.
pub fn edit_script(a: &[u32], b: &[u32], matches: &[(usize, usize)]) -> (ops: Vec<Op>)
    ensures
        is_script(ops@, a@, b@),
{
    let mut ops: Vec<Op> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    let mut k: usize = 0;
    while k < matches.len()
        invariant
            steps_fit(ops@, a@, b@),
            ends(ops@) == (i as int, j as int),
            i <= a.len(),
            j <= b.len(),
            k <= matches.len(),
        decreases matches.len() - k,
    {
        let (mi, mj) = matches[k];
        if i <= mi && j <= mj && mi < a.len() && mj < b.len() && a[mi] == b[mj] {
            while i < mi
                invariant
                    steps_fit(ops@, a@, b@),
                    ends(ops@) == (i as int, j as int),
                    i <= mi,
                    mi < a.len(),
                decreases mi - i,
            {
                push_step(&mut ops, Op::Delete, Ghost(a@), Ghost(b@), Ghost(i as int), Ghost(j as int));
                i += 1;
            }
            while j < mj
                invariant
                    steps_fit(ops@, a@, b@),
                    ends(ops@) == (i as int, j as int),
                    j <= mj,
                    mj < b.len(),
                decreases mj - j,
            {
                push_step(&mut ops, Op::Insert, Ghost(a@), Ghost(b@), Ghost(i as int), Ghost(j as int));
                j += 1;
            }
            push_step(&mut ops, Op::Keep, Ghost(a@), Ghost(b@), Ghost(i as int), Ghost(j as int));
            i += 1;
            j += 1;
        }
        k += 1;
    }
    while i < a.len()
        invariant
            steps_fit(ops@, a@, b@),
            ends(ops@) == (i as int, j as int),
            i <= a.len(),
            j <= b.len(),
        decreases a.len() - i,
    {
        push_step(&mut ops, Op::Delete, Ghost(a@), Ghost(b@), Ghost(i as int), Ghost(j as int));
        i += 1;
    }
    while j < b.len()
        invariant
            steps_fit(ops@, a@, b@),
            ends(ops@) == (i as int, j as int),
            i == a.len(),
            j <= b.len(),
        decreases b.len() - j,
    {
        push_step(&mut ops, Op::Insert, Ghost(a@), Ghost(b@), Ghost(i as int), Ghost(j as int));
        j += 1;
    }
    ops
}

} // verus!
