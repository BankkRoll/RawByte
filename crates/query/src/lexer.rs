//! Splits query text into tokens and reports mistakes in spelling, such as an open quote.
//!
//! The text after an operator follows other rules than the start of a term: `path:/a-b=c` holds
//! one value, while `-` at the start of a term means "not". The lexer knows which of the two it is
//! reading, so the parser only sees clear tokens. It always reaches the end of the text.

use crate::{
    format,
    problem::{Problem, ProblemCode},
    span::Span,
};

/// The smallest parts of a query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TokenKind {
    /// `(` around terms.
    Open,
    /// `)` around terms.
    Close,
    /// `-` before a term.
    Minus,
    /// `cs:` before a term.
    CaseSensitive,
    /// `and`
    And,
    /// `or`
    Or,
    /// Text to search for.
    Word(String),
    /// A field name. An operator always follows.
    Name(String),
    /// What stands between a field and its value.
    Operator(Operator),
    /// A value, already unescaped.
    Value { text: String, quoted: bool },
    /// A regular expression as written, with its position inside the token.
    Regex { source: Span, flags: Span },
    /// `(` that starts a list of values.
    ListOpen,
    /// `,` between list values.
    Comma,
    /// `)` that ends a list of values. Its span is empty when it is missing.
    ListClose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operator {
    Colon,
    Tilde,
    Equals,
    Less,
    AtMost,
    Greater,
    AtLeast,
}

impl Operator {
    pub(crate) const fn symbol(self) -> &'static str {
        match self {
            Self::Colon => ":",
            Self::Tilde => "~",
            Self::Equals => "=",
            Self::Less => "<",
            Self::AtMost => "<=",
            Self::Greater => ">",
            Self::AtLeast => ">=",
        }
    }

    /// Reads the operator at the start of the text.
    fn read(text: &str) -> Option<Self> {
        // Longer operators come first.
        [
            Self::AtMost,
            Self::AtLeast,
            Self::Colon,
            Self::Tilde,
            Self::Equals,
            Self::Less,
            Self::Greater,
        ]
        .into_iter()
        .find(|operator| text.starts_with(operator.symbol()))
    }

    const fn allows_spaces(self) -> bool {
        !matches!(self, Self::Colon | Self::Tilde)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Token {
    pub(crate) kind: TokenKind,
    pub(crate) span: Span,
}

/// Reads the whole text.
pub(crate) fn tokenize(text: &str) -> (Vec<Token>, Vec<Problem>) {
    let mut lexer = Lexer {
        text,
        at: 0,
        tokens: Vec::new(),
        problems: Vec::new(),
    };
    while lexer.skip_spaces() {
        lexer.term();
    }
    (lexer.tokens, lexer.problems)
}

pub(crate) fn is_name_start(char: char) -> bool {
    char.is_ascii_alphabetic() || char == '_'
}

pub(crate) fn is_name_char(char: char) -> bool {
    char.is_ascii_alphanumeric() || matches!(char, '_' | '.' | '-')
}

pub(crate) fn ends_text(char: char) -> bool {
    char.is_whitespace() || matches!(char, '(' | ')' | '"')
}

struct Lexer<'a> {
    text: &'a str,
    at: usize,
    tokens: Vec<Token>,
    problems: Vec<Problem>,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// Position after the leading characters that satisfy the condition.
    fn end_of(&self, accept: impl Fn(char) -> bool) -> usize {
        let rest = self.rest();
        let length = rest.find(|c| !accept(c)).unwrap_or(rest.len());
        self.at.saturating_add(length)
    }

    fn since(&self, start: usize) -> Span {
        Span::new(start, self.at)
    }

    /// Moves past spaces and tells whether any text is left.
    fn skip_spaces(&mut self) -> bool {
        self.at = self.end_of(char::is_whitespace);
        self.at < self.text.len()
    }

    /// Moves past a prefix that is known to be there.
    fn skip(&mut self, prefix: &str) {
        self.at = self.at.saturating_add(prefix.len()).min(self.text.len());
    }

    /// Adds a token that starts at `start` and ends at the current position.
    fn push(&mut self, kind: TokenKind, start: usize) {
        let span = self.since(start);
        self.tokens.push(Token { kind, span });
    }

    fn symbol(&mut self, symbol: &str, kind: TokenKind) {
        let start = self.at;
        self.skip(symbol);
        self.push(kind, start);
    }

    /// Reads one token at the start of a term, or a whole field term.
    fn term(&mut self) {
        let start = self.at;
        match self.peek() {
            Some('(') => self.symbol("(", TokenKind::Open),
            Some(')') => self.symbol(")", TokenKind::Close),
            Some('-') => self.minus(),
            Some('"') => {
                let text = self.quoted();
                self.push(TokenKind::Word(text), start);
                self.expect_space();
            }
            Some(quote) if closing_quote(quote).is_some() => {
                let text = self.foreign_quote(quote);
                self.push(TokenKind::Word(text), start);
            }
            Some('!') if !matches!(self.rest().chars().nth(1), None | Some('!' | '=')) => {
                self.skip("!");
                let span = self.since(start);
                self.problems.push(
                    Problem::new(ProblemCode::Unsupported, span, "Write - to exclude a term.")
                        .with_fix(span, "-"),
                );
                self.push(TokenKind::Minus, start);
            }
            Some(_) if self.rest().starts_with("!=") || Operator::read(self.rest()).is_some() => {
                self.stray_operator();
            }
            Some(first) if is_name_start(first) && self.field() => {}
            _ => self.bare_word(),
        }
    }

    fn minus(&mut self) {
        let start = self.at;
        self.skip("-");
        if self
            .peek()
            .is_none_or(|next| next.is_whitespace() || next == ')')
        {
            let span = self.since(start);
            self.problems.push(
                Problem::new(
                    ProblemCode::MissingTerm,
                    span,
                    "A minus sign must touch the term it excludes. To search for it, use quotes.",
                )
                .with_fix(span, "\"-\""),
            );
            self.push(TokenKind::Word("-".into()), start);
        } else {
            self.push(TokenKind::Minus, start);
        }
    }

    /// Reads a field name with its operator and value. Leaves the position alone and returns false
    /// when no operator follows the name.
    fn field(&mut self) -> bool {
        let start = self.at;
        let name_span = Span::new(start, self.end_of(is_name_char));
        let name = name_span.slice(self.text);
        self.at = name_span.end;
        if name.eq_ignore_ascii_case("cs") && self.peek() == Some(':') {
            self.skip(":");
            self.push(TokenKind::CaseSensitive, start);
            return true;
        }

        self.skip_spaces();
        let has_space = self.at > name_span.end;
        let operator_start = self.at;
        let is_not_equal = self.rest().starts_with("!=");
        let operator = if is_not_equal {
            Some(Operator::Equals)
        } else {
            Operator::read(self.rest())
        };
        let Some(operator) = operator else {
            self.at = start;
            return false;
        };
        self.tokens.push(Token {
            kind: TokenKind::Name(name.to_owned()),
            span: name_span,
        });
        self.skip(if is_not_equal {
            "!="
        } else {
            operator.symbol()
        });
        self.push(TokenKind::Operator(operator), operator_start);

        let operator_end = self.at;
        self.skip_spaces();
        let value_start = self.at;
        if is_not_equal {
            self.problems.push(
                Problem::new(
                    ProblemCode::Unsupported,
                    Span::new(operator_start, operator_end),
                    "Write a minus sign before the field to exclude a value.",
                )
                .with_fix(Span::new(start, value_start), format!("-{name}:")),
            );
        } else if !operator.allows_spaces() {
            let has_value = self.peek().is_some_and(|next| next != ')');
            if has_space || (value_start > operator_end && has_value) {
                let symbol = operator.symbol();
                self.problems.push(
                    Problem::new(
                        ProblemCode::Spacing,
                        Span::new(name_span.end, value_start),
                        format!("Remove the space around {symbol}."),
                    )
                    .with_fix(Span::new(name_span.end, value_start), symbol),
                );
            }
        }
        self.value(operator);
        true
    }

    fn value(&mut self, operator: Operator) {
        let start = self.at;
        match self.peek() {
            // The parser reports the missing value, because it knows the field.
            None | Some(')') => {}
            Some('(') => self.list(),
            Some('/') if operator == Operator::Equals => self.regex(),
            Some('"') => {
                let text = self.quoted();
                self.push(TokenKind::Value { text, quoted: true }, start);
                self.expect_space();
            }
            Some(quote) if closing_quote(quote).is_some() => {
                let text = self.foreign_quote(quote);
                self.push(TokenKind::Value { text, quoted: true }, start);
            }
            Some(_) => {
                self.at = self.end_of(|c| !ends_text(c));
                if self.peek() == Some('(') {
                    self.skip_balanced();
                    self.needs_quotes(self.since(start), "parentheses");
                }
                let text = self.since(start).slice(self.text).to_owned();
                self.push(
                    TokenKind::Value {
                        text,
                        quoted: false,
                    },
                    start,
                );
                self.expect_quote_after_space();
            }
        }
    }

    /// Moves to the next space or unmatched closing parenthesis.
    fn skip_balanced(&mut self) {
        let mut open = 0_usize;
        while let Some(next) = self.peek() {
            match next {
                '(' => open = open.saturating_add(1),
                ')' => match open.checked_sub(1) {
                    Some(left) => open = left,
                    None => return,
                },
                _ if ends_text(next) => return,
                _ => {}
            }
            self.at = self.at.saturating_add(next.len_utf8());
        }
    }

    fn needs_quotes(&mut self, span: Span, what: &str) {
        self.problems.push(
            Problem::new(
                ProblemCode::Unsupported,
                span,
                format!("Put text with {what} in quotes."),
            )
            .with_fix(span, format::quoted(span.slice(self.text))),
        );
    }

    fn list(&mut self) {
        let open = self.at;
        self.symbol("(", TokenKind::ListOpen);
        while self.skip_spaces() {
            let start = self.at;
            match self.peek() {
                Some(')') => {
                    self.symbol(")", TokenKind::ListClose);
                    return;
                }
                Some(',') => self.symbol(",", TokenKind::Comma),
                Some('"') => {
                    let text = self.quoted();
                    self.push(TokenKind::Value { text, quoted: true }, start);
                }
                Some(quote) if closing_quote(quote).is_some() => {
                    let text = self.foreign_quote(quote);
                    self.push(TokenKind::Value { text, quoted: true }, start);
                }
                _ => {
                    self.at = self.end_of(|c| c != ',' && !ends_text(c));
                    if self.peek() == Some('(') {
                        self.skip_balanced();
                        self.needs_quotes(self.since(start), "parentheses");
                    }
                    let text = self.since(start).slice(self.text).to_owned();
                    self.push(
                        TokenKind::Value {
                            text,
                            quoted: false,
                        },
                        start,
                    );
                }
            }
        }
        let end = Span::new(self.at, self.at);
        self.problems.push(
            Problem::new(
                ProblemCode::Unclosed,
                Span::new(open, open.saturating_add(1)),
                "This list is never closed.",
            )
            .with_fix(end, ")"),
        );
        self.push(TokenKind::ListClose, self.at);
    }

    /// Reads quoted text. Without a closing quote it runs to the end.
    fn quoted(&mut self) -> String {
        let start = self.at;
        self.skip("\"");
        let mut text = String::new();
        while let Some(next) = self.peek() {
            match next {
                '"' => {
                    self.skip("\"");
                    return text;
                }
                '\\' => self.escape(&mut text),
                _ => {
                    text.push(next);
                    self.at = self.at.saturating_add(next.len_utf8());
                }
            }
        }
        self.problems.push(
            Problem::new(
                ProblemCode::Unclosed,
                Span::new(start, start.saturating_add(1)),
                "This quote is never closed.",
            )
            .with_fix(Span::new(self.at, self.at), "\""),
        );
        text
    }

    fn escape(&mut self, text: &mut String) {
        let start = self.at;
        self.skip("\\");
        let Some(next) = self.peek() else {
            // The open quote is already a problem of its own.
            return;
        };
        self.at = self.at.saturating_add(next.len_utf8());
        let char = match next {
            '"' | '\\' => Some(next),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'u' => self.code_point(),
            _ => None,
        };
        if let Some(char) = char {
            text.push(char);
        } else {
            let span = self.since(start);
            self.problems.push(
                Problem::new(
                    ProblemCode::BadEscape,
                    span,
                    "Use \\\\ for a backslash. Other escapes are \\\", \\n, \\r, \\t and \\u{...}.",
                )
                .with_fix(Span::new(start, start), "\\"),
            );
        }
    }

    /// Reads `{1f600}`.
    fn code_point(&mut self) -> Option<char> {
        let (digits, _) = self.rest().strip_prefix('{')?.split_once('}')?;
        // Without this check a leading plus sign would be accepted.
        if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let char = char::from_u32(u32::from_str_radix(digits, 16).ok()?)?;
        self.at = self.at.saturating_add(digits.len()).saturating_add(2);
        Some(char)
    }

    /// Reads text in single or curly quotes, which only look like quotes to people.
    fn foreign_quote(&mut self, quote: char) -> String {
        let start = self.at;
        self.at = self.at.saturating_add(quote.len_utf8());
        let close = closing_quote(quote).unwrap_or(quote);
        let text = if let Some((text, _)) = self.rest().split_once(close) {
            self.at = self
                .at
                .saturating_add(text.len())
                .saturating_add(close.len_utf8());
            text
        } else {
            self.at = self.end_of(|c| !ends_text(c));
            self.since(start).slice(self.text)
        };
        let span = self.since(start);
        self.problems.push(
            Problem::new(
                ProblemCode::Unsupported,
                span,
                "Use double quotes around text.",
            )
            .with_fix(span, format::quoted(text)),
        );
        text.to_owned()
    }

    fn regex(&mut self) {
        let start = self.at;
        self.skip("/");
        let source_start = self.at;
        let mut is_escaped = false;
        let close = self.rest().find(|c| {
            let closes = c == '/' && !is_escaped;
            is_escaped = c == '\\' && !is_escaped;
            closes
        });
        let (source, flags) = if let Some(length) = close {
            self.at = self.at.saturating_add(length);
            let source = self.since(source_start);
            self.skip("/");
            let flags_start = self.at;
            self.at = self.end_of(|c| !ends_text(c));
            (source, self.since(flags_start))
        } else {
            self.at = self.end_of(|c| !ends_text(c));
            let end = Span::new(self.at, self.at);
            self.problems.push(
                Problem::new(
                    ProblemCode::Unclosed,
                    Span::new(start, source_start),
                    "This regular expression needs a closing slash. For plain text, use : or ~.",
                )
                .with_fix(end, "/"),
            );
            (self.since(source_start), end)
        };
        self.push(TokenKind::Regex { source, flags }, start);
        self.expect_quote_after_space();
    }

    fn stray_operator(&mut self) {
        let start = self.at;
        let end = self.end_of(|c| matches!(c, ':' | '~' | '=' | '<' | '>' | '!'));
        self.at = self.end_of(|c| !ends_text(c));
        let span = self.since(start);
        let text = span.slice(self.text);
        self.problems.push(
            Problem::new(
                ProblemCode::MissingField,
                Span::new(start, end),
                "An operator needs a field before it. To search for this text, use quotes.",
            )
            .with_fix(span, format::quoted(text)),
        );
        self.push(TokenKind::Word(text.to_owned()), start);
    }

    fn bare_word(&mut self) {
        let start = self.at;
        self.at = self.end_of(|c| !ends_text(c));
        let span = self.since(start);
        let text = span.slice(self.text);
        let lower = text.to_ascii_lowercase();
        let (kind, instead) = match lower.as_str() {
            "and" => (TokenKind::And, None),
            "or" => (TokenKind::Or, None),
            "&&" => (TokenKind::And, Some("and")),
            "||" => (TokenKind::Or, Some("or")),
            _ => (TokenKind::Word(text.to_owned()), None),
        };
        if let Some(instead) = instead {
            self.problems.push(
                Problem::new(ProblemCode::Unsupported, span, format!("Write {instead}."))
                    .with_fix(span, instead),
            );
        } else if lower == "not" {
            let next = Span::new(start, self.end_of(char::is_whitespace));
            let problem = Problem::new(
                ProblemCode::Unsupported,
                span,
                "Write - before a term to exclude it. To search for the word, use quotes.",
            );
            self.problems.push(if next.end == self.text.len() {
                problem.with_fix(span, "\"not\"")
            } else {
                problem.with_fix(next, "-")
            });
        }
        self.push(kind, start);
        self.expect_quote_after_space();
    }

    /// After a closing quote: `"a"b` could mean one text or two.
    fn expect_space(&mut self) {
        if self.peek().is_some_and(|c| c == '"' || !ends_text(c)) {
            self.missing_space("Put a space after the closing quote.");
        }
    }

    /// After unquoted text: `a"b"` could mean one text or two.
    fn expect_quote_after_space(&mut self) {
        if self.peek() == Some('"') {
            self.missing_space("Put a space before the quote, or quote the whole text.");
        }
    }

    fn missing_space(&mut self, message: &str) {
        let next = self.peek().map_or(0, char::len_utf8);
        self.problems.push(
            Problem::new(
                ProblemCode::Spacing,
                Span::new(self.at, self.at.saturating_add(next)),
                message,
            )
            .with_fix(Span::new(self.at, self.at), " "),
        );
    }
}

const fn closing_quote(quote: char) -> Option<char> {
    match quote {
        '\'' => Some('\''),
        '\u{2018}' => Some('\u{2019}'),
        '\u{201c}' => Some('\u{201d}'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Operator, TokenKind, tokenize};
    use crate::span::Span;

    fn kinds(text: &str) -> Vec<TokenKind> {
        let (tokens, problems) = tokenize(text);
        assert_eq!(problems, [], "{text}");
        tokens.into_iter().map(|token| token.kind).collect()
    }

    fn value(text: &str) -> TokenKind {
        TokenKind::Value {
            text: text.into(),
            quoted: false,
        }
    }

    #[test]
    fn values_keep_special_characters() {
        for text in [
            "/api/v1", "api/v1", "a:b=c~d", "-x", "a,b", "[::1]:80", "a<b>c", "it's",
        ] {
            let tokens = kinds(&format!("path:{text}"));
            assert_eq!(tokens.last(), Some(&value(text)));
            assert_eq!(tokens.len(), 3, "{text}");
        }
    }

    #[test]
    fn a_name_needs_an_operator() {
        assert_eq!(
            kinds("foo-bar.baz"),
            [TokenKind::Word("foo-bar.baz".into())]
        );
        assert_eq!(
            kinds("user@x.com:80"),
            [TokenKind::Word("user@x.com:80".into())]
        );
        assert_eq!(
            kinds("size >= 5"),
            [
                TokenKind::Name("size".into()),
                TokenKind::Operator(Operator::AtLeast),
                value("5")
            ]
        );
    }

    #[test]
    fn escapes_are_resolved() {
        assert_eq!(
            kinds(r#""a\"b\\c\n\r\t\u{e9}\u{1F600}""#),
            [TokenKind::Word("a\"b\\c\n\r\té😀".into())]
        );
        for text in [
            r#""\x""#,
            r#""\u{}""#,
            r#""\u{d800}""#,
            r#""\u{+41}""#,
            r#""\u41""#,
            r#""\é""#,
        ] {
            assert_eq!(tokenize(text).1.len(), 1, "{text}");
        }
    }

    #[test]
    fn a_regex_ends_at_the_first_plain_slash() {
        assert_eq!(
            kinds(r"body=/a\/(b c)\\/i x").get(2),
            Some(&TokenKind::Regex {
                source: Span::new(6, 16),
                flags: Span::new(17, 18)
            })
        );
    }
}
