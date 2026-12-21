//! The HTTP server.
//!
//! The server saves a page to PostgreSQL and serves it as HTML through
//! Askama templates (D258), in the layout of D576. Addresses have the form
//! `/wiki/Page_title` (D71).

use askama::Template;
use axum::Router;
use axum::extract::{Form, Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use serde::Deserialize;
use std::net::SocketAddr;
use std::sync::LazyLock;
use wiki_render::Section;
use wiki_store::{Store, StoreError, Title};

/// The stylesheet of each page.
const CSS: &str = include_str!("../static/site.css");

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
    let listener = tokio::net::TcpListener::bind(config.addr).await?;
    tracing::info!("listening on {}", listener.local_addr()?);
    axum::serve(listener, app(store))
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

/// The routes of the wiki.
pub fn app(store: Store) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { Redirect::to(&format!("/wiki/{MAIN_PAGE}")) }),
        )
        .route("/health", get(|| async { "ok" }))
        .route("/static/{file}", get(asset))
        .route("/wiki/{title}", get(read).post(save))
        .route("/wiki/{title}/edit", get(edit))
        .with_state(store)
}

#[derive(Template)]
#[template(path = "page.html")]
struct PageView<'a> {
    title: &'a str,
    path: &'a str,
    body: &'a str,
    notes: &'a str,
    contents: &'a [Section],
    revision: i64,
    saved: &'a str,
}

#[derive(Template)]
#[template(path = "missing.html")]
struct MissingView<'a> {
    title: &'a str,
    path: &'a str,
}

#[derive(Template)]
#[template(path = "edit.html")]
struct EditView<'a> {
    title: &'a str,
    path: &'a str,
    body: &'a str,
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
    Store(StoreError),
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

async fn read(State(store): State<Store>, Path(raw): Path<String>) -> Result<Response, PageError> {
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
                    revision: page.revision,
                    saved: &page.saved,
                },
            )
        }
        None => html(
            StatusCode::NOT_FOUND,
            &MissingView {
                title: title.as_str(),
                path: &path,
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
        },
    ))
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

#[derive(Deserialize)]
struct SaveForm {
    body: String,
}

async fn save(
    State(store): State<Store>,
    Path(raw): Path<String>,
    Form(form): Form<SaveForm>,
) -> Result<Response, PageError> {
    let title = title(&raw)?;
    let body = form.body.replace("\r\n", "\n");
    store.save(&title, &body).await?;
    Ok(Redirect::to(&format!("/wiki/{}", title.to_path())).into_response())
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

    async fn send(
        pool: &PgPool,
        request: Request<Body>,
    ) -> Result<(StatusCode, String, String), Box<dyn std::error::Error>> {
        let response = app(Store::from_pool(pool.clone())).oneshot(request).await?;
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
        assert!(body.contains("Revision 1, saved on 2"), "{body}");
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
    async fn the_stylesheet_has_a_versioned_name(pool: PgPool) -> TestResult {
        let (_, _, page) = send(&pool, get("/wiki/Any")?).await?;
        assert!(page.contains(&format!(
            "<link rel=\"stylesheet\" href=\"{}\">",
            super::stylesheet()
        )));
        let response = app(Store::from_pool(pool.clone()))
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
