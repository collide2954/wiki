//! Live editing sessions (D4, D144).
//!
//! Each page with editors has one session in memory. It holds the Loro
//! document of the page and sends each update to the other editors. A task
//! writes new updates to the database each second (D389), and saves the
//! text as a revision after 5 minutes without typing (D244). A session
//! with no editors and no unsaved text closes.

use crate::commit;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::response::Response;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use wiki_search::Search;
use wiki_store::{Store, StoreError, Title};
use wiki_sync::protocol::{ClientMessage, ServerMessage};
use wiki_sync::{Doc, DocError};

/// The most people that type in one page at the same time (D175).
pub(crate) const MAX_EDITORS: usize = 50;

/// How often a session writes its new updates (D389).
const FLUSH: Duration = Duration::from_secs(1);

/// The time without typing after which a session saves its text (D244).
pub(crate) const IDLE: Duration = Duration::from_mins(5);

/// The summary of a revision saved after [`IDLE`].
pub(crate) const IDLE_SUMMARY: &str = "Saved after a pause in typing";

/// The messages that a session sends to its editors at most, before a slow
/// editor loses its connection and joins again.
const QUEUE: usize = 1024;

/// An error of a live session.
#[derive(Debug, thiserror::Error)]
pub(crate) enum LiveError {
    #[error("store: {0}")]
    Store(#[from] StoreError),
    #[error("document: {0}")]
    Doc(#[from] DocError),
    #[error("the session is full")]
    Full,
}

/// A message to the editors of a session: to all of them, or to all but
/// the one that sent it.
#[derive(Clone)]
struct Out {
    /// The editor that does not get the message, or 0 for none.
    except: u32,
    frame: Arc<[u8]>,
}

struct Shared {
    doc: Doc,
    /// The text of the latest revision.
    saved: String,
    next_peer: u32,
    editors: usize,
    last_edit: Instant,
}

struct Session {
    title: Title,
    state: Mutex<Shared>,
    tx: broadcast::Sender<Out>,
}

impl Session {
    fn state(&self) -> MutexGuard<'_, Shared> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, except: u32, message: &ServerMessage) {
        // No receiver is not an error: the session may have no editors.
        let _ = self.tx.send(Out {
            except,
            frame: message.encode().into(),
        });
    }
}

/// The live sessions of the server.
#[derive(Clone)]
pub(crate) struct Live {
    inner: Arc<Inner>,
}

struct Inner {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    /// Lets one task at a time load a session from the database.
    opening: tokio::sync::Mutex<()>,
    store: Store,
    search: Search,
    idle: Duration,
}

impl Live {
    /// No sessions yet. A session saves after `idle` without typing.
    #[must_use]
    pub(crate) fn new(store: Store, search: Search, idle: Duration) -> Self {
        Self {
            inner: Arc::new(Inner {
                sessions: Mutex::new(HashMap::new()),
                opening: tokio::sync::Mutex::new(()),
                store,
                search,
                idle,
            }),
        }
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.inner
            .sessions
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The session of a page, loaded if it is not in memory. With `join`,
    /// it also adds an editor and gives the editor's number.
    async fn open(&self, title: &Title, join: bool) -> Result<(Arc<Session>, u32), LiveError> {
        let _one = self.inner.opening.lock().await;
        let found = self.sessions().get(title.as_str()).cloned();
        let session = if let Some(session) = found {
            session
        } else {
            let updates = self.inner.store.session_updates(title).await?;
            let saved = self
                .inner
                .store
                .load(title)
                .await?
                .map_or_else(String::new, |p| p.body);
            let doc = if updates.is_empty() {
                Doc::new(&saved)?
            } else {
                Doc::load(updates.iter().map(Vec::as_slice))?
            };
            let session = Arc::new(Session {
                title: title.clone(),
                state: Mutex::new(Shared {
                    doc,
                    saved,
                    next_peer: 1,
                    editors: 0,
                    last_edit: Instant::now(),
                }),
                tx: broadcast::channel(QUEUE).0,
            });
            self.sessions()
                .insert(title.as_str().to_owned(), Arc::clone(&session));
            tokio::spawn(self.clone().tend(Arc::clone(&session)));
            session
        };
        let peer = if join {
            let mut state = session.state();
            if state.editors >= MAX_EDITORS {
                return Err(LiveError::Full);
            }
            state.editors += 1;
            let peer = state.next_peer;
            state.next_peer += 1;
            peer
        } else {
            0
        };
        Ok((session, peer))
    }

    /// Brings the session of a page to a text saved outside it, such as by
    /// the form of the edit page. A page with no session record needs
    /// nothing.
    ///
    /// # Errors
    ///
    /// Gives an error if the database or the document fails.
    pub(crate) async fn saved_elsewhere(&self, title: &Title, text: &str) -> Result<(), LiveError> {
        let in_memory = self.sessions().contains_key(title.as_str());
        if !in_memory && self.inner.store.session_updates(title).await?.is_empty() {
            return Ok(());
        }
        let (session, _) = self.open(title, false).await?;
        let update = {
            let mut state = session.state();
            text.clone_into(&mut state.saved);
            state.doc.replace(text)?
        };
        if let Some(update) = update {
            session.send(0, &ServerMessage::Update(update));
        }
        Ok(())
    }

    /// Saves the text of a session as a revision and tells its editors.
    async fn save(&self, session: &Session, summary: &str) -> Result<(), LiveError> {
        let text = session.state().doc.text();
        let revision = commit(
            &self.inner.store,
            &self.inner.search,
            &session.title,
            &text,
            summary,
        )
        .await?;
        session.state().saved = text;
        session.send(0, &ServerMessage::Saved { revision });
        Ok(())
    }

    /// Writes new updates each second, saves after a pause, and closes the
    /// session when it has no editors and nothing unsaved.
    async fn tend(self, session: Arc<Session>) {
        let mut tick = tokio::time::interval(FLUSH);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = self.flush(&session).await {
                tracing::error!("session of {}: {e}", session.title.as_str());
                continue;
            }
            let (unsaved, pause) = {
                let state = session.state();
                (state.doc.text() != state.saved, state.last_edit.elapsed())
            };
            if unsaved && pause >= self.inner.idle {
                if let Err(e) = self.save(&session, IDLE_SUMMARY).await {
                    tracing::error!("session of {}: {e}", session.title.as_str());
                }
                continue;
            }
            if !unsaved && self.close_if_empty(&session) {
                break;
            }
        }
    }

    async fn flush(&self, session: &Session) -> Result<(), LiveError> {
        let update = session.state().doc.flush()?;
        if let Some(update) = update {
            self.inner
                .store
                .append_session_update(&session.title, &update)
                .await?;
        }
        Ok(())
    }

    fn close_if_empty(&self, session: &Session) -> bool {
        let mut sessions = self.sessions();
        if session.state().editors > 0 {
            return false;
        }
        sessions.remove(session.title.as_str());
        true
    }

    /// The answers to one message of an editor, for that editor alone.
    async fn answer(&self, session: &Session, peer: u32, frame: &[u8]) -> Vec<ServerMessage> {
        let message = match ClientMessage::decode(frame) {
            Ok(message) => message,
            Err(e) => {
                return vec![ServerMessage::Refused(format!(
                    "The server could not read a message: {e}."
                ))];
            }
        };
        match message {
            ClientMessage::Join(version) => {
                let since = session.state().doc.since(&version);
                match since {
                    Ok(update) => vec![
                        ServerMessage::Welcome {
                            peer,
                            name: name(peer),
                        },
                        ServerMessage::Update(update),
                    ],
                    Err(_) => vec![ServerMessage::Refused(
                        "The server could not read the version of the editor. Reload the page."
                            .into(),
                    )],
                }
            }
            ClientMessage::Update(update) => {
                let applied = {
                    let mut state = session.state();
                    let applied = state.doc.apply(&update);
                    if applied.is_ok() {
                        state.last_edit = Instant::now();
                    }
                    applied
                };
                match applied {
                    Ok(()) => {
                        session.send(peer, &ServerMessage::Update(update));
                        vec![]
                    }
                    Err(DocError::Long) => vec![ServerMessage::Refused(
                        "The page is too long. The server did not keep the last change.".into(),
                    )],
                    Err(DocError::Loro(_)) => vec![ServerMessage::Refused(
                        "The server could not apply the last change. Reload the page.".into(),
                    )],
                }
            }
            ClientMessage::Presence(body) => {
                session.send(
                    peer,
                    &ServerMessage::Presence {
                        peer,
                        name: name(peer),
                        body,
                    },
                );
                vec![]
            }
            ClientMessage::Save(summary) => match self.save(session, &summary).await {
                Ok(()) => vec![],
                Err(e) => {
                    tracing::error!("save of {}: {e}", session.title.as_str());
                    vec![ServerMessage::Refused(
                        "The server could not save the page. Try again later.".into(),
                    )]
                }
            },
        }
    }

    /// Runs the connection of one editor until it closes.
    async fn run(self, title: Title, mut socket: WebSocket) {
        let (session, peer) = match self.open(&title, true).await {
            Ok(opened) => opened,
            Err(e) => {
                let reason = if matches!(e, LiveError::Full) {
                    format!("This page has {MAX_EDITORS} editors. Try again later.")
                } else {
                    tracing::error!("open session of {}: {e}", title.as_str());
                    "The server could not open the page for editing. Try again later.".into()
                };
                let _ = socket
                    .send(Message::Binary(
                        ServerMessage::Refused(reason).encode().into(),
                    ))
                    .await;
                return;
            }
        };
        let mut rx = session.tx.subscribe();
        loop {
            tokio::select! {
                incoming = socket.recv() => {
                    let frame = match incoming {
                        Some(Ok(Message::Binary(frame))) => frame,
                        Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                        Some(Ok(_)) => continue,
                    };
                    for answer in self.answer(&session, peer, &frame).await {
                        if socket.send(Message::Binary(answer.encode().into())).await.is_err() {
                            break;
                        }
                    }
                }
                out = rx.recv() => match out {
                    Ok(out) if out.except == peer => {}
                    Ok(out) => {
                        if socket.send(Message::Binary(out.frame.to_vec().into())).await.is_err() {
                            break;
                        }
                    }
                    // A slow editor missed messages. It joins again with
                    // its version and gets what it lacks.
                    Err(_) => break,
                },
            }
        }
        session.state().editors -= 1;
        session.send(peer, &ServerMessage::Left { peer });
    }
}

/// The name of an editor in a session. Accounts come later; until then an
/// editor has a number (D402: only the other editors see it).
fn name(peer: u32) -> String {
    format!("Editor {peer}")
}

/// `GET /wiki/{title}/live`: the WebSocket of the live session.
pub(crate) async fn connect(
    State(live): State<Live>,
    Path(raw): Path<String>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, crate::PageError> {
    let title = crate::title(&raw)?;
    Ok(upgrade
        .max_message_size(wiki_sync::protocol::MAX_UPDATE + 1)
        .on_upgrade(move |socket| live.run(title, socket)))
}

#[cfg(test)]
mod tests {
    use super::{IDLE_SUMMARY, Live};
    use futures_util::{SinkExt as _, StreamExt as _};
    use loro::{ExportMode, LoroDoc};
    use sqlx::PgPool;
    use std::time::Duration;
    use tokio_tungstenite::tungstenite::Message;
    use wiki_store::{Store, Title};
    use wiki_sync::protocol::{ClientMessage, ServerMessage};

    type TestResult = Result<(), Box<dyn std::error::Error>>;
    type Socket = tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >;

    /// A server on a free port, with a session pause of `idle`.
    async fn server(
        pool: PgPool,
        idle: Duration,
    ) -> Result<(String, Store), Box<dyn std::error::Error>> {
        let store = Store::from_pool(pool);
        let search = wiki_search::Search::start(wiki_search::Index::new()?);
        let live = Live::new(store.clone(), search.clone(), idle);
        let app = crate::routes(crate::AppState {
            store: store.clone(),
            search,
            live,
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok((format!("ws://{addr}"), store))
    }

    /// An editor: a socket and its Loro document.
    struct Editor {
        socket: Socket,
        doc: LoroDoc,
        peer: u32,
    }

    impl Editor {
        async fn join(base: &str, page: &str) -> Result<Self, Box<dyn std::error::Error>> {
            let (socket, _) =
                tokio_tungstenite::connect_async(format!("{base}/wiki/{page}/live")).await?;
            let mut editor = Self {
                socket,
                doc: LoroDoc::new(),
                peer: 0,
            };
            editor.send(&ClientMessage::Join(Vec::new())).await?;
            match editor.next().await? {
                ServerMessage::Welcome { peer, name } => {
                    assert_eq!(name, format!("Editor {peer}"));
                    editor.peer = peer;
                }
                other => return Err(format!("{other:?}").into()),
            }
            match editor.next().await? {
                ServerMessage::Update(update) => {
                    editor.doc.import(&update)?;
                }
                other => return Err(format!("{other:?}").into()),
            }
            Ok(editor)
        }

        async fn send(&mut self, message: &ClientMessage) -> TestResult {
            self.socket
                .send(Message::Binary(message.encode().into()))
                .await?;
            Ok(())
        }

        async fn next(&mut self) -> Result<ServerMessage, Box<dyn std::error::Error>> {
            loop {
                let frame = tokio::time::timeout(Duration::from_secs(5), self.socket.next())
                    .await?
                    .ok_or("closed")??;
                if let Message::Binary(bytes) = frame {
                    return Ok(ServerMessage::decode(&bytes)?);
                }
            }
        }

        /// Waits for an update and applies it.
        async fn receive(&mut self) -> TestResult {
            loop {
                if let ServerMessage::Update(update) = self.next().await? {
                    self.doc.import(&update)?;
                    return Ok(());
                }
            }
        }

        async fn type_at(&mut self, at: usize, text: &str) -> TestResult {
            let before = self.doc.oplog_vv();
            self.doc.get_text("body").insert(at, text)?;
            self.doc.commit();
            let update = self.doc.export(ExportMode::updates(&before))?;
            self.send(&ClientMessage::Update(update)).await
        }

        fn text(&self) -> String {
            self.doc.get_text("body").to_string()
        }
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn two_editors_see_each_other_and_save(pool: PgPool) -> TestResult {
        let (base, store) = server(pool, super::IDLE).await?;
        let page = Title::parse("Shared")?;
        store.save(&page, "Hello.", "", &[]).await?;
        let mut a = Editor::join(&base, "Shared").await?;
        let mut b = Editor::join(&base, "Shared").await?;
        assert_eq!(a.text(), "Hello.");
        assert_ne!(a.peer, b.peer);
        a.type_at(5, " world").await?;
        b.receive().await?;
        assert_eq!(b.text(), "Hello world.");
        b.send(&ClientMessage::Presence(b"at 5".to_vec())).await?;
        match a.next().await? {
            ServerMessage::Presence { peer, name, body } => {
                assert_eq!(
                    (peer, name, body),
                    (b.peer, format!("Editor {}", b.peer), b"at 5".to_vec())
                );
            }
            other => return Err(format!("{other:?}").into()),
        }
        b.send(&ClientMessage::Save("Add a word".into())).await?;
        let ServerMessage::Saved { revision } = a.next().await? else {
            return Err("no saved message".into());
        };
        let saved = store.load(&page).await?.ok_or("no page")?;
        assert_eq!(
            (saved.body.as_str(), saved.revision),
            ("Hello world.", revision)
        );
        assert_eq!(store.history(&page).await?[0].summary, "Add a word");
        drop(b);
        let ServerMessage::Left { peer } = a.next().await? else {
            return Err("no left message".into());
        };
        assert_ne!(peer, a.peer);
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_pause_saves_and_the_session_comes_back(pool: PgPool) -> TestResult {
        let (base, store) = server(pool, Duration::from_millis(300)).await?;
        let page = Title::parse("Paused")?;
        let mut a = Editor::join(&base, "Paused").await?;
        assert_eq!(a.text(), "");
        a.type_at(0, "Typed then left.").await?;
        let ServerMessage::Saved { .. } = a.next().await? else {
            return Err("no saved message".into());
        };
        let history = store.history(&page).await?;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].summary, IDLE_SUMMARY);
        assert_ne!(store.session_updates(&page).await?, Vec::<Vec<u8>>::new());
        drop(a);
        // The session closes, then loads again from its updates.
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let b = Editor::join(&base, "Paused").await?;
        assert_eq!(b.text(), "Typed then left.");
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_form_save_reaches_the_editors(pool: PgPool) -> TestResult {
        let (base, store) = server(pool, super::IDLE).await?;
        let mut a = Editor::join(&base, "Form").await?;
        a.type_at(0, "Live text.").await?;
        tokio::time::sleep(Duration::from_millis(200)).await;
        let http = base.replace("ws://", "http://");
        let addr = http.trim_start_matches("http://");
        let body = "body=Form+text.&summary=From+the+form";
        let mut stream = tokio::net::TcpStream::connect(addr).await?;
        let request = format!(
            "POST /wiki/Form HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        tokio::io::AsyncWriteExt::write_all(&mut stream, request.as_bytes()).await?;
        let mut answer = String::new();
        tokio::io::AsyncReadExt::read_to_string(&mut stream, &mut answer).await?;
        assert!(answer.starts_with("HTTP/1.1 303"), "{answer}");
        a.receive().await?;
        assert_eq!(a.text(), "Form text.");
        let page = Title::parse("Form")?;
        assert_eq!(
            store.load(&page).await?.ok_or("no page")?.body,
            "Form text."
        );
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_bad_message_is_refused(pool: PgPool) -> TestResult {
        let (base, _) = server(pool, super::IDLE).await?;
        let mut a = Editor::join(&base, "Bad").await?;
        a.send(&ClientMessage::Update(vec![1, 2, 3])).await?;
        assert!(matches!(a.next().await?, ServerMessage::Refused(_)));
        a.socket.send(Message::Binary(vec![77].into())).await?;
        assert!(matches!(a.next().await?, ServerMessage::Refused(_)));
        a.send(&ClientMessage::Join(vec![0xff])).await?;
        assert!(matches!(a.next().await?, ServerMessage::Refused(_)));
        Ok(())
    }
}
