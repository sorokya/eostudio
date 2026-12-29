//! Graphics paint canvas document (Wave 3, redesigned in r3-paint).
//!
//! One graphics entry is edited in a paint-program layout: a two-column tool
//! strip on the left, one slim options bar on top, the canvas of ONE frame in
//! the middle, the in-game preview / layers of that frame / colours on the
//! right, and a frame grid strip along the bottom.
//!
//! Every frame is its own canvas with its own layers, zoom, pan, selection and
//! active layer while the tab is open. Layer stacks are saved in the project
//! next to the graphics library (`eostudio_core::gfx_layers`), while the
//! game-facing resource PNG always stores the visible layers flattened. One
//! undo order covers the whole tab; undoing a change in another frame switches
//! to that frame.

use std::collections::BTreeSet;
use std::sync::Arc;

use bevel::{
    Align, Bevel, BorderStyle, Button, Canvas, CheckBox, Color, ComboBox, ComboStyle, Cursor,
    DockHost, DockPanel, EdgeStyle, Edit, FormId, Handle, Image, Label, Menu, MenuItem,
    ModalResult, MouseButton, MouseEvent, MouseKind, Panel, Point, Rect, ScrollBox, ScrollZoom,
    ScrollZoomAction, SpinEdit, Splitter, TickMarks, TrackBar, Ui, Viewport,
};
use eostudio_core::edit::{Command, GfxLayerSnapshot, GfxLayersSnapshot, GfxSnapshot};
use eostudio_core::gfx_layers::{self, DEFAULT_LAYER_NAME, GfxFrameLayers, GfxLayer, GfxLayerKey};
use eostudio_core::gfx_lib::{self, LibraryLayout, SheetKind};
use eostudio_core::gfx_paint::{self, PaintInk, PaintKey, PickedPixel, pixel_at};
use eostudio_core::gfx_sheet::{self, SheetRect, SheetRole};
use eostudio_core::project::{NativeFs, Project};
use eostudio_egf::bitmap::Rgba8Image;
use eostudio_egf::png::encode_png;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{
    Appearance, BitmapRef, BitmapSource, CharacterAction, ComposeLayer, Direction, DollGraphic,
    EquipSlot, Equipment, Gender, IRect, NpcAction,
};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::client_view::{self, ClientSubject, ClientView, ClientViewEvent};
use crate::display;
use crate::documents::DocKey;
use crate::msg::{ClientViewAction, Msg, PaintAction, PaintLayerAction, PaintMsg, PaintTool};
use crate::shell::status;
use eostudio::icons::{self, Icon};

pub const TOOL_STRIP_WIDTH: i32 = 60;
pub const SIDE_WIDTH: i32 = 228;
pub const OPTIONS_HEIGHT: i32 = 30;
pub const FRAME_STRIP_HEIGHT: i32 = 132;
/// Width of the draggable divider between the canvas and Client View.
pub const CLIENT_DIVIDER_WIDTH: i32 = 3;
/// Smallest width either side of the divider keeps at small windows.
pub const CLIENT_PANE_MIN: i32 = 160;
/// Height of the one-row Client View toolbar above its viewport.
pub const CLIENT_TOOLBAR_HEIGHT: i32 = 24;
const LAYER_ROW: i32 = 18;
const EYE_WIDTH: i32 = 22;
const TOOL_BUTTON: i32 = 24;
const ZOOM_LEVELS: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];
const MAX_BRUSH: i32 = 8;
const PIXEL_GRID_ZOOM: u32 = 8;
const PALETTE_COLS: usize = 14;
const PALETTE_ROWS: usize = 2;
const SWATCH: i32 = 14;
const SWATCH_STEP_X: i32 = 15;
const SWATCH_STEP_Y: i32 = 17;
const PALETTE_X: i32 = 2;
const PALETTE_Y: i32 = 2;
const RECENT_LABEL_Y: i32 = 36;
const RECENT_Y: i32 = 48;
const PALETTE_HEIGHT_BASE: i32 = 38;
const PALETTE_HEIGHT_RECENT: i32 = 66;
const LAYER_SCROLLBAR: i32 = 17;
const FRAME_ROW_HEADER_W: i32 = 60;
/// Two-line action header: action group name on the first line, step
/// numbers on the second.
const FRAME_HEADER_H: i32 = 30;
const FRAME_COL_W: i32 = 50;
const FRAME_ROW_H: i32 = 42;
const FRAME_THUMB_INSET: i32 = 4;
const FRAME_GRID_CHECKER: i32 = 8;
const DARK_CHECKER_A: [u8; 3] = [0x5c, 0x62, 0x6a];
const DARK_CHECKER_B: [u8; 3] = [0x3e, 0x44, 0x4b];
const DARK_CHECKER_CELL: i32 = 8;
const THUMB_CUTOUT_CELL: u32 = 4;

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

/// One editable layer of the current frame.
#[derive(Debug, Clone)]
pub struct PaintLayer {
    pub name: String,
    pub visible: bool,
    pub image: Rgba8Image,
}

impl PaintLayer {
    fn to_core(&self) -> GfxLayer {
        GfxLayer {
            name: self.name.clone(),
            visible: self.visible,
            image: self.image.clone(),
        }
    }
}

/// Clipboard image shared across paint frames and documents (own format).
#[derive(Debug, Clone)]
pub(crate) struct PaintClipboard {
    pub image: Rgba8Image,
}

/// Body reference overlay controls in the Paint options bar.
#[derive(Debug)]
pub struct PaintBodyControls {
    pub show: Handle<CheckBox<Msg>>,
    pub strength: Handle<TrackBar<Msg>>,
    pub percent: Handle<Label>,
    pub skin: Handle<ComboBox<Msg>>,
    pub gender: Handle<ComboBox<Msg>>,
}

#[derive(Debug, Clone, PartialEq)]
struct BodyCacheKey {
    file: String,
    entry_id: u32,
    resource: u32,
    frame: SheetRect,
    pose: (Direction, CharacterAction, u8),
    gender: Gender,
    skin: i64,
    strength: u8,
}

#[derive(Debug, Clone)]
pub(crate) struct BodyReference {
    pub(crate) image: Image,
    pub(crate) behind_art: bool,
    /// Position of the art frame's top-left pixel inside the 68x84 character
    /// cell, after the layer offset and crop the client uses. The cell is
    /// drawn at `frame_rect` minus this times the zoom.
    pub(crate) frame_in_cell: (i32, i32),
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) pose: (Direction, CharacterAction, u8),
    /// Whether the painted frame itself is drawn by the client in `pose`;
    /// unused frames fall back to the nearest pose or picture of the kind.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) piece_drawn: bool,
}

/// Everything a reference body depends on, detached from the document so the
/// same composition can be checked against the renderer in tests.
pub(crate) struct BodyFrameSpec<'a> {
    pub(crate) file: &'a str,
    pub(crate) entry_id: u32,
    pub(crate) resource: u32,
    pub(crate) rect: SheetRect,
    pub(crate) kind: SheetKind,
    pub(crate) offset: u32,
    pub(crate) gender: Gender,
    pub(crate) skin: i64,
    pub(crate) strength: u8,
}

#[derive(Debug, Clone)]
struct FrameView {
    zoom: u32,
    pan: Point,
    selection: Option<SheetRect>,
    active_layer: usize,
    last_point: Option<(i32, i32)>,
    gesture: ScrollZoom,
    fitted: bool,
}

impl Default for FrameView {
    fn default() -> Self {
        Self {
            zoom: 1,
            pan: Point::new(0, 0),
            selection: None,
            active_layer: 0,
            last_point: None,
            gesture: ScrollZoom::new().scroll_zooms(true),
            fitted: false,
        }
    }
}

#[derive(Debug)]
pub(crate) struct PaintFrame {
    pub(crate) resource: u32,
    pub(crate) slice: usize,
    pub(crate) rect: SheetRect,
    pub(crate) caption: String,
    role: SheetRole,
    pub(crate) thumb: Option<Image>,
    view: FrameView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShapeKind {
    Line,
    Rectangle,
    RectangleFilled,
}

#[derive(Debug)]
enum PaintDrag {
    Stroke {
        layer: usize,
        last: (i32, i32),
        size: u8,
        ink: PaintInk,
    },
    Shape {
        layer: usize,
        before: Rgba8Image,
        start: (i32, i32),
        end: (i32, i32),
        kind: ShapeKind,
        size: u8,
        ink: PaintInk,
    },
    Select {
        start: (i32, i32),
        end: (i32, i32),
    },
    MoveSelection {
        layer: usize,
        base: Rgba8Image,
        floating: Rgba8Image,
        selection: SheetRect,
        grab: (i32, i32),
        offset: (i32, i32),
    },
    Pan {
        start_pan: Point,
        start_local: Point,
    },
}

#[derive(Debug, Clone)]
struct LayerDrag {
    from: usize,
    start_y: i32,
    moved: bool,
}

/// The toolbar, options bar and layer button handles of a paint document.
#[derive(Debug)]
pub struct PaintButtons {
    pub tools: Vec<(PaintTool, Handle<Button<Msg>>)>,
    pub zoom_in: Handle<Button<Msg>>,
    pub zoom_out: Handle<Button<Msg>>,
    pub zoom_fit: Handle<Button<Msg>>,
    pub flip_h: Handle<Button<Msg>>,
    pub flip_v: Handle<Button<Msg>>,
    pub onion: Handle<CheckBox<Msg>>,
    pub client_view: Handle<Button<Msg>>,
    pub layer_add: Handle<Button<Msg>>,
    pub layer_delete: Handle<Button<Msg>>,
    pub layer_duplicate: Handle<Button<Msg>>,
    pub layer_up: Handle<Button<Msg>>,
    pub layer_down: Handle<Button<Msg>>,
    pub layer_merge: Handle<Button<Msg>>,
}

/// Toolbar widgets in one row above the live Client View viewport.
#[derive(Debug)]
pub struct PaintClientToolbar {
    pub bar: Handle<Panel>,
    pub zoom_out: Handle<Button<Msg>>,
    pub zoom: Handle<Button<Msg>>,
    pub zoom_in: Handle<Button<Msg>>,
    pub fit: Handle<Button<Msg>>,
    pub grid: Handle<Button<Msg>>,
    pub play: Handle<Button<Msg>>,
    pub directions: [Handle<Button<Msg>>; 4],
    pub place: Handle<Button<Msg>>,
    pub random: Handle<Button<Msg>>,
    pub layer: Handle<Button<Msg>>,
    pub edit_offsets: Handle<Button<Msg>>,
}

/// Initial Client View state handed to a new Paint document from the user's
/// settings.
#[derive(Debug)]
pub struct PaintClientInit {
    pub visible: bool,
    pub split_permille: u16,
    pub view: ClientView,
    pub show_body: bool,
    pub body_strength: u8,
    pub body_skin: i64,
    pub body_male: Option<bool>,
}

impl Default for PaintClientInit {
    fn default() -> Self {
        Self {
            visible: true,
            split_permille: 500,
            view: ClientView::new(),
            show_body: true,
            body_strength: 40,
            body_skin: 0,
            body_male: None,
        }
    }
}

/// Rename Layer dialog state.
#[derive(Debug)]
pub(crate) struct PaintRenameDialog {
    pub form: FormId,
    pub doc: DocKey,
    pub text: String,
    pub original: String,
}

/// One graphics paint canvas document's state.
#[derive(Debug)]
pub struct GfxPaintDocument {
    pub(crate) doc_key: DocKey,
    pub(crate) project_arc: Arc<Project>,
    pub(crate) bitmap_source: AppBitmapSource,
    pub file: String,
    pub entry_id: u32,
    pub title: String,
    pub frames: Vec<PaintFrame>,
    pub current_frame: usize,
    pub layers: Vec<PaintLayer>,
    pub selected: usize,
    pub key: PaintKey,
    pub tool: PaintTool,
    pub brush_size: u8,
    pub color: [u8; 3],
    pub recent: Vec<[u8; 3]>,
    pub zoom: u32,
    pub onion_skin: bool,
    pub hover: Option<(i32, i32)>,
    pub focus: Option<(u32, SheetRect)>,
    pub view_size: (i32, i32),
    pub canvas_size: (i32, i32),
    pub client_size: (i32, i32),
    pub client_view_visible: bool,
    pub client_split_permille: u16,
    client_split_px: i32,
    client_split_span: i32,
    client_drag: Option<(i32, i32)>,
    pub client_state: ClientView,
    /// Whether dragging drawing offsets in the Client View is enabled.
    pub edit_offsets: bool,
    pub client_edit_label: Handle<Label>,
    layers_scroll_size: (i32, i32),
    pub palette_width: i32,
    pub buttons: PaintButtons,
    pub brush_label: Handle<Label>,
    pub brush_spin: Handle<SpinEdit<Msg>>,
    pub zoom_label: Handle<Button<Msg>>,
    pub canvas: Handle<Canvas<Msg>>,
    pub layers_canvas: Handle<Canvas<Msg>>,
    pub layers_scroll: Handle<ScrollBox>,
    pub frame_canvas: Handle<Canvas<Msg>>,
    pub frame_scroll: Handle<ScrollBox>,
    pub frame_strip: Handle<Panel>,
    pub frame_splitter: Handle<Splitter>,
    pub tool_strip: Handle<Panel>,
    pub side_panel: Handle<Panel>,
    pub palette_canvas: Handle<Canvas<Msg>>,
    pub current_swatch: Handle<Canvas<Msg>>,
    pub hex_edit: Handle<Edit<Msg>>,
    pub more_button: Handle<Button<Msg>>,
    pub client_toolbar: PaintClientToolbar,
    pub client_layer_available: bool,
    /// Reference body settings (only worn paperdoll graphics show it).
    pub body_show: bool,
    pub body_strength: u8,
    pub body_skin: i64,
    pub body_male: Option<bool>,
    pub body_controls: PaintBodyControls,
    body_cache: Option<(BodyCacheKey, Option<BodyReference>)>,
    body_worn: bool,
    pub client_view: Handle<Viewport<Msg, SceneViewport>>,
    pub client_panel: Handle<Panel>,
    pub client_divider: Handle<Canvas<Msg>>,
    layers_label: Handle<Label>,
    colour_label: Handle<Label>,
    canvas_host: Handle<Panel>,
    layers_buttons_panel: Handle<Panel>,
    display_cache: Option<Image>,
    cutout_cache: Option<(u32, Option<Image>)>,
    onion_cache: Option<(usize, Image)>,
    base_resource: Option<(u32, Rgba8Image)>,
    drag: Option<PaintDrag>,
    drag_before_layers: Option<Vec<PaintLayer>>,
    drag_selection: Option<SheetRect>,
    space_down: bool,
    layer_drag: Option<LayerDrag>,
    layer_drop: Option<usize>,
    unsaved_frames: BTreeSet<(u32, usize)>,
    thumb_invalid: BTreeSet<(u32, usize)>,
    frame_rows: Vec<String>,
    frame_col_steps: Vec<Option<String>>,
    frame_col_groups: Vec<FrameColumnGroup>,
    frame_cells: Vec<(i32, i32, i32, i32)>,
    frame_grid_cells: Vec<(i32, i32, i32, i32, Option<usize>)>,
    frame_row_of: Vec<usize>,
    frame_col_of: Vec<usize>,
    frame_grid_size: (i32, i32),
    frame_hovered: Option<usize>,
    frame_strip_height: i32,
    frame_strip_user_height: Option<i32>,
    frame_strip_initialized: bool,
    pending_fit: bool,
}

impl GfxPaintDocument {
    /// Number of frames shown in the frame strip.
    #[allow(dead_code)]
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Caption of one frame (`Walk Down 2`), when it exists.
    pub fn frame_caption(&self, index: usize) -> Option<&str> {
        self.frames.get(index).map(|frame| frame.caption.as_str())
    }

    /// Canvas-local point at the centre of image pixel `(x, y)`, for tests.
    #[allow(dead_code)]
    pub fn canvas_point_for_pixel(&self, x: u32, y: u32) -> Point {
        let (img_w, img_h) = frame_dims(self);
        let zoom = i32::try_from(self.zoom).unwrap_or(1).max(1);
        let (canvas_w, canvas_h) = self.canvas_size;
        let (pan_x, pan_y) = self
            .frame_view()
            .map(|view| (view.pan.x, view.pan.y))
            .unwrap_or((0, 0));
        let origin_x = (canvas_w - img_w as i32 * zoom) / 2 + pan_x;
        let origin_y = (canvas_h - img_h as i32 * zoom) / 2 + pan_y;
        Point::new(
            origin_x + x as i32 * zoom + zoom / 2,
            origin_y + y as i32 * zoom + zoom / 2,
        )
    }

    /// Row labels of the frame grid (directions for actor sheets).
    #[allow(dead_code)]
    pub fn frame_grid_rows(&self) -> &[String] {
        &self.frame_rows
    }

    /// Content size of the frame grid canvas.
    #[allow(dead_code)]
    pub fn frame_grid_size(&self) -> (i32, i32) {
        self.frame_grid_size
    }

    /// Grid cell rectangle of one frame (`x`, `y`, `width`, `height`).
    #[allow(dead_code)]
    pub fn frame_cell_rect(&self, index: usize) -> Option<(i32, i32, i32, i32)> {
        self.frame_cells.get(index).copied()
    }

    /// Canvas-local point inside one frame cell, for tests.
    #[allow(dead_code)]
    pub fn frame_cell_center(&self, index: usize) -> Option<Point> {
        self.frame_cells
            .get(index)
            .map(|(x, y, w, h)| Point::new(x + w / 2, y + h / 2))
    }

    /// Layer-list point on a layer row; `eye` clicks the visibility icon, false
    /// clicks the name. `index` is the bottom-to-top layer index.
    #[allow(dead_code)]
    pub fn layer_row_point(&self, index: usize, eye: bool) -> Point {
        let len = self.layers.len();
        let visual = len.saturating_sub(1 + index);
        Point::new(
            if eye { 8 } else { 80 },
            visual as i32 * LAYER_ROW + LAYER_ROW / 2,
        )
    }

    /// Current frame's selection rectangle.
    pub fn selection(&self) -> Option<SheetRect> {
        self.frames
            .get(self.current_frame)
            .and_then(|frame| frame.view.selection)
    }

    /// Current frame's frame identity `(resource, slice)`.
    #[allow(dead_code)]
    pub fn current_frame_id(&self) -> Option<(u32, usize)> {
        self.frames
            .get(self.current_frame)
            .map(|frame| (frame.resource, frame.slice))
    }

    fn frame_view(&self) -> Option<&FrameView> {
        self.frames.get(self.current_frame).map(|frame| &frame.view)
    }

    fn frame_view_mut(&mut self) -> Option<&mut FrameView> {
        self.frames
            .get_mut(self.current_frame)
            .map(|frame| &mut frame.view)
    }

    fn sync_zoom_field(&mut self) {
        self.zoom = self
            .frames
            .get(self.current_frame)
            .map_or(1, |f| f.view.zoom);
    }

    pub(crate) fn sync_zoom_field_for_switch(&mut self) {
        self.sync_zoom_field();
        invalidate_caches(self);
    }

    /// Switches to the frame touched by an undo/redo command in this tab.
    pub(crate) fn focus_command_frame(
        &mut self,
        file: &str,
        entry_id: u32,
        resource: u32,
        slice: usize,
    ) {
        if self.file != file || self.entry_id != entry_id {
            return;
        }
        if let Some(target) = self
            .frames
            .iter()
            .position(|frame| frame.resource == resource && frame.slice == slice)
        {
            self.current_frame = target;
            self.sync_zoom_field_for_switch();
            self.thumb_invalid.insert((resource, slice));
        }
    }

    /// Mark every frame as saved (called after a successful project Save).
    pub(crate) fn mark_saved(&mut self) {
        self.unsaved_frames.clear();
    }

    /// Update unsaved-frame marks after an undo/redo command.
    pub(crate) fn note_undo_redo(&mut self, command: &Command, dirty: bool) {
        if !dirty {
            self.unsaved_frames.clear();
            return;
        }
        if let Command::SetGfxFrame {
            entry_id,
            resource,
            slice,
            ..
        } = command
            && *entry_id == self.entry_id
        {
            self.unsaved_frames.insert((*resource, *slice));
        }
    }

    /// Invalidate every cached frame thumbnail (external file reload).
    pub(crate) fn invalidate_thumbs(&mut self) {
        let ids: Vec<(u32, usize)> = self
            .frames
            .iter()
            .map(|frame| (frame.resource, frame.slice))
            .collect();
        for frame in &mut self.frames {
            frame.thumb = None;
        }
        self.thumb_invalid.extend(ids);
    }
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

fn paint_backdrop(file: &str, frame: Option<&PaintFrame>) -> gfx_lib::GraphicBackdrop {
    let resource = frame.map_or(0, |frame| frame.resource);
    gfx_lib::graphic_backdrop(file, resource, None)
}

fn keyed_image(
    image: &Rgba8Image,
    key: PaintKey,
    style: CutoutStyle,
    backdrop: gfx_lib::GraphicBackdrop,
) -> Option<Image> {
    let width = image.width;
    let mut pixels = image.pixels.clone();
    let background = gfx_lib::CLIENT_BACKGROUND;
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let transparent = key.is_transparent([pixel[0], pixel[1], pixel[2], pixel[3]]);
        let cutout = key.is_cutout([pixel[0], pixel[1], pixel[2], pixel[3]]);
        if transparent {
            match backdrop {
                gfx_lib::GraphicBackdrop::SeeThrough => pixel.copy_from_slice(&[0, 0, 0, 0]),
                gfx_lib::GraphicBackdrop::NearBlack => {
                    pixel.copy_from_slice(&[background[0], background[1], background[2], 255])
                }
            }
        } else if cutout {
            match style {
                CutoutStyle::Transparent => pixel.copy_from_slice(&[0, 0, 0, 0]),
                CutoutStyle::DarkChecker => {
                    let x = index as u32 % width;
                    let y = index as u32 / width;
                    let cell = (x / THUMB_CUTOUT_CELL) + (y / THUMB_CUTOUT_CELL);
                    let color = if cell.is_multiple_of(2) {
                        DARK_CHECKER_A
                    } else {
                        DARK_CHECKER_B
                    };
                    pixel.copy_from_slice(&[color[0], color[1], color[2], 255]);
                }
            }
        } else {
            pixel[3] = 255;
        }
    }
    Image::from_rgba(image.width, image.height, pixels).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CutoutStyle {
    /// The canvas draws a screen-space dark checker overlay for cut-out pixels.
    Transparent,
    /// Thumbnails bake a darker checker into cut-out pixels.
    DarkChecker,
}

fn frame_dims(doc: &GfxPaintDocument) -> (u32, u32) {
    doc.frames
        .get(doc.current_frame)
        .map(|frame| (frame.rect.width, frame.rect.height))
        .unwrap_or((0, 0))
}

fn flatten_layers(layers: &[PaintLayer], width: u32, height: u32, key: PaintKey) -> Rgba8Image {
    let transparent = key.erase_pixel();
    let mut pixels = transparent.repeat((width as usize) * (height as usize));
    for layer in layers.iter().filter(|layer| layer.visible) {
        let copy_w = layer.image.width.min(width);
        let copy_h = layer.image.height.min(height);
        for y in 0..copy_h {
            for x in 0..copy_w {
                let at = ((y as usize * layer.image.width as usize) + x as usize) * 4;
                let Some(pixel) = layer.image.pixels.get(at..at + 4) else {
                    continue;
                };
                if key.is_transparent([pixel[0], pixel[1], pixel[2], pixel[3]]) {
                    continue;
                }
                let dest = ((y as usize * width as usize) + x as usize) * 4;
                if let Some(slot) = pixels.get_mut(dest..dest + 4) {
                    slot.copy_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
                }
            }
        }
    }
    Rgba8Image {
        width,
        height,
        pixels,
    }
}

fn composite_image(doc: &GfxPaintDocument) -> Option<Image> {
    let (width, height) = frame_dims(doc);
    if width == 0 || height == 0 {
        return None;
    }
    let flat = flatten_layers(&doc.layers, width, height, doc.key);
    let backdrop = paint_backdrop(&doc.file, doc.frames.get(doc.current_frame));
    keyed_image(&flat, doc.key, CutoutStyle::Transparent, backdrop)
}

fn invalidate_caches(doc: &mut GfxPaintDocument) {
    doc.display_cache = None;
    doc.cutout_cache = None;
    doc.onion_cache = None;
}

fn ensure_display_cache(doc: &mut GfxPaintDocument) {
    if doc.display_cache.is_none() {
        doc.display_cache = composite_image(doc);
    }
}

/// Dark checkerboard overlay for black pixels on a pixel-keyed hat sheet.
/// The regular display image makes key-coloured and cut-out pixels alpha 0;
/// this overlay fills only the cut-out pixels with a clearly darker checker so
/// they look transparent while still distinct from the see-through key holes.
fn ensure_cutout_overlay(doc: &mut GfxPaintDocument) -> Option<Image> {
    if !doc.key.has_cutout() {
        return None;
    }
    let zoom = doc.zoom.max(1);
    if let Some((cached_zoom, cached)) = &doc.cutout_cache
        && *cached_zoom == zoom
    {
        return cached.clone();
    }
    let (width, height) = frame_dims(doc);
    if width == 0 || height == 0 {
        doc.cutout_cache = Some((zoom, None));
        return None;
    }
    let flat = flatten_layers(&doc.layers, width, height, doc.key);
    let out_w = width.checked_mul(zoom)?;
    let out_h = height.checked_mul(zoom)?;
    let mut pixels = vec![0u8; out_w as usize * out_h as usize * 4];
    let mut any = false;
    let zoom_i = i32::try_from(zoom).ok()?;
    for y in 0..height {
        for x in 0..width {
            let at = ((y as usize * width as usize) + x as usize) * 4;
            let Some(pixel) = flat.pixels.get(at..at + 4) else {
                continue;
            };
            if !doc.key.is_cutout([pixel[0], pixel[1], pixel[2], pixel[3]]) {
                continue;
            }
            any = true;
            let base_x = x as i32 * zoom_i;
            let base_y = y as i32 * zoom_i;
            for dy in 0..zoom_i {
                for dx in 0..zoom_i {
                    let px = base_x + dx;
                    let py = base_y + dy;
                    let cell = px.div_euclid(DARK_CHECKER_CELL) + py.div_euclid(DARK_CHECKER_CELL);
                    let color = if cell.rem_euclid(2) == 0 {
                        DARK_CHECKER_A
                    } else {
                        DARK_CHECKER_B
                    };
                    let dst = ((py as u32 * out_w + px as u32) * 4) as usize;
                    if let Some(slot) = pixels.get_mut(dst..dst + 4) {
                        slot.copy_from_slice(&[color[0], color[1], color[2], 255]);
                    }
                }
            }
        }
    }
    let image = if any {
        Image::from_rgba(out_w, out_h, pixels).ok()
    } else {
        None
    };
    doc.cutout_cache = Some((zoom, image.clone()));
    image
}

fn body_gender(doc: &GfxPaintDocument, file: &str) -> Gender {
    match doc.body_male {
        Some(true) => Gender::Male,
        Some(false) => Gender::Female,
        None => {
            if gfx_lib::paperdoll_is_male(file) {
                Gender::Male
            } else {
                Gender::Female
            }
        }
    }
}

fn body_equip_slot(kind: SheetKind) -> Option<EquipSlot> {
    Some(match kind {
        SheetKind::Boots => EquipSlot::Boots,
        SheetKind::Armor => EquipSlot::Armor,
        SheetKind::Hat => EquipSlot::Hat,
        SheetKind::Weapon => EquipSlot::Weapon,
        SheetKind::Shield => EquipSlot::Shield,
        _ => return None,
    })
}

/// Builds (and caches) the see-through reference body behind the painted
/// paperdoll frame. The layer plan, crops and offsets come from the renderer's
/// client composition; nothing here is part of the document's layers.
fn ensure_body_reference(doc: &mut GfxPaintDocument) -> Option<BodyReference> {
    let kind = gfx_lib::paperdoll_slot(&doc.file)?;
    if !doc.body_show {
        return None;
    }
    let frame = doc.frames.get(doc.current_frame)?;
    let offset = match frame.role {
        SheetRole::Paperdoll { offset, .. } => offset,
        _ => 0,
    };
    let (direction, action, step) = paperdoll_pose(kind, offset);
    let gender = body_gender(doc, &doc.file);
    let skin_rows = crate::gfx_preview::body_skins(&doc.bitmap_source).max(1);
    let skin = doc.body_skin.max(0).min(i64::from(skin_rows) - 1);
    let strength = doc.body_strength.clamp(10, 100);
    let key = BodyCacheKey {
        file: doc.file.clone(),
        entry_id: doc.entry_id,
        resource: frame.resource,
        frame: frame.rect,
        pose: (direction, action, step),
        gender,
        skin,
        strength,
    };
    if let Some((cached, reference)) = &doc.body_cache
        && cached == &key
    {
        return reference.clone();
    }
    let reference = compose_body_reference(
        &doc.bitmap_source,
        &BodyFrameSpec {
            file: &doc.file,
            entry_id: doc.entry_id,
            resource: frame.resource,
            rect: frame.rect,
            kind,
            offset,
            gender,
            skin,
            strength,
        },
    );
    doc.body_cache = Some((key, reference.clone()));
    reference
}

/// Every paperdoll pose worth trying, in the order the frame itself, then the
/// other side, then nearby actions and steps are preferred.
fn pose_candidates(kind: SheetKind, offset: u32) -> Vec<(Direction, CharacterAction, u8)> {
    use CharacterAction::{Attack, Cast, Ranged, SitChair, SitFloor, Stand, Walk};
    let desired = paperdoll_pose(kind, offset);
    let actions = [
        (Stand, 0u8),
        (Walk, 0),
        (Walk, 1),
        (Walk, 2),
        (Walk, 3),
        (Attack, 0),
        (Attack, 1),
        (Cast, 0),
        (Ranged, 1),
        (SitChair, 0),
        (SitFloor, 0),
    ];
    let mut all = Vec::new();
    for direction in [Direction::Down, Direction::Left] {
        for (action, step) in actions {
            all.push((direction, action, step));
        }
    }
    let rank = |pose: &(Direction, CharacterAction, u8)| -> i32 {
        let (direction, action, step) = *pose;
        let wanted = desired;
        let dir_cost = i32::from(direction != wanted.0) * 100;
        if (direction, action, step) == wanted {
            return 0;
        }
        let action_index = |a: CharacterAction| -> i32 {
            match a {
                Stand => 0,
                Walk => 1,
                Attack => 2,
                Cast => 3,
                Ranged => 4,
                SitChair => 5,
                SitFloor => 6,
            }
        };
        let d_action = (action_index(action) - action_index(wanted.1)).abs() * 10;
        let d_step = (i32::from(step) - i32::from(wanted.2)).abs();
        dir_cost + d_action + d_step
    };
    all.sort_by_key(|pose| rank(pose));
    all
}

pub(crate) fn compose_body_reference(
    source: &AppBitmapSource,
    spec: &BodyFrameSpec<'_>,
) -> Option<BodyReference> {
    type ChosenPlan = (
        (Direction, CharacterAction, u8),
        Vec<eostudio_render::CharacterLayer>,
        usize,
        bool,
    );
    let kind = spec.kind;
    let tables = source.client_tables();
    let build_parts = |gender: Gender| -> (Appearance, Equipment) {
        let mut appearance = Appearance::new(gender);
        appearance.skin = spec.skin;
        let mut equipment = Equipment::none();
        if kind == SheetKind::Hair {
            let base = gfx_lib::entry_resources(spec.file, spec.entry_id)
                .into_iter()
                .next()
                .unwrap_or(spec.resource);
            let colour = spec.resource.saturating_sub(base) / 4;
            appearance.hair_style = i64::from(spec.entry_id);
            appearance.hair_color = i64::from(colour.min(9));
        } else if let Some(slot) = body_equip_slot(kind) {
            let doll = DollGraphic::with_slot(i64::from(spec.entry_id), slot);
            match slot {
                EquipSlot::Armor => equipment.armor = Some(doll),
                EquipSlot::Boots => equipment.boots = Some(doll),
                EquipSlot::Hat => equipment.hat = Some(doll),
                EquipSlot::Weapon => equipment.weapon = Some(doll),
                EquipSlot::Shield => equipment.shield = Some(doll),
            }
        }
        (appearance, equipment)
    };
    let file_gender = if gfx_lib::paperdoll_is_male(spec.file) {
        Gender::Male
    } else {
        Gender::Female
    };
    let (placement_appearance, placement_equipment) = build_parts(file_gender);
    let gfx = u16::try_from(gfx_lib::library_number(spec.file).unwrap_or(0)).ok()?;
    let mut chosen: Option<ChosenPlan> = None;
    // First a pose that draws this exact frame (nearest first); if the client
    // never draws it, the nearest pose that draws another picture of the same
    // kind, so the body still sits at the kind's real layer offset.
    for pose in pose_candidates(kind, spec.offset) {
        let plan = eostudio_render::character_layer_plan(
            &tables,
            placement_appearance,
            placement_equipment,
            pose.0,
            pose.1,
            pose.2,
        );
        if let Some(index) = plan
            .iter()
            .position(|layer| layer.gfx == gfx && layer.resource == spec.resource)
        {
            chosen = Some((pose, plan, index, true));
            break;
        }
        if chosen.is_none()
            && let Some(index) = plan.iter().position(|layer| layer.gfx == gfx)
        {
            chosen = Some((pose, plan, index, false));
        }
    }
    let (pose, placement_plan, piece_index, piece_drawn) = chosen?;
    let body_plan = if spec.gender == file_gender {
        placement_plan.clone()
    } else {
        let (appearance, equipment) = build_parts(spec.gender);
        eostudio_render::character_layer_plan(
            &tables, appearance, equipment, pose.0, pose.1, pose.2,
        )
    };
    let body_indices: Vec<usize> = body_plan
        .iter()
        .enumerate()
        .filter(|(_, layer)| layer.is_body())
        .map(|(index, _)| index)
        .collect();
    if body_indices.is_empty() {
        return None;
    }
    let placement_body_indices: Vec<usize> = placement_plan
        .iter()
        .enumerate()
        .filter(|(_, layer)| layer.is_body())
        .map(|(index, _)| index)
        .collect();
    let behind_art = placement_body_indices
        .iter()
        .any(|index| *index < piece_index);
    let piece = &placement_plan[piece_index];
    let crop_origin = piece.crop.map_or((0, 0), |crop| (crop.x, crop.y));
    let frame_in_cell = (
        piece.offset.0 + i32::try_from(spec.rect.x).unwrap_or(0) - crop_origin.0,
        piece.offset.1 + i32::try_from(spec.rect.y).unwrap_or(0) - crop_origin.1,
    );
    let compose: Vec<ComposeLayer> = body_plan
        .iter()
        .filter(|layer| layer.is_body())
        .map(|layer| layer.compose())
        .collect();
    let cell = source.compose_cell(
        eostudio_render::PLAYER_FRAME_WIDTH as u32,
        eostudio_render::PLAYER_FRAME_HEIGHT as u32,
        &compose,
    )?;
    let pixels = source.pixels(cell)?;
    let alpha = (u16::from(spec.strength) * 255 / 100) as u8;
    let mut rgba = pixels.pixels.clone();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            pixel[3] = 0;
        } else {
            pixel[3] = alpha;
        }
    }
    let image = Image::from_rgba(pixels.width, pixels.height, rgba).ok()?;
    Some(BodyReference {
        image,
        behind_art,
        frame_in_cell,
        pose,
        piece_drawn,
    })
}

fn to_egf_image(image: &eostudio_render::Rgba8) -> Rgba8Image {
    Rgba8Image {
        width: image.width,
        height: image.height,
        pixels: image.pixels.clone(),
    }
}

fn resource_image_for(source: &AppBitmapSource, file: &str, resource: u32) -> Option<Rgba8Image> {
    let number = gfx_lib::library_number(file).and_then(|n| u16::try_from(n).ok())?;
    let pixels = source.pixels(BitmapRef::new(number, resource))?;
    Some(to_egf_image(pixels.as_ref()))
}

fn load_frame_layers_for(
    project: &Project,
    file: &str,
    entry_id: u32,
    frame: &PaintFrame,
    source: &AppBitmapSource,
) -> (Vec<PaintLayer>, PaintKey, Option<Rgba8Image>) {
    let resource_image = resource_image_for(source, file, frame.resource);
    let key = PaintKey::for_resource(file, frame.resource, resource_image.as_ref());
    let layer_key = GfxLayerKey::new(file.to_owned(), entry_id, frame.resource, frame.slice);
    if let Some(saved) = project.gfx_frame_layers(&layer_key) {
        return (
            saved
                .layers
                .iter()
                .map(|layer| PaintLayer {
                    name: layer.name.clone(),
                    visible: layer.visible,
                    image: layer.image.clone(),
                })
                .collect(),
            key,
            resource_image,
        );
    }
    let image = resource_image
        .as_ref()
        .and_then(|image| gfx_sheet::slice_image(image, frame.rect))
        .unwrap_or_else(|| Rgba8Image {
            width: frame.rect.width,
            height: frame.rect.height,
            pixels: vec![0u8; frame.rect.width as usize * frame.rect.height as usize * 4],
        });
    (
        vec![PaintLayer {
            name: DEFAULT_LAYER_NAME.to_owned(),
            visible: true,
            image,
        }],
        key,
        resource_image,
    )
}

fn composite_frame_from_project(
    project: &Project,
    file: &str,
    entry_id: u32,
    frame: &PaintFrame,
    source: &AppBitmapSource,
) -> Option<Rgba8Image> {
    let resource = resource_image_for(source, file, frame.resource)?;
    let key = PaintKey::for_resource(file, frame.resource, Some(&resource));
    let layer_key = GfxLayerKey::new(file.to_owned(), entry_id, frame.resource, frame.slice);
    if let Some(saved) = project.gfx_frame_layers(&layer_key) {
        return Some(gfx_layers::flatten_layers(saved, key));
    }
    gfx_sheet::slice_image(&resource, frame.rect)
}

fn ensure_thumb(
    frame: &mut PaintFrame,
    project: &Project,
    file: &str,
    entry_id: u32,
    source: &AppBitmapSource,
) {
    if frame.thumb.is_some() {
        return;
    }
    let resource = match resource_image_for(source, file, frame.resource) {
        Some(image) => image,
        None => return,
    };
    let key = PaintKey::for_resource(file, frame.resource, Some(&resource));
    let layer_key = GfxLayerKey::new(file.to_owned(), entry_id, frame.resource, frame.slice);
    let flat = match project.gfx_frame_layers(&layer_key) {
        Some(saved) => gfx_layers::flatten_layers(saved, key),
        None => match gfx_sheet::slice_image(&resource, frame.rect) {
            Some(image) => image,
            None => return,
        },
    };
    let backdrop = paint_backdrop(file, Some(frame));
    frame.thumb = keyed_image(&flat, key, CutoutStyle::DarkChecker, backdrop);
}

fn ensure_onion_cache(doc: &mut GfxPaintDocument, project: &Project, source: &AppBitmapSource) {
    if !doc.onion_skin || doc.current_frame == 0 {
        doc.onion_cache = None;
        return;
    }
    let previous = doc.current_frame - 1;
    if matches!(&doc.onion_cache, Some((index, _)) if *index == previous) {
        return;
    }
    let Some(frame) = doc.frames.get(previous) else {
        doc.onion_cache = None;
        return;
    };
    let Some(flat) = composite_frame_from_project(project, &doc.file, doc.entry_id, frame, source)
    else {
        doc.onion_cache = None;
        return;
    };
    let key = doc.key;
    let mut pixels = flat.pixels;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if key.is_transparent([pixel[0], pixel[1], pixel[2], pixel[3]]) {
            pixel.copy_from_slice(&[0, 0, 0, 0]);
        } else {
            pixel[3] = 110;
        }
    }
    doc.onion_cache = Image::from_rgba(flat.width, flat.height, pixels)
        .ok()
        .map(|image| (previous, image));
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

fn default_row_name(file: &str) -> &'static str {
    match gfx_lib::library_info(file).map(|info| info.layout) {
        Some(LibraryLayout::Sheets(SheetKind::Hat)) => "Hat",
        Some(LibraryLayout::Sheets(SheetKind::MapItem)) => "Item",
        Some(LibraryLayout::OffsetResources { .. }) => "Icon",
        _ => "Frames",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FramePosition {
    row: String,
    action: String,
    step: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FrameColumnGroup {
    action: String,
    start: usize,
    count: usize,
}

/// Splits one frame caption into its direction row, action group and step.
///
/// NPC/armour captions read `Walk Down 2` (action, direction, step); captions
/// without a direction use the sheet's single default row and either a trailing
/// step number (`Base 1`) or the whole caption as the action (`Ground`).
fn frame_position(file: &str, caption: &str) -> FramePosition {
    let words: Vec<&str> = caption.split_whitespace().collect();
    if let Some(direction_index) = words
        .iter()
        .position(|word| matches!(*word, "Down" | "Left" | "Up" | "Right"))
    {
        let row = words[direction_index].to_owned();
        let mut action = words[..direction_index].join(" ");
        let after = &words[direction_index + 1..];
        let mut step = None;
        if let Some(first) = after.first() {
            if !first.is_empty() && first.chars().all(|ch| ch.is_ascii_digit()) {
                step = Some((*first).to_owned());
                let extra = after[1..].join(" ");
                if !extra.is_empty() {
                    action = format!("{action} {extra}");
                }
            } else {
                let extra = after.join(" ");
                if !extra.is_empty() {
                    action = format!("{action} {extra}");
                }
            }
        }
        if action.trim().is_empty() {
            action = default_row_name(file).to_owned();
        }
        return FramePosition { row, action, step };
    }
    if words.len() >= 2
        && let Some(last) = words.last()
        && !last.is_empty()
        && last.chars().all(|ch| ch.is_ascii_digit())
    {
        return FramePosition {
            row: default_row_name(file).to_owned(),
            action: words[..words.len() - 1].join(" "),
            step: Some((*last).to_owned()),
        };
    }
    FramePosition {
        row: default_row_name(file).to_owned(),
        action: caption.to_owned(),
        step: None,
    }
}

fn compute_frame_grid(file: &str, frames: &[PaintFrame]) -> FrameGrid {
    let mut rows: Vec<String> = Vec::new();
    let mut actions: Vec<(String, Vec<Option<String>>)> = Vec::new();
    let mut positions: Vec<FramePosition> = Vec::with_capacity(frames.len());
    let mut frame_row_of: Vec<usize> = Vec::with_capacity(frames.len());
    let mut frame_actions: Vec<usize> = Vec::with_capacity(frames.len());
    for frame in frames {
        let position = frame_position(file, &frame.caption);
        let row = match rows.iter().position(|candidate| candidate == &position.row) {
            Some(index) => index,
            None => {
                rows.push(position.row.clone());
                rows.len() - 1
            }
        };
        let action_index = match actions
            .iter()
            .position(|(action, _)| action == &position.action)
        {
            Some(index) => index,
            None => {
                actions.push((position.action.clone(), Vec::new()));
                actions.len() - 1
            }
        };
        let steps = &mut actions[action_index].1;
        if !steps.contains(&position.step) {
            steps.push(position.step.clone());
        }
        frame_actions.push(action_index);
        frame_row_of.push(row);
        positions.push(position);
    }
    let mut columns: Vec<(usize, Option<String>)> = Vec::new();
    let mut col_groups: Vec<FrameColumnGroup> = Vec::with_capacity(actions.len());
    for (action_index, (action, steps)) in actions.iter().enumerate() {
        let start = columns.len();
        for step in steps {
            columns.push((action_index, step.clone()));
        }
        col_groups.push(FrameColumnGroup {
            action: action.clone(),
            start,
            count: steps.len(),
        });
    }
    let mut frame_col_of: Vec<usize> = Vec::with_capacity(frames.len());
    for (index, position) in positions.iter().enumerate() {
        let action_index = frame_actions[index];
        let col = columns
            .iter()
            .position(|(column_action, step)| {
                *column_action == action_index && step == &position.step
            })
            .unwrap_or(0);
        frame_col_of.push(col);
    }
    let col_steps: Vec<Option<String>> = columns.iter().map(|(_, step)| step.clone()).collect();
    let content_w = (FRAME_ROW_HEADER_W + 2 + columns.len() as i32 * FRAME_COL_W + 4).max(120);
    let rows_h = rows.len() as i32 * FRAME_ROW_H;
    let content_h = (FRAME_HEADER_H + rows_h + 4).max(FRAME_HEADER_H + 8);
    let cell_rect = |row: usize, col: usize| -> (i32, i32, i32, i32) {
        (
            FRAME_ROW_HEADER_W + 2 + col as i32 * FRAME_COL_W + 1,
            FRAME_HEADER_H + row as i32 * FRAME_ROW_H + 1,
            FRAME_COL_W - 2,
            FRAME_ROW_H - 2,
        )
    };
    let mut cells = Vec::with_capacity(frames.len());
    for index in 0..frames.len() {
        cells.push(cell_rect(frame_row_of[index], frame_col_of[index]));
    }
    let mut cell_frame: Vec<Option<usize>> = vec![None; rows.len() * columns.len()];
    for index in 0..frames.len() {
        let slot = frame_row_of[index] * columns.len() + frame_col_of[index];
        cell_frame[slot] = Some(index);
    }
    let mut grid_cells = Vec::with_capacity(rows.len() * columns.len());
    for row in 0..rows.len() {
        for col in 0..columns.len() {
            let (x, y, w, h) = cell_rect(row, col);
            grid_cells.push((x, y, w, h, cell_frame[row * columns.len() + col]));
        }
    }
    FrameGrid {
        rows,
        col_steps,
        col_groups,
        col_of: frame_col_of,
        row_of: frame_row_of,
        cells,
        grid_cells,
        content_size: (content_w, content_h),
    }
}

struct FrameGrid {
    rows: Vec<String>,
    col_steps: Vec<Option<String>>,
    col_groups: Vec<FrameColumnGroup>,
    row_of: Vec<usize>,
    col_of: Vec<usize>,
    cells: Vec<(i32, i32, i32, i32)>,
    grid_cells: Vec<(i32, i32, i32, i32, Option<usize>)>,
    content_size: (i32, i32),
}

fn update_frame_grid_geometry(ui: &mut Ui<Msg>, doc: &mut GfxPaintDocument) {
    let grid = compute_frame_grid(&doc.file, &doc.frames);
    doc.frame_rows = grid.rows;
    doc.frame_col_steps = grid.col_steps;
    doc.frame_col_groups = grid.col_groups;
    doc.frame_cells = grid.cells;
    doc.frame_grid_cells = grid.grid_cells;
    doc.frame_row_of = grid.row_of;
    doc.frame_col_of = grid.col_of;
    doc.frame_grid_size = grid.content_size;
    let canvas = doc.frame_canvas;
    ui[canvas].set_bounds(0, 0, grid.content_size.0, grid.content_size.1);
    draw_frame_grid(ui, doc);
}

fn update_frame_strip_visibility(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let visible = doc.frames.len() > 1;
    ui[doc.frame_strip].set_visible(visible);
    ui[doc.frame_splitter].set_visible(visible);
}

fn draw_grid_checker(d: &mut bevel::Drawing, rect: Rect) {
    if rect.width <= 0 || rect.height <= 0 {
        return;
    }
    d.push_clip(rect);
    let cell = FRAME_GRID_CHECKER;
    let cols = (rect.width + cell - 1) / cell;
    let rows = (rect.height + cell - 1) / cell;
    for row in 0..rows {
        for col in 0..cols {
            let color = if (row + col) % 2 == 0 {
                Color::rgb(0xe4e4e4)
            } else {
                Color::rgb(0xc8c8c8)
            };
            d.fill_rect(
                Rect::new(rect.x + col * cell, rect.y + row * cell, cell, cell),
                color,
            );
        }
    }
    d.pop_clip();
}

fn split_header_label(ui: &Ui<Msg>, label: &str, width: i32) -> (String, String) {
    let full = ellipsize(ui, label, width);
    if ui.text_size(label, false).width <= width {
        return (full, String::new());
    }
    let words: Vec<&str> = label.split_whitespace().collect();
    if words.len() < 2 {
        return (full, String::new());
    }
    let mut best = (1usize, i32::MAX);
    for split in 1..words.len() {
        let first = words[..split].join(" ");
        let second = words[split..].join(" ");
        let widest = ui
            .text_size(&first, false)
            .width
            .max(ui.text_size(&second, false).width);
        if widest < best.1 {
            best = (split, widest);
        }
    }
    (
        ellipsize(ui, &words[..best.0].join(" "), width),
        ellipsize(ui, &words[best.0..].join(" "), width),
    )
}

#[derive(Debug, Clone)]
struct HeaderGroup {
    first: String,
    first_x: i32,
    second: String,
    second_x: i32,
    steps: Vec<(i32, String)>,
    x: i32,
    width: i32,
}

fn compute_header_groups(ui: &Ui<Msg>, doc: &GfxPaintDocument) -> Vec<HeaderGroup> {
    let mut groups = Vec::with_capacity(doc.frame_col_groups.len());
    for (index, group) in doc.frame_col_groups.iter().enumerate() {
        let x = FRAME_ROW_HEADER_W + 2 + group.start as i32 * FRAME_COL_W;
        let width = group.count as i32 * FRAME_COL_W;
        let label_w = (width - 4).max(8);
        let has_step = (0..group.count).any(|offset| {
            doc.frame_col_steps
                .get(group.start + offset)
                .and_then(|step| step.as_ref())
                .is_some()
        });
        let (first, second) = if group.count > 1 || has_step {
            (ellipsize(ui, &group.action, label_w), String::new())
        } else {
            split_header_label(ui, &group.action, label_w)
        };
        let first_w = ui.text_size(&first, false).width;
        let first_x = x + 2 + (label_w - first_w).max(0) / 2;
        let second_w = ui.text_size(&second, false).width;
        let second_x = x + 2 + (label_w - second_w).max(0) / 2;
        let mut steps = Vec::new();
        if second.is_empty() {
            for offset in 0..group.count {
                let Some(step) = doc
                    .frame_col_steps
                    .get(group.start + offset)
                    .and_then(|step| step.clone())
                else {
                    continue;
                };
                let sw = ui.text_size(&step, false).width;
                let sx = x + offset as i32 * FRAME_COL_W + (FRAME_COL_W - sw).max(0) / 2;
                steps.push((sx, step));
            }
        }
        groups.push(HeaderGroup {
            first,
            first_x,
            second,
            second_x,
            steps,
            x,
            width,
        });
        let _ = index;
    }
    groups
}

fn draw_frame_grid(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let scheme = ui.scheme().clone();
    let (width, height) = doc.frame_grid_size;
    let grid_cells = doc.frame_grid_cells.clone();
    let thumbnails: Vec<Option<Image>> = doc.frames.iter().map(|f| f.thumb.clone()).collect();
    let row_labels: Vec<(String, i32)> = doc
        .frame_rows
        .iter()
        .map(|label| {
            let text = ellipsize(ui, label, FRAME_ROW_HEADER_W - 6);
            let text_w = ui.text_size(&text, false).width;
            (text, (FRAME_ROW_HEADER_W - text_w).max(2) / 2)
        })
        .collect();
    let header_groups = compute_header_groups(ui, doc);
    let current = doc.current_frame;
    let hovered = doc.frame_hovered;
    let unsaved = doc.unsaved_frames.clone();
    let backdrop = paint_backdrop(&doc.file, doc.frames.get(current));
    let canvas = doc.frame_canvas;
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, width.max(1), height.max(1));
        d.fill_rect(full, scheme.button_face);
        if grid_cells.is_empty() {
            d.text(
                Point::new(8, 6),
                "No frames in this graphic.",
                scheme.gray_text,
            );
            return;
        }
        // Two-line action group header: group names on line one, wrapped
        // single-column names or step numbers on line two.
        let line1_y = 2;
        let line2_y = FRAME_HEADER_H / 2 + 1;
        for (index, group) in header_groups.iter().enumerate() {
            d.fill_rect(
                Rect::new(group.x, 0, group.width, FRAME_HEADER_H),
                scheme.button_face,
            );
            if index > 0 {
                d.fill_rect(
                    Rect::new(group.x, 2, 1, FRAME_HEADER_H - 4),
                    scheme.button_shadow,
                );
            }
            d.push_clip(Rect::new(
                group.x + 1,
                0,
                (group.width - 2).max(1),
                FRAME_HEADER_H,
            ));
            d.text(
                Point::new(group.first_x, line1_y),
                group.first.clone(),
                scheme.window_text,
            );
            if !group.second.is_empty() {
                d.text(
                    Point::new(group.second_x, line2_y),
                    group.second.clone(),
                    scheme.window_text,
                );
            } else {
                for (x, step) in &group.steps {
                    d.text(Point::new(*x, line2_y), step.clone(), scheme.window_text);
                }
            }
            d.pop_clip();
        }
        // Row headers (directions).
        for (row, (label, label_x)) in row_labels.iter().enumerate() {
            let y = FRAME_HEADER_H + row as i32 * FRAME_ROW_H;
            d.fill_rect(
                Rect::new(0, y, FRAME_ROW_HEADER_W, FRAME_ROW_H),
                scheme.button_face,
            );
            d.text(
                Point::new(*label_x, y + (FRAME_ROW_H - 12) / 2),
                label.clone(),
                scheme.window_text,
            );
            if row > 0 {
                d.fill_rect(
                    Rect::new(2, y, FRAME_ROW_HEADER_W - 4, 1),
                    scheme.button_shadow,
                );
            }
        }
        for (x, y, w, h, frame_index) in grid_cells.iter() {
            let cell = Rect::new(*x, *y, *w, *h);
            let is_current = *frame_index == Some(current);
            d.fill_rect(
                cell,
                if is_current {
                    scheme.highlight
                } else {
                    scheme.window
                },
            );
            let image_area = cell.inset(FRAME_THUMB_INSET);
            match backdrop {
                gfx_lib::GraphicBackdrop::SeeThrough => draw_grid_checker(d, image_area),
                gfx_lib::GraphicBackdrop::NearBlack => {
                    let background = gfx_lib::CLIENT_BACKGROUND;
                    d.fill_rect(
                        image_area,
                        Color::new(background[0], background[1], background[2], 255),
                    );
                }
            }
            if let Some(index) = frame_index
                && let Some(Some(image)) = thumbnails.get(*index)
            {
                let iw = (image.width() as i32).max(1);
                let ih = (image.height() as i32).max(1);
                let scale = (f64::from(image_area.width) / f64::from(iw))
                    .min(f64::from(image_area.height) / f64::from(ih))
                    .max(0.0);
                let dw = ((f64::from(iw) * scale).round() as i32).clamp(1, image_area.width.max(1));
                let dh =
                    ((f64::from(ih) * scale).round() as i32).clamp(1, image_area.height.max(1));
                let dest = Rect::new(
                    image_area.x + (image_area.width - dw) / 2,
                    image_area.y + (image_area.height - dh) / 2,
                    dw,
                    dh,
                );
                let source = Rect::new(0, 0, iw, ih);
                d.image_part(dest, image, source);
            }
            d.frame_rect(
                cell,
                if is_current {
                    scheme.window_frame
                } else {
                    scheme.button_shadow
                },
            );
            if is_current {
                d.frame_rect(cell.inset(1), scheme.highlight);
            }
            if *frame_index == hovered && !is_current {
                d.frame_rect(cell.inset(1), scheme.hot_light);
            }
            if let Some(index) = frame_index
                && let Some((resource, slice)) = caption_frame_id(doc, *index)
                && unsaved.contains(&(resource, slice))
            {
                let mark = Rect::new(cell.x + cell.width - 8, cell.y + 3, 5, 5);
                d.fill_rect(mark, Color::rgb(0xd02020));
                d.frame_rect(mark, Color::rgb(0xffffff));
            }
        }
    });
}

fn caption_frame_id(doc: &GfxPaintDocument, index: usize) -> Option<(u32, usize)> {
    doc.frames
        .get(index)
        .map(|frame| (frame.resource, frame.slice))
}

fn draw_checker_and_canvas(ui: &mut Ui<Msg>, doc: &mut GfxPaintDocument) {
    ensure_display_cache(doc);
    let cutout = ensure_cutout_overlay(doc);
    let body = ensure_body_reference(doc);
    let scheme = ui.scheme().clone();
    let (canvas_w, canvas_h) = doc.canvas_size;
    let (img_w, img_h) = frame_dims(doc);
    let zoom = i32::try_from(doc.zoom).unwrap_or(1).max(1);
    let (pan_x, pan_y) = doc
        .frame_view()
        .map(|view| (view.pan.x, view.pan.y))
        .unwrap_or((0, 0));
    let frame_w = (img_w as i32).saturating_mul(zoom);
    let frame_h = (img_h as i32).saturating_mul(zoom);
    let origin_x = (canvas_w - frame_w) / 2 + pan_x;
    let origin_y = (canvas_h - frame_h) / 2 + pan_y;
    let checker = doc.display_cache.clone();
    let cutout = cutout.clone();
    let onion = doc.onion_cache.clone().map(|(_, image)| image);
    let selection = doc.drag_selection.or_else(|| doc.selection());
    let hover = doc.hover;
    let empty = doc.layers.is_empty();
    let backdrop = paint_backdrop(&doc.file, doc.frames.get(doc.current_frame));
    let canvas = doc.canvas;
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, canvas_w.max(1), canvas_h.max(1));
        // Dark surround so the frame edges are unmistakable.
        d.fill_rect(full, Color::rgb(0x2f343b));
        if !empty && img_w > 0 && img_h > 0 {
            let frame_rect = Rect::new(origin_x, origin_y, frame_w.max(1), frame_h.max(1));
            d.push_clip(full);
            match backdrop {
                gfx_lib::GraphicBackdrop::SeeThrough => {
                    // Checkerboard over the frame area, in screen pixels.
                    let cell = 8;
                    let left = origin_x.max(0);
                    let top = origin_y.max(0);
                    let right = (origin_x + frame_w).min(canvas_w);
                    let bottom = (origin_y + frame_h).min(canvas_h);
                    if right > left && bottom > top {
                        let start_col = (left - origin_x).div_euclid(cell);
                        let start_row = (top - origin_y).div_euclid(cell);
                        let end_col = ((right - origin_x).max(1) - 1).div_euclid(cell) + 1;
                        let end_row = ((bottom - origin_y).max(1) - 1).div_euclid(cell) + 1;
                        d.push_clip(Rect::new(left, top, right - left, bottom - top));
                        for row in start_row..end_row {
                            for col in start_col..end_col {
                                let x = origin_x + col * cell;
                                let y = origin_y + row * cell;
                                let color = if (row + col) % 2 == 0 {
                                    Color::rgb(0xe4e4e4)
                                } else {
                                    Color::rgb(0xc8c8c8)
                                };
                                d.fill_rect(Rect::new(x, y, cell, cell), color);
                            }
                        }
                        d.pop_clip();
                    }
                }
                gfx_lib::GraphicBackdrop::NearBlack => {
                    let background = gfx_lib::CLIENT_BACKGROUND;
                    d.fill_rect(
                        frame_rect,
                        Color::new(background[0], background[1], background[2], 255),
                    );
                }
            }
            if let Some(image) = onion.as_ref() {
                d.image_stretched(frame_rect, image);
            }
            let body_rect = body.as_ref().map(|body| {
                Rect::new(
                    origin_x - body.frame_in_cell.0.saturating_mul(zoom),
                    origin_y - body.frame_in_cell.1.saturating_mul(zoom),
                    eostudio_render::PLAYER_FRAME_WIDTH.saturating_mul(zoom),
                    eostudio_render::PLAYER_FRAME_HEIGHT.saturating_mul(zoom),
                )
            });
            if let (Some(body), Some(rect)) = (body.as_ref(), body_rect)
                && body.behind_art
            {
                d.image_stretched(rect, &body.image);
            }
            if let Some(image) = checker.as_ref() {
                d.image_stretched(frame_rect, image);
            }
            if let Some(image) = cutout.as_ref() {
                d.image_stretched(frame_rect, image);
            }
            if let (Some(body), Some(rect)) = (body.as_ref(), body_rect)
                && !body.behind_art
            {
                d.image_stretched(rect, &body.image);
            }
            if zoom >= PIXEL_GRID_ZOOM as i32 {
                let grid_color = Color::new(60, 70, 80, 90);
                for x in 0..=img_w as i32 {
                    let sx = origin_x + x * zoom;
                    if sx >= 0 && sx <= canvas_w {
                        d.line(
                            Point::new(sx, origin_y.max(0)),
                            Point::new(sx, (origin_y + frame_h).min(canvas_h)),
                            grid_color,
                        );
                    }
                }
                for y in 0..=img_h as i32 {
                    let sy = origin_y + y * zoom;
                    if sy >= 0 && sy <= canvas_h {
                        d.line(
                            Point::new(origin_x.max(0), sy),
                            Point::new((origin_x + frame_w).min(canvas_w), sy),
                            grid_color,
                        );
                    }
                }
            }
            if let Some(rect) = selection {
                let dest = Rect::new(
                    origin_x + rect.x as i32 * zoom,
                    origin_y + rect.y as i32 * zoom,
                    (rect.width as i32 * zoom).max(1),
                    (rect.height as i32 * zoom).max(1),
                );
                draw_marching_ants(d, dest, scheme.highlight, Color::rgb(0xffffff));
            }
            if let Some((x, y)) = hover {
                let cell = Rect::new(
                    origin_x + x * zoom,
                    origin_y + y * zoom,
                    zoom.max(1),
                    zoom.max(1),
                );
                d.frame_rect(cell, Color::rgb(0x000000));
                if cell.width > 2 && cell.height > 2 {
                    d.frame_rect(cell.inset(1), Color::rgb(0xffffff));
                }
            }
            // Frame edge.
            d.frame_rect(frame_rect, Color::rgb(0x101418));
            d.pop_clip();
        } else {
            d.text(
                Point::new(12, 12),
                "This graphic has no bitmap.",
                Color::rgb(0xd0d0d0),
            );
        }
        d.edge(full, EdgeStyle::SunkenThin);
    });
}

fn draw_marching_ants(d: &mut bevel::Drawing, rect: Rect, dark: Color, light: Color) {
    if rect.width <= 0 || rect.height <= 0 {
        return;
    }
    let dash = 4;
    let mut x = rect.x;
    while x < rect.right() {
        let len = dash.min(rect.right() - x);
        d.fill_rect(Rect::new(x, rect.y, len, 1), dark);
        d.fill_rect(Rect::new(x, rect.bottom() - 1, len, 1), dark);
        x += dash * 2;
    }
    let mut x = rect.x + dash;
    while x < rect.right() {
        let len = dash.min(rect.right() - x);
        d.fill_rect(Rect::new(x, rect.y, len, 1), light);
        d.fill_rect(Rect::new(x, rect.bottom() - 1, len, 1), light);
        x += dash * 2;
    }
    let mut y = rect.y;
    while y < rect.bottom() {
        let len = dash.min(rect.bottom() - y);
        d.fill_rect(Rect::new(rect.x, y, 1, len), dark);
        d.fill_rect(Rect::new(rect.right() - 1, y, 1, len), dark);
        y += dash * 2;
    }
    let mut y = rect.y + dash;
    while y < rect.bottom() {
        let len = dash.min(rect.bottom() - y);
        d.fill_rect(Rect::new(rect.x, y, 1, len), light);
        d.fill_rect(Rect::new(rect.right() - 1, y, 1, len), light);
        y += dash * 2;
    }
}

fn draw_layers_canvas(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let (scroll_w, scroll_h) = doc.layers_scroll_size;
    let client_h = (scroll_h - 4).max(1);
    let rows_height = (doc.layers.len() as i32 * LAYER_ROW).max(LAYER_ROW);
    let vscroll = rows_height > client_h;
    let width = (scroll_w - 4 - if vscroll { LAYER_SCROLLBAR } else { 0 }).max(20);
    let height = rows_height.max(client_h).max(LAYER_ROW);
    let canvas = doc.layers_canvas;
    ui[canvas].set_bounds(0, 0, width, height);
    let scheme = ui.scheme().clone();
    let selected = doc.selected;
    let len = doc.layers.len();
    let rows: Vec<(String, bool, bool)> = doc
        .layers
        .iter()
        .rev()
        .map(|layer| {
            (
                ellipsize(ui, &layer.name, (width - EYE_WIDTH - 6).max(20)),
                layer.visible,
                false,
            )
        })
        .collect();
    let eye = icons::image(Icon::Eye);
    let eye_hidden = icons::image(Icon::EyeHidden);
    let drop = doc.layer_drop;
    let drop_row = drop.map(|target| len.saturating_sub(1 + target));
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, width, height);
        d.fill_rect(full, scheme.window);
        if rows.is_empty() {
            d.text(Point::new(6, 4), "No layers", scheme.gray_text);
            return;
        }
        for (visual_row, (caption, visible, _)) in rows.iter().enumerate() {
            let y = visual_row as i32 * LAYER_ROW;
            let actual = len.saturating_sub(1 + visual_row);
            let is_selected = actual == selected;
            let row = Rect::new(0, y, width, LAYER_ROW);
            if is_selected {
                d.fill_rect(row, scheme.highlight);
            }
            let eye_rect = Rect::new(2, y + 2, 16, 16);
            d.image(
                Point::new(eye_rect.x, eye_rect.y),
                if *visible { &eye } else { &eye_hidden },
            );
            let text_color = if is_selected {
                scheme.highlight_text
            } else if *visible {
                scheme.window_text
            } else {
                scheme.gray_text
            };
            d.push_clip(Rect::new(
                EYE_WIDTH,
                y,
                (width - EYE_WIDTH).max(1),
                LAYER_ROW,
            ));
            d.text(
                Point::new(EYE_WIDTH + 3, y + 3),
                caption.clone(),
                text_color,
            );
            d.pop_clip();
        }
        if let Some(row) = drop_row {
            let y = (row as i32 * LAYER_ROW).clamp(0, height - 2);
            d.fill_rect(Rect::new(0, y, width, 2), scheme.highlight);
        }
    });
}

fn palette_height(doc: &GfxPaintDocument) -> i32 {
    if doc.recent.is_empty() {
        PALETTE_HEIGHT_BASE
    } else {
        PALETTE_HEIGHT_RECENT
    }
}

fn draw_palette(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let scheme = ui.scheme().clone();
    let color = doc.color;
    let recent = doc.recent.clone();
    let width = doc.palette_width.max(180);
    let height = palette_height(doc);
    let canvas = doc.palette_canvas;
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, width, height);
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
                d.frame_rect(rect.inset(-1), scheme.highlight);
                d.frame_rect(rect, scheme.highlight);
            }
        }
        if !recent.is_empty() {
            d.text(
                Point::new(PALETTE_X, RECENT_LABEL_Y),
                "Recent",
                scheme.gray_text,
            );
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
        }
        d.frame_rect(full, scheme.button_shadow);
    });
}

fn draw_current_swatch(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let scheme = ui.scheme().clone();
    let color = doc.color;
    let fill = Color::new(color[0], color[1], color[2], 255);
    let canvas = doc.current_swatch;
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, 24, 24);
        d.fill_rect(full, fill);
        d.frame_rect(full, scheme.window_frame);
        d.frame_rect(full.inset(2), scheme.button_shadow);
    });
}

fn frame_irect(rect: SheetRect) -> IRect {
    let conv = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
    IRect::new(
        conv(rect.x),
        conv(rect.y),
        conv(rect.width),
        conv(rect.height),
    )
}

fn npc_pose(role: SheetRole) -> (Direction, NpcAction, u8) {
    let SheetRole::Npc { offset, front, .. } = role else {
        return (Direction::Down, NpcAction::Stand, 0);
    };
    let direction = if front {
        Direction::Down
    } else {
        Direction::Left
    };
    match offset {
        0 => (direction, NpcAction::Stand, 0),
        1 => (direction, NpcAction::Stand, 1),
        4..=7 => (direction, NpcAction::Walk, (offset - 4) as u8),
        8..=11 => (direction, NpcAction::Walk, (offset - 8) as u8),
        12 | 14 => (direction, NpcAction::Attack, 0),
        13 | 15 => (direction, NpcAction::Attack, 1),
        16 | 17 => (direction, NpcAction::AltAttack, 0),
        _ => (direction, NpcAction::Stand, 0),
    }
}

fn paperdoll_pose(kind: SheetKind, offset: u32) -> (Direction, CharacterAction, u8) {
    use CharacterAction::{Attack, Cast, Ranged, SitChair, SitFloor, Stand, Walk};
    use Direction::{Down, Left};
    match kind {
        SheetKind::Hair => match offset % 4 {
            2 | 3 => (Left, Stand, 0),
            _ => (Down, Stand, 0),
        },
        SheetKind::Hat => match offset {
            2 => (Left, Stand, 0),
            _ => (Down, Stand, 0),
        },
        SheetKind::Boots => match offset {
            0 => (Down, Stand, 0),
            1 => (Left, Stand, 0),
            2..=5 => (Down, Walk, (offset - 2) as u8),
            6..=9 => (Left, Walk, (offset - 6) as u8),
            10 => (Down, Attack, 1),
            11 => (Left, Attack, 1),
            12 => (Down, SitChair, 0),
            13 => (Left, SitChair, 0),
            14 => (Down, SitFloor, 0),
            15 => (Left, SitFloor, 0),
            _ => (Down, Stand, 0),
        },
        SheetKind::Armor => match offset {
            0 => (Down, Stand, 0),
            1 => (Left, Stand, 0),
            2..=5 => (Down, Walk, (offset - 2) as u8),
            6..=9 => (Left, Walk, (offset - 6) as u8),
            10 => (Down, Cast, 0),
            11 => (Left, Cast, 0),
            12 => (Down, Attack, 0),
            13 => (Down, Attack, 1),
            14 => (Left, Attack, 0),
            15 => (Left, Attack, 1),
            16 => (Down, SitChair, 0),
            17 => (Left, SitChair, 0),
            18 => (Down, SitFloor, 0),
            19 => (Left, SitFloor, 0),
            20 => (Down, Ranged, 1),
            21 => (Left, Ranged, 1),
            _ => (Down, Stand, 0),
        },
        SheetKind::Weapon => match offset {
            0 => (Down, Stand, 0),
            1 => (Left, Stand, 0),
            2..=5 => (Down, Walk, (offset - 2) as u8),
            6..=9 => (Left, Walk, (offset - 6) as u8),
            10 => (Down, Cast, 0),
            11 => (Left, Cast, 0),
            12 => (Down, Attack, 0),
            13 => (Down, Attack, 1),
            14 => (Left, Attack, 0),
            15 => (Left, Attack, 1),
            16 => (Down, Attack, 1),
            17 => (Down, Ranged, 1),
            18 => (Left, Ranged, 1),
            _ => (Down, Stand, 0),
        },
        SheetKind::Shield => match offset {
            0 => (Down, Stand, 0),
            1 => (Left, Stand, 0),
            2..=5 => (Down, Walk, (offset - 2) as u8),
            6..=9 => (Left, Walk, (offset - 6) as u8),
            10 => (Down, Cast, 0),
            11 => (Left, Cast, 0),
            12 => (Down, Attack, 0),
            13 => (Down, Attack, 1),
            14 => (Left, Attack, 0),
            15 => (Left, Attack, 1),
            _ => (Down, Stand, 0),
        },
        _ => (Down, Stand, 0),
    }
}

pub(crate) fn client_subject(doc: &GfxPaintDocument, project: &Project) -> Option<ClientSubject> {
    let frame = doc.frames.get(doc.current_frame)?;
    let file = doc.file.as_str();
    let resource = frame.resource;
    let src_rect = Some(frame_irect(frame.rect));
    if gfx_lib::is_interface_library(file) {
        return Some(ClientSubject::Picture {
            file: file.to_owned(),
            resource,
            src_rect,
        });
    }
    if eostudio_core::gfx_usage::is_map_library(project, file) {
        let resolved =
            client_view::resolved_layer(project, file, doc.client_state.layer.as_deref());
        let plain = resolved
            .is_none_or(|(_, layer)| i64::from(resource) <= i64::from(layer.resource_offset));
        if plain {
            return Some(ClientSubject::Picture {
                file: file.to_owned(),
                resource,
                src_rect,
            });
        }
        return Some(ClientSubject::MapGraphic {
            file: file.to_owned(),
            resource,
            src_rect,
        });
    }
    let layout = gfx_lib::library_info(file)?.layout;
    let playing = doc.client_state.playing;
    let clock = doc.client_state.clock;
    match layout {
        LibraryLayout::Sheets(SheetKind::Npc) => {
            let (base_direction, action, mut step) = npc_pose(frame.role);
            let direction = doc.client_state.effective_direction(base_direction);
            let graphic = i64::from(doc.entry_id);
            if playing {
                step = match action {
                    NpcAction::Stand => {
                        let tables = doc.bitmap_source.client_tables();
                        let idle = eostudio_render::npc_graphic_info_with(&tables, graphic)
                            .is_some_and(|info| info.idle_animation);
                        clock.npc_idle_frame(idle)
                    }
                    NpcAction::Walk | NpcAction::Attack | NpcAction::AltAttack => {
                        (clock.animate_passes() % 4) as u8
                    }
                };
            }
            Some(ClientSubject::Npc {
                graphic,
                direction,
                action,
                frame: step,
            })
        }
        LibraryLayout::CharacterBodies => {
            let role = frame.role;
            let (skin, gender, direction, action, step) = match role {
                SheetRole::Body {
                    action,
                    skin,
                    gender,
                    facing,
                    frame: step,
                } => {
                    use eostudio_core::gfx_sheet::BodyAction;
                    let direction = if facing == 0 {
                        Direction::Down
                    } else {
                        Direction::Left
                    };
                    let gender = if gender == 0 {
                        Gender::Female
                    } else {
                        Gender::Male
                    };
                    let (action, step) = match action {
                        BodyAction::Stand => (CharacterAction::Stand, 0),
                        BodyAction::Walk => (CharacterAction::Walk, step),
                        BodyAction::Attack => (CharacterAction::Attack, step),
                        BodyAction::Cast => (CharacterAction::Cast, 0),
                        BodyAction::ChairSit => (CharacterAction::SitChair, 0),
                        BodyAction::FloorSit => (CharacterAction::SitFloor, 0),
                        BodyAction::Ranged => (CharacterAction::Ranged, 1),
                        BodyAction::Face | BodyAction::Kind => (CharacterAction::Stand, 0),
                    };
                    (skin, gender, direction, action, step)
                }
                _ => (
                    doc.entry_id,
                    Gender::Female,
                    Direction::Down,
                    CharacterAction::Stand,
                    0,
                ),
            };
            let direction = doc.client_state.effective_direction(direction);
            let step = if playing {
                match action {
                    CharacterAction::Walk
                    | CharacterAction::Attack
                    | CharacterAction::Cast
                    | CharacterAction::Ranged => (clock.animate_passes() % 4) as u8,
                    CharacterAction::Stand
                    | CharacterAction::SitFloor
                    | CharacterAction::SitChair => step,
                }
            } else {
                step
            };
            Some(ClientSubject::Body {
                skin,
                gender,
                direction,
                action,
                frame: step,
            })
        }
        LibraryLayout::Sheets(SheetKind::MapItem) => Some(ClientSubject::GroundItem {
            graphic: i64::from(doc.entry_id),
        }),
        LibraryLayout::Sheets(SheetKind::Effect) => {
            let mut effect_frame = match frame.role {
                SheetRole::Effect { frame, .. } => frame,
                _ => 0,
            };
            let graphic = i64::from(doc.entry_id);
            if playing
                && let Ok(effect_id) = u8::try_from(graphic.saturating_sub(1))
                && let Some(timing) = eostudio_render::effect_timing_with(
                    &doc.bitmap_source.client_tables(),
                    effect_id,
                )
                && timing.frames > 0
            {
                effect_frame = (clock.animate_passes() % u64::from(timing.frames)) as u32;
            }
            Some(ClientSubject::Effect {
                graphic,
                frame: effect_frame,
                direction: doc.client_state.effective_direction(Direction::Down),
                target: crate::client_view::EffectTarget::Character,
            })
        }
        LibraryLayout::Sheets(kind) if gfx_lib::paperdoll_slot(file) == Some(kind) => {
            let offset = match frame.role {
                SheetRole::Paperdoll { offset, .. } => offset,
                _ => 0,
            };
            let (base_direction, action, mut step) = paperdoll_pose(kind, offset);
            let direction = doc.client_state.effective_direction(base_direction);
            if playing {
                step = match action {
                    CharacterAction::Walk
                    | CharacterAction::Attack
                    | CharacterAction::Cast
                    | CharacterAction::Ranged => (clock.animate_passes() % 4) as u8,
                    CharacterAction::Stand
                    | CharacterAction::SitFloor
                    | CharacterAction::SitChair => step,
                };
            }
            let gender = if gfx_lib::paperdoll_is_male(file) {
                Gender::Male
            } else {
                Gender::Female
            };
            Some(ClientSubject::Paperdoll {
                kind,
                value: doc.entry_id,
                gender,
                direction,
                action,
                frame: step,
            })
        }
        _ => Some(ClientSubject::Picture {
            file: file.to_owned(),
            resource,
            src_rect,
        }),
    }
}

fn client_painted_bitmap(doc: &GfxPaintDocument) -> Option<BitmapRef> {
    let frame = doc.frames.get(doc.current_frame)?;
    let gfx = u16::try_from(gfx_lib::library_number(&doc.file)?).ok()?;
    Some(BitmapRef::new(gfx, frame.resource))
}

fn sync_client_toolbar(ui: &mut Ui<Msg>, doc: &GfxPaintDocument, project: &Project) {
    let toolbar = &doc.client_toolbar;
    let zoom_text = format!("{}%", doc.client_state.zoom);
    if ui[toolbar.zoom].caption() != zoom_text {
        ui[toolbar.zoom].set_caption(zoom_text);
    }
    if ui[toolbar.grid].is_checked() != doc.client_state.grid {
        ui[toolbar.grid].set_checked(doc.client_state.grid);
    }
    if ui[toolbar.play].is_checked() != doc.client_state.playing {
        ui[toolbar.play].set_checked(doc.client_state.playing);
    }
    for (index, direction) in Direction::ALL.iter().enumerate() {
        let checked = doc.client_state.direction == *direction;
        if ui[toolbar.directions[index]].is_checked() != checked {
            ui[toolbar.directions[index]].set_checked(checked);
        }
    }
    if doc.client_layer_available
        && let Some((_, layer)) =
            client_view::resolved_layer(project, &doc.file, doc.client_state.layer.as_deref())
    {
        let mut hint = format!("Map layer: {} (click to change)", layer.label);
        if hint.len() > 80 {
            hint.truncate(80);
        }
        if ui[toolbar.layer].hint_text() != hint {
            ui[toolbar.layer].set_hint(hint);
        }
    }
    let width = doc.client_size.0;
    if width > 0 {
        layout_client_toolbar(ui, doc, width);
    }
}

fn client_place_caption(doc: &GfxPaintDocument) -> String {
    let project = &doc.project_arc;
    let Some(place) = doc.client_state.resolved_place(project) else {
        return String::new();
    };
    let Some(schema) = project.map_schema() else {
        return String::new();
    };
    let name = project
        .map_documents
        .get(&place.map)
        .map(|map| eostudio_core::map_model::map_display_name(&place.map, map, schema))
        .unwrap_or_default();
    if name.is_empty() {
        format!("({}, {})", place.x, place.y)
    } else {
        format!("{name} ({}, {})", place.x, place.y)
    }
}

fn apply_client_update(
    ui: &mut Ui<Msg>,
    viewport: Handle<Viewport<Msg, SceneViewport>>,
    update: client_view::ClientUpdate,
) {
    let renderer = ui[viewport].renderer_mut();
    if let Some((scene, camera)) = update.full {
        renderer.set_scene(scene, camera);
    }
    if let Some(replace) = update.replace {
        renderer.edit_scene(|scene| {
            let end = (replace.start + replace.old_count).min(scene.sprites.len());
            let start = replace.start.min(end);
            scene.sprites.splice(start..end, replace.sprites);
        });
    }
    if let Some(lines) = update.lines {
        renderer.edit_scene(|scene| {
            scene.lines = lines;
        });
    }
    for bitmap in update.invalidate {
        renderer.invalidate_bitmap(bitmap);
    }
}

fn refresh_client_view(
    ui: &mut Ui<Msg>,
    doc: &mut GfxPaintDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    let outfit = source.project_outfit();
    let viewport = doc.client_view;
    let subject = client_subject(doc, project);
    let subject_layer = match &subject {
        Some(ClientSubject::MapGraphic { file, .. }) => {
            client_view::resolved_layer(project, file, doc.client_state.layer.as_deref())
                .map(|(_, layer)| layer.key.clone())
        }
        _ => None,
    };
    if doc.client_state.subject_layer != subject_layer {
        doc.client_state.subject_layer = subject_layer;
    }
    if let Some(subject) = subject {
        let painted = client_painted_bitmap(doc);
        if let Some(job) = doc
            .client_state
            .start_async_map_load(project, &subject, &outfit, painted)
        {
            let doc_key = doc.doc_key.clone();
            let project_arc = doc.project_arc.clone();
            let source_arc = source.clone();
            let _ = ui.spawn(async move {
                let result = job.build(project_arc, source_arc);
                Msg::Paint(PaintMsg::ClientSceneReady {
                    doc: doc_key,
                    result: Box::new(result),
                })
            });
        } else {
            let update = doc
                .client_state
                .render_update(project, source, &subject, &outfit, painted);
            apply_client_update(ui, viewport, update);
        }
    } else {
        let mut scene = eostudio_render::Scene::new();
        scene.clear = Some(eostudio_core::gfx_lib::CLIENT_BACKGROUND);
        ui[viewport]
            .renderer_mut()
            .set_scene(scene, eostudio_render::Camera::identity());
    }
    let animating = doc.client_state.playing;
    if ui[viewport].is_animating() != animating {
        ui[viewport].set_animating(animating);
    }
    sync_client_toolbar(ui, doc, project);
}
/// Refreshes the live Client View (outfit changes, frame switches and edits).
pub(crate) fn refresh_paint_preview(
    ui: &mut Ui<Msg>,
    doc: &mut GfxPaintDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    refresh_client_view(ui, doc, project, source);
}

fn update_paint_edit_label(ui: &mut Ui<Msg>, doc: &GfxPaintDocument, project: &Project) {
    let label = doc.client_edit_label;
    if ui[label].is_visible() != doc.edit_offsets {
        ui[label].set_visible(doc.edit_offsets);
    }
    if !doc.edit_offsets {
        return;
    }
    let text = if let Some(hit) = doc.client_state.hovered_offset() {
        let target = crate::client_drawing::Target::new(hit.group, hit.key.clone());
        format!(
            "{} \u{00b7} {}",
            hit.label,
            crate::client_drawing::used_by_hint(project, &target)
        )
    } else {
        "Drag an offset in the view".to_owned()
    };
    if ui[label].caption() != text {
        ui[label].set_caption(text);
    }
}

fn update_paint_labels(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let percentage = doc.zoom.saturating_mul(100);
    let text = format!("{percentage}%");
    if ui[doc.zoom_label].caption() != text {
        ui[doc.zoom_label].set_caption(text);
    }
    let visible = doc.tool.uses_brush_size();
    if ui[doc.brush_label].is_visible() != visible {
        ui[doc.brush_label].set_visible(visible);
        ui[doc.brush_spin].set_visible(visible);
    }
    if ui[doc.brush_spin].get_value() != i32::from(doc.brush_size) {
        ui[doc.brush_spin].set_value(i32::from(doc.brush_size));
    }
}

fn update_paint_buttons(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    for (tool, handle) in &doc.buttons.tools {
        let checked = *tool == doc.tool;
        if ui[*handle].is_checked() != checked {
            ui[*handle].set_checked(checked);
        }
    }
    let has_layer = !doc.layers.is_empty();
    let min_zoom = *ZOOM_LEVELS.first().unwrap_or(&1);
    let max_zoom = *ZOOM_LEVELS.last().unwrap_or(&16);
    ui[doc.buttons.zoom_in].set_enabled(has_layer && doc.zoom < max_zoom);
    ui[doc.buttons.zoom_out].set_enabled(has_layer && doc.zoom > min_zoom);
    ui[doc.buttons.zoom_fit].set_enabled(has_layer);
    ui[doc.buttons.flip_h].set_enabled(has_layer);
    ui[doc.buttons.flip_v].set_enabled(has_layer);
    if ui[doc.buttons.onion].is_checked() != doc.onion_skin {
        ui[doc.buttons.onion].set_checked(doc.onion_skin);
    }
    if ui[doc.buttons.client_view].is_checked() != doc.client_view_visible {
        ui[doc.buttons.client_view].set_checked(doc.client_view_visible);
    }
    if ui[doc.client_toolbar.edit_offsets].is_checked() != doc.edit_offsets {
        ui[doc.client_toolbar.edit_offsets].set_checked(doc.edit_offsets);
    }
    let body = &doc.body_controls;
    if ui[body.show].is_visible() != doc.body_worn {
        ui[body.show].set_visible(doc.body_worn);
        ui[body.strength].set_visible(doc.body_worn);
        ui[body.percent].set_visible(doc.body_worn);
        ui[body.skin].set_visible(doc.body_worn);
        ui[body.gender].set_visible(doc.body_worn);
    }
    if ui[body.show].is_checked() != doc.body_show {
        ui[body.show].set_checked(doc.body_show);
    }
    let strength = i32::from(doc.body_strength.clamp(10, 100));
    if ui[body.strength].get_position() != strength {
        ui[body.strength].set_position(strength);
    }
    let hint = format!("Reference body strength {strength}%");
    if ui[body.strength].hint_text() != hint {
        ui[body.strength].set_hint(hint);
    }
    let percent = format!("{strength}%");
    if ui[body.percent].caption() != percent {
        ui[body.percent].set_caption(percent);
    }
    let rows = crate::gfx_preview::body_skins(&doc.bitmap_source).max(1) as usize;
    let skin_row = (doc.body_skin.max(0) as usize).min(rows.saturating_sub(1));
    if ui[body.skin].selection() != Some(skin_row) {
        ui[body.skin].select(Some(skin_row));
    }
    let gender_row = match body_gender(doc, &doc.file) {
        Gender::Female => 0,
        Gender::Male => 1,
    };
    if ui[body.gender].selection() != Some(gender_row) {
        ui[body.gender].select(Some(gender_row));
    }
    let len = doc.layers.len();
    ui[doc.buttons.layer_add].set_enabled(has_layer);
    ui[doc.buttons.layer_duplicate].set_enabled(has_layer);
    ui[doc.buttons.layer_delete].set_enabled(len > 1);
    ui[doc.buttons.layer_merge].set_enabled(len > 1 && doc.selected > 0);
    ui[doc.buttons.layer_up].set_enabled(len > 1 && doc.selected + 1 < len);
    ui[doc.buttons.layer_down].set_enabled(len > 1 && doc.selected > 0);
    ui[doc.hex_edit].set_text(format!(
        "#{:02x}{:02x}{:02x}",
        doc.color[0], doc.color[1], doc.color[2]
    ));
}

fn refresh_paint_ui(
    ui: &mut Ui<Msg>,
    doc: &mut GfxPaintDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    doc.sync_zoom_field();
    ensure_onion_cache(doc, project, source);
    update_paint_labels(ui, doc);
    update_paint_buttons(ui, doc);
    draw_checker_and_canvas(ui, doc);
    draw_layers_canvas(ui, doc);
    draw_palette(ui, doc);
    draw_current_swatch(ui, doc);
    update_frame_grid_geometry(ui, doc);
    refresh_client_view(ui, doc, project, source);
    update_paint_edit_label(ui, doc, project);
}

fn refresh_paint_colour_ui(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    draw_palette(ui, doc);
    draw_current_swatch(ui, doc);
}

fn scroll_to_current_frame(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let Some((x, y, w, h)) = doc.frame_cells.get(doc.current_frame).copied() else {
        return;
    };
    let Some(view) = ui.widget_rect(doc.frame_scroll) else {
        return;
    };
    let (content_w, content_h) = doc.frame_grid_size;
    let vscroll = content_h > view.height - 4;
    let hscroll = content_w > view.width - 4 - if vscroll { 17 } else { 0 };
    let visible_w = (view.width - 4 - if vscroll { 17 } else { 0 }).max(40);
    let visible_h = (view.height - 4 - if hscroll { 17 } else { 0 }).max(40);
    let pos = ui[doc.frame_scroll].position();
    // Keep the column header (at the top) visible whenever the cell can be
    // shown without hiding it.
    let mut nx = pos.x;
    let mut ny = pos.y;
    if x < pos.x {
        nx = x;
    } else if x + w > pos.x + visible_w {
        nx = (x + w - visible_w).max(0);
    }
    if y + h > pos.y + visible_h {
        ny = (y + h - visible_h).max(0);
    }
    if y - FRAME_HEADER_H < pos.y {
        ny = ny.min((y - FRAME_HEADER_H).max(0));
    }
    if y < pos.y {
        ny = y;
    }
    if nx != pos.x || ny != pos.y {
        ui[doc.frame_scroll].scroll_to(Point::new(nx.max(0), ny.max(0)));
    }
}

fn scroll_to_current_layer(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let Some(view) = ui.widget_rect(doc.layers_scroll) else {
        return;
    };
    let visible_h = (view.height - 4).max(LAYER_ROW);
    let len = doc.layers.len();
    if len == 0 {
        return;
    }
    let visual_row = len.saturating_sub(1 + doc.selected) as i32;
    let row_top = visual_row * LAYER_ROW;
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

fn fit_zoom(doc: &GfxPaintDocument, view_w: i32, view_h: i32) -> u32 {
    let (w, h) = frame_dims(doc);
    if w == 0 || h == 0 {
        return 1;
    }
    let avail_w = (view_w - 24).max(1);
    let avail_h = (view_h - 24).max(1);
    let mut best = 1;
    for level in ZOOM_LEVELS {
        let scaled_w = i64::from(w) * i64::from(level);
        let scaled_h = i64::from(h) * i64::from(level);
        if scaled_w <= i64::from(avail_w) && scaled_h <= i64::from(avail_h) {
            best = level;
        }
    }
    best
}

fn zoom_step_value(current: u32, delta: i32) -> u32 {
    if delta > 0 {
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
    }
}

fn zoom_step(doc: &mut GfxPaintDocument, delta: i32) {
    if delta == 0 {
        return;
    }
    let next = zoom_step_value(doc.zoom, delta);
    if let Some(view) = doc.frame_view_mut() {
        view.zoom = next;
        view.pan = Point::new(0, 0);
        view.fitted = true;
    }
    doc.sync_zoom_field();
    doc.display_cache = None;
    doc.cutout_cache = None;
}

fn zoom_to_at(doc: &mut GfxPaintDocument, target: u32, point: Option<Point>) {
    let old_zoom = doc.zoom.max(1) as f64;
    let (canvas_w, canvas_h) = doc.canvas_size;
    let (img_w, img_h) = frame_dims(doc);
    let (pan_x, pan_y) = doc
        .frame_view()
        .map(|view| (view.pan.x, view.pan.y))
        .unwrap_or((0, 0));
    let old_origin_x = ((canvas_w - img_w as i32 * doc.zoom as i32) / 2 + pan_x) as f64;
    let old_origin_y = ((canvas_h - img_h as i32 * doc.zoom as i32) / 2 + pan_y) as f64;
    let Some(view) = doc.frame_view_mut() else {
        return;
    };
    if view.zoom == target {
        return;
    }
    if let Some(point) = point {
        let img_x = (f64::from(point.x) - old_origin_x) / old_zoom;
        let img_y = (f64::from(point.y) - old_origin_y) / old_zoom;
        let new_zoom = target as f64;
        let new_origin_x = f64::from(point.x) - img_x * new_zoom;
        let new_origin_y = f64::from(point.y) - img_y * new_zoom;
        let centered_x = ((canvas_w - img_w as i32 * target as i32) / 2) as f64;
        let centered_y = ((canvas_h - img_h as i32 * target as i32) / 2) as f64;
        view.pan = Point::new(
            (new_origin_x - centered_x).round() as i32,
            (new_origin_y - centered_y).round() as i32,
        );
    }
    view.zoom = target;
    view.fitted = true;
    doc.sync_zoom_field();
    doc.display_cache = None;
    doc.cutout_cache = None;
}

fn image_point_at(doc: &GfxPaintDocument, point: Point) -> (i32, i32) {
    let zoom = i32::try_from(doc.zoom).unwrap_or(1).max(1);
    let (canvas_w, canvas_h) = doc.canvas_size;
    let (img_w, img_h) = frame_dims(doc);
    let (pan_x, pan_y) = doc
        .frame_view()
        .map(|view| (view.pan.x, view.pan.y))
        .unwrap_or((0, 0));
    let origin_x = (canvas_w - img_w as i32 * zoom) / 2 + pan_x;
    let origin_y = (canvas_h - img_h as i32 * zoom) / 2 + pan_y;
    (
        (point.x - origin_x).div_euclid(zoom),
        (point.y - origin_y).div_euclid(zoom),
    )
}

fn inside_image(doc: &GfxPaintDocument, x: i32, y: i32) -> bool {
    let (w, h) = frame_dims(doc);
    x >= 0
        && y >= 0
        && u32::try_from(x).is_ok_and(|x| x < w)
        && u32::try_from(y).is_ok_and(|y| y < h)
}

fn selection_from_points(
    doc: &GfxPaintDocument,
    a: (i32, i32),
    b: (i32, i32),
) -> Option<SheetRect> {
    let (w, h) = frame_dims(doc);
    if w == 0 || h == 0 {
        return None;
    }
    let clamp_x = |x: i32| x.clamp(0, w as i32 - 1) as u32;
    let clamp_y = |y: i32| y.clamp(0, h as i32 - 1) as u32;
    let ax = clamp_x(a.0);
    let bx = clamp_x(b.0);
    let ay = clamp_y(a.1);
    let by = clamp_y(b.1);
    let x = ax.min(bx);
    let y = ay.min(by);
    let width = (ax.max(bx) - x) + 1;
    let height = (ay.max(by) - y) + 1;
    Some(SheetRect::new(x, y, width, height))
}

fn point_in_rect(point: (i32, i32), rect: SheetRect) -> bool {
    point.0 >= rect.x as i32
        && point.1 >= rect.y as i32
        && point.0 < rect.x as i32 + rect.width as i32
        && point.1 < rect.y as i32 + rect.height as i32
}

fn update_paint_draft(source: &AppBitmapSource, doc: &GfxPaintDocument) {
    let Some(frame) = doc.frames.get(doc.current_frame) else {
        return;
    };
    let Some((cached_resource, base)) = doc.base_resource.as_ref() else {
        return;
    };
    if *cached_resource != frame.resource {
        return;
    }
    let flat = flatten_layers(&doc.layers, frame.rect.width, frame.rect.height, doc.key);
    let mut resource = base.clone();
    let _ = gfx_sheet::paste_image(&mut resource, frame.rect, &flat);
    source.set_draft_image(
        &doc.file,
        frame.resource,
        eostudio_render::Rgba8 {
            width: resource.width,
            height: resource.height,
            pixels: resource.pixels,
        },
    );
}

fn clear_paint_draft(source: &AppBitmapSource, doc: &GfxPaintDocument) {
    if let Some(frame) = doc.frames.get(doc.current_frame) {
        source.clear_draft_image(&doc.file, frame.resource);
    }
}

fn push_recent(doc: &mut GfxPaintDocument, color: [u8; 3]) {
    doc.recent.retain(|existing| *existing != color);
    doc.recent.insert(0, color);
    doc.recent.truncate(PALETTE_COLS);
}

fn set_colour(ui: &mut Ui<Msg>, doc: &mut GfxPaintDocument, color: [u8; 3], push: bool) {
    let old_palette_height = palette_height(doc);
    doc.color = color;
    if push {
        push_recent(doc, color);
    }
    let text = format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]);
    if ui[doc.hex_edit].text() != text {
        ui[doc.hex_edit].set_text(text);
    }
    if palette_height(doc) != old_palette_height {
        let (width, height) = doc.view_size;
        if width > 0 && height > 0 {
            layout_paint_document(ui, doc, width, height);
            return;
        }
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

fn layers_snapshot(
    layers: &[PaintLayer],
    rect: SheetRect,
) -> Result<Option<GfxLayersSnapshot>, String> {
    let frame = GfxFrameLayers {
        rect,
        layers: layers.iter().map(PaintLayer::to_core).collect(),
    };
    if !frame.needs_layer_file() {
        return Ok(None);
    }
    let mut snapshots = Vec::with_capacity(frame.layers.len());
    for layer in &frame.layers {
        let png = encode_png(&layer.image)
            .map_err(|error| format!("Could not encode layer \"{}\": {error}", layer.name))?;
        snapshots.push(GfxLayerSnapshot {
            name: layer.name.clone(),
            visible: layer.visible,
            png,
        });
    }
    Ok(Some(GfxLayersSnapshot {
        rect,
        layers: snapshots,
    }))
}

fn paint_status_line(doc: &GfxPaintDocument) -> String {
    let tip = format!("{}: {}", doc.tool.caption(), doc.tool.tip());
    if let Some((x, y)) = doc.hover {
        let pixel = doc
            .layers
            .get(doc.selected)
            .and_then(|layer| pixel_at(&layer.image, x, y));
        match pixel {
            Some(pixel) if doc.key.is_transparent(pixel) => {
                format!("X {x}, Y {y} \u{00b7} See-through \u{00b7} {tip}")
            }
            Some(pixel) if doc.key.is_cutout(pixel) => {
                format!("X {x}, Y {y} \u{00b7} Hides the hair \u{00b7} {tip}")
            }
            Some(pixel) => format!(
                "X {x}, Y {y} \u{00b7} #{:02x}{:02x}{:02x} \u{00b7} {tip}",
                pixel[0], pixel[1], pixel[2]
            ),
            None => format!("X {x}, Y {y} \u{00b7} {tip}"),
        }
    } else if let Some(frame) = doc.frames.get(doc.current_frame) {
        format!(
            "{} \u{00b7} {} \u{00d7} {} \u{00b7} {}% \u{00b7} {tip}",
            frame.caption,
            frame.rect.width,
            frame.rect.height,
            doc.zoom * 100
        )
    } else {
        tip
    }
}

fn update_paint_status(
    ui: &mut Ui<Msg>,
    app_status: Handle<bevel::StatusBar<Msg>>,
    doc: &GfxPaintDocument,
) {
    status::set_message(ui, app_status, paint_status_line(doc));
}

fn frame_hit_test(doc: &GfxPaintDocument, point: Point) -> Option<usize> {
    for (index, (x, y, w, h)) in doc.frame_cells.iter().enumerate() {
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

fn switch_frame(
    ui: &mut Ui<Msg>,
    doc: &mut GfxPaintDocument,
    project: &Project,
    source: &AppBitmapSource,
    index: usize,
) {
    if index >= doc.frames.len() {
        return;
    }
    if doc.current_frame != index {
        if let Some(view) = doc.frames.get_mut(doc.current_frame).map(|f| &mut f.view) {
            view.active_layer = doc.selected;
        }
        doc.current_frame = index;
    }
    doc.drag = None;
    doc.drag_selection = None;
    doc.hover = None;
    let frame = doc.frames[index].clone_for_load();
    let (layers, key, resource_image) =
        load_frame_layers_for(project, &doc.file, doc.entry_id, &frame, source);
    doc.layers = layers;
    doc.key = key;
    let layer_count = doc.layers.len();
    let active = doc.frames[index].view.active_layer;
    doc.selected = if layer_count == 0 {
        0
    } else {
        active.min(layer_count - 1)
    };
    if let Some(view) = doc.frames.get_mut(index).map(|f| &mut f.view) {
        view.active_layer = doc.selected;
    }
    doc.base_resource = resource_image.map(|image| (frame.resource, image));
    doc.zoom = doc.frames[index].view.zoom;
    invalidate_caches(doc);
    if doc.pending_fit || !doc.frames[index].view.fitted {
        let (width, height) = doc.canvas_size;
        let fit = fit_zoom(doc, width, height);
        if let Some(view) = doc.frames.get_mut(index).map(|f| &mut f.view) {
            view.zoom = fit.max(1);
            view.pan = Point::new(0, 0);
            view.fitted = true;
        }
        doc.zoom = fit.max(1);
        doc.pending_fit = false;
    }
    refresh_paint_ui(ui, doc, project, source);
    scroll_to_current_frame(ui, doc);
    scroll_to_current_layer(ui, doc);
}

impl PaintFrame {
    fn clone_for_load(&self) -> PaintFrame {
        PaintFrame {
            resource: self.resource,
            slice: self.slice,
            rect: self.rect,
            caption: self.caption.clone(),
            role: self.role,
            thumb: None,
            view: self.view.clone(),
        }
    }
}

fn ensure_thumbs(doc: &mut GfxPaintDocument, project: &Project, source: &AppBitmapSource) {
    for frame in &mut doc.frames {
        ensure_thumb(frame, project, &doc.file, doc.entry_id, source);
    }
}

/// Loads or refreshes a paint document's frames and current frame from the
/// project and redraws every widget. Keeps per-frame view state and the tool
/// and colour choices.
pub fn reload_paint_document(
    ui: &mut Ui<Msg>,
    doc: &mut GfxPaintDocument,
    project: &Project,
    root: &str,
    source: &AppBitmapSource,
) {
    let _ = root;
    let gfx_number = gfx_lib::library_number(&doc.file).and_then(|n| u16::try_from(n).ok());
    let stored = project.gfx_ids(&doc.file);
    let frames = match gfx_number {
        Some(gfx) => gfx_sheet::sheet_frames(&doc.file, doc.entry_id, &stored, &|resource| {
            source.size(BitmapRef::new(gfx, resource))
        }),
        None => Vec::new(),
    };
    let old_current = doc
        .frames
        .get(doc.current_frame)
        .map(|frame| (frame.resource, frame.slice));
    if let Some(frame) = doc.frames.get(doc.current_frame) {
        source.clear_draft_image(&doc.file, frame.resource);
    }
    let mut old_frames = std::mem::take(&mut doc.frames);
    let mut new_frames = Vec::with_capacity(frames.len());
    for sheet_frame in frames {
        let id = (sheet_frame.resource, sheet_frame.slice);
        let mut old = old_frames
            .iter()
            .position(|frame| (frame.resource, frame.slice) == id)
            .map(|index| old_frames.remove(index));
        let invalid = doc.thumb_invalid.remove(&id);
        let view = old
            .as_mut()
            .map(|frame| std::mem::take(&mut frame.view))
            .unwrap_or_default();
        let thumb = if invalid {
            None
        } else {
            old.as_ref().and_then(|frame| frame.thumb.clone())
        };
        new_frames.push(PaintFrame {
            resource: sheet_frame.resource,
            slice: sheet_frame.slice,
            rect: sheet_frame.rect,
            caption: sheet_frame.caption,
            role: sheet_frame.role,
            thumb,
            view,
        });
    }
    doc.frames = new_frames;
    let current = old_current
        .and_then(|id| {
            doc.frames
                .iter()
                .position(|frame| (frame.resource, frame.slice) == id)
        })
        .unwrap_or_else(|| doc.current_frame.min(doc.frames.len().saturating_sub(1)));
    doc.current_frame = current;
    doc.title = display::gfx_paint_title(Some(project), &doc.file, doc.entry_id);
    ensure_thumbs(doc, project, source);
    update_frame_strip_visibility(ui, doc);
    if doc.frames.is_empty() {
        doc.layers.clear();
        doc.selected = 0;
        doc.drag = None;
        doc.drag_selection = None;
        doc.hover = None;
        invalidate_caches(doc);
        refresh_paint_ui(ui, doc, project, source);
        return;
    }
    // Load the current frame's layers from the project model.
    let frame = doc.frames[doc.current_frame].clone_for_load();
    let (layers, key, resource_image) =
        load_frame_layers_for(project, &doc.file, doc.entry_id, &frame, source);
    doc.layers = layers;
    doc.key = key;
    let active = doc.frames[doc.current_frame].view.active_layer;
    doc.selected = active.min(doc.layers.len().saturating_sub(1));
    doc.base_resource = resource_image.map(|image| (frame.resource, image));
    doc.zoom = doc.frames[doc.current_frame].view.zoom;
    if doc.pending_fit || !doc.frames[doc.current_frame].view.fitted {
        let (width, height) = doc.canvas_size;
        let fit = fit_zoom(doc, width, height).max(1);
        if let Some(view) = doc.frames.get_mut(doc.current_frame).map(|f| &mut f.view) {
            view.zoom = fit;
            view.pan = Point::new(0, 0);
            view.fitted = true;
        }
        doc.zoom = fit;
        doc.pending_fit = false;
    }
    invalidate_caches(doc);
    refresh_paint_ui(ui, doc, project, source);
    scroll_to_current_frame(ui, doc);
    scroll_to_current_layer(ui, doc);
}

/// Recomputes the paint document layout for a body of `width` × `height`
/// logical pixels.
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
    update_frame_grid_geometry(ui, doc);
    let side_w = SIDE_WIDTH
        .min((width - TOOL_STRIP_WIDTH - 80).max(160))
        .min(width);
    let tool_w = TOOL_STRIP_WIDTH.min(width);
    let content_w = (width - tool_w - side_w).max(80);
    let divider_w = if doc.client_view_visible {
        CLIENT_DIVIDER_WIDTH
    } else {
        0
    };
    let usable = if doc.client_view_visible {
        (content_w - divider_w).max(20)
    } else {
        content_w
    };
    let min_pane = CLIENT_PANE_MIN.min(usable / 2);
    let wanted =
        ((i64::from(usable) * i64::from(doc.client_split_permille.min(1000))) / 1000) as i32;
    let left_w = wanted.clamp(min_pane, (usable - min_pane).max(min_pane));
    let right_w = (usable - left_w).max(0);
    doc.canvas_size = (left_w, height);
    doc.client_size = (right_w, height);
    doc.client_split_px = left_w;
    doc.client_split_span = usable;
    ui[doc.tool_strip].set_bounds(0, 0, tool_w, height);
    ui[doc.side_panel].set_bounds(width - side_w, 0, side_w, height);
    ui[doc.canvas_host].set_bounds(tool_w, 0, left_w, height);
    ui[doc.canvas].set_bounds(0, 0, left_w, height);
    let side_x = tool_w + left_w + divider_w;
    ui[doc.client_panel].set_bounds(side_x, 0, right_w, height);
    ui[doc.client_panel].set_visible(doc.client_view_visible);
    ui[doc.client_divider].set_bounds(tool_w + left_w, 0, CLIENT_DIVIDER_WIDTH, height);
    ui[doc.client_divider].set_visible(doc.client_view_visible);
    layout_client_toolbar(ui, doc, right_w);
    const EDIT_FOOTER_H: i32 = 22;
    ui[doc.client_view].set_bounds(
        0,
        CLIENT_TOOLBAR_HEIGHT,
        right_w,
        (height - CLIENT_TOOLBAR_HEIGHT - EDIT_FOOTER_H).max(1),
    );
    ui[doc.client_toolbar.edit_offsets].set_bounds(
        4,
        height - EDIT_FOOTER_H + 1,
        (right_w - 8).clamp(20, 78),
        20,
    );
    ui[doc.client_edit_label].set_bounds(
        86,
        height - EDIT_FOOTER_H + 4,
        (right_w - 92).max(20),
        14,
    );
    draw_client_divider(ui, doc);

    let pad = 6;
    let inner_w = (side_w - pad * 2).max(100);
    let palette_h = palette_height(doc);
    // Bottom-anchored colour section and layer buttons.
    let row_y = height - pad - 22;
    let palette_y = row_y - 3 - palette_h;
    let colours_y = palette_y - 12;
    let buttons_y = colours_y - 3 - 24;
    let layers_bottom = buttons_y - 2;
    let layers_label_y = pad;
    let scroll_y = layers_label_y + 12;
    let layers_h = (layers_bottom - scroll_y).max(48);
    ui[doc.layers_scroll].set_bounds(pad, scroll_y, inner_w, layers_h);
    ui[doc.layers_buttons_panel].set_bounds(pad, buttons_y, inner_w, 24);
    doc.layers_scroll_size = (inner_w, layers_h);
    ui[doc.palette_canvas].set_bounds(pad, palette_y, inner_w, palette_h);
    // Current colour sits directly under the two-column tool strip.
    let swatch_size = 24;
    ui[doc.current_swatch].set_bounds(
        (tool_w - swatch_size).max(0) / 2,
        150,
        swatch_size,
        swatch_size,
    );
    let hex_x = pad;
    let hex_w = (inner_w - 4 - 78).clamp(52, 86);
    ui[doc.hex_edit].set_bounds(hex_x, row_y + 1, hex_w, 21);
    let more_x = hex_x + hex_w + 4;
    ui[doc.more_button].set_bounds(more_x, row_y, pad + inner_w - more_x, 22);
    doc.palette_width = inner_w;
    // The frame strip is as tall as its rows need (capped at a third of the
    // editor by default); once the user drags the splitter, that height wins.
    let current_strip_h = ui
        .widget_rect(doc.frame_strip)
        .map(|rect| rect.height)
        .unwrap_or(doc.frame_strip_height);
    if doc.frame_strip_initialized {
        if current_strip_h != doc.frame_strip_height {
            doc.frame_strip_user_height = Some(current_strip_h.max(0));
        }
    } else {
        doc.frame_strip_initialized = true;
    }
    let editor_h = height + doc.frame_strip_height.max(0) + OPTIONS_HEIGHT + 3;
    let max_default = (editor_h / 3).max(40);
    let auto_h = if doc.frames.len() > 1 {
        (doc.frame_grid_size.1 + 6).clamp(40, max_default)
    } else {
        40
    };
    let desired_h = doc.frame_strip_user_height.unwrap_or(auto_h);
    if desired_h != doc.frame_strip_height {
        ui[doc.frame_strip].set_bounds(0, 0, 0, desired_h);
        doc.frame_strip_height = desired_h;
    }
    // The options bar positions do not depend on width; keep the brush
    // controls at the left and the rest after them.
    let _ = width;
    draw_checker_and_canvas(ui, doc);
    draw_layers_canvas(ui, doc);
    draw_palette(ui, doc);
    draw_current_swatch(ui, doc);
    ui[doc.layers_label].set_bounds(pad, layers_label_y, inner_w, 12);
    ui[doc.colour_label].set_bounds(pad, colours_y, inner_w, 12);
    if doc.pending_fit {
        doc.pending_fit = false;
        let fit = fit_zoom(doc, left_w, height).max(1);
        if let Some(view) = doc.frames.get_mut(doc.current_frame).map(|f| &mut f.view) {
            view.zoom = fit;
            view.pan = Point::new(0, 0);
            view.fitted = true;
        }
        doc.zoom = fit;
        draw_checker_and_canvas(ui, doc);
    }
    update_paint_labels(ui, doc);
    update_paint_buttons(ui, doc);
}

fn layout_client_toolbar(ui: &mut Ui<Msg>, doc: &GfxPaintDocument, width: i32) {
    let width = width.max(1);
    let bar = doc.client_toolbar.bar;
    ui[bar].set_bounds(0, 0, width, CLIENT_TOOLBAR_HEIGHT);
    let shared = doc.client_layer_available;
    let layer_w = if shared { 16 } else { 0 };
    let icon_count = 11;
    let default_icon_w = ((width - layer_w - 24) / icon_count).clamp(14, 18);
    let default_zoom_w = (width - layer_w - default_icon_w * icon_count).clamp(24, 40);
    // The map button names the map and coordinates when there is room; in a
    // narrow view it keeps only the map icon. Try the normal size first, then
    // tighten icon spacing and finally the zoom field to keep the text.
    let caption = client_place_caption(doc);
    let gap = 4;
    let padding = 4;
    let icon = 16;
    let text_w = if caption.is_empty() {
        0
    } else {
        ui.text_size(&caption, false).width
    };
    let mut icon_w = default_icon_w;
    let mut zoom_w = default_zoom_w;
    let mut place_w = default_icon_w;
    let mut shown = String::new();
    if text_w > 0 {
        let mut fitted = false;
        for candidate_icon in [
            default_icon_w,
            16.clamp(default_icon_w.min(14), default_icon_w),
            14,
        ] {
            if candidate_icon > default_icon_w || candidate_icon < 14 {
                continue;
            }
            let candidate_place = (icon + gap + text_w + padding).max(candidate_icon);
            let spare = width - layer_w - candidate_icon * icon_count - zoom_w;
            if candidate_place - candidate_icon <= spare {
                icon_w = candidate_icon;
                place_w = candidate_place;
                shown = caption.clone();
                fitted = true;
                break;
            }
            let min_zoom = 24;
            let spare = width - layer_w - candidate_icon * icon_count - min_zoom;
            if candidate_place - candidate_icon <= spare {
                icon_w = candidate_icon;
                zoom_w = min_zoom;
                place_w = candidate_place;
                shown = caption.clone();
                fitted = true;
                break;
            }
        }
        let _ = fitted;
    }
    // The toolbar starts at the left, above the picture.
    let mut x = 0;
    let mut place = |ui: &mut Ui<Msg>, handle: Handle<Button<Msg>>, w: i32| {
        ui[handle].set_bounds(x, 1, w, CLIENT_TOOLBAR_HEIGHT - 2);
        x += w;
    };
    place(ui, doc.client_toolbar.zoom_out, icon_w);
    place(ui, doc.client_toolbar.zoom, zoom_w);
    place(ui, doc.client_toolbar.zoom_in, icon_w);
    place(ui, doc.client_toolbar.fit, icon_w);
    place(ui, doc.client_toolbar.grid, icon_w);
    place(ui, doc.client_toolbar.play, icon_w);
    for handle in doc.client_toolbar.directions {
        place(ui, handle, icon_w);
    }
    let map_button = doc.client_toolbar.place;
    if ui[map_button].caption() != shown {
        ui[map_button].set_caption(shown);
    }
    place(ui, map_button, place_w);
    place(ui, doc.client_toolbar.random, icon_w);
    let layer = doc.client_toolbar.layer;
    ui[layer].set_visible(shared);
    if shared {
        place(ui, layer, layer_w);
    } else {
        ui[layer].set_bounds(0, 1, 0, 0);
    }
    let _ = x;
}

fn draw_client_divider(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    let scheme = ui.scheme().clone();
    let height = doc.client_size.1.max(1);
    let canvas = doc.client_divider;
    ui[canvas].draw(move |d| {
        let full = Rect::new(0, 0, CLIENT_DIVIDER_WIDTH, height);
        d.fill_rect(full, scheme.button_face);
        d.fill_rect(Rect::new(0, 0, 1, height), scheme.button_shadow);
        d.fill_rect(
            Rect::new(CLIENT_DIVIDER_WIDTH - 1, 0, 1, height),
            scheme.button_highlight,
        );
        let mid_y = (height / 2 - 12).max(4);
        for offset in [0, 4, 8, 12] {
            d.fill_rect(Rect::new(1, mid_y + offset, 1, 2), scheme.button_shadow);
        }
    });
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum ClientGlyph {
    Down,
    Left,
    Up,
    Right,
    Dice,
}

pub(crate) fn client_glyph_image(glyph: ClientGlyph) -> Image {
    let palette = eostudio::icons::palette;
    let mut pixels = vec![0u8; 16 * 16 * 4];
    let put = |pixels: &mut Vec<u8>, x: i32, y: i32, color: [u8; 4]| {
        if (0..16).contains(&x) && (0..16).contains(&y) {
            let at = ((y * 16 + x) * 4) as usize;
            pixels[at..at + 4].copy_from_slice(&color);
        }
    };
    match glyph {
        ClientGlyph::Down | ClientGlyph::Left | ClientGlyph::Up | ClientGlyph::Right => {
            const UP: [&str; 16] = [
                "................",
                ".......##.......",
                "......#BB#......",
                ".....#BBBB#.....",
                "....#BBBBBB#....",
                "...#BBBBBBBB#...",
                "..#BBBBBBBBBB#..",
                ".#BBBBBBBBBBBB#.",
                "..####BBBB####..",
                ".....#BBBB#.....",
                ".....#BBBB#.....",
                ".....#BBBB#.....",
                ".....#BBBB#.....",
                ".....######.....",
                "................",
                "................",
            ];
            for y in 0..16i32 {
                for x in 0..16i32 {
                    let (sx, sy) = match glyph {
                        ClientGlyph::Up => (x, y),
                        ClientGlyph::Down => (x, 15 - y),
                        ClientGlyph::Right => (y, 15 - x),
                        ClientGlyph::Left => (15 - y, x),
                        ClientGlyph::Dice => unreachable!(),
                    };
                    let ch = UP[sy as usize].as_bytes()[sx as usize];
                    let color = match ch {
                        b'#' => palette(b'#'),
                        b'B' => palette(b'B'),
                        _ => continue,
                    };
                    put(&mut pixels, x, y, color);
                }
            }
        }
        ClientGlyph::Dice => {
            for y in 2..14 {
                for x in 2..14 {
                    let corner = (x == 2 || x == 13) && (y == 2 || y == 13);
                    if corner {
                        continue;
                    }
                    let border = x == 2 || x == 13 || y == 2 || y == 13;
                    let color = if border { palette(b'#') } else { palette(b'l') };
                    put(&mut pixels, x, y, color);
                }
            }
            for (x, y) in [(5, 5), (10, 5), (7, 7), (5, 10), (10, 10)] {
                for dy in 0..2 {
                    for dx in 0..2 {
                        put(&mut pixels, x + dx, y + dy, palette(b'r'));
                    }
                }
            }
        }
    }
    Image::from_rgba(16, 16, pixels).expect("a 16x16 Client View glyph is valid")
}

/// Builds the paint canvas document for one graphics entry.
#[allow(clippy::too_many_arguments)]
pub fn build_gfx_paint_document(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    file: &str,
    entry_id: u32,
    project: &Arc<Project>,
    root: &str,
    source: &AppBitmapSource,
    client_init: PaintClientInit,
) -> (Handle<DockPanel>, GfxPaintDocument) {
    let title = display::gfx_paint_title(Some(project.as_ref()), file, entry_id);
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
    let options = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Top)
            .bounds(0, 0, 0, OPTIONS_HEIGHT),
    );
    let brush_label = ui.add(
        options,
        Label::new("Size")
            .show_accel_char(false)
            .bounds(8, 8, 30, 14),
    );
    let brush_spin = ui.add(
        options,
        SpinEdit::new()
            .range(1, MAX_BRUSH)
            .value(1)
            .step(1)
            .accessible_name("Brush Size")
            .bounds(40, 4, 46, 22)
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
    let zoom_out = ui.add(
        options,
        Button::new("")
            .image(icons::image(Icon::ZoomOut))
            .accessible_name("Zoom Out")
            .hint("Zoom out (-)")
            .bounds(94, 4, 24, 22)
            .on_click(Msg::Paint(PaintMsg::Action {
                doc: doc_key.clone(),
                action: PaintAction::ZoomOut,
            })),
    );
    let zoom_label = ui.add(
        options,
        Button::new("100%")
            .accessible_name("Zoom Level")
            .hint("Choose zoom level")
            .bounds(118, 4, 54, 22)
            .on_click(Msg::Paint(PaintMsg::ZoomMenu {
                doc: doc_key.clone(),
            })),
    );
    let zoom_in = ui.add(
        options,
        Button::new("")
            .image(icons::image(Icon::ZoomIn))
            .accessible_name("Zoom In")
            .hint("Zoom in (+)")
            .bounds(172, 4, 24, 22)
            .on_click(Msg::Paint(PaintMsg::Action {
                doc: doc_key.clone(),
                action: PaintAction::ZoomIn,
            })),
    );
    let zoom_fit = ui.add(
        options,
        Button::new("")
            .image(icons::image(Icon::Fit))
            .accessible_name("Fit Frame")
            .hint("Fit frame to the canvas")
            .bounds(200, 4, 24, 22)
            .on_click(Msg::Paint(PaintMsg::Action {
                doc: doc_key.clone(),
                action: PaintAction::ZoomFit,
            })),
    );
    let flip_h = ui.add(
        options,
        Button::new("")
            .image(icons::image(Icon::FlipHorizontal))
            .accessible_name("Flip Horizontal")
            .hint("Flip horizontal")
            .bounds(232, 4, 24, 22)
            .on_click(Msg::Paint(PaintMsg::Action {
                doc: doc_key.clone(),
                action: PaintAction::FlipHorizontal,
            })),
    );
    let flip_v = ui.add(
        options,
        Button::new("")
            .image(icons::image(Icon::FlipVertical))
            .accessible_name("Flip Vertical")
            .hint("Flip vertical")
            .bounds(258, 4, 24, 22)
            .on_click(Msg::Paint(PaintMsg::Action {
                doc: doc_key.clone(),
                action: PaintAction::FlipVertical,
            })),
    );
    let onion = ui.add(
        options,
        CheckBox::new("Onion Skin")
            .checked(false)
            .accessible_name("Onion Skin")
            .bounds(292, 5, 96, 20)
            .on_change({
                let doc = doc_key.clone();
                move |checked| {
                    Msg::Paint(PaintMsg::OnionSkin {
                        doc: doc.clone(),
                        checked,
                    })
                }
            }),
    );
    let client_view_button = ui.add(
        options,
        Button::new("Client View")
            .toggle(true)
            .checked(client_init.visible)
            .accessible_name("Client View")
            .hint("Show or hide the live client view")
            .bounds(396, 4, 88, 22)
            .on_toggle(|visible| Msg::Paint(PaintMsg::ClientView { visible })),
    );
    let body_worn = gfx_lib::paperdoll_slot(file).is_some();
    let body_strength = client_init.body_strength.clamp(10, 100);
    let body_skin_rows = crate::gfx_preview::body_skins(source).max(1) as usize;
    let body_skin = client_init.body_skin.max(0) as usize;
    let body_skin_selected = body_skin.min(body_skin_rows.saturating_sub(1));
    let body_male = client_init
        .body_male
        .unwrap_or_else(|| gfx_lib::paperdoll_is_male(file));
    let body_show_control = ui.add(
        options,
        CheckBox::new("Show Body")
            .checked(client_init.show_body)
            .visible(body_worn)
            .accessible_name("Show Body")
            .hint("Show or hide the reference body")
            .bounds(490, 5, 82, 20)
            .on_change({
                let doc = doc_key.clone();
                move |checked| {
                    Msg::Paint(PaintMsg::BodyShow {
                        doc: doc.clone(),
                        checked,
                    })
                }
            }),
    );
    let body_strength_control = ui.add(
        options,
        TrackBar::horizontal()
            .range(10, 100)
            .position(i32::from(body_strength))
            .line_size(5)
            .page_size(10)
            .tick_marks(TickMarks::None)
            .wide_channel(false)
            .visible(body_worn)
            .accessible_name("Body Strength")
            .hint(format!("Reference body strength {body_strength}%"))
            .bounds(574, 4, 52, 22)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Paint(PaintMsg::BodyStrength {
                        doc: doc.clone(),
                        value,
                    })
                }
            }),
    );
    let body_percent = ui.add(
        options,
        Label::new(format!("{body_strength}%"))
            .show_accel_char(false)
            .visible(body_worn)
            .bounds(628, 8, 28, 14),
    );
    let body_gender_control = ui.add(
        options,
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .accessible_name("Body Gender")
            .hint("Reference body gender")
            .items(["Female", "Male"])
            .selected(usize::from(body_male))
            .visible(body_worn)
            .bounds(658, 4, 50, 22)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Paint(PaintMsg::BodyGender {
                        doc: doc.clone(),
                        row,
                    })
                }
            }),
    );
    let body_skin_items: Vec<String> = (0..body_skin_rows)
        .map(|row| format!("Skin {}", row + 1))
        .collect();
    let body_skin_control = ui.add(
        options,
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .accessible_name("Body Skin")
            .hint("Reference body skin")
            .items(body_skin_items)
            .selected(body_skin_selected)
            .visible(body_worn)
            .bounds(710, 4, 50, 22)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Paint(PaintMsg::BodySkin {
                        doc: doc.clone(),
                        row,
                    })
                }
            }),
    );
    let body_controls = PaintBodyControls {
        show: body_show_control,
        strength: body_strength_control,
        percent: body_percent,
        skin: body_skin_control,
        gender: body_gender_control,
    };

    let strip_panel = ui.add(
        content,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Bottom)
            .bounds(0, 0, 0, FRAME_STRIP_HEIGHT),
    );
    let frame_scroll = ui.add(
        strip_panel,
        ScrollBox::new()
            .fill_viewport(true)
            .align(Align::Client)
            .bounds(0, 0, 0, 0),
    );
    let frame_mouse_key = doc_key.clone();
    let frame_key_key = doc_key.clone();
    let frame_canvas = ui.add(
        frame_scroll,
        Canvas::new()
            .focusable(true)
            .accessible_name("Frames")
            .bounds(0, 0, 400, FRAME_HEADER_H + FRAME_ROW_H + 4)
            .on_mouse(move |event| match event.kind {
                MouseKind::Down(MouseButton::Left) | MouseKind::Move | MouseKind::Leave => {
                    Some(Msg::Paint(PaintMsg::FrameMouse {
                        doc: frame_mouse_key.clone(),
                        event,
                    }))
                }
                _ => None,
            })
            .on_key(move |event| {
                if !event.pressed {
                    return None;
                }
                let m = event.modifiers;
                if m.ctrl || m.alt || m.logo {
                    return None;
                }
                let handled = matches!(
                    event.key,
                    bevel::Key::Left
                        | bevel::Key::Right
                        | bevel::Key::Up
                        | bevel::Key::Down
                        | bevel::Key::Home
                        | bevel::Key::End
                        | bevel::Key::PageUp
                        | bevel::Key::PageDown
                        | bevel::Key::Enter
                        | bevel::Key::Space
                );
                handled.then(|| {
                    Msg::Paint(PaintMsg::FrameKey {
                        doc: frame_key_key.clone(),
                        event: event.clone(),
                    })
                })
            }),
    );
    let frame_splitter = ui.add(
        content,
        Splitter::new()
            .align(Align::Bottom)
            .bounds(0, 0, 100, 3)
            .min_size(40)
            .auto_snap(true),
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
    let tool_strip = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .bounds(0, 0, TOOL_STRIP_WIDTH, 400),
    );
    let mut tool_buttons = Vec::new();
    for (index, tool) in PaintTool::ALL.iter().copied().enumerate() {
        let col = (index % 2) as i32;
        let row = (index / 2) as i32;
        let handle = ui.add(
            tool_strip,
            Button::new("")
                .image(icons::image(tool_icon(tool)))
                .toggle(true)
                .checked(tool == PaintTool::Pencil)
                .accessible_name(tool.caption())
                .hint(format!("{} ({})", tool.caption(), tool.shortcut_label()))
                .bounds(4 + col * 28, 6 + row * 28, TOOL_BUTTON, TOOL_BUTTON)
                .on_click(Msg::Paint(PaintMsg::Tool {
                    doc: doc_key.clone(),
                    tool,
                })),
        );
        tool_buttons.push((tool, handle));
    }
    let default_colour = PALETTE[9];
    let current_swatch = ui.add(
        tool_strip,
        Canvas::new()
            .accessible_name("Current Color")
            .bounds(12, 154, 36, 36),
    );

    let side_panel = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .bounds(760, 0, SIDE_WIDTH, 400),
    );
    let layers_label = ui.add(
        side_panel,
        Label::new("Layers of This Frame")
            .show_accel_char(false)
            .bounds(8, 8, 212, 14),
    );
    let layers_scroll = ui.add(side_panel, ScrollBox::new().bounds(8, 20, 212, 260));
    let layer_mouse_key = doc_key.clone();
    let layer_key_key = doc_key.clone();
    let layers_canvas = ui.add(
        layers_scroll,
        Canvas::new()
            .focusable(true)
            .accessible_name("Layers of This Frame")
            .bounds(0, 0, 196, LAYER_ROW)
            .on_mouse(move |event| match event.kind {
                MouseKind::Down(MouseButton::Left)
                | MouseKind::Move
                | MouseKind::Up(MouseButton::Left) => Some(Msg::Paint(PaintMsg::LayerMouse {
                    doc: layer_mouse_key.clone(),
                    event,
                })),
                _ => None,
            })
            .on_key(move |event| {
                if !event.pressed {
                    return None;
                }
                let m = event.modifiers;
                if m.ctrl || m.alt || m.logo {
                    return None;
                }
                let handled = match event.key {
                    bevel::Key::Up
                    | bevel::Key::Down
                    | bevel::Key::Home
                    | bevel::Key::End
                    | bevel::Key::Space
                    | bevel::Key::Enter
                    | bevel::Key::Delete
                    | bevel::Key::F(2) => true,
                    bevel::Key::Char(c) => PaintTool::from_shortcut(c, m.shift).is_some(),
                    _ => false,
                };
                handled.then(|| {
                    Msg::Paint(PaintMsg::LayerKey {
                        doc: layer_key_key.clone(),
                        event: event.clone(),
                    })
                })
            }),
    );
    let layers_buttons_panel = ui.add(
        side_panel,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(8, 234, 212, 24),
    );
    let layer_button_specs: [(&str, Icon, PaintLayerAction, &str); 6] = [
        (
            "Add Layer",
            Icon::LayerAdd,
            PaintLayerAction::Add,
            "New Layer",
        ),
        (
            "Duplicate Layer",
            Icon::Copy,
            PaintLayerAction::Duplicate,
            "Duplicate Layer",
        ),
        (
            "Delete Layer",
            Icon::Delete,
            PaintLayerAction::Delete,
            "Delete Layer",
        ),
        (
            "Move Layer Up",
            Icon::LayerUp,
            PaintLayerAction::MoveUp,
            "Move Layer Up",
        ),
        (
            "Move Layer Down",
            Icon::LayerDown,
            PaintLayerAction::MoveDown,
            "Move Layer Down",
        ),
        (
            "Merge Down",
            Icon::LayerMergeDown,
            PaintLayerAction::MergeDown,
            "Merge Down",
        ),
    ];
    let layer_button_x = [1, 27, 53, 83, 109, 139];
    for separator_x in [79, 135] {
        ui.add(
            layers_buttons_panel,
            Panel::new()
                .bevel_outer(Bevel::Lowered)
                .bounds(separator_x, 5, 2, 14),
        );
    }
    let mut layer_buttons = Vec::new();
    for (index, (caption, icon, action, hint)) in layer_button_specs.into_iter().enumerate() {
        let handle = ui.add(
            layers_buttons_panel,
            Button::new("")
                .image(icons::image(icon))
                .accessible_name(caption)
                .hint(hint)
                .bounds(layer_button_x[index], 1, 24, 22)
                .on_click(Msg::Paint(PaintMsg::LayerAction {
                    doc: doc_key.clone(),
                    action,
                })),
        );
        layer_buttons.push(handle);
    }
    let colour_label = ui.add(
        side_panel,
        Label::new("Colors")
            .show_accel_char(false)
            .bounds(8, 272, 212, 14),
    );
    let palette_mouse_key = doc_key.clone();
    let palette_key_key = doc_key.clone();
    let palette_canvas = ui.add(
        side_panel,
        Canvas::new()
            .focusable(true)
            .accessible_name("Color Palette")
            .bounds(8, 286, 212, 54)
            .on_mouse(move |event| match event.kind {
                MouseKind::Down(MouseButton::Left) => Some(Msg::Paint(PaintMsg::PaletteMouse {
                    doc: palette_mouse_key.clone(),
                    event,
                })),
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
                            doc: palette_key_key.clone(),
                            event: event.clone(),
                        }))
                    }
                    bevel::Key::Char(c) if !modifiers.ctrl && is_paint_shortcut_char(c) => {
                        Some(Msg::Paint(PaintMsg::Key {
                            doc: palette_key_key.clone(),
                            event: event.clone(),
                        }))
                    }
                    _ => None,
                }
            }),
    );
    let hex_edit = ui.add(
        side_panel,
        Edit::new("#ff0000")
            .max_length(7)
            .placeholder("#rrggbb")
            .accessible_name("Hex Color")
            .bounds(34, 344, 70, 21)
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
        Button::new("More Colors\u{2026}")
            .accessible_name("More Colors")
            .hint("Choose any color")
            .bounds(108, 344, 112, 22)
            .on_click(Msg::Paint(PaintMsg::MoreColours {
                doc: doc_key.clone(),
            })),
    );

    let canvas_host = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(60, 0, 320, 400),
    );
    let mouse_key = doc_key.clone();
    let key_key = doc_key.clone();
    let canvas = ui.add(
        canvas_host,
        Canvas::new()
            .focusable(true)
            .cursor_shape(Cursor::Crosshair)
            .accessible_name("Paint Canvas")
            .bounds(0, 0, 320, 400)
            .on_mouse(move |event| {
                Some(Msg::Paint(PaintMsg::Mouse {
                    doc: mouse_key.clone(),
                    event,
                }))
            })
            .on_key(move |event| {
                let m = event.modifiers;
                let handled = match event.key {
                    bevel::Key::Space => true,
                    bevel::Key::Escape
                    | bevel::Key::Delete
                    | bevel::Key::PageUp
                    | bevel::Key::PageDown => event.pressed,
                    bevel::Key::Char(ch) if m.ctrl && ch.eq_ignore_ascii_case(&'a') => {
                        event.pressed
                    }
                    bevel::Key::Char(ch) if !m.ctrl && !m.alt && !m.logo => {
                        event.pressed
                            && (is_paint_shortcut_char(ch)
                                || ch == '0'
                                || PaintTool::from_shortcut(ch, m.shift).is_some())
                    }
                    _ => false,
                };
                handled.then(|| {
                    Msg::Paint(PaintMsg::Key {
                        doc: key_key.clone(),
                        event: event.clone(),
                    })
                })
            }),
    );

    let client_divider = ui.add(
        body,
        Canvas::new()
            .cursor_shape(Cursor::ResizeHorizontal)
            .accessible_name("Canvas Divider")
            .bounds(380, 0, CLIENT_DIVIDER_WIDTH, 400)
            .on_mouse({
                let doc = doc_key.clone();
                move |event| match event.kind {
                    MouseKind::Down(MouseButton::Left)
                    | MouseKind::Move
                    | MouseKind::Up(MouseButton::Left)
                    | MouseKind::Leave => Some(Msg::Paint(PaintMsg::ClientDivider {
                        doc: doc.clone(),
                        event,
                    })),
                    _ => None,
                }
            }),
    );
    let client_panel = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .bounds(384, 0, 320, 400),
    );
    let client_layer_available = client_view::layer_choices(project, file).len() > 1;
    let init_grid = client_init.view.grid;
    let init_playing = client_init.view.playing;
    let init_direction = client_init.view.direction;
    let client_toolbar_bar = ui.add(
        client_panel,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, 320, CLIENT_TOOLBAR_HEIGHT),
    );
    let action_msg = |action: ClientViewAction| {
        Msg::Paint(PaintMsg::ClientAction {
            doc: doc_key.clone(),
            action,
        })
    };
    let toolbar_zoom_out = ui.add(
        client_toolbar_bar,
        Button::new("")
            .image(icons::image(Icon::ZoomOut))
            .accessible_name("Client Zoom Out")
            .hint("Zoom out")
            .bounds(0, 1, 18, 22)
            .on_click(action_msg(ClientViewAction::ZoomOut)),
    );
    let toolbar_zoom = ui.add(
        client_toolbar_bar,
        Button::new("200%")
            .accessible_name("Client View Zoom")
            .hint("Reset the Client View zoom to 100%")
            .bounds(0, 1, 30, 22)
            .on_click(action_msg(ClientViewAction::ResetZoom)),
    );
    let toolbar_zoom_in = ui.add(
        client_toolbar_bar,
        Button::new("")
            .image(icons::image(Icon::ZoomIn))
            .accessible_name("Client Zoom In")
            .hint("Zoom in")
            .bounds(0, 1, 18, 22)
            .on_click(action_msg(ClientViewAction::ZoomIn)),
    );
    let toolbar_fit = ui.add(
        client_toolbar_bar,
        Button::new("")
            .image(icons::image(Icon::Fit))
            .accessible_name("Client Fit")
            .hint("Fit the sample in the Client View")
            .bounds(0, 1, 18, 22)
            .on_click(action_msg(ClientViewAction::Fit)),
    );
    let toolbar_grid = ui.add(
        client_toolbar_bar,
        Button::new("")
            .image(icons::image(Icon::Grid))
            .toggle(true)
            .checked(init_grid)
            .accessible_name("Client Grid")
            .hint("Show or hide the tile grid")
            .bounds(0, 1, 18, 22)
            .on_toggle({
                let doc = doc_key.clone();
                move |checked| {
                    Msg::Paint(PaintMsg::ClientAction {
                        doc: doc.clone(),
                        action: ClientViewAction::Grid(checked),
                    })
                }
            }),
    );
    let toolbar_play = ui.add(
        client_toolbar_bar,
        Button::new("")
            .image(icons::image(Icon::Animate))
            .toggle(true)
            .checked(init_playing)
            .accessible_name("Client Play")
            .hint("Play or pause animations")
            .bounds(0, 1, 18, 22)
            .on_toggle({
                let doc = doc_key.clone();
                move |checked| {
                    Msg::Paint(PaintMsg::ClientAction {
                        doc: doc.clone(),
                        action: ClientViewAction::Play(checked),
                    })
                }
            }),
    );
    let mut direction_handles = Vec::with_capacity(4);
    for direction in Direction::ALL {
        let (name, glyph, hint) = match direction {
            Direction::Down => ("Down", ClientGlyph::Down, "Face down"),
            Direction::Left => ("Left", ClientGlyph::Left, "Face left"),
            Direction::Up => ("Up", ClientGlyph::Up, "Face up"),
            Direction::Right => ("Right", ClientGlyph::Right, "Face right"),
        };
        let doc = doc_key.clone();
        let handle = ui.add(
            client_toolbar_bar,
            Button::new("")
                .image(client_glyph_image(glyph))
                .toggle(true)
                .checked(init_direction == direction)
                .accessible_name(format!("Client Direction {name}"))
                .hint(hint)
                .bounds(0, 1, 18, 22)
                .on_toggle(move |_| {
                    Msg::Paint(PaintMsg::ClientAction {
                        doc: doc.clone(),
                        action: ClientViewAction::Direction(direction),
                    })
                }),
        );
        direction_handles.push(handle);
    }
    let toolbar_directions: [Handle<Button<Msg>>; 4] = direction_handles
        .try_into()
        .unwrap_or_else(|_| unreachable!("four Client View direction buttons"));
    let toolbar_place = ui.add(
        client_toolbar_bar,
        Button::new("")
            .image(icons::image(Icon::Maps))
            .accessible_name("Map and Coordinates")
            .hint("Choose the sample map and tile")
            .bounds(0, 1, 18, 22)
            .on_click(action_msg(ClientViewAction::PickPlace)),
    );
    let toolbar_random = ui.add(
        client_toolbar_bar,
        Button::new("")
            .image(client_glyph_image(ClientGlyph::Dice))
            .accessible_name("Random Place")
            .hint("Move the sample to a random map tile")
            .bounds(0, 1, 18, 22)
            .on_click(action_msg(ClientViewAction::RandomPlace)),
    );
    let toolbar_layer = ui.add(
        client_toolbar_bar,
        Button::new("")
            .image(icons::image(Icon::Overlays))
            .visible(client_layer_available)
            .accessible_name("Map Layer")
            .hint("Map layer: Ground")
            .bounds(0, 1, 18, 22)
            .on_click(action_msg(ClientViewAction::NextLayer)),
    );
    let toolbar_edit_offsets = ui.add(
        client_panel,
        Button::new("Edit Offsets")
            .toggle(true)
            .checked(false)
            .accessible_name("Edit Offsets")
            .hint("Drag drawing offsets in the view")
            .bounds(0, 1, 76, 22)
            .on_toggle({
                let doc = doc_key.clone();
                move |checked| {
                    Msg::Paint(PaintMsg::EditOffsets {
                        doc: doc.clone(),
                        checked,
                    })
                }
            }),
    );
    let client_toolbar = PaintClientToolbar {
        bar: client_toolbar_bar,
        zoom_out: toolbar_zoom_out,
        zoom: toolbar_zoom,
        zoom_in: toolbar_zoom_in,
        fit: toolbar_fit,
        grid: toolbar_grid,
        play: toolbar_play,
        directions: toolbar_directions,
        place: toolbar_place,
        random: toolbar_random,
        layer: toolbar_layer,
        edit_offsets: toolbar_edit_offsets,
    };
    let client_callback_key = doc_key.clone();
    let client_view = client_view::build_viewport(
        ui,
        client_panel,
        source.clone(),
        Arc::new(move |event| {
            Msg::Paint(PaintMsg::ClientEvent {
                doc: client_callback_key.clone(),
                event,
            })
        }),
    );
    let client_edit_label = ui.add(
        client_panel,
        Label::new("")
            .show_accel_char(false)
            .visible(false)
            .bounds(4, 0, 100, 14),
    );
    let buttons = PaintButtons {
        tools: tool_buttons,
        zoom_in,
        zoom_out,
        zoom_fit,
        flip_h,
        flip_v,
        onion,
        client_view: client_view_button,
        layer_add: layer_buttons[0],
        layer_duplicate: layer_buttons[1],
        layer_delete: layer_buttons[2],
        layer_up: layer_buttons[3],
        layer_down: layer_buttons[4],
        layer_merge: layer_buttons[5],
    };
    let mut document = GfxPaintDocument {
        doc_key: doc_key.clone(),
        project_arc: project.clone(),
        bitmap_source: source.clone(),
        file: file.to_owned(),
        entry_id,
        title,
        frames: Vec::new(),
        current_frame: 0,
        layers: Vec::new(),
        selected: 0,
        key: PaintKey::Black,
        tool: PaintTool::Pencil,
        brush_size: 1,
        color: default_colour,
        recent: Vec::new(),
        zoom: 1,
        onion_skin: false,
        hover: None,
        focus: None,
        view_size: (0, 0),
        canvas_size: (320, 400),
        client_size: (320, 400),
        client_view_visible: client_init.visible,
        client_split_permille: client_init.split_permille.clamp(0, 1000),
        client_split_px: 0,
        client_split_span: 0,
        client_drag: None,
        client_state: client_init.view,
        edit_offsets: false,
        client_edit_label,
        client_toolbar,
        client_layer_available,
        body_show: client_init.show_body,
        body_strength,
        body_skin: client_init.body_skin.max(0),
        body_male: client_init.body_male,
        body_controls,
        body_cache: None,
        body_worn,
        layers_scroll_size: (212, 260),
        palette_width: 212,
        buttons,
        brush_label,
        brush_spin,
        zoom_label,
        canvas,
        layers_canvas,
        layers_scroll,
        frame_canvas,
        frame_scroll,
        frame_strip: strip_panel,
        frame_splitter,
        tool_strip,
        side_panel,
        palette_canvas,
        current_swatch,
        hex_edit,
        more_button,
        client_view,
        client_panel,
        client_divider,
        canvas_host,
        layers_buttons_panel,
        display_cache: None,
        cutout_cache: None,
        onion_cache: None,
        base_resource: None,
        drag: None,
        drag_before_layers: None,
        drag_selection: None,
        space_down: false,
        layer_drag: None,
        layer_drop: None,
        unsaved_frames: BTreeSet::new(),
        thumb_invalid: BTreeSet::new(),
        frame_rows: Vec::new(),
        frame_col_steps: Vec::new(),
        frame_col_groups: Vec::new(),
        frame_cells: Vec::new(),
        frame_grid_cells: Vec::new(),
        frame_row_of: Vec::new(),
        frame_col_of: Vec::new(),
        frame_grid_size: (400, FRAME_HEADER_H + FRAME_ROW_H + 4),
        frame_hovered: None,
        frame_strip_height: FRAME_STRIP_HEIGHT,
        frame_strip_user_height: None,
        frame_strip_initialized: false,
        pending_fit: true,
        layers_label,
        colour_label,
    };
    reload_paint_document(ui, &mut document, project, root, source);
    (panel, document)
}

/// Redraws the save marks in a paint document's frame strip.
pub(crate) fn refresh_paint_marks(ui: &mut Ui<Msg>, doc: &GfxPaintDocument) {
    draw_frame_grid(ui, doc);
}

fn tool_icon(tool: PaintTool) -> Icon {
    match tool {
        PaintTool::Select => Icon::Select,
        PaintTool::Move => Icon::Move,
        PaintTool::Pencil => Icon::Pencil,
        PaintTool::Brush => Icon::Brush,
        PaintTool::Eraser => Icon::Eraser,
        PaintTool::Fill => Icon::Fill,
        PaintTool::EyeDropper => Icon::EyeDropper,
        PaintTool::Line => Icon::Line,
        PaintTool::Rectangle => Icon::Rectangle,
        PaintTool::RectangleFilled => Icon::RectangleFilled,
    }
}

/// Keys the paint canvas handles as plain characters (tools, brush size, zoom).
pub fn is_paint_shortcut_char(c: char) -> bool {
    matches!(
        c.to_ascii_lowercase(),
        's' | 'm' | 'p' | 'b' | 'e' | 'f' | 'i' | 'l' | 'r'
    ) || matches!(c, '[' | ']' | '+' | '=' | '-' | '_')
}

impl App {
    /// Opens the paint canvas for one graphics entry, optionally selecting a
    /// sheet frame by its resource and rectangle.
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
            let project = open.project.clone();
            let Some(paint) = self.documents[index].paint.as_mut() else {
                return;
            };
            if let Some(resource) = focus_resource {
                paint.focus = focus_frame.map(|rect| (resource, rect));
                let target = paint.frames.iter().position(|frame| {
                    frame.resource == resource && focus_frame.is_none_or(|rect| frame.rect == rect)
                });
                if let Some(target) = target {
                    switch_frame(ui, paint, &project, source, target);
                }
            }
            refresh_paint_ui(ui, paint, &project, source);
            let canvas = paint.canvas;
            ui.focus(canvas);
            update_paint_status(ui, self.status, paint);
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

    fn open_paint_rename_dialog(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        if let Some(old) = self.paint_rename.take() {
            ui.close(old.form);
        }
        let Some(doc) = paint_doc_ref(&self.documents, key) else {
            return;
        };
        let Some(layer) = doc.layers.get(doc.selected) else {
            return;
        };
        let current = layer.name.clone();
        let doc_key = key.clone();
        let width = 340;
        let height = 126;
        let mut form = ui
            .form()
            .caption("Rename Layer")
            .client_size(width, height)
            .border(BorderStyle::Dialog)
            .modal(self.form)
            .centered()
            .on_result({
                let doc = doc_key.clone();
                move |result| {
                    Msg::Paint(PaintMsg::RenameResult {
                        doc: doc.clone(),
                        result,
                    })
                }
            });
        form.add(
            Label::new("Layer name:")
                .show_accel_char(false)
                .bounds(12, 14, width - 24, 16),
        );
        let text_doc = doc_key.clone();
        let edit = form.add(
            Edit::new(current.as_str())
                .max_length(48)
                .accessible_name("Layer Name")
                .bounds(12, 34, width - 24, 22)
                .on_change(move |text| {
                    Msg::Paint(PaintMsg::RenameText {
                        doc: text_doc.clone(),
                        text,
                    })
                }),
        );
        form.add(
            Button::new("OK")
                .default(true)
                .modal_result(ModalResult::Ok)
                .bounds(width - 12 - 78 - 8 - 78, height - 35, 78, 23),
        );
        form.add(
            Button::new("Cancel")
                .cancel(true)
                .modal_result(ModalResult::Cancel)
                .bounds(width - 12 - 78, height - 35, 78, 23),
        );
        let form_id = form.id();
        form.ui().focus(edit);
        form.ui()[edit].select_all();
        self.paint_rename = Some(PaintRenameDialog {
            form: form_id,
            doc: doc_key,
            text: current.clone(),
            original: current,
        });
    }

    /// Dispatches messages from the graphics paint canvas document.
    pub(crate) fn handle_paint_message(&mut self, ui: &mut Ui<Msg>, message: PaintMsg) {
        match message {
            PaintMsg::Tool { doc, tool } => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    paint.tool = tool;
                    if tool != PaintTool::Pencil && tool != PaintTool::Brush {
                        // keep brush size for the tools that use it
                    }
                    update_paint_labels(ui, paint);
                    update_paint_buttons(ui, paint);
                    let line = paint_status_line(paint);
                    status::set_message(ui, self.status, line);
                } else {
                    status::set_message(ui, self.status, format!("{} selected", tool.caption()));
                }
            }
            PaintMsg::BrushSize { doc, size } => {
                let size = size.clamp(1, MAX_BRUSH) as u8;
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    paint.brush_size = size;
                    update_paint_labels(ui, paint);
                }
                status::set_message(ui, self.status, format!("Brush size {size}"));
            }
            PaintMsg::OnionSkin { doc, checked } => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    paint.onion_skin = checked;
                    paint.onion_cache = None;
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    let Some(source) = self.bitmaps.as_ref() else {
                        return;
                    };
                    ensure_onion_cache(paint, &open.project, source);
                    draw_checker_and_canvas(ui, paint);
                    update_paint_buttons(ui, paint);
                }
            }
            PaintMsg::BodyShow { doc, checked } => {
                let _ = doc;
                if self.settings.paint_show_body != checked {
                    self.settings.paint_show_body = checked;
                    self.save_settings(ui);
                }
                self.refresh_paint_body(ui);
                status::set_message(
                    ui,
                    self.status,
                    if checked {
                        "Body reference shown"
                    } else {
                        "Body reference hidden"
                    },
                );
            }
            PaintMsg::BodyStrength { doc, value } => {
                let _ = doc;
                let value = value.clamp(10, 100) as u8;
                if self.settings.paint_body_strength != value {
                    self.settings.paint_body_strength = value;
                    self.save_settings(ui);
                }
                self.refresh_paint_body(ui);
                status::set_message(ui, self.status, format!("Body strength {value}%"));
            }
            PaintMsg::BodySkin { doc, row } => {
                let _ = doc;
                let value = i64::try_from(row.unwrap_or(0)).unwrap_or(0);
                if self.settings.paint_body_skin != value {
                    self.settings.paint_body_skin = value;
                    self.save_settings(ui);
                }
                self.refresh_paint_body(ui);
                status::set_message(ui, self.status, format!("Body skin {}", value + 1));
            }
            PaintMsg::BodyGender { doc, row } => {
                let _ = doc;
                let male = row == Some(1);
                if self.settings.paint_body_male != Some(male) {
                    self.settings.paint_body_male = Some(male);
                    self.save_settings(ui);
                }
                self.refresh_paint_body(ui);
                status::set_message(
                    ui,
                    self.status,
                    if male { "Body: Male" } else { "Body: Female" },
                );
            }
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
                    format!("Color #{:02x}{:02x}{:02x}", color[0], color[1], color[2]),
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
                        format!("Color #{:02x}{:02x}{:02x}", color[0], color[1], color[2]),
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
            PaintMsg::Action { doc, action } => {
                self.handle_paint_action(ui, &doc, action);
            }
            PaintMsg::ZoomMenu { doc } => {
                let Some(handle) = paint_doc_ref(&self.documents, &doc).map(|p| p.zoom_label)
                else {
                    return;
                };
                let Some(rect) = ui.widget_rect(handle) else {
                    return;
                };
                let Some(origin) = ui.form_client_origin(self.form) else {
                    return;
                };
                let point = Point::new(rect.x - origin.x, rect.bottom() - origin.y);
                let mut menu = Menu::new();
                for percent in [100u32, 200, 400, 800, 1600] {
                    menu = menu.item(MenuItem::new(format!("{percent}%")).on_click(Msg::Paint(
                        PaintMsg::ZoomTo {
                            doc: doc.clone(),
                            zoom: Some(percent),
                        },
                    )));
                }
                menu = menu
                    .separator()
                    .item(MenuItem::new("Fit").on_click(Msg::Paint(PaintMsg::ZoomTo {
                        doc: doc.clone(),
                        zoom: None,
                    })));
                ui.popup_menu(self.form, menu, point);
            }
            PaintMsg::ZoomTo { doc, zoom } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let project = open.project.clone();
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(paint) = paint_doc_mut(&mut self.documents, &doc) else {
                    return;
                };
                if let Some(percent) = zoom {
                    let target = (percent / 100).max(1);
                    if let Some(view) = paint.frame_view_mut() {
                        view.zoom = target;
                        view.pan = Point::new(0, 0);
                        view.fitted = true;
                    }
                    paint.sync_zoom_field();
                    invalidate_caches(paint);
                    after_zoom_change(ui, paint, &project, source);
                    status::set_message(ui, self.status, format!("Zoom {percent}%"));
                } else {
                    let (width, height) = paint.canvas_size;
                    let fit = fit_zoom(paint, width, height).max(1);
                    if let Some(view) = paint.frame_view_mut() {
                        view.zoom = fit;
                        view.pan = Point::new(0, 0);
                        view.fitted = true;
                    }
                    paint.sync_zoom_field();
                    invalidate_caches(paint);
                    after_zoom_change(ui, paint, &project, source);
                    status::set_message(ui, self.status, format!("Zoom {}%", fit * 100));
                }
            }
            PaintMsg::Key { doc, event } => {
                self.handle_paint_key(ui, &doc, &event);
            }
            PaintMsg::Mouse { doc, event } => {
                self.handle_paint_mouse(ui, &doc, event);
            }
            PaintMsg::LayerMouse { doc, event } => {
                self.handle_paint_layer_mouse(ui, &doc, event);
            }
            PaintMsg::LayerKey { doc, event } => {
                self.handle_paint_layer_key(ui, &doc, &event);
            }
            PaintMsg::LayerAction { doc, action } => {
                self.handle_paint_layer_action(ui, &doc, action);
            }
            PaintMsg::RenameText { doc, text } => {
                if let Some(dialog) = self.paint_rename.as_mut()
                    && dialog.doc == doc
                {
                    dialog.text = text;
                }
            }
            PaintMsg::RenameResult { doc, result } => {
                let Some(dialog) = self.paint_rename.take() else {
                    return;
                };
                if ui.form_rect(dialog.form).is_some() {
                    ui.close(dialog.form);
                }
                if dialog.doc != doc || result != ModalResult::Ok {
                    return;
                }
                let name = dialog.text.trim().to_owned();
                if name.is_empty() {
                    status::set_message(ui, self.status, "Type a layer name");
                    return;
                }
                if name == dialog.original {
                    return;
                }
                self.paint_rename_layer(ui, &doc, name);
            }
            PaintMsg::FrameMouse { doc, event } => {
                self.handle_paint_frame_mouse(ui, &doc, event);
            }
            PaintMsg::FrameKey { doc, event } => {
                self.handle_paint_frame_key(ui, &doc, &event);
            }
            PaintMsg::Resize { doc, width, height } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let project = open.project.clone();
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    layout_paint_document(ui, paint, width, height);
                    refresh_client_view(ui, paint, &project, source);
                    update_paint_labels(ui, paint);
                    update_paint_buttons(ui, paint);
                }
            }
            PaintMsg::ClientView { visible } => {
                self.set_client_view_visible(ui, visible);
            }
            PaintMsg::ClientDivider { doc, event } => {
                let mut changed = false;
                let mut finished = false;
                let mut permille = None;
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    match event.kind {
                        MouseKind::Down(MouseButton::Left) => {
                            paint.client_drag = Some((event.position.x, paint.client_split_px));
                        }
                        MouseKind::Move => {
                            if let Some((start_x, start_px)) = paint.client_drag {
                                let delta = event.position.x.saturating_sub(start_x);
                                let span = paint.client_split_span.max(1);
                                let min = CLIENT_PANE_MIN.min(span / 2);
                                let new_px = (start_px + delta).clamp(min, (span - min).max(min));
                                let next = ((i64::from(new_px) * 1000) / i64::from(span))
                                    .clamp(0, 1000)
                                    as u16;
                                if next != paint.client_split_permille {
                                    paint.client_split_permille = next;
                                    permille = Some(next);
                                    changed = true;
                                }
                            }
                        }
                        MouseKind::Up(MouseButton::Left) => {
                            if paint.client_drag.take().is_some() {
                                finished = true;
                            }
                        }
                        MouseKind::Leave if paint.client_drag.is_none() => {}
                        _ => {}
                    }
                    if changed {
                        let (width, height) = paint.view_size;
                        layout_paint_document(ui, paint, width, height);
                    }
                }
                if let Some(permille) = permille {
                    self.settings.paint_client_split = Some(permille);
                }
                if finished {
                    self.save_settings(ui);
                    let message = if let Some(paint) = paint_doc_ref(&self.documents, &doc) {
                        format!(
                            "Client View divider {}%",
                            (paint.client_split_permille as i32 + 5) / 10
                        )
                    } else {
                        "Client View divider moved".to_owned()
                    };
                    status::set_message(ui, self.status, message);
                }
            }
            PaintMsg::EditOffsets { doc, checked } => {
                let Some(source) = self.bitmaps.clone() else {
                    return;
                };
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let mut viewport = None;
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    paint.edit_offsets = checked;
                    if !checked {
                        paint.client_state.clear_offset_edit_state();
                    }
                    viewport = Some(paint.client_view);
                    let (width, height) = paint.view_size;
                    layout_paint_document(ui, paint, width, height);
                    refresh_client_view(ui, paint, &project, &source);
                    update_paint_edit_label(ui, paint, &project);
                    update_paint_buttons(ui, paint);
                }
                if let Some(viewport) = viewport {
                    ui[viewport].set_cursor(if checked {
                        bevel::Cursor::Grab
                    } else {
                        bevel::Cursor::Arrow
                    });
                }
                status::set_message(
                    ui,
                    self.status,
                    if checked {
                        "Edit Offsets on"
                    } else {
                        "Edit Offsets off"
                    },
                );
            }
            PaintMsg::ClientEvent { doc, event } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let project = open.project.clone();
                let source = source.clone();
                let mut edit_outcome = None;
                let (status_msg, save_prefs) = {
                    let Some(paint) = paint_doc_mut(&mut self.documents, &doc) else {
                        return;
                    };
                    let mut status_msg = None;
                    let mut save_prefs = false;
                    let mut refresh = false;
                    match event {
                        ClientViewEvent::Resize { width, height } => {
                            paint.client_state.view_size = (width.max(1), height.max(1));
                            refresh = true;
                        }
                        ClientViewEvent::Frame { since } => {
                            if !paint.client_state.playing {
                                return;
                            }
                            let next = eostudio_render::Clock::from_elapsed(since);
                            if next.ticks() >= paint.client_state.clock.ticks() {
                                paint.client_state.clock = next;
                                refresh = true;
                            }
                        }
                        ClientViewEvent::Key(event) => {
                            if let Some(cancel) = paint.client_state.cancel_edit_key(&event) {
                                edit_outcome = Some(cancel);
                                refresh = true;
                            } else {
                                refresh = true;
                                if event.pressed && !event.modifiers.ctrl {
                                    match event.key {
                                        bevel::Key::Char('+') | bevel::Key::Char('=')
                                            if paint.client_state.zoom_in(&project, None) =>
                                        {
                                            status_msg = Some(format!(
                                                "Client View zoom {}%",
                                                paint.client_state.zoom
                                            ));
                                            save_prefs = true;
                                        }
                                        bevel::Key::Char('-')
                                            if paint.client_state.zoom_out(&project, None) =>
                                        {
                                            status_msg = Some(format!(
                                                "Client View zoom {}%",
                                                paint.client_state.zoom
                                            ));
                                            save_prefs = true;
                                        }
                                        bevel::Key::Char('0')
                                            if paint.client_state.reset_zoom(&project) =>
                                        {
                                            status_msg = Some("Client View zoom 100%".to_owned());
                                            save_prefs = true;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        ClientViewEvent::Mouse(event) => {
                            let subject = client_subject(paint, &project);
                            let outfit = source.project_outfit();
                            let outcome = match subject.as_ref() {
                                Some(subject) => paint.client_state.handle_mouse_with(
                                    &project,
                                    &source,
                                    subject,
                                    &outfit,
                                    paint.edit_offsets,
                                    &event,
                                ),
                                None => paint.client_state.handle_mouse(&project, &event),
                            };
                            if let Some(edit) = outcome.edit.clone() {
                                edit_outcome = Some(edit);
                                refresh = true;
                            }
                            if outcome.changed {
                                refresh = true;
                                if let Some(place) = outcome.place_changed.as_ref() {
                                    let map_name = project
                                        .map_schema()
                                        .and_then(|schema| {
                                            project.map_documents.get(&place.map).map(|map| {
                                                eostudio_core::map_model::map_display_name(
                                                    &place.map, map, schema,
                                                )
                                            })
                                        })
                                        .unwrap_or_default();
                                    status_msg = Some(format!(
                                        "Sample tile ({}, {}) on {map_name}",
                                        place.x, place.y
                                    ));
                                    save_prefs = true;
                                } else if outcome.zoom_changed {
                                    status_msg = Some(format!(
                                        "Client View zoom {}%",
                                        paint.client_state.zoom
                                    ));
                                    save_prefs = true;
                                }
                            }
                        }
                    }
                    if refresh {
                        refresh_client_view(ui, paint, &project, &source);
                    }
                    update_paint_edit_label(ui, paint, &project);
                    update_paint_buttons(ui, paint);
                    (status_msg, save_prefs)
                };
                let viewport = paint_doc_ref(&self.documents, &doc).map(|paint| paint.client_view);
                if let Some(viewport) = viewport {
                    let cursor = paint_doc_ref(&self.documents, &doc)
                        .map(|paint| paint.client_state.edit_cursor())
                        .unwrap_or(bevel::Cursor::Arrow);
                    ui[viewport].set_cursor(cursor);
                }
                let edit_move = matches!(
                    edit_outcome,
                    Some(crate::client_view::ClientEditOutcome::DragMove { .. })
                );
                if let Some(edit) = edit_outcome {
                    drop(project);
                    drop(source);
                    self.apply_client_edit_outcome(ui, &doc, Some(edit));
                    if edit_move {
                        let project_now = self
                            .open
                            .as_ref()
                            .map(|open| open.project.clone())
                            .expect("open project");
                        let source_now = self.bitmaps.clone().expect("bitmaps");
                        if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                            update_paint_edit_label(ui, paint, &project_now);
                            refresh_client_view(ui, paint, &project_now, &source_now);
                        }
                    }
                }
                if save_prefs {
                    self.persist_paint_client_prefs(ui, &doc);
                }
                if let Some(message) = status_msg {
                    status::set_message(ui, self.status, message);
                }
            }
            PaintMsg::ClientAction { doc, action } => {
                self.handle_client_view_action(ui, &doc, action);
            }
            #[cfg(test)]
            PaintMsg::ForceAsyncMapForTest { doc } => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc) {
                    paint.client_state.force_async_map_load = true;
                }
            }
            PaintMsg::ClientSceneReady { doc, result } => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                if let Some(paint) = paint_doc_mut(&mut self.documents, &doc)
                    && let Some(update) = paint.client_state.finish_async_map_load(*result)
                {
                    let viewport = paint.client_view;
                    apply_client_update(ui, viewport, update);
                    let animating = paint.client_state.playing;
                    if ui[viewport].is_animating() != animating {
                        ui[viewport].set_animating(animating);
                    }
                    sync_client_toolbar(ui, paint, &project);
                    update_paint_buttons(ui, paint);
                }
            }
        }
    }

    fn paint_project_prefs_key(&self) -> String {
        self.current_project_key
            .clone()
            .or_else(|| {
                self.open
                    .as_ref()
                    .map(|open| crate::settings::Settings::project_key(&open.path))
            })
            .unwrap_or_default()
    }

    fn refresh_paint_body(&mut self, ui: &mut Ui<Msg>) {
        let show = self.settings.paint_show_body;
        let strength = self.settings.paint_body_strength.clamp(10, 100);
        let skin = self.settings.paint_body_skin.max(0);
        let male = self.settings.paint_body_male;
        for document in &mut self.documents {
            if let Some(paint) = document.paint.as_mut() {
                paint.body_show = show;
                paint.body_strength = strength;
                paint.body_skin = skin;
                paint.body_male = male;
                paint.body_cache = None;
                update_paint_buttons(ui, paint);
                draw_checker_and_canvas(ui, paint);
            }
        }
    }

    fn persist_paint_client_prefs(&mut self, ui: &mut Ui<Msg>, doc: &DocKey) {
        let Some(paint) = paint_doc_ref(&self.documents, doc) else {
            return;
        };
        let prefs = crate::settings::PaintClientPrefs {
            place: paint.client_state.place.clone(),
            grid: Some(paint.client_state.grid),
            zoom: Some(paint.client_state.zoom),
        };
        let key = self.paint_project_prefs_key();
        if self.settings.paint_client_for(&key) != prefs {
            self.settings.set_paint_client(&key, prefs);
            self.save_settings(ui);
        }
    }

    /// Moves the sample place of an open Paint document (from the coordinate
    /// picker or an action) and refreshes its Client View.
    pub(crate) fn set_paint_client_place(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        place: crate::client_view::ClientPlace,
        recenter: bool,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        if let Some(paint) = paint_doc_mut(&mut self.documents, doc) {
            paint.client_state.place = Some(place);
            if recenter {
                paint.client_state.camera = None;
            }
            refresh_client_view(ui, paint, &project, &source);
            update_paint_buttons(ui, paint);
        } else if let Some(gfx) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.gfx.as_mut())
        {
            gfx.client_state.place = Some(place);
            if recenter {
                gfx.client_state.camera = None;
            }
            let thumbs = self.ref_ui.service();
            crate::gfx_doc::refresh_document(ui, gfx, &project, &source, thumbs);
        } else if let Some(drawing) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.client_drawing.as_mut())
        {
            drawing.client_state.place = Some(place);
            if recenter {
                drawing.client_state.camera = None;
            }
            self.refresh_client_drawing_doc(ui, doc);
        }
        self.persist_paint_client_prefs(ui, doc);
    }

    fn handle_client_view_action(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        action: ClientViewAction,
    ) {
        if action == ClientViewAction::PickPlace {
            self.open_client_place_picker(ui, doc.clone());
            return;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let (status_msg, save_prefs) = {
            let Some(paint) = paint_doc_mut(&mut self.documents, doc) else {
                return;
            };
            let mut status_msg = None;
            let mut save_prefs = false;
            let changed = match action {
                ClientViewAction::ZoomIn => {
                    let changed = paint.client_state.zoom_in(&project, None);
                    if changed {
                        status_msg = Some(format!("Client View zoom {}%", paint.client_state.zoom));
                        save_prefs = true;
                    }
                    changed
                }
                ClientViewAction::ZoomOut => {
                    let changed = paint.client_state.zoom_out(&project, None);
                    if changed {
                        status_msg = Some(format!("Client View zoom {}%", paint.client_state.zoom));
                        save_prefs = true;
                    }
                    changed
                }
                ClientViewAction::ResetZoom => {
                    let changed = paint.client_state.reset_zoom(&project);
                    if changed {
                        status_msg = Some("Client View zoom 100%".to_owned());
                        save_prefs = true;
                    }
                    changed
                }
                ClientViewAction::Fit => {
                    let outfit = source.project_outfit();
                    let changed = client_subject(paint, &project).is_some_and(|subject| {
                        paint.client_state.fit(&project, &source, &subject, &outfit)
                    });
                    if changed {
                        status_msg = Some(format!("Fit sample at {}%", paint.client_state.zoom));
                        save_prefs = true;
                    }
                    changed
                }
                ClientViewAction::Grid(checked) => {
                    if paint.client_state.grid != checked {
                        paint.client_state.grid = checked;
                        status_msg = Some(if checked {
                            "Grid shown".to_owned()
                        } else {
                            "Grid hidden".to_owned()
                        });
                        save_prefs = true;
                        true
                    } else {
                        false
                    }
                }
                ClientViewAction::Play(checked) => {
                    if paint.client_state.playing != checked {
                        paint.client_state.playing = checked;
                        if checked {
                            paint.client_state.clock = eostudio_render::Clock::default();
                        }
                        status_msg = Some(if checked {
                            "Animation playing".to_owned()
                        } else {
                            "Animation paused".to_owned()
                        });
                        true
                    } else {
                        false
                    }
                }
                ClientViewAction::Direction(direction) => {
                    paint.client_state.direction = direction;
                    paint.client_state.direction_override = Some(direction);
                    let name = match direction {
                        Direction::Down => "down",
                        Direction::Left => "left",
                        Direction::Up => "up",
                        Direction::Right => "right",
                    };
                    status_msg = Some(format!("Facing {name}"));
                    true
                }
                ClientViewAction::RandomPlace => {
                    if let Some(place) = paint.client_state.random_next_place(&project) {
                        let map_name = project
                            .map_schema()
                            .and_then(|schema| {
                                project.map_documents.get(&place.map).map(|map| {
                                    eostudio_core::map_model::map_display_name(
                                        &place.map, map, schema,
                                    )
                                })
                            })
                            .unwrap_or_default();
                        status_msg = Some(format!(
                            "Random place: ({}, {}) on {map_name}",
                            place.x, place.y
                        ));
                        save_prefs = true;
                        true
                    } else {
                        false
                    }
                }
                ClientViewAction::NextLayer => {
                    if let Some((_, label)) = paint.client_state.cycle_layer(&project, &paint.file)
                    {
                        status_msg = Some(format!("Map layer: {label}"));
                        true
                    } else {
                        false
                    }
                }
                ClientViewAction::PickPlace => false,
            };
            if changed {
                refresh_client_view(ui, paint, &project, &source);
                update_paint_buttons(ui, paint);
            }
            (status_msg, save_prefs)
        };
        if save_prefs {
            self.persist_paint_client_prefs(ui, doc);
        }
        if let Some(message) = status_msg {
            status::set_message(ui, self.status, message);
        }
    }

    /// Shows or hides the live Client View in every open Paint document and
    /// remembers the choice in the user's settings.
    pub(crate) fn set_client_view_visible(&mut self, ui: &mut Ui<Msg>, visible: bool) {
        if self.settings.paint_client_view != visible {
            self.settings.paint_client_view = visible;
            self.save_settings(ui);
        }
        let project = self.open.as_ref().map(|open| open.project.clone());
        let source = self.bitmaps.clone();
        for document in &mut self.documents {
            let Some(paint) = document.paint.as_mut() else {
                continue;
            };
            paint.client_view_visible = visible;
            let (width, height) = paint.view_size;
            if width > 0 && height > 0 {
                layout_paint_document(ui, paint, width, height);
            }
            update_paint_buttons(ui, paint);
            if let (Some(project), Some(source)) = (project.as_ref(), source.as_ref()) {
                refresh_client_view(ui, paint, project, source);
            }
        }
        self.refresh_commands(ui);
        status::set_message(
            ui,
            self.status,
            if visible {
                "Client View shown"
            } else {
                "Client View hidden"
            },
        );
    }
}
#[derive(Debug, Clone)]
struct FrameContext {
    resource: u32,
    slice: usize,
    rect: SheetRect,
    id: (u32, usize),
}

fn current_frame_context(doc: &GfxPaintDocument) -> Option<FrameContext> {
    doc.frames.get(doc.current_frame).map(|frame| FrameContext {
        resource: frame.resource,
        slice: frame.slice,
        rect: frame.rect,
        id: (frame.resource, frame.slice),
    })
}

fn layers_equal(a: &[PaintLayer], b: &[PaintLayer]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(left, right)| {
            left.name == right.name && left.visible == right.visible && left.image == right.image
        })
}

fn commit_current_layers(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    before_layers: Vec<PaintLayer>,
    verb: &str,
) -> bool {
    let (after_layers, ctx, file, key_paint) = {
        let Some(paint) = paint_doc_ref(&app.documents, key) else {
            return false;
        };
        let Some(ctx) = current_frame_context(paint) else {
            return false;
        };
        (paint.layers.clone(), ctx, paint.file.clone(), paint.key)
    };
    if layers_equal(&before_layers, &after_layers) {
        return false;
    }
    let Some(open) = app.open.as_ref() else {
        return false;
    };
    let project = open.project.clone();
    let root = open.path.to_string_lossy().into_owned();
    let before_png = match project.gfx_png_bytes(&NativeFs, &root, &file, ctx.resource) {
        Ok(png) => png,
        Err(error) => {
            app.show_gfx_error(
                ui,
                "Graphics Error",
                &format!("Could not read the frame bitmap: {error}"),
            );
            return false;
        }
    };
    let Some(format) = project.gfx_format(&file, ctx.resource).cloned() else {
        app.show_gfx_error(
            ui,
            "Graphics Error",
            "The frame bitmap has no stored format.",
        );
        return false;
    };
    let mut resource_image = match project.gfx_load_image(&NativeFs, &root, &file, ctx.resource) {
        Ok(image) => image,
        Err(error) => {
            app.show_gfx_error(
                ui,
                "Graphics Error",
                &format!("Could not read the frame bitmap: {error}"),
            );
            return false;
        }
    };
    let flat = flatten_layers(&after_layers, ctx.rect.width, ctx.rect.height, key_paint);
    if let Err(error) = gfx_sheet::paste_image(&mut resource_image, ctx.rect, &flat) {
        app.show_gfx_error(ui, "Graphics Error", &error);
        return false;
    }
    let after_png = match encode_png(&resource_image) {
        Ok(png) => png,
        Err(error) => {
            app.show_gfx_error(
                ui,
                "Graphics Error",
                &format!("Could not encode the frame bitmap: {error}"),
            );
            return false;
        }
    };
    let layers_before = match layers_snapshot(&before_layers, ctx.rect) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            app.show_gfx_error(ui, "Graphics Error", &error);
            return false;
        }
    };
    let layers_after = match layers_snapshot(&after_layers, ctx.rect) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            app.show_gfx_error(ui, "Graphics Error", &error);
            return false;
        }
    };
    let command = Command::SetGfxFrame {
        file: file.clone(),
        entry_id: {
            let Some(paint) = paint_doc_ref(&app.documents, key) else {
                return false;
            };
            paint.entry_id
        },
        resource: ctx.resource,
        slice: ctx.slice,
        bitmap_before: Some(GfxSnapshot {
            png: before_png,
            format: format.clone(),
        }),
        bitmap_after: Some(GfxSnapshot {
            png: after_png,
            format,
        }),
        layers_before,
        layers_after,
    };
    if let Some(paint) = paint_doc_mut(&mut app.documents, key) {
        paint.thumb_invalid.insert(ctx.id);
        paint.unsaved_frames.insert(ctx.id);
        invalidate_caches(paint);
    }
    match app.execute_command(ui, key, command, false) {
        Ok(()) => {
            status::set_message(ui, app.status, verb.to_owned());
            true
        }
        Err(error) => {
            if let Some(paint) = paint_doc_mut(&mut app.documents, key) {
                paint.layers = before_layers;
                paint.drag = None;
                paint.drag_before_layers = None;
                paint.drag_selection = None;
                invalidate_caches(paint);
                draw_checker_and_canvas(ui, paint);
                draw_layers_canvas(ui, paint);
            }
            app.show_gfx_error(ui, "Graphics Error", &error);
            false
        }
    }
}

fn set_tool_state(
    ui: &mut Ui<Msg>,
    app_status: Handle<bevel::StatusBar<Msg>>,
    doc: &mut GfxPaintDocument,
    tool: PaintTool,
) {
    doc.tool = tool;
    update_paint_labels(ui, doc);
    update_paint_buttons(ui, doc);
    status::set_message(ui, app_status, paint_status_line(doc));
}

fn unique_layer_name(layers: &[PaintLayer], base: &str) -> String {
    let mut candidate = base.to_owned();
    let mut number = 2;
    while layers.iter().any(|layer| layer.name == candidate) {
        candidate = format!("{base} {number}");
        number += 1;
    }
    candidate
}

fn new_layer_name(layers: &[PaintLayer]) -> String {
    let mut n = 1;
    loop {
        let candidate = format!("Layer {n}");
        if !layers.iter().any(|layer| layer.name == candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn transparent_layer(width: u32, height: u32, key: PaintKey) -> Rgba8Image {
    let pixel = key.erase_pixel();
    Rgba8Image {
        width,
        height,
        pixels: pixel.repeat((width as usize) * (height as usize)),
    }
}

impl App {
    fn handle_paint_action(&mut self, ui: &mut Ui<Msg>, key: &DocKey, action: PaintAction) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        match action {
            PaintAction::ZoomIn => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    zoom_step(paint, 1);
                    after_zoom_change(ui, paint, &project, &source);
                    let zoom = paint.zoom.saturating_mul(100);
                    status::set_message(ui, self.status, format!("Zoom {zoom}%"));
                }
            }
            PaintAction::ZoomOut => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    zoom_step(paint, -1);
                    after_zoom_change(ui, paint, &project, &source);
                    let zoom = paint.zoom.saturating_mul(100);
                    status::set_message(ui, self.status, format!("Zoom {zoom}%"));
                }
            }
            PaintAction::ZoomFit => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    let (width, height) = paint.canvas_size;
                    let fit = fit_zoom(paint, width, height).max(1);
                    if let Some(view) = paint.frame_view_mut() {
                        view.zoom = fit;
                        view.pan = Point::new(0, 0);
                        view.fitted = true;
                    }
                    paint.sync_zoom_field();
                    invalidate_caches(paint);
                    after_zoom_change(ui, paint, &project, &source);
                    status::set_message(ui, self.status, format!("Zoom {}%", fit * 100));
                }
            }
            PaintAction::ZoomActual => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    if let Some(view) = paint.frame_view_mut() {
                        view.zoom = 1;
                        view.pan = Point::new(0, 0);
                        view.fitted = true;
                    }
                    paint.sync_zoom_field();
                    invalidate_caches(paint);
                    after_zoom_change(ui, paint, &project, &source);
                    status::set_message(ui, self.status, "Zoom 100%");
                }
            }
            PaintAction::ClearLayer => {
                let before = {
                    let Some(paint) = paint_doc_ref(&self.documents, key) else {
                        return;
                    };
                    let Some(layer) = paint.layers.get(paint.selected) else {
                        return;
                    };
                    let _ = layer;
                    paint.layers.clone()
                };
                {
                    let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                        return;
                    };
                    let (width, height) = frame_dims(paint);
                    let clear = transparent_layer(width, height, paint.key);
                    if let Some(layer) = paint.layers.get_mut(paint.selected) {
                        layer.image = clear;
                    }
                    invalidate_caches(paint);
                    update_paint_draft(&source, paint);
                    draw_checker_and_canvas(ui, paint);
                    refresh_client_view(ui, paint, &project, &source);
                }
                let changed = commit_current_layers(self, ui, key, before, "Cleared layer");
                if !changed {
                    status::set_message(ui, self.status, "The layer is already clear");
                }
            }
            PaintAction::FlipHorizontal | PaintAction::FlipVertical => {
                let horizontal = action == PaintAction::FlipHorizontal;
                let before = {
                    let Some(paint) = paint_doc_ref(&self.documents, key) else {
                        return;
                    };
                    paint.layers.clone()
                };
                {
                    let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                        return;
                    };
                    for layer in &mut paint.layers {
                        if let Some(flipped) = gfx_layers::flip_image(&layer.image, horizontal) {
                            layer.image = flipped;
                        }
                    }
                    if let Some(view) = paint.frame_view_mut() {
                        view.selection = None;
                    }
                    paint.drag_selection = None;
                    invalidate_caches(paint);
                    update_paint_draft(&source, paint);
                    draw_checker_and_canvas(ui, paint);
                    draw_layers_canvas(ui, paint);
                    refresh_client_view(ui, paint, &project, &source);
                }
                commit_current_layers(
                    self,
                    ui,
                    key,
                    before,
                    if horizontal {
                        "Flipped frame horizontally"
                    } else {
                        "Flipped frame vertically"
                    },
                );
            }
            PaintAction::SelectAll => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    let (width, height) = frame_dims(paint);
                    if width > 0 && height > 0 {
                        if let Some(view) = paint.frame_view_mut() {
                            view.selection = Some(SheetRect::new(0, 0, width, height));
                        }
                        draw_checker_and_canvas(ui, paint);
                        status::set_message(ui, self.status, "Selected the whole frame");
                    }
                }
            }
            PaintAction::ClearSelection => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    if let Some(view) = paint.frame_view_mut() {
                        view.selection = None;
                    }
                    paint.drag_selection = None;
                    draw_checker_and_canvas(ui, paint);
                    status::set_message(ui, self.status, "Selection cleared");
                }
            }
            PaintAction::DeleteSelection => {
                self.paint_delete_selection(ui, key);
            }
            PaintAction::CopySelection => {
                self.paint_copy_selection(ui, key, false);
            }
            PaintAction::CutSelection => {
                self.paint_copy_selection(ui, key, true);
            }
            PaintAction::Paste => {
                self.paint_paste_clipboard(ui, key);
            }
            PaintAction::PreviousFrame | PaintAction::NextFrame => {
                let delta = if action == PaintAction::NextFrame {
                    1
                } else {
                    -1
                };
                self.paint_switch_relative(ui, key, delta);
            }
        }
    }

    fn handle_paint_key(&mut self, ui: &mut Ui<Msg>, key: &DocKey, event: &bevel::KeyEvent) {
        if event.key == bevel::Key::Space {
            if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                paint.space_down = event.pressed;
            }
            return;
        }
        if !event.pressed {
            return;
        }
        let modifiers = event.modifiers;
        match event.key {
            bevel::Key::Escape => {
                let mut restored = false;
                let mut cleared = false;
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    if paint.drag.take().is_some() {
                        if let Some(before) = paint.drag_before_layers.take() {
                            paint.layers = before;
                            restored = true;
                        }
                        paint.drag_selection = None;
                        paint.space_down = false;
                        invalidate_caches(paint);
                        if let Some(source) = self.bitmaps.as_ref() {
                            clear_paint_draft(source, paint);
                        }
                        draw_checker_and_canvas(ui, paint);
                        draw_layers_canvas(ui, paint);
                    } else if let Some(view) = paint.frame_view_mut()
                        && view.selection.take().is_some()
                    {
                        cleared = true;
                        paint.drag_selection = None;
                        draw_checker_and_canvas(ui, paint);
                    }
                }
                if restored {
                    status::set_message(ui, self.status, "Canceled");
                } else if cleared {
                    status::set_message(ui, self.status, "Selection cleared");
                }
            }
            bevel::Key::Delete => {
                self.handle_paint_action(ui, key, PaintAction::DeleteSelection);
            }
            bevel::Key::PageUp => {
                self.handle_paint_action(ui, key, PaintAction::PreviousFrame);
            }
            bevel::Key::PageDown => {
                self.handle_paint_action(ui, key, PaintAction::NextFrame);
            }
            bevel::Key::Char(ch) if modifiers.ctrl && ch.eq_ignore_ascii_case(&'a') => {
                self.handle_paint_action(ui, key, PaintAction::SelectAll);
            }
            bevel::Key::Char(ch) if !modifiers.ctrl && !modifiers.alt && !modifiers.logo => {
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(source) = self.bitmaps.clone() else {
                    return;
                };
                if let Some(tool) = PaintTool::from_shortcut(ch, modifiers.shift) {
                    if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                        set_tool_state(ui, self.status, paint, tool);
                    }
                    return;
                }
                let mut changed_zoom = false;
                let mut message: Option<String> = None;
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    match ch {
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
                        '0' => {
                            let (width, height) = paint.canvas_size;
                            let fit = fit_zoom(paint, width, height).max(1);
                            if let Some(view) = paint.frame_view_mut() {
                                view.zoom = fit;
                                view.pan = Point::new(0, 0);
                                view.fitted = true;
                            }
                            paint.sync_zoom_field();
                            invalidate_caches(paint);
                            changed_zoom = true;
                            message = Some(format!("Zoom {}%", fit * 100));
                        }
                        _ => {}
                    }
                    if changed_zoom {
                        after_zoom_change(ui, paint, &project, &source);
                    } else {
                        update_paint_labels(ui, paint);
                    }
                }
                if let Some(message) = message {
                    status::set_message(ui, self.status, message);
                }
            }
            _ => {}
        }
    }

    fn handle_paint_frame_key(&mut self, ui: &mut Ui<Msg>, key: &DocKey, event: &bevel::KeyEvent) {
        if !event.pressed {
            return;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
            return;
        };
        let len = paint.frames.len();
        if len == 0 {
            return;
        }
        let current = paint.current_frame;
        let target = match event.key {
            bevel::Key::Left | bevel::Key::Right | bevel::Key::Up | bevel::Key::Down => {
                frame_neighbour(paint, current, event.key)
            }
            bevel::Key::Home => Some(0),
            bevel::Key::End => Some(len - 1),
            bevel::Key::PageUp => current.checked_sub(1),
            bevel::Key::PageDown => (current + 1 < len).then_some(current + 1),
            bevel::Key::Enter | bevel::Key::Space => Some(current),
            _ => None,
        };
        if let Some(index) = target {
            if index != current {
                switch_frame(ui, paint, &project, &source, index);
            } else {
                refresh_paint_ui(ui, paint, &project, &source);
            }
            scroll_to_current_frame(ui, paint);
            update_paint_status(ui, self.status, paint);
        }
    }

    fn handle_paint_frame_mouse(&mut self, ui: &mut Ui<Msg>, key: &DocKey, event: MouseEvent) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        match event.kind {
            MouseKind::Down(MouseButton::Left) => {
                let target = paint_doc_ref(&self.documents, key)
                    .and_then(|paint| frame_hit_test(paint, event.position));
                if let Some(index) = target
                    && let Some(paint) = paint_doc_mut(&mut self.documents, key)
                {
                    switch_frame(ui, paint, &project, &source, index);
                    scroll_to_current_frame(ui, paint);
                    let line = paint_status_line(paint);
                    status::set_message(ui, self.status, line);
                }
            }
            MouseKind::Move => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    let hovered = frame_hit_test(paint, event.position);
                    if paint.frame_hovered != hovered {
                        paint.frame_hovered = hovered;
                        draw_frame_grid(ui, paint);
                    }
                    if let Some(index) = hovered
                        && let Some(caption) = paint.frame_caption(index)
                    {
                        status::set_message(ui, self.status, format!("Frame {caption}"));
                    }
                }
            }
            MouseKind::Leave => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, key)
                    && paint.frame_hovered.take().is_some()
                {
                    draw_frame_grid(ui, paint);
                }
            }
            _ => {}
        }
    }

    fn paint_switch_relative(&mut self, ui: &mut Ui<Msg>, key: &DocKey, delta: i32) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
            let len = paint.frames.len();
            if len <= 1 {
                status::set_message(ui, self.status, "This graphic has one frame");
                return;
            }
            let current = paint.current_frame as i32;
            let target = (current + delta).clamp(0, len as i32 - 1) as usize;
            if target == paint.current_frame {
                status::set_message(
                    ui,
                    self.status,
                    if delta < 0 {
                        "Already at the first frame"
                    } else {
                        "Already at the last frame"
                    },
                );
                return;
            }
            switch_frame(ui, paint, &project, &source, target);
            scroll_to_current_frame(ui, paint);
            let line = paint_status_line(paint);
            status::set_message(ui, self.status, line);
        }
    }

    fn handle_paint_layer_mouse(&mut self, ui: &mut Ui<Msg>, key: &DocKey, event: MouseEvent) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        match event.kind {
            MouseKind::Down(MouseButton::Left) => {
                let mut toggle = None;
                let mut open_rename = false;
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    let len = paint.layers.len();
                    if len == 0 {
                        return;
                    }
                    let row = event.position.y.div_euclid(LAYER_ROW);
                    if row < 0 || row as usize >= len {
                        return;
                    }
                    let actual = len - 1 - row as usize;
                    if event.position.x < EYE_WIDTH {
                        toggle = Some(actual);
                    } else {
                        if paint.selected != actual {
                            paint.selected = actual;
                            if let Some(view) = paint.frame_view_mut() {
                                view.active_layer = actual;
                            }
                            draw_layers_canvas(ui, paint);
                            update_paint_buttons(ui, paint);
                            scroll_to_current_layer(ui, paint);
                        }
                        paint.layer_drag = Some(LayerDrag {
                            from: actual,
                            start_y: event.position.y,
                            moved: false,
                        });
                        paint.layer_drop = None;
                        if event.clicks >= 2 {
                            open_rename = true;
                        }
                    }
                }
                if let Some(index) = toggle {
                    self.paint_toggle_layer(ui, key, index);
                } else if open_rename {
                    self.open_paint_rename_dialog(ui, key);
                }
            }
            MouseKind::Move => {
                let mut redraw = false;
                if let Some(paint) = paint_doc_mut(&mut self.documents, key)
                    && let Some(drag) = paint.layer_drag.as_mut()
                {
                    if !drag.moved && (event.position.y - drag.start_y).abs() > 4 {
                        drag.moved = true;
                    }
                    if drag.moved {
                        let len = paint.layers.len().max(1);
                        let row = event
                            .position
                            .y
                            .div_euclid(LAYER_ROW)
                            .clamp(0, len as i32 - 1) as usize;
                        let target = len - 1 - row;
                        let new_drop = (target != drag.from).then_some(target);
                        if paint.layer_drop != new_drop {
                            paint.layer_drop = new_drop;
                            redraw = true;
                        }
                    }
                }
                if redraw && let Some(paint) = paint_doc_ref(&self.documents, key) {
                    let _ = paint;
                }
                let _ = project;
                let _ = source;
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    draw_layers_canvas(ui, paint);
                }
            }
            MouseKind::Up(MouseButton::Left) => {
                let move_layers = {
                    let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                        return;
                    };
                    let target = paint.layer_drop.take();
                    let drag = paint.layer_drag.take();
                    paint.layer_drop = None;
                    drag.and_then(|drag| {
                        if drag.moved {
                            target.map(|to| (drag.from, to))
                        } else {
                            None
                        }
                    })
                };
                if let Some((from, to)) = move_layers {
                    self.paint_move_layer_to(ui, key, from, to);
                } else if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    draw_layers_canvas(ui, paint);
                }
            }
            _ => {}
        }
    }

    fn handle_paint_layer_key(&mut self, ui: &mut Ui<Msg>, key: &DocKey, event: &bevel::KeyEvent) {
        if !event.pressed {
            return;
        }
        let modifiers = event.modifiers;
        if modifiers.ctrl || modifiers.alt || modifiers.logo {
            return;
        }
        if let bevel::Key::Char(ch) = event.key
            && let Some(tool) = PaintTool::from_shortcut(ch, modifiers.shift)
        {
            if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                set_tool_state(ui, self.status, paint, tool);
            }
            return;
        }
        match event.key {
            bevel::Key::Up | bevel::Key::Down | bevel::Key::Home | bevel::Key::End => {
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    let len = paint.layers.len();
                    if len == 0 {
                        return;
                    }
                    let target = match event.key {
                        bevel::Key::Up => (paint.selected + 1).min(len - 1),
                        bevel::Key::Down => paint.selected.saturating_sub(1),
                        bevel::Key::Home => len - 1,
                        bevel::Key::End => 0,
                        _ => paint.selected,
                    };
                    if target != paint.selected {
                        paint.selected = target;
                        if let Some(view) = paint.frame_view_mut() {
                            view.active_layer = target;
                        }
                        draw_layers_canvas(ui, paint);
                        update_paint_buttons(ui, paint);
                        scroll_to_current_layer(ui, paint);
                        let line = paint_status_line(paint);
                        status::set_message(ui, self.status, line);
                    }
                }
            }
            bevel::Key::Space | bevel::Key::Enter => {
                let index = paint_doc_ref(&self.documents, key).map(|paint| paint.selected);
                if let Some(index) = index {
                    self.paint_toggle_layer(ui, key, index);
                }
            }
            bevel::Key::F(2) => {
                self.open_paint_rename_dialog(ui, key);
            }
            bevel::Key::Delete => {
                self.handle_paint_layer_action(ui, key, PaintLayerAction::Delete);
            }
            _ => {}
        }
    }

    fn handle_paint_layer_action(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        action: PaintLayerAction,
    ) {
        if action == PaintLayerAction::Rename {
            self.open_paint_rename_dialog(ui, key);
            return;
        }
        self.paint_apply_layer_action(ui, key, action);
    }

    fn paint_toggle_layer(&mut self, ui: &mut Ui<Msg>, key: &DocKey, index: usize) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let before = {
            let Some(paint) = paint_doc_ref(&self.documents, key) else {
                return;
            };
            if index >= paint.layers.len() {
                return;
            }
            paint.layers.clone()
        };
        let verb = {
            let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                return;
            };
            paint.layers[index].visible = !paint.layers[index].visible;
            let verb = if paint.layers[index].visible {
                "Showed layer"
            } else {
                "Hid layer"
            };
            invalidate_caches(paint);
            update_paint_draft(&source, paint);
            draw_checker_and_canvas(ui, paint);
            draw_layers_canvas(ui, paint);
            refresh_client_view(ui, paint, &project, &source);
            verb
        };
        commit_current_layers(self, ui, key, before, verb);
    }

    fn paint_rename_layer(&mut self, ui: &mut Ui<Msg>, key: &DocKey, name: String) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let before = {
            let Some(paint) = paint_doc_ref(&self.documents, key) else {
                return;
            };
            paint.layers.clone()
        };
        {
            let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                return;
            };
            let Some(layer) = paint.layers.get_mut(paint.selected) else {
                return;
            };
            layer.name = name;
            draw_layers_canvas(ui, paint);
        }
        commit_current_layers(self, ui, key, before, "Renamed layer");
        let _ = (project, source);
    }

    fn paint_move_layer_to(&mut self, ui: &mut Ui<Msg>, key: &DocKey, from: usize, to: usize) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let before = {
            let Some(paint) = paint_doc_ref(&self.documents, key) else {
                return;
            };
            if from >= paint.layers.len() || to >= paint.layers.len() || from == to {
                return;
            }
            paint.layers.clone()
        };
        {
            let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                return;
            };
            if from >= paint.layers.len() || to >= paint.layers.len() {
                return;
            }
            let layer = paint.layers.remove(from);
            paint.layers.insert(to, layer);
            paint.selected = to;
            if let Some(view) = paint.frame_view_mut() {
                view.active_layer = to;
            }
            paint.layer_drop = None;
            invalidate_caches(paint);
            update_paint_draft(&source, paint);
            draw_checker_and_canvas(ui, paint);
            draw_layers_canvas(ui, paint);
            refresh_client_view(ui, paint, &project, &source);
        }
        commit_current_layers(self, ui, key, before, "Reordered layers");
    }

    fn paint_apply_layer_action(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        action: PaintLayerAction,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let Some(before) = paint_doc_ref(&self.documents, key).map(|paint| paint.layers.clone())
        else {
            return;
        };
        let mut verb = "";
        let mut message: Option<String> = None;
        {
            let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                return;
            };
            let len = paint.layers.len();
            if len == 0 {
                return;
            }
            let selected = paint.selected.min(len - 1);
            match action {
                PaintLayerAction::Add => {
                    let new_image = transparent_layer(
                        paint.layers[0].image.width,
                        paint.layers[0].image.height,
                        paint.key,
                    );
                    let name = new_layer_name(&paint.layers);
                    let insert = (selected + 1).min(len);
                    paint.layers.insert(
                        insert,
                        PaintLayer {
                            name,
                            visible: true,
                            image: new_image,
                        },
                    );
                    paint.selected = insert;
                    verb = "Added layer";
                }
                PaintLayerAction::Delete => {
                    if len <= 1 {
                        message = Some("A frame needs at least one layer".to_owned());
                    } else {
                        paint.layers.remove(selected);
                        paint.selected = selected.min(paint.layers.len() - 1);
                        verb = "Deleted layer";
                    }
                }
                PaintLayerAction::Duplicate => {
                    let copy = paint.layers[selected].clone();
                    let name = unique_layer_name(&paint.layers, &format!("{} copy", copy.name));
                    let insert = (selected + 1).min(len);
                    paint.layers.insert(
                        insert,
                        PaintLayer {
                            name,
                            visible: copy.visible,
                            image: copy.image,
                        },
                    );
                    paint.selected = insert;
                    verb = "Duplicated layer";
                }
                PaintLayerAction::Rename => {}
                PaintLayerAction::MoveUp => {
                    if selected + 1 >= len {
                        message = Some("The layer is already at the top".to_owned());
                    } else {
                        paint.layers.swap(selected, selected + 1);
                        paint.selected = selected + 1;
                        verb = "Moved layer up";
                    }
                }
                PaintLayerAction::MoveDown => {
                    if selected == 0 {
                        message = Some("The layer is already at the bottom".to_owned());
                    } else {
                        paint.layers.swap(selected, selected - 1);
                        paint.selected = selected - 1;
                        verb = "Moved layer down";
                    }
                }
                PaintLayerAction::MergeDown => {
                    if selected == 0 {
                        message = Some("The bottom layer cannot merge down".to_owned());
                    } else {
                        let above = paint.layers[selected].clone();
                        let below = paint.layers.get(selected - 1).cloned();
                        if let Some(mut below) = below {
                            let key_paint = paint.key;
                            for y in 0..below.image.height {
                                for x in 0..below.image.width {
                                    let Some(pixel) = pixel_at(&above.image, x as i32, y as i32)
                                    else {
                                        continue;
                                    };
                                    if key_paint.is_transparent(pixel) {
                                        continue;
                                    }
                                    let at = ((y as usize * below.image.width as usize)
                                        + x as usize)
                                        * 4;
                                    if let Some(slot) = below.image.pixels.get_mut(at..at + 4) {
                                        slot.copy_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
                                    }
                                }
                            }
                            below.visible = below.visible || above.visible;
                            paint.layers[selected - 1] = below;
                            paint.layers.remove(selected);
                            paint.selected = selected - 1;
                            verb = "Merged layer down";
                        }
                    }
                }
            }
            if !verb.is_empty() {
                let new_selected = paint.selected;
                if let Some(view) = paint.frame_view_mut() {
                    view.active_layer = new_selected;
                }
                invalidate_caches(paint);
                update_paint_draft(&source, paint);
                draw_checker_and_canvas(ui, paint);
                draw_layers_canvas(ui, paint);
                refresh_client_view(ui, paint, &project, &source);
                scroll_to_current_layer(ui, paint);
            }
        }
        if let Some(message) = message {
            status::set_message(ui, self.status, message);
            return;
        }
        if verb.is_empty() {
            return;
        }
        commit_current_layers(self, ui, key, before, verb);
    }

    fn paint_delete_selection(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let (before, selection) = {
            let Some(paint) = paint_doc_ref(&self.documents, key) else {
                return;
            };
            let Some(selection) = paint.selection() else {
                status::set_message(ui, self.status, "Select an area first");
                return;
            };
            (paint.layers.clone(), selection)
        };
        {
            let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                return;
            };
            if let Some(layer) = paint.layers.get_mut(paint.selected) {
                gfx_paint::clear_rect(
                    &mut layer.image,
                    selection.x as i32,
                    selection.y as i32,
                    selection.width,
                    selection.height,
                    paint.key,
                );
            }
            invalidate_caches(paint);
            update_paint_draft(&source, paint);
            draw_checker_and_canvas(ui, paint);
            refresh_client_view(ui, paint, &project, &source);
        }
        commit_current_layers(self, ui, key, before, "Deleted selection");
    }

    fn paint_copy_selection(&mut self, ui: &mut Ui<Msg>, key: &DocKey, cut: bool) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let (before, selection, key_paint, copied, layer_index) = {
            let Some(paint) = paint_doc_ref(&self.documents, key) else {
                return;
            };
            let Some(layer) = paint.layers.get(paint.selected) else {
                return;
            };
            let (width, height) = frame_dims(paint);
            let current_selection = paint.selection();
            if cut && current_selection.is_none() {
                status::set_message(ui, self.status, "Select an area first");
                return;
            }
            let selection =
                current_selection.unwrap_or_else(|| SheetRect::new(0, 0, width, height));
            let Some(image) = gfx_paint::copy_rect(
                &layer.image,
                selection.x as i32,
                selection.y as i32,
                selection.width,
                selection.height,
                paint.key,
            ) else {
                status::set_message(ui, self.status, "Nothing to copy");
                return;
            };
            (
                paint.layers.clone(),
                selection,
                paint.key,
                image,
                paint.selected,
            )
        };
        if let Ok(image) = Image::from_rgba(copied.width, copied.height, copied.pixels.clone()) {
            ui.set_clipboard_image(image);
        }
        self.paint_clipboard = Some(PaintClipboard { image: copied });
        if !cut {
            status::set_message(ui, self.status, "Copied selection");
            return;
        }
        {
            let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                return;
            };
            if let Some(layer) = paint.layers.get_mut(layer_index) {
                gfx_paint::clear_rect(
                    &mut layer.image,
                    selection.x as i32,
                    selection.y as i32,
                    selection.width,
                    selection.height,
                    key_paint,
                );
            }
            invalidate_caches(paint);
            update_paint_draft(&source, paint);
            draw_checker_and_canvas(ui, paint);
            refresh_client_view(ui, paint, &project, &source);
        }
        let verb = "Cut selection";
        if !commit_current_layers(self, ui, key, before, verb) {
            status::set_message(ui, self.status, "Copied selection");
        }
    }

    fn paint_paste_clipboard(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        let clipboard = ui
            .clipboard_image()
            .map(|image| PaintClipboard {
                image: Rgba8Image {
                    width: image.width(),
                    height: image.height(),
                    pixels: image.rgba().to_vec(),
                },
            })
            .or_else(|| self.paint_clipboard.clone());
        let Some(clipboard) = clipboard else {
            status::set_message(ui, self.status, "Nothing to paste");
            return;
        };
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let (before, selected, x, y, width, height) = {
            let Some(paint) = paint_doc_ref(&self.documents, key) else {
                return;
            };
            if paint.layers.get(paint.selected).is_none() {
                return;
            }
            let (fw, fh) = frame_dims(paint);
            let selection = paint.selection();
            let (x, y) = selection
                .map(|sel| (sel.x as i32, sel.y as i32))
                .unwrap_or((0, 0));
            (paint.layers.clone(), paint.selected, x, y, fw, fh)
        };
        let pasted = {
            let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                return;
            };
            let key_paint = paint.key;
            let mut changed = false;
            if let Some(layer) = paint.layers.get_mut(selected) {
                changed =
                    gfx_paint::paste_clip(&mut layer.image, x, y, &clipboard.image, key_paint);
            }
            if changed {
                let left = x.clamp(0, width as i32 - 1) as u32;
                let top = y.clamp(0, height as i32 - 1) as u32;
                let right =
                    (x + clipboard.image.width as i32).clamp(left as i32 + 1, width as i32) as u32;
                let bottom =
                    (y + clipboard.image.height as i32).clamp(top as i32 + 1, height as i32) as u32;
                if let Some(view) = paint.frame_view_mut() {
                    view.selection = Some(SheetRect::new(left, top, right - left, bottom - top));
                }
                invalidate_caches(paint);
                update_paint_draft(&source, paint);
                draw_checker_and_canvas(ui, paint);
                refresh_client_view(ui, paint, &project, &source);
            }
            changed
        };
        let _ = project;
        if !pasted {
            status::set_message(ui, self.status, "Pasted pixels are outside the frame");
            return;
        }
        commit_current_layers(self, ui, key, before, "Pasted selection");
    }

    fn handle_paint_mouse(&mut self, ui: &mut Ui<Msg>, key: &DocKey, event: MouseEvent) {
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let mut commit_before: Option<Vec<PaintLayer>> = None;
        let mut commit_verb: &'static str = "Painted";
        {
            let Some(paint) = paint_doc_mut(&mut self.documents, key) else {
                return;
            };
            match event.kind {
                MouseKind::Enter | MouseKind::Move => {
                    let (ix, iy) = image_point_at(paint, event.position);
                    let new_hover = inside_image(paint, ix, iy).then_some((ix, iy));
                    let hover_changed = paint.hover != new_hover;
                    paint.hover = new_hover;
                    let mut live = false;
                    let mut panning = false;
                    if let Some(mut drag) = paint.drag.take() {
                        match &mut drag {
                            PaintDrag::Stroke {
                                layer,
                                last,
                                size,
                                ink,
                            } => {
                                if let Some(state) = paint.layers.get_mut(*layer) {
                                    gfx_paint::stroke(
                                        &mut state.image,
                                        *last,
                                        (ix, iy),
                                        *size,
                                        *ink,
                                        paint.key,
                                    );
                                }
                                *last = (ix, iy);
                                live = true;
                                commit_verb = if *ink == PaintInk::Erase {
                                    "Erased"
                                } else {
                                    "Painted"
                                };
                            }
                            PaintDrag::Shape {
                                layer,
                                before,
                                start,
                                end,
                                kind,
                                size,
                                ink,
                            } => {
                                *end = (ix, iy);
                                if let Some(state) = paint.layers.get_mut(*layer) {
                                    state.image = before.clone();
                                    draw_shape(
                                        &mut state.image,
                                        *start,
                                        *end,
                                        *kind,
                                        *size,
                                        *ink,
                                        paint.key,
                                    );
                                }
                                live = true;
                                commit_verb = match *kind {
                                    ShapeKind::Line => "Drew line",
                                    ShapeKind::Rectangle | ShapeKind::RectangleFilled => {
                                        "Drew rectangle"
                                    }
                                };
                            }
                            PaintDrag::Select { start, end } => {
                                *end = (ix, iy);
                                paint.drag_selection = selection_from_points(paint, *start, *end);
                            }
                            PaintDrag::MoveSelection {
                                layer,
                                base,
                                floating,
                                selection,
                                grab,
                                offset,
                            } => {
                                let (w, h) = frame_dims(paint);
                                let raw = (ix - grab.0, iy - grab.1);
                                let min_dx = -(selection.x as i32);
                                let max_dx = w as i32 - selection.x as i32 - selection.width as i32;
                                let min_dy = -(selection.y as i32);
                                let max_dy =
                                    h as i32 - selection.y as i32 - selection.height as i32;
                                let clamped = (
                                    raw.0.clamp(min_dx, max_dx.max(min_dx)),
                                    raw.1.clamp(min_dy, max_dy.max(min_dy)),
                                );
                                *offset = clamped;
                                if let Some(state) = paint.layers.get_mut(*layer) {
                                    state.image = base.clone();
                                    gfx_paint::paste_clip(
                                        &mut state.image,
                                        selection.x as i32 + clamped.0,
                                        selection.y as i32 + clamped.1,
                                        floating,
                                        paint.key,
                                    );
                                }
                                paint.drag_selection = Some(SheetRect::new(
                                    (selection.x as i32 + clamped.0).max(0) as u32,
                                    (selection.y as i32 + clamped.1).max(0) as u32,
                                    selection.width,
                                    selection.height,
                                ));
                                live = true;
                                commit_verb = "Moved selection";
                            }
                            PaintDrag::Pan {
                                start_pan,
                                start_local,
                            } => {
                                let new_pan = Point::new(
                                    start_pan.x + event.position.x - start_local.x,
                                    start_pan.y + event.position.y - start_local.y,
                                );
                                if let Some(view) = paint.frame_view_mut() {
                                    view.pan = new_pan;
                                }
                                panning = true;
                            }
                        }
                        paint.drag = Some(drag);
                    }
                    if live {
                        paint.display_cache = None;
                        update_paint_draft(&source, paint);
                        draw_checker_and_canvas(ui, paint);
                        refresh_client_view(ui, paint, &project, &source);
                    } else if panning {
                        draw_checker_and_canvas(ui, paint);
                    }
                    if hover_changed {
                        draw_checker_and_canvas(ui, paint);
                        update_paint_status(ui, self.status, paint);
                    }
                }
                MouseKind::Leave => {
                    let changed = paint.hover.take().is_some();
                    if changed {
                        draw_checker_and_canvas(ui, paint);
                        update_paint_status(ui, self.status, paint);
                    }
                }
                MouseKind::Down(MouseButton::Middle) => {
                    if let Some(view) = paint.frame_view() {
                        paint.drag = Some(PaintDrag::Pan {
                            start_pan: view.pan,
                            start_local: event.position,
                        });
                    }
                }
                MouseKind::Down(MouseButton::Right) => {
                    let tool = paint.tool;
                    if !matches!(tool, PaintTool::Select | PaintTool::Move) {
                        let (ix, iy) = image_point_at(paint, event.position);
                        if inside_image(paint, ix, iy)
                            && let Some(layer) = paint.layers.get(paint.selected)
                            && let Some(pixel) = pixel_at(&layer.image, ix, iy)
                        {
                            if paint.key.is_transparent(pixel) {
                                status::set_message(ui, self.status, "Picked transparent pixel");
                            } else {
                                set_colour(ui, paint, [pixel[0], pixel[1], pixel[2]], true);
                                status::set_message(
                                    ui,
                                    self.status,
                                    format!(
                                        "Picked #{:02x}{:02x}{:02x}",
                                        pixel[0], pixel[1], pixel[2]
                                    ),
                                );
                            }
                        }
                    }
                }
                MouseKind::Down(MouseButton::Left) => {
                    if paint.space_down {
                        if let Some(view) = paint.frame_view() {
                            paint.drag = Some(PaintDrag::Pan {
                                start_pan: view.pan,
                                start_local: event.position,
                            });
                        }
                    } else {
                        let tool = paint.tool;
                        let (ix, iy) = image_point_at(paint, event.position);
                        let inside = inside_image(paint, ix, iy);
                        paint.hover = inside.then_some((ix, iy));
                        match tool {
                            PaintTool::Select if inside => {
                                paint.drag = Some(PaintDrag::Select {
                                    start: (ix, iy),
                                    end: (ix, iy),
                                });
                                paint.drag_selection =
                                    Some(SheetRect::new(ix as u32, iy as u32, 1, 1));
                                draw_checker_and_canvas(ui, paint);
                            }
                            PaintTool::Select => {
                                if let Some(view) = paint.frame_view_mut() {
                                    view.selection = None;
                                }
                                paint.drag_selection = None;
                                draw_checker_and_canvas(ui, paint);
                            }
                            PaintTool::Move => {
                                let selection = paint.selection();
                                let Some(selection) = selection else {
                                    status::set_message(ui, self.status, "Select an area first");
                                    return;
                                };
                                if !point_in_rect((ix, iy), selection) {
                                    status::set_message(
                                        ui,
                                        self.status,
                                        "Click inside the selection to move it",
                                    );
                                    return;
                                }
                                let Some(layer_index) =
                                    paint.layers.get(paint.selected).map(|_| paint.selected)
                                else {
                                    return;
                                };
                                let before_layers = paint.layers.clone();
                                let before_image = paint.layers[layer_index].image.clone();
                                let floating = gfx_paint::copy_rect(
                                    &before_image,
                                    selection.x as i32,
                                    selection.y as i32,
                                    selection.width,
                                    selection.height,
                                    paint.key,
                                );
                                let Some(floating) = floating else {
                                    return;
                                };
                                let mut base = before_image.clone();
                                gfx_paint::clear_rect(
                                    &mut base,
                                    selection.x as i32,
                                    selection.y as i32,
                                    selection.width,
                                    selection.height,
                                    paint.key,
                                );
                                let mut image = base.clone();
                                gfx_paint::paste_clip(
                                    &mut image,
                                    selection.x as i32,
                                    selection.y as i32,
                                    &floating,
                                    paint.key,
                                );
                                paint.layers[layer_index].image = image;
                                paint.drag_before_layers = Some(before_layers);
                                paint.drag = Some(PaintDrag::MoveSelection {
                                    layer: layer_index,
                                    base,
                                    floating,
                                    selection,
                                    grab: (ix, iy),
                                    offset: (0, 0),
                                });
                                paint.drag_selection = Some(selection);
                            }
                            PaintTool::Pencil | PaintTool::Brush | PaintTool::Eraser => {
                                if !inside {
                                    return;
                                }
                                let size = paint.brush_size.max(1);
                                let ink = if tool == PaintTool::Eraser {
                                    PaintInk::Erase
                                } else {
                                    PaintInk::Color(paint.color)
                                };
                                let layer_index = paint.selected;
                                let shift_from = event
                                    .modifiers
                                    .shift
                                    .then(|| paint.frame_view().and_then(|v| v.last_point))
                                    .flatten();
                                if let Some(last) = shift_from {
                                    let before_layers = paint.layers.clone();
                                    let key_paint = paint.key;
                                    if let Some(state) = paint.layers.get_mut(layer_index) {
                                        gfx_paint::stroke(
                                            &mut state.image,
                                            last,
                                            (ix, iy),
                                            size,
                                            ink,
                                            key_paint,
                                        );
                                    }
                                    commit_before = Some(before_layers);
                                    commit_verb = "Drew line";
                                    if let Some(view) = paint.frame_view_mut() {
                                        view.last_point = Some((ix, iy));
                                    }
                                    invalidate_caches(paint);
                                    update_paint_draft(&source, paint);
                                    draw_checker_and_canvas(ui, paint);
                                    refresh_client_view(ui, paint, &project, &source);
                                } else {
                                    let before_layers = paint.layers.clone();
                                    if let Some(state) = paint.layers.get_mut(layer_index) {
                                        gfx_paint::stamp(
                                            &mut state.image,
                                            ix,
                                            iy,
                                            size,
                                            ink,
                                            paint.key,
                                        );
                                        paint.drag_before_layers = Some(before_layers);
                                        paint.drag = Some(PaintDrag::Stroke {
                                            layer: layer_index,
                                            last: (ix, iy),
                                            size,
                                            ink,
                                        });
                                        if let Some(view) = paint.frame_view_mut() {
                                            view.last_point = Some((ix, iy));
                                        }
                                        commit_verb = if ink == PaintInk::Erase {
                                            "Erased"
                                        } else {
                                            "Painted"
                                        };
                                        paint.display_cache = None;
                                        update_paint_draft(&source, paint);
                                        draw_checker_and_canvas(ui, paint);
                                        refresh_client_view(ui, paint, &project, &source);
                                        update_paint_status(ui, self.status, paint);
                                    }
                                }
                            }
                            PaintTool::Fill if inside => {
                                let before_layers = paint.layers.clone();
                                let layer_index = paint.selected;
                                let key_paint = paint.key;
                                let color = paint.color;
                                let changed =
                                    paint.layers.get_mut(layer_index).is_some_and(|state| {
                                        gfx_paint::flood_fill(
                                            &mut state.image,
                                            ix,
                                            iy,
                                            PaintInk::Color(color),
                                            key_paint,
                                        )
                                    });
                                if changed {
                                    paint.drag_before_layers = Some(before_layers);
                                    commit_before = paint.drag_before_layers.take();
                                    commit_verb = "Filled area";
                                    if let Some(view) = paint.frame_view_mut() {
                                        view.last_point = Some((ix, iy));
                                    }
                                    invalidate_caches(paint);
                                    update_paint_draft(&source, paint);
                                    draw_checker_and_canvas(ui, paint);
                                    refresh_client_view(ui, paint, &project, &source);
                                } else {
                                    status::set_message(ui, self.status, "Nothing to fill");
                                }
                            }
                            PaintTool::EyeDropper if inside => {
                                if let Some(layer) = paint.layers.get(paint.selected)
                                    && let Some(pixel) = pixel_at(&layer.image, ix, iy)
                                {
                                    match gfx_paint::pick_pixel(&layer.image, ix, iy, paint.key) {
                                        PickedPixel::Color(rgb) => {
                                            set_colour(ui, paint, rgb, true);
                                            status::set_message(
                                                ui,
                                                self.status,
                                                format!(
                                                    "Picked #{:02x}{:02x}{:02x}",
                                                    rgb[0], rgb[1], rgb[2]
                                                ),
                                            );
                                        }
                                        PickedPixel::Transparent => {
                                            status::set_message(
                                                ui,
                                                self.status,
                                                "Picked transparent pixel",
                                            );
                                        }
                                        PickedPixel::Outside => {}
                                    }
                                    let _ = pixel;
                                }
                            }
                            PaintTool::Line | PaintTool::Rectangle | PaintTool::RectangleFilled => {
                                if !inside {
                                    return;
                                }
                                let kind = match tool {
                                    PaintTool::Line => ShapeKind::Line,
                                    PaintTool::Rectangle => ShapeKind::Rectangle,
                                    _ => ShapeKind::RectangleFilled,
                                };
                                let size = paint.brush_size.max(1);
                                let ink = PaintInk::Color(paint.color);
                                if event.modifiers.shift
                                    && tool == PaintTool::Line
                                    && let Some(last) =
                                        paint.frame_view().and_then(|v| v.last_point)
                                {
                                    let before_layers = paint.layers.clone();
                                    let layer_index = paint.selected;
                                    let key_paint = paint.key;
                                    if let Some(state) = paint.layers.get_mut(layer_index) {
                                        gfx_paint::stroke(
                                            &mut state.image,
                                            last,
                                            (ix, iy),
                                            size,
                                            ink,
                                            key_paint,
                                        );
                                    }
                                    if let Some(view) = paint.frame_view_mut() {
                                        view.last_point = Some((ix, iy));
                                    }
                                    commit_before = Some(before_layers);
                                    commit_verb = "Drew line";
                                    invalidate_caches(paint);
                                    update_paint_draft(&source, paint);
                                    draw_checker_and_canvas(ui, paint);
                                    refresh_client_view(ui, paint, &project, &source);
                                } else {
                                    let before_layers = paint.layers.clone();
                                    let Some(state) = paint.layers.get(paint.selected) else {
                                        return;
                                    };
                                    let before_image = state.image.clone();
                                    paint.drag_before_layers = Some(before_layers);
                                    paint.drag = Some(PaintDrag::Shape {
                                        layer: paint.selected,
                                        before: before_image,
                                        start: (ix, iy),
                                        end: (ix, iy),
                                        kind,
                                        size,
                                        ink,
                                    });
                                    paint.display_cache = None;
                                    draw_checker_and_canvas(ui, paint);
                                }
                            }
                            _ => {}
                        }
                    }
                    draw_checker_and_canvas(ui, paint);
                    update_paint_status(ui, self.status, paint);
                }
                MouseKind::Up(MouseButton::Left) => {
                    if let Some(drag) = paint.drag.take() {
                        match drag {
                            PaintDrag::Stroke { .. } => {
                                commit_before = paint.drag_before_layers.take();
                                commit_verb = if paint.tool == PaintTool::Eraser {
                                    "Erased"
                                } else {
                                    "Painted"
                                };
                                let last = image_point_at(paint, event.position);
                                if let Some(view) = paint.frame_view_mut() {
                                    view.last_point = Some(last);
                                }
                            }
                            PaintDrag::Shape { kind, .. } => {
                                commit_before = paint.drag_before_layers.take();
                                commit_verb = match kind {
                                    ShapeKind::Line => "Drew line",
                                    ShapeKind::Rectangle | ShapeKind::RectangleFilled => {
                                        "Drew rectangle"
                                    }
                                };
                                let last = image_point_at(paint, event.position);
                                if let Some(view) = paint.frame_view_mut() {
                                    view.last_point = Some(last);
                                }
                            }
                            PaintDrag::Select { start, end } => {
                                paint.drag_selection = None;
                                let moved = start != end;
                                let selection = if moved {
                                    selection_from_points(paint, start, end)
                                } else {
                                    None
                                };
                                if let Some(view) = paint.frame_view_mut() {
                                    view.selection = selection;
                                }
                                draw_checker_and_canvas(ui, paint);
                                update_paint_status(ui, self.status, paint);
                            }
                            PaintDrag::MoveSelection {
                                selection, offset, ..
                            } if offset != (0, 0) => {
                                let moved = SheetRect::new(
                                    (selection.x as i32 + offset.0).max(0) as u32,
                                    (selection.y as i32 + offset.1).max(0) as u32,
                                    selection.width,
                                    selection.height,
                                );
                                if let Some(view) = paint.frame_view_mut() {
                                    view.selection = Some(moved);
                                }
                                paint.drag_selection = None;
                                commit_before = paint.drag_before_layers.take();
                                commit_verb = "Moved selection";
                            }
                            PaintDrag::MoveSelection { .. } => {
                                paint.drag_selection = None;
                                if let Some(before) = paint.drag_before_layers.take() {
                                    paint.layers = before;
                                }
                                invalidate_caches(paint);
                                draw_checker_and_canvas(ui, paint);
                            }
                            PaintDrag::Pan { .. } => {}
                        }
                    }
                }
                MouseKind::Up(MouseButton::Middle) => {
                    if matches!(paint.drag, Some(PaintDrag::Pan { .. })) {
                        paint.drag = None;
                    }
                }
                MouseKind::Wheel(lines) if lines != 0 => {
                    let steps = (lines.abs() / 3).max(1);
                    let dir = if lines > 0 { 1 } else { -1 };
                    for _ in 0..steps {
                        let target = zoom_step_value(paint.zoom, dir);
                        zoom_to_at(paint, target, Some(event.position));
                    }
                    after_zoom_change(ui, paint, &project, &source);
                    status::set_message(
                        ui,
                        self.status,
                        format!("Zoom {}%", paint.zoom.saturating_mul(100)),
                    );
                }
                MouseKind::WheelPixels { .. } | MouseKind::Zoom { .. } => {
                    let action = paint
                        .frame_view_mut()
                        .map(|view| view.gesture.handle(event.kind, event.modifiers))
                        .unwrap_or(ScrollZoomAction::None);
                    match action {
                        ScrollZoomAction::Zoom { steps } => {
                            let direction = steps.signum();
                            for _ in 0..steps.abs() {
                                let target = zoom_step_value(paint.zoom, direction);
                                zoom_to_at(paint, target, Some(event.position));
                            }
                            after_zoom_change(ui, paint, &project, &source);
                            status::set_message(
                                ui,
                                self.status,
                                format!("Zoom {}%", paint.zoom.saturating_mul(100)),
                            );
                        }
                        ScrollZoomAction::Pan { x, y } => {
                            if let Some(view) = paint.frame_view_mut() {
                                view.pan.x += x.round() as i32;
                                view.pan.y += y.round() as i32;
                                view.fitted = true;
                            }
                            invalidate_caches(paint);
                            draw_checker_and_canvas(ui, paint);
                            refresh_client_view(ui, paint, &project, &source);
                        }
                        ScrollZoomAction::None => {}
                    }
                }
                _ => {}
            }
        }
        if let Some(before) = commit_before {
            let moved_or_painted = commit_current_layers(self, ui, key, before, commit_verb);
            if let Some(source) = self.bitmaps.as_ref()
                && let Some(paint) = paint_doc_ref(&self.documents, key)
                && !moved_or_painted
            {
                clear_paint_draft(source, paint);
                if let Some(paint) = paint_doc_mut(&mut self.documents, key) {
                    invalidate_caches(paint);
                    draw_checker_and_canvas(ui, paint);
                }
            }
        }
    }
}

fn draw_shape(
    image: &mut Rgba8Image,
    start: (i32, i32),
    end: (i32, i32),
    kind: ShapeKind,
    size: u8,
    ink: PaintInk,
    key: PaintKey,
) {
    match kind {
        ShapeKind::Line => {
            gfx_paint::stroke(image, start, end, size, ink, key);
        }
        ShapeKind::Rectangle => {
            gfx_paint::rectangle_outline(image, start, end, size, ink, key);
        }
        ShapeKind::RectangleFilled => {
            gfx_paint::fill_rectangle(image, start.0, start.1, end.0, end.1, ink, key);
        }
    }
}

fn after_zoom_change(
    ui: &mut Ui<Msg>,
    doc: &mut GfxPaintDocument,
    project: &Project,
    source: &AppBitmapSource,
) {
    ensure_onion_cache(doc, project, source);
    update_paint_labels(ui, doc);
    update_paint_buttons(ui, doc);
    draw_checker_and_canvas(ui, doc);
    refresh_client_view(ui, doc, project, source);
}

fn frame_neighbour(doc: &GfxPaintDocument, current: usize, key: bevel::Key) -> Option<usize> {
    let row = *doc.frame_row_of.get(current)?;
    let col = *doc.frame_col_of.get(current)?;
    match key {
        bevel::Key::Left => (0..current)
            .rev()
            .find(|index| doc.frame_row_of[*index] == row && doc.frame_col_of[*index] < col)
            .or_else(|| {
                (current + 1..doc.frames.len())
                    .find(|index| doc.frame_row_of[*index] == row)
                    .filter(|index| doc.frame_col_of[*index] < col)
            }),
        bevel::Key::Right => (current + 1..doc.frames.len())
            .find(|index| doc.frame_row_of[*index] == row && doc.frame_col_of[*index] > col)
            .or_else(|| {
                (0..current)
                    .rev()
                    .find(|index| doc.frame_row_of[*index] == row)
                    .filter(|index| doc.frame_col_of[*index] > col)
            }),
        bevel::Key::Up => {
            let rows = doc.frame_rows.len();
            if rows == 0 {
                None
            } else {
                let target_row = if row == 0 { rows - 1 } else { row - 1 };
                best_frame_in_row(doc, target_row, col)
            }
        }
        bevel::Key::Down => {
            let rows = doc.frame_rows.len();
            if rows == 0 {
                None
            } else {
                let target_row = (row + 1) % rows;
                best_frame_in_row(doc, target_row, col)
            }
        }
        _ => None,
    }
}

fn best_frame_in_row(doc: &GfxPaintDocument, row: usize, col: usize) -> Option<usize> {
    (0..doc.frames.len())
        .filter(|index| doc.frame_row_of.get(*index) == Some(&row))
        .min_by_key(|index| {
            let candidate_col = doc.frame_col_of.get(*index).copied().unwrap_or(0);
            (candidate_col as i32 - col as i32).unsigned_abs()
        })
}
