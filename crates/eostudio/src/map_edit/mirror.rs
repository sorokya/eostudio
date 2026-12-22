//! Mirroring for a tile selection and for the floating clipboard (D32, batch 3).
//!
//! A left-right mirror is a horizontal reflection on the client's isometric
//! screen. In map tile coordinates the tile axes swap:
//!   horizontal: (x, y) -> (y + a, x - a)     (X = 32(x-y) reflected, Y kept)
//!   vertical:   (x, y) -> (m - y, m - x)     (Y = 16(x+y) reflected, X kept)
//! The map renderer draws the two wall layers on the two halves of each tile:
//! `down_wall` at `screen_x` and `right_wall` at `screen_x + 32`
//! (`docs/rendering/map.md` §3.4, §3.5; eo-verity
//! `client/game-0.3.29k/TMainForm.cpp:2253-2288`). A left-right mirror therefore
//! swaps the two wall layers; a top-bottom mirror keeps them. The graphics
//! themselves are not flipped because the map format cannot flip a stored tile.
//! Tile-spec chairs turn with their facing (`TileSpec_Chair*` /
//! `MapTileSpec_Chair*`, eo-verity `server/src/game/Packets.cpp:8997-9050`) and an
//! entity direction field turns by its tile-axis facing
//! (`FacingDirection_{Down,Left,Up,Right}`, eo-verity
//! `server/src/game/Player.h:26-32`, `P->Packets.cpp:10103-10120`).

use eostudio_core::edit::Command;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_cell_records, entity_coord, enum_value_i32,
    graphic_cell, grid_cell, map_height, map_width, set_entity_coord,
};
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{
    AnimationRule, EntityLayerDef, FieldType, GRID_LAYER_ROLE_SPEC, Role, Schema,
};
use eostudio_render::map::{ChairFacing, SpecGlyph, spec_style};

use crate::map_edit::clipboard::{ClipboardLayer, MapClipboard};
use crate::map_edit::select::Selection;

/// The two wall graphic layers (down_wall, right_wall), in schema order.
pub fn wall_layers(schema: &Schema) -> Option<(String, String)> {
    let map = schema.map.as_ref()?;
    let mut walls = map
        .graphic_layers
        .iter()
        .filter(|layer| layer.animation == AnimationRule::Wall);
    let first = walls.next()?.key.clone();
    let second = walls.next()?.key.clone();
    Some((first, second))
}

fn turn_direction(direction: u8, left_right: bool) -> u8 {
    // Directions are tile axes: Down=+y, Left=-x, Up=-y, Right=+x
    // (eo-verity server/src/game/Player.h:26-32, Packets.cpp:10103-10120).
    // A horizontal screen mirror swaps +x and +y: Right <-> Down and
    // Left <-> Up. A vertical one swaps +x with -y: Right <-> Up and
    // Down <-> Left.
    let map = if left_right {
        [3, 2, 1, 0]
    } else {
        [1, 0, 3, 2]
    };
    map.get(direction as usize).copied().unwrap_or(direction)
}

fn turn_chair(facing: ChairFacing, left_right: bool) -> ChairFacing {
    use ChairFacing::*;
    match (left_right, facing) {
        (true, Down) => Right,
        (true, Right) => Down,
        (true, Left) => Up,
        (true, Up) => Left,
        (false, Down) => Left,
        (false, Left) => Down,
        (false, Right) => Up,
        (false, Up) => Right,
        (false, DownRight) => UpLeft,
        (false, UpLeft) => DownRight,
        (_, other) => other,
    }
}

fn turn_entity_direction(
    schema: &Schema,
    layer: &EntityLayerDef,
    record: &mut Record,
    left_right: bool,
) {
    for field in &layer.fields {
        if field.reserved || !field.applies_to(record) {
            continue;
        }
        if !field
            .roles_for(record)
            .iter()
            .any(|role| matches!(role, Role::Direction))
        {
            continue;
        }
        let Some(value) = record.get(&field.name).cloned() else {
            continue;
        };
        let new = match (&field.ty, &value) {
            (_, Value::Int(n)) if (0..4).contains(n) => {
                Some(Value::Int(i64::from(turn_direction(*n as u8, left_right))))
            }
            (FieldType::Enum { name }, Value::Enum(label)) => {
                schema.enum_def(name).and_then(|definition| {
                    let old = definition.value(label)?;
                    if !(0..4).contains(&old) {
                        return None;
                    }
                    let target = i64::from(turn_direction(old as u8, left_right));
                    definition
                        .variant(target)
                        .map(|v| Value::Enum(v.to_owned()))
                })
            }
            _ => None,
        };
        if let Some(new) = new {
            record.insert(field.name.clone(), new);
        }
    }
}

fn turn_grid_value(
    schema: &Schema,
    grid: &eostudio_core::schema::GridLayerDef,
    value: &Value,
    left_right: bool,
) -> Value {
    if grid.role.as_deref() != Some(GRID_LAYER_ROLE_SPEC) {
        return value.clone();
    }
    let number = enum_value_i32(schema, &grid.enum_name, value);
    let SpecGlyph::Chair(facing) = spec_style(schema, number).glyph else {
        return value.clone();
    };
    let target_facing = turn_chair(facing, left_right);
    if target_facing == facing {
        return value.clone();
    }
    let Some(definition) = schema.enum_def(&grid.enum_name) else {
        return value.clone();
    };
    let target = definition.values.iter().find_map(|(label, number)| {
        let number_i32 = i32::try_from(*number).ok()?;
        match spec_style(schema, number_i32).glyph {
            SpecGlyph::Chair(candidate) if candidate == target_facing => {
                Some((label.clone(), *number))
            }
            _ => None,
        }
    });
    let Some((label, number)) = target else {
        return value.clone();
    };
    match value {
        Value::Enum(_) => Value::Enum(label),
        _ => Value::Int(number),
    }
}

fn mirror_record(
    schema: &Schema,
    layer: &EntityLayerDef,
    record: &Record,
    left_right: bool,
) -> Record {
    let mut record = record.clone();
    turn_entity_direction(schema, layer, &mut record, left_right);
    record
}

/// Mirrors every layer of the clipboard. The grabbed tile rectangle swaps its
/// tile-axis dimensions because a screen mirror swaps the tile axes. A
/// left-right mirror swaps the two wall layers too.
pub fn mirror_clipboard(
    schema: &Schema,
    clipboard: &MapClipboard,
    left_right: bool,
) -> MapClipboard {
    let w = clipboard.width.max(0);
    let h = clipboard.height.max(0);
    if w == 0 || h == 0 {
        return clipboard.clone();
    }
    let new_w = h;
    let new_h = w;
    let walls = if left_right {
        wall_layers(schema)
    } else {
        None
    };
    let mut layers = Vec::with_capacity(clipboard.layers.len());
    for layer in &clipboard.layers {
        match layer {
            ClipboardLayer::Graphic { key, cells } => {
                let dest_key = match &walls {
                    Some((a, b)) if key == a => b.clone(),
                    Some((a, b)) if key == b => a.clone(),
                    _ => key.clone(),
                };
                let mut out = vec![None; (new_w * new_h) as usize];
                for sy in 0..h {
                    for sx in 0..w {
                        let (nx, ny) = if left_right {
                            (sy, sx)
                        } else {
                            (h - 1 - sy, w - 1 - sx)
                        };
                        let old_idx = (sy * w + sx) as usize;
                        let new_idx = (ny * new_w + nx) as usize;
                        out[new_idx] = cells.get(old_idx).copied().flatten();
                    }
                }
                layers.push(ClipboardLayer::Graphic {
                    key: dest_key,
                    cells: out,
                });
            }
            ClipboardLayer::Grid { key, cells } => {
                let grid = schema.grid_layer(key);
                let mut out = vec![None; (new_w * new_h) as usize];
                for sy in 0..h {
                    for sx in 0..w {
                        let (nx, ny) = if left_right {
                            (sy, sx)
                        } else {
                            (h - 1 - sy, w - 1 - sx)
                        };
                        let old_idx = (sy * w + sx) as usize;
                        let new_idx = (ny * new_w + nx) as usize;
                        out[new_idx] = cells.get(old_idx).cloned().flatten().map(|value| {
                            grid.map(|def| turn_grid_value(schema, def, &value, left_right))
                                .unwrap_or(value)
                        });
                    }
                }
                layers.push(ClipboardLayer::Grid {
                    key: key.clone(),
                    cells: out,
                });
            }
            ClipboardLayer::Entity { key, cells } => {
                let def = schema.entity_layer(key);
                let mut out = vec![Vec::new(); (new_w * new_h) as usize];
                for sy in 0..h {
                    for sx in 0..w {
                        let (nx, ny) = if left_right {
                            (sy, sx)
                        } else {
                            (h - 1 - sy, w - 1 - sx)
                        };
                        let old_idx = (sy * w + sx) as usize;
                        let new_idx = (ny * new_w + nx) as usize;
                        if let Some(records) = cells.get(old_idx) {
                            out[new_idx] = records
                                .iter()
                                .map(|record| match def {
                                    Some(layer) => mirror_record(schema, layer, record, left_right),
                                    None => record.clone(),
                                })
                                .collect();
                        }
                    }
                }
                layers.push(ClipboardLayer::Entity {
                    key: key.clone(),
                    cells: out,
                });
            }
        }
    }
    MapClipboard {
        width: new_w,
        height: new_h,
        layers,
    }
}

/// Builds the one-step command that mirrors the selected region in place,
/// plus the selection rectangle of the mirrored region.
pub fn mirror_selection_command(
    project: &eostudio_core::project::Project,
    schema: &Schema,
    map_key: &Key,
    map: &CoreMapDocument,
    selection: Selection,
    left_right: bool,
) -> (Option<Command>, Selection) {
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let Some(selection) = selection.clamp_to(width, height) else {
        return (None, selection);
    };
    let Selection { x0, y0, x1, y1 } = selection;
    // Choose the reflection axis nearest the selection centre that keeps the
    // mirrored rectangle inside the map.
    type TileTransform = Box<dyn Fn((i32, i32)) -> (i32, i32)>;
    let transform: TileTransform = if left_right {
        let low = (-y0).max(x1 - height);
        let high = x0.min(width - y1);
        let ideal = (x0 + x1 - y0 - y1).div_euclid(2);
        let a = if low <= high {
            ideal.clamp(low, high)
        } else {
            ideal
        };
        Box::new(move |tile: (i32, i32)| (tile.1 + a, tile.0 - a))
    } else {
        let low = y1.max(x1);
        let high = (width + y0).min(height + x0);
        let ideal = (x0 + x1 + y0 + y1).div_euclid(2);
        let m = if low <= high {
            ideal.clamp(low, high)
        } else {
            ideal
        };
        Box::new(move |tile: (i32, i32)| (m - tile.1, m - tile.0))
    };
    let new_selection = Selection::from_corners(transform((x0, y0)), transform((x1, y1)));
    let new_selection = new_selection
        .clamp_to(width, height)
        .unwrap_or(new_selection);
    let Some(map_schema) = schema.map.as_ref() else {
        return (None, new_selection);
    };
    // Both the source and the destination cells are inside the map.
    let walls = if left_right {
        wall_layers(schema)
    } else {
        None
    };
    let mut commands: Vec<Command> = Vec::new();
    let source_rect = selection;

    for def in &map_schema.graphic_layers {
        let source_key = match &walls {
            Some((a, b)) if &def.key == a => b.as_str(),
            Some((a, b)) if &def.key == b => a.as_str(),
            _ => def.key.as_str(),
        };
        for y in new_selection.y0..=new_selection.y1 {
            for x in new_selection.x0..=new_selection.x1 {
                let src = transform((x, y));
                if !source_rect.contains(src) {
                    continue;
                }
                let old = graphic_cell(map, &def.key, x, y);
                let new = graphic_cell(map, source_key, src.0, src.1);
                if old != new {
                    commands.push(Command::SetMapGraphicTile {
                        key: map_key.clone(),
                        layer: def.key.clone(),
                        x,
                        y,
                        old,
                        new,
                    });
                }
            }
        }
    }
    for def in &map_schema.grid_layers {
        for y in new_selection.y0..=new_selection.y1 {
            for x in new_selection.x0..=new_selection.x1 {
                let src = transform((x, y));
                if !source_rect.contains(src) {
                    continue;
                }
                let old = grid_cell(map, &def.key, x, y);
                let new = grid_cell(map, &def.key, src.0, src.1)
                    .map(|value| turn_grid_value(schema, def, &value, left_right));
                if old != new {
                    commands.push(Command::SetMapGridTile {
                        key: map_key.clone(),
                        layer: def.key.clone(),
                        x,
                        y,
                        old,
                        new,
                    });
                }
            }
        }
    }
    let _ = project;
    for def in &map_schema.entity_layers {
        let list = map
            .entity_layers
            .get(&def.key)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        for y in new_selection.y0..=new_selection.y1 {
            for x in new_selection.x0..=new_selection.x1 {
                let src = transform((x, y));
                if !source_rect.contains(src) {
                    continue;
                }
                let old: Vec<(usize, Record)> = list
                    .iter()
                    .enumerate()
                    .filter(|(_, record)| entity_coord(&def.fields, record) == Some((x, y)))
                    .map(|(index, record)| (index, record.clone()))
                    .collect();
                let mut new_records: Vec<Record> = entity_cell_records(map, def, src.0, src.1)
                    .iter()
                    .map(|record| {
                        let mut record = mirror_record(schema, def, record, left_right);
                        set_entity_coord(def, &mut record, x, y);
                        record
                    })
                    .collect();
                if !def.stack && new_records.len() > 1 {
                    new_records.truncate(1);
                }
                let same = old.len() == new_records.len()
                    && old
                        .iter()
                        .zip(new_records.iter())
                        .all(|((_, left), right)| left == right);
                if same {
                    continue;
                }
                let start = old.first().map(|(index, _)| *index).unwrap_or(list.len());
                let new: Vec<(usize, Record)> = new_records
                    .into_iter()
                    .enumerate()
                    .map(|(offset, record)| (start + offset, record))
                    .collect();
                commands.push(Command::SetMapEntities {
                    key: map_key.clone(),
                    layer: def.key.clone(),
                    x,
                    y,
                    old,
                    new,
                });
            }
        }
    }
    let command = if commands.is_empty() {
        None
    } else if commands.len() == 1 {
        commands.pop()
    } else {
        Some(Command::Composite(commands))
    };
    (command, new_selection)
}
