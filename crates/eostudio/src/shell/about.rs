//! The modest About and Help dialogs (Help menu, F1).

use bevel::{BorderStyle, Button, ColorRole, FormId, ImageView, Label, ModalResult, Ui};

use crate::art;
use crate::msg::{HelpMsg, Msg};

const ABOUT_WIDTH: i32 = 444;
const ABOUT_HEIGHT: i32 = 268;

/// Shows the modal About dialog with the app icon, version, description and credits.
pub fn show_about_dialog(ui: &mut Ui<Msg>, owner: FormId) {
    let width = ABOUT_WIDTH;
    let height = ABOUT_HEIGHT;
    let mut form = ui
        .form()
        .caption("About EO Studio")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|_| Msg::Help(HelpMsg::MessageBoxClosed));
    form.add(
        ImageView::new(art::app_icon())
            .auto_size(false)
            .bounds(16, 16, 32, 32),
    );
    form.add(
        Label::new(format!("EO Studio {}", env!("CARGO_PKG_VERSION")))
            .show_accel_char(false)
            .bold(true)
            .font_size(16)
            .bounds(60, 15, width - 72, 22),
    );
    form.add(
        Label::new("Source-controlled data studio for Endless Online")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(60, 38, width - 72, 16),
    );
    form.add(
        Label::new(
            "Edit items, NPCs, spells, maps, quests, graphics, client data and schemas in one \
             deterministic project, then validate and export to Vanilla, EOSERV or Deep \
             server files.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .bounds(16, 64, width - 32, 34),
    );
    form.add(
        Label::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
            .show_accel_char(false)
            .bounds(16, 106, width - 32, 16),
    );
    form.add(
        Label::new(format!("Licence: {}", env!("CARGO_PKG_LICENSE")))
            .show_accel_char(false)
            .bounds(16, 124, width - 32, 16),
    );
    form.add(
        Label::new(format!(
            "Built with the bevel UI toolkit {}.",
            bevel::VERSION
        ))
        .show_accel_char(false)
        .bounds(16, 142, width - 32, 16),
    );
    form.add(
        Label::new(
            "Icons, the UI toolkit and the data format readers are part of the EO Studio \
             project. Thanks to the Endless Online community.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .text_color(ColorRole::GrayText)
        .bounds(16, 166, width - 32, 32),
    );
    form.add(
        Button::new("&OK")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75, height - 30 - 23, 75, 23),
    );
}

const HELP_WIDTH: i32 = 520;
const HELP_HEIGHT: i32 = 707;

/// Shows the F1 Help summary: what the main areas do and the core shortcuts.
pub fn show_help_dialog(ui: &mut Ui<Msg>, owner: FormId) {
    let width = HELP_WIDTH;
    let height = HELP_HEIGHT;
    let mut form = ui
        .form()
        .caption("EO Studio Help")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|_| Msg::Help(HelpMsg::MessageBoxClosed));
    form.add(
        Label::new("Working in EO Studio")
            .show_accel_char(false)
            .bold(true)
            .font_size(14)
            .bounds(16, 14, width - 32, 20),
    );
    form.add(
        Label::new(
            "Open a project from the Welcome page, then single-click a record, map, quest, \
             graphic or client file in the Project tree to preview it, or double-click to \
             open it in a persistent tab. Changes stay in memory until you save the project; \
             undo and redo cover every edit.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .bounds(16, 40, width - 32, 46),
    );
    form.add(
        Label::new("Keyboard Shortcuts")
            .show_accel_char(false)
            .bold(true)
            .bounds(16, 94, width - 32, 16),
    );
    let shortcuts = [
        (
            "Ctrl+N",
            "New project (or a new record in the Project tree)",
        ),
        ("Ctrl+O", "Open project"),
        ("Ctrl+S / Ctrl+Shift+S", "Save project / save all"),
        ("Ctrl+F, F3, Shift+F3", "Find, find next, find previous"),
        (
            "Ctrl+P / Cmd+P",
            "Command palette: search and run any command",
        ),
        ("Ctrl+,", "Go to a record or map"),
        ("Ctrl+Z / Ctrl+Y", "Undo / redo"),
        ("Ctrl+W / Ctrl+F4", "Close the active document"),
        ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous document"),
        ("F6 / Shift+F6", "Next / previous pane"),
        (
            "Ctrl+A / Ctrl+Shift+H / Ctrl+Shift+J",
            "Select all map tiles / mirror selection left-right or top-bottom (graphics stay unflipped)",
        ),
        ("F7", "Build the project"),
        ("F8 / Shift+F8", "Next / previous problem"),
        ("F2", "Rename the selected item in the Project tree"),
        ("Ctrl+Enter", "Commit in the Git panel"),
        ("Ctrl+Shift+T", "Reopen the last closed tab"),
        (
            "Ctrl+Shift+L",
            "Show the active document in the Project tree",
        ),
        ("Tab / Shift+Tab", "Next / previous grid cell"),
        ("Enter", "Commit a grid cell and move down"),
        ("Ctrl+D / Insert", "Duplicate / insert blank grid rows"),
        ("Alt+Up / Alt+Down", "Move selected grid rows"),
        ("Delete", "Remove selected grid rows"),
        (
            "Esc",
            "Close a cell editor, restore an invalid cell, then leave",
        ),
        (
            "S/M/P/B/E/F/I/L/R",
            "Paint tools (Shift+R filled rectangle)",
        ),
        (
            "[ ]  + -  PgUp/PgDn",
            "Paint brush size, zoom, previous/next frame",
        ),
    ];
    let mut y = 116;
    for (keys, description) in shortcuts {
        form.add(
            Label::new(keys)
                .show_accel_char(false)
                .bold(true)
                .bounds(16, y, 190, 16),
        );
        form.add(
            Label::new(description)
                .show_accel_char(false)
                .bounds(210, y, width - 226, 16),
        );
        y += 19;
    }
    form.add(
        Label::new(
            "The bottom dock shows validation problems, build and import output, find results \
             and Git status. View > Reset Layout restores the default arrangement.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .text_color(ColorRole::GrayText)
        .bounds(16, y + 8, width - 32, 36),
    );
    form.add(
        Button::new("&Close")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 78, height - 30 - 23, 78, 23),
    );
}
