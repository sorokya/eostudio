//! The Git dock panel, Git menu commands and branch dialogs (M10 B, DESIGN.md §6.8).
//!
//! Status and network operations run on bevel background tasks; staging,
//! unstaging and committing are local index operations. The panel is hidden
//! when the project is not inside a repository and offers `git init` through
//! the Git menu instead.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use bevel::{
    Align, Bevel, BorderStyle, Button, Canvas, ComboBox, ComboStyle, Edit, FormId, Handle,
    ImageList, Label, LinkLabel, ListGroup, ListItem, ListView, ListViewStyle, Menu, MenuItem,
    ModalResult, Panel, Point, Tooltip, Ui,
};
use eostudio_core::project::Project;
use eostudio_git::{
    BranchList, FileStatus, GitOutput, GitRepo, PathKind, ProjectPath, StatusKind, map_path,
};

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{GitBranchDialogKind, GitMsg, GitOperation, GitRowAction, Msg};
use crate::shell::status;

const ICON_ITEMS: usize = 0;
const ICON_NPCS: usize = 1;
const ICON_SPELLS: usize = 2;
const ICON_CLASSES: usize = 3;
const ICON_SHOPS: usize = 4;
const ICON_INNS: usize = 5;
const ICON_SKILL_MASTERS: usize = 6;
const ICON_DROPS: usize = 7;
const ICON_TALK: usize = 8;
const ICON_MAPS: usize = 9;
const ICON_QUESTS: usize = 10;
const ICON_GRAPHICS: usize = 11;
const ICON_STRINGS: usize = 12;
const ICON_HELP: usize = 13;
const ICON_SCHEMAS: usize = 14;
const ICON_FORMULAS: usize = 15;
const ICON_DEFAULT: usize = 16;

/// Status and branch information fetched on a background task.
#[derive(Debug, Clone)]
pub struct GitSnapshot {
    pub status: Vec<FileStatus>,
    pub branches: BranchList,
    pub remotes: Vec<String>,
}

/// Handles to the Git panel's widgets.
#[derive(Debug)]
#[allow(dead_code)] // widget handles kept for tests and future wiring
pub struct GitWidgets {
    pub branch_label: Handle<Label>,
    pub branch_combo: Handle<ComboBox<Msg>>,
    pub new_branch_button: Handle<Button<Msg>>,
    pub stage_all_button: Handle<Button<Msg>>,
    pub unstage_all_button: Handle<Button<Msg>>,
    pub pull_button: Handle<Button<Msg>>,
    pub push_button: Handle<Button<Msg>>,
    pub fetch_button: Handle<Button<Msg>>,
    pub refresh_button: Handle<Button<Msg>>,
    pub message_edit: Handle<Edit<Msg>>,
    pub commit_button: Handle<Button<Msg>>,
    pub notice_label: Handle<Label>,
    pub details_link: Handle<LinkLabel<Msg>>,
    pub list: Handle<ListView<Msg>>,
}

/// One changed path shown in the Git panel's grouped list.
#[derive(Debug, Clone)]
#[allow(dead_code)] // mapping retained for tests and later actions
pub struct GitRow {
    pub path: String,
    pub name: String,
    pub status_text: String,
    pub tooltip: String,
    pub icon: usize,
    pub group_rank: u8,
    pub group_title: String,
    pub mapping: ProjectPath,
    pub file: FileStatus,
}

/// The open branch modal dialog (Switch branch or New branch).
#[derive(Debug)]
#[allow(dead_code)] // fields retained for tests and dialog updates
pub struct BranchDialog {
    pub form: FormId,
    pub kind: GitBranchDialogKind,
    pub branches: Vec<String>,
    pub edit: Option<Handle<Edit<Msg>>>,
    pub combo: Option<Handle<ComboBox<Msg>>>,
    pub validation: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub text: String,
    pub selected: Option<usize>,
}

/// App-side state of the Git panel.
#[derive(Debug)]
pub struct GitPanelState {
    pub widgets: GitWidgets,
    pub repo_root: Option<PathBuf>,
    pub not_repo: bool,
    pub git_available: bool,
    pub custom_columns: bool,
    pub remotes: Vec<String>,
    pub status: Vec<FileStatus>,
    pub branches: BranchList,
    pub rows: Vec<GitRow>,
    pub branch_names: Vec<String>,
    pub message: String,
    pub notice: String,
    pub notice_error: bool,
    pub busy: Option<GitOperation>,
    pub refresh_token: u64,
    pub network_token: u64,
    pub status_task: Option<bevel::Task>,
    pub network_task: Option<bevel::Task>,
    pub dialog: Option<BranchDialog>,
}

impl GitPanelState {
    pub fn new(widgets: GitWidgets) -> Self {
        Self {
            widgets,
            repo_root: None,
            not_repo: false,
            git_available: true,
            custom_columns: false,
            remotes: Vec::new(),
            status: Vec::new(),
            branches: BranchList {
                current: None,
                branches: Vec::new(),
            },
            rows: Vec::new(),
            branch_names: Vec::new(),
            message: String::new(),
            notice: String::new(),
            notice_error: false,
            busy: None,
            refresh_token: 0,
            network_token: 0,
            status_task: None,
            network_task: None,
            dialog: None,
        }
    }
}

fn base_images() -> ImageList {
    let mut images = ImageList::new(16, 16);
    for table in [
        "items",
        "npcs",
        "spells",
        "classes",
        "shops",
        "inns",
        "skill_masters",
        "drops",
        "talk",
        "maps",
        "quests",
        "graphics",
        "strings",
        "help",
        "schemas",
        "formulas",
        "",
    ] {
        images.add(&eostudio::table_icons::table_icon(table));
    }
    images
}

fn icon_index(table: &str) -> usize {
    match table {
        "items" => ICON_ITEMS,
        "npcs" => ICON_NPCS,
        "spells" => ICON_SPELLS,
        "classes" => ICON_CLASSES,
        "shops" => ICON_SHOPS,
        "inns" => ICON_INNS,
        "skill_masters" => ICON_SKILL_MASTERS,
        "drops" => ICON_DROPS,
        "talk" => ICON_TALK,
        "maps" => ICON_MAPS,
        "quests" => ICON_QUESTS,
        "graphics" | "gfx" => ICON_GRAPHICS,
        "strings" | "client_strings" => ICON_STRINGS,
        "help" | "help_pages" => ICON_HELP,
        "schemas" | "schema" => ICON_SCHEMAS,
        "formulas" | "formula" => ICON_FORMULAS,
        _ => ICON_DEFAULT,
    }
}

/// Builds the Git panel body: branch and action toolbar, commit box, notice
/// line and grouped changes list.
pub fn build_panel(ui: &mut Ui<Msg>, body: Handle<Panel>) -> GitWidgets {
    let top = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 0, 84),
    );
    let branch_label = ui.add(
        top,
        Label::new("Branch:")
            .show_accel_char(false)
            .bounds(6, 7, 44, 14),
    );
    let branch_combo = ui.add(
        top,
        ComboBox::new()
            .accessible_name("Branch")
            .style(ComboStyle::DropDownList)
            .items(["(no repository)"])
            .selected(0)
            .bounds(52, 2, 140, 22)
            .on_change(|row| Msg::Git(GitMsg::BranchPicked(row))),
    );
    let new_branch_button = ui.add(
        top,
        Button::new("New\u{2026}")
            .image(eostudio::icons::image(eostudio::icons::Icon::GitBranch))
            .hint("Create a new branch")
            .bounds(198, 2, 60, 23)
            .on_click(Msg::Git(GitMsg::ShowBranchDialog(GitBranchDialogKind::New))),
    );
    let stage_all_button = ui.add(
        top,
        Button::new("Stage All")
            .hint("Stage every changed path")
            .bounds(264, 2, 72, 23)
            .on_click(Msg::Git(GitMsg::StageAll)),
    );
    let unstage_all_button = ui.add(
        top,
        Button::new("Unstage All")
            .hint("Unstage every staged path")
            .bounds(342, 2, 82, 23)
            .on_click(Msg::Git(GitMsg::UnstageAll)),
    );
    let pull_button = ui.add(
        top,
        Button::new("Pull")
            .image(eostudio::icons::image(eostudio::icons::Icon::GitPull))
            .hint("Pull changes from the remote")
            .bounds(430, 2, 62, 23)
            .on_click(Msg::Git(GitMsg::Pull)),
    );
    let push_button = ui.add(
        top,
        Button::new("Push")
            .image(eostudio::icons::image(eostudio::icons::Icon::GitPush))
            .hint("Push commits to the remote")
            .bounds(498, 2, 62, 23)
            .on_click(Msg::Git(GitMsg::Push)),
    );
    let fetch_button = ui.add(
        top,
        Button::new("Fetch")
            .image(eostudio::icons::image(eostudio::icons::Icon::GitFetch))
            .hint("Fetch changes from the remote")
            .bounds(566, 2, 62, 23)
            .on_click(Msg::Git(GitMsg::Fetch)),
    );
    let refresh_button = ui.add(
        top,
        Button::new("Refresh")
            .hint("Refresh status and branches")
            .bounds(634, 2, 68, 23)
            .on_click(Msg::Git(GitMsg::Refresh)),
    );
    ui.add(
        top,
        Label::new("Message:")
            .show_accel_char(false)
            .bounds(6, 39, 56, 14),
    );
    let message_edit = ui.add(
        top,
        Edit::new("")
            .accessible_name("Commit message")
            .bounds(64, 33, 380, 22)
            .on_change(|text| Msg::Git(GitMsg::CommitMessage(text))),
    );
    let commit_button = ui.add(
        top,
        Button::new("&Commit")
            .image(eostudio::icons::image(eostudio::icons::Icon::GitCommit))
            .enabled(false)
            .bounds(450, 33, 88, 23)
            .on_click(Msg::Git(GitMsg::Commit)),
    );
    let notice_label = ui.add(
        top,
        Label::new("").show_accel_char(false).bounds(6, 63, 650, 15),
    );
    let details_link = ui.add(
        top,
        LinkLabel::new("Details in Output")
            .visible(false)
            .bounds(662, 62, 130, 16)
            .on_click(Msg::Git(GitMsg::ShowOutput)),
    );
    // A transparent probe fits the two columns to the panel width as docks move.
    ui.add(
        body,
        Canvas::new()
            .align(Align::Client)
            .on_resize(|size| Msg::Git(GitMsg::PanelResized(size.width))),
    );
    let list = ui.add(
        body,
        ListView::new()
            .accessible_name("Changed files")
            .style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .small_images(base_images())
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .align(Align::Client)
            .column(bevel::Column::new("Name").width(560))
            .column(bevel::Column::new("Status").width(240))
            .virtual_rows(0, |_| ListItem::new(""))
            .on_activate(|row| Msg::Git(GitMsg::ActivateRow(row)))
            .on_context_menu(|row, point| Msg::Git(GitMsg::ContextMenu { row, point })),
    );
    GitWidgets {
        branch_label,
        branch_combo,
        new_branch_button,
        stage_all_button,
        unstage_all_button,
        pull_button,
        push_button,
        fetch_button,
        refresh_button,
        message_edit,
        commit_button,
        notice_label,
        details_link,
        list,
    }
}

fn status_kind_label(kind: StatusKind) -> &'static str {
    match kind {
        StatusKind::Added => "Added",
        StatusKind::Modified => "Modified",
        StatusKind::Deleted => "Deleted",
        StatusKind::TypeChanged => "Type changed",
    }
}

fn status_text(file: &FileStatus) -> String {
    if file.conflicted {
        return "Conflicted".to_owned();
    }
    let mut parts = Vec::new();
    if let Some(staged) = file.staged {
        parts.push(format!("{} (staged)", status_kind_label(staged)));
    }
    if let Some(unstaged) = file.unstaged {
        parts.push(format!("{} (unstaged)", status_kind_label(unstaged)));
    }
    if file.untracked {
        parts.push("Untracked".to_owned());
    }
    if parts.is_empty() {
        "Clean".to_owned()
    } else {
        parts.join(", ")
    }
}

fn record_table_rank(table: &str) -> u8 {
    match table {
        "items" => 0,
        "npcs" => 1,
        "spells" => 2,
        "classes" => 3,
        "shops" => 4,
        "inns" => 5,
        "skill_masters" => 6,
        "drops" => 7,
        "talk" => 8,
        _ => 20,
    }
}

fn group_for(mapping: &ProjectPath) -> (u8, String, usize) {
    match mapping.kind {
        PathKind::Record => {
            let table = mapping.table.as_deref().unwrap_or("");
            (
                record_table_rank(table),
                crate::git_diff_doc::table_title(table),
                icon_index(table),
            )
        }
        PathKind::Map => (100, "Maps".to_owned(), ICON_MAPS),
        PathKind::Quest | PathKind::QuestMeta => (110, "Quests".to_owned(), ICON_QUESTS),
        PathKind::Client => (120, "Client text".to_owned(), ICON_STRINGS),
        PathKind::Schema => (130, "Schemas".to_owned(), ICON_SCHEMAS),
        PathKind::Graphics => (140, "Graphics".to_owned(), ICON_GRAPHICS),
        PathKind::Passthrough => (150, "Passthrough".to_owned(), ICON_DEFAULT),
        PathKind::Formulas => (160, "Project".to_owned(), ICON_FORMULAS),
        PathKind::Manifest | PathKind::Lock => (160, "Project".to_owned(), ICON_DEFAULT),
        PathKind::Other => (170, "Other files".to_owned(), ICON_DEFAULT),
    }
}

fn build_rows(project: Option<&Project>, statuses: &[FileStatus]) -> Vec<GitRow> {
    let mut rows = Vec::with_capacity(statuses.len());
    for file in statuses {
        let mapping = map_path(&file.path);
        let (group_rank, group_title, icon) = group_for(&mapping);
        let name = crate::git_diff_doc::path_display_name(project, &file.path);
        let status_text = status_text(file);
        let tooltip = format!("{name}\n{status_text}");
        rows.push(GitRow {
            path: file.path.clone(),
            name,
            status_text,
            tooltip,
            icon,
            group_rank,
            group_title,
            mapping,
            file: file.clone(),
        });
    }
    rows.sort_by(|left, right| {
        left.group_rank
            .cmp(&right.group_rank)
            .then_with(|| left.group_title.cmp(&right.group_title))
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.path.cmp(&right.path))
    });
    rows
}

fn apply_button_state(
    ui: &mut Ui<Msg>,
    button: Handle<Button<Msg>>,
    reason: Option<String>,
    enabled_hint: &str,
) {
    let enabled = reason.is_none();
    ui[button].set_enabled(enabled);
    ui[button].set_hint(reason.unwrap_or_else(|| enabled_hint.to_owned()));
}

fn refresh_git_ui(app: &mut App, ui: &mut Ui<Msg>) {
    let project = app.open.as_ref().map(|open| open.project.as_ref());
    let rows = build_rows(project, &app.git.status);
    let mut groups = Vec::new();
    let mut index = 0;
    while index < rows.len() {
        let rank = rows[index].group_rank;
        let title = rows[index].group_title.clone();
        let start = index;
        while index < rows.len()
            && rows[index].group_rank == rank
            && rows[index].group_title == title
        {
            index += 1;
        }
        let count = index - start;
        groups.push(ListGroup::new(format!("{title} ({count})")).items(count));
    }
    let count = rows.len();
    app.git.rows = rows;
    let widgets = &app.git.widgets;
    let list = widgets.list;
    let branch_combo = widgets.branch_combo;
    let commit_button = widgets.commit_button;
    let stage_all = widgets.stage_all_button;
    let unstage_all = widgets.unstage_all_button;
    let new_branch = widgets.new_branch_button;
    let pull = widgets.pull_button;
    let push = widgets.push_button;
    let fetch = widgets.fetch_button;
    let refresh = widgets.refresh_button;
    let notice_label = widgets.notice_label;
    let details_link = widgets.details_link;
    let message_edit = widgets.message_edit;

    let has_repo = app.git.repo_root.is_some() && !app.git.not_repo;
    let busy = app.git.busy.is_some();
    let names: Vec<String> = app
        .git
        .branches
        .branches
        .iter()
        .map(|branch| branch.name.clone())
        .collect();
    let current = app.git.branches.current.clone();
    if !has_repo {
        ui[branch_combo].set_items(["(no repository)"]);
        ui[branch_combo].select(Some(0));
    } else if names.is_empty() {
        ui[branch_combo].set_items(["(no commits)"]);
        ui[branch_combo].select(Some(0));
    } else {
        let selected = names
            .iter()
            .position(|name| current.as_deref() == Some(name.as_str()))
            .or(Some(0));
        ui[branch_combo].set_items(names.clone());
        ui[branch_combo].select(selected);
    }
    let has_commits = !names.is_empty();
    app.git.branch_names = names;

    let repo_block = if !has_repo {
        Some("No Git repository. Use Git > Initialize Repository first.".to_owned())
    } else if busy {
        Some("A Git operation is running.".to_owned())
    } else {
        None
    };
    let conflict_count = app
        .git
        .status
        .iter()
        .filter(|entry| entry.conflicted)
        .count();
    let has_working = app
        .git
        .status
        .iter()
        .any(|entry| entry.unstaged.is_some() || entry.untracked || entry.conflicted);
    let has_staged = app.git.status.iter().any(|entry| entry.staged.is_some());
    let staged_count = app
        .git
        .status
        .iter()
        .filter(|entry| entry.staged.is_some())
        .count();
    let message_missing = app.git.message.trim().is_empty();

    let commit_reason = repo_block.clone().or_else(|| {
        if conflict_count > 0 {
            Some("Resolve merge conflicts before committing.".to_owned())
        } else if !has_staged {
            Some(if count == 0 {
                "Nothing to commit.".to_owned()
            } else {
                "Stage changes before committing.".to_owned()
            })
        } else if message_missing {
            Some("Enter a commit message.".to_owned())
        } else {
            None
        }
    });
    let stage_reason = repo_block.clone().or_else(|| {
        if has_working {
            None
        } else {
            Some("No unstaged changes.".to_owned())
        }
    });
    let unstage_reason = repo_block.clone().or_else(|| {
        if has_staged {
            None
        } else {
            Some("No staged changes.".to_owned())
        }
    });
    let new_branch_reason = repo_block.clone().or_else(|| {
        if has_commits {
            None
        } else {
            Some("Create an initial commit first.".to_owned())
        }
    });
    let network_reason = repo_block.clone().or_else(|| {
        if !app.git.git_available {
            Some("Git is not installed; pull, push and fetch are unavailable.".to_owned())
        } else if app.git.remotes.is_empty() {
            Some("No remote repository is configured.".to_owned())
        } else if conflict_count > 0 {
            Some("Resolve merge conflicts first.".to_owned())
        } else {
            None
        }
    });
    let refresh_reason = repo_block.clone();

    apply_button_state(
        ui,
        commit_button,
        commit_reason,
        "Commit the staged changes",
    );
    apply_button_state(ui, stage_all, stage_reason, "Stage every changed path");
    apply_button_state(ui, unstage_all, unstage_reason, "Unstage every staged path");
    apply_button_state(ui, new_branch, new_branch_reason, "Create a new branch");
    apply_button_state(
        ui,
        pull,
        network_reason.clone(),
        "Pull changes from the remote",
    );
    apply_button_state(
        ui,
        push,
        network_reason.clone(),
        "Push commits to the remote",
    );
    apply_button_state(ui, fetch, network_reason, "Fetch changes from the remote");
    apply_button_state(ui, refresh, refresh_reason, "Refresh status and branches");

    let branch_reason = if !has_repo {
        Some("No Git repository.".to_owned())
    } else if busy {
        Some("A Git operation is running.".to_owned())
    } else if !has_commits {
        Some("No commits yet.".to_owned())
    } else {
        None
    };
    ui[branch_combo].set_enabled(branch_reason.is_none());
    ui[branch_combo].set_hint(branch_reason.unwrap_or_else(|| "Switch branch".to_owned()));
    ui[message_edit].set_enabled(repo_block.is_none());
    ui[message_edit].set_hint(
        repo_block
            .clone()
            .unwrap_or_else(|| "Type a commit message".to_owned()),
    );
    if ui[message_edit].text() != app.git.message {
        ui[message_edit].set_text(app.git.message.clone());
    }

    let mut notice = if let Some(operation) = app.git.busy {
        format!("Running {}\u{2026}", operation_label(operation))
    } else if !has_repo {
        "No Git repository. Use Git > Initialize Repository to create one.".to_owned()
    } else if !app.git.git_available {
        "Git is not installed; pull, push and fetch are unavailable.".to_owned()
    } else if conflict_count > 0 {
        format!(
            "Merge conflict in {conflict_count} file{}. Resolve conflicts, then stage and commit.",
            if conflict_count == 1 { "" } else { "s" }
        )
    } else if !app.git.notice.is_empty() {
        app.git.notice.clone()
    } else if count == 0 {
        "Working tree clean. Nothing to commit.".to_owned()
    } else if !has_staged {
        format!(
            "{} changed file{}; stage changes to commit.",
            count,
            if count == 1 { "" } else { "s" }
        )
    } else if message_missing {
        format!(
            "{staged_count} staged file{}; enter a commit message.",
            if staged_count == 1 { "" } else { "s" }
        )
    } else {
        format!(
            "Ready to commit {staged_count} staged file{}.",
            if staged_count == 1 { "" } else { "s" }
        )
    };
    if has_repo
        && app.git.git_available
        && app.git.remotes.is_empty()
        && conflict_count == 0
        && !app.git.notice_error
        && app.git.busy.is_none()
        && !notice.to_lowercase().contains("remote")
    {
        if !notice.ends_with(['.', '!', '?']) {
            notice.push('.');
        }
        notice.push_str(" No remote configured.");
    }
    ui[notice_label].set_hint(notice.clone());
    ui[notice_label].set_caption(notice);
    let is_error = app.git.notice_error && has_repo && app.git.git_available && conflict_count == 0;
    ui[notice_label]
        .set_text_color(is_error.then_some(bevel::TextColor::Role(bevel::ColorRole::ErrorText)));
    ui[details_link].set_visible(is_error);

    let selected = ui[list].selection();
    let rows = Arc::new(app.git.rows.clone());
    let closure_rows = rows.clone();
    ui[list].set_virtual_rows(count, move |row| {
        let Some(entry) = closure_rows.get(row) else {
            return ListItem::new("");
        };
        ListItem::new(entry.name.clone())
            .image(entry.icon)
            .subitem(entry.status_text.clone())
            .tooltip(Tooltip::new(entry.tooltip.clone()))
    });
    ui[list].set_groups(groups);
    if let Some(row) = selected.filter(|row| *row < count) {
        ui[list].select(Some(row));
    } else {
        ui[list].select(None);
    }
}

fn operation_label(operation: GitOperation) -> &'static str {
    match operation {
        GitOperation::Pull => "pull",
        GitOperation::Push => "push",
        GitOperation::Fetch => "fetch",
    }
}

fn repo_for_state(app: &App) -> Result<GitRepo, String> {
    let Some(root) = app.git.repo_root.as_ref() else {
        return Err("Not a Git repository".to_owned());
    };
    GitRepo::discover(root).map_err(|error| error.to_string())
}

fn set_notice(app: &mut App, ui: &mut Ui<Msg>, message: String) {
    app.git.notice = message.clone();
    app.git.notice_error = false;
    status::set_message(ui, app.status, message);
}

/// Shows a plain-language error in the panel and logs the raw detail in Output.
fn set_error_notice(app: &mut App, ui: &mut Ui<Msg>, plain: String, detail: String) {
    app.git.notice = plain.clone();
    app.git.notice_error = true;
    app.log_output(ui, detail);
    status::set_message(ui, app.status, plain);
}

/// Turns a raw git/gix error into a short, user-facing sentence with what to do next.
fn plain_git_error(operation: &str, error: &str) -> String {
    let lower = error.to_lowercase();
    if lower.contains("not a git repository") || lower.contains("no repository") {
        return "This folder is not a Git repository.".to_owned();
    }
    if lower.contains("no remote") || lower.contains("no such remote") {
        return "No remote repository is configured.".to_owned();
    }
    if lower.contains("could not resolve host")
        || lower.contains("unable to access")
        || lower.contains("failed to connect")
        || lower.contains("does not appear to be a git repository")
    {
        return "Could not reach the remote repository. Check the network and remote address."
            .to_owned();
    }
    if lower.contains("authentication failed")
        || lower.contains("permission denied")
        || lower.contains("could not read username")
        || lower.contains("terminal prompts disabled")
    {
        return "Authentication failed. Check your Git credentials or SSH key.".to_owned();
    }
    if lower.contains("non-fast-forward")
        || lower.contains("fetch first")
        || lower.contains("rejected")
        || lower.contains("diverg")
    {
        return "The remote has changes you do not have. Pull before pushing.".to_owned();
    }
    if lower.contains("conflict") {
        return "Git stopped because of merge conflicts. Resolve them, then stage and commit."
            .to_owned();
    }
    if lower.contains("uncommitted changes prevent switching") {
        return "Commit or discard your changes before switching branches.".to_owned();
    }
    if lower.contains("no head") || lower.contains("unborn") {
        return "This repository has no commits yet.".to_owned();
    }
    if lower.contains("no such file or directory") && lower.contains("git") {
        return "Git is not installed on this computer.".to_owned();
    }
    format!("Could not {operation}. See Output for details.")
}

/// Starts a background status/branch refresh.
pub(crate) fn refresh_git(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(root) = app.git.repo_root.clone() else {
        return;
    };
    app.git.refresh_token = app.git.refresh_token.wrapping_add(1);
    let token = app.git.refresh_token;
    if let Some(task) = app.git.status_task.take() {
        task.abort();
    }
    let task = ui.spawn(async move {
        let result = (|| -> Result<GitSnapshot, String> {
            let repo = GitRepo::discover(&root).map_err(|error| error.to_string())?;
            let status = repo.status().map_err(|error| error.to_string())?;
            let branches = repo.branches().map_err(|error| error.to_string())?;
            let remotes = repo.remotes();
            Ok(GitSnapshot {
                status,
                branches,
                remotes,
            })
        })();
        Msg::Git(GitMsg::StatusReady { token, result })
    });
    app.git.status_task = Some(task);
}

/// Called when a project finished loading: shows the Git panel in a repository
/// and hides it otherwise.
pub(crate) fn project_opened(app: &mut App, ui: &mut Ui<Msg>, path: &Path) {
    close_branch_dialog(app, ui);
    app.git.status.clear();
    app.git.rows.clear();
    app.git.remotes.clear();
    app.git.notice.clear();
    app.git.notice_error = false;
    app.git.git_available = crate::dialogs::new_project::git_available();
    app.git.branches = BranchList {
        current: None,
        branches: Vec::new(),
    };
    app.git.branch_names.clear();
    match GitRepo::discover(path) {
        Ok(repo) => {
            app.git.repo_root = Some(repo.root().to_path_buf());
            app.git.not_repo = false;
            app.git.remotes = repo.remotes();
            // Restore the project's saved Git layout: docked, pinned, floating,
            // auto-hidden or closed. Only show it for layouts that never named it
            // (for example an older settings file) or when there is no layout yet.
            let layout = app
                .settings
                .layout_for(app.current_project_key.as_deref())
                .and_then(|text| bevel::DockLayout::load(text).ok());
            let names_git = layout.as_ref().is_some_and(|layout| {
                layout
                    .panels
                    .iter()
                    .any(|panel| panel.id == crate::shell::dock::GIT_ID)
            });
            if !names_git {
                ui.show_panel(app.git_panel);
            }
            // Give the Git panel room for the grouped list when the user has no
            // saved layout yet.
            let git_height = crate::shell::dock::bottom_panel_height(ui, app.dock, 23, 150, 220);
            if layout.is_none()
                && let Some(mut layout) = ui.dock_layout(app.dock)
                && layout.sizes.bottom < git_height
            {
                layout.sizes.bottom = git_height;
                ui.apply_dock_layout(app.dock, &layout);
            }
            refresh_git_ui(app, ui);
            refresh_git(app, ui);
        }
        Err(_) => {
            app.git.repo_root = None;
            app.git.not_repo = true;
            // Keep the panel visible as a tab so it can explain why Git is
            // unavailable instead of silently disappearing (without hiding the
            // Problems panel that reports the newly loaded project).
            ui.show_panel(app.git_panel);
            refresh_git_ui(app, ui);
        }
    }
}

/// Called when the project closes or at startup: cancels tasks and hides Git.
pub(crate) fn project_closed(app: &mut App, ui: &mut Ui<Msg>) {
    if let Some(task) = app.git.status_task.take() {
        task.abort();
    }
    if let Some(task) = app.git.network_task.take() {
        task.abort();
    }
    close_branch_dialog(app, ui);
    app.git.refresh_token = app.git.refresh_token.wrapping_add(1);
    app.git.network_token = app.git.network_token.wrapping_add(1);
    app.git.repo_root = None;
    app.git.not_repo = false;
    app.git.remotes.clear();
    app.git.notice_error = false;
    app.git.status.clear();
    app.git.rows.clear();
    app.git.branches = BranchList {
        current: None,
        branches: Vec::new(),
    };
    app.git.branch_names.clear();
    app.git.busy = None;
    app.git.notice.clear();
    app.git.message.clear();
    ui.close_panel(app.git_panel);
    refresh_git_ui(app, ui);
}

/// Refreshes after a successful project save.
pub(crate) fn refresh_after_save(app: &mut App, ui: &mut Ui<Msg>) {
    if app.git.repo_root.is_some() {
        refresh_git(app, ui);
    }
}

/// Refreshes when keyboard focus enters the Git panel.
pub(crate) fn focus_changed(app: &mut App, ui: &mut Ui<Msg>, new: Option<bevel::WidgetId>) {
    let Some(new) = new else {
        return;
    };
    let widgets = &app.git.widgets;
    let in_git = [
        widgets.list.id(),
        widgets.message_edit.id(),
        widgets.branch_combo.id(),
    ]
    .contains(&new);
    if in_git && app.git.repo_root.is_some() {
        refresh_git(app, ui);
    }
}

/// Handles all Git messages (panel, menu, dialogs and diff documents).
pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: GitMsg) {
    if crate::git_diff_doc::handle_message(app, ui, message.clone()) {
        return;
    }
    match message {
        GitMsg::Refresh => {
            refresh_git(app, ui);
        }
        GitMsg::StatusReady { token, result } => {
            if token != app.git.refresh_token {
                return;
            }
            app.git.status_task = None;
            match result {
                Ok(snapshot) => {
                    app.git.status = snapshot.status;
                    app.git.branches = snapshot.branches;
                    app.git.remotes = snapshot.remotes;
                }
                Err(error) => {
                    let plain = plain_git_error("read Git status", &error);
                    set_error_notice(app, ui, plain, format!("Git status failed: {error}"));
                }
            }
            refresh_git_ui(app, ui);
        }
        GitMsg::Stage { path } => {
            stage_paths(app, ui, &[path]);
        }
        GitMsg::StageAll => {
            let paths: Vec<String> = app
                .git
                .status
                .iter()
                .filter(|entry| entry.unstaged.is_some() || entry.untracked || entry.conflicted)
                .map(|entry| entry.path.clone())
                .collect();
            stage_paths(app, ui, &paths);
        }
        GitMsg::Unstage { path } => {
            unstage_paths(app, ui, &[path]);
        }
        GitMsg::UnstageAll => {
            let paths: Vec<String> = app
                .git
                .status
                .iter()
                .filter(|entry| entry.staged.is_some())
                .map(|entry| entry.path.clone())
                .collect();
            unstage_paths(app, ui, &paths);
        }
        GitMsg::CommitMessage(text) => {
            app.git.message = text;
            refresh_git_ui(app, ui);
        }
        GitMsg::Commit => commit(app, ui),
        GitMsg::BranchPicked(row) => {
            let Some(row) = row else {
                return;
            };
            let Some(name) = app.git.branch_names.get(row).cloned() else {
                return;
            };
            if app.git.branches.current.as_deref() == Some(name.as_str()) {
                return;
            }
            switch_branch(app, ui, &name);
        }
        GitMsg::SwitchBranch { name } => switch_branch(app, ui, &name),
        GitMsg::CreateBranch { name } => create_branch(app, ui, &name),
        GitMsg::OpenDiff { path } => {
            open_working_diff(app, ui, &path);
        }
        GitMsg::ActivateRow(row) => {
            let Some(entry) = app.git.rows.get(row).cloned() else {
                return;
            };
            open_working_diff(app, ui, &entry.path);
        }
        GitMsg::ContextMenu { row, point } => row_context_menu(app, ui, row, point),
        GitMsg::RowAction { row, action } => {
            let Some(entry) = app.git.rows.get(row).cloned() else {
                return;
            };
            match action {
                GitRowAction::Diff => open_working_diff(app, ui, &entry.path),
                GitRowAction::Stage => stage_paths(app, ui, &[entry.path]),
                GitRowAction::Unstage => unstage_paths(app, ui, &[entry.path]),
                GitRowAction::History => {
                    open_history(app, ui, Some(entry.path));
                }
            }
        }
        GitMsg::OpenHistory { path } => open_history(app, ui, path),
        GitMsg::Pull => start_network(app, ui, GitOperation::Pull),
        GitMsg::Push => start_network(app, ui, GitOperation::Push),
        GitMsg::Fetch => start_network(app, ui, GitOperation::Fetch),
        GitMsg::NetworkDone {
            token,
            operation,
            result,
        } => {
            if token != app.git.network_token {
                return;
            }
            app.git.network_task = None;
            app.git.busy = None;
            match result {
                Ok(output) => {
                    let done = format!("git {} complete", operation_label(operation));
                    app.log_output(ui, done);
                    for line in output.lines {
                        app.log_output(ui, line);
                    }
                    let plain = match operation {
                        GitOperation::Pull => "Pulled from the remote.".to_owned(),
                        GitOperation::Push => "Pushed to the remote.".to_owned(),
                        GitOperation::Fetch => "Fetched from the remote.".to_owned(),
                    };
                    app.git.notice = plain.clone();
                    app.git.notice_error = false;
                    status::set_message(ui, app.status, plain);
                }
                Err(error) => {
                    let op = operation_label(operation);
                    let plain = plain_git_error(op, &error);
                    set_error_notice(app, ui, plain, format!("git {op} failed: {error}"));
                }
            }
            refresh_git_ui(app, ui);
            refresh_git(app, ui);
        }
        GitMsg::ShowOutput => {
            ui.show_panel(app.output_panel);
            ui.activate_panel(app.output_panel);
            app.refresh_view_checks(ui);
        }
        GitMsg::PanelResized(width) => {
            if app.git.custom_columns {
                return;
            }
            let list = app.git.widgets.list;
            let mut display_rows = app.git.rows.len();
            let mut previous: Option<(u8, &str)> = None;
            for row in &app.git.rows {
                let key = (row.group_rank, row.group_title.as_str());
                if previous != Some(key) {
                    display_rows += 1;
                    previous = Some(key);
                }
            }
            let inner =
                crate::list_style::report_usable_width(ui, list, width, display_rows).max(200);
            let status_w = (inner / 3).clamp(110, 360);
            let name_w = (inner - status_w).max(120);
            ui[list].set_column_width(0, name_w);
            ui[list].set_column_width(1, status_w);
        }
        #[cfg(test)]
        GitMsg::TestGitAvailable(available) => {
            app.git.git_available = available;
            app.git.notice.clear();
            app.git.notice_error = false;
            refresh_git_ui(app, ui);
        }
        GitMsg::ShowBranchDialog(kind) => show_branch_dialog(app, ui, kind),
        GitMsg::BranchDialogText(text) => {
            if let Some(dialog) = app.git.dialog.as_mut() {
                dialog.text = text;
                let (ok, validation, branches) =
                    (dialog.ok, dialog.validation, dialog.branches.clone());
                let text = dialog.text.clone();
                let result = validate_new_branch(&text, &branches);
                match &result {
                    Ok(_) => {
                        ui[validation].set_caption("Branch name is available.");
                        ui[ok].set_enabled(true);
                    }
                    Err(message) => {
                        ui[validation].set_caption(message.clone());
                        ui[ok].set_enabled(false);
                    }
                }
            }
        }
        GitMsg::BranchDialogSelect(row) => {
            if let Some(dialog) = app.git.dialog.as_mut() {
                dialog.selected = row;
            }
        }
        GitMsg::BranchDialogResult { kind, result } => {
            finish_branch_dialog(app, ui, kind, result);
        }
        GitMsg::InitRepository => initialize_repository(app, ui),
        GitMsg::DiffScroll { .. }
        | GitMsg::DiffResize { .. }
        | GitMsg::DiffMapSide { .. }
        | GitMsg::DiffMapMouse { .. }
        | GitMsg::DiffMapKey { .. }
        | GitMsg::DiffMapResize { .. }
        | GitMsg::DiffMapZoom { .. }
        | GitMsg::HistoryActivate { .. }
        | GitMsg::HistoryResize { .. } => {}
    }
}

fn open_working_diff(app: &mut App, ui: &mut Ui<Msg>, path: &str) {
    app.open_document(
        DocKey::GitDiff {
            path: path.to_owned(),
            from: Some("HEAD".to_owned()),
            to: None,
        },
        ui,
    );
}

fn stage_paths(app: &mut App, ui: &mut Ui<Msg>, paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let result = repo_for_state(app).and_then(|repo| {
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        repo.stage(&refs).map_err(|error| error.to_string())
    });
    match result {
        Ok(()) => {
            let message = if paths.len() == 1 {
                format!(
                    "Staged {}",
                    crate::git_diff_doc::path_display_name(
                        app.open.as_ref().map(|open| open.project.as_ref()),
                        &paths[0]
                    )
                )
            } else {
                format!("Staged {} paths", paths.len())
            };
            app.log_output(ui, message.clone());
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
            refresh_git(app, ui);
        }
        Err(error) => {
            let plain = plain_git_error("stage changes", &error);
            set_error_notice(app, ui, plain, format!("Git stage failed: {error}"));
            refresh_git_ui(app, ui);
        }
    }
}

fn unstage_paths(app: &mut App, ui: &mut Ui<Msg>, paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let result = repo_for_state(app).and_then(|repo| {
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        repo.unstage(&refs).map_err(|error| error.to_string())
    });
    match result {
        Ok(()) => {
            let message = if paths.len() == 1 {
                format!(
                    "Unstaged {}",
                    crate::git_diff_doc::path_display_name(
                        app.open.as_ref().map(|open| open.project.as_ref()),
                        &paths[0]
                    )
                )
            } else {
                format!("Unstaged {} paths", paths.len())
            };
            app.log_output(ui, message.clone());
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
            refresh_git(app, ui);
        }
        Err(error) => {
            let plain = plain_git_error("unstage changes", &error);
            set_error_notice(app, ui, plain, format!("Git unstage failed: {error}"));
            refresh_git_ui(app, ui);
        }
    }
}

fn commit(app: &mut App, ui: &mut Ui<Msg>) {
    let message = app.git.message.trim().to_owned();
    if message.is_empty() {
        set_notice(app, ui, "Enter a commit message first".to_owned());
        return;
    }
    let result =
        repo_for_state(app).and_then(|repo| repo.commit(&message).map_err(|e| e.to_string()));
    match result {
        Ok(info) => {
            let notice = format!("Committed {} {}", info.short_id, info.summary);
            app.git.message.clear();
            let edit = app.git.widgets.message_edit;
            ui[edit].set_text("");
            app.log_output(ui, notice.clone());
            app.git.notice = notice.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, notice);
            refresh_git(app, ui);
        }
        Err(error) => {
            let plain = plain_git_error("commit changes", &error);
            set_error_notice(app, ui, plain, format!("Git commit failed: {error}"));
            refresh_git_ui(app, ui);
        }
    }
}

fn switch_branch(app: &mut App, ui: &mut Ui<Msg>, name: &str) {
    let result =
        repo_for_state(app).and_then(|repo| repo.switch_branch(name).map_err(|e| e.to_string()));
    match result {
        Ok(()) => {
            let message = format!("Switched to branch {name}");
            app.log_output(ui, message.clone());
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
            refresh_git(app, ui);
        }
        Err(error) => {
            let reason = plain_git_error("switch branches", &error);
            let message = format!("Cannot switch branch: {reason}");
            set_error_notice(app, ui, message, format!("Cannot switch branch: {error}"));
            refresh_git_ui(app, ui);
        }
    }
}

fn create_branch(app: &mut App, ui: &mut Ui<Msg>, name: &str) {
    let result =
        repo_for_state(app).and_then(|repo| repo.create_branch(name).map_err(|e| e.to_string()));
    match result {
        Ok(info) => {
            let message = format!("Created branch {}", info.name);
            app.log_output(ui, message.clone());
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
            refresh_git(app, ui);
        }
        Err(error) => {
            let plain = plain_git_error("create a branch", &error);
            set_error_notice(
                app,
                ui,
                format!("Could not create branch: {plain}"),
                format!("Could not create branch: {error}"),
            );
            refresh_git_ui(app, ui);
        }
    }
}

fn start_network(app: &mut App, ui: &mut Ui<Msg>, operation: GitOperation) {
    let Some(root) = app.git.repo_root.clone() else {
        set_notice(
            app,
            ui,
            "No Git repository. Use Git > Initialize Repository first.".to_owned(),
        );
        return;
    };
    if !app.git.git_available {
        set_error_notice(
            app,
            ui,
            "Git is not installed; pull, push and fetch are unavailable.".to_owned(),
            "Git network operation skipped: system git was not found on PATH".to_owned(),
        );
        refresh_git_ui(app, ui);
        return;
    }
    if app.git.remotes.is_empty() {
        set_error_notice(
            app,
            ui,
            format!(
                "Could not {}: no remote repository is configured.",
                operation_label(operation)
            ),
            format!(
                "Git {} skipped: no remote configured",
                operation_label(operation)
            ),
        );
        refresh_git_ui(app, ui);
        return;
    }
    if app.git.busy.is_some() {
        set_notice(app, ui, "A Git operation is already running".to_owned());
        return;
    }
    app.git.network_token = app.git.network_token.wrapping_add(1);
    let token = app.git.network_token;
    app.git.busy = Some(operation);
    if let Some(task) = app.git.network_task.take() {
        task.abort();
    }
    let task = ui.spawn(async move {
        let result = (|| -> Result<GitOutput, String> {
            let repo = GitRepo::discover(&root).map_err(|error| error.to_string())?;
            let output = match operation {
                GitOperation::Pull => repo.pull(None, None),
                GitOperation::Push => repo.push(None, None),
                GitOperation::Fetch => repo.fetch(None),
            };
            output.map_err(|error| error.to_string())
        })();
        Msg::Git(GitMsg::NetworkDone {
            token,
            operation,
            result,
        })
    });
    app.git.network_task = Some(task);
    refresh_git_ui(app, ui);
}

fn row_context_menu(app: &mut App, ui: &mut Ui<Msg>, row: usize, point: Point) {
    let Some(entry) = app.git.rows.get(row).cloned() else {
        return;
    };
    let list = app.git.widgets.list;
    let Some(rect) = ui.widget_rect(list) else {
        return;
    };
    let Some(origin) = ui.form_client_origin(app.form) else {
        return;
    };
    let client = Point::new(rect.x - origin.x + point.x, rect.y - origin.y + point.y);
    ui[list].select(Some(row));
    let stage = entry.file.unstaged.is_some() || entry.file.untracked || entry.file.conflicted;
    let unstage = entry.file.staged.is_some();
    let action = |caption: &str, action: GitRowAction, enabled: bool| {
        MenuItem::new(caption)
            .enabled(enabled)
            .on_click(Msg::Git(GitMsg::RowAction { row, action }))
    };
    let menu = Menu::new()
        .item(action("Open &Diff", GitRowAction::Diff, true))
        .separator()
        .item(action("&Stage", GitRowAction::Stage, stage))
        .item(action("&Unstage", GitRowAction::Unstage, unstage))
        .separator()
        .item(action("Git &History", GitRowAction::History, true));
    ui.popup_menu(app.form, menu, client);
}

/// Opens repository history or one path's history.
pub(crate) fn open_history(app: &mut App, ui: &mut Ui<Msg>, path: Option<String>) {
    if app.open.is_none() {
        return;
    }
    if app.git.repo_root.is_none() {
        status::set_message(ui, app.status, "No Git repository in this project");
        return;
    }
    app.open_document(DocKey::GitHistory { path }, ui);
}

/// Opens history for a project-tree node key.
pub(crate) fn open_history_for_node(app: &mut App, ui: &mut Ui<Msg>, node_key: &str) {
    let Some(project) = app.open.as_ref().map(|open| open.project.as_ref()) else {
        return;
    };
    let Some(path) = crate::git_diff_doc::history_path_for_node(project, node_key) else {
        status::set_message(ui, app.status, "This item has no single history path");
        return;
    };
    if app.git.repo_root.is_none() {
        status::set_message(ui, app.status, "No Git repository in this project");
        return;
    }
    app.open_document(DocKey::GitHistory { path: Some(path) }, ui);
}

/// Form-level right-click hook: offers Git History over an open record editor.
pub(crate) fn editor_context_menu(app: &mut App, ui: &mut Ui<Msg>, point: Point) -> bool {
    let Some((table, key)) = crate::git_diff_doc::editor_contains_point(app, ui, point) else {
        return false;
    };
    let path = crate::git_diff_doc::record_path(&table, &key);
    let menu = Menu::new().item(
        MenuItem::new("Git &History").on_click(Msg::Git(GitMsg::OpenHistory { path: Some(path) })),
    );
    ui.popup_menu(app.form, menu, point);
    true
}

/// Git > Commit: shows the panel and focuses the commit message box.
pub(crate) fn menu_commit(app: &mut App, ui: &mut Ui<Msg>) {
    if app.git.repo_root.is_none() {
        return;
    }
    ui.show_panel(app.git_panel);
    ui.activate_panel(app.git_panel);
    ui.focus(app.git.widgets.message_edit);
    status::set_message(ui, app.status, "Enter a commit message and click Commit");
}

/// Git > Pull / Push / Fetch.
pub(crate) fn menu_network(app: &mut App, ui: &mut Ui<Msg>, operation: GitOperation) {
    if app.git.repo_root.is_none() {
        return;
    }
    start_network(app, ui, operation);
}

/// Git > Switch branch... / New branch... and the panel's New button.
pub(crate) fn show_branch_dialog(app: &mut App, ui: &mut Ui<Msg>, kind: GitBranchDialogKind) {
    if app.git.repo_root.is_none() {
        return;
    }
    close_branch_dialog(app, ui);
    let branches: Vec<String> = app
        .git
        .branches
        .branches
        .iter()
        .map(|branch| branch.name.clone())
        .collect();
    let current = app.git.branches.current.clone();
    let width = 400;
    let height = 176;
    match kind {
        GitBranchDialogKind::Switch => {
            let others: Vec<String> = branches
                .into_iter()
                .filter(|name| Some(name.as_str()) != current.as_deref())
                .collect();
            let mut form = ui
                .form()
                .caption("Switch Branch")
                .size(width, height)
                .border(BorderStyle::Dialog)
                .modal(app.form)
                .centered()
                .on_result(|result| {
                    Msg::Git(GitMsg::BranchDialogResult {
                        kind: GitBranchDialogKind::Switch,
                        result,
                    })
                });
            form.add(
                Label::new("Switch to Branch:")
                    .show_accel_char(false)
                    .bounds(12, 14, width - 24, 14),
            );
            let combo = form.add(
                ComboBox::new()
                    .style(ComboStyle::DropDownList)
                    .items(others.clone())
                    .selected(0)
                    .enabled(!others.is_empty())
                    .bounds(12, 34, width - 24, 22)
                    .on_change(|row| Msg::Git(GitMsg::BranchDialogSelect(row))),
            );
            let validation_text = if others.is_empty() {
                "There is no other local branch to switch to."
            } else {
                "Uncommitted changes may prevent switching."
            };
            let validation = form.add(Label::new(validation_text).show_accel_char(false).bounds(
                12,
                70,
                width - 24,
                30,
            ));
            let ok = form.add(
                Button::new("&OK")
                    .default(true)
                    .modal_result(ModalResult::Ok)
                    .enabled(!others.is_empty())
                    .bounds(width - 12 - 75 - 8 - 78, height - 30 - 23, 75, 23),
            );
            form.add(
                Button::new("Cancel")
                    .cancel(true)
                    .modal_result(ModalResult::Cancel)
                    .bounds(width - 12 - 78, height - 30 - 23, 78, 23),
            );
            form.ui().focus(combo);
            app.git.dialog = Some(BranchDialog {
                form: form.id(),
                kind,
                branches: others,
                edit: None,
                combo: Some(combo),
                validation,
                ok,
                text: String::new(),
                selected: if app
                    .git
                    .branches
                    .branches
                    .iter()
                    .any(|branch| Some(branch.name.as_str()) != current.as_deref())
                {
                    Some(0)
                } else {
                    None
                },
            });
        }
        GitBranchDialogKind::New => {
            let mut form = ui
                .form()
                .caption("New Branch")
                .size(width, height)
                .border(BorderStyle::Dialog)
                .modal(app.form)
                .centered()
                .on_result(|result| {
                    Msg::Git(GitMsg::BranchDialogResult {
                        kind: GitBranchDialogKind::New,
                        result,
                    })
                });
            form.add(
                Label::new("New Branch Name (Created at the Current Commit):")
                    .show_accel_char(false)
                    .bounds(12, 14, width - 24, 14),
            );
            let edit = form.add(
                Edit::new("")
                    .max_length(80)
                    .bounds(12, 34, width - 24, 22)
                    .on_change(|text| Msg::Git(GitMsg::BranchDialogText(text))),
            );
            let validation = form.add(
                Label::new("Choose a short name for the new branch.")
                    .show_accel_char(false)
                    .bounds(12, 70, width - 24, 30),
            );
            let ok = form.add(
                Button::new("&OK")
                    .default(true)
                    .modal_result(ModalResult::Ok)
                    .enabled(false)
                    .bounds(width - 12 - 75 - 8 - 78, height - 30 - 23, 75, 23),
            );
            form.add(
                Button::new("Cancel")
                    .cancel(true)
                    .modal_result(ModalResult::Cancel)
                    .bounds(width - 12 - 78, height - 30 - 23, 78, 23),
            );
            form.ui().focus(edit);
            app.git.dialog = Some(BranchDialog {
                form: form.id(),
                kind,
                branches,
                edit: Some(edit),
                combo: None,
                validation,
                ok,
                text: String::new(),
                selected: None,
            });
        }
    }
}

fn validate_new_branch(text: &str, branches: &[String]) -> Result<String, String> {
    let name = text.trim();
    if name.is_empty() {
        return Err("Enter a branch name.".to_owned());
    }
    if name.starts_with('-') || name.starts_with('/') || name.ends_with('/') {
        return Err("A branch name cannot start with '-' or '/' or end with '/'.".to_owned());
    }
    if name.contains("..")
        || name.contains("//")
        || name.contains(' ')
        || name.contains('~')
        || name.contains('^')
        || name.contains(':')
        || name.contains('?')
        || name.contains('*')
        || name.contains('[')
        || name.contains('\\')
        || name.contains('@')
    {
        return Err("The branch name contains characters git does not allow.".to_owned());
    }
    if branches.iter().any(|branch| branch == name) {
        return Err(format!("A branch named {name} already exists."));
    }
    Ok(name.to_owned())
}

fn finish_branch_dialog(
    app: &mut App,
    ui: &mut Ui<Msg>,
    kind: GitBranchDialogKind,
    result: ModalResult,
) {
    let Some(dialog) = app.git.dialog.take() else {
        return;
    };
    ui.close(dialog.form);
    if result != ModalResult::Ok {
        return;
    }
    match kind {
        GitBranchDialogKind::Switch => {
            let Some(row) = dialog.selected else {
                return;
            };
            let Some(name) = dialog.branches.get(row).cloned() else {
                return;
            };
            switch_branch(app, ui, &name);
        }
        GitBranchDialogKind::New => {
            let text = dialog.text.trim().to_owned();
            if let Err(message) = validate_new_branch(&text, &dialog.branches) {
                set_notice(app, ui, message);
                return;
            }
            create_branch(app, ui, &text);
        }
    }
}

fn close_branch_dialog(app: &mut App, ui: &mut Ui<Msg>) {
    if let Some(dialog) = app.git.dialog.take() {
        ui.close(dialog.form);
    }
}

/// Git > Initialize Repository: runs `git init` through the system git binary.
pub(crate) fn initialize_repository(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(root) = app.open.as_ref().map(|open| open.path.clone()) else {
        return;
    };
    let output = Command::new("git")
        .arg("-C")
        .arg(&root)
        .arg("init")
        .output();
    match output {
        Ok(output) if output.status.success() => {
            for line in String::from_utf8_lossy(&output.stdout)
                .lines()
                .chain(String::from_utf8_lossy(&output.stderr).lines())
            {
                let line = line.trim_end();
                if !line.is_empty() {
                    app.log_output(ui, line.to_owned());
                }
            }
            match GitRepo::discover(&root) {
                Ok(repo) => {
                    app.git.repo_root = Some(repo.root().to_path_buf());
                    app.git.not_repo = false;
                    app.git.git_available = true;
                    app.git.remotes = repo.remotes();
                    app.git.notice.clear();
                    app.git.notice_error = false;
                    ui.show_panel(app.git_panel);
                    refresh_git_ui(app, ui);
                    refresh_git(app, ui);
                    set_notice(app, ui, "Initialized Git repository".to_owned());
                }
                Err(error) => {
                    set_error_notice(
                        app,
                        ui,
                        "Git repository was created, but could not be opened.".to_owned(),
                        format!("git init failed: {error}"),
                    );
                    refresh_git_ui(app, ui);
                }
            }
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            set_error_notice(
                app,
                ui,
                "Could not initialize a Git repository. See Output for details.".to_owned(),
                format!("git init failed: {stderr}"),
            );
            refresh_git_ui(app, ui);
        }
        Err(error) => {
            app.git.git_available = false;
            set_error_notice(
                app,
                ui,
                "Git is not installed on this computer.".to_owned(),
                format!("Could not run git: {error}"),
            );
            refresh_git_ui(app, ui);
        }
    }
    app.refresh_commands(ui);
}
