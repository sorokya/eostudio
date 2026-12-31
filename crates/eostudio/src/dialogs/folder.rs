//! Shared bevel `FolderDialog` controller for the M11 dialogs' Browse buttons.

use std::path::{Path, PathBuf};

use bevel::{FileView, FolderDialog, FolderDialogOptions, FolderDialogResult, FormId, Ui};

use crate::app::App;
use crate::dialogs::messages::{FolderTarget, WorkMsg};
use crate::msg::Msg;
use crate::shell::status;

pub struct FolderPick {
    pub dialog: FolderDialog<Msg>,
    pub target: FolderTarget,
}

fn initial_dir_for(_target: FolderTarget, current: &str) -> Option<PathBuf> {
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        let path = Path::new(trimmed);
        if path.is_dir() {
            return Some(path.to_path_buf());
        }
        if let Some(parent) = path.parent().filter(|parent| parent.is_dir()) {
            return Some(parent.to_path_buf());
        }
    }
    None
}

impl App {
    pub(crate) fn open_folder_picker(&mut self, ui: &mut Ui<Msg>, target: FolderTarget) {
        if self.folder_pick.is_some() {
            return;
        }
        let (current, owner) = self.folder_target_context(target);
        let mut options = FolderDialogOptions::new()
            .title("Choose Folder")
            .view(FileView::List);
        if let Some(dir) = initial_dir_for(target, &current) {
            options = options.initial_dir(dir.to_string_lossy().into_owned());
        }
        let owner = owner.unwrap_or(self.form);
        let dialog = FolderDialog::browse(
            ui,
            owner,
            options,
            Box::new(bevel::StdFileSystem::new()),
            |action| Msg::Work(WorkMsg::FolderDialogAction(action)),
            |result| Msg::Work(WorkMsg::FolderDialogResult(result)),
        );
        if dialog.is_native() {
            status::set_message(ui, self.status, crate::dialogs::WAITING_FOR_PICKER);
        }
        self.folder_pick = Some(FolderPick { dialog, target });
    }

    fn folder_target_context(&self, target: FolderTarget) -> (String, Option<FormId>) {
        match target {
            FolderTarget::NewProjectFolder => self
                .new_project_dialog
                .as_ref()
                .map(|dialog| (dialog.folder.clone(), Some(dialog.form)))
                .unwrap_or_default(),
            FolderTarget::ImportFolder => (
                self.settings.default_import_folder.clone(),
                self.import_dialog.as_ref().map(|dialog| dialog.form),
            ),
            FolderTarget::ImportProjectFolder => self
                .import_dialog
                .as_ref()
                .map(|dialog| (dialog.target.clone(), Some(dialog.form)))
                .unwrap_or_default(),
            FolderTarget::ExportOutput => self
                .export_dialog
                .as_ref()
                .map(|dialog| (dialog.output.clone(), Some(dialog.form)))
                .unwrap_or_default(),
            FolderTarget::ClientDrawingExportOutput => self
                .client_drawing_export_dialog
                .as_ref()
                .map(|dialog| (dialog.output.clone(), Some(dialog.form)))
                .unwrap_or_default(),
            FolderTarget::GuiExportOutput => self
                .gui_export_dialog
                .as_ref()
                .map(|dialog| (dialog.output.clone(), Some(dialog.form)))
                .unwrap_or_default(),
            FolderTarget::TargetOutput => self
                .targets_dialog
                .as_ref()
                .map(|dialog| (dialog.output.clone(), Some(dialog.form)))
                .unwrap_or_default(),
            FolderTarget::SettingsProjects => self
                .settings_dialog
                .as_ref()
                .map(|dialog| (dialog.projects_folder.clone(), Some(dialog.form)))
                .unwrap_or_default(),
            FolderTarget::SettingsImport => self
                .settings_dialog
                .as_ref()
                .map(|dialog| (dialog.import_folder.clone(), Some(dialog.form)))
                .unwrap_or_default(),
            FolderTarget::SettingsExport => self
                .settings_dialog
                .as_ref()
                .map(|dialog| (dialog.export_folder.clone(), Some(dialog.form)))
                .unwrap_or_default(),
        }
    }

    pub(crate) fn handle_folder_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::BrowseFolder(target) => self.open_folder_picker(ui, target),
            WorkMsg::FolderDialogAction(action) => {
                if let Some(pick) = self.folder_pick.as_mut() {
                    pick.dialog.handle(action, ui);
                }
            }
            WorkMsg::FolderDialogResult(result) => {
                let Some(pick) = self.folder_pick.take() else {
                    return;
                };
                match result {
                    FolderDialogResult::Folder { path } => {
                        status::set_message(ui, self.status, "Folder chosen");
                        self.apply_folder_choice(ui, pick.target, path);
                    }
                    FolderDialogResult::Cancelled => {
                        status::set_message(ui, self.status, "Folder picker canceled");
                    }
                    FolderDialogResult::Failed { .. } => {}
                }
            }
            _ => {}
        }
    }

    fn apply_folder_choice(&mut self, ui: &mut Ui<Msg>, target: FolderTarget, path: String) {
        match target {
            FolderTarget::NewProjectFolder => {
                if let Some(dialog) = self.new_project_dialog.as_mut() {
                    dialog.folder = path.clone();
                    dialog.edited = true;
                    ui[dialog.folder_edit].set_text(path.clone());
                    ui[dialog.folder_edit].select(0, 0);
                    if dialog.name.trim().is_empty() {
                        let leaf = Path::new(&path)
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        dialog.name = leaf.clone();
                        ui[dialog.name_edit].set_text(leaf);
                    }
                    crate::dialogs::new_project::update_dialog(ui, dialog);
                    crate::dialogs::new_project::focus_continue_if_enabled(ui, dialog);
                }
            }
            FolderTarget::ImportFolder => {
                self.add_import_paths(ui, &[PathBuf::from(path)]);
                if let Some(dialog) = self.import_dialog.as_ref() {
                    crate::dialogs::import::focus_continue_if_enabled(ui, dialog);
                }
            }
            FolderTarget::ImportProjectFolder => {
                if let Some(dialog) = self.import_dialog.as_mut() {
                    dialog.target = path.clone();
                    dialog.touched = true;
                    ui[dialog.target_edit].set_text(path.clone());
                    ui[dialog.target_edit].select(0, 0);
                    if dialog.name.trim().is_empty() {
                        let leaf = Path::new(&path)
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        dialog.name = leaf.clone();
                        ui[dialog.name_edit].set_text(leaf);
                    }
                    dialog.clear_errors();
                    crate::dialogs::import::update_dialog(ui, dialog);
                    crate::dialogs::import::focus_continue_if_enabled(ui, dialog);
                }
            }
            FolderTarget::ExportOutput => {
                if let Some(dialog) = self.export_dialog.as_mut() {
                    dialog.output = path.clone();
                    ui[dialog.output_edit].set_text(path);
                    ui[dialog.output_edit].select(0, 0);
                    crate::dialogs::export::update_dialog(ui, dialog);
                }
            }
            FolderTarget::ClientDrawingExportOutput => {
                if let Some(dialog) = self.client_drawing_export_dialog.as_mut() {
                    dialog.output = path.clone();
                    ui[dialog.output_edit].set_text(path);
                    ui[dialog.output_edit].select(0, 0);
                    crate::client_drawing_export::update_dialog(ui, dialog);
                }
                self.remember_client_drawing_export(ui);
            }
            FolderTarget::GuiExportOutput => {
                if let Some(dialog) = self.gui_export_dialog.as_mut() {
                    dialog.output = path.clone();
                    ui[dialog.output_edit].set_text(path);
                    let end = ui[dialog.output_edit].text().chars().count();
                    ui[dialog.output_edit].select(end, end);
                    crate::gui_export_dialog::update_dialog(ui, dialog);
                }
                self.remember_gui_export(ui);
            }
            FolderTarget::TargetOutput => {
                if let Some(dialog) = self.targets_dialog.as_mut() {
                    dialog.output = path.clone();
                    ui[dialog.output_edit].set_text(path);
                    ui[dialog.output_edit].select(0, 0);
                    crate::dialogs::targets::update_dialog(ui, dialog);
                }
            }
            FolderTarget::SettingsProjects => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.projects_folder = path.clone();
                    ui[dialog.projects_edit].set_text(path);
                    ui[dialog.projects_edit].select(0, 0);
                }
            }
            FolderTarget::SettingsImport => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.import_folder = path.clone();
                    ui[dialog.import_edit].set_text(path);
                    ui[dialog.import_edit].select(0, 0);
                }
            }
            FolderTarget::SettingsExport => {
                if let Some(dialog) = self.settings_dialog.as_mut() {
                    dialog.export_folder = path.clone();
                    ui[dialog.export_edit].set_text(path);
                    ui[dialog.export_edit].select(0, 0);
                }
            }
        }
    }
}
