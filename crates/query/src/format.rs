//! Writes a tree as query text.
//!
//! The text always parses to an equal tree. It uses the shortest usual form: `and` becomes a
//! space, and parentheses stay only where they change the meaning.

use std::fmt::{self, Write};

use crate::{
    field::{Field, ValueType},
    lexer::ends_text,
    pattern::Pattern,
    tree::{Case, Choice, Comparison, Expr, FieldTest, Query, QueryTree, Test},
    value::Value,
};

impl fmt::Display for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_tree(f, self)
    }
}

/// Formats a tree that may be invalid. The caller bounds its depth.
pub(crate) fn tree(tree: &QueryTree) -> String {
    let mut text = String::new();
    // Writing to a string cannot fail.
    let _ = write_tree(&mut text, tree);
    text
}

fn write_tree(f: &mut impl Write, tree: &QueryTree) -> fmt::Result {
    let mut separator = "";
    if let Some(filter) = &tree.filter {
        write_expr(f, &filter.value)?;
        separator = " ";
    }
    for key in &tree.sort {
        let sign = if key.value.descending { "-" } else { "" };
        write!(f, "{separator}sort:{sign}{}", key.value.field)?;
        separator = " ";
    }
    if let Some(limit) = &tree.limit {
        write!(f, "{separator}limit:{}", limit.value)?;
    }
    Ok(())
}

fn write_expr(f: &mut impl Write, expr: &Expr) -> fmt::Result {
    match expr {
        Expr::And(parts) => {
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    f.write_char(' ')?;
                }
                let is_group = matches!(part.value, Expr::And(_) | Expr::Or(_));
                write_part(f, &part.value, is_group)?;
            }
            Ok(())
        }
        Expr::Or(parts) => {
            for (index, part) in parts.iter().enumerate() {
                if index > 0 {
                    f.write_str(" or ")?;
                }
                write_part(f, &part.value, matches!(part.value, Expr::Or(_)))?;
            }
            Ok(())
        }
        Expr::Not(part) => {
            f.write_char('-')?;
            let is_group = matches!(part.value, Expr::And(_) | Expr::Or(_));
            write_part(f, &part.value, is_group)
        }
        Expr::Word(word) => {
            write_case(f, word.case)?;
            if is_bare_word(&word.text) {
                f.write_str(&word.text)
            } else {
                f.write_str(&quoted(&word.text))
            }
        }
        Expr::Field(test) => write_field(f, test),
    }
}

fn write_part(f: &mut impl Write, expr: &Expr, is_group: bool) -> fmt::Result {
    if is_group {
        f.write_char('(')?;
        write_expr(f, expr)?;
        f.write_char(')')
    } else {
        write_expr(f, expr)
    }
}

fn write_case(f: &mut impl Write, case: Case) -> fmt::Result {
    match case {
        Case::Ignore => Ok(()),
        Case::Sensitive => f.write_str("cs:"),
    }
}

fn write_field(f: &mut impl Write, term: &FieldTest) -> fmt::Result {
    let field = term.field.value;
    write_case(f, term.case)?;
    match (&term.test.value, field) {
        (Test::Exists, _) => write!(f, "has:{field}"),
        (Test::Compare(Comparison::AtLeast, value), Field::Time) => {
            f.write_str("since:")?;
            write_value(f, field, value)
        }
        (Test::Compare(Comparison::Greater, value), Field::Time) => {
            f.write_str("after:")?;
            write_value(f, field, value)
        }
        (Test::Is(choice), _) => {
            write!(f, "{field}:")?;
            write_choice(f, field, choice)
        }
        (Test::OneOf(choices), _) => {
            write!(f, "{field}:(")?;
            for (index, choice) in choices.iter().enumerate() {
                if index > 0 {
                    f.write_char(',')?;
                }
                write_choice(f, field, &choice.value)?;
            }
            f.write_char(')')
        }
        (Test::Contains(text), _) => {
            write!(f, "{field}~")?;
            write_text(f, text)
        }
        (Test::Matches(pattern), _) => {
            write!(f, "{field}=")?;
            write_pattern(f, pattern)
        }
        (Test::Compare(comparison, value), _) => {
            write!(f, "{field}{}", comparison.symbol())?;
            write_value(f, field, value)
        }
        (Test::CompareField(comparison, other), _) => {
            write!(f, "{field} {} {}", comparison.symbol(), other.value)
        }
    }
}

fn write_choice(f: &mut impl Write, field: Field, choice: &Choice) -> fmt::Result {
    match choice {
        Choice::Exact(value) => write_value(f, field, value),
        Choice::Between(Value::Number(from), Value::Number(to))
            if field == Field::Status
                && from.is_multiple_of(100)
                && (100..1000).contains(from)
                && from.checked_add(99) == Some(*to) =>
        {
            write!(f, "{}xx", from / 100)
        }
        Choice::Between(from, to) => {
            write_value(f, field, from)?;
            f.write_str("..")?;
            write_value(f, field, to)
        }
    }
}

fn write_value(f: &mut impl Write, field: Field, value: &Value) -> fmt::Result {
    match value {
        Value::Text(text) => write_text(f, text),
        Value::Pair { name, value: None } => write_text(f, name),
        Value::Pair {
            name,
            value: Some(value),
        } => match field.value_type() {
            ValueType::Pair('=') => write_text(f, &format!("{name}={value}")),
            _ => write_text(f, &format!("{name}: {value}")),
        },
        Value::Number(number) => write!(f, "{number}"),
        Value::Size(bytes) => crate::value::write_size(f, *bytes),
        Value::Duration(millis) => crate::value::write_duration(f, *millis),
        Value::Time(moment) => moment.write(f),
        Value::Network(network) => write!(f, "{network}"),
    }
}

fn write_pattern(f: &mut impl Write, pattern: &Pattern) -> fmt::Result {
    f.write_char('/')?;
    let mut is_escaped = false;
    for char in pattern.source.chars() {
        if char == '/' && !is_escaped {
            f.write_char('\\')?;
        }
        is_escaped = char == '\\' && !is_escaped;
        f.write_char(char)?;
    }
    f.write_char('/')?;
    for (flag, is_set) in [
        ('i', pattern.ignore_case),
        ('m', pattern.multi_line),
        ('s', pattern.dot_all),
    ] {
        if is_set {
            f.write_char(flag)?;
        }
    }
    Ok(())
}

/// Writes a value, with quotes when it needs them.
fn write_text(f: &mut impl Write, text: &str) -> fmt::Result {
    if is_bare_value(text) {
        f.write_str(text)
    } else {
        f.write_str(&quoted(text))
    }
}

/// Text as it stands after an operator, with quotes when it needs them.
pub(crate) fn value_text(text: &str) -> String {
    let mut written = String::new();
    let _ = write_text(&mut written, text);
    written
}

fn is_bare_value(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| !ends_text(c) && (c.is_alphanumeric() || "-_./@%+*?&:=#$;[]{}!|^".contains(c)))
}

fn is_bare_word(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && !["and", "or", "not"]
            .iter()
            .any(|word| word.eq_ignore_ascii_case(text))
        && text
            .chars()
            .all(|c| !ends_text(c) && (c.is_alphanumeric() || "-_./@%+*?#$;".contains(c)))
}

/// Text in double quotes with escapes.
pub(crate) fn quoted(text: &str) -> String {
    let mut written = String::with_capacity(text.len().saturating_add(2));
    written.push('"');
    for char in text.chars() {
        match char {
            '"' => written.push_str("\\\""),
            '\\' => written.push_str("\\\\"),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            '\t' => written.push_str("\\t"),
            // SECURITY: invisible direction marks could make a saved query read differently from
            // what it does, so they are always shown as escapes.
            _ if char.is_control() || is_direction_mark(char) => {
                let _ = write!(written, "\\u{{{:x}}}", u32::from(char));
            }
            _ => written.push(char),
        }
    }
    written.push('"');
    written
}

const fn is_direction_mark(char: char) -> bool {
    matches!(char, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}
