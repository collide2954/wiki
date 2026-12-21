//! The holes in the proofs (D656).
//!
//! Each `assume(` and each `external_body` in a crate counts as a hole.
//! `VERIFICATION.md` lists the holes of each file in a table under the
//! heading "Holes". The check fails when the counts differ.

use crate::{Problems, read, verdict};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const MARKS: [&str; 2] = ["assume(", "external_body"];

/// Checks the holes in `crates/` against `VERIFICATION.md`.
pub fn check(root: &Path) -> Result<(), Problems> {
    let found = count(root);
    let listed = listed(&read(&root.join("VERIFICATION.md"))?)?;
    let mut problems = Vec::new();
    for (file, n) in &found {
        match listed.get(file) {
            Some(m) if m == n => {}
            Some(m) => problems.push(format!(
                "{file} has {n} holes, but VERIFICATION.md lists {m}"
            )),
            None => problems.push(format!(
                "{file} has {n} holes that VERIFICATION.md does not list"
            )),
        }
    }
    for file in listed.keys().filter(|f| !found.contains_key(*f)) {
        problems.push(format!(
            "VERIFICATION.md lists holes in {file}, which has none"
        ));
    }
    let total: usize = found.values().sum();
    println!("holes: {total} in {} files", found.len());
    verdict(problems)
}

fn count(root: &Path) -> BTreeMap<String, usize> {
    let mut found = BTreeMap::new();
    for file in rust_files(&root.join("crates")) {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let n: usize = MARKS.iter().map(|m| text.matches(m).count()).sum();
        if n > 0 {
            let rel = file
                .strip_prefix(root)
                .unwrap_or(&file)
                .display()
                .to_string();
            found.insert(rel, n);
        }
    }
    found
}

/// Reads the rows `| file | count | reason |` of the table under "## Holes".
fn listed(text: &str) -> Result<BTreeMap<String, usize>, Problems> {
    let section = text
        .split("\n## ")
        .find(|s| s.starts_with("Holes"))
        .ok_or_else(|| vec!["VERIFICATION.md has no section Holes".to_owned()])?;
    let mut listed = BTreeMap::new();
    for line in section.lines().filter(|l| l.starts_with('|')) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if let [file, n, reason, ..] = cells.as_slice()
            && let Ok(n) = n.parse::<usize>()
        {
            if reason.is_empty() {
                return Err(vec![format!("the hole in {file} has no reason")]);
            }
            listed.insert(file.trim_matches('`').to_owned(), n);
        }
    }
    Ok(listed)
}

/// All `.rs` files under `dir`, in a stable order.
pub fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && path.file_name().is_none_or(|n| n != "target") {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::listed;

    #[test]
    fn listed_reads_the_holes_table() -> Result<(), Vec<String>> {
        let text = "# Proofs\n\n## Holes\n\n| File | Holes | Reason |\n|:--|:--|:--|\n| `crates/a/src/lib.rs` | 2 | Loro is outside. |\n";
        let holes = listed(text)?;
        assert_eq!(holes.get("crates/a/src/lib.rs"), Some(&2));
        Ok(())
    }

    #[test]
    fn listed_refuses_a_hole_with_no_reason() {
        let text = "## Holes\n\n| `a.rs` | 1 |  |\n";
        assert!(listed(text).is_err());
    }
}
