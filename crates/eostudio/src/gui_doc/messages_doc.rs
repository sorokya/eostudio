//! The Messages document: every status bar message with its trigger, category
//! and real words, filterable by trigger, with in-place word editing, string
//! handling and map-object hover messages.

use bevel::{
    Align, Bevel, Button, Canvas, ColorRole, Column, ComboBox, Edit, GroupBox, Handle, Label,
    ListItem, ListView, ListViewStyle, Panel, PropertyGrid, PropertyId, PropertyRow, Ui,
};
use eostudio_core::gui::{GuiData, MessageDef, MessageTrigger};
use eostudio_core::project::Project;

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{GuiMsg, MessagesMsg, Msg};
use crate::shell::status;

const WORDS_ID: u32 = 1;
const HOLD_ID: u32 = 2;
const ON_ID: u32 = 3;
const CATEGORY_ID: u32 = 4;
const TRIGGER_ID: u32 = 5;

const MAP_KINDS: [&str; 9] = [
    "door", "chest", "npc", "item", "player", "warp", "board", "chair", "tile",
];

#[derive(Debug)]
pub struct MessagesDoc {
    pub width: i32,
    pub height: i32,
    pub title: Handle<Label>,
    pub detail: Handle<Label>,
    pub trigger_combo: Handle<ComboBox<Msg>>,
    pub search: Handle<Edit<Msg>>,
    pub list: Handle<ListView<Msg>>,
    pub add_kind_label: Handle<Label>,
    pub add_kind: Handle<ComboBox<Msg>>,
    pub add_button: Handle<Button<Msg>>,
    pub preview_group: Handle<GroupBox>,
    pub preview: Handle<Label>,
    pub details_group: Handle<GroupBox>,
    pub props: Handle<PropertyGrid<Msg>>,
    pub used_by_label: Handle<Label>,
    pub used_by_list: Handle<ListView<Msg>>,
    pub used_by_targets: Vec<super::content::Usage>,
    pub make_string: Handle<Button<Msg>>,
    pub open_table: Handle<Button<Msg>>,
    pub filter: String,
    pub trigger_filter: Option<MessageTrigger>,
    pub keys: Vec<String>,
    pub selected: Option<String>,
    pub width_seen: bool,
}

fn trigger_label(trigger: MessageTrigger) -> &'static str {
    match trigger {
        MessageTrigger::Hover => "Hover",
        MessageTrigger::Click => "Click",
        MessageTrigger::Key => "Key",
        MessageTrigger::Map => "Map",
        MessageTrigger::Server => "Server",
        MessageTrigger::Time => "Time",
    }
}

fn message_name(message: &MessageDef) -> String {
    if message.name.trim().is_empty() {
        crate::display::humanize_slug(&message.key)
    } else {
        message.name.clone()
    }
}

fn trigger_display_list() -> Vec<MessageTrigger> {
    [
        MessageTrigger::Hover,
        MessageTrigger::Click,
        MessageTrigger::Key,
        MessageTrigger::Map,
        MessageTrigger::Server,
        MessageTrigger::Time,
    ]
    .into_iter()
    .collect()
}

pub(crate) fn open_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, preview_tab: bool) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let title = crate::documents::document_title(Some(&project), key);
    let id = key.panel_id();
    let root = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(
        app.dock,
        bevel::DockPanel::new(title.as_str())
            .id(id)
            .with_hint("gui/messages.toml")
            .preview(preview_tab),
        root,
    );
    let doc_key = key.clone();
    let resize_doc = key.clone();
    ui.add(
        root,
        Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Gui(GuiMsg::Messages(MessagesMsg::Resize {
                    doc: resize_doc.clone(),
                    width: size.width,
                    height: size.height,
                }))
            }),
    );
    let title_label = ui.add(
        root,
        Label::new("Messages")
            .show_accel_char(false)
            .bold(true)
            .font_size(11)
            .bounds(12, 6, 400, 19),
    );
    let detail = ui.add(
        root,
        Label::new("Status bar words for parts, actions, keys, map objects and server events.")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(12, 26, 620, 15),
    );
    ui.add(
        root,
        Label::new("Trigger:")
            .show_accel_char(false)
            .bounds(12, 49, 52, 15),
    );
    let trigger_combo = ui.add(
        root,
        ComboBox::new()
            .with_accessible_name("Filter by trigger")
            .bounds(64, 45, 142, 21)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Gui(GuiMsg::Messages(MessagesMsg::Trigger {
                        doc: doc.clone(),
                        index: row.unwrap_or(0),
                    }))
                }
            }),
    );
    let search = ui.add(
        root,
        Edit::new("")
            .with_placeholder("Search messages\u{2026}")
            .with_accessible_name("Search messages")
            .bounds(216, 45, 210, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Gui(GuiMsg::Messages(MessagesMsg::Search {
                        doc: doc.clone(),
                        text,
                    }))
                }
            }),
    );
    let add_kind_label = ui.add(
        root,
        Label::new("Map object:")
            .show_accel_char(false)
            .bounds(442, 49, 74, 15),
    );
    let add_kind = ui.add(
        root,
        ComboBox::new()
            .with_accessible_name("Map object kind for a new hover message")
            .bounds(520, 45, 92, 21),
    );
    let add_doc = doc_key.clone();
    let add_button = ui.add(
        root,
        Button::new("Add Hover Message")
            .with_accessible_name("Add a hover message for the chosen map object")
            .with_hint(
                "Adds a hover status message for map objects without one in the original client",
            )
            .bounds(618, 44, 140, 23)
            .on_click(Msg::Gui(GuiMsg::Messages(MessagesMsg::AddMap {
                doc: add_doc,
            }))),
    );
    let list = ui.add(
        root,
        ListView::new()
            .with_accessible_name("Messages")
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .column(Column::new("Message").with_width(160))
            .column(Column::new("Trigger").with_width(64))
            .column(Column::new("Category").with_width(90))
            .column(Column::new("Words").with_width(240))
            .bounds(12, 78, 380, 360)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Gui(GuiMsg::Messages(MessagesMsg::Select {
                        doc: doc.clone(),
                        row,
                    }))
                }
            }),
    );
    let preview_group = ui.add(root, GroupBox::new("Preview").bounds(404, 78, 380, 72));
    let preview = ui.add(
        preview_group,
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(10, 20, 360, 44),
    );
    let details_group = ui.add(
        root,
        GroupBox::new("Selected Message").bounds(404, 158, 380, 280),
    );
    let change_doc = doc_key.clone();
    let props = ui.add(
        details_group,
        PropertyGrid::new()
            .sort(bevel::PropertySort::None)
            .description(true)
            .bounds(8, 18, 364, 206)
            .on_change(move |id, value| {
                Msg::Gui(GuiMsg::Messages(MessagesMsg::PropertyChange {
                    doc: change_doc.clone(),
                    id,
                    value,
                }))
            }),
    );
    let used_by_label = ui.add(
        details_group,
        Label::new("Used By")
            .show_accel_char(false)
            .bounds(8, 232, 364, 15),
    );
    let usage_doc = doc_key.clone();
    let used_by_list = ui.add(
        details_group,
        ListView::new()
            .with_accessible_name("Used By")
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .column(Column::new("Used By").with_width(340))
            .bounds(8, 250, 364, 90)
            .on_activate(move |row| {
                Msg::Gui(GuiMsg::Messages(MessagesMsg::UsageActivate {
                    doc: usage_doc.clone(),
                    row,
                }))
            }),
    );
    let make_doc = doc_key.clone();
    let make_string = ui.add(
        details_group,
        Button::new("Make It a String")
            .with_accessible_name("Make the fixed words of this message a client string")
            .with_hint("Only for clients that read the export")
            .bounds(8, 232, 122, 23)
            .on_click(Msg::Gui(GuiMsg::Messages(MessagesMsg::MakeString {
                doc: make_doc,
            }))),
    );
    let open_doc = doc_key.clone();
    let open_table = ui.add(
        details_group,
        Button::new("Open String Table")
            .with_accessible_name("Open the client string table at this message's string")
            .bounds(136, 232, 126, 23)
            .on_click(Msg::Gui(GuiMsg::Messages(MessagesMsg::OpenTable {
                doc: open_doc,
            }))),
    );
    let mut doc = MessagesDoc {
        width: 796,
        height: 500,
        title: title_label,
        detail,
        trigger_combo,
        search,
        list,
        add_kind_label,
        add_kind,
        add_button,
        preview_group,
        preview,
        details_group,
        props,
        used_by_label,
        used_by_list,
        used_by_targets: Vec::new(),
        make_string,
        open_table,
        filter: String::new(),
        trigger_filter: None,
        keys: Vec::new(),
        selected: None,
        width_seen: false,
    };
    layout(ui, &mut doc, 796, 500);
    refresh(ui, &mut doc, &project);
    let mut document = crate::documents::Document::new(key.clone(), panel, None, None, None);
    document.preview = preview_tab;
    document.gui_messages = Some(doc);
    app.documents.push(document);
    ui.activate_panel(panel);
    app.focus_document(ui, key);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    let message = format!("Opened {title}");
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
}

pub fn layout(ui: &mut Ui<Msg>, doc: &mut MessagesDoc, width: i32, height: i32) {
    let width = width.max(520);
    let height = height.max(360);
    doc.width = width;
    doc.height = height;
    let margin = 12;
    ui[doc.title].set_bounds(margin, 6, 400, 19);
    ui[doc.detail].set_bounds(margin, 26, (width - 24).max(200), 15);
    ui[doc.search].set_bounds(216, 45, (width - 560).clamp(120, 260), 21);
    let add_x = width - margin - 140;
    ui[doc.add_button].set_bounds(add_x, 44, 140, 23);
    ui[doc.add_kind].set_bounds(add_x - 98, 45, 92, 21);
    ui[doc.add_kind_label].set_bounds(add_x - 172, 49, 74, 15);
    let list_w = ((width * 46) / 100).clamp(300, 560);
    ui[doc.list].set_bounds(margin, 78, list_w, (height - 78 - margin).max(160));
    let side_x = margin + list_w + 12;
    let side_w = (width - side_x - margin).max(220);
    let inner_w = (side_w - 16).max(160);
    ui[doc.preview_group].set_bounds(side_x, 78, side_w, 76);
    ui[doc.preview].set_bounds(10, 20, (inner_w - 4).max(100), 48);
    let details_y = 78 + 76 + 8;
    let details_h = (height - details_y - margin).max(180);
    ui[doc.details_group].set_bounds(side_x, details_y, side_w, details_h);
    let buttons_y = details_h - 32;
    let grid_h = (details_h - 150).clamp(120, 210);
    ui[doc.props].set_bounds(8, 18, inner_w, grid_h);
    ui[doc.props].set_name_width((inner_w / 3).clamp(86, 140));
    let used_by_y = 18 + grid_h + 6;
    ui[doc.used_by_label].set_bounds(8, used_by_y, inner_w, 15);
    let used_by_list_y = used_by_y + 17;
    let used_by_h = (buttons_y - used_by_list_y - 4).max(40);
    ui[doc.used_by_list].set_bounds(8, used_by_list_y, inner_w, used_by_h);
    ui[doc.used_by_list].set_column_width(0, inner_w.saturating_sub(24).max(80));
    ui[doc.make_string].set_bounds(8, buttons_y, 122, 23);
    ui[doc.open_table].set_bounds(136, buttons_y, 126, 23);
    let usable = (list_w - 20).max(120);
    ui[doc.list].set_column_width(0, usable * 26 / 100);
    ui[doc.list].set_column_width(1, usable * 15 / 100);
    ui[doc.list].set_column_width(2, usable * 20 / 100);
    ui[doc.list].set_column_width(3, usable * 39 / 100);
    if !doc.width_seen {
        doc.width_seen = true;
    }
}

fn ensure_doc<'a>(app: &'a mut App, key: &DocKey) -> Option<&'a mut MessagesDoc> {
    app.documents
        .iter_mut()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui_messages.as_mut())
}

fn message_rows(
    data: &GuiData,
    project: &Project,
    trigger: Option<MessageTrigger>,
    query: &str,
) -> Vec<(String, String, String, String)> {
    let query = query.trim().to_lowercase();
    let mut keys: Vec<&String> = data.messages.messages.keys().collect();
    keys.sort_by_key(|key| {
        data.messages
            .messages
            .get(*key)
            .map(|message| message_name(message).to_lowercase())
            .unwrap_or_default()
    });
    keys.into_iter()
        .filter_map(|key| {
            let message = data.messages.messages.get(key)?;
            if trigger.is_some_and(|wanted| message.trigger != wanted) {
                return None;
            }
            let words = super::content::message_words(data, project, key);
            if !query.is_empty()
                && !message_name(message).to_lowercase().contains(&query)
                && !words.to_lowercase().contains(&query)
                && !key.to_lowercase().contains(&query)
            {
                return None;
            }
            let category = message
                .category
                .as_deref()
                .and_then(|name| data.messages.categories.get(name))
                .map(|category| super::content::words_for_template(data, project, &category.label))
                .unwrap_or_default();
            Some((
                key.clone(),
                message_name(message),
                trigger_label(message.trigger).to_owned(),
                format!("{category}|{words}"),
            ))
        })
        .collect()
}

pub fn refresh(ui: &mut Ui<Msg>, doc: &mut MessagesDoc, project: &Project) {
    let data = project.gui_data();
    let triggers = trigger_display_list();
    let mut trigger_options = vec!["All Triggers".to_owned()];
    trigger_options.extend(
        triggers
            .iter()
            .map(|trigger| trigger_label(*trigger).to_owned()),
    );
    ui[doc.trigger_combo].set_items(trigger_options);
    ui[doc.trigger_combo].set_selected(Some(
        doc.trigger_filter
            .and_then(|wanted| triggers.iter().position(|trigger| *trigger == wanted))
            .map(|index| index + 1)
            .unwrap_or(0),
    ));
    let kinds: Vec<String> = MAP_KINDS
        .iter()
        .map(|kind| crate::display::title_case_label(kind))
        .collect();
    if ui[doc.add_kind].is_empty() {
        ui[doc.add_kind].set_items(kinds);
        ui[doc.add_kind].set_selected(Some(0));
    }
    let rows = message_rows(&data, project, doc.trigger_filter, &doc.filter);
    doc.keys = rows.iter().map(|row| row.0.clone()).collect();
    let items: Vec<ListItem> = rows
        .iter()
        .map(|(_, name, trigger, rest)| {
            let (category, words) = rest.split_once('|').unwrap_or(("", rest));
            ListItem::new(name.clone())
                .subitem(trigger.clone())
                .subitem(category.to_owned())
                .subitem(words.to_owned())
        })
        .collect();
    let selected_row = doc
        .selected
        .as_ref()
        .and_then(|key| doc.keys.iter().position(|candidate| candidate == key));
    if selected_row.is_none() {
        doc.selected = doc.keys.first().cloned();
    }
    let selected_row = doc
        .selected
        .as_ref()
        .and_then(|key| doc.keys.iter().position(|candidate| candidate == key));
    ui[doc.list].set_items(items);
    ui[doc.list].set_selected(selected_row);
    let total = data.messages.messages.len();
    let shown = doc.keys.len();
    ui[doc.detail].set_caption(format!(
        "{total} messages\u{00b7} {shown} shown\u{00b7} status bar words for parts, actions, map objects and events."
    ));
    let selected_message = doc
        .selected
        .as_ref()
        .and_then(|key| data.messages.messages.get(key))
        .cloned();
    if let Some(message) = &selected_message {
        let words = super::content::message_words(&data, project, &message.key);
        let preview_words = super::content::message_preview_words(&data, project, &message.key);
        let prefix = message
            .category
            .as_deref()
            .and_then(|name| data.messages.categories.get(name))
            .map(|category| super::content::words_for_template(&data, project, &category.label))
            .unwrap_or_default();
        let preview = if prefix.is_empty() {
            preview_words.clone()
        } else {
            format!("[{prefix}] {preview_words}")
        };
        ui[doc.preview].set_caption(preview);
        let characters = words.chars().count();
        ui[doc.props].set_rows(property_rows(&data, project, message, characters));
        let keep = ui[doc.props].selected();
        ui[doc.props].set_selected(keep.unwrap_or(PropertyId::new(WORDS_ID)));
        let text_key = super::content::message_text_key(&data, &message.key);
        ui[doc.make_string].set_enabled(message.fixed && !message.text.contains('{'));
        ui[doc.open_table].set_enabled(text_key.is_some());
        doc.used_by_targets = super::content::message_usages(&data, &message.key);
        let items: Vec<ListItem> = doc
            .used_by_targets
            .iter()
            .map(|usage| ListItem::new(usage.label.clone()))
            .collect();
        ui[doc.used_by_list].set_items(items);
        ui[doc.used_by_label].set_caption(if doc.used_by_targets.is_empty() {
            "Used By".to_owned()
        } else {
            format!("Used By ({})", doc.used_by_targets.len())
        });
    } else {
        ui[doc.preview].set_caption("Select a message to see its words.");
        ui[doc.props].set_rows(vec![PropertyRow::read_only(
            "Nothing selected",
            "Pick a message from the list.",
        )]);
        ui[doc.make_string].set_enabled(false);
        ui[doc.open_table].set_enabled(false);
        doc.used_by_targets.clear();
        ui[doc.used_by_list].set_items(Vec::new());
        ui[doc.used_by_label].set_caption("Used By");
    }
}

fn category_list(data: &GuiData, project: &Project) -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = data
        .messages
        .categories
        .iter()
        .map(|(key, category)| {
            (
                key.clone(),
                super::content::words_for_template(data, project, &category.label),
            )
        })
        .collect();
    list.sort_by_key(|(_, label)| label.to_lowercase());
    list
}

fn property_rows(
    data: &GuiData,
    project: &Project,
    message: &MessageDef,
    _characters: usize,
) -> Vec<PropertyRow> {
    let words = super::content::message_words(data, project, &message.key);
    let on_options_base = || {
        let mut options = vec!["(none)".to_owned()];
        options.extend(
            MAP_KINDS
                .iter()
                .map(|kind| crate::display::title_case_label(kind)),
        );
        options
    };
    let on_index = message
        .on
        .as_deref()
        .and_then(|on| MAP_KINDS.iter().position(|kind| *kind == on))
        .map(|index| index + 1)
        .unwrap_or(0);
    let categories = category_list(data, project);
    let mut category_options = vec!["(none)".to_owned()];
    category_options.extend(categories.iter().map(|(_, label)| label.clone()));
    let category_index = message
        .category
        .as_deref()
        .and_then(|category| categories.iter().position(|(key, _)| key == category))
        .map(|index| index + 1)
        .unwrap_or(0);
    let trigger_list = trigger_display_list();
    let triggers: Vec<&str> = trigger_list
        .iter()
        .map(|trigger| trigger_label(*trigger))
        .collect();
    let trigger_index = trigger_list
        .iter()
        .position(|trigger| *trigger == message.trigger)
        .unwrap_or(0);
    vec![
        PropertyRow::category(
            "Message",
            [
                PropertyRow::read_only("Name", message_name(message))
                    .with_description("The message's readable name in the editor."),
                PropertyRow::text("Words", words)
                    .id(PropertyId::new(WORDS_ID))
                    .with_description("The real words shown in the status bar; edits the string table or fixed words in place."),
                PropertyRow::choice("Trigger", triggers, trigger_index)
                    .id(PropertyId::new(TRIGGER_ID))
                    .with_description("When the client shows this message."),
                PropertyRow::choice("Category", category_options, category_index)
                    .id(PropertyId::new(CATEGORY_ID))
                    .with_description("The bracketed label shown before the words."),
                PropertyRow::choice("Map Object", on_options_base(), on_index)
                    .id(PropertyId::new(ON_ID))
                    .with_description("For hover or map messages: the map object kind that shows it."),
                PropertyRow::bool("Hold", message.hold)
                    .id(PropertyId::new(HOLD_ID))
                    .with_description("Keeps later status messages away for a short moment."),
                PropertyRow::read_only(
                    "Words Source",
                    if message.fixed {
                        "Fixed words in the client code"
                    } else if super::content::message_text_key(data, &message.key).is_some() {
                        "Client string table"
                    } else {
                        "Message template"
                    },
                )
                .with_description("Where this message's words live."),
            ],
        )
        .expanded(true),
    ]
}

pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: MessagesMsg) {
    match message {
        MessagesMsg::Resize { doc, width, height } => {
            if let Some(state) = ensure_doc(app, &doc)
                && (state.width != width || state.height != height)
            {
                layout(ui, state, width, height);
            }
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            if let Some(state) = ensure_doc(app, &doc) {
                refresh(ui, state, &project);
            }
        }
        MessagesMsg::Trigger { doc, index } => {
            let triggers = trigger_display_list();
            if let Some(state) = ensure_doc(app, &doc) {
                state.trigger_filter = index.checked_sub(1).and_then(|i| triggers.get(i).copied());
                state.selected = None;
            }
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            if let Some(state) = ensure_doc(app, &doc) {
                refresh(ui, state, &project);
            }
        }
        MessagesMsg::Search { doc, text } => {
            if let Some(state) = ensure_doc(app, &doc) {
                state.filter = text;
                state.selected = None;
            }
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            if let Some(state) = ensure_doc(app, &doc) {
                refresh(ui, state, &project);
            }
        }
        MessagesMsg::Select { doc, row } => {
            if let Some(state) = ensure_doc(app, &doc) {
                state.selected = row.and_then(|row| state.keys.get(row).cloned());
            }
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            if let Some(state) = ensure_doc(app, &doc) {
                refresh(ui, state, &project);
            }
        }
        MessagesMsg::SelectKey { doc, key } => {
            if let Some(state) = ensure_doc(app, &doc) {
                state.trigger_filter = None;
                state.filter.clear();
                state.selected = Some(key);
                ui[state.search].set_text("");
            }
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            if let Some(state) = ensure_doc(app, &doc) {
                refresh(ui, state, &project);
            }
        }
        MessagesMsg::PropertyChange { doc, id, value } => {
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            let data = project.gui_data();
            let Some(key) = ensure_doc(app, &doc).and_then(|state| state.selected.clone()) else {
                return;
            };
            let Some(original) = data.messages.messages.get(&key).cloned() else {
                return;
            };
            if id.get() == WORDS_ID {
                if let Some(words) = value.as_text() {
                    let _ = super::content::edit_message_words(
                        app,
                        ui,
                        &doc,
                        &key,
                        words,
                        "Edit Message Words",
                    );
                }
            } else if id.get() == HOLD_ID {
                if let Some(hold) = value.as_bool() {
                    let _ = super::content::edit_message_field(
                        app,
                        ui,
                        &doc,
                        &key,
                        "Change Message Hold",
                        |message| message.hold = hold,
                    );
                }
            } else if id.get() == ON_ID {
                let index = value.as_index().unwrap_or(0);
                let on = index
                    .checked_sub(1)
                    .and_then(|index| MAP_KINDS.get(index).copied())
                    .map(str::to_owned);
                let _ = super::content::edit_message_field(
                    app,
                    ui,
                    &doc,
                    &key,
                    "Change Message Map Object",
                    |message| message.on = on,
                );
            } else if id.get() == CATEGORY_ID {
                let categories = category_list(&data, &project);
                let index = value.as_index().unwrap_or(0);
                let category = index
                    .checked_sub(1)
                    .and_then(|index| categories.get(index).map(|(key, _)| key.clone()));
                let _ = super::content::edit_message_field(
                    app,
                    ui,
                    &doc,
                    &key,
                    "Change Message Category",
                    |message| message.category = category,
                );
            } else if id.get() == TRIGGER_ID {
                let index = value.as_index().unwrap_or(0);
                let triggers = trigger_display_list();
                let trigger = triggers.get(index).copied();
                if let Some(trigger) = trigger {
                    let _ = super::content::edit_message_field(
                        app,
                        ui,
                        &doc,
                        &key,
                        "Change Message Trigger",
                        |message| {
                            if message.trigger != trigger {
                                message.trigger = trigger;
                            }
                            let _ = original.trigger;
                        },
                    );
                }
            }
        }
        MessagesMsg::UsageActivate { doc, row } => {
            let Some(usage) =
                ensure_doc(app, &doc).and_then(|state| state.used_by_targets.get(row).cloned())
            else {
                return;
            };
            if let DocKey::GuiScreen(_) = &usage.doc {
                let target = usage.doc.clone();
                app.open_document(target.clone(), ui);
                if let Some(part) = usage.part {
                    crate::gui_doc::select_part(app, ui, &target, Some(part));
                }
            }
        }
        MessagesMsg::MakeString { doc } => {
            let Some(key) = ensure_doc(app, &doc).and_then(|state| state.selected.clone()) else {
                return;
            };
            match super::content::make_message_string(app, ui, &doc, &key, "Make Message a String")
            {
                Ok(_) => {}
                Err(error) => status::set_message(ui, app.status, error),
            }
        }
        MessagesMsg::OpenTable { doc } => {
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            let data = project.gui_data();
            let Some(key) = ensure_doc(app, &doc).and_then(|state| state.selected.clone()) else {
                return;
            };
            if let Some(text_key) = super::content::message_text_key(&data, &key) {
                super::content::open_text_table(app, ui, &text_key);
            }
        }
        MessagesMsg::AddMap { doc } => {
            let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
                return;
            };
            let kind = ensure_doc(app, &doc)
                .map(|state| ui[state.add_kind].selected().unwrap_or(0))
                .and_then(|index| MAP_KINDS.get(index).copied())
                .unwrap_or("npc");
            let words = format!(
                "Hover message for this {}",
                crate::display::title_case_label(kind).to_lowercase()
            );
            match super::content::add_map_hover_message(
                app,
                ui,
                &doc,
                kind,
                &words,
                "Add Map Hover Message",
            ) {
                Ok(Some(key)) => {
                    if let Some(state) = ensure_doc(app, &doc) {
                        state.trigger_filter = None;
                        state.filter.clear();
                        state.selected = Some(key);
                        ui[state.search].set_text("");
                    }
                    if let Some(state) = ensure_doc(app, &doc) {
                        refresh(ui, state, &project);
                    }
                }
                Ok(None) => {}
                Err(error) => status::set_message(ui, app.status, error),
            }
        }
    }
}
