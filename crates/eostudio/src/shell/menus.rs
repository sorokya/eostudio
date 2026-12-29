//! Main menu construction, dynamic submenus and command enabling.
//!
//! Every fixed command's caption, shortcut, icon and message comes from
//! `shell::commands`, the same registry the command palette uses, so the two
//! cannot drift.

use bevel::{FormId, Menu, MenuItem, Ui};

use crate::documents::DocKey;
use crate::msg::{Msg, PanelKind};
use crate::shell::commands::{self, CommandId};

/// Top-level menu bar indices.
pub mod bar {
    pub const FILE: usize = 0;
    pub const EDIT: usize = 1;
    pub const FORMAT: usize = 2;
    pub const VIEW: usize = 3;
    pub const PROJECT: usize = 4;
    pub const BUILD: usize = 5;
    pub const GIT: usize = 6;
    pub const TOOLS: usize = 7;
    pub const WINDOW: usize = 8;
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
    #[allow(dead_code)]
    pub const OPEN_PROJECT: usize = 1;
    #[allow(dead_code)]
    pub const NEW_SCREEN: usize = 2;
    pub const RECENT: usize = 4;
    pub const SAVE: usize = 6;
    pub const SAVE_ALL: usize = 7;
    pub const CLOSE_DOCUMENT: usize = 8;
    pub const CLOSE_PROJECT: usize = 9;
}

/// Window submenu item indices.
pub mod window {
    pub const CLOSE_ALL: usize = 0;
    pub const CLOSE_OTHERS: usize = 1;
    #[allow(dead_code)]
    pub const REOPEN_CLOSED: usize = 2;
    pub const NEXT: usize = 4;
    pub const PREVIOUS: usize = 5;
    pub const SHOW_IN_TREE: usize = 7;
    pub const SPLIT_EDITOR: usize = 9;
    pub const CLOSE_SPLIT: usize = 10;
    pub const MOVE_TAB_OTHER_GROUP: usize = 11;
    pub const PIN_TAB: usize = 13;
    pub const UNPIN_TAB: usize = 14;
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
    pub const SELECT_ALL: usize = 8;
    pub const MIRROR_LEFT_RIGHT: usize = 9;
    pub const MIRROR_TOP_BOTTOM: usize = 10;
    pub const FIND: usize = 12;
    pub const FIND_NEXT: usize = 13;
    pub const FIND_PREVIOUS: usize = 14;
    pub const GOTO: usize = 16;
    /// Edit > Insert Reference… (after a separator at 17).
    pub const INSERT_REFERENCE: usize = 18;
}

/// View submenu item indices.
pub mod view {
    pub const PROJECT: usize = 0;
    pub const PROBLEMS: usize = 1;
    pub const OUTPUT: usize = 2;
    pub const FIND: usize = 3;
    pub const GIT: usize = 4;
    // Separator at 5.
    #[allow(dead_code)]
    pub const START_PAGE: usize = 6;
    // Separator at 7.
    #[allow(dead_code)]
    pub const RESET_LAYOUT: usize = 8;
    // Separator at 9.
    pub const ZOOM_IN: usize = 10;
    pub const ZOOM_OUT: usize = 11;
    pub const ACTUAL_SIZE: usize = 12;
    // Separator at 13.
    pub const ISO_GRID: usize = 14;
    pub const SPECS_LAYER: usize = 15;
    pub const MINIMAP: usize = 16;
    pub const WALKABILITY: usize = 17;
    // Separator at 18.
    #[allow(dead_code)]
    pub const NEXT_PROBLEM: usize = 19;
    #[allow(dead_code)]
    pub const PREVIOUS_PROBLEM: usize = 20;
    // Separator at 21.
    #[allow(dead_code)]
    pub const COMMAND_PALETTE: usize = 22;
    // Separator at 23.
    pub const BACK: usize = 24;
    pub const FORWARD: usize = 25;
    // Separator at 26.
    pub const CLIENT_VIEW: usize = 27;
}

/// Project submenu item indices.
pub mod project {
    pub const VALIDATE: usize = 0;
    pub const EXPORT: usize = 3;
    pub const UPDATE_SCHEMAS: usize = 5;
}

fn command(id: CommandId) -> MenuItem<Msg> {
    commands::item(id)
}

fn command_with(id: CommandId, enabled: bool) -> MenuItem<Msg> {
    let mut spec = commands::spec_for(id);
    spec.enabled = enabled;
    spec.menu_item()
}

/// Escapes `&` so a path or record name is not taken as a menu mnemonic.
pub fn escape_mnemonic(text: &str) -> String {
    text.replace('&', "&&")
}

/// The Recent Projects submenu for `entries`.
pub fn recent_menu(entries: &[String]) -> Menu<Msg> {
    let mut menu = Menu::new();
    if entries.is_empty() {
        menu = menu.item(MenuItem::new("(No Recent Projects)").enabled(false));
    } else {
        for entry in entries {
            menu = menu.item(commands::recent_spec(entry).menu_item());
        }
    }
    menu
}

/// The Window submenu with the open document list.
pub fn window_menu(documents: &[(DocKey, String)]) -> Menu<Msg> {
    let mut menu = Menu::new()
        .item(command_with(
            CommandId::CloseAllDocuments,
            !documents.is_empty(),
        ))
        .item(command_with(CommandId::CloseOthers, documents.len() > 1))
        .item(command_with(CommandId::ReopenClosedTab, true))
        .separator()
        .item(command_with(CommandId::NextDocument, documents.len() > 1))
        .item(command_with(
            CommandId::PreviousDocument,
            documents.len() > 1,
        ))
        .separator()
        .item(command_with(
            CommandId::ShowInProjectTree,
            !documents.is_empty(),
        ))
        .separator()
        .item(command(CommandId::SplitEditor))
        .item(command(CommandId::CloseSplit))
        .item(command(CommandId::MoveTabToOtherGroup))
        .separator()
        .item(command(CommandId::PinTab))
        .item(command(CommandId::UnpinTab))
        .separator();
    if documents.is_empty() {
        return menu.item(MenuItem::new("(No Open Documents)").enabled(false));
    }
    for (key, title) in documents {
        menu = menu.item(commands::document_spec(key, title).menu_item());
    }
    menu
}

fn format_item(
    caption: &str,
    shortcut: Option<bevel::Shortcut>,
    action: crate::msg::GuiToolAction,
) -> MenuItem<Msg> {
    let mut item =
        MenuItem::new(caption).on_click(Msg::Gui(crate::msg::GuiMsg::ToolActive(action)));
    if let Some(shortcut) = shortcut {
        item = item.shortcut(shortcut);
    }
    item
}

fn format_shortcut(c: char) -> bevel::Shortcut {
    bevel::Shortcut::new(
        bevel::Key::Char(c),
        bevel::Modifiers {
            ctrl: true,
            shift: true,
            ..bevel::Modifiers::NONE
        },
    )
}

fn set_menu_enabled(menu: &mut Menu<Msg>, enabled: bool) {
    for item in menu.items_mut() {
        item.set_enabled(enabled);
        if let Some(submenu) = item.submenu_mut() {
            set_menu_enabled(submenu, enabled);
        }
    }
}

fn format_menu(enabled: bool) -> Menu<Msg> {
    use crate::msg::GuiToolAction as A;
    let mut menu = Menu::new()
        .submenu(
            "&Align",
            Menu::new()
                .item(format_item(
                    "Align &Left",
                    Some(format_shortcut('l')),
                    A::AlignLeft,
                ))
                .item(format_item(
                    "Align &Center",
                    Some(format_shortcut('e')),
                    A::AlignCenter,
                ))
                .item(format_item(
                    "Align &Right",
                    Some(format_shortcut('r')),
                    A::AlignRight,
                ))
                .separator()
                .item(format_item(
                    "Align &Top",
                    Some(format_shortcut('t')),
                    A::AlignTop,
                ))
                .item(format_item(
                    "Align &Middle",
                    Some(format_shortcut('m')),
                    A::AlignMiddle,
                ))
                .item(format_item(
                    "Align &Bottom",
                    Some(format_shortcut('b')),
                    A::AlignBottom,
                )),
        )
        .submenu(
            "Make &Same Size",
            Menu::new()
                .item(format_item(
                    "Same &Width",
                    Some(format_shortcut('w')),
                    A::SameWidth,
                ))
                .item(format_item(
                    "Same &Height",
                    Some(format_shortcut('h')),
                    A::SameHeight,
                ))
                .item(format_item(
                    "Same &Size",
                    Some(format_shortcut('q')),
                    A::SameSize,
                )),
        )
        .submenu(
            "S&pace",
            Menu::new()
                .item(format_item(
                    "Space &Across",
                    Some(format_shortcut('a')),
                    A::SpaceAcross,
                ))
                .item(format_item(
                    "Space &Down",
                    Some(format_shortcut('d')),
                    A::SpaceDown,
                )),
        )
        .separator()
        .item(format_item(
            "Bring to &Front",
            Some(format_shortcut(']')),
            A::BringFront,
        ))
        .item(format_item(
            "Send to &Back",
            Some(format_shortcut('[')),
            A::SendBack,
        ))
        .separator()
        .item(format_item(
            "&Duplicate",
            Some(bevel::Shortcut::ctrl('d')),
            A::Duplicate,
        ))
        .separator()
        .item(format_item(
            "Reset &Part to Client Default",
            None,
            A::ResetPart,
        ))
        .item(format_item(
            "Reset Screen to Client &Default",
            None,
            A::ResetScreen,
        ));
    set_menu_enabled(&mut menu, enabled);
    menu
}

/// Enables the Format menu's designer actions only while an interface screen is
/// active, so their shortcuts do not take keys from grids and other editors.
pub fn set_gui_format_commands(ui: &mut Ui<Msg>, form: FormId, enabled: bool) {
    let Some(format) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::FORMAT))
    else {
        return;
    };
    let current = format
        .submenu()
        .and_then(|submenu| submenu.items().first())
        .is_some_and(MenuItem::is_enabled);
    if current != enabled {
        format.set_submenu(format_menu(enabled));
    }
}

/// Builds the main menu bar.
pub fn main_menu(recent_projects: &[String], documents: &[(DocKey, String)]) -> Menu<Msg> {
    Menu::new()
        .submenu(
            "&File",
            Menu::new()
                .item(command(CommandId::NewProject))
                .item(command(CommandId::OpenProject))
                .item(command(CommandId::NewScreen))
                .separator()
                .submenu("Recent &Projects", recent_menu(recent_projects))
                .separator()
                .item(command(CommandId::Save))
                .item(command(CommandId::SaveAll))
                .item(command(CommandId::CloseDocument))
                .item(command(CommandId::CloseProject))
                .separator()
                .item(command(CommandId::Exit)),
        )
        .submenu(
            "&Edit",
            Menu::new()
                .item(command(CommandId::Undo))
                .item(command(CommandId::Redo))
                .separator()
                .item(command(CommandId::Cut))
                .item(command(CommandId::Copy))
                .item(command(CommandId::Paste))
                .item(command(CommandId::Delete))
                .item(command(CommandId::SelectNone))
                .item(command(CommandId::SelectAll))
                .item(command(CommandId::MirrorLeftRight))
                .item(command(CommandId::MirrorTopBottom))
                .separator()
                .item(command(CommandId::Find))
                .item(command(CommandId::FindNext))
                .item(command(CommandId::FindPrevious))
                .separator()
                .item(command(CommandId::GoTo))
                .separator()
                .item(command(CommandId::InsertReference)),
        )
        .submenu("F&ormat", format_menu(false))
        .submenu(
            "&View",
            Menu::new()
                .item(command(CommandId::ViewProject))
                .item(command(CommandId::ViewProblems))
                .item(command(CommandId::ViewOutput))
                .item(command(CommandId::ViewFind))
                .item(command(CommandId::ViewGit))
                .separator()
                .item(command(CommandId::ViewStartPage))
                .separator()
                .item(command(CommandId::ResetLayout))
                .separator()
                .item(command(CommandId::ZoomIn))
                .item(command(CommandId::ZoomOut))
                .item(command(CommandId::ZoomActual))
                .separator()
                .item(command(CommandId::IsoGrid))
                .item(command(CommandId::SpecsLayer))
                .item(command(CommandId::Minimap))
                .item(command(CommandId::Walkability))
                .separator()
                .item(command(CommandId::NextProblem))
                .item(command(CommandId::PreviousProblem))
                .separator()
                .item(command(CommandId::CommandPalette))
                .separator()
                .item(command(CommandId::Back))
                .item(command(CommandId::Forward))
                .separator()
                .item(command(CommandId::ClientView)),
        )
        .submenu(
            "&Project",
            Menu::new()
                .item(command(CommandId::Validate))
                .separator()
                .item(command(CommandId::ImportProject))
                .item(export_submenu(false))
                .item(command(CommandId::ExportClientDrawing))
                .item(command(CommandId::ExportGui))
                .separator()
                .item(command(CommandId::UpdateSchemas)),
        )
        .submenu("&Build", build_menu(false, &[]))
        .submenu(
            "&Git",
            Menu::new()
                .item(command(CommandId::GitCommit))
                .item(command(CommandId::GitPull))
                .item(command(CommandId::GitPush))
                .item(command(CommandId::GitFetch))
                .item(command(CommandId::GitSwitchBranch))
                .item(command(CommandId::GitNewBranch))
                .item(command(CommandId::GitHistory))
                .separator()
                .item(command(CommandId::GitInitialize)),
        )
        .submenu(
            "&Tools",
            Menu::new()
                .item(command_with(CommandId::TryIt, false))
                .separator()
                .item(command(CommandId::Options)),
        )
        .submenu("&Window", window_menu(documents))
        .submenu(
            "&Help",
            Menu::new()
                .item(command(CommandId::HelpShortcuts))
                .item(command(CommandId::Help))
                .separator()
                .item(command(CommandId::About)),
        )
}

/// The Project > Export submenu; enabled only while a project is open.
fn export_submenu(enabled: bool) -> MenuItem<Msg> {
    let mut menu = Menu::new();
    for mut spec in commands::export_specs() {
        spec.enabled = enabled;
        menu = menu.item(spec.menu_item());
    }
    let mut item = MenuItem::new("&Export")
        .image(crate::art::icon::EXPORT)
        .enabled(enabled);
    item.set_submenu(menu);
    item
}

/// The Build submenu for the project's targets as `(manifest key, plain label)`.
pub fn build_menu(has_project: bool, targets: &[(String, String)]) -> Menu<Msg> {
    let has_targets = !targets.is_empty();
    let mut menu = Menu::new()
        .item(command_with(
            CommandId::BuildProject,
            has_project && has_targets,
        ))
        .separator();
    for (name, label) in targets {
        let mut spec = commands::build_target_spec(name, label);
        spec.enabled = has_project;
        menu = menu.item(spec.menu_item());
    }
    if !has_targets {
        menu = menu.item(MenuItem::new("(No Build Targets)").enabled(false));
    }
    menu.separator()
        .item(command_with(
            CommandId::BuildAll,
            has_project && has_targets,
        ))
        .separator()
        .item(command_with(CommandId::ManageTargets, has_project))
}

/// Replaces the Build submenu after a project opens/closes or targets change.
pub fn update_build_menu(
    ui: &mut Ui<Msg>,
    form: FormId,
    has_project: bool,
    targets: &[(String, String)],
) {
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
    *file = new_project_item(show_shortcut);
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
            (window::CLOSE_OTHERS, count > 1),
            (window::NEXT, count > 1),
            (window::PREVIOUS, count > 1),
            (window::SHOW_IN_TREE, count > 0),
        ] {
            if let Some(item) = window.items_mut().get_mut(index) {
                item.set_enabled(enabled);
            }
        }
    }
}

/// Enables or disables the Window menu's document-group and pin commands.
pub fn set_document_group_commands(
    ui: &mut Ui<Msg>,
    form: FormId,
    split: bool,
    can_split: bool,
    can_move: bool,
    can_pin: bool,
    can_unpin: bool,
) {
    if let Some(window) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::WINDOW))
        .and_then(MenuItem::submenu_mut)
    {
        for (index, enabled) in [
            (window::SPLIT_EDITOR, can_split),
            (window::CLOSE_SPLIT, split),
            (window::MOVE_TAB_OTHER_GROUP, can_move),
            (window::PIN_TAB, can_pin),
            (window::UNPIN_TAB, can_unpin),
        ] {
            if let Some(item) = window.items_mut().get_mut(index) {
                item.set_enabled(enabled);
            }
        }
    }
}

/// Enables or disables Tools > Try It.
pub fn set_try_it_command(ui: &mut Ui<Msg>, form: FormId, enabled: bool) {
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::TOOLS))
        .and_then(MenuItem::submenu_mut)
        && let Some(item) = items.items_mut().first_mut()
    {
        item.set_enabled(enabled);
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
            if let Some(submenu) = item.submenu_mut() {
                for child in submenu.items_mut() {
                    child.set_enabled(enabled);
                }
            }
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

/// Enables Edit > Insert Reference… while a quest editor is active.
pub fn set_insert_reference_command(ui: &mut Ui<Msg>, form: FormId, enabled: bool) {
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::EDIT))
        .and_then(MenuItem::submenu_mut)
        && let Some(item) = items.items_mut().get_mut(edit::INSERT_REFERENCE)
    {
        item.set_enabled(enabled);
    }
}

/// Updates the View > Client View check mark for Paint's live client view.
pub fn set_client_view_check(ui: &mut Ui<Msg>, form: FormId, checked: bool) {
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::VIEW))
        .and_then(MenuItem::submenu_mut)
        && let Some(item) = items.items_mut().get_mut(view::CLIENT_VIEW)
    {
        item.set_checked(checked);
    }
}

/// Updates a View menu check mark.
pub fn set_view_check(ui: &mut Ui<Msg>, form: FormId, kind: PanelKind, checked: bool) {
    let index = match kind {
        PanelKind::Project => view::PROJECT,
        PanelKind::Problems => view::PROBLEMS,
        PanelKind::Output => view::OUTPUT,
        PanelKind::Find => view::FIND,
        PanelKind::Git => view::GIT,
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
            view::MINIMAP,
            view::WALKABILITY,
        ] {
            if let Some(item) = items.items_mut().get_mut(index) {
                item.set_enabled(enabled);
            }
        }
    }
}

/// Updates the active map's Iso Grid, Specs Layer and Minimap check marks.
pub fn set_map_view_checks(
    ui: &mut Ui<Msg>,
    form: FormId,
    iso_grid: bool,
    specs: bool,
    minimap: bool,
    walkability: bool,
) {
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
        if let Some(item) = items.items_mut().get_mut(view::MINIMAP) {
            item.set_checked(minimap);
        }
        if let Some(item) = items.items_mut().get_mut(view::WALKABILITY) {
            item.set_checked(walkability);
        }
    }
}

/// Enables or disables the Edit menu's selection/clipboard commands from the
/// focused widget/grid/map capability.
#[allow(clippy::too_many_arguments)]
pub fn set_edit_selection_commands(
    ui: &mut Ui<Msg>,
    form: FormId,
    cut: bool,
    copy: bool,
    paste: bool,
    delete: bool,
    select_none: bool,
    select_all: bool,
    mirror: bool,
) {
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::EDIT))
        .and_then(MenuItem::submenu_mut)
    {
        for (index, enabled) in [
            (edit::CUT, cut),
            (edit::COPY, copy),
            (edit::PASTE, paste),
            (edit::DELETE, delete),
            (edit::SELECT_NONE, select_none),
            (edit::SELECT_ALL, select_all),
            (edit::MIRROR_LEFT_RIGHT, mirror),
            (edit::MIRROR_TOP_BOTTOM, mirror),
        ] {
            if let Some(item) = items.items_mut().get_mut(index) {
                item.set_enabled(enabled);
            }
        }
    }
}

/// Enables or disables View > Back / Forward from the navigation history.
pub fn set_navigation_commands(ui: &mut Ui<Msg>, form: FormId, can_back: bool, can_forward: bool) {
    if let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(bar::VIEW))
        .and_then(MenuItem::submenu_mut)
    {
        if let Some(item) = items.items_mut().get_mut(view::BACK) {
            item.set_enabled(can_back);
        }
        if let Some(item) = items.items_mut().get_mut(view::FORWARD) {
            item.set_enabled(can_forward);
        }
    }
}

/// Enables or disables the Edit menu's map selection commands.
#[allow(dead_code)]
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

/// Builds the dynamic Undo/Redo menu items from the registry with command labels.
pub fn edit_command_item(id: CommandId, caption: String, enabled: bool) -> MenuItem<Msg> {
    let mut spec = commands::spec_for(id);
    spec.caption = caption;
    spec.enabled = enabled;
    spec.menu_item()
}

/// Builds a New Project menu item with or without its shortcut.
pub fn new_project_item(show_shortcut: bool) -> MenuItem<Msg> {
    let mut spec = commands::spec_for(CommandId::NewProject);
    if !show_shortcut {
        spec.shortcut = None;
    }
    spec.menu_item()
}
