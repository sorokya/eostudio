//! Application messages, split by area so later milestones can extend each independently.

use std::path::PathBuf;
use std::time::Duration;

use bevel::{
    DockPanelState, DroppedFile, FileDialogAction, FileDialogResult, FolderDialogAction,
    FolderDialogResult, KeyEvent, ModalResult, MouseEvent, NodeId, Point, Rect, Size, WidgetId,
};
use eostudio::thumbs::ThumbReady;
use eostudio_core::edit::{Command, FieldPath};
use eostudio_core::index::Source;
use eostudio_core::keys::Key;
use eostudio_core::record::Value;
use eostudio_core::validate::{Problem, Severity};
use eostudio_render::{CharacterAction, Direction, NpcAction};

use crate::app::OpenProject;
use crate::documents::DocKey;
use crate::map_doc::LayerToggle;
use crate::map_edit::{MapEditMsg, tools::Tool};
use crate::outfit::OutfitSlot;

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)] // project commands keep full records/maps for revert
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
    Search(SearchMsg),
    Find(FindMsg),
    #[allow(dead_code)] // exercised by Harness tests and available for scripted edits
    Command(CommandMsg),
    Ref(RefMsg),
    Map(MapMsg),
    Arena(crate::arena_doc::ArenaMsg),
    CoordPicker(CoordPickerMsg),
    Preview(PreviewMsg),
    Formula(FormulaMsg),
    ClientDrawing(ClientDrawingMsg),
    GuiExport(GuiExportMsg),
    Gfx(GfxMsg),
    Paint(PaintMsg),
    Schema(SchemaMsg),
    Strings(StringsMsg),
    HelpDoc(HelpDocMsg),
    Bulk(BulkMsg),
    Quest(QuestMsg),
    Watch(WatchMsg),
    Git(GitMsg),
    Work(crate::dialogs::messages::WorkMsg),
    Recovery(RecoveryMsg),
    Status(StatusMsg),
    Compare(CompareMsg),
    Start(StartMsg),
    Gui(GuiMsg),
}

/// Actions from the GUI designer's toolbar, menus and shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiToolAction {
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignTop,
    AlignMiddle,
    AlignBottom,
    SameWidth,
    SameHeight,
    SameSize,
    SpaceAcross,
    SpaceDown,
    BringFront,
    SendBack,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    ResetPart,
    ResetScreen,
    SaveSelectionAsPart,
}

impl GuiToolAction {
    /// Every designer action, for shortcut audits.
    #[cfg(test)]
    pub const ALL: &'static [Self] = &[
        Self::AlignLeft,
        Self::AlignCenter,
        Self::AlignRight,
        Self::AlignTop,
        Self::AlignMiddle,
        Self::AlignBottom,
        Self::SameWidth,
        Self::SameHeight,
        Self::SameSize,
        Self::SpaceAcross,
        Self::SpaceDown,
        Self::BringFront,
        Self::SendBack,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::Duplicate,
        Self::Delete,
        Self::ResetPart,
        Self::ResetScreen,
        Self::SaveSelectionAsPart,
    ];
}

/// Which half of the picture picker is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiPickerMode {
    Sprites,
    Cut,
}

/// Fields and actions of the New Screen and Rename Screen dialogs.
#[derive(Debug, Clone)]
pub enum ScreenDialogMsg {
    Name(String),
    Kind(usize),
    Start(usize),
    Width(i32),
    Height(i32),
    Frame(Option<usize>),
    Copy(Option<usize>),
    FrameActivate(usize),
    CopyActivate(usize),
    #[allow(dead_code)]
    Accept,
    Closed(ModalResult),
}

/// Events from the value and action chooser dialogs.
#[derive(Debug, Clone)]
pub enum ChooserMsg {
    Filter(String),
    Select(Option<usize>),
    NewName(String),
    NewKind(usize),
    NewSample(String),
    NewDescription(String),
    Create,
    Use,
    Delete,
    Closed(ModalResult),
}

/// Events from the Save Selection as Part dialog.
#[derive(Debug, Clone)]
pub enum PartDialogMsg {
    Name(String),
}

/// Events from the Interface screen designer and Colors and Text Styles document.
#[derive(Debug, Clone)]
pub enum GuiMsg {
    Resize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    Preview {
        doc: DocKey,
        index: usize,
    },
    ToggleClickAreas {
        doc: DocKey,
        on: bool,
    },
    ToggleGameScreen {
        doc: DocKey,
        on: bool,
    },
    SideTab {
        doc: DocKey,
        tab: usize,
    },
    ToggleSide {
        doc: DocKey,
    },
    Zoom {
        doc: DocKey,
        delta: i32,
    },
    Design {
        doc: DocKey,
        event: bevel::DesignEvent,
    },
    PartsMouse {
        doc: DocKey,
        event: bevel::MouseEvent,
    },
    PartsKey {
        doc: DocKey,
        event: bevel::KeyEvent,
    },
    /// Test hook: select a part without going through the drawing.
    #[cfg(test)]
    SelectPart {
        doc: DocKey,
        part: Option<String>,
    },
    Tool {
        doc: DocKey,
        action: GuiToolAction,
    },
    ToolActive(GuiToolAction),
    PropertyChange {
        doc: DocKey,
        id: bevel::PropertyId,
        value: bevel::Value,
    },
    PropertyActivate {
        doc: DocKey,
        id: bevel::PropertyId,
    },
    PropertyReset {
        doc: DocKey,
        id: bevel::PropertyId,
    },
    ColorPicked {
        doc: DocKey,
        color: bevel::Color,
    },
    PickerFilter(String),
    PickerSelect(Option<usize>),
    PickerSheetFile(Option<usize>),
    PickerSheetImage(Option<usize>),
    PickerSheetState(usize),
    PickerToggleState {
        state: usize,
        on: bool,
    },
    /// Test hook: set a cut rectangle directly.
    #[cfg(test)]
    PickerRect(bevel::Rect),
    PickerSheetMouse(bevel::MouseEvent),
    PickerName(String),
    PickerResizeAny(bool),
    PickerSlice {
        index: usize,
        value: i32,
    },
    PickerAccept {
        mode: GuiPickerMode,
    },
    PickerEditPaint,
    PickerClosed(bevel::ModalResult),
    ThemeResize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    ThemeSelectColor(usize),
    ThemeSelectStyle(usize),
    /// Test hook: change a theme colour by key.
    #[cfg(test)]
    ThemeColorChange {
        doc: DocKey,
        color: String,
        value: String,
    },
    ThemeReset {
        doc: DocKey,
    },
    ThemePropertyChange {
        doc: DocKey,
        id: bevel::PropertyId,
        value: bevel::Value,
    },
    ThemePropertyActivate {
        doc: DocKey,
        id: bevel::PropertyId,
    },
    ThemeColorPicked {
        doc: DocKey,
        color: String,
        picked: bevel::Color,
    },
    StringPickerFilter(String),
    StringPickerSelect(Option<usize>),
    StringPickerAccept,
    StringPickerClosed,
    Messages(MessagesMsg),
    ThemeUsageActivate(usize),
    CompareResize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    CompareActivate(usize),
    ScreenDialog(ScreenDialogMsg),
    DeletePromptClosed(ModalResult),
    PaletteGroup(usize),
    PaletteMouse {
        doc: DocKey,
        event: bevel::MouseEvent,
    },
    PaletteKey {
        doc: DocKey,
        event: bevel::KeyEvent,
    },
    #[allow(dead_code)]
    PaletteActivate(Option<usize>),
    DeleteCurrentSprite,
    #[allow(dead_code)]
    OpenValueChooser {
        doc: DocKey,
        field: u8,
    },
    #[allow(dead_code)]
    OpenActionChooser {
        doc: DocKey,
        field: u8,
    },
    Chooser(ChooserMsg),
    PartNameDialog(PartDialogMsg),
    PartDialogClosed(ModalResult),
    /// Events from a Try It document.
    TryIt(crate::gui_doc::try_it::TryItMsg),
}

/// Events from the shared Client Drawing editor panels.
#[derive(Debug, Clone)]
pub enum ClientDrawingMsg {
    /// A grid edit could not be used.
    Noop,
    /// The Client Drawing document was resized.
    Resize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    /// The Client Drawing document switched tabs.
    Tab { doc: DocKey, tab: usize },
    /// A row in a Client Drawing document list was selected.
    SelectRow { doc: DocKey, tab: usize, row: usize },
    /// A scalar value was edited.
    SetField {
        doc: DocKey,
        row: usize,
        value: eostudio_core::client_tables::FieldValue,
    },
    /// A per-frame effect position grid cell was edited.
    SetGridField {
        doc: DocKey,
        row: usize,
        col: usize,
        value: i64,
    },
    /// One scalar value was reset to the client default.
    ResetField { doc: DocKey, row: usize },
    /// Every value of the current entry was reset to the client default.
    ResetAll { doc: DocKey },
    /// Open the graphic picker for a panel row's graphic field.
    OpenGraphicPicker { doc: DocKey, row: usize },
    /// Open a picture choice popup for a panel row.
    OpenPictureChoice { doc: DocKey, row: usize },
    /// A picture choice popup row was picked.
    PickPictureChoice {
        doc: DocKey,
        row: usize,
        choice: usize,
    },
    /// A compact document field row was edited.
    SetDocumentField {
        doc: DocKey,
        row: usize,
        axis: u8,
        value: eostudio_core::client_tables::FieldValue,
    },
    /// One compact document row's values were reset to the client default.
    ResetDocumentRow { doc: DocKey, row: usize },
    /// Every compact document row on the active page was reset.
    ResetDocumentAll { doc: DocKey },
    /// Events from the Client Drawing document's Client View.
    ClientEvent {
        doc: DocKey,
        event: crate::client_view::ClientViewEvent,
    },
    /// Toolbar action in the Client Drawing document's Client View.
    ClientAction {
        doc: DocKey,
        action: ClientViewAction,
    },
    /// A compact document row was picked (for example Whole Figure).
    SelectDocumentRow { doc: DocKey, row: usize },
    /// Character Poses side choice (0 Front, 1 Back).
    PoseSide { doc: DocKey, row: usize },
    /// Character Poses gender choice (0 Female, 1 Male).
    PoseGender { doc: DocKey, row: usize },
    /// Positions pose choice (0 Standing, 1 Floor, 2 Chair).
    PositionPose { doc: DocKey, row: usize },
    /// Reset the named client drawing fields of one entry to their defaults.
    ResetOffset {
        doc: DocKey,
        group: eostudio_core::client_tables::ClientGroup,
        key: String,
        fields: Vec<String>,
    },
    /// Open the Export Client Drawing dialog.
    ExportOpen,
    /// The export dialog chose a format row.
    ExportFormat(usize),
    /// The export dialog's output folder changed.
    ExportOutput(String),
    /// Browse for the export dialog's output folder.
    ExportBrowse,
    /// One category check box changed in the export dialog.
    ExportCategory { index: usize, checked: bool },
    /// Only changed values was toggled in the export dialog.
    ExportChangedOnly(bool),
    /// Start writing the Client Drawing export.
    ExportStart,
    /// The export dialog closed.
    ExportResult(bevel::ModalResult),
}

/// Events from the Export Interface dialog.
#[derive(Debug, Clone)]
pub enum GuiExportMsg {
    /// The format combo changed.
    Format(usize),
    /// The pictures combo changed.
    Pictures(usize),
    /// "Include example page and guide" changed.
    Example(bool),
    /// "Include previews" changed.
    Previews(bool),
    /// "Include item, spell and NPC pictures" changed.
    IncludePictures(bool),
    /// The output folder changed.
    Output(String),
    /// Browse for the output folder.
    Browse,
    /// Start writing the interface export.
    Start,
    /// The dialog closed.
    Result(bevel::ModalResult),
}

/// Events from the Start page (dashboard, recent documents, quick create, builds).
#[derive(Debug, Clone)]
pub enum StartMsg {
    /// The Start page document was resized.
    Resize { width: i32, height: i32 },
    /// Periodic refresh tick while the Start page is visible.
    Tick,
    /// A recent document row was activated (Enter or double-click).
    OpenRecentDocument(usize),
    /// A problem row was clicked.
    OpenProblem(usize),
    /// A severity count was clicked (0 error, 1 warning, 2 info).
    ShowProblemsSeverity(u8),
    /// Open the Git panel.
    OpenGitPanel,
    /// A quick-create button was clicked.
    QuickCreate(usize),
    /// A build target row was activated.
    BuildTargetRow(usize),
    /// The Build button was clicked (builds the selected target).
    BuildSelected,
    /// Test only: keep the last refresh instant in the future so rapid changes stay inside
    /// one refresh interval regardless of machine load.
    #[cfg(test)]
    PinRefreshForTest,
}

/// Events from the main status bar's link panels.
#[derive(Debug, Clone)]
pub enum StatusMsg {
    /// A linked status bar panel was clicked (its panel index).
    PanelClick(usize),
}

/// Which side of a comparison an action copies from or to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareSide {
    Left,
    Right,
}

/// The copy actions available for a compare row or its group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareCopyAction {
    CopyValue(CompareSide),
    CopyGroup(CompareSide),
}

/// Events from a record/map Compare document and its picker.
#[derive(Debug, Clone)]
pub enum CompareMsg {
    /// The "Only differences" check box changed.
    OnlyDifferences(bool),
    /// A compare row was selected; update the copy buttons.
    Select(Option<usize>),
    /// Copy the selected value or its whole group from the chosen source side.
    Copy { from: CompareSide, group: bool },
    /// Right-click on a compare row.
    ContextMenu { row: usize, point: bevel::Point },
    /// Run one item from a compare row's context menu.
    ContextAction {
        row: usize,
        action: CompareCopyAction,
    },
    /// The compare document was resized; stretch the value columns.
    Resize(i32),
    /// Open the Compare With picker for a tree row (its node key).
    PickFromTree(String),
    /// Open the Compare With picker for one record or map document (tab menu).
    PickFromDocument(DocKey),
    /// The picker filter changed.
    PickerFilter(String),
    /// The picker's selection changed.
    PickerSelect(Option<usize>),
    /// The picker's OK button was pressed.
    PickerAccept,
    /// The picker dialog closed.
    PickerClosed(bevel::ModalResult),
}

/// Events from crash-safe recovery snapshots and the restore dialog.
#[derive(Debug, Clone)]
pub enum RecoveryMsg {
    /// The debounce/cap timer fired; write a snapshot if there are unsaved edits.
    Timer,
    /// A background snapshot write finished.
    SnapshotDone {
        token: u64,
        error: Option<String>,
        warnings: Vec<String>,
    },
    /// The restore dialog closed with Restore (Yes), Discard (No) or Decide Later (Cancel).
    Result(bevel::ModalResult),
    /// Test hook: simulate a crash by dropping the session lock and leaving
    /// the snapshot folder on disk.
    #[cfg(test)]
    CrashForTest,
    /// Test hook: run the post-save recovery reschedule.
    #[cfg(test)]
    AfterSaveForTest,
    /// Test hook: pause or release background snapshot writes.
    #[cfg(test)]
    SetSnapshotHoldForTest(Option<std::sync::Arc<std::sync::atomic::AtomicBool>>),
}

/// Events from the project folder watcher and the external-change notice bar (M10 C).
#[derive(Debug, Clone)]
pub enum WatchMsg {
    /// A debounced batch of project-relative changed paths arrived from the watcher thread.
    Changed { paths: Vec<String> },
    /// The watcher could not be started; the message is shown in Output.
    Unavailable(String),
    /// The Changed on Disk dialog's selected item changed.
    ChangedOnDiskSelect(usize),
    /// Keep Mine for the selected item.
    ChangedOnDiskKeep,
    /// Use Disk for the selected item.
    ChangedOnDiskUse,
    /// Keep Mine for every listed item.
    ChangedOnDiskKeepAll,
    /// Use Disk for every listed item.
    ChangedOnDiskUseAll,
    /// Toggle the difference preview for the selected item.
    ChangedOnDiskShowDiff,
    /// Cancel the dialog without saving.
    ChangedOnDiskCancel,
    /// The dialog window was closed with its close button.
    ChangedOnDiskClosed,
}

/// Events from the Git panel, Git menu and semantic diff/history documents (M10 B).
#[derive(Debug, Clone)]
#[allow(dead_code)] // variants exercised by tests and menu/panel wiring
pub enum GitMsg {
    /// Recompute status and branches on a background task.
    Refresh,
    /// The background status refresh finished.
    StatusReady {
        token: u64,
        result: Result<crate::shell::git_panel::GitSnapshot, String>,
    },
    Stage {
        path: String,
    },
    StageAll,
    Unstage {
        path: String,
    },
    UnstageAll,
    CommitMessage(String),
    Commit,
    /// The branch combo picked a row.
    BranchPicked(Option<usize>),
    SwitchBranch {
        name: String,
    },
    CreateBranch {
        name: String,
    },
    /// Resolve one conflicted file by keeping our (HEAD) version.
    UseMine {
        path: String,
    },
    /// Resolve one conflicted file by keeping their (merged branch) version.
    UseTheirs {
        path: String,
    },
    /// Stage the working file for a conflicted path after markers are resolved.
    MarkResolved {
        path: String,
    },
    /// Open a conflicted/changed project file in its normal editor tab.
    OpenFile {
        path: String,
    },
    /// Discard working tree changes and put a file back to its last commit.
    DiscardChanges {
        path: String,
    },
    UseMineAll,
    UseTheirsAll,
    AbortMerge,
    /// The answer to one of the Git confirmation / save prompts.
    ConfirmResult {
        kind: GitConfirmKind,
        result: ModalResult,
    },
    /// Open a working-tree semantic diff for `path`.
    OpenDiff {
        path: String,
    },
    /// A row in the changes list was activated (double click / Enter).
    ActivateRow(usize),
    /// A changes row was right-clicked at a list-relative point.
    ContextMenu {
        row: usize,
        point: Point,
    },
    /// A changes row context menu item was clicked.
    RowAction {
        row: usize,
        action: GitRowAction,
    },
    /// Open repository history (`None`) or one record path's history.
    OpenHistory {
        path: Option<String>,
    },
    /// A history row was activated (double click / Enter).
    HistoryActivate {
        doc: DocKey,
        row: usize,
    },
    /// The record diff table was scrolled or resized.
    DiffScroll {
        doc: DocKey,
        delta: i32,
    },
    DiffResize {
        doc: DocKey,
        size: Size,
    },
    /// A history document was resized; stretch its columns to the new width.
    HistoryResize {
        doc: DocKey,
        width: i32,
    },
    /// The map diff document switched between Before and After.
    DiffMapSide {
        doc: DocKey,
        before: bool,
    },
    DiffMapMouse {
        doc: DocKey,
        event: MouseEvent,
    },
    DiffMapKey {
        doc: DocKey,
        event: KeyEvent,
    },
    DiffMapResize {
        doc: DocKey,
        size: Size,
    },
    DiffMapZoom {
        doc: DocKey,
        zoom: u16,
    },
    /// Run one network operation through system git.
    Pull,
    Push,
    Fetch,
    /// A background pull/push/fetch finished.
    NetworkDone {
        token: u64,
        operation: GitOperation,
        result: Result<eostudio_git::GitOutput, String>,
    },
    /// Show the New branch or Switch branch modal dialog.
    ShowBranchDialog(GitBranchDialogKind),
    BranchDialogText(String),
    BranchDialogSelect(Option<usize>),
    BranchDialogResult {
        kind: GitBranchDialogKind,
        result: ModalResult,
    },
    /// Run `git init` in the project folder through system git.
    InitRepository,
    /// Show the Output panel for details of a failed Git operation.
    ShowOutput,
    /// The Git panel was resized; fit its two list columns to the new width.
    PanelResized(i32),
    /// Test hook: simulate a machine without the system git binary.
    #[cfg(test)]
    TestGitAvailable(bool),
}

/// The network Git operations that run through system git.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitOperation {
    Pull,
    Push,
    Fetch,
}

/// Commands in a Git changes-row context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitRowAction {
    Diff,
    Stage,
    Unstage,
    History,
    UseMine,
    UseTheirs,
    MarkResolved,
    OpenFile,
    DiscardChanges,
}

/// Pending confirmation / save prompt opened by a Git action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitConfirmKind {
    Commit,
    SwitchBranch(String),
    Pull,
    UseMine {
        path: String,
    },
    UseTheirs {
        path: String,
    },
    UseMineAll,
    UseTheirsAll,
    MarkResolved {
        path: String,
    },
    DiscardRow(String),
    AbortMerge,
    /// A pull finished while the open project still has unsaved edits.
    PullFinished,
}

/// Which branch modal dialog is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitBranchDialogKind {
    Switch,
    New,
}

/// Detail-form text edits in the schema editor's Fields tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SchemaDetailKey {
    Help,
    Unit,
    ShortLabel,
    Columns,
    Applies,
    Tab,
    Order,
    Labels,
    Default,
}

/// Events from a schema document (`schema/<table>.toml`, M5 C2).
#[derive(Debug, Clone)]
pub enum SchemaMsg {
    Resize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    TabSelected {
        doc: DocKey,
        index: usize,
    },
    /// The Tile Types note on the Enums page opens the map Layers page.
    OpenLayers {
        doc: DocKey,
    },
    SelectField {
        doc: DocKey,
        row: usize,
    },
    FieldDetail {
        doc: DocKey,
        key: SchemaDetailKey,
        text: String,
    },
    Description {
        doc: DocKey,
        text: String,
    },
    Label {
        doc: DocKey,
        text: String,
    },
    Singular {
        doc: DocKey,
        text: String,
    },
    Icon {
        doc: DocKey,
        row: usize,
    },
    LayoutFile {
        doc: DocKey,
        text: String,
    },
    LayoutSplit {
        doc: DocKey,
        text: String,
    },
    /// One build check box toggled in the schema editor's layout settings.
    LayoutBuildToggle {
        doc: DocKey,
        build: eostudio_core::schema::BuildKind,
        on: bool,
    },
    FieldCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    AddField {
        doc: DocKey,
        name: Option<String>,
    },
    /// An option changed in the Add Field dialog.
    AddFieldOption {
        doc: DocKey,
        key: AddFieldOption,
        value: String,
    },
    /// The Add Field dialog closed.
    AddFieldResult {
        doc: DocKey,
        result: ModalResult,
    },
    RemoveField {
        doc: DocKey,
    },
    SelectCase {
        doc: DocKey,
        row: usize,
    },
    CaseCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    AddCase {
        doc: DocKey,
    },
    RemoveCase {
        doc: DocKey,
    },
    GroupCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    NewGroup {
        doc: DocKey,
        text: String,
    },
    AddGroup {
        doc: DocKey,
    },
    RemoveGroup {
        doc: DocKey,
    },
    SelectEnum {
        doc: DocKey,
        row: usize,
    },
    EnumName {
        doc: DocKey,
        text: String,
    },
    AddEnum {
        doc: DocKey,
    },
    RenameEnum {
        doc: DocKey,
    },
    RemoveEnum {
        doc: DocKey,
    },
    SelectEnumValue {
        doc: DocKey,
        row: usize,
    },
    SelectFlag {
        doc: DocKey,
        row: usize,
    },
    EnumValueCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    NewValueLabel {
        doc: DocKey,
        text: String,
    },
    NewValueId {
        doc: DocKey,
        text: String,
    },
    AddEnumValue {
        doc: DocKey,
    },
    RemoveEnumValue {
        doc: DocKey,
    },
    NewFlag {
        doc: DocKey,
        text: String,
    },
    AddEnumFlag {
        doc: DocKey,
    },
    RemoveEnumFlag {
        doc: DocKey,
    },
    AttrCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    NewAttrName {
        doc: DocKey,
        text: String,
    },
    NewAttrValue {
        doc: DocKey,
        text: String,
    },
    AddEnumAttr {
        doc: DocKey,
    },
    RemoveEnumAttr {
        doc: DocKey,
    },
    SelectLayout {
        doc: DocKey,
        row: usize,
    },
    SelectLayoutItem {
        doc: DocKey,
        row: usize,
    },
    LayoutCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    LayoutMove {
        doc: DocKey,
        row: usize,
        delta: i32,
    },
    LayoutInsert {
        doc: DocKey,
    },
    LayoutRemove {
        doc: DocKey,
    },
    LayoutHeaderMagic {
        doc: DocKey,
        text: String,
    },
    HeaderAdd {
        doc: DocKey,
    },
    HeaderRemove {
        doc: DocKey,
    },
    HeaderCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    SelectSampleRecord {
        doc: DocKey,
        row: usize,
    },
    SelectSampleLayout {
        doc: DocKey,
        row: usize,
    },
    SelectSampleField {
        doc: DocKey,
        row: usize,
    },
    DialogResult {
        doc: DocKey,
        result: ModalResult,
    },
    DialogLink {
        doc: DocKey,
        table: String,
        key: Key,
    },
    /// Select a row in the map Layers page.
    LayerSelect {
        doc: DocKey,
        row: usize,
    },
    /// A field in the selected layer's settings changed.
    LayerSetting {
        doc: DocKey,
        key: String,
        value: String,
    },
    /// A toolbar action on the map Layers page.
    LayerAction {
        doc: DocKey,
        action: SchemaLayerAction,
    },
    /// The selected layer's field grid row changed.
    LayerFieldSelect {
        doc: DocKey,
        row: usize,
    },
    /// One cell of an object layer's fields grid changed.
    LayerFieldCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    /// The selected layer field's help text changed.
    LayerFieldDetail {
        doc: DocKey,
        key: SchemaDetailKey,
        text: String,
    },
    /// An option in a map Layers page dialog changed.
    LayerDialogOption {
        doc: DocKey,
        key: String,
        value: String,
    },
    /// A map Layers page dialog closed.
    LayerDialogResult {
        doc: DocKey,
        result: ModalResult,
    },
    /// One cell of the Tile Types grid changed.
    LayerTileCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    /// A tile type row was selected (and a color cell opens the color dialog).
    LayerTileSelect {
        doc: DocKey,
        row: usize,
        col: usize,
    },
    /// A color swatch asks for the app color dialog.
    LayerColorPick {
        doc: DocKey,
        target: String,
    },
    /// The palette icon button asks for the graphic picker.
    LayerIconPick {
        doc: DocKey,
    },
    /// A symbol button or cell asks for the symbol picker.
    LayerSymbolPick {
        doc: DocKey,
        target: String,
    },
    /// The symbol picker selection changed.
    LayerSymbolSelect {
        doc: DocKey,
        row: Option<usize>,
    },
    /// The letter box in the symbol picker changed.
    LayerSymbolLetter {
        doc: DocKey,
        text: String,
    },
    /// The symbol picker closed.
    LayerSymbolResult {
        doc: DocKey,
        result: ModalResult,
    },
}

/// Buttons and actions of the map Layers page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchemaLayerAction {
    AddPicture,
    AddObjects,
    AddTileType,
    Remove,
    Up,
    Down,
    AddField,
    RemoveField,
}

/// Which field in the Add Field dialog changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddFieldOption {
    Label,
    Name,
    Parent,
    Type,
    Ref,
    Group,
    Store,
}

/// Events from the Formulas document (formula editor and sample variables).
#[derive(Debug, Clone)]
pub enum FormulaMsg {
    Select {
        doc: DocKey,
        row: usize,
    },
    /// The Formulas document pane was resized; reflow its layout.
    Resize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    ExpressionChanged {
        doc: DocKey,
        text: String,
    },
    ResetDefault {
        doc: DocKey,
    },
    ResetSampleValues {
        doc: DocKey,
    },
    VariableEdited {
        doc: DocKey,
        row: usize,
        text: String,
    },
    /// A variable or function name was clicked in the formula helper list.
    InsertSymbol {
        doc: DocKey,
        name: String,
        function: bool,
    },
    /// A helper-list row was clicked; insert the row for the selected formula.
    InsertCatalog {
        doc: DocKey,
        row: usize,
    },
    /// A helper-list row was selected; show its full meaning in the status bar.
    CatalogSelected {
        doc: DocKey,
        row: usize,
    },
}

/// Resource-level graphics actions in a graphics document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GfxResourceAction {
    Add,
    Replace,
    Remove,
    Export,
    Paint,
    CopyPicture,
    PastePicture,
}

/// Actions in the frame grid sheet document (fb5-sheets).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GfxSheetAction {
    Replace,
    ExportFrames,
    ExportSheet,
    Clear,
    MoveLeft,
    MoveRight,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    ZoomActual,
    ToggleAnimate,
    Paint,
}

/// Painting tools of the graphics paint canvas (Wave 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintTool {
    Select,
    Move,
    Pencil,
    Brush,
    Eraser,
    Fill,
    EyeDropper,
    Line,
    Rectangle,
    RectangleFilled,
}

impl PaintTool {
    pub const ALL: [PaintTool; 10] = [
        PaintTool::Select,
        PaintTool::Move,
        PaintTool::Pencil,
        PaintTool::Brush,
        PaintTool::Eraser,
        PaintTool::Fill,
        PaintTool::EyeDropper,
        PaintTool::Line,
        PaintTool::Rectangle,
        PaintTool::RectangleFilled,
    ];

    pub const fn caption(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Move => "Move",
            Self::Pencil => "Pencil",
            Self::Brush => "Brush",
            Self::Eraser => "Eraser",
            Self::Fill => "Fill",
            Self::EyeDropper => "Eye Dropper",
            Self::Line => "Line",
            Self::Rectangle => "Rectangle",
            Self::RectangleFilled => "Filled Rectangle",
        }
    }

    #[allow(dead_code)]
    pub const fn shortcut(self) -> char {
        match self {
            Self::Select => 'S',
            Self::Move => 'M',
            Self::Pencil => 'P',
            Self::Brush => 'B',
            Self::Eraser => 'E',
            Self::Fill => 'F',
            Self::EyeDropper => 'I',
            Self::Line => 'L',
            Self::Rectangle | Self::RectangleFilled => 'R',
        }
    }

    pub const fn shortcut_label(self) -> &'static str {
        match self {
            Self::RectangleFilled => "Shift+R",
            Self::Select => "S",
            Self::Move => "M",
            Self::Pencil => "P",
            Self::Brush => "B",
            Self::Eraser => "E",
            Self::Fill => "F",
            Self::EyeDropper => "I",
            Self::Line => "L",
            Self::Rectangle => "R",
        }
    }

    /// Short status-bar tip for the current tool.
    pub const fn tip(self) -> &'static str {
        match self {
            Self::Select => "Drag to select a rectangle",
            Self::Move => "Drag the selection to move its pixels",
            Self::Pencil => "Paint pixels with the current color",
            Self::Brush => "Paint with the current color and brush size",
            Self::Eraser => "Erase pixels to transparent",
            Self::Fill => "Fill a contiguous area with the current color",
            Self::EyeDropper => "Pick a color from the canvas",
            Self::Line => "Drag to draw a line",
            Self::Rectangle => "Drag to draw a rectangle outline",
            Self::RectangleFilled => "Drag to draw a filled rectangle",
        }
    }

    /// Whether the tool uses the brush size option.
    pub const fn uses_brush_size(self) -> bool {
        matches!(self, Self::Pencil | Self::Brush | Self::Eraser | Self::Line)
    }

    /// Resolves a plain key character (and Shift for the filled rectangle).
    pub fn from_shortcut(ch: char, shift: bool) -> Option<Self> {
        let lower = ch.to_ascii_lowercase();
        Some(match lower {
            's' if !shift => Self::Select,
            'm' if !shift => Self::Move,
            'p' if !shift => Self::Pencil,
            'b' if !shift => Self::Brush,
            'e' if !shift => Self::Eraser,
            'f' if !shift => Self::Fill,
            'i' if !shift => Self::EyeDropper,
            'l' if !shift => Self::Line,
            'r' if shift => Self::RectangleFilled,
            'r' => Self::Rectangle,
            _ => return None,
        })
    }
}

/// Toolbar and keyboard actions in a paint document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum PaintAction {
    ZoomIn,
    ZoomOut,
    ZoomFit,
    ZoomActual,
    ClearLayer,
    FlipHorizontal,
    FlipVertical,
    SelectAll,
    ClearSelection,
    DeleteSelection,
    CopySelection,
    CutSelection,
    Paste,
    PreviousFrame,
    NextFrame,
}

/// Layer list button and keyboard actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintLayerAction {
    Add,
    Delete,
    Duplicate,
    Rename,
    MoveUp,
    MoveDown,
    MergeDown,
}

/// Toolbar and pointer actions for Paint's live Client View.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientViewAction {
    ZoomIn,
    ZoomOut,
    ResetZoom,
    Fit,
    Grid(bool),
    Play(bool),
    Direction(Direction),
    PickPlace,
    RandomPlace,
    NextLayer,
}

/// Events from the graphics paint canvas document (Wave 3).
#[derive(Debug, Clone)]
pub enum PaintMsg {
    Tool {
        doc: DocKey,
        tool: PaintTool,
    },
    BrushSize {
        doc: DocKey,
        size: i32,
    },
    Action {
        doc: DocKey,
        action: PaintAction,
    },
    /// Open the zoom preset menu from the percentage control.
    ZoomMenu {
        doc: DocKey,
    },
    /// Choose a fixed zoom percentage, or `None` for Fit.
    ZoomTo {
        doc: DocKey,
        zoom: Option<u32>,
    },
    OnionSkin {
        doc: DocKey,
        checked: bool,
    },
    /// Show or hide the reference body behind worn graphics.
    BodyShow {
        doc: DocKey,
        checked: bool,
    },
    /// Reference body opacity in percent (10..=100).
    BodyStrength {
        doc: DocKey,
        value: i32,
    },
    /// Reference body skin row.
    BodySkin {
        doc: DocKey,
        row: Option<usize>,
    },
    /// Reference body gender ('Female' = 0, 'Male' = 1).
    BodyGender {
        doc: DocKey,
        row: Option<usize>,
    },
    HexChanged {
        doc: DocKey,
        text: String,
    },
    MoreColours {
        doc: DocKey,
    },
    ColorPicked {
        doc: DocKey,
        color: [u8; 3],
    },
    /// Pointer events on the frame canvas.
    Mouse {
        doc: DocKey,
        event: MouseEvent,
    },
    /// Keyboard events on the frame canvas.
    Key {
        doc: DocKey,
        event: KeyEvent,
    },
    PaletteMouse {
        doc: DocKey,
        event: MouseEvent,
    },
    PaletteKey {
        doc: DocKey,
        event: KeyEvent,
    },
    /// Pointer events on the layer list (click, double-click and drag reorder).
    LayerMouse {
        doc: DocKey,
        event: MouseEvent,
    },
    LayerKey {
        doc: DocKey,
        event: KeyEvent,
    },
    LayerAction {
        doc: DocKey,
        action: PaintLayerAction,
    },
    /// Layer rename dialog text changed.
    RenameText {
        doc: DocKey,
        text: String,
    },
    /// Layer rename dialog finished with a modal result.
    RenameResult {
        doc: DocKey,
        result: bevel::ModalResult,
    },
    /// Pointer events on the bottom frame grid.
    FrameMouse {
        doc: DocKey,
        event: MouseEvent,
    },
    FrameKey {
        doc: DocKey,
        event: KeyEvent,
    },
    Resize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    /// Toggle the live Client View beside the canvas.
    ClientView {
        visible: bool,
    },
    /// Pointer events on the divider between the canvas and Client View.
    ClientDivider {
        doc: DocKey,
        event: MouseEvent,
    },
    /// Events from the live Client View viewport.
    ClientEvent {
        doc: DocKey,
        event: crate::client_view::ClientViewEvent,
    },
    /// Toolbar action inside the live Client View.
    ClientAction {
        doc: DocKey,
        action: ClientViewAction,
    },
    /// The Edit Offsets button in Paint's Client View toolbar was toggled.
    EditOffsets {
        doc: DocKey,
        checked: bool,
    },
    /// A slow Client View map scene finished building on a worker thread.
    ClientSceneReady {
        doc: DocKey,
        result: Box<crate::client_view::ClientAsyncResult>,
    },
    /// Test hook: force the Client View's next full map build onto a worker.
    #[cfg(test)]
    ForceAsyncMapForTest {
        doc: DocKey,
    },
}

/// How the Add Entry dialog will create the new graphics entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GfxAddSource {
    /// A new blank entry at the chosen size.
    Blank,
    /// A copy of the selected entry in the library.
    Copy,
    /// One or more picture files, with one file per slot for resource libraries.
    Files,
}

/// Events from graphics documents and the smart graphic picker (M4.5 F4).
#[derive(Debug, Clone)]
pub enum GfxMsg {
    /// Open the smart picker for a `graphic:<file>` or `doll_graphic` field.
    OpenPicker { doc: DocKey, path: FieldPath },
    /// The picker's filter box changed.
    PickerFilter(String),
    /// The picker's "Unused only" filter check box changed.
    PickerUnusedOnly(bool),
    /// A picker row was selected.
    PickerSelect(usize),
    /// The pointer moved over a picker row (or left the rows: `None`).
    PickerHover(Option<usize>),
    /// A picker row was activated (double click / Enter).
    PickerActivate(usize),
    /// The picker dialog closed with OK/Cancel.
    PickerResult(ModalResult),
    /// The graphics document filter changed.
    DocFilter { doc: DocKey, text: String },
    /// The graphics document pane was resized; stretch the details pane.
    DocResize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    /// The graphics document's whole body was resized, for the adaptive details column.
    DocBodyResize { doc: DocKey, width: i32 },
    /// A graphics entry row was selected.
    DocSelect { doc: DocKey, row: usize },
    /// The pointer moved over the graphics entry grid (or left it).
    DocGridHover { doc: DocKey, row: Option<usize> },
    /// The graphics entry grid scrolled; visible thumbnails are prioritised.
    DocScroll { doc: DocKey },
    /// The graphics entry grid asked for its context menu at a row.
    ContextMenu {
        doc: DocKey,
        row: usize,
        point: Point,
    },
    /// The pointer entered or left the detail preview (spell icon hover).
    DocPreviewHover { doc: DocKey, hovered: bool },
    /// Character-body gender toggle (false female, true male).
    DocGender { doc: DocKey, male: bool },
    /// Character-bodies raw bitmap view toggle.
    DocResources { doc: DocKey, raw: bool },
    /// Direction control in the graphics document.
    DocDirection { doc: DocKey, direction: Direction },
    /// Action combo in the graphics document.
    DocAction { doc: DocKey, row: usize },
    /// Animate toggle in the graphics document.
    DocAnimate { doc: DocKey, animate: bool },
    /// Effect play toggle.
    DocPlay { doc: DocKey, playing: bool },
    /// Effect loop toggle.
    DocLoop { doc: DocKey, looping: bool },
    /// An animation frame arrived for a graphics document preview.
    DocFrame { doc: DocKey, since: Duration },
    /// A resource-level action (add/replace/remove/export).
    DocResourceAction {
        doc: DocKey,
        action: GfxResourceAction,
    },
    /// Files were dropped on a graphics library grid: onto an entry (Replace)
    /// or onto empty grid space (Add).
    DocFilesDropped {
        doc: DocKey,
        item: Option<usize>,
        files: Vec<DroppedFile>,
    },
    /// The active graphics editing dialog closed with OK/Cancel.
    DialogResult(ModalResult),
    /// The Add Entry dialog's id text changed.
    AddIdChanged(String),
    /// The Add Entry dialog's Browse button for a frame slot was pressed.
    AddBrowseSlot(usize),
    /// The Add Entry dialog's blank width or height changed.
    AddSizeChanged {
        width: Option<i32>,
        height: Option<i32>,
    },
    /// The Add Entry dialog chose Blank, Copy or Picture files.
    AddSource(GfxAddSource),
    /// The Add Entry dialog moved or dragged a sheet slot's picture by `delta` slots.
    AddSlotMove { slot: usize, delta: i32 },
    /// The Add Entry dialog cleared a sheet slot's picture.
    AddSlotClear { slot: usize },
    /// The Replace dialog chose another frame slot.
    ReplaceFrame(usize),
    /// The graphics file dialog forwarded a user action.
    GfxFileDialogAction(FileDialogAction),
    /// The graphics file dialog closed.
    GfxFileDialogResult(FileDialogResult),
    /// The graphics folder dialog forwarded a user action.
    GfxFolderDialogAction(FolderDialogAction),
    /// The graphics folder dialog closed.
    GfxFolderDialogResult(FolderDialogResult),
    /// A reference link in the Remove dialog was clicked.
    RemoveOpenReference {
        table: String,
        key: Key,
        position: Option<(i32, i32)>,
    },
    /// Open a map document centred on (and selecting) a map graphic tile.
    OpenMapTile { map: Key, tile: (i32, i32) },
    /// Open the selected graphics entry as a frame grid sheet document.
    OpenSheet { doc: DocKey, row: Option<usize> },
    /// Click in the frame grid (empty grid space sends `frame: None`).
    SheetClick {
        doc: DocKey,
        point: Point,
        toggle: bool,
        range: bool,
    },
    /// Pointer moved over the frame grid; `None` leaves the canvas.
    SheetHover { doc: DocKey, point: Option<Point> },
    /// A key was pressed while the frame grid had focus.
    SheetKey { doc: DocKey, event: KeyEvent },
    /// Ctrl+wheel zoom step in the frame grid.
    #[allow(dead_code)]
    SheetZoomWheel { doc: DocKey, delta: i32 },
    /// Smooth scroll, wheel or pinch over the frame grid.
    SheetMouse { doc: DocKey, event: MouseEvent },
    /// Smooth scroll or pinch over the graphics library preview.
    DocPreviewMouse { doc: DocKey, event: MouseEvent },
    /// Events from a graphics document's Client View.
    DocClientEvent {
        doc: DocKey,
        event: crate::client_view::ClientViewEvent,
    },
    /// Toolbar action in a graphics document's Client View.
    DocClientAction {
        doc: DocKey,
        action: ClientViewAction,
    },
    /// Effect preview target (On Character / On NPC).
    DocEffectTarget { doc: DocKey, on_npc: bool },
    /// Smooth scroll or pinch over the sheet preview.
    SheetPreviewMouse { doc: DocKey, event: MouseEvent },
    /// The frame grid area was resized.
    SheetResize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    /// An animation frame arrived for the sheet preview.
    SheetFrame { doc: DocKey, since: Duration },
    /// A toolbar action in the frame grid document.
    SheetAction { doc: DocKey, action: GfxSheetAction },
    /// Files were dropped on the frame grid with a canvas-local point.
    SheetFilesDropped {
        doc: DocKey,
        point: Point,
        files: Vec<DroppedFile>,
    },
    /// The size-mismatch fit dialog chose Scale/Crop/Pad (or Cancel).
    SheetFitResult { doc: DocKey, result: ModalResult },
}

impl GfxMsg {
    pub fn doc(&self) -> Option<&DocKey> {
        match self {
            Self::OpenPicker { doc, .. }
            | Self::DocFilter { doc, .. }
            | Self::DocResize { doc, .. }
            | Self::DocBodyResize { doc, .. }
            | Self::DocSelect { doc, .. }
            | Self::DocGridHover { doc, .. }
            | Self::DocScroll { doc, .. }
            | Self::ContextMenu { doc, .. }
            | Self::DocPreviewHover { doc, .. }
            | Self::DocGender { doc, .. }
            | Self::DocResources { doc, .. }
            | Self::DocDirection { doc, .. }
            | Self::DocAction { doc, .. }
            | Self::DocAnimate { doc, .. }
            | Self::DocPlay { doc, .. }
            | Self::DocLoop { doc, .. }
            | Self::DocFrame { doc, .. }
            | Self::DocResourceAction { doc, .. }
            | Self::DocFilesDropped { doc, .. }
            | Self::OpenSheet { doc, .. }
            | Self::SheetClick { doc, .. }
            | Self::SheetHover { doc, .. }
            | Self::SheetKey { doc, .. }
            | Self::SheetZoomWheel { doc, .. }
            | Self::SheetMouse { doc, .. }
            | Self::DocPreviewMouse { doc, .. }
            | Self::DocClientEvent { doc, .. }
            | Self::DocClientAction { doc, .. }
            | Self::DocEffectTarget { doc, .. }
            | Self::SheetPreviewMouse { doc, .. }
            | Self::SheetResize { doc, .. }
            | Self::SheetFrame { doc, .. }
            | Self::SheetAction { doc, .. }
            | Self::SheetFilesDropped { doc, .. }
            | Self::SheetFitResult { doc, .. } => Some(doc),
            Self::PickerFilter(_)
            | Self::PickerUnusedOnly(_)
            | Self::PickerSelect(_)
            | Self::PickerHover(_)
            | Self::PickerActivate(_)
            | Self::PickerResult(_)
            | Self::DialogResult(_)
            | Self::AddIdChanged(_)
            | Self::AddBrowseSlot(_)
            | Self::AddSizeChanged { .. }
            | Self::AddSource(_)
            | Self::AddSlotMove { .. }
            | Self::AddSlotClear { .. }
            | Self::ReplaceFrame(_)
            | Self::GfxFileDialogAction(_)
            | Self::GfxFileDialogResult(_)
            | Self::GfxFolderDialogAction(_)
            | Self::GfxFolderDialogResult(_)
            | Self::RemoveOpenReference { .. }
            | Self::OpenMapTile { .. } => None,
        }
    }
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
        layer: LayerToggle,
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
    ToggleWalkability {
        doc: DocKey,
        visible: bool,
    },
    /// The Layers panel opacity sliders changed (percent, 10..=100).
    SetOpacity {
        doc: DocKey,
        spec: Option<u8>,
        marker: Option<u8>,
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
    /// Editing state/palette/layer/tool messages from the map editor UI (M7 B1).
    Edit {
        doc: DocKey,
        edit: MapEditMsg,
    },
    /// The pointer moved over a palette cell; sets the palette canvas tooltip
    /// and the larger preview strip's hovered value.
    PaletteHint {
        hint: String,
        value: Option<i32>,
    },
    /// The Brush Shape dialog closed (clears its stored cell handles).
    BrushShapeResult {
        form: bevel::FormId,
    },
    /// Follow the warp at `tile` (tile context menu, D27).
    FollowWarp {
        doc: DocKey,
        tile: (i32, i32),
    },
    /// The Entity List filter box changed.
    EntityFilter {
        doc: DocKey,
        text: String,
    },
    /// An Entity List row was selected (keyboard or selection change).
    EntityActivate {
        doc: DocKey,
        node: Option<NodeId>,
    },
    /// An Entity List row was single-clicked (loads the row or toggles a group).
    EntityClick {
        doc: DocKey,
        node: NodeId,
    },
    /// The pointer entered or left an Entity List row.
    EntityHover {
        doc: DocKey,
        node: Option<NodeId>,
    },
    /// An Entity List row was opened with Enter or a double-click.
    EntityOpen {
        doc: DocKey,
        node: NodeId,
    },
    /// A Map Properties "Leads Here" row was clicked.
    LeadActivate {
        doc: DocKey,
        row: usize,
    },
    /// The rest timer after pointing at a warp destination fired.
    WarpPictureRest {
        doc: DocKey,
        token: u64,
    },
    /// A background destination picture finished rendering.
    WarpPictureReady {
        doc: DocKey,
        key: crate::map_doc::WarpPictureKey,
        image: Option<bevel::Image>,
    },
    /// The context menu asked for a return warp for the warp at `tile`.
    CreateReturnWarp {
        doc: DocKey,
        tile: (i32, i32),
    },
    /// The Create Return Warp prompt/conflict dialog closed.
    ReturnWarpResult {
        result: ModalResult,
    },
    /// The "move warps on other maps too?" prompt closed.
    LandingMoveResult {
        result: ModalResult,
    },
    /// A stacked Entity List row was expanded.
    EntityExpand {
        doc: DocKey,
        node: NodeId,
    },
    /// A stacked Entity List row was collapsed.
    EntityCollapse {
        doc: DocKey,
        node: NodeId,
    },
    /// A Map Properties header field was edited.
    HeaderEdit {
        doc: DocKey,
        path: FieldPath,
        value: Value,
        coalesce: bool,
    },
    /// The Map Properties Resize button was pressed; the width and height are
    /// read from the size spins.
    ResizeRequest {
        doc: DocKey,
    },
    /// The Resize Map confirmation dialog closed with `result`.
    ResizeResult {
        doc: DocKey,
        width: i32,
        height: i32,
        anchor: eostudio_core::edit::MapResizeAnchor,
        result: ModalResult,
    },
    /// An anchor cell was clicked in Map Properties.
    ResizeAnchor {
        doc: DocKey,
        anchor: eostudio_core::edit::MapResizeAnchor,
    },
    /// Arrow keys moved the resize anchor focus cell.
    ResizeAnchorMove {
        doc: DocKey,
        dx: i32,
        dy: i32,
    },
    /// A Map Properties door-key grid cell was selected.
    DoorKeySelect {
        doc: DocKey,
        row: usize,
    },
    /// A Map Properties door-key grid cell was edited.
    DoorKeyCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    /// A Map Properties legacy door key was added.
    DoorKeyAdd {
        doc: DocKey,
    },
    /// The selected Map Properties legacy door key was removed.
    DoorKeyRemove {
        doc: DocKey,
    },
    /// Mouse input on the minimap dock canvas (centres the active map view).
    MinimapMouse {
        event: MouseEvent,
    },
    /// The minimap canvas was laid out at a new size.
    MinimapResize {
        size: Size,
    },
    /// A throttled minimap redraw timer fired.
    MinimapTick,
}

/// Events from the modal map coordinate picker (D19).
///
/// The picker reuses the read-only map viewer in a modal form; its messages are
/// doc-less because only one picker exists at a time.
#[derive(Debug, Clone)]
pub enum CoordPickerMsg {
    Mouse {
        event: MouseEvent,
    },
    Key {
        event: KeyEvent,
    },
    Resize {
        size: Size,
    },
    Frame {
        since: Duration,
    },
    ToggleLayer {
        layer: LayerToggle,
        visible: bool,
    },
    ToggleOverlays {
        visible: bool,
    },
    ToggleAnimate {
        animate: bool,
    },
    ToggleGrid {
        visible: bool,
    },
    ToggleSpecs {
        visible: bool,
    },
    ZoomIn,
    ZoomOut,
    ZoomActual,
    #[allow(dead_code)] // available for scripted tests and callers
    CenterOn {
        tile: Option<(i32, i32)>,
    },
    /// The warp destination picker's apply-to choice changed.
    WarpScope {
        scope: crate::map_edit::warps::WarpDestinationScope,
    },
    /// The map selector link or drop button was clicked.
    OpenMapList,
    /// A row in the map selector list was picked.
    MapPicked(usize),
    /// The map selector list was dismissed.
    MapListCancelled,
    /// The modal form closed with OK or Cancel (Esc is Cancel).
    Result(ModalResult),
}

/// Which animated record preview a frame message belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewPart {
    Npc,
    Spell,
}

/// Which viewport of a record preview received a pan/zoom gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewViewport {
    Npc,
    Inventory,
    Ground,
    Character,
    Spell,
}

/// Events from the record editor's preview panels.
#[derive(Debug, Clone)]
#[allow(dead_code)] // some variants are scripted by tests and kept for panel actions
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
    /// Item equipment preview appearance and pose controls.
    ItemGender {
        doc: DocKey,
        male: bool,
    },
    ItemSkin {
        doc: DocKey,
        skin: i64,
    },
    ItemHair {
        doc: DocKey,
        style: i64,
    },
    ItemHairColour {
        doc: DocKey,
        colour: i64,
    },
    ItemAction {
        doc: DocKey,
        action: CharacterAction,
    },
    /// Open the Preview Outfit dialog beside the item preview.
    ItemOutfitOpen {
        doc: DocKey,
    },
    /// The Preview Outfit dialog closed (Close, Escape or Enter).
    ItemOutfitDialogClosed {
        doc: DocKey,
    },
    /// Open the record picker for one worn piece in the Preview Outfit dialog.
    ItemOutfitPick {
        doc: DocKey,
        slot: OutfitSlot,
    },
    /// A record row was picked in the Preview Outfit dialog's piece picker.
    ItemOutfitPicked {
        doc: DocKey,
        row: usize,
    },
    /// The Preview Outfit dialog's piece picker was cancelled.
    ItemOutfitPickCancelled {
        doc: DocKey,
    },
    /// Clear the saved outfit and return to the edited piece alone.
    ItemOutfitClear {
        doc: DocKey,
    },
    SpellPlay {
        doc: DocKey,
        playing: bool,
    },
    SpellLoop {
        doc: DocKey,
        looping: bool,
    },
    /// The class derived-stat curve switched its stat-point allocation.
    CurveAllocation {
        doc: DocKey,
        row: usize,
    },
    /// The pointer moved over the class curve's canvas (canvas-local x).
    CurveHover {
        doc: DocKey,
        x: Option<i32>,
    },
    /// Smooth scroll, wheel or pinch over one preview viewport.
    PreviewMouse {
        doc: DocKey,
        part: PreviewViewport,
        event: MouseEvent,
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
            | Self::ItemGender { doc, .. }
            | Self::ItemSkin { doc, .. }
            | Self::ItemHair { doc, .. }
            | Self::ItemHairColour { doc, .. }
            | Self::ItemAction { doc, .. }
            | Self::ItemOutfitOpen { doc, .. }
            | Self::ItemOutfitDialogClosed { doc, .. }
            | Self::ItemOutfitPick { doc, .. }
            | Self::ItemOutfitPicked { doc, .. }
            | Self::ItemOutfitPickCancelled { doc, .. }
            | Self::ItemOutfitClear { doc, .. }
            | Self::SpellPlay { doc, .. }
            | Self::SpellLoop { doc, .. }
            | Self::CurveAllocation { doc, .. }
            | Self::CurveHover { doc, .. }
            | Self::PreviewMouse { doc, .. }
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
    /// The picker filter text changed; the app refilters and adds a Create row.
    PickerFilter(String),
    /// Follow the reference in the focused grid cell (F12).
    FollowFocused,
    /// The picker picked a row from the active table's entry list.
    Picked(usize),
    /// The picker was dismissed without a pick.
    Cancelled,
    /// The Replace Link prompt closed with Yes or No.
    AttachConfirmResult(ModalResult),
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
    NewScreen,
    OpenRecent(PathBuf),
    RemoveRecent(PathBuf),
    Save,
    SaveAll,
    CloseDocument,
    /// The "Save changes?" prompt shown before opening/creating another project.
    SwitchPromptResult(ModalResult),
    NextDocument,
    PreviousDocument,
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
    Find,
    FindNext,
    FindPrevious,
    GoTo,
    Validate,
    UpdateSchemas,
    ImportProject,
    ExportProject(usize),
    ExportClientDrawing,
    ExportGui,
    BuildProject,
    BuildTarget(String),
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
    /// Edit > View command palette (Ctrl+P / Cmd+P).
    ShowPalette,
    /// Window > Close All Documents.
    CloseAllDocuments,
    /// Window > Close Others: close every other unpinned document.
    CloseOthers,
    /// Tab menu Close Others: close every other unpinned document except `keep`.
    CloseOthersExcept(DocKey),
    /// Window > Reopen Closed Tab.
    ReopenClosedTab,
    /// Window > Show in Project Tree: select the active document in the tree.
    ShowInProjectTree,
    /// Tab menu Show in Project Tree: select `key` in the tree without activating it.
    ShowInProjectTreeFor(DocKey),
    /// Edit > Insert Reference… for the active quest editor.
    InsertReference,
    /// Next / previous validation problem.
    NextProblem,
    PreviousProblem,
    /// Create a new record in `table` (registry-driven "Add <record>" commands).
    AddRecord(String),
    /// Open the multi-record bulk editor for `table`.
    BulkEdit(String),
    /// Show (or open) the Start page.
    ShowStartPage,
    /// Open Try It for the active Interface screen.
    TryIt,
    /// Open one of the built-in documents (`Formulas`, schemas, graphics, ...).
    OpenDocument(DocKey),
    /// Activate an already open document tab.
    ActivateDocument(DocKey),
    /// Split the active document area into side-by-side groups.
    SplitEditor,
    /// Close the side-by-side document split.
    CloseSplit,
    /// Move the active document tab to the other side-by-side group.
    MoveTabToOtherGroup,
    /// Pin the active document tab.
    PinTab,
    /// Unpin the active document tab.
    UnpinTab,
    /// Tab menu Pin/Unpin Tab: pin or unpin `key` without activating it.
    SetTabPinned {
        key: DocKey,
        pinned: bool,
    },
}

/// Events from the dock host.
#[derive(Debug, Clone)]
pub enum DockMsg {
    CloseRequested(String),
    Activate(String),
    StateChanged(String, DockPanelState),
    LayoutChanged,
    DocumentOrderChanged(Vec<String>),
    /// Double-clicking a document tab title promotes a preview tab to persistent.
    PromoteDocument(String),
    /// Clicking the pin glyph on a pinned document tab unpins it.
    TabPinClicked(String),
}

/// Project opening: the path prompt, its result, and the background load.
#[derive(Debug, Clone)]
pub enum ProjectMsg {
    /// The typing pause timer fired after targeted edits: run the full
    /// derived-surface refresh once.
    TypingRefreshPause,
    /// The quiet-pause timer fired: show the pending Link Records question if ready.
    LinkPromptTimer,
    /// The Link Records question closed with Yes or No.
    LinkPromptResult(ModalResult),
    OpenDialogPath(String),
    OpenDialogBrowse,
    OpenDialogRecent(usize),
    OpenDialogRecentActivate(usize),
    OpenDialogResult(ModalResult),
    OpenFileDialogAction(FileDialogAction),
    OpenFileDialogResult(FileDialogResult),
    Loaded {
        token: u64,
        path: PathBuf,
        result: Result<Box<OpenProject>, OpenErrorInfo>,
    },
}

/// Why a project could not be opened: the file, line and plain reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenErrorInfo {
    pub file: String,
    pub line: Option<u32>,
    pub reason: String,
    pub message: String,
}

/// Actions in the Messages document.
#[derive(Debug, Clone)]
pub enum MessagesMsg {
    Resize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    Trigger {
        doc: DocKey,
        index: usize,
    },
    Search {
        doc: DocKey,
        text: String,
    },
    Select {
        doc: DocKey,
        row: Option<usize>,
    },
    #[allow(dead_code)]
    SelectKey {
        doc: DocKey,
        key: String,
    },
    PropertyChange {
        doc: DocKey,
        id: bevel::PropertyId,
        value: bevel::Value,
    },
    MakeString {
        doc: DocKey,
    },
    OpenTable {
        doc: DocKey,
    },
    AddMap {
        doc: DocKey,
    },
    UsageActivate {
        doc: DocKey,
        row: usize,
    },
}

/// Document tab actions.
#[derive(Debug, Clone)]
pub enum DocumentMsg {
    #[allow(dead_code)] // exposed for tests and later milestones
    Open(DocKey),
    #[allow(dead_code)]
    Activate(DocKey),
    #[allow(dead_code)]
    CloseAll,
    /// The "Save changes?" prompt for a dirty document was answered.
    ClosePromptResult(ModalResult),
    /// The "Save changes?" prompt for Close All or Close Others was answered.
    CloseBulkPromptResult(ModalResult),
    /// The unsaved-changes prompt for Close Project was answered.
    ProjectClosePromptResult(ModalResult),
    /// The unsaved-changes prompt for Exit was answered.
    ExitPromptResult(ModalResult),
}

/// Tool panels that View can toggle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    Project,
    Problems,
    Output,
    Find,
    Git,
}

/// View menu and main-toolbar actions.
#[derive(Debug, Clone, Copy)]
pub enum ViewMsg {
    TogglePanel(PanelKind),
    ResetLayout,
    MapZoomIn,
    MapZoomOut,
    MapZoomActual,
    ToggleMapGrid,
    ToggleMapSpecs,
    ToggleMapMinimap,
    ToggleMapWalkability,
    ToggleMapAnimate,
    ToggleMapOverlays,
    /// Toggle the arena waiting/arena tile overlay on the active map.
    ToggleMapArena,
    /// Toggle the live Client View in Paint.
    ToggleClientView,
    /// Main toolbar map tool radio buttons.
    MapTool(Tool),
    /// Main toolbar Brush shape dropdown preset.
    SetBrushShapePreset(i32),
    /// Open the 5×5 Brush Shape editor dialog.
    OpenBrushShapeEditor,
    /// Main toolbar map history buttons.
    MapBack,
    MapForward,
    /// The Welcome start page resized; recentre its content block.
    WelcomeResize {
        width: i32,
        height: i32,
    },
    /// The main window resized; adjust the responsive default bottom-dock height.
    AppResize,
}

/// Help menu message boxes.
#[derive(Debug, Clone)]
pub enum HelpMsg {
    About,
    Help,
    MessageBoxClosed,
    OpenErrorClosed,
    OpenExternalFile(String),
    OpenExternalFolder(String),
}

/// How a bulk-edit number entry combines with each record's current value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BulkNumberOp {
    #[default]
    Set,
    Add,
    Subtract,
    Percent,
}

impl BulkNumberOp {
    pub fn label(self) -> &'static str {
        match self {
            Self::Set => "Set",
            Self::Add => "Add (+)",
            Self::Subtract => "Subtract (\u{2212})",
            Self::Percent => "Percent (%)",
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Add,
            2 => Self::Subtract,
            3 => Self::Percent,
            _ => Self::Set,
        }
    }

    pub fn index(self) -> usize {
        match self {
            Self::Set => 0,
            Self::Add => 1,
            Self::Subtract => 2,
            Self::Percent => 3,
        }
    }
}

/// Events from the multi-record bulk editor dialog.
#[derive(Debug, Clone)]
pub enum BulkMsg {
    /// The record filter edit changed.
    Filter(String),
    /// A record row's include check box was toggled with Space or the pointer.
    ToggleRow { row: usize, checked: bool },
    /// A record row's include check box was Shift+clicked (range selection).
    ToggleRowShift { row: usize, checked: bool },
    /// The type filter combo changed (`None` is all types).
    TypeFilter(Option<usize>),
    /// The level filter edit changed (blank, a level or a range).
    LevelFilter(String),
    /// The arithmetic mode of a numeric field changed.
    IntOp { path: FieldPath, op: BulkNumberOp },
    /// Check every record currently shown by the filter.
    SelectAll,
    /// Uncheck every record.
    ClearSelection,
    /// A whole-number field's text changed.
    IntText { path: FieldPath, text: String },
    /// A text field changed.
    StrText { path: FieldPath, text: String },
    /// A true/false field was toggled.
    Bool { path: FieldPath, value: bool },
    /// An integer field shown as a checkbox was toggled.
    IntCheckbox { path: FieldPath, value: bool },
    /// An integer choice field picked a row (None means the mixed placeholder).
    Choice { path: FieldPath, row: Option<usize> },
    /// An enum field picked a row (None means the mixed placeholder).
    Enum { path: FieldPath, row: Option<usize> },
    /// A reference field's Choose button was pressed.
    OpenRef { path: FieldPath },
    /// A row in the reference picker was picked.
    RefPicked(usize),
    /// The reference picker was dismissed.
    RefCancelled,
    /// Clear every pending field edit.
    ClearEdits,
    /// Apply the pending edits to the chosen records as one undo step.
    Apply,
    /// The dialog closed with OK or Cancel (Esc is Cancel).
    Result(ModalResult),
}

/// Events from an EDF string table document.
#[derive(Debug, Clone)]
pub enum StringsMsg {
    Filter {
        doc: DocKey,
        text: String,
    },
    EditCell {
        doc: DocKey,
        row: usize,
        col: usize,
        text: String,
    },
    SelectLine {
        doc: DocKey,
        row: usize,
    },
    /// The detail editor below the grid changed the selected cell's text.
    DetailChanged {
        doc: DocKey,
        text: String,
    },
    /// One part (0 title, 1 message) of the selected target row changed.
    DetailPartChanged {
        doc: DocKey,
        part: usize,
        text: String,
    },
    /// Clear the selected row's text across every language, keeping the row.
    Clear {
        doc: DocKey,
    },
    /// The string grid was right-clicked on a row.
    RowContext {
        doc: DocKey,
        row: usize,
        col: usize,
        point: Point,
    },
    AddLine {
        doc: DocKey,
    },
    InsertLine {
        doc: DocKey,
    },
    RemoveLine {
        doc: DocKey,
    },
    MoveLine {
        doc: DocKey,
        delta: i32,
    },
    /// Sort the words of a list layout table alphabetically.
    SortWords {
        doc: DocKey,
    },
    Resize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    /// Choose the source language in the translator view.
    SourceLanguage {
        doc: DocKey,
        row: usize,
    },
    /// Choose the translation language in the translator view.
    TargetLanguage {
        doc: DocKey,
        row: usize,
    },
    /// Show only rows still missing a translation in the chosen language.
    UntranslatedFilter {
        doc: DocKey,
        checked: bool,
    },
    /// Show every language column instead of only the source and translation.
    AllLanguages {
        doc: DocKey,
        checked: bool,
    },
    /// The detail pane's client size changed (document resize or splitter drag).
    DetailResize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    /// Ctrl+Enter in the translation editor: save and go to the next missing one.
    TranslateNext {
        doc: DocKey,
    },
}

/// Events from a quest editor document (M8 C).
#[derive(Debug, Clone)]
pub enum QuestMsg {
    /// The source memo changed its text.
    TextChanged { doc: DocKey, text: String },
    /// A completion item was accepted; command items act without inserting.
    CompletionAccepted { doc: DocKey, text: String },
    /// F12 or the context menu: go to the state at `offset`, or at the caret when `None`.
    GotoState { doc: DocKey, offset: Option<usize> },
    /// Ctrl+click in the source text at a UTF-8 byte offset.
    LinkClick { doc: DocKey, byte: usize },
    /// Shift+F12 or the context menu: show references to the state at `offset`, or the
    /// caret when `None`.
    FindReferences { doc: DocKey, offset: Option<usize> },
    /// F2 or the context menu: open the rename dialog for the state at `offset`, or the
    /// caret when `None`.
    RenameState { doc: DocKey, offset: Option<usize> },
    /// The rename dialog's edit changed.
    RenameText { doc: DocKey, text: String },
    /// The rename dialog closed.
    RenameResult { doc: DocKey, result: ModalResult },
    /// A row in the references list was activated.
    ReferenceActivate { doc: DocKey, row: usize },
    /// The references list closed.
    ReferenceResult { doc: DocKey, result: ModalResult },
    /// The optional title header edit changed.
    MetaTitle { doc: DocKey, text: String },
    /// The Source / State graph tab changed.
    TabSelected { doc: DocKey, index: usize },
    /// Mouse input on the state graph canvas.
    GraphMouse { doc: DocKey, event: MouseEvent },
    /// Pan the state graph by pixels (keyboard scrolling).
    GraphPan { doc: DocKey, dx: i32, dy: i32 },
    /// Zoom the state graph around its centre.
    GraphZoom { doc: DocKey, factor: f32 },
    /// Fit the whole state graph in the window when it is legible.
    GraphFit { doc: DocKey },
    /// One of the state graph scroll bars moved.
    GraphScroll {
        doc: DocKey,
        horizontal: bool,
        pos: i32,
    },
    /// The state graph canvas was laid out at a new size.
    GraphResize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    /// The header Translate button asked for a dialect translation report.
    TranslateRequest { doc: DocKey },
    /// A loss row in the translation report was clicked.
    TranslateLossActivate { doc: DocKey, row: usize },
    /// The translation report dialog closed.
    TranslateResult { result: ModalResult },
    /// The caret moved in the source memo (character index).
    CaretMoved { doc: DocKey, caret: usize },
    /// A chip was double-clicked, Ctrl+clicked or its drop-down arrow was clicked.
    ChipClick {
        doc: DocKey,
        event: bevel::ChipEvent,
    },
    /// Open the record a reference points at (Ctrl+click or F12).
    OpenReference {
        doc: DocKey,
        kind: eostudio_quest::RefKind,
        key: String,
    },
    /// Open the record picker for the reference at the caret (Ctrl+Enter or Alt+Down).
    ChangeAtCaret { doc: DocKey },
    /// Open the record picker to change the reference over `span_start..span_end`.
    ChangeReference {
        doc: DocKey,
        span_start: usize,
        span_end: usize,
        kind: eostudio_quest::RefKind,
        param: eostudio_quest::ParamType,
    },
    /// Focus the used-in-this-quest panel and reveal every use of a record.
    FindUses {
        doc: DocKey,
        kind: eostudio_quest::RefKind,
        key: String,
    },
    /// Select a record in the project tree.
    ShowInProjectTree {
        doc: DocKey,
        kind: eostudio_quest::RefKind,
        key: String,
    },
    /// Insert Reference… (menu, right click, shortcut).
    InsertReference { doc: DocKey },
    /// Show or hide the side panel.
    ToggleSide { doc: DocKey },
    /// The source editor was laid out at a new size.
    Resize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    /// A state row in the side panel was clicked.
    StateClick { doc: DocKey, row: usize },
    /// A row of the Used in This Quest tree was clicked.
    UsedClick { doc: DocKey, node: bevel::NodeId },
    /// A row of the Used in This Quest tree was double-clicked.
    UsedActivate { doc: DocKey, node: bevel::NodeId },
    /// A row of the Used in This Quest tree was right-clicked.
    UsedContext {
        doc: DocKey,
        node: bevel::NodeId,
        point: Point,
    },
    /// A command chosen from the Used in This Quest context menu.
    UsedAction {
        doc: DocKey,
        node: bevel::NodeId,
        action: UsedRefAction,
    },
    /// Ctrl+.: offer the quick fixes for the issue at the caret.
    QuickFix { doc: DocKey },
    /// Apply one of a quick fix's text edits as one undo step.
    RunQuickFix {
        doc: DocKey,
        edits: Vec<eostudio_quest::TextEdit>,
    },
    /// Open the record picker for a reference that should replace `span_start..span_end`.
    ChooseAt {
        doc: DocKey,
        span_start: usize,
        span_end: usize,
        param: eostudio_quest::ParamType,
    },
    /// The quest record picker picked a row.
    Picked(usize),
    /// The quest record picker closed without a pick.
    PickCancelled,
}

/// A command from the Used in This Quest context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsedRefAction {
    Open,
    ReplaceAll,
    CopyName,
}

/// Events from an EHF help page document.
#[derive(Debug, Clone)]
pub enum HelpDocMsg {
    /// The source memo changed its text.
    TextChanged { doc: DocKey, text: String },
    /// A link line in the rendered help preview was clicked.
    PreviewClick { doc: DocKey, x: i32, y: i32 },
    /// The source caret moved; keep the preview on the matching line.
    CaretMoved { doc: DocKey, caret: usize },
    /// Open the page picker for the Insert Link button.
    OpenLinkPicker { doc: DocKey },
    /// A page was chosen from the link picker.
    LinkPicked { doc: DocKey, row: usize },
    /// The link picker was dismissed.
    LinkPickCancel,
    /// Insert a line tag (`title` or `bold`) at the start of the current line.
    InsertTag { doc: DocKey, tag: String },
    /// Answer to the broken-link offer to create the missing page.
    CreateLinkPageResult {
        doc: DocKey,
        target: String,
        result: ModalResult,
    },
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
    /// Test hook: apply a project-wide command on the project undo stack.
    #[cfg(test)]
    ApplyProjectForTest { command: Command, coalesce: bool },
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
    /// A spin edit's typed text changed (possibly not a valid whole number).
    SpinText {
        doc: DocKey,
        path: FieldPath,
        text: String,
    },
    /// Esc cancelled an invalid field edit, restoring its stored value.
    CancelField { doc: DocKey, path: FieldPath },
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
    /// The grid's entry mode asked for a new row at the end (Tab past the last
    /// cell or Down on the last row). Unlike the Add button, an untouched row
    /// added this way is removed when the user leaves it.
    KeyboardAddRow { doc: DocKey, path: FieldPath },
    /// Duplicate every selected row after the selection (Ctrl+D).
    DuplicateRow { doc: DocKey, path: FieldPath },
    /// Insert as many blank rows above the selection as it has rows (Insert).
    InsertRow { doc: DocKey, path: FieldPath },
    /// Esc in a focused grid with no cell editor open: the app restores an
    /// invalid cell or moves focus out of the grid.
    GridEscape {
        doc: DocKey,
        path: FieldPath,
        row: usize,
        col: usize,
    },
    /// Open the reference picker for a grid cell (context menu Pick).
    GridPick {
        doc: DocKey,
        path: FieldPath,
        row: usize,
        col: usize,
    },
    /// Open the record a reference grid cell points at (context menu Open).
    GridOpen {
        doc: DocKey,
        path: FieldPath,
        row: usize,
        col: usize,
    },
    /// The user finished resizing a record grid column; remember the width per
    /// table, list path and column.
    GridColumnResized {
        doc: DocKey,
        path: FieldPath,
        col: usize,
        width: i32,
    },
    /// The user double-clicked a record grid divider; autosize the column and
    /// forget its remembered width.
    GridColumnAutosize {
        doc: DocKey,
        path: FieldPath,
        col: usize,
    },
    /// The paste-from-spreadsheet dialog picked a candidate for one unresolved
    /// reference cell (`choice` indexes its list, 0 leaves the cell empty).
    GridPasteChoice {
        doc: DocKey,
        issue: usize,
        choice: usize,
    },
    /// The paste-from-spreadsheet dialog closed with OK or Cancel.
    GridPasteResult { doc: DocKey, result: ModalResult },
    /// Simulate kills with the server's drop roll for a drops grid (view only).
    SimulateDrops { doc: DocKey, path: FieldPath },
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
    /// Open the picker to attach this record to a source record through a
    /// schema polymorphic reference (for example Attach to NPC).
    AttachSource { doc: DocKey },
    /// Open the record a reference field points at.
    OpenRef { doc: DocKey, path: FieldPath },
    /// Open the source record of a "Used by" row, optionally at a quest state.
    OpenSource {
        source: Source,
        state: Option<String>,
    },
    /// Open the smart graphic picker for a graphic/doll graphic field.
    OpenGfxPicker { doc: DocKey, path: FieldPath },
    /// Open the graphics browser document at the current value of a
    /// graphic/doll graphic field.
    BrowseGfx { doc: DocKey, path: FieldPath },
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
    /// The user (or focus navigation) selected an editor tab.
    TabSelected { doc: DocKey, index: usize },
    /// The user picked a list section tab on a narrow multi-list page.
    SectionTab {
        doc: DocKey,
        tab: usize,
        section: usize,
    },
    /// The record editor's root panel was laid out at this width.
    Resize { doc: DocKey, width: i32 },
    /// The form focus moved to another widget (Tab, click, arrow key or accelerator).
    FocusChanged { new: Option<WidgetId> },
    /// Collapse or expand the compact bottom help strip.
    ToggleHelp { doc: DocKey },
    /// Open the map a coordinate field belongs to, centred on (x, y).
    ShowOnMap {
        doc: DocKey,
        map_path: FieldPath,
        x_path: FieldPath,
        y_path: FieldPath,
        master_list: Option<FieldPath>,
    },
    /// Open the modal map coordinate picker for a coordinate triple.
    PickOnMap {
        doc: DocKey,
        map_path: FieldPath,
        x_path: FieldPath,
        y_path: FieldPath,
        master_list: Option<FieldPath>,
        x_bounds: (i64, i64),
        y_bounds: (i64, i64),
        refresh_path: Option<FieldPath>,
    },
    /// A list grid cell was right-clicked; the app offers coordinate actions
    /// when the row's struct carries a coordinate triple.
    GridContext {
        doc: DocKey,
        path: FieldPath,
        row: usize,
        col: usize,
        point: Point,
    },
    /// Open the generic fixed-reference-list modal for a master-detail row.
    OpenRefList {
        doc: DocKey,
        list_path: FieldPath,
        field_name: String,
        row: usize,
    },
    /// The fixed-reference-list dialog's spell filter changed.
    RefListFilter { doc: DocKey, text: String },
    /// A row's check box was toggled in the fixed-reference-list dialog.
    RefListToggle {
        doc: DocKey,
        row: usize,
        checked: bool,
    },
    /// Clear every chosen entry in the fixed-reference-list dialog.
    RefListClear { doc: DocKey },
    /// The fixed-reference-list modal closed with OK or Cancel.
    RefListResult { doc: DocKey, result: ModalResult },
}

/// Project tree events: filter edits, lazy expansion, opening and thumbnails.
#[derive(Debug, Clone)]
pub enum TreeMsg {
    FilterChanged(String),
    Expand(NodeId),
    Collapse(NodeId),
    Activate(NodeId),
    /// Single-click preview of a node's document.
    Preview(NodeId),
    Escape,
    ContextMenu(Point),
    ContextAction {
        action: TreeAction,
        node_key: String,
    },
    Selected(Option<NodeId>),
    /// An in-place tree label edit committed new text for a node.
    LabelEdit {
        node: NodeId,
        text: String,
    },
    RenameGfxText(String),
    RenameGfxResult(ModalResult),
    /// Delete / F2 / Ctrl+N pressed with the tree focused.
    KeyDelete,
    KeyRename,
    KeyNew,
    /// The Open Many confirmation for more than ten selected rows closed.
    OpenManyResult(ModalResult),
    /// The D17 delete confirmation dialog closed.
    DeleteResult(ModalResult),
    /// A reference link in the delete dialog was clicked; opens the project
    /// map tile that was clicked.
    DeleteOpenSource {
        source: Source,
        tile: Option<(i32, i32)>,
        state: Option<String>,
    },
    /// A help page link in the delete dialog was clicked.
    DeleteOpenHelp {
        file: String,
        line: u32,
    },
    /// The rename-key dialog's text edit changed.
    RenameKeyText(String),
    /// The rename-key dialog closed.
    RenameKeyResult(ModalResult),
    /// The new-help-page dialog's text edit changed.
    NewHelpText(String),
    /// The new-help-page dialog closed.
    NewHelpResult(ModalResult),
    /// The new-map dialog's name and width/height edits changed.
    NewMapName(String),
    NewMapWidth(String),
    NewMapHeight(String),
    /// The new-map size dialog closed.
    NewMapResult(ModalResult),
    /// The new-quest dialect choice changed (0 Original, 1 EO+).
    NewQuestDialect(usize),
    /// The new-quest dialog's title edit changed.
    NewQuestTitle(String),
    /// The new-quest starting-point choice changed.
    NewQuestTemplate(usize),
    /// The new-quest NPC picker was opened (0) or item picker (1).
    NewQuestPick(usize),
    /// The new-quest picker picked a row.
    NewQuestPicked(usize),
    /// The new-quest picker closed without a pick.
    NewQuestPickCancelled,
    /// The new-quest amount edit changed.
    NewQuestAmount(String),
    /// The new-quest dialog closed.
    NewQuestResult(ModalResult),
    /// New Record Type dialog edits.
    NewRecordTypeName(String),
    NewRecordTypeSingular(String),
    NewRecordTypeIcon(usize),
    NewRecordTypeStart(usize),
    NewRecordTypeFile(String),
    NewRecordTypeBuild(usize, bool),
    NewRecordTypeNumbering(usize),
    /// The New Record Type dialog closed.
    NewRecordTypeResult(ModalResult),
    /// The Remove Record Type dialog closed.
    RemoveRecordTypeResult {
        table: String,
        result: ModalResult,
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
        linkable_numbers: usize,
        validate_ms: u64,
        announce: bool,
    },
    /// A background summary of unresolved numbers that can be linked finished.
    LinkableReady {
        token: u64,
        project_token: u64,
        summary: eostudio_core::link::LinkableSummary,
        offer: bool,
    },
    /// Show or hide one severity in the list.
    SetSeverity(Severity, bool),
    /// Filter by one rule/category row (`None` or 0 is all rules).
    SetRuleFilter(Option<usize>),
    /// Clear severity and rule filters to show every problem.
    ClearFilters,
    /// Sort by a column index (clicking the same column toggles direction).
    SortBy(usize),
    /// The selected Problems row changed (keyboard or click).
    SelectionChanged,
    /// Open the record/document for a problem row (double-click or Enter), persistent.
    Activate(usize),
    /// Single-click preview of a problem row's record/document.
    Preview(usize),
    /// Open the place chooser for the selected grouped problem row.
    PlacesForSelected,
    /// Choose one place of a grouped row directly.
    PlacesMenu { row: usize },
    /// A problem row was right-clicked at a list-relative point.
    ContextMenu { row: usize, point: Point },
    /// A problem row's context menu item was clicked.
    ContextAction { row: usize, action: ProblemAction },
    /// The Problems panel body was laid out at a new width.
    PanelResized(i32),
    /// Collapse the Problems dock to its edge tab or restore it.
    ToggleCollapsed,
}

/// Commands in a problem row's context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemAction {
    GoTo,
    GoToPlace(usize),
    CopyMessage,
    OpenFile,
    OpenFolder,
    LinkNumbers,
    ImportGraphics,
}

/// Events from the unified search picker (Ctrl+P and Ctrl+,).
#[derive(Debug, Clone)]
pub enum SearchMsg {
    /// The filter edit changed (a leading `>` restricts to commands).
    Filter(String),
    /// The user picked the row at this index in the currently shown rows.
    Pick(usize),
    /// The picker was dismissed with Esc, an outside click or focus loss.
    Cancel,
}

/// Events from the Find results panel and its query controls.
#[derive(Debug, Clone)]
pub enum FindMsg {
    /// The query edit changed its text.
    QueryChanged(String),
    /// Match case option toggled.
    SetMatchCase(bool),
    /// Whole word option toggled.
    SetWholeWord(bool),
    /// Search record tables toggle.
    SetTables(bool),
    /// Search maps toggle.
    SetMaps(bool),
    /// Search client strings (EDF) toggle.
    SetClientText(bool),
    /// Search help pages (EHF) toggle.
    SetHelp(bool),
    /// One timer-driven slice of the current search.
    Slice,
    /// Retry focusing the query box after the dock's next layout reveals the panel.
    FocusQuery,
    /// The results list was laid out at a new width.
    PanelResized(i32),
    /// A result row was activated (double click / Enter), persistent.
    Activate(usize),
    /// Single-click preview of a result row.
    Preview(usize),
    /// A background record thumbnail finished decoding.
    ThumbReady(ThumbReady),
}

/// Commands in a record row's context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeAction {
    Open,
    BulkEdit,
    ExpandAll,
    CollapseAll,
    New,
    Duplicate,
    Delete,
    RenameKey,
    RenameGfx,
    TranslateQuest,
    History,
    CopyKey,
    Compare,
    TryIt,
    NewRecordType,
    RemoveRecordType,
}
