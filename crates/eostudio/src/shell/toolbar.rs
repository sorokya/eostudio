//! The main toolbar (Open, Save, Undo, Redo).

use bevel::{Handle, ImageList, ToolBar, ToolButton, Ui};

use crate::art::icon;
use crate::msg::{MenuMsg, Msg};

pub const SAVE: usize = 1;
pub const UNDO: usize = 2;
pub const REDO: usize = 3;

/// Builds the main toolbar.
pub fn build(images: ImageList) -> ToolBar<Msg> {
    ToolBar::new()
        .flat(true)
        .images(images)
        .button(
            ToolButton::new("Open")
                .image(icon::OPEN)
                .hint("Open Project (Ctrl+O)")
                .on_click(|| Msg::Menu(MenuMsg::OpenProject)),
        )
        .button(
            ToolButton::new("Save")
                .image(icon::SAVE)
                .enabled(false)
                .hint("Save Project (Ctrl+S)")
                .on_click(|| Msg::Menu(MenuMsg::Save)),
        )
        .button(
            ToolButton::new("Undo")
                .image(icon::UNDO)
                .enabled(false)
                .hint("Undo (Ctrl+Z)")
                .on_click(|| Msg::Menu(MenuMsg::Undo)),
        )
        .button(
            ToolButton::new("Redo")
                .image(icon::REDO)
                .enabled(false)
                .hint("Redo (Ctrl+Y)")
                .on_click(|| Msg::Menu(MenuMsg::Redo)),
        )
}

/// Enables Save (and later Undo/Redo) according to whether a project is open.
pub fn set_enabled(ui: &mut Ui<Msg>, toolbar: Handle<ToolBar<Msg>>, has_project: bool) {
    ui[toolbar].set_button_enabled(SAVE, has_project);
    ui[toolbar].set_button_enabled(UNDO, false);
    ui[toolbar].set_button_enabled(REDO, false);
}
