//! In-place entity editing: clicking an entity with Select or an Entity List
//! row loads the existing entity into the shared stamp form and writes each
//! form change back to the map as its own undo command. Without an editing
//! target the same form is the Brush stamp ("Brush: new sign").

use bevel::{PickRow, Ui};

use eostudio_core::edit::Command;
use eostudio_core::map_model::{
    MapDocument as CoreMapDocument, entity_cell_records, entity_coord, entity_layer_records,
    set_entity_coord,
};
use eostudio_core::record::Record;
use eostudio_core::schema::{EntityLayerDef, Schema};

use crate::app::App;
use crate::documents::DocKey;
use crate::map_edit::layers::LayerId;
use crate::map_edit::{EditState, StampState};
use crate::msg::Msg;

/// An entity currently being edited in place on the map.
#[derive(Debug, Clone)]
pub struct EditingEntity {
    pub layer: String,
    pub tile: (i32, i32),
    /// The active form records for this entity (one, or a stack's records).
    pub stamp: StampState,
    /// Field tag of the last form edit, used to merge a typing burst into one
    /// undo step; focus changes and field/entity changes end the burst.
    pub last_edit_field: Option<String>,
}

/// One choice in the chooser when several entities share a tile.
#[derive(Debug, Clone)]
pub struct EditChoice {
    pub doc: DocKey,
    pub tile: (i32, i32),
    pub layer: String,
    pub index: usize,
}

/// Lower-case singular entity name for mode labels ("Signs" -> "sign").
pub fn singular_layer_name(def: &EntityLayerDef) -> String {
    let label = eostudio_core::link::sentence_case_label(def.label.trim());
    if let Some(stripped) = label.strip_suffix('s') {
        stripped.to_owned()
    } else {
        label
    }
}

/// The Palette / Properties title for an entity layer: "Editing sign at 12, 8"
/// while editing an existing entity, otherwise "Brush: new sign".
pub fn mode_title(edit: &EditState, schema: &Schema) -> Option<String> {
    let LayerId::Entity(key) = &edit.active_layer else {
        return None;
    };
    let def = schema.entity_layer(key)?;
    let name = singular_layer_name(def);
    if let Some(editing) = edit.editing.as_ref()
        && editing.layer == *key
    {
        Some(format!(
            "Editing {name} at {}, {}",
            editing.tile.0, editing.tile.1
        ))
    } else {
        Some(format!("Brush: new {name}"))
    }
}

/// Loads one map entity into `edit.editing` and makes its layer active.
/// The Brush stamp in `edit.stamps` stays untouched.
pub fn begin_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    tile: (i32, i32),
    layer_key: &str,
    global_index: Option<usize>,
) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let DocKey::Map(map_key) = doc_key.clone() else {
        return false;
    };
    let Some((layer_label_name, records, selected)) = (|| {
        let open = app.open.as_ref()?;
        let schema = open.project.map_schema()?;
        let def = schema.entity_layer(layer_key)?;
        let map = open.project.map_documents.get(&map_key)?;
        let all = entity_layer_records(map, layer_key);
        let mut local = Vec::new();
        let mut selected = 0usize;
        for (dummy, record) in all.iter().enumerate() {
            if entity_coord(&def.fields, record) != Some(tile) {
                continue;
            }
            if global_index == Some(dummy) {
                selected = local.len();
            }
            local.push(record.clone());
        }
        if local.is_empty() {
            return None;
        }
        Some((def.key.clone(), local, selected))
    })() else {
        return false;
    };
    app.documents[index].undo.seal();
    if let Some(doc) = app.documents[index].map.as_mut() {
        doc.edit.editing = Some(EditingEntity {
            layer: layer_label_name.clone(),
            tile,
            stamp: StampState { records, selected },
            last_edit_field: None,
        });
        doc.edit.active_layer = LayerId::Entity(layer_label_name);
        doc.edit.tool = crate::map_edit::tools::Tool::Select;
        doc.edit.paste_preview = None;
        doc.edit.paste_clipboard = None;
    }
    app.request_palette_tab();
    crate::map_edit::refresh_document_editor(app, ui, index, true);
    true
}

/// Every entity record on `tile` across all schema entity layers, in layer and
/// record order.
pub fn entities_at_tile(
    schema: &Schema,
    map: &CoreMapDocument,
    tile: (i32, i32),
) -> Vec<(String, usize)> {
    let Some(map_schema) = schema.map.as_ref() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for layer in &map_schema.entity_layers {
        for (index, record) in entity_layer_records(map, &layer.key).iter().enumerate() {
            if entity_coord(&layer.fields, record) == Some(tile) {
                out.push((layer.key.clone(), index));
            }
        }
    }
    out
}

/// Clicking a tile with Select: edit the single entity there, offer the shared
/// chooser when several entities share the tile, or leave editing mode on an
/// empty tile.
pub fn begin_edit_at_tile(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    tile: (i32, i32),
) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let DocKey::Map(map_key) = doc_key.clone() else {
        return false;
    };
    let Some((targets, rows)) = (|| {
        let open = app.open.as_ref()?;
        let schema = open.project.map_schema()?;
        let map = open.project.map_documents.get(&map_key)?;
        let targets = entities_at_tile(schema, map, tile);
        if targets.is_empty() {
            return Some((targets, Vec::new()));
        }
        let rows = targets
            .iter()
            .map(|(layer_key, record_index)| {
                let def = schema.entity_layer(layer_key)?;
                let record = entity_layer_records(map, layer_key).get(*record_index)?;
                let description = crate::map_edit::entity_list::describe_entity(
                    &open.project,
                    schema,
                    def,
                    record,
                );
                Some(PickRow::new(description).detail(crate::display::entity_layer_label(def)))
            })
            .collect::<Option<Vec<_>>>()?;
        Some((targets, rows))
    })() else {
        return false;
    };
    match targets.as_slice() {
        [] => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.editing = None;
            }
            crate::map_edit::refresh_document_editor(app, ui, index, true);
            false
        }
        [(layer, entity_index)] => begin_edit(app, ui, doc_key, tile, layer, Some(*entity_index)),
        _ => {
            let viewport = app.documents[index].map.as_ref().map(|doc| doc.viewport);
            let Some(viewport) = viewport else {
                return false;
            };
            app.map_edit_choices = targets
                .iter()
                .map(|(layer, entity_index)| EditChoice {
                    doc: doc_key.clone(),
                    tile,
                    layer: layer.clone(),
                    index: *entity_index,
                })
                .collect();
            app.map_pick_targets.clear();
            app.map_pick_from = None;
            let pick = app.map_pick;
            ui[pick].set_rows(rows);
            ui.open_pick_list_below(pick, viewport);
            true
        }
    }
}

/// Applies the chosen entity from the shared chooser.
pub fn apply_choice(app: &mut App, ui: &mut Ui<Msg>, choice: EditChoice) {
    begin_edit(
        app,
        ui,
        &choice.doc,
        choice.tile,
        &choice.layer,
        Some(choice.index),
    );
}

/// Re-reads the map entity under edit after an undo/redo or external change.
/// Returns true when the form records changed (or editing ended because the
/// entity is gone).
pub fn sync_from_map(app: &mut App, index: usize) -> bool {
    let Some(doc) = app.documents.get(index).and_then(|doc| doc.map.as_ref()) else {
        return false;
    };
    let Some(editing) = doc.edit.editing.as_ref().cloned() else {
        return false;
    };
    let DocKey::Map(map_key) = &app.documents[index].key else {
        return false;
    };
    let Some((records, cleared)) = (|| {
        let open = app.open.as_ref()?;
        let schema = open.project.map_schema()?;
        let def = schema.entity_layer(&editing.layer)?;
        let map = open.project.map_documents.get(map_key)?;
        let records = entity_cell_records(map, def, editing.tile.0, editing.tile.1);
        let cleared = records.is_empty();
        Some((records, cleared))
    })() else {
        return false;
    };
    if cleared {
        if let Some(doc) = app.documents[index].map.as_mut() {
            doc.edit.editing = None;
        }
        return true;
    }
    let Some(doc) = app.documents[index].map.as_mut() else {
        return false;
    };
    let Some(editing) = doc.edit.editing.as_mut() else {
        return false;
    };
    if editing.stamp.records != records {
        editing.stamp.records = records;
        if editing.stamp.selected >= editing.stamp.records.len() {
            editing.stamp.selected = editing.stamp.records.len().saturating_sub(1);
        }
        true
    } else {
        false
    }
}

/// Writes the active editing stamp back to the map entity at its tile as one
/// undo command. Returns whether a command was applied.
pub fn commit_stamp_to_map(
    app: &mut App,
    ui: &mut Ui<Msg>,
    index: usize,
    layer_key: &str,
    coalesce: bool,
) -> bool {
    let Some(doc_key) = app.documents.get(index).map(|doc| doc.key.clone()) else {
        return false;
    };
    let Some((tile, records)) = app.documents[index]
        .map
        .as_ref()
        .and_then(|doc| doc.edit.editing.as_ref())
        .filter(|editing| editing.layer == layer_key)
        .map(|editing| (editing.tile, editing.stamp.records.clone()))
    else {
        return false;
    };
    let DocKey::Map(map_key) = doc_key.clone() else {
        return false;
    };
    let Some((command, label)) = (|| {
        let open = app.open.as_ref()?;
        let schema = open.project.map_schema()?;
        let def = schema.entity_layer(layer_key)?;
        let map = open.project.map_documents.get(&map_key)?;
        let list = map
            .entity_layers
            .get(layer_key)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let old: Vec<(usize, Record)> = list
            .iter()
            .enumerate()
            .filter(|(_, record)| entity_coord(&def.fields, record) == Some(tile))
            .map(|(index, record)| (index, record.clone()))
            .collect();
        let new_records: Vec<Record> = records
            .into_iter()
            .map(|mut record| {
                set_entity_coord(def, &mut record, tile.0, tile.1);
                record
            })
            .collect();
        if old.len() == new_records.len()
            && old
                .iter()
                .zip(new_records.iter())
                .all(|((_, left), right)| left == right)
        {
            return None;
        }
        let start = old.first().map(|(index, _)| *index).unwrap_or(list.len());
        let new: Vec<(usize, Record)> = new_records
            .into_iter()
            .enumerate()
            .map(|(offset, record)| (start + offset, record))
            .collect();
        Some((
            Command::SetMapEntities {
                key: map_key.clone(),
                layer: layer_key.to_owned(),
                x: tile.0,
                y: tile.1,
                old,
                new,
            },
            format!("Edit {}", singular_layer_name(def)),
        ))
    })() else {
        return false;
    };
    let command = Command::WithLabel {
        label,
        command: Box::new(command),
    };
    if let Err(error) = app.execute_command(ui, &doc_key, command, coalesce) {
        crate::shell::status::set_message(ui, app.status, format!("Edit failed: {error}"));
        sync_from_map(app, index);
        return false;
    }
    true
}

/// Field identity of a stamp form edit for undo coalescing. `None` means an
/// action that should always stand alone (add/remove stack entries).
pub fn stamp_edit_field(msg: &crate::map_edit::MapEditMsg, layer: &str) -> Option<String> {
    use crate::map_edit::MapEditMsg;
    match msg {
        MapEditMsg::StampInt { layer: l, path, .. }
        | MapEditMsg::StampText { layer: l, path, .. }
        | MapEditMsg::StampBool { layer: l, path, .. }
        | MapEditMsg::StampEnum { layer: l, path, .. }
        | MapEditMsg::StampRefSet { layer: l, path, .. }
        | MapEditMsg::StampLookup { layer: l, path, .. }
        | MapEditMsg::StampLookupAll { layer: l, path, .. }
        | MapEditMsg::StampDoorState { layer: l, path, .. }
        | MapEditMsg::StampDoorKey { layer: l, path, .. }
            if l == layer =>
        {
            Some(path.clone())
        }
        MapEditMsg::StampIntAt {
            layer: l,
            path,
            index,
            ..
        } if l == layer => Some(format!("{path}[{index}]")),
        MapEditMsg::StampCoordSet {
            layer: l,
            map_path,
            x_path,
            y_path,
            ..
        } if l == layer => Some(format!("{map_path}|{x_path}|{y_path}")),
        MapEditMsg::StampSignTitle { layer: l, .. } if l == layer => Some("sign_title".to_owned()),
        MapEditMsg::StampSignMessage { layer: l, .. } if l == layer => {
            Some("sign_message".to_owned())
        }
        _ => None,
    }
}

/// Marks the current form edit field and returns whether the undo stack may
/// coalesce this edit with the preceding one. Changing field or entity seals
/// the previous undo step.
pub fn prepare_stamp_step(app: &mut App, index: usize, field: Option<String>) -> bool {
    let Some(doc) = app.documents.get_mut(index) else {
        return false;
    };
    let Some(editing) = doc.map.as_mut().and_then(|map| map.edit.editing.as_mut()) else {
        return false;
    };
    let Some(field) = field else {
        doc.undo.seal();
        editing.last_edit_field = None;
        return false;
    };
    if editing.last_edit_field.as_deref() != Some(field.as_str()) {
        doc.undo.seal();
        editing.last_edit_field = Some(field);
    }
    true
}

/// Whether `msg` is a stamp form edit for `layer` that should be written back
/// to the map while editing in place.
pub fn is_stamp_mutation(msg: &crate::map_edit::MapEditMsg, layer: &str) -> bool {
    use crate::map_edit::MapEditMsg;
    let matches_layer = |candidate: &String| candidate == layer;
    match msg {
        MapEditMsg::StampInt { layer, .. }
        | MapEditMsg::StampText { layer, .. }
        | MapEditMsg::StampBool { layer, .. }
        | MapEditMsg::StampEnum { layer, .. }
        | MapEditMsg::StampSignTitle { layer, .. }
        | MapEditMsg::StampSignMessage { layer, .. }
        | MapEditMsg::StampRefSet { layer, .. }
        | MapEditMsg::StampLookup { layer, .. }
        | MapEditMsg::StampLookupAll { layer, .. }
        | MapEditMsg::StampIntAt { layer, .. }
        | MapEditMsg::AddStampCandidate { layer, .. }
        | MapEditMsg::AddStampRecord { layer }
        | MapEditMsg::RemoveStampRecord { layer, .. }
        | MapEditMsg::StampDoorState { layer, .. }
        | MapEditMsg::StampDoorKey { layer, .. }
        | MapEditMsg::StampCoordSet { layer, .. } => matches_layer(layer),
        _ => false,
    }
}
