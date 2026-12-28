//! Generic schema-driven map model and canonical map TOML (M7 A1, D37).
//!
//! A map document holds header values, grid layers (for example tile specs),
//! ordered graphic layers and entity records, all keyed by the map schema's
//! names. The EMF binary codec in `eostudio-formats` encodes the document's
//! synthetic record through the schema's single-document `layouts.emf`.
//!
//! Consumers (renderer, app documents, validation, references, diff and
//! export) read this model through the schema-driven helpers below.

use indexmap::IndexMap;

use crate::keys::Key;
use crate::project::Project;
use crate::record::refs::{ids_to_refs_fields, refs_to_ids_fields};
use crate::record::toml::{emit_key, emit_ref, emit_string, parse_record, type_default};
use crate::record::{Record, RefError, RefValue, Value};
use crate::schema::{
    EntityLayerDef, EnumDef, Field, FieldLookup, FieldRef, FieldType, GRID_LAYER_ROLE_SPEC,
    GridLayerDef, Role, Schema,
};

/// An error parsing or writing canonical map TOML.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MapTomlError {
    #[error("TOML parse error: {0}")]
    Toml(String),
    #[error("{0}")]
    Invalid(String),
}

impl MapTomlError {
    fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }
}

/// A grid layer: sparse rows of tiles holding enum values (the tile specs).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GridLayer {
    pub rows: Vec<GridRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GridRow {
    pub y: i32,
    pub tiles: Vec<GridTile>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GridTile {
    pub x: i32,
    /// Stored enum value: `Value::Enum(label)` or `Value::Int(raw)`.
    pub value: Value,
}

/// A graphic layer: sparse rows of tiles holding graphic numbers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphicLayer {
    pub rows: Vec<GraphicRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicRow {
    pub y: i32,
    pub tiles: Vec<GraphicTile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicTile {
    pub x: i32,
    pub graphic: i32,
}

/// A generic map document keyed by schema layer names.
#[derive(Debug, Clone, PartialEq)]
pub struct MapDocument {
    pub header: Record,
    pub grid_layers: IndexMap<String, GridLayer>,
    pub graphic_layers: IndexMap<String, GraphicLayer>,
    pub entity_layers: IndexMap<String, Vec<Record>>,
}

impl MapDocument {
    /// An empty document with schema defaults for every header field and layer.
    pub fn empty(schema: &Schema) -> Self {
        let mut document = Self {
            header: crate::record::default_record(schema),
            grid_layers: IndexMap::new(),
            graphic_layers: IndexMap::new(),
            entity_layers: IndexMap::new(),
        };
        if let Some(map) = &schema.map {
            for layer in &map.grid_layers {
                document
                    .grid_layers
                    .insert(layer.key.clone(), GridLayer::default());
            }
            for layer in &map.graphic_layers {
                document
                    .graphic_layers
                    .insert(layer.key.clone(), GraphicLayer::default());
            }
            for layer in &map.entity_layers {
                document.entity_layers.insert(layer.key.clone(), Vec::new());
            }
        }
        document
    }

    /// Builds a document from the synthetic single-document record the codec
    /// produces (header fields plus one field per layer key).
    pub fn from_record(schema: &Schema, record: &Record) -> Self {
        let mut document = Self::empty(schema);
        for field in &schema.fields {
            if let Some(value) = record.get(&field.name) {
                document.header.insert(field.name.clone(), value.clone());
            }
        }
        let Some(map) = &schema.map else {
            return document;
        };
        for layer in &map.grid_layers {
            if let Some(GridLayerValue::Layer(rows)) =
                parse_grid_layer_value(record.get(&layer.key))
            {
                document
                    .grid_layers
                    .insert(layer.key.clone(), GridLayer { rows });
            }
        }
        for layer in &map.graphic_layers {
            if let Some(GraphicLayerValue::Layer(rows)) =
                parse_graphic_layer_value(record.get(&layer.key))
            {
                document
                    .graphic_layers
                    .insert(layer.key.clone(), GraphicLayer { rows });
            }
        }
        for layer in &map.entity_layers {
            let Some(value) = record.get(&layer.key) else {
                continue;
            };
            let records = if layer.row_grouped {
                flatten_entity_rows(schema, layer, value)
            } else {
                match value {
                    Value::List(values) => values
                        .iter()
                        .filter_map(|value| match value {
                            Value::Struct(record) => Some(record.clone()),
                            _ => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                }
            };
            document.entity_layers.insert(layer.key.clone(), records);
        }
        document
    }

    /// Builds the synthetic single-document record for the layout codec.
    pub fn to_record(&self, schema: &Schema) -> Record {
        let mut record = Record::new();
        for field in &schema.fields {
            let value = self
                .header
                .get(&field.name)
                .cloned()
                .unwrap_or_else(|| type_default(&field.ty, schema));
            record.insert(field.name.clone(), value);
        }
        let Some(map) = &schema.map else {
            return record;
        };
        for layer in &map.grid_layers {
            let grid = self
                .grid_layers
                .get(&layer.key)
                .cloned()
                .unwrap_or_default();
            record.insert(layer.key.clone(), grid_layer_value(&layer.field, grid));
        }
        for layer in &map.graphic_layers {
            let graphic = self
                .graphic_layers
                .get(&layer.key)
                .cloned()
                .unwrap_or_default();
            record.insert(layer.key.clone(), graphic_layer_value(graphic));
        }
        for layer in &map.entity_layers {
            let records = self
                .entity_layers
                .get(&layer.key)
                .cloned()
                .unwrap_or_default();
            let value = if layer.row_grouped {
                entity_rows_value(schema, layer, &records)
            } else {
                Value::List(records.into_iter().map(Value::Struct).collect())
            };
            record.insert(layer.key.clone(), value);
        }
        record
    }

    /// Converts numeric reference ids in header and entity records to keys.
    pub fn ids_to_refs(&self, schema: &Schema, lookup: &dyn Fn(&str, u32) -> Option<Key>) -> Self {
        let mut out = self.clone();
        out.header = ids_to_refs_fields(&self.header, &schema.fields, schema, lookup);
        if let Some(map) = &schema.map {
            for layer in &map.entity_layers {
                if let Some(records) = self.entity_layers.get(&layer.key) {
                    let converted = records
                        .iter()
                        .map(|record| ids_to_refs_fields(record, &layer.fields, schema, lookup))
                        .collect();
                    out.entity_layers.insert(layer.key.clone(), converted);
                }
            }
        }
        out
    }

    /// Converts reference keys in header and entity records back to numeric ids.
    pub fn refs_to_ids(
        &self,
        schema: &Schema,
        lookup: &dyn Fn(&str, &Key) -> Option<u32>,
    ) -> Result<Self, RefError> {
        let mut out = self.clone();
        out.header = refs_to_ids_fields(&self.header, &schema.fields, schema, lookup)?;
        if let Some(map) = &schema.map {
            for layer in &map.entity_layers {
                if let Some(records) = self.entity_layers.get(&layer.key) {
                    let mut converted = Vec::with_capacity(records.len());
                    for record in records {
                        converted.push(refs_to_ids_fields(record, &layer.fields, schema, lookup)?);
                    }
                    out.entity_layers.insert(layer.key.clone(), converted);
                }
            }
        }
        Ok(out)
    }

    /// Parses canonical map TOML using the map schema.
    pub fn from_toml(schema: &Schema, text: &str) -> Result<Self, MapTomlError> {
        let root: ::toml::Table =
            ::toml::from_str(text).map_err(|error| MapTomlError::Toml(error.to_string()))?;
        let Some(map_schema) = &schema.map else {
            return Err(MapTomlError::invalid("schema has no map layer definitions"));
        };
        let mut allowed: Vec<String> = vec!["map".to_owned(), "layers".to_owned()];
        allowed.extend(
            map_schema
                .entity_layers
                .iter()
                .map(|layer| layer.key.clone()),
        );
        allowed.extend(map_schema.grid_layers.iter().map(|layer| layer.key.clone()));
        for key in root.keys() {
            if !allowed.iter().any(|name| name == key) {
                return Err(MapTomlError::invalid(format!(
                    "unknown map section `{key}`"
                )));
            }
        }

        let map_table = root
            .get("map")
            .ok_or_else(|| MapTomlError::invalid("missing `[map]` section"))?
            .as_table()
            .ok_or_else(|| MapTomlError::invalid("`map` must be a table"))?;
        let header = parse_record_table(schema, &schema.fields, map_table, text, Some("map"), "")?;

        let mut document = MapDocument {
            header,
            grid_layers: IndexMap::new(),
            graphic_layers: IndexMap::new(),
            entity_layers: IndexMap::new(),
        };

        for layer in &map_schema.entity_layers {
            let mut records = Vec::new();
            if let Some(value) = root.get(&layer.key) {
                let array = value.as_array().ok_or_else(|| {
                    MapTomlError::invalid(format!("`{}` must be an array of tables", layer.key))
                })?;
                for (index, item) in array.iter().enumerate() {
                    let table = item.as_table().ok_or_else(|| {
                        MapTomlError::invalid(format!("`{}` must be an array of tables", layer.key))
                    })?;
                    let prefix = format!("{}[{index}].", layer.key);
                    let record = if layer.role.as_deref() == Some("sign") {
                        parse_sign_record(schema, layer, table, text, &prefix)?
                    } else {
                        let mut warnings = Vec::new();
                        parse_record(
                            &layer.fields,
                            schema,
                            table,
                            text,
                            Some(&layer.key),
                            &prefix,
                            &mut warnings,
                            None,
                        )
                        .map_err(|error| MapTomlError::invalid(error.to_string()))?
                    };
                    records.push(record);
                }
            }
            document.entity_layers.insert(layer.key.clone(), records);
        }

        for layer in &map_schema.grid_layers {
            let mut rows = Vec::new();
            if let Some(value) = root.get(&layer.key) {
                let table = value.as_table().ok_or_else(|| {
                    MapTomlError::invalid(format!("`{}` must be a table", layer.key))
                })?;
                let raw_rows = table
                    .get("rows")
                    .and_then(::toml::Value::as_array)
                    .ok_or_else(|| {
                        MapTomlError::invalid(format!("`{}.rows` must be an array", layer.key))
                    })?;
                for row in raw_rows {
                    let row = row.as_table().ok_or_else(|| {
                        MapTomlError::invalid(format!("`{}`: each row must be a table", layer.key))
                    })?;
                    let y = row
                        .get("y")
                        .and_then(::toml::Value::as_integer)
                        .and_then(|value| i32::try_from(value).ok())
                        .ok_or_else(|| {
                            MapTomlError::invalid(format!("`{}`: invalid row y", layer.key))
                        })?;
                    let raw_tiles = row
                        .get("tiles")
                        .and_then(::toml::Value::as_array)
                        .ok_or_else(|| {
                            MapTomlError::invalid(format!(
                                "`{}`: row `tiles` must be an array",
                                layer.key
                            ))
                        })?;
                    let mut tiles = Vec::with_capacity(raw_tiles.len());
                    for tile in raw_tiles {
                        let pair = tile.as_array().ok_or_else(|| {
                            MapTomlError::invalid(format!(
                                "`{}`: each tile must be [x, value]",
                                layer.key
                            ))
                        })?;
                        if pair.len() != 2 {
                            return Err(MapTomlError::invalid(format!(
                                "`{}`: each tile must be [x, value]",
                                layer.key
                            )));
                        }
                        let x = pair[0]
                            .as_integer()
                            .and_then(|value| i32::try_from(value).ok())
                            .ok_or_else(|| {
                                MapTomlError::invalid(format!("`{}`: invalid tile x", layer.key))
                            })?;
                        let value =
                            parse_enum_value(&pair[1], &layer.enum_name, schema, &layer.key)?;
                        tiles.push(GridTile { x, value });
                    }
                    rows.push(GridRow { y, tiles });
                }
            }
            document
                .grid_layers
                .insert(layer.key.clone(), GridLayer { rows });
        }

        let mut graphic_tables: IndexMap<String, &::toml::Table> = IndexMap::new();
        if let Some(layers) = root.get("layers") {
            let table = layers
                .as_table()
                .ok_or_else(|| MapTomlError::invalid("`layers` must be a table"))?;
            for (name, value) in table {
                if !map_schema
                    .graphic_layers
                    .iter()
                    .any(|layer| layer.key == *name)
                {
                    return Err(MapTomlError::invalid(format!("unknown map layer `{name}`")));
                }
                let layer_table = value.as_table().ok_or_else(|| {
                    MapTomlError::invalid(format!("layer `{name}` must be a table"))
                })?;
                graphic_tables.insert(name.clone(), layer_table);
            }
        }

        for layer in &map_schema.graphic_layers {
            let mut rows = Vec::new();
            if let Some(table) = graphic_tables.get(&layer.key) {
                let raw_rows = table
                    .get("rows")
                    .and_then(::toml::Value::as_array)
                    .ok_or_else(|| {
                        MapTomlError::invalid(format!(
                            "layer `{}`: `rows` must be an array",
                            layer.key
                        ))
                    })?;
                for row in raw_rows {
                    let row = row.as_table().ok_or_else(|| {
                        MapTomlError::invalid(format!(
                            "layer `{}`: each row must be a table",
                            layer.key
                        ))
                    })?;
                    let y = row
                        .get("y")
                        .and_then(::toml::Value::as_integer)
                        .and_then(|value| i32::try_from(value).ok())
                        .ok_or_else(|| {
                            MapTomlError::invalid(format!("layer `{}`: invalid row y", layer.key))
                        })?;
                    let raw_tiles = row
                        .get("tiles")
                        .and_then(::toml::Value::as_array)
                        .ok_or_else(|| {
                            MapTomlError::invalid(format!(
                                "layer `{}`: row `tiles` must be an array",
                                layer.key
                            ))
                        })?;
                    let mut tiles = Vec::with_capacity(raw_tiles.len());
                    for tile in raw_tiles {
                        let pair = tile.as_array().ok_or_else(|| {
                            MapTomlError::invalid(format!(
                                "layer `{}`: each tile must be [x, gfx]",
                                layer.key
                            ))
                        })?;
                        if pair.len() != 2 {
                            return Err(MapTomlError::invalid(format!(
                                "layer `{}`: each tile must be [x, gfx]",
                                layer.key
                            )));
                        }
                        let x = pair[0]
                            .as_integer()
                            .and_then(|value| i32::try_from(value).ok())
                            .ok_or_else(|| {
                                MapTomlError::invalid(format!(
                                    "layer `{}`: invalid tile x",
                                    layer.key
                                ))
                            })?;
                        let graphic = pair[1]
                            .as_integer()
                            .and_then(|value| i32::try_from(value).ok())
                            .ok_or_else(|| {
                                MapTomlError::invalid(format!(
                                    "layer `{}`: invalid tile graphic",
                                    layer.key
                                ))
                            })?;
                        tiles.push(GraphicTile { x, graphic });
                    }
                    if let Some(zeros) = row.get("zeros") {
                        let zeros = zeros.as_array().ok_or_else(|| {
                            MapTomlError::invalid(format!(
                                "layer `{}`: row `zeros` must be an array",
                                layer.key
                            ))
                        })?;
                        for value in zeros {
                            let x = value
                                .as_integer()
                                .and_then(|value| i32::try_from(value).ok())
                                .ok_or_else(|| {
                                    MapTomlError::invalid(format!(
                                        "layer `{}`: invalid zero x",
                                        layer.key
                                    ))
                                })?;
                            tiles.push(GraphicTile { x, graphic: 0 });
                        }
                        tiles.sort_by_key(|tile| tile.x);
                    }
                    rows.push(GraphicRow { y, tiles });
                }
            }
            document
                .graphic_layers
                .insert(layer.key.clone(), GraphicLayer { rows });
        }

        Ok(document)
    }

    /// Serialises the map to canonical, line-diffable map TOML.
    pub fn to_toml(&self, schema: &Schema) -> String {
        let mut out = String::new();
        start_section(&mut out, "[map]");
        for field in &schema.fields {
            let value = self
                .header
                .get(&field.name)
                .cloned()
                .unwrap_or_else(|| type_default(&field.ty, schema));
            out.push_str(&emit_key(&field.name));
            out.push_str(" = ");
            emit_value(&mut out, &value);
            out.push('\n');
        }
        let Some(map) = &schema.map else {
            return out;
        };

        for layer in &map.entity_layers {
            let records = self
                .entity_layers
                .get(&layer.key)
                .cloned()
                .unwrap_or_default();
            for record in &records {
                start_section(&mut out, &format!("[[{}]]", emit_key(&layer.key)));
                if layer.role.as_deref() == Some("sign") {
                    write_sign_record(&mut out, layer, record, schema);
                } else {
                    write_fields(&mut out, &layer.fields, record, schema);
                }
            }
        }

        for layer in &map.grid_layers {
            let grid = self
                .grid_layers
                .get(&layer.key)
                .cloned()
                .unwrap_or_default();
            start_section(&mut out, &format!("[{}]", emit_key(&layer.key)));
            let mut rows = grid.rows;
            rows.sort_by_key(|row| row.y);
            for row in &mut rows {
                row.tiles.sort_by_key(|tile| tile.x);
            }
            write_grid_rows(&mut out, &rows);
        }

        for layer in &map.graphic_layers {
            let graphic = self
                .graphic_layers
                .get(&layer.key)
                .cloned()
                .unwrap_or_default();
            start_section(&mut out, &format!("[layers.{}]", emit_key(&layer.key)));
            let mut rows: Vec<(i32, Vec<GraphicTile>, Vec<i32>)> = graphic
                .rows
                .into_iter()
                .map(|row| {
                    let mut tiles = Vec::new();
                    let mut zeros = Vec::new();
                    for tile in row.tiles {
                        if tile.graphic == 0 {
                            zeros.push(tile.x);
                        } else {
                            tiles.push(tile);
                        }
                    }
                    tiles.sort_by_key(|tile| tile.x);
                    zeros.sort_unstable();
                    (row.y, tiles, zeros)
                })
                .filter(|(_, tiles, zeros)| !tiles.is_empty() || !zeros.is_empty())
                .collect();
            rows.sort_by_key(|(y, _, _)| *y);
            if rows.is_empty() {
                out.push_str("rows = []\n");
            } else {
                out.push_str("rows = [\n");
                for (y, tiles, zeros) in &rows {
                    out.push_str("  { y = ");
                    out.push_str(&y.to_string());
                    out.push_str(", tiles = [");
                    for (index, tile) in tiles.iter().enumerate() {
                        if index > 0 {
                            out.push_str(", ");
                        }
                        out.push_str(&format!("[{}, {}]", tile.x, tile.graphic));
                    }
                    out.push(']');
                    if !zeros.is_empty() {
                        out.push_str(", zeros = [");
                        for (index, x) in zeros.iter().enumerate() {
                            if index > 0 {
                                out.push_str(", ");
                            }
                            out.push_str(&x.to_string());
                        }
                        out.push(']');
                    }
                    out.push_str(" },\n");
                }
                out.push_str("]\n");
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Schema-driven accessors used by the renderer, app, validation and codecs.
// ---------------------------------------------------------------------------

/// Converts a stored value to `i32`: an integer, or an enum label resolved
/// through `enum_name`.
pub fn enum_value_i32(schema: &Schema, enum_name: &str, value: &Value) -> i32 {
    match value {
        Value::Int(number) => i32::try_from(*number).unwrap_or(0),
        Value::Enum(label) => schema
            .enum_def(enum_name)
            .and_then(|definition| definition.value(label))
            .and_then(|value| i32::try_from(value).ok())
            .unwrap_or(0),
        _ => 0,
    }
}

/// Converts a stored value to `i32`, resolving enum labels through the
/// field's enum type when it has one.
pub fn field_value_i32(schema: &Schema, field: &Field, value: &Value) -> Option<i32> {
    match value {
        Value::Int(number) => i32::try_from(*number).ok(),
        Value::Enum(label) => {
            let FieldType::Enum { name } = &field.ty else {
                return None;
            };
            let number = schema.enum_def(name)?.value(label)?;
            i32::try_from(number).ok()
        }
        _ => None,
    }
}

pub fn value_i32(value: &Value) -> Option<i32> {
    match value {
        Value::Int(number) => i32::try_from(*number).ok(),
        _ => None,
    }
}

pub fn record_i32(record: &Record, name: &str) -> Option<i32> {
    record.get(name).and_then(value_i32)
}

pub fn record_int_or(record: &Record, name: &str, default: i32) -> i32 {
    record_i32(record, name).unwrap_or(default)
}

pub fn record_ref(record: &Record, name: &str) -> RefValue {
    match record.get(name) {
        Some(Value::Ref(reference)) => reference.clone(),
        Some(Value::Int(number)) => {
            if *number == 0 {
                RefValue::None
            } else {
                u32::try_from(*number)
                    .map(RefValue::Dangling)
                    .unwrap_or(RefValue::None)
            }
        }
        _ => RefValue::None,
    }
}

pub fn header_field<'a>(schema: &'a Schema, role: &Role) -> Option<&'a Field> {
    schema.fields.iter().find(|field| field.role(role))
}

/// The schema's grid layer carrying the tile-spec role, if any.
pub fn spec_grid_def(schema: &Schema) -> Option<&GridLayerDef> {
    schema
        .map
        .as_ref()?
        .grid_layers
        .iter()
        .find(|layer| layer.role.as_deref() == Some(GRID_LAYER_ROLE_SPEC))
}

/// The enum definition behind a grid layer.
pub fn grid_enum_def<'a>(schema: &'a Schema, layer: &GridLayerDef) -> Option<&'a EnumDef> {
    schema.enum_def(&layer.enum_name)
}

pub fn spec_enum_def(schema: &Schema) -> Option<(&GridLayerDef, &EnumDef)> {
    let layer = spec_grid_def(schema)?;
    let definition = grid_enum_def(schema, layer)?;
    Some((layer, definition))
}

pub fn spec_variant(schema: &Schema, value: i32) -> Option<&str> {
    let (_, definition) = spec_enum_def(schema)?;
    definition.variant(i64::from(value))
}

pub fn spec_attr<'a>(
    schema: &'a Schema,
    value: i32,
    attr: &str,
) -> Option<&'a crate::schema::EnumAttrValue> {
    let (layer, definition) = spec_enum_def(schema)?;
    let _ = layer;
    definition
        .variant(i64::from(value))
        .and_then(|label| definition.attr(label, attr))
}

pub fn spec_attr_str<'a>(schema: &'a Schema, value: i32, attr: &str) -> Option<&'a str> {
    spec_attr(schema, value, attr).and_then(crate::schema::EnumAttrValue::as_str)
}

pub fn spec_attr_int(schema: &Schema, value: i32, attr: &str) -> Option<i64> {
    spec_attr(schema, value, attr).and_then(crate::schema::EnumAttrValue::as_int)
}

/// The entity layer definition carrying `role` (see [`crate::schema::ENTITY_LAYER_ROLES`]).
pub fn entity_layer_by_role<'a>(schema: &'a Schema, role: &str) -> Option<&'a EntityLayerDef> {
    schema
        .map
        .as_ref()?
        .entity_layers
        .iter()
        .find(|layer| layer.role.as_deref() == Some(role))
}

pub fn entity_layer_by_key<'a>(schema: &'a Schema, key: &str) -> Option<&'a EntityLayerDef> {
    schema.entity_layer(key)
}

pub fn entity_records<'a>(document: &'a MapDocument, schema: &Schema, role: &str) -> &'a [Record] {
    entity_layer_by_role(schema, role)
        .and_then(|layer| document.entity_layers.get(&layer.key))
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub fn entity_layer_records<'a>(document: &'a MapDocument, key: &str) -> &'a [Record] {
    document
        .entity_layers
        .get(key)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// The x/y coordinate fields of a field list, using coordinate roles.
pub fn coord_fields<'a>(
    fields: &'a [Field],
    record: &Record,
) -> (Option<&'a Field>, Option<&'a Field>) {
    let find = |kind: fn(&Role) -> bool| {
        fields
            .iter()
            .find(|field| field.roles_for(record).iter().any(&kind))
    };
    let x = find(|role| matches!(role, Role::CoordX(_)));
    let y = find(|role| matches!(role, Role::CoordY(_)));
    (x, y)
}

/// Position of an entity record, found through `coord_x` / `coord_y` roles.
pub fn entity_coord(fields: &[Field], record: &Record) -> Option<(i32, i32)> {
    let (x_field, y_field) = coord_fields(fields, record);
    let x = x_field
        .and_then(|field| record.get(&field.name))
        .and_then(value_i32)?;
    let y = y_field
        .and_then(|field| record.get(&field.name))
        .and_then(value_i32)?;
    Some((x, y))
}

/// A coordinate triple found inside an entity record (including nested
/// structs such as a warp destination).
#[derive(Debug, Clone, PartialEq)]
pub struct EntityCoordTriple {
    /// Field path of the map field (for example `to.map`).
    pub path: String,
    /// Target table named by the map field's reference, if any.
    pub table: Option<String>,
    pub map: RefValue,
    pub x: i32,
    pub y: i32,
}

fn collect_triples_in_scope(
    fields: &[Field],
    record: &Record,
    prefix: &str,
    out: &mut Vec<EntityCoordTriple>,
) {
    enum Kind {
        Map,
        X,
        Y,
    }
    let mut entries: Vec<(Kind, Option<String>, &Field)> = Vec::new();
    for field in fields {
        for role in field.roles_for(record) {
            match role {
                Role::CoordMap(group) => {
                    entries.push((Kind::Map, group.clone(), field));
                }
                Role::CoordX(group) => entries.push((Kind::X, group.clone(), field)),
                Role::CoordY(group) => entries.push((Kind::Y, group.clone(), field)),
                _ => {}
            }
        }
    }
    for (kind, group, map_field) in &entries {
        if !matches!(kind, Kind::Map) {
            continue;
        }
        let Some(x_field) = entries
            .iter()
            .find_map(|(candidate, candidate_group, field)| {
                matches!(candidate, Kind::X)
                    .then_some(())
                    .filter(|_| *candidate_group == *group)
                    .map(|_| *field)
            })
        else {
            continue;
        };
        let Some(y_field) = entries
            .iter()
            .find_map(|(candidate, candidate_group, field)| {
                matches!(candidate, Kind::Y)
                    .then_some(())
                    .filter(|_| *candidate_group == *group)
                    .map(|_| *field)
            })
        else {
            continue;
        };
        let map = match record.get(&map_field.name) {
            Some(Value::Ref(reference)) => reference.clone(),
            Some(Value::Int(number)) if *number != 0 => {
                u32::try_from(*number).map_or(RefValue::None, RefValue::Dangling)
            }
            _ => continue,
        };
        let x = record.get(&x_field.name).and_then(value_i32).unwrap_or(0);
        let y = record.get(&y_field.name).and_then(value_i32).unwrap_or(0);
        let table = match &map_field.reference {
            Some(FieldRef::Table(table)) => Some(table.clone()),
            _ => None,
        };
        out.push(EntityCoordTriple {
            path: format!("{prefix}{}", map_field.name),
            table,
            map,
            x,
            y,
        });
    }
    for field in fields {
        if let FieldType::Struct(subfields) = &field.ty
            && let Some(Value::Struct(inner)) = record.get(&field.name)
        {
            collect_triples_in_scope(subfields, inner, &format!("{prefix}{}.", field.name), out);
        }
    }
}

/// Coordinate triples in an entity record, including nested struct fields.
pub fn entity_coord_triples(layer: &EntityLayerDef, record: &Record) -> Vec<EntityCoordTriple> {
    let mut out = Vec::new();
    collect_triples_in_scope(&layer.fields, record, "", &mut out);
    out
}

/// One reference found in an entity record.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityRef<'a> {
    /// Field path relative to the entity record.
    pub path: String,
    pub table: String,
    pub value: &'a RefValue,
}

fn collect_refs_in_scope<'a>(
    fields: &'a [Field],
    record: &'a Record,
    prefix: &str,
    out: &mut Vec<EntityRef<'a>>,
) {
    for field in fields {
        let path = format!("{prefix}{}", field.name);
        if matches!(field.ty, FieldType::Int { .. })
            && let Some(FieldRef::Table(table)) = &field.reference
            && let Some(Value::Ref(reference)) = record.get(&field.name)
        {
            out.push(EntityRef {
                path: path.clone(),
                table: table.clone(),
                value: reference,
            });
            continue;
        }
        if let FieldType::Struct(subfields) = &field.ty
            && let Some(Value::Struct(inner)) = record.get(&field.name)
        {
            collect_refs_in_scope(subfields, inner, &format!("{path}."), out);
        }
    }
}

/// Every reference field value in an entity record, including nested structs.
pub fn entity_refs<'a>(layer: &'a EntityLayerDef, record: &'a Record) -> Vec<EntityRef<'a>> {
    let mut out = Vec::new();
    collect_refs_in_scope(&layer.fields, record, "", &mut out);
    out
}

/// The first reference in an entity record (the NPC/item reference on spawn
/// layers).
pub fn entity_first_ref<'a>(
    layer: &'a EntityLayerDef,
    record: &'a Record,
) -> Option<EntityRef<'a>> {
    entity_refs(layer, record).into_iter().next()
}

/// One choice of a filtered table lookup (`FieldLookup`), resolved against
/// the project's records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookupEntry {
    pub key: Key,
    /// Value written to the field: the target's `value_field` when given,
    /// otherwise its locked record id.
    pub value: i64,
    /// Display name from the target schema's `name` role (falls back to key).
    pub label: String,
}

/// Resolves all records of `lookup.table` that match its filter, sorted by
/// record id then key. Schema-driven: the target field and filter come from
/// the map schema and the target table's own schema (for example
/// `enum_flags.ItemType.key = ["Key"]`).
pub fn lookup_entries(project: &Project, lookup: &FieldLookup) -> Vec<LookupEntry> {
    let Some(records) = project.tables.get(&lookup.table) else {
        return Vec::new();
    };
    let target_schema = project.schema(&lookup.table);
    let name_field =
        target_schema.and_then(|schema| schema.fields.iter().find(|field| field.role(&Role::Name)));
    let mut entries = Vec::new();
    for (key, record) in records {
        if let Some(filter) = &lookup.filter {
            let Some(schema) = target_schema else {
                continue;
            };
            if !filter.matches_in_schema(schema, record) {
                continue;
            }
        }
        let value = match &lookup.value_field {
            Some(field_name) => {
                let Some(schema) = target_schema else {
                    continue;
                };
                let Some(field) = schema.fields.iter().find(|field| field.name == *field_name)
                else {
                    continue;
                };
                let Some(value) = record.get(field_name) else {
                    continue;
                };
                let Some(value) = field_value_i32(schema, field, value) else {
                    continue;
                };
                i64::from(value)
            }
            None => project
                .lock
                .table(&lookup.table)
                .and_then(|lock| lock.id_of(key))
                .map_or(-1, i64::from),
        };
        let label = name_field
            .and_then(|field| record.get(&field.name))
            .and_then(|value| match value {
                Value::Str(text) if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_else(|| key.as_str().to_owned());
        entries.push(LookupEntry {
            key: key.clone(),
            value,
            label,
        });
    }
    entries.sort_by(|left, right| {
        let left_id = project
            .lock
            .table(&lookup.table)
            .and_then(|lock| lock.id_of(&left.key));
        let right_id = project
            .lock
            .table(&lookup.table)
            .and_then(|lock| lock.id_of(&right.key));
        left_id
            .unwrap_or(u32::MAX)
            .cmp(&right_id.unwrap_or(u32::MAX))
            .then_with(|| left.key.as_str().cmp(right.key.as_str()))
    });
    entries
}

/// The facing direction (0 Down, 1 Left, 2 Up, 3 Right) of an entity record
/// whose active schema field carries the `direction` role. Static NPC spawns
/// carry that role on their per-case time field
/// (`eo-verity server/src/game/Npccontrol.cpp:88-94`).
pub fn entity_direction(layer: &EntityLayerDef, record: &Record) -> Option<u8> {
    for field in &layer.fields {
        if !field
            .roles_for(record)
            .iter()
            .any(|role| matches!(role, Role::Direction))
        {
            continue;
        }
        let value = record.get(&field.name).and_then(value_i32)?;
        return u8::try_from(value).ok().filter(|value| *value < 4);
    }
    None
}

/// A sign's decoded title and message, using the canonical `string_data` and
/// `title_length` fields.
///
/// EMF signs store the text as one Windows-1252 string with the first decoded
/// byte being the EO-encoded title length. The schema layout splits that byte
/// into `title_length` (a `char`) and the remaining text into `string_data`;
/// the client reads the same bytes as one `DeobfuscateString` and takes the
/// first byte as the title length (`eo-verity client/game-0.3.29k/
/// Mapprotection.cpp:435-450`, `Packetcontrols.cpp:638-685`,
/// `Sys_mouse.cpp:3255-3273`). CP1252 is single-byte so character count equals
/// byte count for encodable text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignText {
    pub title: String,
    pub message: String,
    pub raw: Option<(String, i32)>,
}

pub fn sign_text(record: &Record) -> SignText {
    let string_data = match record.get("string_data") {
        Some(Value::Str(text)) => text.clone(),
        _ => String::new(),
    };
    let title_length = record_i32(record, "title_length").unwrap_or(0);
    let char_count = string_data.chars().count();
    if title_length < 0 || title_length as usize > char_count {
        SignText {
            title: String::new(),
            message: String::new(),
            raw: Some((string_data, title_length)),
        }
    } else {
        let split = string_data
            .char_indices()
            .nth(title_length as usize)
            .map_or(string_data.len(), |(index, _)| index);
        SignText {
            title: string_data[..split].to_owned(),
            message: string_data[split..].to_owned(),
            raw: None,
        }
    }
}

pub fn sign_title(record: &Record) -> String {
    let text = sign_text(record);
    if !text.title.is_empty() {
        return text.title;
    }
    if let Some((raw, title_length)) = text.raw {
        let count = usize::try_from(title_length.max(0)).unwrap_or(0);
        return raw.chars().take(count).collect();
    }
    String::new()
}

/// Builds one entity layer record from schema defaults plus named values.
pub fn entity_record(schema: &Schema, layer_key: &str, values: &[(&str, Value)]) -> Record {
    let Some(layer) = schema.entity_layer(layer_key) else {
        return Record::new();
    };
    // Build defaults through the schema-aware helper so reference fields default to
    // `Ref(None)` rather than `Int(0)`, matching what record TOML parsing produces.
    let mut record = crate::record::toml::default_record_for_fields(&layer.fields, schema);
    for (name, value) in values {
        if record.contains_key(*name) {
            record.insert((*name).to_owned(), value.clone());
        }
    }
    record
}

/// The display name of a map from its header's `name`-role field.
pub fn map_name<'a>(document: &'a MapDocument, schema: &'a Schema) -> &'a str {
    let field = header_field(schema, &Role::Name).or_else(|| schema.field("name"));
    field
        .and_then(|field| document.header.get(&field.name))
        .and_then(|value| match value {
            Value::Str(text) => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or("")
}

/// The map header's width field: the highest valid X coordinate, not the
/// number of tiles (`validate.rs` `map_in_bounds` accepts `x <= width`; the
/// client `Mapprotection.cpp:534` does the same).
pub fn map_width(document: &MapDocument, _schema: &Schema) -> i32 {
    record_int_or(&document.header, "width", 0)
}

/// The map header's height field: the highest valid Y coordinate, not the
/// number of tiles.
pub fn map_height(document: &MapDocument, _schema: &Schema) -> i32 {
    record_int_or(&document.header, "height", 0)
}

/// The map's size in tiles (columns, rows). The stored header values are the
/// highest coordinates, so the tile counts are one more than `map_width` and
/// `map_height`. Use this helper wherever a map size is shown or iterated as
/// tiles.
pub fn map_tile_size(document: &MapDocument, schema: &Schema) -> (i32, i32) {
    (
        map_width(document, schema).max(-1).saturating_add(1),
        map_height(document, schema).max(-1).saturating_add(1),
    )
}

/// Map name for UI display, falling back to plain text such as `Unnamed map 2`
/// when the header name is empty (never the raw `map_0002` key).
pub fn map_display_name(key: &Key, document: &MapDocument, schema: &Schema) -> String {
    let trimmed = map_name(document, schema).trim();
    if trimmed.is_empty() {
        crate::keys::plain_map_name(key)
    } else {
        trimmed.to_owned()
    }
}

/// Sets the map name in the header's `name`-role field.
pub fn set_map_name(document: &mut MapDocument, schema: &Schema, name: &str) {
    if let Some(field) = header_field(schema, &Role::Name).or_else(|| schema.field("name")) {
        document
            .header
            .insert(field.name.clone(), Value::Str(name.to_owned()));
    }
}

/// Sets the map header width/height fields.
pub fn set_map_size(document: &mut MapDocument, _schema: &Schema, width: i32, height: i32) {
    document
        .header
        .insert("width".to_owned(), Value::Int(i64::from(width)));
    document
        .header
        .insert("height".to_owned(), Value::Int(i64::from(height)));
}

/// The header fill field of a graphic layer, if it declares `fill_field`.
pub fn layer_fill_field(layer: &crate::schema::GraphicLayerDef) -> Option<&str> {
    layer.fill_field.as_deref()
}

/// The prefill graphic for a graphic layer from the document header.
pub fn layer_fill_tile(document: &MapDocument, layer: &crate::schema::GraphicLayerDef) -> i32 {
    layer
        .fill_field
        .as_deref()
        .and_then(|field| record_i32(&document.header, field))
        .unwrap_or(0)
}

/// Where a player reappears on this map, or `None` when the relog position is
/// unset (`0, 0`) or outside the map. The server's `GetRelogCoords` treats
/// those as no position (`eo-verity server/src/game/Mapcontrol.cpp:339-355`).
pub fn map_relog_position(document: &MapDocument, schema: &Schema) -> Option<(i32, i32)> {
    let find = |role: &crate::schema::Role| {
        schema
            .fields
            .iter()
            .find(|field| !field.reserved && field.role(role))
    };
    let x_field = find(&crate::schema::Role::MapRelogX)?;
    let y_field = find(&crate::schema::Role::MapRelogY)?;
    let x = record_i32(&document.header, &x_field.name)?;
    let y = record_i32(&document.header, &y_field.name)?;
    if x == 0 && y == 0 {
        return None;
    }
    let width = map_width(document, schema);
    let height = map_height(document, schema);
    if width < 0 || height < 0 || x < 0 || y < 0 || x > width || y > height {
        return None;
    }
    Some((x, y))
}

/// The map's tile-spec grid layer and value at a tile.
pub fn spec_grid<'a, 's>(
    document: &'a MapDocument,
    schema: &'s Schema,
) -> Option<(&'s GridLayerDef, &'a GridLayer)> {
    let layer = spec_grid_def(schema)?;
    let grid = document.grid_layers.get(&layer.key)?;
    Some((layer, grid))
}

pub fn spec_value_at<'a>(
    document: &'a MapDocument,
    schema: &Schema,
    x: i32,
    y: i32,
) -> Option<&'a Value> {
    let (_, grid) = spec_grid(document, schema)?;
    grid.rows
        .iter()
        .find(|row| row.y == y)
        .and_then(|row| row.tiles.iter().find(|tile| tile.x == x))
        .map(|tile| &tile.value)
}

pub fn spec_i32_at(document: &MapDocument, schema: &Schema, x: i32, y: i32) -> Option<i32> {
    let layer = spec_grid_def(schema)?;
    let value = spec_value_at(document, schema, x, y)?;
    Some(enum_value_i32(schema, &layer.enum_name, value))
}

/// Records of an entity layer at `(x, y)`, in record order.
pub fn entity_records_at<'a>(
    document: &'a MapDocument,
    schema: &Schema,
    role: &str,
    tile: (i32, i32),
) -> Vec<&'a Record> {
    let Some(layer) = entity_layer_by_role(schema, role) else {
        return Vec::new();
    };
    entity_layer_records(document, &layer.key)
        .iter()
        .filter(|record| entity_coord(&layer.fields, record) == Some(tile))
        .collect()
}

/// Stored graphic value at `(x, y)` on a graphic layer, or `None` when no
/// explicit tile entry exists.
pub fn graphic_cell(document: &MapDocument, layer: &str, x: i32, y: i32) -> Option<i32> {
    let layer = document.graphic_layers.get(layer)?;
    let row = layer.rows.iter().find(|row| row.y == y)?;
    row.tiles
        .iter()
        .find(|tile| tile.x == x)
        .map(|tile| tile.graphic)
}

/// Sets or removes one graphic cell, keeping rows and tiles in canonical
/// row/x order for deterministic TOML.
pub fn set_graphic_cell(
    document: &mut MapDocument,
    layer: &str,
    x: i32,
    y: i32,
    value: Option<i32>,
) {
    let Some(layer) = document.graphic_layers.get_mut(layer) else {
        return;
    };
    match value {
        Some(graphic) => {
            let row_index = match layer.rows.iter().position(|row| row.y == y) {
                Some(index) => index,
                None => {
                    let index = layer.rows.partition_point(|row| row.y < y);
                    layer.rows.insert(
                        index,
                        GraphicRow {
                            y,
                            tiles: Vec::new(),
                        },
                    );
                    index
                }
            };
            let row = &mut layer.rows[row_index];
            match row.tiles.iter_mut().find(|tile| tile.x == x) {
                Some(tile) => tile.graphic = graphic,
                None => {
                    let index = row.tiles.partition_point(|tile| tile.x < x);
                    row.tiles.insert(index, GraphicTile { x, graphic });
                }
            }
        }
        None => {
            if let Some(row_index) = layer.rows.iter().position(|row| row.y == y) {
                let row = &mut layer.rows[row_index];
                row.tiles.retain(|tile| tile.x != x);
                if row.tiles.is_empty() {
                    layer.rows.remove(row_index);
                }
            }
        }
    }
}

/// Sets or clears many graphic cells in one pass, keeping canonical row and
/// tile order. Used by the bulk Fill Bucket command so a full-map fill does
/// not touch each row's tile vector once per tile.
pub fn set_graphic_cells(
    document: &mut MapDocument,
    layer: &str,
    cells: &[(i32, i32, Option<i32>)],
) {
    let Some(layer) = document.graphic_layers.get_mut(layer) else {
        return;
    };
    let mut by_row: std::collections::BTreeMap<i32, Vec<(i32, Option<i32>)>> =
        std::collections::BTreeMap::new();
    for &(x, y, value) in cells {
        by_row.entry(y).or_default().push((x, value));
    }
    for (y, mut updates) in by_row {
        updates.sort_by_key(|(x, _)| *x);
        // A later write for the same coordinate wins.
        let mut deduped: Vec<(i32, Option<i32>)> = Vec::with_capacity(updates.len());
        for (x, value) in updates {
            if let Some(last) = deduped.last_mut()
                && last.0 == x
            {
                last.1 = value;
            } else {
                deduped.push((x, value));
            }
        }
        let row_index = layer.rows.iter().position(|row| row.y == y);
        if let Some(index) = row_index {
            let existing = std::mem::take(&mut layer.rows[index].tiles);
            let mut merged = Vec::with_capacity(existing.len() + deduped.len());
            let mut old_iter = existing.into_iter().peekable();
            let mut new_iter = deduped.into_iter().peekable();
            loop {
                match (old_iter.peek(), new_iter.peek()) {
                    (Some(old), Some(new)) if old.x < new.0 => {
                        let old = old_iter.next().expect("peeked");
                        merged.push(old);
                    }
                    (Some(old), Some(new)) if old.x == new.0 => {
                        let old = old_iter.next().expect("peeked");
                        let (_, value) = new_iter.next().expect("peeked");
                        if let Some(graphic) = value {
                            merged.push(GraphicTile { x: old.x, graphic });
                        }
                    }
                    (_, Some(_)) => {
                        let (x, value) = new_iter.next().expect("peeked");
                        if let Some(graphic) = value {
                            merged.push(GraphicTile { x, graphic });
                        }
                    }
                    (Some(_), None) => {
                        let old = old_iter.next().expect("peeked");
                        merged.push(old);
                    }
                    (None, None) => break,
                }
            }
            if merged.is_empty() {
                layer.rows.remove(index);
            } else {
                layer.rows[index].tiles = merged;
            }
        } else {
            let tiles: Vec<GraphicTile> = deduped
                .into_iter()
                .filter_map(|(x, value)| value.map(|graphic| GraphicTile { x, graphic }))
                .collect();
            if !tiles.is_empty() {
                let index = layer.rows.partition_point(|row| row.y < y);
                layer.rows.insert(index, GraphicRow { y, tiles });
            }
        }
    }
}

/// Stored enum value at `(x, y)` on a grid layer, or `None` when there is no
/// tile entry.
pub fn grid_cell(document: &MapDocument, layer: &str, x: i32, y: i32) -> Option<Value> {
    let layer = document.grid_layers.get(layer)?;
    let row = layer.rows.iter().find(|row| row.y == y)?;
    row.tiles
        .iter()
        .find(|tile| tile.x == x)
        .map(|tile| tile.value.clone())
}

/// Sets or removes one grid cell, keeping rows and tiles in canonical order.
pub fn set_grid_cell(
    document: &mut MapDocument,
    layer: &str,
    x: i32,
    y: i32,
    value: Option<Value>,
) {
    let Some(layer) = document.grid_layers.get_mut(layer) else {
        return;
    };
    match value {
        Some(value) => {
            let row_index = match layer.rows.iter().position(|row| row.y == y) {
                Some(index) => index,
                None => {
                    let index = layer.rows.partition_point(|row| row.y < y);
                    layer.rows.insert(
                        index,
                        GridRow {
                            y,
                            tiles: Vec::new(),
                        },
                    );
                    index
                }
            };
            let row = &mut layer.rows[row_index];
            match row.tiles.iter_mut().find(|tile| tile.x == x) {
                Some(tile) => tile.value = value,
                None => {
                    let index = row.tiles.partition_point(|tile| tile.x < x);
                    row.tiles.insert(index, GridTile { x, value });
                }
            }
        }
        None => {
            if let Some(row_index) = layer.rows.iter().position(|row| row.y == y) {
                let row = &mut layer.rows[row_index];
                row.tiles.retain(|tile| tile.x != x);
                if row.tiles.is_empty() {
                    layer.rows.remove(row_index);
                }
            }
        }
    }
}

/// Sets or clears many grid cells in one pass, keeping canonical row and tile
/// order (the bulk counterpart of [`set_grid_cell`]).
pub fn set_grid_cells(
    document: &mut MapDocument,
    layer: &str,
    cells: &[(i32, i32, Option<Value>)],
) {
    let Some(layer) = document.grid_layers.get_mut(layer) else {
        return;
    };
    let mut by_row: std::collections::BTreeMap<i32, Vec<(i32, Option<Value>)>> =
        std::collections::BTreeMap::new();
    for (x, y, value) in cells {
        by_row.entry(*y).or_default().push((*x, value.clone()));
    }
    for (y, mut updates) in by_row {
        updates.sort_by_key(|(x, _)| *x);
        let mut deduped: Vec<(i32, Option<Value>)> = Vec::with_capacity(updates.len());
        for (x, value) in updates {
            if let Some(last) = deduped.last_mut()
                && last.0 == x
            {
                last.1 = value;
            } else {
                deduped.push((x, value));
            }
        }
        let row_index = layer.rows.iter().position(|row| row.y == y);
        if let Some(index) = row_index {
            let existing = std::mem::take(&mut layer.rows[index].tiles);
            let mut merged = Vec::with_capacity(existing.len() + deduped.len());
            let mut old_iter = existing.into_iter().peekable();
            let mut new_iter = deduped.into_iter().peekable();
            loop {
                match (old_iter.peek(), new_iter.peek()) {
                    (Some(old), Some(new)) if old.x < new.0 => {
                        let old = old_iter.next().expect("peeked");
                        merged.push(old);
                    }
                    (Some(old), Some(new)) if old.x == new.0 => {
                        let old = old_iter.next().expect("peeked");
                        let (_, value) = new_iter.next().expect("peeked");
                        if let Some(value) = value {
                            merged.push(GridTile { x: old.x, value });
                        }
                    }
                    (_, Some(_)) => {
                        let (x, value) = new_iter.next().expect("peeked");
                        if let Some(value) = value {
                            merged.push(GridTile { x, value });
                        }
                    }
                    (Some(_), None) => {
                        let old = old_iter.next().expect("peeked");
                        merged.push(old);
                    }
                    (None, None) => break,
                }
            }
            if merged.is_empty() {
                layer.rows.remove(index);
            } else {
                layer.rows[index].tiles = merged;
            }
        } else {
            let tiles: Vec<GridTile> = deduped
                .into_iter()
                .filter_map(|(x, value)| value.map(|value| GridTile { x, value }))
                .collect();
            if !tiles.is_empty() {
                let index = layer.rows.partition_point(|row| row.y < y);
                layer.rows.insert(index, GridRow { y, tiles });
            }
        }
    }
}

/// Entity records at `(x, y)` of one entity layer, in record order.
pub fn entity_cell_records(
    document: &MapDocument,
    layer: &EntityLayerDef,
    x: i32,
    y: i32,
) -> Vec<Record> {
    document
        .entity_layers
        .get(&layer.key)
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .filter(|record| entity_coord(&layer.fields, record) == Some((x, y)))
        .cloned()
        .collect()
}

/// Replaces all entity records at `(x, y)` with `records`, inserted at
/// `index` after the existing tile records are removed.
pub fn set_entity_cell_records(
    document: &mut MapDocument,
    layer: &EntityLayerDef,
    x: i32,
    y: i32,
    records: Vec<(usize, Record)>,
) {
    let Some(list) = document.entity_layers.get_mut(&layer.key) else {
        return;
    };
    list.retain(|record| entity_coord(&layer.fields, record) != Some((x, y)));
    let mut indexed = records;
    indexed.sort_by_key(|(index, _)| *index);
    for (index, record) in indexed {
        let at = index.min(list.len());
        list.insert(at, record);
    }
}

/// Writes the top-level `coord_x` / `coord_y` fields of an entity record.
pub fn set_entity_coord(layer: &EntityLayerDef, record: &mut Record, x: i32, y: i32) {
    for field in &layer.fields {
        if field
            .roles
            .iter()
            .any(|role| matches!(role, Role::CoordX(_)))
        {
            record.insert(field.name.clone(), Value::Int(i64::from(x)));
        } else if field
            .roles
            .iter()
            .any(|role| matches!(role, Role::CoordY(_)))
        {
            record.insert(field.name.clone(), Value::Int(i64::from(y)));
        }
    }
}

/// The field carrying the amount/quantity of one entity layer, if any.
pub fn entity_amount_field(layer: &EntityLayerDef) -> Option<&Field> {
    layer
        .fields
        .iter()
        .find(|field| field.role(&Role::Amount))
        .or_else(|| layer.fields.iter().find(|field| field.name == "amount"))
}

/// Position of an entity record at `(layer key, index)`.
pub fn entity_record_coord(
    document: &MapDocument,
    schema: &Schema,
    layer_key: &str,
    index: usize,
) -> Option<(i32, i32)> {
    let layer = schema.entity_layer(layer_key)?;
    let record = entity_layer_records(document, layer_key).get(index)?;
    entity_coord(&layer.fields, record)
}

/// Entity amount field: the field carrying the `amount` role, or `amount`.
pub fn entity_amount(layer: &EntityLayerDef, record: &Record) -> i32 {
    let field = layer
        .fields
        .iter()
        .find(|field| field.role(&Role::Amount))
        .or_else(|| layer.fields.iter().find(|field| field.name == "amount"));
    field
        .and_then(|field| record.get(&field.name))
        .and_then(value_i32)
        .unwrap_or(1)
}

fn parse_record_table(
    schema: &Schema,
    fields: &[Field],
    table: &::toml::Table,
    source: &str,
    section: Option<&str>,
    prefix: &str,
) -> Result<Record, MapTomlError> {
    let mut warnings = Vec::new();
    parse_record(
        fields,
        schema,
        table,
        source,
        section,
        prefix,
        &mut warnings,
        None,
    )
    .map_err(|error| MapTomlError::invalid(error.to_string()))
}

fn parse_enum_value(
    value: &::toml::Value,
    enum_name: &str,
    schema: &Schema,
    layer: &str,
) -> Result<Value, MapTomlError> {
    match value {
        ::toml::Value::String(text) => {
            let definition = schema.enum_def(enum_name).ok_or_else(|| {
                MapTomlError::invalid(format!("unknown enum `{enum_name}` for layer `{layer}`"))
            })?;
            if definition.value(text).is_some() {
                Ok(Value::Enum(text.clone()))
            } else {
                Err(MapTomlError::invalid(format!(
                    "`{text}` is not a value of enum `{enum_name}`"
                )))
            }
        }
        ::toml::Value::Integer(number) => {
            let definition = schema.enum_def(enum_name).ok_or_else(|| {
                MapTomlError::invalid(format!("unknown enum `{enum_name}` for layer `{layer}`"))
            })?;
            Ok(match definition.variant(*number) {
                Some(variant) => Value::Enum(variant.to_owned()),
                None => Value::Int(*number),
            })
        }
        _ => Err(MapTomlError::invalid(format!(
            "layer `{layer}`: expected enum name or integer"
        ))),
    }
}

fn parse_sign_record(
    schema: &Schema,
    layer: &EntityLayerDef,
    table: &::toml::Table,
    source: &str,
    prefix: &str,
) -> Result<Record, MapTomlError> {
    let mut table = table.clone();
    if table.contains_key("title") || table.contains_key("message") {
        let title = table
            .remove("title")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        let message = table
            .remove("message")
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_default();
        let title_length = i64::try_from(title.chars().count())
            .map_err(|_| MapTomlError::invalid(format!("{prefix}title_length out of range")))?;
        table.insert(
            "string_data".to_owned(),
            ::toml::Value::String(format!("{title}{message}")),
        );
        table.insert(
            "title_length".to_owned(),
            ::toml::Value::Integer(title_length),
        );
    }
    parse_record_table(
        schema,
        &layer.fields,
        &table,
        source,
        Some(&layer.key),
        prefix,
    )
}

fn write_fields(out: &mut String, fields: &[Field], record: &Record, schema: &Schema) {
    for field in fields {
        let value = record
            .get(&field.name)
            .cloned()
            .unwrap_or_else(|| type_default(&field.ty, schema));
        out.push_str(&emit_key(&field.name));
        out.push_str(" = ");
        emit_value(out, &value);
        out.push('\n');
    }
}

fn write_sign_record(out: &mut String, layer: &EntityLayerDef, record: &Record, schema: &Schema) {
    let field_names: Vec<&str> = layer
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let string_data = match record.get("string_data") {
        Some(Value::Str(text)) => text.clone(),
        _ => String::new(),
    };
    let title_length = match record.get("title_length") {
        Some(Value::Int(value)) => *value,
        _ => 0,
    };
    let char_count = string_data.chars().count() as i64;
    let split = (0..=char_count).contains(&title_length);
    // Emit x and y first (when present), then the sign text in the canonical
    // title/message split or the raw title_length/string_data fallback.
    if field_names.contains(&"x")
        && let Some(value) = record.get("x")
    {
        out.push_str("x = ");
        emit_value(out, value);
        out.push('\n');
    }
    if field_names.contains(&"y")
        && let Some(value) = record.get("y")
    {
        out.push_str("y = ");
        emit_value(out, value);
        out.push('\n');
    }
    if split {
        let length = title_length as usize;
        let split_at = string_data
            .char_indices()
            .nth(length)
            .map_or(string_data.len(), |(index, _)| index);
        let title = &string_data[..split_at];
        let message = &string_data[split_at..];
        out.push_str("title = ");
        emit_string(out, title);
        out.push('\n');
        out.push_str("message = ");
        emit_string(out, message);
        out.push('\n');
    } else {
        out.push_str("title_length = ");
        out.push_str(&title_length.to_string());
        out.push('\n');
        out.push_str("string_data = ");
        emit_string(out, &string_data);
        out.push('\n');
    }
    for field in &layer.fields {
        if matches!(
            field.name.as_str(),
            "x" | "y" | "string_data" | "title_length"
        ) {
            continue;
        }
        let value = record
            .get(&field.name)
            .cloned()
            .unwrap_or_else(|| type_default(&field.ty, schema));
        out.push_str(&emit_key(&field.name));
        out.push_str(" = ");
        emit_value(out, &value);
        out.push('\n');
    }
}

fn write_grid_rows(out: &mut String, rows: &[GridRow]) {
    if rows.is_empty() {
        out.push_str("rows = []\n");
        return;
    }
    out.push_str("rows = [\n");
    for row in rows {
        out.push_str("  { y = ");
        out.push_str(&row.y.to_string());
        out.push_str(", tiles = [");
        for (index, tile) in row.tiles.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            out.push_str(&format!("[{}", tile.x));
            out.push_str(", ");
            emit_value(out, &tile.value);
            out.push(']');
        }
        out.push_str("] },\n");
    }
    out.push_str("]\n");
}

fn emit_value(out: &mut String, value: &Value) {
    match value {
        Value::Int(number) => out.push_str(&number.to_string()),
        Value::Str(text) => emit_string(out, text),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Enum(variant) => emit_string(out, variant),
        Value::List(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                emit_value(out, value);
            }
            out.push(']');
        }
        Value::Struct(record) => {
            out.push_str("{ ");
            for (index, (key, value)) in record.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                out.push_str(&emit_key(key));
                out.push_str(" = ");
                emit_value(out, value);
            }
            out.push_str(" }");
        }
        Value::Ref(reference) => emit_ref(out, reference),
    }
}

fn start_section(out: &mut String, header: &str) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(header);
    out.push('\n');
}

enum GridLayerValue {
    Layer(Vec<GridRow>),
}

enum GraphicLayerValue {
    Layer(Vec<GraphicRow>),
}

fn parse_grid_layer_value(value: Option<&Value>) -> Option<GridLayerValue> {
    let Some(Value::Struct(outer)) = value else {
        return None;
    };
    let Some(Value::List(rows)) = outer.get("rows") else {
        return None;
    };
    let mut out = Vec::new();
    for row in rows {
        let Value::Struct(row) = row else {
            continue;
        };
        let y = match row.get("y") {
            Some(Value::Int(value)) => i32::try_from(*value).ok()?,
            _ => continue,
        };
        let mut tiles = Vec::new();
        if let Some(Value::List(raw_tiles)) = row.get("tiles") {
            for tile in raw_tiles {
                let Value::Struct(tile) = tile else {
                    continue;
                };
                let x = match tile.get("x") {
                    Some(Value::Int(value)) => i32::try_from(*value).ok()?,
                    _ => continue,
                };
                let Some((_, value)) = tile.iter().find(|(name, _)| name.as_str() != "x") else {
                    continue;
                };
                tiles.push(GridTile {
                    x,
                    value: value.clone(),
                });
            }
        }
        out.push(GridRow { y, tiles });
    }
    Some(GridLayerValue::Layer(out))
}

fn grid_layer_value(field: &str, grid: GridLayer) -> Value {
    let rows = grid
        .rows
        .into_iter()
        .map(|row| {
            let tiles = row
                .tiles
                .into_iter()
                .map(|tile| {
                    let mut tile_record = Record::new();
                    tile_record.insert("x".to_owned(), Value::Int(i64::from(tile.x)));
                    tile_record.insert(field.to_owned(), tile.value);
                    Value::Struct(tile_record)
                })
                .collect();
            let mut row_record = Record::new();
            row_record.insert("y".to_owned(), Value::Int(i64::from(row.y)));
            row_record.insert("tiles".to_owned(), Value::List(tiles));
            Value::Struct(row_record)
        })
        .collect();
    let mut outer = Record::new();
    outer.insert("rows".to_owned(), Value::List(rows));
    Value::Struct(outer)
}

fn parse_graphic_layer_value(value: Option<&Value>) -> Option<GraphicLayerValue> {
    let Some(Value::Struct(outer)) = value else {
        return None;
    };
    let Some(Value::List(rows)) = outer.get("rows") else {
        return None;
    };
    let mut out = Vec::new();
    for row in rows {
        let Value::Struct(row) = row else {
            continue;
        };
        let y = match row.get("y") {
            Some(Value::Int(value)) => i32::try_from(*value).ok()?,
            _ => continue,
        };
        let mut tiles = Vec::new();
        if let Some(Value::List(raw_tiles)) = row.get("tiles") {
            for tile in raw_tiles {
                let Value::Struct(tile) = tile else {
                    continue;
                };
                let x = match tile.get("x") {
                    Some(Value::Int(value)) => i32::try_from(*value).ok()?,
                    _ => continue,
                };
                let graphic = match tile.get("graphic") {
                    Some(Value::Int(value)) => i32::try_from(*value).ok()?,
                    _ => continue,
                };
                tiles.push(GraphicTile { x, graphic });
            }
        }
        out.push(GraphicRow { y, tiles });
    }
    Some(GraphicLayerValue::Layer(out))
}

fn graphic_layer_value(layer: GraphicLayer) -> Value {
    let rows = layer
        .rows
        .into_iter()
        .map(|row| {
            let tiles = row
                .tiles
                .into_iter()
                .map(|tile| {
                    let mut tile_record = Record::new();
                    tile_record.insert("x".to_owned(), Value::Int(i64::from(tile.x)));
                    tile_record.insert("graphic".to_owned(), Value::Int(i64::from(tile.graphic)));
                    Value::Struct(tile_record)
                })
                .collect();
            let mut row_record = Record::new();
            row_record.insert("y".to_owned(), Value::Int(i64::from(row.y)));
            row_record.insert("tiles".to_owned(), Value::List(tiles));
            Value::Struct(row_record)
        })
        .collect();
    let mut outer = Record::new();
    outer.insert("rows".to_owned(), Value::List(rows));
    Value::Struct(outer)
}

fn row_y_field(layer: &EntityLayerDef) -> Option<&Field> {
    layer
        .fields
        .iter()
        .find(|field| {
            field
                .roles
                .iter()
                .any(|role| matches!(role, Role::CoordY(_)))
        })
        .or_else(|| layer.fields.iter().find(|field| field.name == "y"))
}

fn flatten_entity_rows(schema: &Schema, layer: &EntityLayerDef, value: &Value) -> Vec<Record> {
    let Value::Struct(outer) = value else {
        return Vec::new();
    };
    let Some(Value::List(rows)) = outer.get("rows") else {
        return Vec::new();
    };
    let y_field = row_y_field(layer);
    let y_name = y_field.map(|field| field.name.as_str()).unwrap_or("y");
    let mut out = Vec::new();
    for row in rows {
        let Value::Struct(row) = row else {
            continue;
        };
        let y = match row.get(y_name) {
            Some(Value::Int(value)) => *value,
            _ => 0,
        };
        let Some(Value::List(tiles)) = row.get("tiles") else {
            continue;
        };
        for tile in tiles {
            let Value::Struct(tile) = tile else {
                continue;
            };
            let mut record = Record::new();
            for field in &layer.fields {
                let value = if field.name == y_name {
                    Value::Int(y)
                } else {
                    tile.get(&field.name)
                        .cloned()
                        .unwrap_or_else(|| type_default(&field.ty, schema))
                };
                record.insert(field.name.clone(), value);
            }
            out.push(record);
        }
    }
    out
}

fn entity_rows_value(schema: &Schema, layer: &EntityLayerDef, records: &[Record]) -> Value {
    let y_name = row_y_field(layer)
        .map(|field| field.name.clone())
        .unwrap_or_else(|| "y".to_owned());
    let tile_fields: Vec<Field> = layer
        .fields
        .iter()
        .filter(|field| field.name != y_name)
        .cloned()
        .collect();
    let mut rows: Vec<Value> = Vec::new();
    let mut current_y: Option<i64> = None;
    let mut current_tiles: Vec<Value> = Vec::new();
    let flush = |rows: &mut Vec<Value>, y: i64, tiles: &mut Vec<Value>| {
        if tiles.is_empty() {
            return;
        }
        let mut row = Record::new();
        row.insert(y_name_of(&tile_fields, &y_name), Value::Int(y));
        row.insert("tiles".to_owned(), Value::List(std::mem::take(tiles)));
        rows.push(Value::Struct(row));
    };
    for record in records {
        let y = match record.get(&y_name) {
            Some(Value::Int(value)) => *value,
            _ => 0,
        };
        if current_y != Some(y) {
            if let Some(previous) = current_y {
                flush(&mut rows, previous, &mut current_tiles);
            }
            current_y = Some(y);
        }
        let mut tile = Record::new();
        for field in &tile_fields {
            let value = record
                .get(&field.name)
                .cloned()
                .unwrap_or_else(|| type_default(&field.ty, schema));
            tile.insert(field.name.clone(), value);
        }
        current_tiles.push(Value::Struct(tile));
    }
    if let Some(previous) = current_y {
        flush(&mut rows, previous, &mut current_tiles);
    }
    let mut outer = Record::new();
    outer.insert("rows".to_owned(), Value::List(rows));
    Value::Struct(outer)
}

fn y_name_of(_fields: &[Field], y_name: &str) -> String {
    y_name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::presets;

    #[test]
    fn tile_size_is_one_more_than_the_stored_highest_coordinate() {
        let schema = presets::load_table(presets::DEFAULT_PRESET, "maps").expect("maps schema");
        let mut map = MapDocument::empty(&schema);
        set_map_size(&mut map, &schema, 49, 49);
        assert_eq!(map_width(&map, &schema), 49);
        assert_eq!(map_height(&map, &schema), 49);
        assert_eq!(map_tile_size(&map, &schema), (50, 50));
        set_map_size(&mut map, &schema, 0, 0);
        assert_eq!(map_tile_size(&map, &schema), (1, 1));
    }

    #[test]
    fn explicit_zero_tiles_stay_distinct_from_absent_in_toml_and_edits() {
        let schema = presets::load_table(presets::DEFAULT_PRESET, "maps").expect("maps schema");
        let mut map = MapDocument::empty(&schema);
        set_map_name(&mut map, &schema, "Zero Test");
        set_map_size(&mut map, &schema, 3, 0);
        map.header.insert("fill_tile".to_owned(), Value::Int(11));
        set_graphic_cell(&mut map, "ground", 0, 0, Some(7));
        set_graphic_cell(&mut map, "ground", 1, 0, Some(0));
        assert_eq!(graphic_cell(&map, "ground", 0, 0), Some(7));
        assert_eq!(graphic_cell(&map, "ground", 1, 0), Some(0));
        assert_eq!(graphic_cell(&map, "ground", 2, 0), None);

        let text = map.to_toml(&schema);
        assert!(
            text.contains("zeros = [1]"),
            "explicit 0 serializes: {text}"
        );
        let loaded = MapDocument::from_toml(&schema, &text).expect("map TOML reloads");
        assert_eq!(graphic_cell(&loaded, "ground", 0, 0), Some(7));
        assert_eq!(graphic_cell(&loaded, "ground", 1, 0), Some(0));
        assert_eq!(graphic_cell(&loaded, "ground", 2, 0), None);
        let canonical = loaded.to_toml(&schema);
        let reloaded = MapDocument::from_toml(&schema, &canonical).expect("canonical map reloads");
        assert_eq!(
            reloaded.to_toml(&schema),
            canonical,
            "explicit zeros round-trip canonically"
        );

        set_graphic_cells(
            &mut map,
            "ground",
            &[(0, 1, Some(0)), (1, 1, Some(5)), (2, 1, None)],
        );
        assert_eq!(graphic_cell(&map, "ground", 0, 1), Some(0));
        assert_eq!(graphic_cell(&map, "ground", 1, 1), Some(5));
        assert_eq!(graphic_cell(&map, "ground", 2, 1), None);
        set_graphic_cell(&mut map, "ground", 0, 1, None);
        assert_eq!(graphic_cell(&map, "ground", 0, 1), None);
    }
}
