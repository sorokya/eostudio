//! Return-warp creation (batch 3 item 2).
//!
//! eo-verity lands a player on the warp record's exact destination tile:
//! `Player_HandlePacket` Warp Accept sets `player->x = player->warp_x;
//! player->y = player->warp_y` (`server/src/game/Packets.cpp:3016-3019`) and the
//! warp itself carries `GetWarpX` / `GetWarpY` from the map's `to_x` / `to_y`
//! (`Mapcontrol.cpp:187-220`, `Packets.cpp:10218-10221`). The idle warp checks
//! both the player's tile and its four neighbours after 12 seconds idle
//! (`Packets.cpp:140-154`, `8384-8404`). A return warp therefore sits one tile
//! off the forward destination and sends the player back one tile off the
//! clicked warp, like the paired edge warps in the original maps; neither side
//! lands on a warp tile.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use bevel::{BorderStyle, Button, FormId, Label, ModalResult, Ui};

use eostudio_core::edit::Command;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_cell_records, entity_coord, entity_coord_triples,
    entity_layer_by_role, entity_layer_records, grid_cell, map_height, map_width, set_entity_coord,
};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{EntityLayerDef, Field, FieldRef, FieldType, Schema};
use eostudio_render::map::{WarpEntry, WarpGroups};

use crate::app::App;
use crate::documents::DocKey;
use crate::map_edit::set_record_value_path;
use crate::msg::{MapMsg, Msg};

/// Resolved data of one warp record, including its destination group.
#[derive(Debug, Clone)]
pub struct WarpRecordInfo {
    /// Source tile, when the record has coordinates.
    pub tile: Option<(i32, i32)>,
    /// Destination map, when one is referenced.
    pub dest_map: Option<Key>,
    /// Landing tile on the destination map (or the map itself for a local warp).
    pub dest_tile: (i32, i32),
    /// Whether the destination map exists in the project.
    pub valid_destination: bool,
    /// Whether the warp stays on the map it stands on.
    pub local: bool,
    /// Group id in the map's [`WarpGroups`], when valid.
    pub group: Option<usize>,
}

/// Computes the warp groups for every warp record of `map`, in warp-layer
/// record order, from the project's map keys and destinations.
pub fn map_warp_groups(
    project: &Project,
    schema: &Schema,
    map_key: &Key,
    map: &CoreMapDocument,
) -> WarpGroups {
    let Some(layer) = entity_layer_by_role(schema, "warp") else {
        return WarpGroups::compute(map_key.as_str(), &[]);
    };
    let records = entity_layer_records(map, &layer.key);
    let mut owned: Vec<(Option<(i32, i32)>, Option<Key>, (i32, i32), bool)> =
        Vec::with_capacity(records.len());
    for record in records {
        let tile = entity_coord(&layer.fields, record);
        let mut entry = (tile, None, (0, 0), false);
        if let Some(triple) = entity_coord_triples(layer, record)
            .into_iter()
            .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())
            && let RefValue::Key(target) = triple.map
        {
            let valid = project.map_documents.contains_key(&target);
            entry = (tile, Some(target), (triple.x, triple.y), valid);
        }
        owned.push(entry);
    }
    let entries: Vec<WarpEntry<'_>> = owned
        .iter()
        .map(|(tile, dest_map, dest_tile, valid)| WarpEntry {
            source_tile: *tile,
            dest_map: dest_map.as_ref().map(Key::as_str),
            dest_tile: *dest_tile,
            valid_destination: *valid,
        })
        .collect();
    WarpGroups::compute(map_key.as_str(), &entries)
}

/// Number of warps in the other-map doorway group containing the warp record
/// at `tile`/`selected`, or 0 when it is alone or local.
pub fn warp_group_size_for_record(
    project: &Project,
    schema: &Schema,
    map_key: &Key,
    map: &CoreMapDocument,
    layer_key: &str,
    tile: (i32, i32),
    selected: usize,
) -> usize {
    let Some(def) = schema.entity_layer(layer_key) else {
        return 0;
    };
    let records = entity_layer_records(map, &def.key);
    let Some(global_index) = records
        .iter()
        .enumerate()
        .filter(|(_, record)| entity_coord(&def.fields, record) == Some(tile))
        .nth(selected)
        .map(|(index, _)| index)
    else {
        return 0;
    };
    let groups = map_warp_groups(project, schema, map_key, map);
    let Some(group) = groups
        .group_of(global_index)
        .and_then(|group_id| groups.group(group_id))
    else {
        return 0;
    };
    if group.local || group.warps.len() <= 1 {
        0
    } else {
        group.warps.len()
    }
}

/// Resolves every warp record of `map` in warp-layer record order using the
/// already cached warp groups.
pub fn warp_records_with_groups(
    project: &Project,
    schema: &Schema,
    map: &CoreMapDocument,
    groups: &WarpGroups,
) -> Vec<WarpRecordInfo> {
    let Some(layer) = entity_layer_by_role(schema, "warp") else {
        return Vec::new();
    };
    let records = entity_layer_records(map, &layer.key);
    records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let tile = entity_coord(&layer.fields, record);
            let mut dest_map = None;
            let mut dest_tile = (0, 0);
            let mut valid_destination = false;
            if let Some(triple) = entity_coord_triples(layer, record)
                .into_iter()
                .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())
                && let RefValue::Key(target) = triple.map
            {
                valid_destination = project.map_documents.contains_key(&target);
                dest_map = Some(target);
                dest_tile = (triple.x, triple.y);
            }
            let resolved = groups.records().get(index);
            WarpRecordInfo {
                tile,
                dest_map,
                dest_tile,
                valid_destination,
                local: resolved.is_some_and(|record| record.local),
                group: groups.group_of(index),
            }
        })
        .collect()
}

/// A warp found on a tile.
#[derive(Debug, Clone)]
pub struct WarpAt {
    pub layer: String,
    pub tile: (i32, i32),
    pub dest_map: Key,
    pub dest_tile: (i32, i32),
    pub record: Record,
}

/// Which warps a destination picker updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WarpDestinationScope {
    ThisWarp,
    Doorway,
}

/// Snapshot of an in-progress local landing drag on the map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WarpLandingDrag {
    pub start_tile: (i32, i32),
    pub landing_tiles: Vec<(i32, i32)>,
    pub delta: (i32, i32),
    pub moved: bool,
}

/// Planned landing move: the local map command and any warps on other maps
/// landing on the same tiles.
#[derive(Debug, Clone)]
pub struct LandingMovePlan {
    pub local_command: Option<Command>,
    pub other_commands: Vec<Command>,
    pub other_count: usize,
    pub affected_maps: Vec<Key>,
    pub new_landing_tiles: Vec<(i32, i32)>,
}

/// A pending question asking whether warps on other maps should move too.
#[derive(Debug)]
pub struct PendingLandingMove {
    pub form: FormId,
    pub doc: DocKey,
    pub local_command: Option<Command>,
    pub other_commands: Vec<Command>,
    pub affected_maps: Vec<Key>,
}

/// One tile offset tried for the return warp pair (same direction on both maps).
const OFFSETS: [(i32, i32); 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];

/// A planned return warp on the destination map.
#[derive(Debug, Clone)]
pub struct ReturnPlan {
    pub source_map: Key,
    pub source_layer: String,
    pub source_tile: (i32, i32),
    pub dest_map: Key,
    pub return_tile: (i32, i32),
    pub return_destination: (i32, i32),
    pub return_record: Record,
    pub dest_has_content: bool,
}

/// A pending map-record update for the source warp, applied together with the
/// return warp (one undo step over both maps).
#[derive(Debug, Clone)]
pub struct SourceEdit {
    pub map_key: Key,
    pub layer: String,
    pub changes: Vec<((i32, i32), Vec<Record>)>,
}

/// One deferred return-warp action waiting for the modal prompt.
#[derive(Debug, Clone)]
pub struct PendingReturnWarp {
    /// The modal prompt form (used by tests and review to target the dialog).
    #[allow(dead_code)]
    pub form: FormId,
    pub doc: DocKey,
    pub plan: ReturnPlan,
    pub source: Option<SourceEdit>,
    pub can_decline: bool,
}

/// Finds the warp entity on `tile`, if it has a destination map in the project.
pub fn warp_at(
    project: &Project,
    schema: &Schema,
    map: &CoreMapDocument,
    tile: (i32, i32),
) -> Option<WarpAt> {
    let def = entity_layer_by_role(schema, "warp")?;
    for record in entity_cell_records(map, def, tile.0, tile.1) {
        let Some(triple) = entity_coord_triples(def, &record)
            .into_iter()
            .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())
        else {
            continue;
        };
        let RefValue::Key(dest_map) = &triple.map else {
            continue;
        };
        if !project.map_documents.contains_key(dest_map) {
            continue;
        }
        return Some(WarpAt {
            layer: def.key.clone(),
            tile,
            dest_map: dest_map.clone(),
            dest_tile: (triple.x, triple.y),
            record,
        });
    }
    None
}

fn field_is_maps(field: &Field) -> bool {
    matches!(&field.reference, Some(FieldRef::Table(table)) if table == "maps")
}

fn find_warp_paths_in(
    fields: &[Field],
    record: &Record,
    prefix: &str,
) -> Option<(String, String, String)> {
    for map_field in fields {
        if !field_is_maps(map_field) {
            continue;
        }
        let mut group = None;
        let mut has_map_role = false;
        for role in map_field.roles_for(record) {
            if let eostudio_core::schema::Role::CoordMap(candidate_group) = role {
                has_map_role = true;
                group = candidate_group.clone();
                break;
            }
        }
        if !has_map_role {
            continue;
        }
        let x_field = fields.iter().find(|candidate| {
            candidate.roles_for(record).iter().any(|role| {
                matches!(role, eostudio_core::schema::Role::CoordX(candidate_group) if *candidate_group == group)
            })
        });
        let y_field = fields.iter().find(|candidate| {
            candidate.roles_for(record).iter().any(|role| {
                matches!(role, eostudio_core::schema::Role::CoordY(candidate_group) if *candidate_group == group)
            })
        });
        if let (Some(x_field), Some(y_field)) = (x_field, y_field) {
            return Some((
                format!("{prefix}{}", map_field.name),
                format!("{prefix}{}", x_field.name),
                format!("{prefix}{}", y_field.name),
            ));
        }
    }
    for field in fields {
        let FieldType::Struct(subfields) = &field.ty else {
            continue;
        };
        let Some(Value::Struct(inner)) = record.get(&field.name) else {
            continue;
        };
        let next_prefix = format!("{prefix}{}.", field.name);
        if let Some(paths) = find_warp_paths_in(subfields, inner, &next_prefix) {
            return Some(paths);
        }
    }
    None
}

/// Finds the warp destination map/x/y paths for an entity layer record.
pub fn warp_destination_paths(
    layer: &EntityLayerDef,
    record: &Record,
) -> Option<(String, String, String)> {
    find_warp_paths_in(&layer.fields, record, "")
}

/// Schema integer bounds for a nested record field path.
pub fn field_bounds_for_path(fields: &[Field], path: &str) -> (i64, i64) {
    let segments: Vec<&str> = path.split('.').collect();
    fn find(fields: &[Field], segments: &[&str]) -> Option<(i64, i64)> {
        let (first, rest) = segments.split_first()?;
        let field = fields.iter().find(|field| field.name == *first)?;
        if rest.is_empty() {
            return match &field.ty {
                FieldType::Int { min, max } => Some((*min, *max)),
                _ => None,
            };
        }
        match &field.ty {
            FieldType::Struct(subfields) => find(subfields, rest),
            _ => None,
        }
    }
    find(fields, &segments).unwrap_or((0, 64008))
}

fn set_warp_destination(
    record: &mut Record,
    layer: &EntityLayerDef,
    map_key: &Key,
    x: i32,
    y: i32,
) {
    let Some((map_path, x_path, y_path)) = warp_destination_paths(layer, record) else {
        return;
    };
    set_record_value_path(
        record,
        &layer.fields,
        &map_path,
        Value::Ref(RefValue::Key(map_key.clone())),
    );
    set_record_value_path(record, &layer.fields, &x_path, Value::Int(i64::from(x)));
    set_record_value_path(record, &layer.fields, &y_path, Value::Int(i64::from(y)));
}

fn has_entity_at(project: &Project, schema: &Schema, map_key: &Key, tile: (i32, i32)) -> bool {
    let Some(map) = project.map_documents.get(map_key) else {
        return false;
    };
    let Some(map_schema) = schema.map.as_ref() else {
        return false;
    };
    map_schema.entity_layers.iter().any(|layer| {
        entity_cell_records(map, layer, tile.0, tile.1)
            .iter()
            .any(|record| entity_coord(&layer.fields, record) == Some(tile))
    })
}

fn has_warp_at(map: &CoreMapDocument, schema: &Schema, tile: (i32, i32)) -> bool {
    let Some(def) = entity_layer_by_role(schema, "warp") else {
        return false;
    };
    !entity_cell_records(map, def, tile.0, tile.1).is_empty()
}

fn tile_blocked(map: &CoreMapDocument, schema: &Schema, tile: (i32, i32)) -> bool {
    schema
        .map
        .as_ref()
        .and_then(|map_schema| {
            map_schema.grid_layers.iter().find(|layer| {
                layer.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC)
            })
        })
        .is_some_and(|layer| grid_cell(map, &layer.key, tile.0, tile.1).is_some())
}

/// Whether `dest_map` already has a warp back to within two tiles of
/// `source_tile` on `source_map`.
fn has_return_warp_near(
    project: &Project,
    schema: &Schema,
    dest_map: &Key,
    source_map: &Key,
    source_tile: (i32, i32),
) -> bool {
    let Some(def) = entity_layer_by_role(schema, "warp") else {
        return false;
    };
    let Some(map) = project.map_documents.get(dest_map) else {
        return false;
    };
    let Some(map_schema) = schema.map.as_ref() else {
        return false;
    };
    let layer = map_schema
        .entity_layers
        .iter()
        .find(|layer| layer.key == def.key);
    let Some(layer) = layer else {
        return false;
    };
    for record in map.entity_layers.get(&def.key).into_iter().flatten() {
        let Some(triple) = entity_coord_triples(layer, record)
            .into_iter()
            .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())
        else {
            continue;
        };
        let RefValue::Key(target) = &triple.map else {
            continue;
        };
        if target == source_map
            && (triple.x - source_tile.0).abs() <= 2
            && (triple.y - source_tile.1).abs() <= 2
        {
            return true;
        }
    }
    false
}

/// Plans a return warp from a warp on `source_map` at `source_tile` with the
/// given kind-defining record and destination.
#[allow(clippy::too_many_arguments)]
pub fn plan_return_warp(
    project: &Project,
    schema: &Schema,
    source_map: &Key,
    source_layer: &str,
    source_tile: (i32, i32),
    source_kind_record: &Record,
    dest_map: &Key,
    dest_tile: (i32, i32),
) -> Option<ReturnPlan> {
    let source = project.map_documents.get(source_map)?;
    let dest = project.map_documents.get(dest_map)?;
    let source_w = map_width(source, schema);
    let source_h = map_height(source, schema);
    let dest_w = map_width(dest, schema);
    let dest_h = map_height(dest, schema);
    let in_map =
        |tile: (i32, i32), w: i32, h: i32| tile.0 >= 0 && tile.1 >= 0 && tile.0 <= w && tile.1 <= h;
    let candidates: Vec<(i32, i32)> = OFFSETS
        .into_iter()
        .filter(|(dx, dy)| {
            let back = (source_tile.0 + dx, source_tile.1 + dy);
            let there = (dest_tile.0 + dx, dest_tile.1 + dy);
            in_map(back, source_w, source_h) && in_map(there, dest_w, dest_h)
        })
        .collect();
    let preferred = candidates.iter().copied().find(|(dx, dy)| {
        let back = (source_tile.0 + dx, source_tile.1 + dy);
        let there = (dest_tile.0 + dx, dest_tile.1 + dy);
        !tile_blocked(source, schema, back)
            && !has_warp_at(source, schema, back)
            && !has_entity_at(project, schema, dest_map, there)
    });
    let (dx, dy) = preferred.or_else(|| candidates.first().copied())?;
    let return_tile = (dest_tile.0 + dx, dest_tile.1 + dy);
    let return_destination = (source_tile.0 + dx, source_tile.1 + dy);
    let layer = schema.entity_layer(source_layer)?;
    let mut return_record = source_kind_record.clone();
    set_entity_coord(layer, &mut return_record, return_tile.0, return_tile.1);
    set_warp_destination(
        &mut return_record,
        layer,
        source_map,
        return_destination.0,
        return_destination.1,
    );
    // The cloned record keeps the clicked warp's kind (open warp / door and its
    // key and level requirement); only its source and destination tiles differ.
    Some(ReturnPlan {
        source_map: source_map.clone(),
        source_layer: source_layer.to_owned(),
        source_tile,
        dest_map: dest_map.clone(),
        return_tile,
        return_destination,
        return_record,
        dest_has_content: has_entity_at(project, schema, dest_map, return_tile),
    })
}

fn replace_records_command(
    project: &Project,
    map_key: &Key,
    layer: &str,
    tile: (i32, i32),
    new_records: Vec<Record>,
) -> Option<Command> {
    let schema = project.map_schema()?;
    let def = schema.entity_layer(layer)?;
    let map = project.map_documents.get(map_key)?;
    let list = map
        .entity_layers
        .get(layer)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let old: Vec<(usize, Record)> = list
        .iter()
        .enumerate()
        .filter(|(_, record)| entity_coord(&def.fields, record) == Some(tile))
        .map(|(index, record)| (index, record.clone()))
        .collect();
    let start = old.first().map(|(index, _)| *index).unwrap_or(list.len());
    let new: Vec<(usize, Record)> = new_records
        .into_iter()
        .enumerate()
        .map(|(offset, mut record)| {
            set_entity_coord(def, &mut record, tile.0, tile.1);
            (start + offset, record)
        })
        .collect();
    if old.len() == new.len()
        && old
            .iter()
            .zip(new.iter())
            .all(|((_, left), (_, right))| left == right)
    {
        return None;
    }
    Some(Command::SetMapEntities {
        key: map_key.clone(),
        layer: layer.to_owned(),
        x: tile.0,
        y: tile.1,
        old,
        new,
    })
}

fn refresh_open_map_documents(app: &mut App, ui: &mut Ui<Msg>, keys: &[Key]) {
    let App {
        open,
        bitmaps,
        documents,
        ..
    } = app;
    let Some(open) = open.as_ref() else {
        return;
    };
    let Some(source) = bitmaps.as_ref() else {
        return;
    };
    for document in documents.iter_mut() {
        let DocKey::Map(key) = &document.key else {
            continue;
        };
        if !keys.contains(key) {
            continue;
        }
        let Some(map) = open.project.map_documents.get(key) else {
            continue;
        };
        if let Some(state) = document.map.as_mut() {
            crate::map_doc::refresh(ui, state, map, &open.project, source);
        }
    }
}

fn source_edit_command(project: &Project, source: &SourceEdit) -> Option<Command> {
    let mut commands = Vec::new();
    for (tile, records) in &source.changes {
        if let Some(command) = replace_records_command(
            project,
            &source.map_key,
            &source.layer,
            *tile,
            records.clone(),
        ) {
            commands.push(command);
        }
    }
    match commands.len() {
        0 => None,
        1 => commands.pop(),
        _ => Some(Command::Composite(commands)),
    }
}

/// Applies a return warp (and optional source destination change) as one undo
/// step on `active_doc`.
pub fn apply_return_warp(
    app: &mut App,
    ui: &mut Ui<Msg>,
    active_doc: &DocKey,
    plan: &ReturnPlan,
    source: Option<&SourceEdit>,
) -> bool {
    let mut commands = Vec::new();
    let Some(open) = app.open.as_ref() else {
        return false;
    };
    if let Some(source) = source
        && let Some(command) = source_edit_command(&open.project, source)
    {
        commands.push(command);
    }
    if let Some(command) = replace_records_command(
        &open.project,
        &plan.dest_map,
        &plan.source_layer,
        plan.return_tile,
        vec![plan.return_record.clone()],
    ) {
        commands.push(command);
    }
    let command = match commands.len() {
        0 => return false,
        1 => commands.remove(0),
        _ => Command::Composite(commands),
    };
    let command = Command::WithLabel {
        label: "Create return warp".to_owned(),
        command: Box::new(command),
    };
    if let Err(error) = app.execute_command(ui, active_doc, command, false) {
        crate::shell::status::set_message(ui, app.status, format!("Edit failed: {error}"));
        return false;
    }
    let keys = [plan.source_map.clone(), plan.dest_map.clone()];
    refresh_open_map_documents(app, ui, &keys);
    let dest_name = app
        .open
        .as_ref()
        .map(|open| crate::display::map_name(&open.project, &plan.dest_map))
        .unwrap_or_else(|| plan.dest_map.to_string());
    crate::shell::status::set_message(
        ui,
        app.status,
        format!(
            "Created return warp on {} at ({}, {})",
            dest_name, plan.return_tile.0, plan.return_tile.1
        ),
    );
    true
}

fn source_edit_from_map(
    app: &App,
    map_key: &Key,
    layer: &str,
    tile: (i32, i32),
    selected: usize,
    new_record: Record,
) -> Option<SourceEdit> {
    let open = app.open.as_ref()?;
    let schema = open.project.map_schema()?;
    let def = schema.entity_layer(layer)?;
    let map = open.project.map_documents.get(map_key)?;
    let mut records = entity_cell_records(map, def, tile.0, tile.1);
    if selected >= records.len() {
        return None;
    }
    records[selected] = new_record;
    Some(SourceEdit {
        map_key: map_key.clone(),
        layer: layer.to_owned(),
        changes: vec![(tile, records)],
    })
}

fn show_return_prompt(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    plan: ReturnPlan,
    source: Option<SourceEdit>,
) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let dest_name = crate::display::map_name(&open.project, &plan.dest_map);
    let source_name = crate::display::map_name(&open.project, &plan.source_map);
    let conflict = plan.dest_has_content;
    let can_decline = source.is_some();
    let width = 470;
    let height = if conflict { 190 } else { 158 };
    let mut lines = Vec::new();
    lines.push(format!(
        "Create a return warp on {dest_name} at ({}, {}) back to {source_name} at ({}, {})?",
        plan.return_tile.0,
        plan.return_tile.1,
        plan.return_destination.0,
        plan.return_destination.1
    ));
    if conflict {
        lines.push(format!(
            "The tile ({}, {}) on {dest_name} already has something on it. Its warp will be replaced; other things on the tile stay.",
            plan.return_tile.0, plan.return_tile.1
        ));
    }
    let mut form = ui
        .form()
        .caption("Create Return Warp")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(|result| Msg::Map(MapMsg::ReturnWarpResult { result }));
    for (index, line) in lines.iter().enumerate() {
        form.add(
            Label::new(line.clone())
                .show_accel_char(false)
                .word_wrap(true)
                .auto_size(false)
                .bounds(16, 14 + index as i32 * 38, width - 32, 36),
        );
    }
    let buttons_y = height - 35;
    let cancel_w = 80;
    let ok_w = 130;
    let cancel_x = width - 16 - cancel_w;
    let ok_x = cancel_x - 8 - ok_w;
    let ok = form.add(
        Button::new("&Create Return Warp")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(ok_x, buttons_y, ok_w, 23),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(cancel_x, buttons_y, cancel_w, 23),
    );
    if can_decline {
        form.add(
            Button::new("&Only This Warp")
                .modal_result(ModalResult::No)
                .bounds(ok_x - 8 - 130, buttons_y, 130, 23),
        );
    }
    form.ui().focus(if conflict { cancel } else { ok });
    let form_id = form.id();
    app.pending_return_warp = Some(PendingReturnWarp {
        form: form_id,
        doc: doc.clone(),
        plan,
        source,
        can_decline,
    });
}

/// Right-click menu action: create a return warp for the warp at `tile`.
pub fn create_return_warp_request(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    tile: (i32, i32),
) -> bool {
    let DocKey::Map(map_key) = doc_key else {
        return false;
    };
    let Some(plan) = (|| {
        let open = app.open.as_ref()?;
        let schema = open.project.map_schema()?;
        let map = open.project.map_documents.get(map_key)?;
        let warp = warp_at(&open.project, schema, map, tile)?;
        plan_return_warp(
            &open.project,
            schema,
            map_key,
            &warp.layer,
            warp.tile,
            &warp.record,
            &warp.dest_map,
            warp.dest_tile,
        )
    })() else {
        crate::shell::status::set_message(ui, app.status, "No warp destination to return to");
        return false;
    };
    if plan.dest_has_content {
        show_return_prompt(app, ui, doc_key, plan, None);
        true
    } else {
        apply_return_warp(app, ui, doc_key, &plan, None)
    }
}

/// Builds a source edit for every warp in the doorway group containing the
/// selected warp, moving each landing tile by the same offset so adjacent
/// landing tiles keep their arrangement.
#[allow(clippy::too_many_arguments)]
fn source_group_edit(
    project: &Project,
    schema: &Schema,
    source_map: &Key,
    layer: &EntityLayerDef,
    map: &CoreMapDocument,
    source_tile: (i32, i32),
    selected: usize,
    dest_map: &Key,
    dest_tile: (i32, i32),
) -> Option<SourceEdit> {
    let records = entity_layer_records(map, &layer.key);
    let selected_global = records
        .iter()
        .enumerate()
        .filter(|(_, record)| entity_coord(&layer.fields, record) == Some(source_tile))
        .nth(selected)?
        .0;
    let groups = map_warp_groups(project, schema, source_map, map);
    let group = groups.group(groups.group_of(selected_global)?)?;
    if group.warps.len() <= 1 {
        return None;
    }
    let old_record = records.get(selected_global)?;
    let old_triple = entity_coord_triples(layer, old_record)
        .into_iter()
        .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())?;
    let old_tile = (old_triple.x, old_triple.y);
    let delta = (dest_tile.0 - old_tile.0, dest_tile.1 - old_tile.1);
    let group_warps: HashSet<usize> = group.warps.iter().copied().collect();
    let group_tiles: BTreeSet<(i32, i32)> = group.source_tiles.iter().copied().collect();
    let mut changes: BTreeMap<(i32, i32), Vec<Record>> = BTreeMap::new();
    for &tile in &group_tiles {
        changes.insert(tile, entity_cell_records(map, layer, tile.0, tile.1));
    }
    let mut local_index: HashMap<(i32, i32), usize> = HashMap::new();
    for (global_index, record) in records.iter().enumerate() {
        let Some(tile) = entity_coord(&layer.fields, record) else {
            continue;
        };
        if !group_tiles.contains(&tile) {
            continue;
        }
        let position = local_index.entry(tile).or_insert(0);
        let change = changes.get_mut(&tile)?;
        let slot = change.get_mut(*position)?;
        *position += 1;
        if !group_warps.contains(&global_index) {
            continue;
        }
        let triple = entity_coord_triples(layer, record)
            .into_iter()
            .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())?;
        let new_tile = (triple.x + delta.0, triple.y + delta.1);
        let mut updated = record.clone();
        set_warp_destination(&mut updated, layer, dest_map, new_tile.0, new_tile.1);
        *slot = updated;
    }
    Some(SourceEdit {
        map_key: source_map.clone(),
        layer: layer.key.clone(),
        changes: changes.into_iter().collect(),
    })
}

/// Called after the coordinate picker picked a warp destination while editing
/// an existing warp in place: offers (or directly creates) a return warp in
/// the same undo step as the destination change, or just changes the
/// destination when declined.
#[allow(clippy::too_many_arguments)]
pub fn destination_picked(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    layer_key: &str,
    map_path: &str,
    x_path: &str,
    y_path: &str,
    dest_map: &Key,
    dest_tile: (i32, i32),
    scope: WarpDestinationScope,
) -> bool {
    let DocKey::Map(source_map) = doc_key else {
        return false;
    };
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let source_selection = app.documents[index]
        .map
        .as_ref()
        .and_then(|doc| doc.edit.editing.as_ref())
        .filter(|editing| editing.layer == layer_key)
        .map(|editing| (editing.tile, editing.stamp.selected));
    let Some((source_tile, selected)) = source_selection else {
        return false;
    };
    let plan = (|| {
        let open = app.open.as_ref()?;
        let schema = open.project.map_schema()?;
        let layer = schema.entity_layer(layer_key)?;
        let map = open.project.map_documents.get(source_map)?;
        let mut new_record = app.documents[index]
            .map
            .as_ref()?
            .edit
            .editing
            .as_ref()?
            .stamp
            .selected_record()?
            .clone();
        set_record_value_path(
            &mut new_record,
            &layer.fields,
            map_path,
            Value::Ref(RefValue::Key(dest_map.clone())),
        );
        set_record_value_path(
            &mut new_record,
            &layer.fields,
            x_path,
            Value::Int(i64::from(dest_tile.0)),
        );
        set_record_value_path(
            &mut new_record,
            &layer.fields,
            y_path,
            Value::Int(i64::from(dest_tile.1)),
        );
        let source = if scope == WarpDestinationScope::Doorway {
            source_group_edit(
                &open.project,
                schema,
                source_map,
                layer,
                map,
                source_tile,
                selected,
                dest_map,
                dest_tile,
            )
            .or_else(|| {
                source_edit_from_map(
                    app,
                    source_map,
                    layer_key,
                    source_tile,
                    selected,
                    new_record.clone(),
                )
            })
        } else {
            source_edit_from_map(
                app,
                source_map,
                layer_key,
                source_tile,
                selected,
                new_record.clone(),
            )
        };
        let kind_record = entity_cell_records(map, layer, source_tile.0, source_tile.1)
            .get(selected)
            .cloned()
            .unwrap_or(new_record);
        let plan = plan_return_warp(
            &open.project,
            schema,
            source_map,
            layer_key,
            source_tile,
            &kind_record,
            dest_map,
            dest_tile,
        );
        Some((source, plan))
    })();
    let Some((source, plan)) = plan else {
        return false;
    };
    match plan {
        Some(plan) => {
            let existing_back = app.open.as_ref().is_some_and(|open| {
                open.project.map_schema().is_some_and(|schema| {
                    has_return_warp_near(
                        &open.project,
                        schema,
                        &plan.dest_map,
                        &plan.source_map,
                        plan.source_tile,
                    )
                })
            });
            if existing_back {
                return apply_source_edit(app, ui, index, source.as_ref());
            }
            if plan.dest_has_content || source.is_some() {
                show_return_prompt(app, ui, doc_key, plan, source);
                true
            } else {
                false
            }
        }
        None => apply_source_edit(app, ui, index, source.as_ref()),
    }
}

fn apply_source_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    index: usize,
    source: Option<&SourceEdit>,
) -> bool {
    let Some(source) = source else {
        return false;
    };
    let doc_key = app.documents[index].key.clone();
    let Some((command, label)) = app.open.as_ref().and_then(|open| {
        let command = source_edit_command(&open.project, source)?;
        let schema = open.project.map_schema()?;
        let def = schema.entity_layer(&source.layer)?;
        Some((
            command,
            format!(
                "Edit {}",
                crate::map_edit::entity_edit::singular_layer_name(def)
            ),
        ))
    }) else {
        return false;
    };
    let command = Command::WithLabel {
        label,
        command: Box::new(command),
    };
    let applied = app.execute_command(ui, &doc_key, command, false).is_ok();
    if applied {
        crate::map_edit::entity_edit::sync_from_map(app, index);
        crate::map_edit::refresh_document_editor(app, ui, index, true);
    }
    applied
}

fn moved_landing_command(
    project: &Project,
    schema: &Schema,
    source_map: &Key,
    target_map: &Key,
    landing_tiles: &[(i32, i32)],
    delta: (i32, i32),
) -> Option<(Command, usize)> {
    let layer = entity_layer_by_role(schema, "warp")?;
    let map = project.map_documents.get(source_map)?;
    let records = entity_layer_records(map, &layer.key);
    let old = records.to_vec();
    let mut new_records = old.clone();
    let mut changed = 0usize;
    for record in &mut new_records {
        let Some(triple) = entity_coord_triples(layer, record)
            .into_iter()
            .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())
        else {
            continue;
        };
        if triple.map != RefValue::Key(target_map.clone())
            || !landing_tiles.contains(&(triple.x, triple.y))
        {
            continue;
        }
        let new_tile = (triple.x + delta.0, triple.y + delta.1);
        set_warp_destination(record, layer, target_map, new_tile.0, new_tile.1);
        changed += 1;
    }
    if changed == 0 {
        return None;
    }
    let command = Command::SetMapEntityTiles {
        key: source_map.clone(),
        layer: layer.key.clone(),
        old,
        new: new_records,
    };
    Some((command, changed))
}

/// Plans moving the local landing tiles of a warp group by `delta`, plus any
/// warps on other maps that land on those tiles.
pub fn plan_landing_move(
    project: &Project,
    schema: &Schema,
    map_key: &Key,
    landing_tiles: &[(i32, i32)],
    delta: (i32, i32),
) -> LandingMovePlan {
    let mut local_command = None;
    let mut other_commands = Vec::new();
    let mut other_count = 0usize;
    let mut affected_maps = Vec::new();
    if let Some((command, _)) =
        moved_landing_command(project, schema, map_key, map_key, landing_tiles, delta)
    {
        local_command = Some(command);
        affected_maps.push(map_key.clone());
    }
    let mut keys: Vec<&Key> = project.map_documents.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        if key == map_key {
            continue;
        }
        if let Some((command, count)) =
            moved_landing_command(project, schema, key, map_key, landing_tiles, delta)
        {
            other_commands.push(command);
            other_count += count;
            affected_maps.push(key.clone());
        }
    }
    let mut new_landing_tiles: Vec<(i32, i32)> = landing_tiles
        .iter()
        .map(|tile| (tile.0 + delta.0, tile.1 + delta.1))
        .collect();
    new_landing_tiles.sort_unstable();
    new_landing_tiles.dedup();
    LandingMovePlan {
        local_command,
        other_commands,
        other_count,
        affected_maps,
        new_landing_tiles,
    }
}

fn set_landing_preview(app: &mut App, doc_key: &DocKey, tiles: Option<Vec<(i32, i32)>>) {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return;
    };
    if let Some(doc) = app.documents[index].map.as_mut() {
        doc.warp_landing_preview = tiles;
    }
}

fn apply_landing_commands(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    commands: Vec<Command>,
) -> bool {
    let commands: Vec<Command> = commands
        .into_iter()
        .filter(|command| {
            let open = app.open.as_ref();
            open.is_some_and(|open| command.validate(&open.project).is_ok())
        })
        .collect();
    if commands.is_empty() {
        return false;
    }
    let command = match commands.len() {
        1 => commands.into_iter().next().expect("one command"),
        _ => Command::Composite(commands),
    };
    let command = Command::WithLabel {
        label: "Move warp landing".to_owned(),
        command: Box::new(command),
    };
    let applied = app.execute_command(ui, doc_key, command, false).is_ok();
    if !applied {
        return false;
    }
    if let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    {
        crate::map_edit::entity_edit::sync_from_map(app, index);
        crate::map_edit::refresh_document_editor(app, ui, index, true);
    }
    true
}

/// Applies a landing move, asking first when warps on other maps land on the
/// same tiles unless `ask` is false.
pub fn begin_landing_move(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    map_key: &Key,
    plan: LandingMovePlan,
) -> bool {
    if plan.other_count == 0 {
        set_landing_preview(app, doc_key, None);
        let commands: Vec<Command> = plan.local_command.into_iter().collect();
        let applied = apply_landing_commands(app, ui, doc_key, commands);
        if applied {
            crate::shell::status::set_message(ui, app.status, "Moved warp landing");
        }
        return applied;
    }
    let mut forms = ui.form();
    let width = 420;
    let height = 116;
    let message = if plan.other_count == 1 {
        "1 warp on other maps also lands here. Move it too?".to_owned()
    } else {
        format!(
            "{} warps on other maps also land here. Move them too?",
            plan.other_count
        )
    };
    forms = forms
        .caption("Move Other Warps")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(|result| Msg::Map(MapMsg::LandingMoveResult { result }));
    forms.add(
        Label::new(message)
            .show_accel_char(false)
            .word_wrap(true)
            .auto_size(false)
            .bounds(16, 16, width - 32, 42),
    );
    let no_x = width - 16 - 80;
    let yes_x = no_x - 8 - 80;
    let yes = forms.add(
        Button::new("&Yes")
            .default(true)
            .modal_result(ModalResult::Yes)
            .bounds(yes_x, height - 35, 80, 23),
    );
    let _ = forms.add(
        Button::new("&No")
            .cancel(true)
            .modal_result(ModalResult::No)
            .bounds(no_x, height - 35, 80, 23),
    );
    forms.ui().focus(yes);
    let form_id = forms.id();
    app.pending_landing_move = Some(PendingLandingMove {
        form: form_id,
        doc: doc_key.clone(),
        local_command: plan.local_command,
        other_commands: plan.other_commands,
        affected_maps: plan.affected_maps,
    });
    let _ = map_key;
    true
}

/// Answers the pending "move warps on other maps too?" prompt.
pub fn handle_landing_move_result(app: &mut App, ui: &mut Ui<Msg>, result: ModalResult) -> bool {
    let Some(pending) = app.pending_landing_move.take() else {
        return false;
    };
    ui.close(pending.form);
    let mut commands = Vec::new();
    match result {
        ModalResult::Yes => {
            if let Some(command) = pending.local_command {
                commands.push(command);
            }
            commands.extend(pending.other_commands);
        }
        ModalResult::No => {
            if let Some(command) = pending.local_command {
                commands.push(command);
            }
        }
        _ => {
            set_landing_preview(app, &pending.doc, None);
            crate::map_edit::refresh_overlay_at(
                app,
                ui,
                app.documents
                    .iter()
                    .position(|document| document.key == pending.doc)
                    .unwrap_or(0),
            );
            return false;
        }
    }
    set_landing_preview(app, &pending.doc, None);
    let applied = apply_landing_commands(app, ui, &pending.doc, commands);
    if applied {
        crate::shell::status::set_message(ui, app.status, "Moved warp landing");
        refresh_open_map_documents(app, ui, &pending.affected_maps);
    }
    applied
}

/// Answers the pending return-warp prompt.
pub fn handle_prompt_result(app: &mut App, ui: &mut Ui<Msg>, result: ModalResult) -> bool {
    let Some(pending) = app.pending_return_warp.take() else {
        return false;
    };
    ui.close(pending.form);
    match result {
        ModalResult::Ok => {
            let ok = apply_return_warp(
                app,
                ui,
                &pending.doc,
                &pending.plan,
                pending.source.as_ref(),
            );
            if let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == pending.doc)
            {
                crate::map_edit::entity_edit::sync_from_map(app, index);
                crate::map_edit::refresh_document_editor(app, ui, index, true);
            }
            ok
        }
        ModalResult::No if pending.can_decline => {
            if let Some(source) = pending.source.as_ref()
                && let Some(open) = app.open.as_ref()
                && let Some(command) = source_edit_command(&open.project, source)
            {
                let _ = open;
                let ok = app
                    .execute_command(ui, &pending.doc, command, false)
                    .is_ok();
                if let Some(index) = app
                    .documents
                    .iter()
                    .position(|document| document.key == pending.doc)
                {
                    crate::map_edit::entity_edit::sync_from_map(app, index);
                    crate::map_edit::refresh_document_editor(app, ui, index, true);
                }
                return ok;
            }
            false
        }
        _ => false,
    }
}
