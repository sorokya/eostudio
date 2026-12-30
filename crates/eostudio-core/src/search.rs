//! Project-wide Find (DESIGN.md §6.1, M5).
//!
//! The search walks every record through its schema (keys, strings, enum
//! labels and reference display names, including attached tables), the fixed
//! map model (name, signs, warp destinations, NPC and item spawns), and the
//! project's client text files (EDF string tables and EHF help pages). No
//! table or field names are special-cased: field labels and references come
//! from each project's own schema (D37).
//!
//! Searches are incremental: [`SearchJob`] holds a queue of tasks and
//! [`SearchJob::step`] processes one task per call, so the UI can drive it in
//! timer slices without threads. Dropping or [`SearchJob::cancel`]ing a job
//! cancels it immediately; a new query simply starts a new job.

use std::collections::{BTreeSet, VecDeque};
use std::ops::Range;

use serde::Deserialize;

use crate::edit::FieldPath;
use crate::keys::Key;
use crate::map_model::{
    MapDocument, entity_coord, entity_coord_triples, entity_first_ref, entity_layer_by_role,
    entity_layer_records, header_field, sign_text,
};
use crate::project::Project;
use crate::record::{Record, RefValue, Value};
use crate::schema::{Field, FieldRef, FieldType, Role, Schema};

/// Which parts of a project a search covers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchScope {
    /// Record tables to search (including attached tables such as `drops` and
    /// `talk`). Each name must match a schema table in the project.
    pub tables: BTreeSet<String>,
    /// Search map names, signs, warps by destination map name, and NPC/item
    /// spawns by display name.
    pub maps: bool,
    /// Search EDF string tables stored under `client/strings/`.
    pub client_text: bool,
    /// Search EHF help pages stored under `client/help/`.
    pub help: bool,
    /// Search quest sources stored under `quests/`.
    pub quests: bool,
}

impl SearchScope {
    /// A scope covering every record table and client text category of `project`.
    pub fn all(project: &Project) -> Self {
        Self {
            tables: project.schemas.keys().cloned().collect(),
            maps: true,
            client_text: true,
            help: true,
            quests: true,
        }
    }

    /// Whether the scope covers anything at all.
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty() && !self.maps && !self.client_text && !self.help && !self.quests
    }
}

/// The query text and matching options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub text: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub scope: SearchScope,
}

impl SearchQuery {
    /// A case-insensitive, substring search over `scope`.
    pub fn new(text: impl Into<String>, scope: SearchScope) -> Self {
        Self {
            text: text.into(),
            match_case: false,
            whole_word: false,
            scope,
        }
    }
}

/// How results are grouped in the Find results panel.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SearchGroup {
    /// A schema table name (normal or attached).
    Table(String),
    /// Map names, signs, warps and spawns.
    Map,
    /// EDF client string tables.
    ClientText,
    /// EHF help pages.
    Help,
    /// Quest sources (hook for M8).
    Quest,
}

/// Where a match lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchLocation {
    /// A field in a normal record. `path` is `None` when the record's key
    /// matched rather than a field.
    Record {
        table: String,
        key: Key,
        path: Option<FieldPath>,
    },
    /// A field in a record attached to an owner record (`drops`, `talk`, ...).
    Attached {
        owner_table: String,
        owner_key: Key,
        table: String,
        index: usize,
        path: Option<FieldPath>,
    },
    /// A map property or entity. `x`/`y` are set for signs, warps and spawns.
    Map {
        key: Key,
        x: Option<i32>,
        y: Option<i32>,
        field: String,
    },
    /// A line in an EDF string table project file (`strings/*.toml`).
    ClientText { file: String, line: u32 },
    /// A line in an EHF help page project file (`help/*.txt`).
    HelpPage { file: String, line: u32 },
    /// Hook for quest source matches (M8). Search does not emit this yet.
    Quest { key: Key, line: u32 },
}

impl SearchLocation {
    /// The group this location is shown under.
    pub fn group(&self) -> SearchGroup {
        match self {
            Self::Record { table, .. } => SearchGroup::Table(table.clone()),
            Self::Attached { table, .. } => SearchGroup::Table(table.clone()),
            Self::Map { .. } => SearchGroup::Map,
            Self::ClientText { .. } => SearchGroup::ClientText,
            Self::HelpPage { .. } => SearchGroup::Help,
            Self::Quest { .. } => SearchGroup::Quest,
        }
    }
}

/// One result row: a text value containing at least one match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub location: SearchLocation,
    /// The full matched text (field value, enum label, reference name, map
    /// sign text, EDF line, or visible help line).
    pub text: String,
    /// Byte ranges of every match inside `text`, in ascending order.
    pub ranges: Vec<Range<usize>>,
    /// Human-readable row caption naming the target and field.
    pub caption: String,
}

impl SearchMatch {
    /// The group this match belongs to.
    pub fn group(&self) -> SearchGroup {
        self.location.group()
    }
}

/// Incremental project search.
///
/// Each [`step`](Self::step) processes one record, attached record, map or
/// client text file. The UI calls it from a timer slice; dropping the job when
/// the query changes cancels the search.
#[derive(Debug)]
pub struct SearchJob {
    matcher: Matcher,
    tasks: VecDeque<SearchTask>,
    cancelled: bool,
}

#[derive(Debug)]
enum SearchTask {
    Record {
        table: String,
        key: Key,
    },
    Attached {
        table: String,
        owner_key: Key,
        index: usize,
    },
    Map {
        key: Key,
    },
    ClientText {
        relative: String,
    },
    Help {
        relative: String,
    },
    Quest {
        key: Key,
    },
}

impl SearchJob {
    /// Creates a job for `query` over `project`.
    pub fn new(project: &Project, query: SearchQuery) -> Self {
        let matcher = Matcher::new(&query);
        let mut tasks = VecDeque::new();
        if !query.text.is_empty() && !query.scope.is_empty() {
            let scope = &query.scope;
            for (table, schema) in &project.schemas {
                if !scope.tables.contains(table) {
                    continue;
                }
                if schema.attach_to.is_none() {
                    if let Some(records) = project.tables.get(table) {
                        let mut keys: Vec<&Key> = records.keys().collect();
                        keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
                        for key in keys {
                            tasks.push_back(SearchTask::Record {
                                table: table.clone(),
                                key: key.clone(),
                            });
                        }
                    }
                } else if let Some(by_owner) = project.attached.get(table) {
                    let mut owners: Vec<&Key> = by_owner.keys().collect();
                    owners.sort_by(|left, right| left.as_str().cmp(right.as_str()));
                    for owner_key in owners {
                        let Some(records) = by_owner.get(owner_key) else {
                            continue;
                        };
                        for index in 0..records.len() {
                            tasks.push_back(SearchTask::Attached {
                                table: table.clone(),
                                owner_key: owner_key.clone(),
                                index,
                            });
                        }
                    }
                }
            }
            if scope.maps {
                let mut keys: Vec<&Key> = project.map_documents.keys().collect();
                keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
                for key in keys {
                    tasks.push_back(SearchTask::Map { key: key.clone() });
                }
            }
            if scope.client_text {
                let mut files: Vec<&String> = project
                    .client_files
                    .keys()
                    .filter(|relative| is_client_text_file(relative))
                    .collect();
                files.sort();
                for relative in files {
                    tasks.push_back(SearchTask::ClientText {
                        relative: relative.clone(),
                    });
                }
            }
            if scope.help {
                let mut files: Vec<&String> = project
                    .client_files
                    .keys()
                    .filter(|relative| is_help_file(relative))
                    .collect();
                files.sort();
                for relative in files {
                    tasks.push_back(SearchTask::Help {
                        relative: relative.clone(),
                    });
                }
            }
            if scope.quests {
                let mut keys: Vec<&Key> = project.quests.keys().collect();
                keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
                for key in keys {
                    tasks.push_back(SearchTask::Quest { key: key.clone() });
                }
            }
        }
        Self {
            matcher,
            tasks,
            cancelled: false,
        }
    }

    /// Whether the job has no more work (finished or cancelled).
    pub fn is_done(&self) -> bool {
        self.cancelled || self.tasks.is_empty()
    }

    /// Cancels the job; future steps do nothing.
    pub fn cancel(&mut self) {
        self.cancelled = true;
        self.tasks.clear();
    }

    /// Number of unprocessed tasks, for progress display and tests.
    pub fn remaining_tasks(&self) -> usize {
        if self.cancelled { 0 } else { self.tasks.len() }
    }

    /// Advances one task and returns its matches (`Some` even when empty).
    /// Returns `None` when the job is done or cancelled.
    pub fn step(&mut self, project: &Project) -> Option<Vec<SearchMatch>> {
        if self.cancelled {
            return None;
        }
        let task = self.tasks.pop_front()?;
        let mut out = Vec::new();
        match task {
            SearchTask::Record { table, key } => {
                if let Some(schema) = project.schema(&table)
                    && let Some(record) = project
                        .tables
                        .get(&table)
                        .and_then(|records| records.get(&key))
                {
                    let origin = Origin::Record {
                        table: table.clone(),
                        key: key.clone(),
                    };
                    let name = record_display_name(project, &table, &key);
                    search_record(
                        project,
                        schema,
                        &origin,
                        &name,
                        record,
                        Some(&key),
                        &mut out,
                        &self.matcher,
                    );
                }
            }
            SearchTask::Attached {
                table,
                owner_key,
                index,
            } => {
                let Some(schema) = project.schema(&table) else {
                    return Some(out);
                };
                let Some(attachment) = &schema.attach_to else {
                    return Some(out);
                };
                let Some(record) = project
                    .attached
                    .get(&table)
                    .and_then(|by_owner| by_owner.get(&owner_key))
                    .and_then(|records| records.get(index))
                else {
                    return Some(out);
                };
                let owner_table = attachment.table.clone();
                let owner_name = display_name_for_key(project, &owner_table, &owner_key)
                    .unwrap_or_else(|| owner_key.as_str().to_owned());
                let origin = Origin::Attached {
                    owner_table,
                    owner_key,
                    table,
                    index,
                };
                search_record(
                    project,
                    schema,
                    &origin,
                    &owner_name,
                    record,
                    None,
                    &mut out,
                    &self.matcher,
                );
            }
            SearchTask::Map { key } => {
                if let (Some(map), Some(schema)) =
                    (project.map_documents.get(&key), project.map_schema())
                {
                    search_map(project, schema, &key, map, &mut out, &self.matcher);
                }
            }
            SearchTask::ClientText { relative } => {
                search_client_text(project, &relative, &mut out, &self.matcher);
            }
            SearchTask::Help { relative } => {
                search_help(project, &relative, &mut out, &self.matcher);
            }
            SearchTask::Quest { key } => {
                if let Some(source) = project.quests.get(&key) {
                    search_quest(&key, &source.text, &mut out, &self.matcher);
                }
            }
        }
        Some(out)
    }

    /// Runs all remaining tasks and returns every match in deterministic order.
    pub fn run_all(mut self, project: &Project) -> Vec<SearchMatch> {
        let mut out = Vec::new();
        while !self.is_done() {
            let Some(mut matches) = self.step(project) else {
                break;
            };
            out.append(&mut matches);
        }
        out
    }
}

/// Runs a complete search over `project`.
pub fn search(project: &Project, query: &SearchQuery) -> Vec<SearchMatch> {
    SearchJob::new(project, query.clone()).run_all(project)
}

/// Returns the display lines of one project client text file (`strings/*.toml`
/// or `help/*.txt`) for a text viewer. EDF lines are decoded from the project
/// TOML; help pages are the stored UTF-8 lines.
pub fn client_document_lines(project: &Project, relative: &str) -> Option<Vec<String>> {
    let bytes = project.client_files.get(relative)?;
    if is_client_text_file(relative) {
        return edf_lines(bytes);
    }
    if is_help_file(relative) {
        let text = std::str::from_utf8(bytes).ok()?;
        return Some(text.lines().map(str::to_owned).collect());
    }
    None
}

fn is_client_text_file(relative: &str) -> bool {
    relative.starts_with("strings/") && relative.ends_with(".toml")
}

fn is_help_file(relative: &str) -> bool {
    relative.starts_with("help/") && relative.ends_with(".txt")
}

#[derive(Deserialize)]
struct EdfProjectFile {
    lines: Vec<String>,
}

fn edf_lines(bytes: &[u8]) -> Option<Vec<String>> {
    let text = std::str::from_utf8(bytes).ok()?;
    toml::from_str::<EdfProjectFile>(text)
        .ok()
        .map(|file| file.lines)
}

fn search_client_text(
    project: &Project,
    relative: &str,
    out: &mut Vec<SearchMatch>,
    matcher: &Matcher,
) {
    let Some(lines) = client_document_lines(project, relative) else {
        return;
    };
    for (index, line) in lines.iter().enumerate() {
        let line_number = index as u32 + 1;
        push_text(
            out,
            matcher,
            SearchLocation::ClientText {
                file: relative.to_owned(),
                line: line_number,
            },
            format!("{relative} \u{2014} line {line_number}"),
            line,
        );
    }
}

fn search_help(project: &Project, relative: &str, out: &mut Vec<SearchMatch>, matcher: &Matcher) {
    let Some(lines) = client_document_lines(project, relative) else {
        return;
    };
    for (index, raw) in lines.iter().enumerate() {
        let line_number = index as u32 + 1;
        let visible = ehf_visible_text(raw);
        push_text(
            out,
            matcher,
            SearchLocation::HelpPage {
                file: relative.to_owned(),
                line: line_number,
            },
            format!("{relative} \u{2014} line {line_number}"),
            &visible,
        );
    }
}

fn search_quest(key: &Key, text: &str, out: &mut Vec<SearchMatch>, matcher: &Matcher) {
    for (index, line) in text.lines().enumerate() {
        let line_number = index as u32 + 1;
        push_text(
            out,
            matcher,
            SearchLocation::Quest {
                key: key.clone(),
                line: line_number,
            },
            format!("{key} \u{2014} line {line_number}"),
            line,
        );
    }
}

/// The visible text of one stored EHF line: the tag (and its angle brackets) is
/// omitted, matching `ehf::parse_line`'s tag/prefix/text split.
fn ehf_visible_text(line: &str) -> String {
    let Some(open) = line.find('<') else {
        return line.to_owned();
    };
    let Some(relative_close) = line[open..].find('>') else {
        return line.to_owned();
    };
    let close = open + relative_close;
    let mut out = String::with_capacity(line.len());
    out.push_str(&line[..open]);
    out.push_str(&line[close + 1..]);
    out
}

#[derive(Debug, Clone)]
enum Origin {
    Record {
        table: String,
        key: Key,
    },
    Attached {
        owner_table: String,
        owner_key: Key,
        table: String,
        index: usize,
    },
}

impl Origin {
    fn location(&self, path: Option<FieldPath>) -> SearchLocation {
        match self {
            Self::Record { table, key } => SearchLocation::Record {
                table: table.clone(),
                key: key.clone(),
                path,
            },
            Self::Attached {
                owner_table,
                owner_key,
                table,
                index,
            } => SearchLocation::Attached {
                owner_table: owner_table.clone(),
                owner_key: owner_key.clone(),
                table: table.clone(),
                index: *index,
                path,
            },
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn search_record(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    record_name: &str,
    record: &Record,
    key: Option<&Key>,
    out: &mut Vec<SearchMatch>,
    matcher: &Matcher,
) {
    let name_matches = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .and_then(|field| record.get(&field.name))
        .and_then(|value| match value {
            Value::Str(name) => Some(!matcher.ranges(name).is_empty()),
            _ => None,
        })
        .unwrap_or(false);
    if let Some(key) = key
        && !name_matches
    {
        push_text(
            out,
            matcher,
            origin.location(None),
            format!("{record_name} \u{2014} Key"),
            key.as_str(),
        );
    }
    search_fields(
        project,
        schema,
        origin,
        record_name,
        &schema.fields,
        record,
        &FieldPath::default(),
        out,
        matcher,
    );
}

#[allow(clippy::too_many_arguments)]
fn search_fields(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    record_name: &str,
    fields: &[Field],
    record: &Record,
    prefix: &FieldPath,
    out: &mut Vec<SearchMatch>,
    matcher: &Matcher,
) {
    for field in fields {
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let presentation = field.presentation_for(record);
        let label = presentation
            .label
            .clone()
            .unwrap_or_else(|| field.name.clone());
        let path = prefix.field(&field.name);
        search_value(
            project,
            schema,
            origin,
            record_name,
            &label,
            &field.ty,
            presentation.reference.as_ref(),
            field.element_reference.as_ref(),
            value,
            &path,
            fields,
            record,
            out,
            matcher,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn search_value(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    record_name: &str,
    label: &str,
    ty: &FieldType,
    reference: Option<&FieldRef>,
    element_reference: Option<&FieldRef>,
    value: &Value,
    path: &FieldPath,
    scope_fields: &[Field],
    scope_record: &Record,
    out: &mut Vec<SearchMatch>,
    matcher: &Matcher,
) {
    let caption = format!("{record_name} \u{2014} {label}");
    match ty {
        FieldType::String { .. } => {
            if let Value::Str(text) = value {
                push_text(
                    out,
                    matcher,
                    origin.location(Some(path.clone())),
                    caption,
                    text,
                );
            }
        }
        FieldType::Enum { name } => {
            let enum_label = match value {
                Value::Enum(label) => Some(label.clone()),
                Value::Int(number) => schema
                    .enum_def(name)
                    .and_then(|definition| definition.variant(*number))
                    .map(str::to_owned),
                _ => None,
            };
            if let Some(text) = enum_label {
                push_text(
                    out,
                    matcher,
                    origin.location(Some(path.clone())),
                    caption,
                    &text,
                );
            }
        }
        FieldType::Int { .. } => {
            if let Some(reference) = reference
                && let Some(table) =
                    resolve_ref_table(reference, scope_fields, schema, scope_record)
                && let Some(text) = referenced_display_name(project, &table, value)
            {
                push_text(
                    out,
                    matcher,
                    origin.location(Some(path.clone())),
                    caption,
                    &text,
                );
            }
        }
        FieldType::Bool => {}
        FieldType::List { item, .. } => {
            let Value::List(values) = value else {
                return;
            };
            for (index, element) in values.iter().enumerate() {
                let element_path = path.index(index);
                search_value(
                    project,
                    schema,
                    origin,
                    record_name,
                    label,
                    item,
                    element_reference,
                    element_reference,
                    element,
                    &element_path,
                    scope_fields,
                    scope_record,
                    out,
                    matcher,
                );
            }
        }
        FieldType::Struct(subfields) => {
            let Value::Struct(inner) = value else {
                return;
            };
            search_fields(
                project,
                schema,
                origin,
                record_name,
                subfields,
                inner,
                path,
                out,
                matcher,
            );
        }
    }
}

fn resolve_ref_table(
    reference: &FieldRef,
    scope_fields: &[Field],
    schema: &Schema,
    record: &Record,
) -> Option<String> {
    match reference {
        FieldRef::Table(table) => Some(table.clone()),
        FieldRef::Polymorphic { by, map } => {
            let by_field = scope_fields.iter().find(|field| field.name == *by)?;
            let FieldType::Enum { name } = &by_field.ty else {
                return None;
            };
            let variant = match record.get(by)? {
                Value::Enum(label) => label.clone(),
                Value::Int(number) => schema
                    .enum_def(name)
                    .and_then(|definition| definition.variant(*number))?
                    .to_owned(),
                _ => return None,
            };
            map.get(&variant).cloned()
        }
    }
}

fn referenced_display_name(project: &Project, table: &str, value: &Value) -> Option<String> {
    match value {
        Value::Ref(RefValue::Key(key)) => display_name_for_key(project, table, key),
        Value::Ref(RefValue::None) => None,
        Value::Ref(RefValue::Dangling(id)) => {
            let key = project.lock.table(table)?.key_of(*id)?;
            display_name_for_key(project, table, key)
        }
        Value::Int(id) if *id > 0 => {
            let id = u32::try_from(*id).ok()?;
            let key = project.lock.table(table)?.key_of(id)?;
            display_name_for_key(project, table, key)
        }
        _ => None,
    }
}

fn referenced_display_name_from_ref(
    project: &Project,
    table: &str,
    reference: &RefValue,
) -> Option<String> {
    match reference {
        RefValue::Key(key) => display_name_for_key(project, table, key),
        RefValue::None => None,
        RefValue::Dangling(id) => {
            let key = project.lock.table(table)?.key_of(*id)?;
            display_name_for_key(project, table, key)
        }
    }
}

fn display_name_for_key(project: &Project, table: &str, key: &Key) -> Option<String> {
    if table == "maps" {
        let map = project.map_documents.get(key)?;
        let schema = project.map_schema()?;
        return Some(map_display_name(key, map, schema));
    }
    if table == "quests" {
        if !project.quests.contains_key(key) {
            return None;
        }
        if let Some(meta) = project.quest_meta.get(key) {
            let title = meta.title.trim();
            if !title.is_empty() {
                return Some(title.to_owned());
            }
        }
        let source_name = project
            .quests
            .get(key)
            .and_then(|source| crate::quest::quest_source_name(&source.text));
        return Some(source_name.unwrap_or_else(|| crate::keys::plain_record_name("quests", key)));
    }
    let record = project.tables.get(table)?.get(key)?;
    let schema = project.schema(table)?;
    let name = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .and_then(|field| match record.get(&field.name) {
            Some(Value::Str(name)) if !name.trim().is_empty() => Some(name.clone()),
            _ => None,
        });
    Some(name.unwrap_or_else(|| crate::keys::plain_record_name(table, key)))
}

fn record_display_name(project: &Project, table: &str, key: &Key) -> String {
    display_name_for_key(project, table, key)
        .unwrap_or_else(|| crate::keys::plain_record_name(table, key))
}

fn map_display_name(key: &Key, map: &MapDocument, schema: &Schema) -> String {
    crate::map_model::map_display_name(key, map, schema)
}

fn search_map(
    project: &Project,
    schema: &Schema,
    key: &Key,
    map: &MapDocument,
    out: &mut Vec<SearchMatch>,
    matcher: &Matcher,
) {
    let map_name = map_display_name(key, map, schema);
    let name_field = header_field(schema, &Role::Name).or_else(|| schema.field("name"));
    if let Some(field) = name_field
        && let Some(Value::Str(name)) = map.header.get(&field.name)
    {
        push_text(
            out,
            matcher,
            SearchLocation::Map {
                key: key.clone(),
                x: None,
                y: None,
                field: field.name.clone(),
            },
            format!("{map_name} \u{2014} Map name"),
            name,
        );
    }

    if let Some(layer) = entity_layer_by_role(schema, "sign") {
        for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
            let Some((x, y)) = entity_coord(&layer.fields, record) else {
                continue;
            };
            let sign = sign_text(record);
            push_text(
                out,
                matcher,
                SearchLocation::Map {
                    key: key.clone(),
                    x: Some(x),
                    y: Some(y),
                    field: format!("{}[{index}].title", layer.key),
                },
                format!("{map_name} \u{2014} Sign title at ({x}, {y})"),
                &sign.title,
            );
            push_text(
                out,
                matcher,
                SearchLocation::Map {
                    key: key.clone(),
                    x: Some(x),
                    y: Some(y),
                    field: format!("{}[{index}].message", layer.key),
                },
                format!("{map_name} \u{2014} Sign at ({x}, {y})"),
                &sign.message,
            );
        }
    }

    if let Some(layer) = entity_layer_by_role(schema, "warp") {
        for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
            let Some((x, y)) = entity_coord(&layer.fields, record) else {
                continue;
            };
            for triple in entity_coord_triples(layer, record) {
                if triple.table.as_deref() != Some("maps") {
                    continue;
                }
                let Some(destination) = triple.map.as_key() else {
                    continue;
                };
                let Some(destination_map) = project.map_documents.get(destination) else {
                    continue;
                };
                let Some(destination_schema) = project.map_schema() else {
                    continue;
                };
                let destination_name =
                    map_display_name(destination, destination_map, destination_schema);
                push_text(
                    out,
                    matcher,
                    SearchLocation::Map {
                        key: key.clone(),
                        x: Some(x),
                        y: Some(y),
                        field: format!("{}[{index}].{}", layer.key, triple.path),
                    },
                    format!("{map_name} \u{2014} Warp at ({x}, {y}) to {destination_name}"),
                    &destination_name,
                );
            }
        }
    }

    for (role, label) in [("npc_spawn", "NPC spawn"), ("item_spawn", "Item spawn")] {
        let Some(layer) = entity_layer_by_role(schema, role) else {
            continue;
        };
        for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
            let Some((x, y)) = entity_coord(&layer.fields, record) else {
                continue;
            };
            let Some(reference) = entity_first_ref(layer, record) else {
                continue;
            };
            if let Some(name) =
                referenced_display_name_from_ref(project, &reference.table, reference.value)
            {
                push_text(
                    out,
                    matcher,
                    SearchLocation::Map {
                        key: key.clone(),
                        x: Some(x),
                        y: Some(y),
                        field: format!("{}[{index}].{}", layer.key, reference.path),
                    },
                    format!("{map_name} \u{2014} {label} at ({x}, {y})"),
                    &name,
                );
            }
        }
    }

    // Extra header fields and custom object layers are searchable too.
    if let Some(map_schema) = &schema.map {
        for field in &schema.fields {
            if Some(&field.name) == name_field.map(|field| &field.name) {
                continue;
            }
            if !matches!(field.ty, FieldType::String { .. }) {
                continue;
            }
            if let Some(Value::Str(text)) = map.header.get(&field.name) {
                push_text(
                    out,
                    matcher,
                    SearchLocation::Map {
                        key: key.clone(),
                        x: None,
                        y: None,
                        field: field.name.clone(),
                    },
                    format!("{map_name} \u{2014} {}", search_field_label(field)),
                    text,
                );
            }
        }
        for layer in &map_schema.entity_layers {
            if layer.role.is_some() {
                continue;
            }
            let label = layer.label.trim();
            let label = if label.is_empty() {
                layer.key.as_str()
            } else {
                label
            };
            for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
                let Some((x, y)) = entity_coord(&layer.fields, record) else {
                    continue;
                };
                for field in &layer.fields {
                    if field.roles.iter().any(|role| {
                        matches!(role, Role::CoordX(_) | Role::CoordY(_) | Role::CoordMap(_))
                    }) {
                        continue;
                    }
                    let Some(value) = record.get(&field.name) else {
                        continue;
                    };
                    let text = match value {
                        Value::Str(text) => Some(text.clone()),
                        Value::Int(number) => Some(number.to_string()),
                        Value::Bool(flag) => Some(if *flag { "Yes" } else { "No" }.to_owned()),
                        Value::Enum(variant) => Some(variant.clone()),
                        _ => None,
                    };
                    let Some(text) = text else {
                        continue;
                    };
                    push_text(
                        out,
                        matcher,
                        SearchLocation::Map {
                            key: key.clone(),
                            x: Some(x),
                            y: Some(y),
                            field: format!("{}[{index}].{}", layer.key, field.name),
                        },
                        format!(
                            "{map_name} \u{2014} {label} at ({x}, {y}) \u{2014} {}",
                            search_field_label(field)
                        ),
                        &text,
                    );
                }
            }
        }
    }
}

fn search_field_label(field: &Field) -> String {
    field
        .hints
        .label
        .clone()
        .unwrap_or_else(|| field.name.replace('_', " "))
}

fn push_text(
    out: &mut Vec<SearchMatch>,
    matcher: &Matcher,
    location: SearchLocation,
    caption: String,
    text: &str,
) {
    if text.is_empty() {
        return;
    }
    let ranges = matcher.ranges(text);
    if ranges.is_empty() {
        return;
    }
    out.push(SearchMatch {
        location,
        text: text.to_owned(),
        ranges,
        caption,
    });
}

trait RefValueKey {
    fn as_key(&self) -> Option<&Key>;
}

impl RefValueKey for RefValue {
    fn as_key(&self) -> Option<&Key> {
        match self {
            RefValue::Key(key) => Some(key),
            _ => None,
        }
    }
}

/// Finds every non-overlapping match of `query` in `text`.
pub fn find_ranges(
    text: &str,
    query: &str,
    match_case: bool,
    whole_word: bool,
) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let candidates = if match_case {
        match_indices_owned(text, query)
    } else if text.is_ascii() && query.is_ascii() {
        let folded_text = text.to_ascii_lowercase();
        let folded_query = query.to_ascii_lowercase();
        match_indices_owned(&folded_text, &folded_query)
    } else {
        folded_ranges(text, query)
    };
    if whole_word {
        candidates
            .into_iter()
            .filter(|range| is_whole_word(text, range.start, range.end))
            .collect()
    } else {
        candidates
    }
}

fn match_indices_owned(text: &str, query: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut from = 0;
    while from <= text.len() {
        let Some(relative) = text[from..].find(query) else {
            break;
        };
        let start = from + relative;
        let end = start + query.len();
        ranges.push(start..end);
        from = end;
    }
    ranges
}

fn folded_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    let mut folded = String::with_capacity(text.len());
    let mut boundaries: Vec<(usize, usize)> = Vec::new();
    for (original, ch) in text.char_indices() {
        boundaries.push((folded.len(), original));
        for lower in ch.to_lowercase() {
            folded.push(lower);
        }
    }
    boundaries.push((folded.len(), text.len()));
    let query_folded: String = query.chars().flat_map(char::to_lowercase).collect();
    if query_folded.is_empty() {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut from = 0;
    while from <= folded.len() {
        let Some(relative) = folded[from..].find(&query_folded) else {
            break;
        };
        let start_folded = from + relative;
        let end_folded = start_folded + query_folded.len();
        if let (Ok(start), Ok(end)) = (
            boundaries.binary_search_by_key(&start_folded, |(folded, _)| *folded),
            boundaries.binary_search_by_key(&end_folded, |(folded, _)| *folded),
        ) {
            let start_original = boundaries[start].1;
            let end_original = boundaries[end].1;
            if start_original < end_original {
                ranges.push(start_original..end_original);
            }
        }
        from = end_folded;
    }
    ranges
}

fn is_whole_word(text: &str, start: usize, end: usize) -> bool {
    fn word_char(ch: char) -> bool {
        ch.is_alphanumeric() || ch == '_'
    }
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !before.is_some_and(word_char) && !after.is_some_and(word_char)
}

#[derive(Debug)]
struct Matcher {
    query: String,
    query_folded: Option<String>,
    match_case: bool,
    whole_word: bool,
}

impl Matcher {
    fn new(query: &SearchQuery) -> Self {
        Self {
            query: query.text.clone(),
            query_folded: (!query.match_case).then(|| query.text.to_lowercase()),
            match_case: query.match_case,
            whole_word: query.whole_word,
        }
    }

    fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        if self.query.is_empty() {
            return Vec::new();
        }
        let candidates = if self.match_case {
            match_indices_owned(text, &self.query)
        } else {
            let Some(folded_query) = &self.query_folded else {
                return Vec::new();
            };
            if text.is_ascii() && folded_query.is_ascii() {
                let folded_text = text.to_ascii_lowercase();
                match_indices_owned(&folded_text, folded_query)
            } else {
                folded_ranges(text, &self.query)
            }
        };
        if self.whole_word {
            candidates
                .into_iter()
                .filter(|range| is_whole_word(text, range.start, range.end))
                .collect()
        } else {
            candidates
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_ranges_handles_case_word_boundaries_and_multiple_hits() {
        let text = "Wraith wraithblade (wraith) WRAITH";
        assert_eq!(
            find_ranges(text, "wraith", false, false),
            vec![0..6, 7..13, 20..26, 28..34]
        );
        assert_eq!(
            find_ranges(text, "wraith", true, false),
            vec![7..13, 20..26]
        );
        assert_eq!(
            find_ranges(text, "wraith", false, true),
            vec![0..6, 20..26, 28..34]
        );
    }

    #[test]
    fn find_ranges_handles_unicode_case_folding() {
        let text = "Über straße";
        let ranges = find_ranges(text, "ÜBER", false, false);
        assert_eq!(ranges, vec![0..5]);
        let ranges = find_ranges(text, "STRAßE", false, false);
        assert_eq!(ranges, vec![6..13]);
    }

    #[test]
    fn search_uses_canonical_client_files_and_ignores_passthrough() {
        let mut project = Project::from_preset("0.3.x", "Search").unwrap();
        project.insert_client_file(
            "help/demo.txt".to_owned(),
            b"<normal>Needle in help\n".to_vec(),
        );
        project.insert_passthrough(
            "client/config/setup.ini".to_owned(),
            b"Needle=passthrough\n".to_vec(),
        );
        let matches = search(
            &project,
            &SearchQuery::new("Needle", SearchScope::all(&project)),
        );
        assert!(
            matches.iter().any(|found| matches!(
                &found.location,
                SearchLocation::HelpPage { file, line } if file == "help/demo.txt" && *line == 1
            )),
            "canonical help page is searched"
        );
        assert!(
            matches.len() == 1,
            "passthrough files are not searched: {matches:?}"
        );
    }

    #[test]
    fn search_finds_quest_source_lines() {
        let mut project = Project::from_preset("0.3.x", "Quest Search").unwrap();
        project.insert_quest(
            Key::new("tutorial").unwrap(),
            crate::project::QuestSource {
                dialect: crate::project::QuestDialect::Original,
                text: "state Begin\n{\n\tdesc \"Hidden Needle description\"\n}\n".to_owned(),
            },
        );
        let matches = search(
            &project,
            &SearchQuery::new("Needle", SearchScope::all(&project)),
        );
        let quest_match = matches
            .iter()
            .find(|found| matches!(&found.location, SearchLocation::Quest { key, line } if key.as_str() == "tutorial" && *line == 3))
            .expect("quest source line is found");
        assert_eq!(quest_match.text, "\tdesc \"Hidden Needle description\"");
        assert_eq!(quest_match.group(), SearchGroup::Quest);
        assert!(!quest_match.ranges.is_empty());

        let mut scope = SearchScope::all(&project);
        scope.quests = false;
        assert!(
            search(&project, &SearchQuery::new("Needle", scope))
                .iter()
                .all(|found| !matches!(found.location, SearchLocation::Quest { .. }))
        );
    }
}

#[cfg(test)]
mod r12_map_search_tests {
    use super::*;
    use crate::index::RefIndex;
    use crate::map_model::entity_record;
    use crate::schema::{DefaultValue, EditorHints, Field, FieldType};
    use crate::schema_edit::{SchemaCommand, default_entity_layer, default_graphic_layer};

    #[test]
    fn r12_search_finds_custom_object_fields_and_extra_map_header_fields() {
        let mut project = Project::from_preset("0.3.x", "Map Search").unwrap();
        let mut refs = RefIndex::build(&project);
        let schema = project.schema("maps").unwrap().clone();
        let weather = Field {
            name: "weather".into(),
            ty: FieldType::String { max_length: 24 },
            reserved: false,
            roles: Vec::new(),
            reference: None,
            element_reference: None,
            hints: EditorHints {
                label: Some("Weather".into()),
                ..Default::default()
            },
            default: Some(DefaultValue::String("Foggy".into())),
            span: None,
        };
        let add_header = SchemaCommand::add_field_with_layout(
            &project,
            "maps",
            "",
            schema.fields.len(),
            weather,
            None,
            Some("emf".into()),
        )
        .unwrap();
        add_header.apply(&mut project, &mut refs).unwrap();
        let aura = default_graphic_layer("aura".into(), "Aura".into(), "gfx003".into());
        SchemaCommand::add_graphic_layer(&project, aura, Some("emf".into()))
            .unwrap()
            .apply(&mut project, &mut refs)
            .unwrap();
        let mut lights = default_entity_layer("lights".into(), "Lights".into());
        lights.fields.push(Field {
            name: "label".into(),
            ty: FieldType::String { max_length: 30 },
            reserved: false,
            roles: Vec::new(),
            reference: None,
            element_reference: None,
            hints: EditorHints {
                label: Some("Label".into()),
                ..Default::default()
            },
            default: Some(DefaultValue::String("Amber".into())),
            span: None,
        });
        SchemaCommand::add_entity_layer(&project, lights, Some("emf".into()))
            .unwrap()
            .apply(&mut project, &mut refs)
            .unwrap();
        let schema = project.schema("maps").unwrap().clone();
        let mut map = MapDocument::empty(&schema);
        map.header
            .insert("name".into(), Value::Str("Lantern Hill".into()));
        map.header
            .insert("weather".into(), Value::Str("Moonlit".into()));
        let record = entity_record(
            &schema,
            "lights",
            &[
                ("x", Value::Int(4)),
                ("y", Value::Int(5)),
                ("label", Value::Str("Torch of Dawn".into())),
            ],
        );
        map.entity_layers.get_mut("lights").unwrap().push(record);
        project.insert_map_document(Key::new("lantern_hill").unwrap(), map);

        let found = search(
            &project,
            &SearchQuery::new("Moonlit", SearchScope::all(&project)),
        );
        assert!(
            found.iter().any(|hit| matches!(&hit.location, SearchLocation::Map { field, .. } if field == "weather")),
            "extra header field searchable: {found:?}"
        );
        let found = search(
            &project,
            &SearchQuery::new("Torch of Dawn", SearchScope::all(&project)),
        );
        assert!(
            found.iter().any(|hit| matches!(&hit.location, SearchLocation::Map { x: Some(4), y: Some(5), field, .. } if field == "lights[0].label")),
            "custom object field searchable: {found:?}"
        );
    }
}
