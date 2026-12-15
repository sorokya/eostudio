//! Record values produced by the schema codec.
//!
//! Later M1 tasks serialise these values to TOML and resolve numeric
//! references to keys; at this level a reference is just an `Int`.

pub mod value;

pub use value::{Record, Value};
