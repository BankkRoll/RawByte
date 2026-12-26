//! Finds text or a regular expression in one message.
//!
//! The pattern comes from a person and the content from a target, and neither may hang the engine.
//! Every byte costs one step of an automaton, never a step back. The automaton is walked here and
//! not inside a library, so the time and a cancellation are checked every few kilobytes, also
//! within a single match.

use std::{
    ops::Range,
    time::{Duration, Instant},
};

use rawbyte_core::{CommandError, ErrorCode};
use rawbyte_store::Cancel;
use regex_automata::{
    Anchored, Input, MatchKind,
    hybrid::{
        LazyStateID,
        dfa::{Cache, DFA},
    },
    nfa::thompson::{self, WhichCaptures},
};
use regex_syntax::{
    ParserBuilder,
    hir::{self, Hir, HirKind, Look},
};

/// Longest accepted pattern in bytes.
pub(crate) const MAX_PATTERN: usize = 4096;
/// Memory for one compiled direction of a pattern.
const MAX_COMPILED: usize = 1024 * 1024;
/// Memory for the states that were seen. When it is full they are forgotten and built again.
const STATES: usize = 4 * 1024 * 1024;
/// Bytes between two looks at the time.
const STRIDE: u32 = 4096;

/// How to read a pattern.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reading {
    pub(crate) is_regex: bool,
    pub(crate) match_case: bool,
}

/// A pattern that can be searched for.
pub(crate) struct Finder {
    forward: DFA,
    reverse: DFA,
}

/// What a search found.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Found {
    /// Matches in order. They never overlap and are never empty.
    pub(crate) matches: Vec<Range<usize>>,
    /// Whether another match follows the last one.
    pub(crate) more: bool,
    /// Whether the time was over before the end of the content.
    pub(crate) is_late: bool,
}

/// When a search has to stop.
pub(crate) struct Stop<'a> {
    pub(crate) cancel: &'a Cancel,
    pub(crate) deadline: Instant,
}

/// Why a walk ended early.
enum Halt {
    Cancelled,
    Late,
    Failed,
}

/// Counts steps and looks at the time now and then.
struct Clock<'a> {
    stop: &'a Stop<'a>,
    steps: u32,
}

impl Clock<'_> {
    fn tick(&mut self) -> Result<(), Halt> {
        self.steps = self.steps.wrapping_add(1);
        if self.steps.is_multiple_of(STRIDE) {
            self.look()?;
        }
        Ok(())
    }

    fn look(&self) -> Result<(), Halt> {
        if self.stop.cancel.is_cancelled() {
            Err(Halt::Cancelled)
        } else if Instant::now() >= self.stop.deadline {
            Err(Halt::Late)
        } else {
            Ok(())
        }
    }
}

impl<'a> Stop<'a> {
    pub(crate) fn after(time: Duration, cancel: &'a Cancel) -> Self {
        let now = Instant::now();
        Self {
            cancel,
            deadline: now.checked_add(time).unwrap_or(now),
        }
    }
}

fn wrong(reason: String) -> CommandError {
    CommandError::before_send(ErrorCode::InvalidInput, reason)
}

impl Finder {
    /// Compiles a pattern. `^` and `$` match at lines, and `\b` knows ASCII words only.
    pub(crate) fn new(pattern: &str, reading: Reading) -> Result<Self, CommandError> {
        if pattern.is_empty() {
            return Err(wrong("Write something to find.".to_owned()));
        }
        if pattern.len() > MAX_PATTERN {
            return Err(wrong(format!(
                "The pattern is longer than {MAX_PATTERN} bytes."
            )));
        }
        let escaped;
        let pattern = if reading.is_regex {
            pattern
        } else {
            escaped = regex_syntax::escape(pattern);
            &escaped
        };
        let tree = ParserBuilder::new()
            .utf8(false)
            .multi_line(true)
            .crlf(true)
            .case_insensitive(!reading.match_case)
            .build()
            .parse(pattern)
            .map_err(|error| wrong(explain(&error)))?;
        let tree = with_ascii_words(&tree);
        let too_large = || wrong("The pattern is too large.".to_owned());
        Ok(Self {
            forward: compile(&tree, false).ok_or_else(too_large)?,
            reverse: compile(&tree, true).ok_or_else(too_large)?,
        })
    }

    /// Finds up to `limit` matches.
    pub(crate) fn find(
        &self,
        content: &[u8],
        limit: usize,
        stop: &Stop<'_>,
    ) -> Result<Found, CommandError> {
        let mut found = Found::default();
        match self.walk(content, limit, stop, &mut found) {
            Ok(()) => {}
            Err(Halt::Late) => found.is_late = true,
            Err(Halt::Cancelled) => {
                return Err(CommandError::before_send(
                    ErrorCode::Cancelled,
                    "The search was stopped.",
                ));
            }
            Err(Halt::Failed) => {
                return Err(CommandError::before_send(
                    ErrorCode::Internal,
                    "The pattern cannot be searched for.",
                ));
            }
        }
        Ok(found)
    }

    fn walk(
        &self,
        content: &[u8],
        limit: usize,
        stop: &Stop<'_>,
        found: &mut Found,
    ) -> Result<(), Halt> {
        let mut clock = Clock { stop, steps: 0 };
        clock.look()?;
        let mut ahead = self.forward.create_cache();
        let mut back = self.reverse.create_cache();
        let mut from = 0;
        while from < content.len() {
            let Some(end) = next_end(&self.forward, &mut ahead, content, from, &mut clock)? else {
                return Ok(());
            };
            let start = start_of(&self.reverse, &mut back, content, from..end, &mut clock)?;
            if start == end {
                // PERF: an empty match says nothing, so the next search starts one byte later.
                from = end.saturating_add(1);
                clock.tick()?;
                continue;
            }
            if found.matches.len() >= limit {
                found.more = true;
                return Ok(());
            }
            found.matches.push(start..end);
            from = end;
        }
        Ok(())
    }
}

fn explain(error: &regex_syntax::Error) -> String {
    match error {
        regex_syntax::Error::Parse(cause) => format!(
            "The expression is wrong at byte {}: {}.",
            cause.span().start.offset,
            cause.kind()
        ),
        regex_syntax::Error::Translate(cause) => format!(
            "The expression is wrong at byte {}: {}.",
            cause.span().start.offset,
            cause.kind()
        ),
        _ => "The expression is wrong.".to_owned(),
    }
}

fn compile(tree: &Hir, reverse: bool) -> Option<DFA> {
    let automaton = thompson::Compiler::new()
        .configure(
            thompson::Config::new()
                .utf8(false)
                .reverse(reverse)
                .which_captures(WhichCaptures::None)
                .nfa_size_limit(Some(MAX_COMPILED)),
        )
        .build_from_hir(tree)
        .ok()?;
    // Backwards every match must be seen, because the earliest start is wanted.
    let kind = if reverse {
        MatchKind::All
    } else {
        MatchKind::LeftmostFirst
    };
    DFA::builder()
        .configure(
            DFA::config()
                .match_kind(kind)
                .cache_capacity(STATES)
                .skip_cache_capacity_check(true),
        )
        .build_from_nfa(automaton)
        .ok()
}

/// Replaces Unicode word boundaries, which an automaton of this kind cannot follow, by ASCII ones.
fn with_ascii_words(tree: &Hir) -> Hir {
    let all = |parts: &[Hir]| parts.iter().map(with_ascii_words).collect();
    match tree.kind() {
        HirKind::Look(look) => Hir::look(match look {
            Look::WordUnicode => Look::WordAscii,
            Look::WordUnicodeNegate => Look::WordAsciiNegate,
            Look::WordStartUnicode => Look::WordStartAscii,
            Look::WordEndUnicode => Look::WordEndAscii,
            Look::WordStartHalfUnicode => Look::WordStartHalfAscii,
            Look::WordEndHalfUnicode => Look::WordEndHalfAscii,
            other => *other,
        }),
        HirKind::Repetition(repetition) => Hir::repetition(hir::Repetition {
            sub: Box::new(with_ascii_words(&repetition.sub)),
            ..repetition.clone()
        }),
        HirKind::Capture(capture) => with_ascii_words(&capture.sub),
        HirKind::Concat(parts) => Hir::concat(all(parts)),
        HirKind::Alternation(parts) => Hir::alternation(all(parts)),
        HirKind::Empty | HirKind::Literal(_) | HirKind::Class(_) => tree.clone(),
    }
}

fn step(
    automaton: &DFA,
    cache: &mut Cache,
    state: LazyStateID,
    byte: u8,
) -> Result<LazyStateID, Halt> {
    let next = automaton
        .next_state(cache, state, byte)
        .map_err(|_| Halt::Failed)?;
    if next.is_quit() {
        return Err(Halt::Failed);
    }
    Ok(next)
}

/// End of the next match at or after `from`.
fn next_end(
    automaton: &DFA,
    cache: &mut Cache,
    content: &[u8],
    from: usize,
    clock: &mut Clock<'_>,
) -> Result<Option<usize>, Halt> {
    let input = Input::new(content).range(from..);
    let mut state = automaton
        .start_state_forward(cache, &input)
        .map_err(|_| Halt::Failed)?;
    let mut end = None;
    // The automaton reports a match one byte after its end.
    for (at, byte) in content.iter().enumerate().skip(from) {
        clock.tick()?;
        state = step(automaton, cache, state, *byte)?;
        if state.is_match() {
            end = Some(at);
        } else if state.is_dead() {
            return Ok(end);
        }
    }
    let last = automaton
        .next_eoi_state(cache, state)
        .map_err(|_| Halt::Failed)?;
    if last.is_match() {
        end = Some(content.len());
    }
    Ok(end)
}

/// Start of the match that ends at the end of `range` and does not begin before it.
fn start_of(
    automaton: &DFA,
    cache: &mut Cache,
    content: &[u8],
    range: Range<usize>,
    clock: &mut Clock<'_>,
) -> Result<usize, Halt> {
    let input = Input::new(content)
        .range(range.clone())
        .anchored(Anchored::Yes);
    let mut state = automaton
        .start_state_reverse(cache, &input)
        .map_err(|_| Halt::Failed)?;
    let mut start = range.end;
    let before = content.get(..range.end).unwrap_or_default();
    for (at, byte) in before.iter().enumerate().skip(range.start).rev() {
        clock.tick()?;
        state = step(automaton, cache, state, *byte)?;
        if state.is_match() {
            start = at.saturating_add(1);
        } else if state.is_dead() {
            return Ok(start);
        }
    }
    // The byte before the range decides a word boundary or the start of a line.
    let before = range
        .start
        .checked_sub(1)
        .and_then(|before| content.get(before));
    let last = match before {
        Some(byte) => step(automaton, cache, state, *byte)?,
        None => automaton
            .next_eoi_state(cache, state)
            .map_err(|_| Halt::Failed)?,
    };
    Ok(if last.is_match() { range.start } else { start })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use proptest::prelude::*;
    use rawbyte_core::ErrorCode;
    use rawbyte_store::Cancel;
    use regex::bytes::RegexBuilder;

    use super::{Finder, Found, Reading, Stop};

    const REGEX: Reading = Reading {
        is_regex: true,
        match_case: true,
    };

    fn find(pattern: &str, reading: Reading, content: &[u8], limit: usize) -> Found {
        let cancel = Cancel::new();
        let stop = Stop::after(Duration::from_secs(60), &cancel);
        Finder::new(pattern, reading)
            .unwrap()
            .find(content, limit, &stop)
            .unwrap()
    }

    #[test]
    fn finds_text_and_expressions() {
        let plain = |match_case| Reading {
            is_regex: false,
            match_case,
        };
        let content = b"GET /a.b HTTP/1.1\r\nHost: A.B\r\n\r\n\xff\x00a.b\xffStra\xc3\x9fe";
        for (pattern, reading, matches) in [
            ("a.b", plain(true), &[(5, 8), (34, 37)][..]),
            ("a.b", plain(false), &[(5, 8), (25, 28), (34, 37)][..]),
            ("STRA\u{df}E", plain(false), &[(38, 45)][..]),
            ("nothing", plain(true), &[][..]),
            (r"^\w+:", REGEX, &[(19, 24)][..]),
            (r"1$", REGEX, &[(16, 17)][..]),
            (r"(?-u:\xff)", REGEX, &[(32, 33), (37, 38)][..]),
            (r"\bb\b", REGEX, &[(7, 8), (36, 37)][..]),
            (r"x*", REGEX, &[][..]),
            (r"A|A\.B", REGEX, &[(25, 26)][..]),
        ] {
            let found = find(pattern, reading, content, 10);
            let places: Vec<_> = found
                .matches
                .iter()
                .map(|place| (place.start, place.end))
                .collect();
            assert_eq!(places, matches, "{pattern}");
            assert!(!found.more && !found.is_late);
        }
        let found = find("a", plain(false), b"aAaA", 3);
        assert!(found.matches.len() == 3 && found.more);
        assert!(!find("a", plain(false), b"aAa", 3).more);
        assert_eq!(find("a", plain(true), b"", 3), Found::default());
    }

    #[test]
    fn a_wrong_or_huge_pattern_is_refused_quickly() {
        let start = Instant::now();
        for pattern in [
            "",
            "(",
            r"(a)\1",
            r"\p{L}{1000}{1000}",
            "((((a{0,1000}){0,1000}){0,1000}){0,1000})",
            &"(".repeat(4000),
            &"x".repeat(4097),
        ] {
            let Err(error) = Finder::new(pattern, REGEX) else {
                panic!("{pattern:.40} was accepted");
            };
            assert_eq!(error.code, ErrorCode::InvalidInput);
        }
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    /// Each of these makes a common engine or a repeated search slow.
    #[test]
    fn a_costly_pattern_ends_in_time() {
        let content = "a".repeat(20_000_000);
        for pattern in [
            "(a+)+$x",
            r"(?:a|aa|aaa)*b",
            r"[ab]*a[ab]{200}c",
            // Every search for the next match reads everything that is left.
            "a.*?b|a",
        ] {
            let finder = Finder::new(pattern, REGEX).unwrap();
            let cancel = Cancel::new();
            let start = Instant::now();
            let stop = Stop::after(Duration::from_millis(200), &cancel);
            let found = finder.find(content.as_bytes(), 1000, &stop).unwrap();
            assert!(found.is_late, "{pattern}");
            assert!(start.elapsed() < Duration::from_secs(3), "{pattern}");

            cancel.cancel();
            let stop = Stop::after(Duration::from_secs(60), &cancel);
            let error = finder.find(content.as_bytes(), 10, &stop).unwrap_err();
            assert_eq!(error.code, ErrorCode::Cancelled);
        }
    }

    #[test]
    fn a_cancellation_reaches_a_running_search() {
        let content = "a".repeat(50_000_000);
        let finder = Finder::new("a.*?b|a", REGEX).unwrap();
        let cancel = Cancel::new();
        let other = cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            other.cancel();
        });
        let start = Instant::now();
        let stop = Stop::after(Duration::from_secs(60), &cancel);
        let error = finder.find(content.as_bytes(), 1000, &stop).unwrap_err();
        assert_eq!(error.code, ErrorCode::Cancelled);
        assert!(start.elapsed() < Duration::from_secs(5));
        canceller.join().unwrap();
    }

    fn expression() -> impl Strategy<Value = String> {
        let part = prop::sample::select(vec![
            "a",
            "b",
            "ab",
            ".",
            "^",
            "$",
            r"(?-u:\b)",
            r"\n",
            r"\r",
            "[^a]",
            "é",
            r"(?-u:\xff)",
            r"\A",
            r"\z",
        ])
        .prop_map(str::to_owned);
        part.prop_recursive(3, 12, 3, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 1..4).prop_map(|parts| parts.concat()),
                (inner.clone(), inner.clone()).prop_map(|(a, b)| format!("(?:{a}|{b})")),
                (
                    inner,
                    prop::sample::select(vec!["*", "+?", "?", "*?", "{2}", "{0,3}"])
                )
                    .prop_map(|(a, times)| format!("(?:{a}){times}")),
            ]
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(3000))]

        #[test]
        fn it_agrees_with_the_regex_crate(
            pattern in expression(),
            match_case in any::<bool>(),
            content in prop::collection::vec(
                prop::sample::select(vec![b'a', b'b', b'A', b'\n', b'\r', b' ', 0xc3, 0xa9, 0xff]),
                0..40,
            ),
        ) {
            let known = RegexBuilder::new(&pattern)
                .multi_line(true)
                .crlf(true)
                .case_insensitive(!match_case)
                .build()
                .unwrap();
            // The library continues after an empty match in its own way, so the expected list is
            // built with the same rule as here.
            let mut expected = Vec::new();
            let mut from = 0;
            while from < content.len() {
                let Some(next) = known.find_at(&content, from) else { break };
                if next.is_empty() {
                    from = next.end().saturating_add(1);
                } else {
                    expected.push(next.range());
                    from = next.end();
                }
            }
            let reading = Reading { is_regex: true, match_case };
            prop_assert_eq!(find(&pattern, reading, &content, 100).matches, expected);
        }
    }
}
