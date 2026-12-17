//! Import dialog (M11 B): format, source folder, target project folder, schema
//! preset or automatic detection, background progress and loss report.

use std::path::PathBuf;

use bevel::{
    BorderStyle, Button, ComboBox, ComboStyle, Edit, FormId, Handle, Label, ProgressBar, Ui,
};
use eostudio_core::schema::presets;

use crate::app::App;
use crate::dialogs::messages::{FolderTarget, ImportFormat, WorkMsg};
use crate::msg::Msg;
use crate::shell::build::{ImportPreset, ImportRequest};
use crate::shell::status;

pub struct ImportDialog {
    pub form: FormId,
    #[allow(dead_code)] // kept for tests and dialog focus
    pub format_combo: Handle<ComboBox<Msg>>,
    pub source_edit: Handle<Edit<Msg>>,
    pub target_edit: Handle<Edit<Msg>>,
    pub preset_combo: Handle<ComboBox<Msg>>,
    pub progress: Handle<ProgressBar>,
    pub status_label: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub cancel: Handle<Button<Msg>>,
    pub source: String,
    pub target: String,
    pub format_index: usize,
    pub preset_index: usize,
    pub job_token: Option<u64>,
    pub running: bool,
    pub last_error: String,
}

const DETECT_ITEM: &str = "Detect automatically";

fn preset_items(supports_detect: bool) -> Vec<String> {
    let mut items: Vec<String> = presets::preset_names()
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    if supports_detect {
        items.push(DETECT_ITEM.to_owned());
    }
    items
}

pub fn show_import_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    initial_format: usize,
    initial_source: &str,
    initial_target: &str,
) -> ImportDialog {
    let width = 620;
    let height = 342;
    let format_index = initial_format.min(ImportFormat::ALL.len() - 1);
    let current_format = ImportFormat::from_index(format_index);
    let mut form = ui
        .form()
        .caption("Import Project Data")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::ImportResult(result)));
    form.add(
        Label::new(
            "Import Vanilla server or client data, an EOSERV/etheos folder, or a Deep (REOSERV) data folder. \
             The project is created if the target folder is missing or empty.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(12, 10, width - 24, 32),
    );
    form.add(
        Label::new("&Format:")
            .show_accel_char(false)
            .bounds(12, 52, 86, 14),
    );
    let format_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(ImportFormat::ALL.iter().map(|f| f.label()))
            .selected(format_index)
            .bounds(100, 48, 240, 21)
            .on_change(|row| Msg::Work(WorkMsg::ImportFormat(row.unwrap_or(0)))),
    );
    form.add(
        Label::new("S&chema:")
            .show_accel_char(false)
            .bounds(356, 52, 62, 14),
    );
    let preset_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(preset_items(current_format.supports_detect()))
            .selected(0)
            .bounds(420, 48, 188, 21)
            .on_change(|row| Msg::Work(WorkMsg::ImportPreset(row.unwrap_or(0)))),
    );

    form.add(
        Label::new("&Source folder:")
            .show_accel_char(false)
            .bounds(12, 84, 86, 14),
    );
    let source_edit = form.add(
        Edit::new(initial_source)
            .bounds(100, 80, 410, 21)
            .on_change(|text| Msg::Work(WorkMsg::ImportSource(text))),
    );
    form.add(
        Button::new("&Browse\u{2026}")
            .bounds(516, 79, 92, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(FolderTarget::ImportSource))),
    );

    form.add(
        Label::new("&Target project:")
            .show_accel_char(false)
            .bounds(12, 114, 86, 14),
    );
    let target_edit = form.add(
        Edit::new(initial_target)
            .bounds(100, 110, 410, 21)
            .on_change(|text| Msg::Work(WorkMsg::ImportTarget(text))),
    );
    form.add(
        Button::new("B&rowse\u{2026}")
            .bounds(516, 109, 92, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(FolderTarget::ImportTarget))),
    );

    form.add(
        Label::new("Progress:")
            .show_accel_char(false)
            .bounds(12, 148, 64, 14),
    );
    let progress = form.add(ProgressBar::horizontal().range(0, 100).position(0).bounds(
        80,
        146,
        width - 92,
        16,
    ));
    let status_label = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 172, width - 24, 74),
    );
    form.add(
        Label::new(
            "Detection failures report the file and byte offset where parsing failed. \
             The loss report opens in a tab when the import completes.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .text_color(bevel::ColorRole::GrayText)
        .bounds(12, 248, width - 24, 32),
    );
    let ok = form.add(
        Button::new("&Import")
            .default(true)
            .bounds(width - 12 - 82 - 8 - 78, height - 53, 82, 23)
            .on_click(Msg::Work(WorkMsg::ImportStart)),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 53, 78, 23),
    );
    form.ui().focus(source_edit);
    let dialog = ImportDialog {
        form: form.id(),
        format_combo,
        source_edit,
        target_edit,
        preset_combo,
        progress,
        status_label,
        ok,
        cancel,
        source: initial_source.trim().to_owned(),
        target: initial_target.trim().to_owned(),
        format_index,
        preset_index: 0,
        job_token: None,
        running: false,
        last_error: String::new(),
    };
    update_dialog(ui, &dialog);
    dialog
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &ImportDialog) {
    let has_fields = !dialog.source.trim().is_empty() && !dialog.target.trim().is_empty();
    ui[dialog.ok].set_enabled(has_fields && !dialog.running);
    ui[dialog.cancel].set_enabled(!dialog.running);
    if dialog.running {
        return;
    }
    let format = ImportFormat::from_index(dialog.format_index);
    let preset_count = preset_items(format.supports_detect()).len();
    let preset_index = dialog.preset_index.min(preset_count.saturating_sub(1));
    let message = if dialog.source.trim().is_empty() {
        "Choose the source folder to import from.".to_owned()
    } else if dialog.target.trim().is_empty() {
        "Choose the target project folder (it may be new or empty).".to_owned()
    } else if format.supports_detect() && preset_index >= presets::preset_names().len() {
        format!(
            "{}: the schema preset will be detected from the source files.",
            format.label()
        )
    } else {
        format!(
            "{}: import with preset {}.",
            format.label(),
            presets::preset_names()
                .get(preset_index)
                .copied()
                .unwrap_or(presets::DEFAULT_PRESET)
        )
    };
    ui[dialog.status_label].set_caption(message);
}

impl App {
    pub(crate) fn handle_import_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::ImportFormat(row) => {
                let Some(dialog) = self.import_dialog.as_mut() else {
                    return;
                };
                dialog.format_index = row.min(ImportFormat::ALL.len() - 1);
                let format = ImportFormat::from_index(dialog.format_index);
                let items = preset_items(format.supports_detect());
                ui[dialog.preset_combo].set_items(items);
                if !format.supports_detect() && dialog.preset_index >= presets::preset_names().len()
                {
                    dialog.preset_index = 0;
                }
                ui[dialog.preset_combo].select(Some(dialog.preset_index));
                dialog.last_error.clear();
                update_dialog(ui, dialog);
            }
            WorkMsg::ImportSource(text) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    dialog.source = text;
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportTarget(text) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    dialog.target = text;
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportPreset(row) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    let format = ImportFormat::from_index(dialog.format_index);
                    let max = preset_items(format.supports_detect())
                        .len()
                        .saturating_sub(1);
                    dialog.preset_index = row.min(max);
                    dialog.last_error.clear();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportStart => self.start_import_from_dialog(ui),
            WorkMsg::ImportResult(result) => {
                if result != bevel::ModalResult::Ok
                    && let Some(dialog) = self.import_dialog.take()
                    && !dialog.running
                {
                    ui.close(dialog.form);
                }
            }
            _ => {}
        }
    }

    fn start_import_from_dialog(&mut self, ui: &mut Ui<Msg>) {
        let Some(dialog) = self.import_dialog.as_mut() else {
            return;
        };
        if dialog.running {
            return;
        }
        let source_text = dialog.source.trim().to_owned();
        let target_text = dialog.target.trim().to_owned();
        if source_text.is_empty() || target_text.is_empty() {
            dialog.last_error =
                "Choose both a source folder and a target project folder.".to_owned();
            ui[dialog.status_label].set_caption(dialog.last_error.clone());
            ui[dialog.ok].set_enabled(false);
            return;
        }
        let source = PathBuf::from(&source_text);
        let target = PathBuf::from(&target_text);
        let format = ImportFormat::from_index(dialog.format_index);
        let preset_names = presets::preset_names();
        let preset = if format.supports_detect() && dialog.preset_index >= preset_names.len() {
            ImportPreset::Detect
        } else {
            ImportPreset::Preset(
                preset_names
                    .get(dialog.preset_index)
                    .copied()
                    .unwrap_or(presets::DEFAULT_PRESET)
                    .to_owned(),
            )
        };
        let Some(token) = self.start_import_job(
            ui,
            ImportRequest {
                format,
                source,
                target,
                preset,
            },
        ) else {
            return;
        };
        if let Some(dialog) = self.import_dialog.as_mut() {
            dialog.running = true;
            dialog.job_token = Some(token);
            dialog.last_error.clear();
            ui[dialog.ok].set_enabled(false);
            ui[dialog.cancel].set_enabled(false);
            ui[dialog.progress].set_position(0);
            ui[dialog.status_label].set_caption("Starting import...".to_owned());
        }
    }

    pub(crate) fn open_import_dialog(&mut self, ui: &mut Ui<Msg>, format_index: usize) {
        if self.import_dialog.is_some() {
            return;
        }
        let initial_source = if self.settings.default_import_folder.trim().is_empty() {
            self.open
                .as_ref()
                .and_then(|open| open.path.parent())
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            self.settings.default_import_folder.clone()
        };
        let initial_target = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.settings.default_projects_folder.clone());
        let dialog = show_import_dialog(
            ui,
            self.form,
            format_index,
            &initial_source,
            &initial_target,
        );
        self.import_dialog = Some(dialog);
        status::set_message(ui, self.status, "Import dialog opened");
    }
}
