//! Turns tokens into a checked tree.
//!
//! A mistake in one term does not stop the parser: it reports the problem, skips the term and goes
//! on. Only a query that is too large or too deep ends early.

use crate::{
    field::{Area, Field, ValueType},
    format,
    lexer::{Operator, Token, TokenKind, is_name_start, tokenize},
    limits::{MAX_DEPTH, MAX_LENGTH, MAX_PATTERNS, MAX_RESULTS, MAX_TERMS},
    nearest::nearest,
    pattern::{self, Pattern},
    problem::{Problem, ProblemCode, QueryError},
    span::{Located, Span},
    tree::{Case, Choice, Comparison, Expr, FieldTest, Query, QueryTree, SortKey, Test, Word},
    value::{Moment, Network, Value, ValueError, parse_duration, parse_number, parse_size},
};

/// Names with a special meaning before the colon.
pub(crate) const SPECIAL_NAMES: &[(&str, &str)] = &[
    ("has", "Records where a field exists"),
    ("since", "From a time on, such as since:2h"),
    ("after", "After a time, such as after:2026-12-25"),
    ("sort", "Order of the results, such as sort:-time"),
    ("limit", "Most results to return"),
];

/// Names from other tools, with the field that does the same here.
const OTHER_NAMES: &[(&str, &str)] = &[
    ("code", "status"),
    ("content-type", "type"),
    ("domain", "host"),
    ("exists", "has"),
    ("hostname", "host"),
    ("length", "size"),
    ("mime", "type"),
    ("url", "path"),
    ("verb", "method"),
];

/// Parses a query for an area.
///
/// An empty text is a valid query that matches every record.
///
/// # Errors
///
/// Returns every problem that could be found in one pass, in text order. Each has an exact
/// position, and most have a correction.
///
/// # Examples
///
/// ```
/// use rawbyte_query::{Area, parse};
///
/// let text = "statsu:200";
/// let error = parse(text, Area::Traffic).unwrap_err();
/// let problem = &error[0];
/// assert_eq!(problem.span.slice(text), "statsu");
/// assert_eq!(problem.fix.as_ref().unwrap().apply(text), "status:200");
/// ```
pub fn parse(text: &str, area: Area) -> Result<Query, QueryError> {
    let too_long = |span| {
        let message = format!("A query can have at most {MAX_LENGTH} bytes.");
        QueryError::from(Problem::new(ProblemCode::TooLong, span, message))
    };
    if text.len() > MAX_LENGTH {
        let limit = text.floor_char_boundary(MAX_LENGTH);
        return Err(too_long(Span::new(limit, text.len())));
    }
    let (tokens, problems) = tokenize(text);
    let mut parser = Parser {
        text,
        area,
        tokens: tokens.into_iter().peekable(),
        problems,
        last_end: 0,
        terms: 0,
        patterns: 0,
        is_stopped: false,
        tree: QueryTree::default(),
    };
    parser.query();
    let Parser { problems, tree, .. } = parser;
    if let Some(error) = QueryError::from_problems(problems) {
        return Err(error);
    }
    let query = Query::new(tree);
    // Escapes can make the formatted text longer. Refusing it here means that every accepted query
    // can be saved and opened again.
    if query.to_string().len() > MAX_LENGTH {
        return Err(too_long(Span::new(0, text.len())));
    }
    Ok(query)
}

/// Result of a part of the query.
enum Parsed {
    Node(Located<Expr>),
    /// There is no term here.
    Nothing,
    /// The mistake is already reported.
    Failed,
}

/// Where a term stands.
#[derive(Clone, Copy)]
struct Place {
    depth: usize,
    /// Whether `sort` and `limit` may stand here.
    is_top: bool,
}

/// What follows an operator.
enum RawValue {
    Missing,
    Single(RawText),
    List(Vec<RawText>, Span),
    Regex {
        source: Span,
        flags: Span,
        span: Span,
    },
}

struct RawText {
    text: String,
    quoted: bool,
    span: Span,
}

/// A field name with its operator, before the value is read.
struct Head {
    name: String,
    name_span: Span,
    operator: Operator,
    operator_span: Span,
}

struct Parser<'a> {
    text: &'a str,
    area: Area,
    tokens: std::iter::Peekable<std::vec::IntoIter<Token>>,
    problems: Vec<Problem>,
    /// End of the last token that was taken.
    last_end: usize,
    terms: usize,
    patterns: usize,
    is_stopped: bool,
    tree: QueryTree,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<&TokenKind> {
        if self.is_stopped {
            return None;
        }
        self.tokens.peek().map(|token| &token.kind)
    }

    fn take(&mut self) -> Option<Token> {
        let token = self.tokens.next()?;
        self.last_end = token.span.end;
        Some(token)
    }

    fn report(&mut self, problem: Problem) {
        self.problems.push(problem);
    }

    /// Reports a problem that makes the rest unreadable.
    fn stop(&mut self, problem: Problem) {
        self.report(problem);
        self.is_stopped = true;
    }

    fn query(&mut self) {
        let top = Place {
            depth: 0,
            is_top: true,
        };
        if let Parsed::Node(node) = self.or_terms(top) {
            self.tree.filter = Some(node);
        }
        while self.peek().is_some() {
            // Only a closing parenthesis ends the terms before the text does.
            if let Some(Token { span, .. }) = self.take() {
                self.report(
                    Problem::new(
                        ProblemCode::Unopened,
                        span,
                        "This parenthesis has no opening one. To search for it, use quotes.",
                    )
                    .with_fix(span, ""),
                );
            }
            self.or_terms(top);
        }
    }

    // -------------------------------------------------------------------------
    // Combining terms
    // -------------------------------------------------------------------------

    fn or_terms(&mut self, place: Place) -> Parsed {
        let mut parts = Vec::new();
        let mut has_failed = false;
        let mut last_or: Option<Span> = None;
        loop {
            let part = self.and_terms(place);
            let next_or = match self.peek() {
                Some(TokenKind::Or) => self.take().map(|token| token.span),
                _ => None,
            };
            match part {
                Parsed::Node(node) => parts.push(node),
                Parsed::Failed => has_failed = true,
                Parsed::Nothing => {
                    if let (false, Some(span)) = (self.is_stopped, last_or.or(next_or)) {
                        has_failed = true;
                        self.missing_side(span, "or");
                    }
                }
            }
            if next_or.is_none() {
                return combine(parts, has_failed, Expr::Or);
            }
            last_or = next_or;
        }
    }

    fn and_terms(&mut self, place: Place) -> Parsed {
        let mut parts = Vec::new();
        let mut has_failed = false;
        let mut has_left_side = false;
        while let Some(kind) = self.peek() {
            match kind {
                TokenKind::Or | TokenKind::Close => break,
                TokenKind::And => {
                    let span = self.take().map_or_else(Span::default, |token| token.span);
                    let has_right_side = !matches!(
                        self.peek(),
                        None | Some(TokenKind::And | TokenKind::Or | TokenKind::Close)
                    );
                    if !(has_left_side && has_right_side) {
                        has_failed = true;
                        self.missing_side(span, "and");
                    }
                }
                _ => {
                    has_left_side = true;
                    match self.term(place) {
                        Parsed::Node(node) => parts.push(node),
                        Parsed::Failed => has_failed = true,
                        Parsed::Nothing => {}
                    }
                }
            }
        }
        combine(parts, has_failed, Expr::And)
    }

    fn missing_side(&mut self, span: Span, word: &str) {
        self.report(
            Problem::new(
                ProblemCode::MissingTerm,
                span,
                format!("{word} needs a term on both sides. To search for the word, use quotes."),
            )
            .with_fix(span, format::quoted(span.slice(self.text))),
        );
    }

    fn term(&mut self, place: Place) -> Parsed {
        let Some(token) = self.take() else {
            return Parsed::Nothing;
        };
        let span = token.span;
        match token.kind {
            TokenKind::Minus => {
                let Some(place) = self.deeper(place, span) else {
                    return Parsed::Failed;
                };
                if self.ends_term() {
                    self.report(Problem::new(
                        ProblemCode::MissingTerm,
                        span,
                        "A minus sign needs a term after it.",
                    ));
                    return Parsed::Failed;
                }
                match self.term(place) {
                    Parsed::Node(node) => {
                        let span = span.join(node.span);
                        Parsed::Node(Located::new(Expr::Not(Box::new(node)), span))
                    }
                    other => other,
                }
            }
            TokenKind::Open => {
                let Some(place) = self.deeper(place, span) else {
                    return Parsed::Failed;
                };
                let inner = self.or_terms(place);
                self.close_group(span, inner)
            }
            TokenKind::CaseSensitive => self.case_sensitive(place, span),
            TokenKind::Word(text) => self.word(text, span, Case::Ignore),
            TokenKind::Name(name) => self.named(&name, span, place, None),
            // The lexer emits every other token only after a name.
            _ => Parsed::Failed,
        }
    }

    /// Whether no term can start here.
    fn ends_term(&mut self) -> bool {
        matches!(
            self.peek(),
            None | Some(TokenKind::And | TokenKind::Or | TokenKind::Close)
        )
    }

    fn deeper(&mut self, place: Place, span: Span) -> Option<Place> {
        let depth = place.depth.saturating_add(1);
        if depth > MAX_DEPTH {
            self.stop(Problem::too_deep(span));
            return None;
        }
        Some(Place {
            depth,
            is_top: false,
        })
    }

    fn close_group(&mut self, open: Span, inner: Parsed) -> Parsed {
        if self.is_stopped {
            return Parsed::Failed;
        }
        if self.peek().is_none() {
            let end = Span::new(self.text.len(), self.text.len());
            self.report(
                Problem::new(
                    ProblemCode::Unclosed,
                    open,
                    "This parenthesis is never closed.",
                )
                .with_fix(end, ")"),
            );
            return Parsed::Failed;
        }
        let close = self.take().map_or(open, |token| token.span);
        let span = open.join(close);
        match inner {
            Parsed::Node(node) => Parsed::Node(Located::new(node.value, span)),
            Parsed::Failed => Parsed::Failed,
            Parsed::Nothing => {
                self.report(
                    Problem::new(
                        ProblemCode::MissingTerm,
                        span,
                        "These parentheses are empty.",
                    )
                    .with_fix(span, ""),
                );
                Parsed::Failed
            }
        }
    }

    fn case_sensitive(&mut self, place: Place, prefix: Span) -> Parsed {
        let next = self.tokens.peek().map(|token| token.span.start);
        let is_term = matches!(self.peek(), Some(TokenKind::Word(_) | TokenKind::Name(_)));
        if !is_term {
            self.report(Problem::new(
                ProblemCode::MissingTerm,
                prefix,
                "cs: must stand directly before a word or a field, such as cs:path~Admin.",
            ));
            return Parsed::Failed;
        }
        if let Some(start) = next.filter(|start| *start > prefix.end) {
            let gap = Span::new(prefix.end, start);
            self.report(
                Problem::new(ProblemCode::Spacing, gap, "Remove the space after cs:.")
                    .with_fix(gap, ""),
            );
        }
        match self.take() {
            Some(Token {
                kind: TokenKind::Word(text),
                span,
            }) => match self.word(text, span, Case::Sensitive) {
                Parsed::Node(node) => {
                    Parsed::Node(Located::new(node.value, prefix.join(node.span)))
                }
                other => other,
            },
            Some(Token {
                kind: TokenKind::Name(name),
                span,
            }) => self.named(&name, span, place, Some(prefix)),
            _ => Parsed::Failed,
        }
    }

    /// Counts a term and stops at the limit.
    fn count(&mut self, span: Span) -> bool {
        self.terms = self.terms.saturating_add(1);
        if self.terms > MAX_TERMS {
            self.stop(Problem::new(
                ProblemCode::TooMany,
                span,
                format!("A query can have at most {MAX_TERMS} terms and list entries."),
            ));
        }
        !self.is_stopped
    }

    fn word(&mut self, text: String, span: Span, case: Case) -> Parsed {
        if !self.count(span) {
            return Parsed::Failed;
        }
        if text.is_empty() {
            self.report(
                Problem::new(ProblemCode::MissingValue, span, "These quotes are empty.")
                    .with_fix(span, ""),
            );
            return Parsed::Failed;
        }
        Parsed::Node(Located::new(Expr::Word(Word { text, case }), span))
    }

    // -------------------------------------------------------------------------
    // Terms with a name
    // -------------------------------------------------------------------------

    fn named(
        &mut self,
        name: &str,
        name_span: Span,
        place: Place,
        case_prefix: Option<Span>,
    ) -> Parsed {
        let Some(Token {
            kind: TokenKind::Operator(operator),
            span: operator_span,
        }) = self.take()
        else {
            return Parsed::Failed;
        };
        let head = Head {
            name: name.to_ascii_lowercase(),
            name_span,
            operator,
            operator_span,
        };
        let raw = self.raw_value();
        if !self.count(name_span) {
            return Parsed::Failed;
        }
        let start = case_prefix.map_or(name_span, |prefix| prefix.join(name_span));
        let span = Span::new(start.start, self.last_end);
        let result = self.named_term(&head, raw, place, case_prefix);
        match result {
            Ok(Some(term)) => Parsed::Node(Located::new(Expr::Field(term), span)),
            Ok(None) => Parsed::Nothing,
            Err(problem) => {
                self.report(problem);
                Parsed::Failed
            }
        }
    }

    /// Reads the value tokens after an operator.
    fn raw_value(&mut self) -> RawValue {
        match self.peek() {
            Some(TokenKind::Value { .. }) => {
                self.raw_text().map_or(RawValue::Missing, RawValue::Single)
            }
            Some(TokenKind::Regex { source, flags }) => {
                let (source, flags) = (*source, *flags);
                let span = self.take().map_or(source, |token| token.span);
                RawValue::Regex {
                    source,
                    flags,
                    span,
                }
            }
            Some(TokenKind::ListOpen) => self.raw_list(),
            _ => RawValue::Missing,
        }
    }

    fn raw_text(&mut self) -> Option<RawText> {
        let Token { kind, span } = self.take()?;
        match kind {
            TokenKind::Value { text, quoted } => Some(RawText { text, quoted, span }),
            _ => None,
        }
    }

    fn raw_list(&mut self) -> RawValue {
        let open = self.take().map_or_else(Span::default, |token| token.span);
        let mut entries: Vec<RawText> = Vec::new();
        let mut needs_comma = false;
        loop {
            match self.peek() {
                Some(TokenKind::Value { .. }) => {
                    let Some(entry) = self.raw_text() else { break };
                    let gap = Span::new(
                        entries.last().map_or(open.end, |e| e.span.end),
                        entry.span.start,
                    );
                    if needs_comma {
                        let is_or = !entry.quoted && entry.text.eq_ignore_ascii_case("or");
                        let (gap, is_misread) = if is_or {
                            (Span::new(gap.start, self.next_start()), true)
                        } else {
                            (gap, false)
                        };
                        self.report(
                            Problem::new(
                                ProblemCode::Spacing,
                                if is_misread { entry.span } else { gap },
                                "Separate list entries with commas.",
                            )
                            .with_fix(gap, ","),
                        );
                        if is_misread {
                            needs_comma = false;
                            continue;
                        }
                    }
                    needs_comma = true;
                    entries.push(entry);
                }
                Some(TokenKind::Comma) => {
                    let comma = self.take().map_or(open, |token| token.span);
                    if !needs_comma || matches!(self.peek(), Some(TokenKind::ListClose)) {
                        self.report(
                            Problem::new(
                                ProblemCode::MissingValue,
                                comma,
                                "A list entry is missing here.",
                            )
                            .with_fix(comma, ""),
                        );
                    }
                    needs_comma = false;
                }
                Some(TokenKind::ListClose) => {
                    self.take();
                    break;
                }
                _ => break,
            }
        }
        RawValue::List(entries, Span::new(open.start, self.last_end))
    }

    fn next_start(&mut self) -> usize {
        self.tokens
            .peek()
            .map_or(self.last_end, |token| token.span.start)
    }

    /// Reads a term. Returns nothing for `sort` and `limit`, which are kept apart.
    fn named_term(
        &mut self,
        head: &Head,
        raw: RawValue,
        place: Place,
        case_prefix: Option<Span>,
    ) -> Result<Option<FieldTest>, Problem> {
        let is_special = SPECIAL_NAMES.iter().any(|(name, _)| *name == head.name);
        if is_special {
            if let Some(prefix) = case_prefix {
                return Err(no_case(prefix, "cs: only works before text."));
            }
            if head.operator != Operator::Colon {
                return Err(Problem::new(
                    ProblemCode::WrongOperator,
                    head.operator_span,
                    format!("Write a colon after {}.", head.name),
                )
                .with_fix(head.operator_span, ":"));
            }
        } else if Field::from_name(&head.name).is_none() {
            return Err(self.unknown_field(head));
        }

        let value = match raw {
            RawValue::Missing => return Err(missing_value(head)),
            RawValue::Single(value) if is_special => value,
            RawValue::List(_, span) | RawValue::Regex { span, .. } if is_special => {
                return Err(Problem::new(
                    ProblemCode::WrongValue,
                    span,
                    format!("{} takes one plain value.", head.name),
                ));
            }
            raw => return self.field_term(head, raw, case_prefix).map(Some),
        };
        match head.name.as_str() {
            "has" => {
                let field = self.field_value(&value)?;
                Ok(Some(FieldTest {
                    field: Located::new(field, value.span),
                    test: Located::new(Test::Exists, head.name_span.join(head.operator_span)),
                    case: Case::Ignore,
                }))
            }
            "since" | "after" => {
                let comparison = if head.name == "since" {
                    Comparison::AtLeast
                } else {
                    Comparison::Greater
                };
                let moment =
                    Moment::parse(&value.text).map_err(|error| wrong_value(error, value.span))?;
                Ok(Some(FieldTest {
                    field: Located::new(Field::Time, head.name_span),
                    test: Located::new(
                        Test::Compare(comparison, Value::Time(moment)),
                        head.operator_span.join(value.span),
                    ),
                    case: Case::Ignore,
                }))
            }
            _ => {
                self.setting(head, &value, place)?;
                Ok(None)
            }
        }
    }

    fn setting(&mut self, head: &Head, value: &RawText, place: Place) -> Result<(), Problem> {
        let span = head.name_span.join(value.span);
        let misplaced = |message: String| Problem::new(ProblemCode::Misplaced, span, message);
        if !place.is_top {
            return Err(misplaced(format!(
                "{} belongs to the whole query. Move it outside parentheses and minus signs.",
                head.name
            )));
        }
        if self.area == Area::Rules {
            return Err(misplaced(format!(
                "A rule tests one message at a time, so {} has no effect.",
                head.name
            ))
            .with_fix(span, ""));
        }
        if head.name == "limit" {
            let limit = parse_number(&value.text, 1, u64::from(MAX_RESULTS))
                .map_err(|error| wrong_value(error, value.span))?;
            if self.tree.limit.is_some() {
                return Err(misplaced("limit is already set.".into()).with_fix(span, ""));
            }
            let limit = u32::try_from(limit).unwrap_or(MAX_RESULTS);
            self.tree.limit = Some(Located::new(limit, span));
            return Ok(());
        }

        let descending = value.text.strip_prefix('-');
        if value.text.contains(',') {
            let keys: Vec<String> = value
                .text
                .split(',')
                .map(|key| format!("sort:{key}"))
                .collect();
            return Err(Problem::new(
                ProblemCode::WrongValue,
                value.span,
                "Write one sort term for each field.",
            )
            .with_fix(span, keys.join(" ")));
        }
        let field = match descending {
            Some(name) if !value.quoted => self.field_value(&RawText {
                text: name.to_owned(),
                quoted: false,
                span: Span::new(value.span.start.saturating_add(1), value.span.end),
            })?,
            _ => self.field_value(value)?,
        };
        if !field.info().is_sortable {
            return Err(Problem::new(
                ProblemCode::WrongValue,
                value.span,
                format!("Results cannot be sorted by {field}."),
            ));
        }
        if self.tree.sort.iter().any(|key| key.value.field == field) {
            return Err(
                misplaced(format!("The query already sorts by {field}.")).with_fix(span, "")
            );
        }
        let key = SortKey {
            field,
            descending: descending.is_some(),
        };
        self.tree.sort.push(Located::new(key, span));
        Ok(())
    }

    // -------------------------------------------------------------------------
    // Field names
    // -------------------------------------------------------------------------

    /// Reads a field name that stands as a value, as in `has:comment`.
    fn field_value(&self, value: &RawText) -> Result<Field, Problem> {
        let Some(field) = Field::from_name(&value.text) else {
            let names = self.area_fields();
            let problem = Problem::new(
                ProblemCode::UnknownField,
                value.span,
                "There is no field with this name.",
            );
            return Err(match similar(&value.text, &names) {
                Some(name) => suggest(problem, value.span, name),
                None => problem,
            });
        };
        self.check_area(field, value.span)?;
        Ok(field)
    }

    fn area_fields(&self) -> impl Iterator<Item = &'static str> + Clone + use<> {
        let area = self.area;
        Field::ALL
            .iter()
            .filter(move |field| field.is_in(area))
            .map(|field| field.name())
    }

    fn check_area(&self, field: Field, span: Span) -> Result<(), Problem> {
        if field.is_in(self.area) {
            return Ok(());
        }
        let areas: Vec<_> = field.info().areas.iter().map(|area| area.name()).collect();
        Err(Problem::new(
            ProblemCode::WrongArea,
            span,
            format!(
                "{field} does not work in {}. It works in {}.",
                self.area.name(),
                areas.join(", ")
            ),
        ))
    }

    fn unknown_field(&self, head: &Head) -> Problem {
        let shown: String = head.name.chars().take(40).collect();
        let problem = Problem::new(
            ProblemCode::UnknownField,
            head.name_span,
            format!("There is no field named {shown}."),
        );
        let limit = match head.name.as_str() {
            "before" => Some("<"),
            "until" => Some("<="),
            _ => None,
        };
        if let (Some(symbol), Operator::Colon) = (limit, head.operator) {
            let text = format!("time{symbol}");
            let span = head.name_span.join(head.operator_span);
            return suggest(problem, span, &text);
        }
        let names = self
            .area_fields()
            .chain(SPECIAL_NAMES.iter().map(|(name, _)| *name));
        if let Some(name) = similar(&head.name, &names) {
            return suggest(problem, head.name_span, name);
        }
        let term = Span::new(head.name_span.start, self.last_end);
        let written = term.slice(self.text);
        let mut problem = problem;
        problem
            .message
            .push_str(" To search for this text, use quotes.");
        if written.contains(['"', '(']) {
            problem
        } else {
            problem.with_fix(term, format::quoted(written))
        }
    }

    // -------------------------------------------------------------------------
    // Field tests
    // -------------------------------------------------------------------------

    fn field_term(
        &mut self,
        head: &Head,
        raw: RawValue,
        case_prefix: Option<Span>,
    ) -> Result<FieldTest, Problem> {
        let Some(field) = Field::from_name(&head.name) else {
            return Err(self.unknown_field(head));
        };
        self.check_area(field, head.name_span)?;
        let value_type = field.value_type();
        if value_type == ValueType::Flag {
            let term = Span::new(head.name_span.start, self.last_end);
            return Err(Problem::new(
                ProblemCode::WrongOperator,
                head.operator_span,
                format!("{field} has no value to compare. Use has:{field}."),
            )
            .with_fix(term, format!("has:{field}")));
        }
        if let Some(prefix) = case_prefix {
            if !value_type.is_text() {
                return Err(no_case(prefix, "cs: only works before text."));
            }
            if matches!(raw, RawValue::Regex { .. }) {
                return Err(no_case(
                    prefix,
                    "A regular expression already respects case unless it has the i flag.",
                ));
            }
        }
        let test = match raw {
            RawValue::Missing => return Err(missing_value(head)),
            RawValue::Regex {
                source,
                flags,
                span,
            } => self.regex_test(head, field, source, flags, span)?,
            RawValue::List(entries, span) => self.list_test(head, field, &entries, span)?,
            RawValue::Single(value) => self.single_test(head, field, &value)?,
        };
        Ok(FieldTest {
            field: Located::new(field, head.name_span),
            test: Located::new(test, Span::new(head.operator_span.start, self.last_end)),
            case: if case_prefix.is_some() {
                Case::Sensitive
            } else {
                Case::Ignore
            },
        })
    }

    fn single_test(&self, head: &Head, field: Field, value: &RawText) -> Result<Test, Problem> {
        let value_type = field.value_type();
        let comparison = match head.operator {
            Operator::Colon => return choice_test(head, field, value),
            Operator::Tilde => {
                if !value_type.is_text() {
                    return Err(wrong_operator(head, field));
                }
                if value.text.is_empty() {
                    return Err(Problem::new(
                        ProblemCode::MissingValue,
                        value.span,
                        format!(
                            "Every text contains nothing. Use has:{field} to test for a value."
                        ),
                    )
                    .with_fix(head.name_span.join(value.span), format!("has:{field}")));
                }
                return Ok(Test::Contains(value.text.clone()));
            }
            Operator::Equals => Comparison::Equal,
            Operator::Less => Comparison::Less,
            Operator::AtMost => Comparison::AtMost,
            Operator::Greater => Comparison::Greater,
            Operator::AtLeast => Comparison::AtLeast,
        };
        if !value_type.is_ordered() {
            return if comparison == Comparison::Equal {
                choice_test(head, field, value)
            } else {
                Err(wrong_operator(head, field))
            };
        }
        if !value.quoted && value.text.starts_with(is_name_start) {
            let other = self.field_value(value)?;
            if !value_type.is_comparable_with(other.value_type()) {
                return Err(Problem::new(
                    ProblemCode::WrongValue,
                    value.span,
                    format!("{field} and {other} hold different kinds of values."),
                ));
            }
            return Ok(Test::CompareField(
                comparison,
                Located::new(other, value.span),
            ));
        }
        if comparison == Comparison::Equal {
            return choice_test(head, field, value);
        }
        let value = typed(field, &value.text).map_err(|error| wrong_value(error, value.span))?;
        Ok(Test::Compare(comparison, value))
    }

    fn list_test(
        &mut self,
        head: &Head,
        field: Field,
        entries: &[RawText],
        span: Span,
    ) -> Result<Test, Problem> {
        if entries.is_empty() {
            return Err(Problem::new(
                ProblemCode::MissingValue,
                span,
                "This list is empty.",
            ));
        }
        if !matches!(head.operator, Operator::Colon | Operator::Equals) {
            let symbol = head.operator.symbol();
            let terms: Vec<_> = entries
                .iter()
                .map(|entry| format!("{field}{symbol}{}", entry.span.slice(self.text)))
                .collect();
            return Err(Problem::new(
                ProblemCode::WrongOperator,
                head.operator_span,
                "Lists only work after a colon. Join several terms with or.",
            )
            .with_fix(
                head.name_span.join(span),
                format!("({})", terms.join(" or ")),
            ));
        }
        let mut choices = Vec::with_capacity(entries.len());
        let mut first_problem = None;
        for entry in entries {
            if !self.count(entry.span) {
                break;
            }
            match choice(field, entry) {
                Ok(choice) => choices.push(Located::new(choice, entry.span)),
                Err(problem) => {
                    // The caller reports one problem, so all but the first are added here.
                    if first_problem.is_none() {
                        first_problem = Some(problem);
                    } else {
                        self.report(problem);
                    }
                }
            }
        }
        first_problem.map_or(Ok(Test::OneOf(choices)), Err)
    }

    fn regex_test(
        &mut self,
        head: &Head,
        field: Field,
        source: Span,
        flags: Span,
        span: Span,
    ) -> Result<Test, Problem> {
        if !field.value_type().is_text() {
            return Err(Problem::new(
                ProblemCode::WrongOperator,
                span,
                format!(
                    "Regular expressions only work on text. {}",
                    allowed_forms(field)
                ),
            ));
        }
        let written = source.slice(self.text);
        if written.is_empty() {
            return Err(Problem::new(
                ProblemCode::BadPattern,
                span,
                "The regular expression is empty.",
            )
            .with_fix(head.name_span.join(span), format!("has:{field}")));
        }
        let mut pattern = Pattern {
            source: pattern::plain_slashes(written),
            ignore_case: false,
            multi_line: false,
            dot_all: false,
        };
        for flag in flags.slice(self.text).chars() {
            match flag {
                'i' => pattern.ignore_case = true,
                'm' => pattern.multi_line = true,
                's' => pattern.dot_all = true,
                _ => {
                    let problem = Problem::new(
                        ProblemCode::BadPattern,
                        flags,
                        "Only the flags i, m and s can follow a regular expression. For a plain \
                         path, use a colon.",
                    );
                    let plain = span.slice(self.text);
                    return Err(
                        if plain.contains(|c: char| c.is_whitespace() || "()\"".contains(c)) {
                            problem
                        } else {
                            problem.with_fix(
                                head.operator_span.join(span),
                                format!(":{}", format::value_text(plain)),
                            )
                        },
                    );
                }
            }
        }
        self.patterns = self.patterns.saturating_add(1);
        if self.patterns > MAX_PATTERNS {
            return Err(Problem::new(
                ProblemCode::TooMany,
                span,
                format!("A query can have at most {MAX_PATTERNS} regular expressions."),
            ));
        }
        pattern::compile(written, &pattern).map_err(|error| {
            let within = |offset: usize| source.start.saturating_add(offset).min(source.end);
            Problem::new(
                ProblemCode::BadPattern,
                Span::new(within(error.start), within(error.end)),
                error.message,
            )
        })?;
        Ok(Test::Matches(pattern))
    }
}

fn combine(
    mut parts: Vec<Located<Expr>>,
    has_failed: bool,
    group: impl FnOnce(Vec<Located<Expr>>) -> Expr,
) -> Parsed {
    if has_failed {
        return Parsed::Failed;
    }
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return Parsed::Nothing;
    };
    let span = first.span.join(last.span);
    if parts.len() == 1 {
        return parts.pop().map_or(Parsed::Nothing, Parsed::Node);
    }
    Parsed::Node(Located::new(group(parts), span))
}

// -----------------------------------------------------------------------------
// Values
// -----------------------------------------------------------------------------

/// Reads the value after `:`. An open range such as `1000..` becomes a comparison.
fn choice_test(head: &Head, field: Field, value: &RawText) -> Result<Test, Problem> {
    if field.value_type().is_ordered() {
        if !value.quoted && value.text.starts_with(['<', '>', '=']) {
            let text = value.text.replacen("==", "=", 1);
            return Err(Problem::new(
                ProblemCode::WrongOperator,
                head.operator_span,
                "Write the comparison without a colon.",
            )
            .with_fix(head.operator_span.join(value.span), text));
        }
        if let Some((from, to)) = value.text.split_once("..") {
            let open = match (from.is_empty(), to.is_empty()) {
                (false, true) => Some((from, Comparison::AtLeast)),
                (true, false) => Some((to, Comparison::AtMost)),
                _ => None,
            };
            if let Some((end, comparison)) = open {
                let (from, to) = range_spans(value);
                let span = if comparison == Comparison::AtLeast {
                    from
                } else {
                    to
                };
                let value = typed(field, end).map_err(|error| wrong_value(error, span))?;
                return Ok(Test::Compare(comparison, value));
            }
        }
    }
    choice(field, value).map(Test::Is)
}

/// Positions of the two ends of a range. Quoted text can hold escapes, so there the whole value
/// is marked.
fn range_spans(value: &RawText) -> (Span, Span) {
    let at = value.text.find("..").filter(|_| !value.quoted);
    at.map_or((value.span, value.span), |at| {
        let dots = value.span.start.saturating_add(at);
        (
            Span::new(value.span.start, dots),
            Span::new(dots.saturating_add(2), value.span.end),
        )
    })
}

fn choice(field: Field, value: &RawText) -> Result<Choice, Problem> {
    let text = value.text.as_str();
    if field.value_type().is_ordered() {
        if let Some((from, to)) = text.split_once("..") {
            let (from_span, to_span) = range_spans(value);
            if from.is_empty() || to.is_empty() {
                return Err(Problem::new(
                    ProblemCode::MissingValue,
                    value.span,
                    "This range needs a value on both sides.",
                ));
            }
            let first = typed(field, from).map_err(|error| wrong_value(error, from_span))?;
            let last = typed(field, to).map_err(|error| wrong_value(error, to_span))?;
            if is_reversed(&first, &last) {
                return Err(Problem::new(
                    ProblemCode::WrongValue,
                    value.span,
                    "The range ends before it starts.",
                )
                .with_fix(value.span, format!("{to}..{from}")));
            }
            return Ok(Choice::Between(first, last));
        }
        if let (Field::Status, Some(range)) = (field, status_class(text)) {
            return Ok(range);
        }
    }
    let typed_value = typed(field, text).map_err(|error| wrong_value(error, value.span))?;
    if matches!(typed_value, Value::Time(Moment::Ago(_))) {
        return Err(Problem::new(
            ProblemCode::WrongValue,
            value.span,
            "An age names a single instant. Use since: for everything after it.",
        ));
    }
    Ok(Choice::Exact(typed_value))
}

/// Reads `5xx`.
fn status_class(text: &str) -> Option<Choice> {
    let digit = text
        .strip_suffix("xx")
        .or_else(|| text.strip_suffix("XX"))?;
    let class = parse_number(digit, 1, 9)
        .ok()
        .filter(|_| digit.len() == 1)?;
    let first = class.checked_mul(100)?;
    Some(Choice::Between(
        Value::Number(first),
        Value::Number(first.checked_add(99)?),
    ))
}

/// Whether a range can never match. A date mixed with an age depends on the current time, so it is
/// accepted.
fn is_reversed(from: &Value, to: &Value) -> bool {
    match (from, to) {
        (Value::Time(Moment::Ago(from)), Value::Time(Moment::Ago(to))) => from < to,
        (Value::Time(Moment::At { start: from, .. }), Value::Time(end @ Moment::At { .. })) => {
            from.as_millis() > end.bounds(rawbyte_core::Timestamp::default()).last
        }
        (Value::Number(from), Value::Number(to))
        | (Value::Size(from), Value::Size(to))
        | (Value::Duration(from), Value::Duration(to)) => from > to,
        _ => false,
    }
}

/// Reads one value of the field's type.
fn typed(field: Field, text: &str) -> Result<Value, ValueError> {
    match field.value_type() {
        ValueType::Text | ValueType::Media => Ok(Value::Text(text.to_owned())),
        ValueType::Host => host(text).map(Value::Text),
        ValueType::Pair(separator) => pair(text, separator),
        ValueType::Keyword(words) => keyword(text, words).map(Value::Text),
        ValueType::Number(min, max) => parse_number(text, min, max).map(Value::Number),
        ValueType::Size => parse_size(text).map(Value::Size),
        ValueType::Duration => parse_duration(text).map(Value::Duration),
        ValueType::Time => Moment::parse(text).map(Value::Time),
        ValueType::Address => Network::parse(text).map(Value::Network),
        ValueType::Flag => Err(ValueError::new("This field has no value.")),
    }
}

fn keyword(text: &str, words: &'static [&'static str]) -> Result<String, ValueError> {
    let lower = text.to_ascii_lowercase();
    if words.contains(&lower.as_str()) {
        return Ok(lower);
    }
    let error = ValueError::new(format!("Use one of: {}.", words.join(", ")));
    Err(match nearest(text, words.iter().copied()) {
        Some(word) => error.with_fix(word),
        None => error,
    })
}

/// Reads a name, or a name with its value. Spaces around a header value do not count, as in HTTP.
fn pair(text: &str, separator: char) -> Result<Value, ValueError> {
    let (name, value) = match text.split_once(separator) {
        Some((name, value)) => (name, Some(value)),
        None => (text, None),
    };
    let (name, value) = if separator == ':' {
        (name.trim(), value.map(str::trim))
    } else {
        (name, value)
    };
    if name.is_empty() {
        return Err(ValueError::new("Start with a name."));
    }
    Ok(Value::Pair {
        name: name.to_owned(),
        value: value.map(str::to_owned),
    })
}

/// Refuses text that can never be a host, so that a pasted URL is not an empty result.
fn host(text: &str) -> Result<String, ValueError> {
    let inner = text
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(text);
    if let Ok(address) = inner.parse::<std::net::Ipv6Addr>() {
        return Ok(format!("[{address}]"));
    }
    if text.contains('*') {
        return Err(ValueError::new(
            "A colon matches the exact host. For all subdomains, use host~.example.com.",
        ));
    }
    let after_scheme = text.split_once("://").map_or(text, |(_, rest)| rest);
    let name = after_scheme
        .split([':', '/', '?', '#', '\\'])
        .next()
        .unwrap_or_default();
    let is_name = |name: &str| {
        !name.is_empty() && !name.contains(|c: char| c.is_whitespace() || "@[]".contains(c))
    };
    if name == text && is_name(text) {
        return Ok(text.to_owned());
    }
    let error = ValueError::new(
        "Use a host name or address without a scheme, port or path. The port has its own field.",
    );
    Err(if name != text && is_name(name) {
        error.with_fix(format::value_text(name))
    } else {
        error
    })
}

// -----------------------------------------------------------------------------
// Messages
// -----------------------------------------------------------------------------

/// Finds the field that someone probably meant.
fn similar(
    name: &str,
    names: &(impl Iterator<Item = &'static str> + Clone),
) -> Option<&'static str> {
    let name = name.to_ascii_lowercase();
    let find = |wanted: &str| names.clone().find(|known| *known == wanted);
    let other = OTHER_NAMES
        .iter()
        .find(|(other, _)| *other == name)
        .and_then(|(_, field)| find(field));
    let unqualified = name
        .strip_prefix("request.")
        .or_else(|| name.strip_prefix("response."))
        .and_then(find);
    other
        .or(unqualified)
        .or_else(|| nearest(&name, names.clone()))
}

fn suggest(mut problem: Problem, span: Span, text: &str) -> Problem {
    problem.message = format!("{} Did you mean {text}?", problem.message);
    problem.with_fix(span, text)
}

fn wrong_value(error: ValueError, span: Span) -> Problem {
    let problem = Problem::new(ProblemCode::WrongValue, span, error.message);
    match error.fix {
        Some(fix) => problem.with_fix(span, fix),
        None => problem,
    }
}

fn no_case(prefix: Span, message: &str) -> Problem {
    Problem::new(ProblemCode::WrongOperator, prefix, message).with_fix(prefix, "")
}

fn missing_value(head: &Head) -> Problem {
    let span = head.name_span.join(head.operator_span);
    let message = format!("{} needs a value.", head.name);
    let problem = Problem::new(ProblemCode::MissingValue, span, message);
    if Field::from_name(&head.name).is_some() {
        problem.with_fix(span, format!("has:{}", head.name))
    } else {
        problem
    }
}

fn allowed_forms(field: Field) -> String {
    let forms: Vec<_> = field
        .value_type()
        .operators()
        .iter()
        .map(|form| format!("{field}{form}"))
        .collect();
    format!("Use {}.", forms.join(", "))
}

fn wrong_operator(head: &Head, field: Field) -> Problem {
    Problem::new(
        ProblemCode::WrongOperator,
        head.operator_span,
        format!(
            "{field} does not support {}. {}",
            head.operator.symbol(),
            allowed_forms(field)
        ),
    )
}
