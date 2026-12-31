//! Line-preserving EOSERV/etheos INI reader and writer.
//!
//! EOSERV's `Config::Read` trims each line, skips blank lines and lines
//! starting with `#`, splits at the first `=`, trims the key on the right and
//! the value on the left, and turns `\t`, `\r`, `\n` and `\\` in values into
//! their control characters (`../etheos/src/config.cpp:25-120`).
//!
//! The reader records every original line, comment and line ending; export
//! writes a fresh canonical file from the project data with its own header
//! and record comments. The reader is stricter than EOSERV's about malformed
//! lines: a non-comment line without `=` or with an empty key is an error
//! naming `file:line`.

use std::collections::BTreeMap;

use eostudio_core::text::{decode_cp1252, encode_cp1252};
use thiserror::Error;

/// A malformed INI line, always carrying `file:line`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{file}:{line}: {message}")]
pub struct IniError {
    pub file: String,
    pub line: usize,
    pub message: String,
}

impl IniError {
    pub fn new(file: impl Into<String>, line: usize, message: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            line,
            message: message.into(),
        }
    }
}

/// One source line of an INI document, with its original bytes and line ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniLine {
    /// Line number, 1-based.
    pub line: usize,
    pub key: Option<String>,
    pub value: Option<String>,
    /// Original content bytes, without the line ending.
    pub raw: Vec<u8>,
    /// Original line ending (`\r\n`, `\n`, `\r` or empty for the last line).
    pub ending: Vec<u8>,
    /// Byte offset of the value slice inside `raw` (entry lines only).
    value_start: usize,
    /// Byte offset after the value slice inside `raw` (entry lines only).
    value_end: usize,
}

impl IniLine {
    pub fn is_entry(&self) -> bool {
        self.key.is_some()
    }

    pub fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    pub fn value(&self) -> Option<&str> {
        self.value.as_deref()
    }
}

/// A parsed INI file that keeps its original formatting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniDocument {
    pub file: String,
    pub lines: Vec<IniLine>,
    /// First non-empty line ending, or `\n` when the file has none.
    pub eol: Vec<u8>,
}

fn is_trim_byte(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n')
}

fn trim_bounds(bytes: &[u8]) -> (usize, usize) {
    let mut start = 0;
    while start < bytes.len() && is_trim_byte(bytes[start]) {
        start += 1;
    }
    let mut end = bytes.len();
    while end > start && is_trim_byte(bytes[end - 1]) {
        end -= 1;
    }
    (start, end)
}

pub fn unescape_value(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            match bytes.get(index + 1) {
                Some(b't') => {
                    out.push('\t');
                    index += 2;
                    continue;
                }
                Some(b'r') => {
                    out.push('\r');
                    index += 2;
                    continue;
                }
                Some(b'n') => {
                    out.push('\n');
                    index += 2;
                    continue;
                }
                Some(b'\\') => {
                    out.push('\\');
                    index += 2;
                    continue;
                }
                _ => {}
            }
        }
        // The input is valid UTF-8 (decoded CP1252); copy one char.
        let ch = text[index..].chars().next().unwrap_or(' ');
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}

pub fn escape_value(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            other => out.push(other),
        }
    }
    out
}

fn split_lines(bytes: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\r' => {
                if bytes.get(index + 1) == Some(&b'\n') {
                    lines.push((&bytes[start..index], &bytes[index..index + 2]));
                    index += 2;
                } else {
                    lines.push((&bytes[start..index], &bytes[index..index + 1]));
                    index += 1;
                }
                start = index;
            }
            b'\n' => {
                lines.push((&bytes[start..index], &bytes[index..index + 1]));
                index += 1;
                start = index;
            }
            _ => index += 1,
        }
    }
    if start < bytes.len() {
        lines.push((&bytes[start..], b""));
    }
    lines
}

impl IniDocument {
    /// Parses an INI file from its bytes (Windows-1252 text).
    pub fn parse_bytes(file: &str, bytes: &[u8]) -> Result<Self, IniError> {
        let mut lines = Vec::new();
        let mut eol: Option<Vec<u8>> = None;
        for (line_index, (raw, ending)) in split_lines(bytes).into_iter().enumerate() {
            let line_number = line_index + 1;
            if eol.is_none() && !ending.is_empty() {
                eol = Some(ending.to_vec());
            }
            let (start, end) = trim_bounds(raw);
            if start == end {
                lines.push(IniLine {
                    line: line_number,
                    key: None,
                    value: None,
                    raw: raw.to_vec(),
                    ending: ending.to_vec(),
                    value_start: 0,
                    value_end: 0,
                });
                continue;
            }
            if raw[start] == b'#' {
                lines.push(IniLine {
                    line: line_number,
                    key: None,
                    value: None,
                    raw: raw.to_vec(),
                    ending: ending.to_vec(),
                    value_start: 0,
                    value_end: 0,
                });
                continue;
            }
            let trimmed = &raw[start..end];
            let Some(eq_rel) = trimmed.iter().position(|&byte| byte == b'=') else {
                return Err(IniError::new(
                    file,
                    line_number,
                    "malformed line: expected `key = value` (missing `=`)",
                ));
            };
            let eq = start + eq_rel;
            let mut key_end = eq;
            while key_end > start && is_trim_byte(raw[key_end - 1]) {
                key_end -= 1;
            }
            if key_end == start {
                return Err(IniError::new(file, line_number, "empty key before `=`"));
            }
            let mut value_start = eq + 1;
            while value_start < end && is_trim_byte(raw[value_start]) {
                value_start += 1;
            }
            let value_end = end;
            let key = decode_cp1252(&raw[start..key_end]);
            let value = unescape_value(&decode_cp1252(&raw[value_start..value_end]));
            lines.push(IniLine {
                line: line_number,
                key: Some(key),
                value: Some(value),
                raw: raw.to_vec(),
                ending: ending.to_vec(),
                value_start,
                value_end,
            });
        }
        Ok(Self {
            file: file.to_owned(),
            lines,
            eol: eol.unwrap_or_else(|| b"\n".to_vec()),
        })
    }

    pub fn parse_text(file: &str, text: &str) -> Result<Self, IniError> {
        Self::parse_bytes(file, text.as_bytes())
    }

    /// All entries in file order.
    pub fn entries(&self) -> impl Iterator<Item = &IniLine> {
        self.lines.iter().filter(|line| line.is_entry())
    }

    /// The value for `key`, as EOSERV's `Config` map would hold it (the last
    /// duplicate wins).
    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines
            .iter()
            .rev()
            .find(|line| line.key.as_deref() == Some(key))
            .and_then(|line| line.value.as_deref())
    }

    /// All keys in first-seen file order (duplicates removed).
    pub fn keys(&self) -> Vec<String> {
        let mut seen = BTreeMap::new();
        let mut keys = Vec::new();
        for line in self.entries() {
            if let Some(key) = &line.key
                && !seen.contains_key(key)
            {
                seen.insert(key.clone(), ());
                keys.push(key.clone());
            }
        }
        keys
    }

    /// Renders a fresh canonical INI document with optional leading comment
    /// lines and a comment naming each group of keys (a record). Every line
    /// ends with `\n` and the text is Windows-1252, which EOSERV and etheos
    /// read. A record name never breaks out of its comment line.
    pub fn render_new(
        comments: &[&str],
        entries: &[(String, String)],
        group_name: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Vec<u8>, IniError> {
        let mut text = String::new();
        for comment in comments {
            text.push_str("# ");
            text.push_str(&sanitize_comment(comment));
            text.push('\n');
        }
        let mut last_group: Option<&str> = None;
        for (index, (key, value)) in entries.iter().enumerate() {
            let group = key
                .split_once('.')
                .map(|(prefix, _)| prefix)
                .filter(|prefix| !prefix.is_empty());
            if group != last_group
                && let Some(prefix) = group
            {
                if index > 0 {
                    text.push('\n');
                }
                if let Some(name) = group_name(prefix) {
                    let name = sanitize_comment(&name);
                    if !name.is_empty() {
                        text.push_str("# ");
                        text.push_str(&name);
                        text.push('\n');
                    }
                }
                last_group = Some(prefix);
            }
            text.push_str(key);
            text.push_str(" = ");
            text.push_str(&escape_value(value));
            text.push('\n');
        }
        encode_cp1252(&text).map_err(|error| IniError::new("", 0, error.to_string()))
    }
}

/// One line for a comment: control characters and line breaks become spaces so
/// a name can never start a new line of the file.
pub fn sanitize_comment(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch == '\r' || ch == '\n' || ch.is_control() {
                ' '
            } else {
                ch
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_lines_report_file_and_line() {
        let error = IniDocument::parse_bytes("shops.ini", b"# ok\nVersion = 2\nthis is bad\n")
            .expect_err("malformed line");
        assert_eq!(
            error.to_string(),
            "shops.ini:3: malformed line: expected `key = value` (missing `=`)"
        );
        let error = IniDocument::parse_bytes("skills.ini", b" = value\n").expect_err("empty key");
        assert_eq!(error.to_string(), "skills.ini:1: empty key before `=`");
    }

    #[test]
    fn values_unescape_and_escape_like_etheos_config() {
        assert_eq!(unescape_value(r"a\tb\nc\\d"), "a\tb\nc\\d");
        assert_eq!(escape_value("a\tb\nc\\d"), r"a\tb\nc\\d");
    }
}
