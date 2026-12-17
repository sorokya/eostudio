//! Reference grouping for the record editor's Record panel (M5 D).
//!
//! Incoming references are derived from [`RefIndex`] and the project schema's
//! roles and references, never from table or field names (DESIGN.md D37):
//!
//! - map NPC spawn sites pointing at the edited record are aggregated per map
//!   and tile under **Spawns on** (for example `Aeven (12,4) ×2`);
//! - incoming references through a field carrying the `behavior_id` role are
//!   grouped under **Hosted by** (shops, inns, skill masters and quests show
//!   the NPCs that host them);
//! - all other incoming references fall back to **Used by**.
//!
//! Outgoing references are not listed: the record's own fields already show
//! them.

use std::collections::BTreeMap;

use bevel::Image;
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, record_icon};
use eostudio_core::index::{MapSite, RefIndex, RefSite, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::Role;

use crate::editor::record::format_source_site;

/// One reference row before widgets are created (also unit-testable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReferenceRowSpec {
    pub(crate) caption: String,
    pub(crate) source: Source,
    /// For a quest source, the state the reference occurs in.
    pub(crate) state: Option<String>,
    /// Table used for the generic fallback icon.
    pub(crate) icon_table: String,
    /// Record whose thumbnail (when it has a graphic role) is preferred.
    pub(crate) icon_record: Option<(String, Key)>,
}

/// One captioned group of reference rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReferenceGroupSpec {
    pub(crate) caption: String,
    pub(crate) rows: Vec<ReferenceRowSpec>,
}

fn path_root(path: &str) -> &str {
    path.split(['.', '[']).next().unwrap_or(path)
}

fn record_display_name(project: &Project, table: &str, key: &Key) -> String {
    match table {
        "maps" => map_display_name(project, key),
        "quests" => key.to_string(),
        _ => {
            let schema = project.schema(table);
            let record = project
                .tables
                .get(table)
                .and_then(|records| records.get(key));
            if let (Some(schema), Some(record)) = (schema, record)
                && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
                && let Some(Value::Str(name)) = record.get(&field.name)
                && !name.trim().is_empty()
            {
                return name.clone();
            }
            key.to_string()
        }
    }
}

fn map_display_name(project: &Project, key: &Key) -> String {
    project
        .map_documents
        .get(key)
        .and_then(|map| {
            let schema = project.map_schema()?;
            Some(eostudio_core::map_model::map_display_name(key, map, schema))
        })
        .unwrap_or_else(|| key.to_string())
}

fn source_record<'a>(project: &'a Project, source: &Source) -> Option<(String, &'a Record)> {
    match source {
        Source::Record { table, key } => {
            let record = project.tables.get(table)?.get(key)?;
            Some((table.clone(), record))
        }
        Source::Attached {
            table,
            owner_key,
            index,
            ..
        } => {
            let record = project.attached.get(table)?.get(owner_key)?.get(*index)?;
            Some((table.clone(), record))
        }
        Source::Map { .. } | Source::Quest { .. } => None,
    }
}

fn field_has_role(
    project: &Project,
    table: &str,
    record: &Record,
    path: &str,
    role: &Role,
) -> bool {
    let Some(schema) = project.schema(table) else {
        return false;
    };
    let root = path_root(path);
    let Some(field) = schema.fields.iter().find(|field| field.name == root) else {
        return false;
    };
    field
        .roles_for(record)
        .iter()
        .any(|candidate| candidate == role)
}

fn is_behavior_site(project: &Project, site: &RefSite) -> bool {
    let Some((table, record)) = source_record(project, &site.source) else {
        return false;
    };
    field_has_role(
        project,
        &table,
        record,
        site.path.as_str(),
        &Role::BehaviorId,
    )
}

fn is_spawn_site(project: &Project, site: &RefSite) -> bool {
    match &site.source {
        Source::Map { site, .. } => project
            .map_schema()
            .and_then(|schema| schema.entity_layer(&site.layer))
            .is_some_and(|layer| layer.role.as_deref() == Some("npc_spawn")),
        _ => false,
    }
}

fn source_record_target(source: &Source) -> Option<(String, Key)> {
    match source {
        Source::Record { table, key } => Some((table.clone(), key.clone())),
        Source::Attached {
            owner_table,
            owner_key,
            ..
        } => Some((owner_table.clone(), owner_key.clone())),
        Source::Map { .. } | Source::Quest { .. } => None,
    }
}

fn source_icon_target(source: &Source) -> (String, Option<(String, Key)>) {
    match source {
        Source::Record { table, key } => (table.clone(), Some((table.clone(), key.clone()))),
        Source::Attached {
            owner_table,
            owner_key,
            ..
        } => (
            owner_table.clone(),
            Some((owner_table.clone(), owner_key.clone())),
        ),
        Source::Map { .. } => ("maps".to_owned(), None),
        Source::Quest { .. } => ("quests".to_owned(), None),
    }
}

/// Builds all incoming reference groups for `(table, key)`.
pub(crate) fn reference_groups(
    project: &Project,
    refs: &RefIndex,
    table: &str,
    key: &Key,
) -> Vec<ReferenceGroupSpec> {
    let sites = refs.refs_to(table, key);
    let mut groups = Vec::new();

    // Incoming map spawns, aggregated per (map, x, y). The count is the total
    // number of NPC copies spawned at that tile (map spawn `amount`, at least
    // one per row; docs/fields.md `spawns.amount`).
    let mut spawns: BTreeMap<(Key, i32, i32), (i32, MapSite)> = BTreeMap::new();
    let schema = project.map_schema();
    for site in sites {
        if let Source::Map {
            key: map_key,
            site: map_site,
        } = &site.source
            && let (Some(schema), Some(map)) = (schema, project.map_documents.get(map_key))
            && let Some(layer) = schema.entity_layer(&map_site.layer)
            && layer.role.as_deref() == Some("npc_spawn")
            && let Some(record) =
                eostudio_core::map_model::entity_layer_records(map, &layer.key).get(map_site.index)
            && let Some((x, y)) = eostudio_core::map_model::entity_coord(&layer.fields, record)
        {
            let amount = eostudio_core::map_model::entity_amount(layer, record).max(1);
            let entry = spawns
                .entry((map_key.clone(), x, y))
                .or_insert((0, map_site.clone()));
            entry.0 += amount;
            if map_site.index < entry.1.index {
                entry.1 = map_site.clone();
            }
        }
    }
    if !spawns.is_empty() {
        let rows = spawns
            .into_iter()
            .map(|((map_key, x, y), (count, site))| ReferenceRowSpec {
                caption: format!(
                    "{} ({x},{y}) \u{00d7}{count}",
                    map_display_name(project, &map_key)
                ),
                source: Source::Map { key: map_key, site },
                state: None,
                icon_table: "maps".to_owned(),
                icon_record: None,
            })
            .collect();
        groups.push(ReferenceGroupSpec {
            caption: "Spawns on".to_owned(),
            rows,
        });
    }

    // Incoming references through a behavior_id-role field.
    let mut hosted: BTreeMap<(String, String, String), ReferenceRowSpec> = BTreeMap::new();
    for site in sites {
        if !is_behavior_site(project, site) {
            continue;
        }
        let Some((source_table, source_key)) = source_record_target(&site.source) else {
            continue;
        };
        let caption = record_display_name(project, &source_table, &source_key);
        hosted.insert(
            (
                caption.to_lowercase(),
                source_table.clone(),
                source_key.to_string(),
            ),
            ReferenceRowSpec {
                caption,
                source: Source::Record {
                    table: source_table.clone(),
                    key: source_key.clone(),
                },
                state: None,
                icon_table: source_table.clone(),
                icon_record: Some((source_table, source_key)),
            },
        );
    }
    if !hosted.is_empty() {
        groups.push(ReferenceGroupSpec {
            caption: "Hosted by".to_owned(),
            rows: hosted.into_values().collect(),
        });
    }

    // Everything else: the existing readable "source — field" rows.
    let mut used = Vec::new();
    for site in sites {
        if is_spawn_site(project, site) || is_behavior_site(project, site) {
            continue;
        }
        let (icon_table, icon_record) = source_icon_target(&site.source);
        let state = match &site.source {
            Source::Quest { .. } if !site.path.as_str().is_empty() => {
                Some(eostudio_core::quest::quest_site_state(site.path.as_str()).to_owned())
            }
            _ => None,
        };
        used.push(ReferenceRowSpec {
            caption: format_source_site(project, site),
            source: site.source.clone(),
            state,
            icon_table,
            icon_record,
        });
    }
    if !used.is_empty() {
        groups.push(ReferenceGroupSpec {
            caption: "Used by".to_owned(),
            rows: used,
        });
    }

    groups
}

/// The icon image and optional async thumbnail key for one reference row.
pub(crate) fn reference_row_icon(
    project: &Project,
    row: &ReferenceRowSpec,
    thumbs: Option<&ThumbService>,
) -> (Image, Option<ThumbKey>) {
    let fallback = table_icon(&row.icon_table);
    let icon_key = row.icon_record.as_ref().and_then(|(table, key)| {
        let record = project.tables.get(table)?.get(key)?;
        record_icon(project, table, record)
    });
    let image = match (&icon_key, thumbs) {
        (Some(key), Some(service)) => service
            .request(key.clone())
            .unwrap_or_else(|| fallback.clone()),
        _ => fallback,
    };
    (image, icon_key)
}
