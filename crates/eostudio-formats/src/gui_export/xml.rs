//! XML export (one file per screen plus shared data) and reader.
//!
//! The XML carries the same resolved model as `gui.json`. Named fields are
//! child elements, arrays use `<item>`, objects use their field names (map
//! keys that are not valid XML names use `<entry name="...">`), and scalars
//! carry a small `t` attribute (`s` text, `n` number, `b` flag, `o` object,
//! `a` array, `z` null). `gui/shared.xml` holds the shared tables and
//! `gui/<screen-key>.xml` holds one screen each.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::GuiExportError;
use super::model::GuiExport;

fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_attr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            _ => out.push(ch),
        }
    }
    out
}

fn is_xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
}

fn write_indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn write_value(out: &mut String, value: &Value, name: &str, depth: usize) {
    write_indent(out, depth);
    match value {
        Value::Null => {
            out.push_str(&format!("<{name} t=\"z\"/>"));
            out.push('\n');
        }
        Value::Bool(flag) => {
            out.push_str(&format!("<{name} t=\"b\">{flag}</{name}>"));
            out.push('\n');
        }
        Value::Number(number) => {
            out.push_str(&format!(
                "<{name} t=\"n\">{}</{name}>",
                escape_text(&number.to_string())
            ));
            out.push('\n');
        }
        Value::String(text) => {
            out.push_str(&format!("<{name} t=\"s\">{}</{name}>", escape_text(text)));
            out.push('\n');
        }
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str(&format!("<{name} t=\"a\"/>\n"));
                return;
            }
            out.push_str(&format!("<{name} t=\"a\">\n"));
            for item in items {
                write_value(out, item, "item", depth + 1);
            }
            write_indent(out, depth);
            out.push_str(&format!("</{name}>\n"));
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str(&format!("<{name} t=\"o\"/>\n"));
                return;
            }
            out.push_str(&format!("<{name} t=\"o\">\n"));
            for (key, item) in map {
                if is_xml_name(key) && key != "entry" && key != "item" {
                    write_value(out, item, key, depth + 1);
                } else {
                    write_named_entry(out, key, item, depth + 1);
                }
            }
            write_indent(out, depth);
            out.push_str(&format!("</{name}>\n"));
        }
    }
}

fn write_named_entry(out: &mut String, key: &str, value: &Value, depth: usize) {
    write_indent(out, depth);
    match value {
        Value::Null => {
            out.push_str(&format!("<entry name=\"{}\" t=\"z\"/>\n", escape_attr(key)));
        }
        Value::Bool(flag) => {
            out.push_str(&format!(
                "<entry name=\"{}\" t=\"b\">{flag}</entry>\n",
                escape_attr(key)
            ));
        }
        Value::Number(number) => {
            out.push_str(&format!(
                "<entry name=\"{}\" t=\"n\">{}</entry>\n",
                escape_attr(key),
                escape_text(&number.to_string())
            ));
        }
        Value::String(text) => {
            out.push_str(&format!(
                "<entry name=\"{}\" t=\"s\">{}</entry>\n",
                escape_attr(key),
                escape_text(text)
            ));
        }
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str(&format!("<entry name=\"{}\" t=\"a\"/>\n", escape_attr(key)));
                return;
            }
            out.push_str(&format!("<entry name=\"{}\" t=\"a\">\n", escape_attr(key)));
            for item in items {
                write_value(out, item, "item", depth + 1);
            }
            write_indent(out, depth);
            out.push_str("</entry>\n");
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str(&format!("<entry name=\"{}\" t=\"o\"/>\n", escape_attr(key)));
                return;
            }
            out.push_str(&format!("<entry name=\"{}\" t=\"o\">\n", escape_attr(key)));
            for (child_key, item) in map {
                if is_xml_name(child_key) && child_key != "entry" && child_key != "item" {
                    write_value(out, item, child_key, depth + 1);
                } else {
                    write_named_entry(out, child_key, item, depth + 1);
                }
            }
            write_indent(out, depth);
            out.push_str("</entry>\n");
        }
    }
}

fn write_root(out: &mut String, root: &str, map: &Map<String, Value>) {
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str(&format!("<{root}>\n"));
    for (key, value) in map {
        if is_xml_name(key) && key != "entry" && key != "item" {
            write_value(out, value, key, 1);
        } else {
            write_named_entry(out, key, value, 1);
        }
    }
    out.push_str(&format!("</{root}>\n"));
}

fn safe_file_stem(key: &str) -> String {
    let mut out = String::new();
    for ch in key.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() || out == "." || out == ".." {
        out = "screen".to_owned();
    }
    out
}

/// Writes `gui/shared.xml` and one `gui/<screen>.xml` per screen.
pub fn write_xml(model: &GuiExport) -> Result<BTreeMap<String, Vec<u8>>, GuiExportError> {
    let value =
        serde_json::to_value(model).map_err(|error| GuiExportError::Xml(error.to_string()))?;
    let Value::Object(mut root) = value else {
        return Err(GuiExportError::Xml(
            "export model did not serialize as an object".to_owned(),
        ));
    };
    let screens = match root.remove("screens") {
        Some(Value::Object(screens)) => screens,
        _ => {
            return Err(GuiExportError::Xml(
                "export model has no screens table".to_owned(),
            ));
        }
    };
    let mut files = BTreeMap::new();
    let mut shared = String::new();
    write_root(&mut shared, "gui-shared", &root);
    files.insert("gui/shared.xml".to_owned(), shared.into_bytes());
    let mut used_names = std::collections::BTreeSet::new();
    for (key, screen) in screens {
        let stem = safe_file_stem(&key);
        if !used_names.insert(stem.clone()) {
            return Err(GuiExportError::SpriteNameCollision {
                name: format!("gui/{stem}.xml"),
            });
        }
        let Value::Object(screen_map) = screen else {
            return Err(GuiExportError::Xml(format!(
                "screen `{key}` did not serialize as an object"
            )));
        };
        let mut text = String::new();
        write_root(&mut text, "screen", &screen_map);
        files.insert(format!("gui/{stem}.xml"), text.into_bytes());
    }
    Ok(files)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct XmlNode {
    pub(crate) name: String,
    pub(crate) attrs: BTreeMap<String, String>,
    pub(crate) children: Vec<XmlNode>,
    pub(crate) text: String,
}

pub(crate) fn parse_xml_document(text: &str) -> Result<XmlNode, GuiExportError> {
    let mut parser = XmlParser::new(text);
    parser.parse_document()
}

struct XmlParser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> XmlParser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn error(&self, message: impl Into<String>) -> GuiExportError {
        GuiExportError::Xml(format!("offset {}: {}", self.pos, message.into()))
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn starts_with(&self, prefix: &str) -> bool {
        self.bytes[self.pos.min(self.bytes.len())..].starts_with(prefix.as_bytes())
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn skip_misc(&mut self) -> Result<(), GuiExportError> {
        loop {
            self.skip_ws();
            if self.starts_with("<?") {
                let Some(end) = self.text[self.pos + 2..].find("?>") else {
                    return Err(self.error("unclosed processing instruction"));
                };
                self.pos += end + 4;
            } else if self.starts_with("<!--") {
                let Some(end) = self.text[self.pos + 4..].find("-->") else {
                    return Err(self.error("unclosed XML comment"));
                };
                self.pos += end + 7;
            } else {
                return Ok(());
            }
        }
    }

    fn parse_name(&mut self) -> Result<String, GuiExportError> {
        let start = self.pos;
        while let Some(byte) = self.peek() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(self.error("expected a name"));
        }
        Ok(self.text[start..self.pos].to_owned())
    }

    fn decode_entities(&self, raw: &str) -> Result<String, GuiExportError> {
        let mut out = String::with_capacity(raw.len());
        let mut chars = raw.char_indices().peekable();
        while let Some((index, ch)) = chars.next() {
            if ch != '&' {
                out.push(ch);
                continue;
            }
            let rest = &raw[index + 1..];
            let Some(end) = rest.find(';') else {
                return Err(self.error("unterminated XML entity"));
            };
            let entity = &rest[..end];
            match entity {
                "amp" => out.push('&'),
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    let value = u32::from_str_radix(&entity[2..], 16)
                        .map_err(|_| self.error("invalid hexadecimal entity"))?;
                    let ch = char::from_u32(value)
                        .ok_or_else(|| self.error("invalid character entity"))?;
                    out.push(ch);
                }
                _ if entity.starts_with('#') => {
                    let value = entity[1..]
                        .parse::<u32>()
                        .map_err(|_| self.error("invalid numeric entity"))?;
                    let ch = char::from_u32(value)
                        .ok_or_else(|| self.error("invalid character entity"))?;
                    out.push(ch);
                }
                _ => return Err(self.error(format!("unknown XML entity `&{entity};`"))),
            }
            for _ in 0..=end {
                chars.next();
            }
        }
        Ok(out)
    }

    fn parse_text(&mut self) -> Result<String, GuiExportError> {
        let start = self.pos;
        while let Some(byte) = self.peek() {
            if byte == b'<' {
                break;
            }
            self.pos += 1;
        }
        self.decode_entities(&self.text[start..self.pos])
    }

    fn parse_attrs(&mut self) -> Result<BTreeMap<String, String>, GuiExportError> {
        let mut attrs = BTreeMap::new();
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'/') | Some(b'>') | None => return Ok(attrs),
                _ => {}
            }
            let name = self.parse_name()?;
            self.skip_ws();
            if self.peek() != Some(b'=') {
                return Err(self.error(format!("attribute `{name}` needs `=`")));
            }
            self.pos += 1;
            self.skip_ws();
            let quote = match self.peek() {
                Some(b'"') => b'"',
                Some(b'\'') => b'\'',
                _ => return Err(self.error("attribute value needs quotes")),
            };
            self.pos += 1;
            let start = self.pos;
            while let Some(byte) = self.peek() {
                if byte == quote {
                    break;
                }
                self.pos += 1;
            }
            if self.peek() != Some(quote) {
                return Err(self.error("unterminated attribute value"));
            }
            let raw = &self.text[start..self.pos];
            self.pos += 1;
            attrs.insert(name, self.decode_entities(raw)?);
        }
    }

    fn parse_element(&mut self) -> Result<XmlNode, GuiExportError> {
        if self.peek() != Some(b'<') {
            return Err(self.error("expected `<`"));
        }
        self.pos += 1;
        let name = self.parse_name()?;
        let attrs = self.parse_attrs()?;
        if self.starts_with("/>") {
            self.pos += 2;
            return Ok(XmlNode {
                name,
                attrs,
                children: Vec::new(),
                text: String::new(),
            });
        }
        if self.peek() != Some(b'>') {
            return Err(self.error(format!("start tag `<{name}>` is not closed")));
        }
        self.pos += 1;
        let mut children = Vec::new();
        let mut text = String::new();
        loop {
            if self.pos >= self.bytes.len() {
                return Err(self.error(format!("unclosed element `<{name}>`")));
            }
            if self.starts_with("</") {
                self.pos += 2;
                let close = self.parse_name()?;
                self.skip_ws();
                if self.peek() != Some(b'>') {
                    return Err(self.error(format!("end tag `</{close}>` is not closed")));
                }
                self.pos += 1;
                if close != name {
                    return Err(
                        self.error(format!("end tag `</{close}>` does not match `<{name}>`"))
                    );
                }
                break;
            }
            if self.peek() == Some(b'<') {
                if self.starts_with("<!--") {
                    let Some(end) = self.text[self.pos + 4..].find("-->") else {
                        return Err(self.error("unclosed XML comment"));
                    };
                    self.pos += end + 7;
                    continue;
                }
                children.push(self.parse_element()?);
            } else {
                text.push_str(&self.parse_text()?);
            }
        }
        Ok(XmlNode {
            name,
            attrs,
            children,
            text,
        })
    }

    fn parse_document(&mut self) -> Result<XmlNode, GuiExportError> {
        self.skip_misc()?;
        let root = self.parse_element()?;
        self.skip_misc()?;
        if self.pos != self.bytes.len() {
            return Err(self.error("unexpected text after the root element"));
        }
        Ok(root)
    }
}

fn node_to_value(node: &XmlNode) -> Result<Value, GuiExportError> {
    let kind = node.attrs.get("t").map(String::as_str);
    match kind {
        Some("s") => Ok(Value::String(node.text.clone())),
        Some("n") => {
            let number = node.text.trim().parse::<i64>().map_err(|_| {
                GuiExportError::Xml(format!("`{}` is not a whole number", node.text))
            })?;
            Ok(Value::Number(number.into()))
        }
        Some("b") => match node.text.trim() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            other => Err(GuiExportError::Xml(format!(
                "`{other}` is not true or false"
            ))),
        },
        Some("z") => Ok(Value::Null),
        Some("a") => {
            let mut items = Vec::new();
            for child in &node.children {
                items.push(node_to_value(child)?);
            }
            Ok(Value::Array(items))
        }
        Some("o") => {
            let mut map = Map::new();
            for child in &node.children {
                let key =
                    if child.name == "entry" {
                        child.attrs.get("name").cloned().ok_or_else(|| {
                            GuiExportError::Xml("map entry has no name".to_owned())
                        })?
                    } else {
                        child.name.clone()
                    };
                map.insert(key, node_to_value(child)?);
            }
            Ok(Value::Object(map))
        }
        Some(other) => Err(GuiExportError::Xml(format!("unknown value type `{other}`"))),
        None => Err(GuiExportError::Xml(format!(
            "element `<{}>` has no value type",
            node.name
        ))),
    }
}

fn root_object(node: &XmlNode) -> Result<Map<String, Value>, GuiExportError> {
    let mut map = Map::new();
    for child in &node.children {
        let key = if child.name == "entry" {
            child
                .attrs
                .get("name")
                .cloned()
                .ok_or_else(|| GuiExportError::Xml("map entry has no name".to_owned()))?
        } else {
            child.name.clone()
        };
        map.insert(key, node_to_value(child)?);
    }
    Ok(map)
}

/// Reads `gui/shared.xml` plus one `gui/<screen>.xml` per screen.
pub fn read_xml(files: &BTreeMap<String, Vec<u8>>) -> Result<GuiExport, GuiExportError> {
    let mut shared = None;
    let mut screens = Map::new();
    for (path, bytes) in files {
        if !path.ends_with(".xml") {
            continue;
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|error| GuiExportError::Xml(format!("{path} is not UTF-8: {error}")))?;
        let mut parser = XmlParser::new(text);
        let root = parser
            .parse_document()
            .map_err(|error| GuiExportError::Xml(format!("{path}: {error}")))?;
        match root.name.as_str() {
            "gui-shared" => {
                if shared.is_some() {
                    return Err(GuiExportError::Xml(
                        "more than one gui/shared.xml".to_owned(),
                    ));
                }
                let mut map = root_object(&root)?;
                map.remove("screens");
                shared = Some(map);
            }
            "screen" => {
                let map = root_object(&root)?;
                let key = map
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| GuiExportError::Xml(format!("{path} has no screen key")))?
                    .to_owned();
                if screens.insert(key.clone(), Value::Object(map)).is_some() {
                    return Err(GuiExportError::Xml(format!("duplicate screen `{key}`")));
                }
            }
            other => {
                return Err(GuiExportError::Xml(format!(
                    "{path}: unexpected root element `<{other}>`"
                )));
            }
        }
    }
    let mut shared =
        shared.ok_or_else(|| GuiExportError::Xml("missing gui/shared.xml".to_owned()))?;
    shared.insert("screens".to_owned(), Value::Object(screens));
    serde_json::from_value::<GuiExport>(Value::Object(shared))
        .map_err(|error| GuiExportError::Xml(error.to_string()))
}
