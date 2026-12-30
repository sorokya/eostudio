//! Platform shortcuts used in more than one place (menus, context menus and help).
//!
//! Plain editing and menu shortcuts are built with [`bevel::Shortcut::command`], which
//! uses Command on macOS and Ctrl on Windows and Linux. The helpers here do the same for
//! shifted, alternate and special keys, and centralise shortcuts shared by two menus.

use bevel::{Key, Modifiers, Shortcut};

use crate::msg::GuiToolAction;

/// The platform command key's name in UI text: `Cmd` on macOS, `Ctrl` elsewhere.
pub(crate) const fn command_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    }
}

/// `Cmd+keys` on macOS, `Ctrl+keys` elsewhere.
pub(crate) fn command_plus(keys: &str) -> String {
    format!("{}+{keys}", command_name())
}

/// `Cmd+Shift+keys` on macOS, `Shift+Ctrl+keys` elsewhere, matching `Shortcut`'s display.
pub(crate) fn command_shift_plus(keys: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("Cmd+Shift+{keys}")
    } else {
        format!("Shift+{}+{keys}", command_name())
    }
}

/// The compact shortcut list on the Welcome and Start pages.
pub(crate) fn start_page_shortcuts() -> [(String, &'static str); 8] {
    [
        (Shortcut::command('f').to_string(), "Find"),
        (Shortcut::command('p').to_string(), "Commands"),
        (Shortcut::command('s').to_string(), "Save"),
        (Shortcut::command('w').to_string(), "Close tab"),
        (Shortcut::key(Key::F(6)).to_string(), "Switch panes"),
        (Shortcut::key(Key::F(7)).to_string(), "Build"),
        (Shortcut::key(Key::F(8)).to_string(), "Next problem"),
        (Shortcut::key(Key::F(1)).to_string(), "Help"),
    ]
}

/// `key` with the platform command modifier.
pub(crate) fn command_key(key: Key) -> Shortcut {
    Shortcut::new(key, Modifiers::command_modifier())
}

/// `key` with the platform command modifier and Alt (Option on macOS).
pub(crate) fn command_alt_key(key: Key) -> Shortcut {
    let mut modifiers = Modifiers::command_modifier();
    modifiers.alt = true;
    Shortcut::new(key, modifiers)
}

/// A command-shifted letter or symbol (Command+Shift on macOS, Ctrl+Shift elsewhere).
pub(crate) fn command_shift(c: char) -> Shortcut {
    let mut modifiers = Modifiers::command_modifier();
    modifiers.shift = true;
    Shortcut::new(Key::Char(c.to_ascii_lowercase()), modifiers)
}

/// Redo: Command+Shift+Z on macOS, Ctrl+Y elsewhere.
pub(crate) fn redo() -> Shortcut {
    if cfg!(target_os = "macos") {
        command_shift('z')
    } else {
        Shortcut::command('y')
    }
}

pub(crate) fn save_all() -> Shortcut {
    command_shift('s')
}

pub(crate) fn mirror_left_right() -> Shortcut {
    command_shift('h')
}

pub(crate) fn mirror_top_bottom() -> Shortcut {
    command_shift('j')
}

pub(crate) fn insert_reference() -> Shortcut {
    command_shift('i')
}

pub(crate) fn go_to() -> Shortcut {
    Shortcut::command(',')
}

pub(crate) fn zoom_in() -> Shortcut {
    Shortcut::command('=')
}

pub(crate) fn zoom_out() -> Shortcut {
    Shortcut::command('-')
}

pub(crate) fn zoom_actual() -> Shortcut {
    Shortcut::command('0')
}

pub(crate) fn show_in_project_tree() -> Shortcut {
    command_shift('p')
}

pub(crate) fn reopen_closed_tab() -> Shortcut {
    command_shift('t')
}

pub(crate) fn split_editor() -> Shortcut {
    command_key(Key::Char('\\'))
}

pub(crate) fn close_split() -> Shortcut {
    command_shift('\\')
}

pub(crate) fn move_tab_to_other_group() -> Shortcut {
    command_alt_key(Key::Right)
}

/// The shortcut shown and handled for a GUI designer action, if it has one.
///
/// The main Format menu and the designer's context menu both use this table so they
/// cannot disagree. `Align Top` is `U` (Up) and `Same Height` is `G` (heiGht) because
/// `Command+Shift+T` reopens a closed tab, `Command+Shift+H` mirrors a map selection and
/// `Command+Shift+Q` logs out of macOS.
pub(crate) fn gui_tool_shortcut(action: GuiToolAction) -> Option<Shortcut> {
    use GuiToolAction as A;
    Some(match action {
        A::Cut => Shortcut::command('x'),
        A::Copy => Shortcut::command('c'),
        A::Paste => Shortcut::command('v'),
        A::Duplicate => Shortcut::command('d'),
        A::Delete => Shortcut::key(Key::Delete),
        A::AlignLeft => command_shift('l'),
        A::AlignCenter => command_shift('e'),
        A::AlignRight => command_shift('r'),
        A::AlignTop => command_shift('u'),
        A::AlignMiddle => command_shift('m'),
        A::AlignBottom => command_shift('b'),
        A::SameWidth => command_shift('w'),
        A::SameHeight => command_shift('g'),
        A::SameSize => command_shift('y'),
        A::SpaceAcross => command_shift('a'),
        A::SpaceDown => command_shift('d'),
        A::BringFront => command_shift(']'),
        A::SendBack => command_shift('['),
        A::SaveSelectionAsPart | A::ResetPart | A::ResetScreen => return None,
    })
}
