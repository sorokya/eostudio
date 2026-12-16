//! The `eostudio.toml` project manifest (DESIGN.md §4.1, §4.6; M1.7).
//!
//! The manifest records the project metadata, the preset its schemas came
//! from, an empty `[targets]` table reserved for M12, and one entry per
//! exported binary pub file carrying the source header values and a content
//! hash. See `docs/project.md`.

use std::collections::BTreeMap;

use serde::Deserialize;
use thiserror::Error;

use crate::keys::Key;
use crate::schema::ScalarEncoding;

/// Current manifest format version.
pub const MANIFEST_FORMAT_VERSION: u32 = 1;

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
    /// Export targets (empty until M12).
    pub targets: BTreeMap<String, toml::Value>,
    /// Per binary pub file source path (for example `pub/dat001.eif`).
    pub files: BTreeMap<String, BinaryFileMeta>,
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
            files: BTreeMap::new(),
        }
    }

    /// Parses and validates a manifest.
    pub fn from_toml(text: &str) -> Result<Self, ManifestError> {
        let raw: RawManifest = toml::from_str(text)
            .map_err(|error| ManifestError::Toml(error.message().to_owned()))?;
        if raw.format_version != MANIFEST_FORMAT_VERSION {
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
        Ok(Self {
            format_version: raw.format_version,
            name: raw.name,
            preset: raw.preset,
            target_game_version: raw.target_game_version,
            targets: raw.targets,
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
        for (name, value) in &self.targets {
            out.push_str(&emit_key(name));
            out.push_str(" = ");
            out.push_str(&value.to_string());
            out.push('\n');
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
    targets: BTreeMap<String, toml::Value>,
    #[serde(default)]
    files: BTreeMap<String, RawFileMeta>,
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
        let bad_version = text.replace("format_version = 1", "format_version = 2");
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
}
