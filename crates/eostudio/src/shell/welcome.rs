//! The Welcome start page shown while no project is open: New, Open and
//! Import actions, recent projects with folder and date, and a compact
//! shortcut list, all in plain sunken panels.

use std::path::PathBuf;

use bevel::{
    Align, Bevel, Button, Canvas, ColorRole, DockHost, DockPanel, Handle, Label, LinkLabel, Panel,
    ScrollBox, Ui,
};
use eostudio::icons::{self, Icon};

use crate::msg::{MenuMsg, Msg, ViewMsg};
use crate::settings::{RECENT_LIMIT, Settings};

/// Stable dock panel id of the welcome page.
pub const WELCOME_ID: &str = "welcome";
/// Stable dock panel id of the open-project Start page.
pub const EMPTY_WORKSPACE_ID: &str = "workspace";

const MARGIN: i32 = 10;
const GAP: i32 = 6;
const PAD: i32 = 6;
const SHORTCUT_COUNT: usize = 8;
fn short_hint(text: &str) -> String {
    const MAX: usize = 80;
    if text.chars().count() <= MAX {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(MAX - 1).collect();
    out.push('\u{2026}');
    out
}

fn ceil_div(value: i32, divisor: i32) -> i32 {
    let quotient = value / divisor;
    if value % divisor == 0 {
        quotient
    } else {
        quotient + 1
    }
}

/// One recent-project row on the Welcome page.
#[derive(Debug, Clone)]
pub struct WelcomeRecentRow {
    link: Handle<LinkLabel<Msg>>,
    date: Handle<Label>,
    remove: Option<Handle<LinkLabel<Msg>>>,
    full_caption: String,
    date_text: String,
}

/// Handles of the Welcome page's widgets so it can reflow on resize.
#[derive(Debug, Clone)]
pub struct WelcomeLayout {
    pub panel: Handle<DockPanel>,
    pub scroll: Handle<ScrollBox>,
    pub root: Handle<Panel>,
    pub(crate) panel_start: Handle<Panel>,
    pub(crate) panel_recent: Handle<Panel>,
    pub(crate) panel_shortcuts: Handle<Panel>,
    caption_recent: Handle<Label>,
    caption_shortcuts: Handle<Label>,
    title: Handle<Label>,
    subtitle: Handle<Label>,
    blurb: Handle<Label>,
    new_button: Handle<Button<Msg>>,
    open_button: Handle<Button<Msg>>,
    import_button: Handle<Button<Msg>>,
    empty_recent: Option<Handle<Label>>,
    rows: Vec<WelcomeRecentRow>,
    footnote: Handle<Label>,
    shortcut_keys: Vec<Handle<Label>>,
    shortcut_descs: Vec<Handle<Label>>,
}

/// Rebuilds the Welcome buttons' icons for a new light/dark face.
pub fn refresh_theme(ui: &mut Ui<Msg>, layout: &WelcomeLayout) {
    ui[layout.new_button].set_image(Some(icons::image(Icon::New)));
    ui[layout.open_button].set_image(Some(icons::image(Icon::Open)));
    ui[layout.import_button].set_image(Some(icons::image(Icon::Import)));
}

/// Adds the welcome document to `host` and returns its layout handles.
pub fn show_welcome(
    ui: &mut Ui<Msg>,
    host: Handle<DockHost<Msg>>,
    settings: &Settings,
    notice: Option<&str>,
) -> WelcomeLayout {
    let recent_projects = &settings.recent_projects;
    let scroll = ScrollBox::new();
    let (panel, scroll) = ui.dock_document(
        host,
        DockPanel::new("Welcome").id(WELCOME_ID).closable(false),
        scroll,
    );
    ui.add(
        scroll,
        Canvas::new()
            .align(Align::Client)
            .enabled(false)
            .on_resize(|size| {
                Msg::View(ViewMsg::WelcomeResize {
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
                .bounds(PAD, PAD - 1, 160, 16),
        );
        (p, label)
    };
    let panel_start = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .bounds(0, 0, 100, 100),
    );
    let (panel_recent, caption_recent) = make_panel(ui, "Recent Projects");
    let (panel_shortcuts, caption_shortcuts) = make_panel(ui, "Shortcuts");

    let title = ui.add(
        panel_start,
        Label::new("EO Studio")
            .show_accel_char(false)
            .bold(true)
            .font_size(26)
            .auto_size(false)
            .bounds(PAD, 0, 300, 34),
    );
    let subtitle = ui.add(
        panel_start,
        Label::new("Source-controlled data studio for Endless Online")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .auto_size(false)
            .bounds(PAD, 0, 400, 18),
    );
    let blurb = ui.add(
        panel_start,
        Label::new(
            "Edit the data files of an Endless Online server and client \u{2014} items, NPCs, \
             maps, quests, graphics and texts \u{2014} and export them back to Vanilla, EOSERV, \
             Deep or REOSERV formats.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .bounds(PAD, 0, 400, 38),
    );
    let new_button = ui.add(
        panel_start,
        Button::new("&New Project\u{2026}")
            .image(icons::image(Icon::New))
            .bounds(0, 0, 152, 28)
            .with_hint(format!(
                "Create a new EO Studio project ({})",
                bevel::Shortcut::command('n')
            ))
            .on_click(Msg::Menu(MenuMsg::NewProject)),
    );
    let open_button = ui.add(
        panel_start,
        Button::new("&Open Project\u{2026}")
            .image(icons::image(Icon::Open))
            .bounds(0, 0, 156, 28)
            .with_hint(format!(
                "Open an existing project folder ({})",
                bevel::Shortcut::command('o')
            ))
            .on_click(Msg::Menu(MenuMsg::OpenProject)),
    );
    let import_button = ui.add(
        panel_start,
        Button::new("&Import\u{2026}")
            .image(icons::image(Icon::Import))
            .bounds(0, 0, 124, 28)
            .with_hint("Create a project from Vanilla, EOSERV, Deep or REOSERV server files")
            .on_click(Msg::Menu(MenuMsg::ImportProject)),
    );

    let mut rows = Vec::new();
    let mut empty_recent = None;
    if recent_projects.is_empty() {
        empty_recent = Some(
            ui.add(
                panel_recent,
                Label::new(
                    "No recent projects yet. Create a new project, open an existing folder or \
                     import server files.",
                )
                .show_accel_char(false)
                .word_wrap(true)
                .auto_size(false)
                .text_color(ColorRole::GrayText)
                .bounds(PAD, 0, 300, 36),
            ),
        );
    } else {
        for path in recent_projects.iter().take(RECENT_LIMIT) {
            let exists = crate::display::project_folder_exists(path);
            let caption = crate::display::recent_project_caption(path);
            let date_text = settings.recent_project_date(path).unwrap_or_default();
            let full_caption = caption.clone();
            let file = PathBuf::from(path.clone());
            if exists {
                let link = ui.add(
                    panel_recent,
                    LinkLabel::new(caption)
                        .auto_size(false)
                        .bounds(0, 0, 300, 18)
                        .with_hint(short_hint(&crate::display::recent_project_tooltip(path)))
                        .on_click(Msg::Menu(MenuMsg::OpenRecent(file))),
                );
                let date = ui.add(
                    panel_recent,
                    Label::new(date_text.clone())
                        .show_accel_char(false)
                        .auto_size(false)
                        .text_color(ColorRole::GrayText)
                        .bounds(0, 0, 80, 18),
                );
                rows.push(WelcomeRecentRow {
                    link,
                    date,
                    remove: None,
                    full_caption,
                    date_text,
                });
            } else {
                let link = ui.add(
                    panel_recent,
                    LinkLabel::new(caption)
                        .auto_size(false)
                        .enabled(false)
                        .bounds(0, 0, 260, 18)
                        .with_hint(short_hint(&format!("{path} \u{2014} not found"))),
                );
                let date = ui.add(
                    panel_recent,
                    Label::new(date_text.clone())
                        .show_accel_char(false)
                        .auto_size(false)
                        .text_color(ColorRole::GrayText)
                        .bounds(0, 0, 80, 18),
                );
                let remove = ui.add(
                    panel_recent,
                    LinkLabel::new("Remove")
                        .auto_size(false)
                        .bounds(0, 0, 60, 18)
                        .with_hint("Remove this missing project from the list")
                        .on_click(Msg::Menu(MenuMsg::RemoveRecent(file))),
                );
                rows.push(WelcomeRecentRow {
                    link,
                    date,
                    remove: Some(remove),
                    full_caption,
                    date_text,
                });
            }
        }
    }
    let footnote = ui.add(
        panel_recent,
        Label::new(notice.unwrap_or(
            "Open a project to browse its records, maps and quests in the Project tree.",
        ))
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .text_color(ColorRole::GrayText)
        .bounds(PAD, 0, 300, 32),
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
                    .bounds(0, 0, 90, 16),
            ),
        );
    }

    let layout = WelcomeLayout {
        panel,
        scroll,
        root,
        panel_start,
        panel_recent,
        panel_shortcuts,
        caption_recent,
        caption_shortcuts,
        title,
        subtitle,
        blurb,
        new_button,
        open_button,
        import_button,
        empty_recent,
        rows,
        footnote,
        shortcut_keys,
        shortcut_descs,
    };
    layout_welcome(ui, &layout, 1024, 640);
    ui.focus(layout.new_button);
    layout
}

/// Reflows the welcome page panels for the available viewport.
pub fn layout_welcome(ui: &mut Ui<Msg>, layout: &WelcomeLayout, width: i32, height: i32) {
    let width = width.max(360);
    let height = height.max(260);
    let line_h = ui.text_size("Ag", false).height.max(14);
    let bold_h = ui.text_size("Ag", true).height.max(line_h);
    let caption_h = bold_h + 1;
    let row_h = (line_h + 4).max(19);
    let button_h = (line_h + 12).max(28);

    let wide = width >= 1500;
    let col_count = if wide { 3 } else { 1 };
    // Keep the whole page a readable width on very wide windows, centred.
    let block_w = (width - MARGIN * 2).clamp(280, 1200);
    let block_x = MARGIN + ((width - MARGIN * 2 - block_w).max(0) / 2);
    let col_w = if wide {
        ((block_w - GAP * (col_count - 1)) / col_count).max(200)
    } else {
        block_w
    };

    let blurb_w = col_w - PAD * 2;
    let blurb_lines = 2.max(ceil_div(
        ui.text_size(
            "Edit the data files of an Endless Online server and client \u{2014} items, NPCs, maps, quests, graphics and texts \u{2014} and export them back to Vanilla, EOSERV, Deep or REOSERV formats.",
            false,
        )
        .width,
        blurb_w,
    ));
    let blurb_h = blurb_lines * line_h;
    let btn_pad = 36;
    let new_w = (ui.text_size("New Project\u{2026}", false).width + btn_pad).max(152);
    let open_w = (ui.text_size("Open Project\u{2026}", false).width + btn_pad).max(156);
    let import_w = (ui.text_size("Import\u{2026}", false).width + btn_pad).max(124);
    let actions_fit_row = new_w + GAP + open_w + GAP + import_w <= col_w - PAD * 2;
    let actions_h = if actions_fit_row {
        button_h
    } else {
        button_h * 3 + GAP * 2
    };
    let title_h = 34.max(ui.text_size("EO Studio", true).height + 10);
    let start_content_h = title_h + 2 + line_h + 2 + blurb_h + 6 + actions_h;
    let start_h = PAD * 2 + start_content_h;
    let shortcut_rows = (SHORTCUT_COUNT / 2) as i32;
    let shortcuts_h = PAD * 2 + caption_h + 4 + shortcut_rows * row_h;
    let footnote_text = ui[layout.footnote].caption().to_owned();
    let recent_inner = col_w - PAD * 2;
    let footnote_lines = ceil_div(ui.text_size(&footnote_text, false).width, recent_inner).max(1);
    let footnote_h = footnote_lines * line_h + 2;
    let recent_rows = if layout.rows.is_empty() {
        0
    } else {
        layout.rows.len().min(RECENT_LIMIT) as i32
    };
    let empty_h = if layout.rows.is_empty() {
        line_h * 3
    } else {
        0
    };
    let recent_h = PAD * 2 + caption_h + 4 + empty_h + recent_rows * (row_h + 1) + 4 + footnote_h;

    let content_h = if wide {
        start_h.max(recent_h).max(shortcuts_h)
    } else {
        start_h + GAP + recent_h + GAP + shortcuts_h
    };
    let root_h = (content_h + MARGIN * 2).max(height);
    ui[layout.root].set_bounds(0, 0, width, root_h);

    let content_caption = |ui: &mut Ui<Msg>, handle: Handle<Label>| {
        ui[handle].set_bounds(PAD, PAD - 1, col_w - PAD * 2, caption_h);
    };
    content_caption(ui, layout.caption_recent);
    content_caption(ui, layout.caption_shortcuts);

    let (start_rect, recent_rect, shortcuts_rect) = if wide {
        (
            (block_x, MARGIN, col_w, start_h),
            (block_x + col_w + GAP, MARGIN, col_w, recent_h),
            (block_x + (col_w + GAP) * 2, MARGIN, col_w, shortcuts_h),
        )
    } else {
        (
            (block_x, MARGIN, col_w, start_h),
            (block_x, MARGIN + start_h + GAP, col_w, recent_h),
            (
                block_x,
                MARGIN + start_h + GAP + recent_h + GAP,
                col_w,
                shortcuts_h,
            ),
        )
    };
    ui[layout.panel_start].set_bounds(start_rect.0, start_rect.1, start_rect.2, start_rect.3);
    ui[layout.panel_recent].set_bounds(recent_rect.0, recent_rect.1, recent_rect.2, recent_rect.3);
    ui[layout.panel_shortcuts].set_bounds(
        shortcuts_rect.0,
        shortcuts_rect.1,
        shortcuts_rect.2,
        shortcuts_rect.3,
    );

    // Start panel content, top aligned at its content height.
    let inner_w = col_w - PAD * 2;
    let start_content_y = PAD;
    let mut y = start_content_y;
    ui[layout.title].set_bounds(PAD, y, inner_w, title_h);
    y += title_h + 2;
    ui[layout.subtitle].set_bounds(PAD, y, inner_w, line_h);
    y += line_h + 2;
    ui[layout.blurb].set_bounds(PAD, y, inner_w, blurb_h);
    y += blurb_h + 6;
    if actions_fit_row {
        ui[layout.new_button].set_bounds(PAD, y, new_w, button_h);
        ui[layout.open_button].set_bounds(PAD + new_w + GAP, y, open_w, button_h);
        ui[layout.import_button].set_bounds(
            PAD + new_w + GAP + open_w + GAP,
            y,
            import_w,
            button_h,
        );
    } else {
        let w = new_w.max(open_w).max(import_w).min(inner_w);
        ui[layout.new_button].set_bounds(PAD, y, w, button_h);
        ui[layout.open_button].set_bounds(PAD, y + button_h + GAP, w, button_h);
        ui[layout.import_button].set_bounds(PAD, y + (button_h + GAP) * 2, w, button_h);
    }

    // Recent Projects rows: name/path/date, and Remove for missing folders.
    let recent_inner = recent_rect.2 - PAD * 2;
    let body_y = PAD + caption_h + 4;
    if let Some(empty) = layout.empty_recent {
        let body_h = (recent_rect.3 - body_y - PAD - footnote_h).max(line_h * 2);
        ui[empty].set_bounds(
            PAD,
            body_y + ((body_h - line_h * 3).max(0) / 2),
            recent_inner,
            line_h * 3,
        );
    }
    let footnote_y = recent_rect.3 - PAD - footnote_h;
    ui[layout.footnote].set_bounds(PAD, footnote_y, recent_inner, footnote_h);
    let date_w = layout
        .rows
        .iter()
        .filter(|row| !row.date_text.is_empty())
        .map(|row| ui.text_size(&row.date_text, false).width + 8)
        .max()
        .unwrap_or(0);
    for (index, row) in layout.rows.iter().enumerate() {
        let y = body_y + index as i32 * (row_h + 1);
        let remove_w = if row.remove.is_some() { 62 } else { 0 };
        let date_w_here = if row.date_text.is_empty() { 0 } else { date_w };
        let link_w =
            (recent_inner - date_w_here - remove_w - if date_w_here > 0 { 8 } else { 0 }).max(60);
        let caption = crate::shell::start::fit_text(ui, &row.full_caption, link_w - 2);
        ui[row.link].set_caption(caption);
        ui[row.link].set_bounds(PAD, y, link_w, row_h);
        ui[row.date].set_bounds(PAD + link_w + 8, y, date_w_here, row_h);
        ui[row.date].set_visible(!row.date_text.is_empty());
        if let Some(remove) = row.remove {
            ui[remove].set_bounds(PAD + recent_inner - remove_w, y, remove_w, row_h);
        }
    }

    // Shortcuts in two compact columns.
    let half = ((col_w - PAD * 2 - 12) / 2).max(100);
    let shortcuts = crate::shortcuts::start_page_shortcuts();
    let key_w = shortcuts
        .iter()
        .map(|(key, _)| ui.text_size(key, true).width)
        .max()
        .unwrap_or(0)
        + 8;
    let desc_w = (half - key_w - 3).max(30);
    for index in 0..SHORTCUT_COUNT {
        let col = index / 4;
        let row = index % 4;
        let x = PAD + col as i32 * (half + 12);
        let sy = PAD + caption_h + 4 + row as i32 * row_h;
        ui[layout.shortcut_keys[index]].set_bounds(x, sy, key_w, row_h);
        let desc = crate::shell::start::fit_text(ui, shortcuts[index].1, desc_w);
        ui[layout.shortcut_descs[index]].set_caption(desc);
        ui[layout.shortcut_descs[index]].set_bounds(x + key_w + 3, sy, desc_w, row_h);
    }
}
