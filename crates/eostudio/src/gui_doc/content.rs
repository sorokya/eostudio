//! GUI messages and string-table text: resolve the real words shown at a
//! part and edit them in one undo step.

use eostudio_core::gui::template::{TemplatePart, parse_template, render_template};
use eostudio_core::gui::{self, Condition, GuiData, GuiValue, MessageDef, MessageTrigger, TextDef};
use eostudio_core::project::Project;
use eostudio_core::text::cp1252_unencodable;
use eostudio_formats::client::{edf_project_from_toml, edf_project_to_toml};
use eostudio_formats::edf::EdfFile;

use super::{GuiClientChange, GuiFileChange, record_full_history_and_refresh};
use crate::app::App;
use crate::documents::DocKey;
use crate::msg::Msg;

/// One screen part or message that uses a string.
#[derive(Debug, Clone)]
pub struct Usage {
    pub label: String,
    pub doc: DocKey,
    pub part: Option<String>,
}

fn value_display_name(data: &GuiData, key: &str) -> String {
    if let Some(value) = data.values.get(key) {
        return value.name.clone();
    }
    for value in data.values.values() {
        if let Some(field) = value.fields.iter().find(|field| field.key == key) {
            return field.name.clone();
        }
    }
    crate::display::title_case_label(
        &key.rsplit('.')
            .next()
            .unwrap_or(key)
            .replace(['_', '-'], " "),
    )
}

/// The real words of a template with its strings resolved and value
/// placeholders shown by their readable names.
pub fn words_for_template(data: &GuiData, project: &Project, template: &str) -> String {
    let texts = super::render::gui_texts(project, data);
    render_template(
        template,
        |key| Some(GuiValue::Text(value_display_name(data, key))),
        &texts,
    )
}

/// The real words of a message, or its key if it does not exist.
pub fn message_words(data: &GuiData, project: &Project, key: &str) -> String {
    match data.messages.messages.get(key) {
        Some(message) => words_for_template(data, project, &message.text),
        None => String::new(),
    }
}

/// The `{text:Key}` name when the whole template is one string reference.
pub fn text_key_of_template(template: &str) -> Option<String> {
    let parts = parse_template(template).ok()?;
    let mut parts = parts.iter().filter(|part| match part {
        TemplatePart::Literal(text) => !text.is_empty(),
        _ => true,
    });
    let first = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    match first {
        TemplatePart::Text(key) => Some(key.clone()),
        _ => None,
    }
}

/// The `{text:Key}` name of a message's template when it is a single string.
pub fn message_text_key(data: &GuiData, key: &str) -> Option<String> {
    let message = data.messages.messages.get(key)?;
    text_key_of_template(&message.text)
}

/// Whether a template mentions a string table key.
pub fn template_uses_text(template: &str, text_key: &str) -> bool {
    parse_template(template)
        .map(|parts| {
            parts
                .iter()
                .any(|part| matches!(part, TemplatePart::Text(key) if key == text_key))
        })
        .unwrap_or(false)
}

/// The words stored for `text_key` in the project's string table.
pub fn string_words(project: &Project, data: &GuiData, text_key: &str) -> Option<String> {
    let text = data.texts.get(text_key)?;
    let file = format!("strings/dat{:03}.toml", text.table);
    let bytes = project.client_files.get(&file)?;
    let edf = edf_project_from_toml(&file, bytes).ok()?;
    if text.line == 0 {
        return None;
    }
    edf.lines.get((text.line - 1) as usize).cloned()
}

fn table_encoding(project: &Project, table: u32) -> eostudio_core::schema::StringEncoding {
    let stem = format!("dat{:03}", table);
    project
        .string_schema
        .table(&stem)
        .map(|def| def.encoding)
        .unwrap_or(eostudio_core::schema::StringEncoding::Plain)
}

fn string_file(table: u32) -> String {
    format!("strings/dat{:03}.toml", table)
}

fn check_words(words: &str) -> Result<(), String> {
    if let Some(ch) = cp1252_unencodable(words) {
        let shown = if ch.is_control() {
            "a control character".to_owned()
        } else {
            format!("'{ch}'")
        };
        return Err(format!(
            "The game can't display {shown}. Use characters from the game's character set."
        ));
    }
    if words.contains(['\r', '\n']) {
        return Err("Text can't contain line breaks. Each entry must be one line.".to_owned());
    }
    Ok(())
}

/// Writes a GUI overlay file and returns its history change.
fn write_gui_file(
    project: &mut Project,
    relative: &str,
    after: String,
) -> Result<Option<GuiFileChange>, String> {
    let before = project.gui.file_toml(relative);
    if before.as_deref() == Some(after.as_str()) {
        return Ok(None);
    }
    project
        .set_gui_file(relative, &after)
        .map_err(|error| error.to_string())?;
    Ok(Some(GuiFileChange {
        relative: relative.to_owned(),
        before,
        after: Some(after),
    }))
}

/// Replaces the words of a client string line as one undo step.
pub(crate) fn edit_string_words(
    app: &mut App,
    ui: &mut bevel::Ui<Msg>,
    key: &DocKey,
    text_key: &str,
    words: &str,
    label: &str,
) -> Result<bool, String> {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return Err("No project open".to_owned());
    };
    let data = project.gui_data();
    let before = project
        .client_files
        .get(&string_file(
            data.texts.get(text_key).map(|text| text.table).unwrap_or(0),
        ))
        .cloned();
    let after = app
        .edit_project(|project, _refs| -> Result<Option<Vec<u8>>, String> {
            let data = project.gui_data();
            let Some(text) = data.texts.get(text_key) else {
                return Err(format!("The string `{text_key}` does not exist"));
            };
            check_words(words)?;
            let file = string_file(text.table);
            let mut edf = match project.client_files.get(&file).cloned() {
                Some(bytes) => edf_project_from_toml(&file, &bytes).map_err(|e| e.to_string())?,
                None => EdfFile {
                    encoding: table_encoding(project, text.table),
                    lines: Vec::new(),
                    trailing_newline: true,
                },
            };
            let index = text.line.saturating_sub(1) as usize;
            if edf.lines.len() <= index {
                edf.lines.resize(index + 1, String::new());
            }
            if edf.lines[index] == words {
                return Ok(None);
            }
            edf.lines[index] = words.to_owned();
            let after = edf_project_to_toml(&edf).map_err(|e| e.to_string())?;
            project.insert_client_file(file, after.clone());
            Ok(Some(after))
        })
        .ok_or_else(|| "No project open".to_owned())??;
    let Some(after) = after else {
        return Ok(false);
    };
    let client = vec![GuiClientChange {
        relative: string_file(data.texts[text_key].table),
        before,
        after: Some(after),
    }];
    record_full_history_and_refresh(app, ui, key, label, Vec::new(), client, false);
    Ok(true)
}

/// Edits the words of a message in place.
pub(crate) fn edit_message_words(
    app: &mut App,
    ui: &mut bevel::Ui<Msg>,
    key: &DocKey,
    message_key: &str,
    words: &str,
    label: &str,
) -> Result<bool, String> {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return Err("No project open".to_owned());
    };
    let data = project.gui_data();
    let Some(message) = data.messages.messages.get(message_key).cloned() else {
        return Err("The message does not exist".to_owned());
    };
    if let Some(text_key) = text_key_of_template(&message.text) {
        return edit_string_words(app, ui, key, &text_key, words, label);
    }
    check_words(words)?;
    if message.text == words {
        return Ok(false);
    }
    let mut changes = Vec::new();
    app.edit_project(|project, _refs| -> Result<(), String> {
        let mut data = project.gui_data();
        let Some(target) = data.messages.messages.get_mut(message_key) else {
            return Err("The message does not exist".to_owned());
        };
        target.text = words.to_owned();
        let after = gui::write::write_messages(&data.messages);
        if let Some(change) = write_gui_file(project, "messages.toml", after)? {
            changes.push(change);
        }
        Ok(())
    })
    .ok_or_else(|| "No project open".to_owned())??;
    if changes.is_empty() {
        return Ok(false);
    }
    record_full_history_and_refresh(app, ui, key, label, changes, Vec::new(), false);
    Ok(true)
}

fn unique_text_key(data: &GuiData, message_key: &str) -> String {
    let mut stem = String::new();
    for part in message_key.split(|ch: char| !ch.is_ascii_alphanumeric()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            stem.push(first.to_ascii_uppercase());
            stem.extend(chars);
        }
    }
    if stem.is_empty() {
        stem.push_str("Message");
    }
    let mut candidate = format!("game.{stem}");
    let mut suffix = 2u32;
    while data.texts.contains_key(&candidate) {
        candidate = format!("game.{stem}{suffix}");
        suffix += 1;
    }
    candidate
}

fn ui_text_table(project: &Project, data: &GuiData) -> u32 {
    if let Some(group) = project
        .string_schema
        .groups
        .iter()
        .find(|group| group.id == "ui")
        && let Some(column) = group.columns.first()
        && let Some(number) = column
            .file
            .strip_prefix("dat")
            .and_then(|rest| rest.parse::<u32>().ok())
    {
        return number;
    }
    if let Some(table) = data
        .texts
        .values()
        .map(|text| text.table)
        .find(|table| *table == 6)
    {
        return table;
    }
    6
}

/// Turns a fixed message's literal words into a new client string line and
/// points the message at it. Only clients that read the export show this.
pub(crate) fn make_message_string(
    app: &mut App,
    ui: &mut bevel::Ui<Msg>,
    key: &DocKey,
    message_key: &str,
    label: &str,
) -> Result<bool, String> {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return Err("No project open".to_owned());
    };
    let data = project.gui_data();
    let Some(message) = data.messages.messages.get(message_key) else {
        return Err("The message does not exist".to_owned());
    };
    if !message.fixed {
        return Err("Only a message with fixed words can be made a string".to_owned());
    }
    if message.text.contains('{') {
        return Err(
            "This message uses game values, so its words can't become a plain string".to_owned(),
        );
    }
    check_words(&message.text)?;
    let words = message.text.clone();
    let text_key = unique_text_key(&data, message_key);
    let table = ui_text_table(&project, &data);
    let file = string_file(table);
    let mut gui_changes = Vec::new();
    let mut client_changes = Vec::new();
    app.edit_project(|project, _refs| -> Result<(), String> {
        let mut data = project.gui_data();
        let before = project.client_files.get(&file).cloned();
        let mut edf = match before.as_deref() {
            Some(bytes) => edf_project_from_toml(&file, bytes).map_err(|e| e.to_string())?,
            None => EdfFile {
                encoding: table_encoding(project, table),
                lines: Vec::new(),
                trailing_newline: true,
            },
        };
        edf.lines.push(words.clone());
        let line = edf.lines.len() as u32;
        let after = edf_project_to_toml(&edf).map_err(|e| e.to_string())?;
        project.insert_client_file(file.clone(), after.clone());
        client_changes.push(GuiClientChange {
            relative: file.clone(),
            before,
            after: Some(after),
        });
        data.texts.insert(
            text_key.clone(),
            TextDef {
                key: text_key.clone(),
                table,
                line,
            },
        );
        if let Some(message) = data.messages.messages.get_mut(message_key) {
            message.text = format!("{{text:{text_key}}}");
            message.fixed = false;
        }
        let after_texts =
            gui::write::write_texts(&data.texts.values().cloned().collect::<Vec<_>>());
        if let Some(change) = write_gui_file(project, "texts.toml", after_texts)? {
            gui_changes.push(change);
        }
        let after_messages = gui::write::write_messages(&data.messages);
        if let Some(change) = write_gui_file(project, "messages.toml", after_messages)? {
            gui_changes.push(change);
        }
        Ok(())
    })
    .ok_or_else(|| "No project open".to_owned())??;
    if gui_changes.is_empty() && client_changes.is_empty() {
        return Ok(false);
    }
    record_full_history_and_refresh(app, ui, key, label, gui_changes, client_changes, false);
    Ok(true)
}

/// Adds a hover message for a map object kind and returns its key.
pub(crate) fn add_map_hover_message(
    app: &mut App,
    ui: &mut bevel::Ui<Msg>,
    key: &DocKey,
    on_kind: &str,
    words: &str,
    label: &str,
) -> Result<Option<String>, String> {
    check_words(words)?;
    let mut created = None;
    let mut changes = Vec::new();
    app.edit_project(|project, _refs| -> Result<(), String> {
        let mut data = project.gui_data();
        let prefix = format!("map.{on_kind}.hover");
        let mut message_key = prefix.clone();
        let mut suffix = 2u32;
        while data.messages.messages.contains_key(&message_key) {
            message_key = format!("{prefix}-{suffix}");
            suffix += 1;
        }
        let name = format!(
            "{} Hover Message",
            crate::display::title_case_label(on_kind)
        );
        let category = match on_kind {
            "npc" => "npc",
            "item" => "item",
            _ => "button",
        };
        data.messages.messages.insert(
            message_key.clone(),
            MessageDef {
                key: message_key.clone(),
                name,
                trigger: MessageTrigger::Hover,
                on: Some(on_kind.to_owned()),
                when: Vec::<Condition>::new(),
                category: Some(category.to_owned()),
                text: words.to_owned(),
                hold: false,
                fixed: true,
            },
        );
        let after = gui::write::write_messages(&data.messages);
        if let Some(change) = write_gui_file(project, "messages.toml", after)? {
            changes.push(change);
        }
        created = Some(message_key.clone());
        Ok(())
    })
    .ok_or_else(|| "No project open".to_owned())??;
    if let Some(key_name) = &created {
        record_full_history_and_refresh(app, ui, key, label, changes, Vec::new(), false);
        Ok(Some(key_name.clone()))
    } else {
        Ok(None)
    }
}

/// Lists the messages and screen parts that use a client string key.
pub fn string_usages(data: &GuiData, text_key: &str) -> Vec<Usage> {
    let mut out = Vec::new();
    for (message_key, message) in &data.messages.messages {
        if template_uses_text(&message.text, text_key) {
            out.push(Usage {
                label: format!("Message: {}", message.name),
                doc: DocKey::GuiMessages,
                part: Some(message_key.clone()),
            });
        }
    }
    let mut screens: Vec<&gui::Screen> = data.screens.values().collect();
    screens.sort_by_key(|screen| screen.name.to_lowercase());
    for screen in screens {
        for element in &screen.elements {
            let uses = element
                .text
                .as_deref()
                .is_some_and(|text| template_uses_text(text, text_key))
                || element
                    .caption
                    .as_deref()
                    .is_some_and(|text| template_uses_text(text, text_key));
            if uses {
                let part = if element.name.trim().is_empty() {
                    crate::display::humanize_slug(&element.id)
                } else {
                    element.name.clone()
                };
                out.push(Usage {
                    label: format!("{} - {part}", screen.name),
                    doc: DocKey::GuiScreen(screen.key.clone()),
                    part: Some(element.id.clone()),
                });
            }
        }
    }
    out
}

/// Opens the string table document at the line for `text_key`.
pub(crate) fn open_text_table(app: &mut App, ui: &mut bevel::Ui<Msg>, text_key: &str) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let Some(text) = data.texts.get(text_key).cloned() else {
        return;
    };
    let file = format!("strings/dat{:03}.toml", text.table);
    let key = DocKey::Text(file);
    app.open_document(key.clone(), ui);
    crate::strings_doc::focus_strings_line(app, ui, &key, text.line);
}

/// Opens the string picker for an element text or caption property.
pub(crate) fn open_string_picker(
    app: &mut App,
    ui: &mut bevel::Ui<Msg>,
    key: &DocKey,
    part: &str,
    field: &str,
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let current = data
        .screens
        .get(match key {
            DocKey::GuiScreen(screen) => screen.as_str(),
            _ => return,
        })
        .and_then(|screen| screen.elements.iter().find(|element| element.id == part))
        .and_then(|element| {
            if field == "caption" {
                element.caption.clone()
            } else {
                element.text.clone()
            }
        })
        .and_then(|template| text_key_of_template(&template));
    app.gui_string_picker = super::string_picker::show(
        ui,
        app.form,
        &project,
        key.clone(),
        part.to_owned(),
        field.to_owned(),
        current.as_deref(),
    );
}

/// Changes any plain field of a message and writes `messages.toml` as one undo
/// step.
pub(crate) fn edit_message_field(
    app: &mut App,
    ui: &mut bevel::Ui<Msg>,
    key: &DocKey,
    message_key: &str,
    label: &str,
    update: impl FnOnce(&mut MessageDef),
) -> Result<bool, String> {
    let mut changes = Vec::new();
    app.edit_project(|project, _refs| -> Result<(), String> {
        let mut data = project.gui_data();
        let Some(message) = data.messages.messages.get_mut(message_key) else {
            return Err("The message does not exist".to_owned());
        };
        update(message);
        let after = gui::write::write_messages(&data.messages);
        if let Some(change) = write_gui_file(project, "messages.toml", after)? {
            changes.push(change);
        }
        Ok(())
    })
    .ok_or_else(|| "No project open".to_owned())??;
    if changes.is_empty() {
        return Ok(false);
    }
    record_full_history_and_refresh(app, ui, key, label, changes, Vec::new(), false);
    Ok(true)
}
