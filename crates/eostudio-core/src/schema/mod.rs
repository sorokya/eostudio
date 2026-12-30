//! Record schemas (DESIGN.md §4.8, D23).
//!
//! A project's `schema/<table>.toml` files define the canonical fields of a
//! record type and one or more binary layouts (`vanilla`, `deep`, ...). This
//! module parses and validates those files; the schema-driven codec lives in
//! `eostudio-formats`.
//!
//! The language is documented in `docs/schema.md`.

mod error;
mod files;
mod model;
mod parse;
pub mod presets;
#[cfg(test)]
mod tests;
mod write;

pub use error::{SchemaError, SchemaErrorKind, SchemaErrors, SchemaWarning, SchemaWarningKind};
pub use files::{
    FileEntry, FileMap, FileMatch, ICON_NAMES, LegacyFile, MAX_TABLE_NAME_LEN, built_in_file_clash,
    built_in_paths, file_entry_for_layout, file_for_build, is_reserved_table_name,
    layout_for_build, legacy_file, legacy_files, part_path, resolved_builds, schema_file_stem,
    validate_file_path, validate_schema_files, validate_table_name,
};
pub use model::{
    Anchor, AnimationRule, ArrayCount, Attachment, BYTE_MAX, BuildKind, ClientStringSchema,
    Condition, ConditionValue, CoordTriple, DefaultValue, DrawPass, ENTITY_LAYER_ROLES,
    ENUM_ATTR_NAMES, EO_CHAR_MAX, EO_INT_MAX, EO_SHORT_MAX, EO_THREE_MAX, EQUIP_SLOT_ATTR_VALUES,
    EditorHints, Encoding, EntityLayerDef, EntityRequirement, EnumAttrValue, EnumDef, Field,
    FieldCase, FieldLookup, FieldPresentation, FieldRef, FieldType, GRID_LAYER_ROLE_SPEC,
    GraphicLayerDef, GridLayerDef, GroupHints, Header, HeaderItem, HeaderRole, Layout, LayoutItem,
    LayoutKind, LengthPrefix, MapSchema, NamedEncoding, PAPERDOLL_ATTR_VALUES, PREVIEW_ATTR_VALUES,
    PreviewPane, ROLE_NAMES, Role, ScalarEncoding, Schema, Stat, StringDerived, StringEncoding,
    StringGroupColumn, StringGroupDef, StringGroupLayout, StringLayout, StringLength,
    StringTableDef, TextLength, TextTransform,
};
