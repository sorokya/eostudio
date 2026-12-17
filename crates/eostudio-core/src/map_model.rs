//! Generic schema-driven map model and canonical map TOML (M7 A1, D37).
//!
//! A map document holds header values, grid layers (for example tile specs),
//! ordered graphic layers and entity records, all keyed by the map schema's
//! names. The EMF binary codec in `eostudio-formats` encodes the document's
//! synthetic record through the schema's single-document `layouts.emf`.
//!
//! [`crate::map::ProjectMap`] remains only as a temporary compatibility view
//! for consumers that A2 migrates to this model.

use indexmap::IndexMap;

use crate::keys::Key;
use crate::record::refs::{ids_to_refs_fields, refs_to_ids_fields};
use crate::record::toml::{emit_key, emit_ref, emit_string, parse_record, type_default};
use crate::record::{Record, RefError, Value};
use crate::schema::{EntityLayerDef, Field, Role, Schema};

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
