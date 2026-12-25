//! Finds the name someone probably meant.

/// Longest name worth comparing. The comparison is quadratic.
const MAX_LENGTH: usize = 40;

/// Picks the closest candidate, or nothing when none is close.
///
/// A candidate that starts with the typed text wins over a misspelling, so `stat` finds `status`.
pub(crate) fn nearest<'a>(
    typed: &str,
    candidates: impl Iterator<Item = &'a str> + Clone,
) -> Option<&'a str> {
    let typed = typed.to_lowercase();
    let length = typed.chars().count();
    if !(2..=MAX_LENGTH).contains(&length) {
        return None;
    }
    if length >= 3 {
        let start = candidates
            .clone()
            .filter(|name| name.starts_with(&typed))
            .min_by_key(|name| name.len());
        if start.is_some() {
            return start;
        }
    }
    let allowed = (length / 3).max(1);
    candidates
        .map(|name| (distance(&typed, name), name))
        .filter(|(distance, _)| *distance <= allowed)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, name)| name)
}

/// Fewest insertions, removals, replacements and swaps of neighbors that turn one text into the
/// other. Keeps three rows, so it takes `a * b` steps and `b` memory.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut before_last: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    let mut previous_char = None;
    for (row, a_char) in a.chars().enumerate() {
        let mut left = row.saturating_add(1);
        let mut current = vec![left];
        for (column, b_char) in b.iter().enumerate() {
            let at = |row: &[usize], column: usize| row.get(column).copied().unwrap_or(usize::MAX);
            let next = column.saturating_add(1);
            let replaced = at(&last, column).saturating_add(usize::from(a_char != *b_char));
            let mut best = replaced
                .min(left.saturating_add(1))
                .min(at(&last, next).saturating_add(1));
            if let Some(two_back) = column.checked_sub(1)
                && previous_char == Some(*b_char)
                && b.get(two_back) == Some(&a_char)
            {
                best = best.min(at(&before_last, two_back).saturating_add(1));
            }
            current.push(best);
            left = best;
        }
        previous_char = Some(a_char);
        before_last = std::mem::replace(&mut last, current);
    }
    last.last().copied().unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::{distance, nearest};

    #[test]
    fn counts_edits() {
        for (a, b, edits) in [
            ("", "abc", 3),
            ("abc", "", 3),
            ("status", "status", 0),
            ("statsu", "status", 1),
            ("kitten", "sitting", 3),
        ] {
            assert_eq!(distance(a, b), edits, "{a} {b}");
        }
    }

    #[test]
    fn suggests_only_close_names() {
        let names = ["status", "host", "response.status"];
        let find = |typed| nearest(typed, names.iter().copied());
        assert_eq!(find("stat"), Some("status"));
        assert_eq!(find("STATSU"), Some("status"));
        assert_eq!(find("hsot"), Some("host"));
        assert_eq!(find("banana"), None);
        assert_eq!(find("x"), None);
        assert_eq!(find(&"status".repeat(50)), None);
    }
}
