//! Tile context menu on right-click without dragging (M7 D27, D34): switch
//! tool, follow a warp, and one `Copy <layer>` entry per layer with content at
//! the tile that activates the layer and loads its palette/spec/stamp.

use bevel::{Key as BevelKey, Menu, MenuItem, Modifiers, Point, Shortcut, Ui};

use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_cell_records, entity_coord, entity_layer_records,
    enum_value_i32, graphic_cell, grid_cell, layer_fill_tile,
};
use eostudio_core::record::Record;
use eostudio_core::schema::GraphicLayerDef;

use crate::app::App;
use crate::art::icon;
use crate::documents::DocKey;
use crate::map_doc;
use crate::map_edit::clipboard::ClipboardScope;
use crate::map_edit::layers::LayerId;
use crate::map_edit::tools::Tool;
use crate::map_edit::{MapEditMsg, StampState};
use crate::msg::{MapMsg, Msg};

/// Stored graphic that renders at `tile` on a graphic layer (explicit tile,
/// including Ground's explicit 0 blank override, or the layer's fill tile),
/// if any.
fn graphic_content_at(
    map: &CoreMapDocument,
    layer: &GraphicLayerDef,
    tile: (i32, i32),
) -> Option<i32> {
    if let Some(value) = graphic_cell(map, &layer.key, tile.0, tile.1) {
        return (value >= 0).then_some(value);
    }
    let fill = layer_fill_tile(map, layer);
    (fill >= 1).then_some(fill)
}

/// The one loader shared by the Entity List, the Eye Dropper and the tile
/// context menu's `Copy <layer>` entries. Loads the layer's content at `tile`
/// into the palette/spec/brush stamp, makes `layer` active and leaves a
/// painting tool active. For an entity stack `record_index` selects the
/// clicked member by its map-layer record index. Returns whether content was
/// loaded.
pub fn load_layer_at(
    app: &mut App,
    doc_key: &DocKey,
    tile: (i32, i32),
    layer: &LayerId,
    record_index: Option<usize>,
) -> bool {
    let DocKey::Map(map_key) = doc_key else {
        return false;
    };
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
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
    let Some(doc) = app.documents[index].map.as_mut() else {
        return false;
    };
    let loaded = match layer {
        LayerId::Graphic(key) => {
            let Some(def) = schema.graphic_layer(key) else {
                return false;
            };
            let Some(value) = graphic_content_at(map, def, tile) else {
                return false;
            };
            doc.edit.select_graphic(schema, key, value);
            true
        }
        LayerId::Grid(key) => {
            let Some(value) = grid_cell(map, key, tile.0, tile.1) else {
                return false;
            };
            let Some(def) = schema.grid_layer(key) else {
                return false;
            };
            let number = enum_value_i32(schema, &def.enum_name, &value);
            doc.edit.grid_selection.insert(key.clone(), number);
            true
        }
        LayerId::Entity(key) => {
            let Some(def) = schema.entity_layer(key) else {
                return false;
            };
            let mut records: Vec<(usize, Record)> = entity_layer_records(map, &def.key)
                .iter()
                .enumerate()
                .filter(|(_, record)| entity_coord(&def.fields, record) == Some(tile))
                .map(|(global, record)| (global, record.clone()))
                .collect();
            if !def.stack && records.len() > 1 {
                records.truncate(1);
            }
            if records.is_empty() {
                return false;
            }
            let selected = record_index
                .and_then(|global| records.iter().position(|(index, _)| *index == global))
                .unwrap_or(0);
            let records: Vec<Record> = records.into_iter().map(|(_, record)| record).collect();
            doc.edit
                .stamps
                .insert(key.clone(), StampState { records, selected });
            true
        }
    };
    if loaded {
        doc.edit.editing = None;
        doc.edit.active_layer = layer.clone();
        // Brush and Fill stay; the Eraser would delete on the next map click,
        // so everything else (including Eraser, Select and Eye Dropper)
        // becomes Brush.
        if !matches!(doc.edit.tool, Tool::Brush | Tool::Fill) {
            doc.edit.tool = Tool::Brush;
        }
    }
    loaded
}

/// Copies the content of one layer at `tile` into the editing palette/spec/
/// stamp and makes that layer active (D34). Returns whether content was
/// loaded.
pub fn copy_layer(app: &mut App, doc_key: &DocKey, tile: (i32, i32), layer: &LayerId) -> bool {
    load_layer_at(app, doc_key, tile, layer, None)
}

struct ContextTarget {
    doc_key: DocKey,
    point: Point,
    tile: (i32, i32),
    current_tool: Tool,
    selection: Option<crate::map_edit::select::Selection>,
    paste_active: bool,
}

/// Opens the tile context menu when `point` (form client coordinates) lies
/// inside an open map document's viewport. Returns whether a menu was shown.
pub fn map_context_menu(app: &mut App, ui: &mut Ui<Msg>, point: Point) -> bool {
    let Some(origin) = ui.form_client_origin(app.form) else {
        return false;
    };
    let mut target: Option<ContextTarget> = None;
    for document in &app.documents {
        let DocKey::Map(map_key) = &document.key else {
            continue;
        };
        let Some(state) = document.map.as_ref() else {
            continue;
        };
        let Some(rect) = ui.widget_rect(state.viewport) else {
            continue;
        };
        let rect = rect.translate(Point::new(-origin.x, -origin.y));
        if !rect.contains(point) {
            continue;
        }
        let local = Point::new(point.x - rect.x, point.y - rect.y);
        let tile = state
            .hovered_tile()
            .unwrap_or_else(|| state.tile_at_point((local.x, local.y)));
        target = Some(ContextTarget {
            doc_key: DocKey::Map(map_key.clone()),
            point,
            tile,
            current_tool: state.edit.tool,
            selection: state.edit.selection,
            paste_active: state.edit.paste_preview.is_some(),
        });
        break;
    }
    let Some(ContextTarget {
        doc_key,
        point,
        tile,
        current_tool,
        selection,
        paste_active,
    }) = target
    else {
        return false;
    };
    if paste_active {
        crate::map_edit::clipboard::cancel_paste_preview(app, ui, &doc_key);
        return true;
    }
    let has_clipboard = app.clipboard.is_some();
    let clipboard_scope = app.clipboard_scope;
    let paste_exact = app.paste_exact_replace;
    let Some(open) = app.open.as_ref() else {
        return false;
    };
    let Some(schema) = open.project.map_schema() else {
        return false;
    };
    let DocKey::Map(map_key) = &doc_key else {
        return false;
    };
    let Some(map) = open.project.map_documents.get(map_key) else {
        return false;
    };

    let mut menu = Menu::new();
    if selection.is_some_and(|selection| selection.contains(tile)) {
        let edit = |edit| {
            Msg::Map(MapMsg::Edit {
                doc: doc_key.clone(),
                edit,
            })
        };
        menu = menu
            .item(
                MenuItem::new("Copy")
                    .image(icon::COPY)
                    .with_shortcut(Shortcut::command('c'))
                    .on_click(edit(MapEditMsg::CopySelection)),
            )
            .item(
                MenuItem::new("Cut")
                    .image(icon::CUT)
                    .with_shortcut(Shortcut::command('x'))
                    .on_click(edit(MapEditMsg::CutSelection)),
            )
            .item(
                MenuItem::new("Paste")
                    .image(icon::PASTE)
                    .with_shortcut(Shortcut::command('v'))
                    .enabled(has_clipboard)
                    .on_click(edit(MapEditMsg::PasteClipboard)),
            )
            .item(
                MenuItem::new("Delete")
                    .image(icon::DELETE)
                    .with_shortcut(Shortcut::new(BevelKey::Delete, Modifiers::NONE))
                    .on_click(edit(MapEditMsg::DeleteSelection)),
            )
            .item(
                MenuItem::new("Mirror Left-Right")
                    .image(icon::SELECT)
                    .with_shortcut(crate::shortcuts::mirror_left_right())
                    .on_click(edit(MapEditMsg::MirrorLeftRight)),
            )
            .item(
                MenuItem::new("Mirror Top-Bottom")
                    .image(icon::SELECT)
                    .with_shortcut(crate::shortcuts::mirror_top_bottom())
                    .on_click(edit(MapEditMsg::MirrorTopBottom)),
            )
            .item(MenuItem::new("Clipboard Layers").enabled(false))
            .item(
                MenuItem::new("Visible Layers")
                    .radio(true)
                    .checked(clipboard_scope == ClipboardScope::VisibleLayers)
                    .on_click(Msg::Map(MapMsg::Edit {
                        doc: doc_key.clone(),
                        edit: MapEditMsg::SetClipboardScope {
                            scope: ClipboardScope::VisibleLayers,
                        },
                    })),
            )
            .item(
                MenuItem::new("All Layers")
                    .radio(true)
                    .checked(clipboard_scope == ClipboardScope::AllLayers)
                    .on_click(Msg::Map(MapMsg::Edit {
                        doc: doc_key.clone(),
                        edit: MapEditMsg::SetClipboardScope {
                            scope: ClipboardScope::AllLayers,
                        },
                    })),
            )
            .item(
                MenuItem::new("Active Layer")
                    .radio(true)
                    .checked(clipboard_scope == ClipboardScope::ActiveLayer)
                    .on_click(Msg::Map(MapMsg::Edit {
                        doc: doc_key.clone(),
                        edit: MapEditMsg::SetClipboardScope {
                            scope: ClipboardScope::ActiveLayer,
                        },
                    })),
            )
            .item(
                MenuItem::new("Exact Replace")
                    .checked(paste_exact)
                    .on_click(Msg::Map(MapMsg::Edit {
                        doc: doc_key.clone(),
                        edit: MapEditMsg::SetPasteExactReplace {
                            exact: !paste_exact,
                        },
                    })),
            )
            .separator();
    }
    for tool in Tool::ALL {
        let icon_index = match tool {
            Tool::Brush => icon::BRUSH,
            Tool::Eraser => icon::ERASER,
            Tool::Fill => icon::FILL,
            Tool::EyeDropper => icon::EYEDROPPER,
            Tool::Select => icon::SELECT,
        };
        menu = menu.item(
            MenuItem::new(tool.label())
                .image(icon_index)
                .with_shortcut(Shortcut::new(
                    BevelKey::Char(tool.shortcut().to_ascii_uppercase()),
                    Modifiers::NONE,
                ))
                .checked(tool == current_tool)
                .radio(true)
                .on_click(Msg::Map(MapMsg::Edit {
                    doc: doc_key.clone(),
                    edit: MapEditMsg::SetTool(tool),
                })),
        );
    }

    let arena = crate::arena_doc::arena_for_map(&open.project, map_key);
    if let Some((arena_key, _)) = arena {
        menu = menu.item(
            MenuItem::new("Open Arena")
                .image(icon::ARENA)
                .on_click(Msg::Arena(crate::arena_doc::ArenaMsg::OpenForMap {
                    map: map_key.clone(),
                })),
        );
        let _ = arena_key;
    } else if open
        .project
        .schema(eostudio_formats::arenas::TABLE)
        .is_some()
    {
        menu = menu.item(
            MenuItem::new("New Arena...")
                .image(icon::ARENA)
                .on_click(Msg::Arena(crate::arena_doc::ArenaMsg::NewForMap {
                    map: map_key.clone(),
                })),
        );
    }
    menu = menu.separator();
    let warp_here = map_doc::warp_at(map, schema, tile).is_some();
    let return_warp = crate::map_edit::warps::warp_at(&open.project, schema, map, tile);
    let warp_target = map_doc::activation_entries(&open.project, map, tile)
        .into_iter()
        .find(|entry| matches!(entry.target, map_doc::TileTarget::Map { .. }))
        .map(|entry| entry.target);

    let mut copy_entries: Vec<(LayerId, String)> = Vec::new();
    if let Some(map_schema) = &schema.map {
        for layer in &map_schema.graphic_layers {
            if graphic_content_at(map, layer, tile).is_some() {
                copy_entries.push((LayerId::Graphic(layer.key.clone()), layer.label.clone()));
            }
        }
        for layer in &map_schema.grid_layers {
            if grid_cell(map, &layer.key, tile.0, tile.1).is_some() {
                copy_entries.push((LayerId::Grid(layer.key.clone()), layer.label.clone()));
            }
        }
        for layer in &map_schema.entity_layers {
            if !entity_cell_records(map, layer, tile.0, tile.1).is_empty() {
                copy_entries.push((LayerId::Entity(layer.key.clone()), layer.label.clone()));
            }
        }
    }

    if warp_here || return_warp.is_some() || !copy_entries.is_empty() {
        menu = menu.separator();
    }
    if warp_here {
        let enabled = warp_target.is_some();
        menu = menu.item(
            MenuItem::new("Follow warp")
                .image(icon::MAPS)
                .enabled(enabled)
                .on_click(Msg::Map(MapMsg::FollowWarp {
                    doc: doc_key.clone(),
                    tile,
                })),
        );
    }
    if return_warp.is_some() {
        menu = menu.item(
            MenuItem::new("Create Return Warp")
                .image(icon::MAPS)
                .on_click(Msg::Map(MapMsg::CreateReturnWarp {
                    doc: doc_key.clone(),
                    tile,
                })),
        );
    }
    if (warp_here || return_warp.is_some()) && !copy_entries.is_empty() {
        menu = menu.separator();
    }
    for (layer, label) in copy_entries {
        menu = menu.item(
            MenuItem::new(format!("Copy {label}"))
                .image(icon::COPY)
                .on_click(Msg::Map(MapMsg::Edit {
                    doc: doc_key.clone(),
                    edit: MapEditMsg::CopyLayer { tile, layer },
                })),
        );
    }
    ui.popup_menu(app.form, menu, point);
    true
}
