//! Schema-driven record codec (M1.3, DESIGN.md §4.8).
//!
//! EO numbers are read and written only through `eolib::data::{EoReader,
//! EoWriter}`. Strings are decoded/encoded with the lossless Windows-1252
//! mapping in `eostudio_core::text` so every byte string round-trips.
//!
//! Fields with a schema `ref` are decoded and encoded as numeric
//! `Value::Int` ids. In a project they hold keys (`Value::Ref`): convert them
//! with `eostudio_core::record::ids_to_refs` after decoding and
//! `eostudio_core::record::refs_to_ids` before encoding. `encode` accepts only
//! `Value::Int` for reference fields and rejects `Value::Ref`.

use std::collections::HashMap;
use std::fmt;

use eolib::data::{EoReader, EoWriter};
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{
    ArrayCount, DefaultValue, Encoding, Field, FieldType, Header as SchemaHeader, HeaderRole,
    Layout, LayoutItem, LayoutKind, LengthPrefix, ScalarEncoding, Schema, StringLength, TextLength,
};
use eostudio_core::text::{decode_cp1252, encode_cp1252};

/// File header values declared by a layout.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Header {
    /// Literal magic (for example `EIF`), when the layout declares one.
    pub magic: Option<String>,
    /// Values of the layout's `checksum` header items, in layout order.
    pub checksums: Vec<i64>,
    /// The record count read from the header, or `None` when records run to EOF.
    pub record_count: Option<i64>,
    /// The version byte, when the layout declares one.
    pub version: Option<i64>,
}

impl Header {
    /// Returns the first checksum value, if any.
    pub fn checksum(&self) -> Option<i64> {
        self.checksums.first().copied()
    }
}

/// A single codec error, always carrying offset, record index (decode/encode)
/// and field path when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodecError {
    /// Byte offset in the input (decode) or output (encode).
    pub offset: usize,
    /// Record index, `None` for header errors.
    pub record: Option<usize>,
    /// Field path such as `str_requirement` or `skills[2].skill_id`.
    pub field: String,
    pub kind: CodecErrorKind,
}

impl CodecError {
    fn new(
        offset: usize,
        record: Option<usize>,
        field: impl Into<String>,
        kind: CodecErrorKind,
    ) -> Self {
        Self {
            offset,
            record,
            field: field.into(),
            kind,
        }
    }

    /// The record index when the error is inside a record.
    pub fn record_index(&self) -> Option<usize> {
        self.record
    }

    /// The byte offset in the input or output.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// The field path.
    pub fn field_path(&self) -> &str {
        &self.field
    }
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.kind)?;
        write!(f, " (offset {:#x}", self.offset)?;
        if let Some(record) = self.record {
            write!(f, ", record {record}")?;
        }
        if !self.field.is_empty() {
            write!(f, ", field {}", self.field)?;
        }
        write!(f, ")")
    }
}

impl std::error::Error for CodecError {}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodecErrorKind {
    #[error("unknown layout `{layout}`")]
    UnknownLayout { layout: String },
    #[error("unexpected end of file: need {needed} byte(s), {available} remain")]
    Truncated { needed: usize, available: usize },
    #[error("bad magic: expected {expected}, found {found:?}")]
    BadMagic { expected: String, found: Vec<u8> },
    #[error("trailing bytes after the declared records")]
    TrailingBytes,
    #[error("{message}")]
    OutOfRange { message: String },
    #[error("unknown value {value} for enum `{enum_name}`")]
    UnknownEnum { value: i64, enum_name: String },
    #[error("{message}")]
    InvalidValue { message: String },
    #[error("character at byte {offset:#x} is not Windows-1252: U+{code:04X}")]
    Unencodable { offset: usize, code: u32 },
    #[error("write failed: {message}")]
    Write { message: String },
    #[error("layout refers to missing field `{field}`")]
    MissingField { field: String },
    #[error("layout item has no field binding")]
    UnboundItem,
}

#[derive(Debug)]
struct Cursor {
    reader: EoReader,
    total: usize,
}

impl Cursor {
    fn new(bytes: &[u8]) -> Self {
        Self {
            reader: EoReader::new(bytes.to_vec().into()),
            total: bytes.len(),
        }
    }

    fn offset(&self) -> usize {
        self.total - self.reader.remaining()
    }

    fn remaining(&self) -> usize {
        self.reader.remaining()
    }

    fn read_bytes(
        &mut self,
        length: usize,
        record: Option<usize>,
        field: &str,
    ) -> Result<Vec<u8>, CodecError> {
        let start = self.offset();
        let available = self.reader.remaining();
        if available < length {
            return Err(CodecError::new(
                start,
                record,
                field,
                CodecErrorKind::Truncated {
                    needed: length,
                    available,
                },
            ));
        }
        let bytes = self.reader.get_bytes(length);
        if bytes.len() != length {
            return Err(CodecError::new(
                start,
                record,
                field,
                CodecErrorKind::Truncated {
                    needed: length,
                    available: bytes.len(),
                },
            ));
        }
        Ok(bytes)
    }

    fn read_scalar(
        &mut self,
        encoding: ScalarEncoding,
        record: Option<usize>,
        field: &str,
    ) -> Result<i64, CodecError> {
        let width = scalar_width(encoding);
        let start = self.offset();
        let available = self.reader.remaining();
        if available < width {
            return Err(CodecError::new(
                start,
                record,
                field,
                CodecErrorKind::Truncated {
                    needed: width,
                    available,
                },
            ));
        }
        let value = match encoding {
            ScalarEncoding::Char => i64::from(self.reader.get_char()),
            ScalarEncoding::Short => i64::from(self.reader.get_short()),
            ScalarEncoding::Three => i64::from(self.reader.get_three()),
            ScalarEncoding::Int => i64::from(self.reader.get_int()),
            ScalarEncoding::Byte => i64::from(self.reader.get_byte()),
        };
        if value < 0 || value > encoding.max_value() {
            return Err(CodecError::new(
                start,
                record,
                field,
                CodecErrorKind::OutOfRange {
                    message: format!(
                        "decoded value {value} does not fit {} (0..={})",
                        encoding.name(),
                        encoding.max_value()
                    ),
                },
            ));
        }
        Ok(value)
    }
}

struct Encoder {
    writer: EoWriter,
    offset: usize,
}

impl Encoder {
    fn new() -> Self {
        Self {
            writer: EoWriter::new(),
            offset: 0,
        }
    }

    fn add_bytes(
        &mut self,
        bytes: &[u8],
        record: Option<usize>,
        field: &str,
    ) -> Result<(), CodecError> {
        let start = self.offset;
        let _ = (start, record, field);
        self.writer.add_bytes(bytes);
        self.offset += bytes.len();
        Ok(())
    }

    fn add_scalar(
        &mut self,
        encoding: ScalarEncoding,
        value: i64,
        record: Option<usize>,
        field: &str,
    ) -> Result<(), CodecError> {
        let start = self.offset;
        if value < 0 || value > encoding.max_value() {
            return Err(CodecError::new(
                start,
                record,
                field,
                CodecErrorKind::OutOfRange {
                    message: format!(
                        "value {value} does not fit {} (0..={})",
                        encoding.name(),
                        encoding.max_value()
                    ),
                },
            ));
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
        result.map_err(|error| {
            CodecError::new(
                start,
                record,
                field,
                CodecErrorKind::Write {
                    message: error.to_string(),
                },
            )
        })?;
        self.offset += scalar_width(encoding);
        Ok(())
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

fn raw_item_width(encoding: &Encoding) -> Option<usize> {
    match encoding {
        Encoding::Char | Encoding::Byte => Some(1),
        Encoding::Short => Some(2),
        Encoding::Three => Some(3),
        Encoding::Int => Some(4),
        Encoding::Scaled { encoding, .. } => Some(scalar_width(*encoding)),
        Encoding::FixedString { length, .. } => Some(*length as usize),
        _ => None,
    }
}

fn scalar_encoding_for_prefix(prefix: LengthPrefix) -> ScalarEncoding {
    match prefix {
        LengthPrefix::Char => ScalarEncoding::Char,
        LengthPrefix::Short => ScalarEncoding::Short,
    }
}

fn join_path(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}.{name}")
    }
}

fn join_index(prefix: &str, index: usize) -> String {
    format!("{prefix}[{index}]")
}

/// Decodes a record file using a schema's named layout.
///
/// Rejects truncation and, for layouts with a header record count, trailing
/// bytes. Layouts without a record count read records until EOF.
pub fn decode(
    schema: &Schema,
    layout_name: &str,
    bytes: &[u8],
) -> Result<(Header, Vec<Record>), CodecError> {
    let layout = schema.layout(layout_name).ok_or_else(|| {
        CodecError::new(
            0,
            None,
            "layout",
            CodecErrorKind::UnknownLayout {
                layout: layout_name.to_owned(),
            },
        )
    })?;
    let mut cursor = Cursor::new(bytes);
    let header = decode_header(layout, &mut cursor)?;

    let mut records = Vec::new();
    if let Some(count) = header.record_count {
        let count = usize::try_from(count).map_err(|_| {
            CodecError::new(
                0,
                None,
                "header.record_count",
                CodecErrorKind::OutOfRange {
                    message: format!("record count {count} is negative"),
                },
            )
        })?;
        if count <= 4096 {
            records.reserve(count);
        }
        for record_index in 0..count {
            let mut record = default_record(&schema.fields, schema);
            decode_record_items(
                schema,
                &schema.fields,
                &layout.items,
                &mut cursor,
                Some(record_index),
                "",
                &mut record,
            )?;
            records.push(record);
        }
        if cursor.remaining() != 0 {
            return Err(CodecError::new(
                cursor.offset(),
                Some(records.len()),
                "",
                CodecErrorKind::TrailingBytes,
            ));
        }
    } else {
        while cursor.remaining() != 0 {
            let record_index = records.len();
            let before = cursor.offset();
            let mut record = default_record(&schema.fields, schema);
            decode_record_items(
                schema,
                &schema.fields,
                &layout.items,
                &mut cursor,
                Some(record_index),
                "",
                &mut record,
            )?;
            if cursor.offset() == before {
                return Err(CodecError::new(
                    before,
                    Some(record_index),
                    "",
                    CodecErrorKind::InvalidValue {
                        message: "layout record consumes no bytes; cannot terminate at EOF"
                            .to_owned(),
                    },
                ));
            }
            records.push(record);
        }
    }
    Ok((header, records))
}

/// Decodes one document (for example an EMF map) using a single-document
/// layout. Header fields are bound from `layout.header.fields` and the body
/// from `layout.items`, both against the schema's document fields (header
/// fields plus synthetic layer fields for map schemas).
pub fn decode_single(
    schema: &Schema,
    layout_name: &str,
    bytes: &[u8],
) -> Result<(Header, Record), CodecError> {
    let layout = schema.layout(layout_name).ok_or_else(|| {
        CodecError::new(
            0,
            None,
            "layout",
            CodecErrorKind::UnknownLayout {
                layout: layout_name.to_owned(),
            },
        )
    })?;
    if layout.kind != LayoutKind::Single {
        return Err(CodecError::new(
            0,
            None,
            "layout.kind",
            CodecErrorKind::InvalidValue {
                message: format!("layout `{layout_name}` is not a single-document layout"),
            },
        ));
    }
    let mut cursor = Cursor::new(bytes);
    let header = decode_header(layout, &mut cursor)?;
    let fields = schema.document_fields();
    let mut record = Record::new();
    decode_record_items(
        schema,
        &fields,
        &layout.header.fields,
        &mut cursor,
        None,
        "header",
        &mut record,
    )?;
    decode_record_items(
        schema,
        &fields,
        &layout.items,
        &mut cursor,
        None,
        "",
        &mut record,
    )?;
    if cursor.remaining() != 0 {
        return Err(CodecError::new(
            cursor.offset(),
            None,
            "",
            CodecErrorKind::TrailingBytes,
        ));
    }
    Ok((header, record))
}

/// Encodes one document using a single-document layout.
pub fn encode_single(
    schema: &Schema,
    layout_name: &str,
    header: &Header,
    record: &Record,
) -> Result<Vec<u8>, CodecError> {
    let layout = schema.layout(layout_name).ok_or_else(|| {
        CodecError::new(
            0,
            None,
            "layout",
            CodecErrorKind::UnknownLayout {
                layout: layout_name.to_owned(),
            },
        )
    })?;
    if layout.kind != LayoutKind::Single {
        return Err(CodecError::new(
            0,
            None,
            "layout.kind",
            CodecErrorKind::InvalidValue {
                message: format!("layout `{layout_name}` is not a single-document layout"),
            },
        ));
    }
    let mut encoder = Encoder::new();
    encode_header(layout, header, 0, &mut encoder)?;
    let fields = schema.document_fields();
    encode_record_items(
        schema,
        &fields,
        &layout.header.fields,
        record,
        &mut encoder,
        None,
        "header",
    )?;
    encode_record_items(
        schema,
        &fields,
        &layout.items,
        record,
        &mut encoder,
        None,
        "",
    )?;
    Ok(encoder.writer.to_byte_array().to_vec())
}

fn decode_header(layout: &Layout, cursor: &mut Cursor) -> Result<Header, CodecError> {
    let mut header = Header {
        magic: layout.header.magic.clone(),
        ..Header::default()
    };
    if let Some(magic) = &layout.header.magic {
        let expected = magic.as_bytes();
        let start = cursor.offset();
        let available = cursor.remaining();
        if available < expected.len() {
            return Err(CodecError::new(
                start,
                None,
                "header.magic",
                CodecErrorKind::Truncated {
                    needed: expected.len(),
                    available,
                },
            ));
        }
        let found = cursor.read_bytes(expected.len(), None, "header.magic")?;
        if found != expected {
            return Err(CodecError::new(
                start,
                None,
                "header.magic",
                CodecErrorKind::BadMagic {
                    expected: magic.clone(),
                    found,
                },
            ));
        }
    }
    for item in &layout.header.items {
        let path = item
            .name
            .clone()
            .unwrap_or_else(|| header_role_name(item.role).to_owned());
        let value = cursor.read_scalar(item.encoding, None, &path)?;
        match item.role {
            HeaderRole::Checksum => header.checksums.push(value),
            HeaderRole::RecordCount => header.record_count = Some(value),
            HeaderRole::Version => header.version = Some(value),
        }
    }
    Ok(header)
}

fn header_role_name(role: HeaderRole) -> &'static str {
    match role {
        HeaderRole::Checksum => "checksum",
        HeaderRole::RecordCount => "record_count",
        HeaderRole::Version => "version",
    }
}

fn decode_record_items(
    schema: &Schema,
    fields: &[Field],
    items: &[LayoutItem],
    cursor: &mut Cursor,
    record_index: Option<usize>,
    path_prefix: &str,
    out: &mut Record,
) -> Result<(), CodecError> {
    let mut lengths: HashMap<String, i64> = HashMap::new();
    for item in items {
        match &item.encoding {
            Encoding::Length { name, encoding } => {
                let path = join_path(path_prefix, &format!("#{name}"));
                let value = cursor.read_scalar(*encoding, record_index, &path)?;
                lengths.insert(name.clone(), value);
            }
            _ => {
                let Some(field_name) = item.field.as_deref() else {
                    let Some(width) = raw_item_width(&item.encoding) else {
                        return Err(CodecError::new(
                            cursor.offset(),
                            record_index,
                            path_prefix,
                            CodecErrorKind::UnboundItem,
                        ));
                    };
                    let path = join_path(path_prefix, "#reserved");
                    cursor.read_bytes(width, record_index, &path)?;
                    continue;
                };
                let field = fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .ok_or_else(|| {
                        CodecError::new(
                            cursor.offset(),
                            record_index,
                            join_path(path_prefix, field_name),
                            CodecErrorKind::MissingField {
                                field: field_name.to_owned(),
                            },
                        )
                    })?;
                let path = join_path(path_prefix, field_name);
                let value = decode_encoding(
                    schema,
                    &item.encoding,
                    &field.ty,
                    cursor,
                    record_index,
                    &path,
                    &lengths,
                )?;
                out.insert(field_name.to_owned(), value);
            }
        }
    }
    Ok(())
}

fn decode_encoding(
    schema: &Schema,
    encoding: &Encoding,
    ty: &FieldType,
    cursor: &mut Cursor,
    record_index: Option<usize>,
    path: &str,
    lengths: &HashMap<String, i64>,
) -> Result<Value, CodecError> {
    let start = cursor.offset();
    match encoding {
        Encoding::Char | Encoding::Short | Encoding::Three | Encoding::Int | Encoding::Byte => {
            decode_scalar_encoding(schema, encoding, ty, cursor, record_index, path)
        }
        Encoding::Scaled {
            encoding,
            numerator,
            denominator,
        } => {
            let stored = cursor.read_scalar(*encoding, record_index, path)?;
            let canonical = ((i128::from(stored) * i128::from(*denominator))
                / i128::from(*numerator))
            .try_into()
            .map_err(|_| {
                CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!("scaled value {stored} overflows"),
                    },
                )
            })?;
            let FieldType::Int { .. } = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "scaled encoding requires an int field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            Ok(Value::Int(canonical))
        }
        Encoding::Length { .. } => Err(CodecError::new(
            start,
            record_index,
            path,
            CodecErrorKind::InvalidValue {
                message: "length item cannot be decoded as a field value".to_owned(),
            },
        )),
        Encoding::String { length } => {
            let FieldType::String { max_length } = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "string encoding requires a string field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let byte_len = match length {
                StringLength::Prefix(prefix) => {
                    let encoded = scalar_encoding_for_prefix(*prefix);
                    cursor.read_scalar(encoded, record_index, path)? as usize
                }
                StringLength::Length(name) => {
                    let value = lengths.get(name).copied().ok_or_else(|| {
                        CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::InvalidValue {
                                message: format!("undefined length `{name}`"),
                            },
                        )
                    })?;
                    usize::try_from(value).map_err(|_| {
                        CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::OutOfRange {
                                message: format!("string length {value} is negative"),
                            },
                        )
                    })?
                }
            };
            if u32::try_from(byte_len).map_or(true, |len| len > *max_length) {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!(
                            "string length {byte_len} exceeds max_length {max_length}"
                        ),
                    },
                ));
            }
            let bytes = cursor.read_bytes(byte_len, record_index, path)?;
            Ok(Value::Str(decode_cp1252(&bytes)))
        }
        Encoding::FixedString { length, pad } => {
            let FieldType::String { max_length } = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "fixed_string encoding requires a string field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let mut bytes = cursor.read_bytes(*length as usize, record_index, path)?;
            while bytes.last() == Some(pad) {
                bytes.pop();
            }
            if u32::try_from(bytes.len()).map_or(true, |len| len > *max_length) {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!(
                            "string length {} exceeds max_length {max_length}",
                            bytes.len()
                        ),
                    },
                ));
            }
            Ok(Value::Str(decode_cp1252(&bytes)))
        }
        Encoding::Array { count, items } => {
            let FieldType::List {
                item: element_ty,
                min_items,
                max_items,
            } = ty
            else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "array encoding requires a list field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let count = match count {
                ArrayCount::Fixed(count) | ArrayCount::FixedPadded(count) => *count,
                ArrayCount::Length(name) => {
                    let value = lengths.get(name).copied().ok_or_else(|| {
                        CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::InvalidValue {
                                message: format!("undefined length `{name}`"),
                            },
                        )
                    })?;
                    u32::try_from(value).map_err(|_| {
                        CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::OutOfRange {
                                message: format!("array count {value} is negative"),
                            },
                        )
                    })?
                }
            };
            if count < *min_items || count > *max_items {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!("array count {count} outside {min_items}..={max_items}"),
                    },
                ));
            }
            let mut values = Vec::new();
            if count <= 4096 {
                values.reserve(count as usize);
            }
            for index in 0..count {
                let element_path = join_index(path, index as usize);
                let value = match element_ty.as_ref() {
                    FieldType::Struct(subfields) => {
                        if items.len() == 1
                            && items[0].field.is_none()
                            && let Encoding::Struct { items: inner } = &items[0].encoding
                        {
                            let mut record = default_record(subfields, schema);
                            decode_record_items(
                                schema,
                                subfields,
                                inner,
                                cursor,
                                record_index,
                                &element_path,
                                &mut record,
                            )?;
                            Value::Struct(record)
                        } else {
                            let mut record = default_record(subfields, schema);
                            decode_record_items(
                                schema,
                                subfields,
                                items,
                                cursor,
                                record_index,
                                &element_path,
                                &mut record,
                            )?;
                            Value::Struct(record)
                        }
                    }
                    other => {
                        let child = match items.as_slice() {
                            [child] if child.field.is_none() => child,
                            _ => {
                                return Err(CodecError::new(
                                    start,
                                    record_index,
                                    &element_path,
                                    CodecErrorKind::UnboundItem,
                                ));
                            }
                        };
                        decode_encoding(
                            schema,
                            &child.encoding,
                            other,
                            cursor,
                            record_index,
                            &element_path,
                            lengths,
                        )?
                    }
                };
                values.push(value);
            }
            Ok(Value::List(values))
        }
        Encoding::Struct { items } => {
            let FieldType::Struct(subfields) = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "struct encoding requires a struct field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let mut record = default_record(subfields, schema);
            decode_record_items(
                schema,
                subfields,
                items,
                cursor,
                record_index,
                path,
                &mut record,
            )?;
            Ok(Value::Struct(record))
        }
        Encoding::Named { encoding, .. } => {
            decode_encoding(schema, encoding, ty, cursor, record_index, path, lengths)
        }
        Encoding::Text { length, .. } => {
            let FieldType::String { max_length } = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "text encoding requires a string field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let bytes = match length {
                TextLength::Fixed { length, .. } => {
                    let mut bytes = cursor.read_bytes(*length as usize, record_index, path)?;
                    decode_map_text_in_place(&mut bytes);
                    let end = bytes
                        .iter()
                        .position(|&byte| byte == 0xFF)
                        .unwrap_or(bytes.len());
                    bytes.truncate(end);
                    bytes
                }
                TextLength::Prefix { prefix, offset } => {
                    let stored = cursor.read_scalar(
                        scalar_encoding_for_prefix(*prefix),
                        record_index,
                        path,
                    )?;
                    let actual = stored - i64::from(*offset);
                    let actual = usize::try_from(actual).map_err(|_| {
                        CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::InvalidValue {
                                message: format!("invalid encoded text length {stored}"),
                            },
                        )
                    })?;
                    let mut bytes = cursor.read_bytes(actual, record_index, path)?;
                    decode_map_text_in_place(&mut bytes);
                    let end = bytes
                        .iter()
                        .position(|&byte| byte == 0xFF)
                        .unwrap_or(bytes.len());
                    bytes.truncate(end);
                    bytes
                }
            };
            if u32::try_from(bytes.len()).map_or(true, |len| len > *max_length) {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!(
                            "string length {} exceeds max_length {max_length}",
                            bytes.len()
                        ),
                    },
                ));
            }
            Ok(Value::Str(decode_cp1252(&bytes)))
        }
    }
}

fn decode_scalar_encoding(
    schema: &Schema,
    encoding: &Encoding,
    ty: &FieldType,
    cursor: &mut Cursor,
    record_index: Option<usize>,
    path: &str,
) -> Result<Value, CodecError> {
    let start = cursor.offset();
    let scalar = match encoding {
        Encoding::Char => ScalarEncoding::Char,
        Encoding::Short => ScalarEncoding::Short,
        Encoding::Three => ScalarEncoding::Three,
        Encoding::Int => ScalarEncoding::Int,
        Encoding::Byte => ScalarEncoding::Byte,
        _ => unreachable!("called only for scalar encodings"),
    };
    let raw = cursor.read_scalar(scalar, record_index, path)?;
    match ty {
        FieldType::Int { .. } => Ok(Value::Int(raw)),
        FieldType::Bool => Ok(Value::Bool(raw != 0)),
        FieldType::Enum { name } => {
            let definition = schema.enum_def(name).ok_or_else(|| {
                CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!("unknown enum `{name}`"),
                    },
                )
            })?;
            match definition.variant(raw) {
                Some(variant) => Ok(Value::Enum(variant.to_owned())),
                None => Ok(Value::Int(raw)),
            }
        }
        other => Err(CodecError::new(
            start,
            record_index,
            path,
            CodecErrorKind::InvalidValue {
                message: format!(
                    "scalar encoding cannot hold field type {}",
                    other.kind_name()
                ),
            },
        )),
    }
}

/// Encodes records with a schema's named layout.
///
/// Header record counts and layout `length` items are computed from the
/// records; checksum values and the version are carried from `header`.
pub fn encode(
    schema: &Schema,
    layout_name: &str,
    header: &Header,
    records: &[Record],
) -> Result<Vec<u8>, CodecError> {
    let layout = schema.layout(layout_name).ok_or_else(|| {
        CodecError::new(
            0,
            None,
            "layout",
            CodecErrorKind::UnknownLayout {
                layout: layout_name.to_owned(),
            },
        )
    })?;
    let mut encoder = Encoder::new();
    encode_header(layout, header, records.len(), &mut encoder)?;
    for (record_index, record) in records.iter().enumerate() {
        encode_record_items(
            schema,
            &schema.fields,
            &layout.items,
            record,
            &mut encoder,
            Some(record_index),
            "",
        )?;
    }
    Ok(encoder.writer.to_byte_array().to_vec())
}

fn encode_header(
    layout: &Layout,
    header: &Header,
    record_count: usize,
    encoder: &mut Encoder,
) -> Result<(), CodecError> {
    if let Some(magic) = &layout.header.magic {
        if let Some(given) = &header.magic
            && given != magic
        {
            return Err(CodecError::new(
                0,
                None,
                "header.magic",
                CodecErrorKind::InvalidValue {
                    message: format!(
                        "header magic `{given}` does not match layout magic `{magic}`"
                    ),
                },
            ));
        }
        encoder.add_bytes(magic.as_bytes(), None, "header.magic")?;
    }
    let mut checksum_index = 0usize;
    for item in &layout.header.items {
        let path = item
            .name
            .clone()
            .unwrap_or_else(|| header_role_name(item.role).to_owned());
        let value = match item.role {
            HeaderRole::Checksum => {
                let value = header.checksums.get(checksum_index).copied().unwrap_or(0);
                checksum_index += 1;
                value
            }
            HeaderRole::RecordCount => i64::try_from(record_count).map_err(|_| {
                CodecError::new(
                    encoder.offset,
                    None,
                    "header.record_count",
                    CodecErrorKind::OutOfRange {
                        message: "too many records for a header count".to_owned(),
                    },
                )
            })?,
            HeaderRole::Version => header.version.unwrap_or(0),
        };
        encoder.add_scalar(item.encoding, value, None, &path)?;
    }
    Ok(())
}

fn encode_record_items(
    schema: &Schema,
    fields: &[Field],
    items: &[LayoutItem],
    record: &Record,
    encoder: &mut Encoder,
    record_index: Option<usize>,
    path_prefix: &str,
) -> Result<(), CodecError> {
    for item in items {
        match &item.encoding {
            Encoding::Length { name, encoding } => {
                let length = compute_length(
                    schema,
                    fields,
                    items,
                    name,
                    record,
                    encoder.offset,
                    record_index,
                    path_prefix,
                )?;
                let path = join_path(path_prefix, &format!("#{name}"));
                encoder.add_scalar(*encoding, length, record_index, &path)?;
            }
            _ => {
                let Some(field_name) = item.field.as_deref() else {
                    let path = join_path(path_prefix, "#reserved");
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
                            encoder.add_scalar(scalar, 0, record_index, &path)?;
                        }
                        Encoding::Scaled { encoding, .. } => {
                            encoder.add_scalar(*encoding, 0, record_index, &path)?;
                        }
                        Encoding::FixedString { length, pad } => {
                            let bytes = vec![*pad; *length as usize];
                            encoder.add_bytes(&bytes, record_index, &path)?;
                        }
                        _ => {
                            return Err(CodecError::new(
                                encoder.offset,
                                record_index,
                                path_prefix,
                                CodecErrorKind::UnboundItem,
                            ));
                        }
                    }
                    continue;
                };
                let field = fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .ok_or_else(|| {
                        CodecError::new(
                            encoder.offset,
                            record_index,
                            join_path(path_prefix, field_name),
                            CodecErrorKind::MissingField {
                                field: field_name.to_owned(),
                            },
                        )
                    })?;
                let path = join_path(path_prefix, field_name);
                let value = record
                    .get(field_name)
                    .cloned()
                    .unwrap_or_else(|| default_for_field(field, schema));
                if field.reference.is_some() && !matches!(value, Value::Int(_)) {
                    return Err(type_error(
                        &value,
                        "int (convert references to ids before encoding)",
                        encoder.offset,
                        record_index,
                        &path,
                    ));
                }
                encode_encoding(
                    schema,
                    &item.encoding,
                    &field.ty,
                    &value,
                    encoder,
                    record_index,
                    &path,
                )?;
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn compute_length(
    schema: &Schema,
    fields: &[Field],
    items: &[LayoutItem],
    length_name: &str,
    record: &Record,
    offset: usize,
    record_index: Option<usize>,
    path_prefix: &str,
) -> Result<i64, CodecError> {
    for item in items {
        match &item.encoding {
            Encoding::String {
                length: StringLength::Length(name),
            } if name == length_name => {
                let field_name = item.field.as_deref().ok_or_else(|| {
                    CodecError::new(
                        offset,
                        record_index,
                        path_prefix,
                        CodecErrorKind::UnboundItem,
                    )
                })?;
                let field = fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .ok_or_else(|| {
                        CodecError::new(
                            offset,
                            record_index,
                            join_path(path_prefix, field_name),
                            CodecErrorKind::MissingField {
                                field: field_name.to_owned(),
                            },
                        )
                    })?;
                let path = join_path(path_prefix, field_name);
                let value = record
                    .get(field_name)
                    .cloned()
                    .unwrap_or_else(|| default_for_field(field, schema));
                let Value::Str(text) = value else {
                    return Err(CodecError::new(
                        offset,
                        record_index,
                        path,
                        CodecErrorKind::InvalidValue {
                            message: "string length item requires a string value".to_owned(),
                        },
                    ));
                };
                let bytes = encode_text(&text, offset, record_index, &path)?;
                let FieldType::String { max_length } = &field.ty else {
                    return Err(CodecError::new(
                        offset,
                        record_index,
                        path,
                        CodecErrorKind::InvalidValue {
                            message: "length item bound to non-string field".to_owned(),
                        },
                    ));
                };
                if u32::try_from(bytes.len()).map_or(true, |len| len > *max_length) {
                    return Err(CodecError::new(
                        offset,
                        record_index,
                        path,
                        CodecErrorKind::OutOfRange {
                            message: format!(
                                "string length {} exceeds max_length {max_length}",
                                bytes.len()
                            ),
                        },
                    ));
                }
                return i64::try_from(bytes.len()).map_err(|_| {
                    CodecError::new(
                        offset,
                        record_index,
                        path,
                        CodecErrorKind::OutOfRange {
                            message: "string is too long".to_owned(),
                        },
                    )
                });
            }
            Encoding::Array {
                count: ArrayCount::Length(name),
                ..
            } if name == length_name => {
                let field_name = item.field.as_deref().ok_or_else(|| {
                    CodecError::new(
                        offset,
                        record_index,
                        path_prefix,
                        CodecErrorKind::UnboundItem,
                    )
                })?;
                let field = fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .ok_or_else(|| {
                        CodecError::new(
                            offset,
                            record_index,
                            join_path(path_prefix, field_name),
                            CodecErrorKind::MissingField {
                                field: field_name.to_owned(),
                            },
                        )
                    })?;
                let path = join_path(path_prefix, field_name);
                let value = record
                    .get(field_name)
                    .cloned()
                    .unwrap_or_else(|| default_for_field(field, schema));
                let Value::List(values) = value else {
                    return Err(CodecError::new(
                        offset,
                        record_index,
                        path,
                        CodecErrorKind::InvalidValue {
                            message: "array count item requires a list value".to_owned(),
                        },
                    ));
                };
                return i64::try_from(values.len()).map_err(|_| {
                    CodecError::new(
                        offset,
                        record_index,
                        path,
                        CodecErrorKind::OutOfRange {
                            message: "list is too long".to_owned(),
                        },
                    )
                });
            }
            _ => {}
        }
    }
    Err(CodecError::new(
        offset,
        record_index,
        join_path(path_prefix, &format!("#{length_name}")),
        CodecErrorKind::InvalidValue {
            message: format!("layout length `{length_name}` has no consumer"),
        },
    ))
}

fn decode_map_text_in_place(buf: &mut [u8]) {
    // eo-verity client/game-0.3.29k/Packetcontrols.cpp:638-685;
    // eolib 3.4.0 src/data/mod.rs `decode_string`.
    buf.reverse();
    let parity = (buf.len() + 1) % 2;
    for (index, byte) in buf.iter_mut().enumerate() {
        *byte = match (index % 2 != parity, *byte) {
            (true, ch @ 34..=125) => 125 - ch + 34,
            (false, ch @ 34..=79) => 79 - ch + 34,
            (false, ch @ 80..=125) => 125 - ch + 80,
            _ => *byte,
        };
    }
}

fn encode_map_text_in_place(buf: &mut [u8]) {
    // Inverse of `decode_map_text_in_place` (eolib 3.4.0 `encode_string`).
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

fn encode_text(
    text: &str,
    offset: usize,
    record_index: Option<usize>,
    path: &str,
) -> Result<Vec<u8>, CodecError> {
    encode_cp1252(text).map_err(|error| match error {
        eostudio_core::text::TextError::Unencodable { offset: at, code } => CodecError::new(
            offset,
            record_index,
            path,
            CodecErrorKind::Unencodable { offset: at, code },
        ),
        other => CodecError::new(
            offset,
            record_index,
            path,
            CodecErrorKind::InvalidValue {
                message: other.to_string(),
            },
        ),
    })
}

fn encode_encoding(
    schema: &Schema,
    encoding: &Encoding,
    ty: &FieldType,
    value: &Value,
    encoder: &mut Encoder,
    record_index: Option<usize>,
    path: &str,
) -> Result<(), CodecError> {
    let start = encoder.offset;
    match encoding {
        Encoding::Scaled {
            encoding: inner,
            numerator,
            denominator,
        } => {
            let FieldType::Int { .. } = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "scaled encoding requires an int field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let Value::Int(canonical) = value else {
                return Err(type_error(value, "int", start, record_index, path));
            };
            let numerator = i128::from(*numerator);
            let denominator = i128::from(*denominator);
            let rounded = (i128::from(*canonical) * numerator + denominator / 2) / denominator;
            let stored: i64 = rounded.try_into().map_err(|_| {
                CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!("scaled value {canonical} overflows"),
                    },
                )
            })?;
            encoder.add_scalar(*inner, stored, record_index, path)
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
                        return Err(type_error(value, "int", start, record_index, path));
                    };
                    *number
                }
                FieldType::Bool => match value {
                    Value::Bool(true) => 1,
                    Value::Bool(false) => 0,
                    other => return Err(type_error(other, "bool", start, record_index, path)),
                },
                FieldType::Enum { name } => match value {
                    Value::Int(number) => *number,
                    Value::Enum(variant) => {
                        let definition = schema.enum_def(name).ok_or_else(|| {
                            CodecError::new(
                                start,
                                record_index,
                                path,
                                CodecErrorKind::InvalidValue {
                                    message: format!("unknown enum `{name}`"),
                                },
                            )
                        })?;
                        definition.value(variant).ok_or_else(|| {
                            CodecError::new(
                                start,
                                record_index,
                                path,
                                CodecErrorKind::InvalidValue {
                                    message: format!("`{variant}` is not a value of enum `{name}`"),
                                },
                            )
                        })?
                    }
                    other => return Err(type_error(other, "enum", start, record_index, path)),
                },
                other => {
                    return Err(CodecError::new(
                        start,
                        record_index,
                        path,
                        CodecErrorKind::InvalidValue {
                            message: format!(
                                "scalar encoding cannot hold field type {}",
                                other.kind_name()
                            ),
                        },
                    ));
                }
            };
            encoder.add_scalar(scalar, number, record_index, path)
        }
        Encoding::Length { .. } => Err(CodecError::new(
            start,
            record_index,
            path,
            CodecErrorKind::InvalidValue {
                message: "length item cannot be encoded as a field value".to_owned(),
            },
        )),
        Encoding::String { length } => {
            let FieldType::String { max_length } = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "string encoding requires a string field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let Value::Str(text) = value else {
                return Err(type_error(value, "string", start, record_index, path));
            };
            let bytes = encode_text(text, start, record_index, path)?;
            if u32::try_from(bytes.len()).map_or(true, |len| len > *max_length) {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!(
                            "string length {} exceeds max_length {max_length}",
                            bytes.len()
                        ),
                    },
                ));
            }
            if let StringLength::Prefix(prefix) = length {
                encoder.add_scalar(
                    scalar_encoding_for_prefix(*prefix),
                    i64::try_from(bytes.len()).map_err(|_| {
                        CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::OutOfRange {
                                message: "string is too long".to_owned(),
                            },
                        )
                    })?,
                    record_index,
                    path,
                )?;
            }
            encoder.add_bytes(&bytes, record_index, path)
        }
        Encoding::FixedString { length, pad } => {
            let FieldType::String { max_length } = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "fixed_string encoding requires a string field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let Value::Str(text) = value else {
                return Err(type_error(value, "string", start, record_index, path));
            };
            let bytes = encode_text(text, start, record_index, path)?;
            if bytes.len() > *length as usize
                || u32::try_from(bytes.len()).map_or(true, |len| len > *max_length)
            {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!(
                            "string length {} exceeds fixed_string({length})/max_length {max_length}",
                            bytes.len()
                        ),
                    },
                ));
            }
            encoder.add_bytes(&bytes, record_index, path)?;
            let padding = vec![*pad; *length as usize - bytes.len()];
            encoder.add_bytes(&padding, record_index, path)
        }
        Encoding::Array { count, items } => {
            let FieldType::List {
                item: element_ty,
                min_items,
                max_items,
            } = ty
            else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "array encoding requires a list field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let Value::List(values) = value else {
                return Err(type_error(value, "list", start, record_index, path));
            };
            if values.len() < *min_items as usize || values.len() > *max_items as usize {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!(
                            "list length {} outside {min_items}..={max_items}",
                            values.len()
                        ),
                    },
                ));
            }
            let write_count = match count {
                ArrayCount::Fixed(count) => {
                    if values.len() != *count as usize {
                        return Err(CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::OutOfRange {
                                message: format!(
                                    "array needs exactly {count} items, got {}",
                                    values.len()
                                ),
                            },
                        ));
                    }
                    *count
                }
                ArrayCount::FixedPadded(count) => {
                    if values.len() > *count as usize {
                        return Err(CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::OutOfRange {
                                message: format!(
                                    "array holds at most {count} items, got {}",
                                    values.len()
                                ),
                            },
                        ));
                    }
                    *count
                }
                ArrayCount::Length(_) => u32::try_from(values.len()).map_err(|_| {
                    CodecError::new(
                        start,
                        record_index,
                        path,
                        CodecErrorKind::OutOfRange {
                            message: "list is too long".to_owned(),
                        },
                    )
                })?,
            };
            for index in 0..write_count as usize {
                let element_path = join_index(path, index);
                let owned_default;
                let element = match values.get(index) {
                    Some(value) => value,
                    None => {
                        owned_default = default_for_type(element_ty, schema);
                        &owned_default
                    }
                };
                match element_ty.as_ref() {
                    FieldType::Struct(subfields) => {
                        let Value::Struct(element_record) = element else {
                            return Err(type_error(
                                element,
                                "struct",
                                encoder.offset,
                                record_index,
                                &element_path,
                            ));
                        };
                        if items.len() == 1
                            && items[0].field.is_none()
                            && let Encoding::Struct { items: inner } = &items[0].encoding
                        {
                            encode_record_items(
                                schema,
                                subfields,
                                inner,
                                element_record,
                                encoder,
                                record_index,
                                &element_path,
                            )?;
                        } else {
                            encode_record_items(
                                schema,
                                subfields,
                                items,
                                element_record,
                                encoder,
                                record_index,
                                &element_path,
                            )?;
                        }
                    }
                    other => {
                        let child = match items.as_slice() {
                            [child] if child.field.is_none() => child,
                            _ => {
                                return Err(CodecError::new(
                                    encoder.offset,
                                    record_index,
                                    &element_path,
                                    CodecErrorKind::UnboundItem,
                                ));
                            }
                        };
                        encode_encoding(
                            schema,
                            &child.encoding,
                            other,
                            element,
                            encoder,
                            record_index,
                            &element_path,
                        )?;
                    }
                }
            }
            Ok(())
        }
        Encoding::Struct { items } => {
            let FieldType::Struct(subfields) = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "struct encoding requires a struct field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let Value::Struct(record) = value else {
                return Err(type_error(value, "struct", start, record_index, path));
            };
            encode_record_items(
                schema,
                subfields,
                items,
                record,
                encoder,
                record_index,
                path,
            )
        }
        Encoding::Named { encoding, .. } => {
            encode_encoding(schema, encoding, ty, value, encoder, record_index, path)
        }
        Encoding::Text { length, .. } => {
            let FieldType::String { max_length } = ty else {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::InvalidValue {
                        message: format!(
                            "text encoding requires a string field, got {}",
                            ty.kind_name()
                        ),
                    },
                ));
            };
            let Value::Str(text) = value else {
                return Err(type_error(value, "string", start, record_index, path));
            };
            let mut bytes = encode_text(text, start, record_index, path)?;
            if u32::try_from(bytes.len()).map_or(true, |len| len > *max_length) {
                return Err(CodecError::new(
                    start,
                    record_index,
                    path,
                    CodecErrorKind::OutOfRange {
                        message: format!(
                            "string length {} exceeds max_length {max_length}",
                            bytes.len()
                        ),
                    },
                ));
            }
            match length {
                TextLength::Fixed { length, pad } => {
                    if bytes.len() > *length as usize {
                        return Err(CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::OutOfRange {
                                message: format!(
                                    "string length {} exceeds fixed field length {length}",
                                    bytes.len()
                                ),
                            },
                        ));
                    }
                    let mut field = vec![*pad; *length as usize];
                    field[..bytes.len()].copy_from_slice(&bytes);
                    encode_map_text_in_place(&mut field);
                    encoder.add_bytes(&field, record_index, path)
                }
                TextLength::Prefix { prefix, offset } => {
                    let stored = i64::try_from(bytes.len())
                        .ok()
                        .and_then(|len| len.checked_add(i64::from(*offset)))
                        .ok_or_else(|| {
                            CodecError::new(
                                start,
                                record_index,
                                path,
                                CodecErrorKind::OutOfRange {
                                    message: "encoded text length overflows".to_owned(),
                                },
                            )
                        })?;
                    if stored < 0 {
                        return Err(CodecError::new(
                            start,
                            record_index,
                            path,
                            CodecErrorKind::OutOfRange {
                                message: format!("encoded text length {stored} is negative"),
                            },
                        ));
                    }
                    encode_map_text_in_place(&mut bytes);
                    encoder.add_scalar(
                        scalar_encoding_for_prefix(*prefix),
                        stored,
                        record_index,
                        path,
                    )?;
                    encoder.add_bytes(&bytes, record_index, path)
                }
            }
        }
    }
}

fn type_error(
    value: &Value,
    expected: &str,
    offset: usize,
    record: Option<usize>,
    field: &str,
) -> CodecError {
    let actual = match value {
        Value::Int(_) => "int",
        Value::Str(_) => "string",
        Value::Bool(_) => "bool",
        Value::Enum(_) => "enum",
        Value::List(_) => "list",
        Value::Struct(_) => "struct",
        Value::Ref(_) => "reference",
    };
    CodecError::new(
        offset,
        record,
        field,
        CodecErrorKind::InvalidValue {
            message: format!("expected {expected}, found {actual}"),
        },
    )
}

fn default_record(fields: &[Field], schema: &Schema) -> Record {
    let mut record = Record::new();
    for field in fields {
        record.insert(field.name.clone(), default_for_field(field, schema));
    }
    record
}

fn default_for_field(field: &Field, schema: &Schema) -> Value {
    if let Some(default) = &field.default {
        return convert_default(default);
    }
    default_for_type(&field.ty, schema)
}

fn convert_default(default: &DefaultValue) -> Value {
    match default {
        DefaultValue::Int(value) => Value::Int(*value),
        DefaultValue::String(value) => Value::Str(value.clone()),
        DefaultValue::Bool(value) => Value::Bool(*value),
        DefaultValue::Enum(value) => Value::Enum(value.clone()),
        DefaultValue::List(values) => Value::List(values.iter().map(convert_default).collect()),
        DefaultValue::Struct(fields) => {
            let mut record = Record::new();
            for (name, value) in fields {
                record.insert(name.clone(), convert_default(value));
            }
            Value::Struct(record)
        }
    }
}

fn default_for_type(ty: &FieldType, schema: &Schema) -> Value {
    match ty {
        FieldType::Int { min, max } => {
            if *min <= 0 && 0 <= *max {
                Value::Int(0)
            } else {
                Value::Int(*min)
            }
        }
        FieldType::String { .. } => Value::Str(String::new()),
        FieldType::Bool => Value::Bool(false),
        FieldType::Enum { name } => {
            let variant = schema
                .enum_def(name)
                .and_then(|definition| definition.values.keys().next().cloned())
                .unwrap_or_default();
            Value::Enum(variant)
        }
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            let count = (*min_items).min(*max_items);
            let mut values = Vec::with_capacity(count as usize);
            for _ in 0..count {
                values.push(default_for_type(item, schema));
            }
            Value::List(values)
        }
        FieldType::Struct(fields) => Value::Struct(default_record(fields, schema)),
    }
}

/// A preset source accepted by [`detect`].
///
/// Implemented for `(preset name, schemas)` tuples, `Schema` vectors and
/// preset-name strings, so `detect(&presets::load_all(), ...)` and
/// `detect(&["0.3.x", "0.0.28"], ...)` both work.
pub trait PresetSource {
    fn candidates(&self, table: &str) -> Vec<(String, Schema)>;
}

impl PresetSource for (&str, Vec<Schema>) {
    fn candidates(&self, table: &str) -> Vec<(String, Schema)> {
        self.1
            .iter()
            .filter(|schema| schema.table == table)
            .map(|schema| (self.0.to_owned(), schema.clone()))
            .collect()
    }
}

impl PresetSource for (&str, &[Schema]) {
    fn candidates(&self, table: &str) -> Vec<(String, Schema)> {
        self.1
            .iter()
            .filter(|schema| schema.table == table)
            .map(|schema| (self.0.to_owned(), schema.clone()))
            .collect()
    }
}

impl PresetSource for (String, Vec<Schema>) {
    fn candidates(&self, table: &str) -> Vec<(String, Schema)> {
        self.1
            .iter()
            .filter(|schema| schema.table == table)
            .map(|schema| (self.0.clone(), schema.clone()))
            .collect()
    }
}

impl PresetSource for (&str, Schema) {
    fn candidates(&self, table: &str) -> Vec<(String, Schema)> {
        if self.1.table == table {
            vec![(self.0.to_owned(), self.1.clone())]
        } else {
            Vec::new()
        }
    }
}

impl PresetSource for &str {
    fn candidates(&self, table: &str) -> Vec<(String, Schema)> {
        eostudio_core::schema::presets::load(self)
            .into_iter()
            .filter(|schema| schema.table == table)
            .map(|schema| ((*self).to_owned(), schema))
            .collect()
    }
}

impl PresetSource for String {
    fn candidates(&self, table: &str) -> Vec<(String, Schema)> {
        self.as_str().candidates(table)
    }
}

/// Lists every `(preset, layout)` whose layout decodes `bytes` cleanly for
/// `table`.
pub fn detect<P: PresetSource>(presets: &[P], bytes: &[u8], table: &str) -> Vec<(String, String)> {
    let mut matches = Vec::new();
    for source in presets {
        for (preset, schema) in source.candidates(table) {
            for layout_name in schema.layouts.keys() {
                if decode(&schema, layout_name, bytes).is_ok() {
                    matches.push((preset.clone(), layout_name.clone()));
                }
            }
        }
    }
    matches
}

/// Decodes a single record from a layout's record body (without header).
pub fn decode_record(
    schema: &Schema,
    layout_name: &str,
    bytes: &[u8],
) -> Result<Record, CodecError> {
    let layout = schema.layout(layout_name).ok_or_else(|| {
        CodecError::new(
            0,
            None,
            "layout",
            CodecErrorKind::UnknownLayout {
                layout: layout_name.to_owned(),
            },
        )
    })?;
    let mut cursor = Cursor::new(bytes);
    let mut record = default_record(&schema.fields, schema);
    decode_record_items(
        schema,
        &schema.fields,
        &layout.items,
        &mut cursor,
        Some(0),
        "",
        &mut record,
    )?;
    if cursor.remaining() != 0 {
        return Err(CodecError::new(
            cursor.offset(),
            Some(0),
            "",
            CodecErrorKind::TrailingBytes,
        ));
    }
    Ok(record)
}

/// Encodes one record body (without header) for a layout.
pub fn encode_record(
    schema: &Schema,
    layout_name: &str,
    record: &Record,
) -> Result<Vec<u8>, CodecError> {
    let layout = schema.layout(layout_name).ok_or_else(|| {
        CodecError::new(
            0,
            None,
            "layout",
            CodecErrorKind::UnknownLayout {
                layout: layout_name.to_owned(),
            },
        )
    })?;
    let mut encoder = Encoder::new();
    encode_record_items(
        schema,
        &schema.fields,
        &layout.items,
        record,
        &mut encoder,
        Some(0),
        "",
    )?;
    Ok(encoder.writer.to_byte_array().to_vec())
}

// Keep the unused import lint quiet for SchemaHeader when the model changes.
#[allow(dead_code)]
type _SchemaHeader = SchemaHeader;

#[cfg(test)]
mod tests;
