//! Searchable value and action choosers with descriptions and a small form to
//! make a project value or action.

use bevel::{
    BorderStyle, Button, ComboBox, Edit, FormId, GroupBox, Handle, Label, ListItem, ListView,
    ListViewStyle, ModalResult, Ui,
};
use eostudio_core::gui::{Element, ElementField, ElementKind, GuiData, GuiEdit, ValueType};

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{ChooserMsg, GuiMsg, Msg};
use crate::shell::status;

use super::{GuiFileChange, create};

const VALUE_TYPES: [&str; 8] = [
    "Text", "Number", "Flag", "Choice", "Color", "Graphic", "Figure", "List",
];
const VALUE_TYPE_NAMES: [ValueType; 8] = [
    ValueType::Text,
    ValueType::Number,
    ValueType::Flag,
    ValueType::Choice,
    ValueType::Color,
    ValueType::Graphic,
    ValueType::Figure,
    ValueType::List,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChooserKind {
    Value,
    Action,
}

#[derive(Debug, Clone)]
pub struct ChooserEntry {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub description: String,
    pub builtin: bool,
}

pub struct GuiChooser {
    pub form: FormId,
    pub kind: ChooserKind,
    pub doc: DocKey,
    pub part: String,
    pub slot: u8,
    pub filter: String,
    pub entries: Vec<ChooserEntry>,
    pub visible: Vec<usize>,
    pub selected: Option<usize>,
    pub new_name: String,
    pub new_name_touched: bool,
    pub new_kind: usize,
    pub new_sample: String,
    pub new_description: String,
    pub list: Handle<ListView<Msg>>,
    pub description_label: Handle<Label>,
    pub search: Handle<Edit<Msg>>,
    pub new_name_edit: Handle<Edit<Msg>>,
    pub type_label: Handle<Label>,
    pub type_combo: Handle<ComboBox<Msg>>,
    pub sample_label: Handle<Label>,
    pub sample_edit: Handle<Edit<Msg>>,
    pub new_description_edit: Handle<Edit<Msg>>,
    pub create_button: Handle<Button<Msg>>,
    pub use_button: Handle<Button<Msg>>,
    pub delete_button: Handle<Button<Msg>>,
    pub validation: Handle<Label>,
}

fn value_label(value: &eostudio_core::gui::ValueDef) -> String {
    if value.name.trim().is_empty() {
        crate::display::humanize_slug(&value.key.replace(['.', '_', '-'], " "))
    } else {
        value.name.clone()
    }
}

fn action_label(action: &eostudio_core::gui::ActionDef) -> String {
    if action.name.trim().is_empty() {
        crate::display::humanize_slug(&action.key.replace(['.', '_', '-'], " "))
    } else {
        action.name.clone()
    }
}

fn value_kind_label(kind: ValueType) -> &'static str {
    match kind {
        ValueType::Text => "Text",
        ValueType::Number => "Number",
        ValueType::Flag => "Yes or No",
        ValueType::Choice => "Choice",
        ValueType::Color => "Color",
        ValueType::Graphic => "Picture",
        ValueType::Figure => "Character",
        ValueType::List => "List",
    }
}

fn entries_for(data: &GuiData, builtin: &GuiData, kind: ChooserKind) -> Vec<ChooserEntry> {
    let mut entries = match kind {
        ChooserKind::Value => data
            .values
            .values()
            .map(|value| ChooserEntry {
                key: value.key.clone(),
                name: value_label(value),
                kind: value_kind_label(value.kind).to_owned(),
                description: value.description.clone(),
                builtin: builtin.values.contains_key(&value.key),
            })
            .collect::<Vec<_>>(),
        ChooserKind::Action => data
            .actions
            .values()
            .map(|action| ChooserEntry {
                key: action.key.clone(),
                name: action_label(action),
                kind: "Action".to_owned(),
                description: action.description.clone(),
                builtin: builtin.actions.contains_key(&action.key),
            })
            .collect::<Vec<_>>(),
    };
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    entries
}

pub(crate) fn open(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    part: String,
    kind: ChooserKind,
    slot: u8,
    current: Option<&str>,
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let builtin = super::builtin_for(&project);
    let entries = entries_for(&data, builtin, kind);
    let width = 720;
    let height = 506;
    let is_value = kind == ChooserKind::Value;
    let title = if is_value {
        "Choose Value"
    } else {
        "Choose Action"
    };
    let mut form = ui
        .form()
        .caption(title)
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(|result| Msg::Gui(GuiMsg::Chooser(ChooserMsg::Closed(result))));
    form.add(
        Label::new(if is_value {
            "Pick a value by its plain name, or make a project value of your own."
        } else {
            "Pick an action by its plain name, or make a project action of your own."
        })
        .show_accel_char(false)
        .bounds(12, 12, width - 24, 16),
    );
    form.add(Label::new("&Search:").bounds(12, 42, 52, 14));
    let search = form.add(
        Edit::new("")
            .with_placeholder(if is_value {
                "Search values\u{2026}"
            } else {
                "Search actions\u{2026}"
            })
            .with_accessible_name("Search")
            .bounds(66, 38, width - 78, 21)
            .on_change(|text| Msg::Gui(GuiMsg::Chooser(ChooserMsg::Filter(text)))),
    );
    let list = form.add(
        ListView::new()
            .with_accessible_name(if is_value { "Values" } else { "Actions" })
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .column(bevel::Column::new("Name").with_width(220))
            .column(bevel::Column::new("Type").with_width(100))
            .column(bevel::Column::new("Description").with_width(width - 24 - 17 - 320 - 6))
            .bounds(12, 66, width - 24, 190)
            .on_change(|row| Msg::Gui(GuiMsg::Chooser(ChooserMsg::Select(row))))
            .on_activate(|_| Msg::Gui(GuiMsg::Chooser(ChooserMsg::Use))),
    );
    let description_label = form.add(
        Label::new("")
            .show_accel_char(false)
            .auto_size(false)
            .word_wrap(true)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(14, 262, width - 28, 56),
    );
    let own_group = form.add(
        GroupBox::new(if is_value {
            "Make Your Own Value"
        } else {
            "Make Your Own Action"
        })
        .bounds(12, 324, width - 24, 124),
    );
    form.add_to(own_group, Label::new("&Name:").bounds(12, 22, 48, 14));
    let new_name_edit = form.add_to(
        own_group,
        Edit::new("")
            .with_accessible_name("Own name")
            .max_length(64)
            .bounds(64, 18, 264, 21)
            .on_change(|text| Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewName(text)))),
    );
    let type_label = form.add_to(
        own_group,
        Label::new("T&ype:")
            .visible(is_value)
            .bounds(12, 50, 48, 14),
    );
    let type_combo = form.add_to(
        own_group,
        ComboBox::new()
            .with_accessible_name("Own value type")
            .visible(is_value)
            .items(VALUE_TYPES.to_vec())
            .bounds(64, 46, 140, 21)
            .on_change(|row| Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewKind(row.unwrap_or(0))))),
    );
    let sample_label = form.add_to(
        own_group,
        Label::new("Sa&mple:")
            .visible(is_value)
            .bounds(222, 50, 62, 14),
    );
    let sample_edit = form.add_to(
        own_group,
        Edit::new("")
            .with_accessible_name("Own sample")
            .visible(is_value)
            .bounds(286, 46, width - 320, 21)
            .on_change(|text| Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewSample(text)))),
    );
    form.add_to(
        own_group,
        Label::new("Descr&iption:").bounds(12, 78, 80, 14),
    );
    let new_description_edit = form.add_to(
        own_group,
        Edit::new("")
            .with_accessible_name("Own description")
            .bounds(102, 74, width - 24 - 12 - 88 - 12 - 102 - 8, 21)
            .on_change(|text| Msg::Gui(GuiMsg::Chooser(ChooserMsg::NewDescription(text)))),
    );
    let create_button = form.add_to(
        own_group,
        Button::new(if is_value {
            "Create Value"
        } else {
            "Create Action"
        })
        .with_accessible_name(if is_value {
            "Create the new value"
        } else {
            "Create the new action"
        })
        .bounds(width - 24 - 12 - 88, 73, 92, 23)
        .on_click(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Create))),
    );
    let validation = form.add_to(
        own_group,
        Label::new("")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::ErrorText)
            .bounds(12, 104, width - 60, 16),
    );
    let delete_button = form.add(
        Button::new("Delete")
            .with_accessible_name("Delete the selected item")
            .bounds(12, height - 35, 78, 23)
            .on_click(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Delete))),
    );
    let use_button = form.add(
        Button::new(if is_value { "Use Value" } else { "Use Action" })
            .default(true)
            .with_accessible_name(if is_value {
                "Use the selected value"
            } else {
                "Use the selected action"
            })
            .bounds(width - 12 - 92 - 8 - 78, height - 35, 92, 23)
            .on_click(Msg::Gui(GuiMsg::Chooser(ChooserMsg::Use))),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 35, 78, 23),
    );
    let form_id = form.id();
    let mut chooser = GuiChooser {
        form: form_id,
        kind,
        doc,
        part,
        slot,
        filter: String::new(),
        entries,
        visible: Vec::new(),
        selected: None,
        new_name: String::new(),
        new_name_touched: false,
        new_kind: 0,
        new_sample: String::new(),
        new_description: String::new(),
        list,
        description_label,
        search,
        new_name_edit,
        type_label,
        type_combo,
        sample_label,
        sample_edit,
        new_description_edit,
        create_button,
        use_button,
        delete_button,
        validation,
    };
    chooser.selected =
        current.and_then(|key| chooser.entries.iter().position(|entry| entry.key == key));
    refresh(&mut chooser, ui);
    ui.focus(search);
    app.gui_chooser = Some(chooser);
}

fn refresh(chooser: &mut GuiChooser, ui: &mut Ui<Msg>) {
    let query = chooser.filter.trim().to_lowercase();
    chooser.visible = chooser
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            query.is_empty()
                || entry.name.to_lowercase().contains(&query)
                || entry.kind.to_lowercase().contains(&query)
                || entry.description.to_lowercase().contains(&query)
        })
        .map(|(index, _)| index)
        .collect();
    let items: Vec<ListItem> = chooser
        .visible
        .iter()
        .map(|index| {
            let entry = &chooser.entries[*index];
            ListItem::new(entry.name.clone())
                .subitem(entry.kind.clone())
                .subitem(entry.description.clone())
        })
        .collect();
    ui[chooser.list].set_items(items);
    if chooser
        .selected
        .is_none_or(|row| row >= chooser.visible.len())
    {
        chooser.selected = (!chooser.visible.is_empty()).then_some(0);
    }
    ui[chooser.list].set_selected(chooser.selected);
    let description = chooser
        .selected
        .and_then(|row| chooser.visible.get(row))
        .and_then(|index| chooser.entries.get(*index))
        .map(|entry| {
            if entry.description.trim().is_empty() {
                format!("{} \u{00b7} {}", entry.name, entry.kind)
            } else {
                format!(
                    "{} \u{00b7} {}\n{}",
                    entry.name, entry.kind, entry.description
                )
            }
        })
        .unwrap_or_else(|| "Choose an entry in the list.".to_owned());
    ui[chooser.description_label].set_caption(description);
    let is_value = chooser.kind == ChooserKind::Value;
    ui[chooser.type_label].set_visible(is_value);
    ui[chooser.type_combo].set_visible(is_value);
    ui[chooser.type_combo].set_selected(Some(chooser.new_kind.min(VALUE_TYPES.len() - 1)));
    ui[chooser.sample_label].set_visible(is_value);
    ui[chooser.sample_edit].set_visible(is_value);
    ui[chooser.use_button].set_enabled(chooser.selected.is_some());
    let selected_builtin = chooser
        .selected
        .and_then(|row| chooser.visible.get(row))
        .and_then(|index| chooser.entries.get(*index))
        .is_some_and(|entry| entry.builtin);
    ui[chooser.delete_button].set_enabled(chooser.selected.is_some() && !selected_builtin);
    let name_missing = chooser.new_name.trim().is_empty();
    ui[chooser.create_button].set_enabled(!name_missing);
    let name_error =
        (chooser.new_name_touched && name_missing).then_some("Enter a name for your own entry.");
    ui[chooser.validation].set_caption(name_error.unwrap_or("").to_owned());
}

pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: GuiMsg) {
    let GuiMsg::Chooser(message) = message else {
        return;
    };
    match message {
        ChooserMsg::Closed(result) => {
            if let Some(chooser) = app.gui_chooser.take() {
                ui.close(chooser.form);
            }
            let _ = result;
        }
        ChooserMsg::Filter(text) => {
            if let Some(chooser) = app.gui_chooser.as_mut() {
                chooser.filter = text;
                chooser.selected = None;
                refresh(chooser, ui);
            }
        }
        ChooserMsg::Select(row) => {
            if let Some(chooser) = app.gui_chooser.as_mut() {
                chooser.selected = row.filter(|row| *row < chooser.visible.len());
                refresh(chooser, ui);
            }
        }
        ChooserMsg::NewName(text) => {
            if let Some(chooser) = app.gui_chooser.as_mut() {
                chooser.new_name = text;
                chooser.new_name_touched = true;
                refresh(chooser, ui);
            }
        }
        ChooserMsg::NewKind(index) => {
            if let Some(chooser) = app.gui_chooser.as_mut() {
                chooser.new_kind = index.min(VALUE_TYPES.len() - 1);
                refresh(chooser, ui);
            }
        }
        ChooserMsg::NewSample(text) => {
            if let Some(chooser) = app.gui_chooser.as_mut() {
                chooser.new_sample = text;
            }
        }
        ChooserMsg::NewDescription(text) => {
            if let Some(chooser) = app.gui_chooser.as_mut() {
                chooser.new_description = text;
            }
        }
        ChooserMsg::Create => {
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            let Some(chooser) = app.gui_chooser.as_ref() else {
                return;
            };
            let name = chooser.new_name.trim().to_owned();
            if name.is_empty() {
                status::set_message(ui, app.status, "Enter a name first");
                return;
            }
            let data = project.gui_data();
            let builtin = super::builtin_for(&project);
            let kind = chooser.kind;
            let new_kind = chooser.new_kind;
            let new_sample = chooser.new_sample.clone();
            let new_description = chooser.new_description.clone();
            let search_edit = chooser.search;
            let name_edit = chooser.new_name_edit;
            let sample_edit = chooser.sample_edit;
            let description_edit = chooser.new_description_edit;
            let relative = if kind == ChooserKind::Value {
                "values.toml"
            } else {
                "actions.toml"
            };
            let before = project.gui.file_toml(relative);
            let mut new_data = data.clone();
            let new_key = if kind == ChooserKind::Value {
                let value = create::create_value_def(
                    &data,
                    &name,
                    VALUE_TYPE_NAMES[new_kind.min(VALUE_TYPES.len() - 1)],
                    &new_sample,
                    &new_description,
                );
                let key = value.key.clone();
                new_data.values.insert(key.clone(), value);
                key
            } else {
                let action = create::create_action_def(&data, &name, &new_description);
                let key = action.key.clone();
                new_data.actions.insert(key.clone(), action);
                key
            };
            let after = if kind == ChooserKind::Value {
                eostudio_core::gui::write::write_values(
                    &new_data.values.values().cloned().collect::<Vec<_>>(),
                )
            } else {
                eostudio_core::gui::write::write_actions(
                    &new_data.actions.values().cloned().collect::<Vec<_>>(),
                )
            };
            let applied = app
                .edit_project(|project, _refs| -> Result<(), String> {
                    project
                        .set_gui_file(relative, &after)
                        .map_err(|error| error.to_string())
                })
                .map(|result| result.is_ok())
                .unwrap_or(false);
            if !applied {
                status::set_message(ui, app.status, "Could not save the new entry");
                return;
            }
            let history = app
                .gui_chooser
                .as_ref()
                .map(|chooser| chooser.doc.clone())
                .unwrap_or(DocKey::GuiTheme);
            if let Some(chooser) = app.gui_chooser.as_mut() {
                chooser.entries = entries_for(&new_data, builtin, kind);
                chooser.filter.clear();
                ui[search_edit].set_text(String::new());
                chooser.selected = chooser
                    .entries
                    .iter()
                    .position(|entry| entry.key == new_key)
                    .and_then(|index| searchable_row(chooser, index));
            }
            super::record_history_and_refresh(
                app,
                ui,
                &history,
                if kind == ChooserKind::Value {
                    "Create Value"
                } else {
                    "Create Action"
                },
                vec![GuiFileChange {
                    relative: relative.to_owned(),
                    before,
                    after: Some(after),
                }],
                false,
            );
            if let Some(chooser) = app.gui_chooser.as_mut() {
                chooser.new_name.clear();
                chooser.new_name_touched = false;
                chooser.new_sample.clear();
                chooser.new_description.clear();
                ui[name_edit].set_text(String::new());
                ui[sample_edit].set_text(String::new());
                ui[description_edit].set_text(String::new());
                refresh(chooser, ui);
            }
            status::set_message(ui, app.status, format!("Created {}", name));
        }
        ChooserMsg::Use => {
            let Some(chooser) = app.gui_chooser.take() else {
                return;
            };
            ui.close(chooser.form);
            let Some(row) = chooser.selected else {
                return;
            };
            let Some(index) = chooser.visible.get(row).copied() else {
                return;
            };
            let Some(entry) = chooser.entries.get(index).cloned() else {
                return;
            };
            let key = entry.key.clone();
            let doc_key = chooser.doc.clone();
            let DocKey::GuiScreen(screen_key) = &chooser.doc else {
                return;
            };
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            let data = project.gui_data();
            let Some(element) = data
                .screens
                .get(screen_key)
                .and_then(|screen| {
                    screen
                        .elements
                        .iter()
                        .find(|element| element.id == chooser.part)
                })
                .cloned()
            else {
                return;
            };
            let field = match chooser.kind {
                ChooserKind::Action => match chooser.slot {
                    1 => ElementField::RightAction(Some(key)),
                    2 => ElementField::DoubleAction(Some(key)),
                    _ => ElementField::Action(Some(key)),
                },
                ChooserKind::Value => value_field_for(&element, key),
            };
            let edit = GuiEdit::ChangeField {
                screen: screen_key.clone(),
                element: chooser.part.clone(),
                value: field,
            };
            let label = if chooser.kind == ChooserKind::Value {
                "Choose Value"
            } else {
                "Choose Action"
            };
            if let Err(error) =
                super::apply_gui_edits(app, ui, &doc_key, label, vec![edit], Vec::new(), false)
            {
                status::set_message(ui, app.status, error);
            }
        }
        ChooserMsg::Delete => {
            let Some(chooser) = app.gui_chooser.as_ref() else {
                return;
            };
            let Some(row) = chooser.selected else {
                return;
            };
            let Some(index) = chooser.visible.get(row).copied() else {
                return;
            };
            let Some(entry) = chooser.entries.get(index).cloned() else {
                return;
            };
            if entry.builtin {
                status::set_message(ui, app.status, "Built-in entries cannot be deleted");
                return;
            }
            let kind = chooser.kind;
            let history = chooser.doc.clone();
            let owner = chooser.form;
            match kind {
                ChooserKind::Value => {
                    create::request_delete_value(app, ui, &entry.key, history, owner);
                }
                ChooserKind::Action => {
                    create::request_delete_action(app, ui, &entry.key, history, owner);
                }
            }
        }
    }
}

fn searchable_row(chooser: &GuiChooser, entry_index: usize) -> Option<usize> {
    chooser
        .visible
        .iter()
        .position(|index| *index == entry_index)
}

fn value_field_for(element: &Element, key: String) -> ElementField {
    match element.kind {
        ElementKind::List => ElementField::Source(Some(key)),
        ElementKind::Picture
        | ElementKind::Figure
        | ElementKind::Edit
        | ElementKind::Slider
        | ElementKind::Bar
        | ElementKind::Toggle => ElementField::Value(Some(key)),
        _ => ElementField::Value(Some(key)),
    }
}
