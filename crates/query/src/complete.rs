//! Autocomplete.

use serde::Serialize;

use crate::{
    field::{Area, Field, ValueType},
    format,
    lexer::{Operator, Token, TokenKind, ends_text, is_name_char, tokenize},
    limits::{MAX_LENGTH, MAX_SUGGESTIONS},
    nearest::nearest,
    parser::SPECIAL_NAMES,
    span::Span,
};

/// Supplies values from the project, such as recorded hosts and existing tags.
pub trait Vocabulary {
    /// Values of the field that may continue `typed`, best first. Return only a few.
    fn values(&self, field: Field, typed: &str) -> Vec<String>;
}

/// Suggests only what the language itself defines.
impl Vocabulary for () {
    fn values(&self, _: Field, _: &str) -> Vec<String> {
        Vec::new()
    }
}

/// What a suggestion stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionKind {
    /// A field name with its operator.
    Field,
    /// `has`, `sort` and similar names.
    Keyword,
    /// `and` or `or`.
    Join,
    /// A value.
    Value,
}

/// One possible continuation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    /// Text that replaces the range, already quoted when needed.
    pub text: String,
    /// What it stands for.
    pub kind: SuggestionKind,
    /// One line of help. Empty for values.
    pub detail: &'static str,
}

/// Suggestions for one cursor position.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Completion {
    /// The text to replace. Empty to insert at the cursor.
    pub span: Span,
    /// Suggestions, best first.
    pub suggestions: Vec<Suggestion>,
}

/// Suggests how to continue a query that may be incomplete or wrong.
///
/// `cursor` is a byte position. It is moved back to the nearest place between two characters.
pub fn complete(text: &str, cursor: usize, area: Area, vocabulary: &impl Vocabulary) -> Completion {
    let cursor = text.floor_char_boundary(cursor);
    let nothing = Completion {
        span: Span::new(cursor, cursor),
        suggestions: Vec::new(),
    };
    if text.len() > MAX_LENGTH {
        return nothing;
    }
    let before = text.get(..cursor).unwrap_or_default();
    let (tokens, _) = tokenize(before);
    match context(before, &tokens) {
        Context::Nothing => nothing,
        Context::Term { start, has_left } => {
            let typed = before.get(start..).unwrap_or_default();
            let span = Span::new(start, name_end(text, cursor));
            term_suggestions(typed, span, area, has_left)
        }
        Context::Value {
            name,
            operator,
            start,
            typed,
            is_quoted,
            is_list,
        } => {
            let end = value_end(text, cursor, is_quoted, is_list);
            Completion {
                span: Span::new(start, end),
                suggestions: value_suggestions(&name, operator, &typed, area, vocabulary),
            }
        }
    }
}

enum Context {
    Nothing,
    /// At the start of a term or inside its name.
    Term {
        start: usize,
        /// Whether a finished term stands before, so that `and` and `or` fit.
        has_left: bool,
    },
    Value {
        name: String,
        operator: Operator,
        start: usize,
        typed: String,
        is_quoted: bool,
        is_list: bool,
    },
}

fn context(before: &str, tokens: &[Token]) -> Context {
    let cursor = before.len();
    let has_left = |tokens: &[Token]| {
        tokens.last().is_some_and(|token| {
            matches!(
                token.kind,
                TokenKind::Close
                    | TokenKind::Word(_)
                    | TokenKind::Value { .. }
                    | TokenKind::Regex { .. }
                    | TokenKind::ListClose
            )
        })
    };
    let new_term = |tokens: &[Token]| Context::Term {
        start: cursor,
        has_left: has_left(tokens),
    };

    // An open list ends with a closing token that has no text.
    let (tokens, is_list) = match tokens.split_last() {
        Some((last, rest)) if last.kind == TokenKind::ListClose && last.span.start == cursor => {
            (rest, last.span.end == last.span.start)
        }
        _ => (tokens, false),
    };
    let Some((last, rest)) = tokens.split_last() else {
        return new_term(tokens);
    };
    let is_touching = last.span.end == cursor;
    match &last.kind {
        TokenKind::Value { text, quoted } if is_touching => {
            // Nothing continues a value whose quote is already closed.
            if *quoted && is_closed_quote(last.span.slice(before)) {
                return Context::Nothing;
            }
            value_context(rest, last.span.start, text.clone(), *quoted, is_list)
        }
        TokenKind::Value { .. } if is_list => Context::Nothing,
        TokenKind::ListOpen | TokenKind::Comma => {
            value_context(tokens, cursor, String::new(), false, true)
        }
        TokenKind::Operator(operator)
            if is_touching || !matches!(operator, Operator::Colon | Operator::Tilde) =>
        {
            value_context(tokens, cursor, String::new(), false, false)
        }
        TokenKind::Operator(_) | TokenKind::Name(_) => Context::Nothing,
        TokenKind::Word(_) | TokenKind::And | TokenKind::Or
            if is_touching && !last.span.slice(before).starts_with('"') =>
        {
            Context::Term {
                start: last.span.start,
                has_left: has_left(rest),
            }
        }
        TokenKind::Regex { .. } | TokenKind::Word(_) if is_touching => Context::Nothing,
        _ => new_term(tokens),
    }
}

/// Whether quoted text, as written, has its closing quote.
fn is_closed_quote(written: &str) -> bool {
    let mut is_escaped = false;
    written.chars().skip(1).any(|c| {
        let closes = c == '"' && !is_escaped;
        is_escaped = c == '\\' && !is_escaped;
        closes
    })
}

/// Finds the field that the value belongs to.
fn value_context(
    tokens: &[Token],
    start: usize,
    typed: String,
    is_quoted: bool,
    is_list: bool,
) -> Context {
    let mut before = tokens.iter().rev();
    let operator = before.find_map(|token| match token.kind {
        TokenKind::Operator(operator) => Some(operator),
        _ => None,
    });
    match (operator, before.next().map(|token| &token.kind)) {
        (Some(operator), Some(TokenKind::Name(name))) => Context::Value {
            name: name.to_ascii_lowercase(),
            operator,
            start,
            typed,
            is_quoted,
            is_list,
        },
        _ => Context::Nothing,
    }
}

/// End of the name under the cursor, including an operator that the suggestion would repeat.
fn name_end(text: &str, cursor: usize) -> usize {
    let rest = text.get(cursor..).unwrap_or_default();
    let name = rest.find(|c| !is_name_char(c)).unwrap_or(rest.len());
    let colon = usize::from(rest.get(name..).is_some_and(|rest| rest.starts_with(':')));
    cursor.saturating_add(name).saturating_add(colon)
}

fn value_end(text: &str, cursor: usize, is_quoted: bool, is_list: bool) -> usize {
    let rest = text.get(cursor..).unwrap_or_default();
    if is_quoted {
        // With a closing quote on this line the whole quoted text is replaced.
        let closing = rest
            .find(['"', '\n'])
            .filter(|at| rest.get(*at..).is_some_and(|rest| rest.starts_with('"')));
        return closing.map_or(cursor, |at| cursor.saturating_add(at).saturating_add(1));
    }
    let length = rest
        .find(|c| ends_text(c) || (is_list && c == ','))
        .unwrap_or(rest.len());
    cursor.saturating_add(length)
}

fn term_suggestions(typed: &str, span: Span, area: Area, has_left: bool) -> Completion {
    let typed = typed.to_ascii_lowercase();
    let mut candidates: Vec<(&str, Suggestion)> = Vec::new();
    for field in Field::ALL.iter().filter(|field| field.is_in(area)) {
        let info = field.info();
        let text = if info.value_type == ValueType::Flag {
            format!("has:{}", info.name)
        } else {
            format!("{}:", info.name)
        };
        candidates.push((
            info.name,
            Suggestion {
                text,
                kind: SuggestionKind::Field,
                detail: info.description,
            },
        ));
    }
    for (name, detail) in special_names(area) {
        candidates.push((
            name,
            Suggestion {
                text: format!("{name}:"),
                kind: SuggestionKind::Keyword,
                detail,
            },
        ));
    }
    if has_left {
        for (name, detail) in [
            ("and", "Both sides must match. A space means the same"),
            ("or", "One side must match"),
        ] {
            candidates.push((
                name,
                Suggestion {
                    text: format!("{name} "),
                    kind: SuggestionKind::Join,
                    detail,
                },
            ));
        }
    }
    Completion {
        span,
        suggestions: ranked(&typed, candidates),
    }
}

fn special_names(area: Area) -> impl Iterator<Item = (&'static str, &'static str)> {
    SPECIAL_NAMES
        .iter()
        .copied()
        .filter(move |(name, _)| area != Area::Rules || !matches!(*name, "sort" | "limit"))
}

fn value_suggestions(
    name: &str,
    operator: Operator,
    typed: &str,
    area: Area,
    vocabulary: &impl Vocabulary,
) -> Vec<Suggestion> {
    let value = |text: &str, detail| Suggestion {
        text: text.to_owned(),
        kind: SuggestionKind::Value,
        detail,
    };
    let fields = |accept: &dyn Fn(Field) -> bool, sign: &str| {
        Field::ALL
            .iter()
            .filter(|field| field.is_in(area) && accept(**field))
            .map(|field| {
                let info = field.info();
                (
                    info.name,
                    value(&format!("{sign}{}", info.name), info.description),
                )
            })
            .collect::<Vec<_>>()
    };
    let plain = |texts: &[&'static str]| {
        texts
            .iter()
            .map(|text| (*text, value(text, "")))
            .collect::<Vec<_>>()
    };
    let lower = typed.to_ascii_lowercase();
    match name {
        "has" => return ranked(&lower, fields(&|_| true, "")),
        "sort" => {
            let (typed, sign) = match lower.strip_prefix('-') {
                Some(typed) => (typed, "-"),
                None => (lower.as_str(), ""),
            };
            return ranked(typed, fields(&|field| field.info().is_sortable, sign));
        }
        "since" | "after" => {
            return ranked(&lower, plain(&["15m", "1h", "24h", "7d", "30d"]));
        }
        "limit" => return ranked(&lower, plain(&["10", "100", "1000"])),
        _ => {}
    }
    let Some(field) = Field::from_name(name).filter(|field| field.is_in(area)) else {
        return Vec::new();
    };
    let info = field.info();
    if !matches!(operator, Operator::Colon | Operator::Equals) {
        if info.value_type.is_ordered() && operator != Operator::Tilde {
            let is_other = |other: Field| {
                other != field && info.value_type.is_comparable_with(other.value_type())
            };
            return ranked(&lower, fields(&is_other, ""));
        }
        if !info.value_type.is_text() {
            return Vec::new();
        }
    }
    let known = match info.value_type {
        ValueType::Keyword(words) => words,
        _ => info.examples,
    };
    let mut suggestions = ranked(&lower, plain(known));
    for text in vocabulary.values(field, typed) {
        let suggestion = value(&format::value_text(&text), "");
        if !suggestions
            .iter()
            .any(|known| known.text == suggestion.text)
        {
            suggestions.push(suggestion);
        }
    }
    suggestions.truncate(MAX_SUGGESTIONS);
    suggestions
}

/// Keeps what fits the typed text: first names that start with it, then names with a part that
/// starts with it, then names that contain it. When nothing fits, the closest spelling is offered.
fn ranked(typed: &str, candidates: Vec<(&str, Suggestion)>) -> Vec<Suggestion> {
    let rank = |name: &str| {
        if name == typed {
            Some(0)
        } else if name.starts_with(typed) {
            Some(1)
        } else if name
            .split(['.', '-', '/'])
            .any(|part| part.starts_with(typed))
        {
            Some(2)
        } else {
            name.contains(typed).then_some(3)
        }
    };
    let names: Vec<_> = candidates
        .iter()
        .map(|(name, _)| name.to_ascii_lowercase())
        .collect();
    let mut found: Vec<_> = candidates
        .into_iter()
        .zip(&names)
        .map(|((_, suggestion), name)| (rank(name), name.as_str(), suggestion))
        .collect();
    if found.iter().all(|(rank, ..)| rank.is_none())
        && let Some(close) = nearest(typed, names.iter().map(String::as_str))
    {
        for (rank, name, _) in &mut found {
            if *name == close {
                *rank = Some(0);
            }
        }
    }
    found.retain(|(rank, ..)| rank.is_some());
    found.sort_by_key(|(rank, ..)| *rank);
    found.truncate(MAX_SUGGESTIONS);
    found
        .into_iter()
        .map(|(_, _, suggestion)| suggestion)
        .collect()
}
