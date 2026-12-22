//! Cursor preview builder (M7 D35): turns the active layer's current
//! palette/stamp and the brush shape into a [`MapPreview`] drawn by the map
//! renderer in the same passes and with the same placement code as the placed
//! result.

use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_amount, entity_coord, entity_direction,
    entity_first_ref, entity_layer_by_role, entity_layer_records, map_height, map_width,
};
use eostudio_core::project::Project;
use eostudio_core::record::Record;
use eostudio_core::schema::{EntityLayerDef, Schema};
use eostudio_render::Direction;
use eostudio_render::map::{
    EditorOverlayKind, MapPreview, PREVIEW_ALPHA, PreviewEntity, PreviewEntityKind, PreviewGraphic,
    PreviewGrid, PreviewMarker, stack_offset,
};

use crate::map_doc;
use crate::map_edit::EditState;
use crate::map_edit::layers::LayerId;
use crate::map_edit::tools::Tool;

/// Builds the cursor preview for `hover_tile` at the default alpha.
pub fn build_preview(
    project: &Project,
    map: &CoreMapDocument,
    schema: &Schema,
    edit: &EditState,
    hover_tile: Option<(i32, i32)>,
    show_npcs: bool,
    show_items: bool,
) -> Option<MapPreview> {
    build_preview_with_alpha(
        project,
        map,
        schema,
        edit,
        hover_tile,
        show_npcs,
        show_items,
        PREVIEW_ALPHA,
    )
}

/// Builds the cursor preview with an explicit alpha. `255` renders exactly
/// like the placed result (used by the pixel-alignment tests).
#[allow(clippy::too_many_arguments)]
pub fn build_preview_with_alpha(
    project: &Project,
    map: &CoreMapDocument,
    schema: &Schema,
    edit: &EditState,
    hover_tile: Option<(i32, i32)>,
    show_npcs: bool,
    show_items: bool,
    alpha: u8,
) -> Option<MapPreview> {
    let hover = hover_tile?;
    if crate::map_edit::paint_block_reason(schema, edit).is_some() {
        return None;
    }
    let tool = edit.tool;
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    if !matches!(tool, Tool::Brush | Tool::Eraser | Tool::Fill) {
        return None;
    }
    let mut cells = Vec::new();
    if tool == Tool::Fill {
        let spec = crate::map_edit::stroke::paint_spec_for(edit, schema)?;
        if matches!(
            spec.target,
            crate::map_edit::stroke::PaintTarget::Entity { .. }
        ) && edit.selection.is_none()
        {
            return None;
        }
        if edit
            .selection
            .is_some_and(|selection| !selection.contains(hover))
        {
            return None;
        }
        cells = crate::map_edit::stroke::flood_cells(map, schema, &spec, hover, edit.selection);
        cells.sort_by_key(|&(x, y)| (y, x));
    } else {
        let anchors: Vec<(i32, i32)> = if edit.shift_held
            && let Some(from) = edit.last_painted_tile
        {
            let mut line = vec![from];
            line.extend(crate::map_edit::stroke::line_tiles(from, hover));
            line
        } else {
            vec![hover]
        };
        let mut seen = std::collections::HashSet::new();
        for (ax, ay) in anchors {
            for (dx, dy) in edit.shape.offsets() {
                let tile = (ax + dx, ay + dy);
                if tile.0 >= 0
                    && tile.1 >= 0
                    && tile.0 <= width
                    && tile.1 <= height
                    && seen.insert(tile)
                {
                    cells.push(tile);
                }
            }
        }
    }
    if cells.is_empty() {
        return None;
    }

    if tool == Tool::Eraser {
        return Some(MapPreview {
            alpha,
            cursors: cells,
            ..MapPreview::default()
        });
    }

    match &edit.active_layer {
        LayerId::Graphic(key) => {
            let layer = schema
                .map
                .as_ref()?
                .graphic_layers
                .iter()
                .position(|layer| &layer.key == key)?;
            // Graphic 0 is the Ground layer's Blank palette cell: it writes
            // an explicit 0 that overrides the fill tile and draws no ground.
            // Preview it as a background-coloured tile over every brush cell
            // (the viewport also draws its normal cursor at the hovered tile).
            let def = &schema.map.as_ref()?.graphic_layers[layer];
            let graphics: Vec<PreviewGraphic> = cells
                .into_iter()
                .filter_map(|tile| {
                    let graphic = edit.graphic_selected_at(key, tile);
                    if graphic == 0 && def.fill_field.is_none() {
                        return None;
                    }
                    Some(PreviewGraphic {
                        layer,
                        tile,
                        graphic,
                    })
                })
                .collect();
            Some(MapPreview {
                alpha,
                graphics,
                ..MapPreview::default()
            })
        }
        LayerId::Grid(key) => {
            schema.grid_layer(key)?;
            let grid = cells
                .into_iter()
                .map(|tile| PreviewGrid {
                    tile,
                    value: edit.grid_selected_at(key, tile),
                })
                .collect();
            Some(MapPreview {
                alpha,
                grid,
                ..MapPreview::default()
            })
        }
        LayerId::Entity(key) => build_entity_preview(
            project, map, schema, edit, key, &cells, show_npcs, show_items, alpha,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_entity_preview(
    project: &Project,
    map: &CoreMapDocument,
    schema: &Schema,
    edit: &EditState,
    layer_key: &str,
    cells: &[(i32, i32)],
    show_npcs: bool,
    show_items: bool,
    alpha: u8,
) -> Option<MapPreview> {
    let def = schema.entity_layer(layer_key)?;
    let mut records = edit.stamp(layer_key)?.records.clone();
    if !def.stack && records.len() > 1 {
        records.truncate(1);
    }
    if records.is_empty() {
        return None;
    }
    let mut preview = MapPreview {
        alpha,
        ..MapPreview::default()
    };
    for &tile in cells {
        let other = match def.role.as_deref() {
            Some("npc_spawn") if show_items => entity_layer_by_role(schema, "item_spawn")
                .map(|layer| count_at(map, layer, tile))
                .unwrap_or(0),
            Some("item_spawn") if show_npcs => entity_layer_by_role(schema, "npc_spawn")
                .map(|layer| count_at(map, layer, tile))
                .unwrap_or(0),
            _ => 0,
        };
        append_entity_records(project, def, &records, tile, other, alpha, &mut preview);
    }
    let empty = preview.graphics.is_empty()
        && preview.grid.is_empty()
        && preview.markers.is_empty()
        && preview.entities.is_empty()
        && preview.cursors.is_empty();
    (!empty).then_some(preview)
}

/// Appends one tile's entity records (as a preview stamp or pasted clipboard
/// cell) to `preview`, using the same stack placement as the placed render.
pub(crate) fn append_entity_records(
    project: &Project,
    def: &EntityLayerDef,
    records: &[Record],
    tile: (i32, i32),
    other_count: usize,
    alpha: u8,
    preview: &mut MapPreview,
) {
    if records.is_empty() {
        return;
    }
    preview.alpha = alpha;
    match def.role.as_deref() {
        Some("npc_spawn") => {
            let total = records.len() + other_count;
            for (position, record) in records.iter().enumerate() {
                let Some(reference) = entity_first_ref(def, record) else {
                    continue;
                };
                let Some(graphic) =
                    map_doc::npc_graphic_from_ref(project, &reference.table, reference.value)
                else {
                    continue;
                };
                let direction = entity_direction(def, record)
                    .and_then(Direction::from_u8)
                    .unwrap_or(Direction::Down);
                preview.entities.push(PreviewEntity {
                    tile,
                    kind: PreviewEntityKind::Npc,
                    graphic,
                    amount: 0,
                    is_gold: false,
                    offset: stack_offset(position, total),
                    direction,
                });
            }
        }
        Some("item_spawn") => {
            let total = other_count + records.len();
            for (position, record) in records.iter().enumerate() {
                let Some(reference) = entity_first_ref(def, record) else {
                    continue;
                };
                let Some((graphic, is_gold)) =
                    map_doc::item_graphic_from_ref(project, &reference.table, reference.value)
                else {
                    continue;
                };
                preview.entities.push(PreviewEntity {
                    tile,
                    kind: PreviewEntityKind::Item,
                    graphic,
                    amount: i64::from(entity_amount(def, record).max(1)),
                    is_gold,
                    offset: stack_offset(other_count + position, total),
                    direction: Direction::Down,
                });
            }
        }
        Some("warp") => preview.markers.push(PreviewMarker {
            tile,
            kind: EditorOverlayKind::Warp,
        }),
        Some("sign") => preview.markers.push(PreviewMarker {
            tile,
            kind: EditorOverlayKind::Sign,
        }),
        _ => {}
    }
}

fn count_at(map: &CoreMapDocument, layer: &EntityLayerDef, tile: (i32, i32)) -> usize {
    entity_layer_records(map, &layer.key)
        .iter()
        .filter(|record| entity_coord(&layer.fields, record) == Some(tile))
        .count()
}
