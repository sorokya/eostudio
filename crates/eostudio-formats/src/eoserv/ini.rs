//! Line-preserving EOSERV/etheos INI reader and writer.
//!
//! EOSERV's `Config::Read` trims each line, skips blank lines and lines
//! starting with `#`, splits at the first `=`, trims the key on the right and
//! the value on the left, and turns `\t`, `\r`, `\n` and `\\` in values into
//! their control characters (`../etheos/src/config.cpp:25-120`).
//!
//! This reader keeps every original line, comment and line ending so an
//! EOSERV → project → EOSERV round trip can be byte-identical. It is stricter
//! than EOSERV's reader about malformed lines: a non-comment line without `=`
//! or with an empty key is an error naming `file:line`.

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

    /// Rewrites this document with `desired` values while keeping comments,
    /// key order and line formatting.
    ///
    /// `baseline` is the canonical value map parsed from this same source
    /// document. A template line whose canonical value still equals `desired`
    /// is kept byte for byte; a changed value replaces only the value slice,
    /// leaving the key and `=` spacing intact. Managed keys in `baseline`
    /// that are no longer desired are removed. Unmanaged lines are kept.
    pub fn render_updates(
        &self,
        desired: &[(String, String)],
        baseline: &BTreeMap<String, String>,
        managed: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<u8>, IniError> {
        let desired_map: BTreeMap<&str, &str> = desired
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        let mut found = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        for line in &self.lines {
            let Some(key) = line.key.as_deref() else {
                out.extend_from_slice(&line.raw);
                out.extend_from_slice(&line.ending);
                continue;
            };
            if !managed(key) {
                out.extend_from_slice(&line.raw);
                out.extend_from_slice(&line.ending);
                continue;
            }
            match desired_map.get(key) {
                Some(new_value) => {
                    if baseline.get(key).map(String::as_str) == Some(*new_value) {
                        out.extend_from_slice(&line.raw);
                        out.extend_from_slice(&line.ending);
                    } else {
                        out.extend_from_slice(&line.raw[..line.value_start]);
                        let encoded = encode_cp1252(&escape_value(new_value)).map_err(|error| {
                            IniError::new(&self.file, line.line, error.to_string())
                        })?;
                        out.extend_from_slice(&encoded);
                        out.extend_from_slice(&line.raw[line.value_end..]);
                        out.extend_from_slice(&line.ending);
                    }
                    found.insert(key.to_owned());
                }
                None => {
                    if baseline.contains_key(key) {
                        // The record/field this managed key described was removed.
                    } else {
                        // Unmanaged line of a managed family (for example an
                        // empty question line): keep the source untouched.
                        out.extend_from_slice(&line.raw);
                        out.extend_from_slice(&line.ending);
                    }
                }
            }
        }
        for (key, value) in desired {
            if found.contains(key) || !managed(key) {
                continue;
            }
            if !out.is_empty() && !out.ends_with(b"\n") && !out.ends_with(b"\r") {
                out.extend_from_slice(&self.eol);
            }
            let encoded_key = encode_cp1252(key)
                .map_err(|error| IniError::new(&self.file, 1, error.to_string()))?;
            let encoded_value = encode_cp1252(&escape_value(value))
                .map_err(|error| IniError::new(&self.file, 1, error.to_string()))?;
            out.extend_from_slice(&encoded_key);
            out.extend_from_slice(b" = ");
            out.extend_from_slice(&encoded_value);
            out.extend_from_slice(&self.eol);
        }
        Ok(out)
    }

    /// Renders a fresh canonical INI document with optional leading comment
    /// lines, ending every line with `\n`.
    pub fn render_new(comments: &[&str], entries: &[(String, String)]) -> Vec<u8> {
        let mut text = String::new();
        for comment in comments {
            text.push_str("# ");
            text.push_str(comment);
            text.push('\n');
        }
        for (key, value) in entries {
            text.push_str(key);
            text.push_str(" = ");
            text.push_str(&escape_value(value));
            text.push('\n');
        }
        text.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_order_and_formatting_are_kept_when_values_are_unchanged() {
        let source =
            b"# header\r\nVersion = 2\r\n\r\n1.name = Potion Shop  \r\n1.trade = 2, 100, 50\r\n";
        let doc = IniDocument::parse_bytes("shops.ini", source).expect("parses");
        assert_eq!(doc.get("Version"), Some("2"));
        assert_eq!(doc.get("1.trade"), Some("2, 100, 50"));
        let desired = vec![
            ("Version".to_owned(), "2".to_owned()),
            ("1.name".to_owned(), "Potion Shop".to_owned()),
            ("1.trade".to_owned(), "2,100,50".to_owned()),
        ];
        let mut baseline = BTreeMap::new();
        baseline.insert("Version".to_owned(), "2".to_owned());
        baseline.insert("1.name".to_owned(), "Potion Shop".to_owned());
        baseline.insert("1.trade".to_owned(), "2,100,50".to_owned());
        let rendered = doc
            .render_updates(&desired, &baseline, &|_| true)
            .expect("renders");
        assert_eq!(rendered, source);
    }

    #[test]
    fn changed_values_keep_key_spacing_and_new_keys_are_appended() {
        let source = b"# keep me\n3.name  =  Old Name\n3.trade = 2,10,5\n";
        let doc = IniDocument::parse_bytes("shops.ini", source).expect("parses");
        let mut baseline = BTreeMap::new();
        baseline.insert("3.name".to_owned(), "Old Name".to_owned());
        baseline.insert("3.trade".to_owned(), "2,10,5".to_owned());
        let desired = vec![
            ("3.name".to_owned(), "New Name".to_owned()),
            ("3.trade".to_owned(), "2,10,5".to_owned()),
            ("4.name".to_owned(), "Other".to_owned()),
        ];
        let rendered = doc
            .render_updates(&desired, &baseline, &|key| key.contains('.'))
            .expect("renders");
        let text = String::from_utf8(rendered).expect("utf8");
        assert_eq!(
            text,
            "# keep me\n3.name  =  New Name\n3.trade = 2,10,5\n4.name = Other\n"
        );
    }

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
