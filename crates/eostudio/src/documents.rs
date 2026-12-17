//! Document registry types (A1 placeholders; A4 fills in the record editor).

use bevel::{DockPanel, Handle, Memo};
use eostudio_core::edit::{SavePoint, UndoStack};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::Value;
use eostudio_core::schema::Role;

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
    /// A client data document: an EDF string table (`strings/*.toml`), an EHF
    /// help page (`help/*.txt`) or a passthrough client file
    /// (`passthrough/client/...`, editable when it is text).
    Text(String),
    Formulas,
    Simulator,
    Schema(String),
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
    /// The memo of a client text document (EHF source, plain passthrough text
    /// or a read-only binary summary).
    pub text: Option<Handle<Memo<Msg>>>,
    /// The state of an EDF string table document.
    pub strings: Option<crate::strings_doc::StringsDoc>,
    /// The state of an EHF help page document.
    pub help: Option<crate::help_doc::HelpDoc>,
    /// The state of an editable passthrough client text document.
    pub client_text: Option<crate::help_doc::ClientTextDoc>,
    /// The state of a schema editor document.
    pub schema_doc: Option<SchemaDoc>,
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
            client_text: None,
            schema_doc: None,
        }
    }
}

/// Resolves the tab title for a document from the open project, falling back to its key.
pub fn document_title(project: Option<&Project>, key: &DocKey) -> String {
    match key {
        DocKey::Record { table, key } => project
            .and_then(|project| record_name(project, table, key))
            .unwrap_or_else(|| key.to_string()),
        DocKey::Map(key) => project
            .and_then(|project| project.maps.get(key))
            .map(|map| map.header.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| key.to_string()),
        DocKey::Quest(key) => key.to_string(),
        DocKey::Gfx(file) => project
            .map(|project| project.gfx_display_name(file))
            .unwrap_or_else(|| file.clone()),
        DocKey::Text(file) => client_document_title(file),
        DocKey::Formulas => "Formulas".to_owned(),
        DocKey::Simulator => "Combat Simulator".to_owned(),
        DocKey::Schema(table) => format!("Schema: {table}"),
    }
}

/// The tab title for a client data document key.
pub fn client_document_title(file: &str) -> String {
    if let Some(rest) = file.strip_prefix("strings/")
        && let Some(stem) = rest.strip_suffix(".toml")
    {
        return match crate::strings_doc::edf_display_name(stem) {
            Some(name) => format!("{name} ({stem})"),
            None => stem.to_owned(),
        };
    }
    if let Some(rest) = file.strip_prefix("help/")
        && let Some(stem) = rest.strip_suffix(".txt")
    {
        return format!("Help: {stem}");
    }
    if let Some(rest) = file.strip_prefix("passthrough/client/") {
        return rest.to_owned();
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
    if path.starts_with("passthrough/") {
        return Some(path.to_owned());
    }
    None
}

fn record_name(project: &Project, table: &str, key: &Key) -> Option<String> {
    let schema = project.schema(table)?;
    let record = project.tables.get(table)?.get(key)?;
    let field = schema.fields.iter().find(|field| field.role(&Role::Name))?;
    match record.get(&field.name) {
        Some(Value::Str(name)) if !name.is_empty() => Some(name.clone()),
        _ => None,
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
                .and_then(|project| project.maps.get(key))
                .map(|map| map.header.name.as_str())
                .unwrap_or("");
            format!("maps/{key}\n{map_name}\n\nThe map view arrives in a later milestone.")
        }
        DocKey::Quest(key) => {
            format!("quests/{key}\n\nQuest editing arrives in a later milestone.")
        }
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
    }
}
