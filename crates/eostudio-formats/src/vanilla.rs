//! Vanilla 0.0.28 public tables and maps, parsed with `eolib`.
//!
//! All functions take bytes and return values: file walking lives in the CLI,
//! keeping this crate wasm-clean (DESIGN.md §3.1).
//!
//! Format references:
//! - eo-verity server/src/game/Itemvalues.cpp:45-110 (EIF)
//! - eo-verity server/src/game/Npcvalues.cpp:32-108, 110-153, 155-199 (ENF, EDF drops, ETF talk)
//! - eo-verity server/src/game/Skillvalues.cpp:25-110 (ESF spells)
//! - eo-verity server/src/game/Classvalues.cpp:27-96 (ECF)
//! - eo-verity server/src/game/Shopvalues.cpp:23-80 (ESF shops)
//! - eo-verity server/src/game/Learnvalues.cpp:27-81 (EMF skill masters)
//! - eo-verity server/src/game/Innvalues.cpp:31-86 (EID)
//! - eo-verity server/src/game/Mapcontrol.cpp:874-1045 (EMF)
//! - eolib 3.4.0 eo-protocol/xml/pub/protocol.xml, pub/server/protocol.xml, map/protocol.xml

use eolib::data::{EoReader, EoSerialize, EoWriter};
use eolib::protocol::map::Emf;
use eolib::protocol::r#pub::server::{DropFile, InnFile, ShopFile, SkillMasterFile, TalkFile};
use eolib::protocol::r#pub::{Ecf, Eif, Enf, Esf};

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("offset {offset:#x}: expected {expected} header, file is only {len} bytes")]
    Truncated {
        offset: usize,
        expected: &'static str,
        len: usize,
    },
    #[error("offset {offset:#x}: expected {expected} header, found {found:?}")]
    BadMagic {
        offset: usize,
        expected: &'static str,
        found: Vec<u8>,
    },
    #[error("offset {offset:#x}: parse failed: {message}")]
    Parse { offset: usize, message: String },
    #[error("serialize failed: {0}")]
    Serialize(String),
}

fn check_magic(bytes: &[u8], expected: &'static str) -> Result<(), FormatError> {
    if bytes.len() < expected.len() {
        return Err(FormatError::Truncated {
            offset: 0,
            expected,
            len: bytes.len(),
        });
    }
    if &bytes[..expected.len()] != expected.as_bytes() {
        return Err(FormatError::BadMagic {
            offset: 0,
            expected,
            found: bytes[..expected.len()].to_vec(),
        });
    }
    Ok(())
}

fn deserialize<T: EoSerialize>(bytes: &[u8], magic: &'static str) -> Result<T, FormatError> {
    check_magic(bytes, magic)?;
    let reader = EoReader::new(bytes.to_vec().into());
    T::deserialize(&reader).map_err(|error| FormatError::Parse {
        offset: 0,
        message: error.to_string(),
    })
}

fn serialize<T: EoSerialize>(value: &T) -> Result<Vec<u8>, FormatError> {
    let mut writer = EoWriter::new();
    value
        .serialize(&mut writer)
        .map_err(|error| FormatError::Serialize(error.to_string()))?;
    Ok(writer.to_byte_array().to_vec())
}

pub fn parse_eif(bytes: &[u8]) -> Result<Eif, FormatError> {
    deserialize(bytes, "EIF")
}

pub fn serialize_eif(value: &Eif) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}

pub fn parse_enf(bytes: &[u8]) -> Result<Enf, FormatError> {
    deserialize(bytes, "ENF")
}

pub fn serialize_enf(value: &Enf) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}

pub fn parse_esf(bytes: &[u8]) -> Result<Esf, FormatError> {
    deserialize(bytes, "ESF")
}

pub fn serialize_esf(value: &Esf) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}

pub fn parse_ecf(bytes: &[u8]) -> Result<Ecf, FormatError> {
    deserialize(bytes, "ECF")
}

pub fn serialize_ecf(value: &Ecf) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}

pub fn parse_shop_file(bytes: &[u8]) -> Result<ShopFile, FormatError> {
    deserialize(bytes, "ESF")
}

pub fn serialize_shop_file(value: &ShopFile) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}

pub fn parse_skill_master_file(bytes: &[u8]) -> Result<SkillMasterFile, FormatError> {
    deserialize(bytes, "EMF")
}

pub fn serialize_skill_master_file(value: &SkillMasterFile) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}

pub fn parse_drop_file(bytes: &[u8]) -> Result<DropFile, FormatError> {
    deserialize(bytes, "EDF")
}

pub fn serialize_drop_file(value: &DropFile) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}

pub fn parse_inn_file(bytes: &[u8]) -> Result<InnFile, FormatError> {
    deserialize(bytes, "EID")
}

pub fn serialize_inn_file(value: &InnFile) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}

pub fn parse_talk_file(bytes: &[u8]) -> Result<TalkFile, FormatError> {
    deserialize(bytes, "ETF")
}

pub fn serialize_talk_file(value: &TalkFile) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}

pub fn parse_map(bytes: &[u8]) -> Result<Emf, FormatError> {
    deserialize(bytes, "EMF")
}

pub fn serialize_map(value: &Emf) -> Result<Vec<u8>, FormatError> {
    serialize(value)
}
