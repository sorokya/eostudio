#![allow(dead_code)] // r7-paint: the client view grows over points 5-8.
//! Live client view shared by Paint and later offset editing.
//!
//! The module knows nothing about Paint documents: callers hand it what to
//! show (graphic kind, id, frame/action/direction and an optional picture
//! override for the frame being painted) and a sample place, and it builds the
//! real map scene with the same renderer as the map editor.

use std::sync::Arc;
use std::time::Duration;

use bevel::{Handle, KeyEvent, MouseEvent, Panel, ScrollZoom, Ui, Viewport};
use eostudio_core::keys::Key;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{CLIENT_CLEAR, Camera, Direction, Scene};
use serde::{Deserialize, Serialize};

use crate::bitmap_source::AppBitmapSource;

/// Whole-percent zoom levels from 100% (one game pixel per screen pixel) up.
pub const ZOOM_LEVELS: [u16; 8] = [100, 200, 300, 400, 600, 800, 1200, 1600];
/// Client View starts at 200%.
pub const ZOOM_DEFAULT: u16 = 200;
/// Smallest zoom level.
pub const ZOOM_MIN: u16 = 100;
/// Largest zoom level.
pub const ZOOM_MAX: u16 = 1600;

/// A remembered sample map place for the client view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientPlace {
    pub map: Key,
    pub x: i32,
    pub y: i32,
}

impl ClientPlace {
    pub fn tile(&self) -> (i32, i32) {
        (self.x, self.y)
    }
}

/// Input and lifecycle events from the client view widgets.
#[derive(Debug, Clone)]
pub enum ClientViewEvent {
    Mouse(MouseEvent),
    Key(KeyEvent),
    Resize { width: i32, height: i32 },
    Frame { since: Duration },
}

/// The client view's interactive state, independent of Paint.
#[derive(Debug, Clone)]
pub struct ClientView {
    pub zoom: u16,
    pub camera: (f64, f64),
    pub view_size: (i32, i32),
    pub grid: bool,
    pub playing: bool,
    pub direction: Direction,
    pub place: Option<ClientPlace>,
    pub layer: Option<String>,
    pub gesture: ScrollZoom,
}

impl Default for ClientView {
    fn default() -> Self {
        Self {
            zoom: ZOOM_DEFAULT,
            camera: (0.0, 0.0),
            view_size: (320, 300),
            grid: false,
            playing: false,
            direction: Direction::Down,
            place: None,
            layer: None,
            gesture: ScrollZoom::new().scroll_zooms(true),
        }
    }
}

impl ClientView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Next zoom level above the current one.
    pub fn zoom_in_level(&self) -> u16 {
        ZOOM_LEVELS
            .iter()
            .copied()
            .find(|level| *level > self.zoom)
            .unwrap_or(ZOOM_MAX)
    }

    /// Next zoom level below the current one.
    pub fn zoom_out_level(&self) -> u16 {
        ZOOM_LEVELS
            .iter()
            .copied()
            .rev()
            .find(|level| *level < self.zoom)
            .unwrap_or(ZOOM_MIN)
    }

    /// Current zoom as displayed (`200%`).
    pub fn zoom_percent(&self) -> u16 {
        self.zoom
    }

    /// Scene camera for a viewport of `view_size` logical pixels.
    pub fn scene_camera(&self) -> Camera {
        Camera::at(self.camera.0, self.camera.1, self.zoom.max(1))
    }

    /// Placeholder scene until a subject is supplied (the map renderer fills
    /// this in once the sample place is loaded).
    pub fn scene(&self) -> Scene {
        let mut scene = Scene::new();
        scene.clear = Some(CLIENT_CLEAR);
        scene
    }
}

/// Builds the focusable client view viewport inside `parent` and forwards its
/// events to `callback`.
pub fn build_viewport<M: 'static + Send>(
    ui: &mut Ui<M>,
    parent: Handle<Panel>,
    source: AppBitmapSource,
    callback: Arc<dyn Fn(ClientViewEvent) -> M>,
) -> Handle<Viewport<M, SceneViewport>> {
    let mouse = callback.clone();
    let keys = callback.clone();
    let resize = callback.clone();
    let frame = callback;
    ui.add(
        parent,
        Viewport::new(SceneViewport::new(source))
            .focusable(true)
            .accessible_name("Client View")
            .bounds(0, 0, 320, 300)
            .on_mouse(move |event| Some(mouse(ClientViewEvent::Mouse(event))))
            .on_key(move |event| Some(keys(ClientViewEvent::Key(event.clone()))))
            .on_resize(move |size| {
                resize(ClientViewEvent::Resize {
                    width: size.width,
                    height: size.height,
                })
            })
            .on_frame(move |since| frame(ClientViewEvent::Frame { since })),
    )
}
