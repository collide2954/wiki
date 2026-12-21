//! D120, D162: the parser and the renderer on any text. Neither may panic
//! or hang, and the wiki mode lets no script and no unsafe link through.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|s: &str| {
    let _ = wiki_render::commonmark(s);
    let parsed = wiki_render::Parsed::new(s);
    let page = parsed.render(&parsed.links());
    let lower = format!("{}{}", page.body.as_str(), page.notes.as_str()).to_ascii_lowercase();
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
