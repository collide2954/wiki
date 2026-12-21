//! The word diff of two revisions as HTML (D403). The diff shows the
//! source text. Removed text is in `del`, added text is in `ins`, and a
//! long unchanged run keeps only the lines next to a change.

use crate::{Html, escape_into};
use wiki_diff::Change;

/// The lines of unchanged text that stay next to a change.
const CONTEXT: usize = 2;

/// The fewest lines that fold. A note of fewer lines saves no space.
const FOLD: usize = 4;

/// The diff from `old` to `new`.
#[must_use]
pub fn diff_html(old: &str, new: &str) -> Html {
    let changes = wiki_diff::diff(old, new);
    let mut out = String::from("<pre class=\"diff\">");
    let last = changes.len().saturating_sub(1);
    // True when the text written so far ends at the end of a line.
    let mut line_start = true;
    for (k, change) in changes.iter().enumerate() {
        let text = match change {
            Change::Same(text) => {
                same(text, (k == 0, k == last), line_start, &mut out);
                text
            }
            Change::Removed(text) => {
                tagged("del", text, &mut out);
                text
            }
            Change::Added(text) => {
                tagged("ins", text, &mut out);
                text
            }
        };
        line_start = text.ends_with('\n');
    }
    out.push_str("</pre>\n");
    Html(out)
}

fn tagged(tag: &str, text: &str, out: &mut String) {
    out.push('<');
    out.push_str(tag);
    out.push('>');
    escape_into(text, out);
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}

/// Writes an unchanged run. It keeps the lines next to the change before
/// it and the change after it, and the part of a line that it shares with
/// a change. When `FOLD` or more lines remain, a note of their number
/// takes their place.
fn same(text: &str, (first, last): (bool, bool), line_start: bool, out: &mut String) {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let head = if first {
        0
    } else {
        CONTEXT + usize::from(!line_start)
    };
    let tail = if last {
        0
    } else {
        CONTEXT + usize::from(!text.ends_with('\n'))
    };
    let hidden = lines.len().saturating_sub(head + tail);
    if hidden < FOLD {
        escape_into(text, out);
        return;
    }
    for line in &lines[..head] {
        escape_into(line, out);
    }
    out.push_str("<span class=\"fold\">");
    out.push_str(&hidden.to_string());
    out.push_str(" unchanged lines\n</span>");
    for line in &lines[head + hidden..] {
        escape_into(line, out);
    }
}

#[cfg(test)]
mod tests {
    use super::diff_html;
    use std::fmt::Write as _;

    #[test]
    fn changes_are_marked_and_escaped() {
        assert_eq!(
            diff_html("The <short> allele.", "The long allele."),
            crate::Html(
                "<pre class=\"diff\">The <del>&lt;short&gt;</del><ins>long</ins> allele.</pre>\n"
                    .to_owned()
            )
        );
        assert_eq!(diff_html("", "").as_str(), "<pre class=\"diff\"></pre>\n");
    }

    #[test]
    fn long_unchanged_runs_fold() {
        let lines: String = (1..=20).fold(String::new(), |mut s, n| {
            let _ = writeln!(s, "line {n}");
            s
        });
        let old = format!("{lines}old\n{lines}");
        let new = format!("{lines}new\n{lines}");
        assert_eq!(
            diff_html(&old, &new).as_str(),
            "<pre class=\"diff\"><span class=\"fold\">18 unchanged lines\n</span>line 19\nline 20\n\
             <del>old</del><ins>new</ins>\nline 1\nline 2\n\
             <span class=\"fold\">18 unchanged lines\n</span></pre>\n"
        );
        assert_eq!(
            diff_html(
                "a\nb\nc\nd\ne\nf\ng\nh\nX\n",
                "Y\na\nb\nc\nd\ne\nf\ng\nh\nZ\n"
            )
            .as_str(),
            "<pre class=\"diff\"><ins>Y\n</ins>a\nb\n<span class=\"fold\">4 unchanged lines\n</span>g\nh\n\
             <del>X</del><ins>Z</ins>\n</pre>\n"
        );
        assert_eq!(
            diff_html("a\nb\nc\nd\ne\nX", "a\nb\nc\nd\ne\nY").as_str(),
            "<pre class=\"diff\">a\nb\nc\nd\ne\n<del>X</del><ins>Y</ins></pre>\n"
        );
        assert_eq!(
            diff_html("a\nb\nc\nd\ne\nf\nX", "a\nb\nc\nd\ne\nf\nY").as_str(),
            "<pre class=\"diff\"><span class=\"fold\">4 unchanged lines\n</span>e\nf\n<del>X</del><ins>Y</ins></pre>\n"
        );
        assert_eq!(
            diff_html("x a\nb\nc\n", "y a\nb\nc\n").as_str(),
            "<pre class=\"diff\"><del>x</del><ins>y</ins> a\nb\nc\n</pre>\n"
        );
    }
}
