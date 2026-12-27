//! Mirroring for a tile selection and for the floating clipboard (D32, batch 3).
//!
//! A left-right mirror is a horizontal reflection on the client's isometric
//! screen. In map tile coordinates the tile axes swap:
//!   horizontal: (x, y) -> (y + a, x - a)     (X = 32(x-y) reflected, Y kept)
//!   vertical:   (x, y) -> (m - y, m - x)     (Y = 16(x+y) reflected, X kept)
//! The map renderer draws the two wall layers on the two halves of each tile:
//! `down_wall` at `screen_x` and `right_wall` at `screen_x + 32`
//! (`docs/rendering/map.md` §3.4, §3.5; eo-verity
//! `client/game-0.3.29k/TMainForm.cpp:2253-2288`). Both mirrors swap the tile
//! axes, so a wall along x becomes a wall along y in both directions: the two
//! wall layers swap on the same tile for left-right and top-bottom. The
//! graphics themselves are not flipped because the map format cannot flip a
//! stored tile.
//! Tile-spec chairs turn with their facing (`TileSpec_Chair*` /
//! `MapTileSpec_Chair*`, eo-verity `server/src/game/Packets.cpp:8997-9050`) and an
//! entity direction field turns by its tile-axis facing
//! (`FacingDirection_{Down,Left,Up,Right}`, eo-verity
//! `server/src/game/Player.h:26-32`, `P->Packets.cpp:10103-10120`).

use eostudio_core::edit::Command;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, enum_value_i32, map_height, map_width,
};
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{
    AnimationRule, EntityLayerDef, FieldType, GRID_LAYER_ROLE_SPEC, Role, Schema,
};
use eostudio_render::map::{ChairFacing, SpecGlyph, spec_style};

use crate::map_edit::clipboard::{self, ClipboardLayer, ClipboardScope, MapClipboard};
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
/// tile-axis dimensions because a screen mirror swaps the tile axes. Both
/// mirrors swap the two wall layers on the same tile.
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
    // Both mirrors swap the tile axes, so a wall along x becomes a wall
    // along y in both directions: the two wall layers swap on the same tile.
    // Only swap when both wall layers are part of the scoped clipboard, so a
    // hidden or unselected wall layer is never modified (or cleared) through
    // its empty partner layer.
    let walls = wall_layers(schema).filter(|(a, b)| {
        let has = |wanted: &str| {
            clipboard
                .layers
                .iter()
                .any(|layer| matches!(layer, ClipboardLayer::Graphic { key, .. } if key == wanted))
        };
        has(a) && has(b)
    });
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
/// plus the selection rectangle of the mirrored region. It uses the current
/// clipboard scope and refuses when the turned area does not fit the map.
#[allow(clippy::too_many_arguments)]
pub fn mirror_selection_command(
    project: &eostudio_core::project::Project,
    schema: &Schema,
    map_key: &Key,
    map: &CoreMapDocument,
    view: &crate::map_doc::MapDocument,
    selection: Selection,
    scope: ClipboardScope,
    exact_replace: bool,
    left_right: bool,
) -> Result<(Option<Command>, Selection), String> {
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let Some(selection) = selection.clamp_to(width, height) else {
        return Err("Nothing selected".to_owned());
    };
    let Selection { x0, y0, x1, y1 } = selection;
    // Choose the reflection axis nearest the selection centre that keeps the
    // turned rectangle inside the map; refuse if no such axis exists.
    let (a, m) = if left_right {
        let low = (-y0).max(x1 - height);
        let high = x0.min(width - y1);
        if low > high {
            return Err("The mirrored area does not fit in the map".to_owned());
        }
        let ideal = (x0 + x1 - y0 - y1).div_euclid(2);
        (ideal.clamp(low, high), 0)
    } else {
        let low = y1.max(x1);
        let high = (width + y0).min(height + x0);
        if low > high {
            return Err("The mirrored area does not fit in the map".to_owned());
        }
        let ideal = (x0 + x1 + y0 + y1).div_euclid(2);
        (0, ideal.clamp(low, high))
    };
    let transform = move |tile: (i32, i32)| -> (i32, i32) {
        if left_right {
            (tile.1 + a, tile.0 - a)
        } else {
            (m - tile.1, m - tile.0)
        }
    };
    let new_selection = Selection::from_corners(transform((x0, y0)), transform((x1, y1)));
    if new_selection.x0 < 0
        || new_selection.y0 < 0
        || new_selection.x1 > width
        || new_selection.y1 > height
    {
        return Err("The mirrored area does not fit in the map".to_owned());
    }
    let Some((clipboard, _)) =
        clipboard::extract_clipboard_scoped(view, schema, map, selection, scope)
    else {
        return Ok((None, new_selection));
    };
    let mirrored = mirror_clipboard(schema, &clipboard, left_right);
    let outcome = clipboard::build_paste_command_final(
        project,
        map_key,
        schema,
        map,
        &mirrored,
        (new_selection.x0, new_selection.y0),
        exact_replace,
        Some(selection),
    );
    Ok((outcome.command, new_selection))
}
