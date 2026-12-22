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
    FormId, GroupBox, Handle, Label, ListItem, ListView, ModalResult, PickList, PickRow, ScrollBox,
    Ui,
};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldRef, FieldType, Role, Schema};

use crate::app::App;
use crate::display;
use crate::msg::{BulkMsg, Msg};
use crate::shell::status;

const DIALOG_WIDTH: i32 = 920;
const DIALOG_HEIGHT: i32 = 620;
const ROW_HEIGHT: i32 = 44;
const LIST_COLUMN_WIDTH: i32 = 250;
const MIXED_TEXT: &str = "(multiple values)";

/// The pending user value for one bulk-edited field.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BulkDraft {
    Int(String),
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
    pub list: Handle<ListView<Msg>>,
    pub count_label: Handle<Label>,
    pub fields: Vec<BulkFieldRow>,
    pub message: Handle<Label>,
    pub clear_button: Handle<Button<Msg>>,
    pub ok_button: Handle<Button<Msg>>,
    pub ref_pick: Handle<PickList<Msg>>,
    ref_session: Option<RefSession>,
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
        Edit::new("")
            .accessible_name("Filter records")
            .placeholder("Filter records\u{2026}")
            .bounds(12, 46, 268, 21)
            .on_change(|text| Msg::Bulk(BulkMsg::Filter(text))),
    );
    let list = form.add_to(
        left_group,
        ListView::new()
            .accessible_name("Records to edit")
            .row_select(true)
            .show_header(false)
            .column(Column::new("Record").width(LIST_COLUMN_WIDTH))
            .multi_select(false)
            .bounds(12, 72, 268, 336)
            .on_toggle(|row, checked| Msg::Bulk(BulkMsg::ToggleRow { row, checked })),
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
    let scroll = form.add_to(right_group, ScrollBox::new().bounds(12, 28, 568, 418));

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
    let form_id = form.id();

    let mut dialog = BulkEditDialog {
        form: form_id,
        table: table.to_owned(),
        schema,
        records,
        shown: Vec::new(),
        selected: BTreeSet::new(),
        filter_text: String::new(),
        filter,
        list,
        count_label,
        fields: Vec::new(),
        message,
        clear_button,
        ok_button,
        ref_pick,
        ref_session: None,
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
                .bounds(6, y + 3, 166, 14),
        );
        let widget = match kind {
            BulkKind::Int => {
                let edit = ui.add(
                    scroll,
                    Edit::new("")
                        .accessible_name(full_label.clone())
                        .hint(help.clone())
                        .bounds(178, y, 270, 21)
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
                        .bounds(178, y, 270, 21)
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
                        .bounds(178, y + 2, 270, 17)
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
                        .bounds(178, y + 2, 270, 17)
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
                        .bounds(178, y, 270, 21)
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
                        .bounds(178, y, 270, 21)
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
                        .bounds(178, y + 3, 184, 14),
                );
                let button = ui.add(
                    scroll,
                    Button::new("Choose\u{2026}")
                        .accessible_name(format!("Choose {full_label}"))
                        .hint(format!("Choose the {full_label} for all chosen records"))
                        .bounds(370, y, 78, 21)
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
                .bounds(456, y + 3, 100, 14),
        );
        let error = ui.add(
            scroll,
            Label::new("")
                .show_accel_char(false)
                .text_color(ColorRole::ErrorText)
                .bounds(178, y + 23, 376, 14)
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

    ui[list].set_items(
        dialog
            .records
            .iter()
            .map(|(_, name)| ListItem::new(name).checked(false)),
    );
    dialog.shown = (0..dialog.records.len()).collect();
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

fn rebuild_list(ui: &mut Ui<Msg>, dialog: &mut BulkEditDialog) {
    let query = dialog.filter_text.to_lowercase();
    dialog.shown = dialog
        .records
        .iter()
        .enumerate()
        .filter(|(_, (_, name))| query.is_empty() || name.to_lowercase().contains(&query))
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

/// The selected records to which `field` applies.
fn applicable_keys(project: &Project, table: &str, field: &Field, keys: &[Key]) -> Vec<Key> {
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    keys.iter()
        .filter(|key| {
            records
                .get(*key)
                .is_some_and(|record| field.applies_to(record))
        })
        .cloned()
        .collect()
}

enum CommonValue {
    Uniform(Value),
    Mixed,
}

fn common_value(
    project: &Project,
    table: &str,
    field: &Field,
    keys: &[Key],
) -> Option<CommonValue> {
    let records = project.tables.get(table)?;
    let mut first: Option<Value> = None;
    let mut mixed = false;
    for key in keys {
        let value = records
            .get(key)
            .and_then(|record| record.get(&field.name))
            .cloned()?;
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

fn refresh_untouched_fields(ui: &mut Ui<Msg>, dialog: &mut BulkEditDialog, project: &Project) {
    let keys = selected_keys(dialog);
    let table = dialog.table.clone();
    for row in &mut dialog.fields {
        let applicable = applicable_keys(project, &table, &row.field, &keys);
        let active = !applicable.is_empty();
        set_widget_enabled(ui, &row.widget, active);
        if row.draft.is_some() {
            if !active && !keys.is_empty() {
                set_state(ui, row, "Not used");
            } else if row.error_message.is_empty() {
                set_state(ui, row, "Changed");
            }
            continue;
        }
        if keys.is_empty() || !active {
            // Clear the visible value/placeholder for an inactive row and show
            // why it cannot be edited.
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
        let common = common_value(project, &table, &row.field, &applicable);
        match &row.widget {
            BulkWidget::Int { edit } => match common {
                Some(CommonValue::Uniform(Value::Int(number))) => {
                    ui[*edit].set_text(number.to_string());
                    ui[*edit].set_placeholder("");
                    set_state(ui, row, "");
                }
                Some(CommonValue::Uniform(Value::Ref(reference))) => {
                    ui[*edit].set_text(ref_display(project, &table, &Value::Ref(reference)));
                    ui[*edit].set_placeholder("");
                    set_state(ui, row, "");
                }
                _ => {
                    ui[*edit].set_text("");
                    ui[*edit].set_placeholder(MIXED_TEXT);
                    set_state(ui, row, MIXED_TEXT);
                }
            },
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

fn draft_value(row: &BulkFieldRow, draft: &BulkDraft) -> Result<Value, String> {
    match draft {
        BulkDraft::Int(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Err("Enter a whole number.".to_owned());
            }
            trimmed
                .parse::<i64>()
                .map(Value::Int)
                .map_err(|_| format!("`{trimmed}` is not a whole number."))
        }
        BulkDraft::Str(text) => Ok(Value::Str(text.clone())),
        BulkDraft::Bool(flag) => Ok(Value::Bool(*flag)),
        BulkDraft::IntCheckbox(flag) => Ok(Value::Int(i64::from(*flag))),
        BulkDraft::Choice(index) => match &row.widget {
            BulkWidget::Choice { .. } => Ok(Value::Int(*index as i64)),
            _ => Err("Choose one of the listed options.".to_owned()),
        },
        BulkDraft::Enum(index) => match &row.widget {
            BulkWidget::Enum { variants, .. } => variants
                .get(*index)
                .cloned()
                .map(Value::Enum)
                .ok_or_else(|| "Choose one of the listed options.".to_owned()),
            _ => Err("Choose one of the listed options.".to_owned()),
        },
        BulkDraft::Ref(key) => Ok(Value::Ref(match key {
            Some(key) => RefValue::Key(key.clone()),
            None => RefValue::None,
        })),
    }
}

/// Parses and validates a row's draft against every applicable selected record.
/// Returns the new value, or a plain error message.
fn validate_row_draft(
    project: &Project,
    table: &str,
    keys: &[Key],
    row: &BulkFieldRow,
) -> Result<Value, String> {
    let Some(draft) = &row.draft else {
        return Err("No value set.".to_owned());
    };
    let value = draft_value(row, draft)?;
    let applicable = applicable_keys(project, table, &row.field, keys);
    for key in applicable {
        let target = RecordRef::new(table.to_owned(), key);
        if let Err(error) = edit::validate_value(project, &target, &row.path, &value) {
            let message = match error {
                edit::EditError::InvalidValue { reason, .. } => reason,
                other => other.to_string(),
            };
            return Err(message);
        }
    }
    Ok(value)
}

fn refresh_message(ui: &mut Ui<Msg>, dialog: &mut BulkEditDialog, project: &Project) {
    let keys = selected_keys(dialog);
    let table = dialog.table.clone();
    let mut any_error = false;
    let mut changed_pairs = 0usize;
    let mut changed_keys: BTreeSet<Key> = BTreeSet::new();
    let mut changed_fields = 0usize;
    let mut errors: Vec<Option<String>> = Vec::with_capacity(dialog.fields.len());
    for row in &dialog.fields {
        if let Some(draft) = &row.draft {
            let value = match draft_value(row, draft) {
                Ok(value) => value,
                Err(message) => {
                    errors.push(Some(message));
                    any_error = true;
                    continue;
                }
            };
            let applicable = applicable_keys(project, &table, &row.field, &keys);
            let mut row_changes = 0usize;
            let mut validation_error = None;
            for key in &applicable {
                let target = RecordRef::new(table.clone(), key.clone());
                if let Err(error) = edit::validate_value(project, &target, &row.path, &value) {
                    let message = match error {
                        edit::EditError::InvalidValue { reason, .. } => reason,
                        other => other.to_string(),
                    };
                    validation_error = Some(message);
                    break;
                }
                let old = project
                    .tables
                    .get(&table)
                    .and_then(|records| records.get(key))
                    .and_then(|record| record.get(&row.field.name).cloned());
                if old.as_ref() != Some(&value) {
                    row_changes += 1;
                    changed_keys.insert(key.clone());
                }
            }
            if let Some(message) = validation_error {
                errors.push(Some(message));
                any_error = true;
                continue;
            }
            errors.push(None);
            if row_changes > 0 {
                changed_pairs += row_changes;
                changed_fields += 1;
            }
        } else {
            errors.push(None);
        }
    }
    for (row, error) in dialog.fields.iter_mut().zip(errors) {
        row.error_message = error.clone().unwrap_or_default();
        set_row_error(ui, row, error);
    }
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
            changed_keys.len(),
            if changed_keys.len() == 1 { "" } else { "s" }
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
    let mut commands = Vec::new();
    let mut applied_fields = 0usize;
    let mut changed_keys: BTreeSet<Key> = BTreeSet::new();
    // Working record snapshots so several bulk rows on the same record see
    // earlier changes (and their polymorphic dependents) in order, like the
    // single-record editor.
    let mut working: BTreeMap<Key, Record> = BTreeMap::new();
    let project = app.open.as_ref().map(|open| open.project.clone());
    let Some(project_arc) = project else {
        ui.close(dialog.form);
        return;
    };
    let project = project_arc.as_ref();
    let mut error_row = None;
    if keys.is_empty() {
        ui[dialog.message].set_caption("Choose one or more records on the left.".to_owned());
        app.bulk_edit_dialog = Some(dialog);
        return;
    }
    for (index, row) in dialog.fields.iter().enumerate() {
        let Some(draft) = &row.draft else {
            continue;
        };
        let value = match validate_row_draft(project, &table, &keys, row) {
            Ok(value) => value,
            Err(message) => {
                set_row_error(ui, row, Some(message.clone()));
                error_row = Some((index, message));
                break;
            }
        };
        let applicable = applicable_keys(project, &table, &row.field, &keys);
        let mut row_changed = false;
        for key in applicable {
            let Some(base) = project
                .tables
                .get(&table)
                .and_then(|records| records.get(&key))
                .cloned()
            else {
                continue;
            };
            let record = working.entry(key.clone()).or_insert(base);
            let Some(old) = record.get(&row.field.name).cloned() else {
                continue;
            };
            if old == value {
                continue;
            }
            let target = RecordRef::new(table.clone(), key.clone());
            let dependents = edit::polymorphic_dependent_changes_for(
                project, &target, record, &row.path, &value,
            );
            row_changed = true;
            changed_keys.insert(key);
            record.insert(row.field.name.clone(), value.clone());
            commands.push(Command::SetValue {
                target: target.clone(),
                path: row.path.clone(),
                old,
                new: value.clone(),
            });
            for (dependent_path, dependent_new) in dependents {
                let Some(dependent_old) = record.get(dependent_path.as_str()).cloned() else {
                    continue;
                };
                if dependent_old == dependent_new {
                    continue;
                }
                record.insert(dependent_path.as_str().to_owned(), dependent_new.clone());
                commands.push(Command::SetValue {
                    target: target.clone(),
                    path: dependent_path,
                    old: dependent_old,
                    new: dependent_new,
                });
            }
        }
        if row_changed {
            applied_fields += 1;
        }
        let _ = draft;
    }
    if let Some((index, message)) = error_row {
        if let Some(row) = dialog.fields.get(index) {
            set_row_error(ui, row, Some(message));
        }
        ui[dialog.message].set_caption("Fix the highlighted field before applying.".to_owned());
        app.bulk_edit_dialog = Some(dialog);
        return;
    }
    if commands.is_empty() {
        ui[dialog.message].set_caption("No changes to apply.".to_owned());
        app.bulk_edit_dialog = Some(dialog);
        return;
    }
    let command = Command::Composite(commands);
    if let Err(error) = command.validate(project) {
        let message = match error {
            edit::EditError::InvalidValue { reason, .. } => reason,
            other => other.to_string(),
        };
        ui[dialog.message].set_caption(message);
        app.bulk_edit_dialog = Some(dialog);
        return;
    }
    let changed_count = changed_keys.len();
    if ui[dialog.ref_pick].is_open() {
        ui.close_pick_list(dialog.ref_pick);
    }
    ui.close(dialog.form);
    let changed_fields = applied_fields;
    // Apply on the project undo stack as one composite step. SetValue
    // commands do not need the heavier project-effect document rebuild;
    // update() refreshes open editors after the revision changes, and the
    // affected tree rows and validation are refreshed here.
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
                "Updated {changed_count} {plural} ({changed_fields} field{}) in one undo step",
                if changed_fields == 1 { "" } else { "s" }
            );
            if let Some(open) = app.open.as_ref() {
                let project = open.project.clone();
                for key in &changed_keys {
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
}

impl App {
    pub(crate) fn open_bulk_edit_dialog(&mut self, ui: &mut Ui<Msg>, table: &str) {
        if self.bulk_edit_dialog.is_some() {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            status::set_message(ui, self.status, "No project open");
            return;
        };
        let Some(dialog) = show_bulk_edit_dialog(ui, self.form, table, &open.project) else {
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
                rebuild_list(ui, &mut dialog);
            }
            BulkMsg::ToggleRow { row, checked } => {
                if let Some(&index) = dialog.shown.get(row) {
                    if checked {
                        dialog.selected.insert(index);
                    } else {
                        dialog.selected.remove(&index);
                    }
                    let list = dialog.list;
                    ui[list].set_row_checked(row, checked);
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
            BulkMsg::IntText { path, text } => {
                if let Some(index) = find_field_index(&dialog, &path) {
                    let row = &mut dialog.fields[index];
                    row.draft = Some(BulkDraft::Int(text));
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
