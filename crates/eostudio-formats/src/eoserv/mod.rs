//! EOSERV/etheos server data import and export (DESIGN.md §5, §11 M9;
//! `docs/milestones/M9.md` task A).
//!
//! The source formats are the EOSERV/etheos data folder:
//! - single-file client pubs `pub/dat001.eif`, `pub/dtn001.enf`,
//!   `pub/dsl001.esf`, `pub/dat001.ecf` (`../etheos/src/eodata.cpp`,
//!   `../etheos/config/files.ini:9-12`);
//! - `shops.ini`, `skills.ini`, `drops.ini`, `home.ini`, `speech.ini` and
//!   `formulas.ini` (`../etheos/src/world.cpp:397-403`,
//!   `../etheos/src/npc_data.cpp`, `../etheos/src/config.cpp`).
//!
//! Exact mappings are cited in each module (eo-verity
//! `docs/server/EOSERV_IMPORT.md` §4-5, etheos sources/data, and the M4.5
//! `eostudio_core::eoserv_formulas` converter). Source INI bytes are kept in
//! the project's passthrough tree under `eoserv/` as templates so comments,
//! key order and formatting survive an EOSERV → project → EOSERV round trip;
//! unknown source files are kept there verbatim too. Nothing is written to
//! the source folder.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value, default_record, ids_to_refs, refs_to_ids};
use eostudio_core::schema::{Field, ScalarEncoding, Schema};
use thiserror::Error;

use crate::codec::{self, CodecError, Header};
use crate::loss::LossReport;

pub mod drops;
pub mod formulas;
pub mod home;
pub mod ini;
pub mod maps;
pub mod pubs;
pub mod quests;
pub mod roles;
pub mod shops;
pub mod skills;
pub mod speech;

/// One in-memory EOSERV file with a forward-slash relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EoservFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// What an EOSERV import read and wrote.
#[derive(Debug, Clone, Default)]
pub struct EoservImportReport {
    /// Record counts per schema table and per INI source file.
    pub counts: BTreeMap<String, usize>,
    pub warnings: Vec<String>,
    /// Original paths kept under `passthrough/eoserv/` (unknown files).
    pub passthrough: Vec<String>,
    pub losses: LossReport,
    pub conflicts: crate::ConflictCounts,
    /// References that still point at no record after the linking pass.
    pub dangling_refs: Vec<eostudio_core::link::DanglingRef>,
    /// What the project-wide linking pass linked and what is still dangling.
    pub link: eostudio_core::link::LinkReport,
}

/// Files and loss report produced by an EOSERV export.
#[derive(Debug, Clone)]
pub struct EoservExport {
    pub files: Vec<EoservFile>,
    pub losses: LossReport,
}

#[derive(Debug, Error)]
pub enum EoservError {
    #[error("{0}")]
    Ini(#[from] ini::IniError),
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
    #[error("{file}:{line}: {message}")]
    Line {
        file: String,
        line: usize,
        message: String,
    },
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("schema table `{table}` is missing from the project")]
    MissingSchema { table: String },
    #[error("id lock: {0}")]
    Lock(String),
    #[error("text: {0}")]
    Text(String),
}

impl EoservError {
    pub fn line(file: impl Into<String>, line: usize, message: impl Into<String>) -> Self {
        Self::Line {
            file: file.into(),
            line,
            message: message.into(),
        }
    }

    pub fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Invalid {
            path: path.into(),
            message: message.into(),
        }
    }
}

/// The six EOSERV/etheos INI files, in canonical output order.
pub const EOSERV_INI_FILES: &[&str] = &[
    "shops.ini",
    "skills.ini",
    "drops.ini",
    "home.ini",
    "speech.ini",
    "formulas.ini",
];

/// The template path under the project's `passthrough/` tree.
pub fn template_path(name: &str) -> String {
    format!("eoserv/{name}")
}

/// Whether `path` is one of the EOSERV data files the importer reads.
///
/// Matching ignores ASCII case of folders, file names and extensions.
pub fn recognizes_data(path: &str) -> bool {
    if pubs::import_table_for_path(path).is_some()
        || maps::classify_etheos_path(path).is_some()
        || quests::classify_eoserv_path(path).is_some()
    {
        return true;
    }
    let lower = crate::paths::lower_path(path);
    !lower.contains('/') && EOSERV_INI_FILES.contains(&lower.as_str())
}

/// Parse a signed integer from an INI field, with a `file:line` error.
pub fn parse_int(text: &str, file: &str, line: usize, what: &str) -> Result<i64, EoservError> {
    let trimmed = text.trim();
    trimmed.parse::<i64>().map_err(|_| {
        EoservError::line(
            file,
            line,
            format!("invalid {what} `{trimmed}` (expected an integer)"),
        )
    })
}

/// Parse a decimal number from an INI field, with a `file:line` error.
pub fn parse_number(text: &str, file: &str, line: usize, what: &str) -> Result<f64, EoservError> {
    let trimmed = text.trim().trim_end_matches('%').trim();
    let value = trimmed.parse::<f64>().map_err(|_| {
        EoservError::line(
            file,
            line,
            format!("invalid {what} `{}` (expected a number)", text.trim()),
        )
    })?;
    if !value.is_finite() {
        return Err(EoservError::line(
            file,
            line,
            format!("invalid {what} `{}` (not finite)", text.trim()),
        ));
    }
    Ok(value)
}

/// Splits a comma list, trimming surrounding whitespace on each piece.
pub fn split_list(value: &str) -> Vec<&str> {
    if value.trim().is_empty() {
        return Vec::new();
    }
    value.split(',').map(str::trim).collect()
}

fn table_singular(table: &str) -> &'static str {
    match table {
        "items" => "item",
        "npcs" => "npc",
        "spells" => "spell",
        "classes" => "class",
        "shops" => "shop",
        "skill_masters" => "skill_master",
        "drops" => "drop",
        "inns" => "inn",
        "talk" => "talk",
        _ => "record",
    }
}

/// Positional id assigned to a record in a pub table (1-based).
fn positional_id(index: usize) -> u32 {
    (index as u32) + 1
}

/// Imports an EOSERV/etheos data folder (in-memory file list) into `project`.
///
/// Client pubs are imported first so the INIs can resolve item, NPC, spell
/// and class references through the id lock. Source INI bytes are stored as
/// templates under `passthrough/eoserv/`; unrecognised files are stored there
/// too so the round trip keeps them.
pub fn import(
    files: &[EoservFile],
    project: &mut Project,
) -> Result<EoservImportReport, EoservError> {
    import_with_policy(files, project, crate::ConflictPolicy::Skip)
}

/// Imports an EOSERV/etheos data folder applying `policy` per record and file.
pub fn import_with_policy(
    files: &[EoservFile],
    project: &mut Project,
    policy: crate::ConflictPolicy,
) -> Result<EoservImportReport, EoservError> {
    import_with_policy_mode(files, project, policy, true)
}

/// Like [`import_with_policy`] but without the project-wide link pass when
/// `link` is false (used by selective import, which links once at the end).
pub(crate) fn import_with_policy_mode(
    files: &[EoservFile],
    project: &mut Project,
    policy: crate::ConflictPolicy,
    link: bool,
) -> Result<EoservImportReport, EoservError> {
    let mut report = EoservImportReport {
        losses: LossReport::new("import", "eoserv", "project"),
        ..EoservImportReport::default()
    };
    for schema in project.schemas.values() {
        report.counts.insert(schema.table.clone(), 0);
    }
    report.counts.entry("maps".to_owned()).or_insert(0);
    report.counts.entry("quests".to_owned()).or_insert(0);

    let mut normalized: Vec<EoservFile> = files
        .iter()
        .map(|file| EoservFile {
            path: file.path.replace('\\', "/"),
            bytes: file.bytes.clone(),
        })
        .collect();
    normalized.sort_by(|left, right| left.path.cmp(&right.path));

    let mut pub_files: Vec<EoservFile> = Vec::new();
    let mut map_files: Vec<(String, u32, Vec<u8>)> = Vec::new();
    let mut quest_files: Vec<(String, u32, Vec<u8>)> = Vec::new();
    let mut ini_files: BTreeMap<&'static str, EoservFile> = BTreeMap::new();
    let mut passthrough: Vec<EoservFile> = Vec::new();
    let mut seen_paths: BTreeMap<String, String> = BTreeMap::new();
    let mut seen_data: BTreeMap<String, String> = BTreeMap::new();
    let claim = |seen: &mut BTreeMap<String, String>, original: &str| -> Result<(), EoservError> {
        match crate::paths::claim_source_path(seen, original) {
            Ok(()) => Ok(()),
            Err((first, second)) => Err(EoservError::invalid(
                &second,
                crate::paths::case_conflict_message(&first, &second),
            )),
        }
    };
    let claim_data = |seen: &mut BTreeMap<String, String>,
                      key: &str,
                      original: &str|
     -> Result<(), EoservError> {
        match crate::paths::claim_data_path(seen, key, original) {
            Ok(()) => Ok(()),
            Err((first, second)) => Err(EoservError::invalid(
                &second,
                crate::paths::same_data_message(&first, &second),
            )),
        }
    };

    for mut file in normalized {
        let original = file.path.clone();
        let lower = crate::paths::lower_path(&original);
        if let Some(table) = pubs::import_table_for_path(&original) {
            let canonical = pubs::pub_path(table)
                .map(str::to_owned)
                .unwrap_or_else(|| lower.clone());
            claim_data(&mut seen_data, &canonical, &original)?;
            file.path = canonical;
            pub_files.push(file);
        } else if let Some(id) = maps::classify_etheos_path(&original) {
            claim(&mut seen_paths, &original)?;
            map_files.push((format!("maps/{id:05}.emf"), id, file.bytes));
        } else if let Some(id) = quests::classify_eoserv_path(&original) {
            claim(&mut seen_paths, &original)?;
            quest_files.push((format!("quests/{id:05}.eqf"), id, file.bytes));
        } else if let Some(name) = EOSERV_INI_FILES.iter().copied().find(|name| lower == *name) {
            claim(&mut seen_paths, &original)?;
            file.path = name.to_owned();
            ini_files.insert(name, file);
        } else {
            passthrough.push(file);
        }
    }

    pubs::import(&pub_files, project, &mut report, policy)?;
    // Maps are imported before the INIs because home.ini references map ids,
    // and before quests so quest map references resolve through the lock.
    let map_count = maps::import(
        &map_files,
        project,
        &mut report.warnings,
        policy,
        &mut report.conflicts,
    )?;
    report.counts.insert("maps".to_owned(), map_count);

    for name in EOSERV_INI_FILES {
        let Some(file) = ini_files.remove(name) else {
            continue;
        };
        let template = template_path(name);
        if report
            .conflicts
            .decide(project.passthrough.contains_key(&template), policy)
        {
            project.insert_passthrough(template, file.bytes.clone());
        }
        let doc = ini::IniDocument::parse_bytes(name, &file.bytes)?;
        match *name {
            "shops.ini" => shops::import(&doc, project, &mut report, policy)?,
            "skills.ini" => skills::import(&doc, project, &mut report, policy)?,
            "drops.ini" => drops::import(&doc, project, &mut report, policy)?,
            "home.ini" => home::import(&doc, project, &mut report, policy)?,
            "speech.ini" => speech::import(&doc, project, &mut report, policy)?,
            "formulas.ini" => formulas::import(&doc, project, &mut report)?,
            _ => {}
        }
    }

    let quest_count = quests::import(&quest_files, project, policy, &mut report.conflicts)?;
    report.counts.insert("quests".to_owned(), quest_count);

    for file in passthrough {
        let relative = format!("eoserv/{}", file.path);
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

/// IDs used by cross-format reference conversion on export.
pub(crate) struct ExportIds {
    /// `(table, key) -> id` for every locked key.
    pub by_key: BTreeMap<(String, Key), u32>,
}

impl ExportIds {
    pub fn id_of(&self, table: &str, key: &Key) -> Option<u32> {
        self.by_key.get(&(table.to_owned(), key.clone())).copied()
    }
}

fn collect_export_ids(project: &Project) -> ExportIds {
    let mut by_key = BTreeMap::new();
    for (table, lock) in project.lock.tables() {
        for (key, id) in lock.iter() {
            by_key.insert((table.to_owned(), key.clone()), id);
        }
    }
    ExportIds { by_key }
}

fn locked_order_keys(project: &Project, table: &str) -> Vec<Key> {
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    let table_lock = project.lock.table(table);
    let mut keys: Vec<Key> = records.keys().cloned().collect();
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

/// Assigns a stable id to every project record (and map) before export, like
/// the vanilla exporter does (DESIGN.md §4.3).
pub(crate) fn assign_export_ids(project: &mut Project) {
    let schemas: Vec<Schema> = project.schemas.values().cloned().collect();
    for schema in &schemas {
        // Maps live in `project.map_documents`, not `project.tables`; assigning an
        // empty key list here would clear their locked ids before the map
        // assignment below (vanilla::export has the same guard).
        if schema.attach_to.is_some() || schema.table == "maps" {
            continue;
        }
        let keys = locked_order_keys(project, &schema.table);
        project.lock.assign(&schema.table, &keys);
    }
    let mut map_keys: Vec<Key> = project.map_documents.keys().cloned().collect();
    let map_lock = project.lock.table("maps");
    map_keys.sort_by_key(|key| {
        (
            map_lock
                .and_then(|lock| lock.id_of(key))
                .unwrap_or(u32::MAX),
            key.clone(),
        )
    });
    project.lock.assign("maps", &map_keys);
    quests::assign_ids(project);
    project.mark_lock_dirty();
}

/// Numeric id of a project reference field value for export.
#[allow(clippy::too_many_arguments)]
pub(crate) fn export_ref_id(
    value: Option<&Value>,
    target_table: &str,
    ids: &ExportIds,
    field: &Field,
    file: &str,
    table: &str,
    record: &str,
    report: &mut LossReport,
) -> i64 {
    let Some(value) = value else {
        return 0;
    };
    match value {
        Value::Int(id) => *id,
        Value::Enum(label) => label.parse().unwrap_or(0),
        Value::Ref(RefValue::None) => 0,
        Value::Ref(RefValue::Dangling(id)) => i64::from(*id),
        Value::Ref(RefValue::Key(key)) => {
            if field.reference.is_none() {
                return key.as_str().parse().unwrap_or(0);
            }
            match ids.id_of(target_table, key) {
                Some(id) => i64::from(id),
                None => {
                    report.push(crate::loss::LossEntry::new(
                        "unknown-reference",
                        crate::loss::LossAction::Dropped,
                        file,
                        table,
                        record,
                        field.name.clone(),
                        format!(
                            "reference `{key}` has no locked id in table `{target_table}`; exported as 0"
                        ),
                    ));
                    0
                }
            }
        }
        _ => 0,
    }
}

/// Exports a project as the recognised EOSERV files plus passthrough files.
pub fn export(project: &mut Project) -> Result<EoservExport, EoservError> {
    assign_export_ids(project);
    let ids = collect_export_ids(project);
    let mut losses = LossReport::new("export", "project", "eoserv");
    let mut out: Vec<EoservFile> = Vec::new();

    out.extend(pubs::export(project, &ids, &mut losses)?);

    let template =
        |project: &Project, name: &str| -> Result<Option<ini::IniDocument>, EoservError> {
            match project.passthrough.get(&template_path(name)) {
                Some(bytes) => Ok(Some(ini::IniDocument::parse_bytes(name, bytes)?)),
                None => Ok(None),
            }
        };

    for name in EOSERV_INI_FILES {
        let doc = template(project, name)?;
        let bytes = match *name {
            "shops.ini" => shops::export(project, doc.as_ref(), &ids, &mut losses)?,
            "skills.ini" => skills::export(project, doc.as_ref(), &ids, &mut losses)?,
            "drops.ini" => drops::export(project, doc.as_ref(), &ids, &mut losses)?,
            "home.ini" => home::export(project, doc.as_ref(), &ids, &mut losses)?,
            "speech.ini" => speech::export(project, doc.as_ref(), &ids, &mut losses)?,
            "formulas.ini" => formulas::export(project, doc.as_ref(), &mut losses)?,
            _ => continue,
        };
        out.push(EoservFile {
            path: (*name).to_owned(),
            bytes,
        });
    }

    for (path, bytes) in maps::export(project, &mut losses)? {
        out.push(EoservFile { path, bytes });
    }
    for (path, bytes) in quests::export(project, &mut losses)? {
        out.push(EoservFile { path, bytes });
    }

    // Unknown files kept verbatim under passthrough/eoserv/. Recognised INI
    // templates, maps and quests are regenerated above, not copied.
    for (relative, bytes) in &project.passthrough {
        let Some(rest) = relative.strip_prefix("eoserv/") else {
            continue;
        };
        if EOSERV_INI_FILES.contains(&rest)
            || pubs::import_table_for_path(rest).is_some()
            || maps::classify_etheos_path(rest).is_some()
            || quests::classify_eoserv_path(rest).is_some()
        {
            continue;
        }
        out.push(EoservFile {
            path: rest.to_owned(),
            bytes: bytes.clone(),
        });
    }

    out.sort_by(|left, right| left.path.cmp(&right.path));
    // Deduplicate paths defensively (passthrough might hold an old copy of a
    // recognised output path).
    let mut seen = BTreeSet::new();
    out.retain(|file| seen.insert(file.path.clone()));
    Ok(EoservExport { files: out, losses })
}

/// Builds the header and encodes one pub file using the manifest's stored
/// signatures when the record content hash is unchanged, otherwise deriving
/// deterministic signatures (DESIGN.md §4.6; same rule as `vanilla.rs`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn encode_pub(
    project: &Project,
    schema: &Schema,
    path: &str,
    records: &[Record],
) -> Result<Vec<u8>, EoservError> {
    let mut bodies = Vec::with_capacity(records.len());
    for record in records {
        bodies.push(
            codec::encode_record(schema, "vanilla", record).map_err(|source| {
                EoservError::Codec {
                    path: path.to_owned(),
                    source,
                }
            })?,
        );
    }
    let chunks: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    let hash = eostudio_core::project::content_hash(&chunks);
    let layout = schema
        .layout("vanilla")
        .ok_or_else(|| EoservError::invalid(path, "schema has no vanilla layout"))?;
    let checksum_encodings: Vec<ScalarEncoding> = layout
        .header
        .items
        .iter()
        .filter(|item| item.role == eostudio_core::schema::HeaderRole::Checksum)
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
            .map(|(index, encoding)| {
                eostudio_core::project::derive_checksum(&hash, index, *encoding)
            })
            .collect(),
    };
    let version = meta.and_then(|meta| meta.version);
    let header = Header {
        magic: layout.header.magic.clone(),
        checksums,
        record_count: None,
        version,
    };
    codec::encode(schema, "vanilla", &header, records).map_err(|source| EoservError::Codec {
        path: path.to_owned(),
        source,
    })
}

/// Builds a record with every field's default value (and recursion into
/// structs), used for placeholder pub slots.
pub(crate) fn blank_record(schema: &Schema) -> Record {
    let blank = default_record(schema);
    let lookup = |_: &str, _: &Key| None;
    refs_to_ids(&blank, schema, &lookup).unwrap_or(blank)
}

/// Converts a numeric record to project refs using the project's lock.
pub(crate) fn to_project_refs(record: &Record, schema: &Schema, project: &Project) -> Record {
    let lookup = roles::lock_lookup(&project.lock);
    ids_to_refs(record, schema, &lookup)
}

/// Converts project refs to numeric ids for a pub/codec export.
#[allow(clippy::too_many_arguments)]
pub(crate) fn to_numeric_record(
    record: &Record,
    schema: &Schema,
    project: &Project,
    path: &str,
) -> Result<Record, EoservError> {
    let lookup = |table: &str, key: &Key| -> Option<u32> {
        project.lock.table(table).and_then(|lock| lock.id_of(key))
    };
    refs_to_ids(record, schema, &lookup).map_err(|source| EoservError::Ref {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_only_duplicate_eoserv_paths_are_rejected() {
        let mut project = Project::from_preset("0.3.x", "Case").unwrap();
        let error = import(
            &[
                EoservFile {
                    path: "Shops.ini".into(),
                    bytes: b"3.name = Shop\n".to_vec(),
                },
                EoservFile {
                    path: "shops.ini".into(),
                    bytes: b"3.name = Shop\n".to_vec(),
                },
            ],
            &mut project,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("Shops.ini"), "{error}");
        assert!(error.contains("shops.ini"), "{error}");
        assert!(error.contains("differ only in case"), "{error}");
    }

    #[test]
    fn uppercase_eoserv_ini_imports_and_exports_the_standard_name() {
        let mut project = Project::from_preset("0.3.x", "Case").unwrap();
        let shops = b"# Shop information\nVersion = 2\n3.name = Potion Shop\n3.trade = 2,100,50\n";
        import(
            &[EoservFile {
                path: "Shops.ini".into(),
                bytes: shops.to_vec(),
            }],
            &mut project,
        )
        .expect("import uppercase Shops.ini");
        assert_eq!(project.tables["shops"].len(), 1);
        let exported = export(&mut project).expect("export eoserv");
        let exported_shops = exported
            .files
            .iter()
            .find(|file| file.path == "shops.ini")
            .expect("standard shops.ini exported");
        assert!(!exported_shops.bytes.is_empty());
        assert!(
            !exported.files.iter().any(|file| file.path == "Shops.ini"),
            "exports must use the standard file name"
        );
    }

    fn read_tree(root: &std::path::Path) -> Vec<(String, Vec<u8>)> {
        fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
            for entry in std::fs::read_dir(dir).expect("read test data dir") {
                let entry = entry.expect("test data entry");
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let relative = path.strip_prefix(root).expect("relative path");
                    let key = relative
                        .components()
                        .map(|part| part.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    out.push((key, std::fs::read(&path).expect("read test data file")));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort_by(|left, right| left.0.cmp(&right.0));
        out
    }

    #[test]
    fn real_vanilla_quests_round_trip_through_eoserv_quests() {
        let Some(server) = eostudio_testdata::server() else {
            eprintln!("skipping: server test data is missing");
            return;
        };
        let files: Vec<crate::vanilla::VanillaFile> = read_tree(&server)
            .into_iter()
            .map(|(path, bytes)| crate::vanilla::VanillaFile { path, bytes })
            .collect();
        let mut project = Project::from_preset("0.0.28", "EOSERV Quests").expect("preset");
        crate::vanilla::import(&files, &mut project).expect("import vanilla test data");
        let ayla = project
            .quests
            .iter()
            .find(|(_, source)| source.text.contains("Ayla's Quest (rep)"))
            .map(|(key, _)| key.clone())
            .expect("Ayla's Quest (rep) imported");
        let ayla_text = project.quests[&ayla].text.clone();
        assert!(
            ayla_text.contains("KilledNpcs( @npc:"),
            "KilledNpcs imports the NPC record id: {ayla_text}"
        );
        assert!(
            ayla_text.contains("AddNpcText( @npc:"),
            "AddNpcText imports the behavior id as @npc: {ayla_text}"
        );
        for source in project.quests.values() {
            assert!(
                !source.text.contains("@npc_behavior"),
                "project quest sources use one @npc sigil: {}",
                source.text
            );
        }

        let first = export(&mut project).expect("export eoserv");
        let quests = |files: &[EoservFile]| -> BTreeMap<String, Vec<u8>> {
            files
                .iter()
                .filter(|file| file.path.starts_with("quests/"))
                .map(|file| (file.path.clone(), file.bytes.clone()))
                .collect()
        };
        let first_quests = quests(&first.files);
        assert!(
            first_quests
                .values()
                .all(|bytes| !String::from_utf8_lossy(bytes).contains("@npc_behavior")),
            "exported quest files use one @npc sigil"
        );
        assert!(
            first_quests.contains_key("quests/00002.eqf"),
            "the real quest exported as EO+: {:?}",
            first_quests.keys().collect::<Vec<_>>()
        );

        let mut reloaded =
            Project::from_preset("0.0.28", "EOSERV Quests Roundtrip").expect("preset");
        import(&first.files, &mut reloaded).expect("import eoserv export");
        let second = export(&mut reloaded).expect("export eoserv again");
        assert_eq!(
            quests(&second.files),
            first_quests,
            "EOSERV quest files round-trip byte-identically"
        );
    }
}
