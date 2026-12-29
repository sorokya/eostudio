//! The GUI Editor: screen documents on the shared client renderer, parts list,
//! property inspector, undo history, picture picker and theme document.

pub mod compare;
pub mod picker;
pub mod properties;
pub mod render;
pub mod theme;
pub mod try_it;

use std::collections::BTreeSet;

use bevel::{
    Align, Bevel, Button, Canvas, CheckBox, Color, ColorRole, ComboBox, DesignEvent, DesignId,
    DesignItem, DesignSurface, DockPanel, Drawing, GroupBox, Handle, Image, Key as BevelKey, Label,
    MouseEvent, MouseKind, Panel, Point, PropertyGrid, PropertyId, Rect as BevelRect, ScrollBox,
    Ui, Value as PropValue,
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

const ROW_HEIGHT: i32 = 20;
const PANE_GAP: i32 = 6;
const MIN_ZOOM: i32 = 1;
const MAX_ZOOM: i32 = 8;

#[derive(Debug, Clone, Default)]
pub struct GuiFileChange {
    pub relative: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GuiHistoryEntry {
    pub id: u64,
    pub label: String,
    pub files: Vec<GuiFileChange>,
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
    pub caption: &'static str,
    pub handle: Handle<Button<Msg>>,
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
    pub zoom_out: Handle<Button<Msg>>,
    pub zoom_label: Handle<Label>,
    pub zoom_in: Handle<Button<Msg>>,
    pub info_label: Handle<Label>,
    pub tool_buttons: Vec<GuiToolButton>,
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
    pub info_shown: bool,
    pub info_message: String,
    pub form_w: i32,
    pub form_h: i32,
    pub render_key: Option<(u64, usize)>,
    pub rendered_image: Option<Image>,
    pub picker_part: Option<String>,
}

const TOOL_BUTTONS: [(GuiToolAction, &str, &str); 20] = [
    (GuiToolAction::AlignLeft, "Left", "Align Left"),
    (GuiToolAction::AlignCenter, "Center", "Align Center"),
    (GuiToolAction::AlignRight, "Right", "Align Right"),
    (GuiToolAction::AlignTop, "Top", "Align Top"),
    (GuiToolAction::AlignMiddle, "Middle", "Align Middle"),
    (GuiToolAction::AlignBottom, "Bottom", "Align Bottom"),
    (GuiToolAction::SameWidth, "Same Width", "Make Same Width"),
    (GuiToolAction::SameHeight, "Same Height", "Make Same Height"),
    (GuiToolAction::SameSize, "Same Size", "Make Same Size"),
    (
        GuiToolAction::SpaceAcross,
        "Space Across",
        "Space Evenly Across",
    ),
    (GuiToolAction::SpaceDown, "Space Down", "Space Evenly Down"),
    (GuiToolAction::BringFront, "Bring Front", "Bring to Front"),
    (GuiToolAction::SendBack, "Send Back", "Send to Back"),
    (GuiToolAction::Cut, "Cut", "Cut"),
    (GuiToolAction::Copy, "Copy", "Copy"),
    (GuiToolAction::Paste, "Paste", "Paste"),
    (GuiToolAction::Duplicate, "Duplicate", "Duplicate"),
    (GuiToolAction::Delete, "Delete", "Delete"),
    (
        GuiToolAction::ResetPart,
        "Reset Part",
        "Reset Part to Client Default",
    ),
    (
        GuiToolAction::ResetScreen,
        "Reset Screen",
        "Reset Screen to Client Default",
    ),
];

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
    let preview_label = ui.add(
        root,
        Label::new("Preview:")
            .show_accel_char(false)
            .bounds(8, 6, 52, 15),
    );
    let preview_combo = ui.add(
        root,
        ComboBox::new()
            .accessible_name("Preview state")
            .hint("Choose a page or sample state to preview")
            .bounds(62, 3, 170, 21)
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
        CheckBox::new("Show Click Areas")
            .accessible_name("Show Click Areas")
            .hint("Outline and label every click area over the drawing")
            .bounds(242, 5, 142, 18)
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
    let zoom_out = ui.add(
        root,
        Button::new("-")
            .accessible_name("Zoom Out")
            .hint("Zoom out (Ctrl+-)")
            .bounds(400, 2, 24, 23)
            .on_click(Msg::Gui(GuiMsg::Zoom {
                doc: doc_key.clone(),
                delta: -1,
            })),
    );
    let zoom_label = ui.add(
        root,
        Label::new("100%")
            .show_accel_char(false)
            .bounds(428, 6, 42, 15),
    );
    let zoom_in = ui.add(
        root,
        Button::new("+")
            .accessible_name("Zoom In")
            .hint("Zoom in (Ctrl++)")
            .bounds(474, 2, 24, 23)
            .on_click(Msg::Gui(GuiMsg::Zoom {
                doc: doc_key.clone(),
                delta: 1,
            })),
    );
    let mut tool_buttons = Vec::new();
    for (action, caption, hint) in TOOL_BUTTONS {
        let button = ui.add(
            root,
            Button::new(caption)
                .accessible_name(hint)
                .hint(hint)
                .bounds(8, 30, 54, 23)
                .on_click(Msg::Gui(GuiMsg::Tool {
                    doc: doc_key.clone(),
                    action,
                })),
        );
        tool_buttons.push(GuiToolButton {
            caption,
            handle: button,
        });
    }
    let info_label = ui.add(
        root,
        Label::new("")
            .show_accel_char(false)
            .auto_size(false)
            .word_wrap(true)
            .text_color(ColorRole::GrayText)
            .bounds(8, 58, 500, 16)
            .visible(false),
    );

    let parts_group = ui.add(root, GroupBox::new("Parts").bounds(6, 80, 160, 300));
    let parts_scroll = ui.add(
        parts_group,
        ScrollBox::new()
            .fill_viewport(false)
            .bounds(6, 18, 148, 274),
    );
    let mouse_doc = doc_key.clone();
    let key_doc = doc_key.clone();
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
            }),
    );

    let surface_scroll = ui.add(
        root,
        ScrollBox::new()
            .fill_viewport(true)
            .bounds(172, 80, 360, 300),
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

    let props_group = ui.add(root, GroupBox::new("Properties").bounds(538, 80, 220, 300));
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

    GuiScreenDoc {
        key: screen_key,
        width: 760,
        height: 420,
        preview_label,
        preview_combo,
        show_areas,
        zoom_out,
        zoom_label,
        zoom_in,
        info_label,
        tool_buttons,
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
        info_shown: false,
        info_message: String::new(),
        form_w: 0,
        form_h: 0,
        render_key: None,
        rendered_image: None,
        picker_part: None,
    }
}

fn caption_width(ui: &mut Ui<Msg>, caption: &str) -> i32 {
    ui.text_size(caption, false).width + 16
}

/// Lays out the toolbar and the three panes for the current document size.
pub fn layout_screen(ui: &mut Ui<Msg>, doc: &mut GuiScreenDoc, width: i32, height: i32) {
    let width = width.max(480);
    let height = height.max(320);
    doc.width = width;
    doc.height = height;

    // Row 1: preview, click areas and zoom.
    ui[doc.preview_label].set_bounds(8, 6, 52, 15);
    ui[doc.preview_combo].set_bounds(62, 3, 170, 21);
    ui[doc.show_areas].set_bounds(244, 5, 146, 18);
    let zoom_x = (width - 122).max(396);
    ui[doc.zoom_out].set_bounds(zoom_x, 2, 24, 23);
    ui[doc.zoom_label].set_bounds(zoom_x + 26, 6, 42, 15);
    ui[doc.zoom_in].set_bounds(zoom_x + 70, 2, 24, 23);

    // Toolbar buttons flow across rows.
    let mut x = 8;
    let mut y = 30;
    let available = width - 16;
    for button in &doc.tool_buttons {
        let width_needed = caption_width(ui, button.caption);
        if x > 8 && x + width_needed > available {
            x = 8;
            y += 26;
        }
        ui[button.handle].set_bounds(x, y, width_needed, 23);
        x += width_needed + 4;
    }
    let tools_bottom = y + 26;
    let info_h = 18;
    ui[doc.info_label].set_bounds(8, tools_bottom + 1, available, 16);
    ui[doc.info_label].set_visible(!doc.info_message.is_empty());
    let top = tools_bottom + info_h + 5;

    let content_h = (height - top - 6).max(120);
    let left_w = (width / 4).clamp(220, 230);
    let right_w = ((width * 28) / 100)
        .clamp(235, 340)
        .min((width - left_w - 240 - 2 * PANE_GAP).max(170));
    let center_w = (width - left_w - right_w - 2 * PANE_GAP).max(140);

    ui[doc.parts_group].set_bounds(PANE_GAP, top, left_w, content_h);
    let parts_inner_w = (left_w - 12).max(40);
    let parts_inner_h = (content_h - 24).max(40);
    ui[doc.parts_scroll].set_bounds(6, 18, parts_inner_w, parts_inner_h);
    doc.parts_view_w = parts_inner_w;
    doc.parts_view_h = parts_inner_h;
    doc.center_w = center_w;
    doc.center_h = content_h;

    let center_x = PANE_GAP + left_w + PANE_GAP;
    ui[doc.surface_scroll].set_bounds(center_x, top, center_w, content_h);

    let right_x = center_x + center_w + PANE_GAP;
    ui[doc.props_group].set_bounds(right_x, top, right_w, content_h);
    let props_inner_w = (right_w - 12).max(40);
    let props_inner_h = (content_h - 24).max(40);
    ui[doc.props].set_bounds(6, 18, props_inner_w, props_inner_h);

    if !doc.zoom_initialised && center_w > 40 && content_h > 40 {
        let screen_w = doc.form_w.clamp(1, 640 * 4);
        let screen_h = doc.form_h.clamp(1, 480 * 4);
        let zoom = (center_w / screen_w.max(1))
            .min(content_h / screen_h.max(1))
            .clamp(MIN_ZOOM, 3);
        ui[doc.surface].set_zoom(zoom);
        doc.zoom_initialised = true;
    }
    center_surface_view(ui, doc, center_w, content_h);
    update_zoom_label(ui, doc);
}

fn center_surface_view(ui: &mut Ui<Msg>, doc: &GuiScreenDoc, view_w: i32, view_h: i32) {
    let zoom = ui[doc.surface].zoom_value();
    let width = doc.form_w.max(1);
    let height = doc.form_h.max(1);
    let content_w = width * zoom;
    let content_h = height * zoom;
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
    let zoom = ui[doc.surface].zoom_value();
    ui[doc.zoom_label].set_caption(format!("{}%", zoom * 100));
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

fn label_for_part(screen: &Screen, element: &Element) -> String {
    let base = if element.name.trim().is_empty() {
        crate::display::humanize_slug(&element.id)
    } else {
        element.name.clone()
    };
    let duplicate = screen
        .elements
        .iter()
        .filter(|other| {
            let other_name = if other.name.trim().is_empty() {
                crate::display::humanize_slug(&other.id)
            } else {
                other.name.clone()
            };
            other_name == base
        })
        .count()
        > 1;
    if duplicate {
        format!("{base} ({})", crate::display::humanize_slug(&element.id))
    } else {
        base
    }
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
    let builtin = gui::builtin();
    let Some(screen) = data.screens.get(&doc.key).cloned() else {
        ui[doc.surface].set_items(Vec::new());
        ui[doc.props].set_rows(Vec::new());
        return;
    };
    let form_w = screen.rect[2].max(1);
    let form_h = screen.rect[3].max(1);
    if doc.form_w != form_w || doc.form_h != form_h {
        doc.form_w = form_w;
        doc.form_h = form_h;
        ui[doc.surface].set_form_size(form_w, form_h);
    }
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

    let render_key = (project.revision(), doc.preview);
    if doc.render_key != Some(render_key) || doc.rendered_image.is_none() {
        let image = source.and_then(|source| {
            doc.previews.get(doc.preview).and_then(|preview| {
                render::render_screen(&data, project, source, &doc.key, preview)
            })
        });
        ui[doc.surface].set_background(image.clone());
        doc.rendered_image = image;
        doc.render_key = Some(render_key);
    }

    // Design surface items.
    let mut items = Vec::new();
    for (index, element) in screen.elements.iter().enumerate() {
        let id = design_id(index);
        let abs = absolute_rect(&screen, element);
        let rect = BevelRect::new(abs[0], abs[1], abs[2].max(1), abs[3].max(1));
        let item = if doc.show_click_areas {
            let click = absolute_click_rect(&screen, element);
            DesignItem::area(
                id,
                BevelRect::new(click[0], click[1], click[2].max(1), click[3].max(1)),
                label_for_part(&screen, element),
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
    let rows = screen.elements.len();
    let canvas_h = ((rows.max(1) as i32) * ROW_HEIGHT).max(1);
    let view_w = doc.parts_view_w.max(1);
    let inner_h = (doc.parts_view_h - 4).max(1);
    let vertical_bar = canvas_h > inner_h;
    let canvas_w = (view_w - 4 - i32::from(vertical_bar) * 17).max(20);
    doc.parts_canvas_w = canvas_w;
    ui[doc.parts_canvas].set_bounds(0, 0, canvas_w, canvas_h);
    redraw_parts(ui, doc, &screen, &data);

    // Property inspector.
    let selected = doc
        .primary
        .clone()
        .filter(|id| element_index(&screen, id).is_some())
        .or_else(|| doc.selected.last().cloned());
    let rows = properties::property_rows(
        &data,
        builtin,
        project,
        source,
        &doc.key,
        selected.as_deref(),
    );
    let keep_selection = ui[doc.props]
        .selected()
        .filter(|id| rows.iter().any(|row| row_has_id(row, *id)));
    ui[doc.props].set_rows(rows);
    let default_id = if selected.is_some() {
        PropertyId::new(20)
    } else {
        PropertyId::new(1)
    };
    ui[doc.props].select(keep_selection.unwrap_or(default_id));
    if let Some(id) = selected.as_deref() {
        let name = screen
            .elements
            .iter()
            .find(|element| element.id == id)
            .map(|element| label_for_part(&screen, element))
            .unwrap_or_default();
        ui[doc.props_group].set_caption(format!("Properties - {name}"));
    } else {
        ui[doc.props_group].set_caption("Properties");
    }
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

fn redraw_parts(ui: &mut Ui<Msg>, doc: &GuiScreenDoc, screen: &Screen, data: &GuiData) {
    let scheme = ui.scheme().clone();
    let dark = scheme.is_dark();
    let eye = eostudio::icons::image_for(eostudio::icons::Icon::Eye, dark);
    let eye_hidden = eostudio::icons::image_for(eostudio::icons::Icon::EyeHidden, dark);
    struct PartRow {
        name: String,
        depth: usize,
        hidden: bool,
        locked: bool,
        selected: bool,
        primary: bool,
        kind_color: Color,
    }
    let rows: Vec<PartRow> = screen
        .elements
        .iter()
        .enumerate()
        .map(|(index, element)| PartRow {
            name: label_for_part(screen, element),
            depth: element_depth(screen, index),
            hidden: doc.hidden_parts.contains(&element.id),
            locked: doc.locked_parts.contains(&element.id),
            selected: doc.selected.contains(&element.id),
            primary: doc.primary.as_deref() == Some(element.id.as_str()),
            kind_color: if element.kind == gui::ElementKind::Area {
                scheme.gray_text
            } else {
                scheme.window_text
            },
        })
        .collect();
    let _ = data;
    let width = doc.parts_canvas_w.max(1);
    ui[doc.parts_canvas].draw(move |d: &mut Drawing| {
        let height = (rows.len() as i32 * ROW_HEIGHT).max(1);
        d.fill_rect(BevelRect::new(0, 0, width, height), scheme.window);
        for (index, row) in rows.iter().enumerate() {
            let y = index as i32 * ROW_HEIGHT;
            let row_rect = BevelRect::new(0, y, width, ROW_HEIGHT);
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
            } else if row.hidden {
                scheme.gray_text
            } else {
                row.kind_color
            };
            d.image(
                Point::new(4, y + 2),
                if row.hidden { &eye_hidden } else { &eye },
            );
            // Padlock: a small shackle over a body.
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
            let caption: String = row
                .name
                .chars()
                .take(((width - text_x - 4).max(0) / 6) as usize)
                .collect();
            d.text(Point::new(text_x, y + 3), caption, fg);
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
    doc.previews = render::preview_list(&project.gui_data(), &screen_key);
    doc.preview_names = doc.previews.iter().map(|p| p.name.clone()).collect();
    ui[doc.preview_combo].set_items(doc.preview_names.clone());
    ui[doc.preview_combo].select(Some(0));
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
    let builtin = gui::builtin().clone();
    let Some(open) = app.open.as_ref() else {
        return Err("No project open".to_owned());
    };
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
    let _ = &open;
    let changed = app
        .edit_project(|project, _refs| -> Result<Vec<GuiFileChange>, String> {
            let mut data = project.gui_data();
            for edit in edits {
                apply_edit(&mut data, &builtin, edit).map_err(|error| error.to_string())?;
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
    refresh_after_gui_change(app, ui, key);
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
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let source = app.bitmaps.clone();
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
    let _ = key;
    app.refresh_project_tree_model(ui);
    app.schedule_validation(ui, None, true);
    app.refresh_commands(ui);
    app.sync_caption(ui);
}

pub(crate) fn record_history_and_refresh(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    label: &str,
    files: Vec<GuiFileChange>,
    moved_info: bool,
) {
    if files.is_empty() {
        return;
    }
    if let Some(document) = doc_mut(app, key) {
        document.gui_history.push(GuiHistoryEntry {
            id: 0,
            label: label.to_owned(),
            files,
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
    let applied = app
        .edit_project(|project, _refs| {
            for change in &changes {
                let state = if undo { &change.before } else { &change.after };
                apply_file_state(project, &change.relative, state);
            }
            project.recompute_dirty();
        })
        .is_some();
    if !applied {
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

pub(crate) fn select_part(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, part: Option<String>) {
    let Some(document) = doc_mut(app, key) else {
        return;
    };
    if let Some(doc) = document.gui.as_mut() {
        match part {
            Some(id) => {
                doc.selected = vec![id.clone()];
                doc.primary = Some(id);
            }
            None => {
                doc.selected.clear();
                doc.primary = None;
            }
        }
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

/// One designer tool action from the toolbar, menus or shortcuts.
pub(crate) fn tool_action(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, action: GuiToolAction) {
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
            let export_changes = doc_mut(app, key)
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
                    ui[doc.surface].align_selection(op)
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
                let rect = [after.x - px, after.y - py, after.width, after.height];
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
        GuiToolAction::ResetPart => {
            let Some(primary) = selected_ids.last().cloned().or_else(|| {
                doc_mut(app, key)
                    .and_then(|document| document.gui.as_ref())
                    .and_then(|doc| doc.primary.clone())
            }) else {
                status::set_message(ui, app.status, "Select a part to reset");
                return;
            };
            if properties::default_element(gui::builtin(), &screen_key, &primary).is_none() {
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
            if !gui::builtin().screens.contains_key(&screen_key) {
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
                doc.primary = primary;
            }
            refresh_current(app, ui, key);
        }
        DesignEvent::Move(ref changes) | DesignEvent::Resize(ref changes) => {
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
            let mut edits = Vec::new();
            for change in changes.iter() {
                let id = element_id_from_design(&screen, change.id);
                let Some(element) = screen.elements.iter().find(|e| e.id == id) else {
                    continue;
                };
                let mut parent_abs = (0, 0);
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
            let label = if matches!(&event, DesignEvent::Move(_)) {
                "Move Part"
            } else {
                "Resize Part"
            };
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
                && let Some(doc) = document.gui.as_ref()
            {
                update_zoom_label(ui, doc);
            }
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
            let menu = bevel::Menu::new()
                .item(
                    bevel::MenuItem::new("&Cut").on_click(Msg::Gui(GuiMsg::Tool {
                        doc: doc.clone(),
                        action: GuiToolAction::Cut,
                    })),
                )
                .item(
                    bevel::MenuItem::new("&Copy").on_click(Msg::Gui(GuiMsg::Tool {
                        doc: doc.clone(),
                        action: GuiToolAction::Copy,
                    })),
                )
                .item(
                    bevel::MenuItem::new("&Paste").on_click(Msg::Gui(GuiMsg::Tool {
                        doc: doc.clone(),
                        action: GuiToolAction::Paste,
                    })),
                )
                .item(
                    bevel::MenuItem::new("&Duplicate").on_click(Msg::Gui(GuiMsg::Tool {
                        doc: doc.clone(),
                        action: GuiToolAction::Duplicate,
                    })),
                )
                .separator()
                .item(
                    bevel::MenuItem::new("Bring to &Front").on_click(Msg::Gui(GuiMsg::Tool {
                        doc: doc.clone(),
                        action: GuiToolAction::BringFront,
                    })),
                )
                .item(
                    bevel::MenuItem::new("Send to &Back").on_click(Msg::Gui(GuiMsg::Tool {
                        doc: doc.clone(),
                        action: GuiToolAction::SendBack,
                    })),
                )
                .separator()
                .item(
                    bevel::MenuItem::new("Reset &Part to Client Default").on_click(Msg::Gui(
                        GuiMsg::Tool {
                            doc: doc.clone(),
                            action: GuiToolAction::ResetPart,
                        },
                    )),
                )
                .item(
                    bevel::MenuItem::new("&Delete").on_click(Msg::Gui(GuiMsg::Tool {
                        doc,
                        action: GuiToolAction::Delete,
                    })),
                );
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
        GuiMsg::Zoom { doc, delta } => {
            if let Some(document) = doc_mut(app, &doc)
                && let Some(state) = document.gui.as_mut()
            {
                let zoom = (ui[state.surface].zoom_value() + delta).clamp(MIN_ZOOM, MAX_ZOOM);
                ui[state.surface].set_zoom(zoom);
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
        GuiMsg::PickerFilter(_)
        | GuiMsg::PickerSelect(_)
        | GuiMsg::PickerSheetFile(_)
        | GuiMsg::PickerSheetImage(_)
        | GuiMsg::PickerSheetState(_)
        | GuiMsg::PickerToggleState { .. }
        | GuiMsg::PickerSheetMouse(_)
        | GuiMsg::PickerName(_)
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
    let Some(part) = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_ref())
        .and_then(|doc| doc.primary.clone().or_else(|| doc.selected.last().cloned()))
    else {
        return;
    };
    let Some(screen) = data.screens.get(&screen_key) else {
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
    let Some(part) = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_ref())
        .and_then(|doc| doc.primary.clone().or_else(|| doc.selected.last().cloned()))
    else {
        return;
    };
    let Some(field) =
        properties::element_from_builtin_field(gui::builtin(), &screen_key, &part, id.get())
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
    let scroll_y = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_ref())
        .map(|doc| ui[doc.parts_scroll].position().y)
        .unwrap_or(0);
    let row = ((event.position.y + scroll_y) / ROW_HEIGHT) as usize;
    let Some(element) = screen.elements.get(row) else {
        if event.position.x >= 44 {
            select_part(app, ui, key, None);
        }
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
    let shift = event.modifiers.shift || event.modifiers.ctrl;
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
    refresh_current(app, ui, key);
}

fn handle_parts_key(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, event: bevel::KeyEvent) {
    if !event.pressed {
        return;
    }
    let screen = {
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
        screen
    };
    if screen.elements.is_empty() {
        return;
    }
    let current = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_ref())
        .and_then(|doc| doc.primary.clone())
        .and_then(|id| element_index(&screen, &id));
    match event.key {
        BevelKey::Down | BevelKey::Up | BevelKey::Home | BevelKey::End => {
            let next = match event.key {
                BevelKey::Down => {
                    current.map_or(0, |index| (index + 1).min(screen.elements.len() - 1))
                }
                BevelKey::Up => {
                    current.map_or(screen.elements.len() - 1, |index| index.saturating_sub(1))
                }
                BevelKey::Home => 0,
                _ => screen.elements.len() - 1,
            };
            let part = screen.elements[next].id.clone();
            if let Some(document) = doc_mut(app, key)
                && let Some(doc) = document.gui.as_mut()
            {
                doc.selected = vec![part.clone()];
                doc.primary = Some(part);
            }
            ensure_part_visible(app, ui, key, &screen, next);
            refresh_current(app, ui, key);
        }
        BevelKey::Space => {
            if let Some(element) = current.and_then(|index| screen.elements.get(index)) {
                let part = element.id.clone();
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
            if let Some(element) = current.and_then(|index| screen.elements.get(index)) {
                let part = element.id.clone();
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

fn ensure_part_visible(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    screen: &Screen,
    index: usize,
) {
    let _ = screen;
    let Some(document) = doc_mut(app, key) else {
        return;
    };
    let Some(doc) = document.gui.as_ref() else {
        return;
    };
    let row_top = index as i32 * ROW_HEIGHT;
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
