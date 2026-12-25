//! Kills a process that writes to a project, again and again, and checks that nothing it reported
//! as stored is lost.

use std::{
    collections::{HashMap, HashSet},
    env,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

use rawbyte_core::{Timestamp, id::ExchangeId};
use rawbyte_query::{Area, parse};

use super::{USER, capture::entry, raw};
use crate::{CleanupRule, Project, SearchOptions, Side, StoreError, testing::exchange};

const FOLDER: &str = "RAWBYTE_CRASH_TEST_FOLDER";
const SEED: &str = "RAWBYTE_CRASH_TEST_SEED";
const STAGE: &str = "RAWBYTE_CRASH_TEST_STAGE";
const KILLS: usize = 35;

/// What the writer does when it is killed. Each is the target of the same number of kills.
const STAGES: [&str; 7] = [
    "open", "body", "commit", "index", "cleanup", "snapshot", "activity",
];

/// Exchanges that each writer stores before it is killed, except when it dies while opening.
const AT_LEAST: u64 = 4;

/// Far more than a slow machine needs. It only ends a test that hangs.
const TIME_LIMIT: Duration = Duration::from_secs(120);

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
        0 => 300_000,
        1..=4 => 30_000,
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

/// Announces a stage. The next line, whatever it is, tells that the stage is over.
fn begin(stage: &str) {
    say(&format!("begin {stage}"));
}

/// The process that is killed. It reports each change only after the project confirmed it.
#[test]
#[ignore = "started by survives_being_killed_at_any_moment"]
fn writer_process() {
    let Ok(folder) = env::var(FOLDER) else {
        return;
    };
    let mut random = Numbers(env::var(SEED).unwrap().parse().unwrap());
    let wanted = env::var(STAGE).unwrap();
    begin("open");
    let mut project = Project::open(Path::new(&folder)).unwrap();
    say("open");
    loop {
        store_one(&mut project, random.next());
        let seed = random.next();
        // The wanted stage comes up often, and the others keep the project in varied states.
        let stage = if seed.is_multiple_of(2) {
            &wanted
        } else {
            STAGES[usize::try_from(seed / 2 % 7).unwrap()]
        };
        match stage {
            "index" => {
                begin(stage);
                project.index_some(2).unwrap();
            }
            "activity" => {
                let head = project
                    .reader()
                    .unwrap()
                    .activity_head(project.id())
                    .unwrap();
                let next = entry(project.id(), head, &format!("{{\"n\":{seed}}}"));
                begin(stage);
                project.append_activity(&next).unwrap();
                say(&format!("activity {}", next.sequence));
            }
            "cleanup" => {
                let keep = seed / 14 % 20;
                let preview = project
                    .preview_cleanup(&CleanupRule::KeepNewest(keep))
                    .unwrap();
                for id in preview.ids() {
                    say(&format!("removing {id}"));
                }
                begin(stage);
                project.run_cleanup(&preview, "crash test", USER).unwrap();
            }
            "snapshot" => {
                begin(stage);
                let snapshot = project.snapshot("crash test", USER).unwrap();
                project.remove_snapshot(snapshot.id).unwrap();
            }
            _ => {}
        }
    }
}

fn store_one(project: &mut Project, seed: u64) {
    let (request, response) = (message(seed, Side::Request), message(seed, Side::Response));
    begin("body");
    if seed.is_multiple_of(5) {
        let new = exchange(&project.bodies(), &request, None);
        begin("commit");
        let id = project.add_exchange(&new, USER).unwrap();
        say(&format!("request {id} {seed}"));
        begin("body");
        let response = crate::testing::message(&project.bodies(), &response);
        begin("commit");
        project.set_response(id, &response, None, USER).unwrap();
        say(&format!("stored {id} {seed}"));
    } else {
        let new = exchange(&project.bodies(), &request, Some(&response));
        begin("commit");
        let id = project.add_exchange(&new, USER).unwrap();
        say(&format!("stored {id} {seed}"));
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
            _ => assert!(line == "open" || parts[0] == "begin", "{line}"),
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

/// A running writer, and what it said so far.
struct Writer {
    process: Child,
    lines: mpsc::Receiver<(Instant, String)>,
    said: Vec<String>,
}

impl Writer {
    fn start(folder: &Path, seed: u64, stage: &str) -> Self {
        let mut process = Command::new(env::current_exe().unwrap())
            .args([
                "tests::crash::writer_process",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env(FOLDER, folder)
            .env(SEED, seed.to_string())
            .env(STAGE, stage)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                if sender.send((Instant::now(), line)).is_err() {
                    break;
                }
            }
        });
        Self {
            process,
            lines,
            said: Vec::new(),
        }
    }

    /// Waits for the wanted stage and kills the writer at a random point of it.
    ///
    /// `lengths` holds how long each stage took last time on this machine, so the point is inside
    /// the stage on a slow machine too.
    fn kill_in(
        mut self,
        stage: &str,
        lengths: &mut HashMap<String, Duration>,
        random: &mut Numbers,
        deadline: Instant,
    ) -> Vec<String> {
        let at_least = if stage == "open" {
            0
        } else {
            AT_LEAST.saturating_add(random.next() % 4)
        };
        let mut stored = 0_u64;
        let mut running: Option<(String, Instant)> = None;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let (time, line) = self.lines.recv_timeout(left).unwrap_or_else(|error| {
                panic!(
                    "the writer did not reach `{stage}` in time or ended by itself: {error}, \
                     {stored} exchanges stored, last line {:?}",
                    self.said.last()
                )
            });
            if let Some((_, text)) = line.split_once('@') {
                if let Some((name, start)) = running.take() {
                    lengths.insert(name, time.duration_since(start));
                }
                stored = stored.saturating_add(u64::from(text.starts_with("stored")));
                if let Some(name) = text.strip_prefix("begin ") {
                    running = Some((name.to_owned(), time));
                }
            }
            self.said.push(line);
            if stored >= at_least && running.as_ref().is_some_and(|(name, _)| name == stage) {
                break;
            }
        }
        let length = lengths.get(stage).copied().unwrap_or_default();
        let limit = u64::try_from(length.as_micros()).unwrap().max(1);
        std::thread::sleep(Duration::from_micros(
            random.next().checked_rem(limit).unwrap(),
        ));
        self.process.kill().unwrap();
        self.process.wait().unwrap();
        let rest: Vec<_> = self.lines.iter().map(|(_, line)| line).collect();
        self.said.extend(rest);
        std::mem::take(&mut self.said)
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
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
    let mut lengths = HashMap::new();
    let mut inside = 0;
    let mut stored = 0;
    let deadline = Instant::now() + TIME_LIMIT;
    for kill in 0..KILLS {
        let stage = STAGES[kill % STAGES.len()];
        let seed = random.next();
        let writer = Writer::start(&folder, seed, stage);
        let said = writer.kill_in(stage, &mut lengths, &mut random, deadline);
        let last = said.iter().rev().find_map(|line| line.split_once('@'));
        inside += usize::from(last.is_some_and(|(_, text)| text == format!("begin {stage}")));
        for line in &said {
            stored += usize::from(line.contains("@stored"));
            reported.read(line);
        }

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
    println!("{inside} of {KILLS} kills hit the middle of their stage");
    assert!(inside > 0, "every kill came between two stages");
}
