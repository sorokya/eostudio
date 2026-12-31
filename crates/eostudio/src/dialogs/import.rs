//! The single Import dialog: add files or folders (buttons or drag and drop),
//! auto-detect every file's format and data set, resolve source conflicts and
//! existing project data, choose the new project folder/name when none is open,
//! run the import in the background, and show the loss report.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevel::{
    BorderStyle, Button, Canvas, Column, ComboBox, ComboStyle, Edit, FileDialog, FileDialogOptions,
    FileFilter, FileView, FormId, Handle, Label, ListItem, ListView, ModalResult, Point,
    ProgressBar, RadioButton, Rect, Ui,
};
use eostudio_core::project::{Fs, NativeFs, Project};
use eostudio_core::schema::presets;
use eostudio_formats::import_flow::{
    DataSetId, DetectedFile, Detector, DiscoveryRow, InputFile, PresetDetection, SourceCandidate,
    add_builtin_arenas_row, add_not_imported_row, dataset_exists_in_project, discover_with,
};
use eostudio_formats::scan;

use crate::app::App;
use crate::app_colors::AppColors;
use crate::dialogs::messages::{FolderTarget, WorkMsg};
use crate::import_report::ImportSkippedItem;
use crate::msg::Msg;
use crate::shell::build::{ImportRequest, ImportSelection, ImportSelectionFile};
use crate::shell::status;

/// One row of the Import dialog: a detected data set plus the user's choices.
#[derive(Debug, Clone)]
pub struct ImportRow {
    pub info: DiscoveryRow,
    pub include: bool,
    pub chosen: usize,
    pub replace_existing: bool,
    pub exists_in_project: bool,
}

impl ImportRow {
    /// Whether this row will be imported with the current choices.
    pub fn selected(&self) -> bool {
        self.info.selectable() && self.include && (!self.exists_in_project || self.replace_existing)
    }

    pub fn chosen_candidate(&self) -> Option<&SourceCandidate> {
        self.info
            .candidates
            .get(self.chosen)
            .or_else(|| self.info.candidates.first())
    }
}

pub struct ImportDialog {
    pub form: FormId,
    pub list: Handle<ListView<Msg>>,
    pub empty_drop: Handle<Canvas<Msg>>,
    #[allow(dead_code)] // kept for tests and focus
    pub add_files: Handle<Button<Msg>>,
    #[allow(dead_code)] // kept for tests and focus
    pub add_folder: Handle<Button<Msg>>,
    pub detail: Handle<Label>,
    #[allow(dead_code)] // kept for tests and layout reference
    pub source_label: Handle<Label>,
    pub source_combo: Handle<ComboBox<Msg>>,
    pub existing_label: Handle<Label>,
    pub existing_note: Handle<Label>,
    pub keep_radio: Handle<RadioButton<Msg>>,
    pub replace_radio: Handle<RadioButton<Msg>>,
    pub target_label: Handle<Label>,
    pub target_edit: Handle<Edit<Msg>>,
    pub target_browse: Handle<Button<Msg>>,
    pub name_label: Handle<Label>,
    pub name_edit: Handle<Edit<Msg>>,
    pub version_label: Handle<Label>,
    pub preset_combo: Handle<ComboBox<Msg>>,
    pub version_detected: Handle<Label>,
    pub version_note: Handle<Label>,
    pub progress: Handle<ProgressBar>,
    pub status_label: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub cancel: Handle<Button<Msg>>,
    pub project_open: bool,
    pub rows: Vec<ImportRow>,
    pub selected_row: Option<usize>,
    pub detected_files: Vec<DetectedFile>,
    pub not_imported: Vec<String>,
    pub added_paths: BTreeSet<String>,
    pub preset_detection: PresetDetection,
    pub preset_choice: Option<String>,
    pub preset_manual: bool,
    pub target: String,
    pub name: String,
    pub job_token: Option<u64>,
    pub running: bool,
    pub scan_task: Option<bevel::Task>,
    pub scan_cancel: Option<Arc<AtomicBool>>,
    pub scan_token: Option<u64>,
    pub scan_folder: String,
    pub scan_files: usize,
    pub last_error: String,
    pub add_error: Option<String>,
    pub touched: bool,
}

impl ImportDialog {
    pub fn clear_errors(&mut self) {
        self.last_error.clear();
        self.add_error = None;
    }

    /// Whether a background folder scan is still running for this dialog.
    pub fn scanning(&self) -> bool {
        self.scan_token.is_some()
    }

    /// Stops the background scan and discards anything it has not committed.
    pub fn cancel_scan(&mut self) {
        if let Some(cancel) = self.scan_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(task) = self.scan_task.take() {
            task.abort();
        }
        self.scan_token = None;
        self.scan_folder.clear();
        self.scan_files = 0;
    }
}

impl Drop for ImportDialog {
    fn drop(&mut self) {
        self.cancel_scan();
    }
}

const SOURCE_COL_W: i32 = 200;
const SOURCE_FILE_COL_W: i32 = 350;
const FORMAT_COL_W: i32 = 165;
const STATUS_COL_W: i32 = 155;

pub fn show_import_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    initial_target: &str,
    initial_name: &str,
    project_open: bool,
) -> ImportDialog {
    let width = 920;
    let left = 14;
    let field_x = 128;
    let list_y = 78;
    let list_height = if project_open { 290 } else { 236 };
    let list_w = width - left * 2;
    let mut y = list_y + list_height + 8;
    let detail_y = y;
    let detail_h = 44;
    y += detail_h + 4;
    let source_y = y;
    y += 28;
    let existing_y = if project_open {
        let value = y;
        y += 26;
        Some(value)
    } else {
        None
    };
    let mut folder_y = None;
    let mut name_y = None;
    let mut version_y = None;
    if !project_open {
        folder_y = Some(y);
        y += 30;
        name_y = Some(y);
        y += 30;
        version_y = Some(y);
        y += 30;
    }
    let progress_y = y + 2;
    y += 26;
    let status_y = y;
    y += 44;
    let buttons_y = y + 8;
    let height = buttons_y + 23 + 12;

    let scheme = ui.scheme().clone();
    let colors = AppColors::from_scheme(&scheme);
    let mut form = ui
        .form()
        .caption("Import Project Data")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::ImportResult(result)));
    form.add(
        Label::new(
            "Add files or folders to import. EO Studio detects what each file holds and lets \
             you choose which source to use.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(left, 12, width - left * 2, 30),
    );
    let add_files = form.add(
        Button::new("&Add Files\u{2026}")
            .bounds(left, 48, 112, 23)
            .on_click(Msg::Work(WorkMsg::ImportAddFiles)),
    );
    let add_folder = form.add(
        Button::new("Add F&older\u{2026}")
            .bounds(left + 118, 48, 112, 23)
            .on_click(Msg::Work(WorkMsg::ImportAddFolder)),
    );
    form.add(
        Label::new("You can also drop files or folders onto this dialog.")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(left + 242, 53, width - left - 242 - 14, 16),
    );

    let empty_drop = form.add(
        Canvas::new()
            .with_accessible_name("Drop files or folders here")
            .bounds(left, list_y, list_w, list_height)
            .on_files_dropped(|files| Some(Msg::Work(WorkMsg::ImportFilesDropped(files.to_vec())))),
    );
    {
        let h = list_height;
        let w = list_w;
        form.ui()[empty_drop].draw(move |d| {
            d.fill_rect(Rect::new(0, 0, w, h), scheme.window);
            d.frame_rect(Rect::new(0, 0, w, h), scheme.button_shadow);
            let ink = scheme.window_text;
            let gray = colors.code_comment;
            d.text(
                Point::new(24, h / 2 - 26),
                "Drop files or folders here",
                ink,
            );
            d.text(
                Point::new(24, h / 2 - 6),
                "or use Add Files\u{2026} and Add Folder\u{2026} to choose what to import.",
                gray,
            );
            d.text(
                Point::new(24, h / 2 + 14),
                "Folders are scanned recursively; every file is detected automatically.",
                gray,
            );
        });
    }

    let list = form.add(
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .with_accessible_name("Detected data sets")
            .row_select(true)
            .column(Column::new("Data Set").with_width(SOURCE_COL_W))
            .column(Column::new("Source File").with_width(SOURCE_FILE_COL_W))
            .column(Column::new("Format").with_width(FORMAT_COL_W))
            .column(Column::new("Status").with_width(STATUS_COL_W))
            .bounds(left, list_y, list_w, list_height)
            .on_change(|row| Msg::Work(WorkMsg::ImportSelect(row)))
            .on_toggle(|row, checked| Msg::Work(WorkMsg::ImportToggleInclude(row, checked)))
            .on_files_dropped(|_, files| {
                Some(Msg::Work(WorkMsg::ImportFilesDropped(files.to_vec())))
            }),
    );

    let detail = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(left, detail_y, width - left * 2, detail_h),
    );
    let source_label = form.add(Label::new("Source &File:").bounds(left, source_y + 4, 112, 14));
    let source_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Source file")
            .style(ComboStyle::DropDownList)
            .drop_down_count(12)
            .with_selected(0)
            .bounds(field_x, source_y, width - field_x - 14, 21)
            .on_change(|row| Msg::Work(WorkMsg::ImportSourceChoice(row.unwrap_or(0)))),
    );

    let existing_label = form.add(Label::new("Existing &Data:").visible(project_open).bounds(
        left,
        existing_y.unwrap_or(0) + 1,
        112,
        14,
    ));
    let existing_note = form.add(
        Label::new("")
            .show_accel_char(false)
            .visible(project_open)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(field_x, existing_y.unwrap_or(0), width - field_x - 14, 16),
    );
    let keep_radio = form.add(
        RadioButton::new("&Keep Project Version")
            .checked(true)
            .visible(false)
            .bounds(field_x, existing_y.unwrap_or(0) - 1, 170, 18)
            .on_select(Msg::Work(WorkMsg::ImportExisting(false))),
    );
    let replace_radio = form.add(
        RadioButton::new("&Replace with File")
            .visible(false)
            .bounds(field_x + 176, existing_y.unwrap_or(0) - 1, 520, 18)
            .on_select(Msg::Work(WorkMsg::ImportExisting(true))),
    );

    let target_label = form.add(
        Label::new("Project &Folder:")
            .visible(!project_open)
            .bounds(left, folder_y.unwrap_or(0) + 4, 112, 14),
    );
    let target_edit = form.add(
        Edit::new(if project_open { "" } else { initial_target })
            .with_accessible_name("Project folder")
            .visible(!project_open)
            .bounds(
                field_x,
                folder_y.unwrap_or(0),
                width - field_x - 14 - 96 - 8,
                21,
            )
            .on_change(|text| Msg::Work(WorkMsg::ImportProjectFolder(text))),
    );
    let target_browse = form.add(
        Button::new("B&rowse\u{2026}")
            .visible(!project_open)
            .bounds(width - left - 92, folder_y.unwrap_or(0) - 1, 92, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(
                FolderTarget::ImportProjectFolder,
            ))),
    );
    let name_label = form.add(Label::new("&Name:").visible(!project_open).bounds(
        left,
        name_y.unwrap_or(0) + 4,
        112,
        14,
    ));
    let name_edit = form.add(
        Edit::new(if project_open { "" } else { initial_name })
            .with_accessible_name("Project name")
            .visible(!project_open)
            .bounds(field_x, name_y.unwrap_or(0), width - field_x - 14, 21)
            .on_change(|text| Msg::Work(WorkMsg::ImportProjectName(text))),
    );
    let version_label = form.add(Label::new("Game &Version:").visible(!project_open).bounds(
        left,
        version_y.unwrap_or(0) + 4,
        112,
        14,
    ));
    let preset_combo = form.add(
        ComboBox::new()
            .with_accessible_name("Game version")
            .visible(false)
            .style(ComboStyle::DropDownList)
            .items(presets::preset_names().iter().copied())
            .with_selected(0)
            .bounds(field_x, version_y.unwrap_or(0), 190, 21)
            .on_change(|row| Msg::Work(WorkMsg::ImportPreset(row.unwrap_or(0)))),
    );
    let version_detected = form.add(
        Label::new("0.3.x (default)")
            .show_accel_char(false)
            .visible(!project_open)
            .bounds(field_x, version_y.unwrap_or(0) + 4, 190, 14),
    );
    let version_note = form.add(
        Label::new("")
            .show_accel_char(false)
            .visible(!project_open)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(
                field_x + 200,
                version_y.unwrap_or(0) + 4,
                width - field_x - 200 - 14,
                16,
            ),
    );

    form.add(
        Label::new("Progress:")
            .show_accel_char(false)
            .bounds(left, progress_y + 2, 112, 14),
    );
    let progress = form.add(
        ProgressBar::horizontal()
            .with_range(0, 100)
            .with_position(0)
            .bounds(field_x, progress_y, width - field_x - 14, 16),
    );
    let status_label = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(left, status_y, width - left * 2, 44),
    );
    let ok = form.add(
        Button::new("&Import")
            .default(true)
            .bounds(width - left - 82 - 8 - 78, buttons_y, 82, 23)
            .on_click(Msg::Work(WorkMsg::ImportStart)),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - left - 78, buttons_y, 78, 23),
    );
    form.ui()[target_edit].set_selection(0, 0);
    form.ui()[name_edit].set_selection(0, 0);
    form.ui().focus(add_files);
    let mut dialog = ImportDialog {
        form: form.id(),
        list,
        empty_drop,
        add_files,
        add_folder,
        detail,
        source_label,
        source_combo,
        existing_label,
        existing_note,
        keep_radio,
        replace_radio,
        target_label,
        target_edit,
        target_browse,
        name_label,
        name_edit,
        version_label,
        preset_combo,
        version_detected,
        version_note,
        progress,
        status_label,
        ok,
        cancel,
        project_open,
        rows: Vec::new(),
        selected_row: None,
        detected_files: Vec::new(),
        not_imported: Vec::new(),
        added_paths: BTreeSet::new(),
        preset_detection: PresetDetection {
            detected: Some(presets::DEFAULT_PRESET.to_owned()),
            choices: presets::preset_names()
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            notes: vec![format!(
                "No schema-specific files were added; using {}.",
                presets::DEFAULT_PRESET
            )],
        },
        preset_choice: Some(presets::DEFAULT_PRESET.to_owned()),
        preset_manual: false,
        target: initial_target.trim().to_owned(),
        name: initial_name.trim().to_owned(),
        job_token: None,
        running: false,
        scan_task: None,
        scan_cancel: None,
        scan_token: None,
        scan_folder: String::new(),
        scan_files: 0,
        last_error: String::new(),
        add_error: None,
        touched: false,
    };
    update_dialog(ui, &mut dialog);
    dialog
}

/// One completed background scan, ready to merge into the dialog.
#[derive(Debug, Clone)]
pub(crate) struct ImportScanDone {
    pub paths: Vec<String>,
    pub detected: Vec<DetectedFile>,
    pub not_imported: Vec<String>,
    pub errors: Vec<String>,
}

#[cfg(test)]
thread_local! {
    static TEST_IMPORT_SCAN_FS: std::cell::RefCell<Option<Arc<dyn Fs>>> =
        const { std::cell::RefCell::new(None) };
    static TEST_IMPORT_SCAN_LIMIT: std::cell::Cell<Option<usize>> =
        const { std::cell::Cell::new(None) };
}

/// Test hook: use `fs` and an optional small entry limit for the next import
/// dialog scans on this test thread.
#[cfg(test)]
pub(crate) struct ImportScanTestGuard;

#[cfg(test)]
impl Drop for ImportScanTestGuard {
    fn drop(&mut self) {
        TEST_IMPORT_SCAN_FS.with(|slot| {
            *slot.borrow_mut() = None;
        });
        TEST_IMPORT_SCAN_LIMIT.with(|slot| slot.set(None));
    }
}

#[cfg(test)]
pub(crate) fn set_import_scan_test(
    fs: Option<Arc<dyn Fs>>,
    max_entries: Option<usize>,
) -> ImportScanTestGuard {
    TEST_IMPORT_SCAN_FS.with(|slot| {
        *slot.borrow_mut() = fs;
    });
    TEST_IMPORT_SCAN_LIMIT.with(|slot| slot.set(max_entries));
    ImportScanTestGuard
}

fn import_scan_fs() -> Arc<dyn Fs> {
    #[cfg(test)]
    if let Some(fs) = TEST_IMPORT_SCAN_FS.with(|slot| slot.borrow().clone()) {
        return fs;
    }
    Arc::new(NativeFs)
}

fn import_scan_limit() -> usize {
    #[cfg(test)]
    if let Some(limit) = TEST_IMPORT_SCAN_LIMIT.with(|slot| slot.get()) {
        return limit;
    }
    scan::MAX_IMPORT_ENTRIES
}

/// The path shown in the dialog for a scanned file: a single added file keeps
/// its name; files inside an added folder are prefixed with the folder name.
fn displayed_scanned_relative(file: &scan::ScannedFile) -> String {
    if !file.in_folder {
        return file.relative.clone();
    }
    let folder = Path::new(&file.origin)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty());
    match (folder, file.relative.is_empty()) {
        (Some(folder), false) => format!("{folder}/{}", file.relative),
        (Some(folder), true) => folder,
        (None, _) => file.relative.clone(),
    }
}

pub(crate) fn import_scan_status_text(folder: &str, files: usize) -> String {
    scan::scan_status_text(folder, files)
}

fn candidate_identity(
    candidate: &SourceCandidate,
) -> (String, eostudio_formats::import_flow::DetectedFormat) {
    (candidate.origin.clone(), candidate.format)
}

fn rebuild_rows(dialog: &mut ImportDialog, project: Option<&Project>) {
    let old_rows = dialog.rows.clone();
    let old_selected_id = dialog
        .selected_row
        .and_then(|index| old_rows.get(index))
        .map(|row| row.info.id.clone());
    let detected = dialog.detected_files.clone();
    let mut discovery = discover_with(&detected, project);
    add_builtin_arenas_row(&mut discovery, &detected);
    add_not_imported_row(&mut discovery, &dialog.not_imported);
    let mut rows = Vec::with_capacity(discovery.rows.len());
    for info in discovery.rows {
        let exists = project
            .map(|project| dataset_exists_in_project(project, &info.id))
            .unwrap_or(false);
        let mut row = if let Some(old) = old_rows.iter().find(|old| old.info.id == info.id) {
            let chosen = old
                .chosen_candidate()
                .and_then(|old_chosen| {
                    let identity = candidate_identity(old_chosen);
                    info.candidates
                        .iter()
                        .position(|candidate| candidate_identity(candidate) == identity)
                })
                .unwrap_or(info.default_candidate);
            ImportRow {
                include: if info.selectable() {
                    old.include
                } else {
                    false
                },
                chosen: chosen.min(info.candidates.len().saturating_sub(1)),
                replace_existing: exists && old.replace_existing,
                exists_in_project: exists,
                info,
            }
        } else {
            ImportRow {
                include: info.selectable() && !matches!(info.id, DataSetId::BuiltinArenas),
                chosen: info.default_candidate,
                replace_existing: false,
                exists_in_project: exists,
                info,
            }
        };
        if !row.info.selectable() {
            row.include = false;
            row.replace_existing = false;
        }
        rows.push(row);
    }
    dialog.selected_row = old_selected_id
        .and_then(|id| rows.iter().position(|row| row.info.id == id))
        .or_else(|| (!rows.is_empty()).then_some(0));

    let preset = discovery.preset;
    let choices = preset.choices.clone();
    let detected = preset.detected.clone();
    dialog.preset_detection = preset;
    if let Some(detected) = detected {
        dialog.preset_choice = Some(detected);
        dialog.preset_manual = false;
    } else {
        let valid = dialog
            .preset_choice
            .as_ref()
            .is_some_and(|choice| choices.contains(choice));
        if !valid || !dialog.preset_manual {
            dialog.preset_choice = Some(dialog.preset_detection.default_choice());
        }
    }
    dialog.rows = rows;
}

fn refresh_list(ui: &mut Ui<Msg>, dialog: &ImportDialog) {
    let items: Vec<ListItem> = dialog
        .rows
        .iter()
        .map(|row| {
            let chosen = row.chosen.min(row.info.candidates.len().saturating_sub(1));
            let source = row
                .info
                .source_label(chosen)
                .or_else(|| row.info.source_relative.clone())
                .or_else(|| row.info.source_path.clone())
                .unwrap_or_default();
            let format = row.info.format_label(chosen);
            let copies = row.info.candidates.len();
            let identical = row.info.identical && copies > 1;
            let status = if row.info.skipped_reason.is_some() {
                "Skipped".to_owned()
            } else if identical {
                if row.exists_in_project {
                    format!("In project ({copies} identical copies)")
                } else {
                    format!("Ready ({copies} identical copies)")
                }
            } else if row.info.is_conflict() {
                if row.exists_in_project {
                    "Conflict, in project".to_owned()
                } else {
                    "Conflict".to_owned()
                }
            } else if row.exists_in_project {
                "In project".to_owned()
            } else {
                "Ready".to_owned()
            };
            let mut hint = row.info.tooltip(chosen);
            if row.exists_in_project {
                hint.push_str("\nAlready in the open project.");
            }
            ListItem::new(row.info.label.clone())
                .checked(row.info.selectable() && row.include)
                .bold(row.info.is_conflict() && row.info.selectable())
                .subitem(source)
                .subitem(format)
                .subitem(status)
                .hint(hint)
        })
        .collect();
    let selected = dialog.selected_row;
    ui[dialog.list].set_items(items);
    ui[dialog.list].set_selected(selected);
}

fn selected_row(dialog: &ImportDialog) -> Option<&ImportRow> {
    dialog.selected_row.and_then(|row| dialog.rows.get(row))
}

fn validation_message(dialog: &ImportDialog) -> Result<(), String> {
    if !dialog.project_open {
        let folder = dialog.target.trim();
        if folder.is_empty() {
            return Err("Choose a folder for the new project.".to_owned());
        }
        if dialog.name.trim().is_empty() {
            return Err("Enter a name for the project.".to_owned());
        }
        let path = Path::new(folder);
        if path.exists() {
            if !path.is_dir() {
                return Err("The project folder path is not a folder.".to_owned());
            }
            let mut entries = std::fs::read_dir(path)
                .map_err(|error| format!("Could not read the project folder: {error}"))?;
            if entries.next().is_some() {
                return Err(
                    "The project folder is not empty. Choose a new or empty folder.".to_owned(),
                );
            }
        }
        let preset = dialog
            .preset_choice
            .clone()
            .unwrap_or_else(|| dialog.preset_detection.default_choice());
        if !presets::preset_names().contains(&preset.as_str()) {
            return Err("Choose a game version.".to_owned());
        }
    }
    if dialog.rows.is_empty() {
        return Err("Add files or folders to import.".to_owned());
    }
    if dialog.rows.iter().any(ImportRow::selected) {
        return Ok(());
    }
    if dialog.project_open
        && dialog
            .rows
            .iter()
            .any(|row| row.info.selectable() && row.include && row.exists_in_project)
    {
        return Err(
            "Nothing to import: choose Replace for an existing data set or include another one."
                .to_owned(),
        );
    }
    Err("Choose at least one data set to import.".to_owned())
}

/// Puts the keyboard focus on Import when the added files and choices enable it, so Enter
/// confirms instead of opening the picker again.
pub(crate) fn focus_continue_if_enabled(ui: &mut Ui<Msg>, dialog: &ImportDialog) {
    if ui[dialog.ok].is_enabled() {
        ui.focus(dialog.ok);
    }
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &mut ImportDialog) {
    let empty = dialog.rows.is_empty();
    ui[dialog.empty_drop].set_visible(empty);
    ui[dialog.list].set_visible(!empty);
    refresh_list(ui, dialog);

    let new_project = !dialog.project_open;
    ui[dialog.target_label].set_visible(new_project);
    ui[dialog.target_edit].set_visible(new_project);
    ui[dialog.target_browse].set_visible(new_project);
    ui[dialog.name_label].set_visible(new_project);
    ui[dialog.name_edit].set_visible(new_project);
    ui[dialog.version_label].set_visible(new_project);
    ui[dialog.preset_combo].set_visible(new_project && dialog.preset_detection.is_ambiguous());
    ui[dialog.version_detected].set_visible(new_project && !dialog.preset_detection.is_ambiguous());
    ui[dialog.version_note].set_visible(new_project);

    let target_text = dialog.target.trim().to_owned();
    ui[dialog.target_edit].set_hint(if target_text.is_empty() {
        "New project folder".to_owned()
    } else {
        target_text.clone()
    });
    if !ui.has_focus(dialog.target_edit) {
        ui[dialog.target_edit].set_selection(0, 0);
    }
    if !ui.has_focus(dialog.name_edit) {
        ui[dialog.name_edit].set_selection(0, 0);
    }

    if new_project {
        if dialog.preset_detection.is_ambiguous() {
            let choices: Vec<String> = dialog.preset_detection.choices.clone();
            ui[dialog.preset_combo].set_items(choices.clone());
            let selected = dialog
                .preset_choice
                .as_ref()
                .and_then(|choice| choices.iter().position(|item| item == choice))
                .unwrap_or(0);
            ui[dialog.preset_combo].set_selected(Some(selected));
            ui[dialog.preset_combo]
                .set_hint("Choose the game version for the new project's schemas.");
        } else if let Some(detected) = &dialog.preset_detection.detected {
            let defaulted = dialog
                .preset_detection
                .notes
                .first()
                .is_some_and(|note| note.starts_with("No schema-specific files"));
            let label = if defaulted {
                format!("{detected} (default)")
            } else {
                format!("{detected} (detected)")
            };
            ui[dialog.version_detected].set_caption(label);
            ui[dialog.version_detected].set_hint("Detected automatically from the added files.");
        }
        let note = dialog
            .preset_detection
            .notes
            .first()
            .cloned()
            .unwrap_or_default();
        ui[dialog.version_note].set_caption(note);
    }

    let row = selected_row(dialog).cloned();
    let has_candidates = row
        .as_ref()
        .is_some_and(|row| !row.info.candidates.is_empty());
    ui[dialog.source_label].set_visible(has_candidates);
    ui[dialog.source_combo].set_visible(has_candidates);
    if let Some(row) = &row {
        let chosen = row.chosen.min(row.info.candidates.len().saturating_sub(1));
        if row.info.candidates.is_empty() {
            ui[dialog.source_combo].set_items(Vec::<String>::new());
            ui[dialog.source_combo].set_selected(None);
            ui[dialog.source_combo].set_enabled(false);
            ui[dialog.source_combo].set_hint("");
        } else {
            let labels: Vec<String> = row
                .info
                .candidates
                .iter()
                .map(|candidate| {
                    format!(
                        "{} ({})",
                        candidate.display_source(),
                        candidate.format.label()
                    )
                })
                .collect();
            ui[dialog.source_combo].set_items(labels);
            ui[dialog.source_combo].set_selected(Some(chosen));
            ui[dialog.source_combo].set_enabled(row.info.candidates.len() > 1);
            let hint = row
                .info
                .candidates
                .get(chosen)
                .map(|candidate| {
                    let mut text = format!(
                        "{} ({})",
                        candidate.display_source(),
                        candidate.format.label()
                    );
                    for file in &candidate.files {
                        text.push('\n');
                        text.push_str(&file.source_path);
                    }
                    text
                })
                .unwrap_or_default();
            ui[dialog.source_combo].set_hint(hint);
        }
    } else {
        ui[dialog.source_combo].set_items(Vec::<String>::new());
        ui[dialog.source_combo].set_selected(None);
        ui[dialog.source_combo].set_enabled(false);
        ui[dialog.source_combo].set_hint("");
    }

    let detail_text = match &row {
        None => String::new(),
        Some(row) if row.info.skipped_reason.is_some() => row
            .info
            .skipped_reason
            .clone()
            .unwrap_or_else(|| "This file is skipped.".to_owned()),
        Some(row) => {
            let chosen = row.chosen.min(row.info.candidates.len().saturating_sub(1));
            let copies = row.info.candidates.len();
            let mut text = if row.info.identical && copies > 1 {
                format!(
                    "{}: the {copies} sources are byte-identical, so the choice makes no \
                     difference.",
                    row.info.label
                )
            } else if row.info.is_conflict() {
                format!(
                    "{}: {} sources provide this data. Choose the source to use.",
                    row.info.label, copies
                )
            } else if row.exists_in_project {
                format!(
                    "{} already exists in the project. Keep the project version or replace it.",
                    row.info.label
                )
            } else {
                format!("Ready to import {}.", row.info.label)
            };
            if row.exists_in_project && (row.info.is_conflict() || row.info.identical) {
                text.push_str(" The project already has this data too.");
            }
            let _ = chosen;
            text
        }
    };
    ui[dialog.detail].set_caption(detail_text);

    if dialog.project_open {
        let selectable = row.as_ref().is_some_and(|row| row.info.selectable());
        let existing = selectable && row.as_ref().is_some_and(|row| row.exists_in_project);
        ui[dialog.existing_label].set_visible(selectable);
        ui[dialog.existing_note].set_visible(selectable && !existing);
        ui[dialog.keep_radio].set_visible(existing);
        ui[dialog.replace_radio].set_visible(existing);
        if let Some(row) = &row {
            if existing {
                ui[dialog.keep_radio].set_checked(!row.replace_existing);
                ui[dialog.replace_radio].set_checked(row.replace_existing);
                let short = row
                    .chosen_candidate()
                    .map(SourceCandidate::short_label)
                    .unwrap_or_else(|| "File".to_owned());
                ui[dialog.replace_radio].set_caption(format!("&Replace with {short}"));
                let hint = row
                    .chosen_candidate()
                    .map(SourceCandidate::display_source)
                    .unwrap_or_default();
                ui[dialog.replace_radio].set_hint(hint);
            } else if selectable {
                ui[dialog.existing_note].set_caption("This data is not in the project yet.");
            }
        }
    } else {
        ui[dialog.existing_label].set_visible(false);
        ui[dialog.existing_note].set_visible(false);
        ui[dialog.keep_radio].set_visible(false);
        ui[dialog.replace_radio].set_visible(false);
    }

    ui[dialog.cancel].set_enabled(!dialog.running);
    if dialog.running {
        ui[dialog.ok].set_enabled(false);
        return;
    }
    if dialog.scanning() {
        ui[dialog.ok].set_enabled(false);
        ui[dialog.status_label].set_caption(import_scan_status_text(
            &dialog.scan_folder,
            dialog.scan_files,
        ));
        return;
    }
    let validation = validation_message(dialog);
    ui[dialog.ok].set_enabled(validation.is_ok());
    let caption = if !dialog.last_error.is_empty() {
        format!("Import failed: {}", dialog.last_error)
    } else if let Some(error) = &dialog.add_error {
        error.clone()
    } else if !dialog.touched && dialog.rows.is_empty() {
        "Add files or folders to import.".to_owned()
    } else if let Err(error) = &validation {
        error.clone()
    } else {
        let selected = dialog.rows.iter().filter(|row| row.selected()).count();
        let conflicts = dialog
            .rows
            .iter()
            .filter(|row| row.info.is_conflict() && row.info.selectable())
            .count();
        let skipped = dialog
            .rows
            .iter()
            .filter(|row| row.info.skipped_reason.is_some())
            .count();
        let plural = |count: usize| if count == 1 { "" } else { "s" };
        let mut parts = vec![format!(
            "{selected} data set{} ready to import",
            plural(selected)
        )];
        if conflicts > 0 {
            parts.push(format!("{conflicts} conflict{}", plural(conflicts)));
        }
        if skipped > 0 {
            parts.push(format!("{skipped} file{} skipped", plural(skipped)));
        }
        format!("{}.", parts.join("; "))
    };
    ui[dialog.status_label].set_caption(caption);
}

fn selected_selections(dialog: &ImportDialog) -> Vec<ImportSelection> {
    let mut selections = Vec::new();
    for row in &dialog.rows {
        if !row.selected() {
            continue;
        }
        let Some(candidate) = row.chosen_candidate() else {
            continue;
        };
        let files: Vec<ImportSelectionFile> = candidate
            .files
            .iter()
            .map(|file| ImportSelectionFile {
                source_path: file.source_path.clone(),
                import_path: file.import_path.clone(),
            })
            .collect();
        selections.push(ImportSelection {
            id: row.info.id.clone(),
            label: row.info.label.clone(),
            format: candidate.format,
            replace_existing: row.exists_in_project && row.replace_existing,
            files,
        });
    }
    selections
}

fn show_import_files_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    initial_dir: Option<&str>,
) -> FileDialog<Msg> {
    let mut options = FileDialogOptions::new()
        .caption("Add Files")
        .view(FileView::Details)
        .filters(vec![FileFilter::new("All files (*.*)", ["*.*"])]);
    if let Some(dir) = initial_dir {
        options = options.initial_dir(dir);
    }
    FileDialog::open(
        ui,
        owner,
        options,
        Box::new(bevel::StdFileSystem::new()),
        |action| Msg::Work(WorkMsg::ImportFileDialogAction(action)),
        |result| Msg::Work(WorkMsg::ImportFileDialogResult(result)),
    )
}

impl App {
    pub(crate) fn add_import_paths(&mut self, ui: &mut Ui<Msg>, paths: &[PathBuf]) {
        if self.import_dialog.is_none() {
            return;
        }
        if let Some(dialog) = self.import_dialog.as_mut() {
            dialog.cancel_scan();
            dialog.clear_errors();
        }
        if paths.is_empty() {
            if let Some(dialog) = self.import_dialog.as_mut() {
                update_dialog(ui, dialog);
            }
            return;
        }
        let token = self.import_scan_next_token;
        self.import_scan_next_token = self.import_scan_next_token.wrapping_add(1);
        let path_strings: Vec<String> = paths
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        let folder = path_strings
            .first()
            .and_then(|path| Path::new(path).file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "folder".to_owned());
        let project = self.open.as_ref().map(|open| open.project.clone());
        let fs = import_scan_fs();
        let max_entries = import_scan_limit();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_for_task = cancel.clone();
        let sender = ui.sender();
        if let Some(dialog) = self.import_dialog.as_mut() {
            dialog.scan_token = Some(token);
            dialog.scan_cancel = Some(cancel);
            dialog.scan_folder = folder;
            dialog.scan_files = 0;
            update_dialog(ui, dialog);
        }
        let task = ui.spawn(async move {
            let options = scan::ImportScanOptions {
                max_entries,
                client_skipped: true,
                report_outside_links: true,
                ..scan::ImportScanOptions::default()
            };
            let mut progress = |folder: &str, files: usize| {
                sender.send(Msg::Work(WorkMsg::ImportScanProgress {
                    token,
                    folder: folder.to_owned(),
                    files,
                }));
            };
            let recognizer = scan::Recognizer::new(project.as_deref());
            let outcome = scan::scan_import_paths(
                fs.as_ref(),
                &path_strings,
                &options,
                &cancel_for_task,
                |relative| recognizer.recognizes(relative),
                &mut progress,
            );
            if cancel_for_task.load(Ordering::Relaxed) {
                return Msg::Work(WorkMsg::ImportScanFinished {
                    token,
                    result: Err(String::new()),
                });
            }
            let result = if outcome.stop == Some(scan::ImportScanStop::TooManyFiles) {
                Err(scan::TOO_MANY_FILES_MESSAGE.to_owned())
            } else if outcome.stop == Some(scan::ImportScanStop::Cancelled) {
                Err(String::new())
            } else {
                let detector =
                    Detector::with_map(project.as_deref(), recognizer.file_map().clone());
                let mut detected = Vec::new();
                for input in outcome.files {
                    let relative = displayed_scanned_relative(&input.file);
                    let file = InputFile {
                        path: input.file.path,
                        relative,
                        origin: input.file.origin,
                        bytes: input.bytes,
                        modified: input.file.modified_ms,
                    };
                    detected.push(detector.detect(&file));
                }
                let not_imported = outcome
                    .not_imported
                    .iter()
                    .map(displayed_scanned_relative)
                    .collect();
                Ok(ImportScanDone {
                    paths: path_strings,
                    detected,
                    not_imported,
                    errors: outcome.errors,
                })
            };
            Msg::Work(WorkMsg::ImportScanFinished { token, result })
        });
        if let Some(dialog) = self.import_dialog.as_mut() {
            dialog.scan_task = Some(task);
        }
    }

    pub(crate) fn handle_import_scan_progress(
        &mut self,
        ui: &mut Ui<Msg>,
        token: u64,
        folder: String,
        files: usize,
    ) {
        let Some(dialog) = self.import_dialog.as_mut() else {
            return;
        };
        if dialog.scan_token != Some(token) {
            return;
        }
        dialog.scan_folder = folder;
        dialog.scan_files = files;
        update_dialog(ui, dialog);
    }

    pub(crate) fn finish_import_scan(
        &mut self,
        ui: &mut Ui<Msg>,
        token: u64,
        result: Result<ImportScanDone, String>,
    ) {
        let project = self.open.as_ref().map(|open| open.project.clone());
        let Some(mut dialog) = self.import_dialog.take() else {
            return;
        };
        if dialog.scan_token != Some(token) {
            self.import_dialog = Some(dialog);
            return;
        }
        dialog.scan_task = None;
        dialog.scan_cancel = None;
        dialog.scan_token = None;
        dialog.scan_folder.clear();
        dialog.scan_files = 0;
        let scanned = result.is_ok();
        match result {
            Ok(done) => {
                for path in done.paths {
                    dialog.added_paths.insert(path);
                }
                let existing: BTreeSet<String> = dialog
                    .detected_files
                    .iter()
                    .map(|file| file.source_path.clone())
                    .collect();
                let mut added = 0usize;
                for file in done.detected {
                    if existing.contains(&file.source_path) {
                        continue;
                    }
                    dialog.detected_files.push(file);
                    added += 1;
                }
                let before_not_imported = dialog.not_imported.len();
                dialog.not_imported.extend(done.not_imported);
                dialog.not_imported.sort();
                dialog.not_imported.dedup();
                let added_not_imported = dialog
                    .not_imported
                    .len()
                    .saturating_sub(before_not_imported);
                if !done.errors.is_empty() {
                    dialog.add_error = Some(done.errors.join(" "));
                } else if added == 0 && added_not_imported == 0 && !dialog.added_paths.is_empty() {
                    dialog.add_error = Some("No new files were found to import.".to_owned());
                } else {
                    dialog.add_error = None;
                }
                dialog.last_error.clear();
                dialog.touched = true;
                rebuild_rows(&mut dialog, project.as_deref());
            }
            Err(error) => {
                if !error.is_empty() {
                    dialog.add_error = Some(error);
                }
                dialog.touched = true;
            }
        }
        update_dialog(ui, &mut dialog);
        if scanned {
            focus_continue_if_enabled(ui, &dialog);
        }
        self.import_dialog = Some(dialog);
    }

    fn open_import_files_picker(&mut self, ui: &mut Ui<Msg>) {
        if self.import_file_dialog.is_some() {
            return;
        }
        let Some(dialog) = self.import_dialog.as_ref() else {
            return;
        };
        let owner = dialog.form;
        let initial_dir = if !self.settings.default_import_folder.trim().is_empty() {
            Some(self.settings.default_import_folder.clone())
        } else {
            self.open
                .as_ref()
                .and_then(|open| open.path.parent())
                .map(|path| path.to_string_lossy().into_owned())
        };
        let file_dialog = show_import_files_dialog(ui, owner, initial_dir.as_deref());
        if file_dialog.is_native() {
            status::set_message(ui, self.status, crate::dialogs::WAITING_FOR_PICKER);
        }
        self.import_file_dialog = Some(file_dialog);
    }

    fn start_import_from_dialog(&mut self, ui: &mut Ui<Msg>) {
        let Some(dialog) = self.import_dialog.as_mut() else {
            return;
        };
        if dialog.running {
            return;
        }
        if let Err(error) = validation_message(dialog) {
            dialog.last_error = error;
            update_dialog(ui, dialog);
            return;
        }
        let project_open = dialog.project_open;
        let selections = selected_selections(dialog);
        if selections.is_empty() {
            dialog.last_error = "No data sets were selected for import.".to_owned();
            update_dialog(ui, dialog);
            return;
        }
        let target_text = dialog.target.trim().to_owned();
        let project_name = dialog.name.trim().to_owned();
        let preset = if project_open {
            self.open
                .as_ref()
                .map(|open| open.project.manifest.preset.clone())
                .unwrap_or_else(|| dialog.preset_detection.default_choice())
        } else {
            dialog
                .preset_choice
                .clone()
                .unwrap_or_else(|| dialog.preset_detection.default_choice())
        };
        let skipped_files: Vec<ImportSkippedItem> = dialog
            .rows
            .iter()
            .filter(|row| row.info.id != DataSetId::NotImported)
            .filter_map(|row| {
                let reason = row.info.skipped_reason.as_ref()?;
                let name = row
                    .info
                    .source_relative
                    .as_deref()
                    .map(|relative| relative.rsplit(['/', '\\']).next().unwrap_or(relative))
                    .filter(|name| !name.is_empty())
                    .unwrap_or(row.info.label.as_str())
                    .to_owned();
                let reason = match &row.info.source_path {
                    Some(path) => reason.replace(path, &name),
                    None => reason.clone(),
                };
                Some(ImportSkippedItem { name, reason })
            })
            .collect();
        let not_imported = dialog
            .rows
            .iter()
            .find(|row| row.info.id == DataSetId::NotImported)
            .map_or(0, |row| row.info.skipped_names.len());
        let skipped = skipped_files.len();
        let target = if project_open {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            open.path.clone()
        } else {
            PathBuf::from(target_text)
        };
        let request = ImportRequest {
            selections,
            target,
            preset,
            project_name,
            create_project: !project_open,
            applied_to_open: project_open,
            skipped,
            skipped_files,
            not_imported,
        };
        if project_open {
            self.save_project_for(ui, crate::app::PendingAfterSave::Import(Box::new(request)));
            return;
        }
        self.launch_import_request(ui, request);
    }

    pub(crate) fn launch_import_request(&mut self, ui: &mut Ui<Msg>, request: ImportRequest) {
        let Some(token) = self.start_import_job(ui, request) else {
            return;
        };
        if let Some(dialog) = self.import_dialog.as_mut() {
            dialog.running = true;
            dialog.job_token = Some(token);
            dialog.last_error.clear();
            dialog.add_error = None;
            ui[dialog.ok].set_enabled(false);
            ui[dialog.cancel].set_enabled(false);
            ui[dialog.progress].set_position(0);
            ui[dialog.status_label].set_caption("Starting import\u{2026}".to_owned());
        }
    }

    pub(crate) fn handle_import_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::ImportAddFiles => self.open_import_files_picker(ui),
            WorkMsg::ImportAddFolder => {
                self.open_folder_picker(ui, FolderTarget::ImportFolder);
            }
            WorkMsg::ImportAddPaths(paths) => self.add_import_paths(ui, &paths),
            WorkMsg::ImportFilesDropped(files) => {
                let mut paths = Vec::new();
                let mut errors = Vec::new();
                for file in files {
                    if let Some(path) = file.path {
                        paths.push(path);
                    } else {
                        errors.push(format!(
                            "Could not read {}: drop files from a folder on this computer.",
                            file.name
                        ));
                    }
                }
                if !paths.is_empty() {
                    self.add_import_paths(ui, &paths);
                }
                if !errors.is_empty()
                    && let Some(dialog) = self.import_dialog.as_mut()
                {
                    let extra = errors.join(" ");
                    if let Some(existing) = dialog.add_error.as_mut() {
                        if !existing.is_empty() {
                            existing.push(' ');
                        }
                        existing.push_str(&extra);
                    } else {
                        dialog.add_error = Some(extra);
                    }
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportFileDialogAction(action) => {
                if let Some(dialog) = self.import_file_dialog.as_mut() {
                    dialog.handle(action, ui);
                }
            }
            WorkMsg::ImportFileDialogResult(result) => {
                let _ = self.import_file_dialog.take();
                match result {
                    bevel::FileDialogResult::Open { path, .. } => {
                        status::set_message(ui, self.status, "File chosen");
                        self.add_import_paths(ui, &[PathBuf::from(path)]);
                    }
                    bevel::FileDialogResult::Cancelled => {
                        status::set_message(ui, self.status, "File picker canceled");
                    }
                    bevel::FileDialogResult::Save { .. }
                    | bevel::FileDialogResult::Failed { .. } => {}
                    _ => {}
                }
            }
            WorkMsg::ImportScanProgress {
                token,
                folder,
                files,
            } => self.handle_import_scan_progress(ui, token, folder, files),
            WorkMsg::ImportScanFinished { token, result } => {
                self.finish_import_scan(ui, token, result);
            }
            WorkMsg::ImportProjectFolder(text) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    dialog.target = text;
                    dialog.touched = true;
                    dialog.clear_errors();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportProjectName(text) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    dialog.name = text;
                    dialog.touched = true;
                    dialog.clear_errors();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportPreset(row) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    if let Some(choice) = dialog.preset_detection.choices.get(row).cloned() {
                        dialog.preset_choice = Some(choice);
                        dialog.preset_manual = true;
                    }
                    dialog.touched = true;
                    dialog.clear_errors();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportSelect(row) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    dialog.selected_row = row.filter(|row| *row < dialog.rows.len());
                    dialog.touched = true;
                    dialog.clear_errors();
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportToggleInclude(row, checked) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    if let Some(entry) = dialog.rows.get_mut(row)
                        && entry.info.selectable()
                    {
                        entry.include = checked;
                        dialog.clear_errors();
                    }
                    dialog.touched = true;
                    dialog.selected_row = Some(row.min(dialog.rows.len().saturating_sub(1)));
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportSourceChoice(index) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    if let Some(row_index) = dialog.selected_row
                        && let Some(entry) = dialog.rows.get_mut(row_index)
                        && !entry.info.candidates.is_empty()
                    {
                        entry.chosen = index.min(entry.info.candidates.len() - 1);
                        dialog.clear_errors();
                    }
                    dialog.touched = true;
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportExisting(replace) => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    if let Some(row_index) = dialog.selected_row
                        && let Some(entry) = dialog.rows.get_mut(row_index)
                        && entry.exists_in_project
                    {
                        entry.replace_existing = replace;
                        if replace {
                            entry.include = true;
                        }
                        dialog.clear_errors();
                    }
                    dialog.touched = true;
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::ImportStart => self.start_import_from_dialog(ui),
            WorkMsg::ImportResult(result) => {
                if result != ModalResult::Ok
                    && let Some(mut dialog) = self.import_dialog.take()
                    && !dialog.running
                {
                    dialog.cancel_scan();
                    ui.close(dialog.form);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn open_import_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.import_dialog.is_some() {
            return;
        }
        let project_open = self.open.is_some();
        let initial_target = if let Some(open) = self.open.as_ref() {
            open.path.to_string_lossy().into_owned()
        } else if !self.settings.default_projects_folder.trim().is_empty() {
            std::path::Path::new(self.settings.default_projects_folder.trim())
                .join("Imported Project")
                .to_string_lossy()
                .into_owned()
        } else {
            String::new()
        };
        let initial_name = std::path::Path::new(&initial_target)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Imported Project".to_owned());
        let dialog = show_import_dialog(
            ui,
            self.form,
            &initial_target,
            if project_open { "" } else { &initial_name },
            project_open,
        );
        self.import_dialog = Some(dialog);
        status::set_message(ui, self.status, "Import dialog opened");
    }
}
