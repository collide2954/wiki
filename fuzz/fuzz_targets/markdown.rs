//! D120, D162: the parser and the renderer on any text. Neither may panic
//! or hang, and the wiki mode lets no script and no unsafe link through.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|s: &str| {
    let _ = wiki_render::commonmark(s);
    let links = wiki_render::links(s);
    let html = wiki_render::page(s, &links);
    let lower = html.as_str().to_ascii_lowercase();
    assert!(!lower.contains("<script"), "a script tag: {s:?}");
    for attr in ["href=\"", "src=\""] {
        for (i, _) in lower.match_indices(attr) {
            let url = &lower[i + attr.len()..];
            for scheme in ["javascript:", "vbscript:", "data:", "file:"] {
                assert!(!url.starts_with(scheme), "an unsafe link: {s:?}");
            }
        }
    }
});
