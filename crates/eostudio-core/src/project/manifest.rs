//! The `eostudio.toml` project manifest (DESIGN.md §4.1, §4.6; M1.7).
//!
//! The manifest records the project metadata, the preset its schemas came
//! from, named `[targets.<name>]` build targets (DESIGN.md D14, §4.3, M11),
//! and one entry per exported binary pub file carrying the source header
//! values and a content hash. See `docs/project.md`.

use std::collections::BTreeMap;

use serde::Deserialize;
use thiserror::Error;

use crate::idlock::IdPolicy;
use crate::keys::Key;
use crate::schema::ScalarEncoding;

/// Current manifest format version.
///
/// Version 2 adds the skill-master INT/WIS requirement migration; version 1
/// projects load and migrate on save.
pub const MANIFEST_FORMAT_VERSION: u32 = 2;

/// The two target game versions a project may name.
pub const TARGET_GAME_VERSIONS: &[&str] = &["0.3.x", "0.0.28"];

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ManifestError {
    #[error("invalid eostudio.toml: {0}")]
    Toml(String),
    #[error("unsupported manifest format_version {version} (expected {expected})")]
    UnsupportedVersion { version: u32, expected: u32 },
    #[error("invalid target_game_version `{value}` (expected \"0.3.x\" or \"0.0.28\")")]
    InvalidTargetGameVersion { value: String },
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
}

impl TargetFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "vanilla" => Some(Self::Vanilla),
            "eoserv" => Some(Self::Eoserv),
            "deep" => Some(Self::Deep),
            "client" => Some(Self::Client),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Eoserv => "eoserv",
            Self::Deep => "deep",
            Self::Client => "client",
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
    pub target_game_version: String,
    /// Output folder, relative to the project root or absolute.
    pub output: String,
    pub id_policy: IdPolicy,
    /// Optional server schema for generated player-data migrations.
    pub server_schema: Option<ServerSchema>,
    /// Engines to generate migration scripts for (empty when no schema).
    pub engines: Vec<SqlEngine>,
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
    /// The built-in preset the project's schemas were copied from.
    pub preset: String,
    /// Export target game version: `"0.3.x"` or `"0.0.28"`.
    pub target_game_version: String,
    /// Named build/export targets, keyed by target name.
    pub targets: BTreeMap<String, Target>,
    /// Project-defined graphics library names, keyed by the client library
    /// number (`1` = `gfx001`). Only names that differ from the client enum
    /// default are stored (`docs/project.md`).
    pub gfx_names: BTreeMap<u32, String>,
    /// Per binary pub file source path (for example `pub/dat001.eif`).
    pub files: BTreeMap<String, BinaryFileMeta>,
}

/// Whether `name` is an old default for library `number` that is normalised
/// away as unchanged: `gfx025` used to default to "Map Icons" before it was
/// renamed Spell Icons.
fn is_legacy_default_gfx_name(number: u32, name: &str) -> bool {
    number == 25 && name == crate::gfx_lib::LEGACY_SPELL_ICON_NAME
}

impl Manifest {
    /// Creates an empty manifest for a new project.
    pub fn new(
        name: impl Into<String>,
        preset: impl Into<String>,
        target_game_version: impl Into<String>,
    ) -> Self {
        Self {
            format_version: MANIFEST_FORMAT_VERSION,
            name: name.into(),
            preset: preset.into(),
            target_game_version: target_game_version.into(),
            targets: BTreeMap::new(),
            gfx_names: BTreeMap::new(),
            files: BTreeMap::new(),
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
            Some(name)
                if crate::gfx_lib::default_name_for_number(number) != Some(name)
                    && !is_legacy_default_gfx_name(number, name) =>
            {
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
        let raw: RawManifest = toml::from_str(text)
            .map_err(|error| ManifestError::Toml(error.message().to_owned()))?;
        if raw.format_version == 0 || raw.format_version > MANIFEST_FORMAT_VERSION {
            return Err(ManifestError::UnsupportedVersion {
                version: raw.format_version,
                expected: MANIFEST_FORMAT_VERSION,
            });
        }
        if !TARGET_GAME_VERSIONS.contains(&raw.target_game_version.as_str()) {
            return Err(ManifestError::InvalidTargetGameVersion {
                value: raw.target_game_version,
            });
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
                        "unknown format `{}` (expected vanilla, eoserv, deep or client)",
                        raw_target.format
                    ),
                }
            })?;
            if !TARGET_GAME_VERSIONS.contains(&raw_target.target_game_version.as_str()) {
                return Err(ManifestError::InvalidTarget {
                    name,
                    message: format!(
                        "invalid target_game_version `{}` (expected \"0.3.x\" or \"0.0.28\")",
                        raw_target.target_game_version
                    ),
                });
            }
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
                    target_game_version: raw_target.target_game_version,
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
                    || is_legacy_default_gfx_name(number, trimmed)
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
            target_game_version: raw.target_game_version,
            targets,
            gfx_names,
            files,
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
        out.push_str("target_game_version = ");
        emit_string(&mut out, &self.target_game_version);
        out.push('\n');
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
            out.push_str("target_game_version = ");
            emit_string(&mut out, &target.target_game_version);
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
    target_game_version: String,
    #[serde(default)]
    targets: BTreeMap<String, RawTarget>,
    #[serde(default)]
    gfx: Option<RawGfx>,
    #[serde(default)]
    files: BTreeMap<String, RawFileMeta>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTarget {
    format: String,
    target_game_version: String,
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
        let mut manifest = Manifest::new("Harbor World", "0.0.28", "0.0.28");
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
        let text = manifest.to_toml();
        assert!(text.contains("[targets]\n"), "{text}");
        assert!(text.contains("[files.\"pub/dat001.eif\"]"), "{text}");
        let parsed = Manifest::from_toml(&text).expect("parse manifest");
        assert_eq!(parsed, manifest);
        assert_eq!(parsed.to_toml(), text);
    }

    #[test]
    fn manifest_rejects_bad_version_and_target() {
        let text = Manifest::new("P", "0.3.x", "0.3.x").to_toml();
        let bad_version = text.replace("format_version = 2", "format_version = 3");
        assert!(matches!(
            Manifest::from_toml(&bad_version),
            Err(ManifestError::UnsupportedVersion { .. })
        ));
        let bad_target = text.replace(
            "target_game_version = \"0.3.x\"",
            "target_game_version = \"9.9\"",
        );
        assert!(matches!(
            Manifest::from_toml(&bad_target),
            Err(ManifestError::InvalidTargetGameVersion { .. })
        ));
        let old = text.replace("format_version = 2", "format_version = 1");
        let parsed = Manifest::from_toml(&old).expect("version 1 manifest loads for migration");
        assert_eq!(parsed.format_version, 1);
    }

    #[test]
    fn gfx_names_default_to_the_client_enum_and_round_trip() {
        let mut manifest = Manifest::new("Named", "0.3.x", "0.3.x");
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
        // The old manifest without [gfx.names] still parses cleanly.
        let old = "format_version = 1\nname = \"Old\"\npreset = \"0.3.x\"\ntarget_game_version = \"0.3.x\"\n\n[targets]\n";
        let parsed = Manifest::from_toml(old).expect("old manifest");
        assert!(parsed.gfx_names.is_empty());
        assert_eq!(parsed.gfx_name("gfx003"), "Map Tiles");
        // A project that stored the old default name for gfx025 stores no
        // override and shows the new Spell Icons default.
        let legacy = "format_version = 1\nname = \"Old\"\npreset = \"0.3.x\"\ntarget_game_version = \"0.3.x\"\n\n[targets]\n\n[gfx.names]\n25 = \"Map Icons\"\n";
        let parsed = Manifest::from_toml(legacy).expect("legacy name manifest");
        assert!(parsed.gfx_names.is_empty(), "{:?}", parsed.gfx_names);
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
target_game_version = "0.3.x"

[targets]

[targets.local]
format = "vanilla"
target_game_version = "0.3.x"
output = "build/local"
id_policy = "stable"
server_schema = "eo-verity"
engines = ["sqlite", "mysql"]

[targets.ship]
format = "eoserv"
target_game_version = "0.0.28"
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
        let bad_version = text.replace(
            "target_game_version = \"0.3.x\"\noutput = \"build/local\"",
            "target_game_version = \"9.9\"\noutput = \"build/local\"",
        );
        assert!(matches!(
            Manifest::from_toml(&bad_version),
            Err(ManifestError::InvalidTarget { .. })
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
}
