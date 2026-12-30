//! Deep (EoPub `serv_*.epf`) server data import and export (DESIGN.md §5,
//! §11 M9; `docs/milestones/M9.md` task B).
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
use eostudio_core::schema::{HeaderRole, Role, ScalarEncoding, Schema};
use thiserror::Error;

use crate::ConflictPolicy;
use crate::codec::{self, CodecError, Header};
use crate::conflict::seed_lock;
use crate::eoserv::pubs as eoserv_pubs;
use crate::eoserv::roles::{field_int, find_role};
use crate::eoserv::{EoservError, EoservFile, EoservImportReport, ExportIds};
use crate::loss::{LossAction, LossEntry, LossReport};

pub mod drops;
pub mod maps;
pub mod quests;
pub mod roles;

/// The layout name every Deep record file uses in the schema presets.
pub const DEEP_LAYOUT: &str = "deep";

/// The five Deep server pub files and their schema tables, in canonical order.
/// Names and magic bytes are the official EoPub editor's `serv_*.epf` export (loader reference `../reoserv/src/utils/load_*_file.rs`).
pub const SERVER_FILES: &[(&str, &str)] = &[
    ("shops", "serv_shops.epf"),
    ("skill_masters", "serv_trainers.epf"),
    ("drops", "serv_drops.epf"),
    ("inns", "serv_inns.epf"),
    ("talk", "serv_chats.epf"),
];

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

/// The canonical Deep file name for a server table.
pub fn file_name(table: &str) -> Option<&'static str> {
    SERVER_FILES
        .iter()
        .find(|(name, _)| *name == table)
        .map(|(_, file)| *file)
}

/// The canonical Deep path under a data directory (`data/pub/serv_*.epf`,
/// matching the EoPub loader's `File::open("data/pub/serv_shops.epf")`).
pub fn canonical_path(table: &str) -> Option<String> {
    file_name(table).map(|name| format!("pub/{name}"))
}

/// Classifies a Deep path to its schema table by basename, so a flat
/// `serv_shops.epf` or a `data/pub/serv_shops.epf` path both work.
///
/// The app's Import dialog accepts files from any folder and maps them itself.
pub fn table_for_path(path: &str) -> Option<&'static str> {
    let normalized = path.replace('\\', "/");
    let name = normalized
        .rsplit('/')
        .next()
        .unwrap_or(&normalized)
        .to_ascii_lowercase();
    SERVER_FILES
        .iter()
        .find(|(_, file)| *file == name)
        .map(|(table, _)| *table)
}

/// Classifies a Deep server path that the folder importer reads: directly in
/// the source root or directly in `pub/`.
pub fn import_table_for_path(path: &str) -> Option<&'static str> {
    if !crate::paths::is_root_or_pub_file(path) {
        return None;
    }
    table_for_path(path)
}

/// Whether `path` is one of the Deep data files the importer reads.
///
/// Matching ignores ASCII case of folders, file names and extensions.
pub fn recognizes_data(path: &str) -> bool {
    import_table_for_path(path).is_some()
        || eoserv_pubs::import_table_for_path(path).is_some()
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

fn fallback_prefix(table: &str) -> &'static str {
    match table {
        "shops" => "shop",
        "skill_masters" => "skill_master",
        "drops" => "drop",
        "inns" => "inn",
        "talk" => "talk",
        _ => "record",
    }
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

fn bodies_hash(schema: &Schema, records: &[Record]) -> Result<String, CodecError> {
    let mut bodies = Vec::with_capacity(records.len());
    for record in records {
        bodies.push(codec::encode_record(schema, DEEP_LAYOUT, record)?);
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
    let mut server_files: Vec<DeepFile> = Vec::new();
    let mut passthrough: Vec<DeepFile> = Vec::new();
    let mut seen_tables: BTreeSet<&'static str> = BTreeSet::new();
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

    for file in &normalized {
        let original = file.path.clone();
        let lower = crate::paths::lower_path(&original);
        if let Some(table) = import_table_for_path(&original) {
            claim_data(&mut seen_data, &format!("server:{table}"), &original)?;
            if !seen_tables.insert(table) {
                return Err(DeepError::invalid(
                    &original,
                    format!("duplicate Deep file for table `{table}`"),
                ));
            }
            server_files.push(file.clone());
        } else if let Some(table) = eoserv_pubs::import_table_for_path(&original) {
            let canonical = eoserv_pubs::pub_path(table)
                .map(str::to_owned)
                .unwrap_or_else(|| lower.clone());
            claim_data(&mut seen_data, &canonical, &original)?;
            pub_files.push(EoservFile {
                path: original,
                bytes: file.bytes.clone(),
            });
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
        eoserv_pubs::import(&pub_files, project, &mut pub_report, policy)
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

    for file in &server_files {
        import_server_file(file, project, &mut report, policy)?;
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
    project: &mut Project,
    report: &mut DeepImportReport,
    policy: ConflictPolicy,
) -> Result<(), DeepError> {
    let table = import_table_for_path(&file.path)
        .ok_or_else(|| DeepError::invalid(&file.path, "not a Deep server file"))?;
    let schema = project
        .schema(table)
        .cloned()
        .ok_or_else(|| DeepError::MissingSchema {
            table: table.to_owned(),
        })?;
    let (header, records) =
        codec::decode(&schema, DEEP_LAYOUT, &file.bytes).map_err(|source| DeepError::Codec {
            path: file.path.clone(),
            source,
        })?;
    let content_hash = bodies_hash(&schema, &records).map_err(|source| DeepError::Codec {
        path: file.path.clone(),
        source,
    })?;
    roles::report_missing_roles(table, &schema, &file.path, &mut report.losses);

    // Store the standard lower-case path in the manifest so export writes the
    // standard file name, while messages keep the user's source path.
    let manifest_path = crate::paths::lower_path(&file.path);
    let write_manifest = report
        .conflicts
        .decide(project.manifest.files.contains_key(&manifest_path), policy);
    if write_manifest {
        // A new source path replaces any previous manifest entry for the same
        // table so export writes the file back where it came from.
        project
            .manifest
            .files
            .retain(|path, _| table_for_path(path) != Some(table));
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
                eof: None,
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
    let existing_set: BTreeSet<Key> = existing.iter().cloned().collect();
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
        let base = KeyAllocator::base_key(name, fallback_prefix(table), id);
        let key = if existing_set.contains(&base) {
            if !report.conflicts.decide(true, policy) {
                source_keys.push(base);
                source_ids.push(id);
                continue;
            }
            base
        } else {
            report.conflicts.decide(false, policy);
            allocator.allocate(name, fallback_prefix(table), id)
        };
        seed_lock(&mut project.lock, table, &key, id).map_err(DeepError::Lock)?;
        let clamped = roles::clamp_record_to_schema(
            schema,
            raw,
            &file.path,
            table,
            &id.to_string(),
            &mut report.losses,
        );
        source_keys.push(key.clone());
        source_ids.push(id);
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
    let mut attached_for_owner: Vec<(Key, Record)> = Vec::new();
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
            attached_for_owner.push((owner_key, converted));
        } else {
            let base = KeyAllocator::base_key(
                "",
                fallback_prefix(owner_table),
                u32::try_from(owner_id).unwrap_or(0),
            );
            let key = if existing_orphan_set.contains(&base) {
                if !report.conflicts.decide(true, policy) {
                    source_owner_ids.push(owner_id_u32);
                    order_keys.push(base);
                    continue;
                }
                base
            } else {
                report.conflicts.decide(false, policy);
                orphan_allocator.allocate(
                    "",
                    fallback_prefix(owner_table),
                    u32::try_from(owner_id).unwrap_or(0),
                )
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

    for (owner_key, record) in attached_for_owner {
        project.set_attached(table, &owner_key, vec![record]);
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
    crate::eoserv::assign_export_ids(project);
    let mut losses = LossReport::new("export", "project", "deep");
    let mut out: Vec<DeepFile> = Vec::new();

    // Deep client pubs are the EOSERV single-file vanilla-layout pubs.
    let empty_ids = ExportIds {
        by_key: BTreeMap::new(),
    };
    let pub_files =
        eoserv_pubs::export(project, &empty_ids, &mut losses).map_err(map_eoserv_error)?;
    out.extend(pub_files.into_iter().map(|file| DeepFile {
        path: file.path,
        bytes: file.bytes,
    }));

    let ids_by_key = collect_export_ids(project);
    let lookup = |table: &str, key: &Key| -> Option<u32> {
        ids_by_key.get(&(table.to_owned(), key.clone())).copied()
    };

    for (table, _) in SERVER_FILES {
        let table = *table;
        let Some(schema) = project.schema(table).cloned() else {
            losses.push(LossEntry::new(
                "missing-table",
                LossAction::Dropped,
                "",
                table,
                "",
                "table",
                "project schema has no table for this Deep file; the file is omitted",
            ));
            continue;
        };
        let meta_path = project
            .manifest
            .files
            .keys()
            .find(|path| table_for_path(path) == Some(table))
            .cloned();
        let path = match &meta_path {
            Some(path) => path.clone(),
            None => canonical_path(table).ok_or_else(|| {
                DeepError::invalid(table, "no canonical Deep file path for table")
            })?,
        };
        roles::report_missing_roles(table, &schema, &path, &mut losses);

        if schema.attach_to.is_none() {
            let Some(records) = project.tables.get(table) else {
                if meta_path.is_none() {
                    continue;
                }
                let bytes = encode_deep_file(project, &schema, &path, meta_path.as_deref(), &[])?;
                out.push(DeepFile { path, bytes });
                continue;
            };
            if records.is_empty() && meta_path.is_none() {
                continue;
            }
            let keys = locked_order_keys(project, table, meta_path.as_deref());
            let mut converted_records = Vec::with_capacity(keys.len());
            for key in keys {
                let record = records.get(&key).ok_or_else(|| {
                    DeepError::invalid(&path, format!("missing record `{key}` in table `{table}`"))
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
        if import_table_for_path(rest).is_some()
            || eoserv_pubs::import_table_for_path(rest).is_some()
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
    let presets = presets::preset_names();
    let mut checked = 0usize;
    let mut common: Option<BTreeSet<String>> = None;
    let mut failures: Vec<String> = Vec::new();

    for file in &normalized {
        let (table, layout) = if let Some(table) = import_table_for_path(&file.path) {
            (table.to_owned(), DEEP_LAYOUT)
        } else if let Some(table) = eoserv_pubs::import_table_for_path(&file.path) {
            (table.to_owned(), crate::vanilla::VANILLA_LAYOUT)
        } else {
            continue;
        };
        checked += 1;
        let mut matched: BTreeSet<String> = BTreeSet::new();
        let mut file_failures: Vec<String> = Vec::new();
        for preset in presets {
            let Some(schema) = presets::load_table(preset, &table) else {
                file_failures.push(format!("{preset}: no schema for table `{table}`"));
                continue;
            };
            match codec::decode(&schema, layout, &file.bytes) {
                Ok(_) => {
                    matched.insert((*preset).to_owned());
                }
                Err(error) => file_failures.push(format!("{preset}: {error}")),
            }
        }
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
