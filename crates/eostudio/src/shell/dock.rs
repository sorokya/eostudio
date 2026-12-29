//! The docked workspace: Project (left), Problems and Output (bottom tabs) and the central
//! document area.

use std::sync::{Arc, Mutex};

use bevel::{
    Align, DirtyMarker, DockHost, DockLayout, DockPanel, DockSide, DockSizes, Edit, FormBuilder,
    Handle, Key, ListView, Memo, Menu, MenuItem, Modifiers, Panel, Point, ScrollBars, Shortcut,
    TreeView, Ui,
};

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{DockMsg, MenuMsg, Msg, TreeMsg};
use crate::settings::PROBLEMS_DOCK_DEFAULT_HEIGHT;
use crate::shell::find::{self, FindWidgets};
use crate::shell::git_panel::{self, GitWidgets};
use crate::shell::problems::{self, ProblemsWidgets};
use crate::shell::project_tree;

pub const PROJECT_ID: &str = "project";
pub const PROBLEMS_ID: &str = "problems";
pub const OUTPUT_ID: &str = "output";
pub const FIND_ID: &str = "find";
pub const GIT_ID: &str = "git";

/// Handles to the shell's docked widgets plus the layout at startup.
pub struct DockChrome {
    pub host: Handle<DockHost<Msg>>,
    pub project_panel: Handle<DockPanel>,
    pub problems_panel: Handle<DockPanel>,
    pub output_panel: Handle<DockPanel>,
    pub find_panel: Handle<DockPanel>,
    pub git_panel: Handle<DockPanel>,
    pub find_widgets: FindWidgets,
    pub git_widgets: GitWidgets,
    pub project_filter: Handle<Edit<Msg>>,
    pub project_tree: Handle<TreeView<Msg>>,
    pub tree_tooltip_context: Arc<Mutex<project_tree::TreeTooltipContext>>,
    pub problems_list: Handle<ListView<Msg>>,
    pub problems_widgets: ProblemsWidgets,
    pub output: Handle<Memo<Msg>>,
    pub default_layout: Option<DockLayout>,
}

/// Builds the dock host and its tool panels.
pub fn build(form: &mut FormBuilder<'_, Msg>) -> DockChrome {
    let host = form.add(
        DockHost::new()
            .sizes(DockSizes {
                left: 240,
                right: 220,
                top: 160,
                bottom: PROBLEMS_DOCK_DEFAULT_HEIGHT,
            })
            .dirty_marker(DirtyMarker::Star)
            .tab_close_buttons(true)
            .middle_click_closes(true)
            .active_files_menu(true)
            .on_close_requested(|id| Msg::Dock(DockMsg::CloseRequested(id.to_owned())))
            .on_activate(|id| Msg::Dock(DockMsg::Activate(id.to_owned())))
            .on_state_changed(|id, state| Msg::Dock(DockMsg::StateChanged(id.to_owned(), state)))
            .on_layout_changed(|| Msg::Dock(DockMsg::LayoutChanged))
            .on_document_order_changed(|ids| {
                Msg::Dock(DockMsg::DocumentOrderChanged(
                    ids.iter().map(|id| (*id).to_owned()).collect(),
                ))
            })
            .on_tab_double_click(|id| Msg::Dock(DockMsg::PromoteDocument(id.to_owned())))
            .on_tab_pin_clicked(|id| Msg::Dock(DockMsg::TabPinClicked(id.to_owned()))),
    );

    let project_body = Panel::new().bevel_outer(bevel::Bevel::None);
    let (project_panel, project_body) = form.ui().dock_tool(
        host,
        DockPanel::new("Project").id(PROJECT_ID),
        DockSide::Left,
        project_body,
    );
    let project_filter = form.add_to(
        project_body,
        Edit::new("")
            .placeholder("Filter\u{2026}")
            .accessible_name("Filter records, maps and files")
            .hint("Filter records, maps and files")
            .align(Align::Top)
            .bounds(0, 0, 0, 21)
            .on_change(|text| Msg::Tree(TreeMsg::FilterChanged(text)))
            .on_escape(Msg::Tree(TreeMsg::Escape)),
    );
    let tree_tooltip_context = Arc::new(Mutex::new(project_tree::TreeTooltipContext::default()));
    let project_tree = form.add_to(
        project_body,
        project_tree::initial_tree(tree_tooltip_context.clone()),
    );
    project_tree::show_no_project(form.ui(), project_tree);

    let problems_body = Panel::new().bevel_outer(bevel::Bevel::None);
    let (problems_panel, problems_body) = form.ui().dock_tool(
        host,
        DockPanel::new("Problems").id(PROBLEMS_ID),
        DockSide::Bottom,
        problems_body,
    );
    let problems_widgets = problems::build_panel(form.ui(), problems_body);
    let problems_list = problems_widgets.list;

    let output = Memo::new("")
        .accessible_name("Output")
        .read_only(true)
        .word_wrap(false)
        .scroll_bars(ScrollBars::Both);
    let (output_panel, output) = form.ui().dock_tool(
        host,
        DockPanel::new("Output").id(OUTPUT_ID),
        DockSide::Bottom,
        output,
    );

    let find_body = Panel::new().bevel_outer(bevel::Bevel::None);
    let (find_panel, find_body) = form.ui().dock_tool(
        host,
        DockPanel::new("Find Results").id(FIND_ID),
        DockSide::Bottom,
        find_body,
    );
    let find_widgets = find::build_panel(form.ui(), find_body);

    let git_body = Panel::new().bevel_outer(bevel::Bevel::None);
    let (git_panel, git_body) = form.ui().dock_tool(
        host,
        DockPanel::new("Git").id(GIT_ID),
        DockSide::Bottom,
        git_body,
    );
    let git_widgets = git_panel::build_panel(form.ui(), git_body);

    form.ui().activate_panel(project_panel);
    form.ui().activate_panel(problems_panel);
    let default_layout = form.ui().dock_layout(host);

    DockChrome {
        host,
        project_panel,
        problems_panel,
        output_panel,
        find_panel,
        git_panel,
        find_widgets,
        git_widgets,
        project_filter,
        project_tree,
        tree_tooltip_context,
        problems_list,
        problems_widgets,
        output,
        default_layout,
    }
}

/// Responsive default height for the bottom dock at the current host height:
/// about 23% of the available dock height, clamped so a short 1024x768 window
/// keeps roughly 160 px and a 1920x1080 window gets room for several rows.
pub(crate) fn default_bottom_height(ui: &Ui<Msg>, host: Handle<DockHost<Msg>>) -> i32 {
    bottom_panel_height(ui, host, 23, 130, 220)
}

/// Height for a bottom panel that wants a share of the dock host, clamped to a
/// panel-specific minimum and maximum (for example Find results or Git).
pub(crate) fn bottom_panel_height(
    ui: &Ui<Msg>,
    host: Handle<DockHost<Msg>>,
    percent: i32,
    minimum: i32,
    maximum: i32,
) -> i32 {
    let height = ui
        .widget_rect(host)
        .map(|rect| rect.height)
        .filter(|height| *height > 160)
        .unwrap_or(768);
    ((height * percent) / 100).clamp(minimum.min(maximum), maximum.max(minimum))
}

/// Shows `lines` in the read-only Output pane.
pub fn set_output_lines(ui: &mut Ui<Msg>, output: Handle<Memo<Msg>>, lines: &[String]) {
    let text = lines.join("\n");
    ui[output].set_text(text);
    let end = ui[output].text().len();
    ui[output].set_caret(end);
}

/// Sets the bottom dock height in the current layout (used on startup to restore the
/// remembered Problems height). Silent.
pub(crate) fn set_bottom_height(
    ui: &mut Ui<Msg>,
    host: Handle<DockHost<Msg>>,
    height: i32,
) -> bool {
    let Some(mut layout) = ui.dock_layout(host) else {
        return false;
    };
    let height = height.max(40);
    if layout.sizes.bottom == height {
        return false;
    }
    layout.sizes.bottom = height;
    ui.apply_dock_layout(host, &layout);
    true
}

/// Smallest central document area a saved layout must leave when it is restored
/// in a smaller window. 470 px leaves room for the document frame/tab strip plus
/// a stacked item preview header (176 px preview + 260 px stack rule) at 900x700.
const MIN_DOCUMENT_WIDTH: i32 = 600;
const MIN_DOCUMENT_HEIGHT: i32 = 470;
/// Room for the two surrounding splitters (3 px each, worst case).
const ZONE_SPLITTERS: i32 = 6;

/// Limits a saved layout's zone sizes to the current dock host size when the
/// window is smaller than the one that captured `saved_size`, leaving room for
/// the central document area. Sizes from a larger window are capped or scaled
/// down proportionally rather than squeezing the editor off a smaller window.
pub(crate) fn limit_layout_to_host(
    ui: &Ui<Msg>,
    host: Handle<DockHost<Msg>>,
    layout: &mut DockLayout,
    saved_size: Option<(i32, i32)>,
) {
    let Some((saved_width, saved_height)) = saved_size else {
        return;
    };
    let Some(rect) = ui.widget_rect(host) else {
        return;
    };
    if rect.width <= 40 || rect.height <= 40 {
        return;
    }
    let zone_used = |side: DockSide| {
        layout.panels.iter().any(|panel| {
            !panel.closed && !panel.auto_hidden && panel.floating.is_none() && panel.side == side
        })
    };
    let (left, right, top, bottom) = (
        zone_used(DockSide::Left),
        zone_used(DockSide::Right),
        zone_used(DockSide::Top),
        zone_used(DockSide::Bottom),
    );
    if rect.width < saved_width {
        limit_axis_pair(
            &mut layout.sizes.left,
            left,
            &mut layout.sizes.right,
            right,
            rect.width,
            MIN_DOCUMENT_WIDTH,
        );
    }
    if rect.height < saved_height {
        limit_axis_pair(
            &mut layout.sizes.top,
            top,
            &mut layout.sizes.bottom,
            bottom,
            rect.height,
            MIN_DOCUMENT_HEIGHT,
        );
    }
}

fn limit_axis_pair(
    first: &mut i32,
    first_used: bool,
    second: &mut i32,
    second_used: bool,
    available: i32,
    minimum_document: i32,
) {
    let max_zones = (available - minimum_document - ZONE_SPLITTERS).max(0);
    if !first_used && !second_used {
        return;
    }
    let first_size = if first_used { (*first).max(0) } else { 0 };
    let second_size = if second_used { (*second).max(0) } else { 0 };
    let total = first_size.saturating_add(second_size);
    if total <= max_zones {
        return;
    }
    let usable = max_zones.max(80);
    if first_used && second_used && total > 0 {
        let scaled = (i64::from(first_size) * i64::from(usable) / i64::from(total)) as i32;
        let first_new = scaled.clamp(40, (usable - 40).max(40));
        *first = first_new;
        *second = (usable - first_new).max(40);
    } else if first_used {
        *first = first_size.min(usable).max(40);
    } else {
        *second = second_size.min(usable).max(40);
    }
}

/// Opens the document tab context menu when `point` (form client coordinates)
/// lands on a document tab.
pub(crate) fn tab_context_menu(app: &mut App, ui: &mut Ui<Msg>, point: Point) -> bool {
    let dock = app.dock;
    let Some(origin) = ui.form_client_origin(app.form) else {
        return false;
    };
    let Some(dock_rect) = ui.widget_rect(dock) else {
        return false;
    };
    let host_x = dock_rect.x - origin.x;
    let host_y = dock_rect.y - origin.y;
    let hit = app
        .documents
        .iter()
        .filter(|document| document.open)
        .find_map(|document| {
            let panel_id = document.key.panel_id();
            let tab = ui[dock].tab_rect(&panel_id)?;
            let rect = bevel::Rect::new(host_x + tab.x, host_y + tab.y, tab.width, tab.height);
            rect.contains(point)
                .then(|| (document.key.clone(), document.panel, document.pinned))
        });
    let Some((key, panel, pinned)) = hit else {
        return false;
    };
    let _ = panel;
    let count = app
        .documents
        .iter()
        .filter(|document| document.open)
        .count();
    let show_shortcut = Shortcut::new(
        Key::Char('l'),
        Modifiers {
            shift: true,
            ..Modifiers::CTRL
        },
    );
    let reopen_shortcut = Shortcut::new(
        Key::Char('t'),
        Modifiers {
            shift: true,
            ..Modifiers::CTRL
        },
    );
    let panel_id = key.panel_id();
    let mut menu = Menu::new().item(
        MenuItem::new("&Show in Project Tree")
            .shortcut(show_shortcut)
            .on_click(Msg::Menu(MenuMsg::ShowInProjectTreeFor(key.clone()))),
    );
    if matches!(key, DocKey::Record { .. } | DocKey::Map(_)) {
        menu = menu.item(
            MenuItem::new("Compare &With\u{2026}").on_click(Msg::Compare(
                crate::msg::CompareMsg::PickFromDocument(key.clone()),
            )),
        );
    }
    if let DocKey::GuiScreen(screen) = &key {
        menu = menu.item(
            MenuItem::new("Compare with Client &Default").on_click(Msg::Menu(
                MenuMsg::OpenDocument(DocKey::GuiCompare {
                    screen: screen.clone(),
                }),
            )),
        );
    }
    let pin_label = if pinned { "&Unpin Tab" } else { "&Pin Tab" };
    let menu = menu
        .separator()
        .item(
            MenuItem::new(pin_label).on_click(Msg::Menu(MenuMsg::SetTabPinned {
                key: key.clone(),
                pinned: !pinned,
            })),
        )
        .separator()
        .item(
            MenuItem::new("&Close")
                .shortcut(Shortcut::command('w'))
                .on_click(Msg::Dock(DockMsg::CloseRequested(panel_id))),
        )
        .item(
            MenuItem::new("Close &Others")
                .enabled(count > 1)
                .on_click(Msg::Menu(MenuMsg::CloseOthersExcept(key.clone()))),
        )
        .item(
            MenuItem::new("Close &All Documents")
                .enabled(count > 0)
                .on_click(Msg::Menu(MenuMsg::CloseAllDocuments)),
        )
        .separator()
        .item(
            MenuItem::new("&Reopen Closed Tab")
                .shortcut(reopen_shortcut)
                .on_click(Msg::Menu(MenuMsg::ReopenClosedTab)),
        );
    ui.popup_menu(app.form, menu, point);
    true
}
