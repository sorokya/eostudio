//! The Welcome page shown in the central document area while no project is open: recent
//! projects (click to open), Open Project…, and the greyed future New/Import entries.

use std::path::PathBuf;

use bevel::{Bevel, Button, ColorRole, DockHost, DockPanel, Handle, Label, LinkLabel, Panel, Ui};

use crate::msg::{MenuMsg, Msg};
use crate::settings::RECENT_LIMIT;

/// Stable dock panel id of the welcome page.
pub const WELCOME_ID: &str = "welcome";

/// Adds the welcome document to `host` and returns its panel handle.
pub fn show_welcome(
    ui: &mut Ui<Msg>,
    host: Handle<DockHost<Msg>>,
    recent_projects: &[String],
) -> Handle<DockPanel> {
    let (panel, root) = ui.dock_document(
        host,
        DockPanel::new("Welcome").id(WELCOME_ID).closable(false),
        Panel::new().bevel_outer(Bevel::None),
    );
    ui.add(
        root,
        Label::new("EO Studio")
            .show_accel_char(false)
            .bold(true)
            .font_size(20)
            .bounds(32, 26, 300, 30),
    );
    ui.add(
        root,
        welcome_label(
            32,
            "Source-controlled data studio for Endless Online",
            57,
            false,
            true,
        ),
    );
    ui.add(
        root,
        Button::new("&Open Project\u{2026}")
            .bounds(32, 86, 136, 26)
            .on_click(Msg::Menu(MenuMsg::OpenProject)),
    );
    ui.add(root, welcome_label(32, "Recent projects", 128, true, false));

    let mut y = 150;
    if recent_projects.is_empty() {
        ui.add(
            root,
            welcome_label(32, "(No recent projects)", y, false, true),
        );
        y += 20;
    } else {
        for path in recent_projects.iter().take(RECENT_LIMIT) {
            let caption = shortened_path(path, 78);
            ui.add(
                root,
                LinkLabel::new(caption)
                    .bounds(32, y, 560, 18)
                    .hint(path.clone())
                    .on_click(Msg::Menu(MenuMsg::OpenRecent(PathBuf::from(path.clone())))),
            );
            y += 18;
        }
    }

    y += 12;
    ui.add(
        root,
        Button::new("&New Project\u{2026}")
            .enabled(false)
            .bounds(32, y, 132, 24),
    );
    ui.add(
        root,
        Button::new("&Import\u{2026}")
            .enabled(false)
            .bounds(176, y, 116, 24),
    );
    ui.add(
        root,
        welcome_label(304, "coming in a later milestone", y + 5, false, true),
    );
    panel
}

fn welcome_label(x: i32, caption: &str, y: i32, bold: bool, gray: bool) -> Label {
    let mut label = Label::new(caption)
        .show_accel_char(false)
        .bounds(x, y, 560 - (x - 32), 18);
    if bold {
        label = label.bold(true);
    }
    if gray {
        label = label.text_color(ColorRole::GrayText);
    }
    label
}

fn shortened_path(path: &str, max_chars: usize) -> String {
    let count = path.chars().count();
    if count <= max_chars {
        return path.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let tail: String = path.chars().skip(count - keep).collect();
    format!("\u{2026}{tail}")
}
