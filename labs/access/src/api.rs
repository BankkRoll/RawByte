//! JSON endpoints.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, patch, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::state::{Current, Lab, Note, Role, User};

type Shared = State<Arc<Lab>>;

const MAX_TEXT_BYTES: usize = 2_000;

pub(crate) fn routes() -> Router<Arc<Lab>> {
    Router::new()
        .route("/api/me", get(read_me).patch(update_me))
        .route("/api/me/preferences", patch(update_preferences))
        .route("/api/notes", get(list_notes))
        .route("/api/notes/{id}", get(read_note).patch(update_note))
        .route("/api/notes/{id}/comments", post(add_comment))
        .route("/api/tenants/{tenant}/invoices", get(list_invoices))
        .route("/api/tenants/{tenant}/invoices/{id}", get(read_invoice))
        .route("/api/team", get(list_team))
        .route("/api/keys", get(list_keys))
        .route("/api/users/{id}", get(read_user))
        .route("/api/announcement", get(read_announcement))
        .route("/api/admin/announcement", put(write_announcement))
        .route("/api/admin/audit", get(read_audit))
        .route("/api/regions", get(regions))
        .route("/api/feed", get(feed))
        .route("/api/status", get(status))
}

fn failure(status: StatusCode, reason: &str) -> Response {
    (status, Json(json!({ "error": reason }))).into_response()
}

fn not_found() -> Response {
    failure(StatusCode::NOT_FOUND, "not found")
}

fn check_text(text: &str) -> Result<(), Response> {
    if text.is_empty() || text.len() > MAX_TEXT_BYTES {
        Err(failure(
            StatusCode::BAD_REQUEST,
            "text must have 1 to 2000 bytes",
        ))
    } else {
        Ok(())
    }
}

fn profile(user: &User) -> Value {
    json!({
        "id": user.id,
        "name": user.name,
        "email": user.email,
        "role": user.role,
        "tenant": user.tenant,
        "timezone": user.timezone,
    })
}

async fn read_me(State(lab): Shared, headers: HeaderMap, current: Current) -> Response {
    let mut response = Json(profile(&current.user)).into_response();
    if lab.mode.is_vulnerable()
        && let Some(origin) = headers.get(header::ORIGIN)
    {
        let headers = response.headers_mut();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
            HeaderValue::from_static("true"),
        );
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    response
}

#[derive(Deserialize)]
struct ProfileUpdate {
    name: Option<String>,
    role: Option<Role>,
}

/// The vulnerable twin copies every field of the body into the account, including the role.
async fn update_me(
    State(lab): Shared,
    current: Current,
    Json(update): Json<ProfileUpdate>,
) -> Result<Json<Value>, Response> {
    if let Some(name) = &update.name {
        check_text(name)?;
    }
    let mut data = lab.data();
    let user = data.user_mut(current.user.id).ok_or_else(not_found)?;
    if let Some(name) = update.name {
        user.name = name;
    }
    if lab.mode.is_vulnerable()
        && let Some(role) = update.role
    {
        user.role = role;
    }
    Ok(Json(profile(user)))
}

/// Repeats the whole body, but no field in it changes anything about the account.
async fn update_preferences(_: Current, Json(received): Json<Value>) -> Json<Value> {
    Json(json!({ "saved": true, "received": received }))
}

fn note_view(note: &Note) -> Value {
    json!({
        "id": note.id,
        "owner": note.owner,
        "title": note.title,
        "body": note.body,
        "shared": note.shared,
    })
}

async fn list_notes(State(lab): Shared, current: Current) -> Json<Value> {
    let data = lab.data();
    let own = |note: &&Note| note.shared || note.owner == current.user.id;
    Json(data.notes.iter().filter(own).map(note_view).collect())
}

async fn read_note(
    State(lab): Shared,
    current: Current,
    Path(id): Path<u32>,
) -> Result<Json<Value>, Response> {
    let data = lab.data();
    let note = data.readable_note(lab.mode, &current.user, id);
    note.map(|note| Json(note_view(note))).ok_or_else(not_found)
}

#[derive(Deserialize)]
struct NoteUpdate {
    title: String,
}

async fn update_note(
    State(lab): Shared,
    current: Current,
    Path(id): Path<u32>,
    Json(update): Json<NoteUpdate>,
) -> Result<Json<Value>, Response> {
    check_text(&update.title)?;
    let mut data = lab.data();
    let note = data
        .writable_note(lab.mode, &current.user, id)
        .ok_or_else(not_found)?;
    note.title = update.title;
    Ok(Json(note_view(note)))
}

#[derive(Deserialize)]
struct NewComment {
    text: String,
}

/// Everyone who can read a note may comment on it, except viewers.
async fn add_comment(
    State(lab): Shared,
    current: Current,
    Path(id): Path<u32>,
    Json(comment): Json<NewComment>,
) -> Result<StatusCode, Response> {
    check_text(&comment.text)?;
    if current.user.role == Role::Viewer {
        return Err(failure(StatusCode::FORBIDDEN, "viewers cannot comment"));
    }
    let mut data = lab.data();
    if data.readable_note(lab.mode, &current.user, id).is_none() {
        return Err(not_found());
    }
    let note = data.notes.iter_mut().find(|note| note.id == id);
    if note.ok_or_else(not_found)?.add_comment(comment.text) {
        Ok(StatusCode::CREATED)
    } else {
        Err(failure(StatusCode::CONFLICT, "this note is full"))
    }
}

/// Another tenant's name gives an empty list with status 200 in both twins, which is no leak.
async fn list_invoices(
    State(lab): Shared,
    current: Current,
    Path(tenant): Path<String>,
) -> Json<Value> {
    let data = lab.data();
    let visible = data
        .invoices
        .iter()
        .filter(|invoice| invoice.tenant == tenant && invoice.tenant == current.user.tenant);
    Json(visible.map(|invoice| json!(invoice)).collect())
}

/// The vulnerable twin compares the invoice with the tenant in the path, not with the account's.
async fn read_invoice(
    State(lab): Shared,
    current: Current,
    Path((tenant, id)): Path<(String, u32)>,
) -> Result<Json<Value>, Response> {
    if !lab.mode.is_vulnerable() && tenant != current.user.tenant {
        return Err(not_found());
    }
    let data = lab.data();
    data.invoices
        .iter()
        .find(|invoice| invoice.id == id && invoice.tenant == tenant)
        .map(|invoice| Json(json!(invoice)))
        .ok_or_else(not_found)
}

/// The vulnerable twin also sends the password hint, which no page shows.
async fn list_team(State(lab): Shared, current: Current) -> Json<Value> {
    let data = lab.data();
    let team = data
        .users
        .iter()
        .filter(|user| user.tenant == current.user.tenant);
    Json(
        team.map(|user| {
            let mut view = json!({
                "id": user.id,
                "name": user.name,
            });
            if lab.mode.is_vulnerable()
                && let Some(view) = view.as_object_mut()
            {
                view.insert("password_hint".to_owned(), json!(user.password_hint));
            }
            view
        })
        .collect(),
    )
}

/// Public keys look like secrets but are meant to be shared.
async fn list_keys(State(lab): Shared, _: Current) -> Json<Value> {
    let data = lab.data();
    let view = |user: &User| json!({ "name": user.name, "public_key": user.public_key });
    Json(data.users.iter().map(view).collect())
}

/// The hourly rate is for the person and their admin. The vulnerable twin sends it to everyone.
async fn read_user(
    State(lab): Shared,
    current: Current,
    Path(id): Path<u32>,
) -> Result<Json<Value>, Response> {
    let data = lab.data();
    let user = data
        .user(id)
        .filter(|user| user.tenant == current.user.tenant)
        .ok_or_else(not_found)?;
    let mut view = json!({ "id": user.id, "name": user.name, "role": user.role });
    let may_see = current.user.role == Role::Admin || current.user.id == user.id;
    if (may_see || lab.mode.is_vulnerable())
        && let Some(view) = view.as_object_mut()
    {
        view.insert("hourly_rate".to_owned(), json!(user.hourly_rate));
    }
    Ok(Json(view))
}

async fn read_announcement(State(lab): Shared, current: Current) -> Json<Value> {
    let data = lab.data();
    Json(json!({ "text": data.announcements.get(current.user.tenant) }))
}

#[derive(Deserialize)]
struct Announcement {
    text: String,
}

/// The vulnerable twin hides the button from members but never checks the role here.
async fn write_announcement(
    State(lab): Shared,
    current: Current,
    Json(update): Json<Announcement>,
) -> Result<Json<Value>, Response> {
    check_text(&update.text)?;
    if !lab.mode.is_vulnerable() && current.user.role != Role::Admin {
        return Err(failure(StatusCode::FORBIDDEN, "only admins can do this"));
    }
    let view = json!({ "text": update.text });
    let mut data = lab.data();
    data.announcements.insert(current.user.tenant, update.text);
    Ok(Json(view))
}

/// Denies access with status 200, as many real APIs do.
async fn read_audit(current: Current) -> Json<Value> {
    if current.user.role == Role::Admin {
        Json(json!({ "ok": true, "entries": ["RAWBYTE-AUDIT-ENTRY"] }))
    } else {
        Json(json!({ "ok": true, "message": "Access denied. Only admins can read the audit log." }))
    }
}

/// Reference data that is the same for every tenant.
async fn regions(_: Current) -> Json<Value> {
    Json(json!([
        { "code": "eu", "name": "Europe" },
        { "code": "us", "name": "United States" },
    ]))
}

/// The same items every time, next to a token that is never the same twice.
async fn feed(_: Current) -> Json<Value> {
    Json(json!({
        "request_token": Uuid::new_v4().simple().to_string(),
        "items": ["Release notes", "Office hours"],
    }))
}

/// Public by design, so any origin may read it.
async fn status() -> Response {
    let headers = [(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")];
    (headers, Json(json!({ "status": "operational" }))).into_response()
}
