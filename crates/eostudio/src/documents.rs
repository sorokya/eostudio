//! Document registry types (A1 placeholders; A4 fills in the record editor).

use bevel::{DockPanel, Handle, Memo};
use eostudio_core::edit::{SavePoint, UndoStack};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;

use crate::editor::record::RecordEditor;
use crate::formula_doc::FormulaDoc;
use crate::gfx_doc::GfxDocument;
use crate::gfx_sheet_doc::GfxSheetDocument;
use crate::map_doc::MapDocument;
use crate::msg::Msg;
use crate::schema_doc::SchemaDoc;

/// What a document tab is for.
#[allow(dead_code)] // placeholders for later milestones and tests
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DocKey {
    Record {
        table: String,
        key: Key,
    },
    Map(Key),
    Quest(Key),
    Gfx(String),
    /// One graphics entry opened as a frame grid sheet document.
    GfxSheet {
        file: String,
        id: u32,
    },
    /// One graphics entry opened on the paint canvas.
    GfxPaint {
        file: String,
        id: u32,
    },
    /// A client data document: an EDF string table (`strings/*.toml`) or an
    /// EHF help page (`help/*.txt`).
    Text(String),
    Formulas,
    /// The project's editable client drawing values (`gfx/client_tables.toml`).
    ClientDrawing,
    Schema(String),
    /// A semantic diff document for one project file between two snapshots.
    GitDiff {
        path: String,
        /// The old side revision; `None` means the working tree.
        from: Option<String>,
        /// The new side revision; `None` means the working tree.
        to: Option<String>,
    },
    /// Repository or per-file commit history.
    GitHistory {
        path: Option<String>,
    },
    /// The single "Loss report" tab showing the latest import/build losses.
    LossReport,
    /// Two records of one table (or two maps) compared side by side.
    Compare {
        table: String,
        left: Key,
        right: Key,
    },
    /// One Interface screen (gui/screens/<key>.toml).
    GuiScreen(String),
    /// The theme colours and text styles document (gui/theme.toml).
    GuiTheme,
    /// The Messages document (gui/messages.toml).
    GuiMessages,
    /// A screen compared side by side with the client default.
    GuiCompare {
        screen: String,
    },
    /// The Try It runtime for one Interface screen.
    GuiTryIt(String),
}

impl DocKey {
    /// The stable dock panel id for the document.
    pub fn panel_id(&self) -> String {
        match self {
            Self::Record { table, key } => format!("record:{table}:{key}"),
            Self::Map(key) => format!("map:{key}"),
            Self::Quest(key) => format!("quest:{key}"),
            Self::Gfx(file) => format!("gfx:{file}"),
            Self::GfxSheet { file, id } => format!("gfxs:{file}:{id}"),
            Self::GfxPaint { file, id } => format!("gfxp:{file}:{id}"),
            Self::Text(file) => format!("text:{file}"),
            Self::Formulas => "formulas".to_owned(),
            Self::ClientDrawing => "client-drawing".to_owned(),
            Self::Schema(table) => format!("schema:{table}"),
            Self::GitDiff { path, from, to } => format!(
                "gitdiff:{}:{}:{}",
                from.as_deref().unwrap_or("work"),
                to.as_deref().unwrap_or("work"),
                path
            ),
            Self::GitHistory { path } => {
                format!("githistory:{}", path.as_deref().unwrap_or("all"))
            }
            Self::LossReport => "loss-report".to_owned(),
            Self::Compare { table, left, right } => {
                format!("compare:{table}:{left}:{right}")
            }
            Self::GuiScreen(key) => format!("guiscreen:{key}"),
            Self::GuiTheme => "guitheme".to_owned(),
            Self::GuiMessages => "guimessages".to_owned(),
            Self::GuiCompare { screen } => format!("guicompare:{screen}"),
            Self::GuiTryIt(screen) => format!("guitryit:{screen}"),
        }
    }
}

/// One open (or closed-but-cached) document tab.
#[derive(Debug)]
pub struct Document {
    pub key: DocKey,
    pub panel: Handle<DockPanel>,
    pub open: bool,
    /// A VS Code-style preview tab: italic title, replaced by the next single-click
    /// preview and made persistent on double-click or first edit.
    pub preview: bool,
    /// Pinned document tab: stays left in its group, is never replaced by a preview and
    /// is remembered by the workspace.
    pub pinned: bool,
    /// Whether the record differs from its last save point.
    pub dirty: bool,
    /// Per-document undo history.
    pub undo: UndoStack,
    /// The history position last saved.
    pub save_point: SavePoint,
    /// The undo cursor at the save point, so "No" can move back to it.
    pub save_cursor: usize,
    /// The generated editor for a record document; placeholder documents have none.
    pub editor: Option<RecordEditor>,
    /// The viewport state for a map document.
    pub map: Option<MapDocument>,
    /// The widgets and sample-input state for the Formulas document.
    pub formula: Option<FormulaDoc>,
    /// The state of the Client Drawing document.
    pub client_drawing: Option<crate::client_drawing::ClientDrawingDoc>,
    /// Last client-drawing field changed in this document, so a held spinner
    /// coalesces while a different value starts a new undo step.
    pub last_client_tables_field:
        Option<(eostudio_core::client_tables::ClientGroup, String, String)>,
    /// Client tables before the current Client View offset drag began.
    pub client_drag_before: Option<eostudio_core::client_tables::ClientTables>,
    /// The state of a graphics library document.
    pub gfx: Option<GfxDocument>,
    /// The state of a frame grid sheet document.
    pub sheet: Option<GfxSheetDocument>,
    /// The state of a graphics paint canvas document.
    pub paint: Option<crate::gfx_paint_doc::GfxPaintDocument>,
    /// The source memo of an EHF help page document.
    pub text: Option<Handle<Memo<Msg>>>,
    /// The state of an EDF string table document.
    pub strings: Option<crate::strings_doc::StringsDoc>,
    /// The state of an EHF help page document.
    pub help: Option<crate::help_doc::HelpDoc>,
    /// The state of a schema editor document.
    pub schema_doc: Option<SchemaDoc>,
    /// The state of a quest editor document (M8 C).
    pub quest: Option<crate::quest_doc::QuestDoc>,
    /// The state of a semantic diff or history document (M10 B).
    pub git: Option<crate::git_diff_doc::GitDoc>,
    /// The loss report document (M11 C).
    pub loss: Option<crate::loss_doc::LossDoc>,
    /// The record/map comparison document.
    pub compare: Option<crate::compare_doc::CompareDoc>,
    /// Last text-box edit in this document, used to group undo by words and pauses.
    pub last_text_edit: Option<crate::text_undo::TextEditState>,
    /// The state of an Interface screen design document.
    pub gui: Option<crate::gui_doc::GuiScreenDoc>,
    /// The state of the Colors and Text Styles document.
    pub gui_theme: Option<crate::gui_doc::theme::GuiThemeDoc>,
    /// The state of the Messages document.
    pub gui_messages: Option<crate::gui_doc::messages_doc::MessagesDoc>,
    /// Undo history for GUI overlay edits.
    pub gui_history: crate::gui_doc::GuiHistory,
    /// Save point of the GUI history.
    pub gui_save_point: crate::gui_doc::GuiSavePoint,
    /// The state of a GUI screen compare document.
    pub gui_compare: Option<crate::gui_doc::compare::GuiCompareDoc>,
    /// The state of a Try It document.
    pub gui_try_it: Option<crate::gui_doc::try_it::TryItDoc>,
}

impl Document {
    pub fn new(
        key: DocKey,
        panel: Handle<DockPanel>,
        editor: Option<RecordEditor>,
        map: Option<MapDocument>,
        formula: Option<FormulaDoc>,
    ) -> Self {
        let undo = UndoStack::new();
        let save_point = undo.save_point();
        Self {
            key,
            panel,
            open: true,
            preview: false,
            pinned: false,
            dirty: false,
            undo,
            save_point,
            save_cursor: 0,
            editor,
            map,
            formula,
            client_drawing: None,
            last_client_tables_field: None,
            client_drag_before: None,
            gfx: None,
            sheet: None,
            paint: None,
            text: None,
            strings: None,
            help: None,
            schema_doc: None,
            quest: None,
            git: None,
            loss: None,
            compare: None,
            last_text_edit: None,
            gui: None,
            gui_theme: None,
            gui_messages: None,
            gui_history: crate::gui_doc::GuiHistory::default(),
            gui_save_point: crate::gui_doc::GuiSavePoint::default(),
            gui_compare: None,
            gui_try_it: None,
        }
    }

    /// Records a text change `old -> new` and returns whether it continues the
    /// current word/pause undo run.
    pub fn text_edit_continues(&mut self, old: &str, new: &str) -> bool {
        self.last_text_edit
            .get_or_insert_with(crate::text_undo::TextEditState::new)
            .observe(old, new)
    }

    /// Like [`text_edit_continues`](Self::text_edit_continues), comparing with
    /// the text after the previous edit when the widget already shows `new`.
    pub fn text_edit_continues_next(&mut self, new: &str) -> bool {
        self.last_text_edit
            .get_or_insert_with(crate::text_undo::TextEditState::new)
            .observe_next(new)
    }

    /// Forgets the previous text edit (for example after changing selection or focus).
    pub fn reset_text_edit(&mut self) {
        if let Some(state) = self.last_text_edit.as_mut() {
            state.reset();
        }
    }
}

/// Resolves the tab title for a document from the open project, falling back to its key.
pub fn document_title(project: Option<&Project>, key: &DocKey) -> String {
    match key {
        DocKey::Record { table, key } => crate::display::record_name_opt(project, table, key),
        DocKey::Map(key) => match project {
            Some(project) => crate::display::map_name(project, key),
            None => eostudio_core::keys::plain_map_name(key),
        },
        DocKey::Quest(key) => match project {
            Some(project) => crate::display::quest_name(project, key),
            None => eostudio_core::keys::plain_record_name("quests", key),
        },
        DocKey::Gfx(file) => project
            .map(|project| project.gfx_display_name(file))
            .unwrap_or_else(|| file.clone()),
        DocKey::GfxSheet { file, id } => crate::display::gfx_sheet_title(project, file, *id),
        DocKey::GfxPaint { file, id } => crate::display::gfx_paint_title(project, file, *id),
        DocKey::Text(file) => client_document_title_in(project, file),
        DocKey::Formulas => "Formulas".to_owned(),
        DocKey::ClientDrawing => "Client Drawing".to_owned(),
        DocKey::Schema(table) => {
            format!("Schema: {}", crate::display::table_title_in(project, table))
        }
        DocKey::GitDiff { path, .. } => format!(
            "Diff: {}",
            crate::git_diff_doc::path_display_name(project, path)
        ),
        DocKey::GitHistory { path: Some(path) } => format!(
            "History: {}",
            crate::git_diff_doc::path_display_name(project, path)
        ),
        DocKey::GitHistory { path: None } => "History".to_owned(),
        DocKey::LossReport => "Report".to_owned(),
        DocKey::Compare { table, left, right } => {
            let side = |key: &Key| match project {
                Some(project) => crate::display::compare_side_name(project, table, key),
                None => crate::display::record_name_opt(None, table, key),
            };
            format!("Compare: {} and {}", side(left), side(right))
        }
        DocKey::GuiScreen(key) => project
            .and_then(|project| {
                project
                    .gui_data()
                    .screens
                    .get(key)
                    .map(|screen| screen.name.clone())
            })
            .unwrap_or_else(|| crate::display::humanize_slug(key)),
        DocKey::GuiTheme => "Colors and Text Styles".to_owned(),
        DocKey::GuiMessages => "Messages".to_owned(),
        DocKey::GuiCompare { screen } => {
            let name = project
                .and_then(|project| {
                    project
                        .gui_data()
                        .screens
                        .get(screen)
                        .map(|s| s.name.clone())
                })
                .unwrap_or_else(|| crate::display::humanize_slug(screen));
            format!("Compare: {name} and Client Default")
        }
        DocKey::GuiTryIt(screen) => {
            let name = project
                .and_then(|project| {
                    project
                        .gui_data()
                        .screens
                        .get(screen)
                        .map(|s| s.name.clone())
                })
                .unwrap_or_else(|| crate::display::humanize_slug(screen));
            format!("Try It: {name}")
        }
    }
}

/// Titles for a set of open documents. Map tabs whose display name is shared by
/// another map tab get a plain disambiguator in parentheses (for example
/// `Aeven (11)`), so every tab is distinguishable.
pub fn document_titles(project: Option<&Project>, keys: &[DocKey]) -> Vec<String> {
    let mut titles: Vec<String> = keys
        .iter()
        .map(|key| document_title(project, key))
        .collect();
    let Some(project) = project else {
        return titles;
    };
    let mut map_counts: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for (key, title) in keys.iter().zip(titles.iter()) {
        if matches!(key, DocKey::Map(_)) {
            *map_counts.entry(title.clone()).or_default() += 1;
        }
    }
    let mut used: std::collections::BTreeMap<String, std::collections::BTreeSet<String>> =
        std::collections::BTreeMap::new();
    for (key, title) in keys.iter().zip(titles.iter_mut()) {
        let DocKey::Map(map_key) = key else {
            continue;
        };
        if map_counts.get(title).copied().unwrap_or(0) < 2 {
            continue;
        }
        let base = title.clone();
        let mut suffix = crate::display::map_disambiguator(project, map_key);
        let seen = used.entry(base.clone()).or_default();
        if !seen.insert(suffix.clone()) {
            suffix = map_key.as_str().to_owned();
            seen.insert(suffix.clone());
        }
        *title = format!("{base} ({suffix})");
    }
    titles
}

/// Encodes a document key as a compact tab-separated string for the per-project
/// workspace state in the user's settings file.
pub fn encode_document_key(key: &DocKey) -> String {
    match key {
        DocKey::Record { table, key } => format!("record\t{table}\t{key}"),
        DocKey::Map(key) => format!("map\t{key}"),
        DocKey::Quest(key) => format!("quest\t{key}"),
        DocKey::Gfx(file) => format!("gfx\t{file}"),
        DocKey::GfxSheet { file, id } => format!("gfxs\t{file}\t{id}"),
        DocKey::GfxPaint { file, id } => format!("gfxp\t{file}\t{id}"),
        DocKey::Text(file) => format!("text\t{file}"),
        DocKey::Formulas => "formulas".to_owned(),
        DocKey::ClientDrawing => "client-drawing".to_owned(),
        DocKey::Schema(table) => format!("schema\t{table}"),
        DocKey::GitDiff { path, from, to } => format!(
            "gitdiff\t{path}\t{}\t{}",
            from.as_deref().unwrap_or(""),
            to.as_deref().unwrap_or("")
        ),
        DocKey::GitHistory { path } => format!("githistory\t{}", path.as_deref().unwrap_or("")),
        DocKey::LossReport => "loss-report".to_owned(),
        DocKey::Compare { table, left, right } => {
            format!("compare\t{table}\t{left}\t{right}")
        }
        DocKey::GuiScreen(key) => format!("guiscreen\t{key}"),
        DocKey::GuiTheme => "guitheme".to_owned(),
        DocKey::GuiMessages => "guimessages".to_owned(),
        DocKey::GuiCompare { screen } => format!("guicompare\t{screen}"),
        DocKey::GuiTryIt(screen) => format!("guitryit\t{screen}"),
    }
}

/// Decodes a string written by [`encode_document_key`]. Unknown or malformed
/// entries return `None` and are skipped when reopening a workspace.
pub fn decode_document_key(text: &str) -> Option<DocKey> {
    let parts: Vec<&str> = text.split('\t').collect();
    match parts.first().copied()? {
        "record" if parts.len() == 3 => Some(DocKey::Record {
            table: parts[1].to_owned(),
            key: Key::new(parts[2]).ok()?,
        }),
        "map" if parts.len() == 2 => Some(DocKey::Map(Key::new(parts[1]).ok()?)),
        "quest" if parts.len() == 2 => Some(DocKey::Quest(Key::new(parts[1]).ok()?)),
        "gfx" if parts.len() == 2 => Some(DocKey::Gfx(parts[1].to_owned())),
        "gfxs" if parts.len() == 3 => Some(DocKey::GfxSheet {
            file: parts[1].to_owned(),
            id: parts[2].parse().ok()?,
        }),
        "gfxp" if parts.len() == 3 => Some(DocKey::GfxPaint {
            file: parts[1].to_owned(),
            id: parts[2].parse().ok()?,
        }),
        "text" if parts.len() == 2 => Some(DocKey::Text(parts[1].to_owned())),
        "formulas" if parts.len() == 1 => Some(DocKey::Formulas),
        "client-drawing" if parts.len() == 1 => Some(DocKey::ClientDrawing),
        "schema" if parts.len() == 2 => Some(DocKey::Schema(parts[1].to_owned())),
        "gitdiff" if parts.len() == 4 => Some(DocKey::GitDiff {
            path: parts[1].to_owned(),
            from: (!parts[2].is_empty()).then(|| parts[2].to_owned()),
            to: (!parts[3].is_empty()).then(|| parts[3].to_owned()),
        }),
        "githistory" if parts.len() == 2 => Some(DocKey::GitHistory {
            path: (!parts[1].is_empty()).then(|| parts[1].to_owned()),
        }),
        "loss-report" if parts.len() == 1 => Some(DocKey::LossReport),
        "compare" if parts.len() == 4 => Some(DocKey::Compare {
            table: parts[1].to_owned(),
            left: Key::new(parts[2]).ok()?,
            right: Key::new(parts[3]).ok()?,
        }),
        "guiscreen" if parts.len() == 2 => Some(DocKey::GuiScreen(parts[1].to_owned())),
        "guitheme" if parts.len() == 1 => Some(DocKey::GuiTheme),
        "guimessages" if parts.len() == 1 => Some(DocKey::GuiMessages),
        "guicompare" if parts.len() == 2 => Some(DocKey::GuiCompare {
            screen: parts[1].to_owned(),
        }),
        "guitryit" if parts.len() == 2 => Some(DocKey::GuiTryIt(parts[1].to_owned())),
        _ => None,
    }
}

/// Whether `key` still refers to something that exists in `project`, so a
/// restored workspace does not reopen tabs for deleted files or records.
pub fn document_key_available(project: &Project, key: &DocKey) -> bool {
    match key {
        DocKey::Record { table, key } => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
        DocKey::Map(key) => project.map_documents.contains_key(key),
        DocKey::Quest(key) => project.quests.contains_key(key),
        DocKey::Gfx(file) => project.graphics.files.contains_key(file),
        DocKey::Text(file) => {
            if file.starts_with("strings/") && file.ends_with(".toml") {
                crate::strings_doc::string_document_available(project, file)
            } else {
                project.client_files.contains_key(file)
            }
        }
        DocKey::GfxSheet { file, .. } => project.graphics.files.contains_key(file),
        DocKey::GfxPaint { file, .. } => project.graphics.files.contains_key(file),
        DocKey::Formulas => true,
        DocKey::ClientDrawing => true,
        DocKey::Schema(table) => project.schemas.contains_key(table),
        DocKey::GitDiff { .. } | DocKey::GitHistory { .. } | DocKey::LossReport => false,
        DocKey::Compare { table, left, right } => {
            if table == "maps" {
                project.map_documents.contains_key(left)
                    && project.map_documents.contains_key(right)
            } else {
                let exists = |key: &Key| {
                    project
                        .tables
                        .get(table)
                        .is_some_and(|records| records.contains_key(key))
                };
                exists(left) && exists(right)
            }
        }
        DocKey::GuiScreen(key) => project.gui_data().screens.contains_key(key),
        DocKey::GuiTheme | DocKey::GuiMessages => true,
        DocKey::GuiCompare { screen } => project.gui_data().screens.contains_key(screen),
        DocKey::GuiTryIt(screen) => project.gui_data().screens.contains_key(screen),
    }
}

/// The tab title for a client data document key with the project's schema.
pub fn client_document_title_in(project: Option<&Project>, file: &str) -> String {
    crate::display::client_file_title_in(project, file)
}

/// The document key for a project-root-relative client file path.
pub fn client_document_key(path: &str) -> Option<String> {
    if let Some(rest) = path.strip_prefix("client/")
        && (rest.starts_with("strings/") || rest.starts_with("help/"))
    {
        return Some(rest.to_owned());
    }
    None
}

/// The text shown by an A1 placeholder document.
pub fn placeholder_text(project: Option<&Project>, key: &DocKey, title: &str) -> String {
    match key {
        DocKey::Record { table, key } => {
            format!("{table}/{key}\n{title}\n\nThe record editor arrives in a later milestone.")
        }
        DocKey::Map(key) => {
            let map_name = project
                .and_then(|project| {
                    let map = project.map_documents.get(key)?;
                    let schema = project.map_schema()?;
                    Some(eostudio_core::map_model::map_name(map, schema).to_owned())
                })
                .unwrap_or_default();
            format!("maps/{key}\n{map_name}\n\nThe map view arrives in a later milestone.")
        }
        DocKey::Quest(key) => format!("quests/{key}"),
        DocKey::Gfx(file) => {
            let name = project
                .map(|project| project.gfx_display_name(file))
                .unwrap_or_else(|| file.clone());
            format!("gfx/{file}\n{name}\n\nGraphics browsing arrives in a later milestone.")
        }
        DocKey::GfxSheet { file, id } => format!(
            "gfx/{file}\n{}",
            crate::display::gfx_sheet_title(project, file, *id)
        ),
        DocKey::GfxPaint { file, id } => format!(
            "gfx/{file}\n{}",
            crate::display::gfx_paint_title(project, file, *id)
        ),
        DocKey::Text(file) => format!("{file}\n\nClient text."),
        DocKey::Formulas => "Formulas\n\nProject formulas.".to_owned(),
        DocKey::ClientDrawing => "Client Drawing\n\nProject client drawing values.".to_owned(),
        DocKey::Schema(table) => format!("schema/{table}.toml\n\nSchema editor."),
        DocKey::GitDiff { path, .. } => format!("{path}\n\nSemantic diff."),
        DocKey::GitHistory { path } => match path {
            Some(path) => format!("{path}\n\nHistory."),
            None => "Repository history.".to_owned(),
        },
        DocKey::LossReport => "Report".to_owned(),
        DocKey::Compare { .. } => "Compare".to_owned(),
        DocKey::GuiScreen(key) => format!("gui/screens/{key}.toml"),
        DocKey::GuiTheme => "gui/theme.toml".to_owned(),
        DocKey::GuiMessages => "gui/messages.toml".to_owned(),
        DocKey::GuiCompare { screen } => format!("gui/screens/{screen}.toml"),
        DocKey::GuiTryIt(screen) => format!("Try It: {screen}"),
    }
}
