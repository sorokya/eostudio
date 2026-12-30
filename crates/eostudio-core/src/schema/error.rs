//! Schema parsing and validation errors.

use std::fmt;
use std::ops::Deref;

/// A single schema error with its source location and path when available.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaError {
    /// File name supplied to [`crate::schema::Schema::parse`].
    pub file: String,
    /// 1-based line number, when known from a TOML span.
    pub line: Option<u32>,
    /// 1-based column number, when known from a TOML span.
    pub column: Option<u32>,
    /// Field or layout path, e.g. `fields.trades.of.fields.item_id`.
    pub path: String,
    pub kind: SchemaErrorKind,
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if let (Some(line), Some(column)) = (self.line, self.column) {
            write!(f, ":{line}:{column}")?;
        }
        write!(f, ": {}", self.kind)?;
        if !self.path.is_empty() {
            write!(f, " (at {})", self.path)?;
        }
        Ok(())
    }
}

impl std::error::Error for SchemaError {}

/// One or more schema errors, as returned by parsing and validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaErrors(pub Vec<SchemaError>);

/// A non-fatal schema warning with its source location and path when available.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaWarning {
    pub file: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub path: String,
    pub kind: SchemaWarningKind,
}

impl fmt::Display for SchemaWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.file)?;
        if let (Some(line), Some(column)) = (self.line, self.column) {
            write!(f, ":{line}:{column}")?;
        }
        write!(f, ": warning: {}", self.kind)?;
        if !self.path.is_empty() {
            write!(f, " (at {})", self.path)?;
        }
        Ok(())
    }
}

/// The specific non-fatal schema warning.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SchemaWarningKind {
    #[error("unknown enum attribute `{attr}` on `{enum_name}.{value}` is kept but ignored")]
    UnknownEnumAttr {
        enum_name: String,
        value: String,
        attr: String,
    },
}

impl SchemaErrors {
    pub fn errors(&self) -> &[SchemaError] {
        &self.0
    }

    pub fn into_inner(self) -> Vec<SchemaError> {
        self.0
    }
}

impl fmt::Display for SchemaErrors {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, error) in self.0.iter().enumerate() {
            if index > 0 {
                writeln!(f)?;
            }
            write!(f, "{error}")?;
        }
        Ok(())
    }
}

impl std::error::Error for SchemaErrors {}

impl Deref for SchemaErrors {
    type Target = [SchemaError];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl IntoIterator for SchemaErrors {
    type Item = SchemaError;
    type IntoIter = std::vec::IntoIter<SchemaError>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl From<Vec<SchemaError>> for SchemaErrors {
    fn from(errors: Vec<SchemaError>) -> Self {
        Self(errors)
    }
}

/// The specific schema problem, with `thiserror` display messages.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SchemaErrorKind {
    #[error("TOML parse error: {message}")]
    Toml { message: String },
    #[error("duplicate field name `{name}`")]
    DuplicateField { name: String },
    #[error("unknown role `{role}`")]
    UnknownRole { role: String },
    #[error("graphic field file `{file}` must be a graphics library name like `gfx021`")]
    InvalidGraphicFile { file: String },
    #[error("unknown table `{table}`")]
    UnknownTable { table: String },
    #[error("unknown enum `{name}`")]
    UnknownEnum { name: String },
    #[error("polymorphic ref `by` field `{field}` is not an enum field")]
    RefByNotEnum { field: String },
    #[error("ref map key `{value}` is not a value of enum `{enum_name}`")]
    RefMapUnknownValue { value: String, enum_name: String },
    #[error("layout item binds to missing field `{field}`")]
    MissingField { field: String },
    #[error("field `{field}` of type {field_type} cannot be encoded as {encoding}")]
    IncompatibleEncoding {
        field: String,
        field_type: String,
        encoding: String,
    },
    #[error(
        "field `{field}` range {min}..={max} does not fit encoding `{encoding}` ({enc_min}..={enc_max})"
    )]
    BoundExceedsEncoding {
        field: String,
        encoding: String,
        min: i64,
        max: i64,
        enc_min: i64,
        enc_max: i64,
    },
    #[error(
        "enum `{enum_name}` value {value} of field `{field}` does not fit encoding `{encoding}` ({enc_min}..={enc_max})"
    )]
    EnumValueExceedsEncoding {
        field: String,
        enum_name: String,
        value: i64,
        encoding: String,
        enc_min: i64,
        enc_max: i64,
    },
    #[error("field `{field}` max length {max_length} exceeds {encoding} capacity {max_bytes}")]
    StringTooLongForEncoding {
        field: String,
        max_length: u32,
        encoding: String,
        max_bytes: i64,
    },
    #[error("layout length item `{name}` is defined more than once in the same scope")]
    DuplicateLength { name: String },
    #[error("layout length item `{name}` is never referenced")]
    LengthUnused { name: String },
    #[error("layout length `{name}` is not defined in this scope")]
    LengthUndefined { name: String },
    #[error("layout length `{name}` is referenced before its definition")]
    LengthUsedBeforeDefinition { name: String },
    #[error("layout length `{name}` has more than one consumer")]
    LengthRefUsedTwice { name: String },
    #[error("field `{field}` max_items {max_items} exceeds `{encoding}` capacity {max_items_enc}")]
    ListTooLongForEncoding {
        field: String,
        max_items: u32,
        encoding: String,
        max_items_enc: i64,
    },
    #[error(
        "fixed array count {count} for field `{field}` does not match list bounds {min_items}..={max_items}"
    )]
    FixedArrayCountMismatch {
        field: String,
        count: u32,
        min_items: u32,
        max_items: u32,
    },
    #[error("unknown header item role `{role}`")]
    UnknownHeaderRole { role: String },
    #[error("unknown encoding `{encoding}`")]
    UnknownEncoding { encoding: String },
    #[error("unknown string length prefix `{prefix}`")]
    UnknownPrefix { prefix: String },
    #[error("invalid field type: {message}")]
    InvalidType { message: String },
    #[error("invalid default value for `{field}`: {message}")]
    InvalidDefault { field: String, message: String },
    #[error("invalid layout: {message}")]
    InvalidLayout { message: String },
    #[error("owner field `{field}` is not an int field")]
    OwnerFieldNotInt { field: String },
    #[error("attach_to requires an owner field (set owner_field or an `owner` role)")]
    MissingOwnerField,
    #[error("table declares more than one `id` field: {fields}")]
    MultipleIdFields { fields: String },
    #[error("field `{field}` has the `id` role but is not an int field")]
    IdFieldNotInt { field: String },
    #[error("field `{field}` cannot have the `id` role in an attached table")]
    IdFieldAttached { field: String },
    #[error("condition field `{field}` does not exist")]
    ConditionFieldMissing { field: String },
    #[error(
        "condition field `{field}` is a {field_type} field; conditions need an enum or int field"
    )]
    ConditionFieldNotEnumOrInt { field: String, field_type: String },
    #[error("condition on field `{field}` has no values")]
    ConditionEmpty { field: String },
    #[error("condition value `{value}` is invalid for field `{field}`: {message}")]
    ConditionValueInvalid {
        field: String,
        value: String,
        message: String,
    },
    #[error("condition on field `{field}` is invalid: {message}")]
    ConditionInvalid { field: String, message: String },
    #[error("condition flag `{flag}` needs an enum field, but `{field}` is a {field_type} field")]
    ConditionFlagNotEnum {
        field: String,
        field_type: String,
        flag: String,
    },
    #[error("enum `{enum_name}` has no flag `{flag}`")]
    ConditionFlagUnknown {
        field: String,
        enum_name: String,
        flag: String,
    },
    #[error("enum `{enum_name}` flag `{flag}` names `{value}`, which is not a value of the enum")]
    EnumFlagUnknownValue {
        enum_name: String,
        flag: String,
        value: String,
    },
    #[error("enum `{enum_name}` has no value `{value}`")]
    EnumAttrUnknownValue { enum_name: String, value: String },
    #[error("invalid enum attribute `{enum_name}.{value}.{attr}`: {message}")]
    EnumAttrInvalidValue {
        enum_name: String,
        value: String,
        attr: String,
        message: String,
    },
    #[error("invalid case bounds for field `{field}`: {message}")]
    InvalidCaseBounds { field: String, message: String },
    #[error("duplicate map layer key `{key}`")]
    DuplicateMapLayer { key: String },
    #[error("unknown map layer role `{role}`")]
    UnknownMapLayerRole { role: String },
    #[error("invalid string table schema: {message}")]
    InvalidStringsSchema { message: String },
    #[error("invalid map layer: {message}")]
    InvalidMapLayer { message: String },
    #[error("layout refers to unknown named encoding `{name}`")]
    UnknownNamedEncoding { name: String },
    #[error("invalid string table schema: {message}")]
    InvalidStringSchema { message: String },
    #[error("invalid file path `{file}`: {reason}")]
    InvalidFile { file: String, reason: String },
    #[error("file `{file}` clashes with {with}")]
    FileClash { file: String, with: String },
    #[error("table name `{table}` clashes with a project folder")]
    TableNameClash { table: String },
    #[error("invalid table name `{table}`: {reason}")]
    InvalidTableName { table: String, reason: String },
    #[error("table `{table}` does not match its file name `{file}` (expected `{expected}.toml`)")]
    TableFileNameMismatch {
        table: String,
        file: String,
        expected: String,
    },
    #[error("unknown icon `{icon}`")]
    UnknownIcon { icon: String },
    #[error("unknown build `{build}` (expected server, client, eoserv or deep)")]
    UnknownBuild { build: String },
    #[error("invalid split size {split} (use a number of records from 1)")]
    InvalidSplit { split: u32 },
}

impl SchemaErrorKind {
    /// Short variant name useful in tests and diagnostics.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Toml { .. } => "toml",
            Self::DuplicateField { .. } => "duplicate_field",
            Self::UnknownRole { .. } => "unknown_role",
            Self::InvalidGraphicFile { .. } => "invalid_graphic_file",
            Self::UnknownTable { .. } => "unknown_table",
            Self::UnknownEnum { .. } => "unknown_enum",
            Self::RefByNotEnum { .. } => "ref_by_not_enum",
            Self::RefMapUnknownValue { .. } => "ref_map_unknown_value",
            Self::MissingField { .. } => "missing_field",
            Self::IncompatibleEncoding { .. } => "incompatible_encoding",
            Self::BoundExceedsEncoding { .. } => "bound_exceeds_encoding",
            Self::EnumValueExceedsEncoding { .. } => "enum_value_exceeds_encoding",
            Self::StringTooLongForEncoding { .. } => "string_too_long_for_encoding",
            Self::DuplicateLength { .. } => "duplicate_length",
            Self::LengthUnused { .. } => "length_unused",
            Self::LengthUndefined { .. } => "length_undefined",
            Self::LengthUsedBeforeDefinition { .. } => "length_used_before_definition",
            Self::LengthRefUsedTwice { .. } => "length_ref_used_twice",
            Self::ListTooLongForEncoding { .. } => "list_too_long_for_encoding",
            Self::FixedArrayCountMismatch { .. } => "fixed_array_count_mismatch",
            Self::UnknownHeaderRole { .. } => "unknown_header_role",
            Self::UnknownEncoding { .. } => "unknown_encoding",
            Self::UnknownPrefix { .. } => "unknown_prefix",
            Self::InvalidType { .. } => "invalid_type",
            Self::InvalidDefault { .. } => "invalid_default",
            Self::InvalidLayout { .. } => "invalid_layout",
            Self::OwnerFieldNotInt { .. } => "owner_field_not_int",
            Self::MissingOwnerField => "missing_owner_field",
            Self::MultipleIdFields { .. } => "multiple_id_fields",
            Self::IdFieldNotInt { .. } => "id_field_not_int",
            Self::IdFieldAttached { .. } => "id_field_attached",
            Self::ConditionFieldMissing { .. } => "condition_field_missing",
            Self::ConditionFieldNotEnumOrInt { .. } => "condition_field_not_enum_or_int",
            Self::ConditionEmpty { .. } => "condition_empty",
            Self::ConditionValueInvalid { .. } => "condition_value_invalid",
            Self::ConditionInvalid { .. } => "condition_invalid",
            Self::ConditionFlagNotEnum { .. } => "condition_flag_not_enum",
            Self::ConditionFlagUnknown { .. } => "condition_flag_unknown",
            Self::EnumFlagUnknownValue { .. } => "enum_flag_unknown_value",
            Self::EnumAttrUnknownValue { .. } => "enum_attr_unknown_value",
            Self::EnumAttrInvalidValue { .. } => "enum_attr_invalid_value",
            Self::InvalidCaseBounds { .. } => "invalid_case_bounds",
            Self::DuplicateMapLayer { .. } => "duplicate_map_layer",
            Self::UnknownMapLayerRole { .. } => "unknown_map_layer_role",
            Self::InvalidStringsSchema { .. } => "invalid_strings_schema",
            Self::InvalidMapLayer { .. } => "invalid_map_layer",
            Self::UnknownNamedEncoding { .. } => "unknown_named_encoding",
            Self::InvalidStringSchema { .. } => "invalid_string_schema",
            Self::InvalidFile { .. } => "invalid_file",
            Self::FileClash { .. } => "file_clash",
            Self::TableNameClash { .. } => "table_name_clash",
            Self::InvalidTableName { .. } => "invalid_table_name",
            Self::TableFileNameMismatch { .. } => "table_file_name_mismatch",
            Self::UnknownIcon { .. } => "unknown_icon",
            Self::UnknownBuild { .. } => "unknown_build",
            Self::InvalidSplit { .. } => "invalid_split",
        }
    }
}

/// Converts a byte offset into a 1-based line and column.
pub(crate) fn location(source: &str, offset: usize) -> (u32, u32) {
    let offset = offset.min(source.len());
    let mut line = 1_u32;
    let mut line_start = 0_usize;
    for (index, byte) in source.as_bytes()[..offset].iter().enumerate() {
        if *byte == b'\n' {
            line += 1;
            line_start = index + 1;
        }
    }
    let column = source[line_start..offset].chars().count() as u32 + 1;
    (line, column)
}
