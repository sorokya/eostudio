//! Schema layer list (graphic, grid and entity layers) with active layer and
//! independent visibility eyes (M7 D24).

use std::sync::{Arc, Mutex};

use bevel::{Align, Bevel, Canvas, Handle, Label, Panel, Point, ScrollBox, TrackBar, Ui};

use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_layer_by_role, entity_layer_records,
};
use eostudio_core::schema::Schema;

use crate::app_colors::AppColors;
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

/// Width of the compact layer column, including the scroll bar and border.
pub const LAYERS_WIDTH: i32 = 134;
/// Width of the scrolling content inside the layer column.
pub const LAYERS_CONTENT_WIDTH: i32 = 114;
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
/// Height of one opacity slider row under the layer list.
pub const OPACITY_ROW_HEIGHT: i32 = 22;
/// Vertical gap between the last layer row and the opacity controls.
const OPACITY_TOP_GAP: i32 = 4;

#[derive(Debug, Clone, Default)]
struct CanvasState {
    rows: Vec<(LayerId, String)>,
    visible: Vec<bool>,
    active: Option<LayerId>,
}

#[derive(Debug)]
pub struct LayerListUi {
    pub scroll: Handle<ScrollBox>,
    body: Handle<Panel>,
    pub canvas: Handle<Canvas<Msg>>,
    spec_label: Handle<Label>,
    pub spec_slider: Handle<TrackBar<Msg>>,
    spec_value: Handle<Label>,
    marker_label: Handle<Label>,
    pub marker_slider: Handle<TrackBar<Msg>>,
    marker_value: Handle<Label>,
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

    /// The row labels and ids currently drawn in the panel.
    #[cfg(test)]
    pub fn row_names(&self) -> Vec<(LayerId, String)> {
        self.state
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .rows
            .clone()
    }

    /// The active row index in the current panel order.
    #[cfg(test)]
    pub fn active_row_index(&self) -> Option<usize> {
        let state = self.state.lock().unwrap_or_else(|error| error.into_inner());
        let active = state.active.as_ref()?;
        state.rows.iter().position(|(id, _)| id == active)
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
    let list_scroll = ui.add(
        panel,
        ScrollBox::new()
            .align(Align::Client)
            .bounds(0, 0, LAYERS_WIDTH, 0),
    );
    let body = ui.add(
        list_scroll,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, LAYERS_CONTENT_WIDTH, 1),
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
    let list_height = entries.len() as i32 * ROW_HEIGHT + HEADER_HEIGHT;
    let canvas = ui.add(
        body,
        Canvas::new()
            .focusable(true)
            .with_accessible_name("Layers")
            .with_accessible_description("Layers: Up and Down choose the active layer; Space shows or hides it. The active layer is always drawn.")
            .align(Align::Top)
            .bounds(0, 0, LAYERS_CONTENT_WIDTH, list_height)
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
    let spec_row = list_height + OPACITY_TOP_GAP;
    let marker_row = spec_row + OPACITY_ROW_HEIGHT;
    let spec_initial = i32::from(view.spec_opacity.clamp(
        eostudio_render::map::OPACITY_MIN,
        eostudio_render::map::OPACITY_MAX,
    ));
    let marker_initial = i32::from(view.marker_opacity.clamp(
        eostudio_render::map::OPACITY_MIN,
        eostudio_render::map::OPACITY_MAX,
    ));
    let spec_doc = doc_key.clone();
    let marker_doc = doc_key.clone();
    let spec_label = ui.add(
        body,
        Label::new("Specs")
            .show_accel_char(false)
            .bounds(4, spec_row + 2, 40, 14),
    );
    let spec_slider = ui.add(
        body,
        TrackBar::horizontal()
            .compact()
            .with_range(
                i32::from(eostudio_render::map::OPACITY_MIN),
                i32::from(eostudio_render::map::OPACITY_MAX),
            )
            .with_position(spec_initial)
            .default_position(i32::from(eostudio_render::map::SPEC_OPACITY_DEFAULT))
            .line_size(5)
            .page_size(10)
            .with_accessible_name("Specs opacity")
            .with_accessible_description(
                "Opacity of the Specs overlay on the map, from 10 to 100 percent. Double-click for the default.",
            )
            .with_hint("Specs overlay opacity on the map; double-click resets to 35%")
            .bounds(44, spec_row + 1, 48, 16)
            .on_change(move |value| {
                Msg::Map(MapMsg::SetOpacity {
                    doc: spec_doc.clone(),
                    spec: Some(value as u8),
                    marker: None,
                })
            }),
    );
    let spec_value = ui.add(
        body,
        Label::new(format!("{spec_initial}%"))
            .show_accel_char(false)
            .bounds(94, spec_row + 2, 26, 14),
    );
    let marker_label = ui.add(
        body,
        Label::new("Markers")
            .show_accel_char(false)
            .bounds(4, marker_row + 2, 42, 14),
    );
    let marker_slider = ui.add(
        body,
        TrackBar::horizontal()
            .compact()
            .with_range(
                i32::from(eostudio_render::map::OPACITY_MIN),
                i32::from(eostudio_render::map::OPACITY_MAX),
            )
            .with_position(marker_initial)
            .default_position(i32::from(eostudio_render::map::MARKER_OPACITY_DEFAULT))
            .line_size(5)
            .page_size(10)
            .with_accessible_name("Markers opacity")
            .with_accessible_description(
                "Opacity of warps, signs and spawn markers on the map, from 10 to 100 percent. Double-click for the default.",
            )
            .with_hint("Marker overlay opacity on the map; double-click resets to 70%")
            .bounds(44, marker_row + 1, 48, 16)
            .on_change(move |value| {
                Msg::Map(MapMsg::SetOpacity {
                    doc: marker_doc.clone(),
                    spec: None,
                    marker: Some(value as u8),
                })
            }),
    );
    let marker_value = ui.add(
        body,
        Label::new(format!("{marker_initial}%"))
            .show_accel_char(false)
            .bounds(94, marker_row + 2, 26, 14),
    );
    let list = LayerListUi {
        scroll: list_scroll,
        body,
        canvas,
        spec_label,
        spec_slider,
        spec_value,
        marker_label,
        marker_slider,
        marker_value,
        state,
    };
    layout_layers(ui, &list, entries.len());
    draw_canvas(ui, &list);
    list
}

/// Total height of the scrolling layer column: rows, gap and both sliders.
fn layer_list_content_height(row_count: usize) -> i32 {
    let list_height = HEADER_HEIGHT + row_count as i32 * ROW_HEIGHT;
    list_height + OPACITY_TOP_GAP + 2 * OPACITY_ROW_HEIGHT + 4
}

/// Places the canvas, rows and opacity controls after the layer count changes.
fn layout_layers(ui: &mut Ui<Msg>, list: &LayerListUi, row_count: usize) {
    let list_height = HEADER_HEIGHT + row_count as i32 * ROW_HEIGHT;
    let spec_row = list_height + OPACITY_TOP_GAP;
    let marker_row = spec_row + OPACITY_ROW_HEIGHT;
    let content_height = layer_list_content_height(row_count);
    ui[list.body].set_bounds(0, 0, LAYERS_CONTENT_WIDTH, content_height);
    ui[list.canvas].set_bounds(0, 0, LAYERS_CONTENT_WIDTH, list_height);
    ui[list.spec_label].set_bounds(4, spec_row + 2, 40, 14);
    ui[list.spec_slider].set_bounds(44, spec_row + 1, 48, 16);
    ui[list.spec_value].set_bounds(94, spec_row + 2, 26, 14);
    ui[list.marker_label].set_bounds(4, marker_row + 2, 42, 14);
    ui[list.marker_slider].set_bounds(44, marker_row + 1, 48, 16);
    ui[list.marker_value].set_bounds(94, marker_row + 2, 26, 14);
}

/// Scrolls the active row into the layer column's viewport.
fn ensure_active_visible(ui: &mut Ui<Msg>, list: &LayerListUi) {
    let Some(rect) = ui.widget_rect(list.scroll) else {
        return;
    };
    let state = list.state.lock().unwrap_or_else(|error| error.into_inner());
    let Some(active) = state.active.as_ref() else {
        return;
    };
    let Some(index) = state.rows.iter().position(|(id, _)| id == active) else {
        return;
    };
    let row_count = state.rows.len();
    drop(state);
    let view_height = (rect.height - 4).max(1);
    let max_scroll = (layer_list_content_height(row_count) - view_height).max(0);
    let top = HEADER_HEIGHT + index as i32 * ROW_HEIGHT;
    let bottom = top + ROW_HEIGHT;
    let current = ui[list.scroll].scroll_position().y;
    let next = if top < current {
        top
    } else if bottom > current + view_height {
        bottom - view_height
    } else {
        current
    }
    .clamp(0, max_scroll);
    if next != current {
        ui[list.scroll].set_scroll_position(Point::new(0, next));
    }
}

fn draw_canvas(ui: &mut Ui<Msg>, list: &LayerListUi) {
    let state = list
        .state
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let scheme = ui.scheme().clone();
    let colors = AppColors::from_scheme(&scheme);
    let face = scheme.button_face;
    let highlight = scheme.highlight;
    let text = scheme.window_text;
    let white = scheme.highlight_text;
    let line = scheme.button_shadow;
    let active_hidden_mark = colors.warning;
    let eye = eostudio::icons::image(eostudio::icons::Icon::Eye);
    let eye_hidden = eostudio::icons::image(eostudio::icons::Icon::EyeHidden);
    ui[list.canvas].draw(move |d| {
        d.fill_rect(
            bevel::Rect::new(
                0,
                0,
                LAYERS_CONTENT_WIDTH,
                HEADER_HEIGHT + state.rows.len() as i32 * ROW_HEIGHT,
            ),
            face,
        );
        d.bold_text(bevel::Point::new(6, 4), "Layers", text);
        d.line(
            bevel::Point::new(0, HEADER_HEIGHT - 1),
            bevel::Point::new(LAYERS_CONTENT_WIDTH, HEADER_HEIGHT - 1),
            line,
        );
        for (index, (id, label)) in state.rows.iter().enumerate() {
            let y = HEADER_HEIGHT + index as i32 * ROW_HEIGHT;
            let active = state.active.as_ref() == Some(id);
            if active {
                d.fill_rect(
                    bevel::Rect::new(0, y, LAYERS_CONTENT_WIDTH, ROW_HEIGHT),
                    highlight,
                );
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
                    active_hidden_mark,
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
    let row_count = rows.len();
    {
        let mut state = list.state.lock().unwrap_or_else(|error| error.into_inner());
        state.rows = rows;
        state.visible = visible;
        state.active = Some(active);
    }
    layout_layers(ui, list, row_count);
    ensure_active_visible(ui, list);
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
    let active_changed = {
        let mut state = list.state.lock().unwrap_or_else(|error| error.into_inner());
        if state.rows.is_empty() {
            return;
        }
        let row_len = state.rows.len();
        if state.visible.len() != row_len {
            state.visible.resize(row_len, true);
        }
        let rows: Vec<LayerId> = state.rows.iter().map(|(id, _)| id.clone()).collect();
        for (index, id) in rows.iter().enumerate() {
            let visible = is_visible(doc, id);
            if let Some(slot) = state.visible.get_mut(index) {
                *slot = visible;
            }
        }
        let changed = state.active.as_ref() != Some(&doc.edit.active_layer);
        if changed {
            state.active = Some(doc.edit.active_layer.clone());
        }
        changed
    };
    if active_changed {
        ensure_active_visible(ui, list);
    }
    let spec = i32::from(doc.spec_opacity.clamp(
        eostudio_render::map::OPACITY_MIN,
        eostudio_render::map::OPACITY_MAX,
    ));
    if ui[list.spec_slider].position() != spec {
        ui[list.spec_slider].set_position(spec);
    }
    let marker = i32::from(doc.marker_opacity.clamp(
        eostudio_render::map::OPACITY_MIN,
        eostudio_render::map::OPACITY_MAX,
    ));
    if ui[list.marker_slider].position() != marker {
        ui[list.marker_slider].set_position(marker);
    }
    let spec_caption = format!("{spec}%");
    if ui[list.spec_value].caption() != spec_caption {
        ui[list.spec_value].set_caption(&spec_caption);
    }
    let marker_caption = format!("{marker}%");
    if ui[list.marker_value].caption() != marker_caption {
        ui[list.marker_value].set_caption(&marker_caption);
    }
    draw_canvas(ui, list);
}

/// Follows a layer from the previous schema to the new one across key renames.
fn follow_layer(
    old_entries: &[LayerEntry],
    new_entries: &[LayerEntry],
    old_id: &LayerId,
) -> Option<LayerId> {
    if new_entries.iter().any(|entry| &entry.id == old_id) {
        return Some(old_id.clone());
    }
    let old = old_entries.iter().find(|entry| &entry.id == old_id)?;
    new_entries
        .iter()
        .find(|entry| entry.kind == old.kind && entry.label == old.label)
        .or_else(|| {
            new_entries.iter().find(|entry| {
                entry.kind == old.kind
                    && entry.index == old.index
                    && !old_entries.iter().any(|known| known.id == entry.id)
            })
        })
        .map(|entry| entry.id.clone())
}

fn transfer_layer_key(
    map: &mut std::collections::HashMap<String, bool>,
    old_entries: &[LayerEntry],
    new_entries: &[LayerEntry],
) {
    for old in old_entries {
        let Some(new_id) = follow_layer(old_entries, new_entries, &old.id) else {
            continue;
        };
        if new_id == old.id || map.contains_key(new_id.key()) {
            continue;
        }
        if let Some(value) = map.remove(old.id.key()) {
            map.insert(new_id.key().to_owned(), value);
        }
    }
}

/// Syncs visibility keys after the entity-layer definitions are known.
pub fn ensure_state(
    doc: &mut MapDocument,
    schema: &Schema,
    view: &crate::map_doc::MapViewState,
    map: Option<&CoreMapDocument>,
) {
    let old_entries = doc.layer_entries.clone();
    let old_active = doc.edit.active_layer.clone();
    let entries = layer_entries(schema, map);
    let initial = doc.edit.graphic_hidden.is_empty()
        && doc.edit.grid_visible.is_empty()
        && doc.edit.entity_visible.is_empty();
    transfer_layer_key(&mut doc.edit.graphic_hidden, &old_entries, &entries);
    transfer_layer_key(&mut doc.edit.grid_visible, &old_entries, &entries);
    transfer_layer_key(&mut doc.edit.entity_visible, &old_entries, &entries);
    doc.layer_entries = entries.clone();
    let Some(map_schema) = &schema.map else {
        return;
    };
    let mut graphic_visible = Vec::with_capacity(map_schema.graphic_layers.len());
    for (index, def) in map_schema.graphic_layers.iter().enumerate() {
        let visible = match doc.edit.graphic_hidden.get(&def.key) {
            Some(hidden) => !*hidden,
            None => {
                let visible = if initial {
                    view.layer_visible(index)
                } else {
                    true
                };
                doc.edit.graphic_hidden.insert(def.key.clone(), !visible);
                visible
            }
        };
        graphic_visible.push(visible);
    }
    doc.layers = graphic_visible;
    for (index, def) in map_schema.grid_layers.iter().enumerate() {
        if doc.edit.grid_visible.contains_key(&def.key) {
            continue;
        }
        let visible = if def.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC) {
            if initial {
                view.show_specs
            } else {
                doc.show_specs
            }
        } else if initial {
            view.grid_layer_visible(index)
        } else {
            true
        };
        doc.edit.grid_visible.insert(def.key.clone(), visible);
    }
    for (index, def) in map_schema.entity_layers.iter().enumerate() {
        if doc.edit.entity_visible.contains_key(&def.key) {
            continue;
        }
        let visible = match def.role.as_deref() {
            Some("npc_spawn") => {
                if initial {
                    view.show_npcs
                } else {
                    doc.show_npcs
                }
            }
            Some("item_spawn") => {
                if initial {
                    view.show_items
                } else {
                    doc.show_items
                }
            }
            _ if initial => view.entity_layer_visible(index),
            _ => true,
        };
        doc.edit.entity_visible.insert(def.key.clone(), visible);
    }
    if let Some(active) = follow_layer(&old_entries, &entries, &old_active)
        && entries.iter().any(|entry| entry.id == active)
    {
        doc.edit.active_layer = active;
    } else if !entries
        .iter()
        .any(|entry| entry.id == doc.edit.active_layer)
        && let Some(first) = entries.first()
    {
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
