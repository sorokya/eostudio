//! Application messages, split by area so later milestones can extend each independently.

use std::path::PathBuf;
use std::time::Duration;

use bevel::{DockPanelState, KeyEvent, ModalResult, MouseEvent, NodeId, Point, Rect, Size};
use eostudio::thumbs::ThumbReady;
use eostudio_core::edit::{Command, FieldPath};
use eostudio_core::index::Source;
use eostudio_core::keys::Key;
use eostudio_core::validate::{Problem, Severity};
use eostudio_render::{Direction, NpcAction};

use crate::app::OpenProject;
use crate::documents::DocKey;
use crate::map_doc::LayerGroup;

#[derive(Debug, Clone)]
pub enum Msg {
    Menu(MenuMsg),
    Dock(DockMsg),
    Project(ProjectMsg),
    Document(DocumentMsg),
    View(ViewMsg),
    Help(HelpMsg),
    Editor(EditorMsg),
    Tree(TreeMsg),
    Problems(ProblemsMsg),
    Goto(GotoMsg),
    #[allow(dead_code)] // exercised by Harness tests and available for scripted edits
    Command(CommandMsg),
    Ref(RefMsg),
    Map(MapMsg),
    Preview(PreviewMsg),
    Formula(FormulaMsg),
}

/// Which formula-document picker opened the reusable record picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormulaPick {
    Class,
    Weapon,
    Armor,
    Defender,
}

/// Events from the Formulas document (formula editor, sample variables and simulator).
#[derive(Debug, Clone)]
pub enum FormulaMsg {
    Select {
        doc: DocKey,
        row: usize,
    },
    ExpressionChanged {
        doc: DocKey,
        text: String,
    },
    ResetDefault {
        doc: DocKey,
    },
    VariableEdited {
        doc: DocKey,
        row: usize,
        text: String,
    },
    Pick {
        doc: DocKey,
        pick: FormulaPick,
    },
    Picked {
        doc: DocKey,
        pick: FormulaPick,
        key: Option<Key>,
    },
    SimLevel {
        doc: DocKey,
        value: i32,
    },
    AutoStats {
        doc: DocKey,
        enabled: bool,
    },
    BaseStat {
        doc: DocKey,
        index: usize,
        value: i32,
    },
    SimRounds {
        doc: DocKey,
        value: i32,
    },
    SimSeed {
        doc: DocKey,
        value: i32,
    },
    SimParty {
        doc: DocKey,
        value: i32,
    },
    Run {
        doc: DocKey,
    },
}

/// Events from a read-only map document.
#[derive(Debug, Clone)]
#[allow(dead_code)] // SetZoom and CenterOn remain available for scripted tests/callers
pub enum MapMsg {
    Mouse {
        doc: DocKey,
        event: MouseEvent,
    },
    Key {
        doc: DocKey,
        event: KeyEvent,
    },
    Resize {
        doc: DocKey,
        size: Size,
    },
    Frame {
        doc: DocKey,
        since: Duration,
    },
    ToggleLayer {
        doc: DocKey,
        group: LayerGroup,
        visible: bool,
    },
    ToggleOverlays {
        doc: DocKey,
        visible: bool,
    },
    ToggleAnimate {
        doc: DocKey,
        animate: bool,
    },
    SetZoom {
        doc: DocKey,
        zoom: u16,
    },
    ZoomIn {
        doc: DocKey,
    },
    ZoomOut {
        doc: DocKey,
    },
    ZoomActual {
        doc: DocKey,
    },
    ToggleGrid {
        doc: DocKey,
        visible: bool,
    },
    ToggleSpecs {
        doc: DocKey,
        visible: bool,
    },
    CenterOn {
        doc: DocKey,
        tile: Option<(i32, i32)>,
    },
    PickActivation(usize),
    PickCancel,
    HighlightExpired {
        doc: DocKey,
        token: u64,
    },
}

/// Which animated record preview a frame message belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewPart {
    Npc,
    Spell,
}

/// Events from the record editor's preview panels.
#[derive(Debug, Clone)]
pub enum PreviewMsg {
    NpcDirection {
        doc: DocKey,
        direction: Direction,
    },
    NpcAction {
        doc: DocKey,
        action: NpcAction,
    },
    NpcAnimate {
        doc: DocKey,
        animate: bool,
    },
    ItemDirection {
        doc: DocKey,
        direction: Direction,
    },
    SpellPlay {
        doc: DocKey,
        playing: bool,
    },
    SpellLoop {
        doc: DocKey,
        looping: bool,
    },
    Frame {
        doc: DocKey,
        part: PreviewPart,
        since: Duration,
    },
}

impl PreviewMsg {
    pub fn doc(&self) -> &DocKey {
        match self {
            Self::NpcDirection { doc, .. }
            | Self::NpcAction { doc, .. }
            | Self::NpcAnimate { doc, .. }
            | Self::ItemDirection { doc, .. }
            | Self::SpellPlay { doc, .. }
            | Self::SpellLoop { doc, .. }
            | Self::Frame { doc, .. } => doc,
        }
    }
}

/// Events from reference fields and the reusable record picker (M3 A5).
#[derive(Debug, Clone)]
pub enum RefMsg {
    /// Open the picker for a reference field, optionally pre-filtered by a typed character.
    OpenPicker {
        doc: DocKey,
        path: FieldPath,
        filter: Option<String>,
    },
    /// Open the picker for a reference cell in a list grid, anchored at the cell's
    /// rectangle in form-client coordinates.
    OpenGridPicker {
        doc: DocKey,
        path: FieldPath,
        row: usize,
        col: usize,
        anchor: Rect,
        filter: Option<String>,
    },
    /// Follow the reference in the focused grid cell (F12).
    FollowFocused,
    /// The picker picked a row from the active table's entry list.
    Picked(usize),
    /// The picker was dismissed without a pick.
    Cancelled,
    /// Clear a reference to `(none)`.
    Clear { doc: DocKey, path: FieldPath },
    /// A background thumbnail finished decoding.
    ThumbReady(ThumbReady),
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
    GoTo,
    Validate,
    Unavailable(&'static str),
}

/// Events from the dock host.
#[derive(Debug, Clone)]
pub enum DockMsg {
    CloseRequested(String),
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
    /// The "Save changes?" prompt for a dirty document was answered.
    ClosePromptResult(ModalResult),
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
    MapZoomIn,
    MapZoomOut,
    MapZoomActual,
    ToggleMapGrid,
    ToggleMapSpecs,
}

/// Help menu message boxes.
#[derive(Debug, Clone, Copy)]
pub enum HelpMsg {
    About,
    MessageBoxClosed,
}

/// Core edit commands dispatched through the app's normal per-document edit path.
#[allow(dead_code)] // exercised by Harness tests and available for scripted edits
#[derive(Debug, Clone)]
pub enum CommandMsg {
    Apply {
        doc: DocKey,
        command: Command,
        coalesce: bool,
    },
}

/// Events from the generated record form.
#[derive(Debug, Clone)]
pub enum EditorMsg {
    /// A spin edit committed an integer value.
    Int {
        doc: DocKey,
        path: FieldPath,
        value: i64,
    },
    /// A text edit for an integer outside the spin range committed text.
    IntText {
        doc: DocKey,
        path: FieldPath,
        text: String,
    },
    /// A string edit changed value; `coalesce` merges a typing burst.
    Str {
        doc: DocKey,
        path: FieldPath,
        value: String,
        coalesce: bool,
    },
    /// A check box toggled.
    Bool {
        doc: DocKey,
        path: FieldPath,
        value: bool,
    },
    /// A combo picked `row` in the schema enum's variant list.
    Enum {
        doc: DocKey,
        path: FieldPath,
        row: usize,
    },
    /// A grid cell was committed with text.
    Cell {
        doc: DocKey,
        path: FieldPath,
        row: usize,
        col: usize,
        text: String,
    },
    /// Add a row to the grid's list.
    AddRow { doc: DocKey, path: FieldPath },
    /// Remove the grid's selected row.
    RemoveRow { doc: DocKey, path: FieldPath },
    /// Move the grid's selected row by one position.
    MoveRow {
        doc: DocKey,
        path: FieldPath,
        delta: i32,
    },
    /// Open the record a reference field points at.
    OpenRef { doc: DocKey, path: FieldPath },
    /// Open the source record of a "Used by" row.
    OpenSource { source: Source },
    /// A grid cell selection moved; nested grids under `path` follow `row`.
    GridSelected {
        doc: DocKey,
        path: FieldPath,
        row: usize,
    },
    /// Add a row to a list nested inside an outer list row.
    NestedAddRow {
        doc: DocKey,
        outer_path: FieldPath,
        field_name: String,
    },
    /// Remove the selected row of a nested list.
    NestedRemoveRow {
        doc: DocKey,
        outer_path: FieldPath,
        field_name: String,
    },
    /// Move the selected row of a nested list.
    NestedMoveRow {
        doc: DocKey,
        outer_path: FieldPath,
        field_name: String,
        delta: i32,
    },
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
}

/// Events from the Problems panel and its debounced validation.
#[derive(Debug, Clone)]
pub enum ProblemsMsg {
    /// The debounce timer fired: run the pending incremental or full validation.
    Validate,
    /// A background full validation finished.
    FullReady {
        token: u64,
        problems: Vec<Problem>,
        validate_ms: u64,
        announce: bool,
    },
    /// Show or hide one severity in the list.
    SetSeverity(Severity, bool),
    /// Sort by a column index (clicking the same column toggles direction).
    SortBy(usize),
    /// Open the record/document for a problem row (double-click or Enter).
    Activate(usize),
    /// A problem row was right-clicked at a list-relative point.
    ContextMenu { row: usize, point: Point },
    /// A problem row's context menu item was clicked.
    ContextAction { row: usize, action: ProblemAction },
}

/// Commands in a problem row's context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemAction {
    GoTo,
    CopyMessage,
}

/// Events from the "Go to anything" picker.
#[derive(Debug, Clone)]
pub enum GotoMsg {
    /// The user typed in the picker's filter edit.
    Filter(String),
    /// The user picked the row at this index in the currently shown rows.
    Pick(usize),
    /// The picker was dismissed with Esc, an outside click or focus loss.
    Cancel,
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
