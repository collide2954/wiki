//! The budget file (D500). Each budget names the decisions that set it.

use crate::{Problems, parse, verdict};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Budgets {
    budget: Vec<Budget>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Budget {
    name: String,
    what: String,
    value: f64,
    unit: String,
    percentile: u8,
    decisions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Registry {
    decision: Vec<Id>,
}

#[derive(Debug, Deserialize)]
struct Id {
    id: String,
}

const UNITS: [&str; 4] = ["ms", "s", "KB", "ratio"];

/// Checks `budgets.toml` against the registry.
pub fn check(root: &Path) -> Result<(), Problems> {
    let budgets: Budgets = parse(&root.join("budgets.toml"))?;
    let registry: Registry = parse(&root.join("docs/decisions.toml"))?;
    let known: BTreeSet<String> = registry.decision.into_iter().map(|d| d.id).collect();
    let mut problems = Vec::new();
    let mut names = BTreeSet::new();
    for b in &budgets.budget {
        if !names.insert(b.name.as_str()) {
            problems.push(format!("budget {} appears twice", b.name));
        }
        if b.what.trim().is_empty() {
            problems.push(format!("budget {} has no description", b.name));
        }
        if b.value.is_nan() || b.value <= 0.0 {
            problems.push(format!("budget {} has no positive value", b.name));
        }
        if !UNITS.contains(&b.unit.as_str()) {
            problems.push(format!("budget {} has the unknown unit {}", b.name, b.unit));
        }
        if !(50..=100).contains(&b.percentile) {
            problems.push(format!(
                "budget {} has the percentile {}",
                b.name, b.percentile
            ));
        }
        if b.decisions.is_empty() {
            problems.push(format!("budget {} names no decision", b.name));
        }
        for d in b.decisions.iter().filter(|d| !known.contains(*d)) {
            problems.push(format!(
                "budget {} names {d}, which is not in the registry",
                b.name
            ));
        }
    }
    verdict(problems)
}
