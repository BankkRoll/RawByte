//! How an exchange was carried, and the redirects between exchanges.
//!
//! These facts are only shown. No query uses them, so they stay together in one small JSON text.

use rawbyte_core::{Actor, Timestamp, id::ExchangeId};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{
    error::{Result, StoreError},
    exchange::{self, Exchange, actor_text},
    project::{Project, Reader},
};

/// Most stored trailers.
pub const MAX_TRAILERS: usize = 8;

/// Longest stored text of a connection, in bytes. Longer ones are cut and end with `…`.
pub const MAX_CONNECTION_TEXT: usize = 256;

/// Most stored names and most stored problems of one certificate, and most interim responses.
pub const MAX_CERTIFICATE_ENTRIES: usize = 16;

/// Largest stored form. The limits above keep every value below it.
pub(crate) const MAX_BYTES: usize = 32 * 1024;

/// Most redirects that are followed in each direction.
const MAX_REDIRECTS: usize = 20;

/// How an exchange was carried.
///
/// `None` always means that nobody recorded it. It never stands for "no".
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionDetails {
    /// Whether an earlier request had already used the connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_reused: Option<bool>,
    /// When each step was done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timings: Option<Timings>,
    /// The protected connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tls: Option<TlsFacts>,
    /// How it ended: `complete`, `interrupted`, `dropped` or `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// Why it failed, in words for a person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// Status of each interim response, such as 103. Their heads are not stored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interim: Vec<u16>,
    /// Trailers of an HTTP/2 response as name and value. Those of HTTP/1.1 are in its body.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trailers: Vec<(String, String)>,
    /// What is known of traffic that was not captured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside: Option<OutsideFacts>,
}

/// Facts about browsing that Rawbyte let pass without reading it.
///
/// SECURITY: there is no path, header or body, and there must never be one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideFacts {
    /// Why it was not captured.
    pub reason: String,
    /// Method, or `None` for an encrypted tunnel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Status, or `None` for a tunnel or without an answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
}

/// Milliseconds from the start of the exchange to each step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timings {
    /// The connection was open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connected: Option<u64>,
    /// The TLS handshake was complete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secured: Option<u64>,
    /// The first byte of the request was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_sent: Option<u64>,
    /// The last byte of the request was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sent: Option<u64>,
    /// The first byte of the response arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_received: Option<u64>,
    /// The exchange ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished: Option<u64>,
}

/// What the handshake agreed on. The version is part of [`Context`](crate::Context).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TlsFacts {
    /// Cipher suite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cipher: Option<String>,
    /// Key exchange group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_exchange: Option<String>,
    /// Protocol that the server agreed to, such as `h2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    /// Whether the handshake carried the server name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_name: Option<bool>,
    /// The certificate of the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate: Option<Certificate>,
}

/// A server certificate. Every text in it was chosen by whoever made the certificate.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Certificate {
    /// Name that it was issued to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// Hosts and addresses that it is for. Many certificates have no subject and only these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
    /// Name of the issuer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issuer: Option<String>,
    /// When it begins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_from: Option<Timestamp>,
    /// When it ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_until: Option<Timestamp>,
    /// Problems that a check found. Empty after a check without a problem, `None` without a check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<String>>,
    /// Whether the connection went on despite the problems, because the person accepts any
    /// certificate of this host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_by_choice: Option<bool>,
}

impl ConnectionDetails {
    /// The stored form. Texts are cut, so that a hostile certificate cannot keep its exchange from
    /// being stored.
    pub(crate) fn stored(&self) -> Result<String> {
        let mut bounded = self.clone();
        shorten_option(&mut bounded.outcome);
        shorten_option(&mut bounded.failure);
        bounded.interim.truncate(MAX_CERTIFICATE_ENTRIES);
        bounded.trailers.truncate(MAX_TRAILERS);
        for (name, value) in &mut bounded.trailers {
            *name = shorten(name);
            *value = shorten(value);
        }
        if let Some(outside) = &mut bounded.outside {
            outside.reason = shorten(&outside.reason);
            shorten_option(&mut outside.method);
        }
        if let Some(tls) = &mut bounded.tls {
            for text in [&mut tls.cipher, &mut tls.key_exchange, &mut tls.protocol] {
                shorten_option(text);
            }
            if let Some(certificate) = &mut tls.certificate {
                shorten_option(&mut certificate.subject);
                shorten_option(&mut certificate.issuer);
                let lists = [&mut certificate.names, &mut certificate.problems];
                for list in lists.into_iter().flatten() {
                    list.truncate(MAX_CERTIFICATE_ENTRIES);
                    for text in list {
                        *text = shorten(text);
                    }
                }
            }
        }
        serde_json::to_string(&bounded)
            .map_err(|error| StoreError::Damaged(format!("cannot store a connection: {error}")))
            .and_then(|text| {
                if text.len() > MAX_BYTES {
                    return Err(StoreError::TooLarge {
                        what: "a connection",
                        limit: MAX_BYTES as u64,
                    });
                }
                Ok(text)
            })
    }
}

fn shorten_option(text: &mut Option<String>) {
    if let Some(text) = text {
        *text = shorten(text);
    }
}

/// Cuts a text and replaces control characters, which JSON would write with six bytes each.
fn shorten(text: &str) -> String {
    const CUT: char = '…';
    let mut short = String::new();
    for character in text.chars() {
        let character = if character.is_control() {
            char::REPLACEMENT_CHARACTER
        } else {
            character
        };
        let length = short.len().saturating_add(character.len_utf8());
        if length > MAX_CONNECTION_TEXT.saturating_sub(CUT.len_utf8()) {
            short.push(CUT);
            break;
        }
        short.push(character);
    }
    short
}

/// One step of a chain of redirects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RedirectStep {
    /// A stored exchange.
    Stored(Box<Exchange>),
    /// An exchange that was removed. Only its identifier is known.
    Removed(ExchangeId),
}

impl Project {
    /// Records how an exchange was carried, for one that was stored before this was known. It
    /// replaces what was recorded before.
    pub fn set_connection(
        &mut self,
        id: ExchangeId,
        details: &ConnectionDetails,
        actor: &Actor,
    ) -> Result<()> {
        let actor = actor_text(actor)?;
        let details = details.stored()?;
        self.change(|transaction| {
            let seq = exchange::find(transaction, id)?;
            transaction
                .prepare_cached("UPDATE exchanges SET connection = ?2 WHERE seq = ?1")?
                .execute(params![seq, details])?;
            exchange::touch(transaction, seq, Timestamp::now().as_millis(), &actor)
        })
    }
}

impl Reader {
    /// Reads how an exchange was carried. `None` when nobody recorded it.
    pub fn connection(&self, id: ExchangeId) -> Result<Option<ConnectionDetails>> {
        let seq = exchange::find(&self.connection, id)?;
        let text: Option<String> = self
            .connection
            .prepare_cached("SELECT connection FROM exchanges WHERE seq = ?1")?
            .query_row([seq], |row| row.get(0))?;
        text.map(|text| {
            serde_json::from_str(&text)
                .map_err(|_| StoreError::Damaged("a connection cannot be read".into()))
        })
        .transpose()
    }

    /// Reads the chain of redirects around an exchange, in order and with the exchange in it.
    ///
    /// It follows what was recorded as [`Context::redirected_from`](crate::Context) and guesses
    /// nothing. When a redirect was followed more than once, the first time counts. At most 20
    /// steps are read in each direction.
    pub fn redirects(&self, id: ExchangeId) -> Result<Vec<RedirectStep>> {
        let own = exchange::load(&self.connection, exchange::find(&self.connection, id)?)?;
        let mut seen = vec![id];
        let mut earlier = Vec::new();
        let mut from = own.context.redirected_from;
        while let Some(id) = from.filter(|id| !seen.contains(id) && earlier.len() < MAX_REDIRECTS) {
            seen.push(id);
            if let Some(exchange) = find_stored(&self.connection, id)? {
                from = exchange.context.redirected_from;
                earlier.push(RedirectStep::Stored(Box::new(exchange)));
            } else {
                from = None;
                earlier.push(RedirectStep::Removed(id));
            }
        }
        earlier.reverse();
        let mut chain = earlier;
        chain.push(RedirectStep::Stored(Box::new(own)));
        let mut last = id;
        for _ in 0..MAX_REDIRECTS {
            let next: Option<i64> = self
                .connection
                .prepare_cached(
                    "SELECT seq FROM exchanges WHERE redirected_from = ?1 ORDER BY seq LIMIT 1",
                )?
                .query_row([last.to_string()], |row| row.get(0))
                .optional()?;
            let Some(next) = next else { break };
            let next = exchange::load(&self.connection, next)?;
            if seen.contains(&next.id) {
                break;
            }
            last = next.id;
            seen.push(last);
            chain.push(RedirectStep::Stored(Box::new(next)));
        }
        Ok(chain)
    }
}

fn find_stored(connection: &Connection, id: ExchangeId) -> Result<Option<Exchange>> {
    match exchange::find(connection, id) {
        Ok(seq) => exchange::load(connection, seq).map(Some),
        Err(StoreError::NotFound(_) | StoreError::Removed { .. }) => Ok(None),
        Err(error) => Err(error),
    }
}
