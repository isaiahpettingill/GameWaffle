//! Parse a WaffleScript value into the same representation used by Blockly.

use crate::lexer::{Kind, Token, lex};
use serde_json::{Value, json};
use std::{fmt, ops::Range};

#[derive(Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    pub span: Range<usize>,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Diagnostic {}

pub(crate) type Result<T> = std::result::Result<T, Diagnostic>;

pub fn parse_value(source: &str) -> Result<Value> {
    let mut parser = Parser::new(source);
    let value = parser.expression(0, 0)?;
    if parser.peek().is_some() {
        return Err(parser.error("Use one expression"));
    }
    Ok(value)
}

pub(crate) struct Parser<'a> {
    pub(crate) tokens: Vec<Token<'a>>,
    pub(crate) cursor: usize,
    end: usize,
}

impl<'a> Parser<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        Self {
            tokens: lex(source).collect(),
            cursor: 0,
            end: source.encode_utf16().count(),
        }
    }

    pub(crate) fn peek(&self) -> Option<&Token<'a>> {
        self.tokens.get(self.cursor)
    }

    pub(crate) fn text(&self) -> &str {
        self.peek().map_or("", |token| token.text)
    }

    pub(crate) fn eat(&mut self, text: &str) -> bool {
        if self.text() == text {
            self.cursor += 1;
            true
        } else {
            false
        }
    }

    pub(crate) fn need(&mut self, text: &str) -> Result<()> {
        if self.eat(text) {
            Ok(())
        } else {
            Err(self.error(format!("Expected {text}")))
        }
    }

    pub(crate) fn error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            message: message.into(),
            span: self
                .peek()
                .map_or(self.end..self.end, |token| token.span.clone()),
        }
    }

    pub(crate) fn expression(&mut self, level: u8, depth: u8) -> Result<Value> {
        if depth >= 128 {
            return Err(self.error("Expression nesting exceeds 128 levels"));
        }
        let mut value = self.atom(depth + 1)?;
        while let Some((precedence, operation)) = operator(self.text()) {
            if precedence <= level {
                break;
            }
            self.cursor += 1;
            let right = self.expression(precedence, depth + 1)?;
            value = object([
                ("calc", operation.into()),
                ("left", value),
                ("right", right),
            ]);
        }
        Ok(value)
    }

    fn atom(&mut self, depth: u8) -> Result<Value> {
        match self.text() {
            "" | "\n" | ")" | "," => Err(self.error("Expected a value")),
            "(" => {
                self.cursor += 1;
                let value = self.expression(0, depth)?;
                self.need(")")?;
                Ok(value)
            }
            "not" | "~" => {
                let operation = if self.eat("not") {
                    "not"
                } else {
                    self.cursor += 1;
                    "bit_not"
                };
                Ok(object([
                    ("calc", operation.into()),
                    ("left", self.expression(10, depth)?),
                ]))
            }
            "-" => {
                self.cursor += 1;
                if self.peek().is_some_and(|token| token.kind == Kind::Number) {
                    self.number(true)
                } else {
                    Ok(json!({"calc":"negate","left":self.expression(10, depth)?}))
                }
            }
            "none" => {
                self.cursor += 1;
                Ok(Value::Null)
            }
            "true" | "false" => {
                let value = self.text() == "true";
                self.cursor += 1;
                Ok(Value::Bool(value))
            }
            "R" if self
                .tokens
                .get(self.cursor + 1)
                .is_some_and(|token| token.text == "[") =>
            {
                self.cursor += 2;
                let key = self.string()?;
                if !variable_name(&key) {
                    return Err(
                        self.error("Expected a resource key using letters, digits, or underscores")
                    );
                }
                self.need("]")?;
                Ok(json!({"text":key}))
            }
            _ => match self.peek().map(|token| token.kind) {
                Some(Kind::Number) => self.number(false),
                _ if self.text().starts_with('"') => self.string().map(Value::String),
                _ => self.named_value(depth),
            },
        }
    }

    pub(crate) fn args(&mut self, depth: u8) -> Result<Vec<Value>> {
        self.need("(")?;
        let mut values = Vec::new();
        if !self.eat(")") {
            loop {
                values.push(self.expression(0, depth)?);
                if !self.eat(",") {
                    break;
                }
            }
            self.need(")")?;
        }
        Ok(values)
    }

    fn named_value(&mut self, depth: u8) -> Result<Value> {
        let quoted = self.text().starts_with('`');
        let first = self.name(true)?;
        let second = if self.eat(".") {
            Some(self.name(true)?)
        } else {
            None
        };
        let qualified = second
            .as_ref()
            .map_or_else(|| first.clone(), |name| format!("{first}.{name}"));
        if self.eat("::") {
            let variant = self.name(false)?;
            let args = if self.text() == "(" {
                self.args(depth)?
            } else {
                Vec::new()
            };
            return Ok(object([
                ("variant", json!([qualified, variant])),
                ("args", Value::Array(args)),
            ]));
        }
        if self.text() == "(" {
            let name = if qualified == "controller_connected" && !quoted {
                "entity.controller_connected"
            } else {
                &qualified
            };
            return Ok(object([
                ("call", name.into()),
                ("args", Value::Array(self.args(depth)?)),
            ]));
        }
        let Some(name) = second else {
            return Ok(json!({"param":first}));
        };
        let result = match first.as_str() {
            "local" | "global" | "flag" | "local_real" | "global_real" | "local_bool"
            | "global_bool" | "local_string" | "global_string" | "static" | "static_real"
            | "static_bool" | "static_string" => json!({"scope":first,"get":name}),
            "const" => json!({"constant":name}),
            "contact" if name == "entity" => json!({"contact":true}),
            "each" if name == "entity" => json!({"selectedEntity":true}),
            "entity" => json!({"actor":name}),
            "R" => json!({"text":name}),
            "item" | "button" | "actor" | "action" | "pressed" | "released" | "text" => {
                json!({first:name})
            }
            _ => return Err(self.error(format!("Unknown name {qualified}"))),
        };
        Ok(result)
    }

    pub(crate) fn name(&mut self, quoted: bool) -> Result<String> {
        let token = self.text();
        let name = if token.starts_with('`') {
            if !quoted {
                return Err(self.error("Use letters, digits, or underscores here, starting with a letter or underscore"));
            }
            if token.len() == 1 {
                return Err(self.error("Close the name with a backtick"));
            }
            let mut chars = token[1..token.len() - 1].chars();
            let mut name = String::new();
            while let Some(character) = chars.next() {
                if character == '\\' {
                    match chars.next() {
                        Some(character @ ('\\' | '`')) => name.push(character),
                        _ => {
                            return Err(self.error(
                                "Use a backslash to escape a backtick or another backslash",
                            ));
                        }
                    }
                } else {
                    name.push(character);
                }
            }
            name
        } else if variable_name(token) {
            token.to_owned()
        } else if token.len() > 64 && ascii_name(token) {
            return Err(self.error("Use at most 64 characters in a name"));
        } else {
            let message = if quoted {
                "Use letters, digits, or underscores starting with a letter or underscore, or enclose the name in backticks"
            } else {
                "Use letters, digits, or underscores, starting with a letter or underscore"
            };
            return Err(self.error(message));
        };
        let reason = script_name_error(&name);
        if let Some(reason) = reason {
            return Err(self.error(reason));
        }
        self.cursor += 1;
        Ok(name)
    }

    fn string(&mut self) -> Result<String> {
        if !self.text().starts_with('"') {
            return Err(self.error("Expected a quoted string"));
        }
        let value = serde_json::from_str(self.text()).map_err(|_| self.error("Invalid string"))?;
        self.cursor += 1;
        Ok(value)
    }

    pub(crate) fn number(&mut self, negative: bool) -> Result<Value> {
        let token = self
            .peek()
            .filter(|token| token.kind == Kind::Number)
            .ok_or_else(|| self.error("Expected a number"))?;
        let radix = match token.text.as_bytes().get(..2) {
            Some(b"0x" | b"0X") => 16,
            Some(b"0b" | b"0B") => 2,
            _ => 10,
        };
        let numeric = if radix == 10 {
            token.text.parse::<f64>().ok()
        } else {
            Some(token.text[2..].chars().fold(0.0, |value, digit| {
                value * f64::from(radix)
                    + f64::from(digit.to_digit(radix).expect("lexed radix digit"))
            }))
        };
        let value = numeric
            .filter(|number| number.is_finite())
            .ok_or_else(|| self.error("Use a finite number"))?;
        let value = if negative { -value } else { value };
        let is_real = radix == 10 && token.text.contains(['.', 'e', 'E']);
        self.cursor += 1;
        if is_real {
            Ok(json!({"real":value}))
        } else if value.abs() <= 9_007_199_254_740_991.0 {
            Ok(json!(value as i64))
        } else {
            Ok(json!(value))
        }
    }
}

pub(crate) fn object<const N: usize>(fields: [(&str, Value); N]) -> Value {
    Value::Object(
        fields
            .into_iter()
            .map(|(key, value)| (key.into(), value))
            .collect(),
    )
}

fn ascii_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

pub(crate) fn script_name_error(name: &str) -> Option<&'static str> {
    let trim =
        name.trim_matches(|c: char| (c.is_whitespace() && c != '\u{0085}') || c == '\u{feff}');
    if trim.is_empty() {
        Some("Enter a name")
    } else if name == "__proto__" {
        Some("__proto__ is reserved by the script file format")
    } else if name.chars().count() > 64 {
        Some("Use at most 64 characters")
    } else if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        Some("Names cannot contain control characters or line breaks")
    } else if name != trim {
        Some("Remove whitespace from the start and end of the name")
    } else if name.contains('.') {
        Some("Periods separate scopes and module names. Remove the period from the name")
    } else {
        None
    }
}

pub(crate) fn variable_name(name: &str) -> bool {
    name.len() <= 64 && ascii_name(name)
}

fn operator(symbol: &str) -> Option<(u8, &'static str)> {
    Some(match symbol {
        "or" => (1, "or"),
        "and" => (2, "and"),
        "==" => (3, "equal"),
        "!=" => (3, "not_equal"),
        "<" => (3, "less"),
        "<=" => (3, "less_equal"),
        ">" => (3, "greater"),
        ">=" => (3, "greater_equal"),
        "|" => (4, "bit_or"),
        "^" => (5, "bit_xor"),
        "&" => (6, "bit_and"),
        "<<" => (7, "shift_left"),
        ">>" => (7, "shift_right"),
        "+" => (8, "add"),
        "-" => (8, "subtract"),
        "*" => (9, "multiply"),
        "/" => (9, "divide"),
        "//" => (9, "integer_divide"),
        "%" => (9, "remainder"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_types_and_operator_precedence() {
        assert_eq!(
            parse_value("2 + 3 * -4.25 >= 0x9 and not false").unwrap(),
            json!({
                "calc":"and",
                "left":{"calc":"greater_equal","left":{"calc":"add","left":2,"right":
                    {"calc":"multiply","left":3,"right":{"real":-4.25}}},"right":9},
                "right":{"calc":"not","left":false}
            })
        );
    }

    #[test]
    fn recognizes_references_calls_and_variants() {
        assert_eq!(parse_value("render.line(R[\"hello\"], Direction::West(entity.x), local_real.`move speed`, action.a)").unwrap(), json!({
            "call":"render.line",
            "args":[{"text":"hello"},{"variant":["Direction","West"],"args":[{"actor":"x"}]},
                {"scope":"local_real","get":"move speed"},{"action":"a"}]
        }));
    }

    #[test]
    fn diagnostics_use_editor_offsets() {
        let error = parse_value("\"é🥞\" + )").unwrap_err();
        assert_eq!(error.message, "Expected a value");
        assert_eq!(error.span, 8..9);
    }
}
