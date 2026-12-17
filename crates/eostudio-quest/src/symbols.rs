//! Go-to-state, find references and rename state.

use thiserror::Error;

use crate::ast::{Dialect, Quest, StateRefKind};
use crate::diagnostics::TextEdit;
use crate::parser::ParsedQuest;
use crate::span::Span;

/// A state definition location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub name: String,
    pub span: Span,
}

/// How a state name occurs in a quest source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateOccurrenceKind {
    /// `state Name` definition.
    Definition,
    /// `goto Name`.
    Goto,
    /// `SetState("Name")`.
    SetState,
}

/// One occurrence of a state name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateOccurrence {
    pub state: String,
    /// The state whose body contains this reference (empty for a definition).
    pub owner: String,
    /// Span of the replaceable state-name text (inside quotes for `SetState`).
    pub span: Span,
    /// Span of the whole token/construct for cursor hit-testing.
    pub token_span: Span,
    pub kind: StateOccurrenceKind,
}

/// Error from [`rename_state`].
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RenameError {
    #[error("unknown state '{0}'")]
    UnknownState(String),
    #[error("invalid state name '{name}': {reason}")]
    InvalidName { name: String, reason: String },
    #[error("state '{0}' already exists")]
    TargetExists(String),
}

/// Returns the state definition when `offset` is on a state definition name or on a `goto` /
/// `SetState` reference to a state.
pub fn goto_state(parsed: &ParsedQuest, offset: usize) -> Option<Location> {
    let dialect = parsed.dialect;
    let ast = &parsed.ast;
    for state in &ast.states {
        if state.name_span.start <= offset && offset <= state.name_span.end {
            return Some(Location {
                name: state.name.clone(),
                span: state.name_span,
            });
        }
        for state_ref in state.state_refs() {
            let hit = (state_ref.span.start <= offset && offset <= state_ref.span.end)
                || (state_ref.token_span.start <= offset && offset <= state_ref.token_span.end);
            if hit && let Some(target) = ast.state(dialect, &state_ref.name) {
                return Some(Location {
                    name: target.name.clone(),
                    span: target.name_span,
                });
            }
        }
    }
    None
}

/// Finds every occurrence of a state name (its definition and all references).
/// Returns an empty list when the state does not exist.
pub fn find_references(parsed: &ParsedQuest, state_name: &str) -> Vec<StateOccurrence> {
    let dialect = parsed.dialect;
    let ast = &parsed.ast;
    let key = dialect.state_key(state_name);
    let mut out = Vec::new();
    for state in &ast.states {
        if dialect.state_key(&state.name) == key {
            out.push(StateOccurrence {
                state: state.name.clone(),
                owner: String::new(),
                span: state.name_span,
                token_span: state.name_span,
                kind: StateOccurrenceKind::Definition,
            });
        }
    }
    for state in &ast.states {
        for state_ref in state.state_refs() {
            if dialect.state_key(&state_ref.name) == key {
                out.push(StateOccurrence {
                    state: state_ref.name.clone(),
                    owner: state.name.clone(),
                    span: state_ref.span,
                    token_span: state_ref.token_span,
                    kind: match state_ref.kind {
                        StateRefKind::Goto => StateOccurrenceKind::Goto,
                        StateRefKind::SetStateArg => StateOccurrenceKind::SetState,
                    },
                });
            }
        }
    }
    out.sort_by_key(|occurrence| (occurrence.span.start, occurrence.span.end));
    out
}

/// Finds the state whose definition or reference contains `offset`.
pub fn state_at(parsed: &ParsedQuest, offset: usize) -> Option<StateOccurrence> {
    let dialect = parsed.dialect;
    for state in &parsed.ast.states {
        if state.name_span.start <= offset && offset <= state.name_span.end {
            return Some(StateOccurrence {
                state: state.name.clone(),
                owner: String::new(),
                span: state.name_span,
                token_span: state.name_span,
                kind: StateOccurrenceKind::Definition,
            });
        }
        for state_ref in state.state_refs() {
            let hit = (state_ref.span.start <= offset && offset <= state_ref.span.end)
                || (state_ref.token_span.start <= offset && offset <= state_ref.token_span.end);
            if hit {
                return Some(StateOccurrence {
                    state: state_ref.name.clone(),
                    owner: state.name.clone(),
                    span: state_ref.span,
                    token_span: state_ref.token_span,
                    kind: match state_ref.kind {
                        StateRefKind::Goto => StateOccurrenceKind::Goto,
                        StateRefKind::SetStateArg => StateOccurrenceKind::SetState,
                    },
                });
            }
        }
    }
    let _ = dialect;
    None
}

/// Checks that `name` is a valid state identifier for the dialect.
pub fn validate_state_name(dialect: Dialect, name: &str) -> Result<(), RenameError> {
    if name.is_empty() {
        return Err(RenameError::InvalidName {
            name: name.to_owned(),
            reason: "the name is empty".to_owned(),
        });
    }
    match dialect {
        Dialect::EoPlus => {
            let mut chars = name.chars();
            let first = chars.next().unwrap_or('_');
            if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
                return Err(RenameError::InvalidName {
                    name: name.to_owned(),
                    reason: "must start with a letter, '_' or '$'".to_owned(),
                });
            }
            if !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
                return Err(RenameError::InvalidName {
                    name: name.to_owned(),
                    reason: "may contain only ASCII letters, digits and '_'".to_owned(),
                });
            }
        }
        Dialect::Original => {
            if name.chars().any(|ch| {
                ch.is_whitespace() || matches!(ch, '(' | ')' | ',' | ';' | '{' | '}' | '"')
            }) || name.starts_with("//")
                || name.starts_with('@')
            {
                return Err(RenameError::InvalidName {
                    name: name.to_owned(),
                    reason: "contains a character the original tokenizer splits on".to_owned(),
                });
            }
        }
    }
    if dialect == Dialect::Original {
        let lower = name.to_ascii_lowercase();
        if matches!(lower.as_str(), "questname" | "version" | "state") {
            return Err(RenameError::InvalidName {
                name: name.to_owned(),
                reason: format!("'{lower}' is a keyword of the original quest language"),
            });
        }
    }
    Ok(())
}

/// Renames a state definition and all `goto` / `SetState` references, returning non-overlapping
/// text edits sorted by position.
pub fn rename_state(
    parsed: &ParsedQuest,
    old_name: &str,
    new_name: &str,
) -> Result<Vec<TextEdit>, RenameError> {
    let dialect = parsed.dialect;
    let old_key = dialect.state_key(old_name);
    let Some(_) = parsed
        .ast
        .states
        .iter()
        .find(|state| dialect.state_key(&state.name) == old_key)
    else {
        return Err(RenameError::UnknownState(old_name.to_owned()));
    };
    validate_state_name(dialect, new_name)?;
    let new_key = dialect.state_key(new_name);
    if new_key != old_key
        && parsed
            .ast
            .states
            .iter()
            .any(|state| dialect.state_key(&state.name) == new_key)
    {
        return Err(RenameError::TargetExists(new_name.to_owned()));
    }
    let occurrences = find_references(parsed, old_name);
    let edits: Vec<TextEdit> = occurrences
        .into_iter()
        .map(|occurrence| TextEdit::new(occurrence.span, new_name))
        .collect();
    Ok(merge_edits(edits))
}

/// Renames a state in `source` and returns the new text plus the edits.
pub fn rename_state_in_source(
    source: &str,
    dialect: Dialect,
    old_name: &str,
    new_name: &str,
) -> Result<(String, Vec<TextEdit>), RenameError> {
    let parsed = crate::parser::parse(source, dialect);
    let edits = rename_state(&parsed, old_name, new_name)?;
    let text = TextEdit::apply_all(source, &edits);
    Ok((text, edits))
}

/// Removes duplicate edits (for example when a broken state has zero-length spans) and sorts.
fn merge_edits(mut edits: Vec<TextEdit>) -> Vec<TextEdit> {
    edits.sort_by_key(|edit| (edit.span.start, edit.span.end));
    let mut out: Vec<TextEdit> = Vec::with_capacity(edits.len());
    for edit in edits {
        if let Some(last) = out.last()
            && last.span == edit.span
        {
            continue;
        }
        out.push(edit);
    }
    out
}

/// Helper for the state-flow graph: the edges a state can take, by target name.
pub fn state_transitions(ast: &Quest) -> Vec<(String, Vec<String>)> {
    ast.states
        .iter()
        .map(|state| {
            let mut targets = Vec::new();
            for state_ref in state.state_refs() {
                if !targets.contains(&state_ref.name) {
                    targets.push(state_ref.name);
                }
            }
            for entry in &state.entries {
                for call in entry.calls() {
                    let target = match call.name.as_str() {
                        "end" => Some("end"),
                        "reset" | "resetdaily" => Some("done"),
                        _ => None,
                    };
                    if let Some(target) = target
                        && !targets.iter().any(|existing| existing == target)
                    {
                        targets.push(target.to_owned());
                    }
                }
            }
            (state.name.clone(), targets)
        })
        .collect()
}
