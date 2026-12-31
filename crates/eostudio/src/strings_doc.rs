//! EDF string table documents (`client/strings/datNNN.toml`).
//!
//! The 0.0.28/0.3.x client stores its resource strings in `data/datNNN.edf`.
//! EO Studio keeps each decoded table as a TOML file under the project's
//! `client/strings/` folder (M2.4, `eostudio-formats/src/client.rs`). This
//! document edits that data according to the project's `schema/strings.toml`:
//!
//! - line tables: a grid of line number + text with a filter box, adding,
//!   inserting, removing and moving lines; tables the client reads by line
//!   number (`indexed = true`, e.g. Song Names) only add at the end and clear
//!   a line in place (eo-verity
//!   `client/game-0.3.29k/Stringunit.cpp:80-83,101,119`);
//! - list tables (`dat003` word filter): one row per word, written back as
//!   one line of delimiter-terminated words (eo-verity
//!   `client/game/Packetcontrols.cpp:52-79`);
//! - derived tables (`dat002` credits check): generated read-only from the
//!   credits table (`client/game/Ctrl_credits.cpp:141-214`);
//! - grouped language tables (dialog and UI texts): one row per string id
//!   (or per dialog pair where the schema says `layout = "pairs"`) with one
//!   column per language defined in the schema, editing the target
//!   language's file; indexed groups add at the end and clear every language
//!   cell of a row in one undo step, leaving the line in place; non-indexed
//!   groups also insert, move and remove rows; the detail pane edits the
//!   selected cell's full text.
//!
//! Every edit is a [`Command::SetClientFile`] on the document's undo stack,
//! so the EDF encoding name and trailing-newline flag are preserved by the
//! canonical serializer. EDF entries are CRLF-delimited lines and the shipped
//! tables contain no embedded line breaks; the detail editor below the grid
//! shows and edits the full selected cell in a wrapping multi-line box.
//! Text that the client cannot load in Windows-1252, and the Word Filter
//! delimiter inside an entry, are refused at edit time with a plain inline
//! message and reported in Problems for existing project files.

use bevel::{
    Align, Alignment, Anchors, Bevel, Button, Canvas, CheckBox, ColorRole, ComboBox, ComboStyle,
    DockPanel, Edit, Grid, GridColumn, GroupBox, Handle, Label, LinkLabel, Memo, Menu, MenuItem,
    Panel, Point, ScrollBars, Splitter, Ui,
};
use eostudio_core::edit::Command;
use eostudio_core::project::Project;
use eostudio_core::schema::{StringGroupLayout, StringLayout};
use eostudio_core::text::cp1252_unencodable;
use eostudio_formats::client::{edf_project_from_toml, edf_project_to_toml};
use eostudio_formats::edf::{self, EdfEncoding, EdfFile};

use crate::app::App;
use crate::app_colors::AppColors;
use crate::documents::{DocKey, Document};
use crate::msg::{DocumentMsg, Msg, StringsMsg};
use crate::shell::status;

/// Width of the fixed No. column.
const LINE_COL_WIDTH: i32 = 58;
/// Single-line text row height shared by the list documents (also the grid
/// header row height, VC1).
pub(crate) const GRID_ROW_HEIGHT: i32 = crate::list_style::TEXT_ROW_HEIGHT;
/// Minimum width of one language column in a grouped table.
const MIN_LANGUAGE_COL_WIDTH: i32 = 80;
/// Initial width of a language column before the grid fills its body.
const LANGUAGE_COL_WIDTH: i32 = 180;
/// Default height of the selected-cell detail pane below the grid.
const DETAIL_HEIGHT: i32 = 224;
/// Smallest and largest remembered detail pane heights.
const DETAIL_MIN_HEIGHT: i32 = 120;
const DETAIL_MAX_HEIGHT: i32 = 600;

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
    /// One row per string id (or dialog when paired) with one column per
    /// language from the schema.
    Group {
        id: String,
        title: String,
        layout: StringGroupLayout,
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
    /// Whether the client looks rows up by line number (`schema indexed`).
    /// Such rows may only be added at the end or cleared in place.
    pub indexed: bool,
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
    pub clear_button: Handle<Button<Msg>>,
    pub insert_button: Handle<Button<Msg>>,
    pub remove_button: Handle<Button<Msg>>,
    pub up_button: Handle<Button<Msg>>,
    pub down_button: Handle<Button<Msg>>,
    pub sort_button: Handle<Button<Msg>>,
    /// Detail pane below the grid for the selected cell's full text.
    pub detail_group: Handle<GroupBox>,
    #[allow(dead_code)] // read by review tests
    pub detail_splitter: Handle<Splitter>,
    pub detail_editor: Handle<Memo<Msg>>,
    pub detail_error: Handle<Label>,
    pub used_by_label: Handle<Label>,
    pub used_by_text: String,
    /// Translator view controls (shown for multilingual grouped documents).
    pub source_label: Handle<Label>,
    pub source_combo: Handle<ComboBox<Msg>>,
    pub target_label: Handle<Label>,
    pub target_combo: Handle<ComboBox<Msg>>,
    pub source_editor: Handle<Memo<Msg>>,
    pub source_title_editor: Handle<Edit<Msg>>,
    pub target_title_editor: Handle<Memo<Msg>>,
    pub untranslated_check: Handle<CheckBox<Msg>>,
    pub all_languages_check: Handle<CheckBox<Msg>>,
    pub progress_label: Handle<Label>,
    pub detail_warning: Handle<Label>,
    /// Chosen source and target language column indices for the translator view.
    pub source_lang: usize,
    pub target_lang: usize,
    pub untranslated_filter: bool,
    pub all_languages: bool,
    /// Row kept visible in a filtered table while its detail text is being typed.
    pub held_row: Option<usize>,
    /// Client size of the detail pane reported by its resize probe.
    pub detail_inner: (i32, i32),
    /// Outer height of the detail pane, remembered across sessions.
    pub detail_height: i32,
    pub detail_size_seen: bool,
    /// Row counts for the translator progress label.
    pub translated_count: usize,
    pub untranslated_count: usize,
    /// Grid column of the selected cell (0 is the No. column).
    pub selected_col: usize,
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
            layout: group.layout,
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

/// Whether the schema marks this document's rows as looked up by line number.
fn mode_indexed(project: &Project, file: &str, mode: &StringsMode) -> bool {
    let stem = file
        .strip_prefix("strings/")
        .and_then(|rest| rest.strip_suffix(".toml"));
    let Some(stem) = stem else {
        return false;
    };
    match mode {
        StringsMode::Lines => project
            .string_schema
            .table(stem)
            .is_some_and(|table| table.indexed),
        StringsMode::Group { .. } => project
            .string_schema
            .group_for_file(stem)
            .is_some_and(|(group, _)| group.indexed),
        StringsMode::List { .. } | StringsMode::Derived { .. } => false,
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

/// Whether a grouped document pairs every two lines into one row (a dialog's
/// title and message; eo-verity client/game-0.3.29k/Stringunit.cpp:68-83).
fn is_paired(mode: &StringsMode) -> bool {
    matches!(
        mode,
        StringsMode::Group {
            layout: StringGroupLayout::Pairs,
            ..
        }
    )
}

/// Computes a grouped document's row count for the given layout.
fn group_row_count(loaded: &GroupedStrings, layout: StringGroupLayout) -> usize {
    let parts = layout.lines_per_row();
    loaded
        .columns
        .iter()
        .map(|column| column.lines.len().div_ceil(parts))
        .max()
        .unwrap_or(0)
}

/// One logical cell's text. `col` is the grid column (0 is No.; 1+ is a
/// text/language cell).
fn cell_text(doc: &StringsDoc, row: usize, col: usize) -> Option<String> {
    if col == 0 {
        return None;
    }
    match &doc.mode {
        StringsMode::Lines | StringsMode::List { .. } => {
            (col == 1).then(|| doc.edf.lines.get(row).cloned().unwrap_or_default())
        }
        StringsMode::Group {
            layout, columns, ..
        } => {
            let content = col - 1;
            let parts = layout.lines_per_row();
            let language = content / parts;
            let part = content % parts;
            if language >= columns.len() {
                return None;
            }
            let line_index = row * parts + part;
            Some(
                doc.group
                    .as_ref()
                    .and_then(|group| group.columns.get(language))
                    .and_then(|column| column.lines.get(line_index))
                    .cloned()
                    .unwrap_or_default(),
            )
        }
        StringsMode::Derived { .. } => None,
    }
}

/// Heading for the detail pane, naming the selected line/word/dialog cell.
fn detail_caption(doc: &StringsDoc, row: usize, col: usize) -> String {
    match &doc.mode {
        StringsMode::Lines => format!("Line {}", row + 1),
        StringsMode::List { .. } => format!("Word {}", row + 1),
        StringsMode::Group {
            layout: StringGroupLayout::Pairs,
            columns,
            ..
        } => {
            let content = col.saturating_sub(1);
            let language = content / 2;
            let part = content % 2;
            let language = columns
                .get(language)
                .map(|(language, _)| language.as_str())
                .unwrap_or("");
            let part_label = if part == 0 { "Title" } else { "Message" };
            format!(
                "Dialog {} \u{00b7} {language} \u{00b7} {part_label}",
                row + 1
            )
        }
        StringsMode::Group { columns, .. } => {
            let language = columns
                .get(col.saturating_sub(1))
                .map(|(language, _)| language.as_str())
                .unwrap_or("");
            format!("Text {} \u{00b7} {language}", row + 1)
        }
        StringsMode::Derived { .. } => String::new(),
    }
}

/// Refuses text the 0.3.29K client cannot load, plus line breaks (EDF entries
/// are CRLF-delimited lines) and the Word Filter delimiter inside one entry.
fn validate_strings_text(mode: &StringsMode, text: &str) -> Result<(), String> {
    if let Some(ch) = cp1252_unencodable(text) {
        let shown = if ch.is_control() {
            "a control character".to_owned()
        } else {
            format!("'{ch}'")
        };
        return Err(format!(
            "The game can't display {shown}. Use characters from the game's character set."
        ));
    }
    if text.contains(['\r', '\n']) {
        return Err("Text can't contain line breaks. Each entry must be one line.".to_owned());
    }
    if let StringsMode::List { delimiter } = mode
        && text.contains(*delimiter)
    {
        return Err(format!(
            "Word Filter entries can't contain '{delimiter}'. Enter one word per row."
        ));
    }
    Ok(())
}

/// Placeholder tokens in one source string.
fn translation_tokens(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut placeholders = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        let mut placeholder_len = 0usize;
        if ch == '%' {
            let mut cursor = index + 1;
            if matches!(chars.get(cursor), Some('%')) {
                placeholder_len = 2;
            } else {
                while chars
                    .get(cursor)
                    .is_some_and(|c| c.is_ascii_digit() || *c == '$')
                {
                    cursor += 1;
                }
                while chars
                    .get(cursor)
                    .is_some_and(|c| matches!(c, '-' | '+' | ' ' | '#' | '0' | '.'))
                {
                    cursor += 1;
                }
                if chars.get(cursor).is_some_and(|c| {
                    matches!(
                        c,
                        's' | 'd' | 'i' | 'u' | 'f' | 'x' | 'X' | 'o' | 'c' | 'e' | 'E' | 'g' | 'G'
                    )
                }) {
                    placeholder_len = cursor + 1 - index;
                }
            }
        } else if ch == '}' || ch == ')' || ch == ']' {
            // Closing characters are handled as part of an opening token or as punctuation.
        } else if ch == '$'
            && matches!(
                chars.get(index + 1),
                Some('{') | Some('0'..='9') | Some('a'..='z') | Some('A'..='Z')
            )
        {
            let mut cursor = index + 1;
            if matches!(chars.get(cursor), Some('{')) {
                cursor += 1;
                while cursor < chars.len() && chars[cursor] != '}' {
                    cursor += 1;
                }
                if cursor < chars.len() && cursor > index + 2 {
                    placeholder_len = cursor + 1 - index;
                }
            } else {
                while cursor < chars.len()
                    && (chars[cursor].is_alphanumeric() || matches!(chars[cursor], '_' | '.'))
                {
                    cursor += 1;
                }
                if cursor > index + 1 {
                    placeholder_len = cursor - index;
                }
            }
        } else if ch == '{'
            && let Some(close) = chars[index + 1..].iter().position(|c| *c == '}')
        {
            let inside = index + 1..index + 1 + close;
            if inside.clone().any(|at| !chars[at].is_whitespace()) {
                placeholder_len = close + 2;
            }
        }
        if placeholder_len > 0 {
            let token: String = chars[index..index + placeholder_len].iter().collect();
            placeholders.push(token);
            index += placeholder_len;
            continue;
        }
        index += 1;
    }
    placeholders
}

/// Warnings for placeholders and special characters present in the source but
/// missing in its translation.
///
/// The client treats a leading `*` as a dialog/report link line
/// (`eo-verity/client/game-0.3.29k/Ctrl_dialog.cpp:44-58`,
/// `Ctrl_report.cpp:62-76`); other punctuation is ordinary translated prose.
pub fn translation_warnings(source: &str, translation: &str) -> Vec<String> {
    let mut warnings = Vec::new();
    let source_placeholders = translation_tokens(source);
    let mut missing_placeholders: Vec<String> = Vec::new();
    for token in source_placeholders {
        let required = source.matches(&token).count();
        let present = translation.matches(&token).count();
        if present < required && !missing_placeholders.contains(&token) {
            missing_placeholders.push(token);
        }
    }
    if !missing_placeholders.is_empty() {
        let list = missing_placeholders
            .iter()
            .map(|token| format!("'{token}'"))
            .collect::<Vec<_>>()
            .join(", ");
        warnings.push(format!(
            "The translation is missing the placeholder {list}."
        ));
    }
    if source.starts_with('*') && !translation.starts_with('*') {
        warnings.push("The translation is missing the special character '*'.".to_owned());
    }
    warnings
}

fn row_translated(doc: &StringsDoc, row: usize, source_lang: usize, target_lang: usize) -> bool {
    let StringsMode::Group { layout, .. } = &doc.mode else {
        return true;
    };
    if source_lang == target_lang {
        return true;
    }
    let Some(group) = doc.group.as_ref() else {
        return true;
    };
    let parts = layout.lines_per_row();
    let source = group.columns.get(source_lang);
    let target = group.columns.get(target_lang);
    let (Some(source), Some(target)) = (source, target) else {
        return true;
    };
    for part in 0..parts {
        let index = row * parts + part;
        let src = source.lines.get(index).map(String::as_str).unwrap_or("");
        if src.trim().is_empty() {
            continue;
        }
        let trg = target.lines.get(index).map(String::as_str).unwrap_or("");
        if trg.trim().is_empty() {
            return false;
        }
    }
    true
}

fn translation_counts(doc: &StringsDoc) -> (usize, usize) {
    let total = doc.row_count();
    let translated = (0..total)
        .filter(|row| row_translated(doc, *row, doc.source_lang, doc.target_lang))
        .count();
    (translated, total.saturating_sub(translated))
}

fn set_combo(ui: &mut Ui<Msg>, combo: Handle<ComboBox<Msg>>, items: &[String], selected: usize) {
    ui[combo].set_items(items.iter().cloned());
    ui[combo].set_selected(Some(selected));
}

fn visible_language_indices_for(
    all_languages: bool,
    source_lang: usize,
    target_lang: usize,
    count: usize,
) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }
    if all_languages {
        return (0..count).collect();
    }
    let source = source_lang.min(count - 1);
    let target = target_lang.min(count - 1);
    let mut out = vec![source];
    if target != source {
        out.push(target);
    }
    out
}

fn visible_language_indices(doc: &StringsDoc, count: usize) -> Vec<usize> {
    visible_language_indices_for(doc.all_languages, doc.source_lang, doc.target_lang, count)
}

/// Maps a display grid column to the canonical document column (0 is No.;
/// grouped cells are 1 + language * parts + part).
fn canonical_col_for_grid(doc: &StringsDoc, grid_col: usize) -> usize {
    if grid_col == 0 {
        return 0;
    }
    match &doc.mode {
        StringsMode::Group {
            layout, columns, ..
        } => {
            let parts = layout.lines_per_row();
            let content = grid_col - 1;
            let langs = visible_language_indices(doc, columns.len());
            let Some(language) = langs.get(content / parts) else {
                return 1;
            };
            1 + language * parts + content % parts
        }
        _ => grid_col,
    }
}

/// Maps a canonical document column to the display grid column, or `None`
/// when that language is hidden by the language choosers.
fn grid_col_for_canonical(doc: &StringsDoc, canonical_col: usize) -> Option<usize> {
    if canonical_col == 0 {
        return None;
    }
    match &doc.mode {
        StringsMode::Group {
            layout, columns, ..
        } => {
            let parts = layout.lines_per_row();
            let content = canonical_col.saturating_sub(1);
            let language = content / parts;
            let part = content % parts;
            let langs = visible_language_indices(doc, columns.len());
            let slot = langs.iter().position(|index| *index == language)?;
            Some(1 + slot * parts + part)
        }
        _ => Some(canonical_col),
    }
}

fn group_grid_columns(
    layout: StringGroupLayout,
    columns: &[(String, String)],
    languages: &[usize],
) -> Vec<GridColumn> {
    let mut out = vec![
        GridColumn::new("No.")
            .with_width(LINE_COL_WIDTH)
            .with_alignment(Alignment::Right)
            .read_only(),
    ];
    for index in languages {
        let Some((language, _)) = columns.get(*index) else {
            continue;
        };
        if layout == StringGroupLayout::Pairs {
            out.push(GridColumn::new(format!("{language} Title")).with_width(LANGUAGE_COL_WIDTH));
            out.push(GridColumn::new(format!("{language} Message")).with_width(LANGUAGE_COL_WIDTH));
        } else {
            out.push(GridColumn::new(language.clone()).with_width(LANGUAGE_COL_WIDTH));
        }
    }
    out
}

fn sync_group_grid_columns(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    let StringsMode::Group {
        layout, columns, ..
    } = &doc.mode
    else {
        return;
    };
    let langs = visible_language_indices(doc, columns.len());
    let wanted = group_grid_columns(*layout, columns, &langs);
    let current: Vec<String> = ui[doc.grid]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    let wanted_captions: Vec<String> = wanted
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    if current != wanted_captions {
        ui[doc.grid].set_columns(wanted);
    }
}

fn layout_detail_panel(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    let width = doc.detail_inner.0.max(220);
    // Children are positioned in the group box's outer coordinates, while the
    // resize probe reports the smaller client area; use the laid-out group
    // height (falling back to the remembered outer height) so the bottom
    // margin matches the sides.
    let height = ui
        .widget_rect(doc.detail_group)
        .map(|rect| rect.height)
        .unwrap_or(doc.detail_height)
        .max(80);
    let margin = 6;
    let gap = 6;
    let grouped = matches!(doc.mode, StringsMode::Group { .. });
    let error_visible =
        ui[doc.detail_error].is_visible() && !ui[doc.detail_error].caption().is_empty();
    let warning_visible =
        ui[doc.detail_warning].is_visible() && !ui[doc.detail_warning].caption().is_empty();
    if !grouped {
        let inner_w = (width - margin * 2).max(120);
        let error_y = (height - 22).max(24);
        let used_by_y = if error_visible {
            (error_y - 19).max(20)
        } else {
            error_y
        };
        ui[doc.detail_editor].set_bounds(margin, 20, inner_w, (used_by_y - 22).max(24));
        ui[doc.used_by_label].set_bounds(margin, used_by_y, inner_w, 17);
        ui[doc.detail_error].set_bounds(margin, error_y, inner_w, 18);
        return;
    }
    let untranslated_caption = format!("Untranslated ({})", doc.untranslated_count);
    let progress_text = format!("{} of {} translated", doc.translated_count, doc.row_count());
    let source_label_w = (ui.text_size("Source", false).width + 2).max(34);
    let target_label_w = (ui.text_size("Translation", false).width + 2).max(58);
    let all_w = 20 + ui.text_size("All Languages", false).width;
    let untr_w = 20 + ui.text_size(&untranslated_caption, false).width;
    let progress_w = ui.text_size(&progress_text, false).width + 4;
    let fixed =
        margin * 2 + source_label_w + target_label_w + all_w + untr_w + progress_w + gap * 5 + 4;
    let combo_w = ((width - fixed) / 2).clamp(56, 150);
    let y = 4;
    let mut x = margin;
    ui[doc.source_label].set_bounds(x, y + 3, source_label_w, 14);
    x += source_label_w + 2;
    ui[doc.source_combo].set_bounds(x, y, combo_w, 21);
    x += combo_w + gap;
    ui[doc.target_label].set_bounds(x, y + 3, target_label_w, 14);
    x += target_label_w + 2;
    ui[doc.target_combo].set_bounds(x, y, combo_w, 21);
    x += combo_w + gap;
    ui[doc.all_languages_check].set_bounds(x, y + 1, all_w, 18);
    x += all_w + gap;
    ui[doc.untranslated_check].set_bounds(x, y + 1, untr_w, 18);
    x += untr_w + gap;
    ui[doc.progress_label].set_bounds(x, y + 3, (width - x - margin).max(40), 14);

    let error_y = (height - 19).max(0);
    ui[doc.detail_error].set_bounds(margin, error_y, (width - margin * 2).max(80), 17);
    let mut bottom = (height - 4).max(60);
    if error_visible {
        bottom = (error_y - 4).max(60);
    }
    let warning_y = if warning_visible {
        if error_visible {
            (height - 38).max(0)
        } else {
            error_y
        }
    } else {
        error_y.saturating_sub(19).max(0)
    };
    ui[doc.detail_warning].set_bounds(margin, warning_y, (width - margin * 2).max(80), 17);
    if warning_visible {
        bottom = (warning_y - 4).max(60);
    }
    let used_by_y = (bottom - 18).max(60);
    ui[doc.used_by_label].set_bounds(margin, used_by_y, (width - margin * 2).max(80), 17);
    let bottom = (used_by_y - 2).max(60);
    let paired = is_paired(&doc.mode);
    let half = ((width - margin * 2 - gap) / 2).max(80);
    let right_x = margin + half + gap;
    let right_w = (width - margin - right_x).max(80);
    if paired {
        let title_y = 30;
        let title_h = 22;
        ui[doc.source_title_editor].set_bounds(margin, title_y, half, title_h);
        ui[doc.target_title_editor].set_bounds(right_x, title_y, right_w, title_h);
        let msg_y = title_y + title_h + 4;
        let msg_h = (bottom - msg_y).max(24);
        ui[doc.source_editor].set_bounds(margin, msg_y, half, msg_h);
        ui[doc.detail_editor].set_bounds(right_x, msg_y, right_w, msg_h);
    } else {
        let msg_y = 30;
        let msg_h = (bottom - msg_y).max(24);
        ui[doc.source_editor].set_bounds(margin, msg_y, half, msg_h);
        ui[doc.detail_editor].set_bounds(right_x, msg_y, right_w, msg_h);
    }
}

/// Canonical target column for the legacy single detail editor.
fn detail_target_col(doc: &StringsDoc) -> usize {
    match &doc.mode {
        StringsMode::Group { layout, .. } => {
            let parts = layout.lines_per_row();
            let part = if matches!(layout, StringGroupLayout::Pairs) {
                doc.selected_col.saturating_sub(1) % parts
            } else {
                0
            };
            1 + doc.target_lang * parts + part
        }
        _ => doc.selected_col.max(1),
    }
}

fn target_col_for_part(doc: &StringsDoc, part: usize) -> usize {
    match &doc.mode {
        StringsMode::Group { layout, .. } => {
            let parts = layout.lines_per_row();
            1 + doc.target_lang * parts + part.min(parts.saturating_sub(1))
        }
        _ => doc.selected_col.max(1),
    }
}

/// Updates the detail pane's heading and full-text editor for the selected
/// cell (or the translator view for multilingual grouped documents).
fn refresh_detail(ui: &mut Ui<Msg>, doc: &mut StringsDoc) {
    let derived = matches!(doc.mode, StringsMode::Derived { .. });
    ui[doc.detail_group].set_visible(!derived);
    if derived {
        return;
    }
    let grouped = matches!(doc.mode, StringsMode::Group { .. });
    ui[doc.detail_group].set_framed(!grouped);
    ui[doc.detail_group].set_caption(if grouped { "" } else { "Selected Text" });
    if !grouped {
        ui[doc.source_label].set_visible(false);
        ui[doc.source_combo].set_visible(false);
        ui[doc.target_label].set_visible(false);
        ui[doc.target_combo].set_visible(false);
        ui[doc.untranslated_check].set_visible(false);
        ui[doc.all_languages_check].set_visible(false);
        ui[doc.progress_label].set_visible(false);
        ui[doc.source_editor].set_visible(false);
        ui[doc.source_title_editor].set_visible(false);
        ui[doc.target_title_editor].set_visible(false);
        ui[doc.detail_warning].set_visible(false);
        ui[doc.detail_editor].set_visible(true);
        layout_detail_panel(ui, doc);
        if let Some(row) = doc.selected {
            let col = doc.selected_col.max(1);
            let text = cell_text(doc, row, col).unwrap_or_default();
            if ui[doc.detail_editor].text() != text {
                ui[doc.detail_editor].set_text(text);
            }
            let caption = detail_caption(doc, row, col);
            if ui[doc.detail_group].caption() != caption {
                ui[doc.detail_group].set_caption(caption);
            }
            ui[doc.detail_editor].set_read_only(false);
        } else {
            if !ui[doc.detail_editor].text().is_empty() {
                ui[doc.detail_editor].set_text("");
            }
        }
        return;
    }

    let (layout, columns) = match &doc.mode {
        StringsMode::Group {
            layout, columns, ..
        } => (*layout, columns.clone()),
        _ => return,
    };
    if columns.is_empty() {
        return;
    }
    if doc.source_lang >= columns.len() {
        doc.source_lang = 0;
    }
    if doc.target_lang >= columns.len() {
        doc.target_lang = columns.len().saturating_sub(1);
    }
    let language_names: Vec<String> = columns
        .iter()
        .map(|(language, _)| language.clone())
        .collect();
    set_combo(ui, doc.source_combo, &language_names, doc.source_lang);
    set_combo(ui, doc.target_combo, &language_names, doc.target_lang);
    ui[doc.source_label].set_visible(true);
    ui[doc.source_combo].set_visible(true);
    ui[doc.target_label].set_visible(true);
    ui[doc.target_combo].set_visible(true);
    ui[doc.untranslated_check].set_visible(true);
    ui[doc.all_languages_check].set_visible(true);
    ui[doc.progress_label].set_visible(true);
    ui[doc.source_editor].set_visible(true);
    ui[doc.detail_editor].set_visible(true);
    let paired = layout == StringGroupLayout::Pairs;
    ui[doc.source_title_editor].set_visible(paired);
    ui[doc.target_title_editor].set_visible(paired);

    let (translated, untranslated) = translation_counts(doc);
    doc.translated_count = translated;
    doc.untranslated_count = untranslated;
    let total = doc.row_count();
    let progress = format!("{translated} of {total} translated");
    if ui[doc.progress_label].caption() != progress {
        ui[doc.progress_label].set_caption(progress);
    }
    let check_caption = format!("Untranslated ({untranslated})");
    if ui[doc.untranslated_check].caption() != check_caption {
        ui[doc.untranslated_check].set_caption(check_caption);
    }
    if ui[doc.untranslated_check].is_checked() != doc.untranslated_filter {
        ui[doc.untranslated_check].set_checked(doc.untranslated_filter);
    }
    if ui[doc.all_languages_check].is_checked() != doc.all_languages {
        ui[doc.all_languages_check].set_checked(doc.all_languages);
    }
    layout_detail_panel(ui, doc);

    if let Some(row) = doc.selected {
        let parts = layout.lines_per_row();
        let source_base = 1 + doc.source_lang * parts;
        let target_base = 1 + doc.target_lang * parts;
        let mut warnings = Vec::new();
        if paired {
            let source_title = cell_text(doc, row, source_base).unwrap_or_default();
            let source_message = cell_text(doc, row, source_base + 1).unwrap_or_default();
            let target_title = cell_text(doc, row, target_base).unwrap_or_default();
            let target_message = cell_text(doc, row, target_base + 1).unwrap_or_default();
            if ui[doc.source_title_editor].text() != source_title {
                ui[doc.source_title_editor].set_text(source_title.clone());
            }
            if ui[doc.source_editor].text() != source_message {
                ui[doc.source_editor].set_text(source_message.clone());
            }
            if ui[doc.target_title_editor].text() != target_title {
                ui[doc.target_title_editor].set_text(target_title.clone());
            }
            if ui[doc.detail_editor].text() != target_message {
                ui[doc.detail_editor].set_text(target_message.clone());
            }
            if !target_title.trim().is_empty() {
                warnings.extend(translation_warnings(&source_title, &target_title));
            }
            if !target_message.trim().is_empty() {
                warnings.extend(translation_warnings(&source_message, &target_message));
            }
            ui[doc.target_title_editor].set_read_only(false);
            ui[doc.detail_editor].set_read_only(false);
        } else {
            let source_text = cell_text(doc, row, source_base).unwrap_or_default();
            let target_text = cell_text(doc, row, target_base).unwrap_or_default();
            if ui[doc.source_editor].text() != source_text {
                ui[doc.source_editor].set_text(source_text.clone());
            }
            if ui[doc.detail_editor].text() != target_text {
                ui[doc.detail_editor].set_text(target_text.clone());
            }
            if !target_text.trim().is_empty() {
                warnings.extend(translation_warnings(&source_text, &target_text));
            }
            ui[doc.detail_editor].set_read_only(false);
        }
        ui[doc.source_editor].set_read_only(true);
        ui[doc.source_title_editor].set_read_only(true);
        let warning = warnings.join(" ");
        if ui[doc.detail_warning].caption() != warning {
            ui[doc.detail_warning].set_caption(warning);
        }
        ui[doc.detail_warning].set_visible(!warnings.is_empty());
        layout_detail_panel(ui, doc);
    } else {
        if !ui[doc.source_editor].text().is_empty() {
            ui[doc.source_editor].set_text("");
        }
        if !ui[doc.source_title_editor].text().is_empty() {
            ui[doc.source_title_editor].set_text("");
        }
        if !ui[doc.target_title_editor].text().is_empty() {
            ui[doc.target_title_editor].set_text("");
        }
        if !ui[doc.detail_editor].text().is_empty() {
            ui[doc.detail_editor].set_text("");
        }
        ui[doc.detail_warning].set_caption("");
        ui[doc.detail_warning].set_visible(false);
        layout_detail_panel(ui, doc);
    }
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
    detail_height: i32,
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
    let is_group = matches!(mode, StringsMode::Group { .. });
    let paired = is_paired(&mode);
    let can_edit_rows = is_lines || is_list || is_group;
    let indexed = mode_indexed(project, &file, &mode);
    let doc_key = DocKey::Text(file.clone());
    let search = ui.add(
        toolbar,
        Edit::new("")
            .with_placeholder("Filter\u{2026}")
            .with_accessible_name("Filter")
            .with_hint("Filter by text or line number")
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
            .with_hint(hint)
            .bounds(x, 6, width, 23)
            .on_click(Msg::Strings(msg))
    };
    let row_word = if is_list {
        "word"
    } else if paired {
        "dialog"
    } else if is_group {
        "text row"
    } else {
        "line"
    };
    let add_caption = if indexed {
        "Add at &End"
    } else if is_list {
        "Add &Word"
    } else if is_lines {
        "Add &Line"
    } else if paired {
        "Add &Dialog"
    } else if is_group {
        "Add &Text"
    } else {
        "Add"
    };
    let add_hint = if is_list {
        "Add a blank word at the end of the list".to_owned()
    } else if is_lines {
        "Add a blank line at the end of the table".to_owned()
    } else if paired {
        "Add a blank dialog at the end of the table".to_owned()
    } else if is_group {
        "Add a blank text row at the end of the table".to_owned()
    } else {
        "Add".to_owned()
    };
    let add_hint = if indexed {
        format!("{add_hint}. Rows keep their line numbers")
    } else {
        add_hint
    };
    let add_button = ui.add(
        toolbar,
        button(
            add_caption,
            &add_hint,
            204,
            80,
            StringsMsg::AddLine {
                doc: doc_key.clone(),
            },
        ),
    );
    let insert_hint = if can_edit_rows {
        format!("Insert a blank {row_word} above the selected {row_word}")
    } else {
        "Insert Above".to_owned()
    };
    let insert_button = ui.add(
        toolbar,
        button(
            "Insert &Above",
            &insert_hint,
            290,
            86,
            StringsMsg::InsertLine {
                doc: doc_key.clone(),
            },
        ),
    );
    let clear_hint = if paired {
        "Clear the selected dialog in every language; rows keep their line numbers"
    } else if is_group {
        "Clear the selected text row in every language; rows keep their line numbers"
    } else {
        "Clear the selected line; it stays in the file as an empty line"
    };
    let clear_button = ui.add(
        toolbar,
        button(
            "Clear",
            clear_hint,
            290,
            64,
            StringsMsg::Clear {
                doc: doc_key.clone(),
            },
        ),
    );
    let remove_hint = if can_edit_rows {
        format!("Remove the selected {row_word}")
    } else {
        "Remove".to_owned()
    };
    let remove_button = ui.add(
        toolbar,
        button(
            "&Remove",
            &remove_hint,
            382,
            64,
            StringsMsg::RemoveLine {
                doc: doc_key.clone(),
            },
        ),
    );
    let up_hint = format!("Move the selected {row_word} up one place");
    let up_button = ui.add(
        toolbar,
        button(
            "Move &Up",
            &up_hint,
            452,
            76,
            StringsMsg::MoveLine {
                doc: doc_key.clone(),
                delta: -1,
            },
        ),
    );
    let down_hint = format!("Move the selected {row_word} down one place");
    let down_button = ui.add(
        toolbar,
        button(
            "Move &Down",
            &down_hint,
            534,
            88,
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
            628,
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
                .with_accessible_name("Credits check value")
                .with_hint("Current value written to the game file when you export")
                .anchors(Anchors::LEFT | Anchors::TOP)
                .bounds(20, 106, 360, 23),
        );
        let source_file = format!("strings/{source}.toml");
        let link_label = crate::display::strings_derived_link(&source_title);
        let link = ui.add(
            page,
            LinkLabel::new(link_label)
                .with_hint(format!("Open {source_title}"))
                .anchors(Anchors::LEFT | Anchors::TOP)
                .bounds(20, 140, 180, 18)
                .on_click(Msg::Document(DocumentMsg::Open(DocKey::Text(source_file)))),
        );
        derived_page = Some(page);
        derived_explanation = Some(explanation);
        derived_value = Some(value);
        derived_link = Some(link);
    }
    let detail_height = detail_height.clamp(DETAIL_MIN_HEIGHT, DETAIL_MAX_HEIGHT);
    let detail_group = ui.add(
        body,
        GroupBox::new("Selected Text")
            .align(Align::Bottom)
            .bounds(0, 0, 0, detail_height)
            .visible(!is_derived),
    );
    let detail_probe_doc = doc_key.clone();
    ui.add(
        detail_group,
        Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Strings(StringsMsg::DetailResize {
                    doc: detail_probe_doc.clone(),
                    width: size.width,
                    height: size.height,
                })
            }),
    );
    let detail_splitter = ui.add(
        body,
        Splitter::new()
            .align(Align::Bottom)
            .min_size(DETAIL_MIN_HEIGHT)
            .bounds(0, 0, 100, 3)
            .visible(!is_derived),
    );
    let source_label = ui.add(
        detail_group,
        Label::new("Source")
            .show_accel_char(false)
            .bounds(6, 8, 48, 14)
            .visible(false),
    );
    let source_combo = ui.add(
        detail_group,
        ComboBox::new()
            .with_accessible_name("Source language")
            .style(ComboStyle::DropDownList)
            .with_hint("Language shown on the source side")
            .bounds(56, 4, 130, 21)
            .visible(false)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Strings(StringsMsg::SourceLanguage {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );
    let target_label = ui.add(
        detail_group,
        Label::new("Translation")
            .show_accel_char(false)
            .bounds(196, 8, 70, 14)
            .visible(false),
    );
    let target_combo = ui.add(
        detail_group,
        ComboBox::new()
            .with_accessible_name("Translation language")
            .style(ComboStyle::DropDownList)
            .with_hint("Language shown on the translation side")
            .bounds(268, 4, 130, 21)
            .visible(false)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Strings(StringsMsg::TargetLanguage {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );
    let untranslated_check = ui.add(
        detail_group,
        CheckBox::new("Untranslated (0)")
            .with_accessible_name("Untranslated")
            .with_hint("Show only rows with a missing translation")
            .bounds(6, 30, 150, 18)
            .visible(false)
            .on_change({
                let doc = doc_key.clone();
                move |checked| {
                    Msg::Strings(StringsMsg::UntranslatedFilter {
                        doc: doc.clone(),
                        checked,
                    })
                }
            }),
    );
    let all_languages_check = ui.add(
        detail_group,
        CheckBox::new("All Languages")
            .with_accessible_name("All Languages")
            .with_hint("Show every language column in the table")
            .bounds(190, 30, 110, 18)
            .visible(false)
            .on_change({
                let doc = doc_key.clone();
                move |checked| {
                    Msg::Strings(StringsMsg::AllLanguages {
                        doc: doc.clone(),
                        checked,
                    })
                }
            }),
    );
    let progress_label = ui.add(
        detail_group,
        Label::new("")
            .show_accel_char(false)
            .auto_size(false)
            .bounds(310, 32, 240, 16)
            .visible(false),
    );
    let detail_warning = ui.add(
        detail_group,
        Label::new("")
            .show_accel_char(false)
            .auto_size(false)
            .word_wrap(true)
            .text_color(AppColors::from_scheme(ui.scheme()).warning)
            .bounds(6, 178, 400, 20)
            .visible(false),
    );
    let detail_error = ui.add(
        detail_group,
        Label::new("")
            .show_accel_char(false)
            .auto_size(false)
            .word_wrap(true)
            .text_color(ColorRole::ErrorText)
            .bounds(8, 178, 400, 20)
            .visible(false),
    );
    let used_by_label = ui.add(
        detail_group,
        Label::new("")
            .show_accel_char(false)
            .auto_size(false)
            .bounds(8, 170, 400, 17),
    );
    let source_title_editor = ui.add(
        detail_group,
        Edit::new("")
            .with_accessible_name("Source title")
            .read_only(true)
            .tab_stop(false)
            .bounds(6, 30, 250, 22)
            .visible(false),
    );
    let target_title_editor = ui.add(
        detail_group,
        Memo::new("")
            .with_accessible_name("Translation title")
            .with_hint("Dialog title in the translation language")
            .word_wrap(false)
            .want_return(false)
            .with_scroll_bars(ScrollBars::None)
            .tab_stop(true)
            .bounds(300, 30, 250, 22)
            .visible(false)
            .on_key({
                let doc = doc_key.clone();
                move |event| {
                    if event.pressed
                        && event.modifiers.command()
                        && !event.modifiers.alt
                        && event.key == bevel::Key::Enter
                    {
                        Some(Msg::Strings(StringsMsg::TranslateNext { doc: doc.clone() }))
                    } else {
                        None
                    }
                }
            })
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Strings(StringsMsg::DetailPartChanged {
                        doc: doc.clone(),
                        part: 0,
                        text,
                    })
                }
            }),
    );
    let source_editor = ui.add(
        detail_group,
        Memo::new("")
            .with_accessible_name("Source message")
            .read_only(true)
            .tab_stop(false)
            .word_wrap(true)
            .with_scroll_bars(ScrollBars::Vertical)
            .bounds(6, 54, 250, 118)
            .visible(false),
    );
    let detail_editor = ui.add(
        detail_group,
        Memo::new("")
            .with_accessible_name("Translation text")
            .word_wrap(true)
            .want_return(false)
            .with_scroll_bars(ScrollBars::Vertical)
            .bounds(8, 28, 400, 140)
            .on_key({
                let doc = doc_key.clone();
                move |event| {
                    if event.pressed
                        && event.modifiers.command()
                        && !event.modifiers.alt
                        && event.key == bevel::Key::Enter
                    {
                        Some(Msg::Strings(StringsMsg::TranslateNext { doc: doc.clone() }))
                    } else {
                        None
                    }
                }
            })
            .on_change({
                let doc = doc_key.clone();
                let paired_mode = is_paired(&mode);
                move |text| {
                    if paired_mode {
                        Msg::Strings(StringsMsg::DetailPartChanged {
                            doc: doc.clone(),
                            part: 1,
                            text,
                        })
                    } else {
                        Msg::Strings(StringsMsg::DetailChanged {
                            doc: doc.clone(),
                            text,
                        })
                    }
                }
            }),
    );
    let mut grid_builder = Grid::new()
        .with_accessible_name("Client strings")
        .align(Align::Client)
        .header(true)
        .indicator(false)
        .with_row_height(GRID_ROW_HEIGHT)
        .row_select(true)
        .row_resize(false)
        .visible(!is_derived)
        .bounds(0, 0, 0, 0);
    let default_target_lang = match &mode {
        StringsMode::Group { columns, .. } if columns.len() > 1 => 1,
        _ => 0,
    };
    match &mode {
        StringsMode::Group {
            layout, columns, ..
        } => {
            let langs = visible_language_indices_for(false, 0, default_target_lang, columns.len());
            for column in group_grid_columns(*layout, columns, &langs) {
                grid_builder = grid_builder.column(column);
            }
        }
        StringsMode::List { .. } => {
            grid_builder = grid_builder
                .column(
                    GridColumn::new("No.")
                        .with_width(LINE_COL_WIDTH)
                        .with_alignment(Alignment::Right)
                        .read_only(),
                )
                .column(GridColumn::new("Word").with_width(520));
        }
        StringsMode::Derived { .. } => {
            grid_builder = grid_builder
                .column(
                    GridColumn::new("No.")
                        .with_width(LINE_COL_WIDTH)
                        .with_alignment(Alignment::Right)
                        .read_only(),
                )
                .column(GridColumn::new("Text").with_width(520).read_only());
        }
        StringsMode::Lines => {
            grid_builder = grid_builder
                .column(
                    GridColumn::new("No.")
                        .with_width(LINE_COL_WIDTH)
                        .with_alignment(Alignment::Right)
                        .read_only(),
                )
                .column(GridColumn::new("Text").with_width(520));
        }
    }
    let grid = ui.add(
        body,
        grid_builder
            .on_context_menu({
                let doc = doc_key.clone();
                move |row, col, point| {
                    Msg::Strings(StringsMsg::RowContext {
                        doc: doc.clone(),
                        row,
                        col,
                        point,
                    })
                }
            })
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
        indexed,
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
        clear_button,
        insert_button,
        remove_button,
        up_button,
        down_button,
        sort_button,
        detail_group,
        detail_splitter,
        detail_editor,
        detail_error,
        used_by_label,
        used_by_text: String::new(),
        source_label,
        source_combo,
        target_label,
        target_combo,
        source_editor,
        source_title_editor,
        target_title_editor,
        untranslated_check,
        all_languages_check,
        progress_label,
        detail_warning,
        source_lang: 0,
        target_lang: default_target_lang,
        untranslated_filter: false,
        all_languages: false,
        held_row: None,
        detail_inner: (360, (detail_height - 10).max(70)),
        detail_height,
        detail_size_seen: false,
        translated_count: 0,
        untranslated_count: 0,
        selected_col: 1,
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
        if let StringsMode::Group { layout, .. } = &self.mode {
            let parts = layout.lines_per_row();
            let Some(group) = self.group.as_ref() else {
                self.visible.clear();
                return;
            };
            let row_count = group.row_count;
            let source_lang = self.source_lang;
            let target_lang = self.target_lang;
            let untranslated_only = self.untranslated_filter;
            let held = self.held_row;
            self.visible = (0..row_count)
                .filter(|&row| {
                    if held == Some(row) {
                        return true;
                    }
                    let matches_text = needle.is_empty()
                        || (row + 1).to_string().contains(&needle)
                        || group.columns.iter().any(|column| {
                            column
                                .lines
                                .iter()
                                .skip(row * parts)
                                .take(parts)
                                .any(|line| line.to_lowercase().contains(&needle))
                        });
                    let matches_translation =
                        !untranslated_only || !row_translated(self, row, source_lang, target_lang);
                    matches_text && matches_translation
                })
                .collect();
            return;
        }
        let held = self.held_row;
        self.visible = self
            .edf
            .lines
            .iter()
            .enumerate()
            .filter(|(index, line)| {
                held == Some(*index)
                    || needle.is_empty()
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
/// accounting for its borders, No. column and vertical scrollbar.
fn text_column_width(ui: &Ui<Msg>, doc: &StringsDoc) -> i32 {
    let (border, bar, vbar) = scroll_metrics(ui, doc);
    let reserved = border * 2 + LINE_COL_WIDTH + if vbar { bar } else { 0 };
    (doc.width - reserved).max(120)
}

/// Resize the content columns to fill the current document width.
fn resize_columns(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    if doc.width <= 0 {
        return;
    }
    match &doc.mode {
        StringsMode::Group {
            layout, columns, ..
        } => {
            let (border, bar, vbar) = scroll_metrics(ui, doc);
            let reserved = border * 2 + if vbar { bar } else { 0 };
            let available = (doc.width - reserved).max(0);
            let count = (visible_language_indices(doc, columns.len()).len()
                * layout.lines_per_row()) as i32;
            if count == 0 {
                return;
            }
            let id_width = LINE_COL_WIDTH.min(available / 2);
            ui[doc.grid].set_column_width(0, id_width);
            let rest = (available - id_width).max(count * MIN_LANGUAGE_COL_WIDTH);
            let base = rest / count;
            let extra = rest - base * count;
            for index in 0..count as usize {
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
    let col = if doc.selected_col > 0 {
        doc.selected_col
    } else {
        let grid_col = ui[doc.grid].caret().map(|(_, col)| col).unwrap_or(1);
        canonical_col_for_grid(doc, grid_col)
    };
    let text = if col == 0 {
        String::new()
    } else {
        cell_text(doc, actual, col).unwrap_or_default()
    };
    ui[doc.grid].set_hint(text);
}

/// Re-reads the EDF table from the project and updates the grid and labels.
/// Applies the active scheme's warning color after a theme or color scheme change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    let warning = AppColors::from_scheme(ui.scheme()).warning;
    ui[doc.detail_warning].set_text_color(Some(warning.into()));
}

pub fn refresh_strings_doc(ui: &mut Ui<Msg>, doc: &mut StringsDoc, project: &Project) {
    let old_selected = doc.selected;
    let old_col = if doc.selected_col > 0 {
        doc.selected_col
    } else {
        ui[doc.grid].caret().map(|(_, col)| col).unwrap_or(1)
    };
    let mode = resolve_mode(project, &doc.file);
    doc.mode = mode.clone();
    doc.indexed = mode_indexed(project, &doc.file, &mode);
    doc.read_only = matches!(mode, StringsMode::Derived { .. });
    let is_derived = matches!(mode, StringsMode::Derived { .. });
    let hint = strings_header_hint(project, &doc.file, &mode);
    ui[doc.title_label].set_hint(hint.clone());
    ui[doc.info].set_hint(hint);
    ui[doc.grid].set_visible(!is_derived);
    ui[doc.detail_group].set_visible(!is_derived);
    clear_strings_error(ui, doc);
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
        StringsMode::Group {
            layout, columns, ..
        } => {
            let mut loaded = GroupedStrings::default();
            for (_language, file_stem) in columns {
                let project_file = format!("strings/{file_stem}.toml");
                match load_edf(project, &project_file) {
                    Ok(Some(edf)) => {
                        loaded.columns.push(GroupedColumn {
                            file: file_stem.clone(),
                            lines: edf.lines,
                        });
                    }
                    Ok(None) => {
                        loaded.columns.push(GroupedColumn {
                            file: file_stem.clone(),
                            lines: Vec::new(),
                        });
                    }
                    Err(message) => {
                        error = Some(message);
                        loaded.columns.push(GroupedColumn {
                            file: file_stem.clone(),
                            lines: Vec::new(),
                        });
                    }
                }
            }
            loaded.row_count = group_row_count(&loaded, *layout);
            doc.group = Some(loaded);
        }
    }
    if let Some(error) = error {
        ui[doc.info].set_caption(format!("Cannot read this string table: {error}"));
        ui[doc.grid].set_cells(Vec::new());
        doc.visible.clear();
        doc.selected = None;
        refresh_detail(ui, doc);
        sync_strings_buttons(ui, doc);
        return;
    }
    if let StringsMode::Derived { source, .. } = &mode {
        let source_title = edf_title_from_schema(Some(project), source);
        ui[doc.info].set_caption(crate::display::strings_derived_detail(&source_title));
        ui[doc.grid].set_cells(Vec::new());
        doc.visible.clear();
        doc.selected = None;
        refresh_detail(ui, doc);
        sync_strings_buttons(ui, doc);
        return;
    }
    if let StringsMode::Group { columns, .. } = &mode {
        if !columns.is_empty() {
            if doc.source_lang >= columns.len() {
                doc.source_lang = 0;
            }
            if doc.target_lang >= columns.len() {
                doc.target_lang = columns.len().saturating_sub(1);
            }
        }
        sync_group_grid_columns(ui, doc);
    }
    doc.recompute_visible();
    let cells: Vec<Vec<String>> = match &mode {
        StringsMode::Group {
            layout, columns, ..
        } => {
            let group = doc.group.as_ref();
            let row_count = group.map_or(0, |group| group.row_count);
            let parts = layout.lines_per_row();
            let langs = visible_language_indices(doc, columns.len());
            let width = 1 + langs.len() * parts;
            doc.visible
                .iter()
                .filter(|row| **row < row_count)
                .map(|&row| {
                    let mut cells = Vec::with_capacity(width);
                    cells.push((row + 1).to_string());
                    if let Some(group) = group {
                        for lang in &langs {
                            if let Some(column) = group.columns.get(*lang) {
                                for part in 0..parts {
                                    cells.push(
                                        column
                                            .lines
                                            .get(row * parts + part)
                                            .cloned()
                                            .unwrap_or_default(),
                                    );
                                }
                            }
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
        StringsMode::Group {
            title,
            layout,
            columns,
            ..
        } => {
            let noun = if *layout == StringGroupLayout::Pairs {
                "dialogs"
            } else {
                "texts"
            };
            let filtered = if doc.visible.len() == total {
                format!("{total} {noun}")
            } else {
                format!("{} of {total} {noun}", doc.visible.len())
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
    let col = if column_count > 1 { old_col.max(1) } else { 0 };
    doc.selected_col = col;
    if let Some(selected) = doc.selected
        && let Some(row) = doc.visible.iter().position(|index| *index == selected)
    {
        let grid_col = match &mode {
            StringsMode::Group { .. } => grid_col_for_canonical(doc, col).unwrap_or(1),
            _ => col.min(column_count - 1),
        };
        let grid_col = grid_col.min(column_count.saturating_sub(1));
        ui[doc.grid].set_selected(Some((row, grid_col)));
    } else {
        ui[doc.grid].set_selected(None);
    }
    update_strings_hint(ui, doc);
    refresh_detail(ui, doc);
    refresh_used_by(ui, doc, project);
    sync_strings_buttons(ui, doc);
}

/// Updates the read-only Used By detail line for the selected string row.
pub fn refresh_used_by(ui: &mut Ui<Msg>, doc: &mut StringsDoc, project: &Project) {
    let data = project.gui_data();
    let mut lines: Vec<u32> = Vec::new();
    if let Some(selected) = doc.selected {
        match &doc.mode {
            StringsMode::Lines => {
                if let Some(number) = doc
                    .file
                    .strip_prefix("strings/dat")
                    .and_then(|rest| rest.strip_suffix(".toml"))
                    .and_then(|stem| stem.parse::<u32>().ok())
                {
                    lines.push(number << 16 | (selected as u32 + 1));
                }
            }
            StringsMode::Group {
                layout, columns, ..
            } => {
                let parts = layout.lines_per_row();
                let content = doc.selected_col.saturating_sub(1);
                let language = content / parts;
                let part = content % parts;
                if let Some((_, file_stem)) = columns.get(language)
                    && let Some(number) = file_stem
                        .strip_prefix("dat")
                        .and_then(|rest| rest.parse::<u32>().ok())
                {
                    let line = selected as u32 * parts as u32 + part as u32 + 1;
                    lines.push(number << 16 | line);
                }
            }
            _ => {}
        }
    }
    let mut usages = Vec::new();
    for (key, text) in &data.texts {
        if lines.contains(&(text.table << 16 | text.line)) {
            for usage in crate::gui_doc::content::string_usages(&data, key) {
                if !usages
                    .iter()
                    .any(|existing: &String| existing == &usage.label)
                {
                    usages.push(usage.label);
                }
            }
        }
    }
    let text = if usages.is_empty() {
        "Used By: not used in the interface".to_owned()
    } else {
        format!("Used By: {}", usages.join(", "))
    };
    if doc.used_by_text != text {
        doc.used_by_text = text.clone();
    }
    if ui[doc.used_by_label].caption() != text {
        ui[doc.used_by_label].set_caption(text);
    }
}

fn sync_strings_buttons(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    let is_list = matches!(doc.mode, StringsMode::List { .. });
    let editable = !matches!(doc.mode, StringsMode::Derived { .. });
    let indexed = doc.indexed;
    ui[doc.search].set_visible(editable);
    ui[doc.add_button].set_visible(editable);
    ui[doc.clear_button].set_visible(editable && indexed);
    for handle in [
        doc.insert_button,
        doc.remove_button,
        doc.up_button,
        doc.down_button,
    ] {
        ui[handle].set_visible(editable && !indexed);
        if !editable || indexed {
            ui[handle].set_enabled(false);
        }
    }
    ui[doc.sort_button].set_visible(editable && is_list && !indexed);
    if !editable {
        ui[doc.add_button].set_enabled(false);
        ui[doc.clear_button].set_enabled(false);
        ui[doc.sort_button].set_enabled(false);
        return;
    }
    let total = doc.row_count();
    ui[doc.add_button].set_enabled(true);
    if indexed {
        ui[doc.clear_button].set_enabled(doc.selected.is_some());
        ui[doc.sort_button].set_enabled(false);
        return;
    }
    ui[doc.clear_button].set_enabled(false);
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
    let detail_height = app
        .settings
        .strings_detail_height
        .unwrap_or(DETAIL_HEIGHT)
        .clamp(DETAIL_MIN_HEIGHT, DETAIL_MAX_HEIGHT);
    let strings = build_strings_document(ui, root, &key, &project, detail_height);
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

/// Selects a 1-based EDF line/word for Find/Problems navigation. A paired
/// dialog table maps the physical EDF line (title or message) to its dialog
/// row and part.
pub fn focus_strings_line(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, line: u32) {
    focus_strings_cell(app, ui, key, line, 1);
}

/// Selects a 1-based EDF line and 1-based language column for Find/Problems
/// navigation.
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
    let (actual, part) = match &doc.mode {
        StringsMode::Group {
            layout: StringGroupLayout::Pairs,
            ..
        } => {
            let zero = (line.max(1) as usize) - 1;
            (zero / 2, zero % 2)
        }
        _ => ((line.max(1) as usize) - 1, 0),
    };
    if actual >= doc.row_count() {
        return;
    }
    if !doc.visible.contains(&actual) {
        doc.filter.clear();
        ui[doc.search].set_text("");
        refresh_strings_doc(ui, doc, &project);
    }
    let paired = is_paired(&doc.mode);
    let language_col = column.max(1);
    let col = if paired {
        1 + (language_col - 1) * 2 + part
    } else {
        language_col
    };
    if matches!(doc.mode, StringsMode::Group { .. }) {
        let language = language_col.saturating_sub(1);
        let lang_count = match &doc.mode {
            StringsMode::Group { columns, .. } => columns.len(),
            _ => 0,
        };
        if language < lang_count && grid_col_for_canonical(doc, col).is_none() {
            doc.all_languages = true;
            refresh_strings_doc(ui, doc, &project);
        }
    }
    let grid_col = if matches!(doc.mode, StringsMode::Group { .. }) {
        grid_col_for_canonical(doc, col).unwrap_or(1)
    } else {
        col.min(ui[doc.grid].columns().len().saturating_sub(1))
    };
    doc.selected = Some(actual);
    doc.selected_col = col;
    if let Some(row) = doc.visible.iter().position(|index| *index == actual) {
        ui[doc.grid].set_selected(Some((row, grid_col)));
        ui[doc.grid].ensure_visible((row, grid_col));
        ui.focus(doc.grid);
    }
    update_strings_hint(ui, doc);
    refresh_detail(ui, doc);
    refresh_used_by(ui, doc, &project);
    sync_strings_buttons(ui, doc);
}

fn strings_row_word(mode: &StringsMode) -> &'static str {
    match mode {
        StringsMode::List { .. } => "word",
        StringsMode::Lines => "line",
        StringsMode::Group {
            layout: StringGroupLayout::Pairs,
            ..
        } => "dialog",
        StringsMode::Group { .. } => "text row",
        StringsMode::Derived { .. } => "row",
    }
}

/// Actual row indices selected in the string grid: every row in a multi-row
/// range selection, or the model's selected row for a single-cell selection.
fn selected_string_rows(ui: &Ui<Msg>, strings: &StringsDoc) -> Vec<usize> {
    if let Some(((r0, _), (r1, _))) = ui[strings.grid].selection() {
        let lo = r0.min(r1);
        let hi = r0.max(r1);
        if hi > lo {
            let rows: Vec<usize> = strings
                .visible
                .iter()
                .skip(lo)
                .take(hi - lo + 1)
                .copied()
                .collect();
            if !rows.is_empty() {
                return rows;
            }
        }
    }
    strings.selected.into_iter().collect()
}

fn show_strings_error(ui: &mut Ui<Msg>, doc: &StringsDoc, message: &str) {
    ui[doc.detail_error].set_caption(message.to_owned());
    ui[doc.detail_error].set_visible(true);
    layout_detail_panel(ui, doc);
}

fn clear_strings_error(ui: &mut Ui<Msg>, doc: &StringsDoc) {
    if ui[doc.detail_error].caption() != "" {
        ui[doc.detail_error].set_caption("");
    }
    if ui[doc.detail_error].is_visible() {
        ui[doc.detail_error].set_visible(false);
    }
    layout_detail_panel(ui, doc);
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
                strings.held_row = None;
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
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(document) = self.documents.iter_mut().find(|d| d.key == doc) else {
                    return;
                };
                document.undo.seal();
                let Some(strings) = document.strings.as_mut() else {
                    return;
                };
                let actual = strings.visible.get(row).copied();
                let moved_on = strings.held_row.is_some() && strings.held_row != actual;
                strings.held_row = None;
                strings.selected = actual;
                if let Some((_, grid_col)) = ui[strings.grid].caret() {
                    let canonical = canonical_col_for_grid(strings, grid_col);
                    if canonical > 0 {
                        strings.selected_col = canonical;
                    }
                }
                if moved_on {
                    refresh_strings_doc(ui, strings, &project);
                    let col = strings.selected_col.clamp(1, 1_000_000);
                    strings.selected_col = col;
                    refresh_detail(ui, strings);
                    sync_strings_buttons(ui, strings);
                } else {
                    clear_strings_error(ui, strings);
                    update_strings_hint(ui, strings);
                    refresh_detail(ui, strings);
                    sync_strings_buttons(ui, strings);
                }
                refresh_used_by(ui, strings, &project);
                self.refresh_commands(ui);
            }
            StringsMsg::DetailChanged { doc, text } => {
                let Some((actual, col)) = self.strings_doc_state(&doc).and_then(|strings| {
                    strings
                        .selected
                        .map(|row| (row, detail_target_col(strings)))
                }) else {
                    return;
                };
                self.apply_strings_cell(ui, doc, actual, col, text, true);
            }
            StringsMsg::DetailPartChanged { doc, part, text } => {
                let Some((actual, col)) = self.strings_doc_state(&doc).and_then(|strings| {
                    strings
                        .selected
                        .map(|row| (row, target_col_for_part(strings, part)))
                }) else {
                    return;
                };
                self.apply_strings_cell(ui, doc, actual, col, text, true);
            }
            StringsMsg::AllLanguages { doc, checked } => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(strings) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.strings.as_mut())
                else {
                    return;
                };
                strings.all_languages = checked;
                strings.held_row = None;
                refresh_strings_doc(ui, strings, &project);
            }
            StringsMsg::DetailResize { doc, width, height } => {
                if width <= 0 || height <= 0 {
                    return;
                }
                let mut save_height = None;
                {
                    let Some(strings) = self
                        .documents
                        .iter_mut()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.strings.as_mut())
                    else {
                        return;
                    };
                    if strings.detail_inner == (width, height) {
                        return;
                    }
                    strings.detail_inner = (width, height);
                    layout_detail_panel(ui, strings);
                    let outer = ui
                        .widget_rect(strings.detail_group)
                        .map(|rect| rect.height)
                        .unwrap_or(strings.detail_height);
                    if outer != strings.detail_height {
                        let first = !strings.detail_size_seen;
                        strings.detail_height = outer;
                        strings.detail_size_seen = true;
                        if !first {
                            save_height = Some(outer.clamp(DETAIL_MIN_HEIGHT, DETAIL_MAX_HEIGHT));
                        }
                    } else if !strings.detail_size_seen {
                        strings.detail_size_seen = true;
                    }
                }
                if let Some(height) = save_height {
                    self.settings.strings_detail_height = Some(height);
                    self.save_settings(ui);
                }
            }
            StringsMsg::Clear { doc } => {
                let (rows, label) = {
                    let Some(document) = self.documents.iter().find(|d| d.key == doc) else {
                        return;
                    };
                    let Some(strings) = document.strings.as_ref() else {
                        return;
                    };
                    (
                        selected_string_rows(ui, strings),
                        strings_row_word(&strings.mode),
                    )
                };
                if rows.is_empty() {
                    status::set_message(ui, self.status, format!("Select a {label} to clear"));
                    return;
                }
                self.clear_strings_rows(ui, doc, rows);
            }
            StringsMsg::RowContext {
                doc,
                row,
                col,
                point,
            } => {
                let (client_point, indexed) = {
                    let Some(document) = self.documents.iter_mut().find(|d| d.key == doc) else {
                        return;
                    };
                    let Some(strings) = document.strings.as_mut() else {
                        return;
                    };
                    let Some(actual) = strings.visible.get(row).copied() else {
                        return;
                    };
                    let inside_selection =
                        ui[strings.grid]
                            .selection()
                            .is_some_and(|((r0, _), (r1, _))| {
                                let lo = r0.min(r1);
                                let hi = r0.max(r1);
                                row >= lo && row <= hi
                            });
                    strings.selected = Some(actual);
                    strings.held_row = None;
                    let mut clicked_grid_col = None;
                    if col > 0 {
                        let column_count = ui[strings.grid].columns().len();
                        let grid_col = col.min(column_count.saturating_sub(1).max(1)).max(1);
                        let canonical = canonical_col_for_grid(strings, grid_col);
                        if canonical > 0 {
                            strings.selected_col = canonical;
                        }
                        clicked_grid_col = Some(grid_col);
                    }
                    if !inside_selection {
                        let grid_row = row;
                        let grid_col = clicked_grid_col
                            .or_else(|| grid_col_for_canonical(strings, strings.selected_col))
                            .unwrap_or(1);
                        ui[strings.grid].set_selected(Some((grid_row, grid_col)));
                    }
                    ui.focus(strings.grid);
                    clear_strings_error(ui, strings);
                    update_strings_hint(ui, strings);
                    refresh_detail(ui, strings);
                    sync_strings_buttons(ui, strings);
                    let Some(rect) = ui.widget_rect(strings.grid) else {
                        return;
                    };
                    let Some(origin) = ui.form_client_origin(self.form) else {
                        return;
                    };
                    (
                        Point::new(rect.x - origin.x + point.x, rect.y - origin.y + point.y),
                        strings.indexed,
                    )
                };
                self.refresh_commands(ui);
                let mut menu = Menu::new();
                if indexed {
                    menu = menu
                        .item(
                            MenuItem::new("Add at &End")
                                .on_click(Msg::Strings(StringsMsg::AddLine { doc: doc.clone() })),
                        )
                        .item(
                            MenuItem::new("&Clear")
                                .on_click(Msg::Strings(StringsMsg::Clear { doc: doc.clone() })),
                        );
                } else {
                    menu = menu
                        .item(
                            MenuItem::new("Insert &Above").on_click(Msg::Strings(
                                StringsMsg::InsertLine { doc: doc.clone() },
                            )),
                        )
                        .item(
                            MenuItem::new("&Remove").on_click(Msg::Strings(
                                StringsMsg::RemoveLine { doc: doc.clone() },
                            )),
                        )
                        .item(MenuItem::new("Move &Up").on_click(Msg::Strings(
                            StringsMsg::MoveLine {
                                doc: doc.clone(),
                                delta: -1,
                            },
                        )))
                        .item(MenuItem::new("Move &Down").on_click(Msg::Strings(
                            StringsMsg::MoveLine {
                                doc: doc.clone(),
                                delta: 1,
                            },
                        )));
                }
                ui.popup_menu(self.form, menu, client_point);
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
                layout_detail_panel(ui, strings);
            }
            StringsMsg::EditCell {
                doc,
                row,
                col,
                text,
            } => {
                let Some((actual, canonical)) = self.strings_doc_state(&doc).and_then(|strings| {
                    let actual = strings.visible.get(row).copied()?;
                    let canonical = canonical_col_for_grid(strings, col);
                    (canonical > 0).then_some((actual, canonical))
                }) else {
                    return;
                };
                self.apply_strings_cell(ui, doc, actual, canonical, text, false);
            }
            StringsMsg::AddLine { doc } => {
                let Some(mode) = self
                    .strings_doc_state(&doc)
                    .map(|strings| strings.mode.clone())
                else {
                    return;
                };
                let label = strings_row_word(&mode);
                if matches!(mode, StringsMode::Group { .. }) {
                    self.edit_strings_group_rows(
                        ui,
                        doc,
                        true,
                        move |columns, layout| {
                            let parts = layout.lines_per_row();
                            let row_count = columns
                                .iter()
                                .map(|lines| lines.len().div_ceil(parts))
                                .max()
                                .unwrap_or(0);
                            let target = (row_count + 1) * parts;
                            for lines in columns.iter_mut() {
                                if lines.len() < target {
                                    lines.resize(target, String::new());
                                }
                            }
                            Ok((Some(row_count), format!("Added {label} {}", row_count + 1)))
                        },
                        "Add is not available for this document",
                    );
                } else {
                    self.edit_strings_entries(
                        ui,
                        doc,
                        true,
                        move |entries, _mode| {
                            entries.push(String::new());
                            let index = entries.len() - 1;
                            Ok((Some(index), format!("Added {label} {}", index + 1)))
                        },
                        "Add is not available for this document",
                    );
                }
            }
            StringsMsg::InsertLine { doc } => {
                if self
                    .strings_doc_state(&doc)
                    .is_some_and(|strings| strings.indexed)
                {
                    status::set_message(
                        ui,
                        self.status,
                        "Rows are fixed by line number in this table. Use Add at End or Clear.",
                    );
                    return;
                }
                let selected = self.strings_selected(&doc);
                let Some(mode) = self
                    .strings_doc_state(&doc)
                    .map(|strings| strings.mode.clone())
                else {
                    return;
                };
                let label = strings_row_word(&mode);
                if matches!(mode, StringsMode::Group { .. }) {
                    self.edit_strings_group_rows(
                        ui,
                        doc,
                        true,
                        move |columns, layout| {
                            let parts = layout.lines_per_row();
                            let row_count = columns
                                .iter()
                                .map(|lines| lines.len().div_ceil(parts))
                                .max()
                                .unwrap_or(0);
                            let at = selected.unwrap_or(row_count).min(row_count);
                            let line_at = at * parts;
                            for lines in columns.iter_mut() {
                                if lines.len() < line_at {
                                    lines.resize(line_at, String::new());
                                }
                                for _ in 0..parts {
                                    lines.insert(line_at, String::new());
                                }
                            }
                            Ok((Some(at), format!("Inserted {label} {}", at + 1)))
                        },
                        "Insert is not available for this document",
                    );
                } else {
                    self.edit_strings_entries(
                        ui,
                        doc,
                        true,
                        move |entries, _mode| {
                            let at = selected.unwrap_or(entries.len()).min(entries.len());
                            entries.insert(at, String::new());
                            Ok((Some(at), format!("Inserted {label} {}", at + 1)))
                        },
                        "Insert is not available for this document",
                    );
                }
            }
            StringsMsg::RemoveLine { doc } => {
                if self
                    .strings_doc_state(&doc)
                    .is_some_and(|strings| strings.indexed)
                {
                    status::set_message(
                        ui,
                        self.status,
                        "Rows are fixed by line number in this table. Use Add at End or Clear.",
                    );
                    return;
                }
                let (rows, mode) = {
                    let Some(document) = self.documents.iter().find(|d| d.key == doc) else {
                        return;
                    };
                    let Some(strings) = document.strings.as_ref() else {
                        return;
                    };
                    (selected_string_rows(ui, strings), strings.mode.clone())
                };
                let label = strings_row_word(&mode);
                if rows.is_empty() {
                    status::set_message(ui, self.status, format!("Select a {label} to remove"));
                    return;
                }
                if matches!(mode, StringsMode::Group { .. }) {
                    self.edit_strings_group_rows(
                        ui,
                        doc,
                        false,
                        move |columns, layout| {
                            let parts = layout.lines_per_row();
                            let row_count = columns
                                .iter()
                                .map(|lines| lines.len().div_ceil(parts))
                                .max()
                                .unwrap_or(0);
                            let mut valid: Vec<usize> = rows
                                .iter()
                                .copied()
                                .filter(|index| *index < row_count)
                                .collect();
                            valid.sort_unstable();
                            valid.dedup();
                            if valid.is_empty() {
                                return Err(format!("Select a {label} to remove"));
                            }
                            let removed = valid.len();
                            for &index in valid.iter().rev() {
                                let start = index * parts;
                                for lines in columns.iter_mut() {
                                    if start < lines.len() {
                                        let end = (start + parts).min(lines.len());
                                        lines.drain(start..end);
                                    }
                                }
                            }
                            let remaining = row_count.saturating_sub(removed);
                            let first = *rows.iter().min().unwrap_or(&0);
                            let next = (remaining > 0).then(|| first.min(remaining - 1));
                            let message = if removed == 1 {
                                format!("Removed {label} {}", first + 1)
                            } else {
                                format!("Removed {removed} {label}s")
                            };
                            Ok((next, message))
                        },
                        "Remove is not available for this document",
                    );
                } else {
                    self.edit_strings_entries(
                        ui,
                        doc,
                        false,
                        move |entries, _mode| {
                            let mut valid: Vec<usize> = rows
                                .iter()
                                .copied()
                                .filter(|index| *index < entries.len())
                                .collect();
                            valid.sort_unstable();
                            valid.dedup();
                            if valid.is_empty() {
                                return Err(format!("Select a {label} to remove"));
                            }
                            let removed = valid.len();
                            for &index in valid.iter().rev() {
                                entries.remove(index);
                            }
                            let remaining = entries.len();
                            let first = *rows.iter().min().unwrap_or(&0);
                            let next = (remaining > 0).then(|| first.min(remaining - 1));
                            let message = if removed == 1 {
                                format!("Removed {label} {}", first + 1)
                            } else {
                                format!("Removed {removed} {label}s")
                            };
                            Ok((next, message))
                        },
                        "Remove is not available for this document",
                    );
                }
            }
            StringsMsg::MoveLine { doc, delta } => {
                if self
                    .strings_doc_state(&doc)
                    .is_some_and(|strings| strings.indexed)
                {
                    status::set_message(
                        ui,
                        self.status,
                        "Rows are fixed by line number in this table. Use Add at End or Clear.",
                    );
                    return;
                }
                let Some(mode) = self
                    .strings_doc_state(&doc)
                    .map(|strings| strings.mode.clone())
                else {
                    return;
                };
                let label = strings_row_word(&mode);
                let Some(index) = self.strings_selected(&doc) else {
                    status::set_message(ui, self.status, format!("Select a {label} to move"));
                    return;
                };
                if matches!(mode, StringsMode::Group { .. }) {
                    self.edit_strings_group_rows(
                        ui,
                        doc,
                        false,
                        move |columns, layout| {
                            let parts = layout.lines_per_row();
                            let row_count = columns
                                .iter()
                                .map(|lines| lines.len().div_ceil(parts))
                                .max()
                                .unwrap_or(0);
                            let target = index as i64 + i64::from(delta);
                            if target < 0 || target >= row_count as i64 {
                                return Err(format!("Cannot move the {label} further"));
                            }
                            let target = target as usize;
                            let needed = (index.max(target) + 1) * parts;
                            for lines in columns.iter_mut() {
                                if lines.len() < needed {
                                    lines.resize(needed, String::new());
                                }
                                let from = index * parts;
                                let to = target * parts;
                                for part in 0..parts {
                                    lines.swap(from + part, to + part);
                                }
                            }
                            Ok((Some(target), format!("Moved {label} to {}", target + 1)))
                        },
                        "Move is not available for this document",
                    );
                } else {
                    self.edit_strings_entries(
                        ui,
                        doc,
                        false,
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
            }
            StringsMsg::SortWords { doc } => {
                self.edit_strings_entries(
                    ui,
                    doc,
                    false,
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
            StringsMsg::SourceLanguage { doc, row } => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(strings) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.strings.as_mut())
                else {
                    return;
                };
                let count = match &strings.mode {
                    StringsMode::Group { columns, .. } => columns.len(),
                    _ => 0,
                };
                if count > 0 {
                    strings.source_lang = row.min(count - 1);
                    strings.held_row = None;
                    refresh_strings_doc(ui, strings, &project);
                }
            }
            StringsMsg::TargetLanguage { doc, row } => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(strings) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.strings.as_mut())
                else {
                    return;
                };
                let layout = match &strings.mode {
                    StringsMode::Group {
                        layout, columns, ..
                    } if !columns.is_empty() => Some((*layout, columns.len())),
                    _ => None,
                };
                if let Some((layout, count)) = layout {
                    let parts = layout.lines_per_row();
                    strings.target_lang = row.min(count - 1);
                    strings.held_row = None;
                    strings.selected_col = 1 + strings.target_lang * parts;
                    refresh_strings_doc(ui, strings, &project);
                }
            }
            StringsMsg::UntranslatedFilter { doc, checked } => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(strings) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.strings.as_mut())
                else {
                    return;
                };
                strings.untranslated_filter = checked;
                strings.held_row = None;
                refresh_strings_doc(ui, strings, &project);
                if strings
                    .selected
                    .is_none_or(|index| !strings.visible.contains(&index))
                {
                    strings.selected = strings.visible.first().copied();
                    refresh_strings_doc(ui, strings, &project);
                }
            }
            StringsMsg::TranslateNext { doc } => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some((selected, paired, cols)) = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.strings.as_ref())
                    .and_then(|strings| {
                        let selected = strings.selected?;
                        let paired = is_paired(&strings.mode);
                        let cols = if paired {
                            (
                                target_col_for_part(strings, 0),
                                target_col_for_part(strings, 1),
                            )
                        } else {
                            (detail_target_col(strings), detail_target_col(strings))
                        };
                        Some((selected, paired, cols))
                    })
                else {
                    return;
                };
                if paired {
                    let Some((title_widget, message_widget)) = self
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.strings.as_ref())
                        .map(|strings| (strings.target_title_editor, strings.detail_editor))
                    else {
                        return;
                    };
                    let title_text = ui[title_widget].text().to_owned();
                    let message_text = ui[message_widget].text().to_owned();
                    let (title_changed, message_changed) = self
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.strings.as_ref())
                        .map(|strings| {
                            (
                                cell_text(strings, selected, cols.0).unwrap_or_default()
                                    != title_text,
                                cell_text(strings, selected, cols.1).unwrap_or_default()
                                    != message_text,
                            )
                        })
                        .unwrap_or((false, false));
                    if title_changed {
                        self.apply_strings_cell(
                            ui,
                            doc.clone(),
                            selected,
                            cols.0,
                            title_text,
                            true,
                        );
                    }
                    if message_changed {
                        self.apply_strings_cell(
                            ui,
                            doc.clone(),
                            selected,
                            cols.1,
                            message_text,
                            true,
                        );
                    }
                } else {
                    let (changed, text) = self
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.strings.as_ref())
                        .map(|strings| {
                            let editor = strings.detail_editor;
                            let text = ui[editor].text().to_owned();
                            let current = cell_text(strings, selected, cols.0).unwrap_or_default();
                            (current != text, text)
                        })
                        .unwrap_or((false, String::new()));
                    if changed {
                        self.apply_strings_cell(ui, doc.clone(), selected, cols.0, text, true);
                    }
                }
                let Some(strings) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.strings.as_mut())
                else {
                    return;
                };
                let paired = is_paired(&strings.mode);
                if paired {
                    let title_missing =
                        cell_text(strings, selected, target_col_for_part(strings, 0))
                            .unwrap_or_default()
                            .trim()
                            .is_empty();
                    let message_missing =
                        cell_text(strings, selected, target_col_for_part(strings, 1))
                            .unwrap_or_default()
                            .trim()
                            .is_empty();
                    if title_missing || message_missing {
                        refresh_strings_doc(ui, strings, &project);
                        let focus = if title_missing {
                            strings.target_title_editor
                        } else {
                            strings.detail_editor
                        };
                        ui.focus(focus);
                        let missing = if title_missing { "title" } else { "message" };
                        status::set_message(
                            ui,
                            self.status,
                            format!("Entry {} is missing its {missing}", selected + 1),
                        );
                        return;
                    }
                }
                strings.held_row = None;
                strings.selected = Some(selected);
                refresh_strings_doc(ui, strings, &project);
                let total = strings.row_count();
                let source = strings.source_lang;
                let target = strings.target_lang;
                let next = (selected + 1..total).chain(0..selected).find(|row| {
                    strings.visible.contains(row) && !row_translated(strings, *row, source, target)
                });
                if let Some(row) = next {
                    strings.selected = Some(row);
                    if let Some(visible_row) =
                        strings.visible.iter().position(|index| *index == row)
                    {
                        let grid_col = grid_col_for_canonical(
                            strings,
                            1 + strings.target_lang
                                * match &strings.mode {
                                    StringsMode::Group { layout, .. } => layout.lines_per_row(),
                                    _ => 1,
                                },
                        )
                        .unwrap_or(1);
                        ui[strings.grid].set_selected(Some((visible_row, grid_col)));
                        ui[strings.grid].ensure_visible((visible_row, grid_col));
                    }
                    refresh_strings_doc(ui, strings, &project);
                    let focus = if paired {
                        let title_missing =
                            cell_text(strings, row, target_col_for_part(strings, 0))
                                .unwrap_or_default()
                                .trim()
                                .is_empty();
                        if title_missing {
                            strings.target_title_editor
                        } else {
                            strings.detail_editor
                        }
                    } else {
                        strings.detail_editor
                    };
                    ui.focus(focus);
                    status::set_message(ui, self.status, format!("Moved to entry {}", row + 1));
                } else {
                    refresh_strings_doc(ui, strings, &project);
                    status::set_message(ui, self.status, "No more missing translations");
                }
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

    /// Clears the text of `rows` in place for a table read by line number.
    /// Grouped documents clear every language column of each row in one undo
    /// step; the rows stay in the files as empty lines.
    pub(crate) fn clear_strings_rows(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        rows: Vec<usize>,
    ) -> bool {
        let Some(strings) = self.strings_doc_state(&doc) else {
            return false;
        };
        let mode = strings.mode.clone();
        let indexed = strings.indexed;
        let read_only = strings.read_only;
        if read_only {
            status::set_message(ui, self.status, "This generated file is read-only");
            return false;
        }
        if !indexed {
            status::set_message(
                ui,
                self.status,
                "Clear is only available for tables read by line number",
            );
            return false;
        }
        let mut rows = rows;
        rows.sort_unstable();
        rows.dedup();
        if rows.is_empty() {
            status::set_message(ui, self.status, "Select a row to clear");
            return false;
        }
        let label = strings_row_word(&mode);
        let first = rows[0];
        let count = rows.len();
        if matches!(mode, StringsMode::Group { .. }) {
            let rows_for_edit = rows.clone();
            self.edit_strings_group_rows(
                ui,
                doc,
                false,
                move |columns, layout| {
                    let parts = layout.lines_per_row();
                    let mut changed = false;
                    for &row in &rows_for_edit {
                        let start = row * parts;
                        for lines in columns.iter_mut() {
                            for part in 0..parts {
                                if let Some(line) = lines.get_mut(start + part)
                                    && !line.is_empty()
                                {
                                    line.clear();
                                    changed = true;
                                }
                            }
                        }
                    }
                    if !changed {
                        return Err(format!("The selected {label} is already empty"));
                    }
                    let message = if count == 1 {
                        format!("Cleared {label} {}", first + 1)
                    } else {
                        format!("Cleared {count} {label}s")
                    };
                    Ok((Some(first), message))
                },
                "Clear is not available for this document",
            );
        } else {
            let rows_for_edit = rows;
            self.edit_strings_entries(
                ui,
                doc,
                false,
                move |entries, _mode| {
                    let mut changed = false;
                    for &row in &rows_for_edit {
                        if let Some(line) = entries.get_mut(row)
                            && !line.is_empty()
                        {
                            line.clear();
                            changed = true;
                        }
                    }
                    if !changed {
                        return Err(format!("The selected {label} is already empty"));
                    }
                    let message = if count == 1 {
                        format!("Cleared {label} {}", first + 1)
                    } else {
                        format!("Cleared {count} {label}s")
                    };
                    Ok((Some(first), message))
                },
                "Clear is not available for this document",
            );
        }
        true
    }

    /// Pastes a rectangular block of cells into a grouped dialog/UI table
    /// over `target_rows` starting at `start_col`, overwriting cells in place.
    /// The whole block is validated first and applied as one undo step; it
    /// never adds rows or columns and leaves every file untouched when it does
    /// not fit.
    pub(crate) fn paste_strings_group_block(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        target_rows: Vec<usize>,
        start_col: usize,
        mut block: Vec<Vec<String>>,
    ) -> bool {
        let prepared = {
            let Some(open) = self.open.as_ref() else {
                return false;
            };
            let Some(document) = self.documents.iter().find(|d| d.key == doc) else {
                return false;
            };
            let Some(strings) = document.strings.as_ref() else {
                return false;
            };
            if strings.read_only {
                status::set_message(ui, self.status, "This generated file is read-only");
                return true;
            }
            let StringsMode::Group {
                layout, columns, ..
            } = &strings.mode
            else {
                status::set_message(ui, self.status, "Paste is not available for this document");
                return true;
            };
            if block.is_empty() {
                return true;
            }
            let layout = *layout;
            let parts = layout.lines_per_row();
            let max_cols = block.iter().map(Vec::len).max().unwrap_or(0);
            let row_count = strings.row_count();
            let visible_langs = visible_language_indices(strings, columns.len());
            let total_cols = 1 + visible_langs.len() * parts;
            if max_cols == 0
                || start_col < 1
                || start_col + max_cols > total_cols
                || target_rows.len() != block.len()
                || target_rows.iter().any(|row| *row >= row_count)
            {
                status::set_message(
                    ui,
                    self.status,
                    "The pasted block does not fit in the table, so nothing was changed.",
                );
                return true;
            }
            for row in &mut block {
                row.resize(max_cols, String::new());
            }
            for row in &block {
                for cell in row {
                    if cell.contains(['\t', '\r', '\n']) {
                        status::set_message(
                            ui,
                            self.status,
                            "Pasted cells can't contain tabs or line breaks.",
                        );
                        return true;
                    }
                    if let Err(error) = validate_strings_text(&strings.mode, cell) {
                        status::set_message(ui, self.status, error);
                        return true;
                    }
                }
            }
            let columns = columns.clone();
            let mut metas = Vec::with_capacity(columns.len());
            let mut edfs = Vec::with_capacity(columns.len());
            for (_language, stem) in &columns {
                let project_file = format!("strings/{stem}.toml");
                let old_bytes = open.project.client_files.get(&project_file).cloned();
                let encoding = open
                    .project
                    .string_schema
                    .table(stem)
                    .map_or(EdfEncoding::Plain, |table| table.encoding);
                let edf = match old_bytes.as_deref() {
                    Some(bytes) => match edf_project_from_toml(&project_file, bytes) {
                        Ok(edf) => edf,
                        Err(error) => {
                            status::set_message(ui, self.status, error.to_string());
                            return true;
                        }
                    },
                    None => EdfFile {
                        encoding,
                        lines: Vec::new(),
                        trailing_newline: true,
                    },
                };
                metas.push((project_file, old_bytes));
                edfs.push(edf);
            }
            let mut changed = false;
            for (row_offset, row) in block.iter().enumerate() {
                let actual_row = target_rows[row_offset];
                for (col_offset, text) in row.iter().enumerate() {
                    let grid_col = start_col + col_offset;
                    let content = grid_col - 1;
                    let slot = content / parts;
                    let part = content % parts;
                    let Some(language) = visible_langs.get(slot).copied() else {
                        continue;
                    };
                    let Some(edf) = edfs.get_mut(language) else {
                        continue;
                    };
                    let line_index = actual_row * parts + part;
                    if edf.lines.len() <= line_index {
                        if text.is_empty() {
                            continue;
                        }
                        edf.lines.resize(line_index + 1, String::new());
                    }
                    if edf.lines[line_index] != *text {
                        edf.lines[line_index] = text.clone();
                        changed = true;
                    }
                }
            }
            if !changed {
                status::set_message(
                    ui,
                    self.status,
                    "The pasted text is the same as the selected cells",
                );
                return true;
            }
            let mut commands = Vec::new();
            for ((project_file, old_bytes), edf) in metas.into_iter().zip(edfs) {
                if old_bytes.is_none() && edf.lines.is_empty() {
                    continue;
                }
                let new_bytes = match edf_project_to_toml(&edf) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        status::set_message(ui, self.status, error.to_string());
                        return true;
                    }
                };
                if old_bytes.as_deref() == Some(new_bytes.as_slice()) {
                    continue;
                }
                commands.push(Command::SetClientFile {
                    path: format!("client/{project_file}"),
                    before: old_bytes,
                    after: Some(new_bytes),
                });
            }
            if commands.is_empty() {
                status::set_message(
                    ui,
                    self.status,
                    "The pasted text is the same as the selected cells",
                );
                return true;
            }
            let command = if commands.len() == 1 {
                commands.pop().unwrap_or(Command::Composite(Vec::new()))
            } else {
                Command::Composite(commands)
            };
            let rows = block.len();
            let cols = max_cols;
            let message = if rows == 1 && cols == 1 {
                "Pasted into the selected cell".to_owned()
            } else {
                format!("Pasted {rows} row{}", if rows == 1 { "" } else { "s" })
            };
            let first_row = target_rows.first().copied().unwrap_or(0);
            let start_content = start_col.saturating_sub(1);
            let start_canonical = visible_langs
                .get(start_content / parts)
                .map(|language| 1 + language * parts + start_content % parts)
                .unwrap_or(1);
            (command, message, start_canonical, first_row)
        };
        let (command, message, start_col, first_row) = prepared;
        if let Err(error) = self.execute_command(ui, &doc, command, false) {
            status::set_message(ui, self.status, error);
            return false;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return false;
        };
        if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
            && let Some(strings) = document.strings.as_mut()
        {
            strings.selected_col = start_col;
        }
        self.finish_strings_rows_change(ui, &doc, &project, Some(first_row), message, false);
        true
    }

    fn refresh_open_string_docs(&mut self, ui: &mut Ui<Msg>, project: &Project) {
        for document in &mut self.documents {
            if matches!(document.key, DocKey::Text(_)) {
                crate::help_doc::refresh_document(ui, document, project);
            }
        }
    }

    fn apply_strings_cell(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        actual: usize,
        col: usize,
        text: String,
        from_detail: bool,
    ) {
        if let Some(strings) = self
            .documents
            .iter_mut()
            .find(|d| d.key == doc)
            .and_then(|document| document.strings.as_mut())
        {
            strings.held_row = from_detail.then_some(actual);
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
            if strings.read_only {
                status::set_message(ui, self.status, "This generated file is read-only");
                return;
            }
            if col == 0 {
                return;
            }
            let result = build_strings_cell_command(
                &open.project,
                &strings.mode,
                file,
                strings.group.as_ref(),
                actual,
                col,
                &text,
            );
            (result, actual)
        };
        let (result, actual) = prepared;
        let Some(result) = result else {
            if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                && let Some(strings) = document.strings.as_mut()
            {
                clear_strings_error(ui, strings);
            }
            return;
        };
        let command = match result {
            Ok(command) => command,
            Err(error) => {
                if !from_detail
                    && let Some(project) = self.open.as_ref().map(|open| open.project.clone())
                    && let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                    && let Some(strings) = document.strings.as_mut()
                {
                    refresh_strings_doc(ui, strings, &project);
                }
                if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                    && let Some(strings) = document.strings.as_mut()
                {
                    strings.selected = Some(actual);
                    strings.selected_col = col;
                    show_strings_error(ui, strings, &error);
                }
                status::set_message(ui, self.status, error);
                return;
            }
        };
        if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc) {
            let continues = if from_detail {
                let old_cell = document
                    .strings
                    .as_ref()
                    .and_then(|strings| cell_text(strings, actual, col))
                    .unwrap_or_default();
                let continues = document.text_edit_continues(&old_cell, &text);
                if !continues {
                    document.undo.seal();
                }
                continues
            } else {
                document.reset_text_edit();
                document.undo.seal();
                false
            };
            let _ = continues;
        }
        if let Err(error) = self.execute_command(ui, &doc, command, from_detail) {
            if !from_detail
                && let Some(project) = self.open.as_ref().map(|open| open.project.clone())
                && let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                && let Some(strings) = document.strings.as_mut()
            {
                refresh_strings_doc(ui, strings, &project);
            }
            if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                && let Some(strings) = document.strings.as_mut()
            {
                show_strings_error(ui, strings, &error);
            }
            status::set_message(ui, self.status, error);
            return;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
            && let Some(strings) = document.strings.as_mut()
        {
            clear_strings_error(ui, strings);
            strings.selected = Some(actual);
            strings.selected_col = col;
        }
        // Editing one table can change a generated read-only table (the
        // credits check follows the credits table), so refresh every open
        // client string document.
        self.refresh_open_string_docs(ui, &project);
        if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
            && let Some(strings) = document.strings.as_mut()
        {
            strings.selected = Some(actual);
            strings.selected_col = col;
            refresh_strings_doc(ui, strings, &project);
        }
        self.schedule_validation(ui, None, false);
    }

    fn edit_strings_group_rows(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        new_row: bool,
        mutate: impl FnOnce(
            &mut Vec<Vec<String>>,
            StringGroupLayout,
        ) -> Result<(Option<usize>, String), String>,
        unavailable: &str,
    ) {
        let prepared = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let DocKey::Text(_) = &doc else {
                return;
            };
            let Some(document) = self.documents.iter().find(|d| d.key == doc) else {
                return;
            };
            let Some(strings) = document.strings.as_ref() else {
                return;
            };
            if strings.read_only {
                status::set_message(ui, self.status, unavailable);
                return;
            }
            let StringsMode::Group {
                layout, columns, ..
            } = &strings.mode
            else {
                status::set_message(ui, self.status, unavailable);
                return;
            };
            let layout = *layout;
            let mut metas = Vec::with_capacity(columns.len());
            let mut entries = Vec::with_capacity(columns.len());
            for (_language, stem) in columns {
                let project_file = format!("strings/{stem}.toml");
                let old_bytes = open.project.client_files.get(&project_file).cloned();
                let encoding = open
                    .project
                    .string_schema
                    .table(stem)
                    .map_or(EdfEncoding::Plain, |table| table.encoding);
                let (lines, trailing) = match old_bytes.as_deref() {
                    Some(bytes) => match edf_project_from_toml(&project_file, bytes) {
                        Ok(edf) => (edf.lines, edf.trailing_newline),
                        Err(error) => {
                            status::set_message(ui, self.status, error.to_string());
                            return;
                        }
                    },
                    None => (Vec::new(), true),
                };
                metas.push((project_file, old_bytes, encoding, trailing));
                entries.push(lines);
            }
            let (selected, message) = match mutate(&mut entries, layout) {
                Ok(result) => result,
                Err(error) => {
                    status::set_message(ui, self.status, error);
                    return;
                }
            };
            let mut commands = Vec::new();
            for ((project_file, old_bytes, encoding, trailing), lines) in
                metas.into_iter().zip(entries)
            {
                if old_bytes.is_none() && lines.is_empty() {
                    continue;
                }
                let edf = EdfFile {
                    encoding,
                    lines,
                    trailing_newline: trailing,
                };
                let new_bytes = match edf_project_to_toml(&edf) {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        status::set_message(ui, self.status, error.to_string());
                        return;
                    }
                };
                if old_bytes.as_deref() == Some(new_bytes.as_slice()) {
                    continue;
                }
                commands.push(Command::SetClientFile {
                    path: format!("client/{project_file}"),
                    before: old_bytes,
                    after: Some(new_bytes),
                });
            }
            if commands.is_empty() {
                status::set_message(ui, self.status, message);
                return;
            }
            let command = if commands.len() == 1 {
                commands.pop().unwrap_or(Command::Composite(Vec::new()))
            } else {
                Command::Composite(commands)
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
        self.finish_strings_rows_change(ui, &doc, &project, selected, message, new_row);
    }

    pub(crate) fn edit_strings_entries(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: DocKey,
        new_row: bool,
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
        self.finish_strings_rows_change(ui, &doc, &project, selected, message, new_row);
    }

    /// Refreshes string documents after a row change, keeps the selected row
    /// visible and focuses the grid. A newly added, inserted or pasted row
    /// clears a filter that would hide it; other row changes keep the filter
    /// and select the nearest visible row instead.
    fn finish_strings_rows_change(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        project: &Project,
        selected: Option<usize>,
        message: String,
        new_row: bool,
    ) {
        self.refresh_open_string_docs(ui, project);
        let mut final_message = message;
        if let Some(document) = self.documents.iter_mut().find(|d| &d.key == doc)
            && let Some(strings) = document.strings.as_mut()
        {
            strings.selected = selected;
            refresh_strings_doc(ui, strings, project);
            let hidden = strings.selected.is_some_and(|index| {
                index < strings.row_count() && !strings.visible.contains(&index)
            });
            if hidden && new_row {
                strings.filter.clear();
                if ui[strings.search].text() != strings.filter {
                    let filter = strings.filter.clone();
                    ui[strings.search].set_text(filter);
                }
                refresh_strings_doc(ui, strings, project);
                final_message = format!("{final_message}; filter cleared to show the selected row");
            } else if hidden {
                let target = strings.selected.unwrap_or(0);
                let nearest = strings
                    .visible
                    .iter()
                    .copied()
                    .find(|index| *index >= target)
                    .or_else(|| strings.visible.last().copied());
                strings.selected = nearest;
                refresh_strings_doc(ui, strings, project);
            }
            if let Some(index) = strings.selected
                && let Some(row) = strings.visible.iter().position(|visible| *visible == index)
            {
                let columns = ui[strings.grid].columns().len();
                let col = if matches!(strings.mode, StringsMode::Group { .. }) {
                    strings.selected_col.max(1)
                } else {
                    strings
                        .selected_col
                        .clamp(1, columns.saturating_sub(1).max(1))
                };
                strings.selected_col = col;
                let grid_col = if matches!(strings.mode, StringsMode::Group { .. }) {
                    grid_col_for_canonical(strings, col).unwrap_or(1)
                } else {
                    col
                };
                let grid_col = grid_col.min(columns.saturating_sub(1).max(1));
                ui[strings.grid].set_selected(Some((row, grid_col)));
                ui[strings.grid].ensure_visible((row, grid_col));
                ui.focus(strings.grid);
                update_strings_hint(ui, strings);
                refresh_detail(ui, strings);
                sync_strings_buttons(ui, strings);
            }
        }
        self.refresh_commands(ui);
        self.schedule_validation(ui, None, false);
        status::set_message(ui, self.status, final_message);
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
    if col == 0 || matches!(mode, StringsMode::Derived { .. }) {
        return None;
    }
    if let Err(error) = validate_strings_text(mode, text) {
        return Some(Err(error));
    }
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
        StringsMode::Group { layout, .. } => {
            let loaded = group?;
            let parts = layout.lines_per_row();
            let content = col - 1;
            let language = content / parts;
            let part = content % parts;
            let column = loaded.columns.get(language)?;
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
            let line_index = actual * parts + part;
            if edf.lines.len() <= line_index {
                edf.lines.resize(line_index + 1, String::new());
            }
            if edf.lines[line_index] == text {
                return None;
            }
            edf.lines[line_index] = text.to_owned();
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
