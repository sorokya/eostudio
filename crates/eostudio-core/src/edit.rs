//! Edit commands and the per-document undo stack (DESIGN.md §3.2, D18).
//!
//! Every user edit is a [`Command`] with a stable field path (for example
//! `drops[0].drops[2].item_id`). Applying or reverting a command mutates the
//! project in memory, keeps the [`RefIndex`] up to date incrementally and marks
//! the owning record dirty. New values are checked against the schema before
//! they are applied so the UI can refuse invalid input with a readable reason.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use eostudio_egf::bitmap::BitmapFormat;
use thiserror::Error;

use crate::client_tables::ClientTables;
use crate::formulas::FormulaField;
use crate::idlock::TableLock;
pub use crate::index::FieldPath;
use crate::index::{MapSite, RefIndex, RefSite, Source};
use crate::keys::{Key, KeyAllocator, KeyError, table_singular};
use crate::map_model::{
    MapDocument, entity_coord, map_height, map_name, map_width, set_entity_cell_records,
    set_entity_coord, set_graphic_cell, set_graphic_cells, set_grid_cell, set_grid_cells,
    set_map_name, set_map_size, value_i32,
};
use crate::project::{Project, QuestDialect, QuestMeta, QuestSource};
use crate::record::refs::target_table;
use crate::record::{Record, RefValue, Value, default_record, owner_field_name};
use crate::schema::{EO_CHAR_MAX, Field, FieldRef, FieldType, Role, Schema};
use crate::schema_edit::SchemaCommand;
use indexmap::IndexMap;

/// A record addressed by its table and stable key.
///
/// For an attached table edit (for example `drops` owned by an NPC) `table` and
/// `key` identify the owning normal record; the path starts with the attached
/// table name and record index, such as `drops[0].drops[2].item_id`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RecordRef {
    pub table: String,
    pub key: Key,
}

impl RecordRef {
    pub fn new(table: impl Into<String>, key: Key) -> Self {
        Self {
            table: table.into(),
            key,
        }
    }
}

impl fmt::Display for RecordRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.table, self.key)
    }
}

/// The exact stored state of one graphics bitmap in a project: its encoded PNG
/// bytes and DIB format. `None` in a [`Command::SetGfxBitmap`] means the bitmap
/// is absent (for add and remove).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxSnapshot {
    pub png: Vec<u8>,
    pub format: BitmapFormat,
}

/// One layer of a frame's saved layer stack in an undo snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxLayerSnapshot {
    pub name: String,
    pub visible: bool,
    pub png: Vec<u8>,
}

/// The complete layer stack of one frame in an undo snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxLayersSnapshot {
    pub rect: crate::gfx_sheet::SheetRect,
    pub layers: Vec<GfxLayerSnapshot>,
}

/// A fresh numeric id reserved for a record/map/quest in the same undo step
/// that creates it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReservedId {
    pub id: u32,
}

static NEXT_PROJECT_SNAPSHOT: AtomicU64 = AtomicU64::new(1);

/// A whole-project state captured before or after an import, for one undo
/// step. Equality uses the capture token so two snapshots of the same state
/// compare equal only when they are the same capture.
#[derive(Debug, Clone)]
pub struct ProjectSnapshot {
    project: Project,
    token: u64,
}

impl ProjectSnapshot {
    pub fn capture(project: &Project) -> Self {
        Self {
            project: project.clone(),
            token: NEXT_PROJECT_SNAPSHOT.fetch_add(1, Ordering::Relaxed),
        }
    }
}

impl PartialEq for ProjectSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.token == other.token
    }
}

/// Builds the one undoable command for importing into an open project.
pub fn import_project_command(before: &Project, after: &Project) -> Command {
    Command::ImportProject {
        before: ProjectSnapshot::capture(before),
        after: ProjectSnapshot::capture(after),
    }
}

/// One undoable edit.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum Command {
    /// Replace the value at `path`. `old` is stored for revert/coalescing.
    SetValue {
        target: RecordRef,
        path: FieldPath,
        old: Value,
        new: Value,
    },
    /// Insert `value` into the list at `path` at `index`.
    InsertListItem {
        target: RecordRef,
        path: FieldPath,
        index: usize,
        value: Value,
    },
    /// Remove the list element at `index`; `value` is kept for revert.
    RemoveListItem {
        target: RecordRef,
        path: FieldPath,
        index: usize,
        value: Value,
    },
    /// Move a list element from `from` to the final position `to`.
    MoveListItem {
        target: RecordRef,
        path: FieldPath,
        from: usize,
        to: usize,
    },
    /// Insert one record into an attached table, creating the owner's attached
    /// list if it was absent.
    InsertAttachedRecord {
        target: RecordRef,
        table: String,
        index: usize,
        record: Record,
    },
    /// Run `command` after creating the missing attached record at index 0, as
    /// one undo step (used for the first edit on an attached table).
    WithCreatedAttached {
        target: RecordRef,
        table: String,
        index: usize,
        record: Record,
        command: Box<Command>,
    },
    /// Replace one formula expression in `formulas.toml`.
    SetFormula {
        field: FormulaField,
        old: String,
        new: String,
    },
    /// Replace the project's client drawing tables (`gfx/client_tables.toml`).
    SetClientTables {
        before: ClientTables,
        after: ClientTables,
    },
    /// Rename a graphics library in the project manifest (`[gfx.names]`).
    SetGfxName {
        number: u32,
        old: Option<String>,
        new: Option<String>,
    },
    /// Add, replace or remove one bitmap in a graphics library. `before` and
    /// `after` hold the exact PNG bytes and DIB format; `None` means the bitmap
    /// is absent. Multi-bitmap entries use [`Command::Composite`].
    SetGfxBitmap {
        file: String,
        id: u32,
        before: Option<GfxSnapshot>,
        after: Option<GfxSnapshot>,
        /// Frame layer stacks that belonged to this bitmap before the edit, so
        /// undo can restore stacks that were dropped as stale and redo can drop
        /// them again. Filled by [`Command::capture_gfx_layers`] before apply.
        layers_before: Vec<(crate::gfx_layers::GfxLayerKey, GfxLayersSnapshot)>,
    },
    /// Paint one frame of a graphics entry: replace the containing resource
    /// bitmap (flattened picture) and the frame's layer stack in one step.
    /// `layers_before`/`layers_after` are `None` when the frame has a single
    /// plain layer and therefore no layer file.
    SetGfxFrame {
        file: String,
        entry_id: u32,
        resource: u32,
        slice: usize,
        bitmap_before: Option<GfxSnapshot>,
        bitmap_after: Option<GfxSnapshot>,
        layers_before: Option<GfxLayersSnapshot>,
        layers_after: Option<GfxLayersSnapshot>,
    },
    /// Create, edit or delete one client data file under `client/` (path
    /// relative to the project root; `None` = absent). Passthrough files are
    /// kept verbatim and are not edited in the studio.
    SetClientFile {
        path: String,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
    },
    /// Create a record with its schema defaults and any attached records.
    CreateRecord {
        table: String,
        key: Key,
        record: Record,
        attached: Vec<(String, Vec<Record>)>,
        reserved_id: Option<ReservedId>,
    },
    /// Delete a record, keeping the record, its attached tables, table position
    /// and locked id so undo restores it exactly.
    DeleteRecord {
        table: String,
        key: Key,
        record: Record,
        attached: Vec<(String, Vec<Record>)>,
        index: usize,
        lock_id: Option<u32>,
    },
    /// Rename a record key and rewrite every reference to it.
    RenameKey { table: String, old: Key, new: Key },
    /// Create a map with the given header and size.
    CreateMap {
        key: Key,
        map: MapDocument,
        reserved_id: Option<ReservedId>,
    },
    /// Duplicate a map under a new key.
    DuplicateMap { key: Key, map: MapDocument },
    /// Delete a map, keeping it for revert.
    DeleteMap {
        key: Key,
        map: MapDocument,
        index: usize,
        lock_id: Option<u32>,
    },
    /// Rename a map key and rewrite every reference to it.
    RenameMapKey { old: Key, new: Key },
    /// Replace or clear one graphic-layer tile cell.
    SetMapGraphicTile {
        key: Key,
        layer: String,
        x: i32,
        y: i32,
        old: Option<i32>,
        new: Option<i32>,
    },
    /// Replace or clear one grid-layer tile cell.
    SetMapGridTile {
        key: Key,
        layer: String,
        x: i32,
        y: i32,
        old: Option<Value>,
        new: Option<Value>,
    },
    /// Replace all entity records at one tile (an entity paint overwrites the
    /// tile's records; `old`/`new` keep the exact records and list positions
    /// for undo).
    SetMapEntities {
        key: Key,
        layer: String,
        x: i32,
        y: i32,
        old: Vec<(usize, Record)>,
        new: Vec<(usize, Record)>,
    },
    /// Replace or clear many graphic-layer cells in one undo step (bulk Fill
    /// Bucket). Each change is `(x, y, old, new)`.
    SetMapGraphicTiles {
        key: Key,
        layer: String,
        changes: Vec<(i32, i32, Option<i32>, Option<i32>)>,
    },
    /// Replace or clear many grid-layer cells in one undo step (bulk Fill
    /// Bucket). Each change is `(x, y, old, new)`.
    SetMapGridTiles {
        key: Key,
        layer: String,
        changes: Vec<(i32, i32, Option<Value>, Option<Value>)>,
    },
    /// Replace a whole entity layer in one undo step (bulk Fill Bucket over
    /// entity tiles); `old`/`new` are the complete layer record lists.
    SetMapEntityTiles {
        key: Key,
        layer: String,
        old: Vec<Record>,
        new: Vec<Record>,
    },
    /// Replace one header value of a map document (`path` is relative to the
    /// map header; nested struct fields use dotted paths such as `music.id`).
    SetMapHeader {
        map: Key,
        path: FieldPath,
        old: Value,
        new: Value,
    },
    /// Replace one field value on a map entity record.
    SetMapEntity {
        map: Key,
        layer: String,
        index: usize,
        path: FieldPath,
        old: Value,
        new: Value,
    },
    /// Insert an entity record into a map entity layer at `index`.
    InsertMapEntity {
        map: Key,
        layer: String,
        index: usize,
        value: Value,
    },
    /// Remove the entity record at `index` from a map entity layer.
    RemoveMapEntity {
        map: Key,
        layer: String,
        index: usize,
        value: Value,
    },
    /// Create a quest source with a minimal template.
    CreateQuest {
        key: Key,
        source: QuestSource,
        reserved_id: Option<ReservedId>,
    },
    /// Duplicate a quest source and its optional metadata under a new key.
    DuplicateQuest {
        key: Key,
        source: QuestSource,
        meta: Option<QuestMeta>,
    },
    /// Delete a quest source, its metadata and its locked id, keeping them for revert.
    DeleteQuest {
        key: Key,
        source: QuestSource,
        meta: Option<QuestMeta>,
        index: usize,
        lock_id: Option<u32>,
    },
    /// Rename a quest key and rewrite every reference to it.
    RenameQuestKey { old: Key, new: Key },
    /// Replace a quest source (used by dialect translation).
    SetQuestSource {
        key: Key,
        old: QuestSource,
        new: QuestSource,
    },
    /// Add, change or remove optional quest metadata.
    SetQuestMeta {
        key: Key,
        old: Option<QuestMeta>,
        new: Option<QuestMeta>,
    },
    /// A schema edit (M5 C1); applies/reverts through `SchemaCommand`.
    Schema(Box<SchemaCommand>),
    /// Create a new record type (schema and empty table), undoable.
    CreateSchema {
        table: String,
        schema: Schema,
        source: Vec<u8>,
    },
    /// Remove a record type, its schema, records and id locks, undoable.
    DeleteSchema {
        table: String,
        schema: Schema,
        source: Vec<u8>,
        records: Option<IndexMap<Key, Record>>,
        attached: Option<IndexMap<Key, Vec<Record>>>,
        lock: Option<TableLock>,
    },
    /// A group of commands applied in order and reverted in reverse.
    Composite(Vec<Command>),
    /// Wrap an edit with a user-facing undo label while keeping the inner
    /// command's apply, revert and validation behaviour.
    WithLabel {
        label: String,
        command: Box<Command>,
    },
    /// One project-wide linking pass that turns unresolved reference numbers
    /// into record keys, applied and reverted as one undo step.
    LinkNumbers { changes: Vec<Command> },
    /// Replace the whole project with the state after (redo) or before (undo)
    /// an import into the open project.
    ImportProject {
        before: ProjectSnapshot,
        after: ProjectSnapshot,
    },
}

impl Command {
    /// Captures the current frame layer stacks for every [`Command::SetGfxBitmap`]
    /// in this command (including inside a composite) before it is applied, so
    /// undo can restore layers that the bitmap edit drops as stale.
    pub fn capture_gfx_layers(&mut self, project: &Project) -> Result<(), EditError> {
        match self {
            Self::SetGfxBitmap {
                file,
                id,
                layers_before,
                ..
            } => {
                if layers_before.is_empty() {
                    *layers_before = capture_layers_for_resource(project, file, *id)?;
                }
            }
            Self::Composite(commands) => {
                for command in commands {
                    command.capture_gfx_layers(project)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The record this command primarily belongs to.
    pub fn target(&self) -> Option<&RecordRef> {
        match self {
            Self::SetValue { target, .. }
            | Self::InsertListItem { target, .. }
            | Self::RemoveListItem { target, .. }
            | Self::MoveListItem { target, .. }
            | Self::InsertAttachedRecord { target, .. }
            | Self::WithCreatedAttached { target, .. } => Some(target),
            Self::SetFormula { .. } => None,
            Self::SetClientTables { .. } => None,
            Self::SetGfxName { .. } => None,
            Self::SetGfxBitmap { .. } => None,
            Self::SetGfxFrame { .. } => None,
            Self::SetClientFile { .. } => None,
            Self::CreateRecord { .. }
            | Self::DeleteRecord { .. }
            | Self::RenameKey { .. }
            | Self::CreateMap { .. }
            | Self::DuplicateMap { .. }
            | Self::DeleteMap { .. }
            | Self::RenameMapKey { .. }
            | Self::SetMapGraphicTile { .. }
            | Self::SetMapGridTile { .. }
            | Self::SetMapEntities { .. }
            | Self::SetMapGraphicTiles { .. }
            | Self::SetMapGridTiles { .. }
            | Self::SetMapEntityTiles { .. }
            | Self::SetMapHeader { .. }
            | Self::SetMapEntity { .. }
            | Self::InsertMapEntity { .. }
            | Self::RemoveMapEntity { .. }
            | Self::CreateQuest { .. }
            | Self::DuplicateQuest { .. }
            | Self::DeleteQuest { .. }
            | Self::RenameQuestKey { .. }
            | Self::SetQuestSource { .. }
            | Self::SetQuestMeta { .. }
            | Self::Schema(_)
            | Self::CreateSchema { .. }
            | Self::DeleteSchema { .. }
            | Self::ImportProject { .. } => None,
            Self::WithLabel { command, .. } => command.target(),
            Self::Composite(commands) | Self::LinkNumbers { changes: commands } => {
                commands.iter().find_map(Self::target)
            }
        }
    }

    /// The map document key this command changes, if any. Used by the app to
    /// mark the `maps` target dirty for live validation.
    pub fn map_target(&self) -> Option<&Key> {
        match self {
            Self::SetMapHeader { map, .. }
            | Self::SetMapEntity { map, .. }
            | Self::InsertMapEntity { map, .. }
            | Self::RemoveMapEntity { map, .. } => Some(map),
            Self::WithLabel { command, .. } => command.map_target(),
            Self::Composite(commands) | Self::LinkNumbers { changes: commands } => {
                commands.iter().find_map(Self::map_target)
            }
            _ => None,
        }
    }

    /// A short human-readable name for the command, used by Edit > Undo/Redo
    /// menu captions.
    pub fn label(&self) -> String {
        match self {
            Self::SetValue { target, path, .. } => format!("Edit {target} {path}"),
            Self::InsertListItem { target, path, .. } => {
                format!("Insert row in {target} {path}")
            }
            Self::RemoveListItem { target, path, .. } => {
                format!("Remove row from {target} {path}")
            }
            Self::MoveListItem { target, path, .. } => {
                format!("Move row in {target} {path}")
            }
            Self::InsertAttachedRecord { target, table, .. } => {
                format!("Add {table} to {target}")
            }
            Self::WithCreatedAttached { command, .. } => command.label(),
            Self::SetFormula { field, .. } => format!("Edit formula {field}"),
            Self::SetClientTables { .. } => "Edit Client Drawing".to_owned(),
            Self::SetGfxName { number, .. } => format!("Rename gfx{number:03}"),
            Self::SetGfxBitmap {
                file,
                id,
                before,
                after,
                ..
            } => match (before, after) {
                (None, Some(_)) => format!("Add {file} bitmap {id}"),
                (Some(_), None) => format!("Remove {file} bitmap {id}"),
                _ => format!("Replace {file} bitmap {id}"),
            },
            Self::SetGfxFrame {
                file,
                resource,
                slice,
                ..
            } => format!("Paint {file} frame {resource}-{slice}"),
            Self::SetClientFile {
                path,
                before,
                after,
            } => match (before, after) {
                (None, Some(_)) => format!("Create {path}"),
                (Some(_), None) => format!("Delete {path}"),
                _ => format!("Edit {path}"),
            },
            Self::CreateRecord { table, key, .. } => format!("Create {table}/{key}"),
            Self::DeleteRecord { table, key, .. } => format!("Delete {table}/{key}"),
            Self::RenameKey { old, .. } => format!("Rename key {old}"),
            Self::CreateMap { key, .. } => format!("Create map {key}"),
            Self::DuplicateMap { key, .. } => format!("Duplicate map {key}"),
            Self::DeleteMap { key, .. } => format!("Delete map {key}"),
            Self::RenameMapKey { old, .. } => format!("Rename key {old}"),
            Self::SetMapGraphicTile { layer, x, y, .. } => {
                format!("Edit map {layer} ({x},{y})")
            }
            Self::SetMapGridTile { layer, x, y, .. } => {
                format!("Edit map {layer} ({x},{y})")
            }
            Self::SetMapEntities { layer, x, y, .. } => {
                format!("Edit map {layer} ({x},{y})")
            }
            Self::SetMapGraphicTiles { layer, changes, .. } => {
                format!("Fill map {layer} ({} cells)", changes.len())
            }
            Self::SetMapGridTiles { layer, changes, .. } => {
                format!("Fill map {layer} ({} cells)", changes.len())
            }
            Self::SetMapEntityTiles {
                layer, old, new, ..
            } => {
                format!("Fill map {layer} ({} to {} records)", old.len(), new.len())
            }
            Self::SetMapHeader { map, path, .. } => format!("Edit map {map} {path}"),
            Self::SetMapEntity {
                map,
                layer,
                index,
                path,
                ..
            } => format!("Edit map {map} {layer}[{index}] {path}"),
            Self::InsertMapEntity {
                map, layer, index, ..
            } => format!("Insert {layer}[{index}] in map {map}"),
            Self::RemoveMapEntity {
                map, layer, index, ..
            } => format!("Remove {layer}[{index}] from map {map}"),
            Self::CreateQuest { key, .. } => format!("Create quest {key}"),
            Self::DuplicateQuest { key, .. } => format!("Duplicate quest {key}"),
            Self::DeleteQuest { key, .. } => format!("Delete quest {key}"),
            Self::RenameQuestKey { old, .. } => format!("Rename quest key {old}"),
            Self::SetQuestSource { key, .. } => format!("Translate quest {key}"),
            Self::SetQuestMeta { key, .. } => format!("Edit quest metadata {key}"),
            Self::Schema(command) => command.label(),
            Self::CreateSchema { table, schema, .. } => format!(
                "New record type {}",
                schema
                    .label
                    .as_deref()
                    .or(schema.singular.as_deref())
                    .unwrap_or(table.as_str())
                    .replace('_', " ")
            ),
            Self::DeleteSchema { table, schema, .. } => format!(
                "Remove record type {}",
                schema
                    .label
                    .as_deref()
                    .or(schema.singular.as_deref())
                    .unwrap_or(table.as_str())
                    .replace('_', " ")
            ),
            Self::WithLabel { label, .. } => label.clone(),
            Self::LinkNumbers { .. } => "Link Records".to_owned(),
            Self::ImportProject { .. } => "Import".to_owned(),
            Self::Composite(commands) => commands
                .first()
                .map(Self::label)
                .unwrap_or_else(|| "Edit".to_owned()),
        }
    }

    /// Validates the command against the project's schema before applying.
    pub fn validate(&self, project: &Project) -> Result<(), EditError> {
        self.validate_with(project, None)
    }

    fn validate_with(
        &self,
        project: &Project,
        extra_attached: Option<(&str, &Record)>,
    ) -> Result<(), EditError> {
        match self {
            Self::SetValue {
                target, path, new, ..
            } => validate_value_with(project, target, path, new, extra_attached),
            Self::InsertAttachedRecord {
                target,
                table,
                index,
                record,
            } => validate_insert_attached_record(project, target, table, *index, record),
            Self::WithCreatedAttached {
                target,
                table,
                index,
                record,
                command,
            } => {
                validate_insert_attached_record(project, target, table, *index, record)?;
                command.validate_with(project, Some((table.as_str(), record)))
            }
            Self::InsertListItem {
                target,
                path,
                index,
                value,
            } => {
                let resolved = resolve_path_with(project, target, path, extra_attached)?;
                let FieldType::List {
                    item,
                    min_items: _,
                    max_items,
                } = resolved.ty
                else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                let Value::List(items) = resolved.value else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                if *index > items.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *index,
                        len: items.len(),
                    });
                }
                let new_len = items.len() + 1;
                if new_len > *max_items as usize {
                    return Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "list is full: {new_len} item(s) exceeds the maximum of {max_items}"
                        ),
                    });
                }
                let element_reference = resolved
                    .reference
                    .as_ref()
                    .and_then(|scope| scope.field.element_reference.as_ref());
                if element_reference.is_some() && matches!(item.as_ref(), FieldType::Int { .. }) {
                    validate_reference_value(
                        resolved.schema,
                        item,
                        value,
                        path.index(*index).as_str(),
                    )
                } else {
                    validate_type(resolved.schema, item, value, &path.index(*index))
                }
            }
            Self::RemoveListItem {
                target,
                path,
                index,
                ..
            } => {
                let resolved = resolve_path_with(project, target, path, extra_attached)?;
                let FieldType::List {
                    item: _,
                    min_items,
                    max_items: _,
                } = resolved.ty
                else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                let Value::List(items) = resolved.value else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                if *index >= items.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *index,
                        len: items.len(),
                    });
                }
                let new_len = items.len() - 1;
                if new_len < *min_items as usize {
                    return Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "list needs at least {min_items} item(s); removing one leaves {new_len}"
                        ),
                    });
                }
                Ok(())
            }
            Self::MoveListItem {
                target,
                path,
                from,
                to,
            } => {
                let resolved = resolve_path_with(project, target, path, extra_attached)?;
                if !matches!(resolved.ty, FieldType::List { .. }) {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                }
                let Value::List(items) = resolved.value else {
                    return Err(EditError::NotAList {
                        path: path.to_string(),
                    });
                };
                if *from >= items.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *from,
                        len: items.len(),
                    });
                }
                if *to >= items.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *to,
                        len: items.len(),
                    });
                }
                Ok(())
            }
            Self::SetFormula { field, .. } => {
                if project.formulas.get(field).is_some() {
                    Ok(())
                } else {
                    Err(EditError::InvalidValue {
                        path: field.to_string(),
                        reason: "unknown formula".to_owned(),
                    })
                }
            }
            Self::SetClientTables { .. } => Ok(()),
            Self::SetGfxName { .. } => Ok(()),
            Self::SetGfxBitmap { .. } => Ok(()),
            Self::SetGfxFrame { .. } => Ok(()),
            Self::SetClientFile { path, .. } => {
                if client_file_relative(path).is_some() {
                    Ok(())
                } else {
                    Err(EditError::InvalidValue {
                        path: path.clone(),
                        reason: "client file paths must be under `client/`".to_owned(),
                    })
                }
            }
            Self::CreateRecord {
                table,
                key,
                record,
                attached,
                reserved_id,
            } => {
                validate_create_record(project, table, key, record, attached)?;
                validate_reserved_id(project, table, key, reserved_id)
            }
            Self::DeleteRecord { table, key, .. } => {
                if project.schema(table).is_none() {
                    return Err(EditError::UnknownTable(table.clone()));
                }
                if !project
                    .tables
                    .get(table)
                    .is_some_and(|records| records.contains_key(key))
                {
                    return Err(EditError::MissingRecord {
                        table: table.clone(),
                        key: key.clone(),
                    });
                }
                Ok(())
            }
            Self::RenameKey { table, old, new } => validate_rename_record(project, table, old, new),
            Self::CreateMap {
                key,
                map,
                reserved_id,
            } => {
                validate_create_map(project, key, map)?;
                validate_reserved_id(project, "maps", key, reserved_id)
            }
            Self::DuplicateMap { key, map } => validate_create_map(project, key, map),
            Self::DeleteMap { key, .. } => {
                if project.map_documents.contains_key(key) {
                    Ok(())
                } else {
                    Err(EditError::MissingRecord {
                        table: "maps".to_owned(),
                        key: key.clone(),
                    })
                }
            }
            Self::RenameMapKey { old, new } => validate_rename_map(project, old, new),
            Self::SetMapGraphicTile { key, layer, .. } => {
                validate_map_layer(project, key, MapLayerKind::Graphic, layer)
            }
            Self::SetMapGridTile { key, layer, .. } => {
                validate_map_layer(project, key, MapLayerKind::Grid, layer)
            }
            Self::SetMapEntities { key, layer, .. }
            | Self::SetMapEntityTiles { key, layer, .. } => {
                validate_map_layer(project, key, MapLayerKind::Entity, layer)
            }
            Self::SetMapGraphicTiles { key, layer, .. } => {
                validate_map_layer(project, key, MapLayerKind::Graphic, layer)
            }
            Self::SetMapGridTiles { key, layer, .. } => {
                validate_map_layer(project, key, MapLayerKind::Grid, layer)
            }
            Self::SetMapHeader { map, path, new, .. } => {
                validate_map_header_value(project, map, path, new)
            }
            Self::SetMapEntity {
                map,
                layer,
                index,
                path,
                new,
                ..
            } => validate_map_entity_value(project, map, layer, *index, path, new),
            Self::InsertMapEntity {
                map,
                layer,
                index,
                value,
            } => validate_insert_map_entity(project, map, layer, *index, value),
            Self::RemoveMapEntity {
                map, layer, index, ..
            } => {
                let map_doc =
                    project
                        .map_documents
                        .get(map)
                        .ok_or_else(|| EditError::MissingRecord {
                            table: "maps".to_owned(),
                            key: map.clone(),
                        })?;
                let Some(layer_def) = project.map_schema().and_then(|s| s.entity_layer(layer))
                else {
                    return Err(EditError::InvalidValue {
                        path: format!("maps/{map}/{layer}"),
                        reason: "unknown map entity layer".to_owned(),
                    });
                };
                let _ = layer_def;
                let len = map_doc.entity_layers.get(layer).map_or(0, Vec::len);
                if *index >= len {
                    return Err(EditError::IndexOutOfRange { index: *index, len });
                }
                Ok(())
            }
            Self::CreateQuest {
                key, reserved_id, ..
            } => {
                validate_create_quest(project, key)?;
                validate_reserved_id(project, "quests", key, reserved_id)
            }
            Self::DuplicateQuest { key, .. } => validate_create_quest(project, key),
            Self::DeleteQuest { key, .. } => {
                if project.quests.contains_key(key) {
                    Ok(())
                } else {
                    Err(EditError::MissingRecord {
                        table: "quests".to_owned(),
                        key: key.clone(),
                    })
                }
            }
            Self::RenameQuestKey { old, new } => validate_rename_quest(project, old, new),
            Self::SetQuestSource { key, .. } => {
                if project.quests.contains_key(key) {
                    Ok(())
                } else {
                    Err(EditError::MissingRecord {
                        table: "quests".to_owned(),
                        key: key.clone(),
                    })
                }
            }
            Self::SetQuestMeta { key, .. } => {
                if project.quests.contains_key(key) {
                    Ok(())
                } else {
                    Err(EditError::MissingRecord {
                        table: "quests".to_owned(),
                        key: key.clone(),
                    })
                }
            }
            Self::Schema(_) | Self::ImportProject { .. } => Ok(()),
            Self::CreateSchema { table, .. } => {
                if project.schemas.contains_key(table) {
                    Err(EditError::Schema(format!(
                        "a schema named `{table}` already exists"
                    )))
                } else {
                    Ok(())
                }
            }
            Self::DeleteSchema { table, .. } => {
                if project.schemas.contains_key(table) {
                    Ok(())
                } else {
                    Err(EditError::Schema(format!(
                        "the schema `{table}` does not exist"
                    )))
                }
            }
            Self::WithLabel { command, .. } => command.validate_with(project, extra_attached),
            Self::Composite(commands) | Self::LinkNumbers { changes: commands } => {
                for command in commands {
                    command.validate_with(project, extra_attached)?;
                }
                Ok(())
            }
        }
    }

    /// Whether this command can change tile specs, warps, relog positions or
    /// the map list used by the walkability overlay.
    fn affects_walkability(&self) -> bool {
        match self {
            Self::CreateMap { .. }
            | Self::DuplicateMap { .. }
            | Self::DeleteMap { .. }
            | Self::RenameMapKey { .. }
            | Self::SetMapGridTile { .. }
            | Self::SetMapGridTiles { .. }
            | Self::SetMapEntity { .. }
            | Self::SetMapEntityTiles { .. }
            | Self::SetMapEntities { .. }
            | Self::SetMapHeader { .. }
            | Self::InsertMapEntity { .. }
            | Self::RemoveMapEntity { .. }
            | Self::Schema(_)
            | Self::ImportProject { .. } => true,
            Self::Composite(commands) => commands.iter().any(Self::affects_walkability),
            _ => false,
        }
    }

    /// Applies the command to `project`, updating `refs` incrementally.
    pub fn apply(&self, project: &mut Project, refs: &mut RefIndex) -> Result<(), EditError> {
        let walkability = self.affects_walkability();
        let result = self.apply_inner(project, refs);
        if result.is_ok() && walkability {
            project.touch_walkability();
        }
        result
    }

    fn apply_inner(&self, project: &mut Project, refs: &mut RefIndex) -> Result<(), EditError> {
        match self {
            Self::SetValue {
                target, path, new, ..
            } => mutate(project, refs, target, path, Mutation::Set(new)),
            Self::InsertListItem {
                target,
                path,
                index,
                value,
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Insert {
                    index: *index,
                    value,
                },
            ),
            Self::RemoveListItem {
                target,
                path,
                index,
                ..
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Remove { index: *index },
            ),
            Self::MoveListItem {
                target,
                path,
                from,
                to,
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Move {
                    from: *from,
                    to: *to,
                },
            ),
            Self::SetFormula { field, new, .. } => {
                if project.set_formula(field, new.clone()).is_some() {
                    Ok(())
                } else {
                    Err(EditError::InvalidValue {
                        path: field.to_string(),
                        reason: "unknown formula".to_owned(),
                    })
                }
            }
            Self::SetClientTables { after, .. } => {
                project.set_client_tables(after.clone());
                Ok(())
            }
            Self::SetGfxName { number, new, .. } => {
                project.set_gfx_name(*number, new.as_deref());
                Ok(())
            }
            Self::SetGfxBitmap {
                file,
                id,
                before,
                after,
                layers_before: _,
            } => {
                project.note_gfx_png_baseline(
                    file,
                    *id,
                    before.as_ref().map(|snapshot| snapshot.png.as_slice()),
                );
                set_gfx_snapshot(project, file, *id, after.as_ref());
                drop_stale_layers_after_bitmap(project, file, *id, after.as_ref());
                Ok(())
            }
            Self::SetGfxFrame {
                file,
                entry_id,
                resource,
                slice,
                bitmap_before,
                bitmap_after,
                layers_before: _,
                layers_after,
            } => {
                let layers = layers_after
                    .as_ref()
                    .map(|snapshot| layers_from_snapshot(*resource, *slice, snapshot))
                    .transpose()?;
                project.note_gfx_png_baseline(
                    file,
                    *resource,
                    bitmap_before
                        .as_ref()
                        .map(|snapshot| snapshot.png.as_slice()),
                );
                set_gfx_snapshot(project, file, *resource, bitmap_after.as_ref());
                project.set_gfx_frame_layers(
                    crate::gfx_layers::GfxLayerKey::new(file.clone(), *entry_id, *resource, *slice),
                    layers,
                );
                Ok(())
            }
            Self::SetClientFile { path, after, .. } => {
                set_client_file_bytes(project, path, after.as_deref())
            }
            Self::InsertAttachedRecord {
                target,
                table,
                index,
                record,
            } => apply_insert_attached(project, refs, target, table, *index, record),
            Self::WithCreatedAttached {
                target,
                table,
                index,
                record,
                command,
            } => {
                apply_insert_attached(project, refs, target, table, *index, record)?;
                if let Err(error) = command.apply(project, refs) {
                    let _ = remove_attached_record(project, refs, target, table, *index);
                    return Err(error);
                }
                Ok(())
            }
            Self::CreateRecord {
                table,
                key,
                record,
                attached,
                reserved_id,
            } => {
                apply_create_record(project, refs, table, key, record, attached)?;
                if let Err(error) = apply_reserved_id(project, table, key, reserved_id) {
                    let _ = revert_create_record(project, refs, table, key, record, attached);
                    return Err(error);
                }
                Ok(())
            }
            Self::DeleteRecord {
                table,
                key,
                lock_id,
                ..
            } => apply_delete_record(project, refs, table, key, *lock_id),
            Self::RenameKey { table, old, new } => apply_rename_key(project, refs, table, old, new),
            Self::CreateMap {
                key,
                map,
                reserved_id,
            } => {
                apply_create_map(project, refs, key, map)?;
                if let Err(error) = apply_reserved_id(project, "maps", key, reserved_id) {
                    let _ = revert_create_map(project, refs, key, map);
                    return Err(error);
                }
                Ok(())
            }
            Self::DuplicateMap { key, map } => apply_create_map(project, refs, key, map),
            Self::DeleteMap { key, lock_id, .. } => apply_delete_map(project, refs, key, *lock_id),
            Self::RenameMapKey { old, new } => apply_rename_map_key(project, refs, old, new),
            Self::SetMapGraphicTile {
                key,
                layer,
                x,
                y,
                new,
                ..
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    set_graphic_cell(map, layer, *x, *y, *new);
                }
                Ok(())
            }
            Self::SetMapGridTile {
                key,
                layer,
                x,
                y,
                new,
                ..
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    set_grid_cell(map, layer, *x, *y, new.clone());
                }
                Ok(())
            }
            Self::SetMapEntities {
                key,
                layer,
                x,
                y,
                new,
                ..
            } => apply_map_entities(project, refs, key, layer, *x, *y, new.clone()),
            Self::SetMapGraphicTiles {
                key,
                layer,
                changes,
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    let cells: Vec<(i32, i32, Option<i32>)> = changes
                        .iter()
                        .map(|(x, y, _, new)| (*x, *y, *new))
                        .collect();
                    set_graphic_cells(map, layer, &cells);
                }
                Ok(())
            }
            Self::SetMapGridTiles {
                key,
                layer,
                changes,
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    let cells: Vec<(i32, i32, Option<Value>)> = changes
                        .iter()
                        .map(|(x, y, _, new)| (*x, *y, new.clone()))
                        .collect();
                    set_grid_cells(map, layer, &cells);
                }
                Ok(())
            }
            Self::SetMapEntityTiles {
                key, layer, new, ..
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    map.entity_layers.insert(layer.clone(), new.clone());
                }
                if let Some(map) = project.map_documents.get(key) {
                    refs.update_map(key, None, Some(map));
                }
                Ok(())
            }
            Self::SetMapHeader { map, path, new, .. } => {
                let steps = parse_steps(path)?;
                apply_map_mutation(project, refs, map, |document, schema| {
                    apply_mutation(&mut document.header, schema, &steps, &Mutation::Set(new))
                })
            }
            Self::SetMapEntity {
                map,
                layer,
                index,
                path,
                new,
                ..
            } => {
                let steps = parse_steps(path)?;
                apply_map_mutation(project, refs, map, |document, schema| {
                    let fields = map_entity_fields(schema, map, layer)?;
                    let record = map_entity_record_mut(document, layer, *index)?;
                    apply_mutation_fields(record, &fields, &steps, &Mutation::Set(new))
                })
            }
            Self::InsertMapEntity {
                map,
                layer,
                index,
                value,
            } => apply_map_mutation(project, refs, map, |document, _schema| {
                let record = entity_record_from_value(value)?;
                let records = document.entity_layers.entry(layer.clone()).or_default();
                if *index > records.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *index,
                        len: records.len(),
                    });
                }
                records.insert(*index, record);
                Ok(())
            }),
            Self::RemoveMapEntity {
                map, layer, index, ..
            } => apply_map_mutation(project, refs, map, |document, _schema| {
                let records = document.entity_layers.get_mut(layer).ok_or_else(|| {
                    EditError::InvalidValue {
                        path: format!("maps/{map}/{layer}"),
                        reason: "unknown map entity layer".to_owned(),
                    }
                })?;
                if *index >= records.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *index,
                        len: records.len(),
                    });
                }
                records.remove(*index);
                Ok(())
            }),
            Self::CreateQuest {
                key,
                source,
                reserved_id,
            } => {
                apply_create_quest(project, refs, key, source)?;
                if let Err(error) = apply_reserved_id(project, "quests", key, reserved_id) {
                    let _ = revert_create_quest(project, refs, key);
                    return Err(error);
                }
                Ok(())
            }
            Self::DuplicateQuest { key, source, meta } => {
                apply_create_quest(project, refs, key, source)?;
                if let Some(meta) = meta {
                    project.set_quest_meta(key.clone(), Some(meta.clone()));
                }
                Ok(())
            }
            Self::DeleteQuest { key, lock_id, .. } => {
                apply_delete_quest(project, refs, key, *lock_id)
            }
            Self::RenameQuestKey { old, new } => apply_rename_quest_key(project, refs, old, new),
            Self::SetQuestSource { key, old, new } => {
                apply_set_quest_source(project, refs, key, old, new)
            }
            Self::SetQuestMeta { key, new, .. } => {
                project.set_quest_meta(key.clone(), new.clone());
                Ok(())
            }
            Self::Schema(command) => command
                .apply(project, refs)
                .map(|_| ())
                .map_err(|error| EditError::Schema(error.to_string())),
            Self::CreateSchema {
                table,
                schema,
                source,
            } => {
                if project.schemas.contains_key(table) {
                    return Err(EditError::Schema(format!(
                        "a schema named `{table}` already exists"
                    )));
                }
                project.set_schema(table, schema.clone(), source.clone());
                project.ensure_schema_table(table);
                *refs = RefIndex::build(project);
                Ok(())
            }
            Self::DeleteSchema { table, lock, .. } => {
                if !project.schemas.contains_key(table) {
                    return Err(EditError::Schema(format!(
                        "the schema `{table}` does not exist"
                    )));
                }
                project.remove_schema_table_data(table);
                project.take_schema(table);
                if lock.is_some() {
                    project.lock.remove_table(table);
                    project.mark_lock_dirty();
                }
                *refs = RefIndex::build(project);
                Ok(())
            }
            Self::WithLabel { command, .. } => command.apply(project, refs),
            Self::ImportProject { after, .. } => {
                project.restore_snapshot(&after.project);
                *refs = RefIndex::build(project);
                Ok(())
            }
            Self::Composite(commands) | Self::LinkNumbers { changes: commands } => {
                for (index, command) in commands.iter().enumerate() {
                    if let Err(error) = command.apply(project, refs) {
                        for previous in commands[..index].iter().rev() {
                            let _ = previous.revert(project, refs);
                        }
                        return Err(error);
                    }
                }
                Ok(())
            }
        }
    }

    /// Reverts the command on `project`, updating `refs` incrementally.
    pub fn revert(&self, project: &mut Project, refs: &mut RefIndex) -> Result<(), EditError> {
        let walkability = self.affects_walkability();
        let result = self.revert_inner(project, refs);
        if result.is_ok() && walkability {
            project.touch_walkability();
        }
        result
    }

    fn revert_inner(&self, project: &mut Project, refs: &mut RefIndex) -> Result<(), EditError> {
        match self {
            Self::SetValue {
                target,
                path,
                old,
                new: _,
            } => mutate(project, refs, target, path, Mutation::Set(old)),
            Self::InsertListItem {
                target,
                path,
                index,
                ..
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Remove { index: *index },
            ),
            Self::RemoveListItem {
                target,
                path,
                index,
                value,
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Insert {
                    index: *index,
                    value,
                },
            ),
            Self::MoveListItem {
                target,
                path,
                from,
                to,
            } => mutate(
                project,
                refs,
                target,
                path,
                Mutation::Move {
                    from: *to,
                    to: *from,
                },
            ),
            Self::SetFormula { field, old, .. } => {
                if project.set_formula(field, old.clone()).is_some() {
                    Ok(())
                } else {
                    Err(EditError::InvalidValue {
                        path: field.to_string(),
                        reason: "unknown formula".to_owned(),
                    })
                }
            }
            Self::SetClientTables { before, .. } => {
                project.set_client_tables(before.clone());
                Ok(())
            }
            Self::SetGfxName { number, old, .. } => {
                project.set_gfx_name(*number, old.as_deref());
                Ok(())
            }
            Self::SetGfxBitmap {
                file,
                id,
                before,
                layers_before,
                ..
            } => {
                set_gfx_snapshot(project, file, *id, before.as_ref());
                // Restore every layer stack that belonged to this bitmap before
                // the edit (dropped stale ones included), ready for redo to drop
                // them again.
                for (key, snapshot) in layers_before {
                    let frame = layers_from_snapshot(key.resource, key.slice, snapshot)?;
                    project.set_gfx_frame_layers(key.clone(), Some(frame));
                }
                Ok(())
            }
            Self::SetGfxFrame {
                file,
                entry_id,
                resource,
                slice,
                bitmap_before,
                layers_before,
                ..
            } => {
                let layers = layers_before
                    .as_ref()
                    .map(|snapshot| layers_from_snapshot(*resource, *slice, snapshot))
                    .transpose()?;
                set_gfx_snapshot(project, file, *resource, bitmap_before.as_ref());
                project.set_gfx_frame_layers(
                    crate::gfx_layers::GfxLayerKey::new(file.clone(), *entry_id, *resource, *slice),
                    layers,
                );
                Ok(())
            }
            Self::SetClientFile { path, before, .. } => {
                set_client_file_bytes(project, path, before.as_deref())
            }
            Self::InsertAttachedRecord {
                target,
                table,
                index,
                ..
            } => remove_attached_record(project, refs, target, table, *index),
            Self::WithCreatedAttached {
                target,
                table,
                index,
                command,
                ..
            } => {
                command.revert(project, refs)?;
                remove_attached_record(project, refs, target, table, *index)
            }
            Self::CreateRecord {
                table,
                key,
                record,
                attached,
                reserved_id,
            } => {
                revert_create_record(project, refs, table, key, record, attached)?;
                revert_reserved_id(project, table, key, reserved_id);
                Ok(())
            }
            Self::DeleteRecord {
                table,
                key,
                record,
                attached,
                index,
                lock_id,
            } => revert_delete_record(
                project, refs, table, key, record, attached, *index, *lock_id,
            ),
            Self::RenameKey { table, old, new } => {
                revert_rename_key(project, refs, table, old, new)
            }
            Self::CreateMap {
                key,
                map,
                reserved_id,
            } => {
                revert_create_map(project, refs, key, map)?;
                revert_reserved_id(project, "maps", key, reserved_id);
                Ok(())
            }
            Self::DuplicateMap { key, map } => revert_create_map(project, refs, key, map),
            Self::DeleteMap {
                key,
                map,
                index,
                lock_id,
            } => revert_delete_map(project, refs, key, map, *index, *lock_id),
            Self::RenameMapKey { old, new } => revert_rename_map_key(project, refs, old, new),
            Self::SetMapGraphicTile {
                key,
                layer,
                x,
                y,
                old,
                ..
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    set_graphic_cell(map, layer, *x, *y, *old);
                }
                Ok(())
            }
            Self::SetMapGridTile {
                key,
                layer,
                x,
                y,
                old,
                ..
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    set_grid_cell(map, layer, *x, *y, old.clone());
                }
                Ok(())
            }
            Self::SetMapEntities {
                key,
                layer,
                x,
                y,
                old,
                ..
            } => apply_map_entities(project, refs, key, layer, *x, *y, old.clone()),
            Self::SetMapGraphicTiles {
                key,
                layer,
                changes,
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    let cells: Vec<(i32, i32, Option<i32>)> = changes
                        .iter()
                        .map(|(x, y, old, _)| (*x, *y, *old))
                        .collect();
                    set_graphic_cells(map, layer, &cells);
                }
                Ok(())
            }
            Self::SetMapGridTiles {
                key,
                layer,
                changes,
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    let cells: Vec<(i32, i32, Option<Value>)> = changes
                        .iter()
                        .map(|(x, y, old, _)| (*x, *y, old.clone()))
                        .collect();
                    set_grid_cells(map, layer, &cells);
                }
                Ok(())
            }
            Self::SetMapEntityTiles {
                key, layer, old, ..
            } => {
                if let Some(map) = project.map_document_mut(key) {
                    map.entity_layers.insert(layer.clone(), old.clone());
                }
                if let Some(map) = project.map_documents.get(key) {
                    refs.update_map(key, None, Some(map));
                }
                Ok(())
            }
            Self::SetMapHeader { map, path, old, .. } => {
                let steps = parse_steps(path)?;
                apply_map_mutation(project, refs, map, |document, schema| {
                    apply_mutation(&mut document.header, schema, &steps, &Mutation::Set(old))
                })
            }
            Self::SetMapEntity {
                map,
                layer,
                index,
                path,
                old,
                ..
            } => {
                let steps = parse_steps(path)?;
                apply_map_mutation(project, refs, map, |document, schema| {
                    let fields = map_entity_fields(schema, map, layer)?;
                    let record = map_entity_record_mut(document, layer, *index)?;
                    apply_mutation_fields(record, &fields, &steps, &Mutation::Set(old))
                })
            }
            Self::InsertMapEntity {
                map, layer, index, ..
            } => apply_map_mutation(project, refs, map, |document, _schema| {
                let records = document.entity_layers.get_mut(layer).ok_or_else(|| {
                    EditError::InvalidValue {
                        path: format!("maps/{map}/{layer}"),
                        reason: "unknown map entity layer".to_owned(),
                    }
                })?;
                if *index >= records.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *index,
                        len: records.len(),
                    });
                }
                records.remove(*index);
                Ok(())
            }),
            Self::RemoveMapEntity {
                map,
                layer,
                index,
                value,
            } => apply_map_mutation(project, refs, map, |document, _schema| {
                let record = entity_record_from_value(value)?;
                let records = document.entity_layers.entry(layer.clone()).or_default();
                if *index > records.len() {
                    return Err(EditError::IndexOutOfRange {
                        index: *index,
                        len: records.len(),
                    });
                }
                records.insert(*index, record);
                Ok(())
            }),
            Self::CreateQuest {
                key, reserved_id, ..
            } => {
                revert_create_quest(project, refs, key)?;
                revert_reserved_id(project, "quests", key, reserved_id);
                Ok(())
            }
            Self::DuplicateQuest { key, .. } => {
                revert_create_quest(project, refs, key)?;
                project.set_quest_meta(key.clone(), None);
                Ok(())
            }
            Self::DeleteQuest {
                key,
                source,
                meta,
                index,
                lock_id,
            } => revert_delete_quest(project, refs, key, source, meta, *index, *lock_id),
            Self::RenameQuestKey { old, new } => revert_rename_quest_key(project, refs, old, new),
            Self::SetQuestSource { key, old, new } => {
                apply_set_quest_source(project, refs, key, new, old)
            }
            Self::SetQuestMeta { key, old, .. } => {
                project.set_quest_meta(key.clone(), old.clone());
                Ok(())
            }
            Self::Schema(command) => command
                .revert(project, refs)
                .map_err(|error| EditError::Schema(error.to_string())),
            Self::CreateSchema { table, .. } => {
                project.remove_schema_table_data(table);
                project.take_schema(table);
                *refs = RefIndex::build(project);
                Ok(())
            }
            Self::DeleteSchema {
                table,
                schema,
                source,
                records,
                attached,
                lock,
            } => {
                project.set_schema(table, schema.clone(), source.clone());
                project.ensure_schema_table(table);
                project.restore_schema_table_data(table, records.clone(), attached.clone());
                if let Some(lock) = lock {
                    project.lock.restore_table(table, lock.clone());
                    project.mark_lock_dirty();
                }
                *refs = RefIndex::build(project);
                Ok(())
            }
            Self::WithLabel { command, .. } => command.revert(project, refs),
            Self::ImportProject { before, .. } => {
                project.restore_snapshot(&before.project);
                *refs = RefIndex::build(project);
                Ok(())
            }
            Self::Composite(commands) | Self::LinkNumbers { changes: commands } => {
                for (index, command) in commands.iter().rev().enumerate() {
                    if let Err(error) = command.revert(project, refs) {
                        // Best-effort: re-apply the commands already reverted.
                        let done = commands.len() - 1 - index;
                        for next in &commands[done + 1..] {
                            let _ = next.apply(project, refs);
                        }
                        return Err(error);
                    }
                }
                Ok(())
            }
        }
    }

    /// Reverts the command only where the current value still equals the value
    /// this command wrote, so an older command can never overwrite a newer edit
    /// of the same field. Composite sub-commands whose field has moved on are
    /// skipped while the rest of the composite still reverts.
    fn revert_guarded(
        &self,
        project: &mut Project,
        refs: &mut RefIndex,
    ) -> Result<bool, EditError> {
        match self {
            Self::WithLabel { command, .. } => command.revert_guarded(project, refs),
            Self::Composite(commands) | Self::LinkNumbers { changes: commands } => {
                let mut changed = false;
                for command in commands.iter().rev() {
                    changed |= command.revert_guarded(project, refs)?;
                }
                Ok(changed)
            }
            Self::SetValue {
                target,
                path,
                old,
                new,
            } => {
                if value_at(project, target, path).ok().as_ref() != Some(new) {
                    return Ok(false);
                }
                mutate(project, refs, target, path, Mutation::Set(old))?;
                Ok(true)
            }
            Self::SetQuestSource { key, old, new } => {
                if project.quests.get(key) != Some(new) {
                    return Ok(false);
                }
                apply_set_quest_source(project, refs, key, new, old)?;
                Ok(true)
            }
            Self::SetMapHeader {
                map,
                path,
                old: _,
                new,
            } => {
                if map_header_value_at(project, map, path).ok().as_ref() != Some(new) {
                    return Ok(false);
                }
                self.revert(project, refs)?;
                Ok(true)
            }
            Self::SetMapEntityTiles {
                key, layer, new, ..
            } => {
                // A map without the layer counts as an empty layer. The normal
                // path marks the map as changed, so it is saved and redrawn.
                let current = project.map_documents.get(key).map(|document| {
                    document
                        .entity_layers
                        .get(layer)
                        .map_or(&[][..], Vec::as_slice)
                });
                if current != Some(new.as_slice()) {
                    return Ok(false);
                }
                self.revert(project, refs)?;
                Ok(true)
            }
            _ => {
                self.revert(project, refs)?;
                Ok(true)
            }
        }
    }

    /// Reapplies the command only where the current value still equals the value
    /// the command reverted to (a guarded redo mirrors guarded undo). Returns
    /// whether anything was actually changed.
    fn apply_guarded(&self, project: &mut Project, refs: &mut RefIndex) -> Result<bool, EditError> {
        match self {
            Self::WithLabel { command, .. } => command.apply_guarded(project, refs),
            Self::Composite(commands) | Self::LinkNumbers { changes: commands } => {
                let mut changed = false;
                for command in commands {
                    changed |= command.apply_guarded(project, refs)?;
                }
                Ok(changed)
            }
            Self::SetValue {
                target,
                path,
                old,
                new,
            } => {
                if value_at(project, target, path).ok().as_ref() != Some(old) {
                    return Ok(false);
                }
                mutate(project, refs, target, path, Mutation::Set(new))?;
                Ok(true)
            }
            Self::SetQuestSource { key, old, new } => {
                if project.quests.get(key) != Some(old) {
                    return Ok(false);
                }
                apply_set_quest_source(project, refs, key, old, new)?;
                Ok(true)
            }
            Self::SetMapHeader {
                map,
                path,
                old,
                new: _,
            } => {
                if map_header_value_at(project, map, path).ok().as_ref() != Some(old) {
                    return Ok(false);
                }
                self.apply(project, refs)?;
                Ok(true)
            }
            Self::SetMapEntityTiles {
                key, layer, old, ..
            } => {
                // A map without the layer counts as an empty layer. The normal
                // path marks the map as changed, so it is saved and redrawn.
                let current = project.map_documents.get(key).map(|document| {
                    document
                        .entity_layers
                        .get(layer)
                        .map_or(&[][..], Vec::as_slice)
                });
                if current != Some(old.as_slice()) {
                    return Ok(false);
                }
                self.apply(project, refs)?;
                Ok(true)
            }
            _ => {
                self.apply(project, refs)?;
                Ok(true)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MapLayerKind {
    Graphic,
    Grid,
    Entity,
}

fn validate_map_layer(
    project: &Project,
    key: &Key,
    kind: MapLayerKind,
    layer: &str,
) -> Result<(), EditError> {
    if !project.map_documents.contains_key(key) {
        return Err(EditError::MissingRecord {
            table: "maps".to_owned(),
            key: key.clone(),
        });
    }
    let Some(schema) = project.map_schema() else {
        return Err(EditError::UnknownTable("maps".to_owned()));
    };
    let exists = match kind {
        MapLayerKind::Graphic => schema.graphic_layer(layer).is_some(),
        MapLayerKind::Grid => schema.grid_layer(layer).is_some(),
        MapLayerKind::Entity => schema.entity_layer(layer).is_some(),
    };
    if exists {
        Ok(())
    } else {
        Err(EditError::InvalidValue {
            path: format!("maps/{key}"),
            reason: format!("unknown map layer `{layer}`"),
        })
    }
}

fn apply_map_entities(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
    layer: &str,
    x: i32,
    y: i32,
    records: Vec<(usize, Record)>,
) -> Result<(), EditError> {
    let Some(def) = project
        .map_schema()
        .and_then(|schema| schema.entity_layer(layer))
        .cloned()
    else {
        return Err(EditError::InvalidValue {
            path: format!("maps/{key}"),
            reason: format!("unknown entity layer `{layer}`"),
        });
    };
    let Some(map) = project.map_document_mut(key) else {
        return Err(EditError::MissingRecord {
            table: "maps".to_owned(),
            key: key.clone(),
        });
    };
    set_entity_cell_records(map, &def, x, y, records);
    if let Some(map) = project.map_documents.get(key) {
        refs.update_map(key, None, Some(map));
    }
    Ok(())
}

fn set_gfx_snapshot(project: &mut Project, file: &str, id: u32, snapshot: Option<&GfxSnapshot>) {
    match snapshot {
        Some(snapshot) => {
            project.gfx_insert_png(file, id, snapshot.png.clone(), snapshot.format.clone())
        }
        None => {
            project.gfx_remove_bitmap(file, id);
        }
    }
}

/// Snapshots every stored layer stack of one resource bitmap for undo.
fn capture_layers_for_resource(
    project: &Project,
    file: &str,
    id: u32,
) -> Result<Vec<(crate::gfx_layers::GfxLayerKey, GfxLayersSnapshot)>, EditError> {
    let mut out = Vec::new();
    for key in project.gfx_layer_keys_for_resource(file, id) {
        let Some(frame) = project.gfx_frame_layers(&key) else {
            continue;
        };
        let mut layers = Vec::with_capacity(frame.layers.len());
        for (index, layer) in frame.layers.iter().enumerate() {
            let png = eostudio_egf::png::encode_png(&layer.image).map_err(|error| {
                EditError::InvalidValue {
                    path: format!("gfx frame {}-{}", key.resource, key.slice),
                    reason: format!("could not encode layer {}: {error}", index + 1),
                }
            })?;
            layers.push(GfxLayerSnapshot {
                name: layer.name.clone(),
                visible: layer.visible,
                png,
            });
        }
        out.push((
            key,
            GfxLayersSnapshot {
                rect: frame.rect,
                layers,
            },
        ));
    }
    Ok(out)
}

/// Decodes a frame layer snapshot into the project layer model.
fn layers_from_snapshot(
    resource: u32,
    slice: usize,
    snapshot: &GfxLayersSnapshot,
) -> Result<crate::gfx_layers::GfxFrameLayers, EditError> {
    let mut layers = Vec::with_capacity(snapshot.layers.len());
    for layer in &snapshot.layers {
        let image =
            eostudio_egf::png::decode_png(&layer.png).map_err(|error| EditError::InvalidValue {
                path: format!("gfx frame {resource}-{slice}"),
                reason: format!("could not decode layer {}: {error}", layer.name),
            })?;
        layers.push(crate::gfx_layers::GfxLayer {
            name: layer.name.clone(),
            visible: layer.visible,
            image,
        });
    }
    Ok(crate::gfx_layers::GfxFrameLayers {
        rect: snapshot.rect,
        layers,
    })
}

/// After a bitmap replacement, drops any frame layers for that resource that
/// no longer flatten to the new pixels (the flattened picture wins).
fn drop_stale_layers_after_bitmap(
    project: &mut Project,
    file: &str,
    id: u32,
    snapshot: Option<&GfxSnapshot>,
) {
    match snapshot {
        Some(snapshot) => {
            if let Ok(image) = eostudio_egf::png::decode_png(&snapshot.png) {
                project.drop_stale_gfx_layers_for_image(file, id, &image);
            }
        }
        None => {
            project.drop_gfx_layers_for_resource(file, id);
        }
    }
}

/// Splits a project-root-relative client file path into its in-store key.
/// Only canonical `client/*` files are editable; `passthrough/*` files are
/// kept verbatim and are not edited in the studio.
fn client_file_relative(path: &str) -> Option<&str> {
    let relative = path.strip_prefix("client/")?;
    (!relative.is_empty()).then_some(relative)
}

fn set_client_file_bytes(
    project: &mut Project,
    path: &str,
    bytes: Option<&[u8]>,
) -> Result<(), EditError> {
    let Some(relative) = client_file_relative(path) else {
        return Err(EditError::InvalidValue {
            path: path.to_owned(),
            reason: "client file paths must be under `client/`".to_owned(),
        });
    };
    match bytes {
        Some(bytes) => project.insert_client_file(relative.to_owned(), bytes.to_vec()),
        None => {
            project.remove_client_file(relative);
        }
    }
    Ok(())
}

/// The highest id never used before for a new record in `table` (DESIGN
/// §4.3: ids are assigned at export, and deleted ids are not reused).
fn next_unused_id(project: &Project, table: &str) -> u32 {
    project
        .lock
        .table(table)
        .map(|lock| lock.high_water().saturating_add(1).max(1))
        .unwrap_or(1)
}

/// Reserves the next fresh numeric id for the record, map or quest created by
/// `command`, in the same undo step. Returns the reserved id.
pub fn reserve_created_id(project: &Project, command: &mut Command) -> Result<u32, EditError> {
    let (table, reserved_id) = match command {
        Command::CreateRecord {
            table, reserved_id, ..
        } => (table.as_str(), reserved_id),
        Command::CreateMap { reserved_id, .. } => ("maps", reserved_id),
        Command::CreateQuest { reserved_id, .. } => ("quests", reserved_id),
        Command::WithLabel { command, .. } => return reserve_created_id(project, command),
        _ => {
            return Err(EditError::InvalidValue {
                path: String::new(),
                reason: "this command does not create a record".to_owned(),
            });
        }
    };
    let id = next_unused_id(project, table);
    *reserved_id = Some(ReservedId { id });
    Ok(id)
}

fn reserved_conflict(table: &str, key: &Key, id: u32) -> EditError {
    EditError::InvalidValue {
        path: format!("{table}/{key}"),
        reason: format!("number {id} is now used by another record; undo that change first"),
    }
}

fn validate_reserved_id(
    project: &Project,
    table: &str,
    key: &Key,
    reserved_id: &Option<ReservedId>,
) -> Result<(), EditError> {
    let Some(reserved) = reserved_id else {
        return Ok(());
    };
    if reserved.id == 0 {
        return Err(EditError::InvalidValue {
            path: format!("{table}/{key}"),
            reason: "reserved numbers start at 1".to_owned(),
        });
    }
    if let Some(existing) = project
        .lock
        .table(table)
        .and_then(|lock| lock.key_of(reserved.id))
        && existing != key
    {
        return Err(reserved_conflict(table, key, reserved.id));
    }
    if let Some(existing) = project.lock.table(table).and_then(|lock| lock.id_of(key))
        && existing != reserved.id
    {
        return Err(EditError::InvalidValue {
            path: format!("{table}/{key}"),
            reason: "the record already has a different locked number".to_owned(),
        });
    }
    Ok(())
}

fn apply_reserved_id(
    project: &mut Project,
    table: &str,
    key: &Key,
    reserved_id: &Option<ReservedId>,
) -> Result<(), EditError> {
    let Some(reserved) = reserved_id else {
        return Ok(());
    };
    if let Some(existing) = project
        .lock
        .table(table)
        .and_then(|lock| lock.key_of(reserved.id))
    {
        if existing == key {
            return Ok(());
        }
        return Err(reserved_conflict(table, key, reserved.id));
    }
    if let Some(existing) = project.lock.table(table).and_then(|lock| lock.id_of(key)) {
        if existing == reserved.id {
            return Ok(());
        }
        return Err(EditError::InvalidValue {
            path: format!("{table}/{key}"),
            reason: "the record already has a different locked number".to_owned(),
        });
    }
    project
        .lock
        .insert_if_missing(table, key.clone(), reserved.id)
        .map_err(|_| reserved_conflict(table, key, reserved.id))?;
    project.mark_lock_dirty();
    Ok(())
}

fn revert_reserved_id(
    project: &mut Project,
    table: &str,
    key: &Key,
    reserved_id: &Option<ReservedId>,
) {
    let Some(reserved) = reserved_id else {
        return;
    };
    if project.lock.release_reserved_id(table, key, reserved.id) {
        project.mark_lock_dirty();
    }
}

/// Allocates a key for `name` in a record table, unique in that table.
pub fn unique_record_key(project: &Project, table: &str, name: &str) -> Key {
    let existing: Vec<Key> = project
        .tables
        .get(table)
        .map(|records| records.keys().cloned().collect())
        .unwrap_or_default();
    let mut allocator = KeyAllocator::new(existing);
    allocator.allocate(name, table_singular(table), next_unused_id(project, table))
}

/// Allocates a key for `name` in the map table, unique there.
pub fn unique_map_key(project: &Project, name: &str) -> Key {
    let existing: Vec<Key> = project.map_documents.keys().cloned().collect();
    let mut allocator = KeyAllocator::new(existing);
    allocator.allocate(name, "map", next_unused_id(project, "maps"))
}

fn name_field(schema: &Schema) -> Option<&Field> {
    schema
        .fields
        .iter()
        .find(|field| field.role(&crate::schema::Role::Name))
}

fn record_name(schema: &Schema, record: &Record) -> Option<String> {
    let field = name_field(schema)?;
    match record.get(&field.name) {
        Some(Value::Str(name)) if !name.trim().is_empty() => Some(name.clone()),
        _ => None,
    }
}

fn fit_name_with_copy(name: &str, schema: &Schema) -> String {
    let max = name_field(schema).and_then(|field| match field.ty {
        FieldType::String { max_length } => Some(max_length as usize),
        _ => None,
    });
    let mut base = name.to_owned();
    let suffix = " copy";
    if let Some(max) = max {
        let suffix_len = suffix.len();
        if max <= suffix_len {
            return suffix.chars().take(max).collect();
        }
        while base.len() + suffix_len > max {
            if base.pop().is_none() {
                break;
            }
        }
        while !base.is_char_boundary(base.len()) {
            base.pop();
        }
    }
    format!("{base}{suffix}")
}

fn set_owner_field(schema: &Schema, records: &mut [Record], owner: &Key) {
    let Some(field_name) = owner_field_name(schema) else {
        return;
    };
    let is_ref = schema
        .fields
        .iter()
        .find(|field| field.name == field_name)
        .is_some_and(|field| field.reference.is_some());
    let value = if is_ref {
        Value::Ref(RefValue::Key(owner.clone()))
    } else {
        Value::Int(0)
    };
    for record in records {
        if record.contains_key(field_name) {
            record.insert(field_name.to_owned(), value.clone());
        }
    }
}

/// Default attached records for a new owner (one blank record per attached
/// table, with its owner field set to `owner`).
pub fn default_attached_records(
    project: &Project,
    table: &str,
    owner: &Key,
) -> Vec<(String, Vec<Record>)> {
    project
        .attached_schemas(table)
        .into_iter()
        .map(|schema| {
            let mut record = default_record(schema);
            let mut list = vec![record.clone()];
            set_owner_field(schema, &mut list, owner);
            record = list.remove(0);
            (schema.table.clone(), vec![record])
        })
        .collect()
}

/// One blank attached record with its owner field set, for a missing attached
/// table in the editor (never inserted into the project until the first edit).
pub fn default_attached_record(
    project: &Project,
    owner_table: &str,
    owner_key: &Key,
    attached_table: &str,
) -> Option<Record> {
    let schema = project.schema(attached_table)?;
    if schema
        .attach_to
        .as_ref()
        .is_none_or(|attachment| attachment.table != owner_table)
    {
        return None;
    }
    let mut list = vec![default_record(schema)];
    set_owner_field(schema, &mut list, owner_key);
    list.pop()
}

/// Reads a field value for the editor, resolving a missing attached record at
/// index 0 against its schema defaults so the tab and empty grids still show.
pub fn value_at_editor(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Value, EditError> {
    if let Ok(value) = value_at(project, target, path) {
        return Ok(value);
    }
    let steps = parse_steps(path)?;
    let Some((schema, attached_table, index, rest)) = attached_root(project, target, &steps) else {
        return value_at(project, target, path);
    };
    if index != 0
        || project
            .attached
            .get(attached_table)
            .and_then(|owners| owners.get(&target.key))
            .is_some_and(|records| !records.is_empty())
    {
        return value_at(project, target, path);
    }
    let record = default_attached_record(project, &target.table, &target.key, attached_table)
        .ok_or_else(|| EditError::MissingRecord {
            table: format!("{attached_table}[{index}]"),
            key: target.key.clone(),
        })?;
    if rest.is_empty() {
        return Err(EditError::BadPath {
            path: path.to_string(),
            reason: "a path inside an attached table must name a field".to_owned(),
        });
    }
    resolve_in_record(schema, &record, &schema.fields, rest).map(|resolved| resolved.value.clone())
}

/// Default value for a new row of a list that may live in an attached record
/// that has not been created yet.
pub fn default_list_item_editor(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Value, EditError> {
    match default_list_item(project, target, path) {
        Ok(value) => Ok(value),
        Err(error) => {
            let steps = parse_steps(path)?;
            let Some((schema, attached_table, index, rest)) =
                attached_root(project, target, &steps)
            else {
                return Err(error);
            };
            if index != 0
                || project
                    .attached
                    .get(attached_table)
                    .and_then(|owners| owners.get(&target.key))
                    .is_some_and(|records| !records.is_empty())
            {
                return Err(error);
            }
            let record =
                default_attached_record(project, &target.table, &target.key, attached_table)
                    .ok_or(error)?;
            let resolved = resolve_in_record(schema, &record, &schema.fields, rest)?;
            let FieldType::List { item, .. } = resolved.ty else {
                return Err(EditError::NotAList {
                    path: path.to_string(),
                });
            };
            if resolved
                .reference
                .is_some_and(|scope| scope.field.element_reference.is_some())
                && matches!(item.as_ref(), FieldType::Int { .. })
            {
                return Ok(Value::Ref(RefValue::None));
            }
            Ok(default_value_for_type(resolved.schema, item))
        }
    }
}

/// Builds a command that creates a blank record (schema defaults) in `table`.
pub fn create_record_command(project: &Project, table: &str) -> Result<Command, EditError> {
    create_named_record_command(project, table, "")
}

/// Builds a command that creates a record in `table` with `name` stored in
/// its schema name field. An empty name keeps the schema default.
pub fn create_named_record_command(
    project: &Project,
    table: &str,
    name: &str,
) -> Result<Command, EditError> {
    let schema = project
        .schema(table)
        .ok_or_else(|| EditError::UnknownTable(table.to_owned()))?;
    if schema.attach_to.is_some() {
        return Err(EditError::InvalidValue {
            path: table.to_owned(),
            reason: "records of an attached table are created with their owner".to_owned(),
        });
    }
    let mut record = default_record(schema);
    let trimmed = name.trim();
    if !trimmed.is_empty()
        && let Some(field) = name_field(schema)
    {
        record.insert(
            field.name.clone(),
            Value::Str(fit_record_name(trimmed, schema)),
        );
    }
    let name = record_name(schema, &record).unwrap_or_default();
    let key = unique_record_key(project, table, &name);
    let attached = default_attached_records(project, table, &key);
    Ok(Command::CreateRecord {
        table: table.to_owned(),
        key,
        record,
        attached,
        reserved_id: None,
    })
}

/// Truncates a typed name to the schema name field's maximum length.
fn fit_record_name(name: &str, schema: &Schema) -> String {
    let max = name_field(schema).and_then(|field| match field.ty {
        FieldType::String { max_length } => Some(max_length as usize),
        _ => None,
    });
    let Some(max) = max else {
        return name.to_owned();
    };
    if name.chars().count() <= max {
        return name.to_owned();
    }
    name.chars().take(max).collect()
}

/// Builds a command that duplicates an existing record named `"<name> copy"`.
pub fn duplicate_record_command(
    project: &Project,
    table: &str,
    source: &Key,
) -> Result<Command, EditError> {
    let schema = project
        .schema(table)
        .ok_or_else(|| EditError::UnknownTable(table.to_owned()))?;
    let source_record = project
        .tables
        .get(table)
        .and_then(|records| records.get(source))
        .cloned()
        .ok_or_else(|| EditError::MissingRecord {
            table: table.to_owned(),
            key: source.clone(),
        })?;
    let mut record = source_record;
    let original = record_name(schema, &record)
        .unwrap_or_else(|| crate::keys::plain_record_name(table, source));
    let copy_name = fit_name_with_copy(&original, schema);
    if let Some(field) = name_field(schema) {
        record.insert(field.name.clone(), Value::Str(copy_name.clone()));
    }
    let key = unique_record_key(project, table, &copy_name);
    let attached = project
        .attached_lists(table, source)
        .into_iter()
        .map(|(attached_table, mut records)| {
            if let Some(attached_schema) = project.schema(&attached_table) {
                set_owner_field(attached_schema, &mut records, &key);
            }
            (attached_table, records)
        })
        .collect();
    Ok(Command::CreateRecord {
        table: table.to_owned(),
        key,
        record,
        attached,
        reserved_id: None,
    })
}

/// Builds a command that deletes a record, keeping it and its attached tables
/// for revert.
pub fn delete_record_command(
    project: &Project,
    table: &str,
    key: &Key,
) -> Result<Command, EditError> {
    let records = project
        .tables
        .get(table)
        .ok_or_else(|| EditError::UnknownTable(table.to_owned()))?;
    let record = records
        .get(key)
        .cloned()
        .ok_or_else(|| EditError::MissingRecord {
            table: table.to_owned(),
            key: key.clone(),
        })?;
    let index = records.get_index_of(key).unwrap_or(records.len());
    let attached = project.attached_lists(table, key);
    let lock_id = project.lock.table(table).and_then(|lock| lock.id_of(key));
    Ok(Command::DeleteRecord {
        table: table.to_owned(),
        key: key.clone(),
        record,
        attached,
        index,
        lock_id,
    })
}

/// Builds a command that renames a record key and rewrites every reference to
/// it.
pub fn rename_key_command(
    project: &Project,
    table: &str,
    old: &Key,
    new: &Key,
) -> Result<Command, EditError> {
    let command = Command::RenameKey {
        table: table.to_owned(),
        old: old.clone(),
        new: new.clone(),
    };
    command.validate(project)?;
    Ok(command)
}

/// Builds an empty map document with `width`/`height` stored in the map header.
pub fn new_project_map(project: &Project, name: &str, width: i32, height: i32) -> MapDocument {
    let schema = project.map_schema().cloned().unwrap_or_else(|| {
        crate::schema::presets::load_table(crate::schema::presets::DEFAULT_PRESET, "maps")
            .expect("built-in presets contain a maps schema")
    });
    let mut document = MapDocument::empty(&schema);
    set_map_name(&mut document, &schema, name);
    set_map_size(&mut document, &schema, width, height);
    document
}

fn validate_map_size(width: i32, height: i32) -> Result<(), EditError> {
    for (name, value) in [("width", width), ("height", height)] {
        if value < 0 || i64::from(value) > EO_CHAR_MAX {
            return Err(EditError::InvalidValue {
                path: name.to_owned(),
                reason: format!("map {name} must be 0..={EO_CHAR_MAX}"),
            });
        }
    }
    Ok(())
}

/// Builds a command that creates a new empty map of `width` x `height` with
/// the default name `"New Map"`.
pub fn create_map_command(
    project: &Project,
    width: i32,
    height: i32,
) -> Result<Command, EditError> {
    create_named_map_command(project, "New Map", width, height)
}

/// Builds a command that creates a new empty map with `name` and the header's
/// stored `width` x `height` (maximum tile coordinates, `0..=252`).
/// Builds an undoable command that creates a new record type from a
/// validated schema and its canonical TOML source.
pub fn create_schema_command(
    project: &Project,
    table: &str,
    schema: Schema,
    source: Vec<u8>,
) -> Result<Command, String> {
    if project.schemas.contains_key(table) {
        return Err(format!("a schema named `{table}` already exists"));
    }
    if schema.table != table {
        return Err(format!(
            "the schema names table `{}` instead of `{table}`",
            schema.table
        ));
    }
    Ok(Command::CreateSchema {
        table: table.to_owned(),
        schema,
        source,
    })
}

/// Builds an undoable command that removes a record type, its records and id
/// locks.
pub fn delete_schema_command(project: &Project, table: &str) -> Result<Command, String> {
    let schema = project
        .schema(table)
        .cloned()
        .ok_or_else(|| format!("the schema `{table}` does not exist"))?;
    if project.schemas.values().any(|candidate| {
        candidate
            .attach_to
            .as_ref()
            .is_some_and(|a| a.table == table)
    }) {
        return Err(format!(
            "Remove the record types attached to `{table}` first"
        ));
    }
    let source = project
        .schema_files
        .get(table)
        .cloned()
        .unwrap_or_else(|| schema.to_toml().into_bytes());
    let records = project.tables.get(table).cloned();
    let attached = project.attached.get(table).cloned();
    let lock = project.lock.table(table).cloned();
    Ok(Command::DeleteSchema {
        table: table.to_owned(),
        schema,
        source,
        records,
        attached,
        lock,
    })
}

pub fn create_named_map_command(
    project: &Project,
    name: &str,
    width: i32,
    height: i32,
) -> Result<Command, EditError> {
    validate_map_size(width, height)?;
    let trimmed = name.trim();
    let name = if trimmed.is_empty() {
        "New Map"
    } else {
        trimmed
    };
    let key = unique_map_key(project, name);
    Ok(Command::CreateMap {
        key,
        map: new_project_map(project, name, width, height),
        reserved_id: None,
    })
}

/// Anchor cell of the resize grid: which side of the old map stays fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapResizeAnchor {
    #[default]
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl MapResizeAnchor {
    pub const ALL: [MapResizeAnchor; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    pub fn from_grid(row: i32, column: i32) -> Self {
        match (row.clamp(0, 2), column.clamp(0, 2)) {
            (0, 0) => Self::TopLeft,
            (0, 1) => Self::Top,
            (0, 2) => Self::TopRight,
            (1, 0) => Self::Left,
            (1, 1) => Self::Center,
            (1, 2) => Self::Right,
            (2, 0) => Self::BottomLeft,
            (2, 1) => Self::Bottom,
            _ => Self::BottomRight,
        }
    }

    pub fn row(self) -> i32 {
        match self {
            Self::TopLeft | Self::Top | Self::TopRight => 0,
            Self::Left | Self::Center | Self::Right => 1,
            Self::BottomLeft | Self::Bottom | Self::BottomRight => 2,
        }
    }

    pub fn column(self) -> i32 {
        match self {
            Self::TopLeft | Self::Left | Self::BottomLeft => 0,
            Self::Top | Self::Center | Self::Bottom => 1,
            Self::TopRight | Self::Right | Self::BottomRight => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top Left",
            Self::Top => "Top",
            Self::TopRight => "Top Right",
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
            Self::BottomLeft => "Bottom Left",
            Self::Bottom => "Bottom",
            Self::BottomRight => "Bottom Right",
        }
    }

    /// Moves the anchor one cell by `(dx, dy)` (clamped to the 3x3 grid).
    pub fn moved(self, dx: i32, dy: i32) -> Self {
        Self::from_grid(self.row() + dy, self.column() + dx)
    }

    /// Offset that moves old content into the new tile grid while keeping the
    /// chosen anchor side fixed.
    pub fn offset(self, old_tiles: (i32, i32), new_tiles: (i32, i32)) -> (i32, i32) {
        let dx = (new_tiles.0 - old_tiles.0) * self.column() / 2;
        let dy = (new_tiles.1 - old_tiles.1) * self.row() / 2;
        (dx, dy)
    }
}

/// Counts of map content that a resize would remove because it falls outside
/// the new stored bounds (0..=width, 0..=height inclusive).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MapResizeSummary {
    /// Removed graphic-layer tile counts by schema layer key.
    pub tiles: Vec<(String, usize)>,
    /// Removed grid-layer tile counts by schema layer key.
    pub grid_tiles: Vec<(String, usize)>,
    /// Removed entity record counts by schema layer key.
    pub entities: Vec<(String, usize)>,
    /// Inbound coordinate links shifted past the edge and clamped inside.
    pub links_moved_to_edge: usize,
    /// A set relog position whose shifted tile fell outside and was cleared.
    pub relog_removed: bool,
}

impl MapResizeSummary {
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
            && self.grid_tiles.is_empty()
            && self.entities.is_empty()
            && self.links_moved_to_edge == 0
            && !self.relog_removed
    }

    pub fn tiles_total(&self) -> usize {
        self.tiles.iter().map(|(_, count)| *count).sum()
    }

    pub fn grid_total(&self) -> usize {
        self.grid_tiles.iter().map(|(_, count)| *count).sum()
    }

    pub fn entities_total(&self) -> usize {
        self.entities.iter().map(|(_, count)| *count).sum()
    }

    pub fn total_removed(&self) -> usize {
        self.tiles_total() + self.grid_total() + self.entities_total()
    }
}

/// A planned map resize: the single undoable command (header size, moved
/// content and removal of out-of-bounds tiles/entities, including inbound warp
/// destinations on other maps) and what it removes.
#[derive(Debug, Clone)]
pub struct MapResizePlan {
    pub command: Option<Command>,
    pub summary: MapResizeSummary,
    /// Tile offset applied to the old content by the chosen anchor.
    pub shift: (i32, i32),
}

impl MapResizePlan {
    pub fn has_removals(&self) -> bool {
        !self.summary.is_empty()
    }
}

/// Builds the one-step anchored map resize command. Tiles, entities and the
/// relog position on this map shift by the anchor offset; every coordinate
/// group elsewhere that points here (warps, inn spawns, Teleport items and so
/// on) shifts by the same offset using the reference index and clamps to the
/// nearest tile inside the new inclusive bounds `0..=width, 0..=height`. A
/// relog shifted outside those bounds is cleared. Anything else still outside
/// is removed. One undo restores everything.
pub fn plan_map_resize(
    project: &Project,
    refs: &RefIndex,
    map_key: &Key,
    width: i32,
    height: i32,
    anchor: MapResizeAnchor,
) -> Result<MapResizePlan, EditError> {
    validate_map_size(width, height)?;
    let schema = project
        .map_schema()
        .ok_or_else(|| EditError::UnknownTable("maps".to_owned()))?;
    let map = project
        .map_documents
        .get(map_key)
        .ok_or_else(|| EditError::MissingRecord {
            table: "maps".to_owned(),
            key: map_key.clone(),
        })?;
    let map_schema = schema
        .map
        .as_ref()
        .ok_or_else(|| EditError::UnknownTable("maps".to_owned()))?;
    let width_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::MapWidth))
        .or_else(|| schema.field("width"))
        .ok_or_else(|| EditError::InvalidValue {
            path: "maps".to_owned(),
            reason: "the maps schema has no width field".to_owned(),
        })?;
    let height_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::MapHeight))
        .or_else(|| schema.field("height"))
        .ok_or_else(|| EditError::InvalidValue {
            path: "maps".to_owned(),
            reason: "the maps schema has no height field".to_owned(),
        })?;
    let width_path = FieldPath::new(&width_field.name);
    let height_path = FieldPath::new(&height_field.name);
    let old_width = map_header_value_at(project, map_key, &width_path)?;
    let old_height = map_header_value_at(project, map_key, &height_path)?;
    let old_width_i = value_i32(&old_width).unwrap_or(0);
    let old_height_i = value_i32(&old_height).unwrap_or(0);
    let target_map_id = project
        .lock
        .table("maps")
        .and_then(|lock| lock.id_of(map_key));
    let (dx, dy) = anchor.offset((old_width_i + 1, old_height_i + 1), (width + 1, height + 1));
    let new_width = Value::Int(i64::from(width));
    let new_height = Value::Int(i64::from(height));
    let in_bounds = |x: i32, y: i32| x >= 0 && y >= 0 && x <= width && y <= height;
    let mut commands = Vec::new();
    if old_width != new_width {
        commands.push(Command::SetMapHeader {
            map: map_key.clone(),
            path: width_path,
            old: old_width,
            new: new_width,
        });
    }
    if old_height != new_height {
        commands.push(Command::SetMapHeader {
            map: map_key.clone(),
            path: height_path,
            old: old_height,
            new: new_height,
        });
    }

    let mut summary = MapResizeSummary::default();

    // The map's relog position follows the content when it is set. If the
    // shifted position leaves the new bounds, the relog is removed (0, 0).
    if let Some((relog_x, relog_y)) = crate::map_model::map_relog_position(map, schema) {
        let nx = relog_x + dx;
        let ny = relog_y + dy;
        let (nx, ny) = if in_bounds(nx, ny) {
            (nx, ny)
        } else {
            summary.relog_removed = true;
            (0, 0)
        };
        for (role, value) in [(Role::MapRelogX, nx), (Role::MapRelogY, ny)] {
            let Some(field) = schema
                .fields
                .iter()
                .find(|field| !field.reserved && field.role(&role))
            else {
                continue;
            };
            let old = map
                .header
                .get(&field.name)
                .cloned()
                .unwrap_or_else(|| Value::Int(0));
            let new = Value::Int(i64::from(value));
            if old != new {
                commands.push(Command::SetMapHeader {
                    map: map_key.clone(),
                    path: FieldPath::new(&field.name),
                    old,
                    new,
                });
            }
        }
    }

    let mut moved = map.clone();

    // Graphic layers: shift cells by the anchor offset, drop out-of-bounds ones.
    for layer_def in &map_schema.graphic_layers {
        let old_layer = map
            .graphic_layers
            .get(&layer_def.key)
            .cloned()
            .unwrap_or_default();
        let mut old_cells: BTreeMap<(i32, i32), i32> = BTreeMap::new();
        let mut new_cells: BTreeMap<(i32, i32), i32> = BTreeMap::new();
        let mut removed = 0usize;
        for row in &old_layer.rows {
            for tile in &row.tiles {
                old_cells.insert((tile.x, row.y), tile.graphic);
                let nx = tile.x + dx;
                let ny = row.y + dy;
                if in_bounds(nx, ny) {
                    new_cells.insert((nx, ny), tile.graphic);
                } else {
                    removed += 1;
                }
            }
        }
        let keys: BTreeSet<(i32, i32)> =
            old_cells.keys().chain(new_cells.keys()).copied().collect();
        let mut changes = Vec::new();
        for &(x, y) in &keys {
            let old = old_cells.get(&(x, y)).copied();
            let new = new_cells.get(&(x, y)).copied();
            if old != new {
                changes.push((x, y, old, new));
            }
        }
        if !changes.is_empty() {
            commands.push(Command::SetMapGraphicTiles {
                key: map_key.clone(),
                layer: layer_def.key.clone(),
                changes,
            });
        }
        if removed > 0 {
            summary.tiles.push((layer_def.key.clone(), removed));
        }
        let mut rows: BTreeMap<i32, Vec<crate::map_model::GraphicTile>> = BTreeMap::new();
        for ((x, y), graphic) in new_cells {
            rows.entry(y)
                .or_default()
                .push(crate::map_model::GraphicTile { x, graphic });
        }
        let layer = crate::map_model::GraphicLayer {
            rows: rows
                .into_iter()
                .map(|(y, tiles)| crate::map_model::GraphicRow { y, tiles })
                .collect(),
        };
        moved.graphic_layers.insert(layer_def.key.clone(), layer);
    }

    // Grid layers (tile specs): same shift, preserving each stored value.
    for layer_def in &map_schema.grid_layers {
        let old_layer = map
            .grid_layers
            .get(&layer_def.key)
            .cloned()
            .unwrap_or_default();
        let mut old_cells: BTreeMap<(i32, i32), Value> = BTreeMap::new();
        let mut new_cells: BTreeMap<(i32, i32), Value> = BTreeMap::new();
        let mut removed = 0usize;
        for row in &old_layer.rows {
            for tile in &row.tiles {
                old_cells.insert((tile.x, row.y), tile.value.clone());
                let nx = tile.x + dx;
                let ny = row.y + dy;
                if in_bounds(nx, ny) {
                    new_cells.insert((nx, ny), tile.value.clone());
                } else {
                    removed += 1;
                }
            }
        }
        let keys: BTreeSet<(i32, i32)> =
            old_cells.keys().chain(new_cells.keys()).copied().collect();
        let mut changes = Vec::new();
        for &(x, y) in &keys {
            let old = old_cells.get(&(x, y)).cloned();
            let new = new_cells.get(&(x, y)).cloned();
            if old != new {
                changes.push((x, y, old, new));
            }
        }
        if !changes.is_empty() {
            commands.push(Command::SetMapGridTiles {
                key: map_key.clone(),
                layer: layer_def.key.clone(),
                changes,
            });
        }
        if removed > 0 {
            summary.grid_tiles.push((layer_def.key.clone(), removed));
        }
        let mut rows: BTreeMap<i32, Vec<crate::map_model::GridTile>> = BTreeMap::new();
        for ((x, y), value) in new_cells {
            rows.entry(y)
                .or_default()
                .push(crate::map_model::GridTile { x, value });
        }
        let layer = crate::map_model::GridLayer {
            rows: rows
                .into_iter()
                .map(|(y, tiles)| crate::map_model::GridRow { y, tiles })
                .collect(),
        };
        moved.grid_layers.insert(layer_def.key.clone(), layer);
    }

    // Entity layers on this map: shift their tile coordinates (or remove the
    // record when the shifted tile falls outside the new bounds), then shift
    // any coordinate groups inside those records that point back here.
    for layer_def in &map_schema.entity_layers {
        let old_records = map
            .entity_layers
            .get(&layer_def.key)
            .cloned()
            .unwrap_or_default();
        let mut new_records = Vec::with_capacity(old_records.len());
        let mut removed = 0usize;
        for record in &old_records {
            let mut candidate = record.clone();
            if let Some((x, y)) = entity_coord(&layer_def.fields, record) {
                let nx = x + dx;
                let ny = y + dy;
                if in_bounds(nx, ny) {
                    set_entity_coord(layer_def, &mut candidate, nx, ny);
                } else {
                    removed += 1;
                    continue;
                }
            }
            shift_coordinate_groups(
                &layer_def.fields,
                &mut candidate,
                map_key,
                target_map_id,
                dx,
                dy,
                (width, height),
                &mut summary.links_moved_to_edge,
            );
            new_records.push(candidate);
        }
        if removed > 0 {
            summary.entities.push((layer_def.key.clone(), removed));
        }
        moved
            .entity_layers
            .insert(layer_def.key.clone(), new_records);
    }

    // Target map entity layer commands.
    for layer_def in &map_schema.entity_layers {
        let old = map
            .entity_layers
            .get(&layer_def.key)
            .cloned()
            .unwrap_or_default();
        let new = moved
            .entity_layers
            .get(&layer_def.key)
            .cloned()
            .unwrap_or_default();
        if old != new {
            commands.push(Command::SetMapEntityTiles {
                key: map_key.clone(),
                layer: layer_def.key.clone(),
                old,
                new,
            });
        }
    }

    // Other records that point at this map through coordinate groups.
    let mut seen_sources: BTreeSet<Source> = BTreeSet::new();
    let mut other_map_keys: BTreeSet<Key> = BTreeSet::new();
    let mut coordinate_commands = Vec::new();
    for site in refs.refs_to("maps", map_key) {
        let source = &site.source;
        match source {
            Source::Record { table, key } => {
                if !seen_sources.insert(source.clone()) {
                    continue;
                }
                let Some(schema) = project.schema(table) else {
                    continue;
                };
                let Some(record) = project
                    .tables
                    .get(table)
                    .and_then(|records| records.get(key))
                else {
                    continue;
                };
                let mut changed = record.clone();
                if !shift_coordinate_groups(
                    &schema.fields,
                    &mut changed,
                    map_key,
                    target_map_id,
                    dx,
                    dy,
                    (width, height),
                    &mut summary.links_moved_to_edge,
                ) {
                    continue;
                }
                let target = RecordRef::new(table.clone(), key.clone());
                for field in &schema.fields {
                    let old = record.get(&field.name);
                    let new = changed.get(&field.name);
                    if old != new
                        && let (Some(old), Some(new)) = (old, new)
                    {
                        coordinate_commands.push(Command::SetValue {
                            target: target.clone(),
                            path: FieldPath::new(&field.name),
                            old: old.clone(),
                            new: new.clone(),
                        });
                    }
                }
            }
            Source::Attached {
                owner_table,
                owner_key,
                table,
                index,
            } => {
                if !seen_sources.insert(source.clone()) {
                    continue;
                }
                let Some(schema) = project.schema(table) else {
                    continue;
                };
                let Some(old_record) = project
                    .attached
                    .get(table)
                    .and_then(|owners| owners.get(owner_key))
                    .and_then(|records| records.get(*index))
                else {
                    continue;
                };
                let mut changed = old_record.clone();
                if !shift_coordinate_groups(
                    &schema.fields,
                    &mut changed,
                    map_key,
                    target_map_id,
                    dx,
                    dy,
                    (width, height),
                    &mut summary.links_moved_to_edge,
                ) {
                    continue;
                }
                let target = RecordRef::new(owner_table.clone(), owner_key.clone());
                for field in &schema.fields {
                    let old = old_record.get(&field.name);
                    let new = changed.get(&field.name);
                    if old != new
                        && let (Some(old), Some(new)) = (old, new)
                    {
                        coordinate_commands.push(Command::SetValue {
                            target: target.clone(),
                            path: FieldPath::new(format!("{table}[{index}].{}", field.name)),
                            old: old.clone(),
                            new: new.clone(),
                        });
                    }
                }
            }
            Source::Map { key, .. } => {
                if key != map_key {
                    other_map_keys.insert(key.clone());
                }
            }
            Source::Quest { .. } => {}
        }
    }
    // Coordinate groups whose map value is still a numeric map id (for
    // example a Teleport item's spec1) are not key refs in the index, so scan
    // only tables that actually declare coordinate-map roles.
    let coord_tables: Vec<&String> = project
        .tables
        .keys()
        .filter(|table| project.schema(table).is_some_and(schema_may_have_coord_map))
        .collect();
    for table in coord_tables {
        let Some(schema) = project.schema(table) else {
            continue;
        };
        let Some(records) = project.tables.get(table) else {
            continue;
        };
        for (key, record) in records {
            let source = Source::Record {
                table: table.clone(),
                key: key.clone(),
            };
            if seen_sources.contains(&source) {
                continue;
            }
            let mut changed = record.clone();
            if !shift_coordinate_groups(
                &schema.fields,
                &mut changed,
                map_key,
                target_map_id,
                dx,
                dy,
                (width, height),
                &mut summary.links_moved_to_edge,
            ) {
                continue;
            }
            let target = RecordRef::new(table.clone(), key.clone());
            for field in &schema.fields {
                let old = record.get(&field.name);
                let new = changed.get(&field.name);
                if old != new
                    && let (Some(old), Some(new)) = (old, new)
                {
                    coordinate_commands.push(Command::SetValue {
                        target: target.clone(),
                        path: FieldPath::new(&field.name),
                        old: old.clone(),
                        new: new.clone(),
                    });
                }
            }
        }
    }
    commands.extend(coordinate_commands);

    // Other maps that have entity fields pointing at this map (warps and any
    // other map entity coordinate groups). Only maps named by the index are
    // copied, never every map in the project.
    for key in other_map_keys {
        let Some(original) = project.map_documents.get(&key) else {
            continue;
        };
        for layer_def in &map_schema.entity_layers {
            let old = original
                .entity_layers
                .get(&layer_def.key)
                .cloned()
                .unwrap_or_default();
            let mut new = old.clone();
            let mut changed = false;
            for record in &mut new {
                changed |= shift_coordinate_groups(
                    &layer_def.fields,
                    record,
                    map_key,
                    target_map_id,
                    dx,
                    dy,
                    (width, height),
                    &mut summary.links_moved_to_edge,
                );
            }
            if changed && old != new {
                commands.push(Command::SetMapEntityTiles {
                    key: key.clone(),
                    layer: layer_def.key.clone(),
                    old,
                    new,
                });
            }
        }
    }

    let command = match commands.len() {
        0 => None,
        1 => commands.pop(),
        _ => Some(Command::Composite(commands)),
    };
    if let Some(command) = &command {
        command.validate(project)?;
    }
    Ok(MapResizePlan {
        command,
        summary,
        shift: (dx, dy),
    })
}

fn field_may_have_coord_map(field: &Field) -> bool {
    let has_role = |roles: &[Role]| roles.iter().any(|role| matches!(role, Role::CoordMap(_)));
    if has_role(&field.roles)
        || field
            .hints
            .cases
            .iter()
            .any(|case| case.roles.as_deref().is_some_and(has_role))
    {
        return true;
    }
    type_may_have_coord_map(&field.ty)
}

fn type_may_have_coord_map(ty: &FieldType) -> bool {
    match ty {
        FieldType::Struct(subfields) => subfields.iter().any(field_may_have_coord_map),
        FieldType::List { item, .. } => type_may_have_coord_map(item),
        _ => false,
    }
}

fn schema_may_have_coord_map(schema: &Schema) -> bool {
    schema.fields.iter().any(field_may_have_coord_map)
}

#[allow(clippy::too_many_arguments)]
fn shift_coordinate_groups(
    fields: &[Field],
    record: &mut Record,
    target_map: &Key,
    target_map_id: Option<u32>,
    dx: i32,
    dy: i32,
    bounds: (i32, i32),
    links_moved_to_edge: &mut usize,
) -> bool {
    let mut changed = false;
    type CoordGroup = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let mut groups: Vec<CoordGroup> = Vec::new();
    for field in fields {
        let roles: Vec<Role> = field.roles_for(record).to_vec();
        for role in roles {
            let group = match &role {
                Role::CoordMap(group) | Role::CoordX(group) | Role::CoordY(group) => group.clone(),
                _ => continue,
            };
            let index = if let Some(index) = groups.iter().position(|entry| entry.0 == group) {
                index
            } else {
                groups.push((group, None, None, None));
                groups.len() - 1
            };
            match role {
                Role::CoordMap(_) => groups[index].1 = Some(field.name.clone()),
                Role::CoordX(_) => groups[index].2 = Some(field.name.clone()),
                Role::CoordY(_) => groups[index].3 = Some(field.name.clone()),
                _ => {}
            }
        }
    }
    for (_, map_field, x_field, y_field) in groups {
        let (Some(map_field), Some(x_field), Some(y_field)) = (map_field, x_field, y_field) else {
            continue;
        };
        let is_target = match record.get(&map_field) {
            Some(Value::Ref(RefValue::Key(key))) => key == target_map,
            Some(Value::Ref(RefValue::Dangling(id))) => target_map_id == Some(*id),
            Some(Value::Int(id)) => target_map_id.is_some_and(|target| i64::from(target) == *id),
            _ => false,
        };
        if !is_target {
            continue;
        }
        let max_x = i64::from(bounds.0.max(0));
        let max_y = i64::from(bounds.1.max(0));
        let mut clamped_group = false;
        if let Some(Value::Int(old)) = record.get(&x_field).cloned()
            && let Some(value) = old.checked_add(i64::from(dx))
        {
            let moved = value.clamp(0, max_x);
            clamped_group |= moved != value;
            if moved != old {
                record.insert(x_field, Value::Int(moved));
                changed = true;
            }
        }
        if let Some(Value::Int(old)) = record.get(&y_field).cloned()
            && let Some(value) = old.checked_add(i64::from(dy))
        {
            let moved = value.clamp(0, max_y);
            clamped_group |= moved != value;
            if moved != old {
                record.insert(y_field, Value::Int(moved));
                changed = true;
            }
        }
        if clamped_group {
            *links_moved_to_edge += 1;
        }
    }
    for field in fields {
        match &field.ty {
            FieldType::Struct(subfields) => {
                if let Some(Value::Struct(inner)) = record.get_mut(&field.name) {
                    changed |= shift_coordinate_groups(
                        subfields,
                        inner,
                        target_map,
                        target_map_id,
                        dx,
                        dy,
                        bounds,
                        links_moved_to_edge,
                    );
                }
            }
            FieldType::List { item, .. } => {
                if let (FieldType::Struct(subfields), Some(Value::List(values))) =
                    (item.as_ref(), record.get_mut(&field.name))
                {
                    for value in values {
                        if let Value::Struct(inner) = value {
                            changed |= shift_coordinate_groups(
                                subfields,
                                inner,
                                target_map,
                                target_map_id,
                                dx,
                                dy,
                                bounds,
                                links_moved_to_edge,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
    changed
}

/// Builds a command that duplicates an existing map named `"<name> copy"`.
pub fn duplicate_map_command(project: &Project, source: &Key) -> Result<Command, EditError> {
    let map =
        project
            .map_documents
            .get(source)
            .cloned()
            .ok_or_else(|| EditError::MissingRecord {
                table: "maps".to_owned(),
                key: source.clone(),
            })?;
    let schema = project
        .map_schema()
        .cloned()
        .ok_or_else(|| EditError::UnknownTable("maps".to_owned()))?;
    let current = map_name(&map, &schema).trim();
    let original = if current.is_empty() {
        crate::map_model::map_display_name(source, &map, &schema)
    } else {
        current.to_owned()
    };
    let mut copy = map;
    let copy_name = format!("{original} copy");
    set_map_name(&mut copy, &schema, &copy_name);
    let key = unique_map_key(project, &copy_name);
    Ok(Command::DuplicateMap { key, map: copy })
}

/// Builds a command that deletes a map, keeping it for revert.
pub fn delete_map_command(project: &Project, key: &Key) -> Result<Command, EditError> {
    let map = project
        .map_documents
        .get(key)
        .cloned()
        .ok_or_else(|| EditError::MissingRecord {
            table: "maps".to_owned(),
            key: key.clone(),
        })?;
    let index = project
        .map_documents
        .get_index_of(key)
        .unwrap_or(project.map_documents.len());
    let lock_id = project.lock.table("maps").and_then(|lock| lock.id_of(key));
    Ok(Command::DeleteMap {
        key: key.clone(),
        map,
        index,
        lock_id,
    })
}

/// Builds a command that renames a map key and rewrites every reference to it.
pub fn rename_map_key_command(
    project: &Project,
    old: &Key,
    new: &Key,
) -> Result<Command, EditError> {
    let command = Command::RenameMapKey {
        old: old.clone(),
        new: new.clone(),
    };
    command.validate(project)?;
    Ok(command)
}

// ---------------------------------------------------------------------------
// Quest project commands (M8 D)
// ---------------------------------------------------------------------------

/// Minimal valid source template for a new quest in `dialect`.
pub fn quest_template(dialect: QuestDialect) -> String {
    match dialect {
        QuestDialect::Original => "Main\n{\n\tquestname \"New Quest\"\n\tversion 2\n}\n\nstate Begin\n{\n\taction End()\n}\n".to_owned(),
        QuestDialect::EoPlus => "main\n{\n\tquestname \"New Quest\"\n\tversion 2\n}\n\nstate begin\n{\n\taction End()\n}\n".to_owned(),
    }
}

/// Allocates a key for a quest name, unique among project quests.
pub fn unique_quest_key(project: &Project, name: &str) -> Key {
    let existing: Vec<Key> = project.quests.keys().cloned().collect();
    let mut allocator = KeyAllocator::new(existing);
    allocator.allocate(name, "quest", next_unused_id(project, "quests"))
}

/// Builds a command that creates a new quest with the minimal valid template.
pub fn create_quest_command(
    project: &Project,
    dialect: QuestDialect,
) -> Result<Command, EditError> {
    create_named_quest_command(project, dialect, "")
}

/// Builds a command that creates a new quest named `name` with the minimal
/// valid template. An empty name uses the template's default `"New Quest"`.
pub fn create_named_quest_command(
    project: &Project,
    dialect: QuestDialect,
    name: &str,
) -> Result<Command, EditError> {
    let trimmed = name.trim();
    let display = if trimmed.is_empty() {
        "New Quest"
    } else {
        trimmed
    };
    let key = unique_quest_key(project, display);
    let mut text = quest_template(dialect);
    if !trimmed.is_empty() {
        let safe = trimmed.replace('"', "'").replace(['\r', '\n'], " ");
        text = text.replacen("\"New Quest\"", &format!("\"{safe}\""), 1);
    }
    Ok(Command::CreateQuest {
        key,
        source: QuestSource { dialect, text },
        reserved_id: None,
    })
}

/// Builds a command that duplicates an existing quest and its metadata.
pub fn duplicate_quest_command(project: &Project, source: &Key) -> Result<Command, EditError> {
    let mut quest =
        project
            .quests
            .get(source)
            .cloned()
            .ok_or_else(|| EditError::MissingRecord {
                table: "quests".to_owned(),
                key: source.clone(),
            })?;
    let key = unique_quest_key(project, &format!("{} copy", source.as_str()));
    let meta = project.quest_meta.get(source).cloned().map(|mut meta| {
        if !meta.title.is_empty() {
            meta.title.push_str(" copy");
        }
        meta
    });
    // Source-only quest names (no metadata title) still get a distinct
    // "copy" label so the two tree rows can be told apart.
    if meta
        .as_ref()
        .is_none_or(|meta| meta.title.trim().is_empty())
    {
        quest.text = append_copy_to_quest_name(&quest.text);
    }
    Ok(Command::DuplicateQuest {
        key,
        source: quest,
        meta,
    })
}

/// Adds ` copy` to the first `questname "..."` directive in a quest source.
fn append_copy_to_quest_name(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 5);
    let mut changed = false;
    for line in text.split_inclusive('\n') {
        if !changed {
            let keyword_pos = line.len() - line.trim_start().len();
            let rest = &line[keyword_pos..];
            let is_questname = rest
                .get(..9)
                .is_some_and(|word| word.eq_ignore_ascii_case("questname"))
                && rest.as_bytes().get(9).is_none_or(u8::is_ascii_whitespace);
            if is_questname {
                let after_keyword = &rest[9..];
                if let Some(quote_pos) = after_keyword.find(['"', '\'']) {
                    let quote = after_keyword.as_bytes()[quote_pos];
                    let after_quote = &after_keyword[quote_pos + 1..];
                    if let Some(end) = after_quote
                        .as_bytes()
                        .iter()
                        .position(|byte| *byte == quote)
                    {
                        let end = keyword_pos + 9 + quote_pos + 1 + end;
                        out.push_str(&line[..end]);
                        out.push_str(" copy");
                        out.push_str(&line[end..]);
                        changed = true;
                        continue;
                    }
                }
            }
        }
        out.push_str(line);
    }
    out
}

/// Builds a command that deletes a quest source, metadata and locked id.
pub fn delete_quest_command(project: &Project, key: &Key) -> Result<Command, EditError> {
    let source = project
        .quests
        .get(key)
        .cloned()
        .ok_or_else(|| EditError::MissingRecord {
            table: "quests".to_owned(),
            key: key.clone(),
        })?;
    let index = project
        .quests
        .get_index_of(key)
        .unwrap_or(project.quests.len());
    let meta = project.quest_meta.get(key).cloned();
    let lock_id = project
        .lock
        .table("quests")
        .and_then(|lock| lock.id_of(key));
    Ok(Command::DeleteQuest {
        key: key.clone(),
        source,
        meta,
        index,
        lock_id,
    })
}

/// Builds a command that renames a quest key and rewrites every reference to it.
pub fn rename_quest_key_command(
    project: &Project,
    old: &Key,
    new: &Key,
) -> Result<Command, EditError> {
    let command = Command::RenameQuestKey {
        old: old.clone(),
        new: new.clone(),
    };
    command.validate(project)?;
    Ok(command)
}

/// Validates a candidate new quest key for a rename dialog.
pub fn validate_rename_quest_key_text(
    project: &Project,
    old: &Key,
    text: &str,
) -> Result<Key, String> {
    let key = Key::new(text).map_err(key_rule_message)?;
    if key == *old {
        return Ok(key);
    }
    if project.quests.contains_key(&key) {
        return Err(format!("Key already used by quest {key}"));
    }
    if project
        .lock
        .table("quests")
        .is_some_and(|lock| lock.id_of(&key).is_some())
    {
        return Err("Key already used in ids.lock.toml".to_owned());
    }
    Ok(key)
}

/// Builds a command that replaces a quest source (dialect translation).
pub fn set_quest_source_command(
    project: &Project,
    key: &Key,
    new: QuestSource,
) -> Result<Command, EditError> {
    let old = project
        .quests
        .get(key)
        .cloned()
        .ok_or_else(|| EditError::MissingRecord {
            table: "quests".to_owned(),
            key: key.clone(),
        })?;
    let command = Command::SetQuestSource {
        key: key.clone(),
        old,
        new,
    };
    command.validate(project)?;
    Ok(command)
}

/// Builds a command that updates optional quest metadata.
pub fn set_quest_meta_command(
    project: &Project,
    key: &Key,
    new: Option<QuestMeta>,
) -> Result<Command, EditError> {
    let old = project.quest_meta.get(key).cloned();
    let new = new.filter(|meta| !meta.is_empty());
    let command = Command::SetQuestMeta {
        key: key.clone(),
        old,
        new,
    };
    command.validate(project)?;
    Ok(command)
}

fn key_rule_message(error: KeyError) -> String {
    match error {
        KeyError::Empty => "Key cannot be empty".to_owned(),
        KeyError::TooLong { len, max } => {
            format!("Key must be at most {max} characters (it is {len})")
        }
        KeyError::InvalidStart { .. } | KeyError::InvalidChar { .. } => {
            "Only lowercase letters, digits, _ and - are allowed".to_owned()
        }
    }
}

/// A record's display name: its schema name field when set, otherwise a plain
/// fallback derived from the key (never the raw auto key when it can be
/// described in words).
pub fn record_display_name(project: &Project, table: &str, key: &Key) -> String {
    project
        .schema(table)
        .and_then(|schema| {
            project
                .tables
                .get(table)
                .and_then(|records| records.get(key))
                .and_then(|record| record_name(schema, record))
        })
        .unwrap_or_else(|| crate::keys::plain_record_name(table, key))
}

fn map_display_name(project: &Project, key: &Key) -> String {
    project
        .map_documents
        .get(key)
        .and_then(|map| {
            let schema = project.map_schema()?;
            Some(crate::map_model::map_display_name(key, map, schema))
        })
        .unwrap_or_else(|| key.to_string())
}

/// Validates a candidate new record key for a rename dialog. Returns the
/// parsed key or a readable reason.
pub fn validate_rename_key_text(
    project: &Project,
    table: &str,
    old: &Key,
    text: &str,
) -> Result<Key, String> {
    let key = Key::new(text).map_err(key_rule_message)?;
    if key == *old {
        return Ok(key);
    }
    if project
        .tables
        .get(table)
        .is_some_and(|records| records.contains_key(&key))
    {
        return Err(format!(
            "Key already used by {}",
            record_display_name(project, table, &key)
        ));
    }
    if project
        .lock
        .table(table)
        .is_some_and(|lock| lock.id_of(&key).is_some())
    {
        return Err("Key already used in ids.lock.toml".to_owned());
    }
    Ok(key)
}

/// Validates a candidate new map key for a rename dialog.
pub fn validate_rename_map_key_text(
    project: &Project,
    old: &Key,
    text: &str,
) -> Result<Key, String> {
    let key = Key::new(text).map_err(key_rule_message)?;
    if key == *old {
        return Ok(key);
    }
    if project.map_documents.contains_key(&key) {
        return Err(format!(
            "Key already used by {}",
            map_display_name(project, &key)
        ));
    }
    if project
        .lock
        .table("maps")
        .is_some_and(|lock| lock.id_of(&key).is_some())
    {
        return Err("Key already used in ids.lock.toml".to_owned());
    }
    Ok(key)
}

fn validate_record_fields(schema: &Schema, record: &Record) -> Result<(), EditError> {
    for field in &schema.fields {
        let path = FieldPath::new(field.name.clone());
        let Some(value) = record.get(&field.name) else {
            return Err(EditError::InvalidValue {
                path: field.name.clone(),
                reason: "missing field".to_owned(),
            });
        };
        validate_field_value(schema, field, value, &path)?;
    }
    Ok(())
}

fn validate_insert_attached_record(
    project: &Project,
    target: &RecordRef,
    table: &str,
    index: usize,
    record: &Record,
) -> Result<(), EditError> {
    if !project
        .tables
        .get(&target.table)
        .is_some_and(|records| records.contains_key(&target.key))
    {
        return Err(EditError::MissingRecord {
            table: target.table.clone(),
            key: target.key.clone(),
        });
    }
    let schema = project
        .schema(table)
        .ok_or_else(|| EditError::UnknownTable(table.to_owned()))?;
    if schema
        .attach_to
        .as_ref()
        .is_none_or(|attachment| attachment.table != target.table)
    {
        return Err(EditError::InvalidValue {
            path: table.to_owned(),
            reason: format!("`{table}` is not attached to `{}`", target.table),
        });
    }
    let len = project
        .attached
        .get(table)
        .and_then(|owners| owners.get(&target.key))
        .map_or(0, Vec::len);
    if index > len {
        return Err(EditError::IndexOutOfRange { index, len });
    }
    validate_record_fields(schema, record)
}

fn apply_insert_attached(
    project: &mut Project,
    refs: &mut RefIndex,
    target: &RecordRef,
    table: &str,
    index: usize,
    record: &Record,
) -> Result<(), EditError> {
    let mut records = project
        .attached
        .get(table)
        .and_then(|owners| owners.get(&target.key))
        .cloned()
        .unwrap_or_default();
    let old = records.clone();
    if index > records.len() {
        return Err(EditError::IndexOutOfRange {
            index,
            len: records.len(),
        });
    }
    records.insert(index, record.clone());
    project.set_attached(table, &target.key, records.clone());
    project.mark_record_dirty(&target.table, &target.key);
    refs.update_attached(table, &target.key, &old, &records);
    Ok(())
}

fn remove_attached_record(
    project: &mut Project,
    refs: &mut RefIndex,
    target: &RecordRef,
    table: &str,
    index: usize,
) -> Result<(), EditError> {
    let mut records = project
        .attached
        .get(table)
        .and_then(|owners| owners.get(&target.key))
        .cloned()
        .unwrap_or_default();
    if index >= records.len() {
        return Err(EditError::IndexOutOfRange {
            index,
            len: records.len(),
        });
    }
    let old = records.clone();
    records.remove(index);
    if records.is_empty() {
        if let Some(owners) = project.attached.get_mut(table) {
            owners.shift_remove(&target.key);
        }
        project.mark_record_dirty(&target.table, &target.key);
    } else {
        project.set_attached(table, &target.key, records.clone());
    }
    refs.update_attached(table, &target.key, &old, &records);
    Ok(())
}

fn validate_create_record(
    project: &Project,
    table: &str,
    key: &Key,
    record: &Record,
    attached: &[(String, Vec<Record>)],
) -> Result<(), EditError> {
    let schema = project
        .schema(table)
        .ok_or_else(|| EditError::UnknownTable(table.to_owned()))?;
    if schema.attach_to.is_some() {
        return Err(EditError::InvalidValue {
            path: table.to_owned(),
            reason: "records of an attached table are created with their owner".to_owned(),
        });
    }
    if project
        .tables
        .get(table)
        .is_some_and(|records| records.contains_key(key))
    {
        return Err(EditError::InvalidValue {
            path: format!("{table}/{key}"),
            reason: "a record with this key already exists".to_owned(),
        });
    }
    validate_record_fields(schema, record)?;
    for (attached_table, records) in attached {
        let attached_schema = project
            .schema(attached_table)
            .ok_or_else(|| EditError::UnknownTable(attached_table.clone()))?;
        if attached_schema
            .attach_to
            .as_ref()
            .is_none_or(|attachment| attachment.table != table)
        {
            return Err(EditError::InvalidValue {
                path: attached_table.clone(),
                reason: format!("`{attached_table}` is not attached to `{table}`"),
            });
        }
        for attached_record in records {
            validate_record_fields(attached_schema, attached_record)?;
        }
    }
    Ok(())
}

fn validate_rename_record(
    project: &Project,
    table: &str,
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    let records = project
        .tables
        .get(table)
        .ok_or_else(|| EditError::UnknownTable(table.to_owned()))?;
    if !records.contains_key(old) {
        return Err(EditError::MissingRecord {
            table: table.to_owned(),
            key: old.clone(),
        });
    }
    if old == new {
        return Err(EditError::InvalidValue {
            path: format!("{table}/{old}"),
            reason: "the key is unchanged".to_owned(),
        });
    }
    if records.contains_key(new) {
        return Err(EditError::InvalidValue {
            path: format!("{table}/{new}"),
            reason: "a record with this key already exists".to_owned(),
        });
    }
    if project
        .lock
        .table(table)
        .is_some_and(|lock| lock.id_of(new).is_some())
    {
        return Err(EditError::InvalidValue {
            path: format!("{table}/{new}"),
            reason: "this key already has an id in ids.lock.toml".to_owned(),
        });
    }
    Ok(())
}

fn validate_create_map(project: &Project, key: &Key, map: &MapDocument) -> Result<(), EditError> {
    if project.map_documents.contains_key(key) {
        return Err(EditError::InvalidValue {
            path: format!("maps/{key}"),
            reason: "a map with this key already exists".to_owned(),
        });
    }
    let Some(schema) = project.map_schema() else {
        return Err(EditError::UnknownTable("maps".to_owned()));
    };
    validate_map_size(map_width(map, schema), map_height(map, schema))
}

fn validate_rename_map(project: &Project, old: &Key, new: &Key) -> Result<(), EditError> {
    if !project.map_documents.contains_key(old) {
        return Err(EditError::MissingRecord {
            table: "maps".to_owned(),
            key: old.clone(),
        });
    }
    if old == new {
        return Err(EditError::InvalidValue {
            path: format!("maps/{old}"),
            reason: "the key is unchanged".to_owned(),
        });
    }
    if project.map_documents.contains_key(new) {
        return Err(EditError::InvalidValue {
            path: format!("maps/{new}"),
            reason: "a map with this key already exists".to_owned(),
        });
    }
    if project
        .lock
        .table("maps")
        .is_some_and(|lock| lock.id_of(new).is_some())
    {
        return Err(EditError::InvalidValue {
            path: format!("maps/{new}"),
            reason: "this key already has an id in ids.lock.toml".to_owned(),
        });
    }
    Ok(())
}

fn validate_create_quest(project: &Project, key: &Key) -> Result<(), EditError> {
    if project.quests.contains_key(key) {
        return Err(EditError::InvalidValue {
            path: format!("quests/{key}"),
            reason: "a quest with this key already exists".to_owned(),
        });
    }
    Ok(())
}

fn validate_rename_quest(project: &Project, old: &Key, new: &Key) -> Result<(), EditError> {
    if !project.quests.contains_key(old) {
        return Err(EditError::MissingRecord {
            table: "quests".to_owned(),
            key: old.clone(),
        });
    }
    if old == new {
        return Err(EditError::InvalidValue {
            path: format!("quests/{old}"),
            reason: "the key is unchanged".to_owned(),
        });
    }
    if project.quests.contains_key(new) {
        return Err(EditError::InvalidValue {
            path: format!("quests/{new}"),
            reason: "a quest with this key already exists".to_owned(),
        });
    }
    if project
        .lock
        .table("quests")
        .is_some_and(|lock| lock.id_of(new).is_some())
    {
        return Err(EditError::InvalidValue {
            path: format!("quests/{new}"),
            reason: "this key already has an id in ids.lock.toml".to_owned(),
        });
    }
    Ok(())
}

fn resolve_map_header_value<'a>(
    project: &'a Project,
    map_key: &Key,
    path: &FieldPath,
) -> Result<Resolved<'a>, EditError> {
    let schema = project
        .map_schema()
        .ok_or_else(|| EditError::UnknownTable("maps".to_owned()))?;
    let map = project
        .map_documents
        .get(map_key)
        .ok_or_else(|| EditError::MissingRecord {
            table: "maps".to_owned(),
            key: map_key.clone(),
        })?;
    let steps = parse_steps(path)?;
    resolve_in_record(schema, &map.header, &schema.fields, &steps)
}

fn resolve_map_entity_value<'a>(
    project: &'a Project,
    map_key: &Key,
    layer_key: &str,
    index: usize,
    path: &FieldPath,
) -> Result<Resolved<'a>, EditError> {
    let schema = project
        .map_schema()
        .ok_or_else(|| EditError::UnknownTable("maps".to_owned()))?;
    let map = project
        .map_documents
        .get(map_key)
        .ok_or_else(|| EditError::MissingRecord {
            table: "maps".to_owned(),
            key: map_key.clone(),
        })?;
    let layer = schema
        .entity_layer(layer_key)
        .ok_or_else(|| EditError::InvalidValue {
            path: format!("maps/{map_key}/{layer_key}"),
            reason: "unknown map entity layer".to_owned(),
        })?;
    let record = map
        .entity_layers
        .get(layer_key)
        .and_then(|records| records.get(index))
        .ok_or_else(|| EditError::InvalidValue {
            path: format!("maps/{map_key}/{layer_key}[{index}]"),
            reason: "entity record does not exist".to_owned(),
        })?;
    let steps = parse_steps(path)?;
    resolve_in_record(schema, record, &layer.fields, &steps)
}

fn validate_resolved_value(
    schema: &Schema,
    resolved: &Resolved<'_>,
    value: &Value,
    path: &FieldPath,
) -> Result<(), EditError> {
    if let Some(scope) = &resolved.reference {
        validate_field_value(schema, scope.field, value, path)
    } else if resolved.element_reference.is_some() && matches!(resolved.ty, FieldType::Int { .. }) {
        validate_reference_value(schema, resolved.ty, value, path.as_str())
    } else {
        validate_type(schema, resolved.ty, value, path)
    }
}

fn validate_map_header_value(
    project: &Project,
    map_key: &Key,
    path: &FieldPath,
    value: &Value,
) -> Result<(), EditError> {
    let resolved = resolve_map_header_value(project, map_key, path)?;
    validate_resolved_value(resolved.schema, &resolved, value, path)
}

fn validate_map_entity_value(
    project: &Project,
    map_key: &Key,
    layer_key: &str,
    index: usize,
    path: &FieldPath,
    value: &Value,
) -> Result<(), EditError> {
    let resolved = resolve_map_entity_value(project, map_key, layer_key, index, path)?;
    validate_resolved_value(resolved.schema, &resolved, value, path)
}

fn validate_insert_map_entity(
    project: &Project,
    map_key: &Key,
    layer_key: &str,
    index: usize,
    value: &Value,
) -> Result<(), EditError> {
    let schema = project
        .map_schema()
        .ok_or_else(|| EditError::UnknownTable("maps".to_owned()))?;
    let map = project
        .map_documents
        .get(map_key)
        .ok_or_else(|| EditError::MissingRecord {
            table: "maps".to_owned(),
            key: map_key.clone(),
        })?;
    let layer = schema
        .entity_layer(layer_key)
        .ok_or_else(|| EditError::InvalidValue {
            path: format!("maps/{map_key}/{layer_key}"),
            reason: "unknown map entity layer".to_owned(),
        })?;
    let len = map.entity_layers.get(layer_key).map_or(0, Vec::len);
    if index > len {
        return Err(EditError::IndexOutOfRange { index, len });
    }
    let path = FieldPath::new(format!("maps/{map_key}/{layer_key}[{index}]"));
    validate_type(
        schema,
        &FieldType::Struct(layer.fields.clone()),
        value,
        &path,
    )
}

/// Reads a clone of a map header value at a schema field path.
pub fn map_header_value_at(
    project: &Project,
    map_key: &Key,
    path: &FieldPath,
) -> Result<Value, EditError> {
    resolve_map_header_value(project, map_key, path).map(|resolved| resolved.value.clone())
}

/// Reads a clone of a map entity field value at a schema field path.
pub fn map_entity_value_at(
    project: &Project,
    map_key: &Key,
    layer_key: &str,
    index: usize,
    path: &FieldPath,
) -> Result<Value, EditError> {
    resolve_map_entity_value(project, map_key, layer_key, index, path)
        .map(|resolved| resolved.value.clone())
}

fn apply_map_mutation(
    project: &mut Project,
    refs: &mut RefIndex,
    map_key: &Key,
    mutate: impl FnOnce(&mut MapDocument, &Schema) -> Result<(), EditError>,
) -> Result<(), EditError> {
    let old =
        project
            .map_documents
            .get(map_key)
            .cloned()
            .ok_or_else(|| EditError::MissingRecord {
                table: "maps".to_owned(),
                key: map_key.clone(),
            })?;
    let mut new = old.clone();
    {
        let schema = project
            .map_schema()
            .ok_or_else(|| EditError::UnknownTable("maps".to_owned()))?;
        mutate(&mut new, schema)?;
    }
    project.insert_map_document(map_key.clone(), new.clone());
    refs.update_map(map_key, Some(&old), Some(&new));
    Ok(())
}

fn map_entity_record_mut<'a>(
    document: &'a mut MapDocument,
    layer_key: &str,
    index: usize,
) -> Result<&'a mut Record, EditError> {
    let records =
        document
            .entity_layers
            .get_mut(layer_key)
            .ok_or_else(|| EditError::InvalidValue {
                path: layer_key.to_owned(),
                reason: "unknown map entity layer".to_owned(),
            })?;
    let len = records.len();
    records
        .get_mut(index)
        .ok_or(EditError::IndexOutOfRange { index, len })
}

fn entity_record_from_value(value: &Value) -> Result<Record, EditError> {
    match value {
        Value::Struct(record) => Ok(record.clone()),
        _ => Err(EditError::InvalidValue {
            path: String::new(),
            reason: "expected an entity record".to_owned(),
        }),
    }
}

fn apply_create_record(
    project: &mut Project,
    refs: &mut RefIndex,
    table: &str,
    key: &Key,
    record: &Record,
    attached: &[(String, Vec<Record>)],
) -> Result<(), EditError> {
    let index = project.tables.get(table).map_or(0, |records| records.len());
    project.insert_record_at(table, key.clone(), index, record.clone(), attached.to_vec());
    refs.update_record(table, key, None, Some(record));
    for (attached_table, records) in attached {
        refs.update_attached(attached_table, key, &[], records);
    }
    Ok(())
}

fn revert_create_record(
    project: &mut Project,
    refs: &mut RefIndex,
    table: &str,
    key: &Key,
    record: &Record,
    attached: &[(String, Vec<Record>)],
) -> Result<(), EditError> {
    let removed = project
        .remove_record_with_attached(table, key)
        .ok_or_else(|| EditError::MissingRecord {
            table: table.to_owned(),
            key: key.clone(),
        })?;
    let _ = record;
    let _ = attached;
    refs.update_record(table, key, Some(&removed.0), None);
    for (attached_table, records) in &removed.2 {
        refs.update_attached(attached_table, key, records, &[]);
    }
    Ok(())
}

fn apply_delete_record(
    project: &mut Project,
    refs: &mut RefIndex,
    table: &str,
    key: &Key,
    lock_id: Option<u32>,
) -> Result<(), EditError> {
    let removed = project
        .remove_record_with_attached(table, key)
        .ok_or_else(|| EditError::MissingRecord {
            table: table.to_owned(),
            key: key.clone(),
        })?;
    refs.update_record(table, key, Some(&removed.0), None);
    for (attached_table, records) in &removed.2 {
        refs.update_attached(attached_table, key, records, &[]);
    }
    if lock_id.is_some() && project.lock.remove(table, key) {
        project.mark_lock_dirty();
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn revert_delete_record(
    project: &mut Project,
    refs: &mut RefIndex,
    table: &str,
    key: &Key,
    record: &Record,
    attached: &[(String, Vec<Record>)],
    index: usize,
    lock_id: Option<u32>,
) -> Result<(), EditError> {
    project.insert_record_at(table, key.clone(), index, record.clone(), attached.to_vec());
    refs.update_record(table, key, None, Some(record));
    for (attached_table, records) in attached {
        refs.update_attached(attached_table, key, &[], records);
    }
    if let Some(id) = lock_id {
        project
            .lock
            .insert_if_missing(table, key.clone(), id)
            .map_err(|error| EditError::InvalidValue {
                path: format!("{table}/{key}"),
                reason: error.to_string(),
            })?;
        project.mark_lock_dirty();
    }
    Ok(())
}

fn apply_create_map(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
    map: &MapDocument,
) -> Result<(), EditError> {
    project.insert_map_document(key.clone(), map.clone());
    refs.update_map(key, None, Some(map));
    Ok(())
}

fn revert_create_map(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
    map: &MapDocument,
) -> Result<(), EditError> {
    let removed = project
        .remove_map_document(key)
        .ok_or_else(|| EditError::MissingRecord {
            table: "maps".to_owned(),
            key: key.clone(),
        })?;
    let _ = map;
    refs.update_map(key, Some(&removed), None);
    Ok(())
}

fn apply_delete_map(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
    lock_id: Option<u32>,
) -> Result<(), EditError> {
    let removed = project
        .remove_map_document(key)
        .ok_or_else(|| EditError::MissingRecord {
            table: "maps".to_owned(),
            key: key.clone(),
        })?;
    refs.update_map(key, Some(&removed), None);
    if lock_id.is_some() && project.lock.remove("maps", key) {
        project.mark_lock_dirty();
    }
    Ok(())
}

fn revert_delete_map(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
    map: &MapDocument,
    index: usize,
    lock_id: Option<u32>,
) -> Result<(), EditError> {
    project.insert_map_document_at(key.clone(), index, map.clone());
    refs.update_map(key, None, Some(map));
    if let Some(id) = lock_id {
        project
            .lock
            .insert_if_missing("maps", key.clone(), id)
            .map_err(|error| EditError::InvalidValue {
                path: format!("maps/{key}"),
                reason: error.to_string(),
            })?;
        project.mark_lock_dirty();
    }
    Ok(())
}

/// Rewrites every indexed reference to `(target_table, old)` to `new`.
fn rewrite_references(
    project: &mut Project,
    refs: &mut RefIndex,
    target_table: &str,
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    let sites: Vec<RefSite> = refs.refs_to(target_table, old).to_vec();
    for site in sites {
        match &site.source {
            Source::Record { table, key } => {
                let Some(schema) = project.schema(table).cloned() else {
                    return Err(EditError::UnknownTable(table.clone()));
                };
                let Some(old_record) = project
                    .tables
                    .get(table)
                    .and_then(|records| records.get(key))
                    .cloned()
                else {
                    continue;
                };
                let mut new_record = old_record.clone();
                let steps = parse_steps(&site.path)?;
                replace_ref_in_record(&mut new_record, &schema.fields, &steps, old, new)?;
                project.insert_record(table, key.clone(), new_record.clone());
                refs.update_record(table, key, Some(&old_record), Some(&new_record));
            }
            Source::Attached {
                owner_table: _,
                owner_key,
                table,
                index,
            } => {
                let Some(schema) = project.schema(table).cloned() else {
                    return Err(EditError::UnknownTable(table.clone()));
                };
                let Some(old_list) = project
                    .attached
                    .get(table)
                    .and_then(|owners| owners.get(owner_key))
                    .cloned()
                else {
                    continue;
                };
                if *index >= old_list.len() {
                    continue;
                }
                let mut new_list = old_list.clone();
                let steps = parse_steps(&site.path)?;
                replace_ref_in_record(&mut new_list[*index], &schema.fields, &steps, old, new)?;
                project.set_attached(table, owner_key, new_list.clone());
                refs.update_attached(table, owner_key, &old_list, &new_list);
            }
            Source::Map {
                key,
                site: map_site,
            } => {
                let Some(schema) = project.map_schema().cloned() else {
                    continue;
                };
                let Some(old_map) = project.map_documents.get(key).cloned() else {
                    continue;
                };
                let mut new_map = old_map.clone();
                replace_map_ref(&mut new_map, &schema, map_site, &site.path, old, new)?;
                project.insert_map_document(key.clone(), new_map.clone());
                refs.update_map(key, Some(&old_map), Some(&new_map));
            }
            Source::Quest { key } => {
                let Some(old_source) = project.quests.get(key).cloned() else {
                    continue;
                };
                let dialect = crate::quest::language_dialect(old_source.dialect);
                let new_text = crate::quest::rename_ref_in_source(
                    &old_source.text,
                    dialect,
                    target_table,
                    old,
                    new,
                );
                if new_text != old_source.text {
                    let new_source = crate::project::QuestSource {
                        dialect: old_source.dialect,
                        text: new_text,
                    };
                    project.insert_quest(key.clone(), new_source.clone());
                    refs.update_quest(key, Some(&new_source), project);
                } else if target_table == "quests" {
                    // Numeric quest-to-quest references resolve through the lock;
                    // reindex so their edges point at the renamed key.
                    refs.update_quest(key, Some(&old_source), project);
                }
            }
        }
    }
    Ok(())
}

fn replace_ref_in_record(
    record: &mut Record,
    fields: &[Field],
    steps: &[Step],
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    let Some(Step::Field(name)) = steps.first() else {
        return Err(EditError::BadPath {
            path: String::new(),
            reason: "expected a field name".to_owned(),
        });
    };
    let field = fields
        .iter()
        .find(|field| field.name == *name)
        .ok_or_else(|| EditError::UnknownField {
            table: String::new(),
            field: name.clone(),
        })?;
    let value = record
        .get_mut(name)
        .ok_or_else(|| EditError::MissingPath { path: name.clone() })?;
    if steps.len() == 1 {
        return replace_ref_value(value, old, new);
    }
    replace_ref_in_value(value, &field.ty, &steps[1..], old, new)
}

fn replace_ref_in_value(
    value: &mut Value,
    ty: &FieldType,
    steps: &[Step],
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    if steps.is_empty() {
        return replace_ref_value(value, old, new);
    }
    match (ty, &steps[0]) {
        (FieldType::List { item, .. }, Step::Index(index)) => {
            let Value::List(items) = value else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            let len = items.len();
            let element = items
                .get_mut(*index)
                .ok_or(EditError::IndexOutOfRange { index: *index, len })?;
            replace_ref_in_value(element, item, &steps[1..], old, new)
        }
        (FieldType::Struct(fields), Step::Field(_)) => {
            let Value::Struct(record) = value else {
                return Err(EditError::BadPath {
                    path: String::new(),
                    reason: "expected a struct value".to_owned(),
                });
            };
            replace_ref_in_record(record, fields, steps, old, new)
        }
        _ => Err(EditError::BadPath {
            path: String::new(),
            reason: "path does not match the field type".to_owned(),
        }),
    }
}

fn replace_ref_value(value: &mut Value, old: &Key, new: &Key) -> Result<(), EditError> {
    if let Value::Ref(RefValue::Key(key)) = value
        && key == old
    {
        *key = new.clone();
        return Ok(());
    }
    Err(EditError::InvalidValue {
        path: String::new(),
        reason: format!("reference is not `{old}`"),
    })
}

fn replace_map_ref(
    map: &mut MapDocument,
    schema: &Schema,
    site: &MapSite,
    path: &FieldPath,
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    let Some(layer) = schema.entity_layer(&site.layer).cloned() else {
        return Ok(());
    };
    let steps = parse_steps(path)?;
    // The site path is `layer[index].field.path`; skip the layer name and
    // record index.
    let relative = steps.get(2..).unwrap_or(&[]);
    let Some(records) = map.entity_layers.get_mut(&layer.key) else {
        return Ok(());
    };
    let Some(record) = records.get_mut(site.index) else {
        return Ok(());
    };
    replace_ref_in_record(record, &layer.fields, relative, old, new)?;
    Ok(())
}

fn rewrite_manifest_order(project: &mut Project, old: &Key, new: &Key) {
    let mut changed = false;
    for meta in project.manifest.files.values_mut() {
        let Some(order) = meta.order.as_mut() else {
            continue;
        };
        for key in order.iter_mut() {
            if key == old {
                *key = new.clone();
                changed = true;
            }
        }
    }
    if changed {
        project.mark_manifest_dirty();
    }
}

fn apply_rename_key(
    project: &mut Project,
    refs: &mut RefIndex,
    table: &str,
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    if !project
        .tables
        .get(table)
        .is_some_and(|records| records.contains_key(old))
    {
        return Err(EditError::MissingRecord {
            table: table.to_owned(),
            key: old.clone(),
        });
    }
    let old_attached: Vec<String> = project
        .attached_schemas(table)
        .into_iter()
        .map(|schema| schema.table.clone())
        .collect();
    rewrite_references(project, refs, table, old, new)?;
    let index = project
        .tables
        .get(table)
        .and_then(|records| records.get_index_of(old))
        .ok_or_else(|| EditError::MissingRecord {
            table: table.to_owned(),
            key: old.clone(),
        })?;
    let (removed, _, mut attached) =
        project
            .remove_record_with_attached(table, old)
            .ok_or_else(|| EditError::MissingRecord {
                table: table.to_owned(),
                key: old.clone(),
            })?;
    for (attached_table, records) in &mut attached {
        if let Some(schema) = project.schema(attached_table) {
            set_owner_field(schema, records, new);
        }
    }
    project.insert_record_at(table, new.clone(), index, removed.clone(), attached.clone());
    refs.update_record(table, old, None, None);
    refs.update_record(table, new, None, Some(&removed));
    for attached_table in &old_attached {
        refs.update_attached(attached_table, old, &[], &[]);
    }
    for (attached_table, records) in &attached {
        refs.update_attached(attached_table, new, &[], records);
    }
    rewrite_manifest_order(project, old, new);
    if project.lock.rename(table, old, new) {
        project.mark_lock_dirty();
    }
    Ok(())
}

fn revert_rename_key(
    project: &mut Project,
    refs: &mut RefIndex,
    table: &str,
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    let index = project
        .tables
        .get(table)
        .and_then(|records| records.get_index_of(new))
        .ok_or_else(|| EditError::MissingRecord {
            table: table.to_owned(),
            key: new.clone(),
        })?;
    let (removed, _, mut attached) =
        project
            .remove_record_with_attached(table, new)
            .ok_or_else(|| EditError::MissingRecord {
                table: table.to_owned(),
                key: new.clone(),
            })?;
    for (attached_table, records) in &mut attached {
        if let Some(schema) = project.schema(attached_table) {
            set_owner_field(schema, records, old);
        }
    }
    project.insert_record_at(table, old.clone(), index, removed.clone(), attached.clone());
    refs.update_record(table, new, None, None);
    refs.update_record(table, old, None, Some(&removed));
    // Old attached lists were removed with the record; remove stale refs under
    // the new owner key and add them back under the restored owner key.
    for (attached_table, records) in &attached {
        refs.update_attached(attached_table, new, records, &[]);
        refs.update_attached(attached_table, old, &[], records);
    }
    rewrite_references(project, refs, table, new, old)?;
    rewrite_manifest_order(project, new, old);
    if project.lock.rename(table, new, old) {
        project.mark_lock_dirty();
    }
    Ok(())
}

fn apply_rename_map_key(
    project: &mut Project,
    refs: &mut RefIndex,
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    if !project.map_documents.contains_key(old) {
        return Err(EditError::MissingRecord {
            table: "maps".to_owned(),
            key: old.clone(),
        });
    }
    rewrite_references(project, refs, "maps", old, new)?;
    let index =
        project
            .map_documents
            .get_index_of(old)
            .ok_or_else(|| EditError::MissingRecord {
                table: "maps".to_owned(),
                key: old.clone(),
            })?;
    let removed = project
        .remove_map_document(old)
        .ok_or_else(|| EditError::MissingRecord {
            table: "maps".to_owned(),
            key: old.clone(),
        })?;
    refs.update_map(old, Some(&removed), None);
    project.insert_map_document_at(new.clone(), index, removed.clone());
    refs.update_map(new, None, Some(&removed));
    rewrite_manifest_order(project, old, new);
    if project.lock.rename("maps", old, new) {
        project.mark_lock_dirty();
    }
    Ok(())
}

fn revert_rename_map_key(
    project: &mut Project,
    refs: &mut RefIndex,
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    let index =
        project
            .map_documents
            .get_index_of(new)
            .ok_or_else(|| EditError::MissingRecord {
                table: "maps".to_owned(),
                key: new.clone(),
            })?;
    let removed = project
        .remove_map_document(new)
        .ok_or_else(|| EditError::MissingRecord {
            table: "maps".to_owned(),
            key: new.clone(),
        })?;
    refs.update_map(new, Some(&removed), None);
    project.insert_map_document_at(old.clone(), index, removed.clone());
    refs.update_map(old, None, Some(&removed));
    rewrite_references(project, refs, "maps", new, old)?;
    rewrite_manifest_order(project, new, old);
    if project.lock.rename("maps", new, old) {
        project.mark_lock_dirty();
    }
    Ok(())
}

fn apply_create_quest(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
    source: &QuestSource,
) -> Result<(), EditError> {
    project.insert_quest(key.clone(), source.clone());
    refs.update_quest(key, Some(source), project);
    Ok(())
}

fn revert_create_quest(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
) -> Result<(), EditError> {
    let removed = project
        .remove_quest(key)
        .ok_or_else(|| EditError::MissingRecord {
            table: "quests".to_owned(),
            key: key.clone(),
        })?;
    let _ = removed;
    refs.update_quest(key, None, project);
    Ok(())
}

fn apply_delete_quest(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
    lock_id: Option<u32>,
) -> Result<(), EditError> {
    project
        .remove_quest(key)
        .ok_or_else(|| EditError::MissingRecord {
            table: "quests".to_owned(),
            key: key.clone(),
        })?;
    project.set_quest_meta(key.clone(), None);
    refs.update_quest(key, None, project);
    if lock_id.is_some() && project.lock.remove("quests", key) {
        project.mark_lock_dirty();
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn revert_delete_quest(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
    source: &QuestSource,
    meta: &Option<QuestMeta>,
    index: usize,
    lock_id: Option<u32>,
) -> Result<(), EditError> {
    if let Some(id) = lock_id {
        project
            .lock
            .insert_if_missing("quests", key.clone(), id)
            .map_err(|error| EditError::InvalidValue {
                path: format!("quests/{key}"),
                reason: error.to_string(),
            })?;
        project.mark_lock_dirty();
    }
    project.insert_quest_at(key.clone(), index, source.clone());
    if let Some(meta) = meta {
        project.set_quest_meta(key.clone(), Some(meta.clone()));
    }
    refs.update_quest(key, Some(source), project);
    Ok(())
}

fn apply_set_quest_source(
    project: &mut Project,
    refs: &mut RefIndex,
    key: &Key,
    previous: &QuestSource,
    source: &QuestSource,
) -> Result<(), EditError> {
    project.insert_quest(key.clone(), source.clone());
    refs.update_quest(key, Some(source), project);
    if project.quest_meta.contains_key(key) && previous.dialect != source.dialect {
        project.mark_quest_meta_dirty(key);
    }
    Ok(())
}

fn apply_rename_quest_key(
    project: &mut Project,
    refs: &mut RefIndex,
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    let index = project
        .quests
        .get_index_of(old)
        .ok_or_else(|| EditError::MissingRecord {
            table: "quests".to_owned(),
            key: old.clone(),
        })?;
    let source = project
        .remove_quest(old)
        .ok_or_else(|| EditError::MissingRecord {
            table: "quests".to_owned(),
            key: old.clone(),
        })?;
    let meta = project.quest_meta.get(old).cloned();
    if meta.is_some() {
        project.set_quest_meta(old.clone(), None);
    }
    if project.lock.rename("quests", old, new) {
        project.mark_lock_dirty();
    }
    rewrite_references(project, refs, "quests", old, new)?;
    project.insert_quest_at(new.clone(), index, source.clone());
    refs.update_quest(old, None, project);
    refs.update_quest(new, Some(&source), project);
    if let Some(meta) = meta {
        project.set_quest_meta(new.clone(), Some(meta));
    }
    rewrite_manifest_order(project, old, new);
    Ok(())
}

fn revert_rename_quest_key(
    project: &mut Project,
    refs: &mut RefIndex,
    old: &Key,
    new: &Key,
) -> Result<(), EditError> {
    let index = project
        .quests
        .get_index_of(new)
        .ok_or_else(|| EditError::MissingRecord {
            table: "quests".to_owned(),
            key: new.clone(),
        })?;
    let source = project
        .remove_quest(new)
        .ok_or_else(|| EditError::MissingRecord {
            table: "quests".to_owned(),
            key: new.clone(),
        })?;
    let meta = project.quest_meta.get(new).cloned();
    if meta.is_some() {
        project.set_quest_meta(new.clone(), None);
    }
    if project.lock.rename("quests", new, old) {
        project.mark_lock_dirty();
    }
    rewrite_references(project, refs, "quests", new, old)?;
    project.insert_quest_at(old.clone(), index, source.clone());
    refs.update_quest(new, None, project);
    refs.update_quest(old, Some(&source), project);
    if let Some(meta) = meta {
        project.set_quest_meta(old.clone(), Some(meta));
    }
    rewrite_manifest_order(project, new, old);
    Ok(())
}

/// Errors from resolving paths, validating values and applying commands.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditError {
    #[error("schema edit failed: {0}")]
    Schema(String),
    #[error("invalid field path `{path}`: {reason}")]
    BadPath { path: String, reason: String },
    #[error("unknown table `{0}`")]
    UnknownTable(String),
    #[error("record `{table}/{key}` does not exist")]
    MissingRecord { table: String, key: Key },
    #[error("field `{field}` does not exist in `{table}`")]
    UnknownField { table: String, field: String },
    #[error("value `{path}` does not exist")]
    MissingPath { path: String },
    #[error("`{path}` is not a list")]
    NotAList { path: String },
    #[error("index {index} is out of range for a list of {len} item(s)")]
    IndexOutOfRange { index: usize, len: usize },
    #[error("invalid value at `{path}`: {reason}")]
    InvalidValue { path: String, reason: String },
    #[error("cannot rewrite {0} references yet")]
    UnsupportedReference(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Field(String),
    Index(usize),
}

fn parse_steps(path: &FieldPath) -> Result<Vec<Step>, EditError> {
    let source = path.as_str();
    if source.is_empty() {
        return Err(EditError::BadPath {
            path: source.to_owned(),
            reason: "path is empty".to_owned(),
        });
    }
    let bytes = source.as_bytes();
    let mut steps = Vec::new();
    let mut i = 0usize;
    let mut expect_field = true;
    while i < bytes.len() {
        if expect_field {
            let start = i;
            while i < bytes.len() && bytes[i] != b'.' && bytes[i] != b'[' {
                i += 1;
            }
            if i == start {
                return Err(EditError::BadPath {
                    path: source.to_owned(),
                    reason: format!("expected a field name at byte {i}"),
                });
            }
            steps.push(Step::Field(source[start..i].to_owned()));
            expect_field = false;
        } else if bytes[i] == b'[' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i == start || i >= bytes.len() || bytes[i] != b']' {
                return Err(EditError::BadPath {
                    path: source.to_owned(),
                    reason: format!("expected a list index at byte {start}"),
                });
            }
            let index = source[start..i]
                .parse::<usize>()
                .map_err(|_| EditError::BadPath {
                    path: source.to_owned(),
                    reason: format!("invalid list index `{}`", &source[start..i]),
                })?;
            steps.push(Step::Index(index));
            i += 1;
            expect_field = true;
            if i < bytes.len() {
                if bytes[i] == b'.' {
                    i += 1;
                    if i == bytes.len() {
                        return Err(EditError::BadPath {
                            path: source.to_owned(),
                            reason: "path ends with `.`".to_owned(),
                        });
                    }
                } else {
                    return Err(EditError::BadPath {
                        path: source.to_owned(),
                        reason: format!("unexpected byte at {i}"),
                    });
                }
            }
        } else if bytes[i] == b'.' {
            i += 1;
            if i == bytes.len() {
                return Err(EditError::BadPath {
                    path: source.to_owned(),
                    reason: "path ends with `.`".to_owned(),
                });
            }
            expect_field = true;
        } else {
            return Err(EditError::BadPath {
                path: source.to_owned(),
                reason: format!("unexpected byte at {i}"),
            });
        }
    }
    Ok(steps)
}

struct RefScope<'a> {
    record: &'a Record,
    fields: &'a [Field],
    field: &'a Field,
}

struct Resolved<'a> {
    schema: &'a Schema,
    ty: &'a FieldType,
    value: &'a Value,
    reference: Option<RefScope<'a>>,
    /// The field's primitive list element reference when the path names a list
    /// element with `of.ref`.
    element_reference: Option<&'a FieldRef>,
}

fn resolve_in_record<'a>(
    schema: &'a Schema,
    record: &'a Record,
    fields: &'a [Field],
    steps: &[Step],
) -> Result<Resolved<'a>, EditError> {
    let Some(Step::Field(name)) = steps.first() else {
        return Err(EditError::BadPath {
            path: format!("{}.", schema.table),
            reason: "expected a field name".to_owned(),
        });
    };
    let field = fields
        .iter()
        .find(|field| field.name == *name)
        .ok_or_else(|| EditError::UnknownField {
            table: schema.table.clone(),
            field: name.clone(),
        })?;
    let value = record
        .get(name)
        .ok_or_else(|| EditError::MissingPath { path: name.clone() })?;
    if steps.len() == 1 {
        return Ok(Resolved {
            schema,
            ty: &field.ty,
            value,
            reference: Some(RefScope {
                record,
                fields,
                field,
            }),
            element_reference: None,
        });
    }
    resolve_in_value(
        schema,
        &field.ty,
        value,
        &steps[1..],
        field.element_reference.as_ref(),
    )
}

fn resolve_in_value<'a>(
    schema: &'a Schema,
    ty: &'a FieldType,
    value: &'a Value,
    steps: &[Step],
    element_reference: Option<&'a FieldRef>,
) -> Result<Resolved<'a>, EditError> {
    if steps.is_empty() {
        return Ok(Resolved {
            schema,
            ty,
            value,
            reference: None,
            element_reference,
        });
    }
    match (ty, &steps[0]) {
        (FieldType::List { item, .. }, Step::Index(index)) => {
            let Value::List(items) = value else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            let element = items.get(*index).ok_or(EditError::IndexOutOfRange {
                index: *index,
                len: items.len(),
            })?;
            let element_reference = if matches!(item.as_ref(), FieldType::Int { .. }) {
                element_reference
            } else {
                None
            };
            resolve_in_value(schema, item, element, &steps[1..], element_reference)
        }
        (FieldType::Struct(subfields), Step::Field(_)) => {
            let Value::Struct(record) = value else {
                return Err(EditError::BadPath {
                    path: String::new(),
                    reason: "expected a struct value".to_owned(),
                });
            };
            resolve_in_record(schema, record, subfields, steps)
        }
        _ => Err(EditError::BadPath {
            path: String::new(),
            reason: "path does not match the field type".to_owned(),
        }),
    }
}

fn attached_root<'a, 'b>(
    project: &'a Project,
    target: &RecordRef,
    steps: &'b [Step],
) -> Option<(&'a Schema, &'a str, usize, &'b [Step])> {
    let Some(Step::Field(first)) = steps.first() else {
        return None;
    };
    let schema = project.schema(first)?;
    let attachment = schema.attach_to.as_ref()?;
    if attachment.table != target.table {
        return None;
    }
    let Some(Step::Index(index)) = steps.get(1) else {
        return None;
    };
    Some((schema, schema.table.as_str(), *index, &steps[2..]))
}

fn resolve_path<'a>(
    project: &'a Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Resolved<'a>, EditError> {
    resolve_path_with(project, target, path, None)
}

fn resolve_path_with<'a>(
    project: &'a Project,
    target: &RecordRef,
    path: &FieldPath,
    extra_attached: Option<(&str, &'a Record)>,
) -> Result<Resolved<'a>, EditError> {
    let steps = parse_steps(path)?;
    if let Some((schema, attached_table, index, rest)) = attached_root(project, target, &steps) {
        if rest.is_empty() {
            return Err(EditError::BadPath {
                path: path.to_string(),
                reason: "a path inside an attached table must name a field".to_owned(),
            });
        }
        let record = project
            .attached
            .get(attached_table)
            .and_then(|owners| owners.get(&target.key))
            .and_then(|records| records.get(index))
            .or_else(|| {
                extra_attached
                    .filter(|(table, _)| *table == attached_table && index == 0)
                    .map(|(_, record)| record)
            })
            .ok_or_else(|| EditError::MissingRecord {
                table: format!("{attached_table}[{index}]"),
                key: target.key.clone(),
            })?;
        return resolve_in_record(schema, record, &schema.fields, rest);
    }
    let schema = project
        .schema(&target.table)
        .ok_or_else(|| EditError::UnknownTable(target.table.clone()))?;
    let record = project
        .tables
        .get(&target.table)
        .and_then(|records| records.get(&target.key))
        .ok_or_else(|| EditError::MissingRecord {
            table: target.table.clone(),
            key: target.key.clone(),
        })?;
    resolve_in_record(schema, record, &schema.fields, &steps)
}

/// The schema type at a record field path, for the form engine.
pub struct TypeInfo<'a> {
    pub schema: &'a Schema,
    pub ty: &'a FieldType,
    pub reference: Option<&'a Field>,
}

/// Resolves the schema type at `path`.
pub fn type_at<'a>(
    project: &'a Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<TypeInfo<'a>, EditError> {
    let resolved = resolve_path(project, target, path)?;
    Ok(TypeInfo {
        schema: resolved.schema,
        ty: resolved.ty,
        reference: resolved.reference.map(|scope| scope.field),
    })
}

/// Reads a clone of the value at `path`.
pub fn value_at(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Value, EditError> {
    resolve_path(project, target, path).map(|resolved| resolved.value.clone())
}

/// The reference target table and current value of a reference field.
pub struct ReferenceInfo {
    /// The resolved target table, or `None` for a polymorphic reference whose
    /// discriminator maps to no table.
    pub table: Option<String>,
    pub value: Value,
    /// The field is the quest NPC behaviour id (D20): numbers with no quest
    /// record are free rule ids, not broken references.
    pub quest_behavior: bool,
}

/// Returns reference information when `path` names a reference field.
pub fn reference_info(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Option<ReferenceInfo>, EditError> {
    let resolved = resolve_path(project, target, path)?;
    if let Some(scope) = resolved.reference {
        if scope.field.reference.is_none() {
            return Ok(None);
        }
        let table = target_table(scope.field, scope.fields, resolved.schema, scope.record)
            .map(str::to_owned);
        let quest_behavior =
            crate::quest::is_quest_behavior(scope.field.roles_for(scope.record), table.as_deref());
        return Ok(Some(ReferenceInfo {
            table,
            value: resolved.value.clone(),
            quest_behavior,
        }));
    }
    let Some(element_reference) = resolved.element_reference else {
        return Ok(None);
    };
    let table = match element_reference {
        FieldRef::Table(table) => Some(table.clone()),
        FieldRef::Polymorphic { .. } => None,
    };
    Ok(Some(ReferenceInfo {
        table,
        value: resolved.value.clone(),
        quest_behavior: false,
    }))
}

/// Resolves the target table of a reference field in its containing record.
pub fn field_reference_table(
    field: &Field,
    scope_fields: &[Field],
    schema: &Schema,
    record: &Record,
) -> Option<String> {
    target_table(field, scope_fields, schema, record).map(str::to_owned)
}

/// Returns dependent polymorphic-reference field values that must change when the
/// discriminator field `path` is set to `new`, keeping reference values in the
/// canonical representation for the new target table (integer ids when the new
/// discriminator maps to no table, `Value::Ref` when it does).
pub fn polymorphic_dependent_changes(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
    new: &Value,
) -> Vec<(FieldPath, Value)> {
    let Some(record) = project
        .tables
        .get(&target.table)
        .and_then(|records| records.get(&target.key))
    else {
        return Vec::new();
    };
    polymorphic_dependent_changes_for(project, target, record, path, new)
}

/// [`polymorphic_dependent_changes`] evaluated against an in-memory record
/// snapshot (used by bulk edits that apply several field changes per record in
/// sequence without cloning the whole project for each step).
pub fn polymorphic_dependent_changes_for(
    project: &Project,
    target: &RecordRef,
    record: &Record,
    path: &FieldPath,
    new: &Value,
) -> Vec<(FieldPath, Value)> {
    let text = path.as_str();
    if text.contains('.') || text.contains('[') {
        return Vec::new();
    }
    let Some(schema) = project.schema(&target.table) else {
        return Vec::new();
    };
    let mut prospective = record.clone();
    prospective.insert(text.to_owned(), new.clone());
    let mut out = Vec::new();
    for field in &schema.fields {
        if field.name == text {
            continue;
        }
        let Some(FieldRef::Polymorphic { by, .. }) = &field.reference else {
            continue;
        };
        if by != text {
            continue;
        }
        let Some(current) = record.get(&field.name).cloned() else {
            continue;
        };
        let old_target = target_table(field, &schema.fields, schema, record);
        let new_target = target_table(field, &schema.fields, schema, &prospective);
        if old_target == new_target {
            continue;
        }
        let normalized = match new_target {
            Some(_) => match current.clone() {
                Value::Int(0) => Value::Ref(RefValue::None),
                Value::Int(number) => u32::try_from(number)
                    .map(|id| Value::Ref(RefValue::Dangling(id)))
                    .unwrap_or(Value::Int(number)),
                other => other,
            },
            None => match current.clone() {
                Value::Ref(RefValue::None) => Value::Int(0),
                Value::Ref(RefValue::Dangling(id)) => Value::Int(i64::from(id)),
                Value::Ref(RefValue::Key(key)) => old_target
                    .and_then(|table| project.lock.table(table).and_then(|lock| lock.id_of(&key)))
                    .map(|id| Value::Int(i64::from(id)))
                    .unwrap_or(Value::Int(0)),
                other => other,
            },
        };
        if normalized != current {
            out.push((FieldPath::new(field.name.clone()), normalized));
        }
    }
    out
}

/// Checks `value` against the schema type and reference metadata at `path`.
pub fn validate_value(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
    value: &Value,
) -> Result<(), EditError> {
    validate_value_with(project, target, path, value, None)
}

fn validate_value_with(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
    value: &Value,
    extra_attached: Option<(&str, &Record)>,
) -> Result<(), EditError> {
    let resolved = resolve_path_with(project, target, path, extra_attached)?;
    if let Some(scope) = resolved.reference
        && (scope.field.reference.is_some() || scope.field.element_reference.is_some())
    {
        return validate_field_value(resolved.schema, scope.field, value, path);
    }
    if resolved.element_reference.is_some() && matches!(resolved.ty, FieldType::Int { .. }) {
        return validate_reference_value(resolved.schema, resolved.ty, value, path.as_str());
    }
    validate_type(resolved.schema, resolved.ty, value, path)
}

fn validate_reference_value(
    schema: &Schema,
    ty: &FieldType,
    value: &Value,
    path: &str,
) -> Result<(), EditError> {
    match value {
        Value::Ref(RefValue::None) | Value::Ref(RefValue::Key(_)) => Ok(()),
        Value::Ref(RefValue::Dangling(id)) => {
            if let FieldType::Int { min, max } = ty {
                let (capacity_min, capacity_max) =
                    schema.int_storage_capacity(path).unwrap_or((*min, *max));
                let number = i64::from(*id);
                if number < capacity_min || number > capacity_max {
                    return Err(EditError::InvalidValue {
                        path: path.to_owned(),
                        reason: format!(
                            "reference id {number} is outside the encoding capacity \
                             {capacity_min}..={capacity_max}"
                        ),
                    });
                }
            }
            Ok(())
        }
        Value::Int(number) => {
            if let FieldType::Int { min, max } = ty {
                let (capacity_min, capacity_max) =
                    schema.int_storage_capacity(path).unwrap_or((*min, *max));
                if *number < capacity_min || *number > capacity_max {
                    return Err(EditError::InvalidValue {
                        path: path.to_owned(),
                        reason: format!(
                            "value {number} is outside the encoding capacity \
                             {capacity_min}..={capacity_max}"
                        ),
                    });
                }
            }
            Ok(())
        }
        _ => Err(EditError::InvalidValue {
            path: path.to_owned(),
            reason: "expected a reference".to_owned(),
        }),
    }
}

fn validate_type(
    schema: &Schema,
    ty: &FieldType,
    value: &Value,
    path: &FieldPath,
) -> Result<(), EditError> {
    match ty {
        FieldType::Int { min, max } => match value {
            Value::Int(number) => {
                let (capacity_min, capacity_max) = schema
                    .int_storage_capacity(path.as_str())
                    .unwrap_or((*min, *max));
                if *number < capacity_min || *number > capacity_max {
                    Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "value {number} is outside the encoding capacity \
                             {capacity_min}..={capacity_max}"
                        ),
                    })
                } else {
                    Ok(())
                }
            }
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected a whole number".to_owned(),
            }),
        },
        FieldType::String { max_length } => match value {
            Value::Str(text) => {
                if text.len() > *max_length as usize {
                    Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "text is {} bytes, over the maximum {max_length}",
                            text.len()
                        ),
                    })
                } else {
                    Ok(())
                }
            }
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected text".to_owned(),
            }),
        },
        FieldType::Bool => match value {
            Value::Bool(_) => Ok(()),
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected true or false".to_owned(),
            }),
        },
        FieldType::Enum { name } => match value {
            Value::Enum(variant) => {
                let known = schema
                    .enum_def(name)
                    .is_some_and(|definition| definition.value(variant).is_some());
                if known {
                    Ok(())
                } else {
                    Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!("`{variant}` is not a value of enum `{name}`"),
                    })
                }
            }
            Value::Int(number) => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: format!("unknown enum value {number} for `{name}`"),
            }),
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: format!("expected a value of enum `{name}`"),
            }),
        },
        FieldType::List {
            item,
            min_items,
            max_items,
        } => match value {
            Value::List(values) => {
                if values.len() < *min_items as usize || values.len() > *max_items as usize {
                    return Err(EditError::InvalidValue {
                        path: path.to_string(),
                        reason: format!(
                            "list has {} item(s), allowed {min_items}..={max_items}",
                            values.len()
                        ),
                    });
                }
                for (index, element) in values.iter().enumerate() {
                    let element_path = path.index(index);
                    validate_type(schema, item, element, &element_path)?;
                }
                Ok(())
            }
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected a list".to_owned(),
            }),
        },
        FieldType::Struct(fields) => match value {
            Value::Struct(record) => {
                for field in fields {
                    let Some(field_value) = record.get(&field.name) else {
                        return Err(EditError::InvalidValue {
                            path: path.to_string(),
                            reason: format!("missing field `{}`", field.name),
                        });
                    };
                    let field_path = path.field(&field.name);
                    validate_field_value(schema, field, field_value, &field_path)?;
                }
                Ok(())
            }
            _ => Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected a record".to_owned(),
            }),
        },
    }
}

fn validate_field_value(
    schema: &Schema,
    field: &Field,
    value: &Value,
    path: &FieldPath,
) -> Result<(), EditError> {
    if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
        return validate_reference_value(schema, &field.ty, value, path.as_str());
    }
    if let (
        FieldType::List {
            item,
            min_items,
            max_items,
        },
        Some(FieldRef::Table(_)),
    ) = (&field.ty, &field.element_reference)
        && matches!(item.as_ref(), FieldType::Int { .. })
    {
        let Value::List(values) = value else {
            return Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: "expected a list".to_owned(),
            });
        };
        if values.len() < *min_items as usize || values.len() > *max_items as usize {
            return Err(EditError::InvalidValue {
                path: path.to_string(),
                reason: format!(
                    "list has {} item(s), allowed {min_items}..={max_items}",
                    values.len()
                ),
            });
        }
        for (index, element) in values.iter().enumerate() {
            validate_reference_value(schema, item, element, path.index(index).as_str())?;
        }
        return Ok(());
    }
    validate_type(schema, &field.ty, value, path)
}

/// The default value for a bare field type, as used when inserting list rows.
pub fn default_value_for_type(schema: &Schema, ty: &FieldType) -> Value {
    crate::record::toml::type_default(ty, schema)
}

/// The default value of a new element of the list field at `path`.
pub fn default_list_item(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Result<Value, EditError> {
    let info = type_at(project, target, path)?;
    let FieldType::List { item, .. } = info.ty else {
        return Err(EditError::NotAList {
            path: path.to_string(),
        });
    };
    if info
        .reference
        .is_some_and(|field| field.element_reference.is_some())
        && matches!(item.as_ref(), FieldType::Int { .. })
    {
        return Ok(Value::Ref(RefValue::None));
    }
    Ok(default_value_for_type(info.schema, item))
}

enum Mutation<'a> {
    Set(&'a Value),
    Insert { index: usize, value: &'a Value },
    Remove { index: usize },
    Move { from: usize, to: usize },
}

enum Location {
    Record,
    Attached { table: String, record_index: usize },
}

fn locate_for_mutation(
    project: &Project,
    target: &RecordRef,
    steps: &[Step],
) -> Result<(Schema, Location, Vec<Step>), EditError> {
    let owner_schema = project
        .schema(&target.table)
        .ok_or_else(|| EditError::UnknownTable(target.table.clone()))?;
    if let Some((schema, attached_table, index, rest)) = attached_root(project, target, steps) {
        if rest.is_empty() {
            return Err(EditError::BadPath {
                path: String::new(),
                reason: "a path inside an attached table must name a field".to_owned(),
            });
        }
        let schema = schema.clone();
        let attached_table = attached_table.to_owned();
        let rest = rest.to_vec();
        return Ok((
            schema,
            Location::Attached {
                table: attached_table,
                record_index: index,
            },
            rest,
        ));
    }
    Ok((owner_schema.clone(), Location::Record, steps.to_vec()))
}

fn mutate(
    project: &mut Project,
    refs: &mut RefIndex,
    target: &RecordRef,
    path: &FieldPath,
    mutation: Mutation<'_>,
) -> Result<(), EditError> {
    let steps = parse_steps(path)?;
    let (schema, location, rest) = locate_for_mutation(project, target, &steps)?;
    match location {
        Location::Record => {
            let old = project
                .tables
                .get(&target.table)
                .and_then(|records| records.get(&target.key))
                .cloned()
                .ok_or_else(|| EditError::MissingRecord {
                    table: target.table.clone(),
                    key: target.key.clone(),
                })?;
            let mut new = old.clone();
            apply_mutation(&mut new, &schema, &rest, &mutation)?;
            project.insert_record(&target.table, target.key.clone(), new.clone());
            refs.update_record(&target.table, &target.key, Some(&old), Some(&new));
        }
        Location::Attached {
            table: attached_table,
            record_index,
        } => {
            let old_list = project
                .attached
                .get(&attached_table)
                .and_then(|owners| owners.get(&target.key))
                .cloned()
                .unwrap_or_default();
            if record_index >= old_list.len() {
                return Err(EditError::MissingRecord {
                    table: format!("{attached_table}[{record_index}]"),
                    key: target.key.clone(),
                });
            }
            let mut new_list = old_list.clone();
            apply_mutation(&mut new_list[record_index], &schema, &rest, &mutation)?;
            project.set_attached(&attached_table, &target.key, new_list.clone());
            refs.update_attached(&attached_table, &target.key, &old_list, &new_list);
        }
    }
    Ok(())
}

fn map_entity_fields(
    schema: &Schema,
    map_key: &Key,
    layer_key: &str,
) -> Result<Vec<Field>, EditError> {
    schema
        .entity_layer(layer_key)
        .map(|layer| layer.fields.clone())
        .ok_or_else(|| EditError::InvalidValue {
            path: format!("maps/{map_key}/{layer_key}"),
            reason: "unknown map entity layer".to_owned(),
        })
}

fn apply_mutation(
    record: &mut Record,
    schema: &Schema,
    steps: &[Step],
    mutation: &Mutation<'_>,
) -> Result<(), EditError> {
    apply_mutation_fields(record, &schema.fields, steps, mutation)
}

fn apply_mutation_fields(
    record: &mut Record,
    fields: &[Field],
    steps: &[Step],
    mutation: &Mutation<'_>,
) -> Result<(), EditError> {
    match mutation {
        Mutation::Set(value) => {
            let slot = record_value_mut(record, fields, steps)?;
            *slot = (*value).clone();
            Ok(())
        }
        Mutation::Insert { index, value } => {
            let slot = record_value_mut(record, fields, steps)?;
            let Value::List(items) = slot else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            if *index > items.len() {
                return Err(EditError::IndexOutOfRange {
                    index: *index,
                    len: items.len(),
                });
            }
            items.insert(*index, (*value).clone());
            Ok(())
        }
        Mutation::Remove { index } => {
            let slot = record_value_mut(record, fields, steps)?;
            let Value::List(items) = slot else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            if *index >= items.len() {
                return Err(EditError::IndexOutOfRange {
                    index: *index,
                    len: items.len(),
                });
            }
            items.remove(*index);
            Ok(())
        }
        Mutation::Move { from, to } => {
            let slot = record_value_mut(record, fields, steps)?;
            let Value::List(items) = slot else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            if *from >= items.len() {
                return Err(EditError::IndexOutOfRange {
                    index: *from,
                    len: items.len(),
                });
            }
            if *to >= items.len() {
                return Err(EditError::IndexOutOfRange {
                    index: *to,
                    len: items.len(),
                });
            }
            let value = items.remove(*from);
            items.insert(*to, value);
            Ok(())
        }
    }
}

fn record_value_mut<'a>(
    record: &'a mut Record,
    fields: &[Field],
    steps: &[Step],
) -> Result<&'a mut Value, EditError> {
    let Some(Step::Field(name)) = steps.first() else {
        return Err(EditError::BadPath {
            path: String::new(),
            reason: "expected a field name".to_owned(),
        });
    };
    let field = fields
        .iter()
        .find(|field| field.name == *name)
        .ok_or_else(|| EditError::UnknownField {
            table: String::new(),
            field: name.clone(),
        })?;
    let value = record
        .get_mut(name)
        .ok_or_else(|| EditError::MissingPath { path: name.clone() })?;
    value_mut(value, &field.ty, &steps[1..])
}

fn value_mut<'a>(
    value: &'a mut Value,
    ty: &FieldType,
    steps: &[Step],
) -> Result<&'a mut Value, EditError> {
    if steps.is_empty() {
        return Ok(value);
    }
    match (ty, &steps[0]) {
        (FieldType::List { item, .. }, Step::Index(index)) => {
            let Value::List(items) = value else {
                return Err(EditError::NotAList {
                    path: String::new(),
                });
            };
            let len = items.len();
            let element = items
                .get_mut(*index)
                .ok_or(EditError::IndexOutOfRange { index: *index, len })?;
            value_mut(element, item, &steps[1..])
        }
        (FieldType::Struct(subfields), Step::Field(name)) => {
            let Value::Struct(record) = value else {
                return Err(EditError::BadPath {
                    path: String::new(),
                    reason: "expected a struct value".to_owned(),
                });
            };
            let field = subfields
                .iter()
                .find(|field| field.name == *name)
                .ok_or_else(|| EditError::UnknownField {
                    table: String::new(),
                    field: name.clone(),
                })?;
            let inner = record
                .get_mut(name)
                .ok_or_else(|| EditError::MissingPath { path: name.clone() })?;
            value_mut(inner, &field.ty, &steps[1..])
        }
        _ => Err(EditError::BadPath {
            path: String::new(),
            reason: "path does not match the field type".to_owned(),
        }),
    }
}

/// A saved position in an [`UndoStack`], used to detect the dirty state of a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavePoint {
    cursor: usize,
    fingerprint: u64,
}

#[derive(Debug, Clone)]
struct Entry {
    id: u64,
    /// Global order across every undo stack in the process. Coalescing updates it
    /// to the newest edit's sequence.
    seq: u64,
    command: Command,
    coalesce: bool,
    applied: bool,
}

static NEXT_SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn next_sequence() -> u64 {
    NEXT_SEQUENCE.fetch_add(1, Ordering::Relaxed)
}

/// A per-document undo/redo history.
/// Which quest metadata field a `SetQuestMeta` command changes (0 title).
/// Kept as a field tag so future metadata fields join the coalescing rule.
fn bump_entry(entry: &mut Entry, next_id: &mut u64) {
    let id = *next_id;
    *next_id += 1;
    entry.id = id;
    entry.seq = next_sequence();
}

fn meta_changed_field(old: &Option<QuestMeta>, new: &Option<QuestMeta>) -> Option<u8> {
    let old = old.clone().unwrap_or_default();
    let new = new.clone().unwrap_or_default();
    (old.title != new.title).then_some(0)
}

/// The result of a selective undo/redo search: the command that changed the
/// project, if any, and the first guarded command that was skipped because a
/// newer edit replaced its value.
#[derive(Debug, Clone, Default)]
pub struct UndoOutcome {
    pub command: Option<(Command, u64)>,
    pub skipped: Option<Command>,
}

enum Coalesce {
    None,
    Merged,
    Popped,
}

fn coalesce_labeled(last: &mut Command, next: &Command) -> Coalesce {
    let (
        Command::WithLabel {
            label: last_label,
            command: last_inner,
        },
        Command::WithLabel {
            label: next_label,
            command: next_inner,
        },
    ) = (last, next)
    else {
        return Coalesce::None;
    };
    if last_label != next_label {
        return Coalesce::None;
    }
    let (
        Command::SetMapEntities {
            key: last_key,
            layer: last_layer,
            x: last_x,
            y: last_y,
            old: last_old,
            new: last_new,
        },
        Command::SetMapEntities {
            key: next_key,
            layer: next_layer,
            x: next_x,
            y: next_y,
            old: next_old,
            new: next_new,
        },
    ) = (last_inner.as_mut(), next_inner.as_ref())
    else {
        return Coalesce::None;
    };
    if last_key != next_key
        || last_layer != next_layer
        || last_x != next_x
        || last_y != next_y
        || *last_new != *next_old
    {
        return Coalesce::None;
    }
    if *last_old == *next_new {
        return Coalesce::Popped;
    }
    *last_new = next_new.clone();
    Coalesce::Merged
}

#[derive(Debug, Clone, Default)]
pub struct UndoStack {
    entries: Vec<Entry>,
    next_id: u64,
}

impl UndoStack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ends the current coalescing run, so the next continuous edit starts a
    /// new undo step (for example after moving to another cell or field).
    pub fn seal(&mut self) {
        if self.entries.iter().all(|entry| entry.applied)
            && let Some(last) = self.entries.last_mut()
        {
            last.coalesce = false;
        }
    }

    /// Pushes an applied command onto the history.
    ///
    /// With `coalesce` set, consecutive scalar [`Command::SetValue`] edits to
    /// the same field (where the new edit starts from the previous value) merge
    /// into one undo step, as a typing burst should.
    pub fn push(&mut self, mut command: Command, coalesce: bool) {
        // A new edit discards the redo branch.
        self.entries.retain(|entry| entry.applied);
        if coalesce {
            let schema_merged = if let Some(last) = self.entries.last_mut()
                && last.applied
                && last.coalesce
                && let (Command::Schema(last_schema), Command::Schema(next_schema)) =
                    (&mut last.command, &mut command)
            {
                next_schema.try_merge_text_edit(last_schema)
            } else {
                false
            };
            if schema_merged {
                if let Some(last) = self.entries.last_mut() {
                    last.command = command;
                    bump_entry(last, &mut self.next_id);
                }
                return;
            }
            let labeled = match self
                .entries
                .last_mut()
                .filter(|entry| entry.applied && entry.coalesce)
            {
                Some(last) => coalesce_labeled(&mut last.command, &command),
                None => Coalesce::None,
            };
            match labeled {
                Coalesce::Merged => {
                    if let Some(last) = self.entries.last_mut() {
                        bump_entry(last, &mut self.next_id);
                    }
                    return;
                }
                Coalesce::Popped => {
                    self.entries.pop();
                    return;
                }
                Coalesce::None => {}
            }
        }
        if coalesce && self.try_coalesce(&command) {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push(Entry {
            id,
            seq: next_sequence(),
            command,
            coalesce,
            applied: true,
        });
    }

    fn try_coalesce(&mut self, command: &Command) -> bool {
        let Some(last) = self.entries.last_mut() else {
            return false;
        };
        if !last.applied || !last.coalesce {
            return false;
        }
        if let (
            Command::SetFormula {
                field: last_field,
                old: last_old,
                new: last_new,
            },
            Command::SetFormula { field, old, new },
        ) = (&mut last.command, command)
        {
            if last_field != field || last_new != old {
                return false;
            }
            if last_old == new {
                self.entries.pop();
                return true;
            }
            *last_new = new.clone();
            bump_entry(last, &mut self.next_id);
            return true;
        }
        if let (
            Command::SetClientTables {
                before: last_before,
                after: last_after,
            },
            Command::SetClientTables { before, after },
        ) = (&mut last.command, command)
        {
            if last_after != before {
                return false;
            }
            if last_before == after {
                self.entries.pop();
                return true;
            }
            *last_after = after.clone();
            bump_entry(last, &mut self.next_id);
            return true;
        }
        if let (
            Command::SetClientFile {
                path: last_path,
                before: last_before,
                after: last_after,
            },
            Command::SetClientFile {
                path,
                before: next_before,
                after: next_after,
            },
        ) = (&mut last.command, command)
        {
            if last_path != path || last_after.as_ref() != next_before.as_ref() {
                return false;
            }
            if last_before.as_ref() == next_after.as_ref() {
                self.entries.pop();
                return true;
            }
            *last_after = next_after.clone();
            bump_entry(last, &mut self.next_id);
            return true;
        }
        if let (
            Command::SetMapHeader {
                map: last_map,
                path: last_path,
                old: last_old,
                new: last_new,
            },
            Command::SetMapHeader {
                map,
                path,
                old: next_old,
                new: next_new,
            },
        ) = (&mut last.command, command)
        {
            if last_map != map
                || last_path != path
                || !is_scalar(last_new)
                || !is_scalar(next_new)
                || last_new != next_old
            {
                return false;
            }
            if last_old == next_new {
                self.entries.pop();
                return true;
            }
            *last_new = next_new.clone();
            bump_entry(last, &mut self.next_id);
            return true;
        }
        if let (
            Command::SetQuestMeta {
                key: last_key,
                old: last_old,
                new: last_new,
            },
            Command::SetQuestMeta {
                key,
                old: next_old,
                new: next_new,
            },
        ) = (&mut last.command, command)
        {
            if last_key != key
                || last_new != next_old
                || meta_changed_field(last_old, last_new) != meta_changed_field(next_old, next_new)
            {
                return false;
            }
            if last_old == next_new {
                self.entries.pop();
                return true;
            }
            *last_new = next_new.clone();
            bump_entry(last, &mut self.next_id);
            return true;
        }
        let (
            Command::SetValue {
                target: last_target,
                path: last_path,
                old: last_old,
                new: last_new,
            },
            Command::SetValue {
                target,
                path,
                old: next_old,
                new: next_new,
            },
        ) = (&mut last.command, command)
        else {
            return false;
        };
        if last_target != target
            || last_path != path
            || !is_scalar(last_new)
            || !is_scalar(next_new)
            || last_new != next_old
        {
            return false;
        }
        if last_old == next_new {
            self.entries.pop();
            return true;
        }
        *last_new = next_new.clone();
        bump_entry(last, &mut self.next_id);
        true
    }

    pub fn can_undo(&self) -> bool {
        self.entries.iter().any(|entry| entry.applied)
    }

    pub fn can_redo(&self) -> bool {
        self.entries.iter().any(|entry| !entry.applied)
    }

    /// The command that [`Self::undo`] would revert, if any.
    pub fn undo_command(&self) -> Option<&Command> {
        self.entries
            .iter()
            .filter(|entry| entry.applied)
            .max_by_key(|entry| entry.seq)
            .map(|entry| &entry.command)
    }

    /// The command that [`Self::redo`] would reapply, if any.
    pub fn redo_command(&self) -> Option<&Command> {
        self.entries
            .iter()
            .filter(|entry| !entry.applied)
            .min_by_key(|entry| entry.seq)
            .map(|entry| &entry.command)
    }

    /// The newest applied command matching `predicate`, with its global sequence.
    pub fn undo_candidate_matching<F>(&self, predicate: F) -> Option<(&Command, u64)>
    where
        F: Fn(&Command) -> bool,
    {
        self.entries
            .iter()
            .filter(|entry| entry.applied && predicate(&entry.command))
            .max_by_key(|entry| entry.seq)
            .map(|entry| (&entry.command, entry.seq))
    }

    /// The oldest undone command matching `predicate` (the next redo), with its
    /// global sequence.
    pub fn redo_candidate_matching<F>(&self, predicate: F) -> Option<(&Command, u64)>
    where
        F: Fn(&Command) -> bool,
    {
        self.entries
            .iter()
            .filter(|entry| !entry.applied && predicate(&entry.command))
            .min_by_key(|entry| entry.seq)
            .map(|entry| (&entry.command, entry.seq))
    }

    /// Reverts the most recent command. Returns whether an undo changed anything.
    pub fn undo(&mut self, project: &mut Project, refs: &mut RefIndex) -> Result<bool, EditError> {
        self.undo_matching(project, refs, |_| true)
            .map(|outcome| outcome.command.is_some())
    }

    /// Reverts the most recent command and removes it from the history, as if
    /// it had never been recorded (used to take back a click that turned out
    /// to be the first half of a double-click). Returns whether a command was
    /// reverted.
    pub fn undo_and_drop(
        &mut self,
        project: &mut Project,
        refs: &mut RefIndex,
    ) -> Result<bool, EditError> {
        let Some(index) = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.applied)
            .max_by_key(|(_, entry)| entry.seq)
            .map(|(index, _)| index)
        else {
            return Ok(false);
        };
        self.entries[index].command.revert(project, refs)?;
        self.entries.remove(index);
        project.recompute_dirty();
        Ok(true)
    }

    /// Reapplies the next reverted command. Returns whether a redo changed anything.
    pub fn redo(&mut self, project: &mut Project, refs: &mut RefIndex) -> Result<bool, EditError> {
        self.redo_matching(project, refs, |_| true)
            .map(|outcome| outcome.command.is_some())
    }

    /// Reverts the newest applied command matching `predicate`, leaving newer
    /// applied commands for other documents in place. A guarded command whose
    /// value was replaced by a newer edit is consumed and the search continues
    /// with the next matching command; `skipped` keeps the first such command for
    /// a "changed again later" status message.
    pub fn undo_matching<F>(
        &mut self,
        project: &mut Project,
        refs: &mut RefIndex,
        predicate: F,
    ) -> Result<UndoOutcome, EditError>
    where
        F: Fn(&Command) -> bool,
    {
        let mut skipped = None;
        loop {
            let Some((index, seq)) = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.applied && predicate(&entry.command))
                .max_by_key(|(_, entry)| entry.seq)
                .map(|(index, entry)| (index, entry.seq))
            else {
                return Ok(UndoOutcome {
                    command: None,
                    skipped,
                });
            };
            let command = self.entries[index].command.clone();
            let changed = command.revert_guarded(project, refs)?;
            self.entries[index].applied = false;
            project.recompute_dirty();
            if changed {
                return Ok(UndoOutcome {
                    command: Some((command, seq)),
                    skipped,
                });
            }
            if skipped.is_none() {
                skipped = Some(command);
            }
        }
    }

    /// Reapplies the next undone command matching `predicate`, skipping guarded
    /// entries whose old value was replaced by a newer edit.
    pub fn redo_matching<F>(
        &mut self,
        project: &mut Project,
        refs: &mut RefIndex,
        predicate: F,
    ) -> Result<UndoOutcome, EditError>
    where
        F: Fn(&Command) -> bool,
    {
        let mut skipped = None;
        loop {
            let Some((index, seq)) = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, entry)| !entry.applied && predicate(&entry.command))
                .min_by_key(|(_, entry)| entry.seq)
                .map(|(index, entry)| (index, entry.seq))
            else {
                return Ok(UndoOutcome {
                    command: None,
                    skipped,
                });
            };
            let command = self.entries[index].command.clone();
            let changed = command.apply_guarded(project, refs)?;
            self.entries[index].applied = true;
            project.recompute_dirty();
            if changed {
                return Ok(UndoOutcome {
                    command: Some((command, seq)),
                    skipped,
                });
            }
            if skipped.is_none() {
                skipped = Some(command);
            }
        }
    }

    /// Sequence number of the newest applied command, if any.
    pub fn latest_applied_seq(&self) -> Option<u64> {
        self.entries
            .iter()
            .filter(|entry| entry.applied)
            .max_by_key(|entry| entry.seq)
            .map(|entry| entry.seq)
    }

    /// The number of undoable commands currently applied.
    pub fn cursor(&self) -> usize {
        self.entries.iter().filter(|entry| entry.applied).count()
    }

    /// The total number of entries including redoable ones.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Captures the current position as a save point.
    pub fn save_point(&self) -> SavePoint {
        SavePoint {
            cursor: self.cursor(),
            fingerprint: self.fingerprint(),
        }
    }

    /// Whether the current state is the same history state as `point`.
    pub fn is_clean_at(&self, point: SavePoint) -> bool {
        self.cursor() == point.cursor && self.fingerprint() == point.fingerprint
    }

    fn fingerprint(&self) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for entry in self.entries.iter().filter(|entry| entry.applied) {
            hash ^= entry.id;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    /// Rewrites record targets and stored reference values in this stack after
    /// `table/old` was renamed to `table/new` (or back).
    pub fn remap_record(&mut self, project: Option<&Project>, table: &str, old: &Key, new: &Key) {
        let mut state = RemapState::default();
        if project.is_some() {
            for entry in &self.entries {
                state.seed_command(&entry.command);
            }
        }
        for entry in &mut self.entries {
            remap_command_record(&mut entry.command, project, table, old, new, &mut state);
        }
    }

    fn drop_matching(
        &mut self,
        predicate: impl Fn(&Command) -> bool,
        save_point: &mut SavePoint,
        save_cursor: &mut usize,
    ) -> usize {
        let old_save = *save_cursor;
        let mut kept = Vec::with_capacity(self.entries.len());
        let mut removed = 0usize;
        let mut applied_seen = 0usize;
        let mut before_save = 0usize;
        for entry in self.entries.drain(..) {
            if predicate(&entry.command) {
                removed += 1;
                if entry.applied {
                    if applied_seen < old_save {
                        before_save += 1;
                    }
                    applied_seen += 1;
                }
            } else {
                if entry.applied {
                    applied_seen += 1;
                }
                kept.push(entry);
            }
        }
        self.entries = kept;
        if removed == 0 {
            return 0;
        }
        if before_save > 0 {
            *save_cursor = old_save.saturating_sub(before_save);
            *save_point = SavePoint {
                cursor: usize::MAX,
                fingerprint: 0,
            };
        }
        removed
    }

    /// Drops history entries targeting a deleted record, adjusting the cursor
    /// and saved position. Returns the number of entries dropped.
    pub fn drop_record(
        &mut self,
        table: &str,
        key: &Key,
        save_point: &mut SavePoint,
        save_cursor: &mut usize,
    ) -> usize {
        self.drop_matching(
            |command| command_targets_record(command, table, key),
            save_point,
            save_cursor,
        )
    }

    /// Drops history entries changing one quest's metadata after a reload.
    pub fn drop_quest_meta(
        &mut self,
        key: &Key,
        save_point: &mut SavePoint,
        save_cursor: &mut usize,
    ) -> usize {
        self.drop_matching(
            |command| command_targets_quest_meta(command, key),
            save_point,
            save_cursor,
        )
    }

    /// Drops history entries targeting fields whose dotted schema path starts
    /// with one of `prefixes` in `table`. Used when a schema edit changes the
    /// affected fields and open record editors are rebuilt.
    pub fn drop_schema_fields(
        &mut self,
        table: &str,
        prefixes: &[Vec<String>],
        save_point: &mut SavePoint,
        save_cursor: &mut usize,
    ) -> usize {
        if prefixes.is_empty() {
            return 0;
        }
        self.drop_matching(
            |command| command_targets_schema_field(command, table, prefixes),
            save_point,
            save_cursor,
        )
    }
}

fn remap_value_refs(value: &mut Value, old: &Key, new: &Key) {
    match value {
        Value::Ref(RefValue::Key(key)) if key == old => *key = new.clone(),
        Value::List(items) => {
            for item in items {
                remap_value_refs(item, old, new);
            }
        }
        Value::Struct(record) => {
            for item in record.values_mut() {
                remap_value_refs(item, old, new);
            }
        }
        _ => {}
    }
}

/// Discriminator values implied by the undo history while it is walked in
/// chronological order. Only scalar changes are tracked; anything not touched
/// by the history falls back to the live project record.
#[derive(Default)]
struct RemapState {
    values: HashMap<(RecordRef, String), Value>,
}

impl RemapState {
    fn seed_command(&mut self, command: &Command) {
        match command {
            Command::SetValue {
                target, path, old, ..
            } => {
                let key = (target.clone(), path.as_str().to_owned());
                self.values.entry(key).or_insert_with(|| old.clone());
            }
            Command::Composite(commands) | Command::LinkNumbers { changes: commands } => {
                for command in commands {
                    self.seed_command(command);
                }
            }
            Command::WithLabel { command, .. } | Command::WithCreatedAttached { command, .. } => {
                self.seed_command(command)
            }
            _ => {}
        }
    }

    fn get(&self, target: &RecordRef, path: &str) -> Option<&Value> {
        self.values.get(&(target.clone(), path.to_owned()))
    }

    fn set(&mut self, target: &RecordRef, path: &str, value: Value) {
        self.values.insert((target.clone(), path.to_owned()), value);
    }
}

fn sibling_field_path(path: &str, sibling: &str) -> String {
    match path.rsplit_once('.') {
        Some((prefix, _)) => format!("{prefix}.{sibling}"),
        None => sibling.to_owned(),
    }
}

fn table_has_key(project: &Project, table: &str, key: &Key) -> bool {
    match table {
        "maps" => project.map_documents.contains_key(key),
        "quests" => project.quests.contains_key(key),
        _ => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
    }
}

fn discriminator_value_at(
    project: &Project,
    target: &RecordRef,
    path: &str,
    by: &str,
    state: &RemapState,
) -> Option<Value> {
    let disc_path = sibling_field_path(path, by);
    if let Some(value) = state.get(target, &disc_path) {
        return Some(value.clone());
    }
    value_at(project, target, &FieldPath::new(disc_path)).ok()
}

#[allow(clippy::too_many_arguments)]
fn polymorphic_table_matches(
    project: &Project,
    target: &RecordRef,
    path: &str,
    by: &str,
    map: &indexmap::IndexMap<String, String>,
    table: &str,
    old: &Key,
    state: &RemapState,
) -> bool {
    let disc_path = sibling_field_path(path, by);
    let variant = match discriminator_value_at(project, target, path, by, state) {
        Some(Value::Enum(variant)) => Some(variant),
        Some(Value::Int(number)) => type_at(project, target, &FieldPath::new(&disc_path))
            .ok()
            .and_then(|info| match info.ty {
                FieldType::Enum { name } => project
                    .schema(&target.table)
                    .and_then(|schema| schema.enum_def(name))
                    .and_then(|definition| definition.variant(number))
                    .map(str::to_owned),
                _ => None,
            }),
        _ => None,
    };
    if let Some(variant) = variant {
        return map.get(&variant).is_some_and(|mapped| mapped == table);
    }
    // Unknown discriminator: leave the value alone if the old key also names a
    // record in another table this polymorphic reference can point at.
    let other_has_old = map
        .values()
        .any(|candidate| candidate != table && table_has_key(project, candidate, old));
    if other_has_old {
        false
    } else {
        map.values().any(|mapped| mapped == table)
    }
}

fn command_path_refers_to_table(
    project: Option<&Project>,
    target: &RecordRef,
    path: &FieldPath,
    table: &str,
    old: &Key,
    state: &RemapState,
) -> bool {
    let Some(project) = project else {
        return true;
    };
    if let Ok(type_info) = type_at(project, target, path)
        && let Some(field) = type_info.reference
    {
        match &field.reference {
            Some(FieldRef::Table(target_table)) => return target_table == table,
            Some(FieldRef::Polymorphic { by, map }) => {
                return polymorphic_table_matches(
                    project,
                    target,
                    path.as_str(),
                    by,
                    map,
                    table,
                    old,
                    state,
                );
            }
            None => {}
        }
    }
    if let Ok(Some(info)) = reference_info(project, target, path) {
        return info.table.as_deref() == Some(table);
    }
    false
}

fn remap_command_record(
    command: &mut Command,
    project: Option<&Project>,
    table: &str,
    old: &Key,
    new: &Key,
    state: &mut RemapState,
) {
    let remap = |target: &mut RecordRef| {
        if target.table == table && target.key == *old {
            target.key = new.clone();
        }
    };
    let remap_map = |map: &mut Key| {
        if table == "maps" && *map == *old {
            *map = new.clone();
        }
    };
    match command {
        Command::SetValue {
            target,
            path,
            old: old_value,
            new: new_value,
        } => {
            let state_target = target.clone();
            let is_ref =
                command_path_refers_to_table(project, &state_target, path, table, old, state);
            remap(target);
            if is_ref {
                remap_value_refs(old_value, old, new);
                remap_value_refs(new_value, old, new);
            }
            state.set(&state_target, path.as_str(), new_value.clone());
        }
        Command::InsertListItem {
            target,
            path,
            value,
            ..
        }
        | Command::RemoveListItem {
            target,
            path,
            value,
            ..
        } => {
            let state_target = target.clone();
            let is_ref =
                command_path_refers_to_table(project, &state_target, path, table, old, state);
            remap(target);
            if is_ref {
                remap_value_refs(value, old, new);
            }
        }
        Command::MoveListItem { target, .. } | Command::InsertAttachedRecord { target, .. } => {
            remap(target)
        }
        Command::WithCreatedAttached {
            target, command, ..
        } => {
            remap(target);
            remap_command_record(command, project, table, old, new, state);
        }
        Command::SetMapHeader { map, .. }
        | Command::SetMapEntity { map, .. }
        | Command::InsertMapEntity { map, .. }
        | Command::RemoveMapEntity { map, .. } => remap_map(map),
        Command::Composite(commands) | Command::LinkNumbers { changes: commands } => {
            for command in commands {
                remap_command_record(command, project, table, old, new, state);
            }
        }
        Command::WithLabel { command, .. } => {
            remap_command_record(command, project, table, old, new, state);
        }
        _ => {}
    }
}

fn command_targets_quest_meta(command: &Command, key: &Key) -> bool {
    match command {
        Command::SetQuestMeta { key: target, .. } => target == key,
        Command::Composite(commands) | Command::LinkNumbers { changes: commands } => commands
            .iter()
            .any(|command| command_targets_quest_meta(command, key)),
        _ => false,
    }
}

fn command_targets_record(command: &Command, table: &str, key: &Key) -> bool {
    match command {
        Command::SetValue { target, .. }
        | Command::InsertListItem { target, .. }
        | Command::RemoveListItem { target, .. }
        | Command::MoveListItem { target, .. }
        | Command::InsertAttachedRecord { target, .. }
        | Command::WithCreatedAttached { target, .. } => {
            target.table == table && target.key == *key
        }
        Command::SetMapHeader { map, .. }
        | Command::SetMapEntity { map, .. }
        | Command::InsertMapEntity { map, .. }
        | Command::RemoveMapEntity { map, .. } => table == "maps" && *map == *key,
        Command::Composite(commands) | Command::LinkNumbers { changes: commands } => commands
            .iter()
            .any(|command| command_targets_record(command, table, key)),
        _ => false,
    }
}

fn path_segments(path: &str) -> Vec<&str> {
    path.split('.')
        .filter_map(|part| {
            let name = part.split('[').next().unwrap_or(part);
            (!name.is_empty()).then_some(name)
        })
        .collect()
}

fn path_has_prefix(path: &str, prefix: &[String]) -> bool {
    let segments = path_segments(path);
    segments.len() >= prefix.len()
        && segments
            .iter()
            .zip(prefix.iter())
            .all(|(segment, expected)| *segment == expected.as_str())
}

fn command_targets_schema_field(command: &Command, table: &str, prefixes: &[Vec<String>]) -> bool {
    match command {
        Command::SetValue { target, path, .. }
        | Command::InsertListItem { target, path, .. }
        | Command::RemoveListItem { target, path, .. }
        | Command::MoveListItem { target, path, .. } => {
            target.table == table
                && prefixes
                    .iter()
                    .any(|prefix| path_has_prefix(path.as_str(), prefix))
        }
        Command::WithCreatedAttached {
            target, command, ..
        } => target.table == table || command_targets_schema_field(command, table, prefixes),
        Command::SetMapHeader { path, .. } => {
            table == "maps"
                && prefixes
                    .iter()
                    .any(|prefix| path_has_prefix(path.as_str(), prefix))
        }
        Command::SetMapEntity { path, .. } => {
            table == "maps"
                && prefixes
                    .iter()
                    .any(|prefix| path_has_prefix(path.as_str(), prefix))
        }
        Command::InsertMapEntity { .. } | Command::RemoveMapEntity { .. } => table == "maps",
        Command::Composite(commands) | Command::LinkNumbers { changes: commands } => commands
            .iter()
            .any(|command| command_targets_schema_field(command, table, prefixes)),
        _ => false,
    }
}

fn is_scalar(value: &Value) -> bool {
    matches!(
        value,
        Value::Int(_) | Value::Str(_) | Value::Bool(_) | Value::Enum(_) | Value::Ref(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::blank_record;

    fn key(name: &str) -> Key {
        Key::new(name).unwrap()
    }

    fn record_with(schema: &Schema, fields: &[(&str, Value)]) -> Record {
        let mut record = blank_record(schema);
        for (name, value) in fields {
            record.insert((*name).to_owned(), value.clone());
        }
        record
    }

    fn setup() -> (Project, RefIndex, RecordRef, RecordRef) {
        let mut project = Project::from_preset("0.3.x", "Edit").unwrap();
        let items_schema = project.schema("items").unwrap().clone();
        let npcs_schema = project.schema("npcs").unwrap().clone();
        let drops_schema = project.schema("drops").unwrap().clone();

        for index in 0..3 {
            let name = format!("item_{index}");
            let item_key = key(&name);
            let record = record_with(
                &items_schema,
                &[
                    ("name", Value::Str(format!("Item {index}"))),
                    ("type", Value::Enum("Weapon".into())),
                ],
            );
            project.insert_record("items", item_key, record);
        }

        let npc_key = key("npc");
        let npc_record = record_with(
            &npcs_schema,
            &[
                ("name", Value::Str("Test NPC".into())),
                ("hp", Value::Int(100)),
                ("type", Value::Enum("Shop".into())),
                ("behavior_id", Value::Ref(RefValue::Key(key("item_0")))),
            ],
        );
        project.insert_record("npcs", npc_key.clone(), npc_record);

        let mut drop_record = blank_record(&drops_schema);
        drop_record.insert(
            "npc_id".to_owned(),
            Value::Ref(RefValue::Key(npc_key.clone())),
        );
        let mut row = Record::new();
        row.insert(
            "item_id".to_owned(),
            Value::Ref(RefValue::Key(key("item_0"))),
        );
        row.insert("min_amount".to_owned(), Value::Int(1));
        row.insert("max_amount".to_owned(), Value::Int(2));
        row.insert("rate".to_owned(), Value::Int(100));
        let mut row2 = row.clone();
        row2.insert(
            "item_id".to_owned(),
            Value::Ref(RefValue::Key(key("item_1"))),
        );
        drop_record.insert(
            "drops".to_owned(),
            Value::List(vec![Value::Struct(row), Value::Struct(row2)]),
        );
        project.set_attached("drops", &npc_key, vec![drop_record]);

        let refs = RefIndex::build(&project);
        let target = RecordRef::new("npcs", npc_key);
        let item_target = RecordRef::new("items", key("item_0"));
        (project, refs, target, item_target)
    }

    fn assert_index_consistent(project: &Project, refs: &RefIndex) {
        assert_eq!(refs, &RefIndex::build(project));
    }

    #[test]
    fn set_value_normal_and_attached_apply_revert_and_update_index() {
        let (mut project, mut refs, npc, _item) = setup();
        let old_hp = value_at(&project, &npc, &FieldPath::new("hp")).unwrap();
        let cmd = Command::SetValue {
            target: npc.clone(),
            path: FieldPath::new("hp"),
            old: old_hp,
            new: Value::Int(250),
        };
        cmd.validate(&project).unwrap();
        cmd.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            Value::Int(250)
        );
        assert!(project.is_dirty());
        assert_index_consistent(&project, &refs);
        cmd.revert(&mut project, &mut refs).unwrap();
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            Value::Int(100)
        );
        assert_index_consistent(&project, &refs);

        // Attached list cell edit updates the owning NPC's file and the index.
        let path = FieldPath::new("drops[0].drops[0].min_amount");
        let old = value_at(&project, &npc, &path).unwrap();
        let cmd = Command::SetValue {
            target: npc.clone(),
            path: path.clone(),
            old: old.clone(),
            new: Value::Int(7),
        };
        cmd.validate(&project).unwrap();
        cmd.apply(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), Value::Int(7));
        assert_index_consistent(&project, &refs);
        cmd.revert(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), old);
        assert_index_consistent(&project, &refs);

        // Changing a reference updates the reverse index.
        let ref_path = FieldPath::new("drops[0].drops[0].item_id");
        let old_ref = value_at(&project, &npc, &ref_path).unwrap();
        let cmd = Command::SetValue {
            target: npc.clone(),
            path: ref_path,
            old: old_ref,
            new: Value::Ref(RefValue::Key(key("item_2"))),
        };
        cmd.validate(&project).unwrap();
        cmd.apply(&mut project, &mut refs).unwrap();
        assert_eq!(refs.refs_to("items", &key("item_2")).len(), 1);
        assert_eq!(refs.refs_to("items", &key("item_0")).len(), 0);
        assert_index_consistent(&project, &refs);
        cmd.revert(&mut project, &mut refs).unwrap();
        assert_eq!(refs.refs_to("items", &key("item_2")).len(), 0);
        assert_eq!(refs.refs_to("items", &key("item_0")).len(), 1);
        assert_index_consistent(&project, &refs);
    }

    #[test]
    fn list_commands_apply_revert_and_validate_bounds() {
        let (mut project, mut refs, npc, _item) = setup();
        let path = FieldPath::new("drops[0].drops");
        let current = value_at(&project, &npc, &path).unwrap();
        let Value::List(items) = &current else {
            panic!("drops list");
        };
        assert_eq!(items.len(), 2);
        let new_row = default_list_item(&project, &npc, &path).unwrap();
        let insert = Command::InsertListItem {
            target: npc.clone(),
            path: path.clone(),
            index: 2,
            value: new_row.clone(),
        };
        insert.validate(&project).unwrap();
        insert.apply(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), {
            let mut expected = items.clone();
            expected.push(new_row);
            Value::List(expected)
        });
        insert.revert(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), current);

        let removed = items[1].clone();
        let remove = Command::RemoveListItem {
            target: npc.clone(),
            path: path.clone(),
            index: 1,
            value: removed.clone(),
        };
        remove.validate(&project).unwrap();
        remove.apply(&mut project, &mut refs).unwrap();
        let after = value_at(&project, &npc, &path).unwrap();
        assert!(matches!(&after, Value::List(v) if v.len() == 1));
        remove.revert(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), current);

        let move_cmd = Command::MoveListItem {
            target: npc.clone(),
            path: path.clone(),
            from: 0,
            to: 1,
        };
        move_cmd.validate(&project).unwrap();
        move_cmd.apply(&mut project, &mut refs).unwrap();
        let Value::List(moved) = value_at(&project, &npc, &path).unwrap() else {
            panic!("list");
        };
        assert_eq!(moved[0], items[1]);
        assert_eq!(moved[1], items[0]);
        assert_index_consistent(&project, &refs);
        move_cmd.revert(&mut project, &mut refs).unwrap();
        assert_eq!(value_at(&project, &npc, &path).unwrap(), current);
        assert_index_consistent(&project, &refs);

        let bad = Command::InsertListItem {
            target: npc.clone(),
            path: path.clone(),
            index: 0,
            value: Value::Int(1),
        };
        assert!(bad.validate(&project).is_err());
        let bad_index = Command::RemoveListItem {
            target: npc.clone(),
            path: path.clone(),
            index: 9,
            value: Value::Int(1),
        };
        assert!(bad_index.validate(&project).is_err());
    }

    #[test]
    fn composite_applies_and_reverts_in_reverse() {
        let (mut project, mut refs, npc, _item) = setup();
        let old_hp = value_at(&project, &npc, &FieldPath::new("hp")).unwrap();
        let drop_path = FieldPath::new("drops[0].drops[0].min_amount");
        let old_min = value_at(&project, &npc, &drop_path).unwrap();
        let command = Command::Composite(vec![
            Command::SetValue {
                target: npc.clone(),
                path: FieldPath::new("hp"),
                old: old_hp.clone(),
                new: Value::Int(300),
            },
            Command::SetValue {
                target: npc.clone(),
                path: drop_path.clone(),
                old: old_min.clone(),
                new: Value::Int(5),
            },
        ]);
        command.validate(&project).unwrap();
        command.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            Value::Int(300)
        );
        assert_eq!(value_at(&project, &npc, &drop_path).unwrap(), Value::Int(5));
        command.revert(&mut project, &mut refs).unwrap();
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            old_hp
        );
        assert_eq!(value_at(&project, &npc, &drop_path).unwrap(), old_min);
        assert_index_consistent(&project, &refs);
    }

    #[test]
    fn validation_reports_bounds_length_enum_and_list_size() {
        let (project, _refs, npc, item) = setup();
        let err =
            validate_value(&project, &npc, &FieldPath::new("hp"), &Value::Int(-1)).unwrap_err();
        assert!(err.to_string().contains("outside"), "{err}");
        let err = validate_value(
            &project,
            &npc,
            &FieldPath::new("name"),
            &Value::Str("x".repeat(253)),
        )
        .unwrap_err();
        assert!(err.to_string().contains("maximum 252"), "{err}");
        let err = validate_value(
            &project,
            &npc,
            &FieldPath::new("type"),
            &Value::Enum("NoSuchType".into()),
        )
        .unwrap_err();
        assert!(err.to_string().contains("not a value of enum"), "{err}");
        let list = FieldPath::new("drops[0].drops");
        let full = Command::InsertListItem {
            target: npc.clone(),
            path: list,
            index: 0,
            value: Value::Struct(Record::new()),
        };
        // The item value is wrong, which also reports a readable reason.
        assert!(full.validate(&project).is_err());
        // A string field max_length is checked on the item field too.
        let err = validate_value(
            &project,
            &item,
            &FieldPath::new("name"),
            &Value::Str("x".repeat(253)),
        )
        .unwrap_err();
        assert!(err.to_string().contains("maximum 252"), "{err}");
    }

    #[test]
    fn list_size_validation_on_min_max_items() {
        let mut project = Project::from_preset("0.3.x", "List").unwrap();
        let schema = project.schema("skill_masters").unwrap().clone();
        assert!(schema.id_field().is_some());
        let target = RecordRef::new("skill_masters", key("trainer"));
        let record = blank_record(&schema);
        project.insert_record("skill_masters", target.key.clone(), record);
        let mut refs = RefIndex::build(&project);
        let skills = FieldPath::new("skills");
        let skill_row = default_list_item(&project, &target, &skills).unwrap();
        let insert_skill = Command::InsertListItem {
            target: target.clone(),
            path: skills,
            index: 0,
            value: skill_row,
        };
        insert_skill.validate(&project).unwrap();
        insert_skill.apply(&mut project, &mut refs).unwrap();
        let path = FieldPath::new("skills[0].skill_requirements");
        let Value::List(items) = value_at(&project, &target, &path).unwrap() else {
            panic!("list");
        };
        assert_eq!(items.len(), 4);
        let remove = Command::RemoveListItem {
            target: target.clone(),
            path: path.clone(),
            index: 0,
            value: items[0].clone(),
        };
        let err = remove.validate(&project).unwrap_err();
        assert!(err.to_string().contains("at least 4"), "{err}");
        // The list has max_items = 4 too, so a direct insert is refused for size.
        let insert = Command::InsertListItem {
            target: target.clone(),
            path: path.clone(),
            index: 4,
            value: Value::Int(1),
        };
        let err = insert.validate(&project).unwrap_err();
        assert!(err.to_string().contains("maximum of 4"), "{err}");
        assert_index_consistent(&project, &refs);
    }

    #[test]
    fn undo_redo_coalescing_and_save_points() {
        let (mut project, mut refs, npc, _item) = setup();
        let initial = project.clone();
        let mut stack = UndoStack::new();
        let saved = stack.save_point();
        assert!(stack.is_clean_at(saved));

        let mut old = value_at(&project, &npc, &FieldPath::new("name")).unwrap();
        for next in ["A", "AB", "ABC"] {
            let new = Value::Str(next.into());
            let cmd = Command::SetValue {
                target: npc.clone(),
                path: FieldPath::new("name"),
                old: old.clone(),
                new: new.clone(),
            };
            cmd.apply(&mut project, &mut refs).unwrap();
            stack.push(cmd, true);
            old = new;
        }
        assert_eq!(stack.len(), 1);
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("name")).unwrap(),
            Value::Str("ABC".into())
        );
        assert!(!stack.is_clean_at(saved));
        let after_typing = stack.save_point();

        assert!(stack.undo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.tables["npcs"][&npc.key],
            initial.tables["npcs"][&npc.key]
        );
        assert!(stack.is_clean_at(saved));
        assert!(stack.can_redo());
        assert!(stack.redo(&mut project, &mut refs).unwrap());
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("name")).unwrap(),
            Value::Str("ABC".into())
        );
        assert!(stack.is_clean_at(after_typing));

        // Non-coalesced scalar edits remain separate undo steps.
        let hp_old = Value::Int(100);
        let hp = Command::SetValue {
            target: npc.clone(),
            path: FieldPath::new("hp"),
            old: hp_old,
            new: Value::Int(101),
        };
        hp.apply(&mut project, &mut refs).unwrap();
        stack.push(hp, false);
        let hp2 = Command::SetValue {
            target: npc.clone(),
            path: FieldPath::new("hp"),
            old: Value::Int(101),
            new: Value::Int(102),
        };
        hp2.apply(&mut project, &mut refs).unwrap();
        stack.push(hp2, true);
        // Coalescing is off because the previous entry did not opt in.
        assert_eq!(stack.len(), 3);

        stack.undo(&mut project, &mut refs).unwrap();
        stack.undo(&mut project, &mut refs).unwrap();
        assert_eq!(stack.len(), 3);
        assert_eq!(
            value_at(&project, &npc, &FieldPath::new("hp")).unwrap(),
            Value::Int(100)
        );

        // Editing after an undo discards redo, and a save point at the
        // discarded branch is no longer clean.
        let branch = stack.save_point();
        stack.undo(&mut project, &mut refs).unwrap(); // undo name too
        assert!(!stack.is_clean_at(after_typing));
        let replacement = Command::SetValue {
            target: npc.clone(),
            path: FieldPath::new("hp"),
            old: Value::Int(100),
            new: Value::Int(7),
        };
        replacement.apply(&mut project, &mut refs).unwrap();
        stack.push(replacement, false);
        assert!(!stack.can_redo());
        assert!(!stack.is_clean_at(branch));
        assert_index_consistent(&project, &refs);
    }

    #[test]
    fn random_edit_undo_redo_keeps_index_in_sync() {
        let (mut project, refs, npc, _item) = setup();
        let mut refs = refs;
        let mut stack = UndoStack::new();
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |bound: usize| -> usize {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            ((state >> 33) as usize) % bound
        };
        let items = ["item_0", "item_1", "item_2"];
        let drop_path =
            |row: usize, field: &str| FieldPath::new(format!("drops[0].drops[{row}].{field}"));

        for _ in 0..200 {
            let list_path = FieldPath::new("drops[0].drops");
            let rows = match value_at(&project, &npc, &list_path).unwrap() {
                Value::List(rows) => rows.len(),
                _ => 0,
            };
            match next(6) {
                0 => {
                    if rows > 0 {
                        let path = drop_path(next(rows), "item_id");
                        let old = value_at(&project, &npc, &path).unwrap();
                        let new = Value::Ref(RefValue::Key(key(items[next(3)])));
                        let cmd = Command::SetValue {
                            target: npc.clone(),
                            path,
                            old,
                            new,
                        };
                        cmd.validate(&project).unwrap();
                        cmd.apply(&mut project, &mut refs).unwrap();
                        stack.push(cmd, false);
                    }
                }
                1 => {
                    if rows > 0 {
                        let path = drop_path(next(rows), "min_amount");
                        let old = value_at(&project, &npc, &path).unwrap();
                        let new = Value::Int(next(50) as i64);
                        let cmd = Command::SetValue {
                            target: npc.clone(),
                            path,
                            old,
                            new,
                        };
                        cmd.validate(&project).unwrap();
                        cmd.apply(&mut project, &mut refs).unwrap();
                        stack.push(cmd, false);
                    }
                }
                2 => {
                    let path = FieldPath::new("behavior_id");
                    let old = value_at(&project, &npc, &path).unwrap();
                    let new = if next(2) == 0 {
                        Value::Ref(RefValue::None)
                    } else {
                        Value::Ref(RefValue::Key(key(items[next(3)])))
                    };
                    let cmd = Command::SetValue {
                        target: npc.clone(),
                        path,
                        old,
                        new,
                    };
                    cmd.validate(&project).unwrap();
                    cmd.apply(&mut project, &mut refs).unwrap();
                    stack.push(cmd, false);
                }
                3 => {
                    let path = FieldPath::new("drops[0].drops");
                    let current = value_at(&project, &npc, &path).unwrap();
                    let len = match &current {
                        Value::List(items) => items.len(),
                        _ => 0,
                    };
                    if len > 0 {
                        let row = next(len);
                        let Value::List(items) = current else {
                            unreachable!()
                        };
                        let cmd = Command::RemoveListItem {
                            target: npc.clone(),
                            path,
                            index: row,
                            value: items[row].clone(),
                        };
                        if cmd.validate(&project).is_ok() {
                            cmd.apply(&mut project, &mut refs).unwrap();
                            stack.push(cmd, false);
                        }
                    }
                }
                4 => {
                    let path = FieldPath::new("drops[0].drops");
                    let new_item = default_list_item(&project, &npc, &path).unwrap();
                    let current = value_at(&project, &npc, &path).unwrap();
                    let len = match &current {
                        Value::List(items) => items.len(),
                        _ => 0,
                    };
                    let cmd = Command::InsertListItem {
                        target: npc.clone(),
                        path,
                        index: next(len + 1),
                        value: new_item,
                    };
                    if cmd.validate(&project).is_ok() {
                        cmd.apply(&mut project, &mut refs).unwrap();
                        stack.push(cmd, false);
                    }
                }
                _ => {
                    if stack.can_undo() {
                        stack.undo(&mut project, &mut refs).unwrap();
                    } else if stack.can_redo() {
                        stack.redo(&mut project, &mut refs).unwrap();
                    }
                }
            }
            assert_index_consistent(&project, &refs);
        }

        while stack.can_undo() {
            stack.undo(&mut project, &mut refs).unwrap();
            assert_index_consistent(&project, &refs);
        }
        while stack.can_redo() {
            stack.redo(&mut project, &mut refs).unwrap();
            assert_index_consistent(&project, &refs);
        }
    }
    fn changed_paths(
        before: &std::collections::BTreeMap<String, Vec<u8>>,
        after: &std::collections::BTreeMap<String, Vec<u8>>,
    ) -> Vec<String> {
        let mut paths: Vec<String> = before
            .keys()
            .chain(after.keys())
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|path| before.get(path) != after.get(path))
            .collect();
        paths.sort();
        paths
    }

    fn crud_project() -> Project {
        let mut project = Project::from_preset("0.3.x", "CRUD").unwrap();
        let items_schema = project.schema("items").unwrap().clone();
        let shops_schema = project.schema("shops").unwrap().clone();
        let npcs_schema = project.schema("npcs").unwrap().clone();
        let drops_schema = project.schema("drops").unwrap().clone();

        let mut item = record_with(
            &items_schema,
            &[
                ("name", Value::Str("Gold Sword".into())),
                ("type", Value::Enum("Weapon".into())),
            ],
        );
        project.insert_record("items", key("gold_sword"), item.clone());
        project
            .lock
            .insert_if_missing("items", key("gold_sword"), 1)
            .unwrap();
        item.insert("type".to_owned(), Value::Enum("Teleport".into()));
        item.insert(
            "spec1".to_owned(),
            Value::Ref(RefValue::Key(key("target_map"))),
        );
        project.insert_record("items", key("teleport_scroll"), item);
        project
            .lock
            .insert_if_missing("items", key("teleport_scroll"), 2)
            .unwrap();

        let mut shop = record_with(&shops_schema, &[("name", Value::Str("Smith".into()))]);
        let mut trade = Record::new();
        for field in shops_schema.fields.iter() {
            if field.name == "trades" {
                let FieldType::List { item, .. } = &field.ty else {
                    panic!("trades list");
                };
                let FieldType::Struct(fields) = item.as_ref() else {
                    panic!("trade struct");
                };
                for field in fields {
                    trade.insert(
                        field.name.clone(),
                        crate::record::toml::type_default(&field.ty, &shops_schema),
                    );
                }
            }
        }
        trade.insert(
            "item_id".to_owned(),
            Value::Ref(RefValue::Key(key("gold_sword"))),
        );
        shop.insert("trades".to_owned(), Value::List(vec![Value::Struct(trade)]));
        project.insert_record("shops", key("smith"), shop);
        project
            .lock
            .insert_if_missing("shops", key("smith"), 1)
            .unwrap();

        let mut npc = record_with(
            &npcs_schema,
            &[
                ("name", Value::Str("Guard".into())),
                ("type", Value::Enum("Passive".into())),
            ],
        );
        npc.insert("type".to_owned(), Value::Enum("Passive".into()));
        project.insert_record("npcs", key("guard"), npc);
        project
            .lock
            .insert_if_missing("npcs", key("guard"), 1)
            .unwrap();
        let mut drop_record = blank_record(&drops_schema);
        drop_record.insert("npc_id".to_owned(), Value::Ref(RefValue::Key(key("guard"))));
        let mut row = Record::new();
        row.insert(
            "item_id".to_owned(),
            Value::Ref(RefValue::Key(key("gold_sword"))),
        );
        row.insert("min_amount".to_owned(), Value::Int(1));
        row.insert("max_amount".to_owned(), Value::Int(1));
        row.insert("rate".to_owned(), Value::Int(100));
        drop_record.insert("drops".to_owned(), Value::List(vec![Value::Struct(row)]));
        project.set_attached("drops", &key("guard"), vec![drop_record]);

        let map_schema = project.map_schema().cloned().unwrap();
        let mut home = new_project_map(&project, "Home", 20, 20);
        let mut target = new_project_map(&project, "Target", 20, 20);
        target
            .entity_layers
            .entry("spawns".into())
            .or_default()
            .push(crate::map_model::entity_record(
                &map_schema,
                "spawns",
                &[
                    ("x", Value::Int(2)),
                    ("y", Value::Int(3)),
                    ("npc", Value::Ref(RefValue::Key(key("guard")))),
                ],
            ));
        target
            .entity_layers
            .entry("chests".into())
            .or_default()
            .push(crate::map_model::entity_record(
                &map_schema,
                "chests",
                &[
                    ("x", Value::Int(4)),
                    ("y", Value::Int(5)),
                    ("item", Value::Ref(RefValue::Key(key("gold_sword")))),
                ],
            ));
        project.insert_map_document(key("home"), home);
        project.insert_map_document(key("target_map"), target);
        project
            .lock
            .insert_if_missing("maps", key("home"), 1)
            .unwrap();
        project
            .lock
            .insert_if_missing("maps", key("target_map"), 2)
            .unwrap();
        home = new_project_map(&project, "Home", 20, 20);
        let mut to = Record::new();
        to.insert("map".into(), Value::Ref(RefValue::Key(key("target_map"))));
        to.insert("x".into(), Value::Int(5));
        to.insert("y".into(), Value::Int(6));
        home.entity_layers.entry("warps".into()).or_default().push(
            crate::map_model::entity_record(
                &map_schema,
                "warps",
                &[
                    ("x", Value::Int(1)),
                    ("y", Value::Int(1)),
                    ("to", Value::Struct(to)),
                ],
            ),
        );
        project.insert_map_document(key("home"), home);
        project
    }

    #[test]
    fn create_delete_and_rename_record_commands_restore_toml_and_index() {
        let mut project = crud_project();
        let fs = crate::project::MemoryFs::new();
        project.save(&fs, "proj").unwrap();
        let baseline = fs.snapshot();
        let mut refs = RefIndex::build(&project);

        // Create + undo + redo keeps files and index exact.
        let create = create_record_command(&project, "items").unwrap();
        create.validate(&project).unwrap();
        create.apply(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        let created_key = match &create {
            Command::CreateRecord {
                key,
                table,
                record,
                attached,
                ..
            } => {
                assert_eq!(table, "items");
                assert_eq!(record["name"], Value::Str(String::new()));
                assert!(attached.is_empty());
                key.clone()
            }
            _ => panic!("create command"),
        };
        assert!(project.tables["items"].contains_key(&created_key));
        project.save(&fs, "proj").unwrap();
        let after_create = fs.snapshot();
        create.revert(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);
        create.apply(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), after_create);
        create.revert(&mut project, &mut refs).unwrap();
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);

        // Duplicate names the copy "<name> copy" with a unique key.
        let duplicate = duplicate_record_command(&project, "items", &key("gold_sword")).unwrap();
        duplicate.validate(&project).unwrap();
        duplicate.apply(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        let duplicate_key = match &duplicate {
            Command::CreateRecord { key, record, .. } => {
                assert_eq!(key.as_str(), "gold_sword_copy");
                assert_eq!(record["name"], Value::Str("Gold Sword copy".into()));
                key.clone()
            }
            _ => panic!("duplicate command"),
        };
        assert!(project.tables["items"].contains_key(&duplicate_key));
        duplicate.revert(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);

        // Delete keeps the record, attached tables and lock id for revert.
        let delete = delete_record_command(&project, "npcs", &key("guard")).unwrap();
        delete.validate(&project).unwrap();
        delete.apply(&mut project, &mut refs).unwrap();
        assert!(!project.tables["npcs"].contains_key(&key("guard")));
        assert!(!project.attached["drops"].contains_key(&key("guard")));
        assert_eq!(
            project.lock.table("npcs").unwrap().id_of(&key("guard")),
            None
        );
        assert_eq!(project.lock.table("npcs").unwrap().high_water(), 1);
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(
            changed_paths(&baseline, &fs.snapshot()),
            vec![
                "proj/ids.lock.toml".to_owned(),
                "proj/npcs/guard.toml".to_owned(),
            ]
        );
        delete.revert(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.lock.table("npcs").unwrap().id_of(&key("guard")),
            Some(1)
        );
        assert!(project.attached["drops"].contains_key(&key("guard")));
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);
        delete.apply(&mut project, &mut refs).unwrap();
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot().get("proj/npcs/guard.toml"), None);
        delete.revert(&mut project, &mut refs).unwrap();
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);
    }

    #[test]
    fn rename_item_rewrites_shops_drops_maps_and_is_one_undo_step() {
        let mut project = crud_project();
        let fs = crate::project::MemoryFs::new();
        project.save(&fs, "proj").unwrap();
        let baseline = fs.snapshot();
        let mut refs = RefIndex::build(&project);
        assert_eq!(refs.count_refs_to("items", &key("gold_sword")), 3);

        let rename =
            rename_key_command(&project, "items", &key("gold_sword"), &key("dark_sword")).unwrap();
        rename.validate(&project).unwrap();
        let mut stack = UndoStack::new();
        rename.apply(&mut project, &mut refs).unwrap();
        stack.push(rename, false);
        assert!(stack.can_undo());
        assert!(!project.tables["items"].contains_key(&key("gold_sword")));
        assert!(project.tables["items"].contains_key(&key("dark_sword")));
        assert_eq!(refs.count_refs_to("items", &key("gold_sword")), 0);
        assert_eq!(refs.count_refs_to("items", &key("dark_sword")), 3);
        assert_eq!(
            project
                .lock
                .table("items")
                .unwrap()
                .id_of(&key("dark_sword")),
            Some(1)
        );
        assert_eq!(
            project
                .lock
                .table("items")
                .unwrap()
                .id_of(&key("gold_sword")),
            None
        );
        assert_index_consistent(&project, &refs);

        // Check every reference kind was actually rewritten in the model.
        let trade = match &project.tables["shops"][&key("smith")]["trades"] {
            Value::List(rows) => match &rows[0] {
                Value::Struct(row) => row["item_id"].clone(),
                _ => panic!("trade struct"),
            },
            _ => panic!("trades list"),
        };
        assert_eq!(trade, Value::Ref(RefValue::Key(key("dark_sword"))));
        let drop_item = match &project.attached["drops"][&key("guard")][0]["drops"] {
            Value::List(rows) => match &rows[0] {
                Value::Struct(row) => row["item_id"].clone(),
                _ => panic!("drop struct"),
            },
            _ => panic!("drops list"),
        };
        assert_eq!(drop_item, Value::Ref(RefValue::Key(key("dark_sword"))));
        let map_schema = project.map_schema().cloned().unwrap();
        let target_map = project.map_documents.get(&key("target_map")).unwrap();
        let item_layer = crate::map_model::entity_layer_by_role(&map_schema, "item_spawn").unwrap();
        let item_record = &crate::map_model::entity_layer_records(target_map, &item_layer.key)[0];
        let item_ref = crate::map_model::entity_first_ref(item_layer, item_record).unwrap();
        assert_eq!(*item_ref.value, RefValue::Key(key("dark_sword")));

        // One save is exactly the rename's diff: old file deleted, new file,
        // the three referencing files and the id lock.
        project.save(&fs, "proj").unwrap();
        let after_rename = fs.snapshot();
        let expected_changed: Vec<String> = [
            "proj/ids.lock.toml",
            "proj/items/dark_sword.toml",
            "proj/items/gold_sword.toml",
            "proj/maps/target_map.toml",
            "proj/npcs/guard.toml",
            "proj/shops/smith.toml",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        assert_eq!(changed_paths(&baseline, &after_rename), expected_changed);
        let shop_text = String::from_utf8(after_rename["proj/shops/smith.toml"].clone()).unwrap();
        assert!(
            shop_text.contains("item_id = \"dark_sword\""),
            "{shop_text}"
        );
        let lock_text = String::from_utf8(after_rename["proj/ids.lock.toml"].clone()).unwrap();
        assert!(lock_text.contains("dark_sword = 1"), "{lock_text}");

        // One undo restores everything; redo returns to the renamed state.
        assert!(stack.undo(&mut project, &mut refs).unwrap());
        assert_index_consistent(&project, &refs);
        assert_eq!(refs.count_refs_to("items", &key("gold_sword")), 3);
        assert_eq!(
            project
                .lock
                .table("items")
                .unwrap()
                .id_of(&key("gold_sword")),
            Some(1)
        );
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);
        assert!(stack.redo(&mut project, &mut refs).unwrap());
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), after_rename);
    }

    #[test]
    fn map_crud_and_rename_rewrite_warps_and_coordinate_refs() {
        let mut project = crud_project();
        let fs = crate::project::MemoryFs::new();
        project.save(&fs, "proj").unwrap();
        let baseline = fs.snapshot();
        let mut refs = RefIndex::build(&project);

        // Map rename rewrites warps and coordinate-triple references.
        let rename =
            rename_map_key_command(&project, &key("target_map"), &key("new_target")).unwrap();
        rename.validate(&project).unwrap();
        rename.apply(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        assert!(!project.map_documents.contains_key(&key("target_map")));
        assert!(project.map_documents.contains_key(&key("new_target")));
        let map_schema = project.map_schema().cloned().unwrap();
        let home = project.map_documents.get(&key("home")).unwrap();
        let warp_layer = crate::map_model::entity_layer_by_role(&map_schema, "warp").unwrap();
        let warp_record = &crate::map_model::entity_layer_records(home, &warp_layer.key)[0];
        let triple = crate::map_model::entity_coord_triples(warp_layer, warp_record)
            .into_iter()
            .find(|triple| triple.table.as_deref() == Some("maps"))
            .unwrap();
        assert_eq!(triple.map, RefValue::Key(key("new_target")));
        assert_eq!(
            project.tables["items"][&key("teleport_scroll")]["spec1"],
            Value::Ref(RefValue::Key(key("new_target")))
        );
        assert_eq!(
            project
                .lock
                .table("maps")
                .unwrap()
                .id_of(&key("new_target")),
            Some(2)
        );
        project.save(&fs, "proj").unwrap();
        let after_rename = fs.snapshot();
        assert_eq!(
            changed_paths(&baseline, &after_rename),
            vec![
                "proj/ids.lock.toml".to_owned(),
                "proj/items/teleport_scroll.toml".to_owned(),
                "proj/maps/home.toml".to_owned(),
                "proj/maps/new_target.toml".to_owned(),
                "proj/maps/target_map.toml".to_owned(),
            ]
        );
        rename.revert(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);

        // Create map, undo/redo.
        let create = create_map_command(&project, 30, 40).unwrap();
        create.validate(&project).unwrap();
        create.apply(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        let new_key = match &create {
            Command::CreateMap { key, map, .. } => {
                let schema = project.map_schema().unwrap();
                assert_eq!(map_width(map, schema), 30);
                assert_eq!(map_height(map, schema), 40);
                key.clone()
            }
            _ => panic!("create map"),
        };
        project.save(&fs, "proj").unwrap();
        assert!(
            fs.snapshot()
                .contains_key(&format!("proj/maps/{new_key}.toml"))
        );
        create.revert(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);
        create.apply(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);

        // Duplicate map copies the map, names it "<name> copy".
        let duplicate = duplicate_map_command(&project, &key("target_map")).unwrap();
        duplicate.validate(&project).unwrap();
        duplicate.apply(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        let duplicate_key = match &duplicate {
            Command::DuplicateMap { key, map } => {
                let schema = project.map_schema().unwrap();
                assert_eq!(map_name(map, schema), "Target copy");
                assert_eq!(
                    crate::map_model::entity_records(map, schema, "item_spawn").len(),
                    1
                );
                key.clone()
            }
            _ => panic!("duplicate map"),
        };
        assert_eq!(duplicate_key.as_str(), "target_copy");
        project.save(&fs, "proj").unwrap();
        let after_duplicate = fs.snapshot();
        assert!(after_duplicate.contains_key("proj/maps/target_copy.toml"));
        duplicate.revert(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot().get("proj/maps/target_copy.toml"), None);
        duplicate.apply(&mut project, &mut refs).unwrap();
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), after_duplicate);

        // Delete map keeps it for revert; refs become missing but return on undo.
        let delete = delete_map_command(&project, &key("target_map")).unwrap();
        delete.validate(&project).unwrap();
        delete.apply(&mut project, &mut refs).unwrap();
        assert!(!project.map_documents.contains_key(&key("target_map")));
        assert_eq!(
            project
                .lock
                .table("maps")
                .unwrap()
                .id_of(&key("target_map")),
            None
        );
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        assert!(!fs.snapshot().contains_key("proj/maps/target_map.toml"));
        delete.revert(&mut project, &mut refs).unwrap();
        assert!(project.map_documents.contains_key(&key("target_map")));
        assert_index_consistent(&project, &refs);
        project.save(&fs, "proj").unwrap();
        delete.apply(&mut project, &mut refs).unwrap();
        project.save(&fs, "proj").unwrap();
        assert!(!fs.snapshot().contains_key("proj/maps/target_map.toml"));
        delete.revert(&mut project, &mut refs).unwrap();
        duplicate.revert(&mut project, &mut refs).unwrap();
        create.revert(&mut project, &mut refs).unwrap();
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);
    }

    #[test]
    fn remap_record_rewrites_stored_reference_values_in_undo_commands() {
        let mut project = Project::from_preset("0.3.x", "Remap").unwrap();
        let classes = project.schema("classes").unwrap().clone();
        let items = project.schema("items").unwrap().clone();
        let class_a = key("class_a");
        let class_b = key("class_b");
        let class_a2 = key("class_a2");
        project.insert_record(
            "classes",
            class_a.clone(),
            record_with(&classes, &[("name", Value::Str("A".into()))]),
        );
        project.insert_record(
            "classes",
            class_b.clone(),
            record_with(&classes, &[("name", Value::Str("B".into()))]),
        );
        let item_key = key("item");
        project.insert_record(
            "items",
            item_key.clone(),
            record_with(
                &items,
                &[
                    ("name", Value::Str("Sword".into())),
                    ("type", Value::Enum("Weapon".into())),
                    (
                        "class_requirement",
                        Value::Ref(RefValue::Key(class_a.clone())),
                    ),
                ],
            ),
        );
        let mut refs = RefIndex::build(&project);
        let target = RecordRef::new("items", item_key);
        let path = FieldPath::new("class_requirement");
        let edit_command = Command::SetValue {
            target: target.clone(),
            path: path.clone(),
            old: Value::Ref(RefValue::Key(class_a.clone())),
            new: Value::Ref(RefValue::Key(class_b.clone())),
        };
        edit_command.validate(&project).unwrap();
        edit_command.apply(&mut project, &mut refs).unwrap();
        let mut stack = UndoStack::new();
        stack.push(edit_command, false);
        let rename = rename_key_command(&project, "classes", &class_a, &class_a2).unwrap();
        rename.validate(&project).unwrap();
        rename.apply(&mut project, &mut refs).unwrap();
        stack.remap_record(Some(&project), "classes", &class_a, &class_a2);
        assert!(stack.undo(&mut project, &mut refs).unwrap());
        assert_eq!(
            value_at(&project, &target, &path).unwrap(),
            Value::Ref(RefValue::Key(class_a2)),
            "undo restores the renamed key, not the old missing key"
        );
        assert_eq!(project.tables["classes"].len(), 2);
        assert!(!project.tables["classes"].contains_key(&class_a));
    }

    #[test]
    fn reserved_ids_undo_per_document_for_records_maps_and_quests() {
        let mut project = Project::from_preset("0.3.x", "Reserved undo").unwrap();
        let mut refs = RefIndex::build(&project);

        // Records: create X from A, build, create Y from B, undo A.
        let mut stack_a = UndoStack::new();
        let mut stack_b = UndoStack::new();
        let mut record_x = create_named_record_command(&project, "items", "Review X").unwrap();
        let record_x_id = reserve_created_id(&project, &mut record_x).unwrap();
        let record_x_key = match &record_x {
            Command::CreateRecord { key, .. } => key.clone(),
            _ => panic!("record create"),
        };
        record_x.validate(&project).unwrap();
        record_x.apply(&mut project, &mut refs).unwrap();
        stack_a.push(record_x, false);
        let record_keys: Vec<Key> = project
            .tables
            .get("items")
            .map(|records| records.keys().cloned().collect())
            .unwrap_or_default();
        project.lock.assign("items", &record_keys);
        let mut record_y = create_named_record_command(&project, "items", "Review Y").unwrap();
        let record_y_id = reserve_created_id(&project, &mut record_y).unwrap();
        let record_y_key = match &record_y {
            Command::CreateRecord { key, .. } => key.clone(),
            _ => panic!("record create"),
        };
        assert_eq!(record_y_id, record_x_id + 1);
        record_y.validate(&project).unwrap();
        record_y.apply(&mut project, &mut refs).unwrap();
        stack_b.push(record_y, false);
        assert!(stack_a.undo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.lock.table("items").unwrap().id_of(&record_y_key),
            Some(record_y_id),
            "undo in A keeps the number of the record created in B"
        );
        assert_eq!(
            project.lock.table("items").unwrap().high_water(),
            record_y_id,
            "undo does not lower the high-water mark below a later number"
        );
        assert!(stack_a.redo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.lock.table("items").unwrap().id_of(&record_x_key),
            Some(record_x_id),
            "redo gets the same number back"
        );

        // Maps: same order with a build in between.
        let mut stack_a = UndoStack::new();
        let mut stack_b = UndoStack::new();
        let mut map_x = create_named_map_command(&project, "Review Map X", 10, 10).unwrap();
        let map_x_id = reserve_created_id(&project, &mut map_x).unwrap();
        let map_x_key = match &map_x {
            Command::CreateMap { key, .. } => key.clone(),
            _ => panic!("map create"),
        };
        map_x.validate(&project).unwrap();
        map_x.apply(&mut project, &mut refs).unwrap();
        stack_a.push(map_x, false);
        let map_keys: Vec<Key> = project.map_documents.keys().cloned().collect();
        project.lock.assign("maps", &map_keys);
        let mut map_y = create_named_map_command(&project, "Review Map Y", 10, 10).unwrap();
        let map_y_id = reserve_created_id(&project, &mut map_y).unwrap();
        let map_y_key = match &map_y {
            Command::CreateMap { key, .. } => key.clone(),
            _ => panic!("map create"),
        };
        assert_eq!(map_y_id, map_x_id + 1);
        map_y.validate(&project).unwrap();
        map_y.apply(&mut project, &mut refs).unwrap();
        stack_b.push(map_y, false);
        assert!(stack_a.undo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.lock.table("maps").unwrap().id_of(&map_y_key),
            Some(map_y_id),
            "undo in A keeps the number of the map created in B"
        );
        assert_eq!(
            project.lock.table("maps").unwrap().high_water(),
            map_y_id,
            "undo does not lower the map high-water mark below a later number"
        );
        assert!(stack_a.redo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.lock.table("maps").unwrap().id_of(&map_x_key),
            Some(map_x_id),
            "map redo gets the same number back"
        );

        // Quests: same order with a build in between.
        let mut stack_a = UndoStack::new();
        let mut stack_b = UndoStack::new();
        let mut quest_x =
            create_named_quest_command(&project, QuestDialect::Original, "Review Quest X").unwrap();
        let quest_x_id = reserve_created_id(&project, &mut quest_x).unwrap();
        let quest_x_key = match &quest_x {
            Command::CreateQuest { key, .. } => key.clone(),
            _ => panic!("quest create"),
        };
        quest_x.validate(&project).unwrap();
        quest_x.apply(&mut project, &mut refs).unwrap();
        stack_a.push(quest_x, false);
        let quest_keys: Vec<Key> = project.quests.keys().cloned().collect();
        project.lock.assign("quests", &quest_keys);
        let mut quest_y =
            create_named_quest_command(&project, QuestDialect::Original, "Review Quest Y").unwrap();
        let quest_y_id = reserve_created_id(&project, &mut quest_y).unwrap();
        let quest_y_key = match &quest_y {
            Command::CreateQuest { key, .. } => key.clone(),
            _ => panic!("quest create"),
        };
        assert_eq!(quest_y_id, quest_x_id + 1);
        quest_y.validate(&project).unwrap();
        quest_y.apply(&mut project, &mut refs).unwrap();
        stack_b.push(quest_y, false);
        assert!(stack_a.undo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.lock.table("quests").unwrap().id_of(&quest_y_key),
            Some(quest_y_id),
            "undo in A keeps the number of the quest created in B"
        );
        assert_eq!(
            project.lock.table("quests").unwrap().high_water(),
            quest_y_id,
            "undo does not lower the quest high-water mark below a later number"
        );
        assert!(stack_a.redo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.lock.table("quests").unwrap().id_of(&quest_x_key),
            Some(quest_x_id),
            "quest redo gets the same number back"
        );
    }

    #[test]
    fn redo_of_a_reserved_id_fails_clearly_when_the_number_was_taken() {
        let mut project = Project::from_preset("0.3.x", "Reserved redo").unwrap();
        let mut refs = RefIndex::build(&project);
        let before = project
            .lock
            .table("items")
            .map(|table| table.high_water())
            .unwrap_or(0);
        let mut stack_a = UndoStack::new();
        let mut stack_b = UndoStack::new();
        let mut record_x = create_named_record_command(&project, "items", "Review X").unwrap();
        let record_x_id = reserve_created_id(&project, &mut record_x).unwrap();
        let record_x_key = match &record_x {
            Command::CreateRecord { key, .. } => key.clone(),
            _ => panic!("record create"),
        };
        record_x.validate(&project).unwrap();
        record_x.apply(&mut project, &mut refs).unwrap();
        stack_a.push(record_x, false);
        assert!(stack_a.undo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project
                .lock
                .table("items")
                .map(|table| table.high_water())
                .unwrap_or(0),
            before,
            "undo lowers the high-water mark when nothing was numbered since"
        );
        let mut record_z = create_named_record_command(&project, "items", "Review Z").unwrap();
        let record_z_id = reserve_created_id(&project, &mut record_z).unwrap();
        let record_z_key = match &record_z {
            Command::CreateRecord { key, .. } => key.clone(),
            _ => panic!("record create"),
        };
        assert_eq!(record_z_id, record_x_id);
        record_z.validate(&project).unwrap();
        record_z.apply(&mut project, &mut refs).unwrap();
        stack_b.push(record_z, false);
        let error = stack_a.redo(&mut project, &mut refs).unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("number") && message.contains("another record"),
            "redo explains the collision instead of repointing a field: {message}"
        );
        assert!(
            !project.tables["items"].contains_key(&record_x_key),
            "the failed redo does not recreate the record"
        );
        assert_eq!(
            project.lock.table("items").unwrap().key_of(record_x_id),
            Some(&record_z_key),
            "the number still belongs to the other document"
        );
        let _ = stack_b;
    }

    #[test]
    fn remap_record_uses_the_discriminator_at_each_history_point() {
        let mut project = Project::from_preset("0.3.x", "Remap polymorphic").unwrap();
        let npcs = project.schema("npcs").unwrap().clone();
        let shops = project.schema("shops").unwrap().clone();
        let inns = project.schema("inns").unwrap().clone();
        let shared = key("shared");
        project.insert_record(
            "shops",
            shared.clone(),
            record_with(&shops, &[("name", Value::Str("Shop".into()))]),
        );
        project.insert_record(
            "inns",
            shared.clone(),
            record_with(&inns, &[("name", Value::Str("Inn".into()))]),
        );
        let inn_npc_key = key("inn_npc");
        project.insert_record(
            "npcs",
            inn_npc_key.clone(),
            record_with(
                &npcs,
                &[
                    ("name", Value::Str("Inn Bob".into())),
                    ("type", Value::Enum("Inn".into())),
                    ("behavior_id", Value::Ref(RefValue::Key(shared.clone()))),
                ],
            ),
        );
        let shop_npc_key = key("shop_npc");
        project.insert_record(
            "npcs",
            shop_npc_key.clone(),
            record_with(
                &npcs,
                &[
                    ("name", Value::Str("Shop Sue".into())),
                    ("type", Value::Enum("Shop".into())),
                    ("behavior_id", Value::Ref(RefValue::Key(shared.clone()))),
                ],
            ),
        );
        let mut refs = RefIndex::build(&project);
        let mut stack = UndoStack::new();
        let behavior = FieldPath::new("behavior_id");
        let kind = FieldPath::new("type");
        let inn_target = RecordRef::new("npcs", inn_npc_key.clone());
        let shop_target = RecordRef::new("npcs", shop_npc_key.clone());

        // Inn Bob changed his behaviour while he was an Inn, then became a Shop.
        for command in [
            Command::SetValue {
                target: inn_target.clone(),
                path: behavior.clone(),
                old: Value::Ref(RefValue::Key(shared.clone())),
                new: Value::Ref(RefValue::Key(key("other"))),
            },
            Command::SetValue {
                target: inn_target.clone(),
                path: kind.clone(),
                old: Value::Enum("Inn".into()),
                new: Value::Enum("Shop".into()),
            },
        ] {
            command.validate(&project).unwrap();
            command.apply(&mut project, &mut refs).unwrap();
            stack.push(command, false);
        }
        // Shop Sue changed her behaviour while she was a Shop, then became an Inn.
        for command in [
            Command::SetValue {
                target: shop_target.clone(),
                path: behavior.clone(),
                old: Value::Ref(RefValue::Key(shared.clone())),
                new: Value::Ref(RefValue::Key(key("other"))),
            },
            Command::SetValue {
                target: shop_target.clone(),
                path: kind.clone(),
                old: Value::Enum("Shop".into()),
                new: Value::Enum("Inn".into()),
            },
        ] {
            command.validate(&project).unwrap();
            command.apply(&mut project, &mut refs).unwrap();
            stack.push(command, false);
        }

        let renamed = key("shop_new");
        let rename = rename_key_command(&project, "shops", &shared, &renamed).unwrap();
        rename.validate(&project).unwrap();
        rename.apply(&mut project, &mut refs).unwrap();
        stack.remap_record(Some(&project), "shops", &shared, &renamed);

        // Undo the last two steps for each NPC: the Inn link keeps the shared
        // inn key, the Shop link follows the renamed shop key.
        for _ in 0..2 {
            assert!(stack.undo(&mut project, &mut refs).unwrap());
        }
        assert_eq!(
            value_at(&project, &shop_target, &behavior).unwrap(),
            Value::Ref(RefValue::Key(renamed.clone())),
            "the older Shop link is remapped"
        );
        for _ in 0..2 {
            assert!(stack.undo(&mut project, &mut refs).unwrap());
        }
        assert_eq!(
            value_at(&project, &inn_target, &behavior).unwrap(),
            Value::Ref(RefValue::Key(shared.clone())),
            "the older Inn link is not rewritten by a shop rename"
        );
    }

    #[test]
    fn undo_stack_remaps_and_drops_record_targets() {
        let (mut project, mut refs, npc, _item) = setup();
        let mut stack = UndoStack::new();
        let path = FieldPath::new("name");
        let old = value_at(&project, &npc, &path).unwrap();
        let first = Command::SetValue {
            target: npc.clone(),
            path: path.clone(),
            old: old.clone(),
            new: Value::Str("Renamed".into()),
        };
        first.apply(&mut project, &mut refs).unwrap();
        stack.push(first, false);
        let second = Command::SetValue {
            target: npc.clone(),
            path: FieldPath::new("hp"),
            old: Value::Int(100),
            new: Value::Int(150),
        };
        second.apply(&mut project, &mut refs).unwrap();
        stack.push(second, false);
        stack.remap_record(Some(&project), "npcs", &npc.key, &key("npc_new"));
        let mut renamed = npc.clone();
        renamed.key = key("npc_new");
        assert_eq!(
            stack.undo_command().and_then(Command::target),
            Some(&renamed)
        );
        let mut save_point = stack.save_point();
        let mut save_cursor = stack.cursor();
        assert_eq!(
            stack.drop_record("npcs", &key("npc_new"), &mut save_point, &mut save_cursor),
            2
        );
        assert!(stack.is_empty());
        assert!(!stack.can_undo());
    }
    #[test]
    fn rename_rewrites_manifest_order_and_schema_command_wraps() {
        let mut project = crud_project();
        project.manifest.files.insert(
            "pub/dat001.eif".to_owned(),
            crate::project::BinaryFileMeta {
                order: Some(vec![key("gold_sword"), key("teleport_scroll")]),
                ..Default::default()
            },
        );
        project.manifest.files.insert(
            "pub/maps.order".to_owned(),
            crate::project::BinaryFileMeta {
                order: Some(vec![key("home"), key("target_map")]),
                ..Default::default()
            },
        );
        project.mark_manifest_dirty();
        let fs = crate::project::MemoryFs::new();
        project.save(&fs, "proj").unwrap();
        let baseline = fs.snapshot();
        let mut refs = RefIndex::build(&project);

        let rename =
            rename_key_command(&project, "items", &key("gold_sword"), &key("dark_sword")).unwrap();
        rename.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.manifest.files["pub/dat001.eif"].order,
            Some(vec![key("dark_sword"), key("teleport_scroll")])
        );
        project.save(&fs, "proj").unwrap();
        let after_rename = fs.snapshot();
        let manifest = String::from_utf8(after_rename["proj/eostudio.toml"].clone()).unwrap();
        assert!(manifest.contains("\"dark_sword\""), "{manifest}");
        assert!(!manifest.contains("\"gold_sword\""), "{manifest}");
        rename.revert(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.manifest.files["pub/dat001.eif"].order,
            Some(vec![key("gold_sword"), key("teleport_scroll")])
        );
        project.save(&fs, "proj").unwrap();
        assert_eq!(fs.snapshot(), baseline);

        let map_rename =
            rename_map_key_command(&project, &key("target_map"), &key("new_target")).unwrap();
        map_rename.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.manifest.files["pub/maps.order"].order,
            Some(vec![key("home"), key("new_target")])
        );
        map_rename.revert(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.manifest.files["pub/maps.order"].order,
            Some(vec![key("home"), key("target_map")])
        );

        // A schema command applies and reverts through the shared Command enum.
        let schema = SchemaCommand::set_description(
            &project,
            "items",
            Some("Wrapped schema edit".to_owned()),
        )
        .unwrap();
        let wrapped = Command::Schema(Box::new(schema));
        assert_eq!(wrapped.label(), "Edit schema description");
        wrapped.validate(&project).unwrap();
        let before = project.schema("items").unwrap().description.clone();
        wrapped.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.schema("items").unwrap().description.as_deref(),
            Some("Wrapped schema edit")
        );
        wrapped.revert(&mut project, &mut refs).unwrap();
        assert_eq!(project.schema("items").unwrap().description, before);
    }

    #[test]
    fn set_client_file_creates_edits_deletes_and_coalesces_with_undo_redo() {
        let mut project = Project::from_preset("0.3.x", "Client").unwrap();
        let mut refs = RefIndex::build(&project);
        let mut stack = UndoStack::new();
        let saved = stack.save_point();

        // Create a canonical client file.
        let create = Command::SetClientFile {
            path: "client/help/demo.txt".to_owned(),
            before: None,
            after: Some(b"<title>Demo\n".to_vec()),
        };
        assert_eq!(create.label(), "Create client/help/demo.txt");
        create.validate(&project).unwrap();
        create.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.client_files.get("help/demo.txt").map(Vec::as_slice),
            Some(&b"<title>Demo\n"[..])
        );
        stack.push(create.clone(), false);

        // Two edits to the same client file coalesce into one typing step.
        let edit1 = Command::SetClientFile {
            path: "client/help/demo.txt".to_owned(),
            before: Some(b"<title>Demo\n".to_vec()),
            after: Some(b"<title>Demo2\n".to_vec()),
        };
        assert_eq!(edit1.label(), "Edit client/help/demo.txt");
        edit1.apply(&mut project, &mut refs).unwrap();
        stack.push(edit1, true);
        let edit2 = Command::SetClientFile {
            path: "client/help/demo.txt".to_owned(),
            before: Some(b"<title>Demo2\n".to_vec()),
            after: Some(b"<title>Demo3\n".to_vec()),
        };
        edit2.apply(&mut project, &mut refs).unwrap();
        stack.push(edit2, true);
        assert_eq!(stack.len(), 2, "the two text edits coalesced");

        // Undo the coalesced edit, then redo it.
        assert!(stack.undo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.client_files.get("help/demo.txt").map(Vec::as_slice),
            Some(&b"<title>Demo\n"[..])
        );
        assert!(stack.redo(&mut project, &mut refs).unwrap());
        assert_eq!(
            project.client_files.get("help/demo.txt").map(Vec::as_slice),
            Some(&b"<title>Demo3\n"[..])
        );

        // Delete returns the file to absent; undo restores the exact bytes.
        let delete = Command::SetClientFile {
            path: "client/help/demo.txt".to_owned(),
            before: Some(b"<title>Demo3\n".to_vec()),
            after: None,
        };
        assert_eq!(delete.label(), "Delete client/help/demo.txt");
        delete.validate(&project).unwrap();
        delete.apply(&mut project, &mut refs).unwrap();
        assert!(!project.client_files.contains_key("help/demo.txt"));
        delete.revert(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.client_files.get("help/demo.txt").map(Vec::as_slice),
            Some(&b"<title>Demo3\n"[..])
        );

        // Bad prefixes, including passthrough paths, are rejected by validation.
        let bad = Command::SetClientFile {
            path: "elsewhere/file.txt".to_owned(),
            before: None,
            after: Some(b"x".to_vec()),
        };
        assert!(bad.validate(&project).is_err());
        let passthrough = Command::SetClientFile {
            path: "passthrough/client/config/setup.ini".to_owned(),
            before: None,
            after: Some(b"x".to_vec()),
        };
        assert!(passthrough.validate(&project).is_err());
        assert!(!stack.is_clean_at(saved));
    }

    #[test]
    fn rename_item_key_rewrites_quest_references_and_revert_restores_them() {
        let mut project = Project::from_preset("0.3.x", "Rename Quest Ref").unwrap();
        let items_schema = project.schema("items").unwrap().clone();
        let sword = key("sword");
        let blade = key("blade");
        project.insert_record(
            "items",
            sword.clone(),
            record_with(
                &items_schema,
                &[("name", Value::Str("Wooden Sword".into()))],
            ),
        );
        project
            .lock
            .insert_if_missing("items", sword.clone(), 42)
            .unwrap();
        let quest = key("tutorial");
        let original_text = "state Begin\n{\n\taction GiveItem( @item:sword )\n}\n";
        project.insert_quest(
            quest.clone(),
            crate::project::QuestSource {
                dialect: crate::project::QuestDialect::Original,
                text: original_text.to_owned(),
            },
        );
        let mut refs = RefIndex::build(&project);
        assert!(refs.refs_to("items", &sword).iter().any(|site| {
            site.source == Source::Quest { key: quest.clone() }
                && site.path == FieldPath::new("Begin")
        }));

        let command = rename_key_command(&project, "items", &sword, &blade).unwrap();
        command.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.quests[&quest].text,
            "state Begin\n{\n\taction GiveItem( @item:blade )\n}\n"
        );
        assert!(refs.refs_to("items", &sword).is_empty());
        assert!(refs.refs_to("items", &blade).iter().any(|site| {
            site.source == Source::Quest { key: quest.clone() }
                && site.path == FieldPath::new("Begin")
        }));
        assert_eq!(refs, RefIndex::build(&project));

        command.revert(&mut project, &mut refs).unwrap();
        assert_eq!(project.quests[&quest].text, original_text);
        assert!(refs.refs_to("items", &blade).is_empty());
        assert!(refs.refs_to("items", &sword).iter().any(|site| {
            site.source == Source::Quest { key: quest.clone() }
                && site.path == FieldPath::new("Begin")
        }));
        assert_eq!(refs, RefIndex::build(&project));
    }

    #[test]
    fn anchored_resize_moves_relog_and_numeric_teleport_coordinates() {
        let mut project = Project::from_preset("0.3.x", "Resize Refs").unwrap();
        let schema = project.map_schema().unwrap().clone();
        let Command::CreateMap {
            key: map_key, map, ..
        } = create_map_command(&project, 3, 3).unwrap()
        else {
            panic!("create_map_command returns CreateMap");
        };
        project.insert_map_document(map_key.clone(), map.clone());
        project.lock.assign("maps", std::slice::from_ref(&map_key));
        let map_id = project
            .lock
            .table("maps")
            .and_then(|lock| lock.id_of(&map_key))
            .expect("new map lock id");
        // Set a relog position on the target map.
        let relog_x = schema
            .fields
            .iter()
            .find(|field| field.role(&Role::MapRelogX))
            .unwrap()
            .name
            .clone();
        let relog_y = schema
            .fields
            .iter()
            .find(|field| field.role(&Role::MapRelogY))
            .unwrap()
            .name
            .clone();
        if let Some(map) = project.map_document_mut(&map_key) {
            map.header.insert(relog_x, Value::Int(1));
            map.header.insert(relog_y, Value::Int(1));
        }
        // Teleport item stores its map as a numeric id and its case roles point
        // spec2/spec3 at X/Y.
        let item_key = key("town_scroll");
        let item_schema = project.schema("items").unwrap();
        let mut item = default_record(item_schema);
        item.insert("type".to_owned(), Value::Enum("Teleport".to_owned()));
        item.insert("spec1".to_owned(), Value::Int(i64::from(map_id)));
        item.insert("spec2".to_owned(), Value::Int(1));
        item.insert("spec3".to_owned(), Value::Int(1));
        project.insert_record("items", item_key.clone(), item);
        let refs = RefIndex::build(&project);
        let plan = plan_map_resize(
            &project,
            &refs,
            &map_key,
            4,
            3,
            MapResizeAnchor::BottomRight,
        )
        .unwrap();
        let mut moved = project.clone();
        let mut refs_after = refs.clone();
        plan.command
            .as_ref()
            .expect("resize command")
            .apply(&mut moved, &mut refs_after)
            .unwrap();
        let changed = &moved.tables["items"][&item_key];
        assert_eq!(changed.get("spec1"), Some(&Value::Int(i64::from(map_id))));
        assert_eq!(changed.get("spec2"), Some(&Value::Int(2)));
        assert_eq!(changed.get("spec3"), Some(&Value::Int(1)));
        let header = &moved.map_documents[&map_key].header;
        assert_eq!(header.get("relog_x"), Some(&Value::Int(2)));
        assert_eq!(header.get("relog_y"), Some(&Value::Int(1)));
        plan.command
            .as_ref()
            .unwrap()
            .revert(&mut moved, &mut refs_after)
            .unwrap();
        let restored = &moved.tables["items"][&item_key];
        assert_eq!(restored.get("spec2"), Some(&Value::Int(1)));
        assert_eq!(restored.get("spec3"), Some(&Value::Int(1)));
        let header = &moved.map_documents[&map_key].header;
        assert_eq!(header.get("relog_x"), Some(&Value::Int(1)));
        assert_eq!(header.get("relog_y"), Some(&Value::Int(1)));
    }
    #[test]
    fn anchored_resize_clamps_links_to_the_edge_and_reports_removed_relog() {
        let mut project = Project::from_preset("0.3.x", "Resize Clamp").unwrap();
        let Command::CreateMap {
            key: map_key, map, ..
        } = create_map_command(&project, 4, 4).unwrap()
        else {
            panic!("create_map_command returns CreateMap");
        };
        project.insert_map_document(map_key.clone(), map);
        project.lock.assign("maps", std::slice::from_ref(&map_key));
        let map_id = project
            .lock
            .table("maps")
            .and_then(|lock| lock.id_of(&map_key))
            .expect("new map lock id");
        if let Some(map) = project.map_document_mut(&map_key) {
            map.header.insert("relog_x".to_owned(), Value::Int(1));
            map.header.insert("relog_y".to_owned(), Value::Int(1));
        }
        let relog_refs = RefIndex::build(&project);
        let relog_plan = plan_map_resize(
            &project,
            &relog_refs,
            &map_key,
            2,
            2,
            MapResizeAnchor::BottomRight,
        )
        .expect("relog-only crop plans");
        assert_eq!(relog_plan.summary.links_moved_to_edge, 0);
        assert!(relog_plan.summary.relog_removed);
        assert!(
            relog_plan.has_removals(),
            "a removed relog alone still requires confirmation"
        );
        let item_key = key("edge_scroll");
        let item_schema = project.schema("items").unwrap();
        let mut item = default_record(item_schema);
        item.insert("type".to_owned(), Value::Enum("Teleport".to_owned()));
        item.insert("spec1".to_owned(), Value::Int(i64::from(map_id)));
        item.insert("spec2".to_owned(), Value::Int(1));
        item.insert("spec3".to_owned(), Value::Int(1));
        project.insert_record("items", item_key.clone(), item);
        let refs = RefIndex::build(&project);
        let plan = plan_map_resize(
            &project,
            &refs,
            &map_key,
            2,
            2,
            MapResizeAnchor::BottomRight,
        )
        .expect("shrinking clamps links instead of failing validation");
        assert_eq!(plan.shift, (-2, -2));
        assert_eq!(plan.summary.links_moved_to_edge, 1);
        assert!(plan.summary.relog_removed);
        assert!(
            plan.has_removals(),
            "a clamped link and removed relog require confirmation"
        );
        let mut moved = project.clone();
        let mut refs_after = refs.clone();
        plan.command
            .as_ref()
            .expect("resize command")
            .apply(&mut moved, &mut refs_after)
            .expect("clamped resize applies and validates");
        let changed = &moved.tables["items"][&item_key];
        assert_eq!(changed.get("spec2"), Some(&Value::Int(0)));
        assert_eq!(changed.get("spec3"), Some(&Value::Int(0)));
        let header = &moved.map_documents[&map_key].header;
        assert_eq!(header.get("relog_x"), Some(&Value::Int(0)));
        assert_eq!(header.get("relog_y"), Some(&Value::Int(0)));
        plan.command
            .as_ref()
            .unwrap()
            .revert(&mut moved, &mut refs_after)
            .unwrap();
        let restored = &moved.tables["items"][&item_key];
        assert_eq!(restored.get("spec2"), Some(&Value::Int(1)));
        assert_eq!(restored.get("spec3"), Some(&Value::Int(1)));
        let header = &moved.map_documents[&map_key].header;
        assert_eq!(header.get("relog_x"), Some(&Value::Int(1)));
        assert_eq!(header.get("relog_y"), Some(&Value::Int(1)));
    }

    #[test]
    fn deleting_an_attached_schema_clears_owner_files_on_save_and_undo_restores_after_reopen() {
        let (mut project, mut refs, npc, _item) = setup();
        let fs = crate::project::MemoryFs::new();
        project.save(&fs, "proj").unwrap();
        let npc_text = |fs: &crate::project::MemoryFs| {
            String::from_utf8(fs.snapshot()["proj/npcs/npc.toml"].clone()).unwrap()
        };
        let baseline_npc = npc_text(&fs);
        assert!(baseline_npc.contains("[drops]"), "{baseline_npc}");

        let command = delete_schema_command(&project, "drops").unwrap();
        command.validate(&project).unwrap();
        command.apply(&mut project, &mut refs).unwrap();
        assert!(project.schema("drops").is_none());
        assert!(!project.attached.contains_key("drops"));
        project.save(&fs, "proj").unwrap();

        let saved_npc = npc_text(&fs);
        assert!(!saved_npc.contains("[drops]"), "{saved_npc}");
        let mut reopened = Project::load(&fs, "proj").unwrap();
        assert!(
            reopened.broken_files.is_empty(),
            "{:?}",
            reopened.broken_files
        );
        assert!(reopened.schema("drops").is_none());
        assert!(reopened.tables["npcs"].contains_key(&npc.key));

        let mut reopened_refs = RefIndex::build(&reopened);
        command.revert(&mut reopened, &mut reopened_refs).unwrap();
        assert!(reopened.schema("drops").is_some());
        let attached = &reopened.attached["drops"][&npc.key];
        assert_eq!(attached.len(), 1);
        let rows = match attached[0].get("drops") {
            Some(Value::List(rows)) => rows.len(),
            other => panic!("drops list: {other:?}"),
        };
        assert_eq!(rows, 2);
        assert_index_consistent(&reopened, &reopened_refs);
        reopened.save(&fs, "proj").unwrap();

        let after = Project::load(&fs, "proj").unwrap();
        assert!(after.broken_files.is_empty(), "{:?}", after.broken_files);
        assert!(after.schema("drops").is_some());
        assert_eq!(after.attached["drops"][&npc.key].len(), 1);
    }

    #[test]
    fn guarded_undo_of_map_entities_marks_the_map_changed_and_accepts_an_empty_layer() {
        let mut project = Project::from_preset("0.3.x", "Guarded Entities").unwrap();
        let Command::CreateMap {
            key: map_key, map, ..
        } = create_map_command(&project, 4, 4).unwrap()
        else {
            panic!("create_map_command returns CreateMap");
        };
        project.insert_map_document(map_key.clone(), map);
        let schema = project.map_schema().unwrap().clone();
        let layer = schema.map.as_ref().unwrap().entity_layers[0].key.clone();
        if let Some(map) = project.map_document_mut(&map_key) {
            map.entity_layers.shift_remove(&layer);
        }
        let mut refs = RefIndex::build(&project);
        let placed = vec![crate::map_model::entity_record(&schema, &layer, &[])];
        let command = Command::SetMapEntityTiles {
            key: map_key.clone(),
            layer: layer.clone(),
            old: Vec::new(),
            new: placed.clone(),
        };
        let revision = project.revision();
        assert!(command.apply_guarded(&mut project, &mut refs).unwrap());
        assert!(project.revision() > revision, "redo marks the map changed");
        assert_eq!(
            project.map_documents[&map_key].entity_layers[&layer],
            placed
        );
        let revision = project.revision();
        assert!(command.revert_guarded(&mut project, &mut refs).unwrap());
        assert!(project.revision() > revision, "undo marks the map changed");
        assert!(project.map_documents[&map_key].entity_layers[&layer].is_empty());
    }
}
