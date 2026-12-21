//! Live editing sessions of one page.
//!
//! A session holds the text of a page as a Loro document (D4). Browsers
//! send and receive binary Loro updates over a WebSocket (D144). This crate
//! has the messages of that protocol and the document of one session. The
//! server crate has the sockets and the database.

mod doc;
pub mod protocol;

pub use doc::{Doc, DocError};
