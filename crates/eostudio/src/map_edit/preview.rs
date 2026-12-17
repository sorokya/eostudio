//! Cursor preview builder (M7 D35): turns the active layer's current
//! palette/stamp and the brush shape into a [`MapPreview`] drawn by the map
//! renderer in the same passes and with the same placement code as the placed
//! result.

use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_amount, entity_coord, entity_direction,
    entity_first_ref, entity_layer_by_role, entity_layer_records, map_height, map_width,
};
use eostudio_core::project::Project;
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
    let tool = edit.tool;
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let mut cells = Vec::new();
    for (dx, dy) in edit.shape.offsets() {
        let tile = (hover.0 + dx, hover.1 + dy);
        if tile.0 >= 0 && tile.1 >= 0 && tile.0 <= width && tile.1 <= height {
            cells.push(tile);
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
    if !matches!(tool, Tool::Brush | Tool::Fill) {
        return None;
    }

    match &edit.active_layer {
        LayerId::Graphic(key) => {
            let layer = schema
                .map
                .as_ref()?
                .graphic_layers
                .iter()
                .position(|layer| &layer.key == key)?;
            let graphic = edit.graphic_selected(key);
            if graphic < 1 {
                return None;
            }
            let graphics = cells
                .into_iter()
                .map(|tile| PreviewGraphic {
                    layer,
                    tile,
                    graphic,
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
            let value = edit.grid_selected(key);
            let grid = cells
                .into_iter()
                .map(|tile| PreviewGrid { tile, value })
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
    match def.role.as_deref() {
        Some("npc_spawn") => {
            let item_count_layer = entity_layer_by_role(schema, "item_spawn");
            let mut entities = Vec::new();
            for &tile in cells {
                let other = if show_items {
                    item_count_layer
                        .map(|layer| count_at(map, layer, tile))
                        .unwrap_or(0)
                } else {
                    0
                };
                let total = records.len() + other;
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
                    entities.push(PreviewEntity {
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
            (!entities.is_empty()).then(|| MapPreview {
                alpha,
                entities,
                ..MapPreview::default()
            })
        }
        Some("item_spawn") => {
            let npc_count_layer = entity_layer_by_role(schema, "npc_spawn");
            let mut entities = Vec::new();
            for &tile in cells {
                let other = if show_npcs {
                    npc_count_layer
                        .map(|layer| count_at(map, layer, tile))
                        .unwrap_or(0)
                } else {
                    0
                };
                let total = other + records.len();
                for (position, record) in records.iter().enumerate() {
                    let Some(reference) = entity_first_ref(def, record) else {
                        continue;
                    };
                    let Some((graphic, is_gold)) =
                        map_doc::item_graphic_from_ref(project, &reference.table, reference.value)
                    else {
                        continue;
                    };
                    entities.push(PreviewEntity {
                        tile,
                        kind: PreviewEntityKind::Item,
                        graphic,
                        amount: i64::from(entity_amount(def, record).max(1)),
                        is_gold,
                        offset: stack_offset(other + position, total),
                        direction: Direction::Down,
                    });
                }
            }
            (!entities.is_empty()).then(|| MapPreview {
                alpha,
                entities,
                ..MapPreview::default()
            })
        }
        Some("warp") => Some(MapPreview {
            alpha,
            markers: cells
                .iter()
                .map(|&tile| PreviewMarker {
                    tile,
                    kind: EditorOverlayKind::Warp,
                })
                .collect(),
            ..MapPreview::default()
        }),
        Some("sign") => Some(MapPreview {
            alpha,
            markers: cells
                .iter()
                .map(|&tile| PreviewMarker {
                    tile,
                    kind: EditorOverlayKind::Sign,
                })
                .collect(),
            ..MapPreview::default()
        }),
        _ => None,
    }
}

fn count_at(map: &CoreMapDocument, layer: &EntityLayerDef, tile: (i32, i32)) -> usize {
    entity_layer_records(map, &layer.key)
        .iter()
        .filter(|record| entity_coord(&layer.fields, record) == Some(tile))
        .count()
}
