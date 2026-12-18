//! Quest source highlighting, reference chips and diagnostic squiggles.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevel::{Chip, Color, Decoration, DecorationStyle, Image, Span};
use eostudio_quest::{
    Analysis, CallKind, Diagnostic, Dialect, ParamType, Severity, Token, TokenKind, lex,
};

use super::env::QuestEnvView;

const KEYWORD: Color = Color::rgb(0x00_00_80);
const STATE: Color = Color::rgb(0x00_70_70);
const ACTION: Color = Color::rgb(0x70_10_70);
const RULE: Color = Color::rgb(0x80_50_00);
const STRING: Color = Color::rgb(0x90_20_20);
const NUMBER: Color = Color::rgb(0x00_70_30);
const COMMENT: Color = Color::rgb(0x70_70_70);
const REFERENCE: Color = Color::rgb(0x10_30_70);

const CHIP_BACKGROUND: Color = Color::rgb(0xe6_ee_fa);
const CHIP_BORDER: Color = Color::rgb(0x80_98_c0);
const CHIP_TEXT: Color = Color::rgb(0x10_30_70);

const ERROR_COLOR: Color = Color::rgb(0xc0_00_00);
const WARNING_COLOR: Color = Color::rgb(0x00_80_00);
const INFO_COLOR: Color = Color::rgb(0x00_60_c0);

#[derive(Debug)]
struct HighlightSets {
    dialect: Dialect,
    keywords: HashSet<String>,
    states: HashSet<String>,
    actions: HashSet<String>,
    rules: HashSet<String>,
}

fn keyword_list(dialect: Dialect) -> &'static [&'static str] {
    match dialect {
        Dialect::Original => &[
            "main",
            "state",
            "questname",
            "version",
            "desc",
            "action",
            "rule",
            "goto",
            "true",
            "false",
        ],
        Dialect::EoPlus => &[
            "main",
            "state",
            "questname",
            "version",
            "hidden",
            "hidden_end",
            "disabled",
            "desc",
            "action",
            "rule",
            "goal",
            "if",
            "elseif",
            "elif",
            "else",
            "goto",
            "true",
            "false",
        ],
    }
}

/// Builds the per-line highlighter for a parsed quest. The memo calls it with one line at a
/// time; quest lexical constructs (comments, strings, numbers, references) do not cross
/// lines, and identifiers are classified with the file's state names and the catalogue.
pub fn highlighter(analysis: &Analysis, snapshot: &QuestEnvView<'_>) -> bevel::Highlighter {
    let dialect = analysis.dialect();
    let mut states = HashSet::new();
    for state in &analysis.ast().states {
        if !state.name.is_empty() {
            states.insert(dialect.state_key(&state.name));
        }
    }
    let mut actions = HashSet::new();
    let mut rules = HashSet::new();
    for entry in snapshot.catalog().actions() {
        actions.insert(entry.name.to_ascii_lowercase());
    }
    for entry in snapshot.catalog().rules() {
        rules.insert(entry.name.to_ascii_lowercase());
    }
    let sets = Arc::new(HighlightSets {
        dialect,
        keywords: keyword_list(dialect)
            .iter()
            .map(|word| (*word).to_owned())
            .collect(),
        states,
        actions,
        rules,
    });
    Box::new(move |line: &str, spans: &mut Vec<Span>| {
        let stream = lex(line, sets.dialect);
        for token in &stream.tokens {
            let Some((start, end, color, bold)) = token_style(token, line, &sets) else {
                continue;
            };
            let span = Span {
                start,
                end,
                color: Some(color),
                bold,
            };
            spans.push(span);
        }
    })
}

fn token_style(
    token: &Token,
    line: &str,
    sets: &HighlightSets,
) -> Option<(usize, usize, Color, bool)> {
    let start_byte = token.span.start.min(line.len());
    let end_byte = token.span.end.min(line.len());
    let start = line[..start_byte].chars().count();
    let end = line[..end_byte].chars().count();
    if start >= end {
        return None;
    }
    match &token.kind {
        TokenKind::Comment => Some((start, end, COMMENT, false)),
        TokenKind::String { .. } => Some((start, end, STRING, false)),
        TokenKind::Number(_) | TokenKind::Bool(_) => Some((start, end, NUMBER, false)),
        TokenKind::Ref(_) => Some((start, end, REFERENCE, true)),
        TokenKind::Ident(raw) => {
            let lower = raw.to_ascii_lowercase();
            if sets.keywords.contains(&lower) {
                Some((start, end, KEYWORD, true))
            } else if sets.states.contains(&sets.dialect.state_key(raw)) {
                Some((start, end, STATE, true))
            } else if sets.actions.contains(&lower) {
                Some((start, end, ACTION, false))
            } else if sets.rules.contains(&lower) {
                Some((start, end, RULE, false))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Byte offsets where each logical line starts.
fn line_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (index, byte) in source.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(index + 1);
        }
    }
    starts
}

fn line_of(starts: &[usize], byte: usize) -> usize {
    match starts.binary_search(&byte) {
        Ok(found) => found,
        Err(insert) => insert.saturating_sub(1),
    }
}

fn char_col(line: &str, byte: usize) -> usize {
    let byte = byte.min(line.len());
    let mut cut = byte;
    while cut > 0 && !line.is_char_boundary(cut) {
        cut -= 1;
    }
    line[..cut].chars().count()
}

fn line_text<'a>(source: &'a str, starts: &[usize], line: usize) -> &'a str {
    let start = starts.get(line).copied().unwrap_or(source.len());
    let end = starts
        .get(line + 1)
        .map_or(source.len(), |next| next.saturating_sub(1))
        .min(source.len());
    source.get(start..end.max(start)).unwrap_or("")
}

/// Builds the diagnostic squiggles for an analysis (errors red, warnings green, info blue).
pub fn decorations(analysis: &Analysis) -> Vec<Decoration> {
    let source = analysis.source();
    let starts = line_starts(source);
    let mut out = Vec::new();
    for diagnostic in &analysis.diagnostics {
        let color = match diagnostic.severity {
            Severity::Error => ERROR_COLOR,
            Severity::Warning => WARNING_COLOR,
            Severity::Info => INFO_COLOR,
        };
        let hint = format!("{}: {}", diagnostic.severity.as_str(), diagnostic.message);
        for decoration in diagnostic_decorations(diagnostic, source, &starts, color, &hint) {
            out.push(decoration);
        }
    }
    out
}

fn diagnostic_decorations(
    diagnostic: &Diagnostic,
    source: &str,
    starts: &[usize],
    color: Color,
    hint: &str,
) -> Vec<Decoration> {
    let span = diagnostic.span;
    let start_byte = span.start.min(source.len());
    let end_byte = span.end.max(start_byte).min(source.len());
    let start_line = line_of(starts, start_byte);
    let end_line = if end_byte > start_byte {
        line_of(starts, end_byte.saturating_sub(1).max(start_byte))
    } else {
        start_line
    };
    let mut out = Vec::new();
    for line_index in start_line..=end_line {
        let line = line_text(source, starts, line_index);
        let line_start = starts[line_index];
        let line_end_byte = line_start + line.len();
        let from_byte = start_byte.max(line_start).min(line_end_byte);
        let to_byte = end_byte.min(line_end_byte).max(from_byte);
        let start = char_col(line, from_byte.saturating_sub(line_start));
        let mut end = char_col(line, to_byte.saturating_sub(line_start));
        if span.is_empty() || (end == start && line_index == start_line) {
            let width = line.chars().count();
            if width == 0 {
                continue;
            }
            end = (start + 1).min(width);
            if end == start {
                continue;
            }
        }
        if end > start {
            out.push(
                Decoration::new((line_index, start, end), DecorationStyle::Squiggle(color))
                    .hint(hint.to_owned()),
            );
        }
    }
    out
}

/// Builds the chips for symbolic references in the source.
pub fn chips(analysis: &Analysis, snapshot: &QuestEnvView<'_>) -> Vec<Chip> {
    let source = analysis.source();
    let starts = line_starts(source);
    let dialect = analysis.dialect();
    let mut param_by_span: HashMap<(usize, usize), ParamType> = HashMap::new();
    for state in &analysis.ast().states {
        for entry in &state.entries {
            let mut calls = Vec::new();
            if let Some(condition) = &entry.condition {
                calls.push((condition, CallKind::Rule));
            }
            if let Some(action) = entry.action_call() {
                calls.push((action, CallKind::Action));
            }
            for (call, role) in calls {
                let eostudio_quest::catalog::CallClassification::Valid(definition) =
                    snapshot.catalog().classify_call(&call.name, role, dialect)
                else {
                    continue;
                };
                for (index, arg) in call.args.iter().enumerate() {
                    if let Some(param) = definition.param(index)
                        && arg.value.is_ref()
                    {
                        param_by_span.insert((arg.span.start, arg.span.end), param.ty);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    for token in &analysis.parsed.tokens {
        let TokenKind::Ref(reference) = &token.kind else {
            continue;
        };
        let line_index = line_of(&starts, token.span.start.min(source.len()));
        let line = line_text(source, &starts, line_index);
        let start = char_col(line, token.span.start.saturating_sub(starts[line_index]));
        let end_byte = token.span.end.min(source.len());
        let end = char_col(line, end_byte.saturating_sub(starts[line_index]));
        if end <= start {
            continue;
        }
        let param = param_by_span
            .get(&(token.span.start, token.span.end))
            .copied()
            .unwrap_or_else(|| ParamType::from_ref_kind(reference.kind));
        let Some(label) = snapshot.resolved_display(param, &reference.key) else {
            continue;
        };
        let icon: Image = snapshot.icon(reference.kind, &reference.key);
        out.push(
            Chip::new((line_index, start, end), CHIP_BACKGROUND)
                .label(label, CHIP_TEXT)
                .border(CHIP_BORDER)
                .image(icon),
        );
    }
    out
}
