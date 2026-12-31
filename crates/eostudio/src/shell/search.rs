//! One project-wide search picker shared by Ctrl+P (commands first) and
//! Ctrl+, (records and maps first). It indexes every record table, maps,
//! quests, graphics libraries and entries, client string documents, help
//! pages, formulas, schemas and settings pages, plus the live command
//! registry from `shell::commands`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Instant;

use bevel::{Handle, Image, PickList, PickRow, Point, Ui, WidgetId};
use eostudio::table_icons::{table_icon, table_icon_in};
use eostudio::thumbs::{ThumbKey, record_icon};
use eostudio_core::gfx_lib;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;

use crate::app::App;
use crate::art::icons::Icon;
use crate::documents::{DocKey, encode_document_key};
use crate::msg::{Msg, SearchMsg};
use crate::shell::commands::{self, CommandAction};

const PICK_WIDTH: i32 = 600;
const PICK_ROWS: usize = 12;
const MAX_ICON_REQUESTS: usize = 80;
const RECENT_LIMIT: usize = 14;
const BEST_MATCH_LIMIT: usize = 5;

/// Which mode opened the picker. Ctrl+P opens with commands and everything;
/// Ctrl+, opens with records and maps first. Both search the same index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Palette,
    Navigate,
}

/// A settings page (Options dialog section) offered by the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    Options,
    ProjectsFolder,
    ImportFolder,
    ExportFolder,
    RecentProjects,
    Layout,
}

impl SettingsPage {
    fn label(self) -> &'static str {
        match self {
            Self::Options => "Options",
            Self::ProjectsFolder => "Projects Folder",
            Self::ImportFolder => "Import Folder",
            Self::ExportFolder => "Export Folder",
            Self::RecentProjects => "Recent Projects",
            Self::Layout => "Layout",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Options => "options",
            Self::ProjectsFolder => "projects_folder",
            Self::ImportFolder => "import_folder",
            Self::ExportFolder => "export_folder",
            Self::RecentProjects => "recent_projects",
            Self::Layout => "layout",
        }
    }

    fn search_terms(self) -> &'static str {
        match self {
            Self::Options => "options settings preferences",
            Self::ProjectsFolder => "default folders projects folder",
            Self::ImportFolder => "default folders import folder",
            Self::ExportFolder => "default folders export folder",
            Self::RecentProjects => "recent projects clear",
            Self::Layout => "layout reset workspace docks",
        }
    }
}

/// The action run when a search row is picked.
#[derive(Debug, Clone)]
pub enum SearchAction {
    Open(DocKey),
    Formula { row: usize },
    Command(CommandAction),
    Settings(SettingsPage),
    GuiPart { screen: String, part: String },
}

/// The visible group heading a search entry belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SearchGroup {
    BestMatches,
    Commands,
    Table(String),
    Maps,
    Quests,
    GraphicsLibraries,
    GraphicsEntries,
    Interface,
    InterfaceParts,
    ClientStrings,
    HelpPages,
    Formulas,
    Schemas,
    Settings,
}

impl SearchGroup {
    pub fn title(&self) -> String {
        match self {
            Self::BestMatches => "Best Matches".to_owned(),
            Self::Commands => "Commands".to_owned(),
            Self::Table(table) => crate::display::table_title(table),
            Self::Maps => "Maps".to_owned(),
            Self::Quests => "Quests".to_owned(),
            Self::GraphicsLibraries => "Graphics Libraries".to_owned(),
            Self::GraphicsEntries => "Graphics Entries".to_owned(),
            Self::Interface => "Interface".to_owned(),
            Self::InterfaceParts => "Interface Parts".to_owned(),
            Self::ClientStrings => "Client Strings".to_owned(),
            Self::HelpPages => "Help Pages".to_owned(),
            Self::Formulas => "Formulas".to_owned(),
            Self::Schemas => "Schemas".to_owned(),
            Self::Settings => "Settings".to_owned(),
        }
    }
}

/// One searchable entry in the unified picker.
#[derive(Debug, Clone)]
pub struct SearchEntry {
    pub action: SearchAction,
    #[allow(dead_code)] // inspected by picker tests
    pub doc: Option<DocKey>,
    /// Stable identity used for recent items across rebuilds.
    pub identity: String,
    pub text: String,
    /// Right-hand grey column: kind label, shortcut for commands, or the
    /// disambiguator for duplicate display names.
    pub detail: String,
    pub kind: String,
    pub group: SearchGroup,
    #[allow(dead_code)] // inspected by picker tests
    pub key: Option<String>,
    pub thumb: Option<ThumbKey>,
    pub fallback: Option<Image>,
    pub lower_name: String,
    pub lower_key: String,
    pub lower_terms: String,
    pub id: Option<u32>,
    pub id_digits: String,
}

/// One rendered picker row: a non-selectable group heading or an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchRow {
    Heading(String),
    Entry(usize),
}

/// App-side state of the unified search picker.
pub struct SearchState {
    pub pick: Handle<PickList<Msg>>,
    /// Project/settings entries cached until the project revision changes.
    pub project_entries: Vec<SearchEntry>,
    /// Display titles of the project's tables for picker group headings.
    table_titles: BTreeMap<String, String>,
    /// All entries offered by the currently open picker (project + commands).
    pub entries: Vec<SearchEntry>,
    index_key: Option<(Option<u64>, bool)>,
    /// Indices into `entries`, in ranked display order (without headings).
    pub shown: Vec<usize>,
    /// Rendered rows including section headings.
    pub rows: Vec<SearchRow>,
    pub filter: String,
    pub mode: SearchMode,
    pub pending_thumbs: Vec<ThumbKey>,
    pub open: bool,
    previous_focus: Option<WidgetId>,
    pub recent: Vec<String>,
    pub last_filter_us: u128,
    pub last_open_us: u128,
}

impl SearchState {
    /// The entry index for a rendered picker row, or `None` for a heading.
    #[cfg(test)]
    pub fn entry_at_row(&self, row: usize) -> Option<usize> {
        match self.rows.get(row)? {
            SearchRow::Entry(index) => Some(*index),
            SearchRow::Heading(_) => None,
        }
    }

    pub fn new(pick: Handle<PickList<Msg>>) -> Self {
        Self {
            pick,
            project_entries: Vec::new(),
            table_titles: BTreeMap::new(),
            entries: Vec::new(),
            index_key: None,
            shown: Vec::new(),
            rows: Vec::new(),
            filter: String::new(),
            mode: SearchMode::Palette,
            pending_thumbs: Vec::new(),
            open: false,
            previous_focus: None,
            recent: Vec::new(),
            last_filter_us: 0,
            last_open_us: 0,
        }
    }
}

/// Builds the one `PickList` controller added to the main form.
pub fn build_pick_list() -> PickList<Msg> {
    PickList::new()
        .with_accessible_name("Search")
        .with_placeholder("Search the project")
        .with_empty_text("No matches")
        .width(PICK_WIDTH)
        .visible_rows(PICK_ROWS)
        .image_size(16)
        .on_filter(|text| Msg::Search(SearchMsg::Filter(text)))
        .on_pick(|index| Msg::Search(SearchMsg::Pick(index)))
        .on_cancel(Msg::Search(SearchMsg::Cancel))
}

#[allow(clippy::too_many_arguments)]
fn entry(
    action: SearchAction,
    doc: Option<DocKey>,
    identity: String,
    text: String,
    kind: &str,
    group: SearchGroup,
    key: Option<String>,
    thumb: Option<ThumbKey>,
    fallback: Option<Image>,
    id: Option<u32>,
    terms: &str,
) -> SearchEntry {
    let lower_name = text.to_lowercase();
    let lower_key = key.as_deref().unwrap_or("").to_lowercase();
    let lower_terms = terms.to_lowercase();
    SearchEntry {
        action,
        doc,
        identity,
        text,
        detail: kind.to_owned(),
        kind: kind.to_owned(),
        group,
        key,
        thumb,
        fallback,
        lower_name,
        lower_key,
        lower_terms,
        id,
        id_digits: id.map(|value| value.to_string()).unwrap_or_default(),
    }
}

/// Older names the search still answers to, so "spell effect" finds the renamed Effects
/// library (`gfx024`) and its entries and commands.
fn gfx_search_keywords(file: &str) -> &'static str {
    match file {
        "gfx024" => "spell effect spell effects",
        _ => "",
    }
}

fn command_entries(app: &App, ui: &Ui<Msg>) -> Vec<SearchEntry> {
    let project = app.open.as_ref().map(|open| open.project.as_ref());
    let documents: Vec<(DocKey, String)> = app
        .documents
        .iter()
        .filter(|document| document.open)
        .map(|document| {
            (
                document.key.clone(),
                crate::documents::document_title(project, &document.key),
            )
        })
        .collect();
    let availability = app.command_availability(ui);
    let specs = commands::palette_specs(
        project,
        &documents,
        &app.settings.recent_projects,
        &availability,
    );
    specs
        .into_iter()
        .filter(|spec| spec.enabled)
        .map(|spec| {
            let label = spec.palette_label();
            let identity = format!("command:{label}");
            let detail = spec
                .shortcut
                .map(|shortcut| shortcut.to_string())
                .unwrap_or_else(|| "Command".to_owned());
            let fallback = spec
                .icon
                .and_then(|index| Icon::ALL.get(index).copied())
                .map(crate::art::icons::image);
            let mut search_terms = commands::plain_caption(&spec.caption).to_lowercase();
            search_terms.push(' ');
            search_terms.push_str(&label.to_lowercase());
            if let commands::CommandAction::Menu(crate::msg::MenuMsg::OpenDocument(DocKey::Gfx(
                file,
            ))) = &spec.action
            {
                let keywords = gfx_search_keywords(file);
                if !keywords.is_empty() {
                    search_terms.push(' ');
                    search_terms.push_str(keywords);
                }
            }
            SearchEntry {
                action: SearchAction::Command(spec.action.clone()),
                doc: None,
                identity,
                text: label.clone(),
                detail,
                kind: "Command".to_owned(),
                group: SearchGroup::Commands,
                key: spec.shortcut.map(|shortcut| shortcut.to_string()),
                thumb: None,
                fallback,
                lower_name: label.to_lowercase(),
                lower_key: spec
                    .shortcut
                    .map(|s| s.to_string().to_lowercase())
                    .unwrap_or_default(),
                lower_terms: search_terms,
                id: None,
                id_digits: String::new(),
            }
        })
        .collect()
}

fn settings_entries() -> Vec<SearchEntry> {
    let fallback = Some(crate::art::icons::image(Icon::Options));
    [
        SettingsPage::Options,
        SettingsPage::ProjectsFolder,
        SettingsPage::ImportFolder,
        SettingsPage::ExportFolder,
        SettingsPage::RecentProjects,
        SettingsPage::Layout,
    ]
    .into_iter()
    .map(|page| {
        entry(
            SearchAction::Settings(page),
            None,
            format!("settings:{}", page.key()),
            page.label().to_owned(),
            "Settings page",
            SearchGroup::Settings,
            Some(page.key().to_owned()),
            None,
            fallback.clone(),
            None,
            page.search_terms(),
        )
    })
    .collect()
}

fn table_order() -> Vec<&'static str> {
    vec![
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "inns",
        "skill_masters",
    ]
}

fn table_sort_rank(table: &str) -> usize {
    table_order()
        .iter()
        .position(|candidate| *candidate == table)
        .unwrap_or(usize::MAX - 1)
}

fn build_base_entries(project: Option<&Project>) -> Vec<SearchEntry> {
    let mut entries = Vec::new();
    let Some(project) = project else {
        entries.extend(settings_entries());
        return entries;
    };

    let mut tables: Vec<String> = table_order()
        .into_iter()
        .filter(|table| project.tables.contains_key(*table))
        .map(str::to_owned)
        .collect();
    let mut extra_tables: Vec<String> = project
        .tables
        .keys()
        .filter(|table| !table_order().contains(&table.as_str()))
        .cloned()
        .collect();
    extra_tables.sort();
    tables.extend(extra_tables);

    for table in &tables {
        let Some(records) = project.tables.get(table) else {
            continue;
        };
        let lock = project.lock.table(table);
        let mut keys: Vec<&Key> = records.keys().collect();
        keys.sort_by(|left, right| {
            let left_id = lock.and_then(|lock| lock.id_of(left)).unwrap_or(u32::MAX);
            let right_id = lock.and_then(|lock| lock.id_of(right)).unwrap_or(u32::MAX);
            left_id.cmp(&right_id).then_with(|| left.cmp(right))
        });
        let fallback = Some(table_icon_in(Some(project), table));
        let kind = crate::display::table_singular_title_in(Some(project), table);
        for key in keys {
            let record = &records[key];
            let id = lock.and_then(|lock| lock.id_of(key));
            let text = crate::display::record_name(project, table, key);
            let thumb = record_icon(project, table, record).filter(|thumb| {
                project
                    .graphics
                    .files
                    .get(&thumb.gfx_file)
                    .is_some_and(|gfx| gfx.bitmaps.contains_key(&thumb.resource_id))
            });
            let doc = DocKey::Record {
                table: table.clone(),
                key: key.clone(),
            };
            entries.push(entry(
                SearchAction::Open(doc.clone()),
                Some(doc),
                format!(
                    "doc:{}",
                    encode_document_key(&DocKey::Record {
                        table: table.clone(),
                        key: key.clone()
                    })
                ),
                text,
                &kind,
                SearchGroup::Table(table.clone()),
                Some(key.as_str().to_owned()),
                thumb,
                fallback.clone(),
                id,
                key.as_str(),
            ));
        }
    }

    // Maps.
    let lock = project.lock.table("maps");
    let mut map_keys: Vec<&Key> = project.map_documents.keys().collect();
    map_keys.sort_by(|left, right| {
        let left_id = lock.and_then(|lock| lock.id_of(left)).unwrap_or(u32::MAX);
        let right_id = lock.and_then(|lock| lock.id_of(right)).unwrap_or(u32::MAX);
        left_id.cmp(&right_id).then_with(|| left.cmp(right))
    });
    let map_fallback = Some(table_icon("maps"));
    for key in map_keys {
        let id = lock.and_then(|lock| lock.id_of(key));
        let text = crate::display::map_name(project, key);
        let doc = DocKey::Map(key.clone());
        entries.push(entry(
            SearchAction::Open(doc.clone()),
            Some(doc.clone()),
            format!("doc:{}", encode_document_key(&doc)),
            text,
            "Map",
            SearchGroup::Maps,
            Some(key.as_str().to_owned()),
            None,
            map_fallback.clone(),
            id,
            key.as_str(),
        ));
    }

    // Quests.
    let lock = project.lock.table("quests");
    let mut quest_keys: Vec<&Key> = project.quests.keys().collect();
    quest_keys.sort_by(|left, right| {
        let left_id = lock.and_then(|lock| lock.id_of(left)).unwrap_or(u32::MAX);
        let right_id = lock.and_then(|lock| lock.id_of(right)).unwrap_or(u32::MAX);
        left_id.cmp(&right_id).then_with(|| left.cmp(right))
    });
    let quest_fallback = Some(table_icon("quests"));
    for key in quest_keys {
        let id = lock.and_then(|lock| lock.id_of(key));
        let text = crate::display::quest_name(project, key);
        let doc = DocKey::Quest(key.clone());
        entries.push(entry(
            SearchAction::Open(doc.clone()),
            Some(doc.clone()),
            format!("doc:{}", encode_document_key(&doc)),
            text,
            "Quest",
            SearchGroup::Quests,
            Some(key.as_str().to_owned()),
            None,
            quest_fallback.clone(),
            id,
            key.as_str(),
        ));
    }

    // Graphics libraries and their entries.
    let graphics_fallback = Some(table_icon("graphics"));
    let mut gfx_files: Vec<&String> = project.graphics.files.keys().collect();
    gfx_files.sort();
    for file in gfx_files.iter().copied() {
        let name = project.gfx_display_name(file);
        let doc = DocKey::Gfx(file.to_owned());
        entries.push(entry(
            SearchAction::Open(doc.clone()),
            Some(doc.clone()),
            format!("doc:{}", encode_document_key(&doc)),
            name,
            "Graphics library",
            SearchGroup::GraphicsLibraries,
            Some(file.to_owned()),
            None,
            graphics_fallback.clone(),
            gfx_lib::library_number(file),
            &format!("{file} {}", gfx_search_keywords(file)),
        ));
    }
    for file in gfx_files.iter().copied() {
        let ids = project.gfx_ids(file);
        let library_name = project.gfx_display_name(file);
        for item in gfx_lib::group_entries(file, &ids) {
            let text = crate::display::gfx_entry_caption(file, item.id);
            let doc = DocKey::GfxSheet {
                file: file.to_owned(),
                id: item.id,
            };
            let key = format!("{}:{}", file, item.id);
            entries.push(entry(
                SearchAction::Open(doc.clone()),
                Some(doc.clone()),
                format!("doc:{}", encode_document_key(&doc)),
                text,
                "Graphics entry",
                SearchGroup::GraphicsEntries,
                Some(key.clone()),
                None,
                graphics_fallback.clone(),
                Some(item.id),
                &format!(
                    "{file} {library_name} #{} {}",
                    item.id,
                    gfx_search_keywords(file)
                ),
            ));
        }
    }

    // Client string documents.
    let mut string_docs: BTreeSet<String> = BTreeSet::new();
    let string_schema = &project.string_schema;
    for group in &string_schema.groups {
        if let Some(first) = group.columns.first() {
            string_docs.insert(format!("strings/{}.toml", first.file));
        }
    }
    for table in &string_schema.tables {
        if string_schema.group_for_file(&table.file).is_none() {
            string_docs.insert(format!("strings/{}.toml", table.file));
        }
    }
    for relative in project.client_files.keys() {
        if relative.starts_with("strings/") && relative.ends_with(".toml") {
            if let Some(canonical) =
                crate::strings_doc::canonical_string_document(project, relative)
            {
                string_docs.insert(canonical);
            } else {
                string_docs.insert(relative.clone());
            }
        }
    }
    let string_fallback = Some(table_icon("strings"));
    for file in string_docs {
        if !crate::strings_doc::string_document_available(project, &file) {
            continue;
        }
        let text = crate::display::client_file_title_in(Some(project), &file);
        let doc = DocKey::Text(file.clone());
        entries.push(entry(
            SearchAction::Open(doc.clone()),
            Some(doc.clone()),
            format!("doc:{}", encode_document_key(&doc)),
            text,
            "String table",
            SearchGroup::ClientStrings,
            Some(file.clone()),
            None,
            string_fallback.clone(),
            None,
            &file,
        ));
    }

    // Help pages.
    let help_fallback = Some(table_icon("help"));
    let mut help_files: Vec<&String> = project
        .client_files
        .keys()
        .filter(|file| file.starts_with("help/") && file.ends_with(".txt"))
        .collect();
    help_files.sort();
    for file in help_files {
        let text = crate::display::client_file_title_in(Some(project), file);
        let doc = DocKey::Text(file.clone());
        entries.push(entry(
            SearchAction::Open(doc.clone()),
            Some(doc.clone()),
            format!("doc:{}", encode_document_key(&doc)),
            text,
            "Help page",
            SearchGroup::HelpPages,
            Some(file.clone()),
            None,
            help_fallback.clone(),
            None,
            file,
        ));
    }

    // Formulas document and individual formulas.
    let formula_fallback = Some(table_icon("formulas"));
    let formula_doc = DocKey::Formulas;
    entries.push(entry(
        SearchAction::Open(formula_doc.clone()),
        Some(formula_doc.clone()),
        format!("doc:{}", encode_document_key(&formula_doc)),
        "Formulas".to_owned(),
        "Formula",
        SearchGroup::Formulas,
        Some("formulas".to_owned()),
        None,
        formula_fallback.clone(),
        None,
        "formulas formulas.toml",
    ));
    for (row, (field, _)) in project.formulas.items().into_iter().enumerate() {
        let label = crate::display::formula_label(&field);
        let raw = field.to_string();
        entries.push(entry(
            SearchAction::Formula { row },
            Some(DocKey::Formulas),
            format!("formula:{raw}"),
            label,
            "Formula",
            SearchGroup::Formulas,
            Some(raw.clone()),
            None,
            formula_fallback.clone(),
            None,
            &raw,
        ));
    }

    // Schemas.
    let schema_fallback = Some(table_icon("schemas"));
    let mut schema_keys: Vec<&String> = project.schemas.keys().collect();
    schema_keys.sort();
    for table in schema_keys {
        let title = format!(
            "{} schema",
            crate::display::table_title_in(Some(project), table)
        );
        let doc = DocKey::Schema(table.clone());
        entries.push(entry(
            SearchAction::Open(doc.clone()),
            Some(doc.clone()),
            format!("doc:{}", encode_document_key(&doc)),
            title,
            "Schema",
            SearchGroup::Schemas,
            Some(table.clone()),
            None,
            schema_fallback.clone(),
            None,
            &format!("{table} schema"),
        ));
    }

    // Interface screens, parts and their documents.
    let gui = project.gui_data();
    let interface_fallback = Some(table_icon("graphics"));
    for (key, screen) in &gui.screens {
        let doc = DocKey::GuiScreen(key.clone());
        entries.push(entry(
            SearchAction::Open(doc.clone()),
            Some(doc.clone()),
            format!("doc:{}", encode_document_key(&doc)),
            screen.name.clone(),
            "Interface screen",
            SearchGroup::Interface,
            Some(key.clone()),
            None,
            interface_fallback.clone(),
            None,
            &format!("{key} interface screen gui"),
        ));
        for element in &screen.elements {
            let name = if element.name.trim().is_empty() {
                crate::display::humanize_slug(&element.id)
            } else {
                element.name.clone()
            };
            entries.push(entry(
                SearchAction::GuiPart {
                    screen: key.clone(),
                    part: element.id.clone(),
                },
                Some(doc.clone()),
                format!("gui-part:{key}:{}", element.id),
                name.clone(),
                "Interface part",
                SearchGroup::InterfaceParts,
                Some(format!("{key}:{}", element.id)),
                None,
                interface_fallback.clone(),
                None,
                &format!("{key} {} {name}", element.id),
            ));
        }
    }
    let theme_doc = DocKey::GuiTheme;
    entries.push(entry(
        SearchAction::Open(theme_doc.clone()),
        Some(theme_doc.clone()),
        format!("doc:{}", encode_document_key(&theme_doc)),
        "Colors and Text Styles".to_owned(),
        "Interface theme",
        SearchGroup::Interface,
        Some("theme".to_owned()),
        None,
        interface_fallback.clone(),
        None,
        "colors text styles theme interface",
    ));
    let messages_doc = DocKey::GuiMessages;
    entries.push(entry(
        SearchAction::Open(messages_doc.clone()),
        Some(messages_doc.clone()),
        format!("doc:{}", encode_document_key(&messages_doc)),
        "Messages".to_owned(),
        "Interface messages",
        SearchGroup::Interface,
        Some("messages".to_owned()),
        None,
        interface_fallback.clone(),
        None,
        "messages status bar interface",
    ));
    entries.extend(settings_entries());

    // Duplicate display names in one group show what differs in words from the
    // schema, or a plain position when nothing else distinguishes them.
    let mut groups: HashMap<(SearchGroup, String), Vec<usize>> = HashMap::new();
    for (index, item) in entries.iter().enumerate() {
        groups
            .entry((item.group.clone(), item.lower_name.clone()))
            .or_default()
            .push(index);
    }
    for indices in groups.into_values() {
        if indices.len() < 2 {
            continue;
        }
        let items: Vec<crate::display::DuplicateItem> = indices
            .iter()
            .map(|&index| match &entries[index].doc {
                Some(DocKey::Record { table, key }) => crate::display::DuplicateItem::Record {
                    table: table.clone(),
                    key: key.clone(),
                },
                Some(DocKey::Map(key)) => crate::display::DuplicateItem::Map(key.clone()),
                Some(DocKey::Quest(key)) => crate::display::DuplicateItem::Quest(key.clone()),
                _ => crate::display::DuplicateItem::Other,
            })
            .collect();
        for (index, extra) in indices
            .into_iter()
            .zip(crate::display::duplicate_details(project, &items))
        {
            if !extra.is_empty() {
                entries[index].detail = format!("{} \u{00b7} {extra}", entries[index].kind);
            }
        }
    }
    entries
}

fn group_order(mode: SearchMode, group: &SearchGroup) -> i32 {
    let table_rank = match group {
        SearchGroup::Table(table) => table_sort_rank(table) as i32,
        _ => 0,
    };
    let project_order = match group {
        SearchGroup::BestMatches => -1,
        SearchGroup::Table(_) => 10 + table_rank,
        SearchGroup::Maps => 100,
        SearchGroup::Quests => 110,
        SearchGroup::GraphicsLibraries => 120,
        SearchGroup::GraphicsEntries => 130,
        SearchGroup::Interface => 135,
        SearchGroup::InterfaceParts => 136,
        SearchGroup::ClientStrings => 140,
        SearchGroup::HelpPages => 150,
        SearchGroup::Formulas => 160,
        SearchGroup::Schemas => 170,
        SearchGroup::Settings => 180,
        SearchGroup::Commands => 900,
    };
    match mode {
        SearchMode::Palette => match group {
            SearchGroup::Commands => 0,
            _ => 10 + project_order,
        },
        SearchMode::Navigate => project_order,
    }
}

fn match_rank(haystack: &str, needle: &str) -> Option<i32> {
    if haystack == needle {
        Some(0)
    } else if haystack.starts_with(needle) {
        Some(10 + haystack.len().saturating_sub(needle.len()) as i32)
    } else {
        haystack
            .find(needle)
            .map(|position| 100 + position as i32 * 2)
    }
}

fn subsequence_rank(haystack: &str, needle: &str) -> Option<i32> {
    if needle.is_empty() {
        return None;
    }
    let mut hay = haystack.chars().enumerate();
    let mut last = 0usize;
    let mut gaps = 0i32;
    let mut started = false;
    for wanted in needle.chars() {
        let mut found = None;
        for (index, ch) in hay.by_ref() {
            if ch == wanted {
                found = Some(index);
                break;
            }
        }
        let index = found?;
        if started {
            gaps = gaps.saturating_add(index.saturating_sub(last + 1) as i32);
        } else {
            gaps = gaps.saturating_add(index as i32);
            started = true;
        }
        last = index;
    }
    Some(1000 + gaps * 3 + last as i32)
}

/// A match rank and whether it is only a loose (letter-by-letter) command match.
#[derive(Debug, Clone, Copy)]
struct EntryMatch {
    rank: i32,
    loose: bool,
}

fn word_rank(item: &SearchEntry, word: &str) -> Option<i32> {
    let mut best: Option<i32> = None;
    let mut consider = |rank: Option<i32>| {
        if let Some(rank) = rank {
            best = Some(best.map_or(rank, |current| current.min(rank)));
        }
    };
    consider(match_rank(&item.lower_name, word));
    if !item.lower_key.is_empty() {
        consider(match_rank(&item.lower_key, word).map(|rank| rank + 5));
    }
    if !item.lower_terms.is_empty() && item.lower_terms != item.lower_name {
        consider(match_rank(&item.lower_terms, word).map(|rank| rank + 20));
    }
    if let Some(id) = item.id {
        let id_text = if word.starts_with('#') {
            format!("#{id}")
        } else {
            item.id_digits.clone()
        };
        consider(match_rank(&id_text, word).map(|rank| rank + 30));
    }
    best
}

fn entry_rank(item: &SearchEntry, needle: &str) -> Option<EntryMatch> {
    let words: Vec<&str> = needle.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let mut total = 0i32;
    let mut all_direct = true;
    for word in &words {
        let Some(rank) = word_rank(item, word) else {
            all_direct = false;
            break;
        };
        total = total.saturating_add(rank);
    }
    if all_direct {
        let mut rank = total;
        if item.lower_name == needle {
            // An exact name always comes first.
            rank = -1_000_000;
        } else if item.lower_name.starts_with(needle) {
            rank = rank.saturating_sub(60);
        } else if match_rank(&item.lower_name, needle).is_some() {
            rank = rank.saturating_sub(30);
        }
        return Some(EntryMatch { rank, loose: false });
    }
    if matches!(item.group, SearchGroup::Commands) {
        let compact: String = words.concat();
        let rank = match (
            subsequence_rank(&item.lower_name, needle),
            subsequence_rank(&item.lower_name, &compact),
        ) {
            (Some(left), Some(right)) => Some(left.min(right)),
            (Some(rank), None) | (None, Some(rank)) => Some(rank),
            (None, None) => None,
        }?;
        return Some(EntryMatch {
            rank: 500_000 + rank,
            loose: true,
        });
    }
    None
}

fn search_group_title(group: &SearchGroup, table_titles: &BTreeMap<String, String>) -> String {
    match group {
        SearchGroup::Table(table) => table_titles
            .get(table)
            .cloned()
            .unwrap_or_else(|| crate::display::table_title(table)),
        other => other.title(),
    }
}

fn compute_results(state: &mut SearchState) {
    let raw = state.filter.trim().to_owned();
    let (command_only, needle) = match raw.strip_prefix('>') {
        Some(rest) => (true, rest.trim().to_lowercase()),
        None => (false, raw.to_lowercase()),
    };
    let mut shown = Vec::new();
    let mut rows = Vec::new();
    if needle.is_empty() {
        // Recent items first when the query is empty.
        let recent_indices: Vec<usize> = state
            .recent
            .iter()
            .filter_map(|identity| {
                state
                    .entries
                    .iter()
                    .position(|entry| &entry.identity == identity)
            })
            .filter(|&index| {
                let entry = &state.entries[index];
                !command_only || matches!(entry.group, SearchGroup::Commands)
            })
            .collect();
        if !recent_indices.is_empty() {
            rows.push(SearchRow::Heading("Recent".to_owned()));
            for &index in &recent_indices {
                rows.push(SearchRow::Entry(index));
                shown.push(index);
            }
        }
        let mut groups: Vec<(SearchGroup, Vec<usize>)> = Vec::new();
        let recent_set: BTreeSet<usize> = recent_indices.into_iter().collect();
        for (index, entry) in state.entries.iter().enumerate() {
            if recent_set.contains(&index) {
                continue;
            }
            if command_only && !matches!(entry.group, SearchGroup::Commands) {
                continue;
            }
            if let Some((_, members)) = groups.iter_mut().find(|(group, _)| group == &entry.group) {
                members.push(index);
            } else {
                groups.push((entry.group.clone(), vec![index]));
            }
        }
        groups.sort_by_key(|(group, _)| group_order(state.mode, group));
        for (group, members) in groups {
            rows.push(SearchRow::Heading(search_group_title(
                &group,
                &state.table_titles,
            )));
            for index in members {
                rows.push(SearchRow::Entry(index));
                shown.push(index);
            }
        }
    } else {
        let mut matches: Vec<(usize, EntryMatch)> = Vec::new();
        for (index, entry) in state.entries.iter().enumerate() {
            if command_only && !matches!(entry.group, SearchGroup::Commands) {
                continue;
            }
            if let Some(matched) = entry_rank(entry, &needle) {
                matches.push((index, matched));
            }
        }
        let mut best_order: Vec<usize> = (0..matches.len()).collect();
        best_order.sort_by_key(|&position| {
            let (index, matched) = matches[position];
            let entry = &state.entries[index];
            (matched.rank, group_order(state.mode, &entry.group), index)
        });
        let best: Vec<usize> = best_order
            .iter()
            .take(BEST_MATCH_LIMIT)
            .map(|&position| matches[position].0)
            .collect();
        let best_set: BTreeSet<usize> = best.iter().copied().collect();
        if !best.is_empty() {
            rows.push(SearchRow::Heading(SearchGroup::BestMatches.title()));
            for &index in &best {
                rows.push(SearchRow::Entry(index));
                shown.push(index);
            }
        }
        let mut regular: Vec<(SearchGroup, Vec<(i32, usize)>)> = Vec::new();
        let mut loose: Vec<(i32, usize)> = Vec::new();
        for &(index, matched) in &matches {
            if best_set.contains(&index) {
                continue;
            }
            let entry = &state.entries[index];
            if matched.loose {
                loose.push((matched.rank, index));
                continue;
            }
            if let Some((_, members)) = regular.iter_mut().find(|(group, _)| group == &entry.group)
            {
                members.push((matched.rank, index));
            } else {
                regular.push((entry.group.clone(), vec![(matched.rank, index)]));
            }
        }
        regular.sort_by_key(|(group, _)| group_order(state.mode, group));
        let had_loose = !loose.is_empty();
        if had_loose {
            if let Some((_, members)) = regular
                .iter_mut()
                .find(|(group, _)| matches!(group, SearchGroup::Commands))
            {
                members.append(&mut loose);
            } else {
                regular.push((SearchGroup::Commands, std::mem::take(&mut loose)));
            }
        }
        if had_loose
            && let Some(position) = regular
                .iter()
                .position(|(group, _)| matches!(group, SearchGroup::Commands))
        {
            let commands = regular.remove(position);
            regular.push(commands);
        }
        for (group, mut members) in regular {
            members.sort_by_key(|&(rank, index)| (rank, index));
            rows.push(SearchRow::Heading(search_group_title(
                &group,
                &state.table_titles,
            )));
            for (_, index) in members {
                rows.push(SearchRow::Entry(index));
                shown.push(index);
            }
        }
    }
    state.shown = shown;
    state.rows = rows;
}

fn refresh_picker(app: &mut App, ui: &mut Ui<Msg>) {
    let mut rows = Vec::with_capacity(app.search_state.rows.len());
    let mut pending = Vec::new();
    let mut visible_position = 0usize;
    for row in &app.search_state.rows {
        match row {
            SearchRow::Heading(title) => rows.push(PickRow::heading(title.clone())),
            SearchRow::Entry(entry_index) => {
                let Some(item) = app.search_state.entries.get(*entry_index) else {
                    continue;
                };
                let mut image = item.fallback.clone();
                if let Some(thumb) = &item.thumb {
                    if let Some(cached) = app.tree.cached_thumbnail(thumb) {
                        image = Some(cached);
                    } else if visible_position < MAX_ICON_REQUESTS {
                        if let Some(cached) = app.tree.request_thumbnail(thumb.clone()) {
                            image = Some(cached);
                        } else if !pending.contains(thumb)
                            && !app.search_state.pending_thumbs.contains(thumb)
                        {
                            pending.push(thumb.clone());
                        }
                    }
                }
                let mut pick = PickRow::new(item.text.clone()).detail(item.detail.clone());
                if let Some(image) = image {
                    pick = pick.image(image);
                }
                rows.push(pick);
                visible_position += 1;
            }
        }
    }
    app.search_state.pending_thumbs.extend(pending);
    let pick = app.search_state.pick;
    ui[pick].set_rows(rows);
}

impl App {
    fn search_index_matches_project(&self) -> bool {
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let key = (project.map(Project::revision), project.is_some());
        self.search_state.index_key == Some(key)
    }

    fn ensure_search_index(&mut self) {
        if self.search_index_matches_project() {
            return;
        }
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let key = (project.map(Project::revision), project.is_some());
        self.search_state.project_entries = build_base_entries(project);
        if let Some(project) = project {
            self.search_state.table_titles = project
                .schemas
                .keys()
                .map(|table| {
                    (
                        table.clone(),
                        crate::display::table_title_in(Some(project), table),
                    )
                })
                .collect();
        } else {
            self.search_state.table_titles.clear();
        }
        self.search_state.index_key = Some(key);
    }

    fn rebuild_search_entries(&mut self, ui: &mut Ui<Msg>) {
        self.ensure_search_index();
        let mut entries = self.search_state.project_entries.clone();
        entries.extend(command_entries(self, ui));
        self.search_state.entries = entries;
    }

    /// Opens the unified picker in `mode` over the current project and commands.
    pub(crate) fn open_search(&mut self, ui: &mut Ui<Msg>, mode: SearchMode) {
        let start = Instant::now();
        self.search_state.mode = mode;
        if !self.search_state.open {
            self.search_state.previous_focus = ui.focused();
        }
        self.rebuild_search_entries(ui);
        self.search_state.filter.clear();
        self.search_state.pending_thumbs.clear();
        compute_results(&mut self.search_state);
        let pick = self.search_state.pick;
        let accessible = match mode {
            SearchMode::Palette => "Command palette",
            SearchMode::Navigate => "Go to anything",
        };
        let placeholder = match mode {
            SearchMode::Palette => "Type a command or search the project",
            SearchMode::Navigate => "Search records, maps, files and commands",
        };
        ui[pick].set_accessible_name(accessible);
        ui[pick].set_placeholder(placeholder);
        refresh_picker(self, ui);
        let (x, y) = self.search_popup_origin(ui);
        ui.open_pick_list_at(pick, Point::new(x, y));
        self.search_state.open = true;
        self.search_state.last_open_us = start.elapsed().as_micros();
    }

    fn search_popup_origin(&self, ui: &Ui<Msg>) -> (i32, i32) {
        let (dock, origin) = match (ui.widget_rect(self.dock), ui.form_client_origin(self.form)) {
            (Some(dock), Some(origin)) => (dock, origin),
            _ => return (80, 60),
        };
        let dock_x = dock.x - origin.x;
        let dock_y = dock.y - origin.y;
        // Centre over the document area rather than the whole window so the
        // popup does not straddle the Project pane at 1024.
        let (area_x, area_width) = if let Some(key) = self.active_document_key(ui)
            && let Some(document) = self.documents.iter().find(|document| document.key == key)
            && let Some(rect) = ui.widget_rect(document.panel)
        {
            (rect.x - origin.x, rect.width)
        } else {
            let left = ui
                .dock_layout(self.dock)
                .map_or(0, |layout| layout.sizes.left + 8);
            (dock_x + left, (dock.width - left).max(PICK_WIDTH))
        };
        (
            (area_x + (area_width - PICK_WIDTH) / 2).max(8),
            (dock_y + 36).max(8),
        )
    }

    /// Opens Ctrl+P's mode (commands and everything).
    pub(crate) fn open_palette(&mut self, ui: &mut Ui<Msg>) {
        self.open_search(ui, SearchMode::Palette);
    }

    /// Opens Ctrl+,'s mode (records and maps first).
    pub(crate) fn open_go_to(&mut self, ui: &mut Ui<Msg>) {
        self.open_search(ui, SearchMode::Navigate);
    }

    pub(crate) fn search_project_loaded(&mut self, ui: &mut Ui<Msg>) {
        if self.search_state.open {
            let pick = self.search_state.pick;
            ui.close_pick_list(pick);
            self.search_state.open = false;
        }
        self.search_state.project_entries.clear();
        self.search_state.entries.clear();
        self.search_state.index_key = None;
        self.search_state.shown.clear();
        self.search_state.rows.clear();
        self.search_state.pending_thumbs.clear();
        self.search_state.recent.clear();
    }

    pub(crate) fn search_project_closed(&mut self, ui: &mut Ui<Msg>) {
        self.search_project_loaded(ui);
    }

    /// Refreshes the index/results when a project mutation changed names or
    /// records while the picker is open.
    pub(crate) fn refresh_search_after_revision(&mut self, ui: &mut Ui<Msg>) {
        self.search_state.index_key = None;
        if !self.search_state.open || self.open.is_none() {
            return;
        }
        let filter = self.search_state.filter.clone();
        self.rebuild_search_entries(ui);
        self.search_state.filter = filter;
        compute_results(&mut self.search_state);
        refresh_picker(self, ui);
    }

    pub(crate) fn handle_search_message(&mut self, ui: &mut Ui<Msg>, message: SearchMsg) {
        match message {
            SearchMsg::Filter(text) => {
                let start = Instant::now();
                self.search_state.filter = text;
                compute_results(&mut self.search_state);
                self.search_state.pending_thumbs.clear();
                refresh_picker(self, ui);
                self.search_state.last_filter_us = start.elapsed().as_micros();
            }
            SearchMsg::Pick(index) => {
                let Some(SearchRow::Entry(entry_index)) =
                    self.search_state.rows.get(index).cloned()
                else {
                    return;
                };
                self.close_search_and_restore_focus(ui);
                let Some(item) = self.search_state.entries.get(entry_index).cloned() else {
                    return;
                };
                self.remember_search_item(&item.identity);
                self.run_search_action(ui, item.action);
            }
            SearchMsg::Cancel => {
                self.close_search_and_restore_focus(ui);
            }
        }
    }

    fn close_search_and_restore_focus(&mut self, ui: &mut Ui<Msg>) {
        self.search_state.open = false;
        if let Some(id) = self.search_state.previous_focus.take()
            && !ui.focus_widget_id(id)
            && let Some(active) = self.active_document_key(ui)
        {
            self.focus_document(ui, &active);
        }
    }

    fn remember_search_item(&mut self, identity: &str) {
        self.search_state.recent.retain(|entry| entry != identity);
        self.search_state.recent.insert(0, identity.to_owned());
        self.search_state.recent.truncate(RECENT_LIMIT);
    }

    fn run_search_action(&mut self, ui: &mut Ui<Msg>, action: SearchAction) {
        match action {
            SearchAction::Open(doc) => self.open_document(doc, ui),
            SearchAction::Formula { row } => {
                let doc = DocKey::Formulas;
                self.open_document(doc.clone(), ui);
                self.handle_formula_message(ui, crate::msg::FormulaMsg::Select { doc, row });
            }
            SearchAction::Command(action) => {
                self.handle_message(action.message(), ui);
            }
            SearchAction::GuiPart { screen, part } => {
                let doc = DocKey::GuiScreen(screen);
                self.open_document(doc.clone(), ui);
                crate::gui_doc::select_part(self, ui, &doc, Some(part));
            }
            SearchAction::Settings(page) => {
                self.open_settings_dialog(ui);
                let handles = self.settings_dialog.as_ref().map(|dialog| {
                    (
                        dialog.projects_edit,
                        dialog.import_edit,
                        dialog.export_edit,
                        dialog.recent_list,
                    )
                });
                if let Some((projects, import, export, recent)) = handles {
                    match page {
                        SettingsPage::Options
                        | SettingsPage::ProjectsFolder
                        | SettingsPage::Layout => ui.focus(projects),
                        SettingsPage::ImportFolder => ui.focus(import),
                        SettingsPage::ExportFolder => ui.focus(export),
                        SettingsPage::RecentProjects => ui.focus(recent),
                    }
                }
            }
        }
    }

    pub(crate) fn search_thumb_ready(&mut self, ui: &mut Ui<Msg>, key: &ThumbKey) {
        if let Some(index) = self
            .search_state
            .pending_thumbs
            .iter()
            .position(|candidate| candidate == key)
        {
            self.search_state.pending_thumbs.remove(index);
            if self.search_state.open {
                refresh_picker(self, ui);
            }
        }
    }
}
