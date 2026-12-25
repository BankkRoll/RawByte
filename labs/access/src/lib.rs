//! A deliberately vulnerable multi-tenant web app and its fixed twin.
//!
//! WARNING: this app is insecure on purpose. It exists so that Rawbyte's own tests can prove that
//! a check finds a planted weakness and stays silent once it is repaired. It holds invented data,
//! never opens an outgoing connection, never runs a command and never reads a real file.
//!
//! Every weakness is one `if mode.is_vulnerable()` next to the correct code, and `lab.toml` lists
//! each one with its location and the proof it needs.
//!
//! - [`state`]: starting data, sessions and who may see what
//! - `api`: JSON endpoints
//! - `pages`: HTML pages and forms
//! - `shop`: product and order search on an in-memory SQLite database
//! - `files`: a pretend file system that exists only in memory

mod api;
mod files;
mod pages;
mod shop;
pub mod state;

use std::sync::Arc;

use axum::{
    Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
};
use rawbyte_lab_support::{
    LabError, Manifest, Mode, Options, Running, control, manifest::ManifestError,
};

use crate::state::Lab;

/// The text of `lab.toml`.
pub const MANIFEST: &str = include_str!("../lab.toml");

const MAX_BODY_BYTES: usize = 64 * 1024;

/// Reads the list of planted weaknesses and false positives.
pub fn manifest() -> Result<Manifest, ManifestError> {
    Manifest::parse(MANIFEST)
}

/// Starts the lab.
pub async fn start(options: &Options) -> Result<Running, LabError> {
    let lab = Arc::new(Lab::new(options.mode).map_err(LabError::setup)?);
    Running::serve(options, app(lab)).await
}

fn app(lab: Arc<Lab>) -> Router {
    let expire = Router::new()
        .route("/__lab/expire-sessions", post(expire_sessions))
        .with_state(Arc::clone(&lab));
    Router::new()
        .merge(pages::routes())
        .merge(api::routes())
        .merge(shop::routes())
        .merge(files::routes())
        .layer(middleware::from_fn_with_state(Arc::clone(&lab), protect))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(Arc::clone(&lab))
        .merge(control::require_header(expire))
        .merge(control::routes(lab))
}

async fn expire_sessions(State(lab): State<Arc<Lab>>) -> StatusCode {
    lab.expire_sessions();
    StatusCode::NO_CONTENT
}

/// Adds response headers and refuses changes that another site started. The vulnerable twin forgets
/// one form, so that exactly one place is open to such changes.
async fn protect(State(lab): State<Arc<Lab>>, request: Request, next: Next) -> Response {
    let changes = !matches!(*request.method(), Method::GET | Method::HEAD);
    let forgotten = lab.mode.is_vulnerable() && request.uri().path() == "/settings/email";
    if changes && !forgotten && is_cross_origin(request.headers()) {
        return (
            StatusCode::FORBIDDEN,
            "This request came from another site.\n",
        )
            .into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    let mut set = |name, value| {
        headers.insert(name, HeaderValue::from_static(value));
    };
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::REFERRER_POLICY, "no-referrer");
    set(header::CACHE_CONTROL, "no-store");
    if lab.mode == Mode::Fixed {
        set(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'",
        );
        set(header::X_FRAME_OPTIONS, "DENY");
    }
    response
}

/// Whether a browser says that the request started on another origin. Clients that are not
/// browsers send no `Origin` and carry no cookies of a victim.
fn is_cross_origin(headers: &HeaderMap) -> bool {
    let text = |name| {
        headers
            .get(name)
            .map(|value: &HeaderValue| value.to_str().unwrap_or("invalid"))
    };
    let host = text(header::HOST).unwrap_or_default();
    text(header::ORIGIN).is_some_and(|origin| origin != format!("http://{host}"))
}
