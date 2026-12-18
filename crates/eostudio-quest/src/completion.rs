//! Completion engine: keywords, actions/rules, states and typed argument candidates.

use serde::{Deserialize, Serialize};

use crate::ast::Dialect;
use crate::catalog::{CallKind, Catalog, ParamType};
use crate::env::QuestEnv;
use crate::lexer::{Token, TokenKind, lex};
use crate::parser::parse;
use crate::span::Span;

/// What a completion item inserts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompletionItemKind {
    Keyword,
    Action,
    Rule,
    State,
    Reference,
}

/// One completion candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    pub kind: CompletionItemKind,
    pub detail: Option<String>,
    pub documentation: Option<String>,
    pub insert_text: String,
}

impl CompletionItem {
    pub fn new(
        label: impl Into<String>,
        kind: CompletionItemKind,
        insert_text: impl Into<String>,
    ) -> Self {
        let label = label.into();
        Self {
            insert_text: insert_text.into(),
            label,
            kind,
            detail: None,
            documentation: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn with_documentation(mut self, documentation: impl Into<String>) -> Self {
        self.documentation = Some(documentation.into());
        self
    }
}

/// The syntactic position at the cursor, exposed so the UI can pick special widgets
/// (for example the map picker for coordinate parameters).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionContext {
    Global,
    Main,
    State {
        name: String,
    },
    Action,
    Rule,
    RuleAction,
    StateName,
    Argument {
        function: String,
        kind: CallKind,
        index: usize,
        param: Option<ParamType>,
    },
    Unknown,
}

/// Completion results for a cursor offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionResult {
    pub items: Vec<CompletionItem>,
    /// The byte range the selected item's `insert_text` replaces (the typed prefix).
    pub replace: Span,
    pub context: CompletionContext,
}

/// Completes at `offset` in `source` using the catalogue and optional project lookups.
pub fn complete(
    source: &str,
    offset: usize,
    dialect: Dialect,
    catalog: &Catalog,
    env: Option<&dyn QuestEnv>,
) -> CompletionResult {
    let offset = clamp_char_boundary(source, offset);
    let parsed = parse(source, dialect);

    // Inside a string literal the prefix is the text typed inside the quotes.
    let string_inner = parsed.tokens.iter().find_map(|token| match &token.kind {
        TokenKind::String { inner_span, .. }
            if inner_span.start <= offset && offset <= inner_span.end =>
        {
            Some(*inner_span)
        }
        _ => None,
    });

    let (prefix_start_limit, allowed): (usize, fn(char) -> bool) = match string_inner {
        Some(inner) => (inner.start, |ch: char| {
            ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
        }),
        None => (0, |ch: char| {
            ch.is_ascii_alphanumeric() || matches!(ch, '_' | '$' | '@' | ':' | '-' | '.' | '/')
        }),
    };
    let mut start = offset;
    for (index, ch) in source[..offset].char_indices().rev() {
        if index < prefix_start_limit {
            break;
        }
        if allowed(ch) {
            start = index;
        } else {
            break;
        }
    }
    let replace_start = start;
    let limit = string_inner.map(|inner| inner.end).unwrap_or(source.len());
    let mut end = offset;
    for (index, ch) in source[offset..].char_indices() {
        let absolute = offset + index;
        if absolute >= limit || !allowed(ch) {
            break;
        }
        end = absolute + ch.len_utf8();
    }
    let replace = Span::new(replace_start, end);
    let prefix = source.get(replace_start..offset).unwrap_or("");

    let scan = scan_before(&parsed.tokens, replace_start, dialect, catalog);
    let context = scan.context(catalog);
    let mut items = Vec::new();
    match &context {
        CompletionContext::Global => {
            let keywords: &[&str] = match dialect {
                Dialect::Original => &["Main", "state", "questname", "version"],
                Dialect::EoPlus => &["main", "state"],
            };
            push_keywords(&mut items, keywords, prefix);
        }
        CompletionContext::Main => {
            let keywords: &[&str] = match dialect {
                Dialect::Original => &["questname", "version"],
                Dialect::EoPlus => &["questname", "version", "hidden", "hidden_end", "disabled"],
            };
            push_keywords(&mut items, keywords, prefix);
        }
        CompletionContext::State { .. } => {
            let mut keywords: Vec<&str> = vec!["desc", "action", "rule"];
            if dialect == Dialect::EoPlus {
                keywords.extend(["goal", "if", "elseif", "elif", "else"]);
                push_keywords(&mut items, &keywords, prefix);
            } else {
                push_keywords(&mut items, &keywords, prefix);
                // The original language also allows bare action/rule calls inside a state.
                push_catalog_items(
                    &mut items,
                    catalog.actions_for(dialect),
                    CompletionItemKind::Action,
                    prefix,
                );
                push_catalog_items(
                    &mut items,
                    catalog.rules_for(dialect),
                    CompletionItemKind::Rule,
                    prefix,
                );
            }
        }
        CompletionContext::Action => {
            push_catalog_items(
                &mut items,
                catalog.actions_for(dialect),
                CompletionItemKind::Action,
                prefix,
            );
        }
        CompletionContext::Rule => {
            push_catalog_items(
                &mut items,
                catalog.rules_for(dialect),
                CompletionItemKind::Rule,
                prefix,
            );
        }
        CompletionContext::RuleAction => {
            if matches_prefix("goto", prefix) {
                items.push(CompletionItem::new(
                    "goto",
                    CompletionItemKind::Keyword,
                    "goto",
                ));
            }
            if dialect == Dialect::EoPlus {
                push_catalog_items(
                    &mut items,
                    catalog.actions_for(dialect),
                    CompletionItemKind::Action,
                    prefix,
                );
            }
        }
        CompletionContext::StateName => {
            push_state_items(&mut items, &parsed.ast.states, dialect, prefix);
        }
        CompletionContext::Argument { param, .. } => {
            if let Some(param) = param {
                if *param == ParamType::State {
                    push_state_items(&mut items, &parsed.ast.states, dialect, prefix);
                } else if param.is_reference() {
                    push_reference_items(&mut items, *param, env, prefix);
                }
                // Coordinates: the UI uses the Argument context param type to open the map
                // picker ("Pick on map…"); no text candidates are produced here.
            }
        }
        CompletionContext::Unknown => {}
    }
    CompletionResult {
        items,
        replace,
        context,
    }
}

/// Convenience: completes with the catalogue and lookups from `env`.
pub fn complete_with_env(
    source: &str,
    offset: usize,
    dialect: Dialect,
    env: &dyn QuestEnv,
) -> CompletionResult {
    complete(source, offset, dialect, env.catalog(), Some(env))
}

fn clamp_char_boundary(source: &str, offset: usize) -> usize {
    let mut offset = offset.min(source.len());
    while offset > 0 && !source.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

fn matches_prefix(label: &str, prefix: &str) -> bool {
    prefix.is_empty()
        || label
            .to_ascii_lowercase()
            .starts_with(&prefix.to_ascii_lowercase())
}

fn push_keywords(items: &mut Vec<CompletionItem>, keywords: &[&str], prefix: &str) {
    for keyword in keywords {
        if matches_prefix(keyword, prefix) {
            items.push(CompletionItem::new(
                *keyword,
                CompletionItemKind::Keyword,
                *keyword,
            ));
        }
    }
}

fn push_catalog_items<'a>(
    items: &mut Vec<CompletionItem>,
    entries: impl Iterator<Item = &'a crate::catalog::CatalogEntry>,
    kind: CompletionItemKind,
    prefix: &str,
) {
    for entry in entries {
        if matches_prefix(&entry.name, prefix) {
            items.push(
                CompletionItem::new(entry.name.clone(), kind, entry.name.clone())
                    .with_detail(entry.signature())
                    .with_documentation(entry.doc.clone()),
            );
        }
    }
}

fn push_state_items(
    items: &mut Vec<CompletionItem>,
    states: &[crate::ast::State],
    _dialect: Dialect,
    prefix: &str,
) {
    for state in states {
        if state.name.is_empty() || !matches_prefix(&state.name, prefix) {
            continue;
        }
        items.push(
            CompletionItem::new(
                state.name.clone(),
                CompletionItemKind::State,
                state.name.clone(),
            )
            .with_detail("state"),
        );
    }
}

fn push_reference_items(
    items: &mut Vec<CompletionItem>,
    param: ParamType,
    env: Option<&dyn QuestEnv>,
    prefix: &str,
) {
    let Some(env) = env else {
        return;
    };
    let Some(kind) = param.ref_kind() else {
        return;
    };
    let mut candidates = env.list_keys(param);
    candidates.sort_by(|left, right| left.key.cmp(&right.key));
    let key_prefix = if let Some(rest) = prefix.strip_prefix('@') {
        // Before the colon the user is typing the sigil (or a partial one); show all keys
        // for the expected kind.
        rest.split_once(':').map(|(_, key)| key).unwrap_or("")
    } else {
        prefix
    };
    for candidate in candidates {
        if !key_prefix.is_empty()
            && !candidate
                .key
                .to_ascii_lowercase()
                .starts_with(&key_prefix.to_ascii_lowercase())
        {
            continue;
        }
        let text = format!("@{}:{}", kind.name(), candidate.key);
        let mut item = CompletionItem::new(text.clone(), CompletionItemKind::Reference, text)
            .with_detail(
                candidate
                    .display
                    .clone()
                    .unwrap_or_else(|| candidate.key.clone()),
            );
        if let Some(display) = candidate.display {
            item = item.with_documentation(display);
        }
        items.push(item);
    }
}

// -------------------------------------------------------------------------------------------
// Lightweight syntactic scanner
// -------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    Main,
    State(String),
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CallRole {
    Action,
    RuleCondition,
    Bare,
    Unknown,
}

#[derive(Debug, Clone)]
pub(crate) struct CallFrame {
    pub name: String,
    pub role: CallRole,
    pub arg_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ScanMode {
    Top,
    MainKey,
    MainValue,
    StateEntry,
    AfterActionKeyword,
    AfterRuleKeyword,
    AfterRuleCondition,
    AfterElseKeyword,
    AfterGoto,
    ExpectDescValue,
    AfterStateKeyword,
}

#[derive(Debug, Clone)]
pub(crate) struct ScanState {
    pub blocks: Vec<Block>,
    pub parens: Vec<CallFrame>,
    pub mode: ScanMode,
    pub pending_call: Option<(String, CallRole)>,
    pub pending_block: Option<Block>,
}

impl ScanState {
    pub fn context(&self, catalog: &Catalog) -> CompletionContext {
        if let Some(frame) = self.parens.last() {
            let entry = match frame.role {
                CallRole::Action => catalog.entry(CallKind::Action, &frame.name),
                CallRole::RuleCondition => catalog.entry(CallKind::Rule, &frame.name),
                CallRole::Bare | CallRole::Unknown => catalog
                    .entry(CallKind::Action, &frame.name)
                    .or_else(|| catalog.entry(CallKind::Rule, &frame.name)),
            };
            let kind = entry.map(|entry| entry.kind).unwrap_or(match frame.role {
                CallRole::RuleCondition => CallKind::Rule,
                _ => CallKind::Action,
            });
            let param = entry
                .and_then(|entry| entry.param(frame.arg_index))
                .map(|param| param.ty);
            return CompletionContext::Argument {
                function: entry
                    .map(|entry| entry.name.clone())
                    .unwrap_or_else(|| frame.name.clone()),
                kind,
                index: frame.arg_index,
                param,
            };
        }
        let state_name = self.blocks.iter().rev().find_map(|block| match block {
            Block::State(name) => Some(name.clone()),
            _ => None,
        });
        match self.mode {
            ScanMode::Top | ScanMode::AfterStateKeyword => CompletionContext::Global,
            ScanMode::MainKey | ScanMode::MainValue => CompletionContext::Main,
            ScanMode::StateEntry => match state_name {
                Some(name) => CompletionContext::State { name },
                None => CompletionContext::Global,
            },
            ScanMode::AfterActionKeyword | ScanMode::AfterElseKeyword => CompletionContext::Action,
            ScanMode::AfterRuleKeyword => CompletionContext::Rule,
            ScanMode::AfterRuleCondition => CompletionContext::RuleAction,
            ScanMode::AfterGoto => CompletionContext::StateName,
            ScanMode::ExpectDescValue => match state_name {
                Some(name) => CompletionContext::State { name },
                None => CompletionContext::Unknown,
            },
        }
    }
}

pub(crate) fn scan_before(
    tokens: &[Token],
    before: usize,
    dialect: Dialect,
    catalog: &Catalog,
) -> ScanState {
    let mut state = ScanState {
        blocks: Vec::new(),
        parens: Vec::new(),
        mode: ScanMode::Top,
        pending_call: None,
        pending_block: None,
    };
    let mut pending_state_keyword = false;
    for token in tokens {
        if token.kind.is_trivia() || token.kind == TokenKind::EndOfFile || token.span.end > before {
            continue;
        }
        match &token.kind {
            TokenKind::Symbol('{') => {
                let block = state.pending_block.take().unwrap_or(Block::Other);
                pending_state_keyword = false;
                state.blocks.push(block.clone());
                state.mode = match block {
                    Block::Main => ScanMode::MainKey,
                    Block::State(_) => ScanMode::StateEntry,
                    Block::Other => ScanMode::StateEntry,
                };
                state.pending_call = None;
            }
            TokenKind::Symbol('}') => {
                state.blocks.pop();
                state.parens.clear();
                state.pending_call = None;
                state.pending_block = None;
                state.mode = match state.blocks.last() {
                    Some(Block::Main) => ScanMode::MainKey,
                    Some(Block::State(_)) => ScanMode::StateEntry,
                    _ => ScanMode::Top,
                };
            }
            TokenKind::Symbol('(') => {
                let (name, role) = state
                    .pending_call
                    .take()
                    .unwrap_or_else(|| (String::new(), CallRole::Unknown));
                state.parens.push(CallFrame {
                    name,
                    role,
                    arg_index: 0,
                });
            }
            TokenKind::Symbol(',') => {
                if let Some(frame) = state.parens.last_mut() {
                    frame.arg_index += 1;
                } else if state.blocks.is_empty() {
                    state.mode = ScanMode::Top;
                }
                state.pending_call = None;
            }
            TokenKind::Symbol(')') => {
                if let Some(frame) = state.parens.pop() {
                    state.mode = match frame.role {
                        CallRole::RuleCondition => ScanMode::AfterRuleCondition,
                        CallRole::Action => ScanMode::StateEntry,
                        CallRole::Bare => {
                            if catalog.entry(CallKind::Rule, &frame.name).is_some()
                                && catalog.entry(CallKind::Action, &frame.name).is_none()
                            {
                                ScanMode::AfterRuleCondition
                            } else {
                                ScanMode::StateEntry
                            }
                        }
                        CallRole::Unknown => ScanMode::StateEntry,
                    };
                }
                state.pending_call = None;
            }
            TokenKind::Symbol(';') => {
                if state.parens.is_empty() {
                    state.mode = default_mode(&state.blocks);
                }
                state.pending_call = None;
            }
            TokenKind::Ident(raw) => {
                let lower = raw.to_ascii_lowercase();
                if pending_state_keyword {
                    pending_state_keyword = false;
                    state.pending_block = Some(Block::State(raw.clone()));
                    state.mode = ScanMode::Top;
                    state.pending_call = None;
                    continue;
                }
                if state.parens.is_empty() {
                    let block = state.blocks.last().cloned();
                    match block {
                        None => {
                            match lower.as_str() {
                                "main" => {
                                    state.pending_block = Some(Block::Main);
                                    state.mode = ScanMode::Top;
                                }
                                "state" => {
                                    pending_state_keyword = true;
                                    state.mode = ScanMode::AfterStateKeyword;
                                }
                                _ => {
                                    state.mode = ScanMode::Top;
                                }
                            }
                            state.pending_call = None;
                        }
                        Some(Block::Main) => {
                            if state.mode == ScanMode::MainValue {
                                state.mode = ScanMode::MainKey;
                            } else {
                                state.mode = match lower.as_str() {
                                    "questname" | "version" => ScanMode::MainValue,
                                    _ => ScanMode::MainKey,
                                };
                            }
                            state.pending_call = None;
                        }
                        Some(Block::State(_)) => match state.mode.clone() {
                            ScanMode::StateEntry => match lower.as_str() {
                                "desc" => state.mode = ScanMode::ExpectDescValue,
                                "action" => state.mode = ScanMode::AfterActionKeyword,
                                "rule" | "goal" | "if" | "elseif" | "elif" => {
                                    state.mode = ScanMode::AfterRuleKeyword;
                                }
                                "else" => state.mode = ScanMode::AfterElseKeyword,
                                "goto" => state.mode = ScanMode::AfterGoto,
                                "state" => {
                                    pending_state_keyword = true;
                                    state.mode = ScanMode::AfterStateKeyword;
                                }
                                "main" => {
                                    state.pending_block = Some(Block::Main);
                                }
                                _ => {
                                    state.pending_call = Some((lower.clone(), CallRole::Bare));
                                }
                            },
                            ScanMode::ExpectDescValue => {
                                state.mode = ScanMode::StateEntry;
                            }
                            ScanMode::AfterActionKeyword => {
                                state.pending_call = Some((lower.clone(), CallRole::Action));
                                state.mode = ScanMode::StateEntry;
                            }
                            ScanMode::AfterRuleKeyword => {
                                state.pending_call = Some((lower.clone(), CallRole::RuleCondition));
                                state.mode = ScanMode::StateEntry;
                            }
                            ScanMode::AfterRuleCondition | ScanMode::AfterElseKeyword => {
                                if lower == "goto" {
                                    state.mode = ScanMode::AfterGoto;
                                } else {
                                    state.pending_call = Some((lower.clone(), CallRole::Action));
                                    state.mode = ScanMode::StateEntry;
                                }
                            }
                            ScanMode::AfterGoto => {
                                state.mode = ScanMode::StateEntry;
                            }
                            _ => {
                                state.mode = ScanMode::StateEntry;
                            }
                        },
                        Some(Block::Other) => {}
                    }
                } else {
                    // Identifiers inside an argument list are values; only remember whether
                    // they could be a nested call name (not part of the quest grammar).
                    state.pending_call = None;
                }
            }
            _ => {
                if state.parens.is_empty() {
                    match state.mode {
                        ScanMode::ExpectDescValue => state.mode = ScanMode::StateEntry,
                        ScanMode::MainValue => state.mode = ScanMode::MainKey,
                        _ => {}
                    }
                }
                state.pending_call = None;
            }
        }
    }
    let _ = (dialect, pending_state_keyword);
    state
}

fn default_mode(blocks: &[Block]) -> ScanMode {
    match blocks.last() {
        Some(Block::Main) => ScanMode::MainKey,
        Some(Block::State(_)) => ScanMode::StateEntry,
        _ => ScanMode::Top,
    }
}

/// Exposes a lexer pass for tooling that wants the significant tokens around an offset.
pub fn tokens_before(source: &str, dialect: Dialect, offset: usize) -> Vec<Token> {
    lex(source, dialect)
        .tokens
        .into_iter()
        .filter(|token| {
            !token.kind.is_trivia()
                && token.kind != TokenKind::EndOfFile
                && token.span.end <= offset
        })
        .collect()
}
