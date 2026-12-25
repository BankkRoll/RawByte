//! HTML pages and forms.

use std::sync::Arc;

use axum::{
    Form, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;

use crate::state::{COOKIE, Current, Lab, session_id};

type Shared = State<Arc<Lab>>;

const MAX_FIELD_BYTES: usize = 200;

pub(crate) fn routes() -> Router<Arc<Lab>> {
    Router::new()
        .route("/", get(home))
        .route("/login", get(login_page).post(login))
        .route("/logout", post(logout))
        .route("/account", get(account))
        .route("/settings", get(settings))
        .route("/settings/email", post(change_email))
        .route("/settings/timezone", post(change_timezone))
        .route("/notes/{id}", get(note_page))
        .route("/search", get(search))
        .route("/help", get(help))
        .route("/go", get(go))
        .route("/leaving", get(leaving))
}

fn page(title: &str, body: &str) -> Html<String> {
    Html(format!(
        "<!doctype html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\">\
         <title>{title}</title></head>\n<body>\n<h1>{title}</h1>\n{body}\n</body>\n</html>\n"
    ))
}

/// Makes text safe inside an element or a quoted attribute.
fn escape(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
        out
    })
}

fn bad_request(reason: &str) -> Response {
    let body = page("Bad request", &format!("<p>{}</p>", escape(reason)));
    (StatusCode::BAD_REQUEST, body).into_response()
}

/// Sends the browser to a path of this lab, optionally with a new cookie.
fn see_other(path: &'static str, cookie: Option<HeaderValue>) -> Response {
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, path)]).into_response();
    if let Some(cookie) = cookie {
        response.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    response
}

/// The vulnerable twin leaves out `SameSite`. No twin can use `Secure`, because labs speak plain
/// HTTP on loopback.
fn session_cookie(lab: &Lab, id: &str) -> Option<HeaderValue> {
    let same_site = if lab.mode.is_vulnerable() {
        ""
    } else {
        "; SameSite=Lax"
    };
    HeaderValue::from_str(&format!("{COOKIE}={id}; Path=/; HttpOnly{same_site}")).ok()
}

async fn home() -> Html<String> {
    page(
        "Access lab",
        "<p>This app is vulnerable on purpose. It holds invented data only.</p>\n\
         <ul>\n\
         <li><a href=\"/login\">Sign in</a></li>\n\
         <li><a href=\"/account\">Account</a></li>\n\
         <li><a href=\"/settings\">Settings</a></li>\n\
         <li><a href=\"/notes/3\">Shared note</a></li>\n\
         <li><a href=\"/search?q=lamp\">Search</a></li>\n\
         <li><a href=\"/help?topic=billing\">Help</a></li>\n\
         <li><a href=\"/files?name=guide.txt\">Guide</a></li>\n\
         <li><a href=\"/go?to=/account\">Continue</a></li>\n\
         </ul>",
    )
}

fn login_form() -> Html<String> {
    page(
        "Sign in",
        "<form method=\"post\" action=\"/login\">\n\
         <label>Email <input name=\"email\" type=\"email\"></label>\n\
         <label>Password <input name=\"password\" type=\"password\"></label>\n\
         <button>Sign in</button>\n</form>",
    )
}

/// Opens an anonymous session, as many frameworks do before login.
async fn login_page(State(lab): Shared, headers: HeaderMap) -> Response {
    let mut data = lab.data();
    let known = session_id(&headers).is_some_and(|id| data.sessions.contains_key(id));
    let mut response = login_form().into_response();
    if !known {
        let id = data.open_session(None);
        if let Some(cookie) = session_cookie(&lab, &id) {
            response.headers_mut().insert(header::SET_COOKIE, cookie);
        }
    }
    response
}

#[derive(Deserialize)]
struct Credentials {
    email: String,
    password: String,
}

/// The vulnerable twin keeps the session ID from before the login.
async fn login(
    State(lab): Shared,
    headers: HeaderMap,
    Form(credentials): Form<Credentials>,
) -> Response {
    let mut data = lab.data();
    let user = data
        .users
        .iter()
        .find(|user| user.email == credentials.email && user.password == credentials.password);
    let Some(user) = user.map(|user| user.id) else {
        let body = page("Sign in", "<p>The email or password is wrong.</p>");
        return (StatusCode::UNAUTHORIZED, body).into_response();
    };
    let old = session_id(&headers);
    if lab.mode.is_vulnerable()
        && let Some(id) = old
        && let Some(session) = data.sessions.get_mut(id)
    {
        session.user = Some(user);
        return see_other("/account", None);
    }
    if let Some(id) = old {
        data.sessions.remove(id);
    }
    let id = data.open_session(Some(user));
    see_other("/account", session_cookie(&lab, &id))
}

/// The vulnerable twin only deletes the cookie, so a copied session ID keeps working.
async fn logout(State(lab): Shared, headers: HeaderMap) -> Response {
    if !lab.mode.is_vulnerable()
        && let Some(id) = session_id(&headers)
    {
        lab.data().sessions.remove(id);
    }
    let gone = HeaderValue::from_static("lab_session=; Path=/; HttpOnly; Max-Age=0");
    see_other("/login", Some(gone))
}

/// Shows the login form with status 200 when nobody is signed in.
async fn account(State(lab): Shared, headers: HeaderMap) -> Html<String> {
    match lab.current(&headers) {
        Some(Current { user, .. }) => page(
            "Account",
            &format!(
                "<p>Signed in as {} ({})</p>",
                escape(&user.name),
                escape(&user.email)
            ),
        ),
        None => login_form(),
    }
}

/// The vulnerable twin forgets the token in the email form. The timezone form always has one.
async fn settings(State(lab): Shared, current: Current) -> Html<String> {
    let token = format!(
        "<input type=\"hidden\" name=\"csrf\" value=\"{}\">",
        escape(&current.csrf)
    );
    let email_token = if lab.mode.is_vulnerable() { "" } else { &token };
    page(
        "Settings",
        &format!(
            "<form method=\"post\" action=\"/settings/email\">{email_token}\
             <label>Email <input name=\"email\" value=\"{}\"></label>\
             <button>Save email</button></form>\n\
             <form method=\"post\" action=\"/settings/timezone\">{token}\
             <label>Timezone <input name=\"timezone\" value=\"{}\"></label>\
             <button>Save timezone</button></form>",
            escape(&current.user.email),
            escape(&current.user.timezone),
        ),
    )
}

#[derive(Deserialize)]
struct EmailForm {
    email: String,
    #[serde(default)]
    csrf: String,
}

async fn change_email(
    State(lab): Shared,
    current: Current,
    Form(form): Form<EmailForm>,
) -> Response {
    if !lab.mode.is_vulnerable() && form.csrf != current.csrf {
        return forbidden();
    }
    if !form.email.contains('@') || form.email.len() > MAX_FIELD_BYTES {
        return bad_request("This is not an email address.");
    }
    if let Some(user) = lab.data().user_mut(current.user.id) {
        user.email = form.email;
    }
    see_other("/settings", None)
}

#[derive(Deserialize)]
struct TimezoneForm {
    timezone: String,
    #[serde(default)]
    csrf: String,
}

async fn change_timezone(
    State(lab): Shared,
    current: Current,
    Form(form): Form<TimezoneForm>,
) -> Response {
    if form.csrf != current.csrf {
        return forbidden();
    }
    if form.timezone.is_empty() || form.timezone.len() > MAX_FIELD_BYTES {
        return bad_request("This is not a timezone.");
    }
    if let Some(user) = lab.data().user_mut(current.user.id) {
        user.timezone = form.timezone;
    }
    see_other("/settings", None)
}

fn forbidden() -> Response {
    let body = page("Forbidden", "<p>The form token is missing or wrong.</p>");
    (StatusCode::FORBIDDEN, body).into_response()
}

/// The title and body are always encoded. The vulnerable twin prints comments as they were saved.
async fn note_page(
    State(lab): Shared,
    current: Current,
    Path(id): Path<u32>,
) -> Result<Html<String>, Response> {
    let data = lab.data();
    let note = data
        .readable_note(lab.mode, &current.user, id)
        .ok_or_else(|| {
            let body = page("Not found", "<p>There is no such note.</p>");
            (StatusCode::NOT_FOUND, body).into_response()
        })?;
    let comments: String = note
        .comments
        .iter()
        .map(|text| {
            if lab.mode.is_vulnerable() {
                format!("<li>{text}</li>\n")
            } else {
                format!("<li>{}</li>\n", escape(text))
            }
        })
        .collect();
    Ok(page(
        "Note",
        &format!(
            "<h2>{}</h2>\n<p>{}</p>\n<ul>\n{comments}</ul>",
            escape(&note.title),
            escape(&note.body)
        ),
    ))
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
}

async fn search(State(lab): Shared, Query(Search { q }): Query<Search>) -> Html<String> {
    let shown = if lab.mode.is_vulnerable() {
        q
    } else {
        escape(&q)
    };
    page("Search", &format!("<p>No results for {shown}.</p>"))
}

#[derive(Deserialize)]
struct Help {
    #[serde(default)]
    topic: String,
}

/// Reflects its input like the search page, but always encoded.
async fn help(Query(Help { topic }): Query<Help>) -> Html<String> {
    let topic = escape(&topic);
    page(
        "Help",
        &format!("<p>There is no help about {topic} yet.</p>"),
    )
}

#[derive(Deserialize)]
struct Destination {
    #[serde(default)]
    to: String,
}

/// The vulnerable twin redirects anywhere. The fixed twin accepts paths of this lab only.
async fn go(State(lab): Shared, Query(Destination { to }): Query<Destination>) -> Response {
    if !lab.mode.is_vulnerable() && !is_local_path(&to) {
        return bad_request("This link leaves the site.");
    }
    match HeaderValue::from_str(&to) {
        Ok(target) => (StatusCode::FOUND, [(header::LOCATION, target)]).into_response(),
        Err(_) => bad_request("This is not a link."),
    }
}

/// Browsers read a backslash as a slash and drop tabs and line breaks, so all of them are refused.
fn is_local_path(to: &str) -> bool {
    to.starts_with('/')
        && !to.starts_with("//")
        && !to.contains(|c: char| c == '\\' || c.is_control())
}

/// Shows an outside link and lets the person decide, which is not a redirect.
async fn leaving(Query(Destination { to }): Query<Destination>) -> Response {
    if !to.starts_with("https://") && !to.starts_with("http://") {
        return bad_request("Only web links can be opened.");
    }
    let to = escape(&to);
    page(
        "You are leaving this site",
        &format!("<p>Continue to <a rel=\"noopener noreferrer\" href=\"{to}\">{to}</a>?</p>"),
    )
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::{escape, is_local_path};

    #[test]
    fn escapes_every_character_that_can_leave_text_or_an_attribute() {
        assert_eq!(escape("<a b='\"&\">"), "&lt;a b=&#39;&quot;&amp;&quot;&gt;");
    }

    #[test]
    fn only_local_paths_are_local() {
        assert!(is_local_path("/account?tab=1"));
        for to in [
            "",
            "account",
            "//evil.example",
            "/\\evil.example",
            "/\t/evil.example",
            "https://evil.example",
            "javascript:alert(1)",
        ] {
            assert!(!is_local_path(to), "accepted {to:?}");
        }
    }
}
