use rawbyte_core::{Timestamp, id::ExchangeId};

use super::{USER, add, project};
use crate::{
    Certificate, ConnectionDetails, Context, MAX_CERTIFICATE_ENTRIES, MAX_CONNECTION_TEXT,
    NewExchange, Project, RedirectStep, StoreError, Timings, TlsFacts, connection::MAX_BYTES,
    testing::exchange,
};

fn details() -> ConnectionDetails {
    ConnectionDetails {
        is_reused: Some(false),
        timings: Some(Timings {
            connected: Some(3),
            finished: Some(20),
            ..Timings::default()
        }),
        tls: Some(TlsFacts {
            cipher: Some("TLS13_AES_128_GCM_SHA256".into()),
            sent_name: Some(true),
            certificate: Some(Certificate {
                subject: Some("app.example".into()),
                valid_until: Some(Timestamp::from_millis(5)),
                problems: Some(vec![]),
                ..Certificate::default()
            }),
            ..TlsFacts::default()
        }),
        outcome: Some("failed".into()),
        failure: Some("the server closed the connection".into()),
        interim: vec![103],
        trailers: vec![("grpc-status".into(), "0".into())],
        outside: None,
    }
}

#[test]
fn a_connection_is_kept_and_unknown_stays_unknown() {
    let (_parent, mut project) = project();
    let new = NewExchange {
        connection: Some(details()),
        ..exchange(&project.bodies(), b"GET / HTTP/1.1\r\n\r\n", None)
    };
    let known = project.add_exchange(&new, USER).unwrap();
    let unknown = add(&mut project, b"GET / HTTP/1.1\r\n\r\n", None);
    let reader = project.reader().unwrap();
    assert_eq!(reader.connection(known).unwrap(), Some(details()));
    assert_eq!(reader.connection(unknown).unwrap(), None);
    project
        .set_connection(unknown, &ConnectionDetails::default(), USER)
        .unwrap();
    assert_eq!(
        reader.connection(unknown).unwrap(),
        Some(ConnectionDetails::default())
    );
    assert!(matches!(
        project.set_connection(ExchangeId::new(), &details(), USER),
        Err(StoreError::NotFound(_))
    ));
}

#[test]
fn a_hostile_certificate_is_cut_and_stored() {
    let (_parent, mut project) = project();
    let id = add(&mut project, b"GET / HTTP/1.1\r\n\r\n", None);
    for text in ["\u{1}", "\"", "\\", "é", "\u{2028}", "\u{1f600}"] {
        let long = text.repeat(1_000_000);
        let hostile = ConnectionDetails {
            tls: Some(TlsFacts {
                cipher: Some(long.clone()),
                key_exchange: Some(long.clone()),
                protocol: Some(long.clone()),
                sent_name: None,
                certificate: Some(Certificate {
                    subject: Some(long.clone()),
                    issuer: Some(long.clone()),
                    names: Some(vec![long.clone(); 100]),
                    valid_from: Some(Timestamp::from_millis(i64::MIN)),
                    accepted_by_choice: Some(true),
                    valid_until: Some(Timestamp::from_millis(i64::MIN)),
                    problems: Some(vec![long.clone(); 100]),
                }),
            }),
            outcome: Some(long.clone()),
            failure: Some(long.clone()),
            interim: vec![103; 1000],
            trailers: vec![(long.clone(), long.clone()); 100],
            outside: Some(crate::OutsideFacts {
                reason: long.clone(),
                method: Some(long),
                status: Some(200),
            }),
            ..details()
        };
        assert!(hostile.stored().unwrap().len() <= MAX_BYTES);
        project.set_connection(id, &hostile, USER).unwrap();
        let stored = project.reader().unwrap().connection(id).unwrap().unwrap();
        let certificate = stored.tls.unwrap().certificate.unwrap();
        let problems = certificate.problems.unwrap();
        assert_eq!(problems.len(), MAX_CERTIFICATE_ENTRIES);
        assert!(problems[0].len() <= MAX_CONNECTION_TEXT);
        assert!(problems[0].ends_with('…'));
        assert!(!problems[0].contains('\u{1}'));
    }
}

fn redirected(project: &mut Project, from: Option<ExchangeId>) -> ExchangeId {
    let new = NewExchange {
        context: Context {
            redirected_from: from,
            ..Context::default()
        },
        ..exchange(&project.bodies(), b"GET / HTTP/1.1\r\n\r\n", None)
    };
    project.add_exchange(&new, USER).unwrap()
}

#[test]
fn a_chain_of_redirects_is_followed_both_ways() {
    let (_parent, mut project) = project();
    let gone = ExchangeId::new();
    let first = redirected(&mut project, Some(gone));
    let second = redirected(&mut project, Some(first));
    let third = redirected(&mut project, Some(second));
    // The same redirect was followed again later.
    redirected(&mut project, Some(first));
    let alone = redirected(&mut project, None);
    let reader = project.reader().unwrap();
    let chain = |id| -> Vec<ExchangeId> {
        let steps = reader.redirects(id).unwrap();
        steps
            .into_iter()
            .map(|step| match step {
                RedirectStep::Stored(exchange) => exchange.id,
                RedirectStep::Removed(id) => id,
            })
            .collect()
    };
    for id in [first, second, third] {
        assert_eq!(chain(id), [gone, first, second, third]);
    }
    assert_eq!(chain(alone), [alone]);
    assert!(matches!(
        reader.redirects(second).unwrap()[0],
        RedirectStep::Removed(id) if id == gone
    ));
}

/// Only a file that somebody else made can hold such rows.
#[test]
fn a_circle_or_a_long_chain_of_redirects_ends() {
    let (_parent, mut project) = project();
    let first = redirected(&mut project, None);
    let mut last = first;
    for _ in 0..50 {
        last = redirected(&mut project, Some(last));
    }
    let reader = project.reader().unwrap();
    assert_eq!(reader.redirects(first).unwrap().len(), 21);
    assert_eq!(reader.redirects(last).unwrap().len(), 21);
    project
        .change(|transaction| {
            transaction.execute(
                "UPDATE exchanges SET redirected_from = ?2 WHERE id = ?1",
                [first.to_string(), last.to_string()],
            )?;
            Ok(())
        })
        .unwrap();
    for id in [first, last] {
        assert!(reader.redirects(id).unwrap().len() <= 41);
    }
}
