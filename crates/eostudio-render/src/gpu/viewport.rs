//! bevel `ViewportRenderer` that draws a [`Scene`] (M4 R1b).
//!
//! The app sends a new scene with [`SceneViewport::set_scene`] through
//! `ui[viewport].renderer_mut()`. Instance encoding and atlas uploads run only
//! when the scene, camera or device scale changed; bevel itself calls
//! [`ViewportRenderer::render`] only when its viewport is dirty (first show,
//! resize, `renderer_mut` or `invalidate`), and animation is driven by the
//! app's `Viewport::animate` / `on_frame` message.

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
        }
    }

    /// Replaces the bitmap source; the next render re-uploads bitmaps.
    pub fn set_source(&mut self, source: impl BitmapSource + 'static) {
        self.source = Box::new(source);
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
            self.renderer.prepare(
                cx.device,
                cx.queue,
                &self.scene,
                self.camera,
                self.source.as_ref(),
                scale,
            );
            self.dirty = false;
            self.prepared_scale = Some(scale);
            self.prepared_frames += 1;
        }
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
    }
}
