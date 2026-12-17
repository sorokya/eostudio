//! Import dialog (M11 B): format, source folder, new-project folder when no
//! project is open, schema preset or automatic detection, conflict policy
//! (Skip / Overwrite), background progress and loss report.

use std::path::PathBuf;

use bevel::{
    BorderStyle, Button, ComboBox, ComboStyle, Edit, FormId, Handle, Label, ProgressBar,
    RadioButton, Ui,
};
use eostudio_core::schema::presets;
use eostudio_formats::ConflictPolicy;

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
    pub target_label: Handle<Label>,
    pub target_edit: Handle<Edit<Msg>>,
    pub target_browse: Handle<Button<Msg>>,
    pub preset_combo: Handle<ComboBox<Msg>>,
    pub overwrite_radio: Handle<RadioButton<Msg>>,
    pub skip_radio: Handle<RadioButton<Msg>>,
    pub progress: Handle<ProgressBar>,
    pub status_label: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub cancel: Handle<Button<Msg>>,
    pub source: String,
    pub target: String,
    pub format_index: usize,
    pub preset_index: usize,
    pub conflict_policy: ConflictPolicy,
    pub project_open: bool,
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
    project_open: bool,
) -> ImportDialog {
    let width = 620;
    let compact = project_open;
    let conflict_y = if compact { 116 } else { 144 };
    let progress_y = conflict_y + 34;
    let status_y = progress_y + 22;
    let help_y = status_y + 60;
    let height = help_y + 94;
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
            "Import Vanilla server or client data, an EOSERV/etheos folder, or a Deep \
             (EoPub serv_*.epf) data folder exported by the official EoPub editor. When a \
             project is open the import goes into that project; otherwise the project is \
             created if the folder is missing or empty.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(12, 10, width - 24, 32),
    );
    form.add(Label::new("&Format:").bounds(12, 52, 86, 14));
    let format_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(ImportFormat::ALL.iter().map(|f| f.label()))
            .selected(format_index)
            .bounds(100, 48, 240, 21)
            .on_change(|row| Msg::Work(WorkMsg::ImportFormat(row.unwrap_or(0)))),
    );
    form.add(Label::new("S&chema:").bounds(356, 52, 62, 14));
    let preset_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(preset_items(current_format.supports_detect()))
            .selected(0)
            .bounds(420, 48, 188, 21)
            .on_change(|row| Msg::Work(WorkMsg::ImportPreset(row.unwrap_or(0)))),
    );

    form.add(Label::new("&Source folder:").bounds(12, 84, 86, 14));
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

    let target_label = form.add(
        Label::new("New project &folder:")
            .visible(!compact)
            .bounds(12, 114, 100, 14),
    );
    let target_edit = form.add(
        Edit::new(if compact { "" } else { initial_target })
            .visible(!compact)
            .bounds(112, 110, 398, 21)
            .on_change(|text| Msg::Work(WorkMsg::ImportTarget(text))),
    );
    let target_browse = form.add(
        Button::new("B&rowse\u{2026}")
            .visible(!compact)
            .bounds(516, 109, 92, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(FolderTarget::ImportTarget))),
    );

    form.add(
        Label::new("When data already exists:")
            .show_accel_char(false)
            .bounds(12, conflict_y + 1, 150, 14),
    );
    let skip_radio = form.add(
        RadioButton::new("&Skip")
            .checked(true)
            .bounds(168, conflict_y, 76, 17)
            .on_select(Msg::Work(WorkMsg::ImportConflict(false))),
    );
    let overwrite_radio = form.add(
        RadioButton::new("&Overwrite")
            .bounds(250, conflict_y, 110, 17)
            .on_select(Msg::Work(WorkMsg::ImportConflict(true))),
    );

    form.add(
        Label::new("Progress:")
            .show_accel_char(false)
            .bounds(12, progress_y + 2, 64, 14),
    );
    let progress = form.add(ProgressBar::horizontal().range(0, 100).position(0).bounds(
        80,
        progress_y,
        width - 92,
        16,
    ));
    let status_label = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, status_y, width - 24, 54),
    );
    form.add(
        Label::new(
            "Detection failures report the file and byte offset where parsing failed. \
             Skip keeps existing records and files; Overwrite replaces records by key and \
             files by path. The loss report opens in a tab when the import completes.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .text_color(bevel::ColorRole::GrayText)
        .bounds(12, help_y, width - 24, 32),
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
        target_label,
        target_edit,
        target_browse,
        preset_combo,
        overwrite_radio,
        skip_radio,
        progress,
        status_label,
        ok,
        cancel,
        source: initial_source.trim().to_owned(),
        target: initial_target.trim().to_owned(),
        format_index,
        preset_index: 0,
        conflict_policy: ConflictPolicy::Skip,
        project_open,
        job_token: None,
        running: false,
        last_error: String::new(),
    };
    update_dialog(ui, &dialog);
    dialog
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &ImportDialog) {
    ui[dialog.target_label].set_visible(!dialog.project_open);
    ui[dialog.target_edit].set_visible(!dialog.project_open);
    ui[dialog.target_browse].set_visible(!dialog.project_open);
    let has_source = !dialog.source.trim().is_empty();
    let has_target = dialog.project_open || !dialog.target.trim().is_empty();
    ui[dialog.ok].set_enabled(has_source && has_target && !dialog.running);
    ui[dialog.cancel].set_enabled(!dialog.running);
    if dialog.running {
        return;
    }
    let format = ImportFormat::from_index(dialog.format_index);
    let preset_count = preset_items(format.supports_detect()).len();
    let preset_index = dialog.preset_index.min(preset_count.saturating_sub(1));
    let message = if dialog.source.trim().is_empty() {
        "Choose the source folder to import from.".to_owned()
    } else if !dialog.project_open && dialog.target.trim().is_empty() {
        "Choose a folder for the new project (it may be new or empty).".to_owned()
    } else if format.supports_detect() && preset_index >= presets::preset_names().len() {
        format!(
            "{}: the schema preset will be detected from the source files.",
            format.label()
        )
    } else {
        let preset = presets::preset_names()
            .get(preset_index)
            .copied()
            .unwrap_or(presets::DEFAULT_PRESET);
        if dialog.project_open {
            format!(
                "{} into the open project with preset {preset} (existing data: {}).",
                format.label(),
                dialog.conflict_policy.label()
            )
        } else {
            format!("{}: import with preset {preset}.", format.label())
        }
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
            WorkMsg::ImportConflict(overwrite) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    dialog.conflict_policy = if overwrite {
                        ConflictPolicy::Overwrite
                    } else {
                        ConflictPolicy::Skip
                    };
                    ui[dialog.skip_radio].set_checked(!overwrite);
                    ui[dialog.overwrite_radio].set_checked(overwrite);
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
        let Some(dialog) = self.import_dialog.as_ref() else {
            return;
        };
        if dialog.running {
            return;
        }
        let source_text = dialog.source.trim().to_owned();
        let target_text = dialog.target.trim().to_owned();
        let format = ImportFormat::from_index(dialog.format_index);
        let project_open = dialog.project_open;
        let policy = dialog.conflict_policy;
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
        let ok_handle = dialog.ok;
        let status_handle = dialog.status_label;
        if source_text.is_empty() {
            let message = "Choose the source folder to import from.".to_owned();
            if let Some(dialog) = self.import_dialog.as_mut() {
                dialog.last_error = message.clone();
            }
            ui[status_handle].set_caption(message);
            ui[ok_handle].set_enabled(false);
            return;
        }
        let target = if project_open {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let target = open.path.clone();
            if !self.save_project(ui) {
                return;
            }
            target
        } else {
            if target_text.is_empty() {
                let message = "Choose a folder for the new project.".to_owned();
                if let Some(dialog) = self.import_dialog.as_mut() {
                    dialog.last_error = message.clone();
                }
                ui[status_handle].set_caption(message);
                ui[ok_handle].set_enabled(false);
                return;
            }
            PathBuf::from(&target_text)
        };
        let target_text = target.to_string_lossy().into_owned();
        let source = PathBuf::from(&source_text);
        let Some(token) = self.start_import_job(
            ui,
            ImportRequest {
                format,
                source,
                target,
                preset,
                policy,
                applied_to_open: project_open,
            },
        ) else {
            return;
        };
        if let Some(dialog) = self.import_dialog.as_mut() {
            dialog.running = true;
            dialog.job_token = Some(token);
            dialog.last_error.clear();
            dialog.target = target_text;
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
        let project_open = self.open.is_some();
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
            if project_open { "" } else { &initial_target },
            project_open,
        );
        self.import_dialog = Some(dialog);
        status::set_message(ui, self.status, "Import dialog opened");
    }
}
