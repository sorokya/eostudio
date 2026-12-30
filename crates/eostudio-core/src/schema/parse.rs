//! TOML deserialisation and schema validation.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use indexmap::IndexMap;
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use toml::Spanned;

use super::error::{
    SchemaError, SchemaErrorKind, SchemaErrors, SchemaWarning, SchemaWarningKind, location,
};
use super::model::{
    Anchor, AnimationRule, ArrayCount, Attachment, ClientStringSchema, Condition, ConditionValue,
    DefaultValue, DrawPass, ENTITY_LAYER_ROLES, ENUM_ATTR_NAMES, EQUIP_SLOT_ATTR_VALUES,
    EditorHints, Encoding, EntityLayerDef, EntityRequirement, EnumAttrValue, EnumDef, Field,
    FieldCase, FieldLookup, FieldRef, FieldType, GRID_LAYER_ROLE_SPEC, GraphicLayerDef,
    GridLayerDef, GroupHints, Header, HeaderItem, HeaderRole, Layout, LayoutItem, LayoutKind,
    LengthPrefix, MapSchema, NamedEncoding, PAPERDOLL_ATTR_VALUES, PREVIEW_ATTR_VALUES, Role,
    ScalarEncoding, Schema, StringDerived, StringEncoding, StringGroupColumn, StringGroupDef,
    StringGroupLayout, StringLayout, StringLength, StringTableDef, TextLength, TextTransform,
};

type RawEnumFlags = IndexMap<String, Spanned<IndexMap<String, Spanned<Vec<Spanned<String>>>>>>;
type RawEnumAttrs =
    IndexMap<String, Spanned<IndexMap<String, Spanned<IndexMap<String, Spanned<toml::Value>>>>>>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSchema {
    table: Spanned<String>,
    #[serde(default)]
    description: Option<Spanned<String>>,
    #[serde(default)]
    label: Option<Spanned<String>>,
    #[serde(default)]
    singular: Option<Spanned<String>>,
    #[serde(default)]
    icon: Option<Spanned<String>>,
    #[serde(default)]
    attach_to: Option<Spanned<String>>,
    #[serde(default)]
    owner_field: Option<Spanned<String>>,
    #[serde(default)]
    enums: IndexMap<String, Spanned<IndexMap<String, Spanned<i64>>>>,
    #[serde(default)]
    enum_flags: RawEnumFlags,
    #[serde(default)]
    enum_attrs: RawEnumAttrs,
    #[serde(default)]
    fields: Vec<Spanned<RawField>>,
    #[serde(default)]
    groups: IndexMap<String, Spanned<RawGroup>>,
    #[serde(default)]
    layouts: IndexMap<String, Spanned<RawLayout>>,
    #[serde(default)]
    map: Option<Spanned<RawMapSchema>>,
    #[serde(default, rename = "string_tables")]
    string_tables: Vec<Spanned<RawStringTable>>,
    #[serde(default, rename = "string_groups")]
    string_groups: Vec<Spanned<RawStringGroup>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStringTable {
    file: Spanned<String>,
    title: Spanned<String>,
    encoding: Spanned<String>,
    layout: Spanned<String>,
    #[serde(default)]
    delimiter: Option<Spanned<String>>,
    #[serde(default)]
    derived: Option<Spanned<String>>,
    #[serde(default)]
    source: Option<Spanned<String>>,
    #[serde(default)]
    indexed: Option<Spanned<bool>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStringGroup {
    id: Spanned<String>,
    title: Spanned<String>,
    #[serde(default)]
    layout: Option<Spanned<String>>,
    #[serde(default)]
    indexed: Option<Spanned<bool>>,
    #[serde(default)]
    columns: Vec<Spanned<RawStringGroupColumn>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStringGroupColumn {
    language: Spanned<String>,
    file: Spanned<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawMapSchema {
    #[serde(default)]
    graphic_layers: Vec<Spanned<RawGraphicLayer>>,
    #[serde(default)]
    grid_layers: Vec<Spanned<RawGridLayer>>,
    #[serde(default)]
    entity_layers: Vec<Spanned<RawEntityLayer>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGraphicLayer {
    key: Spanned<String>,
    label: Spanned<String>,
    gfx: Spanned<String>,
    #[serde(default)]
    resource_offset: Option<Spanned<i32>>,
    pass: Spanned<String>,
    #[serde(default)]
    order: Option<Spanned<i64>>,
    anchor: Spanned<String>,
    #[serde(default)]
    offset_x: Option<Spanned<i32>>,
    #[serde(default)]
    offset_y: Option<Spanned<i32>>,
    #[serde(default)]
    cell_offset_y: Option<Spanned<i32>>,
    #[serde(default)]
    animation: Option<Spanned<String>>,
    #[serde(default)]
    animation_threshold: Option<Spanned<u32>>,
    #[serde(default)]
    animation_frames: Option<Spanned<u8>>,
    #[serde(default)]
    blend_alpha: Option<Spanned<u8>>,
    #[serde(default)]
    fill_field: Option<Spanned<String>>,
    #[serde(default)]
    icon: Option<Spanned<String>>,
    #[serde(default)]
    spec_hidden: Option<Spanned<bool>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGridLayer {
    key: Spanned<String>,
    label: Spanned<String>,
    #[serde(rename = "enum")]
    enum_name: Spanned<String>,
    #[serde(default)]
    field: Option<Spanned<String>>,
    #[serde(default)]
    role: Option<Spanned<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntityLayer {
    key: Spanned<String>,
    label: Spanned<String>,
    #[serde(default)]
    role: Option<Spanned<String>>,
    #[serde(default)]
    stack: Option<Spanned<bool>>,
    #[serde(default)]
    row_grouped: Option<Spanned<bool>>,
    #[serde(default)]
    requires: Option<Spanned<RawEntityRequirement>>,
    #[serde(default)]
    marker_color: Option<Spanned<String>>,
    #[serde(default)]
    marker_glyph: Option<Spanned<String>>,
    #[serde(default)]
    fields: Vec<Spanned<RawField>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntityRequirement {
    grid: Spanned<String>,
    flag: Spanned<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGroup {
    #[serde(default)]
    help: Option<Spanned<String>>,
    #[serde(default)]
    applies: Option<Spanned<RawCondition>>,
    #[serde(default)]
    detail_label: Option<Spanned<String>>,
    #[serde(default)]
    detail_help: Option<Spanned<String>>,
}

#[derive(Debug, Clone)]
struct RawCondition {
    field: Spanned<String>,
    values: Option<Vec<Spanned<RawConditionValue>>>,
    flag: Option<Spanned<String>>,
}

impl<'de> Deserialize<'de> for RawCondition {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct RawConditionTable {
            field: Spanned<String>,
            #[serde(default)]
            values: Option<Vec<Spanned<RawConditionValue>>>,
            #[serde(default)]
            flag: Option<Spanned<String>>,
        }
        let table = RawConditionTable::deserialize(deserializer)?;
        Ok(RawCondition {
            field: table.field,
            values: table.values,
            flag: table.flag,
        })
    }
}

#[derive(Debug, Clone)]
enum RawConditionValue {
    Label(String),
    Int(i64),
}

impl<'de> Deserialize<'de> for RawConditionValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RawConditionValueVisitor;

        impl Visitor<'_> for RawConditionValueVisitor {
            type Value = RawConditionValue;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an enum label string or an integer")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawConditionValue::Label(value.to_owned()))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawConditionValue::Label(value))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawConditionValue::Int(value))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let value = i64::try_from(value)
                    .map_err(|_| E::invalid_value(de::Unexpected::Unsigned(value), &self))?;
                Ok(RawConditionValue::Int(value))
            }
        }

        deserializer.deserialize_any(RawConditionValueVisitor)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFieldLookup {
    table: Spanned<String>,
    #[serde(default)]
    value: Option<Spanned<String>>,
    #[serde(default)]
    filter: Option<Spanned<RawCondition>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFieldCase {
    when: Spanned<RawCondition>,
    #[serde(default)]
    min: Option<Spanned<i64>>,
    #[serde(default)]
    max: Option<Spanned<i64>>,
    #[serde(default)]
    label: Option<Spanned<String>>,
    #[serde(default)]
    help: Option<Spanned<String>>,
    #[serde(default)]
    unit: Option<Spanned<String>>,
    #[serde(default, rename = "ref")]
    reference: Option<Spanned<RawRef>>,
    #[serde(default)]
    widget: Option<Spanned<String>>,
    #[serde(default)]
    labels: Vec<Spanned<String>>,
    #[serde(default)]
    lookup: Option<Spanned<RawFieldLookup>>,
    #[serde(default)]
    role: Option<Spanned<String>>,
    #[serde(default)]
    roles: Vec<Spanned<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawField {
    name: Spanned<String>,
    #[serde(rename = "type")]
    kind: Spanned<String>,
    #[serde(default)]
    min: Option<Spanned<i64>>,
    #[serde(default)]
    max: Option<Spanned<i64>>,
    #[serde(default)]
    max_length: Option<Spanned<u32>>,
    #[serde(default)]
    min_items: Option<Spanned<u32>>,
    #[serde(default)]
    max_items: Option<Spanned<u32>>,
    #[serde(default, rename = "enum")]
    enum_name: Option<Spanned<String>>,
    #[serde(default)]
    of: Option<Spanned<RawType>>,
    #[serde(default)]
    fields: Option<Spanned<Vec<Spanned<RawField>>>>,
    #[serde(default)]
    reserved: Option<Spanned<bool>>,
    #[serde(default)]
    roles: Vec<Spanned<String>>,
    #[serde(default, rename = "ref")]
    reference: Option<Spanned<RawRef>>,
    #[serde(default)]
    default: Option<Spanned<toml::Value>>,
    #[serde(default)]
    label: Option<Spanned<String>>,
    #[serde(default)]
    group: Option<Spanned<String>>,
    #[serde(default)]
    tab: Option<Spanned<String>>,
    #[serde(default)]
    help: Option<Spanned<String>>,
    #[serde(default)]
    order: Option<Spanned<i64>>,
    #[serde(default)]
    unit: Option<Spanned<String>>,
    #[serde(default)]
    widget: Option<Spanned<String>>,
    #[serde(default)]
    labels: Vec<Spanned<String>>,
    #[serde(default)]
    lookup: Option<Spanned<RawFieldLookup>>,
    #[serde(default)]
    short_label: Option<Spanned<String>>,
    #[serde(default)]
    columns: Vec<Spanned<String>>,
    #[serde(default)]
    applies: Option<Spanned<RawCondition>>,
    #[serde(default)]
    tooltip: Option<Spanned<bool>>,
    #[serde(default)]
    cases: Vec<Spanned<RawFieldCase>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawType {
    #[serde(rename = "type")]
    kind: Spanned<String>,
    #[serde(default)]
    min: Option<Spanned<i64>>,
    #[serde(default)]
    max: Option<Spanned<i64>>,
    #[serde(default)]
    max_length: Option<Spanned<u32>>,
    #[serde(default)]
    min_items: Option<Spanned<u32>>,
    #[serde(default)]
    max_items: Option<Spanned<u32>>,
    #[serde(default, rename = "enum")]
    enum_name: Option<Spanned<String>>,
    #[serde(default)]
    of: Option<Box<Spanned<RawType>>>,
    #[serde(default)]
    fields: Option<Spanned<Vec<Spanned<RawField>>>>,
    #[serde(default, rename = "ref")]
    reference: Option<Spanned<RawRef>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLayout {
    #[serde(default)]
    kind: Option<Spanned<String>>,
    #[serde(default)]
    file: Option<Spanned<String>>,
    #[serde(default)]
    split: Option<Spanned<u32>>,
    #[serde(default)]
    builds: Option<Spanned<Vec<Spanned<String>>>>,
    #[serde(default)]
    eof: Option<Spanned<bool>>,
    #[serde(default)]
    header: Option<Spanned<RawHeader>>,
    #[serde(default)]
    items: Vec<Spanned<RawLayoutItem>>,
    #[serde(default)]
    encodings: IndexMap<String, Spanned<RawNamedEncoding>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNamedEncoding {
    encoding: Spanned<String>,
    #[serde(default)]
    prefix: Option<Spanned<String>>,
    #[serde(default)]
    length: Option<Spanned<RawLength>>,
    #[serde(default)]
    length_offset: Option<Spanned<i32>>,
    #[serde(default)]
    pad: Option<Spanned<u8>>,
    #[serde(default)]
    transform: Option<Spanned<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHeader {
    #[serde(default)]
    magic: Option<Spanned<String>>,
    #[serde(default)]
    items: Vec<Spanned<RawHeaderItem>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHeaderItem {
    #[serde(default)]
    name: Option<Spanned<String>>,
    #[serde(default)]
    role: Option<Spanned<String>>,
    #[serde(default)]
    field: Option<Spanned<String>>,
    encoding: Spanned<String>,
    #[serde(default)]
    prefix: Option<Spanned<String>>,
    #[serde(default)]
    length: Option<Spanned<RawLength>>,
    #[serde(default)]
    pad: Option<Spanned<u8>>,
    #[serde(default)]
    pad_missing: Option<Spanned<bool>>,
    #[serde(default)]
    count: Option<Spanned<RawCount>>,
    #[serde(default)]
    scale: Option<Spanned<RawScale>>,
    #[serde(default)]
    items: Vec<Spanned<RawLayoutItem>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLayoutItem {
    #[serde(default)]
    field: Option<Spanned<String>>,
    encoding: Spanned<String>,
    #[serde(default)]
    prefix: Option<Spanned<String>>,
    #[serde(default)]
    length: Option<Spanned<RawLength>>,
    #[serde(default)]
    pad: Option<Spanned<u8>>,
    #[serde(default)]
    pad_missing: Option<Spanned<bool>>,
    #[serde(default)]
    count: Option<Spanned<RawCount>>,
    #[serde(default)]
    scale: Option<Spanned<RawScale>>,
    #[serde(default)]
    items: Vec<Spanned<RawLayoutItem>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawScale {
    numerator: Spanned<i64>,
    denominator: Spanned<i64>,
}

#[derive(Debug, Clone)]
enum RawRef {
    Table(String),
    Polymorphic {
        by: Spanned<String>,
        map: IndexMap<String, Spanned<String>>,
    },
}

impl<'de> Deserialize<'de> for RawRef {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RawRefVisitor;

        impl<'de> Visitor<'de> for RawRefVisitor {
            type Value = RawRef;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a table name string or { by = \"field\", map = { ... } }")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawRef::Table(value.to_owned()))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawRef::Table(value))
            }

            fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut by: Option<Spanned<String>> = None;
                let mut map: Option<IndexMap<String, Spanned<String>>> = None;
                while let Some(key) = access.next_key::<String>()? {
                    match key.as_str() {
                        "by" => {
                            if by.is_some() {
                                return Err(de::Error::duplicate_field("by"));
                            }
                            by = Some(access.next_value()?);
                        }
                        "map" => {
                            if map.is_some() {
                                return Err(de::Error::duplicate_field("map"));
                            }
                            map = Some(access.next_value()?);
                        }
                        other => {
                            return Err(de::Error::unknown_field(other, &["by", "map"]));
                        }
                    }
                }
                let by = by.ok_or_else(|| de::Error::missing_field("by"))?;
                let map = map.ok_or_else(|| de::Error::missing_field("map"))?;
                Ok(RawRef::Polymorphic { by, map })
            }
        }

        deserializer.deserialize_any(RawRefVisitor)
    }
}

#[derive(Debug, Clone)]
enum RawLength {
    Fixed(u32),
    Name(String),
}

impl<'de> Deserialize<'de> for RawLength {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RawLengthVisitor;

        impl Visitor<'_> for RawLengthVisitor {
            type Value = RawLength;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a fixed length integer or a length item name string")
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let length = u32::try_from(value)
                    .map_err(|_| E::invalid_value(de::Unexpected::Signed(value), &self))?;
                Ok(RawLength::Fixed(length))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let length = u32::try_from(value)
                    .map_err(|_| E::invalid_value(de::Unexpected::Unsigned(value), &self))?;
                Ok(RawLength::Fixed(length))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawLength::Name(value.to_owned()))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawLength::Name(value))
            }
        }

        deserializer.deserialize_any(RawLengthVisitor)
    }
}

#[derive(Debug, Clone)]
enum RawCount {
    Fixed(u32),
    Length(String),
}

impl<'de> Deserialize<'de> for RawCount {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct RawCountVisitor;

        impl Visitor<'_> for RawCountVisitor {
            type Value = RawCount;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a fixed count integer or a length item name string")
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let count = u32::try_from(value)
                    .map_err(|_| E::invalid_value(de::Unexpected::Signed(value), &self))?;
                Ok(RawCount::Fixed(count))
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let count = u32::try_from(value)
                    .map_err(|_| E::invalid_value(de::Unexpected::Unsigned(value), &self))?;
                Ok(RawCount::Fixed(count))
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawCount::Length(value.to_owned()))
            }

            fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(RawCount::Length(value))
            }
        }

        deserializer.deserialize_any(RawCountVisitor)
    }
}

pub(crate) fn parse_schema(
    file: &str,
    source: &str,
    known_tables: &[&str],
) -> Result<Schema, SchemaErrors> {
    parse_schema_with_owner(file, source, known_tables, None)
}

pub(crate) fn parse_schema_with_owner(
    file: &str,
    source: &str,
    known_tables: &[&str],
    owner: Option<&Schema>,
) -> Result<Schema, SchemaErrors> {
    let raw = match toml::from_str::<RawSchema>(source) {
        Ok(raw) => raw,
        Err(error) => {
            let (line, column) = match error.span() {
                Some(span) => {
                    let (line, column) = location(source, span.start);
                    (Some(line), Some(column))
                }
                None => (None, None),
            };
            let error = SchemaError {
                file: file.to_owned(),
                line,
                column,
                path: String::new(),
                kind: SchemaErrorKind::Toml {
                    message: error.message().to_owned(),
                },
            };
            return Err(SchemaErrors(vec![error]));
        }
    };

    let mut validator = Validator {
        file: file.to_owned(),
        source,
        known_tables,
        owner,
        errors: Vec::new(),
        warnings: Vec::new(),
    };
    let schema = validator.build(raw);
    if validator.errors.is_empty() {
        Ok(schema)
    } else {
        Err(SchemaErrors(validator.errors))
    }
}

struct Validator<'a> {
    file: String,
    source: &'a str,
    known_tables: &'a [&'a str],
    owner: Option<&'a Schema>,
    errors: Vec<SchemaError>,
    warnings: Vec<SchemaWarning>,
}

struct TypeParts<'a> {
    kind: &'a Spanned<String>,
    min: Option<&'a Spanned<i64>>,
    max: Option<&'a Spanned<i64>>,
    max_length: Option<&'a Spanned<u32>>,
    min_items: Option<&'a Spanned<u32>>,
    max_items: Option<&'a Spanned<u32>>,
    enum_name: Option<&'a Spanned<String>>,
    of: Option<&'a Spanned<RawType>>,
    fields: Option<&'a Spanned<Vec<Spanned<RawField>>>>,
}

impl<'a> Validator<'a> {
    fn error(&mut self, span: Range<usize>, path: impl Into<String>, kind: SchemaErrorKind) {
        let (line, column) = location(self.source, span.start);
        self.errors.push(SchemaError {
            file: self.file.clone(),
            line: Some(line),
            column: Some(column),
            path: path.into(),
            kind,
        });
    }

    fn warning(&mut self, span: Range<usize>, path: impl Into<String>, kind: SchemaWarningKind) {
        let (line, column) = location(self.source, span.start);
        self.warnings.push(SchemaWarning {
            file: self.file.clone(),
            line: Some(line),
            column: Some(column),
            path: path.into(),
            kind,
        });
    }

    fn build(&mut self, raw: RawSchema) -> Schema {
        let mut enums = IndexMap::new();
        for (name, spanned_values) in raw.enums {
            let mut values = IndexMap::new();
            for (variant, value) in spanned_values.into_inner() {
                values.insert(variant, value.into_inner());
            }
            enums.insert(
                name,
                EnumDef {
                    values,
                    flags: IndexMap::new(),
                    attrs: IndexMap::new(),
                },
            );
        }
        for (enum_name, spanned_flags) in raw.enum_flags {
            let flags_span = spanned_flags.span();
            let Some(definition) = enums.get_mut(&enum_name) else {
                self.error(
                    flags_span,
                    format!("enum_flags.{enum_name}"),
                    SchemaErrorKind::UnknownEnum {
                        name: enum_name.clone(),
                    },
                );
                continue;
            };
            for (flag_name, labels) in spanned_flags.into_inner() {
                let mut members = Vec::new();
                for (index, label) in labels.into_inner().into_iter().enumerate() {
                    let label_text = label.get_ref().clone();
                    if definition.values.contains_key(&label_text) {
                        members.push(label_text);
                    } else {
                        self.error(
                            label.span(),
                            format!("enum_flags.{enum_name}.{flag_name}[{index}]"),
                            SchemaErrorKind::EnumFlagUnknownValue {
                                enum_name: enum_name.clone(),
                                flag: flag_name.clone(),
                                value: label_text,
                            },
                        );
                    }
                }
                definition.flags.insert(flag_name, members);
            }
        }
        for (enum_name, spanned_labels) in raw.enum_attrs {
            let enum_span = spanned_labels.span();
            let Some(definition) = enums.get_mut(&enum_name) else {
                self.error(
                    enum_span,
                    format!("enum_attrs.{enum_name}"),
                    SchemaErrorKind::UnknownEnum {
                        name: enum_name.clone(),
                    },
                );
                continue;
            };
            for (label, spanned_attrs) in spanned_labels.into_inner() {
                let label_span = spanned_attrs.span();
                let label_path = format!("enum_attrs.{enum_name}.{label}");
                if !definition.values.contains_key(&label) {
                    self.error(
                        label_span,
                        label_path,
                        SchemaErrorKind::EnumAttrUnknownValue {
                            enum_name: enum_name.clone(),
                            value: label,
                        },
                    );
                    continue;
                }
                let mut attrs = IndexMap::new();
                for (attr_name, spanned_value) in spanned_attrs.into_inner() {
                    let value_span = spanned_value.span();
                    let value = spanned_value.into_inner();
                    let path = format!("enum_attrs.{enum_name}.{label}.{attr_name}");
                    let Some(attr_value) = self.convert_enum_attr(
                        &enum_name,
                        &label,
                        &attr_name,
                        &value,
                        value_span.clone(),
                        &path,
                    ) else {
                        continue;
                    };
                    if !ENUM_ATTR_NAMES.contains(&attr_name.as_str()) {
                        self.warning(
                            value_span,
                            path,
                            SchemaWarningKind::UnknownEnumAttr {
                                enum_name: enum_name.clone(),
                                value: label.clone(),
                                attr: attr_name.clone(),
                            },
                        );
                    }
                    attrs.insert(attr_name, attr_value);
                }
                if !attrs.is_empty() {
                    definition.attrs.insert(label, attrs);
                }
            }
        }

        let fields = self.build_fields(&raw.fields, "fields", &enums);

        let id_fields: Vec<&Field> = fields
            .iter()
            .filter(|field| field.role(&Role::Id))
            .collect();
        if id_fields.len() > 1 {
            let names = id_fields
                .iter()
                .map(|field| field.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let span = id_fields[1].span.clone().unwrap_or(0..0);
            self.error(
                span,
                format!("fields.{}", id_fields[1].name),
                SchemaErrorKind::MultipleIdFields { fields: names },
            );
        }
        if let Some(field) = id_fields.first() {
            if !matches!(field.ty, FieldType::Int { .. }) {
                self.error(
                    field.span.clone().unwrap_or(0..0),
                    format!("fields.{}", field.name),
                    SchemaErrorKind::IdFieldNotInt {
                        field: field.name.clone(),
                    },
                );
            }
            if raw.attach_to.is_some() {
                self.error(
                    field.span.clone().unwrap_or(0..0),
                    format!("fields.{}", field.name),
                    SchemaErrorKind::IdFieldAttached {
                        field: field.name.clone(),
                    },
                );
            }
        }

        let mut attach_to = None;
        if let Some(target) = &raw.attach_to {
            let table = target.get_ref().clone();
            if !self.known_tables.contains(&table.as_str()) {
                self.error(
                    target.span(),
                    "attach_to",
                    SchemaErrorKind::UnknownTable {
                        table: table.clone(),
                    },
                );
            }
            let owner_field = if let Some(owner) = &raw.owner_field {
                let name = owner.get_ref().clone();
                match fields.iter().find(|field| field.name == name) {
                    Some(field) => {
                        if !matches!(field.ty, FieldType::Int { .. }) {
                            self.error(
                                owner.span(),
                                "owner_field",
                                SchemaErrorKind::OwnerFieldNotInt {
                                    field: name.clone(),
                                },
                            );
                        }
                    }
                    None => {
                        self.error(
                            owner.span(),
                            "owner_field",
                            SchemaErrorKind::MissingField {
                                field: name.clone(),
                            },
                        );
                    }
                }
                name
            } else {
                match fields.iter().find(|field| field.role(&Role::Owner)) {
                    Some(field) => {
                        if !matches!(field.ty, FieldType::Int { .. }) {
                            self.error(
                                target.span(),
                                "attach_to",
                                SchemaErrorKind::OwnerFieldNotInt {
                                    field: field.name.clone(),
                                },
                            );
                        }
                        field.name.clone()
                    }
                    None => {
                        self.error(
                            target.span(),
                            "attach_to",
                            SchemaErrorKind::MissingOwnerField,
                        );
                        String::new()
                    }
                }
            };
            attach_to = Some(Attachment { table, owner_field });
        } else if let Some(owner) = &raw.owner_field {
            self.error(
                owner.span(),
                "owner_field",
                SchemaErrorKind::InvalidLayout {
                    message: "owner_field is only valid together with attach_to".to_owned(),
                },
            );
        }

        let mut groups = IndexMap::new();
        for (name, spanned) in &raw.groups {
            let raw_group = spanned.get_ref();
            let group_path = format!("groups.{name}");
            let applies = raw_group.applies.as_ref().and_then(|condition| {
                self.validate_condition(
                    condition.get_ref(),
                    condition.span(),
                    &fields,
                    &enums,
                    &format!("{group_path}.applies"),
                )
            });
            groups.insert(
                name.clone(),
                GroupHints {
                    help: raw_group.help.as_ref().map(|help| help.get_ref().clone()),
                    applies,
                    detail_label: raw_group
                        .detail_label
                        .as_ref()
                        .map(|label| label.get_ref().clone()),
                    detail_help: raw_group
                        .detail_help
                        .as_ref()
                        .map(|help| help.get_ref().clone()),
                },
            );
        }

        let map = raw
            .map
            .as_ref()
            .map(|spanned| self.build_map_schema(spanned, &fields, &enums));
        let document_fields = super::model::map_document_fields(&fields, map.as_ref());
        let mut layouts = IndexMap::new();
        for (format, raw_layout) in &raw.layouts {
            let layout = self.build_layout(format, raw_layout, &fields, &document_fields, &enums);
            layouts.insert(format.clone(), layout);
        }

        let table_name = raw.table.get_ref().clone();
        let table_name_valid = match super::files::validate_table_name(&table_name) {
            Ok(()) => true,
            Err(reason) => {
                self.error(
                    raw.table.span(),
                    "table",
                    SchemaErrorKind::InvalidTableName {
                        table: table_name.clone(),
                        reason,
                    },
                );
                false
            }
        };
        if table_name_valid
            && let Some(expected) = super::files::schema_file_stem(&self.file)
            && expected != table_name
        {
            self.error(
                raw.table.span(),
                "table",
                SchemaErrorKind::TableFileNameMismatch {
                    table: table_name.clone(),
                    file: self.file.clone(),
                    expected: expected.to_owned(),
                },
            );
        }
        let strings_schema = table_name == "strings"
            && (!raw.string_tables.is_empty() || !raw.string_groups.is_empty());
        if super::files::is_reserved_table_name(&table_name) && !strings_schema {
            self.error(
                raw.table.span(),
                "table",
                SchemaErrorKind::TableNameClash {
                    table: table_name.clone(),
                },
            );
        }
        if let Some(label) = &raw.label
            && label.get_ref().trim().is_empty()
        {
            self.error(
                label.span(),
                "label",
                SchemaErrorKind::InvalidLayout {
                    message: "label may not be empty".to_owned(),
                },
            );
        }
        if let Some(singular) = &raw.singular
            && singular.get_ref().trim().is_empty()
        {
            self.error(
                singular.span(),
                "singular",
                SchemaErrorKind::InvalidLayout {
                    message: "singular may not be empty".to_owned(),
                },
            );
        }
        if let Some(icon) = &raw.icon
            && !super::files::ICON_NAMES.contains(&icon.get_ref().as_str())
        {
            self.error(
                icon.span(),
                "icon",
                SchemaErrorKind::UnknownIcon {
                    icon: icon.get_ref().clone(),
                },
            );
        }
        for (format, layout) in &layouts {
            if let Some(file) = &layout.file {
                let span = layout.file_span.clone().unwrap_or(0..0);
                match super::files::validate_file_path(file) {
                    Ok(normalized) => {
                        if let Some(with) =
                            super::files::built_in_file_clash(&table_name, &normalized)
                        {
                            self.error(
                                span,
                                format!("layouts.{format}.file"),
                                SchemaErrorKind::FileClash {
                                    file: normalized,
                                    with,
                                },
                            );
                        }
                    }
                    Err(reason) => self.error(
                        span,
                        format!("layouts.{format}.file"),
                        SchemaErrorKind::InvalidFile {
                            file: file.clone(),
                            reason,
                        },
                    ),
                }
            }
        }

        let strings = if raw.string_tables.is_empty() && raw.string_groups.is_empty() {
            None
        } else {
            Some(self.build_strings_schema(&raw.table, &raw.string_tables, &raw.string_groups))
        };
        let schema = Schema {
            table: raw.table.into_inner(),
            description: raw.description.map(|value| value.into_inner()),
            label: raw.label.map(|value| value.into_inner()),
            singular: raw.singular.map(|value| value.into_inner()),
            icon: raw.icon.map(|value| value.into_inner()),
            attach_to,
            enums,
            fields,
            groups,
            layouts,
            map,
            strings,
            warnings: std::mem::take(&mut self.warnings),
        };
        self.validate_case_bounds(&schema);
        schema
    }

    fn build_strings_schema(
        &mut self,
        table: &Spanned<String>,
        raw_tables: &[Spanned<RawStringTable>],
        raw_groups: &[Spanned<RawStringGroup>],
    ) -> ClientStringSchema {
        if table.get_ref() != "strings" {
            self.error(
                table.span(),
                "table",
                SchemaErrorKind::InvalidStringsSchema {
                    message: "client string tables require `table = \"strings\"`".to_owned(),
                },
            );
        }
        let mut tables: Vec<StringTableDef> = Vec::new();
        for (index, spanned) in raw_tables.iter().enumerate() {
            let raw = spanned.get_ref();
            let base = format!("string_tables[{index}]");
            let file = raw.file.get_ref().clone();
            let title = raw.title.get_ref().clone();
            if let Err(reason) = super::files::validate_table_name(&file) {
                self.error(
                    raw.file.span(),
                    format!("{base}.file"),
                    SchemaErrorKind::InvalidStringsSchema {
                        message: format!(
                            "expected a file stem of lowercase letters, numbers and underscores: {reason}"
                        ),
                    },
                );
            }
            if tables.iter().any(|candidate| candidate.file == file) {
                self.error(
                    raw.file.span(),
                    format!("{base}.file"),
                    SchemaErrorKind::InvalidStringsSchema {
                        message: format!("duplicate string table `{file}`"),
                    },
                );
            }
            if title.trim().is_empty() {
                self.error(
                    raw.title.span(),
                    format!("{base}.title"),
                    SchemaErrorKind::InvalidStringsSchema {
                        message: "title must not be empty".to_owned(),
                    },
                );
            }
            let encoding_name = raw.encoding.get_ref().clone();
            let Some(encoding) = StringEncoding::parse(&encoding_name) else {
                self.error(
                    raw.encoding.span(),
                    format!("{base}.encoding"),
                    SchemaErrorKind::InvalidStringsSchema {
                        message: format!("unknown EDF encoding `{encoding_name}`"),
                    },
                );
                continue;
            };
            let layout_name = raw.layout.get_ref().clone();
            let layout = match layout_name.as_str() {
                "lines" => {
                    if raw.delimiter.is_some() || raw.derived.is_some() || raw.source.is_some() {
                        self.error(
                            raw.layout.span(),
                            format!("{base}.layout"),
                            SchemaErrorKind::InvalidStringsSchema {
                                message: "line layout does not take delimiter, derived or source"
                                    .to_owned(),
                            },
                        );
                    }
                    StringLayout::Lines
                }
                "list" => {
                    let delimiter = match &raw.delimiter {
                        Some(value) => {
                            let text = value.get_ref();
                            let mut chars = text.chars();
                            match (chars.next(), chars.next()) {
                                (Some(ch), None) if ch != '\r' && ch != '\n' => Some(ch),
                                _ => {
                                    self.error(
                                        value.span(),
                                        format!("{base}.delimiter"),
                                        SchemaErrorKind::InvalidStringsSchema {
                                            message: "list delimiter must be a single character"
                                                .to_owned(),
                                        },
                                    );
                                    None
                                }
                            }
                        }
                        None => {
                            self.error(
                                raw.layout.span(),
                                format!("{base}.delimiter"),
                                SchemaErrorKind::InvalidStringsSchema {
                                    message: "list layout requires a delimiter".to_owned(),
                                },
                            );
                            None
                        }
                    };
                    if raw.derived.is_some() || raw.source.is_some() {
                        self.error(
                            raw.layout.span(),
                            format!("{base}.layout"),
                            SchemaErrorKind::InvalidStringsSchema {
                                message: "list layout does not take derived or source".to_owned(),
                            },
                        );
                    }
                    match delimiter {
                        Some(delimiter) => StringLayout::List { delimiter },
                        None => continue,
                    }
                }
                "derived" => {
                    let kind = match &raw.derived {
                        Some(value) => match StringDerived::parse(value.get_ref()) {
                            Some(kind) => Some(kind),
                            None => {
                                self.error(
                                    value.span(),
                                    format!("{base}.derived"),
                                    SchemaErrorKind::InvalidStringsSchema {
                                        message: format!(
                                            "unknown derived string rule `{}`",
                                            value.get_ref()
                                        ),
                                    },
                                );
                                None
                            }
                        },
                        None => {
                            self.error(
                                raw.layout.span(),
                                format!("{base}.derived"),
                                SchemaErrorKind::InvalidStringsSchema {
                                    message:
                                        "derived layout requires `derived = \"credits_check\"`"
                                            .to_owned(),
                                },
                            );
                            None
                        }
                    };
                    let source = match &raw.source {
                        Some(value) if !value.get_ref().trim().is_empty() => {
                            Some(value.get_ref().clone())
                        }
                        Some(value) => {
                            self.error(
                                value.span(),
                                format!("{base}.source"),
                                SchemaErrorKind::InvalidStringsSchema {
                                    message: "source must name a string table file".to_owned(),
                                },
                            );
                            None
                        }
                        None => {
                            self.error(
                                raw.layout.span(),
                                format!("{base}.source"),
                                SchemaErrorKind::InvalidStringsSchema {
                                    message: "derived layout requires a source table".to_owned(),
                                },
                            );
                            None
                        }
                    };
                    if raw.delimiter.is_some() {
                        self.error(
                            raw.layout.span(),
                            format!("{base}.layout"),
                            SchemaErrorKind::InvalidStringsSchema {
                                message: "derived layout does not take a delimiter".to_owned(),
                            },
                        );
                    }
                    match (kind, source) {
                        (Some(kind), Some(source)) => StringLayout::Derived { kind, source },
                        _ => continue,
                    }
                }
                other => {
                    self.error(
                        raw.layout.span(),
                        format!("{base}.layout"),
                        SchemaErrorKind::InvalidStringsSchema {
                            message: format!(
                                "unknown string layout `{other}` (expected lines, list or derived)"
                            ),
                        },
                    );
                    continue;
                }
            };
            let indexed = match &raw.indexed {
                Some(value) => *value.get_ref(),
                None => false,
            };
            if indexed && !matches!(&layout, StringLayout::Lines) {
                self.error(
                    raw.indexed
                        .as_ref()
                        .map_or_else(|| raw.layout.span(), |value| value.span()),
                    format!("{base}.indexed"),
                    SchemaErrorKind::InvalidStringsSchema {
                        message: "only line tables can be indexed by line number".to_owned(),
                    },
                );
            }
            let indexed = indexed && matches!(&layout, StringLayout::Lines);
            tables.push(StringTableDef {
                file,
                title,
                encoding,
                layout,
                indexed,
            });
        }
        for (index, table) in tables.iter().enumerate() {
            if let StringLayout::Derived { source, .. } = &table.layout {
                match tables.iter().find(|candidate| candidate.file == *source) {
                    None => self.error(
                        raw_tables[index].span(),
                        format!("string_tables[{index}].source"),
                        SchemaErrorKind::InvalidStringsSchema {
                            message: format!("derived source table `{source}` is not declared"),
                        },
                    ),
                    Some(source_table) if !matches!(source_table.layout, StringLayout::Lines) => {
                        self.error(
                            raw_tables[index].span(),
                            format!("string_tables[{index}].source"),
                            SchemaErrorKind::InvalidStringsSchema {
                                message: format!(
                                    "derived source table `{source}` must use the lines layout"
                                ),
                            },
                        );
                    }
                    _ => {}
                }
            }
        }
        let mut groups: Vec<StringGroupDef> = Vec::new();
        let mut grouped_files: Vec<(String, String)> = Vec::new();
        for (index, spanned) in raw_groups.iter().enumerate() {
            let raw = spanned.get_ref();
            let base = format!("string_groups[{index}]");
            let id = raw.id.get_ref().clone();
            let title = raw.title.get_ref().clone();
            if id.trim().is_empty() {
                self.error(
                    raw.id.span(),
                    format!("{base}.id"),
                    SchemaErrorKind::InvalidStringsSchema {
                        message: "group id must not be empty".to_owned(),
                    },
                );
            } else if groups.iter().any(|group| group.id == id) {
                self.error(
                    raw.id.span(),
                    format!("{base}.id"),
                    SchemaErrorKind::InvalidStringsSchema {
                        message: format!("duplicate string group `{id}`"),
                    },
                );
            }
            if title.trim().is_empty() {
                self.error(
                    raw.title.span(),
                    format!("{base}.title"),
                    SchemaErrorKind::InvalidStringsSchema {
                        message: "group title must not be empty".to_owned(),
                    },
                );
            }
            let layout = match &raw.layout {
                None => StringGroupLayout::Lines,
                Some(value) => match StringGroupLayout::parse(value.get_ref()) {
                    Some(layout) => layout,
                    None => {
                        self.error(
                            value.span(),
                            format!("{base}.layout"),
                            SchemaErrorKind::InvalidStringsSchema {
                                message: format!(
                                    "unknown string group layout `{}` (expected lines or pairs)",
                                    value.get_ref()
                                ),
                            },
                        );
                        StringGroupLayout::Lines
                    }
                },
            };
            let indexed = match &raw.indexed {
                Some(value) => *value.get_ref(),
                None => false,
            };
            if raw.columns.is_empty() {
                self.error(
                    spanned.span(),
                    format!("{base}.columns"),
                    SchemaErrorKind::InvalidStringsSchema {
                        message: "a string group needs at least one language column".to_owned(),
                    },
                );
                continue;
            }
            let mut columns = Vec::new();
            for (col_index, raw_column) in raw.columns.iter().enumerate() {
                let column = raw_column.get_ref();
                let column_base = format!("{base}.columns[{col_index}]");
                let language = column.language.get_ref().clone();
                let file = column.file.get_ref().clone();
                if language.trim().is_empty() {
                    self.error(
                        column.language.span(),
                        format!("{column_base}.language"),
                        SchemaErrorKind::InvalidStringsSchema {
                            message: "language name must not be empty".to_owned(),
                        },
                    );
                }
                if columns
                    .iter()
                    .any(|existing: &StringGroupColumn| existing.language == language)
                {
                    self.error(
                        column.language.span(),
                        format!("{column_base}.language"),
                        SchemaErrorKind::InvalidStringsSchema {
                            message: format!("duplicate language column `{language}`"),
                        },
                    );
                }
                match tables.iter().find(|table| table.file == file) {
                    None => self.error(
                        column.file.span(),
                        format!("{column_base}.file"),
                        SchemaErrorKind::InvalidStringsSchema {
                            message: format!("unknown string table `{file}`"),
                        },
                    ),
                    Some(table) if !matches!(table.layout, StringLayout::Lines) => self.error(
                        column.file.span(),
                        format!("{column_base}.file"),
                        SchemaErrorKind::InvalidStringsSchema {
                            message: format!("grouped table `{file}` must use the lines layout"),
                        },
                    ),
                    Some(_) => {
                        if let Some((other_group, _)) =
                            grouped_files.iter().find(|(existing, _)| existing == &file)
                        {
                            self.error(
                                column.file.span(),
                                format!("{column_base}.file"),
                                SchemaErrorKind::InvalidStringsSchema {
                                    message: format!(
                                        "string table `{file}` already belongs to group `{other_group}`"
                                    ),
                                },
                            );
                        } else {
                            grouped_files.push((file.clone(), id.clone()));
                        }
                        columns.push(StringGroupColumn { language, file });
                    }
                }
            }
            groups.push(StringGroupDef {
                id,
                title,
                layout,
                indexed,
                columns,
            });
        }
        ClientStringSchema { tables, groups }
    }

    fn build_map_schema(
        &mut self,
        spanned: &Spanned<RawMapSchema>,
        header_fields: &[Field],
        enums: &IndexMap<String, EnumDef>,
    ) -> MapSchema {
        let raw = spanned.get_ref();
        let base = "map";
        let mut keys: HashSet<String> = header_fields
            .iter()
            .map(|field| field.name.clone())
            .collect();
        let mut map = MapSchema::default();

        for layer in &raw.graphic_layers {
            let raw = layer.get_ref();
            let key = raw.key.get_ref().clone();
            let path = format!("{base}.graphic_layers.{key}");
            if let Err(error) = crate::keys::Key::new(key.clone()) {
                self.error(
                    raw.key.span(),
                    format!("{path}.key"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: format!("invalid layer key `{key}`: {error}"),
                    },
                );
            }
            if !keys.insert(key.clone()) {
                self.error(
                    raw.key.span(),
                    format!("{path}.key"),
                    SchemaErrorKind::DuplicateMapLayer { key: key.clone() },
                );
            }
            let pass = match DrawPass::parse(raw.pass.get_ref()) {
                Some(pass) => pass,
                None => {
                    self.error(
                        raw.pass.span(),
                        format!("{path}.pass"),
                        SchemaErrorKind::InvalidMapLayer {
                            message: format!(
                                "unknown draw pass `{}` (expected ground, shadow, row or overlay2)",
                                raw.pass.get_ref()
                            ),
                        },
                    );
                    DrawPass::Row
                }
            };
            let anchor = match Anchor::parse(raw.anchor.get_ref()) {
                Some(anchor) => anchor,
                None => {
                    self.error(
                        raw.anchor.span(),
                        format!("{path}.anchor"),
                        SchemaErrorKind::InvalidMapLayer {
                            message: format!(
                                "unknown anchor `{}` (expected top_left, bottom_center or bottom_left)",
                                raw.anchor.get_ref()
                            ),
                        },
                    );
                    Anchor::TopLeft
                }
            };
            let animation = match raw.animation.as_ref() {
                None => AnimationRule::None,
                Some(animation) => match AnimationRule::parse(animation.get_ref()) {
                    Some(rule) => rule,
                    None => {
                        self.error(
                            animation.span(),
                            format!("{path}.animation"),
                            SchemaErrorKind::InvalidMapLayer {
                                message: format!(
                                    "unknown animation rule `{}` (expected none, tile or wall)",
                                    animation.get_ref()
                                ),
                            },
                        );
                        AnimationRule::None
                    }
                },
            };
            if crate::gfx_lib::library_number(raw.gfx.get_ref()).is_none() {
                self.error(
                    raw.gfx.span(),
                    format!("{path}.gfx"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: format!(
                            "`{}` is not a graphics library name (expected gfxNNN)",
                            raw.gfx.get_ref()
                        ),
                    },
                );
            }
            let animation_threshold = raw
                .animation_threshold
                .as_ref()
                .map(|value| *value.get_ref())
                .unwrap_or(0);
            let animation_frames = raw
                .animation_frames
                .as_ref()
                .map(|value| *value.get_ref())
                .unwrap_or(if animation == AnimationRule::None {
                    0
                } else {
                    4
                });
            if animation != AnimationRule::None && animation_threshold == 0 {
                self.error(
                    raw.animation
                        .as_ref()
                        .map(Spanned::span)
                        .unwrap_or_else(|| raw.key.span()),
                    format!("{path}.animation_threshold"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: "animated layers need a positive animation_threshold".to_owned(),
                    },
                );
            }
            if animation != AnimationRule::None && animation_frames == 0 {
                self.error(
                    raw.animation
                        .as_ref()
                        .map(Spanned::span)
                        .unwrap_or_else(|| raw.key.span()),
                    format!("{path}.animation_frames"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: "animated layers need at least one animation frame".to_owned(),
                    },
                );
            }
            let fill_field = raw.fill_field.as_ref().map(|value| value.get_ref().clone());
            if let Some(fill) = &fill_field
                && !header_fields
                    .iter()
                    .any(|field| field.name == *fill && matches!(field.ty, FieldType::Int { .. }))
            {
                self.error(
                    raw.fill_field
                        .as_ref()
                        .map(Spanned::span)
                        .unwrap_or_else(|| raw.key.span()),
                    format!("{path}.fill_field"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: format!("fill_field `{fill}` must name an int header field"),
                    },
                );
            }
            if let Some(icon) = &raw.icon
                && !valid_resource_name(icon.get_ref())
            {
                self.error(
                    icon.span(),
                    format!("{path}.icon"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: format!(
                            "icon `{}` must be a resource reference like `gfx003:101`",
                            icon.get_ref()
                        ),
                    },
                );
            }
            map.graphic_layers.push(GraphicLayerDef {
                key,
                label: raw.label.get_ref().clone(),
                gfx: raw.gfx.get_ref().clone(),
                resource_offset: raw
                    .resource_offset
                    .as_ref()
                    .map(|value| *value.get_ref())
                    .unwrap_or(100),
                pass,
                order: raw
                    .order
                    .as_ref()
                    .map(|value| *value.get_ref())
                    .unwrap_or(0),
                anchor,
                offset_x: raw
                    .offset_x
                    .as_ref()
                    .map(|value| *value.get_ref())
                    .unwrap_or(0),
                offset_y: raw
                    .offset_y
                    .as_ref()
                    .map(|value| *value.get_ref())
                    .unwrap_or(0),
                cell_offset_y: raw
                    .cell_offset_y
                    .as_ref()
                    .map(|value| *value.get_ref())
                    .unwrap_or(0),
                animation,
                animation_threshold,
                animation_frames,
                blend_alpha: raw
                    .blend_alpha
                    .as_ref()
                    .map(|value| *value.get_ref())
                    .unwrap_or(0),
                fill_field,
                icon: raw.icon.as_ref().map(|value| value.get_ref().clone()),
                spec_hidden: raw
                    .spec_hidden
                    .as_ref()
                    .map(|value| *value.get_ref())
                    .unwrap_or(false),
                span: Some(raw.key.span()),
            });
        }

        for layer in &raw.grid_layers {
            let raw = layer.get_ref();
            let key = raw.key.get_ref().clone();
            let path = format!("{base}.grid_layers.{key}");
            if let Err(error) = crate::keys::Key::new(key.clone()) {
                self.error(
                    raw.key.span(),
                    format!("{path}.key"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: format!("invalid layer key `{key}`: {error}"),
                    },
                );
            }
            if !keys.insert(key.clone()) {
                self.error(
                    raw.key.span(),
                    format!("{path}.key"),
                    SchemaErrorKind::DuplicateMapLayer { key: key.clone() },
                );
            }
            let enum_name = raw.enum_name.get_ref().clone();
            if !enums.contains_key(&enum_name) {
                self.error(
                    raw.enum_name.span(),
                    format!("{path}.enum"),
                    SchemaErrorKind::UnknownEnum {
                        name: enum_name.clone(),
                    },
                );
            }
            let role = raw.role.as_ref().map(|role| role.get_ref().clone());
            if let Some(role) = &role
                && role != GRID_LAYER_ROLE_SPEC
            {
                self.error(
                    raw.role
                        .as_ref()
                        .map(Spanned::span)
                        .unwrap_or_else(|| raw.key.span()),
                    format!("{path}.role"),
                    SchemaErrorKind::UnknownMapLayerRole { role: role.clone() },
                );
            }
            map.grid_layers.push(GridLayerDef {
                key,
                label: raw.label.get_ref().clone(),
                enum_name,
                field: raw
                    .field
                    .as_ref()
                    .map(|value| value.get_ref().clone())
                    .unwrap_or_else(|| "value".to_owned()),
                role,
                span: Some(raw.key.span()),
            });
        }

        for layer in &raw.entity_layers {
            let raw = layer.get_ref();
            let key = raw.key.get_ref().clone();
            let path = format!("{base}.entity_layers.{key}");
            if let Err(error) = crate::keys::Key::new(key.clone()) {
                self.error(
                    raw.key.span(),
                    format!("{path}.key"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: format!("invalid layer key `{key}`: {error}"),
                    },
                );
            }
            if !keys.insert(key.clone()) {
                self.error(
                    raw.key.span(),
                    format!("{path}.key"),
                    SchemaErrorKind::DuplicateMapLayer { key: key.clone() },
                );
            }
            let role = raw.role.as_ref().map(|role| role.get_ref().clone());
            if let Some(role) = &role
                && !ENTITY_LAYER_ROLES.contains(&role.as_str())
            {
                self.error(
                    raw.role
                        .as_ref()
                        .map(Spanned::span)
                        .unwrap_or_else(|| raw.key.span()),
                    format!("{path}.role"),
                    SchemaErrorKind::UnknownMapLayerRole { role: role.clone() },
                );
            }
            let fields = self.build_fields(
                &raw.fields,
                &format!("map.entity_layers.{key}.fields"),
                enums,
            );
            let row_grouped = raw
                .row_grouped
                .as_ref()
                .is_some_and(|value| *value.get_ref());
            if row_grouped
                && !fields.iter().any(|field| {
                    field
                        .roles
                        .iter()
                        .any(|role| matches!(role, Role::CoordY(_)))
                })
            {
                self.error(
                    raw.key.span(),
                    format!("{path}.row_grouped"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: format!("row_grouped entity layer `{key}` needs a coord_y field"),
                    },
                );
            }
            let requires = raw.requires.as_ref().and_then(|raw_requires| {
                let requirement = raw_requires.get_ref();
                let grid = requirement.grid.get_ref().clone();
                let flag = requirement.flag.get_ref().clone();
                let grid_def = map.grid_layers.iter().find(|layer| layer.key == grid);
                match grid_def {
                    None => {
                        self.error(
                            requirement.grid.span(),
                            format!("{path}.requires.grid"),
                            SchemaErrorKind::InvalidMapLayer {
                                message: format!(
                                    "requires names grid layer `{grid}`, which does not exist"
                                ),
                            },
                        );
                        None
                    }
                    Some(grid_def) => {
                        let has_flag = enums
                            .get(&grid_def.enum_name)
                            .is_some_and(|definition| definition.flags.contains_key(&flag));
                        if !has_flag {
                            self.error(
                                requirement.flag.span(),
                                format!("{path}.requires.flag"),
                                SchemaErrorKind::InvalidMapLayer {
                                    message: format!(
                                        "requires flag `{flag}` does not exist on enum `{}`",
                                        grid_def.enum_name
                                    ),
                                },
                            );
                            None
                        } else {
                            Some(EntityRequirement { grid, flag })
                        }
                    }
                }
            });
            if let Some(color) = &raw.marker_color
                && !is_hex_color(color.get_ref())
            {
                self.error(
                    color.span(),
                    format!("{path}.marker_color"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: format!(
                            "marker_color `{}` must look like #rrggbb",
                            color.get_ref()
                        ),
                    },
                );
            }
            if let Some(glyph) = &raw.marker_glyph
                && !valid_map_glyph(glyph.get_ref())
            {
                self.error(
                    glyph.span(),
                    format!("{path}.marker_glyph"),
                    SchemaErrorKind::InvalidMapLayer {
                        message: format!(
                            "marker_glyph `{}` must be one character or a symbol name",
                            glyph.get_ref()
                        ),
                    },
                );
            }
            map.entity_layers.push(EntityLayerDef {
                key,
                label: raw.label.get_ref().clone(),
                role,
                stack: raw.stack.as_ref().is_some_and(|value| *value.get_ref()),
                row_grouped,
                requires,
                marker_color: raw
                    .marker_color
                    .as_ref()
                    .map(|value| value.get_ref().clone()),
                marker_glyph: raw
                    .marker_glyph
                    .as_ref()
                    .map(|value| value.get_ref().clone()),
                fields,
                span: Some(raw.key.span()),
            });
        }

        map
    }

    /// Checks `[[fields.cases]]` numeric bounds against the field's encoding
    /// capacity and each other (the case bounds never change the encoding).
    fn validate_case_bounds(&mut self, schema: &Schema) {
        fn check_fields(
            validator: &mut Validator<'_>,
            schema: &Schema,
            fields: &[Field],
            prefix: &str,
        ) {
            for field in fields {
                let record_path = if prefix.is_empty() {
                    field.name.clone()
                } else {
                    format!("{prefix}.{}", field.name)
                };
                for (index, case) in field.hints.cases.iter().enumerate() {
                    if case.min.is_none() && case.max.is_none() {
                        continue;
                    }
                    let FieldType::Int { min, max } = &field.ty else {
                        // Non-int fields are reported where the type is known.
                        continue;
                    };
                    let capacity = schema.int_storage_capacity(&record_path);
                    let resolved_min = case.min.unwrap_or(*min);
                    let resolved_max = case.max.unwrap_or(*max);
                    let error_path = format!("fields.{}.cases[{index}]", field.name);
                    let span = case.span.clone().unwrap_or(0..0);
                    if resolved_min > resolved_max {
                        validator.error(
                            span,
                            error_path,
                            SchemaErrorKind::InvalidCaseBounds {
                                field: field.name.clone(),
                                message: format!(
                                    "resolved bounds {resolved_min}..={resolved_max} are empty"
                                ),
                            },
                        );
                        continue;
                    }
                    if let Some((cap_min, cap_max)) = capacity
                        && (resolved_min < cap_min || resolved_max > cap_max)
                    {
                        validator.error(
                            span,
                            error_path,
                            SchemaErrorKind::InvalidCaseBounds {
                                field: field.name.clone(),
                                message: format!(
                                    "bounds {resolved_min}..={resolved_max} lie outside the encoding capacity {cap_min}..={cap_max}"
                                ),
                            },
                        );
                    }
                }
                let child_prefix = record_path;
                match &field.ty {
                    FieldType::Struct(subfields) => {
                        check_fields(validator, schema, subfields, &child_prefix);
                    }
                    FieldType::List { item, .. } => {
                        if let FieldType::Struct(subfields) = item.as_ref() {
                            check_fields(validator, schema, subfields, &child_prefix);
                        }
                    }
                    _ => {}
                }
            }
        }
        check_fields(self, schema, &schema.fields, "");
    }

    fn convert_enum_attr(
        &mut self,
        enum_name: &str,
        label: &str,
        attr_name: &str,
        value: &toml::Value,
        span: Range<usize>,
        path: &str,
    ) -> Option<EnumAttrValue> {
        let invalid = |validator: &mut Self, message: String| {
            validator.error(
                span.clone(),
                path,
                SchemaErrorKind::EnumAttrInvalidValue {
                    enum_name: enum_name.to_owned(),
                    value: label.to_owned(),
                    attr: attr_name.to_owned(),
                    message,
                },
            );
        };
        let converted = match value {
            toml::Value::String(text) => EnumAttrValue::String(text.clone()),
            toml::Value::Integer(number) => EnumAttrValue::Int(*number),
            toml::Value::Array(items) => {
                let mut strings = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        toml::Value::String(text) => strings.push(text.clone()),
                        _ => {
                            invalid(self, "list values must be strings".to_owned());
                            return None;
                        }
                    }
                }
                EnumAttrValue::List(strings)
            }
            other => {
                invalid(
                    self,
                    format!(
                        "expected a string, integer or string list, got {}",
                        other.type_str()
                    ),
                );
                return None;
            }
        };
        match attr_name {
            "equip_slot" => match &converted {
                EnumAttrValue::String(text) if EQUIP_SLOT_ATTR_VALUES.contains(&text.as_str()) => {}
                EnumAttrValue::String(text) => {
                    invalid(self, format!("unknown equip slot `{text}`"));
                    return None;
                }
                _ => {
                    invalid(self, "expected a string equip slot name".to_owned());
                    return None;
                }
            },
            "paperdoll" => match &converted {
                EnumAttrValue::String(text) if PAPERDOLL_ATTR_VALUES.contains(&text.as_str()) => {}
                EnumAttrValue::String(text) => {
                    invalid(self, format!("unknown paperdoll library `{text}`"));
                    return None;
                }
                _ => {
                    invalid(self, "expected a string paperdoll library name".to_owned());
                    return None;
                }
            },
            "doll_field" | "gender_field" => match &converted {
                EnumAttrValue::String(text) if !text.is_empty() => {}
                _ => {
                    invalid(self, "expected a non-empty field name string".to_owned());
                    return None;
                }
            },
            "previews" => match &converted {
                EnumAttrValue::List(values) => {
                    for value in values {
                        if !PREVIEW_ATTR_VALUES.contains(&value.as_str()) {
                            invalid(self, format!("unknown preview pane `{value}`"));
                            return None;
                        }
                    }
                }
                _ => {
                    invalid(self, "expected a list of preview pane names".to_owned());
                    return None;
                }
            },
            "icon" => match &converted {
                EnumAttrValue::String(text) if valid_resource_name(text) => {}
                EnumAttrValue::String(text) => {
                    invalid(
                        self,
                        format!("icon `{text}` must be a resource reference like `gfx003:101`"),
                    );
                    return None;
                }
                _ => {
                    invalid(self, "expected a resource reference string".to_owned());
                    return None;
                }
            },
            "color" => match &converted {
                EnumAttrValue::String(text) if is_hex_color(text) => {}
                EnumAttrValue::String(text) => {
                    invalid(self, format!("color `{text}` must look like #rrggbb"));
                    return None;
                }
                _ => {
                    invalid(self, "expected a colour string like #rrggbb".to_owned());
                    return None;
                }
            },
            "glyph" => match &converted {
                EnumAttrValue::String(text) if valid_map_glyph(text) => {}
                EnumAttrValue::String(text) => {
                    invalid(
                        self,
                        format!("glyph `{text}` must be one character or a symbol name"),
                    );
                    return None;
                }
                _ => {
                    invalid(self, "expected a symbol name string".to_owned());
                    return None;
                }
            },
            _ => {}
        }
        Some(converted)
    }

    fn build_fields(
        &mut self,
        raw_fields: &[Spanned<RawField>],
        path: &str,
        enums: &IndexMap<String, EnumDef>,
    ) -> Vec<Field> {
        let mut fields = Vec::new();
        let mut seen = HashSet::new();

        for spanned in raw_fields {
            let raw = &spanned.get_ref();
            let name = raw.name.get_ref().clone();
            let field_path = format!("{path}.{name}");
            if !seen.insert(name.clone()) {
                self.error(
                    raw.name.span(),
                    field_path.clone(),
                    SchemaErrorKind::DuplicateField { name: name.clone() },
                );
            }

            let ty = self.build_type_from_field(raw, &field_path, enums);
            let mut roles = Vec::new();
            for (index, role_span) in raw.roles.iter().enumerate() {
                match Role::parse(role_span.get_ref()) {
                    Some(Role::Graphic(Some(file)))
                        if crate::gfx_lib::library_number(&file).is_none() =>
                    {
                        self.error(
                            role_span.span(),
                            format!("{field_path}.roles[{index}]"),
                            SchemaErrorKind::InvalidGraphicFile { file },
                        );
                    }
                    Some(role) => roles.push(role),
                    None => self.error(
                        role_span.span(),
                        format!("{field_path}.roles[{index}]"),
                        SchemaErrorKind::UnknownRole {
                            role: role_span.get_ref().clone(),
                        },
                    ),
                }
            }

            let lookup = raw.lookup.as_ref().and_then(|lookup| {
                self.validate_lookup(
                    lookup.get_ref(),
                    lookup.span(),
                    &format!("{field_path}.lookup"),
                )
            });

            let default = match (&ty, &raw.default) {
                (Some(ty), Some(default)) => {
                    self.convert_default(ty, default.get_ref(), default.span(), &field_path, enums)
                }
                _ => None,
            };

            let element_reference = match (&ty, &raw.of) {
                (Some(FieldType::List { .. }), Some(of)) => match &of.get_ref().reference {
                    Some(reference) => self.validate_ref(
                        reference.get_ref(),
                        reference.span(),
                        &[],
                        enums,
                        &format!("{field_path}.of.ref"),
                    ),
                    None => None,
                },
                _ => None,
            };
            fields.push(Field {
                name,
                ty: ty.unwrap_or(FieldType::Bool),
                reserved: raw.reserved.as_ref().is_some_and(|value| *value.get_ref()),
                roles,
                reference: None,
                element_reference,
                hints: EditorHints {
                    label: raw.label.as_ref().map(|value| value.get_ref().clone()),
                    group: raw.group.as_ref().map(|value| value.get_ref().clone()),
                    tab: raw.tab.as_ref().map(|value| value.get_ref().clone()),
                    help: raw.help.as_ref().map(|value| value.get_ref().clone()),
                    order: raw.order.as_ref().map(|value| *value.get_ref()),
                    unit: raw.unit.as_ref().map(|value| value.get_ref().clone()),
                    widget: raw.widget.as_ref().map(|value| value.get_ref().clone()),
                    labels: raw
                        .labels
                        .iter()
                        .map(|value| value.get_ref().clone())
                        .collect(),
                    lookup,
                    short_label: raw
                        .short_label
                        .as_ref()
                        .map(|value| value.get_ref().clone()),
                    columns: raw
                        .columns
                        .iter()
                        .map(|value| value.get_ref().clone())
                        .collect(),
                    applies: None,
                    tooltip: raw.tooltip.as_ref().is_some_and(|value| *value.get_ref()),
                    cases: Vec::new(),
                },
                default,
                span: Some(raw.name.span()),
            });
        }

        for (index, spanned) in raw_fields.iter().enumerate() {
            let Some(field) = fields.get(index) else {
                continue;
            };
            let field_name = field.name.clone();
            let field_path = format!("{path}.{field_name}");
            let mut reference = None;
            if let Some(spanned_ref) = &spanned.get_ref().reference {
                reference = self.validate_ref(
                    spanned_ref.get_ref(),
                    spanned_ref.span(),
                    &fields,
                    enums,
                    &format!("{field_path}.ref"),
                );
            }
            let applies = spanned.get_ref().applies.as_ref().and_then(|condition| {
                self.validate_condition(
                    condition.get_ref(),
                    condition.span(),
                    &fields,
                    enums,
                    &format!("{field_path}.applies"),
                )
            });
            let mut cases = Vec::new();
            for (case_index, raw_case) in spanned.get_ref().cases.iter().enumerate() {
                let raw_case = raw_case.get_ref();
                let case_path = format!("{field_path}.cases[{case_index}]");
                let Some(when) = self.validate_condition(
                    raw_case.when.get_ref(),
                    raw_case.when.span(),
                    &fields,
                    enums,
                    &format!("{case_path}.when"),
                ) else {
                    continue;
                };
                let case_reference = raw_case.reference.as_ref().and_then(|reference| {
                    self.validate_ref(
                        reference.get_ref(),
                        reference.span(),
                        &fields,
                        enums,
                        &format!("{case_path}.ref"),
                    )
                });
                let mut case_roles = Vec::new();
                let mut has_case_roles = false;
                if let Some(role) = &raw_case.role {
                    has_case_roles = true;
                    match Role::parse(role.get_ref()) {
                        Some(Role::Graphic(Some(file)))
                            if crate::gfx_lib::library_number(&file).is_none() =>
                        {
                            self.error(
                                role.span(),
                                format!("{case_path}.role"),
                                SchemaErrorKind::InvalidGraphicFile { file },
                            );
                        }
                        Some(role) => case_roles.push(role),
                        None => self.error(
                            role.span(),
                            format!("{case_path}.role"),
                            SchemaErrorKind::UnknownRole {
                                role: role.get_ref().clone(),
                            },
                        ),
                    }
                }
                for (role_index, role_span) in raw_case.roles.iter().enumerate() {
                    has_case_roles = true;
                    match Role::parse(role_span.get_ref()) {
                        Some(Role::Graphic(Some(file)))
                            if crate::gfx_lib::library_number(&file).is_none() =>
                        {
                            self.error(
                                role_span.span(),
                                format!("{case_path}.roles[{role_index}]"),
                                SchemaErrorKind::InvalidGraphicFile { file },
                            );
                        }
                        Some(role) => case_roles.push(role),
                        None => self.error(
                            role_span.span(),
                            format!("{case_path}.roles[{role_index}]"),
                            SchemaErrorKind::UnknownRole {
                                role: role_span.get_ref().clone(),
                            },
                        ),
                    }
                }
                let case_lookup = raw_case.lookup.as_ref().and_then(|lookup| {
                    self.validate_lookup(
                        lookup.get_ref(),
                        lookup.span(),
                        &format!("{case_path}.lookup"),
                    )
                });
                let case_span = raw_case.when.span();
                let case_min = raw_case.min.as_ref().map(|value| *value.get_ref());
                let case_max = raw_case.max.as_ref().map(|value| *value.get_ref());
                let is_int = matches!(
                    fields.get(index).map(|field| &field.ty),
                    Some(FieldType::Int { .. })
                );
                if !is_int {
                    if raw_case.min.is_some() {
                        self.error(
                            raw_case
                                .min
                                .as_ref()
                                .map(Spanned::span)
                                .unwrap_or(case_span.clone()),
                            format!("{case_path}.min"),
                            SchemaErrorKind::InvalidCaseBounds {
                                field: field_name.clone(),
                                message: "min/max are only valid on an int field".to_owned(),
                            },
                        );
                    }
                    if raw_case.max.is_some() {
                        self.error(
                            raw_case
                                .max
                                .as_ref()
                                .map(Spanned::span)
                                .unwrap_or(case_span.clone()),
                            format!("{case_path}.max"),
                            SchemaErrorKind::InvalidCaseBounds {
                                field: field_name.clone(),
                                message: "min/max are only valid on an int field".to_owned(),
                            },
                        );
                    }
                } else if let (Some(min), Some(max)) = (case_min, case_max)
                    && min > max
                {
                    self.error(
                        raw_case
                            .max
                            .as_ref()
                            .map(Spanned::span)
                            .unwrap_or(case_span.clone()),
                        format!("{case_path}.max"),
                        SchemaErrorKind::InvalidCaseBounds {
                            field: field_name.clone(),
                            message: format!("min {min} is greater than max {max}"),
                        },
                    );
                }
                cases.push(FieldCase {
                    when,
                    label: raw_case.label.as_ref().map(|value| value.get_ref().clone()),
                    help: raw_case.help.as_ref().map(|value| value.get_ref().clone()),
                    unit: raw_case.unit.as_ref().map(|value| value.get_ref().clone()),
                    reference: case_reference,
                    widget: raw_case
                        .widget
                        .as_ref()
                        .map(|value| value.get_ref().clone()),
                    labels: raw_case
                        .labels
                        .iter()
                        .map(|value| value.get_ref().clone())
                        .collect(),
                    lookup: case_lookup,
                    roles: has_case_roles.then_some(case_roles),
                    min: case_min,
                    max: case_max,
                    span: Some(case_span),
                });
            }
            if let Some(field) = fields.get_mut(index) {
                field.reference = reference;
                field.hints.applies = applies;
                field.hints.cases = cases;
            }
        }

        fields
    }

    fn validate_lookup(
        &mut self,
        raw: &RawFieldLookup,
        _span: Range<usize>,
        path: &str,
    ) -> Option<FieldLookup> {
        let table = raw.table.get_ref().clone();
        if !self.known_tables.contains(&table.as_str()) {
            self.error(
                raw.table.span(),
                format!("{path}.table"),
                SchemaErrorKind::UnknownTable {
                    table: table.clone(),
                },
            );
        }
        let value_field = raw.value.as_ref().map(|value| value.get_ref().clone());
        let filter = match &raw.filter {
            None => None,
            Some(filter) => {
                let condition = filter.get_ref();
                let field = condition.field.get_ref().clone();
                if let Some(flag) = &condition.flag {
                    if condition.values.is_some() {
                        self.error(
                            filter.span(),
                            format!("{path}.filter"),
                            SchemaErrorKind::ConditionInvalid {
                                field,
                                message: "filter takes either `values` or `flag`, not both"
                                    .to_owned(),
                            },
                        );
                        None
                    } else {
                        Some(Condition {
                            field,
                            values: Vec::new(),
                            flag: Some(flag.get_ref().clone()),
                        })
                    }
                } else {
                    let Some(raw_values) = condition.values.as_ref() else {
                        self.error(
                            filter.span(),
                            format!("{path}.filter"),
                            SchemaErrorKind::ConditionEmpty { field },
                        );
                        return None;
                    };
                    if raw_values.is_empty() {
                        self.error(
                            filter.span(),
                            format!("{path}.filter"),
                            SchemaErrorKind::ConditionEmpty { field },
                        );
                        return None;
                    }
                    let values: Vec<ConditionValue> = raw_values
                        .iter()
                        .map(|value| match value.get_ref() {
                            RawConditionValue::Label(label) => ConditionValue::Label(label.clone()),
                            RawConditionValue::Int(number) => ConditionValue::Int(*number),
                        })
                        .collect();
                    Some(Condition {
                        field,
                        values,
                        flag: None,
                    })
                }
            }
        };
        Some(FieldLookup {
            table,
            value_field,
            filter,
        })
    }

    fn validate_condition(
        &mut self,
        raw: &RawCondition,
        span: Range<usize>,
        scope_fields: &[Field],
        enums: &IndexMap<String, EnumDef>,
        path: &str,
    ) -> Option<Condition> {
        let field_name = raw.field.get_ref().clone();
        let (field_ty, condition_enums) =
            match scope_fields.iter().find(|field| field.name == field_name) {
                Some(field) => (field.ty.clone(), enums.clone()),
                None => match self.owner {
                    Some(owner) => match owner.field(&field_name) {
                        Some(field) => (field.ty.clone(), owner.enums.clone()),
                        None => {
                            self.error(
                                raw.field.span(),
                                format!("{path}.field"),
                                SchemaErrorKind::ConditionFieldMissing {
                                    field: field_name.clone(),
                                },
                            );
                            return None;
                        }
                    },
                    None => {
                        self.error(
                            raw.field.span(),
                            format!("{path}.field"),
                            SchemaErrorKind::ConditionFieldMissing {
                                field: field_name.clone(),
                            },
                        );
                        return None;
                    }
                },
            };
        if let Some(flag) = &raw.flag {
            if raw.values.is_some() {
                self.error(
                    span,
                    path,
                    SchemaErrorKind::ConditionInvalid {
                        field: field_name,
                        message: "condition takes either `values` or `flag`, not both".to_owned(),
                    },
                );
                return None;
            }
            let flag_name = flag.get_ref().clone();
            return match &field_ty {
                FieldType::Enum { name } => {
                    let definition = condition_enums.get(name)?;
                    let Some(members) = definition.flag(&flag_name) else {
                        self.error(
                            flag.span(),
                            format!("{path}.flag"),
                            SchemaErrorKind::ConditionFlagUnknown {
                                field: field_name,
                                enum_name: name.clone(),
                                flag: flag_name,
                            },
                        );
                        return None;
                    };
                    Some(Condition {
                        field: field_name,
                        values: members.iter().cloned().map(ConditionValue::Label).collect(),
                        flag: Some(flag_name),
                    })
                }
                other => {
                    self.error(
                        flag.span(),
                        format!("{path}.flag"),
                        SchemaErrorKind::ConditionFlagNotEnum {
                            field: field_name,
                            field_type: other.kind_name().to_owned(),
                            flag: flag_name,
                        },
                    );
                    None
                }
            };
        }
        let raw_values = raw.values.as_ref();
        if raw_values.is_none_or(Vec::is_empty) {
            self.error(
                span,
                path,
                SchemaErrorKind::ConditionEmpty {
                    field: field_name.clone(),
                },
            );
            return None;
        }
        let raw_values = raw_values.expect("non-empty values checked above");
        let mut values = Vec::new();
        match &field_ty {
            FieldType::Enum { name } => {
                let definition = condition_enums.get(name)?;
                for (index, value) in raw_values.iter().enumerate() {
                    let value_path = format!("{path}.values[{index}]");
                    match value.get_ref() {
                        RawConditionValue::Label(label) => {
                            if definition.values.contains_key(label) {
                                values.push(ConditionValue::Label(label.clone()));
                            } else {
                                self.error(
                                    value.span(),
                                    value_path,
                                    SchemaErrorKind::ConditionValueInvalid {
                                        field: field_name.clone(),
                                        value: label.clone(),
                                        message: format!(
                                            "`{label}` is not a value of enum `{name}`"
                                        ),
                                    },
                                );
                            }
                        }
                        RawConditionValue::Int(number) => {
                            self.error(
                                value.span(),
                                value_path,
                                SchemaErrorKind::ConditionValueInvalid {
                                    field: field_name.clone(),
                                    value: number.to_string(),
                                    message: format!(
                                        "expected a label of enum `{name}`, not an integer"
                                    ),
                                },
                            );
                        }
                    }
                }
            }
            FieldType::Int { min, max } => {
                for (index, value) in raw_values.iter().enumerate() {
                    let value_path = format!("{path}.values[{index}]");
                    match value.get_ref() {
                        RawConditionValue::Int(number) => {
                            if number < min || number > max {
                                self.error(
                                    value.span(),
                                    value_path,
                                    SchemaErrorKind::ConditionValueInvalid {
                                        field: field_name.clone(),
                                        value: number.to_string(),
                                        message: format!("{number} is outside {min}..={max}"),
                                    },
                                );
                            } else {
                                values.push(ConditionValue::Int(*number));
                            }
                        }
                        RawConditionValue::Label(label) => {
                            self.error(
                                value.span(),
                                value_path,
                                SchemaErrorKind::ConditionValueInvalid {
                                    field: field_name.clone(),
                                    value: label.clone(),
                                    message: "expected an integer value".to_owned(),
                                },
                            );
                        }
                    }
                }
            }
            other => {
                self.error(
                    raw.field.span(),
                    format!("{path}.field"),
                    SchemaErrorKind::ConditionFieldNotEnumOrInt {
                        field: field_name.clone(),
                        field_type: other.kind_name().to_owned(),
                    },
                );
                return None;
            }
        }
        Some(Condition {
            field: field_name,
            values,
            flag: None,
        })
    }

    fn build_type_from_field(
        &mut self,
        raw: &RawField,
        path: &str,
        enums: &IndexMap<String, EnumDef>,
    ) -> Option<FieldType> {
        let parts = TypeParts {
            kind: &raw.kind,
            min: raw.min.as_ref(),
            max: raw.max.as_ref(),
            max_length: raw.max_length.as_ref(),
            min_items: raw.min_items.as_ref(),
            max_items: raw.max_items.as_ref(),
            enum_name: raw.enum_name.as_ref(),
            of: raw.of.as_ref(),
            fields: raw.fields.as_ref(),
        };
        self.build_type(parts, path, enums)
    }

    fn build_type_from_raw_type(
        &mut self,
        raw: &RawType,
        path: &str,
        enums: &IndexMap<String, EnumDef>,
    ) -> Option<FieldType> {
        let parts = TypeParts {
            kind: &raw.kind,
            min: raw.min.as_ref(),
            max: raw.max.as_ref(),
            max_length: raw.max_length.as_ref(),
            min_items: raw.min_items.as_ref(),
            max_items: raw.max_items.as_ref(),
            enum_name: raw.enum_name.as_ref(),
            of: raw.of.as_deref(),
            fields: raw.fields.as_ref(),
        };
        self.build_type(parts, path, enums)
    }

    fn build_type(
        &mut self,
        parts: TypeParts<'_>,
        path: &str,
        enums: &IndexMap<String, EnumDef>,
    ) -> Option<FieldType> {
        match parts.kind.get_ref().as_str() {
            "int" => {
                let (Some(min), Some(max)) = (parts.min, parts.max) else {
                    self.error(
                        parts.kind.span(),
                        path,
                        SchemaErrorKind::InvalidType {
                            message: "int field requires both min and max".to_owned(),
                        },
                    );
                    return None;
                };
                if min.get_ref() > max.get_ref() {
                    self.error(
                        parts.kind.span(),
                        path,
                        SchemaErrorKind::InvalidType {
                            message: format!(
                                "int field min {} is greater than max {}",
                                min.get_ref(),
                                max.get_ref()
                            ),
                        },
                    );
                    return None;
                }
                Some(FieldType::Int {
                    min: *min.get_ref(),
                    max: *max.get_ref(),
                })
            }
            "string" => {
                let Some(max_length) = parts.max_length else {
                    self.error(
                        parts.kind.span(),
                        path,
                        SchemaErrorKind::InvalidType {
                            message: "string field requires max_length".to_owned(),
                        },
                    );
                    return None;
                };
                Some(FieldType::String {
                    max_length: *max_length.get_ref(),
                })
            }
            "bool" => Some(FieldType::Bool),
            "enum" => {
                let Some(enum_name) = parts.enum_name else {
                    self.error(
                        parts.kind.span(),
                        path,
                        SchemaErrorKind::InvalidType {
                            message: "enum field requires `enum = \"<name>\"`".to_owned(),
                        },
                    );
                    return None;
                };
                if !enums.contains_key(enum_name.get_ref()) {
                    self.error(
                        enum_name.span(),
                        format!("{path}.enum"),
                        SchemaErrorKind::UnknownEnum {
                            name: enum_name.get_ref().clone(),
                        },
                    );
                }
                Some(FieldType::Enum {
                    name: enum_name.get_ref().clone(),
                })
            }
            "list" => {
                let Some(of) = parts.of else {
                    self.error(
                        parts.kind.span(),
                        path,
                        SchemaErrorKind::InvalidType {
                            message: "list field requires `of = { type = ... }`".to_owned(),
                        },
                    );
                    return None;
                };
                let (Some(min_items), Some(max_items)) = (parts.min_items, parts.max_items) else {
                    self.error(
                        parts.kind.span(),
                        path,
                        SchemaErrorKind::InvalidType {
                            message: "list field requires both min_items and max_items".to_owned(),
                        },
                    );
                    return None;
                };
                if min_items.get_ref() > max_items.get_ref() {
                    self.error(
                        parts.kind.span(),
                        path,
                        SchemaErrorKind::InvalidType {
                            message: format!(
                                "list field min_items {} is greater than max_items {}",
                                min_items.get_ref(),
                                max_items.get_ref()
                            ),
                        },
                    );
                    return None;
                }
                let element =
                    self.build_type_from_raw_type(of.get_ref(), &format!("{path}.of"), enums)?;
                Some(FieldType::List {
                    item: Box::new(element),
                    min_items: *min_items.get_ref(),
                    max_items: *max_items.get_ref(),
                })
            }
            "struct" => {
                let Some(fields) = parts.fields else {
                    self.error(
                        parts.kind.span(),
                        path,
                        SchemaErrorKind::InvalidType {
                            message: "struct field requires `fields = [...]`".to_owned(),
                        },
                    );
                    return None;
                };
                let nested = self.build_fields(fields.get_ref(), &format!("{path}.fields"), enums);
                Some(FieldType::Struct(nested))
            }
            other => {
                self.error(
                    parts.kind.span(),
                    path,
                    SchemaErrorKind::InvalidType {
                        message: format!("unknown field type `{other}`"),
                    },
                );
                None
            }
        }
    }

    fn validate_ref(
        &mut self,
        raw: &RawRef,
        span: Range<usize>,
        scope_fields: &[Field],
        enums: &IndexMap<String, EnumDef>,
        path: &str,
    ) -> Option<FieldRef> {
        match raw {
            RawRef::Table(table) => {
                if !self.known_tables.contains(&table.as_str()) {
                    self.error(
                        span,
                        path,
                        SchemaErrorKind::UnknownTable {
                            table: table.clone(),
                        },
                    );
                }
                Some(FieldRef::Table(table.clone()))
            }
            RawRef::Polymorphic { by, map } => {
                let enum_name = match scope_fields
                    .iter()
                    .find(|field| field.name == by.get_ref().as_str())
                {
                    Some(field) => match &field.ty {
                        FieldType::Enum { name } => Some(name.clone()),
                        _ => {
                            self.error(
                                by.span(),
                                format!("{path}.by"),
                                SchemaErrorKind::RefByNotEnum {
                                    field: by.get_ref().clone(),
                                },
                            );
                            None
                        }
                    },
                    None => {
                        self.error(
                            by.span(),
                            format!("{path}.by"),
                            SchemaErrorKind::RefByNotEnum {
                                field: by.get_ref().clone(),
                            },
                        );
                        None
                    }
                };

                let mut out_map = IndexMap::new();
                for (key, target) in map {
                    if let Some(enum_name) = &enum_name
                        && let Some(definition) = enums.get(enum_name)
                        && !definition.values.contains_key(key)
                    {
                        self.error(
                            target.span(),
                            format!("{path}.map.{key}"),
                            SchemaErrorKind::RefMapUnknownValue {
                                value: key.clone(),
                                enum_name: enum_name.clone(),
                            },
                        );
                    }
                    if !self.known_tables.contains(&target.get_ref().as_str()) {
                        self.error(
                            target.span(),
                            format!("{path}.map.{key}"),
                            SchemaErrorKind::UnknownTable {
                                table: target.get_ref().clone(),
                            },
                        );
                    }
                    out_map.insert(key.clone(), target.get_ref().clone());
                }
                Some(FieldRef::Polymorphic {
                    by: by.get_ref().clone(),
                    map: out_map,
                })
            }
        }
    }

    fn convert_default(
        &mut self,
        ty: &FieldType,
        value: &toml::Value,
        span: Range<usize>,
        path: &str,
        enums: &IndexMap<String, EnumDef>,
    ) -> Option<DefaultValue> {
        match ty {
            FieldType::Int { min, max } => match value {
                toml::Value::Integer(int) => {
                    if int < min || int > max {
                        self.error(
                            span,
                            path,
                            SchemaErrorKind::InvalidDefault {
                                field: path.to_owned(),
                                message: format!("{int} is outside {min}..={max}"),
                            },
                        );
                        None
                    } else {
                        Some(DefaultValue::Int(*int))
                    }
                }
                other => {
                    self.default_type_error(path, span, other, "integer");
                    None
                }
            },
            FieldType::String { max_length } => match value {
                toml::Value::String(string) => {
                    if string.len() > *max_length as usize {
                        self.error(
                            span,
                            path,
                            SchemaErrorKind::InvalidDefault {
                                field: path.to_owned(),
                                message: format!(
                                    "string length {} exceeds max_length {max_length}",
                                    string.len()
                                ),
                            },
                        );
                        None
                    } else {
                        Some(DefaultValue::String(string.clone()))
                    }
                }
                other => {
                    self.default_type_error(path, span, other, "string");
                    None
                }
            },
            FieldType::Bool => match value {
                toml::Value::Boolean(boolean) => Some(DefaultValue::Bool(*boolean)),
                other => {
                    self.default_type_error(path, span, other, "boolean");
                    None
                }
            },
            FieldType::Enum { name } => match value {
                toml::Value::String(variant) => {
                    let definition = enums.get(name)?;
                    if definition.values.contains_key(variant) {
                        Some(DefaultValue::Enum(variant.clone()))
                    } else {
                        self.error(
                            span,
                            path,
                            SchemaErrorKind::InvalidDefault {
                                field: path.to_owned(),
                                message: format!("`{variant}` is not a value of enum `{name}`"),
                            },
                        );
                        None
                    }
                }
                other => {
                    self.default_type_error(path, span, other, "enum variant name string");
                    None
                }
            },
            FieldType::List { item: element, .. } => match value {
                toml::Value::Array(values) => {
                    let mut out = Vec::with_capacity(values.len());
                    let mut ok = true;
                    for (index, value) in values.iter().enumerate() {
                        match self.convert_default(
                            element,
                            value,
                            span.clone(),
                            &format!("{path}[{index}]"),
                            enums,
                        ) {
                            Some(value) => out.push(value),
                            None => ok = false,
                        }
                    }
                    ok.then_some(DefaultValue::List(out))
                }
                other => {
                    self.default_type_error(path, span, other, "array");
                    None
                }
            },
            FieldType::Struct(fields) => match value {
                toml::Value::Table(table) => {
                    let mut out = IndexMap::new();
                    let mut ok = true;
                    for (key, value) in table {
                        match fields.iter().find(|field| field.name == *key) {
                            Some(field) => match self.convert_default(
                                &field.ty,
                                value,
                                span.clone(),
                                &format!("{path}.{key}"),
                                enums,
                            ) {
                                Some(value) => {
                                    out.insert(key.clone(), value);
                                }
                                None => ok = false,
                            },
                            None => {
                                self.error(
                                    span.clone(),
                                    format!("{path}.{key}"),
                                    SchemaErrorKind::InvalidDefault {
                                        field: format!("{path}.{key}"),
                                        message: format!("unknown struct field `{key}`"),
                                    },
                                );
                                ok = false;
                            }
                        }
                    }
                    for field in fields {
                        if !table.contains_key(&field.name) {
                            self.error(
                                span.clone(),
                                format!("{path}.{}", field.name),
                                SchemaErrorKind::InvalidDefault {
                                    field: format!("{path}.{}", field.name),
                                    message: "missing struct field in default".to_owned(),
                                },
                            );
                            ok = false;
                        }
                    }
                    ok.then_some(DefaultValue::Struct(out))
                }
                other => {
                    self.default_type_error(path, span, other, "table");
                    None
                }
            },
        }
    }

    fn default_type_error(
        &mut self,
        path: &str,
        span: Range<usize>,
        value: &toml::Value,
        expected: &str,
    ) {
        self.error(
            span,
            path,
            SchemaErrorKind::InvalidDefault {
                field: path.to_owned(),
                message: format!("expected {expected}, found {}", value.type_str()),
            },
        );
    }

    fn build_layout(
        &mut self,
        format: &str,
        spanned: &Spanned<RawLayout>,
        header_fields: &[Field],
        scope_fields: &[Field],
        enums: &IndexMap<String, EnumDef>,
    ) -> Layout {
        let raw = spanned.get_ref();
        let base = format!("layouts.{format}");

        let kind = match raw.kind.as_ref() {
            None => LayoutKind::Records,
            Some(kind) => match kind.get_ref().as_str() {
                "records" => LayoutKind::Records,
                "single" => LayoutKind::Single,
                other => {
                    self.error(
                        kind.span(),
                        format!("{base}.kind"),
                        SchemaErrorKind::InvalidLayout {
                            message: format!(
                                "unknown layout kind `{other}` (expected records or single)"
                            ),
                        },
                    );
                    LayoutKind::Records
                }
            },
        };

        let file = raw.file.as_ref().map(|file| file.get_ref().clone());
        let file_span = raw.file.as_ref().map(Spanned::span);
        let split = raw.split.as_ref().map(|split| *split.get_ref());
        let split_span = raw.split.as_ref().map(Spanned::span);
        if let Some(split) = split
            && split == 0
        {
            self.error(
                split_span.clone().unwrap_or(0..0),
                format!("{base}.split"),
                SchemaErrorKind::InvalidSplit { split },
            );
        }
        let mut builds = None;
        let mut builds_span = None;
        if let Some(raw_builds) = &raw.builds {
            builds_span = Some(raw_builds.span());
            let mut out = Vec::new();
            for (index, build) in raw_builds.get_ref().iter().enumerate() {
                match super::model::BuildKind::parse(build.get_ref()) {
                    Some(kind) => {
                        if !out.contains(&kind) {
                            out.push(kind);
                        }
                    }
                    None => self.error(
                        build.span(),
                        format!("{base}.builds[{index}]"),
                        SchemaErrorKind::UnknownBuild {
                            build: build.get_ref().clone(),
                        },
                    ),
                }
            }
            builds = Some(out);
        }

        let mut encodings = IndexMap::new();
        for (name, raw_encoding) in &raw.encodings {
            let path = format!("{base}.encodings.{name}");
            if let Some(encoding) = self.build_named_encoding(raw_encoding, &path) {
                encodings.insert(name.clone(), NamedEncoding { encoding });
            }
        }

        let mut header = Header::default();
        if let Some(raw_header) = &raw.header {
            header.magic = raw_header
                .get_ref()
                .magic
                .as_ref()
                .map(|magic| magic.get_ref().clone());
            let mut header_field_entries = Vec::new();
            for (index, item) in raw_header.get_ref().items.iter().enumerate() {
                let path = format!("{base}.header.items[{index}]");
                let raw_item = item.get_ref();
                if let Some(role_span) = &raw_item.role {
                    if raw_item.field.is_some() {
                        self.error(
                            raw_item
                                .field
                                .as_ref()
                                .map(Spanned::span)
                                .unwrap_or_else(|| role_span.span()),
                            format!("{path}.field"),
                            SchemaErrorKind::InvalidLayout {
                                message: "header item takes either `role` or `field`, not both"
                                    .to_owned(),
                            },
                        );
                        continue;
                    }
                    let role = match role_span.get_ref().as_str() {
                        "checksum" => Some(HeaderRole::Checksum),
                        "record_count" => Some(HeaderRole::RecordCount),
                        "version" => Some(HeaderRole::Version),
                        other => {
                            self.error(
                                role_span.span(),
                                format!("{path}.role"),
                                SchemaErrorKind::UnknownHeaderRole {
                                    role: other.to_owned(),
                                },
                            );
                            None
                        }
                    };
                    let encoding = ScalarEncoding::parse(raw_item.encoding.get_ref());
                    if encoding.is_none() {
                        self.error(
                            raw_item.encoding.span(),
                            format!("{path}.encoding"),
                            SchemaErrorKind::UnknownEncoding {
                                encoding: raw_item.encoding.get_ref().clone(),
                            },
                        );
                    }
                    if let (Some(role), Some(encoding)) = (role, encoding) {
                        header.items.push(HeaderItem {
                            name: raw_item.name.as_ref().map(|name| name.get_ref().clone()),
                            role,
                            encoding,
                        });
                    }
                } else if raw_item.field.is_some() {
                    let span = raw_header_item_span(raw_item);
                    header_field_entries.push((
                        RawLayoutItem {
                            field: raw_item.field.clone(),
                            encoding: raw_item.encoding.clone(),
                            prefix: raw_item.prefix.clone(),
                            length: raw_item.length.clone(),
                            pad: raw_item.pad.clone(),
                            pad_missing: raw_item.pad_missing.clone(),
                            count: raw_item.count.clone(),
                            scale: raw_item.scale.clone(),
                            items: raw_item.items.clone(),
                        },
                        span,
                    ));
                } else {
                    self.error(
                        raw_item.encoding.span(),
                        path,
                        SchemaErrorKind::InvalidLayout {
                            message: "header item needs `role` or `field`".to_owned(),
                        },
                    );
                }
            }
            header.fields = self.validate_layout_entries(
                &header_field_entries,
                header_fields,
                &format!("{base}.header.fields"),
                enums,
                &encodings,
            );
        }

        let items = self.validate_layout_items(
            &raw.items,
            scope_fields,
            &format!("{base}.items"),
            enums,
            &encodings,
        );

        Layout {
            kind,
            file,
            split,
            builds,
            eof: raw.eof.as_ref().is_some_and(|eof| *eof.get_ref()),
            header,
            items,
            encodings,
            file_span,
            split_span,
            builds_span,
        }
    }

    fn build_named_encoding(
        &mut self,
        spanned: &Spanned<RawNamedEncoding>,
        path: &str,
    ) -> Option<Encoding> {
        let raw = spanned.get_ref();
        let transform = match raw.transform.as_ref() {
            Some(transform) => match TextTransform::parse(transform.get_ref()) {
                Some(transform) => transform,
                None => {
                    self.error(
                        transform.span(),
                        format!("{path}.transform"),
                        SchemaErrorKind::InvalidLayout {
                            message: format!(
                                "unknown text transform `{}` (expected emf)",
                                transform.get_ref()
                            ),
                        },
                    );
                    return None;
                }
            },
            None => {
                self.error(
                    raw.encoding.span(),
                    format!("{path}.transform"),
                    SchemaErrorKind::InvalidLayout {
                        message: "a named text encoding needs `transform = \"emf\"`".to_owned(),
                    },
                );
                return None;
            }
        };
        match raw.encoding.get_ref().as_str() {
            "fixed_string" => {
                if raw.prefix.is_some() || raw.length_offset.is_some() {
                    self.error(
                        raw.encoding.span(),
                        format!("{path}.encoding"),
                        SchemaErrorKind::InvalidLayout {
                            message:
                                "fixed_string named encoding does not take prefix or length_offset"
                                    .to_owned(),
                        },
                    );
                    return None;
                }
                let length = match raw.length.as_ref().map(Spanned::get_ref) {
                    Some(RawLength::Fixed(length)) => *length,
                    Some(RawLength::Name(_)) => {
                        self.error(
                            raw.length
                                .as_ref()
                                .map(Spanned::span)
                                .unwrap_or_else(|| raw.encoding.span()),
                            format!("{path}.length"),
                            SchemaErrorKind::InvalidLayout {
                                message: "fixed_string named encoding needs an integer length"
                                    .to_owned(),
                            },
                        );
                        return None;
                    }
                    None => {
                        self.error(
                            raw.encoding.span(),
                            format!("{path}.length"),
                            SchemaErrorKind::InvalidLayout {
                                message: "fixed_string named encoding needs `length = <n>`"
                                    .to_owned(),
                            },
                        );
                        return None;
                    }
                };
                Some(Encoding::Text {
                    length: TextLength::Fixed {
                        length,
                        pad: raw.pad.as_ref().map(|pad| *pad.get_ref()).unwrap_or(0),
                    },
                    transform,
                })
            }
            "string" => {
                if raw.length.is_some() || raw.pad.is_some() {
                    self.error(
                        raw.encoding.span(),
                        format!("{path}.encoding"),
                        SchemaErrorKind::InvalidLayout {
                            message:
                                "string named encoding takes `prefix` and optional `length_offset`"
                                    .to_owned(),
                        },
                    );
                    return None;
                }
                let Some(prefix_span) = &raw.prefix else {
                    self.error(
                        raw.encoding.span(),
                        format!("{path}.prefix"),
                        SchemaErrorKind::InvalidLayout {
                            message: "string named encoding needs prefix `\"char\"` or `\"short\"`"
                                .to_owned(),
                        },
                    );
                    return None;
                };
                let Some(prefix) = LengthPrefix::parse(prefix_span.get_ref()) else {
                    self.error(
                        prefix_span.span(),
                        format!("{path}.prefix"),
                        SchemaErrorKind::UnknownPrefix {
                            prefix: prefix_span.get_ref().clone(),
                        },
                    );
                    return None;
                };
                Some(Encoding::Text {
                    length: TextLength::Prefix {
                        prefix,
                        offset: raw
                            .length_offset
                            .as_ref()
                            .map(|value| *value.get_ref())
                            .unwrap_or(0),
                    },
                    transform,
                })
            }
            other => {
                self.error(
                    raw.encoding.span(),
                    format!("{path}.encoding"),
                    SchemaErrorKind::InvalidLayout {
                        message: format!(
                            "unknown named encoding kind `{other}` (expected string or fixed_string)"
                        ),
                    },
                );
                None
            }
        }
    }

    fn validate_layout_items(
        &mut self,
        raw_items: &[Spanned<RawLayoutItem>],
        scope_fields: &[Field],
        base_path: &str,
        enums: &IndexMap<String, EnumDef>,
        named_encodings: &IndexMap<String, NamedEncoding>,
    ) -> Vec<LayoutItem> {
        let entries: Vec<(RawLayoutItem, Range<usize>)> = raw_items
            .iter()
            .map(|spanned| {
                (
                    spanned.get_ref().clone(),
                    layout_item_source_span(spanned.get_ref()),
                )
            })
            .collect();
        self.validate_layout_entries(&entries, scope_fields, base_path, enums, named_encodings)
    }

    fn validate_layout_entries(
        &mut self,
        raw_items: &[(RawLayoutItem, Range<usize>)],
        scope_fields: &[Field],
        base_path: &str,
        enums: &IndexMap<String, EnumDef>,
        named_encodings: &IndexMap<String, NamedEncoding>,
    ) -> Vec<LayoutItem> {
        let mut items = Vec::new();
        let mut positions: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, (raw, _span)) in raw_items.iter().enumerate() {
            if raw.field.is_none()
                && let Some(length) = &raw.length
                && let RawLength::Name(name) = length.get_ref()
            {
                positions.entry(name.clone()).or_default().push(index);
            }
        }
        let mut lengths = LengthScope {
            defined: HashMap::new(),
            positions,
            claimed_future: HashSet::new(),
        };

        for (index, (raw, item_span)) in raw_items.iter().enumerate() {
            let path = format!("{base_path}[{index}]");
            let item_span = item_span.clone();

            if raw.field.is_none()
                && let Some(length) = &raw.length
                && let RawLength::Name(name) = length.get_ref()
            {
                let encoding = ScalarEncoding::parse(raw.encoding.get_ref());
                let Some(encoding) = encoding else {
                    self.error(
                        raw.encoding.span(),
                        format!("{path}.encoding"),
                        SchemaErrorKind::UnknownEncoding {
                            encoding: raw.encoding.get_ref().clone(),
                        },
                    );
                    continue;
                };
                if !matches!(
                    encoding,
                    ScalarEncoding::Char
                        | ScalarEncoding::Short
                        | ScalarEncoding::Three
                        | ScalarEncoding::Int
                ) {
                    self.error(
                        raw.encoding.span(),
                        format!("{path}.encoding"),
                        SchemaErrorKind::InvalidLayout {
                            message: format!(
                                "length item encoding must be char, short, three or int, not `{}`",
                                raw.encoding.get_ref()
                            ),
                        },
                    );
                    continue;
                }
                if raw.prefix.is_some()
                    || raw.count.is_some()
                    || raw.pad.is_some()
                    || raw.pad_missing.is_some()
                    || raw.scale.is_some()
                    || !raw.items.is_empty()
                {
                    self.error(
                        item_span.clone(),
                        path.clone(),
                        SchemaErrorKind::InvalidLayout {
                            message: "length item only takes `length` and `encoding`".to_owned(),
                        },
                    );
                    continue;
                }
                if lengths.defined.contains_key(name) {
                    self.error(
                        length.span(),
                        format!("{path}.length"),
                        SchemaErrorKind::DuplicateLength { name: name.clone() },
                    );
                    continue;
                }
                let consumed = lengths.claimed_future.remove(name);
                lengths.defined.insert(
                    name.clone(),
                    LengthDef {
                        encoding,
                        consumed,
                        span: length.span(),
                        path: format!("{path}.length"),
                    },
                );
                items.push(LayoutItem {
                    field: None,
                    encoding: Encoding::Length {
                        name: name.clone(),
                        encoding,
                    },
                    span: Some(item_span),
                });
                continue;
            }

            let Some(field_name) = &raw.field else {
                if let Some(encoding) = self.validate_raw_layout_item(raw, &path) {
                    items.push(LayoutItem {
                        field: None,
                        encoding,
                        span: Some(item_span),
                    });
                }
                continue;
            };
            let Some(field) = scope_fields
                .iter()
                .find(|field| field.name == field_name.get_ref().as_str())
            else {
                self.error(
                    field_name.span(),
                    format!("{path}.field"),
                    SchemaErrorKind::MissingField {
                        field: field_name.get_ref().clone(),
                    },
                );
                continue;
            };
            let mut context = EncodingContext {
                enums,
                lengths: &mut lengths,
                item_index: index,
                named_encodings,
            };
            if let Some(encoding) =
                self.validate_encoding(raw, &field.name, &field.ty, &path, &mut context)
            {
                items.push(LayoutItem {
                    field: Some(field.name.clone()),
                    encoding,
                    span: Some(item_span),
                });
            }
        }

        for (name, def) in lengths.defined {
            if !def.consumed {
                self.error(def.span, def.path, SchemaErrorKind::LengthUnused { name });
            }
        }

        items
    }

    fn reference_length(
        &mut self,
        lengths: &mut LengthScope,
        name: &str,
        item_index: usize,
        span: Range<usize>,
        path: &str,
    ) -> Option<ScalarEncoding> {
        if let Some(def) = lengths.defined.get_mut(name) {
            if def.consumed {
                self.error(
                    span,
                    path,
                    SchemaErrorKind::LengthRefUsedTwice {
                        name: name.to_owned(),
                    },
                );
                None
            } else {
                def.consumed = true;
                Some(def.encoding)
            }
        } else if lengths
            .positions
            .get(name)
            .is_some_and(|positions| positions.iter().any(|&index| index > item_index))
        {
            lengths.claimed_future.insert(name.to_owned());
            self.error(
                span,
                path,
                SchemaErrorKind::LengthUsedBeforeDefinition {
                    name: name.to_owned(),
                },
            );
            None
        } else {
            self.error(
                span,
                path,
                SchemaErrorKind::LengthUndefined {
                    name: name.to_owned(),
                },
            );
            None
        }
    }

    fn validate_raw_layout_item(
        &mut self,
        raw: &RawLayoutItem,
        item_path: &str,
    ) -> Option<Encoding> {
        if raw.prefix.is_some()
            || raw.count.is_some()
            || raw.pad_missing.is_some()
            || !raw.items.is_empty()
        {
            self.error(
                raw.encoding.span(),
                format!("{item_path}.encoding"),
                SchemaErrorKind::InvalidLayout {
                    message: "an unbound reserved/raw layout item only takes a scalar or fixed_string encoding"
                        .to_owned(),
                },
            );
            return None;
        }
        let name = raw.encoding.get_ref().as_str();
        match name {
            "char" | "short" | "three" | "int" | "byte" => {
                if raw.length.is_some() {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::InvalidLayout {
                            message: format!("`{name}` encoding does not take a length"),
                        },
                    );
                    return None;
                }
                let scalar = ScalarEncoding::parse(name)?;
                if let Some(scale) = &raw.scale {
                    let numerator = *scale.get_ref().numerator.get_ref();
                    let denominator = *scale.get_ref().denominator.get_ref();
                    if numerator <= 0 || denominator <= 0 {
                        self.error(
                            scale.span(),
                            format!("{item_path}.scale"),
                            SchemaErrorKind::InvalidLayout {
                                message: "`scale` numerator and denominator must be positive"
                                    .to_owned(),
                            },
                        );
                        return None;
                    }
                    return Some(Encoding::Scaled {
                        encoding: scalar,
                        numerator,
                        denominator,
                    });
                }
                Some(match scalar {
                    ScalarEncoding::Char => Encoding::Char,
                    ScalarEncoding::Short => Encoding::Short,
                    ScalarEncoding::Three => Encoding::Three,
                    ScalarEncoding::Int => Encoding::Int,
                    ScalarEncoding::Byte => Encoding::Byte,
                })
            }
            "fixed_string" => {
                if raw.scale.is_some() {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::InvalidLayout {
                            message: "`scale` is only valid on a scalar integer encoding"
                                .to_owned(),
                        },
                    );
                    return None;
                }
                let Some(length) = &raw.length else {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::InvalidLayout {
                            message: "fixed_string requires a numeric `length`".to_owned(),
                        },
                    );
                    return None;
                };
                let RawLength::Fixed(length) = length.get_ref() else {
                    self.error(
                        length.span(),
                        format!("{item_path}.length"),
                        SchemaErrorKind::InvalidLayout {
                            message: "fixed_string `length` must be a number".to_owned(),
                        },
                    );
                    return None;
                };
                Some(Encoding::FixedString {
                    length: *length,
                    pad: raw.pad.as_ref().map(|pad| *pad.get_ref()).unwrap_or(0),
                })
            }
            other => {
                self.error(
                    raw.encoding.span(),
                    format!("{item_path}.encoding"),
                    SchemaErrorKind::InvalidLayout {
                        message: format!(
                            "unbound layout item must use a scalar or fixed_string encoding, not `{other}`"
                        ),
                    },
                );
                None
            }
        }
    }

    fn validate_encoding(
        &mut self,
        raw: &RawLayoutItem,
        field_name: &str,
        field_ty: &FieldType,
        item_path: &str,
        context: &mut EncodingContext<'_>,
    ) -> Option<Encoding> {
        let encoding_name = raw.encoding.get_ref().as_str();
        if let Some(named) = context.named_encodings.get(encoding_name) {
            if raw.prefix.is_some()
                || raw.length.is_some()
                || raw.count.is_some()
                || raw.pad.is_some()
                || raw.pad_missing.is_some()
                || raw.scale.is_some()
                || !raw.items.is_empty()
            {
                self.error(
                    raw.encoding.span(),
                    format!("{item_path}.encoding"),
                    SchemaErrorKind::InvalidLayout {
                        message: format!(
                            "named encoding `{encoding_name}` does not take inline encoding options"
                        ),
                    },
                );
                return None;
            }
            let inner = &named.encoding;
            let FieldType::String { max_length } = field_ty else {
                self.error(
                    raw.encoding.span(),
                    format!("{item_path}.encoding"),
                    SchemaErrorKind::IncompatibleEncoding {
                        field: field_name.to_owned(),
                        field_type: field_ty.kind_name().to_owned(),
                        encoding: inner.name(),
                    },
                );
                return None;
            };
            if let Encoding::Text { length, .. } = inner {
                let capacity = match length {
                    TextLength::Fixed { length, .. } => i64::from(*length),
                    TextLength::Prefix { prefix, offset } => {
                        (prefix.max_length() - i64::from(*offset)).max(0)
                    }
                };
                if i64::from(*max_length) > capacity {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::StringTooLongForEncoding {
                            field: field_name.to_owned(),
                            max_length: *max_length,
                            encoding: format!("named encoding `{encoding_name}`"),
                            max_bytes: capacity,
                        },
                    );
                    return None;
                }
            }
            return Some(Encoding::Named {
                name: encoding_name.to_owned(),
                encoding: Box::new(inner.clone()),
            });
        }
        if raw.pad_missing.is_some() && encoding_name != "array" {
            self.error(
                raw.encoding.span(),
                format!("{item_path}.encoding"),
                SchemaErrorKind::InvalidLayout {
                    message: "`pad_missing` is only valid on an array encoding".to_owned(),
                },
            );
            return None;
        }
        if raw.scale.is_some()
            && !matches!(encoding_name, "char" | "short" | "three" | "int" | "byte")
        {
            self.error(
                raw.encoding.span(),
                format!("{item_path}.encoding"),
                SchemaErrorKind::InvalidLayout {
                    message: "`scale` is only valid on a scalar integer encoding".to_owned(),
                },
            );
            return None;
        }
        match encoding_name {
            "char" | "short" | "three" | "int" | "byte" => {
                let scalar = ScalarEncoding::parse(encoding_name)?;
                if raw.length.is_some() || raw.prefix.is_some() || raw.count.is_some() {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::InvalidLayout {
                            message: format!(
                                "`{encoding_name}` encoding does not take length, prefix or count"
                            ),
                        },
                    );
                    return None;
                }
                if !self.check_scalar(
                    scalar,
                    field_name,
                    field_ty,
                    raw.encoding.span(),
                    item_path,
                    context.enums,
                ) {
                    return None;
                }
                if let Some(scale) = &raw.scale {
                    let numerator = *scale.get_ref().numerator.get_ref();
                    let denominator = *scale.get_ref().denominator.get_ref();
                    let mut bad = None;
                    if numerator <= 0 {
                        bad = Some(scale.get_ref().numerator.span());
                    } else if denominator <= 0 {
                        bad = Some(scale.get_ref().denominator.span());
                    }
                    if let Some(span) = bad {
                        self.error(
                            span,
                            format!("{item_path}.scale"),
                            SchemaErrorKind::InvalidLayout {
                                message: "`scale` numerator and denominator must be positive"
                                    .to_owned(),
                            },
                        );
                        return None;
                    }
                    if !matches!(field_ty, FieldType::Int { .. }) {
                        self.error(
                            scale.span(),
                            format!("{item_path}.scale"),
                            SchemaErrorKind::InvalidLayout {
                                message: "`scale` is only valid on an int field".to_owned(),
                            },
                        );
                        return None;
                    }
                    return Some(Encoding::Scaled {
                        encoding: scalar,
                        numerator,
                        denominator,
                    });
                }
                Some(match scalar {
                    ScalarEncoding::Char => Encoding::Char,
                    ScalarEncoding::Short => Encoding::Short,
                    ScalarEncoding::Three => Encoding::Three,
                    ScalarEncoding::Int => Encoding::Int,
                    ScalarEncoding::Byte => Encoding::Byte,
                })
            }
            "string" => {
                let named_length = match &raw.length {
                    Some(length) => match length.get_ref() {
                        RawLength::Name(name) => Some((name, length.span())),
                        RawLength::Fixed(_) => {
                            self.error(
                                length.span(),
                                format!("{item_path}.length"),
                                SchemaErrorKind::InvalidLayout {
                                    message: "string `length` must name a length item; use fixed_string for a fixed width"
                                        .to_owned(),
                                },
                            );
                            return None;
                        }
                    },
                    None => None,
                };
                let length = match (&raw.prefix, named_length) {
                    (Some(_), Some(_)) => {
                        self.error(
                            raw.encoding.span(),
                            format!("{item_path}.encoding"),
                            SchemaErrorKind::InvalidLayout {
                                message: "string takes either `prefix` or `length`, not both"
                                    .to_owned(),
                            },
                        );
                        return None;
                    }
                    (None, None) => {
                        self.error(
                            raw.encoding.span(),
                            format!("{item_path}.encoding"),
                            SchemaErrorKind::InvalidLayout {
                                message: "string encoding requires `prefix = \"char\" | \"short\"` or `length = \"<length item>\"`"
                                    .to_owned(),
                            },
                        );
                        return None;
                    }
                    (Some(prefix_span), None) => {
                        let Some(prefix) = LengthPrefix::parse(prefix_span.get_ref()) else {
                            self.error(
                                prefix_span.span(),
                                format!("{item_path}.prefix"),
                                SchemaErrorKind::UnknownPrefix {
                                    prefix: prefix_span.get_ref().clone(),
                                },
                            );
                            return None;
                        };
                        StringLength::Prefix(prefix)
                    }
                    (None, Some((name, length_span))) => {
                        let resolved = self.reference_length(
                            context.lengths,
                            name,
                            context.item_index,
                            length_span,
                            &format!("{item_path}.length"),
                        );
                        if let Some(encoding) = resolved {
                            let FieldType::String { max_length } = field_ty else {
                                self.error(
                                    raw.encoding.span(),
                                    format!("{item_path}.encoding"),
                                    SchemaErrorKind::IncompatibleEncoding {
                                        field: field_name.to_owned(),
                                        field_type: field_ty.kind_name().to_owned(),
                                        encoding: Encoding::Length {
                                            name: name.clone(),
                                            encoding,
                                        }
                                        .name(),
                                    },
                                );
                                return None;
                            };
                            let max_bytes = encoding.max_value();
                            if i64::from(*max_length) > max_bytes {
                                self.error(
                                    raw.encoding.span(),
                                    format!("{item_path}.encoding"),
                                    SchemaErrorKind::StringTooLongForEncoding {
                                        field: field_name.to_owned(),
                                        max_length: *max_length,
                                        encoding: format!("length `{name}` ({})", encoding.name()),
                                        max_bytes,
                                    },
                                );
                                return None;
                            }
                        } else if !matches!(field_ty, FieldType::String { .. }) {
                            self.error(
                                raw.encoding.span(),
                                format!("{item_path}.encoding"),
                                SchemaErrorKind::IncompatibleEncoding {
                                    field: field_name.to_owned(),
                                    field_type: field_ty.kind_name().to_owned(),
                                    encoding: format!("string(length `{name}`)"),
                                },
                            );
                            return None;
                        }
                        StringLength::Length(name.clone())
                    }
                };

                if let StringLength::Prefix(prefix) = &length {
                    let FieldType::String { max_length } = field_ty else {
                        self.error(
                            raw.encoding.span(),
                            format!("{item_path}.encoding"),
                            SchemaErrorKind::IncompatibleEncoding {
                                field: field_name.to_owned(),
                                field_type: field_ty.kind_name().to_owned(),
                                encoding: format!("string({})", prefix.name()),
                            },
                        );
                        return None;
                    };
                    let max_bytes = prefix.max_length();
                    if i64::from(*max_length) > max_bytes {
                        self.error(
                            raw.encoding.span(),
                            format!("{item_path}.encoding"),
                            SchemaErrorKind::StringTooLongForEncoding {
                                field: field_name.to_owned(),
                                max_length: *max_length,
                                encoding: format!("string({})", prefix.name()),
                                max_bytes,
                            },
                        );
                        return None;
                    }
                }
                Some(Encoding::String { length })
            }
            "fixed_string" => {
                let length = match &raw.length {
                    Some(length_span) => match length_span.get_ref() {
                        RawLength::Fixed(length) => *length,
                        RawLength::Name(_) => {
                            self.error(
                                length_span.span(),
                                format!("{item_path}.length"),
                                SchemaErrorKind::InvalidLayout {
                                    message: "fixed_string requires an integer `length`".to_owned(),
                                },
                            );
                            return None;
                        }
                    },
                    None => {
                        self.error(
                            raw.encoding.span(),
                            format!("{item_path}.encoding"),
                            SchemaErrorKind::InvalidLayout {
                                message: "fixed_string encoding requires `length = <n>`".to_owned(),
                            },
                        );
                        return None;
                    }
                };
                let pad = raw.pad.as_ref().map_or(0, |pad| *pad.get_ref());
                let FieldType::String { max_length } = field_ty else {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::IncompatibleEncoding {
                            field: field_name.to_owned(),
                            field_type: field_ty.kind_name().to_owned(),
                            encoding: format!("fixed_string({length})"),
                        },
                    );
                    return None;
                };
                if i64::from(*max_length) > i64::from(length) {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::StringTooLongForEncoding {
                            field: field_name.to_owned(),
                            max_length: *max_length,
                            encoding: format!("fixed_string({length})"),
                            max_bytes: i64::from(length),
                        },
                    );
                    return None;
                }
                Some(Encoding::FixedString { length, pad })
            }
            "array" => {
                let FieldType::List {
                    item: element_ty,
                    min_items,
                    max_items,
                } = field_ty
                else {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::IncompatibleEncoding {
                            field: field_name.to_owned(),
                            field_type: field_ty.kind_name().to_owned(),
                            encoding: "array".to_owned(),
                        },
                    );
                    return None;
                };
                let Some(count_span) = &raw.count else {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::InvalidLayout {
                            message: "array encoding requires `count = <n> | \"<length item>\"`"
                                .to_owned(),
                        },
                    );
                    return None;
                };
                let pad_missing = raw
                    .pad_missing
                    .as_ref()
                    .is_some_and(|value| *value.get_ref());
                let count = match count_span.get_ref() {
                    RawCount::Fixed(count) => {
                        if pad_missing {
                            if *count < *min_items || *count > *max_items {
                                self.error(
                                    count_span.span(),
                                    format!("{item_path}.count"),
                                    SchemaErrorKind::FixedArrayCountMismatch {
                                        field: field_name.to_owned(),
                                        count: *count,
                                        min_items: *min_items,
                                        max_items: *max_items,
                                    },
                                );
                            }
                            ArrayCount::FixedPadded(*count)
                        } else {
                            if *min_items != *count || *max_items != *count {
                                self.error(
                                    count_span.span(),
                                    format!("{item_path}.count"),
                                    SchemaErrorKind::FixedArrayCountMismatch {
                                        field: field_name.to_owned(),
                                        count: *count,
                                        min_items: *min_items,
                                        max_items: *max_items,
                                    },
                                );
                            }
                            ArrayCount::Fixed(*count)
                        }
                    }
                    RawCount::Length(name) => {
                        if pad_missing {
                            self.error(
                                count_span.span(),
                                format!("{item_path}.count"),
                                SchemaErrorKind::InvalidLayout {
                                    message: "`pad_missing` requires a fixed array count"
                                        .to_owned(),
                                },
                            );
                        }
                        let resolved = self.reference_length(
                            context.lengths,
                            name,
                            context.item_index,
                            count_span.span(),
                            &format!("{item_path}.count"),
                        );
                        if let Some(encoding) = resolved {
                            let max_items_enc = encoding.max_value();
                            if i64::from(*max_items) > max_items_enc {
                                self.error(
                                    count_span.span(),
                                    format!("{item_path}.count"),
                                    SchemaErrorKind::ListTooLongForEncoding {
                                        field: field_name.to_owned(),
                                        max_items: *max_items,
                                        encoding: format!("length `{name}` ({})", encoding.name()),
                                        max_items_enc,
                                    },
                                );
                            }
                        }
                        ArrayCount::Length(name.clone())
                    }
                };

                let items = match element_ty.as_ref() {
                    FieldType::Struct(subfields) => {
                        if raw.items.len() == 1
                            && raw
                                .items
                                .first()
                                .is_some_and(|item| item.get_ref().field.is_none())
                        {
                            let child = raw.items.first()?;
                            let child_path = format!("{item_path}.items[0]");
                            let encoding = self.validate_encoding(
                                child.get_ref(),
                                field_name,
                                element_ty,
                                &child_path,
                                context,
                            )?;
                            vec![LayoutItem {
                                field: None,
                                encoding,
                                span: Some(layout_item_source_span(child.get_ref())),
                            }]
                        } else {
                            self.validate_layout_items(
                                &raw.items,
                                subfields,
                                &format!("{item_path}.items"),
                                context.enums,
                                context.named_encodings,
                            )
                        }
                    }
                    _ => {
                        let child = match raw.items.as_slice() {
                            [child] if child.get_ref().field.is_none() => child,
                            _ => {
                                self.error(
                                    raw.encoding.span(),
                                    format!("{item_path}.items"),
                                    SchemaErrorKind::InvalidLayout {
                                        message:
                                            "an array of non-struct elements needs exactly one unbound element item"
                                                .to_owned(),
                                    },
                                );
                                return None;
                            }
                        };
                        let child_path = format!("{item_path}.items[0]");
                        let encoding = self.validate_encoding(
                            child.get_ref(),
                            field_name,
                            element_ty,
                            &child_path,
                            context,
                        )?;
                        vec![LayoutItem {
                            field: None,
                            encoding,
                            span: Some(layout_item_source_span(child.get_ref())),
                        }]
                    }
                };
                Some(Encoding::Array { count, items })
            }
            "struct" => {
                let FieldType::Struct(subfields) = field_ty else {
                    self.error(
                        raw.encoding.span(),
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::IncompatibleEncoding {
                            field: field_name.to_owned(),
                            field_type: field_ty.kind_name().to_owned(),
                            encoding: "struct".to_owned(),
                        },
                    );
                    return None;
                };
                let items = self.validate_layout_items(
                    &raw.items,
                    subfields,
                    &format!("{item_path}.items"),
                    context.enums,
                    context.named_encodings,
                );
                Some(Encoding::Struct { items })
            }
            other => {
                self.error(
                    raw.encoding.span(),
                    format!("{item_path}.encoding"),
                    SchemaErrorKind::UnknownEncoding {
                        encoding: other.to_owned(),
                    },
                );
                None
            }
        }
    }

    fn check_scalar(
        &mut self,
        encoding: ScalarEncoding,
        field_name: &str,
        field_ty: &FieldType,
        span: Range<usize>,
        item_path: &str,
        enums: &IndexMap<String, EnumDef>,
    ) -> bool {
        let enc_min = 0;
        let enc_max = encoding.max_value();
        match field_ty {
            FieldType::Int { min, max } => {
                if *min < enc_min || *max > enc_max {
                    self.error(
                        span,
                        format!("{item_path}.encoding"),
                        SchemaErrorKind::BoundExceedsEncoding {
                            field: field_name.to_owned(),
                            encoding: encoding.name().to_owned(),
                            min: *min,
                            max: *max,
                            enc_min,
                            enc_max,
                        },
                    );
                    false
                } else {
                    true
                }
            }
            FieldType::Bool => true,
            FieldType::Enum { name } => {
                if let Some(definition) = enums.get(name) {
                    for value in definition.values.values() {
                        if *value < enc_min || *value > enc_max {
                            self.error(
                                span.clone(),
                                format!("{item_path}.encoding"),
                                SchemaErrorKind::EnumValueExceedsEncoding {
                                    field: field_name.to_owned(),
                                    enum_name: name.clone(),
                                    value: *value,
                                    encoding: encoding.name().to_owned(),
                                    enc_min,
                                    enc_max,
                                },
                            );
                            return false;
                        }
                    }
                }
                true
            }
            other => {
                self.error(
                    span,
                    format!("{item_path}.encoding"),
                    SchemaErrorKind::IncompatibleEncoding {
                        field: field_name.to_owned(),
                        field_type: other.kind_name().to_owned(),
                        encoding: encoding.name().to_owned(),
                    },
                );
                false
            }
        }
    }
}

fn is_hex_color(text: &str) -> bool {
    let Some(hex) = text.strip_prefix('#') else {
        return false;
    };
    hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_map_glyph(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut chars = trimmed.chars();
    if chars.next().is_some() && chars.next().is_none() {
        return true;
    }
    trimmed.len() <= 32
        && trimmed
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn valid_resource_name(name: &str) -> bool {
    let Some((file, resource)) = name.split_once(':') else {
        return false;
    };
    crate::gfx_lib::library_number(file).is_some()
        && !resource.is_empty()
        && resource.bytes().all(|byte| byte.is_ascii_digit())
}

fn raw_header_item_span(raw: &RawHeaderItem) -> Range<usize> {
    let mut spans: Vec<Range<usize>> = Vec::new();
    if let Some(field) = &raw.field {
        spans.push(field.span());
    }
    spans.push(raw.encoding.span());
    if let Some(prefix) = &raw.prefix {
        spans.push(prefix.span());
    }
    let start = spans.iter().map(|span| span.start).min().unwrap_or(0);
    let end = spans.iter().map(|span| span.end).max().unwrap_or(0);
    start..end
}

fn layout_item_source_span(raw: &RawLayoutItem) -> Range<usize> {
    raw.field
        .as_ref()
        .map(|field| field.span())
        .or_else(|| raw.length.as_ref().map(|length| length.span()))
        .unwrap_or_else(|| raw.encoding.span())
}

struct LengthDef {
    encoding: ScalarEncoding,
    consumed: bool,
    span: Range<usize>,
    path: String,
}

struct LengthScope {
    defined: HashMap<String, LengthDef>,
    positions: HashMap<String, Vec<usize>>,
    claimed_future: HashSet<String>,
}

struct EncodingContext<'a> {
    enums: &'a IndexMap<String, EnumDef>,
    lengths: &'a mut LengthScope,
    item_index: usize,
    named_encodings: &'a IndexMap<String, NamedEncoding>,
}
