//! D34, D500: an uncached render of a 100 KB page stays inside its budget.
//! The test does what the server does for each page: it parses the text,
//! finds the wiki links, and renders the page. It runs in a release build
//! through `just budgets`, because a debug build is many times slower.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

#[derive(serde::Deserialize)]
struct Budgets {
    budget: Vec<Budget>,
}

#[derive(serde::Deserialize)]
struct Budget {
    name: String,
    value: f64,
    unit: String,
    percentile: u8,
}

fn budget(name: &str) -> Result<Budget, Box<dyn std::error::Error>> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../budgets.toml");
    let all: Budgets = toml::from_str(&std::fs::read_to_string(path)?)?;
    all.budget
        .into_iter()
        .find(|b| b.name == name)
        .ok_or_else(|| format!("no budget {name}").into())
}

/// A page of about `size` bytes with each kind of block and inline.
fn sample_page(size: usize) -> Result<String, std::fmt::Error> {
    let mut text = String::new();
    let mut n = 0;
    while text.len() < size {
        n += 1;
        writeln!(text, "## Section {n}\n")?;
        writeln!(
            text,
            "The *serotonin transporter* moves **serotonin** back into the neuron, \
             as [[Serotonin transporter|the transporter]] page and [[Page {n}]] say.[^n{n}] \
             See [the source](https://example.org/paper/{n}) and `code {n}` for more. \
             A second sentence adds plain words so that the paragraph has the length \
             of a real one, with a [[Missing page {n}]] link in it.\n"
        )?;
        writeln!(
            text,
            "- One item with _emphasis_\n- Two items\n  - A nested item\n"
        )?;
        writeln!(
            text,
            "| Name | Value |\n|:--|--:|\n| A {n} | 1 |\n| B | [[Page {n}|2]] |\n"
        )?;
        writeln!(text, "> A quote with a [link](/wiki/Page_{n}).\n")?;
        writeln!(text, "```rust\nfn main() {{ let x = {n}; }}\n```\n")?;
        writeln!(text, "[^n{n}]: A note with a [[Page {n}]] link.\n")?;
    }
    Ok(text)
}

#[test]
#[ignore = "measures time; run in a release build through `just budgets`"]
#[expect(
    clippy::print_stderr,
    reason = "the budget run reports the time that it measured"
)]
fn an_uncached_render_of_a_100_kb_page_is_inside_its_budget()
-> Result<(), Box<dyn std::error::Error>> {
    let budget = budget("uncached_render")?;
    assert_eq!(budget.unit, "ms");
    let text = sample_page(100 * 1024)?;
    let mut times = Vec::new();
    for _ in 0..200 {
        let start = Instant::now();
        let parsed = wiki_render::Parsed::new(&text);
        let missing: Vec<String> = parsed
            .links()
            .into_iter()
            .filter(|l| l.starts_with("Missing"))
            .collect();
        let page = parsed.render(&missing);
        times.push(start.elapsed());
        assert!(page.body.as_str().len() > text.len() / 2);
    }
    times.sort();
    let index = (times.len() * usize::from(budget.percentile)).div_ceil(100) - 1;
    let measured = times[index];
    let limit = Duration::from_secs_f64(budget.value / 1000.0);
    eprintln!(
        "uncached_render: p{} {:.2} ms of {:.0} ms ({} bytes)",
        budget.percentile,
        measured.as_secs_f64() * 1000.0,
        budget.value,
        text.len()
    );
    assert!(
        measured <= limit,
        "p{} is {measured:?}, over {limit:?}",
        budget.percentile
    );
    Ok(())
}
