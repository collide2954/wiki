//! Tables in the wiki mode: a header row, a delimiter row and body rows,
//! as GitHub Flavored Markdown has them.

use crate::Align;

/// Splits a row into the raw text of its cells. A pipe that a backslash
/// escapes, or that is inside a wiki link `[[...]]`, does not split. A
/// pipe at the start or the end of the row does not make an empty cell.
#[must_use]
pub(crate) fn split_row(row: &str) -> Vec<String> {
    let row = row.trim_matches([' ', '\t']);
    let b = row.as_bytes();
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut i = 0;
    let mut plain = 0;
    let mut in_wiki = false;
    let mut ended_with_pipe = false;
    while i < b.len() {
        ended_with_pipe = false;
        match b[i] {
            b'\\' if b.get(i + 1) == Some(&b'|') => {
                cell.push_str(&row[plain..i]);
                cell.push('|');
                i += 2;
                plain = i;
            }
            b'\\' => i += 2,
            b'[' if b.get(i + 1) == Some(&b'[') => {
                in_wiki = true;
                i += 2;
            }
            b']' if in_wiki && b.get(i + 1) == Some(&b']') => {
                in_wiki = false;
                i += 2;
            }
            b'|' if !in_wiki => {
                cell.push_str(&row[plain..i]);
                cells.push(std::mem::take(&mut cell));
                i += 1;
                plain = i;
                ended_with_pipe = true;
            }
            _ => i += 1,
        }
    }
    if !ended_with_pipe {
        cell.push_str(row.get(plain..).unwrap_or(""));
        cells.push(cell);
    }
    if row.starts_with('|') && !cells.is_empty() {
        cells.remove(0);
    }
    cells
        .iter()
        .map(|c| c.trim_matches([' ', '\t']).to_owned())
        .collect()
}

/// Reads a delimiter row, such as `| :-- | :-: | --: |`, or returns `None`.
/// The row must have at least one pipe.
#[must_use]
pub(crate) fn delimiter_row(row: &str) -> Option<Vec<Align>> {
    if !row.contains('|') {
        return None;
    }
    let cells = split_row(row);
    if cells.is_empty() {
        return None;
    }
    cells
        .iter()
        .map(|c| {
            let left = c.starts_with(':');
            let right = c.len() > 1 && c.ends_with(':');
            let dashes = &c[usize::from(left)..c.len() - usize::from(right)];
            if dashes.is_empty() || !dashes.bytes().all(|d| d == b'-') {
                return None;
            }
            Some(match (left, right) {
                (true, true) => Align::Center,
                (true, false) => Align::Left,
                (false, true) => Align::Right,
                (false, false) => Align::None,
            })
        })
        .collect()
}

/// The cells of a row for `n` columns: extra cells are dropped and missing
/// cells are empty.
#[must_use]
pub(crate) fn cells(row: &str, n: usize) -> Vec<String> {
    let mut cells = split_row(row);
    cells.resize(n, String::new());
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_split_at_pipes() {
        assert_eq!(split_row("| a | b |"), ["a", "b"]);
        assert_eq!(split_row("a|b"), ["a", "b"]);
        assert_eq!(split_row("a | b |  "), ["a", "b"]);
        assert_eq!(split_row("| a \\| b | `c\\|d` |"), ["a | b", "`c|d`"]);
        assert_eq!(split_row("[[Page|text]] | x"), ["[[Page|text]]", "x"]);
        assert_eq!(split_row("a \\* b"), ["a \\* b"]);
        assert_eq!(split_row("|"), Vec::<String>::new());
        assert_eq!(split_row("||"), [""]);
    }

    #[test]
    fn delimiter_rows_give_alignment() {
        assert_eq!(
            delimiter_row("| :-- | :-: | --: | --- |"),
            Some(vec![Align::Left, Align::Center, Align::Right, Align::None])
        );
        assert_eq!(delimiter_row("-|-"), Some(vec![Align::None, Align::None]));
        assert_eq!(delimiter_row("| : |"), None);
        assert_eq!(delimiter_row("| -x- |"), None);
        assert_eq!(delimiter_row("---"), None);
        assert_eq!(delimiter_row("|"), None);
    }

    #[test]
    fn cells_pad_and_cut() {
        assert_eq!(cells("a", 2), ["a", ""]);
        assert_eq!(cells("a|b|c", 2), ["a", "b"]);
    }
}
