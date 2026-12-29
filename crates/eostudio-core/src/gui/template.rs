//! Text templates: `{value}`, `{value|capitalize}`, `{text:Name}` and `{{`.

use std::collections::BTreeMap;

use super::model::GuiValue;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplatePart {
    Literal(String),
    Value {
        key: String,
        filter: Option<TemplateFilter>,
    },
    Text(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateFilter {
    Capitalize,
    Lower,
    Upper,
}

/// Parses a template, returning the parts and the first plain-language error.
pub fn parse_template(template: &str) -> Result<Vec<TemplatePart>, String> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    literal.push('{');
                    continue;
                }
                if !literal.is_empty() {
                    parts.push(TemplatePart::Literal(std::mem::take(&mut literal)));
                }
                let mut inner = String::new();
                let mut closed = false;
                for next in chars.by_ref() {
                    if next == '}' {
                        closed = true;
                        break;
                    }
                    inner.push(next);
                }
                if !closed {
                    return Err(format!("unclosed `{{` in template `{template}`"));
                }
                if inner.is_empty() {
                    return Err(format!("empty placeholder in template `{template}`"));
                }
                if let Some(name) = inner.strip_prefix("text:") {
                    if name.is_empty() {
                        return Err(format!("empty text name in template `{template}`"));
                    }
                    parts.push(TemplatePart::Text(name.to_owned()));
                    continue;
                }
                let (key, filter) = match inner.split_once('|') {
                    Some((key, filter)) => {
                        let filter = match filter {
                            "capitalize" => TemplateFilter::Capitalize,
                            "lower" => TemplateFilter::Lower,
                            "upper" => TemplateFilter::Upper,
                            other => {
                                return Err(format!(
                                    "unknown template filter `{other}` (expected capitalize, lower or upper)"
                                ));
                            }
                        };
                        (key.trim(), Some(filter))
                    }
                    None => (inner.trim(), None),
                };
                if key.is_empty() {
                    return Err(format!("empty value name in template `{template}`"));
                }
                if key.contains('}') || key.contains('{') {
                    return Err(format!(
                        "invalid value name `{key}` in template `{template}`"
                    ));
                }
                parts.push(TemplatePart::Value {
                    key: key.to_owned(),
                    filter,
                });
            }
            '}' => {
                if chars.peek() == Some(&'}') {
                    chars.next();
                }
                literal.push('}');
            }
            other => literal.push(other),
        }
    }
    if !literal.is_empty() {
        parts.push(TemplatePart::Literal(literal));
    }
    Ok(parts)
}

/// Evaluates a parsed template. Missing values become empty text.
pub fn render_parts(
    parts: &[TemplatePart],
    mut lookup: impl FnMut(&str) -> Option<GuiValue>,
    texts: &BTreeMap<String, String>,
) -> String {
    let mut out = String::new();
    for part in parts {
        match part {
            TemplatePart::Literal(text) => out.push_str(text),
            TemplatePart::Text(name) => {
                if let Some(text) = texts.get(name) {
                    out.push_str(text);
                }
            }
            TemplatePart::Value { key, filter } => {
                let value = lookup(key);
                let mut text = match value {
                    Some(GuiValue::Text(text)) => text,
                    Some(GuiValue::Number(number)) => number.to_string(),
                    Some(GuiValue::Flag(flag)) => flag.to_string(),
                    Some(GuiValue::List(_)) | Some(GuiValue::Map(_)) | None => String::new(),
                };
                if let Some(filter) = filter {
                    text = match filter {
                        TemplateFilter::Capitalize => capitalize(&text),
                        TemplateFilter::Lower => text.to_lowercase(),
                        TemplateFilter::Upper => text.to_uppercase(),
                    };
                }
                out.push_str(&text);
            }
        }
    }
    out
}

/// Renders a template with the supplied value lookup and resolved strings.
pub fn render_template(
    template: &str,
    lookup: impl FnMut(&str) -> Option<GuiValue>,
    texts: &BTreeMap<String, String>,
) -> String {
    match parse_template(template) {
        Ok(parts) => render_parts(&parts, lookup, texts),
        Err(_) => template.to_owned(),
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}
