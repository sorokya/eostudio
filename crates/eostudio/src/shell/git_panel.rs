//! The Git dock panel, Git menu commands and branch dialogs (M10 B, DESIGN.md §6.8).
//!
//! Status and network operations run on bevel background tasks; staging,
//! unstaging and committing are local index operations. The panel is hidden
//! when the project is not inside a repository and offers `git init` through
//! the Git menu instead.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevel::{
    Align, Bevel, BorderStyle, Button, Canvas, ComboBox, ComboStyle, Edit, FormId, Handle,
    ImageList, Label, LinkLabel, ListGroup, ListItem, ListView, ListViewStyle, Menu, MenuItem,
    ModalResult, Panel, Point, Tooltip, Ui,
};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_git::{
    BranchList, ConflictKind, ConflictSide, FileStatus, GitOutput, GitRepo, PathKind, ProjectPath,
    RepoOperation, StageOutcome, StatusKind, map_path,
};

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{GitBranchDialogKind, GitConfirmKind, GitMsg, GitOperation, GitRowAction, Msg};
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
    pub operation: RepoOperation,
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
    pub abort_merge_button: Handle<Button<Msg>>,
    pub use_mine_all_button: Handle<Button<Msg>>,
    pub use_theirs_all_button: Handle<Button<Msg>>,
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

/// What a Git confirmation dialog is being used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitConfirmPurpose {
    /// Ask Save / Discard Changes / Cancel before a reloading action.
    RunAction,
    /// Final Discard Changes or Abort Merge confirmation.
    ConfirmAction,
    /// Commit prompt: Save and Commit / Commit Without Saving / Cancel.
    Commit,
    /// Pull finished while edits are unsaved: Keep My Edits / Reload from Disk.
    PullFinished,
}

/// The open Git confirmation / save prompt.
#[derive(Debug)]
#[allow(dead_code)] // handles retained for tests
pub struct GitConfirmDialog {
    pub form: FormId,
    pub kind: GitConfirmKind,
    pub purpose: GitConfirmPurpose,
    pub protected_paths: Vec<String>,
    pub heading: Handle<Label>,
    pub detail: Handle<Label>,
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
    pub operation: RepoOperation,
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
    pub confirm_dialog: Option<GitConfirmDialog>,
    /// Notice shown while a finished pull waits on unsaved edits.
    pub pull_notice: Option<String>,
    /// Counter raised whenever the status, branch, repository or busy state the
    /// Start page shows changes.
    pub revision: u64,
    /// Whether repository discovery has finished for the open project.
    pub checked: bool,
    /// Set when a Git result changes what the Start page shows in a way that
    /// must refresh it at once rather than waiting for the throttle timer.
    pub refresh_now: bool,
    /// Whether the next status/branch result is the first one after opening
    /// a project (or initializing a repository).
    pub first_status: bool,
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
            operation: RepoOperation::None,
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
            confirm_dialog: None,
            pull_notice: None,
            revision: 0,
            checked: false,
            refresh_now: false,
            first_status: false,
        }
    }

    /// Records that the Start page's Git data may have changed.
    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Clears the displayed Git data to the unknown "Checking Git…" state
    /// until repository discovery finishes for a newly opening project.
    pub fn begin_project_open(&mut self) {
        self.checked = false;
        self.repo_root = None;
        self.not_repo = false;
        self.status.clear();
        self.rows.clear();
        self.branches = BranchList {
            current: None,
            branches: Vec::new(),
        };
        self.branch_names.clear();
        self.busy = None;
        self.first_status = false;
        self.refresh_now = false;
        self.touch();
    }

    /// Records the repository discovery result. A first result or a change
    /// between no repository and repository refreshes the Start page at once.
    pub fn set_repository(&mut self, repo_root: Option<PathBuf>, not_repo: bool) {
        let was_checked = self.checked;
        let was_repo = self.checked && self.repo_root.is_some() && !self.not_repo;
        self.repo_root = repo_root;
        self.not_repo = not_repo;
        self.checked = true;
        let is_repo = self.repo_root.is_some() && !self.not_repo;
        if !was_checked || was_repo != is_repo {
            self.refresh_now = true;
        }
        self.touch();
    }

    /// Updates whether Git is installed, refreshing the Start page at once
    /// when the explanation it shows changes.
    pub fn set_git_available(&mut self, available: bool) {
        if self.git_available != available {
            self.git_available = available;
            self.refresh_now = true;
            self.touch();
        }
    }
}

/// Rebuilds the Git panel's icon buttons and list images for a new light/dark face.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, widgets: &GitWidgets) {
    use eostudio::icons::{Icon, image};
    ui[widgets.new_branch_button].set_image(Some(image(Icon::GitBranch)));
    ui[widgets.pull_button].set_image(Some(image(Icon::GitPull)));
    ui[widgets.push_button].set_image(Some(image(Icon::GitPush)));
    ui[widgets.fetch_button].set_image(Some(image(Icon::GitFetch)));
    ui[widgets.commit_button].set_image(Some(image(Icon::GitCommit)));
    ui[widgets.list].set_small_images(base_images());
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
            .bounds(64, 33, 260, 22)
            .on_change(|text| Msg::Git(GitMsg::CommitMessage(text))),
    );
    let commit_button = ui.add(
        top,
        Button::new("&Commit")
            .image(eostudio::icons::image(eostudio::icons::Icon::GitCommit))
            .enabled(false)
            .hint(format!(
                "Commit staged changes ({})",
                crate::shortcuts::command_key(bevel::Key::Enter)
            ))
            .bounds(330, 33, 88, 23)
            .on_click(Msg::Git(GitMsg::Commit)),
    );
    let abort_merge_button = ui.add(
        top,
        Button::new("&Abort Merge")
            .visible(false)
            .enabled(false)
            .hint("Cancel the merge and restore the previous state")
            .bounds(426, 33, 90, 23)
            .on_click(Msg::Git(GitMsg::AbortMerge)),
    );
    let use_mine_all_button = ui.add(
        top,
        Button::new("Use &Mine for All")
            .visible(false)
            .enabled(false)
            .hint("Resolve every conflicted file using your version")
            .bounds(524, 33, 112, 23)
            .on_click(Msg::Git(GitMsg::UseMineAll)),
    );
    let use_theirs_all_button = ui.add(
        top,
        Button::new("Use &Theirs for All")
            .visible(false)
            .enabled(false)
            .hint("Resolve every conflicted file using their version")
            .bounds(644, 33, 116, 23)
            .on_click(Msg::Git(GitMsg::UseTheirsAll)),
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
        abort_merge_button,
        use_mine_all_button,
        use_theirs_all_button,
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

fn conflict_kind_label(kind: Option<ConflictKind>) -> &'static str {
    match kind {
        Some(ConflictKind::BothModified) => "Both modified",
        Some(ConflictKind::BothAdded) => "Both added",
        Some(ConflictKind::DeletedByUs) => "Deleted by you",
        Some(ConflictKind::DeletedByThem) => "Deleted by them",
        Some(ConflictKind::BothDeleted) => "Deleted by both",
        Some(ConflictKind::AddedByUs) => "Added by you",
        Some(ConflictKind::AddedByThem) => "Added by them",
        Some(ConflictKind::Other) | None => "Conflict",
    }
}

fn status_text(file: &FileStatus) -> String {
    if file.conflicted {
        let label = conflict_kind_label(file.conflict_kind);
        return if file.binary {
            format!("{label} (binary)")
        } else {
            label.to_owned()
        };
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
        "items" => 1,
        "npcs" => 2,
        "spells" => 3,
        "classes" => 4,
        "shops" => 5,
        "inns" => 6,
        "skill_masters" => 7,
        "drops" => 8,
        "talk" => 9,
        _ => 21,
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
        PathKind::Formulas | PathKind::ClientTables | PathKind::Gui => {
            (160, "Project".to_owned(), ICON_FORMULAS)
        }
        PathKind::Manifest | PathKind::Lock => (160, "Project".to_owned(), ICON_DEFAULT),
        PathKind::Other => (170, "Other files".to_owned(), ICON_DEFAULT),
    }
}

fn build_rows(project: Option<&Project>, statuses: &[FileStatus]) -> Vec<GitRow> {
    let mut rows = Vec::with_capacity(statuses.len());
    for file in statuses {
        let mapping = map_path(&file.path);
        let (group_rank, group_title, icon) = if file.conflicted {
            (0, "Merge Conflicts".to_owned(), ICON_DEFAULT)
        } else {
            group_for(&mapping)
        };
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
    let abort_merge_button = widgets.abort_merge_button;
    let use_mine_all_button = widgets.use_mine_all_button;
    let use_theirs_all_button = widgets.use_theirs_all_button;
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
    let operation = app.git.operation.clone();
    let merge_in_progress = operation.merge_in_progress();
    let blocking_name = operation.blocking_name();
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
        if let Some(name) = blocking_name {
            Some(format!(
                "Finish the {name} in another Git tool before committing."
            ))
        } else if conflict_count > 0 {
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
        } else if let Some(name) = blocking_name {
            Some(format!(
                "Finish the {name} in another Git tool before using the remote."
            ))
        } else if merge_in_progress {
            Some("Finish or abort the merge first.".to_owned())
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

    let abort_reason = repo_block.clone().or_else(|| {
        if merge_in_progress {
            None
        } else {
            Some("No merge is in progress.".to_owned())
        }
    });
    ui[abort_merge_button].set_visible(has_repo && merge_in_progress);
    apply_button_state(
        ui,
        abort_merge_button,
        abort_reason,
        "Cancel the merge and restore the previous state",
    );
    let resolve_all_reason = repo_block.clone().or_else(|| {
        if conflict_count > 0 {
            None
        } else {
            Some("There are no conflicted files.".to_owned())
        }
    });
    for button in [use_mine_all_button, use_theirs_all_button] {
        ui[button].set_visible(has_repo && conflict_count > 0);
    }
    apply_button_state(
        ui,
        use_mine_all_button,
        resolve_all_reason.clone(),
        "Resolve every conflicted file using your version",
    );
    apply_button_state(
        ui,
        use_theirs_all_button,
        resolve_all_reason,
        "Resolve every conflicted file using their version",
    );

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
    } else if let Some(message) = app.git.pull_notice.clone() {
        message
    } else if let Some(name) = blocking_name {
        format!(
            "{} in progress. Finish it in another Git tool; committing is disabled.",
            capitalize_first(name)
        )
    } else if app.git.notice_error && !app.git.notice.is_empty() {
        app.git.notice.clone()
    } else if merge_in_progress && conflict_count > 0 {
        format!(
            "Merge conflict in {conflict_count} file{}. Choose Use Mine, Use Theirs or Mark as Resolved for each file, then commit.",
            if conflict_count == 1 { "" } else { "s" }
        )
    } else if merge_in_progress {
        "Merge in progress. Review the changes and commit to finish the merge, or choose Abort Merge."
            .to_owned()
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
        && !operation.in_progress()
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
    let is_error = app.git.notice_error && has_repo && app.git.git_available;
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
    crate::shell::badges::update_git(app, ui);
}

fn capitalize_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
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
    if lower.contains("git lfs") {
        return "Git LFS is needed to restore this file. Install Git LFS and try again.".to_owned();
    }
    if lower.contains("filter") || lower.contains("driver") {
        return "Git could not run a file filter for this repository. Check your Git filter configuration and try again."
            .to_owned();
    }
    if lower.contains("explicit choice") {
        return "Choose Use Mine, Use Theirs or Mark as Resolved for this conflicted file first."
            .to_owned();
    }
    if lower.contains("merge conflict markers") {
        return "Remove the merge conflict markers before staging this file.".to_owned();
    }
    if lower.contains("local changes would be lost") {
        return "Cannot abort the merge because some files have local changes that would be lost. Commit, stash or discard them first.".to_owned();
    }
    if lower.contains("is in progress") && lower.contains("another git tool") {
        if lower.contains("rebase") {
            return "A rebase is in progress. Finish or abort it in another Git tool before committing.".to_owned();
        }
        if lower.contains("cherry-pick") {
            return "A cherry-pick is in progress. Finish or abort it in another Git tool before committing.".to_owned();
        }
        if lower.contains("revert") {
            return "A revert is in progress. Finish or abort it in another Git tool before committing.".to_owned();
        }
    }
    if lower.contains("no merge is in progress") {
        return "No merge is in progress.".to_owned();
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
            let operation = repo.operation_state().map_err(|error| error.to_string())?;
            Ok(GitSnapshot {
                status,
                branches,
                remotes,
                operation,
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
    close_confirm_dialog(app, ui);
    app.git.checked = false;
    app.git.first_status = false;
    app.git.status.clear();
    app.git.rows.clear();
    app.git.remotes.clear();
    app.git.operation = RepoOperation::None;
    app.git.pull_notice = None;
    app.git.notice.clear();
    app.git.notice_error = false;
    app.git.message.clear();
    app.git.git_available = crate::dialogs::new_project::git_available();
    app.git.branches = BranchList {
        current: None,
        branches: Vec::new(),
    };
    app.git.branch_names.clear();
    match GitRepo::discover(path) {
        Ok(repo) => {
            app.git
                .set_repository(Some(repo.root().to_path_buf()), false);
            app.git.remotes = repo.remotes();
            app.git.first_status = true;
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
            let git_height = crate::shell::dock::bottom_panel_height(ui, app.dock, 30, 230, 280);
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
            app.git.set_repository(None, true);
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
    close_confirm_dialog(app, ui);
    app.git.refresh_token = app.git.refresh_token.wrapping_add(1);
    app.git.network_token = app.git.network_token.wrapping_add(1);
    app.git.repo_root = None;
    app.git.not_repo = false;
    app.git.checked = false;
    app.git.refresh_now = false;
    app.git.first_status = false;
    app.git.remotes.clear();
    app.git.notice_error = false;
    app.git.status.clear();
    app.git.rows.clear();
    app.git.operation = RepoOperation::None;
    app.git.pull_notice = None;
    app.git.branches = BranchList {
        current: None,
        branches: Vec::new(),
    };
    app.git.branch_names.clear();
    app.git.busy = None;
    app.git.notice.clear();
    app.git.message.clear();
    app.git.touch();
    ui.close_panel(app.git_panel);
    refresh_git_ui(app, ui);
}

/// Refreshes after a successful project save.
pub(crate) fn refresh_after_save(app: &mut App, ui: &mut Ui<Msg>) {
    if app.git.repo_root.is_some() {
        app.git.pull_notice = None;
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
            let first_status = std::mem::take(&mut app.git.first_status);
            match result {
                Ok(snapshot) => {
                    let previous = app.git.operation.clone();
                    app.git.status = snapshot.status;
                    app.git.branches = snapshot.branches;
                    app.git.remotes = snapshot.remotes;
                    app.git.operation = snapshot.operation;
                    app.git.touch();
                    if first_status {
                        app.git.refresh_now = true;
                    }
                    if let RepoOperation::Merge { message, .. } = &app.git.operation
                        && !matches!(previous, RepoOperation::Merge { .. })
                        && app.git.message.trim().is_empty()
                        && let Some(first) = message
                            .lines()
                            .map(str::trim)
                            .find(|line| !line.is_empty() && !line.starts_with('#'))
                    {
                        app.git.message = first.to_owned();
                    }
                }
                Err(error) => {
                    if first_status {
                        app.git.touch();
                        app.git.refresh_now = true;
                    }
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
            request_switch_branch(app, ui, &name);
        }
        GitMsg::SwitchBranch { name } => request_switch_branch(app, ui, &name),
        GitMsg::CreateBranch { name } => create_branch(app, ui, &name),
        GitMsg::UseMine { path } => resolve_one_conflict(app, ui, &path, ConflictSide::Mine),
        GitMsg::UseTheirs { path } => resolve_one_conflict(app, ui, &path, ConflictSide::Theirs),
        GitMsg::MarkResolved { path } => mark_resolved(app, ui, &path),
        GitMsg::OpenFile { path } => open_file_path(app, ui, &path),
        GitMsg::DiscardChanges { path } => request_discard_row(app, ui, &path),
        GitMsg::UseMineAll => resolve_all_conflicts(app, ui, ConflictSide::Mine),
        GitMsg::UseTheirsAll => resolve_all_conflicts(app, ui, ConflictSide::Theirs),
        GitMsg::AbortMerge => request_abort_merge(app, ui),
        GitMsg::ConfirmResult { kind, result } => finish_confirm(app, ui, kind, result),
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
                GitRowAction::Stage => {
                    stage_paths(app, ui, &[entry.path]);
                }
                GitRowAction::Unstage => unstage_paths(app, ui, &[entry.path]),
                GitRowAction::History => {
                    open_history(app, ui, Some(entry.path));
                }
                GitRowAction::UseMine => {
                    resolve_one_conflict(app, ui, &entry.path, ConflictSide::Mine);
                }
                GitRowAction::UseTheirs => {
                    resolve_one_conflict(app, ui, &entry.path, ConflictSide::Theirs);
                }
                GitRowAction::MarkResolved => mark_resolved(app, ui, &entry.path),
                GitRowAction::OpenFile => open_file_path(app, ui, &entry.path),
                GitRowAction::DiscardChanges => request_discard_row(app, ui, &entry.path),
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
            app.git.touch();
            match result {
                Ok(output) => {
                    let done = format!("git {} complete", operation_label(operation));
                    app.log_output(ui, done);
                    for line in output.lines {
                        app.log_output(ui, line);
                    }
                    if matches!(operation, GitOperation::Pull) {
                        handle_pull_finished(app, ui, None, "Pulled from the remote.".to_owned());
                    } else {
                        let plain = match operation {
                            GitOperation::Pull => unreachable!(),
                            GitOperation::Push => "Pushed to the remote.".to_owned(),
                            GitOperation::Fetch => "Fetched from the remote.".to_owned(),
                        };
                        app.git.notice = plain.clone();
                        app.git.notice_error = false;
                        status::set_message(ui, app.status, plain);
                    }
                }
                Err(error) => {
                    let op = operation_label(operation);
                    let plain = plain_git_error(op, &error);
                    if matches!(operation, GitOperation::Pull) {
                        app.log_output(ui, format!("git pull failed: {error}"));
                        handle_pull_finished(
                            app,
                            ui,
                            Some(plain),
                            "Pulled from the remote.".to_owned(),
                        );
                    } else {
                        set_error_notice(app, ui, plain, format!("git {op} failed: {error}"));
                    }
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
            app.git.set_git_available(available);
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

fn display_name(app: &App, path: &str) -> String {
    crate::git_diff_doc::path_display_name(
        app.open.as_ref().map(|open| open.project.as_ref()),
        path,
    )
}

fn stage_paths(app: &mut App, ui: &mut Ui<Msg>, paths: &[String]) -> Option<StageOutcome> {
    if paths.is_empty() {
        return Some(StageOutcome::default());
    }
    let result = repo_for_state(app).and_then(|repo| {
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        repo.stage_checked(&refs).map_err(|error| error.to_string())
    });
    match result {
        Ok(outcome) => {
            if !outcome.refused_conflict_markers.is_empty() || !outcome.refused_conflicts.is_empty()
            {
                let mut details = Vec::new();
                if !outcome.refused_conflict_markers.is_empty() {
                    let names = display_list(app, &outcome.refused_conflict_markers);
                    details.push(format!(
                        "Cannot stage {names}: remove the merge conflict markers first."
                    ));
                }
                if !outcome.refused_conflicts.is_empty() {
                    let names = display_list(app, &outcome.refused_conflicts);
                    details.push(format!(
                        "Cannot stage {names}: choose Use Mine, Use Theirs or Mark as Resolved first."
                    ));
                }
                let refused = details.join(" ");
                let message = if outcome.staged.is_empty() {
                    refused
                } else {
                    format!(
                        "Staged {} file{}. {refused}",
                        outcome.staged.len(),
                        if outcome.staged.len() == 1 { "" } else { "s" }
                    )
                };
                app.log_output(
                    ui,
                    format!(
                        "Git stage refused conflicts: {} {}",
                        outcome.refused_conflict_markers.join(", "),
                        outcome.refused_conflicts.join(", ")
                    ),
                );
                app.git.notice = message.clone();
                app.git.notice_error = true;
                status::set_message(ui, app.status, message);
                refresh_git(app, ui);
                return Some(outcome);
            }
            let message = if outcome.staged.len() <= 1 {
                let path = outcome
                    .staged
                    .first()
                    .cloned()
                    .unwrap_or_else(|| paths[0].clone());
                format!("Staged {}", display_name(app, &path))
            } else {
                format!("Staged {} paths", outcome.staged.len())
            };
            app.log_output(ui, message.clone());
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
            refresh_git(app, ui);
            Some(outcome)
        }
        Err(error) => {
            let plain = plain_git_error("stage changes", &error);
            set_error_notice(app, ui, plain, format!("Git stage failed: {error}"));
            refresh_git_ui(app, ui);
            None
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
        Ok(outcome) => {
            if !outcome.skipped_conflicted.is_empty() {
                let names = display_list(app, &outcome.skipped_conflicted);
                let prefix = if outcome.unstaged.is_empty() {
                    String::new()
                } else {
                    format!(
                        "Unstaged {} file{}. ",
                        outcome.unstaged.len(),
                        if outcome.unstaged.len() == 1 { "" } else { "s" }
                    )
                };
                let message = format!(
                    "{prefix}Cannot unstage {names}: still in conflict. Choose Use Mine, Use Theirs or Mark as Resolved first."
                );
                app.log_output(
                    ui,
                    format!(
                        "Git unstage skipped conflicted files: {}",
                        outcome.skipped_conflicted.join(", ")
                    ),
                );
                app.git.notice = message.clone();
                app.git.notice_error = true;
                status::set_message(ui, app.status, message);
                refresh_git(app, ui);
                return;
            }
            let message = if outcome.unstaged.len() <= 1 {
                let path = outcome
                    .unstaged
                    .first()
                    .cloned()
                    .unwrap_or_else(|| paths[0].clone());
                format!("Unstaged {}", display_name(app, &path))
            } else {
                format!("Unstaged {} paths", outcome.unstaged.len())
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

fn display_list(app: &App, paths: &[String]) -> String {
    let names: Vec<String> = paths.iter().map(|path| display_name(app, path)).collect();
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2 => format!("{} and {}", names[0], names[1]),
        _ => {
            let mut out = names[..names.len() - 1].join(", ");
            if let Some(last) = names.last() {
                out.push_str(&format!(" and {last}"));
            }
            out
        }
    }
}

fn unsaved_paths_in_app(app: &App) -> std::collections::BTreeSet<String> {
    let project = app.open.as_ref().map(|open| open.project.as_ref());
    let mut paths: std::collections::BTreeSet<String> = app
        .open
        .as_ref()
        .map(|open| open.project.pending_save_paths())
        .unwrap_or_default()
        .into_iter()
        .collect();
    for document in &app.documents {
        if !document.dirty {
            continue;
        }
        if let Some(path) = crate::shell::git_reload::document_repo_path(project, &document.key) {
            paths.insert(path);
        }
    }
    paths
}

fn protected_for_kind(app: &App, kind: &GitConfirmKind, extra: Vec<String>) -> Vec<String> {
    let mut paths = std::collections::BTreeSet::new();
    for entry in &app.git.status {
        if entry.conflicted {
            paths.insert(entry.path.clone());
        }
        if matches!(kind, GitConfirmKind::AbortMerge) && entry.staged.is_some() {
            paths.insert(entry.path.clone());
        }
    }
    for path in extra {
        paths.insert(path);
    }
    paths.into_iter().collect()
}

fn save_discard_prompt(app: &App, kind: &GitConfirmKind, replaced: &[String]) -> (String, String) {
    let heading = match kind {
        GitConfirmKind::SwitchBranch(name) => {
            format!("Save your changes before switching to {name}?")
        }
        GitConfirmKind::Pull => "Save your changes before pulling?".to_owned(),
        GitConfirmKind::UseMine { .. }
        | GitConfirmKind::UseTheirs { .. }
        | GitConfirmKind::UseMineAll
        | GitConfirmKind::UseTheirsAll
        | GitConfirmKind::MarkResolved { .. } => {
            "Save your changes before resolving conflicts?".to_owned()
        }
        GitConfirmKind::DiscardRow(_) => {
            "Save your changes before discarding this file?".to_owned()
        }
        GitConfirmKind::AbortMerge => "Save your changes before aborting the merge?".to_owned(),
        GitConfirmKind::Commit => "Save your changes before committing?".to_owned(),
        GitConfirmKind::PullFinished => "Save your changes?".to_owned(),
    };
    let mut detail = match kind {
        GitConfirmKind::SwitchBranch(_) => {
            "You have unsaved edits. Save them, or discard them and switch branches with the files on disk."
                .to_owned()
        }
        GitConfirmKind::Pull => {
            "You have unsaved edits. Save them, or discard them and pull with the files on disk."
                .to_owned()
        }
        GitConfirmKind::AbortMerge => {
            "You have unsaved edits. Save them, or discard them and abort the merge.".to_owned()
        }
        GitConfirmKind::DiscardRow(_) => {
            "You have unsaved edits. Save them, or discard them and put this file back to its last committed state."
                .to_owned()
        }
        _ => {
            "You have unsaved edits. Save them, or discard them and continue with the files on disk."
                .to_owned()
        }
    };
    if !replaced.is_empty() {
        detail.push_str(&format!(
            " Your unsaved edits to {} will be replaced.",
            display_list(app, replaced)
        ));
    }
    (heading, detail)
}

/// The one gate that asks before any Git action reloads the project. Every
/// action that reloads from disk is requested through here.
pub(crate) fn request_reloading_action(
    app: &mut App,
    ui: &mut Ui<Msg>,
    kind: GitConfirmKind,
    extra_protected: Vec<String>,
) {
    // A value still being typed counts as an unsaved edit; invalid text does too
    // (`has_unsaved_changes`), so the prompt below covers both.
    let _ = app.commit_focused_edit(ui);
    if app.defer_after_active_save(crate::app::PendingAfterSave::GitRequest {
        kind: kind.clone(),
        extra_protected: extra_protected.clone(),
    }) {
        return;
    }
    let protected = protected_for_kind(app, &kind, extra_protected);
    if !app.has_unsaved_changes() {
        run_reloading_action(app, ui, &kind);
        return;
    }
    let unsaved = unsaved_paths_in_app(app);
    let replaced: Vec<String> = protected
        .iter()
        .filter(|path| unsaved.contains(*path))
        .cloned()
        .collect();
    let (heading, detail) = save_discard_prompt(app, &kind, &replaced);
    let refresh_branch_ui = matches!(kind, GitConfirmKind::SwitchBranch(_));
    show_git_confirm(
        app,
        ui,
        GitConfirmPurpose::RunAction,
        kind,
        protected,
        "Unsaved Changes",
        &heading,
        &detail,
        &[
            ("&Save", ModalResult::Yes),
            ("&Discard Changes", ModalResult::No),
            ("Cancel", ModalResult::Cancel),
        ],
    );
    if refresh_branch_ui {
        refresh_git_ui(app, ui);
    }
}

fn run_reloading_action(app: &mut App, ui: &mut Ui<Msg>, kind: &GitConfirmKind) {
    match kind {
        GitConfirmKind::SwitchBranch(name) => switch_branch_now(app, ui, name),
        GitConfirmKind::Pull => start_network_now(app, ui, GitOperation::Pull),
        GitConfirmKind::UseMine { path } => {
            resolve_one_conflict_now(app, ui, path, ConflictSide::Mine)
        }
        GitConfirmKind::UseTheirs { path } => {
            resolve_one_conflict_now(app, ui, path, ConflictSide::Theirs)
        }
        GitConfirmKind::UseMineAll => resolve_all_conflicts_now(app, ui, ConflictSide::Mine),
        GitConfirmKind::UseTheirsAll => resolve_all_conflicts_now(app, ui, ConflictSide::Theirs),
        GitConfirmKind::MarkResolved { path } => mark_resolved_now(app, ui, path),
        GitConfirmKind::DiscardRow(path) => show_discard_confirmation(app, ui, path),
        GitConfirmKind::AbortMerge => show_abort_confirmation(app, ui),
        GitConfirmKind::Commit | GitConfirmKind::PullFinished => {}
    }
}

fn commit(app: &mut App, ui: &mut Ui<Msg>) {
    let message = app.git.message.trim().to_owned();
    if message.is_empty() {
        set_notice(app, ui, "Enter a commit message first".to_owned());
        return;
    }
    if app.has_unsaved_changes() {
        let protected = protected_for_kind(app, &GitConfirmKind::Commit, Vec::new());
        let unsaved = unsaved_paths_in_app(app);
        let replaced: Vec<String> = protected
            .iter()
            .filter(|path| unsaved.contains(*path))
            .cloned()
            .collect();
        let mut detail = "You have unsaved edits. Save them and include them in this commit, or commit only the changes already staged.".to_owned();
        if !replaced.is_empty() {
            detail.push_str(&format!(
                " Your unsaved edits to {} will be replaced.",
                display_list(app, &replaced)
            ));
        }
        show_git_confirm(
            app,
            ui,
            GitConfirmPurpose::Commit,
            GitConfirmKind::Commit,
            protected,
            "Unsaved Changes",
            "Save your changes before committing?",
            &detail,
            &[
                ("Save and &Commit", ModalResult::Yes),
                ("Commit &Without Saving", ModalResult::No),
                ("Cancel", ModalResult::Cancel),
            ],
        );
        return;
    }
    commit_now(app, ui);
}

fn commit_on_confirmed(app: &mut App, ui: &mut Ui<Msg>, save_first: bool, protected: &[String]) {
    if save_first {
        let excluded: std::collections::BTreeSet<String> = protected.iter().cloned().collect();
        let project = app.open.as_ref().map(|open| open.project.as_ref());
        let mut paths: Vec<String> = app
            .open
            .as_ref()
            .map(|open| open.project.pending_save_paths())
            .unwrap_or_default()
            .into_iter()
            .filter(|path| !excluded.contains(path))
            .collect();
        for document in &app.documents {
            if document.dirty
                && let Some(path) =
                    crate::shell::git_reload::document_repo_path(project, &document.key)
                && !excluded.contains(&path)
                && !paths.contains(&path)
            {
                paths.push(path);
            }
        }
        app.save_project_excluding_after(
            ui,
            protected,
            crate::app::PendingAfterSave::GitCommit { paths },
        );
        return;
    }
    commit_now(app, ui);
}

/// Continues a save-and-commit after the save (and any Changed on Disk dialog)
/// finished: stages the saved paths, then commits.
pub(crate) fn commit_after_save(app: &mut App, ui: &mut Ui<Msg>, paths: &[String]) {
    if !paths.is_empty() {
        let Some(outcome) = stage_paths(app, ui, paths) else {
            return;
        };
        if !outcome.refused_conflict_markers.is_empty() || !outcome.refused_conflicts.is_empty() {
            return;
        }
    }
    commit_now(app, ui);
}

/// Continues a Git reloading action after its pre-action save finished.
pub(crate) fn run_git_action_after_save(app: &mut App, ui: &mut Ui<Msg>, kind: &GitConfirmKind) {
    run_reloading_action(app, ui, kind);
}

fn commit_now(app: &mut App, ui: &mut Ui<Msg>) {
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

fn request_switch_branch(app: &mut App, ui: &mut Ui<Msg>, name: &str) {
    request_reloading_action(
        app,
        ui,
        GitConfirmKind::SwitchBranch(name.to_owned()),
        Vec::new(),
    );
}

fn switch_branch_now(app: &mut App, ui: &mut Ui<Msg>, name: &str) {
    let result =
        repo_for_state(app).and_then(|repo| repo.switch_branch(name).map_err(|e| e.to_string()));
    match result {
        Ok(()) => {
            let message = format!("Switched to branch {name}");
            app.log_output(ui, message.clone());
            let _ = crate::shell::git_reload::reload_project_from_disk(app, ui);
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

fn resolve_one_conflict(app: &mut App, ui: &mut Ui<Msg>, path: &str, side: ConflictSide) {
    let kind = match side {
        ConflictSide::Mine => GitConfirmKind::UseMine {
            path: path.to_owned(),
        },
        ConflictSide::Theirs => GitConfirmKind::UseTheirs {
            path: path.to_owned(),
        },
    };
    request_reloading_action(app, ui, kind, vec![path.to_owned()]);
}

fn resolve_one_conflict_now(app: &mut App, ui: &mut Ui<Msg>, path: &str, side: ConflictSide) {
    let result = repo_for_state(app)
        .and_then(|repo| repo.resolve_conflict(path, side).map_err(|e| e.to_string()));
    match result {
        Ok(()) => {
            let verb = match side {
                ConflictSide::Mine => "Kept your version of",
                ConflictSide::Theirs => "Kept their version of",
            };
            let message = format!("{verb} {}", display_name(app, path));
            app.log_output(ui, message.clone());
            let _ = crate::shell::git_reload::reload_project_from_disk(app, ui);
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
            refresh_git(app, ui);
        }
        Err(error) => {
            let plain = plain_git_error("resolve conflicts", &error);
            set_error_notice(app, ui, plain, format!("Git resolve failed: {error}"));
            refresh_git_ui(app, ui);
        }
    }
}

fn resolve_all_conflicts(app: &mut App, ui: &mut Ui<Msg>, side: ConflictSide) {
    let kind = match side {
        ConflictSide::Mine => GitConfirmKind::UseMineAll,
        ConflictSide::Theirs => GitConfirmKind::UseTheirsAll,
    };
    request_reloading_action(app, ui, kind, Vec::new());
}

fn resolve_all_conflicts_now(app: &mut App, ui: &mut Ui<Msg>, side: ConflictSide) {
    let result = repo_for_state(app)
        .and_then(|repo| repo.resolve_all_conflicts(side).map_err(|e| e.to_string()));
    match result {
        Ok(paths) => {
            let message = match side {
                ConflictSide::Mine => format!(
                    "Kept your version of {} conflicted file{}",
                    paths.len(),
                    if paths.len() == 1 { "" } else { "s" }
                ),
                ConflictSide::Theirs => format!(
                    "Kept their version of {} conflicted file{}",
                    paths.len(),
                    if paths.len() == 1 { "" } else { "s" }
                ),
            };
            app.log_output(ui, message.clone());
            let _ = crate::shell::git_reload::reload_project_from_disk(app, ui);
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
            refresh_git(app, ui);
        }
        Err(error) => {
            let plain = plain_git_error("resolve conflicts", &error);
            set_error_notice(app, ui, plain, format!("Git resolve failed: {error}"));
            refresh_git_ui(app, ui);
        }
    }
}

fn mark_resolved(app: &mut App, ui: &mut Ui<Msg>, path: &str) {
    request_reloading_action(
        app,
        ui,
        GitConfirmKind::MarkResolved {
            path: path.to_owned(),
        },
        vec![path.to_owned()],
    );
}

fn mark_resolved_now(app: &mut App, ui: &mut Ui<Msg>, path: &str) {
    let result =
        repo_for_state(app).and_then(|repo| repo.mark_resolved(path).map_err(|e| e.to_string()));
    match result {
        Ok(outcome) => {
            if !outcome.refused_conflict_markers.is_empty() {
                let name = display_name(app, path);
                let message = format!(
                    "Cannot mark {name} as resolved: remove the merge conflict markers first."
                );
                app.log_output(
                    ui,
                    format!(
                        "Git mark resolved refused conflicted files with markers: {}",
                        outcome.refused_conflict_markers.join(", ")
                    ),
                );
                app.git.notice = message.clone();
                app.git.notice_error = true;
                status::set_message(ui, app.status, message);
                refresh_git(app, ui);
                return;
            }
            if !outcome.staged.is_empty() {
                let message = format!("Marked {} as resolved", display_name(app, path));
                app.log_output(ui, message.clone());
                let _ = crate::shell::git_reload::reload_project_from_disk(app, ui);
                app.git.notice = message.clone();
                app.git.notice_error = false;
                status::set_message(ui, app.status, message);
                refresh_git(app, ui);
            }
        }
        Err(error) => {
            let plain = plain_git_error("mark resolved", &error);
            set_error_notice(app, ui, plain, format!("Git mark resolved failed: {error}"));
            refresh_git_ui(app, ui);
        }
    }
}

fn open_file_path(app: &mut App, ui: &mut Ui<Msg>, path: &str) {
    let mapping = map_path(path);
    let key = match mapping.kind {
        PathKind::Record => mapping
            .table
            .as_deref()
            .zip(mapping.key.as_deref())
            .and_then(|(table, key)| {
                Key::new(key).ok().map(|key| DocKey::Record {
                    table: table.to_owned(),
                    key,
                })
            }),
        PathKind::Map => mapping
            .key
            .as_deref()
            .and_then(|key| Key::new(key).ok().map(DocKey::Map)),
        PathKind::Quest => mapping
            .key
            .as_deref()
            .and_then(|key| Key::new(key).ok().map(DocKey::Quest)),
        PathKind::Client => crate::documents::client_document_key(path).map(DocKey::Text),
        PathKind::Schema => mapping.table.clone().map(DocKey::Schema),
        PathKind::Formulas => Some(DocKey::Formulas),
        PathKind::ClientTables => None,
        _ => None,
    };
    if let Some(key) = key {
        let available = app
            .open
            .as_ref()
            .is_some_and(|open| crate::documents::document_key_available(&open.project, &key));
        if available {
            app.open_document(key, ui);
            return;
        }
    }
    open_working_diff(app, ui, path);
}

fn request_discard_row(app: &mut App, ui: &mut Ui<Msg>, path: &str) {
    request_reloading_action(
        app,
        ui,
        GitConfirmKind::DiscardRow(path.to_owned()),
        vec![path.to_owned()],
    );
}

fn show_discard_confirmation(app: &mut App, ui: &mut Ui<Msg>, path: &str) {
    let Some(entry) = app.git.rows.iter().find(|row| row.path == path).cloned() else {
        return;
    };
    let name = display_name(app, path);
    let heading = format!("Discard changes to {name}?");
    let detail = if entry.file.untracked {
        format!("This deletes the new file {name}. This cannot be undone.")
    } else {
        format!("This puts {name} back to its last committed state. This cannot be undone.")
    };
    show_git_confirm(
        app,
        ui,
        GitConfirmPurpose::ConfirmAction,
        GitConfirmKind::DiscardRow(path.to_owned()),
        Vec::new(),
        "Discard Changes",
        &heading,
        &detail,
        &[
            ("&Discard Changes", ModalResult::Ok),
            ("Cancel", ModalResult::Cancel),
        ],
    );
}

fn discard_row_now(app: &mut App, ui: &mut Ui<Msg>, path: &str) {
    let result =
        repo_for_state(app).and_then(|repo| repo.discard(&[path]).map_err(|e| e.to_string()));
    match result {
        Ok(()) => {
            let message = format!("Discarded changes to {}", display_name(app, path));
            app.log_output(ui, message.clone());
            let _ = crate::shell::git_reload::reload_project_from_disk(app, ui);
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
            refresh_git(app, ui);
        }
        Err(error) => {
            let plain = plain_git_error("discard changes", &error);
            set_error_notice(app, ui, plain, format!("Git discard failed: {error}"));
            refresh_git_ui(app, ui);
        }
    }
}

fn request_abort_merge(app: &mut App, ui: &mut Ui<Msg>) {
    if !app.git.operation.merge_in_progress() {
        set_notice(app, ui, "No merge is in progress".to_owned());
        return;
    }
    request_reloading_action(app, ui, GitConfirmKind::AbortMerge, Vec::new());
}

fn show_abort_confirmation(app: &mut App, ui: &mut Ui<Msg>) {
    if !app.git.operation.merge_in_progress() {
        set_notice(app, ui, "No merge is in progress".to_owned());
        return;
    }
    let names: Vec<String> = app
        .git
        .status
        .iter()
        .filter(|entry| entry.conflicted || entry.staged.is_some() || entry.unstaged.is_some())
        .map(|entry| display_name(app, &entry.path))
        .collect();
    let mut detail = String::from(
        "The merge will be canceled. Changes brought in from the other branch and any conflict resolutions will be lost:",
    );
    for name in names.iter().take(8) {
        detail.push_str("\n  \u{2022} ");
        detail.push_str(name);
    }
    if names.len() > 8 {
        detail.push_str(&format!("\n  \u{2026} and {} more", names.len() - 8));
    }
    detail.push_str("\n\nFiles Git is not tracking are kept.");
    show_git_confirm(
        app,
        ui,
        GitConfirmPurpose::ConfirmAction,
        GitConfirmKind::AbortMerge,
        Vec::new(),
        "Abort Merge",
        "Abort the merge?",
        &detail,
        &[
            ("&Abort Merge", ModalResult::Ok),
            ("Cancel", ModalResult::Cancel),
        ],
    );
}

fn abort_merge_now(app: &mut App, ui: &mut Ui<Msg>) {
    let result = repo_for_state(app).and_then(|repo| repo.abort_merge().map_err(|e| e.to_string()));
    match result {
        Ok(()) => {
            let message = "Merge aborted".to_owned();
            app.log_output(ui, message.clone());
            let _ = crate::shell::git_reload::reload_project_from_disk(app, ui);
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
            refresh_git(app, ui);
        }
        Err(error) => {
            let plain = plain_git_error("abort the merge", &error);
            set_error_notice(app, ui, plain, format!("Git abort merge failed: {error}"));
            refresh_git_ui(app, ui);
        }
    }
}

fn finish_confirm(
    app: &mut App,
    ui: &mut Ui<Msg>,
    _kind: GitConfirmKind,
    result: bevel::ModalResult,
) {
    let Some(dialog) = app.git.confirm_dialog.take() else {
        return;
    };
    ui.close(dialog.form);
    let kind = dialog.kind;
    match dialog.purpose {
        GitConfirmPurpose::RunAction => match result {
            bevel::ModalResult::Yes => {
                app.save_project_excluding_after(
                    ui,
                    &dialog.protected_paths,
                    crate::app::PendingAfterSave::GitAction { kind: kind.clone() },
                );
            }
            bevel::ModalResult::No
                if crate::shell::git_reload::discard_unsaved_changes(app, ui) =>
            {
                run_reloading_action(app, ui, &kind);
            }
            _ => {}
        },
        GitConfirmPurpose::ConfirmAction => {
            if result == bevel::ModalResult::Ok {
                match kind {
                    GitConfirmKind::DiscardRow(path) => discard_row_now(app, ui, &path),
                    GitConfirmKind::AbortMerge => abort_merge_now(app, ui),
                    _ => {}
                }
            }
        }
        GitConfirmPurpose::Commit => match result {
            bevel::ModalResult::Yes => {
                commit_on_confirmed(app, ui, true, &dialog.protected_paths);
            }
            bevel::ModalResult::No => {
                commit_on_confirmed(app, ui, false, &dialog.protected_paths);
            }
            _ => {}
        },
        GitConfirmPurpose::PullFinished => match result {
            bevel::ModalResult::No => {
                if crate::shell::git_reload::discard_unsaved_changes(app, ui) {
                    app.git.pull_notice = None;
                    app.git.notice = "Reloaded the project from disk.".to_owned();
                    app.git.notice_error = false;
                    status::set_message(ui, app.status, "Reloaded the project from disk.");
                    refresh_git_ui(app, ui);
                }
            }
            _ => {
                // Keep My Edits, or Escape/X: keep the unsaved project as it is.
                refresh_git_ui(app, ui);
            }
        },
    }
    if result == bevel::ModalResult::Cancel {
        app.cancel_remaining_after_save_actions();
    }
}

fn close_confirm_dialog(app: &mut App, ui: &mut Ui<Msg>) {
    if let Some(dialog) = app.git.confirm_dialog.take() {
        ui.close(dialog.form);
    }
}

#[allow(clippy::too_many_arguments)]
fn show_git_confirm(
    app: &mut App,
    ui: &mut Ui<Msg>,
    purpose: GitConfirmPurpose,
    kind: GitConfirmKind,
    protected_paths: Vec<String>,
    caption: &str,
    heading: &str,
    detail: &str,
    buttons: &[(&str, bevel::ModalResult)],
) {
    close_confirm_dialog(app, ui);
    let width = 520;
    let mut detail_height = 0;
    for line in detail.lines() {
        let chars = line.chars().count().max(1);
        detail_height += chars.div_ceil(63) as i32 * 16;
    }
    let detail_height = detail_height.max(16);
    let heading_y = 14;
    let detail_y = 40;
    let buttons_y = detail_y + detail_height + 14;
    let height = buttons_y + 23 + 12;
    let default_index = if purpose == GitConfirmPurpose::ConfirmAction {
        buttons.len().saturating_sub(1)
    } else {
        0
    };
    let response_kind = kind.clone();
    let mut form = ui
        .form()
        .caption(caption)
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(move |result| {
            Msg::Git(GitMsg::ConfirmResult {
                kind: response_kind.clone(),
                result,
            })
        });
    let heading_label = form.add(
        Label::new(heading)
            .show_accel_char(false)
            .bold(true)
            .word_wrap(true)
            .bounds(14, heading_y, width - 28, 20),
    );
    let detail_label = form.add(
        Label::new(detail)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, detail_y, width - 28, detail_height),
    );
    let widths: Vec<i32> = buttons
        .iter()
        .map(|(caption, _)| {
            let visible = caption.replace('&', "");
            (visible.chars().count() as i32 * 7 + 18).clamp(75, 170)
        })
        .collect();
    let gap = 8;
    let total = widths.iter().sum::<i32>() + gap * (buttons.len().saturating_sub(1) as i32);
    let mut x = (width - 12 - total).max(12);
    let mut default_button = None;
    for (index, ((caption, result), button_width)) in buttons.iter().zip(widths.iter()).enumerate()
    {
        let mut button =
            Button::new(*caption)
                .modal_result(*result)
                .bounds(x, buttons_y, *button_width, 23);
        if index == default_index {
            button = button.default(true);
        }
        if *result == bevel::ModalResult::Cancel {
            button = button.cancel(true);
        }
        let handle = form.add(button);
        if index == default_index {
            default_button = Some(handle);
        }
        x += button_width + gap;
    }
    if let Some(button) = default_button {
        form.ui().focus(button);
    }
    app.git.confirm_dialog = Some(GitConfirmDialog {
        form: form.id(),
        kind,
        purpose,
        protected_paths,
        heading: heading_label,
        detail: detail_label,
    });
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

fn handle_pull_finished(
    app: &mut App,
    ui: &mut Ui<Msg>,
    error_plain: Option<String>,
    success_plain: String,
) {
    if app.has_unsaved_changes() {
        let message = "Pull finished, but the open project has unsaved edits.".to_owned();
        app.git.pull_notice = Some(message.clone());
        app.git.notice = message.clone();
        app.git.notice_error = false;
        if let Some(plain) = error_plain {
            app.log_output(ui, format!("Pull result: {plain}"));
        }
        status::set_message(ui, app.status, message.clone());
        show_git_confirm(
            app,
            ui,
            GitConfirmPurpose::PullFinished,
            GitConfirmKind::PullFinished,
            Vec::new(),
            "Pull Finished",
            "The pull finished while you have unsaved edits.",
            "Keep your edits in the open project, or reload the project and its tabs from disk. Reloading discards your unsaved edits.",
            &[
                ("Keep My &Edits", ModalResult::Yes),
                ("&Reload from Disk", ModalResult::No),
            ],
        );
        refresh_git_ui(app, ui);
        return;
    }
    let _ = crate::shell::git_reload::reload_project_from_disk(app, ui);
    app.git.pull_notice = None;
    match error_plain {
        Some(plain) if plain.to_lowercase().contains("conflict") => {
            let message = "Pull stopped because of merge conflicts.".to_owned();
            app.git.notice = message.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, message);
        }
        Some(plain) => {
            app.git.notice = plain.clone();
            app.git.notice_error = true;
            status::set_message(ui, app.status, plain);
        }
        None => {
            app.git.notice = success_plain.clone();
            app.git.notice_error = false;
            status::set_message(ui, app.status, success_plain);
        }
    }
    refresh_git_ui(app, ui);
}

fn start_network(app: &mut App, ui: &mut Ui<Msg>, operation: GitOperation) {
    if matches!(operation, GitOperation::Pull) {
        request_reloading_action(app, ui, GitConfirmKind::Pull, Vec::new());
        return;
    }
    start_network_now(app, ui, operation);
}

fn start_network_now(app: &mut App, ui: &mut Ui<Msg>, operation: GitOperation) {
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
    app.git.pull_notice = None;
    app.git.network_token = app.git.network_token.wrapping_add(1);
    let token = app.git.network_token;
    app.git.busy = Some(operation);
    app.git.touch();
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
    if row >= app.git.rows.len() {
        return;
    }
    let list = app.git.widgets.list;
    let Some(rect) = ui.widget_rect(list) else {
        return;
    };
    let Some(origin) = ui.form_client_origin(app.form) else {
        return;
    };
    let client = Point::new(rect.x - origin.x + point.x, rect.y - origin.y + point.y);
    ui[list].select(Some(row));
    show_row_context_menu(app, ui, row, client);
}

/// Handles the Apps key / Shift+F10 over the Git changes list. The form-level
/// context menu receives client coordinates, so it arms the same row menu as a
/// right click.
pub(crate) fn list_keyboard_context_menu(app: &mut App, ui: &mut Ui<Msg>, point: Point) -> bool {
    let list = app.git.widgets.list;
    if !ui.has_focus(list) {
        return false;
    }
    let Some(row) = ui[list].selection() else {
        return false;
    };
    let Some(rect) = ui.widget_rect(list) else {
        return false;
    };
    let Some(origin) = ui.form_client_origin(app.form) else {
        return false;
    };
    let local_x = point.x - (rect.x - origin.x);
    let local_y = point.y - (rect.y - origin.y);
    if local_x < 0 || local_y < 0 || local_x >= rect.width || local_y >= rect.height {
        return false;
    }
    show_row_context_menu(app, ui, row, point);
    true
}

fn show_row_context_menu(app: &mut App, ui: &mut Ui<Msg>, row: usize, client: Point) {
    let Some(entry) = app.git.rows.get(row).cloned() else {
        return;
    };
    let stage = entry.file.unstaged.is_some() || entry.file.untracked || entry.file.conflicted;
    let unstage = entry.file.staged.is_some();
    let action = |caption: &str, action: GitRowAction, enabled: bool| {
        MenuItem::new(caption)
            .enabled(enabled)
            .on_click(Msg::Git(GitMsg::RowAction { row, action }))
    };
    let mut menu = Menu::new();
    if entry.file.conflicted {
        menu = menu
            .item(action("Open File", GitRowAction::OpenFile, true))
            .item(action("Open Diff", GitRowAction::Diff, true))
            .separator()
            .item(action("Use Mine", GitRowAction::UseMine, true))
            .item(action("Use Theirs", GitRowAction::UseTheirs, true))
            .item(action("Mark as Resolved", GitRowAction::MarkResolved, true))
            .separator()
            .item(action("Stage", GitRowAction::Stage, stage))
            .separator()
            .item(action("Git History", GitRowAction::History, true));
    } else {
        menu = menu
            .item(action("Open &Diff", GitRowAction::Diff, true))
            .separator()
            .item(action("&Stage", GitRowAction::Stage, stage))
            .item(action("&Unstage", GitRowAction::Unstage, unstage))
            .item(action(
                "&Discard Changes",
                GitRowAction::DiscardChanges,
                true,
            ))
            .separator()
            .item(action("Git &History", GitRowAction::History, true));
    }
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
                .client_size(width, height)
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
                    .bounds(width - 12 - 75 - 8 - 78, height - 35, 75, 23),
            );
            form.add(
                Button::new("Cancel")
                    .cancel(true)
                    .modal_result(ModalResult::Cancel)
                    .bounds(width - 12 - 78, height - 35, 78, 23),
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
                .client_size(width, height)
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
                    .bounds(width - 12 - 75 - 8 - 78, height - 35, 75, 23),
            );
            form.add(
                Button::new("Cancel")
                    .cancel(true)
                    .modal_result(ModalResult::Cancel)
                    .bounds(width - 12 - 78, height - 35, 78, 23),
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
            request_switch_branch(app, ui, &name);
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
    let output = crate::dialogs::new_project::git_command()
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
                    app.git.set_git_available(true);
                    app.git
                        .set_repository(Some(repo.root().to_path_buf()), false);
                    app.git.first_status = true;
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
            app.git.set_git_available(false);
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
