//! Build/Import/Export background jobs, progress in Output, validation
//! override prompting and opening loss reports (M11 C, DESIGN.md §6.9).

use std::path::{Path, PathBuf};
use std::time::Instant;

use bevel::{MessageButtons, MessageIcon, ModalResult, Ui};
use eostudio_core::index::RefIndex;
use eostudio_core::project::{
    Manifest, NativeFs, Project, Target, create_project_files, ordered_target_names,
};
use eostudio_core::schema::presets;
use eostudio_core::validate;
use eostudio_formats::build::{self, BuildError, BuildOptions, BuildResult, ValidationSummary};
use eostudio_formats::import_flow::{
    self, DataSetId, DetectedFormat, SelectedDataset, SelectedFile,
};

use crate::app::{App, OpenProject};
use crate::dialogs::messages::{
    BuildJobFail, BuildJobOk, ExportFormat, ImportJobOk, LossContent, WorkMsg,
};
use crate::dialogs::new_project::{git_lfs_available, init_git_repository};
use crate::loss_doc::{content_from_build, content_from_build_all, open_loss_report};
use crate::msg::Msg;
use crate::shell::status;

/// What a background build/export job should do.
#[derive(Debug, Clone)]
pub enum JobRequest {
    /// Build the named `[targets.<name>]` targets in order.
    Targets(Vec<String>),
    /// Export this project as an ad-hoc target from the Export dialog.
    Export { label: String, target: Target },
}

impl JobRequest {
    pub fn names(&self) -> Vec<String> {
        match self {
            Self::Targets(names) => names.clone(),
            Self::Export { label, .. } => vec![label.clone()],
        }
    }
}

/// One source file chosen for import (read by the background job).
#[derive(Debug, Clone)]
pub struct ImportSelectionFile {
    pub source_path: String,
    pub import_path: String,
}

/// One data set chosen in the Import dialog.
#[derive(Debug, Clone)]
pub struct ImportSelection {
    pub id: DataSetId,
    pub label: String,
    pub format: DetectedFormat,
    pub replace_existing: bool,
    pub files: Vec<ImportSelectionFile>,
}

/// Parameters for one background import.
#[derive(Debug, Clone)]
pub struct ImportRequest {
    pub selections: Vec<ImportSelection>,
    pub target: PathBuf,
    pub preset: String,
    pub project_name: String,
    /// True when a new project folder must be created before importing.
    pub create_project: bool,
    /// True when importing into the already-open project (saved + reloaded).
    pub applied_to_open: bool,
    /// Number of listed files that were unrecognised or not tracked.
    pub skipped: usize,
}

/// App-side state of the background build/import/export workflows.
#[derive(Debug, Default)]
pub struct BuildState {
    pub next_token: u64,
    pub active_request: Option<(JobRequest, bool)>,
    pub pending_override: Option<(JobRequest, bool)>,
    pub active_token: Option<u64>,
    pub last_opened_folder: Option<String>,
}

impl BuildState {
    pub fn new() -> Self {
        Self {
            next_token: 1,
            ..Self::default()
        }
    }
}

fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    }
}

fn directory_is_empty(path: &Path) -> Result<bool, String> {
    let mut entries = std::fs::read_dir(path)
        .map_err(|error| format!("reading directory {}: {error}", path.display()))?;
    Ok(entries.next().is_none())
}

fn counts_note(counts: &std::collections::BTreeMap<String, usize>) -> String {
    let counts = counts
        .iter()
        .map(|(table, count)| format!("{table}={count}"))
        .collect::<Vec<_>>()
        .join(", ");
    if counts.is_empty() {
        "no records imported".to_owned()
    } else {
        format!("counts: {counts}")
    }
}

fn send_progress(sender: &bevel::Sender<Msg>, token: u64, line: &str, done: i32) {
    sender.send(Msg::Work(WorkMsg::JobProgress {
        token,
        line: line.to_owned(),
        done: done.clamp(0, 100),
    }));
}

fn read_selected_file(file: &ImportSelectionFile) -> Result<SelectedFile, String> {
    let bytes = std::fs::read(&file.source_path)
        .map_err(|error| format!("Could not read {}: {error}", file.source_path))?;
    Ok(SelectedFile {
        source_path: file.source_path.clone(),
        import_path: file.import_path.clone(),
        bytes,
    })
}

fn run_import_job(
    request: ImportRequest,
    sender: bevel::Sender<Msg>,
    token: u64,
) -> Result<ImportJobOk, String> {
    send_progress(&sender, token, "Preparing import\u{2026}", 5);
    let target = absolute_path(&request.target);
    let mut notes = Vec::new();
    let mut created = false;
    if request.create_project {
        if target.exists() {
            if !target.is_dir() {
                return Err(format!("{} is not a folder", target.display()));
            }
            if directory_is_empty(&target)? {
                created = true;
            } else {
                return Err(format!(
                    "{} is not empty. Choose a new or empty folder.",
                    target.display()
                ));
            }
        } else {
            created = true;
        }
    } else if request.applied_to_open {
        if !target.exists() || !target.is_dir() {
            return Err(format!(
                "the open project folder {} no longer exists",
                target.display()
            ));
        }
        if !target.join("eostudio.toml").exists() {
            return Err(format!("{} is not an EO Studio project", target.display()));
        }
    } else if !target.is_dir() {
        return Err(format!("{} is not a folder", target.display()));
    }

    if created {
        let name = request.project_name.trim().to_owned();
        if name.is_empty() {
            return Err("Enter a name for the project.".to_owned());
        }
        let preset = request.preset.trim();
        if !presets::preset_names().contains(&preset) {
            return Err(format!("Unknown game version `{preset}`."));
        }
        let manifest = Manifest::new(name, preset.to_owned());
        let root = target.to_string_lossy().into_owned();
        create_project_files(&NativeFs, &root, &manifest)
            .map_err(|error| format!("creating project in {}: {error}", target.display()))?;
        if !git_lfs_available() {
            let warning =
                "Warning: Git LFS is not installed; graphics PNGs will be committed as ordinary files."
                    .to_owned();
            send_progress(&sender, token, &warning, 28);
            notes.push(warning);
        }
        match init_git_repository(&target) {
            Ok(Some(warning)) => {
                send_progress(&sender, token, &warning, 12);
                notes.push(warning);
            }
            Ok(None) => {}
            Err(error) => {
                let warning = format!("git init failed: {error}");
                send_progress(&sender, token, &warning, 12);
                notes.push(warning);
            }
        }
        send_progress(&sender, token, "Created project folder", 15);
    }

    let root = target.to_string_lossy().into_owned();
    let mut project =
        Project::load(&NativeFs, &root).map_err(|error| format!("loading project: {error}"))?;
    send_progress(&sender, token, "Reading selected files", 18);
    let mut selected = Vec::with_capacity(request.selections.len());
    for selection in &request.selections {
        let mut files = Vec::with_capacity(selection.files.len());
        for file in &selection.files {
            files.push(read_selected_file(file)?);
        }
        selected.push(SelectedDataset {
            id: selection.id.clone(),
            label: selection.label.clone(),
            format: selection.format,
            replace_existing: selection.replace_existing,
            files,
        });
    }
    let report = import_flow::import_selected(&selected, &mut project, &mut |line, done| {
        send_progress(&sender, token, line, 20 + (done * 55 / 100));
    })
    .map_err(|error| error.to_string())?;
    notes.push(counts_note(&report.counts));
    if !report.conflicts.is_empty() {
        notes.push(format!(
            "conflicts: {} added, {} replaced, {} kept",
            report.conflicts.added, report.conflicts.overwritten, report.conflicts.skipped
        ));
    }
    if request.skipped > 0 {
        notes.push(format!(
            "skipped {} unrecognised or untracked file(s)",
            request.skipped
        ));
    }
    if !report.passthrough.is_empty() {
        notes.push(format!("passthrough files: {}", report.passthrough.len()));
    }
    for warning in &report.warnings {
        notes.push(format!("warning: {warning}"));
    }
    send_progress(&sender, token, "Saving project", 80);
    project
        .save(&NativeFs, &root)
        .map_err(|error| format!("saving project: {error}"))?;
    send_progress(&sender, token, "Validating project", 90);
    let refs = RefIndex::build(&project);
    let start = Instant::now();
    let problems = validate::validate(&project, &refs);
    let validate_ms = start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    let open = OpenProject {
        path: target,
        project: std::sync::Arc::new(project),
        refs: std::sync::Arc::new(refs),
        problems,
        load_ms: 0,
        validate_ms,
    };
    send_progress(&sender, token, "Import complete", 100);
    Ok(ImportJobOk {
        preset: request.preset,
        losses: report.losses,
        notes,
        applied_to_open: request.applied_to_open,
        imported: report.imported,
        skipped: request.skipped,
        open: Box::new(open),
    })
}

fn build_error_failure(error: BuildError) -> BuildJobFail {
    match error {
        BuildError::Validation(summary) => BuildJobFail::Validation(summary),
        other => BuildJobFail::Error(other.to_string()),
    }
}

fn run_build_job(
    mut project: Project,
    root: String,
    request: JobRequest,
    allow_errors: bool,
    sender: bevel::Sender<Msg>,
    token: u64,
) -> Result<BuildJobOk, BuildJobFail> {
    let is_export_request = matches!(&request, JobRequest::Export { .. });
    let targets: Vec<(String, Target)> = match &request {
        JobRequest::Targets(names) => {
            let mut out = Vec::new();
            for name in names {
                let Some(target) = project.manifest.targets.get(name).cloned() else {
                    return Err(BuildJobFail::Error(format!(
                        "unknown build target `{name}`"
                    )));
                };
                out.push((name.clone(), target));
            }
            out
        }
        JobRequest::Export { label, target } => vec![(label.clone(), target.clone())],
    };
    if targets.is_empty() {
        return Err(BuildJobFail::Error(
            "project has no [targets.<name>] build targets".to_owned(),
        ));
    }
    let total = targets.len().max(1) as i32;
    let mut results: Vec<(String, BuildResult)> = Vec::new();
    for (index, (_name, target)) in targets.iter().enumerate() {
        let base = (index as i32 * 70) / total;
        send_progress(
            &sender,
            token,
            &format!(
                "Building {} \u{2026}",
                crate::display::target_name(target.format)
            ),
            base + 5,
        );
        let options = BuildOptions {
            fs: &NativeFs,
            project_root: &root,
            allow_errors,
            renumber: false,
        };
        match build::run(&mut project, target, &options) {
            Ok(result) => {
                send_progress(
                    &sender,
                    token,
                    &format!(
                        "Built {} into {} ({} file(s))",
                        crate::display::target_name(result.format),
                        result.output_dir,
                        result.files.len()
                    ),
                    base + (70 / total),
                );
                for note in &result.notes {
                    send_progress(
                        &sender,
                        token,
                        &format!("note: {note}"),
                        base + (70 / total),
                    );
                }
                if !result.migrations.is_empty() {
                    send_progress(
                        &sender,
                        token,
                        &format!(
                            "Generated {} migration script(s) under {}/migrations",
                            result.migrations.len(),
                            result.output_dir.trim_end_matches('/')
                        ),
                        base + (70 / total),
                    );
                }
                let result_label = if is_export_request {
                    "export".to_owned()
                } else {
                    crate::display::target_name(target.format).to_owned()
                };
                results.push((result_label, result));
            }
            Err(error) => return Err(build_error_failure(error)),
        }
    }
    send_progress(&sender, token, "Saving project", 95);
    Ok(BuildJobOk { results, project })
}

impl App {
    pub(crate) fn start_import_job(
        &mut self,
        ui: &mut Ui<Msg>,
        request: ImportRequest,
    ) -> Option<u64> {
        if self.build_state.active_token.is_some() {
            status::set_message(
                ui,
                self.status,
                "Another build or import is already running",
            );
            return None;
        }
        let token = self.build_state.next_token;
        self.build_state.next_token += 1;
        self.build_state.active_token = Some(token);
        let sender = ui.sender();
        let request_for_task = request.clone();
        ui.spawn(async move {
            let result = run_import_job(request_for_task, sender, token);
            Msg::Work(WorkMsg::ImportFinished { token, result })
        });
        Some(token)
    }

    pub(crate) fn start_build_request(
        &mut self,
        ui: &mut Ui<Msg>,
        request: JobRequest,
        allow_errors: bool,
        is_export: bool,
    ) -> Option<u64> {
        let committed = self.commit_focused_edit(ui);
        if self.block_save_if_invalid(ui) || !committed {
            return None;
        }
        if self.build_state.active_token.is_some() {
            status::set_message(
                ui,
                self.status,
                "Another build or import is already running",
            );
            return None;
        }
        let Some(open) = self.open.as_ref() else {
            status::set_message(ui, self.status, "No project open");
            return None;
        };
        let project = (*open.project).clone();
        let root = open.path.to_string_lossy().into_owned();
        let token = self.build_state.next_token;
        self.build_state.next_token += 1;
        self.build_state.active_token = Some(token);
        self.build_state.active_request = Some((request.clone(), is_export));
        let names = request.names();
        let sender = ui.sender();
        self.log_output(
            ui,
            format!("Building {} target(s)\u{2026}", names.len().max(1)),
        );
        ui.spawn(async move {
            let result = run_build_job(project, root, request, allow_errors, sender, token);
            Msg::Work(WorkMsg::BuildFinished {
                token,
                names,
                result,
            })
        });
        Some(token)
    }

    pub(crate) fn start_build_target(&mut self, ui: &mut Ui<Msg>, name: &str) {
        let request = JobRequest::Targets(vec![name.to_owned()]);
        self.start_build_request(ui, request, false, false);
    }

    pub(crate) fn start_build_all(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            status::set_message(ui, self.status, "No project open");
            return;
        };
        let names = ordered_target_names(&open.project.manifest.targets);
        if names.is_empty() {
            status::set_message(ui, self.status, "Project has no build targets");
            return;
        }
        self.start_build_request(ui, JobRequest::Targets(names), false, false);
    }

    pub(crate) fn handle_build_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::JobProgress { token, line, done } => {
                if !line.is_empty() {
                    self.log_output(ui, line.clone());
                }
                if let Some(dialog) = self.import_dialog.as_mut()
                    && dialog.job_token == Some(token)
                {
                    ui[dialog.progress].set_position(done);
                    ui[dialog.status_label].set_caption(line.clone());
                }
                if let Some(dialog) = self.export_dialog.as_mut()
                    && dialog.job_token == Some(token)
                {
                    ui[dialog.progress].set_position(done);
                    ui[dialog.status_label].set_caption(line);
                }
            }
            WorkMsg::BuildFinished {
                token,
                names,
                result,
            } => self.finish_build_job(ui, token, names, result),
            WorkMsg::BuildOverrideResult(result) => {
                let Some((request, is_export)) = self.build_state.pending_override.take() else {
                    return;
                };
                if result == ModalResult::Yes || result == ModalResult::Ok {
                    if let Some(token) = self.start_build_request(ui, request, true, is_export)
                        && is_export
                        && let Some(dialog) = self.export_dialog.as_mut()
                    {
                        dialog.running = true;
                        dialog.job_token = Some(token);
                        dialog.last_error.clear();
                        ui[dialog.ok].set_enabled(false);
                        ui[dialog.progress].set_position(5);
                        ui[dialog.status_label].set_caption(
                            "Retrying export with validation errors allowed\u{2026}".to_owned(),
                        );
                    }
                } else {
                    self.finish_override_cancelled(ui, is_export);
                }
            }
            _ => {}
        }
    }

    fn finish_override_cancelled(&mut self, ui: &mut Ui<Msg>, is_export: bool) {
        self.log_output(ui, "Build cancelled: validation errors".to_owned());
        status::set_message(ui, self.status, "Build cancelled");
        if is_export && let Some(dialog) = self.export_dialog.as_mut() {
            dialog.running = false;
            dialog.job_token = None;
            ui[dialog.status_label]
                .set_caption("Cancelled: validation errors block the export.".to_owned());
            ui[dialog.ok].set_enabled(true);
        }
    }

    fn finish_build_job(
        &mut self,
        ui: &mut Ui<Msg>,
        token: u64,
        names: Vec<String>,
        result: Result<BuildJobOk, BuildJobFail>,
    ) {
        if self.build_state.active_token != Some(token) {
            return;
        }
        self.build_state.active_token = None;
        let active = self.build_state.active_request.take();
        let is_export = active.as_ref().is_some_and(|(_, is_export)| *is_export)
            || self
                .export_dialog
                .as_ref()
                .is_some_and(|dialog| dialog.job_token == Some(token));
        match result {
            Ok(job) => {
                let labels: Vec<String> = names
                    .iter()
                    .map(|name| {
                        job.project
                            .manifest
                            .targets
                            .get(name)
                            .map(|target| crate::display::target_name(target.format).to_owned())
                            .unwrap_or_else(|| name.clone())
                    })
                    .collect();
                if self.open.is_some() {
                    let updated = job.project;
                    let _ = self.edit_project(|project, _| {
                        *project = updated;
                    });
                }
                if is_export && let Some(dialog) = self.export_dialog.take() {
                    ui.close(dialog.form);
                }
                let content = if job.results.len() == 1 {
                    let (label, result) = &job.results[0];
                    content_from_build(label, result)
                } else {
                    content_from_build_all(&job.results)
                };
                open_loss_report(self, ui, content);
                let label = if labels.len() == 1 {
                    format!("Built target `{}`", labels[0])
                } else {
                    format!("Built {} targets", labels.len())
                };
                self.log_output(ui, label.clone());
                status::set_message(ui, self.status, "Build complete");
                self.refresh_commands(ui);
                self.refresh_window_menu(ui);
            }
            Err(BuildJobFail::Validation(summary)) => {
                if let Some((request, is_export)) = active {
                    self.build_state.pending_override = Some((request, is_export));
                }
                if let Some(dialog) = self.export_dialog.as_mut()
                    && dialog.job_token == Some(token)
                {
                    ui[dialog.status_label].set_caption(format!("Validation: {}", summary));
                }
                let labels: Vec<String> = names
                    .iter()
                    .map(|name| {
                        self.open
                            .as_ref()
                            .and_then(|open| open.project.manifest.targets.get(name))
                            .map(|target| crate::display::target_name(target.format).to_owned())
                            .unwrap_or_else(|| name.clone())
                    })
                    .collect();
                let text = validation_prompt_text(&labels, &summary);
                self.log_output(ui, format!("Build blocked: {}", summary));
                status::set_message(ui, self.status, "Build blocked: validation errors");
                crate::dialogs::build::show_build_blocked_dialog(ui, self.form, &text);
            }
            Err(BuildJobFail::Error(error)) => {
                self.log_output(ui, format!("Build failed: {error}"));
                status::set_message(ui, self.status, "Build failed");
                if is_export && let Some(dialog) = self.export_dialog.as_mut() {
                    dialog.running = false;
                    dialog.job_token = None;
                    ui[dialog.status_label].set_caption("Export failed. See Output for details.");
                    ui[dialog.ok].set_enabled(true);
                } else {
                    ui.message_box(
                        self.form,
                        "The build could not be completed.\n\nSee Output for details, then try again.",
                        "Build",
                        MessageIcon::Error,
                        MessageButtons::Ok,
                        |_| Msg::Work(WorkMsg::BuildOverrideResult(ModalResult::Cancel)),
                    );
                }
            }
        }
    }

    pub(crate) fn handle_import_finished(
        &mut self,
        ui: &mut Ui<Msg>,
        token: u64,
        result: Result<ImportJobOk, String>,
    ) {
        let dialog_matches = self
            .import_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.job_token == Some(token));
        if !dialog_matches && self.build_state.active_token != Some(token) {
            return;
        }
        if let Some(dialog) = self.import_dialog.as_mut()
            && dialog.job_token == Some(token)
        {
            dialog.job_token = None;
        }
        match result {
            Ok(job) => {
                let dialog = self.import_dialog.take();
                if let Some(dialog) = dialog {
                    ui.close(dialog.form);
                }
                self.build_state.active_token = None;
                let plural = |count: usize| if count == 1 { "" } else { "s" };
                let summary = format!(
                    "imported {} data set{}; skipped {} file{}",
                    job.imported,
                    plural(job.imported),
                    job.skipped,
                    plural(job.skipped)
                );
                self.log_output(ui, summary.clone());
                for note in &job.notes {
                    self.log_output(ui, note.clone());
                }
                let mut content =
                    LossContent::new(job.losses, format!("Import (preset {})", job.preset));
                let mut notes = job.notes.clone();
                notes.insert(0, summary);
                if job.applied_to_open {
                    let message = "Applied the import to the open project and reloaded it from disk; undo history was cleared.".to_owned();
                    self.log_output(ui, message.clone());
                    notes.push(message);
                    self.project_undo = eostudio_core::edit::UndoStack::new();
                }
                content.notes = notes;
                self.pending_loss_after_open = Some(content);
                self.finish_open_project(ui, *job.open);
            }
            Err(error) => {
                self.build_state.active_token = None;
                if let Some(dialog) = self.import_dialog.as_mut() {
                    dialog.running = false;
                    dialog.job_token = None;
                    dialog.last_error = error.clone();
                    ui[dialog.progress].set_position(0);
                    crate::dialogs::import::update_dialog(ui, dialog);
                }
                self.log_output(ui, format!("Import failed: {error}"));
                status::set_message(ui, self.status, "Import failed");
            }
        }
    }

    /// Handles Build menu commands and the Build dialog result.
    pub(crate) fn handle_build_dialog_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::BuildSelect(row) => {
                if let Some(dialog) = self.build_dialog.as_mut() {
                    dialog.selected = row;
                }
            }
            WorkMsg::BuildStart => {
                let Some(dialog) = self.build_dialog.take() else {
                    return;
                };
                ui.close(dialog.form);
                if let Some(name) = dialog.selected_name() {
                    self.start_build_target(ui, &name);
                }
            }
            WorkMsg::BuildStartAll => {
                let Some(dialog) = self.build_dialog.take() else {
                    return;
                };
                ui.close(dialog.form);
                self.start_build_all(ui);
            }
            WorkMsg::BuildResult(result) => {
                let _ = result;
                if let Some(dialog) = self.build_dialog.take() {
                    ui.close(dialog.form);
                }
            }
            _ => {}
        }
    }

    /// Starts an export from the Export dialog's current state and updates the
    /// dialog's progress handles.
    pub(crate) fn start_export_from_dialog(&mut self, ui: &mut Ui<Msg>) {
        let committed = self.commit_focused_edit(ui);
        if self.block_save_if_invalid(ui) || !committed {
            return;
        }
        let Some(dialog) = self.export_dialog.as_ref() else {
            return;
        };
        if dialog.running {
            return;
        }
        if self.open.is_none() {
            status::set_message(ui, self.status, "No project open");
            return;
        }
        let output = dialog.output.trim();
        if output.is_empty() {
            if let Some(dialog) = self.export_dialog.as_mut() {
                dialog.running = false;
                ui[dialog.status_label].set_caption("Choose an output folder.".to_owned());
                ui[dialog.ok].set_enabled(true);
            }
            return;
        }
        let format = ExportFormat::from_index(dialog.format_index);
        let id_policy = if dialog.id_policy_index == 0 {
            eostudio_core::idlock::IdPolicy::Stable
        } else {
            eostudio_core::idlock::IdPolicy::Compact
        };
        let target = Target {
            format: format.target_format(),
            output: output.to_owned(),
            id_policy,
            server_schema: None,
            engines: Vec::new(),
        };
        if let Some(dialog) = self.export_dialog.as_mut() {
            dialog.running = true;
            dialog.last_error.clear();
            ui[dialog.ok].set_enabled(false);
            ui[dialog.progress].set_position(5);
            ui[dialog.status_label].set_caption("Starting export\u{2026}".to_owned());
        }
        let request = JobRequest::Export {
            label: "export".to_owned(),
            target,
        };
        if let Some(token) = self.start_build_request(ui, request, false, true) {
            if let Some(dialog) = self.export_dialog.as_mut() {
                dialog.job_token = Some(token);
            }
        } else if let Some(dialog) = self.export_dialog.as_mut() {
            dialog.running = false;
            ui[dialog.ok].set_enabled(true);
        }
    }
}

fn validation_prompt_text(names: &[String], summary: &ValidationSummary) -> String {
    let mut text = format!(
        "Validation reported {} error(s), {} warning(s), {} info.\n",
        summary.errors, summary.warnings, summary.info
    );
    if !names.is_empty() {
        text.push_str(&format!("Target(s): {}.\n", names.join(", ")));
    }
    let errors: Vec<_> = summary
        .problems
        .iter()
        .filter(|problem| problem.severity == eostudio_core::validate::Severity::Error)
        .collect();
    for problem in errors.iter().take(6) {
        text.push_str(&format!("- {}: {}\n", problem.location, problem.message));
    }
    if errors.len() > 6 {
        text.push_str(&format!(
            "\u{2026} and {} more error(s).\n",
            errors.len() - 6
        ));
    }
    text.trim_end().to_owned()
}
