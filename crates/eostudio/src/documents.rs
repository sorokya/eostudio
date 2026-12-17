//! Document registry types (A1 placeholders; A4 fills in the record editor).

use bevel::{DockPanel, Handle, Memo};
use eostudio_core::edit::{SavePoint, UndoStack};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;

use crate::editor::record::RecordEditor;
use crate::formula_doc::FormulaDoc;
use crate::gfx_doc::GfxDocument;
use crate::map_doc::MapDocument;
use crate::msg::Msg;
use crate::schema_doc::SchemaDoc;
use crate::sim_doc::SimDoc;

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
    /// A client data document: an EDF string table (`strings/*.toml`) or an
    /// EHF help page (`help/*.txt`).
    Text(String),
    Formulas,
    Simulator,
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
}

impl DocKey {
    /// The stable dock panel id for the document.
    pub fn panel_id(&self) -> String {
        match self {
            Self::Record { table, key } => format!("record:{table}:{key}"),
            Self::Map(key) => format!("map:{key}"),
            Self::Quest(key) => format!("quest:{key}"),
            Self::Gfx(file) => format!("gfx:{file}"),
            Self::Text(file) => format!("text:{file}"),
            Self::Formulas => "formulas".to_owned(),
            Self::Simulator => "simulator".to_owned(),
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
        }
    }
}

/// One open (or closed-but-cached) document tab.
#[derive(Debug)]
pub struct Document {
    pub key: DocKey,
    pub panel: Handle<DockPanel>,
    pub open: bool,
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
    /// The widgets and simulator state for the Formulas document.
    pub formula: Option<FormulaDoc>,
    /// The standalone Combat Simulator document.
    pub sim_doc: Option<SimDoc>,
    /// The state of a graphics library document.
    pub gfx: Option<GfxDocument>,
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
            dirty: false,
            undo,
            save_point,
            save_cursor: 0,
            editor,
            map,
            formula,
            sim_doc: None,
            gfx: None,
            text: None,
            strings: None,
            help: None,
            schema_doc: None,
            quest: None,
            git: None,
            loss: None,
        }
    }
}

/// Resolves the tab title for a document from the open project, falling back to its key.
pub fn document_title(project: Option<&Project>, key: &DocKey) -> String {
    match key {
        DocKey::Record { table, key } => project
            .map(|project| eostudio_core::edit::record_display_name(project, table, key))
            .unwrap_or_else(|| eostudio_core::keys::plain_record_name(table, key)),
        DocKey::Map(key) => project
            .and_then(|project| {
                let map = project.map_documents.get(key)?;
                let schema = project.map_schema()?;
                Some(eostudio_core::map_model::map_display_name(key, map, schema))
            })
            .unwrap_or_else(|| eostudio_core::keys::plain_map_name(key)),
        DocKey::Quest(key) => project
            .map(|project| crate::tooltips::quest_display_name(project, key))
            .unwrap_or_else(|| key.to_string()),
        DocKey::Gfx(file) => project
            .map(|project| project.gfx_display_name(file))
            .unwrap_or_else(|| file.clone()),
        DocKey::Text(file) => client_document_title(file),
        DocKey::Formulas => "Formulas".to_owned(),
        DocKey::Simulator => "Combat Simulator".to_owned(),
        DocKey::Schema(table) => format!("Schema: {table}"),
        DocKey::GitDiff { path, .. } => format!(
            "Diff: {}",
            crate::git_diff_doc::path_display_name(project, path)
        ),
        DocKey::GitHistory { path: Some(path) } => format!(
            "History: {}",
            crate::git_diff_doc::path_display_name(project, path)
        ),
        DocKey::GitHistory { path: None } => "History".to_owned(),
        DocKey::LossReport => "Loss report".to_owned(),
    }
}

/// Encodes a document key as a compact tab-separated string for the per-project
/// workspace state in the user's settings file.
pub fn encode_document_key(key: &DocKey) -> String {
    match key {
        DocKey::Record { table, key } => format!("record\t{table}\t{key}"),
        DocKey::Map(key) => format!("map\t{key}"),
        DocKey::Quest(key) => format!("quest\t{key}"),
        DocKey::Gfx(file) => format!("gfx\t{file}"),
        DocKey::Text(file) => format!("text\t{file}"),
        DocKey::Formulas => "formulas".to_owned(),
        DocKey::Simulator => "simulator".to_owned(),
        DocKey::Schema(table) => format!("schema\t{table}"),
        DocKey::GitDiff { path, from, to } => format!(
            "gitdiff\t{path}\t{}\t{}",
            from.as_deref().unwrap_or(""),
            to.as_deref().unwrap_or("")
        ),
        DocKey::GitHistory { path } => format!("githistory\t{}", path.as_deref().unwrap_or("")),
        DocKey::LossReport => "loss-report".to_owned(),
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
        "text" if parts.len() == 2 => Some(DocKey::Text(parts[1].to_owned())),
        "formulas" if parts.len() == 1 => Some(DocKey::Formulas),
        "simulator" if parts.len() == 1 => Some(DocKey::Simulator),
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
        DocKey::Text(file) => project.client_files.contains_key(file),
        DocKey::Formulas | DocKey::Simulator => true,
        DocKey::Schema(table) => project.schemas.contains_key(table),
        DocKey::GitDiff { .. } | DocKey::GitHistory { .. } | DocKey::LossReport => false,
    }
}

/// The tab title for a client data document key.
pub fn client_document_title(file: &str) -> String {
    if let Some(rest) = file.strip_prefix("strings/")
        && let Some(stem) = rest.strip_suffix(".toml")
    {
        return match crate::strings_doc::edf_display_name(stem) {
            Some(name) => name.to_owned(),
            None => humanize_name(stem),
        };
    }
    if let Some(rest) = file.strip_prefix("help/")
        && let Some(stem) = rest.strip_suffix(".txt")
    {
        return format!("Help: {}", humanize_name(stem));
    }
    file.to_owned()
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

/// Humanise a file stem for display (`getting_started` -> `Getting started`).
fn humanize_name(text: &str) -> String {
    let words = text.replace(['_', '-'], " ");
    let trimmed = words.trim();
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().collect::<String>();
            out.push_str(chars.as_str());
            out
        }
        None => text.to_owned(),
    }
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
        DocKey::Text(file) => format!("{file}\n\nClient text."),
        DocKey::Formulas => "Formulas\n\nProject formulas.".to_owned(),
        DocKey::Simulator => {
            "Combat Simulator\n\nPick an attacker and defender to simulate combat.".to_owned()
        }
        DocKey::Schema(table) => format!("schema/{table}.toml\n\nSchema editor."),
        DocKey::GitDiff { path, .. } => format!("{path}\n\nSemantic diff."),
        DocKey::GitHistory { path } => match path {
            Some(path) => format!("{path}\n\nHistory."),
            None => "Repository history.".to_owned(),
        },
        DocKey::LossReport => "Loss report".to_owned(),
    }
}
