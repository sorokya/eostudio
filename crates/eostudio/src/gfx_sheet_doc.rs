//! Frame grid document for sheet graphics (fb5-sheets).
//!
//! A sheet entry's frames are shown as a zoomable grid of cells with their
//! client role captions, beside an in-game animation preview. Edits replace,
//! clear or move frame pixels; the underlying resource bitmap is rebuilt
//! deterministically from the sliced frames and saved through one project
//! command (one undo step).

use std::collections::{BTreeMap, BTreeSet};

use bevel::{
    Align, Anchors, Bevel, Button, Canvas, ColorRole, DockHost, DockPanel, Handle, Image,
    MouseButton, MouseKind, Panel, Point, Rect, ScrollBox, ScrollZoom, ScrollZoomAction, Ui,
    Viewport,
};
use eostudio_core::edit::GfxSnapshot;
use eostudio_core::gfx_lib::{self, GfxEntry, SheetKind};
use eostudio_core::gfx_sheet::{self, FrameFit, SheetFrame, SheetRect, SheetRole, slice_frames};
use eostudio_core::project::{FsError, Project, ProjectError};
use eostudio_egf::bitmap::Rgba8Image;
use eostudio_egf::png::encode_png;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{
    BitmapRef, BitmapSource, Camera, CharacterAction, Clock, Direction, NpcAction,
    effect_timing_with, npc_frame_for_with,
};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::dialogs::{
    self, GfxDialog, GfxFilePick, GfxFilePurpose, GfxFolderPick, GfxSheetFolderPurpose,
};
use crate::display;
use crate::documents::DocKey;
use crate::gfx_doc::GfxDocKind;
use crate::gfx_preview;
use crate::msg::{GfxMsg, GfxSheetAction, Msg};
use crate::shell::status;

/// Plain-language reason an unreadable sheet bitmap could not be loaded.
fn gfx_read_reason(error: &ProjectError) -> &'static str {
    match error {
        ProjectError::Fs(FsError::NotFound { .. }) => "the image file is missing",
        ProjectError::Fs(_) => "the image file could not be opened",
        ProjectError::Parse { message, .. } if message.contains("unknown graphics bitmap") => {
            "the sheet image is missing from the project"
        }
        ProjectError::Parse { .. } => "the image is damaged or not a valid PNG image",
        _ => "the image could not be read",
    }
}

pub const SHEET_SIDEBAR_WIDTH: i32 = 236;
pub const SHEET_PREVIEW_SIZE: (i32, i32) = (220, 200);
const ZOOM_LEVELS: [u32; 8] = [25, 50, 75, 100, 150, 200, 300, 400];

/// `(x, y, width, height)` of one frame cell in canvas coordinates.
pub type SheetCellRect = (i32, i32, i32, i32);

/// One frame-grid document's state.
#[derive(Debug)]
pub struct GfxSheetDocument {
    pub file: String,
    pub entry_id: u32,
    /// Plain tab/header title (`Goat — NPC graphic`, `NPC graphic 1`).
    pub title: String,
    pub frames: Vec<SheetFrame>,
    /// Keyed, display-ready frame images (transparent client colour key).
    pub images: Vec<Option<Image>>,
    /// Selected frame indices in ascending order.
    pub selected: BTreeSet<usize>,
    /// Current keyboard/cursor frame.
    pub current: Option<usize>,
    anchor: Option<usize>,
    hovered: Option<usize>,
    pub zoom: u32,
    pub canvas: Handle<Canvas<Msg>>,
    pub scroll: Handle<ScrollBox>,
    pub preview: Handle<Viewport<Msg, SceneViewport>>,
    pub info: Handle<bevel::Label>,
    pub frame_label: Handle<bevel::Label>,
    pub selected_label: Handle<bevel::Label>,
    pub buttons: SheetButtons,
    pub animate: bool,
    pub clock: Clock,
    pub columns: usize,
    /// Cell rectangles in canvas coordinates: `(x, y, width, height)`.
    pub cell_rects: Vec<SheetCellRect>,
    pub content_size: (i32, i32),
    pub grid_size: (i32, i32),
    gesture: ScrollZoom,
    preview_view: crate::preview_view::PreviewView,
    pub entry_resources: Vec<u32>,
    pub iso_ground: Option<BitmapRef>,
    preview_animating: bool,
    side_panel: Option<Handle<Panel>>,
    grid_host: Option<Handle<Panel>>,
    hint_label: Option<Handle<bevel::Label>>,
}

/// Toolbar button handles of a frame-grid document.
#[derive(Debug)]
pub struct SheetButtons {
    pub replace: Handle<Button<Msg>>,
    pub export_frames: Handle<Button<Msg>>,
    pub export_sheet: Handle<Button<Msg>>,
    pub clear: Handle<Button<Msg>>,
    pub move_left: Handle<Button<Msg>>,
    pub move_right: Handle<Button<Msg>>,
    pub animate: Handle<Button<Msg>>,
    pub zoom_in: Handle<Button<Msg>>,
    pub zoom_out: Handle<Button<Msg>>,
}

/// A replacement image waiting for the user's Scale/Crop/Pad choice.
#[derive(Debug)]
pub(crate) struct SheetPendingFit {
    pub doc: DocKey,
    pub frames: Vec<usize>,
    pub image: Rgba8Image,
}

fn cell_for_frame(doc: &GfxSheetDocument, index: usize) -> Option<SheetCellRect> {
    doc.cell_rects.get(index).copied()
}

fn hit_frame(doc: &GfxSheetDocument, point: Point) -> Option<usize> {
    for (index, (x, y, w, h)) in doc.cell_rects.iter().enumerate() {
        if point.x >= *x
            && point.y >= *y
            && point.x < x.saturating_add(*w)
            && point.y < y.saturating_add(*h)
        {
            return Some(index);
        }
    }
    None
}

fn selected_indices(doc: &GfxSheetDocument) -> Vec<usize> {
    doc.selected
        .iter()
        .copied()
        .filter(|index| *index < doc.frames.len())
        .collect()
}

fn is_hat_file(file: &str) -> bool {
    gfx_lib::library_info(file).and_then(|info| info.sheet_kind()) == Some(SheetKind::Hat)
}

fn pixel_at(image: &Rgba8Image, x: u32, y: u32) -> Option<[u8; 4]> {
    if x >= image.width || y >= image.height {
        return None;
    }
    let at = ((y * image.width + x) * 4) as usize;
    image
        .pixels
        .get(at..at + 4)
        .map(|p| [p[0], p[1], p[2], p[3]])
}

/// The client colour key for a hat bitmap is its own pixel `(1, 32)`
/// (`K/Gfx_player.cpp:131,150`, `K/Gfxtransfers.cpp:49-59`); other sprites use
/// pure black (`K/Gfx_player.cpp:92,112,130,150`), and the interface
/// libraries are drawn unkeyed (`docs/rendering/actors.md` §0.1).
fn resource_hat_key(image: &Rgba8Image) -> [u8; 3] {
    pixel_at(image, 1, 32)
        .map(|p| [p[0], p[1], p[2]])
        .unwrap_or([0, 0, 0])
}

fn to_egf_image(image: &eostudio_render::Rgba8) -> Rgba8Image {
    Rgba8Image {
        width: image.width,
        height: image.height,
        pixels: image.pixels.clone(),
    }
}

fn frame_display_image(
    resource: &Rgba8Image,
    rect: SheetRect,
    file: &str,
    resource_id: u32,
) -> Option<Image> {
    let mut slice = gfx_sheet::slice_image(resource, rect)?;
    let keyed = gfx_lib::resource_uses_black_key(file, resource_id);
    let hat_key = if keyed && is_hat_file(file) {
        Some(resource_hat_key(resource))
    } else {
        None
    };
    let backdrop = gfx_lib::graphic_backdrop(file, resource_id, None);
    let background = gfx_lib::CLIENT_BACKGROUND;
    for pixel in slice.pixels.as_chunks_mut::<4>().0 {
        let is_key = keyed
            && ((pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0)
                || hat_key.is_some_and(|key| key != [0, 0, 0] && pixel[..3] == key));
        if is_key {
            match backdrop {
                gfx_lib::GraphicBackdrop::SeeThrough => pixel.copy_from_slice(&[0, 0, 0, 0]),
                gfx_lib::GraphicBackdrop::NearBlack => {
                    pixel.copy_from_slice(&[background[0], background[1], background[2], 255])
                }
            }
        } else {
            pixel[3] = 255;
        }
    }
    Image::from_rgba(slice.width, slice.height, slice.pixels).ok()
}

fn normalize_replacement(file: &str, image: &mut Rgba8Image, original_frame: Option<&Rgba8Image>) {
    if gfx_lib::is_interface_library(file) {
        for pixel in image.pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        return;
    }
    let key = if is_hat_file(file) {
        let own = pixel_at(image, 1, 32)
            .filter(|p| p[3] != 0)
            .map(|p| [p[0], p[1], p[2]]);
        let original =
            original_frame.and_then(|frame| pixel_at(frame, 1, 32).map(|p| [p[0], p[1], p[2]]));
        own.or(original).unwrap_or([0, 0, 0])
    } else {
        [0, 0, 0]
    };
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        if pixel[3] != 255 {
            pixel.copy_from_slice(&[key[0], key[1], key[2], 255]);
        } else {
            pixel[3] = 255;
        }
    }
}

fn ellipsized(ui: &Ui<Msg>, text: &str, width: i32) -> String {
    if ui.text_size(text, false).width <= width {
        return text.to_owned();
    }
    let dots = "\u{2026}";
    let dots_w = ui.text_size(dots, false).width;
    let mut out = String::new();
    for ch in text.chars() {
        let mut probe = out.clone();
        probe.push(ch);
        if ui.text_size(&probe, false).width + dots_w > width {
            break;
        }
        out = probe;
    }
    out.push_str(dots);
    out
}

fn grid_geometry(
    ui: &Ui<Msg>,
    frames: &[SheetFrame],
    zoom: u32,
    grid_size: (i32, i32),
) -> (usize, Vec<SheetCellRect>, (i32, i32)) {
    let n = frames.len();
    if n == 0 {
        return (1, Vec::new(), (grid_size.0.max(80), grid_size.1.max(80)));
    }
    let max_w = frames
        .iter()
        .map(|frame| frame.rect.width)
        .max()
        .unwrap_or(1);
    let max_h = frames
        .iter()
        .map(|frame| frame.rect.height)
        .max()
        .unwrap_or(1);
    let max_caption = frames
        .iter()
        .map(|frame| ui.text_size(&frame.caption, false).width)
        .max()
        .unwrap_or(0);
    let scale = |v: u32| -> i32 { ((u64::from(v) * u64::from(zoom)) / 100).max(1) as i32 };
    let cell_w = (scale(max_w) + 20).max(max_caption + 16).max(56);
    let cell_h = (scale(max_h) + 20 + 18).max(52);
    let cols = (((grid_size.0.max(80) - 8) / cell_w.max(1)).max(1)) as usize;
    let rows = n.div_ceil(cols);
    let content_w = (cols as i32 * cell_w + 8).max(16);
    let content_h = (rows as i32 * cell_h + 8).max(16);
    let mut rects = Vec::with_capacity(n);
    for index in 0..n {
        let col = (index % cols) as i32;
        let row = (index / cols) as i32;
        rects.push((4 + col * cell_w, 4 + row * cell_h, cell_w - 1, cell_h - 1));
    }
    (cols, rects, (content_w, content_h))
}

fn draw_canvas(ui: &mut Ui<Msg>, doc: &GfxSheetDocument) {
    let scheme = ui.scheme().clone();
    let cell_rects = doc.cell_rects.clone();
    let images = doc.images.clone();
    let captions: Vec<String> = doc
        .frames
        .iter()
        .enumerate()
        .map(|(index, frame)| {
            let width = doc
                .cell_rects
                .get(index)
                .map(|(_, _, w, _)| (*w - 8).max(1))
                .unwrap_or(80);
            ellipsized(ui, &frame.caption, width)
        })
        .collect();
    let selected = doc.selected.clone();
    let current = doc.current;
    let hovered = doc.hovered;
    let zoom = doc.zoom;
    let content = doc.content_size;
    let canvas = doc.canvas;
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, content.0.max(1), content.1.max(1));
        d.fill_rect(full, scheme.button_face);
        if cell_rects.is_empty() {
            d.text(
                Point::new(12, 12),
                "No frames in this sheet.",
                scheme.gray_text,
            );
            return;
        }
        for (index, (x, y, w, h)) in cell_rects.iter().enumerate() {
            let cell = Rect::new(*x, *y, *w, *h);
            let is_selected = selected.contains(&index);
            if is_selected {
                d.fill_rect(cell, scheme.highlight);
            } else {
                d.fill_rect(cell, scheme.window);
            }
            let caption_h = 18;
            let image_area_h = (*h - caption_h).max(1);
            if !is_selected {
                d.fill_rect(
                    Rect::new(*x, *y + image_area_h, *w, caption_h),
                    scheme.button_face,
                );
            }
            if let Some(Some(image)) = images.get(index) {
                let iw = ((image.width() as i64 * i64::from(zoom)) / 100).max(1) as i32;
                let ih = ((image.height() as i64 * i64::from(zoom)) / 100).max(1) as i32;
                let iw = iw.min((*w - 8).max(1));
                let ih = ih.min((image_area_h - 8).max(1));
                let dest = Rect::new(
                    *x + (*w - iw) / 2,
                    *y + 4 + (image_area_h - 8 - ih).max(0) / 2,
                    iw,
                    ih,
                );
                let source = Rect::new(0, 0, image.width() as i32, image.height() as i32);
                d.image_part(dest, image, source);
            }
            d.frame_rect(
                cell,
                if is_selected {
                    scheme.highlight
                } else {
                    scheme.button_shadow
                },
            );
            if hovered == Some(index) && !is_selected {
                d.frame_rect(cell.inset(1), scheme.hot_light);
            }
            if current == Some(index) {
                d.frame_rect(cell, scheme.window_frame);
                if cell.width > 4 && cell.height > 4 {
                    d.frame_rect(cell.inset(1), scheme.window_frame);
                }
            }
            let caption = captions.get(index).cloned().unwrap_or_default();
            let clip = Rect::new(*x + 2, *y + image_area_h, (*w - 4).max(1), caption_h);
            d.push_clip(clip);
            let text_color = if is_selected {
                scheme.highlight_text
            } else {
                scheme.window_text
            };
            d.text(
                Point::new(*x + 4, *y + image_area_h + 1),
                caption,
                text_color,
            );
            d.pop_clip();
        }
    });
}

/// Redraws the frame sheet with the active scheme's colors.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, doc: &GfxSheetDocument) {
    draw_canvas(ui, doc);
}

fn update_labels(ui: &mut Ui<Msg>, doc: &GfxSheetDocument, project: &Project) {
    let title = if doc.title.is_empty() {
        display::gfx_sheet_title(Some(project), &doc.file, doc.entry_id)
    } else {
        doc.title.clone()
    };
    let frame_word = if doc.frames.len() == 1 {
        "frame"
    } else {
        "frames"
    };
    ui[doc.info].set_caption(format!(
        "{title} \u{00b7} {} {frame_word} \u{00b7} {}%",
        doc.frames.len(),
        doc.zoom
    ));
    let current_resource = doc
        .frames
        .get(doc.current.unwrap_or(0))
        .map(|frame| frame.resource);
    let detail = match current_resource {
        Some(resource) => format!(
            "File {} \u{00b7} graphic {} \u{00b7} resource #{resource}",
            doc.file, doc.entry_id
        ),
        None => format!("File {} \u{00b7} graphic {}", doc.file, doc.entry_id),
    };
    ui[doc.info].set_hint(detail.clone());
    if let Some(index) = doc.current
        && let Some(frame) = doc.frames.get(index)
    {
        ui[doc.frame_label].set_caption(format!(
            "Frame {} of {}: {} \u{00b7} {} \u{00d7} {} pixels",
            index + 1,
            doc.frames.len(),
            frame.caption,
            frame.rect.width,
            frame.rect.height
        ));
    } else {
        ui[doc.frame_label].set_caption("No frame selected");
    }
    ui[doc.frame_label].set_hint(detail.clone());
    let selected = selected_indices(doc);
    let selected_caption = match selected.as_slice() {
        [] => "Select a frame to edit.".to_owned(),
        [_single] => String::new(),
        many => format!("{} frames selected", many.len()),
    };
    ui[doc.selected_label].set_caption(selected_caption);
    ui[doc.selected_label].set_hint(detail);
}

fn update_buttons(ui: &mut Ui<Msg>, doc: &GfxSheetDocument) {
    let has_selection = !doc.selected.is_empty() && !doc.frames.is_empty();
    let buttons = &doc.buttons;
    ui[buttons.replace].set_enabled(has_selection);
    ui[buttons.export_frames].set_enabled(has_selection);
    ui[buttons.export_sheet].set_enabled(!doc.frames.is_empty());
    ui[buttons.clear].set_enabled(has_selection);
    ui[buttons.move_left].set_enabled(has_selection);
    ui[buttons.move_right].set_enabled(has_selection);
    if ui[buttons.animate].is_checked() != doc.animate {
        ui[buttons.animate].set_checked(doc.animate);
    }
    ui[buttons.zoom_in].set_enabled(doc.zoom < *ZOOM_LEVELS.last().unwrap_or(&400));
    ui[buttons.zoom_out].set_enabled(doc.zoom > ZOOM_LEVELS[0]);
}

fn update_geometry(ui: &mut Ui<Msg>, doc: &mut GfxSheetDocument) {
    let (cols, rects, content) = grid_geometry(ui, &doc.frames, doc.zoom, doc.grid_size);
    doc.columns = cols;
    doc.cell_rects = rects;
    doc.content_size = content;
    let canvas = doc.canvas;
    ui[canvas].set_bounds(0, 0, content.0, content.1);
    draw_canvas(ui, doc);
}

fn ensure_current_visible(ui: &mut Ui<Msg>, doc: &GfxSheetDocument) {
    let Some(index) = doc.current else {
        return;
    };
    let Some((x, y, w, h)) = cell_for_frame(doc, index) else {
        return;
    };
    let Some(view) = ui.widget_rect(doc.scroll) else {
        return;
    };
    let visible_w = (view.width - 24).max(40);
    let visible_h = (view.height - 24).max(40);
    let pos = ui[doc.scroll].position();
    let mut nx = pos.x;
    let mut ny = pos.y;
    if x < pos.x {
        nx = x;
    } else if x + w > pos.x + visible_w {
        nx = (x + w - visible_w).max(0);
    }
    if y < pos.y {
        ny = y;
    } else if y + h > pos.y + visible_h {
        ny = (y + h - visible_h).max(0);
    }
    if nx != pos.x || ny != pos.y {
        ui[doc.scroll].scroll_to(Point::new(nx.max(0), ny.max(0)));
    }
}

fn sheet_kind_animates(doc: &GfxSheetDocument) -> bool {
    match GfxDocKind::for_library(&doc.file) {
        GfxDocKind::Npc | GfxDocKind::Paperdoll(_) | GfxDocKind::Bodies | GfxDocKind::Effect => {
            doc.animate
        }
        _ => false,
    }
}

fn effect_frame_value(
    doc: &GfxSheetDocument,
    tables: &eostudio_core::client_tables::ClientTables,
) -> u32 {
    let graphic = i64::from(doc.entry_id);
    if graphic <= 0 {
        return 0;
    }
    let Ok(effect_id) = u8::try_from(graphic - 1) else {
        return 0;
    };
    let Some(timing) = effect_timing_with(tables, effect_id) else {
        return 0;
    };
    let frames = u64::from(timing.frames.max(1));
    (doc.clock.animate_passes() % frames) as u32
}

fn preview_spec(
    doc: &GfxSheetDocument,
    tables: &eostudio_core::client_tables::ClientTables,
) -> (Direction, NpcAction, CharacterAction, u8, bool, bool) {
    let index = doc
        .current
        .filter(|index| *index < doc.frames.len())
        .or_else(|| (!doc.frames.is_empty()).then_some(0));
    let role = index
        .and_then(|index| doc.frames.get(index))
        .map(|frame| frame.role)
        .unwrap_or(SheetRole::Generic);
    let passes = doc.clock.animate_passes();
    let animated_step = if doc.animate { (passes % 4) as u8 } else { 0 };
    match role {
        SheetRole::Npc { front, offset, .. } => {
            let direction = if front {
                Direction::Down
            } else {
                Direction::Left
            };
            let action = match offset {
                0..=3 => NpcAction::Stand,
                4..=11 => NpcAction::Walk,
                12..=15 => NpcAction::Attack,
                _ => NpcAction::AltAttack,
            };
            let frame = match action {
                NpcAction::Stand => {
                    npc_frame_for_with(doc.clock, tables, i64::from(doc.entry_id), action, 0)
                        .unwrap_or(0)
                }
                _ => animated_step,
            };
            (
                direction,
                action,
                CharacterAction::Stand,
                frame,
                false,
                false,
            )
        }
        SheetRole::Paperdoll { kind, offset } => {
            let direction = if offset % 2 == 0 || matches!(offset, 0 | 2..=9) {
                if matches!(offset, 1 | 6..=9 | 11 | 14 | 15 | 17 | 19 | 21) {
                    Direction::Left
                } else {
                    Direction::Down
                }
            } else {
                Direction::Left
            };
            let (action, frame) = match kind {
                SheetKind::Hair => (CharacterAction::Stand, 0),
                _ => match offset {
                    2..=9 => (
                        CharacterAction::Walk,
                        if doc.animate {
                            animated_step
                        } else {
                            ((offset.saturating_sub(2)) % 4) as u8
                        },
                    ),
                    10 | 11 => (
                        CharacterAction::Cast,
                        if doc.animate { animated_step } else { 0 },
                    ),
                    12..=15 => {
                        let step = if offset == 12 || offset == 14 { 0 } else { 1 };
                        (
                            CharacterAction::Attack,
                            if doc.animate { animated_step } else { step },
                        )
                    }
                    16 if kind == SheetKind::Armor => (CharacterAction::SitChair, 0),
                    17 if kind == SheetKind::Armor => (CharacterAction::SitChair, 0),
                    18 if kind == SheetKind::Armor => (CharacterAction::SitFloor, 0),
                    19 if kind == SheetKind::Armor => (CharacterAction::SitFloor, 0),
                    16 => (
                        CharacterAction::Attack,
                        if doc.animate { animated_step } else { 1 },
                    ),
                    17 | 18 | 20 | 21 => (
                        CharacterAction::Ranged,
                        if doc.animate { animated_step } else { 0 },
                    ),
                    _ => (CharacterAction::Stand, 0),
                },
            };
            (direction, NpcAction::Stand, action, frame, false, false)
        }
        SheetRole::Body {
            action,
            gender,
            facing,
            ..
        } => {
            let direction = if facing == 0 {
                Direction::Down
            } else {
                Direction::Left
            };
            let (character_action, frame) = match action {
                gfx_sheet::BodyAction::Walk => (
                    CharacterAction::Walk,
                    if doc.animate { animated_step } else { 0 },
                ),
                gfx_sheet::BodyAction::Attack => (
                    CharacterAction::Attack,
                    if doc.animate { animated_step } else { 0 },
                ),
                gfx_sheet::BodyAction::Cast => (
                    CharacterAction::Cast,
                    if doc.animate { animated_step } else { 0 },
                ),
                gfx_sheet::BodyAction::ChairSit => (CharacterAction::SitChair, 0),
                gfx_sheet::BodyAction::FloorSit => (CharacterAction::SitFloor, 0),
                gfx_sheet::BodyAction::Ranged => (
                    CharacterAction::Ranged,
                    if doc.animate { animated_step } else { 0 },
                ),
                gfx_sheet::BodyAction::Stand
                | gfx_sheet::BodyAction::Face
                | gfx_sheet::BodyAction::Kind => (CharacterAction::Stand, 0),
            };
            (
                direction,
                NpcAction::Stand,
                character_action,
                frame,
                gender == 1,
                false,
            )
        }
        SheetRole::SpellIcon { frame } => (
            Direction::Down,
            NpcAction::Stand,
            CharacterAction::Stand,
            0,
            false,
            frame == 1,
        ),
        _ => (
            Direction::Down,
            NpcAction::Stand,
            CharacterAction::Stand,
            0,
            false,
            false,
        ),
    }
}

fn refresh_preview(ui: &mut Ui<Msg>, doc: &mut GfxSheetDocument, source: &AppBitmapSource) {
    let entry = GfxEntry {
        id: doc.entry_id,
        resources: if GfxDocKind::for_library(&doc.file) == GfxDocKind::Bodies {
            Vec::new()
        } else {
            doc.entry_resources.clone()
        },
    };
    let kind = GfxDocKind::for_library(&doc.file);
    let tables = source.client_tables();
    let (direction, npc_action, character_action, frame, male, hovered) =
        preview_spec(doc, &tables);
    let effect_frame = if kind == GfxDocKind::Effect {
        effect_frame_value(doc, &tables)
    } else {
        0
    };
    let scene = gfx_preview::entry_preview_scene(
        source,
        &doc.file,
        &entry,
        direction,
        npc_action,
        character_action,
        frame,
        effect_frame,
        doc.iso_ground,
        male,
        hovered,
    )
    .unwrap_or_default();
    let camera = doc.preview_view.apply(Camera::identity());
    ui[doc.preview].renderer_mut().set_scene(scene, camera);
    let animating = sheet_kind_animates(doc);
    if ui[doc.preview].is_animating() != animating {
        ui[doc.preview].set_animating(animating);
    }
    doc.preview_animating = animating;
}

/// Recomputes the frame list, keyed frame images and all dependent UI after a
/// project edit, undo/redo or external file change.
pub fn reload_sheet_document(
    ui: &mut Ui<Msg>,
    doc: &mut GfxSheetDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    let gfx = gfx_lib::library_number(&doc.file).and_then(|n| u16::try_from(n).ok());
    let stored = project.gfx_ids(&doc.file);
    let old_frames = doc.frames.clone();
    let mut frames = match gfx {
        Some(gfx) => gfx_sheet::sheet_frames(&doc.file, doc.entry_id, &stored, &|resource| {
            source.size(BitmapRef::new(gfx, resource))
        }),
        None => Vec::new(),
    };
    // An unreadable or not-yet-written bitmap has no size, so `sheet_frames` skips its
    // resources. Keep the frames we already knew for resources the project still stores, so
    // a broken file on disk does not make frames vanish or move the selection onto another
    // resource.
    let stored_set: std::collections::BTreeSet<u32> = stored.iter().copied().collect();
    let mut old_by_resource: std::collections::BTreeMap<u32, Vec<SheetFrame>> =
        std::collections::BTreeMap::new();
    for frame in old_frames {
        old_by_resource
            .entry(frame.resource)
            .or_default()
            .push(frame);
    }
    let present: std::collections::BTreeSet<u32> =
        frames.iter().map(|frame| frame.resource).collect();
    let mut reused = false;
    for (resource, old) in old_by_resource {
        if stored_set.contains(&resource) && !present.contains(&resource) {
            frames.extend(old);
            reused = true;
        }
    }
    if reused {
        frames.sort_by_key(|frame| frame.resource);
    }
    let mut images = Vec::with_capacity(frames.len());
    for frame in &frames {
        let image = gfx.and_then(|gfx| {
            let resource = source.pixels(BitmapRef::new(gfx, frame.resource))?;
            let resource = to_egf_image(resource.as_ref());
            frame_display_image(&resource, frame.rect, &doc.file, frame.resource)
        });
        images.push(image);
    }
    let old_selected: Vec<usize> = doc.selected.iter().copied().collect();
    let old_current = doc.current;
    doc.frames = frames;
    doc.images = images;
    let len = doc.frames.len();
    if len == 0 {
        doc.selected.clear();
        doc.current = None;
        doc.anchor = None;
        doc.hovered = None;
    } else {
        doc.selected = old_selected
            .into_iter()
            .filter(|index| *index < len)
            .collect();
        if doc.selected.is_empty() {
            let index = old_current.unwrap_or(0).min(len - 1);
            doc.selected.insert(index);
            doc.current = Some(index);
            doc.anchor = Some(index);
        } else {
            doc.current = old_current
                .filter(|index| *index < len)
                .or_else(|| doc.selected.iter().next().copied());
            doc.anchor = doc.current;
        }
        if let Some(hover) = doc.hovered
            && hover >= len
        {
            doc.hovered = None;
        }
    }
    let mut resources: Vec<u32> = doc.frames.iter().map(|frame| frame.resource).collect();
    resources.sort_unstable();
    resources.dedup();
    doc.entry_resources = resources;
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
    doc.title = display::gfx_sheet_title(Some(project), &doc.file, doc.entry_id);
    update_buttons(ui, doc);
    update_labels(ui, doc, project);
    update_geometry(ui, doc);
    ensure_current_visible(ui, doc);
    refresh_preview(ui, doc, source);
}

fn refresh_selection(
    ui: &mut Ui<Msg>,
    doc: &mut GfxSheetDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    update_buttons(ui, doc);
    update_labels(ui, doc, project);
    draw_canvas(ui, doc);
    ensure_current_visible(ui, doc);
    refresh_preview(ui, doc, source);
}

fn layout_sheet_document(ui: &mut Ui<Msg>, doc: &mut GfxSheetDocument, width: i32, height: i32) {
    if width <= 0 || height <= 0 {
        return;
    }
    let side_w = SHEET_SIDEBAR_WIDTH.min((width / 2).max(180)).min(width);
    let grid_w = (width - side_w).max(80);
    doc.grid_size = (grid_w, height);
    let side_x = grid_w;
    // Children of the body panel are positioned explicitly; the side panel
    // holds the preview and labels, the grid host holds the scroll box.
    if let Some(side_panel) = doc.side_panel {
        ui[side_panel].set_bounds(side_x, 0, side_w, height);
    }
    if let Some(grid_host) = doc.grid_host {
        ui[grid_host].set_bounds(0, 0, grid_w, height);
    }
    let scroll = doc.scroll;
    ui[scroll].set_bounds(0, 0, grid_w.max(80), height);
    let preview = doc.preview;
    ui[preview].set_bounds(
        8,
        10,
        (side_w - 16).max(60),
        SHEET_PREVIEW_SIZE.1.min((height / 2).max(120)),
    );
    let preview_h = SHEET_PREVIEW_SIZE.1.min((height / 2).max(120));
    ui[doc.frame_label].set_bounds(8, 10 + preview_h + 8, (side_w - 16).max(40), 34);
    ui[doc.selected_label].set_bounds(8, 10 + preview_h + 46, (side_w - 16).max(40), 34);
    if let Some(hint) = doc.hint_label {
        ui[hint].set_bounds(
            8,
            (10 + preview_h + 88).min(height - 52),
            (side_w - 16).max(40),
            44,
        );
    }
    update_geometry(ui, doc);
}

/// Builds the frame-grid document for one graphics entry.
pub fn build_gfx_sheet_document(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    file: &str,
    entry_id: u32,
    project: &Project,
    source: &AppBitmapSource,
) -> (Handle<DockPanel>, GfxSheetDocument) {
    let title = display::gfx_sheet_title(Some(project), file, entry_id);
    let doc_key = DocKey::GfxSheet {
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
            .bounds(0, 0, 0, 108),
    );
    let info = ui.add(
        toolbar,
        bevel::Label::new("")
            .show_accel_char(false)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP)
            .bounds(8, 5, 400, 15),
    );
    let mut buttons = Vec::new();
    let button_specs: [(&str, &str, i32, i32, i32, GfxSheetAction); 12] = [
        (
            "Replace\u{2026}",
            "Replace the selected frame(s) from a PNG or BMP image",
            6,
            26,
            104,
            GfxSheetAction::Replace,
        ),
        (
            "Export Frames\u{2026}",
            "Export the selected frame(s) as PNG files to a folder",
            114,
            26,
            124,
            GfxSheetAction::ExportFrames,
        ),
        (
            "Export Sheet\u{2026}",
            "Export every frame of the sheet as PNG files to a folder",
            242,
            26,
            112,
            GfxSheetAction::ExportSheet,
        ),
        (
            "Clear Frame",
            "Clear the selected frame(s) to the client's transparent color key",
            358,
            26,
            94,
            GfxSheetAction::Clear,
        ),
        (
            "Paint\u{2026}",
            "Paint the current frame on a canvas",
            458,
            26,
            76,
            GfxSheetAction::Paint,
        ),
        (
            "Move Left",
            "Swap the selected frame(s) with the previous frame",
            6,
            52,
            84,
            GfxSheetAction::MoveLeft,
        ),
        (
            "Move Right",
            "Swap the selected frame(s) with the next frame",
            94,
            52,
            84,
            GfxSheetAction::MoveRight,
        ),
        (
            "Animate",
            "Play or pause the in-game animation preview",
            182,
            52,
            80,
            GfxSheetAction::ToggleAnimate,
        ),
        (
            "Zoom In",
            "Zoom the frame grid in",
            6,
            78,
            76,
            GfxSheetAction::ZoomIn,
        ),
        (
            "Zoom Out",
            "Zoom the frame grid out",
            86,
            78,
            76,
            GfxSheetAction::ZoomOut,
        ),
        (
            "Fit",
            "Fit the frames in the grid",
            166,
            78,
            58,
            GfxSheetAction::ZoomFit,
        ),
        (
            "Actual Size",
            "Show frames at 100%",
            228,
            78,
            86,
            GfxSheetAction::ZoomActual,
        ),
    ];
    for (caption, hint, x, y, w, action) in button_specs {
        let mut button = Button::new(caption)
            .hint(hint)
            .bounds(x, y, w, 22)
            .on_click(Msg::Gfx(GfxMsg::SheetAction {
                doc: doc_key.clone(),
                action,
            }));
        if action == GfxSheetAction::ToggleAnimate {
            button = button.toggle(true).checked(true);
        }
        buttons.push(ui.add(toolbar, button));
    }
    let buttons = SheetButtons {
        replace: buttons[0],
        export_frames: buttons[1],
        export_sheet: buttons[2],
        clear: buttons[3],
        move_left: buttons[5],
        move_right: buttons[6],
        animate: buttons[7],
        zoom_in: buttons[8],
        zoom_out: buttons[9],
    };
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
                Msg::Gfx(GfxMsg::SheetResize {
                    doc: probe_key.clone(),
                    width: size.width,
                    height: size.height,
                })
            }),
    );
    let grid_host = ui.add(
        body,
        Panel::new().bevel_outer(Bevel::None).bounds(0, 0, 320, 400),
    );
    let scroll = ui.add(grid_host, ScrollBox::new().bounds(0, 0, 320, 400));
    let mouse_key = doc_key.clone();
    let key_key = doc_key.clone();
    let drop_key = doc_key.clone();
    let canvas = ui.add(
        scroll,
        Canvas::new()
            .focusable(true)
            .accessible_name("Frame grid")
            .accessible_description(format!(
                "Arrow keys move the selection; {click} selects several frames; {wheel} zooms; drop a PNG on a frame to replace it.",
                click = crate::shortcuts::command_plus("click"),
                wheel = crate::shortcuts::command_plus("wheel"),
            ))
            .bounds(0, 0, 600, 400)
            .on_mouse(move |event| match event.kind {
                MouseKind::Down(MouseButton::Left) => Some(Msg::Gfx(GfxMsg::SheetClick {
                    doc: mouse_key.clone(),
                    point: event.position,
                    toggle: event.modifiers.command(),
                    range: event.modifiers.shift,
                })),
                MouseKind::Move => Some(Msg::Gfx(GfxMsg::SheetHover {
                    doc: mouse_key.clone(),
                    point: Some(event.position),
                })),
                MouseKind::Leave => Some(Msg::Gfx(GfxMsg::SheetHover {
                    doc: mouse_key.clone(),
                    point: None,
                })),
                MouseKind::Wheel(_)
                | MouseKind::HorizontalWheel(_)
                | MouseKind::WheelPixels { .. }
                | MouseKind::Zoom { .. } => Some(Msg::Gfx(GfxMsg::SheetMouse {
                    doc: mouse_key.clone(),
                    event,
                })),
                _ => None,
            })
            .on_key(move |event| {
                if !event.pressed {
                    return None;
                }
                let modifiers = event.modifiers;
                if modifiers.alt
                    || ((modifiers.ctrl || modifiers.logo) && !modifiers.command())
                {
                    return None;
                }
                let command = modifiers.command();
                let handled = match event.key {
                    bevel::Key::Left
                    | bevel::Key::Right
                    | bevel::Key::Up
                    | bevel::Key::Down
                    | bevel::Key::Home
                    | bevel::Key::End
                        if !command => true,
                    bevel::Key::Space if !command => true,
                    bevel::Key::Char('a') if command => true,
                    _ => false,
                };
                handled.then(|| {
                    Msg::Gfx(GfxMsg::SheetKey {
                        doc: key_key.clone(),
                        event: event.clone(),
                    })
                })
            })
            .on_files_dropped_at(move |point, files| {
                Some(Msg::Gfx(GfxMsg::SheetFilesDropped {
                    doc: drop_key.clone(),
                    point,
                    files: files.to_vec(),
                }))
            }),
    );
    let side_panel = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .bounds(760, 0, SHEET_SIDEBAR_WIDTH, 400),
    );
    let frame_key = doc_key.clone();
    let preview = ui.add(
        side_panel,
        Viewport::new(SceneViewport::new(source.clone()))
            .bounds(8, 10, 220, 200)
            .animate(true)
            .on_frame(move |since| {
                Msg::Gfx(GfxMsg::SheetFrame {
                    doc: frame_key.clone(),
                    since,
                })
            })
            .on_mouse({
                let doc = doc_key.clone();
                move |event| match event.kind {
                    MouseKind::Wheel(_)
                    | MouseKind::HorizontalWheel(_)
                    | MouseKind::WheelPixels { .. }
                    | MouseKind::Zoom { .. } => Some(Msg::Gfx(GfxMsg::SheetPreviewMouse {
                        doc: doc.clone(),
                        event,
                    })),
                    _ => None,
                }
            }),
    );
    let frame_label = ui.add(
        side_panel,
        bevel::Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(8, 218, 220, 34),
    );
    let selected_label = ui.add(
        side_panel,
        bevel::Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .text_color(ColorRole::GrayText)
            .bounds(8, 256, 220, 34),
    );
    let hint_label = ui.add(
        side_panel,
        bevel::Label::new(format!(
            "Arrow keys move; {}+click selects more; drop a PNG on a frame to replace it.",
            crate::shortcuts::command_name()
        ))
        .show_accel_char(false)
        .word_wrap(true)
        .text_color(ColorRole::GrayText)
        .bounds(8, 298, 220, 44),
    );
    let mut document = GfxSheetDocument {
        file: file.to_owned(),
        entry_id,
        title,
        frames: Vec::new(),
        images: Vec::new(),
        selected: BTreeSet::new(),
        current: None,
        anchor: None,
        hovered: None,
        zoom: 100,
        canvas,
        scroll,
        preview,
        info,
        frame_label,
        selected_label,
        buttons,
        animate: true,
        clock: Clock::default(),
        columns: 1,
        cell_rects: Vec::new(),
        content_size: (600, 400),
        grid_size: (760, 500),
        gesture: ScrollZoom::new(),
        preview_view: crate::preview_view::PreviewView::new(),
        entry_resources: Vec::new(),
        iso_ground: None,
        preview_animating: false,
        side_panel: Some(side_panel),
        grid_host: Some(grid_host),
        hint_label: Some(hint_label),
    };
    reload_sheet_document(ui, &mut document, project, source);
    (panel, document)
}

fn set_zoom(ui: &mut Ui<Msg>, doc: &mut GfxSheetDocument, zoom: u32) {
    let zoom = zoom.clamp(ZOOM_LEVELS[0], *ZOOM_LEVELS.last().unwrap_or(&400));
    if doc.zoom != zoom {
        doc.zoom = zoom;
        update_geometry(ui, doc);
        ensure_current_visible(ui, doc);
    }
}

fn zoom_step(ui: &mut Ui<Msg>, doc: &mut GfxSheetDocument, delta: i32) {
    if delta == 0 {
        return;
    }
    let current = doc.zoom;
    let next = if delta > 0 {
        ZOOM_LEVELS
            .iter()
            .copied()
            .find(|level| *level > current)
            .unwrap_or(*ZOOM_LEVELS.last().unwrap_or(&400))
    } else {
        ZOOM_LEVELS
            .iter()
            .rev()
            .copied()
            .find(|level| *level < current)
            .unwrap_or(ZOOM_LEVELS[0])
    };
    set_zoom(ui, doc, next);
}

/// Zooms the frame grid one step keeping the cell (or content point) under the
/// pointer at the same viewport position.
fn zoom_step_at(ui: &mut Ui<Msg>, doc: &mut GfxSheetDocument, delta: i32, pointer: Point) {
    if delta == 0 {
        return;
    }
    let scroll_pos = ui[doc.scroll].position();
    let viewport_point = Point::new(pointer.x - scroll_pos.x, pointer.y - scroll_pos.y);
    let hit = hit_frame(doc, pointer).and_then(|index| {
        let rect = doc.cell_rects.get(index).copied()?;
        let fx = if rect.2 > 0 {
            (pointer.x - rect.0) as f32 / rect.2 as f32
        } else {
            0.5
        };
        let fy = if rect.3 > 0 {
            (pointer.y - rect.1) as f32 / rect.3 as f32
        } else {
            0.5
        };
        Some((index, fx, fy, pointer))
    });
    let old_zoom = doc.zoom;
    zoom_step(ui, doc, delta);
    if doc.zoom == old_zoom {
        return;
    }
    let target_canvas = if let Some((index, fx, fy, _)) = hit
        && let Some(rect) = doc.cell_rects.get(index).copied()
    {
        Some((
            rect.0 as f32 + fx * rect.2 as f32,
            rect.1 as f32 + fy * rect.3 as f32,
        ))
    } else {
        let scale = doc.zoom as f32 / old_zoom.max(1) as f32;
        Some((pointer.x as f32 * scale, pointer.y as f32 * scale))
    };
    if let Some((cx, cy)) = target_canvas {
        let next = Point::new(
            (cx.round() as i32 - viewport_point.x).max(0),
            (cy.round() as i32 - viewport_point.y).max(0),
        );
        ui[doc.scroll].scroll_to(next);
    }
}

fn zoom_fit(ui: &mut Ui<Msg>, doc: &mut GfxSheetDocument) {
    let mut best = ZOOM_LEVELS[0];
    for level in ZOOM_LEVELS.iter().copied().rev() {
        let (_, _, content) = grid_geometry(ui, &doc.frames, level, doc.grid_size);
        if content.0 <= doc.grid_size.0 - 16 && content.1 <= doc.grid_size.1 - 16 {
            best = level;
            break;
        }
    }
    set_zoom(ui, doc, best);
}

fn sheet_doc_ref<'a>(app: &'a App, key: &DocKey) -> Option<&'a GfxSheetDocument> {
    app.documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.sheet.as_ref())
}

fn project_doc<'a>(app: &'a mut App, key: &DocKey) -> Option<&'a mut GfxSheetDocument> {
    app.documents
        .iter_mut()
        .find(|document| &document.key == key)
        .and_then(|document| document.sheet.as_mut())
}

fn single_or_composite(
    mut commands: Vec<eostudio_core::edit::Command>,
) -> Option<eostudio_core::edit::Command> {
    match commands.len() {
        0 => None,
        1 => commands.pop(),
        _ => Some(eostudio_core::edit::Command::Composite(commands)),
    }
}

/// Applies frame edits as one project command (one undo step). Frames share
/// resources; each touched resource is rebuilt once from its sliced frames.
fn apply_frame_edits(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    mut edits: Vec<(usize, Rgba8Image)>,
    verb: &str,
) -> bool {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return false;
    };
    let root = app
        .open
        .as_ref()
        .map(|open| open.path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(doc) = project_doc(app, key) else {
        return false;
    };
    let file = doc.file.clone();
    let entry_id = doc.entry_id;
    edits.sort_by_key(|(index, _)| *index);
    let mut by_resource: BTreeMap<u32, Vec<(usize, String, SheetRect, Rgba8Image)>> =
        BTreeMap::new();
    for (index, image) in edits {
        let Some(frame) = doc.frames.get(index).cloned() else {
            app.show_gfx_error(
                ui,
                "Graphics Error",
                "That frame is no longer in this sheet, so nothing was changed.",
            );
            return false;
        };
        by_resource.entry(frame.resource).or_default().push((
            frame.slice,
            frame.caption,
            frame.rect,
            image,
        ));
    }
    let mut commands = Vec::new();
    for (resource, edits) in by_resource {
        let caption = edits
            .first()
            .map(|edit| edit.1.clone())
            .unwrap_or_else(|| "Frame".to_owned());
        let before_png = match project.gfx_png_bytes(
            &eostudio_core::project::NativeFs,
            &root,
            &file,
            resource,
        ) {
            Ok(png) => png,
            Err(error) => {
                app.show_gfx_error(
                    ui,
                    "Graphics Error",
                    &format!(
                        "Frame \"{caption}\" could not be read, so nothing was changed: {}.",
                        gfx_read_reason(&error)
                    ),
                );
                return false;
            }
        };
        let Some(format) = project.gfx_format(&file, resource).cloned() else {
            app.show_gfx_error(
                ui,
                "Graphics Error",
                &format!(
                    "Frame \"{caption}\" could not be saved, so nothing was changed: the sheet image has no stored format."
                ),
            );
            return false;
        };
        let original =
            match project.gfx_load_image(&eostudio_core::project::NativeFs, &root, &file, resource)
            {
                Ok(image) => image,
                Err(error) => {
                    app.show_gfx_error(
                        ui,
                        "Graphics Error",
                        &format!(
                            "Frame \"{caption}\" could not be read, so nothing was changed: {}.",
                            gfx_read_reason(&error)
                        ),
                    );
                    return false;
                }
            };
        let layout =
            gfx_sheet::resource_layout(&file, entry_id, resource, original.width, original.height);
        let Some(mut frames) = slice_frames(&original, &layout) else {
            app.show_gfx_error(
                ui,
                "Graphics Error",
                &format!(
                    "Frame \"{caption}\" could not be read, so nothing was changed: the sheet image does not match its frame layout."
                ),
            );
            return false;
        };
        for (slice, edit_caption, rect, mut image) in edits {
            if image.width != rect.width || image.height != rect.height {
                app.show_gfx_error(
                    ui,
                    "Graphics Error",
                    &format!(
                        "Frame \"{edit_caption}\" could not be replaced, so nothing was changed: the image is {} \u{00d7} {}, expected {} \u{00d7} {}.",
                        image.width, image.height, rect.width, rect.height
                    ),
                );
                return false;
            }
            let original_frame = frames.get(slice);
            normalize_replacement(&file, &mut image, original_frame);
            let Some(target) = frames.get_mut(slice) else {
                app.show_gfx_error(
                    ui,
                    "Graphics Error",
                    &format!(
                        "Frame \"{edit_caption}\" could not be replaced, so nothing was changed: its place in the sheet is out of date."
                    ),
                );
                return false;
            };
            *target = image;
        }
        let rebuilt = match gfx_sheet::rebuild_resource(&original, &layout, &frames) {
            Ok(image) => image,
            Err(error) => {
                app.show_gfx_error(
                    ui,
                    "Graphics Error",
                    &format!(
                        "Frame \"{caption}\" could not be saved, so nothing was changed: {error}"
                    ),
                );
                return false;
            }
        };
        if rebuilt == original {
            continue;
        }
        let png = match encode_png(&rebuilt) {
            Ok(bytes) => bytes,
            Err(error) => {
                app.show_gfx_error(
                    ui,
                    "Graphics Error",
                    &format!(
                        "Frame \"{caption}\" could not be saved, so nothing was changed: could not encode the image ({error})."
                    ),
                );
                return false;
            }
        };
        commands.push(eostudio_core::edit::Command::SetGfxBitmap {
            file: file.clone(),
            id: resource,
            before: Some(GfxSnapshot {
                png: before_png,
                format: format.clone(),
            }),
            after: Some(GfxSnapshot { png, format }),
            layers_before: Vec::new(),
        });
    }
    let Some(command) = single_or_composite(commands) else {
        status::set_message(ui, app.status, "No frame pixels changed");
        return false;
    };
    match app.execute_command(ui, key, command, false) {
        Ok(_) => {
            let title = display::gfx_sheet_title(Some(&project), &file, entry_id);
            status::set_message(ui, app.status, format!("{verb} in {title}"));
            true
        }
        Err(error) => {
            app.show_gfx_error(
                ui,
                "Graphics Error",
                &format!("Nothing was changed: {error}"),
            );
            false
        }
    }
}

fn read_image_file(path: &std::path::Path) -> Result<Rgba8Image, String> {
    let bytes = dialogs::read_gfx_image_file(path)?;
    dialogs::decode_gfx_image_bytes(&bytes)
}

fn dropped_image(dropped: &bevel::DroppedFile) -> Result<Rgba8Image, String> {
    let bytes = if let Some(path) = dropped.path.as_deref() {
        dialogs::read_gfx_image_file(path)?
    } else if let Some(bytes) = dropped.bytes.as_ref() {
        if bytes.len() as u64 > dialogs::MAX_GFX_FILE_BYTES {
            return Err(format!(
                "{} is too large (the limit is {} bytes).",
                dropped.name,
                dialogs::MAX_GFX_FILE_BYTES
            ));
        }
        bytes.clone()
    } else {
        return Err(format!("{} has no readable image data.", dropped.name));
    };
    dialogs::decode_gfx_image_bytes(&bytes)
}

impl App {
    /// Opens one graphics entry in a frame-grid document.
    pub(crate) fn open_gfx_sheet(&mut self, ui: &mut Ui<Msg>, file: &str, entry_id: u32) {
        self.open_document(
            DocKey::GfxSheet {
                file: file.to_owned(),
                id: entry_id,
            },
            ui,
        );
    }

    fn show_sheet_error(&mut self, ui: &mut Ui<Msg>, message: &str) {
        if let Some(old) = self.gfx_sheet_fit_dialog.take() {
            ui.close(old.form);
        }
        if let Some(old) = self.gfx_dialog.take() {
            ui.close(old.form());
        }
        let dialog = dialogs::show_gfx_error_dialog(ui, self.form, "Graphics Error", message);
        self.gfx_dialog = Some(GfxDialog::Error(dialog));
    }

    /// Dispatches messages that belong to the frame-grid sheet document.
    pub(crate) fn handle_gfx_sheet_message(&mut self, ui: &mut Ui<Msg>, message: GfxMsg) {
        match message {
            GfxMsg::OpenSheet { doc, row } => {
                let DocKey::Gfx(file) = doc else {
                    return;
                };
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let entry_id = {
                    let Some(library) = self
                        .documents
                        .iter()
                        .find(|document| document.key == DocKey::Gfx(file.clone()))
                        .and_then(|document| document.gfx.as_ref())
                    else {
                        return;
                    };
                    match row {
                        Some(row) => library
                            .visible
                            .get(row)
                            .and_then(|index| library.entries.get(*index)),
                        None => library
                            .selected
                            .and_then(|index| library.entries.get(index)),
                    }
                    .map(|entry| entry.id)
                };
                let Some(entry_id) = entry_id else {
                    status::set_message(ui, self.status, "Select a graphics entry first");
                    return;
                };
                let _ = project;
                self.open_gfx_sheet(ui, &file, entry_id);
            }
            GfxMsg::SheetClick {
                doc,
                point,
                toggle,
                range,
            } => {
                let Some(source) = self.bitmaps.clone() else {
                    return;
                };
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(sheet_doc) = project_doc(self, &doc) else {
                    return;
                };
                let frame = hit_frame(sheet_doc, point);
                let changed = match frame {
                    None => {
                        let changed = !sheet_doc.selected.is_empty() || sheet_doc.current.is_some();
                        sheet_doc.selected.clear();
                        sheet_doc.current = None;
                        sheet_doc.anchor = None;
                        changed
                    }
                    Some(index) if range => {
                        let anchor = sheet_doc
                            .anchor
                            .or(sheet_doc.current)
                            .unwrap_or(index)
                            .min(sheet_doc.frames.len().saturating_sub(1));
                        let (lo, hi) = if anchor <= index {
                            (anchor, index)
                        } else {
                            (index, anchor)
                        };
                        sheet_doc.selected.clear();
                        for value in lo..=hi {
                            sheet_doc.selected.insert(value);
                        }
                        sheet_doc.current = Some(index);
                        true
                    }
                    Some(index) if toggle => {
                        if !sheet_doc.selected.remove(&index) {
                            sheet_doc.selected.insert(index);
                        }
                        sheet_doc.current = Some(index);
                        sheet_doc.anchor = Some(index);
                        true
                    }
                    Some(index) => {
                        sheet_doc.selected.clear();
                        sheet_doc.selected.insert(index);
                        sheet_doc.current = Some(index);
                        sheet_doc.anchor = Some(index);
                        true
                    }
                };
                if changed {
                    sheet_doc.clock = Clock::default();
                    refresh_selection(ui, sheet_doc, &project, &source);
                }
            }
            GfxMsg::SheetHover { doc, point } => {
                let hint = {
                    let Some(sheet_doc) = project_doc(self, &doc) else {
                        return;
                    };
                    let hovered = point.and_then(|point| hit_frame(sheet_doc, point));
                    let hint = match point {
                        None => None,
                        Some(_) => Some(
                            match hovered.and_then(|index| sheet_doc.frames.get(index)) {
                                Some(frame) => format!(
                                    "Frame {} of {}: {} \u{00b7} {} \u{00d7} {} px \u{00b7} {} selects more",
                                    hovered.unwrap_or(0) + 1,
                                    sheet_doc.frames.len(),
                                    frame.caption,
                                    frame.rect.width,
                                    frame.rect.height,
                                    crate::shortcuts::command_plus("click"),
                                ),
                                None => format!(
                                    "Arrow keys select frames \u{00b7} {} selects more \u{00b7} {} zooms",
                                    crate::shortcuts::command_plus("click"),
                                    crate::shortcuts::command_plus("wheel"),
                                ),
                            },
                        ),
                    };
                    if sheet_doc.hovered != hovered {
                        sheet_doc.hovered = hovered;
                        draw_canvas(ui, sheet_doc);
                    }
                    hint
                };
                match hint {
                    Some(hint) => self.set_status_hint(ui, &hint),
                    None => self.clear_status_hint(ui),
                }
            }
            GfxMsg::SheetKey { doc, event } => {
                if !event.pressed {
                    return;
                }
                let Some(source) = self.bitmaps.clone() else {
                    return;
                };
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(sheet_doc) = project_doc(self, &doc) else {
                    return;
                };
                let len = sheet_doc.frames.len();
                if len == 0 {
                    return;
                }
                let cols = sheet_doc.columns.max(1) as i64;
                let current = sheet_doc.current.unwrap_or(0) as i64;
                let mut target = current;
                let extend = event.modifiers.shift;
                match event.key {
                    bevel::Key::Left => target -= 1,
                    bevel::Key::Right => target += 1,
                    bevel::Key::Up => target -= cols,
                    bevel::Key::Down => target += cols,
                    bevel::Key::Home => target = 0,
                    bevel::Key::End => target = len as i64 - 1,
                    bevel::Key::Space => {
                        let index = current.clamp(0, len as i64 - 1) as usize;
                        // Ctrl+Space stays Ctrl on macOS too, where Command+Space
                        // is Spotlight.
                        if event.modifiers.ctrl {
                            if !sheet_doc.selected.remove(&index)
                                && !sheet_doc.selected.insert(index)
                            {
                                // unreachable: BTreeSet::insert returns true when new
                            }
                        } else {
                            sheet_doc.selected.clear();
                            sheet_doc.selected.insert(index);
                        }
                        sheet_doc.current = Some(index);
                        sheet_doc.anchor = Some(index);
                        refresh_selection(ui, sheet_doc, &project, &source);
                        return;
                    }
                    bevel::Key::Char('a') if event.modifiers.command() => {
                        sheet_doc.selected = (0..len).collect();
                        refresh_selection(ui, sheet_doc, &project, &source);
                        return;
                    }
                    _ => return,
                }
                let target = target.clamp(0, len as i64 - 1) as usize;
                if extend {
                    let anchor = sheet_doc.anchor.unwrap_or(current as usize);
                    let (lo, hi) = if anchor <= target {
                        (anchor, target)
                    } else {
                        (target, anchor)
                    };
                    sheet_doc.selected.clear();
                    for value in lo..=hi {
                        sheet_doc.selected.insert(value);
                    }
                } else {
                    sheet_doc.selected.clear();
                    sheet_doc.selected.insert(target);
                    sheet_doc.anchor = Some(target);
                }
                sheet_doc.current = Some(target);
                sheet_doc.clock = Clock::default();
                refresh_selection(ui, sheet_doc, &project, &source);
            }
            GfxMsg::SheetZoomWheel { doc, delta } => {
                let project = self.open.as_ref().map(|open| open.project.clone());
                let Some(sheet_doc) = project_doc(self, &doc) else {
                    return;
                };
                let before = sheet_doc.zoom;
                zoom_step(ui, sheet_doc, delta);
                if sheet_doc.zoom != before
                    && let Some(project) = project
                {
                    update_labels(ui, sheet_doc, &project);
                    update_buttons(ui, sheet_doc);
                }
            }
            GfxMsg::SheetPreviewMouse { doc, event } => {
                let Some(source) = self.bitmaps.clone() else {
                    return;
                };
                let Some(sheet_doc) = project_doc(self, &doc) else {
                    return;
                };
                if sheet_doc
                    .preview_view
                    .handle(event.kind, event.modifiers, event.position, 100)
                {
                    refresh_preview(ui, sheet_doc, &source);
                }
            }
            GfxMsg::SheetMouse { doc, event } => {
                let project = self.open.as_ref().map(|open| open.project.clone());
                let Some(sheet_doc) = project_doc(self, &doc) else {
                    return;
                };
                let before_zoom = sheet_doc.zoom;
                match event.kind {
                    MouseKind::Wheel(lines) if lines != 0 => {
                        if event.modifiers.command() {
                            let delta = if lines > 0 { 1 } else { -1 };
                            zoom_step_at(ui, sheet_doc, delta, event.position);
                        } else {
                            let pos = ui[sheet_doc.scroll].position();
                            ui[sheet_doc.scroll]
                                .scroll_to(Point::new(pos.x, (pos.y - lines * 24).max(0)));
                        }
                    }
                    MouseKind::HorizontalWheel(lines) if lines != 0 => {
                        let pos = ui[sheet_doc.scroll].position();
                        ui[sheet_doc.scroll]
                            .scroll_to(Point::new((pos.x + lines * 24).max(0), pos.y));
                    }
                    MouseKind::WheelPixels { .. } | MouseKind::Zoom { .. } => {
                        let action = sheet_doc.gesture.handle(event.kind, event.modifiers);
                        match action {
                            ScrollZoomAction::Zoom { steps } => {
                                let direction = steps.signum();
                                for _ in 0..steps.abs() {
                                    zoom_step_at(ui, sheet_doc, direction, event.position);
                                }
                            }
                            ScrollZoomAction::Pan { x, y } => {
                                let pos = ui[sheet_doc.scroll].position();
                                ui[sheet_doc.scroll].scroll_to(Point::new(
                                    (pos.x + x.round() as i32).max(0),
                                    (pos.y - y.round() as i32).max(0),
                                ));
                            }
                            ScrollZoomAction::None => {}
                        }
                    }
                    _ => {}
                }
                if sheet_doc.zoom != before_zoom
                    && let Some(project) = project
                {
                    update_labels(ui, sheet_doc, &project);
                    update_buttons(ui, sheet_doc);
                }
            }
            GfxMsg::SheetResize { doc, width, height } => {
                let project = self.open.as_ref().map(|open| open.project.clone());
                let Some(sheet_doc) = project_doc(self, &doc) else {
                    return;
                };
                layout_sheet_document(ui, sheet_doc, width, height);
                if let Some(project) = project {
                    update_labels(ui, sheet_doc, &project);
                }
                ensure_current_visible(ui, sheet_doc);
            }
            GfxMsg::SheetFrame { doc, since } => {
                let Some(source) = self.bitmaps.clone() else {
                    return;
                };
                let Some(sheet_doc) = project_doc(self, &doc) else {
                    return;
                };
                if !sheet_doc.preview_animating {
                    return;
                }
                sheet_doc.clock.advance_elapsed(since);
                refresh_preview(ui, sheet_doc, &source);
            }
            GfxMsg::SheetAction { doc, action } => {
                self.handle_sheet_action(ui, &doc, action);
            }
            GfxMsg::SheetFilesDropped { doc, point, files } => {
                self.handle_sheet_drop(ui, &doc, point, &files);
            }
            GfxMsg::SheetFitResult { doc, result } => {
                self.finish_sheet_fit(ui, &doc, result);
            }
            _ => {}
        }
    }

    fn handle_sheet_action(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, action: GfxSheetAction) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        match action {
            GfxSheetAction::Paint => {
                let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
                    return;
                };
                let index = sheet_doc
                    .current
                    .filter(|index| *index < sheet_doc.frames.len())
                    .or_else(|| sheet_doc.selected.iter().next().copied())
                    .unwrap_or(0);
                let Some(frame) = sheet_doc.frames.get(index) else {
                    status::set_message(ui, self.status, "This sheet has no frames to paint");
                    return;
                };
                let file = sheet_doc.file.clone();
                let entry_id = sheet_doc.entry_id;
                let resource = frame.resource;
                let rect = frame.rect;
                self.open_gfx_paint(ui, &file, entry_id, Some(resource), Some(rect));
            }
            GfxSheetAction::Replace => {
                let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
                    return;
                };
                if selected_indices(sheet_doc).is_empty() {
                    status::set_message(ui, self.status, "Select a frame first");
                    return;
                }
                let initial_dir = self.import_dialog_dir();
                let title = format!(
                    "Replace Frame in {}",
                    display::gfx_sheet_title(Some(&project), &sheet_doc.file, sheet_doc.entry_id)
                );
                let dialog = dialogs::show_gfx_open_image_dialog(
                    ui,
                    self.form,
                    &title,
                    initial_dir.as_deref(),
                    None,
                );
                self.gfx_file_dialog = Some(GfxFilePick {
                    dialog,
                    purpose: GfxFilePurpose::SheetReplace { doc: doc.clone() },
                });
            }
            GfxSheetAction::ExportFrames => {
                let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
                    return;
                };
                let frames = selected_indices(sheet_doc);
                if frames.is_empty() {
                    status::set_message(ui, self.status, "Select a frame first");
                    return;
                }
                let initial_dir = self.export_dialog_dir();
                let title = format!(
                    "Export Frames from {}",
                    display::gfx_sheet_title(Some(&project), &sheet_doc.file, sheet_doc.entry_id)
                );
                let dialog = dialogs::show_gfx_export_folder_dialog(
                    ui,
                    self.form,
                    &title,
                    initial_dir.as_deref(),
                );
                self.gfx_folder_dialog = Some(GfxFolderPick {
                    dialog,
                    file: sheet_doc.file.clone(),
                    entry_id: sheet_doc.entry_id,
                    resources: Vec::new(),
                    format: dialogs::GfxExportFormat::Png,
                    sheet: Some(GfxSheetFolderPurpose::Frames {
                        doc: doc.clone(),
                        frames,
                    }),
                });
            }
            GfxSheetAction::ExportSheet => {
                let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
                    return;
                };
                if sheet_doc.frames.is_empty() {
                    status::set_message(ui, self.status, "This sheet has no frames to export");
                    return;
                }
                let frames: Vec<usize> = (0..sheet_doc.frames.len()).collect();
                let initial_dir = self.export_dialog_dir();
                let title = format!(
                    "Export Whole Sheet from {}",
                    display::gfx_sheet_title(Some(&project), &sheet_doc.file, sheet_doc.entry_id)
                );
                let dialog = dialogs::show_gfx_export_folder_dialog(
                    ui,
                    self.form,
                    &title,
                    initial_dir.as_deref(),
                );
                self.gfx_folder_dialog = Some(GfxFolderPick {
                    dialog,
                    file: sheet_doc.file.clone(),
                    entry_id: sheet_doc.entry_id,
                    resources: sheet_doc.entry_resources.clone(),
                    format: dialogs::GfxExportFormat::Png,
                    sheet: Some(GfxSheetFolderPurpose::Frames {
                        doc: doc.clone(),
                        frames,
                    }),
                });
            }
            GfxSheetAction::Clear => {
                let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
                    return;
                };
                let frames = selected_indices(sheet_doc);
                if frames.is_empty() {
                    status::set_message(ui, self.status, "Select a frame first");
                    return;
                }
                let edits: Vec<(usize, Rgba8Image)> = frames
                    .iter()
                    .map(|index| {
                        let rect = sheet_doc.frames[*index].rect;
                        let pixels = vec![0u8; (rect.width * rect.height * 4) as usize];
                        (
                            *index,
                            Rgba8Image {
                                width: rect.width,
                                height: rect.height,
                                pixels,
                            },
                        )
                    })
                    .collect();
                apply_frame_edits(self, ui, doc, edits, "Cleared frame");
            }
            GfxSheetAction::MoveLeft | GfxSheetAction::MoveRight => {
                self.move_sheet_frames(ui, doc, action == GfxSheetAction::MoveLeft);
            }
            GfxSheetAction::ZoomIn
            | GfxSheetAction::ZoomOut
            | GfxSheetAction::ZoomFit
            | GfxSheetAction::ZoomActual => {
                let Some(sheet_doc) = project_doc(self, doc) else {
                    return;
                };
                match action {
                    GfxSheetAction::ZoomIn => zoom_step(ui, sheet_doc, 1),
                    GfxSheetAction::ZoomOut => zoom_step(ui, sheet_doc, -1),
                    GfxSheetAction::ZoomFit => zoom_fit(ui, sheet_doc),
                    GfxSheetAction::ZoomActual => set_zoom(ui, sheet_doc, 100),
                    _ => {}
                }
                update_labels(ui, sheet_doc, &project);
                update_buttons(ui, sheet_doc);
            }
            GfxSheetAction::ToggleAnimate => {
                let Some(source) = self.bitmaps.clone() else {
                    return;
                };
                let Some(sheet_doc) = project_doc(self, doc) else {
                    return;
                };
                sheet_doc.animate = !sheet_doc.animate;
                if sheet_doc.animate {
                    sheet_doc.clock = Clock::default();
                }
                update_buttons(ui, sheet_doc);
                refresh_preview(ui, sheet_doc, &source);
            }
        }
    }

    fn move_sheet_frames(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, left: bool) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let root = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (selected, a, b, involved, file, frames_info) = {
            let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
                return;
            };
            let selected = selected_indices(sheet_doc);
            if selected.is_empty() {
                status::set_message(ui, self.status, "Select a frame first");
                return;
            }
            let contiguous = selected.windows(2).all(|pair| pair[1] == pair[0] + 1);
            if !contiguous {
                status::set_message(
                    ui,
                    self.status,
                    "Select one frame or a contiguous range to move",
                );
                return;
            }
            let a = selected[0];
            let b = *selected.last().unwrap_or(&a);
            let len = sheet_doc.frames.len();
            if left && a == 0 {
                status::set_message(ui, self.status, "Already at the start of the sheet");
                return;
            }
            if !left && b + 1 >= len {
                status::set_message(ui, self.status, "Already at the end of the sheet");
                return;
            }
            // Check all involved frames have the same pixel dimensions.
            let involved: Vec<usize> = if left {
                (a - 1..=b).collect()
            } else {
                (a..=b + 1).collect()
            };
            let Some(first_rect) = involved.first().map(|index| sheet_doc.frames[*index].rect)
            else {
                return;
            };
            if involved.iter().any(|index| {
                sheet_doc.frames[*index].rect.width != first_rect.width
                    || sheet_doc.frames[*index].rect.height != first_rect.height
            }) {
                status::set_message(
                    ui,
                    self.status,
                    "Frames have different sizes and cannot be moved",
                );
                return;
            }
            let frames_info: Vec<(usize, String, u32, SheetRect)> = involved
                .iter()
                .map(|index| {
                    let frame = &sheet_doc.frames[*index];
                    (*index, frame.caption.clone(), frame.resource, frame.rect)
                })
                .collect();
            (
                selected,
                a,
                b,
                involved,
                sheet_doc.file.clone(),
                frames_info,
            )
        };
        // Read every involved frame first: if any one cannot be read, the whole
        // move is refused before any pixels or undo entry are touched.
        let mut loaded: Vec<Rgba8Image> = Vec::with_capacity(frames_info.len());
        for (index, caption, resource, rect) in &frames_info {
            let message = match project.gfx_load_image(
                &eostudio_core::project::NativeFs,
                &root,
                &file,
                *resource,
            ) {
                Ok(resource) => match gfx_sheet::slice_image(&resource, *rect) {
                    Some(image) => {
                        loaded.push(image);
                        continue;
                    }
                    None => format!(
                        "Frame \"{caption}\" (frame {}) could not be read, so nothing was moved: the frame does not fit in its sheet image.",
                        index + 1
                    ),
                },
                Err(error) => format!(
                    "Frame \"{caption}\" (frame {}) could not be read, so nothing was moved: {}.",
                    index + 1,
                    gfx_read_reason(&error)
                ),
            };
            status::set_message(ui, self.status, message.clone());
            self.show_sheet_error(ui, &message);
            return;
        }
        // Each pair is `(new frame index, offset into loaded)`.
        let new_positions: Vec<(usize, usize)> = if left {
            // old a-1 -> b; old a..=b -> a-1..=b-1.
            (0..involved.len())
                .map(|offset| {
                    if offset == 0 {
                        (b, 0)
                    } else {
                        (involved[offset] - 1, offset)
                    }
                })
                .collect()
        } else {
            // old a..=b -> a+1..=b+1; old b+1 -> a.
            (0..involved.len())
                .map(|offset| {
                    if offset + 1 == involved.len() {
                        (a, offset)
                    } else {
                        (involved[offset] + 1, offset)
                    }
                })
                .collect()
        };
        let edits: Vec<(usize, Rgba8Image)> = new_positions
            .into_iter()
            .map(|(new_index, old_position)| (new_index, loaded[old_position].clone()))
            .collect();
        let moved_left = left;
        let source_for_refresh = self.bitmaps.clone();
        if apply_frame_edits(
            self,
            ui,
            doc,
            edits,
            if left {
                "Moved frame left"
            } else {
                "Moved frame right"
            },
        ) && let Some(sheet) = project_doc(self, doc)
        {
            let shift = if moved_left { -1i32 } else { 1i32 };
            let mut new_selected = BTreeSet::new();
            for index in &selected {
                let target = (*index as i32 + shift).max(0) as usize;
                if target < sheet.frames.len() {
                    new_selected.insert(target);
                }
            }
            sheet.selected = new_selected;
            sheet.current = sheet
                .current
                .map(|index| (index as i32 + shift).max(0) as usize)
                .or_else(|| sheet.selected.iter().next().copied());
            sheet.anchor = sheet.current;
            if let Some(source) = source_for_refresh {
                refresh_selection(ui, sheet, &project, &source);
            }
        }
    }

    fn handle_sheet_drop(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        point: Point,
        files: &[bevel::DroppedFile],
    ) {
        let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
            return;
        };
        let Some(frame) = hit_frame(sheet_doc, point) else {
            status::set_message(
                ui,
                self.status,
                "Drop the image onto a frame cell to replace it",
            );
            return;
        };
        if files.len() != 1 {
            self.show_sheet_error(
                ui,
                "Drop one PNG or BMP image onto a frame cell to replace it.",
            );
            return;
        }
        let image = match dropped_image(&files[0]) {
            Ok(image) => image,
            Err(error) => {
                self.show_sheet_error(ui, &error);
                return;
            }
        };
        self.sheet_replace_image(ui, doc, vec![frame], image);
    }

    /// Starts replacing selected frame(s) from a decoded image, prompting for
    /// Scale/Crop/Pad when the dimensions do not match.
    fn sheet_replace_image(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        frames: Vec<usize>,
        image: Rgba8Image,
    ) {
        if frames.is_empty() {
            status::set_message(ui, self.status, "Select a frame first");
            return;
        }
        let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
            return;
        };
        let first_frame = match sheet_doc.frames.get(frames[0]) {
            Some(frame) => frame.clone(),
            None => return,
        };
        let fw = first_frame.rect.width;
        let fh = first_frame.rect.height;
        if frames.len() == 1 {
            if image.width == fw && image.height == fh {
                apply_frame_edits(self, ui, doc, vec![(frames[0], image)], "Replaced frame");
            } else {
                let message = format!(
                    "The image is {} \u{00d7} {}, but frame \"{}\" is {} \u{00d7} {}.\n\nScale scales the image to the frame size; Crop center-crops or pads it; Pad places it at the top-left and fills the rest transparent.",
                    image.width, image.height, first_frame.caption, fw, fh
                );
                self.show_sheet_fit_prompt(ui, doc, frames, image, &message);
            }
            return;
        }
        let same_size = frames.iter().all(|index| {
            sheet_doc
                .frames
                .get(*index)
                .is_some_and(|frame| frame.rect.width == fw && frame.rect.height == fh)
        });
        if !same_size {
            self.show_sheet_error(
                ui,
                "The selected frames have different sizes. Select frames of one size, or replace them one at a time.",
            );
            return;
        }
        if let Some(parts) = gfx_sheet::split_strip(&image, fw, fh, frames.len()) {
            let edits: Vec<(usize, Rgba8Image)> = frames.into_iter().zip(parts).collect();
            apply_frame_edits(self, ui, doc, edits, "Replaced frames");
        } else {
            let n = frames.len();
            let message = format!(
                "The image is {} \u{00d7} {}, but the {} selected frames need a strip or grid of {} cells, each {} \u{00d7} {} (for example {} \u{00d7} {}).\n\nScale scales the whole image to that strip; Crop center-crops or pads it; Pad places it at the top-left. The frames are filled in selection order.",
                image.width,
                image.height,
                n,
                n,
                fw,
                fh,
                fw.saturating_mul(n as u32),
                fh
            );
            self.show_sheet_fit_prompt(ui, doc, frames, image, &message);
        }
    }

    fn show_sheet_fit_prompt(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        frames: Vec<usize>,
        image: Rgba8Image,
        message: &str,
    ) {
        if let Some(old) = self.gfx_sheet_fit_dialog.take() {
            ui.close(old.form);
        }
        self.gfx_sheet_pending = Some(SheetPendingFit {
            doc: doc.clone(),
            frames,
            image,
        });
        let dialog = dialogs::show_gfx_sheet_fit_dialog(
            ui,
            self.form,
            doc.clone(),
            "Fit Image to Frame",
            message,
        );
        self.gfx_sheet_fit_dialog = Some(dialog);
    }

    /// Called from the graphics file dialog result for the frame grid Replace action.
    pub(crate) fn sheet_replace_from_path(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        path: &std::path::Path,
    ) {
        let image = match read_image_file(path) {
            Ok(image) => image,
            Err(error) => {
                self.show_sheet_error(ui, &error);
                return;
            }
        };
        let frames = {
            let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
                return;
            };
            selected_indices(sheet_doc)
        };
        self.sheet_replace_image(ui, doc, frames, image);
    }

    fn finish_sheet_fit(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, result: bevel::ModalResult) {
        if let Some(dialog) = self.gfx_sheet_fit_dialog.take() {
            ui.close(dialog.form);
        }
        let Some(pending) = self.gfx_sheet_pending.take() else {
            return;
        };
        if &pending.doc != doc {
            return;
        }
        let fit = match result {
            bevel::ModalResult::Yes => FrameFit::Scale,
            bevel::ModalResult::No => FrameFit::Crop,
            bevel::ModalResult::Retry => FrameFit::Pad,
            _ => return,
        };
        let Some(sheet_doc) = sheet_doc_ref(self, doc) else {
            return;
        };
        let Some(first) = pending
            .frames
            .first()
            .and_then(|index| sheet_doc.frames.get(*index))
        else {
            return;
        };
        let fw = first.rect.width;
        let fh = first.rect.height;
        let edits: Vec<(usize, Rgba8Image)> = if pending.frames.len() == 1 {
            let fitted = gfx_sheet::fit_image(&pending.image, fw, fh, fit);
            vec![(pending.frames[0], fitted)]
        } else {
            let n = pending.frames.len();
            let strip_w = match fw.checked_mul(n as u32) {
                Some(value) => value,
                None => return,
            };
            let strip = gfx_sheet::fit_image(&pending.image, strip_w, fh, fit);
            let Some(parts) = gfx_sheet::split_strip(&strip, fw, fh, n) else {
                self.show_sheet_error(ui, "Could not split the fitted image into frames.");
                return;
            };
            pending.frames.into_iter().zip(parts).collect()
        };
        apply_frame_edits(self, ui, doc, edits, "Replaced frames");
    }

    /// Handles a completed sheet folder export picker.
    pub(crate) fn sheet_folder_result(
        &mut self,
        ui: &mut Ui<Msg>,
        purpose: GfxSheetFolderPurpose,
        path: &str,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let root = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Err(refusal) = eostudio_core::project::check_project_output(&project, &root, path) {
            self.show_sheet_error(ui, refusal.message());
            return;
        }
        let folder = std::path::Path::new(path);
        match purpose {
            GfxSheetFolderPurpose::Frames { doc, frames } => {
                let Some(sheet_doc) = sheet_doc_ref(self, &doc) else {
                    return;
                };
                let file = sheet_doc.file.clone();
                let entry_id = sheet_doc.entry_id;
                let mut outputs = Vec::new();
                for index in frames {
                    let Some(frame) = sheet_doc.frames.get(index) else {
                        continue;
                    };
                    let image = match project.gfx_load_image(
                        &eostudio_core::project::NativeFs,
                        &root,
                        &file,
                        frame.resource,
                    ) {
                        Ok(image) => image,
                        Err(error) => {
                            self.show_sheet_error(
                                ui,
                                &format!("Could not read sheet bitmap: {error}"),
                            );
                            return;
                        }
                    };
                    let Some(slice) = gfx_sheet::slice_image(&image, frame.rect) else {
                        self.show_sheet_error(ui, "Could not slice the frame.");
                        return;
                    };
                    let png = match encode_png(&slice) {
                        Ok(png) => png,
                        Err(error) => {
                            self.show_sheet_error(ui, &format!("Could not encode PNG: {error}"));
                            return;
                        }
                    };
                    outputs.push((format!("{file}-{entry_id}-frame{:02}.png", index + 1), png));
                }
                let written = outputs.len();
                let files: Vec<eostudio_core::project::OutputFile<'_>> = outputs
                    .iter()
                    .map(|(name, png)| {
                        eostudio_core::project::OutputFile::new(name, png.as_slice())
                    })
                    .collect();
                if let Err(error) = eostudio_core::project::write_output_files(
                    &eostudio_core::project::NativeFs,
                    path,
                    &files,
                ) {
                    self.show_sheet_error(
                        ui,
                        &format!("Could not write to {}: {error}", folder.display()),
                    );
                    return;
                }
                let title = display::gfx_sheet_title(Some(&project), &file, entry_id);
                let frames_word = if written == 1 { "frame" } else { "frames" };
                status::set_message(
                    ui,
                    self.status,
                    format!("Exported {written} {frames_word} from {title} to {path}"),
                );
            }
        }
    }
}
