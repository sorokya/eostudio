//! Endless Map File (`.emf`) reader and writer.
//!
//! Layout sources:
//! - eo-verity server/src/game/Mapcontrol.cpp:874-1045 (header, NPC spawns,
//!   legacy door keys, chests/items, tile-spec rows and warp rows)
//! - eolib 3.4.0 `eo-protocol/xml/map/protocol.xml` (the complete layout,
//!   including the 9 graphic layers and signs)
//! - eo-verity client/game-0.3.29k/Packetcontrols.cpp:638-685 and
//!   Mapprotection.cpp:160-182, 438-448 (map-name and sign-text encoding)
//!
//! Only `eolib::data::{EoReader, EoWriter}` is used for EO numbers; the map
//! model and layout are our own (DESIGN.md D4).

use std::fmt;

use crate::codec;
use eostudio_core::map_model::MapDocument;
use eostudio_core::schema::{Encoding, ScalarEncoding, Schema, TextLength, presets};
use eostudio_core::schema_edit::{entity_field_is_stored, layer_is_stored};

use crate::loss::{LossAction, LossEntry, LossReport};

/// The EMF layout name in the maps schema.
pub const EMF_LAYOUT: &str = "emf";

/// A map decode/encode error with the source file (when known), byte offset
/// and field/layout context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmfError {
    pub file: Option<String>,
    pub offset: usize,
    pub context: String,
    pub message: String,
}

impl EmfError {
    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn file(&self) -> Option<&str> {
        self.file.as_deref()
    }

    fn from_codec(file: &str, error: codec::CodecError) -> Self {
        Self {
            file: (!file.is_empty()).then(|| file.to_owned()),
            offset: error.offset,
            context: error.field,
            message: error.kind.to_string(),
        }
    }
}

impl fmt::Display for EmfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(file) = &self.file {
            write!(f, "{file}: ")?;
        }
        write!(f, "offset {:#x}", self.offset)?;
        if !self.context.is_empty() {
            write!(f, " ({})", self.context)?;
        }
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for EmfError {}

pub fn decode_map(
    schema: &Schema,
    layout_name: &str,
    file: &str,
    bytes: &[u8],
) -> Result<MapDocument, EmfError> {
    let (_header, record) = codec::decode_single(schema, layout_name, bytes)
        .map_err(|error| EmfError::from_codec(file, error))?;
    Ok(MapDocument::from_record(schema, &record))
}

/// Adds one loss entry for every map picture layer, tile-type grid or object
/// layer (and object field) that is not bound in the map file layout. These
/// are the schema editor's "Not exported" settings.
pub fn report_unstored_map_data(
    project: &eostudio_core::project::Project,
    losses: &mut LossReport,
) {
    if project.map_documents.is_empty() {
        return;
    }
    let Some(schema) = project.schema("maps") else {
        return;
    };
    let Some(map) = schema.map.as_ref() else {
        return;
    };
    let format = schema
        .layouts
        .iter()
        .find(|(_, layout)| layout.kind == eostudio_core::schema::LayoutKind::Single)
        .map(|(name, _)| name.as_str())
        .unwrap_or("emf");
    let file = format!("map layout {format}");
    for layer in &map.graphic_layers {
        if !layer_is_stored(schema, &layer.key) {
            losses.push(
                LossEntry::new(
                    "map-layer-not-exported",
                    LossAction::Dropped,
                    file.clone(),
                    "maps",
                    "",
                    &layer.label,
                    format!(
                        "Picture layer \"{}\" is set to Not exported and was left out of the map file.",
                        layer.label
                    ),
                )
                .severity(crate::loss::LossSeverity::Loss),
            );
        }
    }
    for layer in &map.grid_layers {
        if !layer_is_stored(schema, &layer.key) {
            losses.push(
                LossEntry::new(
                    "map-layer-not-exported",
                    LossAction::Dropped,
                    file.clone(),
                    "maps",
                    "",
                    &layer.label,
                    format!(
                        "Tile type layer \"{}\" is set to Not exported and was left out of the map file.",
                        layer.label
                    ),
                )
                .severity(crate::loss::LossSeverity::Loss),
            );
        }
    }
    for layer in &map.entity_layers {
        if !layer_is_stored(schema, &layer.key) {
            losses.push(
                LossEntry::new(
                    "map-layer-not-exported",
                    LossAction::Dropped,
                    file.clone(),
                    "maps",
                    "",
                    &layer.label,
                    format!(
                        "Objects layer \"{}\" is set to Not exported and was left out of the map file.",
                        layer.label
                    ),
                )
                .severity(crate::loss::LossSeverity::Loss),
            );
            continue;
        }
        for field in &layer.fields {
            if !entity_field_is_stored(schema, &layer.key, &field.name) {
                let name = field
                    .hints
                    .label
                    .clone()
                    .unwrap_or_else(|| field.name.clone());
                losses.push(
                    LossEntry::new(
                        "map-field-not-exported",
                        LossAction::Dropped,
                        file.clone(),
                        "maps",
                        "",
                        &name,
                        format!(
                            "Field \"{name}\" of objects layer \"{}\" is set to Not exported and was left out of the map file.",
                            layer.label
                        ),
                    )
                    .severity(crate::loss::LossSeverity::Loss),
                );
            }
        }
    }
}

/// Encodes a generic map document through the schema's EMF layout.
pub fn encode_map(
    schema: &Schema,
    layout_name: &str,
    file: &str,
    map: &MapDocument,
) -> Result<Vec<u8>, EmfError> {
    let record = map.to_record(schema);
    codec::encode_single(schema, layout_name, &codec::Header::default(), &record)
        .map_err(|error| EmfError::from_codec(file, error))
}

/// Normalises the 24-byte map-name field of a whole EMF file: bytes after the
/// name's `0xFF` terminator (legacy map-editor password bytes) are rewritten
/// as `0xFF` in the decoded string, matching what [`encode_map`] writes.
/// Leaves the buffer untouched if it is too short or lacks the `EMF` magic.
///
/// Used by round-trip checks (DESIGN.md §4.6).
pub fn normalize_name_padding(bytes: &mut [u8]) {
    let Some(schema) = presets::load_table(presets::DEFAULT_PRESET, "maps") else {
        return;
    };
    let Some(layout) = schema.layout(EMF_LAYOUT) else {
        return;
    };
    let magic = layout.header.magic.as_deref().unwrap_or("");
    if bytes.len() < magic.len() || &bytes[..magic.len()] != magic.as_bytes() {
        return;
    }
    let mut offset = magic.len();
    for item in &layout.header.fields {
        let mut encoding = &item.encoding;
        while let Encoding::Named {
            encoding: inner, ..
        } = encoding
        {
            encoding = inner;
        }
        if let Encoding::Text {
            length: TextLength::Fixed { length, .. },
            ..
        } = encoding
        {
            let end = offset.saturating_add(*length as usize);
            if end > bytes.len() {
                return;
            }
            let field = &mut bytes[offset..end];
            decode_map_text_in_place(field);
            if let Some(terminator) = field.iter().position(|&byte| byte == 0xFF) {
                field[terminator..].fill(0xFF);
            }
            encode_map_text_in_place(field);
            return;
        }
        match fixed_width(&item.encoding) {
            Some(width) => offset += width,
            None => return,
        }
    }
}

fn fixed_width(encoding: &Encoding) -> Option<usize> {
    match encoding {
        Encoding::Char | Encoding::Byte => Some(1),
        Encoding::Short => Some(2),
        Encoding::Three => Some(3),
        Encoding::Int => Some(4),
        Encoding::Scaled { encoding, .. } => fixed_width(&match encoding {
            ScalarEncoding::Char => Encoding::Char,
            ScalarEncoding::Short => Encoding::Short,
            ScalarEncoding::Three => Encoding::Three,
            ScalarEncoding::Int => Encoding::Int,
            ScalarEncoding::Byte => Encoding::Byte,
        }),
        Encoding::FixedString { length, .. }
        | Encoding::Text {
            length: TextLength::Fixed { length, .. },
            ..
        } => Some(*length as usize),
        Encoding::Named { encoding, .. } => fixed_width(encoding),
        Encoding::Array { count, items } => {
            let count = match count {
                eostudio_core::schema::ArrayCount::Fixed(count)
                | eostudio_core::schema::ArrayCount::FixedPadded(count) => *count,
                eostudio_core::schema::ArrayCount::Length(_) => return None,
            };
            let element_width = if items.len() == 1 {
                fixed_width(&items[0].encoding)?
            } else {
                let mut width = 0usize;
                for item in items {
                    width += fixed_width(&item.encoding)?;
                }
                width
            };
            (count as usize).checked_mul(element_width)
        }
        Encoding::Struct { items } => {
            let mut width = 0usize;
            for item in items {
                width += fixed_width(&item.encoding)?;
            }
            Some(width)
        }
        _ => None,
    }
}

fn decode_map_text_in_place(buf: &mut [u8]) {
    // eo-verity client/game-0.3.29k/Packetcontrols.cpp:638-685;
    // eolib 3.4.0 src/data/mod.rs `decode_string`.
    buf.reverse();
    let parity = (buf.len() + 1) % 2;
    for (index, byte) in buf.iter_mut().enumerate() {
        *byte = match (index % 2 != parity, *byte) {
            (true, ch @ 34..=125) => 125 - ch + 34,
            (false, ch @ 34..=79) => 79 - ch + 34,
            (false, ch @ 80..=125) => 125 - ch + 80,
            _ => *byte,
        };
    }
}

fn encode_map_text_in_place(buf: &mut [u8]) {
    let parity = (buf.len() + 1) % 2;
    for (index, byte) in buf.iter_mut().enumerate() {
        *byte = match (index % 2 != parity, *byte) {
            (true, ch @ 34..=125) => 125 - ch + 34,
            (false, ch @ 34..=79) => 79 - ch + 34,
            (false, ch @ 80..=125) => 125 - ch + 80,
            _ => *byte,
        };
    }
    buf.reverse();
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::map_model::entity_record;
    use eostudio_core::record::Value;
    use std::path::PathBuf;

    const NAME_FIELD_OFFSET: usize = 7;
    const NAME_FIELD_LEN: usize = 24;
    const NAME_FIELD_END: usize = NAME_FIELD_OFFSET + NAME_FIELD_LEN;

    fn maps_schema() -> Schema {
        presets::load_table(presets::DEFAULT_PRESET, "maps").expect("maps schema")
    }

    fn sample_map(schema: &Schema) -> MapDocument {
        let mut document = MapDocument::empty(schema);
        document.header.insert(
            "rid".into(),
            Value::List(vec![Value::Int(4549), Value::Int(44604)]),
        );
        document
            .header
            .insert("name".into(), Value::Str("Test Cove".into()));
        document
            .header
            .insert("type".into(), Value::Enum("normal".into()));
        document
            .header
            .insert("timed_effect".into(), Value::Enum("hp_drain".into()));
        let mut music = eostudio_core::record::Record::new();
        music.insert("id".into(), Value::Int(4));
        music.insert(
            "control".into(),
            Value::Enum("interrupt_if_different_play_repeat".into()),
        );
        document.header.insert("music".into(), Value::Struct(music));
        document
            .header
            .insert("ambient_sound_id".into(), Value::Int(7));
        document.header.insert("width".into(), Value::Int(9));
        document.header.insert("height".into(), Value::Int(8));
        document.header.insert("fill_tile".into(), Value::Int(101));
        document
            .header
            .insert("map_available".into(), Value::Bool(true));
        document
            .header
            .insert("can_scroll".into(), Value::Bool(false));
        document.header.insert("relog_x".into(), Value::Int(3));
        document.header.insert("relog_y".into(), Value::Int(4));
        document
            .header
            .insert("reserved_header_byte".into(), Value::Int(0));

        document
            .entity_layers
            .get_mut("spawns")
            .expect("spawns")
            .push(entity_record(
                schema,
                "spawns",
                &[
                    ("npc", Value::Int(5)),
                    ("x", Value::Int(1)),
                    ("y", Value::Int(2)),
                    ("spawn_type", Value::Enum("normal".into())),
                    ("time", Value::Int(60)),
                    ("amount", Value::Int(2)),
                ],
            ));

        document
            .entity_layers
            .get_mut("doors")
            .expect("doors")
            .push(entity_record(
                schema,
                "doors",
                &[
                    ("x", Value::Int(3)),
                    ("y", Value::Int(4)),
                    ("key", Value::Int(123)),
                ],
            ));

        document
            .entity_layers
            .get_mut("chests")
            .expect("chests")
            .push(entity_record(
                schema,
                "chests",
                &[
                    ("x", Value::Int(5)),
                    ("y", Value::Int(6)),
                    ("key", Value::Int(7)),
                    ("chest_slot", Value::Int(1)),
                    ("item", Value::Int(8)),
                    ("time", Value::Int(9)),
                    ("amount", Value::Int(1000)),
                ],
            ));
        let specs = eostudio_core::map_model::spec_grid_def(schema).expect("specs");
        document
            .grid_layers
            .get_mut(&specs.key)
            .expect("specs")
            .rows
            .push(eostudio_core::map_model::GridRow {
                y: 1,
                tiles: vec![
                    eostudio_core::map_model::GridTile {
                        x: 2,
                        value: Value::Enum("chest".into()),
                    },
                    eostudio_core::map_model::GridTile {
                        x: 4,
                        value: Value::Enum("npc_boundary".into()),
                    },
                ],
            });

        let mut to = eostudio_core::record::Record::new();
        to.insert("map".into(), Value::Int(12));
        to.insert("x".into(), Value::Int(4));
        to.insert("y".into(), Value::Int(5));
        document
            .entity_layers
            .get_mut("warps")
            .expect("warps")
            .push(entity_record(
                schema,
                "warps",
                &[
                    ("x", Value::Int(3)),
                    ("y", Value::Int(2)),
                    ("to", Value::Struct(to)),
                    ("level_required", Value::Int(1)),
                    ("door", Value::Int(2)),
                ],
            ));
        for (key, y) in [("ground", 0), ("roof", 5)] {
            document
                .graphic_layers
                .get_mut(key)
                .expect("layer")
                .rows
                .push(eostudio_core::map_model::GraphicRow {
                    y,
                    tiles: vec![
                        eostudio_core::map_model::GraphicTile { x: 0, graphic: 101 },
                        eostudio_core::map_model::GraphicTile {
                            x: 9,
                            graphic: 1234,
                        },
                    ],
                });
        }

        document
            .entity_layers
            .get_mut("signs")
            .expect("signs")
            .push(entity_record(
                schema,
                "signs",
                &[
                    ("x", Value::Int(7)),
                    ("y", Value::Int(8)),
                    ("string_data", Value::Str("TitleBody text".into())),
                    ("title_length", Value::Int(5)),
                ],
            ));
        document
    }

    fn map_files() -> Option<(PathBuf, Vec<PathBuf>)> {
        let Some(server) = eostudio_testdata::server() else {
            eprintln!("skipping: server test data is missing");
            return None;
        };
        let maps = server.join("maps");
        if !maps.is_dir() {
            eprintln!("skipping: server test data has no maps directory");
            return None;
        }
        let mut paths: Vec<PathBuf> = std::fs::read_dir(&maps)
            .expect("read maps directory")
            .map(|entry| entry.expect("maps entry").path())
            .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "emf"))
            .collect();
        paths.sort();
        Some((maps, paths))
    }

    #[test]
    fn hand_built_map_round_trips() {
        let schema = maps_schema();
        let map = sample_map(&schema);
        let encoded = encode_map(&schema, EMF_LAYOUT, "", &map).expect("encode hand-built map");
        assert_eq!(
            encoded,
            encode_map(&schema, EMF_LAYOUT, "", &map).expect("deterministic encode")
        );
        let decoded = decode_map(&schema, EMF_LAYOUT, "", &encoded).expect("decode hand-built map");
        assert_eq!(decoded, map);
        assert_eq!(
            encode_map(&schema, EMF_LAYOUT, "", &decoded).expect("re-encode"),
            encoded
        );
    }

    #[test]
    fn explicit_ground_zero_is_distinct_from_absent_in_emf_roundtrip() {
        let schema = maps_schema();
        let mut map = sample_map(&schema);
        map.graphic_layers
            .get_mut("ground")
            .expect("ground layer")
            .rows
            .iter_mut()
            .find(|row| row.y == 0)
            .expect("ground row")
            .tiles
            .push(eostudio_core::map_model::GraphicTile { x: 2, graphic: 0 });
        let encoded = encode_map(&schema, EMF_LAYOUT, "zero.emf", &map).expect("encode map");
        let decoded = decode_map(&schema, EMF_LAYOUT, "zero.emf", &encoded).expect("decode map");
        assert_eq!(
            eostudio_core::map_model::graphic_cell(&decoded, "ground", 2, 0),
            Some(0),
            "explicit 0 survives EMF decode"
        );
        assert_eq!(
            eostudio_core::map_model::graphic_cell(&decoded, "ground", 3, 0),
            None,
            "an absent ground cell stays absent"
        );
        assert_eq!(
            encode_map(&schema, EMF_LAYOUT, "zero.emf", &decoded).expect("re-encode map"),
            encoded,
            "explicit 0 and absent stay distinct in binary bytes"
        );
    }

    #[test]
    fn normalize_name_padding_ignores_password_bytes() {
        let schema = maps_schema();
        let map = sample_map(&schema);
        let canonical = encode_map(&schema, EMF_LAYOUT, "", &map).expect("encode hand-built map");
        let mut dirty = canonical.clone();
        let mut field = [0u8; NAME_FIELD_LEN];
        field.copy_from_slice(&dirty[NAME_FIELD_OFFSET..NAME_FIELD_END]);
        decode_map_text_in_place(&mut field);
        let terminator = field
            .iter()
            .position(|&byte| byte == 0xFF)
            .expect("padded name has a terminator");
        field[terminator + 1..].fill(b'A');
        encode_map_text_in_place(&mut field);
        dirty[NAME_FIELD_OFFSET..NAME_FIELD_END].copy_from_slice(&field);
        assert_ne!(dirty, canonical);

        let decoded =
            decode_map(&schema, EMF_LAYOUT, "", &dirty).expect("decode dirty name padding");
        assert_eq!(
            eostudio_core::map_model::map_name(&decoded, &schema),
            eostudio_core::map_model::map_name(&map, &schema)
        );
        assert_eq!(
            encode_map(&schema, EMF_LAYOUT, "", &decoded).expect("encode dirty map"),
            canonical
        );

        normalize_name_padding(&mut dirty);
        assert_eq!(dirty, canonical);
    }

    #[test]
    fn every_map_decodes_and_numeric_maps_round_trip() {
        let schema = maps_schema();
        let Some((_maps, paths)) = map_files() else {
            return;
        };
        let mut numeric_decoded = 0usize;
        let mut numeric_identical = 0usize;
        let mut non_numeric_decoded = 0usize;
        let mut non_numeric_paths = Vec::new();

        for path in &paths {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default();
            let numeric = !stem.is_empty() && stem.bytes().all(|byte| byte.is_ascii_digit());
            let bytes = std::fs::read(path).expect("read map file");
            let map = decode_map(&schema, EMF_LAYOUT, "", &bytes)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            let encoded = encode_map(&schema, EMF_LAYOUT, "", &map)
                .unwrap_or_else(|error| panic!("{} encode: {error}", path.display()));
            if numeric {
                numeric_decoded += 1;
                let mut original = bytes.clone();
                normalize_name_padding(&mut original);
                if original == encoded {
                    numeric_identical += 1;
                } else {
                    panic!(
                        "{} does not round-trip after name-padding normalization",
                        path.display()
                    );
                }
            } else {
                non_numeric_decoded += 1;
                non_numeric_paths.push(
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default()
                        .to_owned(),
                );
            }
        }

        println!(
            "EMF maps: {numeric_decoded} numeric decoded, {numeric_identical} byte-identical after name-padding normalization; {non_numeric_decoded} non-numeric variants decoded ({})",
            non_numeric_paths.join(", ")
        );
        assert_eq!(numeric_decoded, 282);
        assert_eq!(numeric_identical, 282);
        assert_eq!(non_numeric_decoded, 7);
    }

    #[test]
    fn every_truncated_prefix_errors_without_panicking() {
        let schema = maps_schema();
        let Some((maps, _paths)) = map_files() else {
            return;
        };
        let sample = maps.join("00002.emf");
        let bytes = std::fs::read(&sample).expect("read sample map");
        assert!(decode_map(&schema, EMF_LAYOUT, "", &bytes).is_ok());
        for end in 0..bytes.len() {
            assert!(
                decode_map(&schema, EMF_LAYOUT, "", &bytes[..end]).is_err(),
                "prefix of {end} bytes unexpectedly decoded"
            );
        }
    }
}
