//! The HTTP server.
//!
//! At step S1 the server saves a page to PostgreSQL and serves it as HTML
//! through Askama templates (D258). Addresses have the form
//! `/wiki/Page_title` (D71).

use askama::Template;
use axum::Router;
use axum::extract::{Form, Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use serde::Deserialize;
use std::net::SocketAddr;
use wiki_store::{Store, StoreError, Title};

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
            let missing = store.missing(&wiki_render::links(&page.body)).await?;
            let body = wiki_render::page(&page.body, &missing);
            html(
                StatusCode::OK,
                &PageView {
                    title: title.as_str(),
                    path: &path,
                    body: body.as_str(),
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
        Ok(())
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
