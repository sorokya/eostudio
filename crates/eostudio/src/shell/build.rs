//! Build/Import/Export background jobs, progress in Output, validation
//! override prompting and opening loss reports (M11 C, DESIGN.md §6.9).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevel::{MessageButtons, MessageIcon, ModalResult, Ui};
use eostudio_core::index::RefIndex;
use eostudio_core::project::{
    DirEntry, Fs, FsError, Manifest, NativeFs, OutsideOutput, Project, Target, TargetFormat,
    check_project_output, create_project_files, ordered_target_names, output_folder_key,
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
use crate::documents::DocKey;
use crate::import_report::{ImportSkippedItem, build_import_summary};
use crate::loss_doc::{content_from_build, content_from_build_all, open_loss_report};
use crate::msg::{Msg, StatusMsg};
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
    /// The skipped listed files with their plain reasons, for the report.
    pub skipped_files: Vec<ImportSkippedItem>,
    /// Files the folder scan skipped because EO Studio doesn't edit them.
    pub not_imported: usize,
}

/// The result of the last build of one target in this session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetBuildStatus {
    /// Clock time the build finished (plain 12-hour time).
    pub time: String,
    /// Plain result text such as `Built`, `Blocked` or `Failed`.
    pub outcome: String,
}

/// A build request waiting for the user to allow an output folder outside the
/// project.
#[derive(Debug, Clone)]
pub struct PendingOutsideBuild {
    pub request: JobRequest,
    pub allow_errors: bool,
    pub is_export: bool,
    pub approvals: Vec<(String, String)>,
}

/// App-side state of the background build/import/export workflows.
#[derive(Debug, Default)]
pub struct BuildState {
    pub next_token: u64,
    pub active_request: Option<(JobRequest, bool)>,
    pub pending_override: Option<(JobRequest, bool)>,
    pub pending_outside: Option<PendingOutsideBuild>,
    pub outside_form: Option<bevel::FormId>,
    pub active_token: Option<u64>,
    /// Open-project generation a build/export job belongs to (None for imports).
    pub active_generation: Option<u64>,
    /// Cancel flag shared with the running build/export job.
    pub active_cancel: Option<Arc<AtomicBool>>,
    pub last_opened_folder: Option<String>,
    /// Errors and warnings reported by the last finished build, for the Output badge.
    pub output_counts: Option<(usize, usize)>,
    /// The last build/import report, kept for the Report link in the status bar.
    pub last_report: Option<LossContent>,
    /// The folder of the last finished build, for the Folder link in the status bar.
    pub last_output_folder: Option<String>,
    /// Last build result per manifest target name in this project session.
    pub target_results: BTreeMap<String, TargetBuildStatus>,
    /// Incremented whenever `target_results` changes, for change detection.
    pub target_results_revision: u64,
}

impl BuildState {
    pub fn new() -> Self {
        Self {
            next_token: 1,
            ..Self::default()
        }
    }

    /// Detaches any build/export job tied to the previous open project, so
    /// its result is dropped when it arrives.
    pub(crate) fn project_changed(&mut self) {
        self.output_counts = None;
        self.last_report = None;
        self.last_output_folder = None;
        self.target_results.clear();
        self.target_results_revision = self.target_results_revision.wrapping_add(1);
        if self.active_generation.is_some() {
            if let Some(cancel) = self.active_cancel.as_ref() {
                cancel.store(true, Ordering::Relaxed);
            }
            self.active_token = None;
            self.active_request = None;
            self.pending_override = None;
            self.active_generation = None;
            self.active_cancel = None;
        }
        self.pending_outside = None;
        self.outside_form = None;
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.active_cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    fn record_target_results(&mut self, names: &[String], outcome: impl Fn(&str) -> String) {
        let outcomes: Vec<String> = names.iter().map(|name| outcome(name)).collect();
        self.record_target_outcomes(names, &outcomes);
    }

    fn record_target_outcomes(&mut self, names: &[String], outcomes: &[String]) {
        let time = build_clock_time();
        let mut changed = false;
        for (name, outcome) in names.iter().zip(outcomes.iter()) {
            let entry = TargetBuildStatus {
                time: time.clone(),
                outcome: outcome.clone(),
            };
            if self.target_results.get(name) != Some(&entry) {
                changed = true;
            }
            self.target_results.insert(name.clone(), entry);
        }
        if changed {
            self.target_results_revision = self.target_results_revision.wrapping_add(1);
        }
    }
}

fn build_clock_time() -> String {
    let now = bevel::Time::now();
    format!("{:02}:{:02}:{:02}", now.hour, now.minute, now.second)
}

fn built_outcome(changed_files: usize) -> String {
    if changed_files == 0 {
        "Built, no changes".to_owned()
    } else {
        format!("Built, {} changed", files_phrase(changed_files))
    }
}

fn blocked_outcome(errors: usize) -> String {
    if errors == 1 {
        "Blocked by 1 error".to_owned()
    } else {
        format!("Blocked by {errors} errors")
    }
}

/// Outcomes for targets in request order: completed ones use their real result,
/// the failing target gets `failure`, and targets after it are "Not reached".
fn build_outcomes(
    names: &[String],
    results: &[(String, BuildResult)],
    failed: Option<&str>,
    failure: &str,
) -> Vec<String> {
    let failed_index = failed
        .and_then(|failed| names.iter().position(|name| name == failed))
        .unwrap_or(results.len());
    names
        .iter()
        .enumerate()
        .map(|(index, _name)| {
            if let Some((_, result)) = results.get(index) {
                built_outcome(result.changed_files)
            } else if index == failed_index {
                failure.to_owned()
            } else {
                "Not reached".to_owned()
            }
        })
        .collect()
}

/// Filesystem passed to the background build: refuses writes once canceled
/// and remembers what it overwrote so a canceled export leaves no partial
/// output behind.
struct JobFs {
    inner: NativeFs,
    cancel: Arc<AtomicBool>,
    backups: Mutex<BTreeMap<String, Option<Vec<u8>>>>,
    created_dirs: Mutex<Vec<String>>,
}

impl JobFs {
    fn new(cancel: Arc<AtomicBool>) -> Self {
        Self {
            inner: NativeFs,
            cancel,
            backups: Mutex::new(BTreeMap::new()),
            created_dirs: Mutex::new(Vec::new()),
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn backup_path(&self, path: &str) -> Result<(), FsError> {
        let mut backups = self
            .backups
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if backups.contains_key(path) {
            return Ok(());
        }
        let original = if self.inner.exists(path)? {
            Some(self.inner.read(path)?)
        } else {
            None
        };
        backups.insert(path.to_owned(), original);
        Ok(())
    }

    fn cleanup(&self) {
        let backups = std::mem::take(
            &mut *self
                .backups
                .lock()
                .unwrap_or_else(|error| error.into_inner()),
        );
        for (path, original) in backups.into_iter().rev() {
            match original {
                Some(bytes) => {
                    let _ = self.inner.write(&path, &bytes);
                }
                None => {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        let mut dirs = std::mem::take(
            &mut *self
                .created_dirs
                .lock()
                .unwrap_or_else(|error| error.into_inner()),
        );
        dirs.sort_by_key(|path| std::cmp::Reverse(path.len()));
        dirs.dedup();
        for dir in dirs {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

impl Fs for JobFs {
    fn read(&self, path: &str) -> Result<Vec<u8>, FsError> {
        self.inner.read(path)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        if self.cancelled() {
            return Err(FsError::Other {
                path: path.to_owned(),
                message: "build canceled".to_owned(),
            });
        }
        self.backup_path(path)?;
        self.inner.write(path, bytes)
    }

    fn write_bulk(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
        if self.cancelled() {
            return Err(FsError::Other {
                path: path.to_owned(),
                message: "build canceled".to_owned(),
            });
        }
        self.backup_path(path)?;
        self.inner.write_bulk(path, bytes)
    }

    fn create_dir_all(&self, path: &str) -> Result<(), FsError> {
        if self.cancelled() {
            return Err(FsError::Other {
                path: path.to_owned(),
                message: "build canceled".to_owned(),
            });
        }
        let mut missing = Vec::new();
        let mut current = path;
        while !current.is_empty() && !self.inner.exists(current)? {
            missing.push(current.to_owned());
            match current.rsplit_once('/') {
                Some((parent, _)) if !parent.is_empty() => current = parent,
                _ => break,
            }
        }
        self.inner.create_dir_all(path)?;
        if !missing.is_empty() {
            let mut dirs = self
                .created_dirs
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            dirs.extend(missing);
        }
        Ok(())
    }

    fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &str) -> Result<bool, FsError> {
        self.inner.exists(path)
    }

    fn remove_file(&self, path: &str) -> Result<(), FsError> {
        if self.cancelled() {
            return Err(FsError::Other {
                path: path.to_owned(),
                message: "build canceled".to_owned(),
            });
        }
        self.backup_path(path)?;
        self.inner.remove_file(path)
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
    let target = if request.target.is_absolute() {
        request.target.clone()
    } else if request.create_project {
        crate::settings::default_project_parent()
            .map(|parent| parent.join(&request.target))
            .unwrap_or_else(|| absolute_path(&request.target))
    } else {
        absolute_path(&request.target)
    };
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
    if !report.link.is_empty() {
        notes.push(report.link.summary());
    }
    if !report.conflicts.is_empty() {
        notes.push(format!(
            "conflicts: {} added, {} replaced, {} kept",
            report.conflicts.added, report.conflicts.overwritten, report.conflicts.skipped
        ));
    }
    if request.skipped > 0 {
        notes.push(format!(
            "skipped {} unrecognized or untracked file(s)",
            request.skipped
        ));
    }
    if request.not_imported > 0 {
        let noun = if request.not_imported == 1 {
            "file"
        } else {
            "files"
        };
        let verb = if request.not_imported == 1 {
            "was"
        } else {
            "were"
        };
        notes.push(format!(
            "{} {noun} {verb} not imported because EO Studio doesn't edit them.",
            request.not_imported
        ));
    }
    for warning in &report.warnings {
        notes.push(format!("warning: {warning}"));
    }
    send_progress(&sender, token, "Saving project", 80);
    let saved = if created {
        project.save_bulk(&NativeFs, &root)
    } else {
        project.save(&NativeFs, &root)
    };
    saved.map_err(|error| format!("saving project: {error}"))?;
    send_progress(&sender, token, "Validating project", 90);
    let refs = RefIndex::build(&project);
    let start = Instant::now();
    let mut problems = validate::validate(&project, &refs);
    problems.extend(validate::validate_client_drawing_pictures(
        &project,
        |file, id| {
            project
                .gfx_load_image(&NativeFs, &root, file, id)
                .ok()
                .map(|image| (image.width, image.height))
        },
    ));
    let validate_ms = start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    let linkable = eostudio_core::link::linkable_summary(&project);
    let open = OpenProject {
        path: target,
        project: std::sync::Arc::new(project),
        refs: std::sync::Arc::new(refs),
        problems,
        linkable,
        load_ms: 0,
        validate_ms,
    };
    let mut skipped_items = request.skipped_files.clone();
    for skipped in &report.skipped {
        let name = skipped
            .path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&skipped.path)
            .to_owned();
        skipped_items.push(ImportSkippedItem {
            name,
            reason: skipped.reason.clone(),
        });
    }
    let summary = build_import_summary(
        &report.counts,
        &report.link,
        &report.conflicts,
        skipped_items,
        report.imported,
    );
    send_progress(&sender, token, "Import complete", 100);
    Ok(ImportJobOk {
        preset: request.preset,
        losses: report.losses,
        notes,
        applied_to_open: request.applied_to_open,
        imported: report.imported,
        skipped: request.skipped,
        summary,
        open: Box::new(open),
    })
}

fn build_error_failure(
    error: BuildError,
    results: Vec<(String, BuildResult)>,
    failed: Option<String>,
) -> BuildJobFail {
    match error {
        BuildError::Validation(summary) => BuildJobFail::Validation {
            summary,
            results,
            failed,
        },
        other => BuildJobFail::Error {
            message: other.to_string(),
            results,
            failed,
        },
    }
}

/// Whether a finished background job was really canceled. A late Cancel
/// after the job already produced an Ok result must not discard the export
/// (or delete output that replaced an earlier export).
fn outcome_cancelled(result: &Result<BuildJobOk, BuildJobFail>) -> bool {
    matches!(result, Err(BuildJobFail::Cancelled))
}

/// Per-project-root test delays for background build jobs, so parallel tests
/// cannot change one another's timing.
#[cfg(test)]
fn test_build_delays() -> &'static std::sync::Mutex<std::collections::BTreeMap<String, u64>> {
    static DELAYS: std::sync::OnceLock<std::sync::Mutex<std::collections::BTreeMap<String, u64>>> =
        std::sync::OnceLock::new();
    DELAYS.get_or_init(|| std::sync::Mutex::new(std::collections::BTreeMap::new()))
}

/// Test hook: delays background build jobs for `root` so tests can act while one runs.
#[cfg(test)]
pub(crate) fn set_test_build_delay_ms(root: &str, ms: u64) {
    let mut delays = test_build_delays()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if ms == 0 {
        delays.remove(root);
    } else {
        delays.insert(root.to_owned(), ms);
    }
}

#[cfg(test)]
fn test_build_delay_ms(root: &str) -> u64 {
    test_build_delays()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(root)
        .copied()
        .unwrap_or(0)
}

fn run_build_job(
    mut project: Project,
    root: String,
    request: JobRequest,
    allow_errors: bool,
    sender: bevel::Sender<Msg>,
    token: u64,
    cancel: Arc<AtomicBool>,
) -> Result<BuildJobOk, BuildJobFail> {
    #[cfg(test)]
    {
        let delay = test_build_delay_ms(&root);
        if delay > 0 {
            let until = Instant::now() + std::time::Duration::from_millis(delay);
            while Instant::now() < until {
                if cancel.load(Ordering::Relaxed) {
                    return Err(BuildJobFail::Cancelled);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    let base_lock = project.lock.clone();
    let base_manifest_files = project.manifest.files.clone();
    let job_fs = JobFs::new(cancel.clone());
    if cancel.load(Ordering::Relaxed) {
        job_fs.cleanup();
        return Err(BuildJobFail::Cancelled);
    }
    let is_export_request = matches!(&request, JobRequest::Export { .. });
    let targets: Vec<(String, Target)> = match &request {
        JobRequest::Targets(names) => {
            let mut out = Vec::new();
            for name in names {
                let Some(target) = project.manifest.targets.get(name).cloned() else {
                    return Err(BuildJobFail::Error {
                        message: format!("unknown build target `{name}`"),
                        results: Vec::new(),
                        failed: Some(name.clone()),
                    });
                };
                out.push((name.clone(), target));
            }
            out
        }
        JobRequest::Export { label, target } => vec![(label.clone(), target.clone())],
    };
    if targets.is_empty() {
        return Err(BuildJobFail::Error {
            message: "project has no [targets.<name>] build targets".to_owned(),
            results: Vec::new(),
            failed: None,
        });
    }
    let total = targets.len().max(1) as i32;
    let mut results: Vec<(String, BuildResult)> = Vec::new();
    for (index, (name, target)) in targets.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            job_fs.cleanup();
            return Err(BuildJobFail::Cancelled);
        }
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
            fs: &job_fs,
            project_root: &root,
            allow_errors,
            renumber: false,
        };
        match build::run_export(&mut project, target, &options) {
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
            Err(error) => {
                job_fs.cleanup();
                if cancel.load(Ordering::Relaxed) {
                    return Err(BuildJobFail::Cancelled);
                }
                return Err(build_error_failure(error, results, Some(name.clone())));
            }
        }
    }
    if cancel.load(Ordering::Relaxed) {
        job_fs.cleanup();
        return Err(BuildJobFail::Cancelled);
    }
    Ok(BuildJobOk {
        results,
        project,
        base_lock,
        base_manifest_files,
    })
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
        crate::editor::grid_ops::finish_pending_row(self, ui);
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
        let target_formats: Vec<TargetFormat> = match &request {
            JobRequest::Targets(names) => names
                .iter()
                .filter_map(|name| open.project.manifest.targets.get(name).map(|t| t.format))
                .collect(),
            JobRequest::Export { target, .. } => vec![target.format],
        };
        let blocking: Vec<(String, String)> = {
            let mut out = Vec::new();
            let mut seen = BTreeSet::new();
            for format in target_formats {
                for file in open.project.broken_files_needed_for(format) {
                    let name = crate::display::changed_path_title(Some(&open.project), &file.path);
                    let reason = file.reason();
                    if seen.insert((name.clone(), reason.clone())) {
                        out.push((name, reason));
                    }
                }
            }
            out
        };
        if !blocking.is_empty() {
            let names: Vec<String> = blocking
                .iter()
                .map(|(name, reason)| format!("{name} ({reason})"))
                .collect();
            let noun = if names.len() == 1 { "file" } else { "files" };
            let message = format!(
                "Can't build because {} project {noun} can't be read: {}",
                names.len(),
                names.join(", ")
            );
            self.log_output(ui, message.clone());
            status::set_message(ui, self.status, "Build blocked by a broken file");
            if is_export {
                if let Some(dialog) = self.export_dialog.as_mut() {
                    dialog.running = false;
                    dialog.job_token = None;
                    dialog.last_error = message.clone();
                    ui[dialog.status_label].set_caption(message.clone());
                    ui[dialog.ok].set_enabled(true);
                }
            } else {
                ui.message_dialog(
                    self.form,
                    &message,
                    "Build",
                    MessageIcon::Error,
                    MessageButtons::Ok,
                    |_| Msg::Work(WorkMsg::BuildOverrideResult(ModalResult::Cancel)),
                );
            }
            return None;
        }
        let mut outside: Vec<OutsideOutput> = Vec::new();
        let mut approvals: Vec<(String, String)> = Vec::new();
        let mut refused: Option<String> = None;
        {
            let project_root = open.path.to_string_lossy().into_owned();
            let project_key = crate::settings::Settings::project_key(&open.path);
            let mut seen = BTreeSet::new();
            let targets: Vec<(String, &Target)> = match &request {
                JobRequest::Targets(names) => names
                    .iter()
                    .filter_map(|name| {
                        open.project
                            .manifest
                            .targets
                            .get(name)
                            .map(|target| (name.clone(), target))
                    })
                    .collect(),
                JobRequest::Export { label, target } => vec![(label.clone(), target)],
            };
            for (_name, target) in targets {
                match check_project_output(&open.project, &project_root, &target.output) {
                    Err(error) => {
                        refused = Some(error.message().to_owned());
                        break;
                    }
                    Ok(None) => continue,
                    Ok(Some(_)) if is_export => continue,
                    Ok(Some(folder)) => {
                        let output_key = output_folder_key(&folder.path);
                        if self
                            .settings
                            .build_output_allowed(&project_key, &output_key)
                        {
                            continue;
                        }
                        approvals.push((project_key.clone(), output_key));
                        if seen.insert(folder.display.clone()) {
                            outside.push(folder);
                        }
                    }
                }
            }
        }
        if let Some(message) = refused {
            self.log_output(ui, message.clone());
            status::set_message(ui, self.status, "Output folder refused");
            if is_export {
                if let Some(dialog) = self.export_dialog.as_mut() {
                    dialog.running = false;
                    dialog.job_token = None;
                    dialog.last_error = message.clone();
                    ui[dialog.status_label].set_caption(message);
                    ui[dialog.ok].set_enabled(true);
                }
            } else {
                ui.message_dialog(
                    self.form,
                    &message,
                    "Build",
                    MessageIcon::Error,
                    MessageButtons::Ok,
                    |_| Msg::Work(WorkMsg::BuildOverrideResult(ModalResult::Cancel)),
                );
            }
            return None;
        }
        if !outside.is_empty() {
            let message = crate::dialogs::output_consent::output_consent_message(&outside);
            let form =
                crate::dialogs::output_consent::show_output_consent_dialog(ui, self.form, &message);
            self.build_state.outside_form = Some(form);
            self.build_state.pending_outside = Some(PendingOutsideBuild {
                request,
                allow_errors,
                is_export,
                approvals,
            });
            return None;
        }
        let project = (*open.project).clone();
        let root = open.path.to_string_lossy().into_owned();
        let token = self.build_state.next_token;
        self.build_state.next_token += 1;
        self.build_state.active_token = Some(token);
        self.build_state.active_request = Some((request.clone(), is_export));
        self.build_state.active_generation = Some(self.open_generation);
        let cancel = Arc::new(AtomicBool::new(false));
        self.build_state.active_cancel = Some(cancel.clone());
        let names = request.names();
        let sender = ui.sender();
        self.log_output(
            ui,
            format!("Building {} target(s)\u{2026}", names.len().max(1)),
        );
        status::clear_build_links(ui, self.status);
        let status_progress = if names.len() == 1 {
            format!("Building {}\u{2026}", names[0])
        } else {
            format!("Building {} targets\u{2026}", names.len())
        };
        status::set_message(ui, self.status, status_progress);
        ui.spawn(async move {
            let result = run_build_job(project, root, request, allow_errors, sender, token, cancel);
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
                if self.build_state.active_token != Some(token) {
                    return;
                }
                if !line.is_empty() {
                    self.log_output(ui, line.clone());
                    status::set_message(ui, self.status, line.clone());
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
                self.build_blocked_form = None;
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
            WorkMsg::BuildShowProblems => {
                if let Some(form) = self.build_blocked_form.take() {
                    ui.close(form);
                }
                if let Some((_, is_export)) = self.build_state.pending_override.take() {
                    self.finish_override_cancelled(ui, is_export);
                }
                ui.show_panel(self.problems_panel);
                ui.activate_panel(self.problems_panel);
                status::set_message(ui, self.status, "Showing problems");
            }
            _ => {}
        }
    }

    fn finish_override_cancelled(&mut self, ui: &mut Ui<Msg>, is_export: bool) {
        self.log_output(ui, "Build canceled: validation errors".to_owned());
        status::set_message(ui, self.status, "Build canceled");
        if is_export && let Some(dialog) = self.export_dialog.as_mut() {
            dialog.running = false;
            dialog.job_token = None;
            ui[dialog.status_label]
                .set_caption("Canceled: validation errors block the export.".to_owned());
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
        let generation_matches = self.build_state.active_generation == Some(self.open_generation);
        let was_cancelled = self.build_state.is_cancelled();
        self.build_state.active_token = None;
        let active = self.build_state.active_request.take();
        self.build_state.active_generation = None;
        self.build_state.active_cancel.take();
        let is_export = active.as_ref().is_some_and(|(_, is_export)| *is_export)
            || self
                .export_dialog
                .as_ref()
                .is_some_and(|dialog| dialog.job_token == Some(token));
        if !generation_matches || self.open.is_none() {
            drop(result);
            self.log_output(
                ui,
                "Discarded a build result for a project that was closed or switched".to_owned(),
            );
            self.refresh_commands(ui);
            return;
        }
        if outcome_cancelled(&result) {
            self.build_state.pending_override = None;
            self.build_state.output_counts = None;
            if let Some(dialog) = self.export_dialog.take() {
                ui.close(dialog.form);
            }
            if !is_export && !names.is_empty() {
                self.build_state
                    .record_target_results(&names, |_| "Canceled".to_owned());
            }
            self.log_output(ui, "Export canceled".to_owned());
            status::clear_build_links(ui, self.status);
            status::set_message(ui, self.status, "Export canceled");
            crate::shell::badges::update_output(self, ui);
            self.schedule_validation(ui, None, false);
            self.refresh_commands(ui);
            return;
        }
        match result {
            Ok(job) => {
                let root = self
                    .open
                    .as_ref()
                    .map(|open| open.path.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let built_lock = job.project.lock.clone();
                let built_manifest_files = job.project.manifest.files.clone();
                let merged = self.edit_project(|project, refs| {
                    let report = project.apply_build_changes(
                        &NativeFs,
                        &root,
                        &job.base_lock,
                        &built_lock,
                        &job.base_manifest_files,
                        &built_manifest_files,
                    );
                    if matches!(&report, Ok(report) if report.lock_changed || report.manifest_changed)
                    {
                        *refs = RefIndex::build(project);
                    }
                    report
                });
                match merged {
                    Some(Ok(report)) => {
                        if report.saved_lock || report.saved_manifest {
                            self.log_output(
                                ui,
                                "Updated the build lock and manifest hashes".to_owned(),
                            );
                        }
                    }
                    Some(Err(error)) => {
                        self.log_output(ui, format!("Build metadata merge failed: {error}"));
                    }
                    None => {}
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
                let should_open_report = job
                    .results
                    .iter()
                    .any(|(_, result)| !result.losses.is_empty() || result.validation.errors > 0);
                let folder = shared_output_folder(&job.results);
                self.build_state.last_report = Some(content.clone());
                self.build_state.last_output_folder = folder.clone();
                let report_open = self
                    .documents
                    .iter()
                    .any(|document| document.key == DocKey::LossReport);
                if should_open_report || report_open {
                    open_loss_report(self, ui, content);
                }
                let errors: usize = job
                    .results
                    .iter()
                    .map(|(_, result)| result.validation.errors)
                    .sum();
                let warnings: usize = job
                    .results
                    .iter()
                    .map(|(_, result)| result.validation.warnings)
                    .sum();
                self.build_state.output_counts = Some((errors, warnings));
                crate::shell::badges::update_output(self, ui);
                if !is_export {
                    let outcomes: Vec<String> = names
                        .iter()
                        .enumerate()
                        .map(|(index, _name)| {
                            job.results
                                .get(index)
                                .map(|(_, result)| built_outcome(result.changed_files))
                                .unwrap_or_else(|| "Built".to_owned())
                        })
                        .collect();
                    self.build_state.record_target_outcomes(&names, &outcomes);
                }
                let verb = if is_export { "Exported" } else { "Built" };
                for (label, result) in &job.results {
                    let name = display_result_label(label, result);
                    self.log_output(ui, build_result_line(verb, &name, result));
                }
                let status_line = if job.results.len() == 1 {
                    let (label, result) = &job.results[0];
                    build_result_line(verb, &display_result_label(label, result), result)
                } else {
                    build_all_summary_line(&job.results)
                };
                if job.results.len() > 1 {
                    self.log_output(ui, format!("Built {} targets", job.results.len()));
                }
                status::set_build_links(
                    ui,
                    self.status,
                    Some("Show Report"),
                    folder.as_deref().map(|_| "Open Folder"),
                );
                if was_cancelled {
                    status::set_message(ui, self.status, "The export had already finished");
                } else {
                    status::set_message(ui, self.status, status_line);
                }
                self.refresh_commands(ui);
                self.refresh_window_menu(ui);
            }
            Err(BuildJobFail::Validation {
                summary,
                results,
                failed,
            }) => {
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
                let text = {
                    let project = self.open.as_ref().map(|open| open.project.as_ref());
                    validation_prompt_text(project, &labels, &summary)
                };
                self.build_state.output_counts = Some((summary.errors, summary.warnings));
                crate::shell::badges::update_output(self, ui);
                if !is_export {
                    let outcomes = build_outcomes(
                        &names,
                        &results,
                        failed.as_deref(),
                        &blocked_outcome(summary.errors),
                    );
                    self.build_state.record_target_outcomes(&names, &outcomes);
                }
                self.log_output(ui, format!("Build blocked: {}", summary));
                let mut content = LossContent::new(
                    eostudio_formats::loss::LossReport::new("build", "project", ""),
                    format!("Build blocked: {}", labels.join(", ")),
                );
                content.notes = vec![text.clone()];
                self.build_state.last_report = Some(content.clone());
                self.build_state.last_output_folder = None;
                open_loss_report(self, ui, content);
                status::set_build_links(ui, self.status, Some("Show Report"), None);
                status::set_message(ui, self.status, "Build blocked: validation errors");
                self.build_blocked_form = Some(crate::dialogs::build::show_build_blocked_dialog(
                    ui, self.form, &text,
                ));
            }
            Err(BuildJobFail::Cancelled) => unreachable!("canceled handled above"),
            Err(BuildJobFail::Error {
                message: error,
                results,
                failed,
            }) => {
                self.build_state.output_counts = Some((1, 0));
                crate::shell::badges::update_output(self, ui);
                if !is_export {
                    let outcomes = build_outcomes(&names, &results, failed.as_deref(), "Failed");
                    self.build_state.record_target_outcomes(&names, &outcomes);
                }
                self.log_output(ui, format!("Build failed: {error}"));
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
                let mut content = LossContent::new(
                    eostudio_formats::loss::LossReport::new("build", "project", ""),
                    format!("Build failed: {}", labels.join(", ")),
                );
                content.notes = vec![format!("Build failed: {error}")];
                self.build_state.last_report = Some(content.clone());
                self.build_state.last_output_folder = None;
                open_loss_report(self, ui, content);
                status::set_build_links(ui, self.status, Some("Show Report"), None);
                status::set_message(ui, self.status, "Build failed");
                if is_export && let Some(dialog) = self.export_dialog.as_mut() {
                    dialog.running = false;
                    dialog.job_token = None;
                    ui[dialog.status_label].set_caption("Export failed. See Output for details.");
                    ui[dialog.ok].set_enabled(true);
                } else {
                    ui.message_dialog(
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
                content.import = Some(job.summary);
                let mut notes = job.notes.clone();
                notes.insert(0, summary);
                let import_undo = if job.applied_to_open {
                    let before = self.open.as_ref().map(|open| (*open.project).clone());
                    let after = (*job.open.project).clone();
                    let previous_undo = std::mem::take(&mut self.project_undo);
                    let message =
                        "Applied the import to the open project and reloaded it from disk. Undo restores everything."
                            .to_owned();
                    self.log_output(ui, message.clone());
                    notes.push(message);
                    Some((before, after, previous_undo))
                } else {
                    None
                };
                content.notes = notes;
                self.pending_loss_after_open = Some(content);
                self.finish_open_project(ui, *job.open);
                if let Some((Some(before), after, mut previous_undo)) = import_undo {
                    previous_undo.push(
                        eostudio_core::edit::import_project_command(&before, &after),
                        false,
                    );
                    self.project_undo = previous_undo;
                    self.refresh_commands(ui);
                }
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
            WorkMsg::BuildResult(_result) => {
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

fn display_result_label(label: &str, result: &BuildResult) -> String {
    if label == "export" {
        crate::display::target_name(result.format).to_owned()
    } else {
        label.to_owned()
    }
}

fn files_phrase(count: usize) -> String {
    if count == 1 {
        "1 file".to_owned()
    } else {
        format!("{count} files")
    }
}

fn build_result_line(verb: &str, label: &str, result: &BuildResult) -> String {
    format!(
        "{verb} {label}: {}, {} changed",
        files_phrase(result.files.len()),
        result.changed_files
    )
}

fn build_all_summary_line(results: &[(String, BuildResult)]) -> String {
    let parts: Vec<String> = results
        .iter()
        .map(|(label, result)| {
            let name = display_result_label(label, result);
            let files = files_phrase(result.files.len());
            if result.changed_files > 0 {
                format!("{name} {files}, {} changed", result.changed_files)
            } else {
                format!("{name} {files}")
            }
        })
        .collect();
    format!("Built {} targets: {}", results.len(), parts.join(", "))
}

fn shared_output_folder(results: &[(String, BuildResult)]) -> Option<String> {
    let first = results.first()?.1.output_dir.clone();
    if results.len() == 1 {
        return Some(first);
    }
    let parents: BTreeSet<PathBuf> = results
        .iter()
        .filter_map(|(_, result)| {
            Path::new(&result.output_dir)
                .parent()
                .map(Path::to_path_buf)
        })
        .collect();
    if parents.len() == 1 {
        parents
            .into_iter()
            .next()
            .map(|path| path.to_string_lossy().into_owned())
    } else {
        Some(first)
    }
}

impl App {
    pub(crate) fn handle_status_message(&mut self, ui: &mut Ui<Msg>, message: StatusMsg) {
        match message {
            StatusMsg::PanelClick(status::REPORT_LINK) => {
                if let Some(content) = self.build_state.last_report.clone() {
                    open_loss_report(self, ui, content);
                } else {
                    status::set_message(ui, self.status, "No build report yet");
                }
            }
            StatusMsg::PanelClick(status::FOLDER_LINK) => {
                if let Some(folder) = self.build_state.last_output_folder.clone() {
                    self.open_folder(ui, &folder);
                }
            }
            StatusMsg::PanelClick(_) => {}
        }
    }
}

fn validation_prompt_text(
    project: Option<&eostudio_core::project::Project>,
    names: &[String],
    summary: &ValidationSummary,
) -> String {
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
        let location = crate::display::problem_location(project, problem);
        let message = crate::display::problem_message(project, problem);
        text.push_str(&format!("- {location}: {message}\n"));
    }
    if errors.len() > 6 {
        text.push_str(&format!(
            "\u{2026} and {} more error(s).\n",
            errors.len() - 6
        ));
    }
    text.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "eostudio-jobfs-{label}-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn build_result_wording_describes_each_target() {
        assert_eq!(built_outcome(0), "Built, no changes");
        assert_eq!(built_outcome(1), "Built, 1 file changed");
        assert_eq!(built_outcome(12), "Built, 12 files changed");
        assert_eq!(blocked_outcome(1), "Blocked by 1 error");
        assert_eq!(blocked_outcome(3), "Blocked by 3 errors");
        let names = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        let results = vec![(
            "A".to_owned(),
            BuildResult {
                format: TargetFormat::Client,
                output_dir: "out".to_owned(),
                files: Vec::new(),
                changed_files: 12,
                losses: eostudio_formats::loss::LossReport::new("c", "s", ""),
                validation: ValidationSummary::default(),
                migrations: Vec::new(),
                id_mapping: eostudio_core::idlock::IdMapping::default(),
                notes: Vec::new(),
            },
        )];
        assert_eq!(
            build_outcomes(&names, &results, Some("b"), "Failed"),
            vec!["Built, 12 files changed", "Failed", "Not reached"]
        );
        assert_eq!(
            build_outcomes(&names, &[], Some("a"), "Blocked by 3 errors"),
            vec!["Blocked by 3 errors", "Not reached", "Not reached"]
        );
    }

    #[test]
    fn job_fs_restores_overwritten_removed_and_new_files_on_cancel_or_error() {
        let dir = temp_dir("restore");
        let old = dir.join("old.txt");
        let removed = dir.join("removed.txt");
        let added = dir.join("new.txt");
        std::fs::write(&old, b"old output").unwrap();
        std::fs::write(&removed, b"previous output").unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let fs = JobFs::new(cancel.clone());
        fs.write(old.to_str().unwrap(), b"new output").unwrap();
        fs.write(added.to_str().unwrap(), b"partial").unwrap();
        fs.remove_file(removed.to_str().unwrap()).unwrap();
        fs.cleanup();
        assert_eq!(std::fs::read(&old).unwrap(), b"old output");
        assert_eq!(std::fs::read(&removed).unwrap(), b"previous output");
        assert!(!added.exists(), "new partial output removed");

        cancel.store(true, Ordering::Relaxed);
        assert!(
            fs.write(old.to_str().unwrap(), b"canceled").is_err(),
            "write refused after cancel"
        );
        assert!(
            fs.remove_file(old.to_str().unwrap()).is_err(),
            "remove refused after cancel"
        );
        assert_eq!(std::fs::read(&old).unwrap(), b"old output");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn late_cancel_after_ok_build_result_does_not_discard_the_export() {
        let project = Project::from_preset("0.3.x", "Late Cancel").unwrap();
        let ok = BuildJobOk {
            results: Vec::new(),
            project: project.clone(),
            base_lock: project.lock.clone(),
            base_manifest_files: project.manifest.files.clone(),
        };
        assert!(
            !outcome_cancelled(&Ok(ok)),
            "an already finished Ok result is kept, never deleted, even if Cancel arrived late"
        );
        assert!(outcome_cancelled(&Err(BuildJobFail::Cancelled)));
    }
}
