//! What a text must contain so that a regular expression can match in it.
//!
//! The full-text index knows which exchanges contain which pieces of three characters. This module
//! turns an expression into a condition on such pieces. The condition may let too much through,
//! because every hit is checked with the expression itself. It must never exclude a match, so
//! everything that is not understood counts as "anything".
//!
//! The method follows the one of Google Code Search (<https://swtch.com/~rsc/regexp/regexp4.html>):
//! each part of an expression is described by the texts it can match exactly, or else by the texts
//! a match can begin and end with, together with the pieces that are needed in between.
//!
//! All texts are folded like the text in the index. An expression that ignores case was already
//! expanded by its parser: `k` became a choice of `k`, `K` and the Kelvin sign. Folding each choice
//! is therefore enough, also where the rules of the expression and of the index differ.

use std::collections::BTreeSet;

use rawbyte_query::Pattern;
use regex_syntax::{
    ParserBuilder,
    hir::{Class, Hir, HirKind, Repetition},
};

/// Most texts that are followed at once. Beyond it, their ends are treated as unknown.
const MAX_TEXTS: usize = 24;

/// Longest text that is followed, in characters.
const MAX_TEXT: usize = 200;

/// Most pieces of one text. More of them narrow the result only a little, and each costs a lookup.
const MAX_PIECES_OF_TEXT: usize = 12;

/// Most pieces in one condition. A larger one is slower than what it saves.
const MAX_PIECES: usize = 120;

/// A condition on the pieces of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    /// No condition.
    Nothing,
    /// This piece of three characters.
    Piece(String),
    All(Vec<Need>),
    Any(Vec<Need>),
}

impl Need {
    /// The condition for one pattern. [`Need::Nothing`] when the index cannot help.
    pub(crate) fn of(pattern: &Pattern) -> Self {
        // The same settings as the query language uses to compile the expression.
        let parsed = ParserBuilder::new()
            .utf8(false)
            .case_insensitive(pattern.ignore_case)
            .multi_line(pattern.multi_line)
            .dot_matches_new_line(pattern.dot_all)
            .build()
            .parse(&pattern.source);
        let Ok(parsed) = parsed else {
            return Self::Nothing;
        };
        let need = Part::of(&parsed).need();
        match need {
            // Leaving out a part only lets more through.
            Self::All(parts) => {
                let mut left = MAX_PIECES;
                Self::all(parts.into_iter().filter(|part| {
                    let size = part.size();
                    let fits = size <= left;
                    if fits {
                        left = left.saturating_sub(size);
                    }
                    fits
                }))
            }
            need if need.size() > MAX_PIECES => Self::Nothing,
            need => need,
        }
    }

    /// Pieces of a folded text, spread evenly over it.
    pub(crate) fn text(text: &str) -> Self {
        let characters: Vec<char> = text.chars().collect();
        let all: Vec<&[char]> = characters
            .windows(3)
            // The index has no zero characters.
            .filter(|piece| !piece.contains(&'\0'))
            .collect();
        let step = all.len().div_ceil(MAX_PIECES_OF_TEXT).max(1);
        Self::all(
            all.iter()
                .step_by(step)
                .chain(all.last())
                .map(|piece| Self::Piece(piece.iter().collect())),
        )
    }

    pub(crate) fn all(needs: impl IntoIterator<Item = Self>) -> Self {
        let mut parts = Vec::new();
        for need in needs {
            match need {
                Self::Nothing => {}
                Self::All(more) => parts.extend(more),
                other => parts.push(other),
            }
        }
        let mut unique = Vec::new();
        for part in parts {
            if !unique.contains(&part) {
                unique.push(part);
            }
        }
        match unique.len() {
            0 => Self::Nothing,
            1 => unique.swap_remove(0),
            _ => Self::All(unique),
        }
    }

    fn any(needs: impl IntoIterator<Item = Self>) -> Self {
        let mut unique = Vec::new();
        for need in needs {
            match need {
                // One way without a condition is enough to match.
                Self::Nothing => return Self::Nothing,
                Self::Any(more) => unique.extend(more),
                other => unique.push(other),
            }
        }
        unique.dedup();
        match unique.len() {
            0 => Self::Nothing,
            1 => unique.swap_remove(0),
            _ => Self::Any(unique),
        }
    }

    fn size(&self) -> usize {
        match self {
            Self::Nothing => 0,
            Self::Piece(_) => 1,
            Self::All(parts) | Self::Any(parts) => parts.iter().map(Self::size).sum(),
        }
    }

    /// Writes the condition in the language of the full-text index.
    pub(crate) fn expression(&self) -> Option<String> {
        let join = |parts: &[Self], word: &str| {
            let parts: Vec<String> = parts.iter().filter_map(Self::expression).collect();
            Some(format!("({})", parts.join(word)))
        };
        match self {
            Self::Nothing => None,
            // In the full-text language, a quote inside quotes is written twice.
            Self::Piece(piece) => Some(format!("\"{}\"", piece.replace('"', "\"\""))),
            Self::All(parts) => join(parts, " AND "),
            Self::Any(parts) => join(parts, " OR "),
        }
    }
}

type Texts = BTreeSet<String>;

/// What is known about the matches of a part of an expression.
#[derive(Clone, Debug)]
enum Part {
    /// Every match is one of these texts.
    Exact(Texts),
    /// Every match starts with one of `starts`, ends with one of `ends`, and fulfils `need`. An
    /// empty text among them means that nothing is known.
    Open {
        starts: Texts,
        ends: Texts,
        need: Need,
    },
}

fn unknown() -> Texts {
    Texts::from([String::new()])
}

fn need_one(texts: &Texts) -> Need {
    Need::any(texts.iter().map(|text| Need::text(text)))
}

/// Every text of `left` followed by every text of `right`, or `None` when there are too many.
fn joined(left: &Texts, right: &Texts) -> Option<Texts> {
    if left.len().saturating_mul(right.len()) > MAX_TEXTS {
        return None;
    }
    let mut texts = Texts::new();
    for start in left {
        for end in right {
            let text = format!("{start}{end}");
            if text.chars().count() > MAX_TEXT {
                return None;
            }
            texts.insert(text);
        }
    }
    Some(texts)
}

fn either(left: &Texts, right: &Texts) -> Texts {
    let texts: Texts = left.union(right).cloned().collect();
    if texts.len() > MAX_TEXTS {
        unknown()
    } else {
        texts
    }
}

impl Part {
    fn anything() -> Self {
        Self::Open {
            starts: unknown(),
            ends: unknown(),
            need: Need::Nothing,
        }
    }

    // The query language limits the depth of an expression, so recursion is safe here.
    fn of(expression: &Hir) -> Self {
        match expression.kind() {
            // Conditions such as `^` and `\b` match between characters.
            HirKind::Empty | HirKind::Look(_) => Self::Exact(unknown()),
            HirKind::Literal(literal) => match std::str::from_utf8(&literal.0) {
                Ok(text) if text.chars().count() <= MAX_TEXT => {
                    Self::Exact(Texts::from([folded(text)]))
                }
                Ok(text) => Self::Open {
                    starts: unknown(),
                    ends: unknown(),
                    need: Need::text(&folded(text)),
                },
                // Part of a character. The index has a replacement in its place.
                Err(_) => Self::anything(),
            },
            HirKind::Class(class) => characters(class).map_or_else(Self::anything, |characters| {
                Self::Exact(
                    characters
                        .into_iter()
                        .map(|character| folded(character.encode_utf8(&mut [0; 4])))
                        .collect(),
                )
            }),
            HirKind::Capture(capture) => Self::of(&capture.sub),
            HirKind::Repetition(repetition) => Self::repeated(repetition),
            HirKind::Concat(parts) => parts
                .iter()
                .map(Self::of)
                .reduce(|left, right| left.then(&right))
                .unwrap_or_else(Self::anything),
            HirKind::Alternation(parts) => parts
                .iter()
                .map(Self::of)
                .reduce(|left, right| left.or(&right))
                .unwrap_or_else(Self::anything),
        }
    }

    fn repeated(repetition: &Repetition) -> Self {
        let part = Self::of(&repetition.sub);
        if repetition.min == 0 {
            return match part {
                Self::Exact(mut texts) if repetition.max == Some(1) => {
                    texts.insert(String::new());
                    Self::Exact(texts)
                }
                _ => Self::anything(),
            };
        }
        // Four repeats already give every piece that a repeated text can have at its ends.
        let known = repetition.min.min(4);
        let mut start = part.clone();
        for _ in 1..known {
            start = start.then(&part);
        }
        if repetition.max == Some(known) {
            return start;
        }
        let starts = start.starts().clone();
        let ends = start.ends().clone();
        Self::Open {
            starts,
            ends,
            need: start.need(),
        }
    }

    const fn starts(&self) -> &Texts {
        match self {
            Self::Exact(texts) => texts,
            Self::Open { starts, .. } => starts,
        }
    }

    const fn ends(&self) -> &Texts {
        match self {
            Self::Exact(texts) => texts,
            Self::Open { ends, .. } => ends,
        }
    }

    fn need(&self) -> Need {
        match self {
            Self::Exact(texts) => need_one(texts),
            Self::Open { starts, ends, need } => {
                Need::all([need_one(starts), need.clone(), need_one(ends)])
            }
        }
    }

    fn inner_need(&self) -> Need {
        match self {
            Self::Exact(_) => Need::Nothing,
            Self::Open { need, .. } => need.clone(),
        }
    }

    fn then(&self, next: &Self) -> Self {
        let middle = joined(self.ends(), next.starts());
        if let (Self::Exact(_), Self::Exact(_), Some(texts)) = (self, next, &middle) {
            return Self::Exact(texts.clone());
        }
        let across = middle.as_ref().map_or_else(
            || Need::all([need_one(self.ends()), need_one(next.starts())]),
            need_one,
        );
        let starts = match self {
            Self::Exact(texts) => middle.clone().unwrap_or_else(|| texts.clone()),
            Self::Open { starts, .. } => starts.clone(),
        };
        let ends = match next {
            Self::Exact(texts) => middle.unwrap_or_else(|| texts.clone()),
            Self::Open { ends, .. } => ends.clone(),
        };
        Self::Open {
            starts,
            ends,
            need: Need::all([self.inner_need(), across, next.inner_need()]),
        }
    }

    fn or(&self, other: &Self) -> Self {
        if let (Self::Exact(left), Self::Exact(right)) = (self, other)
            && left.union(right).count() <= MAX_TEXTS
        {
            return Self::Exact(either(left, right));
        }
        Self::Open {
            starts: either(self.starts(), other.starts()),
            ends: either(self.ends(), other.ends()),
            need: Need::any([self.need(), other.need()]),
        }
    }
}

fn folded(text: &str) -> String {
    String::from_utf8_lossy(&rawbyte_query::matching::fold(text.as_bytes())).into_owned()
}

/// The characters of a small class. A byte that is not a character of its own gives `None`.
fn characters(class: &Class) -> Option<Vec<char>> {
    let mut characters = Vec::new();
    match class {
        Class::Unicode(class) => {
            for range in class.ranges() {
                if characters.len().saturating_add(range.len()) > MAX_TEXTS {
                    return None;
                }
                characters.extend(range.start()..=range.end());
            }
        }
        Class::Bytes(class) => {
            for range in class.ranges() {
                if characters.len().saturating_add(range.len()) > MAX_TEXTS
                    || !range.end().is_ascii()
                {
                    return None;
                }
                characters.extend((range.start()..=range.end()).map(char::from));
            }
        }
    }
    (!characters.is_empty()).then_some(characters)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rawbyte_query::Pattern;

    use super::{MAX_PIECES, Need};

    fn need(source: &str) -> Option<String> {
        Need::of(&pattern(source)).expression()
    }

    fn pattern(source: &str) -> Pattern {
        Pattern {
            source: source.into(),
            ignore_case: false,
            multi_line: false,
            dot_all: false,
        }
    }

    fn holds(need: &Need, text: &str) -> bool {
        match need {
            Need::Nothing => true,
            Need::Piece(piece) => text.contains(piece.as_str()),
            Need::All(parts) => parts.iter().all(|part| holds(part, text)),
            Need::Any(parts) => parts.iter().any(|part| holds(part, text)),
        }
    }

    #[test]
    fn useful_pieces_are_found() {
        for (source, expected) in [
            ("abc", Some(r#""abc""#)),
            ("ABC", Some(r#""abc""#)),
            ("rare[n]eedle", need("rareneedle").as_deref()),
            ("a[bB]c.*xyz", Some(r#"("abc" AND "xyz")"#)),
            ("abc|xyz", Some(r#"("abc" OR "xyz")"#)),
            (
                "x(abc)?yz",
                Some(r#"(("xab" AND "abc" AND "bcy" AND "cyz") OR "xyz")"#),
            ),
            ("(abc)+", Some(r#""abc""#)),
            ("fo+bar", Some(r#"("oba" AND "bar")"#)),
            ("(?i)kbd", Some("(\"kbd\" OR \"\u{212a}bd\")")),
            ("a\"\"b", Some(r#"("a""""" AND """""b")"#)),
            (r"\babc\b", Some(r#""abc""#)),
            ("^abc$", Some(r#""abc""#)),
            ("ab", None),
            ("abc|x", None),
            ("(abc)*", None),
            (r"\w+", None),
            ("a.c", None),
            (r"(?-u:\xc3)", None),
            ("abc\0", Some(r#""abc""#)),
        ] {
            assert_eq!(need(source).as_deref(), expected, "{source}");
        }
        assert!(need(&"abcdefgh".repeat(100)).is_some(), "a long text");
        let many: Vec<String> = (0..60).map(|n| format!("long{n:04}word")).collect();
        assert_eq!(need(&many.join("|")), None, "too many ways");
        assert!(Need::of(&pattern(&many.join(".*"))).size() <= MAX_PIECES);
    }

    /// A word with a pattern that matches it, and one more text that the pattern matches.
    fn part() -> impl Strategy<Value = (String, String)> {
        let word = prop_oneof![
            "[a-dA-Dks]{1,5}",
            "[aäÄßẞſK\u{212a}İiı日本é]{1,4}",
            "[ -~]{1,4}",
        ];
        (word, "[a-d]{0,4}", 0..13, 1_usize..4).prop_map(|(word, other, kind, count)| {
            let escaped = regex_syntax::escape(&word);
            let swapped: String = word
                .chars()
                .map(|c| match c {
                    'k' => '\u{212a}',
                    's' => 'ſ',
                    c if c.is_ascii_uppercase() => c.to_ascii_lowercase(),
                    c => c
                        .to_uppercase()
                        .next()
                        .filter(|upper| {
                            c.to_uppercase().count() == 1 && upper.to_lowercase().eq([c])
                        })
                        .unwrap_or(c),
                })
                .collect();
            match kind {
                0 => (escaped, word),
                1 => (format!("(?i:{escaped})"), swapped),
                2 => (
                    format!("(?:{escaped}|{other})"),
                    if count == 1 { word } else { other },
                ),
                3 => (format!("(?:{escaped})+"), word.repeat(count)),
                4 => (
                    format!("(?:{escaped})*"),
                    word.repeat(count.saturating_sub(1)),
                ),
                5 => (
                    format!("(?:{escaped}){{{count},}}"),
                    word.repeat(count.saturating_add(1)),
                ),
                6 => (format!("(?:{escaped}){{{count}}}"), word.repeat(count)),
                7 => (format!("(?:{escaped})?{other}"), other),
                8 => ("(?s:.*)".into(), other),
                11 => ("(?s:.)".into(), word.chars().take(1).collect()),
                12 => (r"[^\n]+".into(), word),
                9 => (format!("[{other}k]"), "k".into()),
                _ => (r"(?-u:[\x00-\x7f])*".into(), other),
            }
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4000))]

        #[test]
        fn no_match_is_ever_excluded(
            parts in prop::collection::vec(part(), 1..7),
            before in "[a-dé]{0,3}",
            after in "[a-dé]{0,3}",
            ignore_case in any::<bool>(),
        ) {
            let source: String = parts.iter().map(|(source, _)| source.as_str()).collect();
            let text: String = parts.iter().map(|(_, text)| text.as_str()).collect();
            let text = format!("{before}{text}{after}");
            // The same rule for a part or for the whole expression.
            let source = if ignore_case { source.replace("(?i:", "(?:") } else { source };
            let pattern = Pattern { ignore_case, ..pattern(&source) };
            let expression = pattern.compile().unwrap();
            prop_assert!(expression.is_match(text.as_bytes()), "{source} {text}");
            let folded = rawbyte_query::matching::fold(text.as_bytes()).into_owned();
            let folded = String::from_utf8(folded).unwrap();
            let need = Need::of(&pattern);
            prop_assert!(holds(&need, &folded), "{source} {text} {need:?}");
        }
    }
}
