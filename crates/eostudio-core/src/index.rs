//! Reverse reference index (DESIGN.md §3.2, D17).
//!
//! The index maps every referenced target `(table, key)` to the sites that
//! point at it. A site is a normal record field, an attached record field, a
//! map site (spawn, warp or chest), or — later — a quest source. It also keeps
//! the forward edges of each record so editors can answer "what does this
//! record reference?" without rebuilding the index.
//!
//! The index is maintained incrementally with [`RefIndex::update_record`],
//! [`RefIndex::update_attached`] and [`RefIndex::update_map`]. Incremental
//! updates produce the same index as a full [`RefIndex::build`].

use std::fmt;

use indexmap::IndexMap;
use serde::Serialize;

use crate::keys::Key;
use crate::map_model::{MapDocument, entity_layer_records, entity_refs};
use crate::project::{Project, QuestSource};
use crate::quest::{
    entry_calls_with_role, language_dialect, quest_reference_sites_parsed, quest_site_path,
    table_for_ref_kind,
};
use crate::record::{Record, RefValue, Value};
use crate::schema::{Field, FieldRef, FieldType, Schema};

/// A field path within a record, for example `trades[0].item_id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct FieldPath(String);

impl FieldPath {
    /// Creates a path from its textual form.
    pub fn new(path: impl Into<String>) -> Self {
        Self(path.into())
    }

    /// The path as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Appends a field name.
    pub fn field(&self, name: &str) -> Self {
        if self.0.is_empty() {
            Self(name.to_owned())
        } else {
            Self(format!("{}.{name}", self.0))
        }
    }

    /// Appends a list index.
    pub fn index(&self, index: usize) -> Self {
        Self(format!("{}[{index}]", self.0))
    }
}

impl fmt::Display for FieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for FieldPath {
    fn from(path: &str) -> Self {
        Self::new(path)
    }
}

impl From<String> for FieldPath {
    fn from(path: String) -> Self {
        Self(path)
    }
}

/// A map entity that can hold a reference: its entity layer key and record
/// index inside that layer.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MapSite {
    pub layer: String,
    pub index: usize,
}

/// Where a reference originates.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// A normal record field.
    Record { table: String, key: Key },
    /// A record attached to an owning record (for example drops on an NPC).
    Attached {
        owner_table: String,
        owner_key: Key,
        table: String,
        index: usize,
    },
    /// A map entity.
    Map { key: Key, site: MapSite },
    /// A quest source (quest symbolic references arrive with M8).
    Quest { key: Key },
}

/// A target table and key.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RefTarget {
    pub table: String,
    pub key: Key,
}

/// One reference pointing from a source to a target.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RefSite {
    pub source: Source,
    pub path: FieldPath,
}

/// One outgoing reference from a record.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RefEdge {
    pub table: String,
    pub key: Key,
    pub path: FieldPath,
}

/// The project-wide reference index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefIndex {
    targets: std::collections::BTreeMap<RefTarget, Vec<RefSite>>,
    outgoing: std::collections::BTreeMap<Source, Vec<RefEdge>>,
    schemas: IndexMap<String, Schema>,
}

impl Default for RefIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl RefIndex {
    /// Creates an empty index with no schemas.
    pub fn new() -> Self {
        Self {
            targets: std::collections::BTreeMap::new(),
            outgoing: std::collections::BTreeMap::new(),
            schemas: IndexMap::new(),
        }
    }

    /// Builds the complete index by walking every record, attached record and
    /// map in `project`.
    pub fn build(project: &Project) -> Self {
        let mut index = Self {
            targets: std::collections::BTreeMap::new(),
            outgoing: std::collections::BTreeMap::new(),
            schemas: project.schemas.clone(),
        };

        for (table, records) in &project.tables {
            let Some(schema) = project.schemas.get(table) else {
                continue;
            };
            for (key, record) in records {
                let source = Source::Record {
                    table: table.clone(),
                    key: key.clone(),
                };
                let edges = collect_record_edges(record, schema);
                index.insert_source(source, edges);
            }
        }

        for (table, by_owner) in &project.attached {
            let Some(schema) = project.schemas.get(table) else {
                continue;
            };
            let Some(attachment) = &schema.attach_to else {
                continue;
            };
            for (owner_key, records) in by_owner {
                for (record_index, record) in records.iter().enumerate() {
                    let source = Source::Attached {
                        owner_table: attachment.table.clone(),
                        owner_key: owner_key.clone(),
                        table: table.clone(),
                        index: record_index,
                    };
                    let edges = collect_record_edges(record, schema);
                    index.insert_source(source, edges);
                }
            }
        }

        if let Some(schema) = project.schemas.get("maps") {
            for (key, map) in &project.map_documents {
                for (site, edge) in collect_map_edges(schema, map) {
                    let source = Source::Map {
                        key: key.clone(),
                        site,
                    };
                    index.insert_source(source, vec![edge]);
                }
            }
        }

        for (key, source) in &project.quests {
            let edges = collect_quest_edges(project, source);
            index.insert_source(Source::Quest { key: key.clone() }, edges);
        }

        index
    }

    /// Replaces the cached schema for a metadata-only edit (a table
    /// description) that cannot change any reference edge.
    pub fn replace_schema(&mut self, table: &str, schema: Schema) {
        if let Some(slot) = self.schemas.get_mut(table) {
            *slot = schema;
        } else {
            self.schemas.insert(table.to_owned(), schema);
        }
    }

    /// The references pointing at `(table, key)`, sorted deterministically.
    pub fn refs_to(&self, table: &str, key: &Key) -> &[RefSite] {
        let target = RefTarget {
            table: table.to_owned(),
            key: key.clone(),
        };
        self.targets.get(&target).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The number of references pointing at `(table, key)`.
    pub fn count_refs_to(&self, table: &str, key: &Key) -> usize {
        self.refs_to(table, key).len()
    }

    /// The outgoing references of a normal record.
    pub fn refs_from_record(&self, table: &str, key: &Key) -> &[RefEdge] {
        let source = Source::Record {
            table: table.to_owned(),
            key: key.clone(),
        };
        self.outgoing.get(&source).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The outgoing references of one source.
    pub fn refs_from_source(&self, source: &Source) -> &[RefEdge] {
        self.outgoing.get(source).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Applies an incremental record edit. `old` is accepted so callers can
    /// pass the previous value symmetrically; the index removes every edge of
    /// the source identity `(table, key)` before adding the new record's edges.
    pub fn update_record(
        &mut self,
        table: &str,
        key: &Key,
        old: Option<&Record>,
        new: Option<&Record>,
    ) {
        let _ = old;
        let source = Source::Record {
            table: table.to_owned(),
            key: key.clone(),
        };
        self.remove_source(&source);
        let edges = match new {
            Some(record) => self
                .schemas
                .get(table)
                .map(|schema| collect_record_edges(record, schema))
                .unwrap_or_default(),
            None => Vec::new(),
        };
        self.insert_source(source, edges);
    }

    /// Replaces the attached records of one owner in `table`.
    pub fn update_attached(
        &mut self,
        table: &str,
        owner_key: &Key,
        old: &[Record],
        new: &[Record],
    ) {
        let _ = old;
        let owner_table = self
            .schemas
            .get(table)
            .and_then(|schema| schema.attach_to.as_ref())
            .map(|attachment| attachment.table.clone());
        let Some(owner_table) = owner_table else {
            return;
        };
        let stale: Vec<Source> = self
            .outgoing
            .keys()
            .filter(|source| {
                matches!(
                    source,
                    Source::Attached {
                        owner_table: source_owner_table,
                        owner_key: source_owner_key,
                        table: source_table,
                        ..
                    } if source_owner_table == &owner_table
                        && source_owner_key == owner_key
                        && source_table == table
                )
            })
            .cloned()
            .collect();
        for source in stale {
            self.remove_source(&source);
        }
        let Some(schema) = self.schemas.get(table) else {
            return;
        };
        let new_edges: Vec<(Source, Vec<RefEdge>)> = new
            .iter()
            .enumerate()
            .map(|(index, record)| {
                let source = Source::Attached {
                    owner_table: owner_table.clone(),
                    owner_key: owner_key.clone(),
                    table: table.to_owned(),
                    index,
                };
                (source, collect_record_edges(record, schema))
            })
            .collect();
        for (source, edges) in new_edges {
            self.insert_source(source, edges);
        }
    }

    /// Applies an incremental quest source edit (create, edit, rename or delete).
    pub fn update_quest(&mut self, key: &Key, source: Option<&QuestSource>, project: &Project) {
        let old_source = Source::Quest { key: key.clone() };
        self.remove_source(&old_source);
        let Some(source) = source else {
            return;
        };
        let edges = collect_quest_edges(project, source);
        self.insert_source(old_source, edges);
    }

    /// Applies an incremental map edit.
    pub fn update_map(&mut self, key: &Key, old: Option<&MapDocument>, new: Option<&MapDocument>) {
        let _ = old;
        let stale: Vec<Source> = self
            .outgoing
            .keys()
            .filter(
                |source| matches!(source, Source::Map { key: source_key, .. } if source_key == key),
            )
            .cloned()
            .collect();
        for source in stale {
            self.remove_source(&source);
        }
        let Some(map) = new else {
            return;
        };
        let Some(schema) = self.schemas.get("maps") else {
            return;
        };
        for (site, edge) in collect_map_edges(schema, map) {
            let source = Source::Map {
                key: key.clone(),
                site,
            };
            self.insert_source(source, vec![edge]);
        }
    }

    fn insert_source(&mut self, source: Source, mut edges: Vec<RefEdge>) {
        edges.sort();
        edges.dedup();
        if edges.is_empty() {
            self.outgoing.remove(&source);
            return;
        }
        for edge in &edges {
            // An attached record's owner field points back at the record it
            // belongs to; that is part of the record, not a reference to it.
            if let Source::Attached {
                owner_table,
                owner_key,
                ..
            } = &source
                && *owner_table == edge.table
                && *owner_key == edge.key
            {
                continue;
            }
            let target = RefTarget {
                table: edge.table.clone(),
                key: edge.key.clone(),
            };
            let sites = self.targets.entry(target).or_default();
            sites.push(RefSite {
                source: source.clone(),
                path: edge.path.clone(),
            });
            sites.sort();
            sites.dedup();
        }
        self.outgoing.insert(source, edges);
    }

    fn remove_source(&mut self, source: &Source) {
        let Some(edges) = self.outgoing.remove(source) else {
            return;
        };
        for edge in edges {
            let target = RefTarget {
                table: edge.table,
                key: edge.key,
            };
            let remove_target = match self.targets.get_mut(&target) {
                Some(sites) => {
                    sites.retain(|site| !(site.source == *source && site.path == edge.path));
                    sites.is_empty()
                }
                None => false,
            };
            if remove_target {
                self.targets.remove(&target);
            }
        }
    }
}

fn collect_record_edges(record: &Record, schema: &Schema) -> Vec<RefEdge> {
    let mut out = Vec::new();
    collect_record_edges_in(
        record,
        &schema.fields,
        schema,
        &FieldPath::default(),
        &mut out,
    );
    // Coordinate triples may name the map field through roles alone (or a
    // case reference); make sure such a map reference is indexed too.
    for triple in schema.coord_triples(record) {
        if let Some(Value::Ref(RefValue::Key(key))) = record.get(&triple.map.name) {
            let path = FieldPath::new(triple.map.name.clone());
            if !out
                .iter()
                .any(|edge| edge.table == "maps" && edge.key == *key && edge.path == path)
            {
                out.push(RefEdge {
                    table: "maps".to_owned(),
                    key: key.clone(),
                    path,
                });
            }
        }
    }
    out
}

fn resolve_ref_table<'a>(
    reference: &'a FieldRef,
    fields: &[Field],
    schema: &'a Schema,
    record: &Record,
) -> Option<&'a str> {
    match reference {
        FieldRef::Table(table) => Some(table.as_str()),
        FieldRef::Polymorphic { by, map } => {
            let by_field = fields.iter().find(|field| field.name == *by)?;
            let FieldType::Enum { name } = &by_field.ty else {
                return None;
            };
            let variant = match record.get(by)? {
                Value::Enum(variant) => variant.clone(),
                Value::Int(number) => schema.enum_def(name)?.variant(*number)?.to_owned(),
                _ => return None,
            };
            map.get(&variant).map(String::as_str)
        }
    }
}

fn collect_record_edges_in(
    record: &Record,
    fields: &[Field],
    schema: &Schema,
    prefix: &FieldPath,
    out: &mut Vec<RefEdge>,
) {
    for field in fields {
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let path = prefix.field(&field.name);
        let presentation = field.presentation_for(record);
        if presentation.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
            if let Value::Ref(RefValue::Key(key)) = value
                && let Some(reference) = presentation.reference.as_ref()
                && let Some(table) = resolve_ref_table(reference, fields, schema, record)
            {
                out.push(RefEdge {
                    table: table.to_owned(),
                    key: key.clone(),
                    path,
                });
            }
            continue;
        }
        collect_type_edges(
            value,
            &field.ty,
            field.element_reference.as_ref(),
            schema,
            &path,
            out,
        );
    }
}

fn collect_type_edges(
    value: &Value,
    ty: &FieldType,
    element_reference: Option<&FieldRef>,
    schema: &Schema,
    path: &FieldPath,
    out: &mut Vec<RefEdge>,
) {
    match ty {
        FieldType::Struct(subfields) => {
            if let Value::Struct(record) = value {
                collect_record_edges_in(record, subfields, schema, path, out);
            }
        }
        FieldType::List { item, .. } => {
            if let Value::List(values) = value {
                for (index, element) in values.iter().enumerate() {
                    let element_path = path.index(index);
                    if let Some(FieldRef::Table(table)) = element_reference
                        && matches!(item.as_ref(), FieldType::Int { .. })
                    {
                        if let Value::Ref(RefValue::Key(key)) = element {
                            out.push(RefEdge {
                                table: table.clone(),
                                key: key.clone(),
                                path: element_path,
                            });
                        }
                    } else {
                        collect_type_edges(element, item, None, schema, &element_path, out);
                    }
                }
            }
        }
        _ => {}
    }
}

fn collect_quest_edges(project: &Project, source: &QuestSource) -> Vec<RefEdge> {
    let dialect = language_dialect(source.dialect);
    let mut edges = Vec::new();
    // Parse once: both symbolic references and numeric quest/typed arguments
    // read the same AST and catalogue.
    let parsed = eostudio_quest::parse(&source.text, dialect);
    for state in &parsed.ast.states {
        for entry in &state.entries {
            for (call, role) in entry_calls_with_role(entry) {
                let eostudio_quest::catalog::CallClassification::Valid(definition) = project
                    .quest_catalog
                    .classify_call(&call.name, role, dialect)
                else {
                    continue;
                };
                for (index, arg) in call.args.iter().enumerate() {
                    let Some(param) = definition.param(index) else {
                        break;
                    };
                    let Some(kind) = param.ty.ref_kind() else {
                        continue;
                    };
                    let table = table_for_ref_kind(kind);
                    let key = match &arg.value {
                        eostudio_quest::ArgValue::Ref(reference) => {
                            if reference.kind != kind {
                                continue;
                            }
                            match Key::new(reference.key.clone()) {
                                Ok(key) => key,
                                Err(_) => continue,
                            }
                        }
                        eostudio_quest::ArgValue::Int(id) => {
                            let Ok(id) = u32::try_from(*id) else {
                                continue;
                            };
                            let Some(key) = project
                                .lock
                                .table(table)
                                .and_then(|lock| lock.key_of(id))
                                .cloned()
                            else {
                                continue;
                            };
                            key
                        }
                        _ => continue,
                    };
                    let path = if kind == eostudio_quest::RefKind::Quest {
                        FieldPath::new(quest_site_path(&state.name, Some(call.display_name())))
                    } else {
                        FieldPath::new(state.name.clone())
                    };
                    edges.push(RefEdge {
                        table: table.to_owned(),
                        key,
                        path,
                    });
                }
            }
        }
    }
    // Keep references to the quest's other symbolic arguments in the same
    // stable order as quest_reference_sites (used by validation and UI).
    for site in quest_reference_sites_parsed(&parsed) {
        if site.reference.kind == eostudio_quest::RefKind::Quest {
            continue;
        }
        let Ok(key) = Key::new(site.reference.key.clone()) else {
            continue;
        };
        edges.push(RefEdge {
            table: table_for_ref_kind(site.reference.kind).to_owned(),
            key,
            path: FieldPath::new(site.state),
        });
    }
    edges
}

fn collect_map_edges(schema: &Schema, map: &MapDocument) -> Vec<(MapSite, RefEdge)> {
    let mut out = Vec::new();
    let Some(map_schema) = &schema.map else {
        return out;
    };
    for layer in &map_schema.entity_layers {
        for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
            for reference in entity_refs(layer, record) {
                if let RefValue::Key(key) = reference.value {
                    out.push((
                        MapSite {
                            layer: layer.key.clone(),
                            index,
                        },
                        RefEdge {
                            table: reference.table,
                            key: key.clone(),
                            path: FieldPath::new(format!(
                                "{}[{index}].{}",
                                layer.key, reference.path
                            )),
                        },
                    ));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::map_model::{entity_record, set_map_name, set_map_size};
    use crate::project::blank_record;
    use crate::schema::presets;

    fn key(name: &str) -> Key {
        Key::new(name).unwrap()
    }

    fn map_schema() -> Schema {
        presets::load_table(presets::DEFAULT_PRESET, "maps").unwrap()
    }

    fn empty_map(width: i32, height: i32) -> MapDocument {
        let schema = map_schema();
        let mut document = MapDocument::empty(&schema);
        set_map_name(&mut document, &schema, "Test");
        set_map_size(&mut document, &schema, width, height);
        document
    }

    fn push_spawn(map: &mut MapDocument, x: i32, y: i32, npc: RefValue) {
        let schema = map_schema();
        let record = entity_record(
            &schema,
            "spawns",
            &[
                ("x", Value::Int(i64::from(x))),
                ("y", Value::Int(i64::from(y))),
                ("npc", Value::Ref(npc)),
            ],
        );
        map.entity_layers
            .entry("spawns".into())
            .or_default()
            .push(record);
    }

    fn push_item(map: &mut MapDocument, x: i32, y: i32, item: RefValue) {
        let schema = map_schema();
        let record = entity_record(
            &schema,
            "chests",
            &[
                ("x", Value::Int(i64::from(x))),
                ("y", Value::Int(i64::from(y))),
                ("item", Value::Ref(item)),
            ],
        );
        map.entity_layers
            .entry("chests".into())
            .or_default()
            .push(record);
    }

    fn push_warp(map: &mut MapDocument, x: i32, y: i32, destination: RefValue) {
        let schema = map_schema();
        let mut to = Record::new();
        to.insert("map".into(), Value::Ref(destination));
        to.insert("x".into(), Value::Int(1));
        to.insert("y".into(), Value::Int(1));
        let record = entity_record(
            &schema,
            "warps",
            &[
                ("x", Value::Int(i64::from(x))),
                ("y", Value::Int(i64::from(y))),
                ("to", Value::Struct(to)),
            ],
        );
        map.entity_layers
            .entry("warps".into())
            .or_default()
            .push(record);
    }

    fn record_with(schema: &Schema, fields: &[(&str, Value)]) -> Record {
        let mut record = blank_record(schema);
        for (name, value) in fields {
            record.insert((*name).to_owned(), value.clone());
        }
        record
    }

    #[test]
    fn indexes_records_polymorphic_attached_and_maps() {
        let mut project = Project::from_preset("0.3.x", "Index").unwrap();
        let items_schema = project.schema("items").unwrap().clone();
        let npcs_schema = project.schema("npcs").unwrap().clone();
        let shops_schema = project.schema("shops").unwrap().clone();
        let drops_schema = project.schema("drops").unwrap().clone();

        project.insert_record(
            "items",
            key("sword"),
            record_with(&items_schema, &[("name", Value::Str("Sword".into()))]),
        );
        project.insert_record(
            "shops",
            key("smith"),
            record_with(&shops_schema, &[("name", Value::Str("Smith".into()))]),
        );
        let npc = record_with(
            &npcs_schema,
            &[
                ("name", Value::Str("Smithy".into())),
                ("type", Value::Enum("Shop".into())),
                ("behavior_id", Value::Ref(RefValue::Key(key("smith")))),
            ],
        );
        project.insert_record("npcs", key("smithy"), npc);

        let mut drop = blank_record(&drops_schema);
        drop.insert(
            "npc_id".to_owned(),
            Value::Ref(RefValue::Key(key("smithy"))),
        );
        drop.insert(
            "drops".to_owned(),
            Value::List(vec![Value::Struct({
                let mut row = Record::new();
                row.insert(
                    "item_id".to_owned(),
                    Value::Ref(RefValue::Key(key("sword"))),
                );
                row.insert("min_amount".to_owned(), Value::Int(1));
                row.insert("max_amount".to_owned(), Value::Int(1));
                row.insert("rate".to_owned(), Value::Int(64000));
                row
            })]),
        );
        project.set_attached("drops", &key("smithy"), vec![drop]);

        let mut map = empty_map(10, 10);
        push_spawn(&mut map, 1, 2, RefValue::Key(key("smithy")));
        push_item(&mut map, 3, 4, RefValue::Key(key("sword")));
        push_warp(&mut map, 6, 5, RefValue::Key(key("other_map")));
        project.insert_map_document(key("home"), map);

        let index = RefIndex::build(&project);

        let sword_refs = index.refs_to("items", &key("sword"));
        assert_eq!(sword_refs.len(), 2);
        assert!(sword_refs.iter().any(|site| {
            site.source
                == Source::Attached {
                    owner_table: "npcs".into(),
                    owner_key: key("smithy"),
                    table: "drops".into(),
                    index: 0,
                }
                && site.path == FieldPath::new("drops[0].item_id")
        }));
        assert!(sword_refs.iter().any(|site| {
            site.source
                == Source::Map {
                    key: key("home"),
                    site: MapSite {
                        layer: "chests".into(),
                        index: 0,
                    },
                }
                && site.path == FieldPath::new("chests[0].item")
        }));

        let shop_refs = index.refs_to("shops", &key("smith"));
        assert_eq!(shop_refs.len(), 1);
        assert_eq!(
            shop_refs[0].source,
            Source::Record {
                table: "npcs".into(),
                key: key("smithy")
            }
        );
        assert_eq!(shop_refs[0].path, FieldPath::new("behavior_id"));

        // The drops record's owner field points back at its own NPC and is
        // not a "Used by" reference; only the map spawn refers to the NPC.
        assert_eq!(index.refs_to("npcs", &key("smithy")).len(), 1);
        assert_eq!(index.count_refs_to("npcs", &key("smithy")), 1);
        assert!(
            index
                .refs_to("npcs", &key("smithy"))
                .iter()
                .all(|site| !matches!(site.source, Source::Attached { .. }))
        );

        let outgoing = index.refs_from_record("npcs", &key("smithy"));
        assert_eq!(outgoing.len(), 1);
        assert_eq!(outgoing[0].table, "shops");
        assert_eq!(outgoing[0].key, key("smith"));
        assert_eq!(outgoing[0].path, FieldPath::new("behavior_id"));

        let map_refs = index.refs_to("maps", &key("other_map"));
        assert_eq!(map_refs.len(), 1);
        assert_eq!(
            map_refs[0].source,
            Source::Map {
                key: key("home"),
                site: MapSite {
                    layer: "warps".into(),
                    index: 0
                },
            }
        );
    }

    #[test]
    fn own_attached_rows_are_not_used_by_references() {
        // Apozen Overlord-like case: an NPC whose drops list exists. The
        // drops record's owner field points at the NPC itself, so it must not
        // appear in the NPC's "Used by" list or count as a reference.
        let mut project = Project::from_preset("0.3.x", "Self refs").unwrap();
        let npcs_schema = project.schema("npcs").unwrap().clone();
        let items_schema = project.schema("items").unwrap().clone();
        let drops_schema = project.schema("drops").unwrap().clone();
        let npc_key = key("apozen_overlord");
        project.insert_record(
            "items",
            key("gold_ingot"),
            record_with(&items_schema, &[("name", Value::Str("Gold ingot".into()))]),
        );
        project.insert_record(
            "npcs",
            npc_key.clone(),
            record_with(
                &npcs_schema,
                &[("name", Value::Str("Apozen Overlord".into()))],
            ),
        );
        let mut drop_record = blank_record(&drops_schema);
        drop_record.insert(
            "npc_id".to_owned(),
            Value::Ref(RefValue::Key(npc_key.clone())),
        );
        let mut row = Record::new();
        row.insert(
            "item_id".to_owned(),
            Value::Ref(RefValue::Key(key("gold_ingot"))),
        );
        row.insert("min_amount".to_owned(), Value::Int(1));
        row.insert("max_amount".to_owned(), Value::Int(1));
        row.insert("rate".to_owned(), Value::Int(64000));
        drop_record.insert("drops".to_owned(), Value::List(vec![Value::Struct(row)]));
        project.set_attached("drops", &npc_key, vec![drop_record]);

        let index = RefIndex::build(&project);
        assert!(
            index.refs_to("npcs", &npc_key).is_empty(),
            "own drops owner field must not count as a reference to the NPC"
        );
        assert_eq!(index.count_refs_to("npcs", &npc_key), 0);
        // The drop's item reference is still a real reference to the item.
        let item_refs = index.refs_to("items", &key("gold_ingot"));
        assert_eq!(item_refs.len(), 1);
        assert!(matches!(item_refs[0].source, Source::Attached { .. }));
    }

    #[test]
    fn incremental_updates_equal_full_rebuild_after_random_edits() {
        let mut project = Project::from_preset("0.3.x", "Random").unwrap();
        let items_schema = project.schema("items").unwrap().clone();
        let npcs_schema = project.schema("npcs").unwrap().clone();
        let shops_schema = project.schema("shops").unwrap().clone();

        for index in 0..3 {
            project.insert_record(
                "items",
                key(&format!("item_{index}")),
                record_with(
                    &items_schema,
                    &[("name", Value::Str(format!("Item {index}")))],
                ),
            );
            project.insert_record(
                "shops",
                key(&format!("shop_{index}")),
                record_with(&shops_schema, &[]),
            );
            project.insert_record(
                "npcs",
                key(&format!("npc_{index}")),
                record_with(
                    &npcs_schema,
                    &[
                        ("type", Value::Enum("Shop".into())),
                        ("behavior_id", Value::Ref(RefValue::None)),
                    ],
                ),
            );
        }
        for index in 0..2 {
            project.insert_map_document(key(&format!("map_{index}")), empty_map(20, 20));
        }

        let mut ref_index = RefIndex::build(&project);
        let mut state = 0x1234_5678u64;
        let mut next = |bound: usize| -> usize {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            ((state >> 33) as usize) % bound
        };
        let item_keys: Vec<Key> = (0..3).map(|i| key(&format!("item_{i}"))).collect();
        let shop_keys: Vec<Key> = (0..3).map(|i| key(&format!("shop_{i}"))).collect();
        let npc_keys: Vec<Key> = (0..3).map(|i| key(&format!("npc_{i}"))).collect();
        let map_keys: Vec<Key> = (0..2).map(|i| key(&format!("map_{i}"))).collect();

        for _ in 0..160 {
            match next(3) {
                0 => {
                    let npc_key = npc_keys[next(npc_keys.len())].clone();
                    let old = project.tables["npcs"].get(&npc_key).cloned();
                    let Some(old) = old else {
                        let new = record_with(
                            &npcs_schema,
                            &[
                                ("type", Value::Enum("Shop".into())),
                                (
                                    "behavior_id",
                                    Value::Ref(RefValue::Key(
                                        shop_keys[next(shop_keys.len())].clone(),
                                    )),
                                ),
                            ],
                        );
                        project.insert_record("npcs", npc_key.clone(), new.clone());
                        ref_index.update_record("npcs", &npc_key, None, Some(&new));
                        assert_eq!(ref_index, RefIndex::build(&project));
                        continue;
                    };
                    let old = Some(old);
                    let mut new = old.clone().unwrap();
                    match next(4) {
                        0 => {
                            new.insert(
                                "behavior_id".to_owned(),
                                Value::Ref(RefValue::Key(shop_keys[next(shop_keys.len())].clone())),
                            );
                        }
                        1 => {
                            new.insert("behavior_id".to_owned(), Value::Ref(RefValue::None));
                        }
                        2 => {
                            new.insert("type".to_owned(), Value::Enum("Friendly".into()));
                            new.insert("behavior_id".to_owned(), Value::Int(0));
                        }
                        _ => {
                            // Toggle whether this record exists at all.
                            if old.is_some() && next(2) == 0 {
                                project.remove_record("npcs", &npc_key);
                                ref_index.update_record("npcs", &npc_key, old.as_ref(), None);
                                assert_eq!(ref_index, RefIndex::build(&project));
                                continue;
                            }
                            new = record_with(
                                &npcs_schema,
                                &[
                                    ("type", Value::Enum("Shop".into())),
                                    (
                                        "behavior_id",
                                        Value::Ref(RefValue::Key(
                                            shop_keys[next(shop_keys.len())].clone(),
                                        )),
                                    ),
                                ],
                            );
                        }
                    }
                    project.insert_record("npcs", npc_key.clone(), new.clone());
                    ref_index.update_record("npcs", &npc_key, old.as_ref(), Some(&new));
                }
                1 => {
                    let map_key = map_keys[next(map_keys.len())].clone();
                    let old = project.map_documents.get(&map_key).cloned();
                    let mut new = old.clone().unwrap();
                    match next(3) {
                        0 => push_spawn(
                            &mut new,
                            next(10) as i32,
                            next(10) as i32,
                            RefValue::Key(npc_keys[next(npc_keys.len())].clone()),
                        ),
                        1 => push_item(
                            &mut new,
                            next(10) as i32,
                            next(10) as i32,
                            RefValue::Key(item_keys[next(item_keys.len())].clone()),
                        ),
                        _ => push_warp(
                            &mut new,
                            next(10) as i32,
                            next(10) as i32,
                            RefValue::Key(map_keys[next(map_keys.len())].clone()),
                        ),
                    }
                    if old.is_some() && next(5) == 0 {
                        new.entity_layers
                            .entry("spawns".into())
                            .or_default()
                            .clear();
                    }
                    project.insert_map_document(map_key.clone(), new.clone());
                    ref_index.update_map(&map_key, old.as_ref(), Some(&new));
                }
                _ => {
                    // Edit an item record's non-reference fields; references
                    // must stay untouched and the index must stay equal.
                    let item_key = item_keys[next(item_keys.len())].clone();
                    let old = project.tables["items"].get(&item_key).cloned();
                    let mut new = old.clone().unwrap();
                    new.insert(
                        "name".to_owned(),
                        Value::Str(format!("Renamed {}", next(100))),
                    );
                    project.insert_record("items", item_key.clone(), new.clone());
                    ref_index.update_record("items", &item_key, old.as_ref(), Some(&new));
                }
            }
            assert_eq!(ref_index, RefIndex::build(&project));
        }

        // Sanity check that the index is not unexpectedly empty.
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for (table, keys) in [
            ("items", &item_keys),
            ("shops", &shop_keys),
            ("npcs", &npc_keys),
            ("maps", &map_keys),
        ] {
            for key in keys {
                counts.insert(
                    format!("{table}/{key}"),
                    ref_index.count_refs_to(table, key),
                );
            }
        }
        assert!(counts.values().any(|count| *count > 0));
    }

    #[test]
    fn indexes_quest_symbolic_references_and_updates_the_source() {
        let mut project = Project::from_preset("0.3.x", "Quest Index").unwrap();
        let source = QuestSource {
            dialect: crate::project::QuestDialect::Original,
            text: "state Begin\n{\n\taction GiveItem( @item:gold )\n\taction AddNpcText( @npc:guard, \"hi\" )\n\trule EnterMap( @map:aeven ) goto End\n\taction SetClass( @class:priest )\n\taction LearnSpell( @spell:heal )\n}\n".to_owned(),
        };
        project.insert_quest(key("tutorial"), source.clone());
        let index = RefIndex::build(&project);
        for (table, name) in [
            ("items", "gold"),
            ("npcs", "guard"),
            ("maps", "aeven"),
            ("classes", "priest"),
            ("spells", "heal"),
        ] {
            let sites = index.refs_to(table, &key(name));
            assert!(
                sites.iter().any(|site| {
                    site.source
                        == Source::Quest {
                            key: key("tutorial"),
                        }
                        && site.path == FieldPath::new("Begin")
                }),
                "{table}/{name} is referenced by the quest: {sites:?}"
            );
        }

        let updated_source = QuestSource {
            dialect: crate::project::QuestDialect::Original,
            text: "state Begin\n{\n\taction GiveItem( @item:silver )\n}\n".to_owned(),
        };
        project.insert_quest(key("tutorial"), updated_source.clone());
        let mut updated = index.clone();
        updated.update_quest(&key("tutorial"), Some(&updated_source), &project);
        assert_eq!(updated, RefIndex::build(&project));
        assert!(updated.refs_to("items", &key("gold")).is_empty());
        assert_eq!(updated.refs_to("items", &key("silver")).len(), 1);
    }
}
