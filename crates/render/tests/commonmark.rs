//! The examples of the `CommonMark` specification 0.31.2 (D120).
//!
//! `data/commonmark-0.31.2.json` is the file `spec.json` that the
//! specification publishes, with SHA-256
//! d431b29d97b6f73e69d547109cf5081578fac931e72afe95639ebe766c1b2a20.

use serde::Deserialize;

#[derive(Deserialize)]
struct Example {
    markdown: String,
    html: String,
    #[serde(rename = "example")]
    number: u32,
    section: String,
}

fn examples() -> Vec<Example> {
    let data = include_str!("data/commonmark-0.31.2.json");
    serde_json::from_str(data).unwrap_or_default()
}

#[test]
fn every_example_of_the_specification_passes() {
    let all = examples();
    assert_eq!(all.len(), 652);
    let failed: Vec<String> = all
        .iter()
        .filter(|e| wiki_render::commonmark(&e.markdown).as_str() != e.html)
        .map(|e| format!("{} ({})", e.number, e.section))
        .collect();
    assert!(
        failed.is_empty(),
        "{} examples fail: {}",
        failed.len(),
        failed.join(", ")
    );
}

/// The wiki mode of the parser changes the examples with raw HTML, wiki
/// links and tables only. Each other example gives the same HTML, when
/// the renderer adds no heading anchors and no link marks.
#[test]
fn the_wiki_mode_keeps_the_other_examples() {
    let render = wiki_render::Render {
        raw_html: false,
        safe_links: true,
        missing: Some(&[]),
        anchors: false,
    };
    let changed: Vec<u32> = examples()
        .iter()
        .filter(|e| {
            let uses_extension =
                e.markdown.contains('<') || e.markdown.contains("[[") || e.markdown.contains('|');
            let doc = wiki_markdown::parse(&e.markdown, wiki_markdown::Options::wiki());
            !uses_extension && wiki_render::to_html(&doc, render) != e.html
        })
        .map(|e| e.number)
        .collect();
    assert!(
        changed.is_empty(),
        "the wiki mode changes examples {changed:?}"
    );
}
