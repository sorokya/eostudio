//! Messages for the M11 project dialogs, background jobs, and loss-report tab.
//!
//! They are routed through one [`crate::msg::Msg::Work`] variant so the central
//! [`crate::msg`] module only needs one hook.

use std::collections::BTreeMap;
use std::path::PathBuf;

use bevel::{
    DroppedFile, FileDialogAction, FileDialogResult, FolderDialogAction, FolderDialogResult,
    ModalResult,
};
use eostudio_core::idlock::IdLock;
use eostudio_core::project::{BinaryFileMeta, Project};
use eostudio_formats::build::{BuildResult, ValidationSummary};
use eostudio_formats::loss::LossReport;

use crate::app::OpenProject;

/// Which edit field a shared folder-picker dialog fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderTarget {
    NewProjectFolder,
    ImportFolder,
    ImportProjectFolder,
    ExportOutput,
    ClientDrawingExportOutput,
    GuiExportOutput,
    TargetOutput,
    SettingsProjects,
    SettingsImport,
    SettingsExport,
}

/// The export formats offered by the Export dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Vanilla,
    Client,
    Eoserv,
    Deep,
    Reoserv,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 5] = [
        ExportFormat::Vanilla,
        ExportFormat::Client,
        ExportFormat::Eoserv,
        ExportFormat::Deep,
        ExportFormat::Reoserv,
    ];

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Vanilla)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla Server",
            Self::Client => "Vanilla Client",
            Self::Eoserv => "EOSERV / etheos",
            Self::Deep => "Deep (EoPub serv_*.epf)",
            Self::Reoserv => "REOSERV",
        }
    }

    pub fn target_format(self) -> eostudio_core::project::TargetFormat {
        match self {
            Self::Vanilla => eostudio_core::project::TargetFormat::Vanilla,
            Self::Client => eostudio_core::project::TargetFormat::Client,
            Self::Eoserv => eostudio_core::project::TargetFormat::Eoserv,
            Self::Deep => eostudio_core::project::TargetFormat::Deep,
            Self::Reoserv => eostudio_core::project::TargetFormat::Reoserv,
        }
    }
}

/// Outcome of a successful build/export background job.
#[derive(Debug, Clone)]
pub struct BuildJobOk {
    /// One entry per target built, in build order, with the label shown in Output.
    pub results: Vec<(String, BuildResult)>,
    /// The build clone with its id lock and manifest metadata updated.
    pub project: Project,
    /// Id lock when the build began, so only the build's changes merge back.
    pub base_lock: IdLock,
    /// Manifest file metadata when the build began.
    pub base_manifest_files: BTreeMap<String, BinaryFileMeta>,
}

/// Why a build/export job stopped.
#[derive(Debug, Clone)]
pub enum BuildJobFail {
    /// Validation errors blocked the build; the user may override and build anyway.
    Validation {
        summary: ValidationSummary,
        /// Targets that finished before the failing one, in target order.
        results: Vec<(String, BuildResult)>,
        /// The target whose validation failed, when it is one of several.
        failed: Option<String>,
    },
    /// The user cancelled the export/build.
    Cancelled,
    /// Any other build/export error.
    Error {
        message: String,
        /// Targets that finished before the failing one, in target order.
        results: Vec<(String, BuildResult)>,
        /// The target that failed, when it is one of several.
        failed: Option<String>,
    },
}

/// Outcome of a successful import background job.
#[derive(Debug, Clone)]
pub struct ImportJobOk {
    pub preset: String,
    pub losses: LossReport,
    pub notes: Vec<String>,
    /// Whether the import applied to the already-open project and reloaded it.
    pub applied_to_open: bool,
    /// How many data sets were selected and applied.
    pub imported: usize,
    /// How many listed files were skipped as unrecognised or not tracked.
    pub skipped: usize,
    /// Plain summary of the import for the Import Report tab.
    pub summary: crate::import_report::ImportSummary,
    /// The newly loaded target project, already validated in the background.
    pub open: Box<OpenProject>,
}

/// Everything the M11 workflow dialogs, builds and loss tab send to the app.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)] // background job results carry the saved project/loss report
pub enum WorkMsg {
    // Shared folder picker.
    BrowseFolder(FolderTarget),
    FolderDialogAction(FolderDialogAction),
    FolderDialogResult(FolderDialogResult),

    // New Project dialog.
    NewProjectFolder(String),
    NewProjectName(String),
    NewProjectPreset(usize),
    NewProjectGitInit(bool),
    NewProjectResult(ModalResult),

    // Import dialog.
    /// The Add Files button was pressed.
    ImportAddFiles,
    /// The Add Folder button was pressed.
    ImportAddFolder,
    /// Files or folders chosen or dropped onto the Import dialog.
    #[allow(dead_code)] // also used by app tests to feed the dialog
    ImportAddPaths(Vec<PathBuf>),
    /// The background import folder scan found more files.
    ImportScanProgress {
        token: u64,
        folder: String,
        files: usize,
    },
    /// The background import folder scan finished or was stopped.
    ImportScanFinished {
        token: u64,
        result: Result<crate::dialogs::import::ImportScanDone, String>,
    },
    /// Files were dropped on the Import dialog's list or drop area.
    ImportFilesDropped(Vec<DroppedFile>),
    /// The Add Files file dialog forwarded a user action.
    ImportFileDialogAction(FileDialogAction),
    /// The Add Files file dialog closed.
    ImportFileDialogResult(FileDialogResult),
    ImportProjectFolder(String),
    ImportProjectName(String),
    ImportPreset(usize),
    ImportSelect(Option<usize>),
    ImportToggleInclude(usize, bool),
    ImportSourceChoice(usize),
    /// The Import dialog's existing-data choice changed (true = Replace).
    ImportExisting(bool),
    ImportStart,
    ImportResult(ModalResult),
    ImportFinished {
        token: u64,
        result: Result<ImportJobOk, String>,
    },
    /// The Save changes? prompt before importing into the open project.
    ImportPromptResult(bevel::ModalResult),

    // Schema update dialog.
    SchemaUpdatePreset(usize),
    SchemaUpdateToggle(usize, bool),
    SchemaUpdateCheckAll,
    SchemaUpdateUncheckAll,
    SchemaUpdateApply,
    SchemaUpdateApplyAll,
    SchemaUpdateResult(ModalResult),

    // Export dialog.
    ExportFormat(usize),
    ExportOutput(String),
    ExportIdPolicy(usize),
    ExportStart,
    ExportResult(ModalResult),

    // Build dialog and background builds.
    BuildSelect(usize),
    BuildStart,
    BuildStartAll,
    BuildResult(ModalResult),
    BuildOverrideResult(ModalResult),
    /// Outside-output consent dialog closed.
    BuildOutsideResult(ModalResult),
    /// Validation Errors dialog: close it and bring Problems to the front.
    BuildShowProblems,
    BuildFinished {
        token: u64,
        names: Vec<String>,
        result: Result<BuildJobOk, BuildJobFail>,
    },

    // Manage targets dialog.
    TargetsSelect(usize),
    TargetsRemove,
    TargetsOutput(String),
    TargetsIdPolicy(usize),
    TargetsServerSchema(usize),
    TargetsEngineSqlite(bool),
    TargetsEngineMysql(bool),
    TargetsRestoreDefaults,
    TargetsCommit,
    TargetsResult(ModalResult),

    // Settings dialog.
    /// Test hook: apply a constructed color scheme through the normal appearance refresh.
    #[cfg(test)]
    TestSetScheme(bevel::Scheme),
    /// Test hook: open a synthetic report so every document kind can be open together.
    #[cfg(test)]
    TestOpenLossReport,
    SettingsTheme(usize),
    SettingsScheme(Option<usize>),
    SettingsProjectsFolder(String),
    SettingsImportFolder(String),
    SettingsExportFolder(String),
    SettingsResetLayout,
    SettingsClearRecent,
    SettingsReopenLastProject(bool),
    SettingsShowStartPage(bool),
    SettingsResult(ModalResult),

    /// A background save finished its crash-safe writes.
    SaveFinished {
        token: u64,
        report: eostudio_core::project::SaveRunReport,
    },
    /// Test hook: turn on asynchronous saves and optionally hold the worker.
    #[cfg(test)]
    SetAsyncSaveForTest {
        enabled: bool,
        hold: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
        hold_after: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    },

    // Shared background job progress.
    JobProgress {
        token: u64,
        line: String,
        done: i32,
    },

    // Loss report tab.
    LossSort(usize),
    /// A loss-report row was selected; show its text in the detail pane.
    LossSelect(usize),
    LossActivate(usize),
    /// The loss report document was resized; lay out its header rows.
    LossResize {
        width: i32,
    },
    LossExportJson,
    LossFileDialogAction(FileDialogAction),
    LossFileDialogResult(FileDialogResult),
    LossOpenFolder(String),
    /// Expand or collapse the import report's skipped-files list.
    LossToggleSkipped,
    /// Expand or collapse the import report's raw details.
    LossToggleDetails,
}

/// A resolved link target for one loss-report entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LossLink {
    Record { table: String, key: String },
    Map { key: String },
    Quest { key: String, line: Option<u32> },
    Text { file: String, line: u32 },
    None,
}

/// One migration script shown in the loss report tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationInfo {
    pub path: String,
    pub schema: String,
    pub engine: String,
    pub output_dir: String,
}

/// What the Loss report tab displays.
#[derive(Debug, Clone)]
pub struct LossContent {
    pub report: LossReport,
    pub notes: Vec<String>,
    pub migrations: Vec<MigrationInfo>,
    pub output_dir: Option<String>,
    pub heading: String,
    /// Plain import summary (what came in, what was linked, what was skipped),
    /// present for an Import Report and absent for build/export reports.
    pub import: Option<crate::import_report::ImportSummary>,
}

impl LossContent {
    pub fn new(report: LossReport, heading: impl Into<String>) -> Self {
        Self {
            report,
            notes: Vec::new(),
            migrations: Vec::new(),
            output_dir: None,
            heading: heading.into(),
            import: None,
        }
    }
}
