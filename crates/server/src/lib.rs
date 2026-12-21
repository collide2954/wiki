//! The HTTP server.
//!
//! The server saves a page to PostgreSQL and serves it as HTML through
//! Askama templates (D258), in the layout of D576. Addresses have the form
//! `/wiki/Page_title` (D71).

use askama::Template;
use axum::Router;
use axum::extract::{Form, Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use serde::Deserialize;
use std::net::SocketAddr;
use std::sync::LazyLock;
use wiki_render::Section;
use wiki_search::{Hit, Search, SearchError};
use wiki_store::{Store, StoreError, Title};

mod editor;
mod fonts;
mod live;

/// The stylesheet of each page: the font faces of D29, then the rules.
const CSS: &str = concat!(
    include_str!("../static/fonts.css"),
    include_str!("../static/site.css")
);

/// The address of the stylesheet. Its name holds a hash of its content, so
/// a browser can keep it for a year and still gets each new version.
static STYLESHEET: LazyLock<String> =
    LazyLock::new(|| format!("/static/site-{:016x}.css", fnv1a(CSS.as_bytes())));

/// The address of the stylesheet, for the templates.
fn stylesheet() -> &'static str {
    &STYLESHEET
}

/// The 64-bit FNV-1a hash. It names versions; it is not for security.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The title of the page at `/`.
pub const MAIN_PAGE: &str = "Main_page";

/// An error that stops the server.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// A setting is missing or wrong.
    #[error("setting {name}: {problem}")]
    Config { name: &'static str, problem: String },
    /// The store failed.
    #[error("store: {0}")]
    Store(#[from] StoreError),
    /// The address could not be used.
    #[error("network: {0}")]
    Io(#[from] std::io::Error),
    /// The search index failed.
    #[error("{0}")]
    Search(#[from] SearchError),
}

/// The settings of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The address to listen on, from `WIKI_ADDR`. The default is
    /// `127.0.0.1:8080`.
    pub addr: SocketAddr,
    /// The address of the database, from `DATABASE_URL`.
    pub database_url: String,
}

impl Config {
    /// Reads the settings through `var`, which gives the value of an
    /// environment variable.
    ///
    /// # Errors
    ///
    /// Fails when `DATABASE_URL` is missing or `WIKI_ADDR` is not an address.
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Result<Self, ServerError> {
        let addr = match var("WIKI_ADDR") {
            Some(a) => a
                .parse()
                .map_err(|e: std::net::AddrParseError| ServerError::Config {
                    name: "WIKI_ADDR",
                    problem: e.to_string(),
                })?,
            None => SocketAddr::from(([127, 0, 0, 1], 8080)),
        };
        let database_url =
            var("DATABASE_URL")
                .filter(|u| !u.is_empty())
                .ok_or(ServerError::Config {
                    name: "DATABASE_URL",
                    problem: "missing".to_owned(),
                })?;
        Ok(Self { addr, database_url })
    }
}

/// Connects to the database, applies the migrations and serves requests
/// until the process gets an interrupt or a stop signal.
///
/// # Errors
///
/// Fails when the database or the address cannot be used.
pub async fn serve(config: Config) -> Result<(), ServerError> {
    let store = Store::connect(&config.database_url).await?;
    store.migrate().await?;
    let search = index_all(&store).await?;
    let listener = tokio::net::TcpListener::bind(config.addr).await?;
    tracing::info!("listening on {}", listener.local_addr()?);
    axum::serve(listener, app(store, search))
        .with_graceful_shutdown(stop_signal())
        .await?;
    tracing::info!("stopped");
    Ok(())
}

async fn stop_signal() {
    let interrupt = tokio::signal::ctrl_c();
    match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(mut term) => {
            tokio::select! {
                _ = interrupt => {}
                _ = term.recv() => {}
            }
        }
        Err(_) => {
            let _ = interrupt.await;
        }
    }
}

/// Fills a new search index with the latest text of each page and starts
/// the queue that feeds it (D16).
///
/// # Errors
///
/// Fails when the store or the index fails.
pub async fn index_all(store: &Store) -> Result<Search, ServerError> {
    let index = wiki_search::Index::new()?;
    let pages = store.latest_pages().await?;
    for (title, body) in &pages {
        index.put(title, &search_text(body))?;
    }
    index.commit()?;
    tracing::info!("search index: {} pages", pages.len());
    Ok(Search::start(index))
}

/// The text of a page for the search index.
fn search_text(body: &str) -> String {
    wiki_render::Parsed::new(body).render(&[]).text()
}

/// The parts that each request can use.
#[derive(Clone)]
struct AppState {
    store: Store,
    search: Search,
    live: live::Live,
}

impl axum::extract::FromRef<AppState> for live::Live {
    fn from_ref(state: &AppState) -> Self {
        state.live.clone()
    }
}

impl axum::extract::FromRef<AppState> for Store {
    fn from_ref(state: &AppState) -> Self {
        state.store.clone()
    }
}

impl axum::extract::FromRef<AppState> for Search {
    fn from_ref(state: &AppState) -> Self {
        state.search.clone()
    }
}

/// The routes of the wiki.
pub fn app(store: Store, search: Search) -> Router {
    let live = live::Live::new(store.clone(), search.clone(), live::IDLE);
    routes(AppState {
        store,
        search,
        live,
    })
}

fn routes(state: AppState) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Redirect::to(&format!("/wiki/{MAIN_PAGE}")) }),
        )
        .route("/health", get(|| async { "ok" }))
        .route("/static/{file}", get(asset))
        .route("/static/fonts/{version}/{file}", get(font))
        .route("/static/editor/{version}/{file}", get(editor_file))
        .route("/wiki/{title}", get(read).post(save))
        .route("/wiki/{title}/edit", get(edit))
        .route("/wiki/{title}/history", get(history))
        .route("/wiki/{title}/diff", get(diff))
        .route("/wiki/{title}/links", get(links_here))
        .route("/wiki/{title}/live", get(live::connect))
        .route("/search", get(search_page))
        .route("/api/titles", get(titles))
        .with_state(state)
}

#[derive(Template)]
#[template(path = "page.html")]
struct PageView<'a> {
    title: &'a str,
    path: &'a str,
    body: &'a str,
    notes: &'a str,
    contents: &'a [Section],
    saved: &'a str,
}

/// One row of the history list.
struct HistoryRow {
    id: String,
    saved: String,
    size: String,
    change: String,
    /// `grew`, `shrank` or `same`, for the color of the change.
    class: &'static str,
    summary: String,
    /// The revision before this one, for the link to the diff.
    previous: Option<String>,
}

#[derive(Template)]
#[template(path = "history.html")]
struct HistoryView<'a> {
    title: &'a str,
    path: &'a str,
    chart: &'a str,
    rows: &'a [HistoryRow],
}

#[derive(Template)]
#[template(path = "diff.html")]
struct DiffView<'a> {
    title: &'a str,
    path: &'a str,
    old: &'a str,
    new: &'a str,
    old_saved: &'a str,
    new_saved: &'a str,
    diff: &'a str,
}

#[derive(Template)]
#[template(path = "missing.html")]
struct MissingView<'a> {
    title: &'a str,
    path: &'a str,
    hits: &'a [Found],
}

/// One search result with the address of its page.
struct Found {
    title: String,
    path: String,
    snippet: String,
}

fn found(hits: Vec<Hit>) -> Vec<Found> {
    hits.into_iter()
        .map(|h| Found {
            path: h.title.replace(' ', "_"),
            title: h.title,
            snippet: h.snippet,
        })
        .collect()
}

/// The most results on one search page.
const RESULTS: usize = 20;

/// The most titles for titles as you type.
const TITLES: usize = 10;

#[derive(Template)]
#[template(path = "search.html")]
struct SearchView<'a> {
    query: &'a str,
    hits: &'a [Found],
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
}

/// The search page (D224, D582).
async fn search_page(
    State(search): State<Search>,
    Query(query): Query<SearchQuery>,
) -> Result<Response, PageError> {
    let wanted = query.q.trim();
    let hits = if wanted.is_empty() {
        Vec::new()
    } else {
        found(search.index().search(wanted, RESULTS)?)
    };
    Ok(html(
        StatusCode::OK,
        &SearchView {
            query: wanted,
            hits: &hits,
        },
    ))
}

#[derive(Deserialize)]
struct TitlesQuery {
    #[serde(default)]
    prefix: String,
}

/// The titles that start with a prefix, as JSON, for titles as you type
/// (D54).
async fn titles(
    State(search): State<Search>,
    Query(query): Query<TitlesQuery>,
) -> Result<axum::Json<Vec<String>>, PageError> {
    if query.prefix.trim().is_empty() {
        return Ok(axum::Json(Vec::new()));
    }
    Ok(axum::Json(search.index().titles(&query.prefix, TITLES)?))
}

#[derive(Template)]
#[template(path = "edit.html")]
struct EditView<'a> {
    title: &'a str,
    path: &'a str,
    body: &'a str,
    /// The addresses of the live editor, if the binary has it.
    editor: Option<&'a editor::Addresses>,
}

#[derive(Template)]
#[template(path = "error.html")]
struct ErrorView<'a> {
    heading: &'a str,
    message: &'a str,
}

/// A failed request, shown as a plain page that says what to do.
enum PageError {
    BadTitle(String),
    NoRevision,
    Search(SearchError),
    Store(StoreError),
}

impl From<SearchError> for PageError {
    fn from(e: SearchError) -> Self {
        Self::Search(e)
    }
}

impl From<StoreError> for PageError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl IntoResponse for PageError {
    fn into_response(self) -> Response {
        match self {
            Self::BadTitle(problem) => html(
                StatusCode::BAD_REQUEST,
                &ErrorView {
                    heading: "Bad title",
                    message: &format!("This title cannot be used: {problem}."),
                },
            ),
            Self::NoRevision => html(
                StatusCode::NOT_FOUND,
                &ErrorView {
                    heading: "No such revision",
                    message: "This page has no revision with that identifier. Open the history of the page to choose one.",
                },
            ),
            Self::Search(e) => {
                tracing::error!("{e}");
                html(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &ErrorView {
                        heading: "Server error",
                        message: "The server could not search. Try again later.",
                    },
                )
            }
            Self::Store(e) => {
                tracing::error!("store: {e}");
                html(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &ErrorView {
                        heading: "Server error",
                        message: "The server could not do this. Try again later.",
                    },
                )
            }
        }
    }
}

fn html(status: StatusCode, view: &impl Template) -> Response {
    match view.render() {
        Ok(body) => (
            status,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            body,
        )
            .into_response(),
        Err(e) => {
            tracing::error!("template: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, "template error").into_response()
        }
    }
}

fn title(raw: &str) -> Result<Title, PageError> {
    Title::parse(raw).map_err(|e| PageError::BadTitle(e.to_string()))
}

async fn read(
    State(store): State<Store>,
    State(search): State<Search>,
    Path(raw): Path<String>,
) -> Result<Response, PageError> {
    let title = title(&raw)?;
    let path = title.to_path();
    if raw != path {
        return Ok(Redirect::permanent(&format!("/wiki/{path}")).into_response());
    }
    Ok(match store.load(&title).await? {
        Some(page) => {
            let parsed = wiki_render::Parsed::new(&page.body);
            let missing = store.missing(&parsed.links()).await?;
            let rendered = parsed.render(&missing);
            html(
                StatusCode::OK,
                &PageView {
                    title: title.as_str(),
                    path: &path,
                    body: rendered.body.as_str(),
                    notes: rendered.notes.as_str(),
                    contents: rendered.contents(),
                    saved: &page.saved,
                },
            )
        }
        None => html(
            StatusCode::NOT_FOUND,
            &MissingView {
                title: title.as_str(),
                path: &path,
                // D270: the pages that use the words of the title.
                hits: &found(search.index().search(title.as_str(), RESULTS)?),
            },
        ),
    })
}

async fn edit(State(store): State<Store>, Path(raw): Path<String>) -> Result<Response, PageError> {
    let title = title(&raw)?;
    let path = title.to_path();
    let body = store
        .load(&title)
        .await?
        .map_or_else(String::new, |p| p.body);
    Ok(html(
        StatusCode::OK,
        &EditView {
            title: title.as_str(),
            path: &path,
            body: &body,
            editor: editor::built(),
        },
    ))
}

/// Serves a file of the editor bundle.
async fn editor_file(uri: axum::http::Uri, headers: axum::http::HeaderMap) -> Response {
    editor::serve(editor::BUNDLE.as_ref(), uri.path(), &headers)
}

/// Serves the stylesheet under its versioned name. Any other name is not
/// found.
async fn asset(Path(file): Path<String>) -> Response {
    if format!("/static/{file}") == stylesheet() {
        (
            [
                (header::CONTENT_TYPE, "text/css; charset=utf-8"),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            CSS,
        )
            .into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

/// Serves a font file (D29). The address holds the version of the fonts,
/// so a browser can keep a file for a year.
async fn font(Path((version, file)): Path<(String, String)>) -> Response {
    match fonts::FILES.iter().find(|(name, _)| *name == file) {
        Some((_, bytes)) if version == fonts::VERSION => (
            [
                (header::CONTENT_TYPE, "font/woff2"),
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            ],
            *bytes,
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct SaveForm {
    body: String,
    #[serde(default)]
    summary: String,
}

async fn history(
    State(store): State<Store>,
    Path(raw): Path<String>,
) -> Result<Response, PageError> {
    let title = title(&raw)?;
    let path = title.to_path();
    let revisions = store.history(&title).await?;
    let rows: Vec<HistoryRow> = revisions
        .iter()
        .enumerate()
        .map(|(k, r)| {
            let before = revisions.get(k + 1);
            let delta = i64::from(r.size) - before.map_or(0, |b| i64::from(b.size));
            HistoryRow {
                id: r.id.clone(),
                saved: r.saved.clone(),
                size: wiki_render::size_text(i64::from(r.size)),
                change: if delta > 0 {
                    format!("+{delta}")
                } else {
                    delta.to_string()
                },
                class: match delta.signum() {
                    1 => "grew",
                    -1 => "shrank",
                    _ => "same",
                },
                summary: r.summary.clone(),
                previous: before.map(|b| b.id.clone()),
            }
        })
        .collect();
    let points: Vec<wiki_render::Point> = revisions
        .iter()
        .rev()
        .zip(rows.iter().rev())
        .map(|(r, row)| wiki_render::Point {
            time: r.time,
            size: i64::from(r.size),
            label: format!("{}: {} bytes, {}", row.saved, row.change, row.summary),
        })
        .collect();
    let first = revisions.last().map_or("", |r| r.saved.as_str());
    let last = revisions.first().map_or("", |r| r.saved.as_str());
    let chart = wiki_render::history_chart(&points, first, last);
    Ok(html(
        if rows.is_empty() {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::OK
        },
        &HistoryView {
            title: title.as_str(),
            path: &path,
            chart: chart.as_ref().map_or("", wiki_render::Html::as_str),
            rows: &rows,
        },
    ))
}

/// A page title with its address.
struct Linked {
    title: String,
    path: String,
}

#[derive(Template)]
#[template(path = "links.html")]
struct LinksView<'a> {
    title: &'a str,
    path: &'a str,
    sources: &'a [Linked],
}

/// The pages that link to a page (D24).
async fn links_here(
    State(store): State<Store>,
    Path(raw): Path<String>,
) -> Result<Response, PageError> {
    let title = title(&raw)?;
    let path = title.to_path();
    let sources: Vec<Linked> = store
        .links_to(&title)
        .await?
        .into_iter()
        .filter_map(|s| Title::parse(&s).ok())
        .map(|t| Linked {
            path: t.to_path(),
            title: t.as_str().to_owned(),
        })
        .collect();
    Ok(html(
        StatusCode::OK,
        &LinksView {
            title: title.as_str(),
            path: &path,
            sources: &sources,
        },
    ))
}

#[derive(Deserialize)]
struct DiffQuery {
    old: String,
    new: String,
}

async fn diff(
    State(store): State<Store>,
    Path(raw): Path<String>,
    Query(query): Query<DiffQuery>,
) -> Result<Response, PageError> {
    let title = title(&raw)?;
    let path = title.to_path();
    let (Some(old), Some(new)) = (
        store.revision(&title, &query.old).await?,
        store.revision(&title, &query.new).await?,
    ) else {
        return Err(PageError::NoRevision);
    };
    let diff = wiki_render::diff_html(&old.body, &new.body);
    Ok(html(
        StatusCode::OK,
        &DiffView {
            title: title.as_str(),
            path: &path,
            old: &old.revision,
            new: &new.revision,
            old_saved: &old.saved,
            new_saved: &new.saved,
            diff: diff.as_str(),
        },
    ))
}

async fn save(
    State(state): State<AppState>,
    Path(raw): Path<String>,
    Form(form): Form<SaveForm>,
) -> Result<Response, PageError> {
    let title = title(&raw)?;
    let body = form.body.replace("\r\n", "\n");
    commit(&state.store, &state.search, &title, &body, &form.summary).await?;
    if let Err(e) = state.live.saved_elsewhere(&title, &body).await {
        // The revision is saved. The editors of a session see the change
        // when they join again.
        tracing::error!("session of {}: {e}", title.as_str());
    }
    Ok(Redirect::to(&format!("/wiki/{}", title.to_path())).into_response())
}

/// Saves a text as a revision with its links, and sends it to the search
/// index. Gives the public identifier of the revision.
async fn commit(
    store: &Store,
    search: &Search,
    title: &Title,
    body: &str,
    summary: &str,
) -> Result<String, StoreError> {
    let links = wiki_render::links(body);
    let revision = store.save(title, body, summary, &links).await?;
    search.send(title.as_str(), &search_text(body));
    Ok(revision)
}

#[cfg(test)]
mod tests {
    use super::{Config, ServerError, app};
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use sqlx::PgPool;
    use tower::ServiceExt as _;
    use wiki_store::Store;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// An empty search index for one test.
    fn search() -> wiki_search::Search {
        wiki_search::Search::start(
            wiki_search::Index::new().unwrap_or_else(|e| unreachable!("{e}")),
        )
    }

    async fn send(
        pool: &PgPool,
        request: Request<Body>,
    ) -> Result<(StatusCode, String, String), Box<dyn std::error::Error>> {
        let response = app(Store::from_pool(pool.clone()), search())
            .oneshot(request)
            .await?;
        let status = response.status();
        let location = response
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
        Ok((status, location, String::from_utf8(bytes.to_vec())?))
    }

    fn get(uri: &str) -> Result<Request<Body>, axum::http::Error> {
        Request::get(uri).body(Body::empty())
    }

    fn post(uri: &str, form: &str) -> Result<Request<Body>, axum::http::Error> {
        Request::post(uri)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form.to_owned()))
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_saved_page_reads_back(pool: PgPool) -> TestResult {
        let (status, location, _) = send(
            &pool,
            post(
                "/wiki/Serotonin_transporter",
                "body=One+%3Cb%3E.%0D%0A%0D%0ATwo.",
            )?,
        )
        .await?;
        assert_eq!(
            (status, location.as_str()),
            (StatusCode::SEE_OTHER, "/wiki/Serotonin_transporter")
        );
        let (status, _, body) = send(&pool, get("/wiki/Serotonin_transporter")?).await?;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<h1>Serotonin transporter</h1>"), "{body}");
        assert!(
            body.contains("<p>One &lt;b&gt;.</p>\n<p>Two.</p>"),
            "{body}"
        );
        assert!(body.contains("Saved on 2"), "{body}");
        assert!(body.contains("CC BY-SA 4.0"), "{body}");
        assert!(!body.contains("class=\"contents\""), "{body}");
        assert!(!body.contains("<aside"), "{body}");
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_long_page_has_contents_and_notes(pool: PgPool) -> TestResult {
        let text =
            "%23+One%0A%0AA%5B%5En%5D.%0A%0A%23%23+Two%0A%0A%23%23+Three%0A%0A%5B%5En%5D%3A+Note.";
        send(&pool, post("/wiki/Long", &format!("body={text}"))?).await?;
        let (_, _, body) = send(&pool, get("/wiki/Long")?).await?;
        assert!(
            body.contains("<nav class=\"contents\" aria-label=\"Contents\">"),
            "{body}"
        );
        assert!(
            body.contains("<li class=\"level-2\"><a href=\"#Three\">Three</a></li>"),
            "{body}"
        );
        assert!(body.contains("<h2 id=\"Two\">Two</h2>"), "{body}");
        assert!(body.contains("<aside aria-label=\"Notes\">"), "{body}");
        assert!(body.contains("<li id=\"note-1\">"), "{body}");
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_saved_page_is_found_within_five_seconds(pool: PgPool) -> TestResult {
        let store = Store::from_pool(pool.clone());
        store
            .save(
                &wiki_store::Title::parse("Old page")?,
                "An *old* page.",
                "",
                &[],
            )
            .await?;
        let search = super::index_all(&store).await?;
        let app = app(store, search.clone());
        let started = std::time::Instant::now();
        let response = app
            .clone()
            .oneshot(post(
                "/wiki/New_page",
                "body=The+serotonin+%5B%5Btransporter%5D%5D.",
            )?)
            .await?;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        loop {
            let found = search.index().search("serotonin", 10)?;
            if !found.is_empty() {
                break;
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(5),
                "not found"
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let page = |uri: &str| {
            let app = app.clone();
            let request = get(uri);
            async move {
                let response = app.oneshot(request?).await?;
                let status = response.status();
                let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
                Ok::<_, Box<dyn std::error::Error>>((status, String::from_utf8(bytes.to_vec())?))
            }
        };
        let (status, body) = page("/search?q=serotonin").await?;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains("<a href=\"/wiki/New_page\">New page</a>"),
            "{body}"
        );
        assert!(body.contains("The <b>serotonin</b> transporter"), "{body}");
        let (_, body) = page("/search?q=old").await?;
        assert!(body.contains("An <b>old</b> page"), "{body}");
        let (_, body) = page("/search?q=nothing+here").await?;
        assert!(body.contains("No page has these words."), "{body}");
        let (_, body) = page("/search").await?;
        assert!(!body.contains("No page has"), "{body}");
        let (_, body) = page("/api/titles?prefix=new").await?;
        assert_eq!(body, "[\"New page\"]");
        let (_, body) = page("/api/titles?prefix=+").await?;
        assert_eq!(body, "[]");
        let (status, body) = page("/wiki/Serotonin").await?;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(
            body.contains("<a href=\"/wiki/New_page\">New page</a>"),
            "{body}"
        );
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_page_lists_the_pages_that_link_to_it(pool: PgPool) -> TestResult {
        send(
            &pool,
            post("/wiki/From_here", "body=See+%5B%5BTarget+page%5D%5D.")?,
        )
        .await?;
        let (status, _, body) = send(&pool, get("/wiki/Target_page/links")?).await?;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains("<li><a href=\"/wiki/From_here\">From here</a></li>"),
            "{body}"
        );
        send(&pool, post("/wiki/From_here", "body=No+links.")?).await?;
        let (_, _, body) = send(&pool, get("/wiki/Target_page/links")?).await?;
        assert!(body.contains("No page links to this page."), "{body}");
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn the_history_lists_revisions_and_shows_a_diff(pool: PgPool) -> TestResult {
        send(
            &pool,
            post("/wiki/Page", "body=The+short+allele.&summary=First")?,
        )
        .await?;
        send(
            &pool,
            post("/wiki/Page", "body=The+long+allele.&summary=Second+%3Cb%3E")?,
        )
        .await?;
        let (status, _, body) = send(&pool, get("/wiki/Page/history")?).await?;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("<svg class=\"chart\""), "{body}");
        assert!(body.contains("<td>Second &#60;b&#62;</td>"), "{body}");
        assert!(body.contains("<td class=\"grew\">+17</td>"), "{body}");
        assert!(body.contains("<td class=\"shrank\">-1</td>"), "{body}");
        let link = body
            .split("href=\"")
            .find(|s| s.starts_with("/wiki/Page/diff?"))
            .and_then(|s| s.split('"').next())
            .map_or_else(String::new, |s| s.replace("&amp;", "&"));
        let (status, _, diff) = send(&pool, get(&link)?).await?;
        assert_eq!(status, StatusCode::OK, "{link}");
        assert!(
            diff.contains("The <del>short</del><ins>long</ins> allele."),
            "{diff}"
        );
        let (status, _, _) = send(&pool, get("/wiki/Page/diff?old=x&new=y")?).await?;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, body) = send(&pool, get("/wiki/Nothing/history")?).await?;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("This page has no revisions"), "{body}");
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn the_stylesheet_has_a_versioned_name(pool: PgPool) -> TestResult {
        let (_, _, page) = send(&pool, get("/wiki/Any")?).await?;
        assert!(page.contains(&format!(
            "<link rel=\"stylesheet\" href=\"{}\">",
            super::stylesheet()
        )));
        let response = app(Store::from_pool(pool.clone()), search())
            .oneshot(get(super::stylesheet())?)
            .await?;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=31536000, immutable")
        );
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
        assert_eq!(bytes, super::CSS.as_bytes());
        for wrong in ["/static/site.css", "/static/site-0000000000000000.css"] {
            let (status, _, _) = send(&pool, get(wrong)?).await?;
            assert_eq!(status, StatusCode::NOT_FOUND, "{wrong}");
        }
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn the_fonts_are_served_from_the_wiki(pool: PgPool) -> TestResult {
        let (name, bytes) = super::fonts::FILES[0];
        let address = format!("/static/fonts/{}/{name}", super::fonts::VERSION);
        assert!(super::CSS.contains(&format!("url({address})")));
        let response = app(Store::from_pool(pool.clone()), search())
            .oneshot(get(&address)?)
            .await?;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("font/woff2")
        );
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
        assert_eq!(body, bytes);
        for wrong in [
            format!("/static/fonts/0.0.0/{name}"),
            format!("/static/fonts/{}/none.woff2", super::fonts::VERSION),
        ] {
            let (status, _, _) = send(&pool, get(&wrong)?).await?;
            assert_eq!(status, StatusCode::NOT_FOUND, "{wrong}");
        }
        Ok(())
    }

    #[test]
    fn fnv1a_matches_its_reference_values() {
        assert_eq!(super::fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(super::fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(super::fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_missing_page_offers_to_create_it(pool: PgPool) -> TestResult {
        let (status, _, body) = send(&pool, get("/wiki/No_such_page")?).await?;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("href=\"/wiki/No_such_page/edit\""), "{body}");
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn the_edit_form_holds_the_text(pool: PgPool) -> TestResult {
        send(&pool, post("/wiki/Page", "body=%3Cold%3E")?).await?;
        let (status, _, body) = send(&pool, get("/wiki/Page/edit")?).await?;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains("<textarea id=\"body\" name=\"body\">&#60;old&#62;</textarea>"),
            "{body}"
        );
        let (status, _, body) = send(&pool, get("/wiki/New_page/edit")?).await?;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("name=\"body\"></textarea>"), "{body}");
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_title_with_spaces_redirects(pool: PgPool) -> TestResult {
        let (status, location, _) = send(&pool, get("/wiki/Two%20words")?).await?;
        assert_eq!(
            (status, location.as_str()),
            (StatusCode::PERMANENT_REDIRECT, "/wiki/Two_words")
        );
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn a_bad_title_is_refused(pool: PgPool) -> TestResult {
        for request in [
            get("/wiki/a%23b")?,
            get("/wiki/a%23b/edit")?,
            post("/wiki/a%23b", "body=x")?,
        ] {
            let (status, _, body) = send(&pool, request).await?;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert!(body.contains("This title cannot be used"), "{body}");
        }
        Ok(())
    }

    #[sqlx::test(migrations = "../store/migrations")]
    async fn root_and_health(pool: PgPool) -> TestResult {
        let (status, location, _) = send(&pool, get("/")?).await?;
        assert_eq!(
            (status, location.as_str()),
            (StatusCode::SEE_OTHER, "/wiki/Main_page")
        );
        let (status, _, body) = send(&pool, get("/health")?).await?;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "ok"));
        Ok(())
    }

    #[sqlx::test(migrations = false)]
    async fn a_store_failure_shows_an_error_page(pool: PgPool) -> TestResult {
        for request in [
            get("/wiki/Page")?,
            get("/wiki/Page/edit")?,
            post("/wiki/Page", "body=x")?,
        ] {
            let (status, _, body) = send(&pool, request).await?;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            assert!(body.contains("Try again later"), "{body}");
        }
        Ok(())
    }

    #[test]
    fn config_reads_its_settings() -> Result<(), ServerError> {
        let vars = |name: &str| match name {
            "WIKI_ADDR" => Some("127.0.0.1:9000".to_owned()),
            "DATABASE_URL" => Some("postgres://x".to_owned()),
            _ => None,
        };
        let config = Config::from_vars(vars)?;
        assert_eq!(config.addr.port(), 9000);
        let default =
            Config::from_vars(|n| (n == "DATABASE_URL").then(|| "postgres://x".to_owned()))?;
        assert_eq!(default.addr.port(), 8080);
        Ok(())
    }

    #[test]
    fn config_refuses_bad_settings() {
        assert!(Config::from_vars(|_| None).is_err());
        let bad_addr = |name: &str| {
            Some(if name == "WIKI_ADDR" {
                "nowhere".to_owned()
            } else {
                "postgres://x".to_owned()
            })
        };
        let err = Config::from_vars(bad_addr)
            .err()
            .map_or_else(String::new, |e| e.to_string());
        assert!(err.starts_with("setting WIKI_ADDR"), "{err}");
    }
}
