//! Routes [`WorkMsg`] values to the module that owns each dialog or job.

use bevel::Ui;

use crate::app::App;
use crate::dialogs::messages::WorkMsg;
use crate::dialogs::new_project::show_new_project_dialog;
use crate::msg::Msg;
use eostudio_core::schema::presets;

impl App {
    pub(crate) fn handle_work_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match &message {
            WorkMsg::BrowseFolder(_)
            | WorkMsg::FolderDialogAction(_)
            | WorkMsg::FolderDialogResult(_) => self.handle_folder_message(ui, message),
            WorkMsg::NewProjectFolder(_)
            | WorkMsg::NewProjectName(_)
            | WorkMsg::NewProjectPreset(_)
            | WorkMsg::NewProjectGitInit(_)
            | WorkMsg::NewProjectResult(_) => self.handle_new_project_message(ui, message),
            WorkMsg::ImportAddFiles
            | WorkMsg::ImportAddFolder
            | WorkMsg::ImportAddPaths(_)
            | WorkMsg::ImportScanProgress { .. }
            | WorkMsg::ImportScanFinished { .. }
            | WorkMsg::ImportFilesDropped(_)
            | WorkMsg::ImportFileDialogAction(_)
            | WorkMsg::ImportFileDialogResult(_)
            | WorkMsg::ImportProjectFolder(_)
            | WorkMsg::ImportProjectName(_)
            | WorkMsg::ImportPreset(_)
            | WorkMsg::ImportSelect(_)
            | WorkMsg::ImportToggleInclude(_, _)
            | WorkMsg::ImportSourceChoice(_)
            | WorkMsg::ImportExisting(_)
            | WorkMsg::ImportStart
            | WorkMsg::ImportResult(_) => self.handle_import_message(ui, message),
            WorkMsg::ImportFinished { token, result } => {
                let token = *token;
                let result = result.clone();
                self.handle_import_finished(ui, token, result);
            }
            WorkMsg::ImportPromptResult(result) => {
                let result = *result;
                self.finish_import_prompt(ui, result);
            }
            WorkMsg::SaveFinished { token, report } => {
                let token = *token;
                let report = report.clone();
                self.finish_save_job(ui, token, report);
            }
            #[cfg(test)]
            WorkMsg::SetAsyncSaveForTest {
                enabled,
                hold,
                hold_after,
            } => {
                let enabled = *enabled;
                let hold = hold.clone();
                let hold_after = hold_after.clone();
                self.set_async_save_for_test(enabled, hold, hold_after);
            }
            WorkMsg::SchemaUpdatePreset(_)
            | WorkMsg::SchemaUpdateToggle(_, _)
            | WorkMsg::SchemaUpdateCheckAll
            | WorkMsg::SchemaUpdateUncheckAll
            | WorkMsg::SchemaUpdateApply
            | WorkMsg::SchemaUpdateApplyAll
            | WorkMsg::SchemaUpdateResult(_) => self.handle_schema_update_message(ui, message),
            WorkMsg::ExportFormat(_)
            | WorkMsg::ExportOutput(_)
            | WorkMsg::ExportIdPolicy(_)
            | WorkMsg::ExportStart
            | WorkMsg::ExportResult(_) => self.handle_export_message(ui, message),
            WorkMsg::BuildSelect(_) => self.handle_build_dialog_only(ui, message),
            WorkMsg::BuildStart | WorkMsg::BuildStartAll | WorkMsg::BuildResult(_) => {
                self.handle_build_dialog_message(ui, message)
            }
            WorkMsg::JobProgress { .. }
            | WorkMsg::BuildFinished { .. }
            | WorkMsg::BuildOverrideResult(_)
            | WorkMsg::BuildShowProblems => self.handle_build_message(ui, message),
            WorkMsg::BuildOutsideResult(result) => {
                let result = *result;
                self.handle_output_consent_message(ui, result);
            }
            WorkMsg::TargetsSelect(_)
            | WorkMsg::TargetsRemove
            | WorkMsg::TargetsOutput(_)
            | WorkMsg::TargetsIdPolicy(_)
            | WorkMsg::TargetsServerSchema(_)
            | WorkMsg::TargetsEngineSqlite(_)
            | WorkMsg::TargetsEngineMysql(_)
            | WorkMsg::TargetsRestoreDefaults
            | WorkMsg::TargetsCommit
            | WorkMsg::TargetsResult(_) => self.handle_targets_message(ui, message),
            #[cfg(test)]
            WorkMsg::TestSetScheme(_) | WorkMsg::TestOpenLossReport => {
                self.handle_settings_message(ui, message)
            }
            WorkMsg::SettingsTheme(_)
            | WorkMsg::SettingsScheme(_)
            | WorkMsg::SettingsProjectsFolder(_)
            | WorkMsg::SettingsImportFolder(_)
            | WorkMsg::SettingsExportFolder(_)
            | WorkMsg::SettingsResetLayout
            | WorkMsg::SettingsReopenLastProject(_)
            | WorkMsg::SettingsShowStartPage(_)
            | WorkMsg::SettingsClearRecent
            | WorkMsg::SettingsResult(_) => self.handle_settings_message(ui, message),
            WorkMsg::LossSort(_)
            | WorkMsg::LossSelect(_)
            | WorkMsg::LossActivate(_)
            | WorkMsg::LossResize { .. }
            | WorkMsg::LossExportJson
            | WorkMsg::LossFileDialogAction(_)
            | WorkMsg::LossFileDialogResult(_)
            | WorkMsg::LossOpenFolder(_)
            | WorkMsg::LossToggleSkipped
            | WorkMsg::LossToggleDetails => self.handle_loss_message(ui, message),
        }
    }

    pub(crate) fn open_new_project_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.new_project_dialog.is_some() {
            return;
        }
        let base = if !self.settings.default_projects_folder.trim().is_empty() {
            self.settings.default_projects_folder.clone()
        } else if let Some(open) = self.open.as_ref() {
            open.path
                .parent()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            crate::settings::default_project_parent()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        // The default projects folder is the parent; offer a fresh (usually
        // absent) project folder inside it so the dialog opens ready to create.
        let initial_folder = if base.trim().is_empty() {
            String::new()
        } else {
            std::path::Path::new(base.trim())
                .join("New Project")
                .to_string_lossy()
                .into_owned()
        };
        let preset = self
            .open
            .as_ref()
            .map(|open| open.project.manifest.preset.clone())
            .unwrap_or_default();
        let preset_index = presets::preset_names()
            .iter()
            .position(|name| *name == preset)
            .unwrap_or(0);
        let dialog = show_new_project_dialog(ui, self.form, &initial_folder, preset_index);
        self.new_project_dialog = Some(dialog);
    }
}
