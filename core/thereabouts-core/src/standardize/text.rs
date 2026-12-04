//! Python's text semantics, as the rules were written and measured against them:
//! `str.split`/`strip` whitespace, `str.isdigit`, `\d`, `str.isupper`/`isalpha`
//! and the `norm` fold (NFKD, combining marks dropped, `lower`, `ß`, `[^\w\s]`).
use super::unicode_data::{DECIMAL_ZEROS, DIGITS, LATIN_OR_CYRILLIC_LETTERS};
use regex::Regex;
use std::sync::LazyLock;
use unicode_normalization::{UnicodeNormalization, char::canonical_combining_class};

#[allow(clippy::unwrap_used)] // Constant patterns, checked by the tests.
fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}
/// Python's `\w` and `\s` complement: one space per character.
static NON_WORD: LazyLock<Regex> = LazyLock::new(|| regex(r"[^\p{L}\p{N}_\s\x1C-\x1F]"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| regex(r"[\s\x1C-\x1F]+"));
static LETTER: LazyLock<Regex> = LazyLock::new(|| regex(r"\p{L}"));
static TITLE: LazyLock<Regex> = LazyLock::new(|| regex(r"\p{Lt}"));
static ALPHA: LazyLock<Regex> = LazyLock::new(|| regex(r"^\p{L}+$"));

fn in_ranges(c: char, ranges: &[(u32, u32)]) -> bool {
    let c = u32::from(c);
    ranges
        .binary_search_by(|&(a, b)| {
            if b < c {
                std::cmp::Ordering::Less
            } else if a > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}
/// Python's `str.isspace` for one character.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1C}'..='\u{1F}').contains(&c)
}
/// Python's `str.isdigit` for one character.
pub(crate) fn is_digit(c: char) -> bool {
    in_ranges(c, DIGITS)
}
/// The value of a Python `\d` character (a Unicode decimal digit).
pub(crate) fn decimal(c: char) -> Option<u32> {
    let c = u32::from(c);
    let i = DECIMAL_ZEROS.partition_point(|&z| z <= c);
    let zero = *DECIMAL_ZEROS.get(i.checked_sub(1)?)?;
    (c - zero < 10).then_some(c - zero)
}
/// `str.strip()`.
pub(crate) fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}
/// `str.strip(chars)`.
pub(crate) fn strip_chars<'a>(s: &'a str, chars: &str) -> &'a str {
    s.trim_matches(|c| chars.contains(c))
}
/// `str.split()`.
pub(crate) fn split(s: &str) -> Vec<&str> {
    s.split(is_space).filter(|t| !t.is_empty()).collect()
}
/// `str.isupper()`.
pub(crate) fn is_upper(s: &str) -> bool {
    !s.chars().any(char::is_lowercase) && !TITLE.is_match(s) && s.chars().any(char::is_uppercase)
}
/// `str.isalpha()`.
pub(crate) fn is_alpha(s: &str) -> bool {
    ALPHA.is_match(s)
}
/// The first `n` characters, as Python's `s[:n]`.
pub(crate) fn head(s: &str, n: usize) -> &str {
    s.char_indices()
        .nth(n)
        .and_then(|(i, _)| s.get(..i))
        .unwrap_or(s)
}
/// The text before the first `-`, as Python's `s.split("-")[0]`.
pub(crate) fn before_dash(s: &str) -> &str {
    s.split('-').next().unwrap_or(s)
}
/// Python's `len(s)`.
pub(crate) fn len(s: &str) -> usize {
    s.chars().count()
}

/// Fold accents and case and turn punctuation into spaces.
pub(crate) fn norm(text: Option<&str>) -> String {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return String::new();
    };
    let folded: String = text
        .nfkd()
        .filter(|c| canonical_combining_class(*c) == 0)
        .collect::<String>()
        .to_lowercase()
        .replace('ß', "ss");
    let words = NON_WORD.replace_all(&folded, " ");
    SPACES.replace_all(&words, " ").trim_matches(' ').to_owned()
}
/// `norm` of a present string.
pub(crate) fn n(text: &str) -> String {
    norm(Some(text))
}

/// True when the text has a letter outside the Latin and Cyrillic scripts (by
/// Unicode name, as `unicodedata.name` reads it).
pub(crate) fn ranked_script(text: &str) -> bool {
    LETTER.find_iter(text).any(|m| {
        m.as_str()
            .chars()
            .any(|c| !in_ranges(c, LATIN_OR_CYRILLIC_LETTERS))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn python_folds() {
        assert_eq!(n("  São-Paulo,  Brasil! "), "sao paulo brasil");
        assert_eq!(n("Straße"), "strasse");
        assert_eq!(n("İstanbul"), "istanbul");
        assert_eq!(n("ΟΔΟΣ"), "\u{3bf}\u{3b4}\u{3bf}\u{3c2}");
        assert_eq!(n("बेंगलुरु"), "ब गल र");
        assert_eq!(n("Ⅻ Rome m² ＴＯＫＹＯ ﬀ"), "xii rome m2 tokyo ff");
        assert!(ranked_script("東京") && ranked_script("ª") && ranked_script("ＴＯＫＹＯ"));
        assert!(!ranked_script("Москва Zürich ﬀ"));
        assert_eq!(decimal('٣'), Some(3));
        assert!(is_digit('²') && !is_digit('½'));
        assert!(is_upper("NSW") && !is_upper("Nsw") && is_alpha("NSW") && !is_alpha("N1"));
        assert_eq!(split(" a\u{1C}b  c "), ["a", "b", "c"]);
        assert_eq!(head("ab", 2), "ab");
        assert_eq!(head("ébc", 2), "éb");
    }
}
