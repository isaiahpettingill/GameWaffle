//! WaffleScript tokenization. Offsets count UTF-16 code units so diagnostics can
//! be sent directly to the editor's text selections.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Newline,
    Name,
    QuotedName,
    String,
    Number,
    Symbol,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token<'a> {
    pub kind: Kind,
    pub text: &'a str,
    pub span: Range<usize>,
}

pub fn lex(source: &str) -> impl Iterator<Item = Token<'_>> {
    let mut rest = source;
    let mut offset = 0;
    let mut continuation = Vec::new();
    std::iter::from_fn(move || {
        while let Some(first) = rest.chars().next() {
            let (kind, bytes) = match first {
                ' ' | '\t' | '\r' => {
                    rest = &rest[1..];
                    offset += 1;
                    continue;
                }
                '#' => {
                    let (comment, tail) = rest.split_at(rest.find('\n').unwrap_or(rest.len()));
                    offset += comment.encode_utf16().count();
                    rest = tail;
                    continue;
                }
                '\n' => (Kind::Newline, 1),
                '"' | '`' => quoted_end(rest, first).map_or((Kind::Symbol, 1), |bytes| {
                    (
                        if first == '"' {
                            Kind::String
                        } else {
                            Kind::QuotedName
                        },
                        bytes,
                    )
                }),
                '0'..='9' => (Kind::Number, number_end(rest.as_bytes())),
                'A'..='Z' | 'a'..='z' | '_' => (
                    Kind::Name,
                    rest.bytes()
                        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
                        .count(),
                ),
                // In the original lexer these line terminators outside a comment or
                // quoted token end the token stream.
                '\u{2028}' | '\u{2029}' => return None,
                _ => {
                    let bytes = match rest.as_bytes().get(..2) {
                        Some(
                            b"<=" | b">=" | b"==" | b"!=" | b"=>" | b"<<" | b">>" | b"//" | b"::",
                        ) => 2,
                        _ => first.len_utf8(),
                    };
                    (Kind::Symbol, bytes)
                }
            };
            let (text, tail) = rest.split_at(bytes);
            let end = offset
                + if text.is_ascii() {
                    bytes
                } else {
                    text.encode_utf16().count()
                };
            let token = Token {
                kind,
                text,
                span: offset..end,
            };
            offset = end;
            rest = tail;
            match text {
                "(" => continuation.push(")"),
                "[" => continuation.push("]"),
                ")" | "]" if continuation.last() == Some(&text) => { continuation.pop(); }
                "\n" if !continuation.is_empty() => continue,
                _ => {}
            }
            return Some(token);
        }
        None
    })
}

fn quoted_end(source: &str, delimiter: char) -> Option<usize> {
    let mut escaped = false;
    for (position, c) in source.char_indices().skip(1) {
        if c == '\n' || (c == '\r' && (escaped || delimiter == '`')) {
            break;
        }
        if escaped {
            if matches!(c, '\u{2028}' | '\u{2029}') {
                break;
            }
            escaped = false;
        } else if c == delimiter {
            return Some(position + 1);
        } else if c == '\\' {
            escaped = true;
        }
    }
    None
}

fn number_end(source: &[u8]) -> usize {
    if source[0] == b'0' {
        let digits = match source.get(1) {
            Some(b'x' | b'X') => run(source, 2, u8::is_ascii_hexdigit),
            Some(b'b' | b'B') => run(source, 2, |b| matches!(b, b'0' | b'1')),
            _ => 2,
        };
        if digits > 2 {
            return digits;
        }
    }
    let whole = run(source, 1, u8::is_ascii_digit);
    let mut end = whole;
    if source.get(whole) == Some(&b'.') {
        let fraction = run(source, whole + 1, u8::is_ascii_digit);
        if fraction > whole + 1 {
            end = fraction;
        }
    }
    if matches!(source.get(end), Some(b'e' | b'E')) {
        let start = end
            + if matches!(source.get(end + 1), Some(b'+' | b'-')) {
                2
            } else {
                1
            };
        let exponent = run(source, start, u8::is_ascii_digit);
        if exponent > start {
            end = exponent;
        }
    }
    end
}

fn run(source: &[u8], start: usize, matches: impl Fn(&u8) -> bool) -> usize {
    start + source.iter().skip(start).take_while(|b| matches(b)).count()
}

#[cfg(test)]
mod tests {
    use super::{Kind, lex};

    #[test]
    fn preserves_line_boundaries_and_utf16_offsets() {
        let source = "#@layout 🥞\r\non tick\n  print(\"é🥞\" + `two words`)\nend";
        let tokens: Vec<_> = lex(source).collect();
        let parts: Vec<_> = tokens.iter().map(|token| token.text).collect();
        assert_eq!(
            parts,
            [
                "\n",
                "on",
                "tick",
                "\n",
                "print",
                "(",
                "\"é🥞\"",
                "+",
                "`two words`",
                ")",
                "\n",
                "end"
            ]
        );
        assert_eq!(tokens[0].span, 12..13);
        assert_eq!(tokens[6].kind, Kind::String);
        assert_eq!(tokens[6].span.len(), 5);
        for token in tokens {
            let encoded: Vec<_> = source.encode_utf16().collect();
            assert_eq!(
                String::from_utf16(&encoded[token.span]).unwrap(),
                token.text
            );
        }
    }

    #[test]
    fn recognizes_operators_and_number_forms() {
        let tokens: Vec<_> = lex("0xF 0b101 2.5e-4 2e+ 1. << >> // <= >= == != => ::")
            .map(|token| token.text)
            .collect();
        assert_eq!(
            tokens,
            [
                "0xF", "0b101", "2.5e-4", "2", "e", "+", "1", ".", "<<", ">>", "//", "<=", ">=",
                "==", "!=", "=>", "::"
            ]
        );
    }

    #[test]
    fn exposes_unclosed_quotes_to_the_parser() {
        let tokens: Vec<_> = lex("`open\n\"unclosed").map(|token| token.text).collect();
        assert_eq!(tokens, ["`", "open", "\n", "\"", "unclosed"]);
    }
}
