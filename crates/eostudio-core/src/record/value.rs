//! Dynamic record values (DESIGN.md §4.8).

use indexmap::IndexMap;

use crate::keys::Key;

/// A reference field value in the canonical project model.
///
/// EO numeric ids exist only in encoded files. In a project a reference holds
/// the target record's [`Key`], unless the id 0 means "none" or an imported id
/// has no matching record, in which case the original id is kept as
/// [`RefValue::Dangling`] so no data is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefValue {
    /// EO id 0: no reference (for example class requirement 0 = any class).
    None,
    /// A resolved reference to a key in the target table.
    Key(Key),
    /// An id that points at no record; kept so imports are lossless.
    Dangling(u32),
}

/// A field value in the canonical record model.
///
/// `Enum` stores the variant name from the schema's enum table; decode rejects
/// numeric values without a variant and encode rejects unknown names.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Str(String),
    Bool(bool),
    Enum(String),
    List(Vec<Value>),
    Struct(Record),
    /// A reference field. Records decoded by the schema codec hold references
    /// as `Int` ids; convert them with [`super::ids_to_refs`] after decoding
    /// and convert back with [`super::refs_to_ids`] before encoding.
    Ref(RefValue),
}

/// One record, keyed by field name in canonical schema order.
pub type Record = IndexMap<String, Value>;
