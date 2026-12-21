//! The binary starts and stops with success.

use std::process::Command;

#[test]
fn the_binary_runs() -> std::io::Result<()> {
    let status = Command::new(env!("CARGO_BIN_EXE_wiki-cli")).status()?;
    assert!(status.success());
    Ok(())
}
