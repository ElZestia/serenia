//! Token ranges for coloring JSON text. Lenient: half-typed JSON just gets fewer tokens.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tok {
    Key,
    Str,
    Num,
    Lit,
}

pub fn tokens(text: &str) -> Vec<(Range<usize>, Tok)> {
    let b = text.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                let is_key = text[i..].trim_start().starts_with(':');
                out.push((start..i, if is_key { Tok::Key } else { Tok::Str }));
            }
            c if c == b'-' || c.is_ascii_digit() => {
                let start = i;
                while i < b.len() && matches!(b[i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    i += 1;
                }
                out.push((start..i, Tok::Num));
            }
            c if c.is_ascii_alphabetic() => {
                let start = i;
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if matches!(&text[start..i], "true" | "false" | "null") {
                    out.push((start..i, Tok::Lit));
                }
            }
            _ => i += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_keys_strings_numbers_and_literals() {
        let t = r#"{"a": "x\"y", "n": -1.5e3, "ok": true, "z": null"#;
        let kinds: Vec<_> = tokens(t).into_iter().map(|(r, k)| (&t[r], k)).collect();
        assert_eq!(
            kinds,
            [("\"a\"", Tok::Key), (r#""x\"y""#, Tok::Str), ("\"n\"", Tok::Key), ("-1.5e3", Tok::Num), ("\"ok\"", Tok::Key), ("true", Tok::Lit), ("\"z\"", Tok::Key), ("null", Tok::Lit)]
        );
    }
}
