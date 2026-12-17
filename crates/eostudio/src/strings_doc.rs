//! EDF string table documents (`client/strings/datNNN.toml`).
//!
//! The 0.0.28/0.3.x client stores its resource strings in `data/datNNN.edf`.
//! EO Studio keeps each decoded table as a TOML file under the project's
//! `client/strings/` folder (M2.4, `eostudio-formats/src/client.rs`). This
//! document edits that table as a grid (line number + text) with a filter box,
//! adding, inserting, removing and moving lines. Every edit is a
//! [`Command::SetClientFile`] on the document's undo stack, so the EDF encoding
//! name and trailing-newline flag are preserved by the canonical serializer.

use bevel::{
    Align, Alignment, Bevel, Button, Canvas, DockPanel, Edit, Grid, GridColumn, Handle, Label,
    Panel, Ui,
};
use eostudio_core::edit::Command;
use eostudio_core::project::Project;
use eostudio_formats::client::{edf_project_from_toml, edf_project_to_toml};
use eostudio_formats::edf::{EdfEncoding, EdfFile};

use crate::app::App;
use crate::documents::{DocKey, Document};
use crate::msg::{Msg, StringsMsg};
use crate::shell::status;

/// Width of the fixed Line column.
const LINE_COL_WIDTH: i32 = 58;
/// bevel Grid's default indicator column width (`grid.rs` `INDICATOR_WIDTH`).
const GRID_INDICATOR_WIDTH: i32 = 22;
/// bevel Grid's default row height, also the header row height (`grid.rs`).
const GRID_ROW_HEIGHT: i32 = 24;

/// Client display names for the numbered EDF files.
/// Source: eo-verity client/game-0.3.29k/Fileprotection.h:5-18 (`enum DataFile`).
pub fn edf_display_name(stem: &str) -> Option<&'static str> {
    match stem {
        "dat001" => Some("Credits"),
        "dat002" => Some("Credits Check"),
        "dat003" => Some("Word Filter"),
        "dat004" => Some("Song Names"),
        "dat005" => Some("English Dialog Texts"),
        "dat006" => Some("English UI Texts"),
        "dat007" => Some("Dutch Dialog Texts"),
        "dat008" => Some("Dutch UI Texts"),
        "dat009" => Some("Swedish Dialog Texts"),
        "dat010" => Some("Swedish UI Texts"),
        "dat011" => Some("Portuguese Dialog Texts"),
        "dat012" => Some("Portuguese UI Texts"),
        "dat013" => Some("Captcha"),
        _ => None,
    }
}

/// Plain-language description of an EDF encoding (the project TOML keys are
/// `"plain"`, `"line_scramble_7"` and `"whole_file_scramble_26"`).
pub fn edf_encoding_name(encoding: EdfEncoding) -> String {
    match encoding {
        EdfEncoding::Plain => "Plain text".to_owned(),
        EdfEncoding::LineScramble(divisor) => format!("Line-scrambled text (variant {divisor})"),
        EdfEncoding::WholeFileScramble(divisor) => {
            format!("File-scrambled text (variant {divisor})")
        }
    }
}

/// Widgets and model state for one open EDF document.
#[derive(Debug)]
pub struct StringsDoc {
    /// Project client file key, e.g. `strings/dat001.toml`.
    pub file: String,
    pub stem: String,
    pub edf: EdfFile,
    pub filter: String,
    /// Actual line indices passing the filter, in line order.
    pub visible: Vec<usize>,
    /// Selected actual line index.
    pub selected: Option<usize>,
    pub search: Handle<Edit<Msg>>,
    pub grid: Handle<Grid<Msg>>,
    pub info: Handle<Label>,
    pub add_button: Handle<Button<Msg>>,
    pub insert_button: Handle<Button<Msg>>,
    pub remove_button: Handle<Button<Msg>>,
    pub up_button: Handle<Button<Msg>>,
    pub down_button: Handle<Button<Msg>>,
    pub width: i32,
    pub height: i32,
}

/// Builds the EDF document widgets and state inside `root`.
pub fn build_strings_document(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    key: &DocKey,
    project: &Project,
) -> StringsDoc {
    let DocKey::Text(file) = key else {
        unreachable!("strings_doc::build_strings_document expects DocKey::Text");
    };
    let stem = file
        .strip_prefix("strings/")
        .and_then(|rest| rest.strip_suffix(".toml"))
        .unwrap_or(file)
        .to_owned();
    let edf = project
        .client_files
        .get(file)
        .and_then(|bytes| edf_project_from_toml(file, bytes).ok())
        .unwrap_or(EdfFile {
            encoding: EdfEncoding::Plain,
            lines: Vec::new(),
            trailing_newline: true,
        });
    let display = edf_display_name(&stem).unwrap_or(&stem).to_owned();
    let header = crate::shell::doc_header::build_default(
        ui,
        root,
        format!("{display} ({stem})"),
        format!("{stem} \u{00b7} string table"),
    );
    let toolbar = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 0, 36),
    );
    ui.add(
        toolbar,
        Label::new("Filter:")
            .show_accel_char(false)
            .bounds(8, 10, 40, 14),
    );
    let doc_key = key.clone();
    let search = ui.add(
        toolbar,
        Edit::new("")
            .placeholder("Filter items\u{2026}")
            .hint("Filter by text or line number")
            .bounds(46, 7, 150, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Strings(StringsMsg::Filter {
                        doc: doc.clone(),
                        text,
                    })
                }
            })
            .on_escape({
                let doc = doc_key.clone();
                Msg::Strings(StringsMsg::Filter {
                    doc,
                    text: String::new(),
                })
            }),
    );
    let button = |caption: &str, hint: &str, x: i32, width: i32, msg: StringsMsg| {
        Button::new(caption)
            .hint(hint)
            .bounds(x, 6, width, 23)
            .on_click(Msg::Strings(msg))
    };
    let add_button = ui.add(
        toolbar,
        button(
            "&Add",
            "Add a blank line at the end of the table",
            204,
            58,
            StringsMsg::AddLine {
                doc: doc_key.clone(),
            },
        ),
    );
    let insert_button = ui.add(
        toolbar,
        button(
            "&Insert",
            "Insert a blank line above the selected line",
            266,
            62,
            StringsMsg::InsertLine {
                doc: doc_key.clone(),
            },
        ),
    );
    let remove_button = ui.add(
        toolbar,
        button(
            "&Remove",
            "Remove the selected line",
            332,
            66,
            StringsMsg::RemoveLine {
                doc: doc_key.clone(),
            },
        ),
    );
    let up_button = ui.add(
        toolbar,
        button(
            "&Up",
            "Move the selected line up one place",
            402,
            44,
            StringsMsg::MoveLine {
                doc: doc_key.clone(),
                delta: -1,
            },
        ),
    );
    let down_button = ui.add(
        toolbar,
        button(
            "&Down",
            "Move the selected line down one place",
            450,
            52,
            StringsMsg::MoveLine {
                doc: doc_key.clone(),
                delta: 1,
            },
        ),
    );
    let info = header.detail;
    let body = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    // A transparent resize probe under the grid reports the body width so the
    // Text column fills the remaining space and follows document resizes.
    ui.add(
        body,
        Canvas::new().align(Align::Client).on_resize({
            let doc = doc_key.clone();
            move |size| {
                Msg::Strings(StringsMsg::Resize {
                    doc: doc.clone(),
                    width: size.width,
                    height: size.height,
                })
            }
        }),
    );
    let grid = ui.add(
        body,
        Grid::new()
            .align(Align::Client)
            .row_select(true)
            .bounds(0, 0, 0, 0)
            .column(
                GridColumn::new("Line")
                    .width(LINE_COL_WIDTH)
                    .alignment(Alignment::Right)
                    .read_only(),
            )
            .column(GridColumn::new("Text").width(520))
            .on_select({
                let doc = doc_key.clone();
                move |row, _col| {
                    Msg::Strings(StringsMsg::SelectLine {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Strings(StringsMsg::EditCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );
    let mut document = StringsDoc {
        file: file.clone(),
        stem,
        edf,
        filter: String::new(),
        visible: Vec::new(),
        selected: None,
        search,
        grid,
        info,
        add_button,
        insert_button,
        remove_button,
        up_button,
        down_button,
        width: 0,
        height: 0,
    };
    refresh_strings_doc(ui, &mut document, project);
    document
}

impl StringsDoc {
    fn recompute_visible(&mut self) {
        let needle = self.filter.to_lowercase();
        self.visible = self
            .edf
            .lines
            .iter()
            .enumerate()
            .filter(|(index, line)| {
                needle.is_empty()
                    || line.to_lowercase().contains(&needle)
                    || (index + 1).to_string().contains(&needle)
            })
            .map(|(index, _)| index)
            .collect();
    }
}

/// Width of the Text column that fills the grid's remaining client width,
/// accounting for its borders, indicator column and vertical scrollbar when
/// the visible rows overflow the document height.
fn text_column_width(ui: &Ui<Msg>, doc: &StringsDoc) -> i32 {
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0);
    let bar = metrics.scrollbar_size.max(0);
    let inner_height = (doc.height - border * 2).max(0);
    let rows_height = (doc.visible.len() as i32).saturating_mul(GRID_ROW_HEIGHT);
    let vbar = rows_height > inner_height - GRID_ROW_HEIGHT;
    let reserved = border * 2 + GRID_INDICATOR_WIDTH + LINE_COL_WIDTH + if vbar { bar } else { 0 };
    (doc.width - reserved).max(120)
}

/// Re-reads the EDF table from the project and updates the grid and labels.
pub fn refresh_strings_doc(ui: &mut Ui<Msg>, doc: &mut StringsDoc, project: &Project) {
    let old_selected = doc.selected;
    if let Some(bytes) = project.client_files.get(&doc.file) {
        match edf_project_from_toml(&doc.file, bytes) {
            Ok(edf) => doc.edf = edf,
            Err(error) => {
                ui[doc.info].set_caption(format!("Cannot read {}: {error}", doc.file));
                ui[doc.grid].set_cells(Vec::new());
                return;
            }
        }
    } else {
        doc.edf.lines.clear();
    }
    doc.recompute_visible();
    let cells: Vec<Vec<String>> = doc
        .visible
        .iter()
        .map(|&index| {
            vec![
                (index + 1).to_string(),
                doc.edf.lines.get(index).cloned().unwrap_or_default(),
            ]
        })
        .collect();
    ui[doc.grid].set_cells(cells);
    if doc.width > 0 {
        let text_width = text_column_width(ui, doc);
        ui[doc.grid].set_column_width(1, text_width);
    }
    let trailing = if doc.edf.trailing_newline {
        "final line break"
    } else {
        "no final line break"
    };
    let filtered = if doc.visible.len() == doc.edf.lines.len() {
        format!("{} lines", doc.edf.lines.len())
    } else {
        format!("{} of {} lines", doc.visible.len(), doc.edf.lines.len())
    };
    let encoding = edf_encoding_name(doc.edf.encoding);
    ui[doc.info].set_caption(format!(
        "{} \u{00b7} {encoding} \u{00b7} {trailing} \u{00b7} {filtered}",
        doc.stem
    ));
    let mut selected = old_selected.filter(|index| *index < doc.edf.lines.len());
    if selected.is_none() {
        selected = doc.visible.first().copied();
    }
    doc.selected = selected;
    if let Some(selected) = doc.selected
        && let Some(row) = doc.visible.iter().position(|index| *index == selected)
    {
        ui[doc.grid].select(Some((row, 1)));
    } else {
        ui[doc.grid].select(None);
    }
    sync_strings_buttons(ui, doc);
}

fn sync_strings_buttons(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    let total = doc.edf.lines.len();
    ui[doc.add_button].set_enabled(true);
    ui[doc.insert_button].set_enabled(doc.selected.is_some());
    ui[doc.remove_button].set_enabled(doc.selected.is_some());
    ui[doc.up_button].set_enabled(doc.selected.is_some_and(|index| index > 0));
    ui[doc.down_button].set_enabled(doc.selected.is_some_and(|index| index + 1 < total));
}

/// Opens or focuses an EDF document panel.
pub fn open_strings_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let DocKey::Text(file) = key else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    if !project.client_files.contains_key(file) {
        return;
    }
    let title = crate::documents::document_title(Some(&project), key);
    let id = key.panel_id();
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(app.dock, DockPanel::new(title.as_str()).id(id), content);
    let strings = build_strings_document(ui, root, key, &project);
    let mut document = Document::new(key.clone(), panel, None, None, None);
    document.strings = Some(strings);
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

/// Selects a 1-based EDF line for Find/Problems navigation.
pub fn focus_strings_line(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, line: u32) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(document) = app
        .documents
        .iter_mut()
        .find(|document| &document.key == key)
    else {
        return;
    };
    let Some(doc) = document.strings.as_mut() else {
        return;
    };
    let actual = (line.max(1) as usize) - 1;
    if actual >= doc.edf.lines.len() {
        return;
    }
    if !doc.visible.contains(&actual) {
        doc.filter.clear();
        ui[doc.search].set_text("");
        refresh_strings_doc(ui, doc, &project);
    }
    doc.selected = Some(actual);
    if let Some(row) = doc.visible.iter().position(|index| *index == actual) {
        ui[doc.grid].select(Some((row, 1)));
        ui[doc.grid].ensure_visible((row, 1));
        ui.focus(doc.grid);
    }
}

impl App {
    pub(crate) fn handle_strings_message(&mut self, ui: &mut Ui<Msg>, message: StringsMsg) {
        match message {
            StringsMsg::Filter { doc, text } => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(document) = self.documents.iter_mut().find(|d| d.key == doc) else {
                    return;
                };
                let Some(strings) = document.strings.as_mut() else {
                    return;
                };
                strings.filter = text;
                // Keep the edit box in step with scripted messages and Esc.
                if ui[strings.search].text() != strings.filter {
                    let filter = strings.filter.clone();
                    ui[strings.search].set_text(filter);
                }
                refresh_strings_doc(ui, strings, &project);
                if strings
                    .selected
                    .is_none_or(|index| !strings.visible.contains(&index))
                {
                    strings.selected = strings.visible.first().copied();
                    refresh_strings_doc(ui, strings, &project);
                }
            }
            StringsMsg::SelectLine { doc, row } => {
                let Some(document) = self.documents.iter_mut().find(|d| d.key == doc) else {
                    return;
                };
                let Some(strings) = document.strings.as_mut() else {
                    return;
                };
                strings.selected = strings.visible.get(row).copied();
                sync_strings_buttons(ui, strings);
            }
            StringsMsg::Resize { doc, width, height } => {
                let Some(document) = self.documents.iter_mut().find(|d| d.key == doc) else {
                    return;
                };
                let Some(strings) = document.strings.as_mut() else {
                    return;
                };
                if width <= 0 || (strings.width == width && strings.height == height) {
                    return;
                }
                strings.width = width;
                strings.height = height;
                let text_width = text_column_width(ui, strings);
                ui[strings.grid].set_column_width(1, text_width);
            }
            StringsMsg::EditCell {
                doc,
                row,
                col,
                text,
            } => {
                if col != 1 {
                    return;
                }
                let prepared = {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    let DocKey::Text(file) = &doc else {
                        return;
                    };
                    let Some(document) = self.documents.iter().find(|d| d.key == doc) else {
                        return;
                    };
                    let Some(strings) = document.strings.as_ref() else {
                        return;
                    };
                    let Some(&actual) = strings.visible.get(row) else {
                        return;
                    };
                    if strings.edf.lines.get(actual) == Some(&text) {
                        return;
                    }
                    let old_bytes = open.project.client_files.get(file).cloned();
                    let mut edf = match old_bytes
                        .as_deref()
                        .ok_or_else(|| "missing EDF file".to_owned())
                        .and_then(|bytes| {
                            edf_project_from_toml(file, bytes).map_err(|error| error.to_string())
                        }) {
                        Ok(edf) => edf,
                        Err(error) => {
                            status::set_message(ui, self.status, error);
                            return;
                        }
                    };
                    if actual >= edf.lines.len() {
                        return;
                    }
                    edf.lines[actual] = text;
                    let new_bytes = match edf_project_to_toml(&edf) {
                        Ok(bytes) => bytes,
                        Err(error) => {
                            status::set_message(ui, self.status, error.to_string());
                            return;
                        }
                    };
                    (file.clone(), old_bytes, new_bytes, actual)
                };
                let (file, old_bytes, new_bytes, actual) = prepared;
                let command = Command::SetClientFile {
                    path: format!("client/{file}"),
                    before: old_bytes,
                    after: Some(new_bytes),
                };
                if let Err(error) = self.execute_command(ui, &doc, command, true) {
                    status::set_message(ui, self.status, error);
                    return;
                }
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                    && let Some(strings) = document.strings.as_mut()
                {
                    strings.selected = Some(actual);
                    refresh_strings_doc(ui, strings, &project);
                }
            }
            StringsMsg::AddLine { doc } => {
                let len = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.strings.as_ref())
                    .map(|strings| strings.edf.lines.len())
                    .unwrap_or(0);
                let message = format!("Added line {}", len + 1);
                self.strings_line_edit(ui, &doc, false, Some(len), &message, |edf| {
                    edf.lines.push(String::new());
                    Ok(len)
                });
            }
            StringsMsg::InsertLine { doc } => {
                let selected = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.strings.as_ref())
                    .and_then(|strings| strings.selected);
                let len = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.strings.as_ref())
                    .map(|strings| strings.edf.lines.len())
                    .unwrap_or(0);
                let index = selected.unwrap_or(len).min(len);
                let message = format!("Inserted line {}", index + 1);
                self.strings_line_edit(ui, &doc, false, Some(index), &message, |edf| {
                    let at = index.min(edf.lines.len());
                    edf.lines.insert(at, String::new());
                    Ok(at)
                });
            }
            StringsMsg::RemoveLine { doc } => {
                let selected = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.strings.as_ref())
                    .and_then(|strings| strings.selected);
                let Some(index) = selected else {
                    status::set_message(ui, self.status, "Select a line to remove");
                    return;
                };
                let next_selected = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.strings.as_ref())
                    .map(|strings| {
                        let remaining = strings.edf.lines.len().saturating_sub(1);
                        (index < remaining)
                            .then_some(index)
                            .or_else(|| (remaining > 0).then_some(remaining - 1))
                    })
                    .unwrap_or(None);
                let message = format!("Removed line {}", index + 1);
                self.strings_line_edit(ui, &doc, false, next_selected, &message, |edf| {
                    if index < edf.lines.len() {
                        edf.lines.remove(index);
                    }
                    Ok(index)
                });
            }
            StringsMsg::MoveLine { doc, delta } => {
                let selected = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.strings.as_ref())
                    .and_then(|strings| strings.selected);
                let Some(index) = selected else {
                    status::set_message(ui, self.status, "Select a line to move");
                    return;
                };
                let len = self
                    .documents
                    .iter()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.strings.as_ref())
                    .map(|strings| strings.edf.lines.len())
                    .unwrap_or(0);
                let target = index as i32 + delta;
                if target < 0 || target as usize >= len {
                    status::set_message(ui, self.status, "Cannot move the line further");
                    return;
                }
                let target = target as usize;
                let message = format!("Moved line to {}", target + 1);
                self.strings_line_edit(ui, &doc, false, Some(target), &message, |edf| {
                    if index < edf.lines.len() && target < edf.lines.len() {
                        let line = edf.lines.remove(index);
                        edf.lines.insert(target, line);
                    }
                    Ok(target)
                });
            }
        }
    }

    fn strings_line_edit(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        coalesce: bool,
        neutral: Option<usize>,
        message: &str,
        mutate: impl FnOnce(&mut EdfFile) -> Result<usize, String>,
    ) {
        let _ = neutral;
        let prepared = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let DocKey::Text(file) = doc else {
                return;
            };
            let old_bytes = open.project.client_files.get(file).cloned();
            let Some(bytes) = old_bytes.as_deref() else {
                return;
            };
            let mut edf = match edf_project_from_toml(file, bytes) {
                Ok(edf) => edf,
                Err(error) => {
                    status::set_message(ui, self.status, error.to_string());
                    return;
                }
            };
            let selected = match mutate(&mut edf) {
                Ok(index) => index,
                Err(error) => {
                    status::set_message(ui, self.status, error);
                    return;
                }
            };
            let new_bytes = match edf_project_to_toml(&edf) {
                Ok(bytes) => bytes,
                Err(error) => {
                    status::set_message(ui, self.status, error.to_string());
                    return;
                }
            };
            (
                file.clone(),
                old_bytes,
                new_bytes,
                selected,
                edf.lines.len(),
            )
        };
        let (file, old_bytes, new_bytes, selected, new_len) = prepared;
        let command = Command::SetClientFile {
            path: format!("client/{file}"),
            before: old_bytes,
            after: Some(new_bytes),
        };
        if let Err(error) = self.execute_command(ui, doc, command, coalesce) {
            status::set_message(ui, self.status, error);
            return;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if let Some(document) = self.documents.iter_mut().find(|d| &d.key == doc)
            && let Some(strings) = document.strings.as_mut()
        {
            strings.selected = (new_len > 0).then_some(selected.min(new_len - 1));
            refresh_strings_doc(ui, strings, &project);
        }
        status::set_message(ui, self.status, message);
    }
}
