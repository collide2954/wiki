//! The commit message check (D11, D507, D515).
//!
//! The first line follows Conventional Commits and has 72 characters or
//! fewer. The body has a line `Refs: D<n>, D<n>` that names decisions of the
//! registry. Lines that credit a tool as an author are not allowed.

use crate::{Problems, parse, read, verdict};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::Path;

const TYPES: [&str; 11] = [
    "feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert",
];
const FORBIDDEN: [&str; 3] = ["co-authored-by:", "generated with", "signed-off-by: claude"];

#[derive(Debug, Deserialize)]
struct Registry {
    decision: Vec<Id>,
}

#[derive(Debug, Deserialize)]
struct Id {
    id: String,
}

/// Checks the commit message in `file`.
pub fn check(root: &Path, file: &Path) -> Result<(), Problems> {
    let registry: Registry = parse(&root.join("docs/decisions.toml"))?;
    let known: BTreeSet<String> = registry.decision.into_iter().map(|d| d.id).collect();
    verdict(problems(&read(file)?, &known))
}

/// The problems of one commit message. Lines that start with `#` are comments.
pub fn problems(message: &str, known: &BTreeSet<String>) -> Problems {
    let lines: Vec<&str> = message.lines().filter(|l| !l.starts_with('#')).collect();
    let mut problems = Vec::new();
    let subject = lines.first().copied().unwrap_or_default();
    if subject.chars().count() > 72 {
        problems.push("the first line has more than 72 characters".to_owned());
    }
    if !is_conventional(subject) {
        problems.push(format!(
            "the first line is not `type(scope): summary` with a type of {}",
            TYPES.join(", ")
        ));
    }
    let refs: Vec<&str> = lines
        .iter()
        .filter_map(|l| l.strip_prefix("Refs:"))
        .collect();
    if refs.is_empty() {
        problems.push("the body has no line `Refs: D<n>` (D515)".to_owned());
    }
    for id in refs
        .iter()
        .flat_map(|r| r.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !known.contains(id) {
            problems.push(format!("Refs names {id}, which is not in the registry"));
        }
    }
    for line in &lines {
        let lower = line.to_lowercase();
        if FORBIDDEN
            .iter()
            .any(|f| lower.starts_with(f) || lower.contains(&format!(" {f}")))
        {
            problems.push(format!("the line `{line}` credits a tool as an author"));
        }
    }
    problems
}

fn is_conventional(subject: &str) -> bool {
    let Some((head, summary)) = subject.split_once(": ") else {
        return false;
    };
    let head = head.trim_end_matches('!');
    let kind = head.split_once('(').map_or(head, |(k, scope)| {
        if scope.ends_with(')') && scope.len() > 1 {
            k
        } else {
            ""
        }
    });
    TYPES.contains(&kind) && !summary.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::problems;
    use std::collections::BTreeSet;

    fn known() -> BTreeSet<String> {
        ["D8", "D11"].iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_good_message_passes() {
        let msg = "build(ci): add the gates of S0\n\nThe body.\n\nRefs: D8, D11\n";
        assert_eq!(problems(msg, &known()), Vec::<String>::new());
    }

    #[test]
    fn a_bad_type_fails() {
        assert_ne!(
            problems("added stuff\n\nRefs: D8\n", &known()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_missing_refs_line_fails() {
        assert_ne!(problems("fix: a bug\n", &known()), Vec::<String>::new());
    }

    #[test]
    fn an_unknown_decision_fails() {
        assert_ne!(
            problems("fix: a bug\n\nRefs: D9999\n", &known()),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_tool_credit_fails() {
        let msg = "fix: a bug\n\nRefs: D8\nCo-Authored-By: A Tool <x@example.com>\n";
        assert_ne!(problems(msg, &known()), Vec::<String>::new());
    }

    #[test]
    fn a_long_subject_fails() {
        let msg = format!("fix: {}\n\nRefs: D8\n", "a".repeat(80));
        assert_ne!(problems(&msg, &known()), Vec::<String>::new());
    }
}
