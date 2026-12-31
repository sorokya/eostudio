//! Record values produced by the schema codec, references, and canonical TOML.
//!
//! Records decoded by the codec hold refs as numeric `Value::Int` ids. In a
//! project they hold [`RefValue`] keys (or dangling ids for imported ids with no
//! matching record). See [`ids_to_refs`] and [`refs_to_ids`].

pub mod refs;
pub mod stored;
pub mod toml;
pub mod value;

pub use refs::{RefError, ids_to_refs, ids_to_refs_fields, refs_to_ids, refs_to_ids_fields};
pub use stored::{
    StoredValueLoss, migrate_stored_table, normalize_stored_table, raw_default_record,
    stored_record_from_table,
};
pub use toml::{
    RecordTomlError, RecordTomlErrorKind, RecordTomlWarning, default_record, owner_field_name,
    record_from_toml, record_from_toml_table, record_from_toml_with_owner,
    record_from_toml_with_owner_and_warnings, record_from_toml_with_warnings, record_to_toml,
    record_to_toml_table,
};
pub use value::{Record, RefValue, Value};
