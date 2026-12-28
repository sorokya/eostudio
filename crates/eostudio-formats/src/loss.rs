//! Cross-format loss reports (DESIGN.md §4.6, §11 M9; `docs/milestones/M9.md`).
//!
//! The JSON model is shaped after eo-verity
//! `docs/server/import-report.schema.json`: a report has an envelope
//! (`tool`, `mode`, `source`, `target`, `result`, `summary`) and an `issues`
//! array. Each issue names the source file, table and record, the field or
//! feature, the action taken (dropped, approximated, normalised, defaulted)
//! and the old and new values.
//!
//! The readable text form is deterministic and is printed by the CLI beside
//! the round-trip summary.

use std::fmt;

use serde::{Deserialize, Serialize};

/// What happened to a field or feature during a cross-format conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LossAction {
    /// The source value or feature has no place in the target and was left out.
    Dropped,
    /// The value was converted with a semantic difference.
    Approximated,
    /// The value was rescaled, rounded or clamped to a canonical value.
    Normalised,
    /// A value absent from the source was filled with a default.
    Defaulted,
}

impl LossAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dropped => "dropped",
            Self::Approximated => "approximated",
            Self::Normalised => "normalised",
            Self::Defaulted => "defaulted",
        }
    }
}

impl fmt::Display for LossAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Dropped => "dropped",
            Self::Approximated => "approximated",
            Self::Normalised => "normalized",
            Self::Defaulted => "defaulted",
        })
    }
}

/// Issue severity, as in `import-report.schema.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LossSeverity {
    Info,
    Warning,
    Loss,
    Error,
}

impl LossSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Loss => "loss",
            Self::Error => "error",
        }
    }
}

/// One entry of a loss report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LossEntry {
    /// Stable machine-readable issue code (for example `missing-role`,
    /// `drop-rate-normalised`, `field-dropped`).
    pub code: String,
    pub severity: LossSeverity,
    /// Source file the entry came from, when known.
    pub file: String,
    /// One-based source line, when the issue points at a line of a text file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// Schema table the entry belongs to, when known.
    pub table: String,
    /// Record key or source record identifier, when known.
    pub record: String,
    /// Field name or feature role.
    pub field: String,
    pub action: LossAction,
    /// Human-readable explanation.
    pub detail: String,
    /// Value before the conversion, when meaningful.
    pub old: String,
    /// Value after the conversion, when meaningful.
    pub new: String,
}

impl LossEntry {
    pub fn new(
        code: impl Into<String>,
        action: LossAction,
        file: impl Into<String>,
        table: impl Into<String>,
        record: impl Into<String>,
        field: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            severity: match action {
                LossAction::Dropped | LossAction::Approximated | LossAction::Normalised => {
                    LossSeverity::Loss
                }
                LossAction::Defaulted => LossSeverity::Info,
            },
            file: file.into(),
            line: None,
            table: table.into(),
            record: record.into(),
            field: field.into(),
            action,
            detail: detail.into(),
            old: String::new(),
            new: String::new(),
        }
    }

    pub fn severity(mut self, severity: LossSeverity) -> Self {
        self.severity = severity;
        self
    }

    pub fn line(mut self, line: u32) -> Self {
        self.line = Some(line);
        self
    }

    pub fn old(mut self, value: impl Into<String>) -> Self {
        self.old = value.into();
        self
    }

    pub fn new_value(mut self, value: impl Into<String>) -> Self {
        self.new = value.into();
        self
    }
}

/// Counts by action, kept in step with [`LossReport::issues`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LossSummary {
    pub dropped: usize,
    pub approximated: usize,
    pub normalised: usize,
    pub defaulted: usize,
    pub total: usize,
}

impl LossSummary {
    pub fn of(issues: &[LossEntry]) -> Self {
        let mut summary = Self::default();
        for issue in issues {
            match issue.action {
                LossAction::Dropped => summary.dropped += 1,
                LossAction::Approximated => summary.approximated += 1,
                LossAction::Normalised => summary.normalised += 1,
                LossAction::Defaulted => summary.defaulted += 1,
            }
            summary.total += 1;
        }
        summary
    }
}

/// One import/export/round-trip loss report, serialised as JSON or text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LossReport {
    pub tool: String,
    pub mode: String,
    pub source: String,
    pub target: String,
    pub issues: Vec<LossEntry>,
    pub summary: LossSummary,
    pub result: String,
}

impl LossReport {
    pub fn new(
        mode: impl Into<String>,
        source: impl Into<String>,
        target: impl Into<String>,
    ) -> Self {
        let mut report = Self {
            tool: "eostudio-formats".to_owned(),
            mode: mode.into(),
            source: source.into(),
            target: target.into(),
            issues: Vec::new(),
            summary: LossSummary::default(),
            result: "ok".to_owned(),
        };
        report.refresh();
        report
    }

    pub fn push(&mut self, entry: LossEntry) {
        self.issues.push(entry);
        self.refresh();
    }

    pub fn extend(&mut self, other: LossReport) {
        self.issues.extend(other.issues);
        self.refresh();
    }

    pub fn is_empty(&self) -> bool {
        self.issues.is_empty()
    }

    pub fn entries(&self) -> &[LossEntry] {
        &self.issues
    }

    fn refresh(&mut self) {
        self.summary = LossSummary::of(&self.issues);
        self.result = if self.issues.is_empty() {
            "ok".to_owned()
        } else {
            "loss".to_owned()
        };
    }

    /// Pretty JSON with stable field order and no timestamps.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_owned())
    }

    /// Readable text form (one line per issue).
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "loss report: {} {} -> {}\n",
            self.mode, self.source, self.target
        ));
        out.push_str(&format!(
            "summary: {} issue(s): {} dropped, {} approximated, {} normalized, {} defaulted\n",
            self.summary.total,
            self.summary.dropped,
            self.summary.approximated,
            self.summary.normalised,
            self.summary.defaulted
        ));
        for issue in &self.issues {
            out.push_str(&format!("  [{}] {}", issue.action, issue.code));
            if !issue.file.is_empty() {
                out.push_str(&format!(" file={}", issue.file));
            }
            if let Some(line) = issue.line {
                out.push_str(&format!(" line={line}"));
            }
            if !issue.table.is_empty() {
                out.push_str(&format!(" table={}", issue.table));
            }
            if !issue.record.is_empty() {
                out.push_str(&format!(" record={}", issue.record));
            }
            if !issue.field.is_empty() {
                out.push_str(&format!(" field={}", issue.field));
            }
            out.push_str(": ");
            out.push_str(&issue.detail);
            if !issue.old.is_empty() || !issue.new.is_empty() {
                out.push_str(&format!(" ({} -> {})", issue.old, issue.new));
            }
            out.push('\n');
        }
        out
    }
}

impl fmt::Display for LossReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_tracks_actions_and_text_is_readable() {
        let mut report = LossReport::new("export", "project", "eoserv");
        assert!(report.is_empty());
        assert_eq!(report.result, "ok");
        report.push(
            LossEntry::new(
                "drop-rate-normalised",
                LossAction::Normalised,
                "drops.ini",
                "drops",
                "npc_1",
                "rate",
                "drop rate capped at the remainder",
            )
            .old("5000/64000")
            .new_value("0/64000"),
        );
        report.push(LossEntry::new(
            "formula-omitted",
            LossAction::Dropped,
            "formulas.ini",
            "formulas",
            "",
            "exp_to_level",
            "no EOSERV key",
        ));
        report.push(LossEntry::new(
            "defaulted",
            LossAction::Defaulted,
            "shops.ini",
            "shops",
            "1",
            "max_amount",
            "EOSERV uses MaxShopBuy",
        ));
        report.push(LossEntry::new(
            "drop-odds-changed",
            LossAction::Approximated,
            "drops.ini",
            "drops",
            "npc_1",
            "rate",
            "scaled",
        ));
        assert_eq!(report.summary.dropped, 1);
        assert_eq!(report.summary.approximated, 1);
        assert_eq!(report.summary.normalised, 1);
        assert_eq!(report.summary.defaulted, 1);
        assert_eq!(report.summary.total, 4);
        assert_eq!(report.result, "loss");
        let json = report.to_json();
        assert!(json.contains("\"issues\""));
        assert!(json.contains(&format!(
            "\"action\": \"{}\"",
            LossAction::Normalised.as_str()
        )));
        let text = report.to_text();
        assert!(text.contains("[normalized] drop-rate-normalised"));
        assert!(text.contains("(5000/64000 -> 0/64000)"));
    }
}
