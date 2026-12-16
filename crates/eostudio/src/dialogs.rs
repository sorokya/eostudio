//! Small custom dialogs: the Open Project prompt (path edit, Browse… and recent projects)
//! and the bevel file dialog it opens.

use std::path::{Path, PathBuf};

use bevel::{
    BorderStyle, Button, Edit, FileDialog, FileDialogOptions, FileFilter, FileView, FormId, Handle,
    Label, ListItem, ListView, ModalResult, Ui,
};

use crate::msg::{Msg, ProjectMsg};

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
