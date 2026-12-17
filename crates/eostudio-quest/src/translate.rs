//! Dialect translation between the original (`.oqf`) and EO+ (`.eqf`) quest languages,
//! with a deterministic loss report.
//!
//! Translation renders a canonical file from the AST; comments and formatting are not
//! preserved. Anything that cannot be expressed in the target dialect is either rewritten
//! equivalently (for example a `SetState` action becomes an `Always() goto` rule, or an EO+
//! `End()` rule action goes through a synthetic finisher state) or left out and listed in
//! [`TranslationResult::losses`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ast::*;
use crate::catalog::{CallKind, Catalog, CatalogEntry};
use crate::diagnostics::Diagnostic;
use crate::parser::{ParsedQuest, parse};
use crate::span::Span;

/// What kind of difference a translation introduced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LossKind {
    UnsupportedAction,
    UnsupportedRule,
    BranchDropped,
    RuleActionDropped,
    ArgumentsTruncated,
    MissingArguments,
    DefaultAdded,
    TextSanitized,
    StateRenamed,
    BeginStateAdded,
    GoalMarkerDropped,
    HiddenDropped,
    DisabledDropped,
    VersionPacked,
    UnknownState,
    NumberClamped,
    SemanticNote,
}

impl LossKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedAction => "unsupported-action",
            Self::UnsupportedRule => "unsupported-rule",
            Self::BranchDropped => "branch-dropped",
            Self::RuleActionDropped => "rule-action-dropped",
            Self::ArgumentsTruncated => "arguments-truncated",
            Self::MissingArguments => "missing-arguments",
            Self::DefaultAdded => "default-added",
            Self::TextSanitized => "text-sanitized",
            Self::StateRenamed => "state-renamed",
            Self::BeginStateAdded => "begin-state-added",
            Self::GoalMarkerDropped => "goal-marker-dropped",
            Self::HiddenDropped => "hidden-dropped",
            Self::DisabledDropped => "disabled-dropped",
            Self::VersionPacked => "version-packed",
            Self::UnknownState => "unknown-state",
            Self::NumberClamped => "number-clamped",
            Self::SemanticNote => "semantic-note",
        }
    }
}

/// One item in the translation loss report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationLoss {
    pub kind: LossKind,
    pub message: String,
    pub span: Option<Span>,
}

/// Result of translating a quest source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationResult {
    pub text: String,
    pub from: Dialect,
    pub to: Dialect,
    /// Losses in deterministic source order.
    pub losses: Vec<TranslationLoss>,
    /// Parser diagnostics from the source.
    pub diagnostics: Vec<Diagnostic>,
}

impl TranslationResult {
    pub fn has_losses(&self) -> bool {
        !self.losses.is_empty()
    }
}

/// Translates `source` from `from` to `to`. Same-dialect translation returns the source
/// unchanged with no losses.
pub fn translate(source: &str, from: Dialect, to: Dialect, catalog: &Catalog) -> TranslationResult {
    if from == to {
        return TranslationResult {
            text: source.to_owned(),
            from,
            to,
            losses: Vec::new(),
            diagnostics: Vec::new(),
        };
    }
    let parsed = parse(source, from);
    let diagnostics = parsed.diagnostics.clone();
    let mut losses = Vec::new();
    let text = match (from, to) {
        (Dialect::Original, Dialect::EoPlus) => {
            translate_original_to_eoplus(&parsed, catalog, &mut losses)
        }
        (Dialect::EoPlus, Dialect::Original) => {
            translate_eoplus_to_original(&parsed, catalog, &mut losses)
        }
        _ => source.to_owned(),
    };
    TranslationResult {
        text,
        from,
        to,
        losses,
        diagnostics,
    }
}

fn loss(losses: &mut Vec<TranslationLoss>, kind: LossKind, message: String, span: Option<Span>) {
    losses.push(TranslationLoss {
        kind,
        message,
        span,
    });
}

// -------------------------------------------------------------------------------------------
// Original -> EO+
// -------------------------------------------------------------------------------------------

fn translate_original_to_eoplus(
    parsed: &ParsedQuest,
    catalog: &Catalog,
    losses: &mut Vec<TranslationLoss>,
) -> String {
    let ast = &parsed.ast;
    let mut out = String::new();
    out.push_str("// Translated from an original quest by eostudio-quest\n\n");

    // State display names: EO+ matches state names lower-cased, so names differing only by
    // case collide and are renamed.
    let mut used_keys: BTreeMap<String, usize> = BTreeMap::new();
    let mut output_names: Vec<String> = Vec::with_capacity(ast.states.len());
    let mut source_to_output: BTreeMap<String, String> = BTreeMap::new();
    for state in &ast.states {
        let original = state.name.clone();
        let mut candidate = if original.is_empty() {
            "state".to_owned()
        } else {
            sanitize_eoplus_ident(&original)
        };
        let mut rename_reason: Option<&str> = if candidate != original {
            Some("EO+ identifiers cannot contain this state name's characters")
        } else {
            None
        };
        let mut key = candidate.to_ascii_lowercase();
        if used_keys.contains_key(&key) {
            let base = candidate.clone();
            let mut suffix = 2usize;
            loop {
                let next = format!("{base}_{suffix}");
                let next_key = next.to_ascii_lowercase();
                if !used_keys.contains_key(&next_key) {
                    candidate = next;
                    key = next_key;
                    break;
                }
                suffix += 1;
            }
            rename_reason = Some("EO+ matches state names case-insensitively");
        }
        if let Some(reason) = rename_reason {
            loss(
                losses,
                LossKind::StateRenamed,
                format!("state '{original}' renamed to '{candidate}': {reason}"),
                Some(state.name_span),
            );
        }
        used_keys.insert(key.clone(), output_names.len());
        source_to_output.insert(Dialect::Original.state_key(&state.name), candidate.clone());
        output_names.push(candidate);
    }

    // If the first state is not `begin`, EO+ would start at `begin` instead of the first
    // state; add a synthetic begin state that jumps to the original first state.
    let needs_begin = ast
        .states
        .first()
        .is_some_and(|state| Dialect::EoPlus.state_key(&state.name) != "begin");
    let mut synthetic_begin_target: Option<String> = None;
    if needs_begin {
        let first = &ast.states[0];
        let first_out = output_names
            .first()
            .cloned()
            .unwrap_or_else(|| first.name.clone());
        // If another state is called `begin`, it must be renamed so the synthetic state can use
        // the name.
        if used_keys.contains_key("begin") {
            let existing_index = used_keys.get("begin").copied().unwrap_or(0);
            let old = output_names
                .get(existing_index)
                .cloned()
                .unwrap_or_else(|| "begin".to_owned());
            let mut suffix = 2usize;
            let mut fresh = format!("{old}_{suffix}");
            while used_keys.contains_key(&fresh.to_ascii_lowercase()) {
                suffix += 1;
                fresh = format!("{old}_{suffix}");
            }
            output_names[existing_index] = fresh.clone();
            // Update the map for the source state at this index.
            if let Some(state) = ast.states.get(existing_index) {
                source_to_output.insert(Dialect::Original.state_key(&state.name), fresh.clone());
            }
            used_keys.remove(&old.to_ascii_lowercase());
            used_keys.insert(fresh.to_ascii_lowercase(), existing_index);
            loss(
                losses,
                LossKind::StateRenamed,
                format!("state 'begin' renamed to '{fresh}' to make room for the starting state"),
                ast.states.get(existing_index).map(|state| state.name_span),
            );
        }
        let target = output_names
            .first()
            .cloned()
            .unwrap_or_else(|| first_out.clone());
        let _ = first_out;
        synthetic_begin_target = Some(target.clone());
        loss(
            losses,
            LossKind::BeginStateAdded,
            format!(
                "added state 'begin' that jumps to '{}': EO+ starts at begin, the original at its first state",
                first.name
            ),
            Some(first.name_span),
        );
    }

    // Main block.
    let main = ast.main.as_ref();
    out.push_str("main\n{\n");
    if let Some(main) = main {
        if let Some(name) = &main.quest_name {
            out.push_str(&format!(
                "\tquestname\t\"{}\"\n",
                escape_eoplus_string(&name.value, losses, Some(name.span))
            ));
        }
        if let Some(version) = &main.version {
            match version.minor {
                Some(minor) => {
                    out.push_str(&format!("\tversion\t\t{}.{minor}\n", version.major));
                }
                None => out.push_str(&format!("\tversion\t\t{}\n", version.major)),
            }
        }
        if main.hidden.is_some() {
            out.push_str("\thidden\n");
        }
        if main.hidden_end.is_some() {
            out.push_str("\thidden_end\n");
        }
        if main.disabled.is_some() {
            out.push_str("\tdisabled\n");
        }
    }
    out.push_str("}\n");

    if let Some(target) = &synthetic_begin_target {
        out.push_str("\nstate begin\n{\n");
        out.push_str(&format!("\trule\t\tAlways() goto {target}\n"));
        out.push_str("}\n");
    }

    for (index, state) in ast.states.iter().enumerate() {
        let out_name = &output_names[index];
        out.push('\n');
        out.push_str(&format!("state {out_name}\n{{\n"));
        if let Some(desc) = &state.desc
            && !desc.value.value.is_empty()
        {
            let text = escape_eoplus_string(&desc.value.value, losses, Some(desc.value.span));
            out.push_str(&format!("\tdesc\t\t\"{text}\"\n"));
        }
        for entry in &state.entries {
            translate_original_entry(entry, state, catalog, &source_to_output, losses, &mut out);
        }
        out.push_str("}\n");
    }

    out
}

fn sanitize_eoplus_ident(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for (index, ch) in name.chars().enumerate() {
        let valid = if index == 0 {
            ch.is_ascii_alphabetic() || ch == '_' || ch == '$'
        } else {
            ch.is_ascii_alphanumeric() || ch == '_'
        };
        if valid {
            out.push(ch);
        } else if index == 0 {
            out.push('_');
            if ch.is_ascii_alphanumeric() {
                out.push(ch);
            }
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "state".to_owned()
    } else {
        out
    }
}

fn translate_original_entry(
    entry: &Entry,
    state: &State,
    catalog: &Catalog,
    source_to_output: &BTreeMap<String, String>,
    losses: &mut Vec<TranslationLoss>,
    out: &mut String,
) {
    // Helpers for each entry kind. A call is checked against the EO+ catalogue first.
    match entry.kind {
        EntryKind::Action | EntryKind::Else => {
            let action = match &entry.action {
                RuleAction::Call(call) => {
                    let Some(entry_def) = catalog.entry(CallKind::Action, &call.name) else {
                        loss(
                            losses,
                            LossKind::UnsupportedAction,
                            format!(
                                "state {}: unknown action '{}' dropped",
                                state.name, call.raw_name
                            ),
                            Some(call.span),
                        );
                        return;
                    };
                    if !entry_def.supports(Dialect::EoPlus) {
                        loss(
                            losses,
                            LossKind::UnsupportedAction,
                            format!(
                                "state {}: action {} dropped: not supported in EO+",
                                state.name, entry_def.name
                            ),
                            Some(call.span),
                        );
                        return;
                    }
                    let rendered = render_call_eqf(call, entry_def, catalog, losses, &state.name);
                    if entry.kind == EntryKind::Else {
                        format!("else\t\t{rendered};")
                    } else {
                        format!("action\t\t{rendered};")
                    }
                }
                RuleAction::Goto { target, .. } => {
                    let target_name = resolve_target(target, source_to_output, losses);
                    if entry.kind == EntryKind::Else {
                        format!("else\t\tgoto {target_name}")
                    } else {
                        format!(
                            "action\t\tSetState(\"{}\");",
                            escape_bare_eoplus(&target_name)
                        )
                    }
                }
            };
            out.push('\t');
            out.push_str(&action);
            out.push('\n');
        }
        EntryKind::Rule | EntryKind::Goal | EntryKind::If | EntryKind::ElseIf => {
            let Some(condition) = &entry.condition else {
                return;
            };
            let Some(rule_def) = catalog.entry(CallKind::Rule, &condition.name) else {
                loss(
                    losses,
                    LossKind::UnsupportedRule,
                    format!(
                        "state {}: unknown rule '{}' dropped",
                        state.name, condition.raw_name
                    ),
                    Some(condition.span),
                );
                return;
            };
            if !rule_def.supports(Dialect::EoPlus) {
                loss(
                    losses,
                    LossKind::UnsupportedRule,
                    format!(
                        "state {}: rule {} dropped: not supported in EO+",
                        state.name, rule_def.name
                    ),
                    Some(condition.span),
                );
                return;
            }
            let cond = render_call_eqf(condition, rule_def, catalog, losses, &state.name);
            let action = render_rule_action_eqf(
                &entry.action,
                catalog,
                source_to_output,
                losses,
                &state.name,
            );
            let Some(action) = action else {
                return;
            };
            let keyword = entry.kind.keyword(Dialect::EoPlus);
            out.push('\t');
            out.push_str(keyword);
            out.push_str("\t\t");
            out.push_str(&cond);
            out.push(' ');
            out.push_str(&action);
            out.push('\n');
        }
    }
}

fn resolve_target(
    target: &Ident,
    map: &BTreeMap<String, String>,
    losses: &mut Vec<TranslationLoss>,
) -> String {
    if let Some(name) = map.get(&Dialect::Original.state_key(&target.value)) {
        return name.clone();
    }
    loss(
        losses,
        LossKind::UnknownState,
        format!("goto unknown state '{}'", target.value),
        Some(target.span),
    );
    target.value.clone()
}

fn render_rule_action_eqf(
    action: &RuleAction,
    catalog: &Catalog,
    source_to_output: &BTreeMap<String, String>,
    losses: &mut Vec<TranslationLoss>,
    state_name: &str,
) -> Option<String> {
    match action {
        RuleAction::Goto { target, .. } => {
            let target = resolve_target(target, source_to_output, losses);
            Some(format!("goto {target}"))
        }
        RuleAction::Call(call) => {
            let Some(entry_def) = catalog.entry(CallKind::Action, &call.name) else {
                loss(
                    losses,
                    LossKind::UnsupportedAction,
                    format!(
                        "state {state_name}: unknown action '{}' dropped",
                        call.raw_name
                    ),
                    Some(call.span),
                );
                return None;
            };
            if !entry_def.supports(Dialect::EoPlus) {
                loss(
                    losses,
                    LossKind::UnsupportedAction,
                    format!(
                        "state {state_name}: action {} dropped: not supported in EO+",
                        entry_def.name
                    ),
                    Some(call.span),
                );
                return None;
            }
            let rendered = render_call_eqf(call, entry_def, catalog, losses, state_name);
            Some(format!("{rendered};"))
        }
    }
}

fn render_call_eqf(
    call: &Call,
    entry_def: &CatalogEntry,
    catalog: &Catalog,
    losses: &mut Vec<TranslationLoss>,
    state_name: &str,
) -> String {
    let mut args = call.args.clone();
    if args.len() > entry_def.max_args() {
        let extra = args.len() - entry_def.max_args();
        args.truncate(entry_def.max_args());
        loss(
            losses,
            LossKind::ArgumentsTruncated,
            format!(
                "state {state_name}: {} had {extra} extra argument(s) dropped",
                entry_def.name
            ),
            Some(call.span),
        );
    }
    if args.len() < entry_def.min_args() {
        loss(
            losses,
            LossKind::MissingArguments,
            format!(
                "state {state_name}: {} expects at least {} argument(s)",
                entry_def.name,
                entry_def.min_args()
            ),
            Some(call.span),
        );
    }
    let _ = catalog;
    let rendered_args: Vec<String> = args
        .iter()
        .map(|arg| render_arg_eoplus(arg, losses))
        .collect();
    format!("{}({})", entry_def.name, rendered_args.join(", "))
}

fn render_arg_eoplus(arg: &Arg, losses: &mut Vec<TranslationLoss>) -> String {
    match &arg.value {
        ArgValue::String(value) => {
            format!(
                "\"{}\"",
                escape_eoplus_string(&value.value, losses, Some(arg.span))
            )
        }
        ArgValue::Int(value) => value.to_string(),
        ArgValue::Ref(reference) => reference.text(),
        ArgValue::Bool(value) => value.to_string(),
        ArgValue::Invalid(text) => {
            loss(
                losses,
                LossKind::SemanticNote,
                format!("invalid argument text '{text}' written literally"),
                Some(arg.span),
            );
            text.clone()
        }
    }
}

fn escape_eoplus_string(
    text: &str,
    losses: &mut Vec<TranslationLoss>,
    span: Option<Span>,
) -> String {
    if text.contains(['\r', '\n']) {
        loss(
            losses,
            LossKind::TextSanitized,
            "line break in a string became a space (EO+ strings end at the line end)".to_owned(),
            span,
        );
    }
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' | '\n' => out.push(' '),
            other => out.push(other),
        }
    }
    out
}

fn escape_bare_eoplus(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

// -------------------------------------------------------------------------------------------
// EO+ -> Original
// -------------------------------------------------------------------------------------------

struct ExtraState {
    name: String,
    action: String,
}

struct OriginalBuilder<'a> {
    parsed: &'a ParsedQuest,
    catalog: &'a Catalog,
    losses: &'a mut Vec<TranslationLoss>,
    /// Source state name (lower-case EO+ key) -> output original state name.
    names: BTreeMap<String, String>,
    used_names: Vec<String>,
    extras: Vec<ExtraState>,
    uses_daily: bool,
}

fn translate_eoplus_to_original(
    parsed: &ParsedQuest,
    catalog: &Catalog,
    losses: &mut Vec<TranslationLoss>,
) -> String {
    let ast = &parsed.ast;
    let mut builder = OriginalBuilder {
        parsed,
        catalog,
        losses,
        names: BTreeMap::new(),
        used_names: Vec::new(),
        extras: Vec::new(),
        uses_daily: contains_daily_call(ast),
    };
    builder.assign_state_names();
    let mut out = String::new();
    out.push_str("// Translated from an EO+ quest by eostudio-quest\r\n\r\n");
    builder.render_main(&mut out);
    let order = builder.state_order();
    for state in order {
        let built = builder.build_state(state);
        builder.render_state(&built, &mut out);
    }
    // Extra finisher states come after the source states, in deterministic first-use order.
    for extra in &builder.extras {
        out.push_str("\r\n");
        out.push_str(&format!("state {}\r\n{{\r\n", extra.name));
        out.push_str(&format!("\taction\t\t{}();\r\n", extra.action));
        out.push_str("}\r\n");
    }
    out
}

fn contains_daily_call(ast: &Quest) -> bool {
    ast.states.iter().any(|state| {
        state.entries.iter().any(|entry| {
            entry
                .calls()
                .any(|call| matches!(call.name.as_str(), "donedaily" | "resetdaily"))
        })
    })
}

impl<'a> OriginalBuilder<'a> {
    fn assign_state_names(&mut self) {
        for state in &self.parsed.ast.states {
            let mut candidate = state.name.clone();
            if candidate.is_empty() {
                candidate = "state".to_owned();
            }
            let reserved = matches!(
                candidate.to_ascii_lowercase().as_str(),
                "questname" | "version" | "state"
            );
            let collision = self.used_names.iter().any(|used| used == &candidate);
            let needs_rename = reserved || collision;
            if needs_rename {
                let base = if reserved {
                    format!("{candidate}_state")
                } else {
                    candidate.clone()
                };
                let mut suffix = 2usize;
                let mut fresh = base.clone();
                while self
                    .used_names
                    .iter()
                    .any(|used| used.eq_ignore_ascii_case(&fresh))
                    || matches!(
                        fresh.to_ascii_lowercase().as_str(),
                        "questname" | "version" | "state"
                    )
                {
                    fresh = format!("{base}_{suffix}");
                    suffix += 1;
                }
                self.losses.push(TranslationLoss {
                    kind: LossKind::StateRenamed,
                    message: format!(
                        "state '{}' renamed to '{fresh}': its name is reserved in the original language",
                        state.name
                    ),
                    span: Some(state.name_span),
                });
                candidate = fresh;
            }
            self.used_names.push(candidate.clone());
            self.names
                .insert(state.name.to_ascii_lowercase(), candidate.clone());
        }
    }

    fn state_order(&mut self) -> Vec<&'a State> {
        let states = &self.parsed.ast.states;
        let mut order: Vec<&State> = Vec::with_capacity(states.len());
        if let Some(begin) = states
            .iter()
            .find(|state| state.name.eq_ignore_ascii_case("begin"))
        {
            order.push(begin);
            for state in states {
                if !std::ptr::eq(state, begin) {
                    order.push(state);
                }
            }
        } else {
            for state in states {
                order.push(state);
            }
            if let Some(first) = states.first() {
                self.losses.push(TranslationLoss {
                    kind: LossKind::SemanticNote,
                    message: format!(
                        "no begin state: the original starts at the first state '{}'",
                        first.name
                    ),
                    span: Some(first.name_span),
                });
            }
        }
        order
    }

    fn output_state_name(&self, source_name: &str) -> Option<String> {
        self.names.get(&source_name.to_ascii_lowercase()).cloned()
    }

    fn target_state_name(&mut self, source_name: &str, span: Option<Span>, owner: &str) -> String {
        let key = source_name.to_ascii_lowercase();
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        if key == "end" {
            return self.finisher_state("End", span, owner);
        }
        if key == "done" {
            return if self.uses_daily {
                self.finisher_state("ResetDaily", span, owner)
            } else {
                self.finisher_state("Reset", span, owner)
            };
        }
        self.losses.push(TranslationLoss {
            kind: LossKind::UnknownState,
            message: format!("state {owner}: goto unknown state '{source_name}'"),
            span,
        });
        source_name.to_owned()
    }

    fn finisher_state(&mut self, action: &str, _span: Option<Span>, _owner: &str) -> String {
        // Direct End/Reset/ResetDaily state references map to a state that runs the action.
        if let Some(extra) = self.extras.iter().find(|extra| extra.action == action) {
            return extra.name.clone();
        }
        // If the source already defines a state named end/done, it is used directly (and the
        // state builder appends the matching finisher action).
        if action == "End"
            && let Some(name) = self.names.get("end")
        {
            return name.clone();
        }
        if action == "Reset"
            && let Some(name) = self.names.get("done")
        {
            return name.clone();
        }
        let base = match action {
            "End" => "end_action",
            "Reset" => "reset_action",
            _ => "daily_action",
        };
        let mut candidate = base.to_owned();
        let mut suffix = 2usize;
        while self.used_names.iter().any(|used| used == &candidate)
            || self.extras.iter().any(|extra| extra.name == candidate)
        {
            candidate = format!("{base}_{suffix}");
            suffix += 1;
        }
        self.used_names.push(candidate.clone());
        self.extras.push(ExtraState {
            name: candidate.clone(),
            action: action.to_owned(),
        });
        candidate
    }

    fn render_main(&mut self, out: &mut String) {
        let main = self.parsed.ast.main.clone();
        out.push_str("Main\r\n{\r\n");
        if let Some(main) = &main {
            if let Some(name) = &main.quest_name {
                let mut text = self.sanitize_text(&name.value, Some(name.span), "questname", false);
                if text.is_empty() {
                    text = " ".to_owned();
                }
                if matches!(
                    text.to_ascii_lowercase().as_str(),
                    "questname" | "version" | "state"
                ) || text == "{"
                    || text == "}"
                {
                    self.losses.push(TranslationLoss {
                        kind: LossKind::TextSanitized,
                        message: format!(
                            "questname \"{text}\" gets a trailing space, or the original reader takes it as a keyword"
                        ),
                        span: Some(name.span),
                    });
                    text.push(' ');
                }
                out.push_str(&format!("\tquestname\t\"{text}\"\r\n"));
            }
            if let Some(version) = &main.version {
                let value = match version.minor {
                    Some(minor) if minor != 0 => {
                        let packed = (version.major << 16) | (minor & 0xFFFF);
                        self.losses.push(TranslationLoss {
                            kind: LossKind::VersionPacked,
                            message: format!(
                                "version {}.{minor} packed as {packed} for the original reader",
                                version.major
                            ),
                            span: Some(version.span),
                        });
                        packed.clamp(0, i64::from(i32::MAX))
                    }
                    _ => version.major,
                };
                out.push_str(&format!("\tversion\t\t{value}\r\n"));
            }
            if main.hidden.is_some() {
                self.losses.push(TranslationLoss {
                    kind: LossKind::HiddenDropped,
                    message: "hidden was dropped: the original lists every quest".to_owned(),
                    span: main.hidden,
                });
            }
            if main.hidden_end.is_some() {
                self.losses.push(TranslationLoss {
                    kind: LossKind::HiddenDropped,
                    message: "hidden_end was dropped: the original keeps quests in the history"
                        .to_owned(),
                    span: main.hidden_end,
                });
            }
            if main.disabled.is_some() {
                self.losses.push(TranslationLoss {
                    kind: LossKind::DisabledDropped,
                    message: "disabled was dropped: the original has no disabled quests".to_owned(),
                    span: main.disabled,
                });
            }
        }
        out.push_str("}\r\n");
    }

    fn sanitize_text(
        &mut self,
        text: &str,
        span: Option<Span>,
        what: &str,
        in_args: bool,
    ) -> String {
        let mut value = text.to_owned();
        let mut changed = false;
        let mut reasons: Vec<&str> = Vec::new();
        if value.contains('"') {
            value = value.replace('"', "'");
            changed = true;
            reasons.push("a double quote becomes '");
        }
        if value.contains(['\r', '\n']) {
            value = value.replace(['\r', '\n'], " ");
            changed = true;
            reasons.push("a line break becomes a space");
        }
        if in_args
            && (value == ")"
                || (!value.is_empty()
                    && value.bytes().all(|b| b.is_ascii_digit())
                    && value.parse::<i64>().unwrap_or(i64::MAX) > i64::from(i32::MAX)))
        {
            value.push(' ');
            changed = true;
            reasons.push("a trailing space keeps the original reader from taking it as syntax");
        }
        if !in_args && value.eq_ignore_ascii_case("desc") {
            value.push(' ');
            changed = true;
            reasons.push("a trailing space keeps the original reader from taking it as a keyword");
        }
        if value.is_empty() && in_args {
            value.push(' ');
            changed = true;
            reasons
                .push("an empty string becomes a space (the original reader drops empty tokens)");
        }
        if changed {
            self.losses.push(TranslationLoss {
                kind: LossKind::TextSanitized,
                message: format!("{what}: {}", reasons.join("; ")),
                span,
            });
        }
        value
    }
}

struct BuiltState {
    name: String,
    desc: Option<String>,
    actions: Vec<(String, Vec<String>)>,
    rules: Vec<(String, Vec<String>, String)>,
}

impl<'a> OriginalBuilder<'a> {
    fn build_state(&mut self, state: &'a State) -> BuiltState {
        let name = self
            .output_state_name(&state.name)
            .unwrap_or_else(|| state.name.clone());
        let desc = state.desc.as_ref().map(|desc| {
            self.sanitize_text(&desc.value.value, Some(desc.value.span), "desc", false)
        });
        let desc = desc.filter(|text| !text.is_empty());
        let mut actions: Vec<(String, Vec<String>)> = Vec::new();
        let mut rules: Vec<(String, Vec<String>, String)> = Vec::new();
        let mut move_action: Option<String> = None;
        let mut ended_early = false;

        // Actions first (EO+ runs actions before checking rules).
        for entry in &state.entries {
            if ended_early || move_action.is_some() {
                if matches!(
                    entry.kind,
                    EntryKind::Action | EntryKind::Else | EntryKind::If | EntryKind::ElseIf
                ) {
                    self.losses.push(TranslationLoss {
                        kind: LossKind::SemanticNote,
                        message: format!(
                            "state {}: an action after a state-leaving action was dropped",
                            state.name
                        ),
                        span: Some(entry.span),
                    });
                }
                continue;
            }
            match entry.kind {
                EntryKind::Action => {
                    let RuleAction::Call(call) = &entry.action else {
                        continue;
                    };
                    match call.name.as_str() {
                        "setstate" => {
                            if let Some(target) = self.rule_action_target(call, &state.name) {
                                move_action = Some(target);
                            }
                        }
                        "end" | "reset" | "resetdaily" => {
                            if let Some(translated) = self.translate_action_call(call, &state.name)
                            {
                                actions.push(translated);
                            }
                            if call.name == "end"
                                || call.name == "reset"
                                || call.name == "resetdaily"
                            {
                                ended_early = true;
                            }
                        }
                        _ => {
                            if let Some(translated) = self.translate_action_call(call, &state.name)
                            {
                                actions.push(translated);
                            }
                        }
                    }
                }
                EntryKind::If | EntryKind::ElseIf | EntryKind::Else => {
                    let keyword = entry.kind.keyword(Dialect::EoPlus);
                    self.losses.push(TranslationLoss {
                        kind: LossKind::BranchDropped,
                        message: format!(
                            "state {}: `{keyword}` branch dropped (the original has no branches)",
                            state.name
                        ),
                        span: Some(entry.span),
                    });
                }
                EntryKind::Rule | EntryKind::Goal => {}
            }
        }

        // A state named end/done must finish the quest when entered in the original.
        let state_key = state.name.to_ascii_lowercase();
        if (state_key == "end" || state_key == "done") && !ended_early && move_action.is_none() {
            let action = if state_key == "end" { "End" } else { "Reset" };
            if !actions.iter().any(|(name, _)| name == action) {
                actions.push((action.to_owned(), Vec::new()));
            }
            ended_early = true;
        }

        if let Some(target) = move_action {
            for entry in &state.entries {
                if matches!(entry.kind, EntryKind::Rule | EntryKind::Goal) {
                    self.losses.push(TranslationLoss {
                        kind: LossKind::SemanticNote,
                        message: format!(
                            "state {}: rule entry after a state-leaving action was dropped",
                            state.name
                        ),
                        span: Some(entry.span),
                    });
                }
            }
            self.losses.push(TranslationLoss {
                kind: LossKind::SemanticNote,
                message: format!(
                    "state {}: SetState as an action becomes rule Always() goto {target}",
                    state.name
                ),
                span: state
                    .entries
                    .iter()
                    .find(|entry| {
                        entry
                            .action
                            .call()
                            .is_some_and(|call| call.name == "setstate")
                    })
                    .map(|entry| entry.span),
            });
            rules.push(("Always".to_owned(), Vec::new(), target));
            return BuiltState {
                name,
                desc,
                actions,
                rules,
            };
        }

        if ended_early {
            for entry in &state.entries {
                if matches!(entry.kind, EntryKind::Rule | EntryKind::Goal) {
                    self.losses.push(TranslationLoss {
                        kind: LossKind::SemanticNote,
                        message: format!(
                            "state {}: rule entry after an ending action was dropped",
                            state.name
                        ),
                        span: Some(entry.span),
                    });
                }
            }
            return BuiltState {
                name,
                desc,
                actions,
                rules,
            };
        }

        // Rules/goal/if conditions.
        for entry in &state.entries {
            if entry.kind != EntryKind::Rule && entry.kind != EntryKind::Goal {
                continue;
            }
            if state_key == "end" || state_key == "done" {
                self.losses.push(TranslationLoss {
                    kind: LossKind::SemanticNote,
                    message: format!(
                        "state {}: rules are not reachable once the quest ends in the original",
                        state.name
                    ),
                    span: Some(entry.span),
                });
                continue;
            }
            let Some(condition) = &entry.condition else {
                continue;
            };
            let Some(rule_def) = self.catalog.entry(CallKind::Rule, &condition.name) else {
                self.losses.push(TranslationLoss {
                    kind: LossKind::UnsupportedRule,
                    message: format!(
                        "state {}: unknown rule '{}' dropped",
                        state.name, condition.raw_name
                    ),
                    span: Some(condition.span),
                });
                continue;
            };
            if !rule_def.supports(Dialect::Original) {
                self.losses.push(TranslationLoss {
                    kind: LossKind::UnsupportedRule,
                    message: format!(
                        "state {}: rule {} dropped: not supported in the original language",
                        state.name, rule_def.name
                    ),
                    span: Some(condition.span),
                });
                continue;
            }
            if entry.kind == EntryKind::Goal {
                self.losses.push(TranslationLoss {
                    kind: LossKind::GoalMarkerDropped,
                    message: format!(
                        "state {}: goal marker dropped (translated as a normal rule)",
                        state.name
                    ),
                    span: Some(entry.span),
                });
            }
            let Some(cond_args) = self.translate_call_args(condition, rule_def, &state.name) else {
                continue;
            };
            let target = match &entry.action {
                RuleAction::Goto { target, .. } => {
                    self.target_state_name(&target.value, Some(target.span), &state.name)
                }
                RuleAction::Call(call) => match call.name.as_str() {
                    "setstate" => match self.rule_action_target(call, &state.name) {
                        Some(target) => target,
                        None => continue,
                    },
                    "end" => self.finisher_state("End", Some(call.span), &state.name),
                    "reset" => self.finisher_state("Reset", Some(call.span), &state.name),
                    "resetdaily" => self.finisher_state("ResetDaily", Some(call.span), &state.name),
                    _ => {
                        self.losses.push(TranslationLoss {
                            kind: LossKind::RuleActionDropped,
                            message: format!(
                                "state {}: rule {} action {} dropped: the original's rules only goto a state",
                                state.name, rule_def.name, call.raw_name
                            ),
                            span: Some(entry.span),
                        });
                        continue;
                    }
                },
            };
            rules.push((rule_def.name.clone(), cond_args, target));
        }

        BuiltState {
            name,
            desc,
            actions,
            rules,
        }
    }

    fn rule_action_target(&mut self, call: &Call, state_name: &str) -> Option<String> {
        let arg = call.args.first()?;
        let ArgValue::String(value) = &arg.value else {
            self.losses.push(TranslationLoss {
                kind: LossKind::UnsupportedAction,
                message: format!("state {state_name}: SetState argument is not a state name"),
                span: Some(arg.span),
            });
            return None;
        };
        Some(self.target_state_name(&value.value, Some(arg.span), state_name))
    }

    fn translate_action_call(
        &mut self,
        call: &Call,
        state_name: &str,
    ) -> Option<(String, Vec<String>)> {
        let Some(entry_def) = self.catalog.entry(CallKind::Action, &call.name) else {
            self.losses.push(TranslationLoss {
                kind: LossKind::UnsupportedAction,
                message: format!(
                    "state {state_name}: unknown action '{}' dropped",
                    call.raw_name
                ),
                span: Some(call.span),
            });
            return None;
        };
        if !entry_def.supports(Dialect::Original) {
            self.losses.push(TranslationLoss {
                kind: LossKind::UnsupportedAction,
                message: format!(
                    "state {state_name}: action {} dropped: not supported in the original language",
                    entry_def.name
                ),
                span: Some(call.span),
            });
            return None;
        }
        let args = self.translate_call_args(call, entry_def, state_name)?;
        Some((entry_def.name.clone(), args))
    }

    fn translate_call_args(
        &mut self,
        call: &Call,
        entry_def: &CatalogEntry,
        state_name: &str,
    ) -> Option<Vec<String>> {
        let mut args = call.args.clone();
        // The original engine has at most four argument slots (Queststate.h:40).
        let max_args = entry_def.max_args().min(4);
        if args.len() > max_args {
            let extra = args.len() - max_args;
            args.truncate(max_args);
            self.losses.push(TranslationLoss {
                kind: LossKind::ArgumentsTruncated,
                message: format!(
                    "state {state_name}: {} had {extra} extra argument(s) dropped (original limit is {max_args})",
                    entry_def.name
                ),
                span: Some(call.span),
            });
        }
        // Fill optional defaults the original engine would otherwise read as 0.
        while args.len() < entry_def.params.len() {
            let Some(param) = entry_def.param(args.len()) else {
                break;
            };
            if !param.optional {
                break;
            }
            let Some(default) = &param.default else {
                break;
            };
            let value = if let Ok(number) = default.parse::<i64>() {
                ArgValue::Int(number)
            } else {
                ArgValue::String(StringValue {
                    value: default.clone(),
                    span: Span::default(),
                    value_span: Span::default(),
                    terminated_by_newline: false,
                })
            };
            args.push(Arg {
                value,
                span: Span::default(),
            });
            self.losses.push(TranslationLoss {
                kind: LossKind::DefaultAdded,
                message: format!(
                    "state {state_name}: {} missing optional argument '{}' filled with {default}",
                    entry_def.name, param.name
                ),
                span: Some(call.span),
            });
        }
        if args.len() < entry_def.min_args() {
            self.losses.push(TranslationLoss {
                kind: LossKind::MissingArguments,
                message: format!(
                    "state {state_name}: {} expects at least {} argument(s)",
                    entry_def.name,
                    entry_def.min_args()
                ),
                span: Some(call.span),
            });
        }
        let rendered = args
            .iter()
            .map(|arg| self.render_arg_original(arg, &entry_def.name))
            .collect();
        Some(rendered)
    }

    fn render_arg_original(&mut self, arg: &Arg, function: &str) -> String {
        match &arg.value {
            ArgValue::String(value) => {
                let text = self.sanitize_text(
                    &value.value,
                    Some(arg.span),
                    &format!("state {function} argument"),
                    true,
                );
                format!("\"{text}\"")
            }
            ArgValue::Int(value) => {
                if *value > i64::from(i32::MAX) {
                    self.losses.push(TranslationLoss {
                        kind: LossKind::NumberClamped,
                        message: format!(
                            "number {value} clamped to {} for the original reader",
                            i32::MAX
                        ),
                        span: Some(arg.span),
                    });
                    i32::MAX.to_string()
                } else {
                    value.to_string()
                }
            }
            ArgValue::Ref(reference) => reference.text(),
            ArgValue::Bool(value) => value.to_string(),
            ArgValue::Invalid(text) => text.clone(),
        }
    }

    fn render_state(&mut self, state: &BuiltState, out: &mut String) {
        out.push_str("\r\n");
        out.push_str(&format!("state {}\r\n{{\r\n", state.name));
        if let Some(desc) = &state.desc {
            out.push_str(&format!("\tdesc\t\t\"{desc}\"\r\n"));
        }
        for (name, args) in &state.actions {
            out.push_str(&format!("\taction\t\t{name}({});\r\n", args.join(", ")));
        }
        for (name, args, target) in &state.rules {
            out.push_str(&format!(
                "\trule\t\t{name}({}) goto {target}\r\n",
                args.join(", ")
            ));
        }
        out.push_str("}\r\n");
    }
}
