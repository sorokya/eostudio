//! Modal string picker: searches the project's string table entries by their
//! real words and assigns one to a label or button text property.

use bevel::{
    BorderStyle, Button, Edit, FormId, Label, ListItem, ListView, ListViewStyle, ModalResult, Ui,
};

use eostudio_core::gui::GuiData;
use eostudio_core::project::Project;

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{GuiMsg, Msg};

const WIDTH: i32 = 560;
const HEIGHT: i32 = 420;

#[derive(Debug)]
pub struct StringPicker {
    pub form: FormId,
    pub doc: DocKey,
    pub part: String,
    pub field: String,
    pub list: bevel::Handle<ListView<Msg>>,
    pub preview: bevel::Handle<Label>,
    pub use_button: bevel::Handle<Button<Msg>>,
    pub entries: Vec<(String, String, String)>,
    pub visible: Vec<usize>,
    pub selected: Option<usize>,
    pub filter: String,
    pub current: Option<String>,
}

fn entries(project: &Project, data: &GuiData) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = data
        .texts
        .iter()
        .map(|(key, text)| {
            let words = super::content::string_words(project, data, key)
                .unwrap_or_else(|| "(empty)".to_owned());
            let table = crate::strings_doc::edf_title_from_schema(
                Some(project),
                &format!("dat{:03}", text.table),
            );
            let group = key
                .split_once('.')
                .map(|(group, _)| crate::display::title_case_label(group))
                .unwrap_or_else(|| "Text".to_owned());
            (key.clone(), words, format!("{table} \u{00b7} {group}"))
        })
        .collect();
    out.sort_by_key(|(_, words, _)| words.to_lowercase());
    out
}

pub(crate) fn show(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    doc: DocKey,
    part: String,
    field: String,
    current: Option<&str>,
) -> Option<StringPicker> {
    let data = project.gui_data();
    let entries = entries(project, &data);
    let mut form = ui
        .form()
        .caption("Choose String")
        .client_size(WIDTH, HEIGHT)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|_| Msg::Gui(GuiMsg::StringPickerClosed));
    form.add(
        Label::new("Pick a line from the client's string tables.")
            .show_accel_char(false)
            .bounds(12, 10, WIDTH - 24, 16),
    );
    form.add(
        Label::new("Search:")
            .show_accel_char(false)
            .bounds(12, 36, 48, 15),
    );
    let search = form.add(
        Edit::new("")
            .with_placeholder("Search words\u{2026}")
            .with_accessible_name("Search strings")
            .bounds(62, 32, WIDTH - 74, 21)
            .on_change(|text| Msg::Gui(GuiMsg::StringPickerFilter(text))),
    );
    let list = form.add(
        ListView::new()
            .with_accessible_name("Strings")
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .column(bevel::Column::new("Words").with_width(WIDTH - 24 - 150))
            .column(bevel::Column::new("Source").with_width(150))
            .bounds(12, 62, WIDTH - 24, 282)
            .on_change(|row| Msg::Gui(GuiMsg::StringPickerSelect(row)))
            .on_activate(|_| Msg::Gui(GuiMsg::StringPickerAccept)),
    );
    let preview = form.add(
        Label::new("")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(12, HEIGHT - 66, WIDTH - 24, 30),
    );
    let use_button = form.add(
        Button::new("Use String")
            .default(true)
            .with_accessible_name("Use the selected string")
            .bounds(WIDTH - 192, HEIGHT - 36, 100, 23)
            .on_click(Msg::Gui(GuiMsg::StringPickerAccept)),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(WIDTH - 84, HEIGHT - 36, 70, 23),
    );
    let form_id = form.id();
    let mut picker = StringPicker {
        form: form_id,
        doc,
        part,
        field,
        list,
        preview,
        use_button,
        entries,
        visible: Vec::new(),
        selected: None,
        filter: String::new(),
        current: current.map(str::to_owned),
    };
    refresh(&mut picker, ui);
    ui.focus(search);
    Some(picker)
}

pub(crate) fn refresh(picker: &mut StringPicker, ui: &mut Ui<Msg>) {
    let query = picker.filter.trim().to_lowercase();
    picker.visible = picker
        .entries
        .iter()
        .enumerate()
        .filter(|(_, (key, words, source))| {
            query.is_empty()
                || words.to_lowercase().contains(&query)
                || key.to_lowercase().contains(&query)
                || source.to_lowercase().contains(&query)
        })
        .map(|(index, _)| index)
        .collect();
    let items: Vec<ListItem> = picker
        .visible
        .iter()
        .map(|index| {
            let (_, words, source) = &picker.entries[*index];
            ListItem::new(words.clone()).subitem(source.clone())
        })
        .collect();
    ui[picker.list].set_items(items);
    if picker
        .selected
        .is_none_or(|row| row >= picker.visible.len())
    {
        picker.selected = picker.current.as_ref().and_then(|current| {
            picker
                .visible
                .iter()
                .position(|index| &picker.entries[*index].0 == current)
        });
        if picker.selected.is_none() && !picker.visible.is_empty() {
            picker.selected = Some(0);
        }
    }
    ui[picker.list].set_selected(picker.selected);
    let chosen = picker.selected.and_then(|row| picker.visible.get(row));
    ui[picker.use_button].set_enabled(chosen.is_some());
    let text = chosen
        .map(|index| {
            let (_, words, source) = &picker.entries[*index];
            format!("{words} · {source}")
        })
        .unwrap_or_else(|| "No matching strings".to_owned());
    ui[picker.preview].set_caption(text);
}

pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: GuiMsg) {
    let Some(_project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    match message {
        GuiMsg::StringPickerFilter(text) => {
            if let Some(picker) = app.gui_string_picker.as_mut() {
                picker.filter = text;
                picker.selected = None;
                refresh(picker, ui);
            }
        }
        GuiMsg::StringPickerSelect(row) => {
            if let Some(picker) = app.gui_string_picker.as_mut() {
                picker.selected = row;
                refresh(picker, ui);
            }
        }
        GuiMsg::StringPickerAccept => {
            let Some(picker) = app.gui_string_picker.take() else {
                return;
            };
            ui.close(picker.form);
            let Some(row) = picker.selected else {
                return;
            };
            let Some(index) = picker.visible.get(row).copied() else {
                return;
            };
            let Some((text_key, _, _)) = picker.entries.get(index).cloned() else {
                return;
            };
            let value = format!("{{text:{text_key}}}");
            let field = if picker.field == "caption" {
                eostudio_core::gui::ElementField::Caption(Some(value))
            } else {
                eostudio_core::gui::ElementField::Text(Some(value))
            };
            let DocKey::GuiScreen(screen) = picker.doc.clone() else {
                return;
            };
            let edit = eostudio_core::gui::GuiEdit::ChangeField {
                screen,
                element: picker.part,
                value: field,
            };
            if let Err(error) = super::apply_gui_edits(
                app,
                ui,
                &picker.doc,
                "Pick String",
                vec![edit],
                Vec::new(),
                false,
            ) {
                crate::shell::status::set_message(ui, app.status, error);
            }
        }
        GuiMsg::StringPickerClosed => {
            if let Some(picker) = app.gui_string_picker.take() {
                ui.close(picker.form);
            }
        }
        _ => {}
    }
}
