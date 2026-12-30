//! Isometric rectangle selection for the Select tool (M7 D32, batch 3).
//!
//! A selection is a rectangle in map tile coordinates (inclusive on both
//! ends); on screen it is drawn as an isometric parallelogram whose corners
//! are the projected tile-grid boundaries. The overlay is made of crisp scene
//! lines: a translucent scanline fill clipped to the viewport plus the outline
//! and eight small resize handles.

use bevel::{Cursor, MouseButton, MouseEvent, MouseKind, Ui};
use eostudio_render::map::tile_to_view;
use eostudio_render::{Line, Scene};

use crate::app::App;
use crate::map_doc::MapDocument;
use crate::msg::Msg;

/// Screen-space half size of a selection resize handle.
pub const HANDLE_RADIUS: i32 = 6;
/// Drawn handle square size in screen pixels at 100% zoom.
const HANDLE_PIXELS: i32 = 7;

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

    /// One-tile selection at `tile`.
    pub fn single(tile: (i32, i32)) -> Self {
        Self {
            x0: tile.0,
            y0: tile.1,
            x1: tile.0,
            y1: tile.1,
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

/// Active selection drag gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    New {
        anchor: (i32, i32),
    },
    /// Dragging inside the selection moves (or with Ctrl copies) its contents.
    MoveContents {
        start: (i32, i32),
        original: Selection,
        copy: bool,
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
    /// Whether the pointer moved to another tile (a click selects one tile).
    pub moved: bool,
    /// Pointer position where the gesture began, in viewport pixels.
    pub start_point: (i32, i32),
}

fn view_to_screen_point(doc: &MapDocument, view: (i32, i32)) -> (i32, i32) {
    let zoom = f64::from(doc.zoom.max(1));
    (
        ((f64::from(view.0) - doc.camera.0) * zoom / 100.0).round() as i32,
        ((f64::from(view.1) - doc.camera.1) * zoom / 100.0).round() as i32,
    )
}

fn selection_screen_center(selection: Selection, doc: &MapDocument) -> (i32, i32) {
    let c = selection.iso_corners();
    let cx = (c[0].0 + c[1].0 + c[2].0 + c[3].0) / 4;
    let cy = (c[0].1 + c[1].1 + c[2].1 + c[3].1) / 4;
    view_to_screen_point(doc, (cx, cy))
}

/// Resize handle positions in view-space coordinates. Middle handles on an
/// edge shorter than about 40 screen pixels are left out so small selections
/// keep a clear interior to drag.
pub fn handle_view_positions(selection: Selection, zoom: u16) -> Vec<(Handle, (i32, i32))> {
    let c = selection.iso_corners();
    let mid = |a: (i32, i32), b: (i32, i32)| ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
    let zoom_factor = f64::from(zoom.max(1)) / 100.0;
    let edge_len = |a: (i32, i32), b: (i32, i32)| {
        let dx = f64::from(a.0 - b.0) * zoom_factor;
        let dy = f64::from(a.1 - b.1) * zoom_factor;
        (dx * dx + dy * dy).sqrt()
    };
    let mut out = vec![
        (Handle::TopLeft, c[0]),
        (Handle::TopRight, c[1]),
        (Handle::BottomRight, c[2]),
        (Handle::BottomLeft, c[3]),
    ];
    let middle = [
        (Handle::Top, 0, c[0], c[1]),
        (Handle::Right, 1, c[1], c[2]),
        (Handle::Bottom, 2, c[2], c[3]),
        (Handle::Left, 3, c[3], c[0]),
    ];
    for (handle, _, a, b) in middle {
        if edge_len(a, b) >= 40.0 {
            out.push((handle, mid(a, b)));
        }
    }
    out
}

/// The visible resize handle positions in viewport pixels.
#[allow(dead_code)]
pub fn handle_screen_positions(
    selection: Selection,
    doc: &MapDocument,
) -> Vec<(Handle, (i32, i32))> {
    handle_view_positions(selection, doc.zoom)
        .into_iter()
        .map(|(handle, view)| (handle, view_to_screen_point(doc, view)))
        .collect()
}

fn handle_hit_radius(doc: &MapDocument) -> i32 {
    let zoom = f64::from(doc.zoom.max(1)) / 100.0;
    ((f64::from(HANDLE_RADIUS) * zoom).round() as i32).max(3)
}

/// Which handle is under `point` (viewport pixels), if any.
pub fn handle_at_point(
    selection: Selection,
    point: (i32, i32),
    doc: &MapDocument,
) -> Option<Handle> {
    let radius = handle_hit_radius(doc);
    for (handle, view) in handle_view_positions(selection, doc.zoom) {
        let (sx, sy) = view_to_screen_point(doc, view);
        if (point.0 - sx).abs() <= radius && (point.1 - sy).abs() <= radius {
            return Some(handle);
        }
    }
    None
}

/// Chooses how a press on `tile` adjusts an existing selection: a small handle
/// resizes, the interior starts a move/copy drag, outside starts a new
/// rectangle. Resize handles are small screen-space squares, so even a one-tile
/// selection can be clicked and dragged inside.
pub fn drag_mode_for_point(
    existing: Option<Selection>,
    tile: (i32, i32),
    point: (i32, i32),
    doc: &MapDocument,
    copy: bool,
) -> SelectionDrag {
    if let Some(sel) = existing {
        let center = selection_screen_center(sel, doc);
        let center_hit = (point.0 - center.0).abs() <= 2 && (point.1 - center.1).abs() <= 2;
        if !center_hit && let Some(handle) = handle_at_point(sel, point, doc) {
            return SelectionDrag {
                mode: DragMode::Resize {
                    handle,
                    original: sel,
                },
                moved: false,
                start_point: point,
            };
        }
        if sel.contains(tile) {
            return SelectionDrag {
                mode: DragMode::MoveContents {
                    start: tile,
                    original: sel,
                    copy,
                },
                moved: false,
                start_point: point,
            };
        }
    }
    SelectionDrag {
        mode: DragMode::New { anchor: tile },
        moved: false,
        start_point: point,
    }
}

/// The old tile-only helper kept for tests: inside starts a move, outside a new
/// rectangle; resize needs a pointer position (small handles).
#[allow(dead_code)]
pub fn drag_mode_for(existing: Option<Selection>, tile: (i32, i32)) -> SelectionDrag {
    if let Some(sel) = existing
        && sel.contains(tile)
    {
        return SelectionDrag {
            mode: DragMode::MoveContents {
                start: tile,
                original: sel,
                copy: false,
            },
            moved: false,
            start_point: (0, 0),
        };
    }
    SelectionDrag {
        mode: DragMode::New { anchor: tile },
        moved: false,
        start_point: (0, 0),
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
        DragMode::MoveContents {
            start, original, ..
        } => {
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

/// The pointer shape for the Select tool at the current hover point.
pub fn cursor_for(doc: &MapDocument) -> Cursor {
    let Some(selection) = doc.edit.selection else {
        return Cursor::Crosshair;
    };
    if let Some(point) = doc.last_pointer_position()
        && let Some(handle) = handle_at_point(selection, point, doc)
    {
        return match handle {
            Handle::TopLeft | Handle::BottomRight => Cursor::ResizeNorthWestSouthEast,
            Handle::TopRight | Handle::BottomLeft => Cursor::ResizeNorthEastSouthWest,
            Handle::Left | Handle::Right => Cursor::ResizeHorizontal,
            Handle::Top | Handle::Bottom => Cursor::ResizeVertical,
        };
    }
    let tile = doc.hovered_tile().or_else(|| {
        doc.last_pointer_position()
            .map(|point| doc.tile_at_point(point))
    });
    if tile.is_some_and(|tile| selection.contains(tile)) {
        Cursor::Move
    } else {
        Cursor::Crosshair
    }
}

fn sync_move_drag_preview(
    app: &mut App,
    ui: &mut Ui<Msg>,
    index: usize,
    original: Selection,
    destination: (i32, i32),
) {
    let Some((clipboard, scope, exact)) = (|| {
        let doc = app.documents.get(index)?.map.as_ref()?;
        if let Some(clipboard) = doc.edit.paste_clipboard.clone() {
            return Some((
                clipboard,
                doc.edit.paste_scope,
                doc.edit.paste_exact_replace,
            ));
        }
        let open = app.open.as_ref()?;
        let schema = open.project.map_schema()?;
        let map_key = match &app.documents.get(index)?.key {
            crate::documents::DocKey::Map(key) => key,
            _ => return None,
        };
        let map = open.project.map_documents.get(map_key)?;
        let (clipboard, _) = crate::map_edit::clipboard::extract_clipboard_scoped(
            doc,
            schema,
            map,
            original,
            app.clipboard_scope,
        )?;
        let scope = app.clipboard_scope;
        let exact = app.paste_exact_replace;
        Some((clipboard, scope, exact))
    })() else {
        return;
    };
    if let Some(doc) = app.documents[index].map.as_mut() {
        doc.edit.paste_preview = Some(crate::map_edit::clipboard::PastePreview {
            width: clipboard.width,
            height: clipboard.height,
            tile: Some(destination),
        });
        doc.edit.paste_clipboard = Some(clipboard);
        doc.edit.paste_scope = scope;
        doc.edit.paste_exact_replace = exact;
    }
    crate::map_edit::refresh_overlay_at(app, ui, index);
}

/// Cancels a selection drag on Esc, restoring the selection it started from.
pub fn cancel_drag(app: &mut App, ui: &mut Ui<Msg>, doc_key: &crate::documents::DocKey) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let restored = {
        let Some(doc) = app.documents[index].map.as_mut() else {
            return false;
        };
        let Some(drag) = doc.edit.selection_drag.take() else {
            return false;
        };
        let restored = match drag.mode {
            DragMode::MoveContents { original, .. } | DragMode::Resize { original, .. } => {
                Some(original)
            }
            DragMode::New { .. } => None,
        };
        if let Some(original) = restored {
            doc.edit.selection = Some(original);
        } else {
            doc.edit.selection = None;
        }
        doc.edit.paste_preview = None;
        doc.edit.paste_clipboard = None;
        true
    };
    if restored {
        crate::map_edit::refresh_overlay_at(app, ui, index);
    }
    restored
}

fn handle_landing_drag_event(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &crate::documents::DocKey,
    event: MouseEvent,
    tile: (i32, i32),
    width: i32,
    height: i32,
) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let Some(drag) = app.documents[index]
        .map
        .as_ref()
        .and_then(|doc| doc.warp_landing_drag.clone())
    else {
        return false;
    };
    match event.kind {
        MouseKind::Move if event.buttons.left => {
            let min_x = drag
                .landing_tiles
                .iter()
                .map(|tile| tile.0)
                .min()
                .unwrap_or(0);
            let max_x = drag
                .landing_tiles
                .iter()
                .map(|tile| tile.0)
                .max()
                .unwrap_or(0);
            let min_y = drag
                .landing_tiles
                .iter()
                .map(|tile| tile.1)
                .min()
                .unwrap_or(0);
            let max_y = drag
                .landing_tiles
                .iter()
                .map(|tile| tile.1)
                .max()
                .unwrap_or(0);
            let dx = (tile.0 - drag.start_tile.0).clamp(-min_x, (width - max_x).max(-min_x));
            let dy = (tile.1 - drag.start_tile.1).clamp(-min_y, (height - max_y).max(-min_y));
            let moved: Vec<(i32, i32)> = drag
                .landing_tiles
                .iter()
                .map(|tile| (tile.0 + dx, tile.1 + dy))
                .collect();
            if let Some(doc) = app.documents[index].map.as_mut() {
                if let Some(active) = doc.warp_landing_drag.as_mut() {
                    active.delta = (dx, dy);
                    active.moved = active.moved || (dx, dy) != (0, 0);
                }
                doc.warp_landing_preview = Some(moved);
            }
            crate::map_edit::refresh_overlay_at(app, ui, index);
            true
        }
        MouseKind::Up(MouseButton::Left) => {
            let Some(drag) = app.documents[index]
                .map
                .as_mut()
                .and_then(|doc| doc.warp_landing_drag.take())
            else {
                return false;
            };
            if drag.delta == (0, 0) {
                if let Some(doc) = app.documents[index].map.as_mut() {
                    doc.warp_landing_preview = None;
                    if !drag.moved {
                        doc.picked_warp_tile = Some(drag.start_tile);
                        doc.edit.selection =
                            Some(crate::map_edit::select::Selection::single(drag.start_tile));
                    }
                }
                crate::map_edit::refresh_overlay_at(app, ui, index);
                return true;
            }
            let crate::documents::DocKey::Map(map_key) = doc_key else {
                return false;
            };
            let Some(plan) = (|| {
                let open = app.open.as_ref()?;
                let schema = open.project.map_schema()?;
                Some(crate::map_edit::warps::plan_landing_move(
                    &open.project,
                    schema,
                    map_key,
                    &drag.landing_tiles,
                    drag.delta,
                ))
            })() else {
                return false;
            };
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.warp_landing_preview = Some(plan.new_landing_tiles.clone());
            }
            crate::map_edit::warps::begin_landing_move(app, ui, doc_key, map_key, plan);
            crate::map_edit::refresh_overlay_at(app, ui, index);
            true
        }
        _ => false,
    }
}

/// Cancels a local landing-tile drag without changing the map.
pub fn cancel_landing_drag(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &crate::documents::DocKey,
) -> bool {
    let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == doc_key)
    else {
        return false;
    };
    let cancelled = app.documents[index]
        .map
        .as_mut()
        .is_some_and(|doc| doc.warp_landing_drag.take().is_some());
    if cancelled {
        if let Some(doc) = app.documents[index].map.as_mut() {
            doc.warp_landing_preview = None;
        }
        crate::map_edit::refresh_overlay_at(app, ui, index);
    }
    cancelled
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
    let warp_layer_active = match &doc.edit.active_layer {
        crate::map_edit::layers::LayerId::Entity(key) => {
            schema.entity_layer(key).and_then(|def| def.role.as_deref()) == Some("warp")
        }
        _ => false,
    };
    let map_key = doc.key.clone();
    let point = (event.position.x, event.position.y);
    let tile = doc.tile_at_point(point);
    if doc.warp_landing_drag.is_some()
        && matches!(
            event.kind,
            MouseKind::Move | MouseKind::Up(MouseButton::Left) | MouseKind::Leave
        )
    {
        let _ = handle_landing_drag_event(app, ui, doc_key, event, tile, width, height);
        return;
    }
    match event.kind {
        MouseKind::Down(MouseButton::Left) => {
            if warp_layer_active {
                let groups =
                    crate::map_edit::warps::map_warp_groups(&open.project, schema, &map_key, map);
                let landing_groups = groups.groups_at_landing(tile);
                let mut landing_tiles: Vec<(i32, i32)> = landing_groups
                    .iter()
                    .filter_map(|&group_id| groups.group(group_id))
                    .filter(|group| group.local)
                    .flat_map(|group| group.landing_tiles.iter().copied())
                    .collect();
                landing_tiles.sort_unstable();
                landing_tiles.dedup();
                if !landing_tiles.is_empty() {
                    if let Some(doc) = app.documents[index].map.as_mut() {
                        doc.warp_landing_drag = Some(crate::map_edit::warps::WarpLandingDrag {
                            start_tile: tile,
                            landing_tiles: landing_tiles.clone(),
                            delta: (0, 0),
                            moved: false,
                        });
                        doc.warp_landing_preview = Some(landing_tiles);
                        doc.edit.selection_drag = None;
                    }
                    crate::map_edit::refresh_overlay_at(app, ui, index);
                    return;
                }
            }
            let copy = event.modifiers.command();
            let drag = drag_mode_for_point(doc.edit.selection, tile, point, doc, copy);
            let keep_existing = matches!(
                drag.mode,
                DragMode::MoveContents { .. } | DragMode::Resize { .. }
            );
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.selection_drag = Some(drag);
                if !keep_existing {
                    // Pressing outside starts a one-tile selection; dragging
                    // grows it into a rectangle.
                    doc.edit.selection = Some(Selection::single(tile));
                }
            }
            crate::map_edit::refresh_overlay_at(app, ui, index);
        }
        MouseKind::Move if event.buttons.left => {
            let Some(mut drag) = doc.edit.selection_drag else {
                return;
            };
            let start_tile = match drag.mode {
                DragMode::New { anchor } => anchor,
                DragMode::MoveContents { start, .. } => start,
                DragMode::Resize { .. } => tile,
            };
            if tile != start_tile {
                drag.moved = true;
            }
            let selection = apply_drag(drag, tile, width, height);
            if let Some(doc) = app.documents[index].map.as_mut() {
                doc.edit.selection_drag = Some(drag);
                if let Some(selection) = selection {
                    doc.edit.selection = Some(selection);
                }
            }
            if let DragMode::MoveContents { original, .. } = drag.mode
                && let Some(selection) = selection
            {
                sync_move_drag_preview(app, ui, index, original, (selection.x0, selection.y0));
            } else {
                crate::map_edit::refresh_overlay_at(app, ui, index);
            }
        }
        MouseKind::Up(MouseButton::Left) => {
            let Some(drag) = app.documents[index]
                .map
                .as_mut()
                .and_then(|doc| doc.edit.selection_drag.take())
            else {
                return;
            };
            let is_click = !drag.moved;
            let warp_pick_update = if warp_layer_active && is_click {
                let groups =
                    crate::map_edit::warps::map_warp_groups(&open.project, schema, &map_key, map);
                let has_group = !groups.groups_at_source(tile).is_empty()
                    || !groups.groups_at_landing(tile).is_empty();
                Some(if has_group { Some(tile) } else { None })
            } else {
                None
            };
            match drag.mode {
                DragMode::MoveContents {
                    start,
                    original,
                    copy,
                } => {
                    if let Some(doc) = app.documents[index].map.as_mut() {
                        doc.edit.paste_preview = None;
                        doc.edit.paste_clipboard = None;
                    }
                    let moved = drag.moved || tile != start;
                    if moved {
                        let destination = app.documents[index]
                            .map
                            .as_ref()
                            .and_then(|doc| doc.edit.selection)
                            .map(|selection| (selection.x0, selection.y0))
                            .unwrap_or((original.x0, original.y0));
                        if (destination != (original.x0, original.y0) || copy)
                            && !crate::map_edit::clipboard::move_selection_contents(
                                app,
                                ui,
                                doc_key,
                                original,
                                destination,
                                copy,
                            )
                        {
                            // Nothing changed; leave the selection where it is.
                        }
                    } else {
                        let selection = Selection::single(tile);
                        if let Some(doc) = app.documents[index].map.as_mut() {
                            doc.edit.selection = Some(selection);
                            if let Some(update) = warp_pick_update {
                                doc.picked_warp_tile = update;
                            }
                        }
                        crate::map_edit::refresh_overlay_at(app, ui, index);
                        crate::map_edit::entity_edit::begin_edit_at_tile(app, ui, doc_key, tile);
                    }
                }
                DragMode::New { .. } => {
                    if let Some(doc) = app.documents[index].map.as_mut() {
                        doc.edit.paste_preview = None;
                        doc.edit.paste_clipboard = None;
                    }
                    if !drag.moved {
                        let selection = Selection::single(tile);
                        if let Some(doc) = app.documents[index].map.as_mut() {
                            doc.edit.selection = Some(selection);
                            if let Some(update) = warp_pick_update {
                                doc.picked_warp_tile = update;
                            }
                        }
                        crate::map_edit::refresh_overlay_at(app, ui, index);
                        crate::map_edit::entity_edit::begin_edit_at_tile(app, ui, doc_key, tile);
                    } else {
                        crate::map_edit::refresh_overlay_at(app, ui, index);
                    }
                }
                DragMode::Resize { .. } => {
                    if let Some(doc) = app.documents[index].map.as_mut() {
                        doc.edit.paste_preview = None;
                        doc.edit.paste_clipboard = None;
                    }
                    crate::map_edit::refresh_overlay_at(app, ui, index);
                }
            }
        }
        _ => {}
    }
}

/// Appends the iso selection parallelogram (translucent fill and outline) and
/// its small resize handles to `scene`, clipped to the visible world rectangle.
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
    // Small filled square handles in view space, scaling with zoom so they
    // stay about HANDLE_PIXELS screen pixels.
    let zoom_factor = f64::from(zoom.max(1)) / 100.0;
    let half = ((f64::from(HANDLE_PIXELS) / 2.0) / zoom_factor)
        .round()
        .max(2.0) as i32;
    for (_, (x, y)) in handle_view_positions(selection, zoom) {
        for dy in -half..=half {
            scene.lines.push(Line::new(
                (x - half, y + dy),
                (x + half, y + dy),
                [0, 120, 215],
                235,
            ));
        }
        // A white 1 px border keeps the handle visible on dark and light maps.
        scene.lines.push(Line::new(
            (x - half, y - half),
            (x + half, y - half),
            [255, 255, 255],
            255,
        ));
        scene.lines.push(Line::new(
            (x - half, y + half),
            (x + half, y + half),
            [255, 255, 255],
            255,
        ));
        scene.lines.push(Line::new(
            (x - half, y - half),
            (x - half, y + half),
            [255, 255, 255],
            255,
        ));
        scene.lines.push(Line::new(
            (x + half, y - half),
            (x + half, y + half),
            [255, 255, 255],
            255,
        ));
    }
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
