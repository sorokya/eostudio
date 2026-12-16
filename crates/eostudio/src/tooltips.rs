//! Project tree tooltip content (M4.5 F4/F7a, M4.6 T1).
//!
//! bevel's rich `Tooltip` supports an optional picture above or beside text
//! lines, and `TreeView::tooltip_for` evaluates a node's tooltip lazily on
//! hover. The app builds type-aware record details here from the project's
//! schema fields (never fixed binary offsets) and resolves the record's
//! full-size graphic (item inventory icon, NPC standing frame, spell icon)
//! through the schema `graphic:<file>` roles; the tree context caches decoded
//! images.
//!
//! Which fields are meaningful for each item/NPC/spell type follows
//! `docs/fields.md` and the 0.3.x preset help strings
//! (`crates/eostudio-core/presets/0.3.x/*.toml`), with display rules checked
//! against the 0.3.29K client (`../eo-verity/client/game-0.3.29k/Ctrl_tooltip.cpp`).

use eostudio_core::drops::effective_drop_rates;
use eostudio_core::gfx_ids;
use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldRef, FieldType, Role, Schema};
use eostudio_render::BitmapSource;
use eostudio_render::effect_timing;
use eostudio_render::effects::record_icon_bitmap;

use crate::bitmap_source::AppBitmapSource;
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

/// Display name of a quest from its source's `questname "..."` directive, falling back to
/// the key when the source has no readable name.
pub fn quest_display_name(project: &Project, key: &Key) -> String {
    project
        .quests
        .get(key)
        .and_then(|source| quest_name_from_source(&source.text))
        .unwrap_or_else(|| key.as_str().to_owned())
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
    let Some(map) = project.maps.get(key) else {
        return key.as_str().to_owned();
    };
    let trimmed = map.header.name.trim();
    let name = if trimmed.is_empty() {
        key.as_str()
    } else {
        trimmed
    };
    let warps: usize = map.warp_rows.iter().map(|row| row.tiles.len()).sum();
    [
        name.to_owned(),
        format!("Size: {} x {} tiles", map.header.width, map.header.height),
        format!(
            "Warps: {} \u{00b7} NPC spawns: {} \u{00b7} Items: {}",
            warps,
            map.npcs.len(),
            map.items.len()
        ),
        format!("maps/{key}"),
    ]
    .join("\n")
}

/// Key details for a record, used by a project tree tooltip.
pub fn record_tooltip(
    project: &Project,
    refs: Option<&RefIndex>,
    table: &str,
    key: &Key,
) -> String {
    if table == "quests" {
        return [quest_display_name(project, key), format!("quests/{key}")].join("\n");
    }
    let Some(schema) = project.schema(table) else {
        return key.as_str().to_owned();
    };
    let Some(record) = project
        .tables
        .get(table)
        .and_then(|records| records.get(key))
    else {
        return key.as_str().to_owned();
    };
    let name = record
        .get(
            &schema
                .fields
                .iter()
                .find(|field| field.role(&Role::Name))
                .map(|field| field.name.clone())
                .unwrap_or_else(|| "name".to_owned()),
        )
        .and_then(|value| match value {
            Value::Str(text) if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_else(|| key.as_str().to_owned());
    let mut lines = vec![name];
    match table {
        "items" => item_details(project, schema, record, &mut lines),
        "npcs" => npc_details(project, schema, record, key, &mut lines),
        "spells" => spell_details(project, schema, record, &mut lines),
        "classes" => {
            for field in ["str", "intl", "wis", "agi", "con", "cha"] {
                if let Some(text) = field_text(schema, record, field) {
                    lines.push(text);
                }
            }
        }
        _ => {
            let mut shown = 0;
            for field in &schema.fields {
                if field.role(&Role::Name)
                    || field.role(&Role::Id)
                    || field.role(&Role::BehaviorId)
                    || field.role(&Role::Owner)
                {
                    continue;
                }
                if let Some(text) = record_field_text(project, schema, record, field) {
                    lines.push(text);
                    shown += 1;
                    if shown >= 6 {
                        break;
                    }
                }
            }
        }
    }
    if let Some(refs) = refs {
        let used = refs.refs_to(table, key).len();
        if used > 0 {
            lines.push(format!("Used by: {used} record(s)"));
        }
    }
    // The record's own identity stays as a trailing line; field values never show raw keys.
    lines.push(format!("{table}/{key}"));
    lines.join("\n")
}

/// A tooltip line for a schema field, resolving graphic libraries and references to display
/// names rather than raw numeric ids or keys.
fn record_field_text(
    project: &Project,
    schema: &Schema,
    record: &Record,
    field: &Field,
) -> Option<String> {
    let label = field_label(field);
    if let Some(file) = field.roles.iter().find_map(|role| match role {
        Role::Graphic(Some(file)) => Some(file.as_str()),
        _ => None,
    }) {
        let value = field_positive(schema, record, &field.name)?;
        return Some(format!(
            "{label}: {} {value}",
            project.gfx_display_name(file)
        ));
    }
    if field.reference.is_some() {
        let table = target_table_for_field(schema, record, &field.name)?;
        let value = record.get(&field.name)?;
        let name = ref_display_name(project, &table, value)?;
        return Some(format!("{label}: {name}"));
    }
    match record.get(&field.name)? {
        Value::Int(value) => Some(format!("{label}: {value}")),
        Value::Enum(value) => Some(format!("{label}: {value}")),
        Value::Str(value) if !value.is_empty() => Some(format!("{label}: {value}")),
        Value::Bool(value) => Some(format!("{label}: {}", if *value { "Yes" } else { "No" })),
        _ => None,
    }
}

/// Pushes one line per positive `graphic:<file>` role, naming the graphics library.
fn push_graphic_lines(
    project: &Project,
    schema: &Schema,
    record: &Record,
    lines: &mut Vec<String>,
) {
    let mut first = true;
    for field in &schema.fields {
        let Some(file) = field.roles.iter().find_map(|role| match role {
            Role::Graphic(Some(file)) => Some(file.as_str()),
            _ => None,
        }) else {
            continue;
        };
        let Some(value) = field_positive(schema, record, &field.name) else {
            continue;
        };
        let label = if first {
            "Graphic".to_owned()
        } else {
            field_label(field)
        };
        lines.push(format!(
            "{label}: {} {value}",
            project.gfx_display_name(file)
        ));
        first = false;
    }
}

fn field_text(schema: &Schema, record: &Record, name: &str) -> Option<String> {
    let field = schema.field(name)?;
    match record.get(name)? {
        Value::Int(value) => Some(format!("{}: {}", field_label(field), value)),
        Value::Enum(value) => Some(format!("{}: {}", field_label(field), value)),
        Value::Str(value) if !value.is_empty() => {
            Some(format!("{}: {}", field_label(field), value))
        }
        _ => None,
    }
}

fn field_label(field: &Field) -> String {
    field
        .hints
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| crate::editor::record::humanize_name(&field.name))
}

fn schema_label(schema: &Schema, name: &str) -> String {
    schema
        .field(name)
        .map(field_label)
        .unwrap_or_else(|| crate::editor::record::humanize_name(name))
}

fn field_int(schema: &Schema, record: &Record, name: &str) -> Option<i64> {
    schema.field(name)?;
    match record.get(name)? {
        Value::Int(value) => Some(*value),
        _ => None,
    }
}

fn field_positive(schema: &Schema, record: &Record, name: &str) -> Option<i64> {
    field_int(schema, record, name).filter(|value| *value > 0)
}

fn enum_variant(schema: &Schema, record: &Record, name: &str) -> Option<String> {
    let field = schema.field(name)?;
    let FieldType::Enum { name: enum_name } = &field.ty else {
        return None;
    };
    match record.get(name)? {
        Value::Enum(variant) => Some(variant.clone()),
        Value::Int(value) => schema
            .enum_def(enum_name)
            .and_then(|definition| definition.variant(*value))
            .map(str::to_owned),
        _ => None,
    }
}

fn enum_number(schema: &Schema, record: &Record, name: &str) -> Option<i64> {
    let field = schema.field(name)?;
    let FieldType::Enum { name: enum_name } = &field.ty else {
        return None;
    };
    let definition = schema.enum_def(enum_name)?;
    match record.get(name)? {
        Value::Enum(variant) => definition.value(variant),
        Value::Int(value) => Some(*value),
        _ => None,
    }
}

fn target_table_for_field(schema: &Schema, record: &Record, name: &str) -> Option<String> {
    let field = schema.field(name)?;
    match field.reference.as_ref()? {
        FieldRef::Table(table) => Some(table.clone()),
        FieldRef::Polymorphic { by, map } => {
            let variant = enum_variant(schema, record, by)?;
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
        "maps" => project.maps.contains_key(key),
        "quests" => project.quests.contains_key(key),
        _ => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
    }
}

/// Resolves a reference field value to the target record's display name. Missing targets
/// read "(missing record)" rather than exposing a raw key.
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

fn record_name_by_id(project: &Project, table: &str, id: i64) -> Option<String> {
    let id = u32::try_from(id).ok().filter(|id| *id > 0)?;
    let key = project.lock.table(table)?.key_of(id)?;
    record_exists(project, table, key).then(|| display_name(project, table, key))
}

fn format_damage_range(min: i64, max: i64) -> Option<String> {
    if min <= 0 && max <= 0 {
        return None;
    }
    let low = if min > 0 { min } else { max };
    let high = if max > 0 { max.max(low) } else { low };
    Some(if low == high {
        low.to_string()
    } else {
        format!("{low}-{high}")
    })
}

fn damage_range(
    schema: &Schema,
    record: &Record,
    min_field: &str,
    max_field: &str,
) -> Option<String> {
    format_damage_range(
        field_int(schema, record, min_field).unwrap_or(0),
        field_int(schema, record, max_field).unwrap_or(0),
    )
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
// Items
// ---------------------------------------------------------------------------

fn item_type_number(schema: &Schema, record: &Record) -> Option<i64> {
    enum_number(schema, record, "type").or_else(|| {
        let variant = enum_variant(schema, record, "type")?;
        item_type_number_by_name(&variant)
    })
}

/// Friendly ItemType names from `docs/fields.md` §Items (0.3.29K client
/// `K/Itemvalue.h:10-41`); the 0.3.x preset stores 7/8/26-29 as ReservedN.
fn item_type_name_by_number(number: i64) -> Option<&'static str> {
    Some(match number {
        0 | 1 => "General",
        2 => "Currency",
        3 => "Heal",
        4 => "Teleport",
        5 => "Transformation",
        6 => "Exp reward",
        7 => "Skill book",
        8 => "Visual document",
        9 => "Key",
        10 => "Weapon",
        11 => "Shield",
        12 => "Armor",
        13 => "Hat",
        14 => "Boots",
        15 => "Gloves",
        16 => "Accessory",
        17 => "Belt",
        18 => "Necklace",
        19 => "Ring",
        20 => "Armlet",
        21 => "Bracer",
        22 => "Alcohol",
        23 => "Effect potion",
        24 => "Hair dye",
        25 => "Cure curse",
        26 => "Buff",
        27 => "Debuff",
        28 => "Title certificate",
        29 => "Hair tool",
        _ => return None,
    })
}

fn item_type_number_by_name(name: &str) -> Option<i64> {
    Some(match name {
        "General" | "Reserved1" => 1,
        "Currency" => 2,
        "Heal" => 3,
        "Teleport" => 4,
        "Transformation" => 5,
        "ExpReward" | "Exp reward" => 6,
        "Reserved7" | "SkillBook" | "Skill book" => 7,
        "Reserved8" | "VisualDocument" | "Visual document" => 8,
        "Key" => 9,
        "Weapon" => 10,
        "Shield" => 11,
        "Armor" => 12,
        "Hat" => 13,
        "Boots" => 14,
        "Gloves" => 15,
        "Accessory" => 16,
        "Belt" => 17,
        "Necklace" => 18,
        "Ring" => 19,
        "Armlet" => 20,
        "Bracer" => 21,
        "Alcohol" => 22,
        "EffectPotion" | "Effect potion" => 23,
        "HairDye" | "Hair dye" => 24,
        "CureCurse" | "Cure curse" => 25,
        "Reserved26" | "Buff" => 26,
        "Reserved27" | "Debuff" => 27,
        "Reserved28" | "TitleCertificate" | "Title certificate" => 28,
        "Reserved29" | "HairTool" | "Hair tool" => 29,
        _ => return None,
    })
}

fn item_type_name(schema: &Schema, record: &Record) -> String {
    if let Some(number) = item_type_number(schema, record)
        && let Some(name) = item_type_name_by_number(number)
    {
        return name.to_owned();
    }
    enum_variant(schema, record, "type").unwrap_or_else(|| "General".to_owned())
}

fn item_details(project: &Project, schema: &Schema, record: &Record, lines: &mut Vec<String>) {
    let kind = item_type_number(schema, record);
    let mut type_line = format!("Type: {}", item_type_name(schema, record));
    if let Some(special) = enum_variant(schema, record, "special")
        && special != "Normal"
        && special != "None"
    {
        type_line.push_str(&format!(" \u{00b7} {special}"));
    }
    lines.push(type_line);

    push_graphic_lines(project, schema, record, lines);
    if let Some(weight) = field_positive(schema, record, "weight") {
        lines.push(format!("{}: {weight}", schema_label(schema, "weight")));
    }
    if let Some(subtype) = enum_variant(schema, record, "subtype")
        && subtype != "None"
    {
        if subtype == "Ranged" {
            lines.push("Range: Ranged".to_owned());
        } else {
            lines.push(format!("Subtype: {subtype}"));
        }
    }

    match kind {
        Some(10) => {
            // Weapon: damage, accuracy, slot, requirements, range for ranged
            // (`docs/fields.md` §Item fields; K/Ctrl_tooltip.cpp:233-251).
            lines.push(format!("Slot: {}", item_type_name(schema, record)));
            if let Some(range) = damage_range(schema, record, "min_damage", "max_damage") {
                lines.push(format!("Damage: {range}"));
            }
            if let Some(accuracy) = field_positive(schema, record, "accuracy") {
                lines.push(format!("{}: {accuracy}", schema_label(schema, "accuracy")));
            }
            push_item_bonuses(project, schema, record, lines);
            push_item_element(schema, record, lines);
        }
        Some(11..=21) => {
            // Shield/armour/hat/boots/gloves/accessories: defence, evade,
            // stat bonuses and requirements.
            lines.push(format!("Slot: {}", item_type_name(schema, record)));
            let mut defence = Vec::new();
            if let Some(armor) = field_positive(schema, record, "armor") {
                defence.push(format!("{}: {armor}", schema_label(schema, "armor")));
            }
            if let Some(evade) = field_positive(schema, record, "evade") {
                defence.push(format!("{}: {evade}", schema_label(schema, "evade")));
            }
            if !defence.is_empty() {
                lines.push(defence.join(" \u{00b7} "));
            }
            push_item_bonuses(project, schema, record, lines);
            push_item_element(schema, record, lines);
        }
        Some(3) => {
            // Heal item/potion: restored HP/TP only (no combat fields).
            let mut restores = Vec::new();
            if let Some(hp) = field_positive(schema, record, "hp") {
                restores.push(format!("{hp} HP"));
            }
            if let Some(tp) = field_positive(schema, record, "tp") {
                restores.push(format!("{tp} TP"));
            }
            if !restores.is_empty() {
                lines.push(format!("Restores: {}", restores.join(", ")));
            }
        }
        Some(4) => {
            // Teleport scroll: spec1 is the destination map id, spec2/spec3
            // the destination x/y (`docs/fields.md` §Item fields).
            let map_id = field_positive(schema, record, "spec1");
            let map_name = map_id.and_then(|id| record_name_by_id(project, "maps", id));
            let x = field_int(schema, record, "spec2").unwrap_or(0);
            let y = field_int(schema, record, "spec3").unwrap_or(0);
            if map_name.is_some() || map_id.is_some() || x > 0 || y > 0 {
                let destination = map_name.unwrap_or_else(|| "unknown map".to_owned());
                lines.push(format!("Teleport: {destination} ({x}, {y})"));
            }
            push_requirements(project, schema, record, lines);
        }
        Some(9) => {
            // Key: spec1 is the key number matched by chest/door/warp locks.
            if let Some(key_number) = field_positive(schema, record, "spec1") {
                lines.push(format!("Key number: {key_number}"));
                let opens = key_opens(project, key_number);
                if !opens.is_empty() {
                    let mut text = format!(
                        "Opens: {}",
                        opens
                            .iter()
                            .take(3)
                            .map(String::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    if opens.len() > 3 {
                        text.push_str(&format!(" (+{} more)", opens.len() - 3));
                    }
                    lines.push(text);
                }
            }
        }
        Some(6) => {
            if let Some(exp) = field_positive(schema, record, "spec1") {
                lines.push(format!("EXP: {exp}"));
            }
        }
        Some(22) => {
            if let Some(time) = field_positive(schema, record, "spec1") {
                lines.push(format!("Effect: Drunk for {time}s"));
            }
        }
        Some(23) => {
            if let Some(effect) = field_positive(schema, record, "spec1") {
                lines.push(format!(
                    "Effect: {} {effect}",
                    project.gfx_display_name(gfx_ids::GFX_EFFECTS)
                ));
            }
        }
        Some(24) => {}
        Some(25) => lines.push("Cures curse".to_owned()),
        Some(5) => {
            if let Some(skin) = field_positive(schema, record, "spec1") {
                lines.push(format!("Transform: skin {skin}"));
            }
        }
        Some(7) => {
            if let Some(spell_id) = field_positive(schema, record, "spec1") {
                let name = record_name_by_id(project, "spells", spell_id)
                    .unwrap_or_else(|| "(missing spell)".to_owned());
                lines.push(format!("Teaches: {name}"));
            }
        }
        Some(8) => {}
        _ => {}
    }
}

fn push_item_bonuses(project: &Project, schema: &Schema, record: &Record, lines: &mut Vec<String>) {
    // Equipment HP/TP bonuses (max HP/TP while worn).
    let mut bonus = Vec::new();
    if let Some(hp) = field_positive(schema, record, "hp") {
        bonus.push(format!("HP +{hp}"));
    }
    if let Some(tp) = field_positive(schema, record, "tp") {
        bonus.push(format!("TP +{tp}"));
    }
    if !bonus.is_empty() {
        lines.push(format!("Bonus: {}", bonus.join(", ")));
    }
    let mut stats = Vec::new();
    for name in ["str", "intl", "wis", "agi", "con", "cha"] {
        if let Some(value) = field_positive(schema, record, name) {
            let label = schema_label(schema, name);
            let label = label.strip_suffix(" bonus").unwrap_or(&label).to_owned();
            stats.push(format!("{label} +{value}"));
        }
    }
    if !stats.is_empty() {
        lines.push(format!("Stats: {}", stats.join(", ")));
    }
    push_requirements(project, schema, record, lines);
}

fn push_item_element(schema: &Schema, record: &Record, lines: &mut Vec<String>) {
    let element = enum_variant(schema, record, "element").filter(|value| value != "None");
    let power = field_positive(schema, record, "element_damage");
    if let Some(element) = element {
        let text = match power {
            Some(power) => format!("{element} {power}"),
            None => element,
        };
        lines.push(format!("{}: {text}", schema_label(schema, "element")));
    } else if let Some(power) = power {
        lines.push(format!(
            "{}: {power}",
            schema_label(schema, "element_damage")
        ));
    }
}

fn push_requirements(project: &Project, schema: &Schema, record: &Record, lines: &mut Vec<String>) {
    let mut parts = Vec::new();
    if let Some(level) = field_positive(schema, record, "level_requirement") {
        parts.push(format!("Level {level}"));
    }
    if let Some(value) = record.get("class_requirement")
        && let Some(name) = ref_display_name(project, "classes", value)
    {
        parts.push(format!("Class {name}"));
    }
    for (field, short) in [
        ("str_requirement", "STR"),
        ("int_requirement", "INT"),
        ("wis_requirement", "WIS"),
        ("agi_requirement", "AGI"),
        ("con_requirement", "CON"),
        ("cha_requirement", "CHA"),
    ] {
        if let Some(value) = field_positive(schema, record, field) {
            parts.push(format!("{short} {value}"));
        }
    }
    if !parts.is_empty() {
        lines.push(format!("Requirements: {}", parts.join(", ")));
    }
}

fn key_opens(project: &Project, key_number: i64) -> Vec<String> {
    let mut out = Vec::new();
    let mut keys: Vec<&Key> = project.maps.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        let map = &project.maps[key];
        let map_name = display_name(project, "maps", key);
        for chest in &map.items {
            if i64::from(chest.key) == key_number {
                out.push(format!("{map_name} ({}, {})", chest.x, chest.y));
            }
        }
        for door in &map.legacy_door_keys {
            if i64::from(door.key) == key_number {
                out.push(format!("{map_name} ({}, {})", door.x, door.y));
            }
        }
        for row in &map.warp_rows {
            for tile in &row.tiles {
                if i64::from(tile.warp.door) == key_number && key_number > 1 {
                    out.push(format!("{map_name} ({}, {})", tile.x, row.y));
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

// ---------------------------------------------------------------------------
// NPCs
// ---------------------------------------------------------------------------

struct BehaviorRef {
    table: String,
    name: String,
    key: Option<Key>,
}

fn behavior_ref(project: &Project, schema: &Schema, record: &Record) -> Option<BehaviorRef> {
    let table = target_table_for_field(schema, record, "behavior_id")?;
    let value = record.get("behavior_id")?;
    let name = ref_display_name(project, &table, value)?;
    let key = ref_key(project, &table, value);
    Some(BehaviorRef { table, name, key })
}

fn record_list_len(project: &Project, table: &str, key: &Key, field: &str) -> usize {
    project
        .tables
        .get(table)
        .and_then(|records| records.get(key))
        .and_then(|record| record.get(field))
        .and_then(|value| match value {
            Value::List(rows) => Some(rows.len()),
            _ => None,
        })
        .unwrap_or(0)
}

fn npc_type_number(schema: &Schema, record: &Record) -> Option<i64> {
    enum_number(schema, record, "type").or_else(|| {
        let variant = enum_variant(schema, record, "type")?;
        Some(match variant.as_str() {
            "Friendly" => 0,
            "Passive" | "Monster1" => 1,
            "Aggressive" | "Monster2" => 2,
            "Reserved3" | "Untargetable" | "Monster3" => 3,
            "Reserved4" | "Monster4" => 4,
            "Reserved5" | "Monster5" => 5,
            "Shop" => 6,
            "Inn" => 7,
            "Reserved8" => 8,
            "Bank" => 9,
            "Barber" => 10,
            "Guild" => 11,
            "Priest" => 12,
            "Lawyer" => 13,
            "Trainer" => 14,
            "Quest" => 15,
            _ => return None,
        })
    })
}

fn npc_type_name(schema: &Schema, record: &Record) -> String {
    if let Some(number) = npc_type_number(schema, record) {
        return match number {
            0 => "Friendly",
            1 => "Passive",
            2 => "Aggressive",
            3 => "Monster 3",
            4 => "Monster 4",
            5 => "Monster 5",
            6 => "Shop",
            7 => "Inn",
            8 => "Reserved",
            9 => "Bank",
            10 => "Barber",
            11 => "Guild",
            12 => "Priest",
            13 => "Lawyer",
            14 => "Trainer",
            15 => "Quest",
            _ => "NPC",
        }
        .to_owned();
    }
    enum_variant(schema, record, "type").unwrap_or_else(|| "NPC".to_owned())
}

fn npc_details(
    project: &Project,
    schema: &Schema,
    record: &Record,
    key: &Key,
    lines: &mut Vec<String>,
) {
    let kind = npc_type_number(schema, record);
    lines.push(format!("Type: {}", npc_type_name(schema, record)));
    push_graphic_lines(project, schema, record, lines);
    if let Some(boss) = field_positive(schema, record, "boss") {
        lines.push(format!("Boss: {boss}"));
    }
    if let Some(child) = field_positive(schema, record, "child")
        && let Some(name) = record_name_by_id(project, "npcs", child)
    {
        lines.push(format!("Child: {name}"));
    }

    // Fightable NPC types (the schema's `combat` flag; vanilla types 1-5)
    // carry combat stats and drops (`docs/fields.md` §NPCs; 0.3.29K client NPC
    // memo K/Ctrl_memo.cpp:353-368).
    if project.npc_is_fightable(record) {
        let mut hp_parts = Vec::new();
        if let Some(hp) = field_positive(schema, record, "hp") {
            hp_parts.push(format!("{}: {hp}", schema_label(schema, "hp")));
        }
        if let Some(level) = field_positive(schema, record, "level") {
            hp_parts.push(format!("{}: {level}", schema_label(schema, "level")));
        }
        if !hp_parts.is_empty() {
            lines.push(hp_parts.join(" \u{00b7} "));
        }
        if let Some(range) = damage_range(schema, record, "min_damage", "max_damage") {
            lines.push(format!("Damage: {range}"));
        }
        let mut defence = Vec::new();
        for field in ["accuracy", "evade", "armor"] {
            if let Some(value) = field_positive(schema, record, field) {
                defence.push(format!("{}: {value}", schema_label(schema, field)));
            }
        }
        if !defence.is_empty() {
            lines.push(defence.join(" \u{00b7} "));
        }
        if let Some(exp) = field_positive(schema, record, "experience") {
            lines.push(format!("{}: {exp}", schema_label(schema, "experience")));
        }
        if let Some(respawn) = npc_respawn(project, key) {
            lines.push(format!("Respawn: {respawn}s"));
        }
        if let Some(drops) = npc_drops_summary(project, key) {
            lines.push(drops);
        }
        return;
    }

    match kind {
        Some(6) => match behavior_ref(project, schema, record) {
            Some(shop) => {
                lines.push(format!("Shop: {}", shop.name));
                if let Some(shop_key) = shop.key {
                    let trades = record_list_len(project, &shop.table, &shop_key, "trades");
                    let crafts = record_list_len(project, &shop.table, &shop_key, "crafts");
                    lines.push(format!("Trades: {trades} \u{00b7} Crafts: {crafts}"));
                }
            }
            None => lines.push("Shop: (none)".to_owned()),
        },
        Some(7) => match behavior_ref(project, schema, record) {
            Some(inn) => lines.push(format!("Inn: {}", inn.name)),
            None => lines.push("Inn: (none)".to_owned()),
        },
        Some(14) => match behavior_ref(project, schema, record) {
            Some(master) => {
                lines.push(format!("Skill master: {}", master.name));
                if let Some(master_key) = master.key {
                    let spells = record_list_len(project, &master.table, &master_key, "skills");
                    lines.push(format!("Spells: {spells}"));
                }
            }
            None => lines.push("Skill master: (none)".to_owned()),
        },
        Some(15) => match behavior_ref(project, schema, record) {
            Some(quest) => lines.push(format!("Quest: {}", quest.name)),
            None => lines.push("Quest: (none)".to_owned()),
        },
        // Bank/Barber/Guild/Priest/Lawyer/Friendly etc.: the Type line above
        // already shows their role, and no combat or drop fields apply.
        _ => {}
    }
}

fn npc_respawn(project: &Project, npc_key: &Key) -> Option<i64> {
    let mut respawn: Option<i64> = None;
    for map in project.maps.values() {
        for spawn in &map.npcs {
            let RefValue::Key(key) = &spawn.npc else {
                continue;
            };
            if key != npc_key || spawn.spawn_time <= 0 {
                continue;
            }
            respawn = Some(match respawn {
                Some(current) => current.min(i64::from(spawn.spawn_time)),
                None => i64::from(spawn.spawn_time),
            });
        }
    }
    respawn
}

fn npc_drops_summary(project: &Project, npc_key: &Key) -> Option<String> {
    let mut rows: Vec<(Option<Key>, u32)> = Vec::new();
    if let Some(records) = project
        .attached
        .get("drops")
        .and_then(|map| map.get(npc_key))
    {
        for record in records {
            let Some(Value::List(list)) = record.get("drops") else {
                continue;
            };
            for row in list {
                let Value::Struct(fields) = row else {
                    continue;
                };
                let rate = match fields.get("rate") {
                    Some(Value::Int(value)) if *value > 0 => u32::try_from(*value).unwrap_or(0),
                    _ => 0,
                };
                let item = fields
                    .get("item_id")
                    .and_then(|value| ref_key(project, "items", value));
                rows.push((item, rate));
            }
        }
    }
    if rows.is_empty() {
        return None;
    }
    let rates: Vec<u32> = rows.iter().map(|(_, rate)| *rate).collect();
    let effective = effective_drop_rates(&rates);
    let mut top: Option<(usize, u32)> = None;
    for (index, chance) in effective.iter().copied().enumerate() {
        if chance > 0 && top.is_none_or(|(_, best)| chance > best) {
            top = Some((index, chance));
        }
    }
    let mut text = format!("Drops: {}", rows.len());
    if let Some((index, chance)) = top
        && let Some(item_key) = &rows[index].0
    {
        let name = display_name(project, "items", item_key);
        text.push_str(&format!(" ({name} {})", format_chance(chance)));
    }
    Some(text)
}

// ---------------------------------------------------------------------------
// Spells
// ---------------------------------------------------------------------------

fn spell_type_number(schema: &Schema, record: &Record) -> Option<i64> {
    enum_number(schema, record, "type").or_else(|| {
        let variant = enum_variant(schema, record, "type")?;
        Some(match variant.as_str() {
            "Heal" => 0,
            "Attack" => 1,
            "Bard" => 2,
            "Discover" => 3,
            _ => return None,
        })
    })
}

fn spell_type_name(schema: &Schema, record: &Record) -> String {
    if let Some(number) = spell_type_number(schema, record) {
        return match number {
            0 => "Heal",
            1 => "Attack",
            2 => "Bard",
            3 => "Discover",
            _ => "Spell",
        }
        .to_owned();
    }
    enum_variant(schema, record, "type").unwrap_or_else(|| "Spell".to_owned())
}

fn spell_details(project: &Project, schema: &Schema, record: &Record, lines: &mut Vec<String>) {
    let kind = spell_type_number(schema, record);
    lines.push(format!("Type: {}", spell_type_name(schema, record)));
    push_graphic_lines(project, schema, record, lines);
    if let Some(target_type) = enum_variant(schema, record, "target_type") {
        let mut text = format!("Target: {target_type}");
        if let Some(restrict) = enum_variant(schema, record, "target_restrict")
            && restrict != "Npc"
        {
            text.push_str(&format!(" ({restrict})"));
        }
        lines.push(text);
    }

    match kind {
        Some(0) => {
            // Heal spell: HP healed and TP cost only, never damage.
            let mut heals = Vec::new();
            if let Some(hp) = field_positive(schema, record, "hp_heal") {
                heals.push(format!("{hp} HP"));
            }
            if let Some(tp) = field_positive(schema, record, "tp_heal") {
                heals.push(format!("{tp} TP"));
            }
            if let Some(sp) = field_positive(schema, record, "sp_heal") {
                heals.push(format!("{sp} SP"));
            }
            if !heals.is_empty() {
                lines.push(format!("Heals: {}", heals.join(", ")));
            }
        }
        Some(1) => {
            // Attack spell: damage, accuracy, target type and TP cost,
            // never healing. Elemental damage follows K/Ctrl_tooltip.cpp:520-535.
            if let Some(range) = damage_range(schema, record, "min_damage", "max_damage") {
                lines.push(format!("Damage: {range}"));
            }
            if let Some(accuracy) = field_positive(schema, record, "accuracy") {
                lines.push(format!("{}: {accuracy}", schema_label(schema, "accuracy")));
            }
            let element = enum_variant(schema, record, "element").filter(|value| value != "None");
            let power = field_positive(schema, record, "element_power");
            if let Some(element) = element {
                let text = match power {
                    Some(power) => format!("{element} {power}"),
                    None => element,
                };
                lines.push(format!("Element: {text}"));
            }
        }
        Some(2) => {
            // The 0.3.x spell schema has no instrument column: the 0.3.29K
            // client's bard window plays the held weapon when it is instrument
            // graphic 49 or 50 (../eo-verity/client/game-0.3.29k/Ctrl_musician.cpp:63-74).
            lines.push("Instrument: held weapon (49/50)".to_owned());
        }
        _ => {}
    }

    if let Some(tp_cost) = field_positive(schema, record, "tp_cost") {
        lines.push(format!("{}: {tp_cost}", schema_label(schema, "tp_cost")));
    }
    if let Some(sp_cost) = field_positive(schema, record, "sp_cost") {
        lines.push(format!("{}: {sp_cost}", schema_label(schema, "sp_cost")));
    }
    if let Some(cast_time) = field_positive(schema, record, "cast_time") {
        lines.push(format!(
            "{}: {cast_time}",
            schema_label(schema, "cast_time")
        ));
    }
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
    use eostudio_core::project::Project;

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
        assert!(text.contains("Slot: Weapon"), "{text}");
        assert!(text.contains("Damage: 5-12"), "{text}");
        assert!(text.contains("Accuracy: 18"), "{text}");
        assert!(text.contains("Range: Ranged"), "{text}");
        assert!(text.contains("Level"), "{text}");
        assert!(text.contains("Archer"), "{text}");
        assert!(text.contains("STR 20"), "{text}");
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
        assert!(text.contains("Restores: 50 HP, 10 TP"), "{text}");
        assert!(!text.contains("Damage"), "{text}");
        assert!(!text.contains("Armor"), "{text}");
        assert!(!text.contains("Requirements"), "{text}");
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
        let map = eostudio_core::map::ProjectMap {
            header: eostudio_core::map::MapHeader {
                rid: [0, 0],
                name: "Cave".to_owned(),
                map_type: 0,
                timed_effect: 0,
                music_id: 0,
                music_control: 0,
                ambient_sound_id: 0,
                width: 20,
                height: 20,
                fill_tile: 0,
                map_available: true,
                can_scroll: true,
                relog_x: 0,
                relog_y: 0,
                reserved_header_byte: 0,
            },
            npcs: vec![eostudio_core::map::MapSpawn {
                x: 5,
                y: 5,
                npc: RefValue::Key(npc_key.clone()),
                spawn_type: 0,
                spawn_time: 60,
                amount: 1,
            }],
            legacy_door_keys: Vec::new(),
            items: Vec::new(),
            tile_spec_rows: Vec::new(),
            warp_rows: Vec::new(),
            graphic_layers: std::array::from_fn(|_| eostudio_core::map::MapGraphicLayer {
                rows: Vec::new(),
            }),
            signs: Vec::new(),
        };
        project.insert_map(map_key, map);

        let text = record_tooltip(&project, None, "npcs", &npc_key);
        assert!(text.contains("Type: Aggressive"), "{text}");
        assert!(text.contains("Boss: 1"), "{text}");
        assert!(text.contains("HP: 120"), "{text}");
        assert!(text.contains("Damage: 4-8"), "{text}");
        assert!(text.contains("Accuracy: 50"), "{text}");
        assert!(text.contains("Evade: 10"), "{text}");
        assert!(text.contains("Armor: 5"), "{text}");
        assert!(text.contains("Experience: 60"), "{text}");
        assert!(text.contains("Respawn: 60s"), "{text}");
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
        assert!(text.contains("Heals: 100 HP"), "{text}");
        assert!(text.contains("TP cost: 10"), "{text}");
        assert!(text.contains("Cast time: 2"), "{text}");
        assert!(!text.contains("Damage"), "{text}");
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
        assert!(text.contains("Target: Normal"), "{text}");
        assert!(text.contains("Damage: 20-40"), "{text}");
        assert!(text.contains("Accuracy: 15"), "{text}");
        assert!(text.contains("TP cost: 15"), "{text}");
        assert!(text.contains("Element: Fire 25"), "{text}");
        assert!(!text.contains("Heals"), "{text}");
        assert!(!text.contains("HP"), "{text}");
    }
}
