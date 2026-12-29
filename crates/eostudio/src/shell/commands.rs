//! One command registry shared by the main menus and the command palette
//! (Ctrl+P / Cmd+P). Every fixed menu action has a [`CommandId`] and a
//! [`CommandSpec`]; menu construction reads the same specs, and the palette
//! adds project-driven "Add <record>" and "Open <document>" commands built from
//! the live project.

use std::path::PathBuf;

use bevel::Shortcut;
use eostudio_core::project::Project;

use crate::art::icon;
use crate::documents::DocKey;
use crate::msg::{MenuMsg, Msg, PanelKind, ViewMsg};

/// A fixed command: menu captions keep their `&` mnemonic; the palette strips it.
#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub caption: String,
    pub shortcut: Option<Shortcut>,
    pub icon: Option<usize>,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub action: CommandAction,
}

/// What a command does, in terms of the existing message types.
#[derive(Debug, Clone)]
pub enum CommandAction {
    Menu(MenuMsg),
    View(ViewMsg),
    Help(crate::msg::HelpMsg),
}

impl CommandAction {
    pub fn message(&self) -> Msg {
        match self {
            Self::Menu(message) => Msg::Menu(message.clone()),
            Self::View(message) => Msg::View(*message),
            Self::Help(message) => Msg::Help(message.clone()),
        }
    }
}

impl CommandSpec {
    /// Plain palette label with the mnemonic marker removed. Import/Export entries
    /// share their submenu captions, so the flat palette names their submenu too.
    pub fn palette_label(&self) -> String {
        let label = plain_caption(&self.caption);
        match &self.action {
            CommandAction::Menu(MenuMsg::ExportProject(_)) => format!("Export {label}"),
            _ => label,
        }
    }

    /// Builds the menu item from this spec (same caption, shortcut, icon and state).
    pub fn menu_item(&self) -> bevel::MenuItem<Msg> {
        let mut item = bevel::MenuItem::new(&self.caption).on_click(self.action.message());
        if let Some(icon) = self.icon {
            item = item.image(icon);
        }
        if let Some(shortcut) = self.shortcut {
            item = item.shortcut(shortcut);
        }
        if let Some(checked) = self.checked {
            item = item.checked(checked);
        }
        item.enabled(self.enabled)
    }
}

/// Removes `&` mnemonics from a caption for plain-text labels.
pub fn plain_caption(caption: &str) -> String {
    let mut out = String::with_capacity(caption.len());
    let mut chars = caption.chars();
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.next() {
                Some('&') => out.push('&'),
                Some(next) => out.push(next),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn esc(text: &str) -> String {
    text.replace('&', "&&")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandId {
    NewProject,
    OpenProject,
    NewScreen,
    Save,
    SaveAll,
    CloseDocument,
    CloseProject,
    Exit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectNone,
    SelectAll,
    MirrorLeftRight,
    MirrorTopBottom,
    Back,
    Forward,
    NextProblem,
    PreviousProblem,
    Find,
    FindNext,
    FindPrevious,
    GoTo,
    InsertReference,
    ViewProject,
    ViewProblems,
    ViewOutput,
    ViewFind,
    ViewGit,
    ViewStartPage,
    ResetLayout,
    ZoomIn,
    ZoomOut,
    ZoomActual,
    IsoGrid,
    SpecsLayer,
    Minimap,
    Walkability,
    ClientView,
    TryIt,
    CommandPalette,
    Validate,
    ImportProject,
    ExportVanillaServer,
    ExportVanillaClient,
    ExportEoserv,
    ExportDeep,
    ExportClientDrawing,
    ExportGui,
    UpdateSchemas,
    BuildProject,
    BuildAll,
    ManageTargets,
    GitCommit,
    GitPull,
    GitPush,
    GitFetch,
    GitSwitchBranch,
    GitNewBranch,
    GitHistory,
    GitInitialize,
    Options,
    CloseAllDocuments,
    CloseOthers,
    ReopenClosedTab,
    ShowInProjectTree,
    NextDocument,
    PreviousDocument,
    SplitEditor,
    CloseSplit,
    MoveTabToOtherGroup,
    PinTab,
    UnpinTab,
    Help,
    HelpShortcuts,
    About,
}

impl CommandId {
    pub const ALL: &'static [CommandId] = &[
        Self::NewProject,
        Self::OpenProject,
        Self::NewScreen,
        Self::Save,
        Self::SaveAll,
        Self::CloseDocument,
        Self::CloseProject,
        Self::Exit,
        Self::Undo,
        Self::Redo,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::Delete,
        Self::SelectNone,
        Self::SelectAll,
        Self::MirrorLeftRight,
        Self::MirrorTopBottom,
        Self::Back,
        Self::Forward,
        Self::NextProblem,
        Self::PreviousProblem,
        Self::Find,
        Self::FindNext,
        Self::FindPrevious,
        Self::GoTo,
        Self::InsertReference,
        Self::ViewProject,
        Self::ViewProblems,
        Self::ViewOutput,
        Self::ViewFind,
        Self::ViewGit,
        Self::ViewStartPage,
        Self::ResetLayout,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomActual,
        Self::IsoGrid,
        Self::SpecsLayer,
        Self::Minimap,
        Self::Walkability,
        Self::ClientView,
        Self::TryIt,
        Self::CommandPalette,
        Self::Validate,
        Self::ImportProject,
        Self::ExportVanillaServer,
        Self::ExportVanillaClient,
        Self::ExportEoserv,
        Self::ExportDeep,
        Self::ExportClientDrawing,
        Self::ExportGui,
        Self::UpdateSchemas,
        Self::BuildProject,
        Self::BuildAll,
        Self::ManageTargets,
        Self::GitCommit,
        Self::GitPull,
        Self::GitPush,
        Self::GitFetch,
        Self::GitSwitchBranch,
        Self::GitNewBranch,
        Self::GitHistory,
        Self::GitInitialize,
        Self::Options,
        Self::CloseAllDocuments,
        Self::CloseOthers,
        Self::ReopenClosedTab,
        Self::ShowInProjectTree,
        Self::NextDocument,
        Self::PreviousDocument,
        Self::SplitEditor,
        Self::CloseSplit,
        Self::MoveTabToOtherGroup,
        Self::PinTab,
        Self::UnpinTab,
        Self::Help,
        Self::HelpShortcuts,
        Self::About,
    ];

    pub const EXPORT: &'static [CommandId] = &[
        Self::ExportVanillaServer,
        Self::ExportVanillaClient,
        Self::ExportEoserv,
        Self::ExportDeep,
    ];
}

fn spec(
    caption: &str,
    shortcut: Option<Shortcut>,
    icon: Option<usize>,
    checked: Option<bool>,
    action: CommandAction,
) -> CommandSpec {
    CommandSpec {
        caption: caption.to_owned(),
        shortcut,
        icon,
        enabled: true,
        checked,
        action,
    }
}

/// The one registry entry for a fixed menu/palette command.
pub fn spec_for(id: CommandId) -> CommandSpec {
    use CommandAction::{Help, Menu, View};
    match id {
        CommandId::NewProject => spec(
            "&New Project\u{2026}",
            Some(Shortcut::command('n')),
            Some(icon::NEW),
            None,
            Menu(MenuMsg::NewProject),
        ),
        CommandId::OpenProject => spec(
            "&Open Project\u{2026}",
            Some(Shortcut::command('o')),
            Some(icon::OPEN),
            None,
            Menu(MenuMsg::OpenProject),
        ),
        CommandId::NewScreen => spec(
            "New &Screen\u{2026}",
            None,
            Some(icon::INTERFACE),
            None,
            Menu(MenuMsg::NewScreen),
        ),
        CommandId::Save => {
            let mut s = spec(
                "&Save",
                Some(Shortcut::command('s')),
                Some(icon::SAVE),
                None,
                Menu(MenuMsg::Save),
            );
            s.enabled = false;
            s
        }
        CommandId::SaveAll => {
            let mut s = spec(
                "Save &All",
                Some(Shortcut::new(
                    bevel::Key::Char('s'),
                    bevel::Modifiers {
                        shift: true,
                        ..bevel::Modifiers::CTRL
                    },
                )),
                Some(icon::SAVE_ALL),
                None,
                Menu(MenuMsg::SaveAll),
            );
            s.enabled = false;
            s
        }
        CommandId::CloseDocument => {
            let mut s = spec(
                "&Close Document",
                Some(Shortcut::command('w')),
                None,
                None,
                Menu(MenuMsg::CloseDocument),
            );
            s.enabled = false;
            s
        }
        CommandId::CloseProject => {
            let mut s = spec(
                "&Close Project",
                None,
                None,
                None,
                Menu(MenuMsg::CloseProject),
            );
            s.enabled = false;
            s
        }
        CommandId::Exit => spec("E&xit", None, None, None, Menu(MenuMsg::Exit)),
        CommandId::Undo => {
            let mut s = spec(
                "&Undo",
                Some(Shortcut::command('z')),
                Some(icon::UNDO),
                None,
                Menu(MenuMsg::Undo),
            );
            s.enabled = false;
            s
        }
        CommandId::Redo => {
            let mut s = spec(
                "&Redo",
                Some(Shortcut::new(bevel::Key::Char('y'), bevel::Modifiers::CTRL)),
                Some(icon::REDO),
                None,
                Menu(MenuMsg::Redo),
            );
            s.enabled = false;
            s
        }
        CommandId::Cut => {
            let mut s = spec(
                "Cu&t",
                Some(Shortcut::command('x')),
                Some(icon::CUT),
                None,
                Menu(MenuMsg::Cut),
            );
            s.enabled = false;
            s
        }
        CommandId::Copy => {
            let mut s = spec(
                "&Copy",
                Some(Shortcut::command('c')),
                Some(icon::COPY),
                None,
                Menu(MenuMsg::Copy),
            );
            s.enabled = false;
            s
        }
        CommandId::Paste => {
            let mut s = spec(
                "&Paste",
                Some(Shortcut::command('v')),
                Some(icon::PASTE),
                None,
                Menu(MenuMsg::Paste),
            );
            s.enabled = false;
            s
        }
        CommandId::Delete => {
            let mut s = spec(
                "&Delete",
                Some(Shortcut::new(bevel::Key::Delete, bevel::Modifiers::NONE)),
                Some(icon::DELETE),
                None,
                Menu(MenuMsg::Delete),
            );
            s.enabled = false;
            s
        }
        CommandId::SelectNone => {
            let mut s = spec(
                "Select &None",
                None,
                Some(icon::SELECT),
                None,
                Menu(MenuMsg::SelectNone),
            );
            s.enabled = false;
            s
        }
        CommandId::SelectAll => {
            let mut s = spec(
                "Select &All",
                Some(Shortcut::command('a')),
                Some(icon::SELECT),
                None,
                Menu(MenuMsg::SelectAll),
            );
            s.enabled = false;
            s
        }
        CommandId::MirrorLeftRight => {
            let mut s = spec(
                "Mirror &Left-Right",
                Some(Shortcut::new(
                    bevel::Key::Char('h'),
                    bevel::Modifiers {
                        shift: true,
                        ..bevel::Modifiers::CTRL
                    },
                )),
                Some(icon::SELECT),
                None,
                Menu(MenuMsg::MirrorLeftRight),
            );
            s.enabled = false;
            s
        }
        CommandId::MirrorTopBottom => {
            let mut s = spec(
                "Mirror &Top-Bottom",
                Some(Shortcut::new(
                    bevel::Key::Char('j'),
                    bevel::Modifiers {
                        shift: true,
                        ..bevel::Modifiers::CTRL
                    },
                )),
                Some(icon::SELECT),
                None,
                Menu(MenuMsg::MirrorTopBottom),
            );
            s.enabled = false;
            s
        }
        CommandId::Back => {
            let mut s = spec(
                "&Back",
                Some(Shortcut::new(bevel::Key::Left, bevel::Modifiers::ALT)),
                Some(icon::BACK),
                None,
                View(ViewMsg::MapBack),
            );
            s.enabled = false;
            s
        }
        CommandId::Forward => {
            let mut s = spec(
                "&Forward",
                Some(Shortcut::new(bevel::Key::Right, bevel::Modifiers::ALT)),
                Some(icon::FORWARD),
                None,
                View(ViewMsg::MapForward),
            );
            s.enabled = false;
            s
        }
        CommandId::NextProblem => spec(
            "Next &Problem",
            Some(Shortcut::key(bevel::Key::F(8))),
            Some(icon::ERROR),
            None,
            Menu(MenuMsg::NextProblem),
        ),
        CommandId::PreviousProblem => spec(
            "Previous Pro&blem",
            Some(Shortcut::new(bevel::Key::F(8), bevel::Modifiers::SHIFT)),
            Some(icon::ERROR),
            None,
            Menu(MenuMsg::PreviousProblem),
        ),
        CommandId::Find => {
            let mut s = spec(
                "&Find\u{2026}",
                Some(Shortcut::command('f')),
                Some(icon::FIND),
                None,
                Menu(MenuMsg::Find),
            );
            s.enabled = false;
            s
        }
        CommandId::FindNext => {
            let mut s = spec(
                "Find &Next",
                Some(Shortcut::new(bevel::Key::F(3), bevel::Modifiers::NONE)),
                Some(icon::FIND),
                None,
                Menu(MenuMsg::FindNext),
            );
            s.enabled = false;
            s
        }
        CommandId::FindPrevious => {
            let mut s = spec(
                "Find &Previous",
                Some(Shortcut::new(bevel::Key::F(3), bevel::Modifiers::SHIFT)),
                Some(icon::FIND),
                None,
                Menu(MenuMsg::FindPrevious),
            );
            s.enabled = false;
            s
        }
        CommandId::GoTo => {
            let mut s = spec(
                "&Go To\u{2026}",
                Some(Shortcut::ctrl(',')),
                None,
                None,
                Menu(MenuMsg::GoTo),
            );
            s.enabled = false;
            s
        }
        CommandId::InsertReference => {
            let mut s = spec(
                "Insert &Reference\u{2026}",
                Some(Shortcut::new(
                    bevel::Key::Char('i'),
                    bevel::Modifiers {
                        shift: true,
                        ..bevel::Modifiers::CTRL
                    },
                )),
                None,
                None,
                Menu(MenuMsg::InsertReference),
            );
            s.enabled = false;
            s
        }
        CommandId::ViewProject => spec(
            "&Project",
            None,
            None,
            Some(true),
            View(ViewMsg::TogglePanel(PanelKind::Project)),
        ),
        CommandId::ViewProblems => spec(
            "Pro&blems",
            None,
            None,
            Some(true),
            View(ViewMsg::TogglePanel(PanelKind::Problems)),
        ),
        CommandId::ViewOutput => spec(
            "&Output",
            None,
            None,
            Some(true),
            View(ViewMsg::TogglePanel(PanelKind::Output)),
        ),
        CommandId::ViewFind => spec(
            "&Find",
            None,
            None,
            Some(true),
            View(ViewMsg::TogglePanel(PanelKind::Find)),
        ),
        CommandId::ViewGit => spec(
            "&Git",
            None,
            None,
            Some(true),
            View(ViewMsg::TogglePanel(PanelKind::Git)),
        ),
        CommandId::ViewStartPage => spec(
            "Start &Page",
            None,
            None,
            None,
            Menu(MenuMsg::ShowStartPage),
        ),
        CommandId::ResetLayout => spec(
            "Reset &Layout",
            None,
            None,
            None,
            View(ViewMsg::ResetLayout),
        ),
        CommandId::ZoomIn => {
            let mut s = spec(
                "Zoom &In",
                Some(Shortcut::ctrl('=')),
                Some(icon::ZOOM_IN),
                None,
                View(ViewMsg::MapZoomIn),
            );
            s.enabled = false;
            s
        }
        CommandId::ZoomOut => {
            let mut s = spec(
                "Zoom &Out",
                Some(Shortcut::ctrl('-')),
                Some(icon::ZOOM_OUT),
                None,
                View(ViewMsg::MapZoomOut),
            );
            s.enabled = false;
            s
        }
        CommandId::ZoomActual => {
            let mut s = spec(
                "&Actual Size",
                Some(Shortcut::ctrl('0')),
                Some(icon::ZOOM_ACTUAL),
                None,
                View(ViewMsg::MapZoomActual),
            );
            s.enabled = false;
            s
        }
        CommandId::IsoGrid => {
            let mut s = spec(
                "Iso &Grid",
                None,
                Some(icon::GRID),
                Some(false),
                View(ViewMsg::ToggleMapGrid),
            );
            s.enabled = false;
            s
        }
        CommandId::SpecsLayer => {
            let mut s = spec(
                "Specs &Layer",
                None,
                Some(icon::SPECS),
                Some(false),
                View(ViewMsg::ToggleMapSpecs),
            );
            s.enabled = false;
            s
        }
        CommandId::Minimap => {
            let mut s = spec(
                "&Minimap",
                None,
                Some(icon::MAPS),
                Some(false),
                View(ViewMsg::ToggleMapMinimap),
            );
            s.enabled = false;
            s
        }
        CommandId::Walkability => {
            let mut s = spec(
                "&Walkability",
                None,
                Some(icon::WALKABILITY),
                Some(false),
                View(ViewMsg::ToggleMapWalkability),
            );
            s.enabled = false;
            s
        }
        CommandId::ClientView => spec(
            "Client &View",
            None,
            None,
            Some(true),
            View(ViewMsg::ToggleClientView),
        ),
        CommandId::TryIt => {
            let mut s = spec(
                "Try &It",
                Some(Shortcut::key(bevel::Key::F(5))),
                None,
                None,
                Menu(MenuMsg::TryIt),
            );
            s.enabled = false;
            s
        }
        CommandId::CommandPalette => spec(
            "Command &Palette\u{2026}",
            Some(Shortcut::command('p')),
            None,
            None,
            Menu(MenuMsg::ShowPalette),
        ),
        CommandId::Validate => {
            let mut s = spec("&Validate", None, None, None, Menu(MenuMsg::Validate));
            s.enabled = false;
            s
        }
        CommandId::ImportProject => spec(
            "&Import\u{2026}",
            None,
            Some(icon::IMPORT),
            None,
            Menu(MenuMsg::ImportProject),
        ),
        CommandId::ExportVanillaServer => spec(
            "&Vanilla Server\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ExportProject(0)),
        ),
        CommandId::ExportVanillaClient => spec(
            "&Vanilla Client\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ExportProject(1)),
        ),
        CommandId::ExportEoserv => spec(
            "&EOSERV / etheos\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ExportProject(2)),
        ),
        CommandId::ExportDeep => spec(
            "&Deep (EoPub serv_*.epf)\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ExportProject(3)),
        ),
        CommandId::ExportClientDrawing => spec(
            "Export &Client Drawing\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ExportClientDrawing),
        ),
        CommandId::ExportGui => spec(
            "Export &Interface\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ExportGui),
        ),
        CommandId::UpdateSchemas => {
            let mut s = spec(
                "Update &Schemas from Preset\u{2026}",
                None,
                None,
                None,
                Menu(MenuMsg::UpdateSchemas),
            );
            s.enabled = false;
            s
        }
        CommandId::BuildProject => {
            let mut s = spec(
                "&Build Project\u{2026}",
                Some(Shortcut::key(bevel::Key::F(7))),
                Some(icon::BUILD),
                None,
                Menu(MenuMsg::BuildProject),
            );
            s.enabled = false;
            s
        }
        CommandId::BuildAll => {
            let mut s = spec(
                "Build &All",
                None,
                Some(icon::BUILD),
                None,
                Menu(MenuMsg::BuildAll),
            );
            s.enabled = false;
            s
        }
        CommandId::ManageTargets => {
            let mut s = spec(
                "Manage &Targets\u{2026}",
                None,
                None,
                None,
                Menu(MenuMsg::ManageTargets),
            );
            s.enabled = false;
            s
        }
        CommandId::GitCommit => {
            let mut s = spec(
                "&Commit",
                None,
                Some(icon::GIT_COMMIT),
                None,
                Menu(MenuMsg::GitCommit),
            );
            s.enabled = false;
            s
        }
        CommandId::GitPull => {
            let mut s = spec(
                "&Pull",
                None,
                Some(icon::GIT_PULL),
                None,
                Menu(MenuMsg::GitPull),
            );
            s.enabled = false;
            s
        }
        CommandId::GitPush => {
            let mut s = spec(
                "Pus&h",
                None,
                Some(icon::GIT_PUSH),
                None,
                Menu(MenuMsg::GitPush),
            );
            s.enabled = false;
            s
        }
        CommandId::GitFetch => {
            let mut s = spec(
                "&Fetch",
                None,
                Some(icon::GIT_FETCH),
                None,
                Menu(MenuMsg::GitFetch),
            );
            s.enabled = false;
            s
        }
        CommandId::GitSwitchBranch => {
            let mut s = spec(
                "&Switch Branch\u{2026}",
                None,
                Some(icon::GIT_SWITCH),
                None,
                Menu(MenuMsg::GitSwitchBranch),
            );
            s.enabled = false;
            s
        }
        CommandId::GitNewBranch => {
            let mut s = spec(
                "&New Branch\u{2026}",
                None,
                Some(icon::GIT_BRANCH),
                None,
                Menu(MenuMsg::GitNewBranch),
            );
            s.enabled = false;
            s
        }
        CommandId::GitHistory => {
            let mut s = spec(
                "&History",
                None,
                Some(icon::GIT_HISTORY),
                None,
                Menu(MenuMsg::GitHistory),
            );
            s.enabled = false;
            s
        }
        CommandId::GitInitialize => {
            let mut s = spec(
                "&Initialize Repository",
                None,
                Some(icon::GIT_INIT),
                None,
                Menu(MenuMsg::GitInitialize),
            );
            s.enabled = false;
            s
        }
        CommandId::Options => spec(
            "&Options\u{2026}",
            None,
            Some(icon::OPTIONS),
            None,
            Menu(MenuMsg::Options),
        ),
        CommandId::CloseAllDocuments => spec(
            "&Close All Documents",
            None,
            None,
            None,
            Menu(MenuMsg::CloseAllDocuments),
        ),
        CommandId::CloseOthers => spec(
            "Close &Others",
            None,
            None,
            None,
            Menu(MenuMsg::CloseOthers),
        ),
        CommandId::ReopenClosedTab => spec(
            "&Reopen Closed Tab",
            Some(Shortcut::new(
                bevel::Key::Char('t'),
                bevel::Modifiers {
                    shift: true,
                    ..bevel::Modifiers::CTRL
                },
            )),
            None,
            None,
            Menu(MenuMsg::ReopenClosedTab),
        ),
        CommandId::ShowInProjectTree => spec(
            "Show in Project &Tree",
            Some(Shortcut::new(
                bevel::Key::Char('l'),
                bevel::Modifiers {
                    shift: true,
                    ..bevel::Modifiers::CTRL
                },
            )),
            None,
            None,
            Menu(MenuMsg::ShowInProjectTree),
        ),
        CommandId::NextDocument => spec(
            "&Next Document",
            Some(Shortcut::new(bevel::Key::Tab, bevel::Modifiers::CTRL)),
            None,
            None,
            Menu(MenuMsg::NextDocument),
        ),
        CommandId::PreviousDocument => spec(
            "&Previous Document",
            Some(Shortcut::new(
                bevel::Key::Tab,
                bevel::Modifiers {
                    shift: true,
                    ..bevel::Modifiers::CTRL
                },
            )),
            None,
            None,
            Menu(MenuMsg::PreviousDocument),
        ),
        CommandId::SplitEditor => {
            let mut s = spec(
                "&Split Editor",
                Some(Shortcut::new(
                    bevel::Key::Char('\\'),
                    bevel::Modifiers::CTRL,
                )),
                None,
                None,
                Menu(MenuMsg::SplitEditor),
            );
            s.enabled = false;
            s
        }
        CommandId::CloseSplit => {
            let mut s = spec(
                "&Close Split",
                Some(Shortcut::new(
                    bevel::Key::Char('\\'),
                    bevel::Modifiers {
                        shift: true,
                        ..bevel::Modifiers::CTRL
                    },
                )),
                None,
                None,
                Menu(MenuMsg::CloseSplit),
            );
            s.enabled = false;
            s
        }
        CommandId::MoveTabToOtherGroup => {
            let mut s = spec(
                "Move Tab to &Other Group",
                Some(Shortcut::new(
                    bevel::Key::Right,
                    bevel::Modifiers {
                        ctrl: true,
                        alt: true,
                        ..bevel::Modifiers::NONE
                    },
                )),
                None,
                None,
                Menu(MenuMsg::MoveTabToOtherGroup),
            );
            s.enabled = false;
            s
        }
        CommandId::PinTab => {
            let mut s = spec("&Pin Tab", None, None, None, Menu(MenuMsg::PinTab));
            s.enabled = false;
            s
        }
        CommandId::UnpinTab => {
            let mut s = spec("&Unpin Tab", None, None, None, Menu(MenuMsg::UnpinTab));
            s.enabled = false;
            s
        }
        CommandId::Help => spec(
            "&EO Studio Help",
            None,
            Some(icon::HELP),
            None,
            Help(crate::msg::HelpMsg::Help),
        ),
        CommandId::HelpShortcuts => spec(
            "&Keyboard and Mouse",
            Some(Shortcut::key(bevel::Key::F(1))),
            Some(icon::HELP),
            None,
            Help(crate::msg::HelpMsg::Help),
        ),
        CommandId::About => spec(
            "&About EO Studio",
            None,
            Some(icon::ABOUT),
            None,
            Help(crate::msg::HelpMsg::About),
        ),
    }
}

/// A menu item from the registry, for menus to use instead of hand-building captions.
pub fn item(id: CommandId) -> bevel::MenuItem<Msg> {
    spec_for(id).menu_item()
}

/// Dynamic Export submenu entries.
pub fn export_specs() -> Vec<CommandSpec> {
    CommandId::EXPORT.iter().map(|id| spec_for(*id)).collect()
}

/// A build-target command from the manifest, shown with its plain display
/// name while keeping the manifest key for the action.
pub fn build_target_spec(name: &str, label: &str) -> CommandSpec {
    spec(
        &format!("Build {}", esc(label)),
        None,
        Some(icon::BUILD),
        None,
        CommandAction::Menu(MenuMsg::BuildTarget(name.to_owned())),
    )
}

/// A Window menu / palette command that activates an open document tab.
pub fn document_spec(key: &DocKey, title: &str) -> CommandSpec {
    spec(
        &esc(title),
        None,
        None,
        None,
        CommandAction::Menu(MenuMsg::ActivateDocument(key.clone())),
    )
}

/// A recent-project command.
pub fn recent_spec(entry: &str) -> CommandSpec {
    spec(
        &esc(&crate::display::recent_project_caption_short(entry)),
        None,
        None,
        None,
        CommandAction::Menu(MenuMsg::OpenRecent(PathBuf::from(entry))),
    )
}

/// Adds a command for a plain (non-record) action.
fn plain_command(label: String, action: MenuMsg) -> CommandSpec {
    spec(&esc(&label), None, None, None, CommandAction::Menu(action))
}

/// Live context used to decide which commands the palette offers. It mirrors
/// the state the menus are enabled from so the two cannot disagree.
#[derive(Debug, Clone, Copy, Default)]
pub struct CommandAvailability {
    pub has_project: bool,
    pub document_count: usize,
    pub can_undo: bool,
    pub can_redo: bool,
    pub active_map: bool,
    pub active_screen: bool,
    #[allow(dead_code)]
    pub has_map_selection: bool,
    #[allow(dead_code)]
    pub has_map_paste: bool,
    #[allow(dead_code)]
    pub has_clipboard: bool,
    pub can_cut: bool,
    pub can_copy: bool,
    pub can_paste: bool,
    pub can_delete: bool,
    pub can_select_none: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub git_repo: bool,
    pub has_build_targets: bool,
    pub document_split: bool,
    pub can_split_document: bool,
    pub can_move_document: bool,
    pub can_pin_tab: bool,
    pub can_unpin_tab: bool,
}

/// Whether a fixed command can run in the current context.
pub fn command_enabled(id: CommandId, availability: &CommandAvailability) -> bool {
    let a = availability;
    match id {
        CommandId::NewProject
        | CommandId::OpenProject
        | CommandId::Exit
        | CommandId::ViewProject
        | CommandId::ViewProblems
        | CommandId::ViewOutput
        | CommandId::ViewFind
        | CommandId::ViewGit
        | CommandId::ViewStartPage
        | CommandId::ResetLayout
        | CommandId::ImportProject
        | CommandId::Options
        | CommandId::Help
        | CommandId::HelpShortcuts
        | CommandId::About
        | CommandId::CommandPalette
        | CommandId::ClientView => true,
        CommandId::NewScreen => a.has_project,
        CommandId::TryIt => a.has_project && a.active_screen,
        CommandId::Save
        | CommandId::SaveAll
        | CommandId::CloseProject
        | CommandId::Find
        | CommandId::FindNext
        | CommandId::FindPrevious
        | CommandId::GoTo
        | CommandId::InsertReference
        | CommandId::Validate
        | CommandId::ExportVanillaServer
        | CommandId::ExportVanillaClient
        | CommandId::ExportEoserv
        | CommandId::ExportDeep
        | CommandId::ExportClientDrawing
        | CommandId::ExportGui
        | CommandId::UpdateSchemas
        | CommandId::ManageTargets
        | CommandId::NextProblem
        | CommandId::PreviousProblem
        | CommandId::ReopenClosedTab => a.has_project,
        CommandId::CloseDocument => a.document_count > 0,
        CommandId::CloseAllDocuments => a.document_count > 0,
        CommandId::CloseOthers => a.document_count > 1,
        CommandId::ShowInProjectTree => a.document_count > 0,
        CommandId::NextDocument | CommandId::PreviousDocument => a.document_count > 1,
        CommandId::SplitEditor => a.can_split_document,
        CommandId::CloseSplit => a.document_split,
        CommandId::MoveTabToOtherGroup => a.can_move_document,
        CommandId::PinTab => a.can_pin_tab,
        CommandId::UnpinTab => a.can_unpin_tab,
        CommandId::Undo => a.can_undo,
        CommandId::Redo => a.can_redo,
        CommandId::Cut => a.can_cut,
        CommandId::Copy => a.can_copy,
        CommandId::Delete => a.can_delete,
        CommandId::SelectNone => a.can_select_none,
        CommandId::SelectAll => a.active_map,
        CommandId::MirrorLeftRight | CommandId::MirrorTopBottom => {
            a.has_map_selection || a.has_map_paste
        }
        CommandId::Paste => a.can_paste,
        CommandId::Back => a.can_back,
        CommandId::Forward => a.can_forward,
        CommandId::ZoomIn
        | CommandId::ZoomOut
        | CommandId::ZoomActual
        | CommandId::IsoGrid
        | CommandId::SpecsLayer
        | CommandId::Minimap
        | CommandId::Walkability => a.active_map,
        CommandId::BuildProject | CommandId::BuildAll => a.has_project && a.has_build_targets,
        CommandId::GitCommit
        | CommandId::GitPull
        | CommandId::GitPush
        | CommandId::GitFetch
        | CommandId::GitSwitchBranch
        | CommandId::GitNewBranch
        | CommandId::GitHistory => a.has_project && a.git_repo,
        CommandId::GitInitialize => a.has_project && !a.git_repo,
    }
}

/// All palette commands for `project` (fixed registry commands plus the
/// project-driven record, document, target and tab commands). Fixed commands
/// carry their live `enabled` state; the palette hides disabled ones.
pub fn palette_specs(
    project: Option<&Project>,
    open_docs: &[(DocKey, String)],
    recent: &[String],
    availability: &CommandAvailability,
) -> Vec<CommandSpec> {
    let mut specs: Vec<CommandSpec> = CommandId::ALL
        .iter()
        .filter(|id| !matches!(id, CommandId::CommandPalette))
        .map(|id| {
            let mut s = spec_for(*id);
            s.enabled = command_enabled(*id, availability);
            if matches!(id, CommandId::NewProject) && project.is_some() {
                // Ctrl+N creates a record in the tree once a project is open.
                s.shortcut = None;
            }
            s
        })
        .collect();
    // Recent projects are menu actions too.
    for entry in recent {
        // The palette is a flat list, so name the action and show the
        // project's display caption instead of its raw path.
        let mut recent = recent_spec(entry);
        recent.caption = esc(&format!(
            "Open Recent Project: {}",
            crate::display::recent_project_caption_short(entry)
        ));
        specs.push(recent);
    }
    // Open document tabs (Window menu).
    for (key, title) in open_docs {
        specs.push(document_spec(key, title));
    }
    let Some(project) = project else {
        return specs;
    };
    // Build targets.
    for name in eostudio_core::project::ordered_target_names(&project.manifest.targets) {
        if let Some(target) = project.manifest.targets.get(&name) {
            specs.push(build_target_spec(
                &name,
                crate::display::target_name(target.format),
            ));
        }
    }
    // Add <record type> for every creatable table, plus maps, quests and help pages.
    for table in project.tables.keys() {
        let mut spec = plain_command(
            format!("Add {}", crate::display::table_singular_title(table)),
            MenuMsg::AddRecord(table.clone()),
        );
        spec.enabled = eostudio_core::edit::create_record_command(project, table).is_ok();
        specs.push(spec);
        let mut bulk = plain_command(
            format!(
                "Edit Multiple {}\u{2026}",
                crate::display::table_title(table)
            ),
            MenuMsg::BulkEdit(table.clone()),
        );
        bulk.enabled = !table.is_empty();
        specs.push(bulk);
    }
    for table in ["maps", "quests", "help"] {
        specs.push(plain_command(
            format!("Add {}", crate::display::table_singular_title(table)),
            MenuMsg::AddRecord(table.to_owned()),
        ));
    }
    // Open <document> kinds.
    specs.push(plain_command(
        "Open Formulas".to_owned(),
        MenuMsg::OpenDocument(DocKey::Formulas),
    ));
    for table in project.schemas.keys() {
        specs.push(plain_command(
            format!("Open {} Schema", crate::display::table_title(table)),
            MenuMsg::OpenDocument(DocKey::Schema(table.clone())),
        ));
    }
    for file in project.graphics.files.keys() {
        specs.push(plain_command(
            format!("Open {}", project.gfx_display_name(file)),
            MenuMsg::OpenDocument(DocKey::Gfx(file.clone())),
        ));
    }
    for file in project.client_files.keys() {
        if let Some(relative) = crate::documents::client_document_key(file) {
            specs.push(plain_command(
                format!(
                    "Open {}",
                    crate::display::client_file_title_in(Some(project), &relative)
                ),
                MenuMsg::OpenDocument(DocKey::Text(relative)),
            ));
        }
    }
    specs
}
