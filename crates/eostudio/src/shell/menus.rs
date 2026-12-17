//! Main menu construction, dynamic submenus and command enabling.

use std::path::PathBuf;

use bevel::{FormId, Menu, MenuItem, Modifiers, Shortcut, Ui};

use crate::art::icon;
use crate::documents::DocKey;
use crate::msg::{DocumentMsg, HelpMsg, MenuMsg, Msg, PanelKind, ViewMsg};

/// Top-level menu bar indices.
pub mod bar {
    pub const FILE: usize = 0;
    pub const EDIT: usize = 1;
    pub const VIEW: usize = 2;
    pub const PROJECT: usize = 3;
    pub const GIT: usize = 5;
    pub const TOOLS: usize = 6;
    pub const WINDOW: usize = 7;
}

/// Git submenu item indices (separators count).
pub mod git {
    pub const COMMIT: usize = 0;
    pub const PULL: usize = 1;
    pub const PUSH: usize = 2;
    pub const FETCH: usize = 3;
    pub const SWITCH: usize = 4;
    pub const NEW_BRANCH: usize = 5;
    pub const HISTORY: usize = 6;
    pub const INITIALIZE: usize = 8;
}

/// File submenu item indices (separators count).
pub mod file {
    pub const RECENT: usize = 2;
    pub const SAVE: usize = 4;
    pub const CLOSE_PROJECT: usize = 5;
}

/// Edit submenu item indices.
pub mod edit {
    pub const UNDO: usize = 0;
    pub const REDO: usize = 1;
    pub const FIND: usize = 7;
    pub const FIND_NEXT: usize = 8;
    pub const FIND_PREVIOUS: usize = 9;
    pub const GOTO: usize = 11;
}

/// View submenu item indices.
pub mod view {
    pub const PROJECT: usize = 0;
    pub const PROBLEMS: usize = 1;
    pub const OUTPUT: usize = 2;
    pub const ZOOM_IN: usize = 6;
    pub const ZOOM_OUT: usize = 7;
    pub const ACTUAL_SIZE: usize = 8;
    pub const ISO_GRID: usize = 10;
    pub const SPECS_LAYER: usize = 11;
}

/// Project submenu item indices.
pub mod project {
    pub const VALIDATE: usize = 0;
}

/// Tools submenu item indices.
pub mod tools {
    pub const COMBAT_SIMULATOR: usize = 0;
}

fn disabled_item(caption: &str, message: MenuMsg) -> MenuItem<Msg> {
    MenuItem::new(caption)
        .enabled(false)
        .on_click(Msg::Menu(message))
}

fn disabled_submenu(caption: &str, menu: Menu<Msg>) -> MenuItem<Msg> {
    let mut item = MenuItem::new(caption).enabled(false);
    item.set_submenu(menu);
    item
}

fn item(caption: &str, message: Msg) -> MenuItem<Msg> {
    MenuItem::new(caption).on_click(message)
}

/// Escapes `&` so a path or record name is not taken as a menu mnemonic.
pub fn escape_mnemonic(text: &str) -> String {
    text.replace('&', "&&")
}

/// The Recent Projects submenu for `entries`.
pub fn recent_menu(entries: &[String]) -> Menu<Msg> {
    let mut menu = Menu::new();
    if entries.is_empty() {
        menu = menu.item(MenuItem::new("(No recent projects)").enabled(false));
    } else {
        for entry in entries {
            menu = menu.item(
                MenuItem::new(escape_mnemonic(entry))
                    .on_click(Msg::Menu(MenuMsg::OpenRecent(PathBuf::from(entry)))),
            );
        }
    }
    menu
}

/// The Window submenu with the open document list.
pub fn window_menu(documents: &[(DocKey, String)]) -> Menu<Msg> {
    let mut menu = Menu::new().item(item(
        "&Close All Documents",
        Msg::Document(DocumentMsg::CloseAll),
    ));
    menu = menu.separator();
    if documents.is_empty() {
        return menu.item(MenuItem::new("(No open documents)").enabled(false));
    }
    for (key, title) in documents {
        menu = menu.item(
            MenuItem::new(escape_mnemonic(title))
                .on_click(Msg::Document(DocumentMsg::Activate(key.clone()))),
        );
    }
    menu
}

/// Builds the main menu bar.
pub fn main_menu(recent_projects: &[String], documents: &[(DocKey, String)]) -> Menu<Msg> {
    let unavailable = |label: &'static str, message: MenuMsg| disabled_item(label, message);
    Menu::new()
        .submenu(
            "&File",
            Menu::new()
                .item(unavailable("&New Project...", MenuMsg::NewProject))
                .item(
                    MenuItem::new("&Open Project...")
                        .image(icon::OPEN)
                        .shortcut(Shortcut::command('o'))
                        .on_click(Msg::Menu(MenuMsg::OpenProject)),
                )
                .submenu("Recent &Projects", recent_menu(recent_projects))
                .separator()
                .item(
                    MenuItem::new("&Save")
                        .image(icon::SAVE)
                        .shortcut(Shortcut::command('s'))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::Save)),
                )
                .item(
                    MenuItem::new("&Close Project")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::CloseProject)),
                )
                .separator()
                .item(item("E&xit", Msg::Menu(MenuMsg::Exit))),
        )
        .submenu(
            "&Edit",
            Menu::new()
                .item(
                    MenuItem::new("&Undo")
                        .image(icon::UNDO)
                        .shortcut(Shortcut::command('z'))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::Undo)),
                )
                .item(
                    MenuItem::new("&Redo")
                        .image(icon::REDO)
                        .shortcut(Shortcut::new(bevel::Key::Char('y'), Modifiers::CTRL))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::Redo)),
                )
                .separator()
                .item(disabled_item("Cu&t", MenuMsg::Cut).shortcut(Shortcut::command('x')))
                .item(disabled_item("&Copy", MenuMsg::Copy).shortcut(Shortcut::command('c')))
                .item(disabled_item("&Paste", MenuMsg::Paste).shortcut(Shortcut::command('v')))
                .separator()
                .item(
                    MenuItem::new("&Find...")
                        .shortcut(Shortcut::command('f'))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::Find)),
                )
                .item(
                    MenuItem::new("Find &Next")
                        .shortcut(Shortcut::new(bevel::Key::F(3), Modifiers::NONE))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::FindNext)),
                )
                .item(
                    MenuItem::new("Find &Previous")
                        .shortcut(Shortcut::new(bevel::Key::F(3), Modifiers::SHIFT))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::FindPrevious)),
                )
                .separator()
                .item(
                    MenuItem::new("&Go to\u{2026}")
                        .shortcut(Shortcut::ctrl(','))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GoTo)),
                ),
        )
        .submenu(
            "&View",
            Menu::new()
                .item(
                    MenuItem::new("&Project")
                        .checked(true)
                        .on_click(Msg::View(ViewMsg::TogglePanel(PanelKind::Project))),
                )
                .item(
                    MenuItem::new("Pro&blems")
                        .checked(true)
                        .on_click(Msg::View(ViewMsg::TogglePanel(PanelKind::Problems))),
                )
                .item(
                    MenuItem::new("&Output")
                        .checked(true)
                        .on_click(Msg::View(ViewMsg::TogglePanel(PanelKind::Output))),
                )
                .separator()
                .item(item("Reset &Layout", Msg::View(ViewMsg::ResetLayout)))
                .separator()
                .item(
                    MenuItem::new("Zoom &In")
                        .shortcut(Shortcut::ctrl('='))
                        .enabled(false)
                        .on_click(Msg::View(ViewMsg::MapZoomIn)),
                )
                .item(
                    MenuItem::new("Zoom &Out")
                        .shortcut(Shortcut::ctrl('-'))
                        .enabled(false)
                        .on_click(Msg::View(ViewMsg::MapZoomOut)),
                )
                .item(
                    MenuItem::new("&Actual Size")
                        .shortcut(Shortcut::ctrl('0'))
                        .enabled(false)
                        .on_click(Msg::View(ViewMsg::MapZoomActual)),
                )
                .separator()
                .item(
                    MenuItem::new("Iso &Grid")
                        .checked(false)
                        .enabled(false)
                        .on_click(Msg::View(ViewMsg::ToggleMapGrid)),
                )
                .item(
                    MenuItem::new("Specs &Layer")
                        .checked(false)
                        .enabled(false)
                        .on_click(Msg::View(ViewMsg::ToggleMapSpecs)),
                ),
        )
        .submenu(
            "&Project",
            Menu::new()
                .item(
                    MenuItem::new("&Validate")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::Validate)),
                )
                .separator()
                .submenu(
                    "&Import",
                    Menu::new()
                        .item(disabled_item(
                            "&Vanilla Server...",
                            MenuMsg::Unavailable("Import Vanilla Server"),
                        ))
                        .item(disabled_item(
                            "&Vanilla Client...",
                            MenuMsg::Unavailable("Import Vanilla Client"),
                        )),
                )
                .item(disabled_submenu(
                    "&Export",
                    Menu::new()
                        .item(disabled_item(
                            "&Vanilla Server...",
                            MenuMsg::Unavailable("Export Vanilla Server"),
                        ))
                        .item(disabled_item(
                            "&Vanilla Client...",
                            MenuMsg::Unavailable("Export Vanilla Client"),
                        )),
                )),
        )
        .submenu(
            "&Build",
            Menu::new()
                .item(unavailable("&Build Project", MenuMsg::Unavailable("Build")))
                .item(unavailable("Build &All", MenuMsg::Unavailable("Build All"))),
        )
        .submenu(
            "&Git",
            Menu::new()
                .item(
                    MenuItem::new("&Commit\u{2026}")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitCommit)),
                )
                .item(
                    MenuItem::new("&Pull")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitPull)),
                )
                .item(
                    MenuItem::new("Pus&h")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitPush)),
                )
                .item(
                    MenuItem::new("&Fetch")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitFetch)),
                )
                .item(
                    MenuItem::new("&Switch Branch\u{2026}")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitSwitchBranch)),
                )
                .item(
                    MenuItem::new("&New Branch\u{2026}")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitNewBranch)),
                )
                .item(
                    MenuItem::new("&History")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitHistory)),
                )
                .separator()
                .item(
                    MenuItem::new("&Initialize Repository")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitInitialize)),
                ),
        )
        .submenu(
            "&Tools",
            Menu::new()
                .item(
                    MenuItem::new("&Combat Simulator\u{2026}")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::CombatSimulator)),
                )
                .separator()
                .item(unavailable("&Options...", MenuMsg::Unavailable("Options"))),
        )
        .submenu("&Window", window_menu(documents))
        .submenu(
            "&Help",
            Menu::new().item(item("&About EO Studio", Msg::Help(HelpMsg::About))),
        )
}

/// Replaces the Recent Projects submenu.
pub fn update_recent_menu(ui: &mut Ui<Msg>, form: FormId, entries: &[String]) {
    if let Some(file) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::FILE))
        .and_then(MenuItem::submenu_mut)
        && let Some(item) = file.items_mut().get_mut(file::RECENT)
    {
        item.set_submenu(recent_menu(entries));
    }
}

/// Replaces the Window submenu's document list.
pub fn update_window_menu(ui: &mut Ui<Msg>, form: FormId, documents: &[(DocKey, String)]) {
    if let Some(window) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::WINDOW))
    {
        window.set_submenu(window_menu(documents));
    }
}

/// Enables or disables the commands that need an open project.
pub fn set_project_commands(ui: &mut Ui<Msg>, form: FormId, enabled: bool) {
    if let Some(file) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::FILE))
        .and_then(MenuItem::submenu_mut)
    {
        if let Some(item) = file.items_mut().get_mut(file::SAVE) {
            item.set_enabled(enabled);
        }
        if let Some(item) = file.items_mut().get_mut(file::CLOSE_PROJECT) {
            item.set_enabled(enabled);
        }
    }
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::PROJECT))
        .and_then(MenuItem::submenu_mut)
        && let Some(item) = items.items_mut().get_mut(project::VALIDATE)
    {
        item.set_enabled(enabled);
    }
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::EDIT))
        .and_then(MenuItem::submenu_mut)
    {
        for index in [edit::FIND, edit::FIND_NEXT, edit::FIND_PREVIOUS, edit::GOTO] {
            if let Some(item) = items.items_mut().get_mut(index) {
                item.set_enabled(enabled);
            }
        }
    }
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::TOOLS))
        .and_then(MenuItem::submenu_mut)
        && let Some(item) = items.items_mut().get_mut(tools::COMBAT_SIMULATOR)
    {
        item.set_enabled(enabled);
    }
}

/// Enables the Git commands for an open project in a repository, or the
/// Initialize Repository offer when the project is not in one.
pub fn set_git_commands(ui: &mut Ui<Msg>, form: FormId, has_project: bool, has_repo: bool) {
    let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::GIT))
        .and_then(MenuItem::submenu_mut)
    else {
        return;
    };
    for index in [
        git::COMMIT,
        git::PULL,
        git::PUSH,
        git::FETCH,
        git::SWITCH,
        git::NEW_BRANCH,
        git::HISTORY,
    ] {
        if let Some(item) = items.items_mut().get_mut(index) {
            item.set_enabled(has_project && has_repo);
        }
    }
    if let Some(item) = items.items_mut().get_mut(git::INITIALIZE) {
        item.set_enabled(has_project && !has_repo);
    }
}

/// Enables or disables Edit > Undo and Redo for the active document.
pub fn set_edit_commands(ui: &mut Ui<Msg>, form: FormId, can_undo: bool, can_redo: bool) {
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::EDIT))
        .and_then(MenuItem::submenu_mut)
    {
        if let Some(item) = items.items_mut().get_mut(edit::UNDO) {
            item.set_enabled(can_undo);
        }
        if let Some(item) = items.items_mut().get_mut(edit::REDO) {
            item.set_enabled(can_redo);
        }
    }
}

/// Updates a View menu check mark.
pub fn set_view_check(ui: &mut Ui<Msg>, form: FormId, kind: PanelKind, checked: bool) {
    let index = match kind {
        PanelKind::Project => view::PROJECT,
        PanelKind::Problems => view::PROBLEMS,
        PanelKind::Output => view::OUTPUT,
    };
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::VIEW))
        .and_then(MenuItem::submenu_mut)
        && let Some(item) = items.items_mut().get_mut(index)
    {
        item.set_checked(checked);
    }
}

/// Enables or disables the map view commands for the active document.
pub fn set_map_commands(ui: &mut Ui<Msg>, form: FormId, enabled: bool) {
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::VIEW))
        .and_then(MenuItem::submenu_mut)
    {
        for index in [
            view::ZOOM_IN,
            view::ZOOM_OUT,
            view::ACTUAL_SIZE,
            view::ISO_GRID,
            view::SPECS_LAYER,
        ] {
            if let Some(item) = items.items_mut().get_mut(index) {
                item.set_enabled(enabled);
            }
        }
    }
}

/// Updates the active map's Iso Grid and Specs Layer check marks.
pub fn set_map_view_checks(ui: &mut Ui<Msg>, form: FormId, iso_grid: bool, specs: bool) {
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::VIEW))
        .and_then(MenuItem::submenu_mut)
    {
        if let Some(item) = items.items_mut().get_mut(view::ISO_GRID) {
            item.set_checked(iso_grid);
        }
        if let Some(item) = items.items_mut().get_mut(view::SPECS_LAYER) {
            item.set_checked(specs);
        }
    }
}
