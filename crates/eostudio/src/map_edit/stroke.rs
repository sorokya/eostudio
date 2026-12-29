//! Painting strokes: Brush, Eraser, Fill Bucket and Eye Dropper on the active
//! layer, with one `Command::Composite` per stroke (M7 D26, D33).

use std::collections::{HashMap, HashSet, VecDeque};

use bevel::{MouseButton, MouseEvent, MouseKind, Ui};

use eostudio_core::edit::Command;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_amount_field, entity_coord, entity_coord_triples,
    enum_value_i32, graphic_cell, grid_cell, layer_fill_tile, map_height, map_width,
    set_entity_coord,
};
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{EntityLayerDef, Schema};

use crate::app::App;
use crate::documents::DocKey;
use crate::map_edit::layers::LayerId;
use crate::map_edit::select::Selection;
use crate::map_edit::tools::Tool;
use crate::map_edit::{ActiveStroke, mix_pick, paint_block_reason};
use crate::msg::Msg;

pub(crate) enum PaintTarget {
    Graphic {
        layer: String,
        base: i32,
        mix: Vec<i32>,
    },
    Grid {
        layer: String,
        enum_name: String,
        base: i32,
        mix: Vec<i32>,
    },
    Entity {
        layer: EntityLayerDef,
        records: Vec<Record>,
    },
}

fn pick_mix(base: i32, mix: &[i32], tile: (i32, i32)) -> i32 {
    if mix.is_empty() {
        base
    } else {
        mix_pick(mix, tile)
    }
}

fn grid_value_for(schema: &Schema, enum_name: &str, value: i32) -> Value {
    schema
        .enum_def(enum_name)
        .and_then(|definition| definition.variant(i64::from(value)))
        .map(|variant| Value::Enum(variant.to_owned()))
        .unwrap_or(Value::Int(i64::from(value)))
}

pub(crate) struct PaintSpec {
    pub target: PaintTarget,
    pub erasing: bool,
}

/// When the active layer is Warps and the brush has no valid destination map,
/// opens the landing-tile picker instead of placing an invalid warp.
fn open_warp_destination_picker_if_missing(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    index: usize,
) -> bool {
    let Some(layer) = app
        .documents
        .get(index)
        .and_then(|document| document.map.as_ref())
        .map(|doc| doc.edit.active_layer.clone())
    else {
        return false;
    };
    let LayerId::Entity(layer_key) = layer else {
        return false;
    };
    let Some(open) = app.open.as_ref() else {
        return false;
    };
    let Some(schema) = open.project.map_schema() else {
        return false;
    };
    let Some(def) = schema.entity_layer(&layer_key) else {
        return false;
    };
    if def.role.as_deref() != Some("warp") {
        return false;
    }
    let Some(record) = app.documents[index]
        .map
        .as_ref()
        .and_then(|doc| doc.edit.stamp(&layer_key))
        .and_then(|stamp| stamp.selected_record())
        .cloned()
    else {
        return false;
    };
    let has_destination = entity_coord_triples(def, &record)
        .into_iter()
        .find(|triple| triple.table.as_deref() == Some("maps") || triple.table.is_none())
        .is_some_and(|triple| match &triple.map {
            eostudio_core::record::RefValue::Key(key) => {
                open.project.map_documents.contains_key(key)
            }
            _ => false,
        });
    if has_destination {
        return false;
    }
    let Some((map_path, x_path, y_path)) =
        crate::map_edit::warps::warp_destination_paths(def, &record)
    else {
        return false;
    };
    let x_bounds = crate::map_edit::warps::field_bounds_for_path(&def.fields, &x_path);
    let y_bounds = crate::map_edit::warps::field_bounds_for_path(&def.fields, &y_path);
    let doc_key = doc_key.clone();
    let layer_key = def.key.clone();
    app.open_map_stamp_picker(
        ui, &doc_key, &layer_key, &map_path, &x_path, &y_path, x_bounds, y_bounds,
    );
    true
}

/// Handles left-button painting events for a map document. Returns whether an
/// editing stroke handled the event (navigation still runs afterwards).
pub fn handle_mouse(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, event: MouseEvent) {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return;
    };
    let (tile, tool) = {
        let Some(doc) = app.documents[index].map.as_ref() else {
            return;
        };
        (
            doc.tile_at_point((event.position.x, event.position.y)),
            doc.edit.tool,
        )
    };
    if let Some(doc) = app.documents[index].map.as_mut() {
        doc.edit.shift_held = event.modifiers.shift;
    }
    match event.kind {
        MouseKind::Down(MouseButton::Left) => {
            // Finish any live stroke before starting another action.
            finalize_stroke(app, ui, index);
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.last_click_paint = None;
            }
            if tool == Tool::Brush
                && open_warp_destination_picker_if_missing(app, ui, doc_key, index)
            {
                return;
            }
            if let Some(reason) = paint_block_reason_for(app, index) {
                crate::shell::status::set_message(ui, app.status, reason);
                crate::map_edit::refresh_overlay_at(app, ui, index);
                return;
            }
            let undo_cursor_before = app.documents[index].undo.cursor();
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.last_click_paint = matches!(tool, Tool::Brush | Tool::Eraser | Tool::Fill)
                    .then_some(crate::map_edit::LastClickPaint {
                        tile,
                        undo_cursor_before,
                    });
            }
            match tool {
                Tool::Fill => {
                    let Some(tile) =
                        fill_bounds_contains(app, &app.documents[index].key, tile).then_some(tile)
                    else {
                        return;
                    };
                    fill_at(app, ui, index, tile);
                }
                Tool::EyeDropper => pick_at(app, ui, index, tile),
                Tool::Brush | Tool::Eraser => {
                    let last_painted = app.documents[index]
                        .map
                        .as_ref()
                        .and_then(|doc| doc.edit.last_painted_tile);
                    if let Some(doc) = app.documents[index].map.as_mut() {
                        doc.edit.active_stroke = Some(ActiveStroke {
                            tool,
                            last_tile: Some(tile),
                            commands: Vec::new(),
                        });
                    }
                    let tiles = if event.modifiers.shift
                        && let Some(from) = last_painted
                    {
                        let mut line = vec![from];
                        line.extend(line_tiles(from, tile));
                        line
                    } else {
                        vec![tile]
                    };
                    let erasing = tool == Tool::Eraser;
                    paint_tiles(app, ui, index, &tiles, erasing, true);
                    if let Some(doc) = app.documents[index].map.as_mut() {
                        doc.edit.last_painted_tile = Some(tile);
                    }
                }
                Tool::Select => {}
            }
        }
        MouseKind::Move if event.buttons.left => {
            let active = app.documents[index]
                .map
                .as_ref()
                .and_then(|doc| doc.edit.active_stroke.as_ref())
                .map(|stroke| (stroke.tool, stroke.last_tile))
                .filter(|(tool, _)| matches!(tool, Tool::Brush | Tool::Eraser));
            if let Some((tool, Some(last))) = active
                && last != tile
            {
                let line = line_tiles(last, tile);
                paint_tiles(app, ui, index, &line, tool == Tool::Eraser, true);
                if let Some(doc) = app.documents[index].map.as_mut()
                    && let Some(stroke) = doc.edit.active_stroke.as_mut()
                {
                    stroke.last_tile = Some(tile);
                    doc.edit.last_painted_tile = Some(tile);
                }
            }
        }
        MouseKind::Move | MouseKind::Leave => {
            // A move without the left button (or leaving the viewport while
            // the capture was lost) ends a live stroke.
            if app.documents[index]
                .map
                .as_ref()
                .is_some_and(|doc| doc.edit.active_stroke.is_some())
            {
                finalize_stroke(app, ui, index);
            }
        }
        MouseKind::Up(MouseButton::Left) => {
            finalize_stroke(app, ui, index);
        }
        _ => {}
    }
}

fn paint_block_reason_for(app: &App, index: usize) -> Option<String> {
    let open = app.open.as_ref()?;
    let schema = open.project.map_schema()?;
    let doc = app.documents.get(index)?.map.as_ref()?;
    paint_block_reason(schema, &doc.edit)
}

fn fill_bounds_contains(app: &App, doc_key: &DocKey, tile: (i32, i32)) -> bool {
    let DocKey::Map(map_key) = doc_key else {
        return false;
    };
    let Some(open) = app.open.as_ref() else {
        return false;
    };
    let Some(schema) = open.project.map_schema() else {
        return false;
    };
    let Some(map) = open.project.map_documents.get(map_key) else {
        return false;
    };
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    in_bounds(tile, width, height)
}

fn in_bounds(tile: (i32, i32), width: i32, height: i32) -> bool {
    tile.0 >= 0 && tile.1 >= 0 && tile.0 <= width && tile.1 <= height
}

pub(crate) fn line_tiles(from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let steps = dx.abs().max(dy.abs());
    if steps == 0 {
        return vec![to];
    }
    let mut out = Vec::with_capacity(steps as usize);
    for step in 1..=steps {
        let x = from.0 + (dx * step) / steps;
        let y = from.1 + (dy * step) / steps;
        let tile = (x, y);
        if out.last() != Some(&tile) {
            out.push(tile);
        }
    }
    out
}

pub(crate) fn paint_spec_for(
    edit: &crate::map_edit::EditState,
    schema: &Schema,
) -> Option<PaintSpec> {
    let tool = edit.tool;
    let erasing = tool == Tool::Eraser;
    let target = match &edit.active_layer {
        LayerId::Graphic(layer) => PaintTarget::Graphic {
            layer: layer.clone(),
            base: edit.graphic_selected(layer),
            mix: edit.graphic_mix(layer).to_vec(),
        },
        LayerId::Grid(layer) => {
            let def = schema.grid_layer(layer)?;
            PaintTarget::Grid {
                layer: layer.clone(),
                enum_name: def.enum_name.clone(),
                base: edit.grid_selected(layer),
                mix: edit.grid_mix(layer).to_vec(),
            }
        }
        LayerId::Entity(layer) => {
            let def = schema.entity_layer(layer)?.clone();
            let mut records = edit
                .stamp(layer)
                .map(|stamp| stamp.records.clone())
                .unwrap_or_default();
            if !def.stack && records.len() > 1 {
                records.truncate(1);
            }
            PaintTarget::Entity {
                layer: def,
                records,
            }
        }
    };
    Some(PaintSpec { target, erasing })
}

fn build_paint_spec(app: &App, index: usize) -> Option<(eostudio_core::keys::Key, PaintSpec)> {
    let DocKey::Map(map_key) = &app.documents.get(index)?.key else {
        return None;
    };
    let doc = app.documents[index].map.as_ref()?;
    let open = app.open.as_ref()?;
    let schema = open.project.map_schema()?;
    Some((map_key.clone(), paint_spec_for(&doc.edit, schema)?))
}

fn paint_tiles(
    app: &mut App,
    ui: &mut Ui<Msg>,
    index: usize,
    tiles: &[(i32, i32)],
    erasing: bool,
    record_in_stroke: bool,
) {
    let Some((map_key, mut spec)) = build_paint_spec(app, index) else {
        return;
    };
    spec.erasing = erasing;
    let (width, height, shape_offsets) = {
        let Some(doc) = app.documents[index].map.as_ref() else {
            return;
        };
        let Some(open) = app.open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(&map_key) else {
            return;
        };
        (
            map_width(map, schema),
            map_height(map, schema),
            doc.edit.shape.offsets(),
        )
    };
    let mut cells: Vec<(i32, i32)> = Vec::new();
    let mut seen: HashSet<(i32, i32)> = HashSet::new();
    for &(x, y) in tiles {
        for (dx, dy) in &shape_offsets {
            let cell = (x + dx, y + dy);
            if in_bounds(cell, width, height) && seen.insert(cell) {
                cells.push(cell);
            }
        }
    }
    if cells.is_empty() {
        return;
    }
    let grid_values: HashMap<(i32, i32), Value> = {
        let schema = app.open.as_ref().and_then(|open| open.project.map_schema());
        match (&spec.target, schema) {
            (
                PaintTarget::Grid {
                    enum_name,
                    base,
                    mix,
                    ..
                },
                Some(schema),
            ) => cells
                .iter()
                .map(|&tile| {
                    (
                        tile,
                        grid_value_for(schema, enum_name, pick_mix(*base, mix, tile)),
                    )
                })
                .collect(),
            _ => HashMap::new(),
        }
    };
    let result = app.edit_project(|project, refs| {
        let mut commands = Vec::new();
        for tile in &cells {
            let Some(command) = build_cell_command(project, &map_key, &spec, *tile, &grid_values)
            else {
                continue;
            };
            command.validate(project)?;
            command.apply(project, refs)?;
            commands.push(command);
        }
        Ok::<Vec<Command>, eostudio_core::edit::EditError>(commands)
    });
    let commands = match result {
        Some(Ok(commands)) => commands,
        Some(Err(error)) => {
            crate::shell::status::set_message(ui, app.status, format!("Edit failed: {error}"));
            return;
        }
        None => return,
    };
    if commands.is_empty() {
        return;
    }
    if record_in_stroke
        && let Some(doc) = app.documents[index].map.as_mut()
        && let Some(stroke) = doc.edit.active_stroke.as_mut()
    {
        stroke.commands.extend(commands.clone());
    }
    record_recent(app, index, &spec, &cells);
    refresh_scene(app, ui, index, &map_key);
}

fn record_recent(app: &mut App, index: usize, spec: &PaintSpec, cells: &[(i32, i32)]) {
    if spec.erasing {
        return;
    }
    let Some(doc) = app.documents[index].map.as_mut() else {
        return;
    };
    match &spec.target {
        PaintTarget::Graphic { layer, base, mix } => {
            let values: Vec<i32> = cells
                .iter()
                .map(|tile| pick_mix(*base, mix, *tile))
                .collect();
            doc.edit.record_recent_graphics(layer, values);
        }
        PaintTarget::Grid {
            layer, base, mix, ..
        } => {
            let values: Vec<i32> = cells
                .iter()
                .map(|tile| pick_mix(*base, mix, *tile))
                .collect();
            doc.edit.record_recent_grid(layer, values);
        }
        PaintTarget::Entity { .. } => {}
    }
}

fn build_cell_command(
    project: &eostudio_core::project::Project,
    map_key: &eostudio_core::keys::Key,
    spec: &PaintSpec,
    tile: (i32, i32),
    grid_values: &HashMap<(i32, i32), Value>,
) -> Option<Command> {
    let map = project.map_documents.get(map_key)?;
    let (x, y) = tile;
    match &spec.target {
        PaintTarget::Graphic { layer, base, mix } => {
            let old = graphic_cell(map, layer, x, y);
            // The Ground layer's blank tile is an EXPLICIT 0: it overrides
            // the map's fill tile and renders empty/background (eo-verity
            // client/game-0.3.29k/Mapprotection.cpp:184-188,303-321;
            // TMainForm.cpp:1566-1570). Only the Eraser removes the entry so
            // the fill tile shows again.
            let new = if spec.erasing {
                None
            } else {
                Some(pick_mix(*base, mix, tile))
            };
            (old != new).then(|| Command::SetMapGraphicTile {
                key: map_key.clone(),
                layer: layer.clone(),
                x,
                y,
                old,
                new,
            })
        }
        PaintTarget::Grid { layer, .. } => {
            let old = grid_cell(map, layer, x, y);
            let new = if spec.erasing {
                None
            } else {
                grid_values.get(&tile).cloned()
            };
            (old != new).then(|| Command::SetMapGridTile {
                key: map_key.clone(),
                layer: layer.clone(),
                x,
                y,
                old,
                new,
            })
        }
        PaintTarget::Entity { layer, records } => {
            let list = map.entity_layers.get(&layer.key).map(Vec::as_slice)?;
            let old: Vec<(usize, Record)> = list
                .iter()
                .enumerate()
                .filter(|(_, record)| entity_coord(&layer.fields, record) == Some((x, y)))
                .map(|(index, record)| (index, record.clone()))
                .collect();
            let new_records: Vec<Record> = if spec.erasing {
                Vec::new()
            } else {
                records
                    .iter()
                    .cloned()
                    .map(|mut record| {
                        set_entity_coord(layer, &mut record, x, y);
                        record
                    })
                    .collect()
            };
            let old_values: Vec<&Record> = old.iter().map(|(_, record)| record).collect();
            if old_values.len() == new_records.len()
                && old_values
                    .iter()
                    .zip(new_records.iter())
                    .all(|(left, right)| *left == right)
            {
                return None;
            }
            let start = old.first().map(|(index, _)| *index).unwrap_or(list.len());
            let new: Vec<(usize, Record)> = new_records
                .into_iter()
                .enumerate()
                .map(|(offset, record)| (start + offset, record))
                .collect();
            Some(Command::SetMapEntities {
                key: map_key.clone(),
                layer: layer.key.clone(),
                x,
                y,
                old,
                new,
            })
        }
    }
}

pub(crate) fn finalize_stroke(app: &mut App, ui: &mut Ui<Msg>, index: usize) {
    let commands = app
        .documents
        .get_mut(index)
        .and_then(|document| document.map.as_mut())
        .and_then(|doc| doc.edit.active_stroke.take())
        .map(|stroke| stroke.commands)
        .unwrap_or_default();
    if commands.is_empty() {
        return;
    }
    let composite = Command::Composite(commands);
    let map_key = match app.documents.get(index).map(|document| &document.key) {
        Some(DocKey::Map(key)) => Some(key.clone()),
        _ => None,
    };
    let Some(document) = app.documents.get_mut(index) else {
        return;
    };
    document.undo.push(composite, false);
    document.dirty = !document.undo.is_clean_at(document.save_point);
    let panel = document.panel;
    let dirty = document.dirty;
    ui.set_panel_dirty(panel, dirty);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    if let Some(map_key) = map_key {
        app.schedule_validation(
            ui,
            Some(eostudio_core::edit::RecordRef::new("maps", map_key)),
            false,
        );
    } else {
        app.schedule_validation(ui, None, false);
    }
}

impl App {
    /// One-line entry point for app actions that must finish live map strokes
    /// first (undo/redo, save, close, tab switch, tool change).
    pub(crate) fn finish_live_map_strokes(&mut self, ui: &mut Ui<Msg>) {
        finish_live_strokes(self, ui);
    }
}

/// Finishes every map document's live stroke as one undo step before an
/// action that must not leave it open (undo/redo, save, close, tab switch,
/// tool or layer change).
pub(crate) fn finish_live_strokes(app: &mut App, ui: &mut Ui<Msg>) {
    for index in 0..app.documents.len() {
        if app.documents[index]
            .map
            .as_ref()
            .is_some_and(|doc| doc.edit.active_stroke.is_some())
        {
            finalize_stroke(app, ui, index);
        }
        if let Some(doc) = app.documents[index].map.as_mut() {
            doc.edit.last_click_paint = None;
        }
    }
}

/// Takes back the previous single click's paint stroke when the second click
/// of a double-click arrives on an entity. Returns whether a rollback ran.
pub(crate) fn rollback_click_stroke(
    app: &mut App,
    ui: &mut Ui<Msg>,
    index: usize,
    tile: (i32, i32),
) -> bool {
    finalize_stroke(app, ui, index);
    let Some(last) = app
        .documents
        .get(index)
        .and_then(|document| document.map.as_ref())
        .and_then(|doc| doc.edit.last_click_paint.clone())
    else {
        return false;
    };
    if last.tile != tile {
        return false;
    }
    if let Some(doc) = app.documents[index].map.as_mut() {
        doc.edit.last_click_paint = None;
    }
    let current = app.documents[index].undo.cursor();
    let before = last.undo_cursor_before;
    if current == before {
        return true;
    }
    if current != before + 1 {
        return false;
    }
    let mut undo = std::mem::take(&mut app.documents[index].undo);
    let result = app.edit_project(|project, refs| undo.undo_and_drop(project, refs));
    app.documents[index].undo = undo;
    match result {
        Some(Ok(true)) => {
            {
                let document = &mut app.documents[index];
                document.dirty = !document.undo.is_clean_at(document.save_point);
                let panel = document.panel;
                let dirty = document.dirty;
                ui.set_panel_dirty(panel, dirty);
            }
            let map_key = match &app.documents[index].key {
                DocKey::Map(key) => Some(key.clone()),
                _ => None,
            };
            if let Some(map_key) = map_key {
                refresh_scene(app, ui, index, &map_key);
            }
            app.refresh_commands(ui);
            app.sync_caption(ui);
            app.schedule_validation(ui, None, false);
            true
        }
        Some(Ok(false)) | None => true,
        Some(Err(error)) => {
            crate::shell::status::set_message(ui, app.status, format!("Edit failed: {error}"));
            false
        }
    }
}

/// Whether the tile has an entity that double-clicking would open.
pub(crate) fn has_activation_target(app: &App, doc_key: &DocKey, tile: (i32, i32)) -> bool {
    let DocKey::Map(map_key) = doc_key else {
        return false;
    };
    let Some(open) = app.open.as_ref() else {
        return false;
    };
    let Some(map) = open.project.map_documents.get(map_key) else {
        return false;
    };
    !crate::map_doc::activation_entries(&open.project, map, tile).is_empty()
}

fn refresh_scene(
    app: &mut App,
    ui: &mut Ui<Msg>,
    index: usize,
    map_key: &eostudio_core::keys::Key,
) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(source) = app.bitmaps.as_ref() else {
        return;
    };
    let Some(map) = open.project.map_documents.get(map_key) else {
        return;
    };
    let Some(doc) = app.documents[index].map.as_mut() else {
        return;
    };
    crate::map_doc::refresh_after_edit(ui, doc, map, &open.project, source);
}

fn fill_at(app: &mut App, ui: &mut Ui<Msg>, index: usize, tile: (i32, i32)) {
    let Some((map_key, spec)) = build_paint_spec(app, index) else {
        return;
    };
    let selection = app.documents[index]
        .map
        .as_ref()
        .and_then(|doc| doc.edit.selection);
    if matches!(spec.target, PaintTarget::Entity { .. }) && selection.is_none() {
        crate::shell::status::set_message(
            ui,
            app.status,
            "Select an area first to fill entity layers",
        );
        return;
    }
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(schema) = open.project.map_schema() else {
        return;
    };
    let Some(map) = open.project.map_documents.get(&map_key) else {
        return;
    };
    if selection.is_some_and(|selection| !selection.contains(tile)) {
        crate::shell::status::set_message(ui, app.status, "Fill only works inside the selection");
        return;
    }
    let mut cells = flood_cells(map, schema, &spec, tile, selection);
    if cells.is_empty() {
        return;
    }
    // Column-major order keeps any command deterministic and the layer rows
    // canonical even if a future writer emits changes in this order.
    cells.sort_by_key(|&(x, y)| (y, x));
    let command = match &spec.target {
        PaintTarget::Graphic { layer, base, mix } => {
            // Fill Bucket writes the same explicit 0 for Blank; only the
            // Eraser removes explicit cells.
            let changes: Vec<(i32, i32, Option<i32>, Option<i32>)> = cells
                .iter()
                .filter_map(|&(x, y)| {
                    let old = graphic_cell(map, layer, x, y);
                    let new = if spec.erasing {
                        None
                    } else {
                        Some(pick_mix(*base, mix, (x, y)))
                    };
                    (old != new).then_some((x, y, old, new))
                })
                .collect();
            if changes.is_empty() {
                return;
            }
            Command::SetMapGraphicTiles {
                key: map_key.clone(),
                layer: layer.clone(),
                changes,
            }
        }
        PaintTarget::Grid {
            layer,
            enum_name,
            base,
            mix,
        } => {
            let changes: Vec<(i32, i32, Option<Value>, Option<Value>)> = cells
                .iter()
                .filter_map(|&(x, y)| {
                    let old = grid_cell(map, layer, x, y);
                    let new = if spec.erasing {
                        None
                    } else {
                        Some(grid_value_for(
                            schema,
                            enum_name,
                            pick_mix(*base, mix, (x, y)),
                        ))
                    };
                    (old != new).then_some((x, y, old, new))
                })
                .collect();
            if changes.is_empty() {
                return;
            }
            Command::SetMapGridTiles {
                key: map_key.clone(),
                layer: layer.clone(),
                changes,
            }
        }
        PaintTarget::Entity { layer, records } => {
            let old: Vec<Record> = map
                .entity_layers
                .get(&layer.key)
                .cloned()
                .unwrap_or_default();
            let mut new = Vec::with_capacity(old.len() + cells.len());
            let cell_set: HashSet<(i32, i32)> = cells.iter().copied().collect();
            for record in &old {
                if let Some(coord) = entity_coord(&layer.fields, record)
                    && cell_set.contains(&coord)
                {
                    continue;
                }
                new.push(record.clone());
            }
            if !spec.erasing {
                for &(x, y) in &cells {
                    for record in records {
                        let mut record = record.clone();
                        set_entity_coord(layer, &mut record, x, y);
                        new.push(record);
                    }
                }
            }
            if old == new {
                return;
            }
            Command::SetMapEntityTiles {
                key: map_key.clone(),
                layer: layer.key.clone(),
                old,
                new,
            }
        }
    };
    let doc_key = DocKey::Map(map_key);
    if let Err(error) = app.execute_command(ui, &doc_key, command, false) {
        crate::shell::status::set_message(ui, app.status, format!("Edit failed: {error}"));
        return;
    }
    record_recent(app, index, &spec, &cells);
}

pub(crate) fn flood_cells(
    map: &CoreMapDocument,
    schema: &Schema,
    spec: &PaintSpec,
    start: (i32, i32),
    selection: Option<Selection>,
) -> Vec<(i32, i32)> {
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let allowed = |tile: (i32, i32)| {
        in_bounds(tile, width, height) && selection.is_none_or(|selection| selection.contains(tile))
    };
    if !allowed(start) {
        return Vec::new();
    }
    // Index entity records once by tile instead of scanning the whole layer for
    // every candidate tile (a Chest layer can hold hundreds of records).
    let entity_index: Option<HashMap<(i32, i32), Vec<Record>>> = match &spec.target {
        PaintTarget::Entity { layer, .. } => {
            let mut index: HashMap<(i32, i32), Vec<Record>> = HashMap::new();
            if let Some(records) = map.entity_layers.get(&layer.key) {
                for record in records {
                    let Some(coord) = entity_coord(&layer.fields, record) else {
                        continue;
                    };
                    let mut normalized = record.clone();
                    set_entity_coord(layer, &mut normalized, 0, 0);
                    index.entry(coord).or_default().push(normalized);
                }
            }
            Some(index)
        }
        _ => None,
    };
    let signature = |tile: (i32, i32)| -> CellSignature {
        match &spec.target {
            PaintTarget::Graphic { layer, .. } => {
                let fill = schema
                    .graphic_layer(layer)
                    .map(|def| layer_fill_tile(map, def))
                    .unwrap_or(0);
                CellSignature::Graphic(graphic_cell(map, layer, tile.0, tile.1).unwrap_or(fill))
            }
            PaintTarget::Grid {
                layer, enum_name, ..
            } => {
                let value = grid_cell(map, layer, tile.0, tile.1)
                    .map(|value| enum_value_i32(schema, enum_name, &value));
                CellSignature::Grid(value)
            }
            PaintTarget::Entity { .. } => CellSignature::Entity(
                entity_index
                    .as_ref()
                    .and_then(|index| index.get(&tile))
                    .cloned()
                    .unwrap_or_default(),
            ),
        }
    };
    let target = signature(start);
    let mut seen: HashSet<(i32, i32)> = HashSet::new();
    let mut queue = VecDeque::new();
    let mut out = Vec::new();
    seen.insert(start);
    queue.push_back(start);
    while let Some(tile) = queue.pop_front() {
        out.push(tile);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let next = (tile.0 + dx, tile.1 + dy);
            if !allowed(next) || !seen.insert(next) {
                continue;
            }
            if signature(next) == target {
                queue.push_back(next);
            }
        }
    }
    let _ = entity_amount_field;
    out
}

#[derive(PartialEq)]
enum CellSignature {
    Graphic(i32),
    Grid(Option<i32>),
    Entity(Vec<Record>),
}

fn pick_at(app: &mut App, ui: &mut Ui<Msg>, index: usize, tile: (i32, i32)) {
    let Some(doc_key) = app
        .documents
        .get(index)
        .map(|document| document.key.clone())
    else {
        return;
    };
    let Some(layer) = app
        .documents
        .get(index)
        .and_then(|document| document.map.as_ref())
        .map(|doc| doc.edit.active_layer.clone())
    else {
        return;
    };
    crate::map_edit::context_menu::load_layer_at(app, &doc_key, tile, &layer, None);
    app.refresh_map_after_change(ui, index, true);
}
