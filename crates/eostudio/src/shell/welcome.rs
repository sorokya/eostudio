//! The Welcome start page (shown while no project is open) and the calm placeholder shown
//! in the document area while a project is open but no document tab is.

use std::path::{Path, PathBuf};

use bevel::{Bevel, Button, ColorRole, DockHost, DockPanel, Handle, Label, LinkLabel, Panel, Ui};
use eostudio::icons::{self, Icon};

use crate::msg::{MenuMsg, Msg};
use crate::settings::RECENT_LIMIT;

/// Stable dock panel id of the welcome page.
pub const WELCOME_ID: &str = "welcome";
/// Stable dock panel id of the empty-workspace placeholder.
pub const EMPTY_WORKSPACE_ID: &str = "workspace";

const CONTENT_WIDTH: i32 = 620;

/// Adds the welcome document to `host` and returns its panel handle.
pub fn show_welcome(
    ui: &mut Ui<Msg>,
    host: Handle<DockHost<Msg>>,
    recent_projects: &[String],
) -> Handle<DockPanel> {
    let (panel, root) = ui.dock_document(
        host,
        DockPanel::new("Welcome").id(WELCOME_ID).closable(false),
        Panel::new().bevel_outer(Bevel::None),
    );
    ui.add(
        root,
        Label::new("EO Studio")
            .show_accel_char(false)
            .bold(true)
            .font_size(22)
            .bounds(32, 16, 300, 30),
    );
    ui.add(
        root,
        Label::new("Source-controlled data studio for Endless Online")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(32, 48, 560, 18),
    );
    ui.add(
        root,
        Label::new(
            "Edit the data files of an Endless Online server and client \u{2014} items, NPCs, \
             maps, quests, graphics and texts \u{2014} and export them back to Vanilla, EOSERV \
             or Deep formats.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .bounds(32, 72, CONTENT_WIDTH, 36),
    );

    let actions_y = 116;
    let new_project = ui.add(
        root,
        Button::new("&New Project\u{2026}")
            .image(icons::image(Icon::New))
            .bounds(32, actions_y, 152, 28)
            .hint("Create a new EO Studio project (Ctrl+N)")
            .on_click(Msg::Menu(MenuMsg::NewProject)),
    );
    ui.add(
        root,
        Button::new("&Open Project\u{2026}")
            .image(icons::image(Icon::Open))
            .bounds(192, actions_y, 156, 28)
            .hint("Open an existing project folder (Ctrl+O)")
            .on_click(Msg::Menu(MenuMsg::OpenProject)),
    );
    ui.add(
        root,
        Button::new("&Import\u{2026}")
            .image(icons::image(Icon::Import))
            .bounds(356, actions_y, 124, 28)
            .hint("Create a project from Vanilla, EOSERV or Deep server files")
            .on_click(Msg::Menu(MenuMsg::ImportProject(0))),
    );

    ui.add(
        root,
        Label::new("Recent projects")
            .show_accel_char(false)
            .bold(true)
            .bounds(32, 160, 300, 18),
    );

    let mut y = 184;
    if recent_projects.is_empty() {
        ui.add(
            root,
            Label::new("No recent projects yet. Create one or open a project folder.")
                .show_accel_char(false)
                .text_color(ColorRole::GrayText)
                .bounds(32, y + 4, 560, 18),
        );
    } else {
        for path in recent_projects.iter().take(RECENT_LIMIT) {
            let exists = project_folder_exists(path);
            let name = recent_project_name(path);
            let caption = recent_caption(&name, path, exists);
            if exists {
                ui.add(
                    root,
                    LinkLabel::new(caption)
                        .bounds(32, y, CONTENT_WIDTH, 19)
                        .hint(path.clone())
                        .on_click(Msg::Menu(MenuMsg::OpenRecent(PathBuf::from(path.clone())))),
                );
            } else {
                ui.add(
                    root,
                    LinkLabel::new(caption)
                        .enabled(false)
                        .bounds(32, y, CONTENT_WIDTH - 76, 19)
                        .hint(format!("{path} \u{2014} not found")),
                );
                ui.add(
                    root,
                    LinkLabel::new("Remove")
                        .bounds(CONTENT_WIDTH - 28, y, 60, 19)
                        .hint("Remove this missing project from the list")
                        .on_click(Msg::Menu(MenuMsg::RemoveRecent(PathBuf::from(
                            path.clone(),
                        )))),
                );
            }
            y += 18;
            if y > 372 {
                break;
            }
        }
    }

    // A quiet reminder of the shortcuts a new user needs first.
    ui.add(
        root,
        Label::new(
            "Open a project to browse its records, maps, quests and client data in the \
             Project tree on the left.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .text_color(ColorRole::GrayText)
        .bounds(32, 382, CONTENT_WIDTH, 32),
    );
    ui.focus(new_project);
    panel
}

/// Calm placeholder shown in the document area when a project is open and no document is.
pub fn show_empty_workspace(ui: &mut Ui<Msg>, host: Handle<DockHost<Msg>>) -> Handle<DockPanel> {
    let (panel, root) = ui.dock_document(
        host,
        DockPanel::new("Start")
            .id(EMPTY_WORKSPACE_ID)
            .closable(false)
            .pinnable(false),
        Panel::new().bevel_outer(Bevel::None),
    );
    ui.add(
        root,
        Label::new("No documents open")
            .show_accel_char(false)
            .bold(true)
            .font_size(16)
            .bounds(32, 34, 400, 24),
    );
    ui.add(
        root,
        Label::new("Open a record, map or quest from the Project tree.")
            .show_accel_char(false)
            .bounds(32, 66, 480, 18),
    );
    ui.add(
        root,
        Label::new("Edits are saved with the project; Problems and Find stay in the bottom dock.")
            .show_accel_char(false)
            .word_wrap(true)
            .auto_size(false)
            .text_color(ColorRole::GrayText)
            .bounds(32, 88, 520, 32),
    );
    let rows = [
        ("Ctrl+F", "Find in the project"),
        ("Ctrl+,", "Go to a record or map"),
        ("Ctrl+S", "Save the project"),
        ("Ctrl+W", "Close the active document"),
        ("Ctrl+Tab", "Switch between documents"),
        ("F6", "Switch between panes"),
        ("F1", "Open the help summary"),
    ];
    let mut y = 136;
    for (key, text) in rows {
        ui.add(
            root,
            Label::new(key)
                .show_accel_char(false)
                .bold(true)
                .bounds(32, y, 96, 16),
        );
        ui.add(
            root,
            Label::new(text)
                .show_accel_char(false)
                .text_color(ColorRole::GrayText)
                .bounds(140, y, 380, 16),
        );
        y += 21;
    }
    panel
}

fn project_folder_exists(path: &str) -> bool {
    let path = Path::new(path);
    if path.is_file() {
        return path.file_name().is_some_and(|name| name == "eostudio.toml");
    }
    path.join(eostudio_core::project::MANIFEST_FILE).is_file()
}

fn recent_project_name(path: &str) -> String {
    let path = Path::new(path);
    let manifest_path = if path.is_file() {
        path.to_path_buf()
    } else {
        path.join(eostudio_core::project::MANIFEST_FILE)
    };
    if let Ok(text) = std::fs::read_to_string(manifest_path)
        && let Ok(value) = toml::from_str::<toml::Value>(&text)
        && let Some(name) = value
            .get("name")
            .and_then(toml::Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
    {
        return name.to_owned();
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn recent_caption(name: &str, path: &str, exists: bool) -> String {
    let shown_path = shortened_path(path, 64);
    if exists {
        format!("{name}  \u{2014}  {shown_path}")
    } else {
        format!("{name}  \u{2014}  {shown_path}  (missing)")
    }
}

fn shortened_path(path: &str, max_chars: usize) -> String {
    let count = path.chars().count();
    if count <= max_chars {
        return path.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let tail: String = path.chars().skip(count - keep).collect();
    format!("\u{2026}{tail}")
}
