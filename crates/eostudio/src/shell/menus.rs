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
    pub const BUILD: usize = 4;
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
    pub const NEW_PROJECT: usize = 0;
    pub const RECENT: usize = 2;
    pub const SAVE: usize = 4;
    pub const SAVE_ALL: usize = 5;
    pub const CLOSE_DOCUMENT: usize = 6;
    pub const CLOSE_PROJECT: usize = 7;
}

/// Window submenu item indices.
pub mod window {
    pub const CLOSE_ALL: usize = 0;
    pub const NEXT: usize = 2;
    pub const PREVIOUS: usize = 3;
}

/// Edit submenu item indices.
pub mod edit {
    pub const UNDO: usize = 0;
    pub const REDO: usize = 1;
    pub const CUT: usize = 3;
    pub const COPY: usize = 4;
    pub const PASTE: usize = 5;
    pub const DELETE: usize = 6;
    pub const SELECT_NONE: usize = 7;
    pub const FIND: usize = 9;
    pub const FIND_NEXT: usize = 10;
    pub const FIND_PREVIOUS: usize = 11;
    pub const GOTO: usize = 13;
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
    pub const EXPORT: usize = 3;
    pub const UPDATE_SCHEMAS: usize = 5;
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
    let mut menu = Menu::new()
        .item(
            MenuItem::new("&Close All Documents")
                .enabled(!documents.is_empty())
                .on_click(Msg::Document(DocumentMsg::CloseAll)),
        )
        .separator()
        .item(
            MenuItem::new("&Next Document")
                .shortcut(Shortcut::new(bevel::Key::Tab, Modifiers::CTRL))
                .enabled(documents.len() > 1)
                .on_click(Msg::Menu(MenuMsg::NextDocument)),
        )
        .item(
            MenuItem::new("&Previous Document")
                .shortcut(Shortcut::new(
                    bevel::Key::Tab,
                    Modifiers {
                        shift: true,
                        ..Modifiers::CTRL
                    },
                ))
                .enabled(documents.len() > 1)
                .on_click(Msg::Menu(MenuMsg::PreviousDocument)),
        )
        .separator();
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
    Menu::new()
        .submenu(
            "&File",
            Menu::new()
                .item(
                    MenuItem::new("&New Project\u{2026}")
                        .image(icon::NEW)
                        .shortcut(Shortcut::command('n'))
                        .on_click(Msg::Menu(MenuMsg::NewProject)),
                )
                .item(
                    MenuItem::new("&Open Project\u{2026}")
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
                    MenuItem::new("Save &All")
                        .image(icon::SAVE_ALL)
                        .shortcut(Shortcut::new(
                            bevel::Key::Char('s'),
                            Modifiers {
                                shift: true,
                                ..Modifiers::CTRL
                            },
                        ))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::SaveAll)),
                )
                .item(
                    MenuItem::new("&Close Document")
                        .shortcut(Shortcut::command('w'))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::CloseDocument)),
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
                .item(
                    disabled_item("Cu&t", MenuMsg::Cut)
                        .image(icon::CUT)
                        .shortcut(Shortcut::command('x')),
                )
                .item(
                    disabled_item("&Copy", MenuMsg::Copy)
                        .image(icon::COPY)
                        .shortcut(Shortcut::command('c')),
                )
                .item(
                    disabled_item("&Paste", MenuMsg::Paste)
                        .image(icon::PASTE)
                        .shortcut(Shortcut::command('v')),
                )
                .item(
                    disabled_item("&Delete", MenuMsg::Delete)
                        .image(icon::DELETE)
                        .shortcut(Shortcut::new(bevel::Key::Delete, Modifiers::NONE)),
                )
                .item(disabled_item("Select &None", MenuMsg::SelectNone).image(icon::SELECT))
                .separator()
                .item(
                    MenuItem::new("&Find\u{2026}")
                        .image(icon::FIND)
                        .shortcut(Shortcut::command('f'))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::Find)),
                )
                .item(
                    MenuItem::new("Find &Next")
                        .image(icon::FIND)
                        .shortcut(Shortcut::new(bevel::Key::F(3), Modifiers::NONE))
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::FindNext)),
                )
                .item(
                    MenuItem::new("Find &Previous")
                        .image(icon::FIND)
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
                        .image(icon::ZOOM_IN)
                        .shortcut(Shortcut::ctrl('='))
                        .enabled(false)
                        .on_click(Msg::View(ViewMsg::MapZoomIn)),
                )
                .item(
                    MenuItem::new("Zoom &Out")
                        .image(icon::ZOOM_OUT)
                        .shortcut(Shortcut::ctrl('-'))
                        .enabled(false)
                        .on_click(Msg::View(ViewMsg::MapZoomOut)),
                )
                .item(
                    MenuItem::new("&Actual Size")
                        .image(icon::ZOOM_ACTUAL)
                        .shortcut(Shortcut::ctrl('0'))
                        .enabled(false)
                        .on_click(Msg::View(ViewMsg::MapZoomActual)),
                )
                .separator()
                .item(
                    MenuItem::new("Iso &Grid")
                        .image(icon::GRID)
                        .checked(false)
                        .enabled(false)
                        .on_click(Msg::View(ViewMsg::ToggleMapGrid)),
                )
                .item(
                    MenuItem::new("Specs &Layer")
                        .image(icon::SPECS)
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
                .item(import_submenu())
                .item(export_submenu(false))
                .separator()
                .item(
                    MenuItem::new("Update &Schemas from Preset\u{2026}")
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::UpdateSchemas)),
                ),
        )
        .submenu("&Build", build_menu(false, &[]))
        .submenu(
            "&Git",
            Menu::new()
                .item(
                    MenuItem::new("&Commit")
                        .image(icon::GIT_COMMIT)
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitCommit)),
                )
                .item(
                    MenuItem::new("&Pull")
                        .image(icon::GIT_PULL)
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitPull)),
                )
                .item(
                    MenuItem::new("Pus&h")
                        .image(icon::GIT_PUSH)
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitPush)),
                )
                .item(
                    MenuItem::new("&Fetch")
                        .image(icon::GIT_FETCH)
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitFetch)),
                )
                .item(
                    MenuItem::new("&Switch Branch\u{2026}")
                        .image(icon::GIT_SWITCH)
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitSwitchBranch)),
                )
                .item(
                    MenuItem::new("&New Branch\u{2026}")
                        .image(icon::GIT_BRANCH)
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitNewBranch)),
                )
                .item(
                    MenuItem::new("&History")
                        .image(icon::GIT_HISTORY)
                        .enabled(false)
                        .on_click(Msg::Menu(MenuMsg::GitHistory)),
                )
                .separator()
                .item(
                    MenuItem::new("&Initialize Repository")
                        .image(icon::GIT_INIT)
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
                .item(
                    MenuItem::new("&Options\u{2026}")
                        .image(icon::OPTIONS)
                        .on_click(Msg::Menu(MenuMsg::Options)),
                ),
        )
        .submenu("&Window", window_menu(documents))
        .submenu(
            "&Help",
            Menu::new()
                .item(
                    MenuItem::new("&EO Studio Help")
                        .image(icon::HELP)
                        .shortcut(Shortcut::key(bevel::Key::F(1)))
                        .on_click(Msg::Help(HelpMsg::Help)),
                )
                .separator()
                .item(
                    MenuItem::new("&About EO Studio")
                        .image(icon::ABOUT)
                        .on_click(Msg::Help(HelpMsg::About)),
                ),
        )
}

/// The Project > Import submenu item with its icon.
fn import_submenu() -> MenuItem<Msg> {
    let mut item = MenuItem::new("&Import").image(icon::IMPORT);
    item.set_submenu(import_menu());
    item
}

/// The Project > Import submenu.
fn import_menu() -> Menu<Msg> {
    Menu::new()
        .item(item(
            "&Vanilla Server\u{2026}",
            Msg::Menu(MenuMsg::ImportProject(0)),
        ))
        .item(item(
            "&Vanilla Client\u{2026}",
            Msg::Menu(MenuMsg::ImportProject(1)),
        ))
        .item(item(
            "&EOSERV / etheos\u{2026}",
            Msg::Menu(MenuMsg::ImportProject(2)),
        ))
        .item(item(
            "&Deep (EoPub serv_*.epf)\u{2026}",
            Msg::Menu(MenuMsg::ImportProject(3)),
        ))
}

/// The Project > Export submenu; enabled only while a project is open.
fn export_submenu(enabled: bool) -> MenuItem<Msg> {
    let menu = Menu::new()
        .item(item(
            "&Vanilla Server\u{2026}",
            Msg::Menu(MenuMsg::ExportProject(0)),
        ))
        .item(item(
            "&Vanilla Client\u{2026}",
            Msg::Menu(MenuMsg::ExportProject(1)),
        ))
        .item(item(
            "&EOSERV / etheos\u{2026}",
            Msg::Menu(MenuMsg::ExportProject(2)),
        ))
        .item(item(
            "&Deep (EoPub serv_*.epf)\u{2026}",
            Msg::Menu(MenuMsg::ExportProject(3)),
        ));
    let mut item = MenuItem::new("&Export")
        .image(icon::EXPORT)
        .enabled(enabled);
    item.set_submenu(menu);
    item
}

/// The Build submenu for the project's named targets.
pub fn build_menu(has_project: bool, targets: &[String]) -> Menu<Msg> {
    let has_targets = !targets.is_empty();
    let mut menu = Menu::new()
        .item(
            MenuItem::new("&Build Project\u{2026}")
                .image(icon::BUILD)
                .enabled(has_project && has_targets)
                .on_click(Msg::Menu(MenuMsg::BuildProject)),
        )
        .separator();
    for name in targets {
        menu = menu.item(
            MenuItem::new(format!("Build {}", escape_mnemonic(name)))
                .image(icon::BUILD)
                .enabled(has_project)
                .on_click(Msg::Menu(MenuMsg::BuildTarget(name.clone()))),
        );
    }
    if !has_targets {
        menu = menu.item(MenuItem::new("(No build targets)").enabled(false));
    }
    menu.separator()
        .item(
            MenuItem::new("Build &All")
                .image(icon::BUILD)
                .enabled(has_project && has_targets)
                .on_click(Msg::Menu(MenuMsg::BuildAll)),
        )
        .separator()
        .item(
            MenuItem::new("Manage &Targets\u{2026}")
                .enabled(has_project)
                .on_click(Msg::Menu(MenuMsg::ManageTargets)),
        )
}

/// Replaces the Build submenu after a project opens/closes or targets change.
pub fn update_build_menu(ui: &mut Ui<Msg>, form: FormId, has_project: bool, targets: &[String]) {
    if let Some(build) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::BUILD))
    {
        build.set_submenu(build_menu(has_project, targets));
    }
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

/// Keeps File > New Project's Ctrl+N shortcut only while no project is open, so
/// Ctrl+N means "new record" in the Project tree once a project is loaded.
pub fn set_new_project_shortcut(ui: &mut Ui<Msg>, form: FormId, show_shortcut: bool) {
    let Some(file) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::FILE))
        .and_then(MenuItem::submenu_mut)
        .and_then(|items| items.items_mut().get_mut(file::NEW_PROJECT))
    else {
        return;
    };
    let mut replacement = MenuItem::new("&New Project\u{2026}")
        .image(icon::NEW)
        .on_click(Msg::Menu(MenuMsg::NewProject));
    if show_shortcut {
        replacement = replacement.shortcut(Shortcut::command('n'));
    }
    *file = replacement;
}

/// Enables File > Close Document and Window > Close All / Next / Previous from
/// the open document count.
pub fn set_document_commands(ui: &mut Ui<Msg>, form: FormId, count: usize) {
    if let Some(file) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::FILE))
        .and_then(MenuItem::submenu_mut)
        && let Some(item) = file.items_mut().get_mut(file::CLOSE_DOCUMENT)
    {
        item.set_enabled(count > 0);
    }
    if let Some(window) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::WINDOW))
        .and_then(MenuItem::submenu_mut)
    {
        for (index, enabled) in [
            (window::CLOSE_ALL, count > 0),
            (window::NEXT, count > 1),
            (window::PREVIOUS, count > 1),
        ] {
            if let Some(item) = window.items_mut().get_mut(index) {
                item.set_enabled(enabled);
            }
        }
    }
}

/// Enables or disables the commands that need an open project.
pub fn set_project_commands(ui: &mut Ui<Msg>, form: FormId, enabled: bool) {
    if let Some(file) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::FILE))
        .and_then(MenuItem::submenu_mut)
    {
        for index in [file::SAVE, file::SAVE_ALL, file::CLOSE_PROJECT] {
            if let Some(item) = file.items_mut().get_mut(index) {
                item.set_enabled(enabled);
            }
        }
    }
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::PROJECT))
        .and_then(MenuItem::submenu_mut)
    {
        if let Some(item) = items.items_mut().get_mut(project::VALIDATE) {
            item.set_enabled(enabled);
        }
        if let Some(item) = items.items_mut().get_mut(project::EXPORT) {
            item.set_enabled(enabled);
        }
        if let Some(item) = items.items_mut().get_mut(project::UPDATE_SCHEMAS) {
            item.set_enabled(enabled);
        }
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

/// Enables or disables the Edit menu's map selection commands.
pub fn set_map_selection_commands(
    ui: &mut Ui<Msg>,
    form: FormId,
    has_selection: bool,
    has_clipboard: bool,
) {
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::EDIT))
        .and_then(MenuItem::submenu_mut)
    {
        for (index, enabled) in [
            (edit::CUT, has_selection),
            (edit::COPY, has_selection),
            (edit::PASTE, has_clipboard),
            (edit::DELETE, has_selection),
            (edit::SELECT_NONE, has_selection),
        ] {
            if let Some(item) = items.items_mut().get_mut(index) {
                item.set_enabled(enabled);
            }
        }
    }
}
