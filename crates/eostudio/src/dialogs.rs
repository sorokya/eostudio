//! Small custom dialogs: the Open Project prompt (path edit, Browse… and recent projects)
//! and the bevel file dialog it opens.

pub mod build;
pub mod bulk_edit;
pub mod changed_on_disk;
pub mod export;
pub mod folder;
pub mod handler;
pub mod import;
pub mod messages;
pub mod new_project;
pub mod open_error;
pub mod schema_update;
pub mod settings;
pub mod targets;
pub mod unsaved;

use std::io::Read;
use std::path::{Path, PathBuf};

use bevel::{
    Alignment, Anchors, BorderStyle, Button, ColorRole, ComboBox, ComboStyle, Edit, FileDialog,
    FileDialogOptions, FileFilter, FileView, FolderDialog, FolderDialogOptions, FormId, Handle,
    Image, Label, LinkLabel, ListItem, ListView, ModalResult, ScrollBox, Ui,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbService, record_icon};
use eostudio_core::edit::{
    validate_rename_key_text, validate_rename_map_key_text, validate_rename_quest_key_text,
};
use eostudio_core::gfx_lib::{self, LibraryLayout, SheetKind};
use eostudio_core::gfx_sheet;
use eostudio_core::index::{RefIndex, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::{Project, QuestDialect};
use eostudio_core::schema::EO_CHAR_MAX;
use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image, decode_dib};
use eostudio_egf::png::decode_png;
use eostudio_render::{BitmapRef, BitmapSource};

use crate::bitmap_source::AppBitmapSource;
use crate::editor::record::format_source_site;
use crate::gfx_doc::GfxUsage;
use crate::msg::{GfxMsg, Msg, ProjectMsg, TreeMsg};
use crate::quest_doc::new_quest::QuestStartingPoint;

/// Handles to the widgets of the Open Project dialog that the app updates.
pub struct OpenProjectDialog {
    pub form: FormId,
    pub edit: Handle<Edit<Msg>>,
}

/// Shows the modal Open Project dialog with the recent-projects list and a Browse… button.
pub fn show_open_project_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    initial_path: &str,
    recent_projects: &[String],
) -> OpenProjectDialog {
    let width = 580;
    let empty_recent = recent_projects.is_empty();
    let list_height = if empty_recent { 100 } else { 180 };
    let height = if empty_recent { 252 } else { 340 };
    let mut form = ui
        .form()
        .caption("Open Project")
        .size(width, height)
        .border(BorderStyle::ResizableDialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Project(ProjectMsg::OpenDialogResult(result)));
    form.add(
        Label::new("Project Folder:")
            .show_accel_char(false)
            .bounds(12, 12, 300, 14),
    );
    let edit = form.add(
        Edit::new(initial_path)
            .accessible_name("Project folder")
            .hint(initial_path)
            .bounds(12, 30, 456, 21)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
            .on_change(|text| Msg::Project(ProjectMsg::OpenDialogPath(text))),
    );
    form.add(
        Button::new("&Browse\u{2026}")
            .bounds(476, 29, 92, 23)
            .anchors(Anchors::RIGHT | Anchors::TOP)
            .on_click(Msg::Project(ProjectMsg::OpenDialogBrowse)),
    );
    form.add(
        Label::new("Recent Projects:")
            .show_accel_char(false)
            .bounds(12, 62, 200, 14),
    );
    let recent_items: Vec<ListItem> = recent_projects
        .iter()
        .map(|path| {
            let caption = crate::display::recent_project_caption_short(path);
            let hint = crate::display::recent_project_tooltip(path);
            ListItem::new(caption).hint(hint)
        })
        .collect();
    form.add(
        ListView::new()
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .accessible_name("Recent Projects")
            .row_select(!empty_recent)
            .show_header(false)
            .column(bevel::Column::new("Project").width(520))
            .items(recent_items)
            .bounds(12, 79, 556, list_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .on_change(|row| Msg::Project(ProjectMsg::OpenDialogRecent(row.unwrap_or(usize::MAX))))
            .on_activate(|row| Msg::Project(ProjectMsg::OpenDialogRecentActivate(row))),
    );
    if empty_recent {
        // Empty state over the white list area instead of a dead placeholder row.
        form.add(
            Label::new("No recent projects yet")
                .show_accel_char(false)
                .bold(true)
                .alignment(Alignment::Center)
                .auto_size(false)
                .bounds(24, 79 + 32, 532, 18)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
        );
        form.add(
            Label::new("Use Browse\u{2026} to choose a project folder, or type its path above.")
                .show_accel_char(false)
                .alignment(Alignment::Center)
                .auto_size(false)
                .text_color(ColorRole::GrayText)
                .bounds(24, 79 + 54, 532, 16)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
        );
    }
    form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75 - 8 - 78, height - 58, 75, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 58, 78, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    form.ui()[edit].select(0, 0);
    form.ui().focus(edit);
    OpenProjectDialog {
        form: form.id(),
        edit,
    }
}

/// Shows bevel's Open file dialog to pick a project's `eostudio.toml` manifest.
pub fn show_browse_project_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    initial_path: &str,
) -> FileDialog<Msg> {
    let trimmed = initial_path.trim();
    let path = Path::new(trimmed);
    let mut initial_dir: Option<PathBuf> = None;
    let mut initial_name = String::new();
    if !trimmed.is_empty() {
        if path.is_dir() {
            initial_dir = Some(path.to_path_buf());
        } else if is_manifest_path(path) {
            initial_name = "eostudio.toml".to_owned();
            if let Some(parent) = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                && parent.is_dir()
            {
                initial_dir = Some(parent.to_path_buf());
            }
        } else if let Some(parent) = path.parent().filter(|parent| parent.is_dir()) {
            initial_dir = Some(parent.to_path_buf());
        }
    }
    let mut options = FileDialogOptions::new()
        .title("Open Project")
        .view(FileView::Details)
        .filters([
            FileFilter::new("EO Studio project (eostudio.toml)", ["*.toml"]),
            FileFilter::new("All files (*.*)", ["*.*"]),
        ]);
    if let Some(dir) = initial_dir {
        options = options.initial_dir(dir.to_string_lossy().into_owned());
    }
    if !initial_name.is_empty() {
        options = options.initial_name(initial_name);
    }
    FileDialog::open(
        ui,
        owner,
        options,
        Box::new(bevel::StdFileSystem::new()),
        |action| Msg::Project(ProjectMsg::OpenFileDialogAction(action)),
        |result| Msg::Project(ProjectMsg::OpenFileDialogResult(result)),
    )
}

/// Whether `path` points at a project manifest rather than its containing folder.
pub fn is_manifest_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("eostudio.toml"))
}

/// Converts a chosen file path (`eostudio.toml`) or folder into the project root folder.
pub fn project_root_from_path(path: PathBuf) -> PathBuf {
    if is_manifest_path(&path) {
        match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        }
    } else {
        path
    }
}

/// What a tree Delete action targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteTarget {
    Record {
        table: String,
        key: Key,
    },
    Map {
        key: Key,
    },
    /// A quest stored as `quests/<key>.oqf|.eqf`.
    Quest {
        key: Key,
    },
    /// A help page stored as `help/<name>.txt`.
    HelpPage {
        file: String,
    },
}

impl DeleteTarget {
    pub fn table(&self) -> &str {
        match self {
            Self::Record { table, .. } => table,
            Self::Map { .. } => "maps",
            Self::Quest { .. } => "quests",
            Self::HelpPage { .. } => "help",
        }
    }

    pub fn key(&self) -> Option<&Key> {
        match self {
            Self::Record { key, .. } | Self::Map { key } | Self::Quest { key } => Some(key),
            Self::HelpPage { .. } => None,
        }
    }

    pub fn help_file(&self) -> Option<&str> {
        match self {
            Self::HelpPage { file } => Some(file),
            _ => None,
        }
    }
}

/// The open D17 delete-confirmation dialog.
pub struct DeleteDialog {
    pub form: FormId,
    pub targets: Vec<DeleteTarget>,
}

/// What a tree Rename key action targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameTarget {
    Record {
        table: String,
        key: Key,
    },
    Map {
        key: Key,
    },
    Quest {
        key: Key,
    },
    /// A help page stored as `help/<name>.txt`.
    HelpPage {
        file: String,
    },
}

impl RenameTarget {
    pub fn table(&self) -> &str {
        match self {
            Self::Record { table, .. } => table,
            Self::Map { .. } => "maps",
            Self::Quest { .. } => "quests",
            Self::HelpPage { .. } => "help",
        }
    }

    pub fn key(&self) -> Option<&Key> {
        match self {
            Self::Record { key, .. } | Self::Map { key } | Self::Quest { key } => Some(key),
            Self::HelpPage { .. } => None,
        }
    }

    pub fn old_label(&self) -> String {
        match self {
            Self::Record { key, .. } | Self::Map { key } | Self::Quest { key } => key.to_string(),
            Self::HelpPage { file } => crate::help_doc::help_stem(file).unwrap_or(file).to_owned(),
        }
    }
}

/// The open Rename key dialog and its live-validation widgets.
#[allow(dead_code)] // handles are kept for tests and future focus tweaks
pub struct RenameKeyDialog {
    pub form: FormId,
    pub target: RenameTarget,
    pub edit: Handle<Edit<Msg>>,
    pub validation: Handle<Label>,
    pub references: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub text: String,
}

/// The open New Help Page name dialog.
#[allow(dead_code)] // handles are kept for tests and future focus tweaks
pub struct NewHelpDialog {
    pub form: FormId,
    pub edit: Handle<Edit<Msg>>,
    pub validation: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub text: String,
    pub touched: bool,
}

/// The open New Map width/height dialog.
#[allow(dead_code)] // handles are kept for tests and future focus tweaks
pub struct NewMapDialog {
    pub form: FormId,
    pub name_edit: Handle<Edit<Msg>>,
    pub width_edit: Handle<Edit<Msg>>,
    pub height_edit: Handle<Edit<Msg>>,
    pub validation: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub name: String,
    pub width: String,
    pub height: String,
}

/// The open New Quest dialog (title, dialect, starting point and its pickers).
pub struct NewQuestDialog {
    pub form: FormId,
    #[allow(dead_code)]
    pub title_edit: Handle<Edit<Msg>>,
    pub dialect_combo: Handle<ComboBox<Msg>>,
    pub template_combo: Handle<ComboBox<Msg>>,
    pub npc_label: Handle<Label>,
    pub npc_button: Handle<Button<Msg>>,
    pub item_label: Handle<Label>,
    pub item_button: Handle<Button<Msg>>,
    pub amount_label: Handle<Label>,
    pub amount_edit: Handle<Edit<Msg>>,
    pub validation: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub cancel: Handle<Button<Msg>>,
    pub picker: Handle<bevel::PickList<Msg>>,
    pub dialect: QuestDialect,
    pub title: String,
    pub template: QuestStartingPoint,
    pub npc: Option<Key>,
    pub npc_name: String,
    pub item: Option<Key>,
    pub item_name: String,
    pub amount: String,
    pub pick_field: Option<usize>,
    pub pick_choices: Vec<(Key, String)>,
    pub pick_icons: Vec<Option<eostudio::thumbs::ThumbKey>>,
    pub width: i32,
    pub height: i32,
}

pub const DEFAULT_MAP_WIDTH: i32 = 50;
pub const DEFAULT_MAP_HEIGHT: i32 = 50;

fn target_display_name(project: &Project, target: &DeleteTarget) -> String {
    match target {
        DeleteTarget::Record { table, key } => crate::display::record_name(project, table, key),
        DeleteTarget::Map { key } => crate::display::map_name(project, key),
        DeleteTarget::Quest { key } => crate::display::quest_name(project, key),
        DeleteTarget::HelpPage { file } => {
            let stem = crate::help_doc::help_stem(file).unwrap_or(file);
            crate::display::help_page_title(stem)
        }
    }
}

fn rename_target_display_name(project: &Project, target: &RenameTarget) -> String {
    let delete = match target {
        RenameTarget::Record { table, key } => DeleteTarget::Record {
            table: table.clone(),
            key: key.clone(),
        },
        RenameTarget::Map { key } => DeleteTarget::Map { key: key.clone() },
        RenameTarget::Quest { key } => DeleteTarget::Quest { key: key.clone() },
        RenameTarget::HelpPage { file } => DeleteTarget::HelpPage { file: file.clone() },
    };
    target_display_name(project, &delete)
}

fn site_tile(project: &Project, site: &Source) -> Option<(i32, i32)> {
    match site {
        Source::Map { key, site } => {
            let map = project.map_documents.get(key)?;
            let schema = project.map_schema()?;
            eostudio_core::map_model::entity_record_coord(map, schema, &site.layer, site.index)
        }
        _ => None,
    }
}

fn site_table(source: &Source) -> &str {
    match source {
        Source::Record { table, .. } => table,
        Source::Attached { owner_table, .. } => owner_table,
        Source::Map { .. } => "maps",
        Source::Quest { .. } => "quests",
    }
}

fn site_icon(project: &Project, source: &Source, thumbs: Option<&ThumbService>) -> Image {
    let table = site_table(source);
    let record_icon_key = match source {
        Source::Record { table, key } => project
            .tables
            .get(table)
            .and_then(|records| records.get(key))
            .and_then(|record| record_icon(project, table, record)),
        Source::Attached {
            owner_table,
            owner_key,
            ..
        } => project
            .tables
            .get(owner_table)
            .and_then(|records| records.get(owner_key))
            .and_then(|record| record_icon(project, owner_table, record)),
        Source::Map { .. } | Source::Quest { .. } => None,
    };
    record_icon_key
        .and_then(|key| thumbs.and_then(|service| service.get(&key)))
        .unwrap_or_else(|| table_icon(table))
}

/// Shows the D17 delete confirmation dialog: a warning icon, references
/// grouped by kind with counts and distinct names, plain (non-blue) clickable
/// rows that open the referencing item after the dialog closes, and Cancel as
/// the default button.
pub fn show_delete_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    refs: &RefIndex,
    targets: Vec<DeleteTarget>,
    thumbs: Option<&ThumbService>,
) -> DeleteDialog {
    let multiple = targets.len() > 1;
    let first = targets.first().expect("a delete target");
    let name = if multiple {
        format!("{} selected items", targets.len())
    } else {
        target_display_name(project, first)
    };
    let help_file = first.help_file().map(str::to_owned);
    let single_help = !multiple && help_file.is_some();
    let mut groups: std::collections::BTreeMap<String, Vec<(String, Image, Msg)>> =
        std::collections::BTreeMap::new();
    let mut count = 0usize;
    for target in &targets {
        if let Some(file) = target.help_file() {
            let links = crate::help_doc::help_stem(file)
                .map(|stem| crate::help_doc::help_links_to(project, stem))
                .unwrap_or_default();
            count += links.len();
            let image = table_icon("");
            for link in &links {
                let page = crate::help_doc::help_stem(&link.file).unwrap_or(&link.file);
                let caption = format!(
                    "{} \u{2014} line {}: {}",
                    crate::display::help_page_title(page),
                    link.line,
                    link.text
                );
                groups.entry("Help Pages".to_owned()).or_default().push((
                    caption,
                    image.clone(),
                    Msg::Tree(TreeMsg::DeleteOpenHelp {
                        file: link.file.clone(),
                        line: link.line,
                    }),
                ));
            }
            continue;
        }
        let Some(key) = target.key() else { continue };
        let sites: Vec<eostudio_core::index::RefSite> = refs.refs_to(target.table(), key).to_vec();
        count += sites.len();
        for site in &sites {
            let kind = delete_site_kind(site);
            let caption = delete_site_caption(project, site);
            let image = site_icon(project, &site.source, thumbs);
            let state = match &site.source {
                Source::Quest { .. } if !site.path.as_str().is_empty() => {
                    Some(eostudio_core::quest::quest_site_state(site.path.as_str()).to_owned())
                }
                _ => None,
            };
            groups.entry(kind).or_default().push((
                caption,
                image,
                Msg::Tree(TreeMsg::DeleteOpenSource {
                    source: site.source.clone(),
                    tile: site_tile(project, &site.source),
                    state,
                }),
            ));
        }
    }
    // If two rows still share a caption after naming slots, number them so
    // every row is distinguishable.
    for rows in groups.values_mut() {
        let mut seen: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        for (caption, _, _) in rows.iter() {
            *seen.entry(caption.clone()).or_insert(0) += 1;
        }
        let mut used: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        for (caption, _, _) in rows.iter_mut() {
            if seen.get(caption).copied().unwrap_or(0) > 1 {
                let nth = used.entry(caption.clone()).or_insert(0);
                *nth += 1;
                *caption = format!("{caption} ({nth})");
            }
        }
    }

    let width = 640;
    let content_rows = groups.values().map(|rows| rows.len() + 1).sum::<usize>();
    let scroll_height = if count == 0 {
        24
    } else {
        (content_rows as i32 * 22 + 12).clamp(84, 280)
    };
    let title_y = 10;
    let detail_y = 48;
    let detail_height = if multiple { 52 } else { 34 };
    let section_y = detail_y + detail_height + 6;
    let scroll_y = section_y + 18;
    let buttons_y = scroll_y + scroll_height + 12;
    let height = buttons_y + 23 + 30;
    let mut form = ui
        .form()
        .caption(if multiple {
            format!("Delete {} Items", targets.len())
        } else {
            format!("Delete {}", name)
        })
        .size(width, height)
        .border(BorderStyle::ResizableDialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::DeleteResult(result)));
    let warning_icon = bevel::MessageIcon::Warning
        .image()
        .unwrap_or_else(|| eostudio::icons::image(eostudio::icons::Icon::Warning));
    let title = if multiple {
        format!("Delete {} selected items", targets.len())
    } else if single_help {
        format!("Delete help page {name}")
    } else {
        format!("Delete {name}")
    };
    form.add(
        Label::new(title)
            .show_accel_char(false)
            .bold(true)
            .image(warning_icon)
            .bounds(14, title_y, width - 28, 32),
    );
    let noun = crate::display::table_singular_noun(first.table());
    let detail = if multiple {
        let names: Vec<String> = targets
            .iter()
            .map(|target| target_display_name(project, target))
            .collect();
        let mut listed: Vec<String> = names.iter().take(3).cloned().collect();
        if names.len() > 3 {
            listed.push(format!("and {} more", names.len() - 3));
        }
        let list = listed.join(", ");
        let references = match count {
            0 => "Nothing else references them. You can undo this.".to_owned(),
            1 => "1 place will point to a missing record. Nothing else is deleted. You can undo this.".to_owned(),
            count => format!("{count} places will point to missing records. Nothing else is deleted. You can undo this."),
        };
        format!("Delete {list}. {references}")
    } else if single_help {
        match count {
            0 => "No help page links to this page. You can undo this.".to_owned(),
            1 => "1 line in another help page will point to a missing page. You can undo this."
                .to_owned(),
            count => format!(
                "{count} lines in other help pages will point to a missing page. You can undo this."
            ),
        }
    } else {
        match count {
            0 => format!("Nothing else references {name}. You can undo this."),
            1 => format!(
                "1 place will point to a missing {noun}. Nothing else is deleted. You can undo this."
            ),
            count => format!(
                "{count} places will point to a missing {noun}. Nothing else is deleted. You can undo this."
            ),
        }
    };
    form.add(
        Label::new(detail)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, detail_y, width - 28, detail_height),
    );
    form.add(
        Label::new(if single_help {
            format!("Linking pages ({count})")
        } else {
            format!("References ({count})")
        })
        .show_accel_char(false)
        .bounds(14, section_y, width - 28, 14),
    );
    let scroll = form.add(
        ScrollBox::new()
            .bounds(14, scroll_y, width - 28, scroll_height)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM),
    );
    if count == 0 {
        form.add_to(
            scroll,
            Label::new("No references.")
                .show_accel_char(false)
                .bounds(4, 4, width - 44, 14)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
        );
    } else {
        let mut y = 4i32;
        for (kind, rows) in &groups {
            form.add_to(
                scroll,
                Label::new(format!("{kind} ({})", rows.len()))
                    .show_accel_char(false)
                    .bold(true)
                    .bounds(4, y, width - 44, 16)
                    .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
            );
            y += 20;
            for (caption, image, message) in rows {
                form.add_to(
                    scroll,
                    LinkLabel::new(caption.clone())
                        .image(image.clone())
                        .text_color(ColorRole::WindowText)
                        .hint(caption.clone())
                        .bounds(12, y, width - 56, 18)
                        .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
                        .on_click(message.clone()),
                );
                y += 22;
            }
            y += 2;
        }
    }
    let delete_caption = if count > 0 {
        "Delete &Anyway"
    } else {
        "&Delete"
    };
    form.add(
        Button::new(delete_caption)
            .modal_result(ModalResult::Ok)
            .bounds(width - 14 - 100 - 8 - 78, buttons_y, 100, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 78, buttons_y, 78, 23)
            .anchors(Anchors::RIGHT | Anchors::BOTTOM),
    );
    form.ui().focus(cancel);
    DeleteDialog {
        form: form.id(),
        targets,
    }
}

fn delete_site_kind(site: &eostudio_core::index::RefSite) -> String {
    match &site.source {
        Source::Record { table, .. } => crate::display::table_title(table),
        Source::Attached { table, .. } => crate::display::table_title(table),
        Source::Map { .. } => "Maps".to_owned(),
        Source::Quest { .. } => "Quests".to_owned(),
    }
}

/// A row caption for the delete dialog that names the source and the slot
/// (`Witch \u{2014} Drop 13`, `Marble Shop \u{2014} Craft 2 Ingredient 1`).
fn delete_site_caption(project: &Project, site: &eostudio_core::index::RefSite) -> String {
    let path = site.path.as_str();
    match &site.source {
        Source::Record { table, key } => {
            let name = crate::display::record_name(project, table, key);
            let what = crate::display::field_path_label_indexed(project.schema(table), path);
            join_delete_caption(name, what)
        }
        Source::Attached {
            owner_table,
            owner_key,
            table,
            ..
        } => {
            let name = crate::display::record_name(project, owner_table, owner_key);
            let what = crate::display::field_path_label_indexed(project.schema(table), path);
            join_delete_caption(name, what)
        }
        Source::Map { .. } | Source::Quest { .. } => format_source_site(project, site),
    }
}

fn join_delete_caption(name: String, what: String) -> String {
    if what.trim().is_empty() {
        name
    } else {
        format!("{name} \u{2014} {what}")
    }
}

/// Updates the rename dialog's live validation (allowed characters, unique,
/// not empty) and enables OK only while the key is valid.
pub fn update_rename_key_dialog(
    ui: &mut Ui<Msg>,
    dialog: &RenameKeyDialog,
    project: &Project,
    text: &str,
) -> Result<String, String> {
    let is_help = matches!(&dialog.target, RenameTarget::HelpPage { .. });
    let unchanged = text == dialog.target.old_label();
    let result = match &dialog.target {
        RenameTarget::Record { table, key } => {
            validate_rename_key_text(project, table, key, text).map(|key| key.to_string())
        }
        RenameTarget::Map { key } => {
            validate_rename_map_key_text(project, key, text).map(|key| key.to_string())
        }
        RenameTarget::Quest { key } => {
            validate_rename_quest_key_text(project, key, text).map(|key| key.to_string())
        }
        RenameTarget::HelpPage { file } => {
            crate::help_doc::validate_help_page_name(project, Some(file), text)
        }
    };
    match &result {
        Ok(_) if unchanged => {
            ui[dialog.validation].set_caption(if is_help {
                "Type a different name to rename this page."
            } else {
                "Type a different key to rename it."
            });
            ui[dialog.ok].set_enabled(false);
        }
        Ok(_) => {
            ui[dialog.validation].set_caption(if is_help {
                "Name is available."
            } else {
                "Key is available."
            });
            ui[dialog.ok].set_enabled(true);
        }
        Err(message) => {
            ui[dialog.validation].set_caption(message);
            ui[dialog.ok].set_enabled(false);
        }
    }
    result
}

/// Shows the Rename key dialog with live validation and the reference count.
pub fn show_rename_key_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    refs: &RefIndex,
    target: RenameTarget,
) -> RenameKeyDialog {
    let width = 500;
    let height = 220;
    let name = rename_target_display_name(project, &target);
    let old = target.old_label();
    let is_help = matches!(&target, RenameTarget::HelpPage { .. });
    let count = match &target {
        RenameTarget::HelpPage { file } => crate::help_doc::help_stem(file)
            .map(|stem| crate::help_doc::help_links_to(project, stem).len())
            .unwrap_or(0),
        _ => target
            .key()
            .map(|key| refs.count_refs_to(target.table(), key))
            .unwrap_or(0),
    };
    let ref_text = match (is_help, count) {
        (true, 1) => "1 link will be rewritten.".to_owned(),
        (true, count) => format!("{count} links will be rewritten."),
        (false, 1) => "1 reference will be rewritten.".to_owned(),
        (false, count) => format!("{count} references will be rewritten."),
    };
    let mut form = ui
        .form()
        .caption(if is_help {
            "Rename Help Page"
        } else {
            "Rename File Key"
        })
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::RenameKeyResult(result)));
    form.add(
        Label::new(if is_help {
            format!("Rename the help page {name}.")
        } else {
            format!("Rename the internal key used to link {name}.")
        })
        .show_accel_char(false)
        .bounds(12, 12, width - 24, 16),
    );
    form.add(
        Label::new(if is_help {
            "New page name:"
        } else {
            "New key:"
        })
        .show_accel_char(false)
        .bounds(12, 36, 120, 14),
    );
    let edit = form.add(
        Edit::new(old.as_str())
            .max_length(64)
            .bounds(12, 54, width - 24, 21)
            .on_change(|text| Msg::Tree(TreeMsg::RenameKeyText(text))),
    );
    form.add(
        Label::new(if is_help {
            "File-name characters only; links in other help pages are rewritten."
        } else {
            "Allowed characters: lowercase letters, digits, _ and -."
        })
        .show_accel_char(false)
        .bounds(12, 82, width - 24, 14),
    );
    let validation = form.add(
        Label::new(if is_help {
            "Type a different name to rename this page."
        } else {
            "Type a different key to rename it."
        })
        .show_accel_char(false)
        .bounds(12, 102, width - 24, 30),
    );
    let references = form.add(Label::new(ref_text).show_accel_char(false).bounds(
        12,
        136,
        width - 24,
        14,
    ));
    let ok = form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75 - 8 - 78, height - 30 - 23, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 30 - 23, 78, 23),
    );
    form.ui().focus(edit);
    form.ui()[edit].select_all();
    let dialog = RenameKeyDialog {
        form: form.id(),
        target,
        edit,
        validation,
        references,
        ok,
        text: old.to_string(),
    };
    let _ = update_rename_key_dialog(ui, &dialog, project, dialog.text.as_str());
    dialog
}

/// Updates the New Help Page dialog's live validation and OK state.
pub fn update_new_help_dialog(
    ui: &mut Ui<Msg>,
    dialog: &NewHelpDialog,
    project: &Project,
    text: &str,
) -> Result<String, String> {
    let result = crate::help_doc::validate_help_page_name(project, None, text);
    if !dialog.touched {
        ui[dialog.validation].set_caption("Keep the suggested name or type a new one.");
        ui[dialog.ok].set_enabled(result.is_ok());
        return result;
    }
    match &result {
        Ok(_) => {
            ui[dialog.validation].set_caption("Name is available.");
            ui[dialog.ok].set_enabled(true);
        }
        Err(message) => {
            ui[dialog.validation].set_caption(message);
            ui[dialog.ok].set_enabled(false);
        }
    }
    result
}

/// Shows the New Help Page name dialog.
pub fn show_new_help_dialog(ui: &mut Ui<Msg>, owner: FormId, project: &Project) -> NewHelpDialog {
    let width = 460;
    let height = 188;
    let default_name = "new_page";
    let mut form = ui
        .form()
        .caption("New Help Page")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::NewHelpResult(result)));
    form.add(
        Label::new("Create a new help page.")
            .show_accel_char(false)
            .bounds(12, 12, width - 24, 16),
    );
    form.add(
        Label::new("Page Name:")
            .show_accel_char(false)
            .bounds(12, 40, 100, 14),
    );
    let edit = form.add(
        Edit::new(default_name)
            .max_length(64)
            .bounds(12, 58, width - 24, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewHelpText(text))),
    );
    form.add(
        Label::new("File-name characters only; the .ehf extension is added on export.")
            .show_accel_char(false)
            .bounds(12, 86, width - 24, 14),
    );
    let validation = form.add(
        Label::new("Keep the suggested name or type a new one.")
            .show_accel_char(false)
            .bounds(12, 108, width - 24, 28),
    );
    let ok = form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75 - 8 - 78, height - 30 - 23, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 30 - 23, 78, 23),
    );
    form.ui().focus(edit);
    form.ui()[edit].select_all();
    let dialog = NewHelpDialog {
        form: form.id(),
        edit,
        validation,
        ok,
        text: default_name.to_owned(),
        touched: false,
    };
    let _ = update_new_help_dialog(ui, &dialog, project, default_name);
    dialog
}

/// Updates the new-map dialog's name and tile-size validation and OK state.
/// Width and height are entered as tile counts (`1..=253`) and returned as
/// the EMF header's stored maximum coordinates (`0..=252`).
pub fn update_new_map_dialog(
    ui: &mut Ui<Msg>,
    dialog: &NewMapDialog,
    width_text: &str,
    height_text: &str,
) -> Result<(i32, i32), String> {
    let parse = |label: &str, text: &str| -> Result<i32, String> {
        let trimmed = text.trim();
        let value = trimmed.parse::<i64>().map_err(|_| {
            format!(
                "{label} must be a whole number from 1 to {}",
                EO_CHAR_MAX + 1
            )
        })?;
        if !(1..=EO_CHAR_MAX + 1).contains(&value) {
            return Err(format!(
                "{label} must be a whole number from 1 to {}",
                EO_CHAR_MAX + 1
            ));
        }
        Ok(value as i32)
    };
    if dialog.name.trim().is_empty() {
        let error = "Enter a map name.".to_owned();
        ui[dialog.validation].set_caption(error.clone());
        ui[dialog.ok].set_enabled(false);
        return Err(error);
    }
    let width = parse("Width", width_text);
    let height = parse("Height", height_text);
    match (width, height) {
        (Ok(width_tiles), Ok(height_tiles)) => {
            ui[dialog.validation].set_caption(format!(
                "Map size: {width_tiles} \u{00d7} {height_tiles} tiles."
            ));
            ui[dialog.ok].set_enabled(true);
            Ok((width_tiles - 1, height_tiles - 1))
        }
        (Err(error), _) | (_, Err(error)) => {
            ui[dialog.validation].set_caption(error.clone());
            ui[dialog.ok].set_enabled(false);
            Err(error)
        }
    }
}

/// Shows the New Quest dialog: title, dialect, starting point and its record pickers.
pub fn show_new_quest_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    service: Option<&ThumbService>,
) -> NewQuestDialog {
    let width = 460;
    let height = 202;
    let mut form = ui
        .form()
        .caption("New Quest")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::NewQuestResult(result)));
    form.add(
        Label::new("Title:")
            .show_accel_char(false)
            .bounds(12, 10, 80, 14),
    );
    let title_edit = form.add(
        Edit::new("New Quest")
            .accessible_name("Quest title")
            .max_length(120)
            .bounds(12, 28, width - 24, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewQuestTitle(text))),
    );
    form.add(
        Label::new("Format:")
            .show_accel_char(false)
            .bounds(12, 58, 80, 14),
    );
    let dialect_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .accessible_name("Quest format")
            .items(["Original (.oqf)", "EO+ (.eqf)"])
            .selected(0)
            .bounds(12, 76, 170, 21)
            .on_change(|row| Msg::Tree(TreeMsg::NewQuestDialect(row.unwrap_or(0)))),
    );
    form.add(
        Label::new("Starting point:")
            .show_accel_char(false)
            .bounds(194, 58, 120, 14),
    );
    let template_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .accessible_name("Starting point")
            .items(QuestStartingPoint::ALL.iter().map(|point| point.label()))
            .selected(0)
            .bounds(194, 76, width - 206, 21)
            .on_change(|row| Msg::Tree(TreeMsg::NewQuestTemplate(row.unwrap_or(0)))),
    );
    let npc_label = form.add(
        Label::new("NPC:")
            .show_accel_char(false)
            .bounds(12, 108, 42, 14),
    );
    let npc_button = form.add(
        Button::new("Choose NPC\u{2026}")
            .accessible_name("Choose NPC")
            .bounds(56, 104, width - 68, 22)
            .on_click(Msg::Tree(TreeMsg::NewQuestPick(0))),
    );
    let item_label = form.add(
        Label::new("Item:")
            .show_accel_char(false)
            .bounds(12, 136, 42, 14),
    );
    let item_button = form.add(
        Button::new("Choose Item\u{2026}")
            .accessible_name("Choose item")
            .bounds(56, 132, width - 68, 22)
            .on_click(Msg::Tree(TreeMsg::NewQuestPick(1))),
    );
    let amount_label = form.add(
        Label::new("Amount:")
            .show_accel_char(false)
            .bounds(12, 164, 56, 14),
    );
    let amount_edit = form.add(
        Edit::new("1")
            .accessible_name("Amount")
            .max_length(6)
            .bounds(70, 160, 70, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewQuestAmount(text))),
    );
    let validation = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .text_color(ColorRole::GrayText)
            .bounds(12, 192, width - 24, 32),
    );
    let ok = form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75 - 8 - 78, 0, 75, 23),
    );
    let cancel = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, 0, 78, 23),
    );
    let picker = form.add(
        bevel::PickList::new()
            .accessible_name("Choose a record")
            .placeholder("Filter\u{2026}")
            .visible_rows(9)
            .width(380)
            .empty_text("No matching records")
            .on_pick(|index| Msg::Tree(TreeMsg::NewQuestPicked(index)))
            .on_cancel(Msg::Tree(TreeMsg::NewQuestPickCancelled)),
    );
    let mut dialog = NewQuestDialog {
        form: form.id(),
        title_edit,
        dialect_combo,
        template_combo,
        npc_label,
        npc_button,
        item_label,
        item_button,
        amount_label,
        amount_edit,
        validation,
        ok,
        cancel,
        picker,
        dialect: QuestDialect::Original,
        title: "New Quest".to_owned(),
        template: QuestStartingPoint::Blank,
        npc: None,
        npc_name: String::new(),
        item: None,
        item_name: String::new(),
        amount: "1".to_owned(),
        pick_field: None,
        pick_choices: Vec::new(),
        pick_icons: Vec::new(),
        width,
        height,
    };
    let _ = (project, service);
    update_new_quest_dialog(ui, &mut dialog);
    ui.focus(title_edit);
    ui[title_edit].select_all();
    dialog
}

/// Updates the New Quest dialog's visible fields, button captions, layout and OK state.
pub fn update_new_quest_dialog(ui: &mut Ui<Msg>, dialog: &mut NewQuestDialog) {
    let point = dialog.template;
    let needs_npc = point.needs_npc();
    let needs_item = point.needs_item();
    let needs_amount = point.needs_amount();
    ui[dialog.npc_label].set_visible(needs_npc);
    ui[dialog.npc_button].set_visible(needs_npc);
    ui[dialog.item_label].set_visible(needs_item);
    ui[dialog.item_button].set_visible(needs_item);
    ui[dialog.amount_label].set_visible(needs_amount);
    ui[dialog.amount_edit].set_visible(needs_amount);
    // Reflow the visible rows so hiding a field leaves no empty band in the dialog.
    let width = dialog.width;
    let mut y = 108;
    if needs_npc {
        ui[dialog.npc_label].set_bounds(12, y + 4, 42, 14);
        ui[dialog.npc_button].set_bounds(56, y, width - 68, 22);
        y += 28;
    }
    if needs_item {
        ui[dialog.item_label].set_bounds(12, y + 4, 42, 14);
        ui[dialog.item_button].set_bounds(56, y, width - 68, 22);
        y += 28;
    }
    if needs_amount {
        ui[dialog.amount_label].set_bounds(12, y + 4, 56, 14);
        ui[dialog.amount_edit].set_bounds(70, y, 70, 21);
        y += 28;
    }
    let validation_height = 32;
    ui[dialog.validation].set_bounds(12, y, width - 24, validation_height);
    let buttons_y = y + validation_height + 9;
    ui[dialog.ok].set_bounds(width - 12 - 75 - 8 - 78, buttons_y, 75, 23);
    ui[dialog.cancel].set_bounds(width - 12 - 78, buttons_y, 78, 23);
    let height = buttons_y + 23 + 30;
    if dialog.height != height {
        ui.set_form_size(dialog.form, width, height);
        dialog.height = height;
    }
    let npc_caption = if dialog.npc_name.trim().is_empty() {
        "Choose NPC\u{2026}"
    } else {
        dialog.npc_name.as_str()
    };
    if ui[dialog.npc_button].caption().replace('&', "") != npc_caption {
        ui[dialog.npc_button].set_caption(npc_caption.replace('&', "&&"));
    }
    let item_caption = if dialog.item_name.trim().is_empty() {
        "Choose Item\u{2026}"
    } else {
        dialog.item_name.as_str()
    };
    if ui[dialog.item_button].caption().replace('&', "") != item_caption {
        ui[dialog.item_button].set_caption(item_caption.replace('&', "&&"));
    }
    let mut message = String::new();
    let mut valid = true;
    if dialog.title.trim().is_empty() {
        valid = false;
        message = "Enter a title for the quest.".to_owned();
    } else if needs_npc && dialog.npc.is_none() {
        valid = false;
        message = if point.npc_behavior() {
            // Keep the NPC filter: a new quest has no locked numeric id until a build
            // assigns one, and the project lock is not part of the undoable edit model,
            // so a quest number cannot be assigned to the NPC in this step (see
            // eostudio_core::quest::npc_behavior_number and eostudio-formats build ids).
            "Choose the NPC who gives the quest. Only NPCs with a quest number are shown; new quests get one when built, so set it in the NPC editor.".to_owned()
        } else {
            "Choose the NPC to kill.".to_owned()
        };
    } else if needs_item && dialog.item.is_none() {
        valid = false;
        message = "Choose the item.".to_owned();
    } else if needs_amount && parse_new_quest_amount(&dialog.amount).is_err() {
        valid = false;
        message = "Enter a whole amount of at least 1.".to_owned();
    }
    if valid {
        message = match point {
            QuestStartingPoint::Blank => {
                "A quest with one starting state and an End action.".to_owned()
            }
            QuestStartingPoint::Talk => {
                "Talk to the chosen quest NPC and finish the conversation.".to_owned()
            }
            QuestStartingPoint::Kill => {
                "Kill the chosen monsters and report back when done.".to_owned()
            }
            QuestStartingPoint::Fetch => "Collect the chosen item, then hand it in.".to_owned(),
            QuestStartingPoint::Deliver => {
                "Talk to the NPC, collect the item, then return to the NPC.".to_owned()
            }
        };
    }
    ui[dialog.validation].set_caption(&message);
    ui[dialog.ok].set_enabled(valid);
}

/// Parses the dialog's amount text.
pub fn parse_new_quest_amount(text: &str) -> Result<i64, String> {
    let value: i64 = text
        .trim()
        .parse()
        .map_err(|_| "Enter a whole amount of at least 1.".to_owned())?;
    if value < 1 {
        return Err("Enter a whole amount of at least 1.".to_owned());
    }
    Ok(value)
}

/// Opens the dialog's record picker for the NPC (0) or item (1) field.
pub fn open_new_quest_picker(
    ui: &mut Ui<Msg>,
    dialog: &mut NewQuestDialog,
    project: &Project,
    service: Option<&ThumbService>,
    field: usize,
) {
    let kind = if field == 0 {
        eostudio_quest::RefKind::Npc
    } else {
        eostudio_quest::RefKind::Item
    };
    let table = eostudio_core::quest::table_for_ref_kind(kind);
    let (entries, rows) = crate::editor::ref_field::build_picker_rows(project, table, service);
    let behavior_only = field == 0 && dialog.template.npc_behavior();
    let mut choices = Vec::new();
    let mut icons = Vec::new();
    let mut pick_rows = Vec::new();
    for (entry, row) in entries.into_iter().zip(rows) {
        let Some(key) = entry.key else {
            continue;
        };
        if behavior_only && eostudio_core::quest::npc_behavior_number(project, &key).is_none() {
            continue;
        }
        choices.push((key, entry.label));
        icons.push(entry.icon_key);
        pick_rows.push(row);
    }
    if pick_rows.is_empty() {
        ui[dialog.validation].set_caption(if behavior_only {
            "No NPC has a quest number yet. Set one in the NPC editor."
        } else if field == 0 {
            "No NPCs are in this project."
        } else {
            "No items are in this project."
        });
        return;
    }
    dialog.pick_field = Some(field);
    dialog.pick_choices = choices;
    dialog.pick_icons = icons;
    ui[dialog.picker].set_filter("");
    ui[dialog.picker].set_rows(pick_rows);
    let target = if field == 0 {
        dialog.npc_button
    } else {
        dialog.item_button
    };
    ui.open_pick_list_below(dialog.picker, target);
}

/// Applies a picked row from the dialog's NPC or item picker.
pub fn apply_new_quest_pick(ui: &mut Ui<Msg>, dialog: &mut NewQuestDialog, row: usize) {
    let Some(field) = dialog.pick_field.take() else {
        return;
    };
    ui.close_pick_list(dialog.picker);
    let Some((key, name)) = dialog.pick_choices.get(row).cloned() else {
        return;
    };
    if field == 0 {
        dialog.npc = Some(key);
        dialog.npc_name = name;
    } else {
        dialog.item = Some(key);
        dialog.item_name = name;
    }
    update_new_quest_dialog(ui, dialog);
}

/// Updates a visible dialog picker row when its thumbnail arrives.
pub fn apply_new_quest_thumb_ready(
    service: Option<&ThumbService>,
    dialog: &mut NewQuestDialog,
    ui: &mut Ui<Msg>,
    ready: &eostudio::thumbs::ThumbReady,
) {
    let Some(service) = service else {
        return;
    };
    let Some(image) = service.get(&ready.0) else {
        return;
    };
    let rows: Vec<usize> = dialog
        .pick_icons
        .iter()
        .enumerate()
        .filter_map(|(index, icon)| (icon.as_ref() == Some(&ready.0)).then_some(index))
        .collect();
    for row in rows {
        ui[dialog.picker].set_row_image(row, Some(image.clone()));
    }
}

/// Builds the new quest's source from the dialog's choices.
pub fn build_new_quest_source(dialog: &NewQuestDialog) -> Result<String, String> {
    let amount = if dialog.template.needs_amount() {
        parse_new_quest_amount(&dialog.amount)?
    } else {
        1
    };
    if dialog.title.trim().is_empty() {
        return Err("Enter a title for the quest.".to_owned());
    }
    if dialog.template.needs_npc() && dialog.npc.is_none() {
        return Err("Choose the NPC.".to_owned());
    }
    if dialog.template.needs_item() && dialog.item.is_none() {
        return Err("Choose the item.".to_owned());
    }
    let dialect = match dialog.dialect {
        QuestDialect::Original => eostudio_quest::Dialect::Original,
        QuestDialect::EoPlus => eostudio_quest::Dialect::EoPlus,
    };
    let input = crate::quest_doc::new_quest::TemplateInput {
        title: dialog.title.clone(),
        npc: dialog.npc.clone(),
        npc_label: dialog.npc_name.clone(),
        item: dialog.item.clone(),
        item_label: dialog.item_name.clone(),
        amount,
    };
    Ok(crate::quest_doc::new_quest::template(
        dialect,
        dialog.template,
        &input,
    ))
}

pub fn show_new_map_dialog(ui: &mut Ui<Msg>, owner: FormId) -> NewMapDialog {
    let width = 420;
    let height = 236;
    let default_name = "New Map";
    let mut form = ui
        .form()
        .caption("New Map")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::NewMapResult(result)));
    form.add(
        Label::new("Create an empty map.")
            .show_accel_char(false)
            .bounds(12, 12, width - 24, 16),
    );
    form.add(Label::new("&Name:").bounds(12, 45, 90, 14));
    let name_edit = form.add(
        Edit::new(default_name)
            .accessible_name("Map name")
            .max_length(64)
            .bounds(110, 41, width - 122, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewMapName(text))),
    );
    form.add(Label::new("&Width (Tiles):").bounds(12, 75, 96, 14));
    let width_edit = form.add(
        Edit::new(DEFAULT_MAP_WIDTH.to_string())
            .accessible_name("Width in tiles")
            .max_length(3)
            .hint("Width in tiles (1 to 253)")
            .bounds(110, 71, 96, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewMapWidth(text))),
    );
    form.add(Label::new("&Height (Tiles):").bounds(12, 105, 96, 14));
    let height_edit = form.add(
        Edit::new(DEFAULT_MAP_HEIGHT.to_string())
            .accessible_name("Height in tiles")
            .max_length(3)
            .hint("Height in tiles (1 to 253)")
            .bounds(110, 101, 96, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewMapHeight(text))),
    );
    let validation = form.add(
        Label::new(format!(
            "Map size: {} \u{00d7} {} tiles.",
            DEFAULT_MAP_WIDTH, DEFAULT_MAP_HEIGHT
        ))
        .show_accel_char(false)
        .bounds(12, 136, width - 24, 32),
    );
    let ok = form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75 - 8 - 78, height - 30 - 23, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 30 - 23, 78, 23),
    );
    form.ui().focus(name_edit);
    form.ui()[name_edit].select_all();
    let dialog = NewMapDialog {
        form: form.id(),
        name_edit,
        width_edit,
        height_edit,
        validation,
        ok,
        name: default_name.to_owned(),
        width: DEFAULT_MAP_WIDTH.to_string(),
        height: DEFAULT_MAP_HEIGHT.to_string(),
    };
    let _ = update_new_map_dialog(ui, &dialog, &dialog.width, &dialog.height);
    dialog
}

// ---------------------------------------------------------------------------
// M6 B: graphics editing dialogs
// ---------------------------------------------------------------------------

/// Largest user image file accepted for Add/Replace, before decoding.
pub const MAX_GFX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// One named frame slot of a graphics entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxFrameSlot {
    pub slot: usize,
    pub resource: u32,
    pub name: String,
}

/// The human-readable name of one frame slot in a graphics library entry.
pub fn gfx_frame_slot_name(file: &str, slot: usize, resource: u32) -> String {
    let _ = resource;
    match gfx_lib::library_info(file).map(|info| info.layout) {
        Some(LibraryLayout::Sheets(SheetKind::Npc)) => match slot {
            0 => "Stand front".to_owned(),
            1 => "Idle front".to_owned(),
            2 => "Stand back".to_owned(),
            3 => "Idle back".to_owned(),
            4..=7 => format!("Walk front {}", slot - 3),
            8..=11 => format!("Walk back {}", slot - 7),
            12 => "Attack front 1".to_owned(),
            13 => "Attack front 2".to_owned(),
            14 => "Attack back 1".to_owned(),
            15 => "Attack back 2".to_owned(),
            16 => "Alt attack front".to_owned(),
            17 => "Alt attack back".to_owned(),
            _ => format!("Frame {}", slot + 1),
        },
        Some(LibraryLayout::Sheets(SheetKind::MapItem)) => match slot {
            0 => "Ground".to_owned(),
            1 => "Icon".to_owned(),
            _ => format!("Frame {}", slot + 1),
        },
        Some(LibraryLayout::Sheets(SheetKind::Effect)) => match slot {
            0 => "Base layer".to_owned(),
            1 => "Blend layer".to_owned(),
            2 => "Solid layer".to_owned(),
            _ => format!("Frame {}", slot + 1),
        },
        Some(LibraryLayout::Sheets(SheetKind::Hair | SheetKind::Boots)) => {
            format!("Colour {} frame {}", slot / 4 + 1, slot % 4 + 1)
        }
        Some(LibraryLayout::Sheets(_)) => format!("Frame {}", slot + 1),
        _ => "Bitmap".to_owned(),
    }
}

/// The nominal frame slots of `entry_id` in `file` (per `gfx_lib`).
pub fn gfx_entry_slots(file: &str, entry_id: u32) -> Vec<GfxFrameSlot> {
    let layout = gfx_lib::library_info(file).map(|info| info.layout);
    let resources = match layout {
        Some(LibraryLayout::CharacterBodies) => vec![entry_id],
        _ => gfx_lib::entry_resources(file, entry_id),
    };
    resources
        .into_iter()
        .enumerate()
        .map(|(slot, resource)| GfxFrameSlot {
            slot,
            resource,
            name: gfx_frame_slot_name(file, slot, resource),
        })
        .collect()
}

/// The next free entry id in a graphics library.
pub fn gfx_next_free_entry(project: &Project, file: &str) -> u32 {
    let ids = project.gfx_ids(file);
    match gfx_lib::library_info(file).map(|info| info.layout) {
        Some(LibraryLayout::Sheets(_)) | Some(LibraryLayout::OffsetResources { .. }) => {
            gfx_lib::group_entries(file, &ids)
                .last()
                .map_or(1, |entry| entry.id.saturating_add(1).max(1))
        }
        _ => ids.last().map_or(101, |id| id.saturating_add(1).max(101)),
    }
}

/// Whether `entry_id` is already present in `file`'s project store.
pub fn gfx_entry_id_taken(project: &Project, file: &str, entry_id: u32) -> bool {
    let ids = project.gfx_ids(file);
    match gfx_lib::library_info(file).map(|info| info.layout) {
        Some(LibraryLayout::CharacterBodies) => ids.contains(&entry_id),
        Some(LibraryLayout::Resources) => ids.contains(&entry_id),
        _ => ids
            .iter()
            .any(|resource| gfx_lib::entry_id_for_resource(file, *resource) == Some(entry_id)),
    }
}

/// A decoded and colour-key-normalised user image waiting to be applied.
#[derive(Debug, Clone)]
pub struct GfxPreparedImage {
    pub image: Rgba8Image,
    pub format: BitmapFormat,
    pub size: (u32, u32),
    pub alpha_pixels: usize,
    pub key_colour_pixels: usize,
    pub keyed: bool,
}

impl GfxPreparedImage {
    /// Warnings for the confirmation dialog (size compared to the bitmap it
    /// replaces, alpha conversion, and key colour used as paint).
    pub fn warnings(&self, original_size: Option<(u32, u32)>) -> Vec<String> {
        let mut out = Vec::new();
        if let Some((original_width, original_height)) = original_size
            && (original_width, original_height) != self.size
        {
            out.push(format!(
                "Size differs from the original: {} × {} -> {} × {}.",
                original_width, original_height, self.size.0, self.size.1
            ));
        }
        if self.alpha_pixels > 0 {
            if self.keyed {
                out.push(format!(
                    "Alpha/semi-transparent pixels: {} converted to the black colour key.",
                    self.alpha_pixels
                ));
            } else {
                out.push(format!(
                    "Alpha/semi-transparent pixels: {} found; this library has no colour key, so the alpha channel is discarded.",
                    self.alpha_pixels
                ));
            }
        }
        if self.keyed && self.key_colour_pixels > 0 {
            out.push(format!(
                "Key colour used as real colour: {} pure black pixel(s) will become transparent.",
                self.key_colour_pixels
            ));
        }
        out
    }
}

/// Reads a user image file with an untrusted-input size cap.
pub fn read_gfx_image_file(path: &Path) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    let length = file
        .metadata()
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?
        .len();
    if length > MAX_GFX_FILE_BYTES {
        return Err(format!(
            "{} is too large ({} bytes; the limit is {} bytes).",
            path.display(),
            length,
            MAX_GFX_FILE_BYTES
        ));
    }
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(MAX_GFX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if bytes.len() as u64 > MAX_GFX_FILE_BYTES {
        return Err(format!(
            "{} is too large (the limit is {} bytes).",
            path.display(),
            MAX_GFX_FILE_BYTES
        ));
    }
    Ok(bytes)
}

/// Decodes PNG or BMP bytes into RGBA8, returning a readable error message.
pub fn decode_gfx_image_bytes(bytes: &[u8]) -> Result<Rgba8Image, String> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        decode_png(bytes).map_err(|error| format!("Could not decode PNG: {error}"))
    } else if bytes.starts_with(b"BM") {
        if bytes.len() <= 14 {
            return Err("Could not decode BMP: the file is truncated".to_owned());
        }
        decode_dib(&bytes[14..])
            .map(|(image, _format)| image)
            .map_err(|error| format!("Could not decode BMP: {error}"))
    } else {
        Err("The file is neither a PNG nor a BMP image".to_owned())
    }
}

/// Applies the library's colour-key rules and records the import warnings.
pub fn prepare_gfx_image(
    mut image: Rgba8Image,
    file: &str,
    format: BitmapFormat,
) -> GfxPreparedImage {
    let keyed = gfx_lib::uses_black_color_key(file);
    let mut alpha_pixels = 0usize;
    let mut key_colour_pixels = 0usize;
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        let alpha = pixel[3];
        if alpha != 255 {
            alpha_pixels += 1;
            if keyed {
                // EO sprites use pure black as the transparency key; transparent
                // and semi-transparent source pixels become that key (M6 B).
                pixel.copy_from_slice(&[0, 0, 0, 255]);
            } else {
                // Interface art is drawn unkeyed; flatten the unused alpha byte.
                pixel[3] = 255;
            }
        } else if keyed && pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            key_colour_pixels += 1;
        }
    }
    let size = (image.width, image.height);
    GfxPreparedImage {
        image,
        format,
        size,
        alpha_pixels,
        key_colour_pixels,
        keyed,
    }
}

/// The three PNG/BMP open filters used by the graphics file dialogs.
pub fn gfx_image_open_filters() -> Vec<FileFilter> {
    vec![
        FileFilter::new("PNG or BMP images (*.png, *.bmp)", ["*.png", "*.bmp"]),
        FileFilter::new("PNG images (*.png)", ["*.png"]),
        FileFilter::new("BMP images (*.bmp)", ["*.bmp"]),
        FileFilter::new("All files (*.*)", ["*.*"]),
    ]
}

pub fn show_gfx_open_image_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    title: &str,
    initial_dir: Option<&str>,
    initial_name: Option<&str>,
) -> FileDialog<Msg> {
    let mut options = FileDialogOptions::new()
        .title(title)
        .view(FileView::Details)
        .filters(gfx_image_open_filters());
    if let Some(dir) = initial_dir {
        options = options.initial_dir(dir);
    }
    if let Some(name) = initial_name {
        options = options.initial_name(name);
    }
    FileDialog::open(
        ui,
        owner,
        options,
        Box::new(bevel::StdFileSystem::new()),
        |action| Msg::Gfx(GfxMsg::GfxFileDialogAction(action)),
        |result| Msg::Gfx(GfxMsg::GfxFileDialogResult(result)),
    )
}

pub fn show_gfx_save_bitmap_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    title: &str,
    initial_dir: Option<&str>,
    initial_name: &str,
) -> FileDialog<Msg> {
    let mut options = FileDialogOptions::new()
        .title(title)
        .view(FileView::Details)
        .initial_name(initial_name)
        .filters([
            FileFilter::new("PNG image (*.png)", ["*.png"]),
            FileFilter::new("BMP image (*.bmp)", ["*.bmp"]),
        ]);
    if let Some(dir) = initial_dir {
        options = options.initial_dir(dir);
    }
    FileDialog::save(
        ui,
        owner,
        options,
        Box::new(bevel::StdFileSystem::new()),
        |action| Msg::Gfx(GfxMsg::GfxFileDialogAction(action)),
        |result| Msg::Gfx(GfxMsg::GfxFileDialogResult(result)),
    )
}

pub fn show_gfx_export_folder_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    title: &str,
    initial_dir: Option<&str>,
) -> FolderDialog<Msg> {
    let mut options = FolderDialogOptions::new().title(title).view(FileView::List);
    if let Some(dir) = initial_dir {
        options = options.initial_dir(dir);
    }
    FolderDialog::browse(
        ui,
        owner,
        options,
        Box::new(bevel::StdFileSystem::new()),
        |action| Msg::Gfx(GfxMsg::GfxFolderDialogAction(action)),
        |result| Msg::Gfx(GfxMsg::GfxFolderDialogResult(result)),
    )
}

/// What the open graphics file dialog is choosing a file for.
#[derive(Debug, Clone)]
pub enum GfxFilePurpose {
    Replace {
        file: String,
        entry_id: u32,
        resources: Vec<u32>,
        selected: usize,
    },
    AddSlot {
        slot: usize,
    },
    ExportBitmap {
        file: String,
        resource: u32,
    },
    /// Replace the selected frame(s) of an open frame grid sheet document.
    SheetReplace {
        doc: crate::documents::DocKey,
    },
}

pub struct GfxFilePick {
    pub dialog: FileDialog<Msg>,
    pub purpose: GfxFilePurpose,
}

/// A bitmap export format (PNG or BMP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GfxExportFormat {
    Png,
    Bmp,
}

impl GfxExportFormat {
    /// The file extension written for this format.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Bmp => "bmp",
        }
    }
}

/// What a sheet frame-grid folder picker writes.
#[derive(Debug, Clone)]
pub enum GfxSheetFolderPurpose {
    /// Export the selected frame images as PNG files.
    Frames {
        doc: crate::documents::DocKey,
        frames: Vec<usize>,
    },
    /// Export every underlying sheet/resource bitmap as PNG files.
    Resources { doc: crate::documents::DocKey },
}

pub struct GfxFolderPick {
    pub dialog: FolderDialog<Msg>,
    pub file: String,
    pub entry_id: u32,
    pub resources: Vec<u32>,
    pub format: GfxExportFormat,
    pub sheet: Option<GfxSheetFolderPurpose>,
}

/// The format choice shown before exporting a multi-resource entry to a folder.
#[allow(dead_code)] // handles/ids kept for tests
pub struct GfxExportFolderDialog {
    pub form: FormId,
    pub file: String,
    pub entry_id: u32,
    pub resources: Vec<u32>,
    pub format_combo: Handle<ComboBox<Msg>>,
}

/// Shows the folder-export format dialog (PNG or BMP) before the folder picker.
pub fn show_gfx_export_folder_format_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    file: &str,
    entry_id: u32,
    resources: Vec<u32>,
) -> GfxExportFolderDialog {
    let width = 360;
    let height = 132;
    let display = project.gfx_display_name(file);
    let mut form = ui
        .form()
        .caption(format!("Export {display} #{entry_id} to Folder"))
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Gfx(GfxMsg::DialogResult(result)));
    form.add(
        Label::new("Choose the image format for every bitmap in this entry:")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 12, width - 24, 30),
    );
    form.add(
        Label::new("Format:")
            .show_accel_char(false)
            .bounds(12, 50, 60, 14),
    );
    let format_combo = form.add(
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(["PNG image (*.png)", "BMP image (*.bmp)"])
            .selected(0)
            .bounds(76, 46, width - 88, 21),
    );
    form.add(
        Button::new("&Export")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75 - 8 - 78, height - 12 - 23 - 8, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 12 - 23 - 8, 78, 23),
    );
    GfxExportFolderDialog {
        form: form.id(),
        file: file.to_owned(),
        entry_id,
        resources,
        format_combo,
    }
}

/// An error message dialog for malformed/unreadable graphics input.
#[allow(dead_code)] // caption/message/label kept for tests
pub struct GfxMessageDialog {
    pub form: FormId,
    pub caption: String,
    pub message: String,
    pub label: Handle<Label>,
}

pub fn show_gfx_error_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    caption: &str,
    message: &str,
) -> GfxMessageDialog {
    let width = 460;
    let lines = message.lines().count().max(1) as i32;
    let text_height = (lines * 16 + 8).clamp(36, 180);
    let height = 12 + text_height + 12 + 23 + 16;
    let mut form = ui
        .form()
        .caption(caption)
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Gfx(GfxMsg::DialogResult(result)));
    let label = form.add(
        Label::new(message)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 12, width - 24, text_height),
    );
    form.add(
        Button::new("&OK")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75, height - 12 - 23 - 8, 75, 23),
    );
    GfxMessageDialog {
        form: form.id(),
        caption: caption.to_owned(),
        message: message.to_owned(),
        label,
    }
}

/// The open replace confirmation dialog.
#[allow(dead_code)] // handles/ids kept for tests and focus
pub struct GfxReplaceDialog {
    pub form: FormId,
    pub file: String,
    pub entry_id: u32,
    pub resources: Vec<u32>,
    pub selected: usize,
    pub path: PathBuf,
    pub prepared: GfxPreparedImage,
    pub original_sizes: Vec<Option<(u32, u32)>>,
    pub frame_combo: Option<Handle<ComboBox<Msg>>>,
    pub info: Handle<Label>,
    pub warnings_label: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub warnings: Vec<String>,
}

fn gfx_usage_icon(project: &Project, usage: &GfxUsage, thumbs: Option<&ThumbService>) -> Image {
    if usage.table == "maps" {
        return table_icon("maps");
    }
    let table = usage.table.as_str();
    let record = project
        .tables
        .get(table)
        .and_then(|records| records.get(&usage.key));
    let key = record.and_then(|record| record_icon(project, table, record));
    match key {
        Some(key) => thumbs
            .and_then(|service| service.get(&key))
            .unwrap_or_else(|| table_icon(table)),
        None => table_icon(table),
    }
}

/// Shows the Replace confirmation dialog with size/colour warnings and a
/// frame choice for multi-resource entries.
#[allow(clippy::too_many_arguments)]
pub fn show_gfx_replace_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    file: &str,
    entry_id: u32,
    resources: Vec<u32>,
    selected: usize,
    path: PathBuf,
    prepared: GfxPreparedImage,
    original_sizes: Vec<Option<(u32, u32)>>,
) -> GfxReplaceDialog {
    let width = 540;
    let height = 286;
    let display = project.gfx_display_name(file);
    let selected = selected.min(resources.len().saturating_sub(1));
    let mut form = ui
        .form()
        .caption(format!("Replace {display} #{entry_id}"))
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Gfx(GfxMsg::DialogResult(result)));
    form.add(
        Label::new(format!("Replace bitmap in {display} (#{entry_id})"))
            .show_accel_char(false)
            .bounds(12, 12, width - 24, 16),
    );
    let mut next_y = 34;
    let frame_combo = if resources.len() > 1 {
        let items: Vec<String> = resources
            .iter()
            .map(|resource| {
                let slots = gfx_entry_slots(file, entry_id);
                let name = slots
                    .iter()
                    .find(|slot| slot.resource == *resource)
                    .map(|slot| slot.name.clone())
                    .unwrap_or_else(|| "Bitmap".to_owned());
                format!("{name} (#{resource})")
            })
            .collect();
        form.add(
            Label::new("Frame:")
                .show_accel_char(false)
                .bounds(12, next_y + 4, 60, 14),
        );
        let combo = form.add(
            ComboBox::new()
                .style(ComboStyle::DropDownList)
                .items(items)
                .selected(selected)
                .bounds(76, next_y, width - 88, 21)
                .on_change(|row| Msg::Gfx(GfxMsg::ReplaceFrame(row.unwrap_or(0)))),
        );
        next_y += 30;
        Some(combo)
    } else {
        None
    };
    let info = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, next_y, width - 24, 30),
    );
    next_y += 34;
    form.add(
        Label::new("Warnings:")
            .show_accel_char(false)
            .bounds(12, next_y, width - 24, 14),
    );
    next_y += 18;
    let warnings_label = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, next_y, width - 24, height - next_y - 48),
    );
    let ok = form.add(
        Button::new("&Replace")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75 - 8 - 78, height - 12 - 23 - 8, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 12 - 23 - 8, 78, 23),
    );
    let mut dialog = GfxReplaceDialog {
        form: form.id(),
        file: file.to_owned(),
        entry_id,
        resources,
        selected,
        path,
        prepared,
        original_sizes,
        frame_combo,
        info,
        warnings_label,
        ok,
        warnings: Vec::new(),
    };
    refresh_gfx_replace_dialog(ui, &mut dialog);
    dialog
}

/// Recomputes the Replace dialog's size/colour warnings for its selected frame.
pub fn refresh_gfx_replace_dialog(ui: &mut Ui<Msg>, dialog: &mut GfxReplaceDialog) {
    let original_size = dialog
        .original_sizes
        .get(dialog.selected)
        .copied()
        .flatten();
    dialog.warnings = dialog.prepared.warnings(original_size);
    let compression = if dialog.prepared.format.compression == 0 {
        "BI_RGB"
    } else {
        "BI_BITFIELDS"
    };
    ui[dialog.info].set_caption(format!(
        "New size: {} × {} · Depth: {}-bit {} (library common format)",
        dialog.prepared.size.0,
        dialog.prepared.size.1,
        dialog.prepared.format.bit_depth,
        compression
    ));
    let caption = if dialog.warnings.is_empty() {
        "No problems found.".to_owned()
    } else {
        dialog.warnings.join("\n")
    };
    ui[dialog.warnings_label].set_caption(caption);
    ui[dialog.ok].set_enabled(true);
}

/// The open Add Entry dialog: entry id and a sheet/strip image or blank
/// template for sheet libraries, or one file per frame slot for resource
/// libraries.
#[allow(dead_code)] // handles kept for tests and focus
pub struct GfxAddDialog {
    pub form: FormId,
    pub file: String,
    pub entry_id: u32,
    pub id_text: String,
    pub id_valid: bool,
    pub id_touched: bool,
    pub id_edit: Handle<Edit<Msg>>,
    pub id_warning: Handle<Label>,
    pub slot_labels: Vec<Handle<Label>>,
    pub slot_file_labels: Vec<Handle<Label>>,
    pub slot_buttons: Vec<Handle<Button<Msg>>>,
    pub warnings_label: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub slots: Vec<GfxFrameSlot>,
    /// The entry id each slot row belongs to, aligned with `slots`.
    pub entry_ids: Vec<u32>,
    /// True when each row is its own consecutive single-resource entry (a
    /// multi-file drop on a single-resource library).
    pub multi_entry: bool,
    pub files: Vec<Option<PathBuf>>,
    pub prepared: Vec<Option<GfxPreparedImage>>,
    /// Sheet libraries add one entry from a single strip/grid PNG or from a
    /// blank template instead of per-resource slot files.
    pub sheet_mode: bool,
    pub template: Option<gfx_sheet::SheetTemplate>,
    pub template_id: Option<u32>,
    pub sheet_source: Option<AppBitmapSource>,
    pub sheet_file: Option<PathBuf>,
    pub sheet_prepared: Option<GfxPreparedImage>,
    pub sheet_file_label: Option<Handle<Label>>,
    pub sheet_button: Option<Handle<Button<Msg>>>,
    pub blank_button: Option<Handle<Button<Msg>>>,
    pub template_label: Option<Handle<Label>>,
}

/// The image resources a sheet Add produces from one strip/grid PNG or a
/// blank template. Returns `(resource id, image)` sorted by resource id.
pub fn sheet_add_resources(
    file: &str,
    template: &gfx_sheet::SheetTemplate,
    image: Option<&Rgba8Image>,
    blank: bool,
) -> Result<Vec<(u32, Rgba8Image)>, String> {
    let mut resources: std::collections::BTreeMap<u32, Rgba8Image> =
        std::collections::BTreeMap::new();
    for &(resource, width, height) in &template.resources {
        resources.insert(
            resource,
            gfx_sheet::blank_frame(
                gfx_sheet::SheetRect::new(0, 0, width, height),
                [0, 0, 0, 255],
            ),
        );
    }
    if blank {
        return Ok(resources.into_iter().collect());
    }
    let Some(image) = image else {
        return Err("Choose one strip or grid PNG for the sheet.".to_owned());
    };
    let count = template.frames.len();
    if count == 0 {
        return Err("This library has no frames to build an entry from.".to_owned());
    }
    let Some((frame_w, frame_h)) = template.frame_size else {
        return Err(
            "This sheet mixes frame sizes, so it cannot be sliced from one image. Add its bitmaps individually."
                .to_owned(),
        );
    };
    let Some(parts) = gfx_sheet::split_strip(image, frame_w, frame_h, count) else {
        let strip_w = frame_w.saturating_mul(count as u32);
        return Err(format!(
            "The image is {} \u{00d7} {}, but this sheet needs {count} frames of {frame_w} \u{00d7} {frame_h} px in a strip or grid (for example {strip_w} \u{00d7} {frame_h} px or a {}-column grid).",
            image.width,
            image.height,
            count.min(8)
        ));
    };
    let _ = file;
    for (frame, part) in template.frames.iter().zip(parts.iter()) {
        let Some(resource) = resources.get_mut(&frame.resource) else {
            return Err(format!(
                "The sheet layout refers to missing bitmap #{}.",
                frame.resource
            ));
        };
        gfx_sheet::paste_image(resource, frame.rect, part)?;
    }
    Ok(resources.into_iter().collect())
}

/// Shows the Add Entry dialog with the next free id and named frame slots.
pub fn show_gfx_add_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: Option<&AppBitmapSource>,
    file: &str,
) -> GfxAddDialog {
    let entry_id = gfx_next_free_entry(project, file);
    show_gfx_add_dialog_with_drop(
        ui,
        owner,
        project,
        source,
        file,
        entry_id,
        false,
        Vec::new(),
    )
}

/// Shows the Add Entry dialog prefilled from dropped files. `multi_entry`
/// assigns one consecutive id per row (single-resource libraries); otherwise
/// dropped files fill the entry's frame slots in order (resource libraries) or
/// one dropped file is the sheet's strip/grid image.
#[allow(clippy::too_many_arguments)]
pub fn show_gfx_add_dialog_with_drop(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    source: Option<&AppBitmapSource>,
    file: &str,
    entry_id: u32,
    multi_entry: bool,
    dropped: Vec<(PathBuf, GfxPreparedImage)>,
) -> GfxAddDialog {
    let width = 600;
    let sheet_mode = gfx_lib::library_info(file).is_some_and(|info| info.is_sheet_based());
    let ids = project.gfx_ids(file);
    let template_id = if sheet_mode {
        gfx_lib::group_entries(file, &ids)
            .into_iter()
            .next()
            .map(|entry| entry.id)
    } else {
        None
    };
    let gfx = gfx_lib::library_number(file).and_then(|n| u16::try_from(n).ok());
    let template = template_id.and_then(|template_id| {
        gfx_sheet::sheet_template(file, template_id, entry_id, &ids, &|resource| {
            gfx.and_then(|gfx| source.and_then(|source| source.size(BitmapRef::new(gfx, resource))))
        })
    });
    let mut slots = if sheet_mode {
        Vec::new()
    } else if multi_entry {
        dropped
            .iter()
            .enumerate()
            .filter_map(|(row, _)| {
                let id = entry_id.checked_add(row as u32)?;
                let mut slot = gfx_entry_slots(file, id).into_iter().next()?;
                slot.slot = row;
                slot.name = format!("Entry #{id}");
                Some(slot)
            })
            .collect::<Vec<_>>()
    } else {
        gfx_entry_slots(file, entry_id)
    };
    if !sheet_mode && slots.is_empty() {
        slots = gfx_entry_slots(file, entry_id);
    }
    let slot_count = slots.len().max(1);
    let scroll_height = if sheet_mode {
        0
    } else {
        (slot_count as i32 * 28 + 8).clamp(60, 280)
    };
    let height = if sheet_mode {
        220
    } else {
        56 + scroll_height + 76
    };
    let display = project.gfx_display_name(file);
    let mut form = ui
        .form()
        .caption(format!("Add Entry to {display}"))
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Gfx(GfxMsg::DialogResult(result)));
    form.add(
        Label::new("Entry ID:")
            .show_accel_char(false)
            .bounds(12, 12, 64, 14),
    );
    let id_edit = form.add(
        Edit::new(entry_id.to_string())
            .max_length(8)
            .bounds(78, 8, 80, 21)
            .on_change(|text| Msg::Gfx(GfxMsg::AddIdChanged(text))),
    );
    let id_warning = form.add(Label::new("").show_accel_char(false).bounds(
        172,
        12,
        width - 184,
        14,
    ));
    let mut slot_labels = Vec::new();
    let mut slot_file_labels = Vec::new();
    let mut slot_buttons = Vec::new();
    let warnings_label;
    let ok;
    let mut sheet_file_label = None;
    let mut sheet_button = None;
    let mut blank_button = None;
    let mut template_label = None;
    if sheet_mode {
        let template_text = match &template {
            Some(template) => {
                let frames = template.frames.len();
                let frame_word = if frames == 1 { "frame" } else { "frames" };
                match template.frame_size {
                    Some((w, h)) => format!(
                        "Template: {frames} {frame_word} of {w} \u{00d7} {h} px ({} bitmaps)",
                        template.resources.len()
                    ),
                    None => format!("Template: {frames} {frame_word} in mixed sizes"),
                }
            }
            None => "No existing sheet in this library can supply a template size.".to_owned(),
        };
        template_label = Some(
            form.add(
                Label::new(template_text)
                    .show_accel_char(false)
                    .word_wrap(true)
                    .bounds(12, 36, width - 24, 30),
            ),
        );
        form.add(
            Label::new("Sheet Image (One Strip or Grid PNG Containing Every Frame):")
                .show_accel_char(false)
                .bounds(12, 72, width - 24, 14),
        );
        sheet_file_label = Some(form.add(Label::new("(none)").show_accel_char(false).bounds(
            12,
            94,
            width - 112,
            14,
        )));
        sheet_button = Some(
            form.add(
                Button::new("Browse\u{2026}")
                    .bounds(width - 12 - 80, 90, 80, 21)
                    .on_click(Msg::Gfx(GfxMsg::AddBrowseSlot(0))),
            ),
        );
        warnings_label = form.add(
            Label::new("")
                .show_accel_char(false)
                .word_wrap(true)
                .bounds(12, 116, width - 24, 64),
        );
        let cancel_x = width - 12 - 78;
        let add_x = cancel_x - 8 - 75;
        let blank_x = add_x - 8 - 118;
        ok = form.add(
            Button::new("&Add Entry")
                .default(true)
                .modal_result(ModalResult::Ok)
                .bounds(add_x, height - 12 - 23 - 8, 75, 23),
        );
        blank_button = Some(
            form.add(
                Button::new("&Blank Entry")
                    .hint("Create a blank entry sized from the sheet template")
                    .modal_result(ModalResult::Yes)
                    .bounds(blank_x, height - 12 - 23 - 8, 118, 23),
            ),
        );
        form.add(
            Button::new("Cancel")
                .cancel(true)
                .modal_result(ModalResult::Cancel)
                .bounds(cancel_x, height - 12 - 23 - 8, 78, 23),
        );
    } else {
        form.add(
            Label::new("Frame Slots (Choose a PNG or BMP File for Each Slot to Add):")
                .show_accel_char(false)
                .bounds(12, 38, width - 24, 14),
        );
        let scroll = form.add(ScrollBox::new().bounds(12, 56, width - 24, scroll_height));
        slot_labels = Vec::with_capacity(slots.len());
        slot_file_labels = Vec::with_capacity(slots.len());
        slot_buttons = Vec::with_capacity(slots.len());
        for slot in &slots {
            let y = 4 + slot.slot as i32 * 28;
            slot_labels.push(
                form.add_to(
                    scroll,
                    Label::new(format!("{} (#{})", slot.name, slot.resource))
                        .show_accel_char(false)
                        .bounds(4, y, 220, 18),
                ),
            );
            slot_file_labels.push(
                form.add_to(
                    scroll,
                    Label::new("(none)")
                        .show_accel_char(false)
                        .bounds(228, y, 240, 18),
                ),
            );
            let slot_index = slot.slot;
            slot_buttons.push(
                form.add_to(
                    scroll,
                    Button::new("Browse\u{2026}")
                        .bounds(480, y - 2, 80, 21)
                        .on_click(Msg::Gfx(GfxMsg::AddBrowseSlot(slot_index))),
                ),
            );
        }
        warnings_label = form.add(
            Label::new("")
                .show_accel_char(false)
                .word_wrap(true)
                .bounds(12, 56 + scroll_height + 6, width - 24, 44),
        );
        ok = form.add(
            Button::new("&Add Entry")
                .default(true)
                .modal_result(ModalResult::Ok)
                .bounds(width - 12 - 75 - 8 - 78, height - 12 - 23 - 8, 75, 23),
        );
        form.add(
            Button::new("Cancel")
                .cancel(true)
                .modal_result(ModalResult::Cancel)
                .bounds(width - 12 - 78, height - 12 - 23 - 8, 78, 23),
        );
    }
    form.ui().focus(id_edit);
    let mut files = vec![None; slots.len()];
    let mut prepared = vec![None; slots.len()];
    let mut sheet_file = None;
    let mut sheet_prepared = None;
    if sheet_mode {
        if let Some((path, image)) = dropped.into_iter().next() {
            sheet_file = Some(path);
            sheet_prepared = Some(image);
        }
    } else {
        for (index, (path, image)) in dropped.into_iter().enumerate() {
            if index < slots.len() {
                files[index] = Some(path);
                prepared[index] = Some(image);
            }
        }
    }
    let entry_ids = if multi_entry {
        (0..slots.len())
            .filter_map(|row| entry_id.checked_add(row as u32))
            .collect()
    } else {
        vec![entry_id; slots.len()]
    };
    let mut dialog = GfxAddDialog {
        form: form.id(),
        file: file.to_owned(),
        entry_id,
        id_text: entry_id.to_string(),
        id_valid: true,
        id_touched: false,
        id_edit,
        id_warning,
        slot_labels,
        slot_file_labels,
        slot_buttons,
        warnings_label,
        ok,
        slots,
        entry_ids,
        multi_entry,
        files,
        prepared,
        sheet_mode,
        template,
        template_id,
        sheet_source: if sheet_mode { source.cloned() } else { None },
        sheet_file,
        sheet_prepared,
        sheet_file_label,
        sheet_button,
        blank_button,
        template_label,
    };
    refresh_gfx_add_dialog(ui, &mut dialog, project);
    dialog
}

/// Revalidates the Add Entry dialog's id and updates its slots, warnings and OK.
pub fn refresh_gfx_add_dialog(ui: &mut Ui<Msg>, dialog: &mut GfxAddDialog, project: &Project) {
    let trimmed = dialog.id_text.trim();
    let parsed = trimmed.parse::<u32>();
    if dialog.sheet_mode
        && let (Some(template_id), Some(source)) =
            (dialog.template_id, dialog.sheet_source.as_ref())
        && let Ok(id) = parsed
        && id > 0
        && !gfx_entry_id_taken(project, &dialog.file, id)
    {
        let ids = project.gfx_ids(&dialog.file);
        let gfx = gfx_lib::library_number(&dialog.file).and_then(|n| u16::try_from(n).ok());
        dialog.template =
            gfx_sheet::sheet_template(&dialog.file, template_id, id, &ids, &|resource| {
                gfx.and_then(|gfx| source.size(BitmapRef::new(gfx, resource)))
            });
    }
    let rows = dialog.slots.len().max(1);
    let slot_word = |count: usize| if count == 1 { "slot" } else { "slots" };
    let sheet_frames = dialog
        .template
        .as_ref()
        .map_or(0, |template| template.frames.len());
    let (valid, warning) = if dialog.multi_entry {
        match parsed {
            Err(_) => (false, "Enter a whole number entry id.".to_owned()),
            Ok(0) => (false, "Entry id must be at least 1.".to_owned()),
            Ok(start) => {
                let mut problem = None;
                for offset in 0..rows as u32 {
                    let Some(id) = start.checked_add(offset) else {
                        problem = Some("Entry id is too large.".to_owned());
                        break;
                    };
                    if gfx_entry_id_taken(project, &dialog.file, id) {
                        problem = Some(format!("Entry #{id} is already in use."));
                        break;
                    }
                }
                match problem {
                    Some(problem) => (false, problem),
                    None => {
                        dialog.entry_id = start;
                        if rows == 1 {
                            let slots = gfx_entry_slots(&dialog.file, start).len();
                            (
                                true,
                                format!(
                                    "Entry #{start} is available ({slots} {}).",
                                    slot_word(slots)
                                ),
                            )
                        } else {
                            let last = start.saturating_add(rows as u32 - 1);
                            (
                                true,
                                format!("Entries #{start}-#{last} are available ({rows} entries)."),
                            )
                        }
                    }
                }
            }
        }
    } else {
        match parsed {
            Err(_) => (false, "Enter a whole number entry id.".to_owned()),
            Ok(0) => (false, "Entry id must be at least 1.".to_owned()),
            Ok(id) => {
                dialog.entry_id = id;
                if gfx_entry_id_taken(project, &dialog.file, id) {
                    (false, format!("Entry #{id} is already in use."))
                } else if dialog.sheet_mode {
                    let frames = if sheet_frames == 1 { "frame" } else { "frames" };
                    (
                        true,
                        format!("Entry #{id} is available ({sheet_frames} {frames})."),
                    )
                } else {
                    let slots = gfx_entry_slots(&dialog.file, id).len();
                    (
                        true,
                        format!("Entry #{id} is available ({slots} {}).", slot_word(slots)),
                    )
                }
            }
        }
    };
    dialog.id_valid = valid;
    let warning = if !dialog.id_touched && valid {
        if dialog.multi_entry {
            let first = dialog.entry_id;
            let last = first.saturating_add(rows as u32 - 1);
            format!("Using entries #{first}-#{last} (one per file).")
        } else {
            format!("Using entry #{}.", dialog.entry_id)
        }
    } else {
        warning
    };
    ui[dialog.id_warning].set_caption(&warning);
    if dialog.sheet_mode {
        if let Some(label) = dialog.sheet_file_label {
            let caption = dialog
                .sheet_file
                .as_ref()
                .and_then(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "(none)".to_owned());
            ui[label].set_caption(caption);
        }
        let has_template = dialog.template.is_some();
        let (image_ok, mut caption) = if let Some(template) = dialog.template.as_ref() {
            if let Some(prepared) = dialog.sheet_prepared.as_ref() {
                match sheet_add_resources(&dialog.file, template, Some(&prepared.image), false) {
                    Ok(_) => {
                        let warnings = prepared.warnings(None);
                        let text = if warnings.is_empty() {
                            "Ready to add all frames from the image.".to_owned()
                        } else {
                            warnings.join("\n")
                        };
                        (true, text)
                    }
                    Err(error) => (false, error),
                }
            } else {
                let frames = template.frames.len();
                let frame_word = if frames == 1 { "frame" } else { "frames" };
                (
                    false,
                    format!(
                        "Choose one strip or grid image for all {frames} {frame_word}, or create a blank entry from the template."
                    ),
                )
            }
        } else {
            (
                false,
                "No existing sheet in this library can supply a template size.".to_owned(),
            )
        };
        if !valid {
            caption.push_str("\nChoose an available entry id.");
        }
        ui[dialog.warnings_label].set_caption(caption);
        let can_add = valid && has_template && image_ok;
        ui[dialog.ok].set_enabled(can_add);
        if let Some(blank) = dialog.blank_button {
            ui[blank].set_enabled(valid && has_template);
        }
        return;
    }
    if let Ok(id) = parsed
        && id > 0
    {
        if dialog.multi_entry {
            let new_slots: Vec<GfxFrameSlot> = (0..dialog.slots.len())
                .filter_map(|row| {
                    let entry_id = id.checked_add(row as u32)?;
                    let mut slot = gfx_entry_slots(&dialog.file, entry_id).into_iter().next()?;
                    slot.slot = row;
                    slot.name = format!("Entry #{entry_id}");
                    Some(slot)
                })
                .collect();
            if new_slots.len() == dialog.slots.len() {
                for (index, slot) in new_slots.iter().enumerate() {
                    ui[dialog.slot_labels[index]]
                        .set_caption(format!("{} (#{})", slot.name, slot.resource));
                }
                dialog.entry_ids = (0..new_slots.len())
                    .filter_map(|row| id.checked_add(row as u32))
                    .collect();
                dialog.slots = new_slots;
            }
        } else {
            let slots = gfx_entry_slots(&dialog.file, id);
            if slots.len() == dialog.slots.len() {
                for (index, slot) in slots.iter().enumerate() {
                    ui[dialog.slot_labels[index]]
                        .set_caption(format!("{} (#{})", slot.name, slot.resource));
                }
                dialog.entry_ids = vec![id; slots.len()];
                dialog.slots = slots;
            }
        }
    }
    let mut chosen = 0usize;
    for (index, path) in dialog.files.iter().enumerate() {
        let caption = path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "(none)".to_owned());
        if path.is_some() {
            chosen += 1;
        }
        if let Some(label) = dialog.slot_file_labels.get(index) {
            ui[*label].set_caption(caption);
        }
    }
    let all_prepared = !dialog.slots.is_empty()
        && dialog
            .prepared
            .iter()
            .take(dialog.slots.len())
            .all(Option::is_some);
    ui[dialog.ok].set_enabled(valid && all_prepared);
    let mut lines = Vec::new();
    for (index, prepared) in dialog.prepared.iter().enumerate() {
        let Some(prepared) = prepared else {
            continue;
        };
        for warning in prepared.warnings(None) {
            if dialog.slots.len() > 1 || dialog.multi_entry {
                let name = dialog
                    .slots
                    .get(index)
                    .map(|slot| slot.name.as_str())
                    .unwrap_or("Slot");
                lines.push(format!("{name}: {warning}"));
            } else {
                lines.push(warning);
            }
        }
    }
    let caption = if !lines.is_empty() {
        lines.join("\n")
    } else if valid && all_prepared {
        "No problems found.".to_owned()
    } else if !valid {
        "Choose an available entry id.".to_owned()
    } else {
        let total = dialog.slots.len();
        if total > 1 {
            let noun = if total == 1 { "slot" } else { "slots" };
            format!("Choose a file for every slot ({chosen} of {total} {noun} chosen).")
        } else {
            "Choose a file for the entry.".to_owned()
        }
    };
    ui[dialog.warnings_label].set_caption(caption);
}

/// Updates the sheet Add dialog's chosen strip/sheet image after a pick.
pub fn update_gfx_add_sheet_image(
    ui: &mut Ui<Msg>,
    dialog: &mut GfxAddDialog,
    path: PathBuf,
    prepared: GfxPreparedImage,
    project: &Project,
) {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    if let Some(label) = dialog.sheet_file_label {
        ui[label].set_caption(name);
    }
    dialog.sheet_file = Some(path);
    dialog.sheet_prepared = Some(prepared);
    refresh_gfx_add_dialog(ui, dialog, project);
}

/// Updates one Add Entry slot's chosen file label/warnings after a pick.
pub fn update_gfx_add_slot(
    ui: &mut Ui<Msg>,
    dialog: &mut GfxAddDialog,
    slot: usize,
    path: PathBuf,
    prepared: GfxPreparedImage,
    project: &Project,
) {
    if slot >= dialog.slots.len() {
        return;
    }
    if let Some(label) = dialog.slot_file_labels.get(slot) {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().to_string());
        ui[*label].set_caption(name);
    }
    dialog.files[slot] = Some(path);
    dialog.prepared[slot] = Some(prepared);
    refresh_gfx_add_dialog(ui, dialog, project);
}

/// The open D17-style Remove graphics dialog.
#[allow(dead_code)] // usages/links kept for tests
pub struct GfxRemoveDialog {
    pub form: FormId,
    pub file: String,
    pub entry_id: u32,
    pub resources: Vec<u32>,
    pub usages: Vec<GfxUsage>,
    pub links: Vec<Handle<LinkLabel<Msg>>>,
}

/// Shows the D17 Remove dialog: every referencing record/map as a link; nothing
/// cascades.
#[allow(clippy::too_many_arguments)]
pub fn show_gfx_remove_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    file: &str,
    entry_id: u32,
    resources: Vec<u32>,
    usages: Vec<GfxUsage>,
    thumbs: Option<&ThumbService>,
) -> GfxRemoveDialog {
    let display = project.gfx_display_name(file);
    let title = format!("{display} #{entry_id}");
    let width = 620;
    let scroll_height = if usages.is_empty() {
        24
    } else {
        (usages.len() as i32 * 24 + 8).clamp(84, 280)
    };
    let buttons_y = 88 + scroll_height + 10;
    let height = buttons_y + 23 + 32;
    let mut form = ui
        .form()
        .caption(format!("Remove {title}"))
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Gfx(GfxMsg::DialogResult(result)));
    let warning_icon = eostudio::icons::image(eostudio::icons::Icon::Warning);
    form.add(
        Label::new(format!("Remove {title}"))
            .show_accel_char(false)
            .bold(true)
            .image(warning_icon)
            .bounds(12, 12, width - 24, 20),
    );
    let bitmap_count = resources.len();
    let bitmaps = if bitmap_count == 1 {
        "1 bitmap".to_owned()
    } else {
        format!("{bitmap_count} bitmaps")
    };
    let detail = match usages.len() {
        0 => format!("This removes {bitmaps}. Nothing references {title}. You can undo this."),
        1 => format!(
            "This removes {bitmaps}. 1 place will point to a missing graphic. Nothing else is deleted. You can undo this."
        ),
        count => format!(
            "This removes {bitmaps}. {count} places will point to a missing graphic. Nothing else is deleted. You can undo this."
        ),
    };
    form.add(
        Label::new(detail)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 32, width - 24, 36),
    );
    form.add(
        Label::new(format!("References ({})", usages.len()))
            .show_accel_char(false)
            .bounds(12, 68, width - 24, 14),
    );
    let scroll = form.add(ScrollBox::new().bounds(12, 86, width - 24, scroll_height));
    let mut links = Vec::with_capacity(usages.len());
    if usages.is_empty() {
        form.add_to(
            scroll,
            Label::new("No references.")
                .show_accel_char(false)
                .bounds(4, 4, width - 40, 14),
        );
    } else {
        for (row, usage) in usages.iter().enumerate() {
            let caption = usage.label();
            let image = gfx_usage_icon(project, usage, thumbs);
            links.push(
                form.add_to(
                    scroll,
                    LinkLabel::new(caption.clone())
                        .image(image)
                        .text_color(ColorRole::WindowText)
                        .hint(caption)
                        .bounds(4, 4 + row as i32 * 24, width - 44, 18)
                        .on_click(Msg::Gfx(GfxMsg::RemoveOpenReference {
                            table: usage.table.clone(),
                            key: usage.key.clone(),
                            position: usage.position,
                        })),
                ),
            );
        }
    }
    form.add(Button::new("&Remove").modal_result(ModalResult::Ok).bounds(
        width - 12 - 75 - 8 - 78,
        buttons_y,
        75,
        23,
    ));
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, buttons_y, 78, 23),
    );
    GfxRemoveDialog {
        form: form.id(),
        file: file.to_owned(),
        entry_id,
        resources,
        usages,
        links,
    }
}

/// The size-mismatch choice dialog for replacing a sheet frame: Scale,
/// Crop or Pad (or Cancel). The result comes back as
/// [`GfxMsg::SheetFitResult`] so the sheet can finish the pending import.
pub struct GfxSheetFitDialog {
    pub form: FormId,
}

pub fn show_gfx_sheet_fit_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    doc: crate::documents::DocKey,
    title: &str,
    message: &str,
) -> GfxSheetFitDialog {
    let width = 540;
    let lines = message.lines().count().max(1) as i32;
    let text_height = (lines * 16 + 10).clamp(56, 150);
    let height = 12 + text_height + 16 + 23 + 16;
    let doc_d = doc;
    let mut form = ui
        .form()
        .caption(title)
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(move |result| {
            Msg::Gfx(GfxMsg::SheetFitResult {
                doc: doc_d.clone(),
                result,
            })
        });
    form.add(
        Label::new(message)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 12, width - 24, text_height),
    );
    let button_w = 92;
    let gap = 8;
    let total = button_w * 3 + gap * 2;
    let x = (width - total) / 2;
    let y = 12 + text_height + 16;
    form.add(
        Button::new("&Scale")
            .default(true)
            .modal_result(ModalResult::Yes)
            .bounds(x, y, button_w, 23),
    );
    form.add(Button::new("&Crop").modal_result(ModalResult::No).bounds(
        x + button_w + gap,
        y,
        button_w,
        23,
    ));
    form.add(Button::new("&Pad").modal_result(ModalResult::Retry).bounds(
        x + (button_w + gap) * 2,
        y,
        button_w,
        23,
    ));
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, y, 78, 23),
    );
    GfxSheetFitDialog { form: form.id() }
}

/// The active graphics editing dialog.
#[allow(clippy::large_enum_variant)]
pub enum GfxDialog {
    Add(GfxAddDialog),
    Replace(GfxReplaceDialog),
    Remove(GfxRemoveDialog),
    ExportFolder(GfxExportFolderDialog),
    Error(GfxMessageDialog),
}

impl GfxDialog {
    pub fn form(&self) -> FormId {
        match self {
            Self::Add(dialog) => dialog.form,
            Self::Replace(dialog) => dialog.form,
            Self::Remove(dialog) => dialog.form,
            Self::ExportFolder(dialog) => dialog.form,
            Self::Error(dialog) => dialog.form,
        }
    }
}
