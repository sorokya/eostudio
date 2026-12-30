//! Question shown before the first build into a folder outside the project.

use bevel::{Anchors, BorderStyle, Button, FormId, Label, ModalResult, Ui};
use eostudio_core::project::{OutsideOutput, OutsideOutputKind};

use crate::app::App;
use crate::dialogs::messages::WorkMsg;
use crate::msg::Msg;
use crate::shell::build::PendingOutsideBuild;
use crate::shell::status;

/// Plain question for one or more outside output folders.
pub fn output_consent_message(outputs: &[OutsideOutput]) -> String {
    if let [only] = outputs {
        let intro = match only.kind {
            OutsideOutputKind::Ordinary | OutsideOutputKind::OtherPrograms => {
                "This project builds into a folder outside the project folder:"
            }
            OutsideOutputKind::Home => {
                "This project builds into your home folder, which is outside the project folder:"
            }
            OutsideOutputKind::DriveRoot => {
                "This project builds into the root of a drive, which is outside the project folder:"
            }
            OutsideOutputKind::System => {
                "This project builds into a system folder, which is outside the project folder:"
            }
        };
        let mut text = format!("{intro}\n{}\n", only.display);
        match only.kind {
            OutsideOutputKind::Ordinary => {}
            OutsideOutputKind::Home => text.push_str("\nFiles in it may be replaced.\n"),
            OutsideOutputKind::DriveRoot => {
                text.push_str("\nFiles on it may be replaced.\n");
            }
            OutsideOutputKind::System => {
                text.push_str("\nFiles in it may be replaced.\n");
            }
            OutsideOutputKind::OtherPrograms => {
                text.push_str("\nThis folder holds settings of other programs.\n");
            }
        }
        text.push_str("\nEO Studio asks once for each folder.\n\nBuild there?");
        return text;
    }
    let mut text = String::from("This project builds into folders outside the project folder:\n\n");
    for output in outputs {
        text.push_str(&output.display);
        text.push('\n');
    }
    let sensitive = outputs.iter().any(|output| {
        matches!(
            output.kind,
            OutsideOutputKind::Home | OutsideOutputKind::DriveRoot | OutsideOutputKind::System
        )
    });
    let other_programs = outputs
        .iter()
        .any(|output| output.kind == OutsideOutputKind::OtherPrograms);
    if sensitive || other_programs {
        text.push('\n');
    }
    if sensitive {
        text.push_str(
            "Some of these are your home folder, a drive root or system folders. Files in them may be replaced.\n",
        );
    }
    if other_programs {
        text.push_str("Some of these folders hold settings of other programs.\n");
    }
    text.push_str("\nEO Studio asks once for each folder.\n\nBuild there?");
    text
}

pub fn show_output_consent_dialog(ui: &mut Ui<Msg>, owner: FormId, message: &str) -> FormId {
    let width = 540;
    let estimated_lines: i32 = message
        .lines()
        .map(|line| line.chars().count().div_ceil(74).max(1) as i32)
        .sum();
    let body_height = (estimated_lines * 16 + 10).clamp(64, 300);
    let buttons_y = 16 + body_height + 14;
    let height = buttons_y + 23 + 12;
    let mut form = ui
        .form()
        .caption("Build Outside Project")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::BuildOutsideResult(result)));
    form.add(
        Label::new(message)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(16, 16, width - 32, body_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
    );
    form.add(
        Button::new("&Build There")
            .modal_result(ModalResult::Yes)
            .bounds(width - 16 - 78 - 8 - 98, buttons_y, 98, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 16 - 78, buttons_y, 78, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    form.ui().focus(cancel);
    form.id()
}

impl App {
    pub(crate) fn handle_output_consent_message(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        self.build_state.outside_form = None;
        let Some(pending) = self.build_state.pending_outside.take() else {
            return;
        };
        if result == ModalResult::Yes {
            let mut changed = false;
            for (project, output) in &pending.approvals {
                changed |= self.settings.allow_build_output(project, output);
            }
            if changed {
                self.save_settings(ui);
            }
            let PendingOutsideBuild {
                request,
                allow_errors,
                is_export,
                ..
            } = pending;
            self.start_build_request(ui, request, allow_errors, is_export);
        } else {
            self.log_output(
                ui,
                "Build canceled: the output folder is outside the project".to_owned(),
            );
            status::set_message(ui, self.status, "Build canceled");
        }
    }
}
