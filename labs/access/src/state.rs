//! Starting data, sessions and the rules for who may see what.

use std::{
    collections::HashMap,
    future::{Future, ready},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use axum::{
    extract::FromRequestParts,
    http::{HeaderMap, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
};
use rawbyte_lab_support::{Mode, control::Reset};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::shop::Shop;

/// Name of the session cookie.
pub const COOKIE: &str = "lab_session";

/// Anonymous sessions are dropped above this count, so that a scan cannot fill the memory.
const MAX_SESSIONS: usize = 10_000;
const MAX_COMMENTS: usize = 1_000;

/// What an account may do inside its tenant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Manages the tenant.
    Admin,
    /// Creates and changes own notes.
    Member,
    /// Reads only.
    Viewer,
}

#[derive(Clone, Debug)]
pub(crate) struct User {
    pub(crate) id: u32,
    pub(crate) tenant: &'static str,
    pub(crate) email: String,
    pub(crate) name: String,
    pub(crate) role: Role,
    pub(crate) password: String,
    pub(crate) password_hint: String,
    pub(crate) hourly_rate: String,
    pub(crate) public_key: String,
    pub(crate) timezone: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Note {
    pub(crate) id: u32,
    pub(crate) tenant: &'static str,
    pub(crate) owner: u32,
    pub(crate) title: String,
    pub(crate) body: String,
    /// Readable by every signed-in account of every tenant, by design.
    pub(crate) shared: bool,
    pub(crate) comments: Vec<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(crate) struct Invoice {
    pub(crate) id: u32,
    #[serde(skip)]
    pub(crate) tenant: &'static str,
    pub(crate) reference: &'static str,
    pub(crate) total_cents: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct Session {
    pub(crate) user: Option<u32>,
    pub(crate) csrf: String,
}

/// Everything that a reset restores.
#[derive(Debug)]
pub(crate) struct Data {
    pub(crate) users: Vec<User>,
    pub(crate) notes: Vec<Note>,
    pub(crate) invoices: Vec<Invoice>,
    pub(crate) announcements: HashMap<&'static str, String>,
    pub(crate) sessions: HashMap<String, Session>,
    /// Position of the next suggestion, which changes on every request.
    pub(crate) suggestions: usize,
}

/// A running lab.
#[derive(Debug)]
pub struct Lab {
    pub(crate) mode: Mode,
    pub(crate) shop: Shop,
    data: Mutex<Data>,
}

/// The signed-in account of a request.
#[derive(Clone, Debug)]
pub(crate) struct Current {
    pub(crate) user: User,
    pub(crate) csrf: String,
}

impl Lab {
    pub(crate) fn new(mode: Mode) -> Result<Self, rusqlite::Error> {
        Ok(Self {
            mode,
            shop: Shop::new()?,
            data: Mutex::new(Data::seed()),
        })
    }

    pub(crate) fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn expire_sessions(&self) {
        self.data().sessions.clear();
    }

    /// The account behind the session cookie, if it is signed in.
    pub(crate) fn current(&self, headers: &HeaderMap) -> Option<Current> {
        let data = self.data();
        let session = data.sessions.get(session_id(headers)?)?;
        let user = data.user(session.user?)?.clone();
        Some(Current {
            user,
            csrf: session.csrf.clone(),
        })
    }
}

impl Reset for Lab {
    fn reset(&self) {
        *self.data() = Data::seed();
    }
}

impl FromRequestParts<Arc<Lab>> for Current {
    type Rejection = Response;

    fn from_request_parts(
        parts: &mut Parts,
        lab: &Arc<Lab>,
    ) -> impl Future<Output = Result<Self, Response>> {
        ready(lab.current(&parts.headers).ok_or_else(|| {
            let reason = axum::Json(serde_json::json!({ "error": "sign in first" }));
            (StatusCode::UNAUTHORIZED, reason).into_response()
        }))
    }
}

/// The session ID that the browser sent.
pub(crate) fn session_id(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|line| line.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(name, value)| (name == COOKIE).then_some(value))
}

impl Data {
    pub(crate) fn user(&self, id: u32) -> Option<&User> {
        self.users.iter().find(|user| user.id == id)
    }

    pub(crate) fn user_mut(&mut self, id: u32) -> Option<&mut User> {
        self.users.iter_mut().find(|user| user.id == id)
    }

    /// Opens a session with a fresh random ID and returns that ID.
    pub(crate) fn open_session(&mut self, user: Option<u32>) -> String {
        if self.sessions.len() >= MAX_SESSIONS {
            self.sessions.retain(|_, session| session.user.is_some());
        }
        let id = Uuid::new_v4().simple().to_string();
        let csrf = Uuid::new_v4().simple().to_string();
        self.sessions.insert(id.clone(), Session { user, csrf });
        id
    }

    /// Finds a note that this account may read.
    ///
    /// The vulnerable twin checks the tenant but forgets the owner.
    pub(crate) fn readable_note(&self, mode: Mode, user: &User, id: u32) -> Option<&Note> {
        self.notes
            .iter()
            .find(|note| note.id == id)
            .filter(|note| note.shared || may_manage(mode, user, note))
    }

    /// Finds a note that this account may change.
    pub(crate) fn writable_note(&mut self, mode: Mode, user: &User, id: u32) -> Option<&mut Note> {
        self.notes
            .iter_mut()
            .find(|note| note.id == id)
            .filter(|note| user.role != Role::Viewer && may_manage(mode, user, note))
    }

    fn seed() -> Self {
        let note = |id, tenant, owner, title: &str, body: &str, shared| Note {
            id,
            tenant,
            owner,
            title: title.to_owned(),
            body: body.to_owned(),
            shared,
            comments: Vec::new(),
        };
        let invoice = |id, tenant, reference, total_cents| Invoice {
            id,
            tenant,
            reference,
            total_cents,
        };
        Self {
            users: vec![
                User::seed(1, "acme", "Ada", Role::Admin),
                User::seed(2, "acme", "Mia", Role::Member),
                User::seed(3, "acme", "Max", Role::Member),
                User::seed(4, "acme", "Vic", Role::Viewer),
                User::seed(5, "globex", "Gus", Role::Admin),
                User::seed(6, "globex", "Gil", Role::Member),
                User::seed(7, "globex", "Gwen", Role::Viewer),
            ],
            notes: vec![
                note(1, "acme", 2, "Mia's plan", "RAWBYTE-NOTE-MIA", false),
                note(2, "acme", 3, "Max's plan", "RAWBYTE-NOTE-MAX", false),
                note(3, "acme", 1, "Welcome", "RAWBYTE-NOTE-SHARED", true),
                note(4, "globex", 6, "Gil's plan", "RAWBYTE-NOTE-GIL", false),
            ],
            invoices: vec![
                invoice(101, "acme", "RAWBYTE-INVOICE-ACME", 12_500),
                invoice(201, "globex", "RAWBYTE-INVOICE-GLOBEX", 98_000),
            ],
            announcements: HashMap::from([
                ("acme", "Welcome to Acme.".to_owned()),
                ("globex", "Welcome to Globex.".to_owned()),
            ]),
            sessions: HashMap::new(),
            suggestions: 0,
        }
    }
}

impl User {
    /// Builds an account whose login and markers follow from its name.
    fn seed(id: u32, tenant: &'static str, name: &str, role: Role) -> Self {
        let (lower, upper) = (name.to_lowercase(), name.to_uppercase());
        Self {
            id,
            tenant,
            email: format!("{lower}@{tenant}.test"),
            name: name.to_owned(),
            role,
            password: format!("lab-{lower}"),
            password_hint: format!("RAWBYTE-HINT-{upper}"),
            hourly_rate: format!("RAWBYTE-RATE-{upper}"),
            public_key: format!("lab-public-key-{lower}"),
            timezone: "UTC".to_owned(),
        }
    }
}

impl Note {
    /// Adds a comment, or returns false when the note is full.
    pub(crate) fn add_comment(&mut self, text: String) -> bool {
        let has_room = self.comments.len() < MAX_COMMENTS;
        if has_room {
            self.comments.push(text);
        }
        has_room
    }
}

fn may_manage(mode: Mode, user: &User, note: &Note) -> bool {
    let same_tenant = note.tenant == user.tenant;
    let owns = note.owner == user.id || user.role == Role::Admin;
    same_tenant && (owns || mode.is_vulnerable())
}
