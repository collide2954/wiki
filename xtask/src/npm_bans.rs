//! The npm part of the ban list (D503). `deny.toml` holds the Rust part.

use crate::{Problems, parse, read, verdict};
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bans {
    npm: Vec<Ban>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ban {
    name: String,
    decisions: Vec<String>,
}

/// Fails when `web/package.json` or its lock file names a banned package.
pub fn check(root: &Path) -> Result<(), Problems> {
    let bans: Bans = parse(&root.join("docs/bans.toml"))?;
    let mut problems = Vec::new();
    for file in ["web/package.json", "web/package-lock.json"] {
        let path = root.join(file);
        if !path.exists() {
            continue;
        }
        let text = read(&path)?;
        for ban in &bans.npm {
            if mentions(&text, &ban.name) {
                problems.push(format!(
                    "{file} names {}, which {} rules out",
                    ban.name,
                    ban.decisions.join(", ")
                ));
            }
        }
    }
    verdict(problems)
}

/// True when the JSON text has the package as a key or a path segment.
fn mentions(json: &str, name: &str) -> bool {
    json.contains(&format!("\"{name}\"")) || json.contains(&format!("node_modules/{name}\""))
}

#[cfg(test)]
mod tests {
    use super::mentions;

    #[test]
    fn mentions_finds_keys_and_lock_paths() {
        assert!(mentions(
            r#"{"devDependencies": {"react": "^19"}}"#,
            "react"
        ));
        assert!(mentions(r#"{"node_modules/react": {}}"#, "react"));
        assert!(!mentions(r#"{"react-native-web-thing": "1"}"#, "react"));
    }
}
