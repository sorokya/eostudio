//! Schema layer list (graphic, grid and entity layers) with active layer and
//! independent visibility eyes (M7 D24).

use std::sync::{Arc, Mutex};

use bevel::{Align, Bevel, Canvas, Handle, Panel, Ui};

use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_layer_by_role, entity_layer_records,
};
use eostudio_core::schema::Schema;

use crate::documents::DocKey;
use crate::map_doc::MapDocument;
use crate::map_edit::MapEditMsg;
use crate::map_edit::tools::Tool;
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

pub fn layer_entries(schema: &Schema, map: Option<&CoreMapDocument>) -> Vec<LayerEntry> {
    let Some(map_schema) = &schema.map else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (index, layer) in map_schema.graphic_layers.iter().enumerate() {
        out.push(LayerEntry {
            id: LayerId::Graphic(layer.key.clone()),
            label: layer.label.clone(),
            kind: LayerKind::Graphic,
            index,
            role: None,
        });
    }
    for (index, layer) in map_schema.grid_layers.iter().enumerate() {
        out.push(LayerEntry {
            id: LayerId::Grid(layer.key.clone()),
            label: layer.label.clone(),
            kind: LayerKind::Grid,
            index,
            role: layer.role.clone(),
        });
    }
    for (index, layer) in map_schema.entity_layers.iter().enumerate() {
        if layer.role.as_deref() == Some("door_key")
            && map.is_none_or(|document| entity_layer_records(document, &layer.key).is_empty())
        {
            continue;
        }
        out.push(LayerEntry {
            id: LayerId::Entity(layer.key.clone()),
            label: crate::display::entity_layer_label(layer),
            kind: LayerKind::Entity,
            index,
            role: layer.role.clone(),
        });
    }
    out
}

/// Width of the compact layer column.
pub const LAYERS_WIDTH: i32 = 120;
/// Height of the header line above the rows.
pub const HEADER_HEIGHT: i32 = 20;
/// Height of one layer row.
pub const ROW_HEIGHT: i32 = 18;
/// Left column of the visibility checkbox.
pub const TOGGLE_X: i32 = 3;
/// Clicking left of this x toggles visibility instead of activating the layer.
pub const TOGGLE_ZONE: i32 = 21;
/// Right edge of the name text area.
const NAME_X: i32 = 22;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerRow {
    pub id: LayerId,
}

#[derive(Debug, Clone, Default)]
struct CanvasState {
    rows: Vec<(LayerId, String)>,
    visible: Vec<bool>,
    active: Option<LayerId>,
}

#[derive(Debug)]
pub struct LayerListUi {
    #[allow(dead_code)]
    pub panel: Handle<Panel>,
    pub canvas: Handle<Canvas<Msg>>,
    pub rows: Vec<LayerRow>,
    state: Arc<Mutex<CanvasState>>,
}

impl LayerListUi {
    /// The layer currently highlighted as active.
    #[cfg(test)]
    pub fn active_layer(&self) -> Option<LayerId> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .active
            .clone()
    }

    /// Whether row `index`'s visibility checkbox is currently on.
    #[cfg(test)]
    pub fn row_visible(&self, index: usize) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .visible
            .get(index)
            .copied()
            .unwrap_or(true)
    }

    /// Whether row `index`'s layer is currently drawn: its eye is on, or it is
    /// the active layer (which is always drawn while active).
    #[cfg(test)]
    pub fn row_shown(&self, index: usize) -> bool {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let visible = state.visible.get(index).copied().unwrap_or(true);
        let active = state
            .rows
            .get(index)
            .is_some_and(|(layer, _)| state.active.as_ref() == Some(layer));
        visible || active
    }

    /// Whether row `index` is the active layer with its eye off, the
    /// "shown while active" state.
    #[cfg(test)]
    pub fn row_active_hidden(&self, index: usize) -> bool {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let visible = state.visible.get(index).copied().unwrap_or(true);
        let active = state
            .rows
            .get(index)
            .is_some_and(|(layer, _)| state.active.as_ref() == Some(layer));
        active && !visible
    }
}

/// Builds the compact left layer column inside the map view.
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
            .bevel_outer(Bevel::None)
            .align(Align::Left)
            .bounds(0, 0, LAYERS_WIDTH, 0),
    );
    let state = Arc::new(Mutex::new(CanvasState {
        rows: entries
            .iter()
            .map(|entry| (entry.id.clone(), entry.label.clone()))
            .collect(),
        visible: entries
            .iter()
            .map(|entry| entry_visible_from_view(entry, view))
            .collect(),
        active: Some(active.clone()),
    }));
    let click_state = state.clone();
    let click_doc = doc_key.clone();
    let key_state = state.clone();
    let key_doc = doc_key.clone();
    let canvas = ui.add(
        panel,
        Canvas::new()
            .focusable(true)
            .accessible_name("Layers")
            .accessible_description("Layers: Up and Down choose the active layer; Space shows or hides it. The active layer is always drawn.")
            .align(Align::Client)
            .bounds(
                0,
                0,
                LAYERS_WIDTH,
                entries.len() as i32 * ROW_HEIGHT + HEADER_HEIGHT,
            )
            .on_key(move |event| {
                if !event.pressed {
                    return None;
                }
                let plain = !event.modifiers.ctrl && !event.modifiers.alt && !event.modifiers.logo;
                if !plain {
                    return None;
                }
                if let bevel::Key::Char(ch) = event.key
                    && let Some(tool) = Tool::from_shortcut(ch)
                {
                    return Some(Msg::Map(MapMsg::Edit {
                        doc: key_doc.clone(),
                        edit: MapEditMsg::SetTool(tool),
                    }));
                }
                let state = key_state.lock().unwrap_or_else(|error| error.into_inner());
                let len = state.rows.len();
                if len == 0 {
                    return None;
                }
                match event.key {
                    bevel::Key::Up | bevel::Key::Down | bevel::Key::Home | bevel::Key::End => {
                        let current = state
                            .active
                            .as_ref()
                            .and_then(|active| {
                                state.rows.iter().position(|(layer, _)| layer == active)
                            })
                            .unwrap_or(0);
                        let target = match event.key {
                            bevel::Key::Up => current.saturating_sub(1),
                            bevel::Key::Down => (current + 1).min(len - 1),
                            bevel::Key::Home => 0,
                            bevel::Key::End => len - 1,
                            _ => current,
                        };
                        if target == current {
                            return None;
                        }
                        let (layer, _) = state.rows.get(target)?.clone();
                        Some(Msg::Map(MapMsg::Edit {
                            doc: key_doc.clone(),
                            edit: MapEditMsg::SetActiveLayer(layer),
                        }))
                    }
                    bevel::Key::Space | bevel::Key::Enter => {
                        let active = state.active.clone()?;
                        let index = state.rows.iter().position(|(layer, _)| layer == &active)?;
                        let visible = !state.visible.get(index).copied().unwrap_or(true);
                        Some(Msg::Map(MapMsg::Edit {
                            doc: key_doc.clone(),
                            edit: MapEditMsg::ToggleLayerVisibility {
                                layer: active,
                                visible,
                            },
                        }))
                    }
                    _ => None,
                }
            })
            .on_mouse(move |event| {
                if event.kind != bevel::MouseKind::Down(bevel::MouseButton::Left) {
                    return None;
                }
                let index = (event.position.y - HEADER_HEIGHT) / ROW_HEIGHT;
                if event.position.y < HEADER_HEIGHT || index < 0 {
                    return None;
                }
                let state = click_state
                    .lock()
                    .unwrap_or_else(|error| error.into_inner());
                let index = index as usize;
                let (layer, _) = state.rows.get(index)?.clone();
                if event.position.x < TOGGLE_ZONE {
                    let visible = !state.visible.get(index).copied().unwrap_or(true);
                    Some(Msg::Map(MapMsg::Edit {
                        doc: click_doc.clone(),
                        edit: MapEditMsg::ToggleLayerVisibility { layer, visible },
                    }))
                } else {
                    Some(Msg::Map(MapMsg::Edit {
                        doc: click_doc.clone(),
                        edit: MapEditMsg::SetActiveLayer(layer),
                    }))
                }
            }),
    );
    let rows = entries
        .iter()
        .map(|entry| LayerRow {
            id: entry.id.clone(),
        })
        .collect();
    let list = LayerListUi {
        panel,
        canvas,
        rows,
        state,
    };
    draw_canvas(ui, &list);
    list
}

fn draw_canvas(ui: &mut Ui<Msg>, list: &LayerListUi) {
    let state = list
        .state
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let face = bevel::Color::rgb(0xd4d0c8);
    let highlight = bevel::Color::rgb(0x0a246a);
    let text = bevel::Color::rgb(0x000000);
    let white = bevel::Color::rgb(0xffffff);
    let eye = eostudio::icons::image(eostudio::icons::Icon::Eye);
    let eye_hidden = eostudio::icons::image(eostudio::icons::Icon::EyeHidden);
    ui[list.canvas].draw(|d| {
        d.fill_rect(
            bevel::Rect::new(
                0,
                0,
                LAYERS_WIDTH,
                HEADER_HEIGHT + state.rows.len() as i32 * ROW_HEIGHT,
            ),
            face,
        );
        d.bold_text(bevel::Point::new(6, 4), "Layers", text);
        d.line(
            bevel::Point::new(0, HEADER_HEIGHT - 1),
            bevel::Point::new(LAYERS_WIDTH, HEADER_HEIGHT - 1),
            bevel::Color::rgb(0xa0a0a0),
        );
        for (index, (id, label)) in state.rows.iter().enumerate() {
            let y = HEADER_HEIGHT + index as i32 * ROW_HEIGHT;
            let active = state.active.as_ref() == Some(id);
            if active {
                d.fill_rect(bevel::Rect::new(0, y, LAYERS_WIDTH, ROW_HEIGHT), highlight);
            }
            let visible = state.visible.get(index).copied().unwrap_or(true);
            let active_hidden = active && !visible;
            d.image(
                bevel::Point::new(TOGGLE_X, y + 1),
                if visible { &eye } else { &eye_hidden },
            );
            if active_hidden {
                // Distinct "shown while active" eye state: the eye is off but
                // the layer is drawn because it is active.
                d.fill_rect(
                    bevel::Rect::new(TOGGLE_X + 10, y + 10, 4, 4),
                    bevel::Color::rgb(0xf0c838),
                );
            }
            d.text(
                bevel::Point::new(NAME_X, y + 2),
                label,
                if active { white } else { text },
            );
        }
    });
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

/// Rebuilds the layer list rows and visibility/active highlights from `doc`
/// after a schema or project change, preserving the active layer and all
/// visibility eyes.
pub fn refresh_rows(ui: &mut Ui<Msg>, doc: &MapDocument) {
    let rows: Vec<(LayerId, String)> = doc
        .layer_entries
        .iter()
        .map(|entry| (entry.id.clone(), entry.label.clone()))
        .collect();
    let visible: Vec<bool> = doc
        .layer_entries
        .iter()
        .map(|entry| is_visible(doc, &entry.id))
        .collect();
    let active = doc.edit.active_layer.clone();
    let Some(list) = doc.layers_ui.as_ref() else {
        return;
    };
    {
        let mut state = list.state.lock().unwrap_or_else(|error| error.into_inner());
        state.rows = rows;
        state.visible = visible;
        state.active = Some(active);
    }
    draw_canvas(ui, list);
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

/// Synchronises the visibility checkboxes and active-row highlight with the document state.
pub fn sync(ui: &mut Ui<Msg>, doc: &MapDocument) {
    let Some(list) = &doc.layers_ui else {
        return;
    };
    {
        let mut state = list.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.rows.len() != list.rows.len() {
            return;
        }
        for (index, row) in list.rows.iter().enumerate() {
            let visible = is_visible(doc, &row.id);
            if let Some(slot) = state.visible.get_mut(index) {
                *slot = visible;
            }
        }
        if state.active.as_ref() != Some(&doc.edit.active_layer) {
            state.active = Some(doc.edit.active_layer.clone());
        }
    }
    draw_canvas(ui, list);
}

/// Syncs visibility keys after the entity-layer definitions are known.
pub fn ensure_state(
    doc: &mut MapDocument,
    schema: &Schema,
    view: &crate::map_doc::MapViewState,
    map: Option<&CoreMapDocument>,
) {
    let entries = layer_entries(schema, map);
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
            view.grid_layer_visible(index)
        };
        doc.edit.grid_visible.insert(def.key.clone(), visible);
    }
    for (index, def) in map.entity_layers.iter().enumerate() {
        let visible = match def.role.as_deref() {
            Some("npc_spawn") => view.show_npcs,
            Some("item_spawn") => view.show_items,
            _ => view.entity_layer_visible(index),
        };
        doc.edit.entity_visible.insert(def.key.clone(), visible);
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
