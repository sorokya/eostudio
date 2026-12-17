//! Shared document header strip: a padded top band with a bold title and muted
//! plain-language details, used by document editors that carry their own header.

use bevel::{Align, Anchors, Bevel, ColorRole, Handle, Label, Panel, Ui};

use crate::msg::Msg;

/// Height of the standard header strip (title + detail line).
pub const HEADER_HEIGHT: i32 = 48;

/// Handles to a shared document header's panel and labels.
#[derive(Debug, Clone, Copy)]
pub struct DocHeader {
    pub panel: Handle<Panel>,
    pub title: Handle<Label>,
    pub detail: Handle<Label>,
}

/// Add a shared document header strip to `root`. `height` lets a document put a
/// toolbar row under the title/detail lines inside the same padded band.
pub fn build(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    title: impl Into<String>,
    detail: impl Into<String>,
    height: i32,
) -> DocHeader {
    let panel = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 0, height),
    );
    let title = ui.add(
        panel,
        Label::new(title.into())
            .show_accel_char(false)
            .bold(true)
            .font_size(11)
            .auto_size(false)
            .anchors(Anchors::LEFT | Anchors::TOP | Anchors::RIGHT)
            .bounds(12, 6, 600, 19),
    );
    let detail = ui.add(
        panel,
        Label::new(detail.into())
            .show_accel_char(false)
            .auto_size(false)
            .text_color(ColorRole::GrayText)
            .anchors(Anchors::LEFT | Anchors::TOP | Anchors::RIGHT)
            .bounds(12, 26, 600, 15),
    );
    DocHeader {
        panel,
        title,
        detail,
    }
}

/// Standard-height header (title + one detail line).
pub fn build_default(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    title: impl Into<String>,
    detail: impl Into<String>,
) -> DocHeader {
    build(ui, root, title, detail, HEADER_HEIGHT)
}
