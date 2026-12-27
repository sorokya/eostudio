//! Graphics paint canvas document (Wave 3).
//!
//! One graphics entry is edited as a small paint program: its resource
//! bitmaps are the layers, the selected layer is drawn on a zoomable canvas
//! with the client's colour key shown as a transparency checkerboard, and
//! every stroke, fill or clear is one project graphics command
//! (`SetGfxBitmap`) on the document's own undo history. The in-game preview
//! beside the canvas uses the existing client-faithful preview helpers.

use std::collections::{BTreeSet, HashMap};

use bevel::{
    Align, Anchors, Bevel, Button, Canvas, Color, ColorRole, DockHost, DockPanel, EdgeStyle, Edit,
    Handle, Image, Label, MouseButton, MouseKind, Panel, Point, Rect, ScrollBox, SpinEdit, Ui,
    Viewport,
};
use eostudio_core::edit::{Command, GfxSnapshot};
use eostudio_core::gfx_lib::{self, GfxEntry, LibraryLayout, SheetKind};
use eostudio_core::gfx_paint::{self, PaintInk, PaintKey, PickedPixel, pixel_at};
use eostudio_core::gfx_sheet::{self, BodyAction, SheetRect};
use eostudio_core::project::{NativeFs, Project};
use eostudio_egf::bitmap::Rgba8Image;
use eostudio_egf::png::encode_png;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{Camera, CharacterAction, Direction, NpcAction};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::display;
use crate::documents::DocKey;
use crate::gfx_doc::GfxDocKind;
use crate::gfx_preview;
use crate::msg::{MenuMsg, Msg, PaintAction, PaintMsg, PaintTool};
use crate::shell::status;

pub const SIDE_WIDTH: i32 = 236;
pub const TOOLBAR_HEIGHT: i32 = 58;
const ZOOM_LEVELS: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];
const LAYER_ROW: i32 = 20;
const MAX_BRUSH: i32 = 8;
const PALETTE_COLS: usize = 14;
const PALETTE_ROWS: usize = 2;
const SWATCH: i32 = 14;
const SWATCH_STEP_X: i32 = 15;
const SWATCH_STEP_Y: i32 = 17;
const PALETTE_X: i32 = 2;
const PALETTE_Y: i32 = 2;
const RECENT_Y: i32 = 36;

/// The paint canvas swatch palette: two rows of fourteen colours from a
/// practical pixel-art range.
pub const PALETTE: [[u8; 3]; 28] = [
    [0x00, 0x00, 0x00],
    [0x80, 0x00, 0x00],
    [0x00, 0x80, 0x00],
    [0x80, 0x80, 0x00],
    [0x00, 0x00, 0x80],
    [0x80, 0x00, 0x80],
    [0x00, 0x80, 0x80],
    [0xc0, 0xc0, 0xc0],
    [0x80, 0x80, 0x80],
    [0xff, 0x00, 0x00],
    [0x00, 0xff, 0x00],
    [0xff, 0xff, 0x00],
    [0x00, 0x00, 0xff],
    [0xff, 0x00, 0xff],
    [0x00, 0xff, 0xff],
    [0xff, 0xff, 0xff],
    [0x40, 0x40, 0x40],
    [0xff, 0x80, 0x00],
    [0x80, 0x40, 0x00],
    [0x80, 0xff, 0x00],
    [0x00, 0xa0, 0x80],
    [0x80, 0x80, 0xff],
    [0xff, 0x80, 0xc0],
    [0xd0, 0xd0, 0xd0],
    [0xf0, 0xe0, 0xb0],
    [0xb0, 0xe0, 0xf0],
    [0xc0, 0xa0, 0xe0],
    [0xf0, 0xf0, 0xf0],
];

/// One editable resource bitmap of the painted entry.
#[derive(Debug, Clone)]
pub struct PaintLayer {
    pub resource: u32,
    pub caption: String,
    pub image: Rgba8Image,
    pub visible: bool,
}

#[derive(Debug)]
enum PaintDrag {
    Stroke {
        layer: usize,
        before: Rgba8Image,
        last: (i32, i32),
        size: u8,
        ink: PaintInk,
    },
    Pan {
        start_scroll: Point,
        start_local: Point,
        delta: Point,
    },
}

/// The toolbar handles of a paint document.
#[derive(Debug)]
pub struct PaintButtons {
    pub tools: Vec<(PaintTool, Handle<Button<Msg>>)>,
    #[allow(dead_code)]
    pub undo: Handle<Button<Msg>>,
    #[allow(dead_code)]
    pub redo: Handle<Button<Msg>>,
    pub zoom_in: Handle<Button<Msg>>,
    pub zoom_out: Handle<Button<Msg>>,
    pub zoom_fit: Handle<Button<Msg>>,
    pub zoom_actual: Handle<Button<Msg>>,
    pub clear: Handle<Button<Msg>>,
}

/// One graphics paint canvas document's state.
#[derive(Debug)]
pub struct GfxPaintDocument {
    pub file: String,
    pub entry_id: u32,
    pub title: String,
    pub layers: Vec<PaintLayer>,
    pub selected: usize,
    pub key: PaintKey,
    key_ready: bool,
    pub tool: PaintTool,
    pub brush_size: u8,
    pub color: [u8; 3],
    pub recent: Vec<[u8; 3]>,
    pub zoom: u32,
    pub hover: Option<(i32, i32)>,
    /// Sheet frame that opened the document: a resource and rectangle to
    /// outline (and scroll to) on the canvas.
    pub focus: Option<(u32, SheetRect)>,
    pending_focus_scroll: bool,
    pending_fit: bool,
    pub view_size: (i32, i32),
    pub canvas_view_size: (i32, i32),
    pub layer_list_width: i32,
    pub buttons: PaintButtons,
    pub brush_spin: Handle<SpinEdit<Msg>>,
    pub info_label: Handle<Label>,
    pub hover_label: Handle<Label>,
    pub canvas: Handle<Canvas<Msg>>,
    pub scroll: Handle<ScrollBox>,
    pub layers_canvas: Handle<Canvas<Msg>>,
    pub layers_scroll: Handle<ScrollBox>,
    pub layers_label: Handle<Label>,
    pub composite_label: Handle<Label>,
    pub composite_canvas: Handle<Canvas<Msg>>,
    pub colour_label: Handle<Label>,
    pub palette_canvas: Handle<Canvas<Msg>>,
    pub current_swatch: Handle<Canvas<Msg>>,
    pub hex_edit: Handle<Edit<Msg>>,
    pub more_button: Handle<Button<Msg>>,
    pub preview: Handle<Viewport<Msg, SceneViewport>>,
    canvas_host: Handle<Panel>,
    side_panel: Handle<Panel>,
    display_cache: Option<Image>,
    composite_cache: Option<Image>,
    composite_dirty: bool,
    checker_cache: Option<(u32, u32, u32, Image)>,
    iso_ground: Option<eostudio_render::BitmapRef>,
    drag: Option<PaintDrag>,
}

/// The resource bitmaps making up an entry that can be painted.
pub fn entry_resources(project: &Project, file: &str, entry_id: u32) -> Vec<u32> {
    let ids = project.gfx_ids(file);
    let layout = gfx_lib::library_info(file).map(|info| info.layout);
    if layout == Some(LibraryLayout::CharacterBodies) {
        if entry_id < gfx_lib::BODY_SKIN_COUNT {
            return gfx_lib::BODY_SHEETS
                .iter()
                .copied()
                .filter(|resource| ids.contains(resource))
                .collect();
        }
        return if ids.contains(&entry_id) {
            vec![entry_id]
        } else {
            Vec::new()
        };
    }
    let mut resources: Vec<u32> = ids
        .into_iter()
        .filter(|resource| gfx_lib::entry_id_for_resource(file, *resource) == Some(entry_id))
        .collect();
    resources.sort_unstable();
    resources
}

fn body_action_for_resource(resource: u32) -> Option<BodyAction> {
    Some(match resource {
        101 => BodyAction::Stand,
        102 => BodyAction::Walk,
        103 => BodyAction::Attack,
        104 => BodyAction::Cast,
        105 => BodyAction::ChairSit,
        106 => BodyAction::FloorSit,
        107 => BodyAction::Ranged,
        108 => BodyAction::Face,
        109 => BodyAction::Kind,
        _ => return None,
    })
}

fn layer_caption(file: &str, entry_id: u32, resource: u32, image: &Rgba8Image) -> String {
    let layout = gfx_lib::library_info(file).map(|info| info.layout);
    if layout == Some(LibraryLayout::CharacterBodies)
        && let Some(action) = body_action_for_resource(resource)
    {
        return action.label().to_owned();
    }
    match layout {
        Some(LibraryLayout::Sheets(SheetKind::Effect)) => {
            return match resource.saturating_sub(101) % 3 {
                0 => "Base".to_owned(),
                1 => "Blend".to_owned(),
                _ => "Solid".to_owned(),
            };
        }
        Some(LibraryLayout::Sheets(SheetKind::MapItem)) => {
            let base = gfx_lib::entry_resources(file, entry_id)
                .into_iter()
                .next()
                .unwrap_or(resource);
            return if resource.saturating_sub(base) % 2 == 1 {
                "Inventory Icon".to_owned()
            } else {
                "Ground".to_owned()
            };
        }
        _ => {}
    }
    let slice = gfx_sheet::resource_layout(file, entry_id, resource, image.width, image.height);
    if slice.frames.len() == 1 {
        let caption = slice.frames[0].caption.clone();
        if !caption.is_empty() {
            return caption;
        }
    }
    match gfx_lib::library_number(file) {
        Some(3) => "Tile".to_owned(),
        Some(6) => "Wall".to_owned(),
        Some(25) => "Spell Icon".to_owned(),
        _ => "Bitmap".to_owned(),
    }
}

fn paint_doc_ref<'a>(
    documents: &'a [crate::documents::Document],
    key: &DocKey,
) -> Option<&'a GfxPaintDocument> {
    documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.paint.as_ref())
}

fn paint_doc_mut<'a>(
    documents: &'a mut [crate::documents::Document],
    key: &DocKey,
) -> Option<&'a mut GfxPaintDocument> {
    documents
        .iter_mut()
        .find(|document| &document.key == key)
        .and_then(|document| document.paint.as_mut())
}

fn keyed_image(image: &Rgba8Image, key: PaintKey) -> Option<Image> {
    let mut pixels = image.pixels.clone();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if key.is_transparent([pixel[0], pixel[1], pixel[2], pixel[3]]) {
            pixel.copy_from_slice(&[0, 0, 0, 0]);
        } else {
            pixel[3] = 255;
        }
    }
    Image::from_rgba(image.width, image.height, pixels).ok()
}

fn checker_image(image_width: u32, image_height: u32, zoom: u32) -> Option<Image> {
    let zoom = zoom.max(1);
    let mut cell = if zoom <= 2 {
        8 / zoom
    } else if zoom <= 4 {
        2
    } else {
        1
    }
    .max(1);
    // Keep the source checker texture bounded for unusually large bitmaps.
    let cap_x = image_width.div_ceil(1024).max(1);
    let cap_y = image_height.div_ceil(1024).max(1);
    cell = cell.max(cap_x).max(cap_y);
    let cols = image_width.div_ceil(cell).max(1);
    let rows = image_height.div_ceil(cell).max(1);
    let mut pixels = Vec::with_capacity((cols as usize) * (rows as usize) * 4);
    for y in 0..rows {
        for x in 0..cols {
            let color = if (x + y) % 2 == 0 {
                [238, 238, 238, 255]
            } else {
                [204, 204, 204, 255]
            };
            pixels.extend_from_slice(&color);
        }
    }
    Image::from_rgba(cols, rows, pixels).ok()
}

fn invalidate_caches(doc: &mut GfxPaintDocument) {
    doc.display_cache = None;
    doc.composite_dirty = true;
}

fn ensure_display_cache(doc: &mut GfxPaintDocument) {
    if doc.display_cache.is_none()
        && let Some(layer) = doc.layers.get(doc.selected)
    {
        doc.display_cache = keyed_image(&layer.image, doc.key);
    }
}

fn ensure_composite_cache(doc: &mut GfxPaintDocument) {
    if !doc.composite_dirty {
        return;
    }
    let visible: Vec<usize> = doc
        .layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| layer.visible)
        .map(|(index, _)| index)
        .collect();
    if visible.len() == 1 && visible[0] == doc.selected {
        ensure_display_cache(doc);
        doc.composite_cache = doc.display_cache.clone();
        doc.composite_dirty = false;
        return;
    }
    let layers: Vec<(&Rgba8Image, bool)> = doc
        .layers
        .iter()
        .map(|layer| (&layer.image, layer.visible))
        .collect();
    doc.composite_cache = gfx_paint::composite_visible(&layers, doc.key)
        .and_then(|image| keyed_image(&image, doc.key));
    doc.composite_dirty = false;
}

fn update_paint_draft(
    source: &AppBitmapSource,
    doc: &GfxPaintDocument,
    layer_index: usize,
    image: &Rgba8Image,
) {
    let Some(layer) = doc.layers.get(layer_index) else {
        return;
    };
    source.set_draft_image(
        &doc.file,
        layer.resource,
        eostudio_render::Rgba8 {
            width: image.width,
            height: image.height,
            pixels: image.pixels.clone(),
        },
    );
}

fn canvas_extent(doc: &GfxPaintDocument) -> Option<(i32, i32)> {
    let layer = doc.layers.get(doc.selected)?;
    let width = i64::from(layer.image.width) * i64::from(doc.zoom);
    let height = i64::from(layer.image.height) * i64::from(doc.zoom);
    Some((
        i32::try_from(width).unwrap_or(i32::MAX).max(1),
        i32::try_from(height).unwrap_or(i32::MAX).max(1),
    ))
}

fn ellipsize(ui: &Ui<Msg>, text: &str, width: i32) -> String {
    if width <= 0 || ui.text_size(text, false).width <= width {
        return text.to_owned();
    }
    let dots = "\u{2026}";
    let dots_width = ui.text_size(dots, false).width;
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        if ui.text_size(&probe, false).width + dots_width > width {
            break;
        }
        out = probe;
    }
    out.push_str(dots);
    out
}

fn draw_paint_canvas(ui: &mut Ui<Msg>, doc: &mut GfxPaintDocument) {
    ensure_display_cache(doc);
    let scheme = ui.scheme().clone();
    if let Some((width, height)) = canvas_extent(doc) {
        let canvas = doc.canvas;
        ui[canvas].set_bounds(0, 0, width, height);
        let key = (
            doc.layers[doc.selected].image.width,
            doc.layers[doc.selected].image.height,
            doc.zoom,
        );
        let needs_checker =
            !matches!(&doc.checker_cache, Some((w, h, z, _)) if (*w, *h, *z) == key);
        if needs_checker {
            doc.checker_cache =
                checker_image(key.0, key.1, key.2).map(|image| (key.0, key.1, key.2, image));
        }
        let checker = doc
            .checker_cache
            .as_ref()
            .map(|(_, _, _, image)| image.clone());
        let display = doc.display_cache.clone();
        let hover = doc.hover;
        let zoom = doc.zoom;
        let focus = doc
            .focus
            .filter(|(resource, _)| {
                doc.layers
                    .get(doc.selected)
                    .is_some_and(|layer| layer.resource == *resource)
            })
            .map(|(_, rect)| rect);
        let empty = doc.layers.get(doc.selected).is_none();
        ui[canvas].draw(move |d| {
            let full = Rect::new(0, 0, width, height);
            d.fill_rect(full, Color::rgb(0x808080));
            if let Some(checker) = checker.as_ref() {
                d.image_stretched(full, checker);
            }
            if let Some(display) = display.as_ref() {
                d.image_stretched(full, display);
            }
            if let Some(rect) = focus {
                let z = i32::try_from(zoom).unwrap_or(1);
                let dest = Rect::new(
                    i32::try_from(rect.x).unwrap_or(0).saturating_mul(z),
                    i32::try_from(rect.y).unwrap_or(0).saturating_mul(z),
                    i32::try_from(rect.width)
                        .unwrap_or(0)
                        .saturating_mul(z)
                        .max(1),
                    i32::try_from(rect.height)
                        .unwrap_or(0)
                        .saturating_mul(z)
                        .max(1),
                );
                d.frame_rect(dest, scheme.highlight);
                if dest.width > 2 && dest.height > 2 {
                    d.frame_rect(dest.inset(1), scheme.window_frame);
                }
            }
            if let Some((x, y)) = hover {
                let z = i32::try_from(zoom).unwrap_or(1);
                let cell = Rect::new(x.saturating_mul(z), y.saturating_mul(z), z.max(1), z.max(1));
                d.frame_rect(cell, Color::rgb(0x000000));
                if cell.width > 2 && cell.height > 2 {
                    d.frame_rect(cell.inset(1), Color::rgb(0xffffff));
                }
            }
            d.edge(full, EdgeStyle::SunkenThin);
            if empty {
                d.text(
                    Point::new(12, 12),
                    "This graphic has no bitmap.",
                    scheme.gray_text,
                );
            }
        });
    } else {
        let canvas = doc.canvas;
        let scheme = ui.scheme().clone();
        ui[canvas].set_bounds(0, 0, 160, 80);
        ui[canvas].draw(move |d| {
            let full = Rect::new(0, 0, 160, 80);
            d.fill_rect(full, scheme.button_face);
            d.text(
                Point::new(12, 12),
                "This graphic has no bitmap.",
                scheme.gray_text,
            );
        });
    }
}

fn draw_layers_canvas(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let width = doc.layer_list_width.max(120);
    let height = (doc.layers.len() as i32 * LAYER_ROW).max(LAYER_ROW);
    let canvas = doc.layers_canvas;
    ui[canvas].set_bounds(0, 0, width, height);
    let scheme = ui.scheme().clone();
    let selected = doc.selected;
    let captions: Vec<(String, bool)> = doc
        .layers
        .iter()
        .map(|layer| {
            (
                ellipsize(ui, &layer.caption, (width - 26).max(20)),
                layer.visible,
            )
        })
        .collect();
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, width, height);
        d.fill_rect(full, scheme.window);
        if captions.is_empty() {
            d.text(Point::new(6, 4), "No bitmap layers", scheme.gray_text);
            return;
        }
        for (index, (caption, visible)) in captions.iter().enumerate() {
            let y = index as i32 * LAYER_ROW;
            let row = Rect::new(0, y, width, LAYER_ROW);
            let is_selected = index == selected;
            if is_selected {
                d.fill_rect(row, scheme.highlight);
            }
            let eye = Rect::new(4, y + 4, 12, 12);
            d.fill_rect(eye, scheme.window);
            d.frame_rect(eye, scheme.button_shadow);
            let text_color = if is_selected {
                scheme.highlight_text
            } else if *visible {
                scheme.window_text
            } else {
                scheme.gray_text
            };
            if *visible {
                let check_color = scheme.window_text;
                d.line(
                    Point::new(eye.x + 2, eye.y + 6),
                    Point::new(eye.x + 5, eye.y + 9),
                    check_color,
                );
                d.line(
                    Point::new(eye.x + 5, eye.y + 9),
                    Point::new(eye.x + 10, eye.y + 3),
                    check_color,
                );
            }
            d.push_clip(Rect::new(20, y, (width - 22).max(1), LAYER_ROW));
            d.text(Point::new(22, y + 3), caption.clone(), text_color);
            d.pop_clip();
        }
    });
}

fn draw_palette(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let scheme = ui.scheme().clone();
    let color = doc.color;
    let recent = doc.recent.clone();
    let canvas = doc.palette_canvas;
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, 220, 54);
        d.fill_rect(full, scheme.button_face);
        for (index, swatch) in PALETTE.iter().enumerate() {
            let col = (index % PALETTE_COLS) as i32;
            let row = (index / PALETTE_COLS) as i32;
            let rect = Rect::new(
                PALETTE_X + col * SWATCH_STEP_X,
                PALETTE_Y + row * SWATCH_STEP_Y,
                SWATCH,
                SWATCH,
            );
            d.fill_rect(rect, Color::new(swatch[0], swatch[1], swatch[2], 255));
            d.frame_rect(rect, Color::rgb(0x404040));
            if *swatch == color {
                d.frame_rect(rect, scheme.highlight);
                if rect.width > 2 && rect.height > 2 {
                    d.frame_rect(rect.inset(1), scheme.highlight);
                }
            }
        }
        for (slot, swatch) in recent.iter().take(PALETTE_COLS).enumerate() {
            let rect = Rect::new(
                PALETTE_X + slot as i32 * SWATCH_STEP_X,
                RECENT_Y,
                SWATCH,
                SWATCH,
            );
            d.fill_rect(rect, Color::new(swatch[0], swatch[1], swatch[2], 255));
            d.frame_rect(rect, Color::rgb(0x404040));
            if *swatch == color {
                d.frame_rect(rect, scheme.highlight);
            }
        }
    });
}

/// Keys the paint canvas handles as plain characters (tools, brush size, zoom).
fn is_paint_shortcut_char(c: char) -> bool {
    matches!(c.to_ascii_lowercase(), 'p' | 'b' | 'e' | 'f' | 'i')
        || matches!(c, '[' | ']' | '+' | '=' | '-' | '_')
}

fn draw_current_swatch(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let scheme = ui.scheme().clone();
    let color = doc.color;
    let fill = Color::new(color[0], color[1], color[2], 255);
    let canvas = doc.current_swatch;
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, 22, 22);
        d.fill_rect(full, fill);
        d.frame_rect(full, scheme.window_frame);
        d.frame_rect(full.inset(2), scheme.button_shadow);
    });
}

fn draw_checker_rects(d: &mut bevel::Drawing, rect: Rect, scheme: &bevel::Scheme) {
    d.fill_rect(rect, scheme.window);
    let cell = 8;
    let mut y = rect.y;
    let mut row = 0;
    while y < rect.bottom() {
        let mut x = rect.x;
        let mut col = 0;
        while x < rect.right() {
            let color = if (row + col) % 2 == 0 {
                Color::rgb(0xeeeeee)
            } else {
                Color::rgb(0xcccccc)
            };
            d.fill_rect(
                Rect::new(
                    x,
                    y,
                    cell.min(rect.right() - x),
                    cell.min(rect.bottom() - y),
                ),
                color,
            );
            x += cell;
            col += 1;
        }
        y += cell;
        row += 1;
    }
}

fn draw_composite_canvas(ui: &mut Ui<Msg>, doc: &mut GfxPaintDocument) {
    ensure_composite_cache(doc);
    let scheme = ui.scheme().clone();
    let image = doc.composite_cache.clone();
    let canvas = doc.composite_canvas;
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, 220, 54);
        draw_checker_rects(d, full, &scheme);
        if let Some(image) = image {
            let iw = image.width() as i32;
            let ih = image.height() as i32;
            if iw > 0 && ih > 0 {
                let scale = (f64::from(full.width) / f64::from(iw))
                    .min(f64::from(full.height) / f64::from(ih));
                let dw = ((f64::from(iw) * scale).round() as i32).clamp(1, full.width);
                let dh = ((f64::from(ih) * scale).round() as i32).clamp(1, full.height);
                let dest = Rect::new((full.width - dw) / 2, (full.height - dh) / 2, dw, dh);
                d.image_stretched(dest, &image);
                d.frame_rect(dest, scheme.window_frame);
            }
        } else {
            d.text(Point::new(8, 20), "No visible layers", scheme.gray_text);
        }
        d.frame_rect(full, scheme.button_shadow);
    });
}

fn update_paint_labels(ui: &mut Ui<Msg>, doc: &GfxPaintDocument, project: &Project) {
    let title = if doc.title.is_empty() {
        display::gfx_paint_title(Some(project), &doc.file, doc.entry_id)
    } else {
        doc.title.clone()
    };
    let info = match doc.layers.get(doc.selected) {
        Some(layer) => format!(
            "{} \u{00b7} {} \u{00d7} {} pixels \u{00b7} {}%",
            layer.caption,
            layer.image.width,
            layer.image.height,
            doc.zoom.saturating_mul(100)
        ),
        None => format!("{title} \u{00b7} no bitmap"),
    };
    let detail = format!(
        "{title}\nFile {} \u{00b7} graphic {}",
        doc.file, doc.entry_id
    );
    ui[doc.info_label].set_caption(info);
    ui[doc.info_label].set_hint(detail.clone());
    let hover = doc
        .hover
        .and_then(|(x, y)| {
            doc.layers
                .get(doc.selected)
                .and_then(|layer| pixel_at(&layer.image, x, y).map(|pixel| (x, y, pixel)))
        })
        .map(|(x, y, pixel)| {
            if doc.key.is_transparent(pixel) {
                format!("X {x}, Y {y} \u{00b7} Transparent")
            } else {
                format!(
                    "X {x}, Y {y} \u{00b7} #{:02x}{:02x}{:02x}",
                    pixel[0], pixel[1], pixel[2]
                )
            }
        })
        .unwrap_or_else(|| "Hover the canvas for pixel coordinates".to_owned());
    ui[doc.hover_label].set_caption(hover);
    ui[doc.hover_label].set_hint(detail);
}

fn update_paint_buttons(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    for (tool, handle) in &doc.buttons.tools {
        let checked = *tool == doc.tool;
        if ui[*handle].is_checked() != checked {
            ui[*handle].set_checked(checked);
        }
    }
    if ui[doc.brush_spin].get_value() != i32::from(doc.brush_size) {
        ui[doc.brush_spin].set_value(i32::from(doc.brush_size));
    }
    let has_layer = !doc.layers.is_empty();
    let min_zoom = *ZOOM_LEVELS.first().unwrap_or(&1);
    let max_zoom = *ZOOM_LEVELS.last().unwrap_or(&16);
    ui[doc.buttons.zoom_in].set_enabled(has_layer && doc.zoom < max_zoom);
    ui[doc.buttons.zoom_out].set_enabled(has_layer && doc.zoom > min_zoom);
    ui[doc.buttons.zoom_fit].set_enabled(has_layer);
    ui[doc.buttons.zoom_actual].set_enabled(has_layer && doc.zoom != 1);
    ui[doc.buttons.clear].set_enabled(has_layer);
}

fn refresh_paint_preview(ui: &mut Ui<Msg>, doc: &GfxPaintDocument, source: &AppBitmapSource) {
    let kind = GfxDocKind::for_library(&doc.file);
    let body_skin = kind == GfxDocKind::Bodies && doc.entry_id < gfx_lib::BODY_SKIN_COUNT;
    let entry = GfxEntry {
        id: doc.entry_id,
        resources: if body_skin {
            Vec::new()
        } else {
            doc.layers.iter().map(|layer| layer.resource).collect()
        },
    };
    let mut scene = gfx_preview::entry_preview_scene(
        source,
        &doc.file,
        &entry,
        Direction::Down,
        NpcAction::Stand,
        CharacterAction::Stand,
        0,
        0,
        doc.iso_ground,
        false,
        false,
    )
    .unwrap_or_default();
    let hidden: BTreeSet<u32> = doc
        .layers
        .iter()
        .filter(|layer| !layer.visible)
        .map(|layer| layer.resource)
        .collect();
    if !hidden.is_empty()
        && let Some(number) = gfx_lib::library_number(&doc.file)
        && let Ok(gfx) = u16::try_from(number)
    {
        scene
            .sprites
            .retain(|sprite| !(sprite.src.gfx == gfx && hidden.contains(&sprite.src.id)));
    }
    ui[doc.preview]
        .renderer_mut()
        .set_scene(scene, Camera::identity());
}

fn refresh_paint_ui(
    ui: &mut Ui<Msg>,
    doc: &mut GfxPaintDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    doc.title = display::gfx_paint_title(Some(project), &doc.file, doc.entry_id);
    update_paint_labels(ui, doc, project);
    update_paint_buttons(ui, doc);
    draw_paint_canvas(ui, doc);
    draw_layers_canvas(ui, doc);
    draw_palette(ui, doc);
    draw_current_swatch(ui, doc);
    draw_composite_canvas(ui, doc);
    refresh_paint_preview(ui, doc, source);
}

fn refresh_paint_colour_ui(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    draw_palette(ui, doc);
    draw_current_swatch(ui, doc);
}

fn ensure_layer_visible(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let Some(view) = ui.widget_rect(doc.layers_scroll) else {
        return;
    };
    let visible_h = (view.height - 6).max(LAYER_ROW);
    let row_top = doc.selected as i32 * LAYER_ROW;
    let row_bottom = row_top + LAYER_ROW;
    let pos = ui[doc.layers_scroll].position();
    let mut y = pos.y;
    if row_top < pos.y {
        y = row_top;
    } else if row_bottom > pos.y + visible_h {
        y = (row_bottom - visible_h).max(0);
    }
    if y != pos.y {
        ui[doc.layers_scroll].scroll_to(Point::new(0, y));
    }
}

fn scroll_to_focus(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let Some((_, rect)) = doc.focus else {
        return;
    };
    let z = i32::try_from(doc.zoom).unwrap_or(1);
    let frame_x = i32::try_from(rect.x).unwrap_or(0).saturating_mul(z);
    let frame_y = i32::try_from(rect.y).unwrap_or(0).saturating_mul(z);
    let frame_w = i32::try_from(rect.width)
        .unwrap_or(1)
        .saturating_mul(z)
        .max(1);
    let frame_h = i32::try_from(rect.height)
        .unwrap_or(1)
        .saturating_mul(z)
        .max(1);
    let view_w = (doc.canvas_view_size.0 - 16).max(40);
    let view_h = (doc.canvas_view_size.1 - 16).max(40);
    let x = (frame_x + frame_w / 2 - view_w / 2).max(0);
    let y = (frame_y + frame_h / 2 - view_h / 2).max(0);
    ui[doc.scroll].scroll_to(Point::new(x, y));
}

fn fit_zoom(doc: &GfxPaintDocument, view_w: i32, view_h: i32) -> u32 {
    let Some(layer) = doc.layers.get(doc.selected) else {
        return 1;
    };
    let avail_w = (view_w - 16).max(1);
    let avail_h = (view_h - 16).max(1);
    let mut best = 1;
    for level in ZOOM_LEVELS {
        let w = i64::from(layer.image.width) * i64::from(level);
        let h = i64::from(layer.image.height) * i64::from(level);
        if w <= i64::from(avail_w) && h <= i64::from(avail_h) {
            best = level;
        }
    }
    best
}

fn zoom_step(doc: &mut GfxPaintDocument, delta: i32) {
    if delta == 0 {
        return;
    }
    let current = doc.zoom;
    doc.zoom = if delta > 0 {
        ZOOM_LEVELS
            .iter()
            .copied()
            .find(|level| *level > current)
            .unwrap_or(*ZOOM_LEVELS.last().unwrap_or(&16))
    } else {
        ZOOM_LEVELS
            .iter()
            .rev()
            .copied()
            .find(|level| *level < current)
            .unwrap_or(ZOOM_LEVELS[0])
    };
}

fn set_layer(doc: &mut GfxPaintDocument, index: usize) {
    if index >= doc.layers.len() || doc.selected == index {
        return;
    }
    doc.selected = index;
    doc.hover = None;
    doc.display_cache = None;
}

fn push_recent(doc: &mut GfxPaintDocument, color: [u8; 3]) {
    doc.recent.retain(|existing| *existing != color);
    doc.recent.insert(0, color);
    doc.recent.truncate(PALETTE_COLS);
}

fn set_colour(ui: &mut Ui<Msg>, doc: &mut GfxPaintDocument, color: [u8; 3], push: bool) {
    if doc.color != color {
        doc.color = color;
    }
    if push {
        push_recent(doc, color);
    }
    let text = format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]);
    if ui[doc.hex_edit].text() != text {
        ui[doc.hex_edit].set_text(text);
    }
    refresh_paint_colour_ui(ui, doc);
}

fn parse_hex_colour(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some([
        ((value >> 16) & 0xff) as u8,
        ((value >> 8) & 0xff) as u8,
        (value & 0xff) as u8,
    ])
}

fn palette_hit(point: Point) -> Option<PaletteHit> {
    if point.x < PALETTE_X {
        return None;
    }
    let col = (point.x - PALETTE_X) / SWATCH_STEP_X;
    let local_x = (point.x - PALETTE_X) % SWATCH_STEP_X;
    if col < 0 || col as usize >= PALETTE_COLS || local_x >= SWATCH {
        return None;
    }
    let y = point.y;
    if (PALETTE_Y..PALETTE_Y + 2 * SWATCH_STEP_Y).contains(&y) {
        let local_y = (y - PALETTE_Y) % SWATCH_STEP_Y;
        if local_y >= SWATCH {
            return None;
        }
        let row = ((y - PALETTE_Y) / SWATCH_STEP_Y) as usize;
        if row >= PALETTE_ROWS {
            return None;
        }
        return Some(PaletteHit::Swatch(row * PALETTE_COLS + col as usize));
    }
    if (RECENT_Y..RECENT_Y + SWATCH).contains(&y) {
        return Some(PaletteHit::Recent(col as usize));
    }
    None
}

enum PaletteHit {
    Swatch(usize),
    Recent(usize),
}

fn image_point(doc: &GfxPaintDocument, point: Point) -> (i32, i32) {
    let zoom = i32::try_from(doc.zoom).unwrap_or(1).max(1);
    (point.x.div_euclid(zoom), point.y.div_euclid(zoom))
}

fn inside_image(doc: &GfxPaintDocument, x: i32, y: i32) -> bool {
    doc.layers.get(doc.selected).is_some_and(|layer| {
        x >= 0
            && y >= 0
            && u32::try_from(x).is_ok_and(|x| x < layer.image.width)
            && u32::try_from(y).is_ok_and(|y| y < layer.image.height)
    })
}

/// Loads or refreshes a paint document's layers from the project and redraws
/// every widget. Keeps the selected layer, visibility toggles and tool state.
pub fn reload_paint_document(
    ui: &mut Ui<Msg>,
    doc: &mut GfxPaintDocument,
    project: &Project,
    root: &str,
    source: &AppBitmapSource,
) {
    let old_selected = doc.layers.get(doc.selected).map(|layer| layer.resource);
    let old_selected_index = doc.selected;
    let old_visible: HashMap<u32, bool> = doc
        .layers
        .iter()
        .map(|layer| (layer.resource, layer.visible))
        .collect();
    let mut layers = Vec::new();
    for resource in entry_resources(project, &doc.file, doc.entry_id) {
        let Ok(image) = project.gfx_load_image(&NativeFs, root, &doc.file, resource) else {
            continue;
        };
        let caption = layer_caption(&doc.file, doc.entry_id, resource, &image);
        let visible = old_visible.get(&resource).copied().unwrap_or(true);
        layers.push(PaintLayer {
            resource,
            caption,
            image,
            visible,
        });
    }
    if !doc.key_ready {
        doc.key = PaintKey::for_file(&doc.file, layers.first().map(|layer| &layer.image));
        doc.key_ready = true;
    }
    doc.layers = layers;
    if doc.layers.is_empty() {
        doc.selected = 0;
        doc.drag = None;
        doc.hover = None;
    } else {
        doc.selected = old_selected
            .and_then(|resource| {
                doc.layers
                    .iter()
                    .position(|layer| layer.resource == resource)
            })
            .unwrap_or_else(|| old_selected_index.min(doc.layers.len() - 1));
    }
    doc.drag = None;
    invalidate_caches(doc);
    let iso_needed = matches!(
        GfxDocKind::for_library(&doc.file),
        GfxDocKind::Npc
            | GfxDocKind::Paperdoll(_)
            | GfxDocKind::Bodies
            | GfxDocKind::Effect
            | GfxDocKind::MapItem
    ) || eostudio_core::gfx_usage::is_map_library(project, &doc.file);
    doc.iso_ground = iso_needed
        .then(|| crate::iso_stage::ground_tile(project, source))
        .flatten();
    doc.title = display::gfx_paint_title(Some(project), &doc.file, doc.entry_id);
    refresh_paint_ui(ui, doc, project, source);
    ensure_layer_visible(ui, doc);
}

/// Recomputes the canvas and side-panel layout for a body of `width` ×
/// `height` logical pixels.
pub fn layout_paint_document(
    ui: &mut Ui<Msg>,
    doc: &mut GfxPaintDocument,
    width: i32,
    height: i32,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    doc.view_size = (width, height);
    let side_w = SIDE_WIDTH.min((width / 2).max(180)).min(width);
    let canvas_w = (width - side_w).max(80);
    doc.canvas_view_size = (canvas_w, height);
    ui[doc.canvas_host].set_bounds(0, 0, canvas_w, height);
    ui[doc.scroll].set_bounds(0, 0, canvas_w, height);
    ui[doc.side_panel].set_bounds(canvas_w, 0, side_w, height);

    let pad = 8;
    let inner_w = (side_w - pad * 2).max(80);
    let preview_h = (height - 330).clamp(96, 200).min((height / 2).max(80));
    let mut y = pad;
    ui[doc.preview].set_bounds(pad, y, inner_w, preview_h);
    y += preview_h + 4;
    ui[doc.layers_label].set_bounds(pad, y, inner_w, 14);
    y += 16;
    // Reserve room below the layer list for the composite, palette and
    // current-colour row.
    let below = 54 + 18 + 16 + 2 + 54 + 4 + 22 + pad;
    let layers_h = (height - y - below).max(60);
    ui[doc.layers_scroll].set_bounds(pad, y, inner_w, layers_h);
    doc.layer_list_width = (inner_w - 22).max(100);
    y += layers_h + 4;
    ui[doc.composite_label].set_bounds(pad, y, inner_w, 14);
    y += 16;
    ui[doc.composite_canvas].set_bounds(pad, y, inner_w, 54);
    y += 58;
    ui[doc.colour_label].set_bounds(pad, y, inner_w, 14);
    y += 16;
    let palette_w = 220.min(inner_w);
    ui[doc.palette_canvas].set_bounds(pad, y, palette_w, 54);
    y += 58;
    ui[doc.current_swatch].set_bounds(pad, y, 22, 22);
    let hex_x = pad + 26;
    ui[doc.hex_edit].set_bounds(hex_x, y, 76, 21);
    let more_x = hex_x + 80;
    ui[doc.more_button].set_bounds(more_x, y, pad + inner_w - more_x, 22);

    // Toolbar info/hover labels stretch to the right of the fixed buttons.
    let info_x = 448;
    ui[doc.info_label].set_bounds(info_x, 5, (width - info_x - 8).max(40), 16);
    let hover_x = 482;
    ui[doc.hover_label].set_bounds(hover_x, 32, (width - hover_x - 8).max(40), 16);

    if doc.pending_fit {
        doc.pending_fit = false;
        doc.zoom = fit_zoom(doc, canvas_w, height);
        doc.display_cache = None;
    }
    draw_paint_canvas(ui, doc);
    draw_layers_canvas(ui, doc);
    draw_palette(ui, doc);
    draw_current_swatch(ui, doc);
    draw_composite_canvas(ui, doc);
    if doc.pending_focus_scroll {
        doc.pending_focus_scroll = false;
        scroll_to_focus(ui, doc);
    }
    ensure_layer_visible(ui, doc);
}

/// Builds the paint canvas document for one graphics entry.
#[allow(clippy::too_many_arguments)]
pub fn build_gfx_paint_document(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    file: &str,
    entry_id: u32,
    project: &Project,
    root: &str,
    source: &AppBitmapSource,
) -> (Handle<DockPanel>, GfxPaintDocument) {
    let title = display::gfx_paint_title(Some(project), file, entry_id);
    let doc_key = DocKey::GfxPaint {
        file: file.to_owned(),
        id: entry_id,
    };
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, content) = ui.dock_document(
        dock,
        DockPanel::new(title.as_str())
            .id(doc_key.panel_id())
            .hint(format!("File {file} \u{00b7} graphic {entry_id}")),
        content,
    );
    let toolbar = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Top)
            .bounds(0, 0, 0, TOOLBAR_HEIGHT),
    );
    let mut tool_buttons = Vec::new();
    for tool in PaintTool::ALL {
        let (x, w) = match tool {
            PaintTool::Pencil => (6, 58),
            PaintTool::Brush => (68, 52),
            PaintTool::Eraser => (124, 58),
            PaintTool::Fill => (186, 42),
            PaintTool::EyeDropper => (232, 82),
        };
        let handle = ui.add(
            toolbar,
            Button::new(tool.caption())
                .toggle(true)
                .checked(tool == PaintTool::Pencil)
                .accessible_name(tool.caption())
                .hint(format!("{} ({})", tool.caption(), tool.shortcut()))
                .bounds(x, 5, w, 22)
                .on_click(Msg::Paint(PaintMsg::Tool {
                    doc: doc_key.clone(),
                    tool,
                })),
        );
        tool_buttons.push((tool, handle));
    }
    let undo = ui.add(
        toolbar,
        Button::new("Undo")
            .hint("Undo the last paint change (Ctrl+Z)")
            .bounds(322, 5, 54, 22)
            .on_click(Msg::Menu(MenuMsg::Undo)),
    );
    let redo = ui.add(
        toolbar,
        Button::new("Redo")
            .hint("Redo the last undone paint change (Ctrl+Y)")
            .bounds(382, 5, 54, 22)
            .on_click(Msg::Menu(MenuMsg::Redo)),
    );
    let mut zoom_in = None;
    let mut zoom_out = None;
    let mut zoom_fit = None;
    let mut zoom_actual = None;
    let mut clear = None;
    for (caption, hint, x, w, action) in [
        (
            "Zoom Out",
            "Zoom the canvas out (-)",
            6,
            70,
            PaintAction::ZoomOut,
        ),
        (
            "Zoom In",
            "Zoom the canvas in (+)",
            80,
            64,
            PaintAction::ZoomIn,
        ),
        (
            "Fit",
            "Fit the image in the canvas",
            148,
            44,
            PaintAction::ZoomFit,
        ),
        (
            "Actual Size",
            "Show the image at 100%",
            196,
            78,
            PaintAction::ZoomActual,
        ),
        (
            "Clear Layer",
            "Clear the selected layer to transparent",
            278,
            82,
            PaintAction::ClearLayer,
        ),
    ] {
        let handle = ui.add(
            toolbar,
            Button::new(caption)
                .hint(hint)
                .bounds(x, 32, w, 22)
                .on_click(Msg::Paint(PaintMsg::Action {
                    doc: doc_key.clone(),
                    action,
                })),
        );
        match action {
            PaintAction::ZoomIn => zoom_in = Some(handle),
            PaintAction::ZoomOut => zoom_out = Some(handle),
            PaintAction::ZoomFit => zoom_fit = Some(handle),
            PaintAction::ZoomActual => zoom_actual = Some(handle),
            PaintAction::ClearLayer => clear = Some(handle),
        }
    }
    ui.add(
        toolbar,
        Label::new("Brush Size")
            .show_accel_char(false)
            .bounds(364, 36, 62, 14),
    );
    let brush_spin = ui.add(
        toolbar,
        SpinEdit::new()
            .range(1, MAX_BRUSH)
            .value(1)
            .step(1)
            .accessible_name("Brush Size")
            .hint("Size of the brush and eraser in pixels")
            .bounds(430, 32, 44, 22)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Paint(PaintMsg::BrushSize {
                        doc: doc.clone(),
                        size: value,
                    })
                }
            }),
    );
    let info_label = ui.add(
        toolbar,
        Label::new("")
            .show_accel_char(false)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
            .bounds(448, 5, 200, 16),
    );
    let hover_label = ui.add(
        toolbar,
        Label::new("Hover the canvas for pixel coordinates")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
            .bounds(482, 32, 180, 16),
    );

    let body = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    let probe_key = doc_key.clone();
    ui.add(
        body,
        Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Paint(PaintMsg::Resize {
                    doc: probe_key.clone(),
                    width: size.width,
                    height: size.height,
                })
            }),
    );
    let canvas_host = ui.add(
        body,
        Panel::new().bevel_outer(Bevel::None).bounds(0, 0, 320, 400),
    );
    let scroll = ui.add(canvas_host, ScrollBox::new().bounds(0, 0, 320, 400));
    let mouse_key = doc_key.clone();
    let key_key = doc_key.clone();
    let canvas = ui.add(
        scroll,
        Canvas::new()
            .focusable(true)
            .accessible_name("Paint Canvas")
            .accessible_description("Left-drag paints with the current tool. P Pencil, B Brush, E Eraser, F Fill, I Eye Dropper; [ and ] change brush size; + and - zoom; middle-drag pans; Ctrl+Z undoes.")
            .bounds(0, 0, 300, 300)
            .on_mouse(move |event| match event.kind {
                MouseKind::Wheel(_)
                | MouseKind::HorizontalWheel(_)
                | MouseKind::WheelPixels { .. }
                | MouseKind::Zoom { .. }
                    if !event.modifiers.ctrl =>
                {
                    None
                }
                _ => Some(Msg::Paint(PaintMsg::Mouse {
                    doc: mouse_key.clone(),
                    event,
                })),
            })
            .on_key(move |event| {
                if !event.pressed {
                    return None;
                }
                let modifiers = event.modifiers;
                if modifiers.ctrl || modifiers.alt || modifiers.logo {
                    return None;
                }
                // Tool and zoom keys fall through to the paint handler.
                match event.key {
                    bevel::Key::Char(c) if is_paint_shortcut_char(c) => {
                        Some(Msg::Paint(PaintMsg::Key {
                            doc: key_key.clone(),
                            event: event.clone(),
                        }))
                    }
                    _ => None,
                }
            }),
    );
    let side_panel = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .bounds(760, 0, SIDE_WIDTH, 400),
    );
    let preview = ui.add(
        side_panel,
        Viewport::new(SceneViewport::new(source.clone()))
            .accessible_name("In Game Preview")
            .accessible_description("Preview of the graphic as the game draws it")
            .bounds(8, 8, 220, 120),
    );
    let layers_label = ui.add(
        side_panel,
        Label::new("Layers")
            .show_accel_char(false)
            .bounds(8, 132, 220, 14),
    );
    let layers_scroll = ui.add(side_panel, ScrollBox::new().bounds(8, 150, 220, 100));
    let layer_mouse = doc_key.clone();
    let layer_key = doc_key.clone();
    let layers_canvas = ui.add(
        layers_scroll,
        Canvas::new()
            .focusable(true)
            .accessible_name("Layers")
            .accessible_description("Click a layer to paint it; click the box to show or hide it. Up and Down select, Space shows or hides.")
            .bounds(0, 0, 210, LAYER_ROW)
            .on_mouse(move |event| match event.kind {
                MouseKind::Down(MouseButton::Left) => Some(Msg::Paint(PaintMsg::LayerClick {
                    doc: layer_mouse.clone(),
                    point: event.position,
                })),
                _ => None,
            })
            .on_key(move |event| {
                if !event.pressed {
                    return None;
                }
                let modifiers = event.modifiers;
                if modifiers.ctrl || modifiers.alt || modifiers.logo {
                    return None;
                }
                match event.key {
                    bevel::Key::Up
                    | bevel::Key::Down
                    | bevel::Key::Home
                    | bevel::Key::End
                    | bevel::Key::Space => Some(Msg::Paint(PaintMsg::LayerKey {
                        doc: layer_key.clone(),
                        event: event.clone(),
                    })),
                    bevel::Key::Char(c) if is_paint_shortcut_char(c) => {
                        Some(Msg::Paint(PaintMsg::Key {
                            doc: layer_key.clone(),
                            event: event.clone(),
                        }))
                    }
                    _ => None,
                }
            }),
    );
    let composite_label = ui.add(
        side_panel,
        Label::new("Composite")
            .show_accel_char(false)
            .bounds(8, 254, 220, 14),
    );
    let composite_canvas = ui.add(
        side_panel,
        Canvas::new()
            .accessible_name("Composite Preview")
            .accessible_description("All visible layers combined")
            .bounds(8, 272, 220, 54),
    );
    let colour_label = ui.add(
        side_panel,
        Label::new("Colour")
            .show_accel_char(false)
            .bounds(8, 330, 220, 14),
    );
    let palette_mouse = doc_key.clone();
    let palette_key = doc_key.clone();
    let palette_canvas = ui.add(
        side_panel,
        Canvas::new()
            .focusable(true)
            .accessible_name("Colour Palette")
            .accessible_description("Click a swatch to choose the paint colour; arrow keys move through the palette; double-click for more colours.")
            .bounds(8, 348, 220, 54)
            .on_mouse(move |event| match event.kind {
                MouseKind::Down(MouseButton::Left) => {
                    Some(Msg::Paint(PaintMsg::PaletteMouse {
                        doc: palette_mouse.clone(),
                        event,
                    }))
                }
                _ => None,
            })
            .on_key(move |event| {
                if !event.pressed {
                    return None;
                }
                let modifiers = event.modifiers;
                if modifiers.alt || modifiers.logo {
                    return None;
                }
                match event.key {
                    bevel::Key::Left
                    | bevel::Key::Right
                    | bevel::Key::Up
                    | bevel::Key::Down
                    | bevel::Key::Space
                    | bevel::Key::Enter
                        if !modifiers.ctrl =>
                    {
                        Some(Msg::Paint(PaintMsg::PaletteKey {
                            doc: palette_key.clone(),
                            event: event.clone(),
                        }))
                    }
                    bevel::Key::Char(c)
                        if !modifiers.ctrl && is_paint_shortcut_char(c) =>
                    {
                        Some(Msg::Paint(PaintMsg::Key {
                            doc: palette_key.clone(),
                            event: event.clone(),
                        }))
                    }
                    _ => None,
                }
            }),
    );
    let current_swatch = ui.add(
        side_panel,
        Canvas::new()
            .accessible_name("Current Colour")
            .accessible_description("The colour the painting tools use")
            .bounds(8, 406, 22, 22),
    );
    let hex_edit = ui.add(
        side_panel,
        Edit::new("#ff0000")
            .max_length(7)
            .placeholder("#rrggbb")
            .accessible_name("Hex Colour")
            .hint("Type a colour as #rrggbb")
            .bounds(34, 406, 76, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Paint(PaintMsg::HexChanged {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let more_button = ui.add(
        side_panel,
        Button::new("More Colours\u{2026}")
            .hint("Choose any colour in the colour dialog")
            .bounds(114, 406, 106, 22)
            .on_click(Msg::Paint(PaintMsg::MoreColours {
                doc: doc_key.clone(),
            })),
    );
    let default_colour = PALETTE[9];
    let mut document = GfxPaintDocument {
        file: file.to_owned(),
        entry_id,
        title,
        layers: Vec::new(),
        selected: 0,
        key: PaintKey::Black,
        key_ready: false,
        tool: PaintTool::Pencil,
        brush_size: 1,
        color: default_colour,
        recent: vec![default_colour],
        zoom: 1,
        hover: None,
        focus: None,
        pending_focus_scroll: false,
        pending_fit: true,
        view_size: (0, 0),
        canvas_view_size: (0, 0),
        layer_list_width: 210,
        buttons: PaintButtons {
            tools: tool_buttons,
            undo,
            redo,
            zoom_in: zoom_in.unwrap_or(undo),
            zoom_out: zoom_out.unwrap_or(undo),
            zoom_fit: zoom_fit.unwrap_or(undo),
            zoom_actual: zoom_actual.unwrap_or(undo),
            clear: clear.unwrap_or(undo),
        },
        brush_spin,
        info_label,
        hover_label,
        canvas,
        scroll,
        layers_canvas,
        layers_scroll,
        layers_label,
        composite_label,
        composite_canvas,
        colour_label,
        palette_canvas,
        current_swatch,
        hex_edit,
        more_button,
        preview,
        canvas_host,
        side_panel,
        display_cache: None,
        composite_cache: None,
        composite_dirty: true,
        checker_cache: None,
        iso_ground: None,
        drag: None,
    };
    reload_paint_document(ui, &mut document, project, root, source);
    (panel, document)
}

impl App {
    /// Opens the paint canvas for one graphics entry, optionally selecting a
    /// sheet frame's resource layer and outlining its rectangle.
    pub(crate) fn open_gfx_paint(
        &mut self,
        ui: &mut Ui<Msg>,
        file: &str,
        entry_id: u32,
        focus_resource: Option<u32>,
        focus_frame: Option<SheetRect>,
    ) {
        let key = DocKey::GfxPaint {
            file: file.to_owned(),
            id: entry_id,
        };
        self.open_document(key.clone(), ui);
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.key == key)
        else {
            return;
        };
        {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let Some(source) = self.bitmaps.as_ref() else {
                return;
            };
            let Some(paint) = self.documents[index].paint.as_mut() else {
                return;
            };
            if let Some(resource) = focus_resource {
                paint.focus = focus_frame.map(|rect| (resource, rect));
                if let Some(layer_index) = paint
                    .layers
                    .iter()
                    .position(|layer| layer.resource == resource)
                {
                    if paint.selected != layer_index {
                        paint.selected = layer_index;
                        paint.display_cache = None;
                        paint.hover = None;
                        ui[paint.scroll].scroll_to(Point::new(0, 0));
                    }
                    paint.pending_focus_scroll = focus_frame.is_some();
                }
            }
            refresh_paint_ui(ui, paint, &open.project, source);
            if paint.pending_focus_scroll && paint.view_size.0 > 0 {
                paint.pending_focus_scroll = false;
                scroll_to_focus(ui, paint);
            }
            ensure_layer_visible(ui, paint);
            let canvas = paint.canvas;
            ui.focus(canvas);
        }
    }

    fn open_paint_colour_dialog(&mut self, ui: &mut Ui<Msg>, key: &DocKey, color: [u8; 3]) {
        if self
            .paint_color_form
            .is_some_and(|form| ui.form_rect(form).is_some())
        {
            return;
        }
        let doc = key.clone();
        let initial = bevel::Color::new(color[0], color[1], color[2], 255);
        let form = ui.color_dialog(self.form, initial, move |picked| {
            Msg::Paint(PaintMsg::ColorPicked {
                doc: doc.clone(),
                color: [picked.r, picked.g, picked.b],
            })
        });
        self.paint_color_form = Some(form);
    }

    /// Dispatches messages from the graphics paint canvas document.
    pub(crate) fn handle_paint_message(&mut self, ui: &mut Ui<Msg>, message: PaintMsg) {
        match message {
            PaintMsg::Tool { doc, tool } => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    paint.tool = tool;
                    update_paint_buttons(ui, paint);
                }
                status::set_message(ui, self.status, format!("{} selected", tool.caption()));
            }
            PaintMsg::BrushSize { doc, size } => {
                let size = size.clamp(1, MAX_BRUSH) as u8;
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    paint.brush_size = size;
                    update_paint_buttons(ui, paint);
                }
                status::set_message(ui, self.status, format!("Brush size {size}"));
            }
            PaintMsg::Action { doc, action } => match action {
                PaintAction::ClearLayer => {
                    let mut commit = None;
                    if let Some(paint) = paint_doc_mut(&mut self.documents, &doc)
                        && let Some(layer) = paint.layers.get(paint.selected)
                    {
                        let before = layer.image.clone();
                        let mut after = before.clone();
                        if gfx_paint::clear_image(&mut after, paint.key) && before != after {
                            commit = Some((paint.selected, before, after, "Cleared layer"));
                        }
                    }
                    if let Some((layer, before, after, verb)) = commit {
                        commit_layer_image(self, ui, &doc, layer, &before, &after, verb);
                    } else {
                        status::set_message(ui, self.status, "The layer is already clear");
                    }
                }
                action => {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    let project = &open.project;
                    let Some(paint) = paint_doc_mut(&mut self.documents, &doc) else {
                        return;
                    };
                    match action {
                        PaintAction::ZoomIn => zoom_step(paint, 1),
                        PaintAction::ZoomOut => zoom_step(paint, -1),
                        PaintAction::ZoomFit => {
                            paint.zoom =
                                fit_zoom(paint, paint.canvas_view_size.0, paint.canvas_view_size.1);
                            ui[paint.scroll].scroll_to(Point::new(0, 0));
                        }
                        PaintAction::ZoomActual => {
                            paint.zoom = 1;
                            ui[paint.scroll].scroll_to(Point::new(0, 0));
                        }
                        PaintAction::ClearLayer => {}
                    }
                    draw_paint_canvas(ui, paint);
                    update_paint_labels(ui, paint, project);
                    update_paint_buttons(ui, paint);
                    let zoom = paint.zoom.saturating_mul(100);
                    status::set_message(ui, self.status, format!("Zoom {zoom}%"));
                }
            },
            PaintMsg::HexChanged { doc, text } => {
                if let Some(color) = parse_hex_colour(&text)
                    && let Some(paint) = paint_doc_mut(&mut self.documents, &doc)
                {
                    set_colour(ui, paint, color, true);
                }
            }
            PaintMsg::MoreColours { doc } => {
                let Some(color) = paint_doc_ref(&self.documents, &doc).map(|paint| paint.color)
                else {
                    return;
                };
                self.open_paint_colour_dialog(ui, &doc, color);
            }
            PaintMsg::ColorPicked { doc, color } => {
                self.paint_color_form = None;
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    set_colour(ui, paint, color, true);
                }
                status::set_message(
                    ui,
                    self.status,
                    format!("Colour #{:02x}{:02x}{:02x}", color[0], color[1], color[2]),
                );
            }
            PaintMsg::PaletteMouse { doc, event } => {
                let mut open_dialog = None;
                if matches!(event.kind, MouseKind::Down(MouseButton::Left))
                    && let Some(paint) = paint_doc_mut(&mut self.documents, &doc)
                {
                    let chosen = match palette_hit(event.position) {
                        Some(PaletteHit::Swatch(index)) => PALETTE.get(index).copied(),
                        Some(PaletteHit::Recent(index)) => paint.recent.get(index).copied(),
                        None => None,
                    };
                    if let Some(color) = chosen {
                        set_colour(ui, paint, color, true);
                        if event.clicks >= 2 {
                            open_dialog = Some(color);
                        }
                    }
                }
                if let Some(color) = open_dialog {
                    self.open_paint_colour_dialog(ui, &doc, color);
                } else if let Some(paint) = paint_doc_ref(&self.documents, &doc) {
                    let color = paint.color;
                    status::set_message(
                        ui,
                        self.status,
                        format!("Colour #{:02x}{:02x}{:02x}", color[0], color[1], color[2]),
                    );
                }
            }
            PaintMsg::PaletteKey { doc, event } => {
                if !event.pressed {
                    return;
                }
                let Some(paint) = paint_doc_mut(&mut self.documents, &doc) else {
                    return;
                };
                let current = PALETTE
                    .iter()
                    .position(|color| *color == paint.color)
                    .unwrap_or(0);
                let mut col = (current % PALETTE_COLS) as i32;
                let mut row = (current / PALETTE_COLS) as i32;
                match event.key {
                    bevel::Key::Left => col -= 1,
                    bevel::Key::Right => col += 1,
                    bevel::Key::Up => row -= 1,
                    bevel::Key::Down => row += 1,
                    bevel::Key::Space | bevel::Key::Enter => {
                        push_recent(paint, paint.color);
                        draw_palette(ui, paint);
                        draw_current_swatch(ui, paint);
                    }
                    _ => return,
                }
                if matches!(
                    event.key,
                    bevel::Key::Left | bevel::Key::Right | bevel::Key::Up | bevel::Key::Down
                ) {
                    col = col.clamp(0, PALETTE_COLS as i32 - 1);
                    row = row.clamp(0, PALETTE_ROWS as i32 - 1);
                    let index = row as usize * PALETTE_COLS + col as usize;
                    let color = PALETTE[index];
                    set_colour(ui, paint, color, false);
                }
            }
            PaintMsg::LayerClick { doc, point } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(paint) = paint_doc_mut(&mut self.documents, &doc) else {
                    return;
                };
                let row = point.y.div_euclid(LAYER_ROW);
                if row < 0 || row as usize >= paint.layers.len() {
                    return;
                }
                let row = row as usize;
                if point.x < 18 {
                    paint.layers[row].visible = !paint.layers[row].visible;
                    paint.composite_dirty = true;
                    draw_layers_canvas(ui, paint);
                    draw_composite_canvas(ui, paint);
                    refresh_paint_preview(ui, paint, source);
                } else {
                    let old_selected = paint.selected;
                    set_layer(paint, row);
                    if paint.selected != old_selected {
                        ui[paint.scroll].scroll_to(Point::new(0, 0));
                    }
                    refresh_paint_ui(ui, paint, &open.project, source);
                    ensure_layer_visible(ui, paint);
                }
            }
            PaintMsg::LayerKey { doc, event } => {
                if !event.pressed {
                    return;
                }
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(paint) = paint_doc_mut(&mut self.documents, &doc) else {
                    return;
                };
                if paint.layers.is_empty() {
                    return;
                }
                let len = paint.layers.len();
                match event.key {
                    bevel::Key::Up => {
                        let target = paint.selected.saturating_sub(1);
                        set_layer(paint, target);
                    }
                    bevel::Key::Down => {
                        let target = (paint.selected + 1).min(len - 1);
                        set_layer(paint, target);
                    }
                    bevel::Key::Home => set_layer(paint, 0),
                    bevel::Key::End => set_layer(paint, len - 1),
                    bevel::Key::Space => {
                        let visible = paint.layers[paint.selected].visible;
                        paint.layers[paint.selected].visible = !visible;
                        paint.composite_dirty = true;
                    }
                    _ => return,
                }
                ui[paint.scroll].scroll_to(Point::new(0, 0));
                refresh_paint_ui(ui, paint, &open.project, source);
                ensure_layer_visible(ui, paint);
            }
            PaintMsg::Key { doc, event } => {
                if !event.pressed {
                    return;
                }
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(paint) = paint_doc_mut(&mut self.documents, &doc) else {
                    return;
                };
                let mut changed_zoom = false;
                let mut message: Option<String> = None;
                match event.key {
                    bevel::Key::Escape => {
                        if let Some(drag) = paint.drag.take() {
                            if let PaintDrag::Stroke { layer, before, .. } = drag {
                                if let Some(state) = paint.layers.get_mut(layer) {
                                    state.image = before;
                                }
                                if let Some(state) = paint.layers.get(layer)
                                    && let Some(source) = self.bitmaps.as_ref()
                                {
                                    source.clear_draft_image(&paint.file, state.resource);
                                }
                                invalidate_caches(paint);
                                if let Some(source) = self.bitmaps.as_ref() {
                                    refresh_paint_preview(ui, paint, source);
                                }
                            }
                            message = Some("Cancelled".to_owned());
                        }
                    }
                    bevel::Key::Char(ch) => match ch.to_ascii_lowercase() {
                        'p' => {
                            paint.tool = PaintTool::Pencil;
                            message = Some("Pencil selected".to_owned());
                        }
                        'b' => {
                            paint.tool = PaintTool::Brush;
                            message = Some("Brush selected".to_owned());
                        }
                        'e' => {
                            paint.tool = PaintTool::Eraser;
                            message = Some("Eraser selected".to_owned());
                        }
                        'f' => {
                            paint.tool = PaintTool::Fill;
                            message = Some("Fill selected".to_owned());
                        }
                        'i' => {
                            paint.tool = PaintTool::EyeDropper;
                            message = Some("Eye Dropper selected".to_owned());
                        }
                        '[' => {
                            paint.brush_size = paint.brush_size.saturating_sub(1).max(1);
                            message = Some(format!("Brush size {}", paint.brush_size));
                        }
                        ']' => {
                            paint.brush_size =
                                paint.brush_size.saturating_add(1).min(MAX_BRUSH as u8);
                            message = Some(format!("Brush size {}", paint.brush_size));
                        }
                        '+' | '=' => {
                            zoom_step(paint, 1);
                            changed_zoom = true;
                            message = Some(format!("Zoom {}%", paint.zoom.saturating_mul(100)));
                        }
                        '-' | '_' => {
                            zoom_step(paint, -1);
                            changed_zoom = true;
                            message = Some(format!("Zoom {}%", paint.zoom.saturating_mul(100)));
                        }
                        _ => {}
                    },
                    _ => {}
                }
                if changed_zoom {
                    draw_paint_canvas(ui, paint);
                    update_paint_labels(ui, paint, &open.project);
                } else {
                    update_paint_buttons(ui, paint);
                    draw_paint_canvas(ui, paint);
                    update_paint_labels(ui, paint, &open.project);
                    draw_composite_canvas(ui, paint);
                }
                if let Some(message) = message {
                    status::set_message(ui, self.status, message);
                }
            }
            PaintMsg::Resize { doc, width, height } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(paint) = paint_doc_mut(&mut self.documents, &doc) else {
                    return;
                };
                layout_paint_document(ui, paint, width, height);
                update_paint_labels(ui, paint, &open.project);
                update_paint_buttons(ui, paint);
            }
            PaintMsg::Mouse { doc, event } => {
                let mut commit: Option<(usize, Rgba8Image, Rgba8Image, &'static str)> = None;
                let mut picked: Option<[u8; 3]> = None;
                let mut picked_transparent = false;
                let mut clear_draft: Option<u32> = None;
                let source = self.bitmaps.clone();
                {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    let project = &open.project;
                    let Some(source) = source.as_ref() else {
                        return;
                    };
                    let Some(paint) = self
                        .documents
                        .iter_mut()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.paint.as_mut())
                    else {
                        return;
                    };
                    match event.kind {
                        MouseKind::Enter | MouseKind::Move => {
                            let (ix, iy) = image_point(paint, event.position);
                            let new_hover = inside_image(paint, ix, iy).then_some((ix, iy));
                            let hover_changed = paint.hover != new_hover;
                            paint.hover = new_hover;
                            match paint.drag.take() {
                                Some(PaintDrag::Stroke {
                                    layer,
                                    before,
                                    last,
                                    size,
                                    ink,
                                }) => {
                                    let mut draft = None;
                                    if let Some(state) = paint.layers.get_mut(layer) {
                                        gfx_paint::stroke(
                                            &mut state.image,
                                            last,
                                            (ix, iy),
                                            size,
                                            ink,
                                            paint.key,
                                        );
                                        draft = Some(state.image.clone());
                                    }
                                    if let Some(image) = draft {
                                        update_paint_draft(source, paint, layer, &image);
                                    }
                                    paint.drag = Some(PaintDrag::Stroke {
                                        layer,
                                        before,
                                        last: (ix, iy),
                                        size,
                                        ink,
                                    });
                                    paint.display_cache = None;
                                    paint.composite_dirty = true;
                                    draw_paint_canvas(ui, paint);
                                    update_paint_labels(ui, paint, project);
                                    draw_composite_canvas(ui, paint);
                                    refresh_paint_preview(ui, paint, source);
                                }
                                Some(PaintDrag::Pan {
                                    start_scroll,
                                    start_local,
                                    delta,
                                }) => {
                                    let new_delta = Point::new(
                                        delta.x + event.position.x - start_local.x,
                                        delta.y + event.position.y - start_local.y,
                                    );
                                    let target = Point::new(
                                        start_scroll.x - new_delta.x,
                                        start_scroll.y - new_delta.y,
                                    );
                                    ui[paint.scroll].scroll_to(target);
                                    paint.drag = Some(PaintDrag::Pan {
                                        start_scroll,
                                        start_local,
                                        delta: new_delta,
                                    });
                                }
                                other => paint.drag = other,
                            }
                            if hover_changed && paint.drag.is_none() {
                                draw_paint_canvas(ui, paint);
                                update_paint_labels(ui, paint, project);
                            }
                        }
                        MouseKind::Leave => {
                            paint.hover = None;
                            draw_paint_canvas(ui, paint);
                            update_paint_labels(ui, paint, project);
                        }
                        MouseKind::Down(MouseButton::Left) => {
                            let (ix, iy) = image_point(paint, event.position);
                            let inside = inside_image(paint, ix, iy);
                            paint.hover = inside.then_some((ix, iy));
                            let tool = paint.tool;
                            match tool {
                                PaintTool::Pencil | PaintTool::Brush | PaintTool::Eraser
                                    if inside =>
                                {
                                    let layer_index = paint.selected;
                                    let size = if tool == PaintTool::Pencil {
                                        1
                                    } else {
                                        paint.brush_size.max(1)
                                    };
                                    let ink = if tool == PaintTool::Eraser {
                                        PaintInk::Erase
                                    } else {
                                        PaintInk::Color(paint.color)
                                    };
                                    let mut draft = None;
                                    if let Some(state) = paint.layers.get_mut(layer_index) {
                                        let before = state.image.clone();
                                        let _ = gfx_paint::stamp(
                                            &mut state.image,
                                            ix,
                                            iy,
                                            size,
                                            ink,
                                            paint.key,
                                        );
                                        draft = Some(state.image.clone());
                                        paint.drag = Some(PaintDrag::Stroke {
                                            layer: layer_index,
                                            before,
                                            last: (ix, iy),
                                            size,
                                            ink,
                                        });
                                        paint.display_cache = None;
                                        paint.composite_dirty = true;
                                    }
                                    if let Some(image) = draft {
                                        update_paint_draft(source, paint, layer_index, &image);
                                        draw_composite_canvas(ui, paint);
                                        refresh_paint_preview(ui, paint, source);
                                    }
                                }
                                PaintTool::Fill if inside => {
                                    if let Some(state) = paint.layers.get_mut(paint.selected) {
                                        let before = state.image.clone();
                                        let mut after = before.clone();
                                        if gfx_paint::flood_fill(
                                            &mut after,
                                            ix,
                                            iy,
                                            PaintInk::Color(paint.color),
                                            paint.key,
                                        ) && before != after
                                        {
                                            state.image = after.clone();
                                            paint.display_cache = None;
                                            paint.composite_dirty = true;
                                            commit = Some((
                                                paint.selected,
                                                before,
                                                after,
                                                "Filled layer",
                                            ));
                                        }
                                    }
                                }
                                PaintTool::EyeDropper if inside => {
                                    if let Some(state) = paint.layers.get(paint.selected) {
                                        match gfx_paint::pick_pixel(&state.image, ix, iy, paint.key)
                                        {
                                            PickedPixel::Color(rgb) => {
                                                set_colour(ui, paint, rgb, true);
                                                picked = Some(rgb);
                                            }
                                            PickedPixel::Transparent => {
                                                picked_transparent = true;
                                            }
                                            PickedPixel::Outside => {}
                                        }
                                    }
                                }
                                _ => {}
                            }
                            draw_paint_canvas(ui, paint);
                            update_paint_labels(ui, paint, project);
                        }
                        MouseKind::Down(MouseButton::Middle) => {
                            let start_scroll = ui[paint.scroll].position();
                            paint.drag = Some(PaintDrag::Pan {
                                start_scroll,
                                start_local: event.position,
                                delta: Point::new(0, 0),
                            });
                        }
                        MouseKind::Up(MouseButton::Left) => {
                            if let Some(PaintDrag::Stroke {
                                layer,
                                before,
                                last: _,
                                size: _,
                                ink: _,
                            }) = paint.drag.take()
                                && let Some(state) = paint.layers.get(layer)
                            {
                                let after = state.image.clone();
                                if before != after {
                                    commit = Some((layer, before, after, "Painted"));
                                } else {
                                    clear_draft = Some(state.resource);
                                }
                            }
                            draw_paint_canvas(ui, paint);
                            update_paint_labels(ui, paint, project);
                        }
                        MouseKind::Up(MouseButton::Middle) => {
                            if matches!(paint.drag, Some(PaintDrag::Pan { .. })) {
                                paint.drag = None;
                            }
                        }
                        MouseKind::Wheel(lines) if event.modifiers.ctrl && lines != 0 => {
                            zoom_step(paint, if lines > 0 { 1 } else { -1 });
                            draw_paint_canvas(ui, paint);
                            update_paint_labels(ui, paint, project);
                            update_paint_buttons(ui, paint);
                            status::set_message(
                                ui,
                                self.status,
                                format!("Zoom {}%", paint.zoom.saturating_mul(100)),
                            );
                        }
                        MouseKind::WheelPixels { y, .. }
                            if event.modifiers.ctrl && y.abs() > 0.01 =>
                        {
                            zoom_step(paint, if y > 0.0 { 1 } else { -1 });
                            draw_paint_canvas(ui, paint);
                            update_paint_labels(ui, paint, project);
                            update_paint_buttons(ui, paint);
                        }
                        MouseKind::Zoom { delta, .. }
                            if event.modifiers.ctrl && delta.abs() > 0.01 =>
                        {
                            zoom_step(paint, if delta > 0.0 { 1 } else { -1 });
                            draw_paint_canvas(ui, paint);
                            update_paint_labels(ui, paint, project);
                            update_paint_buttons(ui, paint);
                        }
                        _ => {}
                    }
                }
                if let Some(rgb) = picked {
                    status::set_message(
                        ui,
                        self.status,
                        format!("Picked #{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]),
                    );
                } else if picked_transparent {
                    status::set_message(ui, self.status, "Picked transparent pixel");
                }
                if let Some(resource) = clear_draft
                    && let Some(source) = self.bitmaps.as_ref()
                {
                    let file = {
                        let Some(paint) = paint_doc_ref(&self.documents, &doc) else {
                            return;
                        };
                        paint.file.clone()
                    };
                    source.clear_draft_image(&file, resource);
                }
                if let Some((layer, before, after, verb)) = commit {
                    commit_layer_image(self, ui, &doc, layer, &before, &after, verb);
                }
            }
        }
    }
}

fn prepare_paint_commit(
    app: &App,
    key: &DocKey,
    layer_index: usize,
) -> Result<(String, u32, eostudio_egf::bitmap::BitmapFormat, Vec<u8>), String> {
    let Some(open) = app.open.as_ref() else {
        return Err("No project open".to_owned());
    };
    let root = open.path.to_string_lossy().into_owned();
    let Some(paint) = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.paint.as_ref())
    else {
        return Err("The paint document is not open".to_owned());
    };
    let Some(layer) = paint.layers.get(layer_index) else {
        return Err("The selected layer no longer exists".to_owned());
    };
    let file = paint.file.clone();
    let resource = layer.resource;
    let Some(format) = open.project.gfx_format(&file, resource).cloned() else {
        return Err("The bitmap has no stored format".to_owned());
    };
    let before_png = open
        .project
        .gfx_png_bytes(&NativeFs, &root, &file, resource)
        .map_err(|error| format!("Could not read the bitmap: {error}"))?;
    Ok((file, resource, format, before_png))
}

fn commit_layer_image(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    layer_index: usize,
    before: &Rgba8Image,
    after: &Rgba8Image,
    verb: &str,
) -> bool {
    if before == after {
        return false;
    }
    let (file, resource, format, before_png) = match prepare_paint_commit(app, key, layer_index) {
        Ok(prepared) => prepared,
        Err(message) => {
            status::set_message(ui, app.status, "Could not paint the bitmap");
            app.show_gfx_error(ui, "Graphics Error", &message);
            return false;
        }
    };
    let after_png = match encode_png(after) {
        Ok(png) => png,
        Err(error) => {
            app.show_gfx_error(
                ui,
                "Graphics Error",
                &format!("Could not encode PNG: {error}"),
            );
            return false;
        }
    };
    let command = Command::SetGfxBitmap {
        file,
        id: resource,
        before: Some(GfxSnapshot {
            png: before_png,
            format: format.clone(),
        }),
        after: Some(GfxSnapshot {
            png: after_png,
            format,
        }),
    };
    match app.execute_command(ui, key, command, false) {
        Ok(()) => {
            status::set_message(ui, app.status, verb.to_owned());
            true
        }
        Err(error) => {
            app.show_gfx_error(ui, "Graphics Error", &error);
            false
        }
    }
}
