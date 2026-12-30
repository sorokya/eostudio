//! Model, keys, references, project load/save (TOML), id lock, reference index, validation,
//! edit commands (undo). No I/O beyond `std::fs` behind a trait. wasm-clean.

pub mod client_tables;
mod client_tables_data;
pub mod combat;
pub mod drops;
pub mod edit;
pub mod eoserv_formulas;
pub mod formula;
pub mod formulas;
pub mod gfx_frames;
pub mod gfx_ids;
pub mod gfx_layers;
pub mod gfx_lib;
pub mod gfx_paint;
pub mod gfx_sheet;
pub mod gfx_usage;
pub mod gui;
pub mod idlock;
pub mod index;
pub mod keys;
pub mod link;
pub mod map;
pub mod map_model;
pub mod project;
pub mod quest;
pub mod record;
pub mod schema;
pub mod schema_edit;
pub mod schema_update;
pub mod search;
pub mod text;
pub mod validate;
