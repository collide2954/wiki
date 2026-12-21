//! D403, D162: the word diff of any two texts. The kept and removed parts
//! give back the old text, the kept and added parts give back the new
//! text, and the HTML of the diff has no tag from the texts.
#![no_main]

use libfuzzer_sys::fuzz_target;
use wiki_diff::Change;

fuzz_target!(|s: &str| {
    let (old, new) = s.split_once('\0').unwrap_or((s, ""));
    let changes = wiki_diff::diff(old, new);
    let (mut a, mut b) = (String::new(), String::new());
    for change in &changes {
        match change {
            Change::Same(t) => {
                a.push_str(t);
                b.push_str(t);
            }
            Change::Removed(t) => a.push_str(t),
            Change::Added(t) => b.push_str(t),
        }
    }
    assert_eq!(a, old);
    assert_eq!(b, new);
    let html = wiki_render::diff_html(old, new);
    let inner = html
        .as_str()
        .replace("<pre class=\"diff\">", "")
        .replace("</pre>", "")
        .replace("<del>", "")
        .replace("</del>", "")
        .replace("<ins>", "")
        .replace("</ins>", "")
        .replace("<span class=\"fold\">", "")
        .replace("</span>", "");
    assert!(!inner.contains('<'), "a tag from the text: {s:?}");
});
