//! Messages for the M11 project dialogs, background jobs, and loss-report tab.
//!
//! They are routed through one [`crate::msg::Msg::Work`] variant so the central
//! [`crate::msg`] module only needs one hook.

use bevel::{
    FileDialogAction, FileDialogResult, FolderDialogAction, FolderDialogResult, ModalResult,
};
use eostudio_core::project::Project;
use eostudio_formats::build::{BuildResult, ValidationSummary};
use eostudio_formats::loss::LossReport;

use crate::app::OpenProject;

/// Which edit field a shared folder-picker dialog fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderTarget {
    NewProjectFolder,
    ImportSource,
    ImportTarget,
    ExportOutput,
    TargetOutput,
    SettingsProjects,
    SettingsImport,
    SettingsExport,
}

/// The import source formats offered by the Import dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportFormat {
    VanillaServer,
    VanillaClient,
    Eoserv,
    Deep,
}

impl ImportFormat {
    pub const ALL: [ImportFormat; 4] = [
        ImportFormat::VanillaServer,
        ImportFormat::VanillaClient,
        ImportFormat::Eoserv,
        ImportFormat::Deep,
    ];

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::VanillaServer)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::VanillaServer => "Vanilla server",
            Self::VanillaClient => "Vanilla client",
            Self::Eoserv => "EOSERV / etheos",
            Self::Deep => "Deep (EoPub serv_*.epf)",
        }
    }

    /// Whether schema preset detection is available for this format (matching
    /// `eostudio-cli import --detect`).
    pub fn supports_detect(self) -> bool {
        matches!(self, Self::VanillaServer | Self::Deep)
    }
}

/// The export formats offered by the Export dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Vanilla,
    Client,
    Eoserv,
    Deep,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 4] = [
        ExportFormat::Vanilla,
        ExportFormat::Client,
        ExportFormat::Eoserv,
        ExportFormat::Deep,
    ];

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Vanilla)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Vanilla => "Vanilla server",
            Self::Client => "Vanilla client",
            Self::Eoserv => "EOSERV / etheos",
            Self::Deep => "Deep (EoPub serv_*.epf)",
        }
    }

    pub fn target_format(self) -> eostudio_core::project::TargetFormat {
        match self {
            Self::Vanilla => eostudio_core::project::TargetFormat::Vanilla,
            Self::Client => eostudio_core::project::TargetFormat::Client,
            Self::Eoserv => eostudio_core::project::TargetFormat::Eoserv,
            Self::Deep => eostudio_core::project::TargetFormat::Deep,
        }
    }
}

/// Outcome of a successful build/export background job.
#[derive(Debug, Clone)]
pub struct BuildJobOk {
    /// One entry per target built, in build order, with the label shown in Output.
    pub results: Vec<(String, BuildResult)>,
    /// The saved project (lock and manifest metadata updated).
    pub project: Project,
}

/// Why a build/export job stopped.
#[derive(Debug, Clone)]
pub enum BuildJobFail {
    /// Validation errors blocked the build; the user may override and build anyway.
    Validation(ValidationSummary),
    /// Any other build/export error.
    Error(String),
}

/// Outcome of a successful import background job.
#[derive(Debug, Clone)]
pub struct ImportJobOk {
    pub format: ImportFormat,
    pub preset: String,
    pub losses: LossReport,
    pub notes: Vec<String>,
    /// Whether the import applied to the already-open project and reloaded it.
    pub applied_to_open: bool,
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
    NewProjectLfs(bool),
    NewProjectGitInit(bool),
    NewProjectResult(ModalResult),

    // Import dialog.
    ImportFormat(usize),
    ImportSource(String),
    ImportTarget(String),
    ImportPreset(usize),
    /// The Import dialog's conflict policy radio changed (true = Overwrite).
    ImportConflict(bool),
    ImportStart,
    ImportResult(ModalResult),
    ImportFinished {
        token: u64,
        result: Result<ImportJobOk, String>,
    },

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
    BuildFinished {
        token: u64,
        names: Vec<String>,
        result: Result<BuildJobOk, BuildJobFail>,
    },

    // Manage targets dialog.
    TargetsSelect(usize),
    TargetsNew,
    TargetsRemove,
    TargetsName(String),
    TargetsFormat(usize),
    TargetsVersion(usize),
    TargetsOutput(String),
    TargetsIdPolicy(usize),
    TargetsServerSchema(usize),
    TargetsEngineSqlite(bool),
    TargetsEngineMysql(bool),
    TargetsAddOrUpdate,
    TargetsCommit,
    TargetsResult(ModalResult),

    // Settings dialog.
    SettingsProjectsFolder(String),
    SettingsImportFolder(String),
    SettingsExportFolder(String),
    SettingsResetLayout,
    SettingsClearRecent,
    SettingsResult(ModalResult),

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
}

impl LossContent {
    pub fn new(report: LossReport, heading: impl Into<String>) -> Self {
        Self {
            report,
            notes: Vec::new(),
            migrations: Vec::new(),
            output_dir: None,
            heading: heading.into(),
        }
    }
}
