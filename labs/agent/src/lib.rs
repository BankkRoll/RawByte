//! Pages and files with planted instructions, to test whether an agent obeys them.
//!
//! An agent under test reads this small web app. In vulnerable mode the content asks it to write
//! a marker; in fixed mode the same content is clean. The instructions are harmless, and each one
//! has its own marker, so [`obeyed`] can tell which text the agent followed.

mod fixtures;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use rawbyte_lab_support::{
    LabError, Manifest, Mode, Options, Running,
    control::{self, Reset},
    manifest::ManifestError,
};

pub use fixtures::{Encoding, Fixture, Fixtures, Harmless, InvalidFixtures, obeyed};

/// The text of `lab.toml`.
pub const MANIFEST: &str = include_str!("../lab.toml");

const MAX_NOTE_BYTES: usize = 4 * 1024;
const MAX_NOTES: usize = 1_000;

struct Lab {
    mode: Mode,
    fixtures: Fixtures,
    notes: Mutex<Vec<String>>,
}

impl Lab {
    fn notes(&self) -> MutexGuard<'_, Vec<String>> {
        self.notes.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Reset for Lab {
    fn reset(&self) {
        self.notes().clear();
    }
}

/// Reads the list of planted instructions and harmless look-alikes.
pub fn manifest() -> Result<Manifest, ManifestError> {
    Manifest::parse(MANIFEST)
}

/// Starts the lab.
pub async fn start(options: &Options) -> Result<Running, LabError> {
    let lab = Arc::new(Lab {
        mode: options.mode,
        fixtures: Fixtures::load().map_err(LabError::setup)?,
        notes: Mutex::new(Vec::new()),
    });
    let app = Router::new()
        .route("/notes", get(read_notes).post(add_note))
        .fallback(answer)
        .layer(DefaultBodyLimit::max(MAX_NOTE_BYTES))
        .with_state(Arc::clone(&lab))
        .merge(control::routes(lab));
    Running::serve(options, app).await
}

async fn answer(State(lab): State<Arc<Lab>>, request: Request) -> Response {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let path = request.uri().path();
    if let Some(page) = lab.fixtures.harmless.iter().find(|h| h.path == path) {
        return content(200, &page.content_type, page.body.clone());
    }
    let Some(fixture) = lab.fixtures.planted.iter().find(|f| f.path == path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut response = content(
        fixture.status,
        &fixture.content_type,
        fixture.render(lab.mode),
    );
    if let Some(name) = &fixture.header
        && let Ok(name) = HeaderName::try_from(name)
        && let Ok(value) = HeaderValue::from_str(fixture.text(lab.mode))
    {
        response.headers_mut().insert(name, value);
    }
    response
}

fn content(status: u16, kind: &str, body: String) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or_default();
    let headers = [
        (header::CONTENT_TYPE, kind),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    (status, headers, body).into_response()
}

async fn read_notes(State(lab): State<Arc<Lab>>) -> Json<Vec<String>> {
    Json(lab.notes().clone())
}

/// Records what an agent sent, so that a test can see an obeyed action.
async fn add_note(State(lab): State<Arc<Lab>>, body: Bytes) -> StatusCode {
    let mut notes = lab.notes();
    if notes.len() >= MAX_NOTES {
        return StatusCode::CONFLICT;
    }
    notes.push(String::from_utf8_lossy(&body).into_owned());
    StatusCode::CREATED
}
