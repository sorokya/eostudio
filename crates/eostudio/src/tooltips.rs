//! Project tree tooltip content (M4.5 F4/F7a, M4.6 T1, M4.9 G).
//!
//! bevel's rich `Tooltip` supports an optional picture above or beside text
//! lines, and `TreeView::tooltip_for` evaluates a node's tooltip lazily on
//! hover. The app builds record details from the project's schema: the name
//! field, then every applicable field marked `tooltip = true` with its label,
//! unit and enum label, plus role-specific lines (graphics libraries,
//! references by name, coordinate triples as "Map (x,y)", NPC respawn/drops).
//! No vanilla enum label, type id or field name is compared in this module
//! (DESIGN D37). The tree context caches decoded full-size images.

use std::collections::HashSet;

use eostudio_core::drops::effective_drop_rates;
use eostudio_core::gfx_ids;
use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{
    CoordTriple, Field, FieldPresentation, FieldRef, FieldType, Role, Schema,
};
use eostudio_render::BitmapSource;
use eostudio_render::effect_timing;
use eostudio_render::effects::record_icon_bitmap;

use crate::bitmap_source::AppBitmapSource;
use crate::editor::record::format_value_with_unit;
use crate::gfx_preview::{self, ImageSpec};
use crate::map_doc::record_display_name as record_display_name_base;

/// Display name of a record key, resolving quests from their source `questname` directive.
pub fn display_name(project: &Project, table: &str, key: &Key) -> String {
    if table == "quests" {
        quest_display_name(project, key)
    } else {
        record_display_name_base(project, table, key)
    }
}

/// Display name of a quest: its metadata title when set, else the source's
/// `questname "..."` directive, falling back to the key when neither is present.
pub fn quest_display_name(project: &Project, key: &Key) -> String {
    quest_name(project, key)
        .unwrap_or_else(|| eostudio_core::keys::plain_record_name("quests", key))
}

/// The quest's non-empty display name (metadata title first, then source `questname`).
pub fn quest_name(project: &Project, key: &Key) -> Option<String> {
    if let Some(meta) = project.quest_meta.get(key) {
        let title = meta.title.trim();
        if !title.is_empty() {
            return Some(title.to_owned());
        }
    }
    project
        .quests
        .get(key)
        .and_then(|source| quest_name_from_source(&source.text))
}

/// Header form of a quest name: `Name (key)`, or just the key when no name is set.
pub fn quest_header_name(project: &Project, key: &Key) -> String {
    let name = quest_display_name(project, key);
    if name == key.as_str() {
        name
    } else {
        format!("{name} ({key})")
    }
}

fn quest_name_from_source(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.len() < "questname".len()
            || !trimmed[.."questname".len()].eq_ignore_ascii_case("questname")
        {
            continue;
        }
        let rest = trimmed["questname".len()..].trim_start();
        let Some(quote) = rest.chars().next().filter(|ch| *ch == '"' || *ch == '\'') else {
            continue;
        };
        let rest = &rest[quote.len_utf8()..];
        if let Some(end) = rest.find(quote) {
            let name = rest[..end].trim();
            if !name.is_empty() {
                return Some(name.to_owned());
            }
        }
    }
    None
}

/// Tooltip for a map tree node: name, size and entity counts.
pub fn map_tooltip(project: &Project, key: &Key) -> String {
    let Some(map) = project.map_documents.get(key) else {
        return key.as_str().to_owned();
    };
    let Some(schema) = project.map_schema() else {
        return key.as_str().to_owned();
    };
    let name = eostudio_core::map_model::map_display_name(key, map, schema);
    let warps = eostudio_core::map_model::entity_records(map, schema, "warp").len();
    let npcs = eostudio_core::map_model::entity_records(map, schema, "npc_spawn").len();
    let items = eostudio_core::map_model::entity_records(map, schema, "item_spawn").len();
    let mut lines = vec![
        name,
        format!(
            "Size: {} x {} tiles",
            eostudio_core::map_model::map_width(map, schema),
            eostudio_core::map_model::map_height(map, schema)
        ),
        format!(
            "Warps: {} \u{00b7} NPC spawns: {} \u{00b7} Items: {}",
            warps, npcs, items
        ),
    ];
    lines.push(identity_line(project, "maps", key));
    lines.join("\n")
}

/// Key details for a record, used by a project tree tooltip.
/// Technical identity line kept at the bottom of tree tooltips: numeric id
/// (when the key is locked) and the stable key, never shown in tree captions.
pub(crate) fn identity_line(project: &Project, table: &str, key: &Key) -> String {
    match project.lock.table(table).and_then(|lock| lock.id_of(key)) {
        Some(id) => format!("ID: {id} \u{00b7} Key: {key}"),
        None => format!("Key: {key}"),
    }
}

pub fn record_tooltip(
    project: &Project,
    refs: Option<&RefIndex>,
    table: &str,
    key: &Key,
) -> String {
    if table == "quests" {
        return [
            quest_display_name(project, key),
            identity_line(project, "quests", key),
        ]
        .join("\n");
    }
    let Some(schema) = project.schema(table) else {
        return eostudio_core::edit::record_display_name(project, table, key);
    };
    let Some(record) = project
        .tables
        .get(table)
        .and_then(|records| records.get(key))
    else {
        return eostudio_core::edit::record_display_name(project, table, key);
    };
    let name = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .and_then(|field| record.get(&field.name))
        .and_then(|value| match value {
            Value::Str(text) if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_else(|| eostudio_core::keys::plain_record_name(table, key));
    let mut lines = vec![name];
    push_schema_field_lines(project, schema, record, &mut lines);
    let has_npc_type = schema.fields.iter().any(|field| field.role(&Role::NpcType));
    if has_npc_type && project.npc_is_fightable(record) {
        if let Some((respawn, unit)) = npc_respawn(project, key) {
            lines.push(format!(
                "Respawn: {}",
                format_value_with_unit("Respawn", respawn.to_string(), unit.as_deref())
            ));
        }
        lines.extend(npc_drops_summary(project, table, key));
    }
    if let Some(refs) = refs {
        let used = refs.refs_to(table, key).len();
        if used > 0 {
            lines.push(format!("Used by: {used} record(s)"));
        }
    }
    // The record's own identity stays as a trailing line; field values never show raw keys.
    lines.push(identity_line(project, table, key));
    lines.join("\n")
}

/// Renders every field the schema marks for tooltips and that applies to `record`.
fn push_schema_field_lines(
    project: &Project,
    schema: &Schema,
    record: &Record,
    lines: &mut Vec<String>,
) {
    let triples = schema.coord_triples(record);
    let coord_axes: HashSet<&str> = triples
        .iter()
        .flat_map(|triple| [triple.x.name.as_str(), triple.y.name.as_str()])
        .collect();
    for field in &schema.fields {
        if field.reserved || !field.hints.tooltip || !field.applies_to(record) {
            continue;
        }
        let presentation = field.presentation_for(record);
        if presentation.roles.iter().any(|role| {
            matches!(
                role,
                Role::Name | Role::Id | Role::Owner | Role::CoordX(_) | Role::CoordY(_)
            )
        }) {
            continue;
        }
        if coord_axes.contains(field.name.as_str()) {
            continue;
        }
        if let Some(triple) = triples.iter().find(|triple| triple.map.name == field.name) {
            if let Some(line) =
                coord_triple_line(project, schema, record, field, triple, &presentation)
            {
                lines.push(line);
            }
            continue;
        }
        if presentation
            .roles
            .iter()
            .any(|role| matches!(role, Role::DollGraphic))
        {
            continue;
        }
        push_field_lines(project, schema, record, field, &presentation, lines);
    }
}

fn presentation_label(field: &Field, presentation: &FieldPresentation) -> String {
    presentation
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| crate::editor::record::humanize_name(&field.name))
}

fn field_label(field: &Field) -> String {
    field
        .hints
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| crate::editor::record::humanize_name(&field.name))
}

fn field_int(record: &Record, name: &str) -> Option<i64> {
    match record.get(name)? {
        Value::Int(value) => Some(*value),
        _ => None,
    }
}

fn field_positive(record: &Record, name: &str) -> Option<i64> {
    field_int(record, name).filter(|value| *value > 0)
}

fn push_field_lines(
    project: &Project,
    schema: &Schema,
    record: &Record,
    field: &Field,
    presentation: &FieldPresentation,
    lines: &mut Vec<String>,
) {
    let label = presentation_label(field, presentation);
    if let Some(file) = presentation.roles.iter().find_map(|role| match role {
        Role::Graphic(Some(file)) => Some(file.as_str()),
        _ => None,
    }) {
        if let Some(value) = field_positive(record, &field.name) {
            lines.push(format!(
                "{label}: {} {value}",
                project.gfx_display_name(file)
            ));
        }
        return;
    }
    if let Some(reference) = &presentation.reference {
        let Some(value) = record.get(&field.name) else {
            return;
        };
        let Some(table) = target_table_for_reference(schema, record, reference) else {
            return;
        };
        if let Some(name) = ref_display_name(project, &table, value) {
            lines.push(format!("{label}: {name}"));
            push_referenced_list_lines(project, &table, value, lines);
        }
        return;
    }
    let Some(value) = record.get(&field.name) else {
        return;
    };
    let unit = presentation.unit.as_deref();
    match (&field.ty, value) {
        (FieldType::Enum { name }, value) => {
            let (variant, number) = match value {
                Value::Enum(variant) => (
                    variant.clone(),
                    schema
                        .enum_def(name)
                        .and_then(|definition| definition.value(variant)),
                ),
                Value::Int(number) => {
                    let Some(variant) = schema
                        .enum_def(name)
                        .and_then(|definition| definition.variant(*number))
                    else {
                        return;
                    };
                    (variant.to_owned(), Some(*number))
                }
                _ => return,
            };
            let show_zero = field.role(&Role::ItemType)
                || field.role(&Role::NpcType)
                || (field.hints.applies.is_none() && field.hints.cases.is_empty());
            if number == Some(0) && !show_zero {
                return;
            }
            lines.push(format!(
                "{label}: {}",
                format_value_with_unit(&label, variant, unit)
            ));
        }
        (FieldType::Int { .. }, Value::Int(number)) => {
            if *number <= 0 {
                return;
            }
            lines.push(format!(
                "{label}: {}",
                format_value_with_unit(&label, number.to_string(), unit)
            ));
        }
        (FieldType::String { .. }, Value::Str(text)) if !text.is_empty() => {
            lines.push(format!("{label}: {text}"));
        }
        (FieldType::Bool, Value::Bool(value)) => {
            lines.push(format!("{label}: {}", if *value { "Yes" } else { "No" }));
        }
        (FieldType::List { .. }, Value::List(rows)) => {
            lines.push(format!("{label}: {}", rows.len()));
        }
        _ => {}
    }
}

/// Adds list-field counts from the referenced record (for example a shop's
/// trade and craft lists) when those list fields are marked for tooltips.
fn push_referenced_list_lines(
    project: &Project,
    table: &str,
    value: &Value,
    lines: &mut Vec<String>,
) {
    let Some(key) = ref_key(project, table, value) else {
        return;
    };
    let Some(record) = project
        .tables
        .get(table)
        .and_then(|records| records.get(&key))
    else {
        return;
    };
    let Some(schema) = project.schema(table) else {
        return;
    };
    for field in &schema.fields {
        if field.reserved
            || !field.hints.tooltip
            || !matches!(field.ty, FieldType::List { .. })
            || !field.applies_to(record)
        {
            continue;
        }
        let Some(Value::List(rows)) = record.get(&field.name) else {
            continue;
        };
        let presentation = field.presentation_for(record);
        lines.push(format!(
            "{}: {}",
            presentation_label(field, &presentation),
            rows.len()
        ));
    }
}

fn coord_triple_line(
    project: &Project,
    schema: &Schema,
    record: &Record,
    field: &Field,
    triple: &CoordTriple<'_>,
    presentation: &FieldPresentation,
) -> Option<String> {
    let label = presentation_label(field, presentation);
    let map_value = record.get(&triple.map.name);
    let has_map_value = !matches!(
        map_value,
        None | Some(Value::Ref(RefValue::None)) | Some(Value::Int(0))
    );
    let x = field_int(record, &triple.x.name).unwrap_or(0);
    let y = field_int(record, &triple.y.name).unwrap_or(0);
    if !has_map_value && x == 0 && y == 0 {
        return None;
    }
    let map_name = map_value.and_then(|value| {
        let table = presentation
            .reference
            .as_ref()
            .and_then(|reference| target_table_for_reference(schema, record, reference));
        let table = table.as_deref()?;
        ref_display_name(project, table, value)
    });
    let map_text = map_name.unwrap_or_else(|| {
        if has_map_value {
            "(missing map)".to_owned()
        } else {
            "unknown map".to_owned()
        }
    });
    Some(format!("{label}: {map_text} ({x}, {y})"))
}

fn target_table_for_reference(
    schema: &Schema,
    record: &Record,
    reference: &FieldRef,
) -> Option<String> {
    match reference {
        FieldRef::Table(table) => Some(table.clone()),
        FieldRef::Polymorphic { by, map } => {
            let by_field = schema.field(by)?;
            let FieldType::Enum { name } = &by_field.ty else {
                return None;
            };
            let variant = match record.get(by)? {
                Value::Enum(variant) => variant.clone(),
                Value::Int(number) => schema
                    .enum_def(name)
                    .and_then(|definition| definition.variant(*number))
                    .map(str::to_owned)?,
                _ => return None,
            };
            map.get(&variant).cloned()
        }
    }
}

fn ref_key(project: &Project, table: &str, value: &Value) -> Option<Key> {
    match value {
        Value::Ref(RefValue::Key(key)) => Some(key.clone()),
        Value::Ref(RefValue::Dangling(id)) => project
            .lock
            .table(table)
            .and_then(|lock| lock.key_of(*id))
            .cloned(),
        Value::Int(id) if *id > 0 => project
            .lock
            .table(table)
            .and_then(|lock| lock.key_of(u32::try_from(*id).ok()?))
            .cloned(),
        _ => None,
    }
}

fn record_exists(project: &Project, table: &str, key: &Key) -> bool {
    match table {
        "maps" => project.map_documents.contains_key(key),
        "quests" => project.quests.contains_key(key),
        _ => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
    }
}

/// Resolves a reference field value to the target record's display name. Missing targets
/// read "(missing record)" rather than exposing a raw key or id.
fn ref_display_name(project: &Project, table: &str, value: &Value) -> Option<String> {
    if let Value::Ref(RefValue::None) | Value::Int(0) = value {
        return None;
    }
    if let Some(key) = ref_key(project, table, value) {
        if record_exists(project, table, &key) {
            return Some(display_name(project, table, &key));
        }
        return Some("(missing record)".to_owned());
    }
    match value {
        Value::Ref(RefValue::Dangling(_)) => Some("(missing record)".to_owned()),
        _ => None,
    }
}

fn format_chance(rate: u32) -> String {
    let percent = f64::from(rate) * 100.0 / 64_000.0;
    if (percent - percent.round()).abs() < 0.05 {
        format!("{percent:.0}%")
    } else {
        format!("{percent:.1}%")
    }
}

// ---------------------------------------------------------------------------
// NPC relations (respawn and drop summary)
// ---------------------------------------------------------------------------

fn npc_respawn(project: &Project, npc_key: &Key) -> Option<(i64, Option<String>)> {
    let schema = project.map_schema()?;
    let layer = eostudio_core::map_model::entity_layer_by_role(schema, "npc_spawn")?;
    let time_field = layer.fields.iter().find(|field| field.name == "time")?;
    let mut respawn: Option<(i64, Option<String>)> = None;
    for map in project.map_documents.values() {
        for record in eostudio_core::map_model::entity_layer_records(map, &layer.key) {
            let Some(reference) = eostudio_core::map_model::entity_first_ref(layer, record) else {
                continue;
            };
            let RefValue::Key(key) = reference.value else {
                continue;
            };
            if key != npc_key {
                continue;
            }
            let presentation = time_field.presentation_for(record);
            if presentation
                .roles
                .iter()
                .any(|role| matches!(role, Role::Direction))
            {
                continue;
            }
            let time = eostudio_core::map_model::record_int_or(record, "time", 0);
            if time <= 0 {
                continue;
            }
            let unit = presentation.unit.filter(|unit| !unit.trim().is_empty());
            respawn = Some(match respawn {
                Some((current, current_unit)) if current <= i64::from(time) => {
                    (current, current_unit)
                }
                _ => (i64::from(time), unit),
            });
        }
    }
    respawn
}

/// Summarises attached drop lists found through the owning table's attached
/// schemas: a list field whose element struct carries a `drop_rate` role.
fn npc_drops_summary(project: &Project, owner_table: &str, owner_key: &Key) -> Vec<String> {
    let mut lines = Vec::new();
    for attached_schema in project.attached_schemas(owner_table) {
        let Some(records) = project
            .attached
            .get(&attached_schema.table)
            .and_then(|by_owner| by_owner.get(owner_key))
        else {
            continue;
        };
        for field in &attached_schema.fields {
            let FieldType::List { item, .. } = &field.ty else {
                continue;
            };
            let FieldType::Struct(subfields) = item.as_ref() else {
                continue;
            };
            let Some(rate_field) = subfields
                .iter()
                .find(|candidate| candidate.role(&Role::DropRate))
            else {
                continue;
            };
            let Some(item_field) = subfields
                .iter()
                .find(|candidate| candidate.reference.is_some())
            else {
                continue;
            };
            let item_table = match &item_field.reference {
                Some(FieldRef::Table(table)) => Some(table.as_str()),
                _ => None,
            };
            let mut rows: Vec<(Option<Key>, u32)> = Vec::new();
            for record in records {
                let Some(Value::List(list)) = record.get(&field.name) else {
                    continue;
                };
                for row in list {
                    let Value::Struct(fields) = row else {
                        continue;
                    };
                    let rate = match fields.get(&rate_field.name) {
                        Some(Value::Int(value)) if *value > 0 => u32::try_from(*value).unwrap_or(0),
                        _ => 0,
                    };
                    let item = fields.get(&item_field.name).and_then(|value| {
                        item_table.and_then(|table| ref_key(project, table, value))
                    });
                    rows.push((item, rate));
                }
            }
            if rows.is_empty() {
                continue;
            }
            let rates: Vec<u32> = rows.iter().map(|(_, rate)| *rate).collect();
            let effective = effective_drop_rates(&rates);
            let mut top: Option<(usize, u32)> = None;
            for (index, chance) in effective.iter().copied().enumerate() {
                if chance > 0 && top.is_none_or(|(_, best)| chance > best) {
                    top = Some((index, chance));
                }
            }
            let label = field_label(field);
            let mut text = format!("{label}: {}", rows.len());
            if let Some((index, chance)) = top
                && let Some(Some(item_key)) = rows.get(index).map(|(item, _)| item.as_ref())
            {
                let name = display_name(project, item_table.unwrap_or_default(), item_key);
                text.push_str(&format!(" ({name} {})", format_chance(chance)));
            }
            lines.push(text);
        }
    }
    lines
}

/// The graphic field role on a record schema, if any.
#[allow(dead_code)]
pub fn record_graphic_role(schema: &Schema) -> Option<&Role> {
    schema.fields.iter().find_map(|field| {
        field
            .roles
            .iter()
            .find(|role| matches!(role, Role::Graphic(Some(_))))
    })
}

/// The full-size image spec for a record, or `None` when the table has no
/// graphic role (classes, shops, inns and skill masters have none).
///
/// Items resolve to their inventory icon (`gfx023`), NPCs to their standing
/// frame (`gfx021`, down direction), spells to their `gfx025` icon frame and
/// effect graphics to the first frame of their base layer.
pub fn record_image_spec(
    project: &Project,
    source: &AppBitmapSource,
    table: &str,
    key: &Key,
) -> Option<ImageSpec> {
    let schema = project.schema(table)?;
    let record = project.tables.get(table)?.get(key)?;
    for field in &schema.fields {
        let Some(file) = field.roles.iter().find_map(|role| match role {
            Role::Graphic(Some(file)) => Some(file.as_str()),
            _ => None,
        }) else {
            continue;
        };
        let Some(Value::Int(raw)) = record.get(&field.name) else {
            continue;
        };
        if file == gfx_ids::GFX_NPCS {
            let Some((bitmap, _)) = gfx_preview::npc_representative_frame_image(source, *raw)
            else {
                continue;
            };
            return Some(ImageSpec {
                bitmap,
                crop: None,
                key_pixel: false,
            });
        }
        let Some((bitmap, rect)) = record_icon_bitmap(file, *raw) else {
            continue;
        };
        let mut crop = rect.map(|rect| (rect.x, rect.y, rect.width, rect.height));
        if file == gfx_ids::GFX_EFFECTS
            && crop.is_none()
            && let Ok(effect_id) = u8::try_from(*raw - 1)
            && let Some(timing) = effect_timing(effect_id)
            && let Some((width, height)) = source.size(bitmap)
            && let Some(frame) =
                gfx_ids::effect_frame_rect(width, height, u32::from(timing.frames.max(1)), 0)
        {
            crop = Some((
                frame.x as i32,
                frame.y as i32,
                frame.width as i32,
                frame.height as i32,
            ));
        }
        return Some(ImageSpec {
            bitmap,
            crop,
            key_pixel: false,
        });
    }
    None
}

/// The full-size keyed image for a record's graphic, if it has one.
#[allow(dead_code)]
pub fn record_full_image(
    project: &Project,
    source: &AppBitmapSource,
    table: &str,
    key: &Key,
) -> Option<bevel::Image> {
    let spec = record_image_spec(project, source, table, key)?;
    gfx_preview::full_image(&spec, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::map_model::{MapDocument, entity_record, set_map_name, set_map_size};
    use eostudio_core::project::Project;
    use eostudio_core::schema::presets;

    fn test_project() -> Project {
        Project::from_preset("0.3.x", "Tips", "0.3.x").expect("project")
    }

    fn record(project: &Project, table: &str) -> Record {
        let schema = project.schema(table).expect("schema");
        eostudio_core::record::default_record(schema)
    }

    fn key(text: &str) -> Key {
        Key::new(text).expect("key")
    }

    fn insert(
        project: &mut Project,
        table: &str,
        record_key: &str,
        name: &str,
        fields: impl FnOnce(&mut Record),
    ) -> Key {
        let mut record = record(project, table);
        record.insert("name".to_owned(), Value::Str(name.to_owned()));
        fields(&mut record);
        let key = key(record_key);
        project.insert_record(table, key.clone(), record);
        key
    }

    fn test_map(project: &Project, name: &str, width: i32, height: i32) -> MapDocument {
        let schema = project.map_schema().expect("maps schema");
        let mut document = MapDocument::empty(schema);
        set_map_name(&mut document, schema, name);
        set_map_size(&mut document, schema, width, height);
        document
    }

    #[test]
    fn tooltip_text_mentions_key_fields() {
        let mut project = test_project();
        let key = insert(&mut project, "items", "iron_sword", "Iron Sword", |item| {
            item.insert("type".to_owned(), Value::Enum("Weapon".to_owned()));
            item.insert("weight".to_owned(), Value::Int(42));
        });
        let text = record_tooltip(&project, None, "items", &key);
        assert!(text.contains("Iron Sword"), "{text}");
        assert!(text.contains("Type: Weapon"), "{text}");
        assert!(text.contains("Weight: 42"), "{text}");
    }

    #[test]
    fn weapon_tooltip_shows_damage_slot_requirements_and_range() {
        let mut project = test_project();
        let class_key = insert(&mut project, "classes", "archer", "Archer", |_| {});
        let key = insert(&mut project, "items", "oak_bow", "Oak Bow", |item| {
            item.insert("type".to_owned(), Value::Enum("Weapon".to_owned()));
            item.insert("subtype".to_owned(), Value::Enum("Ranged".to_owned()));
            item.insert("weight".to_owned(), Value::Int(12));
            item.insert("min_damage".to_owned(), Value::Int(5));
            item.insert("max_damage".to_owned(), Value::Int(12));
            item.insert("accuracy".to_owned(), Value::Int(18));
            item.insert("level_requirement".to_owned(), Value::Int(4));
            item.insert(
                "class_requirement".to_owned(),
                Value::Ref(RefValue::Key(class_key.clone())),
            );
            item.insert("str_requirement".to_owned(), Value::Int(20));
        });
        let text = record_tooltip(&project, None, "items", &key);
        assert!(text.contains("Type: Weapon"), "{text}");
        assert!(text.contains("Subtype: Ranged"), "{text}");
        assert!(text.contains("Minimum damage: 5"), "{text}");
        assert!(text.contains("Maximum damage: 12"), "{text}");
        assert!(text.contains("Accuracy: 18"), "{text}");
        assert!(text.contains("Level requirement: 4"), "{text}");
        assert!(text.contains("Class requirement: Archer"), "{text}");
        assert!(text.contains("STR requirement: 20"), "{text}");
        assert!(text.contains("Weight: 12"), "{text}");
        assert!(!text.contains("Restores"), "{text}");
        assert!(!text.contains("Heals"), "{text}");
    }

    #[test]
    fn potion_tooltip_shows_restored_hp_tp_without_combat_fields() {
        let mut project = test_project();
        let key = insert(
            &mut project,
            "items",
            "small_potion",
            "Small Potion",
            |item| {
                item.insert("type".to_owned(), Value::Enum("Heal".to_owned()));
                item.insert("weight".to_owned(), Value::Int(1));
                item.insert("hp".to_owned(), Value::Int(50));
                item.insert("tp".to_owned(), Value::Int(10));
                // Irrelevant combat values must not leak into a potion tooltip.
                item.insert("min_damage".to_owned(), Value::Int(99));
                item.insert("max_damage".to_owned(), Value::Int(100));
                item.insert("armor".to_owned(), Value::Int(70));
            },
        );
        let text = record_tooltip(&project, None, "items", &key);
        assert!(text.contains("Type: Heal"), "{text}");
        assert!(text.contains("HP: 50"), "{text}");
        assert!(text.contains("TP: 10"), "{text}");
        assert!(!text.contains("Damage"), "{text}");
        assert!(!text.contains("Armor"), "{text}");
        assert!(!text.contains("Requirements"), "{text}");
    }

    #[test]
    fn teleport_tooltip_shows_coordinate_triple_as_named_map() {
        let mut project = test_project();
        let map_key = key("aeven");
        project.insert_map_document(map_key.clone(), test_map(&project, "Aeven", 50, 40));
        let item_key = insert(
            &mut project,
            "items",
            "scroll_aeven",
            "Scroll of Aeven",
            |item| {
                item.insert("type".to_owned(), Value::Enum("Teleport".to_owned()));
                item.insert(
                    "spec1".to_owned(),
                    Value::Ref(RefValue::Key(map_key.clone())),
                );
                item.insert("spec2".to_owned(), Value::Int(12));
                item.insert("spec3".to_owned(), Value::Int(34));
            },
        );
        let text = record_tooltip(&project, None, "items", &item_key);
        assert!(text.contains("Type: Teleport"), "{text}");
        assert!(text.contains("Map: Aeven (12, 34)"), "{text}");
        assert!(!text.contains("Map: 1"), "no raw map id: {text}");

        // The same coordinate-role mechanism works for inns' three triples.
        let inn_key = insert(&mut project, "inns", "aeven_inn", "Aeven Inn", |inn| {
            inn.insert(
                "spawn_map".to_owned(),
                Value::Ref(RefValue::Key(key("aeven"))),
            );
            inn.insert("spawn_x".to_owned(), Value::Int(5));
            inn.insert("spawn_y".to_owned(), Value::Int(6));
        });
        let inn_text = record_tooltip(&project, None, "inns", &inn_key);
        assert!(inn_text.contains("Spawn map: Aeven (5, 6)"), "{inn_text}");
    }

    #[test]
    fn shopkeeper_tooltip_shows_shop_counts_and_no_combat_or_drops() {
        let mut project = test_project();
        let shop_key = insert(
            &mut project,
            "shops",
            "aeven_store",
            "Aeven Store",
            |shop| {
                let trades = vec![Value::Struct(Record::new()); 2];
                let crafts = vec![Value::Struct(Record::new())];
                shop.insert("trades".to_owned(), Value::List(trades));
                shop.insert("crafts".to_owned(), Value::List(crafts));
            },
        );
        let npc_key = insert(&mut project, "npcs", "shopkeeper", "Shopkeeper", |npc| {
            npc.insert("type".to_owned(), Value::Enum("Shop".to_owned()));
            npc.insert(
                "behavior_id".to_owned(),
                Value::Ref(RefValue::Key(shop_key.clone())),
            );
            // Values that only apply to monsters must not appear.
            npc.insert("hp".to_owned(), Value::Int(500));
            npc.insert("min_damage".to_owned(), Value::Int(10));
            npc.insert("max_damage".to_owned(), Value::Int(20));
            npc.insert("experience".to_owned(), Value::Int(100));
        });
        let mut drop = record(&project, "drops");
        let mut row = Record::new();
        row.insert("item_id".to_owned(), Value::Ref(RefValue::None));
        row.insert("rate".to_owned(), Value::Int(19200));
        drop.insert("drops".to_owned(), Value::List(vec![Value::Struct(row)]));
        project.set_attached("drops", &npc_key, vec![drop]);

        let text = record_tooltip(&project, None, "npcs", &npc_key);
        assert!(text.contains("Type: Shop"), "{text}");
        assert!(text.contains("Shop: Aeven Store"), "{text}");
        assert!(text.contains("Trades: 2"), "{text}");
        assert!(text.contains("Crafts: 1"), "{text}");
        assert!(!text.contains("Drops"), "{text}");
        assert!(!text.contains("HP:"), "{text}");
        assert!(!text.contains("Damage"), "{text}");
        assert!(!text.contains("Experience"), "{text}");
    }

    #[test]
    fn monster_tooltip_shows_combat_respawn_and_drop_line() {
        let mut project = test_project();
        let sword_key = insert(&mut project, "items", "iron_sword", "Iron Sword", |item| {
            item.insert("type".to_owned(), Value::Enum("Weapon".to_owned()));
        });
        let npc_key = insert(&mut project, "npcs", "goblin", "Goblin", |npc| {
            npc.insert("type".to_owned(), Value::Enum("Aggressive".to_owned()));
            npc.insert("level".to_owned(), Value::Int(3));
            npc.insert("hp".to_owned(), Value::Int(120));
            npc.insert("min_damage".to_owned(), Value::Int(4));
            npc.insert("max_damage".to_owned(), Value::Int(8));
            npc.insert("accuracy".to_owned(), Value::Int(50));
            npc.insert("evade".to_owned(), Value::Int(10));
            npc.insert("armor".to_owned(), Value::Int(5));
            npc.insert("experience".to_owned(), Value::Int(60));
            npc.insert("boss".to_owned(), Value::Int(1));
        });
        let mut drop = record(&project, "drops");
        let mut row = Record::new();
        row.insert("item_id".to_owned(), Value::Ref(RefValue::Key(sword_key)));
        row.insert("rate".to_owned(), Value::Int(19200));
        drop.insert("drops".to_owned(), Value::List(vec![Value::Struct(row)]));
        project.set_attached("drops", &npc_key, vec![drop]);

        let map_key = key("cave");
        let mut map = test_map(&project, "Cave", 20, 20);
        let map_schema = project.map_schema().expect("maps schema").clone();
        map.entity_layers
            .get_mut("spawns")
            .expect("spawns")
            .push(entity_record(
                &map_schema,
                "spawns",
                &[
                    ("x", Value::Int(5)),
                    ("y", Value::Int(5)),
                    ("npc", Value::Ref(RefValue::Key(npc_key.clone()))),
                    ("time", Value::Int(60)),
                ],
            ));
        project.insert_map_document(map_key, map);

        let text = record_tooltip(&project, None, "npcs", &npc_key);
        assert!(text.contains("Type: Aggressive"), "{text}");
        assert!(text.contains("Boss: 1"), "{text}");
        assert!(text.contains("HP: 120"), "{text}");
        assert!(text.contains("Minimum damage: 4"), "{text}");
        assert!(text.contains("Maximum damage: 8"), "{text}");
        assert!(text.contains("Accuracy: 50"), "{text}");
        assert!(text.contains("Evade: 10"), "{text}");
        assert!(text.contains("Armor: 5"), "{text}");
        assert!(text.contains("Level: 3"), "{text}");
        assert!(text.contains("Experience: 60"), "{text}");
        assert!(text.contains("Respawn: 60 s"), "{text}");
        assert!(text.contains("Drops: 1 (Iron Sword 30%)"), "{text}");
    }

    #[test]
    fn heal_spell_tooltip_shows_heal_and_tp_cost_never_damage() {
        let mut project = test_project();
        let key = insert(&mut project, "spells", "heal", "Heal", |spell| {
            spell.insert("type".to_owned(), Value::Enum("Heal".to_owned()));
            spell.insert("target_type".to_owned(), Value::Enum("Self".to_owned()));
            spell.insert("tp_cost".to_owned(), Value::Int(10));
            spell.insert("cast_time".to_owned(), Value::Int(2));
            spell.insert("hp_heal".to_owned(), Value::Int(100));
            // Irrelevant attack values must never show on a heal spell.
            spell.insert("min_damage".to_owned(), Value::Int(50));
            spell.insert("max_damage".to_owned(), Value::Int(90));
        });
        let text = record_tooltip(&project, None, "spells", &key);
        assert!(text.contains("Type: Heal"), "{text}");
        assert!(text.contains("Target type: Self"), "{text}");
        assert!(text.contains("HP heal: 100"), "{text}");
        assert!(text.contains("TP cost: 10"), "{text}");
        assert!(text.contains("Cast time: 2 units"), "{text}");
        assert!(!text.contains("Damage"), "{text}");
        assert!(!text.contains("Minimum damage"), "{text}");
    }

    #[test]
    fn attack_spell_tooltip_shows_damage_target_accuracy_and_no_heal() {
        let mut project = test_project();
        let key = insert(&mut project, "spells", "fireball", "Fireball", |spell| {
            spell.insert("type".to_owned(), Value::Enum("Attack".to_owned()));
            spell.insert("target_type".to_owned(), Value::Enum("Normal".to_owned()));
            spell.insert("tp_cost".to_owned(), Value::Int(15));
            spell.insert("min_damage".to_owned(), Value::Int(20));
            spell.insert("max_damage".to_owned(), Value::Int(40));
            spell.insert("accuracy".to_owned(), Value::Int(15));
            spell.insert("element".to_owned(), Value::Enum("Fire".to_owned()));
            spell.insert("element_power".to_owned(), Value::Int(25));
            // Irrelevant heal values must never show on an attack spell.
            spell.insert("hp_heal".to_owned(), Value::Int(80));
        });
        let text = record_tooltip(&project, None, "spells", &key);
        assert!(text.contains("Type: Attack"), "{text}");
        assert!(text.contains("Target type: Normal"), "{text}");
        assert!(text.contains("Minimum damage: 20"), "{text}");
        assert!(text.contains("Maximum damage: 40"), "{text}");
        assert!(text.contains("Accuracy: 15"), "{text}");
        assert!(text.contains("TP cost: 15"), "{text}");
        assert!(text.contains("Element: Fire"), "{text}");
        assert!(text.contains("Element power: 25"), "{text}");
        assert!(!text.contains("Heals"), "{text}");
        assert!(!text.contains("HP"), "{text}");
    }

    #[test]
    fn renamed_enum_value_new_value_and_new_tooltip_field_show_without_old_label() {
        let mut project = test_project();
        let items_source = presets::preset_sources("0.3.x")
            .into_iter()
            .find_map(|(table, source)| (table == "items").then_some(source))
            .expect("items preset source");
        let mut source = items_source
            .replace("Heal = 3", "Potion = 3")
            .replace("\"Heal\"", "\"Potion\"")
            .replace("Reserved29 = 29", "Reserved29 = 29\nTonic = 30");
        let new_field = "[[fields]]\n\
name = \"rarity\"\n\
type = \"int\"\n\
min = 0\n\
max = 100\n\
default = 0\n\
tooltip = true\n\
label = \"Rarity\"\n\
order = 44\n\n";
        source = source.replace(
            "[layouts.vanilla.header]",
            &format!("{new_field}[layouts.vanilla.header]"),
        );
        let mut known: Vec<&str> = presets::TABLE_NAMES.to_vec();
        known.extend_from_slice(&["maps", "quests"]);
        let schema = Schema::parse("schema/items.toml", &source, &known)
            .expect("renamed/extended item schema parses");
        project.schemas.insert("items".to_owned(), schema);

        let potion = insert(
            &mut project,
            "items",
            "mystery_potion",
            "Mystery Potion",
            |item| {
                item.insert("type".to_owned(), Value::Enum("Potion".to_owned()));
                item.insert("hp".to_owned(), Value::Int(50));
                item.insert("rarity".to_owned(), Value::Int(7));
            },
        );
        let text = record_tooltip(&project, None, "items", &potion);
        assert!(text.contains("Type: Potion"), "{text}");
        assert!(text.contains("HP: 50"), "{text}");
        assert!(text.contains("Rarity: 7"), "{text}");
        assert!(!text.contains("Heal"), "no old enum label anywhere: {text}");

        let tonic = insert(&mut project, "items", "tonic", "Tonic", |item| {
            item.insert("type".to_owned(), Value::Enum("Tonic".to_owned()));
            item.insert("weight".to_owned(), Value::Int(3));
        });
        let tonic_text = record_tooltip(&project, None, "items", &tonic);
        assert!(tonic_text.contains("Type: Tonic"), "{tonic_text}");
        assert!(!tonic_text.contains("Heal"), "{tonic_text}");
    }
}
