//! Symbolic reference occurrences in a quest source, shared by the text chips, the Used in
//! This Quest panel and the diagnostics.

use std::collections::HashMap;

use eostudio_quest::{
    Analysis, CallKind, ParamType, RefKind, Span, TokenKind, catalog::CallClassification,
};

use super::env::QuestEnvView;

/// One `@kind:key` reference token with its context.
#[derive(Debug, Clone)]
pub struct RefOccurrence {
    /// Byte span of the whole reference token.
    pub span: Span,
    pub kind: RefKind,
    pub key: String,
    pub param: ParamType,
    /// The record's display name when the reference resolves.
    pub display: Option<String>,
    /// The state whose body contains the reference.
    pub state: String,
    /// One-based source line.
    pub line: u32,
    /// True when a record with this kind and key exists.
    pub resolved: bool,
}

/// Maps every reference argument's byte span to its catalogue parameter type.
pub fn param_by_span(
    analysis: &Analysis,
    env: &QuestEnvView<'_>,
) -> HashMap<(usize, usize), ParamType> {
    let mut out = HashMap::new();
    let dialect = analysis.dialect();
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
                let CallClassification::Valid(definition) =
                    env.catalog().classify_call(&call.name, role, dialect)
                else {
                    continue;
                };
                for (index, arg) in call.args.iter().enumerate() {
                    if let Some(param) = definition.param(index)
                        && arg.value.is_ref()
                    {
                        out.insert((arg.span.start, arg.span.end), param.ty);
                    }
                }
            }
        }
    }
    out
}

/// Finds the enclosing state's name for a byte offset.
pub fn state_at_byte(analysis: &Analysis, byte: usize) -> String {
    let byte = byte.min(analysis.source().len());
    analysis
        .ast()
        .states
        .iter()
        .find(|state| state.span.start <= byte && byte <= state.span.end.max(state.span.start))
        .map(|state| state.name.clone())
        .unwrap_or_default()
}

/// Lists every reference token in source order, resolved or not.
pub fn occurrences(analysis: &Analysis, env: &QuestEnvView<'_>) -> Vec<RefOccurrence> {
    let params = param_by_span(analysis, env);
    let source = analysis.source();
    let mut out = Vec::new();
    for token in &analysis.parsed.tokens {
        let TokenKind::Ref(reference) = &token.kind else {
            continue;
        };
        let param = params
            .get(&(token.span.start, token.span.end))
            .copied()
            .unwrap_or_else(|| ParamType::from_ref_kind(reference.kind));
        let display = env.resolved_display(param, &reference.key);
        let resolved = display.is_some() || env.record_exists(reference.kind, &reference.key);
        let state = state_at_byte(analysis, token.span.start);
        let line = analysis
            .parsed
            .line_col(token.span.start.min(source.len()))
            .line;
        out.push(RefOccurrence {
            span: token.span,
            kind: reference.kind,
            key: reference.key.clone(),
            param,
            display,
            state,
            line,
            resolved,
        });
    }
    out
}

/// The reference token containing `byte`, if any.
pub fn occurrence_at(
    analysis: &Analysis,
    env: &QuestEnvView<'_>,
    byte: usize,
) -> Option<RefOccurrence> {
    occurrences(analysis, env)
        .into_iter()
        .find(|occurrence| occurrence.span.start <= byte && byte <= occurrence.span.end)
}

/// A plural, Title Case name for a reference kind, derived from the language core's kind
/// name so new reference kinds appear without a code change.
pub fn kind_plural(kind: RefKind) -> String {
    match kind.name() {
        "npc" => "NPCs".to_owned(),
        "item" => "Items".to_owned(),
        "map" => "Maps".to_owned(),
        "class" => "Classes".to_owned(),
        "spell" => "Spells".to_owned(),
        "quest" => "Quests".to_owned(),
        other => {
            let mut chars = other.chars();
            let mut out = String::new();
            if let Some(first) = chars.next() {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            }
            out.push('s');
            out
        }
    }
}

/// A singular, Title Case name for a reference kind.
pub fn kind_singular(kind: RefKind) -> String {
    match kind.name() {
        "npc" => "NPC".to_owned(),
        "item" => "Item".to_owned(),
        "map" => "Map".to_owned(),
        "class" => "Class".to_owned(),
        "spell" => "Spell".to_owned(),
        "quest" => "Quest".to_owned(),
        other => {
            let mut chars = other.chars();
            let mut out = String::new();
            if let Some(first) = chars.next() {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            }
            out
        }
    }
}

/// A stable sort order for the panel's groups: NPCs, Items, Maps, Classes, Spells,
/// Quests, then any new kind the language core adds.
pub fn kind_order(kind: RefKind) -> usize {
    match kind.name() {
        "npc" => 0,
        "item" => 1,
        "map" => 2,
        "class" => 3,
        "spell" => 4,
        "quest" => 5,
        _ => 6,
    }
}
