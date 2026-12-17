//! Small custom dialogs: the Open Project prompt (path edit, Browse… and recent projects)
//! and the bevel file dialog it opens.

use std::path::{Path, PathBuf};

use bevel::{
    BorderStyle, Button, Edit, FileDialog, FileDialogOptions, FileFilter, FileView, FormId, Handle,
    Image, Label, LinkLabel, ListItem, ListView, ModalResult, ScrollBox, Ui,
};
use eostudio_core::edit::{validate_rename_key_text, validate_rename_map_key_text};
use eostudio_core::index::{MapSite, RefIndex, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::Value;
use eostudio_core::schema::{EO_CHAR_MAX, Role};

use crate::editor::record::format_source_site;
use crate::msg::{Msg, ProjectMsg, TreeMsg};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbService, record_icon};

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
    let mut form = ui
        .form()
        .caption("Open Project")
        .size(580, 340)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Project(ProjectMsg::OpenDialogResult(result)));
    form.add(
        Label::new("Project folder or eostudio.toml:")
            .show_accel_char(false)
            .bounds(12, 12, 300, 14),
    );
    let edit = form.add(
        Edit::new(initial_path)
            .bounds(12, 30, 456, 21)
            .on_change(|text| Msg::Project(ProjectMsg::OpenDialogPath(text))),
    );
    form.add(
        Button::new("&Browse\u{2026}")
            .bounds(476, 29, 92, 23)
            .on_click(Msg::Project(ProjectMsg::OpenDialogBrowse)),
    );
    form.add(
        Label::new("Recent projects:")
            .show_accel_char(false)
            .bounds(12, 62, 200, 14),
    );
    let recent_items: Vec<ListItem> = if recent_projects.is_empty() {
        vec![ListItem::new("(No recent projects)")]
    } else {
        recent_projects
            .iter()
            .map(|path| ListItem::new(path.clone()))
            .collect()
    };
    form.add(
        ListView::new()
            .row_select(!recent_projects.is_empty())
            .show_header(false)
            .column(bevel::Column::new("Project").width(540))
            .items(recent_items)
            .bounds(12, 79, 556, 180)
            .on_change(|row| Msg::Project(ProjectMsg::OpenDialogRecent(row.unwrap_or(usize::MAX))))
            .on_activate(|row| Msg::Project(ProjectMsg::OpenDialogRecentActivate(row))),
    );
    form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(406, 282, 75, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(490, 282, 78, 23),
    );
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
            Self::HelpPage { .. } => "help",
        }
    }

    pub fn key(&self) -> Option<&Key> {
        match self {
            Self::Record { key, .. } | Self::Map { key } => Some(key),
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
    pub target: DeleteTarget,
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
            Self::HelpPage { .. } => "help",
        }
    }

    pub fn key(&self) -> Option<&Key> {
        match self {
            Self::Record { key, .. } | Self::Map { key } => Some(key),
            Self::HelpPage { .. } => None,
        }
    }

    pub fn old_label(&self) -> String {
        match self {
            Self::Record { key, .. } | Self::Map { key } => key.to_string(),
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
}

/// The open New Map width/height dialog.
#[allow(dead_code)] // handles are kept for tests and future focus tweaks
pub struct NewMapDialog {
    pub form: FormId,
    pub width_edit: Handle<Edit<Msg>>,
    pub height_edit: Handle<Edit<Msg>>,
    pub validation: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub width: String,
    pub height: String,
}

pub const DEFAULT_MAP_WIDTH: i32 = 49;
pub const DEFAULT_MAP_HEIGHT: i32 = 49;

fn target_display_name(project: &Project, target: &DeleteTarget) -> String {
    match target {
        DeleteTarget::Record { table, key } => {
            let name = project
                .schema(table)
                .and_then(|schema| {
                    schema
                        .fields
                        .iter()
                        .find(|field| field.role(&Role::Name))
                        .map(|field| field.name.clone())
                })
                .and_then(|field| {
                    project
                        .tables
                        .get(table)
                        .and_then(|records| records.get(key))
                        .and_then(|record| record.get(&field))
                        .and_then(|value| match value {
                            Value::Str(name) if !name.trim().is_empty() => Some(name.clone()),
                            _ => None,
                        })
                });
            name.unwrap_or_else(|| key.to_string())
        }
        DeleteTarget::Map { key } => project
            .maps
            .get(key)
            .map(|map| map.header.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| key.to_string()),
        DeleteTarget::HelpPage { file } => {
            crate::help_doc::help_stem(file).unwrap_or(file).to_owned()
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
        RenameTarget::HelpPage { file } => DeleteTarget::HelpPage { file: file.clone() },
    };
    target_display_name(project, &delete)
}

fn site_tile(project: &Project, site: &Source) -> Option<(i32, i32)> {
    match site {
        Source::Map { key, site } => {
            let map = project.maps.get(key)?;
            match site {
                MapSite::Spawn { index } => map.npcs.get(*index).map(|spawn| (spawn.x, spawn.y)),
                MapSite::Warp { x, y } => Some((*x, *y)),
                MapSite::Chest { index } => map.items.get(*index).map(|item| (item.x, item.y)),
            }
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

/// Shows the D17 delete confirmation dialog: every reference with an icon and
/// a name link, and Delete / Cancel buttons.
pub fn show_delete_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    project: &Project,
    refs: &RefIndex,
    target: DeleteTarget,
    thumbs: Option<&ThumbService>,
) -> DeleteDialog {
    let name = target_display_name(project, &target);
    let help_file = target.help_file().map(str::to_owned);
    let help_links = help_file
        .as_deref()
        .and_then(crate::help_doc::help_stem)
        .map(|stem| crate::help_doc::help_links_to(project, stem))
        .unwrap_or_default();
    let sites: Vec<eostudio_core::index::RefSite> = match target.key() {
        Some(key) => refs.refs_to(target.table(), key).to_vec(),
        None => Vec::new(),
    };
    let count = if help_file.is_some() {
        help_links.len()
    } else {
        sites.len()
    };
    let width = 620;
    let scroll_height = if count == 0 {
        24
    } else {
        (count as i32 * 24 + 8).clamp(84, 280)
    };
    let buttons_y = 88 + scroll_height + 10;
    let height = buttons_y + 23 + 32;
    let mut form = ui
        .form()
        .caption(format!("Delete {}", name))
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::DeleteResult(result)));
    form.add(
        Label::new(format!("Delete {}?", name))
            .show_accel_char(false)
            .bounds(12, 12, width - 24, 16),
    );
    let detail = if help_file.is_some() {
        match count {
            0 => format!("No help page links to {name}."),
            1 => format!(
                "One help page line links to {name}. Nothing else is deleted; that \
                 link becomes dangling and shows in Problems."
            ),
            count => format!(
                "{count} help page lines link to {name}. Nothing else is deleted; \
                 those links become dangling and show in Problems."
            ),
        }
    } else {
        match count {
            0 => format!("Nothing references {name}."),
            1 => format!(
                "{name} is referenced once. Nothing else is deleted; this reference \
                 becomes dangling and shows in Problems."
            ),
            count => format!(
                "{name} is referenced {count} times. Nothing else is deleted; these \
                 references become dangling and show in Problems."
            ),
        }
    };
    form.add(
        Label::new(detail)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 32, width - 24, 36),
    );
    form.add(
        Label::new(if help_file.is_some() {
            format!("Linking pages ({count})")
        } else {
            format!("References ({count})")
        })
        .show_accel_char(false)
        .bounds(12, 68, width - 24, 14),
    );
    let scroll = form.add(ScrollBox::new().bounds(12, 86, width - 24, scroll_height));
    if count == 0 {
        form.add_to(
            scroll,
            Label::new("No references.")
                .show_accel_char(false)
                .bounds(4, 4, width - 40, 14),
        );
    } else if help_file.is_some() {
        let image = table_icon("");
        for (row, link) in help_links.iter().enumerate() {
            let page = crate::help_doc::help_stem(&link.file).unwrap_or(&link.file);
            let caption = format!("{page}:{} \u{2014} {}", link.line, link.text);
            form.add_to(
                scroll,
                LinkLabel::new(caption.clone())
                    .image(image.clone())
                    .hint(caption)
                    .bounds(4, 4 + row as i32 * 24, width - 44, 18)
                    .on_click(Msg::Tree(TreeMsg::DeleteOpenHelp {
                        file: link.file.clone(),
                        line: link.line,
                    })),
            );
        }
    } else {
        for (row, site) in sites.iter().enumerate() {
            let caption = format_source_site(project, site);
            let image = site_icon(project, &site.source, thumbs);
            form.add_to(
                scroll,
                LinkLabel::new(caption.clone())
                    .image(image)
                    .hint(caption)
                    .bounds(4, 4 + row as i32 * 24, width - 44, 18)
                    .on_click(Msg::Tree(TreeMsg::DeleteOpenSource {
                        source: site.source.clone(),
                        tile: site_tile(project, &site.source),
                    })),
            );
        }
    }
    form.add(Button::new("&Delete").modal_result(ModalResult::Ok).bounds(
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
    DeleteDialog {
        form: form.id(),
        target,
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
    let result = match &dialog.target {
        RenameTarget::Record { table, key } => {
            validate_rename_key_text(project, table, key, text).map(|key| key.to_string())
        }
        RenameTarget::Map { key } => {
            validate_rename_map_key_text(project, key, text).map(|key| key.to_string())
        }
        RenameTarget::HelpPage { file } => {
            crate::help_doc::validate_help_page_name(project, Some(file), text)
        }
    };
    match &result {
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
            "Rename Key"
        })
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::RenameKeyResult(result)));
    form.add(
        Label::new(if is_help {
            format!("Rename the help page {}", old)
        } else {
            format!("Rename the key of {} ({})", name, old)
        })
        .show_accel_char(false)
        .bounds(12, 12, width - 24, 16),
    );
    form.add(
        Label::new(if is_help {
            "New page &name:"
        } else {
            "New &key:"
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
            "Name is available."
        } else {
            "Key is available."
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
        Label::new("Create a new EHF help page under client/help/:")
            .show_accel_char(false)
            .bounds(12, 12, width - 24, 16),
    );
    form.add(
        Label::new("Page &name:")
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
        Label::new("Name is available.")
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
    let dialog = NewHelpDialog {
        form: form.id(),
        edit,
        validation,
        ok,
        text: default_name.to_owned(),
    };
    let _ = update_new_help_dialog(ui, &dialog, project, default_name);
    dialog
}

/// Updates the new-map dialog's width/height validation and OK state.
pub fn update_new_map_dialog(
    ui: &mut Ui<Msg>,
    dialog: &NewMapDialog,
    width_text: &str,
    height_text: &str,
) -> Result<(i32, i32), String> {
    let parse = |label: &str, text: &str| -> Result<i32, String> {
        let trimmed = text.trim();
        let value = trimmed
            .parse::<i64>()
            .map_err(|_| format!("{label} must be a whole number from 0 to {EO_CHAR_MAX}"))?;
        if !(0..=EO_CHAR_MAX).contains(&value) {
            return Err(format!(
                "{label} must be a whole number from 0 to {EO_CHAR_MAX}"
            ));
        }
        Ok(value as i32)
    };
    let width = parse("Width", width_text);
    let height = parse("Height", height_text);
    match (width, height) {
        (Ok(width), Ok(height)) => {
            ui[dialog.validation].set_caption(format!(
                "Map size: {} x {} tiles (stored header values).",
                width + 1,
                height + 1
            ));
            ui[dialog.ok].set_enabled(true);
            Ok((width, height))
        }
        (Err(error), _) | (_, Err(error)) => {
            ui[dialog.validation].set_caption(error.clone());
            ui[dialog.ok].set_enabled(false);
            Err(error)
        }
    }
}

/// Shows the New Map width/height dialog. Both values are the EMF header's
/// stored EO-char width/height (`0..=252`, DESIGN §4.5).
pub fn show_new_map_dialog(ui: &mut Ui<Msg>, owner: FormId) -> NewMapDialog {
    let width = 420;
    let height = 212;
    let mut form = ui
        .form()
        .caption("New Map")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Tree(TreeMsg::NewMapResult(result)));
    form.add(
        Label::new("Create an empty map. Width and height are stored header values.")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(12, 12, width - 24, 30),
    );
    form.add(
        Label::new("&Width:")
            .show_accel_char(false)
            .bounds(12, 52, 70, 14),
    );
    let width_edit = form.add(
        Edit::new(DEFAULT_MAP_WIDTH.to_string())
            .max_length(3)
            .bounds(88, 48, 90, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewMapWidth(text))),
    );
    form.add(
        Label::new("&Height:")
            .show_accel_char(false)
            .bounds(198, 52, 70, 14),
    );
    let height_edit = form.add(
        Edit::new(DEFAULT_MAP_HEIGHT.to_string())
            .max_length(3)
            .bounds(274, 48, 90, 21)
            .on_change(|text| Msg::Tree(TreeMsg::NewMapHeight(text))),
    );
    form.add(
        Label::new(format!(
            "Both must be whole numbers from 0 to {EO_CHAR_MAX} (the stored EMF width/height)."
        ))
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(12, 78, width - 24, 30),
    );
    let validation = form.add(
        Label::new(format!(
            "Map size: {} x {} tiles.",
            DEFAULT_MAP_WIDTH + 1,
            DEFAULT_MAP_HEIGHT + 1
        ))
        .show_accel_char(false)
        .bounds(12, 112, width - 24, 30),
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
    form.ui().focus(width_edit);
    let dialog = NewMapDialog {
        form: form.id(),
        width_edit,
        height_edit,
        validation,
        ok,
        width: DEFAULT_MAP_WIDTH.to_string(),
        height: DEFAULT_MAP_HEIGHT.to_string(),
    };
    let _ = update_new_map_dialog(ui, &dialog, &dialog.width, &dialog.height);
    dialog
}
