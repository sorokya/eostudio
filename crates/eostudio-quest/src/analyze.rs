//! Semantic analysis: catalogue checks, state references, reachability and raw-number warnings.

use std::collections::{BTreeSet, VecDeque};

use crate::ast::*;
use crate::catalog::{CallClassification, CallKind, Catalog, CatalogEntry, ParamType};
use crate::diagnostics::{Diagnostic, DiagnosticCode, NumberToRef, QuickFix, Severity, TextEdit};
use crate::env::QuestEnv;
use crate::parser::{ParsedQuest, parse};
use crate::span::Span;

/// The result of parsing and analysing one quest source.
#[derive(Debug, Clone)]
pub struct Analysis {
    pub parsed: ParsedQuest,
    /// Parser diagnostics followed by semantic diagnostics, in deterministic source order.
    pub diagnostics: Vec<Diagnostic>,
}

impl Analysis {
    pub fn ast(&self) -> &Quest {
        &self.parsed.ast
    }

    pub fn dialect(&self) -> Dialect {
        self.parsed.dialect
    }

    pub fn source(&self) -> &str {
        self.parsed.source()
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }

    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| d.is_error())
    }

    pub fn warnings(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
    }

    /// Re-prints the source byte-identically.
    pub fn reprint(&self) -> String {
        self.parsed.reprint()
    }
}

/// Parses and analyses `source` with the merged `catalog` and optional project lookups.
pub fn analyze(
    source: &str,
    dialect: Dialect,
    catalog: &Catalog,
    env: Option<&dyn QuestEnv>,
) -> Analysis {
    let parsed = parse(source, dialect);
    analyze_parsed(parsed, catalog, env)
}

/// Analyses an already-parsed quest, avoiding a second parse when the caller
/// also needs its AST or tokens.
pub fn analyze_parsed(
    parsed: ParsedQuest,
    catalog: &Catalog,
    env: Option<&dyn QuestEnv>,
) -> Analysis {
    let source = parsed.source.as_str();
    let dialect = parsed.dialect;
    let lines = crate::span::LineIndex::new(source);
    let mut diagnostics = parsed.diagnostics.clone();

    // Catalogue checks on every call.
    for state in &parsed.ast.states {
        for entry in &state.entries {
            let mut checks: Vec<(&Call, CallKind)> = Vec::new();
            match entry.kind {
                EntryKind::Action | EntryKind::Else => {
                    if let Some(call) = entry.action.call() {
                        checks.push((call, CallKind::Action));
                    }
                }
                EntryKind::Rule | EntryKind::Goal | EntryKind::If | EntryKind::ElseIf => {
                    if let Some(condition) = &entry.condition {
                        checks.push((condition, CallKind::Rule));
                    }
                    if let Some(call) = entry.action.call() {
                        checks.push((call, CallKind::Action));
                    }
                }
            }
            for (call, role) in checks {
                check_call(
                    call,
                    role,
                    dialect,
                    catalog,
                    env,
                    source,
                    &lines,
                    &mut diagnostics,
                );
            }
        }
    }

    // State reference checks (goto and SetState).
    for state in &parsed.ast.states {
        for state_ref in state.state_refs() {
            if state_ref.name.is_empty() {
                continue;
            }
            if parsed.ast.state_index(dialect, &state_ref.name).is_none() {
                diagnostics.push(Diagnostic::error(
                    DiagnosticCode::UnknownState,
                    format!(
                        "unknown state '{}' (referenced in state '{}')",
                        state_ref.name, state.name
                    ),
                    state_ref.span,
                    &lines,
                    source,
                ));
            }
        }
    }

    // Unreachable state analysis.
    let reachable = reachable_states(&parsed.ast, dialect);
    for state in &parsed.ast.states {
        if !state.name.is_empty() {
            let key = dialect.state_key(&state.name);
            if !reachable.contains(&key) {
                diagnostics.push(Diagnostic::warning(
                    DiagnosticCode::UnreachableState,
                    format!("state '{}' is unreachable", state.name),
                    state.name_span,
                    &lines,
                    source,
                ));
            }
        }
    }

    Analysis {
        parsed,
        diagnostics,
    }
}

/// Convenience: analyses using the catalogue and lookups from `env`.
pub fn analyze_with_env(source: &str, dialect: Dialect, env: &dyn QuestEnv) -> Analysis {
    analyze(source, dialect, env.catalog(), Some(env))
}

#[allow(clippy::too_many_arguments)]
fn check_call(
    call: &Call,
    role: CallKind,
    dialect: Dialect,
    catalog: &Catalog,
    env: Option<&dyn QuestEnv>,
    source: &str,
    lines: &crate::span::LineIndex,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if call.name.is_empty() {
        return;
    }
    let entry = match catalog.classify_call(&call.name, role, dialect) {
        CallClassification::Valid(entry) => entry,
        CallClassification::DialectUnsupported(entry) => {
            diagnostics.push(Diagnostic::error(
                DiagnosticCode::DialectUnsupported,
                format!(
                    "{} '{}' is not supported in {} quests",
                    role.name(),
                    entry.name,
                    dialect_display(dialect)
                ),
                call.name_span,
                lines,
                source,
            ));
            return;
        }
        CallClassification::WrongRole(entry) => {
            let (code, actual_role) = match role {
                CallKind::Action => (DiagnosticCode::UnknownAction, "rule"),
                CallKind::Rule => (DiagnosticCode::UnknownRule, "action"),
            };
            diagnostics.push(Diagnostic::error(
                code,
                format!(
                    "unknown {} '{}': '{}' is a {}",
                    role.name(),
                    call.raw_name,
                    entry.name,
                    actual_role
                ),
                call.name_span,
                lines,
                source,
            ));
            return;
        }
        CallClassification::Unknown => {
            let code = match role {
                CallKind::Action => DiagnosticCode::UnknownAction,
                CallKind::Rule => DiagnosticCode::UnknownRule,
            };
            diagnostics.push(Diagnostic::error(
                code,
                format!("unknown {} '{}'", role.name(), call.raw_name),
                call.name_span,
                lines,
                source,
            ));
            return;
        }
    };
    check_arguments(call, entry, dialect, env, source, lines, diagnostics);
}

fn dialect_display(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Original => "original",
        Dialect::EoPlus => "EO+",
    }
}

fn check_arguments(
    call: &Call,
    entry: &CatalogEntry,
    dialect: Dialect,
    env: Option<&dyn QuestEnv>,
    source: &str,
    lines: &crate::span::LineIndex,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let provided = call.args.len();
    let min = entry.min_args();
    let max = entry.max_args();
    if provided < min || provided > max {
        let expected = if min == max {
            format!("{min} argument(s)")
        } else {
            format!("between {min} and {max} arguments")
        };
        diagnostics.push(Diagnostic::error(
            DiagnosticCode::ArgumentCount,
            format!("{} expects {expected}, found {provided}", entry.name),
            call.span,
            lines,
            source,
        ));
    }
    for (index, arg) in call.args.iter().enumerate() {
        let Some(param) = entry.param(index) else {
            break;
        };
        check_arg_type(
            call,
            entry,
            index,
            param,
            arg,
            dialect,
            env,
            source,
            lines,
            diagnostics,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn check_arg_type(
    call: &Call,
    entry: &CatalogEntry,
    index: usize,
    param: &crate::catalog::Param,
    arg: &Arg,
    _dialect: Dialect,
    env: Option<&dyn QuestEnv>,
    source: &str,
    lines: &crate::span::LineIndex,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mismatch = |found: String| {
        Diagnostic::error(
            DiagnosticCode::ArgumentType,
            format!(
                "{} argument {index} '{}' expects {}, found {found}",
                entry.name,
                param.name,
                param.ty.name()
            ),
            arg.span,
            lines,
            source,
        )
    };

    match param.ty {
        ParamType::Int => match &arg.value {
            ArgValue::Int(_) => {}
            other => diagnostics.push(mismatch(describe_arg(other))),
        },
        ParamType::String => match &arg.value {
            ArgValue::String(_) => {}
            other => diagnostics.push(mismatch(describe_arg(other))),
        },
        ParamType::State => match &arg.value {
            // Existence is checked by the state-reference pass.
            ArgValue::String(_) => {}
            other => diagnostics.push(mismatch(describe_arg(other))),
        },
        ParamType::CoordX | ParamType::CoordY => match &arg.value {
            ArgValue::Int(_) => {}
            other => diagnostics.push(mismatch(describe_arg(other))),
        },
        ref_type if ref_type.is_reference() => {
            let Some(expected_kind) = ref_type.ref_kind() else {
                return;
            };
            match &arg.value {
                ArgValue::Ref(reference) if reference.kind == expected_kind => {
                    if ref_type == ParamType::NpcBehavior
                        && let Some(env) = env
                        && let Some(name) = env.display_name(reference, ParamType::Npc)
                        && env.resolve_ref(reference, ref_type).is_none()
                    {
                        diagnostics.push(Diagnostic::error(
                            DiagnosticCode::MissingNpcBehavior,
                            format!(
                                "{name} has no quest behaviour id, so it can't be used in {}",
                                entry.name
                            ),
                            arg.span,
                            lines,
                            source,
                        ));
                    }
                }
                ArgValue::Ref(reference) => {
                    diagnostics.push(mismatch(format!("reference '{}'", reference)))
                }
                ArgValue::Int(id) => {
                    let mut quick_fix = QuickFix {
                        title: format!(
                            "Convert {id} to a @{} symbolic reference",
                            expected_kind.name()
                        ),
                        edits: Vec::new(),
                        convert_number: Some(NumberToRef {
                            param: ref_type,
                            id: *id,
                            span: arg.span,
                        }),
                    };
                    if let Some(env) = env
                        && let Some(reference) = env.format_ref(ref_type, *id)
                    {
                        quick_fix
                            .edits
                            .push(TextEdit::new(arg.span, reference.text()));
                    }
                    let mut diagnostic = Diagnostic::warning(
                        DiagnosticCode::RawNumber,
                        format!(
                            "raw number {id} in {} argument '{}' ({}); use a symbolic reference like @{}:key",
                            entry.name,
                            param.name,
                            ref_type.name(),
                            expected_kind.name()
                        ),
                        arg.span,
                        lines,
                        source,
                    );
                    diagnostic.quick_fix = Some(quick_fix);
                    diagnostics.push(diagnostic);
                }
                other => diagnostics.push(mismatch(describe_arg(other))),
            }
        }
        _ => {}
    }
    let _ = call;
}

fn describe_arg(arg: &ArgValue) -> String {
    match arg {
        ArgValue::String(value) => format!("string \"{}\"", value.value),
        ArgValue::Int(value) => format!("number {value}"),
        ArgValue::Ref(reference) => format!("reference '{reference}'"),
        ArgValue::Bool(value) => format!("boolean {value}"),
        ArgValue::Invalid(text) => format!("'{text}'"),
    }
}

fn reachable_states(ast: &Quest, dialect: Dialect) -> BTreeSet<String> {
    let mut reachable = BTreeSet::new();
    let Some(first) = ast.states.first() else {
        return reachable;
    };
    let root = ast
        .state_index(dialect, "begin")
        .map(|index| ast.states[index].name.clone())
        .unwrap_or_else(|| first.name.clone());
    let mut queue = VecDeque::new();
    let root_key = dialect.state_key(&root);
    reachable.insert(root_key.clone());
    queue.push_back(root_key);

    while let Some(key) = queue.pop_front() {
        let Some(state) = ast
            .states
            .iter()
            .find(|state| dialect.state_key(&state.name) == key)
        else {
            continue;
        };
        let mut targets: Vec<String> = state
            .state_refs()
            .into_iter()
            .map(|state_ref| state_ref.name)
            .collect();
        for entry in &state.entries {
            for call in entry.calls() {
                match call.name.as_str() {
                    "end" => targets.push("end".to_owned()),
                    "reset" | "resetdaily" => targets.push("done".to_owned()),
                    _ => {}
                }
            }
        }
        for target in targets {
            let target_key = dialect.state_key(&target);
            if ast.state_index(dialect, &target).is_none() {
                continue;
            }
            if reachable.insert(target_key.clone()) {
                queue.push_back(target_key);
            }
        }
    }
    reachable
}

/// Extracts all state references from the parsed AST with their spans, for rename/ref tooling.
pub fn collect_state_refs(ast: &Quest) -> Vec<StateRef> {
    ast.states
        .iter()
        .flat_map(|state| state.state_refs())
        .collect()
}

/// Convenience helper for tests/tools: a span covering the whole line of `offset`.
pub fn span_for_offset(source: &str, offset: usize) -> Span {
    let offset = offset.min(source.len());
    let start = source
        .get(..offset)
        .and_then(|text| text.rfind('\n').map(|index| index + 1))
        .unwrap_or(0);
    let end = source
        .get(offset..)
        .and_then(|text| text.find('\n').map(|index| offset + index))
        .unwrap_or(source.len());
    Span::new(start, end)
}
