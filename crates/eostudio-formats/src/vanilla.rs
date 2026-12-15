//! Vanilla public tables, decoded/encoded through the schema codec.
//!
//! All functions take bytes and return values: file walking lives in the CLI,
//! keeping this crate wasm-clean (DESIGN.md §3.1). The old eolib pub-type
//! parsers were survey scaffolding (M0); the schema presets and
//! [`crate::codec`] now handle every pub file, including the unnamed EIF/ESF
//! bytes that eolib discarded.
//!
//! Format references:
//! - eo-verity server/src/game/Itemvalues.cpp:45-110 (EIF)
//! - eo-verity server/src/game/Npcvalues.cpp:32-108, 110-153, 155-199 (ENF, EDF drops, ETF talk)
//! - eo-verity server/src/game/Skillvalues.cpp:25-110 (ESF spells)
//! - eo-verity server/src/game/Classvalues.cpp:27-96 (ECF)
//! - eo-verity server/src/game/Shopvalues.cpp:23-80 (ESF shops)
//! - eo-verity server/src/game/Learnvalues.cpp:27-81 (EMF skill masters)
//! - eo-verity server/src/game/Innvalues.cpp:31-86 (EID)
//! - eolib 3.4.0 eo-protocol/xml/pub/protocol.xml, xml/pub/server/protocol.xml

use eostudio_core::record::Record;
use eostudio_core::schema::Schema;
use eostudio_core::schema::presets;

use crate::codec::{self, CodecError, Header};

/// Preset used for the 0.0.28 Vanilla round-trip/survey.
pub const DEFAULT_PRESET: &str = "0.0.28";
/// The Vanilla pub layout name in every preset.
pub const VANILLA_LAYOUT: &str = "vanilla";

/// Maps a Vanilla pub path (`pub/dat001.eif`, ...) to its schema table.
pub fn table_for_path(path: &str) -> Option<&'static str> {
    let normalized = path.replace('\\', "/");
    let name = normalized.rsplit('/').next().unwrap_or(&normalized);
    if name == "dts001.esf" {
        Some("shops")
    } else if name == "dsm001.emf" {
        Some("skill_masters")
    } else if name == "dtd001.edf" {
        Some("drops")
    } else if name == "din001.eid" {
        Some("inns")
    } else if name == "ttd001.etf" {
        Some("talk")
    } else if is_part(name, "dat", ".eif") {
        Some("items")
    } else if is_part(name, "dtn", ".enf") {
        Some("npcs")
    } else if is_part(name, "dsl", ".esf") {
        Some("spells")
    } else if is_part(name, "dat", ".ecf") {
        Some("classes")
    } else {
        None
    }
}

fn is_part(name: &str, prefix: &str, extension: &str) -> bool {
    let Some(rest) = name.strip_prefix(prefix) else {
        return false;
    };
    let Some(digits) = rest.strip_suffix(extension) else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn find_schema(preset: &str, table: &str) -> Result<Schema, CodecError> {
    presets::load_table(preset, table).ok_or_else(|| CodecError {
        offset: 0,
        record: None,
        field: "table".to_owned(),
        kind: codec::CodecErrorKind::InvalidValue {
            message: format!("preset `{preset}` has no table `{table}`"),
        },
    })
}

/// Decodes a pub file using a preset's Vanilla layout.
pub fn decode_preset(
    preset: &str,
    table: &str,
    bytes: &[u8],
) -> Result<(Header, Vec<Record>), CodecError> {
    let schema = find_schema(preset, table)?;
    codec::decode(&schema, VANILLA_LAYOUT, bytes)
}

/// Encodes a pub file using a preset's Vanilla layout.
pub fn encode_preset(
    preset: &str,
    table: &str,
    header: &Header,
    records: &[Record],
) -> Result<Vec<u8>, CodecError> {
    let schema = find_schema(preset, table)?;
    codec::encode(&schema, VANILLA_LAYOUT, header, records)
}

/// Decodes a Vanilla 0.0.28 pub file by table name.
pub fn decode_vanilla(table: &str, bytes: &[u8]) -> Result<(Header, Vec<Record>), CodecError> {
    decode_preset(DEFAULT_PRESET, table, bytes)
}

/// Encodes a Vanilla 0.0.28 pub file by table name.
pub fn encode_vanilla(
    table: &str,
    header: &Header,
    records: &[Record],
) -> Result<Vec<u8>, CodecError> {
    encode_preset(DEFAULT_PRESET, table, header, records)
}
