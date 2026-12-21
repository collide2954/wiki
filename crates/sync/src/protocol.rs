//! The messages of the live session (D144).
//!
//! Each WebSocket message is one binary frame. The first byte is the kind
//! of the message. A count is 4 bytes, little-endian. A text is a count of
//! bytes and then UTF-8. The browser module `web/src/protocol.ts` has the
//! same format.

/// The largest Loro update that a client may send, in bytes.
pub const MAX_UPDATE: usize = 1 << 20;

/// The largest presence record that a client may send, in bytes.
pub const MAX_PRESENCE: usize = 1024;

/// The longest save summary, in bytes.
pub const MAX_SUMMARY: usize = 500;

/// A message from a browser to the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMessage {
    /// The first message. It holds the Loro version vector of the client,
    /// empty for a client with no text yet.
    Join(Vec<u8>),
    /// A Loro update made by the client.
    Update(Vec<u8>),
    /// The cursor and selection of the client. The server does not read
    /// it, and sends it to the other editors.
    Presence(Vec<u8>),
    /// A request to save the text as a revision, with its summary.
    Save(String),
}

/// A message from the server to a browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerMessage {
    /// The answer to a join: the number and the name of the client in
    /// this session.
    Welcome { peer: u32, name: String },
    /// A Loro update from the server or from another editor.
    Update(Vec<u8>),
    /// The presence record of another editor.
    Presence {
        peer: u32,
        name: String,
        body: Vec<u8>,
    },
    /// Another editor left the session.
    Left { peer: u32 },
    /// The text was saved as a revision with this public identifier.
    Saved { revision: String },
    /// The server refused a message, with the reason for the person.
    Refused(String),
}

/// A message that cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolError {
    #[error("empty message")]
    Empty,
    #[error("unknown kind {0}")]
    Kind(u8),
    #[error("message ends too soon")]
    Short,
    #[error("message too large")]
    Large,
    #[error("text is not UTF-8")]
    Utf8,
    #[error("bytes after the end of the message")]
    Trailing,
}

const JOIN: u8 = 1;
const UPDATE: u8 = 2;
const PRESENCE: u8 = 3;
const SAVE: u8 = 4;
const WELCOME: u8 = 101;
const SERVER_UPDATE: u8 = 102;
const SERVER_PRESENCE: u8 = 103;
const LEFT: u8 = 104;
const SAVED: u8 = 105;
const REFUSED: u8 = 106;

/// Reads the parts of a message from its start to its end.
struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn u32(&mut self) -> Result<u32, ProtocolError> {
        let (head, rest) = self
            .rest
            .split_first_chunk::<4>()
            .ok_or(ProtocolError::Short)?;
        self.rest = rest;
        Ok(u32::from_le_bytes(*head))
    }

    fn bytes(&mut self) -> Result<&'a [u8], ProtocolError> {
        let n = usize::try_from(self.u32()?).map_err(|_| ProtocolError::Large)?;
        if n > self.rest.len() {
            return Err(ProtocolError::Short);
        }
        let (head, rest) = self.rest.split_at(n);
        self.rest = rest;
        Ok(head)
    }

    fn text(&mut self) -> Result<String, ProtocolError> {
        let bytes = self.bytes()?;
        String::from_utf8(bytes.to_vec()).map_err(|_| ProtocolError::Utf8)
    }

    /// All the bytes that remain, at most `max`.
    fn rest(&mut self, max: usize) -> Result<Vec<u8>, ProtocolError> {
        if self.rest.len() > max {
            return Err(ProtocolError::Large);
        }
        let all = self.rest.to_vec();
        self.rest = &[];
        Ok(all)
    }

    fn end(&self) -> Result<(), ProtocolError> {
        if self.rest.is_empty() {
            Ok(())
        } else {
            Err(ProtocolError::Trailing)
        }
    }
}

fn put_u32(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&n.to_le_bytes());
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    // A message is at most a few megabytes, far under 4 GB.
    put_u32(out, u32::try_from(bytes.len()).unwrap_or(u32::MAX));
    out.extend_from_slice(bytes);
}

fn split(frame: &[u8]) -> Result<(u8, Reader<'_>), ProtocolError> {
    let (&kind, rest) = frame.split_first().ok_or(ProtocolError::Empty)?;
    Ok((kind, Reader { rest }))
}

impl ClientMessage {
    /// Reads a message from a frame.
    ///
    /// # Errors
    ///
    /// Gives an error for a frame that is not a whole client message, or
    /// that is larger than its limit.
    pub fn decode(frame: &[u8]) -> Result<Self, ProtocolError> {
        let (kind, mut r) = split(frame)?;
        let message = match kind {
            JOIN => Self::Join(r.rest(MAX_UPDATE)?),
            UPDATE => Self::Update(r.rest(MAX_UPDATE)?),
            PRESENCE => Self::Presence(r.rest(MAX_PRESENCE)?),
            SAVE => {
                let summary = r.text()?;
                if summary.len() > MAX_SUMMARY {
                    return Err(ProtocolError::Large);
                }
                Self::Save(summary)
            }
            other => return Err(ProtocolError::Kind(other)),
        };
        r.end()?;
        Ok(message)
    }

    /// Writes the message as a frame.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Self::Join(v) => {
                out.push(JOIN);
                out.extend_from_slice(v);
            }
            Self::Update(u) => {
                out.push(UPDATE);
                out.extend_from_slice(u);
            }
            Self::Presence(p) => {
                out.push(PRESENCE);
                out.extend_from_slice(p);
            }
            Self::Save(s) => {
                out.push(SAVE);
                put_bytes(&mut out, s.as_bytes());
            }
        }
        out
    }
}

impl ServerMessage {
    /// Reads a message from a frame.
    ///
    /// # Errors
    ///
    /// Gives an error for a frame that is not a whole server message.
    pub fn decode(frame: &[u8]) -> Result<Self, ProtocolError> {
        let (kind, mut r) = split(frame)?;
        let message = match kind {
            WELCOME => Self::Welcome {
                peer: r.u32()?,
                name: r.text()?,
            },
            SERVER_UPDATE => Self::Update(r.rest(usize::MAX)?),
            SERVER_PRESENCE => Self::Presence {
                peer: r.u32()?,
                name: r.text()?,
                body: r.rest(MAX_PRESENCE)?,
            },
            LEFT => Self::Left { peer: r.u32()? },
            SAVED => Self::Saved {
                revision: r.text()?,
            },
            REFUSED => Self::Refused(r.text()?),
            other => return Err(ProtocolError::Kind(other)),
        };
        r.end()?;
        Ok(message)
    }

    /// Writes the message as a frame.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Self::Welcome { peer, name } => {
                out.push(WELCOME);
                put_u32(&mut out, *peer);
                put_bytes(&mut out, name.as_bytes());
            }
            Self::Update(u) => {
                out.push(SERVER_UPDATE);
                out.extend_from_slice(u);
            }
            Self::Presence { peer, name, body } => {
                out.push(SERVER_PRESENCE);
                put_u32(&mut out, *peer);
                put_bytes(&mut out, name.as_bytes());
                out.extend_from_slice(body);
            }
            Self::Left { peer } => {
                out.push(LEFT);
                put_u32(&mut out, *peer);
            }
            Self::Saved { revision } => {
                out.push(SAVED);
                put_bytes(&mut out, revision.as_bytes());
            }
            Self::Refused(reason) => {
                out.push(REFUSED);
                put_bytes(&mut out, reason.as_bytes());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_save_has_a_counted_summary() {
        let frame = ClientMessage::Save("Fix a typo".into()).encode();
        assert_eq!(frame[0], SAVE);
        assert_eq!(&frame[1..5], &10u32.to_le_bytes());
        assert_eq!(&frame[5..], b"Fix a typo");
    }

    #[test]
    fn a_bad_frame_has_a_named_error() {
        assert_eq!(ClientMessage::decode(&[]), Err(ProtocolError::Empty));
        assert_eq!(ClientMessage::decode(&[9]), Err(ProtocolError::Kind(9)));
        assert_eq!(
            ClientMessage::decode(&[SAVE, 1, 0]),
            Err(ProtocolError::Short)
        );
        assert_eq!(
            ClientMessage::decode(&[SAVE, 2, 0, 0, 0, b'a']),
            Err(ProtocolError::Short)
        );
        assert_eq!(
            ClientMessage::decode(&[SAVE, 1, 0, 0, 0, 0xff]),
            Err(ProtocolError::Utf8)
        );
        assert_eq!(
            ClientMessage::decode(&[SAVE, 1, 0, 0, 0, b'a', b'b']),
            Err(ProtocolError::Trailing)
        );
        assert_eq!(
            ServerMessage::decode(&[LEFT, 1, 0, 0]),
            Err(ProtocolError::Short)
        );
        assert_eq!(
            ServerMessage::decode(&[JOIN]),
            Err(ProtocolError::Kind(JOIN))
        );
    }

    #[test]
    fn a_message_over_its_limit_is_refused() {
        let mut frame = vec![PRESENCE];
        frame.resize(MAX_PRESENCE + 1, 0);
        assert_eq!(
            ClientMessage::decode(&frame),
            Ok(ClientMessage::Presence(vec![0; MAX_PRESENCE]))
        );
        frame.push(0);
        assert_eq!(ClientMessage::decode(&frame), Err(ProtocolError::Large));
        let mut frame = vec![UPDATE];
        frame.resize(MAX_UPDATE + 2, 0);
        assert_eq!(ClientMessage::decode(&frame), Err(ProtocolError::Large));
        let long = ClientMessage::Save("a".repeat(MAX_SUMMARY + 1)).encode();
        assert_eq!(ClientMessage::decode(&long), Err(ProtocolError::Large));
        let most = ClientMessage::Save("a".repeat(MAX_SUMMARY)).encode();
        assert!(ClientMessage::decode(&most).is_ok());
    }

    fn client() -> impl Strategy<Value = ClientMessage> {
        let bytes = || proptest::collection::vec(any::<u8>(), 0..64);
        prop_oneof![
            bytes().prop_map(ClientMessage::Join),
            bytes().prop_map(ClientMessage::Update),
            bytes().prop_map(ClientMessage::Presence),
            ".{0,40}".prop_map(ClientMessage::Save),
        ]
    }

    fn server() -> impl Strategy<Value = ServerMessage> {
        let bytes = || proptest::collection::vec(any::<u8>(), 0..64);
        prop_oneof![
            (any::<u32>(), ".{0,20}")
                .prop_map(|(peer, name)| ServerMessage::Welcome { peer, name }),
            bytes().prop_map(ServerMessage::Update),
            (any::<u32>(), ".{0,20}", bytes())
                .prop_map(|(peer, name, body)| ServerMessage::Presence { peer, name, body }),
            any::<u32>().prop_map(|peer| ServerMessage::Left { peer }),
            ".{0,20}".prop_map(|revision| ServerMessage::Saved { revision }),
            ".{0,40}".prop_map(ServerMessage::Refused),
        ]
    }

    proptest! {
        #[test]
        fn a_client_message_reads_back(m in client()) {
            prop_assert_eq!(ClientMessage::decode(&m.encode()), Ok(m));
        }

        #[test]
        fn a_server_message_reads_back(m in server()) {
            prop_assert_eq!(ServerMessage::decode(&m.encode()), Ok(m));
        }

        #[test]
        fn any_bytes_read_or_fail_without_a_panic(frame in proptest::collection::vec(any::<u8>(), 0..64)) {
            if let Ok(m) = ClientMessage::decode(&frame) {
                prop_assert_eq!(m.encode(), frame.clone());
            }
            if let Ok(m) = ServerMessage::decode(&frame) {
                prop_assert_eq!(m.encode(), frame);
            }
        }
    }
}
