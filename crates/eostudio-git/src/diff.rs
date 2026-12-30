//! Semantic diffs between repository snapshots through `eostudio-core` parsing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use gix::bstr::ByteSlice;

use eostudio_core::keys::Key;
use eostudio_core::map_model::MapDocument;
use eostudio_core::project::Project;
use eostudio_core::record::toml::{record_from_toml_with_owner, record_to_toml};
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Role, Schema};
use eostudio_core::text::decode_cp1252;

use crate::error::{GitError, Result};
use crate::map_diff::{MapDiff, diff_maps};
use crate::project::{PathKind, ProjectPath, map_path};
use crate::repo::clean_through_pipeline;

/// What happened to a project item between two snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditStatus {
    Added,
    Modified,
    Deleted,
}

/// One side of a semantic diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffSide<'a> {
    /// A commit-ish: `HEAD`, a branch name, tag or commit id.
    Revision(&'a str),
    /// The current working tree on disk.
    WorkingTree,
}

/// A changed field of a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    pub field: String,
    /// The schema editor label for the field, falling back to the field name.
    pub label: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Semantic changes for one record file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordDiff {
    pub table: String,
    pub key: String,
    /// The record's readable name (its name-role field, or key).
    pub name: String,
    pub status: EditStatus,
    pub fields: Vec<FieldChange>,
}

/// A line in a text diff hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextLineKind {
    Context,
    Added,
    Removed,
}

/// One line of a text hunk with its old/new line numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDiffLine {
    pub kind: TextLineKind,
    pub text: String,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
}

/// A contiguous text diff hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextHunk {
    pub old_start: u32,
    pub old_length: u32,
    pub new_start: u32,
    pub new_length: u32,
    pub lines: Vec<TextDiffLine>,
}

/// Semantic changes for a quest source or client text file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDiff {
    pub path: String,
    pub status: EditStatus,
    pub hunks: Vec<TextHunk>,
}

/// The semantic change of one project file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileChange {
    Record(RecordDiff),
    Map(MapDiff),
    Text(TextDiff),
}

/// One changed project file with its mapped identity and readable name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticFileDiff {
    pub path: String,
    pub mapping: ProjectPath,
    pub name: Option<String>,
    pub change: FileChange,
}

/// All semantic file changes between two snapshots, sorted by path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SemanticDiff {
    pub files: Vec<SemanticFileDiff>,
}

impl SemanticDiff {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Finds the semantic change for a repository-relative path.
    pub fn file(&self, path: &str) -> Option<&SemanticFileDiff> {
        self.files.iter().find(|file| file.path == path)
    }
}

struct WorktreeFilter<'a> {
    pipeline: gix::filter::Pipeline<'a>,
    index: gix::worktree::IndexPersistedOrInMemory,
    attributes: Option<gix::AttributeStack<'a>>,
}

struct Snapshot<'a> {
    repo: &'a gix::Repository,
    root: PathBuf,
    tree: Option<BTreeMap<String, gix::ObjectId>>,
    filter: Option<WorktreeFilter<'a>>,
}

impl<'a> Snapshot<'a> {
    fn from_repo(repo: &'a gix::Repository, root: PathBuf, side: DiffSide<'_>) -> Result<Self> {
        match side {
            DiffSide::Revision(revision) => {
                let id = repo.rev_parse_single(revision)?;
                let commit = id.object()?.peel_to_commit()?;
                let tree = commit.tree()?;
                let mut blobs = BTreeMap::new();
                collect_tree_blobs(repo, &tree, "", &mut blobs)?;
                Ok(Self {
                    repo,
                    root,
                    tree: Some(blobs),
                    filter: None,
                })
            }
            DiffSide::WorkingTree => {
                // Build the filter pipeline once per snapshot; it loads the
                // index and attribute stack, so per-file construction is very
                // slow for large diffs.
                let (pipeline, index) = repo.filter_pipeline(None)?;
                let state: &gix::index::State = &index;
                let attributes = repo
                    .attributes_only(
                        state,
                        gix::worktree::stack::state::attributes::Source::WorktreeThenIdMapping,
                    )
                    .ok();
                Ok(Self {
                    repo,
                    root,
                    tree: None,
                    filter: Some(WorktreeFilter {
                        pipeline,
                        index,
                        attributes,
                    }),
                })
            }
        }
    }

    fn paths(&self) -> Result<BTreeSet<String>> {
        match &self.tree {
            Some(tree) => Ok(tree.keys().cloned().collect()),
            None => {
                let mut out = BTreeSet::new();
                collect_worktree_paths(&self.root, "", &mut out)?;
                Ok(out)
            }
        }
    }

    fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>> {
        match &self.tree {
            Some(tree) => {
                let Some(id) = tree.get(path) else {
                    return Ok(None);
                };
                let blob = self.repo.find_blob(*id)?;
                Ok(Some(blob.data.clone()))
            }
            None => {
                let Some(bytes) = crate::safety::read_worktree_file(&self.root, path)? else {
                    return Ok(None);
                };
                // Compare the cleaned (repository-form) working bytes, as
                // Git status does, so a CRLF checkout (core.autocrlf) is
                // not reported as a semantic change.
                let Some(filter) = self.filter.as_mut() else {
                    return Ok(Some(bytes));
                };
                let mut attr_outcome = gix::attrs::search::Outcome::default();
                attr_outcome.initialize_with_selection(
                    &Default::default(),
                    [
                        "crlf",
                        "ident",
                        "filter",
                        "eol",
                        "text",
                        "working-tree-encoding",
                    ],
                );
                match crate::repo::diff_filter_mode(
                    &mut filter.attributes,
                    &mut attr_outcome,
                    path,
                    gix::index::entry::Mode::FILE,
                ) {
                    crate::repo::DiffFilter::Skip => return Ok(Some(bytes)),
                    crate::repo::DiffFilter::Lfs => {
                        if crate::lfs::parse_pointer(&bytes).is_some() {
                            return Ok(Some(bytes));
                        }
                        return Ok(Some(crate::lfs::pointer_bytes(&bytes)));
                    }
                    crate::repo::DiffFilter::BuiltIn => {}
                }
                let filter_state: &gix::index::State = &filter.index;
                Ok(Some(clean_through_pipeline(
                    &mut filter.pipeline,
                    filter_state,
                    path,
                    &bytes,
                )?))
            }
        }
    }
}

fn collect_tree_blobs(
    repo: &gix::Repository,
    tree: &gix::Tree<'_>,
    prefix: &str,
    out: &mut BTreeMap<String, gix::ObjectId>,
) -> Result<()> {
    for entry in tree.iter() {
        let entry = entry?;
        let name = entry.filename().to_str_lossy().into_owned();
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        if entry.mode().is_tree() {
            let subtree = repo.find_tree(entry.object_id())?;
            collect_tree_blobs(repo, &subtree, &path, out)?;
        } else if entry.mode().is_blob() {
            out.insert(path, entry.object_id());
        }
    }
    Ok(())
}

fn collect_worktree_paths(root: &PathBuf, prefix: &str, out: &mut BTreeSet<String>) -> Result<()> {
    let dir = if prefix.is_empty() {
        root.clone()
    } else {
        root.join(prefix)
    };
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == ".git" {
            continue;
        }
        let path = if prefix.is_empty() {
            name.into_owned()
        } else {
            format!("{prefix}/{name}")
        };
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            collect_worktree_paths(root, &path, out)?;
        } else if file_type.is_file() || file_type.is_symlink() {
            out.insert(path);
        }
    }
    Ok(())
}

fn load_schemas(snapshot: &mut Snapshot<'_>) -> Result<BTreeMap<String, Schema>> {
    let mut sources: Vec<(String, String)> = Vec::new();
    for path in snapshot.paths()? {
        let Some(rest) = path.strip_prefix("schema/") else {
            continue;
        };
        let Some(table) = rest.strip_suffix(".toml") else {
            continue;
        };
        if table.contains('/') {
            continue;
        }
        if let Some(bytes) = snapshot.read(&path)? {
            let text = String::from_utf8(bytes).map_err(|error| GitError::Parse {
                path: path.clone(),
                message: error.to_string(),
            })?;
            sources.push((table.to_owned(), text));
        }
    }
    sources.sort_by(|a, b| a.0.cmp(&b.0));
    let mut known: Vec<&str> = sources.iter().map(|(table, _)| table.as_str()).collect();
    // Tables modelled outside the schema presets, referenced by refs (eostudio-core
    // presets::EXTRA_REF_TABLES).
    known.extend(["maps", "quests"]);
    let mut parsed: BTreeMap<String, Schema> = BTreeMap::new();
    let mut pending = Vec::new();
    for (table, source) in &sources {
        match Schema::parse(&format!("schema/{table}.toml"), source, &known) {
            Ok(schema) => {
                parsed.insert(table.clone(), schema);
            }
            Err(errors) => pending.push((table.clone(), source.clone(), errors.to_string())),
        }
    }
    for (table, source, original_error) in pending {
        let owners: Vec<Schema> = parsed.values().cloned().collect();
        let mut parsed_ok = false;
        for owner in owners {
            if let Ok(schema) =
                Schema::parse_with_owner(&format!("schema/{table}.toml"), &source, &known, &owner)
            {
                parsed.insert(table.clone(), schema);
                parsed_ok = true;
                break;
            }
        }
        if !parsed_ok {
            return Err(GitError::Parse {
                path: format!("schema/{table}.toml"),
                message: original_error,
            });
        }
    }
    Ok(parsed)
}

pub(crate) fn semantic_diff(
    repo: &gix::Repository,
    root: &std::path::Path,
    from: DiffSide<'_>,
    to: DiffSide<'_>,
) -> Result<SemanticDiff> {
    let mut from_snapshot = Snapshot::from_repo(repo, root.to_path_buf(), from)?;
    let mut to_snapshot = Snapshot::from_repo(repo, root.to_path_buf(), to)?;

    let mut schemas = load_schemas(&mut from_snapshot)?;
    for (table, schema) in load_schemas(&mut to_snapshot)? {
        schemas.entry(table).or_insert(schema);
    }

    let from_paths = from_snapshot.paths()?;
    let to_paths = to_snapshot.paths()?;
    let mut paths: BTreeSet<String> = BTreeSet::new();
    paths.extend(from_paths);
    paths.extend(to_paths);

    let mut files = Vec::new();
    for path in paths {
        let mapping = map_path(&path);
        if !matches!(
            mapping.kind,
            PathKind::Record
                | PathKind::Map
                | PathKind::Quest
                | PathKind::Client
                | PathKind::ClientTables
                | PathKind::Gui
        ) {
            continue;
        }
        let old = from_snapshot.read(&path)?;
        let new = to_snapshot.read(&path)?;
        if old == new {
            continue;
        }
        let status = match (&old, &new) {
            (None, Some(_)) => EditStatus::Added,
            (Some(_), None) => EditStatus::Deleted,
            _ => EditStatus::Modified,
        };
        let change = match mapping.kind {
            PathKind::Record => {
                let table = mapping.table.as_deref().unwrap_or_default();
                let key = mapping.key.as_deref().unwrap_or_default();
                if schemas.contains_key(table) {
                    FileChange::Record(diff_record(
                        &schemas,
                        &path,
                        table,
                        key,
                        old.as_deref(),
                        new.as_deref(),
                    )?)
                } else {
                    FileChange::Text(text_diff(
                        &path,
                        old.as_deref(),
                        new.as_deref(),
                        status,
                        PathKind::Record,
                    ))
                }
            }
            PathKind::Map => {
                let schema = schemas.get("maps").ok_or_else(|| GitError::Parse {
                    path: path.clone(),
                    message: "missing schema table `maps`".to_owned(),
                })?;
                let old_map = match old.as_deref() {
                    Some(bytes) => Some(parse_map(schema, &path, bytes)?),
                    None => None,
                };
                let new_map = match new.as_deref() {
                    Some(bytes) => Some(parse_map(schema, &path, bytes)?),
                    None => None,
                };
                let mut diff = diff_maps(schema, old_map.as_ref(), new_map.as_ref());
                if diff.name.trim().is_empty() {
                    diff.name = mapping.key.clone().unwrap_or_else(|| path.clone());
                }
                FileChange::Map(diff)
            }
            PathKind::Quest | PathKind::Client | PathKind::ClientTables | PathKind::Gui => {
                FileChange::Text(text_diff(
                    &path,
                    old.as_deref(),
                    new.as_deref(),
                    status,
                    mapping.kind,
                ))
            }
            _ => continue,
        };
        let name = match &change {
            FileChange::Record(diff) => Some(diff.name.clone()),
            FileChange::Map(diff) => Some(diff.name.clone()),
            FileChange::Text(_) => mapping.key.clone(),
        };
        files.push(SemanticFileDiff {
            path,
            mapping,
            name,
            change,
        });
    }

    Ok(SemanticDiff { files })
}

/// Semantic diff of one project file between two byte snapshots (for example
/// the in-memory unsaved version and the file on disk). `before` is the left
/// side and `after` the right side, matching [`GitRepo::semantic_diff`].
pub fn semantic_file_diff(
    project: &Project,
    path: &str,
    before: Option<&[u8]>,
    after: Option<&[u8]>,
) -> Result<Option<SemanticFileDiff>> {
    if before == after {
        return Ok(None);
    }
    let path = path.replace('\\', "/");
    let mapping = map_path(&path);
    let schemas: BTreeMap<String, Schema> = project
        .schemas
        .iter()
        .map(|(table, schema)| (table.clone(), schema.clone()))
        .collect();
    let status = match (&before, &after) {
        (None, Some(_)) => EditStatus::Added,
        (Some(_), None) => EditStatus::Deleted,
        _ => EditStatus::Modified,
    };
    let change = match mapping.kind {
        PathKind::Record => {
            let table = mapping.table.as_deref().unwrap_or_default();
            let key = mapping.key.as_deref().unwrap_or_default();
            if schemas.contains_key(table) {
                FileChange::Record(diff_record(&schemas, &path, table, key, before, after)?)
            } else {
                FileChange::Text(text_diff(&path, before, after, status, PathKind::Record))
            }
        }
        PathKind::Map => {
            let schema = schemas.get("maps").ok_or_else(|| GitError::Parse {
                path: path.clone(),
                message: "missing schema table `maps`".to_owned(),
            })?;
            let old_map = match before {
                Some(bytes) => Some(parse_map(schema, &path, bytes)?),
                None => None,
            };
            let new_map = match after {
                Some(bytes) => Some(parse_map(schema, &path, bytes)?),
                None => None,
            };
            let mut diff = diff_maps(schema, old_map.as_ref(), new_map.as_ref());
            if diff.name.trim().is_empty() {
                diff.name = mapping.key.clone().unwrap_or_else(|| path.clone());
            }
            FileChange::Map(diff)
        }
        PathKind::Quest
        | PathKind::Client
        | PathKind::QuestMeta
        | PathKind::ClientTables
        | PathKind::Gui => FileChange::Text(text_diff(&path, before, after, status, mapping.kind)),
        _ => FileChange::Text(text_diff(&path, before, after, status, PathKind::Client)),
    };
    let name = match &change {
        FileChange::Record(diff) => Some(diff.name.clone()),
        FileChange::Map(diff) => Some(diff.name.clone()),
        FileChange::Text(_) => mapping.key.clone(),
    };
    Ok(Some(SemanticFileDiff {
        path,
        mapping,
        name,
        change,
    }))
}

fn parse_map(schema: &Schema, path: &str, bytes: &[u8]) -> Result<MapDocument> {
    let text = std::str::from_utf8(bytes).map_err(|error| GitError::Parse {
        path: path.to_owned(),
        message: error.to_string(),
    })?;
    MapDocument::from_toml(schema, text).map_err(|error| GitError::Parse {
        path: path.to_owned(),
        message: error.to_string(),
    })
}

type LoadedRecord = (Record, Vec<(String, Vec<Record>)>);

fn parse_record(
    schemas: &BTreeMap<String, Schema>,
    path: &str,
    table: &str,
    key: &str,
    bytes: &[u8],
) -> Result<LoadedRecord> {
    let schema = schemas.get(table).ok_or_else(|| GitError::Parse {
        path: path.to_owned(),
        message: format!("unknown schema table `{table}`"),
    })?;
    let text = std::str::from_utf8(bytes).map_err(|error| GitError::Parse {
        path: path.to_owned(),
        message: error.to_string(),
    })?;
    let owner_key = Key::new(key.to_owned()).map_err(|error| GitError::Parse {
        path: path.to_owned(),
        message: error.to_string(),
    })?;
    let attached_schemas: Vec<&Schema> = schemas
        .values()
        .filter(|candidate| {
            candidate
                .attach_to
                .as_ref()
                .is_some_and(|attachment| attachment.table == table)
        })
        .collect();
    record_from_toml_with_owner(schema, &owner_key, text, &attached_schemas).map_err(|error| {
        GitError::Parse {
            path: path.to_owned(),
            message: error.to_string(),
        }
    })
}

fn diff_record(
    schemas: &BTreeMap<String, Schema>,
    path: &str,
    table: &str,
    key: &str,
    old_bytes: Option<&[u8]>,
    new_bytes: Option<&[u8]>,
) -> Result<RecordDiff> {
    let old = match old_bytes {
        Some(bytes) => Some(parse_record(schemas, path, table, key, bytes)?),
        None => None,
    };
    let new = match new_bytes {
        Some(bytes) => Some(parse_record(schemas, path, table, key, bytes)?),
        None => None,
    };
    let status = match (&old, &new) {
        (None, Some(_)) => EditStatus::Added,
        (Some(_), None) => EditStatus::Deleted,
        _ => EditStatus::Modified,
    };
    let schema = schemas.get(table).ok_or_else(|| GitError::Parse {
        path: path.to_owned(),
        message: format!("unknown schema table `{table}`"),
    })?;
    let old_record = old.as_ref().map(|(record, _)| record);
    let new_record = new.as_ref().map(|(record, _)| record);
    let name = record_name(schema, new_record)
        .or_else(|| record_name(schema, old_record))
        .unwrap_or_else(|| key.to_owned());

    let mut fields = Vec::new();
    for field in &schema.fields {
        let before = old_record.and_then(|record| record.get(&field.name));
        let after = new_record.and_then(|record| record.get(&field.name));
        if before == after {
            continue;
        }
        let label = field
            .presentation_for(new_record.or(old_record).unwrap_or(&Record::new()))
            .label
            .unwrap_or_else(|| field.name.clone());
        fields.push(FieldChange {
            field: field.name.clone(),
            label,
            before: before.map(format_value),
            after: after.map(format_value),
        });
    }

    let old_attached = old
        .as_ref()
        .map(|(_, attached)| attached)
        .map(|attached| attached_map(attached))
        .unwrap_or_default();
    let new_attached = new
        .as_ref()
        .map(|(_, attached)| attached)
        .map(|attached| attached_map(attached))
        .unwrap_or_default();
    let mut attached_names: BTreeSet<String> = BTreeSet::new();
    attached_names.extend(old_attached.keys().cloned());
    attached_names.extend(new_attached.keys().cloned());
    for attached_table in attached_names {
        let old_list = old_attached.get(&attached_table);
        let new_list = new_attached.get(&attached_table);
        if old_list == new_list {
            continue;
        }
        let Some(attached_schema) = schemas.get(&attached_table) else {
            continue;
        };
        let format_list = |records: Option<&Vec<Record>>| {
            records
                .filter(|records| !records.is_empty())
                .map(|records| {
                    records
                        .iter()
                        .map(|record| record_to_toml(attached_schema, record, &[]))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
        };
        fields.push(FieldChange {
            field: attached_table.clone(),
            label: attached_table.clone(),
            before: format_list(old_list),
            after: format_list(new_list),
        });
    }

    Ok(RecordDiff {
        table: table.to_owned(),
        key: key.to_owned(),
        name,
        status,
        fields,
    })
}

fn attached_map(attached: &[(String, Vec<Record>)]) -> BTreeMap<String, Vec<Record>> {
    attached
        .iter()
        .map(|(table, records)| (table.clone(), records.clone()))
        .collect()
}

fn record_name(schema: &Schema, record: Option<&Record>) -> Option<String> {
    let record = record?;
    let field = schema.fields.iter().find(|field| field.role(&Role::Name))?;
    match record.get(&field.name) {
        Some(Value::Str(name)) if !name.trim().is_empty() => Some(name.clone()),
        _ => None,
    }
}

fn reference_text(reference: &RefValue) -> String {
    match reference {
        RefValue::None => String::new(),
        RefValue::Key(key) => key.to_string(),
        RefValue::Dangling(id) => id.to_string(),
    }
}

fn format_value(value: &Value) -> String {
    match value {
        Value::Int(number) => number.to_string(),
        Value::Str(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Enum(variant) => variant.clone(),
        Value::Ref(reference) => reference_text(reference),
        Value::List(values) => {
            let parts: Vec<String> = values.iter().map(format_value).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Struct(record) => {
            let parts: Vec<String> = record
                .iter()
                .map(|(name, value)| format!("{name} = {}", format_value(value)))
                .collect();
            format!("{{ {} }}", parts.join(", "))
        }
    }
}

fn text_diff(
    path: &str,
    old_bytes: Option<&[u8]>,
    new_bytes: Option<&[u8]>,
    status: EditStatus,
    kind: PathKind,
) -> TextDiff {
    let old_text = old_bytes
        .map(|bytes| decode_text(bytes, kind))
        .unwrap_or_default();
    let new_text = new_bytes
        .map(|bytes| decode_text(bytes, kind))
        .unwrap_or_default();
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    TextDiff {
        path: path.to_owned(),
        status,
        hunks: diff_lines(&old_lines, &new_lines),
    }
}

fn decode_text(bytes: &[u8], kind: PathKind) -> String {
    if kind == PathKind::Quest {
        return decode_cp1252(bytes);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => decode_cp1252(bytes),
    }
}

#[derive(Debug, Clone, Copy)]
enum Op<'a> {
    Context(&'a str),
    Added(&'a str),
    Removed(&'a str),
}

fn diff_lines(old: &[&str], new: &[&str]) -> Vec<TextHunk> {
    const CONTEXT: usize = 3;
    let n = old.len();
    let m = new.len();
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if old[i] == new[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let mut ops = Vec::with_capacity(n + m);
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i] == new[j] {
            ops.push(Op::Context(old[i]));
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            ops.push(Op::Removed(old[i]));
            i += 1;
        } else {
            ops.push(Op::Added(new[j]));
            j += 1;
        }
    }
    while i < n {
        ops.push(Op::Removed(old[i]));
        i += 1;
    }
    while j < m {
        ops.push(Op::Added(new[j]));
        j += 1;
    }

    let changes: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(index, op)| (!matches!(op, Op::Context(_))).then_some(index))
        .collect();
    if changes.is_empty() {
        return Vec::new();
    }

    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for index in changes {
        let start = index.saturating_sub(CONTEXT);
        let end = (index + 1 + CONTEXT).min(ops.len());
        if let Some((_, last_end)) = ranges.last_mut()
            && start <= *last_end
        {
            *last_end = (*last_end).max(end);
            continue;
        }
        ranges.push((start, end));
    }

    let mut old_before = vec![0u32; ops.len() + 1];
    let mut new_before = vec![0u32; ops.len() + 1];
    for (index, op) in ops.iter().enumerate() {
        old_before[index + 1] =
            old_before[index] + u32::from(matches!(op, Op::Context(_) | Op::Removed(_)));
        new_before[index + 1] =
            new_before[index] + u32::from(matches!(op, Op::Context(_) | Op::Added(_)));
    }

    let mut hunks = Vec::new();
    for (start, end) in ranges {
        let old_start = old_before[start] + 1;
        let new_start = new_before[start] + 1;
        let old_length = old_before[end] - old_before[start];
        let new_length = new_before[end] - new_before[start];
        let mut lines = Vec::new();
        let mut old_line = old_before[start] + 1;
        let mut new_line = new_before[start] + 1;
        for op in &ops[start..end] {
            match op {
                Op::Context(text) => {
                    lines.push(TextDiffLine {
                        kind: TextLineKind::Context,
                        text: (*text).to_owned(),
                        old_line: Some(old_line),
                        new_line: Some(new_line),
                    });
                    old_line += 1;
                    new_line += 1;
                }
                Op::Removed(text) => {
                    lines.push(TextDiffLine {
                        kind: TextLineKind::Removed,
                        text: (*text).to_owned(),
                        old_line: Some(old_line),
                        new_line: None,
                    });
                    old_line += 1;
                }
                Op::Added(text) => {
                    lines.push(TextDiffLine {
                        kind: TextLineKind::Added,
                        text: (*text).to_owned(),
                        old_line: None,
                        new_line: Some(new_line),
                    });
                    new_line += 1;
                }
            }
        }
        hunks.push(TextHunk {
            old_start,
            old_length,
            new_start,
            new_length,
            lines,
        });
    }
    hunks
}
