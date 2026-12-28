//! Multi-record bulk editor: edit one shared schema-driven property across
//! several records of a table, with mixed-value indication, validation and a
//! single project-wide undo step.
//!
//! Supported schema fields are the top-level scalar types (`int`, `string`,
//! `bool`, `enum`) and plain (non-polymorphic) record references. Int fields
//! with the `checkbox` or `choice` hints use those controls. List/struct
//! fields, reserved/id fields and polymorphic references are not bulk-editable
//! and are noted at the bottom of the field list.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use bevel::{
    BorderStyle, Button, CheckBox, CheckState, ColorRole, Column, ComboBox, ComboStyle, Edit,
    FormId, GroupBox, Handle, Label, ListItem, ListView, Memo, ModalResult, PickList, PickRow,
    ScrollBars, ScrollBox, Ui,
};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldRef, FieldType, Role, Schema};

use crate::app::App;
use crate::display;
use crate::msg::{BulkMsg, BulkNumberOp, Msg};
use crate::shell::status;

const DIALOG_WIDTH: i32 = 920;
const DIALOG_HEIGHT: i32 = 620;
const ROW_HEIGHT: i32 = 26;
const LIST_COLUMN_WIDTH: i32 = 250;
const MIXED_TEXT: &str = "(multiple values)";

/// The pending user value for one bulk-edited field.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BulkDraft {
    Int {
        text: String,
        op: BulkNumberOp,
    },
    Str(String),
    Bool(bool),
    IntCheckbox(bool),
    /// Index into the field's choice labels.
    Choice(usize),
    /// Index into the field's enum variants.
    Enum(usize),
    /// `None` is the `(none)` reference value.
    Ref(Option<Key>),
}

#[derive(Debug, Clone)]
pub(crate) enum BulkWidget {
    Int {
        edit: Handle<Edit<Msg>>,
    },
    Str {
        edit: Handle<Edit<Msg>>,
    },
    Bool {
        check: Handle<CheckBox<Msg>>,
    },
    IntCheckbox {
        check: Handle<CheckBox<Msg>>,
    },
    Choice {
        combo: Handle<ComboBox<Msg>>,
        labels: Vec<String>,
        /// 1 while a leading "(multiple values)" placeholder row is shown.
        offset: Cell<usize>,
    },
    Enum {
        combo: Handle<ComboBox<Msg>>,
        variants: Vec<String>,
        labels: Vec<String>,
        /// 1 while a leading "(multiple values)" placeholder row is shown.
        offset: Cell<usize>,
    },
    Ref {
        value: Handle<Label>,
        button: Handle<Button<Msg>>,
        table: String,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct BulkFieldRow {
    pub(crate) path: FieldPath,
    pub(crate) field: Field,
    #[allow(dead_code)] // exposed to app tests and tooltips
    pub(crate) label: Handle<Label>,
    pub(crate) widget: BulkWidget,
    /// Mixed / applicability / changed hint beside the control.
    pub(crate) state: Handle<Label>,
    /// Inline validation message under the control.
    pub(crate) error: Handle<Label>,
    pub(crate) error_message: String,
    pub(crate) draft: Option<BulkDraft>,
}

struct RefSession {
    path: FieldPath,
    table: String,
    keys: Vec<Option<Key>>,
}

pub struct BulkEditDialog {
    pub form: FormId,
    pub table: String,
    pub schema: Schema,
    pub records: Vec<(Key, String)>,
    pub shown: Vec<usize>,
    pub selected: BTreeSet<usize>,
    pub filter_text: String,
    #[allow(dead_code)] // exposed to app tests
    pub filter: Handle<Edit<Msg>>,
    #[allow(dead_code)] // exposed to app tests
    pub type_filter: Handle<ComboBox<Msg>>,
    #[allow(dead_code)] // exposed to app tests
    pub level_filter: Handle<Edit<Msg>>,
    pub list: Handle<ListView<Msg>>,
    pub count_label: Handle<Label>,
    pub fields: Vec<BulkFieldRow>,
    pub message: Handle<Label>,
    pub preview: Handle<Memo<Msg>>,
    pub clear_button: Handle<Button<Msg>>,
    pub ok_button: Handle<Button<Msg>>,
    pub ref_pick: Handle<PickList<Msg>>,
    ref_session: Option<RefSession>,
    type_field: Option<(String, Vec<String>, Vec<String>)>,
    level_field: Option<String>,
    pub(crate) type_filter_value: Option<usize>,
    pub(crate) level_filter_text: String,
    pub(crate) number_ops: BTreeMap<FieldPath, Handle<ComboBox<Msg>>>,
    pub(crate) toggle_anchor: Option<usize>,
}

/// Field kinds the bulk editor can edit. Returns `None` for unsupported
/// fields (lists, structs, reserved/id fields and polymorphic references).
enum BulkKind {
    Int,
    Str,
    Bool,
    IntCheckbox,
    Choice(Vec<String>),
    Enum {
        variants: Vec<String>,
        labels: Vec<String>,
    },
    Ref(String),
}

fn bulk_kind(field: &Field, schema: &Schema) -> Option<BulkKind> {
    if field.reserved || field.role(&Role::Id) {
        return None;
    }
    if matches!(field.reference, Some(FieldRef::Polymorphic { .. })) {
        return None;
    }
    match &field.ty {
        FieldType::Int { .. } => {
            if let Some(FieldRef::Table(table)) = &field.reference {
                return Some(BulkKind::Ref(table.clone()));
            }
            if field.hints.widget.as_deref() == Some("checkbox") {
                return Some(BulkKind::IntCheckbox);
            }
            if field.hints.widget.as_deref() == Some("choice") && !field.hints.labels.is_empty() {
                return Some(BulkKind::Choice(field.hints.labels.clone()));
            }
            Some(BulkKind::Int)
        }
        FieldType::String { .. } => Some(BulkKind::Str),
        FieldType::Bool => Some(BulkKind::Bool),
        FieldType::Enum { name } => {
            let variants = display::enum_variants(schema, name);
            if variants.is_empty() {
                return None;
            }
            let labels = display::enum_display_labels(schema, name, &variants);
            Some(BulkKind::Enum { variants, labels })
        }
        FieldType::List { .. } | FieldType::Struct(_) => None,
    }
}

fn schema_has_unbulkable(schema: &Schema) -> bool {
    schema.fields.iter().any(|field| {
        !field.reserved && !field.role(&Role::Id) && bulk_kind(field, schema).is_none()
    })
}

fn ordered_fields(schema: &Schema) -> Vec<Field> {
    let mut fields: Vec<(usize, Field)> = schema.fields.iter().cloned().enumerate().collect();
    fields.sort_by_key(|(index, field)| (field.hints.order.unwrap_or(i64::MAX), *index));
    fields.into_iter().map(|(_, field)| field).collect()
}

fn field_help_text(field: &Field) -> String {
    let help = field.hints.help.clone().unwrap_or_default();
    let limit = match &field.ty {
        FieldType::Int { min, max } => Some(format!(
            "Range {}\u{2013}{}",
            crate::editor::record::format_range_bound(*min),
            crate::editor::record::format_range_bound(*max)
        )),
        FieldType::String { max_length } => Some(format!("Max length {max_length}")),
        _ => None,
    };
    match (help.is_empty(), limit) {
        (true, Some(limit)) => limit,
        (false, Some(limit)) => format!("{help}\n{limit}"),
        (false, None) => help,
        (true, None) => String::new(),
    }
}

pub(crate) fn show_bulk_edit_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    table: &str,
    project: &Project,
    initial_selection: &[Key],
    initial_filter: &str,
) -> Option<BulkEditDialog> {
    let schema = project.schema(table)?.clone();
    let title = format!("Edit Multiple {}", display::table_title(table));
    let mut records: Vec<(Key, String)> = project
        .tables
        .get(table)?
        .keys()
        .map(|key| (key.clone(), display::record_name(project, table, key)))
        .collect();
    records.sort_by(|left, right| {
        left.1
            .to_lowercase()
            .cmp(&right.1.to_lowercase())
            .then_with(|| left.0.as_str().cmp(right.0.as_str()))
    });
    let type_field = schema
        .fields
        .iter()
        .find(|field| {
            !field.reserved
                && field
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::ItemType | Role::NpcType))
        })
        .and_then(|field| {
            let FieldType::Enum { name } = &field.ty else {
                return None;
            };
            let variants = display::enum_variants(&schema, name);
            if variants.is_empty() {
                None
            } else {
                let labels = display::enum_display_labels(&schema, name, &variants);
                Some((field.name.clone(), variants, labels))
            }
        });
    let level_field = schema
        .fields
        .iter()
        .find(|field| {
            !field.reserved
                && matches!(field.ty, FieldType::Int { .. })
                && (field
                    .roles
                    .iter()
                    .any(|role| matches!(role, Role::LevelRequirement))
                    || field
                        .hints
                        .unit
                        .as_deref()
                        .is_some_and(|unit| unit.eq_ignore_ascii_case("level")))
        })
        .map(|field| field.name.clone());

    let mut form = ui
        .form()
        .caption(&title)
        .size(DIALOG_WIDTH, DIALOG_HEIGHT)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Bulk(BulkMsg::Result(result)));
    form.add(
        Label::new(
            "Choose the records to change, then edit only the fields you want to apply. \
             A field marked (multiple values) differs between the chosen records; leave it \
             alone to keep each value. All changes apply in one undo step.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(14, 8, DIALOG_WIDTH - 28, 32),
    );

    let left_group = form.add(GroupBox::new("Records").bounds(14, 44, 292, 460));
    let count_label = form.add_to(
        left_group,
        Label::new("0 of 0 selected")
            .show_accel_char(false)
            .bounds(12, 28, 268, 14),
    );
    let filter = form.add_to(
        left_group,
        Edit::new(initial_filter)
            .accessible_name("Filter records")
            .placeholder("Filter records\u{2026}")
            .max_length(252)
            .bounds(12, 46, 268, 21)
            .on_change(|text| Msg::Bulk(BulkMsg::Filter(text))),
    );
    form.add_to(
        left_group,
        Label::new("Type:")
            .show_accel_char(false)
            .bounds(12, 75, 34, 14),
    );
    let mut type_items = vec!["All Types".to_owned()];
    if let Some((_, _, labels)) = &type_field {
        type_items.extend(labels.iter().cloned());
    }
    let type_filter = form.add_to(
        left_group,
        ComboBox::new()
            .accessible_name("Filter by type")
            .style(ComboStyle::DropDownList)
            .items(type_items)
            .hint("Show only records of this type.")
            .bounds(48, 72, 232, 21)
            .on_change(|row| {
                Msg::Bulk(BulkMsg::TypeFilter(match row {
                    Some(0) | None => None,
                    Some(index) => Some(index - 1),
                }))
            }),
    );
    form.add_to(
        left_group,
        Label::new("Level:")
            .show_accel_char(false)
            .bounds(12, 101, 34, 14),
    );
    let level_filter = form.add_to(
        left_group,
        Edit::new("")
            .accessible_name("Filter by level")
            .placeholder("Any")
            .max_length(16)
            .hint("Show records at a level, for example 10 or 5-15.")
            .bounds(48, 98, 120, 21)
            .on_change(|text| Msg::Bulk(BulkMsg::LevelFilter(text))),
    );
    let list = form.add_to(
        left_group,
        ListView::new()
            .accessible_name("Records to edit")
            .row_select(true)
            .show_header(false)
            .column(Column::new("Record").width(LIST_COLUMN_WIDTH))
            .multi_select(false)
            .bounds(12, 126, 268, 282)
            .on_toggle(|row, checked| Msg::Bulk(BulkMsg::ToggleRow { row, checked }))
            .on_toggle_modifiers(|row, checked, modifiers| {
                if modifiers.shift {
                    Msg::Bulk(BulkMsg::ToggleRowShift { row, checked })
                } else {
                    Msg::Bulk(BulkMsg::ToggleRow { row, checked })
                }
            }),
    );
    let select_all = form.add_to(
        left_group,
        Button::new("Select &All")
            .hint("Check every record shown by the filter.")
            .bounds(12, 414, 88, 23)
            .on_click(Msg::Bulk(BulkMsg::SelectAll)),
    );
    let _ = select_all;
    form.add_to(
        left_group,
        Button::new("&Clear")
            .hint("Uncheck every record.")
            .bounds(106, 414, 68, 23)
            .on_click(Msg::Bulk(BulkMsg::ClearSelection)),
    );

    let right_group = form.add(GroupBox::new("Values to Apply").bounds(314, 44, 592, 460));
    let scroll = form.add_to(right_group, ScrollBox::new().bounds(12, 28, 568, 212));
    form.add_to(
        right_group,
        Label::new("Before / After:")
            .show_accel_char(false)
            .bounds(12, 246, 568, 14),
    );
    let preview = form.add_to(
        right_group,
        Memo::new("")
            .read_only(true)
            .word_wrap(false)
            .scroll_bars(ScrollBars::Vertical)
            .bounds(12, 262, 568, 178),
    );

    let message = form.add(
        Label::new("Choose one or more records on the left.")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 510, DIALOG_WIDTH - 28, 30),
    );
    let clear_button = form.add(
        Button::new("&Reset Fields")
            .hint("Discard every pending field change.")
            .enabled(false)
            .bounds(14, 550, 112, 23)
            .on_click(Msg::Bulk(BulkMsg::ClearEdits)),
    );
    let ok_button = form.add(
        Button::new("Apply &Changes")
            .default(true)
            .enabled(false)
            .bounds(DIALOG_WIDTH - 14 - 78 - 8 - 118, 550, 118, 23)
            .on_click(Msg::Bulk(BulkMsg::Apply)),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(DIALOG_WIDTH - 14 - 78, 550, 78, 23),
    );
    let ref_pick = form.add(
        PickList::new()
            .accessible_name("Choose a reference")
            .placeholder("Filter\u{2026}")
            .visible_rows(9)
            .width(380)
            .on_pick(|index| Msg::Bulk(BulkMsg::RefPicked(index)))
            .on_cancel(Msg::Bulk(BulkMsg::RefCancelled)),
    );
    form.ui()[type_filter].select(Some(0));
    if type_field.is_none() {
        form.ui()[type_filter].set_enabled(false);
    }
    if level_field.is_none() {
        form.ui()[level_filter].set_enabled(false);
    }
    let form_id = form.id();

    let mut dialog = BulkEditDialog {
        form: form_id,
        table: table.to_owned(),
        schema,
        records,
        shown: Vec::new(),
        selected: BTreeSet::new(),
        filter_text: initial_filter.to_owned(),
        filter,
        type_filter,
        level_filter,
        list,
        count_label,
        fields: Vec::new(),
        message,
        preview,
        clear_button,
        ok_button,
        ref_pick,
        ref_session: None,
        type_field,
        level_field,
        type_filter_value: None,
        level_filter_text: String::new(),
        number_ops: BTreeMap::new(),
        toggle_anchor: None,
    };

    let mut y = 6i32;
    for field in ordered_fields(&dialog.schema) {
        let Some(kind) = bulk_kind(&field, &dialog.schema) else {
            continue;
        };
        let path = FieldPath::new(field.name.clone());
        let full_label = display::field_label(&field);
        let caption = format!("{full_label}:");
        let help = field_help_text(&field);
        let label = ui.add(
            scroll,
            Label::new(caption)
                .hint(help.clone())
                .bounds(6, y + 3, 130, 14),
        );
        let widget = match kind {
            BulkKind::Int => {
                let edit = ui.add(
                    scroll,
                    Edit::new("")
                        .accessible_name(full_label.clone())
                        .hint(help.clone())
                        .bounds(142, y, 150, 21)
                        .on_change({
                            let path = path.clone();
                            move |text| {
                                Msg::Bulk(BulkMsg::IntText {
                                    path: path.clone(),
                                    text,
                                })
                            }
                        }),
                );
                let op_labels: Vec<String> = [
                    BulkNumberOp::Set,
                    BulkNumberOp::Add,
                    BulkNumberOp::Subtract,
                    BulkNumberOp::Percent,
                ]
                .into_iter()
                .map(|op| op.label().to_owned())
                .collect();
                let op = ui.add(
                    scroll,
                    ComboBox::new()
                        .accessible_name(format!("{full_label} operation"))
                        .style(ComboStyle::DropDownList)
                        .items(op_labels)
                        .hint("Set a value, or add, subtract or change by a percent within the field's limits.")
                        .bounds(298, y, 86, 21)
                        .on_change({
                            let path = path.clone();
                            move |row| {
                                Msg::Bulk(BulkMsg::IntOp {
                                    path: path.clone(),
                                    op: BulkNumberOp::from_index(row.unwrap_or(0)),
                                })
                            }
                        }),
                );
                ui[op].select(Some(0));
                dialog.number_ops.insert(path.clone(), op);
                BulkWidget::Int { edit }
            }
            BulkKind::Str => {
                let max_length = match field.ty {
                    FieldType::String { max_length } => max_length as usize,
                    _ => 0,
                };
                let edit = ui.add(
                    scroll,
                    Edit::new("")
                        .accessible_name(full_label.clone())
                        .hint(help.clone())
                        .max_length(max_length)
                        .bounds(142, y, 240, 21)
                        .on_change({
                            let path = path.clone();
                            move |text| {
                                Msg::Bulk(BulkMsg::StrText {
                                    path: path.clone(),
                                    text,
                                })
                            }
                        }),
                );
                BulkWidget::Str { edit }
            }
            BulkKind::Bool => {
                let check = ui.add(
                    scroll,
                    CheckBox::new("")
                        .accessible_name(full_label.clone())
                        .hint(help.clone())
                        .bounds(142, y + 2, 240, 17)
                        .on_change({
                            let path = path.clone();
                            move |value| {
                                Msg::Bulk(BulkMsg::Bool {
                                    path: path.clone(),
                                    value,
                                })
                            }
                        }),
                );
                BulkWidget::Bool { check }
            }
            BulkKind::IntCheckbox => {
                let check = ui.add(
                    scroll,
                    CheckBox::new("")
                        .accessible_name(full_label.clone())
                        .hint(help.clone())
                        .bounds(142, y + 2, 240, 17)
                        .on_state({
                            let path = path.clone();
                            move |state| {
                                Msg::Bulk(BulkMsg::IntCheckbox {
                                    path: path.clone(),
                                    value: state == CheckState::Checked,
                                })
                            }
                        }),
                );
                BulkWidget::IntCheckbox { check }
            }
            BulkKind::Choice(labels) => {
                let combo = ui.add(
                    scroll,
                    ComboBox::new()
                        .accessible_name(full_label.clone())
                        .style(ComboStyle::DropDownList)
                        .items(labels.clone())
                        .hint(help.clone())
                        .bounds(142, y, 240, 21)
                        .on_change({
                            let path = path.clone();
                            move |row| {
                                Msg::Bulk(BulkMsg::Choice {
                                    path: path.clone(),
                                    row,
                                })
                            }
                        }),
                );
                BulkWidget::Choice {
                    combo,
                    labels,
                    offset: Cell::new(0),
                }
            }
            BulkKind::Enum { variants, labels } => {
                let combo = ui.add(
                    scroll,
                    ComboBox::new()
                        .accessible_name(full_label.clone())
                        .style(ComboStyle::DropDownList)
                        .items(labels.clone())
                        .hint(help.clone())
                        .bounds(142, y, 240, 21)
                        .on_change({
                            let path = path.clone();
                            move |row| {
                                Msg::Bulk(BulkMsg::Enum {
                                    path: path.clone(),
                                    row,
                                })
                            }
                        }),
                );
                BulkWidget::Enum {
                    combo,
                    variants,
                    labels,
                    offset: Cell::new(0),
                }
            }
            BulkKind::Ref(table) => {
                let value = ui.add(
                    scroll,
                    Label::new("(none)")
                        .show_accel_char(false)
                        .hint(help.clone())
                        .bounds(142, y + 3, 160, 14),
                );
                let button = ui.add(
                    scroll,
                    Button::new("Choose\u{2026}")
                        .accessible_name(format!("Choose {full_label}"))
                        .hint(format!("Choose the {full_label} for all chosen records"))
                        .bounds(310, y, 78, 21)
                        .on_click(Msg::Bulk(BulkMsg::OpenRef { path: path.clone() })),
                );
                BulkWidget::Ref {
                    value,
                    button,
                    table,
                }
            }
        };
        let state = ui.add(
            scroll,
            Label::new("")
                .show_accel_char(false)
                .text_color(ColorRole::GrayText)
                .bounds(390, y + 3, 172, 14),
        );
        let error = ui.add(
            scroll,
            Label::new("")
                .show_accel_char(false)
                .word_wrap(true)
                .text_color(ColorRole::ErrorText)
                .bounds(390, y, 172, 26)
                .visible(false),
        );
        dialog.fields.push(BulkFieldRow {
            path,
            field,
            label,
            widget,
            state,
            error,
            error_message: String::new(),
            draft: None,
        });
        y += ROW_HEIGHT;
    }
    if dialog.fields.is_empty() {
        let label = ui.add(
            scroll,
            Label::new(format!(
                "No shared fields are available for bulk editing in {}.",
                display::table_title(table)
            ))
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(8, 8, 540, 34),
        );
        let _ = label;
    } else if schema_has_unbulkable(&dialog.schema) {
        ui.add(
            scroll,
            Label::new(
                "Lists, nested fields and polymorphic references are edited one record at a time.",
            )
            .show_accel_char(false)
            .word_wrap(true)
            .text_color(ColorRole::GrayText)
            .bounds(8, y + 4, 540, 28),
        );
    }

    // Initial selection from the Project tree selection or filter.
    if !initial_selection.is_empty() {
        for key in initial_selection {
            if let Some(index) = dialog
                .records
                .iter()
                .position(|(candidate, _)| candidate == key)
            {
                dialog.selected.insert(index);
            }
        }
    }
    dialog.shown = (0..dialog.records.len()).collect();
    rebuild_list(ui, &mut dialog, project);
    if initial_selection.is_empty() && !initial_filter.trim().is_empty() {
        for &index in &dialog.shown {
            dialog.selected.insert(index);
        }
        rebuild_list(ui, &mut dialog, project);
    }
    refresh_count(ui, &dialog);
    refresh_untouched_fields(ui, &mut dialog, project);
    refresh_message(ui, &mut dialog, project);
    ui[filter].select_all();
    ui.focus(filter);
    Some(dialog)
}

fn refresh_count(ui: &mut Ui<Msg>, dialog: &BulkEditDialog) {
    let selected = dialog.selected.len();
    let total = dialog.records.len();
    let caption = if total == 0 {
        "No records in this table".to_owned()
    } else if dialog.shown.is_empty() {
        "No records match the filter".to_owned()
    } else if selected == 0 {
        format!("0 of {total} selected")
    } else {
        format!("{selected} of {total} selected")
    };
    ui[dialog.count_label].set_caption(caption);
}

enum LevelFilter {
    Any,
    Range(i64, i64),
    Invalid,
}

fn parse_level_filter(text: &str) -> LevelFilter {
    let text = text.trim();
    if text.is_empty() {
        return LevelFilter::Any;
    }
    if let Some((left, right)) = text.split_once('-') {
        let min = if left.trim().is_empty() {
            0
        } else {
            match left.trim().parse::<i64>() {
                Ok(value) => value,
                Err(_) => return LevelFilter::Invalid,
            }
        };
        let max = if right.trim().is_empty() {
            i64::MAX
        } else {
            match right.trim().parse::<i64>() {
                Ok(value) => value,
                Err(_) => return LevelFilter::Invalid,
            }
        };
        return if min <= max {
            LevelFilter::Range(min, max)
        } else {
            LevelFilter::Invalid
        };
    }
    match text.parse::<i64>() {
        Ok(value) => LevelFilter::Range(value, value),
        Err(_) => LevelFilter::Invalid,
    }
}

fn rebuild_list(ui: &mut Ui<Msg>, dialog: &mut BulkEditDialog, project: &Project) {
    let query = dialog.filter_text.trim().to_lowercase();
    let level = parse_level_filter(&dialog.level_filter_text);
    let records = project.tables.get(&dialog.table);
    dialog.shown = dialog
        .records
        .iter()
        .enumerate()
        .filter(|(_, (key, name))| {
            if !query.is_empty() && !name.to_lowercase().contains(&query) {
                return false;
            }
            let Some(record) = records.and_then(|records| records.get(key)) else {
                return false;
            };
            if let (Some(filter), Some((field, variants, _))) =
                (dialog.type_filter_value, &dialog.type_field)
                && let Some(variant) = variants.get(filter)
                && !matches!(record.get(field), Some(Value::Enum(value)) if value == variant)
            {
                return false;
            }
            if let Some(field) = &dialog.level_field {
                match level {
                    LevelFilter::Any => {}
                    LevelFilter::Invalid => return false,
                    LevelFilter::Range(min, max) => {
                        let value = match record.get(field) {
                            Some(Value::Int(number)) => *number,
                            _ => 0,
                        };
                        if value < min || value > max {
                            return false;
                        }
                    }
                }
            }
            true
        })
        .map(|(index, _)| index)
        .collect();
    let items: Vec<ListItem> = dialog
        .shown
        .iter()
        .map(|&index| {
            ListItem::new(dialog.records[index].1.clone()).checked(dialog.selected.contains(&index))
        })
        .collect();
    let list = dialog.list;
    ui[list].set_items(items);
    if !dialog.shown.is_empty() {
        ui[list].select(Some(0));
    }
    refresh_count(ui, dialog);
}

fn selected_keys(dialog: &BulkEditDialog) -> Vec<Key> {
    dialog
        .selected
        .iter()
        .filter_map(|&index| dialog.records.get(index).map(|(key, _)| key.clone()))
        .collect()
}

enum CommonValue {
    Uniform(Value),
    Mixed,
}

fn common_value(
    working: &BTreeMap<Key, Record>,
    field: &Field,
    keys: &[Key],
) -> Option<CommonValue> {
    let mut first: Option<Value> = None;
    let mut mixed = false;
    for key in keys {
        let value = working.get(key)?.get(&field.name)?.clone();
        match &first {
            None => first = Some(value),
            Some(existing) if existing == &value => {}
            Some(_) => {
                mixed = true;
                break;
            }
        }
    }
    let first = first?;
    if mixed {
        Some(CommonValue::Mixed)
    } else {
        Some(CommonValue::Uniform(first))
    }
}

fn ref_display(project: &Project, table: &str, value: &Value) -> String {
    match value {
        Value::Ref(RefValue::Key(key)) => display::record_name(project, table, key),
        Value::Ref(RefValue::None) | Value::Int(0) => "(none)".to_owned(),
        Value::Ref(RefValue::Dangling(id)) => format!("Missing reference ({id})"),
        Value::Int(id) => format!("Missing reference ({id})"),
        _ => "(none)".to_owned(),
    }
}

fn set_widget_enabled(ui: &mut Ui<Msg>, widget: &BulkWidget, enabled: bool) {
    match widget {
        BulkWidget::Int { edit } | BulkWidget::Str { edit } => ui[*edit].set_enabled(enabled),
        BulkWidget::Bool { check } | BulkWidget::IntCheckbox { check } => {
            ui[*check].set_enabled(enabled)
        }
        BulkWidget::Choice { combo, .. } | BulkWidget::Enum { combo, .. } => {
            ui[*combo].set_enabled(enabled)
        }
        BulkWidget::Ref { button, .. } => ui[*button].set_enabled(enabled),
    }
}

fn set_state(ui: &mut Ui<Msg>, row: &BulkFieldRow, text: &str) {
    ui[row.state].set_caption(text.to_owned());
}

struct PlannedChange {
    field_index: usize,
    key: Key,
    path: FieldPath,
    label: String,
    old: Value,
    new: Value,
}

struct BulkPlan {
    working: BTreeMap<Key, Record>,
    changes: Vec<PlannedChange>,
    errors: Vec<Option<String>>,
    changed_keys: BTreeSet<Key>,
    limit_unchanged: BTreeSet<Key>,
}

fn edit_error_message(error: edit::EditError) -> String {
    match error {
        edit::EditError::InvalidValue { reason, .. } => reason,
        other => other.to_string(),
    }
}

struct ResolvedDraft {
    value: Value,
    limited: bool,
}

fn resolve_draft_value(
    project: &Project,
    table: &str,
    field: &Field,
    row: &BulkFieldRow,
    draft: &BulkDraft,
    record: &Record,
) -> Result<ResolvedDraft, String> {
    match draft {
        BulkDraft::Int { text, op } => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Err("Enter a whole number.".to_owned());
            }
            let number = trimmed
                .parse::<i64>()
                .map_err(|_| format!("`{trimmed}` is not a whole number."))?;
            if *op == BulkNumberOp::Set {
                return Ok(ResolvedDraft {
                    value: Value::Int(number),
                    limited: false,
                });
            }
            let current = match record.get(&field.name) {
                Some(Value::Int(value)) => *value,
                _ => 0,
            };
            let raw = match op {
                BulkNumberOp::Set => number as i128,
                BulkNumberOp::Add => (current as i128) + (number as i128),
                BulkNumberOp::Subtract => (current as i128) - (number as i128),
                BulkNumberOp::Percent => {
                    (current as i128) + (current as i128 * number as i128) / 100
                }
            };
            let (min, max) = match &field.ty {
                FieldType::Int { min, max } => (*min, *max),
                _ => (i64::MIN, i64::MAX),
            };
            let clamped = raw.clamp(min as i128, max as i128) as i64;
            let _ = (project, table, row);
            Ok(ResolvedDraft {
                value: Value::Int(clamped),
                limited: raw != i128::from(clamped),
            })
        }
        BulkDraft::Str(text) => Ok(ResolvedDraft {
            value: Value::Str(text.clone()),
            limited: false,
        }),
        BulkDraft::Bool(flag) => Ok(ResolvedDraft {
            value: Value::Bool(*flag),
            limited: false,
        }),
        BulkDraft::IntCheckbox(flag) => Ok(ResolvedDraft {
            value: Value::Int(i64::from(*flag)),
            limited: false,
        }),
        BulkDraft::Choice(index) => match &row.widget {
            BulkWidget::Choice { .. } => Ok(ResolvedDraft {
                value: Value::Int(*index as i64),
                limited: false,
            }),
            _ => Err("Choose one of the listed options.".to_owned()),
        },
        BulkDraft::Enum(index) => match &row.widget {
            BulkWidget::Enum { variants, .. } => variants
                .get(*index)
                .cloned()
                .map(Value::Enum)
                .map(|value| ResolvedDraft {
                    value,
                    limited: false,
                })
                .ok_or_else(|| "Choose one of the listed options.".to_owned()),
            _ => Err("Choose one of the listed options.".to_owned()),
        },
        BulkDraft::Ref(key) => Ok(ResolvedDraft {
            value: Value::Ref(match key {
                Some(key) => RefValue::Key(key.clone()),
                None => RefValue::None,
            }),
            limited: false,
        }),
    }
}

fn plan_bulk(project: &Project, table: &str, keys: &[Key], fields: &[BulkFieldRow]) -> BulkPlan {
    let mut working: BTreeMap<Key, Record> = BTreeMap::new();
    if let Some(records) = project.tables.get(table) {
        for key in keys {
            if let Some(record) = records.get(key) {
                working.insert(key.clone(), record.clone());
            }
        }
    }
    let mut errors: Vec<Option<String>> = vec![None; fields.len()];
    let mut changes = Vec::new();
    let mut changed_keys = BTreeSet::new();
    let mut limit_unchanged = BTreeSet::new();
    let schema = project.schema(table);
    for (field_index, row) in fields.iter().enumerate() {
        let Some(draft) = &row.draft else {
            continue;
        };
        for key in keys {
            let Some(record) = working.get_mut(key) else {
                continue;
            };
            if !row.field.applies_to(record) {
                continue;
            }
            let Some(current) = record.get(&row.field.name).cloned() else {
                continue;
            };
            let resolved = match resolve_draft_value(project, table, &row.field, row, draft, record)
            {
                Ok(value) => value,
                Err(message) => {
                    errors[field_index] = Some(message);
                    break;
                }
            };
            let value = resolved.value;
            let target = RecordRef::new(table.to_owned(), key.clone());
            if let Err(error) = edit::validate_value(project, &target, &row.path, &value) {
                errors[field_index] = Some(edit_error_message(error));
                break;
            }
            if value == current {
                if resolved.limited {
                    limit_unchanged.insert(key.clone());
                }
                continue;
            }
            let dependents = edit::polymorphic_dependent_changes_for(
                project, &target, record, &row.path, &value,
            );
            changes.push(PlannedChange {
                field_index,
                key: key.clone(),
                path: row.path.clone(),
                label: display::field_label(&row.field),
                old: current.clone(),
                new: value.clone(),
            });
            changed_keys.insert(key.clone());
            record.insert(row.field.name.clone(), value);
            for (dependent_path, dependent_new) in dependents {
                let Some(dependent_old) = record.get(dependent_path.as_str()).cloned() else {
                    continue;
                };
                if dependent_old == dependent_new {
                    continue;
                }
                let label = display::field_path_label(schema, dependent_path.as_str());
                changes.push(PlannedChange {
                    field_index,
                    key: key.clone(),
                    path: dependent_path.clone(),
                    label,
                    old: dependent_old.clone(),
                    new: dependent_new.clone(),
                });
                record.insert(dependent_path.as_str().to_owned(), dependent_new);
            }
        }
    }
    BulkPlan {
        working,
        changes,
        errors,
        changed_keys,
        limit_unchanged,
    }
}

fn row_is_active(plan: &BulkPlan, row: &BulkFieldRow, keys: &[Key]) -> bool {
    keys.iter().any(|key| {
        plan.working
            .get(key)
            .is_some_and(|record| row.field.applies_to(record))
    })
}

fn refresh_untouched_fields(ui: &mut Ui<Msg>, dialog: &mut BulkEditDialog, project: &Project) {
    let keys = selected_keys(dialog);
    let table = dialog.table.clone();
    let plan = plan_bulk(project, &table, &keys, &dialog.fields);
    let number_ops: Vec<(FieldPath, Handle<ComboBox<Msg>>, BulkNumberOp)> = dialog
        .number_ops
        .iter()
        .map(|(path, combo)| {
            (
                path.clone(),
                *combo,
                ui[*combo]
                    .selection()
                    .map(BulkNumberOp::from_index)
                    .unwrap_or_default(),
            )
        })
        .collect();
    for (index, row) in dialog.fields.iter_mut().enumerate() {
        let active = row_is_active(&plan, row, &keys);
        set_widget_enabled(ui, &row.widget, active);
        let number_op = number_ops
            .iter()
            .find(|(path, _, _)| path == &row.path)
            .map(|(_, _, op)| *op);
        if let Some((_, combo, _)) = number_ops.iter().find(|(path, _, _)| path == &row.path) {
            ui[*combo].set_enabled(active);
        }
        if let Some(draft) = &row.draft {
            if let BulkDraft::Int { text, op } = draft {
                if let BulkWidget::Int { edit } = &row.widget
                    && ui[*edit].text() != text.as_str()
                {
                    ui[*edit].set_text(text.clone());
                }
                if let Some(combo) = dialog.number_ops.get(&row.path).copied()
                    && ui[combo].selection() != Some(op.index())
                {
                    ui[combo].select(Some(op.index()));
                }
            }
            if !active && !keys.is_empty() {
                set_state(ui, row, "Not used");
            } else if plan.errors[index].is_none() {
                set_state(ui, row, "Changed");
            }
            continue;
        }
        if keys.is_empty() || !active {
            match &row.widget {
                BulkWidget::Int { edit } | BulkWidget::Str { edit } => {
                    ui[*edit].set_text("");
                    ui[*edit].set_placeholder("");
                }
                BulkWidget::Bool { check } | BulkWidget::IntCheckbox { check } => {
                    ui[*check].set_state(CheckState::Unchecked);
                }
                BulkWidget::Choice {
                    combo,
                    labels,
                    offset,
                } => {
                    offset.set(0);
                    ui[*combo].set_items(labels.clone());
                    ui[*combo].select(None);
                }
                BulkWidget::Enum {
                    combo,
                    labels,
                    offset,
                    ..
                } => {
                    offset.set(0);
                    ui[*combo].set_items(labels.clone());
                    ui[*combo].select(None);
                }
                BulkWidget::Ref { value, .. } => {
                    ui[*value].set_caption("(none)".to_owned());
                }
            }
            set_state(
                ui,
                row,
                if keys.is_empty() {
                    "Select records"
                } else {
                    "Not used"
                },
            );
            continue;
        }
        let applicable: Vec<Key> = keys
            .iter()
            .filter(|key| {
                plan.working
                    .get(*key)
                    .is_some_and(|record| row.field.applies_to(record))
            })
            .cloned()
            .collect();
        let common = common_value(&plan.working, &row.field, &applicable);
        match &row.widget {
            BulkWidget::Int { edit } => {
                if number_op.is_some_and(|op| op != BulkNumberOp::Set) {
                    ui[*edit].set_text("");
                    ui[*edit].set_placeholder("");
                    set_state(ui, row, "");
                } else {
                    match common {
                        Some(CommonValue::Uniform(Value::Int(number))) => {
                            ui[*edit].set_text(number.to_string());
                            ui[*edit].set_placeholder("");
                            set_state(ui, row, "");
                        }
                        Some(CommonValue::Uniform(Value::Ref(reference))) => {
                            ui[*edit].set_text(ref_display(
                                project,
                                &table,
                                &Value::Ref(reference),
                            ));
                            ui[*edit].set_placeholder("");
                            set_state(ui, row, "");
                        }
                        _ => {
                            ui[*edit].set_text("");
                            ui[*edit].set_placeholder(MIXED_TEXT);
                            set_state(ui, row, MIXED_TEXT);
                        }
                    }
                }
            }
            BulkWidget::Str { edit } => match common {
                Some(CommonValue::Uniform(Value::Str(text))) => {
                    ui[*edit].set_text(text);
                    ui[*edit].set_placeholder("");
                    set_state(ui, row, "");
                }
                _ => {
                    ui[*edit].set_text("");
                    ui[*edit].set_placeholder(MIXED_TEXT);
                    set_state(ui, row, MIXED_TEXT);
                }
            },
            BulkWidget::Bool { check } => match common {
                Some(CommonValue::Uniform(Value::Bool(flag))) => {
                    ui[*check].set_state(if flag {
                        CheckState::Checked
                    } else {
                        CheckState::Unchecked
                    });
                    set_state(ui, row, "");
                }
                _ => {
                    ui[*check].set_state(CheckState::Grayed);
                    set_state(ui, row, MIXED_TEXT);
                }
            },
            BulkWidget::IntCheckbox { check } => match common {
                Some(CommonValue::Uniform(Value::Int(number))) => {
                    ui[*check].set_state(if number != 0 {
                        CheckState::Checked
                    } else {
                        CheckState::Unchecked
                    });
                    set_state(ui, row, "");
                }
                Some(CommonValue::Uniform(Value::Bool(flag))) => {
                    ui[*check].set_state(if flag {
                        CheckState::Checked
                    } else {
                        CheckState::Unchecked
                    });
                    set_state(ui, row, "");
                }
                _ => {
                    ui[*check].set_state(CheckState::Grayed);
                    set_state(ui, row, MIXED_TEXT);
                }
            },
            BulkWidget::Choice {
                combo,
                labels,
                offset,
            } => match common {
                Some(CommonValue::Uniform(Value::Int(number)))
                    if number >= 0 && (number as usize) < labels.len() =>
                {
                    offset.set(0);
                    ui[*combo].set_items(labels.clone());
                    ui[*combo].select(Some(number as usize));
                    set_state(ui, row, "");
                }
                Some(CommonValue::Uniform(Value::Int(number))) => {
                    offset.set(0);
                    let mut items = labels.clone();
                    items.push(format!("Stored value {number}"));
                    ui[*combo].set_items(items);
                    ui[*combo].select(Some(labels.len()));
                    set_state(ui, row, "");
                }
                _ => {
                    offset.set(1);
                    let mut items = vec![MIXED_TEXT.to_owned()];
                    items.extend(labels.iter().cloned());
                    ui[*combo].set_items(items);
                    ui[*combo].select(Some(0));
                    set_state(ui, row, MIXED_TEXT);
                }
            },
            BulkWidget::Enum {
                combo,
                variants,
                labels,
                offset,
            } => match common {
                Some(CommonValue::Uniform(Value::Enum(variant))) => {
                    if let Some(index) = variants.iter().position(|v| v == &variant) {
                        offset.set(0);
                        ui[*combo].set_items(labels.clone());
                        ui[*combo].select(Some(index));
                    } else {
                        offset.set(0);
                        let mut items = labels.clone();
                        items.push(format!("Unknown ({})", display::humanize_slug(&variant)));
                        ui[*combo].set_items(items);
                        ui[*combo].select(Some(labels.len()));
                    }
                    set_state(ui, row, "");
                }
                Some(CommonValue::Uniform(Value::Int(number))) => {
                    offset.set(0);
                    let mut items = labels.clone();
                    items.push(format!("Unknown ({number})"));
                    ui[*combo].set_items(items);
                    ui[*combo].select(Some(labels.len()));
                    set_state(ui, row, "");
                }
                _ => {
                    offset.set(1);
                    let mut items = vec![MIXED_TEXT.to_owned()];
                    items.extend(labels.iter().cloned());
                    ui[*combo].set_items(items);
                    ui[*combo].select(Some(0));
                    set_state(ui, row, MIXED_TEXT);
                }
            },
            BulkWidget::Ref {
                value,
                table: ref_table,
                ..
            } => match common {
                Some(CommonValue::Uniform(value_ref)) => {
                    ui[*value].set_caption(ref_display(project, ref_table, &value_ref));
                    set_state(ui, row, "");
                }
                _ => {
                    ui[*value].set_caption(MIXED_TEXT.to_owned());
                    set_state(ui, row, MIXED_TEXT);
                }
            },
        }
    }
}

fn preview_value_text(
    project: &Project,
    schema: &Schema,
    row: &BulkFieldRow,
    value: &Value,
) -> String {
    match value {
        Value::Int(number) => number.to_string(),
        Value::Str(text) => text.clone(),
        Value::Bool(flag) => {
            if *flag {
                "Yes".to_owned()
            } else {
                "No".to_owned()
            }
        }
        Value::Enum(variant) => match &row.field.ty {
            FieldType::Enum { name } => display::enum_label(schema, name, variant),
            _ => display::humanize_slug(variant),
        },
        Value::Ref(RefValue::None) => "(none)".to_owned(),
        Value::Ref(RefValue::Dangling(id)) => format!("Missing reference ({id})"),
        Value::Ref(RefValue::Key(key)) => match &row.widget {
            BulkWidget::Ref { table, .. } => display::record_name(project, table, key),
            _ => display::record_name_opt(Some(project), "", key),
        },
        Value::List(items) => format!("{} items", items.len()),
        Value::Struct(_) => "{...}".to_owned(),
    }
}

fn pad_end(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_owned()
    } else {
        format!("{text}{}", " ".repeat(width - len))
    }
}

fn pad_start(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_owned()
    } else {
        format!("{}{text}", " ".repeat(width - len))
    }
}

fn refresh_preview(ui: &mut Ui<Msg>, dialog: &BulkEditDialog, project: &Project, plan: &BulkPlan) {
    let mut rows: Vec<(String, String, String, String)> = Vec::new();
    for change in &plan.changes {
        let Some(row) = dialog.fields.get(change.field_index) else {
            continue;
        };
        let name = display::record_name(project, &dialog.table, &change.key);
        let old = preview_value_text(project, &dialog.schema, row, &change.old);
        let new = preview_value_text(project, &dialog.schema, row, &change.new);
        rows.push((name, change.label.clone(), old, new));
    }
    let name_width = rows
        .iter()
        .map(|(name, _, _, _)| name.chars().count())
        .max()
        .unwrap_or(0);
    let label_width = rows
        .iter()
        .map(|(_, label, _, _)| label.chars().count())
        .max()
        .unwrap_or(0);
    let old_width = rows
        .iter()
        .map(|(_, _, old, _)| old.chars().count())
        .max()
        .unwrap_or(0);
    let mut lines: Vec<String> = rows
        .iter()
        .map(|(name, label, old, new)| {
            format!(
                "{}  {}  {} \u{2192} {new}",
                pad_end(name, name_width),
                pad_end(label, label_width),
                pad_start(old, old_width)
            )
        })
        .collect();
    if lines.is_empty() {
        lines.push("Edit a field to preview the before and after values.".to_owned());
    } else if lines.len() > 200 {
        let remaining = lines.len() - 200;
        lines.truncate(200);
        lines.push(format!("\u{2026} and {remaining} more changes"));
    }
    let unchanged = plan.limit_unchanged.len();
    if unchanged > 0 {
        let verb = if unchanged == 1 {
            "record stays"
        } else {
            "records stay"
        };
        lines.push(format!("{unchanged} {verb} the same because of a limit."));
    }
    ui[dialog.preview].set_text(lines.join("\n"));
}

fn refresh_message(ui: &mut Ui<Msg>, dialog: &mut BulkEditDialog, project: &Project) {
    let keys = selected_keys(dialog);
    let table = dialog.table.clone();
    let plan = plan_bulk(project, &table, &keys, &dialog.fields);
    let mut any_error = false;
    let mut changed_fields = 0usize;
    let mut field_changed = vec![false; dialog.fields.len()];
    for (index, error) in plan.errors.iter().enumerate() {
        dialog.fields[index].error_message = error.clone().unwrap_or_default();
        set_row_error(ui, &dialog.fields[index], error.clone());
        if error.is_some() {
            any_error = true;
        }
    }
    for change in &plan.changes {
        if let Some(flag) = field_changed.get_mut(change.field_index)
            && !*flag
        {
            *flag = true;
            changed_fields += 1;
        }
    }
    refresh_preview(ui, dialog, project, &plan);
    for (index, row) in dialog.fields.iter().enumerate() {
        if row.draft.is_some() {
            if plan.errors[index].is_some() {
                set_state(ui, row, "");
            } else if !keys.is_empty() && !row_is_active(&plan, row, &keys) {
                set_state(ui, row, "Not used");
            } else if plan.errors[index].is_none() {
                set_state(ui, row, "Changed");
            }
        }
    }
    let changed_pairs = plan.changes.len();
    let changed_keys = plan.changed_keys.len();
    let text = if keys.is_empty() {
        "Choose one or more records on the left.".to_owned()
    } else if any_error {
        "Fix the highlighted field before applying.".to_owned()
    } else if changed_pairs == 0 {
        if dialog.fields.iter().any(|row| row.draft.is_some()) {
            "The chosen values already match the selected records.".to_owned()
        } else {
            "Edit only the fields you want to change.".to_owned()
        }
    } else {
        format!(
            "Apply {} field{} across {} record{} in one undo step.",
            changed_fields,
            if changed_fields == 1 { "" } else { "s" },
            changed_keys,
            if changed_keys == 1 { "" } else { "s" }
        )
    };
    ui[dialog.message].set_caption(text);
    ui[dialog.ok_button].set_enabled(changed_pairs > 0 && !any_error);
    ui[dialog.clear_button].set_enabled(dialog.fields.iter().any(|row| row.draft.is_some()));
}

fn set_row_error(ui: &mut Ui<Msg>, row: &BulkFieldRow, message: Option<String>) {
    if let Some(message) = message {
        ui[row.error].set_caption(message.clone());
        ui[row.error].set_hint(message);
        ui[row.error].set_visible(true);
    } else {
        ui[row.error].set_caption("");
        ui[row.error].set_hint("");
        ui[row.error].set_visible(false);
    }
}

fn find_field_index(dialog: &BulkEditDialog, path: &FieldPath) -> Option<usize> {
    dialog.fields.iter().position(|row| &row.path == path)
}

fn set_row_state_after_edit(ui: &mut Ui<Msg>, row: &BulkFieldRow) {
    if row.draft.is_some() && row.error_message.is_empty() {
        set_state(ui, row, "Changed");
    }
}

/// Applies the dialog's pending edits as one composite project command.
fn apply_changes(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(dialog) = app.bulk_edit_dialog.take() else {
        return;
    };
    let table = dialog.table.clone();
    let keys = selected_keys(&dialog);
    let project = app.open.as_ref().map(|open| open.project.clone());
    let Some(project_arc) = project else {
        ui.close(dialog.form);
        return;
    };
    let project = project_arc.as_ref();
    if keys.is_empty() {
        ui[dialog.message].set_caption("Choose one or more records on the left.".to_owned());
        app.bulk_edit_dialog = Some(dialog);
        return;
    }
    let plan = plan_bulk(project, &table, &keys, &dialog.fields);
    if let Some((index, message)) = plan
        .errors
        .iter()
        .enumerate()
        .find_map(|(index, error)| error.clone().map(|message| (index, message)))
    {
        if let Some(row) = dialog.fields.get(index) {
            set_row_error(ui, row, Some(message));
        }
        ui[dialog.message].set_caption("Fix the highlighted field before applying.".to_owned());
        app.bulk_edit_dialog = Some(dialog);
        return;
    }
    if plan.changes.is_empty() {
        ui[dialog.message].set_caption("No changes to apply.".to_owned());
        app.bulk_edit_dialog = Some(dialog);
        return;
    }
    let commands: Vec<Command> = plan
        .changes
        .iter()
        .map(|change| Command::SetValue {
            target: RecordRef::new(table.clone(), change.key.clone()),
            path: change.path.clone(),
            old: change.old.clone(),
            new: change.new.clone(),
        })
        .collect();
    let command = Command::Composite(commands);
    if let Err(error) = command.validate(project) {
        ui[dialog.message].set_caption(edit_error_message(error));
        app.bulk_edit_dialog = Some(dialog);
        return;
    }
    let changed_count = plan.changed_keys.len();
    let mut changed_key_list: Vec<Key> = plan.changed_keys.iter().cloned().collect();
    let applied_fields = {
        let mut flags = vec![false; dialog.fields.len()];
        for change in &plan.changes {
            if let Some(flag) = flags.get_mut(change.field_index) {
                *flag = true;
            }
        }
        flags.into_iter().filter(|flag| *flag).count()
    };
    if ui[dialog.ref_pick].is_open() {
        ui.close_pick_list(dialog.ref_pick);
    }
    ui.close(dialog.form);
    let applied = app.edit_project(|project, refs| command.apply(project, refs));
    match applied {
        Some(Ok(())) => {
            app.project_undo.push(command, false);
            let noun = display::table_singular_noun(&table);
            let plural = if changed_count == 1 {
                noun.to_owned()
            } else {
                format!("{noun}s")
            };
            let message = format!(
                "Updated {changed_count} {plural} ({applied_fields} field{}) in one undo step",
                if applied_fields == 1 { "" } else { "s" }
            );
            if let Some(open) = app.open.as_ref() {
                let project = open.project.clone();
                for key in &changed_key_list {
                    app.tree
                        .refresh_record_row(ui, &mut app.project_tree, &project, &table, key);
                }
            }
            app.schedule_validation(ui, None, false);
            status::set_message(ui, app.status, message.clone());
            app.log_output(ui, message);
        }
        Some(Err(error)) => {
            let message = format!("Bulk edit failed: {error}");
            status::set_message(ui, app.status, message.clone());
            app.log_output(ui, message);
        }
        None => {}
    }
    changed_key_list.clear();
}

impl App {
    pub(crate) fn open_bulk_edit_dialog(&mut self, ui: &mut Ui<Msg>, table: &str) {
        if self.bulk_edit_dialog.is_some() {
            return;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            status::set_message(ui, self.status, "No project open");
            return;
        };
        let selection: Vec<Key> = self
            .selected_tree_records(ui)
            .into_iter()
            .filter(|record| record.table == table)
            .map(|record| record.key)
            .collect();
        let filter = self.tree.filter_text().to_owned();
        let Some(dialog) =
            show_bulk_edit_dialog(ui, self.form, table, project.as_ref(), &selection, &filter)
        else {
            status::set_message(ui, self.status, "This table cannot be edited in bulk");
            return;
        };
        self.bulk_edit_dialog = Some(dialog);
        status::set_message(
            ui,
            self.status,
            format!("Edit Multiple {} opened", display::table_title(table)),
        );
    }

    pub(crate) fn close_bulk_edit_dialog(&mut self, ui: &mut Ui<Msg>) {
        if let Some(dialog) = self.bulk_edit_dialog.take() {
            if ui[dialog.ref_pick].is_open() {
                ui.close_pick_list(dialog.ref_pick);
            }
            ui.close(dialog.form);
        }
    }

    pub(crate) fn handle_bulk_message(&mut self, ui: &mut Ui<Msg>, message: BulkMsg) {
        let Some(mut dialog) = self.bulk_edit_dialog.take() else {
            return;
        };
        let Some(project_arc) = self.open.as_ref().map(|open| open.project.clone()) else {
            ui.close(dialog.form);
            return;
        };
        let project = project_arc.as_ref();
        match message {
            BulkMsg::Filter(text) => {
                dialog.filter_text = text;
                rebuild_list(ui, &mut dialog, project);
            }
            BulkMsg::TypeFilter(option) => {
                dialog.type_filter_value = option;
                rebuild_list(ui, &mut dialog, project);
                refresh_untouched_fields(ui, &mut dialog, project);
                refresh_message(ui, &mut dialog, project);
            }
            BulkMsg::LevelFilter(text) => {
                dialog.level_filter_text = text;
                rebuild_list(ui, &mut dialog, project);
                refresh_untouched_fields(ui, &mut dialog, project);
                refresh_message(ui, &mut dialog, project);
            }
            BulkMsg::ToggleRow { row, checked } => {
                if let Some(&index) = dialog.shown.get(row) {
                    if checked {
                        dialog.selected.insert(index);
                    } else {
                        dialog.selected.remove(&index);
                    }
                    dialog.toggle_anchor = Some(index);
                    let list = dialog.list;
                    ui[list].set_row_checked(row, checked);
                }
                refresh_count(ui, &dialog);
                refresh_untouched_fields(ui, &mut dialog, project);
                refresh_message(ui, &mut dialog, project);
            }
            BulkMsg::ToggleRowShift { row, checked } => {
                if let Some(&clicked) = dialog.shown.get(row) {
                    let anchor = dialog
                        .toggle_anchor
                        .filter(|anchor| dialog.shown.contains(anchor));
                    let list = dialog.list;
                    if let Some(anchor) = anchor
                        && let Some(anchor_row) =
                            dialog.shown.iter().position(|index| *index == anchor)
                    {
                        let (low, high) = if anchor_row <= row {
                            (anchor_row, row)
                        } else {
                            (row, anchor_row)
                        };
                        for position in low..=high {
                            if let Some(&index) = dialog.shown.get(position) {
                                if checked {
                                    dialog.selected.insert(index);
                                } else {
                                    dialog.selected.remove(&index);
                                }
                                ui[list].set_row_checked(position, checked);
                            }
                        }
                    } else {
                        if checked {
                            dialog.selected.insert(clicked);
                        } else {
                            dialog.selected.remove(&clicked);
                        }
                        dialog.toggle_anchor = Some(clicked);
                        ui[list].set_row_checked(row, checked);
                    }
                }
                refresh_count(ui, &dialog);
                refresh_untouched_fields(ui, &mut dialog, project);
                refresh_message(ui, &mut dialog, project);
            }
            BulkMsg::SelectAll => {
                for &index in &dialog.shown {
                    dialog.selected.insert(index);
                }
                let list = dialog.list;
                for row in 0..dialog.shown.len() {
                    ui[list].set_row_checked(row, true);
                }
                refresh_count(ui, &dialog);
                refresh_untouched_fields(ui, &mut dialog, project);
                refresh_message(ui, &mut dialog, project);
            }
            BulkMsg::ClearSelection => {
                dialog.selected.clear();
                let list = dialog.list;
                for row in 0..dialog.shown.len() {
                    ui[list].set_row_checked(row, false);
                }
                refresh_count(ui, &dialog);
                refresh_untouched_fields(ui, &mut dialog, project);
                refresh_message(ui, &mut dialog, project);
            }
            BulkMsg::IntOp { path, op } => {
                if let Some(index) = find_field_index(&dialog, &path) {
                    if let Some(combo) = dialog.number_ops.get(&path).copied() {
                        ui[combo].select(Some(op.index()));
                    }
                    // Choosing an arithmetic operation starts a fresh amount:
                    // clear any typed text so the field, preview and applied
                    // values cannot disagree.
                    dialog.fields[index].draft = None;
                    if let BulkWidget::Int { edit } = &dialog.fields[index].widget {
                        ui[*edit].set_text("");
                    }
                    refresh_untouched_fields(ui, &mut dialog, project);
                    refresh_message(ui, &mut dialog, project);
                }
            }
            BulkMsg::IntText { path, text } => {
                if let Some(index) = find_field_index(&dialog, &path) {
                    let op = dialog
                        .number_ops
                        .get(&path)
                        .and_then(|combo| ui[*combo].selection())
                        .map(BulkNumberOp::from_index)
                        .unwrap_or(BulkNumberOp::Set);
                    let row = &mut dialog.fields[index];
                    row.draft = Some(BulkDraft::Int { text, op });
                    refresh_untouched_fields(ui, &mut dialog, project);
                    refresh_message(ui, &mut dialog, project);
                    if let Some(row) = dialog.fields.get(index) {
                        set_row_state_after_edit(ui, row);
                    }
                }
            }
            BulkMsg::StrText { path, text } => {
                if let Some(index) = find_field_index(&dialog, &path) {
                    let row = &mut dialog.fields[index];
                    row.draft = Some(BulkDraft::Str(text));
                    refresh_untouched_fields(ui, &mut dialog, project);
                    refresh_message(ui, &mut dialog, project);
                    if let Some(row) = dialog.fields.get(index) {
                        set_row_state_after_edit(ui, row);
                    }
                }
            }
            BulkMsg::Bool { path, value } => {
                if let Some(index) = find_field_index(&dialog, &path) {
                    let row = &mut dialog.fields[index];
                    row.draft = Some(BulkDraft::Bool(value));
                    refresh_untouched_fields(ui, &mut dialog, project);
                    refresh_message(ui, &mut dialog, project);
                    if let Some(row) = dialog.fields.get(index) {
                        set_row_state_after_edit(ui, row);
                    }
                }
            }
            BulkMsg::IntCheckbox { path, value } => {
                if let Some(index) = find_field_index(&dialog, &path) {
                    let row = &mut dialog.fields[index];
                    row.draft = Some(BulkDraft::IntCheckbox(value));
                    refresh_untouched_fields(ui, &mut dialog, project);
                    refresh_message(ui, &mut dialog, project);
                    if let Some(row) = dialog.fields.get(index) {
                        set_row_state_after_edit(ui, row);
                    }
                }
            }
            BulkMsg::Choice { path, row } => {
                if let Some(index) = find_field_index(&dialog, &path) {
                    let Some(selected_row) = row else {
                        self.bulk_edit_dialog = Some(dialog);
                        return;
                    };
                    let offset = match &dialog.fields[index].widget {
                        BulkWidget::Choice { offset, .. } => offset.get(),
                        _ => 0,
                    };
                    if selected_row >= offset {
                        let label_index = selected_row - offset;
                        let count = match &dialog.fields[index].widget {
                            BulkWidget::Choice { labels, .. } => labels.len(),
                            _ => 0,
                        };
                        if label_index < count {
                            dialog.fields[index].draft = Some(BulkDraft::Choice(label_index));
                            if let BulkWidget::Choice { combo, .. } = &dialog.fields[index].widget {
                                ui[*combo].select(Some(selected_row));
                            }
                            refresh_untouched_fields(ui, &mut dialog, project);
                            refresh_message(ui, &mut dialog, project);
                            if let Some(row) = dialog.fields.get(index) {
                                set_row_state_after_edit(ui, row);
                            }
                        }
                    }
                }
            }
            BulkMsg::Enum { path, row } => {
                if let Some(index) = find_field_index(&dialog, &path) {
                    let Some(selected_row) = row else {
                        self.bulk_edit_dialog = Some(dialog);
                        return;
                    };
                    let offset = match &dialog.fields[index].widget {
                        BulkWidget::Enum { offset, .. } => offset.get(),
                        _ => 0,
                    };
                    if selected_row >= offset {
                        let variant_index = selected_row - offset;
                        let count = match &dialog.fields[index].widget {
                            BulkWidget::Enum { variants, .. } => variants.len(),
                            _ => 0,
                        };
                        if variant_index < count {
                            dialog.fields[index].draft = Some(BulkDraft::Enum(variant_index));
                            if let BulkWidget::Enum { combo, .. } = &dialog.fields[index].widget {
                                ui[*combo].select(Some(selected_row));
                            }
                            refresh_untouched_fields(ui, &mut dialog, project);
                            refresh_message(ui, &mut dialog, project);
                            if let Some(row) = dialog.fields.get(index) {
                                set_row_state_after_edit(ui, row);
                            }
                        }
                    }
                }
            }
            BulkMsg::OpenRef { path } => {
                if let Some(index) = find_field_index(&dialog, &path) {
                    let table = match &dialog.fields[index].widget {
                        BulkWidget::Ref { table, .. } => table.clone(),
                        _ => {
                            self.bulk_edit_dialog = Some(dialog);
                            return;
                        }
                    };
                    let entries = ref_entries(project, &table);
                    let mut rows = vec![PickRow::new("(none)")];
                    rows.extend(entries.iter().map(|(_, name)| PickRow::new(name.clone())));
                    let mut keys = vec![None];
                    keys.extend(entries.into_iter().map(|(key, _)| Some(key)));
                    ui[dialog.ref_pick].set_rows(rows);
                    ui[dialog.ref_pick].set_filter("");
                    let current = match &dialog.fields[index].draft {
                        Some(BulkDraft::Ref(key)) => key.clone(),
                        _ => None,
                    };
                    let selected = current
                        .and_then(|key| {
                            keys.iter()
                                .position(|candidate| candidate.as_ref() == Some(&key))
                        })
                        .unwrap_or(0);
                    ui[dialog.ref_pick].select(Some(selected));
                    let button = match &dialog.fields[index].widget {
                        BulkWidget::Ref { button, .. } => *button,
                        _ => unreachable!(),
                    };
                    ui.open_pick_list_below(dialog.ref_pick, button);
                    dialog.ref_session = Some(RefSession { path, table, keys });
                }
            }
            BulkMsg::RefPicked(index) => {
                let Some(session) = dialog.ref_session.take() else {
                    self.bulk_edit_dialog = Some(dialog);
                    return;
                };
                if let Some(key) = session.keys.get(index).cloned()
                    && let Some(field_index) = find_field_index(&dialog, &session.path)
                {
                    let display_name = match &key {
                        Some(key) => display::record_name(project, &session.table, key),
                        None => "(none)".to_owned(),
                    };
                    dialog.fields[field_index].draft = Some(BulkDraft::Ref(key));
                    if let BulkWidget::Ref { value, .. } = &dialog.fields[field_index].widget {
                        ui[*value].set_caption(display_name);
                    }
                    refresh_untouched_fields(ui, &mut dialog, project);
                    refresh_message(ui, &mut dialog, project);
                    if let Some(row) = dialog.fields.get(field_index) {
                        set_row_state_after_edit(ui, row);
                    }
                }
            }
            BulkMsg::RefCancelled => {
                dialog.ref_session = None;
            }
            BulkMsg::ClearEdits => {
                for row in &mut dialog.fields {
                    row.draft = None;
                    row.error_message.clear();
                    set_row_error(ui, row, None);
                }
                for combo in dialog.number_ops.values().copied() {
                    ui[combo].select(Some(0));
                }
                refresh_untouched_fields(ui, &mut dialog, project);
                refresh_message(ui, &mut dialog, project);
            }
            BulkMsg::Apply => {
                self.bulk_edit_dialog = Some(dialog);
                apply_changes(self, ui);
                return;
            }
            BulkMsg::Result(result) => {
                let _ = result;
                if ui[dialog.ref_pick].is_open() {
                    ui.close_pick_list(dialog.ref_pick);
                }
                ui.close(dialog.form);
                self.bulk_edit_dialog = None;
                return;
            }
        }
        self.bulk_edit_dialog = Some(dialog);
    }
}

fn ref_entries(project: &Project, table: &str) -> Vec<(Key, String)> {
    let mut out = Vec::new();
    match table {
        "maps" => {
            for key in project.map_documents.keys() {
                out.push((key.clone(), display::map_name(project, key)));
            }
        }
        "quests" => {
            for key in project.quests.keys() {
                out.push((key.clone(), display::quest_name(project, key)));
            }
        }
        _ => {
            if let Some(records) = project.tables.get(table) {
                for key in records.keys() {
                    out.push((key.clone(), display::record_name(project, table, key)));
                }
            }
        }
    }
    out.sort_by(|left, right| {
        left.1
            .to_lowercase()
            .cmp(&right.1.to_lowercase())
            .then_with(|| left.0.as_str().cmp(right.0.as_str()))
    });
    out
}
