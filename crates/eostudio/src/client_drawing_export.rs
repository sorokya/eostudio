//! Export Client Drawing dialog: format, output folder, categories and
//! changed-only choice, with settings remembered per project.

use std::collections::BTreeSet;
use std::path::Path;

use bevel::{
    BorderStyle, Button, CheckBox, ColorRole, ComboBox, ComboStyle, Edit, FormId, GroupBox, Handle,
    Label, ModalResult, TextColor, Ui,
};
use eostudio_core::client_tables::ClientCategory;
use eostudio_core::project::{NativeFs, OutputFile, check_project_output, write_output_files};
use eostudio_formats::client_drawing::{
    self, ClientDrawingExportOptions, ClientDrawingFormat, parse_category,
};

use crate::app::App;
use crate::dialogs::messages::FolderTarget;
use crate::msg::{ClientDrawingMsg, Msg};
use crate::settings::{ClientDrawingExportSettings, Settings};
use crate::shell::status;

/// The modal Export Client Drawing dialog widgets and current choices.
pub struct ClientDrawingExportDialog {
    pub form: FormId,
    #[allow(dead_code)]
    pub format_combo: Handle<ComboBox<Msg>>,
    pub output_edit: Handle<Edit<Msg>>,
    #[allow(dead_code)]
    pub category_checks: [Handle<CheckBox<Msg>>; 8],
    #[allow(dead_code)]
    pub changed_check: Handle<CheckBox<Msg>>,
    pub status_label: Handle<Label>,
    pub export_button: Handle<Button<Msg>>,
    pub cancel_button: Handle<Button<Msg>>,
    pub format_index: usize,
    pub output: String,
    pub categories: BTreeSet<ClientCategory>,
    pub changed_only: bool,
    pub last_error: String,
}

fn show_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    format_index: usize,
    output: &str,
    categories: &BTreeSet<ClientCategory>,
    changed_only: bool,
) -> ClientDrawingExportDialog {
    let width = 620;
    let height = 356;
    let format_index = format_index.min(ClientDrawingFormat::ALL.len() - 1);
    let mut form = ui
        .form()
        .caption("Export Client Drawing")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::ClientDrawing(ClientDrawingMsg::ExportResult(result)));
    form.add(
        Label::new("Export the project's client drawing values for your own client build.")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 12, width - 28, 30),
    );
    form.add(Label::new("&Format:").bounds(14, 50, 104, 14));
    let format_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Format")
            .style(ComboStyle::DropDownList)
            .items(ClientDrawingFormat::ALL.iter().map(|format| format.label()))
            .with_selected(format_index)
            .bounds(126, 46, 260, 21)
            .on_change(|row| Msg::ClientDrawing(ClientDrawingMsg::ExportFormat(row.unwrap_or(0)))),
    );
    form.add(Label::new("&Output Folder:").bounds(14, 80, 104, 14));
    let output_edit = form.add(
        Edit::new(output)
            .with_accessible_name("Output folder")
            .bounds(126, 76, width - 126 - 14 - 96 - 8, 21)
            .on_change(|text| Msg::ClientDrawing(ClientDrawingMsg::ExportOutput(text))),
    );
    form.add(
        Button::new("&Browse\u{2026}")
            .bounds(width - 14 - 92, 75, 92, 23)
            .on_click(Msg::ClientDrawing(ClientDrawingMsg::ExportBrowse)),
    );
    let groups = form.add(GroupBox::new("Groups").bounds(14, 112, width - 28, 112));
    let mut category_checks = Vec::with_capacity(8);
    for (index, category) in ClientCategory::ALL.iter().enumerate() {
        let col = index % 2;
        let row = index / 2;
        let check = form.ui().add(
            groups,
            CheckBox::new(category.label())
                .checked(categories.contains(category))
                .with_hint(format!("Include {} in the export", category.label()))
                .bounds(14 + col as i32 * 292, 22 + row as i32 * 21, 280, 17)
                .on_change(move |checked| {
                    Msg::ClientDrawing(ClientDrawingMsg::ExportCategory { index, checked })
                }),
        );
        category_checks.push(check);
    }
    let category_checks: [Handle<CheckBox<Msg>>; 8] = category_checks
        .try_into()
        .unwrap_or_else(|_| unreachable!("eight category check boxes"));
    let changed_check = form.add(
        CheckBox::new("Only values changed from the client default")
            .checked(changed_only)
            .with_hint("Write only the values that differ from the preset defaults")
            .bounds(14, 236, 360, 17)
            .on_change(|checked| Msg::ClientDrawing(ClientDrawingMsg::ExportChangedOnly(checked))),
    );
    let status_label = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 260, width - 28, 44),
    );
    let export_button = form.add(
        Button::new("&Export")
            .default(true)
            .bounds(width - 14 - 82 - 8 - 78, height - 38, 82, 23)
            .on_click(Msg::ClientDrawing(ClientDrawingMsg::ExportStart)),
    );
    let cancel_button = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 38, 78, 23),
    );
    form.ui()[output_edit].set_selection(0, 0);
    form.ui().focus(output_edit);
    let dialog = ClientDrawingExportDialog {
        form: form.id(),
        format_combo,
        output_edit,
        category_checks,
        changed_check,
        status_label,
        export_button,
        cancel_button,
        format_index,
        output: output.trim().to_owned(),
        categories: categories.clone(),
        changed_only,
        last_error: String::new(),
    };
    update_dialog(ui, &dialog);
    dialog
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &ClientDrawingExportDialog) {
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
    if ui[dialog.format_combo].selected() != Some(dialog.format_index) {
        ui[dialog.format_combo].set_selected(Some(dialog.format_index));
    }
    for (index, category) in ClientCategory::ALL.iter().enumerate() {
        let checked = dialog.categories.contains(category);
        if ui[dialog.category_checks[index]].is_checked() != checked {
            ui[dialog.category_checks[index]].set_checked(checked);
        }
    }
    if ui[dialog.changed_check].is_checked() != dialog.changed_only {
        ui[dialog.changed_check].set_checked(dialog.changed_only);
    }
    ui[dialog.export_button].set_enabled(has_output && !dialog.categories.is_empty());
    ui[dialog.cancel_button].set_enabled(true);
    let format = ClientDrawingFormat::from_index(dialog.format_index);
    if !dialog.last_error.is_empty() {
        ui[dialog.status_label].set_caption(format!("Export failed: {}", dialog.last_error));
        ui[dialog.status_label].set_text_color(Some(TextColor::Role(ColorRole::ErrorText)));
        return;
    }
    ui[dialog.status_label].set_text_color(None);
    let changed = if dialog.changed_only {
        " Changed values only."
    } else {
        ""
    };
    ui[dialog.status_label].set_caption(format!(
        "Writes {} with {} of {} groups.{}",
        format.file_name(),
        dialog.categories.len(),
        ClientCategory::ALL.len(),
        changed
    ));
}

impl App {
    pub(crate) fn open_client_drawing_export_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.client_drawing_export_dialog.is_some() {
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
        let project_key = self
            .current_project_key
            .clone()
            .or_else(|| Some(Settings::project_key(&open.path)));
        let saved = project_key
            .as_deref()
            .map(|key| self.settings.client_drawing_export_for(key))
            .unwrap_or_default();
        let categories = match saved.categories.as_ref() {
            Some(keys) => keys
                .iter()
                .filter_map(|key| parse_category(key))
                .collect::<BTreeSet<_>>(),
            None => ClientCategory::ALL.into_iter().collect(),
        };
        let output = if !saved.output.trim().is_empty() {
            saved.output.clone()
        } else {
            self.export_dialog_dir()
                .unwrap_or_else(|| open.path.join("build").to_string_lossy().into_owned())
        };
        let dialog = show_dialog(
            ui,
            self.form,
            saved.format,
            &output,
            &categories,
            saved.changed_only,
        );
        self.client_drawing_export_dialog = Some(dialog);
        self.remember_client_drawing_export(ui);
    }

    pub(crate) fn handle_client_drawing_export_message(
        &mut self,
        ui: &mut Ui<Msg>,
        msg: ClientDrawingMsg,
    ) -> bool {
        match msg {
            ClientDrawingMsg::ExportOpen => {
                self.open_client_drawing_export_dialog(ui);
                return true;
            }
            ClientDrawingMsg::ExportFormat(row) => {
                if let Some(dialog) = self.client_drawing_export_dialog.as_mut() {
                    dialog.format_index = row.min(ClientDrawingFormat::ALL.len() - 1);
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            ClientDrawingMsg::ExportOutput(text) => {
                if let Some(dialog) = self.client_drawing_export_dialog.as_mut() {
                    dialog.output = text;
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            ClientDrawingMsg::ExportBrowse => {
                self.open_folder_picker(ui, FolderTarget::ClientDrawingExportOutput);
                return true;
            }
            ClientDrawingMsg::ExportCategory { index, checked } => {
                if let Some(dialog) = self.client_drawing_export_dialog.as_mut()
                    && let Some(category) = ClientCategory::ALL.get(index)
                {
                    if checked {
                        dialog.categories.insert(*category);
                    } else {
                        dialog.categories.remove(category);
                    }
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            ClientDrawingMsg::ExportChangedOnly(checked) => {
                if let Some(dialog) = self.client_drawing_export_dialog.as_mut() {
                    dialog.changed_only = checked;
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            ClientDrawingMsg::ExportStart => {
                self.start_client_drawing_export(ui);
                return true;
            }
            ClientDrawingMsg::ExportResult(result) => {
                if let Some(dialog) = self.client_drawing_export_dialog.take() {
                    ui.close(dialog.form);
                    self.remember_client_drawing_export(ui);
                }
                let _ = result;
                return true;
            }
            _ => return false,
        }
        self.remember_client_drawing_export(ui);
        true
    }

    fn start_client_drawing_export(&mut self, ui: &mut Ui<Msg>) {
        let Some(dialog) = self.client_drawing_export_dialog.as_ref() else {
            return;
        };
        let format = ClientDrawingFormat::from_index(dialog.format_index);
        let options = ClientDrawingExportOptions {
            categories: dialog.categories.clone(),
            changed_only: dialog.changed_only,
        };
        let output = dialog.output.trim().to_owned();
        if output.is_empty() {
            if let Some(dialog) = self.client_drawing_export_dialog.as_mut() {
                dialog.last_error = "Choose an output folder.".to_owned();
                update_dialog(ui, dialog);
            }
            return;
        }
        if options.categories.is_empty() {
            if let Some(dialog) = self.client_drawing_export_dialog.as_mut() {
                dialog.last_error = "Choose at least one group.".to_owned();
                update_dialog(ui, dialog);
            }
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let root = open.path.to_string_lossy();
        if let Err(refusal) = check_project_output(&open.project, &root, &output) {
            let message = refusal.message().to_owned();
            if let Some(dialog) = self.client_drawing_export_dialog.as_mut() {
                dialog.last_error = message.clone();
                update_dialog(ui, dialog);
            }
            status::set_message(ui, self.status, message);
            return;
        }
        let rendered = match client_drawing::render_client_drawing(
            &open.project.client_tables,
            format,
            &options,
        ) {
            Ok(rendered) => rendered,
            Err(error) => {
                if let Some(dialog) = self.client_drawing_export_dialog.as_mut() {
                    dialog.last_error = error.to_string();
                    update_dialog(ui, dialog);
                }
                status::set_message(ui, self.status, format!("Export failed: {error}"));
                return;
            }
        };
        let folder = Path::new(&output);
        let path = folder.join(&rendered.file_name);
        let output_file = OutputFile::new(&rendered.file_name, rendered.contents.as_bytes());
        if let Err(error) = write_output_files(&NativeFs, &output, &[output_file]) {
            let message = format!("Could not write {}: {error}", path.display());
            if let Some(dialog) = self.client_drawing_export_dialog.as_mut() {
                dialog.last_error = message.clone();
                update_dialog(ui, dialog);
            }
            status::set_message(ui, self.status, message);
            return;
        }
        self.remember_client_drawing_export(ui);
        let message = format!(
            "Exported Client Drawing to {} ({} entries, {} fields)",
            path.display(),
            rendered.entries,
            rendered.fields
        );
        self.log_output(ui, message.clone());
        status::set_message(ui, self.status, message);
        if let Some(dialog) = self.client_drawing_export_dialog.take() {
            ui.close(dialog.form);
        }
    }

    pub(crate) fn remember_client_drawing_export(&mut self, ui: &mut Ui<Msg>) {
        let Some(dialog) = self.client_drawing_export_dialog.as_ref() else {
            return;
        };
        let Some(key) = self.current_project_key.clone().or_else(|| {
            self.open
                .as_ref()
                .map(|open| Settings::project_key(&open.path))
        }) else {
            return;
        };
        let settings = ClientDrawingExportSettings {
            format: dialog.format_index,
            changed_only: dialog.changed_only,
            categories: Some(
                dialog
                    .categories
                    .iter()
                    .map(|category| category.key().to_owned())
                    .collect(),
            ),
            output: dialog.output.clone(),
        };
        if self.settings.client_drawing_export_for(&key) != settings {
            self.settings.set_client_drawing_export(&key, settings);
            self.save_settings(ui);
        }
    }
}
