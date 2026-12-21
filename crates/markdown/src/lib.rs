//! The Markdown parser of the wiki (D120).
//!
//! The parser follows the `CommonMark` specification 0.31.2. In the wiki mode
//! it adds wiki links (D237), footnotes (D240) and tables, and it reads raw
//! HTML as plain text. The parse has two phases, as the specification
//! describes: first the block structure, then the inline content of each
//! block. The byte scans carry Verus proofs (D653).

mod block;
mod entity;
mod escape;
mod html;
mod inline;
mod scan;
mod table;
mod tables;
mod unicode;

/// What the parser reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Wiki links, footnotes and tables, and no raw HTML.
    pub wiki: bool,
}

impl Options {
    /// Plain `CommonMark`, with raw HTML.
    #[must_use]
    pub const fn commonmark() -> Self {
        Self { wiki: false }
    }

    /// The wiki extensions, and no raw HTML.
    #[must_use]
    pub const fn wiki() -> Self {
        Self { wiki: true }
    }
}

/// A parsed page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    /// The blocks of the page.
    pub blocks: Vec<Block>,
    /// The footnote definitions, in the order of the page. Each label occurs
    /// once: the first definition wins.
    pub footnotes: Vec<Footnote>,
}

/// One footnote definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Footnote {
    /// The label, normalized as a link label is.
    pub label: String,
    /// The content of the note.
    pub blocks: Vec<Block>,
}

/// A block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// A paragraph.
    Paragraph(Vec<Inline>),
    /// A heading of level 1 to 6.
    Heading {
        /// The level.
        level: u8,
        /// The text.
        content: Vec<Inline>,
    },
    /// A thematic break.
    ThematicBreak,
    /// A code block. `info` is empty for an indented code block.
    CodeBlock {
        /// The info string of a fenced code block.
        info: String,
        /// The code, with a line feed after each line.
        literal: String,
    },
    /// Raw HTML, in the `CommonMark` mode only.
    HtmlBlock(String),
    /// A block quote.
    BlockQuote(Vec<Block>),
    /// A list.
    List {
        /// The kind of list.
        kind: ListKind,
        /// True when no blank line separates the items or their blocks.
        tight: bool,
        /// The items, each a list of blocks.
        items: Vec<Vec<Block>>,
    },
    /// A table, in the wiki mode only.
    Table {
        /// The alignment of each column.
        align: Vec<Align>,
        /// The header cells.
        header: Vec<Vec<Inline>>,
        /// The body rows. Each row has one cell for each column.
        rows: Vec<Vec<Vec<Inline>>>,
    },
}

/// The kind of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    /// A bullet list with this marker.
    Bullet(u8),
    /// An ordered list.
    Ordered {
        /// The number of the first item.
        start: u32,
        /// `.` or `)`.
        delimiter: u8,
    },
}

/// The alignment of a table column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// No alignment given.
    None,
    /// `:--`
    Left,
    /// `:-:`
    Center,
    /// `--:`
    Right,
}

/// Inline content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    /// Text.
    Text(String),
    /// A line ending that the reader may see as a space.
    SoftBreak,
    /// A hard line break.
    HardBreak,
    /// A code span.
    Code(String),
    /// Raw HTML, in the `CommonMark` mode only.
    Html(String),
    /// Emphasis.
    Emphasis(Vec<Inline>),
    /// Strong emphasis.
    Strong(Vec<Inline>),
    /// A link.
    Link {
        /// The destination, percent-encoded.
        destination: String,
        /// The title. Empty when there is none.
        title: String,
        /// The link text.
        content: Vec<Inline>,
    },
    /// An image.
    Image {
        /// The source, percent-encoded.
        destination: String,
        /// The title. Empty when there is none.
        title: String,
        /// The description, which becomes the alternative text.
        content: Vec<Inline>,
    },
    /// A link to a wiki page (D237): `[[Page]]`, `[[Page|text]]` or
    /// `[[Page#Section]]`.
    WikiLink {
        /// The page title, with spaces and not underscores. Empty for a
        /// link to a section of the same page.
        target: String,
        /// The section, when the link names one.
        section: Option<String>,
        /// The link text. Empty when the link gives none.
        content: Vec<Inline>,
    },
    /// A reference to a footnote (D240), by its normalized label.
    FootnoteRef(String),
}

/// Parses a page.
#[must_use]
pub fn parse(text: &str, options: Options) -> Document {
    block::parse(text, options)
}

/// The targets of the wiki links of a page, each once, in order.
#[must_use]
pub fn wiki_links(doc: &Document) -> Vec<String> {
    let mut out = Vec::new();
    for b in doc
        .blocks
        .iter()
        .chain(doc.footnotes.iter().flat_map(|f| f.blocks.iter()))
    {
        block_links(b, &mut out);
    }
    out
}

fn block_links(b: &Block, out: &mut Vec<String>) {
    match b {
        Block::Paragraph(i) | Block::Heading { content: i, .. } => inline_links(i, out),
        Block::BlockQuote(bs) => bs.iter().for_each(|b| block_links(b, out)),
        Block::List { items, .. } => items.iter().flatten().for_each(|b| block_links(b, out)),
        Block::Table { header, rows, .. } => {
            for cell in header.iter().chain(rows.iter().flatten()) {
                inline_links(cell, out);
            }
        }
        Block::ThematicBreak | Block::CodeBlock { .. } | Block::HtmlBlock(_) => {}
    }
}

fn inline_links(inlines: &[Inline], out: &mut Vec<String>) {
    for i in inlines {
        match i {
            Inline::WikiLink { target, .. } => {
                if !target.is_empty() && !out.contains(target) {
                    out.push(target.clone());
                }
            }
            Inline::Emphasis(c) | Inline::Strong(c) => inline_links(c, out),
            Inline::Link { content, .. } | Inline::Image { content, .. } => {
                inline_links(content, out);
            }
            Inline::Text(_)
            | Inline::SoftBreak
            | Inline::HardBreak
            | Inline::Code(_)
            | Inline::Html(_)
            | Inline::FootnoteRef(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiki_links_are_found_in_every_kind_of_block() {
        let text = "# [[A]]\n\n> [[B]]\n\n- *[[C]]*\n- **[[D]]** [x [[E]]](/u) ![[[F]]](/i)\n\n\
                    | [[G]] |\n|---|\n| [[H]] |\n\n```\n[[I]]\n```\n\n---\n\n[^n]: [[J]] [[A]] [[#s]]\n\n\
                    Note[^n] `[[K]]` <b>\n";
        let doc = parse(text, Options::wiki());
        assert_eq!(
            wiki_links(&doc),
            ["A", "B", "C", "D", "E", "F", "G", "H", "J"]
        );
    }

    #[test]
    fn the_commonmark_mode_has_no_extensions() {
        let doc = parse(
            "[[A]] [^n]\n\n[^n]: x\n\n| a |\n|---|\n",
            Options::commonmark(),
        );
        assert_eq!(wiki_links(&doc), Vec::<String>::new());
        assert_eq!(doc.footnotes, Vec::new());
        assert!(!doc.blocks.iter().any(|b| matches!(b, Block::Table { .. })));
    }
}
