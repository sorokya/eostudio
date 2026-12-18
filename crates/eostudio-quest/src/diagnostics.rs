//! Diagnostics and text edits.

use serde::{Deserialize, Serialize};

use crate::catalog::ParamType;
use crate::span::{LineIndex, Span};

/// Diagnostic severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }
}

/// Stable diagnostic codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticCode {
    UnexpectedCharacter,
    InvalidReference,
    UnterminatedString,
    UnexpectedToken,
    Expected,
    MissingMain,
    DuplicateMain,
    DuplicateMainKey,
    DuplicateState,
    DuplicateDesc,
    UnknownAction,
    UnknownRule,
    ArgumentCount,
    ArgumentType,
    UnknownState,
    UnreachableState,
    DialectUnsupported,
    RawNumber,
    MissingNpcBehavior,
}

impl DiagnosticCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnexpectedCharacter => "unexpected-character",
            Self::InvalidReference => "invalid-reference",
            Self::UnterminatedString => "unterminated-string",
            Self::UnexpectedToken => "unexpected-token",
            Self::Expected => "expected",
            Self::MissingMain => "missing-main",
            Self::DuplicateMain => "duplicate-main",
            Self::DuplicateMainKey => "duplicate-main-key",
            Self::DuplicateState => "duplicate-state",
            Self::DuplicateDesc => "duplicate-desc",
            Self::UnknownAction => "unknown-action",
            Self::UnknownRule => "unknown-rule",
            Self::ArgumentCount => "argument-count",
            Self::ArgumentType => "argument-type",
            Self::UnknownState => "unknown-state",
            Self::UnreachableState => "unreachable-state",
            Self::DialectUnsupported => "dialect-unsupported",
            Self::RawNumber => "raw-number",
            Self::MissingNpcBehavior => "missing-npc-behavior",
        }
    }
}

/// A single text replacement (byte span + replacement text).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    pub span: Span,
    pub new_text: String,
}

impl TextEdit {
    pub fn new(span: Span, new_text: impl Into<String>) -> Self {
        Self {
            span,
            new_text: new_text.into(),
        }
    }

    /// Applies a list of non-overlapping edits to `text`.
    pub fn apply_all(text: &str, edits: &[TextEdit]) -> String {
        let mut sorted: Vec<&TextEdit> = edits.iter().collect();
        sorted.sort_by_key(|edit| (edit.span.start, edit.span.end));
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0usize;
        for edit in sorted {
            let start = edit.span.start.min(text.len());
            let end = edit.span.end.min(text.len());
            if start < cursor || end < start {
                continue;
            }
            if let Some(before) = text.get(cursor..start) {
                out.push_str(before);
            }
            out.push_str(&edit.new_text);
            cursor = end;
        }
        if let Some(rest) = text.get(cursor..) {
            out.push_str(rest);
        }
        out
    }
}

/// Structured data for converting a raw numeric id to a symbolic reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NumberToRef {
    pub param: ParamType,
    pub id: i64,
    pub span: Span,
}

/// A quick fix attached to a diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickFix {
    pub title: String,
    pub edits: Vec<TextEdit>,
    /// Present on raw-number warnings even when no [`crate::QuestEnv`] resolved the id.
    pub convert_number: Option<NumberToRef>,
}

impl QuickFix {
    pub fn edit(title: impl Into<String>, span: Span, replacement: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            edits: vec![TextEdit::new(span, replacement)],
            convert_number: None,
        }
    }
}

/// A diagnostic with a byte span and one-based line/column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: DiagnosticCode,
    pub severity: Severity,
    pub message: String,
    pub span: Span,
    pub line: u32,
    pub column: u32,
    pub quick_fix: Option<QuickFix>,
}

impl Diagnostic {
    pub fn new(
        code: DiagnosticCode,
        severity: Severity,
        message: impl Into<String>,
        span: Span,
        lines: &LineIndex,
        text: &str,
    ) -> Self {
        let position = lines.line_col(text, span.start);
        Self {
            code,
            severity,
            message: message.into(),
            span,
            line: position.line,
            column: position.column,
            quick_fix: None,
        }
    }

    pub fn error(
        code: DiagnosticCode,
        message: impl Into<String>,
        span: Span,
        lines: &LineIndex,
        text: &str,
    ) -> Self {
        Self::new(code, Severity::Error, message, span, lines, text)
    }

    pub fn warning(
        code: DiagnosticCode,
        message: impl Into<String>,
        span: Span,
        lines: &LineIndex,
        text: &str,
    ) -> Self {
        Self::new(code, Severity::Warning, message, span, lines, text)
    }

    pub fn with_quick_fix(mut self, quick_fix: QuickFix) -> Self {
        self.quick_fix = Some(quick_fix);
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}
