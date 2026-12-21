//! The block phase (`CommonMark` 0.31.2, sections 4 and 5), after the
//! reference implementation commonmark.js. Each line first matches the
//! open blocks, then may start new blocks, and then adds its text.

use std::collections::HashSet;

use crate::escape::{normalize_label, unescape};
use crate::inline::{self, Refs};
use crate::{Align, Block, Document, Footnote, ListKind, Options, html, scan, table};

const CODE_INDENT: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ListData {
    kind: ListKind,
    marker_offset: usize,
    padding: usize,
}

fn lists_match(a: ListData, b: ListData) -> bool {
    match (a.kind, b.kind) {
        (ListKind::Bullet(x), ListKind::Bullet(y))
        | (ListKind::Ordered { delimiter: x, .. }, ListKind::Ordered { delimiter: y, .. }) => {
            x == y
        }
        _ => false,
    }
}

#[derive(Clone, Copy)]
struct Fence {
    ch: u8,
    len: usize,
    offset: usize,
}

enum Kind {
    Document,
    BlockQuote,
    List {
        data: ListData,
        tight: bool,
    },
    Item(ListData),
    Footnote(String),
    Paragraph,
    Heading(u8),
    ThematicBreak,
    Code {
        fence: Option<Fence>,
        info: String,
        literal: String,
    },
    Html {
        kind: u8,
        literal: String,
    },
    Table {
        align: Vec<Align>,
        header: String,
        rows: Vec<String>,
    },
}

impl Kind {
    fn accepts_lines(&self) -> bool {
        matches!(
            self,
            Self::Paragraph | Self::Code { .. } | Self::Html { .. } | Self::Table { .. }
        )
    }

    fn can_contain(&self, child: &Self) -> bool {
        match self {
            Self::Document | Self::BlockQuote | Self::Item(_) | Self::Footnote(_) => {
                !matches!(child, Self::Item(_))
            }
            Self::List { .. } => matches!(child, Self::Item(_)),
            _ => false,
        }
    }
}

struct Node {
    kind: Kind,
    parent: usize,
    children: Vec<usize>,
    open: bool,
    start: usize,
    end: usize,
    content: String,
}

enum Cont {
    Matched,
    Failed,
    Done,
}

enum Start {
    No,
    Container,
    Leaf,
}

type StartFn = fn(&mut Parser, usize) -> Start;

#[allow(clippy::struct_excessive_bools)] // the line state of the reference implementation
struct Parser {
    nodes: Vec<Node>,
    tip: usize,
    oldtip: usize,
    last_matched: usize,
    line: String,
    line_number: usize,
    offset: usize,
    column: usize,
    next_nonspace: usize,
    next_nonspace_column: usize,
    indent: usize,
    indented: bool,
    blank: bool,
    partially_consumed_tab: bool,
    all_closed: bool,
    refs: Refs,
    options: Options,
}

/// Parses a page into blocks, then parses the inline content of each.
pub(crate) fn parse(text: &str, options: Options) -> Document {
    let mut p = Parser::new(options);
    let lines = split_lines(text);
    let count = lines.len();
    for line in lines {
        p.incorporate_line(line);
    }
    loop {
        let t = p.tip;
        p.finalize(t, count);
        if t == 0 {
            break;
        }
    }
    p.build()
}

/// Splits text at `\n`, `\r\n` and `\r`. A line ending at the end of the
/// text does not start one more line.
fn split_lines(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\n' => {
                out.push(&text[start..i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                out.push(&text[start..i]);
                i += if b.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < b.len() {
        out.push(&text[start..]);
    }
    out
}

impl Node {
    fn new(kind: Kind, parent: usize, line: usize) -> Self {
        Self {
            kind,
            parent,
            children: Vec::new(),
            open: true,
            start: line,
            end: line,
            content: String::new(),
        }
    }
}

impl Parser {
    fn new(options: Options) -> Self {
        Self {
            nodes: vec![Node::new(Kind::Document, 0, 1)],
            tip: 0,
            oldtip: 0,
            last_matched: 0,
            line: String::new(),
            line_number: 0,
            offset: 0,
            column: 0,
            next_nonspace: 0,
            next_nonspace_column: 0,
            indent: 0,
            indented: false,
            blank: false,
            partially_consumed_tab: false,
            all_closed: true,
            refs: Refs::default(),
            options,
        }
    }

    fn peek(&self, i: usize) -> Option<u8> {
        self.line.as_bytes().get(i).copied()
    }

    fn rest(&self) -> &str {
        self.line.get(self.next_nonspace..).unwrap_or("")
    }

    fn is(&self, i: usize, f: fn(&Kind) -> bool) -> bool {
        f(&self.nodes[i].kind)
    }

    fn find_next_nonspace(&mut self) {
        let b = self.line.as_bytes();
        let mut i = self.offset;
        let mut cols = self.column;
        while let Some(&c) = b.get(i) {
            match c {
                b' ' => cols += 1,
                b'\t' => cols += 4 - cols % 4,
                _ => break,
            }
            i += 1;
        }
        self.blank = i >= b.len();
        self.next_nonspace = i;
        self.next_nonspace_column = cols;
        self.indent = cols - self.column;
        self.indented = self.indent >= CODE_INDENT;
    }

    fn advance_next_nonspace(&mut self) {
        self.offset = self.next_nonspace;
        self.column = self.next_nonspace_column;
        self.partially_consumed_tab = false;
    }

    fn advance_offset(&mut self, mut count: usize, columns: bool) {
        while count > 0 {
            let Some(c) = self.peek(self.offset) else {
                break;
            };
            if c == b'\t' {
                let to_tab = 4 - self.column % 4;
                if columns {
                    self.partially_consumed_tab = to_tab > count;
                    let step = to_tab.min(count);
                    self.column += step;
                    if !self.partially_consumed_tab {
                        self.offset += 1;
                    }
                    count -= step;
                } else {
                    self.partially_consumed_tab = false;
                    self.column += to_tab;
                    self.offset += 1;
                    count -= 1;
                }
            } else {
                self.partially_consumed_tab = false;
                self.offset += 1;
                self.column += 1;
                count -= 1;
            }
        }
    }

    fn advance_to_end(&mut self) {
        let n = self.line.len().saturating_sub(self.offset);
        self.advance_offset(n, false);
    }

    fn add_line(&mut self) {
        let tip = self.tip;
        if self.partially_consumed_tab {
            self.offset += 1;
            let spaces = 4 - self.column % 4;
            self.nodes[tip].content.push_str(&" ".repeat(spaces));
        }
        let rest = self.line.get(self.offset..).unwrap_or("");
        let node = &mut self.nodes[tip];
        if let Kind::Table { rows, .. } = &mut node.kind {
            if !rest.trim().is_empty() {
                rows.push(rest.to_owned());
            }
        } else {
            node.content.push_str(rest);
            node.content.push('\n');
        }
    }

    fn add_child(&mut self, kind: Kind) -> usize {
        while self.tip != 0 && !self.nodes[self.tip].kind.can_contain(&kind) {
            let t = self.tip;
            self.finalize(t, self.line_number.saturating_sub(1));
        }
        let i = self.nodes.len();
        self.nodes.push(Node::new(kind, self.tip, self.line_number));
        self.nodes[self.tip].children.push(i);
        self.tip = i;
        i
    }

    fn close_unmatched_blocks(&mut self) {
        if self.all_closed {
            return;
        }
        while self.oldtip != self.last_matched && self.oldtip != 0 {
            let parent = self.nodes[self.oldtip].parent;
            self.finalize(self.oldtip, self.line_number.saturating_sub(1));
            self.oldtip = parent;
        }
        self.all_closed = true;
    }

    fn incorporate_line(&mut self, line: &str) {
        let mut container = 0;
        self.oldtip = self.tip;
        self.offset = 0;
        self.column = 0;
        self.blank = false;
        self.partially_consumed_tab = false;
        self.line_number += 1;
        self.line = line.replace('\0', "\u{fffd}");

        while let Some(&last) = self.nodes[container].children.last() {
            if !self.nodes[last].open {
                break;
            }
            container = last;
            self.find_next_nonspace();
            match self.continue_block(container) {
                Cont::Matched => {}
                Cont::Failed => {
                    container = self.nodes[container].parent;
                    break;
                }
                Cont::Done => return,
            }
        }

        self.all_closed = container == self.oldtip;
        self.last_matched = container;

        let kind = &self.nodes[container].kind;
        let mut matched_leaf =
            !matches!(kind, Kind::Paragraph | Kind::Table { .. }) && kind.accepts_lines();
        while !matched_leaf {
            self.find_next_nonspace();
            match self.try_starts(container) {
                Start::Container => container = self.tip,
                Start::Leaf => {
                    container = self.tip;
                    matched_leaf = true;
                }
                Start::No => {
                    self.advance_next_nonspace();
                    break;
                }
            }
        }

        if !self.all_closed && !self.blank && self.is(self.tip, |k| matches!(k, Kind::Paragraph)) {
            // A lazy continuation line.
            self.add_line();
            return;
        }
        self.close_unmatched_blocks();
        if self.nodes[container].kind.accepts_lines() {
            self.add_line();
            if let Kind::Html {
                kind: k @ 1..=5, ..
            } = self.nodes[container].kind
                && html::block_ends(k, self.line.get(self.offset..).unwrap_or(""))
            {
                self.finalize(container, self.line_number);
            }
        } else if self.offset < self.line.len() && !self.blank {
            self.add_child(Kind::Paragraph);
            self.advance_next_nonspace();
            self.add_line();
        }
    }

    fn continue_block(&mut self, i: usize) -> Cont {
        let has_children = !self.nodes[i].children.is_empty();
        match &self.nodes[i].kind {
            Kind::Document | Kind::List { .. } => Cont::Matched,
            Kind::BlockQuote => {
                if !self.indented && self.peek(self.next_nonspace) == Some(b'>') {
                    self.advance_next_nonspace();
                    self.advance_offset(1, false);
                    if matches!(self.peek(self.offset), Some(b' ' | b'\t')) {
                        self.advance_offset(1, true);
                    }
                    Cont::Matched
                } else {
                    Cont::Failed
                }
            }
            Kind::Item(d) => {
                let need = d.marker_offset + d.padding;
                self.continue_indented(has_children, need)
            }
            Kind::Footnote(_) => self.continue_indented(has_children, CODE_INDENT),
            Kind::Heading(_) | Kind::ThematicBreak => Cont::Failed,
            Kind::Code { fence: Some(f), .. } => {
                let f = *f;
                self.continue_fenced(i, f)
            }
            Kind::Code { fence: None, .. } => {
                if self.indent >= CODE_INDENT {
                    self.advance_offset(CODE_INDENT, true);
                    Cont::Matched
                } else if self.blank {
                    self.advance_next_nonspace();
                    Cont::Matched
                } else {
                    Cont::Failed
                }
            }
            Kind::Html { kind, .. } => {
                if self.blank && (*kind == 6 || *kind == 7) {
                    Cont::Failed
                } else {
                    Cont::Matched
                }
            }
            Kind::Paragraph | Kind::Table { .. } => {
                if self.blank {
                    Cont::Failed
                } else {
                    Cont::Matched
                }
            }
        }
    }

    /// Continues a list item or a footnote, whose content is indented.
    fn continue_indented(&mut self, has_children: bool, need: usize) -> Cont {
        if self.blank {
            if !has_children {
                return Cont::Failed;
            }
            self.advance_next_nonspace();
            Cont::Matched
        } else if self.indent >= need {
            self.advance_offset(need, true);
            Cont::Matched
        } else {
            Cont::Failed
        }
    }

    fn continue_fenced(&mut self, i: usize, f: Fence) -> Cont {
        let b = self.line.as_bytes();
        let start = self.next_nonspace;
        if self.indent <= 3 && b.get(start) == Some(&f.ch) {
            let end = scan::run_end(b, start, f.ch);
            if end - start >= f.len && scan::skip_spaces_tabs(b, end) == b.len() {
                self.finalize(i, self.line_number);
                return Cont::Done;
            }
        }
        let mut k = f.offset;
        while k > 0 && matches!(self.peek(self.offset), Some(b' ' | b'\t')) {
            self.advance_offset(1, true);
            k -= 1;
        }
        Cont::Matched
    }

    fn try_starts(&mut self, container: usize) -> Start {
        const STARTS: [StartFn; 10] = [
            Parser::block_quote_start,
            Parser::atx_heading_start,
            Parser::fenced_code_start,
            Parser::html_block_start,
            Parser::setext_heading_start,
            Parser::table_start,
            Parser::thematic_break_start,
            Parser::footnote_start,
            Parser::list_item_start,
            Parser::indented_code_start,
        ];
        // Most lines are prose. A line that is not indented and does not
        // start with one of these bytes cannot start a block, so the
        // parser skips the ten tests, as the reference parser does.
        if !self.indented
            && !matches!(
                self.peek(self.next_nonspace),
                Some(
                    b'#' | b'`' | b'~' | b'*' | b'+' | b'_' | b'=' | b'<' | b'>' | b'-' | b'0'
                        ..=b'9' | b'[' | b'|' | b':'
                )
            )
        {
            return Start::No;
        }
        for start in STARTS {
            match start(self, container) {
                Start::No => {}
                found => return found,
            }
        }
        Start::No
    }

    fn block_quote_start(&mut self, _: usize) -> Start {
        if self.indented || self.peek(self.next_nonspace) != Some(b'>') {
            return Start::No;
        }
        self.advance_next_nonspace();
        self.advance_offset(1, false);
        if matches!(self.peek(self.offset), Some(b' ' | b'\t')) {
            self.advance_offset(1, true);
        }
        self.close_unmatched_blocks();
        self.add_child(Kind::BlockQuote);
        Start::Container
    }

    fn atx_heading_start(&mut self, _: usize) -> Start {
        if self.indented {
            return Start::No;
        }
        let b = self.line.as_bytes();
        let i = self.next_nonspace;
        let after = scan::run_end(b, i, b'#');
        let level = after - i;
        let spaced = scan::skip_spaces_tabs(b, after);
        if !(1..=6).contains(&level) || (spaced == after && after < b.len()) {
            return Start::No;
        }
        self.advance_next_nonspace();
        self.advance_offset(spaced - i, false);
        self.close_unmatched_blocks();
        let content = strip_closing_hashes(self.line.get(self.offset..).unwrap_or(""));
        let h = self.add_child(Kind::Heading(u8::try_from(level).unwrap_or(6)));
        self.nodes[h].content = content;
        self.advance_to_end();
        Start::Leaf
    }

    fn fenced_code_start(&mut self, _: usize) -> Start {
        if self.indented {
            return Start::No;
        }
        let b = self.line.as_bytes();
        let i = self.next_nonspace;
        let Some(ch) = b.get(i).copied().filter(|c| matches!(c, b'`' | b'~')) else {
            return Start::No;
        };
        let end = scan::run_end(b, i, ch);
        if end - i < 3 || (ch == b'`' && b[end..].contains(&b'`')) {
            return Start::No;
        }
        let fence = Fence {
            ch,
            len: end - i,
            offset: self.indent,
        };
        self.close_unmatched_blocks();
        self.add_child(Kind::Code {
            fence: Some(fence),
            info: String::new(),
            literal: String::new(),
        });
        self.advance_next_nonspace();
        self.advance_offset(fence.len, false);
        Start::Leaf
    }

    fn html_block_start(&mut self, container: usize) -> Start {
        if self.options.wiki || self.indented {
            return Start::No;
        }
        let Some(kind) = html::block_start(self.rest()) else {
            return Start::No;
        };
        let lazy =
            !self.all_closed && !self.blank && self.is(self.tip, |k| matches!(k, Kind::Paragraph));
        if kind == 7 && (self.is(container, |k| matches!(k, Kind::Paragraph)) || lazy) {
            return Start::No;
        }
        self.close_unmatched_blocks();
        self.add_child(Kind::Html {
            kind,
            literal: String::new(),
        });
        Start::Leaf
    }

    fn setext_heading_start(&mut self, container: usize) -> Start {
        if self.indented || !self.is(container, |k| matches!(k, Kind::Paragraph)) {
            return Start::No;
        }
        let b = self.rest().as_bytes();
        let Some(ch) = b.first().copied().filter(|c| matches!(c, b'=' | b'-')) else {
            return Start::No;
        };
        let end = scan::run_end(b, 0, ch);
        if scan::skip_spaces_tabs(b, end) != b.len() {
            return Start::No;
        }
        self.close_unmatched_blocks();
        self.resolve_refs(container);
        if self.nodes[container].content.is_empty() {
            return Start::No;
        }
        self.nodes[container].kind = Kind::Heading(if ch == b'=' { 1 } else { 2 });
        self.advance_to_end();
        Start::Leaf
    }

    fn table_start(&mut self, container: usize) -> Start {
        if !self.options.wiki
            || self.indented
            || !self.is(container, |k| matches!(k, Kind::Paragraph))
        {
            return Start::No;
        }
        let Some(align) = table::delimiter_row(self.rest()) else {
            return Start::No;
        };
        self.close_unmatched_blocks();
        self.resolve_refs(container);
        let content = std::mem::take(&mut self.nodes[container].content);
        let body = content.strip_suffix('\n').unwrap_or(&content);
        let (before, header) = match body.rfind('\n') {
            Some(k) => (&body[..=k], &body[k + 1..]),
            None => ("", body),
        };
        if header.trim().is_empty() || table::split_row(header).len() != align.len() {
            self.nodes[container].content = content;
            return Start::No;
        }
        let table = Kind::Table {
            align,
            header: header.to_owned(),
            rows: Vec::new(),
        };
        if before.is_empty() {
            self.nodes[container].kind = table;
        } else {
            before.clone_into(&mut self.nodes[container].content);
            self.finalize(container, self.line_number.saturating_sub(1));
            self.add_child(table);
        }
        self.advance_to_end();
        Start::Leaf
    }

    fn thematic_break_start(&mut self, _: usize) -> Start {
        if self.indented {
            return Start::No;
        }
        let b = self.rest().as_bytes();
        let Some(ch) = b
            .first()
            .copied()
            .filter(|c| matches!(c, b'*' | b'-' | b'_'))
        else {
            return Start::No;
        };
        let marks: usize = b.iter().map(|&c| usize::from(c == ch)).sum();
        if marks < 3 || !b.iter().all(|&c| c == ch || c == b' ' || c == b'\t') {
            return Start::No;
        }
        self.close_unmatched_blocks();
        self.add_child(Kind::ThematicBreak);
        self.advance_to_end();
        Start::Leaf
    }

    fn footnote_start(&mut self, container: usize) -> Start {
        if !self.options.wiki
            || self.indented
            || self.is(container, |k| matches!(k, Kind::Paragraph))
        {
            return Start::No;
        }
        let rest = self.rest();
        let Some(label) = rest
            .strip_prefix("[^")
            .and_then(|r| r.split_once("]:"))
            .map(|(l, _)| l)
        else {
            return Start::No;
        };
        if label.is_empty()
            || label.chars().count() > 999
            || label.contains(|c: char| c.is_whitespace() || c == '[' || c == ']')
        {
            return Start::No;
        }
        let len = label.len() + 4;
        let label = normalize_label(label);
        self.close_unmatched_blocks();
        self.advance_next_nonspace();
        self.advance_offset(len, false);
        self.refs.notes.insert(label.clone());
        self.add_child(Kind::Footnote(label));
        Start::Container
    }

    fn list_item_start(&mut self, container: usize) -> Start {
        if self.indented && !self.is(container, |k| matches!(k, Kind::List { .. })) {
            return Start::No;
        }
        let Some(data) = self.parse_list_marker(container) else {
            return Start::No;
        };
        self.close_unmatched_blocks();
        let same =
            matches!(self.nodes[self.tip].kind, Kind::List { data: d, .. } if lists_match(d, data));
        if !same {
            self.add_child(Kind::List { data, tight: true });
        }
        self.add_child(Kind::Item(data));
        Start::Container
    }

    fn parse_list_marker(&mut self, container: usize) -> Option<ListData> {
        if self.indent >= CODE_INDENT {
            return None;
        }
        let in_paragraph = self.is(container, |k| matches!(k, Kind::Paragraph));
        let b = self.rest().as_bytes();
        let (kind, len) = if let c @ (b'*' | b'+' | b'-') = *b.first()? {
            (ListKind::Bullet(c), 1)
        } else {
            let d = scan::digits_end(b, 0, 9);
            let delimiter = *b.get(d).filter(|&&c| d > 0 && (c == b'.' || c == b')'))?;
            let start: u32 = std::str::from_utf8(&b[..d]).ok()?.parse().ok()?;
            if in_paragraph && start != 1 {
                return None;
            }
            (ListKind::Ordered { start, delimiter }, d + 1)
        };
        if !matches!(b.get(len), None | Some(b' ' | b'\t')) {
            return None;
        }
        if in_paragraph && b[len..].iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        let marker_offset = self.indent;
        self.advance_next_nonspace();
        self.advance_offset(len, true);
        let spaces_start_col = self.column;
        let spaces_start_offset = self.offset;
        loop {
            self.advance_offset(1, true);
            let more = matches!(self.peek(self.offset), Some(b' ' | b'\t'));
            if !(self.column - spaces_start_col < 5 && more) {
                break;
            }
        }
        let blank_item = self.peek(self.offset).is_none();
        let spaces = self.column - spaces_start_col;
        let padding = if !(1..5).contains(&spaces) || blank_item {
            self.column = spaces_start_col;
            self.offset = spaces_start_offset;
            if matches!(self.peek(self.offset), Some(b' ' | b'\t')) {
                self.advance_offset(1, true);
            }
            len + 1
        } else {
            len + spaces
        };
        Some(ListData {
            kind,
            marker_offset,
            padding,
        })
    }

    fn indented_code_start(&mut self, _: usize) -> Start {
        let after_text = self.is(self.tip, |k| {
            matches!(k, Kind::Paragraph | Kind::Table { .. })
        });
        if !self.indented || after_text || self.blank {
            return Start::No;
        }
        self.advance_offset(CODE_INDENT, true);
        self.close_unmatched_blocks();
        self.add_child(Kind::Code {
            fence: None,
            info: String::new(),
            literal: String::new(),
        });
        Start::Leaf
    }

    /// Takes link reference definitions from the start of a paragraph.
    fn resolve_refs(&mut self, i: usize) -> bool {
        let mut found = false;
        while self.nodes[i].content.starts_with('[') {
            match inline::parse_reference(&self.nodes[i].content, &mut self.refs) {
                Some(n) if n > 0 => {
                    self.nodes[i].content.drain(..n);
                    found = true;
                }
                _ => break,
            }
        }
        found
    }

    fn finalize(&mut self, i: usize, line: usize) {
        let parent = self.nodes[i].parent;
        self.nodes[i].open = false;
        self.nodes[i].end = line;
        match self.nodes[i].kind {
            Kind::Paragraph => {
                self.resolve_refs(i);
                if self.nodes[i].content.trim().is_empty() && i != 0 {
                    let siblings = &mut self.nodes[parent].children;
                    if let Some(k) = siblings.iter().rposition(|&c| c == i) {
                        siblings.remove(k);
                    }
                }
            }
            Kind::Code { .. } => self.finalize_code(i),
            Kind::Html { .. } => {
                let node = &mut self.nodes[i];
                let b = node.content.as_bytes();
                let mut end = b.len();
                loop {
                    let mut k = end;
                    while k > 0 && b[k - 1] == b' ' {
                        k -= 1;
                    }
                    if k > 0 && b[k - 1] == b'\n' {
                        end = k - 1;
                    } else {
                        break;
                    }
                }
                let literal = node.content[..end].to_owned();
                if let Kind::Html { literal: l, .. } = &mut node.kind {
                    *l = literal;
                }
            }
            Kind::List { .. } => self.finalize_list(i),
            Kind::Item(_) => {
                let last_end = self.nodes[i].children.last().map(|&c| self.nodes[c].end);
                self.nodes[i].end = last_end.unwrap_or(self.nodes[i].start);
            }
            _ => {}
        }
        self.tip = parent;
    }

    fn finalize_code(&mut self, i: usize) {
        let node = &mut self.nodes[i];
        let content = std::mem::take(&mut node.content);
        let start = node.start;
        let Kind::Code {
            fence,
            info,
            literal,
        } = &mut node.kind
        else {
            return;
        };
        if fence.is_some() {
            let (first, rest) = content.split_once('\n').unwrap_or((&content, ""));
            *info = unescape(first.trim());
            rest.clone_into(literal);
        } else {
            let mut lines: Vec<&str> = content.split('\n').collect();
            while lines
                .last()
                .is_some_and(|l| l.trim_matches([' ', '\t']).is_empty())
            {
                lines.pop();
            }
            *literal = lines.join("\n") + "\n";
            node.end = start + lines.len().saturating_sub(1);
        }
    }

    fn finalize_list(&mut self, i: usize) {
        let ends_blank = |p: &Self, a: usize, b: usize| p.nodes[a].end + 1 != p.nodes[b].start;
        let items = &self.nodes[i].children;
        let mut tight = true;
        'items: for (k, &item) in items.iter().enumerate() {
            if let Some(&next) = items.get(k + 1)
                && ends_blank(self, item, next)
            {
                tight = false;
                break;
            }
            let subs = &self.nodes[item].children;
            for w in subs.windows(2) {
                if ends_blank(self, w[0], w[1]) {
                    tight = false;
                    break 'items;
                }
            }
        }
        let last_end = items.last().map(|&c| self.nodes[c].end);
        if let Some(e) = last_end {
            self.nodes[i].end = e;
        }
        if let Kind::List { tight: t, .. } = &mut self.nodes[i].kind {
            *t = tight;
        }
    }

    // Building the document: the inline phase.

    fn build(mut self) -> Document {
        let refs = std::mem::take(&mut self.refs);
        let children = std::mem::take(&mut self.nodes[0].children);
        let mut doc = Document::default();
        let mut seen = HashSet::new();
        doc.blocks = self.blocks_of(&children, &refs, &mut doc.footnotes, &mut seen);
        doc
    }

    fn blocks_of(
        &mut self,
        ids: &[usize],
        refs: &Refs,
        notes: &mut Vec<Footnote>,
        seen: &mut HashSet<String>,
    ) -> Vec<Block> {
        let options = self.options;
        let inlines = |s: &str| inline::parse(s.trim(), refs, options);
        let mut out = Vec::new();
        for &i in ids {
            let kind = std::mem::replace(&mut self.nodes[i].kind, Kind::Document);
            let content = std::mem::take(&mut self.nodes[i].content);
            let children = std::mem::take(&mut self.nodes[i].children);
            let block = match kind {
                Kind::Paragraph => Block::Paragraph(inlines(&content)),
                Kind::Heading(level) => Block::Heading {
                    level,
                    content: inlines(&content),
                },
                Kind::ThematicBreak => Block::ThematicBreak,
                Kind::Code { info, literal, .. } => Block::CodeBlock { info, literal },
                Kind::Html { literal, .. } => Block::HtmlBlock(literal),
                Kind::BlockQuote => Block::BlockQuote(self.blocks_of(&children, refs, notes, seen)),
                Kind::List { data, tight } => {
                    let mut items = Vec::new();
                    for c in children {
                        let grandchildren = std::mem::take(&mut self.nodes[c].children);
                        items.push(self.blocks_of(&grandchildren, refs, notes, seen));
                    }
                    Block::List {
                        kind: data.kind,
                        tight,
                        items,
                    }
                }
                Kind::Footnote(label) => {
                    let blocks = self.blocks_of(&children, refs, notes, seen);
                    if seen.insert(label.clone()) {
                        notes.push(Footnote { label, blocks });
                    }
                    continue;
                }
                Kind::Table {
                    align,
                    header,
                    rows,
                } => {
                    let n = align.len();
                    Block::Table {
                        header: table::cells(&header, n)
                            .iter()
                            .map(|c| inlines(c))
                            .collect(),
                        rows: rows
                            .iter()
                            .map(|r| table::cells(r, n).iter().map(|c| inlines(c)).collect())
                            .collect(),
                        align,
                    }
                }
                Kind::Item(_) | Kind::Document => continue,
            };
            out.push(block);
        }
        out
    }
}

/// Removes the closing sequence of `#` from the text of an ATX heading.
fn strip_closing_hashes(s: &str) -> String {
    let t = s.trim_end_matches([' ', '\t']);
    let u = t.trim_end_matches('#');
    if u.len() == t.len() {
        return s.to_owned();
    }
    if u.trim_start_matches([' ', '\t']).is_empty() {
        return String::new();
    }
    if u.ends_with([' ', '\t']) {
        return u.trim_end_matches([' ', '\t']).to_owned();
    }
    s.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser(line: &str) -> Parser {
        let mut p = Parser::new(Options::wiki());
        p.line = line.to_owned();
        p
    }

    #[test]
    fn a_tab_after_a_space_reaches_the_next_tab_stop() {
        let mut p = parser(" \tx");
        p.find_next_nonspace();
        assert_eq!(
            (p.next_nonspace, p.next_nonspace_column, p.indent),
            (2, 4, 4)
        );
        let mut p = parser("   \t\tx");
        p.find_next_nonspace();
        assert_eq!((p.next_nonspace, p.next_nonspace_column), (5, 8));
    }

    #[test]
    fn advance_offset_counts_tab_columns_in_bytes_mode() {
        let mut p = parser("\t\tx");
        p.advance_offset(1, false);
        assert_eq!((p.offset, p.column), (1, 4));
        p.advance_offset(1, false);
        assert_eq!((p.offset, p.column), (2, 8));
    }

    #[test]
    fn a_tab_stop_decides_the_content_of_a_wide_list_item() {
        // The item content starts at column 5. The second line reaches
        // column 4 only, so it is indented code after the list.
        let doc = parse("100. a\n\n \tb\n", Options::commonmark());
        assert!(
            matches!(doc.blocks.as_slice(), [Block::List { .. }, Block::CodeBlock { literal, .. }] if literal == "b\n")
        );
    }

    #[test]
    fn a_short_closing_fence_is_content() {
        let doc = parse("````\na\n ```\nb\n````\n", Options::commonmark());
        assert!(
            matches!(doc.blocks.as_slice(), [Block::CodeBlock { literal, .. }] if literal == "a\n ```\nb\n")
        );
    }

    #[test]
    fn lines_split_at_each_kind_of_ending() {
        assert_eq!(split_lines("a\nb\r\nc\rd"), ["a", "b", "c", "d"]);
        assert_eq!(split_lines("a\n"), ["a"]);
        assert_eq!(split_lines("a\n\n"), ["a", ""]);
        assert_eq!(split_lines(""), [] as [&str; 0]);
    }

    #[test]
    fn closing_hashes_go() {
        assert_eq!(strip_closing_hashes("foo ##"), "foo");
        assert_eq!(strip_closing_hashes("foo#"), "foo#");
        assert_eq!(strip_closing_hashes("###"), "");
        assert_eq!(strip_closing_hashes("foo \\###"), "foo \\###");
        assert_eq!(strip_closing_hashes("foo  "), "foo  ");
    }
}
