//! The status bar: message, problem counts and project name.

use bevel::{Handle, StatusBar, StatusPanel, Ui};
use eostudio_core::validate::{Problem, Severity};

use crate::msg::{Msg, StatusMsg};

pub const MESSAGE: usize = 0;
pub const REPORT_LINK: usize = 1;
pub const FOLDER_LINK: usize = 2;
pub const PROBLEMS: usize = 3;
pub const PROJECT: usize = 4;

/// Builds the status bar. The report and folder link panels stay hidden until
/// a build has a report or output folder to show.
pub fn build() -> StatusBar<Msg> {
    StatusBar::new()
        .panel(StatusPanel::new("Ready").spring())
        .panel(StatusPanel::new("").link(true).visible(false))
        .panel(StatusPanel::new("").link(true).visible(false))
        .panel(StatusPanel::new("No problems").width(190))
        .panel(StatusPanel::new("No project").width(220))
        .on_panel_click(|panel| Msg::Status(StatusMsg::PanelClick(panel)))
}

pub fn set_message(ui: &mut Ui<Msg>, status: Handle<StatusBar<Msg>>, text: impl Into<String>) {
    ui[status].set_text(MESSAGE, text);
}

pub fn set_project(ui: &mut Ui<Msg>, status: Handle<StatusBar<Msg>>, name: impl Into<String>) {
    ui[status].set_text(PROJECT, name);
}

fn set_link_panel(
    ui: &mut Ui<Msg>,
    status: Handle<StatusBar<Msg>>,
    panel: usize,
    caption: Option<&str>,
) {
    match caption {
        Some(caption) => {
            let width = match caption {
                "Show Report" => 96,
                "Open Folder" => 92,
                _ => 100,
            };
            ui[status].set_text(panel, caption);
            ui[status].set_panel_width(panel, width);
            ui[status].set_panel_visible(panel, true);
        }
        None => {
            ui[status].set_text(panel, "");
            ui[status].set_panel_visible(panel, false);
        }
    }
}

/// Shows the build result links in the status bar; `None` hides one of them.
pub fn set_build_links(
    ui: &mut Ui<Msg>,
    status: Handle<StatusBar<Msg>>,
    report: Option<&str>,
    folder: Option<&str>,
) {
    set_link_panel(ui, status, REPORT_LINK, report);
    set_link_panel(ui, status, FOLDER_LINK, folder);
}

pub fn clear_build_links(ui: &mut Ui<Msg>, status: Handle<StatusBar<Msg>>) {
    set_build_links(ui, status, None, None);
}

/// A compact count of the validation problems.
pub fn problem_summary(problems: &[Problem]) -> String {
    if problems.is_empty() {
        return "No problems".to_owned();
    }
    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut infos = 0usize;
    for problem in problems {
        match problem.severity {
            Severity::Error => errors += 1,
            Severity::Warning => warnings += 1,
            Severity::Info => infos += 1,
        }
    }
    let error_label = if errors == 1 { "error" } else { "errors" };
    let warning_label = if warnings == 1 { "warning" } else { "warnings" };
    format!("{errors} {error_label}, {warnings} {warning_label}, {infos} info")
}

pub fn set_problems(ui: &mut Ui<Msg>, status: Handle<StatusBar<Msg>>, problems: &[Problem]) {
    ui[status].set_text(PROBLEMS, problem_summary(problems));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::validate::{Location, Problem, Severity};

    fn problem(severity: Severity) -> Problem {
        Problem {
            severity,
            code: "test",
            location: Location::File {
                path: "test".to_owned(),
            },
            message: "test".to_owned(),
        }
    }

    #[test]
    fn problem_summary_uses_singular_and_plural_labels() {
        assert_eq!(problem_summary(&[]), "No problems");
        assert_eq!(
            problem_summary(&[problem(Severity::Error)]),
            "1 error, 0 warnings, 0 info"
        );
        assert_eq!(
            problem_summary(&[problem(Severity::Warning), problem(Severity::Warning)]),
            "0 errors, 2 warnings, 0 info"
        );
        assert_eq!(
            problem_summary(&[problem(Severity::Error), problem(Severity::Info)]),
            "1 error, 0 warnings, 1 info"
        );
    }
}
