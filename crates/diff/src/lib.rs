//! The word diff of the wiki (D403).
//!
//! A text becomes tokens: runs of letters and digits, runs of white space,
//! and single other characters. The histogram method finds tokens that the
//! two texts share, starting from the rarest. The proved function
//! [`script::edit_script`] turns those matches into an edit script, so the
//! result is a correct diff whatever the matcher finds.

mod script;

pub use script::Op;

use std::collections::HashMap;

/// A part of a diff: text that both versions have, or text that one of
/// them has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change<'a> {
    /// Text in both versions.
    Same(&'a str),
    /// Text in the old version only.
    Removed(&'a str),
    /// Text in the new version only.
    Added(&'a str),
}

/// A token with more matches than this in one region is too common to
/// anchor a match, as in the histogram diff of Git.
const MAX_CHAIN: usize = 64;

/// Splits a text into tokens.
#[must_use]
pub fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut class = None;
    for (i, c) in text.char_indices() {
        let this = if c.is_alphanumeric() {
            Some(0)
        } else if c.is_whitespace() {
            Some(1)
        } else {
            None
        };
        if i > start && (this.is_none() || this != class) {
            out.push(&text[start..i]);
            start = i;
        }
        class = this;
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// The diff from `old` to `new`, word by word. The removed and added text
/// of one place come in that order, and equal neighbors are joined.
#[must_use]
pub fn diff<'a>(old: &'a str, new: &'a str) -> Vec<Change<'a>> {
    let (ta, tb) = (tokens(old), tokens(new));
    let mut ids: HashMap<&str, u32> = HashMap::new();
    let mut intern = |t: &'a str| {
        let next = u32::try_from(ids.len()).unwrap_or(u32::MAX);
        *ids.entry(t).or_insert(next)
    };
    let a: Vec<u32> = ta.iter().map(|t| intern(t)).collect();
    let b: Vec<u32> = tb.iter().map(|t| intern(t)).collect();
    let ops = script::edit_script(&a, &b, &matches(&a, &b));
    let (mut i, mut j) = (0, 0);
    let mut out: Vec<Change<'a>> = Vec::new();
    // Each run of removed and added tokens between two kept ones.
    let (mut removed, mut added) = (Span::default(), Span::default());
    let flush = |out: &mut Vec<Change<'a>>, removed: &mut Span, added: &mut Span| {
        if let Some(s) = removed.take(old) {
            out.push(Change::Removed(s));
        }
        if let Some(s) = added.take(new) {
            out.push(Change::Added(s));
        }
    };
    let mut same = Span::default();
    let offsets = |toks: &[&str], text: &str, k: usize| {
        toks.get(k)
            .map_or(text.len(), |t| t.as_ptr() as usize - text.as_ptr() as usize)
    };
    for op in ops {
        match op {
            Op::Keep => {
                flush(&mut out, &mut removed, &mut added);
                same.add(offsets(&tb, new, j), tb[j].len());
                i += 1;
                j += 1;
            }
            Op::Delete => {
                if let Some(s) = same.take(new) {
                    out.push(Change::Same(s));
                }
                removed.add(offsets(&ta, old, i), ta[i].len());
                i += 1;
            }
            Op::Insert => {
                if let Some(s) = same.take(new) {
                    out.push(Change::Same(s));
                }
                added.add(offsets(&tb, new, j), tb[j].len());
                j += 1;
            }
        }
    }
    if let Some(s) = same.take(new) {
        out.push(Change::Same(s));
    }
    flush(&mut out, &mut removed, &mut added);
    out
}

/// A run of neighboring tokens, as a byte range of their text.
#[derive(Default)]
struct Span(Option<(usize, usize)>);

impl Span {
    fn add(&mut self, start: usize, len: usize) {
        self.0 = Some(match self.0 {
            Some((s, _)) => (s, start + len),
            None => (start, start + len),
        });
    }

    fn take<'a>(&mut self, text: &'a str) -> Option<&'a str> {
        self.0.take().and_then(|(s, e)| text.get(s..e))
    }
}

/// The matched token pairs of the histogram method, rising in both texts.
#[must_use]
pub fn matches(a: &[u32], b: &[u32]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut regions = vec![(0, a.len(), 0, b.len())];
    while let Some((mut a0, mut a1, mut b0, mut b1)) = regions.pop() {
        while a0 < a1 && b0 < b1 && a[a0] == b[b0] {
            out.push((a0, b0));
            a0 += 1;
            b0 += 1;
        }
        while a0 < a1 && b0 < b1 && a[a1 - 1] == b[b1 - 1] {
            a1 -= 1;
            b1 -= 1;
            out.push((a1, b1));
        }
        // A region with an empty side has no run, so `best_run` gives none.
        if let Some((sa, sb, len)) = best_run(a, b, (a0, a1), (b0, b1)) {
            out.extend((0..len).map(|k| (sa + k, sb + k)));
            regions.push((a0, sa, b0, sb));
            regions.push((sa + len, a1, sb + len, b1));
        }
    }
    out.sort_unstable();
    out
}

/// The longest common run around the rarest shared token of a region.
fn best_run(
    a: &[u32],
    b: &[u32],
    (a0, a1): (usize, usize),
    (b0, b1): (usize, usize),
) -> Option<(usize, usize, usize)> {
    let mut places: HashMap<u32, Vec<usize>> = HashMap::new();
    for (i, t) in a.iter().enumerate().take(a1).skip(a0) {
        places.entry(*t).or_default().push(i);
    }
    let mut best: Option<(usize, usize, usize, usize)> = None;
    // A token of `b` before `skip` is inside a run already found.
    let mut skip = b0;
    for j in b0..b1 {
        if j < skip {
            continue;
        }
        if let Some(at) = places.get(&b[j]).filter(|at| at.len() <= MAX_CHAIN) {
            for &i in at {
                let (mut sa, mut sb) = (i, j);
                while sa > a0 && sb > b0 && a[sa - 1] == b[sb - 1] {
                    sa -= 1;
                    sb -= 1;
                }
                let (mut ea, mut eb) = (i + 1, j + 1);
                while ea < a1 && eb < b1 && a[ea] == b[eb] {
                    ea += 1;
                    eb += 1;
                }
                let better = best.is_none_or(|(count, len, _, _)| {
                    at.len() < count || (at.len() == count && ea - sa > len)
                });
                if better {
                    best = Some((at.len(), ea - sa, sa, sb));
                }
                skip = skip.max(eb);
            }
        }
    }
    best.map(|(_, len, sa, sb)| (sa, sb, len))
}

#[cfg(test)]
mod tests {
    use super::{Change, MAX_CHAIN, best_run, diff, matches, tokens};
    use proptest::prelude::*;

    #[test]
    fn tokens_are_words_spaces_and_marks() {
        assert_eq!(
            tokens("Gene SLC6A4,  on 17q11.2 — ok"),
            [
                "Gene", " ", "SLC6A4", ",", "  ", "on", " ", "17q11", ".", "2", " ", "—", " ", "ok"
            ]
        );
        assert_eq!(tokens(""), Vec::<&str>::new());
        assert_eq!(tokens("..\n"), [".", ".", "\n"]);
        assert_eq!(tokens("été là"), ["été", " ", "là"]);
    }

    #[test]
    fn a_changed_word_shows_as_removed_and_added() {
        assert_eq!(
            diff("The short allele.", "The long allele."),
            [
                Change::Same("The "),
                Change::Removed("short"),
                Change::Added("long"),
                Change::Same(" allele."),
            ]
        );
        assert_eq!(diff("a", "a"), [Change::Same("a")]);
        assert_eq!(diff("", "new"), [Change::Added("new")]);
        assert_eq!(diff("old", ""), [Change::Removed("old")]);
        assert_eq!(diff("", ""), []);
    }

    #[test]
    fn a_moved_sentence_keeps_the_rarest_words() {
        let old = "Alpha one. Beta two. Gamma three.";
        let new = "Beta two. Alpha one. Gamma three.";
        let changes = diff(old, new);
        assert!(
            changes
                .iter()
                .any(|c| matches!(c, Change::Same(s) if s.ends_with("Gamma three."))),
            "{changes:?}"
        );
    }

    #[test]
    fn common_tokens_do_not_anchor_a_match() {
        let old: Vec<u32> = std::iter::repeat_n(7, 100).collect();
        let new: Vec<u32> = std::iter::once(1)
            .chain(std::iter::repeat_n(7, 100))
            .collect();
        assert_eq!(matches(&old, &new).len(), 100);
        let first = vec![1, 2, 3];
        let second = vec![4, 2, 5];
        assert_eq!(matches(&first, &second), [(1, 1)]);
        let e: Vec<u32> = std::iter::repeat_n(9, 70).chain([1]).collect();
        let f: Vec<u32> = [2]
            .into_iter()
            .chain(std::iter::repeat_n(9, 70))
            .chain([3])
            .collect();
        assert_eq!(matches(&e, &f), Vec::<(usize, usize)>::new());
    }

    #[test]
    fn the_rarest_token_wins_over_a_longer_run() {
        // 1 is once in the old text, 2 is twice.
        assert_eq!(
            best_run(&[1, 2, 2], &[2, 2, 1], (0, 3), (0, 3)),
            Some((0, 2, 1))
        );
        assert_eq!(matches(&[1, 2, 2], &[2, 2, 1]), [(0, 2)]);
    }

    #[test]
    fn among_equally_rare_tokens_the_longest_run_wins() {
        // The runs cross, so only one of them can stay.
        let (old, new) = ([9, 1, 2, 3, 4, 5], [3, 4, 5, 1, 2]);
        assert_eq!(best_run(&old, &new, (0, 6), (0, 5)), Some((3, 0, 3)));
        assert_eq!(matches(&old, &new), [(3, 0), (4, 1), (5, 2)]);
        let (old, new) = ([7, 1, 2, 3, 9], [3, 8, 1, 2, 6]);
        assert_eq!(best_run(&old, &new, (0, 5), (0, 5)), Some((1, 2, 2)));
    }

    #[test]
    fn among_equal_runs_the_first_wins() {
        let (old, new) = ([1, 2, 9, 3, 4], [3, 4, 8, 1, 2]);
        assert_eq!(best_run(&old, &new, (0, 5), (0, 5)), Some((3, 0, 2)));
        assert_eq!(matches(&old, &new), [(3, 0), (4, 1)]);
    }

    #[test]
    fn a_run_grows_back_over_a_common_token() {
        // 7 is too common to start a run, but a run can grow over it.
        let mut old = vec![7; MAX_CHAIN + 6];
        old.extend([1, 3]);
        let end = old.len();
        let new = [4, 7, 7, 1, 5];
        assert_eq!(
            best_run(&old, &new, (0, end), (0, 5)),
            Some((end - 4, 1, 3))
        );
        assert_eq!(
            best_run(&old, &new, (end - 3, end), (2, 5)),
            Some((end - 3, 2, 2))
        );
        assert_eq!(best_run(&old, &new, (0, end), (0, 1)), None);
    }

    #[test]
    fn a_run_grows_forward_to_the_end_of_the_region() {
        let (old, new) = ([5, 1, 2, 3, 6], [8, 1, 2, 3, 9]);
        assert_eq!(best_run(&old, &new, (0, 5), (0, 5)), Some((1, 1, 3)));
        assert_eq!(best_run(&old, &new, (0, 3), (0, 5)), Some((1, 1, 2)));
        assert_eq!(best_run(&old, &new, (0, 5), (0, 3)), Some((1, 1, 2)));
        assert_eq!(matches(&old, &new), [(1, 1), (2, 2), (3, 3)]);
    }

    #[test]
    fn matches_trim_both_ends_and_split_the_middle() {
        let old = [1, 2, 5, 6, 3, 7, 8, 4];
        let new = [1, 2, 9, 3, 6, 4];
        assert_eq!(matches(&old, &new), [(0, 0), (1, 1), (4, 3), (7, 5)]);
        let all: Vec<u32> = (0..10).collect();
        assert_eq!(
            matches(&all, &all),
            (0..10).map(|k| (k, k)).collect::<Vec<_>>()
        );
        assert_eq!(matches(&all, &[]), []);
    }

    #[test]
    fn a_common_token_matches_at_the_ends_only() {
        // 7 is too common to start a run, so only the trims match it.
        let mut old = vec![7; MAX_CHAIN + 6];
        let mut new = old.clone();
        old.push(1);
        new.push(2);
        let pairs: Vec<(usize, usize)> = (0..MAX_CHAIN + 6).map(|k| (k, k)).collect();
        assert_eq!(matches(&old, &new), pairs);
        old.rotate_right(1);
        new.rotate_right(1);
        let shifted: Vec<(usize, usize)> = (1..=MAX_CHAIN + 6).map(|k| (k, k)).collect();
        assert_eq!(matches(&old, &new), shifted);
    }

    #[test]
    fn the_region_after_a_run_starts_at_its_end() {
        // The run [5, 6] starts at 3 in the old text, so its end is 5, not 6.
        // The 8 in the new text keeps the run from growing over the 2.
        assert_eq!(
            matches(&[1, 0, 9, 5, 6, 2, 7], &[3, 5, 6, 8, 2, 4]),
            [(3, 1), (4, 2), (5, 4)]
        );
        // The same, for a run that starts at 3 in the new text.
        assert_eq!(
            matches(&[1, 5, 6, 8, 2, 7], &[3, 0, 9, 5, 6, 2, 4]),
            [(1, 3), (2, 4), (4, 5)]
        );
    }

    #[test]
    fn a_run_grows_forward_over_a_more_common_token() {
        // 7 is twice in the old text, so it cannot replace the run of 1.
        assert_eq!(
            best_run(&[4, 1, 7, 7], &[1, 7, 5], (0, 4), (0, 3)),
            Some((1, 0, 2))
        );
    }

    fn rebuild(changes: &[Change<'_>]) -> (String, String) {
        let (mut old, mut new) = (String::new(), String::new());
        for c in changes {
            match c {
                Change::Same(s) => {
                    old.push_str(s);
                    new.push_str(s);
                }
                Change::Removed(s) => old.push_str(s),
                Change::Added(s) => new.push_str(s),
            }
        }
        (old, new)
    }

    proptest! {
        #[test]
        fn a_diff_rebuilds_both_texts(old in "[ab .\n]{0,40}", new in "[ab .\n]{0,40}") {
            let changes = diff(&old, &new);
            prop_assert_eq!(rebuild(&changes), (old.clone(), new.clone()));
            for pair in changes.windows(2) {
                prop_assert!(!matches!(pair, [Change::Same(_), Change::Same(_)]));
            }
        }

        #[test]
        fn a_diff_of_any_text_rebuilds_it(old in "\\PC{0,60}", new in "\\PC{0,60}") {
            prop_assert_eq!(rebuild(&diff(&old, &new)), (old.clone(), new.clone()));
        }
    }
}
