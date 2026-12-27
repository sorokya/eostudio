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

use std::collections::BTreeMap;

use crate::edit::{Command, FieldPath, RecordRef};
use crate::keys::{Key, plain_map_name, plain_record_name, table_singular};
use crate::map_model::map_display_name;
use crate::project::{Project, QuestSource};
use crate::quest::{convert_numbers_to_refs_counted, language_dialect, quest_source_name};
use crate::record::{Record, RefValue, Value};
use crate::schema::{Field, FieldRef, FieldType, Role, Schema};

/// A numeric reference that still points at no record after linking.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DanglingRef {
    pub table: String,
    pub key: String,
    pub path: String,
    pub id: u32,
}

/// What a linking pass linked and what is still dangling afterwards.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkReport {
    /// Number of reference values linked, per source table.
    pub linked: BTreeMap<String, usize>,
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

    /// Number of reference values linked in `table`.
    pub fn linked_count(&self, table: &str) -> usize {
        self.linked.get(table).copied().unwrap_or(0)
    }

    /// Add the links performed by another pass (used by selective import,
    /// which runs one pass per data set and a final pass over all of them).
    /// Dangling results are not merged: only the latest pass's dangling list
    /// is meaningful.
    pub fn merge_linked(&mut self, other: &LinkReport) {
        for (table, count) in &other.linked {
            *self.linked.entry(table.clone()).or_insert(0) += count;
        }
        self.quest_entries += other.quest_entries;
    }

    /// Plain summary for the import report and the Link Numbers to Records
    /// command, for example `Linked 109 NPCs, 126 quest entries`.
    pub fn summary(&self) -> String {
        if self.is_empty() {
            return "Everything is already linked".to_owned();
        }
        let mut parts: Vec<String> = self
            .linked
            .iter()
            .filter(|(_, count)| **count > 0)
            .map(|(table, count)| format!("{count} {}", table_display_name(table)))
            .collect();
        if self.quest_entries > 0 {
            let noun = if self.quest_entries == 1 {
                "quest entry"
            } else {
                "quest entries"
            };
            parts.push(format!("{} {noun}", self.quest_entries));
        }
        format!("Linked {}", parts.join(", "))
    }
}

fn table_display_name(table: &str) -> String {
    let title = |text: &str| -> String {
        text.split(['_', '-'])
            .filter(|word| !word.is_empty())
            .map(|word| {
                if word.eq_ignore_ascii_case("npc") {
                    "NPC".to_owned()
                } else {
                    let mut chars = word.chars();
                    match chars.next() {
                        Some(first) => {
                            let mut out = first.to_uppercase().collect::<String>();
                            out.push_str(&chars.as_str().to_lowercase());
                            out
                        }
                        None => String::new(),
                    }
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    match table {
        "npcs" => "NPCs".to_owned(),
        "skill_masters" => "Skill Masters".to_owned(),
        other => title(other),
    }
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

    fn record_linked(&mut self, table: &str) {
        *self.plan.linked.entry(table.to_owned()).or_insert(0) += 1;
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
            target_noun: plain_table_noun(target_table),
        });
    }

    fn transform_record(
        &mut self,
        schema: &Schema,
        fields: &[Field],
        record: &Record,
        source_table: &str,
        source_key: &str,
        prefix: &str,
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
                        self.record_linked(source_table);
                        Value::Ref(RefValue::Key(key))
                    } else {
                        // Quest NPC behaviour ids are free rule ids when no
                        // quest file has that number (D20), not broken links.
                        if !(field.role(&Role::BehaviorId) && target_table == "quests") {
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
                        self.record_linked(source_table);
                        return Value::Ref(RefValue::Key(key));
                    }
                    if let Ok(id) = u32::try_from(*number)
                        && !(field.role(&Role::BehaviorId) && target_table == "quests")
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
                (FieldType::Struct(subfields), Value::Struct(inner)) => Value::Struct(
                    self.transform_record(schema, subfields, inner, source_table, source_key, path),
                ),
                (FieldType::List { item, .. }, Value::List(values)) => {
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
                                ),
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
                let new =
                    self.transform_record(schema, &schema.fields, old, &table, key.as_str(), "");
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
            let (text, entries) =
                convert_numbers_to_refs_counted(&old.text, dialect, &project.quest_catalog, &env);
            if entries == 0 || text == old.text {
                continue;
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

fn plain_table_noun(table: &str) -> String {
    match table {
        "npcs" => "NPC".to_owned(),
        "skill_masters" => "skill master".to_owned(),
        other => table_singular(other).replace('_', " "),
    }
}

fn source_description(project: &Project, table: &str, key_str: &str) -> (String, String) {
    let Ok(key) = Key::new(key_str) else {
        return (key_str.to_owned(), plain_table_noun(table));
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
        return (name, plain_table_noun(table));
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
        return (name, plain_table_noun(table));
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
    (name, plain_table_noun(table))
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
        quest_entries: plan.quest_entries,
        dangling_refs: plan.dangling_refs.clone(),
        dangling_warnings: plan.dangling_warnings.clone(),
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
