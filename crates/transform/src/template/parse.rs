//! The template parser. It reads bytes from left to right and never goes back.

use std::{collections::BTreeMap, ops::Range};

use super::{Piece, TemplateError, TemplateProblem, Variable};
use crate::{ArgValue, Chain, Limits, Path, Registry, StepSpec};

const OPEN: &[u8] = b"{{";
const CLOSE: &[u8] = b"}}";

/// Escapes every `{{`, so that parsing gives back `input` as one literal.
pub(super) fn quote(input: &[u8]) -> Vec<u8> {
    let mut output = Vec::with_capacity(input.len());
    let mut backslashes = 0_usize;
    let mut rest = input;
    while let Some((&byte, after)) = rest.split_first() {
        if rest.starts_with(OPEN) {
            // The backslashes before the braces are already written once. Writing them again
            // doubles them, and one more makes the braces literal.
            output.resize(output.len().saturating_add(backslashes), b'\\');
            output.push(b'\\');
            output.extend_from_slice(OPEN);
            backslashes = 0;
            rest = rest.get(OPEN.len()..).unwrap_or_default();
            continue;
        }
        backslashes = if byte == b'\\' {
            backslashes.saturating_add(1)
        } else {
            0
        };
        output.push(byte);
        rest = after;
    }
    output
}

pub(super) fn pieces(
    text: &[u8],
    registry: &Registry,
    limits: &Limits,
) -> Result<Vec<Piece>, TemplateError> {
    if text.len() > limits.max_input {
        return Err(TemplateError {
            problem: TemplateProblem::TooLarge {
                limit: limits.max_input,
            },
            span: 0..text.len(),
        });
    }
    let mut parser = Parser { text, at: 0 };
    let mut pieces = Vec::new();
    let mut literal = Vec::new();
    let mut backslashes = 0_usize;
    let mut variables = 0_usize;
    while let Some(byte) = parser.peek() {
        if !parser.starts_with(OPEN) {
            backslashes = if byte == b'\\' {
                backslashes.saturating_add(1)
            } else {
                0
            };
            literal.push(byte);
            parser.advance(1);
            continue;
        }
        literal.truncate(literal.len().saturating_sub(backslashes.div_ceil(2)));
        let escaped = backslashes % 2 == 1;
        backslashes = 0;
        if escaped {
            literal.extend_from_slice(OPEN);
            parser.advance(OPEN.len());
            continue;
        }
        if !literal.is_empty() {
            pieces.push(Piece::Literal(std::mem::take(&mut literal)));
        }
        let variable = parser.variable(registry, limits)?;
        variables = variables.saturating_add(1);
        if variables > limits.max_variables {
            return Err(TemplateError {
                problem: TemplateProblem::TooManyVariables {
                    limit: limits.max_variables,
                },
                span: variable.span,
            });
        }
        pieces.push(Piece::Variable(variable));
    }
    if !literal.is_empty() {
        pieces.push(Piece::Literal(literal));
    }
    Ok(pieces)
}

struct Parser<'t> {
    text: &'t [u8],
    at: usize,
}

type Parsed<T> = Result<T, TemplateError>;

impl<'t> Parser<'t> {
    fn rest(&self) -> &'t [u8] {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn starts_with(&self, expected: &[u8]) -> bool {
        self.rest().starts_with(expected)
    }

    fn advance(&mut self, count: usize) {
        self.at = self.at.saturating_add(count).min(self.text.len());
    }

    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.advance(1);
        }
    }

    fn take(&mut self, expected: &[u8]) -> bool {
        let found = self.starts_with(expected);
        if found {
            self.advance(expected.len());
        }
        found
    }

    fn take_while(&mut self, accept: impl Fn(u8) -> bool) -> &'t [u8] {
        let rest = self.rest();
        let length = rest
            .iter()
            .position(|&byte| !accept(byte))
            .unwrap_or(rest.len());
        self.advance(length);
        rest.get(..length).unwrap_or_default()
    }

    /// An error at the current byte, or at `open` when the text ended.
    fn fail<T>(&self, problem: TemplateProblem, open: usize) -> Parsed<T> {
        if self.peek().is_none() {
            return Err(TemplateError {
                problem: TemplateProblem::Unclosed,
                span: open..self.text.len(),
            });
        }
        Err(TemplateError {
            problem,
            span: self.at..self.at.saturating_add(1),
        })
    }

    fn variable(&mut self, registry: &Registry, limits: &Limits) -> Parsed<Variable> {
        let open = self.at;
        self.advance(OPEN.len());
        self.skip_spaces();
        let path = self.path(TemplateProblem::Name, open)?;
        self.skip_spaces();
        let mut default = None;
        if self.take(b"??") {
            self.skip_spaces();
            if self.peek() != Some(b'"') {
                return self.fail(TemplateProblem::Default, open);
            }
            default = Some(self.quoted()?);
            self.skip_spaces();
        }
        let mut steps = Vec::new();
        let mut step_spans = Vec::new();
        while !self.take(CLOSE) {
            if !self.take(b"|") {
                return self.fail(TemplateProblem::Unexpected, open);
            }
            if steps.len() >= limits.max_steps {
                return self.fail(
                    TemplateProblem::Chain(crate::ChainError::TooManySteps {
                        limit: limits.max_steps,
                    }),
                    open,
                );
            }
            self.skip_spaces();
            let start = self.at;
            steps.push(self.step(registry, open)?);
            step_spans.push(start..self.at);
            self.skip_spaces();
        }
        let span = open..self.at;
        let chain = Chain::new(steps, registry, limits).map_err(|error| TemplateError {
            span: failed_step(&error)
                .and_then(|step| step_spans.get(step).cloned())
                .unwrap_or_else(|| span.clone()),
            problem: TemplateProblem::Chain(error),
        })?;
        Ok(Variable {
            path,
            default,
            chain,
            span,
        })
    }

    fn path(&mut self, problem: TemplateProblem, open: usize) -> Parsed<Path> {
        let start = self.at;
        let name = self.take_while(|byte| Path::is_name_byte(byte) || byte == b'.');
        if name.is_empty() {
            return self.fail(problem, open);
        }
        std::str::from_utf8(name)
            .ok()
            .and_then(|name| name.parse().ok())
            .ok_or(TemplateError {
                problem,
                span: start..self.at,
            })
    }

    fn step(&mut self, registry: &Registry, open: usize) -> Parsed<StepSpec> {
        let name = self.take_while(|byte| Path::is_name_byte(byte) || byte == b'.');
        if name.is_empty() {
            return self.fail(TemplateProblem::TransformName, open);
        }
        let name = String::from_utf8_lossy(name).into_owned();
        self.skip_spaces();
        let mut params = BTreeMap::new();
        if self.take(b"(") {
            let names: Vec<&str> = registry
                .get(&name)
                .map(|transform| &transform.definition().params)
                .into_iter()
                .flatten()
                .map(|param| param.name.as_ref())
                .collect();
            // Without a definition the positions mean nothing. The chain reports the unknown name.
            let known = registry.get(&name).is_some();
            self.params(&names, known, &mut params, open)?;
        }
        Ok(StepSpec {
            transform: name,
            params,
        })
    }

    fn params(
        &mut self,
        names: &[&str],
        known: bool,
        params: &mut BTreeMap<String, ArgValue>,
        open: usize,
    ) -> Parsed<()> {
        let mut position = 0_usize;
        let mut by_name = false;
        self.skip_spaces();
        if self.take(b")") {
            return Ok(());
        }
        loop {
            self.skip_spaces();
            let start = self.at;
            let error = |problem, end| TemplateError {
                problem,
                span: start..end,
            };
            let name = if let Some(name) = self.param_name() {
                by_name = true;
                name
            } else if by_name {
                return self.fail(TemplateProblem::PositionalAfterNamed, open);
            } else {
                match names.get(position) {
                    Some(name) => (*name).to_owned(),
                    None if known => return self.fail(TemplateProblem::TooManyParams, open),
                    None => position.to_string(),
                }
            };
            position = position.saturating_add(1);
            let value = self.param_value(open)?;
            if params.contains_key(&name) {
                return Err(error(TemplateProblem::RepeatedParam(name), self.at));
            }
            params.insert(name, value);
            self.skip_spaces();
            if self.take(b")") {
                return Ok(());
            }
            if !self.take(b",") {
                return self.fail(TemplateProblem::Param, open);
            }
        }
    }

    /// Reads `name =`, or nothing when a value follows directly.
    fn param_name(&mut self) -> Option<String> {
        let start = self.at;
        let name = self.take_while(Path::is_name_byte);
        self.skip_spaces();
        if !name.is_empty() && self.take(b"=") {
            self.skip_spaces();
            Some(String::from_utf8_lossy(name).into_owned())
        } else {
            self.at = start;
            None
        }
    }

    fn param_value(&mut self, open: usize) -> Parsed<ArgValue> {
        if self.peek() == Some(b'"') {
            return Ok(ArgValue::Text(self.quoted()?));
        }
        let start = self.at;
        let word = self.take_while(|byte| Path::is_name_byte(byte) || byte == b'.');
        if word.is_empty() {
            return self.fail(TemplateProblem::Param, open);
        }
        let word = String::from_utf8_lossy(word);
        if let Ok(number) = word.parse() {
            return Ok(ArgValue::Integer(number));
        }
        match word.as_ref() {
            "true" => Ok(ArgValue::Switch(true)),
            "false" => Ok(ArgValue::Switch(false)),
            _ => word
                .parse()
                .map(ArgValue::Variable)
                .map_err(|_| TemplateError {
                    problem: TemplateProblem::Param,
                    span: start..self.at,
                }),
        }
    }

    /// Reads text in double quotes. The caller has seen the opening quote.
    fn quoted(&mut self) -> Parsed<Vec<u8>> {
        let start = self.at;
        self.advance(1);
        let mut text = Vec::new();
        loop {
            let at = self.at;
            let Some(byte) = self.peek().filter(|byte| !matches!(byte, b'\r' | b'\n')) else {
                return Err(TemplateError {
                    problem: TemplateProblem::UnclosedText,
                    span: start..at,
                });
            };
            self.advance(1);
            match byte {
                b'"' => return Ok(text),
                b'\\' => {
                    let escaped = self.escape().ok_or(TemplateError {
                        problem: TemplateProblem::Escape,
                        span: escape_span(at, self.text.len()),
                    })?;
                    text.push(escaped);
                }
                other => text.push(other),
            }
        }
    }

    fn escape(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.advance(1);
        Some(match byte {
            b'"' | b'\\' => byte,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'x' => {
                let digits = self.rest().get(..2)?;
                if !digits.iter().all(u8::is_ascii_hexdigit) {
                    return None;
                }
                let value = u8::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()?;
                self.advance(2);
                value
            }
            _ => return None,
        })
    }
}

fn escape_span(at: usize, end: usize) -> Range<usize> {
    at..at.saturating_add(2).min(end)
}

fn failed_step(error: &crate::ChainError) -> Option<usize> {
    use crate::ChainError as E;
    match error {
        E::UnknownTransform { step, .. }
        | E::UnknownParam { step, .. }
        | E::MissingParam { step, .. }
        | E::InvalidParam { step, .. } => Some(*step),
        E::TooManySteps { .. } | E::Unreadable { .. } | E::Version { .. } => None,
    }
}
