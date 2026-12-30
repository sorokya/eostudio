//! Vanilla public tables, decoded/encoded through the schema codec, plus the
//! project import/export for a Vanilla server folder (M1.8).
//!
//! All functions take bytes or in-memory file lists and return values: file
//! walking lives in the CLI, keeping this crate wasm-clean (DESIGN.md §3.1).
//!
//! Format references:
//! - eo-verity server/src/game/Itemvalues.cpp:45-110 (EIF)
//! - eo-verity server/src/game/Npcvalues.cpp:32-108, 110-153, 155-199 (ENF, EDF drops, ETF talk)
//! - eo-verity server/src/game/Skillvalues.cpp:25-110 (ESF spells)
//! - eo-verity server/src/game/Classvalues.cpp:27-96 (ECF)
//! - eo-verity server/src/game/Shopvalues.cpp:23-80 (ESF shops)
//! - eo-verity server/src/game/Learnvalues.cpp:27-81 (EMF skill masters)
//! - eo-verity server/src/game/Innvalues.cpp:31-86 (EID)
//! - eo-verity docs/server/EOSERV_IMPORT.md §4.2 (part sizes 900/250)
//! - eolib 3.4.0 eo-protocol/xml/pub/protocol.xml, xml/pub/server/protocol.xml

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::idlock::IdLock;
use eostudio_core::keys::{Key, KeyAllocator};
use eostudio_core::map_model::MapDocument;
use eostudio_core::project::{
    BinaryFileMeta, Project, QuestDialect, QuestSource, content_hash, derive_checksum,
};
use eostudio_core::record::{
    Record, RefValue, Value, default_record, ids_to_refs, record_from_toml_table,
    record_to_toml_table, refs_to_ids,
};
use eostudio_core::schema::presets;
use eostudio_core::schema::{HeaderRole, Role, ScalarEncoding, Schema};
use eostudio_core::text::{decode_cp1252, encode_cp1252};
use thiserror::Error;

use crate::ConflictPolicy;
use crate::codec::{self, CodecError, Header};
use crate::conflict::seed_lock;
use crate::emf::{EMF_LAYOUT, EmfError, decode_map, encode_map};

/// Preset used for the 0.0.28 Vanilla round-trip/survey.
pub const DEFAULT_PRESET: &str = "0.0.28";
/// The Vanilla pub layout name in every preset.
pub const VANILLA_LAYOUT: &str = "vanilla";

/// One in-memory file with a forward-slash relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VanillaFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A dangling numeric reference found while importing.
pub use eostudio_core::link::DanglingRef;

/// What an import did (M1.8).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Record counts per schema table, plus `maps` and `quests`.
    pub counts: BTreeMap<String, usize>,
    pub dangling_refs: Vec<DanglingRef>,
    /// Original relative paths of files kept in `passthrough/` (stored under
    /// `passthrough/server/` or `passthrough/client/` in the project).
    pub passthrough: Vec<String>,
    pub warnings: Vec<String>,
    pub conflicts: crate::ConflictCounts,
    /// What the project-wide linking pass linked and what is still dangling.
    pub link: eostudio_core::link::LinkReport,
}

/// Errors from Vanilla import/export.
#[derive(Debug, Error)]
pub enum VanillaError {
    #[error("{path}: {source}")]
    Codec {
        path: String,
        #[source]
        source: CodecError,
    },
    #[error("{path}: {source}")]
    Emf {
        path: String,
        #[source]
        source: EmfError,
    },
    #[error("{path}: {source}")]
    Ref {
        path: String,
        #[source]
        source: eostudio_core::record::RefError,
    },
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("schema table `{table}` is missing from the project")]
    MissingSchema { table: String },
    #[error("missing `name` field in {table} record")]
    MissingName { table: String },
    #[error("{table}: duplicate id {id}")]
    DuplicateId { table: String, id: u32 },
}

fn invalid(path: impl Into<String>, message: impl Into<String>) -> VanillaError {
    VanillaError::Invalid {
        path: path.into(),
        message: message.into(),
    }
}

/// Maps a Vanilla pub path (`pub/dat001.eif`, ...) to its schema table.
///
/// File names are matched without regard to ASCII case.
pub fn table_for_path(path: &str) -> Option<&'static str> {
    let normalized = path.replace('\\', "/");
    let lower = normalized
        .rsplit('/')
        .next()
        .unwrap_or(&normalized)
        .to_ascii_lowercase();
    let name = lower.as_str();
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

// ---------------------------------------------------------------------------
// Table and path classification
// ---------------------------------------------------------------------------

fn fallback_prefix(table: &str) -> &'static str {
    match table {
        "items" => "item",
        "npcs" => "npc",
        "spells" => "spell",
        "classes" => "class",
        "shops" => "shop",
        "skill_masters" => "skill_master",
        "inns" => "inn",
        "maps" => "map",
        "quests" => "quest",
        _ => "record",
    }
}

fn split_format(table: &str) -> Option<(&'static str, &'static str, usize)> {
    match table {
        "items" => Some(("dat", "eif", 900)),
        "npcs" => Some(("dtn", "enf", 900)),
        "spells" => Some(("dsl", "esf", 900)),
        "classes" => Some(("dat", "ecf", 250)),
        _ => None,
    }
}

fn fixed_pub_path(table: &str) -> Option<&'static str> {
    match table {
        "shops" => Some("pub/dts001.esf"),
        "skill_masters" => Some("pub/dsm001.emf"),
        "drops" => Some("pub/dtd001.edf"),
        "inns" => Some("pub/din001.eid"),
        "talk" => Some("pub/ttd001.etf"),
        _ => None,
    }
}

fn split_pub_path(table: &str, part: u32) -> Option<String> {
    let (prefix, extension, _) = split_format(table)?;
    Some(format!("pub/{prefix}{part:03}.{extension}"))
}

fn classify_pub(path: &str) -> Option<(String, Option<u32>)> {
    let lower = crate::paths::lower_path(path);
    let rest = lower.strip_prefix("pub/")?;
    if rest.contains('/') {
        return None;
    }
    let table = table_for_path(rest)?;
    let part = split_format(table).and_then(|(prefix, extension, _)| {
        let digits = rest.strip_prefix(prefix)?.strip_suffix(extension)?;
        digits.parse::<u32>().ok()
    });
    Some((table.to_owned(), part))
}

fn classify_map(path: &str) -> Option<(u32, String)> {
    let lower = crate::paths::lower_path(path);
    let rest = lower.strip_prefix("maps/")?;
    if rest.contains('/') {
        return None;
    }
    let stem = rest.strip_suffix(".emf")?;
    if stem.is_empty() || !stem.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let id = stem.parse::<u32>().ok()?;
    Some((id, stem.to_owned()))
}

fn classify_quest(path: &str) -> Option<(u32, String)> {
    let lower = crate::paths::lower_path(path);
    let rest = lower.strip_prefix("quests/")?;
    if rest.contains('/') {
        return None;
    }
    let stem = rest.strip_suffix(".txt")?;
    if stem.is_empty() || !stem.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let id = stem.parse::<u32>().ok()?;
    Some((id, stem.to_owned()))
}

/// Whether `path` is one of the Vanilla server data files the importer reads.
///
/// Matching ignores ASCII case of folders, file names and extensions.
pub fn recognizes_data(path: &str) -> bool {
    classify_pub(path).is_some() || classify_map(path).is_some() || classify_quest(path).is_some()
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct RawPart {
    path: String,
    header: Header,
    records: Vec<Record>,
    /// Content hash of the original decoded records, including any trailing
    /// `eof` record that import drops from `records`.
    content_hash: String,
}

fn bodies_hash(schema: &Schema, records: &[Record]) -> Result<String, CodecError> {
    let mut bodies = Vec::with_capacity(records.len());
    for record in records {
        bodies.push(codec::encode_record(schema, VANILLA_LAYOUT, record)?);
    }
    let chunks: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    Ok(content_hash(&chunks))
}

fn id_to_key_map(lock: &IdLock) -> BTreeMap<(String, u32), Key> {
    let mut map = BTreeMap::new();
    for (table, table_lock) in lock.tables() {
        for (id, key) in table_lock.iter_by_id() {
            map.insert((table.to_owned(), id), key.clone());
        }
    }
    map
}

fn record_int(record: &Record, field: &str) -> Option<i64> {
    match record.get(field) {
        Some(Value::Int(value)) => Some(*value),
        Some(Value::Enum(name)) => name.parse().ok(),
        _ => None,
    }
}

fn record_name(record: &Record) -> &str {
    match record.get("name") {
        Some(Value::Str(name)) => name.as_str(),
        _ => "",
    }
}

/// Whether this table's Vanilla pub files end with an `eof` export record.
pub fn is_eof_pub_table(table: &str) -> bool {
    split_format(table).is_some()
}

/// Drops the final record when its name is exactly `eof`, returning its raw
/// fields as a TOML table. Only a trailing, exact `eof` record is removed.
pub fn drop_trailing_eof(records: &mut Vec<Record>) -> Option<toml::Table> {
    if records
        .last()
        .is_some_and(|record| record_name(record) == "eof")
    {
        records.pop().map(|record| record_to_toml_table(&record))
    } else {
        None
    }
}

/// Imports a Vanilla server folder into an existing project, skipping records
/// and files that already exist (the default conflict policy).
pub fn import(files: &[VanillaFile], project: &mut Project) -> Result<ImportReport, VanillaError> {
    import_with_policy(files, project, ConflictPolicy::Skip)
}

/// Imports a Vanilla server folder (in-memory file list) into an existing
/// project created from a schema preset, applying `policy` per record key and
/// per file.
pub fn import_with_policy(
    files: &[VanillaFile],
    project: &mut Project,
    policy: ConflictPolicy,
) -> Result<ImportReport, VanillaError> {
    import_with_policy_mode(files, project, policy, true)
}

/// Like [`import_with_policy`] but without the project-wide link pass when
/// `link` is false (used by selective import, which links once at the end).
pub(crate) fn import_with_policy_mode(
    files: &[VanillaFile],
    project: &mut Project,
    policy: ConflictPolicy,
    link: bool,
) -> Result<ImportReport, VanillaError> {
    let schemas: Vec<Schema> = project.schemas.values().cloned().collect();
    let mut report = ImportReport::default();
    for schema in &schemas {
        report.counts.insert(schema.table.clone(), 0);
    }
    report.counts.insert("maps".to_owned(), 0);
    report.counts.insert("quests".to_owned(), 0);

    let mut normalized: Vec<(String, Vec<u8>)> = files
        .iter()
        .map(|file| (file.path.replace('\\', "/"), file.bytes.clone()))
        .collect();
    normalized.sort_by(|left, right| left.0.cmp(&right.0));

    let mut pub_parts: BTreeMap<String, Vec<(u32, RawPart)>> = BTreeMap::new();
    let mut raw_maps: Vec<(u32, String, MapDocument)> = Vec::new();
    let mut raw_quests: Vec<(u32, String, Vec<u8>)> = Vec::new();
    let mut map_source_paths: BTreeMap<u32, String> = BTreeMap::new();
    let mut quest_source_paths: BTreeMap<u32, String> = BTreeMap::new();
    let mut passthrough: Vec<(String, Vec<u8>)> = Vec::new();

    let mut seen_paths: BTreeMap<String, String> = BTreeMap::new();
    for (source_path, _) in &normalized {
        if classify_pub(source_path).is_none()
            && classify_map(source_path).is_none()
            && classify_quest(source_path).is_none()
        {
            continue;
        }
        if let Err((first, second)) = crate::paths::claim_source_path(&mut seen_paths, source_path)
        {
            return Err(invalid(
                &second,
                crate::paths::case_conflict_message(&first, &second),
            ));
        }
    }
    for (source_path, bytes) in normalized {
        if let Some((table, part)) = classify_pub(&source_path) {
            let path = if split_format(&table).is_some() {
                split_pub_path(&table, part.unwrap_or(1))
                    .unwrap_or_else(|| crate::paths::lower_path(&source_path))
            } else {
                fixed_pub_path(&table)
                    .map(str::to_owned)
                    .unwrap_or_else(|| crate::paths::lower_path(&source_path))
            };
            let schema = project
                .schema(&table)
                .ok_or_else(|| VanillaError::MissingSchema {
                    table: table.clone(),
                })?;
            let (header, records) =
                codec::decode(schema, VANILLA_LAYOUT, &bytes).map_err(|source| {
                    VanillaError::Codec {
                        path: source_path.clone(),
                        source,
                    }
                })?;
            let content_hash =
                bodies_hash(schema, &records).map_err(|source| VanillaError::Codec {
                    path: source_path.clone(),
                    source,
                })?;
            // Validate the part size of split tables for diagnostics.
            let part_number = part.unwrap_or(1);
            pub_parts.entry(table).or_default().push((
                part_number,
                RawPart {
                    path,
                    header,
                    records,
                    content_hash,
                },
            ));
        } else if let Some((id, _stem)) = classify_map(&source_path) {
            if let Some(first) = map_source_paths.get(&id) {
                return Err(invalid(
                    &source_path,
                    format!(
                        "duplicate map id {id}; both `{first}` and `{source_path}` are the same map"
                    ),
                ));
            }
            map_source_paths.insert(id, source_path.clone());
            let schema = project
                .schema("maps")
                .ok_or_else(|| VanillaError::MissingSchema {
                    table: "maps".to_owned(),
                })?;
            let map = decode_map(schema, EMF_LAYOUT, &source_path, &bytes).map_err(|source| {
                VanillaError::Emf {
                    path: source_path.clone(),
                    source,
                }
            })?;
            raw_maps.push((id, source_path, map));
        } else if let Some((id, _stem)) = classify_quest(&source_path) {
            if let Some(first) = quest_source_paths.get(&id) {
                return Err(invalid(
                    &source_path,
                    format!(
                        "duplicate quest id {id}; both `{first}` and `{source_path}` are the same quest"
                    ),
                ));
            }
            quest_source_paths.insert(id, source_path.clone());
            raw_quests.push((id, source_path, bytes));
        } else {
            passthrough.push((source_path, bytes));
        }
    }

    // Allocate keys for non-attached tables, in schema order.
    struct PendingTable {
        table: String,
        entries: Vec<(Key, Record)>,
    }
    let mut pending_tables: Vec<PendingTable> = Vec::new();
    let mut manifest_entries: BTreeMap<String, BinaryFileMeta> = BTreeMap::new();

    for schema in &schemas {
        if schema.attach_to.is_some() {
            continue;
        }
        let table = schema.table.clone();
        let Some(mut parts) = pub_parts.remove(&table) else {
            continue;
        };
        parts.sort_by_key(|(part, _)| *part);
        // The trailing `eof` record is an export artifact, not data:
        // etheos eodata.cpp:121-124, 219-222, 322-325, 403-406 pops the last
        // record when its name is `eof`; reoserv appends it on save
        // (reoserv src/utils/load_item_file.rs:80-85 and the NPC/spell/class
        // loaders). Drop it only when it is the final record and named exactly
        // `eof`, keeping its fields in the manifest pub metadata.
        let mut eof_meta: Option<toml::Table> = None;
        if split_format(&table).is_some()
            && let Some((_, last)) = parts.last_mut()
            && let Some(last_record) = last.records.last()
            && record_name(last_record) == "eof"
            && let Some(record) = last.records.pop()
        {
            eof_meta = Some(record_to_toml_table(&record));
        }
        let mut combined = Vec::new();
        for (_, part) in &parts {
            combined.extend(part.records.iter().cloned());
        }
        let existing_keys: Vec<Key> = project
            .tables
            .get(&table)
            .map(|records| records.keys().cloned().collect())
            .unwrap_or_default();
        let existing_set: BTreeSet<Key> = existing_keys.iter().cloned().collect();
        let mut allocator = KeyAllocator::new(existing_keys);
        let id_field = schema.id_field().map(|field| field.name.clone());
        let mut entries: Vec<(Key, Record)> = Vec::with_capacity(combined.len());
        let mut source_keys: Vec<Key> = Vec::with_capacity(combined.len());
        let mut source_ids: Vec<u32> = Vec::with_capacity(combined.len());
        let mut duplicate_ids: BTreeSet<u32> = BTreeSet::new();
        let mut lock_seeds: Vec<(Key, u32)> = Vec::new();

        for (index, record) in combined.iter().enumerate() {
            // Shops, skill masters and inns are identified by their behaviour
            // id field, not by position (eo-verity
            // server/src/game/{Shopvalues,Learnvalues,Innvalues}.cpp).
            let id = match &id_field {
                Some(field) => {
                    let raw = record_int(record, field).ok_or_else(|| {
                        invalid(
                            &table,
                            format!("record {index} has no numeric `id` field `{field}`"),
                        )
                    })?;
                    if raw <= 0 || raw > i64::from(u32::MAX) {
                        return Err(invalid(
                            &table,
                            format!("record {index} has invalid id {raw}"),
                        ));
                    }
                    raw as u32
                }
                None => (index as u32) + 1,
            };
            if !duplicate_ids.insert(id) {
                return Err(VanillaError::DuplicateId {
                    table: table.clone(),
                    id,
                });
            }
            let name = record_name(record);
            let base = KeyAllocator::base_key(name, fallback_prefix(&table), id);
            let exists = existing_set.contains(&base);
            let key = if exists {
                if !report.conflicts.decide(true, policy) {
                    source_keys.push(base);
                    source_ids.push(id);
                    continue;
                }
                base
            } else {
                report.conflicts.decide(false, policy);
                allocator.allocate(name, fallback_prefix(&table), id)
            };
            source_keys.push(key.clone());
            source_ids.push(id);
            entries.push((key.clone(), record.clone()));
            lock_seeds.push((key, id));
        }

        // Seed the id lock with the source ids of applied records.
        for (key, id) in &lock_seeds {
            seed_lock(&mut project.lock, &table, key, *id)
                .map_err(|error| invalid(&table, error))?;
        }

        // Record manifest metadata per source part. The first part's record
        // count is not stored in the meta (codec recomputes it).
        let total = combined.len();
        if let Some((_, first)) = parts.first() {
            let _ = first;
        }
        // Re-split the combined key list across the source part record counts.
        let mut key_offset = 0usize;
        let part_count = parts.len();
        for (part_index, (_, part)) in parts.iter().enumerate() {
            let hash = part.content_hash.clone();
            let part_keys = source_keys[key_offset..key_offset + part.records.len()].to_vec();
            let order = if id_field.is_some() {
                let mut id_order: Vec<Key> = source_keys
                    .iter()
                    .zip(source_ids.iter())
                    .filter(|(key, _)| part_keys.contains(key))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|(key, _)| key.clone())
                    .collect();
                id_order.sort_by_key(|key| {
                    source_keys
                        .iter()
                        .zip(source_ids.iter())
                        .find(|(candidate, _)| *candidate == key)
                        .map_or(u32::MAX, |(_, id)| *id)
                });
                if part_keys == id_order {
                    None
                } else {
                    Some(part_keys)
                }
            } else {
                None
            };
            manifest_entries.insert(
                part.path.clone(),
                BinaryFileMeta {
                    checksums: part.header.checksums.clone(),
                    version: part.header.version,
                    content_hash: hash,
                    order,
                    eof: if part_index + 1 == part_count {
                        eof_meta.clone()
                    } else {
                        None
                    },
                },
            );
            key_offset += part.records.len();
        }
        let _ = total;
        report.counts.insert(table.clone(), entries.len());
        pending_tables.push(PendingTable { table, entries });
    }

    // Maps: keys from the map name slug, fallback map_NNNNN; id from filename.
    raw_maps.sort_by(|left, right| (left.0, &left.1).cmp(&(right.0, &right.1)));
    let existing_map_keys: Vec<Key> = project.map_documents.keys().cloned().collect();
    let existing_map_set: BTreeSet<Key> = existing_map_keys.iter().cloned().collect();
    let mut map_allocator = KeyAllocator::new(existing_map_keys);
    let map_schema =
        project
            .schema("maps")
            .cloned()
            .ok_or_else(|| VanillaError::MissingSchema {
                table: "maps".to_owned(),
            })?;
    let mut pending_maps: Vec<(Key, MapDocument)> = Vec::with_capacity(raw_maps.len());
    for (id, _path, map) in raw_maps {
        let name = document_name(&map, &map_schema);
        let base = KeyAllocator::base_key(&name, fallback_prefix("maps"), id);
        let exists = existing_map_set.contains(&base);
        let key = if exists {
            if !report.conflicts.decide(true, policy) {
                continue;
            }
            base
        } else {
            report.conflicts.decide(false, policy);
            map_allocator.allocate(&name, fallback_prefix("maps"), id)
        };
        seed_lock(&mut project.lock, "maps", &key, id).map_err(|error| invalid("maps", error))?;
        pending_maps.push((key, map));
    }
    report.counts.insert("maps".to_owned(), pending_maps.len());

    // Quests: key from the number in quests/NNNNN.txt, stored verbatim.
    raw_quests.sort_by(|left, right| (left.0, &left.1).cmp(&(right.0, &right.1)));
    let existing_quest_keys: Vec<Key> = project.quests.keys().cloned().collect();
    let existing_quest_set: BTreeSet<Key> = existing_quest_keys.iter().cloned().collect();
    let mut quest_allocator = KeyAllocator::new(existing_quest_keys);
    let mut pending_quests: Vec<(Key, Vec<u8>)> = Vec::with_capacity(raw_quests.len());
    for (id, path, bytes) in raw_quests {
        let base = KeyAllocator::base_key("", fallback_prefix("quests"), id);
        let exists = existing_quest_set.contains(&base);
        let key = if exists {
            if !report.conflicts.decide(true, policy) {
                continue;
            }
            base
        } else {
            report.conflicts.decide(false, policy);
            quest_allocator.allocate("", fallback_prefix("quests"), id)
        };
        seed_lock(&mut project.lock, "quests", &key, id).map_err(|error| invalid(&path, error))?;
        pending_quests.push((key, bytes));
    }
    report
        .counts
        .insert("quests".to_owned(), pending_quests.len());

    let id_to_key = id_to_key_map(&project.lock);
    let lookup_to_key =
        |table: &str, id: u32| -> Option<Key> { id_to_key.get(&(table.to_owned(), id)).cloned() };

    // Convert records' numeric refs to keys and insert them.
    for pending in pending_tables {
        let schema =
            project
                .schema(&pending.table)
                .cloned()
                .ok_or_else(|| VanillaError::MissingSchema {
                    table: pending.table.clone(),
                })?;
        for (key, raw) in pending.entries {
            let record = ids_to_refs(&raw, &schema, &lookup_to_key);
            let linked_during_import = record != raw;
            project.insert_record(&pending.table, key.clone(), record);
            if linked_during_import && !matches!(pending.table.as_str(), "maps" | "npcs" | "items")
            {
                report
                    .link
                    .mark_linked_record(project, &pending.table, key.as_str());
            }
        }
    }

    // Attached tables (drops, talk): attach to the owning NPC, or keep a
    // record standalone and report it when the owner is missing.
    for schema in &schemas {
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        let table = schema.table.clone();
        let owner_table = attachment.table.clone();
        let owner_field = attachment.owner_field.clone();
        let Some(mut parts) = pub_parts.remove(&table) else {
            continue;
        };
        parts.sort_by_key(|(part, _)| *part);
        let mut combined = Vec::new();
        for (_, part) in &parts {
            combined.extend(part.records.iter().cloned());
        }
        let existing_orphans: Vec<Key> = project
            .tables
            .get(&table)
            .map(|records| records.keys().cloned().collect())
            .unwrap_or_default();
        let existing_orphan_set: BTreeSet<Key> = existing_orphans.iter().cloned().collect();
        let mut orphan_allocator = KeyAllocator::new(existing_orphans);

        // Compute source order keys (owner key or standalone key per record)
        // while attaching.
        let mut order_keys: Vec<Key> = Vec::with_capacity(combined.len());
        let mut source_owner_ids: Vec<u32> = Vec::with_capacity(combined.len());
        let mut attached_add: BTreeMap<Key, Vec<Record>> = BTreeMap::new();
        let mut attached_overwrite: BTreeMap<Key, Vec<Record>> = BTreeMap::new();
        let mut standalone: Vec<(Key, Record)> = Vec::new();
        for (index, raw) in combined.iter().enumerate() {
            let owner_id = record_int(raw, &owner_field)
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| {
                    invalid(
                        &table,
                        format!("record {index} has no numeric owner field `{owner_field}`"),
                    )
                })?;
            let owner_key = id_to_key.get(&(owner_table.clone(), owner_id)).cloned();
            source_owner_ids.push(owner_id);
            let converted = ids_to_refs(raw, schema, &lookup_to_key);
            if let Some(owner_key) = owner_key
                && project
                    .tables
                    .get(&owner_table)
                    .is_some_and(|records| records.contains_key(&owner_key))
            {
                let existing_attached = project
                    .attached
                    .get(&table)
                    .and_then(|owners| owners.get(&owner_key))
                    .is_some_and(|records| !records.is_empty());
                order_keys.push(owner_key.clone());
                if existing_attached {
                    if !report.conflicts.decide(true, policy) {
                        continue;
                    }
                    attached_overwrite
                        .entry(owner_key)
                        .or_default()
                        .push(converted);
                } else {
                    report.conflicts.decide(false, policy);
                    attached_add.entry(owner_key).or_default().push(converted);
                }
            } else {
                let base = KeyAllocator::base_key("", fallback_prefix(&owner_table), owner_id);
                let exists = existing_orphan_set.contains(&base);
                let key = if exists {
                    if !report.conflicts.decide(true, policy) {
                        order_keys.push(base);
                        continue;
                    }
                    base
                } else {
                    report.conflicts.decide(false, policy);
                    orphan_allocator.allocate("", fallback_prefix(&owner_table), owner_id)
                };
                report.warnings.push(format!(
                    "{table} record {index} belongs to missing {owner_table} id {owner_id}; kept standalone as `{key}`"
                ));
                order_keys.push(key.clone());
                standalone.push((key, converted));
            }
        }

        // Manifest metadata with minimal order override.
        let mut key_offset = 0usize;
        for (_, part) in &parts {
            let hash = part.content_hash.clone();
            let part_keys = order_keys[key_offset..key_offset + part.records.len()].to_vec();
            let part_owner_ids = &source_owner_ids[key_offset..key_offset + part.records.len()];
            let mut expected_indices: Vec<usize> = (0..part_keys.len()).collect();
            expected_indices.sort_by_key(|index| part_owner_ids[*index]);
            let expected: Vec<Key> = expected_indices
                .iter()
                .map(|index| part_keys[*index].clone())
                .collect();
            let order = if part_keys == expected {
                None
            } else {
                Some(part_keys)
            };
            manifest_entries.insert(
                part.path.clone(),
                BinaryFileMeta {
                    checksums: part.header.checksums.clone(),
                    version: part.header.version,
                    content_hash: hash,
                    order,
                    eof: None,
                },
            );
            key_offset += part.records.len();
        }
        report.counts.insert(
            table.clone(),
            attached_add.values().map(Vec::len).sum::<usize>()
                + attached_overwrite.values().map(Vec::len).sum::<usize>()
                + standalone.len(),
        );

        for (owner_key, records) in attached_overwrite {
            project.set_attached(&table, &owner_key, records);
        }
        for (owner_key, records) in attached_add {
            for record in records {
                project.push_attached(&table, &owner_key, record);
            }
        }
        for (key, record) in standalone {
            project.insert_record(&table, key, record);
        }
    }

    // Convert and insert maps.
    let maps_schema =
        project
            .schema("maps")
            .cloned()
            .ok_or_else(|| VanillaError::MissingSchema {
                table: "maps".to_owned(),
            })?;
    for (key, raw_map) in pending_maps {
        let map = raw_map.ids_to_refs(&maps_schema, &lookup_to_key);
        project.insert_map_document(key, map);
    }

    // Insert quests, converting typed numeric arguments to symbolic references
    // wherever the catalogue knows the argument type and the id resolves in the
    // project (DESIGN.md §4.4). Raw numbers that do not resolve stay as written.
    for (key, bytes) in pending_quests {
        let source = QuestSource {
            dialect: QuestDialect::Original,
            text: decode_cp1252(&bytes),
        };
        let linked = eostudio_core::quest::convert_quest_source_for_import(&source, project);
        let changed = linked.text != source.text;
        project.insert_quest(key.clone(), linked);
        if changed {
            report
                .link
                .mark_linked_record(project, "quests", key.as_str());
        }
    }

    // Passthrough files are scoped under passthrough/server/ in the project.
    for (path, bytes) in passthrough {
        let relative = format!("server/{path}");
        let exists = project.passthrough.contains_key(&relative);
        if !report.conflicts.decide(exists, policy) {
            continue;
        }
        report.passthrough.push(path.clone());
        project.insert_passthrough(relative, bytes);
    }

    // Manifest entries and lock are dirty after import.
    for (path, meta) in manifest_entries {
        let exists = project.manifest.files.contains_key(&path);
        if !report.conflicts.decide(exists, policy) {
            continue;
        }
        project.manifest.files.insert(path, meta);
    }
    project.mark_manifest_dirty();
    project.mark_lock_dirty();
    if link {
        let link = eostudio_core::link::link_project(project);
        report.dangling_refs = link.dangling_refs.clone();
        report.warnings.extend(link.dangling_warnings.clone());
        report.link = link;
    }
    Ok(report)
}

fn document_name(map: &MapDocument, schema: &Schema) -> String {
    if let Some(field) = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .or_else(|| schema.field("name"))
        && let Some(Value::Str(name)) = map.header.get(&field.name)
    {
        return name.clone();
    }
    String::new()
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

fn locked_order_keys(project: &Project, table: &str, manifest_path: Option<&str>) -> Vec<Key> {
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    let table_lock = project.lock.table(table);
    let existing: BTreeSet<Key> = records.keys().cloned().collect();
    let order = manifest_path
        .and_then(|path| project.manifest.files.get(path))
        .and_then(|meta| meta.order.as_ref());
    let mut result: Vec<Key> = Vec::with_capacity(existing.len());
    let mut seen: BTreeSet<Key> = BTreeSet::new();
    if let Some(order) = order {
        for key in order {
            if existing.contains(key) && seen.insert(key.clone()) {
                result.push(key.clone());
            }
        }
    }
    let mut rest: Vec<Key> = existing
        .into_iter()
        .filter(|key| !seen.contains(key))
        .collect();
    rest.sort_by_key(|key| {
        (
            table_lock
                .and_then(|lock| lock.id_of(key))
                .unwrap_or(u32::MAX),
            key.clone(),
        )
    });
    result.extend(rest);
    result
}

fn map_keys_in_order(project: &Project) -> Vec<Key> {
    let table_lock = project.lock.table("maps");
    let mut keys: Vec<Key> = project.map_documents.keys().cloned().collect();
    keys.sort_by_key(|key| {
        (
            table_lock
                .and_then(|lock| lock.id_of(key))
                .unwrap_or(u32::MAX),
            key.clone(),
        )
    });
    keys
}

fn quest_keys_in_order(project: &Project) -> Vec<Key> {
    let table_lock = project.lock.table("quests");
    let mut keys: Vec<Key> = project.quests.keys().cloned().collect();
    keys.sort_by_key(|key| {
        (
            table_lock
                .and_then(|lock| lock.id_of(key))
                .unwrap_or(u32::MAX),
            key.clone(),
        )
    });
    keys
}

fn fallback_version_for_table(project: &Project, table: &str) -> Option<i64> {
    project
        .manifest
        .files
        .iter()
        .find(|(path, meta)| {
            meta.version.is_some()
                && classify_pub(path).is_some_and(|(candidate, _)| candidate == table)
        })
        .and_then(|(_, meta)| meta.version)
}

fn eof_from_table(
    schema: &Schema,
    path: &str,
    table: &toml::Table,
) -> Result<Record, VanillaError> {
    record_from_toml_table(table, schema)
        .map_err(|message| invalid(path, format!("invalid `eof` pub metadata: {message}")))
}

fn synthetic_eof(schema: &Schema, path: &str) -> Result<Record, VanillaError> {
    let mut record = default_record(schema);
    let name_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .map(|field| field.name.clone())
        .or_else(|| schema.field("name").map(|field| field.name.clone()));
    if let Some(name) = name_field {
        record.insert(name, Value::Str("eof".to_owned()));
    }
    refs_to_ids(&record, schema, &|_, _| None).map_err(|source| VanillaError::Ref {
        path: path.to_owned(),
        source,
    })
}

/// The trailing `eof` record to append on export. A file whose manifest entry
/// has stored `eof` bytes is restored from them; an imported file without one
/// (legacy 0.0.28 classes) stays without; a new file gets a default record.
fn eof_record_for_path(
    project: &Project,
    schema: &Schema,
    table: &str,
    path: &str,
) -> Result<Option<Record>, VanillaError> {
    if let Some(meta) = project.manifest.files.get(path) {
        return match &meta.eof {
            Some(eof) => Ok(Some(eof_from_table(schema, path, eof)?)),
            None => Ok(None),
        };
    }
    if let Some(eof) = project
        .manifest
        .files
        .iter()
        .filter(|(candidate, _)| {
            classify_pub(candidate).is_some_and(|(candidate_table, _)| candidate_table == table)
        })
        .find_map(|(_, meta)| meta.eof.as_ref())
    {
        return Ok(Some(eof_from_table(schema, path, eof)?));
    }
    Ok(Some(synthetic_eof(schema, path)?))
}

fn encode_pub_file(
    project: &Project,
    schema: &Schema,
    path: &str,
    fallback_version: Option<i64>,
    records: &[Record],
    eof: Option<&Record>,
) -> Result<Vec<u8>, VanillaError> {
    let mut all_records: Vec<Record> =
        Vec::with_capacity(records.len() + usize::from(eof.is_some()));
    all_records.extend_from_slice(records);
    if let Some(eof) = eof {
        all_records.push(eof.clone());
    }
    let mut bodies = Vec::with_capacity(all_records.len());
    for record in &all_records {
        bodies.push(
            codec::encode_record(schema, VANILLA_LAYOUT, record).map_err(|source| {
                VanillaError::Codec {
                    path: path.to_owned(),
                    source,
                }
            })?,
        );
    }
    let chunks: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    let hash = content_hash(&chunks);
    let layout = schema
        .layout(VANILLA_LAYOUT)
        .ok_or_else(|| invalid(path, "schema has no vanilla layout"))?;
    let checksum_encodings: Vec<ScalarEncoding> = layout
        .header
        .items
        .iter()
        .filter(|item| item.role == HeaderRole::Checksum)
        .map(|item| item.encoding)
        .collect();
    let meta = project.manifest.files.get(path);
    let checksums = match meta {
        Some(meta)
            if meta.content_hash == hash && meta.checksums.len() == checksum_encodings.len() =>
        {
            meta.checksums.clone()
        }
        _ => checksum_encodings
            .iter()
            .enumerate()
            .map(|(index, encoding)| derive_checksum(&hash, index, *encoding))
            .collect(),
    };
    let version = meta.and_then(|meta| meta.version).or(fallback_version);
    let header = Header {
        magic: layout.header.magic.clone(),
        checksums,
        record_count: None,
        version,
    };
    codec::encode(schema, VANILLA_LAYOUT, &header, &all_records).map_err(|source| {
        VanillaError::Codec {
            path: path.to_owned(),
            source,
        }
    })
}

fn convert_record_refs(
    project: &Project,
    schema: &Schema,
    table: &str,
    key: &Key,
    record: &Record,
) -> Result<Record, VanillaError> {
    let lookup = |target_table: &str, target_key: &Key| -> Option<u32> {
        project
            .lock
            .table(target_table)
            .and_then(|lock| lock.id_of(target_key))
    };
    refs_to_ids(record, schema, &lookup).map_err(|source| VanillaError::Ref {
        path: format!("{table}[{key}]"),
        source,
    })
}

/// Exports a project as a Vanilla server folder file list.
///
/// Assigns ids through the id lock under the `stable` policy (mutating
/// `project.lock`), fills own-id fields from the lock and builds blank
/// placeholders for gaps in positional tables.
pub fn export(project: &mut Project) -> Result<Vec<VanillaFile>, VanillaError> {
    export_selected(project, None)
}

/// Exports only the client pub tables (items, NPCs, spells, classes) using
/// the same pub code path as [`export`]. Used by the client exporter.
pub fn export_client_pubs(project: &mut Project) -> Result<Vec<VanillaFile>, VanillaError> {
    export_selected(project, Some(&["items", "npcs", "spells", "classes"]))
}

fn export_selected(
    project: &mut Project,
    selected: Option<&[&str]>,
) -> Result<Vec<VanillaFile>, VanillaError> {
    let schemas: Vec<Schema> = project.schemas.values().cloned().collect();
    // 1. Assign ids for every table first, so every reference lookup is final.
    for schema in &schemas {
        if schema.attach_to.is_some() || schema.table == "maps" {
            continue;
        }
        if selected.is_some_and(|tables| !tables.contains(&schema.table.as_str())) {
            continue;
        }
        let table = schema.table.clone();
        let path = if let Some((prefix, extension, _)) = split_format(&table) {
            format!("pub/{prefix}001.{extension}")
        } else {
            fixed_pub_path(&table)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("pub/{table}001"))
        };
        let manifest_path = if schema.id_field().is_some() {
            Some(path.as_str())
        } else {
            None
        };
        let keys = locked_order_keys(project, &table, manifest_path);
        project.lock.assign(&table, &keys);
    }
    if selected.is_none() {
        let map_keys = map_keys_in_order(project);
        project.lock.assign("maps", &map_keys);
        let quest_keys = quest_keys_in_order(project);
        project.lock.assign("quests", &quest_keys);
    }

    let lookup = |target_table: &str, target_key: &Key| -> Option<u32> {
        project
            .lock
            .table(target_table)
            .and_then(|lock| lock.id_of(target_key))
    };

    let mut out: Vec<VanillaFile> = Vec::new();

    // 2. Tables.
    for schema in &schemas {
        let table = schema.table.clone();
        if selected.is_some_and(|tables| !tables.contains(&table.as_str())) {
            continue;
        }
        let Some(_records) = project.tables.get(&table) else {
            // Attached tables are exported below.
            continue;
        };
        if schema.attach_to.is_some() {
            continue;
        }
        if let Some(id_field) = schema.id_field() {
            // Own-id table (shops, skill masters, inns).
            let path = fixed_pub_path(&table)
                .ok_or_else(|| invalid(&table, "no vanilla pub path for table"))?
                .to_owned();
            let order_keys = locked_order_keys(project, &table, Some(&path));
            let mut records = Vec::with_capacity(order_keys.len());
            for key in &order_keys {
                let record = project.tables[&table]
                    .get(key)
                    .ok_or_else(|| invalid(&table, format!("missing record `{key}`")))?;
                let id = project
                    .lock
                    .table(&table)
                    .and_then(|lock| lock.id_of(key))
                    .ok_or_else(|| invalid(&table, format!("no locked id for `{key}`")))?;
                let mut converted = convert_record_refs(project, schema, &table, key, record)?;
                converted.insert(id_field.name.clone(), Value::Int(i64::from(id)));
                records.push(converted);
            }
            let fallback_version = fallback_version_for_table(project, &table);
            let bytes = encode_pub_file(project, schema, &path, fallback_version, &records, None)?;
            out.push(VanillaFile { path, bytes });
        } else {
            // Positional table: ids are 1-based positions, gaps are blanks.
            let table_lock = project.lock.table(&table);
            let max_id = table_lock
                .and_then(|lock| lock.iter_by_id().last().map(|(id, _)| id))
                .unwrap_or(0);
            let mut slots: Vec<Option<Key>> = vec![None; max_id as usize];
            if let Some(lock) = table_lock {
                for (id, key) in lock.iter_by_id() {
                    if id >= 1 {
                        slots[(id - 1) as usize] = Some(key.clone());
                    }
                }
            }
            let mut records = Vec::with_capacity(slots.len());
            for slot in slots {
                match slot {
                    Some(key) => {
                        let record = project.tables[&table]
                            .get(&key)
                            .ok_or_else(|| invalid(&table, format!("missing record `{key}`")))?;
                        records.push(convert_record_refs(project, schema, &table, &key, record)?);
                    }
                    None => {
                        let blank = default_record(schema);
                        records.push(convert_record_refs(
                            project,
                            schema,
                            &table,
                            &Key::new("placeholder").map_err(|error| {
                                invalid(&table, format!("placeholder key: {error}"))
                            })?,
                            &blank,
                        )?);
                    }
                }
            }
            let fallback_version = fallback_version_for_table(project, &table);
            // Original parts: 900 records per part, 250 for classes
            // (eo-verity docs/server/EOSERV_IMPORT.md §4.2).
            if let Some((_prefix, _extension, chunk_size)) = split_format(&table) {
                if records.is_empty() {
                    // Emit a single empty part only when the manifest knew one.
                    if let Some(path) = split_pub_path(&table, 1)
                        && project.manifest.files.contains_key(&path)
                    {
                        let eof = eof_record_for_path(project, schema, &table, &path)?;
                        let bytes = encode_pub_file(
                            project,
                            schema,
                            &path,
                            fallback_version,
                            &[],
                            eof.as_ref(),
                        )?;
                        out.push(VanillaFile { path, bytes });
                    }
                } else {
                    let chunks: Vec<&[Record]> = records.chunks(chunk_size).collect();
                    let chunk_count = chunks.len();
                    for (index, chunk) in chunks.into_iter().enumerate() {
                        let part = (index as u32) + 1;
                        let path = split_pub_path(&table, part)
                            .ok_or_else(|| invalid(&table, "cannot build split pub path"))?;
                        let eof = if index + 1 == chunk_count {
                            eof_record_for_path(project, schema, &table, &path)?
                        } else {
                            None
                        };
                        let bytes = encode_pub_file(
                            project,
                            schema,
                            &path,
                            fallback_version,
                            chunk,
                            eof.as_ref(),
                        )?;
                        out.push(VanillaFile { path, bytes });
                    }
                }
            } else {
                let path = fixed_pub_path(&table)
                    .ok_or_else(|| invalid(&table, "no vanilla pub path for table"))?
                    .to_owned();
                if !records.is_empty() || project.manifest.files.contains_key(&path) {
                    let bytes =
                        encode_pub_file(project, schema, &path, fallback_version, &records, None)?;
                    out.push(VanillaFile { path, bytes });
                }
            }
        }
    }

    // 3. Attached tables (drops, talk).
    if selected.is_none() {
        for schema in &schemas {
            let Some(attachment) = &schema.attach_to else {
                continue;
            };
            let table = schema.table.clone();
            let owner_table = attachment.table.clone();
            let path = fixed_pub_path(&table)
                .ok_or_else(|| invalid(&table, "no vanilla pub path for attached table"))?
                .to_owned();
            let order_override = project
                .manifest
                .files
                .get(&path)
                .and_then(|meta| meta.order.clone());

            struct Group {
                owner_id: u32,
                records: Vec<Record>,
            }
            let mut groups: BTreeMap<Key, Group> = BTreeMap::new();
            if let Some(owners) = project.attached.get(&table) {
                for (owner_key, records) in owners {
                    if records.is_empty() {
                        continue;
                    }
                    let owner_id = project
                        .lock
                        .table(&owner_table)
                        .and_then(|lock| lock.id_of(owner_key))
                        .unwrap_or(0);
                    groups.insert(
                        owner_key.clone(),
                        Group {
                            owner_id,
                            records: records.clone(),
                        },
                    );
                }
            }
            // Standalone/orphan attached records stored in tables[<attached>].
            if let Some(standalone) = project.tables.get(&table) {
                let owner_field = attachment.owner_field.as_str();
                for (key, record) in standalone {
                    let owner_id = match record.get(owner_field) {
                        Some(Value::Ref(RefValue::Dangling(id))) => *id,
                        Some(Value::Ref(RefValue::Key(_))) => 0,
                        Some(Value::Int(value)) => u32::try_from(*value).unwrap_or(0),
                        _ => 0,
                    };
                    groups.insert(
                        key.clone(),
                        Group {
                            owner_id,
                            records: vec![record.clone()],
                        },
                    );
                }
            }
            if groups.is_empty() && !project.manifest.files.contains_key(&path) {
                continue;
            }

            let mut flattened: Vec<(Key, Record)> = Vec::new();
            let mut emitted: BTreeMap<Key, usize> = BTreeMap::new();
            if let Some(order) = order_override {
                for key in &order {
                    if let Some(group) = groups.get(key) {
                        let index = emitted.entry(key.clone()).or_insert(0);
                        if let Some(record) = group.records.get(*index) {
                            *index += 1;
                            flattened.push((key.clone(), record.clone()));
                        }
                    }
                }
            }
            let mut ordered_keys: Vec<Key> = groups.keys().cloned().collect();
            ordered_keys.sort_by_key(|key| {
                let group = &groups[key];
                (group.owner_id, key.clone())
            });
            for key in ordered_keys {
                let group = &groups[&key];
                let start = emitted.get(&key).copied().unwrap_or(0);
                for record in group.records.iter().skip(start) {
                    flattened.push((key.clone(), record.clone()));
                }
            }

            let mut converted = Vec::with_capacity(flattened.len());
            for (group_key, record) in flattened {
                converted.push(convert_record_refs(
                    project, schema, &table, &group_key, &record,
                )?);
            }
            let fallback_version = fallback_version_for_table(project, &table);
            let bytes =
                encode_pub_file(project, schema, &path, fallback_version, &converted, None)?;
            out.push(VanillaFile { path, bytes });
        }
    }

    // 4. Maps.
    if selected.is_none() {
        let map_schema =
            project
                .schema("maps")
                .cloned()
                .ok_or_else(|| VanillaError::MissingSchema {
                    table: "maps".to_owned(),
                })?;
        let map_keys = map_keys_in_order(project);
        for key in map_keys {
            let document = project
                .map_document(&key)
                .cloned()
                .ok_or_else(|| invalid("maps", format!("missing map `{key}`")))?;
            let id = project
                .lock
                .table("maps")
                .and_then(|lock| lock.id_of(&key))
                .ok_or_else(|| invalid("maps", format!("no locked id for `{key}`")))?;
            let raw = document
                .refs_to_ids(&map_schema, &lookup)
                .map_err(|source| VanillaError::Ref {
                    path: format!("maps[{key}]"),
                    source,
                })?;
            let path = format!("maps/{id:05}.emf");
            let bytes = encode_map(&map_schema, EMF_LAYOUT, &path, &raw).map_err(|source| {
                VanillaError::Emf {
                    path: path.clone(),
                    source,
                }
            })?;
            out.push(VanillaFile { path, bytes });
        }

        // 5. Quests.
        let quest_keys = quest_keys_in_order(project);
        for key in quest_keys {
            let source = project
                .quests
                .get(&key)
                .ok_or_else(|| invalid("quests", format!("missing quest `{key}`")))?;
            let id = project
                .lock
                .table("quests")
                .and_then(|lock| lock.id_of(&key))
                .ok_or_else(|| invalid("quests", format!("no locked id for `{key}`")))?;
            let extension = match source.dialect {
                QuestDialect::Original => "txt",
                QuestDialect::EoPlus => "eqf",
            };
            let path = format!("quests/{id:05}.{extension}");
            let text = eostudio_core::quest::export_quest_text(source, project)
                .map_err(|message| invalid(&path, message))?;
            let bytes = encode_cp1252(&text).map_err(|error| VanillaError::Invalid {
                path: path.clone(),
                message: error.to_string(),
            })?;
            out.push(VanillaFile { path, bytes });
        }
    }

    // 6. Passthrough files (server scope only; client files stay in client/).
    if selected.is_none() {
        for (path, bytes) in &project.passthrough {
            if let Some(relative) = path.strip_prefix("server/") {
                out.push(VanillaFile {
                    path: relative.to_owned(),
                    bytes: bytes.clone(),
                });
            }
        }
    }

    out.sort_by(|left, right| left.path.cmp(&right.path));
    project.mark_lock_dirty();
    Ok(out)
}

// Kept for callers that need to know whether a table has an own-id field.
pub fn has_own_id(schema: &Schema) -> bool {
    schema.fields.iter().any(|field| field.role(&Role::Id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Header as CodecHeader;
    use crate::codec::decode as codec_decode;
    use crate::codec::encode as codec_encode;

    fn raw_blank(schema: &Schema) -> Record {
        let blank = default_record(schema);
        refs_to_ids(&blank, schema, &|_, _| None).expect("blank refs to ids")
    }

    #[test]
    fn case_only_duplicate_vanilla_paths_are_rejected_and_uppercase_imports() {
        let schema = presets::load_table("0.3.x", "items").unwrap();
        let mut record = raw_blank(&schema);
        record.insert("name".into(), Value::Str("Case Item".into()));
        let header = CodecHeader {
            magic: Some("EIF".into()),
            checksums: vec![1, 2],
            record_count: None,
            version: Some(0),
        };
        let bytes = codec_encode(&schema, VANILLA_LAYOUT, &header, &[record]).unwrap();

        let mut project = Project::from_preset("0.3.x", "Case").unwrap();
        let error = import(
            &[
                VanillaFile {
                    path: "PUB/DAT001.EIF".into(),
                    bytes: bytes.clone(),
                },
                VanillaFile {
                    path: "pub/dat001.eif".into(),
                    bytes: bytes.clone(),
                },
            ],
            &mut project,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("PUB/DAT001.EIF"), "{error}");
        assert!(error.contains("pub/dat001.eif"), "{error}");
        assert!(error.contains("differ only in case"), "{error}");

        let mut project = Project::from_preset("0.3.x", "Uppercase").unwrap();
        let report = import(
            &[VanillaFile {
                path: "PUB/DAT001.EIF".into(),
                bytes,
            }],
            &mut project,
        )
        .unwrap();
        assert_eq!(report.counts["items"], 1);
        let exported = export(&mut project).unwrap();
        assert!(exported.iter().any(|file| file.path == "pub/dat001.eif"));
        assert!(
            !exported.iter().any(|file| file.path == "PUB/DAT001.EIF"),
            "exports must use the standard file name"
        );
    }

    #[test]
    fn splitting_2000_items_gives_three_parts_and_reassembles() {
        let mut project = Project::from_preset("0.0.28", "Parts").unwrap();
        let schema = project.schema("items").unwrap().clone();
        for index in 1..=2000u32 {
            let key = Key::new(format!("item_{index:05}")).unwrap();
            let mut record = raw_blank(&schema);
            record.insert("name".into(), Value::Str(format!("Item {index}")));
            project.insert_record("items", key.clone(), record);
            project.lock.insert_if_missing("items", key, index).unwrap();
        }
        project.mark_lock_dirty();
        let exported = export(&mut project).unwrap();
        let part_paths: Vec<&str> = exported
            .iter()
            .map(|file| file.path.as_str())
            .filter(|path| path.starts_with("pub/dat"))
            .collect();
        assert_eq!(
            part_paths,
            vec!["pub/dat001.eif", "pub/dat002.eif", "pub/dat003.eif"]
        );

        let mut all_records = Vec::new();
        // The final part also carries the trailing `eof` export record.
        let expected_counts = [900usize, 900, 201];
        for (file, expected) in exported
            .iter()
            .filter(|file| file.path.starts_with("pub/dat"))
            .zip(expected_counts)
        {
            let (_header, records) = codec_decode(&schema, VANILLA_LAYOUT, &file.bytes)
                .unwrap_or_else(|error| panic!("{}: {error}", file.path));
            assert_eq!(records.len(), expected, "{}", file.path);
            all_records.extend(records);
        }
        assert_eq!(all_records.len(), 2001);
        assert_eq!(all_records[0]["name"], Value::Str("Item 1".into()));
        assert_eq!(all_records[1999]["name"], Value::Str("Item 2000".into()));
        assert_eq!(all_records[2000]["name"], Value::Str("eof".into()));

        // Importing the parts again reassembles the same 2000 records.
        let files: Vec<VanillaFile> = exported
            .iter()
            .filter(|file| file.path.starts_with("pub/"))
            .cloned()
            .collect();
        let mut imported = Project::from_preset("0.0.28", "Reimport").unwrap();
        let report = import(&files, &mut imported).unwrap();
        assert_eq!(report.counts["items"], 2000);
        assert_eq!(imported.tables["items"].len(), 2000);
    }

    #[test]
    fn trailing_eof_is_dropped_on_import_stored_in_manifest_and_exported_identically() {
        for preset in ["0.0.28", "0.3.x"] {
            let schema = presets::load_table(preset, "items").unwrap();
            let mut first = raw_blank(&schema);
            first.insert("name".into(), Value::Str("Alpha".into()));
            let mut second = raw_blank(&schema);
            second.insert("name".into(), Value::Str("Beta".into()));
            let mut eof = raw_blank(&schema);
            eof.insert("name".into(), Value::Str("eof".into()));
            eof.insert("graphic_id".into(), Value::Int(7));
            eof.insert("weight".into(), Value::Int(3));
            let source_records = vec![first, second, eof.clone()];
            let header = CodecHeader {
                magic: Some("EIF".into()),
                checksums: vec![101, 202],
                record_count: None,
                version: Some(5),
            };
            let source = codec_encode(&schema, VANILLA_LAYOUT, &header, &source_records).unwrap();

            let mut project = Project::from_preset(preset, "Eof").unwrap();
            let report = import(
                &[VanillaFile {
                    path: "pub/dat001.eif".into(),
                    bytes: source.clone(),
                }],
                &mut project,
            )
            .unwrap();
            assert_eq!(report.counts["items"], 2, "preset {preset}");
            assert_eq!(project.tables["items"].len(), 2);
            assert!(
                !project.tables["items"]
                    .keys()
                    .any(|key| key.as_str() == "eof"),
                "preset {preset}: eof must not be a record key"
            );
            assert!(
                project
                    .lock
                    .table("items")
                    .is_none_or(|lock| lock.iter().all(|(key, _)| key.as_str() != "eof")),
                "preset {preset}: eof must not be in the id lock"
            );
            let meta = &project.manifest.files["pub/dat001.eif"];
            let stored = meta.eof.as_ref().expect("eof metadata stored");
            assert_eq!(
                stored.get("name").and_then(toml::Value::as_str),
                Some("eof")
            );
            assert_eq!(
                stored.get("graphic_id").and_then(toml::Value::as_integer),
                Some(7)
            );
            assert_eq!(
                stored.get("weight").and_then(toml::Value::as_integer),
                Some(3)
            );

            let exported = export(&mut project).unwrap();
            let file = exported
                .iter()
                .find(|file| file.path == "pub/dat001.eif")
                .unwrap();
            assert_eq!(file.bytes, source, "preset {preset}: eof bytes restored");
        }
    }

    #[test]
    fn eof_is_only_dropped_when_final_and_named_exactly() {
        let schema = presets::load_table("0.3.x", "items").unwrap();
        let build = |names: &[&str]| -> Vec<u8> {
            let records: Vec<Record> = names
                .iter()
                .map(|name| {
                    let mut record = raw_blank(&schema);
                    record.insert("name".into(), Value::Str((*name).to_owned()));
                    record
                })
                .collect();
            let header = CodecHeader {
                magic: Some("EIF".into()),
                checksums: vec![1, 2],
                record_count: None,
                version: Some(0),
            };
            codec_encode(&schema, VANILLA_LAYOUT, &header, &records).unwrap()
        };

        // Leading `eof` is data; only the final exact `eof` is an artifact.
        let mut project = Project::from_preset("0.3.x", "Leading").unwrap();
        import(
            &[VanillaFile {
                path: "pub/dat001.eif".into(),
                bytes: build(&["eof", "Sword"]),
            }],
            &mut project,
        )
        .unwrap();
        assert_eq!(project.tables["items"].len(), 2);

        // A final record with a different name is kept.
        let mut project = Project::from_preset("0.3.x", "Suffix").unwrap();
        import(
            &[VanillaFile {
                path: "pub/dat001.eif".into(),
                bytes: build(&["Sword", "eof "]),
            }],
            &mut project,
        )
        .unwrap();
        assert_eq!(project.tables["items"].len(), 2);
        assert!(project.manifest.files["pub/dat001.eif"].eof.is_none());
    }

    #[test]
    fn signatures_are_reused_when_unchanged_and_regenerated_deterministically() {
        let schema = presets::load_table("0.0.28", "items").unwrap();
        let mut first = raw_blank(&schema);
        first.insert("name".into(), Value::Str("Alpha".into()));
        let mut second = raw_blank(&schema);
        second.insert("name".into(), Value::Str("Beta".into()));
        let source_records = vec![first, second];
        let source_header = CodecHeader {
            magic: Some("EIF".into()),
            checksums: vec![1234, 5678],
            record_count: None,
            version: Some(3),
        };
        let source_bytes =
            codec_encode(&schema, VANILLA_LAYOUT, &source_header, &source_records).unwrap();

        let mut project = Project::from_preset("0.0.28", "Signatures").unwrap();
        let report = import(
            &[VanillaFile {
                path: "pub/dat001.eif".into(),
                bytes: source_bytes.clone(),
            }],
            &mut project,
        )
        .unwrap();
        assert_eq!(report.counts["items"], 2);
        let meta = &project.manifest.files["pub/dat001.eif"];
        assert_eq!(meta.checksums, vec![1234, 5678]);
        assert_eq!(meta.version, Some(3));

        let unchanged = export(&mut project).unwrap();
        let unchanged_file = unchanged
            .iter()
            .find(|file| file.path == "pub/dat001.eif")
            .unwrap();
        assert_eq!(unchanged_file.bytes, source_bytes);
        let (unchanged_header, _) =
            codec_decode(&schema, VANILLA_LAYOUT, &unchanged_file.bytes).unwrap();
        assert_eq!(unchanged_header.checksums, vec![1234, 5678]);
        assert_eq!(unchanged_header.version, Some(3));

        // Change content: checksums are regenerated deterministically, version carried.
        let key = Key::new("alpha").unwrap();
        project
            .record_mut("items", &key)
            .unwrap()
            .insert("name".into(), Value::Str("Alpha Changed".into()));
        let first_export = export(&mut project).unwrap();
        let second_export = export(&mut project).unwrap();
        let first_file = first_export
            .iter()
            .find(|file| file.path == "pub/dat001.eif")
            .unwrap();
        let second_file = second_export
            .iter()
            .find(|file| file.path == "pub/dat001.eif")
            .unwrap();
        assert_eq!(first_file.bytes, second_file.bytes);
        let (new_header, _) = codec_decode(&schema, VANILLA_LAYOUT, &first_file.bytes).unwrap();
        assert_ne!(new_header.checksums, vec![1234, 5678]);
        assert_eq!(new_header.version, Some(3));
        for (index, value) in new_header.checksums.iter().enumerate() {
            assert!(
                (0..=eostudio_core::schema::ScalarEncoding::Short.max_value()).contains(value),
                "checksum {index} out of range: {value}"
            );
        }
    }

    #[test]
    fn unsorted_own_id_table_stores_minimal_order_and_round_trips() {
        let schema = presets::load_table("0.0.28", "shops").unwrap();
        let mut shop_two = raw_blank(&schema);
        shop_two.insert("behavior_id".into(), Value::Int(2));
        shop_two.insert("name".into(), Value::Str("Zeta Shop".into()));
        let mut shop_one = raw_blank(&schema);
        shop_one.insert("behavior_id".into(), Value::Int(1));
        shop_one.insert("name".into(), Value::Str("Alpha Shop".into()));
        let records = vec![shop_two, shop_one];
        let header = CodecHeader {
            magic: Some("ESF".into()),
            checksums: Vec::new(),
            record_count: None,
            version: None,
        };
        let source = codec_encode(&schema, VANILLA_LAYOUT, &header, &records).unwrap();

        let mut project = Project::from_preset("0.0.28", "Order").unwrap();
        import(
            &[VanillaFile {
                path: "pub/dts001.esf".into(),
                bytes: source.clone(),
            }],
            &mut project,
        )
        .unwrap();
        let meta = &project.manifest.files["pub/dts001.esf"];
        assert_eq!(
            meta.order,
            Some(vec![
                Key::new("zeta_shop").unwrap(),
                Key::new("alpha_shop").unwrap()
            ])
        );
        let exported = export(&mut project).unwrap();
        let file = exported
            .iter()
            .find(|file| file.path == "pub/dts001.esf")
            .unwrap();
        assert_eq!(file.bytes, source);
    }

    #[test]
    fn quest_import_converts_typed_numbers_and_export_substitutes_locked_ids() {
        let raw = b"state Begin\n{\n\taction\tGiveItem( 42 )\n}\n";
        let mut project = Project::from_preset("0.0.28", "Quest Refs").unwrap();
        let items_schema = project.schema("items").unwrap().clone();
        let mut sword = raw_blank(&items_schema);
        sword.insert("name".into(), Value::Str("Sword".into()));
        let sword_key = Key::new("sword").unwrap();
        project.insert_record("items", sword_key.clone(), sword);
        project
            .lock
            .insert_if_missing("items", sword_key.clone(), 42)
            .unwrap();

        let report = import(
            &[VanillaFile {
                path: "quests/00007.txt".into(),
                bytes: raw.to_vec(),
            }],
            &mut project,
        )
        .unwrap();
        assert_eq!(report.counts["quests"], 1);
        let source = project.quests.values().next().expect("imported quest");
        assert_eq!(
            source.text, "state Begin\n{\n\taction\tGiveItem( @item:sword )\n}\n",
            "typed numeric argument became a symbolic reference"
        );

        // Exporting the same project writes the locked id back and restores
        // the original quest bytes.
        let exported = export(&mut project).unwrap();
        let file = exported
            .iter()
            .find(|file| file.path == "quests/00007.txt")
            .expect("exported quest");
        assert_eq!(file.bytes, raw);

        // A different locked id is substituted on export.
        let mut changed = Project::from_preset("0.0.28", "Quest Refs Changed").unwrap();
        let items_schema = changed.schema("items").unwrap().clone();
        let mut sword = raw_blank(&items_schema);
        sword.insert("name".into(), Value::Str("Sword".into()));
        changed.insert_record("items", sword_key.clone(), sword);
        changed
            .lock
            .insert_if_missing("items", sword_key, 55)
            .unwrap();
        let quest_key = Key::new("tutorial").unwrap();
        changed
            .lock
            .insert_if_missing("quests", quest_key.clone(), 7)
            .unwrap();
        changed.insert_quest(
            quest_key,
            QuestSource {
                dialect: QuestDialect::Original,
                text: "state Begin\n{\n\taction\tGiveItem( @item:sword )\n}\n".to_owned(),
            },
        );
        let exported = export(&mut changed).unwrap();
        let file = exported
            .iter()
            .find(|file| file.path == "quests/00007.txt")
            .expect("exported symbolic quest");
        assert_eq!(
            decode_cp1252(&file.bytes),
            "state Begin\n{\n\taction\tGiveItem( 55 )\n}\n",
            "export substitutes the current locked id"
        );
    }
    #[test]
    fn crlf_quest_keeps_its_bytes_through_import_and_export() {
        let raw = b"state Begin\r\n{\r\n\tquestname \"Line\"\r\n\taction End()\r\n}\r\n";
        let mut project = Project::from_preset("0.0.28", "CRLF Quest").unwrap();
        let report = import(
            &[VanillaFile {
                path: "quests/00007.txt".into(),
                bytes: raw.to_vec(),
            }],
            &mut project,
        )
        .unwrap();
        assert_eq!(report.counts["quests"], 1);
        let source = project.quests.values().next().expect("imported quest");
        assert_eq!(
            source.text,
            "state Begin\r\n{\r\n\tquestname \"Line\"\r\n\taction End()\r\n}\r\n"
        );
        let exported = export(&mut project).unwrap();
        let file = exported
            .iter()
            .find(|file| file.path == "quests/00007.txt")
            .expect("exported quest");
        assert_eq!(file.bytes, raw, "CRLF quest bytes round-trip unchanged");
    }

    #[test]
    fn later_vanilla_imports_link_already_imported_records_and_quests() {
        use crate::emf::encode_map;
        let header = CodecHeader {
            magic: None,
            checksums: Vec::new(),
            record_count: None,
            version: None,
        };
        let mut project = Project::from_preset("0.3.x", "Late Links").unwrap();

        // Items first: class requirement 2 has no class record yet.
        let items_schema = project.schema("items").unwrap().clone();
        let mut sword = raw_blank(&items_schema);
        sword.insert("name".into(), Value::Str("Sword".into()));
        sword.insert("class_requirement".into(), Value::Int(2));
        let item_bytes = codec_encode(&items_schema, VANILLA_LAYOUT, &header, &[sword]).unwrap();
        let first_report = import(
            &[VanillaFile {
                path: "pub/dat001.eif".into(),
                bytes: item_bytes,
            }],
            &mut project,
        )
        .unwrap();
        assert!(
            matches!(
                project.tables["items"][&Key::new("sword").unwrap()]["class_requirement"],
                Value::Ref(RefValue::Dangling(2))
            ),
            "the class does not exist yet"
        );
        let warning = first_report
            .warnings
            .iter()
            .find(|warning| warning.starts_with("dangling reference"))
            .unwrap_or_else(|| panic!("still-dangling warning: {:?}", first_report.warnings));
        assert!(warning.contains("Sword"), "{warning}");
        assert!(warning.contains("class"), "{warning}");
        assert!(warning.contains('2'), "{warning}");
        assert!(!warning.contains("class_requirement"), "{warning}");
        assert!(!warning.contains("items[sword]"), "{warning}");
        assert_eq!(first_report.dangling_refs.len(), 1);

        // NPCs next: shop behaviour 1 has no shop record yet.
        let npcs_schema = project.schema("npcs").unwrap().clone();
        let mut witch = raw_blank(&npcs_schema);
        witch.insert("name".into(), Value::Str("Witch".into()));
        witch.insert("type".into(), Value::Enum("Shop".into()));
        witch.insert("behavior_id".into(), Value::Int(1));
        let npc_bytes = codec_encode(&npcs_schema, VANILLA_LAYOUT, &header, &[witch]).unwrap();
        import(
            &[VanillaFile {
                path: "pub/dtn001.enf".into(),
                bytes: npc_bytes,
            }],
            &mut project,
        )
        .unwrap();

        // Quest first: map 1 does not exist yet.
        import(
            &[VanillaFile {
                path: "quests/00001.txt".into(),
                bytes: b"state Begin\n{\n\trule EnterMap( 1 ) goto Begin\n}\n".to_vec(),
            }],
            &mut project,
        )
        .unwrap();
        let quest_key = Key::new("quest_0001").unwrap();
        assert!(project.quests[&quest_key].text.contains("EnterMap( 1 )"));

        // Classes arrive later and link the item's class requirement.
        let classes_schema = project.schema("classes").unwrap().clone();
        let mut alpha = raw_blank(&classes_schema);
        alpha.insert("name".into(), Value::Str("Alpha".into()));
        let mut beta = raw_blank(&classes_schema);
        beta.insert("name".into(), Value::Str("Beta".into()));
        let class_bytes =
            codec_encode(&classes_schema, VANILLA_LAYOUT, &header, &[alpha, beta]).unwrap();
        let classes_report = import(
            &[VanillaFile {
                path: "pub/dat001.ecf".into(),
                bytes: class_bytes,
            }],
            &mut project,
        )
        .unwrap();
        assert_eq!(
            project.tables["items"][&Key::new("sword").unwrap()]["class_requirement"],
            Value::Ref(RefValue::Key(Key::new("beta").unwrap()))
        );
        assert!(
            !classes_report
                .warnings
                .iter()
                .any(|warning| warning.contains("Sword")),
            "the linked class no longer warns: {:?}",
            classes_report.warnings
        );
        assert_eq!(classes_report.link.linked_count("items"), 1);
        assert!(
            classes_report
                .link
                .dangling_refs
                .iter()
                .all(|dangling| dangling.table == "npcs"),
            "only the not-yet-imported shop warning remains"
        );

        // Shops arrive later and link the NPC behaviour id.
        let shops_schema = project.schema("shops").unwrap().clone();
        let mut shop = raw_blank(&shops_schema);
        shop.insert("behavior_id".into(), Value::Int(1));
        shop.insert("name".into(), Value::Str("Witch Shop".into()));
        let shop_bytes = codec_encode(&shops_schema, VANILLA_LAYOUT, &header, &[shop]).unwrap();
        import(
            &[VanillaFile {
                path: "pub/dts001.esf".into(),
                bytes: shop_bytes,
            }],
            &mut project,
        )
        .unwrap();
        assert_eq!(
            project.tables["npcs"][&Key::new("witch").unwrap()]["behavior_id"],
            Value::Ref(RefValue::Key(Key::new("witch_shop").unwrap()))
        );

        // A map imported last links the quest that was imported earlier.
        let maps_schema = project.schema("maps").unwrap().clone();
        let mut map = eostudio_core::map_model::MapDocument::empty(&maps_schema);
        eostudio_core::map_model::set_map_name(&mut map, &maps_schema, "Aeven");
        eostudio_core::map_model::set_map_size(&mut map, &maps_schema, 10, 10);
        let map_bytes = encode_map(&maps_schema, crate::emf::EMF_LAYOUT, "maps/00001.emf", &map)
            .expect("encode map");
        let map_report = import(
            &[VanillaFile {
                path: "maps/00001.emf".into(),
                bytes: map_bytes,
            }],
            &mut project,
        )
        .unwrap();
        assert!(
            project.quests[&quest_key]
                .text
                .contains("EnterMap( @map:aeven )"),
            "{}",
            project.quests[&quest_key].text
        );
        assert_eq!(map_report.link.quest_entries, 1);
        assert!(
            map_report.link.dangling_refs.is_empty(),
            "{:?}",
            map_report.link.dangling_refs
        );
        assert!(
            !map_report
                .warnings
                .iter()
                .any(|warning| warning.starts_with("dangling reference")),
            "{:?}",
            map_report.warnings
        );
    }
}
