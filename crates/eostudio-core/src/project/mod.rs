//! Project load and save (M1.7, DESIGN.md §4).
//!
//! A project is a plain-text folder laid out per DESIGN.md §4.1:
//!
//! ```text
//! eostudio.toml              manifest (metadata, binary headers, content hashes)
//! schema/<table>.toml        record schemas copied from a preset
//! ids.lock.toml              key -> numeric id lock
//! <table>/<key>.toml         records, with attached tables inside their owner
//! maps/<key>.toml            project maps
//! quests/<key>.oqf|.eqf      quest sources
//! gfx/<file>/<id>.png        one PNG per bitmap, with _meta.toml
//! client/<relative>          EDF TOML tables, EHF text, config text
//! passthrough/server/<rel>   server files kept verbatim
//! passthrough/client/<rel>   client files kept verbatim
//! ```
//!
//! Loading is parallel on native targets with `std::thread::scope` (no rayon)
//! and sequential on wasm; the core crate stays wasm-clean. Saving writes only
//! items marked dirty, compares bytes before writing, and deletes files of
//! removed items.

pub mod build_merge;
pub mod fs;
pub mod graphics;
pub mod links;
pub mod manifest;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_fs;
pub mod output;
#[cfg(not(target_arch = "wasm32"))]
pub mod output_scope;
pub mod reload;

pub use reload::{RecoveryRestoreItem, ReloadChange, ReloadError, ReloadReport};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use indexmap::IndexMap;
use thiserror::Error;

use crate::client_tables::{CLIENT_TABLES_FILE, ClientTables};
use crate::combat::{EquipSlot, EquipSlotKind};
use crate::formulas::{FORMULAS_FILE, FormulaField, Formulas, FormulasError};
use crate::gfx_lib::SheetKind;
use crate::gui::{GUI_DIR, GuiData, GuiError, GuiProject};
use crate::idlock::{self, IdLock};
use crate::keys::Key;
use crate::map_model::MapDocument;
use crate::quest::ProjectQuestEnv;
use crate::record::toml::{
    record_from_toml_with_owner_and_warnings, record_from_toml_with_warnings, record_to_toml,
};
use crate::record::{Record, Value, default_record};
use crate::schema::{ClientStringSchema, EnumAttrValue, PreviewPane, Role, Schema, presets};
use crate::text::decode_cp1252;
use eostudio_quest::Catalog;

pub use build_merge::BuildMergeReport;
pub use fs::{
    DirEntry, Fs, FsError, LinkStatus, MemoryFs, STALE_TEMP_AGE, is_temp_file_name, is_temp_path,
};
pub use graphics::{GfxBitmap, GfxFile, GraphicsStore};
pub use links::{
    OUTSIDE_LINK_MESSAGE, link_is_outside, outside_link_error, path_is_outside, read_project_file,
};
pub use manifest::{
    BinaryFileMeta, MANIFEST_FORMAT_VERSION, Manifest, ManifestError, ServerSchema, SqlEngine,
    TARGET_GAME_VERSIONS, Target, TargetFormat, content_hash, default_targets, derive_checksum,
    hash_bytes, ordered_target_names,
};
#[cfg(not(target_arch = "wasm32"))]
pub use native_fs::NativeFs;
pub use output::{
    OutputError, OutputFile, OutputPathError, contains_git_part, validate_relative_path,
    write_output_files,
};
#[cfg(not(target_arch = "wasm32"))]
pub use output_scope::{
    OutputFolderRefusal, OutsideOutput, OutsideOutputKind, check_output_target,
    check_project_output, classify_output, output_folder_key, project_protected_paths,
    resolve_output_folder,
};

pub const MANIFEST_FILE: &str = "eostudio.toml";
pub const LOCK_FILE: &str = "ids.lock.toml";
pub const SCHEMA_DIR: &str = "schema";
pub const MAPS_DIR: &str = "maps";
pub const QUESTS_DIR: &str = "quests";
pub const PASSTHROUGH_DIR: &str = "passthrough";
pub const GFX_DIR: &str = "gfx";
pub const CLIENT_DIR: &str = "client";
pub const BACKUP_DIR: &str = ".eostudio/backup";
pub const GITIGNORE_FILE: &str = ".gitignore";
pub const GITATTRIBUTES_FILE: &str = ".gitattributes";
/// Schema table name and project file for client string table definitions.
pub const STRINGS_SCHEMA_TABLE: &str = "strings";

/// The two quest source dialects (DESIGN.md D13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QuestDialect {
    /// The 0.0.28 original grammar, `.oqf`.
    Original,
    /// The EO+ grammar, `.eqf`.
    EoPlus,
}

impl QuestDialect {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Original => "oqf",
            Self::EoPlus => "eqf",
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension {
            "oqf" => Some(Self::Original),
            "eqf" => Some(Self::EoPlus),
            _ => None,
        }
    }
}

/// Attached records grouped by attached table name, in schema order.
pub type AttachedRecordLists = Vec<(String, Vec<Record>)>;

/// A quest source file kept verbatim in the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestSource {
    pub dialect: QuestDialect,
    pub text: String,
}

/// Optional quest metadata stored next to the source in `quests/<key>.toml`
/// (DESIGN.md §4.1; M8 D).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestMeta {
    pub title: String,
}

impl QuestMeta {
    pub fn is_empty(&self) -> bool {
        self.title.is_empty()
    }

    /// Canonical TOML text for `quests/<key>.toml`. `key` and `dialect` are
    /// derived from the source so the file stays self-describing.
    pub fn to_toml(&self, key: &Key, dialect: QuestDialect) -> String {
        let mut out = String::new();
        out.push_str("key = ");
        out.push_str(&toml_string(key.as_str()));
        out.push('\n');
        out.push_str("dialect = ");
        let dialect = match dialect {
            QuestDialect::Original => "original",
            QuestDialect::EoPlus => "eqf",
        };
        out.push_str(&toml_string(dialect));
        out.push('\n');
        out.push_str("title = ");
        out.push_str(&toml_string(&self.title));
        out.push('\n');
        out
    }

    /// Parses `quests/<key>.toml`, checking the optional `key` field against
    /// the file stem.
    pub fn from_toml(key: &Key, text: &str) -> Result<Self, String> {
        #[derive(serde::Deserialize)]
        struct File {
            #[serde(default)]
            key: Option<String>,
            #[serde(default)]
            dialect: Option<String>,
            #[serde(default)]
            title: String,
        }
        let parsed: File = toml::from_str(text).map_err(|error| error.to_string())?;
        if let Some(file_key) = parsed.key
            && file_key != key.as_str()
        {
            return Err(format!(
                "metadata key `{file_key}` does not match file name `{key}`"
            ));
        }
        if let Some(dialect) = parsed.dialect.as_deref()
            && !matches!(dialect, "original" | "eqf" | "eoplus" | "oqf")
        {
            return Err(format!("unknown quest dialect `{dialect}`"));
        }
        Ok(Self {
            title: parsed.title,
        })
    }
}

fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 || ch == '\u{7f}' => {
                out.push_str(&format!("\\u{:04X}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// A project file that could not be parsed or read on open or reload.
///
/// Broken files are left out of the model (so they can't be edited) but do not
/// stop the project from opening; they are reported in Problems and protected
/// from saving, deleting, renaming and ID assignment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrokenFile {
    /// Project-relative, slash-separated path.
    pub path: String,
    /// Plain reason (the parser message, without the path prefix).
    pub message: String,
    /// Best-known line number inside the file, when the parser reported one.
    pub line: Option<u32>,
    /// True when the file still contains Git conflict markers.
    pub merge_conflict: bool,
}

impl BrokenFile {
    /// Whether this file holds a merge conflict, which Problems links to the
    /// Git panel's actions.
    pub fn is_merge_conflict(&self) -> bool {
        self.merge_conflict
    }

    /// The plain reason shown in Problems and dialogs.
    pub fn reason(&self) -> String {
        if self.merge_conflict {
            "has a merge conflict".to_owned()
        } else if self.message.trim() == OUTSIDE_LINK_MESSAGE {
            OUTSIDE_LINK_MESSAGE.to_owned()
        } else {
            format!("couldn't be read: {}", self.message.trim())
        }
    }
}

#[derive(Debug, Error)]
pub enum ProjectError {
    #[error("{0}")]
    Fs(#[from] FsError),
    #[error("invalid eostudio.toml: {0}")]
    Manifest(#[from] ManifestError),
    #[error("invalid ids.lock.toml: {0}")]
    IdLock(#[from] idlock::IdLockError),
    #[error("invalid formulas.toml: {0}")]
    Formulas(#[from] FormulasError),
    #[error("invalid quest catalog in {path}: {message}")]
    QuestCatalog { path: String, message: String },
    #[error("invalid UTF-8 in {path}: {message}")]
    Utf8 { path: String, message: String },
    #[error("schema error in {path}:\n{message}")]
    Schema { path: String, message: String },
    #[error("{path}: {message}")]
    Parse { path: String, message: String },
    #[error("could not save {path}: {message}")]
    Save { path: String, message: String },
    #[error("unknown schema preset `{preset}`")]
    UnknownPreset { preset: String },
}

impl ProjectError {
    /// The file, line and plain reason for an error that stopped a project
    /// opening (broken eostudio.toml or schema). Other errors keep their text.
    pub fn open_error_details(&self) -> (String, Option<u32>, String) {
        let (path, line_hint, message) = match self {
            Self::Manifest(error) => {
                let message = error.to_string();
                (
                    MANIFEST_FILE.to_owned(),
                    parse_line(&message),
                    plain_reason(&message),
                )
            }
            Self::Schema { path, message } => {
                let relative = path
                    .rsplit_once('/')
                    .map_or(path.clone(), |(_, tail)| format!("{SCHEMA_DIR}/{tail}"));
                (
                    relative,
                    parse_line(message).or_else(|| parse_colon_line(message)),
                    strip_plain(message),
                )
            }
            Self::Utf8 { path, message } => (
                relative_error_path(path),
                parse_line(message),
                strip_plain(message),
            ),
            Self::Fs(error) => {
                let path = error.path();
                if path.ends_with(MANIFEST_FILE) {
                    let reason = match error {
                        FsError::NotFound { .. } => "the file was not found".to_owned(),
                        FsError::Other { message, .. } => message.clone(),
                    };
                    (MANIFEST_FILE.to_owned(), None, reason)
                } else {
                    (relative_error_path(path), None, error.to_string())
                }
            }
            other => (String::new(), None, other.to_string()),
        };
        (path, line_hint.or_else(|| parse_line(&message)), message)
    }
}

fn relative_error_path(path: &str) -> String {
    if let Some((_, tail)) = path.rsplit_once(&format!("/{SCHEMA_DIR}/")) {
        return format!("{SCHEMA_DIR}/{tail}");
    }
    if path.rsplit_once(&format!("/{MANIFEST_FILE}")).is_some() {
        return MANIFEST_FILE.to_owned();
    }
    path.rsplit_once('/')
        .map_or(path, |(_, tail)| tail)
        .to_owned()
}

/// Extracts `:line:column` from a schema-style error message.
fn parse_colon_line(message: &str) -> Option<u32> {
    let mut rest = message;
    while let Some(index) = rest.find(':') {
        let after = &rest[index + 1..];
        let digits: String = after.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if !digits.is_empty()
            && after[digits.len()..].starts_with(':')
            && let Ok(line) = digits.parse::<u32>()
        {
            return Some(line);
        }
        rest = after;
    }
    None
}

/// Extracts a `line N` or `at line N` number from a parser message.
pub fn parse_line(message: &str) -> Option<u32> {
    let lower = message.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(index) = rest.find("line ") {
        let after = &rest[index + 5..];
        let digits: String = after.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if let Ok(line) = digits.parse::<u32>() {
            return Some(line);
        }
        rest = after;
    }
    None
}

/// Reduces a multi-line parser error to its plain final explanation line.
fn plain_reason(message: &str) -> String {
    if let Some(rest) = message.strip_prefix("invalid eostudio.toml: ") {
        let lines: Vec<&str> = rest
            .lines()
            .map(str::trim)
            .filter(|line| {
                !line.is_empty()
                    && !line.starts_with('|')
                    && !line.chars().all(|ch| ch.is_ascii_digit() || ch == ' ')
                    && !line.contains("TOML parse error")
            })
            .collect();
        if let Some(last) = lines.last() {
            return (*last).to_owned();
        }
    }
    message.trim().to_owned()
}

fn strip_plain(message: &str) -> String {
    message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}

/// Files produced for a recovery snapshot plus one-line warnings for anything
/// dirty that could not be represented.
#[derive(Debug, Clone, Default)]
pub struct RecoveryFiles {
    pub items: Vec<RecoveryRestoreItem>,
    pub warnings: Vec<String>,
}

enum DirtyContent {
    Write {
        bytes: Vec<u8>,
        utf8: bool,
    },
    Delete,
    SaveError {
        message: String,
        recovery: Option<Vec<u8>>,
        utf8: bool,
    },
    Unavailable {
        message: String,
    },
}

struct DirtyFile {
    path: String,
    content: DirtyContent,
}

/// One project-file operation prepared for a save. A save snapshots these on
/// the UI thread and writes them on a background thread so an fsync on a busy
/// disk does not block editing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveAction {
    Write(Vec<u8>),
    Delete,
    SaveError(String),
    Unavailable,
}

/// One prepared file write or delete.
#[derive(Debug, Clone)]
pub struct SaveOp {
    pub path: String,
    pub action: SaveAction,
}

/// What a background save wrote, deleted and failed to write.
#[derive(Debug, Clone, Default)]
pub struct SaveRunReport {
    pub saved: BTreeMap<String, Option<String>>,
    pub failures: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
struct Dirty {
    schemas: BTreeSet<String>,
    deleted_schemas: BTreeSet<String>,
    backups: BTreeSet<String>,
    records: BTreeSet<(String, Key)>,
    deleted_records: BTreeSet<(String, Key)>,
    maps: BTreeSet<Key>,
    deleted_maps: BTreeSet<Key>,
    quests: BTreeSet<Key>,
    deleted_quests: BTreeSet<String>,
    quest_meta: BTreeSet<Key>,
    deleted_quest_meta: BTreeSet<String>,
    passthrough: BTreeSet<String>,
    deleted_passthrough: BTreeSet<String>,
    client_files: BTreeSet<String>,
    deleted_client_files: BTreeSet<String>,
    gfx_meta: BTreeSet<String>,
    deleted_gfx_meta: BTreeSet<String>,
    gfx_pngs: BTreeSet<(String, u32)>,
    deleted_gfx_pngs: BTreeSet<(String, u32)>,
    /// Project-relative layer TOML/PNG paths to write/delete.
    gfx_layer_files: BTreeSet<String>,
    deleted_gfx_layer_files: BTreeSet<String>,
    /// Project-relative paths under `gui/` (without the `gui/` prefix).
    gui_files: BTreeSet<String>,
    deleted_gui_files: BTreeSet<String>,
    lock: bool,
    manifest: bool,
    formulas: bool,
    client_tables: bool,
}

impl Dirty {
    fn is_empty(&self) -> bool {
        self.schemas.is_empty()
            && self.deleted_schemas.is_empty()
            && self.backups.is_empty()
            && self.records.is_empty()
            && self.deleted_records.is_empty()
            && self.maps.is_empty()
            && self.deleted_maps.is_empty()
            && self.quests.is_empty()
            && self.deleted_quests.is_empty()
            && self.quest_meta.is_empty()
            && self.deleted_quest_meta.is_empty()
            && self.passthrough.is_empty()
            && self.deleted_passthrough.is_empty()
            && self.client_files.is_empty()
            && self.deleted_client_files.is_empty()
            && self.gfx_meta.is_empty()
            && self.deleted_gfx_meta.is_empty()
            && self.gfx_pngs.is_empty()
            && self.deleted_gfx_pngs.is_empty()
            && self.gfx_layer_files.is_empty()
            && self.deleted_gfx_layer_files.is_empty()
            && self.gui_files.is_empty()
            && self.deleted_gui_files.is_empty()
            && !self.lock
            && !self.manifest
            && !self.formulas
            && !self.client_tables
    }
}

impl Dirty {
    fn take_excluding(
        &mut self,
        quest_dialects: &BTreeMap<Key, String>,
        excluded: &BTreeSet<String>,
        held: &mut Dirty,
    ) {
        macro_rules! move_set {
            ($field:ident, |$item:ident| $path:expr) => {{
                let mut moved = Vec::new();
                self.$field.retain(|$item| {
                    let path = $path;
                    if excluded.contains(&path) {
                        moved.push($item.clone());
                        false
                    } else {
                        true
                    }
                });
                held.$field.extend(moved);
            }};
        }
        move_set!(schemas, |table| format!("{SCHEMA_DIR}/{table}.toml"));
        move_set!(deleted_schemas, |table| format!(
            "{SCHEMA_DIR}/{table}.toml"
        ));
        move_set!(backups, |relative| format!("{BACKUP_DIR}/{relative}"));
        move_set!(records, |item| format!("{}/{}.toml", item.0, item.1));
        move_set!(deleted_records, |item| format!(
            "{}/{}.toml",
            item.0, item.1
        ));
        move_set!(maps, |key| format!("{MAPS_DIR}/{key}.toml"));
        move_set!(deleted_maps, |key| format!("{MAPS_DIR}/{key}.toml"));
        move_set!(quests, |key| {
            let extension = quest_dialects.get(key).map(String::as_str).unwrap_or("oqf");
            format!("{QUESTS_DIR}/{key}.{extension}")
        });
        move_set!(deleted_quests, |relative| relative.clone());
        move_set!(quest_meta, |key| format!("{QUESTS_DIR}/{key}.toml"));
        move_set!(deleted_quest_meta, |relative| relative.clone());
        move_set!(passthrough, |relative| {
            format!("{PASSTHROUGH_DIR}/{relative}")
        });
        move_set!(deleted_passthrough, |relative| {
            format!("{PASSTHROUGH_DIR}/{relative}")
        });
        move_set!(client_files, |relative| {
            format!("{CLIENT_DIR}/{relative}")
        });
        move_set!(deleted_client_files, |relative| {
            format!("{CLIENT_DIR}/{relative}")
        });
        move_set!(gfx_meta, |file| format!("{GFX_DIR}/{file}/_meta.toml"));
        move_set!(deleted_gfx_meta, |file| {
            format!("{GFX_DIR}/{file}/_meta.toml")
        });
        move_set!(gfx_pngs, |item| format!(
            "{GFX_DIR}/{}/{}.png",
            item.0, item.1
        ));
        move_set!(deleted_gfx_pngs, |item| {
            format!("{GFX_DIR}/{}/{}.png", item.0, item.1)
        });
        move_set!(gfx_layer_files, |path| path.clone());
        move_set!(deleted_gfx_layer_files, |path| path.clone());
        move_set!(gui_files, |relative| format!("{GUI_DIR}/{relative}"));
        move_set!(deleted_gui_files, |relative| format!(
            "{GUI_DIR}/{relative}"
        ));
        for (flag, path) in [
            (&mut self.lock, LOCK_FILE),
            (&mut self.manifest, MANIFEST_FILE),
            (&mut self.formulas, FORMULAS_FILE),
            (&mut self.client_tables, CLIENT_TABLES_FILE),
        ] {
            if *flag && excluded.contains(path) {
                *flag = false;
                match path {
                    LOCK_FILE => held.lock = true,
                    MANIFEST_FILE => held.manifest = true,
                    FORMULAS_FILE => held.formulas = true,
                    CLIENT_TABLES_FILE => held.client_tables = true,
                    _ => {}
                }
            }
        }
    }

    /// Drops dirty markers for paths whose save action was just written and
    /// is still what the model wants saved.
    fn clear_paths(&mut self, clear: &BTreeSet<String>, quest_dialects: &BTreeMap<Key, String>) {
        if clear.is_empty() {
            return;
        }
        macro_rules! drop_paths {
            ($field:ident, |$item:ident| $path:expr) => {{
                self.$field.retain(|$item| {
                    let path = $path;
                    !clear.contains(&path)
                });
            }};
        }
        drop_paths!(schemas, |table| format!("{SCHEMA_DIR}/{table}.toml"));
        drop_paths!(deleted_schemas, |table| format!(
            "{SCHEMA_DIR}/{table}.toml"
        ));
        drop_paths!(backups, |relative| format!("{BACKUP_DIR}/{relative}"));
        drop_paths!(records, |item| format!("{}/{}.toml", item.0, item.1));
        drop_paths!(deleted_records, |item| format!(
            "{}/{}.toml",
            item.0, item.1
        ));
        drop_paths!(maps, |key| format!("{MAPS_DIR}/{key}.toml"));
        drop_paths!(deleted_maps, |key| format!("{MAPS_DIR}/{key}.toml"));
        drop_paths!(quests, |key| {
            let extension = quest_dialects.get(key).map(String::as_str).unwrap_or("oqf");
            format!("{QUESTS_DIR}/{key}.{extension}")
        });
        drop_paths!(deleted_quests, |relative| relative.clone());
        drop_paths!(quest_meta, |key| format!("{QUESTS_DIR}/{key}.toml"));
        drop_paths!(deleted_quest_meta, |relative| relative.clone());
        drop_paths!(passthrough, |relative| format!(
            "{PASSTHROUGH_DIR}/{relative}"
        ));
        drop_paths!(deleted_passthrough, |relative| format!(
            "{PASSTHROUGH_DIR}/{relative}"
        ));
        drop_paths!(client_files, |relative| format!("{CLIENT_DIR}/{relative}"));
        drop_paths!(deleted_client_files, |relative| format!(
            "{CLIENT_DIR}/{relative}"
        ));
        drop_paths!(gfx_meta, |file| format!("{GFX_DIR}/{file}/_meta.toml"));
        drop_paths!(deleted_gfx_meta, |file| {
            format!("{GFX_DIR}/{file}/_meta.toml")
        });
        drop_paths!(gfx_pngs, |item| format!(
            "{GFX_DIR}/{}/{}.png",
            item.0, item.1
        ));
        drop_paths!(deleted_gfx_pngs, |item| format!(
            "{GFX_DIR}/{}/{}.png",
            item.0, item.1
        ));
        drop_paths!(gfx_layer_files, |path| path.clone());
        drop_paths!(deleted_gfx_layer_files, |path| path.clone());
        drop_paths!(gui_files, |relative| format!("{GUI_DIR}/{relative}"));
        drop_paths!(deleted_gui_files, |relative| format!(
            "{GUI_DIR}/{relative}"
        ));
        for (flag, path) in [
            (&mut self.lock, LOCK_FILE),
            (&mut self.manifest, MANIFEST_FILE),
            (&mut self.formulas, FORMULAS_FILE),
            (&mut self.client_tables, CLIENT_TABLES_FILE),
        ] {
            if clear.contains(path) {
                *flag = false;
            }
        }
    }

    fn merge(&mut self, other: Dirty) {
        self.schemas.extend(other.schemas);
        self.deleted_schemas.extend(other.deleted_schemas);
        self.backups.extend(other.backups);
        self.records.extend(other.records);
        self.deleted_records.extend(other.deleted_records);
        self.maps.extend(other.maps);
        self.deleted_maps.extend(other.deleted_maps);
        self.quests.extend(other.quests);
        self.deleted_quests.extend(other.deleted_quests);
        self.quest_meta.extend(other.quest_meta);
        self.deleted_quest_meta.extend(other.deleted_quest_meta);
        self.passthrough.extend(other.passthrough);
        self.deleted_passthrough.extend(other.deleted_passthrough);
        self.client_files.extend(other.client_files);
        self.deleted_client_files.extend(other.deleted_client_files);
        self.gfx_meta.extend(other.gfx_meta);
        self.deleted_gfx_meta.extend(other.deleted_gfx_meta);
        self.gfx_pngs.extend(other.gfx_pngs);
        self.deleted_gfx_pngs.extend(other.deleted_gfx_pngs);
        self.gfx_layer_files.extend(other.gfx_layer_files);
        self.deleted_gfx_layer_files
            .extend(other.deleted_gfx_layer_files);
        self.gui_files.extend(other.gui_files);
        self.deleted_gui_files.extend(other.deleted_gui_files);
        self.lock |= other.lock;
        self.manifest |= other.manifest;
        self.formulas |= other.formulas;
        self.client_tables |= other.client_tables;
    }
}

/// What the app last saw on disk for each project-relative path: the content
/// hash (`Some`) or that the path was absent (`None`). Decoders and thumbnail
/// services share this tracker only to fill in a missing entry; saves and
/// handled reloads replace entries authoritatively.
#[derive(Clone, Debug, Default)]
pub struct SeenContentTracker {
    entries: Arc<Mutex<BTreeMap<String, Option<String>>>>,
}

impl SeenContentTracker {
    fn from_baseline(baseline: &BTreeMap<String, String>) -> Self {
        let entries = baseline
            .iter()
            .map(|(path, hash)| (path.clone(), Some(hash.clone())))
            .collect();
        Self {
            entries: Arc::new(Mutex::new(entries)),
        }
    }

    /// Records bytes read from disk only when this path has no entry yet, so a
    /// read between an external change and the watcher batch cannot hide it.
    pub fn record(&self, relative: &str, bytes: &[u8]) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        entries
            .entry(relative.to_owned())
            .or_insert_with(|| Some(hash_bytes(bytes)));
    }

    /// Replaces the last seen disk content (a content hash or absent).
    pub fn set(&self, relative: &str, value: Option<String>) {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(relative.to_owned(), value);
    }

    pub fn value(&self, relative: &str) -> Option<Option<String>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(relative)
            .cloned()
    }

    /// Puts a path back to its previous tracked value (including absence).
    pub fn restore(&self, relative: &str, previous: Option<Option<String>>) {
        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match previous {
            Some(value) => {
                entries.insert(relative.to_owned(), value);
            }
            None => {
                entries.remove(relative);
            }
        }
    }
}

/// Whether saves from this Project instance should update the shared seen
/// content map. Clones used as independent snapshots start detached; the live
/// project (and an `Arc::make_mut` continuation) claims ownership explicitly.
#[derive(Debug)]
struct SeenWriter(bool);

impl Clone for SeenWriter {
    fn clone(&self) -> Self {
        Self(false)
    }
}

static NEXT_PROJECT_INSTANCE: AtomicUsize = AtomicUsize::new(1);

/// The in-memory project model.
#[derive(Debug, Clone)]
pub struct Project {
    pub manifest: Manifest,
    pub schemas: IndexMap<String, Schema>,
    pub tables: IndexMap<String, IndexMap<Key, Record>>,
    /// Attached tables stored with their owner records:
    /// `attached[attached_table][owner_key]` is that owner's list of records.
    pub attached: IndexMap<String, IndexMap<Key, Vec<Record>>>,
    /// Canonical schema-driven map documents keyed by map key.
    pub map_documents: IndexMap<Key, MapDocument>,
    pub quests: IndexMap<Key, QuestSource>,
    /// Optional quest metadata (`quests/<key>.toml`), keyed by the quest key.
    pub quest_meta: IndexMap<Key, QuestMeta>,
    /// Files kept verbatim, keyed by `server/<path>` or `client/<path>`.
    pub passthrough: IndexMap<String, Vec<u8>>,
    /// Canonical project files under `client/`, keyed relative to that folder
    /// (for example `strings/dat001.toml`, `help/FAQ.txt`).
    pub client_files: IndexMap<String, Vec<u8>>,
    /// Lazy graphics store: metadata loaded at project load, PNG bytes on demand.
    pub graphics: GraphicsStore,
    /// Valid saved paint-layer stacks, keyed by frame identity.
    pub gfx_layers: IndexMap<crate::gfx_layers::GfxLayerKey, crate::gfx_layers::GfxFrameLayers>,
    /// Stale layer stacks found at load, reported in Problems and cleared when
    /// Save removes their files.
    pub stale_gfx_layers: Vec<crate::gfx_layers::StaleGfxLayer>,
    /// Graphics entries whose saved layers were dropped, drained by the app to
    /// log one plain-language message per entry.
    gfx_layer_notices: Vec<(String, u32)>,
    pub lock: IdLock,
    /// Project formulas and class stat groups (`formulas.toml`).
    pub formulas: Formulas,
    /// Editable client drawing values (`gfx/client_tables.toml`).
    pub client_tables: ClientTables,
    /// True when `gfx/client_tables.toml` was absent at open/reload; the next
    /// save of any change writes the defaults there.
    client_tables_missing: bool,
    /// Bumped whenever the drawing values change, so previews can cheaply see
    /// whether they need to rebuild.
    client_tables_generation: u64,
    /// Project overlay under `gui/` (files present replace the built-in ones).
    pub gui: GuiProject,
    /// Bumped whenever the GUI overlay changes.
    gui_generation: u64,
    /// Merged quest signature catalogue (built-in plus `schema/quests.toml`).
    pub quest_catalog: Catalog,
    /// Raw `schema/quests.toml` override when the project has one.
    pub quest_catalog_override: Option<String>,
    /// Notes from `Project::load` for the Output pane (for example a repaired
    /// conflicted id lock or schema warnings).
    pub load_notes: Vec<String>,
    /// Project files that could not be read or parsed, keyed by project-relative
    /// path. They are never written, deleted, renamed or given an id.
    pub broken_files: BTreeMap<String, BrokenFile>,
    /// Client string table definitions (`schema/strings.toml`).
    pub string_schema: ClientStringSchema,
    /// Raw schema source bytes, keyed by table name.
    pub schema_files: IndexMap<String, Vec<u8>>,
    /// Staged backup files under `.eostudio/backup/`, keyed by their path
    /// relative to that directory (`<name>/<table>.toml`). Written by the next
    /// save and kept on disk until the user removes them after committing.
    pub schema_backups: IndexMap<String, Vec<u8>>,
    /// Monotonic model revision, bumped on every project mutation so derived
    /// caches (for example the map usage index) can invalidate lazily.
    revision: u64,
    /// Monotonic revision of map data that can affect walkability (specs,
    /// warps, relog positions and maps themselves).
    walkability_revision: u64,
    /// Monotonic revision of installed schemas (map layers, enums, layouts).
    schema_revision: u64,
    /// The one answer to "what did the app last see on disk for this path?":
    /// a content hash or absence. Updated on load, save, deletion, handled
    /// reloads and Keep Mine; the watcher filter asks only this.
    seen_content: SeenContentTracker,
    /// This instance owns the live disk-seen map (see [`SeenWriter`]).
    seen_writer: SeenWriter,
    /// Canonical content hashes of the project files at load/save, used to clear
    /// dirty markers when undo returns an item to its saved content.
    clean_content: BTreeMap<String, String>,
    /// Hashes of the actual bytes read from / written to disk at load, save or
    /// external reload, used to detect a newer disk version before saving.
    disk_baseline: BTreeMap<String, String>,
    /// Incremented after every successful studio save.
    save_generation: u64,
    dirty: Dirty,
    /// Stable identity shared by clones of one loaded or created project.
    instance_id: usize,
}

type RemovedTableData = (
    Option<IndexMap<Key, Record>>,
    Option<IndexMap<Key, Vec<Record>>>,
);

impl Project {
    /// Creates an in-memory project from a built-in schema preset.
    ///
    /// Every schema/manifest/lock file is marked dirty so a first save writes
    /// them; records are added through the mutating helpers below.
    pub fn from_preset(preset: &str, name: &str) -> Result<Self, ProjectError> {
        if !presets::preset_names().contains(&preset) {
            return Err(ProjectError::UnknownPreset {
                preset: preset.to_owned(),
            });
        }
        let schemas = presets::load(preset)
            .into_iter()
            .map(|schema| (schema.table.clone(), schema))
            .collect::<IndexMap<_, _>>();
        let mut schema_files = presets::preset_sources(preset)
            .into_iter()
            .map(|(table, source)| (table.to_owned(), source.as_bytes().to_vec()))
            .collect::<IndexMap<_, _>>();
        let strings_source = presets::string_schema_source(preset);
        let string_schema = Schema::parse(
            &format!("presets/{preset}/{STRINGS_SCHEMA_TABLE}.toml"),
            strings_source,
            &[],
        )
        .unwrap_or_else(|errors| panic!("invalid built-in strings schema for {preset}: {errors}"))
        .strings
        .unwrap_or_default();
        schema_files.insert(
            STRINGS_SCHEMA_TABLE.to_owned(),
            strings_source.as_bytes().to_vec(),
        );
        let mut tables = IndexMap::new();
        let mut attached = IndexMap::new();
        for schema in schemas.values() {
            if schema.table == "maps" {
                continue;
            }
            if schema.attach_to.is_some() {
                attached.insert(schema.table.clone(), IndexMap::<Key, Vec<Record>>::new());
            } else {
                tables.insert(schema.table.clone(), IndexMap::new());
            }
        }
        let schemas_dirty: BTreeSet<String> = schema_files.keys().cloned().collect();
        let dirty = Dirty {
            manifest: true,
            lock: true,
            formulas: true,
            client_tables: true,
            schemas: schemas_dirty,
            ..Dirty::default()
        };
        Ok(Self {
            manifest: Manifest::new(name, preset),
            schemas,
            tables,
            attached,
            map_documents: IndexMap::new(),
            quests: IndexMap::new(),
            quest_meta: IndexMap::new(),
            passthrough: IndexMap::new(),
            client_files: IndexMap::new(),
            graphics: GraphicsStore::default(),
            gfx_layers: IndexMap::new(),
            stale_gfx_layers: Vec::new(),
            gfx_layer_notices: Vec::new(),
            lock: IdLock::new(),
            formulas: Formulas::defaults(),
            client_tables: ClientTables::for_preset(preset).map_err(|_| {
                ProjectError::UnknownPreset {
                    preset: preset.to_owned(),
                }
            })?,
            client_tables_missing: false,
            client_tables_generation: 0,
            gui: GuiProject::default(),
            gui_generation: 0,
            quest_catalog: Catalog::default_catalog(),
            quest_catalog_override: None,
            load_notes: Vec::new(),
            broken_files: BTreeMap::new(),
            string_schema,
            schema_files,
            schema_backups: IndexMap::new(),
            revision: 0,
            walkability_revision: 0,
            schema_revision: 0,
            seen_content: SeenContentTracker::default(),
            seen_writer: SeenWriter(true),
            clean_content: BTreeMap::new(),
            disk_baseline: BTreeMap::new(),
            save_generation: 0,
            dirty,
            instance_id: NEXT_PROJECT_INSTANCE.fetch_add(1, Ordering::Relaxed),
        })
    }

    /// Shared tracker for content read on demand by decoders and thumbnails.
    pub fn seen_content_tracker(&self) -> SeenContentTracker {
        self.seen_content.clone()
    }

    /// Marks this project as the live instance whose saves update the seen map.
    pub fn claim_seen_writer(&mut self) {
        self.seen_writer = SeenWriter(true);
    }

    pub fn schema(&self, table: &str) -> Option<&Schema> {
        self.schemas.get(table)
    }

    /// Project lookups for the quest language core: resolves symbolic references,
    /// lists candidate keys and exposes the merged quest signature catalogue.
    pub fn quest_env(&self) -> ProjectQuestEnv<'_> {
        ProjectQuestEnv::new(self)
    }

    /// Whether an NPC record's type belongs to the project schema's `combat`
    /// flag on `NpcType`. The vanilla presets mark types 1-5 fightable; a
    /// project schema can change the flag to include or exclude types.
    pub fn npc_is_fightable(&self, record: &Record) -> bool {
        let Some(schema) = self.schema("npcs") else {
            return false;
        };
        let Some(field) = schema
            .fields
            .iter()
            .find(|field| field.role(&Role::NpcType))
        else {
            return false;
        };
        schema.field_has_flag(field, record, "combat")
    }

    /// The item type enum attribute `attr` for an item record, resolved
    /// through the field with the `item_type` role and that field's enum.
    pub fn item_type_attr(&self, record: &Record, attr: &str) -> Option<&EnumAttrValue> {
        let schema = self.schema("items")?;
        let field = schema
            .fields
            .iter()
            .find(|field| field.role(&Role::ItemType))?;
        schema.field_enum_attr(field, record, attr)
    }

    /// The equipment slot from the item type's `equip_slot` attribute. For
    /// two-slot types (`ring`, `armlet`, `bracer`) this is the first slot; use
    /// [`Self::item_equip_slot_kind`] to find all candidates.
    pub fn item_equip_slot(&self, record: &Record) -> Option<EquipSlot> {
        self.item_equip_slot_kind(record)
            .map(|kind| kind.candidates()[0])
    }

    /// The equipment slot kind from the item type's `equip_slot` attribute.
    pub fn item_equip_slot_kind(&self, record: &Record) -> Option<EquipSlotKind> {
        self.item_type_attr(record, "equip_slot")
            .and_then(EnumAttrValue::as_str)
            .and_then(EquipSlotKind::parse)
    }

    /// The worn paperdoll graphic library pair from the item type's
    /// `paperdoll` attribute (`None` means no worn graphic).
    pub fn item_paperdoll(&self, record: &Record) -> Option<SheetKind> {
        self.item_type_attr(record, "paperdoll")
            .and_then(EnumAttrValue::as_str)
            .and_then(SheetKind::from_paperdoll_name)
    }

    /// The field holding the item type's doll graphic (`doll_field`).
    pub fn item_doll_field(&self, record: &Record) -> Option<&str> {
        self.item_type_attr(record, "doll_field")
            .and_then(EnumAttrValue::as_str)
    }

    /// The field holding the item type's gender value (`gender_field`).
    pub fn item_gender_field(&self, record: &Record) -> Option<&str> {
        self.item_type_attr(record, "gender_field")
            .and_then(EnumAttrValue::as_str)
    }

    /// The worn doll graphic value from the field named by `doll_field`.
    pub fn item_doll_graphic(&self, record: &Record) -> Option<i64> {
        let field = self.item_doll_field(record)?;
        match record.get(field) {
            Some(Value::Int(value)) => Some(*value),
            _ => None,
        }
    }

    /// Whether the item type's gender field selects male (`true`) or female
    /// (`false`). `None` when the type has no `gender_field` or the field
    /// value is absent.
    pub fn item_gender(&self, record: &Record) -> Option<bool> {
        let field = self.item_gender_field(record)?;
        match record.get(field) {
            Some(Value::Int(value)) => Some(*value != 0),
            Some(Value::Bool(value)) => Some(*value),
            _ => None,
        }
    }

    /// The preview panes requested by the item type's `previews` attribute.
    /// Item types without the attribute show the inventory and ground panes,
    /// plus the equipment pane when the type has a `paperdoll` library.
    pub fn item_previews(&self, record: &Record) -> Vec<PreviewPane> {
        let default_panes = || {
            let mut panes = vec![PreviewPane::Inventory, PreviewPane::Ground];
            if self.item_paperdoll(record).is_some() {
                panes.push(PreviewPane::Equipment);
            }
            panes
        };
        let Some(value) = self.item_type_attr(record, "previews") else {
            return default_panes();
        };
        let Some(values) = value.as_list() else {
            return default_panes();
        };
        let mut panes = Vec::with_capacity(values.len());
        for value in values {
            if let Some(pane) = PreviewPane::parse(value)
                && !panes.contains(&pane)
            {
                panes.push(pane);
            }
        }
        panes
    }

    /// Whether the project has unsaved additions, changes or deletions.
    pub fn is_dirty(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Stable identity shared by clones of one loaded or created project.
    pub fn instance_id(&self) -> usize {
        self.instance_id
    }

    /// Monotonic revision changed by every model mutation.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Monotonic revision of installed schemas (rebuilt palette lookup).
    pub fn schema_revision(&self) -> u64 {
        self.schema_revision
    }

    /// Revision of only the map data that can affect walkability: map tile
    /// specs, warps and relog positions.
    pub fn walkability_revision(&self) -> u64 {
        self.walkability_revision
    }

    pub(crate) fn touch_walkability(&mut self) {
        self.walkability_revision = self.walkability_revision.wrapping_add(1);
    }

    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// The schemas attached to `owner_table`, in schema order.
    pub fn attached_schemas(&self, owner_table: &str) -> Vec<&Schema> {
        self.schemas
            .values()
            .filter(|schema| {
                schema
                    .attach_to
                    .as_ref()
                    .is_some_and(|attachment| attachment.table == owner_table)
            })
            .collect()
    }

    pub fn mark_manifest_dirty(&mut self) {
        self.touch();
        self.dirty.manifest = true;
    }

    /// The display name of one graphics library (`gfx015` -> "Male Hats" or
    /// the project's override).
    pub fn gfx_display_name(&self, file: &str) -> String {
        self.manifest.gfx_name(file)
    }

    /// Sets a graphics library name override and marks the manifest dirty.
    /// Returns whether the stored name changed.
    pub fn set_gfx_name(&mut self, number: u32, name: Option<&str>) -> bool {
        let before = self.manifest.gfx_name_override(number).map(str::to_owned);
        self.manifest.set_gfx_name(number, name);
        let after = self.manifest.gfx_name_override(number).map(str::to_owned);
        if before != after {
            self.mark_manifest_dirty();
            true
        } else {
            false
        }
    }

    pub fn mark_lock_dirty(&mut self) {
        self.touch();
        self.dirty.lock = true;
    }

    pub fn mark_formulas_dirty(&mut self) {
        self.touch();
        self.dirty.formulas = true;
    }

    pub fn mark_client_tables_dirty(&mut self) {
        self.touch();
        self.dirty.client_tables = true;
    }

    /// Replaces the editable client drawing values and marks
    /// `gfx/client_tables.toml` dirty when anything changed.
    pub fn set_client_tables(&mut self, tables: ClientTables) -> bool {
        if tables == self.client_tables {
            return false;
        }
        self.client_tables = tables;
        self.client_tables_missing = false;
        self.client_tables_generation = self.client_tables_generation.wrapping_add(1);
        self.dirty.client_tables = true;
        self.touch();
        true
    }

    /// Revision of the drawing values for preview invalidation.
    pub fn client_tables_generation(&self) -> u64 {
        self.client_tables_generation
    }

    /// The merged GUI data: built-in files with the project overlay applied.
    pub fn gui_data(&self) -> GuiData {
        self.gui.data_for_preset(&self.manifest.preset)
    }

    /// Revision of the GUI overlay for preview invalidation.
    pub fn gui_generation(&self) -> u64 {
        self.gui_generation
    }

    /// Replaces or adds one project GUI file under `gui/` and marks it dirty.
    pub fn set_gui_file(&mut self, relative: &str, text: &str) -> Result<(), GuiError> {
        self.gui.set_file_text(relative, text)?;
        self.dirty.deleted_gui_files.remove(relative);
        self.dirty.gui_files.insert(relative.to_owned());
        self.gui_generation = self.gui_generation.wrapping_add(1);
        self.touch();
        Ok(())
    }

    /// Removes one project GUI file (falling back to the built-in one) and
    /// schedules its file for deletion.
    pub fn remove_gui_file(&mut self, relative: &str) -> bool {
        if !self.gui.clear_file(relative) {
            return false;
        }
        self.dirty.gui_files.remove(relative);
        self.dirty.deleted_gui_files.insert(relative.to_owned());
        self.gui_generation = self.gui_generation.wrapping_add(1);
        self.touch();
        true
    }

    /// Marks one GUI overlay file dirty from the current model.
    pub fn mark_gui_file_dirty(&mut self, relative: &str) {
        if self.gui.contains_file(relative) {
            self.dirty.gui_files.insert(relative.to_owned());
        } else {
            self.dirty.deleted_gui_files.insert(relative.to_owned());
        }
        self.gui_generation = self.gui_generation.wrapping_add(1);
        self.touch();
    }

    /// Replaces one formula expression and marks `formulas.toml` dirty.
    pub fn set_formula(&mut self, field: &FormulaField, expr: String) -> Option<String> {
        let old = self.formulas.set(field, expr)?;
        self.dirty.formulas = true;
        self.touch();
        Some(old)
    }

    pub fn mark_schema_dirty(&mut self, table: &str) {
        self.touch();
        self.dirty.schemas.insert(table.to_owned());
    }

    /// Installs a validated schema and its canonical source bytes (M5 schema
    /// edits) and marks `schema/<table>.toml` dirty.
    pub fn set_schema(&mut self, table: &str, schema: Schema, source: Vec<u8>) {
        self.schemas.insert(table.to_owned(), schema);
        self.schema_files.insert(table.to_owned(), source);
        self.schema_revision = self.schema_revision.wrapping_add(1);
        self.dirty.deleted_schemas.remove(table);
        self.mark_schema_dirty(table);
    }

    /// Removes a schema and its source bytes, scheduling `schema/<table>.toml`
    /// for deletion. Returns the old schema and source for undo.
    pub fn take_schema(&mut self, table: &str) -> Option<(Schema, Vec<u8>)> {
        let schema = self.schemas.shift_remove(table)?;
        let source = self.schema_files.shift_remove(table).unwrap_or_default();
        self.dirty.schemas.remove(table);
        self.dirty.deleted_schemas.insert(table.to_owned());
        self.touch();
        Some((schema, source))
    }

    /// Adds an empty record table map when a new schema is installed.
    pub fn ensure_schema_table(&mut self, table: &str) {
        let Some(schema) = self.schemas.get(table) else {
            return;
        };
        if schema.attach_to.is_some() {
            self.attached.entry(table.to_owned()).or_default();
        } else if table != "maps" {
            self.tables.entry(table.to_owned()).or_default();
        }
    }

    /// Removes all records of a table and schedules their files for deletion.
    /// Returns the removed record maps for undo.
    pub fn remove_schema_table_data(&mut self, table: &str) -> RemovedTableData {
        let records = self.tables.shift_remove(table);
        if let Some(records) = &records {
            for key in records.keys() {
                self.dirty.records.remove(&(table.to_owned(), key.clone()));
                self.dirty
                    .deleted_records
                    .insert((table.to_owned(), key.clone()));
            }
        }
        let attached = self.attached.shift_remove(table);
        if attached.is_some() {
            // Attached records live inside their owner's files; touching the
            // owners rewrites their files without the attached sections.
            let owner_table = self
                .schemas
                .get(table)
                .and_then(|schema| schema.attach_to.as_ref())
                .map(|attachment| attachment.table.clone());
            if let Some(owner_table) = owner_table {
                let owners: Vec<Key> = self
                    .tables
                    .get(&owner_table)
                    .map(|records| records.keys().cloned().collect())
                    .unwrap_or_default();
                for owner in owners {
                    self.mark_record_dirty(&owner_table, &owner);
                }
            }
        }
        self.touch();
        (records, attached)
    }

    /// Restores removed record maps and marks their files dirty.
    pub fn restore_schema_table_data(
        &mut self,
        table: &str,
        records: Option<IndexMap<Key, Record>>,
        attached: Option<IndexMap<Key, Vec<Record>>>,
    ) {
        if let Some(records) = records {
            for key in records.keys() {
                self.dirty
                    .deleted_records
                    .remove(&(table.to_owned(), key.clone()));
            }
            self.tables.insert(table.to_owned(), records);
            let keys: Vec<Key> = self
                .tables
                .get(table)
                .map(|records| records.keys().cloned().collect())
                .unwrap_or_default();
            for key in keys {
                self.mark_record_dirty(table, &key);
            }
        }
        if let Some(attached) = attached {
            self.attached.insert(table.to_owned(), attached);
            if let Some(owner_table) = self
                .schemas
                .get(table)
                .and_then(|schema| schema.attach_to.as_ref())
                .map(|attachment| attachment.table.clone())
            {
                let owners: Vec<Key> = self
                    .tables
                    .get(&owner_table)
                    .map(|records| records.keys().cloned().collect())
                    .unwrap_or_default();
                for owner in owners {
                    self.mark_record_dirty(&owner_table, &owner);
                }
            }
        }
        self.touch();
    }

    /// Stages a schema-edit backup under `.eostudio/backup/` for the next save.
    /// `relative` is `<name>/<table>.toml`.
    pub fn stage_schema_backup(&mut self, relative: String, bytes: Vec<u8>) {
        self.touch();
        self.schema_backups.insert(relative.clone(), bytes);
        self.dirty.backups.insert(relative);
    }

    pub fn mark_record_dirty(&mut self, table: &str, key: &Key) {
        self.touch();
        let item = (table.to_owned(), key.clone());
        self.dirty.deleted_records.remove(&item);
        self.dirty.records.insert(item);
        // A schema added in memory for an older project is written when its
        // first record is saved.
        let schema_path = format!("{SCHEMA_DIR}/{table}.toml");
        if self.schema_files.contains_key(table) && !self.disk_baseline.contains_key(&schema_path) {
            self.dirty.schemas.insert(table.to_owned());
        }
    }

    pub fn mark_map_dirty(&mut self, key: &Key) {
        self.touch();
        self.dirty.deleted_maps.remove(key);
        self.dirty.maps.insert(key.clone());
    }

    pub fn mark_quest_dirty(&mut self, key: &Key) {
        self.touch();
        // Remove any stale deletion for this key's current dialect.
        self.dirty
            .deleted_quests
            .retain(|path| !path.starts_with(&format!("{QUESTS_DIR}/{key}.")));
        self.dirty.quests.insert(key.clone());
    }

    pub fn mark_quest_meta_dirty(&mut self, key: &Key) {
        self.touch();
        self.dirty
            .deleted_quest_meta
            .retain(|path| path != &format!("{QUESTS_DIR}/{key}.toml"));
        self.dirty.quest_meta.insert(key.clone());
    }

    /// Inserts, replaces or removes the optional metadata of `key`.
    pub fn set_quest_meta(&mut self, key: Key, meta: Option<QuestMeta>) {
        match meta {
            Some(meta) if !meta.is_empty() => {
                self.quest_meta.insert(key.clone(), meta);
                self.mark_quest_meta_dirty(&key);
            }
            _ => {
                let removed = self.quest_meta.shift_remove(&key);
                if removed.is_some() {
                    self.dirty.quest_meta.remove(&key);
                    self.dirty
                        .deleted_quest_meta
                        .insert(format!("{QUESTS_DIR}/{key}.toml"));
                    self.touch();
                }
            }
        }
    }

    pub fn mark_passthrough_dirty(&mut self, relative: &str) {
        self.touch();
        self.dirty.deleted_passthrough.remove(relative);
        self.dirty.passthrough.insert(relative.to_owned());
    }

    pub fn mark_client_file_dirty(&mut self, relative: &str) {
        self.touch();
        self.dirty.deleted_client_files.remove(relative);
        self.dirty.client_files.insert(relative.to_owned());
    }

    /// Replaces this project's model with `snapshot` in one whole-project
    /// change (used to undo or redo an import). Disk bookkeeping and the
    /// instance identity stay with the live project; every snapshot file is
    /// marked dirty and files that existed only before are scheduled for
    /// deletion, so the next save writes the restored state.
    pub fn restore_snapshot(&mut self, snapshot: &Project) {
        let old_records: Vec<(String, Key)> = self
            .tables
            .iter()
            .flat_map(|(table, records)| {
                records.keys().map(move |key| (table.clone(), key.clone()))
            })
            .collect();
        let old_maps: Vec<Key> = self.map_documents.keys().cloned().collect();
        let old_quests: Vec<(Key, String)> = self
            .quests
            .iter()
            .map(|(key, source)| {
                (
                    key.clone(),
                    format!("{QUESTS_DIR}/{key}.{}", source.dialect.extension()),
                )
            })
            .collect();
        let old_quest_meta: Vec<Key> = self.quest_meta.keys().cloned().collect();
        let old_schemas: Vec<String> = self.schema_files.keys().cloned().collect();
        let old_passthrough: Vec<String> = self.passthrough.keys().cloned().collect();
        let old_client_files: Vec<String> = self.client_files.keys().cloned().collect();
        let old_gui_files: Vec<String> = self.gui.file_paths();
        let old_gfx_files: Vec<String> = self.graphics.files.keys().cloned().collect();

        self.manifest = snapshot.manifest.clone();
        self.schemas = snapshot.schemas.clone();
        self.tables = snapshot.tables.clone();
        self.attached = snapshot.attached.clone();
        self.map_documents = snapshot.map_documents.clone();
        self.quests = snapshot.quests.clone();
        self.quest_meta = snapshot.quest_meta.clone();
        self.passthrough = snapshot.passthrough.clone();
        self.client_files = snapshot.client_files.clone();
        self.graphics = snapshot.graphics.clone();
        self.gfx_layers = snapshot.gfx_layers.clone();
        self.stale_gfx_layers = snapshot.stale_gfx_layers.clone();
        self.gfx_layer_notices.clear();
        self.lock = snapshot.lock.clone();
        self.formulas = snapshot.formulas.clone();
        self.client_tables = snapshot.client_tables.clone();
        self.client_tables_missing = snapshot.client_tables_missing;
        self.client_tables_generation = self.client_tables_generation.wrapping_add(1);
        self.gui = snapshot.gui.clone();
        self.gui_generation = self.gui_generation.wrapping_add(1);
        self.quest_catalog = snapshot.quest_catalog.clone();
        self.quest_catalog_override = snapshot.quest_catalog_override.clone();
        self.load_notes = snapshot.load_notes.clone();
        self.broken_files = snapshot.broken_files.clone();
        self.string_schema = snapshot.string_schema.clone();
        self.schema_files = snapshot.schema_files.clone();
        self.schema_backups = snapshot.schema_backups.clone();

        self.revision = self.revision.wrapping_add(1);
        self.walkability_revision = self.walkability_revision.wrapping_add(1);
        self.schema_revision = self.schema_revision.wrapping_add(1);
        self.dirty = Dirty::default();
        self.mark_all_dirty();

        let deleted = &mut self.dirty;
        for (table, key) in old_records {
            let still = self
                .tables
                .get(&table)
                .is_some_and(|records| records.contains_key(&key));
            if !still {
                deleted.deleted_records.insert((table, key));
            }
        }
        for key in old_maps {
            if !self.map_documents.contains_key(&key) {
                deleted.deleted_maps.insert(key);
            }
        }
        for (key, path) in old_quests {
            let same_path = self.quests.get(&key).is_some_and(|source| {
                format!("{QUESTS_DIR}/{key}.{}", source.dialect.extension()) == path
            });
            if !same_path {
                deleted.deleted_quests.insert(path);
            }
        }
        for key in old_quest_meta {
            if !self.quest_meta.contains_key(&key) {
                deleted
                    .deleted_quest_meta
                    .insert(format!("{QUESTS_DIR}/{key}.toml"));
            }
        }
        for table in old_schemas {
            if !self.schema_files.contains_key(&table) {
                deleted.deleted_schemas.insert(table);
            }
        }
        for path in old_passthrough {
            if !self.passthrough.contains_key(&path) {
                deleted.deleted_passthrough.insert(path);
            }
        }
        for path in old_client_files {
            if !self.client_files.contains_key(&path) {
                deleted.deleted_client_files.insert(path);
            }
        }
        for path in old_gui_files {
            if !self.gui.file_paths().contains(&path) {
                deleted.deleted_gui_files.insert(path);
            }
        }
        for file in old_gfx_files {
            if !self.graphics.files.contains_key(&file) {
                deleted.deleted_gfx_meta.insert(file);
            }
        }
    }

    /// Marks every item in the project dirty (useful after direct field edits).
    pub fn mark_all_dirty(&mut self) {
        self.touch();
        self.dirty.manifest = true;
        self.dirty.lock = true;
        self.dirty.formulas = true;
        self.dirty.client_tables = true;
        for table in self.schema_files.keys() {
            self.dirty.schemas.insert(table.clone());
        }
        for (table, records) in &self.tables {
            for key in records.keys() {
                self.dirty.records.insert((table.clone(), key.clone()));
            }
        }
        for key in self.map_documents.keys() {
            self.dirty.maps.insert(key.clone());
        }
        for key in self.quests.keys() {
            self.dirty.quests.insert(key.clone());
        }
        for key in self.quest_meta.keys() {
            self.dirty.quest_meta.insert(key.clone());
        }
        for path in self.passthrough.keys() {
            self.dirty.passthrough.insert(path.clone());
        }
        for path in self.client_files.keys() {
            self.dirty.client_files.insert(path.clone());
        }
        for file in self.graphics.files.keys() {
            self.dirty.gfx_meta.insert(file.clone());
        }
        for relative in self.gui.file_paths() {
            self.dirty.gui_files.insert(relative);
        }
    }

    /// Inserts or replaces a record and marks its file dirty.
    pub fn insert_record(&mut self, table: &str, key: Key, record: Record) {
        self.tables
            .entry(table.to_owned())
            .or_default()
            .insert(key.clone(), record);
        self.mark_record_dirty(table, &key);
    }

    /// Mutable access to a record; marks its file dirty.
    pub fn record_mut(&mut self, table: &str, key: &Key) -> Option<&mut Record> {
        let exists = self
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key));
        if !exists {
            return None;
        }
        self.mark_record_dirty(table, key);
        self.tables.get_mut(table)?.get_mut(key)
    }

    /// Removes a record and schedules its file for deletion.
    pub fn remove_record(&mut self, table: &str, key: &Key) -> Option<Record> {
        let removed = self
            .tables
            .get_mut(table)
            .and_then(|records| records.shift_remove(key));
        if removed.is_some() {
            let item = (table.to_owned(), key.clone());
            self.dirty.records.remove(&item);
            self.dirty.deleted_records.insert(item);
            self.touch();
            let attached_tables: Vec<String> = self
                .attached_schemas(table)
                .into_iter()
                .map(|schema| schema.table.clone())
                .collect();
            for attached_table in attached_tables {
                if let Some(table_map) = self.attached.get_mut(&attached_table) {
                    table_map.shift_remove(key);
                }
            }
        }
        removed
    }

    /// The attached records stored with one owner record, in schema order.
    pub fn attached_lists(&self, table: &str, key: &Key) -> Vec<(String, Vec<Record>)> {
        self.attached_schemas(table)
            .into_iter()
            .map(|schema| {
                let records = self
                    .attached
                    .get(&schema.table)
                    .and_then(|owners| owners.get(key))
                    .cloned()
                    .unwrap_or_default();
                (schema.table.clone(), records)
            })
            .collect()
    }

    /// Removes a record together with its attached tables and returns the
    /// record, its former table index and the attached lists for revert.
    pub fn remove_record_with_attached(
        &mut self,
        table: &str,
        key: &Key,
    ) -> Option<(Record, usize, AttachedRecordLists)> {
        let index = self.tables.get(table)?.get_index_of(key)?;
        let attached = self.attached_lists(table, key);
        let record = self.tables.get_mut(table)?.shift_remove(key)?;
        for (attached_table, _) in &attached {
            if let Some(table_map) = self.attached.get_mut(attached_table) {
                table_map.shift_remove(key);
            }
        }
        let item = (table.to_owned(), key.clone());
        self.dirty.records.remove(&item);
        self.dirty.deleted_records.insert(item);
        self.touch();
        Some((record, index, attached))
    }

    /// Inserts a record and its attached lists at `index` in the table (clamped
    /// to the end), replacing any existing key at that position.
    pub fn insert_record_at(
        &mut self,
        table: &str,
        key: Key,
        index: usize,
        record: Record,
        attached: Vec<(String, Vec<Record>)>,
    ) {
        let records = self.tables.entry(table.to_owned()).or_default();
        if records.contains_key(&key) {
            records.insert(key.clone(), record);
        } else {
            records.shift_insert(index.min(records.len()), key.clone(), record);
        }
        for (attached_table, list) in attached {
            if list.is_empty() {
                continue;
            }
            self.attached
                .entry(attached_table)
                .or_default()
                .insert(key.clone(), list);
        }
        self.mark_record_dirty(table, &key);
    }

    /// Appends an attached record to an owner and marks the owner's file dirty.
    pub fn push_attached(&mut self, attached_table: &str, owner_key: &Key, record: Record) {
        self.attached
            .entry(attached_table.to_owned())
            .or_default()
            .entry(owner_key.clone())
            .or_default()
            .push(record);
        if let Some(owner_table) = self
            .schemas
            .get(attached_table)
            .and_then(|schema| schema.attach_to.as_ref())
            .map(|attachment| attachment.table.clone())
        {
            self.mark_record_dirty(&owner_table, owner_key);
        }
    }

    /// Replaces the attached records of one owner and marks the owner's file dirty.
    pub fn set_attached(&mut self, attached_table: &str, owner_key: &Key, records: Vec<Record>) {
        self.attached
            .entry(attached_table.to_owned())
            .or_default()
            .insert(owner_key.clone(), records);
        if let Some(owner_table) = self
            .schemas
            .get(attached_table)
            .and_then(|schema| schema.attach_to.as_ref())
            .map(|attachment| attachment.table.clone())
        {
            self.mark_record_dirty(&owner_table, owner_key);
        }
    }

    /// Inserts or replaces a canonical map document.
    pub fn insert_map_document(&mut self, key: Key, document: MapDocument) {
        self.map_documents.insert(key.clone(), document);
        self.mark_map_dirty(&key);
        self.touch_walkability();
    }

    /// Inserts or replaces a map document at `index` in the map table
    /// (clamped to the end), keeping its former position on renames.
    pub fn insert_map_document_at(&mut self, key: Key, index: usize, document: MapDocument) {
        if self.map_documents.contains_key(&key) {
            self.map_documents.insert(key.clone(), document);
        } else {
            let index = index.min(self.map_documents.len());
            self.map_documents
                .shift_insert(index, key.clone(), document);
        }
        self.mark_map_dirty(&key);
        self.touch_walkability();
    }

    /// Returns the canonical schema-driven map document for `key`.
    pub fn map_document(&self, key: &Key) -> Option<&MapDocument> {
        self.map_documents.get(key)
    }

    /// Returns the schema table for maps.
    pub fn map_schema(&self) -> Option<&Schema> {
        self.schemas.get("maps")
    }

    pub fn map_document_mut(&mut self, key: &Key) -> Option<&mut MapDocument> {
        if !self.map_documents.contains_key(key) {
            return None;
        }
        self.mark_map_dirty(key);
        self.map_documents.get_mut(key)
    }

    pub fn remove_map_document(&mut self, key: &Key) -> Option<MapDocument> {
        let removed = self.map_documents.shift_remove(key);
        if removed.is_some() {
            self.dirty.maps.remove(key);
            self.dirty.deleted_maps.insert(key.clone());
            self.touch();
            self.touch_walkability();
        }
        removed
    }

    pub fn insert_quest(&mut self, key: Key, source: QuestSource) {
        let new_dialect = source.dialect;
        let previous = self.quests.insert(key.clone(), source);
        self.mark_quest_dirty(&key);
        if let Some(old) = previous
            && old.dialect != new_dialect
        {
            // A dialect change writes the new extension and deletes the old file.
            let old_path = format!("{QUESTS_DIR}/{key}.{}", old.dialect.extension());
            self.dirty.deleted_quests.insert(old_path);
        }
    }

    /// Inserts or replaces a quest source at `index` (clamped), preserving
    /// the table order through renames.
    pub fn insert_quest_at(&mut self, key: Key, index: usize, source: QuestSource) {
        if self.quests.contains_key(&key) {
            self.insert_quest(key, source);
            return;
        }
        let index = index.min(self.quests.len());
        self.quests.shift_insert(index, key.clone(), source);
        self.mark_quest_dirty(&key);
    }

    pub fn remove_quest(&mut self, key: &Key) -> Option<QuestSource> {
        let removed = self.quests.shift_remove(key);
        if let Some(source) = &removed {
            self.dirty.quests.remove(key);
            let path = format!("{QUESTS_DIR}/{key}.{}", source.dialect.extension());
            self.dirty.deleted_quests.insert(path);
            self.touch();
        }
        removed
    }

    pub fn insert_passthrough(&mut self, relative: String, bytes: Vec<u8>) {
        self.passthrough.insert(relative.clone(), bytes);
        self.mark_passthrough_dirty(&relative);
    }

    pub fn remove_passthrough(&mut self, relative: &str) -> Option<Vec<u8>> {
        let removed = self.passthrough.shift_remove(relative);
        if removed.is_some() {
            self.dirty.passthrough.remove(relative);
            self.dirty.deleted_passthrough.insert(relative.to_owned());
            self.touch();
        }
        removed
    }

    /// Inserts or replaces a canonical file under `client/` and marks it dirty.
    pub fn insert_client_file(&mut self, relative: String, bytes: Vec<u8>) {
        self.client_files.insert(relative.clone(), bytes);
        self.mark_client_file_dirty(&relative);
    }

    /// Removes a canonical file under `client/` and schedules it for deletion.
    pub fn remove_client_file(&mut self, relative: &str) -> Option<Vec<u8>> {
        let removed = self.client_files.shift_remove(relative);
        if removed.is_some() {
            self.dirty.client_files.remove(relative);
            self.dirty.deleted_client_files.insert(relative.to_owned());
            self.touch();
        }
        removed
    }

    /// Project-relative paths that [`Self::save`] would write or delete right
    /// now. Mirrors the dirty-set traversal in `save` without serialising.
    pub fn pending_save_paths(&self) -> Vec<String> {
        let mut paths: BTreeSet<String> = BTreeSet::new();
        for table in &self.dirty.schemas {
            if self.schema_files.contains_key(table) {
                paths.insert(format!("{SCHEMA_DIR}/{table}.toml"));
            }
        }
        for table in &self.dirty.deleted_schemas {
            paths.insert(format!("{SCHEMA_DIR}/{table}.toml"));
        }
        for relative in &self.dirty.backups {
            paths.insert(format!("{BACKUP_DIR}/{relative}"));
        }
        if self.dirty.manifest {
            paths.insert(MANIFEST_FILE.to_owned());
        }
        if self.dirty.lock {
            paths.insert(LOCK_FILE.to_owned());
        }
        if self.dirty.formulas {
            paths.insert(FORMULAS_FILE.to_owned());
        }
        if self.dirty.client_tables || (self.client_tables_missing && !self.dirty.is_empty()) {
            paths.insert(CLIENT_TABLES_FILE.to_owned());
        }
        for relative in &self.dirty.gui_files {
            paths.insert(format!("{GUI_DIR}/{relative}"));
        }
        for relative in &self.dirty.deleted_gui_files {
            paths.insert(format!("{GUI_DIR}/{relative}"));
        }
        for (table, key) in &self.dirty.records {
            if self
                .dirty
                .deleted_records
                .contains(&(table.clone(), key.clone()))
            {
                continue;
            }
            if self
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(key))
            {
                paths.insert(format!("{table}/{key}.toml"));
            }
        }
        for (table, key) in &self.dirty.deleted_records {
            paths.insert(format!("{table}/{key}.toml"));
        }
        for key in &self.dirty.maps {
            if self.map_documents.contains_key(key) {
                paths.insert(format!("{MAPS_DIR}/{key}.toml"));
            }
        }
        for key in &self.dirty.deleted_maps {
            paths.insert(format!("{MAPS_DIR}/{key}.toml"));
        }
        for key in &self.dirty.quests {
            if let Some(source) = self.quests.get(key) {
                paths.insert(format!("{QUESTS_DIR}/{key}.{}", source.dialect.extension()));
            }
        }
        for key in &self.dirty.quest_meta {
            if !self.quest_meta.contains_key(key) || self.quests.contains_key(key) {
                paths.insert(format!("{QUESTS_DIR}/{key}.toml"));
            }
        }
        for relative in &self.dirty.deleted_quests {
            paths.insert(relative.clone());
        }
        for relative in &self.dirty.deleted_quest_meta {
            paths.insert(relative.clone());
        }
        for relative in &self.dirty.passthrough {
            if self.passthrough.contains_key(relative) {
                paths.insert(format!("{PASSTHROUGH_DIR}/{relative}"));
            }
        }
        for relative in &self.dirty.deleted_passthrough {
            paths.insert(format!("{PASSTHROUGH_DIR}/{relative}"));
        }
        for relative in &self.dirty.client_files {
            if self.client_files.contains_key(relative) {
                paths.insert(format!("{CLIENT_DIR}/{relative}"));
            }
        }
        for relative in &self.dirty.deleted_client_files {
            paths.insert(format!("{CLIENT_DIR}/{relative}"));
        }
        for file in &self.dirty.gfx_meta {
            if self.graphics.files.contains_key(file) {
                paths.insert(format!("{GFX_DIR}/{file}/_meta.toml"));
            }
        }
        for file in &self.dirty.deleted_gfx_meta {
            paths.insert(format!("{GFX_DIR}/{file}/_meta.toml"));
        }
        for (file, id) in &self.dirty.gfx_pngs {
            if self
                .graphics
                .files
                .get(file)
                .is_some_and(|gfx| gfx.bitmaps.contains_key(id))
            {
                paths.insert(format!("{GFX_DIR}/{file}/{id}.png"));
            }
        }
        for (file, id) in &self.dirty.deleted_gfx_pngs {
            paths.insert(format!("{GFX_DIR}/{file}/{id}.png"));
        }
        for path in &self.dirty.gfx_layer_files {
            paths.insert(path.clone());
        }
        for path in &self.dirty.deleted_gfx_layer_files {
            paths.insert(path.clone());
        }
        paths.retain(|path| !self.broken_files.contains_key(path));
        paths.into_iter().collect()
    }

    /// Records the disk-version hash the user accepted with Keep Mine for a
    /// path, so the next save only asks again if the file changes after that.
    pub fn accept_disk_version(&mut self, relative: &str, hash: Option<String>) {
        self.seen_content.set(relative, hash.clone());
        match hash {
            Some(hash) => {
                self.disk_baseline.insert(relative.to_owned(), hash);
            }
            None => {
                self.disk_baseline.remove(relative);
            }
        }
    }

    /// Dirty paths whose on-disk content no longer matches the version this
    /// project loaded or last saved. A save would overwrite those newer disk
    /// versions, so the app asks the user first.
    pub fn save_conflicts(&self, fs: &dyn Fs, root: &str) -> Vec<String> {
        let mut conflicts = Vec::new();
        for relative in self.pending_save_paths() {
            let full = join(root, &relative);
            let unchanged = match self.disk_baseline.get(&relative) {
                Some(hash) => fs
                    .read(&full)
                    .is_ok_and(|bytes| hash_bytes(&bytes) == *hash),
                None => matches!(fs.exists(&full), Ok(false)),
            };
            if !unchanged {
                conflicts.push(relative);
            }
        }
        conflicts
    }

    /// Canonical content hash for one project-relative file, without
    /// serialising the rest of the project (used by incremental reload).
    fn canonical_file_hash(&self, relative: &str) -> Option<String> {
        let hash_text = |text: &str| Some(hash_bytes(text.as_bytes()));
        if crate::gfx_layers::parse_layer_path(relative).is_some() {
            return self
                .gfx_layer_file_bytes(relative)
                .map(|bytes| hash_bytes(&bytes));
        }
        match relative {
            MANIFEST_FILE => return hash_text(&self.manifest.to_toml()),
            LOCK_FILE => return hash_text(&self.lock.to_toml()),
            FORMULAS_FILE => return hash_text(&self.formulas.to_toml()),
            CLIENT_TABLES_FILE => return hash_text(&self.client_tables.to_toml()),
            _ if relative.starts_with(&format!("{GUI_DIR}/")) => {
                let rest = relative.strip_prefix(&format!("{GUI_DIR}/"))?;
                return self
                    .gui
                    .file_toml(rest)
                    .map(|text| hash_bytes(text.as_bytes()));
            }
            "schema/quests.toml" => {
                return self.quest_catalog_override.as_deref().and_then(hash_text);
            }
            _ => {}
        }
        if let Some(rest) = relative.strip_prefix(&format!("{SCHEMA_DIR}/"))
            && !rest.contains('/')
            && let Some(table) = rest.strip_suffix(".toml")
        {
            return self.schema_files.get(table).map(|bytes| hash_bytes(bytes));
        }
        if let Some(rest) = relative.strip_prefix(&format!("{CLIENT_DIR}/")) {
            return self.client_files.get(rest).map(|bytes| hash_bytes(bytes));
        }
        if let Some(rest) = relative.strip_prefix(&format!("{PASSTHROUGH_DIR}/")) {
            return self.passthrough.get(rest).map(|bytes| hash_bytes(bytes));
        }
        if let Some(rest) = relative.strip_prefix(&format!("{MAPS_DIR}/"))
            && !rest.contains('/')
            && let Some(stem) = rest.strip_suffix(".toml")
            && let Ok(key) = Key::new(stem)
            && let Some(schema) = self.schema("maps")
            && let Some(document) = self.map_documents.get(&key)
        {
            return hash_text(&document.to_toml(schema));
        }
        if let Some(rest) = relative.strip_prefix(&format!("{QUESTS_DIR}/"))
            && !rest.contains('/')
        {
            if let Some(stem) = rest.strip_suffix(".toml")
                && let Ok(key) = Key::new(stem)
                && let (Some(meta), Some(source)) =
                    (self.quest_meta.get(&key), self.quests.get(&key))
            {
                return hash_text(&meta.to_toml(&key, source.dialect));
            }
            if let Some((stem, extension)) = rest.split_once('.')
                && let (Ok(key), Some(dialect)) =
                    (Key::new(stem), QuestDialect::from_extension(extension))
                && let Some(source) = self.quests.get(&key)
                && source.dialect == dialect
            {
                return crate::text::encode_cp1252(&source.text)
                    .ok()
                    .map(|bytes| hash_bytes(&bytes));
            }
            return None;
        }
        if let Some((table, rest)) = relative.split_once('/')
            && !rest.contains('/')
            && let Some(stem) = rest.strip_suffix(".toml")
            && let Ok(key) = Key::new(stem)
            && let Some(schema) = self.schemas.get(table)
            && let Some(record) = self.tables.get(table).and_then(|records| records.get(&key))
        {
            let bytes = if schema.attach_to.is_none() {
                let attached_schemas = self.attached_schemas(table);
                let attached_lists: Vec<(&Schema, &[Record])> = attached_schemas
                    .iter()
                    .map(|attached_schema| {
                        let records = self
                            .attached
                            .get(&attached_schema.table)
                            .and_then(|owners| owners.get(&key))
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        (*attached_schema, records)
                    })
                    .collect();
                record_to_toml(schema, record, &attached_lists).into_bytes()
            } else {
                record_to_toml(schema, record, &[]).into_bytes()
            };
            return Some(hash_bytes(&bytes));
        }
        None
    }

    /// Updates canonical hashes and disk baselines only for the paths touched
    /// by a reload, never serialising the whole project on the UI thread.
    fn refresh_clean_after_reload(
        &mut self,
        fs: &dyn Fs,
        root: &str,
        report: &crate::project::ReloadReport,
    ) {
        for relative in &report.reloaded_paths {
            if relative.starts_with("gfx/")
                && crate::gfx_layers::parse_layer_path(relative).is_none()
            {
                continue;
            }
            let full = join(root, relative);
            match fs.read(&full) {
                Ok(bytes) => {
                    self.disk_baseline
                        .insert(relative.clone(), hash_bytes(&bytes));
                }
                Err(_) => {
                    self.disk_baseline.remove(relative);
                }
            }
        }
        let mut touched: BTreeSet<String> = report.reloaded_paths.iter().cloned().collect();
        for change in &report.changes {
            match change {
                crate::project::ReloadChange::Record { table, key, .. } => {
                    touched.insert(format!("{table}/{key}.toml"));
                }
                crate::project::ReloadChange::Map { key, .. } => {
                    touched.insert(format!("{MAPS_DIR}/{key}.toml"));
                }
                crate::project::ReloadChange::ClientFile { relative, .. } => {
                    touched.insert(format!("{CLIENT_DIR}/{relative}"));
                }
                crate::project::ReloadChange::Passthrough { relative, .. } => {
                    touched.insert(format!("{PASSTHROUGH_DIR}/{relative}"));
                }
                crate::project::ReloadChange::QuestMeta { key, .. } => {
                    touched.insert(format!("{QUESTS_DIR}/{key}.toml"));
                }
                crate::project::ReloadChange::Manifest => {
                    touched.insert(MANIFEST_FILE.to_owned());
                }
                crate::project::ReloadChange::Lock => {
                    touched.insert(LOCK_FILE.to_owned());
                }
                crate::project::ReloadChange::Formulas => {
                    touched.insert(FORMULAS_FILE.to_owned());
                }
                crate::project::ReloadChange::ClientTables => {
                    touched.insert(CLIENT_TABLES_FILE.to_owned());
                }
                crate::project::ReloadChange::GuiFile { relative, .. } => {
                    touched.insert(format!("{GUI_DIR}/{relative}"));
                }
                crate::project::ReloadChange::Schema { table } => {
                    touched.insert(format!("{SCHEMA_DIR}/{table}.toml"));
                }
                crate::project::ReloadChange::Quest { key, .. } => {
                    let prefix = format!("{QUESTS_DIR}/{key}.");
                    for path in &report.reloaded_paths {
                        if path.starts_with(&prefix) {
                            touched.insert(path.clone());
                        }
                    }
                }
                crate::project::ReloadChange::GfxBitmap { .. }
                | crate::project::ReloadChange::GfxMeta { .. }
                | crate::project::ReloadChange::GfxLayers { .. } => {}
            }
        }
        for relative in touched {
            if (relative.starts_with("gfx/")
                && crate::gfx_layers::parse_layer_path(&relative).is_none())
                || self.has_unsaved_path(&relative)
            {
                continue;
            }
            match self.canonical_file_hash(&relative) {
                Some(hash) => {
                    self.clean_content.insert(relative, hash);
                }
                None => {
                    self.clean_content.remove(&relative);
                }
            }
        }
    }

    /// Loads a project from `root` through `fs`.
    ///
    /// Broken record, map, quest, client, graphics metadata, id-lock and
    /// formula files are collected in [`Project::broken_files`] instead of
    /// stopping the load; only a broken `eostudio.toml` or schema is fatal.
    pub fn load(fs: &dyn Fs, root: &str) -> Result<Self, ProjectError> {
        let mut temp_removed = 0usize;
        let mut broken_files: BTreeMap<String, BrokenFile> = BTreeMap::new();
        // Only clean stale temporary files while listing folders the load
        // already visits; never walk the tree a second time and never touch a
        // recent temp file another window may still be writing.
        if let Ok(entries) = fs.list_dir(root) {
            for entry in entries {
                if !entry.is_dir
                    && is_temp_file_name(&entry.name)
                    && fs
                        .remove_temp_if_stale(&join(root, &entry.name), STALE_TEMP_AGE)
                        .unwrap_or(false)
                {
                    temp_removed += 1;
                }
            }
        }
        let manifest_path = join(root, MANIFEST_FILE);
        if link_is_outside(fs, root, &manifest_path) {
            return Err(ProjectError::Fs(outside_link_error(&manifest_path)));
        }
        let manifest_bytes = fs.read(&manifest_path)?;
        let mut disk_baseline = BTreeMap::new();
        disk_baseline.insert(MANIFEST_FILE.to_owned(), hash_bytes(&manifest_bytes));
        let manifest_text = utf8(&manifest_path, &manifest_bytes)?;
        let manifest = Manifest::from_toml(&manifest_text)?;

        let schema_dir = join(root, SCHEMA_DIR);
        let mut schema_entries: Vec<(String, String)> = Vec::new();
        let mut quest_catalog_path: Option<String> = None;
        let mut strings_schema_path: Option<String> = None;
        let schema_dir_outside = link_is_outside(fs, root, &schema_dir);
        if schema_dir_outside {
            broken_files.insert(SCHEMA_DIR.to_owned(), outside_link_broken(SCHEMA_DIR));
        } else if fs.exists(&schema_dir)? {
            for entry in fs.list_dir(&schema_dir)? {
                let path = join(&schema_dir, &entry.name);
                if entry.is_link && link_is_outside(fs, root, &path) {
                    let relative = format!("{SCHEMA_DIR}/{}", entry.name);
                    broken_files.insert(relative.clone(), outside_link_broken(&relative));
                    continue;
                }
                if !entry.is_dir && is_temp_file_name(&entry.name) {
                    if fs
                        .remove_temp_if_stale(&path, STALE_TEMP_AGE)
                        .unwrap_or(false)
                    {
                        temp_removed += 1;
                    }
                    continue;
                }
                if entry.is_dir || !entry.name.ends_with(".toml") {
                    continue;
                }
                let table = entry.name.trim_end_matches(".toml").to_owned();
                if table == "quests" {
                    // schema/quests.toml is the D37 override for the quest signature
                    // catalogue, not a record schema.
                    quest_catalog_path = Some(path);
                    continue;
                }
                if table == STRINGS_SCHEMA_TABLE {
                    // schema/strings.toml defines client string tables, not records.
                    strings_schema_path = Some(path);
                    continue;
                }
                schema_entries.push((table, path));
            }
        }
        schema_entries.sort_by(|left, right| {
            let rank = |name: &str| {
                presets::TABLE_NAMES
                    .iter()
                    .position(|candidate| *candidate == name)
                    .unwrap_or(usize::MAX)
            };
            rank(&left.0)
                .cmp(&rank(&right.0))
                .then_with(|| left.0.cmp(&right.0))
        });
        let known_tables: Vec<String> = schema_entries
            .iter()
            .map(|(table, _)| table.clone())
            .chain(std::iter::once("maps".to_owned()))
            .chain(std::iter::once("quests".to_owned()))
            .collect();
        let known_refs: Vec<&str> = known_tables.iter().map(String::as_str).collect();

        let mut schemas = IndexMap::new();
        let mut schema_files = IndexMap::new();
        let entry_order: Vec<String> = schema_entries
            .iter()
            .map(|(table, _)| table.clone())
            .collect();
        let mut pending: Vec<(String, String, String)> = Vec::new();
        let mut sources = IndexMap::new();
        for (table, path) in schema_entries {
            let bytes = read_project_file(fs, root, &path)?;
            disk_baseline.insert(format!("{SCHEMA_DIR}/{table}.toml"), hash_bytes(&bytes));
            let source = utf8(&path, &bytes)?;
            sources.insert(table.clone(), source.clone());
            pending.push((table, path, source));
        }
        let mut parsed: IndexMap<String, Schema> = IndexMap::new();
        loop {
            if pending.is_empty() {
                break;
            }
            let before = pending.len();
            let mut next = Vec::new();
            for (table, path, source) in pending {
                let owner_table = toml::from_str::<toml::Value>(&source)
                    .ok()
                    .and_then(|value| {
                        value
                            .get("attach_to")
                            .and_then(toml::Value::as_str)
                            .map(str::to_owned)
                    });
                let ready = owner_table
                    .as_ref()
                    .is_none_or(|owner| parsed.contains_key(owner));
                if !ready {
                    next.push((table, path, source));
                    continue;
                }
                let parsed_result = match owner_table.as_deref().and_then(|owner| parsed.get(owner))
                {
                    Some(owner) => Schema::parse_with_owner(&path, &source, &known_refs, owner),
                    None => Schema::parse(&path, &source, &known_refs),
                };
                let parsed_schema = match parsed_result {
                    Ok(schema) => schema,
                    Err(errors) => {
                        return Err(ProjectError::Schema {
                            path: path.clone(),
                            message: errors.to_string(),
                        });
                    }
                };
                parsed.insert(table, parsed_schema);
            }
            if next.len() == before {
                // An unknown or cyclic owner: parse the first remaining schema
                // without owner so the error names the real problem.
                let (table, path, source) = &next[0];
                let parsed_schema = Schema::parse(path, source, &known_refs).map_err(|errors| {
                    ProjectError::Schema {
                        path: path.clone(),
                        message: errors.to_string(),
                    }
                })?;
                parsed.insert(table.clone(), parsed_schema);
                next.remove(0);
            }
            pending = next;
        }
        for table in &entry_order {
            let schema = parsed.shift_remove(table).expect("every schema parsed");
            let schema_table = schema.table.clone();
            schema_files.insert(
                schema_table,
                sources.get(table).cloned().unwrap_or_default().into_bytes(),
            );
            schemas.insert(table.clone(), schema);
        }
        // Release 0.1.0 projects have no schema/arenas.toml. Add the built-in
        // table in memory without marking it dirty, so opening the project
        // changes no file; the schema is written with the first arena.
        let uses_arena_file = schemas.iter().any(|(table, schema)| {
            table != "arenas"
                && schema.layouts.values().any(|layout| {
                    layout.file.as_deref().is_some_and(|file| {
                        file.replace('\\', "/")
                            .eq_ignore_ascii_case("pub/dta001.eaf")
                    })
                })
        });
        if !schemas.contains_key("arenas")
            && !uses_arena_file
            && let Some(source) = presets::preset_sources(&manifest.preset)
                .into_iter()
                .find(|(table, _)| *table == "arenas")
                .map(|(_, source)| source)
            && let Some(schema) = presets::load_table(&manifest.preset, "arenas")
        {
            schemas.insert("arenas".to_owned(), schema);
            schema_files.insert("arenas".to_owned(), source.as_bytes().to_vec());
        }
        {
            let file_names: Vec<String> = schemas
                .keys()
                .map(|table| format!("{SCHEMA_DIR}/{table}.toml"))
                .collect();
            let entries: Vec<(&str, &Schema, &str, &str)> = schemas
                .iter()
                .zip(file_names.iter())
                .map(|((table, schema), file)| {
                    (
                        table.as_str(),
                        schema,
                        sources.get(table).map(String::as_str).unwrap_or(""),
                        file.as_str(),
                    )
                })
                .collect();
            let errors = crate::schema::validate_schema_files(&entries);
            if !errors.is_empty() {
                let path = errors[0].file.clone();
                let message = crate::schema::SchemaErrors(errors).to_string();
                return Err(ProjectError::Schema { path, message });
            }
        }
        let mut string_schema = ClientStringSchema::default();
        if let Some(path) = strings_schema_path {
            let bytes = read_project_file(fs, root, &path)?;
            disk_baseline.insert(
                format!("{SCHEMA_DIR}/{STRINGS_SCHEMA_TABLE}.toml"),
                hash_bytes(&bytes),
            );
            let source = utf8(&path, &bytes)?;
            let parsed = Schema::parse(&path, &source, &known_refs).map_err(|errors| {
                ProjectError::Schema {
                    path: path.clone(),
                    message: errors.to_string(),
                }
            })?;
            string_schema = parsed.strings.unwrap_or_default();
            schema_files.insert(STRINGS_SCHEMA_TABLE.to_owned(), bytes);
        }

        let lock_path = join(root, LOCK_FILE);
        let mut lock_repair_notes = Vec::new();
        let mut lock_repaired = false;
        let lock_outside = link_is_outside(fs, root, &lock_path);
        if lock_outside {
            broken_files.insert(LOCK_FILE.to_owned(), outside_link_broken(LOCK_FILE));
        }
        let lock = if !lock_outside && fs.exists(&lock_path)? {
            match fs.read(&lock_path) {
                Ok(bytes) => {
                    disk_baseline.insert(LOCK_FILE.to_owned(), hash_bytes(&bytes));
                    match String::from_utf8(bytes) {
                        Ok(text) if idlock::has_conflict_markers(&text) => {
                            match idlock::repair_conflicted_lock(&text) {
                                Ok(repair) => {
                                    lock_repaired = true;
                                    lock_repair_notes
                                        .push("Repaired conflicted ids.lock.toml".to_owned());
                                    for note in repair.notes {
                                        lock_repair_notes.push(note.to_string());
                                    }
                                    repair.lock
                                }
                                Err(error) => {
                                    broken_files.insert(
                                        LOCK_FILE.to_owned(),
                                        broken_from_message(
                                            LOCK_FILE,
                                            text.as_str(),
                                            &error.to_string(),
                                        ),
                                    );
                                    IdLock::new()
                                }
                            }
                        }
                        Ok(text) => match IdLock::from_toml(&text) {
                            Ok(lock) => lock,
                            Err(error) => {
                                broken_files.insert(
                                    LOCK_FILE.to_owned(),
                                    broken_from_message(LOCK_FILE, &text, &error.to_string()),
                                );
                                IdLock::new()
                            }
                        },
                        Err(error) => {
                            broken_files.insert(
                                LOCK_FILE.to_owned(),
                                BrokenFile {
                                    path: LOCK_FILE.to_owned(),
                                    message: error.to_string(),
                                    line: None,
                                    merge_conflict: false,
                                },
                            );
                            IdLock::new()
                        }
                    }
                }
                Err(error) => {
                    broken_files.insert(
                        LOCK_FILE.to_owned(),
                        BrokenFile {
                            path: LOCK_FILE.to_owned(),
                            message: error.to_string(),
                            line: None,
                            merge_conflict: false,
                        },
                    );
                    IdLock::new()
                }
            }
        } else {
            IdLock::new()
        };

        let mut tables = IndexMap::new();
        let mut attached = IndexMap::new();
        for schema in schemas.values() {
            if schema.table == "maps" {
                continue;
            }
            if schema.attach_to.is_some() {
                attached.insert(schema.table.clone(), IndexMap::<Key, Vec<Record>>::new());
            } else {
                tables.insert(schema.table.clone(), IndexMap::new());
            }
        }

        let mut jobs = Vec::new();
        // Records of normal tables.
        for schema in schemas.values() {
            if schema.attach_to.is_some() || schema.table == "maps" {
                continue;
            }
            let dir = join(root, &schema.table);
            if link_is_outside(fs, root, &dir) {
                broken_files.insert(schema.table.clone(), outside_link_broken(&schema.table));
                continue;
            }
            if !fs.exists(&dir)? {
                continue;
            }
            for entry in fs.list_dir(&dir)? {
                let path = join(&dir, &entry.name);
                if entry.is_link && link_is_outside(fs, root, &path) {
                    let relative = format!("{}/{}", schema.table, entry.name);
                    broken_files.insert(relative.clone(), outside_link_broken(&relative));
                    continue;
                }
                if !entry.is_dir && is_temp_file_name(&entry.name) {
                    if fs
                        .remove_temp_if_stale(&path, STALE_TEMP_AGE)
                        .unwrap_or(false)
                    {
                        temp_removed += 1;
                    }
                    continue;
                }
                if entry.is_dir || !entry.name.ends_with(".toml") {
                    continue;
                }
                let stem = entry.name.trim_end_matches(".toml");
                let Ok(key) = Key::new(stem) else {
                    let relative = format!("{}/{}.toml", schema.table, stem);
                    broken_files.insert(
                        relative.clone(),
                        BrokenFile {
                            path: relative,
                            message: "the file name is not a valid record name".to_owned(),
                            line: None,
                            merge_conflict: false,
                        },
                    );
                    continue;
                };
                jobs.push(Job {
                    kind: JobKind::Record {
                        table: schema.table.clone(),
                        key,
                    },
                    path,
                });
            }
        }
        // Standalone/orphan records of attached tables (normally absent).
        for schema in schemas.values() {
            if schema.attach_to.is_none() {
                continue;
            }
            let dir = join(root, &schema.table);
            if link_is_outside(fs, root, &dir) {
                broken_files.insert(schema.table.clone(), outside_link_broken(&schema.table));
                continue;
            }
            if !fs.exists(&dir)? {
                continue;
            }
            for entry in fs.list_dir(&dir)? {
                let path = join(&dir, &entry.name);
                if entry.is_link && link_is_outside(fs, root, &path) {
                    let relative = format!("{}/{}", schema.table, entry.name);
                    broken_files.insert(relative.clone(), outside_link_broken(&relative));
                    continue;
                }
                if !entry.is_dir && is_temp_file_name(&entry.name) {
                    if fs
                        .remove_temp_if_stale(&path, STALE_TEMP_AGE)
                        .unwrap_or(false)
                    {
                        temp_removed += 1;
                    }
                    continue;
                }
                if entry.is_dir || !entry.name.ends_with(".toml") {
                    continue;
                }
                let stem = entry.name.trim_end_matches(".toml");
                let Ok(key) = Key::new(stem) else {
                    let relative = format!("{}/{}.toml", schema.table, stem);
                    broken_files.insert(
                        relative.clone(),
                        BrokenFile {
                            path: relative,
                            message: "the file name is not a valid record name".to_owned(),
                            line: None,
                            merge_conflict: false,
                        },
                    );
                    continue;
                };
                jobs.push(Job {
                    kind: JobKind::OrphanRecord {
                        table: schema.table.clone(),
                        key,
                    },
                    path,
                });
            }
        }
        // Maps.
        let maps_dir = join(root, MAPS_DIR);
        if link_is_outside(fs, root, &maps_dir) {
            broken_files.insert(MAPS_DIR.to_owned(), outside_link_broken(MAPS_DIR));
        } else if fs.exists(&maps_dir)? {
            for entry in fs.list_dir(&maps_dir)? {
                let path = join(&maps_dir, &entry.name);
                if entry.is_link && link_is_outside(fs, root, &path) {
                    let relative = format!("{MAPS_DIR}/{}", entry.name);
                    broken_files.insert(relative.clone(), outside_link_broken(&relative));
                    continue;
                }
                if !entry.is_dir && is_temp_file_name(&entry.name) {
                    if fs
                        .remove_temp_if_stale(&path, STALE_TEMP_AGE)
                        .unwrap_or(false)
                    {
                        temp_removed += 1;
                    }
                    continue;
                }
                if entry.is_dir || !entry.name.ends_with(".toml") {
                    continue;
                }
                let stem = entry.name.trim_end_matches(".toml");
                let Ok(key) = Key::new(stem) else {
                    let relative = format!("{MAPS_DIR}/{stem}.toml");
                    broken_files.insert(
                        relative.clone(),
                        BrokenFile {
                            path: relative,
                            message: "the file name is not a valid map name".to_owned(),
                            line: None,
                            merge_conflict: false,
                        },
                    );
                    continue;
                };
                jobs.push(Job {
                    kind: JobKind::Map { key },
                    path,
                });
            }
        }
        // Quests.
        let quests_dir = join(root, QUESTS_DIR);
        if link_is_outside(fs, root, &quests_dir) {
            broken_files.insert(QUESTS_DIR.to_owned(), outside_link_broken(QUESTS_DIR));
        } else if fs.exists(&quests_dir)? {
            for entry in fs.list_dir(&quests_dir)? {
                let path = join(&quests_dir, &entry.name);
                if entry.is_link && link_is_outside(fs, root, &path) {
                    let relative = format!("{QUESTS_DIR}/{}", entry.name);
                    broken_files.insert(relative.clone(), outside_link_broken(&relative));
                    continue;
                }
                if !entry.is_dir && is_temp_file_name(&entry.name) {
                    if fs
                        .remove_temp_if_stale(&path, STALE_TEMP_AGE)
                        .unwrap_or(false)
                    {
                        temp_removed += 1;
                    }
                    continue;
                }
                if entry.is_dir {
                    continue;
                }
                let Some((stem, extension)) = entry.name.rsplit_once('.') else {
                    continue;
                };
                let Ok(key) = Key::new(stem) else {
                    let relative = format!("{QUESTS_DIR}/{}", entry.name);
                    broken_files.insert(
                        relative.clone(),
                        BrokenFile {
                            path: relative,
                            message: "the file name is not a valid quest name".to_owned(),
                            line: None,
                            merge_conflict: false,
                        },
                    );
                    continue;
                };
                if extension == "toml" {
                    jobs.push(Job {
                        kind: JobKind::QuestMeta { key },
                        path,
                    });
                    continue;
                }
                let Some(dialect) = QuestDialect::from_extension(extension) else {
                    continue;
                };
                jobs.push(Job {
                    kind: JobKind::Quest { key, dialect },
                    path,
                });
            }
        }
        // Passthrough tree.
        let passthrough_dir = join(root, PASSTHROUGH_DIR);
        let mut passthrough_jobs = Vec::new();
        if link_is_outside(fs, root, &passthrough_dir) {
            broken_files.insert(
                PASSTHROUGH_DIR.to_owned(),
                outside_link_broken(PASSTHROUGH_DIR),
            );
        } else {
            collect_passthrough(
                fs,
                root,
                &passthrough_dir,
                "",
                PASSTHROUGH_DIR,
                &mut passthrough_jobs,
                &mut broken_files,
                &mut temp_removed,
            )?;
        }
        for (relative, path) in passthrough_jobs {
            jobs.push(Job {
                kind: JobKind::Passthrough { relative },
                path,
            });
        }
        // Canonical client text/data tree (small files; no PNGs here).
        let client_dir = join(root, CLIENT_DIR);
        let mut client_jobs = Vec::new();
        if link_is_outside(fs, root, &client_dir) {
            broken_files.insert(CLIENT_DIR.to_owned(), outside_link_broken(CLIENT_DIR));
        } else {
            collect_passthrough(
                fs,
                root,
                &client_dir,
                "",
                CLIENT_DIR,
                &mut client_jobs,
                &mut broken_files,
                &mut temp_removed,
            )?;
        }
        for (relative, path) in client_jobs {
            jobs.push(Job {
                kind: JobKind::ClientFile { relative },
                path,
            });
        }
        jobs.sort_by(|left, right| left.path.cmp(&right.path));

        let results = run_jobs(fs, &schemas, &jobs);
        let mut map_documents = IndexMap::new();
        let mut quests = IndexMap::new();
        let mut quest_meta = IndexMap::new();
        let mut passthrough = IndexMap::new();
        let mut client_files = IndexMap::new();
        for (job, result) in jobs.iter().zip(results) {
            let relative = if root.is_empty() {
                job.path.clone()
            } else {
                job.path
                    .strip_prefix(&format!("{root}/"))
                    .unwrap_or(&job.path)
                    .to_owned()
            };
            let (parsed, disk_hash) = match result {
                Ok(parsed) => parsed,
                Err(message) => {
                    let text = fs
                        .read(&job.path)
                        .ok()
                        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
                    let broken =
                        broken_from_message(&relative, text.as_deref().unwrap_or(""), &message);
                    if let Ok(bytes) = fs.read(&job.path) {
                        disk_baseline.insert(relative.clone(), hash_bytes(&bytes));
                    }
                    broken_files.insert(relative, broken);
                    continue;
                }
            };
            disk_baseline.insert(relative, disk_hash);
            match parsed {
                ParsedJob::Record {
                    table,
                    key,
                    record,
                    attached_records,
                } => {
                    tables.entry(table).or_default().insert(key.clone(), record);
                    for (attached_table, records) in attached_records {
                        if records.is_empty() {
                            continue;
                        }
                        attached
                            .entry(attached_table)
                            .or_default()
                            .entry(key.clone())
                            .or_default()
                            .extend(records);
                    }
                }
                ParsedJob::OrphanRecord { table, key, record } => {
                    tables.entry(table).or_default().insert(key, record);
                }
                ParsedJob::Map { key, map } => {
                    map_documents.insert(key, *map);
                }
                ParsedJob::Quest { key, source } => {
                    quests.insert(key, source);
                }
                ParsedJob::QuestMeta { key, meta } => {
                    if !meta.is_empty() {
                        quest_meta.insert(key, meta);
                    }
                }
                ParsedJob::Passthrough { relative, bytes } => {
                    passthrough.insert(relative, bytes);
                }
                ParsedJob::ClientFile { relative, bytes } => {
                    client_files.insert(relative, bytes);
                }
            }
        }
        let (graphics, gfx_meta_files, gfx_broken, gfx_temp_removed) =
            graphics::load_graphics(fs, root)?;
        temp_removed += gfx_temp_removed;
        for (file, bytes) in &gfx_meta_files {
            disk_baseline.insert(format!("{GFX_DIR}/{file}/_meta.toml"), hash_bytes(bytes));
        }
        let loaded_layers = graphics::load_gfx_layers(fs, root, &graphics)?;
        for (path, bytes) in &loaded_layers.disk_bytes {
            disk_baseline.insert(path.clone(), hash_bytes(bytes));
        }
        for (relative, message) in gfx_broken
            .into_iter()
            .chain(loaded_layers.broken.iter().cloned())
        {
            broken_files.insert(
                relative.clone(),
                broken_from_message(&relative, "", &message),
            );
        }

        let mut dirty = Dirty::default();
        if lock_repaired {
            dirty.lock = true;
        }
        dirty
            .deleted_gfx_layer_files
            .extend(loaded_layers.stale_delete.iter().cloned());
        let formulas_path = join(root, FORMULAS_FILE);
        let formulas = if link_is_outside(fs, root, &formulas_path) {
            broken_files.insert(FORMULAS_FILE.to_owned(), outside_link_broken(FORMULAS_FILE));
            Formulas::defaults()
        } else {
            match fs.read(&formulas_path) {
                Ok(bytes) => {
                    disk_baseline.insert(FORMULAS_FILE.to_owned(), hash_bytes(&bytes));
                    match String::from_utf8(bytes) {
                        Ok(text) => match Formulas::from_toml(&text) {
                            Ok(formulas) => formulas,
                            Err(error) => {
                                broken_files.insert(
                                    FORMULAS_FILE.to_owned(),
                                    broken_from_message(FORMULAS_FILE, &text, &error.to_string()),
                                );
                                Formulas::defaults()
                            }
                        },
                        Err(error) => {
                            broken_files.insert(
                                FORMULAS_FILE.to_owned(),
                                BrokenFile {
                                    path: FORMULAS_FILE.to_owned(),
                                    message: error.to_string(),
                                    line: None,
                                    merge_conflict: false,
                                },
                            );
                            Formulas::defaults()
                        }
                    }
                }
                Err(error) => {
                    broken_files.insert(
                        FORMULAS_FILE.to_owned(),
                        BrokenFile {
                            path: FORMULAS_FILE.to_owned(),
                            message: error.to_string(),
                            line: None,
                            merge_conflict: false,
                        },
                    );
                    Formulas::defaults()
                }
            }
        };
        let client_tables_path = join(root, CLIENT_TABLES_FILE);
        let mut client_tables_missing = false;
        let client_tables = if link_is_outside(fs, root, &client_tables_path) {
            broken_files.insert(
                CLIENT_TABLES_FILE.to_owned(),
                outside_link_broken(CLIENT_TABLES_FILE),
            );
            ClientTables::for_preset(&manifest.preset)
                .unwrap_or_else(|_| ClientTables::defaults_03x())
        } else {
            match fs.read(&client_tables_path) {
                Ok(bytes) => {
                    disk_baseline.insert(CLIENT_TABLES_FILE.to_owned(), hash_bytes(&bytes));
                    match String::from_utf8(bytes) {
                        Ok(text) => match ClientTables::from_toml(&text) {
                            Ok(tables) => tables,
                            Err(error) => {
                                broken_files.insert(
                                    CLIENT_TABLES_FILE.to_owned(),
                                    broken_from_message(
                                        CLIENT_TABLES_FILE,
                                        &text,
                                        &error.to_string(),
                                    ),
                                );
                                ClientTables::for_preset(&manifest.preset)
                                    .unwrap_or_else(|_| ClientTables::defaults_03x())
                            }
                        },
                        Err(error) => {
                            broken_files.insert(
                                CLIENT_TABLES_FILE.to_owned(),
                                BrokenFile {
                                    path: CLIENT_TABLES_FILE.to_owned(),
                                    message: error.to_string(),
                                    line: None,
                                    merge_conflict: false,
                                },
                            );
                            ClientTables::for_preset(&manifest.preset)
                                .unwrap_or_else(|_| ClientTables::defaults_03x())
                        }
                    }
                }
                Err(crate::project::FsError::NotFound { .. }) => {
                    client_tables_missing = true;
                    ClientTables::for_preset(&manifest.preset)
                        .unwrap_or_else(|_| ClientTables::defaults_03x())
                }
                Err(error) => {
                    broken_files.insert(
                        CLIENT_TABLES_FILE.to_owned(),
                        BrokenFile {
                            path: CLIENT_TABLES_FILE.to_owned(),
                            message: error.to_string(),
                            line: None,
                            merge_conflict: false,
                        },
                    );
                    ClientTables::for_preset(&manifest.preset)
                        .unwrap_or_else(|_| ClientTables::defaults_03x())
                }
            }
        };
        let gui_load = GuiProject::load(fs, root);
        for (relative, bytes) in &gui_load.disk_files {
            disk_baseline.insert(format!("{GUI_DIR}/{relative}"), hash_bytes(bytes));
        }
        for (path, text, message) in &gui_load.broken {
            broken_files.insert(path.clone(), broken_from_message(path, text, message));
        }
        let loaded_gui = gui_load.project;
        let mut load_notes = Vec::new();
        if temp_removed > 0 {
            let plural = if temp_removed == 1 { "" } else { "s" };
            load_notes.push(format!(
                "Removed {temp_removed} temporary file{plural} left by an earlier session"
            ));
        }
        load_notes.extend(lock_repair_notes);
        for schema in schemas.values() {
            for warning in &schema.warnings {
                load_notes.push(warning.to_string());
            }
        }

        let (quest_catalog, quest_catalog_override) = match quest_catalog_path {
            Some(path) => {
                let bytes = read_project_file(fs, root, &path)?;
                disk_baseline.insert(format!("{SCHEMA_DIR}/quests.toml"), hash_bytes(&bytes));
                let text = utf8(&path, &bytes)?;
                let catalog = Catalog::with_override(Some(&text)).map_err(|error| {
                    ProjectError::QuestCatalog {
                        path: path.clone(),
                        message: error.to_string(),
                    }
                })?;
                (catalog, Some(text))
            }
            None => (Catalog::default_catalog(), None),
        };
        let seen_content = SeenContentTracker::from_baseline(&disk_baseline);
        let mut project = Self {
            manifest,
            schemas,
            tables,
            attached,
            map_documents,
            quests,
            quest_meta,
            passthrough,
            client_files,
            graphics,
            gfx_layers: loaded_layers.frames.clone(),
            stale_gfx_layers: loaded_layers.stale.clone(),
            gfx_layer_notices: Vec::new(),
            lock,
            formulas,
            client_tables,
            client_tables_missing,
            client_tables_generation: 0,
            gui: loaded_gui,
            gui_generation: 0,
            quest_catalog,
            quest_catalog_override,
            load_notes,
            broken_files,
            string_schema,
            schema_files,
            schema_backups: IndexMap::new(),
            revision: 0,
            walkability_revision: 0,
            schema_revision: 0,
            seen_content,
            seen_writer: SeenWriter(true),
            clean_content: BTreeMap::new(),
            disk_baseline,
            save_generation: 0,
            dirty,
            instance_id: NEXT_PROJECT_INSTANCE.fetch_add(1, Ordering::Relaxed),
        };
        project.clean_content = project.canonical_snapshot();
        for (file, bytes) in gfx_meta_files {
            project
                .clean_content
                .insert(format!("{GFX_DIR}/{file}/_meta.toml"), hash_bytes(&bytes));
        }
        for (path, bytes) in &loaded_layers.canonical_bytes {
            project
                .clean_content
                .insert(path.clone(), hash_bytes(bytes));
        }
        // A repaired conflicted lock differs from the file still on disk until saved.
        if project.dirty.lock {
            project.clean_content.remove(LOCK_FILE);
        }
        Ok(project)
    }

    /// Saves the project while leaving dirty paths in `excluded` untouched and
    /// still marked dirty (used to keep conflicted files out of a Git save).
    pub fn save_excluding(
        &mut self,
        fs: &dyn Fs,
        root: &str,
        excluded: &BTreeSet<String>,
    ) -> Result<(), ProjectError> {
        if excluded.is_empty() {
            return self.save(fs, root);
        }
        let quest_dialects: BTreeMap<Key, String> = self
            .quests
            .iter()
            .map(|(key, source)| (key.clone(), source.dialect.extension().to_owned()))
            .collect();
        let mut held = Dirty::default();
        self.dirty
            .take_excluding(&quest_dialects, excluded, &mut held);
        let result = self.save(fs, root);
        self.dirty.merge(held);
        result
    }

    /// Whether `relative` is one of the broken project files collected at open
    /// or reload. Broken files are never written, deleted or renamed.
    pub fn is_broken_path(&self, relative: &str) -> bool {
        self.broken_files.contains_key(relative)
    }

    /// The broken-file record for one project-relative path.
    pub fn broken_file(&self, relative: &str) -> Option<&BrokenFile> {
        self.broken_files.get(relative)
    }

    /// The broken file holding a record, map or quest when its path is broken.
    pub fn broken_record_file(&self, table: &str, key: &Key) -> Option<&BrokenFile> {
        let relative = if table == "maps" {
            format!("{MAPS_DIR}/{key}.toml")
        } else {
            format!("{table}/{key}.toml")
        };
        self.broken_files.get(&relative)
    }

    /// Broken files that block a build/export to `format`. Client-only files
    /// (client data, graphics, client passthrough) don't block server targets;
    /// server passthrough doesn't block the client target. Everything else
    /// (records, maps, quests, the id lock and formulas) is needed by every
    /// target.
    pub fn broken_files_needed_for(&self, format: TargetFormat) -> Vec<&BrokenFile> {
        self.broken_files
            .values()
            .filter(|file| {
                let client_only = file.path.starts_with(&format!("{CLIENT_DIR}/"))
                    || file.path.starts_with(&format!("{GFX_DIR}/"))
                    || file.path.starts_with(&format!("{GUI_DIR}/"))
                    || file.path.starts_with(&format!("{PASSTHROUGH_DIR}/client/"));
                let server_only = file.path.starts_with(&format!("{PASSTHROUGH_DIR}/server/"));
                match format {
                    TargetFormat::Client => !server_only,
                    TargetFormat::Vanilla
                    | TargetFormat::Eoserv
                    | TargetFormat::Deep
                    | TargetFormat::Reoserv => !client_only,
                }
            })
            .collect()
    }

    /// The hash of the version of a project-relative file last loaded or saved,
    /// used to detect newer disk versions before saving.
    pub fn disk_baseline_hash(&self, relative: &str) -> Option<String> {
        self.disk_baseline.get(relative).cloned()
    }

    /// Sets the disk baseline hash for a path (used when restored recovery
    /// edits must still ask if the file changed on disk while the app was
    /// closed).
    pub fn set_disk_baseline_hash(&mut self, relative: &str, hash: Option<String>) {
        match hash {
            Some(hash) => {
                self.disk_baseline.insert(relative.to_owned(), hash);
            }
            None => {
                self.disk_baseline.remove(relative);
            }
        }
    }

    /// Serialises the dirty project files for a background save, leaving out
    /// paths in `excluded` so they stay dirty.
    pub fn prepare_save_excluding(&self, excluded: &BTreeSet<String>) -> Vec<SaveOp> {
        self.dirty_files()
            .into_iter()
            .filter(|file| !excluded.contains(&file.path))
            .map(|file| {
                let action = match file.content {
                    DirtyContent::Write { bytes, .. } => SaveAction::Write(bytes),
                    DirtyContent::Delete => SaveAction::Delete,
                    DirtyContent::SaveError { message, .. } => SaveAction::SaveError(message),
                    DirtyContent::Unavailable { .. } => SaveAction::Unavailable,
                };
                SaveOp {
                    path: file.path,
                    action,
                }
            })
            .collect()
    }

    /// What saving `path` would write right now from the model alone,
    /// independent of dirty markers. `None` means the path is not a model file
    /// (or is a graphics bitmap with no pending bytes, which adopts the file on
    /// disk).
    fn current_save_action(&self, path: &str) -> Option<SaveAction> {
        if crate::gfx_layers::parse_layer_path(path).is_some() {
            return Some(match self.gfx_layer_file_bytes(path) {
                Some(bytes) => SaveAction::Write(bytes),
                None => SaveAction::Delete,
            });
        }
        match path {
            MANIFEST_FILE => {
                return Some(SaveAction::Write(self.manifest.to_toml().into_bytes()));
            }
            LOCK_FILE => return Some(SaveAction::Write(self.lock.to_toml().into_bytes())),
            FORMULAS_FILE => {
                return Some(SaveAction::Write(self.formulas.to_toml().into_bytes()));
            }
            CLIENT_TABLES_FILE => {
                return Some(SaveAction::Write(self.client_tables.to_toml().into_bytes()));
            }
            _ => {}
        }
        if let Some(rest) = path.strip_prefix(&format!("{GUI_DIR}/")) {
            return Some(match self.gui.file_toml(rest) {
                Some(text) => SaveAction::Write(text.into_bytes()),
                None => SaveAction::Delete,
            });
        }
        if let Some(rest) = path.strip_prefix(&format!("{BACKUP_DIR}/")) {
            return Some(match self.schema_backups.get(rest) {
                Some(bytes) => SaveAction::Write(bytes.clone()),
                None => SaveAction::Delete,
            });
        }
        if let Some(rest) = path.strip_prefix(&format!("{SCHEMA_DIR}/"))
            && !rest.contains('/')
            && let Some(table) = rest.strip_suffix(".toml")
        {
            return Some(match self.schema_files.get(table) {
                Some(bytes) => SaveAction::Write(bytes.clone()),
                None => SaveAction::Delete,
            });
        }
        if let Some(rest) = path.strip_prefix(&format!("{MAPS_DIR}/"))
            && !rest.contains('/')
            && let Some(stem) = rest.strip_suffix(".toml")
            && let Ok(map_key) = Key::new(stem)
        {
            return Some(match self.schema("maps") {
                Some(schema) => match self.map_documents.get(&map_key) {
                    Some(document) => SaveAction::Write(document.to_toml(schema).into_bytes()),
                    None => SaveAction::Delete,
                },
                None => SaveAction::Delete,
            });
        }
        if let Some(rest) = path.strip_prefix(&format!("{QUESTS_DIR}/"))
            && !rest.contains('/')
        {
            if let Some(stem) = rest.strip_suffix(".toml")
                && let Ok(quest_key) = Key::new(stem)
            {
                return Some(
                    match self
                        .quest_meta
                        .get(&quest_key)
                        .zip(self.quests.get(&quest_key))
                    {
                        Some((meta, source)) => {
                            SaveAction::Write(meta.to_toml(&quest_key, source.dialect).into_bytes())
                        }
                        None => SaveAction::Delete,
                    },
                );
            }
            if let Some((stem, extension)) = rest.split_once('.')
                && let (Ok(quest_key), Some(dialect)) =
                    (Key::new(stem), QuestDialect::from_extension(extension))
            {
                return Some(match self.quests.get(&quest_key) {
                    Some(source) if source.dialect == dialect => {
                        match crate::text::encode_cp1252(&source.text) {
                            Ok(bytes) => SaveAction::Write(bytes),
                            Err(_) => SaveAction::Unavailable,
                        }
                    }
                    _ => SaveAction::Delete,
                });
            }
            return None;
        }
        if let Some(rest) = path.strip_prefix(&format!("{CLIENT_DIR}/")) {
            return Some(match self.client_files.get(rest) {
                Some(bytes) => SaveAction::Write(bytes.clone()),
                None => SaveAction::Delete,
            });
        }
        if let Some(rest) = path.strip_prefix(&format!("{PASSTHROUGH_DIR}/")) {
            return Some(match self.passthrough.get(rest) {
                Some(bytes) => SaveAction::Write(bytes.clone()),
                None => SaveAction::Delete,
            });
        }
        if let Some(rest) = path.strip_prefix(&format!("{GFX_DIR}/")) {
            let (file, leaf) = rest.split_once('/')?;
            if leaf == "_meta.toml" {
                return Some(match self.graphics.files.get(file) {
                    Some(gfx) => match graphics::gfx_meta_toml(gfx) {
                        Ok(Some(text)) => SaveAction::Write(text.into_bytes()),
                        Ok(None) => SaveAction::Delete,
                        Err(error) => SaveAction::SaveError(error.to_string()),
                    },
                    None => SaveAction::Delete,
                });
            }
            if let Some(stem) = leaf.strip_suffix(".png")
                && let Ok(id) = stem.parse::<u32>()
            {
                return match self
                    .graphics
                    .files
                    .get(file)
                    .and_then(|gfx| gfx.bitmaps.get(&id))
                {
                    Some(bitmap) => bitmap
                        .pending_png
                        .as_ref()
                        .map(|png| SaveAction::Write(png.clone())),
                    None => Some(SaveAction::Delete),
                };
            }
            return None;
        }
        if let Some((table, rest)) = path.split_once('/')
            && !rest.contains('/')
            && let Some(stem) = rest.strip_suffix(".toml")
            && let Ok(record_key) = Key::new(stem)
        {
            let Some(schema) = self.schemas.get(table) else {
                return Some(SaveAction::Delete);
            };
            let Some(record) = self
                .tables
                .get(table)
                .and_then(|records| records.get(&record_key))
            else {
                return Some(SaveAction::Delete);
            };
            let bytes = if schema.attach_to.is_none() {
                let attached_schemas = self.attached_schemas(table);
                let attached_lists: Vec<(&Schema, &[Record])> = attached_schemas
                    .iter()
                    .map(|attached_schema| {
                        let records = self
                            .attached
                            .get(&attached_schema.table)
                            .and_then(|owners| owners.get(&record_key))
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        (*attached_schema, records)
                    })
                    .collect();
                record_to_toml(schema, record, &attached_lists).into_bytes()
            } else {
                record_to_toml(schema, record, &[]).into_bytes()
            };
            return Some(SaveAction::Write(bytes));
        }
        None
    }

    /// Sets the dirty marker that matches the model's current state for one
    /// executed save path whose saved action no longer matches the model.
    fn mark_path_dirty_from_model(&mut self, path: &str) {
        if path == MANIFEST_FILE {
            self.dirty.manifest = true;
            return;
        }
        if path == LOCK_FILE {
            self.dirty.lock = true;
            return;
        }
        if path == FORMULAS_FILE {
            self.dirty.formulas = true;
            return;
        }
        if path == CLIENT_TABLES_FILE {
            self.dirty.client_tables = true;
            return;
        }
        if let Some(rest) = path.strip_prefix(&format!("{GUI_DIR}/")) {
            if self.gui.contains_file(rest) {
                self.dirty.deleted_gui_files.remove(rest);
                self.dirty.gui_files.insert(rest.to_owned());
            } else {
                self.dirty.gui_files.remove(rest);
                self.dirty.deleted_gui_files.insert(rest.to_owned());
            }
            return;
        }
        if let Some(rest) = path.strip_prefix(&format!("{BACKUP_DIR}/")) {
            if self.schema_backups.contains_key(rest) {
                self.dirty.backups.insert(rest.to_owned());
            }
            return;
        }
        if let Some(rest) = path.strip_prefix(&format!("{SCHEMA_DIR}/"))
            && !rest.contains('/')
            && let Some(table) = rest.strip_suffix(".toml")
        {
            if self.schema_files.contains_key(table) {
                self.dirty.deleted_schemas.remove(table);
                self.dirty.schemas.insert(table.to_owned());
            } else {
                self.dirty.schemas.remove(table);
                self.dirty.deleted_schemas.insert(table.to_owned());
            }
            return;
        }
        if let Some(rest) = path.strip_prefix(&format!("{MAPS_DIR}/"))
            && !rest.contains('/')
            && let Some(stem) = rest.strip_suffix(".toml")
            && let Ok(map_key) = Key::new(stem)
        {
            if self.map_documents.contains_key(&map_key) {
                self.dirty.maps.insert(map_key);
            } else {
                self.dirty.deleted_maps.insert(map_key);
            }
            return;
        }
        if let Some(rest) = path.strip_prefix(&format!("{QUESTS_DIR}/"))
            && !rest.contains('/')
        {
            if let Some(stem) = rest.strip_suffix(".toml")
                && let Ok(quest_key) = Key::new(stem)
            {
                if self.quest_meta.contains_key(&quest_key) && self.quests.contains_key(&quest_key)
                {
                    self.dirty.quest_meta.insert(quest_key);
                } else {
                    self.dirty.deleted_quest_meta.insert(path.to_owned());
                }
                return;
            }
            if let Some((stem, extension)) = rest.split_once('.')
                && let (Ok(quest_key), Some(dialect)) =
                    (Key::new(stem), QuestDialect::from_extension(extension))
            {
                let current_path = self.quests.get(&quest_key).and_then(|source| {
                    (source.dialect == dialect)
                        .then(|| format!("{QUESTS_DIR}/{quest_key}.{}", source.dialect.extension()))
                });
                if current_path.as_deref() == Some(path) {
                    self.dirty.quests.insert(quest_key);
                } else {
                    self.dirty.deleted_quests.insert(path.to_owned());
                    if self.quests.contains_key(&quest_key) {
                        self.dirty.quests.insert(quest_key);
                    }
                }
            }
            return;
        }
        if let Some(rest) = path.strip_prefix(&format!("{CLIENT_DIR}/")) {
            if self.client_files.contains_key(rest) {
                self.dirty.client_files.insert(rest.to_owned());
            } else {
                self.dirty.deleted_client_files.insert(rest.to_owned());
            }
            return;
        }
        if let Some(rest) = path.strip_prefix(&format!("{PASSTHROUGH_DIR}/")) {
            if self.passthrough.contains_key(rest) {
                self.dirty.passthrough.insert(rest.to_owned());
            } else {
                self.dirty.deleted_passthrough.insert(rest.to_owned());
            }
            return;
        }
        if crate::gfx_layers::parse_layer_path(path).is_some() {
            if self.gfx_layer_file_bytes(path).is_some() {
                self.dirty.gfx_layer_files.insert(path.to_owned());
            } else {
                self.dirty.deleted_gfx_layer_files.insert(path.to_owned());
            }
            return;
        }
        if let Some(rest) = path.strip_prefix(&format!("{GFX_DIR}/"))
            && let Some((file, leaf)) = rest.split_once('/')
            && !leaf.contains('/')
        {
            if leaf == "_meta.toml" {
                let write_meta = self
                    .graphics
                    .files
                    .get(file)
                    .is_some_and(|gfx| !matches!(graphics::gfx_meta_toml(gfx), Ok(None)));
                if write_meta {
                    self.dirty.gfx_meta.insert(file.to_owned());
                } else {
                    self.dirty.deleted_gfx_meta.insert(file.to_owned());
                }
                return;
            }
            if let Some(stem) = leaf.strip_suffix(".png")
                && let Ok(id) = stem.parse::<u32>()
            {
                let exists = self
                    .graphics
                    .files
                    .get(file)
                    .is_some_and(|gfx| gfx.bitmaps.contains_key(&id));
                if exists {
                    self.dirty.gfx_pngs.insert((file.to_owned(), id));
                } else {
                    self.dirty.deleted_gfx_pngs.insert((file.to_owned(), id));
                }
            }
            return;
        }
        if let Some((table, rest)) = path.split_once('/')
            && !rest.contains('/')
            && let Some(stem) = rest.strip_suffix(".toml")
            && let Ok(record_key) = Key::new(stem)
            && self.schemas.contains_key(table)
        {
            let item = (table.to_owned(), record_key);
            if self
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(&item.1))
            {
                self.dirty.records.insert(item);
            } else {
                self.dirty.deleted_records.insert(item);
            }
        }
    }

    /// Applies the result of a completed background save: records the disk's
    /// content hashes, clears markers for paths the model still agrees with,
    /// re-marks every executed path whose model state changed while the save
    /// ran (including undo clearing a marker via `recompute_dirty`), and
    /// reports the first failure.
    pub fn finish_save(
        &mut self,
        root: &str,
        ops: &[SaveOp],
        report: SaveRunReport,
    ) -> Result<(), ProjectError> {
        let SaveRunReport { saved, failures } = report;
        let executed_actions: BTreeMap<&str, &SaveAction> = ops
            .iter()
            .map(|op| (op.path.as_str(), &op.action))
            .collect();
        let mut clear_paths: BTreeSet<String> = BTreeSet::new();
        let mut redirty_paths: BTreeSet<String> = BTreeSet::new();
        for path in saved.keys() {
            let Some(executed) = executed_actions.get(path.as_str()).copied() else {
                continue;
            };
            if !matches!(executed, SaveAction::Write(_) | SaveAction::Delete) {
                continue;
            }
            let current = self.current_save_action(path);
            let matches = match current {
                Some(action) => action == *executed,
                None => matches!(executed, SaveAction::Write(_)),
            };
            if matches {
                clear_paths.insert(path.clone());
            } else {
                redirty_paths.insert(path.clone());
            }
        }
        for (path, hash) in &saved {
            match hash {
                Some(hash) => {
                    self.clean_content.insert(path.clone(), hash.clone());
                    self.disk_baseline.insert(path.clone(), hash.clone());
                }
                None => {
                    self.clean_content.remove(path);
                    self.disk_baseline.remove(path);
                }
            }
        }
        let quest_dialects: BTreeMap<Key, String> = self
            .quests
            .iter()
            .map(|(key, source)| (key.clone(), source.dialect.extension().to_owned()))
            .collect();
        let touched: BTreeSet<String> = clear_paths.union(&redirty_paths).cloned().collect();
        self.dirty.clear_paths(&touched, &quest_dialects);
        for path in &redirty_paths {
            self.mark_path_dirty_from_model(path);
        }
        for path in &clear_paths {
            let Some(rest) = path
                .strip_prefix(&format!("{GFX_DIR}/"))
                .and_then(|rest| rest.strip_suffix(".png"))
            else {
                continue;
            };
            let Some((file, id)) = rest.rsplit_once('/') else {
                continue;
            };
            let Ok(id) = id.parse::<u32>() else {
                continue;
            };
            if let Some(bitmap) = self
                .graphics
                .files
                .get_mut(file)
                .and_then(|gfx| gfx.bitmaps.get_mut(&id))
            {
                bitmap.pending_png = None;
            }
        }
        if saved.contains_key(CLIENT_TABLES_FILE) {
            self.client_tables_missing = false;
        }
        self.recompute_dirty();
        if self.seen_writer.0 && !root.is_empty() {
            for (path, value) in &saved {
                self.seen_content.set(path, value.clone());
            }
        }
        self.save_generation = self.save_generation.wrapping_add(1);
        if let Some((path, message)) = failures.into_iter().next() {
            return Err(ProjectError::Save { path, message });
        }
        self.stale_gfx_layers.retain(|stale| {
            self.dirty
                .deleted_gfx_layer_files
                .contains(&crate::gfx_layers::layer_toml_path(&stale.key))
        });
        Ok(())
    }

    /// Saves only dirty items to `root` through `fs`, comparing bytes before
    /// writing and deleting files of removed records/maps/quests/files.
    ///
    /// If one file fails, the files already written stay saved and the rest
    /// stay marked unsaved; the error names the first failed file. Broken
    /// files are never written or deleted.
    ///
    /// Records the content hash of every target path together with a new save
    /// generation so the file watcher can ignore events caused by this save
    /// even if the model later changes (for example an undo).
    pub fn save(&mut self, fs: &dyn Fs, root: &str) -> Result<(), ProjectError> {
        self.save_impl(fs, root, false)
    }

    /// Bulk save for a fresh import: same atomic per-file replacement but
    /// without the per-file sync, because a failed or interrupted import into
    /// a new project is thrown away and re-imported.
    pub fn save_bulk(&mut self, fs: &dyn Fs, root: &str) -> Result<(), ProjectError> {
        self.save_impl(fs, root, true)
    }

    fn save_impl(&mut self, fs: &dyn Fs, root: &str, bulk: bool) -> Result<(), ProjectError> {
        if !root.is_empty() {
            fs.create_dir_all(root)?;
        }
        let ops = self.prepare_save_excluding(&BTreeSet::new());
        let seen = (self.seen_writer.0 && !root.is_empty()).then(|| self.seen_content_tracker());
        let report = run_save_ops_tracking(fs, root, &ops, bulk, seen.as_ref());
        self.finish_save(root, &ops, report)
    }

    /// Serialises the currently dirty project files for a crash-recovery
    /// snapshot without cloning the whole project: returns the items and one
    /// warning for every dirty item that could not be represented.
    pub fn recovery_files(&self) -> RecoveryFiles {
        let mut items = Vec::new();
        let mut warnings = Vec::new();
        for file in self.dirty_files() {
            let base_hash = self.disk_baseline.get(&file.path).cloned();
            match file.content {
                DirtyContent::Write { bytes, utf8 } => {
                    items.push(RecoveryRestoreItem {
                        path: file.path,
                        bytes: Some(bytes),
                        base_hash,
                        utf8,
                    });
                }
                DirtyContent::Delete => {
                    items.push(RecoveryRestoreItem {
                        path: file.path,
                        bytes: None,
                        base_hash,
                        utf8: false,
                    });
                }
                DirtyContent::SaveError {
                    recovery: Some(bytes),
                    utf8,
                    ..
                } => {
                    items.push(RecoveryRestoreItem {
                        path: file.path,
                        bytes: Some(bytes),
                        base_hash,
                        utf8,
                    });
                }
                DirtyContent::SaveError {
                    message,
                    recovery: None,
                    ..
                }
                | DirtyContent::Unavailable { message } => {
                    warnings.push(format!(
                        "Recovery snapshot skipped {}: {message}",
                        file.path
                    ));
                }
            }
        }
        RecoveryFiles { items, warnings }
    }

    /// Every dirty project file as the path and bytes Save would write (or
    /// delete), shared by Save and crash-recovery snapshots so they cannot
    /// drift apart. Items that cannot be written are reported explicitly;
    /// Save fails on `SaveError` and ignores `Unavailable` like it always did.
    fn dirty_files(&self) -> Vec<DirtyFile> {
        let dirty = &self.dirty;
        let broken = &self.broken_files;
        let mut out: Vec<DirtyFile> = Vec::new();
        macro_rules! push {
            ($path:expr, $content:expr $(,)?) => {{
                let path = $path;
                if !broken.contains_key(&path) {
                    out.push(DirtyFile {
                        path,
                        content: $content,
                    });
                }
            }};
        }
        macro_rules! write {
            ($path:expr, $bytes:expr $(,)?) => {
                push!(
                    $path,
                    DirtyContent::Write {
                        bytes: $bytes,
                        utf8: false,
                    }
                )
            };
        }
        for table in &dirty.schemas {
            let relative = format!("{SCHEMA_DIR}/{table}.toml");
            if let Some(bytes) = self.schema_files.get(table) {
                write!(relative, bytes.clone());
            } else {
                push!(
                    relative,
                    DirtyContent::Unavailable {
                        message: "schema file is missing".to_owned(),
                    },
                );
            }
        }
        for table in &dirty.deleted_schemas {
            push!(format!("{SCHEMA_DIR}/{table}.toml"), DirtyContent::Delete);
        }
        for relative in &dirty.backups {
            let path_relative = format!("{BACKUP_DIR}/{relative}");
            if let Some(bytes) = self.schema_backups.get(relative) {
                write!(path_relative, bytes.clone());
            } else {
                push!(
                    path_relative,
                    DirtyContent::Unavailable {
                        message: "schema backup is missing".to_owned(),
                    },
                );
            }
        }
        if dirty.manifest {
            write!(
                MANIFEST_FILE.to_owned(),
                self.manifest.to_toml().into_bytes()
            );
        }
        if dirty.lock {
            write!(LOCK_FILE.to_owned(), self.lock.to_toml().into_bytes());
        }
        if dirty.formulas {
            write!(
                FORMULAS_FILE.to_owned(),
                self.formulas.to_toml().into_bytes(),
            );
        }
        if dirty.client_tables || (self.client_tables_missing && !dirty.is_empty()) {
            write!(
                CLIENT_TABLES_FILE.to_owned(),
                self.client_tables.to_toml().into_bytes(),
            );
        }

        for (table, key) in &dirty.records {
            if dirty
                .deleted_records
                .contains(&(table.clone(), key.clone()))
            {
                continue;
            }
            let relative = format!("{table}/{key}.toml");
            let Some(schema) = self.schemas.get(table) else {
                push!(
                    relative,
                    DirtyContent::Unavailable {
                        message: "record schema is missing".to_owned(),
                    },
                );
                continue;
            };
            let Some(record) = self.tables.get(table).and_then(|records| records.get(key)) else {
                push!(
                    relative,
                    DirtyContent::Unavailable {
                        message: "record is missing".to_owned(),
                    },
                );
                continue;
            };
            let bytes = if schema.attach_to.is_none() {
                let attached_schemas = self.attached_schemas(table);
                let attached_lists: Vec<(&Schema, &[Record])> = attached_schemas
                    .iter()
                    .map(|attached_schema| {
                        let records = self
                            .attached
                            .get(&attached_schema.table)
                            .and_then(|owners| owners.get(key))
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        (*attached_schema, records)
                    })
                    .collect();
                record_to_toml(schema, record, &attached_lists).into_bytes()
            } else {
                record_to_toml(schema, record, &[]).into_bytes()
            };
            write!(relative, bytes);
        }
        for (table, key) in &dirty.deleted_records {
            push!(format!("{table}/{key}.toml"), DirtyContent::Delete);
        }

        for key in &dirty.maps {
            let relative = format!("{MAPS_DIR}/{key}.toml");
            let Some(schema) = self.schemas.get("maps") else {
                push!(
                    relative,
                    DirtyContent::Unavailable {
                        message: "map schema is missing".to_owned(),
                    },
                );
                continue;
            };
            let Some(document) = self.map_documents.get(key) else {
                push!(
                    relative,
                    DirtyContent::Unavailable {
                        message: "map is missing".to_owned(),
                    },
                );
                continue;
            };
            write!(relative, document.to_toml(schema).into_bytes());
        }
        for key in &dirty.deleted_maps {
            push!(format!("{MAPS_DIR}/{key}.toml"), DirtyContent::Delete);
        }

        for key in &dirty.quests {
            let Some(source) = self.quests.get(key) else {
                push!(
                    format!("{QUESTS_DIR}/{key}"),
                    DirtyContent::Unavailable {
                        message: "quest source is missing".to_owned(),
                    },
                );
                continue;
            };
            let relative = format!("{QUESTS_DIR}/{key}.{}", source.dialect.extension());
            match crate::text::encode_cp1252(&source.text) {
                Ok(text) => write!(relative, text),
                Err(error) => push!(
                    relative,
                    DirtyContent::SaveError {
                        message: format!("text can't be encoded: {error}"),
                        recovery: Some(source.text.as_bytes().to_vec()),
                        utf8: true,
                    },
                ),
            }
        }
        for key in &dirty.quest_meta {
            let relative = format!("{QUESTS_DIR}/{key}.toml");
            match (self.quest_meta.get(key), self.quests.get(key)) {
                (Some(meta), Some(source)) => {
                    write!(relative, meta.to_toml(key, source.dialect).into_bytes());
                }
                (Some(_), None) => push!(
                    relative,
                    DirtyContent::Unavailable {
                        message: "quest source is missing for its metadata".to_owned(),
                    },
                ),
                (None, _) => push!(relative, DirtyContent::Delete),
            }
        }
        for relative in &dirty.deleted_quests {
            push!(relative.clone(), DirtyContent::Delete);
        }
        for relative in &dirty.deleted_quest_meta {
            push!(relative.clone(), DirtyContent::Delete);
        }

        for relative in &dirty.passthrough {
            let path_relative = format!("{PASSTHROUGH_DIR}/{relative}");
            if let Some(bytes) = self.passthrough.get(relative) {
                write!(path_relative, bytes.clone());
            } else {
                push!(
                    path_relative,
                    DirtyContent::Unavailable {
                        message: "passthrough file is missing".to_owned(),
                    },
                );
            }
        }
        for relative in &dirty.deleted_passthrough {
            push!(
                format!("{PASSTHROUGH_DIR}/{relative}"),
                DirtyContent::Delete,
            );
        }

        for relative in &dirty.client_files {
            let path_relative = format!("{CLIENT_DIR}/{relative}");
            if let Some(bytes) = self.client_files.get(relative) {
                write!(path_relative, bytes.clone());
            } else {
                push!(
                    path_relative,
                    DirtyContent::Unavailable {
                        message: "client file is missing".to_owned(),
                    },
                );
            }
        }
        for relative in &dirty.deleted_client_files {
            push!(format!("{CLIENT_DIR}/{relative}"), DirtyContent::Delete);
        }

        for relative in &dirty.gui_files {
            let path = format!("{GUI_DIR}/{relative}");
            match self.gui.file_toml(relative) {
                Some(text) => write!(path, text.into_bytes()),
                None => push!(
                    path,
                    DirtyContent::Unavailable {
                        message: "GUI file is missing".to_owned(),
                    },
                ),
            }
        }
        for relative in &dirty.deleted_gui_files {
            push!(format!("{GUI_DIR}/{relative}"), DirtyContent::Delete);
        }

        for file in &dirty.gfx_meta {
            let relative = format!("{GFX_DIR}/{file}/_meta.toml");
            let Some(gfx) = self.graphics.files.get(file) else {
                push!(
                    relative,
                    DirtyContent::Unavailable {
                        message: "graphics file is missing".to_owned(),
                    },
                );
                continue;
            };
            match graphics::gfx_meta_toml(gfx) {
                Ok(Some(text)) => write!(relative, text.into_bytes()),
                Ok(None) => push!(relative, DirtyContent::Delete),
                Err(error) => push!(
                    relative,
                    DirtyContent::SaveError {
                        message: error.to_string(),
                        recovery: None,
                        utf8: false,
                    },
                ),
            }
        }
        for file in &dirty.deleted_gfx_meta {
            push!(format!("{GFX_DIR}/{file}/_meta.toml"), DirtyContent::Delete,);
        }
        for (file, id) in &dirty.gfx_pngs {
            let relative = format!("{GFX_DIR}/{file}/{id}.png");
            let Some(bitmap) = self
                .graphics
                .files
                .get(file)
                .and_then(|gfx| gfx.bitmaps.get(id))
            else {
                push!(
                    relative,
                    DirtyContent::Unavailable {
                        message: "graphics bitmap is missing".to_owned(),
                    },
                );
                continue;
            };
            let Some(png) = &bitmap.pending_png else {
                push!(
                    relative,
                    DirtyContent::SaveError {
                        message: "dirty graphic has no pending PNG bytes".to_owned(),
                        recovery: None,
                        utf8: false,
                    },
                );
                continue;
            };
            write!(relative, png.clone());
        }
        for (file, id) in &dirty.deleted_gfx_pngs {
            push!(format!("{GFX_DIR}/{file}/{id}.png"), DirtyContent::Delete);
        }
        for path in &dirty.gfx_layer_files {
            match self.gfx_layer_file_bytes(path) {
                Some(bytes) => write!(path.clone(), bytes),
                None => push!(
                    path.clone(),
                    DirtyContent::Unavailable {
                        message: "frame layers are missing".to_owned(),
                    },
                ),
            }
        }
        for path in &dirty.deleted_gfx_layer_files {
            push!(path.clone(), DirtyContent::Delete);
        }
        out
    }

    /// Canonical content hashes of every serialisable project file, keyed by
    /// project-relative path. Attached records live inside their owner's file,
    /// exactly as [`Self::save`] writes them.
    fn canonical_snapshot(&self) -> BTreeMap<String, String> {
        let mut files = BTreeMap::new();
        let mut put = |path: String, bytes: &[u8]| {
            files.insert(path, hash_bytes(bytes));
        };
        put(MANIFEST_FILE.to_owned(), self.manifest.to_toml().as_bytes());
        put(LOCK_FILE.to_owned(), self.lock.to_toml().as_bytes());
        put(FORMULAS_FILE.to_owned(), self.formulas.to_toml().as_bytes());
        put(
            CLIENT_TABLES_FILE.to_owned(),
            self.client_tables.to_toml().as_bytes(),
        );
        for (table, bytes) in &self.schema_files {
            put(format!("{SCHEMA_DIR}/{table}.toml"), bytes);
        }
        for (relative, bytes) in &self.schema_backups {
            put(format!("{BACKUP_DIR}/{relative}"), bytes);
        }
        for (table, records) in &self.tables {
            let Some(schema) = self.schemas.get(table) else {
                continue;
            };
            let attached_schemas = self.attached_schemas(table);
            for (key, record) in records {
                let bytes = if schema.attach_to.is_none() {
                    let attached_lists: Vec<(&Schema, &[Record])> = attached_schemas
                        .iter()
                        .map(|attached_schema| {
                            let records = self
                                .attached
                                .get(&attached_schema.table)
                                .and_then(|owners| owners.get(key))
                                .map(Vec::as_slice)
                                .unwrap_or(&[]);
                            (*attached_schema, records)
                        })
                        .collect();
                    record_to_toml(schema, record, &attached_lists).into_bytes()
                } else {
                    record_to_toml(schema, record, &[]).into_bytes()
                };
                put(format!("{table}/{key}.toml"), &bytes);
            }
        }
        if let Some(schema) = self.schemas.get("maps") {
            for (key, document) in &self.map_documents {
                put(
                    format!("{MAPS_DIR}/{key}.toml"),
                    document.to_toml(schema).as_bytes(),
                );
            }
        }
        for (key, source) in &self.quests {
            if let Ok(bytes) = crate::text::encode_cp1252(&source.text) {
                put(
                    format!("{QUESTS_DIR}/{key}.{}", source.dialect.extension()),
                    &bytes,
                );
            }
        }
        for (key, meta) in &self.quest_meta {
            if let Some(source) = self.quests.get(key) {
                put(
                    format!("{QUESTS_DIR}/{key}.toml"),
                    meta.to_toml(key, source.dialect).as_bytes(),
                );
            }
        }
        for (relative, bytes) in &self.passthrough {
            put(format!("{PASSTHROUGH_DIR}/{relative}"), bytes);
        }
        for (relative, bytes) in &self.client_files {
            put(format!("{CLIENT_DIR}/{relative}"), bytes);
        }
        for (key, frame) in &self.gfx_layers {
            if let Ok(layer_files) = graphics::frame_layer_bytes(key, frame) {
                for (path, bytes) in layer_files {
                    put(path, &bytes);
                }
            }
        }
        for relative in self.gui.file_paths() {
            if let Some(text) = self.gui.file_toml(&relative) {
                put(format!("{GUI_DIR}/{relative}"), text.as_bytes());
            }
        }
        files
    }

    /// Clears dirty markers for items whose canonical content now matches the
    /// last-loaded or last-saved file, for example after undo returns an edit
    /// to the save point. Only dirty entries are hashed, so callers can run it
    /// after every interactive edit.
    pub fn recompute_dirty(&mut self) {
        let matches = |path: &str, current: Option<&[u8]>| -> bool {
            let current = current.map(hash_bytes);
            current.as_deref() == self.clean_content.get(path).map(String::as_str)
        };
        let record_bytes = |table: &str, key: &Key| -> Option<Vec<u8>> {
            let schema = self.schemas.get(table)?;
            let record = self.tables.get(table)?.get(key)?;
            if schema.attach_to.is_none() {
                let attached_lists: Vec<(&Schema, &[Record])> = self
                    .attached_schemas(table)
                    .into_iter()
                    .map(|attached_schema| {
                        let records = self
                            .attached
                            .get(&attached_schema.table)
                            .and_then(|owners| owners.get(key))
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        (attached_schema, records)
                    })
                    .collect();
                Some(record_to_toml(schema, record, &attached_lists).into_bytes())
            } else {
                Some(record_to_toml(schema, record, &[]).into_bytes())
            }
        };
        let mut dirty = self.dirty.clone();
        dirty.schemas.retain(|table| {
            !matches(
                &format!("{SCHEMA_DIR}/{table}.toml"),
                self.schema_files.get(table).map(Vec::as_slice),
            )
        });
        dirty
            .deleted_schemas
            .retain(|table| !matches(&format!("{SCHEMA_DIR}/{table}.toml"), None));
        dirty.backups.retain(|relative| {
            !matches(
                &format!("{BACKUP_DIR}/{relative}"),
                self.schema_backups.get(relative).map(Vec::as_slice),
            )
        });
        if dirty.manifest {
            let text = self.manifest.to_toml();
            if matches(MANIFEST_FILE, Some(text.as_bytes())) {
                dirty.manifest = false;
            }
        }
        if dirty.lock {
            let text = self.lock.to_toml();
            if matches(LOCK_FILE, Some(text.as_bytes())) {
                dirty.lock = false;
            }
        }
        if dirty.formulas {
            let text = self.formulas.to_toml();
            if matches(FORMULAS_FILE, Some(text.as_bytes())) {
                dirty.formulas = false;
            }
        }
        if dirty.client_tables {
            let text = self.client_tables.to_toml();
            if matches(CLIENT_TABLES_FILE, Some(text.as_bytes())) {
                dirty.client_tables = false;
            }
        }
        dirty.records.retain(|(table, key)| {
            let bytes = record_bytes(table, key);
            !matches(&format!("{table}/{key}.toml"), bytes.as_deref())
        });
        dirty
            .deleted_records
            .retain(|(table, key)| !matches(&format!("{table}/{key}.toml"), None));
        let map_bytes = |key: &Key| -> Option<Vec<u8>> {
            let schema = self.schemas.get("maps")?;
            let document = self.map_documents.get(key)?;
            Some(document.to_toml(schema).into_bytes())
        };
        dirty.maps.retain(|key| {
            let bytes = map_bytes(key);
            !matches(&format!("{MAPS_DIR}/{key}.toml"), bytes.as_deref())
        });
        dirty
            .deleted_maps
            .retain(|key| !matches(&format!("{MAPS_DIR}/{key}.toml"), None));
        dirty.quests.retain(|key| {
            let Some(source) = self.quests.get(key) else {
                return !(matches(&format!("{QUESTS_DIR}/{key}.oqf"), None)
                    && matches(&format!("{QUESTS_DIR}/{key}.eqf"), None));
            };
            let Ok(bytes) = crate::text::encode_cp1252(&source.text) else {
                return true;
            };
            !matches(
                &format!("{QUESTS_DIR}/{key}.{}", source.dialect.extension()),
                Some(&bytes),
            )
        });
        dirty.deleted_quests.retain(|path| !matches(path, None));
        dirty.quest_meta.retain(|key| {
            let bytes = self
                .quest_meta
                .get(key)
                .zip(self.quests.get(key))
                .map(|(meta, source)| meta.to_toml(key, source.dialect).into_bytes());
            !matches(&format!("{QUESTS_DIR}/{key}.toml"), bytes.as_deref())
        });
        dirty.deleted_quest_meta.retain(|path| !matches(path, None));
        dirty.passthrough.retain(|relative| {
            !matches(
                &format!("{PASSTHROUGH_DIR}/{relative}"),
                self.passthrough.get(relative).map(Vec::as_slice),
            )
        });
        dirty
            .deleted_passthrough
            .retain(|relative| !matches(&format!("{PASSTHROUGH_DIR}/{relative}"), None));
        dirty.client_files.retain(|relative| {
            !matches(
                &format!("{CLIENT_DIR}/{relative}"),
                self.client_files.get(relative).map(Vec::as_slice),
            )
        });
        dirty
            .deleted_client_files
            .retain(|relative| !matches(&format!("{CLIENT_DIR}/{relative}"), None));
        dirty.gfx_layer_files.retain(|path| {
            let bytes = self.gfx_layer_file_bytes(path);
            !matches(path, bytes.as_deref())
        });
        dirty
            .deleted_gfx_layer_files
            .retain(|path| !matches(path, None));
        dirty.gui_files.retain(|relative| {
            let bytes = self.gui.file_toml(relative).map(String::into_bytes);
            !matches(&format!("{GUI_DIR}/{relative}"), bytes.as_deref())
        });
        dirty
            .deleted_gui_files
            .retain(|relative| !matches(&format!("{GUI_DIR}/{relative}"), None));
        self.dirty = dirty;
    }
}

/// Splits a parser message into a plain reason and an optional line number,
/// and flags Git conflict markers still present in the file text.
pub(crate) fn outside_link_broken(relative: &str) -> BrokenFile {
    BrokenFile {
        path: relative.to_owned(),
        message: OUTSIDE_LINK_MESSAGE.to_owned(),
        line: None,
        merge_conflict: false,
    }
}

pub(crate) fn broken_from_message(relative: &str, text: &str, message: &str) -> BrokenFile {
    let merge_conflict = idlock::has_conflict_markers(text);
    BrokenFile {
        path: relative.to_owned(),
        message: if merge_conflict {
            "has a merge conflict".to_owned()
        } else {
            message.trim().to_owned()
        },
        line: parse_line(message),
        merge_conflict,
    }
}

fn join(root: &str, relative: &str) -> String {
    if root.is_empty() {
        relative.to_owned()
    } else {
        format!("{root}/{relative}")
    }
}

fn utf8(path: &str, bytes: &[u8]) -> Result<String, ProjectError> {
    String::from_utf8(bytes.to_vec()).map_err(|error| ProjectError::Utf8 {
        path: path.to_owned(),
        message: error.to_string(),
    })
}

fn write_if_changed(fs: &dyn Fs, path: &str, bytes: &[u8]) -> Result<(), ProjectError> {
    write_if_changed_mode(fs, path, bytes, false)
}

fn write_if_changed_mode(
    fs: &dyn Fs,
    path: &str,
    bytes: &[u8],
    bulk: bool,
) -> Result<(), ProjectError> {
    if fs.exists(path)? && fs.read(path)? == bytes {
        return Ok(());
    }
    if let Some(parent) = fs::parent_dir(path) {
        fs.create_dir_all(parent)?;
    }
    if bulk {
        fs.write_bulk(path, bytes)?;
    } else {
        fs.write(path, bytes)?;
    }
    Ok(())
}

fn delete_if_exists(fs: &dyn Fs, path: &str) -> Result<(), ProjectError> {
    if fs.exists(path)? {
        fs.remove_file(path)?;
    }
    Ok(())
}

/// Runs prepared save operations on `fs`: writes go through the crash-safe
/// sync path unless `bulk` is set. Reports every success and failure without
/// stopping at the first failed file.
pub fn run_save_ops(fs: &dyn Fs, root: &str, ops: &[SaveOp], bulk: bool) -> SaveRunReport {
    run_save_ops_tracking(fs, root, ops, bulk, None)
}

fn save_error_message(error: &ProjectError) -> String {
    match error {
        ProjectError::Fs(FsError::Other { message, .. }) => message.clone(),
        ProjectError::Fs(FsError::NotFound { .. }) => "file not found".to_owned(),
        other => other.to_string(),
    }
}

/// Checks and writes a run of consecutive normal saves. Files whose bytes
/// already match are skipped; the remaining temporary files are created first
/// and sent to [`Fs::write_many`] so a native filesystem can flush them in
/// parallel before replacing any target.
fn run_write_ops(
    fs: &dyn Fs,
    root: &str,
    run: &[SaveOp],
    seen: Option<&SeenContentTracker>,
    report: &mut SaveRunReport,
) {
    struct Pending<'a> {
        index: usize,
        path: String,
        full: String,
        bytes: &'a [u8],
        previous: Option<Option<Option<String>>>,
    }

    let mut statuses = vec![Ok::<(), String>(()); run.len()];
    let mut hashes = Vec::with_capacity(run.len());
    let mut pending = Vec::new();
    for (index, op) in run.iter().enumerate() {
        let SaveAction::Write(bytes) = &op.action else {
            continue;
        };
        let hash = hash_bytes(bytes);
        hashes.push(hash.clone());
        let previous = seen.map(|seen| {
            let previous = seen.value(&op.path);
            seen.set(&op.path, Some(hash));
            previous
        });
        let full = join(root, &op.path);
        let check = (|| -> Result<bool, ProjectError> {
            if path_is_outside(fs, root, &full) {
                return Err(ProjectError::Fs(FsError::other(
                    &full,
                    "leads outside the project and was not written",
                )));
            }
            if fs.exists(&full)? && fs.read(&full)? == *bytes {
                return Ok(false);
            }
            if let Some(parent) = fs::parent_dir(&full) {
                fs.create_dir_all(parent)?;
            }
            Ok(true)
        })();
        match check {
            Ok(false) => {}
            Ok(true) => pending.push(Pending {
                index,
                path: op.path.clone(),
                full,
                bytes,
                previous,
            }),
            Err(error) => {
                if let (Some(seen), Some(previous)) = (seen, previous) {
                    seen.restore(&op.path, previous);
                }
                statuses[index] = Err(save_error_message(&error));
            }
        }
    }
    if !pending.is_empty() {
        let writes: Vec<(&str, &[u8])> = pending
            .iter()
            .map(|pending| (pending.full.as_str(), pending.bytes))
            .collect();
        let results = fs.write_many(&writes);
        assert_eq!(
            results.len(),
            pending.len(),
            "write_many must return one result per write"
        );
        for (pending, result) in pending.iter().zip(results) {
            if let Err(error) = result {
                if let (Some(seen), Some(previous)) = (seen, pending.previous.clone()) {
                    seen.restore(&pending.path, previous);
                }
                statuses[pending.index] = Err(save_error_message(&ProjectError::Fs(error)));
            }
        }
    }
    for (index, op) in run.iter().enumerate() {
        match &statuses[index] {
            Ok(()) => {
                report
                    .saved
                    .insert(op.path.clone(), Some(hashes[index].clone()));
            }
            Err(message) => {
                report.failures.push((op.path.clone(), message.clone()));
            }
        }
    }
}

/// Like [`run_save_ops`], and records each path's expected disk content in
/// `seen` before replacing or deleting it so the watcher ignores our own save.
pub fn run_save_ops_tracking(
    fs: &dyn Fs,
    root: &str,
    ops: &[SaveOp],
    bulk: bool,
    seen: Option<&SeenContentTracker>,
) -> SaveRunReport {
    let mut report = SaveRunReport::default();
    let mut index = 0;
    while index < ops.len() {
        let op = &ops[index];
        match &op.action {
            SaveAction::Write(bytes) if bulk => {
                let hash = hash_bytes(bytes);
                let previous = seen.map(|seen| {
                    let previous = seen.value(&op.path);
                    seen.set(&op.path, Some(hash.clone()));
                    previous
                });
                let full = join(root, &op.path);
                let write_result = if path_is_outside(fs, root, &full) {
                    Err(ProjectError::Fs(FsError::other(
                        &full,
                        "leads outside the project and was not written",
                    )))
                } else {
                    write_if_changed_mode(fs, &full, bytes, bulk)
                };
                match write_result {
                    Ok(()) => {
                        report.saved.insert(op.path.clone(), Some(hash));
                    }
                    Err(error) => {
                        if let (Some(seen), Some(previous)) = (seen, previous) {
                            seen.restore(&op.path, previous);
                        }
                        report
                            .failures
                            .push((op.path.clone(), save_error_message(&error)));
                    }
                }
                index += 1;
            }
            SaveAction::Write(_) => {
                let start = index;
                while index < ops.len() && matches!(ops[index].action, SaveAction::Write(_)) {
                    index += 1;
                }
                run_write_ops(fs, root, &ops[start..index], seen, &mut report);
            }
            SaveAction::Delete => {
                let previous = seen.map(|seen| {
                    let previous = seen.value(&op.path);
                    seen.set(&op.path, None);
                    previous
                });
                let full = join(root, &op.path);
                let delete_result = if path_is_outside(fs, root, &full) {
                    Err(ProjectError::Fs(FsError::other(
                        &full,
                        "leads outside the project and was not written",
                    )))
                } else {
                    delete_if_exists(fs, &full)
                };
                match delete_result {
                    Ok(()) => {
                        report.saved.insert(op.path.clone(), None);
                    }
                    Err(error) => {
                        if let (Some(seen), Some(previous)) = (seen, previous) {
                            seen.restore(&op.path, previous);
                        }
                        report
                            .failures
                            .push((op.path.clone(), save_error_message(&error)));
                    }
                }
                index += 1;
            }
            SaveAction::SaveError(message) => {
                report.failures.push((op.path.clone(), message.clone()));
                index += 1;
            }
            SaveAction::Unavailable => {
                index += 1;
            }
        }
    }
    report
}

#[allow(clippy::too_many_arguments)]
fn collect_passthrough(
    fs: &dyn Fs,
    root: &str,
    dir: &str,
    relative: &str,
    project_prefix: &str,
    out: &mut Vec<(String, String)>,
    broken_files: &mut BTreeMap<String, BrokenFile>,
    temp_removed: &mut usize,
) -> Result<(), ProjectError> {
    if !fs.exists(dir)? {
        return Ok(());
    }
    for entry in fs.list_dir(dir)? {
        let child_path = join(dir, &entry.name);
        let child_relative = if relative.is_empty() {
            entry.name.clone()
        } else {
            format!("{relative}/{}", entry.name)
        };
        if entry.is_link && link_is_outside(fs, root, &child_path) {
            let relative = format!("{project_prefix}/{child_relative}");
            broken_files.insert(relative.clone(), outside_link_broken(&relative));
            continue;
        }
        if !entry.is_dir && is_temp_file_name(&entry.name) {
            if fs
                .remove_temp_if_stale(&child_path, STALE_TEMP_AGE)
                .unwrap_or(false)
            {
                *temp_removed += 1;
            }
        } else if entry.is_dir {
            collect_passthrough(
                fs,
                root,
                &child_path,
                &child_relative,
                project_prefix,
                out,
                broken_files,
                temp_removed,
            )?;
        } else {
            out.push((child_relative, child_path));
        }
    }
    Ok(())
}

#[derive(Debug)]
struct Job {
    kind: JobKind,
    path: String,
}

#[derive(Debug)]
enum JobKind {
    Record { table: String, key: Key },
    OrphanRecord { table: String, key: Key },
    Map { key: Key },
    Quest { key: Key, dialect: QuestDialect },
    QuestMeta { key: Key },
    Passthrough { relative: String },
    ClientFile { relative: String },
}

#[derive(Debug)]
enum ParsedJob {
    Record {
        table: String,
        key: Key,
        record: Record,
        attached_records: Vec<(String, Vec<Record>)>,
    },
    OrphanRecord {
        table: String,
        key: Key,
        record: Record,
    },
    Map {
        key: Key,
        map: Box<MapDocument>,
    },
    Quest {
        key: Key,
        source: QuestSource,
    },
    QuestMeta {
        key: Key,
        meta: QuestMeta,
    },
    Passthrough {
        relative: String,
        bytes: Vec<u8>,
    },
    ClientFile {
        relative: String,
        bytes: Vec<u8>,
    },
}

fn read_job_bytes(fs: &dyn Fs, path: &str) -> Result<(Vec<u8>, String), String> {
    let bytes = fs.read(path).map_err(|error| error.to_string())?;
    let hash = hash_bytes(&bytes);
    Ok((bytes, hash))
}

fn parse_job(
    fs: &dyn Fs,
    schemas: &IndexMap<String, Schema>,
    job: &Job,
) -> Result<(ParsedJob, String), String> {
    match &job.kind {
        JobKind::Record { table, key } => {
            let schema = schemas
                .get(table)
                .ok_or_else(|| format!("unknown schema table `{table}`"))?;
            let (bytes, hash) = read_job_bytes(fs, &job.path)?;
            let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
            let attached_schemas: Vec<&Schema> = schemas
                .values()
                .filter(|candidate| {
                    candidate
                        .attach_to
                        .as_ref()
                        .is_some_and(|attachment| attachment.table == *table)
                })
                .collect();
            let (record, attached, _warnings) =
                record_from_toml_with_owner_and_warnings(schema, key, &text, &attached_schemas)
                    .map_err(|error| error.to_string())?;
            Ok((
                ParsedJob::Record {
                    table: table.clone(),
                    key: key.clone(),
                    record,
                    attached_records: attached,
                },
                hash,
            ))
        }
        JobKind::OrphanRecord { table, key } => {
            let schema = schemas
                .get(table)
                .ok_or_else(|| format!("unknown schema table `{table}`"))?;
            let (bytes, hash) = read_job_bytes(fs, &job.path)?;
            let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
            let (record, _attached, _warnings) = record_from_toml_with_warnings(schema, &text, &[])
                .map_err(|error| error.to_string())?;
            Ok((
                ParsedJob::OrphanRecord {
                    table: table.clone(),
                    key: key.clone(),
                    record,
                },
                hash,
            ))
        }
        JobKind::Map { key } => {
            let (bytes, hash) = read_job_bytes(fs, &job.path)?;
            let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
            let schema = schemas
                .get("maps")
                .ok_or_else(|| "missing schema table `maps`".to_owned())?;
            let map = MapDocument::from_toml(schema, &text).map_err(|error| error.to_string())?;
            Ok((
                ParsedJob::Map {
                    key: key.clone(),
                    map: Box::new(map),
                },
                hash,
            ))
        }
        JobKind::Quest { key, dialect } => {
            let (bytes, hash) = read_job_bytes(fs, &job.path)?;
            Ok((
                ParsedJob::Quest {
                    key: key.clone(),
                    source: QuestSource {
                        dialect: *dialect,
                        text: decode_cp1252(&bytes),
                    },
                },
                hash,
            ))
        }
        JobKind::QuestMeta { key } => {
            let (bytes, hash) = read_job_bytes(fs, &job.path)?;
            let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
            let meta = QuestMeta::from_toml(key, &text)?;
            Ok((
                ParsedJob::QuestMeta {
                    key: key.clone(),
                    meta,
                },
                hash,
            ))
        }
        JobKind::Passthrough { relative } => {
            let (bytes, hash) = read_job_bytes(fs, &job.path)?;
            Ok((
                ParsedJob::Passthrough {
                    relative: relative.clone(),
                    bytes,
                },
                hash,
            ))
        }
        JobKind::ClientFile { relative } => {
            let (bytes, hash) = read_job_bytes(fs, &job.path)?;
            Ok((
                ParsedJob::ClientFile {
                    relative: relative.clone(),
                    bytes,
                },
                hash,
            ))
        }
    }
}

type ParsedJobResult = Result<(ParsedJob, String), String>;

fn run_jobs(fs: &dyn Fs, schemas: &IndexMap<String, Schema>, jobs: &[Job]) -> Vec<ParsedJobResult> {
    #[cfg(target_arch = "wasm32")]
    {
        jobs.iter().map(|job| parse_job(fs, schemas, job)).collect()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};

        if jobs.is_empty() {
            return Vec::new();
        }
        let threads = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .min(jobs.len());
        let next = AtomicUsize::new(0);
        let slots: Vec<Mutex<Option<ParsedJobResult>>> =
            jobs.iter().map(|_| Mutex::new(None)).collect();
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= jobs.len() {
                            break;
                        }
                        let result = parse_job(fs, schemas, &jobs[index]);
                        let mut slot = slots[index]
                            .lock()
                            .unwrap_or_else(|error| error.into_inner());
                        *slot = Some(result);
                    }
                });
            }
        });
        slots
            .into_iter()
            .map(|slot| {
                slot.into_inner()
                    .unwrap_or_else(|error| error.into_inner())
                    .unwrap_or_else(|| Err("load worker produced no result".to_owned()))
            })
            .collect()
    }
}

/// The `.gitignore` written into a new project.
pub fn project_gitignore() -> &'static str {
    ".DS_Store\nThumbs.db\n*.swp\n*~\n.eostudio-tmp-*\n"
}

/// The `.gitattributes` written into a new project (D12): LF line endings for
/// canonical project text (so Git for Windows with `core.autocrlf=true` does
/// not turn checkouts into CRLF), verbatim quest/passthrough bytes, the
/// id-lock merge driver and Git LFS for the project's PNG graphics.
pub fn project_gitattributes() -> String {
    let mut out = String::new();
    out.push_str("# Canonical project text is stored with LF line endings on every platform.\n");
    out.push_str("* text=auto eol=lf\n");
    out.push_str("# Quest sources keep the line endings of the server files they came from.\n");
    out.push_str("quests/*.oqf -text\n");
    out.push_str("quests/*.eqf -text\n");
    out.push_str("# Passthrough files and PNG bitmaps are kept byte for byte.\n");
    out.push_str("passthrough/** binary\n");
    out.push_str("*.png binary\n");
    out.push_str(&format!("{}\n", idlock::gitattributes_line()));
    out.push_str("gfx/**/*.png filter=lfs diff=lfs merge=lfs -text\n");
    out
}

/// Writes a new project's manifest, schema copy, lock placeholder and git
/// metadata files into `root` through `fs`. Every new project starts with the
/// five default build targets (Client, Vanilla Server, EOSERV Server, Deep
/// Server, REOSERV Server) unless the supplied manifest already configures them.
pub fn create_project_files(
    fs: &dyn Fs,
    root: &str,
    manifest: &Manifest,
) -> Result<(), ProjectError> {
    if !presets::preset_names().contains(&manifest.preset.as_str()) {
        return Err(ProjectError::UnknownPreset {
            preset: manifest.preset.clone(),
        });
    }
    let mut manifest = manifest.clone();
    manifest.ensure_default_targets();
    if !root.is_empty() {
        fs.create_dir_all(root)?;
    }
    let schema_dir = join(root, SCHEMA_DIR);
    fs.create_dir_all(&schema_dir)?;
    for (table, source) in presets::preset_sources(&manifest.preset) {
        let path = join(&schema_dir, &format!("{table}.toml"));
        write_if_changed(fs, &path, source.as_bytes())?;
    }
    write_if_changed(
        fs,
        &join(&schema_dir, &format!("{STRINGS_SCHEMA_TABLE}.toml")),
        presets::string_schema_source(&manifest.preset).as_bytes(),
    )?;
    write_if_changed(
        fs,
        &join(root, MANIFEST_FILE),
        manifest.to_toml().as_bytes(),
    )?;
    write_if_changed(
        fs,
        &join(root, GITIGNORE_FILE),
        project_gitignore().as_bytes(),
    )?;
    write_if_changed(
        fs,
        &join(root, GITATTRIBUTES_FILE),
        project_gitattributes().as_bytes(),
    )?;
    let formulas_path = join(root, FORMULAS_FILE);
    if !fs.exists(&formulas_path)? {
        write_if_changed(
            fs,
            &formulas_path,
            Formulas::defaults().to_toml().as_bytes(),
        )?;
    }
    let client_tables_path = join(root, CLIENT_TABLES_FILE);
    if !fs.exists(&client_tables_path)? {
        let tables = ClientTables::for_preset(&manifest.preset).map_err(|_| {
            ProjectError::UnknownPreset {
                preset: manifest.preset.clone(),
            }
        })?;
        write_if_changed(fs, &client_tables_path, tables.to_toml().as_bytes())?;
    }
    let lock_path = join(root, LOCK_FILE);
    if !fs.exists(&lock_path)? {
        write_if_changed(fs, &lock_path, IdLock::new().to_toml().as_bytes())?;
    }
    Ok(())
}

/// Builds a blank record for a schema (useful for placeholder exports).
pub fn blank_record(schema: &Schema) -> Record {
    default_record(schema)
}

#[cfg(test)]
mod tests;
