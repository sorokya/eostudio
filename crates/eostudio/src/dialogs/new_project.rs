//! New Project dialog (M11 B): folder, name, schema preset and `git init`,
//! writing the project skeleton (including Git LFS and the five default build
//! targets) through core's `create_project_files` (DESIGN.md D12).

use std::path::{Path, PathBuf};
use std::process::Command;

use bevel::{BorderStyle, Button, CheckBox, ComboBox, ComboStyle, Edit, FormId, Handle, Label, Ui};
use eostudio_core::idlock;
use eostudio_core::project::{Manifest, NativeFs, create_project_files};
use eostudio_core::schema::presets;

use crate::app::App;
use crate::dialogs::messages::{FolderTarget, WorkMsg};
use crate::msg::Msg;
use crate::shell::status;

pub struct NewProjectDialog {
    #[allow(dead_code)] // kept for tests and future focus handling
    pub form: FormId,
    pub folder_edit: Handle<Edit<Msg>>,
    pub name_edit: Handle<Edit<Msg>>,
    #[allow(dead_code)] // kept for tests and future focus handling
    pub preset_combo: Handle<ComboBox<Msg>>,
    #[allow(dead_code)] // kept for tests and future focus handling
    pub git_check: Handle<CheckBox<Msg>>,
    pub validation: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub folder: String,
    pub name: String,
    pub preset_index: usize,
    pub git_init: bool,
    pub edited: bool,
}

pub fn show_new_project_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    initial_folder: &str,
    default_preset_index: usize,
) -> NewProjectDialog {
    let width = 720;
    let height = 286;
    let presets = presets::preset_names();
    let preset_index = default_preset_index.min(presets.len().saturating_sub(1));
    let mut form = ui
        .form()
        .caption("New Project")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Work(WorkMsg::NewProjectResult(result)));
    form.add(
        Label::new("Create an empty EO Studio project.")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 12, width - 28, 20),
    );
    form.add(Label::new("&Folder:").bounds(14, 52, 72, 14));
    let folder_edit = form.add(
        Edit::new(initial_folder)
            .accessible_name("Folder")
            .hint(initial_folder)
            .bounds(90, 48, width - 90 - 14 - 96 - 8, 21)
            .on_change(|text| Msg::Work(WorkMsg::NewProjectFolder(text))),
    );
    form.add(
        Button::new("&Browse\u{2026}")
            .bounds(width - 14 - 92, 47, 92, 23)
            .on_click(Msg::Work(WorkMsg::BrowseFolder(
                FolderTarget::NewProjectFolder,
            ))),
    );
    form.add(Label::new("&Name:").bounds(14, 84, 72, 14));
    let name_edit = form.add(
        Edit::new("")
            .accessible_name("Name")
            .bounds(90, 80, width - 90 - 14, 21)
            .on_change(|text| Msg::Work(WorkMsg::NewProjectName(text))),
    );
    form.add(Label::new("Game &Version:").bounds(14, 116, 80, 14));
    let preset_combo = form.add(
        ComboBox::new()
            .accessible_name("Game version")
            .style(ComboStyle::DropDownList)
            .items(
                presets
                    .iter()
                    .map(|preset| crate::display::game_version_label(preset)),
            )
            .selected(preset_index)
            .bounds(90, 112, 240, 21)
            .on_change(|row| Msg::Work(WorkMsg::NewProjectPreset(row.unwrap_or(0)))),
    );
    let git_check = form.add(
        CheckBox::new("Track Changes with Git")
            .hint(
                "Creates a Git repository and configures the ID-lock merge driver so ids.lock.toml merges cleanly.",
            )
            .checked(true)
            .bounds(90, 144, 520, 17)
            .on_change(|checked| Msg::Work(WorkMsg::NewProjectGitInit(checked))),
    );
    let validation = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 174, width - 28, 44),
    );
    let ok = form.add(
        Button::new("&Create")
            .default(true)
            .modal_result(bevel::ModalResult::Ok)
            .bounds(width - 14 - 75 - 8 - 78, height - 35, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(bevel::ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23),
    );
    let name = if initial_folder.trim().is_empty() {
        String::new()
    } else {
        folder_leaf(Path::new(initial_folder.trim()))
    };
    let form_id = form.id();
    if !name.is_empty() {
        form.ui()[name_edit].set_text(name.clone());
    }
    // Show the start of the folder path rather than its tail, and start on the
    // name (selected) when a folder is already filled in.
    form.ui()[folder_edit].select(0, 0);
    if initial_folder.trim().is_empty() {
        form.ui().focus(folder_edit);
    } else {
        form.ui().focus(name_edit);
        form.ui()[name_edit].select_all();
    }
    let dialog = NewProjectDialog {
        form: form_id,
        folder_edit,
        name_edit,
        preset_combo,
        git_check,
        validation,
        ok,
        folder: initial_folder.trim().to_owned(),
        name,
        preset_index,
        git_init: true,
        edited: false,
    };
    update_dialog(ui, &dialog);
    dialog
}

fn folder_leaf(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Validates the dialog's fields, returning the resolved name and checking
/// that the target folder is absent or empty (matching `eostudio-cli new`).
pub fn validate_new_project(
    folder: &str,
    name: &str,
    preset_index: usize,
) -> Result<(PathBuf, String, String), String> {
    let trimmed_folder = folder.trim();
    if trimmed_folder.is_empty() {
        return Err("Enter a project folder.".to_owned());
    }
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return Err("Enter a project name.".to_owned());
    }
    let preset = presets::preset_names()
        .get(preset_index)
        .copied()
        .ok_or_else(|| "Choose a schema preset.".to_owned())?;
    if !presets::preset_names().contains(&preset) {
        return Err(format!("Unknown schema preset `{preset}`."));
    }
    let folder = PathBuf::from(trimmed_folder);
    if folder.exists() {
        if !folder.is_dir() {
            return Err("The project path is not a folder. Choose a folder.".to_owned());
        }
        let mut entries = std::fs::read_dir(&folder)
            .map_err(|error| format!("Could not read the project folder: {error}"))?;
        if entries.next().is_some() {
            return Err(
                "The project folder is not empty. Choose a new or empty folder.".to_owned(),
            );
        }
    }
    Ok((folder, trimmed_name.to_owned(), preset.to_owned()))
}

pub(crate) fn update_dialog(ui: &mut Ui<Msg>, dialog: &NewProjectDialog) {
    let folder = dialog.folder.trim();
    ui[dialog.folder_edit].set_hint(if folder.is_empty() {
        "Project folder path".to_owned()
    } else {
        folder.to_owned()
    });
    match validate_new_project(&dialog.folder, &dialog.name, dialog.preset_index) {
        Ok((folder, _, preset)) => {
            let caption = if dialog.edited {
                format!(
                    "Ready to create the project with {}.",
                    crate::display::game_version_label(&preset)
                )
            } else {
                "Choose a folder and name; the selected game version's schema files will be copied."
                    .to_owned()
            };
            ui[dialog.validation].set_caption(caption);
            ui[dialog.ok].set_enabled(!folder.as_os_str().is_empty());
        }
        Err(error) => {
            let caption = if dialog.edited {
                error
            } else {
                "Enter a folder and project name to create the project.".to_owned()
            };
            ui[dialog.validation].set_caption(caption);
            ui[dialog.ok].set_enabled(false);
        }
    }
}

/// Puts the keyboard focus on Create when the chosen folder makes the dialog ready to
/// continue, so Enter confirms instead of opening the picker again.
pub(crate) fn focus_continue_if_enabled(ui: &mut Ui<Msg>, dialog: &NewProjectDialog) {
    if ui[dialog.ok].is_enabled() {
        ui.focus(dialog.ok);
    }
}

/// A `git` command for the GUI app. On Windows a console program spawned from a GUI
/// process would otherwise flash a console window, so quiet it.
pub(crate) fn git_command() -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Whether `git` can be run from this process.
pub(crate) fn git_available() -> bool {
    git_command()
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Whether the Git LFS filter is installed. New projects always write the LFS
/// attributes; when the filter is missing the project still works and the app
/// logs a plain warning.
pub(crate) fn git_lfs_available() -> bool {
    git_command()
        .args(["lfs", "version"])
        .output()
        .is_ok_and(|output| output.status.success())
}

fn run_git(dir: &Path, args: &[&str]) -> Result<(), String> {
    let output = git_command()
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|error| format!("running `git {}`: {error}", args.join(" ")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "`git {}` failed: {}",
            args.join(" "),
            stderr.trim()
        ));
    }
    Ok(())
}

/// Runs `git init` and configures the id-lock merge driver, like `eostudio-cli new`.
/// Returns a warning when git is unavailable; other git errors are returned.
pub(crate) fn init_git_repository(dir: &Path) -> Result<Option<String>, String> {
    if !git_available() {
        return Ok(Some(
            "git is not on PATH; skipped git init and merge-driver configuration".to_owned(),
        ));
    }
    run_git(dir, &["init", "-q"])?;
    for (key, value) in idlock::git_config_entries() {
        run_git(dir, &["config", "--local", key, value])?;
    }
    Ok(None)
}

/// Handles messages from the New Project dialog.
impl App {
    pub(crate) fn handle_new_project_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::NewProjectFolder(text) => {
                if let Some(dialog) = self.new_project_dialog.as_mut() {
                    dialog.folder = text;
                    dialog.edited = true;
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::NewProjectName(text) => {
                if let Some(dialog) = self.new_project_dialog.as_mut() {
                    dialog.name = text;
                    dialog.edited = true;
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::NewProjectPreset(row) => {
                if let Some(dialog) = self.new_project_dialog.as_mut() {
                    dialog.preset_index = row;
                    dialog.edited = true;
                    update_dialog(ui, dialog);
                }
            }
            WorkMsg::NewProjectGitInit(checked) => {
                if let Some(dialog) = self.new_project_dialog.as_mut() {
                    dialog.git_init = checked;
                }
            }
            WorkMsg::NewProjectResult(result) => {
                let Some(dialog) = self.new_project_dialog.take() else {
                    return;
                };
                if result != bevel::ModalResult::Ok {
                    return;
                }
                self.finish_new_project(ui, &dialog);
            }
            _ => {}
        }
    }

    fn finish_new_project(&mut self, ui: &mut Ui<Msg>, dialog: &NewProjectDialog) {
        let (folder, name, preset) =
            match validate_new_project(&dialog.folder, &dialog.name, dialog.preset_index) {
                Ok(values) => values,
                Err(error) => {
                    status::set_message(ui, self.status, error.clone());
                    self.log_output(ui, error);
                    return;
                }
            };
        self.request_project_switch(
            ui,
            crate::app::PendingSwitch::NewProject {
                folder,
                name,
                preset,
                git_init: dialog.git_init,
            },
        );
    }

    /// Creates and opens a validated new project after any unsaved-changes prompt.
    pub(crate) fn create_and_open_new_project(
        &mut self,
        ui: &mut Ui<Msg>,
        folder: &Path,
        name: &str,
        preset: &str,
        git_init: bool,
    ) {
        let name = name.to_owned();
        let preset = preset.to_owned();
        let manifest = Manifest::new(name.clone(), preset.clone());
        let root = folder.to_string_lossy().into_owned();
        if let Err(error) = create_project_files(&NativeFs, &root, &manifest) {
            let detail = format!("Could not create project in {}: {error}", folder.display());
            self.log_output(ui, detail);
            status::set_message(ui, self.status, "New project failed");
            ui.message_box(
                self.form,
                "Could not create the project folder.\n\nCheck that the folder is writable, then try again.",
                "New Project",
                bevel::MessageIcon::Error,
                bevel::MessageButtons::Ok,
                |_| Msg::Help(crate::msg::HelpMsg::MessageBoxClosed),
            );
            return;
        }
        if !git_lfs_available() {
            self.log_output(
                ui,
                "Warning: Git LFS is not installed; graphics PNGs will be committed as ordinary files."
                    .to_owned(),
            );
        }
        if git_init {
            match init_git_repository(folder) {
                Ok(Some(warning)) => self.log_output(ui, warning),
                Ok(None) => {}
                Err(error) => self.log_output(ui, format!("git init failed: {error}")),
            }
        }
        self.log_output(
            ui,
            format!(
                "Created project `{name}` in {} (preset {preset})",
                folder.display()
            ),
        );
        if let Some(parent) = folder
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            let parent = parent.to_string_lossy().into_owned();
            if self.settings.default_projects_folder != parent {
                self.settings.default_projects_folder = parent;
                self.save_settings(ui);
            }
        }
        let folder = folder.to_path_buf();
        self.open_project(ui, folder);
    }
}
