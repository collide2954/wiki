//! Project checks that `just ci` runs.
//!
//! Each check reads plain files in the repository and fails with a list of
//! problems. The checks enforce D496 to D500, D503 and D656.

// The checks report to the terminal.
#![allow(clippy::print_stdout, clippy::print_stderr)]

mod budgets;
mod commit;
mod fonts;
mod holes;
mod npm_bans;
mod registry;
mod tables;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The result of one check: a list of problems, empty when the check passes.
pub(crate) type Problems = Vec<String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = repo_root();
    let result = match args.first().map(String::as_str) {
        Some("registry") => {
            let logs: Vec<PathBuf> = args.iter().skip(1).map(PathBuf::from).collect();
            registry::generate(&root, &logs)
        }
        Some("check-registry") => registry::check(&root),
        Some("check-budgets") => budgets::check(&root),
        Some("check-holes") => holes::check(&root),
        Some("check-npm-bans") => npm_bans::check(&root),
        Some("gen-tables") => match (args.get(1), args.get(2), args.get(3), args.get(4)) {
            (Some(u), Some(e), Some(h), Some(o)) => {
                tables::generate(Path::new(u), Path::new(e), h, Path::new(o))
            }
            _ => Err(vec!["give UnicodeData.txt, entities.json, a header and the output file".to_owned()]),
        },
        Some("gen-fonts") => match (args.get(1), args.get(2), args.get(3)) {
            (Some(p), Some(s), Some(v)) => fonts::generate(Path::new(p), Path::new(s), v),
            _ => Err(vec!["give the package folder, the server crate and the version".to_owned()]),
        },
        Some("check-commit") => match args.get(1) {
            Some(file) => commit::check(&root, Path::new(file)),
            None => Err(vec!["give the file of the commit message".to_owned()]),
        },
        _ => Err(vec![
            "usage: xtask registry LOG... | check-registry | check-budgets | check-holes | check-npm-bans | check-commit FILE | gen-tables U E HEADER OUT".to_owned(),
        ]),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problems) => {
            for problem in &problems {
                eprintln!("error: {problem}");
            }
            ExitCode::FAILURE
        }
    }
}

/// The repository root, one folder above this crate.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Reads a file, or returns a problem that names it.
pub(crate) fn read(path: &Path) -> Result<String, Problems> {
    std::fs::read_to_string(path).map_err(|e| vec![format!("cannot read {}: {e}", path.display())])
}

/// Parses TOML, or returns a problem that names the file.
pub(crate) fn parse<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, Problems> {
    toml::from_str(&read(path)?).map_err(|e| vec![format!("cannot parse {}: {e}", path.display())])
}

/// Turns a list of problems into a result.
pub(crate) fn verdict(problems: Problems) -> Result<(), Problems> {
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}
