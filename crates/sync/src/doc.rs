//! The Loro document of one live session.

use loro::{ExportMode, LoroDoc, UpdateOptions, VersionVector};

/// The name of the text in the document.
const TEXT: &str = "body";

/// The longest text of a page in a session, in bytes.
pub const MAX_TEXT: usize = 4 << 20;

/// An error of a session document.
#[derive(Debug, thiserror::Error)]
pub enum DocError {
    /// Loro could not read an update or a version.
    #[error("Loro: {0}")]
    Loro(String),
    /// An update would make the text longer than [`MAX_TEXT`].
    #[error("the text is too long")]
    Long,
}

fn loro(e: impl std::fmt::Display) -> DocError {
    DocError::Loro(e.to_string())
}

/// The document of a session, and the version last written to the
/// database (D389).
pub struct Doc {
    doc: LoroDoc,
    flushed: VersionVector,
}

impl Doc {
    /// A new document that holds `text`. The insert is not yet flushed, so
    /// the first flush writes it.
    ///
    /// # Errors
    ///
    /// Gives an error if Loro refuses the text.
    pub fn new(text: &str) -> Result<Self, DocError> {
        let doc = LoroDoc::new();
        doc.get_text(TEXT).insert(0, text).map_err(loro)?;
        doc.commit();
        Ok(Self {
            doc,
            flushed: VersionVector::default(),
        })
    }

    /// The document made from the updates written before, in their order.
    /// All of them count as flushed.
    ///
    /// # Errors
    ///
    /// Gives an error if Loro cannot read an update.
    pub fn load<'a>(updates: impl IntoIterator<Item = &'a [u8]>) -> Result<Self, DocError> {
        let doc = LoroDoc::new();
        for update in updates {
            doc.import(update).map_err(loro)?;
        }
        let flushed = doc.oplog_vv();
        Ok(Self { doc, flushed })
    }

    /// The text of the page.
    #[must_use]
    pub fn text(&self) -> String {
        self.doc.get_text(TEXT).to_string()
    }

    /// Applies an update from an editor.
    ///
    /// # Errors
    ///
    /// Gives an error if Loro cannot read the update, or if the text would
    /// be longer than [`MAX_TEXT`]. The document does not change then.
    pub fn apply(&mut self, update: &[u8]) -> Result<(), DocError> {
        // An update holds its inserted text without compression, so a text
        // grows by at most the length of the update. The test
        // `an_update_holds_its_text_uncompressed` checks this. Only an
        // update that could pass the limit needs a trial on a copy.
        if self.doc.get_text(TEXT).len_utf8() + update.len() <= MAX_TEXT {
            self.doc.import(update).map_err(loro)?;
            return Ok(());
        }
        let trial = self.doc.fork();
        trial.import(update).map_err(loro)?;
        if trial.get_text(TEXT).len_utf8() > MAX_TEXT {
            return Err(DocError::Long);
        }
        self.doc.import(update).map_err(loro)?;
        Ok(())
    }

    /// The updates that a client with the encoded `version` does not have.
    /// An empty version means a client with nothing.
    ///
    /// # Errors
    ///
    /// Gives an error if Loro cannot read the version.
    pub fn since(&self, version: &[u8]) -> Result<Vec<u8>, DocError> {
        let from = if version.is_empty() {
            VersionVector::default()
        } else {
            VersionVector::decode(version).map_err(loro)?
        };
        self.doc.export(ExportMode::updates(&from)).map_err(loro)
    }

    /// Changes the text to `text` with the fewest edits, for a save made
    /// outside the session. Gives the update for the editors, or none if
    /// the text is the same.
    ///
    /// # Errors
    ///
    /// Gives an error if Loro fails.
    pub fn replace(&mut self, text: &str) -> Result<Option<Vec<u8>>, DocError> {
        if self.text() == text {
            return Ok(None);
        }
        let before = self.doc.oplog_vv();
        self.doc
            .get_text(TEXT)
            .update(text, UpdateOptions::default())
            .map_err(loro)?;
        self.doc.commit();
        self.doc
            .export(ExportMode::updates(&before))
            .map(Some)
            .map_err(loro)
    }

    /// The updates made since the last flush, or none. After this call
    /// they count as flushed.
    ///
    /// # Errors
    ///
    /// Gives an error if Loro fails.
    pub fn flush(&mut self) -> Result<Option<Vec<u8>>, DocError> {
        let now = self.doc.oplog_vv();
        if now == self.flushed {
            return Ok(None);
        }
        let update = self
            .doc
            .export(ExportMode::updates(&self.flushed))
            .map_err(loro)?;
        self.flushed = now;
        Ok(Some(update))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client_of(doc: &Doc) -> Result<LoroDoc, DocError> {
        let client = LoroDoc::new();
        client.import(&doc.since(&[])?).map_err(loro)?;
        Ok(client)
    }

    fn edit(client: &LoroDoc, at: usize, text: &str) -> Result<Vec<u8>, DocError> {
        let before = client.oplog_vv();
        client.get_text(TEXT).insert(at, text).map_err(loro)?;
        client.commit();
        client.export(ExportMode::updates(&before)).map_err(loro)
    }

    #[test]
    fn two_editors_reach_the_same_text() -> Result<(), DocError> {
        let mut doc = Doc::new("The cat.")?;
        let a = client_of(&doc)?;
        let b = client_of(&doc)?;
        let from_a = edit(&a, 4, "black ")?;
        let from_b = edit(&b, 7, " sat")?;
        doc.apply(&from_a)?;
        doc.apply(&from_b)?;
        assert_eq!(doc.text(), "The black cat sat.");
        a.import(&from_b).map_err(loro)?;
        b.import(&from_a).map_err(loro)?;
        assert_eq!(a.get_text(TEXT).to_string(), doc.text());
        assert_eq!(b.get_text(TEXT).to_string(), doc.text());
        Ok(())
    }

    #[test]
    fn a_client_gets_only_what_it_lacks() -> Result<(), DocError> {
        let mut doc = Doc::new("One.")?;
        let client = client_of(&doc)?;
        let version = client.oplog_vv().encode();
        let other = client_of(&doc)?;
        doc.apply(&edit(&other, 4, " Two.")?)?;
        client.import(&doc.since(&version)?).map_err(loro)?;
        assert_eq!(client.get_text(TEXT).to_string(), "One. Two.");
        assert!(doc.since(&[0xff, 0xff]).is_err());
        Ok(())
    }

    #[test]
    fn a_flushed_session_loads_back() -> Result<(), DocError> {
        let mut doc = Doc::new("First.")?;
        let one = doc.flush()?.ok_or_else(|| loro("no first flush"))?;
        assert!(doc.flush()?.is_none());
        let client = client_of(&doc)?;
        doc.apply(&edit(&client, 6, " Second.")?)?;
        let two = doc.flush()?.ok_or_else(|| loro("no second flush"))?;
        let mut back = Doc::load([one.as_slice(), two.as_slice()])?;
        assert_eq!(back.text(), "First. Second.");
        assert!(back.flush()?.is_none());
        Ok(())
    }

    #[test]
    fn a_replace_sends_the_change_to_the_editors() -> Result<(), DocError> {
        let mut doc = Doc::new("Alpha beta.")?;
        let client = client_of(&doc)?;
        assert!(doc.replace("Alpha beta.")?.is_none());
        let update = doc
            .replace("Alpha gamma beta.")?
            .ok_or_else(|| loro("no update"))?;
        client.import(&update).map_err(loro)?;
        assert_eq!(client.get_text(TEXT).to_string(), "Alpha gamma beta.");
        Ok(())
    }

    #[test]
    fn an_update_holds_its_text_uncompressed() -> Result<(), DocError> {
        let doc = Doc::new("")?;
        let client = client_of(&doc)?;
        let update = edit(&client, 0, &"x".repeat(1 << 20))?;
        assert!(update.len() >= 1 << 20, "{}", update.len());
        Ok(())
    }

    #[test]
    fn a_bad_or_long_update_leaves_the_text() -> Result<(), DocError> {
        let mut doc = Doc::new("Keep.")?;
        assert!(doc.apply(&[1, 2, 3]).is_err());
        let client = client_of(&doc)?;
        let long = edit(&client, 0, &"x".repeat(MAX_TEXT))?;
        assert!(matches!(doc.apply(&long), Err(DocError::Long)));
        assert_eq!(doc.text(), "Keep.");
        // A long first update into an empty text is refused too.
        let mut empty = Doc::new("")?;
        let fresh = client_of(&empty)?;
        let first = edit(&fresh, 0, &"y".repeat(MAX_TEXT + 1))?;
        assert!(matches!(empty.apply(&first), Err(DocError::Long)));
        assert_eq!(empty.text(), "");
        let most = client_of(&doc)?;
        doc.apply(&edit(&most, 0, &"x".repeat(MAX_TEXT - 5))?)?;
        assert_eq!(doc.text().len(), MAX_TEXT);
        Ok(())
    }
}
