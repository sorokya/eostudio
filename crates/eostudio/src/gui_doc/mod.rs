//! The GUI Editor: screen documents on the shared client renderer, parts list,
//! property inspector, undo history, picture picker and theme document.

pub mod chooser;
pub mod compare;
pub mod content;
pub mod create;
pub mod messages_doc;
pub mod palette;
pub mod picker;
pub mod string_picker;

/// The built-in GUI data for the open project's client version.
pub(crate) fn builtin_for(project: &Project) -> &'static GuiData {
    gui::builtin_for_preset(&project.manifest.preset)
}
pub mod properties;
pub mod render;
pub mod theme;
pub mod try_it;

use std::collections::BTreeSet;

use bevel::{
    Align, Bevel, Button, Canvas, CheckBox, Color, ColorRole, ComboBox, DesignEvent, DesignId,
    DesignItem, DesignSurface, DockPanel, Drawing, GroupBox, Handle, Image, Key as BevelKey, Label,
    ModalResult, MouseEvent, MouseKind, Panel, Point, PropertyGrid, PropertyId, Rect as BevelRect,
    ScrollBox, Ui, Value as PropValue,
};
use eostudio_core::gui::{
    self, Element, ElementField, GuiData, GuiEdit, GuiFileKind, Rect, Screen, apply_edit,
};
use eostudio_core::project::Project;

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::msg::{GuiMsg, GuiToolAction, Msg};
use crate::shell::status;

pub(crate) const ROW_HEIGHT: i32 = 20;

#[derive(Debug, Clone, Default)]
pub struct GuiFileChange {
    pub relative: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// A project client-file change (such as a string table line) done through
/// the GUI editor; stored as raw EDF-project bytes for undo and redo.
#[derive(Debug, Clone)]
pub struct GuiClientChange {
    pub relative: String,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct GuiHistoryEntry {
    pub id: u64,
    pub label: String,
    pub files: Vec<GuiFileChange>,
    pub client_files: Vec<GuiClientChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuiSavePoint {
    pub cursor: usize,
    pub fingerprint: u64,
}

#[derive(Debug, Clone, Default)]
pub struct GuiHistory {
    undo: Vec<GuiHistoryEntry>,
    redo: Vec<GuiHistoryEntry>,
    next_id: u64,
}

impl GuiHistory {
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|entry| entry.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|entry| entry.label.as_str())
    }

    pub fn push(&mut self, mut entry: GuiHistoryEntry) -> u64 {
        self.next_id = self.next_id.wrapping_add(1);
        entry.id = self.next_id;
        self.redo.clear();
        self.undo.push(entry);
        self.next_id
    }

    pub fn undo(&mut self) -> Option<GuiHistoryEntry> {
        let entry = self.undo.pop()?;
        self.redo.push(entry.clone());
        Some(entry)
    }

    pub fn redo(&mut self) -> Option<GuiHistoryEntry> {
        let entry = self.redo.pop()?;
        self.undo.push(entry.clone());
        Some(entry)
    }

    pub fn save_point(&self) -> GuiSavePoint {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for entry in &self.undo {
            hash ^= entry.id;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        GuiSavePoint {
            cursor: self.undo.len(),
            fingerprint: hash,
        }
    }

    pub fn is_clean_at(&self, point: GuiSavePoint) -> bool {
        self.save_point() == point
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[derive(Debug, Clone)]
pub struct GuiToolButton {
    pub handle: Handle<Button<Msg>>,
}

#[derive(Debug, Clone)]
pub enum GuiPartRow {
    Heading(String),
    Part {
        element: String,
        name: String,
        visible: bool,
        depth: usize,
    },
}

/// State and widgets of one open Interface screen document.
#[derive(Debug)]
pub struct GuiScreenDoc {
    pub key: String,
    pub width: i32,
    pub height: i32,
    pub preview_label: Handle<Label>,
    pub preview_combo: Handle<ComboBox<Msg>>,
    pub show_areas: Handle<CheckBox<Msg>>,
    pub show_game: Handle<CheckBox<Msg>>,
    pub zoom_out: Handle<Button<Msg>>,
    pub zoom_label: Handle<Label>,
    pub zoom_in: Handle<Button<Msg>>,
    pub try_it: Handle<Button<Msg>>,
    pub info_label: Handle<Label>,
    pub tool_buttons: Vec<GuiToolButton>,
    pub toolbar_seps: Vec<Handle<Canvas<Msg>>>,
    pub parts_tab: Handle<Button<Msg>>,
    pub props_tab: Handle<Button<Msg>>,
    pub side_toggle: Handle<Button<Msg>>,
    pub side_strip: Handle<Panel>,
    pub parts_group: Handle<GroupBox>,
    pub parts_scroll: Handle<ScrollBox>,
    pub parts_canvas: Handle<Canvas<Msg>>,
    pub surface_scroll: Handle<ScrollBox>,
    pub surface: Handle<DesignSurface<Msg>>,
    pub props_group: Handle<GroupBox>,
    pub props: Handle<PropertyGrid<Msg>>,
    pub previews: Vec<gui::Preview>,
    pub preview: usize,
    pub preview_names: Vec<String>,
    pub show_click_areas: bool,
    pub selected: Vec<String>,
    pub primary: Option<String>,
    pub hidden_parts: BTreeSet<String>,
    pub locked_parts: BTreeSet<String>,
    pub parts_view_w: i32,
    pub parts_view_h: i32,
    pub parts_canvas_w: i32,
    pub center_w: i32,
    pub center_h: i32,
    pub zoom_initialised: bool,
    pub zoom_user_set: bool,
    pub info_shown: bool,
    pub info_message: String,
    pub info_visible: bool,
    pub form_w: i32,
    pub form_h: i32,
    pub render_key: Option<(u64, usize, bool, bool)>,
    pub rendered_image: Option<Image>,
    /// Dimmed game-screen backdrop for composed previews, reused while edits
    /// only touch another screen.
    pub game_backdrop: Option<Image>,
    pub game_backdrop_key: Option<(Vec<String>, String)>,
    pub game_backdrop_stale: bool,
    pub picker_part: Option<String>,
    pub side_tab: usize,
    pub side_collapsed: bool,
    pub tabs_mode: bool,
    pub show_game_screen: bool,
    pub composed: bool,
    pub surface_origin_x: i32,
    pub surface_origin_y: i32,
    pub parts_rows: Vec<GuiPartRow>,
    pub part_tooltips: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    pub palette: palette::PaletteState,
}

const TOOL_BUTTONS: [(GuiToolAction, eostudio::icons::Icon, &str); 17] = [
    (
        GuiToolAction::AlignLeft,
        eostudio::icons::Icon::AlignLeft,
        "Align Left",
    ),
    (
        GuiToolAction::AlignCenter,
        eostudio::icons::Icon::AlignCenter,
        "Align Center",
    ),
    (
        GuiToolAction::AlignRight,
        eostudio::icons::Icon::AlignRight,
        "Align Right",
    ),
    (
        GuiToolAction::AlignTop,
        eostudio::icons::Icon::AlignTop,
        "Align Top",
    ),
    (
        GuiToolAction::AlignMiddle,
        eostudio::icons::Icon::AlignMiddle,
        "Align Middle",
    ),
    (
        GuiToolAction::AlignBottom,
        eostudio::icons::Icon::AlignBottom,
        "Align Bottom",
    ),
    (
        GuiToolAction::SameWidth,
        eostudio::icons::Icon::SameWidth,
        "Make Same Width",
    ),
    (
        GuiToolAction::SameHeight,
        eostudio::icons::Icon::SameHeight,
        "Make Same Height",
    ),
    (
        GuiToolAction::SameSize,
        eostudio::icons::Icon::SameSize,
        "Make Same Size",
    ),
    (
        GuiToolAction::SpaceAcross,
        eostudio::icons::Icon::SpaceAcross,
        "Space Evenly Across",
    ),
    (
        GuiToolAction::SpaceDown,
        eostudio::icons::Icon::SpaceDown,
        "Space Evenly Down",
    ),
    (
        GuiToolAction::BringFront,
        eostudio::icons::Icon::BringFront,
        "Bring to Front",
    ),
    (
        GuiToolAction::SendBack,
        eostudio::icons::Icon::SendBack,
        "Send to Back",
    ),
    (GuiToolAction::Cut, eostudio::icons::Icon::Cut, "Cut"),
    (GuiToolAction::Copy, eostudio::icons::Icon::Copy, "Copy"),
    (GuiToolAction::Paste, eostudio::icons::Icon::Paste, "Paste"),
    (
        GuiToolAction::Duplicate,
        eostudio::icons::Icon::Duplicate,
        "Duplicate",
    ),
];

const TOOL_GROUPS: [usize; 5] = [6, 3, 2, 2, 4];

const ZOOM_STEPS: [i32; 9] = [25, 50, 75, 100, 125, 150, 200, 300, 400];

fn doc_screen_key(key: &DocKey) -> Option<&str> {
    match key {
        DocKey::GuiScreen(key) => Some(key),
        _ => None,
    }
}

/// Builds the Interface screen document widgets inside `root`.
pub fn build_screen_document(ui: &mut Ui<Msg>, root: Handle<Panel>, key: &DocKey) -> GuiScreenDoc {
    let screen_key = doc_screen_key(key).unwrap_or("").to_owned();
    let doc_key = key.clone();
    let resize_doc = doc_key.clone();
    ui.add(
        root,
        Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Gui(GuiMsg::Resize {
                    doc: resize_doc.clone(),
                    width: size.width,
                    height: size.height,
                })
            }),
    );
    let dark = ui.scheme().is_dark();
    let preview_label = ui.add(
        root,
        Label::new("Preview:")
            .show_accel_char(false)
            .bounds(6, 7, 46, 15),
    );
    let preview_combo = ui.add(
        root,
        ComboBox::new()
            .accessible_name("Preview state")
            .hint("Choose a page or sample state to preview")
            .bounds(52, 4, 118, 21)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Gui(GuiMsg::Preview {
                        doc: doc.clone(),
                        index: row.unwrap_or(0),
                    })
                }
            }),
    );
    let show_areas = ui.add(
        root,
        CheckBox::new("Click Areas")
            .accessible_name("Show Click Areas")
            .hint("Outline and label every click area over the drawing")
            .bounds(176, 5, 88, 18)
            .on_change({
                let doc = doc_key.clone();
                move |on| {
                    Msg::Gui(GuiMsg::ToggleClickAreas {
                        doc: doc.clone(),
                        on,
                    })
                }
            }),
    );
    let show_game = ui.add(
        root,
        CheckBox::new("Game Screen")
            .accessible_name("Show Game Screen")
            .hint("Show windows and boxes at their place on the dimmed game screen")
            .checked(true)
            .bounds(268, 5, 96, 18)
            .on_change({
                let doc = doc_key.clone();
                move |on| {
                    Msg::Gui(GuiMsg::ToggleGameScreen {
                        doc: doc.clone(),
                        on,
                    })
                }
            }),
    );
    let zoom_out = ui.add(
        root,
        Button::new("")
            .image(eostudio::icons::image_for(
                eostudio::icons::Icon::ZoomOut,
                dark,
            ))
            .accessible_name("Zoom Out")
            .hint("Zoom out")
            .bounds(660, 3, 20, 22)
            .on_click(Msg::Gui(GuiMsg::Zoom {
                doc: doc_key.clone(),
                delta: -1,
            })),
    );
    let zoom_label = ui.add(
        root,
        Label::new("100%")
            .show_accel_char(false)
            .bounds(682, 7, 38, 15),
    );
    let zoom_in = ui.add(
        root,
        Button::new("")
            .image(eostudio::icons::image_for(
                eostudio::icons::Icon::ZoomIn,
                dark,
            ))
            .accessible_name("Zoom In")
            .hint("Zoom in")
            .bounds(722, 3, 20, 22)
            .on_click(Msg::Gui(GuiMsg::Zoom {
                doc: doc_key.clone(),
                delta: 1,
            })),
    );
    let try_it = ui.add(
        root,
        Button::new("")
            .image(eostudio::icons::image_for(
                eostudio::icons::Icon::Animate,
                dark,
            ))
            .accessible_name("Try It")
            .hint("Try this screen as in the game (F5)")
            .bounds(950, 3, 22, 22)
            .on_click(Msg::Document(crate::msg::DocumentMsg::Open(
                DocKey::GuiTryIt(screen_key.clone()),
            ))),
    );
    let mut tool_buttons = Vec::new();
    for (action, icon, hint) in TOOL_BUTTONS {
        let button = ui.add(
            root,
            Button::new("")
                .image(eostudio::icons::image_for(icon, dark))
                .accessible_name(hint)
                .hint(hint)
                .bounds(300, 3, 18, 22)
                .on_click(Msg::Gui(GuiMsg::Tool {
                    doc: doc_key.clone(),
                    action,
                })),
        );
        tool_buttons.push(GuiToolButton { handle: button });
    }
    let mut toolbar_seps = Vec::new();
    for _ in 0..(TOOL_GROUPS.len() - 1) {
        let sep = ui.add(root, Canvas::new().bounds(0, 5, 5, 18));
        toolbar_seps.push(sep);
    }
    let info_label = ui.add(
        root,
        Label::new("")
            .show_accel_char(false)
            .auto_size(false)
            .word_wrap(true)
            .text_color(ColorRole::GrayText)
            .bounds(6, 30, 500, 16)
            .visible(false),
    );

    let palette_group = ui.add(root, GroupBox::new("Components").bounds(6, 32, 160, 210));
    let palette_mouse_doc = doc_key.clone();
    let palette_key_doc = doc_key.clone();
    let palette_tooltips =
        std::sync::Arc::new(std::sync::Mutex::new((180i32, Vec::<String>::new())));
    let palette_tooltips_for_canvas = palette_tooltips.clone();
    let palette_scroll = ui.add(
        palette_group,
        ScrollBox::new()
            .fill_viewport(false)
            .bounds(6, 98, 148, 104),
    );
    let palette_canvas = ui.add(
        palette_scroll,
        Canvas::new()
            .accessible_name("Parts Palette")
            .hint("Pick a part to add to the screen, then click or drag on the screen")
            .focusable(true)
            .color(ui.scheme().window)
            .bounds(0, 0, 148, 26)
            .on_mouse(move |event| {
                Some(Msg::Gui(GuiMsg::PaletteMouse {
                    doc: palette_mouse_doc.clone(),
                    event,
                }))
            })
            .on_key(move |event| {
                Some(Msg::Gui(GuiMsg::PaletteKey {
                    doc: palette_key_doc.clone(),
                    event: event.clone(),
                }))
            })
            .on_tooltip(move |point| {
                let guard = palette_tooltips_for_canvas.lock().ok()?;
                let (width, slots) = &*guard;
                let cell_w = (width / 2).max(1);
                let col = if point.x >= cell_w { 1 } else { 0 };
                let row = point.y.max(0) / 26;
                let index = (row * 2 + col) as usize;
                let name = slots.get(index)?;
                (!name.is_empty()).then(|| bevel::Tooltip::new(name.clone()))
            }),
    );
    let palette_group_combo = ui.add(
        palette_group,
        ComboBox::new()
            .style(bevel::ComboStyle::DropDownList)
            .accessible_name("Palette group")
            .hint("Choose the kind of part to show in the palette")
            .items(palette::GROUPS.to_vec())
            .selected(0)
            .bounds(6, 18, 148, 21)
            .on_change(|row| Msg::Gui(GuiMsg::PaletteGroup(row.unwrap_or(0)))),
    );
    let palette = palette::state(
        palette_group,
        palette_group_combo,
        palette_scroll,
        palette_canvas,
        palette_tooltips,
    );
    let parts_group = ui.add(root, GroupBox::new("Parts").bounds(6, 32, 160, 300));
    let parts_scroll = ui.add(
        parts_group,
        ScrollBox::new()
            .fill_viewport(false)
            .bounds(6, 18, 148, 274),
    );
    let mouse_doc = doc_key.clone();
    let key_doc = doc_key.clone();
    let part_tooltips = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let tooltip_rows = part_tooltips.clone();
    let parts_canvas = ui.add(
        parts_scroll,
        Canvas::new()
            .accessible_name("Parts")
            .hint("Parts in drawing order; click the eye to hide or the lock to lock a part")
            .focusable(true)
            .color(ui.scheme().window)
            .bounds(0, 0, 148, 20)
            .on_mouse(move |event| {
                Some(Msg::Gui(GuiMsg::PartsMouse {
                    doc: mouse_doc.clone(),
                    event,
                }))
            })
            .on_key(move |event| {
                Some(Msg::Gui(GuiMsg::PartsKey {
                    doc: key_doc.clone(),
                    event: event.clone(),
                }))
            })
            .on_tooltip(move |point| {
                let rows = tooltip_rows.lock().ok()?;
                let index = (point.y.max(0) / ROW_HEIGHT) as usize;
                let name = rows.get(index)?;
                (!name.is_empty()).then(|| bevel::Tooltip::new(name.clone()))
            }),
    );

    let surface_scroll = ui.add(
        root,
        ScrollBox::new()
            .fill_viewport(true)
            .bounds(172, 32, 360, 300),
    );
    let design_doc = doc_key.clone();
    let surface = ui.add(
        surface_scroll,
        DesignSurface::new()
            .auto_size(true)
            .accessible_name("Screen drawing")
            .bare(true)
            .zooming(true)
            .pan(true)
            .grid(None)
            .snap(true)
            .guides(true)
            .form_size(640, 480)
            .on_event(move |event| {
                Msg::Gui(GuiMsg::Design {
                    doc: design_doc.clone(),
                    event,
                })
            }),
    );

    let props_group = ui.add(root, GroupBox::new("Properties").bounds(538, 32, 220, 300));
    let change_doc = doc_key.clone();
    let activate_doc = doc_key.clone();
    let reset_doc = doc_key.clone();
    let props = ui.add(
        props_group,
        PropertyGrid::new()
            .sort(bevel::PropertySort::None)
            .description(true)
            .bounds(6, 18, 208, 274)
            .on_change(move |id, value| {
                Msg::Gui(GuiMsg::PropertyChange {
                    doc: change_doc.clone(),
                    id,
                    value,
                })
            })
            .on_activate(move |id| {
                Msg::Gui(GuiMsg::PropertyActivate {
                    doc: activate_doc.clone(),
                    id,
                })
            })
            .on_reset(move |id| {
                Msg::Gui(GuiMsg::PropertyReset {
                    doc: reset_doc.clone(),
                    id,
                })
            }),
    );
    let side_strip = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::Raised)
            .visible(false)
            .bounds(0, 0, 24, 100),
    );
    let parts_tab_doc = doc_key.clone();
    let parts_tab = ui.add(
        root,
        Button::new("Parts")
            .toggle(true)
            .checked(true)
            .accessible_name("Parts tab")
            .hint("Show the parts list")
            .bounds(6, 32, 64, 21)
            .on_toggle(move |_| {
                Msg::Gui(GuiMsg::SideTab {
                    doc: parts_tab_doc.clone(),
                    tab: 0,
                })
            }),
    );
    let props_tab_doc = doc_key.clone();
    let props_tab = ui.add(
        root,
        Button::new("Properties")
            .toggle(true)
            .checked(false)
            .accessible_name("Properties tab")
            .hint("Show the property grid")
            .bounds(72, 32, 84, 21)
            .on_toggle(move |_| {
                Msg::Gui(GuiMsg::SideTab {
                    doc: props_tab_doc.clone(),
                    tab: 1,
                })
            }),
    );
    let toggle_doc = doc_key.clone();
    let side_toggle = ui.add(
        root,
        Button::new("<<")
            .accessible_name("Collapse Side Pane")
            .hint("Collapse or expand the Parts and Properties side pane")
            .bounds(700, 32, 22, 21)
            .on_click(Msg::Gui(GuiMsg::ToggleSide {
                doc: toggle_doc.clone(),
            })),
    );

    GuiScreenDoc {
        key: screen_key,
        width: 760,
        height: 420,
        preview_label,
        preview_combo,
        show_areas,
        show_game,
        zoom_out,
        zoom_label,
        zoom_in,
        try_it,
        info_label,
        tool_buttons,
        toolbar_seps,
        parts_tab,
        props_tab,
        side_toggle,
        side_strip,
        parts_group,
        parts_scroll,
        parts_canvas,
        surface_scroll,
        surface,
        props_group,
        props,
        previews: Vec::new(),
        preview: 0,
        preview_names: Vec::new(),
        show_click_areas: false,
        selected: Vec::new(),
        primary: None,
        hidden_parts: BTreeSet::new(),
        locked_parts: BTreeSet::new(),
        parts_view_w: 148,
        parts_view_h: 274,
        parts_canvas_w: 148,
        center_w: 360,
        center_h: 300,
        zoom_initialised: false,
        zoom_user_set: false,
        info_shown: false,
        info_message: String::new(),
        info_visible: false,
        form_w: 0,
        form_h: 0,
        render_key: None,
        rendered_image: None,
        game_backdrop: None,
        game_backdrop_key: None,
        game_backdrop_stale: true,
        picker_part: None,
        side_tab: 0,
        side_collapsed: false,
        tabs_mode: true,
        show_game_screen: true,
        composed: false,
        surface_origin_x: 0,
        surface_origin_y: 0,
        parts_rows: Vec::new(),
        part_tooltips,
        palette,
    }
}

fn fit_zoom_percent(view_w: i32, view_h: i32, form_w: i32, form_h: i32) -> i32 {
    let avail_w = (view_w - 24).max(80) as f64;
    let avail_h = (view_h - 24).max(80) as f64;
    let fit = (avail_w / form_w.max(1) as f64).min(avail_h / form_h.max(1) as f64);
    if fit >= 1.0 {
        ((fit.floor() as i32) * 100).clamp(100, 400)
    } else if fit >= 0.75 {
        75
    } else if fit >= 0.5 {
        50
    } else {
        25
    }
}

fn next_zoom_percent(current: i32, direction: i32) -> i32 {
    if direction > 0 {
        ZOOM_STEPS
            .iter()
            .copied()
            .find(|step| *step > current)
            .unwrap_or(*ZOOM_STEPS.last().unwrap_or(&400))
    } else {
        ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|step| *step < current)
            .unwrap_or(*ZOOM_STEPS.first().unwrap_or(&25))
    }
}

fn palette_height(doc: &GuiScreenDoc, content_h: i32) -> i32 {
    let count = doc
        .palette
        .all_items
        .iter()
        .filter(|item| item.group == doc.palette.group)
        .count();
    let rows = if count == 0 {
        2
    } else {
        count.div_ceil(2) as i32
    };
    let per_row = 26;
    let desired = 43 + rows * per_row + 12;
    desired.clamp(81, (content_h - 170).max(120))
}

fn layout_palette(
    ui: &mut Ui<Msg>,
    doc: &mut GuiScreenDoc,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) {
    let group = doc.palette.group_box;
    ui[group].set_visible(true);
    ui[group].set_caption("Components");
    ui[group].set_bounds(x, y, width, height);
    let inner_w = (width - 12).max(40);
    ui[doc.palette.group_combo].set_visible(true);
    ui[doc.palette.group_combo].set_bounds(6, 18, inner_w, 21);
    ui[doc.palette.group_combo].select(Some(doc.palette.group));
    let grid_top = 43;
    let grid_h = (height - grid_top - 6).max(24);
    ui[doc.palette.scroll].set_bounds(6, grid_top, inner_w, grid_h);
    doc.palette.view_w = inner_w;
    doc.palette.view_h = grid_h;
}

/// Lays out the toolbar and panes for the current document size.
pub fn layout_screen(ui: &mut Ui<Msg>, doc: &mut GuiScreenDoc, width: i32, height: i32) {
    const MARGIN: i32 = 6;
    let width = width.max(480);
    let height = height.max(320);
    doc.width = width;
    doc.height = height;

    // One compact icon toolbar row: preview, toggles, grouped icons, zoom.
    let show_label = width >= 900;
    ui[doc.preview_label].set_visible(show_label);
    let (combo_x, combo_w) = if show_label {
        ui[doc.preview_label].set_bounds(MARGIN, 7, 46, 15);
        (MARGIN + 48, 118)
    } else {
        (MARGIN, 108)
    };
    ui[doc.preview_combo].set_bounds(combo_x, 4, combo_w, 21);
    let mut x = combo_x + combo_w + 4;
    let areas_w = ui.text_size("Click Areas", false).width + 20;
    ui[doc.show_areas].set_bounds(x, 6, areas_w, 18);
    x += areas_w + 2;
    let game_w = ui.text_size("Game Screen", false).width + 20;
    ui[doc.show_game].set_bounds(x, 6, game_w, 18);
    x += game_w + 6;
    let try_it_x = width - MARGIN - 22;
    ui[doc.try_it].set_bounds(try_it_x, 3, 22, 22);
    let zoom_x = try_it_x - 4 - 82;
    ui[doc.zoom_out].set_bounds(zoom_x, 3, 20, 22);
    ui[doc.zoom_label].set_bounds(zoom_x + 21, 7, 40, 15);
    ui[doc.zoom_in].set_bounds(zoom_x + 62, 3, 20, 22);
    let icons_end = zoom_x - 4;
    let available = (icons_end - x).max(40);
    let needed = 17 * 18 + 4 * 5;
    let button_w = if available >= needed {
        18
    } else {
        ((available - 20) / 17).clamp(14, 18)
    };
    let sep_w = if available >= needed { 5 } else { 4 };
    let mut group_index = 0usize;
    let mut sep_index = 0usize;
    let mut in_group = 0usize;
    for button in &doc.tool_buttons {
        if in_group == TOOL_GROUPS[group_index] {
            if let Some(sep) = doc.toolbar_seps.get(sep_index).copied() {
                ui[sep].set_bounds(x, 5, sep_w, 18);
                ui[sep].set_visible(true);
                let line = ui.scheme().button_shadow;
                ui[sep].draw(move |d: &mut Drawing| {
                    d.line(Point::new(sep_w / 2, 0), Point::new(sep_w / 2, 18), line);
                });
            }
            sep_index += 1;
            group_index += 1;
            in_group = 0;
            x += sep_w;
        }
        ui[button.handle].set_bounds(x, 3, button_w, 22);
        x += button_w;
        in_group += 1;
    }

    let info_visible = !doc.info_message.is_empty();
    ui[doc.info_label].set_bounds(MARGIN, 30, width - MARGIN * 2, 16);
    ui[doc.info_label].set_visible(info_visible);
    let top = if info_visible { 48 } else { 32 };
    let content_h = (height - top - MARGIN).max(120);

    doc.tabs_mode = width < 1050;
    let tabs_mode = doc.tabs_mode;
    let collapsed = doc.side_collapsed;
    ui[doc.side_strip].set_visible(collapsed);
    if collapsed {
        ui[doc.palette.group_box].set_visible(false);
        ui[doc.parts_group].set_visible(false);
        ui[doc.props_group].set_visible(false);
        ui[doc.parts_tab].set_visible(false);
        ui[doc.props_tab].set_visible(false);
        let strip_x = width - MARGIN - 24;
        ui[doc.side_strip].set_bounds(strip_x, top, 24, content_h);
        ui[doc.side_toggle].set_caption(">>");
        ui[doc.side_toggle].set_bounds(strip_x + 2, top + 3, 20, 22);
        ui[doc.side_toggle].set_visible(true);
        ui[doc.surface_scroll].set_bounds(
            MARGIN,
            top,
            (strip_x - MARGIN - MARGIN).max(140),
            content_h,
        );
        doc.center_w = (strip_x - MARGIN * 2).max(140);
        doc.center_h = content_h;
    } else if tabs_mode {
        let side_w = ((width * 26) / 100).clamp(190, 250);
        let side_x = width - MARGIN - side_w;
        let surface_w = (side_x - MARGIN - MARGIN).max(140);
        ui[doc.surface_scroll].set_bounds(MARGIN, top, surface_w, content_h);
        doc.center_w = surface_w;
        doc.center_h = content_h;
        let palette_h = palette_height(doc, content_h);
        layout_palette(ui, doc, side_x, top, side_w, palette_h);
        let tabs_top = top + palette_h + 6;
        let lower_h = (content_h - palette_h - 6).max(120);
        let parts_active = doc.side_tab == 0;
        ui[doc.parts_tab].set_checked(parts_active);
        ui[doc.parts_tab].set_bounds(side_x + 4, tabs_top + 3, 62, 21);
        ui[doc.props_tab].set_checked(!parts_active);
        ui[doc.props_tab].set_bounds(side_x + 68, tabs_top + 3, 82, 21);
        ui[doc.parts_tab].set_visible(true);
        ui[doc.props_tab].set_visible(true);
        ui[doc.side_toggle].set_caption("<<");
        ui[doc.side_toggle].set_bounds(side_x + side_w - 24, tabs_top + 3, 21, 21);
        ui[doc.side_toggle].set_visible(true);
        ui[doc.parts_group].set_caption("");
        ui[doc.parts_group].set_bounds(side_x, tabs_top, side_w, lower_h);
        ui[doc.props_group].set_caption("");
        ui[doc.props_group].set_bounds(side_x, tabs_top, side_w, lower_h);
        ui[doc.parts_group].set_visible(parts_active);
        ui[doc.props_group].set_visible(!parts_active);
        let inner_w = (side_w - 12).max(40);
        let inner_h = (lower_h - 32).max(40);
        if parts_active {
            ui[doc.parts_scroll].set_bounds(6, 26, inner_w, inner_h);
            doc.parts_view_w = inner_w;
            doc.parts_view_h = inner_h;
        } else {
            ui[doc.props].set_bounds(6, 26, inner_w, inner_h);
        }
    } else {
        let left_w = ((width * 17) / 100).clamp(220, 280);
        let right_w = ((width * 20) / 100).clamp(280, 340);
        let surface_x = MARGIN + left_w + MARGIN;
        let right_x = width - MARGIN - right_w;
        let surface_w = (right_x - MARGIN - surface_x).max(140);
        let palette_h = palette_height(doc, content_h);
        layout_palette(ui, doc, MARGIN, top, left_w, palette_h);
        let parts_top = top + palette_h + 6;
        let parts_h = (content_h - palette_h - 6).max(120);
        ui[doc.parts_group].set_caption("Parts");
        ui[doc.parts_group].set_bounds(MARGIN, parts_top, left_w, parts_h);
        ui[doc.parts_group].set_visible(true);
        let parts_inner_w = (left_w - 12).max(40);
        let parts_inner_h = (parts_h - 24).max(40);
        ui[doc.parts_scroll].set_bounds(6, 18, parts_inner_w, parts_inner_h);
        doc.parts_view_w = parts_inner_w;
        doc.parts_view_h = parts_inner_h;
        ui[doc.props_group].set_caption("Properties");
        ui[doc.props_group].set_bounds(right_x, top, right_w, content_h);
        ui[doc.props_group].set_visible(true);
        ui[doc.props].set_bounds(6, 18, (right_w - 12).max(40), (content_h - 24).max(40));
        ui[doc.surface_scroll].set_bounds(surface_x, top, surface_w, content_h);
        doc.center_w = surface_w;
        doc.center_h = content_h;
        ui[doc.parts_tab].set_visible(false);
        ui[doc.props_tab].set_visible(false);
        ui[doc.side_toggle].set_caption("<<");
        ui[doc.side_toggle].set_bounds(right_x + right_w - 24, top + 2, 21, 19);
        ui[doc.side_toggle].set_visible(true);
    }

    if (!doc.zoom_initialised || !doc.zoom_user_set) && doc.center_w > 40 && doc.center_h > 40 {
        let percent = fit_zoom_percent(
            doc.center_w,
            doc.center_h,
            doc.form_w.max(1),
            doc.form_h.max(1),
        );
        ui[doc.surface].set_zoom_percent(percent);
        doc.zoom_initialised = true;
    }
    center_surface_view(ui, doc, doc.center_w, doc.center_h);
    update_zoom_label(ui, doc);
}

fn center_surface_view(ui: &mut Ui<Msg>, doc: &GuiScreenDoc, view_w: i32, view_h: i32) {
    let percent = ui[doc.surface].zoom_percent();
    let width = doc.form_w.max(1);
    let height = doc.form_h.max(1);
    let content_w = (width as f32 * percent as f32 / 100.0).round() as i32;
    let content_h = (height as f32 * percent as f32 / 100.0).round() as i32;
    let offset = if content_w <= view_w - 4 && content_h <= view_h - 4 {
        Point::new(
            ((view_w - content_w) / 2).max(0),
            ((view_h - content_h) / 2).max(0),
        )
    } else {
        Point::new(0, 0)
    };
    ui[doc.surface].set_view_offset(offset);
}

fn update_zoom_label(ui: &mut Ui<Msg>, doc: &GuiScreenDoc) {
    let percent = ui[doc.surface].zoom_percent();
    ui[doc.zoom_label].set_caption(format!("{percent}%"));
}

fn element_depth(screen: &Screen, index: usize) -> usize {
    let mut depth = 0;
    let mut current = screen.elements.get(index).and_then(|e| e.parent.as_deref());
    let mut guard = 0;
    while let Some(parent) = current {
        guard += 1;
        if guard > 64 {
            break;
        }
        depth += 1;
        current = screen
            .elements
            .iter()
            .find(|candidate| candidate.id == parent)
            .and_then(|candidate| candidate.parent.as_deref());
    }
    depth
}

fn parent_origin(screen: &Screen, element: &Element) -> (i32, i32) {
    let mut x = 0;
    let mut y = 0;
    let mut parent = element.parent.as_deref();
    let mut guard = 0;
    while let Some(id) = parent {
        guard += 1;
        if guard > 64 {
            break;
        }
        let Some(candidate) = screen.elements.iter().find(|candidate| candidate.id == id) else {
            break;
        };
        x += candidate.rect[0];
        y += candidate.rect[1];
        parent = candidate.parent.as_deref();
    }
    (x, y)
}

fn absolute_rect(screen: &Screen, element: &Element) -> Rect {
    let (px, py) = parent_origin(screen, element);
    [
        px + element.rect[0],
        py + element.rect[1],
        element.rect[2],
        element.rect[3],
    ]
}

fn absolute_click_rect(screen: &Screen, element: &Element) -> Rect {
    let parent = parent_origin(screen, element);
    let local = element.hit.unwrap_or(element.rect);
    [parent.0 + local[0], parent.1 + local[1], local[2], local[3]]
}

fn element_index(screen: &Screen, id: &str) -> Option<usize> {
    screen.elements.iter().position(|element| element.id == id)
}

fn design_id(index: usize) -> DesignId {
    DesignId::new(index as u32 + 1)
}

fn condition_page_state(condition: &gui::Condition, page_key: &str, page: &str) -> Option<bool> {
    match condition {
        gui::Condition::All(items) => {
            let mut all_true = true;
            for item in items {
                match condition_page_state(item, page_key, page) {
                    Some(false) => return Some(false),
                    Some(true) => {}
                    None => all_true = false,
                }
            }
            if all_true { Some(true) } else { None }
        }
        gui::Condition::Any(items) => {
            let mut all_false = true;
            for item in items {
                match condition_page_state(item, page_key, page) {
                    Some(true) => return Some(true),
                    Some(false) => {}
                    None => all_false = false,
                }
            }
            if all_false { Some(false) } else { None }
        }
        gui::Condition::Test(test) => {
            let gui::Subject::Value(key) = &test.subject else {
                return None;
            };
            if key != page_key {
                return None;
            }
            let literal = match &test.op {
                gui::ConditionOp::Is(operand)
                | gui::ConditionOp::Not(operand)
                | gui::ConditionOp::MoreThan(operand)
                | gui::ConditionOp::LessThan(operand) => match operand {
                    gui::Operand::Literal(gui::OperandValue::Text(text)) => text.clone(),
                    gui::Operand::Literal(gui::OperandValue::Number(number)) => number.to_string(),
                    gui::Operand::Literal(gui::OperandValue::Flag(flag)) => flag.to_string(),
                    gui::Operand::Value(_) => return None,
                },
                gui::ConditionOp::Empty(_) => String::new(),
            };
            match &test.op {
                gui::ConditionOp::Is(_) => Some(page == literal),
                gui::ConditionOp::Not(_) => Some(page != literal),
                gui::ConditionOp::Empty(empty) => Some(page.is_empty() == *empty),
                gui::ConditionOp::MoreThan(_) | gui::ConditionOp::LessThan(_) => None,
            }
        }
    }
}

fn element_may_show_on_page(screen: &Screen, element: &Element, page: &str) -> bool {
    let page_key = format!("{}.page", screen.key);
    for condition in &element.when {
        if condition_page_state(condition, &page_key, page) == Some(false) {
            return false;
        }
    }
    true
}

fn page_group_info(screen: &Screen, element_id: &str, element: &Element) -> (usize, String) {
    if screen.pages.is_empty() {
        return (0, "All Parts".to_owned());
    }
    let shown: Vec<usize> = screen
        .pages
        .iter()
        .enumerate()
        .filter_map(|(index, page)| {
            element_may_show_on_page(screen, element, page).then_some(index)
        })
        .collect();
    if shown.is_empty() {
        return (usize::MAX, "Other States".to_owned());
    }
    if shown.len() == screen.pages.len() {
        return (0, "All Pages".to_owned());
    }
    let labels: Vec<String> = shown
        .iter()
        .map(|index| crate::display::title_case_label(&screen.pages[*index]))
        .collect();
    let label = if labels.len() == 1 {
        format!("{} Page", labels[0])
    } else {
        format!("{} Pages", labels.join(", "))
    };
    let _ = element_id;
    (1 + shown[0], label)
}

fn part_base_name(element: &Element) -> String {
    if element.name.trim().is_empty() {
        crate::display::humanize_slug(&element.id)
    } else {
        element.name.clone()
    }
}

fn build_parts_rows(
    data: &GuiData,
    project: &Project,
    screen_key: &str,
    screen: &Screen,
    doc: &GuiScreenDoc,
) -> Vec<GuiPartRow> {
    let current_visible = doc
        .previews
        .get(doc.preview)
        .map(|preview| render::preview_visible_ids(data, project, screen_key, preview))
        .unwrap_or_default();
    let mut groups: Vec<(usize, String, Vec<GuiPartRow>)> = Vec::new();
    for (index, element) in screen.elements.iter().enumerate() {
        let base = part_base_name(element);
        let duplicate = screen
            .elements
            .iter()
            .filter(|other| part_base_name(other) == base)
            .count()
            > 1;
        let (order, group) = page_group_info(screen, &element.id, element);
        let name = if duplicate {
            format!("{base}, {group}")
        } else {
            base
        };
        let visible = current_visible.contains(&element.id);
        let row = GuiPartRow::Part {
            element: element.id.clone(),
            name,
            visible,
            depth: element_depth(screen, index),
        };
        if let Some((_, _, rows)) = groups.iter_mut().find(|(_, label, _)| *label == group) {
            rows.push(row);
        } else {
            groups.push((order, group, vec![row]));
        }
    }
    groups.sort_by_key(|(order, _, _)| *order);
    let mut out = Vec::new();
    for (_, heading, rows) in groups {
        out.push(GuiPartRow::Heading(heading));
        out.extend(rows);
    }
    out
}

/// Rebuilds the parts list drawing, the design surface items and the property
/// rows from the project's current GUI data.
pub fn refresh_screen(
    ui: &mut Ui<Msg>,
    doc: &mut GuiScreenDoc,
    project: &Project,
    source: Option<&AppBitmapSource>,
) {
    let data = project.gui_data();
    let builtin = builtin_for(project);
    let Some(screen) = data.screens.get(&doc.key).cloned() else {
        ui[doc.surface].set_items(Vec::new());
        ui[doc.props].set_rows(Vec::new());
        return;
    };
    let compose = doc.show_game_screen
        && matches!(
            screen.kind,
            gui::ScreenKind::Window
                | gui::ScreenKind::Box
                | gui::ScreenKind::Popup
                | gui::ScreenKind::Panel
        );
    let (form_w, form_h, origin_x, origin_y) = if compose {
        (640, 480, screen.rect[0], screen.rect[1])
    } else {
        (screen.rect[2].max(1), screen.rect[3].max(1), 0, 0)
    };
    doc.composed = compose;
    doc.surface_origin_x = origin_x;
    doc.surface_origin_y = origin_y;
    let mut relayout = false;
    if doc.form_w != form_w || doc.form_h != form_h || !doc.zoom_initialised && doc.form_w == 0 {
        let changed = doc.form_w != form_w || doc.form_h != form_h;
        doc.form_w = form_w;
        doc.form_h = form_h;
        ui[doc.surface].set_form_size(form_w, form_h);
        if changed {
            doc.zoom_initialised = false;
            relayout = true;
        }
    }
    let info_visible = !doc.info_message.is_empty();
    if doc.info_visible != info_visible {
        doc.info_visible = info_visible;
        relayout = true;
    }
    if relayout {
        layout_screen(ui, doc, doc.width, doc.height);
    }
    ui[doc.show_game].set_checked(doc.show_game_screen);
    // Screen elements may have changed: prune stale selections.
    doc.selected
        .retain(|id| element_index(&screen, id).is_some());
    if let Some(primary) = doc.primary.clone()
        && element_index(&screen, &primary).is_none()
    {
        doc.primary = doc.selected.last().cloned();
    }

    let previews = render::preview_list(&data, &doc.key);
    let names: Vec<String> = previews
        .iter()
        .map(|preview| preview.name.clone())
        .collect();
    if doc.previews.len() != previews.len() || doc.preview_names != names {
        let selected = doc.preview.min(previews.len().saturating_sub(1));
        doc.previews = previews;
        doc.preview_names = names.clone();
        doc.preview = selected;
        ui[doc.preview_combo].set_items(names);
        ui[doc.preview_combo].select(Some(doc.preview));
    }
    doc.preview = doc.preview.min(doc.previews.len().saturating_sub(1));

    let render_key = (
        project.revision(),
        doc.preview,
        doc.show_game_screen,
        compose,
    );
    if doc.render_key != Some(render_key) || doc.rendered_image.is_none() {
        let image = source.and_then(|source| {
            doc.previews.get(doc.preview).and_then(|preview| {
                if compose {
                    let backdrop_key =
                        (render::backdrop_keys(&data, &doc.key), preview.name.clone());
                    let refresh_backdrop = doc.game_backdrop.is_none()
                        || doc.game_backdrop_stale
                        || doc.game_backdrop_key.as_ref() != Some(&backdrop_key);
                    if refresh_backdrop {
                        doc.game_backdrop =
                            render::game_backdrop(&data, project, source, &doc.key, preview);
                        doc.game_backdrop_key = Some(backdrop_key);
                        doc.game_backdrop_stale = false;
                    }
                    doc.game_backdrop.as_ref().and_then(|backdrop| {
                        render::compose_preview(backdrop, &data, project, source, &doc.key, preview)
                    })
                } else {
                    render::render_screen(&data, project, source, &doc.key, preview)
                }
            })
        });
        ui[doc.surface].set_background(image.clone());
        doc.rendered_image = image;
        doc.render_key = Some(render_key);
    }
    doc.parts_rows = build_parts_rows(&data, project, &doc.key, &screen, doc);
    let part_names: std::collections::BTreeMap<String, String> = doc
        .parts_rows
        .iter()
        .filter_map(|row| match row {
            GuiPartRow::Part { element, name, .. } => Some((element.clone(), name.clone())),
            GuiPartRow::Heading(_) => None,
        })
        .collect();

    // Design surface items.
    let mut items = Vec::new();
    for (index, element) in screen.elements.iter().enumerate() {
        let id = design_id(index);
        let abs = absolute_rect(&screen, element);
        let rect = BevelRect::new(
            origin_x + abs[0],
            origin_y + abs[1],
            abs[2].max(1),
            abs[3].max(1),
        );
        let name = part_names
            .get(&element.id)
            .cloned()
            .unwrap_or_else(|| part_base_name(element));
        let item = if doc.show_click_areas {
            let click = absolute_click_rect(&screen, element);
            DesignItem::area(
                id,
                BevelRect::new(
                    origin_x + click[0],
                    origin_y + click[1],
                    click[2].max(1),
                    click[3].max(1),
                ),
                name,
            )
        } else {
            DesignItem::outline(id, rect)
        };
        let mut item = item
            .hidden(doc.hidden_parts.contains(&element.id))
            .locked(doc.locked_parts.contains(&element.id));
        if let Some(parent) = element
            .parent
            .as_deref()
            .and_then(|parent| element_index(&screen, parent))
        {
            item = item.parent(design_id(parent));
        }
        items.push(item);
    }
    let selection: Vec<DesignId> = doc
        .selected
        .iter()
        .filter_map(|id| element_index(&screen, id).map(design_id))
        .collect();
    ui[doc.surface].set_items(items);
    ui[doc.surface].set_selection(selection);
    ui[doc.show_areas].set_checked(doc.show_click_areas);

    // Parts canvas and scroll height.
    let rows = doc.parts_rows.len();
    let canvas_h = ((rows.max(1) as i32) * ROW_HEIGHT).max(1);
    let view_w = doc.parts_view_w.max(1);
    let inner_h = (doc.parts_view_h - 4).max(1);
    let vertical_bar = canvas_h > inner_h;
    let canvas_w = (view_w - 4 - i32::from(vertical_bar) * 17).max(20);
    doc.parts_canvas_w = canvas_w;
    ui[doc.parts_canvas].set_bounds(0, 0, canvas_w, canvas_h);
    redraw_parts(ui, doc, &screen, &data);
    palette::refresh_palette(ui, doc, &data, builtin, project, source);

    // Property inspector.
    let selected_ids: Vec<String> = doc
        .selected
        .iter()
        .filter(|id| element_index(&screen, id).is_some())
        .cloned()
        .collect();
    let selected = doc
        .primary
        .clone()
        .filter(|id| element_index(&screen, id).is_some())
        .or_else(|| selected_ids.last().cloned());
    let rows = properties::property_rows(
        &data,
        builtin,
        project,
        source,
        &doc.key,
        selected.as_deref(),
    );
    let differing = if selected_ids.len() > 1 {
        selected
            .as_deref()
            .map(|primary| {
                properties::differing_fields(
                    &data,
                    builtin,
                    project,
                    source,
                    &doc.key,
                    primary,
                    &selected_ids,
                )
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let keep_selection = ui[doc.props]
        .selected()
        .filter(|id| rows.iter().any(|row| row_has_id(row, *id)));
    ui[doc.props].set_rows(rows);
    for id in differing {
        ui[doc.props].set_different(PropertyId::new(id), true);
    }
    let default_id = if selected.is_some() {
        PropertyId::new(20)
    } else {
        PropertyId::new(1)
    };
    ui[doc.props].select(keep_selection.unwrap_or(default_id));
    update_zoom_label(ui, doc);
    update_info_label(ui, doc);
}

fn row_has_id(row: &bevel::PropertyRow, id: PropertyId) -> bool {
    row.property_id() == id
        || row
            .children_rows()
            .iter()
            .any(|child| row_has_id(child, id))
}

fn update_info_label(ui: &mut Ui<Msg>, doc: &GuiScreenDoc) {
    ui[doc.info_label].set_caption(doc.info_message.clone());
    ui[doc.info_label].set_visible(!doc.info_message.is_empty());
}

fn fit_part_caption(ui: &Ui<Msg>, name: &str, depth: usize, width: i32) -> String {
    let text_x = 40 + depth as i32 * 8;
    crate::shell::start::fit_text(ui, name, (width - text_x - 4).max(0))
}

#[cfg(test)]
pub(crate) fn part_captions(ui: &Ui<Msg>, rows: &[GuiPartRow], width: i32) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            GuiPartRow::Heading(name) => name.clone(),
            GuiPartRow::Part { name, depth, .. } => fit_part_caption(ui, name, *depth, width),
        })
        .collect()
}

fn redraw_parts(ui: &mut Ui<Msg>, doc: &mut GuiScreenDoc, screen: &Screen, data: &GuiData) {
    let scheme = ui.scheme().clone();
    let dark = scheme.is_dark();
    let eye = eostudio::icons::image_for(eostudio::icons::Icon::Eye, dark);
    let eye_hidden = eostudio::icons::image_for(eostudio::icons::Icon::EyeHidden, dark);
    struct PartRow {
        heading: bool,
        name: String,
        depth: usize,
        hidden: bool,
        locked: bool,
        selected: bool,
        primary: bool,
        preview_hidden: bool,
    }
    let mut rows = Vec::new();
    for row in &doc.parts_rows {
        match row {
            GuiPartRow::Heading(name) => rows.push(PartRow {
                heading: true,
                name: name.clone(),
                depth: 0,
                hidden: false,
                locked: false,
                selected: false,
                primary: false,
                preview_hidden: false,
            }),
            GuiPartRow::Part {
                element,
                name,
                visible,
                depth,
            } => {
                let Some(element_def) = screen
                    .elements
                    .iter()
                    .find(|candidate| candidate.id == *element)
                else {
                    continue;
                };
                rows.push(PartRow {
                    heading: false,
                    name: name.clone(),
                    depth: *depth,
                    hidden: doc.hidden_parts.contains(element),
                    locked: doc.locked_parts.contains(element),
                    selected: doc.selected.contains(element),
                    primary: doc.primary.as_deref() == Some(element.as_str()),
                    preview_hidden: !visible || element_def.kind == gui::ElementKind::Group,
                });
            }
        }
    }
    let _ = data;
    let width = doc.parts_canvas_w.max(1);
    let tooltips: Vec<String> = rows
        .iter()
        .map(|row| row.name.replace(['\r', '\n'], " "))
        .collect();
    if let Ok(mut stored) = doc.part_tooltips.lock() {
        *stored = tooltips;
    }
    let captions: Vec<String> = rows
        .iter()
        .map(|row| {
            if row.heading {
                row.name.clone()
            } else {
                fit_part_caption(ui, &row.name, row.depth, width)
            }
        })
        .collect();
    ui[doc.parts_canvas].draw(move |d: &mut Drawing| {
        let height = (rows.len() as i32 * ROW_HEIGHT).max(1);
        d.fill_rect(BevelRect::new(0, 0, width, height), scheme.window);
        for (index, row) in rows.iter().enumerate() {
            let y = index as i32 * ROW_HEIGHT;
            let row_rect = BevelRect::new(0, y, width, ROW_HEIGHT);
            if row.heading {
                d.fill_rect(row_rect, scheme.button_face);
                d.line(
                    Point::new(0, y + ROW_HEIGHT - 1),
                    Point::new(width, y + ROW_HEIGHT - 1),
                    scheme.button_shadow,
                );
                d.bold_text(
                    Point::new(4, y + 3),
                    captions[index].clone(),
                    scheme.window_text,
                );
                continue;
            }
            if row.selected {
                let fill = if row.primary {
                    scheme.highlight
                } else {
                    scheme.button_light
                };
                d.fill_rect(row_rect, fill);
            }
            if row.primary {
                d.frame_rect(row_rect, scheme.highlight);
            }
            let fg = if row.selected && row.primary {
                scheme.highlight_text
            } else if row.hidden || row.preview_hidden {
                scheme.gray_text
            } else {
                scheme.window_text
            };
            d.image(
                Point::new(4, y + 2),
                if row.hidden { &eye_hidden } else { &eye },
            );
            let lock_x = 24;
            let lock_y = y + 4;
            let lock_color = if row.locked { fg } else { scheme.gray_text };
            d.line(
                Point::new(lock_x + 3, lock_y + 4),
                Point::new(lock_x + 3, lock_y + 2),
                lock_color,
            );
            d.line(
                Point::new(lock_x + 3, lock_y + 2),
                Point::new(lock_x + 6, lock_y + 2),
                lock_color,
            );
            d.line(
                Point::new(lock_x + 6, lock_y + 2),
                Point::new(lock_x + 6, lock_y + 4),
                lock_color,
            );
            if row.locked {
                d.fill_rect(BevelRect::new(lock_x + 1, lock_y + 4, 8, 7), lock_color);
                d.fill_rect(BevelRect::new(lock_x + 4, lock_y + 6, 2, 3), scheme.window);
            } else {
                d.frame_rect(BevelRect::new(lock_x + 1, lock_y + 4, 8, 7), lock_color);
            }
            let text_x = 40 + row.depth as i32 * 8;
            d.text(Point::new(text_x, y + 3), captions[index].clone(), fg);
            if row.locked && row.hidden {
                d.text(Point::new(width - 28, y + 3), "off", scheme.gray_text);
            }
        }
    });
}

/// Opens the preview editor's screen document tab.
pub(crate) fn open_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, preview_tab: bool) {
    let DocKey::GuiScreen(screen_key) = key else {
        return;
    };
    let screen_key = screen_key.clone();
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let source = app.bitmaps.clone();
    let title = crate::documents::document_title(Some(&project), key);
    let id = key.panel_id();
    let root = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(
        app.dock,
        DockPanel::new(title.as_str())
            .id(id)
            .hint(format!("gui/screens/{screen_key}.toml"))
            .preview(preview_tab),
        root,
    );
    let mut doc = build_screen_document(ui, root, key);
    doc.side_collapsed = app.settings.gui_side_collapsed;
    doc.show_game_screen = app.settings.gui_show_game_screen;
    doc.previews = render::preview_list(&project.gui_data(), &screen_key);
    doc.preview_names = doc.previews.iter().map(|p| p.name.clone()).collect();
    doc.preview = doc
        .previews
        .iter()
        .position(|preview| preview.main)
        .or_else(|| {
            doc.previews
                .iter()
                .position(|preview| !preview.name.eq_ignore_ascii_case("Empty"))
        })
        .unwrap_or(0);
    ui[doc.preview_combo].set_items(doc.preview_names.clone());
    ui[doc.preview_combo].select(Some(doc.preview));
    layout_screen(ui, &mut doc, 760, 420);
    doc.zoom_initialised = false;
    refresh_screen(ui, &mut doc, &project, source.as_ref());
    let mut document = crate::documents::Document::new(key.clone(), panel, None, None, None);
    document.preview = preview_tab;
    document.gui = Some(doc);
    app.documents.push(document);
    ui.activate_panel(panel);
    app.focus_document(ui, key);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    let message = format!("Opened {title}");
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
}

fn doc_mut<'a>(app: &'a mut App, key: &DocKey) -> Option<&'a mut crate::documents::Document> {
    app.documents
        .iter_mut()
        .find(|document| &document.key == key)
}

fn project_gui_file_text(data: &GuiData, relative: &str) -> Option<String> {
    if relative == "theme.toml" {
        Some(gui::write::write_theme(&data.theme))
    } else if relative == "sprites.toml" {
        Some(gui::write::write_sprites(
            &data.sprites.values().cloned().collect::<Vec<_>>(),
        ))
    } else if relative == "values.toml" {
        Some(gui::write::write_values(
            &data.values.values().cloned().collect::<Vec<_>>(),
        ))
    } else if relative == "actions.toml" {
        Some(gui::write::write_actions(
            &data.actions.values().cloned().collect::<Vec<_>>(),
        ))
    } else if relative == "messages.toml" {
        Some(gui::write::write_messages(&data.messages))
    } else if relative == "texts.toml" {
        Some(gui::write::write_texts(
            &data.texts.values().cloned().collect::<Vec<_>>(),
        ))
    } else if relative == "sounds.toml" {
        Some(gui::write::write_sounds(
            &data.sounds.values().cloned().collect::<Vec<_>>(),
        ))
    } else if let Some(stem) = relative
        .strip_prefix("screens/")
        .and_then(|rest| rest.strip_suffix(".toml"))
    {
        data.screens.get(stem).map(gui::write::write_screen)
    } else {
        None
    }
}

fn apply_file_state(project: &mut Project, relative: &str, state: &Option<String>) -> bool {
    match state {
        Some(text) => project.set_gui_file(relative, text).is_ok(),
        None => project.remove_gui_file(relative),
    }
}

fn apply_client_state(project: &mut Project, relative: &str, state: &Option<Vec<u8>>) -> bool {
    match state {
        Some(bytes) => {
            project.insert_client_file(relative.to_owned(), bytes.clone());
            true
        }
        None => {
            project.remove_client_file(relative);
            true
        }
    }
}

/// Applies a batch of GUI edits as one undoable step.
pub(crate) fn apply_gui_edits(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    label: &str,
    edits: Vec<GuiEdit>,
    extra_relative: Vec<String>,
    moved_info: bool,
) -> Result<bool, String> {
    let Some(open) = app.open.as_ref() else {
        return Err("No project open".to_owned());
    };
    let builtin = builtin_for(&open.project);
    let mut relative_paths: BTreeSet<String> = extra_relative.into_iter().collect();
    let mut reset_screens: BTreeSet<String> = BTreeSet::new();
    let mut reset_theme = false;
    let picture_change = edits.iter().any(|edit| {
        matches!(
            edit,
            GuiEdit::ChangeField {
                value: ElementField::Sprite(_),
                ..
            }
        )
    });
    for edit in &edits {
        match edit {
            GuiEdit::ChangeField { screen, .. }
            | GuiEdit::MoveElement { screen, .. }
            | GuiEdit::ResizeElement { screen, .. }
            | GuiEdit::AddElement { screen, .. }
            | GuiEdit::DeleteElement { screen, .. }
            | GuiEdit::DuplicateElement { screen, .. }
            | GuiEdit::ReorderElement { screen, .. }
            | GuiEdit::ReparentElement { screen, .. }
            | GuiEdit::ResetElement { screen, .. }
            | GuiEdit::ReplaceElement { screen, .. } => {
                relative_paths.insert(format!("screens/{screen}.toml"));
                reset_screens.remove(screen);
            }
            GuiEdit::ResetFile { file } => match file {
                GuiFileKind::Screen(screen) => {
                    reset_screens.insert(screen.clone());
                }
                GuiFileKind::Theme => reset_theme = true,
                GuiFileKind::Sprites => {
                    relative_paths.insert("sprites.toml".to_owned());
                }
                GuiFileKind::Values => {
                    relative_paths.insert("values.toml".to_owned());
                }
                GuiFileKind::Actions => {
                    relative_paths.insert("actions.toml".to_owned());
                }
                GuiFileKind::Messages => {
                    relative_paths.insert("messages.toml".to_owned());
                }
                GuiFileKind::Texts => {
                    relative_paths.insert("texts.toml".to_owned());
                }
                GuiFileKind::Sounds => {
                    relative_paths.insert("sounds.toml".to_owned());
                }
            },
            GuiEdit::RenameKey { .. } | GuiEdit::RestoreFile { .. } => {}
        }
    }
    let refresh_tree = edits.iter().any(|edit| {
        !matches!(
            edit,
            GuiEdit::ChangeField { .. }
                | GuiEdit::MoveElement { .. }
                | GuiEdit::ResizeElement { .. }
                | GuiEdit::AddElement { .. }
                | GuiEdit::DeleteElement { .. }
                | GuiEdit::DuplicateElement { .. }
                | GuiEdit::ReorderElement { .. }
                | GuiEdit::ReparentElement { .. }
                | GuiEdit::ResetElement { .. }
        )
    });
    // Shared GUI files invalidate every cached backdrop; screen edits only
    // invalidate documents whose composed backdrop names the edited screen.
    let backdrop_stale = relative_paths
        .iter()
        .any(|relative| !relative.starts_with("screens/"));
    let changed_screens: Vec<String> = relative_paths
        .iter()
        .filter_map(|relative| {
            relative
                .strip_prefix("screens/")
                .and_then(|rest| rest.strip_suffix(".toml"))
                .map(str::to_owned)
        })
        .collect();
    let _ = &open;
    let changed = app
        .edit_project(|project, _refs| -> Result<Vec<GuiFileChange>, String> {
            let mut data = project.gui_data();
            for edit in edits {
                apply_edit(&mut data, builtin, edit).map_err(|error| error.to_string())?;
            }
            let mut changes = Vec::new();
            for relative in relative_paths {
                let before = project.gui.file_toml(&relative);
                let after = if reset_theme && relative == "theme.toml" {
                    None
                } else if let Some(stem) = relative
                    .strip_prefix("screens/")
                    .and_then(|rest| rest.strip_suffix(".toml"))
                    && reset_screens.contains(stem)
                    && builtin.screens.contains_key(stem)
                {
                    None
                } else {
                    project_gui_file_text(&data, &relative)
                };
                if before == after {
                    continue;
                }
                let applied = apply_file_state(project, &relative, &after);
                if !applied && after.is_some() {
                    return Err(format!("Could not write {relative}"));
                }
                changes.push(GuiFileChange {
                    relative,
                    before,
                    after,
                });
            }
            Ok(changes)
        })
        .ok_or_else(|| "No project open".to_owned())??;
    if changed.is_empty() {
        return Ok(false);
    }
    let entry = GuiHistoryEntry {
        id: 0,
        label: label.to_owned(),
        files: changed,
        client_files: Vec::new(),
    };
    if let Some(document) = doc_mut(app, key) {
        document.gui_history.push(entry);
        document.dirty = !document.gui_history.is_clean_at(document.gui_save_point);
        let dirty = document.dirty;
        ui.set_panel_dirty(document.panel, dirty);
    }
    if moved_info {
        mark_info_once(
            app,
            key,
            "Layout changes are saved for clients that read the exported interface. The original client keeps its built-in layout.",
        );
    } else if picture_change {
        mark_info_once(
            app,
            key,
            "Picture changes are saved in the project; the original client shows them as well.",
        );
    }
    refresh_after_gui_change_with_tree(
        app,
        ui,
        key,
        refresh_tree,
        backdrop_stale,
        &changed_screens,
    );
    Ok(true)
}

fn mark_info_once(app: &mut App, key: &DocKey, message: &str) {
    if let Some(document) = doc_mut(app, key)
        && let Some(doc) = document.gui.as_mut()
        && !doc.info_shown
    {
        doc.info_shown = true;
        doc.info_message = message.to_owned();
    }
}

pub(crate) fn refresh_after_gui_change(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    refresh_after_gui_change_with_tree(app, ui, key, true, true, &[]);
}

fn refresh_after_gui_change_with_tree(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    refresh_tree: bool,
    backdrop_stale: bool,
    changed_screens: &[String],
) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let source = app.bitmaps.clone();
    for document in &mut app.documents {
        if let Some(doc) = document.gui.as_mut()
            && (backdrop_stale
                || doc
                    .game_backdrop_key
                    .as_ref()
                    .is_some_and(|(keys, _)| keys.iter().any(|key| changed_screens.contains(key))))
        {
            doc.game_backdrop_stale = true;
        }
    }
    let keys: Vec<DocKey> = app
        .documents
        .iter()
        .filter(|document| document.gui.is_some())
        .map(|document| document.key.clone())
        .collect();
    for doc_key in keys {
        if let Some(document) = app
            .documents
            .iter_mut()
            .find(|document| document.key == doc_key)
            && let Some(doc) = document.gui.as_mut()
        {
            refresh_screen(ui, doc, &project, source.as_ref());
        }
    }
    let theme_keys: Vec<DocKey> = app
        .documents
        .iter()
        .filter(|document| document.gui_theme.is_some())
        .map(|document| document.key.clone())
        .collect();
    for theme_key in theme_keys {
        if let Some(document) = app
            .documents
            .iter_mut()
            .find(|document| document.key == theme_key)
            && let Some(theme_doc) = document.gui_theme.as_mut()
        {
            theme::refresh_theme_doc(ui, theme_doc, &project);
        }
    }
    let compare_keys: Vec<DocKey> = app
        .documents
        .iter()
        .filter(|document| document.gui_compare.is_some())
        .map(|document| document.key.clone())
        .collect();
    for compare_key in compare_keys {
        if let Some(document) = app
            .documents
            .iter_mut()
            .find(|document| document.key == compare_key)
            && let Some(state) = document.gui_compare.as_mut()
        {
            compare::refresh(ui, state, &project, source.as_ref());
        }
    }
    try_it::refresh_all(app, ui, &project);
    let message_keys: Vec<DocKey> = app
        .documents
        .iter()
        .filter(|document| document.gui_messages.is_some())
        .map(|document| document.key.clone())
        .collect();
    for message_key in message_keys {
        if let Some(document) = app
            .documents
            .iter_mut()
            .find(|document| document.key == message_key)
            && let Some(state) = document.gui_messages.as_mut()
        {
            messages_doc::refresh(ui, state, &project);
        }
    }
    let strings_keys: Vec<DocKey> = app
        .documents
        .iter()
        .filter(|document| document.strings.is_some())
        .map(|document| document.key.clone())
        .collect();
    for strings_key in strings_keys {
        if let Some(document) = app
            .documents
            .iter_mut()
            .find(|document| document.key == strings_key)
            && let Some(state) = document.strings.as_mut()
        {
            crate::strings_doc::refresh_strings_doc(ui, state, &project);
        }
    }
    let _ = key;
    if refresh_tree {
        app.refresh_project_tree_model(ui);
    } else {
        for screen in changed_screens {
            app.tree
                .refresh_gui_screen_row(ui, &mut app.project_tree, &project, screen);
        }
    }
    app.schedule_validation(ui, None, true);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    app.note_targeted_refresh(crate::app::TargetedRefresh::Gui);
}

pub(crate) fn record_history_and_refresh(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    label: &str,
    files: Vec<GuiFileChange>,
    moved_info: bool,
) {
    record_full_history_and_refresh(app, ui, key, label, files, Vec::new(), moved_info);
}

/// Records one undo step touching GUI overlay files and/or project client
/// files (string table lines) and refreshes the open GUI documents.
pub(crate) fn record_full_history_and_refresh(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    label: &str,
    files: Vec<GuiFileChange>,
    client_files: Vec<GuiClientChange>,
    moved_info: bool,
) {
    if files.is_empty() && client_files.is_empty() {
        return;
    }
    if let Some(document) = doc_mut(app, key) {
        document.gui_history.push(GuiHistoryEntry {
            id: 0,
            label: label.to_owned(),
            files,
            client_files,
        });
        document.dirty = !document.gui_history.is_clean_at(document.gui_save_point);
        let dirty = document.dirty;
        ui.set_panel_dirty(document.panel, dirty);
    }
    if moved_info {
        mark_info_once(
            app,
            key,
            "Layout changes are saved for clients that read the exported interface. The original client keeps its built-in layout.",
        );
    }
    refresh_after_gui_change(app, ui, key);
}

/// Undoes or redoes one GUI action for the active GUI document.
pub(crate) fn undo_redo(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, undo: bool) {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == key)
    else {
        return;
    };
    let entry = if undo {
        app.documents[index].gui_history.undo()
    } else {
        app.documents[index].gui_history.redo()
    };
    let Some(entry) = entry else {
        status::set_message(
            ui,
            app.status,
            if undo {
                "Nothing to undo"
            } else {
                "Nothing to redo"
            },
        );
        return;
    };
    let label = entry.label.clone();
    let changes = entry.files.clone();
    let client_changes = entry.client_files.clone();
    let applied = app
        .edit_project(|project, _refs| {
            for change in &changes {
                let state = if undo { &change.before } else { &change.after };
                apply_file_state(project, &change.relative, state);
            }
            for change in &client_changes {
                let state = if undo { &change.before } else { &change.after };
                apply_client_state(project, &change.relative, state);
            }
            project.recompute_dirty();
        })
        .is_some();
    if !applied {
        return;
    }
    let closed_new_screen = undo
        && label == "New Screen"
        && matches!(
            key,
            DocKey::GuiScreen(screen)
                if app.open.as_ref().is_some_and(|open| {
                    !open.project.gui_data().screens.contains_key(screen)
                })
        );
    if closed_new_screen {
        app.park_closed_gui_document(ui, key);
        refresh_after_gui_change(app, ui, key);
        status::set_message(ui, app.status, format!("Undid: {label}"));
        return;
    }
    if let Some(document) = doc_mut(app, key) {
        document.dirty = !document.gui_history.is_clean_at(document.gui_save_point);
        let dirty = document.dirty;
        ui.set_panel_dirty(document.panel, dirty);
    }
    refresh_after_gui_change(app, ui, key);
    status::set_message(
        ui,
        app.status,
        format!("{}: {label}", if undo { "Undid" } else { "Redid" }),
    );
}

/// Redoes a New Screen whose tab was closed by Undo, reopening the tab with
/// the parked history so later Redo steps continue normally.
pub(crate) fn redo_parked_new_screen(app: &mut App, ui: &mut Ui<Msg>) -> bool {
    let Some(index) = app.parked_gui_history.iter().position(|(key, history, _)| {
        matches!(key, DocKey::GuiScreen(_)) && history.redo_label() == Some("New Screen")
    }) else {
        return false;
    };
    let (key, mut history, save_point) = app.parked_gui_history.remove(index);
    let Some(entry) = history.redo() else {
        app.parked_gui_history.push((key, history, save_point));
        return false;
    };
    let applied = app
        .edit_project(|project, _refs| {
            for change in &entry.files {
                apply_file_state(project, &change.relative, &change.after);
            }
            for change in &entry.client_files {
                apply_client_state(project, &change.relative, &change.after);
            }
            project.recompute_dirty();
        })
        .is_some();
    if !applied {
        history.undo();
        app.parked_gui_history.push((key, history, save_point));
        return true;
    }
    open_document(app, ui, &key, false);
    if let Some(document) = doc_mut(app, &key) {
        document.gui_history = history;
        document.gui_save_point = save_point;
        document.dirty = !document.gui_history.is_clean_at(save_point);
        let dirty = document.dirty;
        ui.set_panel_dirty(document.panel, dirty);
    }
    refresh_after_gui_change(app, ui, &key);
    app.show_document_in_project_tree(ui, &key);
    status::set_message(ui, app.status, "Redid: New Screen");
    true
}

pub(crate) fn revert_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == key)
    else {
        return;
    };
    let steps = {
        let document = &mut app.documents[index];
        let target = document.gui_save_point;
        let mut entries = Vec::new();
        let mut guard = 0;
        while !document.gui_history.is_clean_at(target) && guard < 10000 {
            guard += 1;
            let current = document.gui_history.save_point();
            let undo = if current.cursor > target.cursor {
                true
            } else if current.cursor < target.cursor {
                false
            } else {
                // Same cursor, different fingerprint (a branch): undo one step.
                true
            };
            let entry = if undo {
                document.gui_history.undo()
            } else {
                document.gui_history.redo()
            };
            let Some(entry) = entry else {
                break;
            };
            entries.push((entry, undo));
        }
        entries
    };
    if steps.is_empty() {
        return;
    }
    app.edit_project(|project, _refs| {
        for (entry, undo) in &steps {
            for change in &entry.files {
                let state = if *undo { &change.before } else { &change.after };
                apply_file_state(project, &change.relative, state);
            }
            for change in &entry.client_files {
                let state = if *undo { &change.before } else { &change.after };
                apply_client_state(project, &change.relative, state);
            }
        }
        project.recompute_dirty();
    });
    if let Some(document) = doc_mut(app, key) {
        document.dirty = !document.gui_history.is_clean_at(document.gui_save_point);
        let dirty = document.dirty;
        ui.set_panel_dirty(document.panel, dirty);
    }
    refresh_after_gui_change(app, ui, key);
}

pub(crate) fn history_labels(app: &App, key: &DocKey) -> (Option<String>, Option<String>) {
    let Some(document) = app.documents.iter().find(|document| &document.key == key) else {
        return (None, None);
    };
    (
        document.gui_history.undo_label().map(str::to_owned),
        document.gui_history.redo_label().map(str::to_owned),
    )
}

pub(crate) fn select_all_parts(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(screen_key) = doc_screen_key(key) else {
        return;
    };
    let data = project.gui_data();
    let Some(screen) = data.screens.get(screen_key) else {
        return;
    };
    let all: Vec<String> = screen
        .elements
        .iter()
        .map(|element| element.id.clone())
        .collect();
    if let Some(document) = doc_mut(app, key)
        && let Some(doc) = document.gui.as_mut()
    {
        doc.primary = all.last().cloned();
        doc.selected = all;
    }
    refresh_current(app, ui, key);
}

fn ensure_part_preview(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, part: &str) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let Some(document) = doc_mut(app, key) else {
        return;
    };
    let Some(doc) = document.gui.as_mut() else {
        return;
    };
    if doc.previews.get(doc.preview).is_some_and(|preview| {
        render::preview_visible_ids(&data, &project, &doc.key, preview).contains(part)
    }) {
        return;
    }
    if let Some(index) = doc.previews.iter().position(|preview| {
        render::preview_visible_ids(&data, &project, &doc.key, preview).contains(part)
    }) {
        doc.preview = index;
        doc.render_key = None;
        ui[doc.preview_combo].select(Some(index));
    }
}

pub(crate) fn select_part(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, part: Option<String>) {
    let Some(document) = doc_mut(app, key) else {
        return;
    };
    let mut reveal = None;
    if let Some(doc) = document.gui.as_mut() {
        match part {
            Some(id) => {
                doc.selected = vec![id.clone()];
                reveal = Some(id.clone());
                doc.primary = Some(id);
            }
            None => {
                doc.selected.clear();
                doc.primary = None;
            }
        }
    }
    if let Some(part) = reveal {
        ensure_part_preview(app, ui, key, &part);
    }
    refresh_current(app, ui, key);
}

fn refresh_current(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let source = app.bitmaps.clone();
    if let Some(document) = doc_mut(app, key)
        && let Some(doc) = document.gui.as_mut()
    {
        refresh_screen(ui, doc, &project, source.as_ref());
    }
}

fn unique_element_id(screen: &Screen, base: &str) -> String {
    let mut base = base.to_ascii_lowercase();
    base = base
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    while base.starts_with('-') {
        base.remove(0);
    }
    while base.ends_with('-') {
        base.pop();
    }
    if base.is_empty() {
        base = "part".to_owned();
    }
    if element_index(screen, &base).is_none() {
        return base;
    }
    let mut index = 2;
    loop {
        let candidate = format!("{base}-{index}");
        if element_index(screen, &candidate).is_none() {
            return candidate;
        }
        index += 1;
    }
}

fn open_part_dialog(app: &mut App, ui: &mut Ui<Msg>, doc: DocKey, default_name: &str) {
    let width = 420;
    let height = 150;
    let name = default_name.to_owned();
    let mut form = ui
        .form()
        .caption("Save Selection as Part")
        .client_size(width, height)
        .border(bevel::BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(|result| Msg::Gui(GuiMsg::PartDialogClosed(result)));
    form.add(bevel::Label::new("Part &name:").bounds(12, 16, 90, 14));
    let edit = form.add(
        bevel::Edit::new(&name)
            .accessible_name("Part name")
            .max_length(64)
            .bounds(12, 34, width - 24, 21)
            .on_change(|text| {
                Msg::Gui(GuiMsg::PartNameDialog(crate::msg::PartDialogMsg::Name(
                    text,
                )))
            }),
    );
    let validation = form.add(
        bevel::Label::new("")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::ErrorText)
            .bounds(12, 66, width - 24, 16),
    );
    let ok = form.add(
        bevel::Button::new("Save Part")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 82 - 8 - 76, height - 35, 82, 23),
    );
    form.add(
        bevel::Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 76, height - 35, 76, 23),
    );
    let form_id = form.id();
    ui.focus(edit);
    ui[edit].select_all();
    app.gui_part_dialog = Some(create::GuiPartDialog {
        form: form_id,
        doc,
        name,
        validation,
        ok,
    });
}

/// One designer tool action from the toolbar, menus or shortcuts.
pub(crate) fn tool_action(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, action: GuiToolAction) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let data = open.project.gui_data();
    let builtin_data = builtin_for(&open.project);
    let Some(screen_key) = doc_screen_key(key).map(str::to_owned) else {
        return;
    };
    let Some(screen) = data.screens.get(&screen_key).cloned() else {
        return;
    };
    let selected_ids = doc_mut(app, key)
        .and_then(|document| document.gui.as_ref())
        .map(|doc| doc.selected.clone())
        .unwrap_or_default();
    match action {
        GuiToolAction::AlignLeft
        | GuiToolAction::AlignCenter
        | GuiToolAction::AlignRight
        | GuiToolAction::AlignTop
        | GuiToolAction::AlignMiddle
        | GuiToolAction::AlignBottom
        | GuiToolAction::SameWidth
        | GuiToolAction::SameHeight
        | GuiToolAction::SameSize
        | GuiToolAction::SpaceAcross
        | GuiToolAction::SpaceDown => {
            if selected_ids.len() < 2 {
                status::set_message(ui, app.status, "Select two or more parts to align");
                return;
            }
            let (export_changes, origin_x, origin_y) = doc_mut(app, key)
                .and_then(|document| document.gui.as_ref())
                .map(|doc| {
                    let op = match action {
                        GuiToolAction::AlignLeft => bevel::DesignAlignment::Left,
                        GuiToolAction::AlignCenter => bevel::DesignAlignment::Center,
                        GuiToolAction::AlignRight => bevel::DesignAlignment::Right,
                        GuiToolAction::AlignTop => bevel::DesignAlignment::Top,
                        GuiToolAction::AlignMiddle => bevel::DesignAlignment::Middle,
                        GuiToolAction::AlignBottom => bevel::DesignAlignment::Bottom,
                        GuiToolAction::SameWidth => bevel::DesignAlignment::SameWidth,
                        GuiToolAction::SameHeight => bevel::DesignAlignment::SameHeight,
                        GuiToolAction::SameSize => bevel::DesignAlignment::SameSize,
                        GuiToolAction::SpaceAcross => bevel::DesignAlignment::SpaceHorizontally,
                        GuiToolAction::SpaceDown => bevel::DesignAlignment::SpaceVertically,
                        _ => unreachable!(),
                    };
                    (
                        ui[doc.surface].align_selection(op),
                        doc.surface_origin_x,
                        doc.surface_origin_y,
                    )
                })
                .unwrap_or_default();
            let mut edits = Vec::new();
            for change in export_changes {
                let Some(index) =
                    element_index(&screen, &element_id_from_design(&screen, change.id))
                else {
                    continue;
                };
                let element = &screen.elements[index];
                let (px, py) = parent_origin(&screen, element);
                let after = change.after;
                let rect = [
                    after.x - origin_x - px,
                    after.y - origin_y - py,
                    after.width,
                    after.height,
                ];
                if rect != element.rect {
                    edits.push(GuiEdit::ChangeField {
                        screen: screen_key.clone(),
                        element: element.id.clone(),
                        value: ElementField::Rect(rect),
                    });
                }
            }
            if edits.is_empty() {
                return;
            }
            let label = match action {
                GuiToolAction::AlignLeft => "Align Left",
                GuiToolAction::AlignCenter => "Align Center",
                GuiToolAction::AlignRight => "Align Right",
                GuiToolAction::AlignTop => "Align Top",
                GuiToolAction::AlignMiddle => "Align Middle",
                GuiToolAction::AlignBottom => "Align Bottom",
                GuiToolAction::SameWidth => "Make Same Width",
                GuiToolAction::SameHeight => "Make Same Height",
                GuiToolAction::SameSize => "Make Same Size",
                GuiToolAction::SpaceAcross => "Space Evenly Across",
                GuiToolAction::SpaceDown => "Space Evenly Down",
                _ => "Align",
            };
            if let Err(error) = apply_gui_edits(app, ui, key, label, edits, Vec::new(), true) {
                status::set_message(ui, app.status, error);
            }
        }
        GuiToolAction::BringFront | GuiToolAction::SendBack => {
            if selected_ids.is_empty() {
                return;
            }
            let mut order: Vec<String> = screen.elements.iter().map(|e| e.id.clone()).collect();
            let selected_set: BTreeSet<String> = selected_ids.iter().cloned().collect();
            if action == GuiToolAction::BringFront {
                let front: Vec<String> = order
                    .iter()
                    .filter(|id| selected_set.contains(*id))
                    .cloned()
                    .collect();
                order.retain(|id| !selected_set.contains(id));
                order.extend(front);
            } else {
                let back: Vec<String> = order
                    .iter()
                    .filter(|id| selected_set.contains(*id))
                    .cloned()
                    .collect();
                order.retain(|id| !selected_set.contains(id));
                let mut new_order = back;
                new_order.extend(order);
                order = new_order;
            }
            // Simpler: reorder via sorted ReorderElement sequence that yields `order`.
            // Apply each target position from front to back.
            let mut edits = Vec::new();
            let mut working: Vec<String> = screen.elements.iter().map(|e| e.id.clone()).collect();
            for (target_index, id) in order.iter().enumerate() {
                let current = working
                    .iter()
                    .position(|candidate| candidate == id)
                    .unwrap_or(0);
                if current != target_index {
                    edits.push(GuiEdit::ReorderElement {
                        screen: screen_key.clone(),
                        element: id.clone(),
                        to_index: target_index,
                    });
                    let item = working.remove(current);
                    working.insert(target_index, item);
                }
            }
            let label = if action == GuiToolAction::BringFront {
                "Bring to Front"
            } else {
                "Send to Back"
            };
            if let Err(error) = apply_gui_edits(app, ui, key, label, edits, Vec::new(), true) {
                status::set_message(ui, app.status, error);
            }
        }
        GuiToolAction::Cut | GuiToolAction::Copy | GuiToolAction::Delete => {
            if selected_ids.is_empty() {
                return;
            }
            if action == GuiToolAction::Copy || action == GuiToolAction::Cut {
                let copied: Vec<Element> = screen
                    .elements
                    .iter()
                    .filter(|element| selected_ids.contains(&element.id))
                    .cloned()
                    .collect();
                app.gui_clipboard = Some((screen_key.clone(), copied));
                if action == GuiToolAction::Copy {
                    status::set_message(
                        ui,
                        app.status,
                        format!("Copied {} part(s)", selected_ids.len()),
                    );
                    return;
                }
            }
            let edits: Vec<GuiEdit> = selected_ids
                .iter()
                .map(|id| GuiEdit::DeleteElement {
                    screen: screen_key.clone(),
                    element: id.clone(),
                })
                .collect();
            if let Some(document) = doc_mut(app, key)
                && let Some(doc) = document.gui.as_mut()
            {
                doc.selected.clear();
                doc.primary = None;
            }
            let label = if action == GuiToolAction::Cut {
                "Cut Part"
            } else {
                "Delete Part"
            };
            if let Err(error) = apply_gui_edits(app, ui, key, label, edits, Vec::new(), true) {
                status::set_message(ui, app.status, error);
            }
        }
        GuiToolAction::Paste => {
            let Some((_, clipboard)) = app.gui_clipboard.clone() else {
                status::set_message(ui, app.status, "There is no part to paste");
                return;
            };
            if clipboard.is_empty() {
                return;
            }
            let mut working_id = screen.clone();
            let mut edits = Vec::new();
            let mut new_selection = Vec::new();
            for source_element in clipboard {
                let new_id = unique_element_id(&working_id, &source_element.id);
                let mut copy = source_element.clone();
                copy.id = new_id.clone();
                if let Some(parent) = &copy.parent
                    && element_index(&working_id, parent).is_none()
                {
                    copy.parent = None;
                }
                copy.rect[0] += 8;
                copy.rect[1] += 8;
                if let Some(hit) = &mut copy.hit {
                    hit[0] += 8;
                    hit[1] += 8;
                }
                if let Some(hit) = &mut copy.hover_hit {
                    hit[0] += 8;
                    hit[1] += 8;
                }
                working_id.elements.push(copy.clone());
                edits.push(GuiEdit::AddElement {
                    screen: screen_key.clone(),
                    index: working_id.elements.len().saturating_sub(1),
                    element: copy,
                });
                new_selection.push(new_id);
            }
            if let Some(document) = doc_mut(app, key)
                && let Some(doc) = document.gui.as_mut()
            {
                doc.selected = new_selection.clone();
                doc.primary = new_selection.last().cloned();
            }
            if let Err(error) = apply_gui_edits(app, ui, key, "Paste Part", edits, Vec::new(), true)
            {
                status::set_message(ui, app.status, error);
            }
        }
        GuiToolAction::Duplicate => {
            let Some(primary) = selected_ids.last().cloned() else {
                return;
            };
            let Some(original) = screen.elements.iter().find(|e| e.id == primary).cloned() else {
                return;
            };
            let mut working = screen.clone();
            let new_id = unique_element_id(&working, &original.id);
            working.elements.push(original.clone());
            let mut copy = original.clone();
            copy.id = new_id.clone();
            copy.rect[0] += 8;
            copy.rect[1] += 8;
            let index = working.elements.len().saturating_sub(1);
            let mut edits = vec![GuiEdit::AddElement {
                screen: screen_key.clone(),
                index,
                element: copy,
            }];
            let inserted = index;
            // Position the copy by a small offset through a field change.
            edits.push(GuiEdit::ChangeField {
                screen: screen_key.clone(),
                element: new_id.clone(),
                value: ElementField::Rect([
                    original.rect[0] + 8,
                    original.rect[1] + 8,
                    original.rect[2],
                    original.rect[3],
                ]),
            });
            let _ = inserted;
            if let Some(document) = doc_mut(app, key)
                && let Some(doc) = document.gui.as_mut()
            {
                doc.selected = vec![new_id.clone()];
                doc.primary = Some(new_id);
            }
            if let Err(error) =
                apply_gui_edits(app, ui, key, "Duplicate Part", edits, Vec::new(), true)
            {
                status::set_message(ui, app.status, error);
            }
        }
        GuiToolAction::SaveSelectionAsPart => {
            if selected_ids.is_empty() {
                status::set_message(ui, app.status, "Select one or more parts first");
                return;
            }
            let default_name = screen
                .elements
                .iter()
                .find(|element| selected_ids.contains(&element.id))
                .map(|element| {
                    if element.name.trim().is_empty() {
                        crate::display::humanize_slug(&element.id)
                    } else {
                        element.name.clone()
                    }
                })
                .unwrap_or_else(|| "New Part".to_owned());
            open_part_dialog(app, ui, key.clone(), &default_name);
        }
        GuiToolAction::ResetPart => {
            let Some(primary) = selected_ids.last().cloned().or_else(|| {
                doc_mut(app, key)
                    .and_then(|document| document.gui.as_ref())
                    .and_then(|doc| doc.primary.clone())
            }) else {
                status::set_message(ui, app.status, "Select a part to reset");
                return;
            };
            if properties::default_element(builtin_data, &screen_key, &primary).is_none() {
                status::set_message(ui, app.status, "This part has no client default");
                return;
            }
            let edit = GuiEdit::ResetElement {
                screen: screen_key.clone(),
                element: primary,
            };
            if let Err(error) =
                apply_gui_edits(app, ui, key, "Reset Part", vec![edit], Vec::new(), false)
            {
                status::set_message(ui, app.status, error);
            }
        }
        GuiToolAction::ResetScreen => {
            if !builtin_data.screens.contains_key(&screen_key) {
                status::set_message(
                    ui,
                    app.status,
                    "This screen is not built in, so it has no client default",
                );
                return;
            }
            let relative = format!("screens/{screen_key}.toml");
            let Some(before) = app
                .open
                .as_ref()
                .and_then(|open| open.project.gui.file_toml(&relative))
            else {
                status::set_message(
                    ui,
                    app.status,
                    "This screen already matches the client default",
                );
                return;
            };
            let applied = app
                .edit_project(|project, _refs| {
                    project.remove_gui_file(&relative);
                    project.recompute_dirty();
                })
                .is_some();
            if !applied {
                return;
            }
            let entry = GuiHistoryEntry {
                id: 0,
                label: "Reset Screen".to_owned(),
                files: vec![GuiFileChange {
                    relative,
                    before: Some(before),
                    after: None,
                }],
                client_files: Vec::new(),
            };
            if let Some(document) = doc_mut(app, key) {
                document.gui_history.push(entry);
                document.dirty = !document.gui_history.is_clean_at(document.gui_save_point);
                let dirty = document.dirty;
                ui.set_panel_dirty(document.panel, dirty);
            }
            refresh_after_gui_change(app, ui, key);
            status::set_message(ui, app.status, "Reset Screen to the client default");
        }
    }
}

pub(crate) fn palette_drag_threshold() -> i32 {
    4
}

fn element_id_from_design(screen: &Screen, id: DesignId) -> String {
    screen
        .elements
        .get(id.get().saturating_sub(1) as usize)
        .map(|element| element.id.clone())
        .unwrap_or_default()
}

pub(crate) fn handle_design_event(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    event: DesignEvent,
) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let data = open.project.gui_data();
    let Some(screen_key) = doc_screen_key(key).map(str::to_owned) else {
        return;
    };
    let Some(screen) = data.screens.get(&screen_key).cloned() else {
        return;
    };
    match event {
        DesignEvent::Select(ids) => {
            let selected: Vec<String> = ids
                .iter()
                .filter_map(|id| element_id_from_design(&screen, *id).into())
                .filter(|id: &String| !id.is_empty())
                .collect();
            let primary = selected.last().cloned();
            if let Some(document) = doc_mut(app, key)
                && let Some(doc) = document.gui.as_mut()
            {
                doc.selected = selected;
                doc.primary = primary.clone();
            }
            if let Some(part) = &primary {
                ensure_part_preview(app, ui, key, part);
            }
            refresh_current(app, ui, key);
        }
        DesignEvent::Move(ref changes) | DesignEvent::Resize(ref changes) => {
            let moving = matches!(&event, DesignEvent::Move(_));
            // Dragging a window background moves the screen's own place.
            if moving
                && changes.len() == 1
                && let Some(change) = changes.first()
            {
                let id = element_id_from_design(&screen, change.id);
                if let Some(element) = screen.elements.iter().find(|e| e.id == id)
                    && element.parent.is_none()
                    && (element.drag == Some(gui::DragKind::Window)
                        || (element.id == "background"
                            && matches!(
                                screen.kind,
                                gui::ScreenKind::Window
                                    | gui::ScreenKind::Box
                                    | gui::ScreenKind::Popup
                            )))
                {
                    let dx = change.after.x - change.before.x;
                    let dy = change.after.y - change.before.y;
                    if dx != 0 || dy != 0 {
                        let rect = [
                            screen.rect[0] + dx,
                            screen.rect[1] + dy,
                            screen.rect[2],
                            screen.rect[3],
                        ];
                        if let Err(error) = apply_screen_edit(
                            app,
                            ui,
                            key,
                            &screen_key,
                            "Move Screen",
                            properties::ScreenEdit::Rect(rect),
                            true,
                        ) {
                            status::set_message(ui, app.status, error);
                        }
                    }
                    return;
                }
            }
            // Compute each changed element's new absolute rectangle and convert it
            // to parent-relative coordinates using the new parent absolute origin
            // (parents move before children in the change list).
            let mut new_abs: std::collections::BTreeMap<String, Rect> =
                std::collections::BTreeMap::new();
            for change in changes.iter() {
                let id = element_id_from_design(&screen, change.id);
                if id.is_empty() {
                    continue;
                }
                new_abs.insert(
                    id,
                    [
                        change.after.x,
                        change.after.y,
                        change.after.width,
                        change.after.height,
                    ],
                );
            }
            let (origin_x, origin_y) = app
                .documents
                .iter()
                .find(|document| &document.key == key)
                .and_then(|document| document.gui.as_ref())
                .map(|doc| (doc.surface_origin_x, doc.surface_origin_y))
                .unwrap_or((0, 0));
            let mut edits = Vec::new();
            for change in changes.iter() {
                let id = element_id_from_design(&screen, change.id);
                let Some(element) = screen.elements.iter().find(|e| e.id == id) else {
                    continue;
                };
                let mut parent_abs = (origin_x, origin_y);
                let mut cursor = element.parent.as_deref();
                let mut guard = 0;
                while let Some(parent_id) = cursor {
                    guard += 1;
                    if guard > 64 {
                        break;
                    }
                    let Some(parent) = screen.elements.iter().find(|e| e.id == parent_id) else {
                        break;
                    };
                    if let Some(abs) = new_abs.get(parent_id) {
                        parent_abs = (parent_abs.0 + abs[0], parent_abs.1 + abs[1]);
                    } else {
                        parent_abs = (parent_abs.0 + parent.rect[0], parent_abs.1 + parent.rect[1]);
                    }
                    cursor = parent.parent.as_deref();
                }
                let after = change.after;
                let rect = [
                    after.x - parent_abs.0,
                    after.y - parent_abs.1,
                    after.width.max(1),
                    after.height.max(1),
                ];
                if rect != element.rect {
                    edits.push(GuiEdit::ChangeField {
                        screen: screen_key.clone(),
                        element: id,
                        value: ElementField::Rect(rect),
                    });
                }
            }
            if edits.is_empty() {
                return;
            }
            let label = if moving { "Move Part" } else { "Resize Part" };
            if let Err(error) = apply_gui_edits(app, ui, key, label, edits, Vec::new(), true) {
                status::set_message(ui, app.status, error);
            }
        }
        DesignEvent::Delete(ids) => {
            let edits: Vec<GuiEdit> = ids
                .iter()
                .map(|id| element_id_from_design(&screen, *id))
                .filter(|id| !id.is_empty())
                .map(|element| GuiEdit::DeleteElement {
                    screen: screen_key.clone(),
                    element,
                })
                .collect();
            if edits.is_empty() {
                return;
            }
            if let Some(document) = doc_mut(app, key)
                && let Some(doc) = document.gui.as_mut()
            {
                doc.selected.clear();
                doc.primary = None;
            }
            if let Err(error) =
                apply_gui_edits(app, ui, key, "Delete Part", edits, Vec::new(), true)
            {
                status::set_message(ui, app.status, error);
            }
        }
        DesignEvent::Activate(ids) => {
            if let Some(id) = ids.last().copied() {
                let part = element_id_from_design(&screen, id);
                if !part.is_empty() {
                    open_picture_picker(app, ui, key, part);
                }
            }
        }
        DesignEvent::Zoom(_) => {
            if let Some(document) = doc_mut(app, key)
                && let Some(doc) = document.gui.as_mut()
            {
                doc.zoom_user_set = true;
                update_zoom_label(ui, doc);
            }
        }
        DesignEvent::Create(create) => {
            let item = app
                .documents
                .iter()
                .find(|document| &document.key == key)
                .and_then(|document| document.gui.as_ref())
                .and_then(|doc| doc.palette.current_item().cloned());
            let Some(item) = item else {
                return;
            };
            let (origin_x, origin_y) = app
                .documents
                .iter()
                .find(|document| &document.key == key)
                .and_then(|document| document.gui.as_ref())
                .map(|doc| (doc.surface_origin_x, doc.surface_origin_y))
                .unwrap_or((0, 0));
            let rect = [
                create.rect.x - origin_x,
                create.rect.y - origin_y,
                create.rect.width,
                create.rect.height,
            ];
            palette::place_item(app, ui, key, &item, rect, create.clicked);
        }
        DesignEvent::ContextMenu(point, item) => {
            let _ = point;
            if let Some(id) = item {
                let part = element_id_from_design(&screen, id);
                if let Some(document) = doc_mut(app, key)
                    && let Some(doc) = document.gui.as_mut()
                {
                    doc.selected = vec![part.clone()];
                    doc.primary = Some(part);
                }
                refresh_current(app, ui, key);
            }
            let doc = key.clone();
            let menu = designer_context_menu(&doc);
            let surface_handle = app
                .documents
                .iter()
                .find(|d| &d.key == key)
                .and_then(|d| d.gui.as_ref().map(|doc| doc.surface));
            let position = surface_handle
                .and_then(|surface| ui.widget_rect(surface))
                .map(|rect| Point::new(rect.x + 20, rect.y + 20))
                .unwrap_or(Point::new(100, 100));
            ui.popup_menu(app.form, menu, position);
        }
        _ => {}
    }
}

fn tool_menu_item(
    caption: &str,
    shortcut: Option<bevel::Shortcut>,
    doc: &DocKey,
    action: GuiToolAction,
) -> bevel::MenuItem<Msg> {
    let mut item = bevel::MenuItem::new(caption).on_click(Msg::Gui(GuiMsg::Tool {
        doc: doc.clone(),
        action,
    }));
    if let Some(shortcut) = shortcut {
        item = item.shortcut(shortcut);
    }
    item
}

fn ctrl_shift(c: char) -> bevel::Shortcut {
    bevel::Shortcut::new(
        bevel::Key::Char(c),
        bevel::Modifiers {
            ctrl: true,
            shift: true,
            ..bevel::Modifiers::NONE
        },
    )
}

fn designer_context_menu(doc: &DocKey) -> bevel::Menu<Msg> {
    bevel::Menu::new()
        .item(tool_menu_item(
            "Cu&t",
            Some(bevel::Shortcut::ctrl('x')),
            doc,
            GuiToolAction::Cut,
        ))
        .item(tool_menu_item(
            "&Copy",
            Some(bevel::Shortcut::ctrl('c')),
            doc,
            GuiToolAction::Copy,
        ))
        .item(tool_menu_item(
            "&Paste",
            Some(bevel::Shortcut::ctrl('v')),
            doc,
            GuiToolAction::Paste,
        ))
        .item(tool_menu_item(
            "&Duplicate",
            Some(bevel::Shortcut::ctrl('d')),
            doc,
            GuiToolAction::Duplicate,
        ))
        .item(tool_menu_item(
            "&Delete",
            Some(bevel::Shortcut::key(bevel::Key::Delete)),
            doc,
            GuiToolAction::Delete,
        ))
        .item(tool_menu_item(
            "Save Selection as &Part\u{2026}",
            None,
            doc,
            GuiToolAction::SaveSelectionAsPart,
        ))
        .separator()
        .submenu(
            "&Align",
            bevel::Menu::new()
                .item(tool_menu_item(
                    "Align &Left",
                    Some(ctrl_shift('l')),
                    doc,
                    GuiToolAction::AlignLeft,
                ))
                .item(tool_menu_item(
                    "Align &Center",
                    Some(ctrl_shift('e')),
                    doc,
                    GuiToolAction::AlignCenter,
                ))
                .item(tool_menu_item(
                    "Align &Right",
                    Some(ctrl_shift('r')),
                    doc,
                    GuiToolAction::AlignRight,
                ))
                .separator()
                .item(tool_menu_item(
                    "Align &Top",
                    Some(ctrl_shift('t')),
                    doc,
                    GuiToolAction::AlignTop,
                ))
                .item(tool_menu_item(
                    "Align &Middle",
                    Some(ctrl_shift('m')),
                    doc,
                    GuiToolAction::AlignMiddle,
                ))
                .item(tool_menu_item(
                    "Align &Bottom",
                    Some(ctrl_shift('b')),
                    doc,
                    GuiToolAction::AlignBottom,
                )),
        )
        .submenu(
            "Make &Same Size",
            bevel::Menu::new()
                .item(tool_menu_item(
                    "Same &Width",
                    Some(ctrl_shift('w')),
                    doc,
                    GuiToolAction::SameWidth,
                ))
                .item(tool_menu_item(
                    "Same &Height",
                    Some(ctrl_shift('h')),
                    doc,
                    GuiToolAction::SameHeight,
                ))
                .item(tool_menu_item(
                    "Same &Size",
                    Some(ctrl_shift('s')),
                    doc,
                    GuiToolAction::SameSize,
                )),
        )
        .submenu(
            "S&pace",
            bevel::Menu::new()
                .item(tool_menu_item(
                    "Space &Across",
                    Some(ctrl_shift('a')),
                    doc,
                    GuiToolAction::SpaceAcross,
                ))
                .item(tool_menu_item(
                    "Space &Down",
                    Some(ctrl_shift('v')),
                    doc,
                    GuiToolAction::SpaceDown,
                )),
        )
        .separator()
        .item(tool_menu_item(
            "Bring to &Front",
            Some(ctrl_shift(']')),
            doc,
            GuiToolAction::BringFront,
        ))
        .item(tool_menu_item(
            "Send to &Back",
            Some(ctrl_shift('[')),
            doc,
            GuiToolAction::SendBack,
        ))
        .separator()
        .item(tool_menu_item(
            "&Reset Part to Client Default",
            None,
            doc,
            GuiToolAction::ResetPart,
        ))
        .item(tool_menu_item(
            "Reset Screen to Client &Default",
            None,
            doc,
            GuiToolAction::ResetScreen,
        ))
}

pub(crate) fn open_picture_picker(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, part: String) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let source = app.bitmaps.clone();
    let data = project.gui_data();
    let Some(screen_key) = doc_screen_key(key) else {
        return;
    };
    let current_sprite = data
        .screens
        .get(screen_key)
        .and_then(|screen| screen.elements.iter().find(|element| element.id == part))
        .and_then(|element| element.sprite.clone());
    if let Some(document) = doc_mut(app, key)
        && let Some(doc) = document.gui.as_mut()
    {
        doc.picker_part = Some(part.clone());
    }
    app.gui_picker = picker::show(
        ui,
        app.form,
        &project,
        source.as_ref(),
        key,
        &part,
        current_sprite.as_deref(),
    );
}

pub(crate) fn handle_gui_message(app: &mut App, ui: &mut Ui<Msg>, message: GuiMsg) {
    match message {
        GuiMsg::Resize { doc, width, height } => {
            let Some(document) = doc_mut(app, &doc) else {
                return;
            };
            if let Some(state) = document.gui.as_mut() {
                if state.width == width && state.height == height {
                    return;
                }
                layout_screen(ui, state, width, height);
            } else if let Some(state) = document.gui_theme.as_mut() {
                if state.width == width && state.height == height {
                    return;
                }
                theme::layout_theme_doc(ui, state, width, height);
            }
            refresh_current(app, ui, &doc);
        }
        GuiMsg::Preview { doc, index } => {
            if let Some(document) = doc_mut(app, &doc)
                && let Some(state) = document.gui.as_mut()
            {
                state.preview = index.min(state.previews.len().saturating_sub(1));
                ui[state.preview_combo].select(Some(state.preview));
            }
            refresh_current(app, ui, &doc);
        }
        GuiMsg::ToggleClickAreas { doc, on } => {
            if let Some(document) = doc_mut(app, &doc)
                && let Some(state) = document.gui.as_mut()
            {
                state.show_click_areas = on;
            }
            refresh_current(app, ui, &doc);
        }
        GuiMsg::ToggleGameScreen { doc, on } => {
            app.settings.gui_show_game_screen = on;
            if let Some(document) = doc_mut(app, &doc)
                && let Some(state) = document.gui.as_mut()
            {
                state.show_game_screen = on;
                state.zoom_initialised = false;
                state.zoom_user_set = false;
            }
            app.save_settings(ui);
            refresh_current(app, ui, &doc);
        }
        GuiMsg::SideTab { doc, tab } => {
            if let Some(document) = doc_mut(app, &doc)
                && let Some(state) = document.gui.as_mut()
            {
                state.side_tab = tab.min(1);
                layout_screen(ui, state, state.width, state.height);
            }
            refresh_current(app, ui, &doc);
        }
        GuiMsg::ToggleSide { doc } => {
            let mut collapsed = false;
            if let Some(document) = doc_mut(app, &doc)
                && let Some(state) = document.gui.as_mut()
            {
                state.side_collapsed = !state.side_collapsed;
                collapsed = state.side_collapsed;
                layout_screen(ui, state, state.width, state.height);
            }
            app.settings.gui_side_collapsed = collapsed;
            app.save_settings(ui);
            refresh_current(app, ui, &doc);
        }
        GuiMsg::Zoom { doc, delta } => {
            if let Some(document) = doc_mut(app, &doc)
                && let Some(state) = document.gui.as_mut()
            {
                let current = ui[state.surface].zoom_percent();
                let percent = next_zoom_percent(current, delta);
                ui[state.surface].set_zoom_percent(percent);
                state.zoom_user_set = true;
                center_surface_view(ui, state, state.center_w, state.center_h);
                update_zoom_label(ui, state);
            }
        }
        GuiMsg::Design { doc, event } => handle_design_event(app, ui, &doc, event),
        GuiMsg::PartsMouse { doc, event } => handle_parts_mouse(app, ui, &doc, event),
        GuiMsg::PartsKey { doc, event } => handle_parts_key(app, ui, &doc, event),
        #[cfg(test)]
        GuiMsg::SelectPart { doc, part } => select_part(app, ui, &doc, part),
        GuiMsg::Tool { doc, action } => tool_action(app, ui, &doc, action),
        GuiMsg::ToolActive(action) => {
            if let Some(doc) = app.active_document_key(ui)
                && matches!(doc, DocKey::GuiScreen(_))
            {
                tool_action(app, ui, &doc, action);
            }
        }
        GuiMsg::PropertyChange { doc, id, value } => {
            handle_property_change(app, ui, &doc, id, value);
        }
        GuiMsg::PropertyActivate { doc, id } => {
            handle_property_activate(app, ui, &doc, id);
        }
        GuiMsg::PropertyReset { doc, id } => {
            handle_property_reset(app, ui, &doc, id);
        }
        GuiMsg::ColorPicked { doc, color } => {
            let Some(data) = app.open.as_ref().map(|open| open.project.gui_data()) else {
                return;
            };
            let color_string = properties::color_value(&data, color, None);
            if let Some((_, part, key_id)) = app.gui_color_target.take() {
                apply_property_field(
                    app,
                    ui,
                    &doc,
                    ElementField::Color(Some(color_string)),
                    &part,
                    key_id,
                );
            }
        }
        GuiMsg::ScreenDialog(message) => create::handle_screen_dialog_message(app, ui, message),
        GuiMsg::DeletePromptClosed(result) => {
            create::handle_delete_prompt_closed(app, ui, result);
        }
        GuiMsg::PaletteGroup(_)
        | GuiMsg::PaletteMouse { .. }
        | GuiMsg::PaletteKey { .. }
        | GuiMsg::PaletteActivate(_) => palette::handle_message(app, ui, message),
        GuiMsg::OpenValueChooser { doc, field } => {
            if let Some((part, element)) = current_editable_element(app, &doc) {
                let current = element_value_key(&element, field);
                chooser::open(
                    app,
                    ui,
                    doc,
                    part,
                    chooser::ChooserKind::Value,
                    field,
                    current.as_deref(),
                );
            }
        }
        GuiMsg::OpenActionChooser { doc, field } => {
            if let Some((part, element)) = current_editable_element(app, &doc) {
                let current = match field {
                    1 => element.right_action.clone(),
                    2 => element.double_action.clone(),
                    _ => element.action.clone(),
                };
                chooser::open(
                    app,
                    ui,
                    doc,
                    part,
                    chooser::ChooserKind::Action,
                    field,
                    current.as_deref(),
                );
            }
        }
        GuiMsg::Chooser(_) => chooser::handle_message(app, ui, message),
        GuiMsg::DeleteCurrentSprite => handle_delete_current_sprite(app, ui),
        GuiMsg::PartNameDialog(_) | GuiMsg::PartDialogClosed(_) => {
            handle_part_dialog_message(app, ui, message);
        }
        GuiMsg::PickerFilter(_)
        | GuiMsg::PickerSelect(_)
        | GuiMsg::PickerSheetFile(_)
        | GuiMsg::PickerSheetImage(_)
        | GuiMsg::PickerSheetState(_)
        | GuiMsg::PickerToggleState { .. }
        | GuiMsg::PickerSheetMouse(_)
        | GuiMsg::PickerName(_)
        | GuiMsg::PickerResizeAny(_)
        | GuiMsg::PickerSlice { .. }
        | GuiMsg::PickerAccept { .. }
        | GuiMsg::PickerEditPaint
        | GuiMsg::PickerClosed(_) => picker::handle_message(app, ui, message),
        #[cfg(test)]
        GuiMsg::PickerRect(_) => picker::handle_message(app, ui, message),
        GuiMsg::ThemeResize { doc, width, height } => {
            if let Some(document) = doc_mut(app, &doc)
                && let Some(state) = document.gui_theme.as_mut()
                && (state.width != width || state.height != height)
            {
                theme::layout_theme_doc(ui, state, width, height);
            }
            refresh_current(app, ui, &doc);
        }
        GuiMsg::ThemeSelectColor(index) => {
            if let Some(doc) = app
                .documents
                .iter_mut()
                .find(|d| d.gui_theme.is_some())
                .and_then(|d| d.gui_theme.as_mut())
            {
                doc.selected_color = Some(index);
            }
            if let Some(key) = app.active_document_key(ui) {
                refresh_current(app, ui, &key);
            }
        }
        #[cfg(test)]
        GuiMsg::ThemeColorChange { doc, color, value } => {
            theme::change_color(app, ui, &doc, &color, &value);
        }
        GuiMsg::ThemeSelectStyle(index) => {
            if let Some(doc) = app
                .documents
                .iter_mut()
                .find(|d| d.gui_theme.is_some())
                .and_then(|d| d.gui_theme.as_mut())
            {
                doc.selected_style = Some(index);
            }
            if let Some(key) = app.active_document_key(ui) {
                refresh_current(app, ui, &key);
            }
        }
        GuiMsg::ThemeReset { doc } => theme::reset_theme(app, ui, &doc),
        GuiMsg::ThemePropertyChange { doc, id, value } => {
            theme::property_change(app, ui, &doc, id, value);
        }
        GuiMsg::ThemePropertyActivate { doc, id } => {
            theme::property_activate(app, ui, &doc, id);
        }
        GuiMsg::CompareResize { doc, width, height } => {
            if let Some(document) = doc_mut(app, &doc)
                && let Some(state) = document.gui_compare.as_mut()
                && (state.width != width || state.height != height)
            {
                compare::layout(ui, state, width, height);
            }
            let key = doc.clone();
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            if let Some(project) = project
                && let Some(document) = doc_mut(app, &key)
                && let Some(state) = document.gui_compare.as_mut()
            {
                compare::refresh(ui, state, &project, source.as_ref());
            }
        }
        GuiMsg::CompareActivate(row) => {
            if let Some(doc) = app.active_document_key(ui) {
                compare::activate(app, ui, &doc, row);
            }
        }
        GuiMsg::TryIt(message) => try_it::handle_message(app, ui, message),
        GuiMsg::Messages(message) => messages_doc::handle_message(app, ui, message),
        GuiMsg::ThemeUsageActivate(row) => {
            if let Some(doc) = app.active_document_key(ui) {
                theme::activate_usage(app, ui, &doc, row);
            }
        }
        GuiMsg::StringPickerFilter(_)
        | GuiMsg::StringPickerSelect(_)
        | GuiMsg::StringPickerAccept
        | GuiMsg::StringPickerClosed => string_picker::handle_message(app, ui, message),
        GuiMsg::ThemeColorPicked { doc, color, picked } => {
            let hex = format!("#{:02x}{:02x}{:02x}", picked.r, picked.g, picked.b);
            if let Some(style) = color.strip_prefix("style:") {
                theme::change_style(app, ui, &doc, style, 2, &hex);
            } else {
                theme::change_color(app, ui, &doc, &color, &hex);
            }
        }
    }
}

fn apply_screen_edit(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    screen_key: &str,
    label: &str,
    edit: properties::ScreenEdit,
    moved_info: bool,
) -> Result<bool, String> {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return Err("No project open".to_owned());
    };
    let builtin = builtin_for(&project).clone();
    let relative = format!("screens/{screen_key}.toml");
    let mut changes = Vec::new();
    app.edit_project(|project, _refs| -> Result<(), String> {
        let before = project.gui.file_toml(&relative);
        let mut data = project.gui_data();
        let Some(screen) = data.screens.get_mut(screen_key) else {
            return Err("The screen no longer exists".to_owned());
        };
        match edit {
            properties::ScreenEdit::Rect(rect) => {
                let old = screen.rect;
                screen.rect = rect;
                if rect[2] != old[2] || rect[3] != old[3] {
                    let any_size_background = screen
                        .elements
                        .iter()
                        .find(|element| element.id == "background")
                        .and_then(|element| element.sprite.as_deref())
                        .and_then(|sprite| data.sprites.get(sprite))
                        .is_some_and(|sprite| sprite.slices.is_some());
                    if any_size_background
                        && let Some(background) = screen
                            .elements
                            .iter_mut()
                            .find(|element| element.id == "background")
                    {
                        background.rect = [0, 0, rect[2], rect[3]];
                    }
                }
            }
            properties::ScreenEdit::Pages(pages) => screen.pages = pages,
            properties::ScreenEdit::Layer(layer) => screen.layer = layer,
            properties::ScreenEdit::Draggable(area) => screen.draggable = area,
        }
        let after = if builtin
            .screens
            .get(screen_key)
            .is_some_and(|default| default == screen)
        {
            None
        } else {
            Some(gui::write::write_screen(screen))
        };
        if before == after {
            return Ok(());
        }
        if let Some(text) = &after {
            project
                .set_gui_file(&relative, text)
                .map_err(|error| error.to_string())?;
        } else {
            project.remove_gui_file(&relative);
        }
        changes.push(GuiFileChange {
            relative,
            before,
            after,
        });
        Ok(())
    })
    .ok_or_else(|| "No project open".to_owned())??;
    if changes.is_empty() {
        return Ok(false);
    }
    // Record the change in this document's GUI history and refresh.
    if let Some(document) = doc_mut(app, key) {
        document.gui_history.push(GuiHistoryEntry {
            id: 0,
            label: label.to_owned(),
            files: changes,
            client_files: Vec::new(),
        });
        document.dirty = !document.gui_history.is_clean_at(document.gui_save_point);
        let dirty = document.dirty;
        ui.set_panel_dirty(document.panel, dirty);
    }
    if moved_info {
        mark_info_once(
            app,
            key,
            "Layout changes are saved for clients that read the exported interface. The original client keeps its built-in layout.",
        );
    }
    refresh_after_gui_change(app, ui, key);
    Ok(true)
}

fn handle_property_change(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    id: PropertyId,
    value: PropValue,
) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let data = open.project.gui_data();
    let Some(screen_key) = doc_screen_key(key).map(str::to_owned) else {
        return;
    };
    let Some(screen) = data.screens.get(&screen_key) else {
        return;
    };
    let part = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_ref())
        .and_then(|doc| doc.primary.clone().or_else(|| doc.selected.last().cloned()));
    let Some(part) = part else {
        if let Some(edit) = properties::screen_property_edit(id.get(), value, &data, screen) {
            let moved = matches!(edit, properties::ScreenEdit::Rect(_));
            if let Err(error) = apply_screen_edit(
                app,
                ui,
                key,
                &screen_key,
                "Change Screen Property",
                edit,
                moved,
            ) {
                status::set_message(ui, app.status, error);
            }
        }
        return;
    };
    let Some(element) = screen.elements.iter().find(|element| element.id == part) else {
        return;
    };
    // Color rows are edited through PropertyGrid's color value.
    if let Some(color) = value.as_color() {
        let string = properties::color_value(&data, color, None);
        apply_property_field(app, ui, key, ElementField::Color(Some(string)), &part, id);
        return;
    }
    // Text and status-bar words edit the client string table or message
    // words in place when they are backed by one; ordinary templates edit
    // their screen field directly.
    if let Some(kind) = properties::text_field_kind(id) {
        let new_words = value.as_text().unwrap_or_default().to_owned();
        match kind {
            "text" => {
                let template = element.text.clone().unwrap_or_default();
                if let Some(text_key) = content::text_key_of_template(&template) {
                    if let Err(error) =
                        content::edit_string_words(app, ui, key, &text_key, &new_words, "Edit Text")
                    {
                        status::set_message(ui, app.status, error);
                    }
                    return;
                }
            }
            "caption" => {
                let template = element.caption.clone().unwrap_or_default();
                if let Some(text_key) = content::text_key_of_template(&template) {
                    if let Err(error) = content::edit_string_words(
                        app,
                        ui,
                        key,
                        &text_key,
                        &new_words,
                        "Edit Caption",
                    ) {
                        status::set_message(ui, app.status, error);
                    }
                    return;
                }
            }
            "hint" => {
                if let Some(message_key) = element.hint.clone() {
                    if let Err(error) = content::edit_message_words(
                        app,
                        ui,
                        key,
                        &message_key,
                        &new_words,
                        "Edit Message Words",
                    ) {
                        status::set_message(ui, app.status, error);
                    }
                    return;
                }
            }
            _ => {}
        }
    }
    let Some(field) = properties::property_edit(id.get(), value, &data, screen, element) else {
        return;
    };
    apply_property_field(app, ui, key, field, &part, id);
}

fn apply_property_field(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    field: ElementField,
    part: &str,
    _id: PropertyId,
) {
    let Some(screen_key) = doc_screen_key(key).map(str::to_owned) else {
        return;
    };
    let edit = GuiEdit::ChangeField {
        screen: screen_key,
        element: part.to_owned(),
        value: field,
    };
    let moved = matches!(
        edit,
        GuiEdit::ChangeField {
            value: ElementField::Rect(_),
            ..
        }
    );
    if let Err(error) = apply_gui_edits(
        app,
        ui,
        key,
        "Change Property",
        vec![edit],
        Vec::new(),
        moved,
    ) {
        status::set_message(ui, app.status, error);
    }
}

fn current_editable_element(app: &App, key: &DocKey) -> Option<(String, Element)> {
    let screen_key = doc_screen_key(key)?.to_owned();
    let part = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_ref())
        .and_then(|doc| doc.primary.clone().or_else(|| doc.selected.last().cloned()))?;
    let open = app.open.as_ref()?;
    let data = open.project.gui_data();
    let element = data
        .screens
        .get(&screen_key)?
        .elements
        .iter()
        .find(|element| element.id == part)?
        .clone();
    Some((part, element))
}

fn element_value_key(element: &Element, _slot: u8) -> Option<String> {
    match element.kind {
        gui::ElementKind::List => element.source.clone(),
        gui::ElementKind::Scrollbar => None,
        _ => element.value.clone(),
    }
}

fn handle_delete_current_sprite(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(picker) = app.gui_picker.as_ref() else {
        return;
    };
    let Some(entry) = picker
        .selected
        .and_then(|row| picker.visible.get(row))
        .and_then(|index| picker.entries.get(*index))
    else {
        return;
    };
    let key = entry.key.clone();
    let history = picker.doc.clone();
    let owner = picker.form;
    create::request_delete_sprite(app, ui, &key, history, owner);
}

fn handle_part_dialog_message(app: &mut App, ui: &mut Ui<Msg>, message: GuiMsg) {
    match message {
        GuiMsg::PartNameDialog(crate::msg::PartDialogMsg::Name(text)) => {
            if let Some(dialog) = app.gui_part_dialog.as_mut() {
                dialog.name = text;
                let empty = dialog.name.trim().is_empty();
                ui[dialog.validation].set_caption(
                    if empty {
                        "Enter a name for the part."
                    } else {
                        ""
                    }
                    .to_owned(),
                );
                ui[dialog.ok].set_enabled(!empty);
            }
        }
        GuiMsg::PartDialogClosed(result) => {
            let Some(dialog) = app.gui_part_dialog.take() else {
                return;
            };
            ui.close(dialog.form);
            if result == ModalResult::Ok {
                let name = dialog.name.trim().to_owned();
                if !name.is_empty() {
                    palette::save_part_from_selection(app, ui, &dialog.doc, &name);
                }
            }
        }
        _ => {}
    }
}

fn handle_property_activate(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, id: PropertyId) {
    let screen_key = doc_screen_key(key).map(str::to_owned).unwrap_or_default();
    let Some(part) = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_ref())
        .and_then(|doc| doc.primary.clone().or_else(|| doc.selected.last().cloned()))
    else {
        return;
    };
    let data = app
        .open
        .as_ref()
        .map(|open| open.project.gui_data())
        .unwrap_or_default();
    let Some(element) = data
        .screens
        .get(&screen_key)
        .and_then(|screen| screen.elements.iter().find(|element| element.id == part))
        .cloned()
    else {
        return;
    };
    if let Some(slot) = properties::choose_action_slot(id) {
        let current = match slot {
            1 => element.right_action.clone(),
            2 => element.double_action.clone(),
            _ => element.action.clone(),
        };
        chooser::open(
            app,
            ui,
            key.clone(),
            part.clone(),
            chooser::ChooserKind::Action,
            slot,
            current.as_deref(),
        );
        return;
    }
    if properties::is_choose_value_property(id) {
        let current = match element.kind {
            gui::ElementKind::List => element.source.clone(),
            gui::ElementKind::Scrollbar => None,
            _ => element.value.clone(),
        };
        chooser::open(
            app,
            ui,
            key.clone(),
            part.clone(),
            chooser::ChooserKind::Value,
            0,
            current.as_deref(),
        );
        return;
    }
    if let Some(field) = properties::pick_string_field(id) {
        content::open_string_picker(app, ui, key, &part, field);
        return;
    }
    if properties::opens_string_table(id) {
        let text_key = match properties::open_string_field(id) {
            Some("caption") => element
                .caption
                .as_deref()
                .and_then(content::text_key_of_template),
            Some("hint") => element
                .hint
                .as_deref()
                .and_then(|hint| content::message_text_key(&data, hint)),
            _ => element
                .text
                .as_deref()
                .and_then(content::text_key_of_template),
        };
        if let Some(text_key) = text_key {
            content::open_text_table(app, ui, &text_key);
        }
        return;
    }
    if properties::is_picture_property(id) {
        open_picture_picker(app, ui, key, part);
        return;
    }
    if properties::is_click_area_property(id) {
        apply_property_field(app, ui, key, ElementField::Hit(None), &part, id);
        return;
    }
    if properties::is_hover_area_property(id) {
        apply_property_field(app, ui, key, ElementField::HoverHit(None), &part, id);
        return;
    }
    if properties::is_color_property(id) {
        let current = element.color.as_deref().unwrap_or("");
        let hex = if let Some(hex) = current.strip_prefix('#') {
            hex.to_owned()
        } else {
            data.theme
                .colors
                .get(current)
                .map(|hex| hex.trim_start_matches('#').to_owned())
                .unwrap_or_default()
        };
        let initial = if hex.len() == 6
            && let (Ok(r), Ok(g), Ok(b)) = (
                u8::from_str_radix(&hex[0..2], 16),
                u8::from_str_radix(&hex[2..4], 16),
                u8::from_str_radix(&hex[4..6], 16),
            ) {
            Color::rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b))
        } else {
            Color::rgb(0)
        };
        app.gui_color_target = Some((key.clone(), part.clone(), id));
        let doc = key.clone();
        ui.color_dialog(app.form, initial, move |picked| {
            Msg::Gui(GuiMsg::ColorPicked {
                doc: doc.clone(),
                color: picked,
            })
        });
    }
}

fn handle_property_reset(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, id: PropertyId) {
    let Some(screen_key) = doc_screen_key(key).map(str::to_owned) else {
        return;
    };
    let part = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_ref())
        .and_then(|doc| doc.primary.clone().or_else(|| doc.selected.last().cloned()));
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(part) = part else {
        if let Some(edit) =
            properties::screen_from_builtin_field(builtin_for(&project), &screen_key, id.get())
        {
            let moved = matches!(edit, properties::ScreenEdit::Rect(_));
            if let Err(error) = apply_screen_edit(
                app,
                ui,
                key,
                &screen_key,
                "Reset Screen Property",
                edit,
                moved,
            ) {
                status::set_message(ui, app.status, error);
            }
        } else {
            status::set_message(ui, app.status, "This property has no client default");
        }
        return;
    };
    if properties::is_hint_property(id) {
        let data = project.gui_data();
        let hint_key = data
            .screens
            .get(&screen_key)
            .and_then(|screen| screen.elements.iter().find(|element| element.id == part))
            .and_then(|element| element.hint.clone());
        if let Some(hint_key) = hint_key
            && let Some(default_message) = builtin_for(&project)
                .messages
                .messages
                .get(&hint_key)
                .cloned()
        {
            match content::reset_message_to_builtin(app, ui, key, &hint_key, &default_message) {
                Ok(true) => return,
                Ok(false) => {}
                Err(error) => {
                    status::set_message(ui, app.status, error);
                    return;
                }
            }
        }
    }
    let Some(field) =
        properties::element_from_builtin_field(builtin_for(&project), &screen_key, &part, id.get())
    else {
        status::set_message(ui, app.status, "This property has no client default");
        return;
    };
    let edit = GuiEdit::ChangeField {
        screen: screen_key,
        element: part,
        value: field,
    };
    if let Err(error) = apply_gui_edits(
        app,
        ui,
        key,
        "Reset Property",
        vec![edit],
        Vec::new(),
        false,
    ) {
        status::set_message(ui, app.status, error);
    }
}

fn handle_parts_mouse(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, event: MouseEvent) {
    if !matches!(event.kind, MouseKind::Down(bevel::MouseButton::Left)) {
        if let MouseKind::Wheel(delta) = event.kind {
            let Some(document) = doc_mut(app, key) else {
                return;
            };
            if let Some(doc) = document.gui.as_ref() {
                let y = (ui[doc.parts_scroll].position().y - delta * ROW_HEIGHT).max(0);
                ui[doc.parts_scroll].scroll_to(Point::new(0, y));
            }
        }
        return;
    }
    let (screen_key, screen) = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        let data = open.project.gui_data();
        let Some(screen_key) = doc_screen_key(key) else {
            return;
        };
        let Some(screen) = data.screens.get(screen_key).cloned() else {
            return;
        };
        (screen_key.to_owned(), screen)
    };
    let _ = screen_key;
    let screen = &screen;
    let (scroll_y, row) = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_ref())
        .map(|doc| {
            let scroll_y = ui[doc.parts_scroll].position().y;
            let row = ((event.position.y + scroll_y) / ROW_HEIGHT) as usize;
            (scroll_y, doc.parts_rows.get(row).cloned())
        })
        .unwrap_or((0, None));
    let _ = scroll_y;
    let Some(row) = row else {
        if event.position.x >= 44 {
            select_part(app, ui, key, None);
        }
        return;
    };
    let element_id = match row {
        GuiPartRow::Heading(_) => {
            if event.position.x >= 44 {
                select_part(app, ui, key, None);
            }
            return;
        }
        GuiPartRow::Part { element, .. } => element,
    };
    let Some(element) = screen.elements.iter().find(|e| e.id == element_id) else {
        return;
    };
    if event.position.x < 22 {
        let part = element.id.clone();
        if let Some(document) = doc_mut(app, key)
            && let Some(doc) = document.gui.as_mut()
            && !doc.hidden_parts.remove(&part)
        {
            doc.hidden_parts.insert(part);
        }
        refresh_current(app, ui, key);
        return;
    }
    if event.position.x < 42 {
        let part = element.id.clone();
        if let Some(document) = doc_mut(app, key)
            && let Some(doc) = document.gui.as_mut()
            && !doc.locked_parts.remove(&part)
        {
            doc.locked_parts.insert(part);
        }
        refresh_current(app, ui, key);
        return;
    }
    let part = element.id.clone();
    let shift = event.modifiers.shift || event.modifiers.command();
    if let Some(document) = doc_mut(app, key)
        && let Some(doc) = document.gui.as_mut()
    {
        if shift {
            if let Some(index) = doc.selected.iter().position(|id| id == &part) {
                doc.selected.remove(index);
            } else {
                doc.selected.push(part.clone());
            }
            doc.primary = doc.selected.last().cloned();
        } else {
            doc.selected = vec![part.clone()];
            doc.primary = Some(part);
        }
    }
    if !shift {
        ensure_part_preview(app, ui, key, &element.id);
    }
    refresh_current(app, ui, key);
}

fn handle_parts_key(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, event: bevel::KeyEvent) {
    if !event.pressed {
        return;
    }
    let (rows, current_row) = {
        let Some(document) = app
            .documents
            .iter()
            .find(|document| &document.key == key)
            .and_then(|document| document.gui.as_ref())
        else {
            return;
        };
        let current = document.primary.as_deref().and_then(|id| {
            document
                .parts_rows
                .iter()
                .position(|row| matches!(row, GuiPartRow::Part { element, .. } if element == id))
        });
        (document.parts_rows.clone(), current)
    };
    let part_indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| matches!(row, GuiPartRow::Part { .. }).then_some(index))
        .collect();
    if part_indices.is_empty() {
        return;
    }
    let current_part_position =
        current_row.and_then(|row| part_indices.iter().position(|i| *i == row));
    match event.key {
        BevelKey::Down | BevelKey::Up | BevelKey::Home | BevelKey::End => {
            let next_pos = match event.key {
                BevelKey::Down => {
                    current_part_position.map_or(0, |pos| (pos + 1).min(part_indices.len() - 1))
                }
                BevelKey::Up => current_part_position
                    .map_or(part_indices.len() - 1, |pos| pos.saturating_sub(1)),
                BevelKey::Home => 0,
                _ => part_indices.len() - 1,
            };
            let next_row = part_indices[next_pos];
            let Some(GuiPartRow::Part { element, .. }) = rows.get(next_row) else {
                return;
            };
            let part = element.clone();
            if let Some(document) = doc_mut(app, key)
                && let Some(doc) = document.gui.as_mut()
            {
                doc.selected = vec![part.clone()];
                doc.primary = Some(part.clone());
            }
            ensure_part_preview(app, ui, key, &part);
            ensure_part_visible(app, ui, key, next_row);
            refresh_current(app, ui, key);
        }
        BevelKey::Space => {
            if let Some(GuiPartRow::Part { element, .. }) =
                current_row.and_then(|row| rows.get(row))
            {
                let part = element.clone();
                if let Some(document) = doc_mut(app, key)
                    && let Some(doc) = document.gui.as_mut()
                    && !doc.hidden_parts.remove(&part)
                {
                    doc.hidden_parts.insert(part);
                }
                refresh_current(app, ui, key);
            }
        }
        BevelKey::Char('l' | 'L') => {
            if let Some(GuiPartRow::Part { element, .. }) =
                current_row.and_then(|row| rows.get(row))
            {
                let part = element.clone();
                if let Some(document) = doc_mut(app, key)
                    && let Some(doc) = document.gui.as_mut()
                    && !doc.locked_parts.remove(&part)
                {
                    doc.locked_parts.insert(part);
                }
                refresh_current(app, ui, key);
            }
        }
        _ => {}
    }
}

fn ensure_part_visible(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, row_index: usize) {
    let Some(document) = doc_mut(app, key) else {
        return;
    };
    let Some(doc) = document.gui.as_ref() else {
        return;
    };
    let row_top = row_index as i32 * ROW_HEIGHT;
    let row_bottom = row_top + ROW_HEIGHT;
    let view_h = doc.parts_view_h.max(1);
    let mut scroll = ui[doc.parts_scroll].position();
    if row_top < scroll.y {
        scroll.y = row_top;
    } else if row_bottom > scroll.y + view_h {
        scroll.y = row_bottom - view_h;
    }
    ui[doc.parts_scroll].scroll_to(Point::new(0, scroll.y.max(0)));
}
