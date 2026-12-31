//! The "Compare With" record picker: choose the other record (or map) of the
//! same table to compare with a record from the tree or an open tab.

use bevel::{
    BorderStyle, Button, Column, Edit, FormId, Handle, Label, ListItem, ListView, ModalResult, Ui,
};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;

use crate::app::App;
use crate::msg::{CompareMsg, Msg};
use crate::shell::status;

pub struct ComparePicker {
    pub form: FormId,
    #[allow(dead_code)] // inspected by picker tests
    pub filter_edit: Handle<Edit<Msg>>,
    pub list: Handle<ListView<Msg>>,
    pub ok: Handle<Button<Msg>>,
    pub table: String,
    pub left: Key,
    #[allow(dead_code)] // kept for picker tests
    pub left_name: String,
    pub rows: Vec<(Key, String)>,
    pub visible: Vec<usize>,
    pub selected: Option<usize>,
    pub filter: String,
}

pub(crate) fn show(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    table: &str,
    left: &Key,
) -> Result<ComparePicker, String> {
    let mut keys: Vec<Key> = if table == "maps" {
        project
            .map_documents
            .keys()
            .filter(|key| *key != left)
            .cloned()
            .collect()
    } else {
        project
            .tables
            .get(table)
            .map(|records| records.keys().filter(|key| *key != left).cloned().collect())
            .unwrap_or_default()
    };
    keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    let rows = if keys.is_empty() {
        Vec::new()
    } else {
        crate::display::record_choice_labels(project, table, &keys)
    };
    if rows.is_empty() {
        return Err("No other record to compare with".to_owned());
    }
    let left_name = crate::display::compare_side_name(project, table, left);
    let width = 440;
    let height = 380;
    let list_y = 82;
    let list_height = 222;
    let mut form = ui
        .form()
        .caption("Compare With")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Compare(CompareMsg::PickerClosed(result)));
    form.add(
        Label::new(format!("Choose a record to compare with {left_name}."))
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, 12, width - 28, 30),
    );
    form.add(Label::new("&Filter:").bounds(14, 54, 48, 14));
    let filter_edit = form.add(
        Edit::new("")
            .with_accessible_name("Filter records")
            .with_placeholder("Type to filter\u{2026}")
            .bounds(64, 50, width - 78, 21)
            .on_change(|text| Msg::Compare(CompareMsg::PickerFilter(text))),
    );
    let list = form.add(
        ListView::new()
            .with_accessible_name("Records to compare")
            .with_style(bevel::ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .column(Column::new("Record").with_width(width - 30))
            .bounds(12, list_y, width - 24, list_height)
            .on_change(|row| Msg::Compare(CompareMsg::PickerSelect(row)))
            .on_activate(|_| Msg::Compare(CompareMsg::PickerAccept)),
    );
    let ok = form.add(
        Button::new("&Compare")
            .default(true)
            .bounds(width - 14 - 88 - 8 - 78, height - 35, 88, 23)
            .on_click(Msg::Compare(CompareMsg::PickerAccept)),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23),
    );
    let form_id = form.id();
    let mut picker = ComparePicker {
        form: form_id,
        filter_edit,
        list,
        ok,
        table: table.to_owned(),
        left: left.clone(),
        left_name,
        rows,
        visible: Vec::new(),
        selected: None,
        filter: String::new(),
    };
    refresh(ui, &mut picker);
    ui.focus(filter_edit);
    Ok(picker)
}

fn refresh(ui: &mut Ui<Msg>, picker: &mut ComparePicker) {
    let query = picker.filter.trim().to_lowercase();
    picker.visible = picker
        .rows
        .iter()
        .enumerate()
        .filter(|(_, (_, label))| query.is_empty() || label.to_lowercase().contains(&query))
        .map(|(index, _)| index)
        .collect();
    let items: Vec<ListItem> = picker
        .visible
        .iter()
        .map(|&index| ListItem::new(picker.rows[index].1.clone()))
        .collect();
    ui[picker.list].set_items(items);
    if picker
        .selected
        .is_none_or(|row| row >= picker.visible.len())
    {
        picker.selected = (!picker.visible.is_empty()).then_some(0);
    }
    ui[picker.list].set_selected(picker.selected);
    ui[picker.ok].set_enabled(picker.selected.is_some());
}

pub(crate) fn filter(app: &mut App, ui: &mut Ui<Msg>, text: &str) {
    let Some(picker) = app.compare_pick.as_mut() else {
        return;
    };
    picker.filter = text.to_owned();
    refresh(ui, picker);
}

pub(crate) fn select(app: &mut App, ui: &mut Ui<Msg>, row: Option<usize>) {
    let Some(picker) = app.compare_pick.as_mut() else {
        return;
    };
    picker.selected = row.filter(|row| *row < picker.visible.len());
    if let Some(picker) = app.compare_pick.as_ref() {
        let enabled = picker.selected.is_some();
        ui[picker.ok].set_enabled(enabled);
    }
    let _ = ui;
}

fn chosen_key(picker: &ComparePicker) -> Option<Key> {
    let row = picker.selected?;
    let index = *picker.visible.get(row)?;
    picker.rows.get(index).map(|(key, _)| key.clone())
}

pub(crate) fn accept(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(picker) = app.compare_pick.take() else {
        return;
    };
    ui.close(picker.form);
    let Some(right) = chosen_key(&picker) else {
        status::set_message(ui, app.status, "Choose a record to compare with");
        return;
    };
    app.open_compare_pair(ui, &picker.table, picker.left.clone(), right);
}

pub(crate) fn closed(app: &mut App, ui: &mut Ui<Msg>, result: ModalResult) {
    let Some(picker) = app.compare_pick.take() else {
        return;
    };
    ui.close(picker.form);
    if result == ModalResult::Ok {
        let Some(right) = chosen_key(&picker) else {
            return;
        };
        app.open_compare_pair(ui, &picker.table, picker.left.clone(), right);
    }
}
