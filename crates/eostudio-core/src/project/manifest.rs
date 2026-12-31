//! The `eostudio.toml` project manifest (DESIGN.md §4.1, §4.6; M1.7).
//!
//! The manifest records the project metadata, the preset its schemas came
//! from, named `[targets.<name>]` build targets (DESIGN.md D14, §4.3, M11),
//! and one entry per exported binary pub file carrying the source header
//! values and a content hash. See `docs/project.md`.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use thiserror::Error;

use crate::idlock::IdPolicy;
use crate::keys::Key;
use crate::schema::ScalarEncoding;

/// Current manifest format version.
pub const MANIFEST_FORMAT_VERSION: u32 = 2;

/// The two target game versions a project may name.
pub const TARGET_GAME_VERSIONS: &[&str] = &["0.3.x", "0.0.28"];

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ManifestError {
    #[error("invalid eostudio.toml: {0}")]
    Toml(String),
    #[error("unsupported manifest format_version {version} (expected {expected})")]
    UnsupportedVersion { version: u32, expected: u32 },
    #[error("invalid schema preset `{value}` (expected \"0.3.x\" or \"0.0.28\")")]
    InvalidPreset { value: String },
    #[error("invalid build target `{name}`: {message}")]
    InvalidTarget { name: String, message: String },
}

/// The export format a build target writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetFormat {
    Vanilla,
    Eoserv,
    Deep,
    Client,
    Reoserv,
}

impl TargetFormat {
    /// All target formats in the order new projects list them.
    pub const ALL: [TargetFormat; 5] = [
        TargetFormat::Client,
        TargetFormat::Vanilla,
        TargetFormat::Eoserv,
        TargetFormat::Deep,
        TargetFormat::Reoserv,
    ];

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "vanilla" => Some(Self::Vanilla),
            "eoserv" => Some(Self::Eoserv),
            "deep" => Some(Self::Deep),
            "client" => Some(Self::Client),
            "reoserv" => Some(Self::Reoserv),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Eoserv => "eoserv",
            Self::Deep => "deep",
            Self::Client => "client",
            Self::Reoserv => "reoserv",
        }
    }
}

impl std::fmt::Display for TargetFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The server database schema a target's id migrations are generated for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerSchema {
    /// eo-verity (`../eo-verity/server/sql/schema.*.sql`).
    EoVerity,
    /// EOSERV and etheos (`../etheos/install.sql`).
    Eoserv,
    /// REOSERV (`../reoserv/data/migrations`).
    Reoserv,
}

impl ServerSchema {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "eo-verity" => Some(Self::EoVerity),
            "eoserv" => Some(Self::Eoserv),
            "reoserv" => Some(Self::Reoserv),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::EoVerity => "eo-verity",
            Self::Eoserv => "eoserv",
            Self::Reoserv => "reoserv",
        }
    }
}

impl std::fmt::Display for ServerSchema {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A database engine a migration script is generated for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SqlEngine {
    Sqlite,
    Mysql,
}

impl SqlEngine {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "sqlite" => Some(Self::Sqlite),
            "mysql" => Some(Self::Mysql),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Mysql => "mysql",
        }
    }
}

impl std::fmt::Display for SqlEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One named build/export target in `[targets.<name>]` (DESIGN.md D14, §4.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub format: TargetFormat,
    /// Output folder, relative to the project root or absolute.
    pub output: String,
    pub id_policy: IdPolicy,
    /// Optional server schema for generated player-data migrations.
    pub server_schema: Option<ServerSchema>,
    /// Engines to generate migration scripts for (empty when no schema).
    pub engines: Vec<SqlEngine>,
}

impl Target {
    /// The default target for one export format, used when a project is
    /// created and by Manage Targets > Restore Defaults.
    pub fn default_for(format: TargetFormat) -> Self {
        let (output, server_schema, engines) = match format {
            TargetFormat::Client => ("build/client", None, Vec::new()),
            TargetFormat::Vanilla => (
                "build/vanilla",
                Some(ServerSchema::EoVerity),
                vec![SqlEngine::Sqlite, SqlEngine::Mysql],
            ),
            TargetFormat::Eoserv => (
                "build/eoserv",
                Some(ServerSchema::Eoserv),
                vec![SqlEngine::Sqlite, SqlEngine::Mysql],
            ),
            TargetFormat::Deep => (
                "build/deep",
                Some(ServerSchema::Reoserv),
                vec![SqlEngine::Sqlite, SqlEngine::Mysql],
            ),
            TargetFormat::Reoserv => (
                "build/reoserv",
                Some(ServerSchema::Reoserv),
                vec![SqlEngine::Sqlite, SqlEngine::Mysql],
            ),
        };
        Self {
            format,
            output: output.to_owned(),
            id_policy: IdPolicy::Stable,
            server_schema,
            engines,
        }
    }
}

/// The default targets every new project starts with, keyed by their
/// lowercase manifest name (`client`, `vanilla`, `eoserv`, `deep`, `reoserv`).
pub fn default_targets() -> BTreeMap<String, Target> {
    TargetFormat::ALL
        .iter()
        .map(|format| (format.as_str().to_owned(), Target::default_for(*format)))
        .collect()
}

/// Target names in display/build order: the defaults first in the
/// canonical Client, Vanilla, EOSERV, Deep, REOSERV order, then any other names in
/// canonical sorted order.
pub fn ordered_target_names(targets: &BTreeMap<String, Target>) -> Vec<String> {
    let mut names = Vec::with_capacity(targets.len());
    for format in TargetFormat::ALL {
        let key = format.as_str().to_owned();
        if targets.contains_key(&key) {
            names.push(key);
        }
    }
    for key in targets.keys() {
        if !names.contains(key) {
            names.push(key.clone());
        }
    }
    names
}

/// Metadata carried for one exported binary pub file (including split parts).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BinaryFileMeta {
    /// The header's checksum/signature values in layout order.
    pub checksums: Vec<i64>,
    /// The header's version byte, when the layout has one.
    pub version: Option<i64>,
    /// Deterministic content hash of the file's record bodies in file order.
    pub content_hash: String,
    /// Record key order when it differs from ascending locked id order.
    /// Attached files store the owning record's key per record.
    pub order: Option<Vec<Key>>,
    /// The trailing `eof` export record dropped on import, stored as raw
    /// decoded field values in the manifest. It is never a project record,
    /// key or id-lock entry, but export writes it back byte-identically.
    pub eof: Option<toml::Table>,
}

/// The `eostudio.toml` manifest.
#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    pub format_version: u32,
    pub name: String,
    /// The built-in preset the project's schemas were copied from. It also
    /// determines the export game version (`0.3.x` or `0.0.28`).
    pub preset: String,
    /// Named build/export targets, keyed by target name.
    pub targets: BTreeMap<String, Target>,
    /// Project-defined graphics library names, keyed by the client library
    /// number (`1` = `gfx001`). Only names that differ from the client enum
    /// default are stored (`docs/project.md`).
    pub gfx_names: BTreeMap<u32, String>,
    /// Per binary pub file source path (for example `pub/dat001.eif`).
    pub files: BTreeMap<String, BinaryFileMeta>,
    /// Target-format files that were imported into the project even when the
    /// target writes them freshly (for example `arenas.ini`). Keeping the
    /// source path lets an empty imported file round-trip and stay in the
    /// build after the last record is removed.
    pub imported_files: BTreeSet<String>,
}

impl Manifest {
    /// Creates an empty manifest for a new project.
    pub fn new(name: impl Into<String>, preset: impl Into<String>) -> Self {
        Self {
            format_version: MANIFEST_FORMAT_VERSION,
            name: name.into(),
            preset: preset.into(),
            targets: default_targets(),
            gfx_names: BTreeMap::new(),
            files: BTreeMap::new(),
            imported_files: BTreeSet::new(),
        }
    }

    /// Marks a target-format file as imported, so an empty file is written
    /// back for the format that owns it.
    pub fn mark_file_imported(&mut self, path: impl Into<String>) {
        self.imported_files.insert(path.into());
    }

    /// Whether `path` was imported into the project.
    pub fn file_was_imported(&self, path: &str) -> bool {
        self.imported_files.contains(path)
    }

    /// The project's export game version, derived from its schema preset
    /// (`0.3.x` or `0.0.28`).
    pub fn target_game_version(&self) -> &str {
        self.preset.as_str()
    }

    /// Adds any missing default target (Client, Vanilla Server, EOSERV Server,
    /// Deep Server) without overwriting targets the project already configures.
    pub fn ensure_default_targets(&mut self) {
        for (name, target) in default_targets() {
            self.targets.entry(name).or_insert(target);
        }
    }

    /// The display name of a graphics library file: the project's override
    /// when one is set, else the client enum name, else the file stem.
    pub fn gfx_name(&self, file: &str) -> String {
        if let Some(number) = crate::gfx_lib::library_number(file)
            && let Some(name) = self.gfx_names.get(&number)
            && !name.is_empty()
        {
            return name.clone();
        }
        crate::gfx_lib::library_name_or_file(file).to_owned()
    }

    /// Sets (or clears) a library name override. Names that equal the default
    /// or are empty are removed so the manifest stays canonical.
    pub fn set_gfx_name(&mut self, number: u32, name: Option<&str>) {
        let trimmed = name.map(str::trim).filter(|name| !name.is_empty());
        match trimmed {
            Some(name) if crate::gfx_lib::default_name_for_number(number) != Some(name) => {
                self.gfx_names.insert(number, name.to_owned());
            }
            _ => {
                self.gfx_names.remove(&number);
            }
        }
    }

    /// Whether a library name differs from its default.
    pub fn gfx_name_override(&self, number: u32) -> Option<&str> {
        self.gfx_names.get(&number).map(String::as_str)
    }

    /// Parses and validates a manifest.
    pub fn from_toml(text: &str) -> Result<Self, ManifestError> {
        let raw: RawManifest =
            toml::from_str(text).map_err(|error| ManifestError::Toml(error.to_string()))?;
        if raw.format_version != MANIFEST_FORMAT_VERSION {
            return Err(ManifestError::UnsupportedVersion {
                version: raw.format_version,
                expected: MANIFEST_FORMAT_VERSION,
            });
        }
        if !TARGET_GAME_VERSIONS.contains(&raw.preset.as_str()) {
            return Err(ManifestError::InvalidPreset { value: raw.preset });
        }
        let files = raw
            .files
            .into_iter()
            .map(|(path, meta)| {
                (
                    path,
                    BinaryFileMeta {
                        checksums: meta.checksums,
                        version: meta.version,
                        content_hash: meta.content_hash,
                        order: meta.order,
                        eof: meta.eof,
                    },
                )
            })
            .collect();
        let mut targets = BTreeMap::new();
        for (name, raw_target) in raw.targets {
            if Key::new(&name).is_err() {
                return Err(ManifestError::InvalidTarget {
                    name,
                    message: "target name must be a lowercase key ([a-z0-9][a-z0-9_-]*)".to_owned(),
                });
            }
            let format = TargetFormat::parse(&raw_target.format).ok_or_else(|| {
                ManifestError::InvalidTarget {
                    name: name.clone(),
                    message: format!(
                        "unknown format `{}` (expected vanilla, eoserv, deep, client or reoserv)",
                        raw_target.format
                    ),
                }
            })?;
            let output = raw_target.output.trim().to_owned();
            if output.is_empty() {
                return Err(ManifestError::InvalidTarget {
                    name,
                    message: "output folder must not be empty".to_owned(),
                });
            }
            let id_policy = match raw_target.id_policy.as_deref() {
                None => IdPolicy::Stable,
                Some(value) => {
                    IdPolicy::parse(value).ok_or_else(|| ManifestError::InvalidTarget {
                        name: name.clone(),
                        message: format!(
                            "unknown id_policy `{value}` (expected stable or compact)"
                        ),
                    })?
                }
            };
            let server_schema = match raw_target.server_schema.as_deref() {
                None => None,
                Some(value) => Some(ServerSchema::parse(value).ok_or_else(|| {
                    ManifestError::InvalidTarget {
                        name: name.clone(),
                        message: format!(
                            "unknown server_schema `{value}` (expected eo-verity, eoserv or reoserv)"
                        ),
                    }
                })?),
            };
            let mut engines = Vec::new();
            match raw_target.engines {
                None => {
                    if server_schema.is_some() {
                        engines = vec![SqlEngine::Sqlite, SqlEngine::Mysql];
                    }
                }
                Some(values) => {
                    if server_schema.is_none() && !values.is_empty() {
                        return Err(ManifestError::InvalidTarget {
                            name,
                            message: "engines needs server_schema".to_owned(),
                        });
                    }
                    for value in values {
                        let engine = SqlEngine::parse(&value).ok_or_else(|| {
                            ManifestError::InvalidTarget {
                                name: name.clone(),
                                message: format!(
                                    "unknown engine `{value}` (expected sqlite or mysql)"
                                ),
                            }
                        })?;
                        if engines.contains(&engine) {
                            return Err(ManifestError::InvalidTarget {
                                name: name.clone(),
                                message: format!("duplicate engine `{value}`"),
                            });
                        }
                        engines.push(engine);
                    }
                    engines.sort_by_key(|engine| match engine {
                        SqlEngine::Sqlite => 0,
                        SqlEngine::Mysql => 1,
                    });
                }
            }
            targets.insert(
                name,
                Target {
                    format,
                    output,
                    id_policy,
                    server_schema,
                    engines,
                },
            );
        }
        let mut gfx_names = BTreeMap::new();
        if let Some(gfx) = raw.gfx {
            for (key, name) in gfx.names {
                let number = key.parse::<u32>().map_err(|_| {
                    ManifestError::Toml(format!("invalid [gfx.names] library id `{key}`"))
                })?;
                let trimmed = name.trim();
                if trimmed.is_empty()
                    || crate::gfx_lib::default_name_for_number(number) == Some(trimmed)
                {
                    continue;
                }
                gfx_names.insert(number, trimmed.to_owned());
            }
        }
        Ok(Self {
            format_version: raw.format_version,
            name: raw.name,
            preset: raw.preset,
            targets,
            gfx_names,
            files,
            imported_files: raw.imported_files,
        })
    }

    /// Serialises the manifest in canonical, deterministic TOML.
    pub fn to_toml(&self) -> String {
        use crate::record::toml::{emit_key, emit_string};

        let mut out = String::new();
        out.push_str("format_version = ");
        out.push_str(&self.format_version.to_string());
        out.push('\n');
        out.push_str("name = ");
        emit_string(&mut out, &self.name);
        out.push('\n');
        out.push_str("preset = ");
        emit_string(&mut out, &self.preset);
        out.push('\n');
        if !self.imported_files.is_empty() {
            out.push_str("imported_files = [");
            for (index, path) in self.imported_files.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                emit_string(&mut out, path);
            }
            out.push_str("]\n");
        }
        out.push('\n');
        out.push_str("[targets]\n");
        for (name, target) in &self.targets {
            out.push('\n');
            out.push_str("[targets.");
            out.push_str(&emit_key(name));
            out.push_str("]\n");
            out.push_str("format = ");
            emit_string(&mut out, target.format.as_str());
            out.push('\n');
            out.push_str("output = ");
            emit_string(&mut out, &target.output);
            out.push('\n');
            out.push_str("id_policy = ");
            emit_string(&mut out, target.id_policy.as_str());
            out.push('\n');
            if let Some(schema) = target.server_schema {
                out.push_str("server_schema = ");
                emit_string(&mut out, schema.as_str());
                out.push('\n');
                let rendered: Vec<String> = target
                    .engines
                    .iter()
                    .map(|engine| {
                        let mut value = String::new();
                        emit_string(&mut value, engine.as_str());
                        value
                    })
                    .collect();
                out.push_str("engines = [");
                out.push_str(&rendered.join(", "));
                out.push_str("]\n");
            }
        }
        if !self.gfx_names.is_empty() {
            out.push_str("\n[gfx.names]\n");
            for (number, name) in &self.gfx_names {
                out.push_str(&number.to_string());
                out.push_str(" = ");
                emit_string(&mut out, name);
                out.push('\n');
            }
        }
        for (path, meta) in &self.files {
            out.push('\n');
            out.push_str("[files.");
            out.push_str(&emit_key(path));
            out.push_str("]\n");
            out.push_str("checksums = [");
            for (index, checksum) in meta.checksums.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                out.push_str(&checksum.to_string());
            }
            out.push_str("]\n");
            if let Some(version) = meta.version {
                out.push_str("version = ");
                out.push_str(&version.to_string());
                out.push('\n');
            }
            out.push_str("content_hash = ");
            emit_string(&mut out, &meta.content_hash);
            out.push('\n');
            if let Some(order) = &meta.order {
                out.push_str("order = [");
                for (index, key) in order.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    emit_string(&mut out, key.as_str());
                }
                out.push_str("]\n");
            }
            if let Some(eof) = &meta.eof {
                out.push('\n');
                out.push_str("[files.");
                out.push_str(&emit_key(path));
                out.push_str(".eof]\n");
                emit_toml_table(&mut out, eof);
            }
        }
        out
    }
}

fn emit_toml_table(out: &mut String, table: &toml::Table) {
    let mut keys: Vec<&String> = table.keys().collect();
    keys.sort();
    for key in keys {
        out.push_str(&crate::record::toml::emit_key(key));
        out.push_str(" = ");
        if let Some(value) = table.get(key) {
            emit_toml_value(out, value);
        }
        out.push('\n');
    }
}

fn emit_toml_value(out: &mut String, value: &toml::Value) {
    use crate::record::toml::emit_string;
    match value {
        toml::Value::String(text) => emit_string(out, text),
        toml::Value::Integer(number) => out.push_str(&number.to_string()),
        toml::Value::Float(number) => out.push_str(&number.to_string()),
        toml::Value::Boolean(flag) => out.push_str(if *flag { "true" } else { "false" }),
        toml::Value::Datetime(datetime) => out.push_str(&datetime.to_string()),
        toml::Value::Array(values) => {
            out.push('[');
            for (index, item) in values.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                emit_toml_value(out, item);
            }
            out.push(']');
        }
        toml::Value::Table(table) => {
            out.push_str("{ ");
            let mut keys: Vec<&String> = table.keys().collect();
            keys.sort();
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                out.push_str(&crate::record::toml::emit_key(key));
                out.push_str(" = ");
                if let Some(item) = table.get(*key) {
                    emit_toml_value(out, item);
                }
            }
            out.push_str(" }");
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    format_version: u32,
    name: String,
    preset: String,
    #[serde(default)]
    targets: BTreeMap<String, RawTarget>,
    #[serde(default)]
    gfx: Option<RawGfx>,
    #[serde(default)]
    files: BTreeMap<String, RawFileMeta>,
    #[serde(default)]
    imported_files: BTreeSet<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTarget {
    format: String,
    output: String,
    #[serde(default)]
    id_policy: Option<String>,
    #[serde(default)]
    server_schema: Option<String>,
    #[serde(default)]
    engines: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGfx {
    #[serde(default)]
    names: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFileMeta {
    #[serde(default)]
    checksums: Vec<i64>,
    #[serde(default)]
    version: Option<i64>,
    content_hash: String,
    #[serde(default)]
    order: Option<Vec<Key>>,
    #[serde(default)]
    eof: Option<toml::Table>,
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv_add(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// A deterministic 64-bit FNV-1a content hash as 16 lowercase hex digits.
pub fn hash_bytes(bytes: &[u8]) -> String {
    format!("{:016x}", fnv_add(FNV_OFFSET, bytes))
}

/// Hashes a sequence of chunks with length framing, so `["ab", "c"]` and
/// `["a", "bc"]` differ. Returns 16 lowercase hex digits.
pub fn content_hash(chunks: &[&[u8]]) -> String {
    let mut hash = FNV_OFFSET;
    for chunk in chunks {
        hash = fnv_add(hash, &(chunk.len() as u64).to_le_bytes());
        hash = fnv_add(hash, chunk);
    }
    format!("{hash:016x}")
}

/// Derives a deterministic replacement checksum from a content hash and the
/// header item index, within the encoding's valid range.
pub fn derive_checksum(content_hash: &str, index: usize, encoding: ScalarEncoding) -> i64 {
    let mut hash = fnv_add(FNV_OFFSET, b"eostudio-checksum\0");
    hash = fnv_add(hash, content_hash.as_bytes());
    hash = fnv_add(hash, &(index as u64).to_le_bytes());
    let max = encoding.max_value().max(0) as u64;
    (hash % (max + 1)) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_round_trips_canonically() {
        let mut manifest = Manifest::new("Harbor World", "0.0.28");
        manifest.files.insert(
            "pub/dat001.eif".to_owned(),
            BinaryFileMeta {
                checksums: vec![1234, 5678],
                version: Some(1),
                content_hash: hash_bytes(b"records"),
                order: Some(vec![
                    "wooden_sword".parse().unwrap(),
                    "iron_sword".parse().unwrap(),
                ]),
                eof: None,
            },
        );
        manifest.files.insert(
            "pub/dts001.esf".to_owned(),
            BinaryFileMeta {
                checksums: Vec::new(),
                version: None,
                content_hash: hash_bytes(b"shops"),
                order: None,
                eof: None,
            },
        );
        manifest.mark_file_imported("arenas.ini");
        let text = manifest.to_toml();
        assert!(
            text.contains("imported_files = [\"arenas.ini\"]\n"),
            "{text}"
        );
        assert!(text.contains("[targets]\n"), "{text}");
        assert!(text.contains("[targets.client]\n"), "{text}");
        assert!(text.contains("[targets.vanilla]\n"), "{text}");
        assert!(text.contains("[targets.eoserv]\n"), "{text}");
        assert!(text.contains("[targets.deep]\n"), "{text}");
        assert!(!text.contains("target_game_version"), "{text}");
        assert_eq!(manifest.target_game_version(), "0.0.28");
        assert!(text.contains("[files.\"pub/dat001.eif\"]"), "{text}");
        let parsed = Manifest::from_toml(&text).expect("parse manifest");
        assert_eq!(parsed, manifest);
        assert_eq!(parsed.to_toml(), text);
    }

    #[test]
    fn manifest_rejects_bad_version_and_target() {
        let text = Manifest::new("P", "0.3.x").to_toml();
        let bad_version = text.replace("format_version = 2", "format_version = 3");
        assert!(matches!(
            Manifest::from_toml(&bad_version),
            Err(ManifestError::UnsupportedVersion { .. })
        ));
        let bad_preset = text.replace("preset = \"0.3.x\"", "preset = \"9.9\"");
        assert!(matches!(
            Manifest::from_toml(&bad_preset),
            Err(ManifestError::InvalidPreset { .. })
        ));
        let old = text.replace("format_version = 2", "format_version = 1");
        assert!(matches!(
            Manifest::from_toml(&old),
            Err(ManifestError::UnsupportedVersion { .. })
        ));
    }

    #[test]
    fn gfx_names_default_to_the_client_enum_and_round_trip() {
        let mut manifest = Manifest::new("Named", "0.3.x");
        assert_eq!(manifest.gfx_name("gfx015"), "Male Hats");
        assert_eq!(manifest.gfx_name("gfx026"), "Visual Documents");
        assert_eq!(manifest.gfx_name("gfx999"), "gfx999");

        manifest.set_gfx_name(1, Some("Menu Interface"));
        assert_eq!(
            manifest.gfx_name_override(1),
            None,
            "the default name is not stored"
        );
        manifest.set_gfx_name(15, Some("My Hats"));
        assert_eq!(manifest.gfx_name("gfx015"), "My Hats");
        assert_eq!(manifest.gfx_name_override(15), Some("My Hats"));

        let text = manifest.to_toml();
        assert!(text.contains("[gfx.names]\n15 = \"My Hats\"\n"), "{text}");
        let parsed = Manifest::from_toml(&text).expect("parse manifest");
        assert_eq!(parsed, manifest);
        assert_eq!(parsed.to_toml(), text);
        // A manifest without overrides uses the client enum defaults.
        let bare = "format_version = 2\nname = \"Bare\"\npreset = \"0.3.x\"\n\n[targets]\n";
        let parsed = Manifest::from_toml(bare).expect("bare manifest");
        assert!(parsed.gfx_names.is_empty());
        assert_eq!(parsed.gfx_name("gfx003"), "Map Tiles");
        assert_eq!(parsed.gfx_name("gfx025"), "Spell Icons");
    }

    #[test]
    fn content_hash_and_checksum_are_deterministic() {
        let a = content_hash(&[b"ab", b"c"]);
        let b = content_hash(&[b"a", b"bc"]);
        assert_ne!(a, b);
        assert_eq!(a, content_hash(&[b"ab", b"c"]));
        assert_eq!(a.len(), 16);
        assert_eq!(hash_bytes(b"x").len(), 16);

        let first = derive_checksum(&a, 0, ScalarEncoding::Short);
        let again = derive_checksum(&a, 0, ScalarEncoding::Short);
        let other_index = derive_checksum(&a, 1, ScalarEncoding::Short);
        let other_hash = derive_checksum(&b, 0, ScalarEncoding::Short);
        assert_eq!(first, again);
        assert_ne!(first, other_index);
        assert_ne!(first, other_hash);
        assert!((0..=ScalarEncoding::Short.max_value()).contains(&first));
        let char_value = derive_checksum(&a, 0, ScalarEncoding::Char);
        assert!((0..=ScalarEncoding::Char.max_value()).contains(&char_value));
    }
    #[test]
    fn targets_parse_write_canonically_and_validate() {
        let text = r#"format_version = 2
name = "Harbor"
preset = "0.3.x"

[targets]

[targets.local]
format = "vanilla"
output = "build/local"
id_policy = "stable"
server_schema = "eo-verity"
engines = ["sqlite", "mysql"]

[targets.ship]
format = "eoserv"
output = "build/ship"
id_policy = "compact"
server_schema = "eoserv"
"#;
        let manifest = Manifest::from_toml(text).expect("parse targets");
        let local = manifest.targets.get("local").unwrap();
        assert_eq!(local.format, TargetFormat::Vanilla);
        assert_eq!(local.id_policy, IdPolicy::Stable);
        assert_eq!(local.server_schema, Some(ServerSchema::EoVerity));
        assert_eq!(local.engines, vec![SqlEngine::Sqlite, SqlEngine::Mysql]);
        let ship = manifest.targets.get("ship").unwrap();
        assert_eq!(ship.format, TargetFormat::Eoserv);
        assert_eq!(ship.id_policy, IdPolicy::Compact);
        assert_eq!(ship.engines, vec![SqlEngine::Sqlite, SqlEngine::Mysql]);

        let rendered = manifest.to_toml();
        assert!(rendered.contains("[targets.local]\n"), "{rendered}");
        assert!(rendered.contains("id_policy = \"compact\""), "{rendered}");
        let round_trip = Manifest::from_toml(&rendered).expect("parse rendered targets");
        assert_eq!(round_trip, manifest);
        assert_eq!(round_trip.to_toml(), rendered);

        let bad = text.replace("format = \"vanilla\"", "format = \"bogus\"");
        assert!(matches!(
            Manifest::from_toml(&bad),
            Err(ManifestError::InvalidTarget { .. })
        ));
        let bad_policy = text.replace("id_policy = \"stable\"", "id_policy = \"dense\"");
        assert!(matches!(
            Manifest::from_toml(&bad_policy),
            Err(ManifestError::InvalidTarget { .. })
        ));
        let legacy_version = text.replace(
            "format = \"vanilla\"\noutput = \"build/local\"",
            "format = \"vanilla\"\ntarget_game_version = \"0.3.x\"\noutput = \"build/local\"",
        );
        assert!(matches!(
            Manifest::from_toml(&legacy_version),
            Err(ManifestError::Toml(_))
        ));
        let bad_engine = text.replace(
            "engines = [\"sqlite\", \"mysql\"]",
            "engines = [\"oracle\"]",
        );
        assert!(matches!(
            Manifest::from_toml(&bad_engine),
            Err(ManifestError::InvalidTarget { .. })
        ));
    }
    #[test]
    fn default_targets_cover_the_four_formats_and_restore_missing_ones() {
        let mut manifest = Manifest::new("Defaults", "0.3.x");
        let names = ordered_target_names(&manifest.targets);
        assert_eq!(
            names,
            vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
        );
        let client = manifest.targets.get("client").unwrap();
        assert_eq!(client.format, TargetFormat::Client);
        assert_eq!(client.output, "build/client");
        assert_eq!(client.id_policy, IdPolicy::Stable);
        assert_eq!(client.server_schema, None);
        assert!(client.engines.is_empty());
        for (name, format, output) in [
            ("vanilla", TargetFormat::Vanilla, "build/vanilla"),
            ("eoserv", TargetFormat::Eoserv, "build/eoserv"),
            ("deep", TargetFormat::Deep, "build/deep"),
            ("reoserv", TargetFormat::Reoserv, "build/reoserv"),
        ] {
            let target = manifest.targets.get(name).unwrap();
            assert_eq!(target.format, format);
            assert_eq!(target.output, output);
            assert_eq!(target.id_policy, IdPolicy::Stable);
            assert!(target.server_schema.is_some());
            assert_eq!(target.engines, vec![SqlEngine::Sqlite, SqlEngine::Mysql]);
        }
        manifest.targets.get_mut("client").unwrap().output = "out/client".to_owned();
        manifest.targets.remove("deep");
        manifest.ensure_default_targets();
        assert_eq!(manifest.targets["client"].output, "out/client");
        assert_eq!(manifest.targets["deep"].output, "build/deep");
    }
}
