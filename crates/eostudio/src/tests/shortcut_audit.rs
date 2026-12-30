//! Shortcut audits: every shortcut uses the platform command modifier (Ctrl+Tab and
//! Ctrl+Space excepted), no two actions in one context share a shortcut on either platform,
//! and UI text names the platform's key instead of hard-coding Ctrl.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use bevel::{Key, Modifiers, Shortcut};

use crate::msg::{GuiToolAction, Msg};

fn command_modifiers_for(macos: bool) -> Modifiers {
    if macos {
        Modifiers {
            logo: true,
            ..Modifiers::NONE
        }
    } else {
        Modifiers::CTRL
    }
}

/// The shortcut as it would be built on `macos` or elsewhere.
///
/// The production shortcuts are built for this build's platform; switching their command
/// modifier lets the duplicate checks run for both platforms on one machine. Ctrl+Tab and
/// Ctrl+Space stay raw Ctrl everywhere; Redo is the one shortcut with a different key.
fn shortcut_for_platform(shortcut: Shortcut, macos: bool) -> Shortcut {
    let mut modifiers = shortcut.modifiers;
    let raw_ctrl =
        modifiers.ctrl && !modifiers.logo && matches!(shortcut.key, Key::Tab | Key::Space);
    if macos {
        if modifiers.ctrl && !modifiers.logo && !raw_ctrl {
            modifiers.ctrl = false;
            modifiers.logo = true;
        }
    } else if modifiers.logo {
        modifiers.logo = false;
        modifiers.ctrl = true;
    }
    Shortcut::new(shortcut.key, modifiers)
}

fn redo_for_platform(macos: bool) -> Shortcut {
    let mut modifiers = command_modifiers_for(macos);
    if macos {
        modifiers.shift = true;
        Shortcut::new(Key::Char('z'), modifiers)
    } else {
        Shortcut::new(Key::Char('y'), modifiers)
    }
}

#[derive(Clone, Debug)]
struct Binding {
    context: &'static str,
    label: String,
    shortcut: Shortcut,
}

fn collect_menu_bindings(
    menu: &bevel::Menu<Msg>,
    context: &'static str,
    prefix: &str,
    out: &mut Vec<Binding>,
) {
    for item in menu.items() {
        if item.is_separator() {
            continue;
        }
        let caption = item.caption().replace('&', "");
        let label = if prefix.is_empty() {
            caption
        } else {
            format!("{prefix} > {caption}")
        };
        if let Some(shortcut) = item.shortcut_value() {
            out.push(Binding {
                context,
                label: label.clone(),
                shortcut,
            });
        }
        if let Some(submenu) = item.submenu() {
            collect_menu_bindings(submenu, context, &label, out);
        }
    }
}

fn binding(context: &'static str, label: &str, shortcut: Shortcut) -> Binding {
    Binding {
        context,
        label: label.to_owned(),
        shortcut,
    }
}

fn all_bindings() -> Vec<Binding> {
    let mut bindings = Vec::new();
    let menu = crate::shell::menus::main_menu(&[], &[]);
    collect_menu_bindings(&menu, "main menu", "", &mut bindings);

    for action in GuiToolAction::ALL {
        if let Some(shortcut) = crate::shortcuts::gui_tool_shortcut(*action) {
            bindings.push(binding(
                "designer context menu",
                &format!("{action:?}"),
                shortcut,
            ));
        }
    }

    // Map tile context menu.
    for (label, shortcut) in [
        ("Cut", Shortcut::command('x')),
        ("Copy", Shortcut::command('c')),
        ("Paste", Shortcut::command('v')),
        ("Delete", Shortcut::key(Key::Delete)),
        ("Mirror Left-Right", crate::shortcuts::mirror_left_right()),
        ("Mirror Top-Bottom", crate::shortcuts::mirror_top_bottom()),
    ] {
        bindings.push(binding("map context menu", label, shortcut));
    }

    // Project tree context menu.
    for (label, shortcut) in [
        ("New", Shortcut::command('n')),
        ("Open", Shortcut::key(Key::Enter)),
        ("Delete", Shortcut::key(Key::Delete)),
        ("Rename", Shortcut::key(Key::F(2))),
        ("Try It", Shortcut::key(Key::F(5))),
    ] {
        bindings.push(binding("project tree context menu", label, shortcut));
    }

    // Quest reference context menu.
    for (label, shortcut) in [
        ("Open", Shortcut::key(Key::F(12))),
        ("Change", crate::shortcuts::command_key(Key::Enter)),
        (
            "Find References",
            Shortcut::new(Key::F(12), Modifiers::SHIFT),
        ),
        ("Rename State", Shortcut::key(Key::F(2))),
    ] {
        bindings.push(binding("quest context menu", label, shortcut));
    }

    bindings
}

#[test]
fn every_shortcut_is_listed_and_no_context_has_duplicates_on_either_platform() {
    let bindings = all_bindings();
    assert!(
        bindings.len() >= 45,
        "the shortcut inventory lists every menu and context action: {} entries",
        bindings.len()
    );

    for macos in [false, true] {
        let mut by_context: HashMap<&'static str, Vec<(String, Shortcut)>> = HashMap::new();
        for entry in &bindings {
            let shortcut = if entry.label.ends_with("Redo") {
                redo_for_platform(macos)
            } else {
                shortcut_for_platform(entry.shortcut, macos)
            };
            by_context
                .entry(entry.context)
                .or_default()
                .push((entry.label.clone(), shortcut));
        }
        for (context, entries) in by_context {
            let mut seen: HashMap<Shortcut, String> = HashMap::new();
            for (label, shortcut) in entries {
                if let Some(first) = seen.insert(shortcut, label.clone()) {
                    panic!(
                        "{context} has duplicate shortcut {shortcut}: {first} and {label} ({})",
                        if macos { "macOS" } else { "Windows/Linux" }
                    );
                }
            }
        }
    }
}

/// Raw Ctrl is allowed only for Ctrl+Tab / Ctrl+Space (which stay raw on macOS too).
#[test]
fn raw_ctrl_shortcuts_stay_within_the_allowlist() {
    const ALLOWED_RAW_CTRL_FILES: &[&str] = &["shell/commands.rs", "shell/about.rs"];
    let mut sources = Vec::new();
    production_sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    for (relative, text) in &sources {
        assert_eq!(
            text.matches("Shortcut::ctrl").count(),
            0,
            "{relative} uses Shortcut::ctrl; use Shortcut::command or a raw-Ctrl allowlisted escape"
        );
        assert_eq!(
            text.matches("ctrl: true").count(),
            0,
            "{relative} sets ctrl: true; use Modifiers::command_modifier()"
        );
        let count = text.matches("Modifiers::CTRL").count();
        if count > 0 {
            assert!(
                ALLOWED_RAW_CTRL_FILES.contains(&relative.as_str()),
                "{relative} uses Modifiers::CTRL outside the raw-Ctrl allowlist"
            );
            for (index, _) in text.match_indices("Modifiers::CTRL") {
                let start = index.saturating_sub(220);
                let end = (index + 80).min(text.len());
                assert!(
                    text[start..end].contains("Key::Tab"),
                    "{relative} has Modifiers::CTRL not on Ctrl+Tab: {:?}",
                    &text[start..end]
                );
            }
        }
    }

    // Ctrl+Space is the one other raw Ctrl shortcut: the sheet frame grid toggle and the
    // memo completion key.
    let sheet = sources
        .iter()
        .find(|(relative, _)| relative == "gfx_sheet_doc.rs")
        .map(|(_, text)| text)
        .expect("sheet source");
    assert!(
        sheet.contains("if event.modifiers.ctrl {"),
        "the only raw Ctrl key test outside Ctrl+Tab is Ctrl+Space"
    );
}

/// UI strings name the platform key (Cmd on macOS, Ctrl elsewhere); only Ctrl+Space stays
/// literally Ctrl, and the command key's own name table names Ctrl.
#[test]
fn ui_strings_have_no_hard_coded_ctrl_outside_ctrl_space() {
    let mut sources = Vec::new();
    production_sources(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    for (relative, text) in &sources {
        for literal in string_literals(text) {
            if !literal.contains("Ctrl") {
                continue;
            }
            if relative == "shortcuts.rs" && literal == "Ctrl" {
                continue;
            }
            let without_allowed = literal.replace("Ctrl+Space", "");
            assert!(
                !without_allowed.contains("Ctrl"),
                "{relative} has a hard-coded Ctrl UI string: {literal:?}"
            );
        }
    }
}

#[test]
fn shortcut_text_names_the_platform_command_key() {
    let macos = cfg!(target_os = "macos");
    let command = if macos { "Cmd" } else { "Ctrl" };
    assert_eq!(
        bevel::Shortcut::command('s').to_string(),
        format!("{command}+S")
    );
    assert_eq!(
        crate::shortcuts::redo().to_string(),
        if macos {
            "Cmd+Shift+Z".to_owned()
        } else {
            "Ctrl+Y".to_owned()
        }
    );
    assert_eq!(
        crate::shortcuts::save_all().to_string(),
        if macos {
            "Cmd+Shift+S".to_owned()
        } else {
            "Shift+Ctrl+S".to_owned()
        }
    );
    assert_eq!(
        crate::shortcuts::command_plus("click"),
        format!("{command}+click")
    );
    assert_eq!(
        crate::shortcuts::gui_tool_shortcut(GuiToolAction::SameHeight)
            .expect("Same Height shortcut")
            .to_string(),
        if macos {
            "Cmd+Shift+G".to_owned()
        } else {
            "Shift+Ctrl+G".to_owned()
        }
    );
}

fn production_sources(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .expect("source directory")
        .map(|entry| entry.expect("source entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "tests") {
                continue;
            }
            production_sources(root, &path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let relative = path
                .strip_prefix(root)
                .expect("relative path")
                .to_string_lossy()
                .replace('\\', "/");
            let text = fs::read_to_string(&path).expect("source file");
            out.push((relative, text));
        }
    }
}

fn string_literals(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut literals = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            b'\'' => {
                // Skip a char literal; a lifetime has no closing quote soon after.
                let mut j = i + 1;
                if j < bytes.len() && bytes[j] == b'\\' {
                    j += 2;
                } else {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'\'' {
                    i = j + 1;
                } else {
                    i += 1;
                }
            }
            b'r' => {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] == b'#' {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'"' {
                    let hashes = j - (i + 1);
                    j += 1;
                    let mut content = String::new();
                    while j < bytes.len() {
                        if bytes[j] == b'"' {
                            let mut k = j + 1;
                            let mut seen = 0;
                            while seen < hashes && k < bytes.len() && bytes[k] == b'#' {
                                seen += 1;
                                k += 1;
                            }
                            if seen == hashes {
                                j = k;
                                break;
                            }
                        }
                        content.push(bytes[j] as char);
                        j += 1;
                    }
                    literals.push(content);
                    i = j;
                } else {
                    i += 1;
                }
            }
            b'"' => {
                i += 1;
                let mut content = String::new();
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => {
                            if let Some(&next) = bytes.get(i + 1) {
                                content.push(next as char);
                                i += 2;
                            } else {
                                i += 1;
                            }
                        }
                        b'"' => {
                            i += 1;
                            break;
                        }
                        b'\n' => {
                            content.push('\n');
                            i += 1;
                        }
                        other => {
                            content.push(other as char);
                            i += 1;
                        }
                    }
                }
                literals.push(content);
            }
            _ => i += 1,
        }
    }
    literals
}
