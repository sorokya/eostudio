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
        .client_size(width, height)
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

const HELP_WIDTH: i32 = 940;
const HELP_HEIGHT: i32 = 680;

/// A small "?" toolbar button that opens Help > Keyboard and Mouse.
pub fn help_button() -> Button<Msg> {
    Button::new("?")
        .accessible_name("Keyboard and Mouse")
        .hint("Keyboard and Mouse (F1)")
        .on_click(Msg::Help(HelpMsg::Help))
}

/// Shows the F1 Help dialog: what the main areas do, the keyboard shortcuts and the
/// mouse and key controls for each editor.
pub fn show_help_dialog(ui: &mut Ui<Msg>, owner: FormId) {
    let width = HELP_WIDTH;
    let height = HELP_HEIGHT;
    let mut form = ui
        .form()
        .caption("EO Studio Help")
        .client_size(width, height)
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
        .bounds(16, 38, width - 32, 40),
    );
    form.add(
        Label::new("Keyboard Shortcuts")
            .show_accel_char(false)
            .bold(true)
            .bounds(16, 88, 420, 16),
    );
    let shortcuts = [
        ("Ctrl+N", "New project or record"),
        ("Ctrl+O", "Open project"),
        ("Ctrl+S / Ctrl+Shift+S", "Save project / save all"),
        ("Ctrl+F, F3, Shift+F3", "Find, find next, find previous"),
        ("Ctrl+P / Cmd+P", "Search and run any command"),
        ("Ctrl+,", "Go to a record or map"),
        ("Ctrl+Z / Ctrl+Y", "Undo / redo"),
        ("Ctrl+W / Ctrl+F4", "Close the active document"),
        ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / previous document"),
        ("F6 / Shift+F6", "Next / previous pane"),
        (
            "Ctrl+A / Ctrl+Shift+H/J",
            "Select all map tiles / mirror selection",
        ),
        ("F7", "Build the project"),
        ("F8 / Shift+F8", "Next / previous problem"),
        ("F2", "Rename the item in the Project tree"),
        ("Ctrl+Enter", "Commit in the Git panel"),
        ("Ctrl+Shift+T", "Reopen the last closed tab"),
        ("Ctrl+Shift+L", "Show active document in the tree"),
        ("Tab / Shift+Tab", "Next / previous grid cell"),
        ("Enter", "Commit a grid cell and move down"),
        ("Ctrl+D / Insert", "Duplicate / insert blank grid rows"),
        ("Alt+Up / Alt+Down", "Move selected grid rows"),
        ("Delete", "Remove selected grid rows"),
        ("Esc", "Close a cell editor or leave the grid"),
    ];
    let mut y = 110;
    for (keys, description) in shortcuts {
        form.add(
            Label::new(keys)
                .show_accel_char(false)
                .bold(true)
                .bounds(16, y, 224, 16),
        );
        form.add(
            Label::new(description)
                .show_accel_char(false)
                .bounds(246, y, 262, 16),
        );
        y += 18;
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
        .bounds(16, 540, 480, 32),
    );

    form.add(
        Label::new("Keyboard and Mouse")
            .show_accel_char(false)
            .bold(true)
            .bounds(530, 88, 390, 16),
    );
    let editors = [
        (
            "Map Editor",
            "Right- or middle-drag pans; wheel zooms; B Brush, E Eraser, G Fill, I Eye Dropper, S Select; Alt+Left/Right history; Enter follows a warp.",
        ),
        (
            "Map Selection",
            "Drag to select; Ctrl+C/X/V copy, cut, paste; Delete clears; drag a handle to resize or the middle to move; Esc cancels.",
        ),
        (
            "Graphics Library",
            "Double-click opens an entry; Add, Replace, Remove and Export act on the selected \
             entry; Ctrl+C copies its picture, Ctrl+V pastes one; drop a PNG or BMP to add or \
             replace.",
        ),
        (
            "Paint Editor",
            "S Select, M Move, P Pencil, B Brush, E Eraser, F Fill, I Eye Dropper, L Line, R Rectangle; [ ] size; + - zoom; PgUp/PgDn frame.",
        ),
        (
            "Frame Grid",
            "Arrow keys move; Ctrl+click adds frames; Ctrl+wheel zooms; drop a PNG on a frame to replace it.",
        ),
        (
            "Quest Editor and Graph",
            "Ctrl+Space completes; F12 goes to a state; Shift+F12 finds references; F2 renames. On the graph drag to pan, + - zoom, 0 fits.",
        ),
        (
            "Formulas",
            "Ctrl+Space completes variables and functions; click a name to insert it; Ctrl+Z undoes one word at a time.",
        ),
        (
            "Client Strings",
            "Pick source and translation languages; Ctrl+Enter saves and moves to the next missing line; Ctrl+Z undoes by word.",
        ),
        (
            "Help Pages",
            "Insert Link picks a page by title; Title and Bold tag the line; Ctrl+Space completes tags; the preview follows the caret.",
        ),
        (
            "Schema Editor",
            "Add Field asks for label, name, type, reference, group and file layout; dropdown cells keep invalid values with the reason.",
        ),
    ];
    let mut y = 110;
    for (heading, body) in editors {
        form.add(
            Label::new(heading)
                .show_accel_char(false)
                .bold(true)
                .bounds(530, y, 390, 14),
        );
        form.add(
            Label::new(body)
                .show_accel_char(false)
                .word_wrap(true)
                .auto_size(false)
                .bounds(530, y + 15, 390, 28),
        );
        y += 48;
    }
    form.add(
        Label::new(
            "F1 opens this list in any editor. The status bar shows a short tip for whatever \
             is under the pointer.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .text_color(ColorRole::GrayText)
        .bounds(530, y + 6, 390, 32),
    );
    form.add(
        Button::new("&Close")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 78, height - 30 - 23, 78, 23),
    );
}
