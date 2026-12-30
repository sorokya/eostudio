//! Small, strict RON reader for REOSERV configuration files.
//!
//! REOSERV reads its files through `ron`/config-rs; the arena file uses a
//! struct with an `arenas` list, `map`/`rate`/`block` integers and `spawns`
//! rows holding `from` and `to` `(x, y)` structs (see
//! `../reoserv/config/Arenas.ron` and `../reoserv/src/arenas.rs`). This reader
//! keeps comments out of the value tree and refuses malformed or absurdly deep
//! input with a line and column instead of panicking.

use std::fmt;

/// The maximum nesting depth accepted in a RON value.
const MAX_DEPTH: usize = 128;

/// A parsed RON value.
#[derive(Debug, Clone, PartialEq)]
pub enum RonValue {
    /// A named-field struct `( field: value, ... )`.
    Struct(Vec<(String, RonValue)>),
    /// A tuple or parenthesised unnamed sequence.
    Tuple(Vec<RonValue>),
    /// An array `[ value, ... ]`.
    List(Vec<RonValue>),
    String(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    None,
    Some(Box<RonValue>),
    Ident(String),
}

impl RonValue {
    /// Looks up a named field of a struct value.
    pub fn field(&self, name: &str) -> Option<&RonValue> {
        match self {
            Self::Struct(fields) => fields
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[RonValue]> {
        match self {
            Self::List(values) | Self::Tuple(values) => Some(values),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// Converts an integer-like value the way config-rs does for an `i32`
    /// field: integers, floats with a whole value, numeric strings and bools.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            Self::Float(value) if value.is_finite() && value.fract() == 0.0 => {
                (*value >= i64::MIN as f64 && *value <= i64::MAX as f64).then_some(*value as i64)
            }
            Self::Bool(value) => Some(i64::from(*value)),
            Self::String(text) => text.trim().parse::<i64>().ok(),
            _ => None,
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Struct(_) => "a struct",
            Self::Tuple(_) => "a tuple",
            Self::List(_) => "a list",
            Self::String(_) => "a string",
            Self::Int(_) | Self::Float(_) => "a number",
            Self::Bool(_) => "a boolean",
            Self::None => "None",
            Self::Some(_) => "Some",
            Self::Ident(_) => "an identifier",
        }
    }
}

/// A RON syntax error with a line and column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RonError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

impl fmt::Display for RonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.message
        )
    }
}

impl std::error::Error for RonError {}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    line: usize,
    column: usize,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            bytes: source.as_bytes(),
            at: 0,
            line: 1,
            column: 1,
        }
    }

    fn error(&self, message: impl Into<String>) -> RonError {
        RonError {
            line: self.line,
            column: self.column,
            message: message.into(),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.at += 1;
        if byte == b'\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(byte)
    }

    fn skip_ws(&mut self) -> Result<(), RonError> {
        loop {
            while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
                self.bump();
            }
            if self.peek() == Some(b'/') && self.bytes.get(self.at + 1) == Some(&b'/') {
                while self.peek().is_some_and(|byte| byte != b'\n') {
                    self.bump();
                }
                continue;
            }
            if self.peek() == Some(b'/') && self.bytes.get(self.at + 1) == Some(&b'*') {
                self.bump();
                self.bump();
                let mut closed = false;
                while let Some(byte) = self.bump() {
                    if byte == b'*' && self.peek() == Some(b'/') {
                        self.bump();
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Err(self.error("unterminated block comment"));
                }
                continue;
            }
            break;
        }
        Ok(())
    }

    fn expect(&mut self, byte: u8) -> Result<(), RonError> {
        self.skip_ws()?;
        if self.peek() != Some(byte) {
            return Err(self.error(format!("expected `{}`", char::from(byte))));
        }
        self.bump();
        Ok(())
    }

    fn parse_value(&mut self, depth: usize) -> Result<RonValue, RonError> {
        if depth > MAX_DEPTH {
            return Err(self.error("the file is nested too deeply"));
        }
        self.skip_ws()?;
        match self.peek() {
            None => Err(self.error("unexpected end of file")),
            Some(b'(') => self.parse_paren(depth + 1),
            Some(b'[') => self.parse_list(depth + 1),
            Some(b'"') => Ok(RonValue::String(self.parse_string()?)),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(b't' | b'f') => {
                let word = self.parse_ident_text()?;
                match word.as_str() {
                    "true" => Ok(RonValue::Bool(true)),
                    "false" => Ok(RonValue::Bool(false)),
                    _ => Ok(RonValue::Ident(word)),
                }
            }
            Some(_) => {
                let word = self.parse_ident_text()?;
                match word.as_str() {
                    "None" => Ok(RonValue::None),
                    "Some" => {
                        self.expect(b'(')?;
                        let inner = self.parse_value(depth + 1)?;
                        self.expect(b')')?;
                        Ok(RonValue::Some(Box::new(inner)))
                    }
                    _ => Ok(RonValue::Ident(word)),
                }
            }
        }
    }

    fn parse_paren(&mut self, depth: usize) -> Result<RonValue, RonError> {
        self.expect(b'(')?;
        self.skip_ws()?;
        if self.peek() == Some(b')') {
            self.bump();
            return Ok(RonValue::Struct(Vec::new()));
        }
        // A named struct begins with `ident:` or `"quoted":`.
        let checkpoint = (self.at, self.line, self.column);
        let named = self.probe_named()?;
        self.at = checkpoint.0;
        self.line = checkpoint.1;
        self.column = checkpoint.2;
        if !named {
            let mut values = Vec::new();
            loop {
                values.push(self.parse_value(depth)?);
                self.skip_ws()?;
                match self.peek() {
                    Some(b',') => {
                        self.bump();
                        self.skip_ws()?;
                        if self.peek() == Some(b')') {
                            self.bump();
                            break;
                        }
                    }
                    Some(b')') => {
                        self.bump();
                        break;
                    }
                    _ => return Err(self.error("expected `,` or `)`")),
                }
            }
            return Ok(RonValue::Tuple(values));
        }
        let mut fields = Vec::new();
        loop {
            self.skip_ws()?;
            let key = if self.peek() == Some(b'"') {
                self.parse_string()?
            } else {
                let key = self.parse_ident_text()?;
                if key.is_empty() {
                    return Err(self.error("expected a field name"));
                }
                key
            };
            self.expect(b':')?;
            let value = self.parse_value(depth)?;
            fields.push((key, value));
            self.skip_ws()?;
            match self.peek() {
                Some(b',') => {
                    self.bump();
                    self.skip_ws()?;
                    if self.peek() == Some(b')') {
                        self.bump();
                        break;
                    }
                }
                Some(b')') => {
                    self.bump();
                    break;
                }
                _ => return Err(self.error("expected `,` or `)`")),
            }
        }
        Ok(RonValue::Struct(fields))
    }

    fn probe_named(&mut self) -> Result<bool, RonError> {
        self.skip_ws()?;
        if self.peek() == Some(b'"') {
            self.parse_string()?;
        } else {
            let start = self.at;
            let word = self.parse_ident_text()?;
            if word.is_empty() && self.at == start {
                return Ok(false);
            }
            if matches!(word.as_str(), "true" | "false" | "None" | "Some") {
                return Ok(false);
            }
        }
        self.skip_ws()?;
        Ok(self.peek() == Some(b':'))
    }

    fn parse_list(&mut self, depth: usize) -> Result<RonValue, RonError> {
        self.expect(b'[')?;
        let mut values = Vec::new();
        loop {
            self.skip_ws()?;
            if self.peek() == Some(b']') {
                self.bump();
                break;
            }
            values.push(self.parse_value(depth)?);
            self.skip_ws()?;
            match self.peek() {
                Some(b',') => {
                    self.bump();
                }
                Some(b']') => {
                    self.bump();
                    break;
                }
                _ => return Err(self.error("expected `,` or `]`")),
            }
        }
        Ok(RonValue::List(values))
    }

    fn parse_string(&mut self) -> Result<String, RonError> {
        if self.bump() != Some(b'"') {
            return Err(self.error("expected a string"));
        }
        let mut out = String::new();
        loop {
            let Some(byte) = self.bump() else {
                return Err(self.error("unterminated string"));
            };
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let Some(escaped) = self.bump() else {
                        return Err(self.error("unterminated string escape"));
                    };
                    match escaped {
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'\\' => out.push('\\'),
                        b'"' => out.push('"'),
                        b'0' => out.push('\0'),
                        other => {
                            return Err(self.error(format!(
                                "unknown string escape `\\{}`",
                                char::from(other)
                            )));
                        }
                    }
                }
                b'\n' => return Err(self.error("line break inside a string")),
                _ => {
                    // Re-decode UTF-8 from the source bytes from the first
                    // byte of the character.
                    let start = self.at - 1;
                    let rest = &self.bytes[start..];
                    let Some(ch) = std::str::from_utf8(rest)
                        .ok()
                        .and_then(|text| text.chars().next())
                    else {
                        if byte.is_ascii() {
                            out.push(char::from(byte));
                            continue;
                        }
                        return Err(self.error("invalid UTF-8 in string"));
                    };
                    let extra = ch.len_utf8().saturating_sub(1);
                    for _ in 0..extra {
                        self.bump();
                    }
                    out.push(ch);
                }
            }
        }
    }

    fn parse_number(&mut self) -> Result<RonValue, RonError> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.bump();
        }
        let digits_start = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.bump();
        }
        if self.at == digits_start {
            return Err(self.error("invalid number"));
        }
        let mut float = false;
        if self.peek() == Some(b'.') {
            float = true;
            self.bump();
            let frac_start = self.at;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.bump();
            }
            if self.at == frac_start {
                return Err(self.error("invalid decimal number"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            float = true;
            self.bump();
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.bump();
            }
            let exp_start = self.at;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.bump();
            }
            if self.at == exp_start {
                return Err(self.error("invalid exponent"));
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at])
            .map_err(|_| self.error("invalid number"))?;
        if float {
            let value: f64 = text
                .parse()
                .map_err(|_| self.error(format!("invalid number `{text}`")))?;
            if !value.is_finite() {
                return Err(self.error(format!("number `{text}` is not finite")));
            }
            Ok(RonValue::Float(value))
        } else {
            let value: i64 = text
                .parse()
                .map_err(|_| self.error(format!("number `{text}` is out of range")))?;
            Ok(RonValue::Int(value))
        }
    }

    fn parse_ident_text(&mut self) -> Result<String, RonError> {
        let start = self.at;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            self.bump();
        }
        std::str::from_utf8(&self.bytes[start..self.at])
            .map(str::to_owned)
            .map_err(|_| self.error("invalid identifier"))
    }
}

/// Parses one RON value from `source`, refusing trailing content.
pub fn parse(source: &str) -> Result<RonValue, RonError> {
    let mut parser = Parser::new(source);
    // RON extension lines such as `#![enable(implicit_some)]` are ignored.
    loop {
        parser.skip_ws()?;
        if parser.peek() == Some(b'#') {
            while parser.peek().is_some_and(|byte| byte != b'\n') {
                parser.bump();
            }
            continue;
        }
        break;
    }
    let value = parser.parse_value(0)?;
    parser.skip_ws()?;
    if parser.peek().is_some() {
        return Err(parser.error("unexpected text after the RON value"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_structs_lists_comments_and_spacing() {
        let source = r#"
            // a comment
            (
              arenas: [
                (
                  map: 46,
                  rate: 90,
                  block: 4,
                  spawns: [ ( from: ( x: 11, y: 44 ), to: ( x: 12, y: 24 ) ), ],
                ),
              ]
            )
        "#;
        let value = parse(source).expect("parse");
        let arenas = value
            .field("arenas")
            .and_then(RonValue::as_list)
            .expect("list");
        assert_eq!(arenas.len(), 1);
        assert_eq!(arenas[0].field("map").and_then(RonValue::as_i64), Some(46));
    }

    #[test]
    fn refuses_broken_deep_and_absurd_numbers() {
        assert!(parse("(a: [").is_err());
        assert!(parse("(a: 999999999999999999999999999)").is_err());
        let deep = "(".repeat(200) + &")".repeat(200);
        assert!(parse(&deep).is_err());
        assert!(parse("(a: 1) trailing").is_err());
    }

    #[test]
    fn decodes_strings_and_some() {
        let value = parse(r#"(name: "a\nb", value: Some(7))"#).expect("parse");
        assert_eq!(value.field("name").and_then(RonValue::as_str), Some("a\nb"));
        assert!(matches!(
            value.field("value"),
            Some(RonValue::Some(inner)) if inner.as_i64() == Some(7)
        ));
    }
}
