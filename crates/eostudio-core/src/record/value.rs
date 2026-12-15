//! Dynamic record values (DESIGN.md §4.8).

use indexmap::IndexMap;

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
}

/// One record, keyed by field name in canonical schema order.
pub type Record = IndexMap<String, Value>;
