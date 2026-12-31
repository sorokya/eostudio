//! Schema editor documents (M5 C2; DESIGN.md §4.8, §6.3, D23, D37).
//!
//! Each `schema/<table>.toml` opens as a document with Fields, Groups, Enums,
//! Layouts and Sample tabs. Every edit is a [`SchemaCommand`] from
//! `eostudio_core::schema_edit`, wrapped in a project [`Command::Schema`] and
//! kept on the shared project undo stack (M5 shared decisions). Destructive
//! edits confirm first, type/bounds changes list failing records with links and
//! refuse, and schema validation errors land in Problems with file and line.

pub(crate) mod layers;
mod ui;

use std::collections::HashMap;
use std::ops::Range;

use bevel::{
    BorderStyle, Button, ColorRole, ComboBox, ComboStyle, Edit, FormId, Grid, Handle, ImageList,
    Label, LinkLabel, ListBox, ListView, ModalResult, PageControl, Panel, ScrollBox, TabSheet, Ui,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService};
use eostudio_core::edit::Command;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{
    BuildKind, Condition, ConditionValue, DefaultValue, Encoding, EnumAttrValue, EnumDef, Field,
    FieldCase, FieldRef, FieldType, GroupHints, HeaderItem, HeaderRole, LayoutItem, Role,
    ScalarEncoding, Schema, SchemaError,
};
use eostudio_core::schema_edit::{
    EnumValueUser, LayoutFileSettings, SchemaCommand, SchemaEditError, SchemaFieldPath,
    SchemaValueFailure,
};
use eostudio_core::validate::{Location, Problem, Severity};

use crate::app::{App, ProjectEffect};
use crate::app_colors::AppColors;
use crate::documents::DocKey;
use crate::editor::record as record_editor;
use crate::msg::{AddFieldOption, Msg, SchemaDetailKey, SchemaMsg};
use crate::shell::status;

pub(crate) const TAB_FIELDS: usize = 0;
pub(crate) const TAB_GROUPS: usize = 1;
pub(crate) const TAB_ENUMS: usize = 2;
pub(crate) const TAB_LAYOUTS: usize = 3;
pub(crate) const TAB_SAMPLE: usize = 4;
pub(crate) const TAB_CAPTIONS: [&str; 5] =
    ["Fields", "Groups", "Enums", "File Layouts", "Sample Record"];
pub(crate) const DETAIL_HELP_LABEL: &str = "Help:";
pub(crate) const DETAIL_EDIT_KEYS: [SchemaDetailKey; 8] = [
    SchemaDetailKey::Unit,
    SchemaDetailKey::ShortLabel,
    SchemaDetailKey::Columns,
    SchemaDetailKey::Applies,
    SchemaDetailKey::Tab,
    SchemaDetailKey::Order,
    SchemaDetailKey::Labels,
    SchemaDetailKey::Default,
];
pub(crate) const DETAIL_EDIT_LABELS: [&str; 8] = [
    "Unit:",
    "Short label:",
    "Columns:",
    "Applies:",
    "Tab:",
    "Order:",
    "Labels:",
    "Default:",
];
#[allow(dead_code)] // used by tests to address the Default detail edit
pub(crate) const DETAIL_EDIT_DEFAULT: usize = 7;

pub(crate) const FIELD_COL_NAME: usize = 0;
pub(crate) const FIELD_COL_TYPE: usize = 1;
pub(crate) const FIELD_COL_BOUNDS: usize = 2;
pub(crate) const FIELD_COL_DEFAULT: usize = 3;
pub(crate) const FIELD_COL_LABEL: usize = 4;
pub(crate) const FIELD_COL_GROUP: usize = 5;
pub(crate) const FIELD_COL_ROLES: usize = 6;
pub(crate) const FIELD_COL_REF: usize = 7;
pub(crate) const FIELD_COL_TOOLTIP: usize = 8;
pub(crate) const FIELD_COL_WIDGET: usize = 9;
pub(crate) const FIELD_COL_RESERVED: usize = 10;
pub(crate) const FIELD_COL_STORED: usize = 11;
pub(crate) const FIELD_COL_COUNT: usize = 12;

pub(crate) const CASE_COL_WHEN: usize = 0;
pub(crate) const CASE_COL_LABEL: usize = 1;
pub(crate) const CASE_COL_HELP: usize = 2;
pub(crate) const CASE_COL_UNIT: usize = 3;
pub(crate) const CASE_COL_REF: usize = 4;
pub(crate) const CASE_COL_WIDGET: usize = 5;
pub(crate) const CASE_COL_LABELS: usize = 6;
pub(crate) const CASE_COL_ROLES: usize = 7;
pub(crate) const CASE_COL_MIN: usize = 8;
pub(crate) const CASE_COL_MAX: usize = 9;

pub(crate) const GROUP_COL_NAME: usize = 0;
pub(crate) const GROUP_COL_HELP: usize = 1;
pub(crate) const GROUP_COL_APPLIES: usize = 2;
pub(crate) const GROUP_COL_DETAIL_LABEL: usize = 3;
pub(crate) const GROUP_COL_DETAIL_HELP: usize = 4;

#[allow(dead_code)]
pub(crate) const LAYOUT_COL_ITEM: usize = 0;
pub(crate) const LAYOUT_COL_FIELD: usize = 1;
pub(crate) const LAYOUT_COL_ENCODING: usize = 2;
#[allow(dead_code)]
pub(crate) const LAYOUT_COL_LENGTH: usize = 3;
pub(crate) const LAYOUT_COL_RESERVED: usize = 4;

/// One flattened field row of the Fields grid (nested struct/list fields use
/// dotted paths and are indented).
#[derive(Debug, Clone)]
pub(crate) struct FieldRowMeta {
    pub path: SchemaFieldPath,
    pub parent: Vec<String>,
    pub index: usize,
    pub depth: usize,
}

/// One flattened layout item row (nested array/struct items included).
#[derive(Debug, Clone)]
pub(crate) struct LayoutRowMeta {
    pub path: Vec<usize>,
    pub parent: Vec<usize>,
    pub index: usize,
    pub depth: usize,
    pub field: Option<String>,
    pub length: Option<String>,
    /// Plain description shown in the Encoding cell.
    pub encoding: String,
    /// Raw layout syntax shown in the Encoding cell's tooltip.
    pub encoding_syntax: String,
    pub length_count: String,
    pub reserved: bool,
    /// Unbound non-element item: a raw/reserved byte sequence.
    pub raw: bool,
    /// Dotted schema path of the bound field, for the reserved toggle.
    pub bound_field_path: Option<String>,
}

/// One record choice in the Sample tab's icon+name picker.
#[derive(Debug, Clone)]
pub(crate) struct SampleRecordRow {
    pub key: Key,
    pub name: String,
    pub thumb: Option<ThumbKey>,
    pub icon: usize,
}

/// A command waiting for the user's answer in a modal confirmation dialog.
#[derive(Debug)]
pub(crate) struct PendingEdit {
    pub command: SchemaCommand,
    pub label: &'static str,
}

/// An invalid cell entry kept visible in the Fields table with its reason.
#[derive(Debug, Clone)]
pub(crate) struct FieldCellError {
    pub path: SchemaFieldPath,
    pub col: usize,
    pub text: String,
    pub reason: String,
}

/// State of the Add Field dialog while it is open.
#[derive(Debug)]
#[allow(dead_code)] // fields are read by tests and future keyboard shortcuts
pub(crate) struct AddFieldDialog {
    pub form: FormId,
    pub label_edit: Handle<Edit<Msg>>,
    pub name_edit: Handle<Edit<Msg>>,
    pub parent_combo: Handle<ComboBox<Msg>>,
    pub type_combo: Handle<ComboBox<Msg>>,
    pub ref_combo: Handle<ComboBox<Msg>>,
    pub group_combo: Handle<ComboBox<Msg>>,
    pub store_combo: Handle<ComboBox<Msg>>,
    pub store_warning: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub error: Handle<Label>,
    pub label: String,
    pub name: String,
    pub auto_name: bool,
    /// Whether the user has edited the label or name yet; an untouched dialog
    /// does not show an empty-label validation error.
    touched: bool,
    pub parent_value: String,
    pub type_value: String,
    pub type_before_ref: Option<String>,
    pub ref_value: String,
    pub group_value: String,
    pub store_value: String,
    pub parent_options: Vec<(String, String)>,
    pub type_options: Vec<(String, String)>,
    pub ref_options: Vec<(String, String)>,
    pub group_options: Vec<(String, String)>,
    pub store_options: Vec<(String, String)>,
    /// When set, the dialog adds a field to this map object layer instead of
    /// the schema's top-level header fields.
    pub layer: Option<String>,
}

/// State and widgets of one `schema/<table>.toml` document.
pub struct SchemaDoc {
    pub table: String,
    pub doc: DocKey,
    pub root: Handle<Panel>,
    pub pages: Handle<PageControl<Msg>>,
    pub is_map_schema: bool,
    pub tab_captions: Vec<&'static str>,
    #[allow(dead_code)]
    pub sheets: Vec<Handle<TabSheet>>,
    #[allow(dead_code)]
    pub scrolls: Vec<Handle<ScrollBox>>,
    pub layers: Option<layers::LayersState>,
    pub width: i32,
    pub height: i32,
    pub active_tab: usize,

    // Fields tab.
    pub fields_grid: Handle<Grid<Msg>>,
    pub field_rows: Vec<FieldRowMeta>,
    /// Cached "Store in File" label for each row, built with the row layout
    /// lookup and reused while metadata edits only redraw one row.
    pub field_stored: Vec<String>,
    pub selected_field: Option<SchemaFieldPath>,
    pub detail_scroll: Handle<ScrollBox>,
    pub detail_title: Handle<Label>,
    pub detail_labels: [Handle<Label>; 9],
    pub detail_help: Handle<bevel::Memo<Msg>>,
    pub detail_edits: [Handle<Edit<Msg>>; 8],
    pub description_label: Handle<Label>,
    pub description_edit: Handle<Edit<Msg>>,
    pub label_label: Handle<Label>,
    pub label_edit: Handle<Edit<Msg>>,
    pub singular_label: Handle<Label>,
    pub singular_edit: Handle<Edit<Msg>>,
    pub icon_label: Handle<Label>,
    pub icon_combo: Handle<ComboBox<Msg>>,
    pub icon_names: Vec<&'static str>,
    pub cases_label: Handle<Label>,
    pub cases_grid: Handle<Grid<Msg>>,
    pub cases: Vec<FieldCase>,
    pub selected_case: Option<usize>,
    pub add_field_btn: Handle<Button<Msg>>,
    pub remove_field_btn: Handle<Button<Msg>>,
    pub add_case_btn: Handle<Button<Msg>>,
    pub remove_case_btn: Handle<Button<Msg>>,

    // Groups tab.
    pub groups_grid: Handle<Grid<Msg>>,
    pub group_names: Vec<String>,
    pub new_group_edit: Handle<Edit<Msg>>,
    pub new_group: String,
    pub add_group_btn: Handle<Button<Msg>>,
    pub remove_group_btn: Handle<Button<Msg>>,

    // Enums tab.
    pub enum_layers_link: Handle<LinkLabel<Msg>>,
    pub enum_tile_link_visible: bool,
    pub enum_pick_label: Handle<Label>,
    pub enum_combo: Handle<ComboBox<Msg>>,
    pub enum_name_label: Handle<Label>,
    pub enum_name_edit: Handle<Edit<Msg>>,
    pub enum_name_text: String,
    pub add_enum_btn: Handle<Button<Msg>>,
    pub rename_enum_btn: Handle<Button<Msg>>,
    pub remove_enum_btn: Handle<Button<Msg>>,
    pub enum_names: Vec<String>,
    pub selected_enum: usize,
    pub values_label: Handle<Label>,
    pub values_grid: Handle<Grid<Msg>>,
    pub enum_values: Vec<(String, i64)>,
    pub flag_names: Vec<String>,
    pub selected_enum_value: Option<String>,
    pub new_value_label_label: Handle<Label>,
    pub new_value_label_edit: Handle<Edit<Msg>>,
    pub new_value_id_label: Handle<Label>,
    pub new_value_id_edit: Handle<Edit<Msg>>,
    pub new_value_label: String,
    pub new_value_id: String,
    pub add_value_btn: Handle<Button<Msg>>,
    pub remove_value_btn: Handle<Button<Msg>>,
    pub flags_label: Handle<Label>,
    pub flags_list: Handle<ListBox<Msg>>,
    pub selected_flag: Option<String>,
    pub flag_label: Handle<Label>,
    pub flag_edit: Handle<Edit<Msg>>,
    pub new_flag: String,
    pub add_flag_btn: Handle<Button<Msg>>,
    pub remove_flag_btn: Handle<Button<Msg>>,
    pub attrs_label: Handle<Label>,
    pub attrs_grid: Handle<Grid<Msg>>,
    pub attr_names: Vec<String>,
    pub attr_name_label: Handle<Label>,
    pub attr_edit: Handle<Edit<Msg>>,
    pub attr_value_label: Handle<Label>,
    pub attr_value_edit: Handle<Edit<Msg>>,
    pub new_attr_name: String,
    pub new_attr_value: String,
    pub add_attr_btn: Handle<Button<Msg>>,
    pub remove_attr_btn: Handle<Button<Msg>>,

    // Layouts tab.
    pub layout_combo: Handle<ComboBox<Msg>>,
    pub layout_names: Vec<String>,
    pub selected_layout: usize,
    pub layout_summary: Handle<Label>,
    /// Plain summary of the selected layout's named text encodings.
    pub layout_encodings_summary: Handle<Label>,
    /// Number of read-only field-bound rows shown above File Footer/Magic
    /// items in the layout header grid.
    pub layout_header_field_count: usize,
    pub layout_grid: Handle<Grid<Msg>>,
    pub layout_rows: Vec<LayoutRowMeta>,
    pub selected_layout_item: Option<Vec<usize>>,
    pub layout_up_btn: Handle<Button<Msg>>,
    pub layout_down_btn: Handle<Button<Msg>>,
    pub layout_insert_btn: Handle<Button<Msg>>,
    pub layout_remove_btn: Handle<Button<Msg>>,
    pub layout_header_label: Handle<Label>,
    pub layout_magic_label: Handle<Label>,
    pub layout_header_magic_edit: Handle<Edit<Msg>>,
    pub layout_file_label: Handle<Label>,
    pub layout_file_edit: Handle<Edit<Msg>>,
    pub layout_split_label: Handle<Label>,
    pub layout_split_edit: Handle<Edit<Msg>>,
    pub layout_builds_label: Handle<Label>,
    pub layout_builds_checks: [Handle<bevel::CheckBox<Msg>>; 5],
    pub layout_header_add_btn: Handle<Button<Msg>>,
    pub layout_header_remove_btn: Handle<Button<Msg>>,
    pub layout_header_grid: Handle<Grid<Msg>>,

    // Sample tab.
    pub sample_records: Handle<ListView<Msg>>,
    pub sample_images: ImageList,
    pub sample_thumb_indices: HashMap<ThumbKey, usize>,
    pub sample_record_rows: Vec<SampleRecordRow>,
    pub sample_record: Option<Key>,
    pub sample_layout_label: Handle<Label>,
    pub sample_layout_combo: Handle<ComboBox<Msg>>,
    pub sample_layout: usize,
    pub sample_hex: Handle<bevel::Canvas<Msg>>,
    pub sample_fields_grid: Handle<Grid<Msg>>,
    pub sample_field_ranges: Vec<eostudio_core::schema_edit::FieldByteRange>,
    pub sample_encoding: Option<eostudio_core::schema_edit::SampleEncoding>,
    pub sample_error: Handle<Label>,
    pub sample_info: Handle<Label>,
    pub sample_highlight: Option<Range<usize>>,
    pub sample_hex_width: i32,
    pub sample_hex_height: i32,

    // Errors, dialogs and shared state.
    pub schema_errors: Vec<SchemaError>,
    pub error_fields: Vec<String>,
    pub error_layouts: Vec<(String, Vec<usize>)>,
    pub error_groups: Vec<String>,
    pub dialog_form: Option<FormId>,
    pub pending: Option<PendingEdit>,
    pub field_cell_errors: Vec<FieldCellError>,
    pub add_field_dialog: Option<AddFieldDialog>,
}

impl std::fmt::Debug for SchemaDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchemaDoc")
            .field("table", &self.table)
            .field("doc", &self.doc)
            .finish_non_exhaustive()
    }
}

impl SchemaDoc {
    pub(crate) fn highlight_range(&self) -> Option<Range<usize>> {
        self.sample_encoding.as_ref().and_then(|sample| {
            if let Some(path) = &self.selected_layout_item {
                return item_range(sample, path);
            }
            if let Some(field) = &self.selected_field {
                let field_path = field.to_string();
                return sample
                    .fields
                    .iter()
                    .find(|range| range.path == field_path)
                    .map(|range| range.range.clone());
            }
            None
        })
    }

    pub(crate) fn selected_enum_def<'a>(&self, schema: &'a Schema) -> Option<&'a EnumDef> {
        self.enum_names
            .get(self.selected_enum)
            .and_then(|name| schema.enum_def(name))
    }

    pub(crate) fn selected_layout_name(&self) -> Option<&str> {
        self.layout_names
            .get(self.selected_layout)
            .map(String::as_str)
    }

    pub(crate) fn sample_layout_name(&self) -> Option<&str> {
        self.layout_names
            .get(self.sample_layout)
            .map(String::as_str)
    }
}

fn item_range(
    sample: &eostudio_core::schema_edit::SampleEncoding,
    path: &[usize],
) -> Option<Range<usize>> {
    sample
        .items
        .iter()
        .find(|item| item.path == path)
        .or_else(|| sample.items.iter().find(|item| item.path.starts_with(path)))
        .map(|item| item.range.clone())
}

// ---------------------------------------------------------------------------
// Model traversal and formatting helpers
// ---------------------------------------------------------------------------

pub(crate) fn flatten_fields(
    fields: &[Field],
    prefix: &[String],
    depth: usize,
    out: &mut Vec<FieldRowMeta>,
) {
    for (index, field) in fields.iter().enumerate() {
        let mut path = prefix.to_vec();
        path.push(field.name.clone());
        out.push(FieldRowMeta {
            path: SchemaFieldPath(path.clone()),
            parent: prefix.to_vec(),
            index,
            depth,
        });
        match &field.ty {
            FieldType::Struct(fields) => flatten_fields(fields, &path, depth + 1, out),
            FieldType::List { item, .. } => {
                if let FieldType::Struct(fields) = item.as_ref() {
                    flatten_fields(fields, &path, depth + 1, out);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn locate_field<'a>(fields: &'a [Field], path: &[String]) -> Option<&'a Field> {
    let (first, rest) = path.split_first()?;
    let field = fields.iter().find(|field| field.name == *first)?;
    if rest.is_empty() {
        return Some(field);
    }
    match &field.ty {
        FieldType::Struct(fields) => locate_field(fields, rest),
        FieldType::List { item, .. } => match item.as_ref() {
            FieldType::Struct(fields) => locate_field(fields, rest),
            _ => None,
        },
        _ => None,
    }
}

fn scalar_plain_name(encoding: ScalarEncoding) -> &'static str {
    match encoding {
        ScalarEncoding::Char => "number (1 byte)",
        ScalarEncoding::Short => "number (2 bytes)",
        ScalarEncoding::Three => "number (3 bytes)",
        ScalarEncoding::Int => "number (4 bytes)",
        ScalarEncoding::Byte => "raw byte",
    }
}

pub(crate) fn scalar_encoding_plain(encoding: ScalarEncoding) -> String {
    let mut name = scalar_plain_name(encoding).to_owned();
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    name
}

pub(crate) fn parse_scalar_encoding_text(text: &str) -> Option<ScalarEncoding> {
    let trimmed = text.trim();
    if let Some(raw) = ScalarEncoding::parse(trimmed) {
        return Some(raw);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "number (1 byte)" | "number, 1 byte" => Some(ScalarEncoding::Char),
        "number (2 bytes)" | "number, 2 bytes" => Some(ScalarEncoding::Short),
        "number (3 bytes)" | "number, 3 bytes" => Some(ScalarEncoding::Three),
        "number (4 bytes)" | "number, 4 bytes" => Some(ScalarEncoding::Int),
        "raw byte" | "byte" => Some(ScalarEncoding::Byte),
        _ => None,
    }
}

pub(crate) fn layout_encoding_plain(encoding: &Encoding) -> String {
    match encoding {
        Encoding::Char => "Number (1 byte)".to_owned(),
        Encoding::Short => "Number (2 bytes)".to_owned(),
        Encoding::Three => "Number (3 bytes)".to_owned(),
        Encoding::Int => "Number (4 bytes)".to_owned(),
        Encoding::Byte => "Raw byte".to_owned(),
        Encoding::Scaled {
            encoding,
            numerator,
            denominator,
        } => format!(
            "Scaled {} ({numerator}/{denominator})",
            scalar_plain_name(*encoding)
        ),
        Encoding::Length { name, encoding } => {
            format!("Length for {name} ({})", scalar_plain_name(*encoding))
        }
        Encoding::String { length } => match length {
            eostudio_core::schema::StringLength::Prefix(
                eostudio_core::schema::LengthPrefix::Char,
            ) => "Text, 1-byte length".to_owned(),
            eostudio_core::schema::StringLength::Prefix(
                eostudio_core::schema::LengthPrefix::Short,
            ) => "Text, 2-byte length".to_owned(),
            eostudio_core::schema::StringLength::Length(name) => {
                format!("Text, length from {name}")
            }
        },
        Encoding::FixedString { length, pad } => {
            if *pad == 0 {
                format!("Fixed text, {length} bytes")
            } else {
                format!("Fixed text, {length} bytes, pad {pad}")
            }
        }
        Encoding::Array { count, .. } => match count {
            eostudio_core::schema::ArrayCount::Fixed(_) => "List, fixed count".to_owned(),
            eostudio_core::schema::ArrayCount::FixedPadded(_) => "List, padded count".to_owned(),
            eostudio_core::schema::ArrayCount::Length(_) => "List, count from field".to_owned(),
        },
        Encoding::Struct { .. } => "Group of fields".to_owned(),
        Encoding::Text { length, .. } => match length {
            eostudio_core::schema::TextLength::Fixed { length, .. } => {
                format!("Map text, {length} bytes")
            }
            eostudio_core::schema::TextLength::Prefix { .. } => {
                "Map text, length prefix".to_owned()
            }
        },
        Encoding::Named { name, .. } => format!("{name} encoding"),
    }
}

fn layout_length_count_plain(encoding: &Encoding) -> String {
    match encoding {
        Encoding::Length { encoding, .. } => {
            format!("Stored as {}", scalar_plain_name(*encoding))
        }
        Encoding::FixedString { pad, .. } if *pad != 0 => format!("Pad {pad}"),
        Encoding::Array { count, .. } => match count {
            eostudio_core::schema::ArrayCount::Fixed(count) => format!("{count} items"),
            eostudio_core::schema::ArrayCount::FixedPadded(count) => {
                format!("{count} items, padded")
            }
            eostudio_core::schema::ArrayCount::Length(name) => format!("Count from {name}"),
        },
        _ => String::new(),
    }
}

pub(crate) fn flatten_layout(
    items: &[LayoutItem],
    fields: &[Field],
    prefix: &[usize],
    depth: usize,
    out: &mut Vec<LayoutRowMeta>,
) {
    flatten_layout_items(items, fields, prefix, depth, out, &[], false);
}

fn flatten_layout_items(
    items: &[LayoutItem],
    fields: &[Field],
    prefix: &[usize],
    depth: usize,
    out: &mut Vec<LayoutRowMeta>,
    field_prefix: &[String],
    element_list: bool,
) {
    for (index, item) in items.iter().enumerate() {
        let mut path = prefix.to_vec();
        path.push(index);
        let field_def = item
            .field
            .as_deref()
            .and_then(|name| fields.iter().find(|field| field.name == name));
        let is_length = matches!(item.encoding, Encoding::Length { .. });
        let raw = item.field.is_none() && !is_length && !element_list;
        let reserved = field_def.map(|field| field.reserved).unwrap_or(raw);
        let mut bound_segments = field_prefix.to_vec();
        if let Some(name) = item.field.as_deref()
            && field_def.is_some()
        {
            bound_segments.push(name.to_owned());
        }
        let bound_field_path = if field_def.is_some() {
            Some(bound_segments.join("."))
        } else {
            None
        };
        let length_count = layout_length_count_plain(&item.encoding);
        out.push(LayoutRowMeta {
            path: path.clone(),
            parent: prefix.to_vec(),
            index,
            depth,
            field: item.field.clone(),
            length: match &item.encoding {
                Encoding::Length { name, .. } => Some(name.clone()),
                _ => None,
            },
            encoding: layout_encoding_plain(&item.encoding),
            encoding_syntax: item.encoding.name(),
            length_count,
            reserved,
            raw,
            bound_field_path,
        });
        match &item.encoding {
            Encoding::Array {
                items: children, ..
            } => {
                let child_fields = field_def
                    .and_then(|field| match &field.ty {
                        FieldType::List { item, .. } => match item.as_ref() {
                            FieldType::Struct(subfields) => Some(subfields.as_slice()),
                            _ => None,
                        },
                        _ => None,
                    })
                    .unwrap_or(fields);
                flatten_layout_items(
                    children,
                    child_fields,
                    &path,
                    depth + 1,
                    out,
                    &bound_segments,
                    true,
                );
            }
            Encoding::Struct { items: children } => {
                let child_fields = field_def
                    .and_then(|field| match &field.ty {
                        FieldType::Struct(subfields) => Some(subfields.as_slice()),
                        _ => None,
                    })
                    .unwrap_or(fields);
                flatten_layout_items(
                    children,
                    child_fields,
                    &path,
                    depth + 1,
                    out,
                    &bound_segments,
                    false,
                );
            }
            _ => {}
        }
    }
}

pub(crate) fn format_field_bounds(field: &Field) -> String {
    match &field.ty {
        FieldType::Int { min, max } => record_editor::format_range(*min, *max),
        FieldType::String { max_length } => format!("max {max_length}"),
        _ => String::new(),
    }
}

pub(crate) fn format_default(default: Option<&DefaultValue>) -> String {
    match default {
        None => String::new(),
        Some(DefaultValue::Int(value)) => value.to_string(),
        Some(DefaultValue::String(value)) => value.clone(),
        Some(DefaultValue::Enum(value)) => value.clone(),
        Some(DefaultValue::Bool(value)) => value.to_string(),
        Some(DefaultValue::List(values)) => format!("[{} items]", values.len()),
        Some(DefaultValue::Struct(values)) => format!("{{{} fields}}", values.len()),
    }
}

pub(crate) fn format_roles(roles: &[Role]) -> String {
    roles
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn format_ref(reference: Option<&FieldRef>) -> String {
    match reference {
        None => String::new(),
        Some(FieldRef::Table(table)) => table.clone(),
        Some(FieldRef::Polymorphic { by, map }) => {
            let entries = map
                .iter()
                .map(|(key, table)| format!("{key}={table}"))
                .collect::<Vec<_>>()
                .join(",");
            format!("{by}:{entries}")
        }
    }
}

pub(crate) fn format_condition(condition: &Condition) -> String {
    if let Some(flag) = &condition.flag {
        return format!("{} = flag:{flag}", condition.field);
    }
    let values = condition
        .values
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    format!("{} = {values}", condition.field)
}

pub(crate) fn format_attr_value(value: &EnumAttrValue) -> String {
    value.to_string()
}

pub(crate) fn condition_field<'a>(
    schema: &'a Schema,
    project: &'a Project,
    name: &str,
) -> Option<&'a Field> {
    if let Some(field) = schema.field(name) {
        return Some(field);
    }
    let owner = schema.attach_to.as_ref()?;
    project.schema(&owner.table)?.field(name)
}

pub(crate) fn parse_condition(
    schema: &Schema,
    project: &Project,
    text: &str,
) -> Result<Option<Condition>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let Some((field_name, rhs)) = trimmed.split_once('=') else {
        return Err("Condition must be `field = value, …` or `field = flag:name`".to_owned());
    };
    let field_name = field_name.trim();
    if field_name.is_empty() {
        return Err("Condition needs a field name".to_owned());
    }
    let field = condition_field(schema, project, field_name)
        .ok_or_else(|| format!("Condition field `{field_name}` does not exist in this schema"))?;
    let rhs = rhs.trim();
    if let Some(flag) = rhs.strip_prefix("flag:").map(str::trim) {
        let FieldType::Enum { name } = &field.ty else {
            return Err(format!(
                "`{field_name}` is not an enum field for a flag condition"
            ));
        };
        let def = schema
            .enum_def(name)
            .or_else(|| {
                project
                    .schema(&schema.attach_to.as_ref()?.table)
                    .and_then(|owner| owner.enum_def(name))
            })
            .ok_or_else(|| format!("Unknown enum `{name}`"))?;
        let labels = def
            .flag(flag)
            .ok_or_else(|| format!("Enum `{name}` has no flag `{flag}`"))?;
        return Ok(Some(Condition {
            field: field_name.to_owned(),
            values: labels
                .iter()
                .map(|label| ConditionValue::Label(label.clone()))
                .collect(),
            flag: Some(flag.to_owned()),
        }));
    }
    if rhs.is_empty() {
        return Err("Condition needs at least one value".to_owned());
    }
    let is_int = matches!(field.ty, FieldType::Int { .. });
    let mut values = Vec::new();
    for part in rhs.split(',') {
        let part = part.trim().trim_matches('"');
        if part.is_empty() {
            continue;
        }
        if is_int {
            let number = part
                .parse::<i64>()
                .map_err(|_| format!("`{part}` is not a whole number for `{field_name}`"))?;
            values.push(ConditionValue::Int(number));
        } else {
            values.push(ConditionValue::Label(part.to_owned()));
        }
    }
    if values.is_empty() {
        return Err("Condition needs at least one value".to_owned());
    }
    Ok(Some(Condition {
        field: field_name.to_owned(),
        values,
        flag: None,
    }))
}

pub(crate) fn parse_roles(text: &str) -> Result<Vec<Role>, String> {
    let mut roles = Vec::new();
    for part in text.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let role = Role::parse(part).ok_or_else(|| format!("Unknown role `{part}`"))?;
        roles.push(role);
    }
    Ok(roles)
}

pub(crate) fn parse_ref(text: &str) -> Result<Option<FieldRef>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if let Some((by, rhs)) = trimmed.split_once(':')
        && !by.trim().is_empty()
        && rhs.contains('=')
    {
        let mut map = indexmap::IndexMap::new();
        for entry in rhs.split(',') {
            let Some((key, table)) = entry.split_once('=') else {
                return Err("Polymorphic ref entries are `Label=table`".to_owned());
            };
            let key = key.trim();
            let table = table.trim();
            if key.is_empty() || table.is_empty() {
                return Err("Polymorphic ref entries need both label and table".to_owned());
            }
            map.insert(key.to_owned(), table.to_owned());
        }
        return Ok(Some(FieldRef::Polymorphic {
            by: by.trim().to_owned(),
            map,
        }));
    }
    Ok(Some(FieldRef::Table(trimmed.to_owned())))
}

pub(crate) fn parse_default(field: &Field, text: &str) -> Result<Option<DefaultValue>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    match &field.ty {
        FieldType::Int { .. } => trimmed
            .parse::<i64>()
            .map(|value| Some(DefaultValue::Int(value)))
            .map_err(|_| format!("`{trimmed}` is not a whole number")),
        FieldType::String { .. } => {
            let value = trimmed
                .strip_prefix('"')
                .and_then(|text| text.strip_suffix('"'))
                .unwrap_or(trimmed);
            Ok(Some(DefaultValue::String(value.to_owned())))
        }
        FieldType::Bool => match trimmed.to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" | "on" => Ok(Some(DefaultValue::Bool(true))),
            "false" | "no" | "0" | "off" => Ok(Some(DefaultValue::Bool(false))),
            _ => Err(format!("`{trimmed}` is not true or false")),
        },
        FieldType::Enum { .. } => {
            let value = trimmed
                .strip_prefix('"')
                .and_then(|text| text.strip_suffix('"'))
                .unwrap_or(trimmed);
            Ok(Some(DefaultValue::Enum(value.to_owned())))
        }
        FieldType::List { .. } | FieldType::Struct(_) => {
            let document = format!("value = {trimmed}");
            let table: toml::Table = toml::from_str(&document)
                .map_err(|error| format!("Invalid TOML default: {error}"))?;
            let value = table
                .get("value")
                .ok_or_else(|| "Invalid TOML default".to_owned())?;
            default_from_toml(&field.ty, value).map(Some)
        }
    }
}

fn default_from_toml(ty: &FieldType, value: &toml::Value) -> Result<DefaultValue, String> {
    match ty {
        FieldType::Int { min, max } => match value {
            toml::Value::Integer(number) if number >= min && number <= max => {
                Ok(DefaultValue::Int(*number))
            }
            toml::Value::Integer(number) => Err(format!(
                "{number} is outside {}",
                record_editor::format_range(*min, *max)
            )),
            _ => Err("Expected an integer".to_owned()),
        },
        FieldType::String { max_length } => match value {
            toml::Value::String(text) if text.len() <= *max_length as usize => {
                Ok(DefaultValue::String(text.clone()))
            }
            toml::Value::String(text) => Err(format!(
                "String length {} exceeds max_length {max_length}",
                text.len()
            )),
            _ => Err("Expected a string".to_owned()),
        },
        FieldType::Bool => match value {
            toml::Value::Boolean(flag) => Ok(DefaultValue::Bool(*flag)),
            _ => Err("Expected true or false".to_owned()),
        },
        FieldType::Enum { .. } => match value {
            toml::Value::String(label) => Ok(DefaultValue::Enum(label.clone())),
            _ => Err("Expected an enum variant name string".to_owned()),
        },
        FieldType::List { item, .. } => match value {
            toml::Value::Array(values) => values
                .iter()
                .enumerate()
                .map(|(index, value)| {
                    default_from_toml(item, value).map_err(|error| format!("Item {index}: {error}"))
                })
                .collect::<Result<Vec<_>, _>>()
                .map(DefaultValue::List),
            _ => Err("Expected an array".to_owned()),
        },
        FieldType::Struct(fields) => match value {
            toml::Value::Table(table) => {
                let mut out = indexmap::IndexMap::new();
                for (key, value) in table {
                    let Some(field) = fields.iter().find(|field| field.name == *key) else {
                        return Err(format!("Unknown struct field `{key}`"));
                    };
                    out.insert(
                        key.clone(),
                        default_from_toml(&field.ty, value)
                            .map_err(|error| format!("Field `{key}`: {error}"))?,
                    );
                }
                for field in fields {
                    if !table.contains_key(&field.name) {
                        return Err(format!("Missing struct field `{}`", field.name));
                    }
                }
                Ok(DefaultValue::Struct(out))
            }
            _ => Err("Expected a table like { field = value, \u{2026} }".to_owned()),
        },
    }
}

/// Formats a list or struct default as full TOML text for the detail editor.
pub(crate) fn format_default_toml(default: Option<&DefaultValue>) -> String {
    fn render(value: &DefaultValue) -> String {
        match value {
            DefaultValue::Int(number) => number.to_string(),
            DefaultValue::String(text) => format!("{text:?}"),
            DefaultValue::Enum(label) => format!("{label:?}"),
            DefaultValue::Bool(flag) => flag.to_string(),
            DefaultValue::List(values) => {
                let rendered: Vec<String> = values.iter().map(render).collect();
                format!("[{}]", rendered.join(", "))
            }
            DefaultValue::Struct(fields) => {
                let rendered: Vec<String> = fields
                    .iter()
                    .map(|(name, value)| format!("{name} = {}", render(value)))
                    .collect();
                format!("{{ {} }}", rendered.join(", "))
            }
        }
    }
    default.map(render).unwrap_or_default()
}

pub(crate) fn parse_check(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "true" | "yes" | "y" | "1" | "on" | "checked"
    )
}

pub(crate) fn parse_attr_value(text: &str) -> EnumAttrValue {
    let trimmed = text.trim();
    if let Some(inner) = trimmed
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
    {
        let values = inner
            .split(',')
            .map(|part| part.trim().trim_matches('"').to_owned())
            .filter(|part| !part.is_empty())
            .collect();
        return EnumAttrValue::List(values);
    }
    if let Ok(number) = trimmed.parse::<i64>() {
        return EnumAttrValue::Int(number);
    }
    EnumAttrValue::String(trimmed.trim_matches('"').to_owned())
}

fn parse_plain_encoding(text: &str) -> Option<Encoding> {
    let lower = text.trim().to_ascii_lowercase();
    let scalar = match lower.as_str() {
        "number (1 byte)" => Some(ScalarEncoding::Char),
        "number (2 bytes)" => Some(ScalarEncoding::Short),
        "number (3 bytes)" => Some(ScalarEncoding::Three),
        "number (4 bytes)" => Some(ScalarEncoding::Int),
        "raw byte" => Some(ScalarEncoding::Byte),
        _ => None,
    };
    if let Some(scalar) = scalar {
        return Some(match scalar {
            ScalarEncoding::Char => Encoding::Char,
            ScalarEncoding::Short => Encoding::Short,
            ScalarEncoding::Three => Encoding::Three,
            ScalarEncoding::Int => Encoding::Int,
            ScalarEncoding::Byte => Encoding::Byte,
        });
    }
    if let Some(name) = text.trim().strip_prefix("Text, length from ") {
        let name = name.trim();
        if !name.is_empty() {
            return Some(Encoding::String {
                length: eostudio_core::schema::StringLength::Length(name.to_owned()),
            });
        }
    }
    match lower.as_str() {
        "text, 1-byte length" => Some(Encoding::String {
            length: eostudio_core::schema::StringLength::Prefix(
                eostudio_core::schema::LengthPrefix::Char,
            ),
        }),
        "text, 2-byte length" => Some(Encoding::String {
            length: eostudio_core::schema::StringLength::Prefix(
                eostudio_core::schema::LengthPrefix::Short,
            ),
        }),
        _ => None,
    }
}

pub(crate) fn parse_encoding(current: &Encoding, text: &str) -> Result<Encoding, String> {
    let trimmed = text.trim();
    if let Some(plain) = parse_plain_encoding(trimmed) {
        return Ok(plain);
    }
    if let Encoding::Length { name, .. } = current
        && let Some(scalar) = eostudio_core::schema::ScalarEncoding::parse(trimmed)
    {
        return Ok(Encoding::Length {
            name: name.clone(),
            encoding: scalar,
        });
    }
    let encoding = match trimmed {
        "char" => Encoding::Char,
        "short" => Encoding::Short,
        "three" => Encoding::Three,
        "int" => Encoding::Int,
        "byte" => Encoding::Byte,
        "string(char)" | "string:char" => Encoding::String {
            length: eostudio_core::schema::StringLength::Prefix(
                eostudio_core::schema::LengthPrefix::Char,
            ),
        },
        "string(short)" | "string:short" => Encoding::String {
            length: eostudio_core::schema::StringLength::Prefix(
                eostudio_core::schema::LengthPrefix::Short,
            ),
        },
        "string" => match current {
            Encoding::String { .. } => current.clone(),
            _ => {
                return Err(
                    "Use `string(char)` or `string(short)`, or keep the existing string length"
                        .to_owned(),
                );
            }
        },
        "array" | "struct" => match current {
            Encoding::Array { .. } if trimmed == "array" => current.clone(),
            Encoding::Struct { .. } if trimmed == "struct" => current.clone(),
            _ => {
                return Err(format!(
                    "`{trimmed}` cannot be entered without its nested items"
                ));
            }
        },
        _ if trimmed.starts_with("fixed_string") => parse_fixed_string_encoding(trimmed)?,
        _ if trimmed.contains("scaled") => parse_scaled_encoding(trimmed)?,
        _ => return Err(format!("Unknown encoding `{trimmed}`")),
    };
    Ok(encoding)
}

fn parse_fixed_string_encoding(text: &str) -> Result<Encoding, String> {
    let inner = text
        .trim()
        .strip_prefix("fixed_string")
        .unwrap_or(text)
        .trim();
    let inner = inner
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .or_else(|| inner.strip_prefix(':').map(str::trim))
        .ok_or_else(|| "Use fixed_string(length) or fixed_string(length, pad)".to_owned())?;
    let mut parts = inner.split(',');
    let length = parts
        .next()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .ok_or_else(|| "fixed_string needs a length".to_owned())?
        .parse::<u32>()
        .map_err(|_| "fixed_string length must be a whole number".to_owned())?;
    let pad = match parts.next().map(str::trim).filter(|part| !part.is_empty()) {
        Some(text) => text
            .parse::<u8>()
            .map_err(|_| "fixed_string pad must be 0..255".to_owned())?,
        None => 0,
    };
    if parts.next().is_some() {
        return Err("fixed_string takes at most length and pad".to_owned());
    }
    Ok(Encoding::FixedString { length, pad })
}

fn parse_scaled_encoding(text: &str) -> Result<Encoding, String> {
    let trimmed = text.trim();
    let (left, right) = trimmed
        .split_once('/')
        .ok_or_else(|| "Scaled encoding must look like `char scaled 5/32`".to_owned())?;
    let left = left.trim();
    let denominator = right
        .trim()
        .parse::<i64>()
        .map_err(|_| "Scaled denominator must be a whole number".to_owned())?;
    let (scalar_name, numerator) = match left.split_once("scaled") {
        Some((scalar, numerator)) => (scalar.trim(), numerator.trim()),
        None => {
            let (numerator, scalar) = left
                .split_once(' ')
                .ok_or_else(|| "Scaled encoding must look like `char scaled 5/32`".to_owned())?;
            (scalar.trim(), numerator.trim())
        }
    };
    let encoding = ScalarEncoding::parse(scalar_name)
        .ok_or_else(|| format!("Unknown scalar encoding `{scalar_name}`"))?;
    let numerator = numerator
        .parse::<i64>()
        .map_err(|_| "Scaled numerator must be a whole number".to_owned())?;
    if numerator <= 0 || denominator <= 0 {
        return Err("Scaled numerator and denominator must be positive".to_owned());
    }
    Ok(Encoding::Scaled {
        encoding,
        numerator,
        denominator,
    })
}

/// Whole-number sizes offered by the Add Field dialog and Fields table, in
/// increasing capacity and with the encoding each layout will use.
pub(crate) const WHOLE_NUMBER_OPTIONS: &[(&str, &str)] = &[
    ("int:char", "Whole number (0 to 252)"),
    ("int:short", "Whole number (0 to 64,008)"),
    ("int:three", "Whole number (0 to 16,194,276)"),
    ("int:int", "Whole number (up to 4 billion)"),
];

pub(crate) fn whole_number_max_for(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    for (value, label) in WHOLE_NUMBER_OPTIONS {
        if trimmed.eq_ignore_ascii_case(value) || trimmed.eq_ignore_ascii_case(label) {
            return Some(match *value {
                "int:char" => eostudio_core::schema::EO_CHAR_MAX,
                "int:short" => eostudio_core::schema::EO_SHORT_MAX,
                "int:three" => eostudio_core::schema::EO_THREE_MAX,
                _ => eostudio_core::schema::EO_INT_MAX,
            });
        }
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "whole number" | "int" => Some(eostudio_core::schema::EO_CHAR_MAX),
        _ => None,
    }
}

/// Plain type choices for the Add Field dialog and Fields table.
pub(crate) fn field_type_options(schema: &Schema) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = WHOLE_NUMBER_OPTIONS
        .iter()
        .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
        .collect();
    out.push(("string".to_owned(), "Text".to_owned()));
    out.push(("bool".to_owned(), "Yes / No".to_owned()));
    for name in schema.enums.keys() {
        out.push((
            format!("enum:{name}"),
            format!("Choice: {}", crate::display::schema_enum_label(name)),
        ));
    }
    out
}

pub(crate) fn field_type_display(_schema: &Schema, ty: &FieldType) -> String {
    match ty {
        FieldType::Int { .. } => "Whole number".to_owned(),
        FieldType::String { .. } => "Text".to_owned(),
        FieldType::Bool => "Yes / No".to_owned(),
        FieldType::Enum { name } => format!("Choice: {}", crate::display::schema_enum_label(name)),
        FieldType::List { .. } => "List".to_owned(),
        FieldType::Struct(_) => "Group of fields".to_owned(),
    }
}

pub(crate) fn field_table_options(project: &Project) -> Vec<(String, String)> {
    let mut tables: Vec<String> = project
        .schemas
        .keys()
        .chain(project.tables.keys())
        .chain(project.attached.keys())
        .cloned()
        .collect();
    tables.sort();
    tables.dedup();
    let mut out = vec![(String::new(), "(None)".to_owned())];
    for table in tables {
        out.push((
            table.clone(),
            crate::display::table_title_in(Some(project), &table),
        ));
    }
    out
}

pub(crate) fn field_group_options(schema: &Schema) -> Vec<(String, String)> {
    let mut names: Vec<String> = vec!["General".to_owned()];
    for name in schema.groups.keys() {
        if !names.contains(name) {
            names.push(name.clone());
        }
    }
    fn collect(fields: &[Field], names: &mut Vec<String>) {
        for field in fields {
            if let Some(group) = &field.hints.group
                && !group.trim().is_empty()
                && !names.contains(group)
            {
                names.push(group.clone());
            }
            match &field.ty {
                FieldType::Struct(fields) => collect(fields, names),
                FieldType::List { item, .. } => {
                    if let FieldType::Struct(fields) = item.as_ref() {
                        collect(fields, names);
                    }
                }
                _ => {}
            }
        }
    }
    collect(&schema.fields, &mut names);
    let mut rest: Vec<String> = names.split_off(1);
    rest.sort_by_key(|name| name.to_lowercase());
    names.extend(rest);
    names.into_iter().map(|name| (name.clone(), name)).collect()
}

pub(crate) fn stored_layout_label(layout: &str) -> String {
    match layout {
        "vanilla" => "Vanilla".to_owned(),
        "deep" => "Deep".to_owned(),
        "emf" => "Map (EMF)".to_owned(),
        other => crate::display::title_case_label(&other.replace('_', " ")),
    }
}

pub(crate) fn field_store_options(project: &Project, schema: &Schema) -> Vec<(String, String)> {
    use eostudio_core::project::{TargetFormat, ordered_target_names};
    let mut layouts: Vec<String> = Vec::new();
    for name in ordered_target_names(&project.manifest.targets) {
        let Some(target) = project.manifest.targets.get(&name) else {
            continue;
        };
        let layout = match target.format {
            TargetFormat::Vanilla | TargetFormat::Eoserv | TargetFormat::Reoserv => "vanilla",
            TargetFormat::Deep => "deep",
            TargetFormat::Client => continue,
        };
        if schema.layouts.contains_key(layout) && !layouts.iter().any(|seen| seen == layout) {
            layouts.push(layout.to_owned());
        }
    }
    if layouts.is_empty() {
        layouts.extend(schema.layouts.keys().cloned());
    }
    let mut out: Vec<(String, String)> = vec![(String::new(), "Not exported".to_owned())];
    out.extend(layouts.into_iter().map(|layout| {
        let label = stored_layout_label(&layout);
        (layout, label)
    }));
    out
}

pub(crate) fn field_ref_display(project: &Project, reference: Option<&FieldRef>) -> String {
    match reference {
        None => String::new(),
        Some(FieldRef::Table(table)) => crate::display::table_title_in(Some(project), table),
        Some(FieldRef::Polymorphic { by, map }) => {
            let targets: Vec<String> = map
                .values()
                .map(|table| crate::display::table_title_in(Some(project), table))
                .collect();
            format!("depends on {by}: {}", targets.join(", "))
        }
    }
}

pub(crate) fn field_name_from_label(label: &str) -> String {
    let mut out = String::new();
    let mut last_sep = true;
    for ch in label.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_sep = false;
        } else if !last_sep {
            out.push('_');
            last_sep = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        return "new_field".to_owned();
    }
    if out.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        out.insert_str(0, "field_");
    }
    out
}

fn find_type_option(schema: &Schema, text: &str) -> Option<(String, FieldType)> {
    let trimmed = text.trim();
    let options = field_type_options(schema);
    let selected = options.iter().find(|(value, label)| {
        value.eq_ignore_ascii_case(trimmed) || label.eq_ignore_ascii_case(trimmed)
    });
    let value = selected.map(|(value, _)| value.clone()).unwrap_or_else(|| {
        if trimmed.eq_ignore_ascii_case("Whole number") || trimmed == "int" {
            "int:char".to_owned()
        } else if trimmed.starts_with("int(") || trimmed.starts_with("int:") {
            trimmed.to_owned()
        } else if trimmed == "string"
            || trimmed.starts_with("string(")
            || trimmed.starts_with("string:")
        {
            "string".to_owned()
        } else if trimmed == "bool" {
            "bool".to_owned()
        } else if let Some(name) = trimmed
            .strip_prefix("enum:")
            .or_else(|| trimmed.strip_prefix("enum "))
        {
            format!("enum:{}", name.trim())
        } else {
            trimmed.to_owned()
        }
    });
    let ty = if value.starts_with("int") {
        if let Some(max) = whole_number_max_for(&value) {
            FieldType::Int { min: 0, max }
        } else {
            let nested = value
                .strip_prefix("int(")
                .and_then(|rest| rest.strip_suffix(')'))?;
            let (min, max) = parse_bounds(nested)?;
            FieldType::Int { min, max }
        }
    } else if value == "string" {
        FieldType::String { max_length: 252 }
    } else if value == "bool" {
        FieldType::Bool
    } else {
        let name = value.strip_prefix("enum:")?.trim();
        schema.enum_def(name)?;
        FieldType::Enum {
            name: name.to_owned(),
        }
    };
    Some((value, ty))
}

pub(crate) fn parse_type_change(
    schema: &Schema,
    field: &Field,
    text: &str,
) -> Result<FieldType, String> {
    let trimmed = text.trim();
    // Keeping a plain "Whole number" cell keeps the existing bounds.
    if trimmed == "int" || trimmed.eq_ignore_ascii_case("Whole number") {
        let (min, max) = match &field.ty {
            FieldType::Int { min, max } => (*min, *max),
            _ => (0, eostudio_core::schema::EO_CHAR_MAX),
        };
        return Ok(FieldType::Int { min, max });
    }
    if let Some(max) = whole_number_max_for(trimmed) {
        return Ok(FieldType::Int { min: 0, max });
    }
    if trimmed.starts_with("int(")
        && let Some((value, ty)) = find_type_option(schema, trimmed)
    {
        let _ = value;
        return Ok(ty);
    }
    if trimmed == "string" || trimmed.starts_with("string(") || trimmed.starts_with("string:") {
        let max_length = match &field.ty {
            FieldType::String { max_length } => *max_length,
            _ => 252,
        };
        return Ok(FieldType::String { max_length });
    }
    if trimmed == "bool" {
        return Ok(FieldType::Bool);
    }
    if let Some(name) = trimmed
        .strip_prefix("enum:")
        .or_else(|| trimmed.strip_prefix("enum "))
    {
        let name = name.trim();
        if schema.enum_def(name).is_none() {
            return Err(format!("Unknown enum `{name}`"));
        }
        return Ok(FieldType::Enum {
            name: name.to_owned(),
        });
    }
    if let Some((value, ty)) = find_type_option(schema, trimmed) {
        return match ty {
            FieldType::Int { .. } => Ok(ty),
            FieldType::String { .. } => {
                let _ = value;
                let max_length = match &field.ty {
                    FieldType::String { max_length } => *max_length,
                    _ => 252,
                };
                Ok(FieldType::String { max_length })
            }
            other => {
                let _ = value;
                Ok(other)
            }
        };
    }
    Err(format!(
        "Type must be Whole number, Text, Yes / No or a Choice list (got `{trimmed}`)"
    ))
}

pub(crate) fn split_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

pub(crate) fn value_display(value: &Value) -> String {
    match value {
        Value::Int(number) => number.to_string(),
        Value::Str(text) => format!("{text:?}"),
        Value::Bool(flag) => flag.to_string(),
        Value::Enum(label) => label.clone(),
        Value::List(values) => format!("{} item(s)", values.len()),
        Value::Struct(_) => "{…}".to_owned(),
        Value::Ref(RefValue::None) => "(none)".to_owned(),
        Value::Ref(RefValue::Key(key)) => key.to_string(),
        Value::Ref(RefValue::Dangling(id)) => format!("#{id} (missing)"),
    }
}

// ---------------------------------------------------------------------------
// Public entry points called from App
// ---------------------------------------------------------------------------

pub(crate) fn build_schema_document(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    doc_key: &DocKey,
    table: &str,
    project: &Project,
    thumbs: Option<&ThumbService>,
    bitmaps: Option<&crate::bitmap_source::AppBitmapSource>,
) -> SchemaDoc {
    let mut state = ui::build(ui, root, doc_key, table, project, thumbs, bitmaps);
    if let Some(schema) = project.schema(table) {
        ui::refresh_all(ui, &mut state, schema, project);
    }
    let (width, height) = (state.width, state.height);
    ui::layout_schema_doc(ui, &mut state, width, height);
    state
}

impl SchemaDoc {
    /// Scroll box handle for a semantic non-map tab index (TAB_FIELDS,
    /// TAB_GROUPS, TAB_ENUMS, TAB_LAYOUTS, TAB_SAMPLE); maps insert Layers
    /// after Fields.
    pub(crate) fn tab_scroll(&self, tab: usize) -> Handle<ScrollBox> {
        let index = if self.is_map_schema && tab >= TAB_GROUPS {
            tab + 1
        } else {
            tab
        };
        self.scrolls.get(index).copied().unwrap_or(self.scrolls[0])
    }
}

pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: SchemaMsg) {
    match message {
        SchemaMsg::Resize { doc, width, height } => {
            let Some(index) = document_index(app, &doc) else {
                return;
            };
            let root = app.documents[index]
                .schema_doc
                .as_ref()
                .map(|state| state.root);
            let (width, height) = if width <= 40 || height <= 40 {
                let rect = root.and_then(|root| ui.widget_rect(root));
                (
                    rect.map(|rect| rect.width)
                        .filter(|width| *width > 40)
                        .unwrap_or(width.max(900)),
                    rect.map(|rect| rect.height)
                        .filter(|height| *height > 40)
                        .unwrap_or(height.max(600)),
                )
            } else {
                (width, height)
            };
            if let Some(state) = app.documents[index].schema_doc.as_mut() {
                state.width = width;
                state.height = height;
                ui::layout_schema_doc(ui, state, width, height);
            }
        }
        SchemaMsg::TabSelected { doc, index } => {
            let Some(state) = schema_doc_mut(app, &doc) else {
                return;
            };
            state.active_tab = index.min(state.tab_captions.len().saturating_sub(1));
            ui[state.pages].set_selected_index(state.active_tab);
            if state.tab_captions.get(state.active_tab) == Some(&"Layers")
                && let Some(list) = state.layers.as_ref().map(|layers| layers.list)
            {
                ui.focus(list);
            }
        }
        SchemaMsg::OpenLayers { doc } => {
            let Some(state) = schema_doc_mut(app, &doc) else {
                return;
            };
            let tab = state
                .tab_captions
                .iter()
                .position(|caption| *caption == "Layers")
                .unwrap_or(1)
                .min(state.tab_captions.len().saturating_sub(1));
            state.active_tab = tab;
            ui[state.pages].set_selected_index(tab);
            if let Some(layers) = state.layers.as_mut()
                && let Some(row) = layers
                    .rows
                    .iter()
                    .position(|row| row.kind == layers::LayerKind::TileTypes)
            {
                layers.selected = Some(layers.rows[row].clone());
            }
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::SelectField { doc, row } => {
            let Some(state) = schema_doc_mut(app, &doc) else {
                return;
            };
            let path = state.field_rows.get(row).map(|meta| meta.path.clone());
            state.selected_field = path;
            state.selected_layout_item = None;
            state.selected_case = None;
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::FieldDetail { doc, key, text } => {
            field_detail_edit(app, ui, &doc, key, &text);
        }
        SchemaMsg::Description { doc, text } => {
            description_edit(app, ui, &doc, &text);
        }
        SchemaMsg::Label { doc, text } => {
            metadata_edit(app, ui, &doc, MetadataField::Label, &text);
        }
        SchemaMsg::Singular { doc, text } => {
            metadata_edit(app, ui, &doc, MetadataField::Singular, &text);
        }
        SchemaMsg::Icon { doc, row } => {
            icon_edit(app, ui, &doc, row);
        }
        SchemaMsg::LayoutFile { doc, text } => {
            layout_settings_edit(app, ui, &doc, LayoutSetting::File, &text);
        }
        SchemaMsg::LayoutSplit { doc, text } => {
            layout_settings_edit(app, ui, &doc, LayoutSetting::Split, &text);
        }
        SchemaMsg::LayoutBuildToggle { doc, build, on } => {
            layout_builds_toggle(app, ui, &doc, build, on);
        }
        SchemaMsg::FieldCell {
            doc,
            row,
            col,
            text,
        } => {
            field_cell_edit(app, ui, &doc, row, col, &text);
        }
        SchemaMsg::AddField { doc, name } => {
            if name.is_some() {
                add_field(app, ui, &doc, name);
            } else {
                open_add_field_dialog(app, ui, &doc);
            }
        }
        SchemaMsg::AddFieldOption { doc, key, value } => {
            add_field_option(app, ui, &doc, key, &value);
        }
        SchemaMsg::AddFieldResult { doc, result } => {
            finish_add_field_dialog(app, ui, &doc, result);
        }
        SchemaMsg::RemoveField { doc } => {
            request_remove_field(app, ui, &doc);
        }
        SchemaMsg::SelectCase { doc, row } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.selected_case = (row < state.cases.len()).then_some(row);
            }
        }
        SchemaMsg::CaseCell {
            doc,
            row,
            col,
            text,
        } => {
            case_cell_edit(app, ui, &doc, row, col, &text);
        }
        SchemaMsg::AddCase { doc } => {
            add_case(app, ui, &doc);
        }
        SchemaMsg::RemoveCase { doc } => {
            remove_case(app, ui, &doc);
        }
        SchemaMsg::GroupCell {
            doc,
            row,
            col,
            text,
        } => {
            group_cell_edit(app, ui, &doc, row, col, &text);
        }
        SchemaMsg::NewGroup { doc, text } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.new_group = text;
            }
        }
        SchemaMsg::AddGroup { doc } => {
            add_group(app, ui, &doc);
        }
        SchemaMsg::RemoveGroup { doc } => {
            remove_group(app, ui, &doc);
        }
        SchemaMsg::SelectEnum { doc, row } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.selected_enum = row;
                state.selected_enum_value = None;
            }
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::EnumName { doc, text } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.enum_name_text = text;
            }
        }
        SchemaMsg::AddEnum { doc } => {
            add_enum(app, ui, &doc);
        }
        SchemaMsg::RenameEnum { doc } => {
            rename_enum(app, ui, &doc);
        }
        SchemaMsg::RemoveEnum { doc } => {
            request_remove_enum(app, ui, &doc);
        }
        SchemaMsg::SelectEnumValue { doc, row } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.selected_enum_value =
                    state.enum_values.get(row).map(|(label, _)| label.clone());
            }
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::SelectFlag { doc, row } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                let flag = state.flag_names.get(row).cloned();
                state.selected_flag = flag;
            }
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::EnumValueCell {
            doc,
            row,
            col,
            text,
        } => {
            enum_value_cell_edit(app, ui, &doc, row, col, &text);
        }
        SchemaMsg::NewValueLabel { doc, text } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.new_value_label = text;
            }
        }
        SchemaMsg::NewValueId { doc, text } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.new_value_id = text;
            }
        }
        SchemaMsg::AddEnumValue { doc } => {
            add_enum_value(app, ui, &doc);
        }
        SchemaMsg::RemoveEnumValue { doc } => {
            request_remove_enum_value(app, ui, &doc);
        }
        SchemaMsg::NewFlag { doc, text } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.new_flag = text;
            }
        }
        SchemaMsg::AddEnumFlag { doc } => {
            add_enum_flag(app, ui, &doc);
        }
        SchemaMsg::RemoveEnumFlag { doc } => {
            remove_enum_flag(app, ui, &doc);
        }
        SchemaMsg::AttrCell {
            doc,
            row,
            col,
            text,
        } => {
            attr_cell_edit(app, ui, &doc, row, col, &text);
        }
        SchemaMsg::NewAttrName { doc, text } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.new_attr_name = text;
            }
        }
        SchemaMsg::NewAttrValue { doc, text } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.new_attr_value = text;
            }
        }
        SchemaMsg::AddEnumAttr { doc } => {
            add_enum_attr(app, ui, &doc);
        }
        SchemaMsg::RemoveEnumAttr { doc } => {
            remove_enum_attr(app, ui, &doc);
        }
        SchemaMsg::SelectLayout { doc, row } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.selected_layout = row;
                state.selected_layout_item = None;
            }
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::SelectLayoutItem { doc, row } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.selected_layout_item =
                    state.layout_rows.get(row).map(|meta| meta.path.clone());
                state.selected_field = None;
            }
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::LayoutCell {
            doc,
            row,
            col,
            text,
        } => {
            layout_cell_edit(app, ui, &doc, row, col, &text);
        }
        SchemaMsg::LayoutMove { doc, row, delta } => {
            let row = if row == usize::MAX {
                schema_doc_mut(app, &doc)
                    .and_then(|state| ui[state.layout_grid].caret().map(|(row, _)| row))
                    .unwrap_or(usize::MAX)
            } else {
                row
            };
            if row != usize::MAX {
                layout_move(app, ui, &doc, row, delta);
            }
        }
        SchemaMsg::LayoutInsert { doc } => {
            layout_insert(app, ui, &doc);
        }
        SchemaMsg::LayoutRemove { doc } => {
            layout_remove(app, ui, &doc);
        }
        SchemaMsg::LayoutHeaderMagic { doc, text } => {
            layout_header_magic_edit(app, ui, &doc, &text);
        }
        SchemaMsg::HeaderAdd { doc } => {
            layout_header_add(app, ui, &doc);
        }
        SchemaMsg::HeaderRemove { doc } => {
            layout_header_remove(app, ui, &doc);
        }
        SchemaMsg::HeaderCell {
            doc,
            row,
            col,
            text,
        } => {
            layout_header_cell_edit(app, ui, &doc, row, col, &text);
        }
        SchemaMsg::SelectSampleRecord { doc, row } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.sample_record = state
                    .sample_record_rows
                    .get(row)
                    .map(|record| record.key.clone());
            }
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::SelectSampleLayout { doc, row } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                state.sample_layout = row;
            }
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::SelectSampleField { doc, row } => {
            if let Some(state) = schema_doc_mut(app, &doc)
                && let Some(range) = state.sample_field_ranges.get(row)
            {
                state.selected_field = Some(SchemaFieldPath::new(&range.path));
                state.selected_layout_item = None;
            }
            refresh_schema_doc(app, ui, &doc);
        }
        SchemaMsg::DialogResult { doc, result } => {
            finish_dialog(app, ui, &doc, result);
        }
        SchemaMsg::DialogLink { doc, table, key } => {
            if let Some(state) = schema_doc_mut(app, &doc) {
                if let Some(form) = state.dialog_form.take() {
                    ui.close(form);
                }
                state.pending = None;
            }
            app.open_record_ref(ui, &table, &key);
        }
        SchemaMsg::LayerSelect { doc, row } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::Select(row));
        }
        SchemaMsg::LayerSetting { doc, key, value } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::Setting { key, value });
        }
        SchemaMsg::LayerAction { doc, action } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::Action(action));
        }
        SchemaMsg::LayerFieldSelect { doc, row } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::FieldSelect(row));
        }
        SchemaMsg::LayerFieldCell {
            doc,
            row,
            col,
            text,
        } => {
            layers::handle_message(
                app,
                ui,
                &doc,
                layers::LayerMsg::FieldCell { row, col, text },
            );
        }
        SchemaMsg::LayerFieldDetail { doc, key, text } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::FieldDetail { key, text });
        }
        SchemaMsg::LayerDialogOption { doc, key, value } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::DialogOption { key, value });
        }
        SchemaMsg::LayerDialogResult { doc, result } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::DialogResult(result));
        }
        SchemaMsg::LayerTileCell {
            doc,
            row,
            col,
            text,
        } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::TileCell { row, col, text });
        }
        SchemaMsg::LayerTileSelect { doc, row, col } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::TileSelect { row, col });
        }
        SchemaMsg::LayerColorPick { doc, target } => {
            layers::open_color_picker(app, ui, &doc, &target);
        }
        SchemaMsg::LayerIconPick { doc } => {
            layers::open_icon_picker(app, ui, &doc);
        }
        SchemaMsg::LayerSymbolPick { doc, target } => {
            layers::open_symbol_picker(app, ui, &doc, &target);
        }
        SchemaMsg::LayerSymbolSelect { doc, row } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::SymbolSelect { row });
        }
        SchemaMsg::LayerSymbolLetter { doc, text } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::SymbolLetter { text });
        }
        SchemaMsg::LayerSymbolResult { doc, result } => {
            layers::handle_message(app, ui, &doc, layers::LayerMsg::SymbolResult(result));
        }
    }
}

/// Redraws the schema editor's scheme-colored drawings after a theme or color scheme change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, state: &mut SchemaDoc) {
    ui::refresh_theme(ui, state);
    if let Some(dialog) = &state.add_field_dialog {
        let warning = AppColors::from_scheme(ui.scheme()).warning;
        ui[dialog.store_warning].set_text_color(Some(warning.into()));
    }
}

pub(crate) fn refresh_schema_doc(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = document_index(app, key) else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(state) = app.documents[index].schema_doc.as_mut() else {
        return;
    };
    let Some(schema) = project.schema(&state.table) else {
        return;
    };
    ui::refresh_all(ui, state, schema, &project);
    ui::layout_schema_doc(ui, state, state.width, state.height);
}

/// Refreshes only the description box after a schema description edit.
pub(crate) fn refresh_schema_doc_description(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = document_index(app, key) else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(state) = app.documents[index].schema_doc.as_mut() else {
        return;
    };
    let Some(schema) = project.schema(&state.table) else {
        return;
    };
    ui::refresh_description(ui, state, schema);
}

/// Refreshes one field's grid row and detail form after a metadata edit.
/// Falls back to the full refresh when the row cache is missing.
pub(crate) fn refresh_schema_doc_field(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    path: &SchemaFieldPath,
) {
    let result = {
        let Some(index) = document_index(app, key) else {
            return;
        };
        let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(state) = app.documents[index].schema_doc.as_mut() else {
            return;
        };
        let Some(schema) = project.schema(&state.table) else {
            return;
        };
        let result = ui::refresh_field(ui, state, schema, &project, path);
        if result == Some(true) {
            ui::layout_schema_doc(ui, state, state.width, state.height);
        }
        result
    };
    if result.is_none() {
        refresh_schema_doc(app, ui, key);
    }
}

pub(crate) fn apply_thumb_ready(
    app: &mut App,
    ui: &mut Ui<Msg>,
    ready: &eostudio::thumbs::ThumbReady,
) {
    let Some(image) = app
        .ref_ui
        .service
        .as_ref()
        .and_then(|service| service.get(&ready.0))
    else {
        return;
    };
    let key = ready.0.clone();
    for document in &mut app.documents {
        let Some(state) = document.schema_doc.as_mut() else {
            continue;
        };
        ui::apply_sample_thumb(ui, state, &key, &image);
    }
}

// ---------------------------------------------------------------------------
// Command application
// ---------------------------------------------------------------------------

fn document_index(app: &App, key: &DocKey) -> Option<usize> {
    app.documents
        .iter()
        .position(|document| &document.key == key)
}

fn schema_doc_mut<'a>(app: &'a mut App, key: &DocKey) -> Option<&'a mut SchemaDoc> {
    app.documents
        .iter_mut()
        .find(|document| &document.key == key)
        .and_then(|document| document.schema_doc.as_mut())
}

/// Applies `command` through the project edit path and records it on `doc`'s
/// undo stack when it succeeds. Error dialogs/problems are handled here.
fn run_command(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    table: &str,
    command: SchemaCommand,
    label: &'static str,
    before_apply: impl FnOnce(&mut SchemaDoc),
) -> bool {
    run_command_coalesced(app, ui, doc_key, table, command, label, false, before_apply)
}

#[allow(clippy::too_many_arguments)]
fn run_command_coalesced(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    table: &str,
    command: SchemaCommand,
    label: &'static str,
    coalesce: bool,
    before_apply: impl FnOnce(&mut SchemaDoc),
) -> bool {
    let touched = command.touched_fields();
    let refresh_tree = !command.is_metadata_only();
    let refresh = command.refresh_kind();
    let result = app.edit_project(|project, refs| command.apply(project, refs));
    let Some(result) = result else {
        return false;
    };
    match result {
        Ok(applied) => {
            let effect_table = table.to_owned();
            app.project_undo
                .push(Command::Schema(Box::new(command)), coalesce);
            if let Some(state) = schema_doc_mut(app, doc_key) {
                before_apply(state);
                state.schema_errors.clear();
                state.error_fields.clear();
                state.error_layouts.clear();
                state.error_groups.clear();
            }
            clear_schema_problems(app, ui, table);
            let notice = app.apply_project_effects(
                ui,
                &[ProjectEffect::SchemaChanged {
                    table: effect_table,
                    fields: touched,
                    refresh_tree,
                    refresh,
                }],
            );
            if let Some(notice) = notice {
                app.log_output(ui, notice.clone());
                status::set_message(ui, app.status, notice);
            } else if let Some(backup) = &applied.backup_path {
                let message = format!(
                    "Removed values backed up to .eostudio/backup/{backup} (kept until the next commit)"
                );
                app.log_output(ui, message.clone());
                status::set_message(ui, app.status, message);
            } else {
                status::set_message(ui, app.status, format!("Schema edit applied: {label}"));
            }
            true
        }
        Err(error) => {
            handle_command_error(app, ui, doc_key, table, error);
            refresh_schema_doc(app, ui, doc_key);
            false
        }
    }
}

fn handle_command_error(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    table: &str,
    error: SchemaEditError,
) {
    match error {
        SchemaEditError::Schema { table, errors } => {
            let list = errors.errors().to_vec();
            if let Some(state) = schema_doc_mut(app, doc_key) {
                state.schema_errors = list.clone();
                state.error_fields.clear();
                state.error_layouts.clear();
                state.error_groups.clear();
                for error in &list {
                    record_error_marker(state, error);
                }
            }
            set_schema_problems(app, ui, table.as_str(), &list);
            let message = format!("Schema error: {errors}");
            app.log_output(ui, message.clone());
            status::set_message(ui, app.status, message);
        }
        SchemaEditError::ValueFailures {
            table,
            failures,
            message,
        } => {
            let text = format!("Change refused: {message}");
            app.log_output(ui, text.clone());
            status::set_message(ui, app.status, text);
            show_failure_dialog(app, ui, doc_key, &table, &failures);
        }
        SchemaEditError::EnumValueInUse {
            enum_name,
            label,
            users,
            message,
        } => {
            let text = format!("Cannot remove {enum_name}.{label}: {message}");
            app.log_output(ui, text.clone());
            status::set_message(ui, app.status, text);
            show_users_dialog(
                app,
                ui,
                doc_key,
                &format!("Cannot remove {enum_name}.{label}"),
                "This enum value is still in use. Change these references first.",
                &users,
                None,
            );
        }
        SchemaEditError::EnumInUse {
            enum_name,
            users,
            message,
        } => {
            let text = format!("Cannot remove enum {enum_name}: {message}");
            app.log_output(ui, text.clone());
            status::set_message(ui, app.status, text);
            show_users_dialog(
                app,
                ui,
                doc_key,
                &format!("Cannot remove enum {enum_name}"),
                "This enum is still used by the schema or its records.",
                &users,
                None,
            );
        }
        other => {
            let text = format!("Schema edit failed: {other}");
            app.log_output(ui, text.clone());
            status::set_message(ui, app.status, text);
            if let Some(state) = schema_doc_mut(app, doc_key) {
                state.schema_errors.clear();
                state.error_fields.clear();
                state.error_layouts.clear();
                state.error_groups.clear();
            }
            clear_schema_problems(app, ui, table);
        }
    }
}

fn record_error_marker(state: &mut SchemaDoc, error: &SchemaError) {
    let path = &error.path;
    if let Some(rest) = path.strip_prefix("fields.") {
        let field = rest.split(['.', '[']).next().unwrap_or(rest);
        if !field.is_empty() {
            state.error_fields.push(field.to_owned());
        }
    } else if let Some(rest) = path.strip_prefix("groups.") {
        let group = rest.split(['.', '[']).next().unwrap_or(rest);
        if !group.is_empty() {
            state.error_groups.push(group.to_owned());
        }
    } else if let Some(rest) = path.strip_prefix("layouts.") {
        let mut parts = rest.split('.');
        let format = parts.next().unwrap_or_default();
        if let Some(items) = rest.split_once(".items") {
            let _ = items;
        }
        if let Some(index) = rest
            .split("items[")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .and_then(|number| number.parse::<usize>().ok())
        {
            state.error_layouts.push((format.to_owned(), vec![index]));
        } else {
            state.error_layouts.push((format.to_owned(), Vec::new()));
        }
    }
}

// ---------------------------------------------------------------------------
// Fields tab edits
// ---------------------------------------------------------------------------

fn field_detail_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    key: SchemaDetailKey,
    text: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(path) = schema_doc_mut(app, doc_key).and_then(|state| state.selected_field.clone())
    else {
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let result: Result<Result<SchemaCommand, SchemaEditError>, String> = match key {
        SchemaDetailKey::Applies => {
            let Some(schema) = open.project.schema(&table) else {
                return;
            };
            parse_condition(schema, &open.project, text).map(|condition| {
                SchemaCommand::set_applies(&open.project, &table, path.clone(), condition)
            })
        }
        SchemaDetailKey::Default => {
            let Some(field) = open
                .project
                .schema(&table)
                .and_then(|schema| locate_field(&schema.fields, path.segments()))
                .cloned()
            else {
                return;
            };
            parse_default(&field, text).map(|default| {
                SchemaCommand::set_default(&open.project, &table, path.clone(), default)
            })
        }
        SchemaDetailKey::Order => match parse_optional_i64(text) {
            Ok(order) => {
                let patch = eostudio_core::schema_edit::HintPatch {
                    order: Some(order),
                    ..Default::default()
                };
                Ok(SchemaCommand::set_hints(
                    &open.project,
                    &table,
                    path.clone(),
                    patch,
                ))
            }
            Err(error) => Err(error),
        },
        _ => {
            let mut patch = eostudio_core::schema_edit::HintPatch::default();
            let value = if text.trim().is_empty() {
                None
            } else {
                Some(text.to_owned())
            };
            match key {
                SchemaDetailKey::Help => patch.help = Some(value),
                SchemaDetailKey::Unit => patch.unit = Some(value),
                SchemaDetailKey::ShortLabel => patch.short_label = Some(value),
                SchemaDetailKey::Columns => patch.columns = Some(split_list(text)),
                SchemaDetailKey::Tab => patch.tab = Some(value),
                SchemaDetailKey::Labels => patch.labels = Some(split_list(text)),
                SchemaDetailKey::Applies | SchemaDetailKey::Default | SchemaDetailKey::Order => {
                    unreachable!()
                }
            }
            Ok(SchemaCommand::set_hints(
                &open.project,
                &table,
                path.clone(),
                patch,
            ))
        }
    };
    match result {
        Ok(Ok(command)) => {
            let coalesce = if let Some(index) = document_index(app, doc_key) {
                let document = &mut app.documents[index];
                let continues = document.text_edit_continues_next(text);
                if !continues {
                    app.project_undo.seal();
                }
                true
            } else {
                false
            };
            run_command_coalesced(
                app,
                ui,
                doc_key,
                &table,
                command,
                "edit field hints",
                coalesce,
                |_| {},
            );
        }
        Ok(Err(error)) => {
            if let Some(index) = document_index(app, doc_key) {
                app.documents[index].reset_text_edit();
            }
            status::set_message(ui, app.status, format!("Invalid value: {error}"));
            refresh_schema_doc(app, ui, doc_key);
        }
        Err(error) => {
            if let Some(index) = document_index(app, doc_key) {
                app.documents[index].reset_text_edit();
            }
            let prefix = if key == SchemaDetailKey::Applies {
                "Invalid condition"
            } else {
                "Invalid value"
            };
            status::set_message(ui, app.status, format!("{prefix}: {error}"));
            refresh_schema_doc(app, ui, doc_key);
        }
    }
}

fn description_edit(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, text: &str) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let current = open
        .project
        .schema(&table)
        .and_then(|schema| schema.description.clone());
    let description = if text.trim().is_empty() {
        None
    } else {
        Some(text.trim().to_owned())
    };
    let coalesce = if let Some(index) = document_index(app, doc_key) {
        let document = &mut app.documents[index];
        let continues = document.text_edit_continues_next(text);
        if !continues {
            app.project_undo.seal();
        }
        true
    } else {
        false
    };
    if current == description {
        return;
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_description(project, table, description.clone())
    });
    match command {
        Ok(command) => {
            run_command_coalesced(
                app,
                ui,
                doc_key,
                &table,
                command,
                "edit schema description",
                coalesce,
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

#[derive(Debug, Clone, Copy)]
enum MetadataField {
    Label,
    Singular,
}

fn metadata_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    field: MetadataField,
    text: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(schema) = open.project.schema(&table) else {
        return;
    };
    let value = if text.trim().is_empty() {
        None
    } else {
        Some(text.trim().to_owned())
    };
    let current = match field {
        MetadataField::Label => schema.label.clone(),
        MetadataField::Singular => schema.singular.clone(),
    };
    if current == value {
        return;
    }
    let coalesce = if let Some(index) = document_index(app, doc_key) {
        let document = &mut app.documents[index];
        let continues = document.text_edit_continues_next(text);
        if !continues {
            app.project_undo.seal();
        }
        true
    } else {
        false
    };
    let command = with_project_command(app, &table, |project, table| match field {
        MetadataField::Label => SchemaCommand::set_label(project, table, value.clone()),
        MetadataField::Singular => SchemaCommand::set_singular(project, table, value.clone()),
    });
    let label = match field {
        MetadataField::Label => "edit record type name",
        MetadataField::Singular => "edit record name",
    };
    match command {
        Ok(command) => {
            run_command_coalesced(app, ui, doc_key, &table, command, label, coalesce, |_| {});
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn icon_edit(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, row: usize) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(schema) = open.project.schema(&table) else {
        return;
    };
    let icon_names = document_index(app, doc_key)
        .and_then(|index| app.documents[index].schema_doc.as_ref())
        .map(|state| state.icon_names.clone())
        .unwrap_or_else(crate::dialogs::record_type::icons_for_combo);
    let value = if row == 0 {
        None
    } else {
        icon_names.get(row - 1).map(|name| (*name).to_owned())
    };
    if schema.icon == value {
        return;
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_icon(project, table, value.clone())
    });
    match command {
        Ok(command) => {
            run_command_coalesced(
                app,
                ui,
                doc_key,
                &table,
                command,
                "edit record type icon",
                false,
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn layout_builds_toggle(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    toggled: BuildKind,
    on: bool,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(schema) = open.project.schema(&table) else {
        return;
    };
    let Some(state) =
        document_index(app, doc_key).and_then(|index| app.documents[index].schema_doc.as_ref())
    else {
        return;
    };
    let Some(format) = state.selected_layout_name().map(str::to_owned) else {
        return;
    };
    let Some(layout) = schema.layout(format.as_str()) else {
        return;
    };
    let current_builds = eostudio_core::schema::resolved_builds(schema, &format, layout);
    let builds: Vec<BuildKind> = BuildKind::ALL
        .iter()
        .copied()
        .filter(|build| {
            if *build == toggled {
                on
            } else {
                current_builds.contains(build)
            }
        })
        .collect();
    if builds.is_empty() {
        status::set_message(ui, app.status, "Choose at least one build.");
        refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let entry = eostudio_core::schema::file_entry_for_layout(schema, &format, layout);
    let settings = LayoutFileSettings {
        file: layout
            .file
            .clone()
            .or_else(|| entry.as_ref().map(|entry| entry.file.clone())),
        split: layout
            .split
            .or_else(|| entry.as_ref().and_then(|entry| entry.split)),
        builds: Some(builds),
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_layout_file_settings(project, table, format.clone(), settings.clone())
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "edit file builds",
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

#[derive(Debug, Clone, Copy)]
enum LayoutSetting {
    File,
    Split,
}

fn layout_settings_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    setting: LayoutSetting,
    text: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(schema) = open.project.schema(&table) else {
        return;
    };
    let Some(state) =
        document_index(app, doc_key).and_then(|index| app.documents[index].schema_doc.as_ref())
    else {
        return;
    };
    let Some(format) = state.selected_layout_name().map(str::to_owned) else {
        return;
    };
    let Some(layout) = schema.layout(format.as_str()) else {
        return;
    };
    let entry = eostudio_core::schema::file_entry_for_layout(schema, &format, layout);
    let current_file = layout
        .file
        .clone()
        .or_else(|| entry.as_ref().map(|entry| entry.file.clone()));
    let current_split = layout
        .split
        .or_else(|| entry.as_ref().and_then(|entry| entry.split));
    let current_builds = eostudio_core::schema::resolved_builds(schema, &format, layout);
    let mut settings = LayoutFileSettings {
        file: current_file,
        split: current_split,
        builds: Some(current_builds),
    };
    match setting {
        LayoutSetting::File => {
            let file = text.trim();
            settings.file = if file.is_empty() {
                None
            } else {
                Some(file.to_owned())
            };
        }
        LayoutSetting::Split => {
            let split = text.trim();
            if split.is_empty() {
                settings.split = None;
            } else {
                match split.parse::<u32>() {
                    Ok(value) if value > 0 => settings.split = Some(value),
                    _ => {
                        status::set_message(
                            ui,
                            app.status,
                            "Enter a number of records from 1, or leave it empty.",
                        );
                        return;
                    }
                }
            }
        }
    }
    let coalesce = if let Some(index) = document_index(app, doc_key) {
        let document = &mut app.documents[index];
        let continues = document.text_edit_continues_next(text);
        if !continues {
            app.project_undo.seal();
        }
        true
    } else {
        false
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_layout_file_settings(project, table, format.clone(), settings.clone())
    });
    let label = match setting {
        LayoutSetting::File => "edit file name",
        LayoutSetting::Split => "edit split size",
    };
    match command {
        Ok(command) => {
            run_command_coalesced(app, ui, doc_key, &table, command, label, coalesce, |_| {});
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn schema_table(doc_key: &DocKey) -> Option<String> {
    match doc_key {
        DocKey::Schema(table) => Some(table.clone()),
        _ => None,
    }
}

fn with_project_command(
    app: &App,
    table: &str,
    build: impl FnOnce(&Project, &str) -> Result<SchemaCommand, SchemaEditError>,
) -> Result<SchemaCommand, String> {
    let Some(open) = app.open.as_ref() else {
        return Err("No project open".to_owned());
    };
    build(&open.project, table).map_err(|error| error.to_string())
}

fn clear_field_cell_error(state: &mut SchemaDoc, path: &SchemaFieldPath, col: usize) {
    state
        .field_cell_errors
        .retain(|error| !(error.path == *path && error.col == col));
}

fn keep_field_cell_error(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    path: &SchemaFieldPath,
    col: usize,
    text: &str,
    reason: &str,
) {
    if let Some(state) = schema_doc_mut(app, doc_key) {
        clear_field_cell_error(state, path, col);
        state.field_cell_errors.push(FieldCellError {
            path: path.clone(),
            col,
            text: text.to_owned(),
            reason: reason.to_owned(),
        });
    }
    status::set_message(ui, app.status, reason);
    refresh_schema_doc(app, ui, doc_key);
}

fn field_cell_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    row: usize,
    col: usize,
    text: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((schema, project)) = app.open.as_ref().and_then(|open| {
        open.project
            .schema(&table)
            .cloned()
            .map(|schema| (schema, open.project.clone()))
    }) else {
        return;
    };
    let (path, field) = {
        let Some(meta) =
            schema_doc_mut(app, doc_key).and_then(|state| state.field_rows.get(row).cloned())
        else {
            return;
        };
        let Some(field) = locate_field(&schema.fields, meta.path.segments()) else {
            return;
        };
        (meta.path, field.clone())
    };
    let mut pending_error: Option<String> = None;
    let command = match col {
        FIELD_COL_NAME => {
            let new_name = text.trim();
            if new_name.is_empty() {
                keep_field_cell_error(
                    app,
                    ui,
                    doc_key,
                    &path,
                    col,
                    text,
                    "Field name cannot be empty",
                );
                return;
            }
            if new_name == field.name {
                if let Some(state) = schema_doc_mut(app, doc_key) {
                    clear_field_cell_error(state, &path, col);
                }
                return;
            }
            with_project_command(app, &table, |project, table| {
                SchemaCommand::rename_field(project, table, path.clone(), new_name)
            })
        }
        FIELD_COL_TYPE => match parse_type_change(&schema, &field, text) {
            Ok(new_type) => with_project_command(app, &table, |project, table| {
                SchemaCommand::change_type(project, table, path.clone(), new_type.clone(), None)
            }),
            Err(error) => {
                keep_field_cell_error(
                    app,
                    ui,
                    doc_key,
                    &path,
                    col,
                    text,
                    &format!("Invalid type: {error}"),
                );
                return;
            }
        },
        FIELD_COL_BOUNDS => {
            let FieldType::Int { min, max } = &field.ty else {
                keep_field_cell_error(
                    app,
                    ui,
                    doc_key,
                    &path,
                    col,
                    text,
                    "Only whole-number fields have bounds",
                );
                return;
            };
            let (new_min, new_max) = match parse_bounds(text) {
                Some(bounds) => bounds,
                None => {
                    keep_field_cell_error(
                        app,
                        ui,
                        doc_key,
                        &path,
                        col,
                        text,
                        &format!(
                            "Bounds must look like {} (or 0..252)",
                            record_editor::format_range(0, 252)
                        ),
                    );
                    return;
                }
            };
            let _ = (min, max);
            with_project_command(app, &table, |project, table| {
                SchemaCommand::change_bounds(project, table, path.clone(), new_min, new_max)
            })
        }
        FIELD_COL_DEFAULT => match parse_default(&field, text) {
            Ok(default) => with_project_command(app, &table, |project, table| {
                SchemaCommand::set_default(project, table, path.clone(), default.clone())
            }),
            Err(error) => {
                keep_field_cell_error(
                    app,
                    ui,
                    doc_key,
                    &path,
                    col,
                    text,
                    &format!("Invalid default: {error}"),
                );
                return;
            }
        },
        FIELD_COL_RESERVED => {
            let reserved = parse_check(text);
            with_project_command(app, &table, |project, table| {
                SchemaCommand::set_field_reserved(project, table, path.clone(), reserved)
            })
        }
        FIELD_COL_LABEL | FIELD_COL_GROUP | FIELD_COL_WIDGET => {
            if col == FIELD_COL_GROUP {
                let options = field_group_options(&schema);
                let known = text.trim().is_empty()
                    || options.iter().any(|(value, label)| {
                        value.eq_ignore_ascii_case(text.trim())
                            || label.eq_ignore_ascii_case(text.trim())
                    });
                if !known {
                    keep_field_cell_error(
                        app,
                        ui,
                        doc_key,
                        &path,
                        col,
                        text,
                        "Choose a group from the list",
                    );
                    return;
                }
            }
            let value = if text.trim().is_empty() {
                None
            } else {
                Some(text.trim().to_owned())
            };
            let mut patch = eostudio_core::schema_edit::HintPatch::default();
            match col {
                FIELD_COL_LABEL => patch.label = Some(value),
                FIELD_COL_GROUP => patch.group = Some(value),
                FIELD_COL_WIDGET => patch.widget = Some(value),
                _ => {}
            }
            with_project_command(app, &table, |project, table| {
                SchemaCommand::set_hints(project, table, path.clone(), patch.clone())
            })
        }
        FIELD_COL_ROLES => match parse_roles(text) {
            Ok(roles) => with_project_command(app, &table, |project, table| {
                SchemaCommand::set_roles(project, table, path.clone(), roles.clone())
            }),
            Err(error) => {
                keep_field_cell_error(
                    app,
                    ui,
                    doc_key,
                    &path,
                    col,
                    text,
                    &format!("Invalid roles: {error}"),
                );
                return;
            }
        },
        FIELD_COL_REF => {
            let trimmed = text.trim();
            let result: Result<Option<FieldRef>, String> =
                if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("(none)") {
                    Ok(None)
                } else if trimmed.contains(':') && trimmed.contains('=') {
                    parse_ref(trimmed)
                } else {
                    let options = field_table_options(&project);
                    let mapped = options.iter().find(|(value, label)| {
                        !value.is_empty()
                            && (value.eq_ignore_ascii_case(trimmed)
                                || label.eq_ignore_ascii_case(trimmed)
                                || crate::display::table_title_in(Some(&project), value)
                                    .eq_ignore_ascii_case(trimmed))
                    });
                    match mapped {
                        Some((value, _)) => Ok(Some(FieldRef::Table(value.clone()))),
                        None => {
                            pending_error = Some(format!("No table named \"{trimmed}\" exists"));
                            Ok(Some(FieldRef::Table(trimmed.to_owned())))
                        }
                    }
                };
            match result {
                Ok(reference) => with_project_command(app, &table, |project, table| {
                    SchemaCommand::set_ref(project, table, path.clone(), reference.clone())
                }),
                Err(error) => {
                    keep_field_cell_error(
                        app,
                        ui,
                        doc_key,
                        &path,
                        col,
                        text,
                        &format!("Invalid reference: {error}"),
                    );
                    return;
                }
            }
        }
        FIELD_COL_TOOLTIP => {
            let flag = parse_check(text);
            let patch = eostudio_core::schema_edit::HintPatch {
                tooltip: Some(flag),
                ..Default::default()
            };
            with_project_command(app, &table, |project, table| {
                SchemaCommand::set_hints(project, table, path.clone(), patch.clone())
            })
        }
        FIELD_COL_STORED => {
            if path.segments().len() != 1 {
                keep_field_cell_error(
                    app,
                    ui,
                    doc_key,
                    &path,
                    col,
                    text,
                    "Only top-level fields can be stored from this cell",
                );
                return;
            }
            let options = field_store_options(&project, &schema);
            let mapped = options.iter().find(|(value, label)| {
                value.eq_ignore_ascii_case(text.trim()) || label.eq_ignore_ascii_case(text.trim())
            });
            let Some((value, _)) = mapped else {
                keep_field_cell_error(
                    app,
                    ui,
                    doc_key,
                    &path,
                    col,
                    text,
                    "Choose a file layout from the list",
                );
                return;
            };
            let format = (!value.is_empty()).then(|| value.clone());
            with_project_command(app, &table, |project, table| {
                SchemaCommand::set_field_layout(project, table, path.clone(), format.clone())
            })
        }
        _ => return,
    };
    let label = match col {
        FIELD_COL_NAME => "rename field",
        FIELD_COL_TYPE => "change field type",
        FIELD_COL_BOUNDS => "change field bounds",
        FIELD_COL_DEFAULT => "change field default",
        FIELD_COL_LABEL => "edit field label",
        FIELD_COL_GROUP => "edit field group",
        FIELD_COL_ROLES => "edit field roles",
        FIELD_COL_REF => "edit field reference",
        FIELD_COL_TOOLTIP => "edit field tooltip",
        FIELD_COL_WIDGET => "edit field widget",
        FIELD_COL_RESERVED => "edit field reserved",
        FIELD_COL_STORED => "store field in file",
        _ => "edit field",
    };
    match command {
        Ok(command) => {
            if let Some(reason) = pending_error
                && let Some(state) = schema_doc_mut(app, doc_key)
            {
                clear_field_cell_error(state, &path, col);
                state.field_cell_errors.push(FieldCellError {
                    path: path.clone(),
                    col,
                    text: text.to_owned(),
                    reason,
                });
            }
            let renamed = if col == FIELD_COL_NAME {
                let new_name = text.trim().to_owned();
                Some(new_name)
            } else {
                None
            };
            let error_path = path.clone();
            run_command(app, ui, doc_key, &table, command, label, move |state| {
                clear_field_cell_error(state, &error_path, col);
                if let Some(new_name) = renamed
                    && let Some(path) = state.selected_field.as_mut()
                    && let Some(last) = path.0.last_mut()
                {
                    *last = new_name;
                }
            });
        }
        Err(error) => {
            keep_field_cell_error(app, ui, doc_key, &path, col, text, &error);
        }
    }
}

fn parse_bound_number(text: &str) -> Option<i64> {
    text.trim().replace(',', "").parse().ok()
}

/// Accepts the displayed range (`0–64,008`), schema syntax (`0..64008`,
/// `0..=64008`) and a plain hyphen (`0-64008`) so users can edit a cell
/// without switching notation.
fn parse_bounds(text: &str) -> Option<(i64, i64)> {
    let trimmed = text.trim();
    let (min, max) = if let Some((min, max)) = trimmed.split_once('\u{2013}') {
        (min, max)
    } else if let Some((min, max)) = trimmed.split_once("..=") {
        (min, max)
    } else if let Some((min, max)) = trimmed.split_once("..") {
        (min, max)
    } else if trimmed.starts_with('-') {
        let (min, max) = trimmed.rsplit_once('-')?;
        (min, max)
    } else if let Some((min, max)) = trimmed.split_once('-') {
        (min, max)
    } else {
        return None;
    };
    Some((parse_bound_number(min)?, parse_bound_number(max)?))
}

fn add_field_type_from_value(schema: &Schema, value: &str) -> Result<FieldType, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(FieldType::Int {
            min: 0,
            max: eostudio_core::schema::EO_CHAR_MAX,
        });
    }
    if let Some(max) = whole_number_max_for(value) {
        return Ok(FieldType::Int { min: 0, max });
    }
    if value == "string" {
        return Ok(FieldType::String { max_length: 252 });
    }
    if value == "bool" {
        return Ok(FieldType::Bool);
    }
    if let Some(name) = value.strip_prefix("enum:") {
        if schema.enum_def(name).is_none() {
            return Err(format!("Unknown choice list `{name}`"));
        }
        return Ok(FieldType::Enum {
            name: name.to_owned(),
        });
    }
    Err(format!("Unknown field type `{value}`"))
}

const STORE_WARNING: &str = "Only a client and server that know this field can read the file.";

fn add_field_parent_options(schema: &Schema) -> Vec<(String, String)> {
    fn walk(
        fields: &[Field],
        prefix: &[String],
        labels: &[String],
        out: &mut Vec<(String, String)>,
    ) {
        for field in fields {
            let mut path = prefix.to_vec();
            path.push(field.name.clone());
            let label = field
                .hints
                .label
                .clone()
                .filter(|label| !label.trim().is_empty())
                .unwrap_or_else(|| record_editor::humanize_name(&field.name));
            let mut path_labels = labels.to_vec();
            path_labels.push(label);
            match &field.ty {
                FieldType::Struct(subfields) => {
                    walk(subfields, &path, &path_labels, out);
                }
                FieldType::List { item, .. } => {
                    out.push((path.join("."), path_labels.join(" / ")));
                    if let FieldType::Struct(subfields) = item.as_ref() {
                        walk(subfields, &path, &path_labels, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = vec![(String::new(), "The record itself".to_owned())];
    walk(&schema.fields, &[], &[], &mut out);
    out
}

fn selected_add_field_parent(schema: &Schema, selected: Option<&SchemaFieldPath>) -> String {
    let Some(selected) = selected else {
        return String::new();
    };
    let mut fields: &[Field] = &schema.fields;
    let mut prefix: Vec<String> = Vec::new();
    let mut list_parent = String::new();
    for segment in selected.segments() {
        let Some(field) = fields.iter().find(|field| field.name == *segment) else {
            break;
        };
        prefix.push(segment.clone());
        match &field.ty {
            FieldType::Struct(subfields) => fields = subfields,
            FieldType::List { item, .. } => {
                list_parent = prefix.join(".");
                if let FieldType::Struct(subfields) = item.as_ref() {
                    fields = subfields;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    list_parent
}

fn add_field_parent_path(dialog: &AddFieldDialog) -> Vec<String> {
    if dialog.parent_value.is_empty() {
        Vec::new()
    } else {
        dialog
            .parent_value
            .split('.')
            .filter(|segment| !segment.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

fn add_field_effective_type(dialog: &AddFieldDialog, schema: &Schema) -> Result<FieldType, String> {
    let Some(reference) = (!dialog.ref_value.is_empty()).then_some(dialog.ref_value.as_str())
    else {
        return add_field_type_from_value(schema, &dialog.type_value);
    };
    Ok(reference_field_type(schema, reference, &dialog.store_value))
}

/// Finds the largest int range another field in `schema` uses for a direct or
/// list-element reference to `table`. Nested list/struct fields are included.
fn reference_example_bounds(fields: &[Field], table: &str) -> Option<(i64, i64)> {
    fn visit(fields: &[Field], table: &str, best: &mut Option<(i64, i64)>) {
        let references = |reference: &Option<FieldRef>| matches!(reference, Some(FieldRef::Table(target)) if target == table);
        for field in fields {
            match &field.ty {
                FieldType::Int { min, max } if references(&field.reference) => {
                    let candidate = (*min, *max);
                    *best = Some(match *best {
                        Some(current) if current.1 >= candidate.1 => current,
                        _ => candidate,
                    });
                }
                FieldType::Struct(subfields) => visit(subfields, table, best),
                FieldType::List { item, .. } => {
                    if let FieldType::Int { min, max } = item.as_ref()
                        && references(&field.element_reference)
                    {
                        let candidate = (*min, *max);
                        *best = Some(match *best {
                            Some(current) if current.1 >= candidate.1 => current,
                            _ => candidate,
                        });
                    }
                    if let FieldType::Struct(subfields) = item.as_ref() {
                        visit(subfields, table, best);
                    }
                }
                _ => {}
            }
        }
    }
    let mut best = None;
    visit(fields, table, &mut best);
    best
}

/// A game file reference is a 16-bit Endless record number (0..64,008), as in
/// the preset layouts. Only a target with no example and no game-file layout
/// needs the full 32-bit int range.
fn reference_field_type(schema: &Schema, table: &str, layout: &str) -> FieldType {
    if let Some((min, max)) = reference_example_bounds(&schema.fields, table) {
        return FieldType::Int { min, max };
    }
    let max = if matches!(layout, "vanilla" | "deep" | "emf") {
        eostudio_core::schema::EO_SHORT_MAX
    } else {
        eostudio_core::schema::EO_INT_MAX
    };
    FieldType::Int { min: 0, max }
}

fn reference_type_option(schema: &Schema, table: &str, layout: &str) -> &'static str {
    let FieldType::Int { max, .. } = reference_field_type(schema, table, layout) else {
        return WHOLE_NUMBER_OPTIONS[3].0;
    };
    for (value, _) in WHOLE_NUMBER_OPTIONS {
        let option_max = match *value {
            "int:char" => eostudio_core::schema::EO_CHAR_MAX,
            "int:short" => eostudio_core::schema::EO_SHORT_MAX,
            "int:three" => eostudio_core::schema::EO_THREE_MAX,
            _ => eostudio_core::schema::EO_INT_MAX,
        };
        if max <= option_max {
            return value;
        }
    }
    WHOLE_NUMBER_OPTIONS[3].0
}

fn add_field_dialog_error(dialog: &AddFieldDialog, schema: &Schema) -> Option<String> {
    let label = dialog.label.trim();
    if label.is_empty() {
        return Some("Enter a label for the field.".to_owned());
    }
    let name = dialog.name.trim();
    if name.is_empty() {
        return Some("Enter a name for the field.".to_owned());
    }
    if !dialog
        .parent_options
        .iter()
        .any(|(value, _)| value == &dialog.parent_value)
    {
        return Some("Choose where to add the field.".to_owned());
    }
    let parent = add_field_parent_path(dialog);
    let layer_fields = dialog
        .layer
        .as_deref()
        .and_then(|key| schema.entity_layer(key))
        .map(|layer| layer.fields.as_slice());
    let scope_fields = if let Some(layer_fields) = layer_fields {
        if !parent.is_empty() {
            return Some("Choose where to add the field.".to_owned());
        }
        Some(layer_fields)
    } else if parent.is_empty() {
        Some(schema.fields.as_slice())
    } else {
        locate_field_list(&schema.fields, &parent).map(Vec::as_slice)
    };
    let Some(scope_fields) = scope_fields else {
        return Some("Choose where to add the field.".to_owned());
    };
    if scope_fields.iter().any(|field| field.name == name) {
        return Some(format!("A field named \"{name}\" already exists."));
    }
    if let Err(message) = add_field_effective_type(dialog, schema) {
        return Some(message);
    }
    None
}

fn refresh_add_field_dialog(ui: &mut Ui<Msg>, dialog: &AddFieldDialog, schema: &Schema) {
    let error = add_field_dialog_error(dialog, schema);
    let untouched_empty_label = !dialog.touched && dialog.label.trim().is_empty();
    ui[dialog.error].set_caption(if untouched_empty_label {
        String::new()
    } else {
        error.clone().unwrap_or_default()
    });
    ui[dialog.ok].set_enabled(error.is_none());
    let ref_chosen = !dialog.ref_value.is_empty();
    ui[dialog.type_combo].set_enabled(!ref_chosen);
    if let Some(index) = dialog
        .type_options
        .iter()
        .position(|(value, _)| value == &dialog.type_value)
    {
        ui[dialog.type_combo].set_selected(Some(index));
    }
    if let Some(index) = dialog
        .parent_options
        .iter()
        .position(|(value, _)| value == &dialog.parent_value)
    {
        ui[dialog.parent_combo].set_selected(Some(index));
    }
    if let Some(index) = dialog
        .ref_options
        .iter()
        .position(|(value, _)| value == &dialog.ref_value)
    {
        ui[dialog.ref_combo].set_selected(Some(index));
    }
    if let Some(index) = dialog
        .group_options
        .iter()
        .position(|(value, _)| value == &dialog.group_value)
    {
        ui[dialog.group_combo].set_selected(Some(index));
    }
    if let Some(index) = dialog
        .store_options
        .iter()
        .position(|(value, _)| value == &dialog.store_value)
    {
        ui[dialog.store_combo].set_selected(Some(index));
    }
    if ui[dialog.store_warning].caption() != STORE_WARNING {
        ui[dialog.store_warning].set_caption(STORE_WARNING);
    }
    ui[dialog.store_warning].set_visible(!dialog.store_value.is_empty());
}

fn open_add_field_dialog(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    open_add_field_dialog_for(app, ui, doc_key, None);
}

pub(crate) fn open_layer_add_field_dialog(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    layer_key: &str,
) {
    open_add_field_dialog_for(app, ui, doc_key, Some(layer_key.to_owned()));
}

fn open_add_field_dialog_for(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    layer: Option<String>,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((project, schema)) = app.open.as_ref().and_then(|open| {
        open.project
            .schema(&table)
            .cloned()
            .map(|schema| (open.project.clone(), schema))
    }) else {
        return;
    };
    let selected_path = app
        .documents
        .iter()
        .find(|document| &document.key == doc_key)
        .and_then(|document| document.schema_doc.as_ref())
        .and_then(|state| state.selected_field.clone());
    let type_options = field_type_options(&schema);
    let ref_options = field_table_options(&project);
    let group_options = field_group_options(&schema);
    let store_options = field_store_options(&project, &schema);
    let parent_options = if layer.is_some() {
        vec![(String::new(), "Top level".to_owned())]
    } else {
        add_field_parent_options(&schema)
    };
    let default_parent = if layer.is_some() {
        String::new()
    } else {
        selected_add_field_parent(&schema, selected_path.as_ref())
    };
    let default_type = WHOLE_NUMBER_OPTIONS[0].0.to_owned();
    let default_ref = String::new();
    let default_group = group_options
        .first()
        .map(|(value, _)| value.clone())
        .unwrap_or_else(|| "General".to_owned());
    let default_store = if layer.is_some() {
        eostudio_core::schema_edit::map_layout_format(&schema).unwrap_or_default()
    } else {
        String::new()
    };
    let width = 560;
    let height = 340;
    let doc_for_result = doc_key.clone();
    let warning_color = AppColors::from_scheme(ui.scheme()).warning;
    let mut form = ui
        .form()
        .caption("Add Field")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(move |result| {
            Msg::Schema(SchemaMsg::AddFieldResult {
                doc: doc_for_result.clone(),
                result,
            })
        });
    form.add(
        Label::new("Label:")
            .show_accel_char(false)
            .bounds(14, 19, 104, 14),
    );
    let label_edit = form.add(
        Edit::new("")
            .with_accessible_name("Label")
            .with_hint("Label shown in the record editor")
            .bounds(124, 12, width - 138, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::AddFieldOption {
                        doc: doc.clone(),
                        key: AddFieldOption::Label,
                        value: text,
                    })
                }
            }),
    );
    form.add(
        Label::new("Name:")
            .show_accel_char(false)
            .bounds(14, 53, 104, 14),
    );
    let name_edit = form.add(
        Edit::new("new_field")
            .with_accessible_name("Name")
            .with_hint("Field name used in schema files")
            .bounds(124, 46, width - 138, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::AddFieldOption {
                        doc: doc.clone(),
                        key: AddFieldOption::Name,
                        value: text,
                    })
                }
            }),
    );
    let mut make_combo = |caption: &str,
                          y: i32,
                          options: &[(String, String)],
                          selected: &str,
                          key: AddFieldOption|
     -> Handle<ComboBox<Msg>> {
        let labels: Vec<String> = options.iter().map(|(_, label)| label.clone()).collect();
        let selected_index = options
            .iter()
            .position(|(value, _)| value == selected)
            .unwrap_or(0);
        let values: Vec<String> = options.iter().map(|(value, _)| value.clone()).collect();
        form.add(
            Label::new(caption)
                .show_accel_char(false)
                .bounds(14, y + 3, 104, 14),
        );
        let doc = doc_key.clone();
        form.add(
            ComboBox::new()
                .with_accessible_name(caption.trim_end_matches(':'))
                .style(ComboStyle::DropDownList)
                .items(labels)
                .with_selected(selected_index)
                .bounds(124, y - 4, width - 138, 21)
                .on_change(move |row| {
                    Msg::Schema(SchemaMsg::AddFieldOption {
                        doc: doc.clone(),
                        key,
                        value: values.get(row.unwrap_or(0)).cloned().unwrap_or_default(),
                    })
                }),
        )
    };
    let parent_combo = make_combo(
        "Add to:",
        84,
        &parent_options,
        &default_parent,
        AddFieldOption::Parent,
    );
    let type_combo = make_combo(
        "Type:",
        118,
        &type_options,
        &default_type,
        AddFieldOption::Type,
    );
    let ref_combo = make_combo(
        "Refers to:",
        152,
        &ref_options,
        &default_ref,
        AddFieldOption::Ref,
    );
    let group_combo = make_combo(
        "Group:",
        186,
        &group_options,
        &default_group,
        AddFieldOption::Group,
    );
    let store_combo = make_combo(
        "Store in file:",
        220,
        &store_options,
        &default_store,
        AddFieldOption::Store,
    );
    let store_warning = form.add(
        Label::new(STORE_WARNING)
            .show_accel_char(false)
            .auto_size(false)
            .text_color(warning_color)
            .bounds(124, 243, width - 138, 16)
            .visible(false),
    );

    let error = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .text_color(ColorRole::ErrorText)
            .bounds(14, 264, width - 28, 32),
    );
    let ok = form.add(
        Button::new("&Add Field")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 14 - 92 - 8 - 78, height - 35, 92, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23),
    );
    form.ui().focus(label_edit);
    let dialog = AddFieldDialog {
        form: form.id(),
        label_edit,
        name_edit,
        parent_combo,
        type_combo,
        ref_combo,
        group_combo,
        store_combo,
        store_warning,
        ok,
        error,
        label: String::new(),
        name: "new_field".to_owned(),
        auto_name: true,
        touched: false,
        parent_value: default_parent,
        type_value: default_type,
        type_before_ref: None,
        ref_value: default_ref,
        group_value: default_group,
        store_value: default_store,
        parent_options,
        type_options,
        ref_options,
        group_options,
        store_options,
        layer,
    };
    refresh_add_field_dialog(ui, &dialog, &schema);
    if let Some(state) = schema_doc_mut(app, doc_key) {
        state.add_field_dialog = Some(dialog);
    }
}

fn add_field_option(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    key: AddFieldOption,
    value: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .cloned()
    else {
        return;
    };
    let Some(state) = schema_doc_mut(app, doc_key) else {
        return;
    };
    let Some(dialog) = state.add_field_dialog.as_mut() else {
        return;
    };
    match key {
        AddFieldOption::Label => {
            dialog.touched = true;
            dialog.label = value.to_owned();
            if dialog.auto_name {
                dialog.name = field_name_from_label(value);
                let name = dialog.name.clone();
                ui[dialog.name_edit].set_text(name);
            }
        }
        AddFieldOption::Name => {
            dialog.touched = true;
            dialog.name = value.to_owned();
            dialog.auto_name = dialog.name == field_name_from_label(&dialog.label);
        }
        AddFieldOption::Parent => dialog.parent_value = value.to_owned(),
        AddFieldOption::Type => {
            if dialog.ref_value.is_empty() {
                dialog.type_value = value.to_owned();
            }
        }
        AddFieldOption::Ref => {
            if dialog.ref_value != value {
                let was_empty = dialog.ref_value.is_empty();
                let now_empty = value.is_empty();
                dialog.ref_value = value.to_owned();
                if !now_empty {
                    if was_empty {
                        dialog.type_before_ref = Some(dialog.type_value.clone());
                    }
                } else if !was_empty && now_empty {
                    dialog.type_value = dialog
                        .type_before_ref
                        .take()
                        .unwrap_or_else(|| WHOLE_NUMBER_OPTIONS[0].0.to_owned());
                }
            }
        }
        AddFieldOption::Group => dialog.group_value = value.to_owned(),
        AddFieldOption::Store => dialog.store_value = value.to_owned(),
    }
    if !dialog.ref_value.is_empty() {
        dialog.type_value =
            reference_type_option(&schema, &dialog.ref_value, &dialog.store_value).to_owned();
    }
    if ui[dialog.label_edit].text() != dialog.label {
        ui[dialog.label_edit].set_text(dialog.label.clone());
    }
    if ui[dialog.name_edit].text() != dialog.name {
        ui[dialog.name_edit].set_text(dialog.name.clone());
    }
    refresh_add_field_dialog(ui, dialog, &schema);
}

fn finish_add_field_dialog(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, result: ModalResult) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(dialog) = schema_doc_mut(app, doc_key).and_then(|state| state.add_field_dialog.take())
    else {
        return;
    };
    if result != ModalResult::Ok {
        refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(schema) = project.schema(&table) else {
        return;
    };
    if let Some(error) = add_field_dialog_error(&dialog, schema) {
        status::set_message(ui, app.status, error);
        refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let ty = match add_field_effective_type(&dialog, schema) {
        Ok(ty) => ty,
        Err(error) => {
            status::set_message(ui, app.status, error);
            return;
        }
    };
    let name = dialog.name.trim().to_owned();
    let label = dialog.label.trim().to_owned();
    let reference =
        (!dialog.ref_value.is_empty()).then(|| FieldRef::Table(dialog.ref_value.clone()));
    let roles = if reference.is_some() {
        vec![Role::Ref]
    } else {
        Vec::new()
    };
    let group = (!dialog.group_value.trim().is_empty()).then(|| dialog.group_value.clone());
    let field = Field {
        name: name.clone(),
        ty,
        reserved: false,
        roles,
        reference,
        element_reference: None,
        hints: eostudio_core::schema::EditorHints {
            label: Some(if label.is_empty() {
                record_editor::humanize_name(&name)
            } else {
                label
            }),
            group,
            ..Default::default()
        },
        default: None,
        span: None,
    };
    let layout = (!dialog.store_value.is_empty()).then(|| dialog.store_value.clone());
    if let Some(layer_key) = &dialog.layer {
        let position = schema
            .entity_layer(layer_key)
            .map(|layer| layer.fields.len())
            .unwrap_or(0);
        let command = with_project_command(app, &table, |project, _table| {
            SchemaCommand::add_entity_field(
                project,
                layer_key,
                position,
                field.clone(),
                None,
                layout.clone(),
            )
        });
        match command {
            Ok(command) => {
                let new_path = SchemaFieldPath::new(&name);
                run_command(
                    app,
                    ui,
                    doc_key,
                    &table,
                    command,
                    "add field",
                    move |state| {
                        if let Some(layers) = state.layers.as_mut() {
                            layers.selected_field = Some(new_path);
                        }
                        state.selected_layout_item = None;
                    },
                );
                if let Some(layers) =
                    schema_doc_mut(app, doc_key).and_then(|state| state.layers.as_mut())
                {
                    layers.last_added_field = Some(name);
                }
                refresh_schema_doc(app, ui, doc_key);
            }
            Err(error) => status::set_message(ui, app.status, error),
        }
        return;
    }
    let parent = add_field_parent_path(&dialog);
    let position = if parent.is_empty() {
        schema.fields.len()
    } else {
        locate_field_list(&schema.fields, &parent)
            .map(Vec::len)
            .unwrap_or(0)
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::add_field_with_layout(
            project,
            table,
            parent.clone(),
            position,
            field.clone(),
            None,
            layout.clone(),
        )
    });
    match command {
        Ok(command) => {
            let mut path = parent.clone();
            path.push(name.clone());
            let new_path = SchemaFieldPath(path);
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "add field",
                move |state| {
                    state.selected_field = Some(new_path);
                    state.selected_layout_item = None;
                    state.selected_case = None;
                },
            );
            refresh_schema_doc(app, ui, doc_key);
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn add_field(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, name: Option<String>) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .cloned()
    else {
        return;
    };
    let selected_parent = {
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        state.selected_field.as_ref().and_then(|path| {
            let meta = state.field_rows.iter().find(|meta| &meta.path == path)?;
            let owns_children =
                locate_field(&schema.fields, path.segments()).is_some_and(|field| {
                    match &field.ty {
                        FieldType::Struct(_) => true,
                        FieldType::List { item, .. } => {
                            matches!(item.as_ref(), FieldType::Struct(_))
                        }
                        _ => false,
                    }
                });
            if owns_children {
                let len = locate_field_list(&schema.fields, path.segments())
                    .map(Vec::len)
                    .unwrap_or(0);
                Some((path.segments().to_vec(), len))
            } else {
                Some((meta.parent.clone(), meta.index + 1))
            }
        })
    };
    let (parent, position) = match selected_parent {
        Some((parent, position)) => {
            let len = if parent.is_empty() {
                schema.fields.len()
            } else {
                locate_field_list(&schema.fields, &parent)
                    .map(Vec::len)
                    .unwrap_or(0)
            };
            (parent, position.min(len))
        }
        None => (Vec::new(), schema.fields.len()),
    };
    let base_name = name
        .unwrap_or_else(|| "new_field".to_owned())
        .trim()
        .to_owned();
    if base_name.is_empty() {
        status::set_message(ui, app.status, "Field name cannot be empty");
        return;
    }
    let scope_fields = locate_field_list(&schema.fields, &parent)
        .cloned()
        .unwrap_or_default();
    let mut candidate = base_name.clone();
    let mut suffix = 2;
    while scope_fields.iter().any(|field| field.name == candidate) {
        candidate = format!("{base_name}_{suffix}");
        suffix += 1;
    }
    let field = Field {
        name: candidate.clone(),
        ty: FieldType::Int { min: 0, max: 252 },
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: eostudio_core::schema::EditorHints {
            label: Some(record_editor::humanize_name(&candidate)),
            ..Default::default()
        },
        default: None,
        span: None,
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::add_field(
            project,
            table,
            parent.clone(),
            position,
            field.clone(),
            None,
        )
    });
    let new_path = SchemaFieldPath::new(&candidate);
    let parent_for_path = parent.clone();
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "add field",
                move |state| {
                    let mut path = parent_for_path.clone();
                    path.push(candidate.clone());
                    state.selected_field = Some(SchemaFieldPath::new(path.join(".")));
                    state.selected_layout_item = None;
                    state.selected_case = None;
                },
            );
            let _ = new_path;
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn locate_field_list<'a>(fields: &'a [Field], parent: &[String]) -> Option<&'a Vec<Field>> {
    let owner = locate_field(fields, parent)?;
    match &owner.ty {
        FieldType::Struct(fields) => Some(fields),
        FieldType::List { item, .. } => match item.as_ref() {
            FieldType::Struct(fields) => Some(fields),
            _ => None,
        },
        _ => None,
    }
}

fn request_remove_field(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(schema) = project.schema(&table).cloned() else {
        return;
    };
    let Some(path) = schema_doc_mut(app, doc_key).and_then(|state| state.selected_field.clone())
    else {
        status::set_message(ui, app.status, "Select a field to remove");
        return;
    };
    if locate_field(&schema.fields, path.segments()).is_none() {
        return;
    }
    let count = count_records_with_field(&project, &table, path.segments());
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let command = match SchemaCommand::remove_field(&open.project, &table, path.clone()) {
        Ok(command) => command,
        Err(error) => {
            status::set_message(ui, app.status, format!("Cannot remove field: {error}"));
            return;
        }
    };
    let detail = if count == 0 {
        "No records currently store a value for this field. A backup entry is still kept in .eostudio/backup/ until the next commit.".to_owned()
    } else if count == 1 {
        "1 record would lose a stored value. A backup of the removed values is kept in .eostudio/backup/ until the next commit.".to_owned()
    } else {
        format!(
            "{count} records would lose a stored value. A backup of the removed values is kept in .eostudio/backup/ until the next commit."
        )
    };
    show_info_dialog(
        app,
        ui,
        doc_key,
        &format!("Remove field `{path}`"),
        &format!("Remove `{path}` from `schema/{table}.toml`?"),
        &detail,
        Vec::new(),
        Some("Remove"),
        Some(PendingEdit {
            command,
            label: "remove field",
        }),
    );
}

fn count_records_with_field(project: &Project, table: &str, path: &[String]) -> usize {
    let mut count = 0;
    if let Some(records) = project.tables.get(table) {
        for record in records.values() {
            if record_has_path(record, path) {
                count += 1;
            }
        }
    }
    if let Some(by_owner) = project.attached.get(table) {
        for records in by_owner.values() {
            for record in records {
                if record_has_path(record, path) {
                    count += 1;
                }
            }
        }
    }
    count
}

fn record_has_path(record: &Record, path: &[String]) -> bool {
    let Some((first, rest)) = path.split_first() else {
        return false;
    };
    let Some(value) = record.get(first) else {
        return false;
    };
    if rest.is_empty() {
        return true;
    }
    match value {
        Value::Struct(record) => record_has_path(record, rest),
        Value::List(values) => values.iter().any(|value| match value {
            Value::Struct(record) => record_has_path(record, rest),
            _ => false,
        }),
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Cases edits
// ---------------------------------------------------------------------------

fn case_cell_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    row: usize,
    col: usize,
    text: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .cloned()
    else {
        return;
    };
    let Some((path, mut cases)) = ({
        let Some(path) =
            schema_doc_mut(app, doc_key).and_then(|state| state.selected_field.clone())
        else {
            return;
        };
        let Some(field) = locate_field(&schema.fields, path.segments()) else {
            return;
        };
        Some((path, field.hints.cases.clone()))
    }) else {
        return;
    };
    let Some(case) = cases.get_mut(row) else {
        return;
    };
    let optional_text = |text: &str| {
        if text.trim().is_empty() {
            None
        } else {
            Some(text.to_owned())
        }
    };
    match col {
        CASE_COL_WHEN => {
            let Some(open) = app.open.as_ref() else {
                return;
            };
            let Some(schema) = open.project.schema(&table) else {
                return;
            };
            match parse_condition(schema, &open.project, text) {
                Ok(Some(when)) => case.when = when,
                Ok(None) => {
                    status::set_message(ui, app.status, "A case needs a `when` condition");
                    refresh_schema_doc(app, ui, doc_key);
                    return;
                }
                Err(error) => {
                    status::set_message(ui, app.status, format!("Invalid condition: {error}"));
                    refresh_schema_doc(app, ui, doc_key);
                    return;
                }
            }
        }
        CASE_COL_LABEL => case.label = optional_text(text),
        CASE_COL_HELP => case.help = optional_text(text),
        CASE_COL_UNIT => case.unit = optional_text(text),
        CASE_COL_REF => match parse_ref(text) {
            Ok(reference) => case.reference = reference,
            Err(error) => {
                status::set_message(ui, app.status, format!("Invalid reference: {error}"));
                refresh_schema_doc(app, ui, doc_key);
                return;
            }
        },
        CASE_COL_WIDGET => case.widget = optional_text(text),
        CASE_COL_LABELS => case.labels = split_list(text),
        CASE_COL_ROLES => match parse_roles(text) {
            Ok(roles) => {
                case.roles = if text.trim().is_empty() {
                    None
                } else {
                    Some(roles)
                };
            }
            Err(error) => {
                status::set_message(ui, app.status, format!("Invalid roles: {error}"));
                refresh_schema_doc(app, ui, doc_key);
                return;
            }
        },
        CASE_COL_MIN => match parse_optional_i64(text) {
            Ok(value) => case.min = value,
            Err(error) => {
                status::set_message(ui, app.status, format!("Invalid min: {error}"));
                refresh_schema_doc(app, ui, doc_key);
                return;
            }
        },
        CASE_COL_MAX => match parse_optional_i64(text) {
            Ok(value) => case.max = value,
            Err(error) => {
                status::set_message(ui, app.status, format!("Invalid max: {error}"));
                refresh_schema_doc(app, ui, doc_key);
                return;
            }
        },
        _ => return,
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_cases(project, table, path.clone(), cases.clone())
    });
    match command {
        Ok(command) => {
            run_command(app, ui, doc_key, &table, command, "edit case", |_| {});
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn parse_optional_i64(text: &str) -> Result<Option<i64>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    trimmed
        .parse::<i64>()
        .map(Some)
        .map_err(|_| format!("`{trimmed}` is not a whole number"))
}

fn add_case(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .cloned()
    else {
        return;
    };
    let Some(path) = schema_doc_mut(app, doc_key).and_then(|state| state.selected_field.clone())
    else {
        status::set_message(ui, app.status, "Select a field first");
        return;
    };
    let Some(field) = locate_field(&schema.fields, path.segments()).cloned() else {
        return;
    };
    let when = default_case_condition(&schema, &field);
    let Some(when) = when else {
        status::set_message(
            ui,
            app.status,
            "No enum or int field is available for a case condition",
        );
        return;
    };
    let mut cases = field.hints.cases.clone();
    cases.push(FieldCase {
        when,
        label: None,
        help: None,
        unit: None,
        reference: None,
        widget: None,
        labels: Vec::new(),
        lookup: None,
        roles: None,
        min: None,
        max: None,
        span: None,
    });
    let new_index = cases.len() - 1;
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_cases(project, table, path.clone(), cases.clone())
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "add case",
                move |state| {
                    state.selected_case = Some(new_index);
                },
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn default_case_condition(schema: &Schema, field: &Field) -> Option<Condition> {
    let mut candidates: Vec<&Field> = schema
        .fields
        .iter()
        .filter(|candidate| candidate.name != field.name)
        .collect();
    if let Some(candidate) = candidates
        .iter()
        .find(|candidate| matches!(candidate.ty, FieldType::Enum { .. }))
        && let FieldType::Enum { name } = &candidate.ty
        && let Some(def) = schema.enum_def(name)
        && let Some((label, _)) = def.values.first()
    {
        return Some(Condition {
            field: candidate.name.clone(),
            values: vec![ConditionValue::Label(label.clone())],
            flag: None,
        });
    }
    candidates.sort_by_key(|candidate| !matches!(candidate.ty, FieldType::Int { .. }));
    let candidate = candidates.into_iter().next()?;
    let FieldType::Int { min, .. } = &candidate.ty else {
        return None;
    };
    Some(Condition {
        field: candidate.name.clone(),
        values: vec![ConditionValue::Int(*min)],
        flag: None,
    })
}

fn remove_case(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .cloned()
    else {
        return;
    };
    let Some((path, mut cases, selected)) = ({
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        let Some(path) = state.selected_field.clone() else {
            return;
        };
        let Some(selected) = state.selected_case else {
            return;
        };
        let Some(field) = locate_field(&schema.fields, path.segments()) else {
            return;
        };
        Some((path, field.hints.cases.clone(), selected))
    }) else {
        return;
    };
    if selected >= cases.len() {
        return;
    }
    cases.remove(selected);
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_cases(project, table, path.clone(), cases.clone())
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "remove case",
                move |state| {
                    state.selected_case = None;
                },
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

// ---------------------------------------------------------------------------
// Groups edits
// ---------------------------------------------------------------------------

fn group_cell_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    row: usize,
    col: usize,
    text: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .cloned()
    else {
        return;
    };
    let Some((name, hints)) = ({
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        let Some(name) = state.group_names.get(row).cloned() else {
            return;
        };
        let hints = schema.group(&name).cloned().unwrap_or_default();
        Some((name, hints))
    }) else {
        return;
    };
    if col == GROUP_COL_NAME {
        let new = text.trim();
        if new.is_empty() || new == name {
            refresh_schema_doc(app, ui, doc_key);
            return;
        }
        let command = with_project_command(app, &table, |project, table| {
            SchemaCommand::rename_group(project, table, &name, new)
        });
        match command {
            Ok(command) => {
                run_command(app, ui, doc_key, &table, command, "rename group", |_| {});
            }
            Err(error) => status::set_message(ui, app.status, error),
        }
        return;
    }
    let mut updated = hints;
    let optional = |text: &str| {
        if text.trim().is_empty() {
            None
        } else {
            Some(text.to_owned())
        }
    };
    match col {
        GROUP_COL_HELP => updated.help = optional(text),
        GROUP_COL_APPLIES => {
            let Some(open) = app.open.as_ref() else {
                return;
            };
            let Some(schema) = open.project.schema(&table) else {
                return;
            };
            match parse_condition(schema, &open.project, text) {
                Ok(condition) => updated.applies = condition,
                Err(error) => {
                    status::set_message(ui, app.status, format!("Invalid condition: {error}"));
                    refresh_schema_doc(app, ui, doc_key);
                    return;
                }
            }
        }
        GROUP_COL_DETAIL_LABEL => updated.detail_label = optional(text),
        GROUP_COL_DETAIL_HELP => updated.detail_help = optional(text),
        _ => return,
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_group(project, table, &name, Some(updated.clone()))
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "edit group hints",
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn add_group(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let name = schema_doc_mut(app, doc_key)
        .map(|state| state.new_group.trim().to_owned())
        .unwrap_or_default();
    if name.is_empty() {
        status::set_message(ui, app.status, "Enter a group name first");
        return;
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_group(
            project,
            table,
            &name,
            Some(GroupHints {
                help: Some(String::new()),
                ..Default::default()
            }),
        )
    });
    match command {
        Ok(command) => {
            let selected = name.clone();
            run_command(app, ui, doc_key, &table, command, "add group", |_| {
                let _ = selected;
            });
            if let Some(state) = schema_doc_mut(app, doc_key) {
                state.new_group.clear();
                ui[state.new_group_edit].set_text("");
            }
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn remove_group(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let name = {
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        let row = ui[state.groups_grid]
            .caret()
            .map(|(row, _)| row)
            .or_else(|| (!state.group_names.is_empty()).then_some(0));
        let Some(row) = row else {
            return;
        };
        let Some(name) = state.group_names.get(row).cloned() else {
            return;
        };
        name
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_group(project, table, &name, None)
    });
    match command {
        Ok(command) => {
            run_command(app, ui, doc_key, &table, command, "remove group", |_| {});
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

// ---------------------------------------------------------------------------
// Enums edits
// ---------------------------------------------------------------------------

fn add_enum(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let name = schema_doc_mut(app, doc_key)
        .map(|state| state.enum_name_text.trim().to_owned())
        .unwrap_or_default();
    if name.is_empty() {
        status::set_message(ui, app.status, "Enter an enum name first");
        return;
    }
    let mut values = indexmap::IndexMap::new();
    values.insert("Default".to_owned(), 0);
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::add_enum(project, table, &name, values.clone())
    });
    match command {
        Ok(command) => {
            let added = name.clone();
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "add enum",
                move |state| {
                    if let Some(index) = state.enum_names.iter().position(|name| name == &added) {
                        state.selected_enum = index;
                    } else {
                        state.selected_enum = state.enum_names.len();
                    }
                    state.selected_enum_value = Some("Default".to_owned());
                },
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn rename_enum(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((old, new)) = schema_doc_mut(app, doc_key).and_then(|state| {
        let old = state.enum_names.get(state.selected_enum)?.clone();
        Some((old, state.enum_name_text.trim().to_owned()))
    }) else {
        return;
    };
    if new.is_empty() || new == old {
        refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::rename_enum(project, table, &old, &new)
    });
    match command {
        Ok(command) => {
            run_command(app, ui, doc_key, &table, command, "rename enum", |_| {});
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn request_remove_enum(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(name) = schema_doc_mut(app, doc_key)
        .and_then(|state| state.enum_names.get(state.selected_enum).cloned())
    else {
        return;
    };
    let users: Vec<EnumValueUser> = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .map(|schema| {
            collect_fields_with_enum(&schema.fields, &name)
                .into_iter()
                .map(|field| EnumValueUser {
                    table: table.clone(),
                    record: None,
                    field,
                })
                .collect()
        })
        .unwrap_or_default();
    if !users.is_empty() {
        let message = users
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        app.log_output(ui, format!("Cannot remove enum {name}: {message}"));
        show_users_dialog(
            app,
            ui,
            doc_key,
            &format!("Cannot remove enum {name}"),
            "This enum is still used by schema fields. Change those fields first.",
            &users,
            None,
        );
        return;
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::remove_enum(project, table, &name)
    });
    match command {
        Ok(command) => show_info_dialog(
            app,
            ui,
            doc_key,
            &format!("Remove enum `{name}`"),
            &format!("Remove enum `{name}`?"),
            "No schema field or record uses this enum.",
            Vec::new(),
            Some("Remove"),
            Some(PendingEdit {
                command,
                label: "remove enum",
            }),
        ),
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn enum_value_cell_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    row: usize,
    col: usize,
    text: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .cloned()
    else {
        return;
    };
    let Some((enum_name, label, value, flags)) = ({
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        let Some(enum_name) = state.enum_names.get(state.selected_enum).cloned() else {
            return;
        };
        let Some((label, value)) = state.enum_values.get(row).cloned() else {
            return;
        };
        let flags = schema
            .enum_def(&enum_name)
            .map(|def| def.flags.clone())
            .unwrap_or_default();
        Some((enum_name, label, value, flags))
    }) else {
        return;
    };
    if col == 0 {
        let new = text.trim();
        if new.is_empty() || new == label {
            refresh_schema_doc(app, ui, doc_key);
            return;
        }
        let command = with_project_command(app, &table, |project, table| {
            SchemaCommand::rename_enum_value(project, table, &enum_name, &label, new)
        });
        match command {
            Ok(command) => {
                run_command(
                    app,
                    ui,
                    doc_key,
                    &table,
                    command,
                    "rename enum value",
                    |_| {},
                );
            }
            Err(error) => status::set_message(ui, app.status, error),
        }
    } else if col == 1 {
        match text.trim().parse::<i64>() {
            Ok(new_value) => {
                let command = with_project_command(app, &table, |project, table| {
                    SchemaCommand::set_enum_value(project, table, &enum_name, &label, new_value)
                });
                match command {
                    Ok(command) => {
                        run_command(app, ui, doc_key, &table, command, "edit enum value", |_| {});
                    }
                    Err(error) => status::set_message(ui, app.status, error),
                }
            }
            Err(_) => {
                status::set_message(ui, app.status, "Enum value must be a whole number");
                refresh_schema_doc(app, ui, doc_key);
            }
        }
    } else if let Some(flag_name) = flags.keys().nth(col - 2) {
        let checked = parse_check(text);
        let mut labels = flags.get(flag_name).cloned().unwrap_or_default();
        if checked {
            if !labels.iter().any(|member| member == &label) {
                labels.push(label.clone());
            }
        } else {
            labels.retain(|member| member != &label);
        }
        let command = with_project_command(app, &table, |project, table| {
            SchemaCommand::set_enum_flag(
                project,
                table,
                &enum_name,
                flag_name,
                if labels.is_empty() {
                    None
                } else {
                    Some(labels.clone())
                },
            )
        });
        match command {
            Ok(command) => {
                run_command(
                    app,
                    ui,
                    doc_key,
                    &table,
                    command,
                    "toggle enum flag",
                    |_| {},
                );
            }
            Err(error) => status::set_message(ui, app.status, error),
        }
    }
    let _ = value;
}

fn add_enum_value(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((enum_name, label, value_text)) = ({
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        let Some(enum_name) = state.enum_names.get(state.selected_enum).cloned() else {
            return;
        };
        Some((
            enum_name,
            state.new_value_label.trim().to_owned(),
            state.new_value_id.trim().to_owned(),
        ))
    }) else {
        return;
    };
    if label.is_empty() {
        status::set_message(ui, app.status, "Enter a value name first");
        return;
    }
    let value = if value_text.is_empty() {
        app.open
            .as_ref()
            .and_then(|open| open.project.schema(&table))
            .and_then(|schema| schema.enum_def(&enum_name))
            .map(|def| def.values.values().max().copied().unwrap_or(-1) + 1)
            .unwrap_or(0)
    } else {
        match value_text.parse::<i64>() {
            Ok(value) => value,
            Err(_) => {
                status::set_message(ui, app.status, "Enum id must be a whole number");
                return;
            }
        }
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::add_enum_value(project, table, &enum_name, &label, value)
    });
    match command {
        Ok(command) => {
            run_command(app, ui, doc_key, &table, command, "add enum value", |_| {});
            if let Some(state) = schema_doc_mut(app, doc_key) {
                state.new_value_label.clear();
                state.new_value_id.clear();
                ui[state.new_value_label_edit].set_text("");
                ui[state.new_value_id_edit].set_text("");
            }
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn request_remove_enum_value(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((enum_name, label)) = ({
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        let Some(enum_name) = state.enum_names.get(state.selected_enum).cloned() else {
            return;
        };
        let Some(label) = state.selected_enum_value.clone() else {
            status::set_message(ui, app.status, "Select an enum value to remove");
            return;
        };
        Some((enum_name, label))
    }) else {
        return;
    };
    let users = app
        .open
        .as_ref()
        .map(|open| {
            open.project
                .schema(&table)
                .map(|schema| scan_enum_value_users(&open.project, schema, &enum_name, &label))
                .unwrap_or_default()
        })
        .unwrap_or_default();
    if !users.is_empty() {
        let message = users
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        app.log_output(ui, format!("Cannot remove {enum_name}.{label}: {message}"));
        show_users_dialog(
            app,
            ui,
            doc_key,
            &format!("Cannot remove {enum_name}.{label}"),
            "This enum value is still in use. Change these references first.",
            &users,
            None,
        );
        return;
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::remove_enum_value(project, table, &enum_name, &label)
    });
    match command {
        Ok(command) => show_info_dialog(
            app,
            ui,
            doc_key,
            &format!("Remove {enum_name}.{label}"),
            &format!("Remove enum value `{label}` from `{enum_name}`?"),
            "No record or schema rule uses this value. Flags and attributes for it are removed too.",
            Vec::new(),
            Some("Remove"),
            Some(PendingEdit {
                command,
                label: "remove enum value",
            }),
        ),
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn add_enum_flag(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((enum_name, flag)) = schema_doc_mut(app, doc_key).and_then(|state| {
        Some((
            state.enum_names.get(state.selected_enum)?.clone(),
            state.new_flag.trim().to_owned(),
        ))
    }) else {
        return;
    };
    if flag.is_empty() {
        status::set_message(ui, app.status, "Enter a flag name first");
        return;
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_enum_flag(project, table, &enum_name, &flag, Some(Vec::new()))
    });
    match command {
        Ok(command) => {
            run_command(app, ui, doc_key, &table, command, "add enum flag", |_| {});
            if let Some(state) = schema_doc_mut(app, doc_key) {
                state.new_flag.clear();
                state.selected_flag = Some(flag);
                ui[state.flag_edit].set_text("");
            }
            refresh_schema_doc(app, ui, doc_key);
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn remove_enum_flag(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((enum_name, flag)) = schema_doc_mut(app, doc_key).and_then(|state| {
        Some((
            state.enum_names.get(state.selected_enum)?.clone(),
            state.selected_flag.clone()?,
        ))
    }) else {
        status::set_message(ui, app.status, "Select a flag to remove");
        return;
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_enum_flag(project, table, &enum_name, &flag, None)
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "remove enum flag",
                |_| {},
            );
            if let Some(state) = schema_doc_mut(app, doc_key) {
                state.selected_flag = None;
            }
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn attr_cell_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    row: usize,
    col: usize,
    text: &str,
) {
    if col == 0 {
        refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((enum_name, label, attr)) = schema_doc_mut(app, doc_key).and_then(|state| {
        Some((
            state.enum_names.get(state.selected_enum)?.clone(),
            state.selected_enum_value.clone()?,
            state.attr_names.get(row)?.clone(),
        ))
    }) else {
        return;
    };
    let value = parse_attr_value(text);
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_enum_attr(
            project,
            table,
            &enum_name,
            &label,
            &attr,
            Some(value.clone()),
        )
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "edit enum attribute",
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn add_enum_attr(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((enum_name, label, attr, value)) = schema_doc_mut(app, doc_key).and_then(|state| {
        Some((
            state.enum_names.get(state.selected_enum)?.clone(),
            state.selected_enum_value.clone()?,
            state.new_attr_name.trim().to_owned(),
            state.new_attr_value.clone(),
        ))
    }) else {
        return;
    };
    if attr.is_empty() {
        status::set_message(ui, app.status, "Enter an attribute name first");
        return;
    }
    let value = if value.trim().is_empty() {
        EnumAttrValue::String(String::new())
    } else {
        parse_attr_value(&value)
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_enum_attr(
            project,
            table,
            &enum_name,
            &label,
            &attr,
            Some(value.clone()),
        )
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "add enum attribute",
                |_| {},
            );
            if let Some(state) = schema_doc_mut(app, doc_key) {
                state.new_attr_name.clear();
                state.new_attr_value.clear();
            }
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn remove_enum_attr(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((enum_name, label, attr)) = ({
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        let Some(row) = ui[state.attrs_grid].caret().map(|(row, _)| row) else {
            return;
        };
        let Some(enum_name) = state.enum_names.get(state.selected_enum).cloned() else {
            return;
        };
        let Some(label) = state.selected_enum_value.clone() else {
            return;
        };
        let Some(attr) = state.attr_names.get(row).cloned() else {
            return;
        };
        Some((enum_name, label, attr))
    }) else {
        return;
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_enum_attr(project, table, &enum_name, &label, &attr, None)
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "remove enum attribute",
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

// ---------------------------------------------------------------------------
// Layouts edits
// ---------------------------------------------------------------------------

fn parse_header_role(text: &str) -> Result<HeaderRole, String> {
    match text.trim().to_ascii_lowercase().replace(' ', "_").as_str() {
        "checksum" => Ok(HeaderRole::Checksum),
        "record_count" | "count" => Ok(HeaderRole::RecordCount),
        "version" => Ok(HeaderRole::Version),
        other => Err(format!(
            "Header role must be checksum, record count or version (got `{other}`)"
        )),
    }
}

pub(crate) fn header_role_plain(role: HeaderRole) -> &'static str {
    match role {
        HeaderRole::Checksum => "Checksum",
        HeaderRole::RecordCount => "Record count",
        HeaderRole::Version => "Version",
    }
}

fn layout_header_magic_edit(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, text: &str) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((format, current)) = ({
        let format = schema_doc_mut(app, doc_key)
            .and_then(|state| state.selected_layout_name().map(str::to_owned));
        format.and_then(|format| {
            let current = app
                .open
                .as_ref()?
                .project
                .schema(&table)?
                .layout(&format)?
                .header
                .magic
                .clone();
            Some((format, current))
        })
    }) else {
        return;
    };
    let magic = if text.trim().is_empty() {
        None
    } else {
        Some(text.trim().to_owned())
    };
    if magic == current {
        return;
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::set_layout_header_magic(project, table, &format, magic.clone())
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "edit layout header magic",
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn layout_header_add(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(format) = schema_doc_mut(app, doc_key)
        .and_then(|state| state.selected_layout_name().map(str::to_owned))
    else {
        return;
    };
    let Some(len) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .and_then(|schema| schema.layout(&format))
        .map(|layout| layout.header.items.len())
    else {
        return;
    };
    let index = schema_doc_mut(app, doc_key)
        .map(|state| {
            let fields = state.layout_header_field_count;
            ui[state.layout_header_grid]
                .caret()
                .map(|(row, _)| row.saturating_sub(fields) + 1)
                .unwrap_or(len)
                .min(len)
        })
        .unwrap_or(len);
    let item = HeaderItem {
        name: None,
        role: HeaderRole::Checksum,
        encoding: ScalarEncoding::Char,
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::insert_layout_header_item(project, table, &format, index, item.clone())
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "add layout header item",
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn layout_header_remove(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(format) = schema_doc_mut(app, doc_key)
        .and_then(|state| state.selected_layout_name().map(str::to_owned))
    else {
        return;
    };
    let Some((row, fields)) = schema_doc_mut(app, doc_key).and_then(|state| {
        let fields = state.layout_header_field_count;
        ui[state.layout_header_grid]
            .caret()
            .map(|(row, _)| (row, fields))
    }) else {
        status::set_message(ui, app.status, "Select a header item to remove");
        return;
    };
    if row < fields {
        status::set_message(ui, app.status, "Header fields are edited on the Fields tab");
        return;
    }
    let index = row - fields;
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::remove_layout_header_item(project, table, &format, index)
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "remove layout header item",
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn layout_header_cell_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    row: usize,
    col: usize,
    text: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(format) = schema_doc_mut(app, doc_key)
        .and_then(|state| state.selected_layout_name().map(str::to_owned))
    else {
        return;
    };
    let field_rows = schema_doc_mut(app, doc_key)
        .map(|state| state.layout_header_field_count)
        .unwrap_or(0);
    if row < field_rows {
        status::set_message(ui, app.status, "Header fields are edited on the Fields tab");
        refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let row = row - field_rows;
    let Some(mut item) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .and_then(|schema| schema.layout(&format))
        .and_then(|layout| layout.header.items.get(row))
        .cloned()
    else {
        return;
    };
    match col {
        0 => match parse_header_role(text) {
            Ok(role) => item.role = role,
            Err(error) => {
                status::set_message(ui, app.status, error);
                refresh_schema_doc(app, ui, doc_key);
                return;
            }
        },
        1 => match parse_scalar_encoding_text(text) {
            Some(encoding) => item.encoding = encoding,
            None => {
                status::set_message(
                    ui,
                    app.status,
                    "Choose one of the listed number widths or raw byte",
                );
                refresh_schema_doc(app, ui, doc_key);
                return;
            }
        },
        2 => {
            item.name = if text.trim().is_empty() {
                None
            } else {
                Some(text.trim().to_owned())
            };
        }
        _ => return,
    }
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::change_layout_header_item(project, table, &format, row, item.clone())
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "edit layout header item",
                |_| {},
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn layout_cell_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    row: usize,
    col: usize,
    text: &str,
) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .cloned()
    else {
        return;
    };
    let Some((format, meta, current)) = ({
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        let Some(format) = state.selected_layout_name().map(str::to_owned) else {
            return;
        };
        let Some(meta) = state.layout_rows.get(row).cloned() else {
            return;
        };
        let Some(item) = layout_item_at(
            schema
                .layout(&format)
                .map(|layout| layout.items.as_slice())
                .unwrap_or(&[]),
            &meta.path,
        ) else {
            return;
        };
        Some((format, meta, item.encoding.clone()))
    }) else {
        return;
    };
    match col {
        LAYOUT_COL_FIELD => {
            if meta.length.is_some() {
                refresh_schema_doc(app, ui, doc_key);
                return;
            }
            let field = {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            };
            if field == meta.field {
                refresh_schema_doc(app, ui, doc_key);
                return;
            }
            let command = with_project_command(app, &table, |project, table| {
                SchemaCommand::set_layout_item_field(
                    project,
                    table,
                    &format,
                    meta.path.clone(),
                    field.clone(),
                )
            });
            match command {
                Ok(command) => {
                    run_command(
                        app,
                        ui,
                        doc_key,
                        &table,
                        command,
                        "bind layout item field",
                        |_| {},
                    );
                }
                Err(error) => {
                    status::set_message(ui, app.status, error);
                    refresh_schema_doc(app, ui, doc_key);
                }
            }
        }
        LAYOUT_COL_RESERVED => {
            let Some(field_path) = meta.bound_field_path.clone() else {
                status::set_message(
                    ui,
                    app.status,
                    "An unbound item is already a reserved/raw item",
                );
                refresh_schema_doc(app, ui, doc_key);
                return;
            };
            let reserved = parse_check(text);
            let command = with_project_command(app, &table, |project, table| {
                SchemaCommand::set_field_reserved(project, table, field_path.clone(), reserved)
            });
            match command {
                Ok(command) => {
                    run_command(
                        app,
                        ui,
                        doc_key,
                        &table,
                        command,
                        "edit field reserved",
                        |_| {},
                    );
                }
                Err(error) => {
                    status::set_message(ui, app.status, error);
                    refresh_schema_doc(app, ui, doc_key);
                }
            }
        }
        LAYOUT_COL_ENCODING => {
            let encoding = match parse_encoding(&current, text) {
                Ok(encoding) => encoding,
                Err(error) => {
                    status::set_message(ui, app.status, format!("Invalid encoding: {error}"));
                    refresh_schema_doc(app, ui, doc_key);
                    return;
                }
            };
            let command = with_project_command(app, &table, |project, table| {
                SchemaCommand::change_layout_encoding(
                    project,
                    table,
                    &format,
                    meta.path.clone(),
                    encoding.clone(),
                )
            });
            match command {
                Ok(command) => {
                    run_command(
                        app,
                        ui,
                        doc_key,
                        &table,
                        command,
                        "change layout encoding",
                        |_| {},
                    );
                }
                Err(error) => status::set_message(ui, app.status, error),
            }
        }
        _ => refresh_schema_doc(app, ui, doc_key),
    }
}

fn layout_item_at<'a>(items: &'a [LayoutItem], path: &[usize]) -> Option<&'a LayoutItem> {
    let (first, rest) = path.split_first()?;
    let item = items.get(*first)?;
    if rest.is_empty() {
        return Some(item);
    }
    match &item.encoding {
        Encoding::Array { items, .. } | Encoding::Struct { items } => layout_item_at(items, rest),
        _ => None,
    }
}

fn layout_move(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, row: usize, delta: i32) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((format, meta)) = schema_doc_mut(app, doc_key).and_then(|state| {
        let format = state.selected_layout_name()?.to_owned();
        let meta = state.layout_rows.get(row)?.clone();
        Some((format, meta))
    }) else {
        return;
    };
    let to_i = meta.index as i32 + delta;
    if to_i < 0 {
        return;
    }
    let to = to_i as usize;
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::move_layout_item(
            project,
            table,
            &format,
            meta.parent.clone(),
            meta.index,
            to,
        )
    });
    match command {
        Ok(command) => {
            let mut new_path = meta.path.clone();
            if let Some(last) = new_path.last_mut() {
                *last = to;
            }
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "move layout item",
                move |state| {
                    state.selected_layout_item = Some(new_path.clone());
                    state.selected_field = None;
                },
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn layout_insert(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some(schema) = app
        .open
        .as_ref()
        .and_then(|open| open.project.schema(&table))
        .cloned()
    else {
        return;
    };
    let prepared = (|| -> Option<(String, Vec<usize>, usize, LayoutItem)> {
        let state = app
            .documents
            .iter()
            .find(|document| &document.key == doc_key)?
            .schema_doc
            .as_ref()?;
        let format = state.selected_layout_name()?.to_owned();
        let layout = schema.layout(&format)?;
        let (parent, index) = match &state.selected_layout_item {
            Some(path) if !path.is_empty() => {
                let parent = path[..path.len() - 1].to_vec();
                let last = *path.last().unwrap_or(&0);
                (parent, last)
            }
            _ => (Vec::new(), layout.items.len()),
        };
        let scope = if parent.is_empty() {
            layout.items.as_slice()
        } else {
            layout_items_at(&layout.items, &parent)?.as_slice()
        };
        let used: Vec<&str> = scope
            .iter()
            .filter_map(|item| item.field.as_deref())
            .collect();
        let field = schema
            .fields
            .iter()
            .find(|field| {
                !used.contains(&field.name.as_str()) && default_encoding_for_field(field).is_some()
            })
            .or_else(|| {
                schema
                    .fields
                    .iter()
                    .find(|field| default_encoding_for_field(field).is_some())
            })?;
        let encoding = default_encoding_for_field(field)?;
        Some((
            format,
            parent,
            index,
            LayoutItem {
                field: Some(field.name.clone()),
                encoding,
                span: None,
            },
        ))
    })();
    let Some((format, parent, index, item)) = prepared else {
        status::set_message(ui, app.status, "No unbound field is available to insert");
        return;
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::insert_layout_item(
            project,
            table,
            &format,
            parent.clone(),
            index,
            item.clone(),
        )
    });
    match command {
        Ok(command) => {
            let mut path = parent.clone();
            path.push(index);
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "insert layout item",
                move |state| {
                    state.selected_layout_item = Some(path.clone());
                    state.selected_field = None;
                },
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn layout_items_at<'a>(items: &'a [LayoutItem], path: &[usize]) -> Option<&'a Vec<LayoutItem>> {
    if path.is_empty() {
        return None;
    }
    let (last, rest) = path.split_last().unwrap();
    let owner = layout_item_at(items, rest)?;
    let _ = last;
    match &owner.encoding {
        Encoding::Array { items, .. } | Encoding::Struct { items } => Some(items),
        _ => None,
    }
}

fn default_encoding_for_field(field: &Field) -> Option<Encoding> {
    fn scalar_for(max: i64, enum_max: i64) -> Encoding {
        let max = max.max(enum_max);
        if max <= eostudio_core::schema::EO_CHAR_MAX {
            Encoding::Char
        } else if max <= eostudio_core::schema::EO_SHORT_MAX {
            Encoding::Short
        } else if max <= eostudio_core::schema::EO_THREE_MAX {
            Encoding::Three
        } else {
            Encoding::Int
        }
    }
    match &field.ty {
        FieldType::Int { max, .. } => Some(scalar_for(*max, 0)),
        FieldType::Bool => Some(Encoding::Byte),
        FieldType::Enum { .. } => Some(Encoding::Char),
        FieldType::String { max_length } => Some(Encoding::String {
            length: eostudio_core::schema::StringLength::Prefix(if *max_length <= 252 {
                eostudio_core::schema::LengthPrefix::Char
            } else {
                eostudio_core::schema::LengthPrefix::Short
            }),
        }),
        FieldType::List { .. } | FieldType::Struct(_) => None,
    }
}

fn layout_remove(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some(table) = schema_table(doc_key) else {
        return;
    };
    let Some((format, path)) = schema_doc_mut(app, doc_key).and_then(|state| {
        Some((
            state.selected_layout_name()?.to_owned(),
            state.selected_layout_item.clone()?,
        ))
    }) else {
        return;
    };
    let command = with_project_command(app, &table, |project, table| {
        SchemaCommand::remove_layout_item(project, table, &format, path.clone())
    });
    match command {
        Ok(command) => {
            run_command(
                app,
                ui,
                doc_key,
                &table,
                command,
                "remove layout item",
                |state| {
                    state.selected_layout_item = None;
                },
            );
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

// ---------------------------------------------------------------------------
// Schema errors in Problems
// ---------------------------------------------------------------------------

pub(crate) fn clear_schema_problems(app: &mut App, ui: &mut Ui<Msg>, table: &str) {
    let prefix = format!("schema/{table}.toml");
    app.problem_state.edit_all(|all| {
        all.retain(|problem| {
            !(problem.code == "schema-error"
                && matches!(&problem.location, Location::File { path } if path.starts_with(&prefix)))
        });
    });
    if let Some(open) = app.open.as_mut() {
        open.problems = app.problem_state.all().to_vec();
    }
    app.refresh_problems_ui(ui);
}

pub(crate) fn set_schema_problems(
    app: &mut App,
    ui: &mut Ui<Msg>,
    table: &str,
    errors: &[SchemaError],
) {
    let prefix = format!("schema/{table}.toml");
    let mut added = Vec::new();
    for error in errors {
        let location = match (error.line, error.column) {
            (Some(line), Some(column)) => format!("{}:{line}:{column}", error.file),
            (Some(line), None) => format!("{}:{line}", error.file),
            _ => error.file.clone(),
        };
        let message = if error.path.is_empty() {
            error.kind.to_string()
        } else {
            format!("{} (at {})", error.kind, error.path)
        };
        added.push(Problem {
            severity: Severity::Error,
            code: "schema-error",
            location: Location::File { path: location },
            message,
        });
    }
    app.problem_state.edit_all(|all| {
        all.retain(|problem| {
            !(problem.code == "schema-error"
                && matches!(&problem.location, Location::File { path } if path.starts_with(&prefix)))
        });
        all.extend(added);
    });
    if let Some(open) = app.open.as_mut() {
        open.problems = app.problem_state.all().to_vec();
    }
    app.refresh_problems_ui(ui);
}

// ---------------------------------------------------------------------------
// Dialogs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct DialogLink {
    table: Option<String>,
    key: Option<Key>,
    caption: String,
}

#[allow(clippy::too_many_arguments)]
fn show_info_dialog(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    title: &str,
    heading: &str,
    detail: &str,
    links: Vec<DialogLink>,
    confirm_caption: Option<&str>,
    pending: Option<PendingEdit>,
) {
    let width = 620;
    let scroll_height = if links.is_empty() {
        0
    } else {
        (links.len() as i32 * 24 + 8).clamp(48, 240)
    };
    let detail_height = if detail.is_empty() { 0 } else { 40 };
    let links_label_y = 58 + detail_height;
    let scroll_y = links_label_y + if links.is_empty() { 0 } else { 20 };
    let buttons_y = scroll_y + scroll_height + 12;
    let height = buttons_y + 23 + 12;
    let doc_clone = doc_key.clone();
    let mut form = ui
        .form()
        .caption(title)
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(move |result| {
            Msg::Schema(SchemaMsg::DialogResult {
                doc: doc_clone.clone(),
                result,
            })
        });
    form.add(
        Label::new(heading)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 12, width - 24, 32),
    );
    if !detail.is_empty() {
        form.add(
            Label::new(detail)
                .show_accel_char(false)
                .word_wrap(true)
                .bounds(12, 48, width - 24, 40),
        );
    }
    if !links.is_empty() {
        form.add(
            Label::new(format!("Users ({})", links.len()))
                .show_accel_char(false)
                .bounds(12, links_label_y, width - 24, 14),
        );
        let scroll = form.add(ScrollBox::new().bounds(12, scroll_y, width - 24, scroll_height));
        for (row, link) in links.iter().enumerate() {
            let image = link
                .table
                .as_deref()
                .map(table_icon)
                .unwrap_or_else(|| table_icon(""));
            form.add_to(
                scroll,
                LinkLabel::new(link.caption.clone())
                    .image(image)
                    .with_hint(link.caption.clone())
                    .enabled(link.table.is_some())
                    .bounds(4, 4 + row as i32 * 24, width - 44, 18)
                    .on_click(Msg::Schema(SchemaMsg::DialogLink {
                        doc: doc_key.clone(),
                        table: link.table.clone().unwrap_or_default(),
                        key: link
                            .key
                            .clone()
                            .unwrap_or_else(|| Key::new("missing").expect("static key")),
                    })),
            );
        }
    }
    if let Some(caption) = confirm_caption {
        form.add(
            Button::new(caption)
                .default(true)
                .modal_result(ModalResult::Ok)
                .bounds(width - 12 - 90 - 8 - 78, buttons_y, 90, 23),
        );
        form.add(
            Button::new("Cancel")
                .cancel(true)
                .modal_result(ModalResult::Cancel)
                .bounds(width - 12 - 78, buttons_y, 78, 23),
        );
    } else {
        form.add(
            Button::new("Close")
                .default(true)
                .cancel(true)
                .modal_result(ModalResult::Ok)
                .bounds(width - 12 - 78, buttons_y, 78, 23),
        );
    }
    let form_id = form.id();
    if let Some(state) = schema_doc_mut(app, doc_key) {
        state.dialog_form = Some(form_id);
        state.pending = pending;
    }
}

fn show_failure_dialog(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    _table: &str,
    failures: &[SchemaValueFailure],
) {
    let links: Vec<DialogLink> = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        failures
            .iter()
            .map(|failure| {
                let name =
                    crate::tooltips::display_name(&open.project, &failure.table, &failure.record);
                DialogLink {
                    table: Some(failure.table.clone()),
                    key: Some(failure.record.clone()),
                    caption: format!(
                        "{} ({}/{}): `{}` = {} — {}",
                        name,
                        failure.table,
                        failure.record,
                        failure.field,
                        value_display(&failure.value),
                        failure.message
                    ),
                }
            })
            .collect()
    };
    show_info_dialog(
        app,
        ui,
        doc_key,
        "Schema change refused",
        &format!(
            "The change was refused: {} record value(s) do not fit the new type or bounds.",
            failures.len()
        ),
        "Fix these records first (click a link to open one):",
        links,
        None,
        None,
    );
}

fn show_users_dialog(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    title: &str,
    heading: &str,
    users: &[EnumValueUser],
    pending: Option<PendingEdit>,
) {
    let links: Vec<DialogLink> = {
        let project = app.open.as_ref().map(|open| open.project.as_ref());
        users
            .iter()
            .map(|user| match (&user.record, project) {
                (Some(key), Some(project)) => {
                    let name = crate::tooltips::display_name(project, &user.table, key);
                    DialogLink {
                        table: Some(user.table.clone()),
                        key: Some(key.clone()),
                        caption: format!("{name} ({}/{}) — {}", user.table, key, user.field),
                    }
                }
                _ => DialogLink {
                    table: None,
                    key: None,
                    caption: format!("schema {} ({})", user.table, user.field),
                },
            })
            .collect()
    };
    show_info_dialog(app, ui, doc_key, title, heading, "", links, None, pending);
}

fn finish_dialog(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, result: ModalResult) {
    let Some((pending, table)) = ({
        let Some(state) = schema_doc_mut(app, doc_key) else {
            return;
        };
        state.dialog_form = None;
        let pending = state.pending.take();
        let table = state.table.clone();
        Some((pending, table))
    }) else {
        return;
    };
    if result != ModalResult::Ok {
        refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let Some(PendingEdit { command, label }) = pending else {
        refresh_schema_doc(app, ui, doc_key);
        return;
    };
    run_command(app, ui, doc_key, &table, command, label, |_| {});
}

// ---------------------------------------------------------------------------
// Enum value user scan
// ---------------------------------------------------------------------------

fn scan_enum_value_users(
    project: &Project,
    schema: &Schema,
    enum_name: &str,
    label: &str,
) -> Vec<EnumValueUser> {
    let mut users = Vec::new();
    let enum_field_names: Vec<String> = collect_fields_with_enum(&schema.fields, enum_name)
        .into_iter()
        .collect();
    let mut inspect = |key: &Key, record: &Record| {
        for field_path in &enum_field_names {
            let segments: Vec<&str> = field_path.split('.').collect();
            visit_enum_values(record, &segments, schema, enum_name, label, &mut |field| {
                users.push(EnumValueUser {
                    table: schema.table.clone(),
                    record: Some(key.clone()),
                    field: field.to_owned(),
                });
            });
        }
    };
    if let Some(records) = project.tables.get(&schema.table) {
        for (key, record) in records {
            inspect(key, record);
        }
    }
    if let Some(by_owner) = project.attached.get(&schema.table) {
        for (key, records) in by_owner {
            for record in records {
                inspect(key, record);
            }
        }
    }
    // Schema defaults, polymorphic ref maps and conditions.
    scan_schema_enum_uses(schema, &schema.fields, "", enum_name, label, &mut users);
    let top_enums: HashMap<String, String> = schema
        .fields
        .iter()
        .filter_map(|field| match &field.ty {
            FieldType::Enum { name } => Some((field.name.clone(), name.clone())),
            _ => None,
        })
        .collect();
    for (name, hints) in &schema.groups {
        if let Some(condition) = &hints.applies
            && condition.flag.is_none()
            && top_enums.get(&condition.field).map(String::as_str) == Some(enum_name)
            && condition
                .values
                .iter()
                .any(|value| matches!(value, ConditionValue::Label(text) if text == label))
        {
            users.push(EnumValueUser {
                table: schema.table.clone(),
                record: None,
                field: format!("groups.{name}.applies"),
            });
        }
    }
    users
}

fn collect_fields_with_enum(fields: &[Field], enum_name: &str) -> Vec<String> {
    let mut out = Vec::new();
    fn visit(fields: &[Field], prefix: &str, enum_name: &str, out: &mut Vec<String>) {
        for field in fields {
            let path = if prefix.is_empty() {
                field.name.clone()
            } else {
                format!("{prefix}.{}", field.name)
            };
            if matches!(&field.ty, FieldType::Enum { name } if name == enum_name) {
                out.push(path.clone());
            }
            match &field.ty {
                FieldType::Struct(subfields) => visit(subfields, &path, enum_name, out),
                FieldType::List { item, .. } => {
                    if let FieldType::Struct(subfields) = item.as_ref() {
                        visit(subfields, &path, enum_name, out);
                    }
                }
                _ => {}
            }
        }
    }
    visit(fields, "", enum_name, &mut out);
    out
}

fn visit_enum_values(
    record: &Record,
    segments: &[&str],
    schema: &Schema,
    enum_name: &str,
    label: &str,
    out: &mut impl FnMut(&str),
) {
    fn walk(
        record: &Record,
        segments: &[&str],
        path: &str,
        schema: &Schema,
        enum_name: &str,
        label: &str,
        out: &mut impl FnMut(&str),
    ) {
        let Some((first, rest)) = segments.split_first() else {
            return;
        };
        let Some(value) = record.get(*first) else {
            return;
        };
        let next_path = if path.is_empty() {
            (*first).to_owned()
        } else {
            format!("{path}.{first}")
        };
        if rest.is_empty() {
            let used = match value {
                Value::Enum(variant) => variant == label,
                Value::Int(number) => schema
                    .enum_def(enum_name)
                    .and_then(|def| def.variant(*number))
                    .is_some_and(|variant| variant == label),
                _ => false,
            };
            if used {
                out(&next_path);
            }
            return;
        }
        match value {
            Value::Struct(record) => {
                walk(record, rest, &next_path, schema, enum_name, label, out);
            }
            Value::List(items) => {
                for item in items {
                    if let Value::Struct(record) = item {
                        walk(record, rest, &next_path, schema, enum_name, label, out);
                    }
                }
            }
            _ => {}
        }
    }
    walk(record, segments, "", schema, enum_name, label, out);
}

fn scan_schema_enum_uses(
    schema: &Schema,
    fields: &[Field],
    prefix: &str,
    enum_name: &str,
    label: &str,
    out: &mut Vec<EnumValueUser>,
) {
    let scope_enums: HashMap<String, String> = fields
        .iter()
        .filter_map(|field| match &field.ty {
            FieldType::Enum { name } => Some((field.name.clone(), name.clone())),
            _ => None,
        })
        .collect();
    for field in fields {
        let path = if prefix.is_empty() {
            field.name.clone()
        } else {
            format!("{prefix}.{}", field.name)
        };
        if let Some(DefaultValue::Enum(value)) = &field.default
            && matches!(&field.ty, FieldType::Enum { name } if name == enum_name)
            && value == label
        {
            out.push(EnumValueUser {
                table: schema.table.clone(),
                record: None,
                field: format!("{path}.default"),
            });
        }
        if let Some(FieldRef::Polymorphic { by, map }) = &field.reference
            && scope_enums.get(by).map(String::as_str) == Some(enum_name)
            && map.contains_key(label)
        {
            out.push(EnumValueUser {
                table: schema.table.clone(),
                record: None,
                field: format!("{path}.ref.map.{label}"),
            });
        }
        let mut condition_uses = |condition: &Condition, suffix: &str| {
            if condition.flag.is_none()
                && scope_enums.get(&condition.field).map(String::as_str) == Some(enum_name)
                && condition
                    .values
                    .iter()
                    .any(|value| matches!(value, ConditionValue::Label(text) if text == label))
            {
                out.push(EnumValueUser {
                    table: schema.table.clone(),
                    record: None,
                    field: format!("{path}.{suffix}"),
                });
            }
        };
        if let Some(condition) = &field.hints.applies {
            condition_uses(condition, "applies");
        }
        for (index, case) in field.hints.cases.iter().enumerate() {
            condition_uses(&case.when, &format!("cases[{index}].when"));
        }
        match &field.ty {
            FieldType::Struct(subfields) => {
                scan_schema_enum_uses(schema, subfields, &path, enum_name, label, out);
            }
            FieldType::List { item, .. } => {
                if let FieldType::Struct(subfields) = item.as_ref() {
                    scan_schema_enum_uses(schema, subfields, &path, enum_name, label, out);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_use_the_shared_range_format_and_accept_both_notations() {
        let field = Field {
            name: "hp".to_owned(),
            ty: FieldType::Int {
                min: 0,
                max: 64_008,
            },
            reserved: false,
            roles: Vec::new(),
            reference: None,
            element_reference: None,
            hints: Default::default(),
            default: None,
            span: None,
        };
        assert_eq!(format_field_bounds(&field), "0\u{2013}64,008");
        let big = Field {
            name: "exp".to_owned(),
            ..field.clone()
        };
        let big = Field {
            ty: FieldType::Int {
                min: 0,
                max: 16_194_276,
            },
            ..big
        };
        assert_eq!(format_field_bounds(&big), "0\u{2013}16,194,276");
        for text in [
            "0\u{2013}64,008",
            "0..64008",
            "0..=64008",
            "0-64,008",
            " 0 \u{2013} 64,008 ",
        ] {
            assert_eq!(parse_bounds(text), Some((0, 64_008)), "{text:?}");
        }
        assert_eq!(parse_bounds("-10\u{2013}20"), Some((-10, 20)));
        assert_eq!(parse_bounds("not a range"), None);
    }
}
