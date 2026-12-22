//! Map selection clipboard: copy/cut/paste across maps and documents (M7 D32).
//!
//! The clipboard itself is owned by the application so it survives map tab
//! switches and project changes. Cells are stored per schema layer for the
//! selection rectangle; entity records keep every field and reference and get
//! their coordinates rewritten only when pasted. Cut, paste and delete are one
//! `Command::Composite` undo step on the map document's undo stack.

use bevel::{Key as BevelKey, MouseButton, MouseEvent, MouseKind, Ui};
use eostudio_core::edit::Command;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_cell_records, entity_coord, entity_layer_by_role,
    enum_value_i32, graphic_cell, grid_cell, map_height, map_width, set_entity_coord,
};
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::Schema;
use eostudio_render::Scene;
use eostudio_render::map::{MapPreview, PREVIEW_ALPHA, PreviewGraphic, PreviewGrid};

use crate::app::App;
use crate::documents::DocKey;
use crate::map_doc::MapDocument as ViewDocument;
use crate::map_edit::layers::{self, LayerId};
use crate::map_edit::select::{Selection, append_iso_rect_overlay};
use crate::msg::Msg;

/// One layer's copied cells, row-major from the selection's top-left tile.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipboardLayer {
    Graphic {
        key: String,
        cells: Vec<Option<i32>>,
    },
    Grid {
        key: String,
        cells: Vec<Option<Value>>,
    },
    Entity {
        key: String,
        cells: Vec<Vec<Record>>,
    },
}

impl ClipboardLayer {
    #[allow(dead_code)]
    pub fn key(&self) -> &str {
        match self {
            Self::Graphic { key, .. } | Self::Grid { key, .. } | Self::Entity { key, .. } => key,
        }
    }

    #[allow(dead_code)]
    pub fn layer_id(&self) -> LayerId {
        match self {
            Self::Graphic { key, .. } => LayerId::Graphic(key.clone()),
            Self::Grid { key, .. } => LayerId::Grid(key.clone()),
            Self::Entity { key, .. } => LayerId::Entity(key.clone()),
        }
    }
}

/// A copied map region. `width`/`height` are tile counts (not coordinates).
#[derive(Debug, Clone)]
pub struct MapClipboard {
    pub width: i32,
    pub height: i32,
    pub layers: Vec<ClipboardLayer>,
}

impl MapClipboard {
    /// Number of layer cells in the copied rectangle (for status messages).
    #[allow(dead_code)]
    pub fn total_cells(&self) -> usize {
        self.width.max(0) as usize * self.height.max(0) as usize * self.layers.len()
    }
}

/// Floating paste preview state in one map view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PastePreview {
    pub width: i32,
    pub height: i32,
    /// Top-left tile the paste would land on, following the pointer.
    pub tile: Option<(i32, i32)>,
}

/// Which layers copy, cut, paste and delete act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipboardScope {
    /// Visible layers only. Hidden layers are skipped and named in the status
    /// message.
    VisibleLayers,
    /// Every schema layer, including hidden ones (the default); hidden layers
    /// are named in the status message.
    #[default]
    AllLayers,
    /// Only the active layer, whether or not it is visible; other layers are
    /// named as skipped.
    ActiveLayer,
}

impl ClipboardScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::VisibleLayers => "Visible Layers",
            Self::AllLayers => "All Layers",
            Self::ActiveLayer => "Active Layer",
        }
    }
}

/// The layers a clipboard operation selected, split for status reporting.
#[derive(Debug, Clone, Default)]
pub struct ScopeLayers {
    pub included: Vec<LayerId>,
    pub skipped: Vec<LayerId>,
    pub hidden_included: Vec<LayerId>,
}

/// Plain label of one schema layer for status messages.
pub fn layer_label(schema: &Schema, layer: &LayerId) -> String {
    match layer {
        LayerId::Graphic(key) => schema
            .graphic_layer(key)
            .map(|def| def.label.clone())
            .unwrap_or_else(|| key.clone()),
        LayerId::Grid(key) => schema
            .grid_layer(key)
            .map(|def| def.label.clone())
            .unwrap_or_else(|| key.clone()),
        LayerId::Entity(key) => schema
            .entity_layer(key)
            .map(crate::display::entity_layer_label)
            .unwrap_or_else(|| key.clone()),
    }
}

fn layer_labels(schema: &Schema, layers: &[LayerId]) -> String {
    layers
        .iter()
        .map(|layer| layer_label(schema, layer))
        .collect::<Vec<_>>()
        .join(", ")
}

fn all_layers(schema: &Schema) -> Vec<LayerId> {
    let Some(map) = &schema.map else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for layer in &map.graphic_layers {
        out.push(LayerId::Graphic(layer.key.clone()));
    }
    for layer in &map.grid_layers {
        out.push(LayerId::Grid(layer.key.clone()));
    }
    for layer in &map.entity_layers {
        out.push(LayerId::Entity(layer.key.clone()));
    }
    out
}

/// Splits all schema layers into the ones `scope` includes and the ones it
/// skips, recording hidden layers explicitly.
fn scoped_layers(view: &ViewDocument, schema: &Schema, scope: ClipboardScope) -> ScopeLayers {
    let mut out = ScopeLayers::default();
    for id in all_layers(schema) {
        let visible = layers::is_visible(view, &id);
        let include = match scope {
            ClipboardScope::VisibleLayers => visible,
            ClipboardScope::AllLayers => true,
            ClipboardScope::ActiveLayer => view.edit.active_layer == id,
        };
        if include {
            if !visible {
                out.hidden_included.push(id.clone());
            }
            out.included.push(id);
        } else {
            out.skipped.push(id);
        }
    }
    out
}

/// Splits the layers already in a clipboard for pasting into `view` under
/// `scope`.
fn scoped_clipboard_layers(
    view: &ViewDocument,
    _schema: &Schema,
    clipboard: &MapClipboard,
    scope: ClipboardScope,
) -> ScopeLayers {
    let mut out = ScopeLayers::default();
    for layer in &clipboard.layers {
        let id = layer.layer_id();
        let visible = layers::is_visible(view, &id);
        let include = match scope {
            ClipboardScope::VisibleLayers => visible,
            ClipboardScope::AllLayers => true,
            ClipboardScope::ActiveLayer => view.edit.active_layer == id,
        };
        if include {
            if !visible {
                out.hidden_included.push(id.clone());
            }
            out.included.push(id);
        } else {
            out.skipped.push(id);
        }
    }
    out
}

fn scope_note(schema: &Schema, scope: ClipboardScope, picked: &ScopeLayers) -> String {
    let mut parts = Vec::new();
    if !picked.hidden_included.is_empty() {
        parts.push(format!(
            "hidden included: {}",
            layer_labels(schema, &picked.hidden_included)
        ));
    }
    if !picked.skipped.is_empty() {
        let skipped = layer_labels(schema, &picked.skipped);
        let note = if scope == ClipboardScope::VisibleLayers {
            format!("skipped hidden: {skipped}")
        } else {
            format!("skipped: {skipped}")
        };
        parts.push(note);
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" ({})", parts.join("; "))
    }
}

fn copy_status(
    verb: &str,
    schema: &Schema,
    width: i32,
    height: i32,
    scope: ClipboardScope,
    picked: &ScopeLayers,
) -> String {
    let count = picked.included.len();
    let included = layer_labels(schema, &picked.included);
    let scope_label = match scope {
        ClipboardScope::VisibleLayers => String::new(),
        ClipboardScope::AllLayers => " (all layers)".to_owned(),
        ClipboardScope::ActiveLayer => " (active layer)".to_owned(),
    };
    let mut message = format!(
        "{verb} {width}\u{00d7}{height} tiles on {} layer{}",
        count,
        if count == 1 { "" } else { "s" }
    );
    if !included.is_empty() {
        message.push_str(": ");
        message.push_str(&included);
    }
    message.push_str(&scope_label);
    message.push_str(&scope_note(schema, scope, picked));
    message
}

/// Result of building a paste command.
#[derive(Debug, Default)]
pub struct PasteOutcome {
    pub command: Option<Command>,
    /// Layer cells skipped because their destination tile is outside the map.
    pub clipped: usize,
    /// Layer cells that landed inside the map.
    #[allow(dead_code)]
    pub placed: usize,
}

/// Extracts `selection` from the layers chosen by `scope`.
pub fn extract_clipboard_scoped(
    view: &ViewDocument,
    schema: &Schema,
    map: &CoreMapDocument,
    selection: Selection,
    scope: ClipboardScope,
) -> Option<(MapClipboard, ScopeLayers)> {
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let selection = selection.clamp_to(width, height)?;
    let w = selection.width();
    let h = selection.height();
    let picked = scoped_layers(view, schema, scope);
    let mut layers_out = Vec::new();
    for id in &picked.included {
        match id {
            LayerId::Graphic(key) => {
                if schema.graphic_layer(key).is_none() {
                    continue;
                }
                let mut cells = Vec::with_capacity((w * h).max(0) as usize);
                for y in selection.y0..=selection.y1 {
                    for x in selection.x0..=selection.x1 {
                        cells.push(graphic_cell(map, key, x, y));
                    }
                }
                layers_out.push(ClipboardLayer::Graphic {
                    key: key.clone(),
                    cells,
                });
            }
            LayerId::Grid(key) => {
                if schema.grid_layer(key).is_none() {
                    continue;
                }
                let mut cells = Vec::with_capacity((w * h).max(0) as usize);
                for y in selection.y0..=selection.y1 {
                    for x in selection.x0..=selection.x1 {
                        cells.push(grid_cell(map, key, x, y));
                    }
                }
                layers_out.push(ClipboardLayer::Grid {
                    key: key.clone(),
                    cells,
                });
            }
            LayerId::Entity(key) => {
                let Some(def) = schema.entity_layer(key) else {
                    continue;
                };
                let mut cells = Vec::with_capacity((w * h).max(0) as usize);
                for y in selection.y0..=selection.y1 {
                    for x in selection.x0..=selection.x1 {
                        cells.push(entity_cell_records(map, def, x, y));
                    }
                }
                layers_out.push(ClipboardLayer::Entity {
                    key: key.clone(),
                    cells,
                });
            }
        }
    }
    Some((
        MapClipboard {
            width: w,
            height: h,
            layers: layers_out,
        },
        picked,
    ))
}

/// Builds the one-step clear command for `clear_selection` on the selected
/// layers. Empty cells produce no commands.
fn build_clear_command(
    project: &Project,
    map_key: &Key,
    view: &ViewDocument,
    selection: Selection,
    scope: ClipboardScope,
) -> Option<Command> {
    let schema = project.map_schema()?;
    let map = project.map_documents.get(map_key)?;
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let selection = selection.clamp_to(width, height)?;
    let mut commands: Vec<Command> = Vec::new();
    for id in scoped_layers(view, schema, scope).included {
        match id {
            LayerId::Graphic(key) => {
                for y in selection.y0..=selection.y1 {
                    for x in selection.x0..=selection.x1 {
                        let Some(old) = graphic_cell(map, &key, x, y) else {
                            continue;
                        };
                        commands.push(Command::SetMapGraphicTile {
                            key: map_key.clone(),
                            layer: key.clone(),
                            x,
                            y,
                            old: Some(old),
                            new: None,
                        });
                    }
                }
            }
            LayerId::Grid(key) => {
                for y in selection.y0..=selection.y1 {
                    for x in selection.x0..=selection.x1 {
                        let Some(old) = grid_cell(map, &key, x, y) else {
                            continue;
                        };
                        commands.push(Command::SetMapGridTile {
                            key: map_key.clone(),
                            layer: key.clone(),
                            x,
                            y,
                            old: Some(old),
                            new: None,
                        });
                    }
                }
            }
            LayerId::Entity(key) => {
                let Some(def) = schema.entity_layer(&key) else {
                    continue;
                };
                let list = map
                    .entity_layers
                    .get(&key)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                for y in selection.y0..=selection.y1 {
                    for x in selection.x0..=selection.x1 {
                        let old: Vec<(usize, Record)> = list
                            .iter()
                            .enumerate()
                            .filter(|(_, record)| entity_coord(&def.fields, record) == Some((x, y)))
                            .map(|(index, record)| (index, record.clone()))
                            .collect();
                        if old.is_empty() {
                            continue;
                        }
                        commands.push(Command::SetMapEntities {
                            key: map_key.clone(),
                            layer: key.clone(),
                            x,
                            y,
                            old,
                            new: Vec::new(),
                        });
                    }
                }
            }
        }
    }
    if commands.is_empty() {
        None
    } else {
        Some(Command::Composite(commands))
    }
}

/// Builds the one-step paste command and counts clipped/placed layer cells.
/// Empty source cells are skipped by default so pasting a shape does not erase
/// the map around it; pass `exact_replace` (the Exact Replace option) to write
/// empty cells too.
#[allow(dead_code)]
pub fn build_paste_command(
    project: &Project,
    map_key: &Key,
    clipboard: &MapClipboard,
    destination: (i32, i32),
) -> PasteOutcome {
    build_paste_command_exact(project, map_key, clipboard, destination, false)
}

/// Builds the paste command with the Exact Replace option: empty source cells
/// clear the destination cells instead of leaving them untouched.
pub fn build_paste_command_exact(
    project: &Project,
    map_key: &Key,
    clipboard: &MapClipboard,
    destination: (i32, i32),
    exact_replace: bool,
) -> PasteOutcome {
    let Some(schema) = project.map_schema() else {
        return PasteOutcome::default();
    };
    let Some(map) = project.map_documents.get(map_key) else {
        return PasteOutcome::default();
    };
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let mut commands: Vec<Command> = Vec::new();
    let mut clipped = 0usize;
    let mut placed = 0usize;
    let w = clipboard.width.max(0);
    let h = clipboard.height.max(0);
    for layer in &clipboard.layers {
        match layer {
            ClipboardLayer::Graphic { key, cells } => {
                if schema.graphic_layer(key).is_none() {
                    continue;
                }
                for sy in 0..h {
                    for sx in 0..w {
                        let tx = destination.0 + sx;
                        let ty = destination.1 + sy;
                        if tx < 0 || ty < 0 || tx > width || ty > height {
                            clipped += 1;
                            continue;
                        }
                        let idx = (sy * w + sx) as usize;
                        let cell = cells.get(idx).copied().flatten();
                        if cell.is_none() && !exact_replace {
                            continue;
                        }
                        placed += 1;
                        let new = cell;
                        let old = graphic_cell(map, key, tx, ty);
                        if old != new {
                            commands.push(Command::SetMapGraphicTile {
                                key: map_key.clone(),
                                layer: key.clone(),
                                x: tx,
                                y: ty,
                                old,
                                new,
                            });
                        }
                    }
                }
            }
            ClipboardLayer::Grid { key, cells } => {
                if schema.grid_layer(key).is_none() {
                    continue;
                }
                for sy in 0..h {
                    for sx in 0..w {
                        let tx = destination.0 + sx;
                        let ty = destination.1 + sy;
                        if tx < 0 || ty < 0 || tx > width || ty > height {
                            clipped += 1;
                            continue;
                        }
                        let idx = (sy * w + sx) as usize;
                        let cell = cells.get(idx).cloned().flatten();
                        if cell.is_none() && !exact_replace {
                            continue;
                        }
                        placed += 1;
                        let new = cell;
                        let old = grid_cell(map, key, tx, ty);
                        if old != new {
                            commands.push(Command::SetMapGridTile {
                                key: map_key.clone(),
                                layer: key.clone(),
                                x: tx,
                                y: ty,
                                old,
                                new,
                            });
                        }
                    }
                }
            }
            ClipboardLayer::Entity { key, cells } => {
                let Some(def) = schema.entity_layer(key) else {
                    continue;
                };
                let list = map.entity_layers.get(key).map(Vec::as_slice).unwrap_or(&[]);
                for sy in 0..h {
                    for sx in 0..w {
                        let tx = destination.0 + sx;
                        let ty = destination.1 + sy;
                        if tx < 0 || ty < 0 || tx > width || ty > height {
                            clipped += 1;
                            continue;
                        }
                        let idx = (sy * w + sx) as usize;
                        let cell = cells.get(idx).cloned().unwrap_or_default();
                        if cell.is_empty() && !exact_replace {
                            continue;
                        }
                        placed += 1;
                        let mut new_records: Vec<Record> = cell
                            .into_iter()
                            .map(|mut record| {
                                set_entity_coord(def, &mut record, tx, ty);
                                record
                            })
                            .collect();
                        if !def.stack && new_records.len() > 1 {
                            new_records.truncate(1);
                        }
                        let old: Vec<(usize, Record)> = list
                            .iter()
                            .enumerate()
                            .filter(|(_, record)| {
                                entity_coord(&def.fields, record) == Some((tx, ty))
                            })
                            .map(|(index, record)| (index, record.clone()))
                            .collect();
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
                            layer: key.clone(),
                            x: tx,
                            y: ty,
                            old,
                            new,
                        });
                    }
                }
            }
        }
    }
    PasteOutcome {
        command: (!commands.is_empty()).then(|| Command::Composite(commands)),
        clipped,
        placed,
    }
}

/// Copies the current selection to the application clipboard; `cut` also
/// clears the selected cells on the copied layers as one undo step.
pub fn copy_or_cut_selection(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, cut: bool) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let scope = app.clipboard_scope;
    let data = {
        let DocKey::Map(map_key) = &app.documents[index].key else {
            return false;
        };
        let map_key = map_key.clone();
        let Some(view) = app.documents[index].map.as_ref() else {
            return false;
        };
        let Some(selection) = view.edit.selection else {
            crate::shell::status::set_message(ui, app.status, "Nothing selected");
            return false;
        };
        let Some(open) = app.open.as_ref() else {
            return false;
        };
        let Some(schema) = open.project.map_schema() else {
            return false;
        };
        let Some(map) = open.project.map_documents.get(&map_key) else {
            return false;
        };
        let Some((clipboard, picked)) =
            extract_clipboard_scoped(view, schema, map, selection, scope)
        else {
            crate::shell::status::set_message(ui, app.status, "Nothing selected");
            return false;
        };
        let clear = if cut {
            build_clear_command(&open.project, &map_key, view, selection, scope)
        } else {
            None
        };
        (clipboard, clear, schema.clone(), picked)
    };
    let (clipboard, clear, schema, picked) = data;
    let width = clipboard.width;
    let height = clipboard.height;
    app.clipboard = Some(clipboard);
    if cut {
        if let Some(command) = clear
            && let Err(error) = app.execute_command(ui, doc_key, command, false)
        {
            crate::shell::status::set_message(ui, app.status, format!("Cut failed: {error}"));
            return false;
        }
        crate::shell::status::set_message(
            ui,
            app.status,
            copy_status("Cut", &schema, width, height, scope, &picked),
        );
    } else {
        crate::shell::status::set_message(
            ui,
            app.status,
            copy_status("Copied", &schema, width, height, scope, &picked),
        );
    }
    true
}

/// Clears the selected cells on the scoped layers as one undo step.
pub fn delete_selection(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let scope = app.clipboard_scope;
    let data = {
        let DocKey::Map(map_key) = &app.documents[index].key else {
            return false;
        };
        let map_key = map_key.clone();
        let Some(view) = app.documents[index].map.as_ref() else {
            return false;
        };
        let Some(selection) = view.edit.selection else {
            return false;
        };
        let Some(open) = app.open.as_ref() else {
            return false;
        };
        let Some(schema) = open.project.map_schema() else {
            return false;
        };
        let picked = scoped_layers(view, schema, scope);
        let command = build_clear_command(&open.project, &map_key, view, selection, scope);
        (command, selection, schema.clone(), picked)
    };
    let (command, selection, schema, picked) = data;
    let Some(command) = command else {
        crate::shell::status::set_message(ui, app.status, "Nothing to clear");
        return false;
    };
    if let Err(error) = app.execute_command(ui, doc_key, command, false) {
        crate::shell::status::set_message(ui, app.status, format!("Delete failed: {error}"));
        return false;
    }
    let count = picked.included.len();
    let included = layer_labels(&schema, &picked.included);
    let mut message = format!(
        "Cleared {}\u{00d7}{} tiles on {} layer{}",
        selection.width(),
        selection.height(),
        count,
        if count == 1 { "" } else { "s" }
    );
    if !included.is_empty() {
        message.push_str(": ");
        message.push_str(&included);
    }
    message.push_str(&scope_note(&schema, scope, &picked));
    crate::shell::status::set_message(ui, app.status, message);
    true
}

/// Starts a floating paste preview for the active map, following the pointer.
pub fn start_paste(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) -> bool {
    let Some(clipboard) = app.clipboard.clone() else {
        crate::shell::status::set_message(ui, app.status, "Clipboard is empty");
        return false;
    };
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let exact = app.paste_exact_replace;
    let Some(doc) = app.documents[index].map.as_mut() else {
        return false;
    };
    let tile = doc.hovered_tile().or(Some(doc.center));
    doc.edit.paste_preview = Some(PastePreview {
        width: clipboard.width,
        height: clipboard.height,
        tile,
    });
    doc.edit.paste_clipboard = Some(clipboard);
    doc.edit.paste_scope = app.clipboard_scope;
    doc.edit.paste_exact_replace = exact;
    crate::map_edit::refresh_overlay_at(app, ui, index);
    true
}

/// Clears only the floating paste preview (right-click cancels a paste).
pub fn cancel_paste_preview(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let had = if let Some(doc) = app.documents[index].map.as_mut() {
        let had = doc.edit.paste_preview.is_some();
        doc.edit.paste_preview = None;
        doc.edit.paste_clipboard = None;
        had
    } else {
        false
    };
    if had {
        crate::map_edit::refresh_overlay_at(app, ui, index);
    }
    had
}

/// Cancels the floating paste preview (and clears the selection) on Esc.
pub fn cancel_paste(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let had_state = {
        let Some(doc) = app.documents[index].map.as_mut() else {
            return false;
        };
        let had = doc.edit.paste_preview.is_some()
            || doc.edit.selection.is_some()
            || doc.edit.selection_drag.is_some();
        doc.edit.paste_preview = None;
        doc.edit.paste_clipboard = None;
        doc.edit.selection = None;
        doc.edit.selection_drag = None;
        had
    };
    if had_state {
        crate::map_edit::refresh_overlay_at(app, ui, index);
    }
    had_state
}

fn commit_paste(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    tile: (i32, i32),
    keep_active: bool,
) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let (clipboard, scope, exact) = {
        let Some(doc) = app.documents[index].map.as_mut() else {
            return false;
        };
        let scope = doc.edit.paste_scope;
        let exact = doc.edit.paste_exact_replace;
        let clipboard = doc.edit.paste_clipboard.take();
        if !keep_active {
            doc.edit.paste_preview = None;
        }
        (clipboard, scope, exact)
    };
    let Some(clipboard) = clipboard.or_else(|| app.clipboard.clone()) else {
        return false;
    };
    let DocKey::Map(map_key) = &app.documents[index].key else {
        return false;
    };
    let map_key = map_key.clone();
    let outcome = {
        let Some(open) = app.open.as_ref() else {
            return false;
        };
        let Some(schema) = open.project.map_schema() else {
            return false;
        };
        let Some(view) = app.documents[index].map.as_ref() else {
            return false;
        };
        let picked = scoped_clipboard_layers(view, schema, &clipboard, scope);
        if picked.included.is_empty() {
            let message = if picked.skipped.is_empty() {
                "No layers to paste".to_owned()
            } else {
                format!(
                    "No layers to paste (skipped: {})",
                    layer_labels(schema, &picked.skipped)
                )
            };
            crate::shell::status::set_message(ui, app.status, message);
            crate::map_edit::refresh_overlay_at(app, ui, index);
            return false;
        }
        let included: std::collections::HashSet<LayerId> =
            picked.included.iter().cloned().collect();
        let mut scoped = clipboard.clone();
        scoped
            .layers
            .retain(|layer| included.contains(&layer.layer_id()));
        let outcome = build_paste_command_exact(&open.project, &map_key, &scoped, tile, exact);
        let (width, height) = (
            open.project
                .map_documents
                .get(&map_key)
                .map(|map| map_width(map, schema))
                .unwrap_or(0),
            open.project
                .map_documents
                .get(&map_key)
                .map(|map| map_height(map, schema))
                .unwrap_or(0),
        );
        (
            outcome,
            schema.clone(),
            picked,
            scoped.width,
            scoped.height,
            width,
            height,
        )
    };
    let (outcome, schema, picked, width, height, map_width, map_height) = outcome;
    if let Some(command) = outcome.command
        && let Err(error) = app.execute_command(ui, doc_key, command, false)
    {
        crate::shell::status::set_message(ui, app.status, format!("Paste failed: {error}"));
        crate::map_edit::refresh_overlay_at(app, ui, index);
        return false;
    }
    // The pasted area is selected afterwards (and the paste preview keeps its
    // clipboard for Shift+click repeated placement).
    let pasted = Selection {
        x0: tile.0,
        y0: tile.1,
        x1: tile.0 + width - 1,
        y1: tile.1 + height - 1,
    }
    .clamp_to(map_width, map_height);
    if let Some(doc) = app.documents[index].map.as_mut() {
        doc.edit.selection = pasted;
        if keep_active {
            doc.edit.paste_preview = Some(PastePreview {
                width,
                height,
                tile: Some(tile),
            });
            doc.edit.paste_clipboard = Some(clipboard.clone());
        } else {
            doc.edit.paste_preview = None;
            doc.edit.paste_clipboard = None;
        }
    }
    let count = picked.included.len();
    let included = layer_labels(&schema, &picked.included);
    let mut message = format!(
        "Pasted {width}\u{00d7}{height} tiles on {} layer{}",
        count,
        if count == 1 { "" } else { "s" }
    );
    if !included.is_empty() {
        message.push_str(": ");
        message.push_str(&included);
    }
    if outcome.clipped > 0 {
        message.push_str(&format!(
            " ({} cells clipped at map bounds)",
            outcome.clipped
        ));
    }
    if !exact {
        message.push_str(" · skipped empty cells");
    }
    message.push_str(&scope_note(&schema, scope, &picked));
    crate::shell::status::set_message(ui, app.status, message);
    crate::map_edit::refresh_overlay_at(app, ui, index);
    true
}

/// Moves (or Ctrl+drag copies) the selected contents to `destination` as one
/// undo step, selecting the destination rectangle afterwards.
pub fn move_selection_contents(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    from: Selection,
    destination: (i32, i32),
    copy: bool,
) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let DocKey::Map(map_key) = &app.documents[index].key else {
        return false;
    };
    let map_key = map_key.clone();
    let scope = app.clipboard_scope;
    let prepared = {
        let Some(open) = app.open.as_ref() else {
            return false;
        };
        let Some(schema) = open.project.map_schema() else {
            return false;
        };
        let Some(map) = open.project.map_documents.get(&map_key) else {
            return false;
        };
        let Some(view) = app.documents[index].map.as_ref() else {
            return false;
        };
        let Some((clipboard, picked)) = extract_clipboard_scoped(view, schema, map, from, scope)
        else {
            return false;
        };
        let width = clipboard.width;
        let height = clipboard.height;
        let map_w = map_width(map, schema);
        let map_h = map_height(map, schema);
        let target = Selection {
            x0: destination.0,
            y0: destination.1,
            x1: destination.0 + width - 1,
            y1: destination.1 + height - 1,
        };
        let Some(target_selection) = target.clamp_to(map_w, map_h) else {
            return false;
        };
        let paste =
            build_paste_command_exact(&open.project, &map_key, &clipboard, destination, true);
        let clear = if copy {
            None
        } else {
            build_clear_command(&open.project, &map_key, view, from, scope)
        };
        let mut commands = Vec::new();
        if let Some(clear) = clear {
            commands.push(clear);
        }
        if let Some(paste) = paste.command {
            commands.push(paste);
        }
        let command = match commands.len() {
            0 => None,
            1 => commands.pop(),
            _ => Some(Command::Composite(commands)),
        };
        (
            command,
            schema.clone(),
            picked,
            width,
            height,
            target_selection,
        )
    };
    let (command, schema, picked, width, height, target_selection) = prepared;
    let Some(command) = command else {
        return false;
    };
    if let Err(error) = app.execute_command(ui, doc_key, command, false) {
        crate::shell::status::set_message(ui, app.status, format!("Edit failed: {error}"));
        return false;
    }
    if let Some(doc) = app.documents[index].map.as_mut() {
        doc.edit.selection = Some(target_selection);
    }
    crate::map_edit::refresh_overlay_at(app, ui, index);
    let count = picked.included.len();
    let mut message = format!(
        "{} {width}\u{00d7}{height} tiles on {} layer{}",
        if copy { "Copied" } else { "Moved" },
        count,
        if count == 1 { "" } else { "s" }
    );
    let included = layer_labels(&schema, &picked.included);
    if !included.is_empty() {
        message.push_str(": ");
        message.push_str(&included);
    }
    crate::shell::status::set_message(ui, app.status, message);
    true
}

/// Mirrors the active floating paste preview (and the clipboard it came from)
/// left-right or top-bottom.
pub fn mirror_paste_preview(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    left_right: bool,
) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.map_schema())
        .cloned()
    else {
        return false;
    };
    let Some(doc) = app.documents[index].map.as_mut() else {
        return false;
    };
    let Some(preview) = doc.edit.paste_preview.as_mut() else {
        return false;
    };
    let Some(clipboard) = doc.edit.paste_clipboard.take() else {
        return false;
    };
    let mirrored = crate::map_edit::mirror::mirror_clipboard(&schema, &clipboard, left_right);
    preview.width = mirrored.width;
    preview.height = mirrored.height;
    doc.edit.paste_clipboard = Some(mirrored.clone());
    app.clipboard = Some(mirrored);
    crate::map_edit::refresh_overlay_at(app, ui, index);
    true
}

/// Handles mouse events while a floating paste preview is active. Returns
/// whether the event was consumed by the paste.
pub fn handle_mouse(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, event: MouseEvent) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let Some(doc) = app.documents[index].map.as_ref() else {
        return false;
    };
    let Some(mut preview) = doc.edit.paste_preview else {
        return false;
    };
    let tile = doc.tile_at_point((event.position.x, event.position.y));
    match event.kind {
        MouseKind::Move | MouseKind::Enter => {
            if preview.tile != Some(tile) {
                preview.tile = Some(tile);
                if let Some(doc) = app.documents[index].map.as_mut() {
                    doc.edit.paste_preview = Some(preview);
                }
                crate::map_edit::refresh_overlay_at(app, ui, index);
            }
            false
        }
        MouseKind::Down(MouseButton::Left) => {
            commit_paste(app, ui, doc_key, tile, event.modifiers.shift)
        }
        MouseKind::Down(MouseButton::Right) => {
            // Right-click cancels a floating paste without opening the tile menu.
            app.suppress_context_menu = true;
            cancel_paste_preview(app, ui, doc_key);
            true
        }
        _ => false,
    }
}

/// Handles map editor clipboard/navigation keys. Returns whether the key was
/// consumed.
pub fn handle_key(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    event: &bevel::KeyEvent,
) -> bool {
    if !event.pressed {
        return false;
    }
    let modifiers = event.modifiers;
    if modifiers.alt && !modifiers.ctrl && !modifiers.logo {
        match event.key {
            BevelKey::Left => {
                crate::map_edit::history::navigate_back(app, ui);
                return true;
            }
            BevelKey::Right => {
                crate::map_edit::history::navigate_forward(app, ui);
                return true;
            }
            _ => return false,
        }
    }
    let ctrl_only = modifiers.ctrl && !modifiers.alt && !modifiers.logo;
    if ctrl_only {
        match event.key {
            BevelKey::Char('c' | 'C') => {
                copy_or_cut_selection(app, ui, doc_key, false);
                return true;
            }
            BevelKey::Char('x' | 'X') => {
                copy_or_cut_selection(app, ui, doc_key, true);
                return true;
            }
            BevelKey::Char('v' | 'V') => {
                start_paste(app, ui, doc_key);
                return true;
            }
            _ => return false,
        }
    }
    let plain = !modifiers.ctrl && !modifiers.alt && !modifiers.logo;
    if !plain {
        return false;
    }
    match event.key {
        BevelKey::Escape => {
            cancel_paste(app, ui, doc_key);
            true
        }
        BevelKey::Delete => {
            delete_selection(app, ui, doc_key);
            true
        }
        _ => false,
    }
}

/// Builds the translucent paste preview: every copied layer's cells placed at
/// `destination`, using the same preview structures and renderer as the brush
/// cursor preview (graphics, specs and entity stacks/markers).
#[allow(clippy::too_many_arguments)]
pub fn build_paste_preview(
    project: &Project,
    map: &CoreMapDocument,
    schema: &Schema,
    view: &ViewDocument,
    clipboard: &MapClipboard,
    destination: (i32, i32),
    scope: ClipboardScope,
) -> Option<MapPreview> {
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let w = clipboard.width.max(0);
    let h = clipboard.height.max(0);
    let mut preview = MapPreview {
        alpha: PREVIEW_ALPHA,
        ..MapPreview::default()
    };
    let in_bounds = |x: i32, y: i32| x >= 0 && y >= 0 && x <= width && y <= height;
    for layer in &clipboard.layers {
        let id = layer.layer_id();
        let visible = layers::is_visible(view, &id);
        let include = match scope {
            ClipboardScope::VisibleLayers => visible,
            ClipboardScope::AllLayers => true,
            ClipboardScope::ActiveLayer => view.edit.active_layer == id,
        };
        if !include {
            continue;
        }
        match layer {
            ClipboardLayer::Graphic { key, cells } => {
                let Some(map_schema) = schema.map.as_ref() else {
                    continue;
                };
                let Some(index) = map_schema
                    .graphic_layers
                    .iter()
                    .position(|def| &def.key == key)
                else {
                    continue;
                };
                for sy in 0..h {
                    for sx in 0..w {
                        let tile = (destination.0 + sx, destination.1 + sy);
                        if !in_bounds(tile.0, tile.1) {
                            continue;
                        }
                        let Some(graphic) = cells.get((sy * w + sx) as usize).copied().flatten()
                        else {
                            continue;
                        };
                        if graphic < 1
                            && !(graphic == 0
                                && map_schema.graphic_layers[index].fill_field.is_some())
                        {
                            continue;
                        }
                        preview.graphics.push(PreviewGraphic {
                            layer: index,
                            tile,
                            graphic,
                        });
                    }
                }
            }
            ClipboardLayer::Grid { key, cells } => {
                let Some(def) = schema.grid_layer(key) else {
                    continue;
                };
                for sy in 0..h {
                    for sx in 0..w {
                        let tile = (destination.0 + sx, destination.1 + sy);
                        if !in_bounds(tile.0, tile.1) {
                            continue;
                        }
                        let Some(value) = cells.get((sy * w + sx) as usize).cloned().flatten()
                        else {
                            continue;
                        };
                        let number = enum_value_i32(schema, &def.enum_name, &value);
                        preview.grid.push(PreviewGrid {
                            tile,
                            value: number,
                        });
                    }
                }
            }
            ClipboardLayer::Entity { key, cells } => {
                let Some(def) = schema.entity_layer(key) else {
                    continue;
                };
                let role = def.role.as_deref();
                let (other_layer, other_show) = match role {
                    Some("npc_spawn") => (Some("item_spawn"), view.show_items),
                    Some("item_spawn") => (Some("npc_spawn"), view.show_npcs),
                    _ => (None, false),
                };
                let pasted_other = other_layer
                    .and_then(|role| visible_clipboard_entity(clipboard, schema, view, role));
                for sy in 0..h {
                    for sx in 0..w {
                        let tile = (destination.0 + sx, destination.1 + sy);
                        if !in_bounds(tile.0, tile.1) {
                            continue;
                        }
                        let idx = (sy * w + sx) as usize;
                        let records: &[Record] = cells.get(idx).map(Vec::as_slice).unwrap_or(&[]);
                        let other = if let Some(other) = pasted_other {
                            clipboard_cell_count(other, w, h, sx, sy)
                        } else if other_show {
                            other_layer
                                .map(|role| map_role_count(map, schema, role, tile))
                                .unwrap_or(0)
                        } else {
                            0
                        };
                        crate::map_edit::preview::append_entity_records(
                            project,
                            def,
                            records,
                            tile,
                            other,
                            PREVIEW_ALPHA,
                            &mut preview,
                        );
                    }
                }
            }
        }
    }
    let empty = preview.graphics.is_empty()
        && preview.grid.is_empty()
        && preview.markers.is_empty()
        && preview.entities.is_empty()
        && preview.cursors.is_empty();
    (!empty).then_some(preview)
}

fn visible_clipboard_entity<'a>(
    clipboard: &'a MapClipboard,
    schema: &Schema,
    view: &ViewDocument,
    role: &str,
) -> Option<&'a [Vec<Record>]> {
    clipboard.layers.iter().find_map(|layer| {
        let ClipboardLayer::Entity { key, cells } = layer else {
            return None;
        };
        let def = schema.entity_layer(key)?;
        if def.role.as_deref() != Some(role) {
            return None;
        }
        layers::is_visible(view, &LayerId::Entity(key.clone())).then_some(cells.as_slice())
    })
}

fn clipboard_cell_count(cells: &[Vec<Record>], width: i32, height: i32, sx: i32, sy: i32) -> usize {
    if sx < 0 || sy < 0 || sx >= width || sy >= height {
        return 0;
    }
    cells
        .get((sy * width + sx) as usize)
        .map(Vec::len)
        .unwrap_or(0)
}

fn map_role_count(map: &CoreMapDocument, schema: &Schema, role: &str, tile: (i32, i32)) -> usize {
    let Some(layer) = entity_layer_by_role(schema, role) else {
        return 0;
    };
    map.entity_layers
        .get(&layer.key)
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter(|record| entity_coord(&layer.fields, record) == Some(tile))
        .count()
}

/// Appends the floating paste preview parallelogram to `scene`.
pub fn append_paste_preview(
    scene: &mut Scene,
    preview: PastePreview,
    camera: (f64, f64),
    viewport_size: (i32, i32),
    zoom: u16,
) {
    let Some(tile) = preview.tile else {
        return;
    };
    append_iso_rect_overlay(
        scene,
        tile.0,
        tile.1,
        preview.width,
        preview.height,
        camera,
        viewport_size,
        zoom,
        [255, 176, 32],
        235,
        [255, 152, 0],
        72,
    );
}
