//! Semantic association groups in the record editor (M5 D).
//!
//! Association rows are derived from [`RefIndex`] and the project schema's
//! roles and references, never from table or field names (DESIGN.md D37):
//!
//! - map NPC spawn sites pointing at the edited record are aggregated per map
//!   and tile under **Spawns on**;
//! - incoming references through a field carrying the `behavior_id` role are
//!   grouped under **Hosted by** (shops, inns, skill masters and quests show
//!   the NPCs that host them);
//! - the edited record's own `behavior_id` reference (a polymorphic reference
//!   in the preset schema) is shown under the field's current presentation
//!   label (for example **Shop** on an NPC).

use std::collections::BTreeMap;

use bevel::{GroupBox, Handle, Image, Label, LinkLabel, Parent, ScrollBox, Ui};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, record_icon};
use eostudio_core::index::{MapSite, RefIndex, RefSite, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::Role;

use crate::msg::{EditorMsg, Msg};

/// One association link: an icon plus a name that opens a record or map tile.
#[derive(Debug, Clone)]
pub(crate) struct AssociationLink {
    pub(crate) link: Handle<LinkLabel<Msg>>,
    pub(crate) caption: String,
    /// Kept so tests and future actions can resolve the exact target.
    #[allow(dead_code)]
    pub(crate) source: Source,
    pub(crate) icon_key: Option<ThumbKey>,
}

/// One captioned group of association links.
#[derive(Debug, Clone)]
pub(crate) struct AssociationGroupUi {
    pub(crate) heading: Handle<Label>,
    /// Full untruncated group caption (the heading widget may be truncated).
    #[allow(dead_code)]
    pub(crate) caption: String,
    pub(crate) links: Vec<AssociationLink>,
}

/// The Associations group box and its content.
#[derive(Debug, Clone)]
pub(crate) struct AssociationsWidget {
    pub(crate) group: Handle<GroupBox>,
    pub(crate) scroll: Option<Handle<ScrollBox>>,
    pub(crate) groups: Vec<AssociationGroupUi>,
    pub(crate) height: i32,
    /// Inline "Associations" title at the start of the strip.
    pub(crate) inline_heading: Option<Handle<Label>>,
    pub(crate) compact: bool,
}

/// A row specification before widgets are created (also unit-testable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AssociationRowSpec {
    pub(crate) caption: String,
    pub(crate) source: Source,
    /// Table used for the generic fallback icon.
    pub(crate) icon_table: String,
    /// Record whose thumbnail (when it has a graphic role) is preferred.
    pub(crate) icon_record: Option<(String, Key)>,
}

/// One semantic group before widgets are created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AssociationGroupSpec {
    pub(crate) caption: String,
    pub(crate) rows: Vec<AssociationRowSpec>,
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
        .maps
        .get(key)
        .map(|map| map.header.name.trim().to_owned())
        .filter(|name| !name.is_empty())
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

/// Builds the semantic association groups for `(table, key)`.
pub(crate) fn association_groups(
    project: &Project,
    refs: &RefIndex,
    table: &str,
    key: &Key,
) -> Vec<AssociationGroupSpec> {
    let sites = refs.refs_to(table, key);
    let mut groups = Vec::new();

    // Incoming map spawns, aggregated per (map, x, y). The count is the total
    // number of NPC copies spawned at that tile (map spawn `amount`, at least
    // one per row; docs/fields.md `spawns.amount`).
    let mut spawns: BTreeMap<(Key, i32, i32), (i32, MapSite)> = BTreeMap::new();
    for site in sites {
        if let Source::Map {
            key: map_key,
            site: MapSite::Spawn { index },
        } = &site.source
            && let Some(spawn) = project
                .maps
                .get(map_key)
                .and_then(|map| map.npcs.get(*index))
        {
            let entry = spawns
                .entry((map_key.clone(), spawn.x, spawn.y))
                .or_insert((0, MapSite::Spawn { index: *index }));
            entry.0 += spawn.amount.max(1);
            if let MapSite::Spawn { index: first } = entry.1
                && *index < first
            {
                entry.1 = MapSite::Spawn { index: *index };
            }
        }
    }
    if !spawns.is_empty() {
        let rows = spawns
            .into_iter()
            .map(|((map_key, x, y), (count, site))| AssociationRowSpec {
                caption: format!(
                    "{} ({x},{y}) \u{00d7}{count}",
                    map_display_name(project, &map_key)
                ),
                source: Source::Map { key: map_key, site },
                icon_table: "maps".to_owned(),
                icon_record: None,
            })
            .collect();
        groups.push(AssociationGroupSpec {
            caption: "Spawns on".to_owned(),
            rows,
        });
    }

    // Incoming references through a behavior_id-role field.
    let mut hosted: BTreeMap<(String, String, String), AssociationRowSpec> = BTreeMap::new();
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
            AssociationRowSpec {
                caption,
                source: Source::Record {
                    table: source_table.clone(),
                    key: source_key.clone(),
                },
                icon_table: source_table.clone(),
                icon_record: Some((source_table, source_key)),
            },
        );
    }
    if !hosted.is_empty() {
        groups.push(AssociationGroupSpec {
            caption: "Hosted by".to_owned(),
            rows: hosted.into_values().collect(),
        });
    }

    // The record's own behavior_id reference, grouped under the field's
    // presentation label for the current record (Shop, Inn, Skill master,
    // Quest, ...).
    if let Some(schema) = project.schema(table)
        && let Some(record) = project
            .tables
            .get(table)
            .and_then(|records| records.get(key))
    {
        let mut behavior_groups: Vec<(String, Vec<AssociationRowSpec>)> = Vec::new();
        for edge in refs.refs_from_record(table, key) {
            let root = path_root(edge.path.as_str());
            let Some(field) = schema.fields.iter().find(|field| field.name == root) else {
                continue;
            };
            if !field
                .roles_for(record)
                .iter()
                .any(|role| matches!(role, Role::BehaviorId))
            {
                continue;
            }
            let presentation = field.presentation_for(record);
            let label = presentation
                .label
                .clone()
                .filter(|label| !label.is_empty())
                .or_else(|| field.hints.label.clone())
                .unwrap_or_else(|| "Behaviour".to_owned());
            let row = AssociationRowSpec {
                caption: record_display_name(project, &edge.table, &edge.key),
                source: Source::Record {
                    table: edge.table.clone(),
                    key: edge.key.clone(),
                },
                icon_table: edge.table.clone(),
                icon_record: Some((edge.table.clone(), edge.key.clone())),
            };
            if let Some((_, rows)) = behavior_groups
                .iter_mut()
                .find(|(caption, _)| *caption == label)
            {
                if !rows.contains(&row) {
                    rows.push(row);
                }
            } else {
                behavior_groups.push((label, vec![row]));
            }
        }
        for (caption, rows) in behavior_groups {
            groups.push(AssociationGroupSpec { caption, rows });
        }
    }

    groups
}

fn association_icon(
    project: &Project,
    row: &AssociationRowSpec,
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

/// Builds the Associations group box inside the record header, if the record
/// has any semantic associations.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_associations(
    ui: &mut Ui<Msg>,
    parent: bevel::Handle<bevel::Panel>,
    project: &Project,
    refs: &RefIndex,
    table: &str,
    key: &Key,
    thumbs: Option<&ThumbService>,
) -> Option<AssociationsWidget> {
    let specs = association_groups(project, refs, table, key);
    if specs.is_empty() {
        return None;
    }
    let total_rows: usize = specs.iter().map(|group| group.rows.len()).sum();
    let compact = total_rows == 1;
    // A single row lays out directly in the group; several rows use a
    // horizontal scrolling strip so the associations never steal vertical
    // space from the record tabs (even at 900x700).
    let height = if compact { 23 } else { 36 };
    let group = ui.add(parent, GroupBox::new("").bounds(0, 0, 400, height));
    let scroll = (!compact).then(|| ui.add(group, ScrollBox::new().bounds(4, 1, 392, 34)));
    let content_parent: Parent = match scroll {
        Some(scroll) => Parent::from(scroll),
        None => Parent::from(group),
    };
    let inline_heading = Some(
        ui.add(
            content_parent,
            Label::new("Associations")
                .bold(true)
                .show_accel_char(false)
                .bounds(0, 0, 84, 14),
        ),
    );
    let mut groups = Vec::with_capacity(specs.len());
    for spec in specs {
        let caption = format!("{}:", spec.caption);
        let heading = ui.add(
            content_parent,
            Label::new(caption)
                .bold(true)
                .show_accel_char(false)
                .bounds(0, 0, 100, 14),
        );
        let mut links = Vec::with_capacity(spec.rows.len());
        for row in spec.rows {
            let (image, icon_key) = association_icon(project, &row, thumbs);
            let link = ui.add(
                content_parent,
                LinkLabel::new(row.caption.clone())
                    .image(image)
                    .hint(row.caption.clone())
                    .bounds(0, 0, 10, 15)
                    .on_click(Msg::Editor(EditorMsg::OpenSource {
                        source: row.source.clone(),
                    })),
            );
            links.push(AssociationLink {
                link,
                caption: row.caption,
                source: row.source,
                icon_key,
            });
        }
        groups.push(AssociationGroupUi {
            heading,
            caption: spec.caption,
            links,
        });
    }
    Some(AssociationsWidget {
        group,
        scroll,
        groups,
        height,
        inline_heading,
        compact,
    })
}

fn truncate_to_width(ui: &Ui<Msg>, text: &str, width: i32) -> String {
    if ui.text_size(text, false).width <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push('\u{2026}');
        if ui.text_size(&candidate, false).width > width {
            break;
        }
        out.push(ch);
    }
    out.push('\u{2026}');
    out
}

/// Positions the Associations group in the header and lays out its columns.
pub(crate) fn layout_associations(
    ui: &mut Ui<Msg>,
    widget: &AssociationsWidget,
    x: i32,
    y: i32,
    width: i32,
) {
    let width = width.max(120);
    ui[widget.group].set_bounds(x, y, width, widget.height);
    let (base_x, row_y, row_height) = if widget.compact {
        (6, 3, 15)
    } else {
        ui[widget.scroll.expect("multi-row strip has a scroll box")].set_bounds(
            4,
            1,
            (width - 8).max(40),
            34,
        );
        (4, 0, 15)
    };
    let row_width = (width - 12).max(40);
    let mut cursor = base_x;
    if let Some(heading) = widget.inline_heading {
        let needed = ui.text_size("Associations", true).width + 12;
        ui[heading].set_bounds(cursor, row_y, needed, 14);
        cursor += needed;
    }
    for group in &widget.groups {
        let heading_caption = ui[group.heading].caption().to_owned();
        let needed = ui.text_size(&heading_caption, true).width + 8;
        ui[group.heading].set_bounds(cursor, row_y, needed, 14);
        cursor += needed;
        for row in &group.links {
            let max_caption = if widget.compact {
                (row_width - cursor - 22).max(20)
            } else {
                10_000
            };
            let caption = truncate_to_width(ui, &row.caption, max_caption);
            let caption_width = ui.text_size(&caption, false).width;
            if ui[row.link].caption() != caption {
                ui[row.link].set_caption(caption.clone());
            }
            ui[row.link].set_bounds(cursor, row_y, 10, row_height);
            cursor += 24 + caption_width + 6;
        }
    }
}

/// Applies an arrived record-icon thumbnail to association links.
pub(crate) fn apply_thumb_ready(
    ui: &mut Ui<Msg>,
    widget: &AssociationsWidget,
    key: &ThumbKey,
    image: &Image,
) {
    for group in &widget.groups {
        for row in &group.links {
            if row.icon_key.as_ref() == Some(key) {
                ui[row.link].set_image(Some(image.clone()));
            }
        }
    }
}
