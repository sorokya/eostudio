//! EOSERV/etheos client pubs (`pub/dat001.eif`, `dtn001.enf`, `dsl001.esf`,
//! `dat001.ecf`): single-file public tables with the Vanilla record layouts.
//!
//! Citations:
//! - eo-verity `docs/server/EOSERV_IMPORT.md` §4.1-4.2: EIF/ENF/ESF/ECF
//!   records are byte-for-byte the original layouts; EOSERV keeps one file
//!   per kind (`../etheos/config/files.ini:9-12`,
//!   `../etheos/src/eoserv_config.cpp:71-74`), and the header checksum is the
//!   random signature the server passes through.
//! - `../etheos/src/eodata.cpp:25-130, 151-218, 239-329, 344-405`: the reader
//!   and its trailing `eof` record pop.
//! - The record codec and header checksum reuse are the same as
//!   `crate::vanilla` (DESIGN.md §4.6).

use std::collections::BTreeMap;

use eostudio_core::keys::{Key, KeyAllocator};
use eostudio_core::project::{BinaryFileMeta, Project};
use eostudio_core::record::{
    Record, RefValue, Value, record_from_toml_table, record_to_toml_table, refs_to_ids,
};
use eostudio_core::schema::{Role, Schema};

use crate::ConflictPolicy;
use crate::codec;
use crate::conflict::{resolve_key, seed_lock};
use crate::loss::LossReport;

use super::{
    EoservError, EoservFile, EoservImportReport, ExportIds, blank_record, encode_pub,
    to_numeric_record, to_project_refs,
};

/// The four client pub tables and the single-file paths EOSERV ships.
pub const PUB_PATHS: &[(&str, &str)] = &[
    ("items", "pub/dat001.eif"),
    ("npcs", "pub/dtn001.enf"),
    ("spells", "pub/dsl001.esf"),
    ("classes", "pub/dat001.ecf"),
];

/// The canonical EOSERV path for a client pub table.
pub fn pub_path(table: &str) -> Option<&'static str> {
    PUB_PATHS
        .iter()
        .find(|(name, _)| *name == table)
        .map(|(_, path)| *path)
}

/// Classifies an EOSERV pub path (`pub/dat001.eif`, ...) to its table.
pub fn table_for_path(path: &str) -> Option<&'static str> {
    let normalized = path.replace('\\', "/");
    let table = crate::vanilla::table_for_path(&normalized)?;
    match table {
        "items" | "npcs" | "spells" | "classes" => Some(table),
        _ => None,
    }
}

fn schema_name_field(schema: &Schema) -> Option<&eostudio_core::schema::Field> {
    schema.fields.iter().find(|field| field.role(&Role::Name))
}

fn record_name<'a>(record: &'a Record, field: Option<&'a eostudio_core::schema::Field>) -> &'a str {
    field
        .and_then(|field| match record.get(&field.name) {
            Some(Value::Str(name)) => Some(name.as_str()),
            _ => None,
        })
        .unwrap_or("")
}

fn bodies_hash(schema: &Schema, records: &[Record]) -> Result<String, codec::CodecError> {
    let mut bodies = Vec::with_capacity(records.len());
    for record in records {
        bodies.push(codec::encode_record(schema, "vanilla", record)?);
    }
    let chunks: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    Ok(eostudio_core::project::content_hash(&chunks))
}

fn collect_dangling_warnings(
    record: &Record,
    table: &str,
    key: &str,
    path: &str,
    out: &mut Vec<String>,
) {
    for (field, value) in record {
        collect_value_dangling(value, table, key, &format!("{path}{field}"), out);
    }
}

fn collect_value_dangling(
    value: &Value,
    table: &str,
    key: &str,
    path: &str,
    out: &mut Vec<String>,
) {
    match value {
        Value::Ref(RefValue::Dangling(id)) => out.push(format!(
            "dangling reference {table}[{key}].{path} -> id {id}"
        )),
        Value::List(values) => {
            for (index, value) in values.iter().enumerate() {
                collect_value_dangling(value, table, key, &format!("{path}[{index}]"), out);
            }
        }
        Value::Struct(inner) => {
            for (field, value) in inner {
                collect_value_dangling(value, table, key, &format!("{path}.{field}"), out);
            }
        }
        _ => {}
    }
}

/// Imports EOSERV client pub files into the project.
pub(crate) fn import(
    files: &[EoservFile],
    project: &mut Project,
    report: &mut EoservImportReport,
    policy: ConflictPolicy,
) -> Result<(), EoservError> {
    if files.is_empty() {
        return Ok(());
    }
    let mut grouped: BTreeMap<&'static str, Vec<&EoservFile>> = BTreeMap::new();
    for file in files {
        let Some(table) = table_for_path(&file.path) else {
            continue;
        };
        grouped.entry(table).or_default().push(file);
    }

    struct PendingTable {
        table: &'static str,
        path: String,
        entries: Vec<(Key, Record)>,
        content_hash: String,
        checksums: Vec<i64>,
        version: Option<i64>,
        eof: Option<toml::Table>,
    }
    let mut pending_tables: Vec<PendingTable> = Vec::new();

    for (table, mut group) in grouped {
        group.sort_by(|left, right| left.path.cmp(&right.path));
        let schema = project
            .schema(table)
            .cloned()
            .ok_or_else(|| EoservError::MissingSchema {
                table: table.to_owned(),
            })?;
        let output_path = pub_path(table)
            .ok_or_else(|| EoservError::invalid(table, "no EOSERV pub path"))?
            .to_owned();
        let mut combined: Vec<Record> = Vec::new();
        let mut checksums = Vec::new();
        let mut version = None;
        for file in &group {
            let (header, records) =
                codec::decode(&schema, "vanilla", &file.bytes).map_err(|source| {
                    EoservError::Codec {
                        path: file.path.clone(),
                        source,
                    }
                })?;
            if checksums.is_empty() {
                checksums = header.checksums.clone();
                version = header.version;
            }
            combined.extend(records);
        }
        let content_hash =
            bodies_hash(&schema, &combined).map_err(|source| EoservError::Codec {
                path: output_path.clone(),
                source,
            })?;

        let name_field = schema_name_field(&schema).cloned();
        if name_field.is_none() {
            super::roles::missing_role(
                &mut report.losses,
                &output_path,
                table,
                "",
                "name",
                "schema has no field with the `name` role; pub records use numeric fallback keys",
            );
        }
        // The trailing `eof` record is an export artifact, not data
        // (../etheos/src/eodata.cpp pops it when its name is exactly `eof`).
        let mut eof = None;
        if combined
            .last()
            .is_some_and(|record| record_name(record, name_field.as_ref()) == "eof")
        {
            eof = combined.pop().map(|record| record_to_toml_table(&record));
        }

        let existing: Vec<Key> = project
            .tables
            .get(table)
            .map(|records| records.keys().cloned().collect())
            .unwrap_or_default();
        let existing_set: std::collections::BTreeSet<Key> = existing.iter().cloned().collect();
        let mut allocator = KeyAllocator::new(existing);
        let mut entries = Vec::with_capacity(combined.len());
        for (index, record) in combined.into_iter().enumerate() {
            let id = super::positional_id(index);
            let name = record_name(&record, name_field.as_ref());
            let Some(key) = resolve_key(
                &existing_set,
                &mut allocator,
                name,
                super::table_singular(table),
                id,
                &mut report.conflicts,
                policy,
            ) else {
                continue;
            };
            seed_lock(&mut project.lock, table, &key, id).map_err(EoservError::Lock)?;
            entries.push((key, record));
        }
        report.counts.insert(table.to_owned(), entries.len());
        // Keep the source path when it is canonical; EOSERV ships one file.
        let _ = output_path;
        pending_tables.push(PendingTable {
            table,
            path: group
                .first()
                .map(|file| file.path.clone())
                .unwrap_or_default(),
            entries,
            content_hash,
            checksums,
            version,
            eof,
        });
    }

    // All pub ids are locked now, so references between the four tables
    // resolve to keys.
    for pending in pending_tables {
        let schema =
            project
                .schema(pending.table)
                .cloned()
                .ok_or_else(|| EoservError::MissingSchema {
                    table: pending.table.to_owned(),
                })?;
        for (key, raw) in pending.entries {
            let record = to_project_refs(&raw, &schema, project);
            collect_dangling_warnings(
                &record,
                pending.table,
                key.as_str(),
                "",
                &mut report.warnings,
            );
            project.insert_record(pending.table, key, record);
        }
        let canonical = pub_path(pending.table)
            .ok_or_else(|| EoservError::invalid(pending.table, "no EOSERV pub path"))?
            .to_owned();
        let eof = pending.eof;
        // Use the canonical path as the manifest key so export finds the
        // header signatures even when a source used a numbered part.
        let _ = pending.path;
        if report
            .conflicts
            .decide(project.manifest.files.contains_key(&canonical), policy)
        {
            project.manifest.files.insert(
                canonical,
                BinaryFileMeta {
                    checksums: pending.checksums,
                    version: pending.version,
                    content_hash: pending.content_hash,
                    order: None,
                    eof,
                },
            );
        }
    }
    project.mark_manifest_dirty();
    project.mark_lock_dirty();
    Ok(())
}

fn eof_record(
    project: &Project,
    schema: &Schema,
    path: &str,
) -> Result<Option<Record>, EoservError> {
    let meta = project.manifest.files.get(path);
    if let Some(meta) = meta {
        let Some(eof) = &meta.eof else {
            return Ok(None);
        };
        let record = record_from_toml_table(eof, schema).map_err(|message| {
            EoservError::invalid(path, format!("invalid `eof` metadata: {message}"))
        })?;
        let lookup = |table: &str, key: &eostudio_core::keys::Key| -> Option<u32> {
            project.lock.table(table).and_then(|lock| lock.id_of(key))
        };
        let converted =
            refs_to_ids(&record, schema, &lookup).map_err(|source| EoservError::Ref {
                path: path.to_owned(),
                source,
            })?;
        return Ok(Some(converted));
    }
    // A new file gets the trailing `eof` record EOSERV/etheos uses.
    let mut record = blank_record(schema);
    if let Some(field) = schema_name_field(schema) {
        record.insert(field.name.clone(), Value::Str("eof".to_owned()));
    }
    Ok(Some(record))
}

/// Exports the client pub tables as EOSERV single-file pubs.
pub(crate) fn export(
    project: &mut Project,
    _ids: &ExportIds,
    losses: &mut LossReport,
) -> Result<Vec<EoservFile>, EoservError> {
    let mut out = Vec::new();
    for (table, path) in PUB_PATHS {
        let Some(schema) = project.schema(table).cloned() else {
            losses.push(crate::loss::LossEntry::new(
                "missing-table",
                crate::loss::LossAction::Dropped,
                "",
                *table,
                "",
                "table",
                "project schema has no table for this client pub; file omitted",
            ));
            continue;
        };
        let has_records = project
            .tables
            .get(*table)
            .is_some_and(|records| !records.is_empty());
        let has_source_meta = project
            .manifest
            .files
            .keys()
            .any(|candidate| table_for_path(candidate) == Some(*table));
        if !has_records && !has_source_meta {
            continue;
        }
        let mut slots: BTreeMap<u32, eostudio_core::keys::Key> = BTreeMap::new();
        if let Some(lock) = project.lock.table(table) {
            for (id, key) in lock.iter_by_id() {
                slots.insert(id, key.clone());
            }
        }
        // Build placeholder slots up to the highest locked id so numeric ids
        // never shift (DESIGN.md §4.3).
        let max_id = slots.keys().next_back().copied().unwrap_or(0);
        let mut records = Vec::with_capacity(max_id as usize);
        for id in 1..=max_id {
            match slots.get(&id) {
                Some(key) => {
                    let record = project
                        .tables
                        .get(*table)
                        .and_then(|records| records.get(key))
                        .ok_or_else(|| {
                            EoservError::invalid(*table, format!("missing record `{key}`"))
                        })?;
                    records.push(to_numeric_record(record, &schema, project, path)?);
                }
                None => records.push(blank_record(&schema)),
            }
        }
        if let Some(eof) = eof_record(project, &schema, path)? {
            records.push(eof);
        }
        let bytes = encode_pub(project, &schema, path, &records)?;
        out.push(EoservFile {
            path: (*path).to_owned(),
            bytes,
        });
    }
    Ok(out)
}
