//! Scope and limits as a person confirms them, and the file that keeps them.
//!
//! SECURITY: the file lives in the engine's own folder and not in the project. A project that
//! someone else sent can therefore never bring a scope along: it starts with an empty one, which
//! allows nothing.

use std::{io, path::PathBuf};

use rawbyte_commands::difference::ScopeText;
use rawbyte_core::{CommandError, ErrorCode, Timestamp, id::ProjectId};
use rawbyte_gate::{Day, Limits, RequiredHeader, Rule, Scope, TestKind, TestingHours, Window};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::files;

const MAX_RULES: usize = 2000;
const MAX_WINDOWS: usize = 100;
const MAX_HEADERS: usize = 32;
const MAX_FILE: u64 = 4 * 1024 * 1024;

/// What may be tested. An empty scope allows nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScopeSettings {
    /// Rules for targets that may be tested, such as `*.example.com` or `https://app.example/api`.
    pub(crate) include: Vec<String>,
    /// Rules for targets that must not be contacted. They always win.
    #[serde(default)]
    pub(crate) exclude: Vec<String>,
    /// When the permission to test ends.
    #[serde(default)]
    pub(crate) expires: Option<Timestamp>,
    /// Times at which testing is allowed. Always, when left out.
    #[serde(default)]
    pub(crate) hours: Option<HourSettings>,
    /// Kinds of test that the program bans.
    #[serde(default)]
    pub(crate) banned: Vec<Kind>,
    /// Headers that every request must carry.
    #[serde(default)]
    pub(crate) headers: Vec<HeaderSettings>,
}

/// Testing hours in one time zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct HourSettings {
    /// Time zone name, such as `Europe/Berlin`.
    zone: String,
    /// Periods in which testing is allowed.
    windows: Vec<WindowSettings>,
}

/// One period of a week.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct WindowSettings {
    /// Day on which the period starts.
    day: Weekday,
    /// Start, such as `22:00`.
    from: String,
    /// End, such as `06:00`. An earlier time than the start is on the next day.
    to: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl From<Weekday> for Day {
    fn from(day: Weekday) -> Self {
        match day {
            Weekday::Monday => Self::Monday,
            Weekday::Tuesday => Self::Tuesday,
            Weekday::Wednesday => Self::Wednesday,
            Weekday::Thursday => Self::Thursday,
            Weekday::Friday => Self::Friday,
            Weekday::Saturday => Self::Saturday,
            Weekday::Sunday => Self::Sunday,
        }
    }
}

/// Kind of test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    /// Single requests chosen one by one.
    #[default]
    Manual,
    /// Following links to discover pages.
    Crawl,
    /// Automated checks for weaknesses.
    Scan,
    /// Many generated inputs.
    Fuzz,
    /// Guessing passwords, tokens or codes.
    BruteForce,
    /// Finding open ports and services.
    PortScan,
    /// Traffic meant to measure or exhaust capacity.
    Load,
}

impl From<Kind> for TestKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::Manual => Self::Manual,
            Kind::Crawl => Self::Crawl,
            Kind::Scan => Self::Scan,
            Kind::Fuzz => Self::Fuzz,
            Kind::BruteForce => Self::BruteForce,
            Kind::PortScan => Self::PortScan,
            Kind::Load => Self::Load,
        }
    }
}

/// A header that the program requires.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeaderSettings {
    /// Name.
    name: String,
    /// Value.
    value: String,
}

fn invalid(reason: String) -> CommandError {
    CommandError::before_send(ErrorCode::InvalidInput, reason)
}

fn rules(texts: &[String]) -> Result<Vec<Rule>, CommandError> {
    if texts.len() > MAX_RULES {
        return Err(invalid(format!("A scope has at most {MAX_RULES} rules.")));
    }
    texts
        .iter()
        .enumerate()
        .map(|(index, text)| {
            text.parse().map_err(|error| {
                let number = index.saturating_add(1);
                invalid(format!("Rule {number} cannot be used: {error}."))
            })
        })
        .collect()
}

fn clock(text: &str) -> Result<(u16, u16), CommandError> {
    text.split_once(':')
        .filter(|(hour, minute)| {
            [hour, minute]
                .iter()
                .all(|part| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit()))
        })
        .and_then(|(hour, minute)| Some((hour.parse().ok()?, minute.parse().ok()?)))
        .ok_or_else(|| invalid("Write times as `HH:MM`.".to_owned()))
}

impl ScopeSettings {
    /// Checks everything and builds the form that the gate enforces.
    pub(crate) fn build(&self) -> Result<Scope, CommandError> {
        let mut scope = Scope::new(rules(&self.include)?, rules(&self.exclude)?, self.expires)
            .with_banned(self.banned.iter().copied().map(TestKind::from));
        if let Some(hours) = &self.hours {
            if hours.windows.len() > MAX_WINDOWS {
                return Err(invalid(format!("Use at most {MAX_WINDOWS} periods.")));
            }
            let windows = hours
                .windows
                .iter()
                .map(|window| {
                    Window::new(window.day.into(), clock(&window.from)?, clock(&window.to)?)
                        .map_err(|error| invalid(format!("Testing hours: {error}.")))
                })
                .collect::<Result<_, _>>()?;
            scope = scope.with_hours(
                TestingHours::new(&hours.zone, windows)
                    .map_err(|error| invalid(format!("Testing hours: {error}.")))?,
            );
        }
        if self.headers.len() > MAX_HEADERS {
            return Err(invalid(format!("Use at most {MAX_HEADERS} headers.")));
        }
        let headers = self
            .headers
            .iter()
            .map(|header| {
                RequiredHeader::new(&header.name, &header.value)
                    .map_err(|error| invalid(format!("Required header: {error}.")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(scope.with_headers(headers))
    }

    /// The form that a person compares before confirming a change.
    pub(crate) fn text(&self) -> ScopeText {
        let mut other = Vec::new();
        if let Some(expires) = self.expires {
            other.push(("Permission ends", date(expires)));
        }
        if let Some(hours) = &self.hours {
            let windows = hours.windows.iter().map(|window| {
                let WindowSettings { day, from, to } = window;
                format!("{} {from} to {to}", name(day))
            });
            let windows: Vec<_> = windows.collect();
            other.push((
                "Testing hours",
                format!("{} ({})", windows.join(", "), hours.zone),
            ));
        }
        if !self.banned.is_empty() {
            let kinds: Vec<_> = self.banned.iter().map(name).collect();
            other.push(("Banned kinds of test", kinds.join(", ")));
        }
        if !self.headers.is_empty() {
            let headers = self.headers.iter();
            let lines: Vec<_> = headers
                .map(|header| format!("{}: {}", header.name, header.value))
                .collect();
            other.push(("Required headers", lines.join(", ")));
        }
        ScopeText {
            include: self.include.clone(),
            exclude: self.exclude.clone(),
            other,
        }
    }
}

/// A time as a person reads it. One outside the calendar is shown as its number.
fn date(time: Timestamp) -> String {
    let millis = time.as_millis();
    jiff::Timestamp::from_millisecond(millis).map_or_else(
        |_| millis.to_string(),
        |time| time.strftime("%Y-%m-%d %H:%M:%S UTC").to_string(),
    )
}

/// The name of a value in the settings, in words.
fn name(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name.replace('_', " "),
        _ => String::new(),
    }
}

/// Limits for target traffic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct LimitSettings {
    /// Requests per second for each host.
    per_second: u32,
    /// Requests at the same time for each host.
    at_once: u32,
    /// Open connections for each host.
    connections: u32,
    /// Requests per second for all hosts together.
    #[serde(default)]
    total_per_second: Option<u32>,
    /// Requests at the same time for all hosts together.
    #[serde(default)]
    total_at_once: Option<u32>,
    /// Requests in total since the engine started.
    #[serde(default)]
    budget: Option<u64>,
}

impl Default for LimitSettings {
    fn default() -> Self {
        let Limits {
            per_second,
            at_once,
            connections,
            total_per_second,
            total_at_once,
            budget,
        } = Limits::default();
        Self {
            per_second,
            at_once,
            connections,
            total_per_second,
            total_at_once,
            budget,
        }
    }
}

impl LimitSettings {
    /// Whether nothing becomes possible that `other` did not allow.
    pub(crate) fn is_within(&self, other: &Self) -> bool {
        fn lower<T: PartialOrd>(new: Option<T>, old: Option<T>) -> bool {
            match (new, old) {
                (_, None) => true,
                (None, Some(_)) => false,
                (Some(new), Some(old)) => new <= old,
            }
        }
        self.per_second <= other.per_second
            && self.at_once <= other.at_once
            && self.connections <= other.connections
            && lower(self.total_per_second, other.total_per_second)
            && lower(self.total_at_once, other.total_at_once)
            && lower(self.budget, other.budget)
    }

    /// Every limit that differs, with its value here and in `other`.
    pub(crate) fn compare(&self, other: &Self) -> Vec<(&'static str, String, String)> {
        let rows = |limits: &Self| {
            let total = |limit: Option<u64>| {
                limit.map_or_else(|| "no limit".to_owned(), |limit| limit.to_string())
            };
            [
                (
                    "Requests per second for each host",
                    limits.per_second.to_string(),
                ),
                ("Requests at once for each host", limits.at_once.to_string()),
                ("Connections for each host", limits.connections.to_string()),
                (
                    "Requests per second in total",
                    total(limits.total_per_second.map(u64::from)),
                ),
                (
                    "Requests at once in total",
                    total(limits.total_at_once.map(u64::from)),
                ),
                ("Requests until the engine restarts", total(limits.budget)),
            ]
        };
        rows(self)
            .into_iter()
            .zip(rows(other))
            .filter(|((_, old), (_, new))| old != new)
            .map(|((label, old), (_, new))| (label, old, new))
            .collect()
    }
}

impl From<LimitSettings> for Limits {
    fn from(settings: LimitSettings) -> Self {
        let LimitSettings {
            per_second,
            at_once,
            connections,
            total_per_second,
            total_at_once,
            budget,
        } = settings;
        Self {
            per_second,
            at_once,
            connections,
            total_per_second,
            total_at_once,
            budget,
        }
    }
}

/// Everything a person confirmed for one project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirmed {
    pub(crate) scope: ScopeSettings,
    pub(crate) limits: LimitSettings,
    /// When a person last confirmed the scope.
    pub(crate) when: Option<Timestamp>,
}

/// The folder with one file per project.
pub(crate) struct SettingsFolder(pub(crate) PathBuf);

impl SettingsFolder {
    fn path(&self, project: ProjectId) -> PathBuf {
        self.0.join(format!("{project}.json"))
    }

    /// Reads the confirmed settings. Nothing is confirmed when there is no file.
    pub(crate) fn load(&self, project: ProjectId) -> io::Result<Confirmed> {
        let Some(content) = files::load(&self.path(project), MAX_FILE)? else {
            return Ok(Confirmed::default());
        };
        let confirmed: Confirmed = serde_json::from_slice(&content)?;
        confirmed.scope.build().map_err(io::Error::other)?;
        Ok(confirmed)
    }

    pub(crate) fn save(&self, project: ProjectId, confirmed: &Confirmed) -> io::Result<()> {
        files::save(&self.path(project), &serde_json::to_vec(confirmed)?)
    }

    pub(crate) fn remove(&self, project: ProjectId) -> io::Result<()> {
        files::remove(&self.path(project))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rawbyte_core::{Timestamp, id::ProjectId};
    use rawbyte_gate::Target;
    use serde_json::json;

    use super::{Confirmed, ScopeSettings, SettingsFolder};

    fn read(json: serde_json::Value) -> ScopeSettings {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn a_full_scope_is_built_and_kept() {
        let scope = read(json!({
            "include": ["*.app.example"],
            "exclude": ["pay.app.example"],
            "expires": 4_000_000_000_000_i64,
            "hours": { "zone": "Europe/Berlin", "windows": [
                { "day": "monday", "from": "22:00", "to": "06:00" }
            ] },
            "banned": ["load"],
            "headers": [{ "name": "X-Bug-Bounty", "value": "me" }]
        }));
        scope.build().unwrap();
        let folder = crate::testing::Folder::new();
        let settings = SettingsFolder(folder.path().to_owned());
        let project = ProjectId::new();
        let confirmed = Confirmed {
            scope,
            when: Some(Timestamp::now()),
            ..Confirmed::default()
        };
        settings.save(project, &confirmed).unwrap();
        assert_eq!(settings.load(project).unwrap(), confirmed);
        assert_eq!(
            settings.load(ProjectId::new()).unwrap(),
            Confirmed::default()
        );
    }

    #[test]
    fn mistakes_are_named_without_a_partial_scope() {
        for (wrong, expected) in [
            (json!({ "include": ["ok.example", ""] }), "Rule 2"),
            (json!({ "include": [], "exclude": ["a b"] }), "Rule 1"),
            (
                json!({ "include": [], "headers": [{ "name": "Host", "value": "x" }] }),
                "Required header",
            ),
            (
                json!({ "include": [], "hours": { "zone": "Mars", "windows": [
                    { "day": "monday", "from": "01:00", "to": "02:00" }
                ] } }),
                "Testing hours",
            ),
            (
                json!({ "include": [], "hours": { "zone": "UTC", "windows": [
                    { "day": "monday", "from": "+1:00", "to": "02:00" }
                ] } }),
                "HH:MM",
            ),
        ] {
            let error = read(wrong).build().unwrap_err();
            assert!(error.reason.contains(expected), "{}", error.reason);
        }
    }

    #[test]
    fn a_damaged_file_is_an_error_and_not_an_old_scope() {
        let folder = crate::testing::Folder::new();
        let settings = SettingsFolder(folder.path().to_owned());
        let project = ProjectId::new();
        for damaged in ["", "{", "{}", r#"{"scope":{"include":["*"],"extra":1}}"#] {
            fs::write(folder.path().join(format!("{project}.json")), damaged).unwrap();
            assert!(settings.load(project).is_err(), "{damaged}");
        }
    }

    #[test]
    fn nothing_confirmed_allows_nothing() {
        let scope = Confirmed::default().scope.build().unwrap();
        let (target, path) = Target::from_url("https://app.example/").unwrap();
        let decision = scope.check_request(&target, &path, Timestamp::now());
        assert!(decision.into_result().is_err());
    }
}
