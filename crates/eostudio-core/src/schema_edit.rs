//! Schema change commands and live sample encoding (M5 C1; DESIGN.md §4.8, D23).
//!
//! Each command captures the project's current schema (and source bytes, plus
//! records for a removal) and has side-effect-free `apply`/`revert` methods on
//! `&mut Project` and `&mut RefIndex`. Applying mutates a candidate schema,
//! writes it as canonical TOML (`Schema::to_toml`), re-parses it through the
//! normal validator so resulting errors carry file/line positions, and only
//! then installs it and records. Canonical TOML has no comments: schema edits
//! rewrite `schema/<table>.toml` canonically and drop source `#` comments
//! (documented in `docs/schema.md`); preset citation comments stay only in the
//! built-in preset sources.
//!
//! [`encode_sample`] encodes one record with a candidate schema and returns the
//! bytes plus byte ranges for every field and layout item for the schema
//! editor's hex view. The encoder mirrors `eostudio-formats::codec` using the
//! same `eolib` primitive writer (D4) so the sample matches exported bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;

use eolib::data::EoWriter;
use indexmap::IndexMap;

use crate::index::RefIndex;
use crate::keys::Key;
use crate::project::{BinaryFileMeta, Project};
use crate::record::toml::type_default;
use crate::record::{Record, RefValue, Value};
use crate::schema::{
    ArrayCount, BuildKind, Condition, ConditionValue, DefaultValue, Encoding, EnumAttrValue,
    EnumDef, Field, FieldCase, FieldRef, FieldType, GroupHints, HeaderItem, LayoutItem,
    LengthPrefix, Role, ScalarEncoding, Schema, SchemaErrors, StringLength,
};
use crate::text::encode_cp1252;

pub(crate) mod manifest_sync;
pub mod map_layers;
pub use map_layers::{
    MapOperation, default_entity_layer, default_graphic_layer, entity_field_is_stored,
    layer_is_stored, map_layout_format, maps_using_entity_layer, maps_using_graphic_layer,
    maps_using_grid_layer, next_tile_type_value,
};

/// A field addressed inside a schema by its dotted path (for example
/// `spec2` or `trades.item_id`; list indexes are implicit).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SchemaFieldPath(pub Vec<String>);

impl SchemaFieldPath {
    pub fn new(path: impl AsRef<str>) -> Self {
        Self(
            path.as_ref()
                .split('.')
                .filter(|segment| !segment.is_empty())
                .map(str::to_owned)
                .collect(),
        )
    }

    pub fn segments(&self) -> &[String] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl From<&str> for SchemaFieldPath {
    fn from(path: &str) -> Self {
        Self::new(path)
    }
}

impl From<String> for SchemaFieldPath {
    fn from(path: String) -> Self {
        Self::new(path)
    }
}

impl From<Vec<String>> for SchemaFieldPath {
    fn from(segments: Vec<String>) -> Self {
        Self(segments)
    }
}

/// What a schema document needs to redraw after a command. Metadata edits only
/// change the description box or one field's row and detail form, while
/// structural edits rebuild the cached options and layout lookups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaRefresh {
    Full,
    Description,
    Field(SchemaFieldPath),
}

impl fmt::Display for SchemaFieldPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.join("."))
    }
}

/// One record value that failed to fit a new type or bounds.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaValueFailure {
    pub table: String,
    pub record: Key,
    pub field: String,
    pub value: Value,
    pub message: String,
}

impl fmt::Display for SchemaValueFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}/{} `{}` = {:?}: {}",
            self.table, self.record, self.field, self.value, self.message
        )
    }
}

/// One record or schema location that keeps an enum value in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumValueUser {
    pub table: String,
    pub record: Option<Key>,
    pub field: String,
}

impl fmt::Display for EnumValueUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.record {
            Some(record) => write!(f, "{}/{} ({})", self.table, record, self.field),
            None => write!(f, "schema {} ({})", self.table, self.field),
        }
    }
}

/// A removed value from a field deletion, keyed by its record and location.
#[derive(Debug, Clone, PartialEq)]
pub struct RemovedFieldValue {
    pub record: Key,
    pub location: String,
    pub value: Value,
}

/// Errors returned by schema commands and sample encoding.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SchemaEditError {
    #[error("unknown table `{0}`")]
    UnknownTable(String),
    #[error("unknown field `{path}` in `{table}`")]
    UnknownField { table: String, path: String },
    #[error("field `{path}` already exists in `{table}`")]
    FieldExists { table: String, path: String },
    #[error("invalid field position {position} for `{table}` (there are {len} fields)")]
    InvalidPosition {
        table: String,
        position: usize,
        len: usize,
    },
    #[error("invalid field name `{0}`")]
    InvalidFieldName(String),
    #[error("unknown group `{name}` in `{table}`")]
    UnknownGroup { table: String, name: String },
    #[error("group `{name}` already exists in `{table}`")]
    GroupExists { table: String, name: String },
    #[error("unknown enum `{enum_name}` in `{table}`")]
    UnknownEnum { table: String, enum_name: String },
    #[error("enum `{enum_name}` already exists in `{table}`")]
    EnumExists { table: String, enum_name: String },
    #[error("unknown value `{label}` in enum `{enum_name}`")]
    UnknownEnumValue { enum_name: String, label: String },
    #[error("enum `{enum_name}` already has value `{label}`")]
    EnumValueExists { enum_name: String, label: String },
    #[error("enum value `{label}` of `{enum_name}` is used by: {message}")]
    EnumValueInUse {
        enum_name: String,
        label: String,
        users: Vec<EnumValueUser>,
        message: String,
    },
    #[error("enum `{enum_name}` is used by: {message}")]
    EnumInUse {
        enum_name: String,
        users: Vec<EnumValueUser>,
        message: String,
    },
    #[error("schema error in schema/{table}.toml:\n{errors}")]
    Schema { table: String, errors: SchemaErrors },
    #[error("value(s) incompatible with the schema change for `{table}`: {message}")]
    ValueFailures {
        table: String,
        failures: Vec<SchemaValueFailure>,
        message: String,
    },
    #[error("unknown layout `{format}` in `{table}`")]
    UnknownLayout { table: String, format: String },
    #[error("layout item path {path:?} does not exist in `{format}`")]
    UnknownLayoutItem { format: String, path: Vec<usize> },
    #[error("invalid layout item position {index} for `{format}` (there are {len} items)")]
    InvalidLayoutPosition {
        format: String,
        index: usize,
        len: usize,
    },
    #[error("encoding failed at offset {offset} in `{field}`: {message}")]
    Encode {
        offset: usize,
        field: String,
        message: String,
    },
    #[error("unknown map layer `{0}`")]
    UnknownMapLayer(String),
    #[error("map layer `{0}` already exists")]
    MapLayerExists(String),
    #[error("invalid map layer: {0}")]
    InvalidMapLayer(String),
    #[error("cannot revert a schema command that was never applied")]
    NotApplied,
    #[error("schema command has no applied state to revert")]
    RevertUnavailable,
}

fn failure_error(table: &str, failures: Vec<SchemaValueFailure>) -> SchemaEditError {
    let message = failures
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ");
    SchemaEditError::ValueFailures {
        table: table.to_owned(),
        failures,
        message,
    }
}

fn enum_users_error(enum_name: &str, label: &str, users: Vec<EnumValueUser>) -> SchemaEditError {
    let message = users
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ");
    SchemaEditError::EnumValueInUse {
        enum_name: enum_name.to_owned(),
        label: label.to_owned(),
        users,
        message,
    }
}

fn enum_in_use_error(enum_name: &str, users: Vec<EnumValueUser>) -> SchemaEditError {
    let message = users
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ");
    SchemaEditError::EnumInUse {
        enum_name: enum_name.to_owned(),
        users,
        message,
    }
}

/// The result of applying a schema command.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SchemaApplyResult {
    /// Values removed from records by a `RemoveField` command.
    pub removed_values: Vec<RemovedFieldValue>,
    /// Backup path relative to `.eostudio/backup/` staged for the next save.
    pub backup_path: Option<String>,
    /// The canonical schema source written by the command.
    pub schema_source: String,
}

/// A patch of top-level table display metadata (`label`, `singular`, `icon`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableMetadataPatch {
    pub label: Option<Option<String>>,
    pub singular: Option<Option<String>>,
    pub icon: Option<Option<String>>,
}

/// The layout file settings changed by [`SchemaCommand::set_layout_file_settings`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutFileSettings {
    pub file: Option<String>,
    pub split: Option<u32>,
    pub builds: Option<Vec<BuildKind>>,
}

/// A patch of editor hints applied by [`SchemaCommand::set_hints`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HintPatch {
    pub label: Option<Option<String>>,
    pub group: Option<Option<String>>,
    pub tab: Option<Option<String>>,
    pub help: Option<Option<String>>,
    pub unit: Option<Option<String>>,
    pub widget: Option<Option<String>>,
    pub tooltip: Option<bool>,
    pub short_label: Option<Option<String>>,
    pub columns: Option<Vec<String>>,
    pub order: Option<Option<i64>>,
    pub labels: Option<Vec<String>>,
}

/// Snapshot of the records of one schema table, used to revert a field removal.
#[derive(Debug, Clone, PartialEq, Default)]
struct TableSnapshot {
    table: Option<IndexMap<Key, Record>>,
    attached: Option<IndexMap<Key, Vec<Record>>>,
}

impl TableSnapshot {
    fn capture(project: &Project, table: &str) -> Self {
        Self {
            table: project.tables.get(table).cloned(),
            attached: project.attached.get(table).cloned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum SchemaOperation {
    AddField {
        parent: SchemaFieldPath,
        position: usize,
        field: Box<Field>,
        value: Value,
        /// Optional file layout that receives the new field at the end.
        layout: Option<String>,
    },
    /// Store a top-level field in at most one file layout, or in none.
    SetFieldLayout {
        path: SchemaFieldPath,
        format: Option<String>,
    },
    RenameField {
        path: SchemaFieldPath,
        new_name: String,
    },
    RemoveField {
        path: SchemaFieldPath,
    },
    ChangeType {
        path: SchemaFieldPath,
        new_type: FieldType,
        default: Option<DefaultValue>,
    },
    ChangeBounds {
        path: SchemaFieldPath,
        min: i64,
        max: i64,
    },
    SetDefault {
        path: SchemaFieldPath,
        default: Option<DefaultValue>,
    },
    SetFieldReserved {
        path: SchemaFieldPath,
        reserved: bool,
    },
    SetDescription {
        description: Option<String>,
    },
    SetMetadata {
        patch: TableMetadataPatch,
    },
    SetLayoutFileSettings {
        format: String,
        settings: LayoutFileSettings,
    },
    SetHints {
        path: SchemaFieldPath,
        hints: HintPatch,
    },
    SetRoles {
        path: SchemaFieldPath,
        roles: Vec<Role>,
    },
    SetRef {
        path: SchemaFieldPath,
        reference: Option<FieldRef>,
    },
    SetApplies {
        path: SchemaFieldPath,
        applies: Option<Condition>,
    },
    SetCases {
        path: SchemaFieldPath,
        cases: Vec<FieldCase>,
    },
    SetGroup {
        name: String,
        hints: Option<GroupHints>,
    },
    RenameGroup {
        old: String,
        new: String,
    },
    AddEnum {
        name: String,
        values: IndexMap<String, i64>,
    },
    RemoveEnum {
        name: String,
    },
    RenameEnum {
        old: String,
        new: String,
    },
    AddEnumValue {
        enum_name: String,
        label: String,
        value: i64,
    },
    RenameEnumValue {
        enum_name: String,
        old_label: String,
        new_label: String,
    },
    RemoveEnumValue {
        enum_name: String,
        label: String,
    },
    SetEnumValue {
        enum_name: String,
        label: String,
        value: i64,
    },
    SetEnumFlag {
        enum_name: String,
        flag: String,
        labels: Option<Vec<String>>,
    },
    SetEnumAttr {
        enum_name: String,
        label: String,
        attr: String,
        value: Option<EnumAttrValue>,
    },
    InsertLayoutItem {
        format: String,
        parent: Vec<usize>,
        index: usize,
        item: LayoutItem,
    },
    RemoveLayoutItem {
        format: String,
        path: Vec<usize>,
    },
    MoveLayoutItem {
        format: String,
        parent: Vec<usize>,
        from: usize,
        to: usize,
    },
    ChangeLayoutEncoding {
        format: String,
        path: Vec<usize>,
        encoding: Encoding,
    },
    SetLayoutItemField {
        format: String,
        path: Vec<usize>,
        field: Option<String>,
    },
    SetLayoutHeaderMagic {
        format: String,
        magic: Option<String>,
    },
    InsertLayoutHeaderItem {
        format: String,
        index: usize,
        item: HeaderItem,
    },
    RemoveLayoutHeaderItem {
        format: String,
        index: usize,
    },
    ChangeLayoutHeaderItem {
        format: String,
        index: usize,
        item: HeaderItem,
    },
    /// Replace the schema with a merged preset schema, adding defaults to
    /// existing records and validating every value against the new schema.
    UpdateFromPreset {
        after: Box<Schema>,
    },
    /// A map layer, tile-type or object-field edit (r12).
    Map(Box<MapOperation>),
}

/// One undoable schema refactor (M5 C1; DESIGN.md §4.8).
///
/// Build a command with one of the constructors (which capture the current
/// schema), call [`Self::apply`] to mutate the project and rebuild `refs`, and
/// [`Self::revert`] to restore the exact previous schema, source bytes and
/// affected record values.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaCommand {
    table: String,
    before_schema: Schema,
    before_source: Vec<u8>,
    operation: SchemaOperation,
    before_records: Option<TableSnapshot>,
    map_snapshot: Option<map_layers::MapSnapshot>,
    before_manifest_files: BTreeMap<String, BinaryFileMeta>,
}

/// The default binary encoding for a field type in a new layout item.
pub fn default_field_encoding(field: &Field) -> Option<Encoding> {
    fn scalar_for(max: i64) -> Encoding {
        let max = max.max(0);
        if max <= crate::schema::EO_CHAR_MAX {
            Encoding::Char
        } else if max <= crate::schema::EO_SHORT_MAX {
            Encoding::Short
        } else if max <= crate::schema::EO_THREE_MAX {
            Encoding::Three
        } else {
            Encoding::Int
        }
    }
    match &field.ty {
        FieldType::Int { max, .. } => Some(scalar_for(*max)),
        FieldType::Bool => Some(Encoding::Byte),
        FieldType::Enum { .. } => Some(Encoding::Char),
        FieldType::String { max_length } => Some(Encoding::String {
            length: crate::schema::StringLength::Prefix(if *max_length <= 252 {
                LengthPrefix::Char
            } else {
                LengthPrefix::Short
            }),
        }),
        FieldType::List { .. } | FieldType::Struct(_) => None,
    }
}

fn layout_settings_diff(schema: &Schema, format: &str, settings: &LayoutFileSettings) -> u8 {
    let Some(layout) = schema.layout(format) else {
        return 0;
    };
    let entry = crate::schema::file_entry_for_layout(schema, format, layout);
    let current_file = layout
        .file
        .clone()
        .or_else(|| entry.as_ref().map(|entry| entry.file.clone()));
    let current_split = layout
        .split
        .or_else(|| entry.as_ref().and_then(|entry| entry.split));
    let current_builds = crate::schema::resolved_builds(schema, format, layout);
    let mut mask = 0u8;
    if settings.file != current_file {
        mask |= 1;
    }
    if settings.split != current_split {
        mask |= 2;
    }
    if settings.builds.as_deref() != Some(current_builds.as_slice()) {
        mask |= 4;
    }
    mask
}

impl SchemaCommand {
    fn capture(project: &Project, table: &str) -> Result<(Schema, Vec<u8>), SchemaEditError> {
        let schema = project
            .schemas
            .get(table)
            .cloned()
            .ok_or_else(|| SchemaEditError::UnknownTable(table.to_owned()))?;
        let source = project
            .schema_files
            .get(table)
            .cloned()
            .unwrap_or_else(|| schema.to_toml().into_bytes());
        Ok((schema, source))
    }

    fn capture_map_project(
        project: &Project,
        table: &str,
    ) -> Result<(Schema, Vec<u8>, Option<map_layers::MapSnapshot>), SchemaEditError> {
        let (schema, source) = Self::capture(project, table)?;
        let snapshot = map_layers::MapSnapshot::capture(project, table);
        Ok((schema, source, snapshot))
    }

    fn from_operation(
        project: &Project,
        table: &str,
        operation: SchemaOperation,
    ) -> Result<Self, SchemaEditError> {
        let (before_schema, before_source, map_snapshot) =
            Self::capture_map_project(project, table)?;
        Ok(Self {
            table: table.to_owned(),
            before_schema,
            before_source,
            operation,
            before_records: None,
            map_snapshot,
            before_manifest_files: project.manifest.files.clone(),
        })
    }

    /// The table whose `schema/<table>.toml` this command edits.
    pub fn table(&self) -> &str {
        &self.table
    }

    /// Adds a field at `position` in the parent field list and gives every
    /// record the field's default value (`default` sets the schema default).
    pub fn add_field(
        project: &Project,
        table: &str,
        parent: impl Into<SchemaFieldPath>,
        position: usize,
        mut field: Field,
        default: Option<DefaultValue>,
    ) -> Result<Self, SchemaEditError> {
        let (before_schema, before_source, map_snapshot) =
            Self::capture_map_project(project, table)?;
        if field.name.trim().is_empty() {
            return Err(SchemaEditError::InvalidFieldName(field.name));
        }
        if let Some(default) = default {
            field.default = Some(default);
        }
        let value = match &field.default {
            Some(default) => value_from_default(default),
            None => type_default(&field.ty, &before_schema),
        };
        Ok(Self {
            table: table.to_owned(),
            before_schema,
            before_source,
            operation: SchemaOperation::AddField {
                parent: parent.into(),
                position,
                field: Box::new(field),
                value,
                layout: None,
            },
            before_records: None,
            map_snapshot,
            before_manifest_files: project.manifest.files.clone(),
        })
    }

    /// Like [`add_field`](Self::add_field), and optionally appends the field to a
    /// file layout so it is exported there.
    #[allow(clippy::too_many_arguments)]
    pub fn add_field_with_layout(
        project: &Project,
        table: &str,
        parent: impl Into<SchemaFieldPath>,
        position: usize,
        mut field: Field,
        default: Option<DefaultValue>,
        layout: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        let (before_schema, before_source, map_snapshot) =
            Self::capture_map_project(project, table)?;
        if field.name.trim().is_empty() {
            return Err(SchemaEditError::InvalidFieldName(field.name));
        }
        if let Some(default) = default {
            field.default = Some(default);
        }
        let value = match &field.default {
            Some(default) => value_from_default(default),
            None => type_default(&field.ty, &before_schema),
        };
        Ok(Self {
            table: table.to_owned(),
            before_schema,
            before_source,
            operation: SchemaOperation::AddField {
                parent: parent.into(),
                position,
                field: Box::new(field),
                value,
                layout,
            },
            before_records: None,
            map_snapshot,
            before_manifest_files: project.manifest.files.clone(),
        })
    }

    /// Sets the single file layout that stores a top-level field, or removes
    /// it from every layout.
    pub fn set_field_layout(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        format: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetFieldLayout {
                path: path.into(),
                format,
            },
        )
    }

    /// Renames a field and rewrites record keys, conditions, `columns`, refs
    /// and layout bindings in its scope.
    pub fn rename_field(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        new_name: impl Into<String>,
    ) -> Result<Self, SchemaEditError> {
        let new_name = new_name.into();
        if new_name.trim().is_empty() {
            return Err(SchemaEditError::InvalidFieldName(new_name));
        }
        Self::from_operation(
            project,
            table,
            SchemaOperation::RenameField {
                path: path.into(),
                new_name,
            },
        )
    }

    /// Removes a field, returning and backing up the removed record values.
    pub fn remove_field(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
    ) -> Result<Self, SchemaEditError> {
        let (before_schema, before_source, map_snapshot) =
            Self::capture_map_project(project, table)?;
        if before_schema.table.is_empty() {
            return Err(SchemaEditError::UnknownTable(table.to_owned()));
        }
        let snapshot = TableSnapshot::capture(project, table);
        Ok(Self {
            table: table.to_owned(),
            before_schema,
            before_source,
            operation: SchemaOperation::RemoveField { path: path.into() },
            before_records: Some(snapshot),
            map_snapshot,
            before_manifest_files: project.manifest.files.clone(),
        })
    }

    /// Changes a field's type after validating every record value.
    pub fn change_type(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        new_type: FieldType,
        default: Option<DefaultValue>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::ChangeType {
                path: path.into(),
                new_type,
                default,
            },
        )
    }

    /// Changes an int field's bounds after validating every record value.
    pub fn change_bounds(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        min: i64,
        max: i64,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::ChangeBounds {
                path: path.into(),
                min,
                max,
            },
        )
    }

    pub fn set_default(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        default: Option<DefaultValue>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetDefault {
                path: path.into(),
                default,
            },
        )
    }

    pub fn set_field_reserved(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        reserved: bool,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetFieldReserved {
                path: path.into(),
                reserved,
            },
        )
    }

    pub fn set_description(
        project: &Project,
        table: &str,
        description: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetDescription { description },
        )
    }

    pub fn set_metadata(
        project: &Project,
        table: &str,
        patch: TableMetadataPatch,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(project, table, SchemaOperation::SetMetadata { patch })
    }

    pub fn set_label(
        project: &Project,
        table: &str,
        label: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::set_metadata(
            project,
            table,
            TableMetadataPatch {
                label: Some(label),
                ..TableMetadataPatch::default()
            },
        )
    }

    pub fn set_singular(
        project: &Project,
        table: &str,
        singular: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::set_metadata(
            project,
            table,
            TableMetadataPatch {
                singular: Some(singular),
                ..TableMetadataPatch::default()
            },
        )
    }

    pub fn set_icon(
        project: &Project,
        table: &str,
        icon: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::set_metadata(
            project,
            table,
            TableMetadataPatch {
                icon: Some(icon),
                ..TableMetadataPatch::default()
            },
        )
    }

    pub fn set_layout_file_settings(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        settings: LayoutFileSettings,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetLayoutFileSettings {
                format: format.into(),
                settings,
            },
        )
    }

    pub fn set_hints(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        hints: HintPatch,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetHints {
                path: path.into(),
                hints,
            },
        )
    }

    pub fn set_roles(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        roles: Vec<Role>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetRoles {
                path: path.into(),
                roles,
            },
        )
    }

    pub fn set_ref(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        reference: Option<FieldRef>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetRef {
                path: path.into(),
                reference,
            },
        )
    }

    pub fn set_applies(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        applies: Option<Condition>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetApplies {
                path: path.into(),
                applies,
            },
        )
    }

    pub fn set_cases(
        project: &Project,
        table: &str,
        path: impl Into<SchemaFieldPath>,
        cases: Vec<FieldCase>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetCases {
                path: path.into(),
                cases,
            },
        )
    }

    pub fn set_group(
        project: &Project,
        table: &str,
        name: impl Into<String>,
        hints: Option<GroupHints>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetGroup {
                name: name.into(),
                hints,
            },
        )
    }

    pub fn rename_group(
        project: &Project,
        table: &str,
        old: impl Into<String>,
        new: impl Into<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::RenameGroup {
                old: old.into(),
                new: new.into(),
            },
        )
    }

    pub fn add_enum(
        project: &Project,
        table: &str,
        name: impl Into<String>,
        values: IndexMap<String, i64>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::AddEnum {
                name: name.into(),
                values,
            },
        )
    }

    pub fn remove_enum(
        project: &Project,
        table: &str,
        name: impl Into<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::RemoveEnum { name: name.into() },
        )
    }

    pub fn rename_enum(
        project: &Project,
        table: &str,
        old: impl Into<String>,
        new: impl Into<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::RenameEnum {
                old: old.into(),
                new: new.into(),
            },
        )
    }

    pub fn add_enum_value(
        project: &Project,
        table: &str,
        enum_name: impl Into<String>,
        label: impl Into<String>,
        value: i64,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::AddEnumValue {
                enum_name: enum_name.into(),
                label: label.into(),
                value,
            },
        )
    }

    pub fn rename_enum_value(
        project: &Project,
        table: &str,
        enum_name: impl Into<String>,
        old_label: impl Into<String>,
        new_label: impl Into<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::RenameEnumValue {
                enum_name: enum_name.into(),
                old_label: old_label.into(),
                new_label: new_label.into(),
            },
        )
    }

    pub fn remove_enum_value(
        project: &Project,
        table: &str,
        enum_name: impl Into<String>,
        label: impl Into<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::RemoveEnumValue {
                enum_name: enum_name.into(),
                label: label.into(),
            },
        )
    }

    pub fn set_enum_value(
        project: &Project,
        table: &str,
        enum_name: impl Into<String>,
        label: impl Into<String>,
        value: i64,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetEnumValue {
                enum_name: enum_name.into(),
                label: label.into(),
                value,
            },
        )
    }

    pub fn set_enum_flag(
        project: &Project,
        table: &str,
        enum_name: impl Into<String>,
        flag: impl Into<String>,
        labels: Option<Vec<String>>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetEnumFlag {
                enum_name: enum_name.into(),
                flag: flag.into(),
                labels,
            },
        )
    }

    pub fn set_enum_attr(
        project: &Project,
        table: &str,
        enum_name: impl Into<String>,
        label: impl Into<String>,
        attr: impl Into<String>,
        value: Option<EnumAttrValue>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetEnumAttr {
                enum_name: enum_name.into(),
                label: label.into(),
                attr: attr.into(),
                value,
            },
        )
    }

    pub fn insert_layout_item(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        parent: Vec<usize>,
        index: usize,
        item: LayoutItem,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::InsertLayoutItem {
                format: format.into(),
                parent,
                index,
                item,
            },
        )
    }

    pub fn remove_layout_item(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        path: Vec<usize>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::RemoveLayoutItem {
                format: format.into(),
                path,
            },
        )
    }

    pub fn move_layout_item(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        parent: Vec<usize>,
        from: usize,
        to: usize,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::MoveLayoutItem {
                format: format.into(),
                parent,
                from,
                to,
            },
        )
    }

    pub fn change_layout_encoding(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        path: Vec<usize>,
        encoding: Encoding,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::ChangeLayoutEncoding {
                format: format.into(),
                path,
                encoding,
            },
        )
    }

    pub fn set_layout_item_field(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        path: Vec<usize>,
        field: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetLayoutItemField {
                format: format.into(),
                path,
                field,
            },
        )
    }

    /// Sets the `reserved` flag of the field bound to a layout item.
    pub fn set_layout_item_reserved(
        project: &Project,
        table: &str,
        format: &str,
        path: Vec<usize>,
        reserved: bool,
    ) -> Result<Self, SchemaEditError> {
        let schema = project
            .schemas
            .get(table)
            .ok_or_else(|| SchemaEditError::UnknownTable(table.to_owned()))?;
        let field_path = layout_item_field_path(schema, format, &path).ok_or_else(|| {
            SchemaEditError::UnknownLayoutItem {
                format: format.to_owned(),
                path,
            }
        })?;
        Self::set_field_reserved(project, table, field_path, reserved)
    }

    pub fn set_layout_header_magic(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        magic: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::SetLayoutHeaderMagic {
                format: format.into(),
                magic: magic.filter(|text| !text.is_empty()),
            },
        )
    }

    pub fn insert_layout_header_item(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        index: usize,
        item: HeaderItem,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::InsertLayoutHeaderItem {
                format: format.into(),
                index,
                item,
            },
        )
    }

    pub fn remove_layout_header_item(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        index: usize,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::RemoveLayoutHeaderItem {
                format: format.into(),
                index,
            },
        )
    }

    pub fn change_layout_header_item(
        project: &Project,
        table: &str,
        format: impl Into<String>,
        index: usize,
        item: HeaderItem,
    ) -> Result<Self, SchemaEditError> {
        Self::from_operation(
            project,
            table,
            SchemaOperation::ChangeLayoutHeaderItem {
                format: format.into(),
                index,
                item,
            },
        )
    }

    /// Replaces this schema with a merged preset schema as one command,
    /// updating existing records to the new fields and validating them.
    pub fn update_from_preset(
        project: &Project,
        table: &str,
        after: Schema,
    ) -> Result<Self, SchemaEditError> {
        let (before_schema, before_source, map_snapshot) =
            Self::capture_map_project(project, table)?;
        let snapshot = TableSnapshot::capture(project, table);
        Ok(Self {
            table: table.to_owned(),
            before_schema,
            before_source,
            operation: SchemaOperation::UpdateFromPreset {
                after: Box::new(after),
            },
            before_records: Some(snapshot),
            map_snapshot,
            before_manifest_files: project.manifest.files.clone(),
        })
    }

    /// A human-readable caption for Edit > Undo/Redo.
    pub fn label(&self) -> String {
        let field = |path: &SchemaFieldPath| path.to_string();
        match &self.operation {
            SchemaOperation::AddField {
                parent, field: new, ..
            } => {
                let mut path = parent.segments().to_vec();
                path.push(new.name.clone());
                format!("Add field {}", path.join("."))
            }
            SchemaOperation::SetFieldLayout { path, format } => match format {
                Some(format) => format!("Store {} in {format}", field(path)),
                None => format!("Stop exporting {}", field(path)),
            },
            SchemaOperation::RenameField { path, new_name } => {
                let mut old = path.segments().to_vec();
                old.pop();
                old.push(new_name.clone());
                format!("Rename field {} to {}", field(path), old.join("."))
            }
            SchemaOperation::RemoveField { path } => format!("Remove field {}", field(path)),
            SchemaOperation::ChangeType { path, .. } => {
                format!("Change type of {}", field(path))
            }
            SchemaOperation::ChangeBounds { path, .. } => {
                format!("Change bounds of {}", field(path))
            }
            SchemaOperation::SetDefault { path, .. } => {
                format!("Change default of {}", field(path))
            }
            SchemaOperation::SetFieldReserved { path, reserved } => {
                if *reserved {
                    format!("Mark {} reserved", field(path))
                } else {
                    format!("Unmark {} reserved", field(path))
                }
            }
            SchemaOperation::SetDescription { .. } => "Edit schema description".to_owned(),
            SchemaOperation::SetMetadata { patch } => {
                if patch.label.is_some() {
                    "Edit table name".to_owned()
                } else if patch.singular.is_some() {
                    "Edit record name".to_owned()
                } else if patch.icon.is_some() {
                    "Edit table icon".to_owned()
                } else {
                    "Edit table metadata".to_owned()
                }
            }
            SchemaOperation::SetLayoutFileSettings { format, .. } => {
                format!("Edit {format} file settings")
            }
            SchemaOperation::SetHints { path, .. } => format!("Edit hints of {}", field(path)),
            SchemaOperation::SetRoles { path, .. } => format!("Edit roles of {}", field(path)),
            SchemaOperation::SetRef { path, .. } => format!("Edit reference of {}", field(path)),
            SchemaOperation::SetApplies { path, .. } => {
                format!("Edit applies of {}", field(path))
            }
            SchemaOperation::SetCases { path, .. } => format!("Edit cases of {}", field(path)),
            SchemaOperation::SetGroup { name, hints } => {
                if hints.is_some() {
                    format!("Edit group {name}")
                } else {
                    format!("Remove group {name}")
                }
            }
            SchemaOperation::RenameGroup { old, new } => format!("Rename group {old} to {new}"),
            SchemaOperation::AddEnum { name, .. } => format!("Add enum {name}"),
            SchemaOperation::RemoveEnum { name } => format!("Remove enum {name}"),
            SchemaOperation::RenameEnum { old, new } => format!("Rename enum {old} to {new}"),
            SchemaOperation::AddEnumValue {
                enum_name, label, ..
            } => format!("Add {enum_name}.{label}"),
            SchemaOperation::RenameEnumValue {
                enum_name,
                old_label,
                new_label,
            } => format!("Rename {enum_name}.{old_label} to {new_label}"),
            SchemaOperation::RemoveEnumValue {
                enum_name, label, ..
            } => format!("Remove {enum_name}.{label}"),
            SchemaOperation::SetEnumValue {
                enum_name, label, ..
            } => format!("Change value of {enum_name}.{label}"),
            SchemaOperation::SetEnumFlag {
                enum_name,
                flag,
                labels,
            } => {
                if labels.is_some() {
                    format!("Edit flag {enum_name}.{flag}")
                } else {
                    format!("Remove flag {enum_name}.{flag}")
                }
            }
            SchemaOperation::SetEnumAttr {
                enum_name,
                label,
                attr,
                value,
            } => {
                if value.is_some() {
                    format!("Edit {enum_name}.{label}.{attr}")
                } else {
                    format!("Remove {enum_name}.{label}.{attr}")
                }
            }
            SchemaOperation::InsertLayoutItem { format, .. } => {
                format!("Insert layout item in {format}")
            }
            SchemaOperation::RemoveLayoutItem { format, .. } => {
                format!("Remove layout item from {format}")
            }
            SchemaOperation::MoveLayoutItem { format, .. } => {
                format!("Move layout item in {format}")
            }
            SchemaOperation::ChangeLayoutEncoding { format, path, .. } => {
                format!(
                    "Change encoding of layout item {} in {format}",
                    format_path(path)
                )
            }
            SchemaOperation::SetLayoutItemField {
                format,
                path,
                field,
            } => match field {
                Some(name) => format!(
                    "Bind layout item {} to {name} in {format}",
                    format_path(path)
                ),
                None => format!("Unbind layout item {} in {format}", format_path(path)),
            },
            SchemaOperation::SetLayoutHeaderMagic { format, .. } => {
                format!("Edit header magic of {format}")
            }
            SchemaOperation::InsertLayoutHeaderItem { format, index, .. } => {
                format!("Insert header item {index} in {format}")
            }
            SchemaOperation::RemoveLayoutHeaderItem { format, index } => {
                format!("Remove header item {index} in {format}")
            }
            SchemaOperation::ChangeLayoutHeaderItem { format, index, .. } => {
                format!("Edit header item {index} in {format}")
            }
            SchemaOperation::UpdateFromPreset { .. } => "Update schema from preset".to_owned(),
            SchemaOperation::Map(operation) => map_layers::operation_label(operation),
        }
    }

    /// Record field paths whose values or bindings this command touches.
    /// Open record-editor undo entries referring to these paths must be dropped
    /// when the schema change is applied or undone.
    /// Whether this command only edits metadata that does not appear in the
    /// project tree or change any reference index entries.
    pub fn is_metadata_only(&self) -> bool {
        matches!(
            self.operation,
            SchemaOperation::SetDescription { .. }
                | SchemaOperation::SetHints { .. }
                | SchemaOperation::SetDefault { .. }
                | SchemaOperation::SetApplies { .. }
                | SchemaOperation::SetFieldReserved { .. }
                | SchemaOperation::SetGroup { .. }
                | SchemaOperation::RenameGroup { .. }
                | SchemaOperation::ChangeBounds { .. }
        )
    }

    /// The smallest schema-document refresh that shows the result of this
    /// command. Group metadata still needs the full refresh because it can
    /// change the group option list and group grid; defaults, bounds and
    /// conditions need it because the Sample Record page encodes with them.
    pub fn refresh_kind(&self) -> SchemaRefresh {
        match &self.operation {
            SchemaOperation::SetDescription { .. } => SchemaRefresh::Description,
            SchemaOperation::SetHints { path, hints } if hints.group.is_none() => {
                SchemaRefresh::Field(path.clone())
            }
            _ => SchemaRefresh::Full,
        }
    }

    pub fn touched_fields(&self) -> Vec<SchemaFieldPath> {
        let mut out = Vec::new();
        match &self.operation {
            SchemaOperation::AddField {
                parent, field: new, ..
            } => {
                let mut path = parent.segments().to_vec();
                path.push(new.name.clone());
                out.push(SchemaFieldPath(path));
            }
            SchemaOperation::SetFieldLayout { path, .. } => out.push(path.clone()),
            SchemaOperation::RenameField { path, new_name } => {
                out.push(path.clone());
                let mut renamed = path.segments().to_vec();
                if let Some(last) = renamed.last_mut() {
                    *last = new_name.clone();
                }
                out.push(SchemaFieldPath(renamed));
            }
            SchemaOperation::RemoveField { path }
            | SchemaOperation::ChangeType { path, .. }
            | SchemaOperation::ChangeBounds { path, .. }
            | SchemaOperation::SetDefault { path, .. }
            | SchemaOperation::SetFieldReserved { path, .. }
            | SchemaOperation::SetHints { path, .. }
            | SchemaOperation::SetRoles { path, .. }
            | SchemaOperation::SetRef { path, .. }
            | SchemaOperation::SetApplies { path, .. }
            | SchemaOperation::SetCases { path, .. } => out.push(path.clone()),
            SchemaOperation::RenameEnumValue { enum_name, .. }
            | SchemaOperation::RenameEnum { old: enum_name, .. }
            | SchemaOperation::RemoveEnumValue { enum_name, .. } => {
                collect_enum_field_paths(&self.before_schema.fields, enum_name, &[], &mut out);
            }
            SchemaOperation::UpdateFromPreset { after } => {
                let mut names: BTreeSet<String> = BTreeSet::new();
                for field in self.before_schema.fields.iter().chain(after.fields.iter()) {
                    names.insert(field.name.clone());
                }
                for name in names {
                    out.push(SchemaFieldPath(vec![name]));
                }
            }
            _ => {}
        }
        out
    }
}

impl SchemaCommand {
    /// Merges a consecutive text hint or description edit into this command:
    /// the earlier `before_schema` is kept so one undo restores the original
    /// text. Returns false when the two commands are not a typing pair.
    pub fn try_merge_text_edit(&mut self, previous: &SchemaCommand) -> bool {
        if self.table != previous.table
            || self.before_records.is_some()
            || previous.before_records.is_some()
        {
            return false;
        }
        let mergeable = match (&previous.operation, &self.operation) {
            (SchemaOperation::SetDescription { .. }, SchemaOperation::SetDescription { .. }) => {
                true
            }
            (
                SchemaOperation::SetMetadata { patch: last },
                SchemaOperation::SetMetadata { patch: next },
            ) => {
                last.label.is_some() && next.label.is_some()
                    || last.singular.is_some() && next.singular.is_some()
            }
            (
                SchemaOperation::SetHints { path: last, .. },
                SchemaOperation::SetHints { path: next, .. },
            ) => last == next,
            (
                SchemaOperation::SetLayoutFileSettings {
                    format: last_format,
                    settings: last,
                },
                SchemaOperation::SetLayoutFileSettings {
                    format: next_format,
                    settings: next,
                },
            ) if last_format == next_format => {
                let previous_mask =
                    layout_settings_diff(&previous.before_schema, last_format, last);
                let next_mask = layout_settings_diff(&self.before_schema, next_format, next);
                previous_mask != 0 && previous_mask == next_mask
            }
            _ => false,
        };
        if !mergeable {
            return false;
        }
        self.before_schema = previous.before_schema.clone();
        self.before_source = previous.before_source.clone();
        self.before_manifest_files = previous.before_manifest_files.clone();
        true
    }

    /// Applies this command to `project`, rebuilding `refs` afterwards.
    ///
    /// On error nothing is changed. Schema validation re-parses the canonical
    /// TOML so errors carry `schema/<table>.toml:line:column`.
    pub fn apply(
        &self,
        project: &mut Project,
        refs: &mut RefIndex,
    ) -> Result<SchemaApplyResult, SchemaEditError> {
        let mut candidate = self.before_schema.clone();
        let mut result = SchemaApplyResult::default();

        match &self.operation {
            SchemaOperation::UpdateFromPreset { after } => {
                candidate = (**after).clone();
            }
            SchemaOperation::Map(operation) => {
                map_layers::apply_to_schema(operation, &self.before_schema, &mut candidate)?;
            }
            SchemaOperation::AddField {
                parent,
                position,
                field,
                layout,
                ..
            } => {
                let target = parent_fields_mut(&mut candidate.fields, parent.segments())
                    .ok_or_else(|| SchemaEditError::UnknownField {
                        table: self.table.clone(),
                        path: parent.to_string(),
                    })?;
                if target.iter().any(|item| item.name == field.name) {
                    return Err(SchemaEditError::FieldExists {
                        table: self.table.clone(),
                        path: field.name.clone(),
                    });
                }
                if *position > target.len() {
                    return Err(SchemaEditError::InvalidPosition {
                        table: self.table.clone(),
                        position: *position,
                        len: target.len(),
                    });
                }
                target.insert(*position, (**field).clone());
                if let Some(format) = layout {
                    let layout_def = candidate.layouts.get_mut(format).ok_or_else(|| {
                        SchemaEditError::UnknownLayout {
                            table: self.table.clone(),
                            format: format.clone(),
                        }
                    })?;
                    let encoding = default_field_encoding(field).ok_or_else(|| {
                        SchemaEditError::UnknownLayout {
                            table: self.table.clone(),
                            format: format.clone(),
                        }
                    })?;
                    let item = LayoutItem {
                        field: Some(field.name.clone()),
                        encoding,
                        span: None,
                    };
                    if layout_def.kind == crate::schema::LayoutKind::Single
                        && parent.segments().is_empty()
                    {
                        layout_def.header.fields.push(item);
                    } else {
                        let target_items =
                            layout_scope_for_parent_mut(&mut layout_def.items, parent.segments())
                                .ok_or_else(|| SchemaEditError::UnknownField {
                                table: self.table.clone(),
                                path: parent.to_string(),
                            })?;
                        target_items.push(item);
                    }
                }
            }
            SchemaOperation::SetFieldLayout { path, format } => {
                if path.segments().len() != 1 {
                    return Err(SchemaEditError::UnknownField {
                        table: self.table.clone(),
                        path: path.to_string(),
                    });
                }
                let field_name = path.segments()[0].clone();
                let field = candidate
                    .fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .cloned()
                    .ok_or_else(|| SchemaEditError::UnknownField {
                        table: self.table.clone(),
                        path: path.to_string(),
                    })?;
                for layout in candidate.layouts.values_mut() {
                    remove_layout_field_refs(
                        &mut layout.items,
                        &self.before_schema.fields,
                        path.segments(),
                    );
                    remove_layout_field_refs(
                        &mut layout.header.fields,
                        &self.before_schema.fields,
                        path.segments(),
                    );
                }
                if let Some(format) = format {
                    let layout_def = candidate.layouts.get_mut(format).ok_or_else(|| {
                        SchemaEditError::UnknownLayout {
                            table: self.table.clone(),
                            format: format.clone(),
                        }
                    })?;
                    let encoding = default_field_encoding(&field).ok_or_else(|| {
                        SchemaEditError::UnknownLayout {
                            table: self.table.clone(),
                            format: format.clone(),
                        }
                    })?;
                    let item = LayoutItem {
                        field: Some(field.name.clone()),
                        encoding,
                        span: None,
                    };
                    if layout_def.kind == crate::schema::LayoutKind::Single {
                        layout_def.header.fields.push(item);
                    } else {
                        layout_def.items.push(item);
                    }
                }
            }
            SchemaOperation::RenameField { path, new_name } => {
                rename_field_schema(&mut candidate, path.segments(), new_name, &self.table)?;
                for layout in candidate.layouts.values_mut() {
                    rename_layout_field_refs(
                        &mut layout.items,
                        &self.before_schema.fields,
                        path.segments(),
                        new_name,
                    );
                    rename_layout_field_refs(
                        &mut layout.header.fields,
                        &self.before_schema.fields,
                        path.segments(),
                        new_name,
                    );
                }
            }
            SchemaOperation::RemoveField { path } => {
                remove_field_schema(&mut candidate, path.segments(), &self.table)?;
                for layout in candidate.layouts.values_mut() {
                    remove_layout_field_refs(
                        &mut layout.items,
                        &self.before_schema.fields,
                        path.segments(),
                    );
                    remove_layout_field_refs(
                        &mut layout.header.fields,
                        &self.before_schema.fields,
                        path.segments(),
                    );
                }
            }
            SchemaOperation::ChangeType {
                path,
                new_type,
                default,
            } => {
                let field =
                    locate_field_mut(&mut candidate.fields, path.segments()).ok_or_else(|| {
                        SchemaEditError::UnknownField {
                            table: self.table.clone(),
                            path: path.to_string(),
                        }
                    })?;
                field.ty = new_type.clone();
                field.default = default.clone();
                if !matches!(new_type, FieldType::List { .. }) {
                    field.element_reference = None;
                }
            }
            SchemaOperation::ChangeBounds { path, min, max } => {
                let field =
                    locate_field_mut(&mut candidate.fields, path.segments()).ok_or_else(|| {
                        SchemaEditError::UnknownField {
                            table: self.table.clone(),
                            path: path.to_string(),
                        }
                    })?;
                let FieldType::Int {
                    min: old_min,
                    max: old_max,
                } = &mut field.ty
                else {
                    return Err(SchemaEditError::UnknownField {
                        table: self.table.clone(),
                        path: format!("{} (not an int field)", path),
                    });
                };
                *old_min = *min;
                *old_max = *max;
            }
            SchemaOperation::SetDefault { path, default } => {
                let field =
                    locate_field_mut(&mut candidate.fields, path.segments()).ok_or_else(|| {
                        SchemaEditError::UnknownField {
                            table: self.table.clone(),
                            path: path.to_string(),
                        }
                    })?;
                field.default = default.clone();
            }
            SchemaOperation::SetFieldReserved { path, reserved } => {
                let field =
                    locate_field_mut(&mut candidate.fields, path.segments()).ok_or_else(|| {
                        SchemaEditError::UnknownField {
                            table: self.table.clone(),
                            path: path.to_string(),
                        }
                    })?;
                field.reserved = *reserved;
            }
            SchemaOperation::SetDescription { description } => {
                candidate.description = description.clone();
            }
            SchemaOperation::SetMetadata { patch } => {
                if let Some(label) = &patch.label {
                    candidate.label = label.clone();
                }
                if let Some(singular) = &patch.singular {
                    candidate.singular = singular.clone();
                }
                if let Some(icon) = &patch.icon {
                    candidate.icon = icon.clone();
                }
            }
            SchemaOperation::SetLayoutFileSettings { format, settings } => {
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                layout.file = settings.file.clone();
                layout.split = settings.split;
                layout.builds = settings.builds.clone();
            }
            SchemaOperation::SetHints { path, hints } => {
                let field =
                    locate_field_mut(&mut candidate.fields, path.segments()).ok_or_else(|| {
                        SchemaEditError::UnknownField {
                            table: self.table.clone(),
                            path: path.to_string(),
                        }
                    })?;
                apply_hint_patch(&mut field.hints, hints);
            }
            SchemaOperation::SetRoles { path, roles } => {
                let field =
                    locate_field_mut(&mut candidate.fields, path.segments()).ok_or_else(|| {
                        SchemaEditError::UnknownField {
                            table: self.table.clone(),
                            path: path.to_string(),
                        }
                    })?;
                field.roles = roles.clone();
            }
            SchemaOperation::SetRef { path, reference } => {
                let field =
                    locate_field_mut(&mut candidate.fields, path.segments()).ok_or_else(|| {
                        SchemaEditError::UnknownField {
                            table: self.table.clone(),
                            path: path.to_string(),
                        }
                    })?;
                field.reference = reference.clone();
            }
            SchemaOperation::SetApplies { path, applies } => {
                let field =
                    locate_field_mut(&mut candidate.fields, path.segments()).ok_or_else(|| {
                        SchemaEditError::UnknownField {
                            table: self.table.clone(),
                            path: path.to_string(),
                        }
                    })?;
                field.hints.applies = applies.clone();
            }
            SchemaOperation::SetCases { path, cases } => {
                let field =
                    locate_field_mut(&mut candidate.fields, path.segments()).ok_or_else(|| {
                        SchemaEditError::UnknownField {
                            table: self.table.clone(),
                            path: path.to_string(),
                        }
                    })?;
                field.hints.cases = cases.clone();
            }
            SchemaOperation::SetGroup { name, hints } => {
                if let Some(hints) = hints {
                    candidate.groups.insert(name.clone(), hints.clone());
                } else {
                    candidate.groups.shift_remove(name);
                }
            }
            SchemaOperation::RenameGroup { old, new } => {
                rename_group_schema(&mut candidate, old, new, &self.table)?;
            }
            SchemaOperation::AddEnum { name, values } => {
                if candidate.enums.contains_key(name) {
                    return Err(SchemaEditError::EnumExists {
                        table: self.table.clone(),
                        enum_name: name.clone(),
                    });
                }
                candidate.enums.insert(
                    name.clone(),
                    EnumDef {
                        values: values.clone(),
                        flags: IndexMap::new(),
                        attrs: IndexMap::new(),
                    },
                );
            }
            SchemaOperation::RemoveEnum { name } => {
                if !candidate.enums.contains_key(name) {
                    return Err(SchemaEditError::UnknownEnum {
                        table: self.table.clone(),
                        enum_name: name.clone(),
                    });
                }
                let users = collect_enum_field_users(&self.before_schema, name);
                if !users.is_empty() {
                    return Err(enum_in_use_error(name, users));
                }
                candidate.enums.shift_remove(name);
            }
            SchemaOperation::RenameEnum { old, new } => {
                rename_enum_schema(&mut candidate, old, new, &self.table)?;
            }
            SchemaOperation::AddEnumValue {
                enum_name,
                label,
                value,
            } => {
                let def = candidate.enums.get_mut(enum_name).ok_or_else(|| {
                    SchemaEditError::UnknownEnum {
                        table: self.table.clone(),
                        enum_name: enum_name.clone(),
                    }
                })?;
                if def.values.contains_key(label) {
                    return Err(SchemaEditError::EnumValueExists {
                        enum_name: enum_name.clone(),
                        label: label.clone(),
                    });
                }
                def.values.insert(label.clone(), *value);
            }
            SchemaOperation::RenameEnumValue {
                enum_name,
                old_label,
                new_label,
            } => {
                rename_enum_value_schema(
                    &mut candidate,
                    enum_name,
                    old_label,
                    new_label,
                    &self.table,
                )?;
            }
            SchemaOperation::RemoveEnumValue { enum_name, label } => {
                if !candidate
                    .enums
                    .get(enum_name)
                    .is_some_and(|def| def.values.contains_key(label))
                {
                    return Err(SchemaEditError::UnknownEnumValue {
                        enum_name: enum_name.clone(),
                        label: label.clone(),
                    });
                }
                let users =
                    collect_enum_value_users(project, &self.before_schema, enum_name, label);
                if !users.is_empty() {
                    return Err(enum_users_error(enum_name, label, users));
                }
                // Flags and attrs belong to the enum value and are removed with it.
                if let Some(def) = candidate.enums.get_mut(enum_name) {
                    def.values.shift_remove(label);
                    def.attrs.shift_remove(label);
                    for members in def.flags.values_mut() {
                        members.retain(|member| member != label);
                    }
                    def.flags.retain(|_, members| !members.is_empty());
                }
            }
            SchemaOperation::SetEnumValue {
                enum_name,
                label,
                value,
            } => {
                let def = candidate.enums.get_mut(enum_name).ok_or_else(|| {
                    SchemaEditError::UnknownEnum {
                        table: self.table.clone(),
                        enum_name: enum_name.clone(),
                    }
                })?;
                let entry =
                    def.values
                        .get_mut(label)
                        .ok_or_else(|| SchemaEditError::UnknownEnumValue {
                            enum_name: enum_name.clone(),
                            label: label.clone(),
                        })?;
                *entry = *value;
            }
            SchemaOperation::SetEnumFlag {
                enum_name,
                flag,
                labels,
            } => {
                let def = candidate.enums.get_mut(enum_name).ok_or_else(|| {
                    SchemaEditError::UnknownEnum {
                        table: self.table.clone(),
                        enum_name: enum_name.clone(),
                    }
                })?;
                match labels {
                    Some(labels) => {
                        def.flags.insert(flag.clone(), labels.clone());
                    }
                    None => {
                        def.flags.shift_remove(flag);
                    }
                }
            }
            SchemaOperation::SetEnumAttr {
                enum_name,
                label,
                attr,
                value,
            } => {
                let def = candidate.enums.get_mut(enum_name).ok_or_else(|| {
                    SchemaEditError::UnknownEnum {
                        table: self.table.clone(),
                        enum_name: enum_name.clone(),
                    }
                })?;
                match value {
                    Some(value) => {
                        def.attrs
                            .entry(label.clone())
                            .or_default()
                            .insert(attr.clone(), value.clone());
                    }
                    None => {
                        if let Some(attrs) = def.attrs.get_mut(label) {
                            attrs.shift_remove(attr);
                            if attrs.is_empty() {
                                def.attrs.shift_remove(label);
                            }
                        }
                    }
                }
            }
            SchemaOperation::InsertLayoutItem {
                format,
                parent,
                index,
                item,
            } => {
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                let scope = layout_items_scope_mut(&mut layout.items, parent).ok_or_else(|| {
                    SchemaEditError::UnknownLayoutItem {
                        format: format.clone(),
                        path: parent.clone(),
                    }
                })?;
                if *index > scope.len() {
                    return Err(SchemaEditError::InvalidLayoutPosition {
                        format: format.clone(),
                        index: *index,
                        len: scope.len(),
                    });
                }
                let mut item = item.clone();
                item.span = None;
                scope.insert(*index, item);
            }
            SchemaOperation::RemoveLayoutItem { format, path } => {
                if path.is_empty() {
                    return Err(SchemaEditError::UnknownLayoutItem {
                        format: format.clone(),
                        path: path.clone(),
                    });
                }
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                let (index, parent) = path
                    .split_last()
                    .map(|(index, parent)| (*index, parent.to_vec()))
                    .ok_or_else(|| SchemaEditError::UnknownLayoutItem {
                        format: format.clone(),
                        path: path.clone(),
                    })?;
                let scope =
                    layout_items_scope_mut(&mut layout.items, &parent).ok_or_else(|| {
                        SchemaEditError::UnknownLayoutItem {
                            format: format.clone(),
                            path: parent.clone(),
                        }
                    })?;
                if index >= scope.len() {
                    return Err(SchemaEditError::UnknownLayoutItem {
                        format: format.clone(),
                        path: path.clone(),
                    });
                }
                scope.remove(index);
                prune_unused_lengths(scope);
            }
            SchemaOperation::MoveLayoutItem {
                format,
                parent,
                from,
                to,
            } => {
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                let scope = layout_items_scope_mut(&mut layout.items, parent).ok_or_else(|| {
                    SchemaEditError::UnknownLayoutItem {
                        format: format.clone(),
                        path: parent.clone(),
                    }
                })?;
                if *from >= scope.len() {
                    return Err(SchemaEditError::InvalidLayoutPosition {
                        format: format.clone(),
                        index: *from,
                        len: scope.len(),
                    });
                }
                if *to >= scope.len() {
                    return Err(SchemaEditError::InvalidLayoutPosition {
                        format: format.clone(),
                        index: *to,
                        len: scope.len(),
                    });
                }
                let item = scope.remove(*from);
                scope.insert(*to, item);
            }
            SchemaOperation::ChangeLayoutEncoding {
                format,
                path,
                encoding,
            } => {
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                let item = layout_item_mut(&mut layout.items, path).ok_or_else(|| {
                    SchemaEditError::UnknownLayoutItem {
                        format: format.clone(),
                        path: path.clone(),
                    }
                })?;
                item.encoding = encoding.clone();
            }
            SchemaOperation::SetLayoutItemField {
                format,
                path,
                field,
            } => {
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                let item = layout_item_mut(&mut layout.items, path).ok_or_else(|| {
                    SchemaEditError::UnknownLayoutItem {
                        format: format.clone(),
                        path: path.clone(),
                    }
                })?;
                if matches!(item.encoding, Encoding::Length { .. }) {
                    return Err(SchemaEditError::UnknownLayoutItem {
                        format: format.clone(),
                        path: path.clone(),
                    });
                }
                item.field = field.clone();
            }
            SchemaOperation::SetLayoutHeaderMagic { format, magic } => {
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                layout.header.magic = magic.clone();
            }
            SchemaOperation::InsertLayoutHeaderItem {
                format,
                index,
                item,
            } => {
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                if *index > layout.header.items.len() {
                    return Err(SchemaEditError::InvalidLayoutPosition {
                        format: format.clone(),
                        index: *index,
                        len: layout.header.items.len(),
                    });
                }
                layout.header.items.insert(*index, item.clone());
            }
            SchemaOperation::RemoveLayoutHeaderItem { format, index } => {
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                if *index >= layout.header.items.len() {
                    return Err(SchemaEditError::InvalidLayoutPosition {
                        format: format.clone(),
                        index: *index,
                        len: layout.header.items.len(),
                    });
                }
                layout.header.items.remove(*index);
            }
            SchemaOperation::ChangeLayoutHeaderItem {
                format,
                index,
                item,
            } => {
                let layout = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: self.table.clone(),
                        format: format.clone(),
                    }
                })?;
                let Some(slot) = layout.header.items.get_mut(*index) else {
                    return Err(SchemaEditError::InvalidLayoutPosition {
                        format: format.clone(),
                        index: *index,
                        len: layout.header.items.len(),
                    });
                };
                *slot = item.clone();
            }
        }

        let (parsed, source) = validate_schema_candidate(project, &self.table, &candidate)?;

        if matches!(self.operation, SchemaOperation::UpdateFromPreset { .. }) {
            let mut failures = Vec::new();
            let mut removed = Vec::new();
            let mut new_tables = None;
            let mut new_attached = None;
            if let Some(records) = project.tables.get(&self.table) {
                let mut out = IndexMap::new();
                for (key, record) in records {
                    let mut transformed = record.clone();
                    sync_record_to_preset(
                        &mut transformed,
                        &self.before_schema.fields,
                        &parsed.fields,
                        &parsed,
                        key,
                        &self.table,
                        "",
                        &mut removed,
                    );
                    check_value_fit(
                        &Value::Struct(transformed.clone()),
                        &FieldType::Struct(parsed.fields.clone()),
                        &parsed,
                        false,
                        "root",
                        &mut failures,
                        key,
                        &self.table,
                    );
                    out.insert(key.clone(), transformed);
                }
                new_tables = Some(out);
            }
            if let Some(by_owner) = project.attached.get(&self.table) {
                let mut out = IndexMap::new();
                for (owner, records) in by_owner {
                    let mut list = Vec::new();
                    for record in records {
                        let mut transformed = record.clone();
                        sync_record_to_preset(
                            &mut transformed,
                            &self.before_schema.fields,
                            &parsed.fields,
                            &parsed,
                            owner,
                            &self.table,
                            "",
                            &mut removed,
                        );
                        check_value_fit(
                            &Value::Struct(transformed.clone()),
                            &FieldType::Struct(parsed.fields.clone()),
                            &parsed,
                            false,
                            "root",
                            &mut failures,
                            owner,
                            &self.table,
                        );
                        list.push(transformed);
                    }
                    out.insert(owner.clone(), list);
                }
                new_attached = Some(out);
            }
            if !failures.is_empty() {
                return Err(failure_error(&self.table, failures));
            }
            if let Some(out) = new_tables {
                let keys: Vec<Key> = project
                    .tables
                    .get(&self.table)
                    .map(|records| records.keys().cloned().collect())
                    .unwrap_or_default();
                project.tables.insert(self.table.clone(), out);
                for key in keys {
                    project.mark_record_dirty(&self.table, &key);
                }
            }
            if let Some(out) = new_attached {
                let owner_keys: Vec<Key> = out.keys().cloned().collect();
                project.attached.insert(self.table.clone(), out);
                let owner_table = parsed
                    .attach_to
                    .as_ref()
                    .map(|attachment| attachment.table.clone())
                    .unwrap_or_else(|| self.table.clone());
                for key in owner_keys {
                    project.mark_record_dirty(&owner_table, &key);
                }
            }
            if !removed.is_empty() {
                let path = SchemaFieldPath(vec!["preset_update".to_owned()]);
                let backup_name = backup_directory_name(&self.table, &path, &removed);
                let relative = format!("{backup_name}/{}.toml", self.table);
                let backup = backup_document(&self.table, &path, &removed);
                project.stage_schema_backup(relative.clone(), backup.into_bytes());
                result.backup_path = Some(relative);
                result.removed_values = removed;
            }
        }

        // Type and bounds changes validate every existing record value first
        // and return the failures without touching the project.
        match &self.operation {
            SchemaOperation::ChangeType { path, .. }
            | SchemaOperation::ChangeBounds { path, .. } => {
                let new_ty = locate_field(&parsed.fields, path.segments())
                    .map(|field| field.ty.clone())
                    .ok_or_else(|| SchemaEditError::UnknownField {
                        table: self.table.clone(),
                        path: path.to_string(),
                    })?;
                let failures =
                    collect_value_failures(project, &parsed, &self.table, path.segments(), &new_ty);
                if !failures.is_empty() {
                    return Err(failure_error(&self.table, failures));
                }
            }
            _ => {}
        }

        map_layers::apply_to_project(&self.operation, &self.before_schema, &parsed, project)?;

        match &self.operation {
            SchemaOperation::AddField {
                parent,
                field,
                value,
                ..
            } => {
                let mut full = parent.segments().to_vec();
                full.push(field.name.clone());
                mutate_table_records(project, &self.before_schema, &self.table, |record| {
                    insert_field_value(record, &full, value.clone())
                });
            }
            SchemaOperation::RenameField { path, new_name } => {
                let old_name = path.segments().last().cloned().ok_or_else(|| {
                    SchemaEditError::UnknownField {
                        table: self.table.clone(),
                        path: path.to_string(),
                    }
                })?;
                let parent = &path.segments()[..path.segments().len() - 1];
                mutate_table_records(project, &self.before_schema, &self.table, |record| {
                    rename_field_value(record, parent, &old_name, new_name)
                });
            }
            SchemaOperation::RemoveField { path } => {
                let mut removed = Vec::new();
                mutate_table_records_with_key(
                    project,
                    &self.before_schema,
                    &self.table,
                    |key, record| {
                        let mut local = Vec::new();
                        remove_field_value(record, path.segments(), key, &mut local);
                        let changed = !local.is_empty();
                        removed.extend(local);
                        changed
                    },
                );
                let backup_name = backup_directory_name(&self.table, path, &removed);
                let relative = format!("{backup_name}/{}.toml", self.table);
                let backup = backup_document(&self.table, path, &removed);
                project.stage_schema_backup(relative.clone(), backup.into_bytes());
                result.backup_path = Some(relative);
                result.removed_values = removed;
            }
            SchemaOperation::RenameEnumValue {
                enum_name,
                old_label,
                new_label,
            } => {
                rewrite_table_enum_values(
                    project,
                    &self.before_schema,
                    &self.table,
                    enum_name,
                    old_label,
                    new_label,
                );
            }
            _ => {}
        }

        let infer_renames = !matches!(self.operation, SchemaOperation::UpdateFromPreset { .. });
        if manifest_sync::migrate_manifest_for_schema(
            project,
            &self.table,
            &self.before_schema,
            &parsed,
            infer_renames,
        ) {
            project.mark_manifest_dirty();
        }

        if self.is_metadata_only() {
            refs.replace_schema(&self.table, parsed.clone());
        }
        project.set_schema(&self.table, parsed, source.clone().into_bytes());
        result.schema_source = source;
        if !self.is_metadata_only() {
            *refs = RefIndex::build(project);
        }
        Ok(result)
    }

    /// Reverts this command, restoring the exact schema source and record
    /// values captured before it was created.
    pub fn revert(
        &self,
        project: &mut Project,
        refs: &mut RefIndex,
    ) -> Result<(), SchemaEditError> {
        if !project.schemas.contains_key(&self.table) {
            return Err(SchemaEditError::UnknownTable(self.table.clone()));
        }
        match &self.operation {
            SchemaOperation::UpdateFromPreset { .. } => {
                let snapshot = self
                    .before_records
                    .as_ref()
                    .ok_or(SchemaEditError::RevertUnavailable)?;
                restore_table_snapshot(project, &self.table, &self.before_schema, snapshot);
            }
            SchemaOperation::AddField { parent, field, .. } => {
                let mut full = parent.segments().to_vec();
                full.push(field.name.clone());
                mutate_table_records(project, &self.before_schema, &self.table, |record| {
                    remove_leaf_value(record, &full)
                });
            }
            SchemaOperation::RenameField { path, new_name } => {
                let old_name = path.segments().last().cloned().unwrap_or_default();
                let parent = &path.segments()[..path.segments().len().saturating_sub(1)];
                mutate_table_records(project, &self.before_schema, &self.table, |record| {
                    rename_field_value(record, parent, new_name, &old_name)
                });
            }
            SchemaOperation::RemoveField { .. } => {
                let snapshot = self
                    .before_records
                    .as_ref()
                    .ok_or(SchemaEditError::RevertUnavailable)?;
                restore_table_snapshot(project, &self.table, &self.before_schema, snapshot);
            }
            SchemaOperation::RenameEnumValue {
                enum_name,
                old_label,
                new_label,
            } => {
                rewrite_table_enum_values(
                    project,
                    &self.before_schema,
                    &self.table,
                    enum_name,
                    new_label,
                    old_label,
                );
            }
            _ => {}
        }
        map_layers::restore_maps(self.map_snapshot.as_ref(), &self.before_schema, project);
        if project.manifest.files != self.before_manifest_files {
            project.manifest.files = self.before_manifest_files.clone();
            project.mark_manifest_dirty();
        }
        if self.is_metadata_only() {
            refs.replace_schema(&self.table, self.before_schema.clone());
        }
        project.set_schema(
            &self.table,
            self.before_schema.clone(),
            self.before_source.clone(),
        );
        if !self.is_metadata_only() {
            *refs = RefIndex::build(project);
        }
        Ok(())
    }
}

fn preset_field_default(field: &Field, schema: &Schema) -> Value {
    match &field.default {
        Some(default) => value_from_default(default),
        None => type_default(&field.ty, schema),
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_record_to_preset(
    record: &mut Record,
    before_fields: &[Field],
    after_fields: &[Field],
    schema: &Schema,
    key: &Key,
    table: &str,
    location: &str,
    removed: &mut Vec<RemovedFieldValue>,
) {
    let existing_names: Vec<String> = record.keys().cloned().collect();
    for name in existing_names {
        if !after_fields.iter().any(|field| field.name == name)
            && let Some(value) = record.shift_remove(&name)
        {
            removed.push(RemovedFieldValue {
                record: key.clone(),
                location: if location.is_empty() {
                    "root".to_owned()
                } else {
                    location.to_owned()
                },
                value,
            });
        }
    }
    for field in after_fields {
        if let Some(value) = record.get_mut(&field.name) {
            let old_field = before_fields.iter().find(|old| old.name == field.name);
            sync_value_to_preset(
                value,
                old_field,
                field,
                schema,
                key,
                table,
                &join_location(location, &field.name),
                removed,
            );
        } else {
            record.insert(field.name.clone(), preset_field_default(field, schema));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_value_to_preset(
    value: &mut Value,
    old_field: Option<&Field>,
    new_field: &Field,
    schema: &Schema,
    key: &Key,
    table: &str,
    location: &str,
    removed: &mut Vec<RemovedFieldValue>,
) {
    match (&new_field.ty, value) {
        (FieldType::Struct(new_fields), Value::Struct(inner)) => {
            let old_fields: &[Field] = match old_field.map(|field| &field.ty) {
                Some(FieldType::Struct(fields)) => fields,
                _ => &[],
            };
            sync_record_to_preset(
                inner, old_fields, new_fields, schema, key, table, location, removed,
            );
        }
        (FieldType::List { item, .. }, Value::List(items))
            if matches!(item.as_ref(), FieldType::Struct(_)) =>
        {
            let FieldType::Struct(new_fields) = item.as_ref() else {
                return;
            };
            let old_fields: &[Field] = match old_field.map(|field| &field.ty) {
                Some(FieldType::List { item, .. }) => match item.as_ref() {
                    FieldType::Struct(fields) => fields,
                    _ => &[],
                },
                _ => &[],
            };
            for (index, element) in items.iter_mut().enumerate() {
                if let Value::Struct(inner) = element {
                    let child = format!("{location}[{index}]");
                    sync_record_to_preset(
                        inner, old_fields, new_fields, schema, key, table, &child, removed,
                    );
                }
            }
        }
        _ => {}
    }
}

fn validate_schema_candidate(
    project: &Project,
    table: &str,
    candidate: &Schema,
) -> Result<(Schema, String), SchemaEditError> {
    let source = candidate.to_toml();
    let mut known_set: BTreeSet<String> = project.schemas.keys().cloned().collect();
    known_set.insert(table.to_owned());
    known_set.insert("maps".to_owned());
    known_set.insert("quests".to_owned());
    let known: Vec<&str> = known_set.iter().map(String::as_str).collect();
    let file = format!("schema/{table}.toml");
    let owner = candidate
        .attach_to
        .as_ref()
        .and_then(|attachment| project.schemas.get(&attachment.table));
    let parsed = match owner {
        Some(owner) => Schema::parse_with_owner(&file, &source, &known, owner),
        None => Schema::parse(&file, &source, &known),
    };
    let schema = match parsed {
        Ok(schema) => schema,
        Err(errors) => {
            return Err(SchemaEditError::Schema {
                table: table.to_owned(),
                errors,
            });
        }
    };
    // Cross-table file clash check: existing schemas first, candidate last so
    // the error points at the candidate's own file key.
    let mut other_names: Vec<String> = Vec::new();
    let mut other_sources: Vec<String> = Vec::new();
    let mut other_schemas: Vec<Schema> = Vec::new();
    for (name, existing) in &project.schemas {
        if name == table {
            continue;
        }
        let existing_source = project
            .schema_files
            .get(name)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .map(str::to_owned)
            .unwrap_or_else(|| existing.to_toml());
        other_names.push(format!("schema/{name}.toml"));
        other_sources.push(existing_source);
        other_schemas.push(existing.clone());
    }
    other_names.push(file.clone());
    other_sources.push(source.clone());
    other_schemas.push(schema.clone());
    let table_names: Vec<&str> = other_names
        .iter()
        .map(|name| {
            name.strip_prefix("schema/")
                .and_then(|rest| rest.strip_suffix(".toml"))
                .unwrap_or(name)
        })
        .collect();
    let entries: Vec<(&str, &Schema, &str, &str)> = table_names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            (
                *name,
                &other_schemas[index],
                other_sources[index].as_str(),
                other_names[index].as_str(),
            )
        })
        .collect();
    let errors = crate::schema::validate_schema_files(&entries);
    if !errors.is_empty() {
        return Err(SchemaEditError::Schema {
            table: table.to_owned(),
            errors: SchemaErrors(errors),
        });
    }
    Ok((schema, source))
}

fn value_from_default(default: &DefaultValue) -> Value {
    match default {
        DefaultValue::Int(value) => Value::Int(*value),
        DefaultValue::String(value) => Value::Str(value.clone()),
        DefaultValue::Enum(value) => Value::Enum(value.clone()),
        DefaultValue::Bool(value) => Value::Bool(*value),
        DefaultValue::List(values) => Value::List(values.iter().map(value_from_default).collect()),
        DefaultValue::Struct(fields) => {
            let mut record = Record::new();
            for (name, value) in fields {
                record.insert(name.clone(), value_from_default(value));
            }
            Value::Struct(record)
        }
    }
}

fn apply_hint_patch(hints: &mut crate::schema::EditorHints, patch: &HintPatch) {
    if let Some(value) = &patch.label {
        hints.label = value.clone();
    }
    if let Some(value) = &patch.group {
        hints.group = value.clone();
    }
    if let Some(value) = &patch.tab {
        hints.tab = value.clone();
    }
    if let Some(value) = &patch.help {
        hints.help = value.clone();
    }
    if let Some(value) = &patch.unit {
        hints.unit = value.clone();
    }
    if let Some(value) = &patch.widget {
        hints.widget = value.clone();
    }
    if let Some(value) = patch.tooltip {
        hints.tooltip = value;
    }
    if let Some(value) = &patch.short_label {
        hints.short_label = value.clone();
    }
    if let Some(value) = &patch.columns {
        hints.columns = value.clone();
    }
    if let Some(value) = patch.order {
        hints.order = value;
    }
    if let Some(value) = &patch.labels {
        hints.labels = value.clone();
    }
}

fn locate_field<'a>(fields: &'a [Field], path: &[String]) -> Option<&'a Field> {
    let first = path.first()?;
    let field = fields.iter().find(|field| field.name == *first)?;
    if path.len() == 1 {
        return Some(field);
    }
    match &field.ty {
        FieldType::Struct(subfields) => locate_field(subfields, &path[1..]),
        FieldType::List { item, .. } => match item.as_ref() {
            FieldType::Struct(subfields) => locate_field(subfields, &path[1..]),
            _ => None,
        },
        _ => None,
    }
}

fn locate_field_mut<'a>(fields: &'a mut [Field], path: &[String]) -> Option<&'a mut Field> {
    let first = path.first()?;
    let index = fields.iter().position(|field| field.name == *first)?;
    if path.len() == 1 {
        return Some(&mut fields[index]);
    }
    match &mut fields[index].ty {
        FieldType::Struct(subfields) => locate_field_mut(subfields, &path[1..]),
        FieldType::List { item, .. } => match item.as_mut() {
            FieldType::Struct(subfields) => locate_field_mut(subfields, &path[1..]),
            _ => None,
        },
        _ => None,
    }
}

#[allow(clippy::ptr_arg)]
fn parent_fields_mut<'a>(
    fields: &'a mut Vec<Field>,
    parent: &[String],
) -> Option<&'a mut Vec<Field>> {
    let Some((first, rest)) = parent.split_first() else {
        return Some(fields);
    };
    let index = fields.iter().position(|field| field.name == *first)?;
    match &mut fields[index].ty {
        FieldType::Struct(subfields) => parent_fields_mut(subfields, rest),
        FieldType::List { item, .. } => match item.as_mut() {
            FieldType::Struct(subfields) => parent_fields_mut(subfields, rest),
            _ => None,
        },
        _ => None,
    }
}

fn rename_condition_field(condition: &mut Condition, old: &str, new: &str) {
    if condition.field == old {
        condition.field = new.to_owned();
    }
}

fn update_scope_references(fields: &mut [Field], old: &str, new: &str) {
    for field in fields.iter_mut() {
        if let Some(FieldRef::Polymorphic { by, .. }) = &mut field.reference
            && by == old
        {
            *by = new.to_owned();
        }
        if let Some(condition) = &mut field.hints.applies {
            rename_condition_field(condition, old, new);
        }
        for case in &mut field.hints.cases {
            rename_condition_field(&mut case.when, old, new);
        }
    }
}

fn rename_field_schema(
    schema: &mut Schema,
    path: &[String],
    new_name: &str,
    table: &str,
) -> Result<(), SchemaEditError> {
    if path.is_empty() {
        return Err(SchemaEditError::UnknownField {
            table: table.to_owned(),
            path: String::new(),
        });
    }
    let old_leaf = path.last().cloned().unwrap_or_default();
    if old_leaf == new_name {
        return Ok(());
    }
    let changed = rename_field_recursive(&mut schema.fields, path, new_name, table)?;
    if !changed {
        return Err(SchemaEditError::UnknownField {
            table: table.to_owned(),
            path: path.join("."),
        });
    }
    if path.len() == 1 {
        for hints in schema.groups.values_mut() {
            if let Some(condition) = &mut hints.applies {
                rename_condition_field(condition, &old_leaf, new_name);
            }
        }
    }
    Ok(())
}

fn rename_field_recursive(
    fields: &mut [Field],
    path: &[String],
    new_name: &str,
    table: &str,
) -> Result<bool, SchemaEditError> {
    let Some((current, rest)) = path.split_first() else {
        return Ok(false);
    };
    if rest.is_empty() {
        let Some(index) = fields.iter().position(|field| field.name == *current) else {
            return Ok(false);
        };
        if *current == new_name {
            return Ok(false);
        }
        if fields.iter().any(|field| field.name == new_name) {
            return Err(SchemaEditError::FieldExists {
                table: table.to_owned(),
                path: new_name.to_owned(),
            });
        }
        fields[index].name = new_name.to_owned();
        update_scope_references(fields, current, new_name);
        return Ok(true);
    }
    let Some(index) = fields.iter().position(|field| field.name == *current) else {
        return Ok(false);
    };
    let changed = match &mut fields[index].ty {
        FieldType::Struct(subfields) => rename_field_recursive(subfields, rest, new_name, table)?,
        FieldType::List { item, .. } => match item.as_mut() {
            FieldType::Struct(subfields) => {
                rename_field_recursive(subfields, rest, new_name, table)?
            }
            _ => false,
        },
        _ => false,
    };
    if changed && let Some((old_leaf, _)) = path.split_last() {
        for column in &mut fields[index].hints.columns {
            if column == old_leaf {
                *column = new_name.to_owned();
            }
        }
    }
    Ok(changed)
}

fn remove_field_schema(
    schema: &mut Schema,
    path: &[String],
    table: &str,
) -> Result<Field, SchemaEditError> {
    if path.is_empty() {
        return Err(SchemaEditError::UnknownField {
            table: table.to_owned(),
            path: String::new(),
        });
    }
    remove_field_recursive(&mut schema.fields, path).ok_or_else(|| SchemaEditError::UnknownField {
        table: table.to_owned(),
        path: path.join("."),
    })
}

fn remove_field_recursive(fields: &mut Vec<Field>, path: &[String]) -> Option<Field> {
    let (current, rest) = path.split_first()?;
    if rest.is_empty() {
        let index = fields.iter().position(|field| field.name == *current)?;
        return Some(fields.remove(index));
    }
    let index = fields.iter().position(|field| field.name == *current)?;
    let removed = match &mut fields[index].ty {
        FieldType::Struct(subfields) => remove_field_recursive(subfields, rest),
        FieldType::List { item, .. } => match item.as_mut() {
            FieldType::Struct(subfields) => remove_field_recursive(subfields, rest),
            _ => None,
        },
        _ => None,
    };
    if removed.is_some()
        && let Some((old_leaf, _)) = path.split_last()
    {
        fields[index]
            .hints
            .columns
            .retain(|column| column != old_leaf);
    }
    removed
}

fn rename_group_schema(
    schema: &mut Schema,
    old: &str,
    new: &str,
    table: &str,
) -> Result<(), SchemaEditError> {
    if !schema.groups.contains_key(old) {
        return Err(SchemaEditError::UnknownGroup {
            table: table.to_owned(),
            name: old.to_owned(),
        });
    }
    if old == new {
        return Ok(());
    }
    if schema.groups.contains_key(new) {
        return Err(SchemaEditError::GroupExists {
            table: table.to_owned(),
            name: new.to_owned(),
        });
    }
    let groups = std::mem::take(&mut schema.groups);
    for (name, hints) in groups {
        if name == old {
            schema.groups.insert(new.to_owned(), hints);
        } else {
            schema.groups.insert(name, hints);
        }
    }
    rename_group_fields(&mut schema.fields, old, new);
    Ok(())
}

fn rename_group_fields(fields: &mut [Field], old: &str, new: &str) {
    for field in fields.iter_mut() {
        if field.hints.group.as_deref() == Some(old) {
            field.hints.group = Some(new.to_owned());
        }
        match &mut field.ty {
            FieldType::Struct(subfields) => rename_group_fields(subfields, old, new),
            FieldType::List { item, .. } => {
                if let FieldType::Struct(subfields) = item.as_mut() {
                    rename_group_fields(subfields, old, new);
                }
            }
            _ => {}
        }
    }
}

fn rename_enum_schema(
    schema: &mut Schema,
    old: &str,
    new: &str,
    table: &str,
) -> Result<(), SchemaEditError> {
    if !schema.enums.contains_key(old) {
        return Err(SchemaEditError::UnknownEnum {
            table: table.to_owned(),
            enum_name: old.to_owned(),
        });
    }
    if old == new {
        return Ok(());
    }
    if schema.enums.contains_key(new) {
        return Err(SchemaEditError::EnumExists {
            table: table.to_owned(),
            enum_name: new.to_owned(),
        });
    }
    let enums = std::mem::take(&mut schema.enums);
    for (name, definition) in enums {
        if name == old {
            schema.enums.insert(new.to_owned(), definition);
        } else {
            schema.enums.insert(name, definition);
        }
    }
    rename_enum_in_fields(&mut schema.fields, old, new);
    Ok(())
}

fn rename_enum_in_fields(fields: &mut [Field], old: &str, new: &str) {
    for field in fields.iter_mut() {
        rename_enum_in_type(&mut field.ty, old, new);
    }
}

fn rename_enum_in_type(ty: &mut FieldType, old: &str, new: &str) {
    match ty {
        FieldType::Enum { name } => {
            if name == old {
                *name = new.to_owned();
            }
        }
        FieldType::Struct(fields) => rename_enum_in_fields(fields, old, new),
        FieldType::List { item, .. } => rename_enum_in_type(item, old, new),
        _ => {}
    }
}

fn rename_enum_value_schema(
    schema: &mut Schema,
    enum_name: &str,
    old_label: &str,
    new_label: &str,
    table: &str,
) -> Result<(), SchemaEditError> {
    if old_label == new_label {
        if schema
            .enums
            .get(enum_name)
            .is_some_and(|def| def.values.contains_key(old_label))
        {
            return Ok(());
        }
        return Err(SchemaEditError::UnknownEnumValue {
            enum_name: enum_name.to_owned(),
            label: old_label.to_owned(),
        });
    }
    {
        let definition =
            schema
                .enums
                .get_mut(enum_name)
                .ok_or_else(|| SchemaEditError::UnknownEnum {
                    table: table.to_owned(),
                    enum_name: enum_name.to_owned(),
                })?;
        if !definition.values.contains_key(old_label) {
            return Err(SchemaEditError::UnknownEnumValue {
                enum_name: enum_name.to_owned(),
                label: old_label.to_owned(),
            });
        }
        if definition.values.contains_key(new_label) {
            return Err(SchemaEditError::EnumValueExists {
                enum_name: enum_name.to_owned(),
                label: new_label.to_owned(),
            });
        }
        let values = std::mem::take(&mut definition.values);
        for (label, value) in values {
            if label == old_label {
                definition.values.insert(new_label.to_owned(), value);
            } else {
                definition.values.insert(label, value);
            }
        }
        for members in definition.flags.values_mut() {
            for member in members.iter_mut() {
                if member == old_label {
                    *member = new_label.to_owned();
                }
            }
        }
        if definition.attrs.contains_key(old_label) {
            let attrs_map = std::mem::take(&mut definition.attrs);
            for (label, entry) in attrs_map {
                if label == old_label {
                    definition.attrs.insert(new_label.to_owned(), entry);
                } else {
                    definition.attrs.insert(label, entry);
                }
            }
        }
    }
    rename_enum_label_in_fields(&mut schema.fields, enum_name, old_label, new_label);
    let top_enums = enum_fields_in_scope(&schema.fields);
    for hints in schema.groups.values_mut() {
        if let Some(condition) = &mut hints.applies {
            rename_condition_enum_label(condition, &top_enums, enum_name, old_label, new_label);
        }
    }
    Ok(())
}

fn enum_fields_in_scope(fields: &[Field]) -> IndexMap<String, String> {
    let mut out = IndexMap::new();
    for field in fields {
        if let FieldType::Enum { name } = &field.ty {
            out.insert(field.name.clone(), name.clone());
        }
    }
    out
}

fn rename_condition_enum_label(
    condition: &mut Condition,
    scope_enums: &IndexMap<String, String>,
    enum_name: &str,
    old_label: &str,
    new_label: &str,
) {
    if condition.flag.is_some() {
        return;
    }
    if scope_enums.get(&condition.field).map(String::as_str) != Some(enum_name) {
        return;
    }
    for value in condition.values.iter_mut() {
        if let ConditionValue::Label(label) = value
            && label == old_label
        {
            *label = new_label.to_owned();
        }
    }
}

fn rename_default_for_type(
    default: &mut DefaultValue,
    ty: &FieldType,
    enum_name: &str,
    old_label: &str,
    new_label: &str,
) {
    match (default, ty) {
        (DefaultValue::Enum(label), FieldType::Enum { name })
            if name == enum_name && label == old_label =>
        {
            *label = new_label.to_owned();
        }
        (DefaultValue::Struct(values), FieldType::Struct(fields)) => {
            for field in fields {
                if let Some(value) = values.get_mut(&field.name) {
                    rename_default_for_type(value, &field.ty, enum_name, old_label, new_label);
                }
            }
        }
        (DefaultValue::List(values), FieldType::List { item, .. }) => {
            for value in values.iter_mut() {
                rename_default_for_type(value, item, enum_name, old_label, new_label);
            }
        }
        _ => {}
    }
}

fn rename_enum_label_in_fields(
    fields: &mut [Field],
    enum_name: &str,
    old_label: &str,
    new_label: &str,
) {
    let scope_enums = enum_fields_in_scope(fields);
    for field in fields.iter_mut() {
        if let Some(FieldRef::Polymorphic { by, map }) = &mut field.reference
            && scope_enums.get(by).map(String::as_str) == Some(enum_name)
            && map.contains_key(old_label)
        {
            let entries = std::mem::take(map);
            for (variant, target) in entries {
                if variant == old_label {
                    map.insert(new_label.to_owned(), target);
                } else {
                    map.insert(variant, target);
                }
            }
        }
        if let Some(default) = &mut field.default {
            rename_default_for_type(default, &field.ty, enum_name, old_label, new_label);
        }
        if let Some(condition) = &mut field.hints.applies {
            rename_condition_enum_label(condition, &scope_enums, enum_name, old_label, new_label);
        }
        for case in &mut field.hints.cases {
            rename_condition_enum_label(
                &mut case.when,
                &scope_enums,
                enum_name,
                old_label,
                new_label,
            );
        }
        match &mut field.ty {
            FieldType::Struct(subfields) => {
                rename_enum_label_in_fields(subfields, enum_name, old_label, new_label);
            }
            FieldType::List { item, .. } => {
                if let FieldType::Struct(subfields) = item.as_mut() {
                    rename_enum_label_in_fields(subfields, enum_name, old_label, new_label);
                }
            }
            _ => {}
        }
    }
}

fn collect_enum_field_users(schema: &Schema, enum_name: &str) -> Vec<EnumValueUser> {
    fn type_uses_enum(ty: &FieldType, enum_name: &str) -> bool {
        match ty {
            FieldType::Enum { name } => name == enum_name,
            FieldType::Struct(fields) => fields
                .iter()
                .any(|field| type_uses_enum(&field.ty, enum_name)),
            FieldType::List { item, .. } => type_uses_enum(item, enum_name),
            _ => false,
        }
    }
    fn visit(
        fields: &[Field],
        prefix: &str,
        enum_name: &str,
        schema: &Schema,
        out: &mut Vec<EnumValueUser>,
    ) {
        for field in fields {
            let path = if prefix.is_empty() {
                field.name.clone()
            } else {
                format!("{prefix}.{}", field.name)
            };
            if type_uses_enum(&field.ty, enum_name) {
                out.push(EnumValueUser {
                    table: schema.table.clone(),
                    record: None,
                    field: path.clone(),
                });
            }
            match &field.ty {
                FieldType::Struct(subfields) => visit(subfields, &path, enum_name, schema, out),
                FieldType::List { item, .. } => {
                    if let FieldType::Struct(subfields) = item.as_ref() {
                        visit(subfields, &path, enum_name, schema, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    visit(&schema.fields, "", enum_name, schema, &mut out);
    out
}

fn default_uses_label(
    default: &DefaultValue,
    ty: &FieldType,
    enum_name: &str,
    label: &str,
) -> bool {
    match (default, ty) {
        (DefaultValue::Enum(value), FieldType::Enum { name }) => {
            name == enum_name && value == label
        }
        (DefaultValue::Struct(values), FieldType::Struct(fields)) => fields.iter().any(|field| {
            values
                .get(&field.name)
                .is_some_and(|value| default_uses_label(value, &field.ty, enum_name, label))
        }),
        (DefaultValue::List(values), FieldType::List { item, .. }) => values
            .iter()
            .any(|value| default_uses_label(value, item, enum_name, label)),
        _ => false,
    }
}

fn collect_enum_value_users(
    project: &Project,
    schema: &Schema,
    enum_name: &str,
    label: &str,
) -> Vec<EnumValueUser> {
    let mut users = Vec::new();
    let mut collect_records = |record: &Record, key: &Key| {
        collect_record_enum_users(
            record,
            &schema.fields,
            enum_name,
            label,
            "",
            &schema.table,
            key,
            &mut users,
        );
    };
    if let Some(records) = project.tables.get(&schema.table) {
        for (key, record) in records {
            collect_records(record, key);
        }
    }
    if let Some(by_owner) = project.attached.get(&schema.table) {
        for (key, records) in by_owner {
            for record in records {
                collect_records(record, key);
            }
        }
    }
    fn collect_schema_users(
        fields: &[Field],
        prefix: &str,
        enum_name: &str,
        label: &str,
        table: &str,
        out: &mut Vec<EnumValueUser>,
    ) {
        let scope_enums = enum_fields_in_scope(fields);
        for field in fields {
            let path = if prefix.is_empty() {
                field.name.clone()
            } else {
                format!("{prefix}.{}", field.name)
            };
            if let Some(default) = &field.default
                && default_uses_label(default, &field.ty, enum_name, label)
            {
                out.push(EnumValueUser {
                    table: table.to_owned(),
                    record: None,
                    field: format!("{path}.default"),
                });
            }
            if let Some(FieldRef::Polymorphic { by, map }) = &field.reference
                && scope_enums.get(by).map(String::as_str) == Some(enum_name)
                && map.contains_key(label)
            {
                out.push(EnumValueUser {
                    table: table.to_owned(),
                    record: None,
                    field: format!("{path}.ref.map.{label}"),
                });
            }
            let mut condition_uses = |condition: &Condition, suffix: &str| {
                if condition.flag.is_none()
                    && scope_enums.get(&condition.field).map(String::as_str) == Some(enum_name)
                    && condition
                        .values
                        .iter()
                        .any(|value| matches!(value, ConditionValue::Label(text) if text == label))
                {
                    out.push(EnumValueUser {
                        table: table.to_owned(),
                        record: None,
                        field: format!("{path}.{suffix}"),
                    });
                }
            };
            if let Some(condition) = &field.hints.applies {
                condition_uses(condition, "applies");
            }
            for (index, case) in field.hints.cases.iter().enumerate() {
                condition_uses(&case.when, &format!("cases[{index}].when"));
            }
            match &field.ty {
                FieldType::Struct(subfields) => {
                    collect_schema_users(subfields, &path, enum_name, label, table, out);
                }
                FieldType::List { item, .. } => {
                    if let FieldType::Struct(subfields) = item.as_ref() {
                        collect_schema_users(subfields, &path, enum_name, label, table, out);
                    }
                }
                _ => {}
            }
        }
    }
    collect_schema_users(
        &schema.fields,
        "",
        enum_name,
        label,
        &schema.table,
        &mut users,
    );
    let top_enums = enum_fields_in_scope(&schema.fields);
    for (name, hints) in &schema.groups {
        if let Some(condition) = &hints.applies
            && condition.flag.is_none()
            && top_enums.get(&condition.field).map(String::as_str) == Some(enum_name)
            && condition
                .values
                .iter()
                .any(|value| matches!(value, ConditionValue::Label(text) if text == label))
        {
            users.push(EnumValueUser {
                table: schema.table.clone(),
                record: None,
                field: format!("groups.{name}.applies"),
            });
        }
    }
    let file_map = crate::schema::FileMap::from_schemas(project.schemas.values());
    for (file_path, meta) in &project.manifest.files {
        if !file_map
            .classify(file_path)
            .is_some_and(|matched| matched.table == schema.table)
        {
            continue;
        }
        let Some(eof) = meta.eof.as_ref() else {
            continue;
        };
        let mut fields = Vec::new();
        collect_toml_enum_users(eof, &schema.fields, enum_name, label, "eof", &mut fields);
        for field in fields {
            users.push(EnumValueUser {
                table: file_path.clone(),
                record: None,
                field,
            });
        }
    }
    users
}

fn collect_toml_enum_users(
    table: &toml::Table,
    fields: &[Field],
    enum_name: &str,
    label: &str,
    prefix: &str,
    out: &mut Vec<String>,
) {
    for field in fields {
        let Some(value) = table.get(&field.name) else {
            continue;
        };
        let path = format!("{prefix}.{}", field.name);
        collect_toml_value_enum_users(value, &field.ty, enum_name, label, &path, out);
    }
}

fn collect_toml_value_enum_users(
    value: &toml::Value,
    ty: &FieldType,
    enum_name: &str,
    label: &str,
    path: &str,
    out: &mut Vec<String>,
) {
    match (value, ty) {
        (toml::Value::String(text), FieldType::Enum { name })
            if name == enum_name && text == label =>
        {
            out.push(path.to_owned());
        }
        (toml::Value::Table(table), FieldType::Struct(fields)) => {
            collect_toml_enum_users(table, fields, enum_name, label, path, out);
        }
        (toml::Value::Array(values), FieldType::List { item, .. }) => {
            for (index, value) in values.iter().enumerate() {
                let child = format!("{path}[{index}]");
                collect_toml_value_enum_users(value, item, enum_name, label, &child, out);
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_record_enum_users(
    record: &Record,
    fields: &[Field],
    enum_name: &str,
    label: &str,
    prefix: &str,
    table: &str,
    key: &Key,
    out: &mut Vec<EnumValueUser>,
) {
    for field in fields {
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let path = if prefix.is_empty() {
            field.name.clone()
        } else {
            format!("{prefix}.{}", field.name)
        };
        collect_value_enum_users(value, &field.ty, enum_name, label, &path, table, key, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_value_enum_users(
    value: &Value,
    ty: &FieldType,
    enum_name: &str,
    label: &str,
    path: &str,
    table: &str,
    key: &Key,
    out: &mut Vec<EnumValueUser>,
) {
    match (value, ty) {
        (Value::Enum(variant), FieldType::Enum { name })
            if name == enum_name && variant == label =>
        {
            out.push(EnumValueUser {
                table: table.to_owned(),
                record: Some(key.clone()),
                field: path.to_owned(),
            });
        }
        (Value::Struct(record), FieldType::Struct(fields)) => {
            collect_record_enum_users(record, fields, enum_name, label, path, table, key, out);
        }
        (Value::List(values), FieldType::List { item, .. }) => {
            for (index, value) in values.iter().enumerate() {
                let path = format!("{path}[{index}]");
                collect_value_enum_users(value, item, enum_name, label, &path, table, key, out);
            }
        }
        _ => {}
    }
}

fn rewrite_table_enum_values(
    project: &mut Project,
    schema: &Schema,
    table: &str,
    enum_name: &str,
    old_label: &str,
    new_label: &str,
) {
    let fields = schema.fields.clone();
    mutate_table_records(project, schema, table, |record| {
        rewrite_record_enums(record, &fields, enum_name, old_label, new_label)
    });
}

fn rewrite_record_enums(
    record: &mut Record,
    fields: &[Field],
    enum_name: &str,
    old_label: &str,
    new_label: &str,
) -> bool {
    let mut changed = false;
    for field in fields {
        if let Some(value) = record.get_mut(&field.name) {
            changed |= rewrite_value_enums(value, &field.ty, enum_name, old_label, new_label);
        }
    }
    changed
}

fn rewrite_value_enums(
    value: &mut Value,
    ty: &FieldType,
    enum_name: &str,
    old_label: &str,
    new_label: &str,
) -> bool {
    match (value, ty) {
        (Value::Enum(label), FieldType::Enum { name })
            if name == enum_name && label == old_label =>
        {
            *label = new_label.to_owned();
            true
        }
        (Value::Struct(record), FieldType::Struct(fields)) => {
            rewrite_record_enums(record, fields, enum_name, old_label, new_label)
        }
        (Value::List(values), FieldType::List { item, .. }) => {
            let mut changed = false;
            for value in values.iter_mut() {
                changed |= rewrite_value_enums(value, item, enum_name, old_label, new_label);
            }
            changed
        }
        _ => false,
    }
}

fn format_path(path: &[usize]) -> String {
    path.iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(".")
}

fn collect_enum_field_paths(
    fields: &[Field],
    enum_name: &str,
    prefix: &[String],
    out: &mut Vec<SchemaFieldPath>,
) {
    for field in fields {
        let mut path = prefix.to_vec();
        path.push(field.name.clone());
        match &field.ty {
            FieldType::Enum { name } if name == enum_name => {
                out.push(SchemaFieldPath(path.clone()));
            }
            FieldType::Struct(subfields) => {
                collect_enum_field_paths(subfields, enum_name, &path, out);
            }
            FieldType::List { item, .. } => {
                if let FieldType::Struct(subfields) = item.as_ref() {
                    collect_enum_field_paths(subfields, enum_name, &path, out);
                } else if let FieldType::Enum { name } = item.as_ref()
                    && name == enum_name
                {
                    out.push(SchemaFieldPath(path));
                }
            }
            _ => {}
        }
    }
}

/// Resolves the dotted schema field path bound to a layout item.
fn layout_item_field_path(
    schema: &Schema,
    format: &str,
    path: &[usize],
) -> Option<SchemaFieldPath> {
    let layout = schema.layout(format)?;
    let mut items: &[LayoutItem] = &layout.items;
    let mut fields: &[Field] = &schema.fields;
    let mut field_path: Vec<String> = Vec::new();
    let mut bound: Option<String> = None;
    for (index, &step) in path.iter().enumerate() {
        let item = items.get(step)?;
        let is_last = index + 1 == path.len();
        let current_name = item.field.clone();
        if is_last {
            bound = current_name;
            break;
        }
        if let Some(name) = current_name.as_deref() {
            field_path.push(name.to_owned());
            let next_fields: Option<&[Field]> = fields
                .iter()
                .find(|field| field.name == name)
                .and_then(|field| match &field.ty {
                    FieldType::Struct(sub) => Some(sub.as_slice()),
                    FieldType::List { item: element, .. } => match element.as_ref() {
                        FieldType::Struct(sub) => Some(sub.as_slice()),
                        _ => None,
                    },
                    _ => None,
                });
            if let Some(next) = next_fields {
                fields = next;
            }
        }
        items = match &item.encoding {
            Encoding::Array { items, .. } | Encoding::Struct { items } => items.as_slice(),
            _ => return None,
        };
    }
    let name = bound?;
    field_path.push(name);
    Some(SchemaFieldPath(field_path))
}

fn layout_children_mut(item: &mut LayoutItem) -> Option<&mut Vec<LayoutItem>> {
    match &mut item.encoding {
        Encoding::Array { items, .. } => Some(items),
        Encoding::Struct { items } => Some(items),
        _ => None,
    }
}

/// Nested layout item list for a schema field path used as the parent of a
/// newly added field (a list row or nested struct).
fn layout_scope_for_parent_mut<'a>(
    items: &'a mut Vec<LayoutItem>,
    parent: &[String],
) -> Option<&'a mut Vec<LayoutItem>> {
    let Some((first, rest)) = parent.split_first() else {
        return Some(items);
    };
    let item = items
        .iter_mut()
        .find(|item| item.field.as_deref() == Some(first.as_str()))?;
    let children = layout_children_mut(item)?;
    layout_scope_for_parent_mut(children, rest)
}

fn layout_item_mut<'a>(items: &'a mut [LayoutItem], path: &[usize]) -> Option<&'a mut LayoutItem> {
    let (index, rest) = path.split_first()?;
    let item = items.get_mut(*index)?;
    if rest.is_empty() {
        return Some(item);
    }
    let children = layout_children_mut(item)?;
    layout_item_mut(children, rest)
}

#[allow(clippy::ptr_arg)]
fn layout_items_scope_mut<'a>(
    items: &'a mut Vec<LayoutItem>,
    parent: &[usize],
) -> Option<&'a mut Vec<LayoutItem>> {
    if parent.is_empty() {
        return Some(items);
    }
    let item = layout_item_mut(items, parent)?;
    layout_children_mut(item)
}

fn referenced_lengths(items: &[LayoutItem]) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    for item in items {
        match &item.encoding {
            Encoding::String {
                length: StringLength::Length(name),
            } => {
                used.insert(name.clone());
            }
            Encoding::Array {
                count: ArrayCount::Length(name),
                ..
            } => {
                used.insert(name.clone());
            }
            _ => {}
        }
    }
    used
}

fn prune_unused_lengths(items: &mut Vec<LayoutItem>) {
    loop {
        let used = referenced_lengths(items);
        let before = items.len();
        items.retain(|item| match &item.encoding {
            Encoding::Length { name, .. } => used.contains(name),
            _ => true,
        });
        if items.len() == before {
            break;
        }
    }
}

fn remove_layout_field_refs(
    items: &mut Vec<LayoutItem>,
    fields: &[Field],
    path: &[String],
) -> bool {
    let Some((first, rest)) = path.split_first() else {
        return false;
    };
    if rest.is_empty() {
        let before = items.len();
        items.retain(|item| item.field.as_deref() != Some(first.as_str()));
        let changed = before != items.len();
        if changed {
            prune_unused_lengths(items);
        }
        return changed;
    }
    let Some(field) = fields.iter().find(|field| field.name == *first) else {
        return false;
    };
    let mut changed = false;
    for item in items.iter_mut() {
        if item.field.as_deref() != Some(first.as_str()) {
            continue;
        }
        match (&field.ty, &mut item.encoding) {
            (FieldType::Struct(subfields), Encoding::Struct { items: inner }) => {
                changed |= remove_layout_field_refs(inner, subfields, rest);
            }
            (FieldType::List { item: element, .. }, Encoding::Array { items: inner, .. }) => {
                if let FieldType::Struct(subfields) = element.as_ref() {
                    if inner.len() == 1
                        && inner[0].field.is_none()
                        && let Encoding::Struct { items: deep } = &mut inner[0].encoding
                    {
                        changed |= remove_layout_field_refs(deep, subfields, rest);
                    } else {
                        changed |= remove_layout_field_refs(inner, subfields, rest);
                    }
                }
            }
            _ => {}
        }
    }
    changed
}

fn rename_layout_field_refs(
    items: &mut [LayoutItem],
    fields: &[Field],
    path: &[String],
    new_name: &str,
) -> bool {
    let Some((first, rest)) = path.split_first() else {
        return false;
    };
    if rest.is_empty() {
        let mut changed = false;
        for item in items.iter_mut() {
            if item.field.as_deref() == Some(first.as_str()) {
                item.field = Some(new_name.to_owned());
                changed = true;
            }
        }
        return changed;
    }
    let Some(field) = fields.iter().find(|field| field.name == *first) else {
        return false;
    };
    let mut changed = false;
    for item in items.iter_mut() {
        if item.field.as_deref() != Some(first.as_str()) {
            continue;
        }
        match (&field.ty, &mut item.encoding) {
            (FieldType::Struct(subfields), Encoding::Struct { items: inner }) => {
                changed |= rename_layout_field_refs(inner, subfields, rest, new_name);
            }
            (FieldType::List { item: element, .. }, Encoding::Array { items: inner, .. }) => {
                if let FieldType::Struct(subfields) = element.as_ref() {
                    if inner.len() == 1
                        && inner[0].field.is_none()
                        && let Encoding::Struct { items: deep } = &mut inner[0].encoding
                    {
                        changed |= rename_layout_field_refs(deep, subfields, rest, new_name);
                    } else {
                        changed |= rename_layout_field_refs(inner, subfields, rest, new_name);
                    }
                }
            }
            _ => {}
        }
    }
    changed
}

fn mutate_table_records<F>(project: &mut Project, schema: &Schema, table: &str, mut f: F)
where
    F: FnMut(&mut Record) -> bool,
{
    mutate_table_records_with_key(project, schema, table, |_, record| f(record));
}

fn mutate_table_records_with_key<F>(project: &mut Project, schema: &Schema, table: &str, mut f: F)
where
    F: FnMut(&Key, &mut Record) -> bool,
{
    let mut table_changed = Vec::new();
    if let Some(records) = project.tables.get_mut(table) {
        for (key, record) in records.iter_mut() {
            if f(key, record) {
                table_changed.push(key.clone());
            }
        }
    }
    for key in table_changed {
        project.mark_record_dirty(table, &key);
    }
    let mut owner_changed = Vec::new();
    if let Some(by_owner) = project.attached.get_mut(table) {
        for (owner_key, records) in by_owner.iter_mut() {
            let mut changed = false;
            for record in records.iter_mut() {
                if f(owner_key, record) {
                    changed = true;
                }
            }
            if changed {
                owner_changed.push(owner_key.clone());
            }
        }
    }
    if !owner_changed.is_empty() {
        let owner_table = schema
            .attach_to
            .as_ref()
            .map(|attachment| attachment.table.clone())
            .unwrap_or_else(|| table.to_owned());
        for key in owner_changed {
            project.mark_record_dirty(&owner_table, &key);
        }
    }
}

fn restore_table_snapshot(
    project: &mut Project,
    table: &str,
    schema: &Schema,
    snapshot: &TableSnapshot,
) {
    let mut table_keys = Vec::new();
    if let Some(records) = &snapshot.table {
        table_keys.extend(records.keys().cloned());
        project.tables.insert(table.to_owned(), records.clone());
    }
    let mut owner_keys = Vec::new();
    if let Some(by_owner) = &snapshot.attached {
        owner_keys.extend(by_owner.keys().cloned());
        project.attached.insert(table.to_owned(), by_owner.clone());
    }
    for key in table_keys {
        project.mark_record_dirty(table, &key);
    }
    if !owner_keys.is_empty() {
        let owner_table = schema
            .attach_to
            .as_ref()
            .map(|attachment| attachment.table.clone())
            .unwrap_or_else(|| table.to_owned());
        for key in owner_keys {
            project.mark_record_dirty(&owner_table, &key);
        }
    }
}

fn join_location(location: &str, name: &str) -> String {
    if location.is_empty() {
        name.to_owned()
    } else {
        format!("{location}.{name}")
    }
}

fn walk_structs_located<F>(
    record: &mut Record,
    parent: &[String],
    location: &str,
    f: &mut F,
) -> bool
where
    F: FnMut(&mut Record, &str) -> bool,
{
    let Some((first, rest)) = parent.split_first() else {
        return f(record, location);
    };
    let Some(value) = record.get_mut(first) else {
        return false;
    };
    let next = join_location(location, first);
    walk_value_located(value, rest, &next, f)
}

fn walk_value_located<F>(value: &mut Value, parent: &[String], location: &str, f: &mut F) -> bool
where
    F: FnMut(&mut Record, &str) -> bool,
{
    match value {
        Value::Struct(record) => walk_structs_located(record, parent, location, f),
        Value::List(items) => {
            let mut changed = false;
            for (index, item) in items.iter_mut().enumerate() {
                let child = format!("{location}[{index}]");
                changed |= walk_value_located(item, parent, &child, f);
            }
            changed
        }
        _ => false,
    }
}

fn insert_field_value(record: &mut Record, full_path: &[String], value: Value) -> bool {
    let Some((leaf, parent)) = full_path.split_last() else {
        return false;
    };
    if parent.is_empty() {
        record.insert(leaf.clone(), value);
        return true;
    }
    walk_structs_located(record, parent, "", &mut |target, _| {
        target.insert(leaf.clone(), value.clone());
        true
    })
}

fn rename_record_key(record: &mut Record, old_name: &str, new_name: &str) -> bool {
    if old_name == new_name || !record.contains_key(old_name) {
        return false;
    }
    let entries = std::mem::take(record);
    for (name, value) in entries {
        if name == old_name {
            record.insert(new_name.to_owned(), value);
        } else {
            record.insert(name, value);
        }
    }
    true
}

fn rename_field_value(
    record: &mut Record,
    parent: &[String],
    old_name: &str,
    new_name: &str,
) -> bool {
    if parent.is_empty() {
        return rename_record_key(record, old_name, new_name);
    }
    walk_structs_located(record, parent, "", &mut |target, _| {
        rename_record_key(target, old_name, new_name)
    })
}

fn remove_leaf_value(record: &mut Record, full_path: &[String]) -> bool {
    let Some((leaf, parent)) = full_path.split_last() else {
        return false;
    };
    if parent.is_empty() {
        return record.shift_remove(leaf).is_some();
    }
    walk_structs_located(record, parent, "", &mut |target, _| {
        target.shift_remove(leaf).is_some()
    })
}

fn remove_field_value(
    record: &mut Record,
    full_path: &[String],
    key: &Key,
    out: &mut Vec<RemovedFieldValue>,
) {
    let Some((leaf, parent)) = full_path.split_last() else {
        return;
    };
    if parent.is_empty() {
        if let Some(value) = record.shift_remove(leaf) {
            out.push(RemovedFieldValue {
                record: key.clone(),
                location: "root".to_owned(),
                value,
            });
        }
        return;
    }
    walk_structs_located(record, parent, "", &mut |target, location| {
        if let Some(value) = target.shift_remove(leaf) {
            out.push(RemovedFieldValue {
                record: key.clone(),
                location: if location.is_empty() {
                    "root".to_owned()
                } else {
                    location.to_owned()
                },
                value,
            });
        }
        true
    });
}

fn collect_value_failures(
    project: &Project,
    schema: &Schema,
    table: &str,
    path: &[String],
    new_ty: &FieldType,
) -> Vec<SchemaValueFailure> {
    let field_is_ref =
        locate_field(&schema.fields, path).is_some_and(|field| field.reference.is_some());
    let mut failures = Vec::new();
    let mut inspect_record = |key: &Key, record: &Record| {
        visit_field_values(record, path, "", &mut |location, value| {
            check_value_fit(
                value,
                new_ty,
                schema,
                field_is_ref,
                location,
                &mut failures,
                key,
                table,
            );
        });
    };
    if let Some(records) = project.tables.get(table) {
        for (key, record) in records {
            inspect_record(key, record);
        }
    }
    if let Some(by_owner) = project.attached.get(table) {
        for (key, records) in by_owner {
            for record in records {
                inspect_record(key, record);
            }
        }
    }
    failures
}

fn visit_field_values(
    record: &Record,
    path: &[String],
    location: &str,
    visit: &mut impl FnMut(&str, &Value),
) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    let next = join_location(location, first);
    let Some(value) = record.get(first) else {
        return;
    };
    if rest.is_empty() {
        visit(&next, value);
    } else {
        visit_value_values(value, rest, &next, visit);
    }
}

fn visit_value_values(
    value: &Value,
    path: &[String],
    location: &str,
    visit: &mut impl FnMut(&str, &Value),
) {
    match value {
        Value::Struct(record) => visit_field_values(record, path, location, visit),
        Value::List(items) => {
            for (index, item) in items.iter().enumerate() {
                let child = format!("{location}[{index}]");
                visit_value_values(item, path, &child, visit);
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn check_value_fit(
    value: &Value,
    ty: &FieldType,
    schema: &Schema,
    allow_ref: bool,
    path: &str,
    failures: &mut Vec<SchemaValueFailure>,
    key: &Key,
    table: &str,
) {
    let failure = |failures: &mut Vec<SchemaValueFailure>, message: String| {
        failures.push(SchemaValueFailure {
            table: table.to_owned(),
            record: key.clone(),
            field: path.to_owned(),
            value: value.clone(),
            message,
        });
    };
    match ty {
        FieldType::Int { min, max } => match value {
            Value::Int(number) => {
                if number < min || number > max {
                    failure(failures, format!("value {number} is outside {min}..={max}"));
                }
            }
            Value::Ref(reference) if allow_ref => match reference {
                RefValue::None => {
                    if !(*min..=*max).contains(&0) {
                        failure(failures, format!("value 0 is outside {min}..={max}"));
                    }
                }
                RefValue::Dangling(id) => {
                    let number = i64::from(*id);
                    if number < *min || number > *max {
                        failure(failures, format!("value {number} is outside {min}..={max}"));
                    }
                }
                RefValue::Key(_) => {}
            },
            other => failure(failures, format!("expected int, found {other:?}")),
        },
        FieldType::String { max_length } => match value {
            Value::Str(text) => {
                if text.len() > *max_length as usize {
                    failure(
                        failures,
                        format!(
                            "string is {} bytes, longer than maximum {max_length}",
                            text.len()
                        ),
                    );
                }
            }
            other => failure(failures, format!("expected string, found {other:?}")),
        },
        FieldType::Bool => {
            if !matches!(value, Value::Bool(_)) {
                failure(failures, format!("expected bool, found {value:?}"));
            }
        }
        FieldType::Enum { name } => match value {
            Value::Enum(variant) => {
                let valid = schema
                    .enum_def(name)
                    .is_some_and(|def| def.values.contains_key(variant));
                if !valid {
                    failure(
                        failures,
                        format!("`{variant}` is not a value of enum `{name}`"),
                    );
                }
            }
            other => failure(failures, format!("expected enum `{name}`, found {other:?}")),
        },
        FieldType::List {
            item,
            min_items,
            max_items,
        } => match value {
            Value::List(values) => {
                if values.len() < *min_items as usize || values.len() > *max_items as usize {
                    failure(
                        failures,
                        format!(
                            "list has {} item(s), outside {min_items}..={max_items}",
                            values.len()
                        ),
                    );
                }
                for (index, item_value) in values.iter().enumerate() {
                    let child_path = format!("{path}[{index}]");
                    check_value_fit(
                        item_value,
                        item,
                        schema,
                        allow_ref,
                        &child_path,
                        failures,
                        key,
                        table,
                    );
                }
            }
            other => failure(failures, format!("expected list, found {other:?}")),
        },
        FieldType::Struct(fields) => match value {
            Value::Struct(record) => {
                for field in fields {
                    let child_path = join_location(path, &field.name);
                    match record.get(&field.name) {
                        Some(value) => check_value_fit(
                            value,
                            &field.ty,
                            schema,
                            field.reference.is_some(),
                            &child_path,
                            failures,
                            key,
                            table,
                        ),
                        None => failures.push(SchemaValueFailure {
                            table: table.to_owned(),
                            record: key.clone(),
                            field: child_path,
                            value: value.clone(),
                            message: format!("missing field `{}`", field.name),
                        }),
                    }
                }
                for name in record.keys() {
                    if !fields.iter().any(|field| field.name == *name) {
                        failures.push(SchemaValueFailure {
                            table: table.to_owned(),
                            record: key.clone(),
                            field: join_location(path, name),
                            value: value.clone(),
                            message: format!("unexpected field `{name}`"),
                        });
                    }
                }
            }
            other => failure(failures, format!("expected struct, found {other:?}")),
        },
    }
}

fn sanitize_backup_part(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        "field".to_owned()
    } else {
        out
    }
}

fn backup_directory_name(
    table: &str,
    path: &SchemaFieldPath,
    removed: &[RemovedFieldValue],
) -> String {
    let mut material = format!("{table}|{path}");
    for value in removed {
        material.push('|');
        material.push_str(value.record.as_str());
        material.push('|');
        material.push_str(&value.location);
        material.push('|');
        material.push_str(&format!("{:?}", value.value));
    }
    let hash = crate::project::hash_bytes(material.as_bytes());
    let leaf = path
        .segments()
        .last()
        .map(String::as_str)
        .unwrap_or("field");
    format!(
        "remove-{}-{}-{}",
        sanitize_backup_part(table),
        sanitize_backup_part(leaf),
        &hash[..8.min(hash.len())]
    )
}

fn value_to_toml(value: &Value) -> toml::Value {
    match value {
        Value::Int(number) => toml::Value::Integer(*number),
        Value::Str(text) => toml::Value::String(text.clone()),
        Value::Bool(flag) => toml::Value::Boolean(*flag),
        Value::Enum(variant) => toml::Value::String(variant.clone()),
        Value::List(values) => toml::Value::Array(values.iter().map(value_to_toml).collect()),
        Value::Struct(record) => {
            let mut table = toml::Table::new();
            for (name, value) in record {
                table.insert(name.clone(), value_to_toml(value));
            }
            toml::Value::Table(table)
        }
        Value::Ref(RefValue::None) => toml::Value::Integer(0),
        Value::Ref(RefValue::Dangling(id)) => toml::Value::Integer(i64::from(*id)),
        Value::Ref(RefValue::Key(key)) => toml::Value::String(key.as_str().to_owned()),
    }
}

fn backup_document(table: &str, path: &SchemaFieldPath, removed: &[RemovedFieldValue]) -> String {
    let mut root = toml::Table::new();
    root.insert("table".to_owned(), toml::Value::String(table.to_owned()));
    root.insert("field".to_owned(), toml::Value::String(path.to_string()));
    let mut entries = Vec::with_capacity(removed.len());
    for value in removed {
        let mut entry = toml::Table::new();
        entry.insert(
            "record".to_owned(),
            toml::Value::String(value.record.as_str().to_owned()),
        );
        entry.insert(
            "location".to_owned(),
            toml::Value::String(value.location.clone()),
        );
        entry.insert("value".to_owned(), value_to_toml(&value.value));
        entries.push(toml::Value::Table(entry));
    }
    root.insert("removed".to_owned(), toml::Value::Array(entries));
    toml::to_string(&root).unwrap_or_else(|error| format!("# backup encoding failed: {error}\n"))
}

/// Byte range for one encoded field (record path such as `spec1` or
/// `trades[0].item_id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldByteRange {
    pub path: String,
    pub range: Range<usize>,
}

/// Byte range for one encoded layout item, addressed by its index path in the
/// layout tree (`[0]`, `[9]` and nested `[9, 0, 1]` ...). Repeated array items
/// produce one entry per occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutItemByteRange {
    pub path: Vec<usize>,
    pub field: Option<String>,
    pub length: Option<String>,
    pub record_path: String,
    pub range: Range<usize>,
}

/// The encoded bytes of one record body plus per-field and per-layout-item
/// byte ranges for the schema editor's hex view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SampleEncoding {
    pub layout: String,
    pub bytes: Vec<u8>,
    pub fields: Vec<FieldByteRange>,
    pub items: Vec<LayoutItemByteRange>,
}

/// Encodes one record with `schema` in `layout` (record body, without the file
/// header) and returns per-field and per-layout-item byte ranges.
///
/// The bytes match `eostudio_formats::codec::encode_record`. Records from a
/// project hold reference values as keys; convert them with
/// `record::refs_to_ids` before calling this function (as with the codec).
pub fn encode_sample(
    schema: &Schema,
    layout: &str,
    record: &Record,
) -> Result<SampleEncoding, SchemaEditError> {
    let layout_def = schema
        .layout(layout)
        .ok_or_else(|| SchemaEditError::UnknownLayout {
            table: schema.table.clone(),
            format: layout.to_owned(),
        })?;
    let mut encoder = SampleEncoder::new();
    if layout_def.kind == crate::schema::LayoutKind::Single {
        // A single-document layout (EMF maps) encodes one document: its magic,
        // field-bound header items and body items all bind to document fields
        // (header fields plus synthetic layer fields).
        let fields = schema.document_fields();
        if let Some(magic) = &layout_def.header.magic {
            let start = encoder.offset;
            encoder.add_bytes(magic.as_bytes());
            let end = encoder.offset;
            encoder.fields.push(FieldByteRange {
                path: "magic".to_owned(),
                range: start..end,
            });
        }
        encode_record_items_sample(
            schema,
            &fields,
            &layout_def.header.fields,
            record,
            &mut encoder,
            &[],
            "header",
        )?;
        encode_record_items_sample(
            schema,
            &fields,
            &layout_def.items,
            record,
            &mut encoder,
            &[],
            "",
        )?;
    } else {
        encode_record_items_sample(
            schema,
            &schema.fields,
            &layout_def.items,
            record,
            &mut encoder,
            &[],
            "",
        )?;
    }
    Ok(SampleEncoding {
        layout: layout.to_owned(),
        bytes: encoder.writer.to_byte_array().to_vec(),
        fields: encoder.fields,
        items: encoder.items,
    })
}

struct SampleEncoder {
    writer: EoWriter,
    offset: usize,
    fields: Vec<FieldByteRange>,
    items: Vec<LayoutItemByteRange>,
}

impl SampleEncoder {
    fn new() -> Self {
        Self {
            writer: EoWriter::new(),
            offset: 0,
            fields: Vec::new(),
            items: Vec::new(),
        }
    }

    fn add_bytes(&mut self, bytes: &[u8]) {
        self.writer.add_bytes(bytes);
        self.offset += bytes.len();
    }

    fn add_scalar(
        &mut self,
        encoding: ScalarEncoding,
        value: i64,
        field: &str,
    ) -> Result<(), SchemaEditError> {
        let start = self.offset;
        if value < 0 || value > encoding.max_value() {
            return Err(SchemaEditError::Encode {
                offset: start,
                field: field.to_owned(),
                message: format!(
                    "value {value} does not fit {} (0..={})",
                    encoding.name(),
                    encoding.max_value()
                ),
            });
        }
        let result = match encoding {
            ScalarEncoding::Char => self.writer.add_char(value as i32),
            ScalarEncoding::Short => self.writer.add_short(value as i32),
            ScalarEncoding::Three => self.writer.add_three(value as i32),
            ScalarEncoding::Int => i32::try_from(value)
                .map_err(|error| eolib::data::EoWriterError::Other(error.to_string()))
                .and_then(|value| self.writer.add_int(value)),
            ScalarEncoding::Byte => {
                self.writer.add_byte(value as u8);
                Ok(())
            }
        };
        result.map_err(|error| SchemaEditError::Encode {
            offset: start,
            field: field.to_owned(),
            message: error.to_string(),
        })?;
        self.offset += scalar_width(encoding);
        Ok(())
    }

    fn push_item(
        &mut self,
        path: &[usize],
        field: Option<String>,
        length: Option<String>,
        record_path: &str,
        range: Range<usize>,
    ) {
        self.items.push(LayoutItemByteRange {
            path: path.to_vec(),
            field,
            length,
            record_path: record_path.to_owned(),
            range,
        });
    }
}

fn scalar_width(encoding: ScalarEncoding) -> usize {
    match encoding {
        ScalarEncoding::Char | ScalarEncoding::Byte => 1,
        ScalarEncoding::Short => 2,
        ScalarEncoding::Three => 3,
        ScalarEncoding::Int => 4,
    }
}

fn scalar_encoding_for_prefix(prefix: LengthPrefix) -> ScalarEncoding {
    match prefix {
        LengthPrefix::Char => ScalarEncoding::Char,
        LengthPrefix::Short => ScalarEncoding::Short,
    }
}

fn default_for_field_sample(field: &Field, schema: &Schema) -> Value {
    if let Some(default) = &field.default {
        return value_from_default(default);
    }
    type_default(&field.ty, schema)
}

fn encode_sample_text(text: &str, offset: usize, field: &str) -> Result<Vec<u8>, SchemaEditError> {
    encode_cp1252(text).map_err(|error| SchemaEditError::Encode {
        offset,
        field: field.to_owned(),
        message: error.to_string(),
    })
}

/// The client's reverse-and-mirror map text transform
/// (eo-verity `client/game-0.3.29k/Packetcontrols.cpp:638-685`), mirroring
/// `eostudio-formats::emf` and `codec::encode_map_text_in_place`.
fn sample_map_text_in_place(buf: &mut [u8]) {
    let parity = (buf.len() + 1) % 2;
    for (index, byte) in buf.iter_mut().enumerate() {
        *byte = match (index % 2 != parity, *byte) {
            (true, ch @ 34..=125) => 125 - ch + 34,
            (false, ch @ 34..=79) => 79 - ch + 34,
            (false, ch @ 80..=125) => 125 - ch + 80,
            _ => *byte,
        };
    }
    buf.reverse();
}

fn encode_record_items_sample(
    schema: &Schema,
    fields: &[Field],
    items: &[LayoutItem],
    record: &Record,
    encoder: &mut SampleEncoder,
    layout_path: &[usize],
    field_prefix: &str,
) -> Result<(), SchemaEditError> {
    for (index, item) in items.iter().enumerate() {
        let mut item_path = layout_path.to_vec();
        item_path.push(index);
        let start = encoder.offset;
        match &item.encoding {
            Encoding::Length { name, encoding } => {
                let length = compute_length_sample(
                    schema,
                    fields,
                    items,
                    name,
                    record,
                    encoder.offset,
                    field_prefix,
                )?;
                let path = if field_prefix.is_empty() {
                    format!("#{name}")
                } else {
                    format!("{field_prefix}.#{name}")
                };
                encoder.add_scalar(*encoding, length, &path)?;
                let end = encoder.offset;
                encoder.push_item(
                    &item_path,
                    None,
                    Some(name.clone()),
                    field_prefix,
                    start..end,
                );
            }
            _ => {
                let Some(field_name) = item.field.as_deref() else {
                    let path = if field_prefix.is_empty() {
                        "#reserved".to_owned()
                    } else {
                        format!("{field_prefix}.#reserved")
                    };
                    match &item.encoding {
                        Encoding::Char
                        | Encoding::Short
                        | Encoding::Three
                        | Encoding::Int
                        | Encoding::Byte => {
                            let scalar = match &item.encoding {
                                Encoding::Char => ScalarEncoding::Char,
                                Encoding::Short => ScalarEncoding::Short,
                                Encoding::Three => ScalarEncoding::Three,
                                Encoding::Int => ScalarEncoding::Int,
                                Encoding::Byte => ScalarEncoding::Byte,
                                _ => unreachable!(),
                            };
                            encoder.add_scalar(scalar, 0, &path)?;
                        }
                        Encoding::Scaled { encoding, .. } => {
                            encoder.add_scalar(*encoding, 0, &path)?;
                        }
                        Encoding::FixedString { length, pad } => {
                            let bytes = vec![*pad; *length as usize];
                            encoder.add_bytes(&bytes);
                        }
                        _ => {
                            return Err(SchemaEditError::Encode {
                                offset: encoder.offset,
                                field: field_prefix.to_owned(),
                                message: "layout item has no field binding".to_owned(),
                            });
                        }
                    }
                    let end = encoder.offset;
                    encoder.push_item(&item_path, None, None, &path, start..end);
                    continue;
                };
                let field = fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .ok_or_else(|| SchemaEditError::Encode {
                        offset: encoder.offset,
                        field: join_location(field_prefix, field_name),
                        message: format!("layout refers to missing field `{field_name}`"),
                    })?;
                let path = join_location(field_prefix, field_name);
                let value = record
                    .get(field_name)
                    .cloned()
                    .unwrap_or_else(|| default_for_field_sample(field, schema));
                let value = if field.reference.is_some() {
                    match value {
                        Value::Int(_) => value,
                        Value::Ref(RefValue::None) => Value::Int(0),
                        Value::Ref(RefValue::Dangling(id)) => Value::Int(i64::from(id)),
                        other => {
                            return Err(SchemaEditError::Encode {
                                offset: encoder.offset,
                                field: path,
                                message: format!(
                                    "reference field expects an int id (convert {other:?} references to ids before encoding)"
                                ),
                            });
                        }
                    }
                } else {
                    value
                };
                encode_encoding_sample(
                    schema,
                    &item.encoding,
                    &field.ty,
                    &value,
                    encoder,
                    &item_path,
                    &path,
                )?;
                let end = encoder.offset;
                encoder.fields.push(FieldByteRange {
                    path: path.clone(),
                    range: start..end,
                });
                encoder.push_item(
                    &item_path,
                    Some(field_name.to_owned()),
                    None,
                    &path,
                    start..end,
                );
            }
        }
    }
    Ok(())
}

fn compute_length_sample(
    schema: &Schema,
    fields: &[Field],
    items: &[LayoutItem],
    length_name: &str,
    record: &Record,
    offset: usize,
    path_prefix: &str,
) -> Result<i64, SchemaEditError> {
    for item in items {
        match &item.encoding {
            Encoding::String {
                length: StringLength::Length(name),
            } if name == length_name => {
                let field_name = item
                    .field
                    .as_deref()
                    .ok_or_else(|| SchemaEditError::Encode {
                        offset,
                        field: path_prefix.to_owned(),
                        message: "length item has no field binding".to_owned(),
                    })?;
                let field = fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .ok_or_else(|| SchemaEditError::Encode {
                        offset,
                        field: join_location(path_prefix, field_name),
                        message: format!("layout refers to missing field `{field_name}`"),
                    })?;
                let path = join_location(path_prefix, field_name);
                let value = record
                    .get(field_name)
                    .cloned()
                    .unwrap_or_else(|| default_for_field_sample(field, schema));
                let Value::Str(text) = value else {
                    return Err(SchemaEditError::Encode {
                        offset,
                        field: path,
                        message: "string length item requires a string value".to_owned(),
                    });
                };
                let bytes = encode_sample_text(&text, offset, &path)?;
                let FieldType::String { max_length } = &field.ty else {
                    return Err(SchemaEditError::Encode {
                        offset,
                        field: path,
                        message: "length item bound to non-string field".to_owned(),
                    });
                };
                if u32::try_from(bytes.len()).map_or(true, |len| len > *max_length) {
                    return Err(SchemaEditError::Encode {
                        offset,
                        field: path,
                        message: format!(
                            "string length {} exceeds max_length {max_length}",
                            bytes.len()
                        ),
                    });
                }
                return i64::try_from(bytes.len()).map_err(|_| SchemaEditError::Encode {
                    offset,
                    field: path,
                    message: "string is too long".to_owned(),
                });
            }
            Encoding::Array {
                count: ArrayCount::Length(name),
                ..
            } if name == length_name => {
                let field_name = item
                    .field
                    .as_deref()
                    .ok_or_else(|| SchemaEditError::Encode {
                        offset,
                        field: path_prefix.to_owned(),
                        message: "length item has no field binding".to_owned(),
                    })?;
                let field = fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .ok_or_else(|| SchemaEditError::Encode {
                        offset,
                        field: join_location(path_prefix, field_name),
                        message: format!("layout refers to missing field `{field_name}`"),
                    })?;
                let path = join_location(path_prefix, field_name);
                let value = record
                    .get(field_name)
                    .cloned()
                    .unwrap_or_else(|| default_for_field_sample(field, schema));
                let Value::List(values) = value else {
                    return Err(SchemaEditError::Encode {
                        offset,
                        field: path,
                        message: "array count item requires a list value".to_owned(),
                    });
                };
                return i64::try_from(values.len()).map_err(|_| SchemaEditError::Encode {
                    offset,
                    field: path,
                    message: "list is too long".to_owned(),
                });
            }
            _ => {}
        }
    }
    Err(SchemaEditError::Encode {
        offset,
        field: join_location(path_prefix, &format!("#{length_name}")),
        message: format!("layout length `{length_name}` has no consumer"),
    })
}

fn encode_encoding_sample(
    schema: &Schema,
    encoding: &Encoding,
    ty: &FieldType,
    value: &Value,
    encoder: &mut SampleEncoder,
    item_path: &[usize],
    path: &str,
) -> Result<(), SchemaEditError> {
    if let Encoding::Named { encoding, .. } = encoding {
        return encode_encoding_sample(schema, encoding, ty, value, encoder, item_path, path);
    }
    let start = encoder.offset;
    match encoding {
        Encoding::Scaled {
            encoding: inner,
            numerator,
            denominator,
        } => {
            let FieldType::Int { .. } = ty else {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "scaled encoding requires an int field, got {}",
                        ty.kind_name()
                    ),
                });
            };
            let Value::Int(canonical) = value else {
                return Err(type_error_sample(value, "int", start, path));
            };
            let numerator = i128::from(*numerator);
            let denominator = i128::from(*denominator);
            let rounded = (i128::from(*canonical) * numerator + denominator / 2) / denominator;
            let stored: i64 = rounded.try_into().map_err(|_| SchemaEditError::Encode {
                offset: start,
                field: path.to_owned(),
                message: format!("scaled value {canonical} overflows"),
            })?;
            encoder.add_scalar(*inner, stored, path)
        }
        Encoding::Char | Encoding::Short | Encoding::Three | Encoding::Int | Encoding::Byte => {
            let scalar = match encoding {
                Encoding::Char => ScalarEncoding::Char,
                Encoding::Short => ScalarEncoding::Short,
                Encoding::Three => ScalarEncoding::Three,
                Encoding::Int => ScalarEncoding::Int,
                Encoding::Byte => ScalarEncoding::Byte,
                _ => unreachable!("matched scalar encoding"),
            };
            let number = match ty {
                FieldType::Int { .. } => {
                    let Value::Int(number) = value else {
                        return Err(type_error_sample(value, "int", start, path));
                    };
                    *number
                }
                FieldType::Bool => match value {
                    Value::Bool(true) => 1,
                    Value::Bool(false) => 0,
                    other => return Err(type_error_sample(other, "bool", start, path)),
                },
                FieldType::Enum { name } => {
                    let Value::Enum(variant) = value else {
                        return Err(type_error_sample(value, "enum", start, path));
                    };
                    let definition =
                        schema
                            .enum_def(name)
                            .ok_or_else(|| SchemaEditError::Encode {
                                offset: start,
                                field: path.to_owned(),
                                message: format!("unknown enum `{name}`"),
                            })?;
                    definition
                        .value(variant)
                        .ok_or_else(|| SchemaEditError::Encode {
                            offset: start,
                            field: path.to_owned(),
                            message: format!("`{variant}` is not a value of enum `{name}`"),
                        })?
                }
                other => {
                    return Err(SchemaEditError::Encode {
                        offset: start,
                        field: path.to_owned(),
                        message: format!(
                            "scalar encoding cannot hold field type {}",
                            other.kind_name()
                        ),
                    });
                }
            };
            encoder.add_scalar(scalar, number, path)
        }
        Encoding::Length { .. } => Err(SchemaEditError::Encode {
            offset: start,
            field: path.to_owned(),
            message: "length item cannot be encoded as a field value".to_owned(),
        }),
        Encoding::Text { length, transform } => {
            let FieldType::String { max_length } = ty else {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "text encoding requires a string field, got {}",
                        ty.kind_name()
                    ),
                });
            };
            let Value::Str(text) = value else {
                return Err(type_error_sample(value, "string", start, path));
            };
            let mut bytes = encode_sample_text(text, start, path)?;
            if u32::try_from(bytes.len()).map_or(true, |len| len > *max_length) {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "string length {} exceeds max_length {max_length}",
                        bytes.len()
                    ),
                });
            }
            let transform_emf = matches!(transform, crate::schema::TextTransform::EmfMapString);
            match length {
                crate::schema::TextLength::Fixed { length, pad } => {
                    if bytes.len() > *length as usize {
                        return Err(SchemaEditError::Encode {
                            offset: start,
                            field: path.to_owned(),
                            message: format!(
                                "string length {} exceeds fixed field length {length}",
                                bytes.len()
                            ),
                        });
                    }
                    let mut field = vec![*pad; *length as usize];
                    field[..bytes.len()].copy_from_slice(&bytes);
                    if transform_emf {
                        sample_map_text_in_place(&mut field);
                    }
                    encoder.add_bytes(&field);
                }
                crate::schema::TextLength::Prefix { prefix, offset } => {
                    let stored = i64::try_from(bytes.len())
                        .ok()
                        .and_then(|len| len.checked_add(i64::from(*offset)))
                        .ok_or_else(|| SchemaEditError::Encode {
                            offset: start,
                            field: path.to_owned(),
                            message: "encoded text length overflows".to_owned(),
                        })?;
                    if transform_emf {
                        sample_map_text_in_place(&mut bytes);
                    }
                    encoder.add_scalar(scalar_encoding_for_prefix(*prefix), stored, path)?;
                    encoder.add_bytes(&bytes);
                }
            }
            Ok(())
        }
        Encoding::Named { .. } => unreachable!("named encodings resolve above"),
        Encoding::String { length } => {
            let FieldType::String { max_length } = ty else {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "string encoding requires a string field, got {}",
                        ty.kind_name()
                    ),
                });
            };
            let Value::Str(text) = value else {
                return Err(type_error_sample(value, "string", start, path));
            };
            let bytes = encode_sample_text(text, start, path)?;
            if u32::try_from(bytes.len()).map_or(true, |len| len > *max_length) {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "string length {} exceeds max_length {max_length}",
                        bytes.len()
                    ),
                });
            }
            if let StringLength::Prefix(prefix) = length {
                let len = i64::try_from(bytes.len()).map_err(|_| SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: "string is too long".to_owned(),
                })?;
                encoder.add_scalar(scalar_encoding_for_prefix(*prefix), len, path)?;
            }
            encoder.add_bytes(&bytes);
            Ok(())
        }
        Encoding::FixedString { length, pad } => {
            let FieldType::String { max_length } = ty else {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "fixed_string encoding requires a string field, got {}",
                        ty.kind_name()
                    ),
                });
            };
            let Value::Str(text) = value else {
                return Err(type_error_sample(value, "string", start, path));
            };
            let bytes = encode_sample_text(text, start, path)?;
            if bytes.len() > *length as usize
                || u32::try_from(bytes.len()).map_or(true, |len| len > *max_length)
            {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "string length {} exceeds fixed_string({length})/max_length {max_length}",
                        bytes.len()
                    ),
                });
            }
            encoder.add_bytes(&bytes);
            let padding = vec![*pad; *length as usize - bytes.len()];
            encoder.add_bytes(&padding);
            Ok(())
        }
        Encoding::Array { count, items } => {
            let FieldType::List {
                item: element_ty,
                min_items,
                max_items,
            } = ty
            else {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "array encoding requires a list field, got {}",
                        ty.kind_name()
                    ),
                });
            };
            let Value::List(values) = value else {
                return Err(type_error_sample(value, "list", start, path));
            };
            if values.len() < *min_items as usize || values.len() > *max_items as usize {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "list length {} outside {min_items}..={max_items}",
                        values.len()
                    ),
                });
            }
            let write_count = match count {
                ArrayCount::Fixed(count) => {
                    if values.len() != *count as usize {
                        return Err(SchemaEditError::Encode {
                            offset: start,
                            field: path.to_owned(),
                            message: format!(
                                "array needs exactly {count} items, got {}",
                                values.len()
                            ),
                        });
                    }
                    *count
                }
                ArrayCount::FixedPadded(count) => {
                    if values.len() > *count as usize {
                        return Err(SchemaEditError::Encode {
                            offset: start,
                            field: path.to_owned(),
                            message: format!(
                                "array holds at most {count} items, got {}",
                                values.len()
                            ),
                        });
                    }
                    *count
                }
                ArrayCount::Length(_) => {
                    u32::try_from(values.len()).map_err(|_| SchemaEditError::Encode {
                        offset: start,
                        field: path.to_owned(),
                        message: "list is too long".to_owned(),
                    })?
                }
            };
            for index in 0..write_count as usize {
                let element_path = format!("{path}[{index}]");
                let owned_default;
                let element = match values.get(index) {
                    Some(value) => value,
                    None => {
                        owned_default = type_default(element_ty, schema);
                        &owned_default
                    }
                };
                match element_ty.as_ref() {
                    FieldType::Struct(subfields) => {
                        let Value::Struct(element_record) = element else {
                            return Err(type_error_sample(
                                element,
                                "struct",
                                encoder.offset,
                                &element_path,
                            ));
                        };
                        if items.len() == 1
                            && items[0].field.is_none()
                            && let Encoding::Struct { items: inner } = &items[0].encoding
                        {
                            let mut child_path = item_path.to_vec();
                            child_path.push(0);
                            let element_start = encoder.offset;
                            encode_record_items_sample(
                                schema,
                                subfields,
                                inner,
                                element_record,
                                encoder,
                                &child_path,
                                &element_path,
                            )?;
                            let end = encoder.offset;
                            encoder.push_item(
                                &child_path,
                                None,
                                None,
                                &element_path,
                                element_start..end,
                            );
                        } else {
                            encode_record_items_sample(
                                schema,
                                subfields,
                                items,
                                element_record,
                                encoder,
                                item_path,
                                &element_path,
                            )?;
                        }
                    }
                    other => {
                        let (child, child_path) = match items.as_slice() {
                            [child] if child.field.is_none() => {
                                let mut child_path = item_path.to_vec();
                                child_path.push(0);
                                (child, child_path)
                            }
                            _ => {
                                return Err(SchemaEditError::Encode {
                                    offset: encoder.offset,
                                    field: element_path,
                                    message: "array item has no field binding".to_owned(),
                                });
                            }
                        };
                        let element_start = encoder.offset;
                        encode_encoding_sample(
                            schema,
                            &child.encoding,
                            other,
                            element,
                            encoder,
                            &child_path,
                            &element_path,
                        )?;
                        let end = encoder.offset;
                        encoder.push_item(
                            &child_path,
                            None,
                            None,
                            &element_path,
                            element_start..end,
                        );
                    }
                }
            }
            Ok(())
        }
        Encoding::Struct { items } => {
            let FieldType::Struct(subfields) = ty else {
                return Err(SchemaEditError::Encode {
                    offset: start,
                    field: path.to_owned(),
                    message: format!(
                        "struct encoding requires a struct field, got {}",
                        ty.kind_name()
                    ),
                });
            };
            let Value::Struct(record) = value else {
                return Err(type_error_sample(value, "struct", start, path));
            };
            encode_record_items_sample(schema, subfields, items, record, encoder, item_path, path)
        }
    }
}

fn type_error_sample(value: &Value, expected: &str, offset: usize, field: &str) -> SchemaEditError {
    let actual = match value {
        Value::Int(_) => "int",
        Value::Str(_) => "string",
        Value::Bool(_) => "bool",
        Value::Enum(_) => "enum",
        Value::List(_) => "list",
        Value::Struct(_) => "struct",
        Value::Ref(_) => "reference",
    };
    SchemaEditError::Encode {
        offset,
        field: field.to_owned(),
        message: format!("expected {expected}, found {actual}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{MemoryFs, blank_record, fs::Fs};
    use crate::record::record_to_toml;
    use crate::validate;
    use std::collections::BTreeMap;

    fn key(name: &str) -> Key {
        Key::new(name).expect("valid key")
    }

    fn item_project() -> Project {
        let mut project = Project::from_preset("0.3.x", "Schema Edit").unwrap();
        let schema = project.schema("items").unwrap().clone();
        for (key_name, name, ty, spec2, special) in [
            ("sword", "Sword", "Teleport", 10, "Normal"),
            ("armor", "Armor", "Armor", 2, "Rare"),
        ] {
            let mut record = blank_record(&schema);
            record.insert("name".to_owned(), Value::Str(name.to_owned()));
            record.insert("type".to_owned(), Value::Enum(ty.to_owned()));
            record.insert("spec2".to_owned(), Value::Int(spec2));
            record.insert("special".to_owned(), Value::Enum(special.to_owned()));
            project.insert_record("items", key(key_name), record);
        }
        project
    }

    fn snapshot(project: &Project) -> (BTreeMap<String, Vec<u8>>, BTreeMap<String, String>) {
        let schemas = project
            .schemas
            .keys()
            .map(|table| {
                (
                    table.clone(),
                    project.schema_files.get(table).cloned().unwrap_or_default(),
                )
            })
            .collect();
        let mut records = BTreeMap::new();
        for (table, table_records) in &project.tables {
            let schema = project.schema(table).expect("schema");
            for (key, record) in table_records {
                records.insert(
                    format!("{table}/{}", key.as_str()),
                    record_to_toml(schema, record, &[]),
                );
            }
        }
        (schemas, records)
    }

    fn assert_round_trip(project: &mut Project, command: &SchemaCommand) {
        let before = snapshot(project);
        let mut refs = RefIndex::build(project);
        command
            .apply(project, &mut refs)
            .expect("schema command applies");
        assert_eq!(refs, RefIndex::build(project));
        command
            .revert(project, &mut refs)
            .expect("schema command reverts");
        assert_eq!(refs, RefIndex::build(project));
        let after = snapshot(project);
        assert_eq!(before.0, after.0, "schema TOML is identical after revert");
        assert_eq!(before.1, after.1, "record TOML is identical after revert");
    }

    fn int_field(name: &str, min: i64, max: i64) -> Field {
        Field {
            name: name.to_owned(),
            ty: FieldType::Int { min, max },
            reserved: false,
            roles: Vec::new(),
            reference: None,
            element_reference: None,
            hints: crate::schema::EditorHints::default(),
            default: Some(DefaultValue::Int(0)),
            span: None,
        }
    }

    #[test]
    fn add_field_fills_default_and_revert_restores() {
        let mut project = item_project();
        let mut field = int_field("m5_extra", 0, 100);
        field.default = Some(DefaultValue::Int(7));
        let command =
            SchemaCommand::add_field(&project, "items", "", 1, field, Some(DefaultValue::Int(7)))
                .unwrap();
        let mut refs = RefIndex::build(&project);
        command.apply(&mut project, &mut refs).unwrap();
        let schema = project.schema("items").unwrap();
        assert_eq!(schema.fields[1].name, "m5_extra");
        for record in project.tables["items"].values() {
            assert_eq!(record.get("m5_extra"), Some(&Value::Int(7)));
        }
        command.revert(&mut project, &mut refs).unwrap();
        assert!(project.schema("items").unwrap().field("m5_extra").is_none());
        for record in project.tables["items"].values() {
            assert!(!record.contains_key("m5_extra"));
        }
        assert_eq!(
            project.schema_files["items"],
            include_bytes!("../presets/0.3.x/items.toml")
        );
    }

    #[test]
    fn rename_field_rewrites_records_conditions_and_layout() {
        let mut project = item_project();
        let command = SchemaCommand::rename_field(&project, "items", "type", "kind").unwrap();
        let mut refs = RefIndex::build(&project);
        let before = snapshot(&project);
        command.apply(&mut project, &mut refs).unwrap();
        let schema = project.schema("items").unwrap();
        assert!(schema.field("kind").is_some());
        assert!(schema.field("type").is_none());
        assert_eq!(
            schema
                .field("spec2")
                .unwrap()
                .hints
                .applies
                .as_ref()
                .unwrap()
                .field,
            "kind"
        );
        assert!(
            schema
                .layout("vanilla")
                .unwrap()
                .items
                .iter()
                .any(|item| item.field.as_deref() == Some("kind"))
        );
        assert!(
            schema
                .layout("vanilla")
                .unwrap()
                .items
                .iter()
                .all(|item| item.field.as_deref() != Some("type"))
        );
        for record in project.tables["items"].values() {
            assert!(record.contains_key("kind"));
            assert!(!record.contains_key("type"));
        }
        command.revert(&mut project, &mut refs).unwrap();
        let after = snapshot(&project);
        assert_eq!(before, after);
    }

    #[test]
    fn remove_field_backs_up_values_and_revert_restores() {
        let mut project = item_project();
        let command = SchemaCommand::remove_field(&project, "items", "special").unwrap();
        let mut refs = RefIndex::build(&project);
        let before = snapshot(&project);
        let result = command.apply(&mut project, &mut refs).unwrap();
        assert_eq!(result.removed_values.len(), 2);
        assert!(
            result
                .removed_values
                .iter()
                .any(|removed| removed.value == Value::Enum("Normal".to_owned()))
        );
        let backup_relative = result.backup_path.expect("backup path");
        assert!(project.schema("items").unwrap().field("special").is_none());
        assert!(
            project
                .schema("items")
                .unwrap()
                .layout("vanilla")
                .unwrap()
                .items
                .iter()
                .all(|item| item.field.as_deref() != Some("special"))
        );
        for record in project.tables["items"].values() {
            assert!(!record.contains_key("special"));
        }
        let fs = MemoryFs::new();
        project.save(&fs, "proj").unwrap();
        let backup_path = format!("proj/.eostudio/backup/{backup_relative}");
        assert!(fs.exists(&backup_path).unwrap());
        let backup = String::from_utf8(fs.read(&backup_path).unwrap()).unwrap();
        assert!(backup.contains("sword"), "{backup}");
        assert!(backup.contains("item"), "{backup}");
        assert!(backup.contains("special"), "{backup}");
        assert!(
            backup.contains("Normal") && backup.contains("Rare"),
            "{backup}"
        );

        command.revert(&mut project, &mut refs).unwrap();
        let after = snapshot(&project);
        assert_eq!(before, after);
        assert_eq!(
            project.tables["items"][&key("sword")].get("special"),
            Some(&Value::Enum("Normal".to_owned()))
        );
    }

    #[test]
    fn change_bounds_and_type_refuse_with_failures_listed() {
        let mut project = item_project();
        let before = snapshot(&project);
        let command = SchemaCommand::change_bounds(&project, "items", "spec2", 0, 5).unwrap();
        let mut refs = RefIndex::build(&project);
        let error = command.apply(&mut project, &mut refs).unwrap_err();
        let SchemaEditError::ValueFailures { failures, .. } = &error else {
            panic!("expected value failures, got {error:?}");
        };
        assert!(
            failures
                .iter()
                .any(|failure| failure.record == key("sword") && failure.field == "spec2"),
            "{failures:?}"
        );
        assert_eq!(
            before,
            snapshot(&project),
            "refused command changes nothing"
        );

        let type_command =
            SchemaCommand::change_type(&project, "items", "weight", FieldType::Bool, None).unwrap();
        let error = type_command.apply(&mut project, &mut refs).unwrap_err();
        let SchemaEditError::ValueFailures { failures, .. } = &error else {
            panic!("expected value failures, got {error:?}");
        };
        assert_eq!(failures.len(), 2);
        assert!(failures.iter().all(|failure| failure.field == "weight"));
        assert_eq!(before, snapshot(&project));

        // A valid bounds change applies and reverts cleanly.
        let widened = SchemaCommand::change_bounds(&project, "items", "spec2", 0, 252).unwrap();
        assert_eq!(
            widened.refresh_kind(),
            SchemaRefresh::Full,
            "the Sample Record page encodes with the field's bounds"
        );
        assert_round_trip(&mut project, &widened);
    }

    #[test]
    fn enum_rename_rewrites_values_and_remove_refuses_used_values() {
        let mut project = item_project();
        let before = snapshot(&project);
        let command = SchemaCommand::rename_enum_value(
            &project,
            "items",
            "ItemType",
            "Teleport",
            "WarpScroll",
        )
        .unwrap();
        let mut refs = RefIndex::build(&project);
        command.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.tables["items"][&key("sword")].get("type"),
            Some(&Value::Enum("WarpScroll".to_owned()))
        );
        let source = String::from_utf8(project.schema_files["items"].clone()).unwrap();
        assert!(source.contains("WarpScroll"), "{source}");
        assert!(
            source.contains("values = [\"WarpScroll\""),
            "conditions follow the rename: {source}"
        );
        command.revert(&mut project, &mut refs).unwrap();
        assert_eq!(before, snapshot(&project));

        let remove =
            SchemaCommand::remove_enum_value(&project, "items", "ItemType", "Teleport").unwrap();
        let error = remove.apply(&mut project, &mut refs).unwrap_err();
        let SchemaEditError::EnumValueInUse { users, .. } = &error else {
            panic!("expected enum value in use, got {error:?}");
        };
        assert!(
            users
                .iter()
                .any(|user| user.record == Some(key("sword")) && user.field == "type"),
            "{users:?}"
        );
        assert!(error.to_string().contains("sword"), "{error}");
        assert_eq!(before, snapshot(&project));

        let add =
            SchemaCommand::add_enum_value(&project, "items", "ItemType", "UnusedM5", 99).unwrap();
        add.apply(&mut project, &mut refs).unwrap();
        let remove_unused =
            SchemaCommand::remove_enum_value(&project, "items", "ItemType", "UnusedM5").unwrap();
        assert_round_trip(&mut project, &remove_unused);
        add.revert(&mut project, &mut refs).unwrap();
        assert_eq!(before, snapshot(&project));
    }

    #[test]
    fn hint_role_ref_applies_cases_group_and_enum_metadata_round_trip() {
        let mut project = item_project();
        let patch = HintPatch {
            label: Some(Some("Special M5".to_owned())),
            help: Some(Some("M5 help text.".to_owned())),
            tooltip: Some(true),
            order: Some(Some(42)),
            ..HintPatch::default()
        };
        let command = SchemaCommand::set_hints(&project, "items", "special", patch).unwrap();
        assert_round_trip(&mut project, &command);

        let command =
            SchemaCommand::set_roles(&project, "items", "special", vec![Role::Amount]).unwrap();
        assert_round_trip(&mut project, &command);

        let command = SchemaCommand::set_ref(
            &project,
            "items",
            "special",
            Some(FieldRef::Table("items".to_owned())),
        )
        .unwrap();
        assert_round_trip(&mut project, &command);

        let applies = Condition {
            field: "type".to_owned(),
            values: vec![ConditionValue::Label("Teleport".to_owned())],
            flag: None,
        };
        let command =
            SchemaCommand::set_applies(&project, "items", "special", Some(applies)).unwrap();
        assert_round_trip(&mut project, &command);

        let cases = project
            .schema("items")
            .unwrap()
            .field("spec2")
            .unwrap()
            .hints
            .cases
            .clone();
        let command = SchemaCommand::set_cases(&project, "items", "spec2", cases).unwrap();
        assert_round_trip(&mut project, &command);

        let group = GroupHints {
            help: Some("M5 section help.".to_owned()),
            ..GroupHints::default()
        };
        let command =
            SchemaCommand::set_group(&project, "items", "M5 Section", Some(group)).unwrap();
        assert_round_trip(&mut project, &command);

        let command = SchemaCommand::set_group(&project, "items", "M5 Section", None).unwrap();
        assert_round_trip(&mut project, &command);

        let flag = SchemaCommand::set_enum_flag(
            &project,
            "items",
            "ItemType",
            "m5flag",
            Some(vec!["Teleport".to_owned(), "Armor".to_owned()]),
        )
        .unwrap();
        assert_round_trip(&mut project, &flag);

        let attr = SchemaCommand::set_enum_attr(
            &project,
            "items",
            "ItemType",
            "Armor",
            "previews",
            Some(EnumAttrValue::List(vec![
                "inventory".to_owned(),
                "equipment".to_owned(),
            ])),
        )
        .unwrap();
        assert_round_trip(&mut project, &attr);

        let mut values = IndexMap::new();
        values.insert("Alpha".to_owned(), 0);
        values.insert("Beta".to_owned(), 1);
        let add_enum = SchemaCommand::add_enum(&project, "items", "M5Enum", values).unwrap();
        let mut refs = RefIndex::build(&project);
        let before = snapshot(&project);
        add_enum.apply(&mut project, &mut refs).unwrap();
        let rename_enum =
            SchemaCommand::rename_enum(&project, "items", "M5Enum", "M5Enum2").unwrap();
        assert_round_trip(&mut project, &rename_enum);
        let remove_enum = SchemaCommand::remove_enum(&project, "items", "M5Enum").unwrap();
        assert_round_trip(&mut project, &remove_enum);
        add_enum.revert(&mut project, &mut refs).unwrap();
        assert_eq!(before, snapshot(&project));
    }

    #[test]
    fn layout_edits_change_sample_bytes_and_round_trip() {
        let mut project = item_project();
        let schema = project.schema("items").unwrap().clone();
        let layout = schema.layout("vanilla").unwrap();
        let special_index = layout
            .items
            .iter()
            .position(|item| item.field.as_deref() == Some("spec2"))
            .expect("spec2 layout item");
        let record = project.tables["items"][&key("sword")].clone();
        let before_sample = encode_sample(&schema, "vanilla", &record).unwrap();
        let command = SchemaCommand::change_layout_encoding(
            &project,
            "items",
            "vanilla",
            vec![special_index],
            Encoding::Short,
        )
        .unwrap();
        let mut refs = RefIndex::build(&project);
        let before = snapshot(&project);
        command.apply(&mut project, &mut refs).unwrap();
        let new_schema = project.schema("items").unwrap().clone();
        let after_sample = encode_sample(&new_schema, "vanilla", &record).unwrap();
        assert_ne!(before_sample.bytes, after_sample.bytes);
        assert_eq!(
            after_sample.bytes.len(),
            before_sample.bytes.len() + 1,
            "char -> short adds one byte"
        );
        let old_range = before_sample
            .fields
            .iter()
            .find(|range| range.path == "spec2")
            .unwrap();
        let new_range = after_sample
            .fields
            .iter()
            .find(|range| range.path == "spec2")
            .unwrap();
        assert_eq!(old_range.range.len(), 1);
        assert_eq!(new_range.range.len(), 2);
        command.revert(&mut project, &mut refs).unwrap();
        assert_eq!(before, snapshot(&project));

        // Insert, move and remove items on the vanilla layout.
        let insert_at = new_schema.layout("vanilla").unwrap().items.len();
        let insert = SchemaCommand::insert_layout_item(
            &project,
            "items",
            "vanilla",
            Vec::new(),
            insert_at,
            LayoutItem {
                field: Some("spec2".to_owned()),
                encoding: Encoding::Char,
                span: None,
            },
        )
        .unwrap();
        // A second binding for the same field is allowed by the schema; it
        // still validates and reverts.
        assert_round_trip(&mut project, &insert);

        let move_command =
            SchemaCommand::move_layout_item(&project, "items", "vanilla", Vec::new(), 2, 3)
                .unwrap();
        assert_round_trip(&mut project, &move_command);

        let remove =
            SchemaCommand::remove_layout_item(&project, "items", "vanilla", vec![special_index])
                .unwrap();
        assert_round_trip(&mut project, &remove);
    }

    #[test]
    fn sample_encoding_ranges_cover_fields_and_layout_items() {
        let project = item_project();
        let schema = project.schema("items").unwrap();
        let record = project.tables["items"][&key("sword")].clone();
        let sample = encode_sample(schema, "vanilla", &record).unwrap();
        assert_eq!(sample.layout, "vanilla");
        assert!(!sample.bytes.is_empty());
        let name = sample
            .fields
            .iter()
            .find(|range| range.path == "name")
            .expect("name range");
        assert!(name.range.end <= sample.bytes.len());
        assert_eq!(
            &sample.bytes[name.range.clone()],
            b"Sword",
            "field range points at the encoded name bytes"
        );
        let spec2 = sample
            .fields
            .iter()
            .find(|range| range.path == "spec2")
            .expect("spec2 range");
        assert_eq!(spec2.range.len(), 1);
        assert_eq!(
            &sample.bytes[spec2.range.clone()],
            &[11_u8],
            "EO char 10 is stored as 11"
        );
        let top_items: Vec<&LayoutItemByteRange> = sample
            .items
            .iter()
            .filter(|item| item.path.len() == 1)
            .collect();
        assert_eq!(
            top_items.len(),
            schema.layout("vanilla").unwrap().items.len()
        );
        let mut cursor = 0;
        for item in &top_items {
            assert_eq!(item.range.start, cursor, "{item:?}");
            cursor = item.range.end;
        }
        assert_eq!(cursor, sample.bytes.len());
        assert!(
            top_items
                .iter()
                .any(|item| item.length.as_deref() == Some("name_length")),
            "named length item has its own range"
        );
    }

    #[test]
    fn per_case_bounds_are_used_by_validation() {
        let mut project = item_project();
        // spec2 = 250 is inside the base char capacity (0..=252) but outside
        // the Teleport case range (0..=249).
        project
            .tables
            .get_mut("items")
            .unwrap()
            .get_mut(&key("sword"))
            .unwrap()
            .insert("spec2".to_owned(), Value::Int(250));
        let refs = RefIndex::build(&project);
        let problems = validate::validate(&project, &refs);
        assert!(
            problems.iter().any(|problem| {
                problem.code == validate::VALUE_OUT_OF_RANGE
                    && problem.message.contains("250")
                    && problem.message.contains("249")
            }),
            "{problems:?}"
        );
        // Armor uses the base field bounds (0..=252), so 250 is in range.
        project
            .tables
            .get_mut("items")
            .unwrap()
            .get_mut(&key("sword"))
            .unwrap()
            .insert("spec2".to_owned(), Value::Int(10));
        project
            .tables
            .get_mut("items")
            .unwrap()
            .get_mut(&key("armor"))
            .unwrap()
            .insert("spec2".to_owned(), Value::Int(250));
        let refs = RefIndex::build(&project);
        let problems = validate::validate(&project, &refs);
        let armor_problem = problems.iter().any(|problem| {
            problem.code == validate::VALUE_OUT_OF_RANGE && problem.message.contains("250")
        });
        assert!(!armor_problem, "{problems:?}");
    }
    #[test]
    fn nested_field_rename_and_remove_round_trip() {
        let mut project = Project::from_preset("0.3.x", "Nested").unwrap();
        let schema = project.schema("shops").unwrap().clone();
        let mut shop = blank_record(&schema);
        shop.insert("name".to_owned(), Value::Str("Store".to_owned()));
        let trade_ty = schema.field("trades").unwrap().ty.clone();
        let FieldType::List { item, .. } = trade_ty else {
            panic!("trades list");
        };
        let mut trade = match type_default(&item, &schema) {
            Value::Struct(record) => record,
            _ => panic!("trade struct"),
        };
        trade.insert("item_id".to_owned(), Value::Int(10));
        trade.insert("buy_price".to_owned(), Value::Int(50));
        shop.insert("trades".to_owned(), Value::List(vec![Value::Struct(trade)]));
        project.insert_record("shops", key("store"), shop);
        let mut refs = RefIndex::build(&project);
        let before = snapshot(&project);

        let rename =
            SchemaCommand::rename_field(&project, "shops", "trades.item_id", "product_id").unwrap();
        rename.apply(&mut project, &mut refs).unwrap();
        assert_eq!(
            project.tables["shops"][&key("store")]["trades"],
            Value::List(vec![Value::Struct(Record::from_iter([
                ("product_id".to_owned(), Value::Int(10)),
                ("buy_price".to_owned(), Value::Int(50)),
                ("sell_price".to_owned(), Value::Int(0)),
                ("max_amount".to_owned(), Value::Int(0)),
            ]))])
        );
        let source = String::from_utf8(project.schema_files["shops"].clone()).unwrap();
        assert!(source.contains("product_id"), "{source}");
        assert!(
            project
                .schema("shops")
                .unwrap()
                .layout("vanilla")
                .unwrap()
                .items
                .iter()
                .any(|item| matches!(&item.encoding, Encoding::Array { items, .. } if items.iter().any(|item| item.field.as_deref() == Some("product_id"))))
        );
        rename.revert(&mut project, &mut refs).unwrap();
        assert_eq!(before, snapshot(&project));

        let remove = SchemaCommand::remove_field(&project, "shops", "trades.max_amount").unwrap();
        let result = remove.apply(&mut project, &mut refs).unwrap();
        assert_eq!(result.removed_values.len(), 1);
        assert_eq!(result.removed_values[0].value, Value::Int(0));
        assert_eq!(result.removed_values[0].location, "trades[0]");
        remove.revert(&mut project, &mut refs).unwrap();
        assert_eq!(before, snapshot(&project));
    }

    #[test]
    fn schema_validation_errors_carry_file_line_and_leave_project_unchanged() {
        let mut project = item_project();
        let before = snapshot(&project);
        let command = SchemaCommand::set_ref(
            &project,
            "items",
            "special",
            Some(FieldRef::Table("missing_table".to_owned())),
        )
        .unwrap();
        let mut refs = RefIndex::build(&project);
        let error = command.apply(&mut project, &mut refs).unwrap_err();
        let text = error.to_string();
        assert!(text.contains("schema/items.toml:"), "{text}");
        assert!(
            text.contains("unknown table `missing_table`"),
            "error re-parsed written TOML: {text}"
        );
        assert!(text.contains("fields.special.ref"), "{text}");
        let SchemaEditError::Schema { errors, .. } = &error else {
            panic!("expected schema errors, got {error:?}");
        };
        assert!(
            errors
                .iter()
                .any(|error| error.line.is_some() && error.column.is_some()),
            "{errors:?}"
        );
        assert_eq!(before, snapshot(&project));
    }
    #[test]
    fn layout_binding_reserved_headers_and_list_struct_defaults_round_trip() {
        let mut project = item_project();
        let mut refs = RefIndex::build(&project);
        let schema = project.schema("items").unwrap().clone();
        let special_index = schema
            .layout("vanilla")
            .unwrap()
            .items
            .iter()
            .position(|item| item.field.as_deref() == Some("special"))
            .expect("special layout item");

        // Rebind the encoding item to another compatible field.
        let rebind = SchemaCommand::set_layout_item_field(
            &project,
            "items",
            "vanilla",
            vec![special_index],
            Some("weight".to_owned()),
        )
        .unwrap();
        assert!(rebind.label().contains("Bind layout item"));
        let before = snapshot(&project);
        rebind.apply(&mut project, &mut refs).unwrap();
        assert!(
            project
                .schema("items")
                .unwrap()
                .layout("vanilla")
                .unwrap()
                .items[special_index]
                .field
                .as_deref()
                == Some("weight")
        );
        let record = project.tables["items"][&key("sword")].clone();
        encode_sample(project.schema("items").unwrap(), "vanilla", &record).unwrap();
        rebind.revert(&mut project, &mut refs).unwrap();
        assert_eq!(before, snapshot(&project));

        // Unbind to a reserved/raw item; sample encoding still works (zero bytes).
        let unbind = SchemaCommand::set_layout_item_field(
            &project,
            "items",
            "vanilla",
            vec![special_index],
            None,
        )
        .unwrap();
        unbind.apply(&mut project, &mut refs).unwrap();
        let schema = project.schema("items").unwrap().clone();
        let item = &schema.layout("vanilla").unwrap().items[special_index];
        assert!(item.field.is_none());
        let sample = encode_sample(&schema, "vanilla", &record).unwrap();
        assert!(!sample.bytes.is_empty());
        unbind.revert(&mut project, &mut refs).unwrap();
        assert_eq!(before, snapshot(&project));

        // Toggle the bound field's reserved flag through the layout item helper.
        let reserved = SchemaCommand::set_layout_item_reserved(
            &project,
            "items",
            "vanilla",
            vec![special_index],
            true,
        )
        .unwrap();
        reserved.apply(&mut project, &mut refs).unwrap();
        assert!(
            project
                .schema("items")
                .unwrap()
                .field("special")
                .unwrap()
                .reserved
        );
        reserved.revert(&mut project, &mut refs).unwrap();
        assert!(
            !project
                .schema("items")
                .unwrap()
                .field("special")
                .unwrap()
                .reserved
        );

        // Schema description and layout header magic/items round-trip.
        let description =
            SchemaCommand::set_description(&project, "items", Some("M5 description".to_owned()))
                .unwrap();
        assert_round_trip(&mut project, &description);
        let magic = SchemaCommand::set_layout_header_magic(
            &project,
            "items",
            "vanilla",
            Some("EIX".to_owned()),
        )
        .unwrap();
        assert_round_trip(&mut project, &magic);

        let header = HeaderItem {
            name: Some("rid".to_owned()),
            role: crate::schema::HeaderRole::Checksum,
            encoding: ScalarEncoding::Short,
        };
        let insert = SchemaCommand::insert_layout_header_item(
            &project,
            "items",
            "vanilla",
            0,
            header.clone(),
        )
        .unwrap();
        assert_round_trip(&mut project, &insert);
        let changed = HeaderItem {
            name: Some("version".to_owned()),
            role: crate::schema::HeaderRole::Version,
            encoding: ScalarEncoding::Char,
        };
        let change =
            SchemaCommand::change_layout_header_item(&project, "items", "vanilla", 0, changed)
                .unwrap();
        assert_round_trip(&mut project, &change);
        let remove =
            SchemaCommand::remove_layout_header_item(&project, "items", "vanilla", 0).unwrap();
        assert_round_trip(&mut project, &remove);

        // List default and struct default edits.
        let mut shops = Project::from_preset("0.3.x", "Defaults").unwrap();
        let mut refs = RefIndex::build(&shops);
        let mut row = IndexMap::new();
        row.insert("item_id".to_owned(), DefaultValue::Int(0));
        row.insert("buy_price".to_owned(), DefaultValue::Int(1));
        row.insert("sell_price".to_owned(), DefaultValue::Int(2));
        row.insert("max_amount".to_owned(), DefaultValue::Int(3));
        let list_default = Some(DefaultValue::List(vec![DefaultValue::Struct(row)]));
        let set_list =
            SchemaCommand::set_default(&shops, "shops", "trades", list_default.clone()).unwrap();
        let before = snapshot(&shops);
        set_list.apply(&mut shops, &mut refs).unwrap();
        assert_eq!(
            shops
                .schema("shops")
                .unwrap()
                .field("trades")
                .unwrap()
                .default,
            list_default
        );
        set_list.revert(&mut shops, &mut refs).unwrap();
        assert_eq!(before, snapshot(&shops));

        let struct_field = Field {
            name: "m5_struct".to_owned(),
            ty: FieldType::Struct(vec![Field {
                name: "x".to_owned(),
                ty: FieldType::Int { min: 0, max: 252 },
                reserved: false,
                roles: Vec::new(),
                reference: None,
                element_reference: None,
                hints: crate::schema::EditorHints::default(),
                default: None,
                span: None,
            }]),
            reserved: false,
            roles: Vec::new(),
            reference: None,
            element_reference: None,
            hints: crate::schema::EditorHints::default(),
            default: None,
            span: None,
        };
        let mut struct_value = IndexMap::new();
        struct_value.insert("x".to_owned(), DefaultValue::Int(1));
        let add_struct = SchemaCommand::add_field(
            &shops,
            "shops",
            "",
            0,
            struct_field,
            Some(DefaultValue::Struct(struct_value)),
        )
        .unwrap();
        add_struct.apply(&mut shops, &mut refs).unwrap();
        let mut later = IndexMap::new();
        later.insert("x".to_owned(), DefaultValue::Int(7));
        let set_struct = SchemaCommand::set_default(
            &shops,
            "shops",
            "m5_struct",
            Some(DefaultValue::Struct(later)),
        )
        .unwrap();
        let before_struct = snapshot(&shops);
        set_struct.apply(&mut shops, &mut refs).unwrap();
        assert_eq!(
            shops
                .schema("shops")
                .unwrap()
                .field("m5_struct")
                .unwrap()
                .default,
            Some(DefaultValue::Struct({
                let mut value = IndexMap::new();
                value.insert("x".to_owned(), DefaultValue::Int(7));
                value
            }))
        );
        set_struct.revert(&mut shops, &mut refs).unwrap();
        assert_eq!(before_struct, snapshot(&shops));
    }
}
