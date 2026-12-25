//! Kills a process that writes to a project, again and again, and checks that nothing it reported
//! as stored is lost.

use std::{
    collections::{HashMap, HashSet},
    env,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use rawbyte_core::{Timestamp, id::ExchangeId};
use rawbyte_query::{Area, parse};

use super::{USER, capture::entry, raw};
use crate::{CleanupRule, Project, SearchOptions, Side, StoreError, testing::exchange};

const FOLDER: &str = "RAWBYTE_CRASH_TEST_FOLDER";
const SEED: &str = "RAWBYTE_CRASH_TEST_SEED";
const KILLS: u64 = 40;

/// A small generator with a fixed result per seed, so both processes know the same content.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self) -> u64 {
        let hash = blake3::hash(&self.0.to_le_bytes());
        self.0 = u64::from_le_bytes(hash.as_bytes()[..8].try_into().unwrap());
        self.0
    }
}

fn message(seed: u64, side: Side) -> Vec<u8> {
    let mut random = Numbers(seed ^ side as u64);
    let length = match random.next() % 20 {
        0 => 3_000_000,
        1..=4 => 150_000,
        5 => 0,
        _ => random.next() % 4000,
    };
    let mut body = vec![0; usize::try_from(length).unwrap()];
    // Some bodies repeat, so removal and reuse of the same file happen together.
    let kind = random.next() % 5;
    let filling = if kind == 0 { 7 } else { seed };
    blake3::Hasher::new()
        .update(&filling.to_le_bytes())
        .finalize_xof()
        .fill(&mut body);
    let head = match side {
        Side::Request => format!("POST /{seed} HTTP/1.1\r\nHost: a\r\n\r\n"),
        Side::Response => format!("HTTP/1.1 200 OK\r\nX: {seed}\r\n\r\n"),
    };
    [head.as_bytes(), &body].concat()
}

fn say(line: &str) {
    let mut output = std::io::stdout().lock();
    writeln!(output, "@{line}").unwrap();
    output.flush().unwrap();
}

/// The process that is killed. It reports each change only after the project confirmed it.
#[test]
#[ignore = "started by survives_being_killed_at_any_moment"]
fn writer_process() {
    let Ok(folder) = env::var(FOLDER) else {
        return;
    };
    let mut random = Numbers(env::var(SEED).unwrap().parse().unwrap());
    let mut project = Project::open(Path::new(&folder)).unwrap();
    say("open");
    loop {
        let seed = random.next();
        match seed % 12 {
            0 => {
                project.index_some(5).unwrap();
            }
            1 => {
                let head = project
                    .reader()
                    .unwrap()
                    .activity_head(project.id())
                    .unwrap();
                let next = entry(project.id(), head, &format!("{{\"n\":{seed}}}"));
                project.append_activity(&next).unwrap();
                say(&format!("activity {}", next.sequence));
            }
            2 => {
                let keep = seed / 12 % 30;
                let preview = project
                    .preview_cleanup(&CleanupRule::KeepNewest(keep))
                    .unwrap();
                for id in preview.ids() {
                    say(&format!("removing {id}"));
                }
                project.run_cleanup(&preview, "crash test", USER).unwrap();
            }
            3 if seed.is_multiple_of(3) => {
                let snapshot = project.snapshot("crash test", USER).unwrap();
                project.remove_snapshot(snapshot.id).unwrap();
            }
            4 => {
                let request = message(seed, Side::Request);
                let new = exchange(&project.bodies(), &request, None);
                let id = project.add_exchange(&new, USER).unwrap();
                say(&format!("request {id} {seed}"));
                let response =
                    crate::testing::message(&project.bodies(), &message(seed, Side::Response));
                project.set_response(id, &response, None, USER).unwrap();
                say(&format!("stored {id} {seed}"));
            }
            _ => {
                let new = exchange(
                    &project.bodies(),
                    &message(seed, Side::Request),
                    Some(&message(seed, Side::Response)),
                );
                let id = project.add_exchange(&new, USER).unwrap();
                say(&format!("stored {id} {seed}"));
            }
        }
    }
}

#[derive(Default)]
struct Reported {
    /// Seed, and whether the response was stored too.
    exchanges: HashMap<ExchangeId, (u64, bool)>,
    removing: HashSet<ExchangeId>,
    activity: u64,
}

impl Reported {
    fn read(&mut self, line: &str) {
        // The test runner prints lines of its own.
        let Some((_, line)) = line.split_once('@') else {
            return;
        };
        let parts: Vec<_> = line.split(' ').collect();
        match parts[..] {
            [kind @ ("request" | "stored"), id, seed] => {
                let value = (seed.parse().unwrap(), kind == "stored");
                self.exchanges.insert(id.parse().unwrap(), value);
            }
            ["removing", id] => {
                self.removing.insert(id.parse().unwrap());
            }
            ["activity", sequence] => self.activity = sequence.parse().unwrap(),
            _ => assert_eq!(line, "open"),
        }
    }

    fn check(&mut self, project: &Project) {
        let report = project.verify().unwrap();
        assert!(report.is_healthy(), "{report:?}");
        let reader = project.reader().unwrap();
        let last = reader
            .activity_head(project.id())
            .unwrap()
            .map_or(0, |(last, _)| last);
        assert!(last >= self.activity, "an activity entry was lost");
        for (id, (seed, has_response)) in &self.exchanges {
            match reader.exchange(*id) {
                Ok(_) => {}
                Err(StoreError::Removed { .. }) if self.removing.contains(id) => continue,
                Err(error) => panic!("{id} was reported as stored, but: {error}"),
            }
            let request = raw(&reader, *id, Side::Request).unwrap();
            assert!(request == message(*seed, Side::Request), "{id} changed");
            let response = raw(&reader, *id, Side::Response);
            if *has_response || response.is_some() {
                assert!(
                    response.unwrap() == message(*seed, Side::Response),
                    "{id} changed"
                );
            }
        }
        self.exchanges.retain(|id, _| reader.exchange(*id).is_ok());
        self.removing.clear();
    }
}

#[test]
fn survives_being_killed_at_any_moment() {
    let parent = tempfile::tempdir().unwrap();
    let project = Project::create(parent.path(), "Crash").unwrap();
    let folder = project.folder().to_owned();
    drop(project);
    let mut random = Numbers(u64::try_from(Timestamp::now().as_millis()).unwrap());
    let mut reported = Reported::default();
    let mut stored = 0;
    for kill in 0..KILLS {
        let seed = random.next();
        let mut writer = Command::new(env::current_exe().unwrap())
            .args([
                "tests::crash::writer_process",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env(FOLDER, &folder)
            .env(SEED, seed.to_string())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(writer.stdout.take().unwrap()).lines();
        // Every third time it dies while the project is still being opened.
        if kill % 3 != 0 {
            while !lines.next().unwrap().unwrap().contains("@open") {}
        }
        let reader = std::thread::spawn(move || lines.map_while(Result::ok).collect::<Vec<_>>());
        std::thread::sleep(Duration::from_micros(random.next() % 400_000));
        writer.kill().unwrap();
        writer.wait().unwrap();
        let before = reported.exchanges.len();
        for line in reader.join().unwrap() {
            reported.read(&line);
        }
        stored += reported.exchanges.len() - before;

        let mut project = Project::open(&folder)
            .unwrap_or_else(|error| panic!("kill {kill}, seed {seed}: {error}"));
        reported.check(&project);
        assert_eq!(
            std::fs::read_dir(folder.join("temporary")).unwrap().count(),
            0,
            "leftovers of the crash stay"
        );
        if kill % 5 == 0 {
            project.remove_unused_bodies().unwrap();
            project.index_some(1000).unwrap();
            let reader = project.reader().unwrap();
            let query = parse("method:post", Area::Traffic).unwrap();
            let options = SearchOptions {
                page_size: crate::MAX_PAGE,
                ..SearchOptions::default()
            };
            let found = reader.search(&query, &options).unwrap().exchanges.len();
            assert_eq!(found as u64, reader.index_status().unwrap().total);
            drop(reader);
            reported.check(&project);
        }
    }
    assert!(
        stored > 100,
        "only {stored} exchanges were stored, so little was tested"
    );
}
