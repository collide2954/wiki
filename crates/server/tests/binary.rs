//! The server binary starts, serves a request and stops on a signal.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn server() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wiki-server"));
    command
        .env("RUST_LOG", "info")
        .env("NO_COLOR", "1")
        .env_remove("WIKI_ADDR");
    command
}

#[test]
fn serves_a_request_and_stops_on_a_signal() -> TestResult {
    let url = std::env::var("DATABASE_URL")?;
    let mut child = server()
        .env("DATABASE_URL", url)
        .env("WIKI_ADDR", "127.0.0.1:0")
        .stdout(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let mut lines = BufReader::new(stdout).lines();
    let addr = loop {
        let line = lines
            .next()
            .ok_or("the server stopped before it listened")??;
        if let Some(addr) = line.split("listening on ").nth(1) {
            break addr.trim().to_owned();
        }
    };
    let mut stream = TcpStream::connect(&addr)?;
    stream.write_all(b"GET /health HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    let status = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()?;
    assert!(status.success());
    assert!(child.wait()?.success());
    Ok(())
}

#[test]
fn stops_with_an_error_when_a_setting_is_missing() -> TestResult {
    let status = server()
        .env_remove("DATABASE_URL")
        .stdout(Stdio::null())
        .status()?;
    assert_eq!(status.code(), Some(1));
    Ok(())
}

#[test]
fn stops_with_an_error_when_the_database_is_missing() -> TestResult {
    let status = server()
        .env("DATABASE_URL", "postgres://nobody@127.0.0.1:1/none")
        .stdout(Stdio::null())
        .status()?;
    assert_eq!(status.code(), Some(1));
    Ok(())
}
