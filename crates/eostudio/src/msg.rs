//! Application messages, split by area so later milestones can extend each independently.

use std::path::PathBuf;

use bevel::{DockPanelState, ModalResult};

use crate::app::OpenProject;
use crate::documents::DocKey;

#[derive(Debug, Clone)]
pub enum Msg {
    Menu(MenuMsg),
    Dock(DockMsg),
    Project(ProjectMsg),
    Document(DocumentMsg),
    View(ViewMsg),
    Help(HelpMsg),
}

/// Commands from the menus and toolbar.
#[derive(Debug, Clone)]
pub enum MenuMsg {
    NewProject,
    OpenProject,
    OpenRecent(PathBuf),
    Save,
    CloseProject,
    Exit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Find,
    Validate,
    Unavailable(&'static str),
}

/// Events from the dock host.
#[derive(Debug, Clone)]
pub enum DockMsg {
    Close(String),
    Activate(String),
    StateChanged(String, DockPanelState),
    LayoutChanged,
    DocumentOrderChanged(Vec<String>),
}

/// Project opening: the path prompt, its result, and the background load.
#[derive(Debug, Clone)]
pub enum ProjectMsg {
    OpenDialogPath(String),
    OpenDialogResult(ModalResult),
    Loaded {
        token: u64,
        path: PathBuf,
        result: Result<Box<OpenProject>, String>,
    },
}

/// Document tab actions.
#[derive(Debug, Clone)]
pub enum DocumentMsg {
    #[allow(dead_code)] // exposed for tests and later milestones
    Open(DocKey),
    Activate(DocKey),
    CloseAll,
}

/// Tool panels that View can toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    Project,
    Problems,
    Output,
}

/// View menu actions.
#[derive(Debug, Clone, Copy)]
pub enum ViewMsg {
    TogglePanel(PanelKind),
    ResetLayout,
}

/// Help menu message boxes.
#[derive(Debug, Clone, Copy)]
pub enum HelpMsg {
    About,
    MessageBoxClosed,
}
