//! One command registry shared by the main menus and the command palette
//! (Ctrl+P / Cmd+P). Every fixed menu action has a [`CommandId`] and a
//! [`CommandSpec`]; menu construction reads the same specs, and the palette
//! adds project-driven "Add <record>" and "Open <document>" commands built from
//! the live project.

use std::path::PathBuf;

use bevel::{PickList, PickRow, Shortcut, Ui};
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
            Self::Help(message) => Msg::Help(*message),
        }
    }
}

impl CommandSpec {
    /// Plain palette label with the mnemonic marker removed. Import/Export entries
    /// share their submenu captions, so the flat palette names their submenu too.
    pub fn palette_label(&self) -> String {
        let label = plain_caption(&self.caption);
        match &self.action {
            CommandAction::Menu(MenuMsg::ImportProject(_)) => format!("Import {label}"),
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
    Find,
    FindNext,
    FindPrevious,
    GoTo,
    ViewProject,
    ViewProblems,
    ViewOutput,
    ResetLayout,
    ZoomIn,
    ZoomOut,
    ZoomActual,
    IsoGrid,
    SpecsLayer,
    CommandPalette,
    Validate,
    ImportVanillaServer,
    ImportVanillaClient,
    ImportEoserv,
    ImportDeep,
    ExportVanillaServer,
    ExportVanillaClient,
    ExportEoserv,
    ExportDeep,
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
    NextDocument,
    PreviousDocument,
    Help,
    About,
}

impl CommandId {
    pub const ALL: &'static [CommandId] = &[
        Self::NewProject,
        Self::OpenProject,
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
        Self::Find,
        Self::FindNext,
        Self::FindPrevious,
        Self::GoTo,
        Self::ViewProject,
        Self::ViewProblems,
        Self::ViewOutput,
        Self::ResetLayout,
        Self::ZoomIn,
        Self::ZoomOut,
        Self::ZoomActual,
        Self::IsoGrid,
        Self::SpecsLayer,
        Self::CommandPalette,
        Self::Validate,
        Self::ImportVanillaServer,
        Self::ImportVanillaClient,
        Self::ImportEoserv,
        Self::ImportDeep,
        Self::ExportVanillaServer,
        Self::ExportVanillaClient,
        Self::ExportEoserv,
        Self::ExportDeep,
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
        Self::NextDocument,
        Self::PreviousDocument,
        Self::Help,
        Self::About,
    ];

    pub const IMPORT: &'static [CommandId] = &[
        Self::ImportVanillaServer,
        Self::ImportVanillaClient,
        Self::ImportEoserv,
        Self::ImportDeep,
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
                "&Go to\u{2026}",
                Some(Shortcut::ctrl(',')),
                None,
                None,
                Menu(MenuMsg::GoTo),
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
        CommandId::ImportVanillaServer => spec(
            "&Vanilla Server\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ImportProject(0)),
        ),
        CommandId::ImportVanillaClient => spec(
            "&Vanilla Client\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ImportProject(1)),
        ),
        CommandId::ImportEoserv => spec(
            "&EOSERV / etheos\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ImportProject(2)),
        ),
        CommandId::ImportDeep => spec(
            "&Deep (EoPub serv_*.epf)\u{2026}",
            None,
            None,
            None,
            Menu(MenuMsg::ImportProject(3)),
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
                None,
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
        CommandId::Help => spec(
            "&EO Studio Help",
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

/// Dynamic Import submenu entries.
pub fn import_specs() -> Vec<CommandSpec> {
    CommandId::IMPORT.iter().map(|id| spec_for(*id)).collect()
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
        &esc(entry),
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

/// All palette commands for `project` (fixed registry commands plus the
/// project-driven record, document, target and tab commands).
pub fn palette_specs(
    project: Option<&Project>,
    open_docs: &[(DocKey, String)],
    recent: &[String],
) -> Vec<CommandSpec> {
    let mut specs: Vec<CommandSpec> = CommandId::ALL
        .iter()
        .map(|id| {
            let mut s = spec_for(*id);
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
        specs.push(plain_command(
            format!("Add {}", crate::display::table_singular_title(table)),
            MenuMsg::AddRecord(table.clone()),
        ));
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

/// Fuzzy command filtering: exact/prefix/substring first, then in-order
/// subsequence matches with a gap penalty. Returns indices into `specs`.
pub fn filter_specs(specs: &[CommandSpec], query: &str) -> Vec<usize> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return (0..specs.len()).collect();
    }
    let needle_view: Vec<char> = needle.chars().collect();
    let mut scored: Vec<(i32, usize)> = specs
        .iter()
        .enumerate()
        .filter_map(|(index, spec)| {
            fuzzy_rank(&spec.palette_label().to_lowercase(), &needle, &needle_view)
                .map(|rank| (rank, index))
        })
        .collect();
    scored.sort_by_key(|&(rank, index)| (rank, index));
    scored.into_iter().map(|(_, index)| index).collect()
}

fn fuzzy_rank(haystack: &str, needle: &str, needle_chars: &[char]) -> Option<i32> {
    if haystack == needle {
        return Some(0);
    }
    if haystack.starts_with(needle) {
        return Some(10 + (haystack.len().saturating_sub(needle.len())) as i32);
    }
    if let Some(position) = haystack.find(needle) {
        return Some(100 + position as i32 * 2);
    }
    // In-order subsequence match: penalise the initial skip and gaps.
    let mut hay = haystack.chars().enumerate();
    let mut last = 0usize;
    let mut gaps = 0i32;
    let mut started = false;
    for &wanted in needle_chars {
        let mut found = None;
        for (index, ch) in hay.by_ref() {
            if ch == wanted {
                found = Some(index);
                break;
            }
        }
        let index = found?;
        if started {
            gaps = gaps.saturating_add(index.saturating_sub(last + 1) as i32);
        } else {
            gaps = gaps.saturating_add(index as i32);
            started = true;
        }
        last = index;
    }
    Some(1000 + gaps * 3 + last as i32)
}

/// The palette picker: a bevel `PickList` with an edit box, fuzzy rows and
/// right-aligned shortcut details.
pub fn build_pick_list() -> PickList<Msg> {
    PickList::new()
        .placeholder("Type a command")
        .empty_text("No matching commands")
        .width(560)
        .visible_rows(12)
        .image_size(16)
        .on_filter(|text| Msg::Palette(crate::msg::PaletteMsg::Filter(text)))
        .on_pick(|index| Msg::Palette(crate::msg::PaletteMsg::Pick(index)))
        .on_cancel(Msg::Palette(crate::msg::PaletteMsg::Cancel))
}

/// Picker rows for the shown specs.
pub fn pick_rows(specs: &[CommandSpec], shown: &[usize]) -> Vec<PickRow> {
    shown
        .iter()
        .filter_map(|&index| specs.get(index))
        .map(|spec| {
            let mut row = PickRow::new(spec.palette_label());
            if let Some(shortcut) = spec.shortcut {
                row = row.detail(shortcut.to_string());
            }
            if let Some(index) = spec.icon
                && let Some(icon) = crate::art::icons::Icon::ALL.get(index)
            {
                row = row.image(crate::art::icons::image(*icon));
            }
            row
        })
        .collect()
}

/// App-side palette state.
pub struct PaletteState {
    pub pick: bevel::Handle<PickList<Msg>>,
    pub specs: Vec<CommandSpec>,
    pub shown: Vec<usize>,
    pub filter: String,
    pub open: bool,
    pub last_filter_us: u128,
}

impl PaletteState {
    pub fn new(pick: bevel::Handle<PickList<Msg>>) -> Self {
        Self {
            pick,
            specs: Vec::new(),
            shown: Vec::new(),
            filter: String::new(),
            open: false,
            last_filter_us: 0,
        }
    }
}

/// Sets the picker rows and selection from the current state.
pub fn refresh_pick(ui: &mut Ui<Msg>, state: &mut PaletteState) {
    let rows = pick_rows(&state.specs, &state.shown);
    let pick = state.pick;
    ui[pick].set_rows(rows);
    ui.update_pick_list(pick);
}
