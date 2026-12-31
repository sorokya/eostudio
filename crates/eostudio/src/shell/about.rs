//! The modest About and Help dialogs (Help menu, F1).

use bevel::{BorderStyle, Button, ColorRole, FormId, ImageView, Label, ModalResult, ScrollBox, Ui};

use crate::art;
use crate::msg::{HelpMsg, Msg};

const ABOUT_WIDTH: i32 = 444;
const ABOUT_HEIGHT: i32 = 296;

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
        ImageView::new(art::app_icon_64())
            .auto_size(false)
            .bounds(16, 16, 64, 64),
    );
    form.add(
        Label::new(format!("EO Studio {}", env!("CARGO_PKG_VERSION")))
            .show_accel_char(false)
            .bold(true)
            .font_size(16)
            .bounds(92, 17, width - 104, 22),
    );
    form.add(
        Label::new("Source-controlled data studio for Endless Online")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(92, 42, width - 104, 16),
    );
    form.add(
        Label::new(
            "Edit items, NPCs, spells, maps, quests, graphics, client data and schemas in one \
             deterministic project, then validate and export to Vanilla, EOSERV, Deep or \
             REOSERV server files.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .bounds(16, 92, width - 32, 46),
    );
    form.add(
        Label::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
            .show_accel_char(false)
            .bounds(16, 148, width - 32, 16),
    );
    form.add(
        Label::new(format!("License: {}", env!("CARGO_PKG_LICENSE")))
            .show_accel_char(false)
            .bounds(16, 168, width - 32, 16),
    );
    form.add(
        Label::new(format!(
            "Built with the bevel UI toolkit {}.",
            bevel::VERSION
        ))
        .show_accel_char(false)
        .bounds(16, 188, width - 32, 16),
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
        .bounds(16, 214, width - 32, 36),
    );
    form.add(
        Button::new("&OK")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 75, height - 35, 75, 23),
    );
}

const HELP_WIDTH: i32 = 940;
const HELP_HEIGHT: i32 = 700;

/// A small "?" toolbar button that opens Help > Keyboard and Mouse.
pub fn help_button() -> Button<Msg> {
    Button::new("?")
        .with_accessible_name("Keyboard and Mouse")
        .with_hint("Keyboard and Mouse (F1)")
        .on_click(Msg::Help(HelpMsg::Help))
}

/// Wraps `text` into lines no wider than `width` using the current UI font.
fn wrapped_line_count(ui: &Ui<Msg>, text: &str, width: i32) -> i32 {
    let mut lines = 1;
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && ui.text_size(&candidate, false).width > width {
            lines += 1;
            current = word.to_owned();
        } else {
            current = candidate;
        }
    }
    lines
}

/// Shows the F1 Help dialog: what the main areas do, the keyboard shortcuts and the
/// mouse and key controls for each editor.
pub fn show_help_dialog(ui: &mut Ui<Msg>, owner: FormId) {
    let width = HELP_WIDTH;
    let height = HELP_HEIGHT;
    // Leave room for the vertical scroll bar: labels stay 16 px clear of
    // the scroll box's right edge so no horizontal scroll bar appears.
    let content_width = width - 48;
    let right_width = width - 530 - 24;
    let line_h = ui.text_size("Ag", false).height.max(12) + 2;
    let shortcut_row = line_h + 4;
    let license_x = 16;
    let license_width = (width - 32 - 16).max(200);
    let license_layout: Vec<(&str, i32, &str, i32)> = crate::fonts::LICENSES
        .iter()
        .map(|(heading, text)| {
            let heading_h = wrapped_line_count(ui, heading, license_width) * line_h + 4;
            let line_count: i32 = text
                .lines()
                .map(|line| wrapped_line_count(ui, line, license_width).max(1))
                .sum();
            let text_height = (line_count + 1) * line_h + 8;
            (*heading, heading_h, *text, text_height)
        })
        .collect();
    let cmd = crate::shortcuts::command_name();
    let editors: Vec<(&str, String)> = vec![
        (
            "Map Editor",
            "Right- or middle-drag pans; wheel zooms; B Brush, E Eraser, G Fill, I Eye Dropper, S Select; Alt+Left/Right history; Enter follows a warp.".to_owned(),
        ),
        (
            "Map Selection",
            format!(
                "Drag to select; {cmd}+C/X/V copy, cut, paste; Delete clears; drag a handle to resize or the middle to move; Esc cancels."
            ),
        ),
        (
            "Graphics Library",
            format!(
                "Double-click opens an entry; Add, Replace, Remove and Export act on the selected \
                 entry; {cmd}+C copies its picture, {cmd}+V pastes one; drop a PNG or BMP to add or \
                 replace."
            ),
        ),
        (
            "Paint Editor",
            "S Select, M Move, P Pencil, B Brush, E Eraser, F Fill, I Eye Dropper, L Line, R Rectangle, Shift+R Filled Rectangle; [ ] size; + - zoom; 0 fit; PgUp/PgDn frame.".to_owned(),
        ),
        (
            "Frame Grid",
            format!(
                "Arrow keys move; Shift+click selects a range; {cmd}+click toggles frames; {cmd}+A selects all; {cmd}+wheel zooms; drop a PNG on a frame to replace it."
            ),
        ),
        (
            "Quest Editor and Graph",
            format!(
                "{cmd}+click a state name to jump to it (a definition lists its references); right-click for commands; Ctrl+Space completes; F12 opens a reference; Shift+F12 finds references; F2 renames the state; {cmd}+Enter changes the reference; {cmd}+. offers quick fixes; {insert} inserts a reference. On the graph, drag pans, + - zoom and 0 fits.",
                insert = crate::shortcuts::insert_reference(),
            ),
        ),
        (
            "Formulas",
            format!(
                "Ctrl+Space completes variables and functions; click a name to insert it; {cmd}+Z undoes one word at a time."
            ),
        ),
        (
            "Client Strings",
            format!(
                "Pick source and translation languages; {cmd}+Enter saves and moves to the next missing line; {cmd}+Z undoes by word."
            ),
        ),
        (
            "Help Pages",
            "Insert Link picks a page by title; Title and Bold tag the line; Ctrl+Space completes tags; the preview follows the caret.".to_owned(),
        ),
        (
            "Schema Editor",
            "Add Field asks for label, name, type, reference, group and file layout; dropdown cells keep invalid values with the reason.".to_owned(),
        ),
    ];
    let editor_layout: Vec<(&str, String, i32)> = editors
        .into_iter()
        .map(|(heading, body)| {
            let lines = wrapped_line_count(ui, &body, right_width).max(1);
            (heading, body, lines * line_h)
        })
        .collect();
    let mut form = ui
        .form()
        .caption("EO Studio Help")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|_| Msg::Help(HelpMsg::MessageBoxClosed));
    let content = form.add(ScrollBox::new().bounds(0, 0, width, height - 56));
    form.add_to(
        content,
        Label::new("Working in EO Studio")
            .show_accel_char(false)
            .bold(true)
            .font_size(14)
            .bounds(16, 12, content_width, 20),
    );
    form.add_to(
        content,
        Label::new(
            "Open a project from the Welcome page, then single-click a record, map, quest, \
             graphic or client file in the Project tree to preview it, or double-click to \
             open it in a persistent tab. Changes stay in memory until you save the project; \
             undo and redo cover every edit.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .bounds(16, 36, content_width, 40),
    );
    form.add_to(
        content,
        Label::new("Keyboard Shortcuts")
            .show_accel_char(false)
            .bold(true)
            .bounds(16, 86, 420, line_h + 2),
    );
    let shortcuts = [
        (
            bevel::Shortcut::command('n').to_string(),
            "New project or record",
        ),
        (bevel::Shortcut::command('o').to_string(), "Open project"),
        (
            format!(
                "{} / {}",
                bevel::Shortcut::command('s'),
                crate::shortcuts::save_all()
            ),
            "Save project / save all",
        ),
        (
            format!(
                "{}, {}, {}",
                bevel::Shortcut::command('f'),
                bevel::Shortcut::key(bevel::Key::F(3)),
                bevel::Shortcut::new(bevel::Key::F(3), bevel::Modifiers::SHIFT)
            ),
            "Find, find next, find previous",
        ),
        (
            bevel::Shortcut::command('p').to_string(),
            "Search and run any command",
        ),
        (
            crate::shortcuts::go_to().to_string(),
            "Go to a record or map",
        ),
        (
            format!(
                "{} / {}",
                bevel::Shortcut::command('z'),
                crate::shortcuts::redo()
            ),
            "Undo / redo",
        ),
        (
            format!(
                "{} / {}",
                bevel::Shortcut::command('w'),
                crate::shortcuts::command_key(bevel::Key::F(4))
            ),
            "Close the active document",
        ),
        (
            format!(
                "{} / {}",
                bevel::Shortcut::new(bevel::Key::Tab, bevel::Modifiers::CTRL),
                bevel::Shortcut::new(
                    bevel::Key::Tab,
                    bevel::Modifiers {
                        shift: true,
                        ..bevel::Modifiers::CTRL
                    }
                )
            ),
            "Next / previous document",
        ),
        ("F6 / Shift+F6".to_owned(), "Next / previous pane"),
        (
            format!(
                "{} / {}",
                bevel::Shortcut::command('a'),
                crate::shortcuts::command_shift_plus("H/J")
            ),
            "Select all map tiles / mirror selection",
        ),
        ("F5".to_owned(), "Try It for the open Interface screen"),
        ("F7".to_owned(), "Build the project"),
        ("F8 / Shift+F8".to_owned(), "Next / previous problem"),
        ("F2".to_owned(), "Rename the item in the Project tree"),
        (
            crate::shortcuts::command_key(bevel::Key::Enter).to_string(),
            "Commit in the Git panel",
        ),
        (
            crate::shortcuts::reopen_closed_tab().to_string(),
            "Reopen the last closed tab",
        ),
        (
            crate::shortcuts::show_in_project_tree().to_string(),
            "Show active document in the tree",
        ),
        ("Tab / Shift+Tab".to_owned(), "Next / previous grid cell"),
        ("Enter".to_owned(), "Commit a grid cell and move down"),
        (
            format!("{} / Insert", bevel::Shortcut::command('d')),
            "Duplicate / insert blank grid rows",
        ),
        ("Alt+Up / Alt+Down".to_owned(), "Move selected grid rows"),
        ("Delete".to_owned(), "Remove selected grid rows"),
        ("Esc".to_owned(), "Close a cell editor or leave the grid"),
    ];
    let mut y = 110;
    for (keys, description) in shortcuts {
        form.add_to(
            content,
            Label::new(keys)
                .show_accel_char(false)
                .bold(true)
                .bounds(16, y, 224, line_h + 2),
        );
        form.add_to(
            content,
            Label::new(description)
                .show_accel_char(false)
                .bounds(246, y, 262, line_h + 2),
        );
        y += shortcut_row;
    }
    form.add_to(
        content,
        Label::new(
            "The bottom dock shows validation problems, build and import output, find results \
             and Git status. View > Reset Layout restores the default arrangement.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .text_color(ColorRole::GrayText)
        .bounds(16, y + 12, 480, 32),
    );
    let left_bottom = y + 12 + 32;

    form.add_to(
        content,
        Label::new("Keyboard and Mouse")
            .show_accel_char(false)
            .bold(true)
            .bounds(530, 86, right_width, line_h + 2),
    );
    let mut y = 110;
    for (heading, body, body_h) in editor_layout {
        form.add_to(
            content,
            Label::new(heading)
                .show_accel_char(false)
                .bold(true)
                .bounds(530, y, right_width, line_h + 2),
        );
        form.add_to(
            content,
            Label::new(body)
                .show_accel_char(false)
                .word_wrap(true)
                .auto_size(false)
                .bounds(530, y + line_h + 1, right_width, body_h),
        );
        y += line_h + 1 + body_h + 8;
    }
    form.add_to(
        content,
        Label::new(
            "F1 opens this list in any editor. The status bar shows a short tip for whatever \
             is under the pointer.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .text_color(ColorRole::GrayText)
        .bounds(530, y + 6, right_width, 32),
    );
    let right_bottom = y + 6 + 32;
    let mut license_y = left_bottom.max(right_bottom) + 20;
    form.add_to(
        content,
        Label::new("Font Licenses")
            .show_accel_char(false)
            .bold(true)
            .font_size(12)
            .bounds(license_x, license_y, license_width, 20),
    );
    license_y += 26;
    form.add_to(
        content,
        Label::new(
            "The bundled UI faces are separate works under the licenses below; \
             bevel and EO Studio's own code remain MIT licensed.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .auto_size(false)
        .text_color(ColorRole::GrayText)
        .bounds(license_x, license_y, license_width, 32),
    );
    license_y += 40;
    for (heading, heading_h, text, text_height) in &license_layout {
        form.add_to(
            content,
            Label::new(*heading)
                .show_accel_char(false)
                .bold(true)
                .word_wrap(true)
                .auto_size(false)
                .bounds(license_x, license_y, license_width, *heading_h),
        );
        license_y += *heading_h + 4;
        form.add_to(
            content,
            Label::new(*text)
                .show_accel_char(false)
                .word_wrap(true)
                .auto_size(false)
                .bounds(license_x, license_y, license_width, *text_height),
        );
        license_y += *text_height + 16;
    }
    form.add(
        Button::new("&Close")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 78, height - 35, 78, 23),
    );
}
