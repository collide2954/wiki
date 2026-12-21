//! The inline phase (`CommonMark` 0.31.2, section 6), after the reference
//! implementation commonmark.js: a delimiter stack for emphasis and a
//! bracket stack for links and images.

use std::collections::{HashMap, HashSet};

use crate::escape::{is_escapable, normalize_label, normalize_uri, unescape};
use crate::{Inline, Options, entity, html, scan, unicode};

/// Link reference definitions and footnote labels of a page.
#[derive(Debug, Default)]
pub(crate) struct Refs {
    /// Normalized label to destination and title.
    pub(crate) links: HashMap<String, (String, String)>,
    /// Normalized labels of the footnote definitions.
    pub(crate) notes: HashSet<String>,
}

/// Parses the inline content of one block.
#[must_use]
pub(crate) fn parse(subject: &str, refs: &Refs, options: Options) -> Vec<Inline> {
    let mut p = Inlines::new(subject, refs, options.wiki, false);
    p.run();
    p.collect(ROOT)
}

const ROOT: usize = 0;

enum Kind {
    Root,
    Text(String),
    Soft,
    Hard,
    Code(String),
    Html(String),
    Emph,
    Strong,
    Link(String, String),
    Image(String, String),
    Leaf(Inline),
}

struct Node {
    kind: Kind,
    parent: Option<usize>,
    first: Option<usize>,
    last: Option<usize>,
    prev: Option<usize>,
    next: Option<usize>,
}

#[allow(clippy::struct_excessive_bools)] // the flags of a delimiter run in the specification
struct Delim {
    node: usize,
    ch: u8,
    num: usize,
    orig: usize,
    can_open: bool,
    can_close: bool,
    prev: Option<usize>,
    next: Option<usize>,
}

#[allow(clippy::struct_excessive_bools)] // the flags of a bracket in the specification
struct Bracket {
    node: usize,
    prev_delim: Option<usize>,
    index: usize,
    image: bool,
    active: bool,
    followed: bool,
}

struct Inlines<'a> {
    s: &'a str,
    b: &'a [u8],
    pos: usize,
    refs: &'a Refs,
    wiki: bool,
    in_link: bool,
    nodes: Vec<Node>,
    delims: Vec<Delim>,
    top: Option<usize>,
    brackets: Vec<Bracket>,
    no_closer: HashSet<usize>,
}

impl<'a> Inlines<'a> {
    fn new(s: &'a str, refs: &'a Refs, wiki: bool, in_link: bool) -> Self {
        Self {
            s,
            b: s.as_bytes(),
            pos: 0,
            refs,
            wiki,
            in_link,
            nodes: vec![Node::new(Kind::Root)],
            delims: Vec::new(),
            top: None,
            brackets: Vec::new(),
            no_closer: HashSet::new(),
        }
    }

    fn run(&mut self) {
        while self.pos < self.b.len() {
            let start = self.pos;
            match self.b[start] {
                b'\n' => self.newline(),
                b'\\' => self.backslash(),
                b'`' => self.backticks(),
                c @ (b'*' | b'_') => self.delim(c),
                b'[' => self.open_bracket(),
                b'!' => self.bang(),
                b']' => self.close_bracket(),
                b'<' => self.less_than(),
                b'&' => self.entity(),
                _ => self.string(),
            }
            // Each handler moves forward. `step` makes this a fact that
            // Verus proves, so the loop ends.
            self.pos = scan::step(self.b.len(), start, self.pos);
        }
        self.process_emphasis(None);
    }

    // The tree of inline nodes.

    fn add(&mut self, kind: Kind) -> usize {
        let i = self.nodes.len();
        self.nodes.push(Node::new(kind));
        self.append(ROOT, i);
        i
    }

    fn text(&mut self, s: &str) -> usize {
        self.add(Kind::Text(s.to_owned()))
    }

    fn append(&mut self, parent: usize, child: usize) {
        let last = self.nodes[parent].last;
        let n = &mut self.nodes[child];
        n.parent = Some(parent);
        n.prev = last;
        n.next = None;
        match last {
            Some(l) => self.nodes[l].next = Some(child),
            None => self.nodes[parent].first = Some(child),
        }
        self.nodes[parent].last = Some(child);
    }

    fn unlink(&mut self, n: usize) {
        let (parent, prev, next) = (self.nodes[n].parent, self.nodes[n].prev, self.nodes[n].next);
        match prev {
            Some(p) => self.nodes[p].next = next,
            None => {
                if let Some(pa) = parent {
                    self.nodes[pa].first = next;
                }
            }
        }
        match next {
            Some(x) => self.nodes[x].prev = prev,
            None => {
                if let Some(pa) = parent {
                    self.nodes[pa].last = prev;
                }
            }
        }
        let node = &mut self.nodes[n];
        node.parent = None;
        node.prev = None;
        node.next = None;
    }

    fn insert_after(&mut self, n: usize, sibling: usize) {
        self.unlink(sibling);
        let (parent, next) = (self.nodes[n].parent, self.nodes[n].next);
        let s = &mut self.nodes[sibling];
        s.parent = parent;
        s.prev = Some(n);
        s.next = next;
        match next {
            Some(x) => self.nodes[x].prev = Some(sibling),
            None => {
                if let Some(pa) = parent {
                    self.nodes[pa].last = Some(sibling);
                }
            }
        }
        self.nodes[n].next = Some(sibling);
    }

    /// Takes the children of `parent` out as inline content. Neighbouring
    /// text joins into one node.
    fn collect(&mut self, parent: usize) -> Vec<Inline> {
        let mut out: Vec<Inline> = Vec::new();
        let mut cur = self.nodes[parent].first;
        while let Some(n) = cur {
            cur = self.nodes[n].next;
            let item = match std::mem::replace(&mut self.nodes[n].kind, Kind::Root) {
                Kind::Root => continue,
                Kind::Text(t) => {
                    if let Some(Inline::Text(prev)) = out.last_mut() {
                        prev.push_str(&t);
                        continue;
                    }
                    if t.is_empty() {
                        continue;
                    }
                    Inline::Text(t)
                }
                Kind::Soft => Inline::SoftBreak,
                Kind::Hard => Inline::HardBreak,
                Kind::Code(c) => Inline::Code(c),
                Kind::Html(h) => Inline::Html(h),
                Kind::Emph => Inline::Emphasis(self.collect(n)),
                Kind::Strong => Inline::Strong(self.collect(n)),
                Kind::Link(destination, title) => Inline::Link {
                    destination,
                    title,
                    content: self.collect(n),
                },
                Kind::Image(destination, title) => Inline::Image {
                    destination,
                    title,
                    content: self.collect(n),
                },
                Kind::Leaf(i) => i,
            };
            out.push(item);
        }
        out
    }

    // The handlers. Each one starts at `self.pos` and moves it forward.

    fn newline(&mut self) {
        self.pos += 1;
        let mut hard = false;
        if let Some(last) = self.nodes[ROOT].last
            && let Kind::Text(t) = &mut self.nodes[last].kind
            && t.ends_with(' ')
        {
            hard = t.ends_with("  ");
            let keep = t.trim_end_matches(' ').len();
            t.truncate(keep);
        }
        self.add(if hard { Kind::Hard } else { Kind::Soft });
        while self.b.get(self.pos) == Some(&b' ') {
            self.pos += 1;
        }
    }

    fn backslash(&mut self) {
        self.pos += 1;
        match self.b.get(self.pos) {
            Some(b'\n') => {
                self.pos += 1;
                self.add(Kind::Hard);
            }
            Some(&c) if is_escapable(c) => {
                self.text(&self.s[self.pos..=self.pos]);
                self.pos += 1;
            }
            _ => {
                self.text("\\");
            }
        }
    }

    fn backticks(&mut self) {
        let start = self.pos;
        let open_end = scan::run_end(self.b, start, b'`');
        let n = open_end - start;
        if !self.no_closer.contains(&n) {
            let mut j = open_end;
            while let Some(k) = scan::find_byte(self.b, j, b'`') {
                let e = scan::run_end(self.b, k, b'`');
                if e - k == n {
                    let content = self.s[open_end..k].replace('\n', " ");
                    let strip = content.starts_with(' ')
                        && content.ends_with(' ')
                        && content.bytes().any(|c| c != b' ');
                    let code = if strip {
                        content[1..content.len() - 1].to_owned()
                    } else {
                        content
                    };
                    self.add(Kind::Code(code));
                    self.pos = e;
                    return;
                }
                j = e;
            }
            // No run of this length follows, so none follows a later one.
            self.no_closer.insert(n);
        }
        self.text(&self.s[start..open_end]);
        self.pos = open_end;
    }

    fn delim(&mut self, c: u8) {
        let start = self.pos;
        let end = scan::run_end(self.b, start, c);
        let before = self.s[..start].chars().next_back().unwrap_or('\n');
        let after = self.s[end..].chars().next().unwrap_or('\n');
        let after_space = unicode::is_whitespace(after);
        let after_punct = unicode::is_punctuation(after);
        let before_space = unicode::is_whitespace(before);
        let before_punct = unicode::is_punctuation(before);
        let left = !after_space && (!after_punct || before_space || before_punct);
        let right = !before_space && (!before_punct || after_space || after_punct);
        let (can_open, can_close) = if c == b'_' {
            (
                left && (!right || before_punct),
                right && (!left || after_punct),
            )
        } else {
            (left, right)
        };
        let node = self.text(&self.s[start..end]);
        self.pos = end;
        if can_open || can_close {
            let i = self.delims.len();
            self.delims.push(Delim {
                node,
                ch: c,
                num: end - start,
                orig: end - start,
                can_open,
                can_close,
                prev: self.top,
                next: None,
            });
            if let Some(t) = self.top {
                self.delims[t].next = Some(i);
            }
            self.top = Some(i);
        }
    }

    fn add_bracket(&mut self, node: usize, index: usize, image: bool) {
        if let Some(b) = self.brackets.last_mut() {
            b.followed = true;
        }
        self.brackets.push(Bracket {
            node,
            prev_delim: self.top,
            index,
            image,
            active: true,
            followed: false,
        });
    }

    fn open_bracket(&mut self) {
        if self.wiki && !self.in_link {
            match self.b.get(self.pos + 1) {
                Some(b'[') if self.wiki_link() => return,
                Some(b'^') if self.footnote_ref() => return,
                _ => {}
            }
        }
        let start = self.pos;
        self.pos += 1;
        let node = self.text("[");
        if !self.in_link {
            self.add_bracket(node, start, false);
        }
    }

    fn bang(&mut self) {
        let start = self.pos;
        self.pos += 1;
        if self.b.get(self.pos) == Some(&b'[') && !self.in_link {
            self.pos += 1;
            let node = self.text("![");
            self.add_bracket(node, start + 1, true);
        } else {
            self.text("!");
        }
    }

    fn close_bracket(&mut self) {
        self.pos += 1;
        let start = self.pos;
        let Some(opener) = self.brackets.last() else {
            self.text("]");
            return;
        };
        if !opener.active {
            self.text("]");
            self.brackets.pop();
            return;
        }
        let (image, index, followed, opener_node, prev_delim) = (
            opener.image,
            opener.index,
            opener.followed,
            opener.node,
            opener.prev_delim,
        );

        let mut link = self.inline_link(start);
        if link.is_none() {
            let label_end = link_label(self.b, start);
            let label = match label_end {
                Some(e) if e - start > 2 => Some(&self.s[start..e]),
                _ if !followed => Some(&self.s[index..start]),
                _ => None,
            };
            if let Some((d, t)) = label.and_then(|l| self.refs.links.get(&normalize_label(l))) {
                link = Some((d.clone(), t.clone(), label_end.unwrap_or(start)));
            }
        }

        let Some((destination, title, end)) = link else {
            self.brackets.pop();
            self.pos = start;
            self.text("]");
            return;
        };
        self.pos = end;
        let node = self.add(if image {
            Kind::Image(destination, title)
        } else {
            Kind::Link(destination, title)
        });
        let mut cur = self.nodes[opener_node].next;
        while let Some(n) = cur {
            if n == node {
                break;
            }
            cur = self.nodes[n].next;
            self.unlink(n);
            self.append(node, n);
        }
        self.process_emphasis(prev_delim);
        self.brackets.pop();
        self.unlink(opener_node);
        if !image {
            // A link may not hold another link.
            for b in &mut self.brackets {
                if !b.image {
                    b.active = false;
                }
            }
        }
    }

    /// Reads `(destination "title")` at `start`, and returns the
    /// destination, the title and the offset after `)`.
    fn inline_link(&self, start: usize) -> Option<(String, String, usize)> {
        if self.b.get(start) != Some(&b'(') {
            return None;
        }
        let i = spnl(self.b, start + 1);
        let (dest, after_dest) = link_destination(self.s, i)?;
        let j = spnl(self.b, after_dest);
        let mut title = String::new();
        let mut k = j;
        if j > after_dest
            && let Some((t, e)) = link_title(self.s, j)
        {
            title = t;
            k = spnl(self.b, e);
        }
        (self.b.get(k) == Some(&b')')).then(|| (dest, title, k + 1))
    }

    fn less_than(&mut self) {
        let rest = &self.s[self.pos..];
        if !self.in_link
            && let Some((dest, text, len)) = autolink(rest)
        {
            self.add(Kind::Link(dest, String::new()));
            let link = self.nodes[ROOT].last.unwrap_or(ROOT);
            let t = self.nodes.len();
            self.nodes.push(Node::new(Kind::Text(text)));
            self.append(link, t);
            self.pos += len;
            return;
        }
        if !self.wiki
            && let Some(n) = html::inline_len(rest)
        {
            self.add(Kind::Html(rest[..n].to_owned()));
            self.pos += n;
            return;
        }
        self.text("<");
        self.pos += 1;
    }

    fn entity(&mut self) {
        if let Some((text, end)) = entity::decode(self.s, self.pos) {
            self.add(Kind::Text(text));
            self.pos = end;
        } else {
            self.text("&");
            self.pos += 1;
        }
    }

    fn string(&mut self) {
        let start = self.pos;
        let mut end = start + 1;
        while end < self.b.len() && !is_special(self.b[end]) {
            end += 1;
        }
        // A special byte is ASCII, so `end` is on a character boundary.
        while !self.s.is_char_boundary(end) {
            end += 1;
        }
        self.text(&self.s[start..end]);
        self.pos = end;
    }

    /// Reads `[[Page]]`, `[[Page|text]]` or `[[Page#Section|text]]`.
    fn wiki_link(&mut self) -> bool {
        let start = self.pos + 2;
        let mut j = start;
        while j < self.b.len() {
            match self.b[j] {
                b']' => break,
                b'[' | b'\n' => return false,
                _ => j += 1,
            }
        }
        if self.b.get(j + 1) != Some(&b']') {
            return false;
        }
        let inner = &self.s[start..j];
        let (target, text) = match inner.split_once('|') {
            Some((t, x)) => (t, Some(x)),
            None => (inner, None),
        };
        let (page, section) = match target.split_once('#') {
            Some((p, s)) => (p, Some(s.trim())),
            None => (target, None),
        };
        if page
            .chars()
            .any(|c| matches!(c, '<' | '>' | '{' | '}' | '/') || c.is_control())
        {
            return false;
        }
        let page = page
            .replace('_', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let section = section.filter(|s| !s.is_empty()).map(str::to_owned);
        if page.is_empty() && section.is_none() {
            return false;
        }
        let content = match text.map(str::trim) {
            Some(t) if !t.is_empty() => {
                let mut sub = Inlines::new(t, self.refs, true, true);
                sub.run();
                sub.collect(ROOT)
            }
            _ => Vec::new(),
        };
        if let Some(b) = self.brackets.last_mut() {
            b.followed = true;
        }
        self.add(Kind::Leaf(Inline::WikiLink {
            target: page,
            section,
            content,
        }));
        self.pos = j + 2;
        true
    }

    /// Reads `[^label]` when the page defines that footnote.
    fn footnote_ref(&mut self) -> bool {
        let start = self.pos + 2;
        let Some(j) = scan::find_byte(self.b, start, b']') else {
            return false;
        };
        let label = &self.s[start..j];
        if label.is_empty() || label.chars().any(|c| c.is_whitespace() || c == '[') {
            return false;
        }
        let norm = normalize_label(label);
        if !self.refs.notes.contains(&norm) {
            return false;
        }
        if let Some(b) = self.brackets.last_mut() {
            b.followed = true;
        }
        self.add(Kind::Leaf(Inline::FootnoteRef(norm)));
        self.pos = j + 1;
        true
    }

    // Emphasis (section 6.2, "process emphasis").

    fn remove_delim(&mut self, d: usize) {
        let (prev, next) = (self.delims[d].prev, self.delims[d].next);
        if let Some(p) = prev {
            self.delims[p].next = next;
        }
        match next {
            Some(n) => self.delims[n].prev = prev,
            None => self.top = prev,
        }
    }

    fn process_emphasis(&mut self, bottom: Option<usize>) {
        let mut openers_bottom = [bottom; 14];
        let mut closer = self.top;
        while let Some(c) = closer {
            if self.delims[c].prev == bottom {
                break;
            }
            closer = self.delims[c].prev;
        }
        while let Some(c) = closer {
            if !self.delims[c].can_close {
                closer = self.delims[c].next;
                continue;
            }
            let (ch, c_open, c_orig) = (
                self.delims[c].ch,
                self.delims[c].can_open,
                self.delims[c].orig,
            );
            let idx = if ch == b'_' { 2 } else { 8 } + if c_open { 3 } else { 0 } + c_orig % 3;
            let mut opener = self.delims[c].prev;
            let mut found = false;
            while let Some(o) = opener {
                if Some(o) == bottom || Some(o) == openers_bottom[idx] {
                    break;
                }
                let od = &self.delims[o];
                let odd = (c_open || od.can_close)
                    && c_orig % 3 != 0
                    && (od.orig + c_orig).is_multiple_of(3);
                if od.ch == ch && od.can_open && !odd {
                    found = true;
                    break;
                }
                opener = od.prev;
            }
            match opener.filter(|_| found) {
                None => {
                    closer = self.delims[c].next;
                    openers_bottom[idx] = self.delims[c].prev;
                    if !c_open {
                        self.remove_delim(c);
                    }
                }
                Some(o) => closer = self.wrap_emphasis(o, c),
            }
        }
        while let Some(t) = self.top {
            if Some(t) == bottom {
                break;
            }
            self.remove_delim(t);
        }
    }

    /// Wraps the nodes between opener `o` and closer `c` in emphasis, and
    /// returns the closer to look at next.
    fn wrap_emphasis(&mut self, o: usize, c: usize) -> Option<usize> {
        let used = if self.delims[c].num >= 2 && self.delims[o].num >= 2 {
            2
        } else {
            1
        };
        let (on, cn) = (self.delims[o].node, self.delims[c].node);
        self.delims[o].num -= used;
        self.delims[c].num -= used;
        for n in [on, cn] {
            if let Kind::Text(t) = &mut self.nodes[n].kind {
                t.truncate(t.len().saturating_sub(used));
            }
        }
        let emph = self.nodes.len();
        self.nodes
            .push(Node::new(if used == 1 { Kind::Emph } else { Kind::Strong }));
        let mut cur = self.nodes[on].next;
        while let Some(n) = cur {
            if n == cn {
                break;
            }
            cur = self.nodes[n].next;
            self.unlink(n);
            self.append(emph, n);
        }
        self.insert_after(on, emph);
        if self.delims[o].next != Some(c) {
            self.delims[o].next = Some(c);
            self.delims[c].prev = Some(o);
        }
        if self.delims[o].num == 0 {
            self.unlink(on);
            self.remove_delim(o);
        }
        if self.delims[c].num == 0 {
            self.unlink(cn);
            let next = self.delims[c].next;
            self.remove_delim(c);
            return next;
        }
        Some(c)
    }
}

impl Node {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            parent: None,
            first: None,
            last: None,
            prev: None,
            next: None,
        }
    }
}

fn is_special(c: u8) -> bool {
    matches!(
        c,
        b'\n' | b'\\' | b'`' | b'*' | b'_' | b'[' | b']' | b'!' | b'<' | b'&'
    )
}

/// Skips spaces and tabs, at most one line ending, and spaces and tabs.
fn spnl(b: &[u8], i: usize) -> usize {
    let mut j = scan::skip_spaces_tabs(b, i.min(b.len()));
    if b.get(j) == Some(&b'\n') {
        j = scan::skip_spaces_tabs(b, j + 1);
    }
    j
}

/// The offset after a link label `[...]` at `i`, or `None`. A label has at
/// most 999 characters and no unescaped brackets.
fn link_label(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'[') {
        return None;
    }
    let mut j = i + 1;
    let mut chars = 0;
    loop {
        match *b.get(j)? {
            b']' => return Some(j + 1),
            b'[' => return None,
            b'\\' => {
                chars += 1;
                j += 1;
                if j < b.len() && b[j] < 0x80 {
                    chars += 1;
                    j += 1;
                }
            }
            c => {
                if c & 0xC0 != 0x80 {
                    chars += 1;
                }
                j += 1;
            }
        }
        if chars > 999 {
            return None;
        }
    }
}

/// Reads a link destination at `i`: `<...>` or a run with balanced
/// parentheses. Returns it normalized, and the offset after it.
fn link_destination(s: &str, i: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    if b.get(i) == Some(&b'<') {
        let mut j = i + 1;
        loop {
            match *b.get(j)? {
                b'>' => return Some((normalize_uri(&unescape(&s[i + 1..j])), j + 1)),
                b'<' | b'\n' => return None,
                b'\\' => {
                    if matches!(b.get(j + 1), None | Some(b'\n')) {
                        return None;
                    }
                    j += 2;
                }
                _ => j += 1,
            }
        }
    }
    let mut j = i;
    let mut parens = 0usize;
    while let Some(&c) = b.get(j) {
        if c == b'\\' && b.get(j + 1).is_some_and(|&n| is_escapable(n)) {
            j += 2;
        } else if c == b'(' {
            parens += 1;
            j += 1;
        } else if c == b')' {
            if parens == 0 {
                break;
            }
            parens -= 1;
            j += 1;
        } else if c <= b' ' || c == 0x7f {
            break;
        } else {
            j += 1;
        }
    }
    if (j == i && b.get(j) != Some(&b')')) || parens != 0 {
        return None;
    }
    Some((normalize_uri(&unescape(&s[i..j])), j))
}

/// Reads a link title in `"..."`, `'...'` or `(...)` at `i`. Returns it
/// with escapes resolved, and the offset after it.
fn link_title(s: &str, i: usize) -> Option<(String, usize)> {
    let b = s.as_bytes();
    let open = *b.get(i)?;
    let close = match open {
        b'"' | b'\'' => open,
        b'(' => b')',
        _ => return None,
    };
    let mut j = i + 1;
    while let Some(&c) = b.get(j) {
        if c == b'\\' {
            if matches!(b.get(j + 1), None | Some(b'\n')) {
                return None;
            }
            j += 2;
            continue;
        }
        if c == close {
            return Some((unescape(&s[i + 1..j]), j + 1));
        }
        if open == b'(' && c == b'(' {
            return None;
        }
        j += 1;
    }
    None
}

/// The offset after the spaces and tabs at `i`, and after one line ending
/// or the end of the text; `None` when other text follows.
fn line_end(b: &[u8], i: usize) -> Option<usize> {
    let j = scan::skip_spaces_tabs(b, i.min(b.len()));
    match b.get(j) {
        None => Some(j),
        Some(b'\n') => Some(j + 1),
        Some(_) => None,
    }
}

/// Reads a link reference definition at the start of `s`, stores it, and
/// returns its length in bytes.
pub(crate) fn parse_reference(s: &str, refs: &mut Refs) -> Option<usize> {
    let b = s.as_bytes();
    let label_end = link_label(b, 0)?;
    if b.get(label_end) != Some(&b':') {
        return None;
    }
    let (dest, after_dest) = link_destination(s, spnl(b, label_end + 1))?;
    let t = spnl(b, after_dest);
    let titled = if t > after_dest {
        link_title(s, t).and_then(|(title, e)| line_end(b, e).map(|end| (title, end)))
    } else {
        None
    };
    let (title, end) = match titled {
        Some(found) => found,
        None => (String::new(), line_end(b, after_dest)?),
    };
    let label = normalize_label(&s[..label_end]);
    if label.is_empty() {
        return None;
    }
    refs.links.entry(label).or_insert((dest, title));
    Some(end)
}

/// Reads an autolink `<scheme:...>` or `<user@host>` at the start of `s`.
/// Returns the destination, the text and the length.
fn autolink(s: &str) -> Option<(String, String, usize)> {
    let b = s.as_bytes();
    if let Some(end) = uri_autolink(b) {
        let text = &s[1..end - 1];
        return Some((normalize_uri(text), text.to_owned(), end));
    }
    let end = email_autolink(b)?;
    let text = &s[1..end - 1];
    Some((
        normalize_uri(&format!("mailto:{text}")),
        text.to_owned(),
        end,
    ))
}

fn uri_autolink(b: &[u8]) -> Option<usize> {
    if b.first() != Some(&b'<') || !b.get(1)?.is_ascii_alphabetic() {
        return None;
    }
    let mut k = 2;
    while k < b.len() && (b[k].is_ascii_alphanumeric() || matches!(b[k], b'+' | b'.' | b'-')) {
        k += 1;
    }
    if !(3..=33).contains(&k) || b.get(k) != Some(&b':') {
        return None;
    }
    k += 1;
    while k < b.len() && !matches!(b[k], b'<' | b'>' | 0..=0x20) {
        k += 1;
    }
    (b.get(k) == Some(&b'>')).then_some(k + 1)
}

fn email_autolink(b: &[u8]) -> Option<usize> {
    if b.first() != Some(&b'<') {
        return None;
    }
    let mut k = 1;
    while k < b.len() && (b[k].is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b[k])) {
        k += 1;
    }
    if k == 1 || b.get(k) != Some(&b'@') {
        return None;
    }
    k += 1;
    loop {
        let start = k;
        while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'-') {
            k += 1;
        }
        let label = &b[start..k];
        let ok = !label.is_empty()
            && label.len() <= 63
            && label[0] != b'-'
            && label[label.len() - 1] != b'-';
        if !ok {
            return None;
        }
        match b.get(k) {
            Some(b'.') => k += 1,
            Some(b'>') => return Some(k + 1),
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_have_limits() {
        assert_eq!(link_label(b"[a]", 0), Some(3));
        assert_eq!(link_label(b"[a\\]]", 0), Some(5));
        assert_eq!(link_label(b"[a[b]", 0), None);
        assert_eq!(link_label(b"[a", 0), None);
        let long = format!("[{}]", "x".repeat(1000));
        assert_eq!(link_label(long.as_bytes(), 0), None);
        let ok = format!("[{}]", "x".repeat(999));
        assert_eq!(link_label(ok.as_bytes(), 0), Some(1001));
    }

    #[test]
    fn destinations_and_titles() {
        assert_eq!(link_destination("<a b>", 0), Some(("a%20b".to_owned(), 5)));
        assert_eq!(link_destination("<a\nb>", 0), None);
        assert_eq!(link_destination("<a\\", 0), None);
        assert_eq!(
            link_destination("a(b)c d", 0),
            Some(("a(b)c".to_owned(), 5))
        );
        assert_eq!(link_destination("a(b", 0), None);
        assert_eq!(link_destination(")", 0), Some((String::new(), 0)));
        assert_eq!(link_destination("", 0), None);
        assert_eq!(link_title("\"a\\\"b\"", 0), Some(("a\"b".to_owned(), 6)));
        assert_eq!(link_title("(a(b)", 0), None);
        assert_eq!(link_title("'a\\\n'", 0), None);
        assert_eq!(link_title("x", 0), None);
        assert_eq!(link_title("'open", 0), None);
    }

    #[test]
    fn autolinks() {
        assert_eq!(uri_autolink(b"<http://a>"), Some(10));
        assert_eq!(uri_autolink(b"<a:b>"), None);
        assert_eq!(uri_autolink(b"<ab:c d>"), None);
        assert_eq!(email_autolink(b"<a@b.c>"), Some(7));
        assert_eq!(email_autolink(b"<a@-b>"), None);
        assert_eq!(email_autolink(b"<a@b.>"), None);
        assert_eq!(email_autolink(b"<a@b"), None);
        assert_eq!(email_autolink(b"<@b>"), None);
        assert_eq!(email_autolink(b"x"), None);
    }

    #[test]
    fn references_keep_the_first_definition() {
        let mut refs = Refs::default();
        assert_eq!(parse_reference("[a]: /x \"t\"\nrest", &mut refs), Some(12));
        assert_eq!(parse_reference("[A]: /y", &mut refs), Some(7));
        assert_eq!(
            refs.links.get("A"),
            Some(&("/x".to_owned(), "t".to_owned()))
        );
        assert_eq!(parse_reference("[b]: /x \"t\" junk", &mut refs), None);
        assert_eq!(parse_reference("[b]: /x\n\"t\" junk", &mut refs), Some(8));
        assert_eq!(parse_reference("[ ]: /x", &mut refs), None);
        assert_eq!(parse_reference("[c] /x", &mut refs), None);
    }
}
