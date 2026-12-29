//! bevel `ViewportRenderer` that draws a [`Scene`] (M4 R1b).
//!
//! The app sends a new scene with [`SceneViewport::set_scene`] through
//! `ui[viewport].renderer_mut()`. Instance encoding and atlas uploads run only
//! when the scene, camera or device scale changed; bevel itself calls
//! [`ViewportRenderer::render`] only when its viewport is dirty (first show,
//! resize, `renderer_mut` or `invalidate`), and animation is driven by the
//! app's `Viewport::animate` / `on_frame` message.

use std::time::Instant;

use bevel::wgpu;
use bevel::{ViewportCx, ViewportRenderer};

use crate::types::{BitmapSource, Camera, Scene};

use super::atlas::AtlasConfig;
use super::batch::{SpriteRenderer, TargetView};

/// A bevel `ViewportRenderer` holding the latest scene, camera and bitmap
/// source.
pub struct SceneViewport {
    renderer: SpriteRenderer,
    source: Box<dyn BitmapSource>,
    scene: Scene,
    camera: Camera,
    dirty: bool,
    prepared_scale: Option<u32>,
    prepared_frames: u64,
    /// Whether the viewport texture still needs a draw after the last prepare
    /// (or because a new texture was handed to us).
    needs_draw: bool,
    /// CPU time of the last `prepare` (atlas ensure + instance encoding/upload).
    last_prepare_ms: f64,
    /// CPU time of the last `draw` recording.
    last_draw_ms: f64,
}

impl SceneViewport {
    pub fn new(source: impl BitmapSource + 'static) -> Self {
        Self::with_config(AtlasConfig::default(), source)
    }

    pub fn with_config(config: AtlasConfig, source: impl BitmapSource + 'static) -> Self {
        Self {
            renderer: SpriteRenderer::with_config(config),
            source: Box::new(source),
            scene: Scene::new(),
            camera: Camera::identity(),
            dirty: true,
            prepared_scale: None,
            prepared_frames: 0,
            needs_draw: true,
            last_prepare_ms: 0.0,
            last_draw_ms: 0.0,
        }
    }

    /// Replaces the bitmap source; the next render re-uploads bitmaps.
    pub fn set_source(&mut self, source: impl BitmapSource + 'static) {
        self.source = Box::new(source);
        self.dirty = true;
    }

    /// Forgets the atlas texture for `bitmap` and marks the viewport dirty so
    /// the next render uploads its current pixels, even when the scene still
    /// references the same [`BitmapRef`](crate::BitmapRef).
    pub fn invalidate_bitmap(&mut self, bitmap: crate::BitmapRef) {
        self.renderer.atlas_mut().invalidate(bitmap);
        self.dirty = true;
    }

    /// Mutates the stored scene in place and marks the viewport dirty without
    /// replacing the whole scene.
    pub fn edit_scene(&mut self, edit: impl FnOnce(&mut Scene)) {
        edit(&mut self.scene);
        self.dirty = true;
    }

    /// Sets the scene and camera. An identical scene and camera leave the
    /// prepared GPU batches untouched.
    pub fn set_scene(&mut self, scene: Scene, camera: Camera) {
        if self.scene == scene && self.camera == camera {
            return;
        }
        self.scene = scene;
        self.camera = camera;
        self.dirty = true;
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn camera(&self) -> Camera {
        self.camera
    }

    pub fn renderer(&self) -> &SpriteRenderer {
        &self.renderer
    }

    /// Number of times the scene's instances were encoded and uploaded.
    pub fn prepared_frames(&self) -> u64 {
        self.prepared_frames
    }

    /// CPU time spent preparing the last frame in milliseconds.
    pub fn last_prepare_ms(&self) -> f64 {
        self.last_prepare_ms
    }

    /// CPU time spent recording the last draw in milliseconds.
    pub fn last_draw_ms(&self) -> f64 {
        self.last_draw_ms
    }
}

impl ViewportRenderer for SceneViewport {
    fn render(
        &mut self,
        cx: &ViewportCx<'_>,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
    ) {
        let scale = cx.scale.max(1);
        if self.dirty || self.prepared_scale != Some(scale) {
            let started = Instant::now();
            self.renderer.prepare(
                cx.device,
                cx.queue,
                &self.scene,
                self.camera,
                self.source.as_ref(),
                scale,
            );
            self.last_prepare_ms = started.elapsed().as_secs_f64() * 1000.0;
            self.dirty = false;
            self.prepared_scale = Some(scale);
            self.prepared_frames += 1;
            self.needs_draw = true;
        }
        // An animating viewport is offered every display frame; its texture
        // still holds the last scene when neither scene nor camera changed, so
        // only redraw after a prepare.
        if self.needs_draw {
            let started = Instant::now();
            self.renderer.draw(
                cx.device,
                cx.queue,
                encoder,
                TargetView {
                    view: target,
                    format: cx.format,
                    size: cx.size,
                },
            );
            self.last_draw_ms = started.elapsed().as_secs_f64() * 1000.0;
            self.needs_draw = false;
        }
    }
}
