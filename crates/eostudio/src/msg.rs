//! Application messages, split by area so later milestones can extend each independently.

use std::path::PathBuf;

use bevel::{DockPanelState, ModalResult, NodeId, Point};
use eostudio::thumbs::ThumbReady;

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
    Tree(TreeMsg),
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

/// Project tree events: filter edits, lazy expansion, opening and thumbnails.
#[derive(Debug, Clone)]
pub enum TreeMsg {
    FilterChanged(String),
    Expand(NodeId),
    Collapse(NodeId),
    Activate(NodeId),
    Escape,
    ContextMenu(Point),
    ContextAction {
        action: TreeAction,
        node_key: String,
    },
    ThumbReady(ThumbReady),
    ThumbBatch,
}

/// Commands in a record row's context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeAction {
    Open,
    New,
    Duplicate,
    Delete,
    RenameKey,
    CopyKey,
}
