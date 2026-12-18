//! Build/Import/Export background jobs, progress in Output, validation
//! override prompting and opening loss reports (M11 C, DESIGN.md §6.9).

use std::collections::BTreeSet;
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
use eostudio_formats::client::ClientFile;
use eostudio_formats::deep::DeepFile;
use eostudio_formats::eoserv::EoservFile;
use eostudio_formats::loss::LossReport;
use eostudio_formats::survey::InputFile;
use eostudio_formats::vanilla::VanillaFile;
use eostudio_formats::{ConflictPolicy, client, codec, deep, eoserv, vanilla};

use crate::app::{App, OpenProject};
use crate::dialogs::messages::{
    BuildJobFail, BuildJobOk, ExportFormat, ImportFormat, ImportJobOk, LossContent, WorkMsg,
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

/// Which preset an import runs with.
#[derive(Debug, Clone)]
pub enum ImportPreset {
    Preset(String),
    Detect,
}

/// Parameters for one background import.
#[derive(Debug, Clone)]
pub struct ImportRequest {
    pub format: ImportFormat,
    pub source: PathBuf,
    pub target: PathBuf,
    pub preset: ImportPreset,
    pub policy: ConflictPolicy,
    /// True when importing into the already-open project (saved + reloaded).
    pub applied_to_open: bool,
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

fn read_directory(root: &Path) -> Result<Vec<InputFile>, String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<InputFile>) -> Result<(), String> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|error| format!("reading directory {}: {error}", dir.display()))?
            .map(|entry| {
                entry
                    .map(|entry| entry.path())
                    .map_err(|error| format!("reading directory {}: {error}", dir.display()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        entries.sort();
        for path in entries {
            let metadata = std::fs::metadata(&path)
                .map_err(|error| format!("reading metadata of {}: {error}", path.display()))?;
            if metadata.is_dir() {
                walk(root, &path, out)?;
            } else if metadata.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map_err(|_| format!("{} is not under {}", path.display(), root.display()))?;
                let relative = relative
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                let bytes = std::fs::read(&path)
                    .map_err(|error| format!("reading {}: {error}", path.display()))?;
                out.push(InputFile {
                    path: relative,
                    bytes,
                });
            }
        }
        Ok(())
    }
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    let mut files = Vec::new();
    walk(root, root, &mut files)?;
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(files)
}

fn directory_is_empty(path: &Path) -> Result<bool, String> {
    let mut entries = std::fs::read_dir(path)
        .map_err(|error| format!("reading directory {}: {error}", path.display()))?;
    Ok(entries.next().is_none())
}

fn detect_vanilla_preset(files: &[InputFile]) -> Result<(String, Vec<String>), String> {
    let mut common: Option<BTreeSet<String>> = None;
    let mut checked = 0usize;
    let mut failures = Vec::new();
    for file in files {
        let path = file.path.replace('\\', "/");
        let Some(rest) = path.strip_prefix("pub/") else {
            continue;
        };
        if rest.contains('/') {
            continue;
        }
        let Some(table) = vanilla::table_for_path(rest) else {
            continue;
        };
        checked += 1;
        let mut matched = BTreeSet::new();
        let mut errors = Vec::new();
        for preset in presets::preset_names() {
            let Some(schema) = presets::load_table(preset, table) else {
                errors.push(format!("{preset}: no schema for table `{table}`"));
                continue;
            };
            match codec::decode(&schema, vanilla::VANILLA_LAYOUT, &file.bytes) {
                Ok(_) => {
                    matched.insert((*preset).to_owned());
                }
                Err(error) => errors.push(format!("{preset}: {error}")),
            }
        }
        if matched.is_empty() {
            failures.push(format!("{}: {}", path, errors.join("; ")));
        }
        common = Some(match common {
            None => matched,
            Some(previous) => previous.intersection(&matched).cloned().collect(),
        });
    }
    if checked == 0 {
        return Err("no Vanilla pub files found to detect a preset".to_owned());
    }
    let candidates = common.unwrap_or_default();
    if candidates.is_empty() {
        let detail = if failures.is_empty() {
            String::new()
        } else {
            format!(": {}", failures.join("; "))
        };
        return Err(format!(
            "no schema preset parses the Vanilla pub files cleanly{detail}"
        ));
    }
    let mut notes = Vec::new();
    let preset = if candidates.len() > 1 && candidates.contains(presets::DEFAULT_PRESET) {
        let names = candidates.iter().cloned().collect::<Vec<_>>().join(", ");
        notes.push(format!(
            "presets {names} all parse the pub files; using {}",
            presets::DEFAULT_PRESET
        ));
        presets::DEFAULT_PRESET.to_owned()
    } else {
        candidates
            .into_iter()
            .next()
            .unwrap_or_else(|| presets::DEFAULT_PRESET.to_owned())
    };
    Ok((preset, notes))
}

fn counts_note(counts: &std::collections::BTreeMap<String, usize>) -> String {
    let counts = counts
        .iter()
        .map(|(table, count)| format!("{table}={count}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("counts: {counts}")
}

fn send_progress(sender: &bevel::Sender<Msg>, token: u64, line: &str, done: i32) {
    sender.send(Msg::Work(WorkMsg::JobProgress {
        token,
        line: line.to_owned(),
        done: done.clamp(0, 100),
    }));
}

fn run_import_job(
    request: ImportRequest,
    sender: bevel::Sender<Msg>,
    token: u64,
) -> Result<ImportJobOk, String> {
    send_progress(
        &sender,
        token,
        &format!(
            "Importing {} data from {}",
            request.format.label(),
            request.source.display()
        ),
        5,
    );
    let files = read_directory(&request.source)?;
    send_progress(
        &sender,
        token,
        &format!("Read {} source file(s)", files.len()),
        15,
    );
    let mut notes = Vec::new();
    let preset = match &request.preset {
        ImportPreset::Preset(preset) => preset.clone(),
        ImportPreset::Detect => match request.format {
            ImportFormat::VanillaServer => {
                let (preset, detect_notes) = detect_vanilla_preset(&files)?;
                for note in &detect_notes {
                    send_progress(&sender, token, note, 20);
                    notes.push(note.clone());
                }
                preset
            }
            ImportFormat::Deep => {
                let deep_files: Vec<DeepFile> = files
                    .iter()
                    .map(|file| DeepFile {
                        path: file.path.clone(),
                        bytes: file.bytes.clone(),
                    })
                    .collect();
                let detection = deep::detect(&deep_files).map_err(|error| error.to_string())?;
                for note in &detection.notes {
                    send_progress(&sender, token, note, 20);
                    notes.push(note.clone());
                }
                detection.preset
            }
            _ => {
                return Err(format!(
                    "schema detection is not available for {} imports",
                    request.format.label()
                ));
            }
        },
    };
    if !presets::preset_names().contains(&preset.as_str()) {
        return Err(format!("unknown schema preset `{preset}`"));
    }
    send_progress(&sender, token, &format!("Using schema preset {preset}"), 25);

    let target = absolute_path(&request.target);
    let mut created = false;
    if target.exists() {
        if !target.is_dir() {
            return Err(format!("{} is not a folder", target.display()));
        }
        if directory_is_empty(&target)? {
            created = true;
        } else if !target.join("eostudio.toml").exists() {
            return Err(format!(
                "{} is not empty and is not an EO Studio project",
                target.display()
            ));
        }
    } else if request.applied_to_open {
        return Err(format!(
            "the open project folder {} no longer exists",
            target.display()
        ));
    } else {
        created = true;
    }
    if created {
        let name = target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "Imported Project".to_owned());
        let manifest = Manifest::new(name, preset.clone());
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
                send_progress(&sender, token, &warning, 30);
                notes.push(warning);
            }
            Ok(None) => {}
            Err(error) => {
                let warning = format!("git init failed: {error}");
                send_progress(&sender, token, &warning, 30);
                notes.push(warning);
            }
        }
    }
    let root = target.to_string_lossy().into_owned();
    let mut project =
        Project::load(&NativeFs, &root).map_err(|error| format!("loading project: {error}"))?;
    send_progress(&sender, token, "Importing records", 40);

    let source_display = request.source.display().to_string();
    let losses = match request.format {
        ImportFormat::VanillaServer => {
            let vanilla_files: Vec<VanillaFile> = files
                .iter()
                .map(|file| VanillaFile {
                    path: file.path.clone(),
                    bytes: file.bytes.clone(),
                })
                .collect();
            let report = vanilla::import_with_policy(&vanilla_files, &mut project, request.policy)
                .map_err(|error| format!("importing Vanilla server: {error}"))?;
            notes.push(counts_note(&report.counts));
            notes.push(report.conflicts.note(request.policy));
            if !report.passthrough.is_empty() {
                notes.push(format!("passthrough files: {}", report.passthrough.len()));
            }
            for dangling in &report.dangling_refs {
                notes.push(format!(
                    "dangling {}[{}].{} -> id {}",
                    dangling.table, dangling.key, dangling.path, dangling.id
                ));
            }
            for warning in &report.warnings {
                notes.push(format!("warning: {warning}"));
            }
            LossReport::new("import", source_display, "project")
        }
        ImportFormat::VanillaClient => {
            let client_files: Vec<ClientFile> = files
                .iter()
                .map(|file| ClientFile {
                    path: file.path.clone(),
                    bytes: file.bytes.clone(),
                })
                .collect();
            let report = client::import_with_policy(&client_files, &mut project, request.policy)
                .map_err(|error| format!("importing Vanilla client: {error}"))?;
            notes.push(counts_note(&report.counts));
            notes.push(report.conflicts.note(request.policy));
            if !report.passthrough.is_empty() {
                notes.push(format!("passthrough files: {}", report.passthrough.len()));
            }
            for skipped in &report.skipped {
                notes.push(format!("skipped {} ({})", skipped.path, skipped.reason));
            }
            for warning in &report.warnings {
                notes.push(format!("warning: {warning}"));
            }
            LossReport::new("import", source_display, "project")
        }
        ImportFormat::Eoserv => {
            let eoserv_files: Vec<EoservFile> = files
                .iter()
                .map(|file| EoservFile {
                    path: file.path.clone(),
                    bytes: file.bytes.clone(),
                })
                .collect();
            let report = eoserv::import_with_policy(&eoserv_files, &mut project, request.policy)
                .map_err(|error| format!("importing EOSERV: {error}"))?;
            notes.push(counts_note(&report.counts));
            notes.push(report.conflicts.note(request.policy));
            for warning in &report.warnings {
                notes.push(format!("warning: {warning}"));
            }
            report.losses
        }
        ImportFormat::Deep => {
            let deep_files: Vec<DeepFile> = files
                .iter()
                .map(|file| DeepFile {
                    path: file.path.clone(),
                    bytes: file.bytes.clone(),
                })
                .collect();
            let report = deep::import_with_policy(&deep_files, &mut project, request.policy)
                .map_err(|error| format!("importing Deep: {error}"))?;
            notes.push(counts_note(&report.counts));
            notes.push(report.conflicts.note(request.policy));
            for warning in &report.warnings {
                notes.push(format!("warning: {warning}"));
            }
            report.losses
        }
    };
    send_progress(&sender, token, "Saving project", 75);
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
        format: request.format,
        preset,
        losses,
        notes,
        applied_to_open: request.applied_to_open,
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
                "Building {} ...",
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
                results.push((
                    crate::display::target_name(target.format).to_owned(),
                    result,
                ));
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
        let source = request.source.clone();
        if let Some(parent) = source.parent().filter(|parent| parent.is_dir()) {
            let parent = parent.to_string_lossy().into_owned();
            if self.settings.default_import_folder != parent {
                self.settings.default_import_folder = parent;
                self.save_settings(ui);
            }
        }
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
        self.log_output(ui, format!("Building {} target(s)...", names.len().max(1)));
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
                            "Retrying export with validation errors allowed...".to_owned(),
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
                for note in &job.notes {
                    self.log_output(ui, note.clone());
                }
                let mut content = LossContent::new(
                    job.losses,
                    format!("Import {} (preset {})", job.format.label(), job.preset),
                );
                let mut notes = job.notes.clone();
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
                    dialog.last_error = error.clone();
                    ui[dialog.progress].set_position(0);
                    let message = if error.contains("offset") {
                        format!("Import failed: {error}")
                    } else {
                        format!("Import failed. {error}")
                    };
                    ui[dialog.status_label].set_caption(message);
                    crate::dialogs::import::update_dialog(ui, dialog);
                    if !dialog.last_error.is_empty() {
                        // Keep the failure message until the user changes an input.
                        if let Some(dialog) = self.import_dialog.as_ref() {
                            ui[dialog.status_label]
                                .set_caption(format!("Import failed: {}", dialog.last_error));
                        }
                    }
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
            ui[dialog.status_label].set_caption("Starting export...".to_owned());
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
        text.push_str(&format!("... and {} more error(s).\n", errors.len() - 6));
    }
    text.trim_end().to_owned()
}
