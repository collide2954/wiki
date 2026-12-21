//! Serves the editor bundle (D6): the script and the Loro module, each also
//! compressed with gzip. The address holds a hash of the bundle, so a
//! browser can keep the files for a year.

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::sync::LazyLock;

/// The files of the editor bundle.
pub struct Bundle {
    pub js: &'static [u8],
    pub js_gz: &'static [u8],
    pub wasm: &'static [u8],
    pub wasm_gz: &'static [u8],
    /// The script of titles as you type (D709).
    pub titles: &'static [u8],
    pub titles_gz: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/bundle.rs"));

/// The addresses of the script and the Loro module of a bundle.
pub struct Addresses {
    pub script: String,
    pub wasm: String,
    pub titles: String,
}

fn addresses(bundle: &Bundle) -> Addresses {
    let version = crate::fnv1a(&[bundle.js, bundle.wasm, bundle.titles].concat());
    Addresses {
        script: format!("/static/editor/{version:016x}/editor.js"),
        wasm: format!("/static/editor/{version:016x}/loro.wasm"),
        titles: format!("/static/editor/{version:016x}/titles.js"),
    }
}

static ADDRESSES: LazyLock<Option<Addresses>> = LazyLock::new(|| BUNDLE.as_ref().map(addresses));

/// The addresses of the built bundle, or none if there is no bundle.
pub fn built() -> Option<&'static Addresses> {
    ADDRESSES.as_ref()
}

/// The address of the script of titles as you type, for every page.
pub fn titles_script() -> Option<&'static str> {
    built().map(|a| a.titles.as_str())
}

/// The answer to `GET {path}` for a bundle, with the request headers.
pub fn serve(bundle: Option<&Bundle>, path: &str, headers: &HeaderMap) -> Response {
    let Some(bundle) = bundle else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let at = addresses(bundle);
    let (kind, plain, gz) = if path == at.script {
        ("text/javascript; charset=utf-8", bundle.js, bundle.js_gz)
    } else if path == at.wasm {
        ("application/wasm", bundle.wasm, bundle.wasm_gz)
    } else if path == at.titles {
        (
            "text/javascript; charset=utf-8",
            bundle.titles,
            bundle.titles_gz,
        )
    } else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let gzip = headers
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|e| {
            e.split(';')
                .next()
                .is_some_and(|name| name.trim() == "gzip")
        });
    let common = [
        (header::CONTENT_TYPE, kind),
        (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        (header::VARY, "Accept-Encoding"),
    ];
    if gzip {
        (common, [(header::CONTENT_ENCODING, "gzip")], gz).into_response()
    } else {
        (common, plain).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::{Bundle, addresses, serve};
    use axum::http::{HeaderMap, HeaderValue, StatusCode, header};

    const TEST: Bundle = Bundle {
        js: b"js",
        js_gz: b"js-gz",
        wasm: b"wasm",
        wasm_gz: b"wasm-gz",
        titles: b"titles",
        titles_gz: b"titles-gz",
    };

    async fn body(r: axum::response::Response) -> Result<Vec<u8>, axum::Error> {
        Ok(axum::body::to_bytes(r.into_body(), 1 << 20).await?.to_vec())
    }

    #[tokio::test]
    async fn the_bundle_is_served_compressed_when_accepted()
    -> Result<(), Box<dyn std::error::Error>> {
        let at = addresses(&TEST);
        assert!(at.script.starts_with("/static/editor/") && at.script.ends_with("/editor.js"));
        let mut gzip = HeaderMap::new();
        gzip.insert(
            header::ACCEPT_ENCODING,
            HeaderValue::from_static("br;q=1, gzip;q=0.8"),
        );
        let r = serve(Some(&TEST), &at.script, &gzip);
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::CONTENT_ENCODING], "gzip");
        assert_eq!(
            r.headers()[header::CONTENT_TYPE],
            "text/javascript; charset=utf-8"
        );
        assert_eq!(body(r).await?, b"js-gz");
        let r = serve(Some(&TEST), &at.wasm, &HeaderMap::new());
        assert_eq!(r.headers()[header::CONTENT_TYPE], "application/wasm");
        assert!(r.headers().get(header::CONTENT_ENCODING).is_none());
        assert_eq!(body(r).await?, b"wasm");
        let r = serve(Some(&TEST), &at.wasm, &gzip);
        assert_eq!(body(r).await?, b"wasm-gz");
        let r = serve(Some(&TEST), &at.titles, &gzip);
        assert_eq!(body(r).await?, b"titles-gz");
        Ok(())
    }

    #[test]
    fn other_addresses_and_no_bundle_are_not_found() {
        let at = addresses(&TEST);
        let none = HeaderMap::new();
        assert_eq!(
            serve(None, &at.script, &none).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            serve(Some(&TEST), "/static/editor/0/editor.js", &none).status(),
            StatusCode::NOT_FOUND
        );
        let mut gzipx = HeaderMap::new();
        gzipx.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("x-gzip"));
        let r = serve(Some(&TEST), &at.script, &gzipx);
        assert!(r.headers().get(header::CONTENT_ENCODING).is_none());
    }
}
