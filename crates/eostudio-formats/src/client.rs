//! Client folder import and export (M2.4).
//!
//! Handles the 0.0.28 client layout: `gfx/*.egf` graphics libraries stored as
//! one PNG per resource id (with a format-only `_meta.toml`), `data/datNNN.edf`
//! string tables stored as TOML, `help/*.ehf` pages stored as UTF-8 LF text
//! plus `help/_meta.toml`, client pubs exported through the Vanilla pub code
//! path, and everything else under `passthrough/client/`. `config/setup.ini`
//! is per-user client configuration and is skipped.
//!
//! Format references: `edf.rs`, `ehf.rs`, `docs/file-formats.md`.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::keys::Key;
use eostudio_core::project::{Fs, Project};
use eostudio_core::record::{Record, Value, refs_to_ids};
use eostudio_core::schema::{BuildKind, FileMap, Schema, StringDerived, StringLayout};
use eostudio_core::text::encode_cp1252;
use eostudio_egf::bitmap::{BitmapError, BitmapFormat, decode_dib, encode_dib};
use eostudio_egf::png::encode_png;
use eostudio_egf::{EgfWriteOptions, read_egf, write_egf};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ConflictPolicy;
use crate::codec;
use crate::edf::{self, EdfEncoding, EdfFile};
use crate::ehf::{self, EhfLine, EhfPage};
use crate::loss::LossReport;
use crate::vanilla::{self, VANILLA_LAYOUT, VanillaFile};

/// One in-memory client file with a forward-slash relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Errors from client import/export.
#[derive(Debug, Error)]
pub enum ClientError {
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("{path}: {source}")]
    Edf {
        path: String,
        #[source]
        source: edf::EdfError,
    },
    #[error("{path}: {source}")]
    Ehf {
        path: String,
        #[source]
        source: ehf::EhfError,
    },
    #[error("{path}: {source}")]
    Egf {
        path: String,
        #[source]
        source: eostudio_egf::EgfError,
    },
    #[error("{path}: {source}")]
    Bitmap {
        path: String,
        #[source]
        source: BitmapError,
    },
    #[error("{path}: {source}")]
    Codec {
        path: String,
        #[source]
        source: codec::CodecError,
    },
    #[error("{0}")]
    Vanilla(#[from] vanilla::VanillaError),
    #[error("{0}")]
    Project(#[from] eostudio_core::project::ProjectError),
    #[error("internal error: a parallel worker produced no result")]
    WorkerMissing,
}

fn invalid(path: impl Into<String>, message: impl Into<String>) -> ClientError {
    ClientError::Invalid {
        path: path.into(),
        message: message.into(),
    }
}

/// Per-EGF import summary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxImportSummary {
    pub file: String,
    pub bitmaps: usize,
    pub dropped_items: usize,
}

/// Comparison of one non-empty client pub table against the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientPubComparison {
    pub path: String,
    pub table: String,
    /// True when the project table was empty and the pub was imported.
    pub imported: bool,
    pub client_records: usize,
    pub project_records: usize,
    pub missing: usize,
    pub extra: usize,
    pub changed: usize,
    /// First few differences, for the import report.
    pub samples: Vec<String>,
}

impl ClientPubComparison {
    pub fn differences(&self) -> usize {
        self.missing + self.extra + self.changed
    }
}

/// A client file deliberately left out of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSkippedFile {
    pub path: String,
    pub reason: String,
}

/// What a client import did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClientImportReport {
    pub counts: BTreeMap<String, usize>,
    /// Original client relative paths stored under `passthrough/client/`.
    pub passthrough: Vec<String>,
    /// Client files deliberately not stored in the project.
    pub skipped: Vec<ClientSkippedFile>,
    pub gfx: Vec<GfxImportSummary>,
    pub pub_comparisons: Vec<ClientPubComparison>,
    pub warnings: Vec<String>,
    pub conflicts: crate::ConflictCounts,
    /// What the project-wide linking pass linked and what is still dangling.
    pub link: eostudio_core::link::LinkReport,
}

// ---------------------------------------------------------------------------
// Small serialisable project-file formats
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct EdfProjectFile {
    encoding: String,
    lines: Vec<String>,
    trailing_newline: bool,
}

fn toml_basic_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{08}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{0c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if u32::from(c) < 0x20 || u32::from(c) == 0x7f => {
                out.push_str(&format!("\\u{:04X}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn encoding_name(encoding: EdfEncoding) -> String {
    match encoding {
        EdfEncoding::Plain => "plain".to_owned(),
        EdfEncoding::LineScramble(divisor) => format!("line_scramble_{divisor}"),
        EdfEncoding::WholeFileScramble(divisor) => format!("whole_file_scramble_{divisor}"),
    }
}

fn parse_encoding(name: &str) -> Option<EdfEncoding> {
    if name == "plain" {
        return Some(EdfEncoding::Plain);
    }
    if let Some(digits) = name.strip_prefix("line_scramble_") {
        return digits
            .parse::<u8>()
            .ok()
            .filter(|d| *d != 0)
            .map(EdfEncoding::LineScramble);
    }
    if let Some(digits) = name.strip_prefix("whole_file_scramble_") {
        return digits
            .parse::<u8>()
            .ok()
            .filter(|d| *d != 0)
            .map(EdfEncoding::WholeFileScramble);
    }
    None
}

fn edf_to_toml(_path: &str, file: &EdfFile) -> Result<Vec<u8>, ClientError> {
    let mut out = String::new();
    out.push_str("encoding = ");
    out.push_str(&toml_basic_string(&encoding_name(file.encoding)));
    out.push('\n');
    if file.lines.is_empty() {
        out.push_str("lines = []\n");
    } else {
        out.push_str("lines = [\n");
        for line in &file.lines {
            out.push_str("  ");
            out.push_str(&toml_basic_string(line));
            out.push_str(",\n");
        }
        out.push_str("]\n");
    }
    out.push_str("trailing_newline = ");
    out.push_str(if file.trailing_newline {
        "true"
    } else {
        "false"
    });
    out.push('\n');
    Ok(out.into_bytes())
}

fn edf_from_toml(path: &str, bytes: &[u8]) -> Result<EdfFile, ClientError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| invalid(path, format!("invalid UTF-8: {error}")))?;
    let document: EdfProjectFile = toml::from_str(text)
        .map_err(|error| invalid(path, format!("invalid EDF TOML: {error}")))?;
    let encoding = parse_encoding(&document.encoding).ok_or_else(|| {
        invalid(
            path,
            format!("unknown EDF encoding `{}`", document.encoding),
        )
    })?;
    Ok(EdfFile {
        encoding,
        lines: document.lines,
        trailing_newline: document.trailing_newline,
    })
}

/// Parses one `client/strings/datNNN.toml` project file.
pub fn edf_project_from_toml(path: &str, bytes: &[u8]) -> Result<EdfFile, ClientError> {
    edf_from_toml(path, bytes)
}

/// Serialises an EDF string table as canonical `client/strings/datNNN.toml`
/// bytes, preserving its encoding name and trailing-newline flag.
pub fn edf_project_to_toml(file: &EdfFile) -> Result<Vec<u8>, ClientError> {
    edf_to_toml("", file)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TextMeta {
    encoding: String,
    line_ending: String,
    trailing_newline: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    odd_lines: Vec<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileMeta {
    #[serde(default)]
    files: BTreeMap<String, TextMeta>,
}

fn parse_text_meta(path: &str, bytes: &[u8]) -> Result<FileMeta, ClientError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| invalid(path, format!("invalid UTF-8: {error}")))?;
    toml::from_str(text).map_err(|error| invalid(path, format!("invalid meta TOML: {error}")))
}

fn text_meta_to_bytes(path: &str, meta: &FileMeta) -> Result<Vec<u8>, ClientError> {
    toml::to_string(meta)
        .map(String::into_bytes)
        .map_err(|error| invalid(path, format!("serializing meta TOML: {error}")))
}

fn text_from_lines(lines: &[String], trailing_newline: bool) -> String {
    let mut out = lines.join("\n");
    if trailing_newline {
        out.push('\n');
    }
    out
}

fn lines_from_text(text: &str) -> (Vec<String>, bool) {
    // Project help pages are stored with LF line endings, but a Windows Git
    // checkout (core.autocrlf=true) may present CRLF; treat both the same.
    let (body, trailing) = match text.strip_suffix('\n') {
        Some(body) => (body, true),
        None => (text, false),
    };
    let lines = body
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
        .collect();
    (lines, trailing)
}

fn line_ending_separator(name: &str) -> Option<&'static str> {
    match name {
        "crlf" => Some("\r\n"),
        "lf" => Some("\n"),
        _ => None,
    }
}

fn encode_project_text(path: &str, text: &str, meta: &TextMeta) -> Result<Vec<u8>, ClientError> {
    if !matches!(meta.encoding.as_str(), "cp1252" | "windows-1252") {
        return Err(invalid(
            path,
            format!("unsupported text encoding `{}`", meta.encoding),
        ));
    }
    let separator = line_ending_separator(&meta.line_ending).ok_or_else(|| {
        invalid(
            path,
            format!("unsupported line ending `{}`", meta.line_ending),
        )
    })?;
    let (lines, _) = lines_from_text(text);
    let mut joined = lines.join(separator);
    if meta.trailing_newline {
        joined.push_str(separator);
    }
    encode_cp1252(&joined).map_err(|error| invalid(path, error.to_string()))
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

struct ParsedClientFiles {
    pubs: BTreeMap<String, Vec<(String, Vec<u8>, String)>>,
    gfx: Vec<(String, String, Vec<u8>)>,
    edfs: Vec<(String, String, Vec<u8>)>,
    ehfs: Vec<(String, String, Vec<u8>)>,
    skipped: Vec<ClientSkippedFile>,
    passthrough: Vec<(String, Vec<u8>)>,
}

const SETUP_INI_SKIP_REASON: &str = "per-user client configuration, not tracked";

/// Whether `path` is a client pub file for an open project.
fn client_pub_match(project: &Project, path: &str) -> Option<eostudio_core::schema::FileMatch> {
    FileMap::for_project(project).classify_for_build(path, BuildKind::Client)
}

/// Whether `path` is one of the built-in client data files the importer reads.
/// Prefer [`recognizes_data_in`] with the open project.
pub fn recognizes_data(path: &str) -> bool {
    let built_in = FileMap::for_preset(eostudio_core::schema::presets::DEFAULT_PRESET)
        .classify_for_build(path, BuildKind::Client)
        .is_some();
    if built_in {
        return true;
    }
    recognizes_client_file(path)
}

/// Whether `path` is a client data file of `project` (including custom
/// record types whose layouts belong to the `client` build).
pub fn recognizes_data_in(project: &Project, path: &str) -> bool {
    if client_pub_match(project, path).is_some() {
        return true;
    }
    recognizes_client_file(path)
}

fn recognizes_client_file(path: &str) -> bool {
    let lower = crate::paths::lower_path(path);
    if let Some(rest) = lower.strip_prefix("gfx/") {
        let name = rest.rsplit('/').next().unwrap_or(rest);
        if name.ends_with(".egf") {
            return true;
        }
    }
    if let Some(rest) = lower.strip_prefix("data/") {
        let name = rest.rsplit('/').next().unwrap_or(rest);
        if !rest.contains('/') && name.ends_with(".edf") && edf::encoding_for_file(name).is_some() {
            return true;
        }
    }
    if let Some(rest) = lower.strip_prefix("help/") {
        let name = rest.rsplit('/').next().unwrap_or(rest);
        if !rest.contains('/') && name.ends_with(".ehf") {
            return true;
        }
    }
    false
}

fn parse_client_files(
    files: &[ClientFile],
    project: &Project,
) -> Result<ParsedClientFiles, ClientError> {
    let string_schema = &project.string_schema;
    let file_map = FileMap::for_project(project);
    let mut normalized: Vec<(String, &[u8])> = files
        .iter()
        .map(|file| (file.path.replace('\\', "/"), file.bytes.as_slice()))
        .collect();
    normalized.sort_by(|left, right| left.0.cmp(&right.0));

    let mut parsed = ParsedClientFiles {
        pubs: BTreeMap::new(),
        gfx: Vec::new(),
        edfs: Vec::new(),
        ehfs: Vec::new(),
        skipped: Vec::new(),
        passthrough: Vec::new(),
    };
    let mut seen_paths: BTreeMap<String, String> = BTreeMap::new();
    let claim = |seen: &mut BTreeMap<String, String>, original: &str| -> Result<(), ClientError> {
        match crate::paths::claim_source_path(seen, original) {
            Ok(()) => Ok(()),
            Err((first, second)) => Err(invalid(
                &second,
                crate::paths::case_conflict_message(&first, &second),
            )),
        }
    };
    for (path, bytes) in normalized {
        let lower = crate::paths::lower_path(&path);
        if let Some(matched) = file_map.classify_for_build(&path, BuildKind::Client) {
            claim(&mut seen_paths, &path)?;
            parsed.pubs.entry(matched.table.clone()).or_default().push((
                path,
                bytes.to_vec(),
                matched.layout,
            ));
        } else if let Some(rest) = lower.strip_prefix("gfx/") {
            let name = rest.rsplit('/').next().unwrap_or(rest);
            if let Some(stem) = name.strip_suffix(".egf") {
                claim(&mut seen_paths, &path)?;
                parsed.gfx.push((stem.to_owned(), path, bytes.to_vec()));
            } else {
                parsed.passthrough.push((path, bytes.to_vec()));
            }
        } else if let Some(rest) = lower.strip_prefix("data/") {
            let name = rest.rsplit('/').next().unwrap_or(rest);
            if !rest.contains('/')
                && let Some(stem) = name.strip_suffix(".edf")
                && string_schema.table(stem).is_some()
            {
                claim(&mut seen_paths, &path)?;
                parsed.edfs.push((stem.to_owned(), path, bytes.to_vec()));
            } else {
                parsed.passthrough.push((path, bytes.to_vec()));
            }
        } else if let Some(rest) = lower.strip_prefix("help/") {
            let name = rest.rsplit('/').next().unwrap_or(rest);
            if !rest.contains('/') && name.ends_with(".ehf") {
                claim(&mut seen_paths, &path)?;
                let original_name = path.rsplit('/').next().unwrap_or(&path);
                let stem = original_name[..original_name.len() - 4].to_owned();
                parsed.ehfs.push((stem, path, bytes.to_vec()));
            } else {
                parsed.passthrough.push((path, bytes.to_vec()));
            }
        } else if lower == "config/setup.ini" {
            claim(&mut seen_paths, &path)?;
            parsed.skipped.push(ClientSkippedFile {
                path,
                reason: SETUP_INI_SKIP_REASON.to_owned(),
            });
        } else {
            parsed.passthrough.push((path, bytes.to_vec()));
        }
    }
    Ok(parsed)
}

struct ParsedPubGroup {
    table: String,
    path: String,
    records: Vec<Record>,
}

fn decode_pub_group(
    project: &Project,
    table: &str,
    files: &[(String, Vec<u8>, String)],
) -> Result<ParsedPubGroup, ClientError> {
    let schema = project
        .schema(table)
        .ok_or_else(|| invalid(table, "schema table is missing from the project"))?;
    let mut path = String::new();
    let mut records = Vec::new();
    let mut layout = VANILLA_LAYOUT.to_owned();
    for (file_path, bytes, part_layout) in files {
        layout = part_layout.clone();
        let (_part_header, part_records) =
            codec::decode(schema, part_layout, bytes).map_err(|source| ClientError::Codec {
                path: file_path.clone(),
                source,
            })?;
        if path.is_empty() {
            path = file_path.clone();
        }
        records.extend(part_records);
    }
    if vanilla::is_eof_pub_schema(schema, &layout) {
        // The trailing `eof` record is an export artifact, not a record.
        vanilla::drop_trailing_eof(&mut records, schema);
    }
    Ok(ParsedPubGroup {
        table: table.to_owned(),
        path,
        records,
    })
}

fn raw_record_for_project(
    project: &Project,
    schema: &Schema,
    table: &str,
    key: &Key,
    id: u32,
    record: &Record,
) -> Result<Record, ClientError> {
    let lookup = |target_table: &str, target_key: &Key| -> Option<u32> {
        project
            .lock
            .table(target_table)
            .and_then(|lock| lock.id_of(target_key))
    };
    let mut raw = refs_to_ids(record, schema, &lookup).map_err(|source| ClientError::Invalid {
        path: format!("{table}[{key}]"),
        message: source.to_string(),
    })?;
    if let Some(id_field) = schema.id_field() {
        raw.insert(id_field.name.clone(), Value::Int(i64::from(id)));
    }
    Ok(raw)
}

fn differing_fields(client: &Record, project: &Record) -> Vec<String> {
    let mut keys = BTreeSet::new();
    for key in client.keys().chain(project.keys()) {
        keys.insert(key.clone());
    }
    keys.into_iter()
        .filter(|key| client.get(key) != project.get(key))
        .collect()
}

fn compare_pub_group(
    project: &Project,
    group: &ParsedPubGroup,
) -> Result<ClientPubComparison, ClientError> {
    let schema = project
        .schema(&group.table)
        .ok_or_else(|| invalid(&group.table, "schema table is missing from the project"))?;
    let mut project_by_id: BTreeMap<u32, Record> = BTreeMap::new();
    if let Some(records) = project.tables.get(&group.table) {
        for (key, record) in records {
            let Some(id) = project
                .lock
                .table(&group.table)
                .and_then(|lock| lock.id_of(key))
            else {
                continue;
            };
            let raw = raw_record_for_project(project, schema, &group.table, key, id, record)?;
            project_by_id.insert(id, raw);
        }
    }
    let client_by_id: BTreeMap<u32, Record> = group
        .records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let id = schema
                .id_field()
                .and_then(|field| match record.get(&field.name) {
                    Some(eostudio_core::record::Value::Int(value)) => u32::try_from(*value).ok(),
                    Some(eostudio_core::record::Value::Enum(value)) => value.parse().ok(),
                    _ => None,
                })
                .unwrap_or((index as u32) + 1);
            (id, record.clone())
        })
        .collect();

    let ids: BTreeSet<u32> = project_by_id
        .keys()
        .chain(client_by_id.keys())
        .copied()
        .collect();
    let mut missing = 0usize;
    let mut extra = 0usize;
    let mut changed = 0usize;
    let mut samples = Vec::new();
    for id in ids {
        let sample = match (client_by_id.get(&id), project_by_id.get(&id)) {
            (Some(client), Some(project_record)) => {
                if client == project_record {
                    None
                } else {
                    changed += 1;
                    let fields = differing_fields(client, project_record);
                    Some(if fields.is_empty() {
                        format!("id {id}: record differs")
                    } else {
                        format!("id {id}: differs in {}", fields.join(", "))
                    })
                }
            }
            (Some(_), None) => {
                extra += 1;
                Some(format!("id {id}: only in client"))
            }
            (None, Some(_)) => {
                missing += 1;
                Some(format!("id {id}: only in project"))
            }
            (None, None) => None,
        };
        if let Some(sample) = sample
            && samples.len() < 8
        {
            samples.push(sample);
        }
    }
    Ok(ClientPubComparison {
        path: group.path.clone(),
        table: group.table.clone(),
        imported: false,
        client_records: client_by_id.len(),
        project_records: project_by_id.len(),
        missing,
        extra,
        changed,
        samples,
    })
}

fn format_dropped(dropped: &[eostudio_egf::DroppedContent]) -> usize {
    dropped.len()
}

/// Imports a client folder (in-memory file list) into an existing project,
/// skipping existing files and records (the default conflict policy).
pub fn import(
    files: &[ClientFile],
    project: &mut Project,
) -> Result<ClientImportReport, ClientError> {
    import_with_policy(files, project, ConflictPolicy::Skip)
}

/// Imports a client folder (in-memory file list) into an existing project.
///
/// Client pubs are imported through the Vanilla importer when their project
/// tables are empty; otherwise they are compared with the project records by
/// id and reported without changing the project. Existing client files and
/// graphics follow `policy` per file.
pub fn import_with_policy(
    files: &[ClientFile],
    project: &mut Project,
    policy: ConflictPolicy,
) -> Result<ClientImportReport, ClientError> {
    import_with_policy_mode(files, project, policy, true)
}

/// Like [`import_with_policy`] but without the project-wide link pass when
/// `link` is false (used by selective import, which links once at the end).
pub(crate) fn import_with_policy_mode(
    files: &[ClientFile],
    project: &mut Project,
    policy: ConflictPolicy,
    link: bool,
) -> Result<ClientImportReport, ClientError> {
    let parsed = parse_client_files(files, project)?;
    let mut report = ClientImportReport::default();

    // 1. Client pubs: decode all groups first so empty-table imports and
    // non-empty-table comparisons share the same decoded view.
    let mut groups = Vec::new();
    for (table, table_files) in &parsed.pubs {
        groups.push(decode_pub_group(project, table, table_files)?);
    }
    let mut import_files: Vec<VanillaFile> = Vec::new();
    let mut imported_tables: BTreeSet<String> = BTreeSet::new();
    let mut compare_groups: Vec<&ParsedPubGroup> = Vec::new();
    for group in &groups {
        let empty = project
            .tables
            .get(&group.table)
            .is_none_or(|records| records.is_empty());
        if empty {
            imported_tables.insert(group.table.clone());
            if let Some(table_files) = parsed.pubs.get(&group.table) {
                for (path, bytes, _layout) in table_files {
                    import_files.push(VanillaFile {
                        path: path.clone(),
                        bytes: bytes.clone(),
                    });
                }
            }
        } else {
            compare_groups.push(group);
        }
    }
    if !import_files.is_empty() {
        let vanilla_report = vanilla::import_pubs_with_policy_mode(
            &import_files,
            project,
            policy,
            link,
            BuildKind::Client,
        )?;
        report.warnings.extend(vanilla_report.warnings);
        report.link = vanilla_report.link;
        report.conflicts.merge(vanilla_report.conflicts);
    }
    for group in &groups {
        if imported_tables.contains(&group.table) {
            report.pub_comparisons.push(ClientPubComparison {
                path: group.path.clone(),
                table: group.table.clone(),
                imported: true,
                client_records: group.records.len(),
                project_records: project
                    .tables
                    .get(&group.table)
                    .map_or(0, |records| records.len()),
                missing: 0,
                extra: 0,
                changed: 0,
                samples: Vec::new(),
            });
        }
    }
    for group in compare_groups {
        report
            .pub_comparisons
            .push(compare_pub_group(project, group)?);
    }
    report
        .pub_comparisons
        .sort_by(|left, right| left.path.cmp(&right.path));
    let client_tables: Vec<String> = FileMap::for_project(project)
        .entries()
        .iter()
        .filter(|entry| entry.builds.contains(&BuildKind::Client))
        .map(|entry| entry.table.clone())
        .collect();
    for table in client_tables {
        if let Some(records) = project.tables.get(&table) {
            report.counts.insert(table, records.len());
        }
    }

    // 2. EDF string tables -> client/strings/datNNN.toml.
    // Derived tables (the credits check) are generated at export from their
    // source table and are not stored as editable project files.
    let mut edf_count = 0usize;
    for (stem, path, bytes) in &parsed.edfs {
        let Some(table) = project.string_schema.table(stem).cloned() else {
            continue;
        };
        if table.is_derived() {
            continue;
        }
        let decoded =
            EdfFile::decode(table.encoding, bytes).map_err(|source| ClientError::Edf {
                path: path.clone(),
                source,
            })?;
        let project_path = format!("strings/{stem}.toml");
        let exists = project.client_files.contains_key(&project_path);
        if !report.conflicts.decide(exists, policy) {
            continue;
        }
        let toml_bytes = edf_to_toml(&project_path, &decoded)?;
        project.insert_client_file(project_path, toml_bytes);
        edf_count += 1;
    }
    report.counts.insert("edf".to_owned(), edf_count);

    // 3. EHF help pages -> client/help/<name>.txt plus client/help/_meta.toml.
    let mut help_meta = FileMeta::default();
    let mut ehf_count = 0usize;
    for (stem, path, bytes) in &parsed.ehfs {
        let page = ehf::decode_file(path, bytes).map_err(|source| ClientError::Ehf {
            path: path.clone(),
            source,
        })?;
        let encoded_lines: Vec<String> = page.lines.iter().map(EhfLine::encode).collect();
        let text = text_from_lines(&encoded_lines, page.trailing_newline);
        let source_name = format!("{stem}.ehf");
        let odd_lines: Vec<u32> = page
            .lines
            .iter()
            .enumerate()
            .filter(|(_, line)| {
                line.tag.is_none() || !line.prefix.is_empty() || line.text.contains('<')
            })
            .map(|(index, _)| (index as u32) + 1)
            .collect();
        help_meta.files.insert(
            source_name,
            TextMeta {
                encoding: "cp1252".to_owned(),
                line_ending: "crlf".to_owned(),
                trailing_newline: page.trailing_newline,
                odd_lines,
            },
        );
        let help_path = format!("help/{stem}.txt");
        let exists = project.client_files.contains_key(&help_path);
        if !report.conflicts.decide(exists, policy) {
            continue;
        }
        project.insert_client_file(help_path, text.into_bytes());
        ehf_count += 1;
    }
    if ehf_count > 0 {
        let meta_path = "help/_meta.toml".to_owned();
        let exists = project.client_files.contains_key(&meta_path);
        if report.conflicts.decide(exists, policy) {
            project.insert_client_file(
                meta_path.clone(),
                text_meta_to_bytes(&meta_path, &help_meta)?,
            );
        }
    }
    report.counts.insert("ehf".to_owned(), ehf_count);

    // 4. EGF graphics: decode all DIBs and encode PNGs in parallel on native.
    type EncodedBitmap = Result<(Vec<u8>, BitmapFormat), ClientError>;
    struct GfxSource {
        file: String,
        path: String,
        bitmaps: Vec<(u32, Vec<u8>)>,
        dropped_items: usize,
    }
    let mut sources = Vec::with_capacity(parsed.gfx.len());
    for (file, path, bytes) in &parsed.gfx {
        let contents = read_egf(bytes).map_err(|source| ClientError::Egf {
            path: path.clone(),
            source,
        })?;
        sources.push(GfxSource {
            file: file.clone(),
            path: path.clone(),
            bitmaps: contents.bitmaps,
            dropped_items: format_dropped(&contents.dropped),
        });
    }
    let mut tasks: Vec<(usize, usize)> = Vec::new();
    for (gfx_index, source) in sources.iter().enumerate() {
        for bitmap_index in 0..source.bitmaps.len() {
            tasks.push((gfx_index, bitmap_index));
        }
    }
    let source_ref = &sources;
    let task_ref = &tasks;
    let mut results: Vec<Option<EncodedBitmap>> = parallel_map(tasks.len(), |index| {
        let (gfx_index, bitmap_index) = task_ref[index];
        let source = &source_ref[gfx_index];
        let (id, dib) = &source.bitmaps[bitmap_index];
        let path = format!("{} id {id}", source.path);
        let (image, format) = decode_dib(dib).map_err(|source| ClientError::Bitmap {
            path: path.clone(),
            source,
        })?;
        let png = encode_png(&image).map_err(|source| ClientError::Bitmap { path, source })?;
        Ok((png, format))
    });
    let mut grouped: Vec<Vec<(u32, Vec<u8>, BitmapFormat)>> = vec![Vec::new(); sources.len()];
    for (task_index, (gfx_index, bitmap_index)) in tasks.iter().enumerate() {
        let result = results[task_index]
            .take()
            .ok_or(ClientError::WorkerMissing)??;
        let id = sources[*gfx_index].bitmaps[*bitmap_index].0;
        grouped[*gfx_index].push((id, result.0, result.1));
    }
    let mut total_bitmaps = 0usize;
    let mut gfx_files = 0usize;
    for (index, source) in sources.iter().enumerate() {
        let entries = std::mem::take(&mut grouped[index]);
        let exists = project.graphics.files.contains_key(&source.file);
        if !report.conflicts.decide(exists, policy) {
            continue;
        }
        total_bitmaps += entries.len();
        project.gfx_replace_file(&source.file, entries)?;
        gfx_files += 1;
        report.gfx.push(GfxImportSummary {
            file: source.file.clone(),
            bitmaps: source.bitmaps.len(),
            dropped_items: source.dropped_items,
        });
    }
    report.counts.insert("gfx_files".to_owned(), gfx_files);
    report
        .counts
        .insert("gfx_bitmaps".to_owned(), total_bitmaps);

    // 5. Everything else is kept verbatim under passthrough/client/.
    let mut passthrough_count = 0usize;
    for (path, bytes) in parsed.passthrough {
        let relative = format!("client/{path}");
        let exists = project.passthrough.contains_key(&relative);
        if !report.conflicts.decide(exists, policy) {
            continue;
        }
        report.passthrough.push(path.clone());
        project.insert_passthrough(relative, bytes);
        passthrough_count += 1;
    }
    report
        .counts
        .insert("passthrough".to_owned(), passthrough_count);
    report.skipped = parsed.skipped;
    if link {
        let final_link = eostudio_core::link::link_project(project);
        report.link.merge_linked(&final_link);
        report.link.dangling_refs = final_link.dangling_refs.clone();
        report.link.dangling_warnings = final_link.dangling_warnings.clone();
        report
            .warnings
            .retain(|warning| !warning.starts_with("dangling reference"));
        report.warnings.extend(final_link.dangling_warnings.clone());
    }

    Ok(report)
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

/// One client export with its loss report.
#[derive(Debug, Clone)]
pub struct ClientExport {
    pub files: Vec<ClientFile>,
    pub losses: LossReport,
}

/// Exports the project as a client folder file list.
///
/// Client pubs go through the vanilla pub code path; PNGs are read lazily
/// through `fs`. EGFs are rebuilt as minimal resource-only PE files.
pub fn export(
    project: &mut Project,
    fs: &dyn Fs,
    root: &str,
) -> Result<Vec<ClientFile>, ClientError> {
    Ok(export_with_losses(project, fs, root)?.files)
}

/// Like [`export`], also returning the export loss report (for example values
/// defaulted in stored `eof` metadata or custom tables without a client file).
pub fn export_with_losses(
    project: &mut Project,
    fs: &dyn Fs,
    root: &str,
) -> Result<ClientExport, ClientError> {
    let mut out: Vec<ClientFile> = Vec::new();
    let mut losses = LossReport::new("export", "project", "client");

    // 1. Client pubs (items, NPCs, spells, classes) via the vanilla code path.
    let pub_export = vanilla::export_client_pubs_with_losses(project)?;
    losses.extend(pub_export.losses);
    for file in pub_export.files {
        out.push(ClientFile {
            path: file.path,
            bytes: file.bytes,
        });
    }

    // 2. EDF string tables, driven by the project's client string schema.
    // Derived tables are generated from the encoded bytes of their source
    // table (eo-verity client/game/Ctrl_credits.cpp:141-214).
    let string_schema = project.string_schema.clone();
    let mut edf_outputs: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for table in &string_schema.tables {
        if table.is_derived() {
            continue;
        }
        let relative = format!("strings/{}.toml", table.file);
        let Some(bytes) = project.client_files.get(&relative).cloned() else {
            continue;
        };
        let file = edf_from_toml(&relative, &bytes)?;
        let encoded = edf::encode_file(&file).map_err(|source| ClientError::Edf {
            path: format!("data/{}.edf", table.file),
            source,
        })?;
        edf_outputs.insert(table.file.clone(), encoded);
    }
    for table in &string_schema.tables {
        let StringLayout::Derived { kind, source } = &table.layout else {
            continue;
        };
        // A new project has no client strings yet; there is nothing to derive
        // until its source table has been imported or created.
        let Some(source_bytes) = edf_outputs.get(source).cloned() else {
            continue;
        };
        let text = match kind {
            StringDerived::CreditsCheck => edf::credits_check_text(&source_bytes),
        };
        let file = EdfFile {
            encoding: table.encoding,
            lines: vec![text],
            trailing_newline: false,
        };
        let encoded = edf::encode_file(&file).map_err(|source| ClientError::Edf {
            path: format!("data/{}.edf", table.file),
            source,
        })?;
        edf_outputs.insert(table.file.clone(), encoded);
    }
    for (stem, bytes) in edf_outputs {
        out.push(ClientFile {
            path: format!("data/{stem}.edf"),
            bytes,
        });
    }

    // 3. EHF help pages.
    let help_meta = match project.client_files.get("help/_meta.toml") {
        Some(bytes) => parse_text_meta("help/_meta.toml", bytes)?,
        None => FileMeta::default(),
    };
    let mut help_paths: Vec<(String, String)> = project
        .client_files
        .keys()
        .filter_map(|relative| {
            let stem = relative.strip_prefix("help/")?.strip_suffix(".txt")?;
            Some((relative.clone(), stem.to_owned()))
        })
        .collect();
    help_paths.sort();
    for (relative, stem) in help_paths {
        let bytes = project
            .client_files
            .get(&relative)
            .cloned()
            .unwrap_or_default();
        let text = String::from_utf8(bytes)
            .map_err(|error| invalid(&relative, format!("invalid UTF-8: {error}")))?;
        let meta_key = help_meta
            .files
            .keys()
            .find(|key| key.trim_end_matches(".ehf") == stem)
            .cloned();
        let meta = meta_key
            .as_ref()
            .and_then(|key| help_meta.files.get(key))
            .cloned()
            .unwrap_or_else(|| {
                let (_, trailing) = lines_from_text(&text);
                TextMeta {
                    encoding: "cp1252".to_owned(),
                    line_ending: "crlf".to_owned(),
                    trailing_newline: trailing,
                    odd_lines: Vec::new(),
                }
            });
        let source_name = meta_key.unwrap_or_else(|| format!("{stem}.ehf"));
        let (line_text, _) = lines_from_text(&text);
        let page = EhfPage {
            lines: line_text.iter().map(|line| ehf::parse_line(line)).collect(),
            trailing_newline: meta.trailing_newline,
        };
        let encoded_lines: Vec<String> = page.lines.iter().map(EhfLine::encode).collect();
        let joined_text = text_from_lines(&encoded_lines, meta.trailing_newline);
        let encoded = encode_project_text(&format!("help/{source_name}"), &joined_text, &meta)?;
        out.push(ClientFile {
            path: format!("help/{source_name}"),
            bytes: encoded,
        });
    }

    // 4. EGF graphics: load PNGs lazily and encode DIBs in parallel on native.
    let mut gfx_files: Vec<String> = project
        .gfx_file_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    gfx_files.sort();
    let mut tasks: Vec<(String, u32)> = Vec::new();
    for file in &gfx_files {
        for id in project.gfx_ids(file) {
            tasks.push((file.clone(), id));
        }
    }
    let project_ref: &Project = project;
    let task_ref = &tasks;
    let mut results: Vec<Option<Result<Vec<u8>, ClientError>>> =
        parallel_map(tasks.len(), |index| {
            let (file, id) = &task_ref[index];
            let path = format!("gfx/{file}.egf id {id}");
            let image = project_ref.gfx_load_image(fs, root, file, *id)?;
            let format = project_ref
                .gfx_format(file, *id)
                .ok_or_else(|| invalid(&path, "missing format"))?;
            encode_dib(&image, format).map_err(|source| ClientError::Bitmap { path, source })
        });
    let mut dibs: BTreeMap<String, Vec<(u32, Vec<u8>)>> = BTreeMap::new();
    for (task_index, (file, id)) in tasks.iter().enumerate() {
        let bytes = results[task_index]
            .take()
            .ok_or(ClientError::WorkerMissing)??;
        dibs.entry(file.clone()).or_default().push((*id, bytes));
    }
    for file in gfx_files {
        let bitmaps = dibs.remove(&file).unwrap_or_default();
        let bytes =
            write_egf(&bitmaps, EgfWriteOptions::default()).map_err(|source| ClientError::Egf {
                path: format!("gfx/{file}.egf"),
                source,
            })?;
        out.push(ClientFile {
            path: format!("gfx/{file}.egf"),
            bytes,
        });
    }

    // 5. Passthrough client files. `config/setup.ini` is per-user configuration
    // and is never written, even if an older project still has it.
    for (path, bytes) in &project.passthrough {
        if let Some(relative) = path.strip_prefix("client/")
            && relative != "config/setup.ini"
        {
            out.push(ClientFile {
                path: relative.to_owned(),
                bytes: bytes.clone(),
            });
        }
    }

    out.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(ClientExport { files: out, losses })
}

/// Runs `f` for `0..len`, in parallel on native targets (`std::thread::scope`,
/// no rayon) and sequentially on wasm so the crate stays wasm-clean.
fn parallel_map<T, F>(len: usize, f: F) -> Vec<Option<T>>
where
    T: Send,
    F: Fn(usize) -> T + Sync,
{
    #[cfg(target_arch = "wasm32")]
    {
        let _ = &f;
        (0..len).map(|index| Some(f(index))).collect()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};

        if len == 0 {
            return Vec::new();
        }
        let threads = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .min(len);
        let next = AtomicUsize::new(0);
        let slots: Vec<Mutex<Option<T>>> = (0..len).map(|_| Mutex::new(None)).collect();
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= len {
                            break;
                        }
                        let value = f(index);
                        let mut slot = slots[index]
                            .lock()
                            .unwrap_or_else(|error| error.into_inner());
                        *slot = Some(value);
                    }
                });
            }
        });
        slots
            .into_iter()
            .map(|slot| slot.into_inner().unwrap_or_else(|error| error.into_inner()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::project::MemoryFs;

    #[test]
    fn crlf_project_help_page_exports_the_same_ehf_bytes() {
        let mut project = Project::from_preset("0.0.28", "CRLF Client").expect("preset");
        project.insert_client_file(
            "help/index.txt".to_owned(),
            b"Hello\r\n<bold>World</bold>\r\n".to_vec(),
        );
        let meta = FileMeta {
            files: BTreeMap::from([(
                "index.ehf".to_owned(),
                TextMeta {
                    encoding: "cp1252".to_owned(),
                    line_ending: "crlf".to_owned(),
                    trailing_newline: true,
                    odd_lines: Vec::new(),
                },
            )]),
        };
        project.insert_client_file(
            "help/_meta.toml".to_owned(),
            text_meta_to_bytes("help/_meta.toml", &meta).expect("meta bytes"),
        );
        let fs = MemoryFs::new();
        let files = export(&mut project, &fs, "").expect("export client files");
        let help = files
            .iter()
            .find(|file| file.path == "help/index.ehf")
            .expect("exported help page");
        assert_eq!(
            help.bytes, b"Hello\r\n<bold>World</bold>\r\n",
            "CRLF project text must not double the carriage returns on export"
        );
    }

    #[test]
    fn case_only_duplicate_client_paths_are_rejected() {
        let mut project = Project::from_preset("0.0.28", "Case").unwrap();
        let error = import(
            &[
                ClientFile {
                    path: "GFX/gfx001.egf".into(),
                    bytes: vec![1, 2, 3],
                },
                ClientFile {
                    path: "gfx/gfx001.egf".into(),
                    bytes: vec![1, 2, 3],
                },
            ],
            &mut project,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("GFX/gfx001.egf"), "{error}");
        assert!(error.contains("gfx/gfx001.egf"), "{error}");
        assert!(error.contains("differ only in case"), "{error}");
    }

    #[test]
    fn uppercase_help_page_keeps_its_name_and_exports_standard_extension() {
        let mut project = Project::from_preset("0.0.28", "Case").unwrap();
        import(
            &[ClientFile {
                path: "HELP/FAQ.EHF".into(),
                bytes: b"<title>FAQ</title>\r\n".to_vec(),
            }],
            &mut project,
        )
        .expect("import uppercase help page");
        assert!(project.client_files.contains_key("help/FAQ.txt"));
        let files = export(&mut project, &MemoryFs::new(), "").expect("export client files");
        assert!(
            files.iter().any(|file| file.path == "help/FAQ.ehf"),
            "{:?}",
            files.iter().map(|file| &file.path).collect::<Vec<_>>()
        );
    }

    #[test]
    fn crlf_edf_project_toml_parses_same_as_lf() {
        let file = EdfFile {
            encoding: EdfEncoding::Plain,
            lines: vec!["one".to_owned(), "two".to_owned()],
            trailing_newline: true,
        };
        let canonical = edf_project_to_toml(&file).expect("canonical toml");
        let crlf_text = String::from_utf8(canonical)
            .expect("utf8")
            .replace('\n', "\r\n");
        let parsed =
            edf_project_from_toml("strings/dat001.toml", crlf_text.as_bytes()).expect("parse crlf");
        assert_eq!(parsed, file);
    }
}
