//! Page titles (D71).
//!
//! A title is in full Unicode. In an address, an underscore stands for a
//! space, as in `/wiki/Page_title`.

/// Why a title is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TitleError {
    /// The title has no text.
    #[error("the title is empty")]
    Empty,
    /// The title has more than 255 bytes.
    #[error("the title is longer than 255 bytes")]
    TooLong,
    /// The title has a character that links and addresses use.
    #[error("the title has the character {0:?}")]
    Character(char),
}

/// A valid page title, with spaces and no underscores.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Title(String);

const FORBIDDEN: [char; 9] = ['#', '<', '>', '[', ']', '|', '{', '}', '/'];

impl Title {
    /// Reads a title from text or from an address. Underscores become
    /// spaces, runs of spaces become one, and the ends are trimmed.
    ///
    /// # Errors
    ///
    /// Refuses an empty title, a title of more than 255 bytes, and a title
    /// with a control character or one of `# < > [ ] | { } /`.
    pub fn parse(raw: &str) -> Result<Self, TitleError> {
        let spaced = raw.replace('_', " ");
        let title = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            return Err(TitleError::Empty);
        }
        if title.len() > 255 {
            return Err(TitleError::TooLong);
        }
        if let Some(c) = title
            .chars()
            .find(|c| c.is_control() || FORBIDDEN.contains(c))
        {
            return Err(TitleError::Character(c));
        }
        Ok(Self(title))
    }

    /// The title with spaces.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The title as it appears in an address, with underscores.
    #[must_use]
    pub fn to_path(&self) -> String {
        self.0.replace(' ', "_")
    }
}

impl std::fmt::Display for Title {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{Title, TitleError};

    #[test]
    fn underscores_and_spaces_become_one_space() -> Result<(), TitleError> {
        let t = Title::parse("  Serotonin__transporter _gene ")?;
        assert_eq!(t.as_str(), "Serotonin transporter gene");
        assert_eq!(t.to_path(), "Serotonin_transporter_gene");
        assert_eq!(t.to_string(), "Serotonin transporter gene");
        Ok(())
    }

    #[test]
    fn unicode_is_kept() -> Result<(), TitleError> {
        assert_eq!(Title::parse("Ångström_Δ")?.as_str(), "Ångström Δ");
        Ok(())
    }

    #[test]
    fn bad_titles_are_refused() {
        assert_eq!(Title::parse(" _ "), Err(TitleError::Empty));
        assert_eq!(Title::parse(&"a".repeat(256)), Err(TitleError::TooLong));
        assert_eq!(Title::parse("a#b"), Err(TitleError::Character('#')));
        assert_eq!(Title::parse("a\u{7}b"), Err(TitleError::Character('\u{7}')));
    }
}
