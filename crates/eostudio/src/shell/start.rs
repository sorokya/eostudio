//! The open-project Start page: recent documents, problems, Git status,
//! quick create, build targets and a small shortcut list.
//!
//! It is a dock document that refreshes immediately when shown and then on a
//! quarter-second timer only while it is the active document. While hidden its
//! timer is stopped, so it costs nothing.

use std::collections::BTreeSet;
use std::time::Duration;

use bevel::{
    Align, Bevel, Button, Canvas, ColorRole, Column, DockHost, DockPanel, Handle, Image, Label,
    LinkLabel, ListItem, ListView, Panel, ScrollBox, TimerId, Ui,
};
use eostudio::icons::{self, Icon};
use eostudio::table_icons::{table_icon_kind, table_icon_kind_in};
use eostudio::thumbs::{ThumbKey, ThumbSize, record_icon};
use eostudio_core::project::Project;
use eostudio_core::validate::{Problem, Severity};

use crate::app::App;
use crate::display;
use crate::documents::{DocKey, decode_document_key, document_key_available, document_title};
use crate::msg::{Msg, StartMsg};
use crate::settings::{RECENT_DOCUMENTS_LIMIT, Settings};
use crate::shell::build::TargetBuildStatus;

/// How often the visible Start page checks for changed data.
pub const START_TICK: Duration = Duration::from_millis(250);
/// Minimum problem rows shown on the Start page when there is room.
pub const START_PROBLEM_ROWS: usize = 3;
/// Most grouped problem rows the Start page can show on a tall window.
pub const START_PROBLEM_MAX_ROWS: usize = 32;
/// Most build-target rows the Start page list grows to show.
pub const START_BUILD_ROWS: usize = 8;
/// Most recent-document rows the Start page list grows to show.
pub const START_RECENT_ROWS: usize = 10;
/// Size of one shortcut key/description pair on the Start page.
pub const SHORTCUT_COUNT: usize = 8;

const MARGIN: i32 = 10;
const GAP: i32 = 4;
const PAD: i32 = 4;
const LINK_GAP: i32 = 1;

/// One recent document row.
#[derive(Debug, Clone)]
pub struct RecentDocEntry {
    pub key: DocKey,
    pub name: String,
    pub kind: String,
    pub icon: usize,
    /// The record's small graphic key from its schema role, when it has one.
    pub thumb: Option<ThumbKey>,
    /// The decoded record graphic, once the thumbnail service has it.
    pub thumb_image: Option<Image>,
}

/// Git status shown on the Start page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitSummary {
    Checking,
    Repo {
        branch: String,
        changed: usize,
        busy: bool,
    },
    NoRepo {
        git_available: bool,
    },
}

/// The visible caption, hint and icon of a quick-create button.
#[derive(Debug, Clone)]
pub struct QuickPresentation {
    pub caption: String,
    pub hint: String,
    pub icon: Icon,
}

/// A quick-create button target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickAction {
    Table(String),
    Map,
    Quest,
}

/// One plain problem row.
#[derive(Debug, Clone)]
pub struct StartProblemRow {
    pub severity: Severity,
    pub location: String,
    pub message: String,
}

/// One build-target row.
#[derive(Debug, Clone)]
pub struct BuildTargetEntry {
    pub name: String,
    pub label: String,
    pub status: Option<TargetBuildStatus>,
}

/// Snapshot of everything the Start page shows.
#[derive(Debug, Clone, Default)]
pub struct StartModel {
    pub recent_docs: Vec<RecentDocEntry>,
    pub problems: Vec<Problem>,
    pub problem_rows: Vec<StartProblemRow>,
    pub error_count: usize,
    pub warning_count: usize,
    pub info_count: usize,
    pub git: Option<GitSummary>,
    pub quick_actions: Vec<QuickAction>,
    pub quick_presentations: Vec<QuickPresentation>,
    pub build_targets: Vec<BuildTargetEntry>,
}

/// Layout metrics remembered so a data refresh can truncate labels to fit.
#[derive(Debug, Clone)]
pub struct StartGeometry {
    pub width: i32,
    pub height: i32,
    pub problem_link_width: i32,
    pub git_link_width: i32,
    pub recent_name_width: i32,
    pub quick_cols: usize,
    pub quick_rects: Vec<(i32, i32, i32, i32)>,
    pub panel_rects: Vec<(i32, i32, i32, i32)>,
    pub problem_visible_rows: usize,
}

impl Default for StartGeometry {
    fn default() -> Self {
        Self {
            width: 840,
            height: 560,
            problem_link_width: 280,
            git_link_width: 280,
            recent_name_width: 200,
            quick_cols: 2,
            quick_rects: Vec::new(),
            panel_rects: Vec::new(),
            problem_visible_rows: START_PROBLEM_ROWS,
        }
    }
}

/// App-side state of the Start page.
#[derive(Debug, Default)]
pub struct StartState {
    pub timer: Option<TimerId>,
    pub model: StartModel,
    pub geometry: StartGeometry,
    pub fingerprint: u64,
    pub was_active: bool,
    pub last_refresh: Option<std::time::Instant>,
    pub layout_width: i32,
    pub layout_height: i32,
}

/// Handles of the Start page's fixed widgets.
#[derive(Clone)]
pub struct StartPage {
    pub panel: Handle<DockPanel>,
    pub root: Handle<Panel>,
    pub panel_recent: Handle<Panel>,
    pub panel_problems: Handle<Panel>,
    pub panel_git: Handle<Panel>,
    pub panel_quick: Handle<Panel>,
    pub panel_build: Handle<Panel>,
    pub panel_shortcuts: Handle<Panel>,
    pub caption_recent: Handle<Label>,
    pub caption_problems: Handle<Label>,
    pub caption_git: Handle<Label>,
    pub caption_quick: Handle<Label>,
    pub caption_build: Handle<Label>,
    pub caption_shortcuts: Handle<Label>,
    pub recent_list: Handle<ListView<Msg>>,
    pub recent_empty: Handle<Label>,
    pub error_link: Handle<LinkLabel<Msg>>,
    pub warning_link: Handle<LinkLabel<Msg>>,
    pub info_link: Handle<LinkLabel<Msg>>,
    pub problem_links: Vec<Handle<LinkLabel<Msg>>>,
    pub problems_empty: Handle<Label>,
    pub git_branch_link: Handle<LinkLabel<Msg>>,
    pub git_changes_link: Handle<LinkLabel<Msg>>,
    pub git_init_link: Handle<LinkLabel<Msg>>,
    pub git_note: Handle<Label>,
    pub quick_buttons: Vec<Handle<Button<Msg>>>,
    pub build_list: Handle<ListView<Msg>>,
    pub build_empty: Handle<Label>,
    pub build_button: Handle<Button<Msg>>,
    pub shortcut_keys: Vec<Handle<Label>>,
    pub shortcut_descs: Vec<Handle<Label>>,
}

/// Shapes the table list and quick-create actions for the current project.
fn project_key(app: &App) -> Option<String> {
    app.current_project_key.clone().or_else(|| {
        app.open
            .as_ref()
            .map(|open| Settings::project_key(&open.path))
    })
}

fn document_kind(project: Option<&Project>, key: &DocKey) -> String {
    match key {
        DocKey::Record { table, .. } => display::table_singular_title_in(project, table),
        DocKey::Map(_) => "Map".to_owned(),
        DocKey::Quest(_) => "Quest".to_owned(),
        DocKey::Gfx(_) => "Graphics".to_owned(),
        DocKey::GfxSheet { .. } => "Graphic Sheet".to_owned(),
        DocKey::GfxPaint { .. } => "Paint".to_owned(),
        DocKey::Text(file) if file.starts_with("help/") => "Help Page".to_owned(),
        DocKey::Text(_) => "String Table".to_owned(),
        DocKey::Formulas => "Formulas".to_owned(),
        DocKey::ClientDrawing => "Client Drawing".to_owned(),
        DocKey::Schema(_) => "Schema".to_owned(),
        DocKey::GitDiff { .. } => "Diff".to_owned(),
        DocKey::GitHistory { .. } => "History".to_owned(),
        DocKey::LossReport => "Loss Report".to_owned(),
        DocKey::Compare { .. } => "Compare".to_owned(),
        DocKey::GuiScreen(_) => "Interface Screen".to_owned(),
        DocKey::GuiTryIt(_) => "Try It".to_owned(),
        DocKey::GuiTheme => "Colors and Text Styles".to_owned(),
        DocKey::GuiMessages => "Messages".to_owned(),
        DocKey::GuiCompare { .. } => "Compare".to_owned(),
    }
}

/// Finds an already decoded thumbnail for a graphics entry, from the open
/// graphics library document or thumbnails already cached by the Project tree
/// or reference fields. Never asks the thumbnail service to decode one.
fn ready_gfx_thumbnail(
    app: &App,
    project: &Project,
    file: &str,
    id: u32,
) -> Option<(ThumbKey, Image)> {
    let entry_key = ThumbKey::entry(file, id, ThumbSize::Large64);
    if let Some(gfx) = app
        .documents
        .iter()
        .filter_map(|document| document.gfx.as_ref())
        .find(|gfx| gfx.file == file)
        && let Some(index) = gfx.image_indices.get(&id)
        && let Some(image) = gfx.images.get(*index)
    {
        return Some((entry_key, image.clone()));
    }
    if let Some(image) = app
        .ref_ui
        .service()
        .and_then(|service| service.get(&entry_key))
    {
        return Some((entry_key, image));
    }
    let ids = project.gfx_ids(file);
    let entry = eostudio_core::gfx_lib::group_entries(file, &ids)
        .into_iter()
        .find(|entry| entry.id == id)?;
    let mut resources = Vec::new();
    if let Some(resource) = eostudio_core::gfx_ids::icon_resource(file, i64::from(id)) {
        resources.push(resource);
    }
    if let Some(resource) = entry.primary_resource(file) {
        resources.push(resource);
    }
    resources.push(id);
    resources.sort_unstable();
    resources.dedup();
    for resource in resources {
        let key = ThumbKey::new(file, resource, ThumbSize::Small16);
        if let Some(image) = app.tree.cached_thumbnail(&key) {
            return Some((key, image));
        }
        if let Some(image) = app.ref_ui.service().and_then(|service| service.get(&key)) {
            return Some((key, image));
        }
    }
    None
}

fn document_icon(project: Option<&Project>, key: &DocKey) -> Icon {
    match key {
        DocKey::Record { table, .. } => table_icon_kind_in(project, table),
        DocKey::Map(_) => table_icon_kind("maps"),
        DocKey::Quest(_) => table_icon_kind("quests"),
        DocKey::Gfx(_) | DocKey::GfxSheet { .. } | DocKey::GfxPaint { .. } => {
            table_icon_kind("graphics")
        }
        DocKey::Text(file) if file.starts_with("help/") => table_icon_kind("help"),
        DocKey::Text(_) => table_icon_kind("strings"),
        DocKey::Formulas => table_icon_kind("formulas"),
        DocKey::ClientDrawing => table_icon_kind("graphics"),
        DocKey::Schema(_) => table_icon_kind("schemas"),
        DocKey::GitDiff { .. } | DocKey::GitHistory { .. } => Icon::GitHistory,
        DocKey::LossReport => Icon::Default,
        DocKey::Compare { .. } => Icon::Default,
        DocKey::GuiScreen(_) | DocKey::GuiTheme | DocKey::GuiMessages => {
            table_icon_kind("interface")
        }
        DocKey::GuiCompare { .. } => Icon::Default,
        DocKey::GuiTryIt(_) => table_icon_kind("graphics"),
    }
}

pub fn is_recordable_document(key: &DocKey) -> bool {
    matches!(
        key,
        DocKey::Record { .. }
            | DocKey::Map(_)
            | DocKey::Quest(_)
            | DocKey::Gfx(_)
            | DocKey::GfxSheet { .. }
            | DocKey::GfxPaint { .. }
            | DocKey::Text(_)
            | DocKey::Formulas
            | DocKey::Schema(_)
            | DocKey::Compare { .. }
            | DocKey::GuiScreen(_)
            | DocKey::GuiTheme
            | DocKey::GuiMessages
    )
}

/// The top four record tables by record count, then Map and Quest.
fn quick_actions(project: &Project) -> Vec<QuickAction> {
    let mut tables: Vec<(String, usize)> = project
        .tables
        .iter()
        .filter(|(table, _)| project.schema(table).is_some())
        .map(|(table, records)| (table.clone(), records.len()))
        .collect();
    tables.sort_by(|left, right| {
        right
            .1
            .cmp(&left.1)
            .then_with(|| {
                crate::shell::project_tree::table_order_rank(&left.0)
                    .cmp(&crate::shell::project_tree::table_order_rank(&right.0))
            })
            .then_with(|| {
                display::table_title_in(Some(project), &left.0)
                    .cmp(&display::table_title_in(Some(project), &right.0))
            })
    });
    let mut actions: Vec<QuickAction> = tables
        .into_iter()
        .take(4)
        .map(|(table, _)| QuickAction::Table(table))
        .collect();
    actions.push(QuickAction::Map);
    actions.push(QuickAction::Quest);
    actions
}

fn quick_caption(project: &Project, action: &QuickAction) -> String {
    match action {
        QuickAction::Table(table) => {
            format!(
                "New {}\u{2026}",
                display::table_singular_title_in(Some(project), table)
            )
        }
        QuickAction::Map => "New Map\u{2026}".to_owned(),
        QuickAction::Quest => "New Quest\u{2026}".to_owned(),
    }
}

fn quick_hint(project: &Project, action: &QuickAction) -> String {
    match action {
        QuickAction::Table(table) => format!(
            "Create a new {}",
            display::table_singular_noun_in(Some(project), table)
        ),
        QuickAction::Map => "Create a new map".to_owned(),
        QuickAction::Quest => "Create a new quest".to_owned(),
    }
}

fn quick_icon(project: &Project, action: &QuickAction) -> Icon {
    match action {
        QuickAction::Table(table) => table_icon_kind_in(Some(project), table),
        QuickAction::Map => table_icon_kind("maps"),
        QuickAction::Quest => table_icon_kind("quests"),
    }
}

/// Builds the data shown on the Start page from the live app state.
pub fn build_model(app: &App) -> StartModel {
    let Some(open) = app.open.as_ref() else {
        return StartModel::default();
    };
    let project = open.project.as_ref();
    let mut recent_docs = Vec::new();
    if let Some(project_key) = project_key(app) {
        let mut seen = BTreeSet::new();
        for encoded in app
            .settings
            .recent_documents_for(&project_key)
            .into_iter()
            .take(RECENT_DOCUMENTS_LIMIT)
        {
            let Some(key) = decode_document_key(&encoded) else {
                continue;
            };
            if !seen.insert(encoded) || !is_recordable_document(&key) {
                continue;
            }
            if !document_key_available(project, &key) {
                continue;
            }
            let (thumb, thumb_image) = match &key {
                DocKey::Record {
                    table,
                    key: record_key,
                } => {
                    let thumb = project
                        .tables
                        .get(table)
                        .and_then(|records| records.get(record_key))
                        .and_then(|record| record_icon(project, table, record))
                        .filter(|thumb| {
                            project
                                .graphics
                                .files
                                .get(&thumb.gfx_file)
                                .is_some_and(|gfx| gfx.bitmaps.contains_key(&thumb.resource_id))
                        });
                    let image = thumb.as_ref().and_then(|thumb| {
                        let service = app.ref_ui.service()?;
                        if let Some(image) = service.get(thumb) {
                            Some(image)
                        } else {
                            let _ = service.request(thumb.clone());
                            None
                        }
                    });
                    (thumb, image)
                }
                DocKey::GfxSheet { file, id } | DocKey::GfxPaint { file, id } => {
                    match ready_gfx_thumbnail(app, project, file, *id) {
                        Some((thumb, image)) => (Some(thumb), Some(image)),
                        None => (Some(ThumbKey::entry(file, *id, ThumbSize::Large64)), None),
                    }
                }
                _ => (None, None),
            };
            recent_docs.push(RecentDocEntry {
                name: document_title(Some(project), &key),
                kind: document_kind(Some(project), &key),
                icon: document_icon(Some(project), &key).index(),
                thumb,
                thumb_image,
                key,
            });
        }
    }

    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    let mut info_count = 0usize;
    for problem in app.problem_state.all() {
        match problem.severity {
            Severity::Error => error_count += 1,
            Severity::Warning => warning_count += 1,
            Severity::Info => info_count += 1,
        }
    }
    let grouped =
        crate::shell::problems::grouped_problem_rows(Some(project), app.problem_state.all());
    let problem_rows: Vec<StartProblemRow> = grouped
        .iter()
        .take(START_PROBLEM_MAX_ROWS)
        .map(|row| StartProblemRow {
            severity: row.problem.severity,
            location: row.location.clone(),
            message: row.message.clone(),
        })
        .collect();
    let problems: Vec<Problem> = grouped
        .iter()
        .take(START_PROBLEM_MAX_ROWS)
        .map(|row| row.problem.clone())
        .collect();

    let git = if !app.git.checked {
        Some(GitSummary::Checking)
    } else if app.git.repo_root.is_some() && !app.git.not_repo {
        let branch = app
            .git
            .branches
            .current
            .clone()
            .or_else(|| {
                app.git
                    .branches
                    .branches
                    .iter()
                    .find(|branch| branch.is_current)
                    .map(|branch| branch.name.clone())
            })
            .unwrap_or_else(|| "No commits yet".to_owned());
        Some(GitSummary::Repo {
            branch,
            changed: app.git.status.len(),
            busy: app.git.busy.is_some(),
        })
    } else {
        Some(GitSummary::NoRepo {
            git_available: app.git.git_available,
        })
    };

    let build_targets =
        eostudio_core::project::ordered_target_names(&open.project.manifest.targets)
            .into_iter()
            .filter_map(|name| {
                open.project.manifest.targets.get(&name).map(|target| {
                    let status = app.build_state.target_results.get(&name).cloned();
                    BuildTargetEntry {
                        name,
                        label: display::target_name(target.format).to_owned(),
                        status,
                    }
                })
            })
            .collect();

    StartModel {
        recent_docs,
        problems,
        problem_rows,
        error_count,
        warning_count,
        info_count,
        git,
        quick_actions: quick_actions(project),
        quick_presentations: quick_actions(project)
            .iter()
            .map(|action| QuickPresentation {
                caption: quick_caption(project, action),
                hint: quick_hint(project, action),
                icon: quick_icon(project, action),
            })
            .collect(),
        build_targets,
    }
}

/// Cheap change detector for the Start page data.
pub fn fingerprint(app: &App) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    app.open_generation.hash(&mut hasher);
    0u8.hash(&mut hasher);
    if let Some(open) = app.open.as_ref() {
        open.project.revision().hash(&mut hasher);
    }
    app.problem_state.revision.hash(&mut hasher);
    app.git.revision.hash(&mut hasher);
    app.build_state.target_results_revision.hash(&mut hasher);
    app.build_state.active_token.hash(&mut hasher);
    app.settings.recent_documents_revision.hash(&mut hasher);
    hasher.finish()
}

/// Truncates `text` with an ellipsis so it fits in `max_width` pixels.
pub fn fit_text(ui: &Ui<Msg>, text: &str, max_width: i32) -> String {
    if max_width <= 12 || text.is_empty() {
        return String::new();
    }
    if ui.text_size(text, false).width <= max_width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('\u{2026}');
        if ui.text_size(&candidate, false).width <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut out: String = chars[..low].iter().collect();
    out.truncate(out.trim_end().len());
    out.push('\u{2026}');
    out
}

/// Creates the Start page document in `host`.
pub fn create(ui: &mut Ui<Msg>, host: Handle<DockHost<Msg>>, title: &str, id: &str) -> StartPage {
    let scroll = ScrollBox::new();
    let (panel, scroll) =
        ui.dock_document(host, DockPanel::new(title).id(id).closable(false), scroll);
    // Transparent probe behind the page reports the document's viewport size on layout.
    ui.add(
        scroll,
        Canvas::new()
            .align(Align::Client)
            .enabled(false)
            .on_resize(|size| {
                Msg::Start(StartMsg::Resize {
                    width: size.width,
                    height: size.height,
                })
            }),
    );
    let root = ui.add(
        scroll,
        Panel::new().bevel_outer(Bevel::None).bounds(0, 0, 800, 600),
    );

    let make_panel = |ui: &mut Ui<Msg>, caption: &str| {
        let p = ui.add(
            root,
            Panel::new()
                .bevel_outer(Bevel::Lowered)
                .bounds(0, 0, 100, 100),
        );
        let label = ui.add(
            p,
            Label::new(caption)
                .show_accel_char(false)
                .bold(true)
                .auto_size(false)
                .bounds(PAD, PAD - 2, 120, 16),
        );
        (p, label)
    };

    let (panel_recent, caption_recent) = make_panel(ui, "Recent Documents");
    let (panel_quick, caption_quick) = make_panel(ui, "Quick Create");
    let (panel_problems, caption_problems) = make_panel(ui, "Problems");
    let (panel_git, caption_git) = make_panel(ui, "Git");
    let (panel_build, caption_build) = make_panel(ui, "Build Targets");
    let (panel_shortcuts, caption_shortcuts) = make_panel(ui, "Shortcuts");

    let recent_list = ui.add(
        panel_recent,
        ListView::new()
            .with_accessible_name("Recent Documents")
            .row_select(true)
            .show_header(true)
            .hide_selection(false)
            .with_images(icons::image_list())
            .column(Column::new("Name").with_width(220))
            .column(Column::new("Kind").with_width(110))
            .bounds(0, 0, 100, 100)
            .on_activate(|row| Msg::Start(StartMsg::OpenRecentDocument(row))),
    );
    let recent_empty = ui.add(
        panel_recent,
        Label::new("No recent documents yet. Open a record, map or quest from the Project tree.")
            .show_accel_char(false)
            .word_wrap(true)
            .auto_size(false)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 100, 32),
    );

    let mut quick_buttons = Vec::new();
    for index in 0..6 {
        quick_buttons.push(
            ui.add(
                panel_quick,
                Button::new("New Item\u{2026}")
                    .image(icons::image(Icon::New))
                    .bounds(0, 0, 120, 25)
                    .on_click(Msg::Start(StartMsg::QuickCreate(index))),
            ),
        );
    }

    let error_link = ui.add(
        panel_problems,
        LinkLabel::new("Errors (0)")
            .auto_size(false)
            .image(icons::image(Icon::Error))
            .with_hint("Show errors in the Problems panel")
            .bounds(0, 0, 120, 18)
            .on_click(Msg::Start(StartMsg::ShowProblemsSeverity(0))),
    );
    let warning_link = ui.add(
        panel_problems,
        LinkLabel::new("Warnings (0)")
            .auto_size(false)
            .image(icons::image(Icon::Warning))
            .with_hint("Show warnings in the Problems panel")
            .bounds(0, 0, 120, 18)
            .on_click(Msg::Start(StartMsg::ShowProblemsSeverity(1))),
    );
    let info_link = ui.add(
        panel_problems,
        LinkLabel::new("Info (0)")
            .auto_size(false)
            .image(icons::image(Icon::Info))
            .with_hint("Show info items in the Problems panel")
            .bounds(0, 0, 120, 18)
            .on_click(Msg::Start(StartMsg::ShowProblemsSeverity(2))),
    );
    let mut problem_links = Vec::new();
    for index in 0..START_PROBLEM_MAX_ROWS {
        problem_links.push(
            ui.add(
                panel_problems,
                LinkLabel::new("Problem")
                    .auto_size(false)
                    .image(icons::image(Icon::Error))
                    .with_hint("Go to this problem")
                    .bounds(0, 0, 200, 18)
                    .on_click(Msg::Start(StartMsg::OpenProblem(index))),
            ),
        );
    }
    let problems_empty = ui.add(
        panel_problems,
        Label::new("No problems found.")
            .show_accel_char(false)
            .auto_size(false)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 160, 18),
    );

    let git_branch_link = ui.add(
        panel_git,
        LinkLabel::new("Branch: main")
            .auto_size(false)
            .image(icons::image(Icon::GitBranch))
            .with_hint("Open the Git panel")
            .bounds(0, 0, 200, 18)
            .on_click(Msg::Start(StartMsg::OpenGitPanel)),
    );
    let git_changes_link = ui.add(
        panel_git,
        LinkLabel::new("No changed files")
            .auto_size(false)
            .image(icons::image(Icon::GitCommit))
            .with_hint("Open the Git panel")
            .bounds(0, 0, 200, 18)
            .on_click(Msg::Start(StartMsg::OpenGitPanel)),
    );
    let git_init_link = ui.add(
        panel_git,
        LinkLabel::new("Create Repository\u{2026}")
            .auto_size(false)
            .image(icons::image(Icon::GitInit))
            .with_hint("Create a Git repository in this project folder")
            .bounds(0, 0, 200, 18)
            .on_click(Msg::Git(crate::msg::GitMsg::InitRepository)),
    );
    let git_note = ui.add(
        panel_git,
        Label::new("Git is not installed on this computer.")
            .show_accel_char(false)
            .auto_size(false)
            .word_wrap(true)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 200, 32),
    );

    let build_list = ui.add(
        panel_build,
        ListView::new()
            .with_accessible_name("Build Targets")
            .row_select(true)
            .show_header(true)
            .hide_selection(false)
            .column(Column::new("Target").with_width(120))
            .column(Column::new("Last Built").with_width(90))
            .column(Column::new("Result").with_width(130))
            .bounds(0, 0, 200, 100)
            .on_activate(|row| Msg::Start(StartMsg::BuildTargetRow(row))),
    );
    let build_empty = ui.add(
        panel_build,
        Label::new("No build targets yet. Use Build > Manage Targets\u{2026} to add one.")
            .show_accel_char(false)
            .word_wrap(true)
            .auto_size(false)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 200, 32),
    );
    let build_button = ui.add(
        panel_build,
        Button::new("Build")
            .bounds(0, 0, 84, 25)
            .with_hint("Build the selected target")
            .on_click(Msg::Start(StartMsg::BuildSelected)),
    );

    let mut shortcut_keys = Vec::new();
    let mut shortcut_descs = Vec::new();
    for (key, desc) in crate::shortcuts::start_page_shortcuts() {
        shortcut_keys.push(
            ui.add(
                panel_shortcuts,
                Label::new(key)
                    .show_accel_char(false)
                    .bold(true)
                    .auto_size(false)
                    .bounds(0, 0, 60, 16),
            ),
        );
        shortcut_descs.push(
            ui.add(
                panel_shortcuts,
                Label::new(desc)
                    .show_accel_char(false)
                    .auto_size(false)
                    .bounds(0, 0, 100, 16),
            ),
        );
    }

    StartPage {
        panel,
        root,
        panel_recent,
        panel_problems,
        panel_git,
        panel_quick,
        panel_build,
        panel_shortcuts,
        caption_recent,
        caption_problems,
        caption_git,
        caption_quick,
        caption_build,
        caption_shortcuts,
        recent_list,
        recent_empty,
        error_link,
        warning_link,
        info_link,
        problem_links,
        problems_empty,
        git_branch_link,
        git_changes_link,
        git_init_link,
        git_note,
        quick_buttons,
        build_list,
        build_empty,
        build_button,
        shortcut_keys,
        shortcut_descs,
    }
}

fn list_height_for(rows: usize, row_h: i32, header_h: i32, border: i32) -> i32 {
    border * 2 + header_h + rows as i32 * row_h + 2
}

/// Lays out all panels and widgets for the viewport `width` × `height` and
/// applies `model` to them.
pub fn layout_and_apply(
    ui: &mut Ui<Msg>,
    page: &StartPage,
    model: &StartModel,
    geom: &mut StartGeometry,
    width: i32,
    height: i32,
) {
    let width = width.max(320);
    let height = height.max(220);
    geom.width = width;
    geom.height = height;

    let line_h = ui.text_size("Ag", false).height.max(14);
    let bold_h = ui.text_size("Ag", true).height.max(line_h);
    let caption_h = bold_h + 1;
    let link_h = (line_h + 4).max(17);
    let row_h = (line_h + 3).max(17);
    let button_h = (line_h + 6).max(24);
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0);
    // Bevel report headers follow the font: the text line plus 2 px above and below.
    let header_h = metrics.header_height.max(line_h + 4);

    let three_columns = width >= 2400;
    let panel_count_height = height - MARGIN * 2;
    let cols: Vec<Vec<PanelKind>> = if three_columns {
        vec![
            vec![PanelKind::Recent, PanelKind::Quick],
            vec![PanelKind::Problems, PanelKind::Git],
            vec![PanelKind::Build, PanelKind::Shortcuts],
        ]
    } else {
        vec![
            vec![PanelKind::Recent, PanelKind::Quick, PanelKind::Problems],
            vec![PanelKind::Git, PanelKind::Build, PanelKind::Shortcuts],
        ]
    };
    let col_count = cols.len() as i32;
    let col_w = ((width - MARGIN * 2 - GAP * (col_count - 1)).max(260) / col_count).max(180);

    // Estimate quick-create columns from the action captions and font.
    let max_quick_w = model
        .quick_presentations
        .iter()
        .map(|presentation| ui.text_size(&presentation.caption, false).width + 16 + 4 + 24)
        .max()
        .unwrap_or(120);
    let quick_inner_w = col_w - PAD * 2;
    geom.quick_cols = if model.quick_actions.len() > 1 {
        (((quick_inner_w + GAP) / (max_quick_w + GAP)).clamp(1, 3)) as usize
    } else {
        1
    };
    let quick_rows = if model.quick_actions.is_empty() {
        0
    } else {
        model.quick_actions.len().div_ceil(geom.quick_cols)
    };
    let quick_h =
        PAD * 2 + caption_h + 4 + quick_rows as i32 * button_h + (quick_rows as i32 - 1).max(0) * 4;

    let problems_body_h = |rows: i32| -> i32 {
        PAD * 2
            + caption_h
            + 4
            + link_h
            + 3
            + if model.problems.is_empty() {
                2 * line_h + 4
            } else {
                rows * link_h + LINK_GAP * (rows - 1).max(0)
            }
    };
    let problems_min_h = problems_body_h(START_PROBLEM_ROWS as i32);

    let git_lines = match &model.git {
        Some(GitSummary::Repo { .. }) => 2,
        _ => 1,
    };
    let git_h = PAD * 2 + caption_h + 4 + git_lines * link_h + (git_lines - 1).max(0) * LINK_GAP;

    let build_rows = model.build_targets.len().clamp(1, START_BUILD_ROWS) as i32;
    let build_h = PAD * 2
        + caption_h
        + 4
        + list_height_for(build_rows as usize, row_h, header_h, border)
        + 4
        + button_h;

    let shortcut_rows = (SHORTCUT_COUNT / 2) as i32;
    let shortcuts_h = PAD * 2 + caption_h + 4 + shortcut_rows * row_h;

    let recent_rows = model.recent_docs.len().clamp(3, START_RECENT_ROWS) as i32;
    let recent_min_h = PAD * 2
        + caption_h
        + 4
        + list_height_for(recent_rows as usize, row_h, header_h, border).max(line_h * 3 + 10);

    let min_height = |kind: PanelKind| -> i32 {
        match kind {
            PanelKind::Recent => recent_min_h,
            PanelKind::Quick => quick_h,
            PanelKind::Problems => problems_min_h,
            PanelKind::Git => git_h,
            PanelKind::Build => build_h,
            PanelKind::Shortcuts => shortcuts_h,
        }
    };

    // All panels are content-sized. Problems may use the space left in its
    // column to show more grouped rows, but stops at the number it has.
    let total_problem_rows = if model.problems.is_empty() {
        0
    } else {
        model
            .problem_rows
            .len()
            .clamp(START_PROBLEM_ROWS, START_PROBLEM_MAX_ROWS)
    };
    let mut panel_heights: std::collections::BTreeMap<PanelKind, i32> =
        std::collections::BTreeMap::new();
    for col in &cols {
        let base_total: i32 = col.iter().map(|kind| min_height(*kind)).sum::<i32>()
            + GAP * (col.len() as i32 - 1).max(0);
        let extra = (panel_count_height - base_total).max(0);
        for kind in col {
            let h = if *kind == PanelKind::Problems && total_problem_rows > START_PROBLEM_ROWS {
                let allowed = min_height(*kind) + extra;
                let fixed = PAD * 2 + caption_h + 4 + link_h + 3;
                let stride = link_h + LINK_GAP;
                let capacity =
                    ((allowed - fixed + LINK_GAP) / stride).max(START_PROBLEM_ROWS as i32) as usize;
                let rows = total_problem_rows.min(capacity).max(START_PROBLEM_ROWS);
                problems_body_h(rows as i32)
            } else {
                min_height(*kind)
            };
            panel_heights.insert(*kind, h);
        }
    }
    let mut col_bottoms = Vec::new();
    for col in &cols {
        let mut bottom = MARGIN;
        for (index, kind) in col.iter().enumerate() {
            let h = panel_heights
                .get(kind)
                .copied()
                .unwrap_or_else(|| min_height(*kind));
            bottom += h + if index + 1 < col.len() { GAP } else { 0 };
        }
        col_bottoms.push(bottom);
    }
    let needed_h = col_bottoms
        .iter()
        .copied()
        .max()
        .unwrap_or(panel_count_height + MARGIN)
        + MARGIN;
    let root_h = needed_h.max(height);
    ui[page.root].set_bounds(0, 0, width, root_h);

    geom.panel_rects.clear();
    geom.quick_rects.clear();

    let mut panel_rects: std::collections::BTreeMap<PanelKind, (i32, i32, i32, i32)> =
        std::collections::BTreeMap::new();
    for (col_index, col) in cols.iter().enumerate() {
        let col_x = MARGIN + col_index as i32 * (col_w + GAP);
        let mut y = MARGIN;
        for kind in col {
            let h = panel_heights
                .get(kind)
                .copied()
                .unwrap_or_else(|| min_height(*kind));
            panel_rects.insert(*kind, (col_x, y, col_w, h));
            y += h + GAP;
        }
    }
    for (kind, rect) in &panel_rects {
        let handle = match kind {
            PanelKind::Recent => page.panel_recent,
            PanelKind::Problems => page.panel_problems,
            PanelKind::Git => page.panel_git,
            PanelKind::Quick => page.panel_quick,
            PanelKind::Build => page.panel_build,
            PanelKind::Shortcuts => page.panel_shortcuts,
        };
        ui[handle].set_bounds(rect.0, rect.1, rect.2, rect.3);
        geom.panel_rects.push(*rect);
    }

    // Layout each panel's children.
    let inner_x = PAD;
    let inner_w = (col_w - PAD * 2).max(80);
    let content_caption = |ui: &mut Ui<Msg>, label: Handle<Label>| {
        ui[label].set_bounds(PAD, PAD - 1, inner_w, caption_h);
    };
    content_caption(ui, page.caption_recent);
    content_caption(ui, page.caption_quick);
    content_caption(ui, page.caption_problems);
    content_caption(ui, page.caption_git);
    content_caption(ui, page.caption_build);
    content_caption(ui, page.caption_shortcuts);
    let content_y = PAD + caption_h + 4;

    // Recent Documents.
    {
        let (_, _, _, h) = panel_rects[&PanelKind::Recent];
        let body_h = (h - content_y - PAD).max(line_h * 2);
        let scroll_w = if model.recent_docs.len() > START_RECENT_ROWS {
            metrics.scrollbar_size.max(0)
        } else {
            0
        };
        let available = (inner_w - border * 2 - scroll_w - 2).max(80);
        let kind_w = if available > 300 { 120 } else { 96 };
        let name_w = (available - kind_w).max(70);
        geom.recent_name_width = name_w;
        ui[page.recent_list].set_row_height(row_h);
        ui[page.recent_list].set_column_width(0, name_w);
        ui[page.recent_list].set_column_width(1, kind_w);
        ui[page.recent_list].set_bounds(inner_x, content_y, inner_w, body_h);
        ui[page.recent_empty].set_bounds(inner_x, content_y, inner_w, body_h.min(line_h * 3));
    }
    // Quick Create.
    {
        let (_, _, _, h) = panel_rects[&PanelKind::Quick];
        let cols_n = geom.quick_cols.max(1);
        let rows_n = if model.quick_actions.is_empty() {
            0
        } else {
            model.quick_actions.len().div_ceil(cols_n)
        };
        let btn_w = ((inner_w - GAP * (cols_n as i32 - 1)) / cols_n as i32).max(80);
        let mut positions = Vec::new();
        for index in 0..model.quick_actions.len().min(page.quick_buttons.len()) {
            let row = index / cols_n;
            let col = index % cols_n;
            let x = inner_x + col as i32 * (btn_w + GAP);
            let y = content_y + row as i32 * (button_h + 4);
            positions.push((x, y, btn_w, button_h));
        }
        let _ = h;
        geom.quick_rects = positions.clone();
        for (index, button) in page.quick_buttons.iter().enumerate() {
            if let Some(rect) = positions.get(index) {
                ui[*button].set_bounds(rect.0, rect.1, rect.2, rect.3);
            } else {
                ui[*button].set_bounds(inner_x, content_y, btn_w, button_h);
            }
        }
        let _ = rows_n;
    }
    // Problems.
    {
        let (_, _, _, h) = panel_rects[&PanelKind::Problems];
        let fixed = PAD * 2 + caption_h + 4 + link_h + 3;
        let stride = link_h + LINK_GAP;
        geom.problem_visible_rows = if model.problems.is_empty() {
            0
        } else {
            let capacity =
                ((h - fixed + LINK_GAP) / stride).max(START_PROBLEM_ROWS as i32) as usize;
            total_problem_rows.min(capacity).max(START_PROBLEM_ROWS)
        };
        let count_captions = [
            format!("Errors ({})", model.error_count),
            format!("Warnings ({})", model.warning_count),
            format!("Info ({})", model.info_count),
        ];
        let icon_extra = 16 + 4 + 4;
        let count_links = [page.error_link, page.warning_link, page.info_link];
        let mut count_widths: Vec<i32> = count_captions
            .iter()
            .map(|caption| ui.text_size(caption, false).width + icon_extra)
            .collect();
        let mut total: i32 = count_widths.iter().sum::<i32>() + GAP * 2;
        if total > inner_w {
            for (index, link) in count_links.iter().enumerate() {
                ui[*link].set_image(None);
                count_widths[index] = ui.text_size(&count_captions[index], false).width + 6;
            }
            total = count_widths.iter().sum::<i32>() + GAP * 2;
        } else {
            let count_icons = [Icon::Error, Icon::Warning, Icon::Info];
            for (link, icon) in count_links.iter().zip(count_icons) {
                ui[*link].set_image(Some(icons::image(icon)));
            }
        }
        let _ = total;
        let mut link_x = inner_x;
        for (index, link) in count_links.iter().enumerate() {
            let width = count_widths[index];
            ui[*link].set_bounds(link_x, content_y, width, link_h);
            link_x += width + GAP;
        }
        let links_y = content_y + link_h + 3;
        geom.problem_link_width = (inner_w - 26).max(40);
        for (index, link) in page.problem_links.iter().enumerate() {
            let y = links_y + index as i32 * (link_h + LINK_GAP);
            ui[*link].set_bounds(inner_x, y, inner_w, link_h);
            if index >= geom.problem_visible_rows {
                ui[*link].set_visible(false);
                ui[*link].set_tab_stop(false);
            }
        }
        ui[page.problems_empty].set_bounds(inner_x, links_y, inner_w, 2 * line_h + 2);
    }
    // Git.
    {
        let (_, _, _, _h) = panel_rects[&PanelKind::Git];
        geom.git_link_width = (inner_w - 26).max(40);
        ui[page.git_branch_link].set_bounds(inner_x, content_y, inner_w, link_h);
        ui[page.git_changes_link].set_bounds(
            inner_x,
            content_y + link_h + LINK_GAP,
            inner_w,
            link_h,
        );
        ui[page.git_init_link].set_bounds(inner_x, content_y, inner_w, link_h);
        ui[page.git_note].set_bounds(inner_x, content_y, inner_w, line_h * 2 + 4);
    }
    // Build Targets.
    {
        let (_, _, _, h) = panel_rects[&PanelKind::Build];
        let btn_w = ui.text_size("Build", false).width + 44;
        let btn_y = h - PAD - button_h;
        let list_h = (btn_y - 4 - content_y).max(row_h + header_h + border * 2);
        let scroll_w = if model.build_targets.len() > START_BUILD_ROWS {
            metrics.scrollbar_size.max(0)
        } else {
            0
        };
        let usable_w = (inner_w - border * 2 - scroll_w - 2).max(120);
        let target_need = model
            .build_targets
            .iter()
            .map(|target| ui.text_size(&target.label, false).width)
            .max()
            .unwrap_or(40)
            + 14;
        let time_need = (0..model.build_targets.len())
            .map(|index| match model.build_targets[index].status.as_ref() {
                Some(status) => ui.text_size(&status.time, false).width,
                None => ui.text_size("Not built yet", false).width,
            })
            .max()
            .unwrap_or_else(|| ui.text_size("00:00:00", false).width)
            .max(ui.text_size("00:00:00", false).width)
            + 14;
        let mut target_w = target_need.clamp(70, (usable_w - 4).max(70));
        let mut time_w = time_need.clamp(64, (usable_w - 4).max(64));
        if target_w + time_w + 70 + 4 > usable_w {
            let available = (usable_w - 4 - 70).max(110);
            let total = target_w + time_w;
            target_w = (target_w * available / total).max(60);
            time_w = (available - target_w).max(56);
            target_w = (usable_w - 4 - time_w).max(60);
        }
        let result_w = (usable_w - target_w - time_w - 4).max(60);
        ui[page.build_list].set_row_height(row_h);
        ui[page.build_list].set_column_width(0, target_w);
        ui[page.build_list].set_column_width(1, time_w);
        ui[page.build_list].set_column_width(2, result_w);
        ui[page.build_list].set_bounds(inner_x, content_y, inner_w, list_h);
        ui[page.build_empty].set_bounds(inner_x, content_y, inner_w, list_h.min(line_h * 3));
        ui[page.build_button].set_bounds(inner_x, btn_y, btn_w.max(84), button_h);
    }
    // Shortcuts: two compact columns.
    {
        let gap = 12;
        let half = ((inner_w - gap) / 2).max(100);
        let shortcuts = crate::shortcuts::start_page_shortcuts();
        let key_w = shortcuts
            .iter()
            .map(|(key, _)| ui.text_size(key, true).width)
            .max()
            .unwrap_or(0)
            + 8;
        let desc_w = (half - key_w - 4).max(30);
        for index in 0..SHORTCUT_COUNT {
            let col = index / 4;
            let row = index % 4;
            let x = inner_x + col as i32 * (half + gap);
            let y = content_y + row as i32 * row_h;
            ui[page.shortcut_keys[index]].set_bounds(x, y, key_w, row_h);
            let desc = fit_text(ui, shortcuts[index].1, desc_w);
            ui[page.shortcut_descs[index]].set_caption(desc);
            ui[page.shortcut_descs[index]].set_bounds(x + key_w + 3, y, desc_w, row_h);
        }
    }

    apply_model(ui, page, model, geom);
}

/// Applies the data snapshot to the fixed page widgets.
pub fn apply_model(ui: &mut Ui<Msg>, page: &StartPage, model: &StartModel, geom: &StartGeometry) {
    ui[page.git_branch_link].set_image(Some(icons::image(Icon::GitBranch)));
    ui[page.git_changes_link].set_image(Some(icons::image(Icon::GitCommit)));
    ui[page.git_init_link].set_image(Some(icons::image(Icon::GitInit)));
    // Recent documents.
    let mut recent_images = icons::image_list();
    let recent_items: Vec<ListItem> = model
        .recent_docs
        .iter()
        .map(|entry| {
            let icon = match entry.thumb_image.as_ref() {
                Some(image) => recent_images.push(image.clone()),
                None => entry.icon,
            };
            ListItem::new(entry.name.clone())
                .image(icon)
                .subitem(entry.kind.clone())
        })
        .collect();
    let has_recent = !recent_items.is_empty();
    ui[page.recent_list].set_images(recent_images);
    ui[page.recent_list].set_items(recent_items);
    ui[page.recent_list].set_visible(has_recent);
    ui[page.recent_list].set_tab_stop(has_recent);
    ui[page.recent_empty].set_visible(!has_recent);

    // Problems.
    ui[page.error_link].set_caption(format!("Errors ({})", model.error_count));
    ui[page.warning_link].set_caption(format!("Warnings ({})", model.warning_count));
    ui[page.info_link].set_caption(format!("Info ({})", model.info_count));
    ui[page.error_link].set_enabled(model.error_count > 0);
    ui[page.warning_link].set_enabled(model.warning_count > 0);
    ui[page.info_link].set_enabled(model.info_count > 0);
    for (index, link) in page.problem_links.iter().enumerate() {
        if index < geom.problem_visible_rows
            && let Some(problem) = model.problem_rows.get(index)
        {
            let caption = fit_text(
                ui,
                &format!("{}: {}", problem.location, problem.message),
                geom.problem_link_width,
            );
            ui[*link].set_caption(caption);
            let icon = match problem.severity {
                Severity::Error => Icon::Error,
                Severity::Warning => Icon::Warning,
                Severity::Info => Icon::Info,
            };
            ui[*link].set_image(Some(icons::image(icon)));
            ui[*link].set_visible(true);
            ui[*link].set_tab_stop(true);
            continue;
        }
        ui[*link].set_visible(false);
        ui[*link].set_tab_stop(false);
    }
    let total_problems = model.error_count + model.warning_count + model.info_count;
    ui[page.problems_empty].set_visible(total_problems == 0);

    // Git.
    match &model.git {
        Some(GitSummary::Checking) => {
            ui[page.git_branch_link].set_visible(false);
            ui[page.git_branch_link].set_tab_stop(false);
            ui[page.git_changes_link].set_visible(false);
            ui[page.git_changes_link].set_tab_stop(false);
            ui[page.git_init_link].set_visible(false);
            ui[page.git_init_link].set_tab_stop(false);
            ui[page.git_note].set_caption("Checking Git...");
            ui[page.git_note].set_visible(true);
        }
        Some(GitSummary::Repo {
            branch,
            changed,
            busy,
        }) => {
            let branch_caption = fit_text(ui, &format!("Branch: {branch}"), geom.git_link_width);
            ui[page.git_branch_link].set_caption(branch_caption);
            ui[page.git_branch_link].set_visible(true);
            ui[page.git_branch_link].set_tab_stop(true);
            let changes_caption = if *busy {
                "Git operation in progress\u{2026}".to_owned()
            } else if *changed == 0 {
                "No changed files".to_owned()
            } else if *changed == 1 {
                "1 changed file".to_owned()
            } else {
                format!("{changed} changed files")
            };
            let changes_caption = fit_text(ui, &changes_caption, geom.git_link_width);
            ui[page.git_changes_link].set_caption(changes_caption);
            ui[page.git_changes_link].set_visible(true);
            ui[page.git_changes_link].set_tab_stop(true);
            ui[page.git_init_link].set_visible(false);
            ui[page.git_init_link].set_tab_stop(false);
            ui[page.git_note].set_visible(false);
        }
        Some(GitSummary::NoRepo { git_available }) => {
            ui[page.git_branch_link].set_visible(false);
            ui[page.git_branch_link].set_tab_stop(false);
            ui[page.git_changes_link].set_visible(false);
            ui[page.git_changes_link].set_tab_stop(false);
            ui[page.git_init_link].set_visible(*git_available);
            ui[page.git_init_link].set_tab_stop(*git_available);
            ui[page.git_note].set_caption("Git is not installed on this computer.");
            ui[page.git_note].set_visible(!*git_available);
        }
        None => {
            ui[page.git_branch_link].set_visible(false);
            ui[page.git_changes_link].set_visible(false);
            ui[page.git_init_link].set_visible(false);
            ui[page.git_note].set_visible(false);
        }
    }

    // Quick create.
    for (index, button) in page.quick_buttons.iter().enumerate() {
        if let Some(presentation) = model.quick_presentations.get(index) {
            ui[*button].set_caption(presentation.caption.clone());
            ui[*button].set_image(Some(icons::image(presentation.icon)));
            ui[*button].set_hint(presentation.hint.clone());
            ui[*button].set_visible(true);
            ui[*button].set_enabled(true);
            ui[*button].set_tab_stop(true);
        } else {
            ui[*button].set_visible(false);
            ui[*button].set_enabled(false);
            ui[*button].set_tab_stop(false);
        }
    }

    // Build targets.
    let build_items: Vec<ListItem> = model
        .build_targets
        .iter()
        .map(|target| {
            let (when, result) = match &target.status {
                Some(status) => (status.time.clone(), status.outcome.clone()),
                None => ("Not built yet".to_owned(), String::new()),
            };
            ListItem::new(target.label.clone())
                .subitem(when)
                .subitem(result)
        })
        .collect();
    let has_targets = !build_items.is_empty();
    ui[page.build_list].set_items(build_items);
    if has_targets && ui[page.build_list].selected().is_none() {
        ui[page.build_list].set_selected(Some(0));
    }
    ui[page.build_list].set_visible(has_targets);
    ui[page.build_list].set_tab_stop(has_targets);
    ui[page.build_empty].set_visible(!has_targets);
    ui[page.build_button].set_enabled(has_targets);
    ui[page.build_button].set_hint(if has_targets {
        "Build the selected target"
    } else {
        "No build targets to build"
    });
}

/// Panel kinds used by the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PanelKind {
    Recent,
    Quick,
    Problems,
    Git,
    Build,
    Shortcuts,
}

/// Focuses the first usable control of the Start page (for Tab and F6).
pub fn focus_first(ui: &mut Ui<Msg>, page: &StartPage) {
    if ui[page.recent_list].is_visible()
        && ui[page.recent_list].is_enabled()
        && !ui[page.recent_list].is_empty()
    {
        ui.focus(page.recent_list);
        return;
    }
    for button in &page.quick_buttons {
        if ui[*button].is_visible() && ui[*button].is_enabled() {
            ui.focus(*button);
            return;
        }
    }
    if ui[page.error_link].is_enabled() {
        ui.focus(page.error_link);
        return;
    }
    if ui[page.build_list].is_visible() && !ui[page.build_list].is_empty() {
        ui.focus(page.build_list);
        return;
    }
    if ui[page.git_branch_link].is_visible() {
        ui.focus(page.git_branch_link);
    }
}

/// Applies a decoded record thumbnail to any matching Recent Documents row while
/// the Start page is visible.
pub fn apply_thumb_ready(app: &mut App, ui: &mut Ui<Msg>, key: &ThumbKey, image: &Image) {
    let Some(page) = app.start_page.clone() else {
        return;
    };
    if ui[app.dock].active_document_id() != Some(crate::shell::welcome::EMPTY_WORKSPACE_ID) {
        return;
    }
    let mut changed = false;
    for entry in &mut app.start_state.model.recent_docs {
        if entry.thumb.as_ref() == Some(key) {
            entry.thumb_image = Some(image.clone());
            changed = true;
        }
    }
    if changed {
        let model = app.start_state.model.clone();
        let geometry = app.start_state.geometry.clone();
        apply_model(ui, &page, &model, &geometry);
    }
}
