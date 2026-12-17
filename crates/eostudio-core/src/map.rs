//! Map model re-exports.
//!
//! The canonical schema-driven map model lives in [`crate::map_model`]. This
//! module remains as a small convenience re-export for callers that imported
//! map types through `eostudio_core::map`.

pub use crate::map_model::{
    EntityCoordTriple, EntityRef, GraphicLayer, GraphicRow, GraphicTile, GridLayer, GridRow,
    GridTile, MapDocument, MapTomlError, SignText,
};
