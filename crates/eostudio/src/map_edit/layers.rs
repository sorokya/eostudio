//! Schema layer list (graphic, grid and entity layers) with active layer and
//! independent visibility eyes (M7 D24).

use bevel::{Align, Bevel, Button, Handle, Image, Panel, Ui};

use eostudio_core::map_model::entity_layer_by_role;
use eostudio_core::schema::Schema;

use crate::documents::DocKey;
use crate::map_doc::MapDocument;
use crate::map_edit::MapEditMsg;
use crate::msg::{MapMsg, Msg};

/// Identifies one schema layer in the layer list.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LayerId {
    Graphic(String),
    Grid(String),
    Entity(String),
}

impl LayerId {
    #[allow(dead_code)]
    pub fn key(&self) -> &str {
        match self {
            Self::Graphic(key) | Self::Grid(key) | Self::Entity(key) => key,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerKind {
    Graphic,
    Grid,
    Entity,
}

/// One row in the layer list, in schema order: graphic layers, then grid
/// layers, then entity layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerEntry {
    pub id: LayerId,
    pub label: String,
    pub kind: LayerKind,
    /// Index within its own schema layer list.
    pub index: usize,
    /// Optional schema role (for example `spec`, `npc_spawn`).
    pub role: Option<String>,
}

pub fn layer_entries(schema: &Schema) -> Vec<LayerEntry> {
    let Some(map) = &schema.map else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (index, layer) in map.graphic_layers.iter().enumerate() {
        out.push(LayerEntry {
            id: LayerId::Graphic(layer.key.clone()),
            label: layer.label.clone(),
            kind: LayerKind::Graphic,
            index,
            role: None,
        });
    }
    for (index, layer) in map.grid_layers.iter().enumerate() {
        out.push(LayerEntry {
            id: LayerId::Grid(layer.key.clone()),
            label: layer.label.clone(),
            kind: LayerKind::Grid,
            index,
            role: layer.role.clone(),
        });
    }
    for (index, layer) in map.entity_layers.iter().enumerate() {
        out.push(LayerEntry {
            id: LayerId::Entity(layer.key.clone()),
            label: layer.label.clone(),
            kind: LayerKind::Entity,
            index,
            role: layer.role.clone(),
        });
    }
    out
}

/// A 12×12 eye glyph drawn from original pixels (open or closed).
fn eye_icon(open: bool) -> Image {
    let w = 14u32;
    let h = 12u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let put = |rgba: &mut Vec<u8>, x: i32, y: i32, color: [u8; 4]| {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            return;
        }
        let at = ((y as u32 * w + x as u32) * 4) as usize;
        rgba[at..at + 4].copy_from_slice(&color);
    };
    let ink = [40, 40, 40, 255];
    let white = [255, 255, 255, 255];
    let pupil = if open {
        [30, 70, 140, 255]
    } else {
        [90, 90, 90, 255]
    };
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let dx = (x * 2 + 1 - w as i32).abs();
            let dy = (y - 5).abs();
            if open {
                // Almond outline: |x|/7 + |y|/4 <= 1.
                let inside = dx * 4 + dy * 7 <= 56;
                let border = dx * 4 + dy * 7 > 42;
                if inside {
                    put(&mut rgba, x, y, if border { ink } else { white });
                }
                if (x - 6).abs() <= 1 && (y - 5).abs() <= 1 && (x - 6).abs() + (y - 5).abs() <= 2 {
                    put(&mut rgba, x, y, pupil);
                }
            } else {
                // Closed lid: a shallow arc.
                let arc = (y - (5 + (dx / 3))).abs();
                if dx <= 12 && arc <= 1 && y >= 4 {
                    put(&mut rgba, x, y, ink);
                }
                if (x - 3).abs() <= 1 && y == 9 {
                    put(&mut rgba, x, y, ink);
                }
            }
        }
    }
    Image::from_rgba(w, h, rgba).unwrap_or_else(|_| Image::from_rgba(1, 1, vec![0; 4]).unwrap())
}

/// A small blue arrow shown on the active layer row so the selection is obvious
/// in every theme next to the pressed toggle-button edge.
fn active_icon() -> Image {
    let w = 8u32;
    let h = 8u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let color = [0x0a, 0x24, 0x6a, 255];
    for y in 0..h as i32 {
        let span = if y <= 3 { y + 1 } else { 8 - y };
        for x in 0..span {
            let at = ((y as u32 * w + x as u32 + 1) * 4) as usize;
            if at + 4 <= rgba.len() {
                rgba[at..at + 4].copy_from_slice(&color);
            }
        }
    }
    Image::from_rgba(w, h, rgba).unwrap_or_else(|_| Image::from_rgba(1, 1, vec![0; 4]).unwrap())
}

#[derive(Debug)]
pub struct LayerRow {
    pub id: LayerId,
    pub eye: Handle<Button<Msg>>,
    pub name: Handle<Button<Msg>>,
}

#[derive(Debug)]
pub struct LayerListUi {
    #[allow(dead_code)]
    pub panel: Handle<Panel>,
    pub rows: Vec<LayerRow>,
}

/// Builds the left layer list panel inside the map view.
pub fn build(
    ui: &mut Ui<Msg>,
    parent: Handle<Panel>,
    doc_key: &DocKey,
    entries: &[LayerEntry],
    active: &LayerId,
    view: &crate::map_doc::MapViewState,
) -> LayerListUi {
    let panel = ui.add(
        parent,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Left)
            .bounds(0, 0, 168, 0),
    );
    ui.add(
        panel,
        bevel::Label::new("Layers")
            .show_accel_char(false)
            .bounds(8, 5, 150, 14),
    );
    let mut rows = Vec::with_capacity(entries.len());
    for (row, entry) in entries.iter().enumerate() {
        let y = 22 + row as i32 * 22;
        let visible = entry_visible_from_view(entry, view);
        let eye = ui.add(
            panel,
            Button::new("")
                .toggle(true)
                .checked(visible)
                .image(eye_icon(visible))
                .hint(format!("Show or hide {}", entry.label))
                .bounds(6, y, 24, 20)
                .on_toggle({
                    let doc = doc_key.clone();
                    let layer = entry.id.clone();
                    move |visible| {
                        Msg::Map(MapMsg::Edit {
                            doc: doc.clone(),
                            edit: MapEditMsg::ToggleLayerVisibility {
                                layer: layer.clone(),
                                visible,
                            },
                        })
                    }
                }),
        );
        let active_row = &entry.id == active;
        let mut name_button = Button::new(entry.label.as_str())
            .toggle(true)
            .checked(active_row)
            .hint(format!("Edit {}", entry.label))
            .bounds(32, y, 128, 20)
            .on_toggle({
                let doc = doc_key.clone();
                let layer = entry.id.clone();
                move |_| {
                    Msg::Map(MapMsg::Edit {
                        doc: doc.clone(),
                        edit: MapEditMsg::SetActiveLayer(layer.clone()),
                    })
                }
            });
        if active_row {
            name_button = name_button.image(active_icon());
        }
        let name = ui.add(panel, name_button);
        rows.push(LayerRow {
            id: entry.id.clone(),
            eye,
            name,
        });
    }
    LayerListUi { panel, rows }
}

fn entry_visible_from_view(entry: &LayerEntry, view: &crate::map_doc::MapViewState) -> bool {
    match &entry.id {
        LayerId::Graphic(_) => view.layer_visible(entry.index),
        LayerId::Grid(_) => {
            if entry.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC) {
                view.show_specs
            } else {
                true
            }
        }
        LayerId::Entity(_) => true,
    }
}

/// Whether a layer's visibility eye is on for `doc`.
pub fn is_visible(doc: &MapDocument, layer: &LayerId) -> bool {
    match layer {
        LayerId::Graphic(key) => {
            let index = doc
                .layer_entries
                .iter()
                .find(|entry| entry.id == *layer)
                .map(|entry| entry.index);
            index.is_none_or(|index| doc.layer_visible(index))
                && !doc.edit.graphic_hidden.get(key).copied().unwrap_or(false)
        }
        LayerId::Grid(key) => doc.edit.grid_visible.get(key).copied().unwrap_or(true),
        LayerId::Entity(key) => doc.edit.entity_visible.get(key).copied().unwrap_or(true),
    }
}

/// Sets a layer's independent visibility eye and mirrors renderer-relevant
/// flags (graphic layer visibility, NPC/item spawn toggles, Specs overlay).
pub fn set_visible(doc: &mut MapDocument, schema: Option<&Schema>, layer: &LayerId, visible: bool) {
    match layer {
        LayerId::Graphic(key) => {
            if let Some(index) = doc
                .layer_entries
                .iter()
                .position(|entry| entry.id == *layer)
            {
                if doc.layers.len() <= index {
                    doc.layers.resize(index + 1, true);
                }
                doc.layers[index] = visible;
            }
            doc.edit.graphic_hidden.insert(key.clone(), !visible);
        }
        LayerId::Grid(key) => {
            if let Some(def) = schema.and_then(|s| s.grid_layer(key))
                && def.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC)
            {
                doc.show_specs = visible;
            }
            doc.edit.grid_visible.insert(key.clone(), visible);
        }
        LayerId::Entity(key) => {
            doc.edit.entity_visible.insert(key.clone(), visible);
            if let Some(role) = schema
                .and_then(|schema| schema.entity_layer(key))
                .and_then(|layer| layer.role.as_deref())
            {
                if role == "npc_spawn" {
                    doc.show_npcs = visible;
                } else if role == "item_spawn" {
                    doc.show_items = visible;
                }
            }
        }
    }
}

/// Synchronises the eye and active-row buttons with the document state.
pub fn sync(ui: &mut Ui<Msg>, doc: &MapDocument) {
    let Some(list) = &doc.layers_ui else {
        return;
    };
    for row in &list.rows {
        let visible = is_visible(doc, &row.id);
        if ui[row.eye].is_checked() != visible {
            ui[row.eye].set_checked(visible);
        }
        ui[row.eye].set_image(Some(eye_icon(visible)));
        let active = row.id == doc.edit.active_layer;
        if ui[row.name].is_checked() != active {
            ui[row.name].set_checked(active);
            ui[row.name].set_image(active.then(active_icon));
        }
    }
}

/// Syncs visibility keys after the entity-layer definitions are known.
pub fn ensure_state(doc: &mut MapDocument, schema: &Schema, view: &crate::map_doc::MapViewState) {
    let entries = layer_entries(schema);
    doc.layer_entries = entries.clone();
    let Some(map) = &schema.map else {
        return;
    };
    if doc.layers.len() < map.graphic_layers.len() {
        doc.layers.resize(map.graphic_layers.len(), true);
    }
    for (index, def) in map.graphic_layers.iter().enumerate() {
        doc.edit
            .graphic_hidden
            .entry(def.key.clone())
            .or_insert(!view.layer_visible(index));
    }
    for (index, def) in map.grid_layers.iter().enumerate() {
        let visible = if def.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC) {
            view.show_specs
        } else {
            true
        };
        let _ = index;
        doc.edit
            .grid_visible
            .entry(def.key.clone())
            .or_insert(visible);
    }
    for def in &map.entity_layers {
        let visible = match def.role.as_deref() {
            Some("npc_spawn") => view.show_npcs,
            Some("item_spawn") => view.show_items,
            _ => true,
        };
        doc.edit
            .entity_visible
            .entry(def.key.clone())
            .or_insert(visible);
    }
    if entries
        .iter()
        .any(|entry| entry.id == doc.edit.active_layer)
    {
        // keep the current active layer
    } else if let Some(first) = entries.first() {
        doc.edit.active_layer = first.id.clone();
    }
}

/// Keeps eye state in sync after toolbar toggles changed renderer flags.
pub fn sync_from_flags(doc: &mut MapDocument, schema: &Schema) {
    let Some(map) = &schema.map else {
        return;
    };
    for (index, def) in map.graphic_layers.iter().enumerate() {
        let visible = doc.layers.get(index).copied().unwrap_or(true);
        doc.edit.graphic_hidden.insert(def.key.clone(), !visible);
    }
    for def in &map.grid_layers {
        if def.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC) {
            doc.edit
                .grid_visible
                .insert(def.key.clone(), doc.show_specs);
        }
    }
    for def in &map.entity_layers {
        let visible = match def.role.as_deref() {
            Some("npc_spawn") => doc.show_npcs,
            Some("item_spawn") => doc.show_items,
            _ => doc
                .edit
                .entity_visible
                .get(&def.key)
                .copied()
                .unwrap_or(true),
        };
        doc.edit.entity_visible.insert(def.key.clone(), visible);
    }
}

/// Resolves the entity layer definition for a `LayerId::Entity`.
#[allow(dead_code)]
pub fn entity_layer<'a>(
    schema: &'a Schema,
    layer: &LayerId,
) -> Option<&'a eostudio_core::schema::EntityLayerDef> {
    match layer {
        LayerId::Entity(key) => schema.entity_layer(key),
        _ => None,
    }
}

/// Resolves a role-bearing entity layer (used by tests and editor helpers).
#[allow(dead_code)]
pub fn role_layer<'a>(
    schema: &'a Schema,
    role: &str,
) -> Option<&'a eostudio_core::schema::EntityLayerDef> {
    entity_layer_by_role(schema, role)
}
