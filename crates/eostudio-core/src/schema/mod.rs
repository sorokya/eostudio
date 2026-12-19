//! Record schemas (DESIGN.md §4.8, D23).
//!
//! A project's `schema/<table>.toml` files define the canonical fields of a
//! record type and one or more binary layouts (`vanilla`, `deep`, ...). This
//! module parses and validates those files; the schema-driven codec lives in
//! `eostudio-formats`.
//!
//! The language is documented in `docs/schema.md`.

mod error;
mod model;
mod parse;
pub mod presets;
#[cfg(test)]
mod tests;
mod write;

pub use error::{SchemaError, SchemaErrorKind, SchemaErrors, SchemaWarning, SchemaWarningKind};
pub use model::{
    Anchor, AnimationRule, ArrayCount, Attachment, BYTE_MAX, ClientStringSchema, Condition,
    ConditionValue, CoordTriple, DefaultValue, DrawPass, ENTITY_LAYER_ROLES, ENUM_ATTR_NAMES,
    EO_CHAR_MAX, EO_INT_MAX, EO_SHORT_MAX, EO_THREE_MAX, EQUIP_SLOT_ATTR_VALUES, EditorHints,
    Encoding, EntityLayerDef, EntityRequirement, EnumAttrValue, EnumDef, Field, FieldCase,
    FieldLookup, FieldPresentation, FieldRef, FieldType, GRID_LAYER_ROLE_SPEC, GraphicLayerDef,
    GridLayerDef, GroupHints, Header, HeaderItem, HeaderRole, Layout, LayoutItem, LayoutKind,
    LengthPrefix, MapSchema, NamedEncoding, PAPERDOLL_ATTR_VALUES, PREVIEW_ATTR_VALUES,
    PreviewPane, ROLE_NAMES, Role, ScalarEncoding, Schema, Stat, StringDerived, StringEncoding,
    StringGroupColumn, StringGroupDef, StringGroupLayout, StringLayout, StringLength,
    StringTableDef, TextLength, TextTransform,
};
