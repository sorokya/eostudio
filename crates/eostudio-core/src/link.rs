//! Project-wide linking of unresolved reference numbers to record keys.
//!
//! Imports can arrive in any order (and in several separate imports), so a
//! reference field or typed quest argument may hold a numeric id while its
//! target record arrives later. [`link_project`] runs one schema-driven pass
//! over every record, attached record, map document and quest source and turns
//! each unresolved number into the key whose locked id is that number. It only
//! touches unresolved numbers: an existing [`RefValue::Key`] is never repointed.
//! Sources are rewritten through [`crate::quest::convert_numbers_to_refs_counted`]
//! so every other byte stays intact. The pass is idempotent and deterministic.

use std::collections::{BTreeMap, BTreeSet};

use crate::edit::{Command, FieldPath, RecordRef};
use crate::keys::{Key, plain_map_name, plain_record_name};
use crate::map_model::map_display_name;
use crate::project::{Project, QuestSource};
use crate::quest::{convert_numbers_to_refs_entries, language_dialect, quest_source_name};
use crate::record::{Record, RefValue, Value};
use crate::schema::{Field, FieldRef, FieldType, Role, Schema};

/// One kind of record that holds linkable numbers, for the open-project question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkableKind {
    pub table: String,
    pub label: String,
    pub count: usize,
}

/// A cheap background summary of what a linking pass would link right now: the
/// total count, the count by source kind and a sorted set of short hashes for
/// each distinct linkable item, for remembering a declined offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkableSummary {
    pub total: usize,
    pub kinds: Vec<LinkableKind>,
    /// One 8-hex-digit hash per distinct item (source table + field path
    /// without list positions + number, or quest key + reference kind + number).
    pub items: Vec<String>,
}

impl LinkableSummary {
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }
}

/// A numeric reference that still points at no record after linking.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DanglingRef {
    pub table: String,
    pub key: String,
    pub path: String,
    pub id: u32,
}

/// The singular and plural display labels of one record table, taken from
/// the project schema when it has a matching label and otherwise from the
/// table key made readable.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableLabel {
    pub singular: String,
    pub plural: String,
}

/// What a linking pass linked and what is still dangling afterwards.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkReport {
    /// Number of reference values linked, per source table.
    pub linked: BTreeMap<String, usize>,
    /// Distinct records whose reference values were linked, per source table.
    pub linked_records: BTreeMap<String, BTreeSet<String>>,
    /// Display labels for the linked tables, from their schemas.
    pub labels: BTreeMap<String, TableLabel>,
    /// Number of typed quest arguments converted to symbolic references.
    pub quest_entries: usize,
    /// References that still point at no record.
    pub dangling_refs: Vec<DanglingRef>,
    /// Plain-language messages naming each still-dangling reference.
    pub dangling_warnings: Vec<String>,
}

impl LinkReport {
    /// Whether the pass linked anything.
    pub fn is_empty(&self) -> bool {
        self.quest_entries == 0 && self.linked.values().all(|count| *count == 0)
    }

    /// Total number of reference values and quest arguments linked.
    pub fn total_linked(&self) -> usize {
        self.linked.values().sum::<usize>() + self.quest_entries
    }

    /// Number of records (or attached records) linked in `table`.
    pub fn linked_count(&self, table: &str) -> usize {
        self.linked_records
            .get(table)
            .map(BTreeSet::len)
            .unwrap_or_else(|| self.linked.get(table).copied().unwrap_or(0))
    }

    /// Records that a file importer linked directly while converting raw ids,
    /// before the project-wide pass runs. Keeps the import summary in step
    /// with what the linking pass would report for the same references.
    pub fn mark_linked_record(&mut self, project: &Project, table: &str, record_id: &str) {
        let inserted = self
            .linked_records
            .entry(table.to_owned())
            .or_default()
            .insert(record_id.to_owned());
        if inserted {
            *self.linked.entry(table.to_owned()).or_insert(0) += 1;
        }
        self.labels
            .entry(table.to_owned())
            .or_insert_with(|| table_labels(project, table));
    }

    /// Add the links performed by another pass (used by selective import,
    /// which runs one pass per data set and a final pass over all of them).
    /// Dangling results are not merged: only the latest pass's dangling list
    /// is meaningful.
    pub fn merge_linked(&mut self, other: &LinkReport) {
        for (table, count) in &other.linked {
            *self.linked.entry(table.clone()).or_insert(0) += count;
        }
        for (table, records) in &other.linked_records {
            self.linked_records
                .entry(table.clone())
                .or_default()
                .extend(records.iter().cloned());
        }
        for (table, label) in &other.labels {
            self.labels
                .entry(table.clone())
                .or_insert_with(|| label.clone());
        }
        self.quest_entries += other.quest_entries;
    }

    /// Plain summary for the import report and the Link Records command, for example `Linked 84 NPCs, 12 inns, 8 items and 126 quest entries`.
    pub fn summary(&self) -> String {
        if self.is_empty() {
            return "Everything is already linked".to_owned();
        }
        let mut entries: Vec<(usize, String, String)> = self
            .linked_records
            .iter()
            .filter_map(|(table, records)| {
                let count = records.len();
                if count == 0 {
                    return None;
                }
                let label = self
                    .labels
                    .get(table)
                    .cloned()
                    .unwrap_or_else(|| table_label_from_key(table));
                let noun = if count == 1 {
                    label.singular
                } else {
                    label.plural
                };
                Some((count, noun, table.clone()))
            })
            .collect();
        if entries.is_empty() {
            for (table, count) in &self.linked {
                if *count == 0 {
                    continue;
                }
                let label = self
                    .labels
                    .get(table)
                    .cloned()
                    .unwrap_or_else(|| table_label_from_key(table));
                let noun = if *count == 1 {
                    label.singular
                } else {
                    label.plural
                };
                entries.push((*count, noun, table.clone()));
            }
        }
        entries.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(&right.2))
        });
        let mut parts: Vec<String> = entries
            .into_iter()
            .map(|(count, noun, _)| format!("{count} {noun}"))
            .collect();
        if self.quest_entries > 0 {
            let noun = if self.quest_entries == 1 {
                "quest entry"
            } else {
                "quest entries"
            };
            parts.push(format!("{} {noun}", self.quest_entries));
        }
        let list = match parts.as_slice() {
            [] => String::new(),
            [one] => one.clone(),
            [first, second] => format!("{first} and {second}"),
            many => {
                let (last, rest) = many.split_last().expect("non-empty");
                format!("{} and {last}", rest.join(", "))
            }
        };
        format!("Linked {list}")
    }
}

fn humanize_words(text: &str) -> String {
    text.replace(['_', '-'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Sentence-case a label while keeping short abbreviations such as `NPC`, `HP`
/// and `UI` uppercase (`NPC Spawns` -> `NPC spawns`).
pub fn sentence_case_label(text: &str) -> String {
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        let letters: Vec<char> = word.chars().filter(|ch| ch.is_alphabetic()).collect();
        let uppercase = letters.iter().filter(|ch| ch.is_uppercase()).count();
        let lowercase = letters.len().saturating_sub(uppercase);
        let acronym = uppercase >= 2
            && lowercase <= 1
            && letters.iter().all(|ch| ch.is_uppercase() || *ch == 's');
        if acronym {
            words.push(word.to_owned());
        } else {
            words.push(word.to_lowercase());
        }
    }
    words.join(" ")
}

fn singularize_label(plural: &str) -> String {
    if let Some(base) = plural.strip_suffix("ies")
        && !base.is_empty()
    {
        return format!("{base}y");
    }
    for suffix in ["sses", "ches", "shes", "xes", "zes"] {
        if plural.ends_with(suffix) {
            return plural[..plural.len() - 2].to_owned();
        }
    }
    if plural.ends_with('s') && !plural.ends_with("ss") {
        return plural[..plural.len() - 1].to_owned();
    }
    plural.to_owned()
}

fn table_label_from_key(table: &str) -> TableLabel {
    let plural = humanize_words(table);
    let plural = if plural.is_empty() {
        "record".to_owned()
    } else {
        plural
    };
    let singular = singularize_label(&plural);
    TableLabel { singular, plural }
}

/// Display labels for a record table, taken from the schema's own description
/// label when it matches the table name, falling back to the key made readable.
pub fn table_labels(project: &Project, table: &str) -> TableLabel {
    let key_label = humanize_words(table);
    if let Some(schema) = project.schema(table) {
        if let Some(label) = schema.label.as_deref() {
            let plural = label.trim().to_owned();
            if !plural.is_empty() {
                let singular = schema
                    .singular
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| singularize_label(&plural));
                return TableLabel { singular, plural };
            }
        }
        if let Some(singular) = schema.singular.as_deref() {
            let singular = singular.trim();
            if !singular.is_empty() {
                let plural = table_label_from_key(table).plural;
                return TableLabel {
                    singular: singular.to_owned(),
                    plural,
                };
            }
        }
        if let Some(description) = schema.description.as_deref() {
            let candidate = description
                .split_once(':')
                .map(|(head, _)| head)
                .unwrap_or_else(|| description.split_whitespace().next().unwrap_or(""))
                .trim();
            if !candidate.is_empty() && candidate.to_lowercase() == key_label {
                let plural = sentence_case_label(candidate);
                let singular = singularize_label(&plural);
                return TableLabel { singular, plural };
            }
        }
    }
    table_label_from_key(table)
}

/// One individual change planned by the linking pass.
#[derive(Debug, Clone, PartialEq)]
enum PlannedChange {
    Record {
        table: String,
        key: Key,
        field: String,
        old: Value,
        new: Value,
    },
    Attached {
        owner_table: String,
        owner_key: Key,
        table: String,
        index: usize,
        field: String,
        old: Value,
        new: Value,
    },
    MapHeader {
        map: Key,
        field: String,
        old: Value,
        new: Value,
    },
    MapEntities {
        map: Key,
        layer: String,
        old: Vec<Record>,
        new: Vec<Record>,
    },
    Quest {
        key: Key,
        old: QuestSource,
        new: QuestSource,
        entries: usize,
    },
}

struct PendingDangling {
    reference: DanglingRef,
    source_name: String,
    source_noun: String,
    field_label: String,
    target_noun: String,
}

#[derive(Default)]
struct Plan {
    changes: Vec<PlannedChange>,
    linked: BTreeMap<String, usize>,
    linked_records: BTreeMap<String, BTreeSet<String>>,
    labels: BTreeMap<String, TableLabel>,
    linkable_items: BTreeSet<String>,
    quest_entries: usize,
    dangling: Vec<PendingDangling>,
    dangling_refs: Vec<DanglingRef>,
    dangling_warnings: Vec<String>,
}

struct Planner<'a> {
    project: &'a Project,
    plan: Plan,
}

impl<'a> Planner<'a> {
    fn new(project: &'a Project) -> Self {
        Self {
            project,
            plan: Plan::default(),
        }
    }

    fn target_exists(&self, table: &str, key: &Key) -> bool {
        match table {
            "maps" => self.project.map_documents.contains_key(key),
            "quests" => self.project.quests.contains_key(key),
            _ => {
                if self
                    .project
                    .tables
                    .get(table)
                    .is_some_and(|records| records.contains_key(key))
                {
                    return true;
                }
                self.project
                    .schemas
                    .get(table)
                    .and_then(|schema| schema.attach_to.as_ref())
                    .and_then(|attachment| self.project.attached.get(&attachment.table))
                    .and_then(|owners| owners.get(key))
                    .is_some_and(|records| !records.is_empty())
            }
        }
    }

    fn key_for_id(&self, table: &str, id: u32) -> Option<Key> {
        if id == 0 {
            return None;
        }
        let key = self
            .project
            .lock
            .table(table)
            .and_then(|lock| lock.key_of(id))?
            .clone();
        self.target_exists(table, &key).then_some(key)
    }

    fn record_linked(&mut self, table: &str, record_id: &str, path: &str, id: u32) {
        *self.plan.linked.entry(table.to_owned()).or_insert(0) += 1;
        self.plan
            .linked_records
            .entry(table.to_owned())
            .or_default()
            .insert(record_id.to_owned());
        self.plan
            .labels
            .entry(table.to_owned())
            .or_insert_with(|| table_labels(self.project, table));
        self.plan.linkable_items.insert(format!(
            "{table}|{}|{id}",
            path_without_list_positions(path)
        ));
    }

    fn record_dangling(
        &mut self,
        source_table: &str,
        source_key: &str,
        path: String,
        field_label: String,
        id: u32,
        target_table: &str,
    ) {
        let (source_name, source_noun) = source_description(self.project, source_table, source_key);
        self.plan.dangling.push(PendingDangling {
            reference: DanglingRef {
                table: source_table.to_owned(),
                key: source_key.to_owned(),
                path,
                id,
            },
            source_name,
            source_noun,
            field_label,
            target_noun: plain_table_noun(self.project, target_table),
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn transform_record(
        &mut self,
        schema: &Schema,
        fields: &[Field],
        record: &Record,
        source_table: &str,
        source_key: &str,
        prefix: &str,
        record_id: &str,
    ) -> Record {
        let mut out = record.clone();
        for field in fields {
            let Some(value) = record.get(&field.name) else {
                continue;
            };
            let path = join_path(prefix, &field.name);
            let new_value = self.transform_value(
                value,
                &field.ty,
                fields,
                schema,
                record,
                Some(field),
                source_table,
                source_key,
                &path,
                record_id,
            );
            if new_value != *value {
                out.insert(field.name.clone(), new_value);
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn transform_value(
        &mut self,
        value: &Value,
        ty: &FieldType,
        scope_fields: &[Field],
        schema: &Schema,
        scope_record: &Record,
        field: Option<&Field>,
        source_table: &str,
        source_key: &str,
        path: &str,
        record_id: &str,
    ) -> Value {
        if let Some(field) = field
            && matches!(ty, FieldType::Int { .. })
            && field.reference.is_some()
        {
            let presentation = field.presentation_for(scope_record);
            let reference = presentation.reference.as_ref().or(field.reference.as_ref());
            let Some(reference) = reference else {
                return value.clone();
            };
            let Some(target_table) =
                resolve_reference_table(reference, scope_fields, schema, scope_record)
            else {
                return value.clone();
            };
            let label = field_label(field, &presentation);
            match value {
                Value::Ref(RefValue::Dangling(id)) if *id > 0 => {
                    if let Some(key) = self.key_for_id(&target_table, *id) {
                        self.record_linked(source_table, record_id, path, *id);
                        Value::Ref(RefValue::Key(key))
                    } else {
                        // Quest NPC behaviour ids are free rule ids when no
                        // quest file has that number (D20), not broken links.
                        if !crate::quest::is_quest_behavior(&field.roles, Some(&target_table)) {
                            self.record_dangling(
                                source_table,
                                source_key,
                                path.to_owned(),
                                label,
                                *id,
                                &target_table,
                            );
                        }
                        value.clone()
                    }
                }
                Value::Int(number) if *number > 0 => {
                    if let Ok(id) = u32::try_from(*number)
                        && let Some(key) = self.key_for_id(&target_table, id)
                    {
                        self.record_linked(source_table, record_id, path, id);
                        return Value::Ref(RefValue::Key(key));
                    }
                    if let Ok(id) = u32::try_from(*number)
                        && !crate::quest::is_quest_behavior(&field.roles, Some(&target_table))
                    {
                        self.record_dangling(
                            source_table,
                            source_key,
                            path.to_owned(),
                            label,
                            id,
                            &target_table,
                        );
                    }
                    value.clone()
                }
                _ => value.clone(),
            }
        } else {
            match (ty, value) {
                (FieldType::Struct(subfields), Value::Struct(inner)) => {
                    Value::Struct(self.transform_record(
                        schema,
                        subfields,
                        inner,
                        source_table,
                        source_key,
                        path,
                        record_id,
                    ))
                }
                (FieldType::List { item, .. }, Value::List(values)) => {
                    let element_ref = field
                        .and_then(|field| field.element_reference.as_ref())
                        .and_then(|reference| match reference {
                            FieldRef::Table(table) => Some(table.clone()),
                            FieldRef::Polymorphic { .. } => None,
                        });
                    let element_label = field
                        .map(|field| field_label(field, &field.presentation_for(scope_record)));
                    let converted = values
                        .iter()
                        .enumerate()
                        .map(|(index, element)| {
                            let element_path = format!("{path}[{index}]");
                            match (item.as_ref(), element) {
                                (FieldType::Struct(subfields), Value::Struct(inner)) => {
                                    Value::Struct(self.transform_record(
                                        schema,
                                        subfields,
                                        inner,
                                        source_table,
                                        source_key,
                                        &element_path,
                                        record_id,
                                    ))
                                }
                                (FieldType::List { .. }, _) => self.transform_value(
                                    element,
                                    item,
                                    scope_fields,
                                    schema,
                                    scope_record,
                                    None,
                                    source_table,
                                    source_key,
                                    &element_path,
                                    record_id,
                                ),
                                (FieldType::Int { .. }, element) if element_ref.is_some() => {
                                    let table = element_ref.as_deref().expect("checked");
                                    match element {
                                        Value::Ref(RefValue::Dangling(id)) if *id > 0 => {
                                            if let Some(key) = self.key_for_id(table, *id) {
                                                self.record_linked(
                                                    source_table,
                                                    record_id,
                                                    &element_path,
                                                    *id,
                                                );
                                                Value::Ref(RefValue::Key(key))
                                            } else {
                                                self.record_dangling(
                                                    source_table,
                                                    source_key,
                                                    element_path.clone(),
                                                    element_label
                                                        .clone()
                                                        .unwrap_or_else(|| humanize(path)),
                                                    *id,
                                                    table,
                                                );
                                                element.clone()
                                            }
                                        }
                                        Value::Int(number) if *number > 0 => {
                                            if let Ok(id) = u32::try_from(*number)
                                                && let Some(key) = self.key_for_id(table, id)
                                            {
                                                self.record_linked(
                                                    source_table,
                                                    record_id,
                                                    &element_path,
                                                    id,
                                                );
                                                Value::Ref(RefValue::Key(key))
                                            } else {
                                                if let Ok(id) = u32::try_from(*number) {
                                                    self.record_dangling(
                                                        source_table,
                                                        source_key,
                                                        element_path.clone(),
                                                        element_label
                                                            .clone()
                                                            .unwrap_or_else(|| humanize(path)),
                                                        id,
                                                        table,
                                                    );
                                                }
                                                element.clone()
                                            }
                                        }
                                        _ => element.clone(),
                                    }
                                }
                                _ => element.clone(),
                            }
                        })
                        .collect();
                    Value::List(converted)
                }
                _ => value.clone(),
            }
        }
    }

    fn run(mut self) -> Plan {
        let project = self.project;

        // Normal tables, including standalone records of attached tables.
        let mut table_names: Vec<String> = project.tables.keys().cloned().collect();
        table_names.sort();
        for table in table_names {
            let Some(schema) = project.schema(&table) else {
                continue;
            };
            let Some(records) = project.tables.get(&table) else {
                continue;
            };
            let mut keys: Vec<&Key> = records.keys().collect();
            keys.sort();
            for key in keys {
                let Some(old) = records.get(key) else {
                    continue;
                };
                let new = self.transform_record(
                    schema,
                    &schema.fields,
                    old,
                    &table,
                    key.as_str(),
                    "",
                    key.as_str(),
                );
                if new == *old {
                    continue;
                }
                for field in &schema.fields {
                    let old_value = old.get(&field.name);
                    let new_value = new.get(&field.name);
                    if old_value != new_value
                        && let (Some(old_value), Some(new_value)) = (old_value, new_value)
                    {
                        self.plan.changes.push(PlannedChange::Record {
                            table: table.clone(),
                            key: key.clone(),
                            field: field.name.clone(),
                            old: old_value.clone(),
                            new: new_value.clone(),
                        });
                    }
                }
            }
        }

        // Attached records stored inside their owners.
        let mut attached_names: Vec<String> = project.attached.keys().cloned().collect();
        attached_names.sort();
        for table in attached_names {
            let Some(schema) = project.schema(&table) else {
                continue;
            };
            let owner_table = schema
                .attach_to
                .as_ref()
                .map(|attachment| attachment.table.clone());
            let Some(owners) = project.attached.get(&table) else {
                continue;
            };
            let mut owner_keys: Vec<&Key> = owners.keys().collect();
            owner_keys.sort();
            for owner_key in owner_keys {
                let Some(records) = owners.get(owner_key) else {
                    continue;
                };
                for (index, old) in records.iter().enumerate() {
                    let prefix = format!("{table}[{index}]");
                    let new = self.transform_record(
                        schema,
                        &schema.fields,
                        old,
                        &table,
                        owner_key.as_str(),
                        &prefix,
                        &format!("{}/{}", owner_key.as_str(), index),
                    );
                    if new == *old {
                        continue;
                    }
                    for field in &schema.fields {
                        let old_value = old.get(&field.name);
                        let new_value = new.get(&field.name);
                        if old_value != new_value
                            && let (Some(old_value), Some(new_value)) = (old_value, new_value)
                        {
                            self.plan.changes.push(PlannedChange::Attached {
                                owner_table: owner_table.clone().unwrap_or_else(|| table.clone()),
                                owner_key: owner_key.clone(),
                                table: table.clone(),
                                index,
                                field: field.name.clone(),
                                old: old_value.clone(),
                                new: new_value.clone(),
                            });
                        }
                    }
                }
            }
        }

        // Map documents: header fields and entity layer records.
        if let Some(schema) = project.map_schema() {
            let mut map_keys: Vec<&Key> = project.map_documents.keys().collect();
            map_keys.sort();
            for key in map_keys {
                let Some(map) = project.map_documents.get(key) else {
                    continue;
                };
                let new_header = self.transform_record(
                    schema,
                    &schema.fields,
                    &map.header,
                    "maps",
                    key.as_str(),
                    "map",
                    key.as_str(),
                );
                if new_header != map.header {
                    for field in &schema.fields {
                        let old_value = map.header.get(&field.name);
                        let new_value = new_header.get(&field.name);
                        if old_value != new_value
                            && let (Some(old_value), Some(new_value)) = (old_value, new_value)
                        {
                            self.plan.changes.push(PlannedChange::MapHeader {
                                map: key.clone(),
                                field: field.name.clone(),
                                old: old_value.clone(),
                                new: new_value.clone(),
                            });
                        }
                    }
                }
                if let Some(map_schema) = &schema.map {
                    for layer in &map_schema.entity_layers {
                        let Some(old_records) = map.entity_layers.get(&layer.key) else {
                            continue;
                        };
                        let mut new_records = Vec::with_capacity(old_records.len());
                        for (index, old) in old_records.iter().enumerate() {
                            let prefix = format!("{}[{index}]", layer.key);
                            new_records.push(self.transform_record(
                                schema,
                                &layer.fields,
                                old,
                                "maps",
                                key.as_str(),
                                &prefix,
                                key.as_str(),
                            ));
                        }
                        if new_records != *old_records {
                            self.plan.changes.push(PlannedChange::MapEntities {
                                map: key.clone(),
                                layer: layer.key.clone(),
                                old: old_records.clone(),
                                new: new_records,
                            });
                        }
                    }
                }
            }
        }

        // Quest sources: typed numeric arguments become symbolic references.
        let env = project.quest_env();
        let mut quest_keys: Vec<&Key> = project.quests.keys().collect();
        quest_keys.sort();
        for key in quest_keys {
            let Some(old) = project.quests.get(key) else {
                continue;
            };
            let dialect = language_dialect(old.dialect);
            let (text, numbers) =
                convert_numbers_to_refs_entries(&old.text, dialect, &project.quest_catalog, &env);
            let entries = numbers.len();
            if entries == 0 || text == old.text {
                continue;
            }
            for number in &numbers {
                self.plan.linkable_items.insert(format!(
                    "quests|{}|{}|{}",
                    key.as_str(),
                    number.kind,
                    number.id
                ));
            }
            let new = QuestSource {
                dialect: old.dialect,
                text,
            };
            self.plan.quest_entries += entries;
            self.plan.changes.push(PlannedChange::Quest {
                key: key.clone(),
                old: old.clone(),
                new,
                entries,
            });
        }

        // Deterministic dangling list and plain messages.
        let mut pending = std::mem::take(&mut self.plan.dangling);
        pending.sort_by(|left, right| left.reference.cmp(&right.reference));
        let mut dangling_refs = Vec::with_capacity(pending.len());
        let mut dangling_warnings = Vec::with_capacity(pending.len());
        for issue in pending {
            let article = article_for(&issue.target_noun);
            let message = format!(
                "dangling reference: {} ({}) {} refers to {} {} with number {} that doesn\u{2019}t exist",
                issue.source_name,
                issue.source_noun,
                issue.field_label,
                article,
                issue.target_noun,
                issue.reference.id
            );
            dangling_refs.push(issue.reference);
            dangling_warnings.push(message);
        }
        self.plan.dangling_refs = dangling_refs;
        self.plan.dangling_warnings = dangling_warnings;
        self.plan.linked.retain(|_, count| *count > 0);
        self.plan
    }
}

fn article_for(noun: &str) -> &'static str {
    let lower = noun.to_lowercase();
    if matches!(lower.chars().next(), Some('a' | 'e' | 'i' | 'o' | 'u')) || lower.starts_with("npc")
    {
        "an"
    } else {
        "a"
    }
}

fn join_path(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}.{name}")
    }
}

fn field_label(field: &Field, presentation: &crate::schema::FieldPresentation) -> String {
    presentation
        .label
        .clone()
        .or_else(|| field.hints.label.clone())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| humanize(&field.name))
}

fn humanize(name: &str) -> String {
    let words = name.replace(['_', '-'], " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

fn plain_table_noun(project: &Project, table: &str) -> String {
    table_labels(project, table).singular
}

fn source_description(project: &Project, table: &str, key_str: &str) -> (String, String) {
    let Ok(key) = Key::new(key_str) else {
        return (key_str.to_owned(), plain_table_noun(project, table));
    };
    if table == "maps" {
        let name = project
            .map_documents
            .get(&key)
            .and_then(|map| {
                let schema = project.map_schema()?;
                Some(map_display_name(&key, map, schema))
            })
            .unwrap_or_else(|| plain_map_name(&key));
        return (name, plain_table_noun(project, table));
    }
    if table == "quests" {
        let name = project
            .quest_meta
            .get(&key)
            .map(|meta| meta.title.trim())
            .filter(|title| !title.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                project
                    .quests
                    .get(&key)
                    .and_then(|source| quest_source_name(&source.text))
            })
            .unwrap_or_else(|| plain_record_name(table, &key));
        return (name, plain_table_noun(project, table));
    }
    let schema = project.schema(table);
    let owner_table = schema
        .and_then(|schema| schema.attach_to.as_ref())
        .map(|attachment| attachment.table.as_str());
    let lookup_table = owner_table.unwrap_or(table);
    let name = project
        .tables
        .get(lookup_table)
        .and_then(|records| records.get(&key))
        .and_then(|record| {
            let schema = project.schema(lookup_table)?;
            let field = schema.fields.iter().find(|field| field.role(&Role::Name))?;
            match record.get(&field.name) {
                Some(Value::Str(name)) if !name.trim().is_empty() => Some(name.clone()),
                _ => None,
            }
        })
        .unwrap_or_else(|| plain_record_name(table, &key));
    (name, plain_table_noun(project, table))
}

fn resolve_reference_table(
    reference: &FieldRef,
    fields: &[Field],
    schema: &Schema,
    record: &Record,
) -> Option<String> {
    match reference {
        FieldRef::Table(table) => Some(table.clone()),
        FieldRef::Polymorphic { by, map } => {
            let by_field = fields.iter().find(|field| field.name == *by)?;
            let FieldType::Enum { name } = &by_field.ty else {
                return None;
            };
            let variant = match record.get(by)? {
                Value::Enum(label) => label.clone(),
                Value::Int(number) => schema.enum_def(name)?.variant(*number)?.to_owned(),
                _ => return None,
            };
            map.get(&variant).cloned()
        }
    }
}

fn plan_project(project: &Project) -> Plan {
    Planner::new(project).run()
}

fn report_from(plan: &Plan) -> LinkReport {
    LinkReport {
        linked: plan.linked.clone(),
        linked_records: plan.linked_records.clone(),
        labels: plan.labels.clone(),
        quest_entries: plan.quest_entries,
        dangling_refs: plan.dangling_refs.clone(),
        dangling_warnings: plan.dangling_warnings.clone(),
    }
}

/// Number of reference numbers and quest arguments that a linking pass would
/// resolve right now, without building the undo command.
pub fn linkable_count(project: &Project) -> usize {
    let plan = plan_project(project);
    plan.linked.values().sum::<usize>() + plan.quest_entries
}

fn capitalize_label(label: &str) -> String {
    let mut chars = label.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

/// Removes list positions such as `[0]` from a field path.
fn path_without_list_positions(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut chars = path.chars();
    while let Some(ch) = chars.next() {
        if ch == '[' {
            for skipped in chars.by_ref() {
                if skipped == ']' {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn short_item_hash(item: &str) -> String {
    crate::project::hash_bytes(item.as_bytes())
        .chars()
        .take(8)
        .collect()
}

/// Summarises what a linking pass would link right now: total references, up
/// to one count per source kind and sorted short hashes of distinct items.
pub fn linkable_summary(project: &Project) -> LinkableSummary {
    let plan = plan_project(project);
    let total = plan.linked.values().sum::<usize>() + plan.quest_entries;
    let mut kinds: Vec<LinkableKind> = plan
        .linked
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(table, count)| {
            let label = table_labels(project, table).plural;
            LinkableKind {
                table: table.clone(),
                label: capitalize_label(&label),
                count: *count,
            }
        })
        .collect();
    if plan.quest_entries > 0 {
        kinds.push(LinkableKind {
            table: "quests".to_owned(),
            label: "Quests".to_owned(),
            count: plan.quest_entries,
        });
    }
    kinds.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.label.cmp(&right.label))
            .then_with(|| left.table.cmp(&right.table))
    });
    let mut items: Vec<String> = plan
        .linkable_items
        .into_iter()
        .map(|item| short_item_hash(&item))
        .collect();
    items.sort();
    items.dedup();
    LinkableSummary {
        total,
        kinds,
        items,
    }
}

/// Links unresolved numbers in the whole project to record keys and returns
/// what changed and what is still dangling.
pub fn link_project(project: &mut Project) -> LinkReport {
    let plan = plan_project(project);
    apply_plan(project, &plan);
    report_from(&plan)
}

/// Builds one undoable command that links every unresolved number in the
/// project, together with the report that applying it will produce.
pub fn link_command(project: &Project) -> (Option<Command>, LinkReport) {
    let plan = plan_project(project);
    let report = report_from(&plan);
    let mut changes = Vec::with_capacity(plan.changes.len());
    for change in plan.changes {
        match change {
            PlannedChange::Record {
                table,
                key,
                field,
                old,
                new,
            } => changes.push(Command::SetValue {
                target: RecordRef::new(table, key),
                path: FieldPath::new(field),
                old,
                new,
            }),
            PlannedChange::Attached {
                owner_table,
                owner_key,
                table,
                index,
                field,
                old,
                new,
            } => changes.push(Command::SetValue {
                target: RecordRef::new(owner_table, owner_key),
                path: FieldPath::new(format!("{table}[{index}].{field}")),
                old,
                new,
            }),
            PlannedChange::MapHeader {
                map,
                field,
                old,
                new,
            } => changes.push(Command::SetMapHeader {
                map,
                path: FieldPath::new(field),
                old,
                new,
            }),
            PlannedChange::MapEntities {
                map,
                layer,
                old,
                new,
            } => changes.push(Command::SetMapEntityTiles {
                key: map,
                layer,
                old,
                new,
            }),
            PlannedChange::Quest { key, old, new, .. } => {
                changes.push(Command::SetQuestSource { key, old, new })
            }
        }
    }
    let command = if changes.is_empty() {
        None
    } else {
        Some(Command::LinkNumbers { changes })
    };
    (command, report)
}

fn apply_plan(project: &mut Project, plan: &Plan) {
    for change in &plan.changes {
        match change {
            PlannedChange::Record {
                table,
                key,
                field,
                new,
                ..
            } => {
                if let Some(record) = project
                    .tables
                    .get_mut(table)
                    .and_then(|records| records.get_mut(key))
                {
                    record.insert(field.clone(), new.clone());
                }
                project.mark_record_dirty(table, key);
            }
            PlannedChange::Attached {
                owner_table,
                owner_key,
                table,
                index,
                field,
                new,
                ..
            } => {
                if let Some(record) = project
                    .attached
                    .get_mut(table)
                    .and_then(|owners| owners.get_mut(owner_key))
                    .and_then(|records| records.get_mut(*index))
                {
                    record.insert(field.clone(), new.clone());
                }
                project.mark_record_dirty(owner_table, owner_key);
            }
            PlannedChange::MapHeader {
                map, field, new, ..
            } => {
                if let Some(document) = project.map_documents.get_mut(map) {
                    document.header.insert(field.clone(), new.clone());
                }
                project.mark_map_dirty(map);
            }
            PlannedChange::MapEntities {
                map, layer, new, ..
            } => {
                if let Some(document) = project.map_documents.get_mut(map) {
                    document.entity_layers.insert(layer.clone(), new.clone());
                }
                project.mark_map_dirty(map);
            }
            PlannedChange::Quest { key, new, .. } => {
                project.insert_quest(key.clone(), new.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> Key {
        Key::new(name).unwrap()
    }

    #[test]
    fn links_records_attached_maps_and_quests_but_keeps_user_links() {
        let mut project = Project::from_preset("0.3.x", "Links").unwrap();
        // Locks without records do not resolve; records make them real.
        project
            .lock
            .insert_if_missing("shops", key("witch"), 14)
            .unwrap();
        project
            .lock
            .insert_if_missing("classes", key("priest"), 2)
            .unwrap();
        project
            .lock
            .insert_if_missing("maps", key("aeven"), 5)
            .unwrap();
        project
            .lock
            .insert_if_missing("quests", key("tutorial"), 7)
            .unwrap();
        project
            .lock
            .insert_if_missing("quests", key("other"), 9)
            .unwrap();
        project
            .lock
            .insert_if_missing("items", key("sword"), 42)
            .unwrap();
        project
            .lock
            .insert_if_missing("items", key("user_pick"), 43)
            .unwrap();

        let shops = project.schema("shops").unwrap().clone();
        let mut shop = crate::record::default_record(&shops);
        shop.insert("name".into(), Value::Str("Witch Shop".into()));
        project.insert_record("shops", key("witch"), shop);

        let classes = project.schema("classes").unwrap().clone();
        let mut class = crate::record::default_record(&classes);
        class.insert("name".into(), Value::Str("Priest".into()));
        project.insert_record("classes", key("priest"), class);

        let items = project.schema("items").unwrap().clone();
        let mut sword = crate::record::default_record(&items);
        sword.insert("name".into(), Value::Str("Sword".into()));
        sword.insert(
            "class_requirement".into(),
            Value::Ref(RefValue::Dangling(2)),
        );
        project.insert_record("items", key("sword"), sword);
        let mut user = crate::record::default_record(&items);
        user.insert("name".into(), Value::Str("User Pick".into()));
        user.insert(
            "class_requirement".into(),
            Value::Ref(RefValue::Key(key("user_pick"))),
        );
        project.insert_record("items", key("user_pick"), user);

        let npcs = project.schema("npcs").unwrap().clone();
        let mut npc = crate::record::default_record(&npcs);
        npc.insert("name".into(), Value::Str("Witch".into()));
        npc.insert("type".into(), Value::Enum("Shop".into()));
        npc.insert("behavior_id".into(), Value::Ref(RefValue::Dangling(14)));
        project.insert_record("npcs", key("witch"), npc);

        let drops = project.schema("drops").unwrap().clone();
        let mut drop = crate::record::default_record(&drops);
        drop.insert("npc_id".into(), Value::Ref(RefValue::Dangling(1)));
        drop.insert(
            "drops".into(),
            Value::List(vec![Value::Struct({
                let mut row = Record::new();
                row.insert("item_id".into(), Value::Ref(RefValue::Dangling(42)));
                row.insert("min_amount".into(), Value::Int(1));
                row.insert("max_amount".into(), Value::Int(1));
                row.insert("rate".into(), Value::Int(100));
                row
            })]),
        );
        project.set_attached("drops", &key("witch"), vec![drop]);

        let maps = project.map_schema().unwrap().clone();
        let mut map = crate::map_model::MapDocument::empty(&maps);
        crate::map_model::set_map_name(&mut map, &maps, "Aeven");
        crate::map_model::set_map_size(&mut map, &maps, 20, 20);
        let spawn = crate::map_model::entity_record(
            &maps,
            "spawns",
            &[
                ("npc", Value::Ref(RefValue::Dangling(1))),
                ("x", Value::Int(2)),
                ("y", Value::Int(3)),
            ],
        );
        map.entity_layers.get_mut("spawns").unwrap().push(spawn);
        project.insert_map_document(key("aeven"), map);

        // A map exists at lock id 1 so the spawn's dangling id resolves to it
        // only if it targets maps; it targets npcs, which has no id 1 yet.
        // Give the NPC a record id too so the spawn links.
        project
            .lock
            .insert_if_missing("npcs", key("witch"), 1)
            .unwrap();

        // Quests are not schema tables; insert the sources directly.
        project.insert_quest(
            key("tutorial"),
            QuestSource {
                dialect: crate::project::QuestDialect::EoPlus,
                text: "main\n{\n\tquestname \"Tutorial\"\n}\n\nstate begin\n{\n\taction End()\n}\n"
                    .to_owned(),
            },
        );
        project.insert_quest(
            key("other"),
            QuestSource {
                dialect: crate::project::QuestDialect::EoPlus,
                text: "main\n{\n\tquestname \"Other\"\n}\n\nstate begin\n{\n\taction StartQuest( 7 )\n\trule EnterMap( 5 ) goto begin\n\taction End()\n}\n".to_owned(),
            },
        );

        let report = link_project(&mut project);
        assert_eq!(
            project.tables["items"][&key("sword")]["class_requirement"],
            Value::Ref(RefValue::Key(key("priest")))
        );
        assert_eq!(
            project.tables["npcs"][&key("witch")]["behavior_id"],
            Value::Ref(RefValue::Key(key("witch")))
        );
        // A resolved user link is never repointed, even if its key has no lock
        // id or its number differs.
        assert_eq!(
            project.tables["items"][&key("user_pick")]["class_requirement"],
            Value::Ref(RefValue::Key(key("user_pick")))
        );
        let attached = &project.attached["drops"][&key("witch")][0];
        assert_eq!(attached["npc_id"], Value::Ref(RefValue::Key(key("witch"))));
        let Value::List(rows) = &attached["drops"] else {
            panic!("drops rows");
        };
        let Value::Struct(row) = &rows[0] else {
            panic!("drop row");
        };
        assert_eq!(row["item_id"], Value::Ref(RefValue::Key(key("sword"))));
        let spawn = &project.map_documents[&key("aeven")].entity_layers["spawns"][0];
        assert_eq!(spawn["npc"], Value::Ref(RefValue::Key(key("witch"))));
        let other = &project.quests[&key("other")].text;
        assert!(other.contains("StartQuest( @quest:tutorial )"), "{other}");
        assert!(other.contains("EnterMap( @map:aeven )"), "{other}");
        assert_eq!(report.quest_entries, 2);
        // Idempotent: a second pass changes nothing and adds no dangling.
        let second = link_project(&mut project);
        assert!(second.is_empty(), "{}", second.summary());
        assert_eq!(second.quest_entries, 0);
        assert!(second.dangling_refs.is_empty());
    }

    #[test]
    fn links_primitive_list_element_references_and_indexes_them() {
        let mut project = Project::from_preset("0.3.x", "Element Links").unwrap();
        let heal = key("heal");
        project
            .lock
            .insert_if_missing("spells", heal.clone(), 5)
            .unwrap();
        let spells = project.schema("spells").unwrap().clone();
        let mut spell = crate::record::default_record(&spells);
        spell.insert("name".into(), Value::Str("Heal".into()));
        project.insert_record("spells", heal.clone(), spell);

        let masters = project.schema("skill_masters").unwrap().clone();
        let mut master = crate::record::default_record(&masters);
        master.insert("name".into(), Value::Str("Trainer".into()));
        let mut row = Record::new();
        row.insert("skill_id".into(), Value::Ref(RefValue::Dangling(5)));
        row.insert(
            "skill_requirements".into(),
            Value::List(vec![
                Value::Int(5),
                Value::Ref(RefValue::Dangling(5)),
                Value::Ref(RefValue::None),
                Value::Int(0),
            ]),
        );
        master.insert("skills".into(), Value::List(vec![Value::Struct(row)]));
        project.insert_record("skill_masters", key("trainer"), master);

        let report = link_project(&mut project);
        let record = &project.tables["skill_masters"][&key("trainer")];
        let Value::List(rows) = &record["skills"] else {
            panic!("skills list");
        };
        let Value::Struct(row) = &rows[0] else {
            panic!("skill row");
        };
        assert_eq!(row["skill_id"], Value::Ref(RefValue::Key(heal.clone())));
        assert_eq!(
            row["skill_requirements"],
            Value::List(vec![
                Value::Ref(RefValue::Key(heal.clone())),
                Value::Ref(RefValue::Key(heal.clone())),
                Value::Ref(RefValue::None),
                Value::Int(0),
            ])
        );
        assert_eq!(report.linked_count("skill_masters"), 1);
        assert_eq!(
            report.summary(),
            "Linked 1 skill master",
            "one record linked several times counts once"
        );
        assert!(
            report.dangling_refs.is_empty(),
            "{:?}",
            report.dangling_refs
        );

        let refs = crate::index::RefIndex::build(&project);
        let sites: Vec<&str> = refs
            .refs_to("spells", &heal)
            .iter()
            .map(|site| site.path.as_str())
            .collect();
        assert!(sites.contains(&"skills[0].skill_id"), "{sites:?}");
        assert!(
            sites.contains(&"skills[0].skill_requirements[0]"),
            "{sites:?}"
        );
        assert!(
            sites.contains(&"skills[0].skill_requirements[1]"),
            "{sites:?}"
        );
    }

    #[test]
    fn summary_uses_schema_labels_record_counts_and_largest_first() {
        let project = Project::from_preset("0.3.x", "Summary").unwrap();
        let mut report = LinkReport::default();
        for table in ["npcs", "inns", "items"] {
            report
                .labels
                .insert(table.to_owned(), table_labels(&project, table));
        }
        report.linked_records.insert(
            "npcs".to_owned(),
            ["a", "b", "c"].into_iter().map(str::to_owned).collect(),
        );
        report.linked.insert("npcs".to_owned(), 9);
        report.linked_records.insert(
            "inns".to_owned(),
            ["inn_a", "inn_b"].into_iter().map(str::to_owned).collect(),
        );
        report.linked_records.insert(
            "items".to_owned(),
            ["sword".to_owned()].into_iter().collect(),
        );
        report.quest_entries = 7;
        assert_eq!(
            report.summary(),
            "Linked 3 NPCs, 2 inns, 1 item and 7 quest entries"
        );
    }

    #[test]
    fn dangling_numbers_stay_put_and_are_reported_plainly() {
        let mut project = Project::from_preset("0.3.x", "Dangling").unwrap();
        project
            .lock
            .insert_if_missing("shops", key("witch"), 14)
            .unwrap();
        let shops = project.schema("shops").unwrap().clone();
        let mut shop = crate::record::default_record(&shops);
        shop.insert("name".into(), Value::Str("Witch Shop".into()));
        project.insert_record("shops", key("witch"), shop);
        let npcs = project.schema("npcs").unwrap().clone();
        let mut npc = crate::record::default_record(&npcs);
        npc.insert("name".into(), Value::Str("Aeven Guard".into()));
        npc.insert("type".into(), Value::Enum("Shop".into()));
        npc.insert("behavior_id".into(), Value::Ref(RefValue::Dangling(99)));
        project.insert_record("npcs", key("guard"), npc);

        let report = link_project(&mut project);
        assert!(report.is_empty());
        assert_eq!(
            project.tables["npcs"][&key("guard")]["behavior_id"],
            Value::Ref(RefValue::Dangling(99)),
            "an id with no record stays as written"
        );
        assert_eq!(report.dangling_refs.len(), 1);
        assert_eq!(report.dangling_refs[0].id, 99);
        let warning = &report.dangling_warnings[0];
        assert!(warning.starts_with("dangling reference:"), "{warning}");
        assert!(warning.contains("Aeven Guard"), "{warning}");
        assert!(warning.contains("shop"), "{warning}");
        assert!(warning.contains("99"), "{warning}");
        assert!(!warning.contains("behavior_id"), "{warning}");
    }

    #[test]
    fn link_command_applies_and_reverts_as_one_step() {
        let mut project = Project::from_preset("0.3.x", "Command").unwrap();
        project
            .lock
            .insert_if_missing("classes", key("priest"), 2)
            .unwrap();
        let classes = project.schema("classes").unwrap().clone();
        let mut class = crate::record::default_record(&classes);
        class.insert("name".into(), Value::Str("Priest".into()));
        project.insert_record("classes", key("priest"), class);
        let items = project.schema("items").unwrap().clone();
        let mut item = crate::record::default_record(&items);
        item.insert("name".into(), Value::Str("Sword".into()));
        item.insert(
            "class_requirement".into(),
            Value::Ref(RefValue::Dangling(2)),
        );
        project.insert_record("items", key("sword"), item);

        let (command, report) = link_command(&project);
        let command = command.expect("linking command");
        assert!(report.total_linked() >= 1);
        let mut refs = crate::index::RefIndex::build(&project);
        command.validate(&project).unwrap();
        command.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.tables["items"][&key("sword")]["class_requirement"],
            Value::Ref(RefValue::Key(key("priest")))
        );
        let (none, already) = link_command(&project);
        assert!(none.is_none());
        assert!(already.is_empty());
        command.revert(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.tables["items"][&key("sword")]["class_requirement"],
            Value::Ref(RefValue::Dangling(2))
        );
    }
}
