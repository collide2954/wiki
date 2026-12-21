//! Search over pages (D16). A small installation keeps one index in memory
//! and feeds it from a queue in the same process. A thread takes each batch
//! from the queue and commits it, so a saved page is in the results within
//! a second (D383).

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use tantivy::collector::TopDocs;
use tantivy::query::QueryParser;
use tantivy::schema::{Field, STORED, STRING, Schema, TEXT, Value as _};
use tantivy::snippet::SnippetGenerator;
use tantivy::{IndexReader, IndexWriter, ReloadPolicy, TantivyDocument, Term, doc};

/// The memory of the index writer. Fifty megabytes is the least that
/// tantivy takes.
const WRITER_MEMORY: usize = 50_000_000;

/// The longest snippet, in characters.
const SNIPPET_CHARS: usize = 200;

/// The weight of a word in the title against a word in the text.
const TITLE_BOOST: f32 = 3.0;

/// A failure of the index.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    /// The index failed.
    #[error("search index: {0}")]
    Index(#[from] tantivy::TantivyError),
    /// A term list of the index could not be read.
    #[error("search index: {0}")]
    Read(#[from] std::io::Error),
}

/// One search result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The title of the page.
    pub title: String,
    /// An extract of the text as HTML, with the words of the query in `b`.
    pub snippet: String,
}

struct Fields {
    /// The exact title, to replace the document of a page.
    key: Field,
    /// The lower-case title, a zero byte and the title, for titles as you
    /// type. The term itself gives the title back.
    prefix: Field,
    title: Field,
    body: Field,
}

/// The index of the pages of one wiki.
pub struct Index {
    inner: tantivy::Index,
    reader: IndexReader,
    writer: Mutex<IndexWriter>,
    fields: Fields,
}

impl Index {
    /// An empty index in memory.
    ///
    /// # Errors
    ///
    /// Fails when tantivy cannot make the index.
    pub fn new() -> Result<Self, SearchError> {
        let mut schema = Schema::builder();
        let fields = Fields {
            key: schema.add_text_field("key", STRING),
            prefix: schema.add_text_field("prefix", STRING),
            title: schema.add_text_field("title", TEXT | STORED),
            body: schema.add_text_field("body", TEXT | STORED),
        };
        let index = tantivy::Index::create_in_ram(schema.build());
        let writer = index.writer_with_num_threads(1, WRITER_MEMORY)?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        Ok(Self {
            inner: index,
            reader,
            writer: Mutex::new(writer),
            fields,
        })
    }

    /// Puts the text of a page in the index, in place of its old text. The
    /// change shows after the next `commit`.
    ///
    /// # Errors
    ///
    /// Fails when tantivy cannot add the document.
    pub fn put(&self, title: &str, text: &str) -> Result<(), SearchError> {
        let writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        writer.delete_term(Term::from_field_text(self.fields.key, title));
        writer.add_document(doc!(
            self.fields.key => title,
            self.fields.prefix => format!("{}\0{title}", title.to_lowercase()),
            self.fields.title => title,
            self.fields.body => text,
        ))?;
        Ok(())
    }

    /// Makes the changes since the last commit visible to searches.
    ///
    /// # Errors
    ///
    /// Fails when tantivy cannot commit.
    pub fn commit(&self) -> Result<(), SearchError> {
        self.writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .commit()?;
        self.reader.reload()?;
        Ok(())
    }

    /// The pages that best match `query`, at most `limit` of them. A page
    /// whose title is the query, in any case, comes first (D224).
    ///
    /// # Errors
    ///
    /// Fails when tantivy fails.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>, SearchError> {
        let searcher = self.reader.searcher();
        let mut parser =
            QueryParser::for_index(&self.inner, vec![self.fields.title, self.fields.body]);
        parser.set_conjunction_by_default();
        parser.set_field_boost(self.fields.title, TITLE_BOOST);
        let (parsed, _) = parser.parse_query_lenient(query);
        let mut snippets = SnippetGenerator::create(&searcher, &*parsed, self.fields.body)?;
        snippets.set_max_num_chars(SNIPPET_CHARS);
        let mut hits = Vec::new();
        for (_, address) in
            searcher.search(&parsed, &TopDocs::with_limit(limit).order_by_score())?
        {
            let document: TantivyDocument = searcher.doc(address)?;
            let title = document
                .get_first(self.fields.title)
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned();
            let mut snippet = snippets.snippet_from_doc(&document);
            if snippet.fragment().is_empty() {
                // No word of the query is in the text: show its start.
                let text = document
                    .get_first(self.fields.body)
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                hits.push(Hit {
                    title,
                    snippet: start_of(text),
                });
                continue;
            }
            snippet.set_snippet_prefix_postfix("<b>", "</b>");
            hits.push(Hit {
                title,
                snippet: snippet.to_html(),
            });
        }
        let wanted = query.trim().to_lowercase();
        if let Some(k) = hits.iter().position(|h| h.title.to_lowercase() == wanted) {
            let exact = hits.remove(k);
            hits.insert(0, exact);
        }
        Ok(hits)
    }

    /// The titles that start with `prefix`, in any case, at most `limit`
    /// of them, in order of their lower-case form. Each save of a page has
    /// the same term, so an old segment can only repeat a title.
    ///
    /// # Errors
    ///
    /// Fails when tantivy cannot read its term lists.
    pub fn titles(&self, prefix: &str, limit: usize) -> Result<Vec<String>, SearchError> {
        let start = prefix.trim_start().to_lowercase();
        let mut found: Vec<String> = Vec::new();
        for segment in self.reader.searcher().segment_readers() {
            let terms = segment.inverted_index(self.fields.prefix)?;
            let mut stream = terms.terms().range().ge(start.as_bytes()).into_stream()?;
            let mut taken = 0;
            while taken < limit && stream.advance() {
                let Ok(term) = std::str::from_utf8(stream.key()) else {
                    continue;
                };
                if !term.starts_with(&start) {
                    break;
                }
                found.push(term.to_owned());
                taken += 1;
            }
        }
        found.sort_unstable();
        found.dedup();
        Ok(found
            .into_iter()
            .take(limit)
            .filter_map(|t| t.split_once('\0').map(|(_, title)| title.to_owned()))
            .collect())
    }
}

/// The start of a text, at most `SNIPPET_CHARS` characters, as HTML.
fn start_of(text: &str) -> String {
    let end = text
        .char_indices()
        .nth(SNIPPET_CHARS)
        .map_or(text.len(), |(i, _)| i);
    let mut out = String::new();
    for c in text[..end].chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// The queue that feeds the index (D16), with the index that it feeds.
#[derive(Clone)]
pub struct Search {
    index: Arc<Index>,
    queue: Sender<(String, String)>,
}

impl Search {
    /// Starts the thread that takes pages from the queue into `index`.
    #[must_use]
    pub fn start(index: Index) -> Self {
        let index = Arc::new(index);
        let (queue, pages) = channel();
        let worker = Arc::clone(&index);
        std::thread::spawn(move || feed(&worker, &pages));
        Self { index, queue }
    }

    /// Puts a page in the queue. The page is in the results once the thread
    /// commits it, within a second.
    pub fn send(&self, title: &str, text: &str) {
        // The thread ends only with the process, so the queue stays open.
        let _ = self.queue.send((title.to_owned(), text.to_owned()));
    }

    /// The index, for searches.
    #[must_use]
    pub fn index(&self) -> &Index {
        &self.index
    }
}

/// Takes each batch from the queue, puts it in the index and commits it.
fn feed(index: &Index, pages: &Receiver<(String, String)>) {
    while let Ok(first) = pages.recv() {
        let batch = std::iter::once(first).chain(pages.try_iter());
        for (title, text) in batch {
            if let Err(e) = index.put(&title, &text) {
                tracing::error!("search index: {e}");
            }
        }
        if let Err(e) = index.commit() {
            tracing::error!("search index: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Hit, Index, Search};
    use std::time::{Duration, Instant};

    fn index(pages: &[(&str, &str)]) -> Index {
        let index = Index::new().unwrap_or_else(|e| unreachable!("{e}"));
        for (title, text) in pages {
            index
                .put(title, text)
                .unwrap_or_else(|e| unreachable!("{e}"));
        }
        index.commit().unwrap_or_else(|e| unreachable!("{e}"));
        index
    }

    fn titles(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.title.as_str()).collect()
    }

    #[test]
    fn a_search_finds_pages_with_all_the_words() -> Result<(), super::SearchError> {
        let index = index(&[
            (
                "Serotonin transporter",
                "The transporter moves serotonin back into the neuron.",
            ),
            ("Dopamine", "Dopamine is a <transmitter> & a hormone."),
            ("Notes", "The serotonin transporter has a short allele."),
        ]);
        assert_eq!(
            titles(&index.search("serotonin transporter", 10)?),
            ["Serotonin transporter", "Notes"]
        );
        let hits = index.search("hormone", 10)?;
        assert_eq!(
            hits,
            [Hit {
                title: "Dopamine".to_owned(),
                snippet: "Dopamine is a &lt;transmitter&gt; &amp; a <b>hormone</b>".to_owned(),
            }]
        );
        assert_eq!(index.search("absent", 10)?, Vec::<Hit>::new());
        assert_eq!(index.search("serotonin", 1)?.len(), 1);
        Ok(())
    }

    #[test]
    fn the_page_named_by_the_query_comes_first() -> Result<(), super::SearchError> {
        let index = index(&[
            ("Allele", "A text with no other word."),
            (
                "Short allele",
                "The allele, the allele, the allele and the allele again.",
            ),
        ]);
        assert_eq!(titles(&index.search("allele", 10)?)[0], "Allele");
        // A title match with no word in the text shows the start of the text.
        let long = "word ".repeat(100);
        let index = super::Index::new()?;
        index.put("Title only", &long)?;
        index.commit()?;
        let hits = index.search("title", 10)?;
        assert_eq!(hits[0].snippet.chars().count(), 200);
        assert!(hits[0].snippet.starts_with("word word"));
        Ok(())
    }

    #[test]
    fn a_new_text_replaces_the_old_one() -> Result<(), super::SearchError> {
        let index = index(&[("Page", "old words")]);
        index.put("Page", "new words")?;
        index.commit()?;
        assert_eq!(index.search("old", 10)?, Vec::<Hit>::new());
        assert_eq!(titles(&index.search("new", 10)?), ["Page"]);
        assert_eq!(index.titles("pa", 10)?, ["Page"]);
        Ok(())
    }

    #[test]
    fn titles_match_their_start_in_any_case() -> Result<(), super::SearchError> {
        let index = index(&[
            ("Serotonin", ""),
            ("serotonin transporter", ""),
            ("Sertraline", ""),
            ("Dopamine", ""),
        ]);
        assert_eq!(
            index.titles("SER", 10)?,
            ["Serotonin", "serotonin transporter", "Sertraline"]
        );
        assert_eq!(index.titles("sero", 1)?, ["Serotonin"]);
        assert_eq!(index.titles(" d", 10)?, ["Dopamine"]);
        assert_eq!(index.titles("x", 10)?, Vec::<String>::new());
        Ok(())
    }

    #[test]
    fn the_queue_feeds_the_index_within_a_second() -> Result<(), super::SearchError> {
        let search = Search::start(Index::new()?);
        let start = Instant::now();
        search.send("Queued", "a queued page");
        search.send("Second", "a queued page");
        while search.index().search("queued", 10)?.len() < 2 {
            assert!(start.elapsed() < Duration::from_secs(1), "not in the index");
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}
