//! Export dialog (M11 B): format, output folder, id policy, background
//! progress and loss report.

use bevel::{
    BorderStyle, Button, ComboBox, ComboStyle, Edit, FormId, Handle, Label, ProgressBar, Ui,
};

use crate::app::App;
use crate::dialogs::messages::{ExportFormat, FolderTarget, WorkMsg};
use crate::msg::Msg;
use crate::shell::status;

pub struct ExportDialog {
    pub form: FormId,
    #[allow(dead_code)] // kept for tests and dialog focus
    pub format_combo: Handle<ComboBox<Msg>>,
    pub output_edit: Handle<Edit<Msg>>,
    #[allow(dead_code)] // kept for tests and dialog focus
    pub id_policy_combo: Handle<ComboBox<Msg>>,
    pub progress: Handle<ProgressBar>,
    pub status_label: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub cancel: Handle<Button<Msg>>,
    pub output: String,
    pub format_index: usize,
    pub id_policy_index: usize,
    pub job_token: Option<u64>,
    pub running: bool,
    pub last_error: String,
}

pub fn show_export_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    initial_format: usize,
    initial_output: &str,
) -> ExportDialog {
    let width = 600;
    let height = 286;
    let format_index = initial_format.min(ExportFormat::ALL.len() - 1);
    let mut form = ui
        .form()
        .caption("Export Project")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::ExportResult(result)));
    form.add(
        Label::new(
            "Export the open project. The loss report opens in a tab when the export finishes.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 12, width - 28, 30),
    );
    form.add(Label::new("&Format:").bounds(14, 54, 104, 14));
    let format_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Format")
            .style(ComboStyle::DropDownList)
            .items(ExportFormat::ALL.iter().map(|f| f.label()))
            .with_selected(format_index)
            .bounds(126, 50, 280, 21)
            .on_change(|row| Msg::Work(WorkMsg::ExportFormat(row.unwrap_or(0)))),
    );
    form.add(Label::new("&Output Folder:").bounds(14, 86, 104, 14));
    let output_edit = form.add(
        Edit::new(initial_output)
            .with_accessible_name("Output folder")
            .bounds(126, 82, width - 126 - 14 - 96 - 8, 21)
            .on_change(|text| Msg::Work(WorkMsg::ExportOutput(text))),
    );
    form.add(
        Button::new("&Browse\u{2026}")
            .bounds(width - 14 - 92, 81, 92, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(FolderTarget::ExportOutput))),
    );
    form.add(Label::new("File &IDs:").bounds(14, 118, 104, 14));
    let id_policy_combo = form.add(
        ComboBox::new()
            .with_accessible_name("File IDs")
            .style(ComboStyle::DropDownList)
            .items([
                "Keep existing IDs (stable)",
                "Renumber in key order (compact)",
            ])
            .with_selected(0)
            .bounds(126, 114, 320, 21)
            .on_change(|row| Msg::Work(WorkMsg::ExportIdPolicy(row.unwrap_or(0)))),
    );
    form.add(
        Label::new("Progress:")
            .show_accel_char(false)
            .bounds(14, 150, 104, 14),
    );
    let progress = form.add(
        ProgressBar::horizontal()
            .with_range(0, 100)
            .with_position(0)
            .bounds(126, 148, width - 140, 16),
    );
    let status_label = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 174, width - 28, 44),
    );
    let ok = form.add(
        Button::new("&Export")
            .default(true)
            .bounds(width - 14 - 82 - 8 - 78, height - 35, 82, 23)
            .on_click(Msg::Work(WorkMsg::ExportStart)),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23),
    );
    form.ui()[output_edit].set_selection(0, 0);
    form.ui().focus(output_edit);
    let dialog = ExportDialog {
        form: form.id(),
        format_combo,
        output_edit,
        id_policy_combo,
        progress,
        status_label,
        ok,
        cancel,
        output: initial_output.trim().to_owned(),
        format_index,
        id_policy_index: 0,
        job_token: None,
        running: false,
        last_error: String::new(),
    };
    update_dialog(ui, &dialog);
    dialog
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &ExportDialog) {
    let has_output = !dialog.output.trim().is_empty();
    let output_text = dialog.output.trim().to_owned();
    ui[dialog.output_edit].set_hint(if output_text.is_empty() {
        "Output folder".to_owned()
    } else {
        output_text
    });
    if !ui.has_focus(dialog.output_edit) {
        ui[dialog.output_edit].set_selection(0, 0);
    }
    ui[dialog.ok].set_enabled(has_output && !dialog.running);
    // Cancel stays available while a job runs so it can really cancel it.
    ui[dialog.cancel].set_enabled(true);
    if dialog.running {
        return;
    }
    if has_output {
        let format = ExportFormat::from_index(dialog.format_index);
        let ids = if dialog.id_policy_index == 0 {
            "existing numeric IDs are kept"
        } else {
            "numeric IDs are renumbered in key order"
        };
        ui[dialog.status_label].set_caption(format!("Export as {}. Note: {ids}.", format.label()));
    } else {
        ui[dialog.status_label]
            .set_caption("Choose an output folder for the exported files.".to_owned());
    }
}

impl App {
    pub(crate) fn handle_export_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::ExportFormat(row) => {
                if let Some(dialog) = self.export_dialog.as_mut() {
                    dialog.format_index = row.min(ExportFormat::ALL.len() - 1);
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ExportOutput(text) => {
                if let Some(dialog) = self.export_dialog.as_mut() {
                    dialog.output = text;
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ExportIdPolicy(row) => {
                if let Some(dialog) = self.export_dialog.as_mut() {
                    dialog.id_policy_index = row.min(1);
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ExportStart => self.start_export_from_dialog(ui),
            WorkMsg::ExportResult(result) => {
                if result == bevel::ModalResult::Ok {
                    return;
                }
                let Some(dialog) = self.export_dialog.take() else {
                    return;
                };
                ui.close(dialog.form);
                if dialog.running {
                    if let Some(cancel) = self.build_state.active_cancel.clone() {
                        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    self.log_output(ui, "Canceling export\u{2026}".to_owned());
                    status::set_message(ui, self.status, "Canceling export\u{2026}");
                }
            }
            _ => {}
        }
    }

    pub(crate) fn open_export_dialog(&mut self, ui: &mut Ui<Msg>, format_index: usize) {
        if self.export_dialog.is_some() {
            return;
        }
        let committed = self.commit_focused_edit(ui);
        crate::editor::grid_ops::finish_pending_row(self, ui);
        if self.block_save_if_invalid(ui) || !committed {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            status::set_message(ui, self.status, "No project open");
            return;
        };
        let initial_output = if self.settings.default_export_folder.trim().is_empty() {
            open.path.join("build").to_string_lossy().into_owned()
        } else {
            self.settings.default_export_folder.clone()
        };
        let dialog = show_export_dialog(ui, self.form, format_index, &initial_output);
        self.export_dialog = Some(dialog);
    }
}
