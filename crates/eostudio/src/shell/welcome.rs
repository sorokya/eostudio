//! The Welcome start page (shown while no project is open) and the calm placeholder shown
//! in the document area while a project is open but no document tab is.

use std::path::{Path, PathBuf};

use bevel::{
    Bevel, Button, Canvas, ColorRole, DockHost, DockPanel, Handle, Label, LinkLabel, Panel, Ui,
};
use eostudio::icons::{self, Icon};

use crate::msg::{MenuMsg, Msg, ViewMsg};
use crate::settings::RECENT_LIMIT;

/// Stable dock panel id of the welcome page.
pub const WELCOME_ID: &str = "welcome";
/// Stable dock panel id of the empty-workspace placeholder.
pub const EMPTY_WORKSPACE_ID: &str = "workspace";

/// Maximum width of the centred start page content block.
const CONTENT_WIDTH: i32 = 620;
/// Side gap kept around the block on narrow windows.
const SIDE_MARGIN: i32 = 32;
const TITLE_Y: i32 = 0;
const SUBTITLE_Y: i32 = 34;
const BLURB_Y: i32 = 58;
const ACTIONS_Y: i32 = 108;
const RECENT_HEADING_Y: i32 = 156;
const RECENT_ROWS_Y: i32 = 180;
const RECENT_ROW_HEIGHT: i32 = 19;

/// One recent-project row on the Welcome page.
#[derive(Debug, Clone)]
pub struct WelcomeRecentRow {
    link: Handle<LinkLabel<Msg>>,
    remove: Option<Handle<LinkLabel<Msg>>>,
}

/// Handles of the Welcome page's widgets so it can recentre on resize.
#[derive(Debug, Clone)]
pub struct WelcomeLayout {
    pub panel: Handle<DockPanel>,
    pub root: Handle<Panel>,
    title: Handle<Label>,
    subtitle: Handle<Label>,
    blurb: Handle<Label>,
    new_button: Handle<Button<Msg>>,
    open_button: Handle<Button<Msg>>,
    import_button: Handle<Button<Msg>>,
    recent_heading: Handle<Label>,
    empty_recent: Option<Handle<Label>>,
    rows: Vec<WelcomeRecentRow>,
    footnote: Handle<Label>,
}

/// Adds the welcome document to `host` and returns its layout handles.
pub fn show_welcome(
    ui: &mut Ui<Msg>,
    host: Handle<DockHost<Msg>>,
    recent_projects: &[String],
) -> WelcomeLayout {
    let (panel, root) = ui.dock_document(
        host,
        DockPanel::new("Welcome").id(WELCOME_ID).closable(false),
        Panel::new().bevel_outer(Bevel::None),
    );
    let title = ui.add(
        root,
        Label::new("EO Studio")
            .show_accel_char(false)
            .bold(true)
            .font_size(26)
            .bounds(0, 0, 300, 34),
    );
    let subtitle = ui.add(
        root,
        Label::new("Source-controlled data studio for Endless Online")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 560, 18),
    );
    let blurb = ui.add(
        root,
        Label::new(
            "Edit the data files of an Endless Online server and client \u{2014} items, NPCs, \
             maps, quests, graphics and texts \u{2014} and export them back to Vanilla, EOSERV \
             or Deep formats.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .bounds(0, 0, CONTENT_WIDTH, 36),
    );
    let new_button = ui.add(
        root,
        Button::new("&New Project\u{2026}")
            .image(icons::image(Icon::New))
            .bounds(0, 0, 152, 28)
            .hint("Create a new EO Studio project (Ctrl+N)")
            .on_click(Msg::Menu(MenuMsg::NewProject)),
    );
    let open_button = ui.add(
        root,
        Button::new("&Open Project\u{2026}")
            .image(icons::image(Icon::Open))
            .bounds(0, 0, 156, 28)
            .hint("Open an existing project folder (Ctrl+O)")
            .on_click(Msg::Menu(MenuMsg::OpenProject)),
    );
    let import_button = ui.add(
        root,
        Button::new("&Import\u{2026}")
            .image(icons::image(Icon::Import))
            .bounds(0, 0, 124, 28)
            .hint("Create a project from Vanilla, EOSERV or Deep server files")
            .on_click(Msg::Menu(MenuMsg::ImportProject(0))),
    );
    let recent_heading = ui.add(
        root,
        Label::new("Recent projects")
            .show_accel_char(false)
            .bold(true)
            .bounds(0, 0, 300, 18),
    );

    let mut rows = Vec::new();
    let mut empty_recent = None;
    if recent_projects.is_empty() {
        empty_recent = Some(
            ui.add(
                root,
                Label::new("No recent projects yet. Create one or open a project folder.")
                    .show_accel_char(false)
                    .text_color(ColorRole::GrayText)
                    .bounds(0, 0, 560, 18),
            ),
        );
    } else {
        for path in recent_projects.iter().take(RECENT_LIMIT) {
            let exists = project_folder_exists(path);
            let name = recent_project_name(path);
            let caption = recent_caption(&name, path, exists);
            let file = PathBuf::from(path.clone());
            if exists {
                let link = ui.add(
                    root,
                    LinkLabel::new(caption)
                        .bounds(0, 0, CONTENT_WIDTH, RECENT_ROW_HEIGHT)
                        .hint(path.clone())
                        .on_click(Msg::Menu(MenuMsg::OpenRecent(file))),
                );
                rows.push(WelcomeRecentRow { link, remove: None });
            } else {
                let link = ui.add(
                    root,
                    LinkLabel::new(caption)
                        .enabled(false)
                        .bounds(0, 0, CONTENT_WIDTH - 76, RECENT_ROW_HEIGHT)
                        .hint(format!("{path} \u{2014} not found")),
                );
                let remove = ui.add(
                    root,
                    LinkLabel::new("Remove")
                        .bounds(0, 0, 60, RECENT_ROW_HEIGHT)
                        .hint("Remove this missing project from the list")
                        .on_click(Msg::Menu(MenuMsg::RemoveRecent(file))),
                );
                rows.push(WelcomeRecentRow {
                    link,
                    remove: Some(remove),
                });
            }
        }
    }

    // A quiet reminder of the shortcuts a new user needs first.
    let footnote = ui.add(
        root,
        Label::new(
            "Open a project to browse its records, maps, quests and client data in the \
             Project tree on the left.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .text_color(ColorRole::GrayText)
        .bounds(0, 0, CONTENT_WIDTH, 36),
    );
    ui.add(
        root,
        Canvas::new()
            .visible(false)
            .anchors(
                bevel::Anchors::LEFT
                    | bevel::Anchors::RIGHT
                    | bevel::Anchors::TOP
                    | bevel::Anchors::BOTTOM,
            )
            .bounds(0, 0, 1, 1)
            .on_resize(|size| {
                Msg::View(ViewMsg::WelcomeResize {
                    width: size.width,
                    height: size.height,
                })
            }),
    );

    let layout = WelcomeLayout {
        panel,
        root,
        title,
        subtitle,
        blurb,
        new_button,
        open_button,
        import_button,
        recent_heading,
        empty_recent,
        rows,
        footnote,
    };
    layout_welcome(ui, &layout, 1024, 640);
    layout
}

/// Centres the start page block horizontally and vertically, keeping a
/// readable maximum width on large windows.
pub fn layout_welcome(ui: &mut Ui<Msg>, layout: &WelcomeLayout, width: i32, height: i32) {
    let width = width.max(320);
    let block_w = CONTENT_WIDTH.min((width - 2 * SIDE_MARGIN).max(280));
    let x = ((width - block_w) / 2).max(SIDE_MARGIN / 2);
    let recent_h = if layout.rows.is_empty() {
        22
    } else {
        layout.rows.len() as i32 * RECENT_ROW_HEIGHT
    };
    let footnote_y = RECENT_ROWS_Y + recent_h + 22;
    let total_h = footnote_y + 36;
    let top = if height > total_h + 32 {
        ((height - total_h) / 2).max(16)
    } else {
        16
    };

    ui[layout.title].set_bounds(x, top + TITLE_Y, block_w, 34);
    ui[layout.subtitle].set_bounds(x, top + SUBTITLE_Y, block_w, 18);
    ui[layout.blurb].set_bounds(x, top + BLURB_Y, block_w, 38);

    let actions_y = top + ACTIONS_Y;
    ui[layout.new_button].set_bounds(x, actions_y, 152, 28);
    ui[layout.open_button].set_bounds(x + 160, actions_y, 156, 28);
    ui[layout.import_button].set_bounds(x + 324, actions_y, 124, 28);

    ui[layout.recent_heading].set_bounds(x, top + RECENT_HEADING_Y, block_w, 18);
    if let Some(empty) = layout.empty_recent {
        ui[empty].set_bounds(x, top + RECENT_ROWS_Y + 4, block_w, 18);
    }
    for (index, row) in layout.rows.iter().enumerate() {
        let y = top + RECENT_ROWS_Y + index as i32 * RECENT_ROW_HEIGHT;
        if let Some(remove) = row.remove {
            ui[row.link].set_bounds(x, y, (block_w - 76).max(80), RECENT_ROW_HEIGHT);
            ui[remove].set_bounds(x + block_w - 28, y, 60, RECENT_ROW_HEIGHT);
        } else {
            ui[row.link].set_bounds(x, y, block_w, RECENT_ROW_HEIGHT);
        }
    }
    ui[layout.footnote].set_bounds(x, top + footnote_y, block_w, 36);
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
