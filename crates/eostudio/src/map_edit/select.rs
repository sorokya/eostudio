//! Isometric rectangle selection for the Select tool (M7 D32).
//!
//! A selection is a rectangle in map tile coordinates (inclusive on both
//! ends); on screen it is drawn as an isometric parallelogram whose corners
//! are the projected tile-grid boundaries. The overlay is made of crisp scene
//! lines: a translucent scanline fill clipped to the viewport plus the outline.

use bevel::{MouseButton, MouseEvent, MouseKind, Ui};
use eostudio_render::map::tile_to_view;
use eostudio_render::{Line, Scene};

use crate::app::App;
use crate::msg::Msg;

/// Selected tile rectangle, inclusive in map tile coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Selection {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Selection {
    /// Builds a normalized selection from two corner tiles.
    pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> Self {
        Self {
            x0: a.0.min(b.0),
            y0: a.1.min(b.1),
            x1: a.0.max(b.0),
            y1: a.1.max(b.1),
        }
    }

    /// Number of selected tile columns.
    pub fn width(self) -> i32 {
        self.x1.saturating_sub(self.x0).saturating_add(1)
    }

    /// Number of selected tile rows.
    pub fn height(self) -> i32 {
        self.y1.saturating_sub(self.y0).saturating_add(1)
    }

    /// Whether `tile` lies in the selection.
    pub fn contains(self, tile: (i32, i32)) -> bool {
        tile.0 >= self.x0 && tile.0 <= self.x1 && tile.1 >= self.y0 && tile.1 <= self.y1
    }

    /// Clamps the selection to the map's inclusive tile range `0..=width` ×
    /// `0..=height`; returns `None` when nothing remains.
    pub fn clamp_to(self, width: i32, height: i32) -> Option<Self> {
        if width < 0 || height < 0 {
            return None;
        }
        let x0 = self.x0.clamp(0, width);
        let y0 = self.y0.clamp(0, height);
        let x1 = self.x1.clamp(0, width);
        let y1 = self.y1.clamp(0, height);
        if x0 > x1 || y0 > y1 {
            return None;
        }
        Some(Self { x0, y0, x1, y1 })
    }

    /// The four tile-grid corners of the projected iso parallelogram, in
    /// view-space coordinates: top, right, bottom, left.
    #[allow(dead_code)]
    pub fn iso_corners(self) -> [(i32, i32); 4] {
        iso_parallelogram(self.x0, self.y0, self.width(), self.height())
    }
}

/// View-space corners (top, right, bottom, left) of an iso rectangle covering
/// `width` × `height` tiles starting at tile `(x0, y0)`.
pub fn iso_parallelogram(x0: i32, y0: i32, width: i32, height: i32) -> [(i32, i32); 4] {
    let corner = |gx: i32, gy: i32| {
        let (x, y) = tile_to_view((0, 0), (gx, gy));
        (x + 32, y)
    };
    let x1 = x0.saturating_add(width);
    let y1 = y0.saturating_add(height);
    [
        corner(x0, y0),
        corner(x1, y0),
        corner(x1, y1),
        corner(x0, y1),
    ]
}

/// Which border/corner of a selection is being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Left,
    Right,
    Top,
    Bottom,
}

impl Handle {
    fn from_edges(left: bool, right: bool, top: bool, bottom: bool) -> Option<Self> {
        match (left, right, top, bottom) {
            (true, _, true, _) => Some(Self::TopLeft),
            (_, true, true, _) => Some(Self::TopRight),
            (true, _, _, true) => Some(Self::BottomLeft),
            (_, true, _, true) => Some(Self::BottomRight),
            (true, false, false, false) => Some(Self::Left),
            (false, true, false, false) => Some(Self::Right),
            (false, false, true, false) => Some(Self::Top),
            (false, false, false, true) => Some(Self::Bottom),
            _ => None,
        }
    }
}

/// Active selection drag gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    New {
        anchor: (i32, i32),
    },
    Move {
        start: (i32, i32),
        original: Selection,
    },
    Resize {
        handle: Handle,
        original: Selection,
    },
}

/// Live state while dragging the Select tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionDrag {
    pub mode: DragMode,
}

/// Chooses how a press on `tile` adjusts an existing selection (or starts a
/// new one): borders and corners resize, interior tiles move, outside tiles
/// start a new rectangle.
pub fn drag_mode_for(existing: Option<Selection>, tile: (i32, i32)) -> SelectionDrag {
    if let Some(sel) = existing
        && sel.contains(tile)
    {
        let left = tile.0 == sel.x0;
        let right = tile.0 == sel.x1;
        let top = tile.1 == sel.y0;
        let bottom = tile.1 == sel.y1;
        if left || right || top || bottom {
            let handle =
                Handle::from_edges(left, right, top, bottom).unwrap_or(Handle::BottomRight);
            return SelectionDrag {
                mode: DragMode::Resize {
                    handle,
                    original: sel,
                },
            };
        }
        return SelectionDrag {
            mode: DragMode::Move {
                start: tile,
                original: sel,
            },
        };
    }
    SelectionDrag {
        mode: DragMode::New { anchor: tile },
    }
}

/// Applies one drag update to the original selection and clamps to bounds.
pub fn apply_drag(
    drag: SelectionDrag,
    current: (i32, i32),
    width: i32,
    height: i32,
) -> Option<Selection> {
    let clamp_tile = |tile: (i32, i32)| {
        (
            tile.0.clamp(0, width.max(0)),
            tile.1.clamp(0, height.max(0)),
        )
    };
    let current = clamp_tile(current);
    match drag.mode {
        DragMode::New { anchor } => {
            let anchor = clamp_tile(anchor);
            Selection::from_corners(anchor, current).clamp_to(width, height)
        }
        DragMode::Move { start, original } => {
            let dx = current.0 - start.0.clamp(0, width.max(0));
            let dy = current.1 - start.1.clamp(0, height.max(0));
            let w = original.width();
            let h = original.height();
            let max_x0 = (width - w + 1).max(0);
            let max_y0 = (height - h + 1).max(0);
            let x0 = (original.x0 + dx).clamp(0, max_x0);
            let y0 = (original.y0 + dy).clamp(0, max_y0);
            Some(Selection {
                x0,
                y0,
                x1: x0 + w - 1,
                y1: y0 + h - 1,
            })
        }
        DragMode::Resize { handle, original } => {
            let mut x0 = original.x0;
            let mut y0 = original.y0;
            let mut x1 = original.x1;
            let mut y1 = original.y1;
            match handle {
                Handle::TopLeft => {
                    x0 = current.0;
                    y0 = current.1;
                }
                Handle::TopRight => {
                    x1 = current.0;
                    y0 = current.1;
                }
                Handle::BottomLeft => {
                    x0 = current.0;
                    y1 = current.1;
                }
                Handle::BottomRight => {
                    x1 = current.0;
                    y1 = current.1;
                }
                Handle::Left => x0 = current.0,
                Handle::Right => x1 = current.0,
                Handle::Top => y0 = current.1,
                Handle::Bottom => y1 = current.1,
            }
            Selection {
                x0: x0.min(x1),
                y0: y0.min(y1),
                x1: x0.max(x1),
                y1: y0.max(y1),
            }
            .clamp_to(width, height)
        }
    }
}

/// Handles left-button selection gestures while the Select tool is active.
/// Returns whether the event belonged to the Select tool.
pub fn handle_mouse(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &crate::documents::DocKey,
    event: MouseEvent,
) {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return;
    };
    let Some(doc) = app.documents[index].map.as_ref() else {
        return;
    };
    if doc.edit.tool != crate::map_edit::tools::Tool::Select {
        return;
    }
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(schema) = open.project.map_schema() else {
        return;
    };
    let Some(map) = open.project.map_documents.get(&doc.key) else {
        return;
    };
    let width = eostudio_core::map_model::map_width(map, schema);
    let height = eostudio_core::map_model::map_height(map, schema);
    let point = (event.position.x, event.position.y);
    let tile = doc.tile_at_point(point);
    match event.kind {
        MouseKind::Down(MouseButton::Left) => {
            let drag = drag_mode_for(doc.edit.selection, tile);
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.selection_drag = Some(drag);
                doc.edit.selection = Some(match drag.mode {
                    DragMode::New { anchor } => {
                        let anchor = (
                            anchor.0.clamp(0, width.max(0)),
                            anchor.1.clamp(0, height.max(0)),
                        );
                        Selection::from_corners(anchor, anchor)
                    }
                    DragMode::Move { original, .. } | DragMode::Resize { original, .. } => original,
                });
                doc.edit.selection = doc
                    .edit
                    .selection
                    .and_then(|sel| sel.clamp_to(width, height));
            }
            crate::map_edit::refresh_overlay_at(app, ui, index);
        }
        MouseKind::Move if event.buttons.left => {
            let Some(drag) = doc.edit.selection_drag else {
                return;
            };
            let selection = apply_drag(drag, tile, width, height);
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.selection = selection;
            }
            crate::map_edit::refresh_overlay_at(app, ui, index);
        }
        MouseKind::Up(MouseButton::Left) => {
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.selection_drag = None;
            }
        }
        _ => {}
    }
}

/// Appends the iso selection parallelogram (translucent fill and outline) to
/// `scene`, clipped to the world rectangle visible through the camera.
pub fn append_selection_overlay(
    scene: &mut Scene,
    selection: Selection,
    camera: (f64, f64),
    viewport_size: (i32, i32),
    zoom: u16,
) {
    append_iso_rect_overlay(
        scene,
        selection.x0,
        selection.y0,
        selection.width(),
        selection.height(),
        camera,
        viewport_size,
        zoom,
        [255, 255, 255],
        220,
        [0, 168, 255],
        56,
    );
}

/// Appends one iso parallelogram to `scene` with a translucent scanline fill.
#[allow(clippy::too_many_arguments)]
pub fn append_iso_rect_overlay(
    scene: &mut Scene,
    x0: i32,
    y0: i32,
    width: i32,
    height: i32,
    camera: (f64, f64),
    viewport_size: (i32, i32),
    zoom: u16,
    outline: [u8; 3],
    outline_alpha: u8,
    fill: [u8; 3],
    fill_alpha: u8,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let corners = iso_parallelogram(x0, y0, width, height);
    let zoom_f = f64::from(zoom.max(1));
    let world_w = f64::from(viewport_size.0.max(1)) * 100.0 / zoom_f;
    let world_h = f64::from(viewport_size.1.max(1)) * 100.0 / zoom_f;
    let min_x = camera.0;
    let max_x = camera.0 + world_w;
    let min_y = camera.1;
    let max_y = camera.1 + world_h;

    // Translucent fill: one horizontal line per logical screen row, so even a
    // selection larger than the viewport stays cheap.
    for sy in 0..viewport_size.1.max(0) {
        let wy = (camera.1 + f64::from(sy) * 100.0 / zoom_f).floor() as i32;
        let mut crossings: [i32; 4] = [0; 4];
        let mut count = 0usize;
        for i in 0..4 {
            let a = corners[i];
            let b = corners[(i + 1) % 4];
            let (ay, by) = (a.1, b.1);
            if (ay <= wy && wy < by) || (by <= wy && wy < ay) {
                let t = f64::from(wy - ay) / f64::from(by - ay);
                let x = f64::from(a.0) + t * f64::from(b.0 - a.0);
                if count < crossings.len() {
                    crossings[count] = x.floor() as i32;
                    count += 1;
                }
            }
        }
        if count < 2 {
            continue;
        }
        crossings[..count].sort_unstable();
        for pair in crossings[..count].chunks(2) {
            if let [left, right] = pair {
                let x0 = (*left).max(min_x.ceil() as i32);
                let x1 = (*right).min(max_x.floor() as i32);
                if x0 <= x1 {
                    scene
                        .lines
                        .push(Line::new((x0, wy), (x1, wy), fill, fill_alpha));
                }
            }
        }
    }

    // Outline edges, clipped loosely to the world rect.
    for i in 0..4 {
        let a = corners[i];
        let b = corners[(i + 1) % 4];
        let (a, b) = clip_segment_to_world(a, b, min_x, min_y, max_x, max_y);
        if let (Some(a), Some(b)) = (a, b) {
            scene.lines.push(Line::new(a, b, outline, outline_alpha));
        }
    }
}

type Segment = (Option<(i32, i32)>, Option<(i32, i32)>);

/// Liang–Barsky segment clip against a world-space rectangle.
fn clip_segment_to_world(
    a: (i32, i32),
    b: (i32, i32),
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> Segment {
    let x0 = f64::from(a.0);
    let y0 = f64::from(a.1);
    let dx = f64::from(b.0 - a.0);
    let dy = f64::from(b.1 - a.1);
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let checks = [
        (-dx, x0 - min_x),
        (dx, max_x - x0),
        (-dy, y0 - min_y),
        (dy, max_y - y0),
    ];
    for (p, q) in checks {
        if p == 0.0 {
            if q < 0.0 {
                return (None, None);
            }
            continue;
        }
        let r = q / p;
        if p < 0.0 {
            if r > t1 {
                return (None, None);
            }
            if r > t0 {
                t0 = r;
            }
        } else {
            if r < t0 {
                return (None, None);
            }
            if r < t1 {
                t1 = r;
            }
        }
    }
    let pa = ((x0 + t0 * dx).round() as i32, (y0 + t0 * dy).round() as i32);
    let pb = ((x0 + t1 * dx).round() as i32, (y0 + t1 * dy).round() as i32);
    (Some(pa), Some(pb))
}
