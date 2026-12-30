//! The application main toolbar: file/edit commands followed by the active
//! map document's tool, view, zoom and history controls.

use bevel::{Handle, ImageList, Menu, MenuItem, Shortcut, ToolBar, ToolButton, Ui};

use crate::art::icon;
use crate::map_doc::{MapDocument, ZOOM_DEFAULT, ZOOM_LEVELS};
use crate::map_edit::tools::Tool;
use crate::msg::{MenuMsg, Msg, ViewMsg};

pub const OPEN: usize = 0;
pub const SAVE: usize = 1;
pub const SEARCH: usize = 2;
pub const BUILD: usize = 3;
pub const UNDO: usize = 4;
pub const REDO: usize = 5;
pub const CUT: usize = 6;
pub const COPY: usize = 7;
pub const PASTE: usize = 8;
pub const DELETE: usize = 9;
pub const SEP_MAP: usize = 10;
pub const TOOL_BRUSH: usize = 11;
pub const TOOL_ERASER: usize = 12;
pub const TOOL_FILL: usize = 13;
pub const TOOL_EYEDROPPER: usize = 14;
pub const TOOL_SELECT: usize = 15;
pub const SHAPE: usize = 16;
pub const SEP_VIEW: usize = 17;
pub const GRID: usize = 18;
pub const SPECS: usize = 19;
pub const ANIMATE: usize = 20;
pub const OVERLAYS: usize = 21;
pub const ARENA: usize = 22;
pub const MINIMAP: usize = 23;
pub const WALKABILITY: usize = 24;
pub const SEP_ZOOM: usize = 25;
pub const ZOOM_OUT: usize = 26;
pub const ZOOM_IN: usize = 27;
pub const ZOOM_ACTUAL: usize = 28;
pub const SEP_NAV: usize = 29;
pub const BACK: usize = 30;
pub const FORWARD: usize = 31;

/// Every button hidden when the active document is not a map document.
pub const MAP_BUTTONS: &[usize] = &[
    SEP_MAP,
    TOOL_BRUSH,
    TOOL_ERASER,
    TOOL_FILL,
    TOOL_EYEDROPPER,
    TOOL_SELECT,
    SHAPE,
    SEP_VIEW,
    GRID,
    SPECS,
    ANIMATE,
    OVERLAYS,
    ARENA,
    MINIMAP,
    WALKABILITY,
    SEP_ZOOM,
    ZOOM_OUT,
    ZOOM_IN,
    ZOOM_ACTUAL,
];

/// Back/Forward navigation buttons, visible whenever a project is open.
pub const NAV_BUTTONS: &[usize] = &[SEP_NAV, BACK, FORWARD];

/// Width of an ordinary toolbar button in the Classic flat style.
#[allow(dead_code)]
pub const BUTTON_WIDTH: i32 = 23;
/// Width of a flat toolbar separator.
#[allow(dead_code)]
pub const SEPARATOR_WIDTH: i32 = 8;
/// Width of a button with a drop-down arrow part (23 + 11).
#[allow(dead_code)]
pub const DROPDOWN_WIDTH: i32 = 34;

/// Toolbar button width for layout and test hit points.
#[allow(dead_code)]
pub fn button_width(index: usize) -> i32 {
    match index {
        SEP_MAP | SEP_VIEW | SEP_ZOOM | SEP_NAV => SEPARATOR_WIDTH,
        SHAPE => DROPDOWN_WIDTH,
        _ => BUTTON_WIDTH,
    }
}

pub fn tool_button(tool: Tool) -> usize {
    match tool {
        Tool::Brush => TOOL_BRUSH,
        Tool::Eraser => TOOL_ERASER,
        Tool::Fill => TOOL_FILL,
        Tool::EyeDropper => TOOL_EYEDROPPER,
        Tool::Select => TOOL_SELECT,
    }
}

fn tool_image(tool: Tool) -> usize {
    match tool {
        Tool::Brush => icon::BRUSH,
        Tool::Eraser => icon::ERASER,
        Tool::Fill => icon::FILL,
        Tool::EyeDropper => icon::EYEDROPPER,
        Tool::Select => icon::SELECT,
    }
}

fn shape_menu() -> Menu<Msg> {
    let mut menu = Menu::new();
    for size in [1, 2, 3, 5] {
        menu = menu.item(
            MenuItem::new(format!("{size}×{size}"))
                .image(icon::BRUSH_SHAPE)
                .on_click(Msg::View(ViewMsg::SetBrushShapePreset(size))),
        );
    }
    menu.separator().item(
        MenuItem::new("Custom Shape\u{2026}")
            .image(icon::BRUSH_SHAPE)
            .on_click(Msg::View(ViewMsg::OpenBrushShapeEditor)),
    )
}

/// Builds the main toolbar.
pub fn build(images: ImageList) -> ToolBar<Msg> {
    let mut bar = ToolBar::new()
        .flat(true)
        .images(images)
        .button(
            ToolButton::new("Open")
                .image(icon::OPEN)
                .hint(format!("Open Project ({})", Shortcut::command('o')))
                .on_click(|| Msg::Menu(MenuMsg::OpenProject)),
        )
        .button(
            ToolButton::new("Save")
                .image(icon::SAVE)
                .enabled(false)
                .hint(format!("Save Project ({})", Shortcut::command('s')))
                .on_click(|| Msg::Menu(MenuMsg::Save)),
        )
        .button(
            ToolButton::new("Search")
                .image(icon::FIND)
                .enabled(false)
                .hint(format!("Find in project ({})", Shortcut::command('f')))
                .on_click(|| Msg::Menu(MenuMsg::Find)),
        )
        .button(
            ToolButton::new("Build")
                .image(icon::BUILD)
                .enabled(false)
                .hint("Build project (F7)")
                .on_click(|| Msg::Menu(MenuMsg::BuildProject)),
        )
        .button(
            ToolButton::new("Undo")
                .image(icon::UNDO)
                .enabled(false)
                .hint(format!("Undo ({})", Shortcut::command('z')))
                .on_click(|| Msg::Menu(MenuMsg::Undo)),
        )
        .button(
            ToolButton::new("Redo")
                .image(icon::REDO)
                .enabled(false)
                .hint(format!("Redo ({})", crate::shortcuts::redo()))
                .on_click(|| Msg::Menu(MenuMsg::Redo)),
        )
        .button(
            ToolButton::new("Cut")
                .image(icon::CUT)
                .enabled(false)
                .hint(format!("Cut ({})", Shortcut::command('x')))
                .on_click(|| Msg::Menu(MenuMsg::Cut)),
        )
        .button(
            ToolButton::new("Copy")
                .image(icon::COPY)
                .enabled(false)
                .hint(format!("Copy ({})", Shortcut::command('c')))
                .on_click(|| Msg::Menu(MenuMsg::Copy)),
        )
        .button(
            ToolButton::new("Paste")
                .image(icon::PASTE)
                .enabled(false)
                .hint(format!("Paste ({})", Shortcut::command('v')))
                .on_click(|| Msg::Menu(MenuMsg::Paste)),
        )
        .button(
            ToolButton::new("Delete")
                .image(icon::DELETE)
                .enabled(false)
                .hint("Delete (Delete)")
                .on_click(|| Msg::Menu(MenuMsg::Delete)),
        )
        .button(ToolButton::separator());

    for tool in Tool::ALL {
        bar = bar.button(
            ToolButton::check(tool.label())
                .image(tool_image(tool))
                .grouped(true)
                .down(tool == Tool::Brush)
                .hint(tool.hint())
                .on_click(move || Msg::View(ViewMsg::MapTool(tool))),
        );
    }
    bar = bar
        .button(
            ToolButton::drop_down("Brush shape", shape_menu())
                .image(icon::BRUSH_SHAPE)
                .hint("Choose a brush shape or a custom shape")
                .on_click(|| Msg::View(ViewMsg::OpenBrushShapeEditor)),
        )
        .button(ToolButton::separator())
        .button(
            ToolButton::check("Iso Grid")
                .image(icon::GRID)
                .hint("Iso Grid: show or hide the iso grid overlay")
                .on_click(|| Msg::View(ViewMsg::ToggleMapGrid)),
        )
        .button(
            ToolButton::check("Specs")
                .image(icon::SPECS)
                .hint("Specs: show or hide the tile-specs layer")
                .on_click(|| Msg::View(ViewMsg::ToggleMapSpecs)),
        )
        .button(
            ToolButton::check("Animate")
                .image(icon::ANIMATE)
                .hint("Animate: animate tiles and standing NPCs")
                .on_click(|| Msg::View(ViewMsg::ToggleMapAnimate)),
        )
        .button(
            ToolButton::check("Overlays")
                .image(icon::OVERLAYS)
                .hint("Overlays: show or hide warp and sign markers")
                .on_click(|| Msg::View(ViewMsg::ToggleMapOverlays)),
        )
        .button(
            ToolButton::check("Arena")
                .image(icon::ARENA)
                .hint("Arena: show this map's arena places and links")
                .on_click(|| Msg::View(ViewMsg::ToggleMapArena)),
        )
        .button(
            ToolButton::check("Minimap")
                .image(icon::MAPS)
                .hint("Minimap: show or hide the map overview")
                .on_click(|| Msg::View(ViewMsg::ToggleMapMinimap)),
        )
        .button(
            ToolButton::check("Walkability")
                .image(icon::WALKABILITY)
                .hint("Walkability: tint blocked, NPCs-blocked and unreachable tiles")
                .on_click(|| Msg::View(ViewMsg::ToggleMapWalkability)),
        )
        .button(ToolButton::separator())
        .button(
            ToolButton::new("Zoom Out")
                .image(icon::ZOOM_OUT)
                .hint(format!("Zoom out ({})", crate::shortcuts::zoom_out()))
                .on_click(|| Msg::View(ViewMsg::MapZoomOut)),
        )
        .button(
            ToolButton::new("Zoom In")
                .image(icon::ZOOM_IN)
                .hint(format!("Zoom in ({})", crate::shortcuts::zoom_in()))
                .on_click(|| Msg::View(ViewMsg::MapZoomIn)),
        )
        .button(
            ToolButton::new("Actual Size")
                .image(icon::ZOOM_ACTUAL)
                .hint(format!(
                    "Actual size, 100% ({})",
                    crate::shortcuts::zoom_actual()
                ))
                .on_click(|| Msg::View(ViewMsg::MapZoomActual)),
        )
        .button(ToolButton::separator())
        .button(
            ToolButton::new("Back")
                .image(icon::BACK)
                .enabled(false)
                .hint("Back in navigation history (Alt+Left)")
                .on_click(|| Msg::View(ViewMsg::MapBack)),
        )
        .button(
            ToolButton::new("Forward")
                .image(icon::FORWARD)
                .enabled(false)
                .hint("Forward in navigation history (Alt+Right)")
                .on_click(|| Msg::View(ViewMsg::MapForward)),
        );
    bar
}

/// Enables the project commands according to whether a project is open.
pub fn set_enabled(
    ui: &mut Ui<Msg>,
    toolbar: Handle<ToolBar<Msg>>,
    has_project: bool,
    has_build_targets: bool,
) {
    let bar = &mut ui[toolbar];
    if !bar.is_button_enabled(OPEN) {
        bar.set_button_enabled(OPEN, true);
    }
    for (index, enabled) in [
        (SAVE, has_project),
        (SEARCH, has_project),
        (BUILD, has_project && has_build_targets),
    ] {
        if bar.is_button_enabled(index) != enabled {
            bar.set_button_enabled(index, enabled);
        }
    }
}

fn set_down(bar: &mut ToolBar<Msg>, index: usize, down: bool) {
    if bar.is_down(index) != down {
        bar.set_down(index, down);
    }
}

fn set_enabled_at(bar: &mut ToolBar<Msg>, index: usize, enabled: bool) {
    if bar.is_button_enabled(index) != enabled {
        bar.set_button_enabled(index, enabled);
    }
}

/// Shows or hides and enables the shared Back/Forward navigation arrows.
pub fn set_navigation_state(
    ui: &mut Ui<Msg>,
    toolbar: Handle<ToolBar<Msg>>,
    visible: bool,
    can_back: bool,
    can_forward: bool,
) {
    let bar = &mut ui[toolbar];
    for &index in NAV_BUTTONS {
        if bar.is_button_visible(index) != visible {
            bar.set_button_visible(index, visible);
        }
    }
    set_enabled_at(bar, BACK, can_back);
    set_enabled_at(bar, FORWARD, can_forward);
}

/// Enables or disables the toolbar Cut/Copy/Paste/Delete buttons from the
/// focused widget, grid or map availability.
pub fn set_edit_actions(
    ui: &mut Ui<Msg>,
    toolbar: Handle<ToolBar<Msg>>,
    cut: bool,
    copy: bool,
    paste: bool,
    delete: bool,
) {
    let bar = &mut ui[toolbar];
    set_enabled_at(bar, CUT, cut);
    set_enabled_at(bar, COPY, copy);
    set_enabled_at(bar, PASTE, paste);
    set_enabled_at(bar, DELETE, delete);
}

/// Shows the map controls only for a map document and mirrors its per-document
/// tool, view toggle and zoom state.
pub fn set_map_state(ui: &mut Ui<Msg>, toolbar: Handle<ToolBar<Msg>>, map: Option<&MapDocument>) {
    {
        let bar = &mut ui[toolbar];
        let visible = map.is_some();
        for &index in MAP_BUTTONS {
            if bar.is_button_visible(index) != visible {
                bar.set_button_visible(index, visible);
            }
        }
        let Some(map) = map else {
            return;
        };
        for tool in Tool::ALL {
            set_down(bar, tool_button(tool), map.edit.tool == tool);
        }
        set_down(bar, GRID, map.show_iso_grid);
        set_down(bar, SPECS, map.show_specs);
        set_down(bar, ANIMATE, map.animate);
        set_down(bar, OVERLAYS, map.show_editor_overlays);
        set_down(bar, ARENA, map.show_arena);
        set_down(bar, MINIMAP, map.show_minimap);
        set_down(bar, WALKABILITY, map.show_walkability);
        set_enabled_at(bar, ZOOM_OUT, map.zoom > ZOOM_LEVELS[0]);
        set_enabled_at(
            bar,
            ZOOM_IN,
            map.zoom < *ZOOM_LEVELS.last().unwrap_or(&ZOOM_DEFAULT),
        );
        set_enabled_at(bar, ZOOM_ACTUAL, map.zoom != ZOOM_DEFAULT);
    }
    if let Some(map) = map {
        set_brush_shape_summary(ui, toolbar, &map.edit.shape.summary());
    }
}

/// Mirrors the current brush shape in the Brush Shape toolbar button's tooltip
/// and accessible caption.
fn set_brush_shape_summary(ui: &mut Ui<Msg>, toolbar: Handle<ToolBar<Msg>>, summary: &str) {
    let hint = format!(
        "Brush shape: {summary}. Choose a 1×1, 2×2, 3×3 or 5×5 preset; click the button for a custom shape"
    );
    if ui[toolbar].button_hint(SHAPE) == Some(hint.as_str()) {
        return;
    }
    let caption = format!("Brush shape ({summary})");
    let _ = ui[toolbar].remove_button(SHAPE);
    ui[toolbar].insert_button(
        SHAPE,
        ToolButton::drop_down(caption, shape_menu())
            .image(icon::BRUSH_SHAPE)
            .hint(hint)
            .on_click(|| Msg::View(ViewMsg::OpenBrushShapeEditor)),
    );
}
