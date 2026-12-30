//! Deep (EoPub `serv_*.epf`) server data import and export (DESIGN.md §5).
//!
//! Sources (read-only, cited in the mapping code):
//! - `../reoserv/src/utils/load_shop_file.rs:81-152` (`serv_shops.epf`, magic
//!   `ESF`; `min_level`/`max_level` are shorts);
//! - `../reoserv/src/utils/load_skill_master_file.rs:75-139`
//!   (`serv_trainers.epf`, magic `ETF`; `level_requirement` is a short, price
//!   is a three, and the INT/WIS requirements are bound in Deep's order);
//! - `../reoserv/src/utils/load_drop_file.rs:57-100` (`serv_drops.epf`, rate
//!   in 1/10000 units converted with `floor(stored * 32 / 5)`);
//! - `../reoserv/src/utils/load_inn_file.rs:95-157` (`serv_inns.epf`, sleep
//!   cost, sleep before spawn, short alternate spawn level, question count);
//! - `../reoserv/src/utils/load_talk_file.rs:55-101` (`serv_chats.epf`, extra
//!   reserved char before the talk rate).
//!
//! Every record is decoded and encoded through the schema's `deep` layout by
//! the generic codec (`crates/eostudio-formats/src/codec.rs`; `docs/schema.md`
//! "Deep layouts"). The schema roles drive the semantic checks and clamping
//! (`roles.rs`), and Deep's 1/10000 drop rate precision losses are reported in
//! `drops.rs`.
//!
//! Deep client pubs are the single-file vanilla-layout pubs
//! `pub/dat001.eif`, `pub/dtn001.enf`, `pub/dsl001.esf` and `pub/dat001.ecf`
//! (`../reoserv/src/utils/load_item_file.rs`, `load_npc_file.rs`,
//! `load_spell_file.rs`, `load_class_file.rs`). They do not differ from the
//! EOSERV single-file pubs, so the Deep importer/exporter delegates them to
//! `crate::eoserv::pubs` instead of duplicating a pub codec.
//!
//! Source files are in memory only; nothing is written to the source folder.
//! Unknown Deep files are kept verbatim under the project's passthrough tree
//! at `deep/<relative path>` and written back unchanged, so a Deep data
//! folder round-trips byte for byte.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::keys::{Key, KeyAllocator};
use eostudio_core::project::{BinaryFileMeta, Project, content_hash, derive_checksum};
use eostudio_core::record::{Record, RefValue, Value, default_record, ids_to_refs, refs_to_ids};
use eostudio_core::schema::presets;
use eostudio_core::schema::{
    BuildKind, FileEntry, FileMap, FileMatch, HeaderRole, Role, ScalarEncoding, Schema,
};
use thiserror::Error;

use crate::ConflictPolicy;
use crate::codec::{self, CodecError, Header};
use crate::conflict::{resolve_numbered_key, seed_lock};
use crate::eoserv::pubs as eoserv_pubs;
use crate::eoserv::roles::{field_int, find_role};
use crate::eoserv::{EoservError, EoservFile, EoservImportReport};
use crate::loss::{LossAction, LossEntry, LossReport};
use crate::vanilla;

pub mod drops;
pub mod maps;
pub mod quests;
pub mod roles;

/// The layout name every Deep record file uses in the schema presets.
pub const DEEP_LAYOUT: &str = "deep";

/// One in-memory Deep file with a forward-slash relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeepFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// What a Deep import read and wrote.
#[derive(Debug, Clone, Default)]
pub struct DeepImportReport {
    /// Record counts per schema table.
    pub counts: BTreeMap<String, usize>,
    pub warnings: Vec<String>,
    /// Original paths kept under `passthrough/deep/` (unknown files).
    pub passthrough: Vec<String>,
    pub losses: LossReport,
    pub conflicts: crate::ConflictCounts,
    /// References that still point at no record after the linking pass.
    pub dangling_refs: Vec<eostudio_core::link::DanglingRef>,
    /// What the project-wide linking pass linked and what is still dangling.
    pub link: eostudio_core::link::LinkReport,
}

/// Files and loss report produced by a Deep export.
#[derive(Debug, Clone)]
pub struct DeepExport {
    pub files: Vec<DeepFile>,
    pub losses: LossReport,
}

/// Result of schema preset detection for `import deep --detect`.
#[derive(Debug, Clone, Default)]
pub struct DeepDetection {
    pub preset: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Error)]
pub enum DeepError {
    #[error("{path}: {source}")]
    Codec {
        path: String,
        #[source]
        source: CodecError,
    },
    #[error("{path}: {source}")]
    Ref {
        path: String,
        #[source]
        source: eostudio_core::record::RefError,
    },
    #[error("{path}: {source}")]
    Emf {
        path: String,
        #[source]
        source: crate::emf::EmfError,
    },
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("schema table `{table}` is missing from the project")]
    MissingSchema { table: String },
    #[error("{table}: duplicate id {id}")]
    DuplicateId { table: String, id: u32 },
    #[error("id lock: {0}")]
    Lock(String),
    #[error("Deep layout detection failed: {0}")]
    Detect(String),
    #[error("{0}")]
    Eoserv(#[from] EoservError),
}

impl DeepError {
    fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Invalid {
            path: path.into(),
            message: message.into(),
        }
    }
}

fn map_vanilla_eof_error(error: vanilla::VanillaError) -> DeepError {
    match error {
        vanilla::VanillaError::Codec { path, source } => DeepError::Codec { path, source },
        vanilla::VanillaError::Ref { path, source } => DeepError::Ref { path, source },
        vanilla::VanillaError::Emf { path, source } => DeepError::Emf { path, source },
        vanilla::VanillaError::Invalid { path, message } => DeepError::Invalid { path, message },
        vanilla::VanillaError::MissingSchema { table } => DeepError::MissingSchema { table },
        vanilla::VanillaError::MissingName { table } => DeepError::Invalid {
            path: table,
            message: "missing `name` field".to_owned(),
        },
        vanilla::VanillaError::DuplicateId { table, id } => DeepError::DuplicateId { table, id },
    }
}

pub(crate) fn map_eoserv_error(error: EoservError) -> DeepError {
    match error {
        EoservError::Codec { path, source } => DeepError::Codec { path, source },
        EoservError::Ref { path, source } => DeepError::Ref { path, source },
        EoservError::Emf { path, source } => DeepError::Emf { path, source },
        EoservError::Invalid { path, message } => DeepError::Invalid { path, message },
        EoservError::MissingSchema { table } => DeepError::MissingSchema { table },
        EoservError::Lock(message) => DeepError::Lock(message),
        other => DeepError::Eoserv(other),
    }
}

/// The canonical Deep file path of a table, when it has a `deep` layout file.
pub fn canonical_path_for(project: &Project, table: &str) -> Option<String> {
    let schema = project.schema(table)?;
    let layout = schema.layout(DEEP_LAYOUT)?;
    eostudio_core::schema::file_entry_for_layout(schema, DEEP_LAYOUT, layout)
        .map(|entry| entry.file)
}

/// Classifies a Deep path to its schema table for an open project.
pub(crate) fn classify_path(project: &Project, path: &str) -> Option<FileMatch> {
    FileMap::for_project(project).classify_for_build_or_root(path, BuildKind::Deep)
}

/// Whether `path` is one of the built-in Deep data files the importer reads.
/// Prefer [`recognizes_data_in`] with the open project.
pub fn recognizes_data(path: &str) -> bool {
    FileMap::for_preset(presets::DEFAULT_PRESET)
        .classify_for_build_or_root(path, BuildKind::Deep)
        .is_some()
        || crate::eoserv::pubs::recognizes_data(path)
        || maps::classify_path(path).is_some()
        || quests::classify_path(path).is_some()
}

/// Whether `path` is a Deep data file of `project` (including custom record
/// types whose layouts belong to the `deep` build).
pub fn recognizes_data_in(project: &Project, path: &str) -> bool {
    classify_path(project, path).is_some()
        || crate::eoserv::pubs::recognizes_data_in(project, path)
        || maps::classify_path(path).is_some()
        || quests::classify_path(path).is_some()
}

fn collect_export_ids(project: &Project) -> BTreeMap<(String, Key), u32> {
    let mut by_key = BTreeMap::new();
    for (table, lock) in project.lock.tables() {
        for (key, id) in lock.iter() {
            by_key.insert((table.to_owned(), key.clone()), id);
        }
    }
    by_key
}

fn id_to_key_map(project: &Project) -> BTreeMap<(String, u32), Key> {
    let mut map = BTreeMap::new();
    for (table, lock) in project.lock.tables() {
        for (id, key) in lock.iter_by_id() {
            map.insert((table.to_owned(), id), key.clone());
        }
    }
    map
}

fn normalize_files(files: &[DeepFile]) -> Vec<DeepFile> {
    let mut normalized: Vec<DeepFile> = files
        .iter()
        .map(|file| DeepFile {
            path: file.path.replace('\\', "/"),
            bytes: file.bytes.clone(),
        })
        .collect();
    normalized.sort_by(|left, right| left.path.cmp(&right.path));
    normalized
}

fn bodies_hash(schema: &Schema, layout: &str, records: &[Record]) -> Result<String, CodecError> {
    let mut bodies = Vec::with_capacity(records.len());
    for record in records {
        bodies.push(codec::encode_record(schema, layout, record)?);
    }
    let chunks: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    Ok(content_hash(&chunks))
}

/// Imports Deep data files into `project`.
///
/// Client pub files (`pub/dat001.eif`, ...) are imported first through the
/// EOSERV single-file pub path so item/NPC/spell/class ids resolve. The five
/// `serv_*.epf` files are then decoded with the project schema's `deep`
/// layout; unknown files are stored verbatim under `passthrough/deep/`.
pub fn import(files: &[DeepFile], project: &mut Project) -> Result<DeepImportReport, DeepError> {
    import_with_policy(files, project, ConflictPolicy::Skip)
}

/// Imports Deep (EoPub `serv_*.epf`) data files into `project`, applying
/// `policy` per record key and per file.
pub fn import_with_policy(
    files: &[DeepFile],
    project: &mut Project,
    policy: ConflictPolicy,
) -> Result<DeepImportReport, DeepError> {
    import_with_policy_mode(files, project, policy, true)
}

/// Like [`import_with_policy`] but without the project-wide link pass when
/// `link` is false (used by selective import, which links once at the end).
pub(crate) fn import_with_policy_mode(
    files: &[DeepFile],
    project: &mut Project,
    policy: ConflictPolicy,
    link: bool,
) -> Result<DeepImportReport, DeepError> {
    let mut report = DeepImportReport {
        losses: LossReport::new("import", "deep", "project"),
        ..DeepImportReport::default()
    };
    for schema in project.schemas.values() {
        report.counts.insert(schema.table.clone(), 0);
    }
    report.counts.entry("maps".to_owned()).or_insert(0);
    report.counts.entry("quests".to_owned()).or_insert(0);

    let normalized = normalize_files(files);
    let mut pub_files: Vec<EoservFile> = Vec::new();
    let mut map_files: Vec<(String, u32, Vec<u8>)> = Vec::new();
    let mut quest_files: Vec<(String, u32, Vec<u8>)> = Vec::new();
    let mut server_files: Vec<(DeepFile, FileMatch)> = Vec::new();
    let mut passthrough: Vec<DeepFile> = Vec::new();
    let mut seen_paths: BTreeMap<String, String> = BTreeMap::new();
    let mut seen_data: BTreeMap<String, String> = BTreeMap::new();
    let claim = |seen: &mut BTreeMap<String, String>, original: &str| -> Result<(), DeepError> {
        match crate::paths::claim_source_path(seen, original) {
            Ok(()) => Ok(()),
            Err((first, second)) => Err(DeepError::invalid(
                &second,
                crate::paths::case_conflict_message(&first, &second),
            )),
        }
    };
    let claim_data =
        |seen: &mut BTreeMap<String, String>, key: &str, original: &str| -> Result<(), DeepError> {
            match crate::paths::claim_data_path(seen, key, original) {
                Ok(()) => Ok(()),
                Err((first, second)) => Err(DeepError::invalid(
                    &second,
                    crate::paths::same_data_message(&first, &second),
                )),
            }
        };

    let file_map = FileMap::for_project(project);
    let mut seen_tables: BTreeSet<String> = BTreeSet::new();
    for file in &normalized {
        let original = file.path.clone();
        if let Some(matched) = file_map.classify_for_build_or_root(&original, BuildKind::Deep) {
            if matched.layout == DEEP_LAYOUT {
                let table = matched.table.clone();
                claim_data(&mut seen_data, &format!("server:{table}"), &original)?;
                if !seen_tables.insert(table.clone()) {
                    return Err(DeepError::invalid(
                        &original,
                        format!("duplicate Deep file for table `{table}`"),
                    ));
                }
                server_files.push((file.clone(), matched));
            } else {
                let canonical = matched.entry.file.to_ascii_lowercase();
                claim_data(&mut seen_data, &canonical, &original)?;
                pub_files.push(EoservFile {
                    path: original,
                    bytes: file.bytes.clone(),
                });
            }
        } else if let Some(id) = maps::classify_path(&original) {
            claim(&mut seen_paths, &original)?;
            map_files.push((original, id, file.bytes.clone()));
        } else if let Some(id) = quests::classify_path(&original) {
            claim(&mut seen_paths, &original)?;
            quest_files.push((original, id, file.bytes.clone()));
        } else {
            passthrough.push(file.clone());
        }
    }

    if !pub_files.is_empty() {
        let mut pub_report = EoservImportReport {
            losses: LossReport::new("import", "deep", "project"),
            ..EoservImportReport::default()
        };
        eoserv_pubs::import_for_build(
            &pub_files,
            project,
            &mut pub_report,
            policy,
            BuildKind::Deep,
        )
        .map_err(map_eoserv_error)?;
        for (table, count) in pub_report.counts {
            report.counts.insert(table, count);
        }
        report.warnings.extend(pub_report.warnings);
        report.losses.extend(pub_report.losses);
        report.conflicts.merge(pub_report.conflicts);
    }

    // Maps are imported before the server EPFs because serv_inns.epf
    // references map ids, and before quests for quest map references.
    let map_count = maps::import(
        &map_files,
        project,
        &mut report.warnings,
        policy,
        &mut report.conflicts,
    )?;
    report.counts.insert("maps".to_owned(), map_count);

    for (file, matched) in &server_files {
        import_server_file(file, matched, project, &mut report, policy)?;
    }

    let quest_count = quests::import(&quest_files, project, policy, &mut report.conflicts)?;
    report.counts.insert("quests".to_owned(), quest_count);

    for file in passthrough {
        let relative = format!("deep/{}", file.path);
        if !report
            .conflicts
            .decide(project.passthrough.contains_key(&relative), policy)
        {
            continue;
        }
        report.passthrough.push(file.path.clone());
        project.insert_passthrough(relative, file.bytes);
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

fn import_server_file(
    file: &DeepFile,
    matched: &FileMatch,
    project: &mut Project,
    report: &mut DeepImportReport,
    policy: ConflictPolicy,
) -> Result<(), DeepError> {
    let table = matched.table.as_str();
    let schema = project
        .schema(table)
        .cloned()
        .ok_or_else(|| DeepError::MissingSchema {
            table: table.to_owned(),
        })?;
    let (header, mut records) =
        codec::decode(&schema, &matched.layout, &file.bytes).map_err(|source| {
            DeepError::Codec {
                path: file.path.clone(),
                source,
            }
        })?;
    let content_hash =
        bodies_hash(&schema, &matched.layout, &records).map_err(|source| DeepError::Codec {
            path: file.path.clone(),
            source,
        })?;
    let eof = if vanilla::is_eof_pub_schema(&schema, &matched.layout) {
        vanilla::drop_trailing_eof(&mut records, &schema)
    } else {
        None
    };
    roles::report_missing_roles(table, &schema, &file.path, &mut report.losses);

    // Store the schema's standard path in the manifest so export writes the
    // standard file name, while messages keep the user's source path.
    let manifest_path = matched.entry.file.clone();
    let write_manifest = report
        .conflicts
        .decide(project.manifest.files.contains_key(&manifest_path), policy);
    if write_manifest {
        // A new source path replaces any previous manifest entry for the same
        // table so export writes the file back where it came from.
        let map = FileMap::for_project(project);
        let stale: Vec<String> = project
            .manifest
            .files
            .keys()
            .filter(|path| {
                map.classify(path)
                    .is_some_and(|m| m.table == table && m.layout == DEEP_LAYOUT)
            })
            .cloned()
            .collect();
        for path in stale {
            project.manifest.files.remove(&path);
        }
    }

    let order = if let Some(attachment) = schema.attach_to.clone() {
        import_attached(
            file,
            project,
            report,
            &schema,
            table,
            &attachment.table,
            &attachment.owner_field,
            &records,
            policy,
        )?
    } else {
        import_own_id(file, project, report, &schema, table, &records, policy)?
    };

    if write_manifest {
        project.manifest.files.insert(
            manifest_path,
            BinaryFileMeta {
                checksums: header.checksums,
                version: header.version,
                content_hash,
                order,
                eof,
            },
        );
    }
    report.counts.insert(table.to_owned(), records.len());
    project.mark_lock_dirty();
    Ok(())
}

/// Imports an own-id Deep table (shops, skill masters, inns), returning the
/// record key order override when the file order differs from ascending ids.
#[allow(clippy::too_many_arguments)]
fn import_own_id(
    file: &DeepFile,
    project: &mut Project,
    report: &mut DeepImportReport,
    schema: &Schema,
    table: &str,
    records: &[Record],
    policy: ConflictPolicy,
) -> Result<Option<Vec<Key>>, DeepError> {
    let existing: Vec<Key> = project
        .tables
        .get(table)
        .map(|records| records.keys().cloned().collect())
        .unwrap_or_default();
    let table_lock = project.lock.table(table).cloned();
    let mut allocator = KeyAllocator::new(existing);
    let id_field = schema.id_field().cloned();
    let name_field = find_role(&schema.fields, &Role::Name).cloned();
    let mut entries: Vec<(Key, Record)> = Vec::with_capacity(records.len());
    let mut source_keys: Vec<Key> = Vec::with_capacity(records.len());
    let mut source_ids: Vec<u32> = Vec::with_capacity(records.len());
    let mut seen_ids: BTreeSet<u32> = BTreeSet::new();

    for (index, raw) in records.iter().enumerate() {
        let id = match &id_field {
            Some(field) => {
                let raw_id = field_int(raw, field).ok_or_else(|| {
                    DeepError::invalid(
                        &file.path,
                        format!("record {index} has no numeric id field `{}`", field.name),
                    )
                })?;
                if raw_id <= 0 || raw_id > i64::from(u32::MAX) {
                    return Err(DeepError::invalid(
                        &file.path,
                        format!("record {index} has invalid id {raw_id}"),
                    ));
                }
                raw_id as u32
            }
            None => (index as u32) + 1,
        };
        if !seen_ids.insert(id) {
            return Err(DeepError::DuplicateId {
                table: table.to_owned(),
                id,
            });
        }
        let name = name_field
            .as_ref()
            .and_then(|field| match raw.get(&field.name) {
                Some(Value::Str(name)) => Some(name.as_str()),
                _ => None,
            })
            .unwrap_or("");
        let prefix = schema
            .singular
            .as_deref()
            .unwrap_or_else(|| eostudio_core::keys::table_singular(table));
        let resolved = resolve_numbered_key(
            table_lock.as_ref(),
            &mut allocator,
            name,
            prefix,
            id,
            &mut report.conflicts,
            policy,
        );
        let key = resolved.key.clone();
        source_keys.push(key.clone());
        source_ids.push(id);
        if !resolved.write {
            continue;
        }
        seed_lock(&mut project.lock, table, &key, id).map_err(DeepError::Lock)?;
        let clamped = roles::clamp_record_to_schema(
            schema,
            raw,
            &file.path,
            table,
            &id.to_string(),
            &mut report.losses,
        );
        entries.push((key, clamped));
    }

    let order = if id_field.is_some() {
        let mut indices: Vec<usize> = (0..source_keys.len()).collect();
        indices.sort_by_key(|index| source_ids[*index]);
        let expected: Vec<Key> = indices
            .iter()
            .map(|index| source_keys[*index].clone())
            .collect();
        if source_keys == expected {
            None
        } else {
            Some(source_keys)
        }
    } else {
        None
    };

    let converted: Vec<(Key, Record)> = {
        let lookup = crate::eoserv::roles::lock_lookup(&project.lock);
        entries
            .into_iter()
            .map(|(key, raw)| (key, ids_to_refs(&raw, schema, &lookup)))
            .collect()
    };
    for (key, record) in converted {
        project.insert_record(table, key, record);
    }
    Ok(order)
}

/// Imports an attached Deep table (drops, talk), returning the owner-key order
/// override when the file order differs from ascending owner ids.
#[allow(clippy::too_many_arguments)]
fn import_attached(
    file: &DeepFile,
    project: &mut Project,
    report: &mut DeepImportReport,
    schema: &Schema,
    table: &str,
    owner_table: &str,
    owner_field_name: &str,
    records: &[Record],
    policy: ConflictPolicy,
) -> Result<Option<Vec<Key>>, DeepError> {
    let existing_orphans: Vec<Key> = project
        .tables
        .get(table)
        .map(|records| records.keys().cloned().collect())
        .unwrap_or_default();
    let existing_orphan_set: BTreeSet<Key> = existing_orphans.iter().cloned().collect();
    let mut orphan_allocator = KeyAllocator::new(existing_orphans);
    let owner_field = schema
        .field(owner_field_name)
        .or_else(|| find_role(&schema.fields, &Role::Owner))
        .cloned()
        .ok_or_else(|| {
            DeepError::invalid(
                &file.path,
                format!("schema table `{table}` has no owner field `{owner_field_name}`"),
            )
        })?;
    let id_to_key = id_to_key_map(project);
    let lookup =
        |table: &str, id: u32| -> Option<Key> { id_to_key.get(&(table.to_owned(), id)).cloned() };

    let mut order_keys: Vec<Key> = Vec::with_capacity(records.len());
    let mut source_owner_ids: Vec<u32> = Vec::with_capacity(records.len());
    let mut attached_for_owner: BTreeMap<Key, Vec<Record>> = BTreeMap::new();
    let mut standalone: Vec<(Key, Record)> = Vec::new();

    for (index, raw) in records.iter().enumerate() {
        let owner_id = field_int(raw, &owner_field).unwrap_or(0);
        let owner_id_u32 = u32::try_from(owner_id).unwrap_or(0);
        let label = owner_id.to_string();
        let clamped = roles::clamp_record_to_schema(
            schema,
            raw,
            &file.path,
            table,
            &label,
            &mut report.losses,
        );
        let converted = ids_to_refs(&clamped, schema, &lookup);
        let owner_key = project
            .lock
            .table(owner_table)
            .and_then(|lock| u32::try_from(owner_id).ok().and_then(|id| lock.key_of(id)))
            .cloned();
        if let Some(owner_key) = owner_key
            && project
                .tables
                .get(owner_table)
                .is_some_and(|owners| owners.contains_key(&owner_key))
        {
            let existing_attached = project
                .attached
                .get(table)
                .and_then(|owners| owners.get(&owner_key))
                .is_some_and(|records| !records.is_empty());
            source_owner_ids.push(owner_id_u32);
            order_keys.push(owner_key.clone());
            if !report.conflicts.decide(existing_attached, policy) {
                continue;
            }
            attached_for_owner
                .entry(owner_key)
                .or_default()
                .push(converted);
        } else {
            let owner_prefix = project
                .schema(owner_table)
                .and_then(|owner| owner.singular.clone())
                .unwrap_or_else(|| eostudio_core::keys::table_singular(owner_table).to_owned());
            let base =
                KeyAllocator::base_key("", &owner_prefix, u32::try_from(owner_id).unwrap_or(0));
            let key = if existing_orphan_set.contains(&base) {
                if !report.conflicts.decide(true, policy) {
                    source_owner_ids.push(owner_id_u32);
                    order_keys.push(base);
                    continue;
                }
                base
            } else {
                report.conflicts.decide(false, policy);
                orphan_allocator.allocate("", &owner_prefix, u32::try_from(owner_id).unwrap_or(0))
            };
            report.warnings.push(format!(
                "{table} record {index} belongs to missing {owner_table} id {owner_id}; kept standalone as `{key}`"
            ));
            report.losses.push(
                LossEntry::new(
                    "owner-missing",
                    LossAction::Defaulted,
                    &file.path,
                    table,
                    &label,
                    owner_field.name.clone(),
                    format!(
                        "Deep {table} record belongs to an {owner_table} record that is not in the project; kept as a standalone record"
                    ),
                )
                .old(label.clone())
                .new_value(key.to_string()),
            );
            source_owner_ids.push(owner_id_u32);
            order_keys.push(key.clone());
            standalone.push((key, converted));
        }
    }

    let mut indices: Vec<usize> = (0..order_keys.len()).collect();
    indices.sort_by_key(|index| source_owner_ids[*index]);
    let expected: Vec<Key> = indices
        .iter()
        .map(|index| order_keys[*index].clone())
        .collect();
    let order = if order_keys == expected {
        None
    } else {
        Some(order_keys)
    };

    for (owner_key, records) in attached_for_owner {
        project.set_attached(table, &owner_key, records);
    }
    for (key, record) in standalone {
        project.insert_record(table, key, record);
    }
    Ok(order)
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

fn encode_deep_file(
    project: &Project,
    schema: &Schema,
    path: &str,
    manifest_path: Option<&str>,
    records: &[Record],
) -> Result<Vec<u8>, DeepError> {
    let mut bodies = Vec::with_capacity(records.len());
    for record in records {
        bodies.push(
            codec::encode_record(schema, DEEP_LAYOUT, record).map_err(|source| {
                DeepError::Codec {
                    path: path.to_owned(),
                    source,
                }
            })?,
        );
    }
    let chunks: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    let hash = content_hash(&chunks);
    let layout = schema
        .layout(DEEP_LAYOUT)
        .ok_or_else(|| DeepError::invalid(path, "schema has no deep layout"))?;
    let checksum_encodings: Vec<ScalarEncoding> = layout
        .header
        .items
        .iter()
        .filter(|item| item.role == HeaderRole::Checksum)
        .map(|item| item.encoding)
        .collect();
    let meta = manifest_path.and_then(|path| project.manifest.files.get(path));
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
    let version = meta.and_then(|meta| meta.version);
    let header = Header {
        magic: layout.header.magic.clone(),
        checksums,
        record_count: None,
        version,
    };
    codec::encode(schema, DEEP_LAYOUT, &header, records).map_err(|source| DeepError::Codec {
        path: path.to_owned(),
        source,
    })
}

fn owner_label(schema: &Schema, record: &Record, fallback: &str) -> String {
    find_role(&schema.fields, &Role::Owner)
        .and_then(|field| field_int(record, field))
        .map(|value| value.to_string())
        .unwrap_or_else(|| fallback.to_owned())
}

/// Exports the project as Deep server pub files plus the client single-file
/// pubs and any unknown passthrough files.
pub fn export(project: &mut Project) -> Result<DeepExport, DeepError> {
    crate::eoserv::assign_export_ids(project, BuildKind::Deep).map_err(map_eoserv_error)?;
    let mut losses = LossReport::new("export", "project", "deep");
    let export_map = FileMap::for_project(project);
    let mut out: Vec<DeepFile> = Vec::new();

    // Deep client pubs are the single-file vanilla-layout pubs belonging to
    // the Deep build.
    let pub_export = eoserv_pubs::export_for_build(project, &mut losses, BuildKind::Deep)
        .map_err(map_eoserv_error)?;
    out.extend(pub_export.into_iter().map(|file| DeepFile {
        path: file.path,
        bytes: file.bytes,
    }));

    let ids_by_key = collect_export_ids(project);
    let lookup = |table: &str, key: &Key| -> Option<u32> {
        ids_by_key.get(&(table.to_owned(), key.clone())).copied()
    };

    let mut deep_tables: Vec<(String, Schema, FileEntry)> = Vec::new();
    for schema in project.schemas.values() {
        let Some(layout) = schema.layout(DEEP_LAYOUT) else {
            continue;
        };
        if !eostudio_core::schema::resolved_builds(schema, DEEP_LAYOUT, layout)
            .contains(&BuildKind::Deep)
        {
            continue;
        }
        let Some(entry) = eostudio_core::schema::file_entry_for_layout(schema, DEEP_LAYOUT, layout)
        else {
            continue;
        };
        deep_tables.push((schema.table.clone(), schema.clone(), entry));
    }

    for (table, schema, entry) in deep_tables {
        let table = table.as_str();
        let meta_path = if project.manifest.files.contains_key(&entry.file) {
            Some(entry.file.clone())
        } else {
            project
                .manifest
                .files
                .keys()
                .find(|path| {
                    export_map.classify(path).is_some_and(|matched| {
                        matched.table == table && matched.layout == DEEP_LAYOUT
                    })
                })
                .cloned()
        };
        let path = meta_path.clone().unwrap_or_else(|| entry.file.clone());
        roles::report_missing_roles(table, &schema, &path, &mut losses);
        let uses_eof = vanilla::is_eof_pub_schema(&schema, DEEP_LAYOUT);
        let eof = if uses_eof {
            vanilla::eof_record_for_path(
                project,
                &schema,
                table,
                DEEP_LAYOUT,
                &path,
                &export_map,
                &mut losses,
            )
            .map_err(map_vanilla_eof_error)?
        } else {
            None
        };

        if schema.attach_to.is_none() {
            let Some(records) = project.tables.get(table) else {
                if meta_path.is_none() {
                    continue;
                }
                let mut all = Vec::new();
                if let Some(eof) = eof.clone() {
                    all.push(eof);
                }
                let bytes = encode_deep_file(project, &schema, &path, meta_path.as_deref(), &all)?;
                out.push(DeepFile { path, bytes });
                continue;
            };
            if records.is_empty() && meta_path.is_none() {
                continue;
            }
            let mut converted_records = Vec::new();
            if schema.id_field().is_some() {
                let keys = locked_order_keys(project, table, meta_path.as_deref());
                for key in keys {
                    let record = records.get(&key).ok_or_else(|| {
                        DeepError::invalid(
                            &path,
                            format!("missing record `{key}` in table `{table}`"),
                        )
                    })?;
                    let id = project
                        .lock
                        .table(table)
                        .and_then(|lock| lock.id_of(&key))
                        .ok_or_else(|| {
                            DeepError::invalid(
                                &path,
                                format!("no locked id for `{key}` in table `{table}`"),
                            )
                        })?;
                    let mut converted =
                        refs_to_ids(record, &schema, &lookup).map_err(|source| DeepError::Ref {
                            path: format!("{table}[{key}]"),
                            source,
                        })?;
                    converted = roles::clamp_record_to_schema(
                        &schema,
                        &converted,
                        &path,
                        table,
                        key.as_str(),
                        &mut losses,
                    );
                    if let Some(id_field) = schema.id_field() {
                        converted.insert(id_field.name.clone(), Value::Int(i64::from(id)));
                    }
                    if table == "drops" {
                        let label = owner_label(&schema, &converted, key.as_str());
                        drops::report_export_losses(
                            &schema,
                            &converted,
                            &path,
                            table,
                            &label,
                            &mut losses,
                        );
                    }
                    converted_records.push(converted);
                }
            } else {
                // Positional table: ids are 1-based positions, gaps are blanks.
                let table_lock = project.lock.table(table);
                let max_id = table_lock
                    .and_then(|lock| lock.iter_by_id().last().map(|(id, _)| id))
                    .unwrap_or(0);
                crate::vanilla::check_positional_record_limit(project, &schema, DEEP_LAYOUT, &path)
                    .map_err(|message| DeepError::invalid(table, message))?;
                let mut slots: Vec<Option<Key>> = vec![None; max_id as usize];
                if let Some(lock) = table_lock {
                    for (id, key) in lock.iter_by_id() {
                        if id >= 1 {
                            slots[(id - 1) as usize] = Some(key.clone());
                        }
                    }
                }
                for slot in slots {
                    let (label, record) = match slot {
                        Some(key) => {
                            let record = records.get(&key).ok_or_else(|| {
                                DeepError::invalid(
                                    &path,
                                    format!("missing record `{key}` in table `{table}`"),
                                )
                            })?;
                            (key.to_string(), record.clone())
                        }
                        None => ("placeholder".to_owned(), default_record(&schema)),
                    };
                    let mut converted =
                        refs_to_ids(&record, &schema, &lookup).map_err(|source| {
                            DeepError::Ref {
                                path: format!("{table}[{label}]"),
                                source,
                            }
                        })?;
                    converted = roles::clamp_record_to_schema(
                        &schema,
                        &converted,
                        &path,
                        table,
                        &label,
                        &mut losses,
                    );
                    converted_records.push(converted);
                }
            }
            if let Some(eof) = eof.clone() {
                converted_records.push(eof);
            }
            let bytes = encode_deep_file(
                project,
                &schema,
                &path,
                meta_path.as_deref(),
                &converted_records,
            )?;
            out.push(DeepFile { path, bytes });
        } else {
            let Some(attachment) = schema.attach_to.clone() else {
                continue;
            };
            let owner_table = attachment.table.as_str();
            let owner_field_name = attachment.owner_field.as_str();

            struct Group {
                owner_id: u32,
                records: Vec<Record>,
            }
            let mut groups: BTreeMap<Key, Group> = BTreeMap::new();
            if let Some(owners) = project.attached.get(table) {
                for (owner_key, records) in owners {
                    if records.is_empty() {
                        continue;
                    }
                    let owner_id = project
                        .lock
                        .table(owner_table)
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
            if let Some(standalone) = project.tables.get(table) {
                for (key, record) in standalone {
                    let owner_id = match record.get(owner_field_name) {
                        Some(Value::Ref(RefValue::Dangling(id))) => *id,
                        Some(Value::Ref(RefValue::Key(key))) => project
                            .lock
                            .table(owner_table)
                            .and_then(|lock| lock.id_of(key))
                            .unwrap_or(0),
                        Some(Value::Ref(RefValue::None)) => 0,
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
            if groups.is_empty() && meta_path.is_none() {
                continue;
            }

            let order_override = meta_path
                .as_deref()
                .and_then(|path| project.manifest.files.get(path))
                .and_then(|meta| meta.order.clone());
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
            ordered_keys.sort_by_key(|key| (groups[key].owner_id, key.clone()));
            for key in ordered_keys {
                let group = &groups[&key];
                let start = emitted.get(&key).copied().unwrap_or(0);
                for record in group.records.iter().skip(start) {
                    flattened.push((key.clone(), record.clone()));
                }
            }

            let mut converted_records = Vec::with_capacity(flattened.len());
            for (group_key, record) in flattened {
                let converted =
                    refs_to_ids(&record, &schema, &lookup).map_err(|source| DeepError::Ref {
                        path: format!("{table}[{group_key}]"),
                        source,
                    })?;
                let label = owner_label(&schema, &converted, group_key.as_str());
                let converted = roles::clamp_record_to_schema(
                    &schema,
                    &converted,
                    &path,
                    table,
                    &label,
                    &mut losses,
                );
                if table == "drops" {
                    drops::report_export_losses(
                        &schema,
                        &converted,
                        &path,
                        table,
                        &label,
                        &mut losses,
                    );
                }
                converted_records.push(converted);
            }
            if let Some(eof) = eof.clone() {
                converted_records.push(eof);
            }
            let bytes = encode_deep_file(
                project,
                &schema,
                &path,
                meta_path.as_deref(),
                &converted_records,
            )?;
            out.push(DeepFile { path, bytes });
        }
    }

    for (path, bytes) in maps::export(project, &mut losses)? {
        out.push(DeepFile { path, bytes });
    }
    for (path, bytes) in quests::export(project, &mut losses)? {
        out.push(DeepFile { path, bytes });
    }

    // Unknown files kept verbatim under passthrough/deep/.
    for (relative, bytes) in &project.passthrough {
        let Some(rest) = relative.strip_prefix("deep/") else {
            continue;
        };
        if export_map
            .classify_for_build(rest, BuildKind::Deep)
            .is_some()
            || maps::classify_path(rest).is_some()
            || quests::classify_path(rest).is_some()
        {
            continue;
        }
        out.push(DeepFile {
            path: rest.to_owned(),
            bytes: bytes.clone(),
        });
    }

    out.sort_by(|left, right| left.path.cmp(&right.path));
    let mut seen = BTreeSet::new();
    out.retain(|file| seen.insert(file.path.clone()));
    project.mark_lock_dirty();
    Ok(DeepExport { files: out, losses })
}

// ---------------------------------------------------------------------------
// Detection
// ---------------------------------------------------------------------------

/// Tries every built-in preset's layout for each recognised Deep file and
/// returns the preset that parses all of them cleanly. A file that parses in
/// no preset fails with its path and codec error (which carries the byte
/// offset and field path).
pub fn detect(files: &[DeepFile]) -> Result<DeepDetection, DeepError> {
    let normalized = normalize_files(files);
    let preset_names = presets::preset_names();
    let preset_maps: Vec<(&str, Vec<Schema>, FileMap)> = preset_names
        .iter()
        .map(|preset| {
            let schemas = presets::load(preset);
            let map = FileMap::from_schemas(schemas.iter());
            (*preset, schemas, map)
        })
        .collect();
    let mut checked = 0usize;
    let mut common: Option<BTreeSet<String>> = None;
    let mut failures: Vec<String> = Vec::new();

    for file in &normalized {
        let mut any_path = false;
        let mut matched: BTreeSet<String> = BTreeSet::new();
        let mut file_failures: Vec<String> = Vec::new();
        for (preset, schemas, map) in &preset_maps {
            let Some(matched_file) = map.classify_for_build(&file.path, BuildKind::Deep) else {
                continue;
            };
            any_path = true;
            let Some(schema) = schemas
                .iter()
                .find(|schema| schema.table == matched_file.table)
            else {
                file_failures.push(format!(
                    "{preset}: no schema for table `{}`",
                    matched_file.table
                ));
                continue;
            };
            match codec::decode(schema, &matched_file.layout, &file.bytes) {
                Ok(_) => {
                    matched.insert((*preset).to_owned());
                }
                Err(error) => file_failures.push(format!("{preset}: {error}")),
            }
        }
        if !any_path {
            continue;
        }
        checked += 1;
        if matched.is_empty() {
            failures.push(format!("{}: {}", file.path, file_failures.join("; ")));
        }
        common = Some(match common {
            None => matched,
            Some(previous) => previous.intersection(&matched).cloned().collect(),
        });
    }

    if checked == 0 {
        return Err(DeepError::Detect(
            "no Deep files found to detect a schema preset".to_owned(),
        ));
    }
    let candidates = common.unwrap_or_default();
    if !failures.is_empty() || candidates.is_empty() {
        if failures.is_empty() {
            failures.push("no schema preset parses every Deep file cleanly".to_owned());
        }
        return Err(DeepError::Detect(failures.join("; ")));
    }
    if candidates.len() > 1 && candidates.contains(presets::DEFAULT_PRESET) {
        let names = candidates.into_iter().collect::<Vec<_>>();
        let note = match names.as_slice() {
            [first, second] => format!(
                "Both {first} and {second} can read the Deep files; using {}",
                presets::DEFAULT_PRESET
            ),
            names => format!(
                "{} all parse the Deep files; using {}",
                names.join(", "),
                presets::DEFAULT_PRESET
            ),
        };
        return Ok(DeepDetection {
            preset: presets::DEFAULT_PRESET.to_owned(),
            notes: vec![note],
        });
    }
    let preset = candidates
        .into_iter()
        .next()
        .ok_or_else(|| DeepError::Detect("no schema preset matched".to_owned()))?;
    Ok(DeepDetection {
        preset,
        notes: Vec::new(),
    })
}

/// Builds a default record for tests and callers that need placeholder
/// records in a Deep table.
pub fn blank_record(schema: &Schema) -> Record {
    let blank = default_record(schema);
    let lookup = |_: &str, _: &Key| None;
    refs_to_ids(&blank, schema, &lookup).unwrap_or(blank)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_only_duplicate_deep_paths_are_rejected() {
        let mut project = Project::from_preset("0.3.x", "Case").unwrap();
        let error = import(
            &[
                DeepFile {
                    path: "PUB/SERV_SHOPS.EPF".into(),
                    bytes: vec![1, 2, 3],
                },
                DeepFile {
                    path: "pub/serv_shops.epf".into(),
                    bytes: vec![1, 2, 3],
                },
            ],
            &mut project,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("PUB/SERV_SHOPS.EPF"), "{error}");
        assert!(error.contains("pub/serv_shops.epf"), "{error}");
        assert!(error.contains("differ only in case"), "{error}");
    }
}
