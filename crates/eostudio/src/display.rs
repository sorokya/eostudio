//! Central user-facing display text.
//!
//! The UI shows names, labels and plain-language sentences, never raw record
//! keys, numeric ids or internal schema/enum names (DESIGN.md §4.2, D30). This
//! module is the single place that turns model data into that text: record,
//! map, quest and client-file display names; field and enum labels; Problems
//! categories, locations and messages; Find captions and tooltips; recent
//! project captions; and build-target labels.

use eostudio_core::keys::Key;
use eostudio_core::project::{Project, ServerSchema, TargetFormat};
use eostudio_core::record::{RefValue, Value};
use eostudio_core::schema::{
    EntityLayerDef, EnumAttrValue, Field, FieldRef, FieldType, Role, Schema, Stat, StringEncoding,
};
use eostudio_core::schema_update::{SchemaUpdateItem, SchemaUpdateOp};
use eostudio_core::search::{SearchLocation, SearchMatch};
use eostudio_core::validate::{
    BEHAVIOR_TARGET_MISSING, BROKEN_FILE, CHEST_OFF_MAP, COORD_OFF_MAP, DANGLING_REF,
    ENTITY_REQUIRES, HELP_BROKEN_LINK, HELP_ENCODING, HELP_UNKNOWN_TAG, LEVEL_ABOVE_CAP,
    LINKABLE_NUMBERS, LIST_SIZE, Location, MERGE_CONFLICT, MISSING_GRAPHIC,
    MISSING_GRAPHICS_LIBRARY, MISSING_REF, ORPHAN_ATTACHED, Problem, SIGN_OFF_MAP, SPAWN_OFF_MAP,
    STALE_LAYERS, STRING_ENCODING, TILE_OFF_MAP, UNKNOWN_ENUM_VALUE, UNREACHABLE_DROP,
    UNREADABLE_REF, VALUE_OUT_OF_BOUNDS, VALUE_OUT_OF_RANGE, WARP_OFF_MAP, WARP_TARGET_BLOCKED,
    WARP_TARGET_OFF_MAP, WORD_FILTER_DELIMITER,
};
use eostudio_formats::loss::{LossAction, LossEntry};

// ---------------------------------------------------------------------------
// Names
// ---------------------------------------------------------------------------

/// Display name of a map, falling back to `Unnamed map N` for an empty name.
pub fn map_name(project: &Project, key: &Key) -> String {
    project
        .map_documents
        .get(key)
        .and_then(|map| {
            let schema = project.map_schema()?;
            Some(eostudio_core::map_model::map_display_name(key, map, schema))
        })
        .unwrap_or_else(|| eostudio_core::keys::plain_map_name(key))
}

/// Short plain disambiguator for a map whose display name is shared by another
/// map: the key's numeric suffix (`aeven_11` -> `11`), else its locked map
/// number, else the key itself.
pub fn map_disambiguator(project: &Project, key: &Key) -> String {
    let raw = key.as_str();
    if let Some((_, digits)) = raw.rsplit_once('_')
        && !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        let trimmed = digits.trim_start_matches('0');
        return if trimmed.is_empty() {
            "0".to_owned()
        } else {
            trimmed.to_owned()
        };
    }
    if let Some(id) = project.lock.table("maps").and_then(|lock| lock.id_of(key)) {
        return id.to_string();
    }
    raw.to_owned()
}

/// One project item whose display name may collide with another item's name.
/// Used by the Project tree, Search and the reference picker to describe what
/// actually differs between same-named rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DuplicateItem {
    Record { table: String, key: Key },
    Map(Key),
    Quest(Key),
    Other,
}

#[derive(Debug, Default)]
struct DuplicateFacts {
    /// Ordered readable attributes that may tell same-named items apart.
    attributes: Vec<(String, String)>,
}

impl DuplicateFacts {
    fn attribute(&self, key: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find_map(|(name, value)| (name == key).then_some(value.as_str()))
    }
}

/// Details for rows that share a display name. Returns one string per item:
/// the differing schema fields in words, separated by commas, else numbering
/// like `"1 of 2"` when nothing else distinguishes them. When two items still
/// have the same readable details they are numbered too.
pub fn duplicate_details(project: &Project, items: &[DuplicateItem]) -> Vec<String> {
    let len = items.len();
    if len <= 1 {
        return vec![String::new(); len];
    }
    let facts: Vec<DuplicateFacts> = items
        .iter()
        .map(|item| duplicate_facts(project, item))
        .collect();
    let mut keys: Vec<String> = Vec::new();
    for fact in &facts {
        for (key, _) in &fact.attributes {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
    }
    let mut varying: Vec<String> = keys
        .into_iter()
        .filter(|key| {
            let values: Vec<Option<&str>> = facts.iter().map(|fact| fact.attribute(key)).collect();
            values.iter().all(Option::is_some) && values.windows(2).any(|pair| pair[0] != pair[1])
        })
        .collect();
    // Same-sized maps fall back to their number; different-sized maps show
    // only the size (the number would repeat the plus sign).
    if varying.iter().any(|key| key == "map") {
        varying.retain(|key| key != "number");
    }
    varying.truncate(3);
    let mut details: Vec<String> = facts
        .iter()
        .map(|fact| {
            varying
                .iter()
                .filter_map(|key| fact.attribute(key))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .collect();
    if varying.is_empty() {
        return (1..=len).map(|index| format!("{index} of {len}")).collect();
    }
    // Number rows whose differing attributes still coincide, and any item
    // that had no comparable attribute at all.
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for detail in &details {
        *counts.entry(detail.clone()).or_default() += 1;
    }
    for (index, detail) in details.iter_mut().enumerate() {
        let duplicate = detail.is_empty() || counts.get(detail).copied().unwrap_or(0) > 1;
        if duplicate {
            if detail.is_empty() {
                *detail = format!("{} of {len}", index + 1);
            } else {
                detail.push_str(&format!(" \u{00b7} {} of {len}", index + 1));
            }
        }
    }
    details
}

/// The [`DuplicateItem`] describing a record in `table`.
pub fn duplicate_item(table: &str, key: &Key) -> DuplicateItem {
    match table {
        "maps" => DuplicateItem::Map(key.clone()),
        "quests" => DuplicateItem::Quest(key.clone()),
        _ => DuplicateItem::Record {
            table: table.to_owned(),
            key: key.clone(),
        },
    }
}

/// The differing detail for one record among all records in `table` that share its
/// display name, or `None` when its name is unique. Used by pickers, completion, the
/// quest side panel and hover cards so equal names say what differs.
pub fn duplicate_detail_for(project: &Project, table: &str, key: &Key) -> Option<String> {
    let exists = match table {
        "maps" => project.map_documents.contains_key(key),
        "quests" => project.quests.contains_key(key),
        _ => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
    };
    if !exists {
        return None;
    }
    let name = record_name(project, table, key).to_lowercase();
    let keys: Vec<Key> = match table {
        "maps" => project
            .map_documents
            .keys()
            .filter(|candidate| record_name(project, table, candidate).to_lowercase() == name)
            .cloned()
            .collect(),
        "quests" => project
            .quests
            .keys()
            .filter(|candidate| record_name(project, table, candidate).to_lowercase() == name)
            .cloned()
            .collect(),
        _ => project
            .tables
            .get(table)
            .map(|records| {
                records
                    .keys()
                    .filter(|candidate| {
                        record_name(project, table, candidate).to_lowercase() == name
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default(),
    };
    if keys.len() < 2 {
        return None;
    }
    let items: Vec<DuplicateItem> = keys.iter().map(|k| duplicate_item(table, k)).collect();
    let details = duplicate_details(project, &items);
    let index = keys.iter().position(|candidate| candidate == key)?;
    details
        .get(index)
        .filter(|detail| !detail.is_empty())
        .cloned()
}

fn duplicate_facts(project: &Project, item: &DuplicateItem) -> DuplicateFacts {
    match item {
        DuplicateItem::Record { table, key } => record_duplicate_facts(project, table, key),
        DuplicateItem::Map(key) => {
            let mut facts = DuplicateFacts::default();
            if let (Some(schema), Some(map)) =
                (project.map_schema(), project.map_documents.get(key))
            {
                let (width, height) = eostudio_core::map_model::map_tile_size(map, schema);
                facts
                    .attributes
                    .push(("map".to_owned(), format!("{width} \u{00d7} {height}")));
            }
            facts
                .attributes
                .push(("number".to_owned(), map_disambiguator(project, key)));
            facts
        }
        DuplicateItem::Quest(key) => {
            let mut facts = DuplicateFacts::default();
            if let Some(source) = project.quests.get(key) {
                let dialect = eostudio_core::quest::language_dialect(source.dialect);
                let parsed = eostudio_quest::parse(&source.text, dialect);
                let states = parsed.ast.states.len();
                facts.attributes.push((
                    "states".to_owned(),
                    format!("{states} state{}", if states == 1 { "" } else { "s" }),
                ));
            }
            facts
        }
        DuplicateItem::Other => DuplicateFacts::default(),
    }
}

fn record_duplicate_facts(project: &Project, table: &str, key: &Key) -> DuplicateFacts {
    let mut facts = DuplicateFacts::default();
    let Some(schema) = project.schema(table) else {
        return facts;
    };
    let Some(record) = project.tables.get(table).and_then(|rows| rows.get(key)) else {
        return facts;
    };
    for field in &schema.fields {
        if field.reserved || field.role(&Role::Name) || !field.applies_to(record) {
            continue;
        }
        let presentation = field.presentation_for(record);
        if presentation.reference.is_some() {
            continue;
        }
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        if matches!(field.ty, FieldType::List { .. } | FieldType::Struct(_)) {
            continue;
        }
        if is_empty_duplicate_value(value) {
            continue;
        }
        let is_type = presentation
            .roles
            .iter()
            .any(|role| matches!(role, Role::ItemType | Role::NpcType));
        let is_level = presentation
            .roles
            .iter()
            .any(|role| matches!(role, Role::LevelRequirement))
            || presentation.unit.as_deref() == Some("level");
        let display = if is_type {
            field_display_value(schema, field, value).unwrap_or_default()
        } else if is_level && let Value::Int(level) = value {
            format!("Level {level}")
        } else {
            match field_display_value(schema, field, value) {
                Some(value) => format!("{} {value}", field_label(field)),
                None => continue,
            }
        };
        if display.is_empty() {
            continue;
        }
        facts.attributes.push((field.name.clone(), display));
    }
    facts
}

/// Plain message when a polymorphic reference field has no destination record
/// for the record's current type (no raw table, field or key names).
pub fn no_reference_target_message(
    project: &Project,
    target: &eostudio_core::edit::RecordRef,
    path: &eostudio_core::edit::FieldPath,
) -> String {
    let field = eostudio_core::edit::type_at(project, target, path)
        .ok()
        .and_then(|info| info.reference)
        .map(field_label)
        .unwrap_or_else(|| field_path_label(project.schema(&target.table), path.as_str()));
    let record = record_name(project, &target.table, &target.key);
    format!("No linked record for {field} of {record}.")
}

/// Short readable details for a record picker row, derived from schema roles:
/// the type, level or price that helps tell same-named records apart. Never a
/// raw key; rows without such fields have no detail.
pub fn record_picker_detail(project: &Project, table: &str, key: &Key) -> Option<String> {
    match table {
        "maps" | "quests" => return None,
        _ => {}
    }
    let schema = project.schema(table)?;
    let record = project.tables.get(table)?.get(key)?;
    let mut parts: Vec<String> = Vec::new();
    for field in &schema.fields {
        if field.reserved || !field.applies_to(record) {
            continue;
        }
        let roles = field.roles_for(record);
        let is_type = roles
            .iter()
            .any(|role| matches!(role, Role::ItemType | Role::NpcType));
        let is_level = roles
            .iter()
            .any(|role| matches!(role, Role::LevelRequirement))
            || field
                .presentation_for(record)
                .unit
                .as_deref()
                .is_some_and(|unit| unit.eq_ignore_ascii_case("level"));
        let is_price = roles.iter().any(|role| matches!(role, Role::Price));
        if !is_type && !is_level && !is_price {
            continue;
        }
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let text = if is_type {
            field_display_value(schema, field, value).unwrap_or_default()
        } else if let Value::Int(number) = value {
            if *number == 0 {
                continue;
            }
            if is_level {
                format!("Level {number}")
            } else {
                let unit = field
                    .presentation_for(record)
                    .unit
                    .unwrap_or_else(|| field.hints.unit.clone().unwrap_or_default());
                if unit.is_empty() {
                    number.to_string()
                } else {
                    format!("{number} {unit}")
                }
            }
        } else {
            field_display_value(schema, field, value).unwrap_or_default()
        };
        if !text.is_empty() && !parts.iter().any(|part| part == &text) {
            parts.push(text);
        }
    }
    (!parts.is_empty()).then(|| parts.join(" \u{00b7} "))
}

fn is_empty_duplicate_value(value: &Value) -> bool {
    match value {
        Value::Int(0) => true,
        Value::Str(text) => text.trim().is_empty(),
        Value::Bool(false) => true,
        Value::Ref(RefValue::None) => true,
        Value::Enum(variant) => variant.is_empty(),
        Value::List(items) => items.is_empty(),
        Value::Struct(record) => record.is_empty(),
        _ => false,
    }
}

fn field_display_value(schema: &Schema, field: &Field, value: &Value) -> Option<String> {
    if let Some(label) = field_enum_label(schema, field, value) {
        return Some(label);
    }
    match value {
        Value::Str(text) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        Value::Int(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(if *flag { "yes" } else { "no" }.to_owned()),
        _ => None,
    }
}

/// Formats a non-negative count with comma thousands separators (`5091` ->
/// `5,091`), used in report lists and confirmation dialogs.
pub fn grouped_number(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    let lead = digits.len() % 3;
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (index + 3 - lead).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Display name of a quest: metadata title, then source `questname`, then a
/// plain fallback name.
pub fn quest_name(project: &Project, key: &Key) -> String {
    if let Some(meta) = project.quest_meta.get(key) {
        let title = meta.title.trim();
        if !title.is_empty() {
            return title.to_owned();
        }
    }
    if let Some(source) = project.quests.get(key)
        && let Some(name) = quest_name_from_source(&source.text)
    {
        return name;
    }
    eostudio_core::keys::plain_record_name("quests", key)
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

/// Display name of a record. Maps and quests resolve their special models;
/// other tables use their schema name field, then a plain fallback (never the
/// raw auto key).
pub fn record_name(project: &Project, table: &str, key: &Key) -> String {
    match table {
        "maps" => map_name(project, key),
        "quests" => quest_name(project, key),
        "arenas" => arena_name(project, key)
            .unwrap_or_else(|| eostudio_core::edit::record_display_name(project, table, key)),
        _ => eostudio_core::edit::record_display_name(project, table, key),
    }
}

/// An arena's display name is its map's name, exactly.
fn arena_name(project: &Project, key: &Key) -> Option<String> {
    let schema = project.schema("arenas")?;
    let map_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::ArenaMap))?;
    let record = project.tables.get("arenas")?.get(key)?;
    match record.get(&map_field.name) {
        Some(Value::Ref(RefValue::Key(map_key))) => Some(map_name(project, map_key)),
        Some(Value::Ref(RefValue::Dangling(id))) => project
            .lock
            .table("maps")
            .and_then(|lock| lock.key_of(*id))
            .map(|map_key| map_name(project, map_key)),
        _ => None,
    }
}

/// Sorted labels for a record picker, with same-named records told apart by
/// the schema fields whose values differ in words, and numbered `(1 of 2)`
/// when nothing readable differs. Never shows a raw record key.
pub fn record_choice_labels(project: &Project, table: &str, keys: &[Key]) -> Vec<(Key, String)> {
    let mut rows: Vec<(Key, String)> = keys
        .iter()
        .map(|key| (key.clone(), record_name(project, table, key)))
        .collect();
    rows.sort_by(|left, right| {
        left.1
            .to_lowercase()
            .cmp(&right.1.to_lowercase())
            .then_with(|| left.0.as_str().cmp(right.0.as_str()))
    });
    let mut out = Vec::with_capacity(rows.len());
    let mut start = 0;
    while start < rows.len() {
        let mut end = start + 1;
        while end < rows.len() && rows[end].1.eq_ignore_ascii_case(&rows[start].1) {
            end += 1;
        }
        if end - start == 1 {
            out.push(rows[start].clone());
        } else {
            let group = &rows[start..end];
            let count = group.len();
            let items: Vec<DuplicateItem> = group
                .iter()
                .map(|(key, _)| duplicate_item_for_table(table, key))
                .collect();
            let details = duplicate_details(project, &items);
            for (index, (key, name)) in group.iter().enumerate() {
                let ordinal = index + 1;
                let detail = details.get(index).cloned().unwrap_or_default();
                let plain_ordinal = format!("{ordinal} of {count}");
                let label = if detail == plain_ordinal || detail.is_empty() {
                    format!("{name} ({plain_ordinal})")
                } else {
                    let suffix = format!(" \u{00b7} {plain_ordinal}");
                    let base = detail.strip_suffix(&suffix).unwrap_or(&detail);
                    format!("{name} ({plain_ordinal}) \u{2014} {base}")
                };
                out.push((key.clone(), label));
            }
        }
        start = end;
    }
    out
}

fn duplicate_item_for_table(table: &str, key: &Key) -> DuplicateItem {
    match table {
        "maps" => DuplicateItem::Map(key.clone()),
        "quests" => DuplicateItem::Quest(key.clone()),
        _ => DuplicateItem::Record {
            table: table.to_owned(),
            key: key.clone(),
        },
    }
}

/// Name used in a Compare header, tab title and `Only in ...` status. Two
/// records with the same display name carry the same differing detail as the
/// record pickers (`duplicate_detail_for` / `assign_duplicate_details`), after
/// an em dash, so every side is told apart.
pub fn compare_side_name(project: &Project, table: &str, key: &Key) -> String {
    let name = record_name(project, table, key);
    match duplicate_detail_for(project, table, key) {
        Some(detail) => format!("{name} \u{2014} {detail}"),
        None => name,
    }
}

/// Display name when a project is available, otherwise a plain fallback from
/// the table/key (still never the raw key when it looks automatic).
pub fn record_name_opt(project: Option<&Project>, table: &str, key: &Key) -> String {
    match project {
        Some(project) => record_name(project, table, key),
        None => match table {
            "maps" => eostudio_core::keys::plain_map_name(key),
            _ => eostudio_core::keys::plain_record_name(table, key),
        },
    }
}

/// Plain noun phrase naming one graphics entry's role, without its number
/// (`NPC graphic`, `item graphic`, `equipment graphic`, ...). Used for the
/// fallback caption in the Graphics library grid and the sheet editor title.
fn gfx_entry_noun(file: &str) -> String {
    match eostudio_core::gfx_lib::library_number(file) {
        Some(1) => "Menu interface graphic".to_owned(),
        Some(2) => "Game interface graphic".to_owned(),
        Some(3) => "Map tile".to_owned(),
        Some(4) => "Map object".to_owned(),
        Some(5) => "Map mask".to_owned(),
        Some(6) => "Map wall".to_owned(),
        Some(7) => "Map top".to_owned(),
        Some(8) => "Skin".to_owned(),
        Some(9) => "Male hair style".to_owned(),
        Some(10) => "Female hair style".to_owned(),
        Some(11) => "Male boots".to_owned(),
        Some(12) => "Female boots".to_owned(),
        Some(13) => "Male armor".to_owned(),
        Some(14) => "Female armor".to_owned(),
        Some(15) => "Male hat".to_owned(),
        Some(16) => "Female hat".to_owned(),
        Some(17) => "Male weapon".to_owned(),
        Some(18) => "Female weapon".to_owned(),
        Some(19) => "Male shield".to_owned(),
        Some(20) => "Female shield".to_owned(),
        Some(21) => "NPC graphic".to_owned(),
        Some(22) => "Map shadow".to_owned(),
        Some(23) => "Item graphic".to_owned(),
        Some(24) => "Spell effect".to_owned(),
        Some(25) => "Spell icon".to_owned(),
        Some(26) => "Visual document".to_owned(),
        _ => format!(
            "{} graphic",
            eostudio_core::gfx_lib::library_name_or_file(file)
        ),
    }
}

/// What a record uses one graphics entry as, in the middle of a sheet title
/// (`Goat — NPC graphic`, `Ablo Staff — equipment graphic`).
fn gfx_usage_noun(file: &str) -> &'static str {
    match eostudio_core::gfx_lib::library_number(file) {
        Some(1 | 2) => "interface graphic",
        Some(3) => "map tile",
        Some(4) => "map object",
        Some(5) => "map mask",
        Some(6) => "map wall",
        Some(7) => "map top",
        Some(8) => "skin",
        Some(9 | 10) => "hair style",
        Some(11..=20) => "equipment graphic",
        Some(21) => "NPC graphic",
        Some(22) => "map shadow",
        Some(23) => "item graphic",
        Some(24) => "spell effect",
        Some(25) => "spell icon",
        Some(26) => "visual document",
        _ => "graphic",
    }
}

/// The caption the Graphics library grid shows for one entry when no record
/// name is involved: `Skin 0`, `NPC graphic 1`, `Spell icon 5`, ...
pub fn gfx_entry_caption(file: &str, entry_id: u32) -> String {
    format!("{} {entry_id}", gfx_entry_noun(file))
}

/// Every record/map using one graphics entry, in the same order the Graphics
/// library's Used by list shows (records by table and key, maps by name).
fn gfx_sheet_usages(project: &Project, file: &str, entry_id: u32) -> Vec<crate::gfx_doc::GfxUsage> {
    let mut usages = crate::gfx_doc::records_using(project, file, entry_id);
    if eostudio_core::gfx_usage::is_map_library(project, file) {
        let index = eostudio_core::gfx_usage::MapUsageIndex::build(project);
        for usage in index.usage(file, entry_id) {
            usages.push(crate::gfx_doc::GfxUsage {
                table: "maps".to_owned(),
                key: usage.map.clone(),
                name: usage.name.clone(),
                position: Some((usage.x, usage.y)),
            });
        }
    }
    usages.sort_by(|left, right| {
        left.table
            .cmp(&right.table)
            .then_with(|| left.key.as_str().cmp(right.key.as_str()))
            .then_with(|| left.position.cmp(&right.position))
    });
    usages
}

/// Plain title of a sheet (frame grid) entry: the first record using it and
/// what it is (`Goat — NPC graphic`, `Ablo Staff — equipment graphic`,
/// `Fierce Rat and 2 more — NPC graphic`), else the Graphics library caption
/// (`NPC graphic 1`). Never includes a `#id` raw id; file and resource ids
/// live in tooltips.
pub fn gfx_sheet_title(project: Option<&Project>, file: &str, entry_id: u32) -> String {
    let Some(project) = project else {
        return gfx_entry_caption(file, entry_id);
    };
    let usages = gfx_sheet_usages(project, file, entry_id);
    let Some(first) = usages.first() else {
        return gfx_entry_caption(file, entry_id);
    };
    let subject = match usages.len() {
        1 => first.name.clone(),
        count => format!("{} and {} more", first.name, count - 1),
    };
    format!("{subject} \u{2014} {}", gfx_usage_noun(file))
}

/// The plain subject name of a graphic, as the tree and record lists show it
/// (`Goat`, `Fierce Rat and 2 more`), falling back to the graphics caption
/// (`NPC graphic 1`). Never includes raw ids or file names.
pub fn gfx_subject_title(project: Option<&Project>, file: &str, entry_id: u32) -> String {
    let Some(project) = project else {
        return gfx_entry_caption(file, entry_id);
    };
    let usages = gfx_sheet_usages(project, file, entry_id);
    let Some(first) = usages.first() else {
        return gfx_entry_caption(file, entry_id);
    };
    match usages.len() {
        1 => first.name.clone(),
        count => format!("{} and {} more", first.name, count - 1),
    }
}

/// Plain-language notice shown when saved paint layers no longer match a
/// graphic that changed outside Paint. Names the graphic as the tree does and
/// never includes raw ids or file names.
pub fn gfx_layers_stale_message(project: Option<&Project>, file: &str, entry_id: u32) -> String {
    let subject = gfx_subject_title(project, file, entry_id);
    format!(
        "The picture of {subject} was changed outside Paint, so its saved layers no longer fit. They will be removed when you save."
    )
}

/// Plain title of a paint canvas tab: the graphic's subject and "Paint"
/// (`Goat — Paint`, `NPC graphic 1 — Paint`). Never includes raw ids.
pub fn gfx_paint_title(project: Option<&Project>, file: &str, entry_id: u32) -> String {
    format!(
        "{} \u{2014} Paint",
        gfx_subject_title(project, file, entry_id)
    )
}

/// Plain humanised text for a key-like slug (`getting_started` -> `Getting
/// started`, `wooden_sword` -> `Wooden sword`).
pub fn humanize_slug(text: &str) -> String {
    let words = text.replace(['_', '-'], " ");
    let trimmed = words.trim();
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        None => text.to_owned(),
    }
}

/// Plain fallback title for an EDF file stem when the project has no
/// `schema/strings.toml`: never exposes the raw `dat001` file name.
fn plain_string_table_title(stem: &str) -> String {
    if let Some(digits) = stem.strip_prefix("dat")
        && !digits.is_empty()
        && digits.chars().all(|ch| ch.is_ascii_digit())
    {
        let number = digits.trim_start_matches('0');
        let number = if number.is_empty() { "0" } else { number };
        return format!("Client text {number}");
    }
    humanize_slug(stem)
}

/// Display name of an EDF string table from its file stem and the project's
/// `schema/strings.toml`. Falls back to a plain title without a schema.
pub fn edf_title_in(project: Option<&Project>, stem: &str) -> String {
    project
        .and_then(|project| project.string_schema.table(stem))
        .map(|table| table.title.clone())
        .unwrap_or_else(|| plain_string_table_title(stem))
}

/// Display name of an EDF string table from its file stem (legacy helper;
/// prefer [`edf_title_in`] with the open project).
pub fn edf_title(stem: &str) -> String {
    edf_title_in(None, stem)
}

/// Display name of an EHF help page from its file stem.
pub fn help_page_title(stem: &str) -> String {
    humanize_slug(stem)
}

/// Display name of a client data file (`strings/...`, a multilingual group
/// document key, or `help/...`), using the project's string schema when open.
pub fn client_file_title_in(project: Option<&Project>, file: &str) -> String {
    if let Some(rest) = file.strip_prefix("strings/")
        && let Some(stem) = rest.strip_suffix(".toml")
    {
        if let Some(project) = project {
            if let Some((group, _)) = project.string_schema.group_for_file(stem) {
                return group.title.clone();
            }
            if let Some(table) = project.string_schema.table(stem) {
                return table.title.clone();
            }
        }
        return edf_title(stem);
    }
    if let Some(rest) = file.strip_prefix("help/")
        && let Some(stem) = rest.strip_suffix(".txt")
    {
        return help_page_title(stem);
    }
    if let Some(stem) = file.strip_suffix(".toml") {
        return humanize_slug(stem.rsplit('/').next().unwrap_or(stem));
    }
    if let Some(stem) = file.strip_suffix(".txt") {
        return humanize_slug(stem.rsplit('/').next().unwrap_or(stem));
    }
    humanize_slug(file.rsplit('/').next().unwrap_or(file))
}

/// Display name of a client data file (`strings/...` or `help/...`).
pub fn client_file_title(file: &str) -> String {
    client_file_title_in(None, file)
}

/// Title of a project-relative path for history/diff panels.
pub fn repo_path_title(project: Option<&Project>, path: &str) -> String {
    let mapping = eostudio_git::map_path(path);
    if let Some(project) = project {
        match mapping.kind {
            eostudio_git::PathKind::Record => {
                if let (Some(table), Some(key)) = (mapping.table.as_deref(), mapping.record_key()) {
                    return record_name_opt(Some(project), table, &key);
                }
            }
            eostudio_git::PathKind::Map => {
                if let Some(key) = mapping.record_key() {
                    return map_name(project, &key);
                }
            }
            eostudio_git::PathKind::Quest | eostudio_git::PathKind::QuestMeta => {
                if let Some(key) = mapping.record_key() {
                    return quest_name(project, &key);
                }
            }
            eostudio_git::PathKind::Client => {
                if let Some(relative) = mapping.key.as_deref() {
                    return client_file_title_in(Some(project), relative);
                }
            }
            eostudio_git::PathKind::Schema => {
                if let Some(table) = mapping.table.as_deref() {
                    return format!("{} schema", table_title_in(Some(project), table));
                }
            }
            eostudio_git::PathKind::Manifest => {
                return project.manifest.name.clone();
            }
            eostudio_git::PathKind::Graphics => {
                if let Some(key) = mapping.key.as_deref()
                    && let Some((file, leaf)) = key.split_once('/')
                {
                    if let Some(layer_rest) = leaf.strip_prefix("layers/")
                        && let Some(entry) = layer_rest.split('/').next()
                        && let Ok(entry_id) = entry.parse::<u32>()
                    {
                        return gfx_sheet_title(Some(project), file, entry_id);
                    }
                    return key.to_owned();
                }
            }
            eostudio_git::PathKind::Passthrough => {
                if let Some(key) = mapping.key.as_deref() {
                    return key.to_owned();
                }
            }
            eostudio_git::PathKind::ClientTables => return "Client Drawing".to_owned(),
            eostudio_git::PathKind::Gui => {
                if let Some(key) = mapping.key.as_deref() {
                    if key == "theme.toml" {
                        return "Colors and Text Styles".to_owned();
                    }
                    if let Some(stem) = key
                        .strip_prefix("screens/")
                        .and_then(|rest| rest.strip_suffix(".toml"))
                    {
                        return project
                            .gui_data()
                            .screens
                            .get(stem)
                            .map(|screen| screen.name.clone())
                            .unwrap_or_else(|| humanize_slug(stem));
                    }
                }
                return "Interface".to_owned();
            }
            eostudio_git::PathKind::Lock
            | eostudio_git::PathKind::Formulas
            | eostudio_git::PathKind::Other => {}
        }
    }
    match mapping.kind {
        eostudio_git::PathKind::Record => {
            if let (Some(table), Some(key)) = (mapping.table.as_deref(), mapping.record_key()) {
                return eostudio_core::keys::plain_record_name(table, &key);
            }
        }
        eostudio_git::PathKind::Map => {
            if let Some(key) = mapping.record_key() {
                return eostudio_core::keys::plain_map_name(&key);
            }
        }
        eostudio_git::PathKind::Quest | eostudio_git::PathKind::QuestMeta => {
            if let Some(key) = mapping.record_key() {
                return eostudio_core::keys::plain_record_name("quests", &key);
            }
        }
        eostudio_git::PathKind::Client => {
            if let Some(relative) = mapping.key.as_deref() {
                return client_file_title(relative);
            }
        }
        eostudio_git::PathKind::Schema => {
            if let Some(table) = mapping.table.as_deref() {
                return format!("{} schema", table_title_in(project, table));
            }
        }
        _ => {}
    }
    mapping.key.unwrap_or(mapping.path)
}

/// Display name for a project file shown in the Changed on Disk dialog.
/// Uses the record/map/quest/client names and readable graphics captions; never
/// exposes raw keys or file paths.
pub fn changed_path_title(project: Option<&Project>, path: &str) -> String {
    let mapping = eostudio_git::map_path(path);
    match mapping.kind {
        eostudio_git::PathKind::Graphics => {
            if let Some(key) = mapping.key.as_deref()
                && let Some((file, leaf)) = key.split_once('/')
            {
                if leaf == "_meta.toml" {
                    return project
                        .map(|project| project.gfx_display_name(file))
                        .unwrap_or_else(|| gfx_entry_noun(file).to_owned());
                }
                if let Some(layer_rest) = leaf.strip_prefix("layers/")
                    && let Some(entry) = layer_rest.split('/').next()
                    && let Ok(entry_id) = entry.parse::<u32>()
                {
                    return gfx_sheet_title(project, file, entry_id);
                }
                if let Ok(resource) = leaf.parse::<u32>() {
                    let entry = eostudio_core::gfx_lib::entry_id_for_resource(file, resource);
                    if let Some(entry) = entry {
                        return gfx_sheet_title(project, file, entry);
                    }
                    return project
                        .map(|project| project.gfx_display_name(file))
                        .unwrap_or_else(|| gfx_entry_noun(file).to_owned());
                }
            }
            "Graphics".to_owned()
        }
        eostudio_git::PathKind::Lock => "Project IDs".to_owned(),
        eostudio_git::PathKind::Formulas => "Formulas".to_owned(),
        eostudio_git::PathKind::ClientTables => "Client Drawing".to_owned(),
        eostudio_git::PathKind::Gui => repo_path_title(project, path),
        _ => repo_path_title(project, path),
    }
}

/// Title-case a label (`normal` -> `Normal`, `If diff, once` -> `If Diff, Once`),
/// preserving all-uppercase acronyms such as `HP` and `NPC`, and turning
/// `Size2x3` into `2 × 3`.
/// The readable name of a GUI picture sprite: Title Case for every name, and
/// series numbered from 0 in the client data start at 1 for people.
fn raw_sprite_title(sprite: &eostudio_core::gui::SpriteDef) -> String {
    let raw = if sprite.name.trim().is_empty() {
        humanize_slug(&sprite.key)
    } else {
        sprite.name.clone()
    };
    title_case_label(raw.trim())
}

fn base_sprite_name(
    raw_title: &str,
    has_zero_names: &std::collections::BTreeSet<String>,
) -> String {
    let title = raw_title.trim_end();
    let digit_start = title
        .rfind(|ch: char| !ch.is_ascii_digit())
        .map_or(0, |index| index + 1);
    if digit_start < title.len()
        && digit_start > 0
        && title.as_bytes()[digit_start - 1] == b' '
        && let Ok(number) = title[digit_start..].parse::<u32>()
    {
        let prefix = &title[..digit_start];
        let zero_name = format!("{prefix}0").to_lowercase();
        if has_zero_names.contains(&zero_name) {
            return format!("{prefix}{}", number + 1);
        }
    }
    title.to_owned()
}

/// The readable picture name without duplicate-name disambiguation.
pub fn gui_sprite_name(data: &eostudio_core::gui::GuiData, key: &str) -> String {
    let Some(sprite) = data.sprites.get(key) else {
        return title_case_label(&key.replace(['-', '_', '.'], " "));
    };
    let has_zero_names: std::collections::BTreeSet<String> = data
        .sprites
        .values()
        .map(|other| raw_sprite_title(other).to_lowercase())
        .collect();
    base_sprite_name(&raw_sprite_title(sprite), &has_zero_names)
}

fn sprite_key_context(key: &str) -> String {
    let text = key.replace("--", " minus ").replace(['.', '-', '_'], " ");
    title_case_label(&text)
}

fn sprite_context_label(key: &str, duplicates: &[&str], multiple_sections: bool) -> String {
    let prefix = key.split('.').next().unwrap_or("");
    if multiple_sections {
        return title_case_label(&prefix.replace(['_', '-'], " "));
    }
    let rest = key.split_once('.').map_or(key, |(_, rest)| rest);
    let segments: Vec<&str> = rest.split(['-', '_']).collect();
    let others: Vec<Vec<&str>> = duplicates
        .iter()
        .map(|candidate| {
            candidate
                .split_once('.')
                .map_or(*candidate, |(_, rest)| rest)
                .split(['-', '_'])
                .collect()
        })
        .collect();
    let mut common = 0usize;
    while common < segments.len()
        && others.iter().all(|other| {
            other
                .get(common)
                .is_some_and(|segment| *segment == segments[common])
        })
    {
        common += 1;
    }
    let suffix = segments[common..].join(" ");
    if suffix.trim().is_empty() {
        title_case_label(&prefix.replace(['_', '-'], " "))
    } else {
        title_case_label(&suffix)
    }
}

/// All picture names in one pass, adding each duplicate's section or key
/// words so every choice in the picture picker is distinct.
pub fn gui_sprite_names(
    data: &eostudio_core::gui::GuiData,
) -> std::collections::BTreeMap<String, String> {
    let raw: Vec<(&String, String)> = data
        .sprites
        .iter()
        .map(|(key, sprite)| {
            let title = if sprite.name.trim().is_empty() {
                title_case_label(&humanize_slug(&sprite.key))
            } else {
                title_case_label(sprite.name.trim())
            };
            (key, title)
        })
        .collect();
    let has_zero_names: std::collections::BTreeSet<String> =
        raw.iter().map(|(_, title)| title.to_lowercase()).collect();
    let bases: Vec<(&String, String)> = raw
        .iter()
        .map(|(key, title)| (*key, base_sprite_name(title, &has_zero_names)))
        .collect();
    let mut groups: std::collections::BTreeMap<String, Vec<&str>> =
        std::collections::BTreeMap::new();
    for (key, base) in &bases {
        groups.entry(base.clone()).or_default().push(key.as_str());
    }
    let mut out = std::collections::BTreeMap::new();
    for (key, base) in bases {
        let duplicates = &groups[&base];
        if duplicates.len() <= 1 {
            out.insert(key.clone(), base);
            continue;
        }
        let prefixes: std::collections::BTreeSet<&str> = duplicates
            .iter()
            .filter_map(|candidate| candidate.split('.').next())
            .collect();
        let multiple_sections = prefixes.len() > 1;
        let candidate = format!(
            "{base} ({})",
            sprite_context_label(key, duplicates, multiple_sections)
        );
        let collisions = duplicates
            .iter()
            .filter(|other| {
                let label = format!(
                    "{base} ({})",
                    sprite_context_label(other, duplicates, multiple_sections)
                );
                label == candidate
            })
            .count();
        let name = if collisions > 1 {
            format!("{base} ({})", sprite_key_context(key))
        } else {
            candidate
        };
        out.insert(key.clone(), name);
    }
    out
}

pub fn title_case_label(text: &str) -> String {
    if let Some(size) = size_label(text) {
        return size;
    }
    let mut out = String::with_capacity(text.len());
    let mut start = 0usize;
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0usize;
    while index <= chars.len() {
        let boundary = index == chars.len()
            || !chars[index].is_alphanumeric()
            || !chars[start..index].is_empty()
                && !chars[start..index].iter().all(|c| c.is_alphanumeric());
        if boundary {
            if start < index {
                let word: String = chars[start..index].iter().collect();
                let is_acronym = word.chars().count() > 1
                    && word.chars().all(|c| !c.is_alphabetic() || c.is_uppercase());
                if is_acronym {
                    out.push_str(&word);
                } else {
                    let mut word_chars = word.chars();
                    if let Some(first) = word_chars.next() {
                        out.extend(first.to_uppercase());
                        for ch in word_chars {
                            out.extend(ch.to_lowercase());
                        }
                    }
                }
            }
            if index < chars.len() {
                out.push(chars[index]);
            }
            start = index + 1;
        }
        index += 1;
    }
    // Collapse an accidental duplicate of the same separator when a run of
    // non-alphanumeric characters crossed several boundary positions.
    out
}

fn size_label(text: &str) -> Option<String> {
    let rest = text.strip_prefix("Size")?;
    let (cols, rows) = rest.split_once('x')?;
    if !cols.is_empty()
        && !rows.is_empty()
        && cols.chars().all(|ch| ch.is_ascii_digit())
        && rows.chars().all(|ch| ch.is_ascii_digit())
    {
        Some(format!("{cols} \u{00d7} {rows}"))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Tables, fields, enums and layers
// ---------------------------------------------------------------------------

/// Title-case display title of a record table (`skill_masters` -> `Skill Masters`).
pub fn table_title(table: &str) -> String {
    table_title_in(None, table)
}

/// Table title using the project schema's `label` when present.
pub fn table_title_in(project: Option<&Project>, table: &str) -> String {
    if let Some(label) = project
        .and_then(|project| project.schema(table))
        .and_then(|schema| schema.label.as_deref())
        .map(str::trim)
        .filter(|label| !label.is_empty())
    {
        return label.to_owned();
    }
    match table {
        "items" => "Items".to_owned(),
        "npcs" => "NPCs".to_owned(),
        "spells" => "Spells".to_owned(),
        "classes" => "Classes".to_owned(),
        "shops" => "Shops".to_owned(),
        "inns" => "Inns".to_owned(),
        "skill_masters" => "Skill Masters".to_owned(),
        "drops" => "Drops".to_owned(),
        "talk" => "Talk".to_owned(),
        "maps" => "Maps".to_owned(),
        "quests" => "Quests".to_owned(),
        "client_strings" | "strings" => "Client Strings".to_owned(),
        "help" | "help_pages" => "Help Pages".to_owned(),
        "schemas" | "schema" => "Schemas".to_owned(),
        "graphics" | "gfx" => "Graphics".to_owned(),
        other => title_case_label(&other.replace('_', " ")),
    }
}

/// Title-case singular label for a table, used by "Add <record>" and "New <record>"
/// commands (`skill_masters` -> `Skill Master`, `npcs` -> `NPC`).
#[allow(dead_code)]
pub fn table_singular_title(table: &str) -> String {
    table_singular_title_in(None, table)
}

/// Singular table title using the project schema's `singular` when present.
pub fn table_singular_title_in(project: Option<&Project>, table: &str) -> String {
    if let Some(singular) = project
        .and_then(|project| project.schema(table))
        .and_then(|schema| schema.singular.as_deref())
        .map(str::trim)
        .filter(|singular| !singular.is_empty())
    {
        return singular.to_owned();
    }
    match table {
        "items" => "Item".to_owned(),
        "npcs" => "NPC".to_owned(),
        "spells" => "Spell".to_owned(),
        "classes" => "Class".to_owned(),
        "shops" => "Shop".to_owned(),
        "inns" => "Inn".to_owned(),
        "skill_masters" => "Skill Master".to_owned(),
        "drops" => "Drop".to_owned(),
        "talk" => "Talk Line".to_owned(),
        "maps" => "Map".to_owned(),
        "quests" => "Quest".to_owned(),
        "strings" | "client_strings" => "String Table".to_owned(),
        "help" | "help_pages" => "Help Page".to_owned(),
        other => title_case_label(&eostudio_core::keys::table_singular(other).replace('_', " ")),
    }
}

/// Singular noun for a table used in a sentence (`quests` -> `quest`).
pub fn table_singular_noun(table: &str) -> &'static str {
    match table {
        "items" => "item",
        "npcs" => "NPC",
        "spells" => "spell",
        "classes" => "class",
        "shops" => "shop",
        "inns" => "inn",
        "skill_masters" => "skill master",
        "drops" => "drop",
        "talk" => "talk line",
        "maps" => "map",
        "quests" => "quest",
        "client_strings" | "strings" => "string table",
        "help" | "help_pages" => "help page",
        "schemas" => "schema",
        other => {
            let _ = other;
            "record"
        }
    }
}

/// Singular noun for a table in a sentence, using the project's schema
/// `singular` name when present and never a raw table key.
pub fn table_singular_noun_in(project: Option<&Project>, table: &str) -> String {
    if let Some(singular) = project
        .and_then(|project| project.schema(table))
        .and_then(|schema| schema.singular.as_deref())
        .map(str::trim)
        .filter(|singular| !singular.is_empty())
    {
        return singular.to_lowercase();
    }
    match table {
        "items" | "npcs" | "spells" | "classes" | "shops" | "inns" | "skill_masters" | "drops"
        | "talk" | "maps" | "quests" | "client_strings" | "strings" | "help" | "help_pages"
        | "schemas" => table_singular_noun(table).to_owned(),
        other => eostudio_core::keys::table_singular(other).replace('_', " "),
    }
}

pub(crate) fn with_article(noun: &str) -> String {
    let lower = noun.to_lowercase();
    let vowel = matches!(lower.chars().next(), Some('a' | 'e' | 'i' | 'o' | 'u'))
        || lower.starts_with("npc")
        || lower.starts_with("mp");
    if vowel {
        format!("an {noun}")
    } else {
        format!("a {noun}")
    }
}

/// Label of a schema field (`hints.label`, else humanised field name).
pub fn field_label(field: &Field) -> String {
    field
        .hints
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| humanize_slug(&field.name))
}

/// Plain label for a field path (`name` -> `Name`,
/// `drops[0].item_id` -> `Drop Item`).
pub fn field_path_label(schema: Option<&Schema>, path: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut fields: Option<&[Field]> = schema.map(|schema| schema.fields.as_slice());
    for token in path.split('.') {
        if token.is_empty() {
            continue;
        }
        let (name, indexed) = match token.split_once('[') {
            Some((name, _)) => (name, true),
            None => (token, false),
        };
        let field = fields.and_then(|fields| fields.iter().find(|field| field.name == name));
        let mut label = match field {
            Some(field) => field_label(field),
            None => humanize_slug(name),
        };
        if indexed {
            if let Some(last) = parts.last_mut() {
                *last = singularize_label(last);
            }
            label = singularize_label(&label);
        }
        fields = match field.map(|field| &field.ty) {
            Some(FieldType::Struct(subfields)) => Some(subfields.as_slice()),
            Some(FieldType::List { item, .. }) => match item.as_ref() {
                FieldType::Struct(subfields) => Some(subfields.as_slice()),
                _ => None,
            },
            _ => None,
        };
        parts.push(label);
    }
    parts.join(" ")
}

/// Plain label for a field path that keeps list slot numbers
/// (`crafts[0].ingredients[2].item_id` -> `Craft 1 Ingredient 3`). Used where
/// repeated references need names that tell rows apart.
pub fn field_path_label_indexed(schema: Option<&Schema>, path: &str) -> String {
    enum Token {
        Field(String),
        Index(usize),
    }
    let mut tokens = Vec::new();
    let chars: Vec<char> = path.chars().collect();
    let mut index = 0usize;
    while index < chars.len() {
        match chars[index] {
            '.' => index += 1,
            '[' => {
                index += 1;
                let start = index;
                while index < chars.len() && chars[index] != ']' {
                    index += 1;
                }
                let number: String = chars[start..index].iter().collect();
                if index < chars.len() {
                    index += 1;
                }
                if let Ok(row) = number.parse::<usize>() {
                    tokens.push(Token::Index(row));
                }
            }
            _ => {
                let start = index;
                while index < chars.len() && !matches!(chars[index], '.' | '[') {
                    index += 1;
                }
                tokens.push(Token::Field(chars[start..index].iter().collect()));
            }
        }
    }
    let mut parts: Vec<String> = Vec::new();
    let mut fields: Option<&[Field]> = schema.map(|schema| schema.fields.as_slice());
    let mut current_type: Option<&FieldType> = None;
    for (token_index, token) in tokens.iter().enumerate() {
        match token {
            Token::Field(name) => {
                let last = token_index + 1 == tokens.len();
                let field = fields.and_then(|fields| fields.iter().find(|f| f.name == *name));
                if last && field.is_some_and(|field| field.reference.is_some()) && !parts.is_empty()
                {
                    break;
                }
                let label = match field {
                    Some(field) => {
                        current_type = Some(&field.ty);
                        fields = match &field.ty {
                            FieldType::Struct(subfields) => Some(subfields.as_slice()),
                            FieldType::List { .. } => None,
                            _ => None,
                        };
                        field_label(field)
                    }
                    None => {
                        current_type = None;
                        fields = None;
                        humanize_slug(name)
                    }
                };
                parts.push(label);
            }
            Token::Index(row) => {
                if let Some(last) = parts.last_mut() {
                    *last = format!("{} {}", singularize_label(last), row + 1);
                }
                let item = match current_type {
                    Some(FieldType::List { item, .. }) => Some(item.as_ref()),
                    _ => None,
                };
                current_type = item;
                fields = match item {
                    Some(FieldType::Struct(fields)) => Some(fields.as_slice()),
                    _ => None,
                };
            }
        }
    }
    parts.join(" ")
}

pub(crate) fn singularize_label(label: &str) -> String {
    if let Some(stem) = label.strip_suffix("ies") {
        return format!("{stem}y");
    }
    if label.ends_with("ches") || label.ends_with("shes") || label.ends_with("sses") {
        return label[..label.len() - 2].to_owned();
    }
    if let Some(stem) = label.strip_suffix('s')
        && !stem.is_empty()
        && !stem.ends_with('s')
    {
        return stem.to_owned();
    }
    label.to_owned()
}

/// All variants of a schema enum in definition order.
pub fn enum_variants(schema: &Schema, enum_name: &str) -> Vec<String> {
    schema
        .enum_def(enum_name)
        .map(|definition| definition.values.keys().cloned().collect())
        .unwrap_or_default()
}

/// User-facing label of one enum variant: the schema `label` attribute when
/// set (title-cased), else a humanised/title-cased variant name. `Size2x3`
/// renders as `2 × 3`.
pub fn enum_label(schema: &Schema, enum_name: &str, variant: &str) -> String {
    if let Some(label) = schema.enum_attr_str(enum_name, variant, "label") {
        return title_case_label(label);
    }
    title_case_label(&variant.replace('_', " "))
}

/// User-facing labels for a list of enum variants.
pub fn enum_display_labels(schema: &Schema, enum_name: &str, variants: &[String]) -> Vec<String> {
    variants
        .iter()
        .map(|variant| enum_label(schema, enum_name, variant))
        .collect()
}

/// Resolves a displayed enum label back to its stored variant name.
pub fn enum_variant_from_label(schema: &Schema, enum_name: &str, text: &str) -> Option<String> {
    let trimmed = text.trim();
    let variants = enum_variants(schema, enum_name);
    for variant in &variants {
        if variant == trimmed
            || enum_label(schema, enum_name, variant).eq_ignore_ascii_case(trimmed)
        {
            return Some(variant.clone());
        }
    }
    None
}

/// Display label for an enum field's stored value.
pub fn field_enum_label(schema: &Schema, field: &Field, value: &Value) -> Option<String> {
    let FieldType::Enum { name } = &field.ty else {
        return None;
    };
    match value {
        Value::Enum(variant) => Some(enum_label(schema, name, variant)),
        Value::Int(number) => schema
            .enum_def(name)
            .and_then(|definition| definition.variant(*number))
            .map(|variant| enum_label(schema, name, variant)),
        _ => None,
    }
}

/// User-facing label of a map entity layer. The legacy door-key layer is
/// labelled plainly so it does not read like leaked internal wording.
pub fn entity_layer_label(layer: &EntityLayerDef) -> String {
    if layer.role.as_deref() == Some("door_key") {
        "Door Keys (old format)".to_owned()
    } else {
        layer.label.clone()
    }
}

/// Friendly label for one formula in the Formulas list (never a raw
/// snake_case identifier).
pub fn formula_label(field: &eostudio_core::formulas::FormulaField) -> String {
    use eostudio_core::formulas::FormulaField;
    match field {
        FormulaField::Named(name) => match name.as_str() {
            "hp" => "Maximum HP".to_owned(),
            "tp" => "Maximum TP".to_owned(),
            "sp" => "Maximum SP".to_owned(),
            "max_weight" => "Maximum weight".to_owned(),
            "weight_limit" => "Encumbrance limit".to_owned(),
            "level_up_hp" => "Level-up HP".to_owned(),
            "level_up_tp" => "Level-up TP".to_owned(),
            "level_up_sp" => "Level-up SP".to_owned(),
            "exp_to_level" => "Experience to level".to_owned(),
            "hp_regen" => "HP regeneration".to_owned(),
            "tp_regen" => "TP regeneration".to_owned(),
            "npc_regen" => "NPC HP regeneration".to_owned(),
            "hp_drain" => "Map HP drain".to_owned(),
            "tp_drain" => "Map TP drain".to_owned(),
            "spike_damage" => "Spike damage".to_owned(),
            "equip_min_damage" => "Equipped minimum damage".to_owned(),
            "hit_rate" => "Hit chance".to_owned(),
            "armor_pen" => "Armor penetration".to_owned(),
            "damage" => "Damage roll".to_owned(),
            "back_bonus" => "Back attack bonus".to_owned(),
            "element_score" => "Element score".to_owned(),
            "element_mult" => "Element multiplier".to_owned(),
            "element_target_index" => "Element table index".to_owned(),
            "npc_attack_hit_rate" => "NPC hit chance".to_owned(),
            "spell_heal" => "Heal amount".to_owned(),
            "cast_timestamp" => "Cast timestamp".to_owned(),
            "npc_exp_share" => "Party experience share".to_owned(),
            other => title_case_label(&other.replace('_', " ")),
        },
        FormulaField::StatGroup { id, stat } => {
            format!("Class group {id} · {}", stat.label())
        }
    }
}

// ---------------------------------------------------------------------------
// Loss reports
// ---------------------------------------------------------------------------

/// Plain label for a built-in game version / schema preset, used in the
/// project dialogs and the schema update summary so the same preset always
/// reads the same way.
pub fn game_version_label(preset: &str) -> String {
    match preset {
        "0.3.x" => "EO 0.3.x (default)".to_owned(),
        "0.0.28" => "EO 0.0.28 (vanilla)".to_owned(),
        other => other.to_owned(),
    }
}

/// Plain category name for a loss report entry, replacing its internal code
/// (`drop-rate-normalised`, `formula-conversion`, ...).
pub fn loss_category(entry: &LossEntry) -> String {
    let category = match entry.code.as_str() {
        "drop-rate-normalised" if entry.detail.contains("percentage was rounded") => {
            "Drop chance rounded"
        }
        "drop-rate-normalised" => "Drop chance adjusted",
        "drop-odds-changed" => "Drop chance changed",
        "formula-conversion" | "formula-omitted" => match entry.action {
            LossAction::Dropped => "Formula not exported",
            LossAction::Approximated => "Formula approximated",
            LossAction::Normalised => "Formula adjusted",
            LossAction::Defaulted => "Formula defaulted",
        },
        "value-clamped" => "Value clamped",
        "value-normalised" => "Value adjusted",
        "field-dropped" => "Field removed",
        "field-defaulted" => "Field defaulted",
        "field-normalised" => "Field adjusted",
        "missing-role" => "Missing schema role",
        "missing-table" => "Table not exported",
        "owner-missing" => "Owner missing",
        "home-tier-dropped" => "Home tier removed",
        "speech-frequency-dropped" => "Speech frequency removed",
        "unknown-ini-key" => "Unknown setting",
        "unknown-reference" => "Missing reference",
        "defaulted" => "Value defaulted",
        "unsupported-action"
        | "unsupported-rule"
        | "branch-dropped"
        | "rule-action-dropped"
        | "goal-marker-dropped"
        | "hidden-dropped"
        | "disabled-dropped" => "Quest line removed",
        "default-added" => "Quest default added",
        "arguments-truncated"
        | "missing-arguments"
        | "state-renamed"
        | "begin-state-added"
        | "version-packed"
        | "number-clamped"
        | "text-sanitized" => "Quest script adjusted",
        "unknown-state" | "semantic-note" => "Quest note",
        other => return title_case_label(&other.replace(['-', '_'], " ")),
    };
    category.to_owned()
}

/// Plain verb for the action taken on one loss entry.
pub fn loss_action_word(action: LossAction) -> &'static str {
    match action {
        LossAction::Dropped => "Removed",
        LossAction::Approximated => "Approximated",
        LossAction::Normalised => "Adjusted",
        LossAction::Defaulted => "Defaulted",
    }
}

/// Readable field name for a loss entry, using the project schema labels and
/// never showing a raw schema field or role key.
pub fn loss_field_label(project: Option<&Project>, entry: &LossEntry) -> String {
    let raw = entry.field.trim();
    if raw.is_empty() {
        return String::new();
    }
    if entry.table == "formulas" {
        return loss_formula_parts(raw).1;
    }
    if entry.table == "quests" && raw == "dialect" {
        return "Quest format".to_owned();
    }
    if let Some(role) = raw.strip_prefix("role:") {
        return role_plain_name(role);
    }
    match project.and_then(|project| project.schema(&entry.table)) {
        Some(schema) => field_path_label(Some(schema), raw),
        None => humanize_slug(raw),
    }
}

fn role_plain_name(role: &str) -> String {
    match role {
        "name" => "Name".to_owned(),
        "graphic" => "Graphic".to_owned(),
        "ref" => "Reference".to_owned(),
        "npc_type" => "NPC type".to_owned(),
        "behavior_id" => "Behavior ID".to_owned(),
        "item_type" => "Item type".to_owned(),
        "equip_slot" => "Equipment slot".to_owned(),
        "doll_graphic" => "Worn graphic".to_owned(),
        "coord_map" => "Map".to_owned(),
        "coord_x" => "Map X".to_owned(),
        "coord_y" => "Map Y".to_owned(),
        "owner" => "Owner".to_owned(),
        "id" => "Record ID".to_owned(),
        "drop_rate" => "Drop rate".to_owned(),
        "talk_rate" => "Talk rate".to_owned(),
        "amount" => "Amount".to_owned(),
        "min_level" => "Minimum level".to_owned(),
        "max_level" => "Maximum level".to_owned(),
        "trade_list" => "Trades".to_owned(),
        "buy_price" => "Buy price".to_owned(),
        "sell_price" => "Sell price".to_owned(),
        "max_amount" => "Maximum amount".to_owned(),
        "craft_list" => "Crafting".to_owned(),
        "ingredient_list" => "Ingredients".to_owned(),
        "price" => "Price".to_owned(),
        "skill_list" => "Skills".to_owned(),
        "level_requirement" => "Level requirement".to_owned(),
        "skill_requirements" => "Skill requirements".to_owned(),
        "min_amount" => "Minimum amount".to_owned(),
        "sleep_cost" => "Sleep cost".to_owned(),
        "question_list" => "Questions".to_owned(),
        "question" => "Question".to_owned(),
        "answer" => "Answer".to_owned(),
        "talk_messages" => "Talk messages".to_owned(),
        "talk_message" => "Talk message".to_owned(),
        "map_width" => "Map width".to_owned(),
        "map_height" => "Map height".to_owned(),
        "map_music" => "Map music".to_owned(),
        "direction" => "Direction".to_owned(),
        other => humanize_slug(other),
    }
}

/// Splits a formula loss entry's raw field text into a readable formula name
/// and a readable construct name. The raw text stays in the details pane.
fn loss_formula_parts(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("formula `")
        && let Some((name, tail)) = rest.split_once('`')
    {
        let formula = formula_name_label(name);
        let construct = tail
            .trim()
            .strip_prefix('(')
            .and_then(|text| text.strip_suffix(')'))
            .map(plain_construct_name)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| formula.clone());
        return (Some(formula), construct);
    }
    if let Some(rest) = trimmed.strip_prefix('`')
        && let Some((key, tail)) = rest.split_once('`')
    {
        let formula = formula_name_label(key);
        let construct = tail
            .trim()
            .strip_prefix('(')
            .and_then(|text| text.strip_suffix(')'))
            .map(plain_construct_name)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| formula.clone());
        return (Some(formula), construct);
    }
    (None, plain_construct_name(trimmed))
}

fn formula_name_label(name: &str) -> String {
    if let Some(field) = eostudio_core::eoserv_formulas::formula_field_for_eoserv_key(name) {
        return formula_label(&field);
    }
    formula_label(&eostudio_core::formulas::FormulaField::Named(
        name.to_owned(),
    ))
}

fn plain_construct_name(text: &str) -> String {
    let cleaned = text.replace('`', "");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    format!("{}{}", first.to_uppercase(), chars.as_str())
}

/// Readable record name for a formula loss entry, if it is one.
pub fn loss_formula_name(entry: &LossEntry) -> Option<String> {
    if entry.table != "formulas" {
        return None;
    }
    loss_formula_parts(&entry.field).0
}

/// Formats a drop rate as a percentage (`51200/64000` -> `80%`).
fn rate_percent(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(percent) = trimmed.strip_suffix('%') {
        let value = percent.trim().parse::<f64>().ok()?;
        return Some(format_percent(value));
    }
    let (numerator, denominator) = trimmed.split_once('/')?;
    let numerator = numerator.trim().parse::<f64>().ok()?;
    let denominator = denominator.trim().parse::<f64>().ok()?;
    if denominator <= 0.0 {
        return None;
    }
    Some(format_percent(numerator * 100.0 / denominator))
}

fn format_percent(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let mut text = format!("{rounded:.2}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    format!("{text}%")
}

/// Human-readable change summary for a loss entry (`80% -> 74%` for drop
/// odds, or a plain action verb when there is no old/new value).
pub fn loss_change_text(entry: &LossEntry) -> String {
    if entry.table == "quests" && entry.field == "dialect" {
        return format!(
            "{} to {}",
            quest_dialect_plain(&entry.old),
            quest_dialect_plain(&entry.new)
        );
    }
    let is_rate = matches!(
        entry.code.as_str(),
        "drop-rate-normalised" | "drop-odds-changed"
    );
    if is_rate {
        let old = rate_percent(&entry.old);
        let new = rate_percent(&entry.new);
        match (old, new) {
            (Some(old), Some(new)) => return format!("{old} to {new}"),
            (None, Some(new)) => return new,
            (Some(old), None) => return old,
            (None, None) => {}
        }
    }
    if !entry.old.trim().is_empty() && !entry.new.trim().is_empty() {
        return format!("{} to {}", entry.old.trim(), entry.new.trim());
    }
    loss_action_word(entry.action).to_owned()
}

fn quest_dialect_plain(text: &str) -> String {
    match text.trim() {
        "original" | "oqf" | "Original" => "Original".to_owned(),
        "eqf" | "eoplus" | "EO+" => "EO+".to_owned(),
        other => other.to_owned(),
    }
}

/// Plain, readable record name for one loss entry (never a raw key or bare
/// numeric id). Formula entries name their formula.
pub fn loss_record_name(project: Option<&Project>, entry: &LossEntry, key: &str) -> String {
    if let Some(formula) = loss_formula_name(entry) {
        return formula;
    }
    let raw = key.trim();
    if raw.is_empty() {
        return if entry.table.is_empty() {
            "Project".to_owned()
        } else {
            table_title_in(project, &entry.table)
        };
    }
    let Some(project) = project else {
        return humanize_record_fallback(None, entry, raw);
    };
    let mut key = Key::new(raw).ok();
    let mut table = entry.table.clone();
    if let Some(schema) = project.schema(&entry.table)
        && let Some(attachment) = &schema.attach_to
    {
        table = attachment.table.clone();
    }
    let exists = |table: &str, key: &Key| {
        if table == "maps" {
            project.map_documents.contains_key(key)
        } else if table == "quests" {
            project.quests.contains_key(key)
        } else {
            project
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(key))
        }
    };
    if key
        .as_ref()
        .is_none_or(|record_key| !exists(&table, record_key))
        && let Ok(id) = raw.parse::<u32>()
    {
        key = project
            .lock
            .table(&table)
            .and_then(|lock| lock.key_of(id))
            .cloned();
    }
    let Some(record_key) = key else {
        return humanize_record_fallback(Some(project), entry, raw);
    };
    if table.is_empty() || !exists(&table, &record_key) {
        return humanize_record_fallback(Some(project), entry, raw);
    }
    record_name(project, &table, &record_key)
}

fn humanize_record_fallback(project: Option<&Project>, entry: &LossEntry, raw: &str) -> String {
    if raw.chars().all(|ch| ch.is_ascii_digit()) && !raw.is_empty() {
        return format!("{} {raw}", table_singular_title_in(project, &entry.table));
    }
    humanize_slug(raw)
}

// ---------------------------------------------------------------------------
// Schema update dialog descriptions
// ---------------------------------------------------------------------------

/// Plain heading for one schema-update change kind (the core category).
pub fn schema_update_kind(category: &str) -> String {
    match category {
        "Description" => "Description",
        "Fields" => "Fields",
        "Hints" => "Field Labels",
        "Enums" => "Choices",
        "Flags" => "Choice Groups",
        "Attributes" => "Settings",
        "Groups" => "Form Sections",
        "Layouts" => "File Layouts",
        "Maps" => "Map Layers",
        other => return title_case_label(&other.replace('_', " ")),
    }
    .to_owned()
}

/// Plain sentence describing one schema-update change, using display names
/// for enums, values, fields, roles and layouts. The raw developer detail
/// stays in [`SchemaUpdateItem::description`] for the row tooltip.
pub fn schema_update_description(project: &Project, item: &SchemaUpdateItem) -> String {
    let table = item.table.as_str();
    let schema = project.schema(table);
    let field_at = |path: &[String]| field_path_label(schema, &path.join("."));
    match &item.op {
        SchemaUpdateOp::SetDescription(description) => {
            if description.is_none() {
                "Remove schema description".to_owned()
            } else if item.additive {
                "Add schema description".to_owned()
            } else {
                "Change schema description".to_owned()
            }
        }
        SchemaUpdateOp::AddField { field, .. } => format!("New field {}", field_label(field)),
        SchemaUpdateOp::RemoveField { path } => format!("Remove field {}", field_at(path)),
        SchemaUpdateOp::SetFieldType { path, ty } => {
            format!("Change {} to {}", field_at(path), field_type_plain(ty))
        }
        SchemaUpdateOp::SetFieldReserved { path, reserved } => {
            let field = field_at(path);
            if *reserved {
                format!("Mark {field} as reserved hidden data")
            } else {
                format!("Make {field} visible again")
            }
        }
        SchemaUpdateOp::SetFieldRoles { path, roles } => {
            let field = field_at(path);
            if roles.is_empty() {
                format!("Clear special uses of {field}")
            } else {
                let names: Vec<String> = roles.iter().map(role_label).collect();
                format!("Change how {field} is used: {}", names.join(", "))
            }
        }
        SchemaUpdateOp::SetFieldReference { path, reference } => {
            let field = field_at(path);
            match reference {
                Some(FieldRef::Table(target)) => {
                    format!("Point {field} at {}", table_title_in(Some(project), target))
                }
                Some(FieldRef::Polymorphic { by, .. }) => {
                    format!("Change {field} choices by {}", field_path_label(schema, by))
                }
                None => format!("Remove reference from {field}"),
            }
        }
        SchemaUpdateOp::SetFieldElementReference { path, reference } => {
            let field = field_at(path);
            match reference {
                Some(FieldRef::Table(target)) => {
                    format!(
                        "Point {field} list items at {}",
                        table_title_in(Some(project), target)
                    )
                }
                Some(FieldRef::Polymorphic { by, .. }) => {
                    format!(
                        "Change {field} list item choices by {}",
                        field_path_label(schema, by)
                    )
                }
                None => format!("Remove list item reference from {field}"),
            }
        }
        SchemaUpdateOp::SetFieldDefault { path, .. } => {
            format!("Change default value of {}", field_at(path))
        }
        SchemaUpdateOp::SetFieldHints { path, .. } => {
            format!("Update labels and help for {}", field_at(path))
        }
        SchemaUpdateOp::AddEnum { name, .. } => {
            format!("New choice list: {}", schema_enum_label(name))
        }
        SchemaUpdateOp::RemoveEnum { name } => {
            format!("Remove choice list: {}", schema_enum_label(name))
        }
        SchemaUpdateOp::AddEnumValue {
            enum_name,
            label,
            value: _,
        } => format!(
            "{}: new choice {}",
            schema_enum_label(enum_name),
            enum_variant_plain(project, table, enum_name, label)
        ),
        SchemaUpdateOp::RemoveEnumValue { enum_name, label } => format!(
            "{}: remove choice {}",
            schema_enum_label(enum_name),
            enum_variant_plain(project, table, enum_name, label)
        ),
        SchemaUpdateOp::SetEnumValue {
            enum_name,
            label,
            value: _,
        } => format!(
            "{}: change the stored value of choice {}",
            schema_enum_label(enum_name),
            enum_variant_plain(project, table, enum_name, label)
        ),
        SchemaUpdateOp::SetEnumFlag {
            enum_name,
            flag,
            labels,
        } => {
            let enum_plain = schema_enum_label(enum_name);
            let flag_plain = title_case_label(&flag.replace('_', " "));
            if labels.is_none() {
                format!("{enum_plain}: remove group {flag_plain}")
            } else if item.additive {
                format!("{enum_plain}: new group {flag_plain}")
            } else {
                format!("{enum_plain}: update group {flag_plain}")
            }
        }
        SchemaUpdateOp::SetEnumAttr {
            enum_name,
            label,
            attr,
            value,
        } => {
            let enum_plain = schema_enum_label(enum_name);
            let variant = enum_variant_plain(project, table, enum_name, label);
            let setting = enum_attr_label(attr);
            match value {
                Some(value) => {
                    let plain_value = enum_attr_value_label(project, table, attr, value);
                    if item.additive {
                        format!("{enum_plain} {variant}: new setting {setting} = {plain_value}")
                    } else {
                        format!("{enum_plain} {variant}: change setting {setting} to {plain_value}")
                    }
                }
                None => format!("{enum_plain} {variant}: remove setting {setting}"),
            }
        }
        SchemaUpdateOp::SetGroup { name, hints } => {
            let group = title_case_label(&name.replace('_', " "));
            if hints.is_none() {
                format!("Remove form section {group}")
            } else if item.additive {
                format!("New form section {group}")
            } else {
                format!("Update form section {group}")
            }
        }
        SchemaUpdateOp::AddLayout { format, .. } => {
            format!("New {}", layout_plain(format))
        }
        SchemaUpdateOp::RemoveLayout { format } => {
            format!("Remove {}", layout_plain(format))
        }
        SchemaUpdateOp::SetLayoutItems { format, .. } => {
            format!("Update {} field order", layout_plain(format))
        }
        SchemaUpdateOp::SetLayoutHeader { format, .. } => {
            format!("Update {} header", layout_plain(format))
        }
        SchemaUpdateOp::SetLayoutEncodings { format, .. } => {
            format!("Update {} text encodings", layout_plain(format))
        }
        SchemaUpdateOp::SetMapSchema { .. } => "Update map layers".to_owned(),
    }
}

/// Plain display label for a schema enum name (`ItemType` -> `Item type`,
/// `NpcType` -> `NPC type`).
pub fn schema_enum_label(name: &str) -> String {
    match name {
        "ItemType" => "Item type".to_owned(),
        "ItemSubtype" => "Item subtype".to_owned(),
        "ItemSpecial" => "Item special".to_owned(),
        "ItemSize" => "Item size".to_owned(),
        "NpcType" => "NPC type".to_owned(),
        "NpcSpawnType" => "NPC spawn type".to_owned(),
        "SkillType" => "Skill type".to_owned(),
        "SkillNature" => "Skill nature".to_owned(),
        "SkillTargetType" => "Skill target type".to_owned(),
        "SkillTargetRestrict" => "Skill target restriction".to_owned(),
        "MapType" => "Map type".to_owned(),
        "TimedEffect" => "Timed effect".to_owned(),
        "MusicControl" => "Music control".to_owned(),
        "TileSpec" => "Tile spec".to_owned(),
        "Element" => "Element".to_owned(),
        other => camel_words_label(other),
    }
}

fn camel_words_label(name: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous_lower_or_digit = false;
    for ch in name.chars() {
        if ch == '_' || ch == '-' || ch.is_whitespace() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            previous_lower_or_digit = false;
            continue;
        }
        if ch.is_uppercase() && previous_lower_or_digit && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        previous_lower_or_digit = ch.is_lowercase() || ch.is_ascii_digit();
        current.push(ch);
    }
    if !current.is_empty() {
        words.push(current);
    }
    if words.is_empty() {
        return name.to_owned();
    }
    words
        .into_iter()
        .enumerate()
        .map(|(index, word)| {
            let acronym = match word.as_str() {
                "Npc" | "NPC" => "NPC",
                "Hp" | "HP" => "HP",
                "Tp" | "TP" => "TP",
                "Sp" | "SP" => "SP",
                "Id" | "ID" => "ID",
                _ => "",
            };
            if !acronym.is_empty() {
                acronym.to_owned()
            } else if index == 0 {
                let mut chars = word.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            } else {
                word.to_lowercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn enum_variant_plain(project: &Project, table: &str, enum_name: &str, label: &str) -> String {
    match project.schema(table) {
        Some(schema) if schema.enum_def(enum_name).is_some() => {
            enum_label(schema, enum_name, label)
        }
        _ => title_case_label(&label.replace('_', " ")),
    }
}

fn enum_attr_label(attr: &str) -> String {
    match attr {
        "equip_slot" => "Equipment slot",
        "paperdoll" => "Worn graphic",
        "doll_field" => "Worn graphic field",
        "gender_field" => "Gender field",
        "previews" => "Previews",
        "icon" => "Icon",
        "color" => "Color",
        "glyph" => "Glyph",
        "label" => "Label",
        "cursor" => "Cursor",
        "trap" => "Trap",
        "hidden" => "Hidden",
        "marker" => "Marker",
        other => return humanize_slug(other),
    }
    .to_owned()
}

fn enum_attr_value_label(
    project: &Project,
    table: &str,
    attr: &str,
    value: &EnumAttrValue,
) -> String {
    match value {
        EnumAttrValue::Int(number) => number.to_string(),
        EnumAttrValue::String(text) => enum_attr_text(project, table, attr, text),
        EnumAttrValue::List(values) => values
            .iter()
            .map(|value| enum_attr_text(project, table, attr, value))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn enum_attr_text(project: &Project, table: &str, attr: &str, text: &str) -> String {
    match attr {
        "equip_slot" | "paperdoll" | "previews" => title_case_label(text),
        "doll_field" | "gender_field" => project
            .schema(table)
            .and_then(|schema| schema.field(text))
            .map(field_label)
            .unwrap_or_else(|| humanize_slug(text)),
        "icon" => match text.split_once(':') {
            Some((file, _id)) => format!("{} graphic", project.gfx_display_name(file)),
            None => humanize_slug(text),
        },
        "label" | "glyph" | "marker" => title_case_label(&text.replace('_', " ")),
        _ => {
            if text.contains('_') {
                humanize_slug(text)
            } else {
                title_case_label(text)
            }
        }
    }
}

/// Plain display name for a schema layout key in the schema editor's
/// selector (`vanilla` never appears as a raw key).
pub fn layout_display_label(format: &str) -> String {
    match format {
        "vanilla" => "Vanilla (EO 0.0.28)".to_owned(),
        "deep" => "Deep (EoPub serv_*.epf)".to_owned(),
        "emf" => "Map (EMF)".to_owned(),
        other => format!("{} layout", title_case_label(&other.replace('_', " "))),
    }
}

fn layout_plain(format: &str) -> String {
    match format {
        "vanilla" => "Vanilla layout".to_owned(),
        "deep" => "Deep layout".to_owned(),
        "emf" => "EMF map layout".to_owned(),
        other => format!("{} layout", title_case_label(&other.replace('_', " "))),
    }
}

fn field_type_plain(ty: &FieldType) -> String {
    match ty {
        FieldType::Int { .. } => "whole number".to_owned(),
        FieldType::String { .. } => "text".to_owned(),
        FieldType::Bool => "yes/no".to_owned(),
        FieldType::Enum { name } => format!("{} choice", schema_enum_label(name)),
        FieldType::List { .. } => "list".to_owned(),
        FieldType::Struct(_) => "group of fields".to_owned(),
    }
}

fn role_label(role: &Role) -> String {
    match role {
        Role::Name => "name",
        Role::Graphic(_) => "graphic",
        Role::Ref => "reference",
        Role::NpcType => "NPC type",
        Role::BehaviorId => "behavior id",
        Role::ItemType => "item type",
        Role::EquipSlot => "equipment slot",
        Role::DollGraphic => "worn graphic",
        Role::CoordMap(_) => "map",
        Role::CoordX(_) => "map X",
        Role::CoordY(_) => "map Y",
        Role::Owner => "owner",
        Role::Id => "record id",
        Role::DropRate => "drop rate",
        Role::TalkRate => "talk rate",
        Role::Amount => "amount",
        Role::StatGroup => "stat group",
        Role::Stat(stat) => match stat {
            Stat::Str => "strength stat",
            Stat::Intl => "intelligence stat",
            Stat::Wis => "wisdom stat",
            Stat::Agi => "agility stat",
            Stat::Con => "constitution stat",
            Stat::Cha => "charisma stat",
        },
        Role::MinLevel => "minimum level",
        Role::MaxLevel => "maximum level",
        Role::TradeList => "trades",
        Role::BuyPrice => "buy price",
        Role::SellPrice => "sell price",
        Role::MaxAmount => "maximum amount",
        Role::CraftList => "crafting",
        Role::IngredientList => "ingredients",
        Role::Price => "price",
        Role::SkillList => "skills",
        Role::LevelRequirement => "level requirement",
        Role::SkillRequirements => "skill requirements",
        Role::MinAmount => "minimum amount",
        Role::SleepCost => "sleep cost",
        Role::AlternateSpawnLevel => "alternate spawn level",
        Role::QuestionList => "questions",
        Role::Question => "question",
        Role::Answer => "answer",
        Role::TalkMessages => "talk messages",
        Role::TalkMessage => "talk message",
        Role::MapWidth => "map width",
        Role::MapHeight => "map height",
        Role::MapRelogX => "map relog X",
        Role::MapRelogY => "map relog Y",
        Role::MapMusic => "map music",
        Role::Direction => "direction",
        Role::ArenaMap => "arena map",
        Role::ArenaTime => "time between rounds",
        Role::ArenaFighters => "fighter count",
        Role::ArenaPlaces => "places",
    }
    .to_owned()
}

// ---------------------------------------------------------------------------
// Problems
// ---------------------------------------------------------------------------

/// Plain category name for a validation problem code. The stable code stays
/// available in the row tooltip and docs.
pub fn problem_category(code: &str) -> String {
    let category = match code {
        LINKABLE_NUMBERS => "Link records",
        DANGLING_REF | MISSING_REF => "Missing reference",
        UNREADABLE_REF | BROKEN_FILE => "File can't be read",
        STALE_LAYERS => "Saved layers don't fit",
        MERGE_CONFLICT => "Merge conflict",
        VALUE_OUT_OF_BOUNDS => "Value out of bounds",
        VALUE_OUT_OF_RANGE => "Value out of range",
        UNKNOWN_ENUM_VALUE => "Unknown option",
        LIST_SIZE => "Wrong number of entries",
        WARP_OFF_MAP => "Warp starts off the map",
        WARP_TARGET_OFF_MAP => "Warp leads off the map",
        WARP_TARGET_BLOCKED => "Warp lands on a blocked tile",
        SPAWN_OFF_MAP => "NPC spawn off the map",
        SIGN_OFF_MAP => "Sign off the map",
        CHEST_OFF_MAP => "Item spawn off the map",
        TILE_OFF_MAP => "Tile off the map",
        BEHAVIOR_TARGET_MISSING => "Missing behavior target",
        UNREACHABLE_DROP => "Drop never drops",
        ORPHAN_ATTACHED => "Orphaned entry",
        LEVEL_ABOVE_CAP => "Level above the cap",
        MISSING_GRAPHIC => "Missing graphic",
        MISSING_GRAPHICS_LIBRARY => "Graphics not in project",
        COORD_OFF_MAP => "Location off the map",
        ENTITY_REQUIRES => "Missing tile below",
        HELP_UNKNOWN_TAG => "Unknown help tag",
        HELP_BROKEN_LINK => "Broken help link",
        HELP_ENCODING | STRING_ENCODING => "Text not supported",
        WORD_FILTER_DELIMITER => "Invalid word entry",
        eostudio_core::validate::FORMULA_UNREADABLE => "Formula can't be read",
        eostudio_core::validate::FORMULA_UNKNOWN_NAME => "Unknown formula name",
        eostudio_core::validate::FORMULA_UNEXPECTED_VARIABLE => "Formula does not receive variable",
        "schema-error" => "Schema error",
        "missing-sprite" => "Missing picture",
        "missing-style" => "Missing color or style",
        "missing-action" => "Missing action",
        "missing-screen" => "Missing screen",
        "missing-message" => "Missing message",
        "missing-text" => "Missing text",
        "missing-value" => "Missing value",
        "beyond-parent" | "outside-parent" => "Outside its parent",
        "outside-screen" => "Outside the screen",
        "overlapping-click-areas" => "Overlapping click areas",
        "hit-far-from-picture" => "Click area far from picture",
        "doubled-id" => "Duplicate part id",
        "list-does-not-fit" => "List does not fit",
        "unreachable-page" => "Unreachable page",
        "cut-out-outside-bitmap" => "Picture outside its graphic",
        "bad-color" => "Invalid color",
        other => {
            let text = other.replace(['_', '-'], " ");
            return title_case_label(&text);
        }
    };
    category.to_owned()
}

/// Display location for a problem row (record/map/help/quest display name,
/// never a raw path or key).
pub fn problem_location(project: Option<&Project>, problem: &Problem) -> String {
    if problem.code == LINKABLE_NUMBERS {
        return "Project".to_owned();
    }
    match &problem.location {
        Location::Record { table, key, .. } => record_name_opt(project, table, key),
        Location::Attached {
            owner_table,
            owner_key,
            ..
        } => record_name_opt(project, owner_table, owner_key),
        Location::Map { key, x, y, .. } => {
            let name = record_name_opt(project, "maps", key);
            match (x, y) {
                (Some(x), Some(y)) => format!("{name} ({x},{y})"),
                _ => name,
            }
        }
        Location::File { path } => file_location_label(project, path),
        Location::Gfx { file, entry_id } => gfx_sheet_title(project, file, *entry_id),
        Location::GfxLibrary { file } => project.map_or_else(
            || eostudio_core::gfx_lib::library_name_or_file(file).to_owned(),
            |project| project.gfx_display_name(file),
        ),
        Location::Gui { screen, element } => {
            if screen.is_empty() {
                "Interface".to_owned()
            } else if let Some(project) = project {
                let data = project.gui_data();
                let screen_name = data
                    .screens
                    .get(screen)
                    .map(|screen| screen.name.clone())
                    .unwrap_or_else(|| humanize_slug(screen));
                match element
                    .as_deref()
                    .and_then(|id| {
                        data.screens
                            .get(screen)?
                            .elements
                            .iter()
                            .find(|element| element.id == id)
                            .map(|element| {
                                if element.name.trim().is_empty() {
                                    humanize_slug(&element.id)
                                } else {
                                    element.name.clone()
                                }
                            })
                    })
                    .filter(|name| !name.is_empty())
                {
                    Some(part) => format!("{screen_name} - {part}"),
                    None => screen_name,
                }
            } else {
                humanize_slug(screen)
            }
        }
    }
}

fn file_location_label(project: Option<&Project>, path: &str) -> String {
    let (file, line) = match path.rsplit_once(':') {
        Some((file, line)) if line.chars().all(|ch| ch.is_ascii_digit()) => {
            (file, line.parse::<u32>().ok())
        }
        _ => (path, None),
    };
    let line_suffix = line.map(|line| format!(" \u{00b7} Line {line}"));
    if eostudio_core::gfx_layers::parse_layer_path(file).is_some() {
        return format!(
            "{}{}",
            changed_path_title(project, file),
            line_suffix.unwrap_or_default()
        );
    }
    if let Some(field_text) = file.strip_prefix("formulas.toml:") {
        if let Some(field) = eostudio_core::formulas::FormulaField::parse(field_text) {
            return formula_label(&field);
        }
        return "Formulas".to_owned();
    }
    if file == "formulas.toml" {
        return "Formulas".to_owned();
    }
    if file == eostudio_core::client_tables::CLIENT_TABLES_FILE {
        return "Client Drawing".to_owned();
    }
    if let Some(relative) = file.strip_prefix("client/") {
        let title = client_file_title_in(project, relative);
        return format!("{title}{}", line_suffix.unwrap_or_default());
    }
    if let Some(relative) = file.strip_prefix("quests/") {
        let stem = relative.rsplit_once('.').map_or(relative, |(stem, _)| stem);
        let title = match Key::new(stem) {
            Ok(key) => record_name_opt(project, "quests", &key),
            Err(_) => humanize_slug(stem),
        };
        return format!("{title}{}", line_suffix.unwrap_or_default());
    }
    if let Some(project) = project
        && project.broken_file(file).is_some()
    {
        return format!(
            "{}{}",
            changed_path_title(Some(project), file),
            line_suffix.unwrap_or_default()
        );
    }
    match (project, line) {
        (Some(_), Some(_)) => format!("{file}{}", line_suffix.unwrap_or_default()),
        _ => file.to_owned(),
    }
}

/// Replaces backticked element, sprite and screen keys in GUI findings with
/// the readable names people know them by.
fn localize_gui_problem(project: Option<&Project>, problem: &Problem) -> String {
    let Location::Gui { screen, element } = &problem.location else {
        return problem.message.clone();
    };
    let Some(project) = project else {
        return problem.message.clone();
    };
    let data = project.gui_data();
    let mut text = problem.message.clone();
    let mut replacements: Vec<(String, String)> = Vec::new();
    if let Some(screen) = data.screens.get(screen) {
        replacements.push((screen.key.clone(), screen.name.clone()));
        for item in &screen.elements {
            let name = if item.name.trim().is_empty() {
                humanize_slug(&item.id)
            } else {
                item.name.clone()
            };
            replacements.push((item.id.clone(), name));
        }
    }
    for sprite in data.sprites.values() {
        let name = if sprite.name.trim().is_empty() {
            humanize_slug(&sprite.key)
        } else {
            sprite.name.clone()
        };
        replacements.push((sprite.key.clone(), name));
    }
    if let Some(element) = element
        && let Some((_, name)) = replacements.iter().find(|(key, _)| key == element)
    {
        text = text.replace(&format!("`{element}`"), name);
    }
    for (key, name) in &replacements {
        if text.contains(&format!("`{key}`")) {
            text = text.replace(&format!("`{key}`"), name);
        }
    }
    text
}

/// Plain-language message for a validation problem.
pub fn problem_message(project: Option<&Project>, problem: &Problem) -> String {
    let localised = localize_gui_problem(project, problem);
    let raw = localised.trim();
    match problem.code {
        STALE_LAYERS => {
            return match &problem.location {
                Location::Gfx { file, entry_id } => {
                    gfx_layers_stale_message(project, file, *entry_id)
                }
                _ => "The picture was changed outside Paint, so its saved layers no longer fit. They will be removed when you save.".to_owned(),
            };
        }
        LINKABLE_NUMBERS | MISSING_GRAPHICS_LIBRARY => return raw.to_owned(),
        DANGLING_REF => {
            if let Some((id, table)) = parse_dangling(raw) {
                let subject = problem_subject(project, &problem.location);
                let noun = table
                    .as_deref()
                    .map(|table| table_singular_noun_in(project, table))
                    .unwrap_or_else(|| "record".to_owned());
                return format!(
                    "{subject} refers to {} that no longer exists (id {id})",
                    with_article(&noun)
                );
            }
        }
        MISSING_REF => {
            if let Some((table, key, state)) = parse_missing(raw) {
                let subject = problem_subject(project, &problem.location);
                let noun = table_singular_noun_in(project, &table);
                let key_text = humanize_slug(&key);
                let suffix = state
                    .map(|state| format!(" in state {state}"))
                    .unwrap_or_default();
                return format!(
                    "{subject} refers to {} that no longer exists (\"{key_text}\"){suffix}",
                    with_article(&noun)
                );
            }
            if let Some(table) = parse_behavior_table(raw) {
                let subject = problem_subject(project, &problem.location);
                let noun = table_singular_noun_in(project, &table);
                return format!("{subject} needs {} but none is chosen", with_article(&noun));
            }
        }
        BEHAVIOR_TARGET_MISSING => {
            if let Some(table) = parse_behavior_table(raw) {
                let subject = problem_subject(project, &problem.location);
                let noun = table_singular_noun_in(project, &table);
                return format!("{subject} needs {} but none is chosen", with_article(&noun));
            }
        }
        HELP_UNKNOWN_TAG => {
            if let Some(clean) = clean_help_tag_argument(raw) {
                return clean;
            }
        }
        UNREACHABLE_DROP => {
            if let Some(clean) = clean_unreachable_drop(project, raw) {
                return clean;
            }
        }
        _ => {}
    }
    if let Some(clean) = clean_quest_number_message(raw) {
        return clean;
    }
    clean_message(project, raw)
}

/// Quest diagnostics such as `raw number 56 in TalkedToNpc argument 'npc'
/// (npc_behavior); use a symbolic reference like @npc:key` carry internal
/// role names and reference syntax. Show the plain instruction instead.
fn clean_quest_number_message(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    if !lower.starts_with("raw number ") {
        return None;
    }
    let head = raw
        .split_once("); use a symbolic reference")
        .map(|(head, _)| head)
        .unwrap_or(raw);
    let plain = head
        .rsplit_once(" (")
        .filter(|(_, tail)| {
            tail.chars()
                .all(|ch| ch.is_ascii_lowercase() || ch == '_' || ch == ' ')
        })
        .map(|(head, _)| head)
        .unwrap_or(head);
    let mut out = plain.trim().to_owned();
    if let Some(ch) = out.chars().next() {
        out.replace_range(0..ch.len_utf8(), &ch.to_uppercase().to_string());
    }
    let mut phrase = out.trim().to_owned();
    if let Some(ch) = phrase.chars().next() {
        phrase.replace_range(0..ch.len_utf8(), &ch.to_lowercase().to_string());
    }
    Some(format!("Choose a named reference instead of {phrase}."))
}

/// Reorders a help-tag argument warning so the expected word is visible in a
/// narrow Problems column instead of being cut off at the end.
fn clean_help_tag_argument(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix("unknown EHF tag argument `")?;
    let (argument, rest) = rest.split_once("` in <")?;
    let (tag, rest) = rest.split_once("> (expected `")?;
    let (expected, _) = rest.split_once('`')?;
    Some(format!(
        "Help tag <{tag}> should use {expected}, not {argument}"
    ))
}

/// Reorders an unreachable-drop warning so the drop's effective percentage is
/// visible first; the drop number and item follow in parentheses.
fn clean_unreachable_drop(project: Option<&Project>, raw: &str) -> Option<String> {
    let rest = raw.strip_prefix("drop ")?;
    let (number, rest) = rest.split_once(' ')?;
    let (item, rest) = if let Some(after) = rest.strip_prefix("(item `") {
        let (token, tail) = after.split_once("`) ")?;
        (Some(resolve_message_token(project, token)), tail)
    } else if let Some(after) = rest.strip_prefix("(item ") {
        let (name, tail) = after.split_once(") ")?;
        (Some(name.to_owned()), tail)
    } else {
        (None, rest)
    };
    let rest = rest.strip_prefix("drops at ")?;
    let (chance, reason) = rest.split_once(": ")?;
    let covered = reason
        .strip_prefix("the rows above already use ")
        .unwrap_or(reason);
    let item = item.map(|item| format!(", {item}")).unwrap_or_default();
    Some(format!(
        "Drops at {chance} (drop {number}{item}): rows above use {covered}"
    ))
}

fn problem_subject(project: Option<&Project>, location: &Location) -> String {
    match location {
        Location::Record { table, key, .. } => record_name_opt(project, table, key),
        Location::Attached {
            owner_table,
            owner_key,
            ..
        } => record_name_opt(project, owner_table, owner_key),
        Location::Map { key, x, y, .. } => {
            let name = record_name_opt(project, "maps", key);
            match (x, y) {
                (Some(x), Some(y)) => format!("{name} ({x},{y})"),
                _ => name,
            }
        }
        Location::File { path } => file_location_label(project, path),
        Location::Gfx { file, entry_id } => gfx_sheet_title(project, file, *entry_id),
        Location::GfxLibrary { file } => project.map_or_else(
            || eostudio_core::gfx_lib::library_name_or_file(file).to_owned(),
            |project| project.gfx_display_name(file),
        ),
        Location::Gui { screen, element } => {
            if screen.is_empty() {
                "Interface".to_owned()
            } else if let Some(project) = project {
                let data = project.gui_data();
                let screen_name = data
                    .screens
                    .get(screen)
                    .map(|screen| screen.name.clone())
                    .unwrap_or_else(|| humanize_slug(screen));
                match element
                    .as_deref()
                    .and_then(|id| {
                        data.screens
                            .get(screen)?
                            .elements
                            .iter()
                            .find(|element| element.id == id)
                            .map(|element| {
                                if element.name.trim().is_empty() {
                                    humanize_slug(&element.id)
                                } else {
                                    element.name.clone()
                                }
                            })
                    })
                    .filter(|name| !name.is_empty())
                {
                    Some(part) => format!("{screen_name} - {part}"),
                    None => screen_name,
                }
            } else {
                humanize_slug(screen)
            }
        }
    }
}

fn parse_dangling(raw: &str) -> Option<(i64, Option<String>)> {
    let rest = raw.strip_prefix("dangling reference id ")?;
    let (id_text, tail) = rest.split_once(' ').unwrap_or((rest, ""));
    let id = id_text.parse::<i64>().ok()?;
    let table = backtick_after(tail, "in ");
    Some((id, table))
}

fn parse_missing(raw: &str) -> Option<(String, String, Option<String>)> {
    let rest = raw.strip_prefix('`')?;
    let (table, rest) = rest.split_once('`')?;
    let rest = rest.strip_prefix(" record `")?;
    let (key, rest) = rest.split_once('`')?;
    let state = rest
        .split_once("referenced in state '")
        .and_then(|(_, tail)| tail.split_once('\''))
        .map(|(state, _)| state.to_owned());
    Some((table.to_owned(), key.to_owned(), state))
}

fn parse_behavior_table(raw: &str) -> Option<String> {
    let (_, tail) = raw.split_once("requires a `")?;
    let (table, _) = tail.split_once('`')?;
    Some(table.to_owned())
}

fn backtick_after(text: &str, prefix: &str) -> Option<String> {
    let index = text.find(prefix)?;
    let rest = &text[index + prefix.len()..];
    let rest = rest.strip_prefix('`')?;
    let (token, _) = rest.split_once('`')?;
    Some(token.to_owned())
}

fn clean_message(project: Option<&Project>, raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let mut first = true;
    while let Some(ch) = chars.next() {
        if ch == '`' {
            let mut token = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == '`' {
                    closed = true;
                    break;
                }
                token.push(next);
            }
            if closed {
                let resolved = resolve_message_token(project, &token);
                if first {
                    push_capitalised(&mut out, &resolved);
                    first = false;
                } else {
                    out.push_str(&resolved);
                }
                continue;
            }
            out.push('`');
            out.push_str(&token);
            continue;
        }
        if ch == '.' && chars.peek() == Some(&'.') {
            let mut look = chars.clone();
            look.next();
            if look.peek() == Some(&'=') {
                chars.next();
                chars.next();
                out.push('\u{2013}');
                continue;
            }
        }
        if first {
            out.extend(ch.to_uppercase());
            first = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn push_capitalised(out: &mut String, text: &str) {
    let mut chars = text.chars();
    if let Some(ch) = chars.next() {
        out.extend(ch.to_uppercase());
        out.push_str(chars.as_str());
    }
}

fn resolve_message_token(project: Option<&Project>, token: &str) -> String {
    let Some(project) = project else {
        return token.replace(['_', '-'], " ");
    };
    if let Ok(key) = Key::new(token)
        && project.map_documents.contains_key(&key)
    {
        return map_name(project, &key);
    }
    // A quest key.
    if let Ok(key) = Key::new(token)
        && project.quests.contains_key(&key)
    {
        return quest_name(project, &key);
    }
    // A record key in any table (display name when it resolves, plain fallback).
    let mut found: Option<String> = None;
    for table in project.tables.keys() {
        if let Ok(key) = Key::new(token)
            && project
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(&key))
        {
            let name = record_name(project, table, &key);
            if found.is_some() {
                found = None;
                break;
            }
            found = Some(name);
        }
    }
    if let Some(name) = found {
        return name;
    }
    if project.schema(token).is_some() {
        return table_title_in(Some(project), token);
    }
    match token {
        "maps" | "items" | "npcs" | "spells" | "classes" | "shops" | "inns" | "drops" | "talk"
        | "quests" | "strings" | "help" | "schemas" | "skill_masters" => {
            table_title_in(Some(project), token)
        }
        _ => humanize_slug(token),
    }
}

// ---------------------------------------------------------------------------
// Find results
// ---------------------------------------------------------------------------

/// Caption for a Find result row: display name plus plain field label.
pub fn find_caption(project: &Project, found: &SearchMatch) -> String {
    match &found.location {
        SearchLocation::Record { table, key, path } => {
            let name = record_name(project, table, key);
            let table_name = table_title_in(Some(project), table);
            match path {
                Some(path) if !path.as_str().is_empty() => format!(
                    "{name} \u{00b7} {table_name} \u{00b7} {}",
                    field_path_label(project.schema(table), path.as_str())
                ),
                _ => format!("{name} \u{00b7} {table_name} \u{00b7} Key"),
            }
        }
        SearchLocation::Attached {
            owner_table,
            owner_key,
            table,
            path,
            ..
        } => {
            let owner = record_name(project, owner_table, owner_key);
            let table_name = table_title_in(Some(project), table);
            match path {
                Some(path) if !path.as_str().is_empty() => format!(
                    "{owner} \u{00b7} {table_name} \u{00b7} {}",
                    field_path_label(project.schema(table), path.as_str())
                ),
                _ => format!("{owner} \u{00b7} {table_name}"),
            }
        }
        SearchLocation::Map { .. } => {
            if let Some((_, rest)) = found.caption.split_once(" \u{2014} ") {
                format!(
                    "{} \u{00b7} {rest}",
                    map_name_for_find(project, &found.location)
                )
            } else {
                found.caption.replacen(" \u{2014} ", " \u{00b7} ", 1)
            }
        }
        SearchLocation::ClientText { file, line } => {
            format!(
                "{} \u{00b7} Line {line}",
                client_file_title_in(Some(project), file)
            )
        }
        SearchLocation::HelpPage { file, line } => {
            format!(
                "{} \u{00b7} Line {line}",
                client_file_title_in(Some(project), file)
            )
        }
        SearchLocation::Quest { key, line } => {
            format!("{} \u{00b7} Line {line}", quest_name(project, key))
        }
    }
}

fn map_name_for_find(project: &Project, location: &SearchLocation) -> String {
    match location {
        SearchLocation::Map { key, .. } => map_name(project, key),
        _ => "Maps".to_owned(),
    }
}

/// Text shown in the Find Match column. Record-key matches show a humanised
/// key instead of raw snake_case.
pub fn find_match_text(found: &SearchMatch) -> String {
    if matches!(&found.location, SearchLocation::Record { path: None, .. }) {
        humanize_slug(&found.text)
    } else {
        found.text.clone()
    }
}

/// Tooltip for a Find result row (friendly target + location, no raw keys or
/// file paths).
pub fn find_tooltip(project: &Project, found: &SearchMatch, caption: &str, text: &str) -> String {
    let location = match &found.location {
        SearchLocation::Record { table, key, path } => {
            let name = record_name(project, table, key);
            match path {
                Some(path) if !path.as_str().is_empty() => format!(
                    "{} \u{00b7} {name} \u{00b7} {}",
                    table_title_in(Some(project), table),
                    field_path_label(project.schema(table), path.as_str())
                ),
                _ => format!("{} \u{00b7} {name}", table_title_in(Some(project), table)),
            }
        }
        SearchLocation::Attached {
            owner_table,
            owner_key,
            table,
            ..
        } => format!(
            "{} \u{00b7} {} \u{00b7} {}",
            table_title_in(Some(project), table),
            record_name(project, owner_table, owner_key),
            table_title_in(Some(project), table)
        ),
        SearchLocation::Map { key, .. } => format!("Maps \u{00b7} {}", map_name(project, key)),
        SearchLocation::ClientText { file, line } | SearchLocation::HelpPage { file, line } => {
            format!(
                "{} \u{00b7} Line {line}",
                client_file_title_in(Some(project), file)
            )
        }
        SearchLocation::Quest { key, line } => {
            format!(
                "Quests \u{00b7} {} \u{00b7} Line {line}",
                quest_name(project, key)
            )
        }
    };
    format!("{caption}\n{text}\n{location}")
}

// ---------------------------------------------------------------------------
// Recent projects and build targets
// ---------------------------------------------------------------------------

pub fn project_folder_exists(path: &str) -> bool {
    let path = std::path::Path::new(path);
    if path.is_file() {
        return path
            .file_name()
            .is_some_and(|name| name == eostudio_core::project::MANIFEST_FILE);
    }
    path.join(eostudio_core::project::MANIFEST_FILE).is_file()
}

/// Plain display form of a folder path: strips a Windows verbatim (`\\?\`)
/// prefix and uses backslashes for Windows-style paths (drive or UNC). Only for
/// visible text; filesystem calls keep the original path.
pub fn display_path(path: &str) -> String {
    let trimmed = path.trim();
    let stripped = if let Some(rest) = trimmed.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("//?/UNC/") {
        format!("\\\\{}", rest.replace('/', "\\"))
    } else if let Some(rest) = trimmed.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else if let Some(rest) = trimmed.strip_prefix("//?/") {
        rest.to_owned()
    } else {
        trimmed.to_owned()
    };
    let windows = looks_windows_path(&stripped) || (cfg!(windows) && stripped.contains('\\'));
    let normalized = if windows {
        stripped.replace('/', "\\")
    } else {
        stripped
    };
    trim_trailing_path_separators(&normalized).to_owned()
}

/// Whether `path` is written in Windows form (a drive letter or a UNC/verbatim
/// prefix), checked independently of the host OS so recent-list text is the
/// same in tests and cross-platform settings.
pub(crate) fn looks_windows_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with(r"\\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'/' | b'\\'))
}

/// Removes trailing path separators while keeping a root (`/`, `C:\`, `C:/`).
pub(crate) fn trim_trailing_path_separators(path: &str) -> &str {
    let bytes = path.as_bytes();
    let mut end = path.len();
    while end > 0 && matches!(bytes[end - 1], b'/' | b'\\') {
        if end == 1 {
            break;
        }
        if end == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            break;
        }
        end -= 1;
    }
    &path[..end]
}

/// The leaf name of `path` using either separator, for display when the
/// manifest cannot be read.
fn path_leaf(path: &str) -> String {
    let display = display_path(path);
    if display.is_empty() {
        return String::new();
    }
    let trimmed = trim_trailing_path_separators(&display);
    let leaf = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    if leaf == eostudio_core::project::MANIFEST_FILE {
        let parent = trimmed.strip_suffix(leaf).unwrap_or(trimmed);
        let parent = trim_trailing_path_separators(parent);
        let folder = parent.rsplit(['/', '\\']).next().unwrap_or(parent);
        if !folder.is_empty() {
            return folder.to_owned();
        }
    }
    if leaf.is_empty() || leaf == "." || leaf == ".." {
        trimmed.to_owned()
    } else {
        leaf.to_owned()
    }
}

pub fn recent_project_name(path: &str) -> String {
    let path_ref = std::path::Path::new(path);
    let manifest_path = if path_ref.is_file() {
        path_ref.to_path_buf()
    } else {
        path_ref.join(eostudio_core::project::MANIFEST_FILE)
    };
    let manifest_root = if path_ref.is_file() {
        path_ref
            .parent()
            .unwrap_or(path_ref)
            .to_string_lossy()
            .into_owned()
    } else {
        path_ref.to_string_lossy().into_owned()
    };
    let manifest_outside = eostudio_core::project::path_is_outside(
        &eostudio_core::project::NativeFs,
        &manifest_root,
        &manifest_path.to_string_lossy(),
    );
    if !manifest_outside
        && let Ok(text) = std::fs::read_to_string(manifest_path)
        && let Ok(value) = toml::from_str::<toml::Value>(&text)
        && let Some(name) = value
            .get("name")
            .and_then(toml::Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
    {
        return name.to_owned();
    }
    let leaf = path_leaf(path);
    if leaf.is_empty() {
        display_path(path)
    } else {
        leaf
    }
}

fn path_root_prefix_len(chars: &[char]) -> usize {
    if chars.first() == Some(&'/') {
        return 1;
    }
    let text: String = chars.iter().collect();
    let text = text.as_str();
    if looks_windows_path(text) && !text.starts_with(r"\\") {
        // Drive root, e.g. `C:\` (or `C:/`, already normalized by display_path).
        return 3.min(chars.len());
    }
    if let Some(rest) = text.strip_prefix(r"\\") {
        // UNC root `\\server\share\`: keep the server and share in the head.
        let mut parts = rest.split('\\');
        let server = parts.next().unwrap_or("");
        let share = parts.next().unwrap_or("");
        if !server.is_empty() && !share.is_empty() {
            let len = 2 + server.chars().count() + 1 + share.chars().count() + 1;
            return len.min(chars.len());
        }
    }
    0
}

pub fn shortened_path(path: &str, max_chars: usize) -> String {
    let path = display_path(path);
    let chars: Vec<char> = path.chars().collect();
    if chars.len() <= max_chars {
        return path;
    }
    if max_chars <= 1 {
        return "\u{2026}".to_owned();
    }
    let prefix_len = path_root_prefix_len(&chars);
    if prefix_len > 0 && prefix_len + 1 < max_chars {
        let tail_keep = max_chars - prefix_len - 1;
        if chars.len() > tail_keep {
            let mut tail_start = chars.len() - tail_keep;
            // If the whole last folder fits, start at its separator instead of
            // cutting its name in half; otherwise keep more of the leaf path.
            if tail_start > 0 && !matches!(chars[tail_start - 1], '/' | '\\') {
                let component_start = chars[..tail_start]
                    .iter()
                    .rposition(|ch| matches!(ch, '/' | '\\'))
                    .map(|index| index + 1)
                    .unwrap_or(0);
                if component_start > prefix_len
                    && let Some(separator) = chars[..component_start]
                        .iter()
                        .rposition(|ch| matches!(ch, '/' | '\\'))
                    && separator >= prefix_len
                    && chars.len() - separator <= tail_keep
                {
                    tail_start = separator;
                }
            }
            let head: String = chars[..prefix_len].iter().collect();
            let tail: String = chars[tail_start..].iter().collect();
            return format!("{head}\u{2026}{tail}");
        }
    }
    let keep = max_chars - 1;
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("\u{2026}{tail}")
}

pub fn recent_project_caption(path: &str) -> String {
    recent_project_caption_with_limit(path, 64)
}

/// Compact form for narrow dialog lists such as Options and Open Project.
pub fn recent_project_caption_short(path: &str) -> String {
    recent_project_caption_with_limit(path, 48)
}

fn recent_project_caption_with_limit(path: &str, max_chars: usize) -> String {
    let exists = project_folder_exists(path);
    let name = recent_project_name(path);
    let shown_path = shortened_path(path, max_chars);
    if exists {
        format!("{name}  \u{2014}  {shown_path}")
    } else {
        format!("{name}  \u{2014}  {shown_path}  (missing)")
    }
}

/// Full path shown as a recent-project tooltip, with a missing marker.
pub fn recent_project_tooltip(path: &str) -> String {
    let shown = display_path(path);
    if project_folder_exists(path) {
        shown
    } else {
        format!("{shown} \u{2014} not found")
    }
}

/// Plain display name of a build target, based on its export format.
pub fn target_name(format: TargetFormat) -> &'static str {
    match format {
        TargetFormat::Client => "Client",
        TargetFormat::Vanilla => "Vanilla Server",
        TargetFormat::Eoserv => "EOSERV Server",
        TargetFormat::Deep => "Deep Server",
        TargetFormat::Reoserv => "REOSERV Server",
    }
}

/// Display label for a target's SQL server schema.
pub fn server_schema_label(schema: ServerSchema) -> &'static str {
    match schema {
        ServerSchema::EoVerity => "EO Verity",
        ServerSchema::Eoserv => "EOSERV / etheos",
        ServerSchema::Reoserv => "REOSERV",
    }
}

/// Human-readable description of an EDF encoding for tooltips only.
pub fn edf_encoding_name(encoding: StringEncoding) -> String {
    match encoding {
        StringEncoding::Plain => "Plain text".to_owned(),
        StringEncoding::LineScramble(divisor) => format!("Line-scrambled text (variant {divisor})"),
        StringEncoding::WholeFileScramble(divisor) => {
            format!("File-scrambled text (variant {divisor})")
        }
    }
}

/// Header tooltip detail for one standalone EDF table: the game file name
/// and how its bytes are encoded. Visible headers stay free of this jargon.
pub fn strings_file_hint(stem: &str, encoding: StringEncoding) -> String {
    format!("data/{stem}.edf \u{00b7} {}", edf_encoding_name(encoding))
}

/// Header tooltip detail for a grouped multilingual document: every
/// language's game file name and encoding, one per line.
pub fn strings_group_hint(columns: &[(String, String, StringEncoding)]) -> String {
    columns
        .iter()
        .map(|(language, stem, encoding)| {
            format!(
                "{language}: data/{stem}.edf \u{00b7} {}",
                edf_encoding_name(*encoding)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Compact detail line for a text-line table header.
pub fn strings_detail(filtered: &str) -> String {
    format!("Text lines \u{00b7} {filtered}")
}

/// Compact detail line for a word-list string table header.
pub fn strings_list_detail(filtered: &str) -> String {
    format!("Word list \u{00b7} {filtered}")
}

/// Plain read-only explanation for a generated string table header.
pub fn strings_derived_detail(source_title: &str) -> String {
    format!("Generated from {source_title} \u{00b7} Read-only")
}

/// Plain explanation shown on the generated Credits Check page.
pub fn strings_derived_explanation(source_title: &str) -> String {
    format!(
        "Generated automatically from {source_title} when you export. The game uses it to check the credits haven't been changed."
    )
}

/// Caption of the read-only current value box on a generated page.
pub fn strings_derived_value_label() -> &'static str {
    "Current value"
}

/// Link on a generated page that opens the table it was generated from.
pub fn strings_derived_link(source_title: &str) -> String {
    format!("Open {source_title}")
}

/// Sentence-case a schema document title for use inside a detail line, while
/// preserving short all-uppercase acronyms (`UI Texts` -> `UI texts`).
fn sentence_case_document_title(title: &str) -> String {
    title
        .split(' ')
        .enumerate()
        .map(|(index, word)| {
            let letters: Vec<char> = word.chars().filter(|ch| ch.is_alphabetic()).collect();
            let acronym = letters.len() > 1 && letters.iter().all(|ch| ch.is_uppercase());
            if index == 0 || acronym {
                word.to_owned()
            } else {
                word.to_lowercase()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Compact detail line for a multilingual grouped string table header.
pub fn strings_group_detail(title: &str, languages: usize, filtered: &str) -> String {
    let language_word = if languages == 1 {
        "language"
    } else {
        "languages"
    };
    format!(
        "{} \u{00b7} {languages} {language_word} \u{00b7} {filtered}",
        sentence_case_document_title(title)
    )
}

/// Compact detail line for a help page header.
pub fn help_detail(lines: usize) -> String {
    format!(
        "Help page \u{00b7} {lines} line{} \u{00b7} Edit the page source on the left; the preview matches the game window.",
        if lines == 1 { "" } else { "s" }
    )
}
