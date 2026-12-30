//! Auto-detection and selective import planning for the single Import dialog.
//!
//! Everything here works on in-memory file bytes and is wasm-clean: the app
//! walks folders and reads files, then hands them to [`detect_file`] /
//! [`discover`]. The result describes one row per data set, the sources that
//! provide it, whether they conflict, and how sources relate to an open
//! project. [`import_selected`] applies the user's choices through the existing
//! format importers (vanilla, client, eoserv, deep).

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::keys::Key;
use eostudio_core::project::{Project, content_hash, hash_bytes};
use eostudio_core::schema::{ClientStringSchema, FileMap, Schema, presets};
use thiserror::Error;

use crate::ConflictCounts;
use crate::ConflictPolicy;
use crate::client::{self, ClientFile};
use crate::codec;
use crate::deep::{self, DeepFile};
use crate::edf;
use crate::ehf;
use crate::emf::{EMF_LAYOUT, decode_map};
use crate::eoserv::{self, EoservFile};
use crate::loss::LossReport;
use crate::vanilla::{self, VanillaFile};

/// One file handed to detection by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputFile {
    /// The file's real path (used for display, errors and re-reading on import).
    pub path: String,
    /// Path relative to the added folder (forward slashes), or the file name.
    pub relative: String,
    /// The folder or file the user added; split pub parts from one folder share it.
    pub origin: String,
    pub bytes: Vec<u8>,
    /// Modification time in milliseconds since the Unix epoch, when known.
    pub modified: Option<u64>,
}

/// What a file is, in plain user-facing terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DetectedFormat {
    VanillaPub,
    Map,
    QuestOriginal,
    QuestEoplus,
    ClientGraphics,
    ClientText,
    ClientHelp,
    ClientConfig,
    EoservData,
    DeepServer,
    ReoservData,
    BuiltinArenas,
    Other(OtherFileKind),
    NotRecognised,
}

impl DetectedFormat {
    /// The format label shown in the Import dialog.
    pub fn label(self) -> &'static str {
        match self {
            Self::VanillaPub => "Vanilla pub",
            Self::Map => "Map (EMF)",
            Self::QuestOriginal => "Vanilla quest",
            Self::QuestEoplus => "EO+ quest",
            Self::ClientGraphics => "Client graphics (EGF)",
            Self::ClientText => "Client text (EDF)",
            Self::ClientHelp => "Client help (EHF)",
            Self::ClientConfig => "Client configuration",
            Self::EoservData => "EOSERV data",
            Self::DeepServer => "Deep (EoPub)",
            Self::ReoservData => "REOSERV arena settings",
            Self::BuiltinArenas => "Built-in arenas",
            Self::Other(kind) => kind.format_label(),
            Self::NotRecognised => "Not recognized",
        }
    }
}

/// Which kind of data folder a file kept verbatim belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OtherFileKind {
    Client,
    Server,
    Eoserv,
    Deep,
}

impl OtherFileKind {
    /// The row label shown in the Import dialog.
    pub fn label(self) -> &'static str {
        match self {
            Self::Client => "Other Client Files",
            Self::Server => "Other Server Files",
            Self::Eoserv => "Other EOSERV Files",
            Self::Deep => "Other Deep Files",
        }
    }

    /// The format column label for a kept file.
    pub fn format_label(self) -> &'static str {
        match self {
            Self::Client => "Client files",
            Self::Server => "Server files",
            Self::Eoserv => "EOSERV files",
            Self::Deep => "Deep files",
        }
    }

    /// The project passthrough prefix for this folder kind.
    pub fn passthrough_prefix(self) -> &'static str {
        match self {
            Self::Client => "client",
            Self::Server => "server",
            Self::Eoserv => "eoserv",
            Self::Deep => "deep",
        }
    }

    /// One plain sentence explaining what these files are.
    pub fn description(self) -> &'static str {
        "Sounds, music and other unedited files; kept in the project and copied on build."
    }

    fn order(self) -> u32 {
        match self {
            Self::Client => 0,
            Self::Server => 1,
            Self::Eoserv => 2,
            Self::Deep => 3,
        }
    }
}

/// The identity of one data set (one row in the dialog).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DataSetId {
    /// A schema table (`items`, `npcs`, `shops`, ...).
    Table(String),
    /// One map by its numeric id.
    Map(u32),
    /// One quest by its numeric id.
    Quest(u32),
    /// One client graphics library (`gfx021`).
    Graphics(String),
    /// One EDF string table (`dat001`).
    ClientText(String),
    /// One EHF help page, by its source stem.
    ClientHelp(String),
    /// A REOSERV `config/Arenas.ron` (or `Arenas.local.ron` / `arenas.toml`).
    BuiltinArenas,
    /// The combat formulas (`formulas.ini`).
    Formulas,
    /// A per-user client configuration file (always skipped).
    Config(String),
    /// Files inside one kind of data folder that EO Studio keeps verbatim.
    OtherFiles(OtherFileKind),
    /// An unrecognised or unreadable file (always skipped).
    Unknown(String),
}

/// One detected file, before related files are grouped into data-set rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedFile {
    pub source_path: String,
    pub relative: String,
    pub origin: String,
    /// Normalised relative path passed to the format importer.
    pub import_path: String,
    pub dataset: DataSetId,
    pub format: DetectedFormat,
    pub modified: Option<u64>,
    pub content_hash: String,
    /// Presets whose layout decoded this file cleanly; empty when the file
    /// does not depend on a schema preset.
    pub preset_candidates: Vec<String>,
    /// Plain reason this file is listed and skipped.
    pub skipped_reason: Option<String>,
    /// True when this skipped file is plain unknown data that a data folder
    /// may keep verbatim as an "Other ... Files" row.
    pub can_be_passthrough: bool,
    /// The data folder (relative to the added path) this file was placed
    /// under, for "Other ... Files" candidates.
    pub other_folder: Option<String>,
}

impl DetectedFile {
    pub fn is_skipped(&self) -> bool {
        self.skipped_reason.is_some()
    }
}

/// One file inside a source candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFileEntry {
    /// The file's real path, used to re-read bytes when importing.
    pub source_path: String,
    /// The normalised path the format importer expects.
    pub import_path: String,
    /// The relative path shown in tooltips.
    pub relative: String,
    /// FNV-1a hash of the file bytes (for byte-identical conflict notes).
    pub content_hash: String,
}

/// One source (a single file, or all split parts from one added folder) that
/// provides a data set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceCandidate {
    pub format: DetectedFormat,
    pub origin: String,
    pub files: Vec<SourceFileEntry>,
    pub modified: Option<u64>,
    pub content_hash: String,
    /// The data folder this candidate came from, for "Other ... Files" rows.
    pub other_folder: Option<String>,
}

impl SourceCandidate {
    /// A readable label for the source relative to the folder the user added
    /// (`server/pub/dat001.eif`), or the first relative path plus the number of
    /// extra parts.
    pub fn display_source(&self) -> String {
        if let Some(folder) = &self.other_folder {
            let folder = if folder.is_empty() {
                self.origin
                    .rsplit(['/', '\\'])
                    .find(|part| !part.is_empty())
                    .unwrap_or(".")
            } else {
                folder.as_str()
            };
            let count = self.files.len();
            return format!(
                "{folder} ({count} file{})",
                if count == 1 { "" } else { "s" }
            );
        }
        match self.files.as_slice() {
            [] => self.origin.clone(),
            [only] => only.relative.clone(),
            [first, rest @ ..] => format!("{} (+{} more)", first.relative, rest.len()),
        }
    }

    /// The short source name used in radio captions such as
    /// `Replace with dat001.eif`.
    pub fn short_label(&self) -> String {
        if self.other_folder.is_some() {
            return self.display_source();
        }
        let first = self
            .files
            .first()
            .map(|file| {
                file.relative
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&file.relative)
                    .to_owned()
            })
            .unwrap_or_else(|| self.origin.clone());
        if self.files.len() > 1 {
            format!("{first} (+{} more)", self.files.len() - 1)
        } else {
            first
        }
    }

    pub fn content(&self) -> String {
        let hashes: Vec<String> = self
            .files
            .iter()
            .map(|file| file.content_hash.clone())
            .collect();
        let chunks: Vec<&[u8]> = hashes.iter().map(String::as_bytes).collect();
        content_hash(&chunks)
    }
}

/// One row in the Import dialog: a data set, its sources, and skip state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryRow {
    pub id: DataSetId,
    pub label: String,
    pub candidates: Vec<SourceCandidate>,
    /// Default source choice: the most recently modified candidate.
    pub default_candidate: usize,
    /// True when every candidate has byte-identical files.
    pub identical: bool,
    /// The format of a skipped row (when `candidates` is empty).
    pub format: DetectedFormat,
    /// The source file of a skipped row (when `candidates` is empty).
    pub source_path: Option<String>,
    /// The skipped source path relative to its added folder, when known.
    pub source_relative: Option<String>,
    /// Why this row is listed and skipped, if it cannot be imported.
    pub skipped_reason: Option<String>,
}

impl DiscoveryRow {
    /// Whether two or more differing sources provide this data set.
    pub fn is_conflict(&self) -> bool {
        self.candidates.len() > 1 && !self.identical
    }

    /// Whether the row can be included in an import.
    pub fn selectable(&self) -> bool {
        self.skipped_reason.is_none() && !self.candidates.is_empty()
    }

    /// The detected format for the chosen source.
    pub fn format_for(&self, chosen: usize) -> DetectedFormat {
        if self.candidates.is_empty() {
            self.format
        } else {
            self.candidates
                .get(chosen)
                .or_else(|| self.candidates.first())
                .map_or(self.format, |candidate| candidate.format)
        }
    }

    /// The format label for the chosen source.
    pub fn format_label(&self, chosen: usize) -> &'static str {
        self.format_for(chosen).label()
    }

    /// The chosen source's display label, or `None` for a skipped row.
    pub fn source_label(&self, chosen: usize) -> Option<String> {
        self.candidates
            .get(chosen)
            .or_else(|| self.candidates.first())
            .map(SourceCandidate::display_source)
    }

    /// Tooltip detail for a row: the skip reason, or the source details and
    /// conflict note.
    pub fn tooltip(&self, chosen: usize) -> String {
        if let Some(reason) = &self.skipped_reason {
            return reason.clone();
        }
        let mut lines = if let DataSetId::OtherFiles(kind) = self.id {
            vec![kind.description().to_owned(), self.label.clone()]
        } else {
            vec![self.label.clone()]
        };
        for (index, candidate) in self.candidates.iter().enumerate() {
            let marker = if index == chosen { "*" } else { " " };
            lines.push(format!(
                "{marker} {} ({})",
                candidate.display_source(),
                candidate.format.label()
            ));
            if !matches!(self.id, DataSetId::OtherFiles(_)) {
                for file in &candidate.files {
                    if file.source_path != file.relative {
                        lines.push(format!("    {}", file.source_path));
                    }
                }
            }
        }
        if self.identical && self.candidates.len() > 1 {
            lines.push(
                "Both sources are byte-identical; the choice makes no difference.".to_owned(),
            );
        }
        lines.join("\n")
    }
}

/// What detection worked out about the project's game version/schema preset.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PresetDetection {
    /// Set when one preset fits automatically; `None` means the UI must ask.
    pub detected: Option<String>,
    /// The presets the user may choose between (preset order).
    pub choices: Vec<String>,
    pub notes: Vec<String>,
}

impl PresetDetection {
    pub fn is_ambiguous(&self) -> bool {
        self.detected.is_none()
    }

    /// The preset to use before the user changes the choice.
    pub fn default_choice(&self) -> String {
        if let Some(detected) = &self.detected {
            return detected.clone();
        }
        if self
            .choices
            .iter()
            .any(|name| name == presets::DEFAULT_PRESET)
        {
            presets::DEFAULT_PRESET.to_owned()
        } else {
            self.choices
                .first()
                .cloned()
                .unwrap_or_else(|| presets::DEFAULT_PRESET.to_owned())
        }
    }
}

/// Result of detecting a batch of files.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Discovery {
    pub rows: Vec<DiscoveryRow>,
    pub preset: PresetDetection,
}

impl Discovery {
    pub fn conflict_count(&self) -> usize {
        self.rows.iter().filter(|row| row.is_conflict()).count()
    }
}

/// One dataset chosen for import, with bytes already read by the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedFile {
    pub source_path: String,
    pub import_path: String,
    pub bytes: Vec<u8>,
}

/// One data set selected in the dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedDataset {
    pub id: DataSetId,
    pub label: String,
    pub format: DetectedFormat,
    /// Replace matching records/files instead of keeping the project versions.
    pub replace_existing: bool,
    pub files: Vec<SelectedFile>,
}

/// Aggregated result of a selective import.
#[derive(Debug, Clone, Default)]
pub struct FlowReport {
    pub counts: BTreeMap<String, usize>,
    pub warnings: Vec<String>,
    pub passthrough: Vec<String>,
    pub losses: LossReport,
    pub conflicts: ConflictCounts,
    pub imported: usize,
    /// Client files deliberately left out of the project, with plain reasons.
    pub skipped: Vec<crate::client::ClientSkippedFile>,
    /// What the linking pass linked during this import and what is still dangling.
    pub link: eostudio_core::link::LinkReport,
}

#[derive(Debug, Error)]
pub enum FlowError {
    #[error("{file}: {message}")]
    File { file: String, message: String },
    #[error("{0}")]
    Message(String),
}

impl FlowError {
    fn file(file: impl Into<String>, message: impl Into<String>) -> Self {
        Self::File {
            file: file.into(),
            message: message.into(),
        }
    }
}

fn default_string_schema() -> ClientStringSchema {
    let source = presets::string_schema_source(presets::DEFAULT_PRESET);
    Schema::parse("schema/strings.toml", source, &[])
        .ok()
        .and_then(|schema| schema.strings)
        .unwrap_or_default()
}

fn human_table_label(table: &str) -> String {
    match table {
        "items" => "Items".to_owned(),
        "npcs" => "NPCs".to_owned(),
        "spells" => "Spells".to_owned(),
        "classes" => "Classes".to_owned(),
        "shops" => "Shops".to_owned(),
        "skill_masters" => "Skill Masters".to_owned(),
        "drops" => "Drops".to_owned(),
        "inns" => "Inns".to_owned(),
        "talk" => "Talk".to_owned(),
        "formulas" => "Combat Formulas".to_owned(),
        other => {
            let mut out = String::new();
            for (index, word) in other
                .split(['_', '-'])
                .filter(|word| !word.is_empty())
                .enumerate()
            {
                if index > 0 {
                    out.push(' ');
                }
                let mut chars = word.chars();
                if let Some(first) = chars.next() {
                    out.extend(first.to_uppercase());
                    out.push_str(chars.as_str());
                }
            }
            if out.is_empty() {
                "Records".to_owned()
            } else {
                out
            }
        }
    }
}

fn table_label(table: &str, project: Option<&Project>) -> String {
    if let Some(label) = project
        .and_then(|project| project.schema(table))
        .and_then(|schema| schema.label.as_deref())
    {
        return label.to_owned();
    }
    human_table_label(table)
}

fn schema_label(table: &str, project: Option<&Project>) -> String {
    if table == "maps" {
        "Map".to_owned()
    } else {
        table_label(table, project)
    }
}

fn standard_layout_reason(label: &str) -> String {
    format!(
        "This file has the standard layout, but the project's {label} schema describes a different one."
    )
}

fn dataset_label(
    id: &DataSetId,
    strings: &ClientStringSchema,
    project: Option<&Project>,
) -> String {
    match id {
        DataSetId::Table(table) => table_label(table, project),
        DataSetId::Map(id) => format!("Map {id}"),
        DataSetId::Quest(id) => format!("Quest {id}"),
        DataSetId::Graphics(file) => {
            let name = eostudio_core::gfx_lib::default_library_name(file).unwrap_or(file.as_str());
            format!("Graphics: {name}")
        }
        DataSetId::ClientText(stem) => {
            let title = strings
                .table(stem)
                .map(|table| table.title.clone())
                .unwrap_or_else(|| stem.clone());
            format!("Client Text: {title}")
        }
        DataSetId::ClientHelp(stem) => format!("Help: {stem}"),
        DataSetId::BuiltinArenas => "Arenas built into the original server".to_owned(),
        DataSetId::Formulas => "Combat Formulas".to_owned(),
        DataSetId::OtherFiles(kind) => kind.label().to_owned(),
        DataSetId::Config(_) => "Client Configuration".to_owned(),
        DataSetId::Unknown(path) => path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned(),
    }
}

fn row_sort_key(id: &DataSetId) -> (u8, u32, String) {
    match id {
        DataSetId::Table(table) => {
            let order = presets::TABLE_NAMES
                .iter()
                .position(|name| *name == table)
                .map(|index| index as u32 + 4)
                .unwrap_or(3);
            (0, order, table.clone())
        }
        DataSetId::Map(id) => (1, *id, String::new()),
        DataSetId::Quest(id) => (2, *id, String::new()),
        DataSetId::Graphics(file) => (
            3,
            eostudio_core::gfx_lib::library_number(file).unwrap_or(999),
            file.clone(),
        ),
        DataSetId::ClientText(stem) => {
            let number = stem
                .strip_prefix("dat")
                .and_then(|digits| digits.parse::<u32>().ok())
                .unwrap_or(999);
            (4, number, stem.clone())
        }
        DataSetId::ClientHelp(stem) => (5, 0, stem.to_ascii_lowercase()),
        DataSetId::BuiltinArenas => {
            let order = presets::TABLE_NAMES
                .iter()
                .position(|name| *name == "arenas")
                .map(|index| index as u32 + 4)
                .unwrap_or(99);
            (0, order + 1, String::new())
        }
        DataSetId::Formulas => (6, 0, String::new()),
        DataSetId::OtherFiles(kind) => (7, kind.order(), String::new()),
        DataSetId::Config(path) => (8, 0, path.clone()),
        DataSetId::Unknown(path) => (9, 0, path.clone()),
    }
}

fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn normalized_relative(relative: &str) -> String {
    relative
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_owned()
}

fn preset_candidates_for(table: &str, layout: &str, bytes: &[u8]) -> (Vec<String>, Option<String>) {
    let mut matched = Vec::new();
    let mut first_error = None;
    for preset in presets::preset_names() {
        let Some(schema) = presets::load_table(preset, table) else {
            continue;
        };
        match codec::decode(&schema, layout, bytes) {
            Ok(_) => matched.push((*preset).to_owned()),
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(error.to_string());
                }
            }
        }
    }
    (matched, first_error)
}

fn skipped_file(
    input: &InputFile,
    dataset: DataSetId,
    format: DetectedFormat,
    reason: String,
) -> DetectedFile {
    DetectedFile {
        source_path: input.path.clone(),
        relative: normalized_relative(&input.relative),
        origin: input.origin.clone(),
        import_path: String::new(),
        dataset,
        format,
        modified: input.modified,
        content_hash: hash_bytes(&input.bytes),
        preset_candidates: Vec::new(),
        skipped_reason: Some(reason),
        can_be_passthrough: false,
        other_folder: None,
    }
}

fn not_recognised(input: &InputFile, reason: String) -> DetectedFile {
    skipped_file(
        input,
        DataSetId::Unknown(input.path.clone()),
        DetectedFormat::NotRecognised,
        reason,
    )
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn map_bytes_valid(project: Option<&Project>, bytes: &[u8]) -> bool {
    let schema = project
        .and_then(Project::map_schema)
        .cloned()
        .or_else(|| presets::load_table(presets::DEFAULT_PRESET, "maps"));
    let Some(schema) = schema else {
        return false;
    };
    decode_map(&schema, EMF_LAYOUT, "", bytes).is_ok()
}

/// Detects one file's format, data set and schema-preset candidates using the
/// built-in presets.
///
/// Pure over bytes: the app reads files and walks folders; this never touches
/// the filesystem.
pub fn detect_file(input: &InputFile) -> DetectedFile {
    detect_file_with(input, None)
}

/// Detects one file using an open project's schemas when present, otherwise
/// the built-in presets.
pub fn detect_file_with(input: &InputFile, project: Option<&Project>) -> DetectedFile {
    detect_file_impl(input, project)
}

/// Detects one file using an open project's schemas when present.
pub fn detect_file_in_project(input: &InputFile, project: &Project) -> DetectedFile {
    detect_file_with(input, Some(project))
}

fn match_project_file(
    project: &Project,
    relative: &str,
    lower_name: &str,
) -> Option<eostudio_core::schema::FileMatch> {
    let map = FileMap::for_project(project);
    let rel = crate::paths::lower_path(relative);
    if let Some(matched) = map.classify(&rel) {
        return Some(matched);
    }
    if let Some(matched) = map.classify(&format!("pub/{lower_name}")) {
        return Some(matched);
    }
    for entry in map.entries() {
        let dir = entry
            .file
            .rsplit_once('/')
            .map(|(dir, _)| dir)
            .unwrap_or("");
        let candidate = if dir.is_empty() {
            lower_name.to_owned()
        } else {
            format!("{dir}/{lower_name}")
        };
        if let Some(part) = entry.matches_path(&candidate) {
            return Some(eostudio_core::schema::FileMatch {
                table: entry.table.clone(),
                layout: entry.layout.clone(),
                part,
                path: entry.part_path(part),
                entry: entry.clone(),
            });
        }
    }
    None
}

fn match_built_in_file(
    map: &FileMap,
    lower_name: &str,
) -> Option<eostudio_core::schema::FileMatch> {
    if let Some(matched) = map.classify(&format!("pub/{lower_name}")) {
        return Some(matched);
    }
    map.entries().iter().find_map(|entry| {
        let dir = entry
            .file
            .rsplit_once('/')
            .map(|(dir, _)| dir)
            .unwrap_or("");
        let candidate = if dir.is_empty() {
            lower_name.to_owned()
        } else {
            format!("{dir}/{lower_name}")
        };
        entry
            .matches_path(&candidate)
            .map(|part| eostudio_core::schema::FileMatch {
                table: entry.table.clone(),
                layout: entry.layout.clone(),
                part,
                path: entry.part_path(part),
                entry: entry.clone(),
            })
    })
}

fn detect_file_impl(input: &InputFile, project: Option<&Project>) -> DetectedFile {
    let relative = normalized_relative(&input.relative);
    let name = basename(&relative).to_owned();
    let lower = name.to_ascii_lowercase();
    let content_hash = hash_bytes(&input.bytes);

    // Per-user client configuration: recognised, deliberately skipped.
    if lower == "setup.ini" {
        return skipped_file(
            input,
            DataSetId::Config(input.path.clone()),
            DetectedFormat::ClientConfig,
            "Per-user client configuration is not tracked.".to_owned(),
        );
    }

    // Project files: any table layout file in the open project (built-in or
    // custom) is recognized. Without a project, the built-in preset files are
    // recognized from `pub/` or the root.
    if let Some(project) = project {
        if let Some(matched) = match_project_file(project, &relative, &lower) {
            let table = matched.table.clone();
            let label = table_label(&table, Some(project));
            let decoded = match project.schema(&table) {
                Some(schema) => codec::decode(schema, &matched.layout, &input.bytes)
                    .map(|_| ())
                    .map_err(|error| error.to_string()),
                None => Err(format!("the project has no {label} schema")),
            };
            if let Err(error) = decoded {
                let (preset_matched, _) =
                    preset_candidates_for(&table, &matched.layout, &input.bytes);
                if !preset_matched.is_empty() {
                    return not_recognised(
                        input,
                        standard_layout_reason(&schema_label(&table, Some(project))),
                    );
                }
                let kind = if matched.layout == deep::DEEP_LAYOUT {
                    "Deep"
                } else {
                    "pub"
                };
                return not_recognised(
                    input,
                    format!(
                        "Could not read {} as a {label} {kind} file: {error}",
                        input.path
                    ),
                );
            }
            let format = if matched.layout == deep::DEEP_LAYOUT {
                DetectedFormat::DeepServer
            } else {
                DetectedFormat::VanillaPub
            };
            return DetectedFile {
                source_path: input.path.clone(),
                relative,
                origin: input.origin.clone(),
                import_path: matched.path,
                dataset: DataSetId::Table(table),
                format,
                modified: input.modified,
                content_hash,
                preset_candidates: Vec::new(),
                skipped_reason: None,
                can_be_passthrough: false,
                other_folder: None,
            };
        }
    } else {
        let map = FileMap::for_preset(presets::DEFAULT_PRESET);
        if let Some(matched) = match_built_in_file(&map, &lower) {
            let table = matched.table.clone();
            let label = table_label(&table, None);
            let (preset_matched, error) =
                preset_candidates_for(&table, &matched.layout, &input.bytes);
            if preset_matched.is_empty() {
                let kind = if matched.layout == deep::DEEP_LAYOUT {
                    "Deep"
                } else {
                    "pub"
                };
                return not_recognised(
                    input,
                    format!(
                        "Could not read {} as a {label} {kind} file: {}",
                        input.path,
                        error.unwrap_or_else(|| "unknown format".to_owned())
                    ),
                );
            }
            let format = if matched.layout == deep::DEEP_LAYOUT {
                DetectedFormat::DeepServer
            } else {
                DetectedFormat::VanillaPub
            };
            return DetectedFile {
                source_path: input.path.clone(),
                relative,
                origin: input.origin.clone(),
                import_path: matched.path,
                dataset: DataSetId::Table(table),
                format,
                modified: input.modified,
                content_hash,
                preset_candidates: preset_matched,
                skipped_reason: None,
                can_be_passthrough: false,
                other_folder: None,
            };
        }
    }

    // Client EGF graphics libraries (`gfxNNN.egf`).
    if let Some(stem) = lower.strip_suffix(".egf")
        && let Some(digits) = stem.strip_prefix("gfx")
        && is_digits(digits)
    {
        let library_stem = stem.to_owned();
        match eostudio_egf::inspect(&input.bytes) {
            Ok(_) => {
                return DetectedFile {
                    source_path: input.path.clone(),
                    relative,
                    origin: input.origin.clone(),
                    import_path: format!("gfx/{library_stem}.egf"),
                    dataset: DataSetId::Graphics(library_stem),
                    format: DetectedFormat::ClientGraphics,
                    modified: input.modified,
                    content_hash,
                    preset_candidates: Vec::new(),
                    skipped_reason: None,
                    can_be_passthrough: false,
                    other_folder: None,
                };
            }
            Err(error) => {
                return not_recognised(
                    input,
                    format!(
                        "Could not read {} as an EGF graphics file: {error}",
                        input.path
                    ),
                );
            }
        }
    }

    // Client EDF string tables (`dat001.edf` .. `dat012.edf`).
    if let Some(stem) = lower.strip_suffix(".edf")
        && let Some(digits) = stem.strip_prefix("dat")
        && digits.len() == 3
        && is_digits(digits)
    {
        let string_stem = stem.to_owned();
        if let Some(project) = project {
            let standard = || {
                edf::encoding_for_file(&lower)
                    .map(|encoding| edf::EdfFile::decode(encoding, &input.bytes))
            };
            match project.string_schema.table(&string_stem).cloned() {
                Some(table) => match edf::EdfFile::decode(table.encoding, &input.bytes) {
                    Ok(_) => {
                        let derived = table.is_derived();
                        return DetectedFile {
                            source_path: input.path.clone(),
                            relative,
                            origin: input.origin.clone(),
                            import_path: format!("data/{string_stem}.edf"),
                            dataset: DataSetId::ClientText(string_stem),
                            format: DetectedFormat::ClientText,
                            modified: input.modified,
                            content_hash,
                            preset_candidates: Vec::new(),
                            skipped_reason: derived.then(|| {
                                "Generated from Credits on export; not stored.".to_owned()
                            }),
                            can_be_passthrough: false,
                            other_folder: None,
                        };
                    }
                    Err(error) => {
                        if standard().is_some_and(|result| result.is_ok()) {
                            let label = if table.title.is_empty() {
                                "Client Text"
                            } else {
                                table.title.as_str()
                            };
                            return not_recognised(input, standard_layout_reason(label));
                        }
                        return not_recognised(
                            input,
                            format!("Could not read {} as an EDF text file: {error}", input.path),
                        );
                    }
                },
                None => {
                    if let Some(result) = standard() {
                        if result.is_ok() {
                            let label = default_string_schema()
                                .table(&string_stem)
                                .map(|table| table.title.clone())
                                .filter(|title| !title.is_empty())
                                .unwrap_or_else(|| "Client Text".to_owned());
                            return not_recognised(input, standard_layout_reason(&label));
                        }
                        let error = result.err().map(|error| error.to_string());
                        return not_recognised(
                            input,
                            format!(
                                "Could not read {} as an EDF text file: {}",
                                input.path,
                                error.unwrap_or_else(|| "unknown format".to_owned())
                            ),
                        );
                    }
                }
            }
        } else if edf::encoding_for_file(&lower).is_some() {
            if let Err(error) = edf::decode_file(&lower, &input.bytes) {
                return not_recognised(
                    input,
                    format!("Could not read {} as an EDF text file: {error}", input.path),
                );
            }
            let strings = default_string_schema();
            let derived = strings
                .table(&string_stem)
                .is_some_and(|table| table.is_derived());
            return DetectedFile {
                source_path: input.path.clone(),
                relative,
                origin: input.origin.clone(),
                import_path: format!("data/{string_stem}.edf"),
                dataset: DataSetId::ClientText(string_stem),
                format: DetectedFormat::ClientText,
                modified: input.modified,
                content_hash,
                preset_candidates: Vec::new(),
                skipped_reason: derived
                    .then(|| "Generated from Credits on export; not stored.".to_owned()),
                can_be_passthrough: false,
                other_folder: None,
            };
        }
    }

    // Client EHF help pages (`*.ehf`).
    if lower.ends_with(".ehf") && name.len() > 4 {
        match ehf::EhfPage::decode(&input.bytes) {
            Ok(_) => {
                let stem = name[..name.len() - 4].to_owned();
                return DetectedFile {
                    source_path: input.path.clone(),
                    relative,
                    origin: input.origin.clone(),
                    import_path: format!("help/{name}"),
                    dataset: DataSetId::ClientHelp(stem),
                    format: DetectedFormat::ClientHelp,
                    modified: input.modified,
                    content_hash,
                    preset_candidates: Vec::new(),
                    skipped_reason: None,
                    can_be_passthrough: false,
                    other_folder: None,
                };
            }
            Err(error) => {
                return not_recognised(
                    input,
                    format!("Could not read {} as an EHF help page: {error}", input.path),
                );
            }
        }
    }

    // EMF maps (`NNNNN.emf`; all server formats share the same file).
    if let Some(stem) = lower.strip_suffix(".emf") {
        if !is_digits(stem) {
            let mut file = not_recognised(
                input,
                format!(
                    "{} is an EMF file, but its name is not a map number.",
                    input.path
                ),
            );
            // A valid map with another name (for example 00005christmas.emf)
            // is kept verbatim inside a data folder, like the command line.
            file.can_be_passthrough = map_bytes_valid(project, &input.bytes);
            return file;
        }
        let Some(id) = stem.parse::<u32>().ok() else {
            return not_recognised(input, format!("{} has an invalid map number.", input.path));
        };
        if id == 0 {
            return not_recognised(
                input,
                format!(
                    "{}: map id 0 is reserved and cannot be imported.",
                    input.path
                ),
            );
        }
        let decoded = if let Some(project) = project {
            match project.map_schema() {
                Some(schema) => decode_map(schema, EMF_LAYOUT, &lower, &input.bytes)
                    .map(|_| ())
                    .map_err(|error| error.to_string()),
                None => Err("The maps schema is missing.".to_owned()),
            }
        } else {
            let Some(schema) = presets::load_table(presets::DEFAULT_PRESET, "maps") else {
                return not_recognised(input, "The maps schema is missing.".to_owned());
            };
            decode_map(&schema, EMF_LAYOUT, &lower, &input.bytes)
                .map(|_| ())
                .map_err(|error| error.to_string())
        };
        if let Err(error) = decoded {
            if project.is_some()
                && presets::load_table(presets::DEFAULT_PRESET, "maps").is_some_and(|schema| {
                    decode_map(&schema, EMF_LAYOUT, &lower, &input.bytes).is_ok()
                })
            {
                return not_recognised(input, standard_layout_reason("Map"));
            }
            return not_recognised(
                input,
                format!("Could not read {} as an EMF map: {error}", input.path),
            );
        }
        return DetectedFile {
            source_path: input.path.clone(),
            relative,
            origin: input.origin.clone(),
            import_path: format!("maps/{lower}"),
            dataset: DataSetId::Map(id),
            format: DetectedFormat::Map,
            modified: input.modified,
            content_hash,
            preset_candidates: Vec::new(),
            skipped_reason: None,
            can_be_passthrough: false,
            other_folder: None,
        };
    }

    // Queests: EO+ `.eqf` (EOSERV/Deep) and original `.txt` / `.oqf` (Vanilla).
    if lower.ends_with(".eqf") {
        let head = name.split('.').next().unwrap_or(name.as_str());
        if let Ok(id) = head.parse::<u32>()
            && !head.is_empty()
            && id <= i32::MAX as u32
        {
            return DetectedFile {
                source_path: input.path.clone(),
                relative,
                origin: input.origin.clone(),
                import_path: format!("quests/{head}.eqf"),
                dataset: DataSetId::Quest(id),
                format: DetectedFormat::QuestEoplus,
                modified: input.modified,
                content_hash,
                preset_candidates: Vec::new(),
                skipped_reason: None,
                can_be_passthrough: false,
                other_folder: None,
            };
        }
        return not_recognised(
            input,
            format!(
                "{} is a quest file, but its name is not a quest number.",
                input.path
            ),
        );
    }
    if let Some(extension) = [".txt", ".oqf"]
        .into_iter()
        .find(|extension| lower.ends_with(extension))
    {
        let stem = &name[..name.len() - extension.len()];
        if is_digits(stem)
            && let Ok(id) = stem.parse::<u32>()
        {
            return DetectedFile {
                source_path: input.path.clone(),
                relative,
                origin: input.origin.clone(),
                import_path: format!("quests/{stem}.txt"),
                dataset: DataSetId::Quest(id),
                format: DetectedFormat::QuestOriginal,
                modified: input.modified,
                content_hash,
                preset_candidates: Vec::new(),
                skipped_reason: None,
                can_be_passthrough: false,
                other_folder: None,
            };
        }
    }

    // REOSERV arena settings (`config/Arenas.ron`, `Arenas.local.ron`,
    // `arenas.toml` / `Arenas.toml`).
    if let Some(canonical) = reoserv_arena_import_path(&relative) {
        match crate::reoserv::validate_arena_file(&relative, &input.bytes) {
            Ok(()) => {
                return DetectedFile {
                    source_path: input.path.clone(),
                    relative,
                    origin: input.origin.clone(),
                    import_path: canonical,
                    dataset: DataSetId::Table("arenas".to_owned()),
                    format: DetectedFormat::ReoservData,
                    modified: input.modified,
                    content_hash,
                    preset_candidates: Vec::new(),
                    skipped_reason: None,
                    can_be_passthrough: false,
                    other_folder: None,
                };
            }
            Err(error) => {
                return not_recognised(
                    input,
                    format!(
                        "Could not read {} as REOSERV arena settings: {error}",
                        input.path
                    ),
                );
            }
        }
    }

    // EOSERV / etheos INI data files.
    if let Some(table) = eoserv_table_for_ini(&lower) {
        let name = lower.as_str();
        match eoserv::ini::IniDocument::parse_bytes(name, &input.bytes) {
            Ok(_) => {
                let dataset = match table {
                    Some(table) => DataSetId::Table(table.to_owned()),
                    None => DataSetId::Formulas,
                };
                return DetectedFile {
                    source_path: input.path.clone(),
                    relative,
                    origin: input.origin.clone(),
                    import_path: lower,
                    dataset,
                    format: DetectedFormat::EoservData,
                    modified: input.modified,
                    content_hash,
                    preset_candidates: Vec::new(),
                    skipped_reason: None,
                    can_be_passthrough: false,
                    other_folder: None,
                };
            }
            Err(error) => {
                return not_recognised(
                    input,
                    format!(
                        "Could not read {} as an EOSERV data file: {error}",
                        input.path
                    ),
                );
            }
        }
    }

    // Anything else is listed and skipped with a plain reason. Plain unknown
    // files may still be kept verbatim when they sit inside a data folder.
    let mut file = if lower.ends_with(".egf") {
        not_recognised(
            input,
            format!(
                "{} is an EGF file whose name is not gfxNNN.egf.",
                input.path
            ),
        )
    } else if lower.ends_with(".edf") {
        not_recognised(
            input,
            format!(
                "{} is an EDF file whose name is not dat001.edf to dat012.edf.",
                input.path
            ),
        )
    } else if lower.ends_with(".ehf") {
        not_recognised(
            input,
            format!("{} is not a recognized help page.", input.path),
        )
    } else if lower.ends_with(".ini") {
        not_recognised(
            input,
            format!("{} is not a recognized data file.", input.path),
        )
    } else {
        not_recognised(
            input,
            format!(
                "{} is not a recognized Endless Online data file.",
                input.path
            ),
        )
    };
    file.can_be_passthrough = !matches!(lower.rsplit('.').next(), Some("egf" | "edf" | "ehf"));
    file
}

fn reoserv_arena_import_path(relative: &str) -> Option<String> {
    let lower = crate::paths::lower_path(relative);
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    match base {
        "arenas.ron" => Some("config/Arenas.ron".to_owned()),
        "arenas.local.ron" => Some("config/Arenas.local.ron".to_owned()),
        "arenas.toml" => Some("config/Arenas.toml".to_owned()),
        "arenas.local.toml" => Some("config/Arenas.local.toml".to_owned()),
        _ => None,
    }
}

fn eoserv_table_for_ini(name: &str) -> Option<Option<&'static str>> {
    match name {
        "shops.ini" => Some(Some("shops")),
        "skills.ini" => Some(Some("skill_masters")),
        "drops.ini" => Some(Some("drops")),
        "home.ini" => Some(Some("inns")),
        "speech.ini" => Some(Some("talk")),
        "formulas.ini" => Some(None),
        "arenas.ini" => Some(Some("arenas")),
        _ => None,
    }
}

fn other_marker(file: &DetectedFile) -> Option<(String, OtherFileKind, bool)> {
    match file.format {
        DetectedFormat::ClientGraphics
        | DetectedFormat::ClientText
        | DetectedFormat::ClientHelp => {
            Some((file.import_path.clone(), OtherFileKind::Client, false))
        }
        DetectedFormat::DeepServer => Some((file.import_path.clone(), OtherFileKind::Deep, true)),
        DetectedFormat::EoservData | DetectedFormat::QuestEoplus => {
            Some((file.import_path.clone(), OtherFileKind::Eoserv, false))
        }
        DetectedFormat::QuestOriginal => {
            Some((file.import_path.clone(), OtherFileKind::Server, false))
        }
        DetectedFormat::VanillaPub => match &file.dataset {
            DataSetId::Table(table)
                if matches!(
                    table.as_str(),
                    "shops" | "skill_masters" | "drops" | "inns" | "talk"
                ) =>
            {
                Some((file.import_path.clone(), OtherFileKind::Server, true))
            }
            _ => None,
        },
        _ => None,
    }
}

fn marker_folder(relative: &str, canonical: &str, allow_root_name: bool) -> Option<String> {
    let rel_lower = relative.to_ascii_lowercase();
    let canonical_lower = canonical.to_ascii_lowercase();
    if rel_lower == canonical_lower {
        return Some(String::new());
    }
    let suffix = format!("/{canonical_lower}");
    if let Some(prefix) = rel_lower.strip_suffix(&suffix) {
        return Some(relative[..prefix.len()].to_owned());
    }
    if allow_root_name {
        let name = canonical_lower
            .rsplit('/')
            .next()
            .unwrap_or(&canonical_lower);
        if rel_lower == name {
            return Some(String::new());
        }
        let suffix = format!("/{name}");
        if let Some(prefix) = rel_lower.strip_suffix(&suffix) {
            return Some(relative[..prefix.len()].to_owned());
        }
    }
    None
}

#[derive(Debug, Clone, Copy, Default)]
struct MarkerSet {
    client: bool,
    server: bool,
    eoserv: bool,
    deep: bool,
}

impl MarkerSet {
    fn add(&mut self, kind: OtherFileKind) {
        match kind {
            OtherFileKind::Client => self.client = true,
            OtherFileKind::Server => self.server = true,
            OtherFileKind::Eoserv => self.eoserv = true,
            OtherFileKind::Deep => self.deep = true,
        }
    }

    fn kind(self) -> Option<OtherFileKind> {
        if self.deep {
            Some(OtherFileKind::Deep)
        } else if self.eoserv {
            Some(OtherFileKind::Eoserv)
        } else if self.client {
            Some(OtherFileKind::Client)
        } else if self.server {
            Some(OtherFileKind::Server)
        } else {
            None
        }
    }
}

fn folder_handles(kind: OtherFileKind, file: &DetectedFile) -> bool {
    match kind {
        OtherFileKind::Client => {
            matches!(
                file.format,
                DetectedFormat::ClientGraphics
                    | DetectedFormat::ClientText
                    | DetectedFormat::ClientHelp
            ) || matches!(
                (&file.format, &file.dataset),
                (DetectedFormat::VanillaPub, DataSetId::Table(table))
                    if matches!(table.as_str(), "items" | "npcs" | "spells" | "classes")
            )
        }
        OtherFileKind::Server => matches!(
            file.format,
            DetectedFormat::VanillaPub | DetectedFormat::Map | DetectedFormat::QuestOriginal
        ),
        OtherFileKind::Eoserv => matches!(
            file.format,
            DetectedFormat::EoservData
                | DetectedFormat::QuestEoplus
                | DetectedFormat::VanillaPub
                | DetectedFormat::Map
        ),
        OtherFileKind::Deep => matches!(
            file.format,
            DetectedFormat::DeepServer
                | DetectedFormat::QuestEoplus
                | DetectedFormat::VanillaPub
                | DetectedFormat::Map
        ),
    }
}

fn nearest_other_folder(
    file: &DetectedFile,
    folders: &BTreeMap<(String, String), OtherFileKind>,
) -> Option<(String, OtherFileKind)> {
    let mut current = match file.relative.rfind('/') {
        Some(index) => &file.relative[..index],
        None => "",
    };
    loop {
        if let Some(kind) = folders.get(&(file.origin.clone(), current.to_owned())) {
            return Some((current.to_owned(), *kind));
        }
        if current.is_empty() {
            return None;
        }
        current = match current.rfind('/') {
            Some(index) => &current[..index],
            None => "",
        };
    }
}

/// Marks unknown files and files of another format that sit inside a data
/// folder as the folder's "Other ... Files" data set.
///
/// The folder kinds come from the data files already recognized in it. Files
/// that look like data but cannot be read, per-user configuration and `.egf`
/// files with unknown names stay skipped.
pub fn classify_other_files(files: &mut Vec<DetectedFile>) {
    let mut markers: BTreeMap<(String, String), MarkerSet> = BTreeMap::new();
    for file in files.iter() {
        let Some((canonical, kind, allow_root_name)) = other_marker(file) else {
            continue;
        };
        let Some(folder) = marker_folder(&file.relative, &canonical, allow_root_name) else {
            continue;
        };
        markers
            .entry((file.origin.clone(), folder))
            .or_default()
            .add(kind);
    }
    let folders: BTreeMap<(String, String), OtherFileKind> = markers
        .into_iter()
        .filter_map(|(key, set)| set.kind().map(|kind| (key, kind)))
        .collect();
    if folders.is_empty() {
        return;
    }
    let mut additions = Vec::new();
    for file in files.iter_mut() {
        if matches!(file.format, DetectedFormat::Other(_)) {
            continue;
        }
        let Some((folder, kind)) = nearest_other_folder(file, &folders) else {
            continue;
        };
        let import_path = if folder.is_empty() {
            file.relative.clone()
        } else {
            file.relative
                .strip_prefix(&folder)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(&file.relative)
                .to_owned()
        };
        if file.format == DetectedFormat::NotRecognised {
            if !(file.skipped_reason.is_some() && file.can_be_passthrough) {
                continue;
            }
            file.dataset = DataSetId::OtherFiles(kind);
            file.format = DetectedFormat::Other(kind);
            file.import_path = import_path;
            file.skipped_reason = None;
            file.preset_candidates.clear();
            file.can_be_passthrough = false;
            file.other_folder = Some(folder);
        } else if file.skipped_reason.is_none() && !folder_handles(kind, file) {
            // Keep the recognised row for formats EO Studio edits too, and
            // add the file to the folder's other-files set so exporting the
            // folder keeps everything the format's own import keeps.
            let mut extra = file.clone();
            extra.dataset = DataSetId::OtherFiles(kind);
            extra.format = DetectedFormat::Other(kind);
            extra.import_path = import_path;
            extra.skipped_reason = None;
            extra.preset_candidates.clear();
            extra.can_be_passthrough = false;
            extra.other_folder = Some(folder);
            additions.push(extra);
        }
    }
    files.extend(additions);
}

/// Groups detected files into one row per data set and works out conflicts
/// and the schema preset.
pub fn discover(files: &[DetectedFile]) -> Discovery {
    discover_with(files, None)
}

/// Like [`discover`], naming client string tables from the open project's
/// schema when present.
pub fn discover_with(files: &[DetectedFile], project: Option<&Project>) -> Discovery {
    let strings = project
        .map(|project| project.string_schema.clone())
        .unwrap_or_else(default_string_schema);
    let mut rows_by_id: BTreeMap<DataSetId, DiscoveryRow> = BTreeMap::new();
    let mut schema_matches: Option<BTreeSet<String>> = None;

    for file in files {
        if !file.is_skipped() && !file.preset_candidates.is_empty() {
            let candidates: BTreeSet<String> = file.preset_candidates.iter().cloned().collect();
            schema_matches = Some(match schema_matches {
                None => candidates,
                Some(previous) => previous.intersection(&candidates).cloned().collect(),
            });
        }
        if file.is_skipped() {
            rows_by_id.insert(
                file.dataset.clone(),
                DiscoveryRow {
                    id: file.dataset.clone(),
                    label: dataset_label(&file.dataset, &strings, project),
                    candidates: Vec::new(),
                    default_candidate: 0,
                    identical: false,
                    format: file.format,
                    source_path: Some(file.source_path.clone()),
                    source_relative: Some(file.relative.clone()),
                    skipped_reason: file
                        .skipped_reason
                        .clone()
                        .or_else(|| Some("This file is skipped.".to_owned())),
                },
            );
            continue;
        }

        let row = rows_by_id
            .entry(file.dataset.clone())
            .or_insert_with(|| DiscoveryRow {
                id: file.dataset.clone(),
                label: dataset_label(&file.dataset, &strings, project),
                candidates: Vec::new(),
                default_candidate: 0,
                identical: false,
                format: file.format,
                source_path: None,
                source_relative: None,
                skipped_reason: None,
            });
        let candidate = row.candidates.iter_mut().find(|candidate| {
            candidate.origin == file.origin
                && candidate.format == file.format
                && candidate.other_folder == file.other_folder
        });
        let entry = SourceFileEntry {
            source_path: file.source_path.clone(),
            import_path: file.import_path.clone(),
            relative: file.relative.clone(),
            content_hash: file.content_hash.clone(),
        };
        match candidate {
            Some(candidate) => {
                candidate.files.push(entry);
                candidate.modified = match (candidate.modified, file.modified) {
                    (Some(left), Some(right)) => Some(left.max(right)),
                    (Some(left), None) => Some(left),
                    (None, Some(right)) => Some(right),
                    (None, None) => None,
                };
            }
            None => row.candidates.push(SourceCandidate {
                format: file.format,
                origin: file.origin.clone(),
                files: vec![entry],
                modified: file.modified,
                content_hash: String::new(),
                other_folder: file.other_folder.clone(),
            }),
        }
    }

    let mut rows: Vec<DiscoveryRow> = rows_by_id.into_values().collect();
    for row in &mut rows {
        if row.candidates.is_empty() {
            continue;
        }
        for candidate in &mut row.candidates {
            candidate.content_hash = candidate.content();
        }
        let mut chosen = 0usize;
        let mut best = row.candidates[0].modified.unwrap_or(0);
        for (index, candidate) in row.candidates.iter().enumerate().skip(1) {
            let modified = candidate.modified.unwrap_or(0);
            if modified > best {
                best = modified;
                chosen = index;
            }
        }
        row.default_candidate = chosen;
        row.format = row.candidates[chosen].format;
        row.identical = row.candidates.len() > 1
            && row
                .candidates
                .iter()
                .all(|candidate| candidate.content_hash == row.candidates[0].content_hash);
    }
    // Importable rows come first; skipped rows follow, with the kept
    // "Other ... Files" rows last among the importable ones.
    rows.sort_by_key(|row| (row.skipped_reason.is_some(), row_sort_key(&row.id)));

    let preset = preset_detection(schema_matches);
    Discovery { rows, preset }
}

fn preset_detection(schema_matches: Option<BTreeSet<String>>) -> PresetDetection {
    let Some(matched) = schema_matches else {
        return PresetDetection {
            detected: Some(presets::DEFAULT_PRESET.to_owned()),
            choices: presets::preset_names()
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            notes: vec![format!(
                "No schema-specific files were added; using {}.",
                presets::DEFAULT_PRESET
            )],
        };
    };
    if matched.len() == 1 {
        let preset = matched.into_iter().next().unwrap_or_default();
        return PresetDetection {
            detected: Some(preset.clone()),
            choices: vec![preset],
            notes: Vec::new(),
        };
    }
    if matched.len() > 1 {
        let names_ordered: Vec<String> = presets::preset_names()
            .iter()
            .filter(|name| matched.contains(**name))
            .map(|name| (*name).to_owned())
            .collect();
        let note = match names_ordered.as_slice() {
            [first, second] => format!(
                "Both {first} and {second} can read the added files; choose the game version."
            ),
            names => format!(
                "{} all parse the added files; choose the game version.",
                names.join(", ")
            ),
        };
        return PresetDetection {
            detected: None,
            choices: names_ordered,
            notes: vec![note],
        };
    }
    // Files parsed individually but no single preset parses them all.
    PresetDetection {
        detected: None,
        choices: presets::preset_names()
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        notes: vec!["No single game version parses every file; choose one.".to_owned()],
    }
}

/// Detects a batch of files and builds the dialog rows.
pub fn detect(input: &[InputFile]) -> Discovery {
    detect_with(input, None)
}

/// Detects a batch of files using an open project's schemas when present.
pub fn detect_with(input: &[InputFile], project: Option<&Project>) -> Discovery {
    let mut files: Vec<DetectedFile> = input
        .iter()
        .map(|file| detect_file_with(file, project))
        .collect();
    classify_other_files(&mut files);
    let mut discovery = discover_with(&files, project);
    add_builtin_arenas_row(&mut discovery, &files);
    discovery
}

/// Offers the original server's five built-in arenas as one row, unchecked by
/// default, when a vanilla server folder has no arena file of its own.
pub fn add_builtin_arenas_row(discovery: &mut Discovery, files: &[DetectedFile]) {
    if discovery.rows.iter().any(|row| {
        row.id == DataSetId::Table("arenas".to_owned()) || row.id == DataSetId::BuiltinArenas
    }) {
        return;
    }
    let mut vanilla_server = false;
    for file in files {
        match file.format {
            DetectedFormat::Map | DetectedFormat::QuestOriginal => vanilla_server = true,
            DetectedFormat::VanillaPub => {
                if let DataSetId::Table(table) = &file.dataset
                    && matches!(
                        table.as_str(),
                        "shops" | "skill_masters" | "drops" | "inns" | "talk"
                    )
                {
                    vanilla_server = true;
                }
                if file.import_path.starts_with("pub/")
                    && matches!(file.dataset, DataSetId::Table(_))
                {
                    vanilla_server = true;
                }
            }
            DetectedFormat::EoservData
            | DetectedFormat::DeepServer
            | DetectedFormat::ReoservData
            | DetectedFormat::QuestEoplus => return,
            _ => {}
        }
    }
    if !vanilla_server {
        return;
    }
    discovery.rows.push(DiscoveryRow {
        id: DataSetId::BuiltinArenas,
        label: "Arenas built into the original server".to_owned(),
        candidates: vec![SourceCandidate {
            format: DetectedFormat::BuiltinArenas,
            origin: "Original server".to_owned(),
            files: Vec::new(),
            modified: None,
            content_hash: "builtin-arenas".to_owned(),
            other_folder: None,
        }],
        default_candidate: 0,
        identical: false,
        format: DetectedFormat::BuiltinArenas,
        source_path: None,
        source_relative: None,
        skipped_reason: None,
    });
    discovery
        .rows
        .sort_by_key(|row| (row.skipped_reason.is_some(), row_sort_key(&row.id)));
}

/// Detects a batch of files using an open project's schemas.
pub fn detect_in_project(input: &[InputFile], project: &Project) -> Discovery {
    detect_with(input, Some(project))
}

/// Whether the open project already holds this data set.
pub fn dataset_exists_in_project(project: &Project, id: &DataSetId) -> bool {
    match id {
        DataSetId::Table(table) => {
            let attached = project
                .attached
                .get(table)
                .is_some_and(|owners| owners.values().any(|records| !records.is_empty()));
            let standalone = project
                .tables
                .get(table)
                .is_some_and(|records| !records.is_empty());
            attached || standalone
        }
        DataSetId::Map(id) => project
            .lock
            .table("maps")
            .and_then(|lock| lock.key_of(*id))
            .is_some_and(|key| project.map_documents.contains_key(key)),
        DataSetId::Quest(id) => {
            if *id == 0 {
                project
                    .quests
                    .keys()
                    .any(|key| key.as_str() == "quest_0000")
            } else {
                project
                    .lock
                    .table("quests")
                    .and_then(|lock| lock.key_of(*id))
                    .is_some_and(|key| project.quests.contains_key(key))
            }
        }
        DataSetId::Graphics(file) => project.graphics.files.contains_key(file),
        DataSetId::ClientText(stem) => project
            .client_files
            .contains_key(&format!("strings/{stem}.toml")),
        DataSetId::ClientHelp(stem) => project
            .client_files
            .contains_key(&format!("help/{stem}.txt")),
        DataSetId::OtherFiles(kind) => {
            let prefix = format!("{}/", kind.passthrough_prefix());
            project.passthrough.keys().any(|path| {
                let Some(rest) = path.strip_prefix(&prefix) else {
                    return false;
                };
                !(*kind == OtherFileKind::Eoserv && eoserv::EOSERV_INI_FILES.contains(&rest))
            })
        }
        DataSetId::BuiltinArenas => project
            .tables
            .get("arenas")
            .is_some_and(|records| !records.is_empty()),
        DataSetId::Formulas => true,
        DataSetId::Config(_) | DataSetId::Unknown(_) => false,
    }
}

fn priority(id: &DataSetId, format: DetectedFormat) -> (u8, u32, String) {
    if matches!(
        format,
        DetectedFormat::ClientGraphics | DetectedFormat::ClientText | DetectedFormat::ClientHelp
    ) {
        return (50, 0, String::new());
    }
    match id {
        DataSetId::Map(id) => (10, *id, String::new()),
        DataSetId::Table(table) => {
            let order = match table.as_str() {
                "items" => 20,
                "npcs" => 21,
                "spells" => 22,
                "classes" => 23,
                "shops" => 24,
                "skill_masters" => 25,
                "inns" => 26,
                "drops" => 27,
                "talk" => 28,
                _ => 30,
            };
            (order, 0, table.clone())
        }
        DataSetId::BuiltinArenas => (31, 0, String::new()),
        DataSetId::Formulas => (35, 0, String::new()),
        DataSetId::Quest(id) => (40, *id, String::new()),
        DataSetId::Graphics(_) | DataSetId::ClientText(_) | DataSetId::ClientHelp(_) => {
            (50, 0, String::new())
        }
        DataSetId::OtherFiles(kind) => (55, kind.order(), String::new()),
        DataSetId::Config(_) | DataSetId::Unknown(_) => (60, 0, String::new()),
    }
}

fn extend_import_warnings(target: &mut Vec<String>, source: &[String]) {
    // Dangling-reference warnings are reported once, from the final pass over
    // the whole project, never from a partial data-set import.
    for warning in source {
        if !warning.starts_with("dangling reference") {
            target.push(warning.clone());
        }
    }
}

fn merge_sub_link(report: &mut FlowReport, sub: &eostudio_core::link::LinkReport) {
    report.link.merge_linked(sub);
}

fn add_counts(target: &mut BTreeMap<String, usize>, source: BTreeMap<String, usize>) {
    for (table, count) in source {
        if count > 0 {
            *target.entry(table).or_insert(0) += count;
        }
    }
}

fn add_other_counts(
    target: &mut BTreeMap<String, usize>,
    mut source: BTreeMap<String, usize>,
    kind: OtherFileKind,
) {
    if kind == OtherFileKind::Client {
        add_counts(target, source);
        return;
    }
    if let Some(count) = source.remove("passthrough")
        && count > 0
    {
        let key = match kind {
            OtherFileKind::Client => "passthrough",
            OtherFileKind::Server => "extra_server_files",
            OtherFileKind::Eoserv => "extra_eoserv_files",
            OtherFileKind::Deep => "extra_deep_files",
        };
        *target.entry(key.to_owned()).or_insert(0) += count;
    }
    add_counts(target, source);
}

fn is_client_batch_format(format: DetectedFormat) -> bool {
    matches!(
        format,
        DetectedFormat::ClientGraphics
            | DetectedFormat::ClientText
            | DetectedFormat::ClientHelp
            | DetectedFormat::Other(OtherFileKind::Client)
    )
}

fn first_source(selection: &SelectedDataset) -> String {
    selection
        .files
        .first()
        .map(|file| file.source_path.clone())
        .unwrap_or_else(|| selection.label.clone())
}

/// Applies the selected data sets to `project`, in dependency order, using
/// each format's importer with the chosen keep/replace policy.
pub fn import_selected(
    selections: &[SelectedDataset],
    project: &mut Project,
    progress: &mut dyn FnMut(&str, i32),
) -> Result<FlowReport, FlowError> {
    let mut order: Vec<&SelectedDataset> = selections.iter().collect();
    order.sort_by_key(|selection| priority(&selection.id, selection.format));

    let mut report = FlowReport {
        losses: LossReport::new("import", "selected files", "project"),
        ..FlowReport::default()
    };
    if order.is_empty() {
        return Err(FlowError::Message(
            "No data sets were selected for import.".to_owned(),
        ));
    }
    let total = order.len().max(1);
    let progress_done = |done: usize| 10 + (done as i32 * 70) / total as i32;

    // Maps are imported together so their keys are allocated uniquely across
    // the whole selected map set, and before inns/quests that refer to them.
    let maps: Vec<&SelectedDataset> = order
        .iter()
        .copied()
        .filter(|selection| selection.format == DetectedFormat::Map)
        .collect();
    let mut processed = 0usize;
    if !maps.is_empty() {
        let replace = maps.iter().any(|selection| selection.replace_existing);
        let policy = if replace {
            ConflictPolicy::Overwrite
        } else {
            ConflictPolicy::Skip
        };
        let source = maps
            .first()
            .map(|selection| first_source(selection))
            .unwrap_or_else(|| "maps".to_owned());
        progress(
            &format!("Importing {} map(s) from {}", maps.len(), source),
            10,
        );
        let files: Vec<VanillaFile> = maps
            .iter()
            .flat_map(|selection| {
                selection.files.iter().map(|file| VanillaFile {
                    path: file.import_path.clone(),
                    bytes: file.bytes.clone(),
                })
            })
            .collect();
        let file_label = maps
            .iter()
            .flat_map(|selection| selection.files.iter())
            .map(|file| file.source_path.clone())
            .next()
            .unwrap_or_else(|| source.clone());
        let map_report = vanilla::import_with_policy_mode(&files, project, policy, false)
            .map_err(|error| FlowError::file(&file_label, error.to_string()))?;
        add_counts(&mut report.counts, map_report.counts);
        extend_import_warnings(&mut report.warnings, &map_report.warnings);
        merge_sub_link(&mut report, &map_report.link);
        report.passthrough.extend(map_report.passthrough);
        report.conflicts.merge(map_report.conflicts);
        report.imported += maps.len();
        processed += maps.len();
        progress(
            &format!("Imported {} map(s)", maps.len()),
            progress_done(processed),
        );
    }

    // Client graphics, text tables and help pages are batched so shared
    // metadata (`help/_meta.toml`) and counters stay consistent.
    let clients: Vec<&SelectedDataset> = order
        .iter()
        .copied()
        .filter(|selection| is_client_batch_format(selection.format))
        .collect();

    for (index, selection) in order.iter().enumerate() {
        if selection.format == DetectedFormat::Map || is_client_batch_format(selection.format) {
            let _ = index;
            continue;
        }
        let base = 10 + (processed as i32 * 70) / total as i32;
        let source = selection
            .files
            .first()
            .map(|file| file.source_path.clone())
            .unwrap_or_else(|| selection.label.clone());
        progress(
            &format!("Importing {} from {}", selection.label, source),
            base,
        );
        let policy = if selection.replace_existing {
            ConflictPolicy::Overwrite
        } else {
            ConflictPolicy::Skip
        };
        let file_label = first_source(selection);
        match (selection.format, &selection.id) {
            (DetectedFormat::Other(OtherFileKind::Server), DataSetId::OtherFiles(_)) => {
                let files: Vec<VanillaFile> = selection
                    .files
                    .iter()
                    .map(|file| VanillaFile {
                        path: file.import_path.clone(),
                        bytes: file.bytes.clone(),
                    })
                    .collect();
                let vanilla_report =
                    vanilla::import_with_policy_mode(&files, project, policy, false)
                        .map_err(|error| FlowError::file(&file_label, error.to_string()))?;
                add_other_counts(
                    &mut report.counts,
                    vanilla_report.counts,
                    OtherFileKind::Server,
                );
                extend_import_warnings(&mut report.warnings, &vanilla_report.warnings);
                merge_sub_link(&mut report, &vanilla_report.link);
                report.passthrough.extend(vanilla_report.passthrough);
                report.conflicts.merge(vanilla_report.conflicts);
            }
            (DetectedFormat::VanillaPub, DataSetId::Table(_))
            | (DetectedFormat::QuestOriginal, DataSetId::Quest(_)) => {
                let files: Vec<VanillaFile> = selection
                    .files
                    .iter()
                    .map(|file| VanillaFile {
                        path: file.import_path.clone(),
                        bytes: file.bytes.clone(),
                    })
                    .collect();
                let vanilla_report =
                    vanilla::import_with_policy_mode(&files, project, policy, false)
                        .map_err(|error| FlowError::file(&file_label, error.to_string()))?;
                add_counts(&mut report.counts, vanilla_report.counts);
                extend_import_warnings(&mut report.warnings, &vanilla_report.warnings);
                merge_sub_link(&mut report, &vanilla_report.link);
                report.passthrough.extend(vanilla_report.passthrough);
                report.conflicts.merge(vanilla_report.conflicts);
            }
            (DetectedFormat::DeepServer, DataSetId::Table(_))
            | (DetectedFormat::Other(OtherFileKind::Deep), DataSetId::OtherFiles(_)) => {
                let is_other =
                    matches!(selection.format, DetectedFormat::Other(OtherFileKind::Deep));
                let files: Vec<DeepFile> = selection
                    .files
                    .iter()
                    .map(|file| DeepFile {
                        path: file.import_path.clone(),
                        bytes: file.bytes.clone(),
                    })
                    .collect();
                let deep_report = deep::import_with_policy_mode(&files, project, policy, false)
                    .map_err(|error| FlowError::file(&file_label, error.to_string()))?;
                if is_other {
                    add_other_counts(&mut report.counts, deep_report.counts, OtherFileKind::Deep);
                } else {
                    add_counts(&mut report.counts, deep_report.counts);
                }
                extend_import_warnings(&mut report.warnings, &deep_report.warnings);
                merge_sub_link(&mut report, &deep_report.link);
                report.passthrough.extend(deep_report.passthrough);
                report.losses.extend(deep_report.losses);
                report.conflicts.merge(deep_report.conflicts);
            }
            (DetectedFormat::EoservData, _)
            | (DetectedFormat::Other(OtherFileKind::Eoserv), DataSetId::OtherFiles(_)) => {
                let is_other = matches!(
                    selection.format,
                    DetectedFormat::Other(OtherFileKind::Eoserv)
                );
                let files: Vec<EoservFile> = selection
                    .files
                    .iter()
                    .map(|file| EoservFile {
                        path: file.import_path.clone(),
                        bytes: file.bytes.clone(),
                    })
                    .collect();
                let eoserv_report = eoserv::import_with_policy_mode(&files, project, policy, false)
                    .map_err(|error| FlowError::file(&file_label, error.to_string()))?;
                if is_other {
                    add_other_counts(
                        &mut report.counts,
                        eoserv_report.counts,
                        OtherFileKind::Eoserv,
                    );
                } else {
                    add_counts(&mut report.counts, eoserv_report.counts);
                }
                extend_import_warnings(&mut report.warnings, &eoserv_report.warnings);
                merge_sub_link(&mut report, &eoserv_report.link);
                report.passthrough.extend(eoserv_report.passthrough);
                report.losses.extend(eoserv_report.losses);
                report.conflicts.merge(eoserv_report.conflicts);
            }
            (DetectedFormat::QuestEoplus, DataSetId::Quest(_)) => {
                let files: Vec<EoservFile> = selection
                    .files
                    .iter()
                    .map(|file| EoservFile {
                        path: file.import_path.clone(),
                        bytes: file.bytes.clone(),
                    })
                    .collect();
                let eoserv_report = eoserv::import_with_policy_mode(&files, project, policy, false)
                    .map_err(|error| FlowError::file(&file_label, error.to_string()))?;
                add_counts(&mut report.counts, eoserv_report.counts);
                extend_import_warnings(&mut report.warnings, &eoserv_report.warnings);
                merge_sub_link(&mut report, &eoserv_report.link);
                report.losses.extend(eoserv_report.losses);
                report.conflicts.merge(eoserv_report.conflicts);
            }
            (DetectedFormat::ReoservData, DataSetId::Table(table)) if table == "arenas" => {
                let files: Vec<crate::reoserv::ReoservFile> = selection
                    .files
                    .iter()
                    .map(|file| crate::reoserv::ReoservFile {
                        path: file.import_path.clone(),
                        bytes: file.bytes.clone(),
                    })
                    .collect();
                let reoserv_report =
                    crate::reoserv::import_with_policy_mode(&files, project, policy, false)
                        .map_err(|error| FlowError::file(&file_label, error.to_string()))?;
                add_counts(&mut report.counts, reoserv_report.counts);
                extend_import_warnings(&mut report.warnings, &reoserv_report.warnings);
                merge_sub_link(&mut report, &reoserv_report.link);
                report.passthrough.extend(reoserv_report.passthrough);
                report.losses.extend(reoserv_report.losses);
                report.conflicts.merge(reoserv_report.conflicts);
            }
            (DetectedFormat::BuiltinArenas, DataSetId::BuiltinArenas) => {
                let mut warnings = Vec::new();
                let count = crate::arenas::import_builtin_arenas(
                    project,
                    policy,
                    &mut report.conflicts,
                    &mut warnings,
                    &mut report.losses,
                );
                extend_import_warnings(&mut report.warnings, &warnings);
                add_counts(
                    &mut report.counts,
                    std::iter::once(("arenas".to_owned(), count)).collect(),
                );
            }
            _ => {
                return Err(FlowError::file(
                    &file_label,
                    "the detected format does not match this data set",
                ));
            }
        }
        report.imported += 1;
        processed += 1;
        progress(
            &format!("Imported {}", selection.label),
            progress_done(processed),
        );
    }

    if !clients.is_empty() {
        let replace = clients.iter().any(|selection| selection.replace_existing);
        let policy = if replace {
            ConflictPolicy::Overwrite
        } else {
            ConflictPolicy::Skip
        };
        let source = clients
            .first()
            .map(|selection| first_source(selection))
            .unwrap_or_else(|| "client files".to_owned());
        let base = 10 + (processed as i32 * 70) / total as i32;
        progress(
            &format!(
                "Importing {} client data set(s) from {}",
                clients.len(),
                source
            ),
            base,
        );
        let files: Vec<ClientFile> = clients
            .iter()
            .flat_map(|selection| {
                selection.files.iter().map(|file| ClientFile {
                    path: file.import_path.clone(),
                    bytes: file.bytes.clone(),
                })
            })
            .collect();
        let file_label = clients
            .iter()
            .flat_map(|selection| selection.files.iter())
            .map(|file| file.source_path.clone())
            .next()
            .unwrap_or_else(|| source.clone());
        let client_report = client::import_with_policy_mode(&files, project, policy, false)
            .map_err(|error| FlowError::file(&file_label, error.to_string()))?;
        add_counts(&mut report.counts, client_report.counts);
        extend_import_warnings(&mut report.warnings, &client_report.warnings);
        merge_sub_link(&mut report, &client_report.link);
        report.passthrough.extend(client_report.passthrough);
        report.conflicts.merge(client_report.conflicts);
        for skipped in &client_report.skipped {
            report
                .warnings
                .push(format!("skipped {} ({})", skipped.path, skipped.reason));
        }
        report.skipped.extend(client_report.skipped);
        report.imported += clients.len();
        processed += clients.len();
        progress(
            &format!("Imported {} client data set(s)", clients.len()),
            progress_done(processed),
        );
    }
    let _ = processed;
    // Link every unresolved number in the whole project after all data sets:
    // a map imported today also links quests and inns imported last week.
    let final_link = eostudio_core::link::link_project(project);
    report.link.merge_linked(&final_link);
    report.link.dangling_refs = final_link.dangling_refs.clone();
    report.link.dangling_warnings = final_link.dangling_warnings.clone();
    report.warnings.extend(final_link.dangling_warnings);
    progress("Importing complete", 85);
    Ok(report)
}

/// How an import preview classifies the records a selection would bring in.
///
/// `new` records have numbers the project does not have, `changed` records
/// match a project record by number but differ from it, and `same` records
/// match and are already identical. The counts use the same matching rules as
/// the import itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PreviewCounts {
    pub new: usize,
    pub changed: usize,
    pub same: usize,
}

impl PreviewCounts {
    pub fn total(&self) -> usize {
        self.new + self.changed + self.same
    }

    /// One plain sentence for the Import dialog and tests.
    pub fn sentence(&self) -> String {
        format!(
            "{} new, {} changed, {} same",
            self.new, self.changed, self.same
        )
    }
}

/// Result of previewing selected data sets against a project.
#[derive(Debug, Clone)]
pub struct ImportPreview {
    pub counts: PreviewCounts,
    /// The report the same selection would produce when replacing.
    pub report: FlowReport,
}

/// Previews what importing `selections` would add or change, without changing
/// `project`. The preview runs the real importer on a copy with Replace, then
/// classifies each selected data set as new, changed or same.
pub fn preview_selected(
    selections: &[SelectedDataset],
    project: &Project,
) -> Result<ImportPreview, FlowError> {
    let mut probe = selections.to_vec();
    for selection in &mut probe {
        selection.replace_existing = true;
    }
    let mut trial = project.clone();
    let report = import_selected(&probe, &mut trial, &mut |_, _| {})?;
    let mut counts = PreviewCounts::default();
    for selection in selections {
        let (new, changed, total) = preview_dataset(project, &trial, selection, &report);
        let new = new.min(total);
        let matched = total.saturating_sub(new);
        let changed = changed.min(matched);
        counts.new += new;
        counts.changed += changed;
        counts.same += matched - changed;
    }
    Ok(ImportPreview { counts, report })
}

fn preview_dataset(
    before: &Project,
    after: &Project,
    selection: &SelectedDataset,
    report: &FlowReport,
) -> (usize, usize, usize) {
    let mut new = 0usize;
    let mut changed = 0usize;
    match &selection.id {
        DataSetId::BuiltinArenas => {
            let mut arenas = selection.clone();
            arenas.id = DataSetId::Table(crate::arenas::TABLE.to_owned());
            preview_dataset(before, after, &arenas, report)
        }
        DataSetId::Table(table) => {
            if before
                .schema(table)
                .is_some_and(|schema| schema.attach_to.is_some())
            {
                let before_owners = before.attached.get(table);
                let after_owners = after.attached.get(table).cloned().unwrap_or_default();
                for (owner, records) in &after_owners {
                    let old = before_owners
                        .and_then(|owners| owners.get(owner))
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    let common = old.len().min(records.len());
                    for (old_record, new_record) in old.iter().zip(records.iter()).take(common) {
                        if old_record != new_record {
                            changed += 1;
                        }
                    }
                    new += records.len().saturating_sub(old.len());
                }
                // Standalone attached records kept in `tables`.
                if let Some(records) = after.tables.get(table) {
                    let old_records = before.tables.get(table);
                    for (key, record) in records {
                        match old_records.and_then(|old| old.get(key)) {
                            None => new += 1,
                            Some(old) if old != record => changed += 1,
                            _ => {}
                        }
                    }
                }
            } else if let Some(records) = after.tables.get(table) {
                let old_records = before.tables.get(table);
                for (key, record) in records {
                    match old_records.and_then(|old| old.get(key)) {
                        None => new += 1,
                        Some(old) if old != record => changed += 1,
                        _ => {}
                    }
                }
            }
            let total = report.counts.get(table).copied().unwrap_or(0);
            (new, changed, total)
        }
        DataSetId::Map(id) => {
            let before_key = before
                .lock
                .table("maps")
                .and_then(|lock| lock.key_of(*id))
                .cloned();
            let after_key = after
                .lock
                .table("maps")
                .and_then(|lock| lock.key_of(*id))
                .cloned();
            let Some(after_key) = after_key else {
                return (0, 0, 0);
            };
            match before_key {
                None => (1, 0, 1),
                Some(before_key) => {
                    let differing = before.map_documents.get(&before_key)
                        != after.map_documents.get(&after_key);
                    (0, usize::from(differing), 1)
                }
            }
        }
        DataSetId::Quest(id) => {
            let before_key = if *id == 0 {
                Key::new("quest_0000")
                    .ok()
                    .filter(|key| before.quests.contains_key(key))
            } else {
                before
                    .lock
                    .table("quests")
                    .and_then(|lock| lock.key_of(*id))
                    .cloned()
            };
            let after_key = if *id == 0 {
                Key::new("quest_0000")
                    .ok()
                    .filter(|key| after.quests.contains_key(key))
            } else {
                after
                    .lock
                    .table("quests")
                    .and_then(|lock| lock.key_of(*id))
                    .cloned()
            };
            let Some(after_key) = after_key else {
                return (0, 0, 0);
            };
            match before_key {
                None => (1, 0, 1),
                Some(before_key) => {
                    let differing = before.quests.get(&before_key) != after.quests.get(&after_key);
                    (0, usize::from(differing), 1)
                }
            }
        }
        DataSetId::ClientText(stem) => {
            let path = format!("strings/{stem}.toml");
            preview_file(
                before.client_files.get(&path),
                after.client_files.get(&path),
            )
        }
        DataSetId::ClientHelp(stem) => {
            let path = format!("help/{stem}.txt");
            preview_file(
                before.client_files.get(&path),
                after.client_files.get(&path),
            )
        }
        DataSetId::Formulas => {
            let total = usize::from(report.counts.get("formulas").copied().unwrap_or(0) > 0);
            if total == 0 {
                (0, 0, 0)
            } else if before.formulas == after.formulas {
                (0, 0, 1)
            } else {
                (0, 1, 1)
            }
        }
        DataSetId::OtherFiles(kind) => {
            let prefix = format!("{}/", kind.passthrough_prefix());
            let mut total = 0usize;
            for (path, bytes) in &after.passthrough {
                if !path.starts_with(&prefix) {
                    continue;
                }
                total += 1;
                match before.passthrough.get(path) {
                    None => new += 1,
                    Some(old) if old != bytes => changed += 1,
                    _ => {}
                }
            }
            (new, changed, total)
        }
        DataSetId::Graphics(_) | DataSetId::Config(_) | DataSetId::Unknown(_) => (0, 0, 0),
    }
}

fn preview_file(before: Option<&Vec<u8>>, after: Option<&Vec<u8>>) -> (usize, usize, usize) {
    let Some(after) = after else {
        return (0, 0, 0);
    };
    match before {
        None => (1, 0, 1),
        Some(before) if before == after => (0, 0, 1),
        Some(_) => (0, 1, 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn read_tree(root: &PathBuf) -> Vec<InputFile> {
        fn walk(root: &PathBuf, dir: &PathBuf, out: &mut Vec<InputFile>) {
            let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
                .expect("read dir")
                .map(|entry| entry.expect("entry").path())
                .collect();
            entries.sort();
            for path in entries {
                if path.is_dir() {
                    walk(root, &path, out);
                } else if path.is_file() {
                    let relative = path
                        .strip_prefix(root)
                        .expect("relative")
                        .components()
                        .map(|part| part.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    let modified = std::fs::metadata(&path)
                        .ok()
                        .and_then(|meta| meta.modified().ok())
                        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|duration| duration.as_millis() as u64);
                    out.push(InputFile {
                        path: path.to_string_lossy().into_owned(),
                        relative,
                        origin: root.to_string_lossy().into_owned(),
                        bytes: std::fs::read(&path).expect("read file"),
                        modified,
                    });
                }
            }
        }
        let mut files = Vec::new();
        walk(root, root, &mut files);
        files
    }

    fn input(relative: &str, bytes: Vec<u8>) -> InputFile {
        InputFile {
            path: format!("test/{relative}"),
            relative: relative.to_owned(),
            origin: "test".to_owned(),
            bytes,
            modified: Some(1),
        }
    }

    fn deep_shop_bytes() -> Vec<u8> {
        let schema = presets::load_table("0.3.x", "shops").expect("shops schema");
        let record = deep::blank_record(&schema);
        let header = codec::Header {
            magic: Some("ESF".to_owned()),
            ..codec::Header::default()
        };
        codec::encode(&schema, deep::DEEP_LAYOUT, &header, &[record]).expect("encode deep shop")
    }

    #[test]
    fn detects_real_server_files_and_preset_candidates() {
        let Some(server) = eostudio_testdata::server() else {
            eprintln!("skipping: server test data is missing");
            return;
        };
        let files = read_tree(&server);
        let discovery = detect(&files);
        let items = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::Table("items".to_owned()))
            .expect("items row");
        assert_eq!(items.label, "Items");
        assert_eq!(items.format_for(0), DetectedFormat::VanillaPub);
        assert_eq!(items.candidates.len(), 1);
        assert_eq!(items.candidates[0].files.len(), 1);
        assert!(
            items.candidates[0].files[0]
                .source_path
                .ends_with("dat001.eif")
        );
        assert_eq!(items.candidates[0].files[0].import_path, "pub/dat001.eif");
        assert!(
            items
                .candidates
                .first()
                .is_some_and(|candidate| candidate.content_hash.len() == 16)
        );
        assert!(discovery.rows.iter().any(|row| row.id == DataSetId::Map(5)
            && row.label == "Map 5"
            && row.format_for(0) == DetectedFormat::Map));
        assert!(
            discovery
                .rows
                .iter()
                .any(|row| row.id == DataSetId::Table("shops".to_owned())
                    && row.format_for(0) == DetectedFormat::VanillaPub)
        );
        assert!(discovery.rows.iter().any(|row| {
            matches!(&row.id, DataSetId::Quest(1))
                && row.format_for(0) == DetectedFormat::QuestOriginal
        }));
        let other_server = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::OtherFiles(OtherFileKind::Server))
            .expect("other server row");
        assert_eq!(other_server.label, "Other Server Files");
        assert_eq!(other_server.candidates.len(), 1);
        assert_eq!(other_server.candidates[0].files.len(), 10);
        // Both presets share the layouts, so the real data is ambiguous.
        assert!(discovery.preset.is_ambiguous());
        assert_eq!(discovery.preset.choices, vec!["0.3.x", "0.0.28"]);
        assert!(
            discovery.preset.notes[0].starts_with("Both 0.3.x and 0.0.28 can read"),
            "two presets are described with 'both': {:?}",
            discovery.preset.notes
        );
        // Split parts from one folder are grouped into one candidate.
        let rows = discover(&[
            DetectedFile {
                source_path: "/s/pub/dat001.eif".to_owned(),
                relative: "pub/dat001.eif".to_owned(),
                origin: "/s".to_owned(),
                import_path: "pub/dat001.eif".to_owned(),
                dataset: DataSetId::Table("items".to_owned()),
                format: DetectedFormat::VanillaPub,
                modified: Some(2),
                content_hash: "a".to_owned(),
                preset_candidates: vec!["0.3.x".to_owned()],
                skipped_reason: None,
                can_be_passthrough: false,
                other_folder: None,
            },
            DetectedFile {
                source_path: "/s/pub/dat002.eif".to_owned(),
                relative: "pub/dat002.eif".to_owned(),
                origin: "/s".to_owned(),
                import_path: "pub/dat002.eif".to_owned(),
                dataset: DataSetId::Table("items".to_owned()),
                format: DetectedFormat::VanillaPub,
                modified: Some(3),
                content_hash: "b".to_owned(),
                preset_candidates: vec!["0.3.x".to_owned()],
                skipped_reason: None,
                can_be_passthrough: false,
                other_folder: None,
            },
        ]);
        let items = &rows.rows[0];
        assert_eq!(items.candidates.len(), 1);
        assert_eq!(items.candidates[0].files.len(), 2);
        assert_eq!(rows.preset.detected.as_deref(), Some("0.3.x"));
    }

    #[test]
    fn detects_real_client_files_with_names() {
        let Some(client) = eostudio_testdata::client() else {
            eprintln!("skipping: client test data is missing");
            return;
        };
        let files = read_tree(&client);
        let discovery = detect(&files);
        let gfx = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::Graphics("gfx021".to_owned()))
            .expect("graphics row");
        assert_eq!(gfx.label, "Graphics: NPCs");
        assert_eq!(gfx.format_for(0), DetectedFormat::ClientGraphics);
        assert_eq!(gfx.candidates[0].files[0].import_path, "gfx/gfx021.egf");
        let edf = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::ClientText("dat001".to_owned()))
            .expect("credits row");
        assert_eq!(edf.label, "Client Text: Credits");
        assert_eq!(edf.format_for(0), DetectedFormat::ClientText);
        assert_eq!(edf.candidates[0].files[0].import_path, "data/dat001.edf");
        let derived = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::ClientText("dat002".to_owned()))
            .expect("credits check row");
        assert!(derived.skipped_reason.is_some());
        assert!(discovery.rows.iter().any(|row| {
            matches!(&row.id, DataSetId::ClientHelp(stem) if stem == "FAQ")
                && row.label == "Help: FAQ"
        }));
        let config = discovery
            .rows
            .iter()
            .find(|row| matches!(&row.id, DataSetId::Config(_)))
            .expect("config row");
        assert_eq!(config.format, DetectedFormat::ClientConfig);
        assert!(
            config
                .skipped_reason
                .as_deref()
                .unwrap()
                .contains("not tracked")
        );
        let other_client = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::OtherFiles(OtherFileKind::Client))
            .expect("other client row");
        assert_eq!(other_client.label, "Other Client Files");
        assert_eq!(other_client.candidates.len(), 1);
        assert_eq!(other_client.candidates[0].files.len(), 227);
    }

    #[test]
    fn detects_synthetic_eoserv_deep_and_unrecognised_files() {
        let shops_ini = b"# Shop information\nVersion = 2\n3.name = Potion Shop\n";
        let discovery = detect(&[
            input("eoserv/shops.ini", shops_ini.to_vec()),
            input("eoserv/drops.ini", b"1 = 2,1,1,10\n".to_vec()),
            input("deep/pub/serv_shops.epf", deep_shop_bytes()),
            input("bad/pub/dat001.eif", b"not a pub".to_vec()),
            input("loose/unrelated.bin", vec![1, 2, 3]),
        ]);
        let shops = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::Table("shops".to_owned()))
            .expect("shops row");
        assert!(shops.is_conflict(), "EOSERV and Deep shops conflict");
        assert_eq!(shops.candidates.len(), 2);
        assert!(
            shops
                .candidates
                .iter()
                .any(|c| c.format == DetectedFormat::EoservData)
        );
        assert!(
            shops
                .candidates
                .iter()
                .any(|c| c.format == DetectedFormat::DeepServer)
        );
        assert!(discovery.rows.iter().any(|row| {
            row.id == DataSetId::Table("drops".to_owned())
                && row.format_for(0) == DetectedFormat::EoservData
        }));
        let bad = discovery
            .rows
            .iter()
            .find(|row| matches!(&row.id, DataSetId::Unknown(path) if path.ends_with("dat001.eif")))
            .expect("bad pub row");
        assert_eq!(bad.format, DetectedFormat::NotRecognised);
        assert!(
            bad.skipped_reason
                .as_deref()
                .unwrap()
                .contains("dat001.eif")
        );
        let unknown = discovery
            .rows
            .iter()
            .find(|row| matches!(&row.id, DataSetId::Unknown(path) if path.ends_with("unrelated.bin")))
            .expect("unknown row");
        assert!(unknown.tooltip(0).contains("not a recognized"));
        // Both built-in presets share the layout, so the Deep file leaves the
        // preset ambiguous and the dialog asks.
        assert!(discovery.preset.is_ambiguous());
    }

    #[test]
    fn conflicts_default_to_newest_and_note_identical_files() {
        let make = |origin: &str, modified: Option<u64>, bytes: &[u8]| DetectedFile {
            source_path: format!("{origin}/pub/dat001.eif"),
            relative: "pub/dat001.eif".to_owned(),
            origin: origin.to_owned(),
            import_path: "pub/dat001.eif".to_owned(),
            dataset: DataSetId::Table("items".to_owned()),
            format: DetectedFormat::VanillaPub,
            modified,
            content_hash: hash_bytes(bytes),
            preset_candidates: vec!["0.3.x".to_owned()],
            skipped_reason: None,
            can_be_passthrough: false,
            other_folder: None,
        };
        let older = make("server", Some(100), b"one");
        let newer = make("client", Some(200), b"two");
        let discovery = discover(&[older.clone(), newer.clone()]);
        let row = &discovery.rows[0];
        assert!(row.is_conflict());
        assert!(!row.identical);
        assert_eq!(row.default_candidate, 1);
        assert_eq!(row.candidates[1].origin, "client");
        assert!(row.tooltip(1).contains("client/pub/dat001.eif"));

        let same_a = make("server", Some(100), b"same");
        let same_b = make("client", Some(200), b"same");
        let discovery = discover(&[same_a, same_b]);
        let row = &discovery.rows[0];
        assert!(row.identical);
        assert!(
            !row.is_conflict(),
            "byte-identical copies are not a conflict"
        );
        assert!(row.tooltip(0).contains("byte-identical"));
        assert!(
            row.candidates[0]
                .display_source()
                .starts_with("pub/dat001.eif")
        );
        assert!(
            row.tooltip(1).contains("client/pub/dat001.eif"),
            "tooltip keeps the full source path: {}",
            row.tooltip(1)
        );
    }

    use eostudio_core::keys::Key;

    fn selection_files(
        files: &[InputFile],
        rows: &[DiscoveryRow],
        keep: impl Fn(&DataSetId) -> bool,
    ) -> Vec<SelectedDataset> {
        rows.iter()
            .filter(|row| row.skipped_reason.is_none() && row.selectable() && keep(&row.id))
            .map(|row| {
                let candidate = &row.candidates[row.default_candidate];
                let selected_files = candidate
                    .files
                    .iter()
                    .map(|entry| {
                        let input = files
                            .iter()
                            .find(|input| input.path == entry.source_path)
                            .unwrap_or_else(|| panic!("source file {}", entry.source_path));
                        SelectedFile {
                            source_path: entry.source_path.clone(),
                            import_path: entry.import_path.clone(),
                            bytes: input.bytes.clone(),
                        }
                    })
                    .collect();
                SelectedDataset {
                    id: row.id.clone(),
                    label: row.label.clone(),
                    format: candidate.format,
                    replace_existing: true,
                    files: selected_files,
                }
            })
            .collect()
    }

    fn saved_project_bytes(project: &mut Project) -> std::collections::BTreeMap<String, Vec<u8>> {
        let fs = eostudio_core::project::MemoryFs::new();
        project.save_bulk(&fs, "p").expect("save project");
        fs.snapshot()
            .into_iter()
            .map(|(path, bytes)| (path.strip_prefix("p/").unwrap_or(&path).to_owned(), bytes))
            .collect()
    }

    fn reference_target(
        field: &eostudio_core::schema::Field,
        fields: &[eostudio_core::schema::Field],
        schema: &eostudio_core::schema::Schema,
        record: &eostudio_core::record::Record,
    ) -> Option<String> {
        let presentation = field.presentation_for(record);
        match presentation.reference.or_else(|| field.reference.clone())? {
            eostudio_core::schema::FieldRef::Table(table) => Some(table),
            eostudio_core::schema::FieldRef::Polymorphic { by, map } => {
                let by_field = fields.iter().find(|candidate| candidate.name == by)?;
                let eostudio_core::schema::FieldType::Enum { name } = &by_field.ty else {
                    return None;
                };
                let variant = match record.get(&by)? {
                    eostudio_core::record::Value::Enum(label) => label.clone(),
                    eostudio_core::record::Value::Int(number) => {
                        schema.enum_def(name)?.variant(*number)?.to_owned()
                    }
                    _ => return None,
                };
                map.get(&variant).cloned()
            }
        }
    }

    fn target_record_exists(
        project: &Project,
        table: &str,
        key: &eostudio_core::keys::Key,
    ) -> bool {
        match table {
            "maps" => project.map_documents.contains_key(key),
            "quests" => project.quests.contains_key(key),
            _ => project
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(key)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn assert_value_linked(
        project: &Project,
        value: &eostudio_core::record::Value,
        ty: &eostudio_core::schema::FieldType,
        fields: &[eostudio_core::schema::Field],
        schema: &eostudio_core::schema::Schema,
        record: &eostudio_core::record::Record,
        field: Option<&eostudio_core::schema::Field>,
        path: &str,
    ) {
        use eostudio_core::record::{RefValue, Value};
        use eostudio_core::schema::FieldType;
        if let Some(field) = field
            && matches!(ty, FieldType::Int { .. })
            && field.reference.is_some()
            && let Some(table) = reference_target(field, fields, schema, record)
        {
            let id = match value {
                Value::Ref(RefValue::Dangling(id)) => Some(*id),
                Value::Int(id) if *id > 0 => u32::try_from(*id).ok(),
                _ => None,
            };
            if let Some(id) = id
                && let Some(key) = project.lock.table(&table).and_then(|lock| lock.key_of(id))
                && target_record_exists(project, &table, key)
            {
                panic!(
                    "{path}: reference to {table} id {id} (`{key}`) is still an unresolved number: {value:?}"
                );
            }
            return;
        }
        match (ty, value) {
            (FieldType::List { item, .. }, Value::List(values)) => {
                for (index, element) in values.iter().enumerate() {
                    assert_value_linked(
                        project,
                        element,
                        item,
                        fields,
                        schema,
                        record,
                        None,
                        &format!("{path}[{index}]"),
                    );
                }
            }
            (FieldType::Struct(subfields), Value::Struct(inner)) => {
                assert_record_linked(project, schema, subfields, inner, path);
            }
            _ => {}
        }
    }

    fn assert_record_linked(
        project: &Project,
        schema: &eostudio_core::schema::Schema,
        fields: &[eostudio_core::schema::Field],
        record: &eostudio_core::record::Record,
        prefix: &str,
    ) {
        for field in fields {
            let Some(value) = record.get(&field.name) else {
                continue;
            };
            let path = if prefix.is_empty() {
                field.name.clone()
            } else {
                format!("{prefix}.{}", field.name)
            };
            assert_value_linked(
                project,
                value,
                &field.ty,
                fields,
                schema,
                record,
                Some(field),
                &path,
            );
        }
    }

    fn assert_project_linked(project: &Project) {
        for (table, records) in &project.tables {
            let Some(schema) = project.schema(table) else {
                continue;
            };
            for (key, record) in records {
                assert_record_linked(
                    project,
                    schema,
                    &schema.fields,
                    record,
                    &format!("{table}/{key}"),
                );
            }
        }
        for (table, by_owner) in &project.attached {
            let Some(schema) = project.schema(table) else {
                continue;
            };
            for (owner, records) in by_owner {
                for (index, record) in records.iter().enumerate() {
                    assert_record_linked(
                        project,
                        schema,
                        &schema.fields,
                        record,
                        &format!("{table}/{owner}[{index}]"),
                    );
                }
            }
        }
        if let Some(schema) = project.map_schema() {
            for (key, map) in &project.map_documents {
                assert_record_linked(
                    project,
                    schema,
                    &schema.fields,
                    &map.header,
                    &format!("maps/{key}.map"),
                );
                if let Some(map_schema) = &schema.map {
                    for layer in &map_schema.entity_layers {
                        if let Some(records) = map.entity_layers.get(&layer.key) {
                            for (index, record) in records.iter().enumerate() {
                                assert_record_linked(
                                    project,
                                    schema,
                                    &layer.fields,
                                    record,
                                    &format!("maps/{key}.{}[{index}]", layer.key),
                                );
                            }
                        }
                    }
                }
            }
        }
        // Every typed numeric quest argument whose record exists must be a
        // symbolic reference already.
        let env = project.quest_env();
        for (key, source) in &project.quests {
            let dialect = eostudio_core::quest::language_dialect(source.dialect);
            let parsed = eostudio_quest::parse(&source.text, dialect);
            for state in &parsed.ast.states {
                for entry in &state.entries {
                    for call in entry.calls() {
                        let role = if entry
                            .condition
                            .as_ref()
                            .is_some_and(|condition| std::ptr::eq(condition, call))
                        {
                            eostudio_quest::CallKind::Rule
                        } else {
                            eostudio_quest::CallKind::Action
                        };
                        let definition = match project
                            .quest_catalog
                            .classify_call(&call.name, role, dialect)
                        {
                            eostudio_quest::catalog::CallClassification::Valid(definition) => {
                                definition
                            }
                            _ => continue,
                        };
                        for (index, arg) in call.args.iter().enumerate() {
                            let Some(param) = definition.param(index) else {
                                break;
                            };
                            if param.ty.ref_kind().is_none() {
                                continue;
                            }
                            if let eostudio_quest::ArgValue::Int(id) = &arg.value
                                && eostudio_quest::QuestEnv::format_ref(&env, param.ty, *id)
                                    .is_some()
                            {
                                panic!(
                                    "quest {key} call {} has raw {id} in {} argument ({}); expected a symbolic reference",
                                    call.raw_name,
                                    param.name,
                                    param.ty.name()
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn import_selections(selections: &[SelectedDataset], name: &str) -> Result<Project, FlowError> {
        let mut project = Project::from_preset("0.3.x", name).expect("preset");
        import_selected(selections, &mut project, &mut |_, _| {})?;
        Ok(project)
    }

    #[test]
    fn real_data_import_links_every_reference_in_every_order() {
        let Some(server) = eostudio_testdata::server() else {
            eprintln!(
                "skipping real_data_import_links_every_reference_in_every_order: missing test data"
            );
            return;
        };
        let files = read_tree(&server);
        let discovery = detect(&files);
        let all = selection_files(&files, &discovery.rows, |id| {
            *id != DataSetId::BuiltinArenas
        });
        assert!(!all.is_empty(), "detected selections");
        assert!(
            all.iter().any(
                |selection| matches!(selection.id, DataSetId::Table(ref table) if table == "shops")
            ),
            "shops detected"
        );

        // One-shot vanilla import of the same files is the reference result.
        let vanilla_files: Vec<vanilla::VanillaFile> = all
            .iter()
            .flat_map(|selection| {
                selection.files.iter().map(|file| vanilla::VanillaFile {
                    path: file.import_path.clone(),
                    bytes: file.bytes.clone(),
                })
            })
            .collect();
        let mut base = Project::from_preset("0.3.x", "Links").expect("preset");
        vanilla::import(&vanilla_files, &mut base).expect("one-shot vanilla import");
        assert_project_linked(&base);
        let base_bytes = saved_project_bytes(&mut base);

        let all_bytes = saved_project_bytes(&mut import_selections(&all, "Links").expect("all"));
        assert_eq!(
            all_bytes, base_bytes,
            "import_selected one-shot matches vanilla::import"
        );
        assert!(
            all_bytes.keys().any(|path| path.starts_with("npcs/")),
            "project has NPC records"
        );

        let mut reversed = all.clone();
        reversed.reverse();
        let reversed_bytes =
            saved_project_bytes(&mut import_selections(&reversed, "Links").expect("reversed"));
        assert_eq!(
            reversed_bytes, base_bytes,
            "selection order does not change the project"
        );

        // Everything but maps, then maps in a later import.
        let without_maps: Vec<SelectedDataset> = all
            .iter()
            .filter(|selection| !matches!(selection.id, DataSetId::Map(_)))
            .cloned()
            .collect();
        let only_maps: Vec<SelectedDataset> = all
            .iter()
            .filter(|selection| matches!(selection.id, DataSetId::Map(_)))
            .cloned()
            .collect();
        let mut split = Project::from_preset("0.3.x", "Links").expect("preset");
        import_selected(&without_maps, &mut split, &mut |_, _| {}).expect("first import");
        import_selected(&only_maps, &mut split, &mut |_, _| {}).expect("maps import");
        assert_project_linked(&split);
        let split_bytes = saved_project_bytes(&mut split);
        assert_eq!(
            split_bytes, base_bytes,
            "maps imported later still link quests and inns"
        );

        // Quests first, then everything else.
        let only_quests: Vec<SelectedDataset> = all
            .iter()
            .filter(|selection| matches!(selection.id, DataSetId::Quest(_)))
            .cloned()
            .collect();
        let without_quests: Vec<SelectedDataset> = all
            .iter()
            .filter(|selection| !matches!(selection.id, DataSetId::Quest(_)))
            .cloned()
            .collect();
        let mut quests_first = Project::from_preset("0.3.x", "Links").expect("preset");
        import_selected(&only_quests, &mut quests_first, &mut |_, _| {}).expect("quests import");
        import_selected(&without_quests, &mut quests_first, &mut |_, _| {}).expect("rest import");
        assert_project_linked(&quests_first);
        let quests_first_bytes = saved_project_bytes(&mut quests_first);
        assert_eq!(
            quests_first_bytes, base_bytes,
            "quests imported before their targets still link"
        );
    }

    fn encode_pub_bytes(
        preset: &str,
        table: &str,
        magic: &str,
        records: &[eostudio_core::record::Record],
    ) -> Vec<u8> {
        let schema = presets::load_table(preset, table).expect("schema");
        let header = codec::Header {
            magic: Some(magic.to_owned()),
            checksums: Vec::new(),
            record_count: None,
            version: None,
        };
        codec::encode(&schema, vanilla::VANILLA_LAYOUT, &header, records).expect("encode pub")
    }

    fn blank(schema: &eostudio_core::schema::Schema) -> eostudio_core::record::Record {
        let blank = eostudio_core::record::default_record(schema);
        eostudio_core::record::refs_to_ids(&blank, schema, &|_, _| None).expect("raw blank")
    }

    fn minimal_map_bytes(preset: &str, name: &str) -> Vec<u8> {
        let schema = presets::load_table(preset, "maps").expect("maps schema");
        let mut map = eostudio_core::map_model::MapDocument::empty(&schema);
        eostudio_core::map_model::set_map_name(&mut map, &schema, name);
        eostudio_core::map_model::set_map_size(&mut map, &schema, 10, 10);
        crate::emf::encode_map(&schema, EMF_LAYOUT, "maps/00001.emf", &map).expect("encode map")
    }

    fn synthetic_link_files(preset: &str) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
        // First import: only the caller quest, before every target exists.
        let quest_caller = "main\n{\n\tquestname \"Caller\"\n\tversion 2\n}\n\nstate begin\n{\n\taction GiveItem( 1 )\n\taction SetMap( 1, 2, 3 )\n\taction AddNpcText( 1, \"hi\" )\n\taction StartQuest( 2 )\n\taction End()\n}\n"
            .as_bytes()
            .to_vec();
        let first = vec![quest_caller];

        // Second import: item + class, NPC + shop, map, target quest.
        let items_schema = presets::load_table(preset, "items").unwrap();
        let mut sword = blank(&items_schema);
        sword.insert(
            "name".into(),
            eostudio_core::record::Value::Str("Sword".into()),
        );
        sword.insert(
            "class_requirement".into(),
            eostudio_core::record::Value::Int(2),
        );
        let item = encode_pub_bytes(preset, "items", "EIF", &[sword]);

        let classes_schema = presets::load_table(preset, "classes").unwrap();
        let mut alpha = blank(&classes_schema);
        alpha.insert(
            "name".into(),
            eostudio_core::record::Value::Str("Alpha".into()),
        );
        let mut beta = blank(&classes_schema);
        beta.insert(
            "name".into(),
            eostudio_core::record::Value::Str("Beta".into()),
        );
        let classes = encode_pub_bytes(preset, "classes", "ECF", &[alpha, beta]);

        let npcs_schema = presets::load_table(preset, "npcs").unwrap();
        let mut witch = blank(&npcs_schema);
        witch.insert(
            "name".into(),
            eostudio_core::record::Value::Str("Witch".into()),
        );
        witch.insert(
            "type".into(),
            eostudio_core::record::Value::Enum("Shop".into()),
        );
        witch.insert("behavior_id".into(), eostudio_core::record::Value::Int(1));
        let mut ayla = blank(&npcs_schema);
        ayla.insert(
            "name".into(),
            eostudio_core::record::Value::Str("Ayla".into()),
        );
        ayla.insert(
            "type".into(),
            eostudio_core::record::Value::Enum("Quest".into()),
        );
        ayla.insert("behavior_id".into(), eostudio_core::record::Value::Int(1));
        let npcs = encode_pub_bytes(preset, "npcs", "ENF", &[witch, ayla]);

        let map = minimal_map_bytes(preset, "Aeven");
        let quest_target = "main\n{\n\tquestname \"Target\"\n\tversion 2\n}\n\nstate begin\n{\n\taction End()\n}\n"
            .as_bytes()
            .to_vec();

        let shops_schema = presets::load_table(preset, "shops").unwrap();
        let mut shop = blank(&shops_schema);
        shop.insert("behavior_id".into(), eostudio_core::record::Value::Int(1));
        shop.insert(
            "name".into(),
            eostudio_core::record::Value::Str("Witch Shop".into()),
        );
        let deep_header = codec::Header {
            magic: Some("ESF".to_owned()),
            checksums: Vec::new(),
            record_count: None,
            version: None,
        };
        let deep_shop = codec::encode(&shops_schema, deep::DEEP_LAYOUT, &deep_header, &[shop])
            .expect("encode deep shop");

        let second = vec![
            item,
            classes,
            npcs,
            map,
            quest_target,
            deep_shop,
            b"Version = 2\n1.name = Witch Shop\n".to_vec(),
        ];
        (first, second)
    }

    fn assert_synthetic_links(project: &Project) {
        use eostudio_core::record::{RefValue, Value};
        assert_eq!(
            project.tables["items"][&Key::new("sword").unwrap()]["class_requirement"],
            Value::Ref(RefValue::Key(Key::new("beta").unwrap()))
        );
        assert_eq!(
            project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
            Value::Ref(RefValue::Key(Key::new("witch_shop").unwrap()))
        );
        assert_eq!(
            project.tables["npcs"][&Key::new("ayla").unwrap()]["behavior_id"],
            Value::Ref(RefValue::Key(Key::new("quest_0001").unwrap()))
        );
        let caller = &project.quests[&Key::new("quest_0001").unwrap()].text;
        assert!(caller.contains("GiveItem( @item:sword )"), "{caller}");
        assert!(caller.contains("SetMap( @map:aeven, 2, 3 )"), "{caller}");
        assert!(
            caller.contains("AddNpcText( @npc:ayla, \"hi\" )"),
            "{caller}"
        );
        assert!(
            caller.contains("StartQuest( @quest:quest_0002 )"),
            "{caller}"
        );
    }

    #[test]
    fn eoserv_synthetic_import_links_when_targets_arrive_later() {
        let (first, second) = synthetic_link_files("0.3.x");
        let mut project = Project::from_preset("0.3.x", "EOSERV Links").expect("preset");
        // First import: caller quest only.
        eoserv::import_with_policy(
            &[EoservFile {
                path: "quests/00001.eqf".into(),
                bytes: first[0].clone(),
            }],
            &mut project,
            ConflictPolicy::Overwrite,
        )
        .expect("first EOSERV import");
        assert!(
            project.quests[&Key::new("quest_0001").unwrap()]
                .text
                .contains("GiveItem( 1 )")
        );

        let files = vec![
            EoservFile {
                path: "pub/dat001.eif".into(),
                bytes: second[0].clone(),
            },
            EoservFile {
                path: "pub/dat001.ecf".into(),
                bytes: second[1].clone(),
            },
            EoservFile {
                path: "pub/dtn001.enf".into(),
                bytes: second[2].clone(),
            },
            EoservFile {
                path: "maps/00001.emf".into(),
                bytes: second[3].clone(),
            },
            EoservFile {
                path: "quests/00002.eqf".into(),
                bytes: second[4].clone(),
            },
            EoservFile {
                path: "shops.ini".into(),
                bytes: second[6].clone(),
            },
        ];
        eoserv::import_with_policy(&files, &mut project, ConflictPolicy::Overwrite)
            .expect("second EOSERV import");
        assert_synthetic_links(&project);
    }

    #[test]
    fn deep_synthetic_import_links_when_targets_arrive_later() {
        let (first, second) = synthetic_link_files("0.3.x");
        let mut project = Project::from_preset("0.3.x", "Deep Links").expect("preset");
        deep::import_with_policy(
            &[DeepFile {
                path: "quests/00001.eqf".into(),
                bytes: first[0].clone(),
            }],
            &mut project,
            ConflictPolicy::Overwrite,
        )
        .expect("first Deep import");
        assert!(
            project.quests[&Key::new("quest_0001").unwrap()]
                .text
                .contains("GiveItem( 1 )")
        );

        let files = vec![
            DeepFile {
                path: "pub/dat001.eif".into(),
                bytes: second[0].clone(),
            },
            DeepFile {
                path: "pub/dat001.ecf".into(),
                bytes: second[1].clone(),
            },
            DeepFile {
                path: "pub/dtn001.enf".into(),
                bytes: second[2].clone(),
            },
            DeepFile {
                path: "maps/00001.emf".into(),
                bytes: second[3].clone(),
            },
            DeepFile {
                path: "quests/00002.eqf".into(),
                bytes: second[4].clone(),
            },
            DeepFile {
                path: "pub/serv_shops.epf".into(),
                bytes: second[5].clone(),
            },
        ];
        deep::import_with_policy(&files, &mut project, ConflictPolicy::Overwrite)
            .expect("second Deep import");
        assert_synthetic_links(&project);
    }

    fn vanilla_shop_bytes() -> Vec<u8> {
        let schema = presets::load_table("0.3.x", "shops").expect("shops schema");
        let mut record = blank(&schema);
        record.insert("behavior_id".into(), eostudio_core::record::Value::Int(1));
        record.insert(
            "name".into(),
            eostudio_core::record::Value::Str("Shop".into()),
        );
        encode_pub_bytes("0.3.x", "shops", "ESF", &[record])
    }

    fn client_help_bytes() -> Vec<u8> {
        b"<title>Guide\r\nHello\r\n".to_vec()
    }

    fn other_row_label(kind: OtherFileKind) -> DataSetId {
        DataSetId::OtherFiles(kind)
    }

    #[test]
    fn real_server_flow_matches_cli_vanilla_roundtrip() {
        let Some(server) = eostudio_testdata::server() else {
            eprintln!("skipping real_server_flow_matches_cli_vanilla_roundtrip: missing test data");
            return;
        };
        let files = read_tree(&server);
        let discovery = detect(&files);
        let all = selection_files(&files, &discovery.rows, |id| {
            *id != DataSetId::BuiltinArenas
        });
        let mut project =
            Project::from_preset(vanilla::DEFAULT_PRESET, "Roundtrip").expect("create project");
        import_selected(&all, &mut project, &mut |_, _| {}).expect("import server");
        let exported = vanilla::export(&mut project).expect("export vanilla");

        let mut source: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for file in &files {
            let relative = file
                .relative
                .strip_prefix("server/")
                .unwrap_or(&file.relative)
                .to_owned();
            source.insert(relative, file.bytes.clone());
        }
        let exported: BTreeMap<String, Vec<u8>> = exported
            .into_iter()
            .map(|file| (file.path, file.bytes))
            .collect();
        let mut paths: BTreeSet<String> = source.keys().cloned().collect();
        paths.extend(exported.keys().cloned());
        assert_eq!(paths.len(), 337, "server round trip keeps every file");
        for path in &paths {
            let left = source
                .get(path)
                .unwrap_or_else(|| panic!("missing source {path}"));
            let right = exported
                .get(path)
                .unwrap_or_else(|| panic!("missing exported {path}"));
            let mut left = left.clone();
            let mut right = right.clone();
            if path.starts_with("maps/") && path.ends_with(".emf") {
                crate::emf::normalize_name_padding(&mut left);
                crate::emf::normalize_name_padding(&mut right);
            }
            assert_eq!(left, right, "{path} differs from the CLI round trip");
        }
        let other = discovery
            .rows
            .iter()
            .find(|row| row.id == other_row_label(OtherFileKind::Server))
            .expect("other server row");
        assert_eq!(other.candidates[0].files.len(), 10);
        assert!(
            project
                .passthrough
                .contains_key("server/maps/00005christmas.emf")
        );
        assert!(project.passthrough.contains_key("server/pub/dbb001.ebf"));
    }

    #[test]
    fn real_client_flow_keeps_same_passthrough_as_client_import() {
        let Some(client) = eostudio_testdata::client() else {
            eprintln!("skipping real_client_flow_keeps_same_passthrough: missing test data");
            return;
        };
        let files = read_tree(&client);
        let discovery = detect(&files);
        let all = selection_files(&files, &discovery.rows, |_| true);
        let mut project = Project::from_preset("0.0.28", "Client").expect("create project");
        import_selected(&all, &mut project, &mut |_, _| {}).expect("import client");

        let client_files: Vec<ClientFile> = files
            .iter()
            .map(|file| ClientFile {
                path: file
                    .relative
                    .strip_prefix("client/")
                    .unwrap_or(&file.relative)
                    .to_owned(),
                bytes: file.bytes.clone(),
            })
            .collect();
        let mut reference = Project::from_preset("0.0.28", "Client Ref").expect("create reference");
        client::import(&client_files, &mut reference).expect("client::import");

        let passthrough = |project: &Project| -> BTreeMap<String, Vec<u8>> {
            project
                .passthrough
                .iter()
                .filter_map(|(path, bytes)| {
                    path.strip_prefix("client/")
                        .map(|rest| (rest.to_owned(), bytes.clone()))
                })
                .collect()
        };
        let actual = passthrough(&project);
        let expected = passthrough(&reference);
        assert_eq!(actual.len(), 227);
        assert_eq!(actual, expected);

        let fs = eostudio_core::project::MemoryFs::new();
        project.save_bulk(&fs, "p").expect("save project");
        let mut loaded = Project::load(&fs, "p").expect("load project");
        let exported = client::export(&mut loaded, &fs, "p").expect("export client");
        let paths: BTreeSet<&str> = exported.iter().map(|file| file.path.as_str()).collect();
        assert!(paths.contains("sfx/sfx001.wav"), "client export has sounds");
        assert!(paths.contains("mfx/mfx001.mid"), "client export has music");
        assert!(
            paths.contains("jbox/jbox001.mid"),
            "client export has jukebox music"
        );
    }

    #[test]
    fn synthetic_other_files_for_each_folder_kind() {
        let inputs = synthetic_other_inputs();
        let discovery = detect(&inputs);
        for (kind, label, folder, file, import_path) in [
            (
                OtherFileKind::Client,
                "Other Client Files",
                "client",
                "client/sfx/a.wav",
                "sfx/a.wav",
            ),
            (
                OtherFileKind::Server,
                "Other Server Files",
                "server",
                "server/pub/dbb001.ebf",
                "pub/dbb001.ebf",
            ),
            (
                OtherFileKind::Eoserv,
                "Other EOSERV Files",
                "eoserv",
                "eoserv/notes.ini",
                "notes.ini",
            ),
            (
                OtherFileKind::Deep,
                "Other Deep Files",
                "deep",
                "deep/notes/readme.txt",
                "notes/readme.txt",
            ),
        ] {
            let row = discovery
                .rows
                .iter()
                .find(|row| row.id == other_row_label(kind))
                .unwrap_or_else(|| panic!("missing {label} row"));
            assert_eq!(row.label, label);
            assert!(row.skipped_reason.is_none());
            assert_eq!(row.candidates.len(), 1);
            let candidate = &row.candidates[0];
            assert_eq!(candidate.files.len(), 1);
            assert_eq!(candidate.files[0].source_path, format!("test/{file}"));
            assert_eq!(candidate.files[0].import_path, import_path);
            assert_eq!(candidate.display_source(), format!("{folder} (1 file)"));
            assert!(row.tooltip(0).contains("Sounds, music"));
            assert!(row.tooltip(0).contains("copied on build"));
        }

        let all = selection_files(&inputs, &discovery.rows, |_| true);
        let mut project = Project::from_preset("0.3.x", "Other").expect("project");
        import_selected(&all, &mut project, &mut |_, _| {}).expect("import others");
        assert_eq!(
            project
                .passthrough
                .get("client/sfx/a.wav")
                .map(Vec::as_slice),
            Some(b"wav".as_slice())
        );
        assert_eq!(
            project
                .passthrough
                .get("server/pub/dbb001.ebf")
                .map(Vec::as_slice),
            Some(b"book".as_slice())
        );
        assert_eq!(
            project
                .passthrough
                .get("eoserv/notes.ini")
                .map(Vec::as_slice),
            Some(b"[notes]\n".as_slice())
        );
        assert_eq!(
            project
                .passthrough
                .get("deep/notes/readme.txt")
                .map(Vec::as_slice),
            Some(b"notes".as_slice())
        );
    }

    fn synthetic_other_inputs() -> Vec<InputFile> {
        vec![
            input("client/help/guide.ehf", client_help_bytes()),
            input("client/sfx/a.wav", b"wav".to_vec()),
            input("server/pub/dts001.esf", vanilla_shop_bytes()),
            input("server/pub/dbb001.ebf", b"book".to_vec()),
            input("eoserv/shops.ini", b"Version = 2\n1.name = Shop\n".to_vec()),
            input("eoserv/notes.ini", b"[notes]\n".to_vec()),
            input("deep/pub/serv_shops.epf", deep_shop_bytes()),
            input("deep/notes/readme.txt", b"notes".to_vec()),
        ]
    }

    #[test]
    fn synthetic_parent_holds_two_kinds_and_loose_file_stays_skipped() {
        let files = vec![
            input("bundle/server/quests/00001.txt", b"quest".to_vec()),
            input("bundle/server/tools/keep.bin", b"tool".to_vec()),
            input("bundle/client/help/guide.ehf", client_help_bytes()),
            input("bundle/client/sfx/a.wav", b"wav".to_vec()),
            input("bundle/loose.bin", b"loose".to_vec()),
        ];
        let discovery = detect(&files);
        let server = discovery
            .rows
            .iter()
            .find(|row| row.id == other_row_label(OtherFileKind::Server))
            .expect("server other row");
        assert_eq!(server.candidates[0].files.len(), 1);
        assert_eq!(server.candidates[0].files[0].import_path, "tools/keep.bin");
        assert_eq!(
            server.candidates[0].display_source(),
            "bundle/server (1 file)"
        );
        let client = discovery
            .rows
            .iter()
            .find(|row| row.id == other_row_label(OtherFileKind::Client))
            .expect("client other row");
        assert_eq!(client.candidates[0].files.len(), 1);
        assert_eq!(client.candidates[0].files[0].import_path, "sfx/a.wav");
        let loose = discovery
            .rows
            .iter()
            .find(|row| matches!(&row.id, DataSetId::Unknown(path) if path.ends_with("loose.bin")))
            .expect("loose file row");
        assert!(loose.skipped_reason.is_some());
        let other_positions: Vec<usize> = discovery
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| matches!(row.id, DataSetId::OtherFiles(_)))
            .map(|(index, _)| index)
            .collect();
        let loose_position = discovery
            .rows
            .iter()
            .position(
                |row| matches!(&row.id, DataSetId::Unknown(path) if path.ends_with("loose.bin")),
            )
            .expect("loose position");
        assert!(other_positions.iter().all(|index| *index < loose_position));
    }

    #[test]
    fn synthetic_damaged_odd_and_config_files_stay_skipped() {
        let discovery = detect(&[
            input("client/help/guide.ehf", client_help_bytes()),
            input("client/pub/dat001.eif", b"not a pub".to_vec()),
            input("client/gfx/gfx001.egf", b"not an egf".to_vec()),
            input("client/gfx/odd.egf", b"not an egf".to_vec()),
            input("client/config/setup.ini", b"[player]\n".to_vec()),
            input("client/sfx/ok.wav", b"wav".to_vec()),
        ]);
        let other = discovery
            .rows
            .iter()
            .find(|row| row.id == other_row_label(OtherFileKind::Client))
            .expect("other client row");
        assert_eq!(other.candidates[0].files.len(), 1);
        assert_eq!(other.candidates[0].files[0].import_path, "sfx/ok.wav");
        for needle in ["dat001.eif", "gfx001.egf", "odd.egf", "setup.ini"] {
            let row = discovery
                .rows
                .iter()
                .find(|row| {
                    row.skipped_reason.is_some()
                        && (row
                            .source_path
                            .as_deref()
                            .is_some_and(|path| path.ends_with(needle))
                            || row
                                .source_relative
                                .as_deref()
                                .is_some_and(|path| path.ends_with(needle)))
                })
                .unwrap_or_else(|| panic!("{needle} is still listed as skipped"));
            assert!(row.skipped_reason.is_some());
        }
        assert!(discovery.rows.iter().any(|row| {
            row.source_path
                .as_deref()
                .is_some_and(|path| path.ends_with("setup.ini"))
                && row
                    .skipped_reason
                    .as_deref()
                    .unwrap()
                    .contains("not tracked")
        }));
    }

    #[test]
    fn synthetic_other_files_keep_or_replace_in_project() {
        let old_files = vec![
            input("srv/quests/00001.txt", b"quest".to_vec()),
            input("srv/notes.txt", b"old".to_vec()),
        ];
        let old_discovery = detect(&old_files);
        let row = old_discovery
            .rows
            .iter()
            .find(|row| row.id == other_row_label(OtherFileKind::Server))
            .expect("other server row");
        let mut selection = {
            let candidate = &row.candidates[row.default_candidate];
            SelectedDataset {
                id: row.id.clone(),
                label: row.label.clone(),
                format: candidate.format,
                replace_existing: false,
                files: candidate
                    .files
                    .iter()
                    .map(|entry| SelectedFile {
                        source_path: entry.source_path.clone(),
                        import_path: entry.import_path.clone(),
                        bytes: old_files
                            .iter()
                            .find(|file| file.path == entry.source_path)
                            .expect("input")
                            .bytes
                            .clone(),
                    })
                    .collect(),
            }
        };
        let mut project = Project::from_preset("0.3.x", "Keep Replace").expect("project");
        import_selected(
            std::slice::from_ref(&selection),
            &mut project,
            &mut |_, _| {},
        )
        .expect("first import");
        assert_eq!(
            project
                .passthrough
                .get("server/notes.txt")
                .map(Vec::as_slice),
            Some(b"old".as_slice())
        );
        assert!(dataset_exists_in_project(
            &project,
            &other_row_label(OtherFileKind::Server)
        ));

        let new_files = vec![
            input("srv/quests/00001.txt", b"quest".to_vec()),
            input("srv/notes.txt", b"new".to_vec()),
        ];
        let new_discovery = detect(&new_files);
        let new_row = new_discovery
            .rows
            .iter()
            .find(|row| row.id == other_row_label(OtherFileKind::Server))
            .expect("other server row");
        selection.replace_existing = false;
        selection.files = new_row.candidates[new_row.default_candidate]
            .files
            .iter()
            .map(|entry| SelectedFile {
                source_path: entry.source_path.clone(),
                import_path: entry.import_path.clone(),
                bytes: new_files
                    .iter()
                    .find(|file| file.path == entry.source_path)
                    .expect("input")
                    .bytes
                    .clone(),
            })
            .collect();
        import_selected(
            std::slice::from_ref(&selection),
            &mut project,
            &mut |_, _| {},
        )
        .expect("keep import");
        assert_eq!(
            project
                .passthrough
                .get("server/notes.txt")
                .map(Vec::as_slice),
            Some(b"old".as_slice()),
            "Keep leaves the project file unchanged"
        );

        selection.replace_existing = true;
        import_selected(
            std::slice::from_ref(&selection),
            &mut project,
            &mut |_, _| {},
        )
        .expect("replace import");
        assert_eq!(
            project
                .passthrough
                .get("server/notes.txt")
                .map(Vec::as_slice),
            Some(b"new".as_slice()),
            "Replace overwrites the project file"
        );
    }

    fn add_char_field(
        schema: &mut eostudio_core::schema::Schema,
        layout_name: &str,
        header: bool,
        name: &str,
    ) {
        use eostudio_core::schema::{DefaultValue, Encoding, Field, FieldType, LayoutItem};
        schema.fields.push(Field {
            name: name.to_owned(),
            ty: FieldType::Int { min: 0, max: 252 },
            reserved: false,
            roles: Vec::new(),
            reference: None,
            element_reference: None,
            hints: Default::default(),
            default: Some(DefaultValue::Int(0)),
            span: None,
        });
        let layout = schema
            .layouts
            .get_mut(layout_name)
            .unwrap_or_else(|| panic!("layout {layout_name}"));
        let item = LayoutItem {
            field: Some(name.to_owned()),
            encoding: Encoding::Char,
            span: None,
        };
        if header {
            layout.header.fields.push(item);
        } else {
            layout.items.push(item);
        }
    }

    #[test]
    fn project_schema_detects_imports_and_exports_custom_items() {
        let mut project = Project::from_preset("0.3.x", "Custom Items").expect("project");
        let mut schema = project.schema("items").expect("items schema").clone();
        add_char_field(&mut schema, "vanilla", false, "extra_flag");
        let source = schema.to_toml().into_bytes();
        project.set_schema("items", schema, source);
        let custom = project
            .schema("items")
            .expect("custom items schema")
            .clone();
        let mut record = blank(&custom);
        record.insert(
            "name".into(),
            eostudio_core::record::Value::Str("Sword".into()),
        );
        record.insert("extra_flag".into(), eostudio_core::record::Value::Int(42));
        let header = codec::Header {
            magic: Some("EIF".into()),
            ..codec::Header::default()
        };
        let bytes = codec::encode(&custom, vanilla::VANILLA_LAYOUT, &header, &[record])
            .expect("encode custom items");
        let files = vec![input("server/pub/dat001.eif", bytes.clone())];
        let discovery = detect_with(&files, Some(&project));
        let items = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::Table("items".to_owned()))
            .expect("custom items recognized");
        assert_eq!(items.format_for(0), DetectedFormat::VanillaPub);
        assert!(items.skipped_reason.is_none());
        let selections = selection_files(&files, &discovery.rows, |_| true);
        import_selected(&selections, &mut project, &mut |_, _| {}).expect("import custom items");
        assert_eq!(
            project.tables["items"].values().next().unwrap()["extra_flag"],
            eostudio_core::record::Value::Int(42)
        );
        let exported = vanilla::export(&mut project).expect("export custom items");
        let exported_bytes = exported
            .iter()
            .find(|file| file.path == "pub/dat001.eif")
            .expect("exported dat001.eif")
            .bytes
            .clone();
        assert_eq!(exported_bytes, bytes);

        // A standard file in the same project is skipped with a clear reason.
        let standard_schema = presets::load_table("0.3.x", "items").expect("preset items");
        let standard = encode_pub_bytes("0.3.x", "items", "EIF", &[blank(&standard_schema)]);
        let files = vec![input("server/pub/dat001.eif", standard)];
        let discovery = detect_with(&files, Some(&project));
        let skipped = discovery
            .rows
            .iter()
            .find(|row| matches!(&row.id, DataSetId::Unknown(path) if path.ends_with("dat001.eif")))
            .expect("standard file skipped");
        let reason = skipped.skipped_reason.as_deref().expect("reason");
        assert!(reason.contains("standard layout"), "{reason}");
        assert!(reason.contains("Items schema"), "{reason}");
    }

    #[test]
    fn project_schema_detects_imports_and_exports_custom_deep_table() {
        let mut project = Project::from_preset("0.3.x", "Custom Deep").expect("project");
        let mut schema = project.schema("shops").expect("shops schema").clone();
        add_char_field(&mut schema, deep::DEEP_LAYOUT, false, "extra_flag");
        let source = schema.to_toml().into_bytes();
        project.set_schema("shops", schema, source);
        let custom = project
            .schema("shops")
            .expect("custom shops schema")
            .clone();
        let mut record = blank(&custom);
        record.insert("behavior_id".into(), eostudio_core::record::Value::Int(1));
        record.insert(
            "name".into(),
            eostudio_core::record::Value::Str("Shop".into()),
        );
        record.insert("extra_flag".into(), eostudio_core::record::Value::Int(7));
        let header = codec::Header {
            magic: Some("ESF".into()),
            ..codec::Header::default()
        };
        let bytes = codec::encode(&custom, deep::DEEP_LAYOUT, &header, &[record])
            .expect("encode custom deep shops");
        let files = vec![input("deep/pub/serv_shops.epf", bytes.clone())];
        let discovery = detect_with(&files, Some(&project));
        let shops = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::Table("shops".to_owned()))
            .expect("custom deep shops recognized");
        assert_eq!(shops.format_for(0), DetectedFormat::DeepServer);
        assert!(shops.skipped_reason.is_none());
        let selections = selection_files(&files, &discovery.rows, |_| true);
        import_selected(&selections, &mut project, &mut |_, _| {}).expect("import custom deep");
        let exported = deep::export(&mut project).expect("export custom deep");
        let exported_bytes = exported
            .files
            .iter()
            .find(|file| file.path == "pub/serv_shops.epf")
            .expect("exported serv_shops.epf")
            .bytes
            .clone();
        assert_eq!(exported_bytes, bytes);

        let files = vec![input("deep/pub/serv_shops.epf", deep_shop_bytes())];
        let discovery = detect_with(&files, Some(&project));
        let skipped = discovery
            .rows
            .iter()
            .find(|row| matches!(&row.id, DataSetId::Unknown(path) if path.ends_with("serv_shops.epf")))
            .expect("standard deep file skipped");
        let reason = skipped.skipped_reason.as_deref().expect("reason");
        assert!(reason.contains("standard layout"), "{reason}");
        assert!(reason.contains("Shops schema"), "{reason}");
    }

    #[test]
    fn project_schema_detects_imports_and_exports_a_custom_map_header_field() {
        let mut project = Project::from_preset("0.3.x", "Custom Map").expect("project");
        let mut schema = project.schema("maps").expect("maps schema").clone();
        add_char_field(&mut schema, EMF_LAYOUT, true, "extra_header");
        let source = schema.to_toml().into_bytes();
        project.set_schema("maps", schema, source);
        let custom = project.schema("maps").expect("custom maps schema").clone();
        let mut map = eostudio_core::map_model::MapDocument::empty(&custom);
        eostudio_core::map_model::set_map_name(&mut map, &custom, "Extra Map");
        eostudio_core::map_model::set_map_size(&mut map, &custom, 10, 10);
        map.header
            .insert("extra_header".into(), eostudio_core::record::Value::Int(9));
        let bytes = crate::emf::encode_map(&custom, EMF_LAYOUT, "maps/00001.emf", &map)
            .expect("encode custom map");
        let files = vec![input("server/maps/00001.emf", bytes.clone())];
        let discovery = detect_with(&files, Some(&project));
        let map_row = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::Map(1))
            .expect("custom map recognized");
        assert_eq!(map_row.format_for(0), DetectedFormat::Map);
        assert!(map_row.skipped_reason.is_none());
        let selections = selection_files(&files, &discovery.rows, |_| true);
        import_selected(&selections, &mut project, &mut |_, _| {}).expect("import custom map");
        let exported = vanilla::export(&mut project).expect("export custom map");
        let mut exported_bytes = exported
            .iter()
            .find(|file| file.path == "maps/00001.emf")
            .expect("exported map")
            .bytes
            .clone();
        let mut original = bytes.clone();
        crate::emf::normalize_name_padding(&mut original);
        crate::emf::normalize_name_padding(&mut exported_bytes);
        assert_eq!(exported_bytes, original);

        let files = vec![input(
            "server/maps/00001.emf",
            minimal_map_bytes("0.3.x", "Standard"),
        )];
        let discovery = detect_with(&files, Some(&project));
        let skipped = discovery
            .rows
            .iter()
            .find(|row| matches!(&row.id, DataSetId::Unknown(path) if path.ends_with("00001.emf")))
            .expect("standard map skipped");
        let reason = skipped.skipped_reason.as_deref().expect("reason");
        assert!(reason.contains("standard layout"), "{reason}");
        assert!(reason.contains("Map schema"), "{reason}");
    }

    #[test]
    fn project_string_schema_controls_edf_detection() {
        let mut project = Project::from_preset("0.3.x", "Custom Strings").expect("project");
        let standard = b"Hello\r\n".to_vec();
        project
            .string_schema
            .tables
            .retain(|table| table.file != "dat001");
        let files = vec![input("client/data/dat001.edf", standard)];
        let discovery = detect_with(&files, Some(&project));
        let skipped = discovery
            .rows
            .iter()
            .find(|row| matches!(&row.id, DataSetId::Unknown(path) if path.ends_with("dat001.edf")))
            .expect("standard EDF skipped when project lacks table");
        let reason = skipped.skipped_reason.as_deref().expect("reason");
        assert!(reason.contains("standard layout"), "{reason}");
        assert!(reason.contains("Credits schema"), "{reason}");

        let mut table = default_string_schema()
            .tables
            .into_iter()
            .find(|table| table.file == "dat001")
            .expect("dat001 table");
        table.file = "dat013".to_owned();
        table.title = "Extra Text".to_owned();
        table.indexed = false;
        table.layout = eostudio_core::schema::StringLayout::Lines;
        table.encoding = eostudio_core::schema::StringEncoding::Plain;
        project.string_schema.tables.push(table);
        let files = vec![input("client/data/dat013.edf", b"Extra\r\n".to_vec())];
        let discovery = detect_with(&files, Some(&project));
        let recognized = discovery
            .rows
            .iter()
            .find(|row| row.id == DataSetId::ClientText("dat013".to_owned()))
            .expect("project string table recognized");
        assert_eq!(recognized.format_for(0), DetectedFormat::ClientText);
        assert!(recognized.skipped_reason.is_none());
    }
}
