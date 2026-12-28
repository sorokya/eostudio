//! Quest source highlighting, reference chips and diagnostic squiggles.

use std::collections::HashSet;
use std::sync::Arc;

use bevel::{Chip, Color, Decoration, DecorationStyle, Image, Span};
use eostudio_quest::{Analysis, Dialect, ParamType, RefKind, Token, TokenKind, lex};

use super::env::QuestEnvView;
use super::issues::QuestIssue;
use super::refs::RefOccurrence;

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

fn decorations_for(
    issue: &QuestIssue,
    source: &str,
    starts: &[usize],
    hint: &str,
) -> Vec<Decoration> {
    let span = issue.span;
    let start_byte = span.start.min(source.len());
    let end_byte = span.end.max(start_byte).min(source.len());
    let start_line = line_of(starts, start_byte);
    let end_line = if end_byte > start_byte {
        line_of(starts, end_byte.saturating_sub(1).max(start_byte))
    } else {
        start_line
    };
    let color = issue.color();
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

/// Builds decorations for issues against their source text.
pub fn decorations_for_source(issues: &[QuestIssue], source: &str) -> Vec<Decoration> {
    let starts = line_starts(source);
    let mut out = Vec::new();
    for issue in issues {
        let hint = issue.hint();
        out.extend(decorations_for(issue, source, &starts, &hint));
    }
    out
}

/// A chip plus the reference token it draws.
#[derive(Debug, Clone)]
pub struct ChipRef {
    /// Byte span of the reference token in the source.
    pub span: eostudio_quest::Span,
    pub kind: RefKind,
    pub key: String,
    pub param: ParamType,
    /// The record's display name shown in the chip and named in its menu.
    pub display: String,
}

/// Builds the chips for resolved symbolic references and the metadata the app maps back to
/// the source tokens.
pub fn chips(
    analysis: &Analysis,
    snapshot: &QuestEnvView<'_>,
    occurrences: &[RefOccurrence],
) -> (Vec<Chip>, Vec<ChipRef>) {
    let source = analysis.source();
    let starts = line_starts(source);
    let mut chips = Vec::new();
    let mut refs = Vec::new();
    for occurrence in occurrences {
        if !occurrence.resolved {
            continue;
        }
        let Some(label) = occurrence.display.clone() else {
            continue;
        };
        let token_start = occurrence.span.start.min(source.len());
        let line_index = line_of(&starts, token_start);
        let line = line_text(source, &starts, line_index);
        let start = char_col(line, token_start.saturating_sub(starts[line_index]));
        let end_byte = occurrence.span.end.min(source.len());
        let end = char_col(line, end_byte.saturating_sub(starts[line_index]));
        if end <= start {
            continue;
        }
        let icon: Image = snapshot.icon(occurrence.kind, &occurrence.key);
        let range = (line_index, start, end);
        chips.push(
            Chip::new(range, CHIP_BACKGROUND)
                .label(label.clone(), CHIP_TEXT)
                .border(CHIP_BORDER)
                .image(icon),
        );
        refs.push(ChipRef {
            span: occurrence.span,
            kind: occurrence.kind,
            key: occurrence.key.clone(),
            param: occurrence.param,
            display: label,
        });
    }
    (chips, refs)
}
