//! A full check of everything a project holds.

use rusqlite::Connection;

use crate::{
    activity,
    bodies::{BodyHash, BodyRef},
    database,
    error::{Result, StoreError},
    evidence,
    exchange::{check_derived, to_u64},
    project::{Project, Reader},
};

/// Most problems listed in a report. The rest are only counted.
const MAX_LISTED: usize = 1000;

/// Result of a full check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Exchanges that were checked.
    pub exchanges: u64,
    /// Bodies that were read and compared with their names.
    pub bodies: u64,
    /// What is wrong, in plain words, up to 1000 entries.
    pub problems: Vec<String>,
    /// Bodies that are missing or corrupted.
    pub unreadable: Vec<BodyHash>,
    /// Number of problems, including those not listed.
    pub problem_count: u64,
}

impl Report {
    /// Whether nothing is wrong.
    pub const fn is_healthy(&self) -> bool {
        self.problem_count == 0
    }

    fn add(&mut self, problem: String) {
        self.problem_count = self.problem_count.saturating_add(1);
        if self.problems.len() < MAX_LISTED {
            self.problems.push(problem);
        }
    }
}

impl Reader {
    /// Checks the database, every parsed field against its exact bytes, every body against its
    /// name, pinned evidence against its hash and the order of the activity record. It reads the whole project.
    pub fn verify(&self) -> Result<Report> {
        let mut report = Report::default();
        for problem in database::check_integrity(&self.connection)? {
            report.add(problem);
        }
        self.verify_exchanges(&mut report)?;
        self.verify_bodies(&mut report)?;
        verify_evidence(&self.connection, &mut report)?;
        verify_activity(&self.connection, &mut report)?;
        Ok(report)
    }

    fn verify_exchanges(&self, report: &mut Report) -> Result<()> {
        let mut statement = self
            .connection
            .prepare("SELECT seq, id FROM exchanges ORDER BY seq")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            report.exchanges = report.exchanges.saturating_add(1);
            let id: String = row.get(1)?;
            match check_derived(&self.connection, row.get(0)?) {
                Ok(None) => {}
                Ok(Some(problem)) => report.add(format!("{} {problem}", id.escape_debug())),
                Err(StoreError::Damaged(problem)) => {
                    report.add(format!("{}: {problem}", id.escape_debug()));
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn verify_bodies(&self, report: &mut Report) -> Result<()> {
        let mut statement = self.connection.prepare(
            "SELECT b.hash, b.size,
                EXISTS (SELECT 1 FROM messages WHERE body = b.hash AND body_size <> b.size)
                OR EXISTS (SELECT 1 FROM stream_messages WHERE body = b.hash AND size <> b.size)
             FROM bodies b",
        )?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let body = BodyRef {
                hash: BodyHash::from_bytes(row.get(0)?),
                size: to_u64(row.get(1)?),
            };
            report.bodies = report.bodies.saturating_add(1);
            match self.bodies.check(&self.connection, body) {
                Ok(()) => {}
                Err(
                    error @ (StoreError::BodyMissing(_)
                    | StoreError::BodyCorrupted(_)
                    | StoreError::UnsafeLink(_)),
                ) => {
                    report.unreadable.push(body.hash);
                    report.add(error.to_string());
                }
                Err(error) => return Err(error),
            }
            if row.get(2)? {
                report.add(format!("a message records a wrong size for {}", body.hash));
            }
        }
        Ok(())
    }
}

fn verify_evidence(connection: &Connection, report: &mut Report) -> Result<()> {
    let mut statement = connection.prepare("SELECT id, exchange, content_hash FROM evidence")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        let pinned: [u8; 32] = row.get(2)?;
        match evidence::is_unchanged(connection, row.get(1)?, pinned) {
            Ok(true) => {}
            Ok(false) => report.add(format!(
                "{} no longer matches what was pinned",
                id.escape_debug()
            )),
            Err(StoreError::Damaged(problem)) => {
                report.add(format!("{}: {problem}", id.escape_debug()));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn verify_activity(connection: &Connection, report: &mut Report) -> Result<()> {
    for project in activity::projects(connection)? {
        let mut last = (0, [0; 32]);
        loop {
            let entries = activity::load(connection, project, last.0, 1000)?;
            if entries.is_empty() {
                break;
            }
            for entry in entries {
                if entry.sequence != last.0.saturating_add(1) || entry.previous != last.1 {
                    report.add(format!(
                        "activity entry {} does not follow the one before",
                        entry.sequence
                    ));
                }
                last = (entry.sequence, entry.hash);
            }
        }
    }
    Ok(())
}

impl Project {
    /// See [`Reader::verify`].
    pub fn verify(&self) -> Result<Report> {
        self.reader()?.verify()
    }
}
