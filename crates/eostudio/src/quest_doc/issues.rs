//! Quest diagnostics enriched with project lookups: missing symbolic references and plain
//! raw-number messages with the quick fixes the editor offers (Ctrl+., right-click).

use bevel::Color;
use eostudio_quest::{
    Analysis, DiagnosticCode, ParamType, QuestEnv, Severity, Span, SymbolicRef, TextEdit,
};
// `state_at` is re-exported from the language core alongside the analysis types.

use super::env::QuestEnvView;
use super::refs::{self, RefOccurrence};

const ERROR_COLOR: Color = Color::rgb(0xc0_00_00);
const WARNING_COLOR: Color = Color::rgb(0x00_80_00);
const INFO_COLOR: Color = Color::rgb(0x00_60_c0);

/// A quick fix the editor can run: text edits and/or choosing a record.
#[derive(Debug, Clone)]
pub struct QuestFix {
    pub title: String,
    pub edits: Vec<TextEdit>,
    pub choose: Option<ChooseTarget>,
}

/// A record picker request replacing a byte span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChooseTarget {
    pub span_start: usize,
    pub span_end: usize,
    pub param: ParamType,
}

/// One editor issue (diagnostic, missing reference or raw number).
#[derive(Debug, Clone)]
pub struct QuestIssue {
    pub severity: Severity,
    pub message: String,
    pub span: Span,
    pub fixes: Vec<QuestFix>,
}

impl QuestIssue {
    pub fn color(&self) -> Color {
        match self.severity {
            Severity::Error => ERROR_COLOR,
            Severity::Warning => WARNING_COLOR,
            Severity::Info => INFO_COLOR,
        }
    }

    pub fn hint(&self) -> String {
        if self.fixes.is_empty() {
            self.message.clone()
        } else {
            format!("{}\nCtrl+. for quick fixes", self.message)
        }
    }
}

/// Builds the editor's full issue list from the language analysis and project lookups.
pub fn build(
    analysis: &Analysis,
    env: &QuestEnvView<'_>,
    occurrences: &[RefOccurrence],
) -> Vec<QuestIssue> {
    let mut out = Vec::new();
    for diagnostic in &analysis.diagnostics {
        if diagnostic.code == DiagnosticCode::RawNumber
            && let Some(convert) = diagnostic
                .quick_fix
                .as_ref()
                .and_then(|fix| fix.convert_number.as_ref())
            && let Some(kind) = convert.param.ref_kind()
        {
            let singular = refs::kind_singular(kind);
            let resolved_reference = diagnostic
                .quick_fix
                .as_ref()
                .and_then(|fix| fix.edits.first())
                .and_then(|edit| SymbolicRef::parse(&edit.new_text))
                .or_else(|| env.format_ref(convert.param, convert.id));
            let resolved_name = resolved_reference.as_ref().and_then(|reference| {
                env.display_name(reference, convert.param)
                    .or_else(|| env.resolved_display(convert.param, &reference.key))
            });
            let mut fixes = Vec::new();
            if let Some(reference) = &resolved_reference {
                let name = resolved_name
                    .clone()
                    .unwrap_or_else(|| reference.key.clone());
                fixes.push(QuestFix {
                    title: format!("Link to {name}"),
                    edits: vec![TextEdit::new(convert.span, reference.text())],
                    choose: None,
                });
            }
            fixes.push(QuestFix {
                title: format!("Choose {singular}\u{2026}"),
                edits: Vec::new(),
                choose: Some(ChooseTarget {
                    span_start: convert.span.start,
                    span_end: convert.span.end,
                    param: convert.param,
                }),
            });
            let message = match &resolved_name {
                Some(name) => format!(
                    "Number {} is {name}. Link it to the record or choose another {}.",
                    convert.id,
                    singular.to_lowercase()
                ),
                None => format!(
                    "There is no {} with number {}. Choose a record instead.",
                    singular.to_lowercase(),
                    convert.id
                ),
            };
            out.push(QuestIssue {
                severity: if resolved_reference.is_some() {
                    diagnostic.severity
                } else {
                    Severity::Error
                },
                message,
                span: diagnostic.span,
                fixes,
            });
            continue;
        }
        let mut fixes = Vec::new();
        if let Some(quick) = &diagnostic.quick_fix {
            fixes.push(QuestFix {
                title: quick.title.clone(),
                edits: quick.edits.clone(),
                choose: None,
            });
        }
        if diagnostic.code == DiagnosticCode::UnknownState {
            let state_name = eostudio_quest::state_at(&analysis.parsed, diagnostic.span.start)
                .map(|occurrence| occurrence.state)
                .or_else(|| diagnostic.message.split('\'').nth(1).map(str::to_owned));
            if let Some(name) = state_name.filter(|name| !name.trim().is_empty()) {
                fixes.push(QuestFix {
                    title: format!("Create State '{name}'"),
                    edits: create_state_edits(analysis, &name),
                    choose: None,
                });
            }
        }
        out.push(QuestIssue {
            severity: diagnostic.severity,
            message: diagnostic.message.clone(),
            span: diagnostic.span,
            fixes,
        });
    }
    for occurrence in occurrences {
        if occurrence.resolved {
            continue;
        }
        let singular = refs::kind_singular(occurrence.kind);
        out.push(QuestIssue {
            severity: Severity::Error,
            message: format!(
                "No {} named '{}' exists. Choose a record instead.",
                singular.to_lowercase(),
                occurrence.key
            ),
            span: occurrence.span,
            fixes: vec![QuestFix {
                title: format!("Choose {singular}\u{2026}"),
                edits: Vec::new(),
                choose: Some(ChooseTarget {
                    span_start: occurrence.span.start,
                    span_end: occurrence.span.end,
                    param: occurrence.param,
                }),
            }],
        });
    }
    out.sort_by_key(|issue| (issue.span.start, issue.span.end));
    out
}

/// The edit that appends an empty state definition named `name` to the quest source.
fn create_state_edits(analysis: &Analysis, name: &str) -> Vec<TextEdit> {
    let source = analysis.source();
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let prefix = if source.is_empty() || source.ends_with(&format!("{eol}{eol}")) {
        ""
    } else if source.ends_with(eol) || source.ends_with('\n') || source.ends_with('\r') {
        eol
    } else {
        if eol == "\r\n" { "\r\n\r\n" } else { "\n\n" }
    };
    let block = format!("{prefix}state {name}{eol}{{{eol}\taction End(){eol}}}{eol}");
    let end = source.len();
    vec![TextEdit::new(Span::new(end, end), block)]
}

/// Indices of the issues whose span contains `byte` (preferring the innermost).
pub fn issues_at(issues: &[QuestIssue], byte: usize) -> Vec<usize> {
    let mut hits: Vec<(usize, usize)> = issues
        .iter()
        .enumerate()
        .filter(|(_, issue)| issue.span.start <= byte && byte <= issue.span.end)
        .map(|(index, issue)| (issue.span.end.saturating_sub(issue.span.start), index))
        .collect();
    hits.sort_by_key(|(width, _)| *width);
    hits.into_iter().map(|(_, index)| index).collect()
}
