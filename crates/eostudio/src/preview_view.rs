//! Shared pan/zoom state for scene preview viewports (r4-libraries 3).
//!
//! A preview's base camera fits the graphic in its viewport. User touchpad/pinch
//! navigation is an outer zoom around the pointer and a screen-pixel pan, so the fit
//! camera stays untouched and the interaction resets independently.

use bevel::{Modifiers, MouseKind, Point, ScrollZoom, ScrollZoomAction};
use eostudio_render::Camera;

#[derive(Debug, Clone)]
pub struct PreviewView {
    user_zoom: f64,
    pan_x: f64,
    pan_y: f64,
    gesture: ScrollZoom,
}

impl Default for PreviewView {
    fn default() -> Self {
        Self {
            user_zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            gesture: ScrollZoom::new(),
        }
    }
}

fn wheel_steps(lines: i32) -> i32 {
    if lines == 0 {
        return 0;
    }
    let count = (lines.abs() / 3).max(1);
    if lines > 0 { count } else { -count }
}

impl PreviewView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets user zoom and pan back to the fitted camera.
    pub fn reset(&mut self) {
        self.user_zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.gesture = ScrollZoom::new();
    }

    /// Feeds one mouse event. Returns whether the view changed.
    pub fn handle(
        &mut self,
        kind: MouseKind,
        modifiers: Modifiers,
        at: Point,
        base_zoom_percent: u16,
    ) -> bool {
        match kind {
            MouseKind::Wheel(lines) if lines != 0 => {
                if modifiers.ctrl {
                    self.zoom_at(wheel_steps(lines), at, base_zoom_percent);
                } else {
                    self.pan(0.0, -(lines as f64) * 24.0);
                }
                true
            }
            MouseKind::HorizontalWheel(lines) if lines != 0 => {
                self.pan((lines as f64) * 24.0, 0.0);
                true
            }
            MouseKind::WheelPixels { .. } | MouseKind::Zoom { .. } => {
                match self.gesture.handle(kind, modifiers) {
                    ScrollZoomAction::Zoom { steps } => {
                        self.zoom_at(steps, at, base_zoom_percent);
                        true
                    }
                    ScrollZoomAction::Pan { x, y } => {
                        self.pan(x, y);
                        true
                    }
                    ScrollZoomAction::None => false,
                }
            }
            _ => false,
        }
    }

    pub fn pan(&mut self, x: f64, y: f64) {
        // Positive smooth scroll x (right) reveals content to the right, moving the
        // content left; positive y (away from the user) reveals content above, moving
        // it down.
        self.pan_x -= x;
        self.pan_y += y;
    }

    pub fn zoom_at(&mut self, steps: i32, at: Point, base_zoom_percent: u16) {
        if steps == 0 {
            return;
        }
        let base_scale = f64::from(base_zoom_percent.max(1)) / 100.0;
        let old_scale = base_scale * self.user_zoom;
        let factor = 1.25_f64.powi(steps);
        let new_user = (self.user_zoom * factor).clamp(0.05, 32.0);
        let new_scale = base_scale * new_user;
        let ratio = new_scale / old_scale.max(f64::EPSILON);
        self.pan_x = f64::from(at.x) - (f64::from(at.x) - self.pan_x) * ratio;
        self.pan_y = f64::from(at.y) - (f64::from(at.y) - self.pan_y) * ratio;
        self.user_zoom = new_user;
    }

    /// The camera to render the scene with, combining the fitted base camera and the
    /// user's zoom and pan.
    pub fn apply(&self, base: Camera) -> Camera {
        let effective_zoom = (f64::from(base.zoom_percent()) * self.user_zoom)
            .round()
            .clamp(1.0, 3200.0) as u16;
        let scale = f64::from(effective_zoom.max(1)) / 100.0;
        Camera::at(
            base.x - self.pan_x / scale,
            base.y - self.pan_y / scale,
            effective_zoom,
        )
    }
}
