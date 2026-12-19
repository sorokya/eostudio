//! EDF string table documents (`client/strings/datNNN.toml`).
//!
//! The 0.0.28/0.3.x client stores its resource strings in `data/datNNN.edf`.
//! EO Studio keeps each decoded table as a TOML file under the project's
//! `client/strings/` folder (M2.4, `eostudio-formats/src/client.rs`). This
//! document edits that data according to the project's `schema/strings.toml`:
//!
//! - line tables: a grid of line number + text with a filter box, adding,
//!   inserting, removing and moving lines;
//! - list tables (`dat003` word filter): one row per word, written back as
//!   one line of delimiter-terminated words (eo-verity
//!   `client/game/Packetcontrols.cpp:52-79`);
//! - derived tables (`dat002` credits check): generated read-only from the
//!   credits table (`client/game/Ctrl_credits.cpp:141-214`);
//! - grouped language tables (dialog and UI texts): one row per string id
//!   with one column per language defined in the schema, editing the target
//!   language's file.
//!
//! Every edit is a [`Command::SetClientFile`] on the document's undo stack,
//! so the EDF encoding name and trailing-newline flag are preserved by the
//! canonical serializer. EDF entries are CRLF-delimited lines and the shipped
//! tables contain no embedded line breaks, so each cell uses the grid's
//! single-line editor.

use bevel::{
    Align, Alignment, Anchors, Bevel, Button, Canvas, DockPanel, Edit, Grid, GridColumn, Handle,
    Label, LinkLabel, Panel, Ui,
};
use eostudio_core::edit::Command;
use eostudio_core::project::Project;
use eostudio_core::schema::StringLayout;
use eostudio_formats::client::{edf_project_from_toml, edf_project_to_toml};
use eostudio_formats::edf::{self, EdfEncoding, EdfFile};

use crate::app::App;
use crate::documents::{DocKey, Document};
use crate::msg::{DocumentMsg, Msg, StringsMsg};
use crate::shell::status;

/// Width of the fixed Line/No./ID column.
const LINE_COL_WIDTH: i32 = 58;
/// bevel Grid's default indicator column width (`grid.rs` `INDICATOR_WIDTH`).
const GRID_INDICATOR_WIDTH: i32 = 22;
/// bevel Grid's default row height, also the header row height (`grid.rs`).
const GRID_ROW_HEIGHT: i32 = 24;
/// Minimum width of one language column in a grouped table.
const MIN_LANGUAGE_COL_WIDTH: i32 = 80;
/// Initial width of a language column before the grid fills its body.
const LANGUAGE_COL_WIDTH: i32 = 180;

/// How a string table's rows are presented, resolved from `schema/strings.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StringsMode {
    /// One row per line (`dat001`, `dat004`, ...).
    Lines,
    /// One row per word; written back as one delimiter-terminated line (`dat003`).
    List { delimiter: char },
    /// Generated read-only from a source table (`dat002` credits check).
    Derived {
        kind: StringDerivedKind,
        source: String,
    },
    /// One row per string id with one column per language from the schema.
    Group {
        id: String,
        title: String,
        columns: Vec<(String, String)>,
    },
}

/// A generated derived-string rule (mirrors the schema's `derived` value).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StringDerivedKind {
    CreditsCheck,
}

impl From<eostudio_core::schema::StringDerived> for StringDerivedKind {
    fn from(kind: eostudio_core::schema::StringDerived) -> Self {
        match kind {
            eostudio_core::schema::StringDerived::CreditsCheck => Self::CreditsCheck,
        }
    }
}

/// One language column's loaded state in a grouped document.
#[derive(Debug, Clone)]
pub struct GroupedColumn {
    /// EDF file stem (`dat005`).
    pub file: String,
    pub lines: Vec<String>,
}

/// Loaded columns and row count of a multilingual grouped document.
#[derive(Debug, Clone, Default)]
pub struct GroupedStrings {
    pub columns: Vec<GroupedColumn>,
    pub row_count: usize,
}

/// Widgets and model state for one open EDF document.
#[derive(Debug)]
pub struct StringsDoc {
    /// Canonical project client file key: `strings/datNNN.toml`, or the first
    /// language file of a schema group for grouped documents.
    pub file: String,
    /// Presentation resolved from the schema.
    pub mode: StringsMode,
    /// Logical lines: table lines, or list words for `StringsMode::List`.
    pub edf: EdfFile,
    /// Loaded columns for `StringsMode::Group`.
    pub group: Option<GroupedStrings>,
    /// Derived generated file: read-only.
    pub read_only: bool,
    pub filter: String,
    /// Actual row indices passing the filter, in row order.
    pub visible: Vec<usize>,
    /// Selected actual row index.
    pub selected: Option<usize>,
    pub search: Handle<Edit<Msg>>,
    pub grid: Handle<Grid<Msg>>,
    pub info: Handle<Label>,
    /// Header title label, used to keep the file/encoding tooltip current.
    pub title_label: Handle<Label>,
    pub add_button: Handle<Button<Msg>>,
    pub insert_button: Handle<Button<Msg>>,
    pub remove_button: Handle<Button<Msg>>,
    pub up_button: Handle<Button<Msg>>,
    pub down_button: Handle<Button<Msg>>,
    pub sort_button: Handle<Button<Msg>>,
    /// Derived pages replace the grid with a read-only explanation page.
    pub derived_page: Option<Handle<Panel>>,
    pub derived_explanation: Option<Handle<Label>>,
    pub derived_value: Option<Handle<Edit<Msg>>>,
    pub derived_link: Option<Handle<LinkLabel<Msg>>>,
    pub width: i32,
    pub height: i32,
}

/// Display name for an EDF file stem from the project schema, falling back to
/// a humanised stem.
pub fn edf_title_from_schema(project: Option<&Project>, stem: &str) -> String {
    project
        .and_then(|project| project.string_schema.table(stem))
        .map(|table| table.title.clone())
        .unwrap_or_else(|| crate::display::humanize_slug(stem))
        .to_owned()
}

/// The canonical project file key for a string document request. Any table
/// file listed in a schema group maps to its group's document (keyed by the
/// first language column's file).
pub fn canonical_string_document(project: &Project, file: &str) -> Option<String> {
    let stem = file.strip_prefix("strings/")?.strip_suffix(".toml")?;
    if let Some((group, _)) = project.string_schema.group_for_file(stem)
        && let Some(first) = group.columns.first()
    {
        return Some(format!("strings/{}.toml", first.file));
    }
    Some(file.to_owned())
}

/// Whether a `strings/...toml` document key currently has content to show
/// (a stored client file, a schema group, or a generated derived table).
pub fn string_document_available(project: &Project, file: &str) -> bool {
    let Some(stem) = file
        .strip_prefix("strings/")
        .and_then(|rest| rest.strip_suffix(".toml"))
    else {
        return false;
    };
    if project.string_schema.is_grouped(stem) {
        return true;
    }
    if project
        .string_schema
        .table(stem)
        .is_some_and(|table| table.is_derived())
    {
        return true;
    }
    project.client_files.contains_key(file)
}

fn resolve_mode(project: &Project, file: &str) -> StringsMode {
    let Some(stem) = file
        .strip_prefix("strings/")
        .and_then(|rest| rest.strip_suffix(".toml"))
    else {
        return StringsMode::Lines;
    };
    if let Some((group, _)) = project.string_schema.group_for_file(stem) {
        return StringsMode::Group {
            id: group.id.clone(),
            title: group.title.clone(),
            columns: group
                .columns
                .iter()
                .map(|column| (column.language.clone(), column.file.clone()))
                .collect(),
        };
    }
    match project.string_schema.table(stem).map(|table| &table.layout) {
        Some(StringLayout::Lines) | None => StringsMode::Lines,
        Some(StringLayout::List { delimiter }) => StringsMode::List {
            delimiter: *delimiter,
        },
        Some(StringLayout::Derived { kind, source }) => StringsMode::Derived {
            kind: (*kind).into(),
            source: source.clone(),
        },
    }
}

/// Splits the word-filter line on its delimiter. The game writes each word
/// followed by the delimiter (`word:word:`), so trailing delimiter does not
/// produce an extra word; other empty tokens are kept.
pub fn parse_list_words(edf: &EdfFile, delimiter: char) -> Vec<String> {
    let text = edf.lines.first().map(String::as_str).unwrap_or("");
    if text.is_empty() {
        return Vec::new();
    }
    let mut words: Vec<String> = text.split(delimiter).map(str::to_owned).collect();
    if text.ends_with(delimiter) {
        words.pop();
    }
    words
}

/// Formats words as the game's single delimiter-terminated line (each word
/// followed by the delimiter, matching the shipped `dat003.edf`).
pub fn format_list_words(words: &[String], delimiter: char) -> Vec<String> {
    if words.is_empty() {
        return Vec::new();
    }
    let mut line = String::new();
    for word in words {
        line.push_str(word);
        line.push(delimiter);
    }
    vec![line]
}

fn list_encoding_default(project: &Project, file: &str) -> EdfEncoding {
    let stem = file
        .strip_prefix("strings/")
        .and_then(|rest| rest.strip_suffix(".toml"));
    stem.and_then(|stem| project.string_schema.table(stem))
        .map_or(EdfEncoding::Plain, |table| table.encoding)
}

fn load_edf(project: &Project, file: &str) -> Result<Option<EdfFile>, String> {
    match project.client_files.get(file) {
        Some(bytes) => edf_project_from_toml(file, bytes)
            .map(Some)
            .map_err(|error| error.to_string()),
        None => Ok(None),
    }
}

fn credits_check_value(project: &Project, source: &str, kind: StringDerivedKind) -> Option<String> {
    let source_file = format!("strings/{source}.toml");
    let source_edf = load_edf(project, &source_file).ok()??;
    let raw = edf::encode_file(&source_edf).ok()?;
    Some(match kind {
        StringDerivedKind::CreditsCheck => edf::credits_check_text(&raw),
    })
}

/// Header tooltip: the game file name(s) and encoding jargon live here only.
fn strings_header_hint(project: &Project, file: &str, mode: &StringsMode) -> String {
    match mode {
        StringsMode::Group { columns, .. } => {
            let entries: Vec<(String, String, EdfEncoding)> = columns
                .iter()
                .map(|(language, stem)| {
                    let encoding = list_encoding_default(project, &format!("strings/{stem}.toml"));
                    (language.clone(), stem.clone(), encoding)
                })
                .collect();
            crate::display::strings_group_hint(&entries)
        }
        _ => {
            let stem = file
                .strip_prefix("strings/")
                .and_then(|rest| rest.strip_suffix(".toml"))
                .unwrap_or(file);
            crate::display::strings_file_hint(stem, list_encoding_default(project, file))
        }
    }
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
    let file = canonical_string_document(project, file).unwrap_or_else(|| file.clone());
    let mode = resolve_mode(project, &file);
    let encoding = list_encoding_default(project, &file);
    let edf = EdfFile {
        encoding,
        lines: Vec::new(),
        trailing_newline: true,
    };
    let display = crate::documents::document_title(Some(project), &DocKey::Text(file.clone()));
    let detail = match &mode {
        StringsMode::Derived { source, .. } => {
            let title = edf_title_from_schema(Some(project), source);
            crate::display::strings_derived_detail(&title)
        }
        _ => String::new(),
    };
    let header = crate::shell::doc_header::build_default(ui, root, &display, &detail);
    let hint = strings_header_hint(project, &file, &mode);
    ui[header.title].set_hint(hint.clone());
    ui[header.detail].set_hint(hint);
    let is_derived = matches!(mode, StringsMode::Derived { .. });
    let toolbar = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 0, 36)
            .visible(!is_derived),
    );
    let is_list = matches!(mode, StringsMode::List { .. });
    let is_lines = matches!(mode, StringsMode::Lines);
    let can_edit_rows = is_lines || is_list;
    let doc_key = DocKey::Text(file.clone());
    let search = ui.add(
        toolbar,
        Edit::new("")
            .placeholder("Filter\u{2026}")
            .accessible_name("Filter")
            .hint("Filter by text or line number")
            .bounds(8, 7, 188, 21)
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
    let row_word = if is_list { "word" } else { "line" };
    let add_button = ui.add(
        toolbar,
        button(
            "&Add",
            if is_list {
                "Add a blank word at the end of the list"
            } else if is_lines {
                "Add a blank line at the end of the table"
            } else {
                "Add"
            },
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
            if can_edit_rows {
                if is_list {
                    "Insert a blank word above the selected word"
                } else {
                    "Insert a blank line above the selected line"
                }
            } else {
                "Insert"
            },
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
            if can_edit_rows {
                if is_list {
                    "Remove the selected word"
                } else {
                    "Remove the selected line"
                }
            } else {
                "Remove"
            },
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
            &format!("Move the selected {row_word} up one place"),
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
            &format!("Move the selected {row_word} down one place"),
            450,
            52,
            StringsMsg::MoveLine {
                doc: doc_key.clone(),
                delta: 1,
            },
        ),
    );
    let sort_button = ui.add(
        toolbar,
        button(
            "&Sort",
            "Sort the words alphabetically",
            506,
            50,
            StringsMsg::SortWords {
                doc: doc_key.clone(),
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
    let mut derived_page = None;
    let mut derived_explanation = None;
    let mut derived_value = None;
    let mut derived_link = None;
    if let StringsMode::Derived { kind, source } = &mode {
        let source_title = edf_title_from_schema(Some(project), source);
        let page = ui.add(
            body,
            Panel::new()
                .bevel_outer(Bevel::None)
                .align(Align::Client)
                .bounds(0, 0, 0, 0),
        );
        let explanation_text = crate::display::strings_derived_explanation(&source_title);
        let explanation = ui.add(
            page,
            Label::new(explanation_text)
                .show_accel_char(false)
                .word_wrap(true)
                .auto_size(false)
                .anchors(Anchors::LEFT | Anchors::TOP | Anchors::RIGHT)
                .bounds(20, 18, 620, 62),
        );
        ui.add(
            page,
            Label::new(crate::display::strings_derived_value_label())
                .show_accel_char(false)
                .bold(true)
                .anchors(Anchors::LEFT | Anchors::TOP)
                .bounds(20, 88, 220, 16),
        );
        let initial_value = credits_check_value(project, source, *kind).unwrap_or_default();
        let value = ui.add(
            page,
            Edit::new(initial_value)
                .read_only(true)
                .accessible_name("Credits check value")
                .hint("Current value written to the game file when you export")
                .anchors(Anchors::LEFT | Anchors::TOP)
                .bounds(20, 106, 360, 23),
        );
        let source_file = format!("strings/{source}.toml");
        let link_label = crate::display::strings_derived_link(&source_title);
        let link = ui.add(
            page,
            LinkLabel::new(link_label)
                .hint(format!("Open {source_title}"))
                .anchors(Anchors::LEFT | Anchors::TOP)
                .bounds(20, 140, 180, 18)
                .on_click(Msg::Document(DocumentMsg::Open(DocKey::Text(source_file)))),
        );
        derived_page = Some(page);
        derived_explanation = Some(explanation);
        derived_value = Some(value);
        derived_link = Some(link);
    }
    let mut grid_builder = Grid::new()
        .accessible_name("Client strings")
        .align(Align::Client)
        .row_select(true)
        .visible(!is_derived)
        .bounds(0, 0, 0, 0);
    match &mode {
        StringsMode::Group { columns, .. } => {
            grid_builder = grid_builder.column(
                GridColumn::new("ID")
                    .width(LINE_COL_WIDTH)
                    .alignment(Alignment::Right)
                    .read_only(),
            );
            for (language, _) in columns {
                grid_builder = grid_builder
                    .column(GridColumn::new(language.clone()).width(LANGUAGE_COL_WIDTH));
            }
        }
        StringsMode::List { .. } => {
            grid_builder = grid_builder
                .column(
                    GridColumn::new("No.")
                        .width(LINE_COL_WIDTH)
                        .alignment(Alignment::Right)
                        .read_only(),
                )
                .column(GridColumn::new("Word").width(520));
        }
        StringsMode::Derived { .. } => {
            grid_builder = grid_builder
                .column(
                    GridColumn::new("Line")
                        .width(LINE_COL_WIDTH)
                        .alignment(Alignment::Right)
                        .read_only(),
                )
                .column(GridColumn::new("Text").width(520).read_only());
        }
        StringsMode::Lines => {
            grid_builder = grid_builder
                .column(
                    GridColumn::new("Line")
                        .width(LINE_COL_WIDTH)
                        .alignment(Alignment::Right)
                        .read_only(),
                )
                .column(GridColumn::new("Text").width(520));
        }
    }
    let grid = ui.add(
        body,
        grid_builder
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
        mode,
        edf,
        group: None,
        read_only: false,
        filter: String::new(),
        visible: Vec::new(),
        selected: None,
        search,
        grid,
        info,
        title_label: header.title,
        add_button,
        insert_button,
        remove_button,
        up_button,
        down_button,
        sort_button,
        derived_page,
        derived_explanation,
        derived_value,
        derived_link,
        width: 0,
        height: 0,
    };
    refresh_strings_doc(ui, &mut document, project);
    document
}

impl StringsDoc {
    /// Number of logical rows in this document.
    pub fn row_count(&self) -> usize {
        match &self.mode {
            StringsMode::Group { .. } => self.group.as_ref().map_or(0, |group| group.row_count),
            _ => self.edf.lines.len(),
        }
    }

    fn recompute_visible(&mut self) {
        let needle = self.filter.to_lowercase();
        if let StringsMode::Group { .. } = self.mode {
            let Some(group) = self.group.as_ref() else {
                self.visible.clear();
                return;
            };
            self.visible = (0..group.row_count)
                .filter(|&row| {
                    needle.is_empty()
                        || (row + 1).to_string().contains(&needle)
                        || group.columns.iter().any(|column| {
                            column
                                .lines
                                .get(row)
                                .is_some_and(|line| line.to_lowercase().contains(&needle))
                        })
                })
                .collect();
            return;
        }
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

fn scroll_metrics(ui: &Ui<Msg>, doc: &StringsDoc) -> (i32, i32, bool) {
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0);
    let bar = metrics.scrollbar_size.max(0);
    let inner_height = (doc.height - border * 2).max(0);
    let rows_height = (doc.visible.len() as i32).saturating_mul(GRID_ROW_HEIGHT);
    let vbar = rows_height > inner_height - GRID_ROW_HEIGHT;
    (border, bar, vbar)
}

/// Width of the Text column that fills the grid's remaining client width,
/// accounting for its borders, indicator column and vertical scrollbar.
fn text_column_width(ui: &Ui<Msg>, doc: &StringsDoc) -> i32 {
    let (border, bar, vbar) = scroll_metrics(ui, doc);
    let reserved = border * 2 + GRID_INDICATOR_WIDTH + LINE_COL_WIDTH + if vbar { bar } else { 0 };
    (doc.width - reserved).max(120)
}

/// Resize the content columns to fill the current document width.
fn resize_columns(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    if doc.width <= 0 {
        return;
    }
    match &doc.mode {
        StringsMode::Group { columns, .. } => {
            let (border, bar, vbar) = scroll_metrics(ui, doc);
            let reserved = border * 2 + GRID_INDICATOR_WIDTH + if vbar { bar } else { 0 };
            let available = (doc.width - reserved).max(0);
            let count = columns.len() as i32;
            if count == 0 {
                return;
            }
            let id_width = LINE_COL_WIDTH.min(available / 2);
            ui[doc.grid].set_column_width(0, id_width);
            let rest = (available - id_width).max(count * MIN_LANGUAGE_COL_WIDTH);
            let base = rest / count;
            let extra = rest - base * count;
            for index in 0..columns.len() {
                let width = base + i32::from((index as i32) < extra);
                ui[doc.grid].set_column_width(index + 1, width.max(MIN_LANGUAGE_COL_WIDTH));
            }
        }
        _ => {
            let text_width = text_column_width(ui, doc);
            ui[doc.grid].set_column_width(1, text_width);
        }
    }
}

/// Updates the grid tooltip to the full text of the selected text cell.
fn update_strings_hint(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    let Some(actual) = doc.selected else {
        ui[doc.grid].set_hint("");
        return;
    };
    let col = ui[doc.grid].caret().map(|(_, col)| col).unwrap_or(1);
    let text = if col == 0 {
        String::new()
    } else {
        match &doc.mode {
            StringsMode::Lines | StringsMode::List { .. } => {
                doc.edf.lines.get(actual).cloned().unwrap_or_default()
            }
            StringsMode::Group { .. } => doc
                .group
                .as_ref()
                .and_then(|group| group.columns.get(col - 1))
                .and_then(|column| column.lines.get(actual))
                .cloned()
                .unwrap_or_default(),
            StringsMode::Derived { .. } => String::new(),
        }
    };
    ui[doc.grid].set_hint(text);
}

/// Re-reads the EDF table from the project and updates the grid and labels.
pub fn refresh_strings_doc(ui: &mut Ui<Msg>, doc: &mut StringsDoc, project: &Project) {
    let old_selected = doc.selected;
    let old_col = ui[doc.grid].caret().map(|(_, col)| col).unwrap_or(1);
    let mode = resolve_mode(project, &doc.file);
    doc.mode = mode.clone();
    doc.read_only = matches!(mode, StringsMode::Derived { .. });
    let is_derived = matches!(mode, StringsMode::Derived { .. });
    let hint = strings_header_hint(project, &doc.file, &mode);
    ui[doc.title_label].set_hint(hint.clone());
    ui[doc.info].set_hint(hint);
    ui[doc.grid].set_visible(!is_derived);
    if let Some(page) = doc.derived_page {
        ui[page].set_visible(is_derived);
    }
    let mut error: Option<String> = None;
    doc.group = None;
    match &mode {
        StringsMode::Lines => {
            let encoding = list_encoding_default(project, &doc.file);
            match load_edf(project, &doc.file) {
                Ok(Some(edf)) => doc.edf = edf,
                Ok(None) => {
                    doc.edf = EdfFile {
                        encoding,
                        lines: Vec::new(),
                        trailing_newline: false,
                    }
                }
                Err(message) => error = Some(message),
            }
        }
        StringsMode::List { delimiter } => {
            let encoding = list_encoding_default(project, &doc.file);
            match load_edf(project, &doc.file) {
                Ok(Some(raw)) => {
                    let words = parse_list_words(&raw, *delimiter);
                    doc.edf = EdfFile {
                        encoding: raw.encoding,
                        lines: words,
                        trailing_newline: raw.trailing_newline,
                    };
                }
                Ok(None) => {
                    doc.edf = EdfFile {
                        encoding,
                        lines: Vec::new(),
                        trailing_newline: false,
                    }
                }
                Err(message) => error = Some(message),
            }
        }
        StringsMode::Derived { kind, source } => {
            let encoding = list_encoding_default(project, &doc.file);
            let value = credits_check_value(project, source, *kind).unwrap_or_default();
            let source_title = edf_title_from_schema(Some(project), source);
            if let Some(handle) = doc.derived_value
                && ui[handle].text() != value
            {
                ui[handle].set_text(value.clone());
            }
            if let Some(label) = doc.derived_explanation {
                ui[label].set_caption(crate::display::strings_derived_explanation(&source_title));
            }
            if let Some(link) = doc.derived_link {
                ui[link].set_caption(crate::display::strings_derived_link(&source_title));
            }
            doc.edf = EdfFile {
                encoding,
                lines: if value.is_empty() {
                    Vec::new()
                } else {
                    vec![value]
                },
                trailing_newline: false,
            };
        }
        StringsMode::Group { id, columns, .. } => {
            let mut loaded = GroupedStrings::default();
            for (language, file_stem) in columns {
                let project_file = format!("strings/{file_stem}.toml");
                let encoding = list_encoding_default(project, &project_file);
                match load_edf(project, &project_file) {
                    Ok(Some(edf)) => {
                        loaded.row_count = loaded.row_count.max(edf.lines.len());
                        let _ = language;
                        loaded.columns.push(GroupedColumn {
                            file: file_stem.clone(),
                            lines: edf.lines,
                        });
                    }
                    Ok(None) => {
                        let _ = (id, language, encoding);
                        loaded.columns.push(GroupedColumn {
                            file: file_stem.clone(),
                            lines: Vec::new(),
                        });
                    }
                    Err(message) => {
                        error = Some(message);
                        let _ = (language, encoding);
                        loaded.columns.push(GroupedColumn {
                            file: file_stem.clone(),
                            lines: Vec::new(),
                        });
                    }
                }
            }
            doc.group = Some(loaded);
        }
    }
    if let Some(error) = error {
        ui[doc.info].set_caption(format!("Cannot read this string table: {error}"));
        ui[doc.grid].set_cells(Vec::new());
        doc.visible.clear();
        doc.selected = None;
        sync_strings_buttons(ui, doc);
        return;
    }
    if let StringsMode::Derived { source, .. } = &mode {
        let source_title = edf_title_from_schema(Some(project), source);
        ui[doc.info].set_caption(crate::display::strings_derived_detail(&source_title));
        ui[doc.grid].set_cells(Vec::new());
        doc.visible.clear();
        doc.selected = None;
        sync_strings_buttons(ui, doc);
        return;
    }
    doc.recompute_visible();
    let cells: Vec<Vec<String>> = match &mode {
        StringsMode::Group { .. } => {
            let group = doc.group.as_ref();
            let row_count = group.map_or(0, |group| group.row_count);
            doc.visible
                .iter()
                .filter(|row| **row < row_count)
                .map(|&row| {
                    let mut cells = Vec::with_capacity(1 + group.map_or(0, |g| g.columns.len()));
                    cells.push((row + 1).to_string());
                    if let Some(group) = group {
                        for column in &group.columns {
                            cells.push(column.lines.get(row).cloned().unwrap_or_default());
                        }
                    }
                    cells
                })
                .collect()
        }
        _ => doc
            .visible
            .iter()
            .map(|&index| {
                vec![
                    (index + 1).to_string(),
                    doc.edf.lines.get(index).cloned().unwrap_or_default(),
                ]
            })
            .collect(),
    };
    ui[doc.grid].set_cells(cells);
    resize_columns(ui, doc);
    let total = doc.row_count();
    match &mode {
        StringsMode::Lines => {
            let filtered = if doc.visible.len() == total {
                format!("{total} lines")
            } else {
                format!("{} of {total} lines", doc.visible.len())
            };
            ui[doc.info].set_caption(crate::display::strings_detail(&filtered));
        }
        StringsMode::List { .. } => {
            let filtered = if doc.visible.len() == total {
                format!("{total} words")
            } else {
                format!("{} of {total} words", doc.visible.len())
            };
            ui[doc.info].set_caption(crate::display::strings_list_detail(&filtered));
        }
        StringsMode::Derived { .. } => {}
        StringsMode::Group { title, columns, .. } => {
            let filtered = if doc.visible.len() == total {
                format!("{total} texts")
            } else {
                format!("{} of {total} texts", doc.visible.len())
            };
            ui[doc.info].set_caption(crate::display::strings_group_detail(
                title,
                columns.len(),
                &filtered,
            ));
        }
    }
    let mut selected = old_selected.filter(|index| *index < total);
    if selected.is_none() {
        selected = doc.visible.first().copied();
    }
    doc.selected = selected;
    let column_count = ui[doc.grid].columns().len();
    let col = if column_count > 1 {
        old_col.min(column_count - 1).max(1)
    } else {
        0
    };
    if let Some(selected) = doc.selected
        && let Some(row) = doc.visible.iter().position(|index| *index == selected)
    {
        ui[doc.grid].select(Some((row, col)));
    } else {
        ui[doc.grid].select(None);
    }
    update_strings_hint(ui, doc);
    sync_strings_buttons(ui, doc);
}

fn sync_strings_buttons(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    let is_list = matches!(doc.mode, StringsMode::List { .. });
    let editable = matches!(doc.mode, StringsMode::Lines | StringsMode::List { .. });
    ui[doc.search].set_visible(!matches!(doc.mode, StringsMode::Derived { .. }));
    for handle in [
        doc.add_button,
        doc.insert_button,
        doc.remove_button,
        doc.up_button,
        doc.down_button,
    ] {
        ui[handle].set_visible(editable);
        if !editable {
            ui[handle].set_enabled(false);
        }
    }
    ui[doc.sort_button].set_visible(editable && is_list);
    if !editable {
        ui[doc.sort_button].set_enabled(false);
        return;
    }
    let total = doc.row_count();
    ui[doc.add_button].set_enabled(true);
    ui[doc.insert_button].set_enabled(doc.selected.is_some());
    ui[doc.remove_button].set_enabled(doc.selected.is_some());
    ui[doc.up_button].set_enabled(doc.selected.is_some_and(|index| index > 0));
    ui[doc.down_button].set_enabled(doc.selected.is_some_and(|index| index + 1 < total));
    ui[doc.sort_button].set_enabled(is_list && total > 1);
}

/// Opens or focuses an EDF document panel.
pub fn open_strings_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let DocKey::Text(requested) = key else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(file) = canonical_string_document(&project, requested) else {
        return;
    };
    if !string_document_available(&project, &file) {
        return;
    }
    let key = DocKey::Text(file.clone());
    if let Some(index) = app
        .documents
        .iter()
        .position(|document| document.key == key)
    {
        let panel = app.documents[index].panel;
        ui.activate_panel(panel);
        app.focus_document(ui, &key);
        app.refresh_commands(ui);
        return;
    }
    let title = crate::documents::document_title(Some(&project), &key);
    let id = key.panel_id();
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(app.dock, DockPanel::new(title.as_str()).id(id), content);
    let strings = build_strings_document(ui, root, &key, &project);
    let mut document = Document::new(key.clone(), panel, None, None, None);
    document.strings = Some(strings);
    app.documents.push(document);
    ui.activate_panel(panel);
    app.focus_document(ui, &key);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    let message = format!("Opened {title}");
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
}

/// Selects a 1-based EDF line/word/row for Find/Problems navigation.
pub fn focus_strings_line(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, line: u32) {
    focus_strings_cell(app, ui, key, line, 1);
}

/// Selects a 1-based row and 1-based grid column (1 = text/language) for
/// Find/Problems navigation.
pub fn focus_strings_cell(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, line: u32, column: usize) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let canonical = match key {
        DocKey::Text(file) => canonical_string_document(&project, file)
            .map(DocKey::Text)
            .unwrap_or_else(|| key.clone()),
        _ => return,
    };
    let Some(document) = app
        .documents
        .iter_mut()
        .find(|document| document.key == canonical)
    else {
        return;
    };
    let Some(doc) = document.strings.as_mut() else {
        return;
    };
    let actual = (line.max(1) as usize) - 1;
    if actual >= doc.row_count() {
        return;
    }
    if !doc.visible.contains(&actual) {
        doc.filter.clear();
        ui[doc.search].set_text("");
        refresh_strings_doc(ui, doc, &project);
    }
    doc.selected = Some(actual);
    if let Some(row) = doc.visible.iter().position(|index| *index == actual) {
        let col = column.min(ui[doc.grid].columns().len().saturating_sub(1));
        ui[doc.grid].select(Some((row, col)));
        ui[doc.grid].ensure_visible((row, col));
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
                update_strings_hint(ui, strings);
                sync_strings_buttons(ui, strings);
                self.refresh_commands(ui);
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
                resize_columns(ui, strings);
            }
            StringsMsg::EditCell {
                doc,
                row,
                col,
                text,
            } => {
                self.edit_strings_cell(ui, doc, row, col, text);
            }
            StringsMsg::AddLine { doc } => {
                let is_list = self
                    .strings_doc_state(&doc)
                    .is_some_and(|strings| matches!(strings.mode, StringsMode::List { .. }));
                let label = if is_list { "word" } else { "line" };
                self.edit_strings_entries(
                    ui,
                    doc,
                    move |entries, _mode| {
                        entries.push(String::new());
                        let index = entries.len() - 1;
                        Ok((Some(index), format!("Added {label} {}", index + 1)))
                    },
                    "Add is not available for this document",
                );
            }
            StringsMsg::InsertLine { doc } => {
                let selected = self.strings_selected(&doc);
                let is_list = self
                    .strings_doc_state(&doc)
                    .is_some_and(|strings| matches!(strings.mode, StringsMode::List { .. }));
                let label = if is_list { "word" } else { "line" };
                self.edit_strings_entries(
                    ui,
                    doc,
                    move |entries, _mode| {
                        let at = selected.unwrap_or(entries.len()).min(entries.len());
                        entries.insert(at, String::new());
                        Ok((Some(at), format!("Inserted {label} {}", at + 1)))
                    },
                    "Insert is not available for this document",
                );
            }
            StringsMsg::RemoveLine { doc } => {
                let Some(index) = self.strings_selected(&doc) else {
                    let is_list = self
                        .strings_doc_state(&doc)
                        .is_some_and(|strings| matches!(strings.mode, StringsMode::List { .. }));
                    status::set_message(
                        ui,
                        self.status,
                        if is_list {
                            "Select a word to remove"
                        } else {
                            "Select a line to remove"
                        },
                    );
                    return;
                };
                let is_list = self
                    .strings_doc_state(&doc)
                    .is_some_and(|strings| matches!(strings.mode, StringsMode::List { .. }));
                let label = if is_list { "word" } else { "line" };
                self.edit_strings_entries(
                    ui,
                    doc,
                    move |entries, _mode| {
                        if index >= entries.len() {
                            return Err(format!("Select a {label} to remove"));
                        }
                        entries.remove(index);
                        let remaining = entries.len();
                        let next = (remaining > 0).then(|| index.min(remaining - 1));
                        Ok((next, format!("Removed {label} {}", index + 1)))
                    },
                    "Remove is not available for this document",
                );
            }
            StringsMsg::MoveLine { doc, delta } => {
                let Some(index) = self.strings_selected(&doc) else {
                    status::set_message(ui, self.status, "Select a line to move");
                    return;
                };
                let is_list = self
                    .strings_doc_state(&doc)
                    .is_some_and(|strings| matches!(strings.mode, StringsMode::List { .. }));
                let label = if is_list { "word" } else { "line" };
                self.edit_strings_entries(
                    ui,
                    doc,
                    move |entries, _mode| {
                        let target = index as i64 + i64::from(delta);
                        if target < 0 || target >= entries.len() as i64 {
                            return Err(format!("Cannot move the {label} further"));
                        }
                        let target = target as usize;
                        let last = entries.len() - 1;
                        let from = index.min(last);
                        entries.swap(from, target);
                        Ok((Some(target), format!("Moved {label} to {}", target + 1)))
                    },
                    "Move is not available for this document",
                );
            }
            StringsMsg::SortWords { doc } => {
                self.edit_strings_entries(
                    ui,
                    doc,
                    |entries, mode| {
                        if !matches!(mode, StringsMode::List { .. }) {
                            return Err("Sort is only available for the word filter".to_owned());
                        }
                        entries.sort_by_key(|word| word.to_lowercase());
                        let next = (!entries.is_empty()).then_some(0);
                        Ok((next, "Sorted words".to_owned()))
                    },
                    "Sort is not available for this document",
                );
            }
        }
    }

    fn strings_doc_state(&self, doc: &DocKey) -> Option<&StringsDoc> {
        self.documents
            .iter()
            .find(|document| &document.key == doc)
            .and_then(|document| document.strings.as_ref())
    }

    fn strings_selected(&self, doc: &DocKey) -> Option<usize> {
        self.strings_doc_state(doc)
            .and_then(|strings| strings.selected)
    }

    fn edit_strings_cell(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    ) {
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
            if strings.read_only {
                status::set_message(ui, self.status, "This generated file is read-only");
                return;
            }
            let Some(&actual) = strings.visible.get(row) else {
                return;
            };
            let Some(command) = build_strings_cell_command(
                &open.project,
                &strings.mode,
                file,
                strings.group.as_ref(),
                actual,
                col,
                &text,
            ) else {
                return;
            };
            let command = match command {
                Ok(command) => command,
                Err(error) => {
                    status::set_message(ui, self.status, error);
                    return;
                }
            };
            (command, actual)
        };
        let (command, actual) = prepared;
        if let Err(error) = self.execute_command(ui, &doc, command, false) {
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
        }
        // Editing one table can change a generated read-only table (the
        // credits check follows the credits table), so refresh every open
        // client string document.
        for document in &mut self.documents {
            if matches!(document.key, DocKey::Text(_)) {
                crate::help_doc::refresh_document(ui, document, &project);
            }
        }
    }

    pub(crate) fn edit_strings_entries(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        mutate: impl FnOnce(&mut Vec<String>, &StringsMode) -> Result<(Option<usize>, String), String>,
        unavailable: &str,
    ) {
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
            if strings.read_only
                || !matches!(strings.mode, StringsMode::Lines | StringsMode::List { .. })
            {
                status::set_message(ui, self.status, unavailable);
                return;
            }
            let old_bytes = open.project.client_files.get(file).cloned();
            let Some(bytes) = old_bytes.as_deref() else {
                status::set_message(ui, self.status, "This string table has no project file");
                return;
            };
            let mut raw = match edf_project_from_toml(file, bytes) {
                Ok(edf) => edf,
                Err(error) => {
                    status::set_message(ui, self.status, error.to_string());
                    return;
                }
            };
            let delimiter = match &strings.mode {
                StringsMode::List { delimiter } => Some(*delimiter),
                _ => None,
            };
            let mut entries = match delimiter {
                Some(delimiter) => parse_list_words(&raw, delimiter),
                None => raw.lines.clone(),
            };
            let (selected, message) = match mutate(&mut entries, &strings.mode) {
                Ok(result) => result,
                Err(error) => {
                    status::set_message(ui, self.status, error);
                    return;
                }
            };
            match delimiter {
                Some(delimiter) => {
                    raw.lines = format_list_words(&entries, delimiter);
                }
                None => raw.lines = entries,
            }
            let new_bytes = match edf_project_to_toml(&raw) {
                Ok(bytes) => bytes,
                Err(error) => {
                    status::set_message(ui, self.status, error.to_string());
                    return;
                }
            };
            let command = Command::SetClientFile {
                path: format!("client/{file}"),
                before: old_bytes,
                after: Some(new_bytes),
            };
            (command, selected, message)
        };
        let (command, selected, message) = prepared;
        if let Err(error) = self.execute_command(ui, &doc, command, false) {
            status::set_message(ui, self.status, error);
            return;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
            && let Some(strings) = document.strings.as_mut()
        {
            strings.selected = selected;
        }
        for document in &mut self.documents {
            if matches!(document.key, DocKey::Text(_)) {
                crate::help_doc::refresh_document(ui, document, &project);
            }
        }
        if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
            && let Some(strings) = document.strings.as_mut()
            && let Some(index) = strings.selected
            && (index >= strings.row_count() || !strings.visible.contains(&index))
        {
            strings.selected = strings.visible.first().copied();
            refresh_strings_doc(ui, strings, &project);
        }
        status::set_message(ui, self.status, message);
    }
}

/// Builds the `SetClientFile` command for one edited grid cell, or `None`
/// when the cell is not editable / unchanged.
fn build_strings_cell_command(
    project: &Project,
    mode: &StringsMode,
    file: &str,
    group: Option<&GroupedStrings>,
    actual: usize,
    col: usize,
    text: &str,
) -> Option<Result<Command, String>> {
    match mode {
        StringsMode::Lines => {
            if col != 1 {
                return None;
            }
            let old_bytes = project.client_files.get(file).cloned();
            let mut edf = match edf_project_from_toml(file, old_bytes.as_deref()?) {
                Ok(edf) => edf,
                Err(error) => return Some(Err(error.to_string())),
            };
            if edf.lines.get(actual) == Some(&text.to_owned()) {
                return None;
            }
            if actual >= edf.lines.len() {
                return None;
            }
            edf.lines[actual] = text.to_owned();
            let new_bytes = match edf_project_to_toml(&edf) {
                Ok(bytes) => bytes,
                Err(error) => return Some(Err(error.to_string())),
            };
            Some(Ok(Command::SetClientFile {
                path: format!("client/{file}"),
                before: old_bytes,
                after: Some(new_bytes),
            }))
        }
        StringsMode::List { delimiter } => {
            if col != 1 {
                return None;
            }
            let old_bytes = project.client_files.get(file).cloned();
            let mut edf = match edf_project_from_toml(file, old_bytes.as_deref()?) {
                Ok(edf) => edf,
                Err(error) => return Some(Err(error.to_string())),
            };
            let mut words = parse_list_words(&edf, *delimiter);
            if words.get(actual).map(String::as_str) == Some(text) || actual >= words.len() {
                return None;
            }
            words[actual] = text.to_owned();
            edf.lines = format_list_words(&words, *delimiter);
            let new_bytes = match edf_project_to_toml(&edf) {
                Ok(bytes) => bytes,
                Err(error) => return Some(Err(error.to_string())),
            };
            Some(Ok(Command::SetClientFile {
                path: format!("client/{file}"),
                before: old_bytes,
                after: Some(new_bytes),
            }))
        }
        StringsMode::Group { .. } => {
            if col == 0 {
                return None;
            }
            let loaded = group?;
            let column = loaded.columns.get(col - 1)?;
            let target_file = format!("strings/{}.toml", column.file);
            let old_bytes = project.client_files.get(&target_file).cloned();
            let encoding = project
                .string_schema
                .table(&column.file)
                .map_or(EdfEncoding::Plain, |table| table.encoding);
            let mut edf = match old_bytes.as_deref() {
                Some(bytes) => match edf_project_from_toml(&target_file, bytes) {
                    Ok(edf) => edf,
                    Err(error) => return Some(Err(error.to_string())),
                },
                None => EdfFile {
                    encoding,
                    lines: Vec::new(),
                    trailing_newline: true,
                },
            };
            if edf.lines.len() <= actual {
                edf.lines.resize(actual + 1, String::new());
            }
            if edf.lines[actual] == text {
                return None;
            }
            edf.lines[actual] = text.to_owned();
            let new_bytes = match edf_project_to_toml(&edf) {
                Ok(bytes) => bytes,
                Err(error) => return Some(Err(error.to_string())),
            };
            Some(Ok(Command::SetClientFile {
                path: format!("client/{target_file}"),
                before: old_bytes,
                after: Some(new_bytes),
            }))
        }
        StringsMode::Derived { .. } => None,
    }
}
