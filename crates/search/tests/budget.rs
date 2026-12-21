//! D34, D500: a search answer stays inside its budget. The test fills an
//! index with 10,000 pages of made-up words, then times queries of one,
//! two and three words. It runs in a release build through `just budgets`.

use std::time::{Duration, Instant};
use wiki_search::Index;

#[derive(serde::Deserialize)]
struct Budgets {
    budget: Vec<Budget>,
}

#[derive(serde::Deserialize)]
struct Budget {
    name: String,
    value: f64,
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

/// The pages of the test.
const PAGES: usize = 10_000;

/// The words of each page.
const WORDS: usize = 300;

/// A fixed list of 5,000 made-up words.
fn vocabulary() -> Vec<String> {
    const PARTS: [&str; 20] = [
        "ser", "to", "nin", "trans", "por", "ter", "al", "le", "dop", "a", "mine", "gen", "o",
        "type", "pro", "mo", "syn", "ap", "cle", "ft",
    ];
    let mut words = Vec::new();
    for a in PARTS {
        for b in PARTS {
            for c in PARTS {
                if words.len() < 5_000 {
                    words.push(format!("{a}{b}{c}"));
                }
            }
        }
    }
    words
}

/// The next number of a fixed sequence, so each run makes the same pages.
fn next(state: &mut u64) -> usize {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    usize::try_from(*state >> 33).unwrap_or(0)
}

#[test]
#[ignore = "a release build runs it through `just budgets`"]
#[expect(clippy::print_stderr, reason = "the test reports the measured time")]
fn a_search_answer_is_inside_its_budget() -> Result<(), Box<dyn std::error::Error>> {
    let budget = budget("search")?;
    let words = vocabulary();
    // One word in four comes from the first 50, as a real text has common
    // words.
    let pick = |state: &mut u64| {
        let r = next(state);
        let k = if r.is_multiple_of(4) {
            r % 50
        } else {
            r % words.len()
        };
        words[k].as_str()
    };
    let index = Index::new()?;
    let mut state = 1;
    for n in 0..PAGES {
        let text: Vec<&str> = (0..WORDS).map(|_| pick(&mut state)).collect();
        index.put(&format!("Page {n} {}", pick(&mut state)), &text.join(" "))?;
    }
    index.commit()?;
    let mut times = Vec::new();
    for k in 0..300 {
        let query: Vec<&str> = (0..=k % 3).map(|_| pick(&mut state)).collect();
        let query = query.join(" ");
        let start = Instant::now();
        let hits = index.search(&query, 20)?;
        times.push(start.elapsed());
        assert!(hits.len() <= 20);
    }
    times.sort();
    let at = (times.len() * usize::from(budget.percentile)).div_ceil(100) - 1;
    let measured = times[at];
    let limit = Duration::from_secs_f64(budget.value / 1000.0);
    eprintln!(
        "search: p{} {:.2} ms of {:.0} ms ({PAGES} pages)",
        budget.percentile,
        measured.as_secs_f64() * 1000.0,
        budget.value,
    );
    assert!(
        measured <= limit,
        "p{} is {measured:?}, over {limit:?}",
        budget.percentile
    );
    Ok(())
}
