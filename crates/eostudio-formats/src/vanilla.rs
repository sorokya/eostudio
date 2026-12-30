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
use eostudio_core::record::stored::{raw_default_record, stored_record_from_table};
use eostudio_core::record::{
    Record, RefValue, Value, default_record, ids_to_refs, record_to_toml_table, refs_to_ids,
};
use eostudio_core::schema::presets;
use eostudio_core::schema::{
    BuildKind, FileEntry, FileMap, FileMatch, HeaderRole, Role, ScalarEncoding, Schema,
};
use eostudio_core::text::{decode_cp1252, encode_cp1252};
use thiserror::Error;

use crate::ConflictPolicy;
use crate::codec::{self, CodecError, Header};
use crate::conflict::{ResolvedKey, resolve_numbered_key, seed_lock};
use crate::emf::{EMF_LAYOUT, EmfError, decode_map, encode_map};
use crate::loss::{LossAction, LossEntry, LossReport};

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

/// Maps a built-in Vanilla pub path (`pub/dat001.eif`, ...) to its schema
/// table. Project-aware code uses [`FileMap`] instead so custom record types
/// and their own files are recognized too.
pub fn table_for_path(path: &str) -> Option<String> {
    FileMap::for_preset(presets::DEFAULT_PRESET)
        .classify(path)
        .map(|matched| matched.table)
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

fn fallback_prefix<'a>(schema: &'a Schema, table: &'a str) -> &'a str {
    schema
        .singular
        .as_deref()
        .unwrap_or_else(|| eostudio_core::keys::table_singular(table))
}

fn classify_pub(map: &FileMap, path: &str, build: BuildKind) -> Option<FileMatch> {
    if build == BuildKind::Server {
        map.classify_for_build(path, build)
    } else {
        map.classify_for_build_or_root(path, build)
    }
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

/// Whether `path` is one of the built-in Vanilla server data files the
/// importer reads. Prefer [`recognizes_data_in`] with the open project.
pub fn recognizes_data(path: &str) -> bool {
    let map = FileMap::for_preset(presets::DEFAULT_PRESET);
    recognizes_data_with(&map, path)
}

/// Whether `path` belongs to a Vanilla server data file of `project`.
pub fn recognizes_data_in(project: &Project, path: &str) -> bool {
    let map = FileMap::for_project(project);
    recognizes_data_with(&map, path)
}

fn recognizes_data_with(map: &FileMap, path: &str) -> bool {
    classify_pub(map, path, BuildKind::Server).is_some()
        || classify_map(path).is_some()
        || classify_quest(path).is_some()
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct RawPart {
    path: String,
    layout: String,
    header: Header,
    records: Vec<Record>,
    /// Content hash of the original decoded records, including any trailing
    /// `eof` record that import drops from `records`.
    content_hash: String,
}

fn bodies_hash(schema: &Schema, layout: &str, records: &[Record]) -> Result<String, CodecError> {
    let mut bodies = Vec::with_capacity(records.len());
    for record in records {
        bodies.push(codec::encode_record(schema, layout, record)?);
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

fn record_name<'a>(record: &'a Record, schema: &'a Schema) -> &'a str {
    let field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .or_else(|| schema.field("name"));
    field
        .and_then(|field| match record.get(&field.name) {
            Some(Value::Str(name)) => Some(name.as_str()),
            _ => None,
        })
        .unwrap_or("")
}

/// Whether this layout's pub files end with an `eof` export record.
///
/// Release 0.1.0 only appended one for the four built-in split Vanilla tables
/// (`items`, `npcs`, `spells`, `classes`). Other built-in tables (shops,
/// inns, drops, talk, trainers and the Deep `serv_*.epf` files) never had
/// one. A custom table opts in with `eof = true` in its layout; the default
/// is no.
pub fn is_eof_pub_schema(schema: &Schema, layout: &str) -> bool {
    if schema.layout(layout).is_some_and(|layout| layout.eof) {
        return true;
    }
    layout == VANILLA_LAYOUT && is_eof_pub_table(&schema.table)
}

/// Whether a built-in table's Vanilla pub files end with an `eof` record.
pub fn is_eof_pub_table(table: &str) -> bool {
    matches!(table, "items" | "npcs" | "spells" | "classes")
}

/// Largest positional record number a layout can store: the capacity of its
/// `record_count` header field (64008 for a short, the common two-byte count),
/// falling back to 64008 when the layout has no count field.
pub(crate) fn positional_record_limit(schema: &Schema, layout_name: &str) -> u32 {
    let max = schema
        .layout(layout_name)
        .and_then(|layout| {
            layout
                .header
                .items
                .iter()
                .find(|item| item.role == HeaderRole::RecordCount)
        })
        .map(|item| item.encoding.max_value())
        .unwrap_or(eostudio_core::schema::EO_SHORT_MAX);
    u32::try_from(max).unwrap_or(u32::MAX)
}

/// Checks that no present record in a positional table has a locked number
/// above the file's limit, before any exporter allocates slot storage.
pub(crate) fn check_positional_record_limit(
    project: &Project,
    schema: &Schema,
    layout_name: &str,
    file: &str,
) -> Result<(), String> {
    if schema.id_field().is_some() {
        return Ok(());
    }
    let Some(records) = project.tables.get(&schema.table) else {
        return Ok(());
    };
    let Some(lock) = project.lock.table(&schema.table) else {
        return Ok(());
    };
    let max = records
        .keys()
        .filter_map(|key| lock.id_of(key).map(|id| (id, key)))
        .max_by_key(|(id, _)| *id);
    let Some((id, key)) = max else {
        return Ok(());
    };
    let limit = positional_record_limit(schema, layout_name);
    if id > limit {
        return Err(format!(
            "record `{key}` has locked id {id}, which is too large for `{file}`: its record count field holds at most {limit} records"
        ));
    }
    Ok(())
}

/// Drops the final record when its name is exactly `eof`, returning its raw
/// fields as a TOML table. Only a trailing, exact `eof` record is removed.
pub fn drop_trailing_eof(records: &mut Vec<Record>, schema: &Schema) -> Option<toml::Table> {
    if records
        .last()
        .is_some_and(|record| record_name(record, schema) == "eof")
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
    import_with_policy_mode_for_build(files, project, policy, link, BuildKind::Server)
}

/// Imports pub files using the layouts that belong to `build` (used by the
/// EOSERV and Deep importers for their pub tables).
pub(crate) fn import_pubs_with_policy_mode(
    files: &[VanillaFile],
    project: &mut Project,
    policy: ConflictPolicy,
    link: bool,
    build: BuildKind,
) -> Result<ImportReport, VanillaError> {
    import_with_policy_mode_for_build(files, project, policy, link, build)
}

fn import_with_policy_mode_for_build(
    files: &[VanillaFile],
    project: &mut Project,
    policy: ConflictPolicy,
    link: bool,
    build: BuildKind,
) -> Result<ImportReport, VanillaError> {
    let schemas: Vec<Schema> = project.schemas.values().cloned().collect();
    let file_map = FileMap::for_project(project);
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
        if classify_pub(&file_map, source_path, build).is_none()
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
        if let Some(matched) = classify_pub(&file_map, &source_path, build) {
            let table = matched.table.clone();
            let schema = project
                .schema(&table)
                .ok_or_else(|| VanillaError::MissingSchema {
                    table: table.clone(),
                })?;
            if table == "arenas" && bytes.starts_with(b"ADF") {
                return Err(invalid(
                    &source_path,
                    "the file starts with \"ADF\", Data Studio's early tag; the original server only reads files tagged \"EAF\"",
                ));
            }
            let (header, records) =
                codec::decode(schema, &matched.layout, &bytes).map_err(|source| {
                    VanillaError::Codec {
                        path: source_path.clone(),
                        source,
                    }
                })?;
            let content_hash =
                bodies_hash(schema, &matched.layout, &records).map_err(|source| {
                    VanillaError::Codec {
                        path: source_path.clone(),
                        source,
                    }
                })?;
            pub_parts.entry(table).or_default().push((
                matched.part,
                RawPart {
                    path: matched.path,
                    layout: matched.layout,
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

    // Maps: keys from the map name slug, fallback map_NNNNN; id from filename.
    // Allocate map keys first so arena keys can come from their map's name.
    raw_maps.sort_by(|left, right| (left.0, &left.1).cmp(&(right.0, &right.1)));
    let existing_map_keys: Vec<Key> = project.map_documents.keys().cloned().collect();
    let map_lock = project.lock.table("maps").cloned();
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
        let map_prefix = fallback_prefix(&map_schema, "maps");
        let resolved = resolve_numbered_key(
            map_lock.as_ref(),
            &mut map_allocator,
            &name,
            map_prefix,
            id,
            &mut report.conflicts,
            policy,
        );
        if !resolved.write {
            continue;
        }
        let key = resolved.key;
        seed_lock(&mut project.lock, "maps", &key, id).map_err(|error| invalid("maps", error))?;
        pending_maps.push((key, map));
    }
    report.counts.insert("maps".to_owned(), pending_maps.len());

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
        let layout_name = parts
            .first()
            .map(|(_, part)| part.layout.clone())
            .unwrap_or_else(|| VANILLA_LAYOUT.to_owned());
        let mut eof_meta: Option<toml::Table> = None;
        if is_eof_pub_schema(schema, &layout_name)
            && let Some((_, last)) = parts.last_mut()
            && let Some(last_record) = last.records.last()
            && record_name(last_record, schema) == "eof"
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
        let table_lock = project.lock.table(&table).cloned();
        let mut allocator = KeyAllocator::new(existing_keys);
        let id_field = schema.id_field().map(|field| field.name.clone());
        let mut entries: Vec<(Key, Record)> = Vec::with_capacity(combined.len());
        let mut source_keys: Vec<Key> = Vec::with_capacity(combined.len());
        let mut source_ids: Vec<u32> = Vec::with_capacity(combined.len());
        let mut duplicate_ids: BTreeSet<u32> = BTreeSet::new();
        let mut lock_seeds: Vec<(Key, u32)> = Vec::new();
        let existing_arena_by_map: BTreeMap<i64, Key> = if table == "arenas" {
            crate::arenas::project_arenas(project)
                .into_iter()
                .filter(|(_, map_id, _)| *map_id > 0)
                .map(|(key, map_id, _)| (map_id, key))
                .collect()
        } else {
            BTreeMap::new()
        };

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
            let prefix = fallback_prefix(schema, &table);
            // An arena belongs to its map: the map decides whether it is the
            // same arena, not its position in the file.
            let resolved = if table == "arenas" {
                let map_id = schema
                    .fields
                    .iter()
                    .find(|field| field.role(&Role::ArenaMap))
                    .and_then(|field| record_int(record, &field.name))
                    .unwrap_or(0);
                if let Some(key) = existing_arena_by_map.get(&map_id) {
                    ResolvedKey {
                        key: key.clone(),
                        write: report.conflicts.decide(true, policy),
                    }
                } else {
                    report.conflicts.decide(false, policy);
                    let name = u32::try_from(map_id)
                        .ok()
                        .and_then(|map_id| project.lock.table("maps")?.key_of(map_id))
                        .map_or_else(
                            || format!("arena {map_id}"),
                            |map_key| map_key.as_str().to_owned(),
                        );
                    ResolvedKey {
                        key: allocator.allocate(&name, "arena", id),
                        write: true,
                    }
                }
            } else {
                resolve_numbered_key(
                    table_lock.as_ref(),
                    &mut allocator,
                    record_name(record, schema),
                    prefix,
                    id,
                    &mut report.conflicts,
                    policy,
                )
            };
            let key = resolved.key.clone();
            source_keys.push(key.clone());
            source_ids.push(id);
            if !resolved.write {
                continue;
            }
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
                if part_keys == id_order && part_count <= 1 {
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

    // Quests: key from the number in quests/NNNNN.txt, stored verbatim.
    raw_quests.sort_by(|left, right| (left.0, &left.1).cmp(&(right.0, &right.1)));
    let existing_quest_keys: Vec<Key> = project.quests.keys().cloned().collect();
    let existing_quest_set: BTreeSet<Key> = existing_quest_keys.iter().cloned().collect();
    let quest_lock = project.lock.table("quests").cloned();
    let mut quest_allocator = KeyAllocator::new(existing_quest_keys);
    let mut pending_quests: Vec<(Key, Vec<u8>)> = Vec::with_capacity(raw_quests.len());
    for (id, path, bytes) in raw_quests {
        let quest_prefix = eostudio_core::keys::table_singular("quests");
        // Quest id 0 (`00000.txt`, the default start quest) cannot be stored
        // in the id lock; its key is the fixed `quest_0000`.
        let existing_key = if id == 0 {
            Key::new("quest_0000")
                .ok()
                .filter(|key| existing_quest_set.contains(key))
        } else {
            quest_lock
                .as_ref()
                .and_then(|lock| lock.key_of(id))
                .cloned()
        };
        let key = if let Some(existing_key) = existing_key {
            let _ = quest_allocator.reserve(existing_key.clone());
            if !report.conflicts.decide(true, policy) {
                continue;
            }
            existing_key
        } else {
            report.conflicts.decide(false, policy);
            quest_allocator.allocate("", quest_prefix, id)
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
        let layout_name = parts
            .first()
            .map(|(_, part)| part.layout.clone())
            .unwrap_or_else(|| VANILLA_LAYOUT.to_owned());
        let mut eof_meta: Option<toml::Table> = None;
        if is_eof_pub_schema(schema, &layout_name)
            && let Some((_, last)) = parts.last_mut()
            && let Some(last_record) = last.records.last()
            && record_name(last_record, schema) == "eof"
            && let Some(record) = last.records.pop()
        {
            eof_meta = Some(record_to_toml_table(&record));
        }
        let mut combined = Vec::new();
        for (_, part) in &parts {
            combined.extend(part.records.iter().cloned());
        }
        let owner_prefix = project
            .schema(&owner_table)
            .map(|owner_schema| fallback_prefix(owner_schema, &owner_table).to_owned())
            .unwrap_or_else(|| eostudio_core::keys::table_singular(&owner_table).to_owned());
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
                let base = KeyAllocator::base_key("", &owner_prefix, owner_id);
                let exists = existing_orphan_set.contains(&base);
                let key = if exists {
                    if !report.conflicts.decide(true, policy) {
                        order_keys.push(base);
                        continue;
                    }
                    base
                } else {
                    report.conflicts.decide(false, policy);
                    orphan_allocator.allocate("", &owner_prefix, owner_id)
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
        let part_count = parts.len();
        for (part_index, (_, part)) in parts.iter().enumerate() {
            let hash = part.content_hash.clone();
            let part_keys = order_keys[key_offset..key_offset + part.records.len()].to_vec();
            let part_owner_ids = &source_owner_ids[key_offset..key_offset + part.records.len()];
            let mut expected_indices: Vec<usize> = (0..part_keys.len()).collect();
            expected_indices.sort_by_key(|index| part_owner_ids[*index]);
            let expected: Vec<Key> = expected_indices
                .iter()
                .map(|index| part_keys[*index].clone())
                .collect();
            let order = if part_keys == expected && parts.len() <= 1 {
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
                    eof: if part_index + 1 == part_count {
                        eof_meta.clone()
                    } else {
                        None
                    },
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

fn combined_order_keys(
    project: &Project,
    table: &str,
    layout: &str,
    file_map: &FileMap,
) -> Vec<Key> {
    let mut parts: Vec<(u32, Option<Vec<Key>>)> = project
        .manifest
        .files
        .iter()
        .filter_map(|(path, meta)| {
            let matched = file_map.classify(path)?;
            if matched.table == table && matched.layout == layout {
                Some((matched.part, meta.order.clone()))
            } else {
                None
            }
        })
        .collect();
    parts.sort_by_key(|(part, _)| *part);
    let mut combined = Vec::new();
    for (_, order) in parts {
        if let Some(order) = order {
            combined.extend(order);
        }
    }
    combined
}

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

fn fallback_version_for_table(
    project: &Project,
    file_map: &FileMap,
    table: &str,
    layout: &str,
) -> Option<i64> {
    project
        .manifest
        .files
        .iter()
        .find(|(path, meta)| {
            meta.version.is_some()
                && file_map
                    .classify(path)
                    .is_some_and(|matched| matched.table == table && matched.layout == layout)
        })
        .and_then(|(_, meta)| meta.version)
}

fn eof_from_table(
    schema: &Schema,
    table_name: &str,
    layout: &str,
    path: &str,
    table: &toml::Table,
    losses: &mut LossReport,
) -> Result<Record, VanillaError> {
    let (mut record, stored_losses) = stored_record_from_table(table, schema);
    for loss in stored_losses {
        losses.push(
            LossEntry::new(
                "eof-value-defaulted",
                LossAction::Defaulted,
                path,
                table_name,
                "eof",
                loss.path,
                format!(
                    "The trailing eof record value no longer fits the schema: {}",
                    loss.detail
                ),
            )
            .old(loss.old)
            .new_value(loss.new),
        );
    }
    if let Err(error) = codec::encode_record(schema, layout, &record) {
        let field = error.field_path().to_owned();
        record = raw_default_record(schema);
        if let Some(name) = schema
            .fields
            .iter()
            .find(|field| field.role(&Role::Name))
            .map(|field| field.name.clone())
            .or_else(|| schema.field("name").map(|field| field.name.clone()))
        {
            record.insert(name, Value::Str("eof".to_owned()));
        }
        losses.push(
            LossEntry::new(
                "eof-value-defaulted",
                LossAction::Defaulted,
                path,
                table_name,
                "eof",
                field,
                format!("The trailing eof record value no longer fits the file layout: {error}"),
            )
            .old("")
            .new_value("default"),
        );
    }
    Ok(record)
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
pub(crate) fn eof_record_for_path(
    project: &Project,
    schema: &Schema,
    table: &str,
    layout: &str,
    path: &str,
    file_map: &FileMap,
    losses: &mut LossReport,
) -> Result<Option<Record>, VanillaError> {
    if let Some(meta) = project.manifest.files.get(path) {
        return match &meta.eof {
            Some(eof) => Ok(Some(eof_from_table(
                schema, table, layout, path, eof, losses,
            )?)),
            None => Ok(None),
        };
    }
    if let Some(eof) = project
        .manifest
        .files
        .iter()
        .filter(|(candidate, _)| {
            file_map
                .classify(candidate)
                .is_some_and(|matched| matched.table == table)
        })
        .find_map(|(_, meta)| meta.eof.as_ref())
    {
        return Ok(Some(eof_from_table(
            schema, table, layout, path, eof, losses,
        )?));
    }
    Ok(Some(synthetic_eof(schema, path)?))
}

#[allow(clippy::too_many_arguments)]
fn encode_pub_file(
    project: &Project,
    schema: &Schema,
    layout_name: &str,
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
            codec::encode_record(schema, layout_name, record).map_err(|source| {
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
        .layout(layout_name)
        .ok_or_else(|| invalid(path, format!("schema has no {layout_name} layout")))?;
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
    codec::encode(schema, layout_name, &header, &all_records).map_err(|source| {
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

/// One Vanilla export result with its loss report.
#[derive(Debug, Clone)]
pub struct VanillaExport {
    pub files: Vec<VanillaFile>,
    pub losses: crate::loss::LossReport,
}

/// Loss entries for custom tables that have no file in `build`.
pub fn missing_file_losses(project: &Project, build: BuildKind) -> crate::loss::LossReport {
    use crate::loss::{LossAction, LossEntry, LossReport};
    let mut losses = LossReport::new("export", "project", build.name());
    for schema in project.schemas.values() {
        if presets::TABLE_NAMES.contains(&schema.table.as_str()) {
            continue;
        }
        if schema.table == "maps" || schema.table == "strings" || schema.table == "quests" {
            continue;
        }
        if eostudio_core::schema::file_for_build(schema, build).is_none() {
            let label = schema.label.as_deref().unwrap_or(&schema.table);
            losses.push(LossEntry::new(
                "missing-file",
                LossAction::Dropped,
                "",
                schema.table.clone(),
                "",
                "file",
                format!(
                    "The {label} table has no file in the {} build; its records are not exported.",
                    build.name()
                ),
            ));
        }
    }
    crate::emf::report_unstored_map_data(project, &mut losses);
    losses
}

/// Exports a project as a Vanilla server folder file list.
///
/// Assigns ids through the id lock under the `stable` policy (mutating
/// `project.lock`), fills own-id fields from the lock and builds blank
/// placeholders for gaps in positional tables.
pub fn export(project: &mut Project) -> Result<Vec<VanillaFile>, VanillaError> {
    Ok(export_with_losses(project)?.files)
}

/// Like [`export`], also returning the loss report (for example a custom
/// table that has no file in the Vanilla build).
pub fn export_with_losses(project: &mut Project) -> Result<VanillaExport, VanillaError> {
    export_selected_with_losses(project, BuildKind::Server, true, true)
}

/// Exports only the client pub tables (those with a file in the Client build)
/// using the same pub code path as [`export`]. Used by the client exporter.
pub fn export_client_pubs(project: &mut Project) -> Result<Vec<VanillaFile>, VanillaError> {
    Ok(export_selected_with_losses(project, BuildKind::Client, false, true)?.files)
}

/// Exports the Client build pub tables with their loss report.
pub fn export_client_pubs_with_losses(
    project: &mut Project,
) -> Result<VanillaExport, VanillaError> {
    export_selected_with_losses(project, BuildKind::Client, false, true)
}

/// Exports the pub tables belonging to `build` (used for EOSERV and Deep).
/// Those formats always write one file per table; only the Vanilla and Client
/// builds split large tables.
pub fn export_pubs_for_build(
    project: &mut Project,
    build: BuildKind,
) -> Result<VanillaExport, VanillaError> {
    export_selected_with_losses(project, build, false, false)
}

fn export_selected_with_losses(
    project: &mut Project,
    build: BuildKind,
    include_non_table: bool,
    allow_split: bool,
) -> Result<VanillaExport, VanillaError> {
    let schemas: Vec<Schema> = project.schemas.values().cloned().collect();
    let file_map = FileMap::for_project(project);
    let mut losses = missing_file_losses(project, build);

    // 1. Assign ids for every table first, so every reference lookup is final.
    for schema in &schemas {
        if schema.attach_to.is_some() || schema.table == "maps" {
            continue;
        }
        if build != BuildKind::Server
            && eostudio_core::schema::file_for_build(schema, build).is_none()
        {
            continue;
        }
        let table = schema.table.clone();
        let entry = eostudio_core::schema::file_for_build(schema, build);
        if let Some(entry) = &entry
            && schema.id_field().is_none()
        {
            check_positional_record_limit(project, schema, &entry.layout, &entry.file)
                .map_err(|message| invalid(&table, message))?;
        }
        let manifest_path = if schema.id_field().is_some() {
            entry.as_ref().map(|entry| entry.file.clone())
        } else {
            None
        };
        let keys = locked_order_keys(project, &table, manifest_path.as_deref());
        project.lock.assign_in_place(&table, &keys);
    }
    if include_non_table {
        let map_keys = map_keys_in_order(project);
        project.lock.assign_in_place("maps", &map_keys);
        let quest_keys = quest_keys_in_order(project);
        project.lock.assign_in_place("quests", &quest_keys);
    }

    let lookup = |target_table: &str, target_key: &Key| -> Option<u32> {
        project
            .lock
            .table(target_table)
            .and_then(|lock| lock.id_of(target_key))
    };

    let mut out: Vec<VanillaFile> = Vec::new();

    // 2. Tables (normal and own-id, positional or stored id).
    for schema in &schemas {
        let table = schema.table.clone();
        if schema.table == "maps" || schema.attach_to.is_some() {
            continue;
        }
        let Some(_) = project.tables.get(&table) else {
            continue;
        };
        let Some(entry) = eostudio_core::schema::file_for_build(schema, build) else {
            continue;
        };
        let layout_name = entry.layout.clone();
        let uses_eof = is_eof_pub_schema(schema, &layout_name);
        let fallback_version = fallback_version_for_table(project, &file_map, &table, &layout_name)
            .or_else(|| (table == "arenas").then_some(1));
        let chunk_size = allow_split
            .then(|| {
                entry
                    .split
                    .filter(|size| *size > 0)
                    .map(|size| size as usize)
            })
            .flatten();

        if let Some(id_field) = schema.id_field() {
            let combined = combined_order_keys(project, &table, &layout_name, &file_map);
            let order_keys = if combined.is_empty() {
                locked_order_keys(project, &table, Some(&entry.file))
            } else {
                let records = project.tables.get(&table);
                let mut seen = BTreeSet::new();
                let mut keys: Vec<Key> = combined
                    .into_iter()
                    .filter(|key| {
                        records.is_some_and(|records| records.contains_key(key))
                            && seen.insert(key.clone())
                    })
                    .collect();
                let table_lock = project.lock.table(&table);
                let mut rest: Vec<Key> = records
                    .map(|records| {
                        records
                            .keys()
                            .filter(|key| !seen.contains(*key))
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                rest.sort_by_key(|key| {
                    (
                        table_lock
                            .and_then(|lock| lock.id_of(key))
                            .unwrap_or(u32::MAX),
                        key.clone(),
                    )
                });
                keys.extend(rest);
                keys
            };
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
            emit_table_parts(
                project,
                schema,
                &table,
                &entry,
                &layout_name,
                uses_eof,
                fallback_version,
                &file_map,
                records,
                chunk_size,
                build == BuildKind::Server,
                &mut out,
                &mut losses,
            )?;
        } else {
            // Positional table: ids are 1-based positions, gaps are blanks.
            let table_lock = project.lock.table(&table);
            let max_id = table_lock
                .and_then(|lock| lock.iter_by_id().last().map(|(id, _)| id))
                .unwrap_or(0);
            check_positional_record_limit(project, schema, &layout_name, &entry.file)
                .map_err(|message| invalid(&table, message))?;
            let records = if table == "arenas" {
                // Arenas carry their map reference; deleting one closes the
                // gap instead of writing a blank arena into the EAF.
                let mut pairs = Vec::new();
                if let Some(lock) = table_lock {
                    for (_id, key) in lock.iter_by_id() {
                        let Some(record) = project.tables[&table].get(key) else {
                            continue;
                        };
                        let converted = convert_record_refs(project, schema, &table, key, record)?;
                        pairs.push((key.clone(), converted));
                    }
                }
                crate::arenas::filter_eaf_records(project, schema, pairs, &mut losses)
            } else {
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
                            let record = project.tables[&table].get(&key).ok_or_else(|| {
                                invalid(&table, format!("missing record `{key}`"))
                            })?;
                            records
                                .push(convert_record_refs(project, schema, &table, &key, record)?);
                        }
                        None => {
                            let blank = default_record(schema);
                            let placeholder = Key::new("placeholder").map_err(|error| {
                                invalid(&table, format!("placeholder key: {error}"))
                            })?;
                            records.push(convert_record_refs(
                                project,
                                schema,
                                &table,
                                &placeholder,
                                &blank,
                            )?);
                        }
                    }
                }
                records
            };
            emit_table_parts(
                project,
                schema,
                &table,
                &entry,
                &layout_name,
                uses_eof,
                fallback_version,
                &file_map,
                records,
                chunk_size,
                build == BuildKind::Server,
                &mut out,
                &mut losses,
            )?;
        }
    }

    // 3. Attached tables (drops, talk and custom attached tables).
    for schema in &schemas {
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        if build != BuildKind::Server
            && eostudio_core::schema::file_for_build(schema, build).is_none()
        {
            continue;
        }
        let Some(entry) = eostudio_core::schema::file_for_build(schema, build) else {
            continue;
        };
        let table = schema.table.clone();
        let owner_table = attachment.table.clone();
        let layout_name = entry.layout.clone();
        let uses_eof = is_eof_pub_schema(schema, &layout_name);
        let fallback_version = fallback_version_for_table(project, &file_map, &table, &layout_name);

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
        if groups.is_empty() && !project.manifest.files.contains_key(&entry.file) {
            continue;
        }

        // Collect order overrides from manifest entries for this table's parts.
        let mut ordered_parts: Vec<(u32, Option<Vec<Key>>)> = project
            .manifest
            .files
            .iter()
            .filter_map(|(path, meta)| {
                let matched = file_map.classify(path)?;
                if matched.table == table && matched.layout == layout_name {
                    Some((matched.part, meta.order.clone()))
                } else {
                    None
                }
            })
            .collect();
        ordered_parts.sort_by_key(|(part, _)| *part);
        let mut flattened: Vec<(Key, Record)> = Vec::new();
        let mut emitted: BTreeMap<Key, usize> = BTreeMap::new();
        for (_, order) in &ordered_parts {
            if let Some(order) = order {
                for key in order {
                    if let Some(group) = groups.get(key) {
                        let index = emitted.entry(key.clone()).or_insert(0);
                        if let Some(record) = group.records.get(*index) {
                            *index += 1;
                            flattened.push((key.clone(), record.clone()));
                        }
                    }
                }
            }
        }
        let mut ordered_keys: Vec<Key> = groups.keys().cloned().collect();
        ordered_keys.sort_by_key(|key| (groups[key].owner_id, key.clone()));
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
        let chunk_size = allow_split
            .then(|| {
                entry
                    .split
                    .filter(|size| *size > 0)
                    .map(|size| size as usize)
            })
            .flatten();
        let chunks: Vec<&[Record]> = match chunk_size {
            Some(size) if !converted.is_empty() => converted.chunks(size).collect(),
            _ => vec![converted.as_slice()],
        };
        let chunk_count = chunks.len();
        for (index, chunk) in chunks.into_iter().enumerate() {
            let part = (index as u32) + 1;
            let path = if chunk_size.is_some() {
                entry.part_path(part)
            } else {
                entry.file.clone()
            };
            let eof = if uses_eof && index + 1 == chunk_count {
                eof_record_for_path(
                    project,
                    schema,
                    &table,
                    &layout_name,
                    &path,
                    &file_map,
                    &mut losses,
                )?
            } else {
                None
            };
            let bytes = encode_pub_file(
                project,
                schema,
                &layout_name,
                &path,
                fallback_version,
                chunk,
                eof.as_ref(),
            )?;
            out.push(VanillaFile { path, bytes });
        }
    }

    // 4. Maps and 5. Quests (server file set only).
    if include_non_table {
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

        // 6. Passthrough files (server scope only; client files stay in client/).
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
    Ok(VanillaExport { files: out, losses })
}

#[allow(clippy::too_many_arguments)]
fn emit_table_parts(
    project: &Project,
    schema: &Schema,
    table: &str,
    entry: &FileEntry,
    layout_name: &str,
    uses_eof: bool,
    fallback_version: Option<i64>,
    file_map: &FileMap,
    records: Vec<Record>,
    chunk_size: Option<usize>,
    emit_empty_fixed: bool,
    out: &mut Vec<VanillaFile>,
    losses: &mut LossReport,
) -> Result<(), VanillaError> {
    let has_own_id = schema.id_field().is_some();
    if let Some(size) = chunk_size {
        if records.is_empty() {
            let path = entry.file.clone();
            if project.manifest.files.contains_key(&path) || has_own_id {
                let eof = if uses_eof {
                    eof_record_for_path(
                        project,
                        schema,
                        table,
                        layout_name,
                        &path,
                        file_map,
                        losses,
                    )?
                } else {
                    None
                };
                let bytes = encode_pub_file(
                    project,
                    schema,
                    layout_name,
                    &path,
                    fallback_version,
                    &[],
                    eof.as_ref(),
                )?;
                out.push(VanillaFile { path, bytes });
            }
            return Ok(());
        }
        let chunks: Vec<&[Record]> = records.chunks(size).collect();
        let chunk_count = chunks.len();
        for (index, chunk) in chunks.into_iter().enumerate() {
            let part = (index as u32) + 1;
            let path = entry.part_path(part);
            let eof = if uses_eof && index + 1 == chunk_count {
                eof_record_for_path(project, schema, table, layout_name, &path, file_map, losses)?
            } else {
                None
            };
            let bytes = encode_pub_file(
                project,
                schema,
                layout_name,
                &path,
                fallback_version,
                chunk,
                eof.as_ref(),
            )?;
            out.push(VanillaFile { path, bytes });
        }
    } else {
        let path = entry.file.clone();
        if records.is_empty()
            && !project.manifest.files.contains_key(&path)
            && !has_own_id
            && !emit_empty_fixed
        {
            return Ok(());
        }
        if records.is_empty() && !project.manifest.files.contains_key(&path) && !has_own_id {
            return Ok(());
        }
        let eof = if uses_eof {
            eof_record_for_path(project, schema, table, layout_name, &path, file_map, losses)?
        } else {
            None
        };
        let bytes = encode_pub_file(
            project,
            schema,
            layout_name,
            &path,
            fallback_version,
            &records,
            eof.as_ref(),
        )?;
        out.push(VanillaFile { path, bytes });
    }
    Ok(())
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
