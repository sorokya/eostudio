//! Undoable map layer, tile type and entity layer field commands for the map
//! schema editor (r12).
//!
//! These operations live beside the record-schema commands in
//! [`super::SchemaCommand`]. They edit `[[map.graphic_layers]]`,
//! `[[map.grid_layers]]` enum values and `[[map.entity_layers]]`, keep the
//! single-document EMF layout in step, and update every project map document
//! (without marking maps dirty when their saved bytes do not change).

use crate::keys::Key;
use crate::map_model::{GraphicLayer as MapGraphicLayer, MapDocument};
use crate::project::Project;
use crate::record::{Record, Value};
use crate::schema::{
    Anchor, AnimationRule, ArrayCount, DefaultValue, DrawPass, Encoding, EntityLayerDef, Field,
    FieldRef, FieldType, GraphicLayerDef, LayoutItem, ScalarEncoding, Schema,
};

use super::*;

/// A full snapshot of project maps before a schema command that can touch map
/// documents. Restoring it makes undo exact (removed layer data, renamed
/// header fields and entity fields all come back).
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct MapSnapshot {
    pub maps: IndexMap<Key, MapDocument>,
}

impl MapSnapshot {
    pub(crate) fn capture(project: &Project, table: &str) -> Option<Self> {
        let schema = project.schema(table)?;
        if schema.map.is_none() || schema.table != "maps" {
            return None;
        }
        Some(Self {
            maps: project.map_documents.clone(),
        })
    }
}

/// One undoable map-schema edit.
#[derive(Debug, Clone, PartialEq)]
pub enum MapOperation {
    AddGraphic {
        layer: GraphicLayerDef,
        layout: Option<String>,
    },
    UpdateGraphic {
        old_key: String,
        layer: GraphicLayerDef,
        /// `None` keeps the current storage, `Some(None)` stops exporting it,
        /// `Some(Some(format))` stores it in that layout.
        layout: Option<Option<String>>,
    },
    RemoveGraphic {
        key: String,
    },
    MoveGraphic {
        key: String,
        delta: i32,
    },
    AddEntity {
        layer: EntityLayerDef,
        layout: Option<String>,
    },
    UpdateEntity {
        old_key: String,
        layer: EntityLayerDef,
        layout: Option<Option<String>>,
    },
    RemoveEntity {
        key: String,
    },
    MoveEntity {
        key: String,
        delta: i32,
    },
    AddTileType {
        grid_key: String,
        label: String,
        variant: String,
        value: i64,
        color: String,
        glyph: String,
        icon: Option<String>,
    },
    AddEntityField {
        layer_key: String,
        position: usize,
        field: Box<Field>,
        value: Value,
        layout: Option<String>,
    },
    RemoveEntityField {
        layer_key: String,
        path: SchemaFieldPath,
    },
    RenameEntityField {
        layer_key: String,
        path: SchemaFieldPath,
        new_name: String,
    },
    ChangeEntityFieldType {
        layer_key: String,
        path: SchemaFieldPath,
        new_type: FieldType,
        default: Option<DefaultValue>,
    },
    ChangeEntityFieldBounds {
        layer_key: String,
        path: SchemaFieldPath,
        min: i64,
        max: i64,
    },
    SetEntityFieldDefault {
        layer_key: String,
        path: SchemaFieldPath,
        default: Option<DefaultValue>,
    },
    SetEntityFieldHints {
        layer_key: String,
        path: SchemaFieldPath,
        hints: HintPatch,
    },
    SetEntityFieldRoles {
        layer_key: String,
        path: SchemaFieldPath,
        roles: Vec<Role>,
    },
    SetEntityFieldRef {
        layer_key: String,
        path: SchemaFieldPath,
        reference: Option<FieldRef>,
    },
    SetEntityFieldApplies {
        layer_key: String,
        path: SchemaFieldPath,
        applies: Option<Condition>,
    },
    SetEntityFieldCases {
        layer_key: String,
        path: SchemaFieldPath,
        cases: Vec<FieldCase>,
    },
    SetEntityFieldLayout {
        layer_key: String,
        path: SchemaFieldPath,
        format: Option<String>,
    },
    MoveEntityField {
        layer_key: String,
        from: usize,
        to: usize,
    },
}

/// Human-readable summary of a map operation for Undo/Redo captions.
pub fn operation_label(operation: &MapOperation) -> String {
    match operation {
        MapOperation::AddGraphic { layer, .. } => format!("Add picture layer {}", layer.label),
        MapOperation::UpdateGraphic { layer, .. } => format!("Edit picture layer {}", layer.label),
        MapOperation::RemoveGraphic { key } => format!("Remove picture layer {key}"),
        MapOperation::MoveGraphic { key, .. } => format!("Move picture layer {key}"),
        MapOperation::AddEntity { layer, .. } => format!("Add objects layer {}", layer.label),
        MapOperation::UpdateEntity { layer, .. } => format!("Edit objects layer {}", layer.label),
        MapOperation::RemoveEntity { key } => format!("Remove objects layer {key}"),
        MapOperation::MoveEntity { key, .. } => format!("Move objects layer {key}"),
        MapOperation::AddTileType { label, .. } => format!("Add tile type {label}"),
        MapOperation::AddEntityField {
            layer_key, field, ..
        } => format!("Add field {} to {layer_key}", field.name),
        MapOperation::RemoveEntityField { layer_key, path } => {
            format!("Remove field {path} from {layer_key}")
        }
        MapOperation::RenameEntityField {
            layer_key,
            path,
            new_name,
        } => format!("Rename field {path} to {new_name} in {layer_key}"),
        MapOperation::ChangeEntityFieldType {
            layer_key, path, ..
        } => {
            format!("Change type of {path} in {layer_key}")
        }
        MapOperation::ChangeEntityFieldBounds {
            layer_key, path, ..
        } => {
            format!("Change bounds of {path} in {layer_key}")
        }
        MapOperation::SetEntityFieldDefault {
            layer_key, path, ..
        } => {
            format!("Change default of {path} in {layer_key}")
        }
        MapOperation::SetEntityFieldHints {
            layer_key, path, ..
        } => {
            format!("Edit hints of {path} in {layer_key}")
        }
        MapOperation::SetEntityFieldRoles {
            layer_key, path, ..
        } => {
            format!("Edit roles of {path} in {layer_key}")
        }
        MapOperation::SetEntityFieldRef {
            layer_key, path, ..
        } => {
            format!("Edit reference of {path} in {layer_key}")
        }
        MapOperation::SetEntityFieldApplies {
            layer_key, path, ..
        } => {
            format!("Edit applies of {path} in {layer_key}")
        }
        MapOperation::SetEntityFieldCases {
            layer_key, path, ..
        } => {
            format!("Edit cases of {path} in {layer_key}")
        }
        MapOperation::SetEntityFieldLayout {
            layer_key, path, ..
        } => {
            format!("Edit storage of {path} in {layer_key}")
        }
        MapOperation::MoveEntityField { layer_key, .. } => {
            format!("Reorder fields of {layer_key}")
        }
    }
}

/// The single-document layout used by a map schema (normally `emf`).
pub fn map_layout_format(schema: &Schema) -> Option<String> {
    schema
        .layouts
        .iter()
        .find(|(_, layout)| layout.kind == crate::schema::LayoutKind::Single)
        .map(|(name, _)| name.clone())
        .or_else(|| schema.layouts.keys().next().cloned())
}

/// Whether a picture, grid or entity layer is bound in any layout.
pub fn layer_is_stored(schema: &Schema, key: &str) -> bool {
    schema.layouts.values().any(|layout| {
        layout
            .items
            .iter()
            .any(|item| item.field.as_deref() == Some(key))
    })
}

/// Whether an entity layer field is bound in any layout.
pub fn entity_field_is_stored(schema: &Schema, layer_key: &str, field: &str) -> bool {
    let Some(layer) = schema.entity_layer(layer_key) else {
        return false;
    };
    schema.layouts.values().any(|layout| {
        let Some(top) = layout
            .items
            .iter()
            .find(|item| item.field.as_deref() == Some(layer_key))
        else {
            return false;
        };
        let scope = entity_layout_scope(top, layer.row_grouped);
        scope.is_some_and(|items| layout_item_has_field(items, field))
    })
}

fn entity_layout_scope(top: &LayoutItem, row_grouped: bool) -> Option<&[LayoutItem]> {
    if !row_grouped {
        match &top.encoding {
            Encoding::Array { items, .. } => Some(items),
            _ => None,
        }
    } else {
        let Encoding::Struct { items } = &top.encoding else {
            return None;
        };
        let rows = items
            .iter()
            .find(|item| item.field.as_deref() == Some("rows"))?;
        let Encoding::Array {
            items: rows_items, ..
        } = &rows.encoding
        else {
            return None;
        };
        let row_items = if rows_items.len() == 1
            && rows_items[0].field.is_none()
            && matches!(rows_items[0].encoding, Encoding::Struct { .. })
        {
            match &rows_items[0].encoding {
                Encoding::Struct { items } => items,
                _ => unreachable!(),
            }
        } else {
            rows_items
        };
        let tiles = row_items
            .iter()
            .find(|item| item.field.as_deref() == Some("tiles"))?;
        match &tiles.encoding {
            Encoding::Array { items, .. } => Some(items),
            _ => None,
        }
    }
}

fn layout_item_has_field(items: &[LayoutItem], field: &str) -> bool {
    items.iter().any(|item| {
        if item.field.as_deref() == Some(field) {
            return true;
        }
        match &item.encoding {
            Encoding::Struct { items } | Encoding::Array { items, .. } => {
                layout_item_has_field(items, field)
            }
            _ => false,
        }
    })
}

/// Count maps that have data in a graphic layer.
pub fn maps_using_graphic_layer(project: &Project, key: &str) -> usize {
    project
        .map_documents
        .values()
        .filter(|map| {
            map.graphic_layers
                .get(key)
                .is_some_and(|layer| !layer.rows.is_empty())
        })
        .count()
}

/// Count maps that have data in a grid layer.
pub fn maps_using_grid_layer(project: &Project, key: &str) -> usize {
    project
        .map_documents
        .values()
        .filter(|map| {
            map.grid_layers
                .get(key)
                .is_some_and(|layer| !layer.rows.is_empty())
        })
        .count()
}

/// Count maps that have records in an entity layer.
pub fn maps_using_entity_layer(project: &Project, key: &str) -> usize {
    project
        .map_documents
        .values()
        .filter(|map| {
            map.entity_layers
                .get(key)
                .is_some_and(|records| !records.is_empty())
        })
        .count()
}

/// Next free stored value for a tile-type enum (highest value + 1, or 0).
pub fn next_tile_type_value(schema: &Schema, enum_name: &str) -> i64 {
    schema
        .enum_def(enum_name)
        .map(|def| def.values.values().max().copied().unwrap_or(-1) + 1)
        .unwrap_or(0)
}

/// Default picture layer settings when adding a new one.
pub fn default_graphic_layer(key: String, label: String, gfx: String) -> GraphicLayerDef {
    GraphicLayerDef {
        key,
        label,
        gfx,
        resource_offset: 100,
        pass: DrawPass::Row,
        order: 70,
        anchor: Anchor::TopLeft,
        offset_x: 0,
        offset_y: 0,
        cell_offset_y: 0,
        animation: AnimationRule::None,
        animation_threshold: 0,
        animation_frames: 0,
        blend_alpha: 0,
        fill_field: None,
        icon: None,
        spec_hidden: false,
        span: None,
    }
}

/// Default object layer settings when adding a new one: position fields with
/// coordinate roles so records can be painted and listed immediately.
pub fn default_entity_layer(key: String, label: String) -> EntityLayerDef {
    let coord = |name: &str, label: &str, role: Role| Field {
        name: name.to_owned(),
        ty: FieldType::Int {
            min: 0,
            max: crate::schema::EO_CHAR_MAX,
        },
        reserved: false,
        roles: vec![role],
        reference: None,
        element_reference: None,
        hints: crate::schema::EditorHints {
            label: Some(label.to_owned()),
            group: Some("General".to_owned()),
            ..Default::default()
        },
        default: Some(DefaultValue::Int(0)),
        span: None,
    };
    let glyph = label
        .chars()
        .find(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_uppercase().to_string())
        .unwrap_or_else(|| "?".to_owned());
    EntityLayerDef {
        key,
        label,
        role: None,
        stack: false,
        row_grouped: false,
        requires: None,
        marker_color: Some("#e0a030".to_owned()),
        marker_glyph: Some(glyph),
        fields: vec![
            coord("x", "X", Role::CoordX(None)),
            coord("y", "Y", Role::CoordY(None)),
        ],
        span: None,
    }
}

// ---------------------------------------------------------------------------
// Constructors (SchemaCommand methods)
// ---------------------------------------------------------------------------

impl SchemaCommand {
    fn from_map_operation(
        project: &Project,
        operation: MapOperation,
    ) -> Result<Self, SchemaEditError> {
        let (before_schema, before_source, map_snapshot) =
            Self::capture_map_project(project, "maps")?;
        Ok(Self {
            table: "maps".to_owned(),
            before_schema,
            before_source,
            operation: SchemaOperation::Map(Box::new(operation)),
            before_records: None,
            map_snapshot,
        })
    }

    /// Adds a picture layer at the end of the map schema and optionally a
    /// matching layout entry at the end of the EMF document.
    pub fn add_graphic_layer(
        project: &Project,
        layer: GraphicLayerDef,
        layout: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(project, MapOperation::AddGraphic { layer, layout })
    }

    /// Updates a picture layer's key, label and settings.
    pub fn update_graphic_layer(
        project: &Project,
        old_key: &str,
        layer: GraphicLayerDef,
        layout: Option<Option<String>>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::UpdateGraphic {
                old_key: old_key.to_owned(),
                layer,
                layout,
            },
        )
    }

    /// Removes a picture layer and its layout entry. Map data is snapshotted
    /// so undo restores every tile.
    pub fn remove_graphic_layer(project: &Project, key: &str) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::RemoveGraphic {
                key: key.to_owned(),
            },
        )
    }

    /// Moves a picture layer up (`-1`) or down (`+1`) in draw order.
    pub fn move_graphic_layer(
        project: &Project,
        key: &str,
        delta: i32,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::MoveGraphic {
                key: key.to_owned(),
                delta,
            },
        )
    }

    /// Adds an object (entity) layer with an optional counted-list layout.
    pub fn add_entity_layer(
        project: &Project,
        layer: EntityLayerDef,
        layout: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(project, MapOperation::AddEntity { layer, layout })
    }

    /// Updates an object layer's key, label, settings or fields list.
    pub fn update_entity_layer(
        project: &Project,
        old_key: &str,
        layer: EntityLayerDef,
        layout: Option<Option<String>>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::UpdateEntity {
                old_key: old_key.to_owned(),
                layer,
                layout,
            },
        )
    }

    /// Removes an object layer and its layout entry; undo restores its records.
    pub fn remove_entity_layer(project: &Project, key: &str) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::RemoveEntity {
                key: key.to_owned(),
            },
        )
    }

    /// Moves an object layer up (`-1`) or down (`+1`) in the layer list.
    pub fn move_entity_layer(
        project: &Project,
        key: &str,
        delta: i32,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::MoveEntity {
                key: key.to_owned(),
                delta,
            },
        )
    }

    /// Adds a new value to a grid layer's enum (TileSpec) and gives it the
    /// tile-type attributes (`label`, `color`, `glyph`, `icon`).
    #[allow(clippy::too_many_arguments)]
    pub fn add_tile_type(
        project: &Project,
        grid_key: &str,
        label: &str,
        variant: &str,
        value: i64,
        color: &str,
        glyph: &str,
        icon: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::AddTileType {
                grid_key: grid_key.to_owned(),
                label: label.to_owned(),
                variant: variant.to_owned(),
                value,
                color: color.to_owned(),
                glyph: glyph.to_owned(),
                icon,
            },
        )
    }

    /// Adds a field to an object layer, applying its default to every record
    /// and optionally appending it to the layer's layout.
    #[allow(clippy::too_many_arguments)]
    pub fn add_entity_field(
        project: &Project,
        layer_key: &str,
        position: usize,
        mut field: Field,
        default: Option<DefaultValue>,
        layout: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        if field.name.trim().is_empty() {
            return Err(SchemaEditError::InvalidFieldName(field.name));
        }
        if let Some(default) = default {
            field.default = Some(default);
        }
        let schema = project
            .schema("maps")
            .ok_or_else(|| SchemaEditError::UnknownTable("maps".to_owned()))?;
        let value = match &field.default {
            Some(default) => value_from_default(default),
            None => crate::record::toml::type_default(&field.ty, schema),
        };
        Self::from_map_operation(
            project,
            MapOperation::AddEntityField {
                layer_key: layer_key.to_owned(),
                position,
                field: Box::new(field),
                value,
                layout,
            },
        )
    }

    pub fn remove_entity_field(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::RemoveEntityField {
                layer_key: layer_key.to_owned(),
                path: path.into(),
            },
        )
    }

    pub fn rename_entity_field(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        new_name: &str,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::RenameEntityField {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                new_name: new_name.to_owned(),
            },
        )
    }

    pub fn change_entity_field_type(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        new_type: FieldType,
        default: Option<DefaultValue>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::ChangeEntityFieldType {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                new_type,
                default,
            },
        )
    }

    pub fn change_entity_field_bounds(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        min: i64,
        max: i64,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::ChangeEntityFieldBounds {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                min,
                max,
            },
        )
    }

    pub fn set_entity_field_default(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        default: Option<DefaultValue>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::SetEntityFieldDefault {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                default,
            },
        )
    }

    pub fn set_entity_field_hints(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        hints: HintPatch,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::SetEntityFieldHints {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                hints,
            },
        )
    }

    pub fn set_entity_field_roles(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        roles: Vec<Role>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::SetEntityFieldRoles {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                roles,
            },
        )
    }

    pub fn set_entity_field_ref(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        reference: Option<FieldRef>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::SetEntityFieldRef {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                reference,
            },
        )
    }

    pub fn set_entity_field_applies(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        applies: Option<Condition>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::SetEntityFieldApplies {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                applies,
            },
        )
    }

    pub fn set_entity_field_cases(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        cases: Vec<FieldCase>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::SetEntityFieldCases {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                cases,
            },
        )
    }

    pub fn set_entity_field_layout(
        project: &Project,
        layer_key: &str,
        path: impl Into<SchemaFieldPath>,
        format: Option<String>,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::SetEntityFieldLayout {
                layer_key: layer_key.to_owned(),
                path: path.into(),
                format,
            },
        )
    }

    pub fn move_entity_field(
        project: &Project,
        layer_key: &str,
        from: usize,
        to: usize,
    ) -> Result<Self, SchemaEditError> {
        Self::from_map_operation(
            project,
            MapOperation::MoveEntityField {
                layer_key: layer_key.to_owned(),
                from,
                to,
            },
        )
    }
}

// ---------------------------------------------------------------------------
// Schema mutation (apply on candidate before validation)
// ---------------------------------------------------------------------------

pub(crate) fn apply_to_schema(
    operation: &MapOperation,
    _before: &Schema,
    candidate: &mut Schema,
) -> Result<(), SchemaEditError> {
    if candidate.map.is_none() {
        return Err(SchemaEditError::InvalidMapLayer(
            "the schema has no map section".to_owned(),
        ));
    }
    let header_names: Vec<String> = candidate
        .fields
        .iter()
        .map(|field| field.name.clone())
        .collect();
    let layer_key_exists = |schema: &Schema, key: &str, ignore: Option<&str>| -> bool {
        if schema.fields.iter().any(|field| field.name == key) {
            return true;
        }
        schema.map.as_ref().is_some_and(|map| {
            map.graphic_layers
                .iter()
                .any(|layer| layer.key == key && Some(layer.key.as_str()) != ignore)
                || map.grid_layers.iter().any(|layer| layer.key == key)
                || map
                    .entity_layers
                    .iter()
                    .any(|layer| layer.key == key && Some(layer.key.as_str()) != ignore)
        })
    };
    let _ = header_names;
    let validate_layer_key = |key: &str| -> Result<(), SchemaEditError> {
        Key::new(key).map(|_| ()).map_err(|error| {
            SchemaEditError::InvalidMapLayer(format!("invalid layer key `{key}`: {error}"))
        })
    };
    match operation {
        MapOperation::AddGraphic { layer, layout } => {
            validate_layer_key(&layer.key)?;
            if layer_key_exists(candidate, &layer.key, None) {
                return Err(SchemaEditError::MapLayerExists(layer.key.clone()));
            }
            if layer.label.trim().is_empty() {
                return Err(SchemaEditError::InvalidMapLayer(
                    "a picture layer needs a name".to_owned(),
                ));
            }
            let mut layer = layer.clone();
            layer.span = None;
            candidate
                .map
                .as_mut()
                .expect("map checked")
                .graphic_layers
                .push(layer.clone());
            if let Some(format) = layout {
                let layout_def = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: "maps".to_owned(),
                        format: format.clone(),
                    }
                })?;
                layout_def.items.push(graphic_layer_layout_item(&layer.key));
            }
        }
        MapOperation::UpdateGraphic {
            old_key,
            layer,
            layout,
        } => {
            validate_layer_key(&layer.key)?;
            let Some(index) = candidate.map.as_ref().and_then(|map| {
                map.graphic_layers
                    .iter()
                    .position(|item| item.key == *old_key)
            }) else {
                return Err(SchemaEditError::UnknownMapLayer(old_key.clone()));
            };
            let rename = layer.key != *old_key;
            if rename && layer_key_exists(candidate, &layer.key, Some(old_key)) {
                return Err(SchemaEditError::MapLayerExists(layer.key.clone()));
            }
            if layer.label.trim().is_empty() {
                return Err(SchemaEditError::InvalidMapLayer(
                    "a picture layer needs a name".to_owned(),
                ));
            }
            let mut replacement = layer.clone();
            replacement.span = None;
            candidate.map.as_mut().expect("map checked").graphic_layers[index] = replacement;
            if rename {
                for layout in candidate.layouts.values_mut() {
                    rename_top_level_layer_ref(&mut layout.items, old_key, &layer.key);
                }
            }
            apply_layer_storage(
                candidate,
                old_key,
                &layer.key,
                LayerStorage::Graphic(layer),
                layout.as_ref(),
            )?;
        }
        MapOperation::RemoveGraphic { key } => {
            let map = candidate.map.as_mut().expect("map checked");
            let Some(index) = map.graphic_layers.iter().position(|item| item.key == *key) else {
                return Err(SchemaEditError::UnknownMapLayer(key.clone()));
            };
            map.graphic_layers.remove(index);
            for layout in candidate.layouts.values_mut() {
                remove_layer_layout(&mut layout.items, key);
            }
        }
        MapOperation::MoveGraphic { key, delta } => {
            move_graphic_order(candidate, key, *delta)?;
        }
        MapOperation::AddEntity { layer, layout } => {
            validate_layer_key(&layer.key)?;
            if layer_key_exists(candidate, &layer.key, None) {
                return Err(SchemaEditError::MapLayerExists(layer.key.clone()));
            }
            if layer.label.trim().is_empty() {
                return Err(SchemaEditError::InvalidMapLayer(
                    "an objects layer needs a name".to_owned(),
                ));
            }
            let mut layer = layer.clone();
            layer.span = None;
            candidate
                .map
                .as_mut()
                .expect("map checked")
                .entity_layers
                .push(layer.clone());
            if let Some(format) = layout {
                let layout_def = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: "maps".to_owned(),
                        format: format.clone(),
                    }
                })?;
                layout_def.items.extend(entity_layer_layout_items(&layer));
            }
        }
        MapOperation::UpdateEntity {
            old_key,
            layer,
            layout,
        } => {
            validate_layer_key(&layer.key)?;
            let Some(index) = candidate.map.as_ref().and_then(|map| {
                map.entity_layers
                    .iter()
                    .position(|item| item.key == *old_key)
            }) else {
                return Err(SchemaEditError::UnknownMapLayer(old_key.clone()));
            };
            let old_row_grouped =
                candidate.map.as_ref().expect("map checked").entity_layers[index].row_grouped;
            let rename = layer.key != *old_key;
            if rename && layer_key_exists(candidate, &layer.key, Some(old_key)) {
                return Err(SchemaEditError::MapLayerExists(layer.key.clone()));
            }
            if layer.label.trim().is_empty() {
                return Err(SchemaEditError::InvalidMapLayer(
                    "an objects layer needs a name".to_owned(),
                ));
            }
            let mut replacement = layer.clone();
            replacement.span = None;
            candidate.map.as_mut().expect("map checked").entity_layers[index] = replacement;
            if rename {
                for layout in candidate.layouts.values_mut() {
                    rename_top_level_layer_ref(&mut layout.items, old_key, &layer.key);
                }
            }
            if old_row_grouped != layer.row_grouped {
                for layout in candidate.layouts.values_mut() {
                    if let Some(pos) = layout
                        .items
                        .iter()
                        .position(|item| item.field.as_deref() == Some(layer.key.as_str()))
                    {
                        remove_layer_layout(&mut layout.items, &layer.key);
                        let pos = pos.min(layout.items.len());
                        let rebuilt = entity_layer_layout_items(layer);
                        for (offset, item) in rebuilt.into_iter().enumerate() {
                            layout.items.insert(pos + offset, item);
                        }
                    }
                }
            }
            apply_layer_storage(
                candidate,
                old_key,
                &layer.key,
                LayerStorage::Entity(layer),
                layout.as_ref(),
            )?;
        }
        MapOperation::RemoveEntity { key } => {
            let map = candidate.map.as_mut().expect("map checked");
            let Some(index) = map.entity_layers.iter().position(|item| item.key == *key) else {
                return Err(SchemaEditError::UnknownMapLayer(key.clone()));
            };
            map.entity_layers.remove(index);
            for layout in candidate.layouts.values_mut() {
                remove_layer_layout(&mut layout.items, key);
            }
        }
        MapOperation::MoveEntity { key, delta } => {
            let map = candidate.map.as_mut().expect("map checked");
            let Some(index) = map.entity_layers.iter().position(|item| item.key == *key) else {
                return Err(SchemaEditError::UnknownMapLayer(key.clone()));
            };
            let len = map.entity_layers.len() as i32;
            let target = (index as i32 + delta).clamp(0, (len - 1).max(0)) as usize;
            if target != index {
                map.entity_layers.swap(index, target);
            }
        }
        MapOperation::AddTileType {
            grid_key,
            label,
            variant,
            value,
            color,
            glyph,
            icon,
        } => {
            let Some(grid) = candidate
                .map
                .as_ref()
                .and_then(|map| map.grid_layers.iter().find(|layer| layer.key == *grid_key))
            else {
                return Err(SchemaEditError::UnknownMapLayer(grid_key.clone()));
            };
            let enum_name = grid.enum_name.clone();
            if label.trim().is_empty() {
                return Err(SchemaEditError::InvalidMapLayer(
                    "a tile type needs a name".to_owned(),
                ));
            }
            let variant = variant.trim();
            if variant.is_empty() {
                return Err(SchemaEditError::InvalidMapLayer(
                    "a tile type needs a key".to_owned(),
                ));
            }
            if *value < 0 {
                return Err(SchemaEditError::InvalidMapLayer(
                    "the tile type number cannot be negative".to_owned(),
                ));
            }
            let Some(definition) = candidate.enums.get_mut(&enum_name) else {
                return Err(SchemaEditError::UnknownEnum {
                    table: "maps".to_owned(),
                    enum_name,
                });
            };
            if definition.values.contains_key(variant) {
                return Err(SchemaEditError::EnumValueExists {
                    enum_name: enum_name.clone(),
                    label: variant.to_owned(),
                });
            }
            if definition
                .values
                .values()
                .any(|existing| *existing == *value)
            {
                return Err(SchemaEditError::InvalidMapLayer(format!(
                    "another tile type already uses number {value}"
                )));
            }
            definition.values.insert(variant.to_owned(), *value);
            let attrs = definition.attrs.entry(variant.to_owned()).or_default();
            if !label.trim().is_empty() {
                attrs.insert(
                    "label".to_owned(),
                    EnumAttrValue::String(label.trim().to_owned()),
                );
            }
            if !color.trim().is_empty() {
                attrs.insert(
                    "color".to_owned(),
                    EnumAttrValue::String(color.trim().to_owned()),
                );
            }
            if !glyph.trim().is_empty() {
                attrs.insert(
                    "glyph".to_owned(),
                    EnumAttrValue::String(glyph.trim().to_owned()),
                );
            }
            if let Some(icon) = icon {
                attrs.insert("icon".to_owned(), EnumAttrValue::String(icon.clone()));
            }
        }
        MapOperation::AddEntityField {
            layer_key,
            position,
            field,
            layout,
            ..
        } => {
            let row_grouped = {
                let layer = entity_layer_mut(candidate, layer_key)?;
                if layer.fields.iter().any(|item| item.name == field.name) {
                    return Err(SchemaEditError::FieldExists {
                        table: "maps".to_owned(),
                        path: field.name.clone(),
                    });
                }
                if *position > layer.fields.len() {
                    return Err(SchemaEditError::InvalidPosition {
                        table: "maps".to_owned(),
                        position: *position,
                        len: layer.fields.len(),
                    });
                }
                layer.fields.insert(*position, (**field).clone());
                layer.row_grouped
            };
            if let Some(format) = layout {
                let layout_def = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: "maps".to_owned(),
                        format: format.clone(),
                    }
                })?;
                let scope =
                    entity_layer_layout_scope_mut(&mut layout_def.items, layer_key, row_grouped)
                        .ok_or_else(|| SchemaEditError::UnknownMapLayer(layer_key.clone()))?;
                append_field_layout(scope, field)?;
            }
        }
        MapOperation::RemoveEntityField { layer_key, path } => {
            let row_grouped = {
                let layer = entity_layer_mut(candidate, layer_key)?;
                if path.is_empty() {
                    return Err(SchemaEditError::UnknownField {
                        table: "maps".to_owned(),
                        path: path.to_string(),
                    });
                }
                if remove_field_recursive(&mut layer.fields, path.segments()).is_none() {
                    return Err(SchemaEditError::UnknownField {
                        table: "maps".to_owned(),
                        path: path.to_string(),
                    });
                }
                layer.row_grouped
            };
            for layout in candidate.layouts.values_mut() {
                if let Some(scope) =
                    entity_layer_layout_scope_mut(&mut layout.items, layer_key, row_grouped)
                {
                    remove_field_layout(scope, path.segments());
                }
            }
        }
        MapOperation::RenameEntityField {
            layer_key,
            path,
            new_name,
        } => {
            if new_name.trim().is_empty() {
                return Err(SchemaEditError::InvalidFieldName(new_name.clone()));
            }
            let layer = entity_layer_mut(candidate, layer_key)?;
            if path.is_empty() {
                return Err(SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                });
            }
            if path.segments().last().map(String::as_str) == Some(new_name.as_str()) {
                return Ok(());
            }
            let changed =
                rename_field_recursive(&mut layer.fields, path.segments(), new_name, "maps")?;
            if !changed {
                return Err(SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                });
            }
            let row_grouped = layer.row_grouped;
            for layout in candidate.layouts.values_mut() {
                if let Some(scope) =
                    entity_layer_layout_scope_mut(&mut layout.items, layer_key, row_grouped)
                {
                    rename_field_layout(scope, path.segments(), new_name);
                }
            }
        }
        MapOperation::ChangeEntityFieldType {
            layer_key,
            path,
            new_type,
            default,
        } => {
            let layer = entity_layer_mut(candidate, layer_key)?;
            let field = locate_field_mut(&mut layer.fields, path.segments()).ok_or_else(|| {
                SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                }
            })?;
            field.ty = new_type.clone();
            field.default = default.clone();
            if !matches!(new_type, FieldType::List { .. }) {
                field.element_reference = None;
            }
            let row_grouped = layer.row_grouped;
            let default_encoding = default_field_encoding(field);
            for layout in candidate.layouts.values_mut() {
                if let Some(scope) =
                    entity_layer_layout_scope_mut(&mut layout.items, layer_key, row_grouped)
                    && let Some(item) = find_field_layout_item_mut(scope, path.segments())
                    && !matches!(
                        item.encoding,
                        Encoding::Struct { .. } | Encoding::Array { .. }
                    )
                    && let Some(encoding) = &default_encoding
                {
                    item.encoding = encoding.clone();
                }
            }
        }
        MapOperation::ChangeEntityFieldBounds {
            layer_key,
            path,
            min,
            max,
        } => {
            let layer = entity_layer_mut(candidate, layer_key)?;
            let field = locate_field_mut(&mut layer.fields, path.segments()).ok_or_else(|| {
                SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                }
            })?;
            match &mut field.ty {
                FieldType::Int {
                    min: field_min,
                    max: field_max,
                } => {
                    *field_min = *min;
                    *field_max = *max;
                }
                FieldType::String { max_length } => {
                    *max_length = u32::try_from(*max).unwrap_or(0);
                }
                _ => {
                    return Err(SchemaEditError::InvalidMapLayer(
                        "only number and text fields have limits".to_owned(),
                    ));
                }
            }
        }
        MapOperation::SetEntityFieldDefault {
            layer_key,
            path,
            default,
        } => {
            let layer = entity_layer_mut(candidate, layer_key)?;
            let field = locate_field_mut(&mut layer.fields, path.segments()).ok_or_else(|| {
                SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                }
            })?;
            field.default = default.clone();
        }
        MapOperation::SetEntityFieldHints {
            layer_key,
            path,
            hints,
        } => {
            let layer = entity_layer_mut(candidate, layer_key)?;
            let field = locate_field_mut(&mut layer.fields, path.segments()).ok_or_else(|| {
                SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                }
            })?;
            apply_hint_patch(&mut field.hints, hints);
        }
        MapOperation::SetEntityFieldRoles {
            layer_key,
            path,
            roles,
        } => {
            let layer = entity_layer_mut(candidate, layer_key)?;
            let field = locate_field_mut(&mut layer.fields, path.segments()).ok_or_else(|| {
                SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                }
            })?;
            field.roles = roles.clone();
        }
        MapOperation::SetEntityFieldRef {
            layer_key,
            path,
            reference,
        } => {
            let layer = entity_layer_mut(candidate, layer_key)?;
            let field = locate_field_mut(&mut layer.fields, path.segments()).ok_or_else(|| {
                SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                }
            })?;
            field.reference = reference.clone();
        }
        MapOperation::SetEntityFieldApplies {
            layer_key,
            path,
            applies,
        } => {
            let layer = entity_layer_mut(candidate, layer_key)?;
            let field = locate_field_mut(&mut layer.fields, path.segments()).ok_or_else(|| {
                SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                }
            })?;
            field.hints.applies = applies.clone();
        }
        MapOperation::SetEntityFieldCases {
            layer_key,
            path,
            cases,
        } => {
            let layer = entity_layer_mut(candidate, layer_key)?;
            let field = locate_field_mut(&mut layer.fields, path.segments()).ok_or_else(|| {
                SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                }
            })?;
            field.hints.cases = cases.clone();
        }
        MapOperation::SetEntityFieldLayout {
            layer_key,
            path,
            format,
        } => {
            if path.segments().len() != 1 {
                return Err(SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                });
            }
            let layer = candidate
                .map
                .as_ref()
                .and_then(|map| {
                    map.entity_layers
                        .iter()
                        .find(|layer| layer.key == *layer_key)
                })
                .cloned()
                .ok_or_else(|| SchemaEditError::UnknownMapLayer(layer_key.clone()))?;
            let field = layer
                .fields
                .iter()
                .find(|field| field.name == path.segments()[0])
                .cloned()
                .ok_or_else(|| SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                })?;
            for layout in candidate.layouts.values_mut() {
                if let Some(scope) =
                    entity_layer_layout_scope_mut(&mut layout.items, layer_key, layer.row_grouped)
                {
                    remove_field_layout(scope, path.segments());
                }
            }
            if let Some(format) = format {
                let layout_def = candidate.layouts.get_mut(format).ok_or_else(|| {
                    SchemaEditError::UnknownLayout {
                        table: "maps".to_owned(),
                        format: format.clone(),
                    }
                })?;
                let scope = entity_layer_layout_scope_mut(
                    &mut layout_def.items,
                    layer_key,
                    layer.row_grouped,
                )
                .ok_or_else(|| SchemaEditError::UnknownMapLayer(layer_key.clone()))?;
                append_field_layout(scope, &field)?;
            }
        }
        MapOperation::MoveEntityField {
            layer_key,
            from,
            to,
        } => {
            let layer = entity_layer_mut(candidate, layer_key)?;
            if *from >= layer.fields.len() || *to >= layer.fields.len() {
                return Err(SchemaEditError::InvalidPosition {
                    table: "maps".to_owned(),
                    position: *to,
                    len: layer.fields.len(),
                });
            }
            let field = layer.fields.remove(*from);
            layer.fields.insert(*to, field);
        }
    }
    Ok(())
}

fn entity_layer_mut<'a>(
    schema: &'a mut Schema,
    key: &str,
) -> Result<&'a mut EntityLayerDef, SchemaEditError> {
    schema
        .map
        .as_mut()
        .and_then(|map| map.entity_layers.iter_mut().find(|layer| layer.key == key))
        .ok_or_else(|| SchemaEditError::UnknownMapLayer(key.to_owned()))
}

enum LayerStorage<'a> {
    Graphic(&'a GraphicLayerDef),
    Entity(&'a EntityLayerDef),
}

fn apply_layer_storage(
    candidate: &mut Schema,
    old_key: &str,
    new_key: &str,
    storage: LayerStorage<'_>,
    layout: Option<&Option<String>>,
) -> Result<(), SchemaEditError> {
    let Some(choice) = layout else {
        return Ok(());
    };
    match choice {
        None => {
            for layout in candidate.layouts.values_mut() {
                remove_layer_layout(&mut layout.items, old_key);
                if new_key != old_key {
                    remove_layer_layout(&mut layout.items, new_key);
                }
            }
        }
        Some(format) => {
            let already = candidate.layouts.get(format).is_some_and(|layout| {
                layout
                    .items
                    .iter()
                    .any(|item| item.field.as_deref() == Some(new_key))
            });
            if already {
                return Ok(());
            }
            for (name, other) in candidate.layouts.iter_mut() {
                if name != format {
                    remove_layer_layout(&mut other.items, old_key);
                    remove_layer_layout(&mut other.items, new_key);
                }
            }
            let layout_def = candidate.layouts.get_mut(format).ok_or_else(|| {
                SchemaEditError::UnknownLayout {
                    table: "maps".to_owned(),
                    format: format.clone(),
                }
            })?;
            match storage {
                LayerStorage::Graphic(layer) => {
                    layout_def.items.push(graphic_layer_layout_item(&layer.key));
                }
                LayerStorage::Entity(layer) => {
                    layout_def.items.extend(entity_layer_layout_items(layer));
                }
            }
        }
    }
    Ok(())
}

fn move_graphic_order(schema: &mut Schema, key: &str, delta: i32) -> Result<(), SchemaEditError> {
    let map = schema
        .map
        .as_mut()
        .ok_or_else(|| SchemaEditError::InvalidMapLayer("schema has no map section".to_owned()))?;
    let pass_rank = |pass: DrawPass| match pass {
        DrawPass::Ground => 0,
        DrawPass::Shadow => 1,
        DrawPass::Row => 2,
        DrawPass::Overlay2 => 3,
    };
    let mut ordered: Vec<usize> = (0..map.graphic_layers.len()).collect();
    ordered.sort_by_key(|index| {
        let layer = &map.graphic_layers[*index];
        (pass_rank(layer.pass), layer.order, *index)
    });
    let Some(position) = ordered
        .iter()
        .position(|index| map.graphic_layers[*index].key == key)
    else {
        return Err(SchemaEditError::UnknownMapLayer(key.to_owned()));
    };
    let target = position as i32 + delta;
    if target < 0 || target >= ordered.len() as i32 {
        return Ok(());
    }
    let target = target as usize;
    let other_index = ordered[target];
    let current_index = ordered[position];
    let current_pass = map.graphic_layers[current_index].pass;
    let other_pass = map.graphic_layers[other_index].pass;
    if current_pass != other_pass {
        return Ok(());
    }
    let current_order = map.graphic_layers[current_index].order;
    let other_order = map.graphic_layers[other_index].order;
    if current_order == other_order {
        map.graphic_layers[current_index].order = other_order + if delta > 0 { 1 } else { -1 };
    } else {
        map.graphic_layers[current_index].order = other_order;
        map.graphic_layers[other_index].order = current_order;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Layout helpers
// ---------------------------------------------------------------------------

fn length_item(name: &str, encoding: ScalarEncoding) -> LayoutItem {
    LayoutItem {
        field: None,
        encoding: Encoding::Length {
            name: name.to_owned(),
            encoding,
        },
        span: None,
    }
}

fn field_item(field: &str, encoding: Encoding) -> LayoutItem {
    LayoutItem {
        field: Some(field.to_owned()),
        encoding,
        span: None,
    }
}

fn graphic_layer_layout_item(key: &str) -> LayoutItem {
    LayoutItem {
        field: Some(key.to_owned()),
        encoding: Encoding::Struct {
            items: vec![
                length_item("rows_count", ScalarEncoding::Char),
                LayoutItem {
                    field: Some("rows".to_owned()),
                    encoding: Encoding::Array {
                        count: ArrayCount::Length("rows_count".to_owned()),
                        items: vec![
                            field_item("y", Encoding::Char),
                            length_item("tiles_count", ScalarEncoding::Char),
                            LayoutItem {
                                field: Some("tiles".to_owned()),
                                encoding: Encoding::Array {
                                    count: ArrayCount::Length("tiles_count".to_owned()),
                                    items: vec![
                                        field_item("x", Encoding::Char),
                                        field_item("graphic", Encoding::Short),
                                    ],
                                },
                                span: None,
                            },
                        ],
                    },
                    span: None,
                },
            ],
        },
        span: None,
    }
}

fn entity_layer_layout_items(layer: &EntityLayerDef) -> Vec<LayoutItem> {
    if layer.row_grouped {
        let y_name = layer
            .fields
            .iter()
            .find(|field| {
                field
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::CoordY(_)))
            })
            .map(|field| field.name.clone())
            .unwrap_or_else(|| "y".to_owned());
        let y_field = layer
            .fields
            .iter()
            .find(|field| field.name == y_name)
            .cloned()
            .unwrap_or_else(|| Field {
                name: y_name.clone(),
                ty: FieldType::Int {
                    min: 0,
                    max: crate::schema::EO_CHAR_MAX,
                },
                reserved: false,
                roles: vec![Role::CoordY(None)],
                reference: None,
                element_reference: None,
                hints: Default::default(),
                default: None,
                span: None,
            });
        let mut tile_items = Vec::new();
        for field in layer.fields.iter().filter(|field| field.name != y_name) {
            let _ = append_field_layout(&mut tile_items, field);
        }
        let y_encoding = default_field_encoding(&y_field).unwrap_or(Encoding::Char);
        vec![LayoutItem {
            field: Some(layer.key.clone()),
            encoding: Encoding::Struct {
                items: vec![
                    length_item("rows_count", ScalarEncoding::Char),
                    LayoutItem {
                        field: Some("rows".to_owned()),
                        encoding: Encoding::Array {
                            count: ArrayCount::Length("rows_count".to_owned()),
                            items: vec![
                                field_item(&y_name, y_encoding),
                                length_item("tiles_count", ScalarEncoding::Char),
                                LayoutItem {
                                    field: Some("tiles".to_owned()),
                                    encoding: Encoding::Array {
                                        count: ArrayCount::Length("tiles_count".to_owned()),
                                        items: tile_items,
                                    },
                                    span: None,
                                },
                            ],
                        },
                        span: None,
                    },
                ],
            },
            span: None,
        }]
    } else {
        let count_name = format!("{}_count", layer.key);
        let mut items = Vec::new();
        for field in &layer.fields {
            let _ = append_field_layout(&mut items, field);
        }
        vec![
            length_item(&count_name, ScalarEncoding::Char),
            LayoutItem {
                field: Some(layer.key.clone()),
                encoding: Encoding::Array {
                    count: ArrayCount::Length(count_name),
                    items,
                },
                span: None,
            },
        ]
    }
}

fn append_field_layout(scope: &mut Vec<LayoutItem>, field: &Field) -> Result<(), SchemaEditError> {
    let item = default_field_layout(field)?;
    if let Encoding::Array {
        count: ArrayCount::Length(name),
        ..
    } = &item.encoding
    {
        scope.push(length_item(name, ScalarEncoding::Char));
    }
    scope.push(item);
    Ok(())
}

fn default_field_layout(field: &Field) -> Result<LayoutItem, SchemaEditError> {
    let encoding = match &field.ty {
        FieldType::Struct(subfields) => {
            let mut items = Vec::new();
            for child in subfields {
                append_field_layout(&mut items, child)?;
            }
            Encoding::Struct { items }
        }
        FieldType::List { item, .. } => {
            let child = match item.as_ref() {
                FieldType::Struct(subfields) => {
                    let mut items = Vec::new();
                    for child in subfields {
                        append_field_layout(&mut items, child)?;
                    }
                    LayoutItem {
                        field: None,
                        encoding: Encoding::Struct { items },
                        span: None,
                    }
                }
                other => {
                    let placeholder = Field {
                        name: field.name.clone(),
                        ty: other.clone(),
                        reserved: false,
                        roles: Vec::new(),
                        reference: None,
                        element_reference: None,
                        hints: Default::default(),
                        default: None,
                        span: None,
                    };
                    let mut inner = default_field_layout(&placeholder)?;
                    inner.field = None;
                    inner
                }
            };
            Encoding::Array {
                count: ArrayCount::Length(format!("{}_count", field.name)),
                items: vec![child],
            }
        }
        _ => default_field_encoding(field).ok_or_else(|| {
            SchemaEditError::InvalidMapLayer(format!(
                "field `{}` has no automatic binary encoding",
                field.name
            ))
        })?,
    };
    Ok(LayoutItem {
        field: Some(field.name.clone()),
        encoding,
        span: None,
    })
}

fn remove_layer_layout(items: &mut Vec<LayoutItem>, key: &str) {
    let mut count_names = Vec::new();
    for item in items.iter() {
        if item.field.as_deref() == Some(key)
            && let Encoding::Array {
                count: ArrayCount::Length(name),
                ..
            } = &item.encoding
        {
            count_names.push(name.clone());
        }
    }
    items.retain(|item| {
        if item.field.as_deref() == Some(key) {
            return false;
        }
        if let Encoding::Length { name, .. } = &item.encoding
            && count_names.iter().any(|count| count == name)
        {
            return false;
        }
        true
    });
}

fn rename_top_level_layer_ref(items: &mut [LayoutItem], old: &str, new: &str) {
    for item in items {
        if item.field.as_deref() == Some(old) {
            item.field = Some(new.to_owned());
        }
    }
}

#[allow(clippy::ptr_arg)]
fn entity_layer_layout_scope_mut<'a>(
    items: &'a mut Vec<LayoutItem>,
    layer_key: &str,
    row_grouped: bool,
) -> Option<&'a mut Vec<LayoutItem>> {
    let top = items
        .iter_mut()
        .find(|item| item.field.as_deref() == Some(layer_key))?;
    if !row_grouped {
        match &mut top.encoding {
            Encoding::Array { items, .. } => Some(items),
            _ => None,
        }
    } else {
        let Encoding::Struct { items: top_items } = &mut top.encoding else {
            return None;
        };
        let rows = top_items
            .iter_mut()
            .find(|item| item.field.as_deref() == Some("rows"))?;
        let Encoding::Array {
            items: rows_items, ..
        } = &mut rows.encoding
        else {
            return None;
        };
        let row_items = if rows_items.len() == 1
            && rows_items[0].field.is_none()
            && matches!(rows_items[0].encoding, Encoding::Struct { .. })
        {
            match &mut rows_items[0].encoding {
                Encoding::Struct { items } => items,
                _ => unreachable!(),
            }
        } else {
            rows_items
        };
        let tiles = row_items
            .iter_mut()
            .find(|item| item.field.as_deref() == Some("tiles"))?;
        match &mut tiles.encoding {
            Encoding::Array { items, .. } => Some(items),
            _ => None,
        }
    }
}

#[allow(clippy::ptr_arg)]
fn find_field_layout_item_mut<'a>(
    items: &'a mut Vec<LayoutItem>,
    path: &[String],
) -> Option<&'a mut LayoutItem> {
    let (first, rest) = path.split_first()?;
    let index = items
        .iter()
        .position(|item| item.field.as_deref() == Some(first.as_str()))?;
    if rest.is_empty() {
        return items.get_mut(index);
    }
    let item = items.get_mut(index)?;
    match &mut item.encoding {
        Encoding::Struct { items } => find_field_layout_item_mut(items, rest),
        Encoding::Array { items: array, .. } => {
            if array.len() == 1
                && array[0].field.is_none()
                && matches!(array[0].encoding, Encoding::Struct { .. })
            {
                match &mut array[0].encoding {
                    Encoding::Struct { items } => return find_field_layout_item_mut(items, rest),
                    _ => unreachable!(),
                }
            }
            find_field_layout_item_mut(array, rest)
        }
        _ => None,
    }
}

#[allow(clippy::ptr_arg)]
fn remove_field_layout(scope: &mut Vec<LayoutItem>, path: &[String]) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    if rest.is_empty() {
        let mut removed_name = None;
        for item in scope.iter() {
            if item.field.as_deref() == Some(first.as_str())
                && let Encoding::Array {
                    count: ArrayCount::Length(name),
                    ..
                } = &item.encoding
            {
                removed_name = Some(name.clone());
            }
        }
        scope.retain(|item| item.field.as_deref() != Some(first.as_str()));
        if let Some(name) = removed_name {
            scope.retain(
                |item| !matches!(&item.encoding, Encoding::Length { name: n, .. } if *n == name),
            );
        }
        return;
    }
    if let Some(item) = scope
        .iter_mut()
        .find(|item| item.field.as_deref() == Some(first.as_str()))
    {
        if let Encoding::Struct { items } = &mut item.encoding {
            remove_field_layout(items, rest);
        } else if let Encoding::Array { items, .. } = &mut item.encoding {
            if let [only] = items.as_mut_slice()
                && only.field.is_none()
                && let Encoding::Struct { items: nested } = &mut only.encoding
            {
                remove_field_layout(nested, rest);
            } else {
                remove_field_layout(items, rest);
            }
        }
    }
}

#[allow(clippy::ptr_arg)]
fn rename_field_layout(scope: &mut Vec<LayoutItem>, path: &[String], new_name: &str) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    if rest.is_empty() {
        let mut renamed_length = None;
        for item in scope.iter_mut() {
            if item.field.as_deref() == Some(first.as_str()) {
                item.field = Some(new_name.to_owned());
                if let Encoding::Array {
                    count: ArrayCount::Length(name),
                    ..
                } = &mut item.encoding
                {
                    let old = name.clone();
                    let new_count = format!("{new_name}_count");
                    *name = new_count.clone();
                    renamed_length = Some((old, new_count));
                }
            }
        }
        if let Some((old, new)) = renamed_length {
            for item in scope.iter_mut() {
                if let Encoding::Length { name, .. } = &mut item.encoding
                    && *name == old
                {
                    *name = new.clone();
                }
            }
        }
        return;
    }
    if let Some(item) = scope
        .iter_mut()
        .find(|item| item.field.as_deref() == Some(first.as_str()))
    {
        if let Encoding::Struct { items } = &mut item.encoding {
            rename_field_layout(items, rest, new_name);
        } else if let Encoding::Array { items, .. } = &mut item.encoding {
            if let [only] = items.as_mut_slice()
                && only.field.is_none()
                && let Encoding::Struct { items: nested } = &mut only.encoding
            {
                rename_field_layout(nested, rest, new_name);
            } else {
                rename_field_layout(items, rest, new_name);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Project map document updates (apply) and snapshot restore (revert)
// ---------------------------------------------------------------------------

pub(super) fn apply_to_project(
    operation: &SchemaOperation,
    before: &Schema,
    after: &Schema,
    project: &mut Project,
) -> Result<(), SchemaEditError> {
    if after.table != "maps" || after.map.is_none() {
        return Ok(());
    }
    match operation {
        SchemaOperation::Map(map_operation) => {
            apply_map_operation_to_project(map_operation, before, after, project)
        }
        SchemaOperation::RenameField { path, new_name } => {
            if path.segments().len() == 1 {
                let old = &path.segments()[0];
                let mut changed = Vec::new();
                for (key, map) in project.map_documents.iter_mut() {
                    if map.header.contains_key(old) {
                        rename_record_key(&mut map.header, old, new_name);
                        changed.push(key.clone());
                    }
                }
                for key in changed {
                    project.mark_map_dirty(&key);
                }
            }
            Ok(())
        }
        SchemaOperation::RemoveField { path } => {
            if path.segments().len() == 1 {
                let old = &path.segments()[0];
                let mut changed = Vec::new();
                for (key, map) in project.map_documents.iter_mut() {
                    if map.header.shift_remove(old).is_some() {
                        changed.push(key.clone());
                    }
                }
                for key in changed {
                    project.mark_map_dirty(&key);
                }
            }
            Ok(())
        }
        SchemaOperation::ChangeType { path, .. } | SchemaOperation::ChangeBounds { path, .. } => {
            if path.segments().len() == 1
                && let Some(field) = locate_field(&after.fields, path.segments())
            {
                let ty = match operation {
                    SchemaOperation::ChangeType { new_type, .. } => new_type.clone(),
                    _ => field.ty.clone(),
                };
                let mut failures = Vec::new();
                let old_field = locate_field(&before.fields, path.segments());
                let allow_ref = old_field.is_some_and(|field| field.reference.is_some())
                    || field.reference.is_some();
                for (key, map) in &project.map_documents {
                    if let Some(value) = map.header.get(&field.name) {
                        check_value_fit(
                            value,
                            &ty,
                            after,
                            allow_ref,
                            &field.name,
                            &mut failures,
                            key,
                            "maps",
                        );
                    }
                }
                if !failures.is_empty() {
                    return Err(failure_error("maps", failures));
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn apply_map_operation_to_project(
    operation: &MapOperation,
    _before: &Schema,
    after: &Schema,
    project: &mut Project,
) -> Result<(), SchemaEditError> {
    match operation {
        MapOperation::AddGraphic { layer, .. } => {
            for map in project.map_documents.values_mut() {
                map.graphic_layers
                    .entry(layer.key.clone())
                    .or_insert_with(MapGraphicLayer::default);
            }
        }
        MapOperation::AddEntity { layer, .. } => {
            for map in project.map_documents.values_mut() {
                map.entity_layers.entry(layer.key.clone()).or_default();
            }
        }
        MapOperation::AddTileType { .. } => {}
        MapOperation::UpdateGraphic { old_key, layer, .. } => {
            if old_key != &layer.key {
                let mut dirty = Vec::new();
                for (map_key, map) in project.map_documents.iter_mut() {
                    if let Some(value) = map.graphic_layers.shift_remove(old_key) {
                        map.graphic_layers.insert(layer.key.clone(), value);
                    } else {
                        map.graphic_layers
                            .entry(layer.key.clone())
                            .or_insert_with(MapGraphicLayer::default);
                    }
                    dirty.push(map_key.clone());
                }
                for key in dirty {
                    project.mark_map_dirty(&key);
                }
            }
        }
        MapOperation::UpdateEntity { old_key, layer, .. } => {
            if old_key != &layer.key {
                let mut dirty = Vec::new();
                for (map_key, map) in project.map_documents.iter_mut() {
                    if let Some(records) = map.entity_layers.shift_remove(old_key) {
                        if !records.is_empty() {
                            dirty.push(map_key.clone());
                        }
                        map.entity_layers.insert(layer.key.clone(), records);
                    } else {
                        map.entity_layers.entry(layer.key.clone()).or_default();
                    }
                }
                for key in dirty {
                    project.mark_map_dirty(&key);
                }
            }
        }
        MapOperation::RemoveGraphic { key } => {
            let mut dirty = Vec::new();
            for (map_key, map) in project.map_documents.iter_mut() {
                map.graphic_layers.shift_remove(key);
                dirty.push(map_key.clone());
            }
            for key in dirty {
                project.mark_map_dirty(&key);
            }
        }
        MapOperation::RemoveEntity { key } => {
            let mut dirty = Vec::new();
            for (map_key, map) in project.map_documents.iter_mut() {
                if let Some(records) = map.entity_layers.shift_remove(key)
                    && !records.is_empty()
                {
                    dirty.push(map_key.clone());
                }
            }
            for key in dirty {
                project.mark_map_dirty(&key);
            }
        }
        MapOperation::MoveGraphic { .. } | MapOperation::MoveEntity { .. } => {}
        MapOperation::AddEntityField {
            layer_key,
            field,
            value,
            ..
        } => {
            let mut dirty = Vec::new();
            for (map_key, map) in project.map_documents.iter_mut() {
                let Some(records) = map.entity_layers.get_mut(layer_key) else {
                    continue;
                };
                if records.is_empty() {
                    continue;
                }
                for record in records.iter_mut() {
                    insert_field_value(record, std::slice::from_ref(&field.name), value.clone());
                }
                dirty.push(map_key.clone());
            }
            for key in dirty {
                project.mark_map_dirty(&key);
            }
        }
        MapOperation::RemoveEntityField { layer_key, path } => {
            let mut dirty = Vec::new();
            for (map_key, map) in project.map_documents.iter_mut() {
                let Some(records) = map.entity_layers.get_mut(layer_key) else {
                    continue;
                };
                let mut changed = false;
                for record in records.iter_mut() {
                    let mut removed = Vec::new();
                    remove_field_value(record, path.segments(), map_key, &mut removed);
                    changed |= !removed.is_empty();
                }
                if changed {
                    dirty.push(map_key.clone());
                }
            }
            for key in dirty {
                project.mark_map_dirty(&key);
            }
        }
        MapOperation::RenameEntityField {
            layer_key,
            path,
            new_name,
        } => {
            let old_name = path.segments().last().cloned().unwrap_or_default();
            let parent = &path.segments()[..path.segments().len().saturating_sub(1)];
            let mut dirty = Vec::new();
            for (map_key, map) in project.map_documents.iter_mut() {
                let Some(records) = map.entity_layers.get_mut(layer_key) else {
                    continue;
                };
                let mut changed = false;
                for record in records.iter_mut() {
                    changed |= rename_field_value(record, parent, &old_name, new_name);
                }
                if changed {
                    dirty.push(map_key.clone());
                }
            }
            for key in dirty {
                project.mark_map_dirty(&key);
            }
        }
        MapOperation::ChangeEntityFieldType {
            layer_key, path, ..
        }
        | MapOperation::ChangeEntityFieldBounds {
            layer_key, path, ..
        } => {
            let Some(layer) = after.entity_layer(layer_key) else {
                return Err(SchemaEditError::UnknownMapLayer(layer_key.clone()));
            };
            let Some(field) = locate_field(&layer.fields, path.segments()) else {
                return Err(SchemaEditError::UnknownField {
                    table: "maps".to_owned(),
                    path: path.to_string(),
                });
            };
            let ty = match operation {
                MapOperation::ChangeEntityFieldType { new_type, .. } => new_type.clone(),
                _ => field.ty.clone(),
            };
            let allow_ref = field.reference.is_some();
            let mut failures = Vec::new();
            for (map_key, map) in &project.map_documents {
                let Some(records) = map.entity_layers.get(layer_key) else {
                    continue;
                };
                for record in records {
                    let mut values = Vec::new();
                    collect_path_values(record, path.segments(), layer_key, &mut values);
                    for (location, value) in values {
                        check_value_fit(
                            &value,
                            &ty,
                            after,
                            allow_ref,
                            &location,
                            &mut failures,
                            map_key,
                            "maps",
                        );
                    }
                }
            }
            if !failures.is_empty() {
                return Err(failure_error("maps", failures));
            }
        }
        MapOperation::SetEntityFieldDefault { .. }
        | MapOperation::SetEntityFieldHints { .. }
        | MapOperation::SetEntityFieldRoles { .. }
        | MapOperation::SetEntityFieldRef { .. }
        | MapOperation::SetEntityFieldApplies { .. }
        | MapOperation::SetEntityFieldCases { .. }
        | MapOperation::SetEntityFieldLayout { .. }
        | MapOperation::MoveEntityField { .. } => {}
    }
    Ok(())
}

/// Collect values at `path` inside one entity record for validation.
fn collect_path_values(
    record: &Record,
    path: &[String],
    prefix: &str,
    out: &mut Vec<(String, Value)>,
) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    let location = join_location(prefix, first);
    let Some(value) = record.get(first) else {
        return;
    };
    if rest.is_empty() {
        out.push((location, value.clone()));
        return;
    }
    match value {
        Value::Struct(child) => collect_path_values(child, rest, &location, out),
        Value::List(items) => {
            for (index, item) in items.iter().enumerate() {
                let child_prefix = format!("{location}[{index}]");
                if let Value::Struct(child) = item {
                    collect_path_values(child, rest, &child_prefix, out);
                }
            }
        }
        _ => {}
    }
}

/// Restores the map documents captured before a schema command and marks the
/// maps whose saved TOML changed (so undo can be saved).
pub(super) fn restore_maps(
    snapshot: Option<&MapSnapshot>,
    before_schema: &Schema,
    project: &mut Project,
) {
    let Some(snapshot) = snapshot else {
        return;
    };
    let mut dirty = Vec::new();
    for (key, before_map) in &snapshot.maps {
        let before_text = before_map.to_toml(before_schema);
        let current_text = project
            .map_documents
            .get(key)
            .map(|map| map.to_toml(before_schema));
        if current_text.as_deref() != Some(before_text.as_str()) {
            dirty.push(key.clone());
        }
    }
    for key in project.map_documents.keys() {
        if !snapshot.maps.contains_key(key) {
            dirty.push(key.clone());
        }
    }
    project.map_documents = snapshot.maps.clone();
    for key in dirty {
        project.mark_map_dirty(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::RefIndex;
    use crate::map_model::{GraphicRow, GraphicTile};
    use crate::record::Record;
    use crate::schema::presets;

    fn test_project() -> (Project, RefIndex, Key) {
        let mut project = Project::from_preset("0.3.x", "Map Layers Test").expect("preset");
        let schema = project.schema("maps").expect("maps schema").clone();
        let mut map = MapDocument::empty(&schema);
        map.graphic_layers.get_mut("ground").expect("ground").rows = vec![GraphicRow {
            y: 0,
            tiles: vec![
                GraphicTile { x: 0, graphic: 15 },
                GraphicTile { x: 1, graphic: 16 },
            ],
        }];
        let mut spawn = Record::new();
        spawn.insert("npc".to_owned(), Value::Int(1));
        spawn.insert("x".to_owned(), Value::Int(2));
        spawn.insert("y".to_owned(), Value::Int(3));
        spawn.insert("spawn_type".to_owned(), Value::Enum("normal".to_owned()));
        spawn.insert("time".to_owned(), Value::Int(30));
        spawn.insert("amount".to_owned(), Value::Int(1));
        map.entity_layers
            .entry("spawns".into())
            .or_default()
            .push(spawn);
        let key = Key::new("test_map").expect("key");
        project.insert_map_document(key.clone(), map);
        let refs = RefIndex::build(&project);
        (project, refs, key)
    }

    fn apply(command: &SchemaCommand, project: &mut Project, refs: &mut RefIndex) {
        command.apply(project, refs).expect("apply");
    }

    fn revert(command: &SchemaCommand, project: &mut Project, refs: &mut RefIndex) {
        command.revert(project, refs).expect("revert");
    }

    #[test]
    fn r12_core_picture_layers_add_rename_remove_undo_keep_layout_and_maps() {
        let (mut project, mut refs, map_key) = test_project();
        let before_source = project.schema_files["maps"].clone();
        let layer = default_graphic_layer("lights".into(), "Lights".into(), "gfx904".into());
        let add = SchemaCommand::add_graphic_layer(&project, layer, Some("emf".into()))
            .expect("add layer");
        apply(&add, &mut project, &mut refs);
        {
            let schema = project.schema("maps").unwrap();
            assert!(schema.graphic_layer("lights").is_some());
            let layout = schema.layout("emf").unwrap();
            let last = layout.items.last().expect("layout item");
            assert_eq!(last.field.as_deref(), Some("lights"));
            assert!(
                project.map_documents[&map_key]
                    .graphic_layers
                    .contains_key("lights")
            );
            assert_eq!(schema.to_toml().matches("key = \"lights\"").count(), 1);
        }
        // Paint into the new layer then rename its key: data follows and maps rewrite.
        project
            .map_documents
            .get_mut(&map_key)
            .unwrap()
            .graphic_layers
            .get_mut("lights")
            .unwrap()
            .rows = vec![GraphicRow {
            y: 1,
            tiles: vec![GraphicTile { x: 4, graphic: 9 }],
        }];
        let mut renamed = project
            .schema("maps")
            .unwrap()
            .graphic_layer("lights")
            .unwrap()
            .clone();
        renamed.key = "lamps".into();
        renamed.label = "Lamps".into();
        renamed.blend_alpha = 120;
        let update =
            SchemaCommand::update_graphic_layer(&project, "lights", renamed, None).expect("update");
        apply(&update, &mut project, &mut refs);
        {
            let schema = project.schema("maps").unwrap();
            assert!(schema.graphic_layer("lamps").is_some());
            assert!(schema.graphic_layer("lights").is_none());
            let layout = schema.layout("emf").unwrap();
            assert_eq!(layout.items.last().unwrap().field.as_deref(), Some("lamps"));
            let map = &project.map_documents[&map_key];
            assert!(map.graphic_layers.contains_key("lamps"));
            assert_eq!(map.graphic_layers["lamps"].rows[0].tiles[0].graphic, 9);
            assert_eq!(map.to_toml(schema).matches("[layers.lamps]").count(), 1);
        }
        // Removing a picture layer keeps map data in the undo snapshot.
        assert_eq!(maps_using_graphic_layer(&project, "lamps"), 1);
        let remove = SchemaCommand::remove_graphic_layer(&project, "lamps").expect("remove");
        apply(&remove, &mut project, &mut refs);
        assert!(
            project
                .schema("maps")
                .unwrap()
                .graphic_layer("lamps")
                .is_none()
        );
        assert!(
            project.map_documents[&map_key]
                .graphic_layers
                .get("lamps")
                .is_none()
        );
        revert(&remove, &mut project, &mut refs);
        assert!(
            project
                .schema("maps")
                .unwrap()
                .graphic_layer("lamps")
                .is_some()
        );
        assert_eq!(
            project.map_documents[&map_key].graphic_layers["lamps"].rows[0].tiles[0].graphic,
            9
        );
        // Undo back to the starting schema and data.
        revert(&update, &mut project, &mut refs);
        revert(&add, &mut project, &mut refs);
        assert_eq!(project.schema_files["maps"], before_source);
        assert!(
            project
                .schema("maps")
                .unwrap()
                .graphic_layer("lights")
                .is_none()
        );
        assert!(
            !project.map_documents[&map_key]
                .graphic_layers
                .contains_key("lights")
        );
        assert_eq!(
            project.map_documents[&map_key].graphic_layers["ground"].rows[0].tiles[0].graphic,
            15
        );
    }

    #[test]
    fn r12_core_picture_layer_settings_move_and_not_exported() {
        let (mut project, mut refs, _) = test_project();
        let mut layer = project
            .schema("maps")
            .unwrap()
            .graphic_layer("objects")
            .unwrap()
            .clone();
        layer.label = "Objects 2".into();
        layer.anchor = Anchor::BottomLeft;
        layer.offset_x = 12;
        layer.offset_y = -4;
        layer.blend_alpha = 100;
        let update = SchemaCommand::update_graphic_layer(&project, "objects", layer, Some(None))
            .expect("update");
        apply(&update, &mut project, &mut refs);
        {
            let schema = project.schema("maps").unwrap();
            assert!(!layer_is_stored(schema, "objects"));
            let stored = schema.graphic_layer("objects").unwrap();
            assert_eq!(stored.anchor, Anchor::BottomLeft);
            assert_eq!(stored.offset_x, 12);
            assert_eq!(stored.blend_alpha, 100);
        }
        revert(&update, &mut project, &mut refs);
        assert!(layer_is_stored(project.schema("maps").unwrap(), "objects"));

        // Reorder in draw order swaps the orders of two layers in the same pass.
        let before = project.schema("maps").unwrap().clone();
        let objects_order = before.graphic_layer("objects").unwrap().order;
        let overlay_order = before.graphic_layer("overlay").unwrap().order;
        let move_cmd = SchemaCommand::move_graphic_layer(&project, "objects", 1).expect("move");
        apply(&move_cmd, &mut project, &mut refs);
        let schema = project.schema("maps").unwrap();
        assert_eq!(
            schema.graphic_layer("objects").unwrap().order,
            overlay_order
        );
        assert_eq!(
            schema.graphic_layer("overlay").unwrap().order,
            objects_order
        );
        revert(&move_cmd, &mut project, &mut refs);
        assert_eq!(
            project
                .schema("maps")
                .unwrap()
                .graphic_layer("objects")
                .unwrap()
                .order,
            objects_order
        );
    }

    #[test]
    fn r12_core_objects_layers_fields_tile_types_and_undo() {
        let (mut project, mut refs, map_key) = test_project();
        let mut layer = default_entity_layer("lights".into(), "Lights".into());
        layer.stack = true;
        let add_layer = SchemaCommand::add_entity_layer(&project, layer, Some("emf".into()))
            .expect("add objects layer");
        apply(&add_layer, &mut project, &mut refs);
        {
            let schema = project.schema("maps").unwrap();
            let lights = schema.entity_layer("lights").unwrap();
            assert_eq!(lights.fields.len(), 2);
            assert!(
                lights.fields[0]
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::CoordX(_)))
            );
            let layout = schema.layout("emf").unwrap();
            assert_eq!(
                layout.items.last().unwrap().field.as_deref(),
                Some("lights")
            );
        }
        // Put one record on the map, then add a radius field with a default.
        {
            let map = project.map_documents.get_mut(&map_key).unwrap();
            let records = map.entity_layers.get_mut("lights").unwrap();
            let mut record = Record::new();
            record.insert("x".to_owned(), Value::Int(5));
            record.insert("y".to_owned(), Value::Int(6));
            records.push(record);
        }
        let radius = Field {
            name: "radius".into(),
            ty: FieldType::Int { min: 0, max: 252 },
            reserved: false,
            roles: Vec::new(),
            reference: None,
            element_reference: None,
            hints: Default::default(),
            default: Some(DefaultValue::Int(3)),
            span: None,
        };
        let add_field = SchemaCommand::add_entity_field(
            &project,
            "lights",
            2,
            radius,
            None,
            Some("emf".into()),
        )
        .expect("add field");
        apply(&add_field, &mut project, &mut refs);
        {
            let schema = project.schema("maps").unwrap();
            let lights = schema.entity_layer("lights").unwrap();
            assert_eq!(lights.fields[2].name, "radius");
            assert!(entity_field_is_stored(schema, "lights", "radius"));
            let record = &project.map_documents[&map_key].entity_layers["lights"][0];
            assert_eq!(record.get("radius"), Some(&Value::Int(3)));
        }
        let rename = SchemaCommand::rename_entity_field(&project, "lights", "radius", "reach")
            .expect("rename");
        apply(&rename, &mut project, &mut refs);
        {
            let record = &project.map_documents[&map_key].entity_layers["lights"][0];
            assert_eq!(record.get("reach"), Some(&Value::Int(3)));
            assert!(!record.contains_key("radius"));
            assert!(entity_field_is_stored(
                project.schema("maps").unwrap(),
                "lights",
                "reach"
            ));
        }
        let bounds = SchemaCommand::change_entity_field_bounds(&project, "lights", "reach", 1, 20)
            .expect("bounds");
        apply(&bounds, &mut project, &mut refs);
        let set_default = SchemaCommand::set_entity_field_default(
            &project,
            "lights",
            "reach",
            Some(DefaultValue::Int(15)),
        )
        .expect("default");
        apply(&set_default, &mut project, &mut refs);
        let bad = SchemaCommand::change_entity_field_bounds(&project, "lights", "reach", 10, 20)
            .expect("bounds command");
        let err = bad
            .apply(&mut project, &mut refs)
            .expect_err("value out of bounds");
        assert!(
            matches!(err, SchemaEditError::ValueFailures { .. }),
            "{err:?}"
        );
        let patch = HintPatch {
            label: Some(Some("Light reach".into())),
            group: Some(Some("Lights".into())),
            help: Some(Some("How far the light shines.".into())),
            ..Default::default()
        };
        let hints = SchemaCommand::set_entity_field_hints(&project, "lights", "reach", patch)
            .expect("hints");
        apply(&hints, &mut project, &mut refs);
        let field = project
            .schema("maps")
            .unwrap()
            .entity_layer("lights")
            .unwrap()
            .fields
            .iter()
            .find(|field| field.name == "reach")
            .unwrap();
        assert_eq!(field.hints.label.as_deref(), Some("Light reach"));
        assert_eq!(field.hints.group.as_deref(), Some("Lights"));
        assert_eq!(
            field.hints.help.as_deref(),
            Some("How far the light shines.")
        );
        // Stop exporting the field; it stays in map data but leaves the layout.
        let unstore = SchemaCommand::set_entity_field_layout(&project, "lights", "reach", None)
            .expect("unstore");
        apply(&unstore, &mut project, &mut refs);
        assert!(!entity_field_is_stored(
            project.schema("maps").unwrap(),
            "lights",
            "reach"
        ));
        assert_eq!(
            project.map_documents[&map_key].entity_layers["lights"][0].get("reach"),
            Some(&Value::Int(3))
        );

        // Add a tile type; it is the same TileSpec enum data.
        let before_values = project
            .schema("maps")
            .unwrap()
            .enum_def("TileSpec")
            .unwrap()
            .values
            .len();
        let tile = SchemaCommand::add_tile_type(
            &project,
            "specs",
            "Light Source",
            "light_source",
            37,
            "#ffd070",
            "L",
            Some("gfx000:237".into()),
        )
        .expect("add tile type");
        apply(&tile, &mut project, &mut refs);
        {
            let schema = project.schema("maps").unwrap();
            let def = schema.enum_def("TileSpec").unwrap();
            assert_eq!(def.values.len(), before_values + 1);
            assert_eq!(def.values.get("light_source"), Some(&37));
            assert_eq!(
                schema.enum_attr_str("TileSpec", "light_source", "label"),
                Some("Light Source")
            );
            assert_eq!(
                schema.enum_attr_str("TileSpec", "light_source", "color"),
                Some("#ffd070")
            );
            assert_eq!(
                schema.enum_attr_str("TileSpec", "light_source", "glyph"),
                Some("L")
            );
        }
        // Removing the object layer and undoing restores its records.
        let remove = SchemaCommand::remove_entity_layer(&project, "lights").expect("remove");
        apply(&remove, &mut project, &mut refs);
        assert!(
            project
                .schema("maps")
                .unwrap()
                .entity_layer("lights")
                .is_none()
        );
        assert!(
            !project.map_documents[&map_key]
                .entity_layers
                .contains_key("lights")
        );
        revert(&remove, &mut project, &mut refs);
        assert_eq!(
            project.map_documents[&map_key].entity_layers["lights"][0].get("reach"),
            Some(&Value::Int(3))
        );
        // Undo the whole chain.
        revert(&tile, &mut project, &mut refs);
        revert(&unstore, &mut project, &mut refs);
        revert(&hints, &mut project, &mut refs);
        revert(&bounds, &mut project, &mut refs);
        revert(&set_default, &mut project, &mut refs);
        revert(&rename, &mut project, &mut refs);
        revert(&add_field, &mut project, &mut refs);
        revert(&add_layer, &mut project, &mut refs);
        assert!(
            project
                .schema("maps")
                .unwrap()
                .entity_layer("lights")
                .is_none()
        );
        assert!(
            !project.map_documents[&map_key]
                .entity_layers
                .contains_key("lights")
        );
    }

    #[test]
    fn r12_core_objects_every_field_type_layout_and_roundtrip() {
        let (mut project, mut refs, _) = test_project();
        let mut layer = default_entity_layer("markers".into(), "Markers".into());
        // Add a range of field types to the layer.
        layer.fields.extend([
            Field {
                name: "title".into(),
                ty: FieldType::String { max_length: 60 },
                reserved: false,
                roles: Vec::new(),
                reference: None,
                element_reference: None,
                hints: Default::default(),
                default: Some(DefaultValue::String(String::new())),
                span: None,
            },
            Field {
                name: "visible".into(),
                ty: FieldType::Bool,
                reserved: false,
                roles: Vec::new(),
                reference: None,
                element_reference: None,
                hints: Default::default(),
                default: Some(DefaultValue::Bool(true)),
                span: None,
            },
            Field {
                name: "kind".into(),
                ty: FieldType::Enum {
                    name: "MapType".into(),
                },
                reserved: false,
                roles: Vec::new(),
                reference: None,
                element_reference: None,
                hints: Default::default(),
                default: Some(DefaultValue::Enum("normal".into())),
                span: None,
            },
            Field {
                name: "position".into(),
                ty: FieldType::Struct(vec![
                    Field {
                        name: "dx".into(),
                        ty: FieldType::Int { min: 0, max: 252 },
                        reserved: false,
                        roles: Vec::new(),
                        reference: None,
                        element_reference: None,
                        hints: Default::default(),
                        default: Some(DefaultValue::Int(1)),
                        span: None,
                    },
                    Field {
                        name: "dy".into(),
                        ty: FieldType::Int { min: 0, max: 252 },
                        reserved: false,
                        roles: Vec::new(),
                        reference: None,
                        element_reference: None,
                        hints: Default::default(),
                        default: Some(DefaultValue::Int(2)),
                        span: None,
                    },
                ]),
                reserved: false,
                roles: Vec::new(),
                reference: None,
                element_reference: None,
                hints: Default::default(),
                default: None,
                span: None,
            },
            Field {
                name: "samples".into(),
                ty: FieldType::List {
                    item: Box::new(FieldType::Int { min: 0, max: 252 }),
                    min_items: 0,
                    max_items: 8,
                },
                reserved: false,
                roles: Vec::new(),
                reference: None,
                element_reference: None,
                hints: Default::default(),
                default: Some(DefaultValue::List(vec![DefaultValue::Int(7)])),
                span: None,
            },
        ]);
        let add = SchemaCommand::add_entity_layer(&project, layer, Some("emf".into()))
            .expect("add layered objects");
        apply(&add, &mut project, &mut refs);
        let schema = project.schema("maps").unwrap();
        let layer = schema.entity_layer("markers").unwrap();
        assert!(layer.fields.iter().any(|field| field.name == "samples"));
        assert!(entity_field_is_stored(schema, "markers", "title"));
        assert!(entity_field_is_stored(schema, "markers", "samples"));
        // The schema re-parses canonically.
        let source = schema.to_toml();
        let reparsed = Schema::parse("schema/maps.toml", &source, presets::TABLE_NAMES)
            .expect("canonical schema parses");
        assert!(reparsed.entity_layer("markers").is_some());
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;
    use crate::index::RefIndex;

    #[test]
    fn r12_core_extra_map_header_field_add_rename_remove_and_undo() {
        let mut project = Project::from_preset("0.3.x", "Map Header Fields").expect("preset");
        let schema = project.schema("maps").unwrap().clone();
        let map_key = Key::new("header_map").unwrap();
        let mut map = MapDocument::empty(&schema);
        map.header
            .insert("name".into(), Value::Str("Header Map".into()));
        project.insert_map_document(map_key.clone(), map);
        let mut refs = RefIndex::build(&project);
        let before_source = project.schema_files["maps"].clone();

        let weather = Field {
            name: "weather".into(),
            ty: FieldType::Int { min: 0, max: 252 },
            reserved: false,
            roles: Vec::new(),
            reference: None,
            element_reference: None,
            hints: crate::schema::EditorHints {
                label: Some("Weather".into()),
                ..Default::default()
            },
            default: Some(DefaultValue::Int(7)),
            span: None,
        };
        let add = SchemaCommand::add_field_with_layout(
            &project,
            "maps",
            "",
            schema.fields.len(),
            weather,
            None,
            Some("emf".into()),
        )
        .expect("add header field");
        add.apply(&mut project, &mut refs).expect("apply add");
        {
            let schema = project.schema("maps").unwrap();
            assert_eq!(
                schema
                    .layout("emf")
                    .unwrap()
                    .header
                    .fields
                    .last()
                    .unwrap()
                    .field
                    .as_deref(),
                Some("weather")
            );
            // Existing map documents get the default through to_record without
            // rewriting their TOML until they are edited.
            let numeric = project.map_documents[&map_key]
                .refs_to_ids(schema, &|_, _| Some(1))
                .unwrap();
            assert_eq!(
                numeric.to_record(schema).get("weather"),
                Some(&Value::Int(7))
            );
        }
        project
            .map_documents
            .get_mut(&map_key)
            .unwrap()
            .header
            .insert("weather".into(), Value::Int(9));
        let rename = SchemaCommand::rename_field(&project, "maps", "weather", "climate")
            .expect("rename header field");
        rename.apply(&mut project, &mut refs).expect("apply rename");
        {
            let schema = project.schema("maps").unwrap();
            assert_eq!(
                schema
                    .layout("emf")
                    .unwrap()
                    .header
                    .fields
                    .last()
                    .unwrap()
                    .field
                    .as_deref(),
                Some("climate")
            );
            let header = &project.map_documents[&map_key].header;
            assert_eq!(header.get("climate"), Some(&Value::Int(9)));
            assert!(!header.contains_key("weather"));
        }
        let remove =
            SchemaCommand::remove_field(&project, "maps", "climate").expect("remove header field");
        remove.apply(&mut project, &mut refs).expect("apply remove");
        {
            let schema = project.schema("maps").unwrap();
            assert!(
                !schema
                    .layout("emf")
                    .unwrap()
                    .header
                    .fields
                    .iter()
                    .any(|item| item.field.as_deref() == Some("climate"))
            );
            assert!(
                !project.map_documents[&map_key]
                    .header
                    .contains_key("climate")
            );
        }
        remove
            .revert(&mut project, &mut refs)
            .expect("revert remove");
        assert_eq!(
            project.map_documents[&map_key].header.get("climate"),
            Some(&Value::Int(9))
        );
        rename
            .revert(&mut project, &mut refs)
            .expect("revert rename");
        add.revert(&mut project, &mut refs).expect("revert add");
        assert_eq!(project.schema_files["maps"], before_source);
        assert!(
            !project.map_documents[&map_key]
                .header
                .contains_key("weather")
        );
    }
}
