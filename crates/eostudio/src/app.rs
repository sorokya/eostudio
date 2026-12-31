//! The EO Studio application state and message loop.

#[cfg(test)]
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bevel::{
    Align, Anchors, Application, Bevel, Canvas, CommandBarStyle, DockGroupLayout, DockHost,
    DockLayout, DockPanel, DockPanelLayout, DockSide, Edit, EditAction, Font, FormId, Grid, Handle,
    ListView, Memo, MenuItem, MessageButtons, MessageIcon, ModalResult, Panel, PickList, Point,
    ScrollBars, ScrollBox, StatusBar, ToolBar, TreeView, Ui, WidgetId,
};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef, UndoStack};
use eostudio_core::gfx_usage::MapUsageCache;
use eostudio_core::index::{RefIndex, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::{NativeFs, Project, ProjectError};
use eostudio_core::record::{RefValue, Value};
use eostudio_core::schema::FieldType;
use eostudio_core::schema_edit::{SchemaFieldPath, SchemaRefresh};
use eostudio_core::validate::{self, Problem};

use crate::art;
use crate::bitmap_source::AppBitmapSource;
use crate::dialogs::{self, GfxDialog, GfxFilePick, GfxFolderPick};
use crate::documents::{
    DocKey, Document, decode_document_key, document_key_available, document_title,
    encode_document_key, placeholder_text,
};
use crate::editor::coord_picker::CoordPicker;
use crate::editor::gfx_picker::GfxPicker;
use crate::editor::preview;
use crate::editor::record::{self as record_editor, FieldBinding, GridColumnSpec};
use crate::editor::ref_field::{self, RefUi};
use crate::editor::stat_curve;
use crate::gfx_doc;
use crate::map_doc;
use crate::map_edit::{entity_list, properties};
use crate::msg::{
    CommandMsg, DockMsg, DocumentMsg, EditorMsg, GfxMsg, HelpMsg, MapMsg, MenuMsg, Msg,
    PaintAction, PaintMsg, PanelKind, PreviewMsg, ProjectMsg, TreeMsg, ViewMsg,
};
use crate::settings::{ProjectWorkspace, Settings};
use crate::shell::git_panel::{self, GitPanelState};
use crate::shell::project_tree::{self, ProjectTreeState};
use crate::shell::{dock, find, menus, problems, search, start, status, toolbar, welcome};

const WINDOW_WIDTH: i32 = 1100;
const WINDOW_HEIGHT: i32 = 720;

/// After targeted per-key edits, wait for this much typing silence before
/// running the full derived-surface refresh once.
const TYPING_REFRESH_PAUSE: Duration = Duration::from_millis(300);

/// A loaded project together with its derived reference index and validation findings.
#[derive(Debug, Clone)]
pub struct OpenProject {
    pub path: PathBuf,
    pub project: Arc<Project>,
    pub refs: Arc<RefIndex>,
    pub problems: Vec<Problem>,
    pub linkable: eostudio_core::link::LinkableSummary,
    pub load_ms: u64,
    pub validate_ms: u64,
}

/// Runs one project/ref mutation and reattaches fresh weak handles for the tree
/// tooltip context. `TreeTooltipContext` holds weak pointers: `Arc::make_mut`
/// can move the value to a new allocation (disassociating older weak pointers),
/// so every mutation must route through here. Detaching before `make_mut` also
/// makes the edit in place instead of cloning the whole project.
/// Returns mutable access to the project. Background tasks such as a recovery
/// snapshot may briefly hold a clone of the `Arc`; wait a moment for them to
/// release it instead of deep-copying the whole project on the UI thread.
fn unique_project_mut(project: &mut Arc<Project>) -> &mut Project {
    // Background tasks (for example a recovery snapshot) may briefly hold a
    // clone of the Arc; wait a few milliseconds for them to release it instead
    // of deep-copying the whole project on the UI thread. Weak references are
    // detached by the caller before this runs.
    let deadline = Instant::now() + Duration::from_millis(4);
    while Arc::strong_count(project) > 1 && Instant::now() < deadline {
        std::thread::yield_now();
    }
    let project = Arc::make_mut(project);
    project.claim_seen_writer();
    project
}

fn quest_env_handles(documents: &[Document]) -> Vec<Arc<crate::quest_doc::QuestEnvData>> {
    documents
        .iter()
        .filter_map(|document| document.quest.as_ref())
        .map(|quest| {
            quest
                .data
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone()
        })
        .collect()
}

/// Full validation including the client-drawing picture checks that need
/// bitmap dimensions from the app's bitmap source.
pub(crate) fn validate_with_source(
    project: &Project,
    refs: &RefIndex,
    source: Option<&AppBitmapSource>,
) -> Vec<validate::Problem> {
    let mut problems = validate::validate(project, refs);
    if let Some(source) = source {
        problems.extend(validate::validate_client_drawing_pictures(
            project,
            |file, id| {
                let gfx = file.strip_prefix("gfx")?.parse::<u16>().ok()?;
                eostudio_render::BitmapSource::size(
                    source,
                    eostudio_render::BitmapRef::new(gfx, id),
                )
            },
        ));
        let gui_data = project.gui_data();
        let check_sizes = project.manifest.preset != "0.0.28";
        let (findings, baseline) = if check_sizes {
            let sizes = |file: u32, id: u32| {
                eostudio_render::BitmapSource::size(
                    source,
                    eostudio_render::BitmapRef::new(u16::try_from(file).ok()?, id),
                )
            };
            (
                eostudio_core::gui::check(&gui_data, Some(&sizes)),
                eostudio_core::gui::check(
                    eostudio_core::gui::builtin_for_preset(&project.manifest.preset),
                    Some(&sizes),
                ),
            )
        } else {
            (
                eostudio_core::gui::check(&gui_data, None),
                eostudio_core::gui::check(
                    eostudio_core::gui::builtin_for_preset(&project.manifest.preset),
                    None,
                ),
            )
        };
        for finding in findings {
            // The built-in client screens have a few intentional overlaps and
            // decorations that overflow their list cells; only report what the
            // project adds or changes.
            if baseline.iter().any(|known| {
                known.screen == finding.screen
                    && known.element == finding.element
                    && known.kind == finding.kind
                    && known.message == finding.message
            }) {
                continue;
            }
            let severity = match finding.kind {
                "missing-sprite"
                | "missing-value"
                | "missing-screen"
                | "missing-action"
                | "missing-text"
                | "doubled-id"
                | "outside-screen"
                | "cut-out-outside-bitmap"
                | "bad-color" => validate::Severity::Error,
                _ => validate::Severity::Warning,
            };
            problems.push(validate::Problem {
                severity,
                code: finding.kind,
                location: validate::Location::Gui {
                    screen: finding.screen.unwrap_or_default(),
                    element: finding.element,
                },
                message: finding.message,
            });
        }
        validate::sort_problems(&mut problems);
    }
    problems
}

fn edit_project_fields<R>(
    open: &mut Option<OpenProject>,
    tree: &ProjectTreeState,
    bitmaps: &Option<AppBitmapSource>,
    quest_envs: &[Arc<crate::quest_doc::QuestEnvData>],
    edit: impl FnOnce(&mut Project, &mut RefIndex) -> R,
) -> Option<R> {
    let result = {
        let open = open.as_mut()?;
        tree.detach_tooltip_project();
        for env in quest_envs {
            env.detach_project();
        }
        let project = unique_project_mut(&mut open.project);
        let refs = Arc::make_mut(&mut open.refs);
        edit(project, refs)
    };
    if let Some(open) = open.as_ref() {
        tree.attach_tooltip_project(&open.project, &open.refs, bitmaps.clone());
        for env in quest_envs {
            env.reattach_project(&open.project);
        }
    }
    Some(result)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UndoChoice {
    Project,
    Document,
}

/// The focused field/grid cell holding invalid typed text, if any.
enum FocusedInvalid {
    Field {
        doc: DocKey,
        path: FieldPath,
        target: RecordRef,
    },
    GridCell {
        doc: DocKey,
        path: FieldPath,
        row: usize,
        col: usize,
        target: RecordRef,
        column_label: String,
    },
}

fn binding_focus_id(binding: &FieldBinding) -> WidgetId {
    match binding {
        FieldBinding::IntSpin { widget } => widget.id(),
        FieldBinding::IntEdit { widget } => widget.id(),
        FieldBinding::Str { widget } => widget.id(),
        FieldBinding::Bool { widget } => widget.id(),
        FieldBinding::Checkbox { widget } => widget.id(),
        FieldBinding::Enum { widget, .. } | FieldBinding::Choice { widget, .. } => widget.id(),
        FieldBinding::Ref { field } => field.focus.id(),
    }
}

/// A pending Attach to NPC replacement confirmation.
#[derive(Debug, Clone)]
pub(crate) struct PendingAttach {
    pub doc: DocKey,
    pub target_key: Key,
    pub source_key: Key,
    pub spec: crate::editor::associations::AttachSpec,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingAppClose {
    Project,
    Exit,
}

/// Clipboard contents owned by the app for grid rows and cells (maps keep their
/// own rich clipboard). The plain text is also put on the system clipboard.
/// Stored row values copied from a record grid for Cut or a full-width Copy.
#[derive(Debug, Clone)]
pub(crate) struct RecordRowsClipboard {
    pub item_fields: Vec<eostudio_core::schema::Field>,
    pub rows: Vec<Value>,
    pub cut: bool,
}

/// One stored reference value kept beside copied cell text, with the table it
/// was resolved in, so pasting our own clipboard never asks again.
#[derive(Debug, Clone)]
pub(crate) struct CopiedReference {
    pub table: String,
    pub value: Value,
}

#[derive(Debug, Clone)]
pub(crate) enum GridClipboard {
    /// A cell block copied from a record editor list grid; `rows` holds the
    /// stored values when Cut or a full-width Copy took whole rows, and
    /// `references` keeps aligned stored reference cells for any block width.
    RecordCells {
        text: String,
        rows: Option<RecordRowsClipboard>,
        references: Vec<Vec<Option<CopiedReference>>>,
    },
    /// Rows copied from a client-string table grid.
    StringRows {
        rows: Vec<Vec<String>>,
        text: String,
    },
}

/// The focused record list grid and the model state needed for row clipboard actions.
pub(crate) struct RecordGridContext {
    pub(crate) doc_key: DocKey,
    pub(crate) path: FieldPath,
    pub(crate) grid: Handle<Grid<Msg>>,
    pub(crate) target: RecordRef,
    pub(crate) rows: Vec<Value>,
    pub(crate) columns: Vec<GridColumnSpec>,
    pub(crate) item_fields: Vec<eostudio_core::schema::Field>,
    pub(crate) fixed_len: Option<usize>,
    pub(crate) schema_table: String,
}

/// The focused client-string grid and its loaded table.
struct StringsGridContext {
    doc_key: DocKey,
    grid: Handle<Grid<Msg>>,
    mode: crate::strings_doc::StringsMode,
    visible: Vec<usize>,
    read_only: bool,
    indexed: bool,
}

/// An action waiting for a save (possibly after resolving Changed on Disk
/// conflicts) before continuing.
#[derive(Debug, Clone)]
pub(crate) enum PendingAfterSave {
    CloseDocument(DocKey),
    CloseDocuments(Vec<DocKey>),
    CloseProject {
        discard: bool,
    },
    Exit {
        discard: bool,
    },
    Switch(PendingSwitch),
    Import(Box<crate::shell::build::ImportRequest>),
    /// Stage these saved paths and commit after a save that followed a
    /// Changed on Disk dialog.
    GitCommit {
        paths: Vec<String>,
    },
    /// Continue a Git reloading action (branch switch, pull, resolve, abort,
    /// discard) after its save finished, still excluding protected files.
    GitAction {
        kind: crate::msg::GitConfirmKind,
    },
    /// A Git action waiting for an active background save before it even asks
    /// about unsaved changes.
    GitRequest {
        kind: crate::msg::GitConfirmKind,
        extra_protected: Vec<String>,
    },
}

/// A project switch waiting for the Save / Don't Save / Cancel prompt.
#[derive(Debug, Clone)]
pub(crate) enum PendingSwitch {
    OpenProject(PathBuf),
    NewProject {
        folder: PathBuf,
        name: String,
        preset: String,
        git_init: bool,
    },
}

/// Appends a waiting action, keeping Exit and Close Project last.
fn push_waiting_action(actions: &mut Vec<PendingAfterSave>, action: PendingAfterSave) {
    let closes = matches!(
        action,
        PendingAfterSave::Exit { .. } | PendingAfterSave::CloseProject { .. }
    );
    if closes {
        actions.push(action);
    } else {
        let at = actions
            .iter()
            .position(|waiting| {
                matches!(
                    waiting,
                    PendingAfterSave::Exit { .. } | PendingAfterSave::CloseProject { .. }
                )
            })
            .unwrap_or(actions.len());
        actions.insert(at, action);
    }
}

/// State of one background save: the prepared file operations, the document
/// save points captured when it started, and an action to continue afterwards.
#[derive(Debug)]
struct ActiveSave {
    token: u64,
    root: String,
    project_name: String,
    ops: Vec<eostudio_core::project::SaveOp>,
    snapshots: Vec<DocumentSaveSnapshot>,
    excluded: BTreeSet<String>,
    generation: u64,
    revision_at_start: u64,
    after: Vec<PendingAfterSave>,
}

/// Per-document save state captured when a save starts, so edits made while
/// the background flush runs stay dirty.
#[derive(Debug)]
struct DocumentSaveSnapshot {
    key: DocKey,
    save_point: eostudio_core::edit::SavePoint,
    save_cursor: usize,
    quest_saved: Option<(String, eostudio_quest::Dialect)>,
    gui_saved: Option<crate::gui_doc::GuiSavePoint>,
}

/// Background save state. `again` queues one more save when Save is pressed
/// while a flush is still running.
#[derive(Debug, Default)]
struct SaveState {
    next_token: u64,
    active: Option<ActiveSave>,
    again: bool,
    queued_excluded: Vec<String>,
    queued_after: Vec<PendingAfterSave>,
    #[cfg(test)]
    async_in_tests: bool,
    #[cfg(test)]
    hold: Option<Arc<AtomicBool>>,
    #[cfg(test)]
    hold_after: Option<Arc<AtomicBool>>,
}

/// A single-field edit that should refresh only the surfaces that depend on
/// the changed field instead of every open editor.
#[derive(Debug, Clone)]
pub(crate) enum TargetedRefresh {
    /// More than one distinct targeted edit arrived in one message; the whole
    /// derived-surface refresh must run instead.
    Full,
    RecordField {
        doc: DocKey,
        target: RecordRef,
        paths: Vec<FieldPath>,
    },
    QuestMeta {
        key: Key,
    },
    QuestSource {
        doc: DocKey,
        key: Key,
    },
    /// A GUI screen, theme or comparison document already refreshed its own
    /// widgets after an edit; only the lightweight post-revision surfaces
    /// (search/Find) still need updating.
    Gui,
}

impl TargetedRefresh {
    /// Combines two targeted edits from the same message. Compatible edits
    /// merge their changed paths; anything else needs the full refresh.
    fn merge(self, other: Self) -> Self {
        match (self, other) {
            (
                Self::RecordField {
                    doc,
                    target,
                    mut paths,
                },
                Self::RecordField {
                    doc: other_doc,
                    target: other_target,
                    paths: other_paths,
                },
            ) if doc == other_doc && target == other_target => {
                for path in other_paths {
                    if !paths.contains(&path) {
                        paths.push(path);
                    }
                }
                Self::RecordField { doc, target, paths }
            }
            (Self::QuestMeta { key }, Self::QuestMeta { key: other_key }) if key == other_key => {
                Self::QuestMeta { key }
            }
            (
                Self::QuestSource { doc, key },
                Self::QuestSource {
                    doc: other_doc,
                    key: other_key,
                },
            ) if doc == other_doc && key == other_key => Self::QuestSource { doc, key },
            (Self::Gui, Self::Gui) => Self::Gui,
            _ => Self::Full,
        }
    }
}

/// The application shell state.
pub struct App {
    pub(crate) form: FormId,
    pub(crate) dock: Handle<DockHost<Msg>>,
    pub(crate) project_panel: Handle<DockPanel>,
    pub(crate) problems_panel: Handle<DockPanel>,
    pub(crate) output_panel: Handle<DockPanel>,
    pub(crate) find_panel: Handle<DockPanel>,
    pub(crate) git_panel: Handle<DockPanel>,
    pub(crate) git: GitPanelState,
    pub(crate) find: find::FindState,
    pub(crate) project_tree: Handle<TreeView<Msg>>,
    pub(crate) tree: ProjectTreeState,
    #[allow(dead_code)]
    // kept as the public list handle for shell/tests; state owns the same handle
    pub(crate) problems_list: Handle<ListView<Msg>>,
    pub(crate) problem_state: problems::ProblemsState,
    pub(crate) search_state: search::SearchState,
    pub(crate) output: Handle<Memo<Msg>>,
    pub(crate) toolbar: Handle<ToolBar<Msg>>,
    /// Small "?" button at the right end of the main toolbar.
    pub(crate) help_button: Handle<bevel::Button<Msg>>,
    pub(crate) status: Handle<StatusBar<Msg>>,
    pub(crate) default_layout: Option<DockLayout>,
    /// Last responsive default bottom height applied, so resizing only moves a
    /// dock that is still at the default instead of overriding a user drag.
    last_default_bottom: i32,
    pub(crate) settings: Settings,
    /// The theme and color scheme currently applied to the UI.
    pub(crate) appearance: crate::appearance::Appearance,
    pub(crate) open: Option<OpenProject>,
    pub(crate) documents: Vec<Document>,
    pub(crate) output_lines: Vec<String>,
    /// Status-bar hint shown while the pointer is over a drawing surface.
    pub(crate) status_hint: Option<String>,
    /// The normal status message to restore when the pointer leaves the surface.
    status_hint_saved: Option<String>,
    pub(crate) pending_load: Option<u64>,
    pub(crate) load_task: Option<bevel::Task>,
    pub(crate) next_load_token: u64,
    pub(crate) open_dialog: bool,
    pub(crate) open_dialog_path: String,
    pub(crate) open_dialog_form: Option<FormId>,
    pub(crate) open_dialog_edit: Option<Handle<Edit<Msg>>>,
    pub(crate) open_dialog_ok: Option<Handle<bevel::Button<Msg>>>,
    pub(crate) open_error_form: Option<FormId>,
    pub(crate) open_file_dialog: Option<bevel::FileDialog<Msg>>,
    /// The Welcome document shown while no project is open.
    pub(crate) welcome_panel: Option<Handle<DockPanel>>,
    /// Short notice shown on the Welcome page after an interrupted auto-open.
    welcome_notice: Option<String>,
    /// Handles of the Welcome page widgets so it can recentre on resize.
    pub(crate) welcome_layout: Option<welcome::WelcomeLayout>,
    /// Calm placeholder document shown while a project is open and no document is.
    pub(crate) empty_panel: Option<Handle<DockPanel>>,
    /// The open-project Start page document, when it is open.
    pub(crate) start_page: Option<start::StartPage>,
    /// Start page snapshot, layout and refresh timer.
    pub(crate) start_state: start::StartState,
    /// Whether the Start page may auto-open for this project session.
    start_allowed: bool,
    /// Whether the Start page was explicitly opened from View and must stay.
    start_explicit: bool,
    /// Suppresses recent-document recording while restoring a workspace.
    suppress_recent_record: bool,
    /// Encoded key of the active document last recorded as recent.
    last_recent_document: Option<String>,
    /// Test counter: number of data refreshes of the Start page.
    #[cfg(test)]
    pub(crate) start_refresh_count: usize,
    /// Test counter: number of settings writes to disk.
    #[cfg(test)]
    pub(crate) settings_save_count: usize,
    /// M11 project workflow dialogs and background job state.
    pub(crate) new_project_dialog: Option<dialogs::new_project::NewProjectDialog>,
    pub(crate) import_dialog: Option<dialogs::import::ImportDialog>,
    pub(crate) import_scan_next_token: u64,
    pub(crate) import_file_dialog: Option<bevel::FileDialog<Msg>>,
    pub(crate) export_dialog: Option<dialogs::export::ExportDialog>,
    pub(crate) client_drawing_export_dialog:
        Option<crate::client_drawing_export::ClientDrawingExportDialog>,
    pub(crate) gui_export_dialog: Option<crate::gui_export_dialog::GuiExportDialog>,
    pub(crate) build_dialog: Option<dialogs::build::BuildDialog>,
    /// The visible Validation Errors build dialog, if any.
    pub(crate) build_blocked_form: Option<FormId>,
    pub(crate) targets_dialog: Option<dialogs::targets::TargetsDialog>,
    pub(crate) settings_dialog: Option<dialogs::settings::SettingsDialog>,
    pub(crate) schema_update_dialog: Option<dialogs::schema_update::SchemaUpdateDialog>,
    /// Open multi-record bulk editor for one record table.
    pub(crate) bulk_edit_dialog: Option<dialogs::bulk_edit::BulkEditDialog>,
    /// The Compare With picker dialog, when open.
    pub(crate) compare_pick: Option<dialogs::compare_pick::ComparePicker>,
    /// The Preview Outfit dialog, when open.
    pub(crate) outfit_dialog: Option<crate::outfit::OutfitDialog>,
    pub(crate) folder_pick: Option<dialogs::folder::FolderPick>,
    pub(crate) loss_file_dialog: Option<bevel::FileDialog<Msg>>,
    pub(crate) build_state: crate::shell::build::BuildState,
    /// The one Changed on Disk dialog for external changes and save conflicts.
    pub(crate) changed_on_disk_dialog: Option<dialogs::changed_on_disk::ChangedOnDiskDialog>,
    /// Incremented whenever the open project session changes; background
    /// builds tied to an older session drop their result.
    pub(crate) open_generation: u64,
    pub(crate) pending_loss_after_open: Option<crate::dialogs::messages::LossContent>,
    pub(crate) ref_ui: RefUi,
    /// Reusable picker for quest references and Insert Reference…
    pub(crate) quest_pick: Handle<PickList<Msg>>,
    pub(crate) quest_pick_session: Option<crate::quest_doc::QuestPickSession>,
    /// Shared renderer bitmap source for the open project.
    pub(crate) bitmaps: Option<AppBitmapSource>,
    /// Project drawing-value generation last pushed to `bitmaps`.
    pub(crate) bitmaps_tables_generation: u64,
    /// The document waiting for the answer to its "Save changes?" prompt.
    pub(crate) pending_close: Option<DocKey>,
    /// Documents waiting for the one Close All / Close Others prompt answer.
    pending_bulk_close: Option<Vec<DocKey>>,
    /// Recently closed tabs (key, pinned) for Reopen Closed Tab, oldest first.
    pub(crate) closed_tabs: Vec<(DocKey, bool)>,
    /// Whether a pending unsaved-changes prompt is for closing the project or exiting.
    pending_app_close: Option<PendingAppClose>,
    /// The visible "ID Lock Repaired" prompt, replaced if another repair happens.
    lock_repair_prompt: Option<FormId>,
    /// An import waiting for the Save changes? prompt answer.
    pending_import: Option<Box<crate::shell::build::ImportRequest>>,
    /// Opening or creating another project waiting for the save-changes prompt.
    pending_switch: Option<PendingSwitch>,
    /// Action to continue after a save triggered by closing/exiting/switching/importing.
    pending_after_save: Option<PendingAfterSave>,
    /// Files a pending excluding save must leave untouched on disk.
    pending_after_save_excluded: Vec<String>,
    /// Actions from a finished save still waiting for the current action's
    /// prompt or project load to finish.
    pending_after_save_remaining: Vec<PendingAfterSave>,
    /// Excluded paths carried by `pending_after_save_remaining`.
    pending_after_save_remaining_excluded: BTreeSet<String>,
    /// A field edit waiting for end-of-message targeted refresh.
    pending_targeted_refresh: Option<TargetedRefresh>,
    /// Debounced full refresh after targeted per-key edits.
    pub(crate) typing_refresh_timer: Option<bevel::TimerId>,
    /// Background save state.
    save_state: SaveState,
    /// Reusable chooser for a tile with several stacked spawns/items.
    pub(crate) map_pick: Handle<PickList<Msg>>,
    pub(crate) map_pick_targets: Vec<map_doc::TileTarget>,
    /// Map key that opened the activation picker (for warp history).
    pub(crate) map_pick_from: Option<Key>,
    /// App-owned map clipboard shared across maps and documents (M7 D32).
    pub(crate) clipboard: Option<crate::map_edit::clipboard::MapClipboard>,
    /// App-owned clipboard for record and client-string grids.
    pub(crate) grid_clipboard: Option<GridClipboard>,
    /// A row added from the keyboard in a grid that is removed if the user
    /// leaves it untouched.
    pub(crate) pending_new_row: Option<crate::editor::grid_ops::PendingGridRow>,
    /// Open paste-from-spreadsheet review dialog, if any.
    pub(crate) grid_paste_dialog: Option<crate::editor::grid_ops::GridPasteDialog>,
    /// Which map layers copy, cut, paste and delete act on.
    pub(crate) clipboard_scope: crate::map_edit::clipboard::ClipboardScope,
    /// Whether pasting replaces empty cells too (Exact Replace).
    pub(crate) paste_exact_replace: bool,
    /// Choices shown by the shared chooser when several entities share a tile.
    pub(crate) map_edit_choices: Vec<crate::map_edit::entity_edit::EditChoice>,
    /// The pending Create Return Warp prompt/conflict dialog.
    pub(crate) pending_return_warp: Option<crate::map_edit::warps::PendingReturnWarp>,
    /// The pending "move warps on other maps too?" question.
    pub(crate) pending_landing_move: Option<crate::map_edit::warps::PendingLandingMove>,
    /// Pending Attach to NPC replacement confirmation, if any.
    pub(crate) pending_attach: Option<PendingAttach>,
    /// The open Replace Link message box form, closed on its result.
    pub(crate) attach_prompt_form: Option<bevel::FormId>,
    /// Last map picked as a warp destination, used to start the coordinate picker.
    pub(crate) last_picked_map: Option<Key>,
    /// Shared document/record/quest/map Back/Forward history.
    pub(crate) nav_history: crate::map_edit::history::NavigationHistory,
    /// True while Back/Forward is restoring an entry, so it does not push again.
    pub(crate) navigating_history: bool,
    /// Project-level undo history (record/map commands and manifest edits).
    pub(crate) project_undo: UndoStack,
    /// Whether the project tree (or its filter) had keyboard focus; updated on
    /// focus changes so the form-level tree shortcuts do not steal keys from
    /// text controls.
    pub(crate) tree_focused: Arc<AtomicBool>,
    /// Whether a quest editor Memo currently has keyboard focus (so F2/F12 stay local).
    pub(crate) quest_focused: Arc<AtomicBool>,
    /// Whether keyboard focus is inside the Git panel (Ctrl+Enter commits there only).
    pub(crate) git_focused: Arc<AtomicBool>,
    /// Whether a Try It game view has keyboard focus (Tab goes to the game).
    pub(crate) try_it_focused: Arc<AtomicBool>,
    /// Open tree modal dialogs and their live state.
    pub(crate) delete_dialog: Option<dialogs::DeleteDialog>,
    pub(crate) rename_key_dialog: Option<dialogs::RenameKeyDialog>,
    pub(crate) new_map_dialog: Option<dialogs::NewMapDialog>,
    pub(crate) new_quest_dialog: Option<dialogs::NewQuestDialog>,
    pub(crate) new_help_dialog: Option<dialogs::NewHelpDialog>,
    pub(crate) new_record_type_dialog: Option<dialogs::record_type::NewRecordTypeDialog>,
    pub(crate) remove_record_type_dialog: Option<dialogs::record_type::RemoveRecordTypeDialog>,
    pub(crate) quest_translate_dialog: Option<crate::quest_doc::QuestTranslationDialog>,
    /// Text of the help preview link that opened the next help page (shown on
    /// its `<title>` line, like the 0.3.29K help window).
    pub(crate) pending_help_title: Option<String>,
    pub(crate) gfx_picker: Option<GfxPicker>,
    pub(crate) gfx_dialog: Option<GfxDialog>,
    pub(crate) gfx_file_dialog: Option<GfxFilePick>,
    pub(crate) gfx_folder_dialog: Option<GfxFolderPick>,
    pub(crate) gfx_sheet_fit_dialog: Option<dialogs::GfxSheetFitDialog>,
    pub(crate) gfx_sheet_pending: Option<crate::gfx_sheet_doc::SheetPendingFit>,
    /// Open colour dialog for a paint document, if any.
    pub(crate) paint_color_form: Option<FormId>,
    /// Open Rename Layer dialog for a paint document, if any.
    pub(crate) paint_rename: Option<crate::gfx_paint_doc::PaintRenameDialog>,
    /// Paint canvas clipboard (own format, shared between frames and documents).
    pub(crate) paint_clipboard: Option<crate::gfx_paint_doc::PaintClipboard>,
    /// Open picture picker for the GUI designer, if any.
    pub(crate) gui_picker: Option<crate::gui_doc::picker::GuiPicker>,
    pub(crate) gui_string_picker: Option<crate::gui_doc::string_picker::StringPicker>,
    pub(crate) gui_screen_dialog: Option<crate::gui_doc::create::GuiScreenDialog>,
    pub(crate) gui_delete_prompt: Option<crate::gui_doc::create::GuiDeletePrompt>,
    pub(crate) gui_chooser: Option<crate::gui_doc::chooser::GuiChooser>,
    pub(crate) gui_part_dialog: Option<crate::gui_doc::create::GuiPartDialog>,
    /// GUI document histories parked when undoing a New Screen closes its tab,
    /// so Redo can reopen the tab and continue the same history.
    pub(crate) parked_gui_history: Vec<(
        DocKey,
        crate::gui_doc::GuiHistory,
        crate::gui_doc::GuiSavePoint,
    )>,
    /// Parts copied or cut in the GUI designer.
    pub(crate) gui_clipboard: Option<(String, Vec<eostudio_core::gui::Element>)>,
    /// Target of the open color dialog in a GUI document.
    pub(crate) gui_color_target: Option<(DocKey, String, bevel::PropertyId)>,
    /// Open modal map coordinate picker (D19).
    pub(crate) coord_picker: Option<CoordPicker>,
    pub(crate) rename_gfx_number: Option<u32>,
    pub(crate) rename_gfx_text: String,
    /// Last selected tab caption per record table for this session.
    pub(crate) remembered_tabs: BTreeMap<String, String>,
    /// Count of messages handled, for idle checks in tests.
    #[cfg(test)]
    pub(crate) handled_messages: u64,
    /// Map graphic usage index, invalidated lazily by `Project::revision`.
    pub(crate) gfx_usage_cache: MapUsageCache,
    /// Project folder watcher, pending external changes and notice bars (M10 C).
    pub(crate) watch: crate::watch::WatchState,
    /// Crash-recovery snapshots and the restore dialog.
    pub(crate) recovery: crate::recovery::RecoveryState,
    /// The pending or visible Link Records question after opening or reloading.
    pub(crate) link_prompt: crate::dialogs::link_records::LinkPromptState,
    /// Map editor Palette / Properties dock (created when the first map opens).
    pub(crate) palette_dock: Option<crate::map_edit::palette::PaletteUi>,
    /// Map editor Entity List dock (created when the first map opens).
    pub(crate) entity_list_dock: Option<entity_list::EntityListDock>,
    /// Map editor Map Properties dock.
    pub(crate) properties_dock: Option<properties::PropertiesDock>,
    /// Minimap overview dock (built when the first map opens).
    pub(crate) minimap_dock: Option<crate::map_edit::minimap::MinimapDock>,
    /// Open Resize Map confirmation dialog, if any.
    pub(crate) map_resize_dialog: Option<bevel::FormId>,
    /// The open Brush Shape dialog and its cell toggles.
    pub(crate) brush_shape_dialog: Option<map_doc::BrushShapeDialog>,
    /// Display names loaded from the project's optional `music.toml`.
    pub(crate) music_names: properties::MusicNames,
    /// Last map document shown, used to keep the map docks bound to a map when
    /// a tool panel has focus.
    last_map_key: Option<Key>,
    /// Canonical project path key for per-project layout and UI state.
    pub(crate) current_project_key: Option<String>,
    /// Set when a layer selection (layer list, Copy `<layer>`, eyedropper)
    /// should bring the Palette / Properties tab to the front.
    activate_palette_tab: bool,
    /// Which map dock tab was active before the map docks were hidden while a
    /// non-map document was shown. Restored when a map becomes active again.
    map_dock_active: Option<String>,
    /// `(before, map)` dock sizes saved when the default map workspace layout
    /// is first applied, so leaving maps can restore the non-map layout and
    /// returning can reapply the map sizes without losing custom resizes.
    map_workspace_sizes: Option<(bevel::DockSizes, bevel::DockSizes)>,
    /// Whether the map workspace sizes are currently applied.
    map_sizes_active: bool,
    /// Whether the map workspace layout and bottom auto-hide are active.
    map_workspace_active: bool,
    /// Full map context text currently mirrored into the main status bar
    /// while the narrow map strip shows a short form.
    map_context_status_shown: Option<String>,
    /// Bottom dock panels auto-hidden for the map workspace, in their tab
    /// order, restored when a non-map document becomes active again.
    map_auto_hidden_panels: Vec<String>,
    /// The bottom dock tab that was active before the map workspace hid them.
    map_bottom_active: Option<String>,
    /// A live paint stroke deferred the derived-surface and dock refresh; run
    /// it once the stroke finishes.
    deferred_paint_refresh: bool,
    /// One shared copy of the map editing choices (tool, brush shape, palette
    /// tile/mix, recent rows and entity stamps) carried across map switches.
    map_edit_shared: crate::map_edit::SharedEditState,
    /// Map whose editing choices were last active, including changes the dock
    /// makes itself before it emits `DockMsg::Activate`.
    map_edit_active_map: Option<Key>,
    #[cfg(test)]
    pub(crate) dock_refresh_count: usize,
    #[cfg(test)]
    pub(crate) live_reference_refresh_count: usize,
}

impl Application for App {
    type Message = Msg;

    fn app_id() -> Option<&'static str> {
        Some("eostudio")
    }

    fn init(ui: &mut Ui<Msg>) -> Self {
        ui.set_font(
            Font::from_bytes(crate::fonts::FALLBACK)
                .expect("the bundled font is valid")
                .with_fallback_symbols(),
        );
        crate::fonts::register(ui);
        let settings = Settings::load();
        let appearance =
            crate::appearance::apply(ui, &settings.theme, &settings.color_scheme, None);
        crate::appearance::sync_icons(ui.scheme());
        ui.set_command_bar_style(CommandBarStyle::Flat);
        let images = art::images();
        ui.set_menu_images(images.clone());
        let interrupted_auto_open = settings.auto_open_in_progress;
        let auto_recent = settings
            .reopen_last_project
            .then(|| settings.recent_projects.first().cloned())
            .flatten()
            .map(PathBuf::from);
        let tree_focused = Arc::new(AtomicBool::new(true));
        let quest_focused = Arc::new(AtomicBool::new(false));
        let git_focused = Arc::new(AtomicBool::new(false));
        let try_it_focused = Arc::new(AtomicBool::new(false));
        let form_key = project_tree::form_key(tree_focused.clone(), quest_focused.clone());
        let git_key_focus = git_focused.clone();
        let try_it_key_focus = try_it_focused.clone();
        let mut form = ui
            .form()
            .caption("EO Studio")
            .icon(art::app_icon_16())
            .taskbar_icon(art::app_icon_256())
            .size(WINDOW_WIDTH, WINDOW_HEIGHT)
            .menu(menus::main_menu(&settings.recent_projects, &[]))
            .accelerators_first(true)
            .on_key(form_key)
            .on_key_first(move |event| {
                if event.pressed
                    && !event.modifiers.ctrl
                    && !event.modifiers.alt
                    && !event.modifiers.logo
                    && event.key == bevel::Key::Tab
                    && try_it_key_focus.load(Ordering::Relaxed)
                {
                    return Some(Msg::Gui(crate::msg::GuiMsg::TryIt(
                        crate::gui_doc::try_it::TryItMsg::KeyFocused {
                            event: event.clone(),
                        },
                    )));
                }
                (event.pressed
                    && event.modifiers.command()
                    && !event.modifiers.alt
                    && event.key == bevel::Key::Enter
                    && git_key_focus.load(Ordering::Relaxed))
                .then_some(Msg::Git(crate::msg::GitMsg::Commit))
            })
            .on_nav_button(|forward| {
                Msg::View(if forward {
                    ViewMsg::MapForward
                } else {
                    ViewMsg::MapBack
                })
            })
            .on_context_menu(project_tree::form_context_menu)
            .on_focus_change(|_old, new| Msg::Editor(EditorMsg::FocusChanged { new }))
            .notify_programmatic_focus(true)
            .on_close(Msg::Menu(MenuMsg::Exit));
        let form_id = form.id();
        let toolbar = form.add(toolbar::build(images));
        let help_button =
            form.add(crate::shell::about::help_button().bounds(WINDOW_WIDTH - 34, 2, 24, 22));
        let status = form.add(status::build());
        let ref_picker = form.add(ref_field::picker_widget());
        let quest_pick = form.add(crate::quest_doc::quest_picker_widget());
        let chrome = dock::build(&mut form);
        let default_layout = chrome.default_layout;
        let last_default_bottom = default_layout
            .as_ref()
            .map(|layout| layout.sizes.bottom)
            .unwrap_or(crate::settings::PROBLEMS_DOCK_DEFAULT_HEIGHT);
        form.add(
            Canvas::new()
                .visible(false)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
                .bounds(0, 0, 1_000_000, 1_000_000)
                .on_resize(|_size| Msg::View(ViewMsg::AppResize)),
        );
        let tree = ProjectTreeState::new(chrome.project_filter, chrome.tree_tooltip_context);
        let problems_list = chrome.problems_list;
        let problem_state = problems::ProblemsState::new(chrome.problems_widgets);
        let find_state = find::FindState::new(chrome.find_widgets);
        let git_state = GitPanelState::new(chrome.git_widgets);
        let search_pick = form.add(search::build_pick_list());
        let search_state = search::SearchState::new(search_pick);
        let map_pick = form.add(map_doc::activation_picker());

        let mut app = App {
            form: form_id,
            dock: chrome.host,
            project_panel: chrome.project_panel,
            problems_panel: chrome.problems_panel,
            output_panel: chrome.output_panel,
            find_panel: chrome.find_panel,
            git_panel: chrome.git_panel,
            git: git_state,
            find: find_state,
            project_tree: chrome.project_tree,
            tree,
            problems_list,
            problem_state,
            search_state,
            output: chrome.output,
            toolbar,
            help_button,
            status,
            default_layout,
            last_default_bottom,
            settings,
            appearance,
            open: None,
            documents: Vec::new(),
            output_lines: Vec::new(),
            status_hint: None,
            status_hint_saved: None,
            pending_load: None,
            load_task: None,
            next_load_token: 1,
            open_dialog: false,
            open_dialog_path: String::new(),
            open_dialog_form: None,
            open_dialog_edit: None,
            open_dialog_ok: None,
            open_error_form: None,
            open_file_dialog: None,
            welcome_panel: None,
            welcome_notice: None,
            welcome_layout: None,
            empty_panel: None,
            start_page: None,
            start_state: start::StartState::default(),
            start_allowed: true,
            start_explicit: false,
            suppress_recent_record: false,
            last_recent_document: None,
            #[cfg(test)]
            start_refresh_count: 0,
            #[cfg(test)]
            settings_save_count: 0,
            new_project_dialog: None,
            import_dialog: None,
            import_scan_next_token: 0,
            import_file_dialog: None,
            export_dialog: None,
            client_drawing_export_dialog: None,
            gui_export_dialog: None,
            build_dialog: None,
            build_blocked_form: None,
            targets_dialog: None,
            settings_dialog: None,
            schema_update_dialog: None,
            bulk_edit_dialog: None,
            compare_pick: None,
            outfit_dialog: None,
            folder_pick: None,
            loss_file_dialog: None,
            build_state: crate::shell::build::BuildState::new(),
            changed_on_disk_dialog: None,
            open_generation: 0,
            pending_loss_after_open: None,
            ref_ui: RefUi::new(ref_picker),
            quest_pick,
            quest_pick_session: None,
            bitmaps: None,
            bitmaps_tables_generation: 0,
            pending_close: None,
            pending_bulk_close: None,
            closed_tabs: Vec::new(),
            pending_app_close: None,
            lock_repair_prompt: None,
            pending_import: None,
            pending_switch: None,
            pending_after_save: None,
            pending_after_save_excluded: Vec::new(),
            pending_after_save_remaining: Vec::new(),
            pending_after_save_remaining_excluded: BTreeSet::new(),
            pending_targeted_refresh: None,
            typing_refresh_timer: None,
            save_state: SaveState::default(),
            map_pick,
            map_pick_targets: Vec::new(),
            map_pick_from: None,
            clipboard: None,
            grid_clipboard: None,
            pending_new_row: None,
            grid_paste_dialog: None,
            clipboard_scope: crate::map_edit::clipboard::ClipboardScope::default(),
            paste_exact_replace: false,
            map_edit_choices: Vec::new(),
            pending_return_warp: None,
            pending_landing_move: None,
            pending_attach: None,
            attach_prompt_form: None,
            last_picked_map: None,
            nav_history: crate::map_edit::history::NavigationHistory::new(),
            navigating_history: false,
            project_undo: UndoStack::new(),
            tree_focused,
            quest_focused,
            git_focused,
            try_it_focused,
            delete_dialog: None,
            rename_key_dialog: None,
            new_map_dialog: None,
            new_quest_dialog: None,
            new_help_dialog: None,
            new_record_type_dialog: None,
            remove_record_type_dialog: None,
            quest_translate_dialog: None,
            pending_help_title: None,
            gfx_picker: None,
            gfx_dialog: None,
            gfx_file_dialog: None,
            gfx_folder_dialog: None,
            gfx_sheet_fit_dialog: None,
            gfx_sheet_pending: None,
            paint_color_form: None,
            paint_rename: None,
            paint_clipboard: None,
            gui_picker: None,
            gui_string_picker: None,
            gui_screen_dialog: None,
            gui_delete_prompt: None,
            gui_chooser: None,
            gui_part_dialog: None,
            parked_gui_history: Vec::new(),
            gui_clipboard: None,
            gui_color_target: None,
            coord_picker: None,
            rename_gfx_number: None,
            rename_gfx_text: String::new(),
            remembered_tabs: BTreeMap::new(),
            #[cfg(test)]
            handled_messages: 0,
            gfx_usage_cache: MapUsageCache::new(),
            watch: crate::watch::WatchState::default(),
            recovery: crate::recovery::RecoveryState::default(),
            link_prompt: crate::dialogs::link_records::LinkPromptState::default(),
            palette_dock: None,
            entity_list_dock: None,
            properties_dock: None,
            minimap_dock: None,
            map_resize_dialog: None,
            brush_shape_dialog: None,
            music_names: properties::MusicNames::default(),
            last_map_key: None,
            current_project_key: None,
            activate_palette_tab: false,
            map_dock_active: None,
            map_workspace_sizes: None,
            map_sizes_active: false,
            map_workspace_active: false,
            map_context_status_shown: None,
            map_auto_hidden_panels: Vec::new(),
            map_bottom_active: None,
            deferred_paint_refresh: false,
            map_edit_shared: crate::map_edit::SharedEditState::default(),
            map_edit_active_map: None,
            #[cfg(test)]
            dock_refresh_count: 0,
            #[cfg(test)]
            live_reference_refresh_count: 0,
        };

        // Restore the saved dock layout after the default arrangement has been captured.
        if let Some(text) = app.settings.dock_layout.as_deref()
            && let Ok(mut layout) = DockLayout::load(text)
        {
            if let Some(height) = app.settings.problems_dock_height {
                layout.sizes.bottom = height;
            }
            dock::limit_layout_to_host(ui, app.dock, &mut layout, app.settings.dock_layout_size);
            ui.apply_dock_layout(app.dock, &layout);
        } else if let Some(height) = app.settings.problems_dock_height {
            dock::set_bottom_height(ui, app.dock, height);
        }
        git_panel::project_closed(&mut app, ui);

        app.refresh_problems_ui(ui);
        app.refresh_view_checks(ui);
        app.refresh_commands(ui);
        app.refresh_window_menu(ui);
        app.sync_caption(ui);
        app.log_output(ui, "EO Studio ready".to_owned());

        if let Some(path) = startup_path() {
            app.open_project(ui, path);
        } else if interrupted_auto_open {
            app.welcome_notice = Some(
                "The last project did not finish opening. Open it again from Recent Projects \
                 when you are ready."
                    .to_owned(),
            );
            app.show_welcome(ui);
        } else if let Some(path) = auto_recent {
            app.settings.auto_open_in_progress = true;
            app.save_settings(ui);
            app.open_project(ui, path);
        } else {
            app.show_welcome(ui);
        }
        app
    }

    fn update(&mut self, message: Msg, ui: &mut Ui<Msg>) {
        #[cfg(test)]
        {
            self.handled_messages += 1;
        }
        self.sync_active_map_edit(ui);
        let status_before = ui[self.status]
            .text(crate::shell::status::MESSAGE)
            .map(str::to_owned);
        let revision = self.open.as_ref().map(|open| open.project.revision());
        let background = message_is_background(&message);
        if !background {
            self.note_link_prompt_activity(ui);
        }
        self.handle_message(message, ui);
        let targeted = self.pending_targeted_refresh.take();

        self.sync_active_map_edit(ui);
        self.sync_preview_promotions(ui);
        let revision_changed = revision != self.open.as_ref().map(|open| open.project.revision());
        if revision_changed {
            self.sync_link_prompt_after_edit(ui);
        }
        let live_stroke = self.has_live_map_stroke();
        if revision_changed || self.deferred_paint_refresh || targeted.is_some() {
            if live_stroke {
                self.deferred_paint_refresh = true;
            } else {
                let deferred = self.deferred_paint_refresh;
                self.deferred_paint_refresh = false;
                if revision_changed || deferred {
                    self.promote_active_preview(ui);
                }
                match targeted {
                    Some(TargetedRefresh::Full) => {
                        self.cancel_typing_refresh(ui);
                        self.refresh_after_project_revision(ui);
                    }
                    Some(refresh) if !deferred => {
                        self.refresh_after_targeted_edit(ui, refresh);
                        self.schedule_typing_refresh(ui);
                    }
                    Some(_) => {
                        self.cancel_typing_refresh(ui);
                        self.refresh_after_project_revision(ui);
                    }
                    None if revision_changed || deferred => {
                        self.cancel_typing_refresh(ui);
                        self.refresh_after_project_revision(ui);
                    }
                    None => {}
                }
                if deferred {
                    self.refresh_live_references(ui);
                    self.refresh_map_docks(ui);
                }
            }
        }
        self.capture_active_map_edit(ui);
        self.track_recent_document(ui);
        self.sync_start_visibility(ui);
        self.check_start_data_changes(ui);
        let status_changed = ui[self.status]
            .text(crate::shell::status::MESSAGE)
            .map(str::to_owned)
            != status_before;
        self.sync_map_context_status(ui, status_changed);
        crate::recovery::on_app_update(self, ui);
        self.run_pending_after_save_actions(ui);
        self.pump_link_prompt(ui);
    }
}

/// Background results and timers that must not count as the user working.
fn message_is_background(message: &Msg) -> bool {
    matches!(
        message,
        Msg::Project(crate::msg::ProjectMsg::TypingRefreshPause)
            | Msg::Project(crate::msg::ProjectMsg::LinkPromptTimer)
            | Msg::Project(crate::msg::ProjectMsg::Loaded { .. })
            | Msg::Problems(crate::msg::ProblemsMsg::Validate)
            | Msg::Problems(crate::msg::ProblemsMsg::FullReady { .. })
            | Msg::Problems(crate::msg::ProblemsMsg::LinkableReady { .. })
            | Msg::Recovery(_)
            | Msg::Watch(_)
            | Msg::Work(crate::dialogs::messages::WorkMsg::JobProgress { .. })
            | Msg::Work(crate::dialogs::messages::WorkMsg::ImportScanProgress { .. })
            | Msg::Work(crate::dialogs::messages::WorkMsg::ImportScanFinished { .. })
            | Msg::Work(crate::dialogs::messages::WorkMsg::ImportFinished { .. })
            | Msg::Work(crate::dialogs::messages::WorkMsg::SaveFinished { .. })
            | Msg::Work(crate::dialogs::messages::WorkMsg::BuildFinished { .. })
            | Msg::Git(crate::msg::GitMsg::StatusReady { .. })
            | Msg::Git(crate::msg::GitMsg::NetworkDone { .. })
            | Msg::Start(crate::msg::StartMsg::Tick)
            | Msg::Find(crate::msg::FindMsg::ThumbReady(_))
            | Msg::Ref(crate::msg::RefMsg::ThumbReady(_))
    )
}

/// Refreshes only the open record editors showing a reference to the
/// changed record (a name change updates the label in those fields/cells).
#[allow(clippy::too_many_arguments)]
fn refresh_target_referencing_editors(
    documents: &mut [Document],
    ui: &mut Ui<Msg>,
    project: &Project,
    refs: &RefIndex,
    service: Option<&eostudio::thumbs::ThumbService>,
    table: &str,
    key: &Key,
    skip: Option<&DocKey>,
) {
    let sites = refs.refs_to(table, key).to_vec();
    for site in sites {
        let source_doc = match &site.source {
            Source::Record { table: st, key: sk } => DocKey::Record {
                table: st.clone(),
                key: sk.clone(),
            },
            Source::Attached {
                owner_table,
                owner_key,
                ..
            } => DocKey::Record {
                table: owner_table.clone(),
                key: owner_key.clone(),
            },
            Source::Map { .. } | Source::Quest { .. } => continue,
        };
        if skip.is_some_and(|skip| *skip == source_doc) {
            continue;
        }
        let path = match &site.source {
            Source::Attached { table, index, .. } => {
                FieldPath::new(format!("{table}[{index}].{}", site.path.as_str()))
            }
            _ => site.path.clone(),
        };
        if let Some(document) = documents.iter_mut().find(|d| d.key == source_doc)
            && let Some(editor) = document.editor.as_mut()
        {
            record_editor::refresh_referenced_path(ui, editor, project, service, &path);
        }
    }
}

impl App {
    /// Whether any open map document is in the middle of a live paint stroke.
    pub(crate) fn has_live_map_stroke(&self) -> bool {
        self.documents.iter().any(|document| {
            document
                .map
                .as_ref()
                .is_some_and(|map| map.edit.active_stroke.is_some())
        })
    }

    fn active_map_key(&self, ui: &Ui<Msg>) -> Option<Key> {
        match self.active_document_key(ui)? {
            DocKey::Map(key) => Some(key),
            _ => None,
        }
    }

    /// Applies the shared choices when the active map differs from the one
    /// last remembered. Checking at both ends of `update` covers dock tab
    /// clicks (the dock switches itself before emitting `Activate`) and a
    /// pointer press in the other half of a split view.
    fn sync_active_map_edit(&mut self, ui: &mut Ui<Msg>) {
        let active = self.active_map_key(ui);
        if active == self.map_edit_active_map {
            return;
        }
        if active.is_some() {
            self.apply_shared_map_edit(ui);
        }
        self.map_edit_active_map = active;
    }

    /// Mirrors the full map context into the main status bar while the narrow
    /// map strip shows a short form; clears it again when the short form ends.
    /// A message set during this update (for example a paste result) wins until
    /// the context changes again.
    fn sync_map_context_status(&mut self, ui: &mut Ui<Msg>, status_changed: bool) {
        let active = self.active_document_key(ui);
        let compact_full = active
            .as_ref()
            .and_then(|key| {
                self.documents
                    .iter()
                    .find(|document| &document.key == key)
                    .and_then(|document| document.map.as_ref())
            })
            .filter(|map| map.status_context_compact && !map.status_full_context.is_empty())
            .map(|map| map.status_full_context.clone());
        if let Some(full) = compact_full {
            if self.map_context_status_shown.as_deref() != Some(full.as_str()) {
                let current = ui[self.status]
                    .text(crate::shell::status::MESSAGE)
                    .unwrap_or("")
                    .to_owned();
                let current_is_hint = self.status_hint.as_deref() == Some(current.as_str());
                // Entering a compact map workspace replaces the previous message
                // once; a message set in this update (such as a paste result) wins
                // over the new context and stays until the context changes again.
                let replace = match self.map_context_status_shown.as_deref() {
                    None => true,
                    Some(shown) => {
                        current.is_empty() || current == shown || current_is_hint || !status_changed
                    }
                };
                if replace {
                    crate::shell::status::set_message(ui, self.status, full.clone());
                }
                self.map_context_status_shown = Some(full);
            }
        } else if let Some(previous) = self.map_context_status_shown.take()
            && ui[self.status].text(crate::shell::status::MESSAGE) == Some(previous.as_str())
        {
            crate::shell::status::set_message(ui, self.status, "");
        }
    }

    fn capture_active_map_edit(&mut self, ui: &Ui<Msg>) {
        let Some(key) = self.active_map_key(ui) else {
            return;
        };
        let doc_key = DocKey::Map(key);
        if let Some(state) = self
            .documents
            .iter()
            .find(|document| document.key == doc_key)
            .and_then(|document| document.map.as_ref())
        {
            self.map_edit_shared = state.edit.shared_state();
        }
    }

    fn apply_shared_map_edit(&mut self, ui: &mut Ui<Msg>) {
        let Some(key) = self.active_map_key(ui) else {
            return;
        };
        let doc_key = DocKey::Map(key);
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.key == doc_key)
        else {
            return;
        };
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(state) = self.documents[index].map.as_mut() else {
            return;
        };
        state.edit.apply_shared(&self.map_edit_shared);
        if let Some(schema) = open.project.map_schema() {
            state.edit.ensure_defaults(&open.project, schema);
        }
        self.refresh_map_after_change(ui, index, true);
        self.refresh_commands(ui);
    }

    /// Rebuilds every cached picture and prepared text that contains scheme
    /// colors after a theme or color scheme change.
    pub(crate) fn refresh_after_appearance(&mut self, ui: &mut Ui<Msg>) {
        crate::appearance::sync_icons(ui.scheme());
        let images = art::images();
        ui.set_menu_images(images.clone());
        ui[self.toolbar].set_images(images);
        self.tree.refresh_theme(ui, self.project_tree);
        let project = self.open.as_ref().map(|open| open.project.clone());
        self.find.refresh_theme(ui, project.as_deref());
        self.problem_state.refresh_theme(ui);
        crate::shell::git_panel::refresh_theme(ui, &self.git.widgets);
        if let Some(layout) = self.welcome_layout.as_ref() {
            crate::shell::welcome::refresh_theme(ui, layout);
        }
        if let Some(page) = self.start_page.clone() {
            crate::shell::start::apply_model(
                ui,
                &page,
                &self.start_state.model,
                &self.start_state.geometry,
            );
        }
        for document in &mut self.documents {
            if let Some(editor) = document.editor.as_mut() {
                record_editor::refresh_theme(ui, editor);
            }
            if let Some(quest) = document.quest.as_mut() {
                crate::quest_doc::refresh_theme(ui, quest);
            }
            if let Some(drawing) = document.client_drawing.as_ref() {
                crate::client_drawing::refresh_theme(ui, drawing);
            }
            if let Some(gfx) = document.gfx.as_ref() {
                crate::gfx_doc::refresh_theme(ui, gfx);
            }
            if let Some(sheet) = document.sheet.as_mut() {
                crate::gfx_sheet_doc::refresh_theme(ui, sheet);
            }
            if let Some(paint) = document.paint.as_mut() {
                crate::gfx_paint_doc::refresh_theme(ui, paint);
            }
            if let Some(help) = document.help.as_mut() {
                crate::help_doc::refresh_help_preview(ui, help);
            }
            if let Some(strings) = document.strings.as_ref() {
                crate::strings_doc::refresh_theme(ui, strings);
            }
            if let Some(git) = document.git.as_ref() {
                crate::git_diff_doc::refresh_theme(ui, git);
            }
            if let Some(schema_doc) = document.schema_doc.as_mut() {
                crate::schema_doc::refresh_theme(ui, schema_doc);
            }
            if let Some(formula) = document.formula.as_mut()
                && let Some(project) = project.as_ref()
            {
                crate::formula_doc::refresh_formula_doc(ui, formula, project);
            }
            if let Some(map) = document.map.as_mut() {
                crate::map_doc::refresh_theme(ui, map, project.as_deref());
            }
        }
        if let Some(dock) = self.properties_dock.as_ref() {
            crate::map_edit::properties::refresh_theme(ui, dock);
        }
        if let Some(dock) = self.entity_list_dock.as_mut() {
            dock.revision = u64::MAX;
        }
        if let (Some(map_key), Some(open)) = (self.last_map_key.clone(), self.open.as_ref()) {
            let revision = open.project.revision();
            self.rebuild_properties_dock(ui, &map_key, revision);
        }
        let compare_keys: Vec<DocKey> = self
            .documents
            .iter()
            .filter(|document| document.compare.is_some())
            .map(|document| document.key.clone())
            .collect();
        for key in compare_keys {
            crate::compare_doc::refresh_compare_document(self, ui, &key);
        }
        if self.open.is_some() {
            self.refresh_map_docks(ui);
        }
        if self.documents.iter().any(|document| {
            document.gui.is_some() || document.gui_theme.is_some() || document.gui_try_it.is_some()
        }) {
            crate::gui_doc::refresh_after_gui_change(self, ui, &DocKey::GuiTheme);
        }
        self.refresh_commands(ui);
    }

    /// Refreshes every derived surface after a project mutation: other open
    /// record editors (reference grids and fields), open tab titles, the
    /// window menu, the search index and Find results.
    fn refresh_after_project_revision(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let generation = open.project.client_tables_generation();
        let tables_changed = if generation != self.bitmaps_tables_generation {
            let tables = open.project.client_tables.clone();
            if let Some(source) = self.bitmaps.as_ref() {
                source.set_client_tables(&tables);
            }
            self.bitmaps_tables_generation = generation;
            let tables = Arc::new(tables);
            if let Some(service) = self.ref_ui.service.as_ref() {
                service.set_client_tables(tables.clone());
            }
            self.tree.set_client_tables(tables.clone());
            self.find.set_client_tables(tables);
            true
        } else {
            false
        };
        self.refresh_open_record_editors(ui);
        if tables_changed {
            self.refresh_client_drawing_previews(ui);
            self.refresh_client_drawing_documents(ui);
            self.schedule_validation(ui, None, false);
        }
        let compare_keys: Vec<DocKey> = self
            .documents
            .iter()
            .filter(|document| document.compare.is_some())
            .map(|document| document.key.clone())
            .collect();
        for key in compare_keys {
            crate::compare_doc::refresh_compare_document(self, ui, &key);
        }
        if let Some(open) = self.open.as_ref() {
            let project = open.project.clone();
            let panels: Vec<(Handle<bevel::DockPanel>, DocKey)> = self
                .documents
                .iter()
                // The loss report's title names the action that produced it.
                .filter(|document| document.key != DocKey::LossReport)
                .map(|document| (document.panel, document.key.clone()))
                .collect();
            for (panel, key) in panels {
                // The loss report keeps the action-specific title set when it
                // was opened (Export/Build/Import Report).
                if matches!(key, DocKey::LossReport) {
                    continue;
                }
                let title = document_title(Some(&project), &key);
                ui.set_panel_title(panel, title);
            }
        }
        self.refresh_window_menu(ui);
        self.refresh_search_after_revision(ui);
        self.find_project_revision_changed(ui);
        self.refresh_problems_view(ui);
        self.sync_problem_status(ui);
        if let Some(project) = self.open.as_ref().map(|open| open.project.clone()) {
            crate::gui_doc::try_it::refresh_all(self, ui, &project);
        }
        self.refresh_commands(ui);
        self.sync_caption(ui);
    }

    /// Refreshes only the surfaces that depend on one edited field: the
    /// active editor's affected widgets and any open editor showing a reference
    /// to the changed record. Tree row, tab title and the references list are
    /// updated by their own paths; unrelated editors are left alone.
    fn refresh_after_targeted_edit(&mut self, ui: &mut Ui<Msg>, refresh: TargetedRefresh) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let refs = Arc::clone(&open.refs);
        let service = self.ref_ui.service();
        match refresh {
            TargetedRefresh::Full | TargetedRefresh::Gui => {}
            TargetedRefresh::RecordField { doc, target, paths } => {
                if let Some(document) = self.documents.iter_mut().find(|d| d.key == doc)
                    && let Some(editor) = document.editor.as_mut()
                {
                    record_editor::refresh_after_field_change(
                        ui, editor, &project, service, &paths,
                    );
                }
                refresh_target_referencing_editors(
                    &mut self.documents,
                    ui,
                    &project,
                    &refs,
                    service,
                    &target.table,
                    &target.key,
                    Some(&doc),
                );
                // Open maps show names of referenced records in their entity
                // lists; refresh those docks after the model changed.
                if self.documents.iter().any(|document| {
                    document
                        .map
                        .as_ref()
                        .is_some_and(|map| map.edit.active_stroke.is_none())
                }) {
                    self.refresh_map_docks(ui);
                }
            }
            TargetedRefresh::QuestMeta { key } => {
                self.tree
                    .refresh_quest_row(ui, &mut self.project_tree, &project, &key);
                refresh_target_referencing_editors(
                    &mut self.documents,
                    ui,
                    &project,
                    &refs,
                    service,
                    "quests",
                    &key,
                    None,
                );
            }
            TargetedRefresh::QuestSource { doc, key } => {
                self.tree
                    .refresh_quest_row(ui, &mut self.project_tree, &project, &key);
                refresh_target_referencing_editors(
                    &mut self.documents,
                    ui,
                    &project,
                    &refs,
                    service,
                    "quests",
                    &key,
                    Some(&doc),
                );
            }
        }
        self.refresh_search_after_revision(ui);
        self.find_project_revision_changed(ui);
    }

    /// Stops the pending typing-pause full refresh, if any.
    fn cancel_typing_refresh(&mut self, ui: &mut Ui<Msg>) {
        if let Some(timer) = self.typing_refresh_timer.take() {
            ui.kill_timer(timer);
        }
    }

    /// Restarts the typing-pause timer so one full refresh runs after the
    /// user stops typing for [`TYPING_REFRESH_PAUSE`].
    fn schedule_typing_refresh(&mut self, ui: &mut Ui<Msg>) {
        self.cancel_typing_refresh(ui);
        self.typing_refresh_timer = Some(ui.set_timer(
            TYPING_REFRESH_PAUSE,
            Msg::Project(ProjectMsg::TypingRefreshPause),
        ));
    }

    /// Runs a pending pause refresh immediately, for example before a tab
    /// change so the newly shown tab sees the current derived state.
    fn flush_pending_typing_refresh(&mut self, ui: &mut Ui<Msg>) {
        if self.typing_refresh_timer.take().is_none() {
            return;
        }
        if self.open.is_none() {
            return;
        }
        if self.has_live_map_stroke() {
            self.deferred_paint_refresh = true;
            return;
        }
        self.refresh_after_project_revision(ui);
        self.refresh_live_references(ui);
    }

    /// Commits multiple targeted edits from one message, merging compatible
    /// ones and promoting a conflict to a full refresh.
    pub(crate) fn note_targeted_refresh(&mut self, refresh: TargetedRefresh) {
        self.pending_targeted_refresh = Some(match self.pending_targeted_refresh.take() {
            Some(existing) => existing.merge(refresh),
            None => refresh,
        });
    }

    /// Handles the typing-pause timer: one full refresh, never during a map
    /// paint stroke (the stroke-end deferred refresh covers it instead).
    fn typing_refresh_pause(&mut self, ui: &mut Ui<Msg>) {
        self.typing_refresh_timer = None;
        if self.open.is_none() {
            return;
        }
        if self.has_live_map_stroke() {
            self.deferred_paint_refresh = true;
            return;
        }
        self.refresh_after_project_revision(ui);
    }

    /// Applies a quest metadata title change without rebuilding every open
    /// document and the whole Project tree, which would make typing in the
    /// title box slow and steal focus on the first key.
    pub(crate) fn apply_quest_meta_command(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &Key,
        command: Command,
        coalesce: bool,
    ) -> Result<(), String> {
        {
            let Some(open) = self.open.as_ref() else {
                return Err("No project open".to_owned());
            };
            command
                .validate(&open.project)
                .map_err(|error| format!("Invalid value: {error}"))?;
        }
        let Some(applied) = self.edit_project(|project, refs| command.apply(project, refs)) else {
            return Err("No project open".to_owned());
        };
        applied.map_err(|error| format!("Edit failed: {error}"))?;
        self.project_undo.push(command, coalesce);
        self.schedule_validation(
            ui,
            Some(RecordRef::new("quests".to_owned(), key.clone())),
            false,
        );
        self.refresh_commands(ui);
        self.sync_caption(ui);
        Ok(())
    }

    /// Marks a quest metadata title edit for targeted refresh (tree row and
    /// tab title) instead of refreshing every open editor.
    pub(crate) fn note_quest_meta_edit(&mut self, key: Key) {
        self.note_targeted_refresh(TargetedRefresh::QuestMeta { key });
    }

    /// Marks a quest source edit for targeted refresh (tree row and any open
    /// record editor referencing the quest) instead of refreshing every editor.
    pub(crate) fn note_quest_source_edit(&mut self, key: Key) {
        self.note_targeted_refresh(TargetedRefresh::QuestSource {
            doc: DocKey::Quest(key.clone()),
            key,
        });
    }

    /// Routes one project mutation through `edit_project_fields`, keeping the
    /// tree tooltip context's weak project/ref handles valid.
    pub(crate) fn edit_project<R>(
        &mut self,
        edit: impl FnOnce(&mut Project, &mut RefIndex) -> R,
    ) -> Option<R> {
        let quest_envs = quest_env_handles(&self.documents);
        edit_project_fields(&mut self.open, &self.tree, &self.bitmaps, &quest_envs, edit)
    }

    #[cfg(test)]
    pub(crate) fn recovery_has_offer(&self) -> bool {
        crate::recovery::has_offer_for_test(self)
    }

    #[cfg(test)]
    pub(crate) fn recovery_offer_rows(&self) -> Vec<(String, String)> {
        crate::recovery::offer_rows_for_test(self)
    }

    pub(crate) fn handle_message(&mut self, message: Msg, ui: &mut Ui<Msg>) {
        match message {
            Msg::Menu(message) => self.handle_menu(ui, message),
            Msg::Dock(message) => self.handle_dock(ui, message),
            Msg::Project(message) => self.handle_project(ui, message),
            Msg::Document(message) => self.handle_document(ui, message),
            Msg::View(message) => self.handle_view(ui, message),
            Msg::Help(message) => self.handle_help(ui, message),
            Msg::Editor(message) => self.handle_editor(ui, message),
            Msg::Tree(TreeMsg::ContextMenu(point)) => {
                if crate::shell::dock::tab_context_menu(self, ui, point) {
                    return;
                }
                if ui.has_focus(self.problem_state.list) {
                    if let Some(row) = ui[self.problem_state.list].selection()
                        && self
                            .problem_state
                            .view
                            .get(row)
                            .is_some_and(|entry| entry.count > 1)
                    {
                        self.handle_problems(ui, crate::msg::ProblemsMsg::PlacesMenu { row });
                    }
                } else if !git_panel::list_keyboard_context_menu(self, ui, point)
                    && !crate::client_view::client_offset_context_menu(self, ui, point)
                    && !crate::map_edit::context_menu::map_context_menu(self, ui, point)
                    && !crate::editor::grid_ops::grid_context_menu(self, ui, point)
                    && !git_panel::editor_context_menu(self, ui, point)
                    && !ui.show_widget_context_menu_at(self.form, point)
                {
                    self.handle_tree_message(ui, TreeMsg::ContextMenu(point));
                }
            }
            Msg::Tree(message) => self.handle_tree_message(ui, message),
            Msg::Ref(message) => {
                if let crate::msg::RefMsg::ThumbReady(ready) = &message {
                    crate::schema_doc::apply_thumb_ready(self, ui, ready);
                    crate::quest_doc::apply_thumb_ready(self, ui, ready);
                    crate::quest_doc::apply_picker_thumb_ready(self, ui, ready);
                    if let Some(dialog) = self.new_quest_dialog.as_mut() {
                        let service = self.ref_ui.service();
                        crate::dialogs::apply_new_quest_thumb_ready(service, dialog, ui, ready);
                    }
                }
                self.handle_ref_message(ui, message)
            }
            Msg::Problems(message) => self.handle_problems(ui, message),
            Msg::Search(message) => self.handle_search_message(ui, message),
            Msg::Find(message) => self.handle_find(ui, message),
            Msg::Command(message) => self.handle_command_message(ui, message),
            Msg::Map(message) => self.handle_map_message(ui, message),
            Msg::Arena(message) => crate::arena_doc::handle_message(self, ui, message),
            Msg::CoordPicker(message) => self.handle_coord_picker_message(ui, message),
            Msg::Preview(message) => self.handle_preview_message(ui, message),
            Msg::Formula(message) => self.handle_formula_message(ui, message),
            Msg::ClientDrawing(message) => self.handle_client_drawing_message(ui, message),
            Msg::GuiExport(message) => {
                self.handle_gui_export_message(ui, message);
            }
            Msg::Gfx(message) => self.handle_gfx_message(ui, message),
            Msg::Paint(message) => self.handle_paint_message(ui, message),
            Msg::Schema(message) => crate::schema_doc::handle_message(self, ui, message),
            Msg::Strings(message) => self.handle_strings_message(ui, message),
            Msg::HelpDoc(message) => self.handle_help_doc_message(ui, message),
            Msg::Bulk(message) => self.handle_bulk_message(ui, message),
            Msg::Quest(message) => self.handle_quest_message(ui, message),
            Msg::Watch(message) => crate::watch::handle_watch_message(self, ui, message),
            Msg::Git(message) => git_panel::handle_message(self, ui, message),
            Msg::Work(message) => self.handle_work_message(ui, message),
            Msg::Status(message) => self.handle_status_message(ui, message),
            Msg::Compare(message) => self.handle_compare_message(ui, message),
            Msg::Recovery(message) => crate::recovery::handle_message(self, ui, message),
            Msg::Start(message) => self.handle_start(ui, message),
            Msg::Gui(message) => crate::gui_doc::handle_gui_message(self, ui, message),
        }
        self.capture_focused_document(ui);
        let map_panning = self
            .documents
            .iter()
            .any(|document| document.map.as_ref().is_some_and(|map| map.is_panning()));
        if self.has_live_map_stroke() || self.deferred_paint_refresh {
            self.deferred_paint_refresh = true;
            return;
        }
        self.refresh_live_references(ui);
        if map_panning {
            self.refresh_minimap_frame(ui);
        } else {
            self.refresh_map_docks(ui);
        }
    }

    fn handle_menu(&mut self, ui: &mut Ui<Msg>, message: MenuMsg) {
        match message {
            MenuMsg::NewProject => self.open_new_project_dialog(ui),
            MenuMsg::OpenProject => self.show_open_dialog(ui),
            MenuMsg::NewScreen => {
                let source = self.bitmaps.clone();
                crate::gui_doc::create::open_new_screen(self, ui, source.as_ref());
            }
            MenuMsg::OpenRecent(path) => {
                self.request_project_switch(ui, PendingSwitch::OpenProject(path))
            }
            MenuMsg::RemoveRecent(path) => self.remove_recent_project(ui, &path),
            MenuMsg::Save | MenuMsg::SaveAll => {
                self.save_project(ui);
            }
            MenuMsg::CloseDocument => self.close_active_document(ui),
            MenuMsg::SwitchPromptResult(result) => self.finish_switch_prompt(ui, result),
            MenuMsg::NextDocument => self.cycle_document(ui, true),
            MenuMsg::PreviousDocument => self.cycle_document(ui, false),
            MenuMsg::CloseOthers => self.close_others_documents(ui),
            MenuMsg::CloseOthersExcept(key) => self.close_others_except(ui, &key),
            MenuMsg::ReopenClosedTab => self.reopen_closed_tab(ui),
            MenuMsg::ShowInProjectTree => self.show_active_in_project_tree(ui),
            MenuMsg::ShowInProjectTreeFor(key) => {
                let _ = self.show_document_in_project_tree(ui, &key);
                self.refresh_commands(ui);
            }
            MenuMsg::NextProblem => self.problem_next(ui, true),
            MenuMsg::PreviousProblem => self.problem_next(ui, false),
            MenuMsg::CloseProject => self.request_close_project(ui),
            MenuMsg::Exit => self.request_exit(ui),
            MenuMsg::Undo => self.undo_redo(ui, true),
            MenuMsg::Redo => self.undo_redo(ui, false),
            MenuMsg::Cut => self.handle_edit_clipboard(ui, EditAction::Cut),
            MenuMsg::Copy => self.handle_edit_clipboard(ui, EditAction::Copy),
            MenuMsg::Paste => self.handle_edit_clipboard(ui, EditAction::Paste),
            MenuMsg::Delete => self.handle_edit_clipboard(ui, EditAction::Delete),
            MenuMsg::SelectNone => self.handle_select_none(ui),
            MenuMsg::SelectAll => self.handle_edit_clipboard(ui, EditAction::SelectAll),
            MenuMsg::MirrorLeftRight => {
                if let Some(doc @ DocKey::Map(_)) = self.active_document_key(ui) {
                    crate::map_edit::handle_edit(
                        self,
                        ui,
                        &doc,
                        crate::map_edit::MapEditMsg::MirrorLeftRight,
                    );
                    self.refresh_commands(ui);
                }
            }
            MenuMsg::MirrorTopBottom => {
                if let Some(doc @ DocKey::Map(_)) = self.active_document_key(ui) {
                    crate::map_edit::handle_edit(
                        self,
                        ui,
                        &doc,
                        crate::map_edit::MapEditMsg::MirrorTopBottom,
                    );
                    self.refresh_commands(ui);
                }
            }
            MenuMsg::Find => self.open_find(ui),
            MenuMsg::FindNext => self.find_next(ui, true),
            MenuMsg::FindPrevious => self.find_next(ui, false),
            MenuMsg::GoTo => self.open_go_to(ui),
            MenuMsg::InsertReference => {
                if let Some(doc @ DocKey::Quest(_)) = self.active_document_key(ui) {
                    crate::quest_doc::open_insert_reference(self, ui, &doc);
                }
            }
            MenuMsg::Validate => self.validate_project(ui),
            MenuMsg::UpdateSchemas => self.open_schema_update_dialog(ui),
            MenuMsg::ImportProject => self.open_import_dialog(ui),
            MenuMsg::ExportProject(format) => self.open_export_dialog(ui, format),
            MenuMsg::ExportClientDrawing => self.open_client_drawing_export_dialog(ui),
            MenuMsg::ExportGui => self.open_gui_export_dialog(ui),
            MenuMsg::BuildProject => self.open_build_dialog(ui),
            MenuMsg::BuildTarget(name) => self.start_build_target(ui, &name),
            MenuMsg::BuildAll => self.start_build_all(ui),
            MenuMsg::ManageTargets => self.open_targets_dialog(ui),
            MenuMsg::GitCommit => git_panel::menu_commit(self, ui),
            MenuMsg::GitPull => git_panel::menu_network(self, ui, crate::msg::GitOperation::Pull),
            MenuMsg::GitPush => git_panel::menu_network(self, ui, crate::msg::GitOperation::Push),
            MenuMsg::GitFetch => git_panel::menu_network(self, ui, crate::msg::GitOperation::Fetch),
            MenuMsg::GitSwitchBranch => {
                git_panel::show_branch_dialog(self, ui, crate::msg::GitBranchDialogKind::Switch)
            }
            MenuMsg::GitNewBranch => {
                git_panel::show_branch_dialog(self, ui, crate::msg::GitBranchDialogKind::New)
            }
            MenuMsg::GitHistory => {
                git_panel::open_history(self, ui, None);
            }
            MenuMsg::GitInitialize => git_panel::initialize_repository(self, ui),
            MenuMsg::Options => self.open_settings_dialog(ui),
            MenuMsg::ShowPalette => self.open_palette(ui),
            MenuMsg::CloseAllDocuments => self.close_all_documents(ui),
            MenuMsg::AddRecord(table) => {
                let node_key = format!("table:{table}");
                self.handle_tree_message(
                    ui,
                    TreeMsg::ContextAction {
                        action: crate::msg::TreeAction::New,
                        node_key,
                    },
                );
            }
            MenuMsg::BulkEdit(table) => self.open_bulk_edit_dialog(ui, &table),
            MenuMsg::OpenDocument(key) => self.open_document(key, ui),
            MenuMsg::ActivateDocument(key) => self.activate_document(ui, &key),
            MenuMsg::SplitEditor => self.split_editor(ui),
            MenuMsg::CloseSplit => self.unsplit_editor(ui),
            MenuMsg::MoveTabToOtherGroup => self.move_active_tab_to_other_group(ui),
            MenuMsg::PinTab => {
                if let Some(key) = self.active_document_key(ui) {
                    self.set_tab_pinned(ui, &key, true);
                } else {
                    status::set_message(ui, self.status, "No active document to pin");
                }
            }
            MenuMsg::UnpinTab => {
                if let Some(key) = self.active_document_key(ui) {
                    self.set_tab_pinned(ui, &key, false);
                } else {
                    status::set_message(ui, self.status, "No active document to unpin");
                }
            }
            MenuMsg::SetTabPinned { key, pinned } => self.set_tab_pinned(ui, &key, pinned),
            MenuMsg::ShowStartPage => self.show_start_page(ui, true),
            MenuMsg::TryIt => {
                let screen = match self.active_document_key(ui) {
                    Some(DocKey::GuiScreen(screen)) | Some(DocKey::GuiTryIt(screen)) => {
                        Some(screen)
                    }
                    _ => None,
                };
                if let Some(screen) = screen {
                    self.open_document(DocKey::GuiTryIt(screen), ui);
                } else {
                    status::set_message(ui, self.status, "Open an Interface screen first");
                }
            }
        }
    }

    fn handle_dock(&mut self, ui: &mut Ui<Msg>, message: DockMsg) {
        match message {
            DockMsg::CloseRequested(id) => self.request_close_panel(ui, &id),
            DockMsg::Activate(id) => {
                self.finish_live_map_strokes(ui);
                self.flush_pending_typing_refresh(ui);
                if matches!(id.as_str(), dock::PROBLEMS_ID | dock::OUTPUT_ID) {
                    self.restore_problems_height(ui);
                }
                if let Some(index) = self
                    .documents
                    .iter()
                    .position(|document| document.open && document.key.panel_id() == id)
                {
                    let key = self.documents[index].key.clone();
                    let panel = self.documents[index].panel;
                    if let DocKey::Map(map_key) = &key {
                        self.last_map_key = Some(map_key.clone());
                    }
                    self.quest_focused
                        .store(self.documents[index].quest.is_some(), Ordering::Relaxed);
                    if matches!(key, DocKey::Compare { .. }) {
                        crate::compare_doc::refresh_compare_document(self, ui, &key);
                    }
                    // A click inside a document that already received focus should keep
                    // that control focused; tab clicks and Ctrl+Tab focus the document's
                    // first field.
                    if !ui.contains_focus(panel) {
                        self.focus_document(ui, &key);
                    }
                } else if id == welcome::EMPTY_WORKSPACE_ID {
                    if let Some(page) = self.start_page.clone() {
                        start::focus_first(ui, &page);
                    }
                } else {
                    self.focus_panel_by_id(ui, &id);
                }
                self.refresh_commands(ui);
            }
            DockMsg::StateChanged(id, state) => {
                let _ = state;
                self.map_auto_hidden_panels.retain(|panel| panel != &id);
            }
            DockMsg::LayoutChanged => self.persist_layout(ui),
            DockMsg::DocumentOrderChanged(order) => {
                let _ = order;
                self.persist_layout(ui);
            }
            DockMsg::PromoteDocument(id) => {
                if let Some(index) = self
                    .documents
                    .iter()
                    .position(|document| document.key.panel_id() == id)
                {
                    self.promote_preview_index(ui, index);
                }
            }
            DockMsg::TabPinClicked(id) => {
                if let Some(key) = self
                    .documents
                    .iter()
                    .find(|document| document.open && document.key.panel_id() == id)
                    .map(|document| document.key.clone())
                {
                    self.set_tab_pinned(ui, &key, false);
                }
            }
        }
    }

    /// Handles a user close request from the dock: documents ask before discarding a
    /// dirty record; tool panels still hide so View can restore them.
    fn request_close_panel(&mut self, ui: &mut Ui<Msg>, id: &str) {
        self.finish_live_map_strokes(ui);
        if let Some(index) = self
            .documents
            .iter()
            .position(|document| document.key.panel_id() == id)
        {
            let key = self.documents[index].key.clone();
            // Commit the focused control (it may belong to this tab or another);
            // invalid text is not a reason to block closing a different tab.
            let _ = self.commit_focused_edit(ui);
            let Some(index) = self
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            let invalid = self.documents[index]
                .editor
                .as_ref()
                .is_some_and(record_editor::has_invalid_input);
            if self.documents[index].dirty || invalid {
                let title =
                    document_title(self.open.as_ref().map(|open| open.project.as_ref()), &key);
                self.pending_close = Some(key);
                dialogs::unsaved::show_unsaved_dialog(
                    ui,
                    self.form,
                    "Save changes before closing this document?",
                    &[title],
                    dialogs::unsaved::UnsavedAction::Document,
                );
            } else {
                self.close_document_now(ui, &key);
            }
            return;
        }
        let panel = match id {
            dock::PROJECT_ID => Some(self.project_panel),
            dock::PROBLEMS_ID => Some(self.problems_panel),
            dock::OUTPUT_ID => Some(self.output_panel),
            dock::FIND_ID => Some(self.find_panel),
            dock::GIT_ID => Some(self.git_panel),
            _ => None,
        };
        if let Some(panel) = panel {
            ui.close_panel(panel);
            if matches!(id, dock::FIND_ID | dock::GIT_ID)
                && ui[self.dock].is_panel_active(dock::PROBLEMS_ID) == Some(true)
            {
                self.restore_problems_height(ui);
            }
            self.refresh_view_checks(ui);
            self.persist_layout(ui);
        }
    }

    /// Destroys one document panel; reopening the record builds it fresh.
    fn close_document_now(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        self.close_documents_now(ui, std::slice::from_ref(key));
    }

    fn close_documents_now(&mut self, ui: &mut Ui<Msg>, keys: &[DocKey]) {
        for key in keys {
            if let Some(index) = self
                .documents
                .iter()
                .position(|document| &document.key == key)
            {
                let mut document = self.documents.remove(index);
                if let Some(map) = document.map.as_mut() {
                    map_doc::cancel_timers(ui, map);
                }
                if let Some(try_it) = document.gui_try_it.as_mut() {
                    crate::gui_doc::try_it::cancel_timers(ui, try_it);
                }
                ui.remove_panel(document.panel);
                self.watch.document_closed(&document.key);
                if !document.preview {
                    self.closed_tabs
                        .push((document.key.clone(), document.pinned));
                    if self.closed_tabs.len() > 20 {
                        self.closed_tabs.remove(0);
                    }
                }
            }
        }
        if let Some(active) = self.active_document_key(ui) {
            if let DocKey::Map(map_key) = &active {
                self.last_map_key = Some(map_key.clone());
            }
            self.focus_document(ui, &active);
        }
        self.refresh_window_menu(ui);
        self.refresh_commands(ui);
        self.sync_caption(ui);
        self.persist_layout(ui);
    }

    /// Closes a GUI document tab whose new screen was undone, keeping its
    /// history so Redo can recreate the screen and tab.
    pub(crate) fn park_closed_gui_document(&mut self, ui: &mut Ui<Msg>, key: &DocKey) -> bool {
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == key)
        else {
            return false;
        };
        let document = self.documents.remove(index);
        ui.remove_panel(document.panel);
        self.watch.document_closed(&document.key);
        self.parked_gui_history
            .push((key.clone(), document.gui_history, document.gui_save_point));
        if let Some(active) = self.active_document_key(ui) {
            self.focus_document(ui, &active);
        }
        self.refresh_window_menu(ui);
        self.refresh_commands(ui);
        self.sync_caption(ui);
        self.persist_layout(ui);
        true
    }

    /// Window > Reopen Closed Tab: reopens the latest closed tab that still exists.
    fn reopen_closed_tab(&mut self, ui: &mut Ui<Msg>) {
        let project = self.open.as_ref().map(|open| open.project.clone());
        while let Some((key, pinned)) = self.closed_tabs.pop() {
            let Some(project) = project.as_ref() else {
                return;
            };
            if !document_key_available(project, &key) {
                continue;
            }
            if !self.documents.iter().any(|document| document.key == key) {
                self.open_document(key.clone(), ui);
            } else if let Some(panel) = self
                .documents
                .iter()
                .find(|document| document.key == key)
                .map(|document| document.panel)
            {
                ui.activate_panel(panel);
                self.focus_document(ui, &key);
            }
            if pinned
                && let Some(index) = self
                    .documents
                    .iter()
                    .position(|document| document.key == key)
            {
                self.documents[index].pinned = true;
                self.documents[index].preview = false;
                let panel = self.documents[index].panel;
                ui.set_panel_preview(panel, false);
                ui.set_panel_tab_pinned(panel, true);
            }
            let title = document_title(Some(project), &key);
            status::set_message(ui, self.status, format!("Reopened {title}"));
            self.refresh_window_menu(ui);
            self.refresh_commands(ui);
            self.persist_layout(ui);
            return;
        }
        status::set_message(ui, self.status, "No closed tabs to reopen");
    }

    fn bulk_close_targets(&self, keep: Option<&DocKey>) -> Vec<DocKey> {
        self.documents
            .iter()
            .filter(|document| {
                document.open && !document.pinned && keep.is_none_or(|keep| &document.key != keep)
            })
            .map(|document| document.key.clone())
            .collect()
    }

    /// The unsaved tabs that "Don't Save" in a Close All / Close Others prompt
    /// will actually revert and close. Tabs that stay open and project edits
    /// without a tab are not part of that prompt.
    fn bulk_close_items(&self, targets: &[DocKey]) -> Vec<String> {
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let mut items: Vec<String> = Vec::new();
        for key in targets {
            if let Some(document) = self.documents.iter().find(|document| &document.key == key)
                && (document.dirty || self.document_has_invalid_input(document))
            {
                let title = document_title(project, key);
                if !items.contains(&title) {
                    items.push(title);
                }
            }
        }
        items
    }

    fn close_documents_with_prompt(&mut self, ui: &mut Ui<Msg>, targets: Vec<DocKey>) {
        if targets.is_empty() {
            return;
        }
        let dirty = targets.iter().any(|key| {
            self.documents
                .iter()
                .find(|document| &document.key == key)
                .is_some_and(|document| document.dirty || self.document_has_invalid_input(document))
        });
        if !dirty {
            let count = targets.len();
            self.close_documents_now(ui, &targets);
            status::set_message(
                ui,
                self.status,
                if count == 1 {
                    "Closed document".to_owned()
                } else {
                    format!("Closed {count} documents")
                },
            );
            return;
        }
        let items = self.bulk_close_items(&targets);
        self.pending_bulk_close = Some(targets);
        dialogs::unsaved::show_unsaved_dialog(
            ui,
            self.form,
            "Save changes before closing these documents?",
            &items,
            dialogs::unsaved::UnsavedAction::CloseDocuments,
        );
    }

    fn finish_close_bulk_prompt(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(targets) = self.pending_bulk_close.take() else {
            return;
        };
        match result {
            ModalResult::Yes => {
                self.save_project_for(ui, PendingAfterSave::CloseDocuments(targets));
            }
            ModalResult::No => {
                for key in &targets {
                    self.revert_document(ui, key);
                }
                let count = targets.len();
                self.close_documents_now(ui, &targets);
                status::set_message(
                    ui,
                    self.status,
                    if count == 1 {
                        "Closed document".to_owned()
                    } else {
                        format!("Closed {count} documents")
                    },
                );
            }
            _ => self.cancel_remaining_after_save_actions(),
        }
    }

    fn finish_close_prompt(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(key) = self.pending_close.take() else {
            return;
        };
        match result {
            ModalResult::Yes => {
                let invalid = self
                    .documents
                    .iter()
                    .find(|document| document.key == key)
                    .and_then(|document| document.editor.as_ref())
                    .is_some_and(record_editor::has_invalid_input);
                if invalid {
                    self.focus_document_invalid(ui, &key);
                } else {
                    self.save_project_for(ui, PendingAfterSave::CloseDocument(key));
                }
            }
            ModalResult::No => {
                self.revert_document(ui, &key);
                self.close_document_now(ui, &key);
            }
            _ => self.cancel_remaining_after_save_actions(),
        }
    }

    /// Activates one document, focuses its first invalid field or cell and shows
    /// the invalid-value status message. Returns whether the document had one.
    fn focus_document_invalid(&mut self, ui: &mut Ui<Msg>, key: &DocKey) -> bool {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return false;
        };
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == key)
        else {
            return false;
        };
        let panel = self.documents[index].panel;
        ui.activate_panel(panel);
        ui.relayout(self.form);
        let focused = self.documents[index]
            .editor
            .as_mut()
            .is_some_and(|editor| record_editor::focus_first_invalid(ui, editor, &project));
        if focused {
            status::set_message(
                ui,
                self.status,
                "Fix the highlighted invalid value to continue",
            );
        }
        focused
    }

    fn document_has_invalid_input(&self, document: &Document) -> bool {
        document
            .editor
            .as_ref()
            .is_some_and(record_editor::has_invalid_input)
    }

    fn any_invalid_input(&self) -> bool {
        self.documents
            .iter()
            .any(|document| self.document_has_invalid_input(document))
    }

    /// Whether closing the project or exiting would lose unsaved edits.
    pub(crate) fn has_unsaved_changes(&self) -> bool {
        self.has_unsaved_changes_excluding(&BTreeSet::new())
    }

    /// Whether changes outside `excluded` are still unsaved. Paths the user
    /// knowingly left out of a save do not count.
    fn has_unsaved_changes_excluding(&self, excluded: &BTreeSet<String>) -> bool {
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let project_dirty = project.is_some_and(|project| {
            if excluded.is_empty() {
                project.is_dirty()
            } else {
                project
                    .pending_save_paths()
                    .iter()
                    .any(|path| !excluded.contains(path))
            }
        });
        project_dirty
            || self.documents.iter().any(|document| {
                (document.dirty || self.document_has_invalid_input(document))
                    && !crate::shell::git_reload::document_is_excluded(
                        project,
                        &document.key,
                        excluded,
                    )
            })
            || (excluded.is_empty() && self.any_invalid_input())
    }

    /// Human-readable list of what would be lost on close or exit.
    fn unsaved_items_excluding(&self, excluded: &BTreeSet<String>) -> Vec<String> {
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let mut items: Vec<String> = Vec::new();
        for document in &self.documents {
            if (document.dirty || self.document_has_invalid_input(document))
                && !crate::shell::git_reload::document_is_excluded(project, &document.key, excluded)
            {
                let title = document_title(project, &document.key);
                if !items.contains(&title) {
                    items.push(title);
                }
            }
        }
        if let Some(project) = project
            && project.is_dirty()
        {
            for path in project.pending_save_paths() {
                if excluded.contains(&path) {
                    continue;
                }
                let title = crate::display::changed_path_title(Some(project), &path);
                if !items.contains(&title) {
                    items.push(title);
                }
            }
        }
        if items.is_empty() {
            items.push("Project changes".to_owned());
        }
        items
    }

    fn request_close_project(&mut self, ui: &mut Ui<Msg>) {
        self.cancel_remaining_after_save_actions();
        self.request_close_project_excluding(ui, &BTreeSet::new());
    }

    fn request_close_project_excluding(&mut self, ui: &mut Ui<Msg>, excluded: &BTreeSet<String>) {
        self.finish_live_map_strokes(ui);
        let _ = self.commit_focused_edit(ui);
        if self.wait_for_active_save(PendingAfterSave::CloseProject { discard: false }) {
            return;
        }
        if !self.has_unsaved_changes_excluding(excluded) {
            self.close_project_now(ui, false);
            return;
        }
        let items = self.unsaved_items_excluding(excluded);
        self.pending_app_close = Some(PendingAppClose::Project);
        self.pending_after_save_excluded = excluded.iter().cloned().collect();
        dialogs::unsaved::show_unsaved_dialog(
            ui,
            self.form,
            "Save changes before closing the project?",
            &items,
            dialogs::unsaved::UnsavedAction::ProjectClose,
        );
    }

    fn request_exit(&mut self, ui: &mut Ui<Msg>) {
        self.cancel_remaining_after_save_actions();
        self.request_exit_excluding(ui, &BTreeSet::new());
    }

    fn request_exit_excluding(&mut self, ui: &mut Ui<Msg>, excluded: &BTreeSet<String>) {
        self.finish_live_map_strokes(ui);
        let _ = self.commit_focused_edit(ui);
        if self.wait_for_active_save(PendingAfterSave::Exit { discard: false }) {
            return;
        }
        if !self.has_unsaved_changes_excluding(excluded) {
            self.exit_now(ui, false);
            return;
        }
        let items = self.unsaved_items_excluding(excluded);
        self.pending_app_close = Some(PendingAppClose::Exit);
        self.pending_after_save_excluded = excluded.iter().cloned().collect();
        dialogs::unsaved::show_unsaved_dialog(
            ui,
            self.form,
            "Save changes before exiting EO Studio?",
            &items,
            dialogs::unsaved::UnsavedAction::Exit,
        );
    }

    fn finish_app_close_prompt(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(action) = self.pending_app_close.take() else {
            return;
        };
        let excluded = std::mem::take(&mut self.pending_after_save_excluded);
        match result {
            ModalResult::Yes => {
                let after = match action {
                    PendingAppClose::Project => PendingAfterSave::CloseProject { discard: false },
                    PendingAppClose::Exit => PendingAfterSave::Exit { discard: false },
                };
                if excluded.is_empty() {
                    self.save_project_for(ui, after);
                } else {
                    self.save_project_excluding_after(ui, &excluded, after);
                }
            }
            ModalResult::No => {
                let after = match action {
                    PendingAppClose::Project => PendingAfterSave::CloseProject { discard: true },
                    PendingAppClose::Exit => PendingAfterSave::Exit { discard: true },
                };
                self.run_after_save(ui, after);
            }
            _ => self.cancel_remaining_after_save_actions(),
        }
    }

    /// Moves the document's undo cursor back to its save point, reverting its edits.
    fn revert_document(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        if matches!(key, DocKey::Quest(_)) {
            crate::quest_doc::revert_document(self, ui, key);
            return;
        }
        if matches!(
            key,
            DocKey::GuiScreen(_) | DocKey::GuiTheme | DocKey::GuiMessages
        ) {
            crate::gui_doc::revert_document(self, ui, key);
            return;
        }
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == key)
        else {
            return;
        };
        let changed = match &self.documents[index].key {
            DocKey::Record { table, key } => Some(RecordRef::new(table.clone(), key.clone())),
            DocKey::Map(key) => Some(RecordRef::new("maps".to_owned(), key.clone())),
            _ => None,
        };
        let is_formula = self.documents[index].formula.is_some();
        let is_gfx = matches!(
            self.documents[index].key,
            DocKey::Gfx(_) | DocKey::GfxSheet { .. } | DocKey::GfxPaint { .. }
        );
        let mut error = None;
        let mut gfx_steps = Vec::new();
        let quest_envs = quest_env_handles(&self.documents);
        {
            let document = &mut self.documents[index];
            let target_cursor = document.save_cursor;
            let reverted = edit_project_fields(
                &mut self.open,
                &self.tree,
                &self.bitmaps,
                &quest_envs,
                |project, refs| {
                    while !document.undo.is_clean_at(document.save_point) {
                        let cursor = document.undo.cursor();
                        let step_command = if cursor > target_cursor {
                            document.undo.undo_command().cloned()
                        } else if cursor < target_cursor {
                            document.undo.redo_command().cloned()
                        } else {
                            break;
                        };
                        let step = if cursor > target_cursor {
                            document.undo.undo(project, refs)
                        } else {
                            document.undo.redo(project, refs)
                        };
                        match step {
                            Ok(true) => {
                                if let Some(command) = step_command {
                                    gfx_steps.push((command, cursor <= target_cursor));
                                }
                            }
                            Ok(false) => break,
                            Err(failure) => {
                                error = Some(failure.to_string());
                                break;
                            }
                        }
                    }
                },
            );
            if reverted.is_none() {
                return;
            }
        }
        {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let document = &mut self.documents[index];
            document.dirty = !document.undo.is_clean_at(document.save_point);
            let panel = document.panel;
            let dirty = document.dirty;
            ui.set_panel_dirty(panel, dirty);
            if is_formula && let Some(formula_doc) = document.formula.as_mut() {
                crate::formula_doc::refresh_formula_doc(ui, formula_doc, &open.project);
            }
            if matches!(document.key, DocKey::Text(_)) {
                crate::help_doc::refresh_document(ui, document, &open.project);
            }
        }
        if is_gfx {
            let mut effects = Vec::new();
            for (command, applied) in gfx_steps {
                effects.extend(command_effects(&command, applied));
            }
            self.apply_gfx_effects(ui, &effects);
        }
        if let Some(error) = error {
            status::set_message(ui, self.status, format!("Revert failed: {error}"));
        }
        if let Some(changed) = changed {
            self.schedule_validation(ui, Some(changed), false);
        } else if matches!(key, DocKey::Text(_)) {
            self.schedule_validation(ui, None, false);
        }
    }

    fn handle_project(&mut self, ui: &mut Ui<Msg>, message: ProjectMsg) {
        match message {
            ProjectMsg::TypingRefreshPause => self.typing_refresh_pause(ui),
            ProjectMsg::LinkPromptTimer => self.link_prompt_timer(ui),
            ProjectMsg::LinkPromptResult(result) => self.link_prompt_result(ui, result),
            ProjectMsg::OpenDialogPath(path) => self.open_dialog_path = path,
            ProjectMsg::OpenDialogBrowse => self.show_browse_dialog(ui),
            ProjectMsg::OpenDialogRecent(index) => {
                self.select_recent_dialog_path(ui, index);
            }
            ProjectMsg::OpenDialogRecentActivate(index) => {
                let Some(path) = self.select_recent_dialog_path(ui, index) else {
                    return;
                };
                if let Some(form) = self.open_dialog_form.take() {
                    ui.close(form);
                }
                self.open_dialog = false;
                self.open_dialog_edit = None;
                self.open_dialog_ok = None;
                self.open_file_dialog = None;
                self.request_project_switch(ui, PendingSwitch::OpenProject(PathBuf::from(path)));
            }
            ProjectMsg::OpenDialogResult(result) => {
                self.open_dialog = false;
                self.open_dialog_form = None;
                self.open_dialog_edit = None;
                self.open_dialog_ok = None;
                self.open_file_dialog = None;
                if result == ModalResult::Ok {
                    let path = self.open_dialog_path.trim().to_owned();
                    if path.is_empty() {
                        status::set_message(ui, self.status, "No project folder entered");
                    } else {
                        let root = dialogs::project_root_from_path(PathBuf::from(path));
                        self.request_project_switch(ui, PendingSwitch::OpenProject(root));
                    }
                }
            }
            ProjectMsg::OpenFileDialogAction(action) => {
                if let Some(dialog) = self.open_file_dialog.as_mut() {
                    dialog.handle(action, ui);
                }
            }
            ProjectMsg::OpenFileDialogResult(result) => {
                self.open_file_dialog = None;
                if let bevel::FileDialogResult::Open { path, .. } = result {
                    status::set_message(ui, self.status, "File chosen");
                    let root = dialogs::project_root_from_path(PathBuf::from(path));
                    let text = root.to_string_lossy().into_owned();
                    self.open_dialog_path = text.clone();
                    if let Some(edit) = self.open_dialog_edit
                        && let Some(widget) = ui.get(edit)
                    {
                        widget.set_text(text);
                    }
                    // Choosing a manifest continues with OK, so Enter confirms instead of
                    // opening the picker again.
                    if let Some(ok) = self.open_dialog_ok
                        && ui.get(ok).is_some_and(|button| button.is_enabled())
                    {
                        ui.focus(ok);
                    }
                } else if matches!(result, bevel::FileDialogResult::Cancelled) {
                    status::set_message(ui, self.status, "File picker canceled");
                }
            }
            ProjectMsg::Loaded {
                token,
                path,
                result,
            } => {
                if self.pending_load != Some(token) {
                    return;
                }
                self.pending_load = None;
                self.load_task = None;
                match result {
                    Ok(open) => self.finish_open_project(ui, *open),
                    Err(error) => self.report_open_error(ui, &path, &error),
                }
            }
        }
    }

    fn handle_document(&mut self, ui: &mut Ui<Msg>, message: DocumentMsg) {
        match message {
            DocumentMsg::Open(key) => self.open_document(key, ui),
            DocumentMsg::Activate(key) => self.activate_document(ui, &key),
            DocumentMsg::CloseAll => self.close_all_documents(ui),
            DocumentMsg::ClosePromptResult(result) => self.finish_close_prompt(ui, result),
            DocumentMsg::CloseBulkPromptResult(result) => self.finish_close_bulk_prompt(ui, result),
            DocumentMsg::ProjectClosePromptResult(result)
            | DocumentMsg::ExitPromptResult(result) => self.finish_app_close_prompt(ui, result),
        }
    }

    fn handle_view(&mut self, ui: &mut Ui<Msg>, message: ViewMsg) {
        match message {
            ViewMsg::TogglePanel(kind) => {
                let (panel, id) = self.panel_handle(kind);
                let closed = ui[self.dock].is_panel_closed(id).unwrap_or(false);
                let in_front = !closed
                    && ui[self.dock].is_panel_hidden(id) != Some(true)
                    && ui[self.dock].is_panel_active(id) == Some(true);
                if in_front {
                    ui.close_panel(panel);
                } else {
                    ui.show_panel(panel);
                    ui.activate_panel(panel);
                }
                self.refresh_view_checks(ui);
                self.persist_layout(ui);
            }
            ViewMsg::ResetLayout => self.reset_layout(ui),
            ViewMsg::AppResize => self.handle_app_resize(ui),
            ViewMsg::WelcomeResize { width, height } => {
                if let Some(layout) = &self.welcome_layout {
                    let (width, height) = if width > 40 && height > 40 {
                        (width, height)
                    } else {
                        ui.widget_rect(layout.scroll)
                            .map(|rect| (rect.width, rect.height))
                            .filter(|(width, height)| *width > 40 && *height > 40)
                            .unwrap_or((width.max(900), height.max(600)))
                    };
                    welcome::layout_welcome(ui, layout, width, height);
                }
            }
            ViewMsg::MapZoomIn
            | ViewMsg::MapZoomOut
            | ViewMsg::MapZoomActual
            | ViewMsg::ToggleMapGrid
            | ViewMsg::ToggleMapSpecs
            | ViewMsg::ToggleMapMinimap
            | ViewMsg::ToggleMapWalkability
            | ViewMsg::ToggleMapAnimate
            | ViewMsg::ToggleMapOverlays
            | ViewMsg::ToggleMapArena
            | ViewMsg::MapTool(_)
            | ViewMsg::SetBrushShapePreset(_)
            | ViewMsg::OpenBrushShapeEditor => self.handle_map_view(ui, message),
            ViewMsg::ToggleClientView => {
                let visible = !self.settings.paint_client_view;
                self.set_client_view_visible(ui, visible);
            }
            ViewMsg::MapBack => {
                crate::map_edit::history::navigate_back(self, ui);
                self.refresh_commands(ui);
            }
            ViewMsg::MapForward => {
                crate::map_edit::history::navigate_forward(self, ui);
                self.refresh_commands(ui);
            }
        }
    }

    fn handle_map_view(&mut self, ui: &mut Ui<Msg>, action: ViewMsg) {
        let Some(active) = ui[self.dock].active_document_id().map(str::to_owned) else {
            status::set_message(ui, self.status, "No active map document");
            return;
        };
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.open && document.key.panel_id() == active)
        else {
            return;
        };
        let map_key = match &self.documents[index].key {
            DocKey::Map(key) => key.clone(),
            _ => {
                status::set_message(ui, self.status, "The active document is not a map");
                return;
            }
        };
        if matches!(action, ViewMsg::MapTool(_)) {
            self.finish_live_map_strokes(ui);
        }
        if matches!(action, ViewMsg::OpenBrushShapeEditor) {
            let Some(state) = self.documents[index].map.as_ref() else {
                return;
            };
            let shape = state.edit.shape.clone();
            let doc_key = self.documents[index].key.clone();
            self.brush_shape_dialog = Some(map_doc::open_brush_shape_editor(
                ui, self.form, &doc_key, &shape,
            ));
            return;
        }
        {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let Some(source) = self.bitmaps.as_ref() else {
                return;
            };
            let Some(map) = open.project.map_documents.get(&map_key) else {
                return;
            };
            let Some(document) = self.documents.get_mut(index) else {
                return;
            };
            let Some(state) = document.map.as_mut() else {
                return;
            };
            match action {
                ViewMsg::MapZoomIn => {
                    map_doc::zoom_in(ui, state, map, &open.project, source);
                }
                ViewMsg::MapZoomOut => {
                    map_doc::zoom_out(ui, state, map, &open.project, source);
                }
                ViewMsg::MapZoomActual => {
                    map_doc::zoom_actual(ui, state, map, &open.project, source);
                }
                ViewMsg::ToggleMapGrid => {
                    let visible = !state.show_iso_grid;
                    map_doc::set_iso_grid(ui, state, map, &open.project, source, visible);
                }
                ViewMsg::ToggleMapSpecs => {
                    let visible = !state.show_specs;
                    map_doc::set_specs(ui, state, map, &open.project, source, visible);
                }
                ViewMsg::ToggleMapMinimap => {
                    state.show_minimap = !state.show_minimap;
                }
                ViewMsg::ToggleMapAnimate => {
                    let animate = !state.animate;
                    map_doc::set_animate(ui, state, map, &open.project, source, animate);
                }
                ViewMsg::ToggleMapOverlays => {
                    let visible = !state.show_editor_overlays;
                    map_doc::set_editor_overlays(ui, state, map, &open.project, source, visible);
                }
                ViewMsg::ToggleMapArena => {
                    let visible = !state.show_arena;
                    map_doc::set_show_arena(ui, state, map, &open.project, source, visible);
                }
                ViewMsg::ToggleMapWalkability => {
                    let visible = !state.show_walkability;
                    map_doc::set_walkability(ui, state, map, &open.project, source, visible);
                }
                ViewMsg::MapTool(tool) => {
                    map_doc::set_tool(ui, state, map, &open.project, source, tool);
                }
                ViewMsg::SetBrushShapePreset(size) => {
                    map_doc::set_brush_shape_preset(state, size);
                    map_doc::refresh_edit_state(ui, state, map, &open.project, source, None, false);
                }
                ViewMsg::OpenBrushShapeEditor => {}
                _ => {}
            }
        }
        if matches!(
            action,
            ViewMsg::ToggleMapGrid
                | ViewMsg::ToggleMapSpecs
                | ViewMsg::ToggleMapMinimap
                | ViewMsg::ToggleMapWalkability
                | ViewMsg::ToggleMapAnimate
                | ViewMsg::ToggleMapOverlays
                | ViewMsg::ToggleMapArena
        ) && let Some(view) = self
            .documents
            .get(index)
            .and_then(|document| document.map.as_ref())
            .map(map_doc::view_state)
        {
            self.apply_map_view_change(ui, view);
        }
        self.refresh_commands(ui);
    }

    fn handle_help(&mut self, ui: &mut Ui<Msg>, message: HelpMsg) {
        match message {
            HelpMsg::About => crate::shell::about::show_about_dialog(ui, self.form),
            HelpMsg::Help => crate::shell::about::show_help_dialog(ui, self.form),
            HelpMsg::MessageBoxClosed => {
                self.lock_repair_prompt = None;
            }
            HelpMsg::OpenErrorClosed => {
                if let Some(form) = self.open_error_form.take() {
                    ui.close(form);
                }
            }
            HelpMsg::OpenExternalFile(path) => self.open_external_path(ui, &path, true),
            HelpMsg::OpenExternalFolder(path) => self.open_external_path(ui, &path, false),
        }
    }

    /// Opens a file or folder in the operating system's default application.
    /// Files that are not one of the project's own data types fall back to
    /// their folder, and nothing ever runs through a command shell. Under
    /// tests this only logs so no window is spawned on the build host.
    pub(crate) fn open_external_path(&mut self, ui: &mut Ui<Msg>, path: &str, file: bool) {
        if let Some(open) = self.open.as_ref() {
            let root = open.path.to_string_lossy().into_owned();
            let under_project = path == root
                || path.starts_with(&format!("{root}/"))
                || path.starts_with(&format!("{root}\\"))
                || !Path::new(path).is_absolute();
            if under_project {
                let full = if Path::new(path).is_absolute() {
                    path.to_owned()
                } else {
                    format!("{root}/{path}")
                };
                if eostudio_core::project::path_is_outside(&NativeFs, &root, &full) {
                    let message =
                        "Did not open it: it leads outside the project and was not read".to_owned();
                    self.log_output(ui, message.clone());
                    status::set_message(ui, self.status, message);
                    return;
                }
            }
        }
        let (actual, target) = if file {
            if crate::external_open::can_open_file(path) {
                (path.to_owned(), crate::external_open::OpenTarget::File)
            } else {
                let folder = Path::new(path)
                    .parent()
                    .map(|parent| parent.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_owned());
                (folder, crate::external_open::OpenTarget::Folder)
            }
        } else {
            (path.to_owned(), crate::external_open::OpenTarget::Folder)
        };
        let label = if target == crate::external_open::OpenTarget::File {
            "Open file"
        } else {
            "Open folder"
        };
        self.log_output(ui, format!("{label}: {actual}"));
        status::set_message(ui, self.status, format!("{label}: {actual}"));
        let (program, args) = crate::external_open::open_command(
            &actual,
            target,
            crate::external_open::OpenPlatform::current(),
        );
        #[cfg(not(test))]
        {
            let result = std::process::Command::new(&program).args(&args).spawn();
            if let Err(error) = result {
                self.log_output(ui, format!("Could not {label}: {error}"));
            }
        }
        #[cfg(test)]
        let _ = (program, args);
    }

    /// Tells the user that a conflicted `ids.lock.toml` was repaired.
    pub(crate) fn notify_lock_repaired(&mut self, ui: &mut Ui<Msg>) {
        if let Some(form) = self.lock_repair_prompt.take() {
            ui.close(form);
        }
        let form = ui.message_box(
            self.form,
            "The ID lock file had merge conflicts and was repaired automatically.\n\nReview the merged IDs, then save the project to keep them.",
            "ID Lock Repaired",
            MessageIcon::Information,
            MessageButtons::Ok,
            |_| Msg::Help(HelpMsg::MessageBoxClosed),
        );
        self.lock_repair_prompt = Some(form);
    }

    fn show_open_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.open_dialog {
            return;
        }
        let initial = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
            .or_else(|| self.settings.recent_projects.first().cloned())
            .unwrap_or_default();
        self.open_dialog_path = initial.clone();
        self.open_dialog = true;
        let dialog = dialogs::show_open_project_dialog(
            ui,
            self.form,
            &initial,
            &self.settings.recent_projects,
        );
        self.open_dialog_form = Some(dialog.form);
        self.open_dialog_edit = Some(dialog.edit);
        self.open_dialog_ok = Some(dialog.ok);
    }

    fn show_browse_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.open_file_dialog.is_some() {
            return;
        }
        let owner = self.open_dialog_form.unwrap_or(self.form);
        let initial = self.open_dialog_path.clone();
        let dialog = dialogs::show_browse_project_dialog(ui, owner, &initial);
        if dialog.is_native() {
            status::set_message(ui, self.status, dialogs::WAITING_FOR_PICKER);
        }
        self.open_file_dialog = Some(dialog);
    }

    fn select_recent_dialog_path(&mut self, ui: &mut Ui<Msg>, index: usize) -> Option<String> {
        let path = self.settings.recent_projects.get(index)?.clone();
        self.open_dialog_path = path.clone();
        if let Some(edit) = self.open_dialog_edit
            && let Some(widget) = ui.get(edit)
        {
            widget.set_text(path.clone());
        }
        Some(path)
    }

    pub(crate) fn show_welcome(&mut self, ui: &mut Ui<Msg>) {
        if self.open.is_some() || self.welcome_panel.is_some() {
            return;
        }
        self.sync_shell_tab_stops(ui);
        let layout = welcome::show_welcome(
            ui,
            self.dock,
            &self.settings,
            self.welcome_notice.as_deref(),
        );
        self.welcome_panel = Some(layout.panel);
        self.welcome_layout = Some(layout);
    }

    /// Shell controls outside the active document are only Tab stops once a project is
    /// open, so the Welcome page owns the keyboard on a blank workspace.
    fn sync_shell_tab_stops(&self, ui: &mut Ui<Msg>) {
        let has_project = self.open.is_some();
        let filter = self.tree.filter_edit();
        ui[filter].set_visible(has_project);
        ui[filter].set_enabled(has_project);
        ui[filter].set_tab_stop(has_project);
        ui[self.project_tree].set_tab_stop(has_project);
        for button in [
            self.problem_state.error_button,
            self.problem_state.warning_button,
            self.problem_state.info_button,
            self.problem_state.collapse_button,
        ] {
            ui[button].set_tab_stop(has_project);
        }
        ui[self.problem_state.list].set_tab_stop(has_project);
        if has_project {
            // The project tree's filter is the first focusable shell control.
            ui[self.project_tree].set_accessible_name("Project tree");
        }
    }

    /// Focuses the first control of a dock panel selected by F6 or a tab click.
    fn focus_panel_by_id(&mut self, ui: &mut Ui<Msg>, id: &str) {
        let panel = match id {
            dock::PROJECT_ID => Some(self.project_panel),
            dock::PROBLEMS_ID => Some(self.problems_panel),
            dock::OUTPUT_ID => Some(self.output_panel),
            dock::FIND_ID => Some(self.find_panel),
            dock::GIT_ID => Some(self.git_panel),
            crate::map_edit::palette::PALETTE_PANEL_ID => {
                self.palette_dock.as_ref().map(|dock| dock.panel)
            }
            crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID => {
                self.entity_list_dock.as_ref().map(|dock| dock.panel)
            }
            crate::map_edit::properties::PROPERTIES_PANEL_ID => {
                self.properties_dock.as_ref().map(|dock| dock.panel)
            }
            crate::map_edit::minimap::MINIMAP_PANEL_ID => {
                self.minimap_dock.as_ref().map(|dock| dock.panel)
            }
            _ => None,
        };
        if let Some(panel) = panel {
            let _ = ui.focus_first_in(panel);
        }
    }

    pub(crate) fn close_welcome(&mut self, ui: &mut Ui<Msg>) {
        self.welcome_layout = None;
        if let Some(panel) = self.welcome_panel.take() {
            ui.remove_panel(panel);
        }
    }

    /// Removes a recent project entry from the settings and the start page/File menu.
    fn remove_recent_project(&mut self, ui: &mut Ui<Msg>, path: &Path) {
        let key = path.to_string_lossy().into_owned();
        if !self.settings.remove_recent(&key) {
            return;
        }
        self.save_settings(ui);
        self.refresh_recent_menu(ui);
        if self.open.is_none() && self.welcome_panel.is_some() {
            self.close_welcome(ui);
            self.show_welcome(ui);
        }
        let shown = crate::display::display_path(&key);
        status::set_message(
            ui,
            self.status,
            format!("Removed {shown} from recent projects"),
        );
    }

    /// Shows the open-project Start page when the setting allows it and no
    /// document is open, or when View > Start Page explicitly opened it.
    fn sync_empty_workspace(&mut self, ui: &mut Ui<Msg>) {
        let has_project = self.open.is_some();
        let want_auto =
            has_project && self.documents.is_empty() && self.start_allowed && !self.start_explicit;
        let want_explicit = has_project && self.start_explicit;
        if want_auto || want_explicit {
            if self.start_page.is_none() {
                self.create_start_page(ui);
            }
        } else if self.start_page.is_some() {
            self.remove_start_page(ui);
        }
    }

    /// Creates the open-project Start page document and refreshes it.
    fn create_start_page(&mut self, ui: &mut Ui<Msg>) {
        if self.open.is_none() || self.start_page.is_some() {
            return;
        }
        let page = start::create(ui, self.dock, "Start Page", welcome::EMPTY_WORKSPACE_ID);
        let panel = page.panel;
        self.start_page = Some(page);
        self.empty_panel = Some(panel);
        self.start_state.layout_width = 0;
        self.start_state.layout_height = 0;
        ui.activate_panel(panel);
        self.refresh_start_now(ui);
        self.start_state.was_active = true;
    }

    /// Removes the open-project Start page document and stops its timer.
    fn remove_start_page(&mut self, ui: &mut Ui<Msg>) {
        self.stop_start_timer(ui);
        self.start_state.was_active = false;
        if let Some(page) = self.start_page.take() {
            ui.remove_panel(page.panel);
        }
        self.empty_panel = None;
    }

    /// Rebuilds the Start page snapshot and applies it to its widgets.
    fn refresh_start_now(&mut self, ui: &mut Ui<Msg>) {
        let Some(page) = self.start_page.clone() else {
            return;
        };
        self.stop_start_timer(ui);
        let model = start::build_model(self);
        let mut geom = std::mem::take(&mut self.start_state.geometry);
        let width = if self.start_state.layout_width > 40 {
            self.start_state.layout_width
        } else {
            geom.width
        };
        let height = if self.start_state.layout_height > 40 {
            self.start_state.layout_height
        } else {
            geom.height
        };
        start::layout_and_apply(ui, &page, &model, &mut geom, width, height);
        self.start_state.geometry = geom;
        self.start_state.model = model;
        self.start_state.fingerprint = start::fingerprint(self);
        self.start_state.last_refresh = Some(Instant::now());
        #[cfg(test)]
        {
            self.start_refresh_count += 1;
        }
    }

    fn relayout_start(&mut self, ui: &mut Ui<Msg>, width: i32, height: i32) {
        let Some(page) = self.start_page.clone() else {
            return;
        };
        self.start_state.layout_width = width;
        self.start_state.layout_height = height;
        let model = self.start_state.model.clone();
        let mut geom = std::mem::take(&mut self.start_state.geometry);
        let page_model = if model.build_targets.is_empty() && model.quick_actions.is_empty() {
            start::build_model(self)
        } else {
            model
        };
        start::layout_and_apply(ui, &page, &page_model, &mut geom, width, height);
        self.start_state.geometry = geom;
    }

    /// Schedules one single-shot check of the Start page data after `wait`.
    fn schedule_start_timer(&mut self, ui: &mut Ui<Msg>, wait: Duration) {
        if self.start_state.timer.is_none() {
            self.start_state.timer = Some(ui.set_timer(
                wait.max(Duration::from_millis(10)),
                Msg::Start(crate::msg::StartMsg::Tick),
            ));
        }
    }

    fn stop_start_timer(&mut self, ui: &mut Ui<Msg>) {
        if let Some(timer) = self.start_state.timer.take() {
            ui.kill_timer(timer);
        }
    }

    /// Shows the Start page (or Welcome without a project).
    pub(crate) fn show_start_page(&mut self, ui: &mut Ui<Msg>, explicit: bool) {
        if self.open.is_none() {
            if let Some(panel) = self.welcome_panel {
                ui.activate_panel(panel);
            } else {
                self.show_welcome(ui);
            }
            return;
        }
        if explicit {
            self.start_explicit = true;
        }
        if self.start_page.is_none() {
            self.create_start_page(ui);
        } else {
            if let Some(page) = self.start_page.clone() {
                ui.activate_panel(page.panel);
                self.refresh_start_now(ui);
                self.start_state.was_active = true;
                start::focus_first(ui, &page);
            }
        }
        self.refresh_commands(ui);
        self.refresh_view_checks(ui);
    }

    /// Keeps the Start page timer running only while the page is visible, and
    /// refreshes once when it becomes the active document again.
    fn sync_start_visibility(&mut self, ui: &mut Ui<Msg>) {
        let active = self.start_page.is_some()
            && ui[self.dock].active_document_id() == Some(welcome::EMPTY_WORKSPACE_ID);
        if active {
            if !self.start_state.was_active {
                self.refresh_start_now(ui);
            }
            self.start_state.was_active = true;
        } else {
            self.stop_start_timer(ui);
            self.start_state.was_active = false;
        }
    }

    /// Looks for changed Start page data once per handled message; if it changed
    /// less than 250 ms after the last refresh, schedules one single-shot timer
    /// for the rest of the interval instead of polling.
    fn check_start_data_changes(&mut self, ui: &mut Ui<Msg>) {
        if self.start_page.is_none()
            || ui[self.dock].active_document_id() != Some(welcome::EMPTY_WORKSPACE_ID)
        {
            self.stop_start_timer(ui);
            self.git.refresh_now = false;
            return;
        }
        let force = std::mem::take(&mut self.git.refresh_now);
        let fingerprint = start::fingerprint(self);
        if fingerprint == self.start_state.fingerprint {
            return;
        }
        let elapsed = self
            .start_state
            .last_refresh
            .map_or(start::START_TICK, |last| last.elapsed());
        if force || elapsed >= start::START_TICK {
            self.refresh_start_now(ui);
        } else if self.start_state.timer.is_none() {
            self.schedule_start_timer(ui, start::START_TICK - elapsed);
        }
    }

    /// Remembers the active document per project in the local settings.
    fn track_recent_document(&mut self, ui: &mut Ui<Msg>) {
        if self.suppress_recent_record {
            return;
        }
        let Some(active) = self.active_document_key(ui) else {
            self.last_recent_document = None;
            return;
        };
        if !start::is_recordable_document(&active) {
            self.last_recent_document = None;
            return;
        }
        let encoded = encode_document_key(&active);
        if self.last_recent_document.as_deref() == Some(encoded.as_str()) {
            return;
        }
        self.last_recent_document = Some(encoded.clone());
        let Some(project_key) = self.current_project_key.clone().or_else(|| {
            self.open
                .as_ref()
                .map(|open| Settings::project_key(&open.path))
        }) else {
            return;
        };
        let available = self
            .open
            .as_ref()
            .is_some_and(|open| document_key_available(&open.project, &active));
        if available {
            // Kept in memory; the full settings are written later with the
            // workspace/layout or when the project closes or the app exits.
            let _ = self.settings.add_recent_document(&project_key, &encoded);
        }
    }

    fn handle_start(&mut self, ui: &mut Ui<Msg>, message: crate::msg::StartMsg) {
        use crate::msg::StartMsg;
        match message {
            StartMsg::Resize { width, height } => self.relayout_start(ui, width, height),
            StartMsg::Tick => {
                self.stop_start_timer(ui);
                if self.start_page.is_none()
                    || ui[self.dock].active_document_id() != Some(welcome::EMPTY_WORKSPACE_ID)
                {
                    self.start_state.was_active = false;
                    return;
                }
                let fingerprint = start::fingerprint(self);
                if fingerprint != self.start_state.fingerprint {
                    self.refresh_start_now(ui);
                }
            }
            StartMsg::OpenRecentDocument(row) => {
                if let Some(entry) = self.start_state.model.recent_docs.get(row).cloned() {
                    self.open_document(entry.key, ui);
                }
            }
            StartMsg::OpenProblem(row) => {
                if let Some(problem) = self.start_state.model.problems.get(row).cloned() {
                    self.activate_problem(ui, &problem);
                }
            }
            StartMsg::ShowProblemsSeverity(index) => {
                let severity = match index {
                    0 => eostudio_core::validate::Severity::Error,
                    1 => eostudio_core::validate::Severity::Warning,
                    _ => eostudio_core::validate::Severity::Info,
                };
                self.problem_state.show_error =
                    severity == eostudio_core::validate::Severity::Error;
                self.problem_state.show_warning =
                    severity == eostudio_core::validate::Severity::Warning;
                self.problem_state.show_info = severity == eostudio_core::validate::Severity::Info;
                self.problem_state.rule_filter = None;
                self.refresh_problems_view(ui);
                self.open_problems_panel(ui);
            }
            StartMsg::OpenGitPanel => {
                ui.show_panel(self.git_panel);
                ui.activate_panel(self.git_panel);
                self.refresh_view_checks(ui);
                self.persist_layout(ui);
            }
            StartMsg::QuickCreate(index) => {
                let Some(action) = self.start_state.model.quick_actions.get(index).cloned() else {
                    return;
                };
                let node_key = match action {
                    start::QuickAction::Table(table) => format!("table:{table}"),
                    start::QuickAction::Map => "table:maps".to_owned(),
                    start::QuickAction::Quest => "table:quests".to_owned(),
                };
                self.handle_tree_message(
                    ui,
                    crate::msg::TreeMsg::ContextAction {
                        action: crate::msg::TreeAction::New,
                        node_key,
                    },
                );
            }
            StartMsg::BuildTargetRow(row) => {
                if let Some(target) = self.start_state.model.build_targets.get(row).cloned() {
                    self.start_build_target(ui, &target.name);
                }
            }
            #[cfg(test)]
            StartMsg::PinRefreshForTest => {
                self.start_state.last_refresh =
                    Some(std::time::Instant::now() + Duration::from_secs(3600));
            }
            StartMsg::BuildSelected => {
                let row = self
                    .start_page
                    .as_ref()
                    .and_then(|page| ui[page.build_list].selection())
                    .unwrap_or(0);
                if let Some(target) = self.start_state.model.build_targets.get(row).cloned() {
                    self.start_build_target(ui, &target.name);
                }
            }
        }
    }

    fn open_problems_panel(&mut self, ui: &mut Ui<Msg>) {
        ui.show_panel(self.problems_panel);
        ui.activate_panel(self.problems_panel);
        self.restore_problems_height(ui);
        self.refresh_view_checks(ui);
        self.persist_layout(ui);
    }

    fn close_active_document(&mut self, ui: &mut Ui<Msg>) {
        let Some(key) = self.active_document_key(ui) else {
            status::set_message(ui, self.status, "No active document to close");
            return;
        };
        let id = key.panel_id();
        self.request_close_panel(ui, &id);
    }

    /// Menu Next/Previous Document: walks the open documents in most-recently-used
    /// order using the same document cycle as Ctrl+Tab in the dock.
    fn cycle_document(&mut self, ui: &mut Ui<Msg>, forward: bool) {
        let Some(id) = ui[self.dock].cycle_document_id(forward) else {
            return;
        };
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.open && document.key.panel_id() == id)
        else {
            return;
        };
        self.finish_live_map_strokes(ui);
        let key = self.documents[index].key.clone();
        let panel = self.documents[index].panel;
        if let DocKey::Map(map_key) = &key {
            self.last_map_key = Some(map_key.clone());
        }
        self.quest_focused
            .store(self.documents[index].quest.is_some(), Ordering::Relaxed);
        if !ui.contains_focus(panel) {
            self.focus_document(ui, &key);
        }
        self.refresh_commands(ui);
        self.persist_layout(ui);
    }

    fn active_document_index(&self, ui: &Ui<Msg>) -> Option<usize> {
        let id = ui[self.dock].active_document_id()?.to_owned();
        self.documents
            .iter()
            .position(|document| document.open && document.key.panel_id() == id)
    }

    /// Window > Split Editor: opens a second side-by-side document group with the active
    /// document in the right-hand group.
    fn split_editor(&mut self, ui: &mut Ui<Msg>) {
        let count = self
            .documents
            .iter()
            .filter(|document| document.open)
            .count();
        if ui[self.dock].is_document_area_split() {
            status::set_message(ui, self.status, "The editor is already split");
            return;
        }
        if count < 2 {
            status::set_message(ui, self.status, "Open another document to split the editor");
            return;
        }
        if !ui.split_document_area(self.dock) {
            status::set_message(ui, self.status, "Could not split the editor");
            return;
        }
        if let Some(key) = self.active_document_key(ui) {
            self.focus_document(ui, &key);
        }
        self.persist_layout(ui);
        self.refresh_window_menu(ui);
        self.refresh_commands(ui);
        status::set_message(ui, self.status, "Split editor");
    }

    /// Window > Close Split: merges the right-hand document group back into the left.
    fn unsplit_editor(&mut self, ui: &mut Ui<Msg>) {
        if !ui.unsplit_document_area(self.dock) {
            status::set_message(ui, self.status, "The editor is not split");
            return;
        }
        if let Some(key) = self.active_document_key(ui) {
            self.focus_document(ui, &key);
        }
        self.persist_layout(ui);
        self.refresh_window_menu(ui);
        self.refresh_commands(ui);
        status::set_message(ui, self.status, "Closed split");
    }

    /// Window > Move Tab to Other Group: moves the active document tab into the other
    /// side-by-side group (creating a split when there is none yet).
    fn move_active_tab_to_other_group(&mut self, ui: &mut Ui<Msg>) {
        let Some(index) = self.active_document_index(ui) else {
            status::set_message(ui, self.status, "No active document to move");
            return;
        };
        let key = self.documents[index].key.clone();
        let panel = self.documents[index].panel;
        let title = document_title(self.open.as_ref().map(|open| open.project.as_ref()), &key);
        if !ui.move_document_to_other_group(panel) {
            status::set_message(
                ui,
                self.status,
                "Open at least two documents to move a tab to the other group",
            );
            return;
        }
        self.last_map_key = match &key {
            DocKey::Map(map_key) => Some(map_key.clone()),
            _ => self.last_map_key.take(),
        };
        self.focus_document(ui, &key);
        self.persist_layout(ui);
        self.refresh_window_menu(ui);
        self.refresh_commands(ui);
        status::set_message(ui, self.status, format!("Moved {title} to the other group"));
    }

    /// Pins or unpins the document `key` (Window > Pin/Unpin Tab, the tab menu and the
    /// pin glyph on a pinned tab). Pinning a preview tab promotes it to a persistent,
    /// pinned tab, and the pinned state is saved with the project's open tabs.
    fn set_tab_pinned(&mut self, ui: &mut Ui<Msg>, key: &DocKey, pinned: bool) {
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.open && &document.key == key)
        else {
            status::set_message(
                ui,
                self.status,
                if pinned {
                    "No active document to pin"
                } else {
                    "No active document to unpin"
                },
            );
            return;
        };
        let title = document_title(self.open.as_ref().map(|open| open.project.as_ref()), key);
        if self.documents[index].pinned == pinned {
            status::set_message(
                ui,
                self.status,
                if pinned {
                    format!("{title} is already pinned")
                } else {
                    format!("{title} is not pinned")
                },
            );
            return;
        }
        let panel = self.documents[index].panel;
        self.documents[index].pinned = pinned;
        if pinned && self.documents[index].preview {
            self.documents[index].preview = false;
            ui.set_panel_preview(panel, false);
        }
        ui.set_panel_tab_pinned(panel, pinned);
        self.capture_workspace(ui);
        self.persist_layout(ui);
        self.refresh_window_menu(ui);
        self.refresh_commands(ui);
        status::set_message(
            ui,
            self.status,
            if pinned {
                format!("Pinned {title}")
            } else {
                format!("Unpinned {title}")
            },
        );
    }

    /// Opens or creates another project, asking Save / Don't Save / Cancel first when the
    /// current project has unsaved edits (matching Close Project and Exit).
    pub(crate) fn request_project_switch(&mut self, ui: &mut Ui<Msg>, target: PendingSwitch) {
        self.cancel_remaining_after_save_actions();
        self.request_project_switch_excluding(ui, target, &BTreeSet::new());
    }

    fn request_project_switch_excluding(
        &mut self,
        ui: &mut Ui<Msg>,
        target: PendingSwitch,
        excluded: &BTreeSet<String>,
    ) {
        self.finish_live_map_strokes(ui);
        let _ = self.commit_focused_edit(ui);
        if self.open.is_none() || !self.has_unsaved_changes_excluding(excluded) {
            self.complete_project_switch(ui, target);
            return;
        }
        let heading = match target {
            PendingSwitch::OpenProject(_) => "Save changes before opening another project?",
            PendingSwitch::NewProject { .. } => "Save changes before creating a new project?",
        };
        let items = self.unsaved_items_excluding(excluded);
        self.pending_switch = Some(target);
        self.pending_after_save_excluded = excluded.iter().cloned().collect();
        dialogs::unsaved::show_unsaved_dialog(
            ui,
            self.form,
            heading,
            &items,
            dialogs::unsaved::UnsavedAction::Switch,
        );
    }

    fn finish_switch_prompt(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(target) = self.pending_switch.take() else {
            return;
        };
        let excluded = std::mem::take(&mut self.pending_after_save_excluded);
        match result {
            ModalResult::Yes => {
                let after = PendingAfterSave::Switch(target);
                if excluded.is_empty() {
                    self.save_project_for(ui, after);
                } else {
                    self.save_project_excluding_after(ui, &excluded, after);
                }
            }
            ModalResult::No => self.complete_project_switch(ui, target),
            _ => self.cancel_remaining_after_save_actions(),
        }
    }

    fn request_import_after_save(
        &mut self,
        ui: &mut Ui<Msg>,
        request: Box<crate::shell::build::ImportRequest>,
        excluded: &BTreeSet<String>,
    ) {
        if !self.has_unsaved_changes_excluding(excluded) {
            self.launch_import_request(ui, *request);
            return;
        }
        let items = self.unsaved_items_excluding(excluded);
        self.pending_import = Some(request);
        self.pending_after_save_excluded = excluded.iter().cloned().collect();
        dialogs::unsaved::show_unsaved_dialog(
            ui,
            self.form,
            "Save changes before importing into this project?",
            &items,
            dialogs::unsaved::UnsavedAction::Import,
        );
    }

    pub(crate) fn finish_import_prompt(&mut self, ui: &mut Ui<Msg>, result: ModalResult) {
        let Some(request) = self.pending_import.take() else {
            return;
        };
        let excluded = std::mem::take(&mut self.pending_after_save_excluded);
        match result {
            ModalResult::Yes => {
                let after = PendingAfterSave::Import(request);
                if excluded.is_empty() {
                    self.save_project_for(ui, after);
                } else {
                    self.save_project_excluding_after(ui, &excluded, after);
                }
            }
            ModalResult::No => self.launch_import_request(ui, *request),
            _ => self.cancel_remaining_after_save_actions(),
        }
    }

    fn complete_project_switch(&mut self, ui: &mut Ui<Msg>, target: PendingSwitch) {
        match target {
            PendingSwitch::OpenProject(path) => self.open_project(ui, path),
            PendingSwitch::NewProject {
                folder,
                name,
                preset,
                git_init,
            } => self.create_and_open_new_project(ui, &folder, &name, &preset, git_init),
        }
    }

    pub(crate) fn open_project(&mut self, ui: &mut Ui<Msg>, path: PathBuf) {
        self.open_generation = self.open_generation.wrapping_add(1);
        self.clear_link_prompt(ui);
        self.build_state.project_changed();
        crate::shell::status::clear_build_links(ui, self.status);
        let path = if path.is_absolute() {
            path
        } else if let Ok(cwd) = std::env::current_dir() {
            cwd.join(path)
        } else {
            path
        };
        if let Some(task) = self.load_task.take() {
            task.abort();
        }
        let token = self.next_load_token;
        self.next_load_token += 1;
        self.pending_load = Some(token);
        status::set_message(ui, self.status, format!("Opening {}…", path.display()));
        self.log_output(ui, format!("Opening project: {}", path.display()));

        let loaded_path = path.clone();
        let task = ui.spawn(async move {
            let start = std::time::Instant::now();
            let root = loaded_path.to_string_lossy().into_owned();
            let result = match Project::load(&NativeFs, &root) {
                Ok(project) => {
                    let refs = RefIndex::build(&project);
                    let validate_start = std::time::Instant::now();
                    let check_source = AppBitmapSource::with_content_tracker(
                        Arc::new(NativeFs),
                        root.clone(),
                        project.seen_content_tracker(),
                    );
                    let problems = validate_with_source(&project, &refs, Some(&check_source));
                    let validate_ms = validate_start
                        .elapsed()
                        .as_millis()
                        .min(u128::from(u64::MAX)) as u64;
                    let linkable = eostudio_core::link::linkable_summary(&project);
                    let elapsed = start.elapsed().as_millis();
                    let load_ms = elapsed.min(u128::from(u64::MAX)) as u64;
                    Ok(Box::new(OpenProject {
                        path: loaded_path.clone(),
                        project: Arc::new(project),
                        refs: Arc::new(refs),
                        problems,
                        linkable,
                        load_ms,
                        validate_ms,
                    }))
                }
                Err(error) => {
                    let (file, line, reason) = error.open_error_details();
                    let file = if file.is_empty() {
                        format!("{root}/{}", eostudio_core::project::MANIFEST_FILE)
                    } else if Path::new(&file).is_absolute() {
                        file
                    } else {
                        format!("{root}/{file}")
                    };
                    Err(crate::msg::OpenErrorInfo {
                        file,
                        line,
                        reason,
                        message: error.to_string(),
                    })
                }
            };
            Msg::Project(ProjectMsg::Loaded {
                token,
                path: loaded_path,
                result,
            })
        });
        self.load_task = Some(task);
    }

    pub(crate) fn finish_open_project(&mut self, ui: &mut Ui<Msg>, open: OpenProject) {
        self.open_generation = self.open_generation.wrapping_add(1);
        self.clear_link_prompt(ui);
        self.build_state.project_changed();
        crate::shell::status::clear_build_links(ui, self.status);
        crate::shell::badges::update_output(self, ui);
        self.pending_after_save = None;
        if let Some(form) = self.open_error_form.take() {
            ui.close(form);
        }
        crate::recovery::end_session(self, ui);
        if let Some(dialog) = self.changed_on_disk_dialog.take() {
            ui.close(dialog.form);
        }
        self.capture_workspace(ui);
        self.close_welcome(ui);
        self.remove_start_page(ui);
        self.start_explicit = false;
        self.start_allowed = self.settings.show_start_page_on_open;
        self.suppress_recent_record = true;
        self.last_recent_document = None;
        self.watch.detach();
        self.discard_documents(ui);
        self.project_undo = UndoStack::new();
        self.closed_tabs.clear();
        self.pending_bulk_close = None;
        let name = open.project.manifest.name.clone();
        let problems = open.problems.clone();
        let linkable = open.linkable.clone();
        let load_ms = open.load_ms;
        let validate_ms = open.validate_ms;
        let path = open.path.to_string_lossy().into_owned();
        let project_key = Settings::project_key(&open.path);
        let workspace = self.settings.workspace_for(&project_key);
        let music_result = properties::MusicNames::load(&open.path);
        self.retire_map_docks(ui);
        self.close_bulk_edit_dialog(ui);
        self.music_names = match music_result {
            Ok(names) => names,
            Err(error) => {
                self.log_output(ui, error);
                properties::MusicNames::default()
            }
        };
        self.last_map_key = None;
        self.map_edit_shared = crate::map_edit::SharedEditState::default();
        self.map_edit_active_map = None;
        self.nav_history.clear();
        self.navigating_history = false;
        self.gfx_usage_cache = MapUsageCache::new();
        self.restore_map_bottom_docks(ui);
        self.map_workspace_sizes = None;
        self.map_sizes_active = false;
        self.map_workspace_active = false;
        self.save_panel_columns(ui);
        self.pending_new_row = None;
        self.grid_paste_dialog = None;
        self.grid_clipboard = None;
        self.open = Some(open);
        self.git.begin_project_open();
        self.sync_shell_tab_stops(ui);
        self.current_project_key = Some(project_key.clone());
        self.settings.mark_recent_documents_changed();
        self.remembered_tabs = self.settings.tabs_for(&project_key);
        self.activate_palette_tab = false;
        self.restore_project_layout(ui, &project_key);
        self.problem_state.custom_widths = false;
        self.find.custom_widths = false;
        self.git.custom_columns = false;
        if let Some(columns) = self.settings.project_columns.get(&project_key).cloned() {
            if let Some(widths) = columns.get("problems") {
                let list = self.problem_state.list;
                for (index, width) in widths.iter().enumerate() {
                    ui[list].set_column_width(index, *width);
                }
                self.problem_state.custom_widths = true;
            }
            if let Some(widths) = columns.get("find") {
                let list = self.find.widgets.list;
                for (index, width) in widths.iter().enumerate() {
                    ui[list].set_column_width(index, *width);
                }
                self.find.custom_widths = true;
            }
            if let Some(widths) = columns.get("git") {
                let list = self.git.widgets.list;
                for (index, width) in widths.iter().enumerate() {
                    ui[list].set_column_width(index, *width);
                }
                self.git.custom_columns = true;
            }
        }
        let bitmaps = AppBitmapSource::with_content_tracker(
            Arc::new(NativeFs),
            path.clone(),
            self.open
                .as_ref()
                .expect("project open")
                .project
                .seen_content_tracker(),
        );
        if let Some(schema) = self
            .open
            .as_ref()
            .and_then(|open| open.project.map_schema())
            .cloned()
        {
            bitmaps.set_map_schema(schema);
        }
        bitmaps.set_project_outfit(self.settings.outfit_for(&project_key));
        if let Some(open) = self.open.as_ref() {
            bitmaps.set_client_tables(&open.project.client_tables);
            self.bitmaps_tables_generation = open.project.client_tables_generation();
        }
        self.bitmaps = Some(bitmaps);
        self.watch.attach(ui, Path::new(&path));
        // The notes are taken after the new project is installed, and via the
        // shared edit helper so the tooltip context is reattached to the new
        // allocation before `tree_project_loaded` installs it for the tree.
        let notes = self
            .edit_project(|project, _| std::mem::take(&mut project.load_notes))
            .unwrap_or_default();
        let stale_layer_messages: Vec<String> = self
            .open
            .as_ref()
            .map(|open| {
                let mut seen = BTreeSet::new();
                open.project
                    .stale_gfx_layers
                    .iter()
                    .filter_map(|stale| {
                        let group = (stale.key.file.clone(), stale.key.entry_id);
                        seen.insert(group.clone()).then(|| {
                            crate::display::gfx_layers_stale_message(
                                Some(&open.project),
                                &group.0,
                                group.1,
                            )
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.ref_project_loaded(ui);

        self.tree_project_loaded(ui);
        self.tree
            .restore_expanded(ui, &mut self.project_tree, &workspace.tree_expanded);
        self.search_project_loaded(ui);
        self.find_project_loaded(ui);
        status::set_project(ui, self.status, name);
        self.load_problems(ui, problems, validate_ms, linkable.total);
        self.restore_workspace_documents(ui, &workspace);
        self.refresh_window_menu(ui);
        self.suppress_recent_record = false;
        self.last_recent_document = self
            .active_document_key(ui)
            .map(|key| encode_document_key(&key));
        let loaded = format!("Loaded project in {load_ms} ms");
        status::set_message(ui, self.status, loaded.clone());
        self.log_output(ui, loaded);
        let mut repaired_lock = false;
        for note in notes {
            if note.contains("Repaired conflicted ids.lock.toml") {
                repaired_lock = true;
            }
            self.log_output(ui, note);
        }
        for message in stale_layer_messages {
            self.log_output(ui, message);
        }

        self.settings.auto_open_in_progress = false;
        self.welcome_notice = None;
        self.settings.add_recent(&path);
        self.save_settings(ui);
        self.refresh_recent_menu(ui);
        git_panel::project_opened(self, ui, Path::new(&path));
        self.refresh_commands(ui);
        self.refresh_window_menu(ui);
        self.refresh_view_checks(ui);
        self.sync_caption(ui);
        if let Some(content) = self.pending_loss_after_open.take() {
            crate::loss_doc::open_loss_report(self, ui, content);
        }
        if repaired_lock {
            self.notify_lock_repaired(ui);
        }
        crate::recovery::project_opened(self, ui, Path::new(&path));
        self.offer_link_prompt(ui, linkable, self.open_generation);
    }

    fn report_open_error(
        &mut self,
        ui: &mut Ui<Msg>,
        path: &Path,
        error: &crate::msg::OpenErrorInfo,
    ) {
        self.clear_link_prompt(ui);
        if self.settings.auto_open_in_progress {
            self.settings.auto_open_in_progress = false;
            self.save_settings(ui);
        }
        self.welcome_notice = None;
        self.show_welcome(ui);
        status::set_message(ui, self.status, "Failed to open project");
        self.log_output(
            ui,
            format!("Failed to open {}: {}", path.display(), error.message),
        );
        if let Some(form) = self.open_error_form.take() {
            ui.close(form);
        }
        let form = dialogs::open_error::show_open_error_dialog(ui, self.form, error);
        self.open_error_form = Some(form);
    }

    /// The first step of every save: ends a map stroke still being drawn, applies
    /// the value still being typed, stops on invalid input (no root is returned),
    /// then lists the files that are newer on disk, so both are part of that check.
    fn open_save_conflicts(&mut self, ui: &mut Ui<Msg>) -> (Option<String>, Vec<String>) {
        self.finish_live_map_strokes(ui);
        let committed = self.commit_focused_edit(ui);
        crate::editor::grid_ops::finish_pending_row(self, ui);
        if self.block_save_if_invalid(ui) || !committed {
            return (None, Vec::new());
        }
        let Some(root) = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
        else {
            return (None, Vec::new());
        };
        let conflicts = self
            .open
            .as_ref()
            .map(|open| open.project.save_conflicts(&NativeFs, &root))
            .unwrap_or_default();
        (Some(root), conflicts)
    }

    pub(crate) fn save_project(&mut self, ui: &mut Ui<Msg>) -> bool {
        let excluded = self.pending_after_save_excluded.clone();
        let (Some(_root), mut conflicts) = self.open_save_conflicts(ui) else {
            return false;
        };
        conflicts.retain(|path| !excluded.contains(path));
        if !conflicts.is_empty() {
            crate::watch::show_save_conflicts(self, ui, &conflicts);
            return false;
        }
        let action = self.pending_after_save.take();
        self.pending_after_save_excluded.clear();
        let started = self.request_save(ui, &excluded, action);
        if !started {
            self.pending_after_save = None;
            self.pending_after_save_excluded.clear();
        }
        started
    }

    /// Saves then performs `action`, or keeps it pending behind the Changed on
    /// Disk dialog when the save must ask first.
    pub(crate) fn save_project_for(&mut self, ui: &mut Ui<Msg>, action: PendingAfterSave) -> bool {
        let (Some(_root), conflicts) = self.open_save_conflicts(ui) else {
            return false;
        };
        if !conflicts.is_empty() {
            self.pending_after_save = Some(action);
            self.pending_after_save_excluded.clear();
            crate::watch::show_save_conflicts(self, ui, &conflicts);
            return false;
        }
        self.pending_after_save = None;
        self.pending_after_save_excluded.clear();
        self.request_save(ui, &[], Some(action))
    }

    pub(crate) fn cancel_after_save(&mut self) {
        self.pending_after_save = None;
        self.pending_after_save_excluded.clear();
        self.cancel_remaining_after_save_actions();
    }

    pub(crate) fn cancel_remaining_after_save_actions(&mut self) {
        self.pending_after_save_remaining.clear();
        self.pending_after_save_remaining_excluded.clear();
    }

    fn after_save_action_waiting(&self) -> bool {
        self.pending_app_close.is_some()
            || self.pending_switch.is_some()
            || self.pending_import.is_some()
            || self.pending_close.is_some()
            || self.pending_bulk_close.is_some()
            || self.pending_after_save.is_some()
            || self.changed_on_disk_dialog.is_some()
            || self.pending_load.is_some()
            || self.save_state.active.is_some()
            || self.git.confirm_dialog.is_some()
    }

    fn start_after_save_actions(
        &mut self,
        _ui: &mut Ui<Msg>,
        actions: Vec<PendingAfterSave>,
        excluded: &BTreeSet<String>,
    ) {
        self.pending_after_save_remaining = actions;
        self.pending_after_save_remaining_excluded = excluded.clone();
    }

    /// Runs waiting post-save actions one at a time, stopping when one opens a
    /// question or starts async work so questions never stack.
    pub(crate) fn run_pending_after_save_actions(&mut self, ui: &mut Ui<Msg>) {
        loop {
            if self.after_save_action_waiting() {
                return;
            }
            if self.pending_after_save_remaining.is_empty() {
                self.pending_after_save_remaining_excluded.clear();
                return;
            }
            let action = self.pending_after_save_remaining.remove(0);
            let excluded = self.pending_after_save_remaining_excluded.clone();
            self.continue_after_save(ui, action, &excluded);
        }
    }

    fn run_after_save(&mut self, ui: &mut Ui<Msg>, action: PendingAfterSave) {
        match action {
            PendingAfterSave::CloseDocument(key) => self.close_document_now(ui, &key),
            PendingAfterSave::CloseDocuments(keys) => self.close_documents_now(ui, &keys),
            PendingAfterSave::CloseProject { discard } => self.close_project_now(ui, discard),
            PendingAfterSave::Exit { discard } => self.exit_now(ui, discard),
            PendingAfterSave::Switch(target) => self.complete_project_switch(ui, target),
            PendingAfterSave::Import(request) => self.launch_import_request(ui, *request),
            PendingAfterSave::GitCommit { paths } => {
                crate::shell::git_panel::commit_after_save(self, ui, &paths)
            }
            PendingAfterSave::GitAction { kind } => {
                crate::shell::git_panel::run_git_action_after_save(self, ui, &kind)
            }
            PendingAfterSave::GitRequest {
                kind,
                extra_protected,
            } => crate::shell::git_panel::request_reloading_action(self, ui, kind, extra_protected),
        }
    }

    /// After a save, re-check for edits made while it was running: closing,
    /// switching and importing ask again instead of discarding them.
    fn continue_after_save(
        &mut self,
        ui: &mut Ui<Msg>,
        action: PendingAfterSave,
        excluded: &BTreeSet<String>,
    ) {
        match action {
            PendingAfterSave::Exit { discard: false } => self.request_exit_excluding(ui, excluded),
            PendingAfterSave::CloseProject { discard: false } => {
                self.request_close_project_excluding(ui, excluded)
            }
            PendingAfterSave::Exit { discard: true } => self.exit_now(ui, true),
            PendingAfterSave::CloseProject { discard: true } => self.close_project_now(ui, true),
            PendingAfterSave::Switch(target) => {
                self.request_project_switch_excluding(ui, target, excluded)
            }
            PendingAfterSave::Import(request) => {
                self.request_import_after_save(ui, request, excluded)
            }
            other => self.run_after_save(ui, other),
        }
    }

    /// Saves while excluding `excluded_paths`, then continues `action`. When
    /// the save opens the Changed on Disk dialog the action and the excluded
    /// paths are remembered and continued after the user resolves the dialog.
    pub(crate) fn save_project_excluding_after(
        &mut self,
        ui: &mut Ui<Msg>,
        excluded_paths: &[String],
        action: PendingAfterSave,
    ) -> bool {
        let (Some(_root), mut conflicts) = self.open_save_conflicts(ui) else {
            return false;
        };
        conflicts.retain(|path| !excluded_paths.contains(path));
        if !conflicts.is_empty() {
            self.pending_after_save = Some(action);
            self.pending_after_save_excluded = excluded_paths.to_vec();
            crate::watch::show_save_conflicts(self, ui, &conflicts);
            return false;
        }
        self.pending_after_save = None;
        self.pending_after_save_excluded.clear();
        self.request_save(ui, excluded_paths, Some(action))
    }

    /// Called by the Git reload path after replacing the open project: drop
    /// any build result, Changed on Disk dialog, pending continuation and
    /// recovery snapshot that belonged to the previous project state.
    pub(crate) fn after_project_reloaded(&mut self, ui: &mut Ui<Msg>) {
        self.cancel_typing_refresh(ui);
        self.clear_link_prompt(ui);
        self.open_generation = self.open_generation.wrapping_add(1);
        self.build_state.project_changed();
        crate::shell::status::clear_build_links(ui, self.status);
        self.pending_after_save = None;
        self.pending_after_save_excluded.clear();
        self.cancel_remaining_after_save_actions();
        if let Some(dialog) = self.changed_on_disk_dialog.take() {
            ui.close(dialog.form);
        }
        crate::recovery::clear_snapshot(self, ui);
    }

    /// Starts a save, or queues one more save if a background save is already
    /// flushing the previous edit.
    fn request_save(
        &mut self,
        ui: &mut Ui<Msg>,
        excluded_paths: &[String],
        action: Option<PendingAfterSave>,
    ) -> bool {
        if self.save_state.active.is_some() {
            self.save_state.again = true;
            self.save_state.queued_excluded = excluded_paths.to_vec();
            if let Some(action) = action {
                push_waiting_action(&mut self.save_state.queued_after, action);
            }
            return true;
        }
        let after = action.into_iter().collect::<Vec<_>>();
        self.start_save_now(ui, excluded_paths, after)
    }

    fn start_save_now(
        &mut self,
        ui: &mut Ui<Msg>,
        excluded_paths: &[String],
        after: Vec<PendingAfterSave>,
    ) -> bool {
        let Some(root) = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
        else {
            return false;
        };
        let committed = self.commit_focused_edit(ui);
        if self.block_save_if_invalid(ui) || !committed {
            return false;
        }
        let excluded: BTreeSet<String> = excluded_paths.iter().cloned().collect();
        let (ops, revision, seen, project_name) = match self.open.as_ref() {
            Some(open) => (
                open.project.prepare_save_excluding(&excluded),
                open.project.revision(),
                open.project.seen_content_tracker(),
                open.project.manifest.name.clone(),
            ),
            None => return false,
        };
        let snapshots = self.capture_save_snapshots(&excluded);
        self.save_state.next_token = self.save_state.next_token.wrapping_add(1);
        let token = self.save_state.next_token;
        self.save_state.active = Some(ActiveSave {
            token,
            root: root.clone(),
            project_name,
            ops: ops.clone(),
            snapshots,
            excluded: excluded.clone(),
            generation: self.open_generation,
            revision_at_start: revision,
            after,
        });
        status::set_message(ui, self.status, "Saving...");
        #[cfg(test)]
        let run_sync = !self.save_state.async_in_tests;
        #[cfg(not(test))]
        let run_sync = false;
        if run_sync {
            let report = eostudio_core::project::run_save_ops_tracking(
                &NativeFs,
                &root,
                &ops,
                false,
                Some(&seen),
            );
            return self.finish_save_job(ui, token, report);
        }
        #[cfg(test)]
        let hold = self.save_state.hold.clone();
        #[cfg(test)]
        let hold_after = self.save_state.hold_after.clone();
        let _ = ui.spawn(async move {
            #[cfg(test)]
            if let Some(hold) = hold {
                while hold.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            let report = eostudio_core::project::run_save_ops_tracking(
                &NativeFs,
                &root,
                &ops,
                false,
                Some(&seen),
            );
            #[cfg(test)]
            if let Some(hold) = hold_after {
                while hold.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            Msg::Work(crate::dialogs::messages::WorkMsg::SaveFinished { token, report })
        });
        true
    }

    fn capture_save_snapshots(&self, excluded: &BTreeSet<String>) -> Vec<DocumentSaveSnapshot> {
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        self.documents
            .iter()
            .filter(|document| {
                !crate::shell::git_reload::document_is_excluded(project, &document.key, excluded)
            })
            .map(|document| DocumentSaveSnapshot {
                key: document.key.clone(),
                save_point: document.undo.save_point(),
                save_cursor: document.undo.cursor(),
                quest_saved: document
                    .quest
                    .as_ref()
                    .map(|quest| (quest.current.clone(), quest.dialect)),
                gui_saved: (document.gui.is_some() || document.gui_theme.is_some())
                    .then(|| document.gui_history.save_point()),
            })
            .collect()
    }

    fn apply_save_snapshots(&mut self, ui: &mut Ui<Msg>, snapshots: &[DocumentSaveSnapshot]) {
        let mut paint_marks = Vec::new();
        for snapshot in snapshots {
            let Some(document) = self
                .documents
                .iter_mut()
                .find(|document| document.key == snapshot.key)
            else {
                continue;
            };
            if let Some(saved_point) = snapshot.gui_saved {
                document.gui_save_point = saved_point;
                document.dirty = !document.gui_history.is_clean_at(saved_point);
            } else if let Some((saved, dialect)) = &snapshot.quest_saved {
                if let Some(quest) = document.quest.as_mut() {
                    quest.saved = saved.clone();
                    quest.saved_dialect = *dialect;
                    document.dirty =
                        quest.current != quest.saved || quest.dialect != quest.saved_dialect;
                }
            } else {
                document.save_point = snapshot.save_point;
                document.save_cursor = snapshot.save_cursor;
                document.dirty = !document.undo.is_clean_at(snapshot.save_point);
                if !document.dirty
                    && let Some(paint) = document.paint.as_mut()
                {
                    paint.mark_saved();
                    paint_marks.push(document.key.clone());
                }
            }
            let panel = document.panel;
            let dirty = document.dirty;
            ui.set_panel_dirty(panel, dirty);
        }
        for key in paint_marks {
            if let Some(document) = self.documents.iter().find(|document| document.key == key)
                && let Some(paint) = document.paint.as_ref()
            {
                crate::gfx_paint_doc::refresh_paint_marks(ui, paint);
            }
        }
    }

    /// Applies the result of a background (or synchronous test) save on the UI
    /// thread, then continues any waiting action.
    pub(crate) fn finish_save_job(
        &mut self,
        ui: &mut Ui<Msg>,
        token: u64,
        report: eostudio_core::project::SaveRunReport,
    ) -> bool {
        let Some(active) = self.save_state.active.take() else {
            return false;
        };
        if active.token != token {
            self.save_state.active = Some(active);
            return false;
        }
        let mut active = active;
        let current_root = self
            .open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned());
        if active.generation != self.open_generation
            || current_root.as_deref() != Some(active.root.as_str())
        {
            if report.failures.is_empty() {
                self.log_output(ui, "Finished saving the previous project".to_owned());
                status::set_message(ui, self.status, "Finished saving the previous project");
            } else {
                status::set_message(ui, self.status, "Save failed");
                for (path, message) in &report.failures {
                    let name = crate::display::changed_path_title(None, path);
                    self.log_output(
                        ui,
                        format!(
                            "Save failed for the previous project: Could not save {name} ({path}): {message}"
                        ),
                    );
                }
                if let Some((path, message)) = report.failures.first() {
                    let name = crate::display::changed_path_title(None, path);
                    let text = format!(
                        "Could not save the previous project {}: {name} ({path}): {message}\n\nThat project's changes were not saved completely. Open {} again and try saving once its folder is writable and has free disk space.",
                        active.project_name, active.project_name
                    );
                    ui.message_box(
                        self.form,
                        &text,
                        "Save Project",
                        MessageIcon::Error,
                        MessageButtons::Ok,
                        |_| Msg::Help(HelpMsg::MessageBoxClosed),
                    );
                }
            }
            let waiting_exit = active
                .after
                .iter()
                .chain(self.pending_after_save_remaining.iter())
                .any(|action| matches!(action, PendingAfterSave::Exit { .. }));
            self.save_state.again = false;
            self.save_state.queued_after.clear();
            self.pending_after_save = None;
            self.pending_after_save_excluded.clear();
            self.cancel_remaining_after_save_actions();
            if waiting_exit {
                self.request_exit(ui);
            }
            return false;
        }
        let result =
            self.edit_project(|project, _| project.finish_save(&active.root, &active.ops, report));
        let success = match result {
            Some(Ok(())) => {
                self.watch.on_project_saved(ui);
                self.apply_save_snapshots(ui, &active.snapshots);
                crate::recovery::after_save(self, ui);
                status::set_message(ui, self.status, "Project saved");
                self.log_output(ui, "Saved project".to_owned());
                git_panel::refresh_after_save(self, ui);
                self.refresh_commands(ui);
                self.sync_caption(ui);
                self.schedule_validation(ui, None, true);
                true
            }
            Some(Err(error)) => {
                let detail = match &error {
                    ProjectError::Save { path, message } => {
                        let project = self.open.as_ref().map(|open| open.project.as_ref());
                        let name = crate::display::changed_path_title(project, path);
                        format!("Could not save the project: {name}: {message}")
                    }
                    other => format!("Could not save the project: {other}"),
                };
                status::set_message(ui, self.status, "Save failed");
                self.log_output(ui, format!("Save failed: {detail}"));
                let text = format!(
                    "{detail}\n\nYour changes are still open. Check that the project folder is writable and has free disk space, then try File > Save again."
                );
                ui.message_box(
                    self.form,
                    &text,
                    "Save Project",
                    MessageIcon::Error,
                    MessageButtons::Ok,
                    |_| Msg::Help(HelpMsg::MessageBoxClosed),
                );
                false
            }
            None => false,
        };
        if !success {
            self.pending_after_save = None;
            self.pending_after_save_excluded.clear();
            self.save_state.queued_after.clear();
            self.cancel_remaining_after_save_actions();
            return false;
        }
        let again = std::mem::take(&mut self.save_state.again);
        let queued_excluded = std::mem::take(&mut self.save_state.queued_excluded);
        let queued_after = std::mem::take(&mut self.save_state.queued_after);
        let mut remaining = std::mem::take(&mut self.pending_after_save_remaining);
        self.pending_after_save_remaining_excluded.clear();
        if again && success {
            let mut actions = std::mem::take(&mut active.after);
            for action in queued_after {
                push_waiting_action(&mut actions, action);
            }
            actions.append(&mut remaining);
            let _ = self.start_save_now(ui, &queued_excluded, actions);
        } else if success {
            let mut actions = std::mem::take(&mut active.after);
            actions.append(&mut remaining);
            self.start_after_save_actions(ui, actions, &active.excluded);
        }
        success
    }

    #[cfg(test)]
    pub(crate) fn save_in_progress_for_test(&self) -> bool {
        self.save_state.active.is_some()
    }

    #[cfg(test)]
    pub(crate) fn validation_busy_for_test(&self) -> bool {
        self.problem_state.timer.is_some()
            || self.problem_state.pending_full
            || !self.problem_state.pending_records.is_empty()
            || self.problem_state.background_full > 0
    }

    #[cfg(test)]
    pub(crate) fn has_pending_after_save_actions_for_test(&self) -> bool {
        !self.pending_after_save_remaining.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn set_async_save_for_test(
        &mut self,
        enabled: bool,
        hold: Option<Arc<AtomicBool>>,
        hold_after: Option<Arc<AtomicBool>>,
    ) {
        self.save_state.async_in_tests = enabled;
        self.save_state.hold = hold;
        self.save_state.hold_after = hold_after;
    }

    /// Queues an action to run after the active background save completes.
    /// Returns false when no save is running so the caller runs at once.
    pub(crate) fn defer_after_active_save(&mut self, action: PendingAfterSave) -> bool {
        let Some(active) = self.save_state.active.as_mut() else {
            return false;
        };
        push_waiting_action(&mut active.after, action);
        true
    }

    /// While a background save is still flushing exactly the current state,
    /// closing waits for it instead of prompting again or exiting early.
    fn wait_for_active_save(&mut self, action: PendingAfterSave) -> bool {
        let current_revision = self.open.as_ref().map(|open| open.project.revision());
        let invalid = self.any_invalid_input();
        let Some(active) = self.save_state.active.as_mut() else {
            return false;
        };
        if Some(active.revision_at_start) != current_revision || invalid {
            return false;
        }
        push_waiting_action(&mut active.after, action);
        true
    }

    fn close_project_now(&mut self, ui: &mut Ui<Msg>, discard: bool) {
        if let Some(active) = self.save_state.active.as_mut() {
            push_waiting_action(
                &mut active.after,
                PendingAfterSave::CloseProject { discard },
            );
            return;
        }
        self.cancel_typing_refresh(ui);
        self.open_generation = self.open_generation.wrapping_add(1);
        self.clear_link_prompt(ui);
        self.build_state.project_changed();
        crate::shell::status::clear_build_links(ui, self.status);
        crate::shell::badges::update_output(self, ui);
        self.pending_after_save = None;
        crate::recovery::end_session(self, ui);
        if let Some(dialog) = self.changed_on_disk_dialog.take() {
            ui.close(dialog.form);
        }
        self.pending_app_close = None;
        self.pending_bulk_close = None;
        self.closed_tabs.clear();
        self.save_panel_columns(ui);
        self.capture_workspace(ui);
        if let Some(key) = self.current_project_key.clone() {
            let tabs = self.remembered_tabs.clone();
            self.settings.set_tabs(&key, tabs);
        }
        self.save_settings(ui);
        self.watch.detach();
        if let Some(picker) = self.coord_picker.take() {
            ui.close(picker.form);
        }
        if let Some(dialog) = self.quest_translate_dialog.take() {
            ui.close(dialog.form);
        }
        if let Some(dialog) = self.outfit_dialog.take() {
            ui.close(dialog.form);
        }
        self.close_bulk_edit_dialog(ui);
        if let Some(dialog) = self.grid_paste_dialog.take() {
            ui.close(dialog.form);
        }
        self.pending_new_row = None;
        if let Some(form) = self.paint_color_form.take() {
            ui.close(form);
        }
        if let Some(task) = self.load_task.take() {
            task.abort();
        }
        self.pending_load = None;
        self.discard_documents(ui);
        self.remove_start_page(ui);
        self.start_explicit = false;
        self.suppress_recent_record = false;
        self.last_recent_document = None;
        self.project_undo = UndoStack::new();
        self.parked_gui_history.clear();
        self.retire_map_docks(ui);
        self.nav_history.clear();
        self.navigating_history = false;
        self.last_map_key = None;
        self.map_edit_shared = crate::map_edit::SharedEditState::default();
        self.map_edit_active_map = None;
        self.ref_project_closed(ui);
        self.gfx_usage_cache = MapUsageCache::new();
        self.open = None;
        self.restore_map_bottom_docks(ui);
        self.map_workspace_sizes = None;
        self.map_sizes_active = false;
        self.map_workspace_active = false;
        self.sync_shell_tab_stops(ui);
        self.current_project_key = None;
        self.settings.mark_recent_documents_changed();
        self.activate_palette_tab = false;
        self.bitmaps = None;
        self.tree_project_closed(ui);
        self.search_project_closed(ui);
        self.find_project_closed(ui);
        git_panel::project_closed(self, ui);
        self.clear_problems(ui);
        status::set_project(ui, self.status, "No project");
        status::set_message(ui, self.status, "Closed project");
        self.log_output(ui, "Closed project".to_owned());
        self.refresh_commands(ui);
        self.refresh_window_menu(ui);
        self.sync_caption(ui);
        self.show_welcome(ui);
    }

    /// Refreshes the tree, search, Problems and open tabs after crash-recovery
    /// edits are restored into the model as unsaved edits.
    pub(crate) fn refresh_after_recovery_restore(&mut self, ui: &mut Ui<Msg>) {
        if let Some(open) = self.open.as_ref() {
            let project = open.project.clone();
            let refs = open.refs.clone();
            self.tree
                .attach_tooltip_project(&project, &refs, self.bitmaps.clone());
        }
        self.ref_project_loaded(ui);
        self.tree_project_loaded(ui);
        let workspace = self
            .current_project_key
            .clone()
            .map(|key| self.settings.workspace_for(&key))
            .unwrap_or_default();
        self.tree
            .restore_expanded(ui, &mut self.project_tree, &workspace.tree_expanded);
        self.search_project_loaded(ui);
        self.find_project_loaded(ui);
        self.discard_documents(ui);
        self.restore_workspace_documents(ui, &workspace);
        self.refresh_after_project_revision(ui);
    }

    fn validate_project(&mut self, ui: &mut Ui<Msg>) {
        self.validate_project_full(ui, true);
    }

    /// Links every unresolved reference number in the whole project to its
    /// record key as one undoable step, refreshing open documents.
    pub(crate) fn link_numbers_to_records(&mut self, ui: &mut Ui<Msg>) {
        self.clear_link_prompt(ui);
        self.finish_live_map_strokes(ui);
        let _ = self.commit_focused_edit(ui);
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (command, report) = eostudio_core::link::link_command(&open.project);
        let summary = report.summary();
        let Some(command) = command else {
            self.set_linkable_numbers(ui, 0);
            status::set_message(ui, self.status, summary);
            return;
        };
        match self.execute_project_command(ui, command) {
            Ok(notice) => {
                if let Some(notice) = notice {
                    self.log_output(ui, notice);
                }
                self.log_output(ui, summary.clone());
                status::set_message(ui, self.status, summary);
                self.set_linkable_numbers(ui, 0);
            }
            Err(error) => {
                status::set_message(ui, self.status, format!("Link failed: {error}"));
            }
        }
    }

    /// Opens (or reactivates) a record editor or a placeholder document tab as a
    /// persistent tab.
    pub fn open_document(&mut self, key: DocKey, ui: &mut Ui<Msg>) {
        self.open_document_mode(key, ui, false);
    }

    /// Opens a document in the single preview tab (VS Code-style): an italic title
    /// replaced by the next single-click preview until double-clicked or edited.
    pub(crate) fn open_document_preview(&mut self, key: DocKey, ui: &mut Ui<Msg>) {
        self.open_document_mode(key, ui, true);
    }

    /// Promotes a preview document (by index) to a persistent tab.
    pub(crate) fn promote_preview_index(&mut self, ui: &mut Ui<Msg>, index: usize) {
        let Some(document) = self.documents.get_mut(index) else {
            return;
        };
        if !document.preview {
            return;
        }
        document.preview = false;
        let panel = document.panel;
        ui.set_panel_preview(panel, false);
    }

    /// Promotes any preview document that has become dirty; called after every message
    /// so editing a preview tab persists it as soon as the edit lands.
    pub(crate) fn sync_preview_promotions(&mut self, ui: &mut Ui<Msg>) {
        let dirty_previews: Vec<usize> = self
            .documents
            .iter()
            .enumerate()
            .filter(|(_, document)| document.preview && document.dirty)
            .map(|(index, _)| index)
            .collect();
        for index in dirty_previews {
            self.promote_preview_index(ui, index);
        }
    }

    /// Promotes the active preview tab after a project mutation (graphics/schema edits
    /// do not set the document dirty flag, but editing the preview document persists it).
    fn promote_active_preview(&mut self, ui: &mut Ui<Msg>) {
        let Some(key) = self.active_document_key(ui) else {
            return;
        };
        if let Some(index) = self
            .documents
            .iter()
            .position(|document| document.preview && document.key == key)
        {
            self.promote_preview_index(ui, index);
        }
    }

    /// Makes room for a new preview tab by discarding the existing clean preview tab in
    /// the active document group (or promoting it first if it holds edits, so edits are
    /// never discarded). Pinned tabs are never replaced, and the other group's preview
    /// stays intact while comparing documents side by side.
    fn reserve_preview_tab(&mut self, ui: &mut Ui<Msg>) {
        let active_group = ui[self.dock].active_document_group();
        let candidate = self
            .documents
            .iter()
            .enumerate()
            .find(|(_, document)| {
                document.preview
                    && !document.pinned
                    && ui[self.dock].document_group_of(&document.key.panel_id())
                        == Some(active_group)
            })
            .map(|(index, _)| index);
        let Some(index) = candidate else {
            return;
        };
        if self.documents[index].dirty {
            self.promote_preview_index(ui, index);
            return;
        }
        let mut document = self.documents.remove(index);
        if let Some(map) = document.map.as_mut() {
            map_doc::cancel_timers(ui, map);
        }
        ui.remove_panel(document.panel);
        self.watch.document_closed(&document.key);
    }

    fn mark_document_preview(&mut self, ui: &mut Ui<Msg>, key: &DocKey, preview: bool) {
        if !preview {
            return;
        }
        if let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == key)
        {
            if document.pinned {
                return;
            }
            document.preview = true;
            let panel = document.panel;
            ui.set_panel_preview(panel, true);
        }
    }

    fn open_document_mode(&mut self, key: DocKey, ui: &mut Ui<Msg>, preview: bool) {
        self.flush_pending_typing_refresh(ui);
        if let DocKey::Map(map_key) = &key {
            let map_key = map_key.clone();
            self.open_map_at_with_view_mode(ui, &map_key, None, preview, None, None);
            return;
        }
        if matches!(key, DocKey::LossReport) {
            if let Some(index) = self.documents.iter().position(|doc| doc.key == key) {
                if !preview {
                    self.promote_preview_index(ui, index);
                }
                let panel = self.documents[index].panel;
                ui.activate_panel(panel);
                self.focus_document(ui, &key);
                self.refresh_commands(ui);
            }
            return;
        }
        if !self.navigating_history && self.active_document_key(ui).as_ref() != Some(&key) {
            crate::map_edit::history::record_navigation(self, ui, key.clone(), None);
        }
        if let Some(index) = self.documents.iter().position(|doc| doc.key == key) {
            if !preview {
                self.promote_preview_index(ui, index);
            }
            let panel = self.documents[index].panel;
            ui.activate_panel(panel);
            self.focus_document(ui, &key);
            self.refresh_commands(ui);
            return;
        }
        if preview {
            self.reserve_preview_tab(ui);
        }
        if let DocKey::Quest(_) = &key {
            crate::quest_doc::open_quest_document(self, ui, &key);
            self.mark_document_preview(ui, &key, preview);
            return;
        }

        if matches!(key, DocKey::GitDiff { .. } | DocKey::GitHistory { .. }) {
            crate::git_diff_doc::open_document(self, ui, &key);
            self.mark_document_preview(ui, &key, preview);
            return;
        }
        if matches!(key, DocKey::Compare { .. }) {
            crate::compare_doc::open_compare_document(self, ui, &key);
            self.mark_document_preview(ui, &key, preview);
            return;
        }

        if let DocKey::Schema(table) = &key {
            let table = table.clone();
            let Some(open) = self.open.as_ref() else {
                return;
            };
            if !open.project.schemas.contains_key(&table) {
                return;
            }
            let title = document_title(Some(&open.project), &key);
            let id = key.panel_id();
            let root = Panel::new().bevel_outer(Bevel::None);
            let (panel, root) = ui.dock_document(
                self.dock,
                DockPanel::new(title.as_str())
                    .id(id)
                    .hint(format!("schema/{table}.toml"))
                    .preview(preview),
                root,
            );
            let schema = crate::schema_doc::build_schema_document(
                ui,
                root,
                &key,
                &table,
                &open.project,
                self.ref_ui.service(),
                self.bitmaps.as_ref(),
            );
            let mut document = Document::new(key.clone(), panel, None, None, None);
            document.preview = preview;
            document.schema_doc = Some(schema);
            self.documents.push(document);
            ui.activate_panel(panel);
            self.focus_document(ui, &key);
            self.refresh_window_menu(ui);
            self.refresh_commands(ui);
            self.sync_caption(ui);
            let message = format!("Opened {title}");
            self.log_output(ui, message.clone());
            status::set_message(ui, self.status, message);
            return;
        }

        if key == DocKey::Formulas {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let title = document_title(Some(&open.project), &key);
            let id = key.panel_id();
            let scroll = ScrollBox::new();
            let (panel, scroll) = ui.dock_document(
                self.dock,
                DockPanel::new(title.as_str()).id(id).preview(preview),
                scroll,
            );
            let formula =
                crate::formula_doc::build_formula_document(ui, scroll, key.clone(), &open.project);
            let mut document = Document::new(key.clone(), panel, None, None, Some(formula));
            document.preview = preview;
            self.documents.push(document);
            ui.activate_panel(panel);
            self.focus_document(ui, &key);
            self.refresh_window_menu(ui);
            self.refresh_commands(ui);
            self.sync_caption(ui);
            let message = format!("Opened {title}");
            self.log_output(ui, message.clone());
            status::set_message(ui, self.status, message);
            return;
        }
        if key == DocKey::ClientDrawing {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let Some(source) = self.bitmaps.as_ref() else {
                return;
            };
            let title = document_title(Some(&open.project), &key);
            let id = key.panel_id();
            let root = Panel::new().bevel_outer(Bevel::None);
            let (panel, root) = ui.dock_document(
                self.dock,
                DockPanel::new(title.as_str())
                    .id(id)
                    .hint("gfx/client_tables.toml")
                    .preview(preview),
                root,
            );
            let drawing =
                crate::client_drawing::build_document(ui, root, &key, &open.project, source);
            let mut document = Document::new(key.clone(), panel, None, None, None);
            document.preview = preview;
            document.client_drawing = Some(drawing);
            self.documents.push(document);
            ui.activate_panel(panel);
            self.focus_document(ui, &key);
            self.refresh_window_menu(ui);
            self.refresh_commands(ui);
            self.sync_caption(ui);
            let message = format!("Opened {title}");
            self.log_output(ui, message.clone());
            status::set_message(ui, self.status, message);
            return;
        }

        if let DocKey::Gfx(file) = &key {
            let file = file.clone();
            let (panel, gfx) = {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                gfx_doc::build_gfx_document(
                    ui,
                    self.dock,
                    &file,
                    &open.project,
                    source,
                    self.ref_ui.service(),
                    &mut self.gfx_usage_cache,
                )
            };
            if preview {
                ui.set_panel_preview(panel, true);
            }
            let title = document_title(self.open.as_ref().map(|open| open.project.as_ref()), &key);
            let mut document = Document::new(key.clone(), panel, None, None, None);
            document.preview = preview;
            document.gfx = Some(gfx);
            self.documents.push(document);
            ui.activate_panel(panel);
            self.focus_document(ui, &key);
            self.refresh_window_menu(ui);
            self.refresh_commands(ui);
            self.sync_caption(ui);
            let message = format!("Opened {title}");
            self.log_output(ui, message.clone());
            status::set_message(ui, self.status, message);
            return;
        }

        if let DocKey::GfxSheet { file, id } = &key {
            let file = file.clone();
            let id = *id;
            let (panel, sheet) = {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                crate::gfx_sheet_doc::build_gfx_sheet_document(
                    ui,
                    self.dock,
                    &file,
                    id,
                    &open.project,
                    source,
                )
            };
            if preview {
                ui.set_panel_preview(panel, true);
            }
            let title = document_title(self.open.as_ref().map(|open| open.project.as_ref()), &key);
            let mut document = Document::new(key.clone(), panel, None, None, None);
            document.preview = preview;
            document.sheet = Some(sheet);
            self.documents.push(document);
            ui.activate_panel(panel);
            self.focus_document(ui, &key);
            self.refresh_window_menu(ui);
            self.refresh_commands(ui);
            self.sync_caption(ui);
            let message = format!("Opened {title}");
            self.log_output(ui, message.clone());
            status::set_message(ui, self.status, message);
            return;
        }

        if let DocKey::GfxPaint { file, id } = &key {
            let file = file.clone();
            let id = *id;
            let client_init = self.paint_client_init();
            let (panel, paint) = {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let root = open.path.to_string_lossy().into_owned();
                crate::gfx_paint_doc::build_gfx_paint_document(
                    ui,
                    self.dock,
                    &file,
                    id,
                    &open.project,
                    &root,
                    source,
                    client_init,
                )
            };
            if preview {
                ui.set_panel_preview(panel, true);
            }
            let title = document_title(self.open.as_ref().map(|open| open.project.as_ref()), &key);
            let mut document = Document::new(key.clone(), panel, None, None, None);
            document.preview = preview;
            document.paint = Some(paint);
            self.documents.push(document);
            ui.activate_panel(panel);
            self.focus_document(ui, &key);
            self.refresh_window_menu(ui);
            self.refresh_commands(ui);
            self.sync_caption(ui);
            let message = format!("Opened {title}");
            self.log_output(ui, message.clone());
            status::set_message(ui, self.status, message);
            return;
        }

        if matches!(key, DocKey::GuiScreen(_)) {
            crate::gui_doc::open_document(self, ui, &key, preview);
            self.mark_document_preview(ui, &key, preview);
            return;
        }
        if matches!(key, DocKey::GuiTryIt(_)) {
            crate::gui_doc::try_it::open_document(self, ui, &key, preview);
            self.mark_document_preview(ui, &key, preview);
            return;
        }
        if key == DocKey::GuiTheme {
            crate::gui_doc::theme::open_document(self, ui, &key, preview);
            self.mark_document_preview(ui, &key, preview);
            return;
        }
        if key == DocKey::GuiMessages {
            crate::gui_doc::messages_doc::open_document(self, ui, &key, preview);
            self.mark_document_preview(ui, &key, preview);
            return;
        }
        if matches!(key, DocKey::GuiCompare { .. }) {
            crate::gui_doc::compare::open_document(self, ui, &key, preview);
            self.mark_document_preview(ui, &key, preview);
            return;
        }

        if let DocKey::Text(_) = &key {
            self.open_text_document(ui, &key);
            self.mark_document_preview(ui, &key, preview);
            return;
        }

        let title = document_title(self.open.as_ref().map(|open| open.project.as_ref()), &key);
        let id = key.panel_id();
        let target = self
            .open
            .as_ref()
            .and_then(|open| record_target(&open.project, &key));
        let (panel, editor) = if let Some(target) = target {
            let root = Panel::new().bevel_outer(Bevel::None);
            let (panel, root) = ui.dock_document(
                self.dock,
                DockPanel::new(title.as_str()).id(id).preview(preview),
                root,
            );
            let mut editor = {
                let open = self.open.as_ref().expect("target needs an open project");
                record_editor::build_record_editor(
                    ui,
                    root,
                    &key,
                    &target,
                    &open.project,
                    &open.refs,
                    self.ref_ui.service(),
                    self.bitmaps.as_ref(),
                )
            };
            if let Some(caption) = self.remembered_tabs.get(&target.table).cloned()
                && let Some(open) = self.open.as_ref()
            {
                record_editor::select_tab_by_caption(ui, &mut editor, &open.project, &caption);
            }
            (panel, Some(editor))
        } else {
            let project = self.open.as_ref().map(|open| open.project.as_ref());
            let text = placeholder_text(project, &key, &title);
            let body = Memo::new(text)
                .read_only(true)
                .word_wrap(false)
                .scroll_bars(ScrollBars::Both);
            let (panel, _memo) = ui.dock_document(
                self.dock,
                DockPanel::new(title.as_str()).id(id).preview(preview),
                body,
            );
            (panel, None)
        };
        let mut document = Document::new(key.clone(), panel, editor, None, None);
        document.preview = preview;
        self.documents.push(document);
        ui.activate_panel(panel);
        self.focus_document(ui, &key);
        self.refresh_window_menu(ui);
        self.refresh_commands(ui);
        self.sync_caption(ui);
        let message = format!("Opened {title}");
        status::set_message(ui, self.status, message);
    }

    fn activate_document(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        self.flush_pending_typing_refresh(ui);
        let Some(index) = self.documents.iter().position(|doc| &doc.key == key) else {
            self.open_document(key.clone(), ui);
            return;
        };
        if !self.navigating_history && self.active_document_key(ui).as_ref() != Some(key) {
            crate::map_edit::history::record_navigation(self, ui, key.clone(), None);
        }
        if let Some(active) = self.active_document_key(ui) {
            self.capture_document_focus(ui, &active);
        }
        let panel = self.documents[index].panel;
        if let DocKey::Map(map_key) = key {
            self.last_map_key = Some(map_key.clone());
        }
        ui.activate_panel(panel);
        ui.relayout(self.form);
        self.focus_document(ui, key);
        self.refresh_commands(ui);
    }

    /// Updates the active record editor's help pane for `focused`, used by the form's
    /// focus-change message and by programmatic focus paths.
    fn refresh_help_after_focus(&mut self, ui: &mut Ui<Msg>, focused: Option<WidgetId>) {
        let active = ui[self.dock].active_document_id().map(str::to_owned);
        let Some(editor) = self
            .documents
            .iter_mut()
            .find(|document| {
                document.editor.is_some()
                    && (document.open && document.key.panel_id() == active.as_deref().unwrap_or("")
                        || active.is_none())
            })
            .and_then(|document| document.editor.as_mut())
        else {
            return;
        };
        record_editor::refresh_help_for_focus(ui, editor, focused);
    }

    /// Saves a record document's focused field/cell, caret and scroll so a
    /// later return can restore them.
    pub(crate) fn capture_document_focus(&mut self, ui: &Ui<Msg>, key: &DocKey) {
        if let Some(editor) = self
            .documents
            .iter_mut()
            .find(|document| document.open && &document.key == key)
            .and_then(|document| document.editor.as_mut())
        {
            record_editor::capture_focus_memory(ui, editor);
        }
    }

    /// Saves the focus state of every open record document that currently
    /// contains the focused control.
    pub(crate) fn capture_focused_document(&mut self, ui: &Ui<Msg>) {
        for document in &mut self.documents {
            if document.open
                && let Some(editor) = document.editor.as_mut()
                && ui.contains_focus(document.panel)
            {
                record_editor::capture_focus_memory(ui, editor);
            }
        }
    }

    /// Focuses the open record document again, restoring its remembered field
    /// or the first field on the first open.
    pub(crate) fn focus_document(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        self.finish_live_map_strokes(ui);
        self.capture_focused_document(ui);
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.open && &document.key == key)
        else {
            return;
        };
        self.quest_focused
            .store(self.documents[index].quest.is_some(), Ordering::Relaxed);
        if self.documents[index].editor.is_some() {
            // A record editor restored or resized while its tab was inactive must take the
            // real document-content rect when it becomes active; its hidden layout may be
            // stale and its resize probe can miss repeated hidden resizes.
            let root = self.documents[index]
                .editor
                .as_ref()
                .map(|editor| editor.root);
            let rect = root.and_then(|root| ui.widget_rect(root)).or_else(|| {
                self.documents
                    .iter()
                    .filter(|document| document.open)
                    .find_map(|document| ui.widget_rect(document.panel))
            });
            if let Some(rect) = rect.filter(|rect| rect.width > 40)
                && let Some(editor) = self.documents[index].editor.as_mut()
            {
                record_editor::layout_editor_in(ui, editor, rect.width, Some(rect.height));
            }
            let project = self.open.as_ref().map(|open| open.project.clone());
            if let (Some(editor), Some(project)) =
                (self.documents[index].editor.as_mut(), project.as_deref())
            {
                record_editor::restore_document_focus(ui, editor, project);
            }
            return;
        }
        let document = &self.documents[index];
        if let Some(gui) = document.gui.as_ref() {
            ui.focus(gui.surface);
        } else if let Some(theme) = document.gui_theme.as_ref() {
            ui.focus(theme.colors_list);
        } else if let Some(messages) = document.gui_messages.as_ref() {
            ui.focus(messages.list);
        } else if let Some(compare) = document.gui_compare.as_ref() {
            ui.focus(compare.list);
        } else if let Some(try_it) = document.gui_try_it.as_ref() {
            crate::gui_doc::try_it::focus_document(ui, try_it);
        } else if let Some(map) = document.map.as_ref() {
            ui.focus(map.viewport);
        } else if let Some(formula) = document.formula.as_ref() {
            ui.focus(formula.expression_edit);
        } else if let Some(gfx) = document.gfx.as_ref() {
            ui.focus(gfx.list);
        } else if let Some(sheet) = document.sheet.as_ref() {
            ui.focus(sheet.canvas);
        } else if let Some(paint) = document.paint.as_ref() {
            ui.focus(paint.canvas);
        } else if let Some(strings) = document.strings.as_ref() {
            ui.focus(strings.grid);
        } else if let Some(memo) = document.text.as_ref() {
            ui.focus(*memo);
        } else if let Some(schema) = document.schema_doc.as_ref() {
            ui.focus(schema.fields_grid);
        } else if let Some(quest) = document.quest.as_ref()
            && !ui.has_focus(quest.title_edit)
            && !ui.has_focus(quest.graph_canvas)
        {
            ui.focus(quest.memo);
        } else if let Some(git) = document.git.as_ref() {
            crate::git_diff_doc::focus_document(ui, git);
        } else if let Some(loss) = document.loss.as_ref() {
            ui.focus(loss.list);
        } else if let Some(compare) = document.compare.as_ref() {
            ui.focus(compare.list);
        }
    }

    fn close_all_documents(&mut self, ui: &mut Ui<Msg>) {
        self.finish_live_map_strokes(ui);
        let _ = self.commit_focused_edit(ui);
        let targets = self.bulk_close_targets(None);
        if targets.is_empty() {
            status::set_message(ui, self.status, "No unpinned documents to close");
            self.refresh_window_menu(ui);
            self.refresh_commands(ui);
            self.sync_caption(ui);
            return;
        }
        self.close_documents_with_prompt(ui, targets);
    }

    fn close_others_documents(&mut self, ui: &mut Ui<Msg>) {
        let Some(active) = self.active_document_key(ui) else {
            return;
        };
        self.close_others_except(ui, &active);
    }

    fn close_others_except(&mut self, ui: &mut Ui<Msg>, keep: &DocKey) {
        self.finish_live_map_strokes(ui);
        let _ = self.commit_focused_edit(ui);
        let targets = self.bulk_close_targets(Some(keep));
        if targets.is_empty() {
            status::set_message(ui, self.status, "No other unpinned documents to close");
            return;
        }
        self.close_documents_with_prompt(ui, targets);
    }

    fn discard_documents(&mut self, ui: &mut Ui<Msg>) {
        self.pending_close = None;
        self.pending_bulk_close = None;
        self.pending_app_close = None;
        let mut documents = std::mem::take(&mut self.documents);
        for document in &mut documents {
            if let Some(map) = document.map.as_mut() {
                map_doc::cancel_timers(ui, map);
            }
        }
        for document in documents {
            ui.remove_panel(document.panel);
        }
    }

    fn tree_or_filter_focused(&self, ui: &Ui<Msg>) -> bool {
        ui.has_focus(self.project_tree) || self.tree.filter_has_focus(ui)
    }

    /// Selects whether Undo/Redo in the active document uses the project stack
    /// (its matching command is newer for undo / older undone for redo, or it is
    /// the only candidate) or the document's own stack.
    fn undo_choice_for(&self, undo: bool, tree_focus: bool, index: Option<usize>) -> UndoChoice {
        if tree_focus {
            return UndoChoice::Project;
        }
        let Some(index) = index else {
            return UndoChoice::Project;
        };
        let document = &self.documents[index];
        match &document.key {
            DocKey::Record { .. } | DocKey::Map(_) | DocKey::Schema(_) => {
                let doc_seq = if undo {
                    document
                        .undo
                        .undo_candidate_matching(|_| true)
                        .map(|(_, seq)| seq)
                } else {
                    document
                        .undo
                        .redo_candidate_matching(|_| true)
                        .map(|(_, seq)| seq)
                };
                let doc_key = document.key.clone();
                let project_seq = if undo {
                    self.project_undo
                        .undo_candidate_matching(|command| {
                            project_command_affects_doc(command, &doc_key)
                        })
                        .map(|(_, seq)| seq)
                } else {
                    self.project_undo
                        .redo_candidate_matching(|command| {
                            project_command_affects_doc(command, &doc_key)
                        })
                        .map(|(_, seq)| seq)
                };
                match (project_seq, doc_seq) {
                    (Some(project), Some(doc)) => {
                        if (undo && project > doc) || (!undo && project < doc) {
                            UndoChoice::Project
                        } else {
                            UndoChoice::Document
                        }
                    }
                    (Some(_), None) => UndoChoice::Project,
                    _ => UndoChoice::Document,
                }
            }
            _ => {
                let doc_can = if undo {
                    document.undo.can_undo()
                } else {
                    document.undo.can_redo()
                };
                if doc_can {
                    return UndoChoice::Document;
                }
                let doc_key = document.key.clone();
                let project_has = if undo {
                    self.project_undo
                        .undo_candidate_matching(|command| {
                            project_command_affects_doc(command, &doc_key)
                        })
                        .is_some()
                } else {
                    self.project_undo
                        .redo_candidate_matching(|command| {
                            project_command_affects_doc(command, &doc_key)
                        })
                        .is_some()
                };
                if project_has {
                    UndoChoice::Project
                } else {
                    UndoChoice::Document
                }
            }
        }
    }

    fn undo_redo(&mut self, ui: &mut Ui<Msg>, undo: bool) {
        self.finish_live_map_strokes(ui);
        let committed = self.commit_focused_edit(ui);
        let invalid = self.focused_invalid_input(ui);
        if !committed || invalid.is_some() {
            if let Some(invalid) = invalid {
                let subject = self.restore_focused_invalid_field(ui, &invalid);
                status::set_message(
                    ui,
                    self.status,
                    format!(
                        "{}: Restore {subject}",
                        if undo { "Undid" } else { "Redid" }
                    ),
                );
                self.refresh_commands(ui);
            }
            return;
        }
        if let Some(key) = self.active_document_key(ui)
            && matches!(
                key,
                DocKey::GuiScreen(_) | DocKey::GuiTheme | DocKey::GuiMessages
            )
        {
            crate::gui_doc::undo_redo(self, ui, &key, undo);
            return;
        }
        if !undo && crate::gui_doc::redo_parked_new_screen(self, ui) {
            return;
        }
        let active_index = ui[self.dock]
            .active_document_id()
            .map(str::to_owned)
            .and_then(|active| {
                self.documents
                    .iter()
                    .position(|document| document.open && document.key.panel_id() == active)
            });
        let tree_focus = self.tree_or_filter_focused(ui);
        let mut force_project = false;
        if let Some(index) = active_index
            && self.documents[index].quest.is_some()
            && !tree_focus
        {
            let key = self.documents[index].key.clone();
            let quest_can = self.documents[index]
                .quest
                .as_ref()
                .is_some_and(|quest| crate::quest_doc::undo_label(quest, undo).is_some());
            let project_can = if undo {
                self.project_undo
                    .undo_candidate_matching(|command| project_command_affects_doc(command, &key))
                    .is_some()
            } else {
                self.project_undo
                    .redo_candidate_matching(|command| project_command_affects_doc(command, &key))
                    .is_some()
            };
            if quest_can || !project_can {
                crate::quest_doc::undo_redo(self, ui, &key, undo);
                return;
            }
            force_project = true;
        }
        let choice = if force_project {
            UndoChoice::Project
        } else {
            self.undo_choice_for(undo, tree_focus, active_index)
        };
        if choice == UndoChoice::Project {
            let doc_scope = if tree_focus {
                None
            } else {
                active_index.map(|index| self.documents[index].key.clone())
            };
            let candidate = if undo {
                self.project_undo.undo_candidate_matching(|command| {
                    doc_scope
                        .as_ref()
                        .is_none_or(|document| project_command_affects_doc(command, document))
                })
            } else {
                self.project_undo.redo_candidate_matching(|command| {
                    doc_scope
                        .as_ref()
                        .is_none_or(|document| project_command_affects_doc(command, document))
                })
            }
            .map(|(command, _)| command.clone());
            let Some(candidate) = candidate else {
                status::set_message(
                    ui,
                    self.status,
                    if undo {
                        "Nothing to undo"
                    } else {
                        "Nothing to redo"
                    },
                );
                return;
            };
            // Undoing can remove the item, so take its name first. Keeping the old
            // project for this would copy all of it on the edit.
            let label_before = undo.then(|| {
                undo_action_label(
                    self.open.as_ref().map(|open| open.project.as_ref()),
                    &candidate,
                )
            });
            let quest_envs = quest_env_handles(&self.documents);
            let project_undo = &mut self.project_undo;
            let Some(result) = edit_project_fields(
                &mut self.open,
                &self.tree,
                &self.bitmaps,
                &quest_envs,
                |project, refs| {
                    if undo {
                        project_undo.undo_matching(project, refs, |command| {
                            doc_scope.as_ref().is_none_or(|document| {
                                project_command_affects_doc(command, document)
                            })
                        })
                    } else {
                        project_undo.redo_matching(project, refs, |command| {
                            doc_scope.as_ref().is_none_or(|document| {
                                project_command_affects_doc(command, document)
                            })
                        })
                    }
                },
            ) else {
                status::set_message(ui, self.status, "No project open");
                return;
            };
            match result {
                Ok(outcome) => {
                    if let Some((command, _)) = outcome.command {
                        // With nothing skipped, the undone command is the candidate.
                        let action_label = label_before
                            .filter(|_| outcome.skipped.is_none())
                            .unwrap_or_else(|| {
                                undo_action_label(
                                    self.open.as_ref().map(|open| open.project.as_ref()),
                                    &command,
                                )
                            });
                        let effects = command_effects(&command, !undo);
                        let notice = self.apply_project_effects(ui, &effects);
                        if tree_focus {
                            self.tree_focused.store(true, Ordering::Relaxed);
                        }
                        status::set_message(
                            ui,
                            self.status,
                            notice.unwrap_or_else(|| {
                                format!("{}: {action_label}", if undo { "Undid" } else { "Redid" })
                            }),
                        );
                    } else if let Some(skipped) = outcome.skipped {
                        let subject = undo_action_subject(
                            self.open.as_ref().map(|open| open.project.as_ref()),
                            &skipped,
                        );
                        status::set_message(
                            ui,
                            self.status,
                            format!(
                                "Nothing to {}: {subject} was changed again later",
                                if undo { "undo" } else { "redo" }
                            ),
                        );
                    } else {
                        status::set_message(
                            ui,
                            self.status,
                            if undo {
                                "Nothing to undo"
                            } else {
                                "Nothing to redo"
                            },
                        );
                    }
                }
                Err(error) => {
                    status::set_message(ui, self.status, format!("Edit failed: {error}"));
                }
            }
            return;
        }
        let Some(index) = active_index else {
            return;
        };
        let doc_key = self.documents[index].key.clone();
        let changed = match &self.documents[index].key {
            DocKey::Record { table, key } => Some(RecordRef::new(table.clone(), key.clone())),
            DocKey::Map(key) => Some(RecordRef::new("maps".to_owned(), key.clone())),
            _ => None,
        };
        let is_gfx = matches!(
            self.documents[index].key,
            DocKey::Gfx(_) | DocKey::GfxSheet { .. } | DocKey::GfxPaint { .. }
        );
        let quest_envs = quest_env_handles(&self.documents);
        let result = {
            let document = &mut self.documents[index];
            edit_project_fields(
                &mut self.open,
                &self.tree,
                &self.bitmaps,
                &quest_envs,
                |project, refs| {
                    if undo {
                        document.undo.undo_matching(project, refs, |_| true)
                    } else {
                        document.undo.redo_matching(project, refs, |_| true)
                    }
                },
            )
        };
        let Some(result) = result else {
            return;
        };
        match result {
            Ok(outcome) => {
                let resize_shift = outcome.command.as_ref().and_then(|(_, seq)| {
                    self.documents[index]
                        .map
                        .as_ref()
                        .and_then(|state| state.resize_shifts.get(seq).copied())
                });
                let changed_record_set = outcome
                    .command
                    .as_ref()
                    .is_some_and(|(command, _)| command_changes_record_set(command));
                if let Some((command, _)) = outcome.command {
                    let action = undo_action_label(
                        self.open.as_ref().map(|open| open.project.as_ref()),
                        &command,
                    );
                    if is_gfx {
                        {
                            let document = &mut self.documents[index];
                            document.dirty = !document.undo.is_clean_at(document.save_point);
                            let panel = document.panel;
                            let dirty = document.dirty;
                            ui.set_panel_dirty(panel, dirty);
                        }
                        if let Command::SetGfxFrame {
                            file,
                            entry_id,
                            resource,
                            slice,
                            ..
                        } = &command
                            && let Some(paint) = self.documents[index].paint.as_mut()
                        {
                            paint.focus_command_frame(file, *entry_id, *resource, *slice);
                        }
                        let effects = command_effects(&command, !undo);
                        let notice = self.apply_gfx_effects(ui, &effects);
                        let dirty = self.documents[index].dirty;
                        if let Some(paint) = self.documents[index].paint.as_mut() {
                            paint.note_undo_redo(&command, dirty);
                            crate::gfx_paint_doc::refresh_paint_marks(ui, paint);
                        }
                        status::set_message(
                            ui,
                            self.status,
                            notice.unwrap_or_else(|| {
                                format!("{}: {action}", if undo { "Undid" } else { "Redid" })
                            }),
                        );
                        return;
                    }
                    let service = self.ref_ui.service();
                    {
                        let Some(open) = self.open.as_ref() else {
                            return;
                        };
                        let document = &mut self.documents[index];
                        document.dirty = !document.undo.is_clean_at(document.save_point);
                        let panel = document.panel;
                        let dirty = document.dirty;
                        ui.set_panel_dirty(panel, dirty);
                        if let Some(editor) = document.editor.as_mut() {
                            record_editor::sync_nested_selection(ui, editor);
                            record_editor::refresh_record_editor(
                                ui,
                                editor,
                                &open.project,
                                service,
                            );
                        } else if let Some(formula) = document.formula.as_mut() {
                            crate::formula_doc::refresh_formula_doc(ui, formula, &open.project);
                        } else if matches!(document.key, DocKey::Text(_)) {
                            crate::help_doc::refresh_document(ui, document, &open.project);
                        } else if matches!(document.key, DocKey::Map(_)) {
                            let map_key = match &document.key {
                                DocKey::Map(key) => Some(key.clone()),
                                _ => None,
                            };
                            if let Some(map_key) = map_key
                                && let Some(source) = self.bitmaps.as_ref()
                                && let Some(map) = open.project.map_documents.get(&map_key)
                                && let Some(schema) = open.project.map_schema()
                                && let Some(state) = document.map.as_mut()
                            {
                                if let Some((dx, dy)) = resize_shift {
                                    let shift = if undo { (-dx, -dy) } else { (dx, dy) };
                                    let width = eostudio_core::map_model::map_width(map, schema);
                                    let height = eostudio_core::map_model::map_height(map, schema);
                                    map_doc::shift_remembered_tiles(state, shift, width, height);
                                }
                                map_doc::refresh(ui, state, map, &open.project, source);
                            }
                        }
                    }
                    self.refresh_map_after_change(ui, index, true);
                    if matches!(doc_key, DocKey::Formulas) {
                        self.refresh_open_record_editors(ui);
                    }
                    status::set_message(
                        ui,
                        self.status,
                        format!("{}: {action}", if undo { "Undid" } else { "Redid" }),
                    );
                    self.refresh_doc_name_and_tree(ui, &doc_key);
                    if changed_record_set {
                        self.refresh_project_tree_model(ui);
                    }
                    self.refresh_commands(ui);
                    self.sync_caption(ui);
                    if let Some(changed) = changed {
                        self.schedule_validation(ui, Some(changed), false);
                    } else if matches!(doc_key, DocKey::Text(_)) {
                        self.schedule_validation(ui, None, false);
                    }
                } else {
                    {
                        let document = &mut self.documents[index];
                        document.dirty = !document.undo.is_clean_at(document.save_point);
                        let panel = document.panel;
                        let dirty = document.dirty;
                        ui.set_panel_dirty(panel, dirty);
                    }
                    self.refresh_commands(ui);
                    self.sync_caption(ui);
                    if let Some(skipped) = outcome.skipped {
                        let subject = undo_action_subject(
                            self.open.as_ref().map(|open| open.project.as_ref()),
                            &skipped,
                        );
                        status::set_message(
                            ui,
                            self.status,
                            format!(
                                "Nothing to {}: {subject} was changed again later",
                                if undo { "undo" } else { "redo" }
                            ),
                        );
                    } else {
                        status::set_message(
                            ui,
                            self.status,
                            if undo {
                                "Nothing to undo"
                            } else {
                                "Nothing to redo"
                            },
                        );
                    }
                }
            }
            Err(error) => {
                status::set_message(ui, self.status, format!("Edit failed: {error}"));
            }
        }
    }

    fn refresh_field_for_doc(&mut self, ui: &mut Ui<Msg>, key: &DocKey, path: &FieldPath) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == key)
        else {
            return;
        };
        if let Some(editor) = document.editor.as_mut() {
            record_editor::refresh_field(ui, editor, &open.project, path, self.ref_ui.service());
        }
    }

    pub(crate) fn refresh_fields_for_doc(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == key)
        else {
            return;
        };
        if let Some(editor) = document.editor.as_mut() {
            record_editor::refresh_fields(ui, editor, &open.project, self.ref_ui.service());
        }
    }

    /// Reverts and removes the newest applied command in one document's undo
    /// history (used to take back a keyboard-added grid row left untouched).
    pub(crate) fn undo_and_drop_last_document_command(
        &mut self,
        ui: &mut Ui<Msg>,
        doc_index: usize,
    ) -> bool {
        if doc_index >= self.documents.len() {
            return false;
        }
        let quest_envs = quest_env_handles(&self.documents);
        let undo = &mut self.documents[doc_index].undo;
        let outcome = edit_project_fields(
            &mut self.open,
            &self.tree,
            &self.bitmaps,
            &quest_envs,
            |project, refs| undo.undo_and_drop(project, refs),
        );
        let dropped = matches!(outcome, Some(Ok(true)));
        if dropped {
            let document = &mut self.documents[doc_index];
            document.dirty = !document.undo.is_clean_at(document.save_point);
            let (panel, dirty) = (document.panel, document.dirty);
            ui.set_panel_dirty(panel, dirty);
        }
        dropped
    }

    /// Rebuilds every open graphics-family preview after the drawing values
    /// changed; record previews are refreshed with their editors.
    pub(crate) fn refresh_client_drawing_previews(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let Some(source) = self.bitmaps.as_ref().cloned() else {
            return;
        };
        let service = self.ref_ui.service();
        for document in &mut self.documents {
            if let Some(gfx) = document.gfx.as_mut() {
                crate::gfx_doc::refresh_document(ui, gfx, &project, &source, service);
            }
            if let Some(sheet) = document.sheet.as_mut() {
                crate::gfx_sheet_doc::reload_sheet_document(ui, sheet, &project, &source);
            }
            if let Some(paint) = document.paint.as_mut() {
                crate::gfx_paint_doc::refresh_paint_preview(ui, paint, &project, &source);
            }
        }
    }

    /// Refreshes every open record editor, for example after a `formulas.toml`
    /// edit changes the derived-stat curve of an open class record.
    pub(crate) fn refresh_open_record_editors(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let service = self.ref_ui.service();
        for document in &mut self.documents {
            if let Some(editor) = document.editor.as_mut() {
                record_editor::refresh_record_editor(ui, editor, &open.project, service);
            }
        }
    }

    /// Rebuilds the grouped Referenced-by lists of every open record editor
    /// whose project revision is stale (after any edit, rename, undo/redo or
    /// schema change).
    fn refresh_live_references(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        #[cfg(test)]
        {
            self.live_reference_refresh_count += 1;
        }
        let revision = open.project.revision();
        let project = Arc::clone(&open.project);
        let refs = Arc::clone(&open.refs);
        let service = self.ref_ui.service();
        for document in &mut self.documents {
            let Some(editor) = document.editor.as_mut() else {
                continue;
            };
            if editor.references_revision == revision {
                continue;
            }
            record_editor::refresh_references(ui, editor, &project, &refs, service);
            editor.references_revision = revision;
        }
        crate::quest_doc::refresh_project_data(self, ui);
    }

    /// Refreshes one open map document after an undo/redo or revert changed
    /// its project map document.
    pub(crate) fn refresh_map_after_change(
        &mut self,
        ui: &mut Ui<Msg>,
        index: usize,
        force_palette: bool,
    ) {
        let synced = crate::map_edit::entity_edit::sync_from_map(self, index);
        let force_palette = force_palette || synced;
        let clipboard_scope = self.clipboard_scope;
        let App {
            open,
            bitmaps,
            documents,
            ref_ui,
            palette_dock,
            ..
        } = self;
        let Some(open) = open.as_ref() else {
            return;
        };
        let Some(source) = bitmaps.as_ref() else {
            return;
        };
        let Some(doc) = documents.get(index) else {
            return;
        };
        let DocKey::Map(map_key) = &doc.key else {
            return;
        };
        let map_key = map_key.clone();
        let Some(map) = open.project.map_documents.get(&map_key) else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(state) = documents[index].map.as_mut() else {
            return;
        };
        state.edit.clipboard_scope = clipboard_scope;
        let thumbs = ref_ui.service();
        map_doc::refresh_edit_state(ui, state, map, &open.project, source, thumbs, force_palette);
        if let Some(palette) = palette_dock.as_mut()
            && palette.map_key.as_ref() == Some(&map_key)
        {
            let doc_key = DocKey::Map(map_key);
            crate::map_edit::palette::refresh(
                ui,
                palette,
                &doc_key,
                &state.edit,
                &state.clock,
                schema,
                &open.project,
                source,
                thumbs,
                force_palette,
            );
            let title = map_layer_title(schema, &state.edit.active_layer);
            ui.set_panel_title(palette.panel, title);
        }
    }

    /// The map key the map docks should follow: the active map document, or
    /// the last map shown when a tool dock has focus.
    pub(crate) fn current_map_key(&self, ui: &Ui<Msg>) -> Option<Key> {
        let exists = |key: &Key| {
            self.open
                .as_ref()
                .is_some_and(|open| open.project.map_documents.contains_key(key))
        };
        if let Some(DocKey::Map(key)) = self.active_document_key(ui)
            && exists(&key)
        {
            return Some(key);
        }
        if let Some(key) = self.last_map_key.clone()
            && exists(&key)
        {
            return Some(key);
        }
        self.documents
            .iter()
            .find_map(|document| match &document.key {
                DocKey::Map(key) if document.open && exists(key) => Some(key.clone()),
                _ => None,
            })
    }

    /// Makes sure `project` has its own layout: its saved layout when present,
    /// otherwise the user's default layout (or the shell's initial layout).
    fn restore_project_layout(&mut self, ui: &mut Ui<Msg>, project_key: &str) {
        let project_saved = self.settings.project_layouts.get(project_key).map(|text| {
            (
                text.clone(),
                self.settings
                    .project_layout_sizes
                    .get(project_key)
                    .copied()
                    .or(self.settings.dock_layout_size),
            )
        });
        if let Some((text, size)) = project_saved
            && let Ok(mut layout) = DockLayout::load(&text)
        {
            dock::limit_layout_to_host(ui, self.dock, &mut layout, size);
            ui.apply_dock_layout(self.dock, &layout);
            return;
        }
        if let Some(text) = self.settings.dock_layout.clone()
            && let Ok(mut layout) = DockLayout::load(&text)
        {
            dock::limit_layout_to_host(ui, self.dock, &mut layout, self.settings.dock_layout_size);
            ui.apply_dock_layout(self.dock, &layout);
        } else if let Some(layout) = self.default_layout.clone() {
            ui.apply_dock_layout(self.dock, &layout);
        }
    }

    fn retire_map_docks(&mut self, ui: &mut Ui<Msg>) {
        if let Some(dock) = self.palette_dock.take() {
            ui.remove_panel(dock.panel);
        }
        if let Some(dock) = self.entity_list_dock.take() {
            ui.remove_panel(dock.panel);
        }
        if let Some(dock) = self.properties_dock.take() {
            ui.remove_panel(dock.panel);
        }
        if let Some(mut dock) = self.minimap_dock.take() {
            if let Some(timer) = dock.timer.take() {
                ui.kill_timer(timer);
            }
            ui.remove_panel(dock.panel);
        }
    }

    /// The map editor's default arrangement: one right-hand tab group with the
    /// dynamic layer palette/properties, Entity List and Map Properties tabs.
    fn map_docks_layout(&self, mut layout: DockLayout, host_width: Option<i32>) -> DockLayout {
        const MAP_PANELS: [&str; 4] = [
            crate::map_edit::palette::PALETTE_PANEL_ID,
            crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID,
            crate::map_edit::properties::PROPERTIES_PANEL_ID,
            crate::map_edit::minimap::MINIMAP_PANEL_ID,
        ];
        layout
            .panels
            .retain(|panel| !MAP_PANELS.contains(&panel.id.as_str()));
        // Drop right-side groups that only held map panels; keep right groups
        // the user gave other panels.
        let groups = std::mem::take(&mut layout.groups);
        layout.groups = groups
            .into_iter()
            .filter(|group| {
                group.side != DockSide::Right
                    || layout
                        .panels
                        .iter()
                        .any(|panel| panel.side == DockSide::Right && panel.group == group.group)
            })
            .collect();
        if self.palette_dock.is_some()
            || self.entity_list_dock.is_some()
            || self.properties_dock.is_some()
            || self.minimap_dock.is_some()
        {
            let group = layout
                .groups
                .iter()
                .filter(|group| group.side == DockSide::Right)
                .map(|group| group.group.saturating_add(1))
                .max()
                .unwrap_or(0);
            layout.groups.push(DockGroupLayout {
                side: DockSide::Right,
                group,
                weight: 3,
                active: true,
            });
            let entries: [(&str, u32, bool); 3] = [
                (crate::map_edit::palette::PALETTE_PANEL_ID, 0, true),
                (crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID, 1, false),
                (crate::map_edit::properties::PROPERTIES_PANEL_ID, 2, false),
            ];
            for (id, order, active) in entries {
                layout.panels.push(DockPanelLayout {
                    id: id.to_owned(),
                    side: DockSide::Right,
                    document: false,
                    closed: false,
                    active,
                    order,
                    group,
                    floating: None,
                    auto_hidden: false,
                    pinned: false,
                });
            }
            if self.minimap_dock.is_some() {
                let minimap_group = group.saturating_add(1);
                layout.groups.push(DockGroupLayout {
                    side: DockSide::Right,
                    group: minimap_group,
                    weight: 1,
                    active: false,
                });
                layout.panels.push(DockPanelLayout {
                    id: crate::map_edit::minimap::MINIMAP_PANEL_ID.to_owned(),
                    side: DockSide::Right,
                    document: false,
                    closed: false,
                    active: true,
                    order: 0,
                    group: minimap_group,
                    floating: None,
                    auto_hidden: false,
                    pinned: false,
                });
            }
            // Map documents keep the Project tree at its current width (also a
            // width the user set). The map panels on the right give way first
            // when the window is narrow, leaving the tree and canvas usable.
            let minimum_document = 520;
            let splitters = 6;
            let right = if let Some(width) = host_width {
                crate::map_edit::palette::PALETTE_WIDTH
                    .min((width - layout.sizes.left - splitters - minimum_document).max(180))
            } else {
                crate::map_edit::palette::PALETTE_WIDTH
            };
            layout.sizes.right = right;
        }
        layout
    }

    fn default_layout_with_map_docks(&self) -> Option<DockLayout> {
        let layout = self.default_layout.clone()?;
        Some(self.map_docks_layout(layout, None))
    }

    /// Applies a layout while keeping the currently open document tabs and their
    /// side-by-side groups.
    fn apply_layout_keep_documents(&self, ui: &mut Ui<Msg>, mut layout: DockLayout) {
        if let Some(current) = ui.dock_layout(self.dock) {
            let documents: Vec<_> = current
                .panels
                .iter()
                .filter(|panel| panel.document)
                .cloned()
                .collect();
            let centre_groups: Vec<_> = current
                .groups
                .iter()
                .filter(|group| group.side == DockSide::Centre)
                .cloned()
                .collect();
            let ids: std::collections::BTreeSet<String> =
                documents.iter().map(|panel| panel.id.clone()).collect();
            layout
                .panels
                .retain(|panel| !panel.document || !ids.contains(&panel.id));
            layout.panels.extend(documents);
            layout.groups.retain(|group| group.side != DockSide::Centre);
            layout.groups.extend(centre_groups);
        }
        ui.apply_dock_layout(self.dock, &layout);
    }

    fn ensure_map_docks(&mut self, ui: &mut Ui<Msg>) {
        if self.palette_dock.is_some()
            && self.entity_list_dock.is_some()
            && self.properties_dock.is_some()
            && self.minimap_dock.is_some()
        {
            return;
        }
        let Some(map_key) = self.current_map_key(ui) else {
            return;
        };
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(&map_key) else {
            return;
        };
        let doc = DocKey::Map(map_key.clone());
        let dock_host = self.dock;
        let mut built_any = false;
        if self.palette_dock.is_none() {
            let edit = self
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.map.as_ref())
                .map(|map_doc| &map_doc.edit);
            let built = match edit {
                Some(edit) => crate::map_edit::palette::build_dock(ui, dock_host, &doc, edit),
                None => return,
            };
            self.palette_dock = Some(built);
            built_any = true;
        }
        if self.entity_list_dock.is_none() {
            let thumbs = self.ref_ui.service();
            let built = entity_list::build_dock(
                ui,
                dock_host,
                &map_key,
                &doc,
                &open.project,
                map,
                schema,
                thumbs,
            );
            self.entity_list_dock = Some(built);
            built_any = true;
        }
        if self.properties_dock.is_none() {
            let built = properties::build_dock(
                ui,
                dock_host,
                &map_key,
                &doc,
                &open.project,
                &open.refs,
                map,
                schema,
                &self.music_names,
                self.bitmaps.as_ref(),
            );
            self.properties_dock = Some(built);
            built_any = true;
        }
        if self.minimap_dock.is_none() {
            let built = crate::map_edit::minimap::build_dock(ui, dock_host, &map_key);
            self.minimap_dock = Some(built);
            built_any = true;
        }
        if built_any {
            const MAP_PANELS: [&str; 4] = [
                crate::map_edit::palette::PALETTE_PANEL_ID,
                crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID,
                crate::map_edit::properties::PROPERTIES_PANEL_ID,
                crate::map_edit::minimap::MINIMAP_PANEL_ID,
            ];
            let saved = self
                .settings
                .layout_for(self.current_project_key.as_deref())
                .and_then(|text| DockLayout::load(text).ok())
                .filter(|layout| {
                    layout
                        .panels
                        .iter()
                        .any(|panel| MAP_PANELS.contains(&panel.id.as_str()))
                });
            if let Some(layout) = saved {
                self.apply_layout_keep_documents(ui, layout);
                self.map_workspace_sizes = None;
                self.map_sizes_active = false;
            } else if let Some(current) = ui
                .dock_layout(self.dock)
                .or_else(|| self.default_layout.clone())
            {
                let before = current.sizes;
                let host_width = ui.widget_rect(self.dock).map(|rect| rect.width);
                let layout = self.map_docks_layout(current, host_width);
                let applied = layout.sizes;
                self.apply_layout_keep_documents(ui, layout);
                self.map_workspace_sizes = Some((before, applied));
                self.map_sizes_active = true;
            }
        }
    }

    fn bottom_dock_panel(&self, id: &str) -> Option<Handle<DockPanel>> {
        match id {
            crate::shell::dock::PROBLEMS_ID => Some(self.problems_panel),
            crate::shell::dock::OUTPUT_ID => Some(self.output_panel),
            crate::shell::dock::FIND_ID => Some(self.find_panel),
            crate::shell::dock::GIT_ID => Some(self.git_panel),
            _ => None,
        }
    }

    /// Auto-hides the bottom dock panels while a map workspace is active so
    /// the canvas gets the height without showing an empty Problems table.
    fn hide_map_bottom_docks(&mut self, ui: &mut Ui<Msg>) {
        let host = self.dock;
        let panels = [
            (crate::shell::dock::PROBLEMS_ID, self.problems_panel),
            (crate::shell::dock::OUTPUT_ID, self.output_panel),
            (crate::shell::dock::FIND_ID, self.find_panel),
            (crate::shell::dock::GIT_ID, self.git_panel),
        ];
        let ids: Vec<&str> = panels.iter().map(|(id, _)| *id).collect();
        let mut order: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
        if let Some(layout) = ui.dock_layout(host) {
            let mut ranked: Vec<(u32, u32, String)> = layout
                .panels
                .iter()
                .filter(|panel| ids.contains(&panel.id.as_str()))
                .map(|panel| (panel.group, panel.order, panel.id.clone()))
                .collect();
            if !ranked.is_empty() {
                ranked.sort();
                order = ranked.into_iter().map(|(_, _, id)| id).collect();
            }
        }
        let active_before = order
            .iter()
            .find(|id| ui[host].is_panel_active(id) == Some(true))
            .cloned();
        let mut hidden = Vec::new();
        for id in order {
            let Some(panel) = panels
                .iter()
                .find(|(panel_id, _)| *panel_id == id.as_str())
                .map(|(_, panel)| *panel)
            else {
                continue;
            };
            if ui[host].is_panel_closed(&id) != Some(false)
                || ui[host].is_panel_hidden(&id) == Some(true)
                || ui[host].panel_side(&id) != Some(bevel::DockSide::Bottom)
                || ui[host].is_panel_pinned(&id) != Some(true)
            {
                continue;
            }
            if ui.set_panel_auto_hidden(panel, true) {
                hidden.push(id);
            }
        }
        self.map_bottom_active = active_before.filter(|id| hidden.contains(id));
        self.map_auto_hidden_panels = hidden;
    }

    /// Docks the bottom panels auto-hidden by the map workspace back to their
    /// previous bottom tab group, in their old tab order and with the same tab
    /// in front.
    fn restore_map_bottom_docks(&mut self, ui: &mut Ui<Msg>) {
        let hidden = std::mem::take(&mut self.map_auto_hidden_panels);
        let active = self.map_bottom_active.take();
        for id in hidden {
            let Some(panel) = self.bottom_dock_panel(&id) else {
                continue;
            };
            ui.set_panel_auto_hidden(panel, false);
        }
        if let Some(id) = active
            && let Some(panel) = self.bottom_dock_panel(&id)
        {
            ui.activate_panel(panel);
        }
    }

    /// Re-docks Problems if it was auto-hidden for the map workspace, for
    /// example when a problem row is selected from the status bar or flyout.
    pub(crate) fn reopen_problems_for_map(&mut self, ui: &mut Ui<Msg>) {
        let Some(index) = self
            .map_auto_hidden_panels
            .iter()
            .position(|id| id == crate::shell::dock::PROBLEMS_ID)
        else {
            return;
        };
        self.map_auto_hidden_panels.remove(index);
        if ui.set_panel_auto_hidden(self.problems_panel, false) {
            ui.activate_panel(self.problems_panel);
        }
    }

    /// Hides the map-only docks (Palette / Properties, Entity List and Map
    /// Properties) while no map document is active. They stay alive and
    /// reappear when a map is active.
    fn hide_map_docks(&mut self, ui: &mut Ui<Msg>) {
        let host = self.dock;
        let panels = [
            self.palette_dock
                .as_ref()
                .map(|dock| (dock.panel, crate::map_edit::palette::PALETTE_PANEL_ID)),
            self.entity_list_dock.as_ref().map(|dock| {
                (
                    dock.panel,
                    crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID,
                )
            }),
            self.properties_dock
                .as_ref()
                .map(|dock| (dock.panel, crate::map_edit::properties::PROPERTIES_PANEL_ID)),
            self.minimap_dock
                .as_ref()
                .map(|dock| (dock.panel, crate::map_edit::minimap::MINIMAP_PANEL_ID)),
        ];
        let shown = |ui: &Ui<Msg>, id: &str| {
            ui[host].is_panel_closed(id) == Some(false)
                && ui[host].is_panel_hidden(id) != Some(true)
        };
        let any_visible = panels.iter().flatten().any(|(_, id)| shown(ui, id));
        if any_visible {
            let active = panels
                .iter()
                .flatten()
                .find(|(_, id)| ui[host].is_panel_active(id) == Some(true))
                .map(|(_, id)| (*id).to_owned())
                .unwrap_or_else(|| crate::map_edit::palette::PALETTE_PANEL_ID.to_owned());
            self.map_dock_active = Some(active);
        }
        // Hide the active tab last: that keeps the group's active-tab marker on
        // the pane the user was looking at, so returning to a map restores it.
        let active = self.map_dock_active.as_deref();
        let mut entries: Vec<_> = panels.into_iter().flatten().collect();
        entries.sort_by_key(|(_, id)| usize::from(Some(*id) == active));
        for (panel, id) in entries {
            if shown(ui, id) {
                ui.hide_panel(panel);
            }
        }
    }

    /// Keeps the Palette / Properties, Entity List and Map Properties docks in
    /// sync with the active map and the project revision (live after edits,
    /// undo/redo and renames).
    fn refresh_map_docks(&mut self, ui: &mut Ui<Msg>) {
        if self.open.is_none() {
            return;
        }
        #[cfg(test)]
        {
            self.dock_refresh_count += 1;
        }
        let active_map_key = match self.active_document_key(ui) {
            Some(DocKey::Map(key))
                if self
                    .open
                    .as_ref()
                    .is_some_and(|open| open.project.map_documents.contains_key(&key)) =>
            {
                Some(key)
            }
            _ => None,
        };
        let Some(map_key) = active_map_key else {
            if self.map_workspace_active {
                self.map_workspace_active = false;
                self.restore_map_bottom_docks(ui);
            }
            if self.map_sizes_active {
                if let Some((before, applied)) = self.map_workspace_sizes
                    && let Some(mut layout) = ui.dock_layout(self.dock)
                {
                    if layout.sizes.left == applied.left {
                        layout.sizes.left = before.left;
                    }
                    if layout.sizes.right == applied.right {
                        layout.sizes.right = before.right;
                    }
                    if layout.sizes.bottom == applied.bottom {
                        layout.sizes.bottom = before.bottom;
                    }
                    ui.apply_dock_layout(self.dock, &layout);
                }
                self.map_sizes_active = false;
            }
            self.hide_map_docks(ui);
            return;
        };
        let entering_map = !self.map_workspace_active;
        if entering_map {
            self.map_workspace_active = true;
        } else {
            self.map_auto_hidden_panels.retain(|id| {
                ui[self.dock].panel_state(id) == Some(bevel::DockPanelState::AutoHidden)
            });
        }
        self.ensure_map_docks(ui);
        if entering_map {
            self.hide_map_bottom_docks(ui);
        }
        if !self.map_sizes_active
            && let Some((before, applied)) = self.map_workspace_sizes
            && let Some(mut layout) = ui.dock_layout(self.dock)
        {
            if layout.sizes.left == before.left {
                layout.sizes.left = applied.left;
            }
            if layout.sizes.right == before.right || layout.sizes.right < applied.right {
                layout.sizes.right = applied.right;
            }
            if layout.sizes.bottom == before.bottom {
                layout.sizes.bottom = applied.bottom;
            }
            ui.apply_dock_layout(self.dock, &layout);
            self.map_sizes_active = true;
        }
        let host = self.dock;
        // The Palette / Properties tab is titled after the active layer.
        let layer_title = self
            .open
            .as_ref()
            .and_then(|open| open.project.map_schema())
            .zip(
                self.documents
                    .iter()
                    .find(|document| document.key == DocKey::Map(map_key.clone()))
                    .and_then(|document| document.map.as_ref()),
            )
            .map(|(schema, state)| map_layer_title(schema, &state.edit.active_layer));
        if let (Some(title), Some(palette)) = (layer_title, self.palette_dock.as_ref()) {
            ui.set_panel_title(palette.panel, title);
        }
        let mut revealed = false;
        for (panel, id) in [
            (
                self.palette_dock.as_ref().map(|dock| dock.panel),
                crate::map_edit::palette::PALETTE_PANEL_ID,
            ),
            (
                self.entity_list_dock.as_ref().map(|dock| dock.panel),
                crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID,
            ),
            (
                self.properties_dock.as_ref().map(|dock| dock.panel),
                crate::map_edit::properties::PROPERTIES_PANEL_ID,
            ),
        ] {
            if let Some(panel) = panel {
                if ui[host].is_panel_closed(id).unwrap_or(false) {
                    ui.show_panel(panel);
                    revealed = true;
                } else if ui[host].is_panel_hidden(id).unwrap_or(false) {
                    ui.unhide_panel(panel);
                    revealed = true;
                }
            }
        }
        let show_minimap = self
            .documents
            .iter()
            .find(|document| document.key == DocKey::Map(map_key.clone()))
            .and_then(|document| document.map.as_ref())
            .is_some_and(|map| map.show_minimap);
        if let Some(dock) = self.minimap_dock.as_ref() {
            let minimap_id = crate::map_edit::minimap::MINIMAP_PANEL_ID;
            let closed = ui[host].is_panel_closed(minimap_id).unwrap_or(false);
            let hidden = ui[host].is_panel_hidden(minimap_id).unwrap_or(false);
            let reset = show_minimap && (closed || hidden);
            if show_minimap {
                if closed {
                    ui.show_panel(dock.panel);
                } else if hidden {
                    ui.unhide_panel(dock.panel);
                }
            } else if !closed && !hidden {
                ui.hide_panel(dock.panel);
            }
            if reset {
                revealed = true;
                if let Some(dock) = self.minimap_dock.as_mut() {
                    dock.last_draw = None;
                    dock.last_signature = None;
                    dock.pending_signature = None;
                }
            }
        }
        let revision = self
            .open
            .as_ref()
            .map(|open| open.project.revision())
            .unwrap_or(0);
        let doc_key = DocKey::Map(map_key.clone());
        let doc_index = self
            .documents
            .iter()
            .position(|document| document.key == doc_key);
        let mut rebuild_properties = false;
        {
            let App {
                open,
                bitmaps,
                documents,
                ref_ui,
                palette_dock,
                music_names,
                entity_list_dock,
                properties_dock,
                ..
            } = self;
            let Some(open) = open.as_ref() else {
                return;
            };
            let Some(schema) = open.project.map_schema() else {
                return;
            };
            let Some(map) = open.project.map_documents.get(&map_key) else {
                return;
            };
            if let (Some(palette), Some(index)) = (palette_dock.as_mut(), doc_index) {
                let Some(state) = documents.get(index).and_then(|doc| doc.map.as_ref()) else {
                    return;
                };
                let Some(source) = bitmaps.as_ref() else {
                    return;
                };
                let switched = palette.map_key.as_ref() != Some(&map_key);
                palette.map_key = Some(map_key.clone());
                let thumbs = ref_ui.service();
                crate::map_edit::palette::refresh(
                    ui,
                    palette,
                    &doc_key,
                    &state.edit,
                    &state.clock,
                    schema,
                    &open.project,
                    source,
                    thumbs,
                    switched,
                );
                let title = map_layer_title(schema, &state.edit.active_layer);
                ui.set_panel_title(palette.panel, title);
            }
            if let Some(dock) = entity_list_dock.as_mut() {
                let switched = dock.map_key != map_key;
                if switched {
                    dock.map_key = map_key.clone();
                    dock.filter_text.clear();
                    dock.expanded.clear();
                    dock.selected_key = None;
                }
                if switched || dock.revision != revision {
                    let thumbs = ref_ui.service();
                    entity_list::refresh(ui, dock, &open.project, map, schema, thumbs);
                    dock.revision = revision;
                }
            }
            if let Some(dock) = properties_dock.as_mut() {
                let switched = dock.map_key != map_key;
                if switched {
                    dock.map_key = map_key.clone();
                }
                if switched || dock.revision != revision {
                    if properties::refresh(
                        ui,
                        dock,
                        map,
                        schema,
                        music_names,
                        &open.project,
                        &open.refs,
                        self.bitmaps.as_ref(),
                    ) {
                        rebuild_properties = true;
                    } else {
                        dock.revision = revision;
                    }
                }
            }
        }
        if rebuild_properties {
            self.rebuild_properties_dock(ui, &map_key, revision);
        }
        self.refresh_minimap_dock(ui, &map_key, revision);
        if self.activate_palette_tab {
            self.activate_palette_tab = false;
            if let Some(palette) = self.palette_dock.as_ref() {
                ui.activate_panel(palette.panel);
                self.map_dock_active = Some(crate::map_edit::palette::PALETTE_PANEL_ID.to_owned());
                self.persist_layout(ui);
            }
        } else if revealed && let Some(active) = self.map_dock_active.clone() {
            let panel = match active.as_str() {
                crate::map_edit::palette::PALETTE_PANEL_ID => {
                    self.palette_dock.as_ref().map(|dock| dock.panel)
                }
                crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID => {
                    self.entity_list_dock.as_ref().map(|dock| dock.panel)
                }
                crate::map_edit::properties::PROPERTIES_PANEL_ID => {
                    self.properties_dock.as_ref().map(|dock| dock.panel)
                }
                crate::map_edit::minimap::MINIMAP_PANEL_ID => {
                    self.minimap_dock.as_ref().map(|dock| dock.panel)
                }
                _ => None,
            };
            if let Some(panel) = panel
                && ui[host].is_panel_active(&active) != Some(true)
            {
                ui.activate_panel(panel);
            }
        }
    }

    /// Updates only the minimap view frame while panning (the base image is cached).
    fn refresh_minimap_frame(&mut self, ui: &mut Ui<Msg>) {
        let Some(map_key) = self.current_map_key(ui) else {
            return;
        };
        let show = self
            .documents
            .iter()
            .find(|document| document.key == DocKey::Map(map_key.clone()))
            .and_then(|document| document.map.as_ref())
            .is_some_and(|map| map.show_minimap && map.is_panning());
        if !show {
            return;
        }
        let revision = self
            .open
            .as_ref()
            .map(|open| open.project.revision())
            .unwrap_or(0);
        self.refresh_minimap_dock(ui, &map_key, revision);
    }

    /// Shows or hides the minimap dock for the active map and requests a
    /// throttled redraw when its map/view signature changed.
    fn refresh_minimap_dock(&mut self, ui: &mut Ui<Msg>, map_key: &Key, revision: u64) {
        let show = self
            .documents
            .iter()
            .find(|document| document.key == DocKey::Map(map_key.clone()))
            .and_then(|document| document.map.as_ref())
            .is_some_and(|map| map.show_minimap);
        if !show {
            return;
        }
        let minimap_id = crate::map_edit::minimap::MINIMAP_PANEL_ID;
        if ui[self.dock].is_panel_closed(minimap_id) == Some(true)
            || ui[self.dock].is_panel_hidden(minimap_id) == Some(true)
        {
            return;
        }
        if self.minimap_dock.is_none() {
            return;
        }
        if let Some(dock) = self.minimap_dock.as_mut()
            && dock.map_key.as_ref() != Some(map_key)
        {
            dock.map_key = Some(map_key.clone());
            dock.last_signature = None;
            dock.last_draw = None;
            dock.pending_signature = None;
        }
        let App {
            open,
            bitmaps,
            documents,
            minimap_dock,
            ..
        } = self;
        let Some(open) = open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(map_key) else {
            return;
        };
        let Some(source) = bitmaps.as_ref() else {
            return;
        };
        let Some(view) = documents
            .iter()
            .find(|document| document.key == DocKey::Map(map_key.clone()))
            .and_then(|document| document.map.as_ref())
        else {
            return;
        };
        let Some(dock) = minimap_dock.as_mut() else {
            return;
        };
        crate::map_edit::minimap::request_refresh(
            ui, dock, map_key, map, schema, view, revision, source,
        );
    }

    /// The user selected a layer (or eye-dropped content): bring the
    /// Palette / Properties tab to the front in the map dock group.
    pub(crate) fn request_palette_tab(&mut self) {
        self.activate_palette_tab = true;
    }

    /// Rebuilds one open map document's scene and status after a map edit.
    /// Advances animated tile thumbnails in the palette dock for the active map.
    fn update_map_palette_animation(&mut self, ui: &mut Ui<Msg>, map_key: &Key) {
        let App {
            open,
            bitmaps,
            documents,
            palette_dock,
            ..
        } = self;
        let Some(open) = open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(source) = bitmaps.as_ref() else {
            return;
        };
        let Some(palette) = palette_dock.as_mut() else {
            return;
        };
        let doc_key = DocKey::Map(map_key.clone());
        let Some(state) = documents
            .iter()
            .find(|document| document.key == doc_key)
            .and_then(|document| document.map.as_ref())
        else {
            return;
        };
        if state.animate {
            crate::map_edit::palette::update_animation(
                ui,
                palette,
                &state.edit,
                &state.clock,
                schema,
                source,
            );
        }
    }

    /// Rebuilds one open map document's scene and status after a map edit.
    fn refresh_map_document(&mut self, ui: &mut Ui<Msg>, doc: &DocKey) {
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == doc)
        else {
            return;
        };
        let DocKey::Map(map_key) = &self.documents[index].key else {
            return;
        };
        let map_key = map_key.clone();
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(source) = self.bitmaps.as_ref() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(&map_key) else {
            return;
        };
        let Some(state) = self.documents[index].map.as_mut() else {
            return;
        };
        map_doc::refresh(ui, state, map, &open.project, source);
    }

    pub(crate) fn refresh_grid_for_doc(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        path: &FieldPath,
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == key)
        else {
            return;
        };
        if let Some(editor) = document.editor.as_mut() {
            record_editor::refresh_grid_field(
                ui,
                editor,
                &open.project,
                path,
                self.ref_ui.service(),
            );
        }
    }

    pub(crate) fn execute_command(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        command: Command,
        coalesce: bool,
    ) -> Result<(), String> {
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == key)
        else {
            return Err("Document is not open".to_owned());
        };
        let command = {
            let Some(open) = self.open.as_ref() else {
                return Err("No project open".to_owned());
            };
            wrap_missing_attached_creation(&open.project, command)
        };
        let changed = command.target().cloned().or_else(|| {
            command
                .map_target()
                .map(|key| RecordRef::new("maps".to_owned(), key.clone()))
        });
        let mut command = command;
        {
            let Some(open) = self.open.as_ref() else {
                return Err("No project open".to_owned());
            };
            command
                .validate(&open.project)
                .map_err(|error| format!("Invalid value: {error}"))?;
            command
                .capture_gfx_layers(&open.project)
                .map_err(|error| format!("Edit failed: {error}"))?;
        }
        let is_gfx = matches!(
            key,
            DocKey::Gfx(_) | DocKey::GfxSheet { .. } | DocKey::GfxPaint { .. }
        );
        let gfx_effects = is_gfx.then(|| command_effects(&command, true));
        let changed_record_set = command_changes_record_set(&command);
        let Some(applied) = self.edit_project(|project, refs| command.apply(project, refs)) else {
            return Err("No project open".to_owned());
        };
        applied.map_err(|error| format!("Edit failed: {error}"))?;
        let sets_formula = matches!(command, Command::SetFormula { .. });
        let doc_key = self.documents[index].key.clone();
        {
            let document = &mut self.documents[index];
            document.undo.push(command, coalesce);
            document.dirty = !document.undo.is_clean_at(document.save_point);
            let panel = document.panel;
            let dirty = document.dirty;
            ui.set_panel_dirty(panel, dirty);
        }
        if let Some(effects) = gfx_effects {
            self.apply_gfx_effects(ui, &effects);
            return Ok(());
        }
        if changed_record_set {
            self.refresh_project_tree_model(ui);
        }
        if matches!(doc_key, DocKey::Map(_)) {
            self.refresh_map_document(ui, &doc_key);
            if let Some(index) = self
                .documents
                .iter()
                .position(|document| document.key == doc_key)
            {
                self.refresh_map_after_change(ui, index, false);
            }
        }
        self.refresh_commands(ui);
        self.sync_caption(ui);
        if let Some(changed) = changed {
            self.schedule_validation(ui, Some(changed), false);
        }
        if sets_formula {
            self.refresh_open_record_editors(ui);
        }
        self.refresh_doc_name_and_tree(ui, &doc_key);
        Ok(())
    }

    /// Rebuilds the Project tree model after a document command creates or
    /// removes records outside the current record row.
    pub(crate) fn refresh_project_tree_model(&mut self, ui: &mut Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let model =
            crate::shell::project_tree::build_model_for_app(&open.project, self.bitmaps.as_ref());
        self.tree.update_model(ui, &mut self.project_tree, model);
    }

    /// Refreshes the tree row caption/icon and document tab title after an
    /// in-document edit named a record or map (for example the Name field).
    fn refresh_doc_name_and_tree(&mut self, ui: &mut Ui<Msg>, doc_key: &DocKey) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        match doc_key {
            DocKey::Record { table, key } => {
                self.tree
                    .refresh_record_row(ui, &mut self.project_tree, &project, table, key);
            }
            DocKey::Map(key) => {
                self.tree
                    .refresh_map_row(ui, &mut self.project_tree, &project, key);
            }
            _ => {}
        }
        if let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == doc_key)
        {
            let title = document_title(Some(&project), doc_key);
            let panel = self.documents[index].panel;
            ui.set_panel_title(panel, title);
        }
        self.refresh_window_menu(ui);
    }

    /// Applies one edited grid cell through the checked path, including the
    /// slot coupling rule (setting an item in an empty slot sets amount 1 and
    /// clearing the item clears the amount) in the same undo step.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_grid_cell_checked(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        list_path: &FieldPath,
        row: usize,
        col: usize,
        new: Value,
        coalesce: bool,
    ) -> Result<(), String> {
        self.apply_grid_cell_checked_with_prefix(
            ui,
            key,
            list_path,
            row,
            col,
            new,
            coalesce,
            Vec::new(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn apply_grid_cell_checked_with_prefix(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        list_path: &FieldPath,
        row: usize,
        col: usize,
        new: Value,
        coalesce: bool,
        prefix: Vec<Command>,
    ) -> Result<(), String> {
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == key)
        else {
            return Err("Document is not open".to_owned());
        };
        let Some(open) = self.open.as_ref() else {
            return Err("No project open".to_owned());
        };
        let Some(editor) = self.documents[index].editor.as_ref() else {
            return Err("Not a record editor".to_owned());
        };
        let target = editor.target.clone();
        let Some(spec) = editor
            .grids
            .get(list_path)
            .and_then(|grid| grid.columns.get(col))
            .cloned()
        else {
            return Err("The grid cell no longer exists".to_owned());
        };
        let cell_path = spec.cell_path(list_path, row);
        let old = edit::value_at_editor(&open.project, &target, &cell_path)
            .map_err(|error| format!("Edit failed: {error}"))?;
        if old == new {
            return Ok(());
        }
        let mut commands = prefix;
        let dependents =
            edit::polymorphic_dependent_changes(&open.project, &target, &cell_path, &new);
        commands.push(Command::SetValue {
            target: target.clone(),
            path: cell_path,
            old: old.clone(),
            new: new.clone(),
        });
        for (dependent_path, dependent_new) in dependents {
            let Ok(dependent_old) = edit::value_at_editor(&open.project, &target, &dependent_path)
            else {
                continue;
            };
            if dependent_old == dependent_new {
                continue;
            }
            commands.push(Command::SetValue {
                target: target.clone(),
                path: dependent_path,
                old: dependent_old,
                new: dependent_new,
            });
        }
        if let Some(slot) = &spec.slot
            && slot.is_item
            && let Some(amount_steps) = slot.amount_path()
        {
            let amount_path = record_editor::path_for_row_steps(list_path, row, &amount_steps);
            let old_amount_value = edit::value_at_editor(&open.project, &target, &amount_path)
                .unwrap_or(Value::Int(0));
            let old_amount = match &old_amount_value {
                Value::Int(number) => *number,
                _ => 0,
            };
            let (min, max) = record_editor::slot_amount_bounds(slot);
            if let Some(desired) =
                record_editor::slot_amount_after_item_change(Some(&old), &new, old_amount, min, max)
            {
                commands.push(Command::SetValue {
                    target: target.clone(),
                    path: amount_path,
                    old: old_amount_value,
                    new: Value::Int(desired),
                });
            }
        }
        let command = if commands.len() == 1 {
            commands.pop().unwrap_or(Command::Composite(Vec::new()))
        } else {
            Command::Composite(commands)
        };
        self.execute_command(ui, key, command, coalesce)
    }

    pub(crate) fn apply_new_value(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        path: FieldPath,
        new: Value,
        coalesce: bool,
    ) -> bool {
        self.apply_new_value_with_prefix(ui, key, path, new, coalesce, Vec::new())
    }

    pub(crate) fn apply_new_value_with_prefix(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        path: FieldPath,
        new: Value,
        coalesce: bool,
        prefix: Vec<Command>,
    ) -> bool {
        let result = self.apply_new_value_checked_with_prefix(ui, key, path, new, coalesce, prefix);
        match result {
            Ok(_) => {
                self.refresh_fields_for_doc(ui, key);
                true
            }
            Err(message) => {
                status::set_message(ui, self.status, message);
                self.refresh_fields_for_doc(ui, key);
                false
            }
        }
    }

    /// Applies one value change without refreshing the widgets, returning the
    /// validation or edit error so field/grid handlers can keep the typed value
    /// and show the reason inline.
    fn apply_new_value_checked(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        path: FieldPath,
        new: Value,
        coalesce: bool,
    ) -> Result<Vec<FieldPath>, String> {
        self.apply_new_value_checked_with_prefix(ui, key, path, new, coalesce, Vec::new())
    }

    fn apply_new_value_checked_with_prefix(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &DocKey,
        path: FieldPath,
        new: Value,
        coalesce: bool,
        prefix: Vec<Command>,
    ) -> Result<Vec<FieldPath>, String> {
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == key)
        else {
            return Err("Document is not open".to_owned());
        };
        let Some(open) = self.open.as_ref() else {
            return Err("No project open".to_owned());
        };
        let Some(editor) = self.documents[index].editor.as_ref() else {
            return Err("Not a record editor".to_owned());
        };
        let target = editor.target.clone();
        let old = edit::value_at_editor(&open.project, &target, &path)
            .map_err(|error| format!("Edit failed: {error}"))?;
        if old == new {
            return Ok(Vec::new());
        }
        let mut commands = prefix;
        let mut changed_paths = vec![path.clone()];
        let dependents = edit::polymorphic_dependent_changes(&open.project, &target, &path, &new);
        commands.push(Command::SetValue {
            target: target.clone(),
            path: path.clone(),
            old,
            new,
        });
        for (dependent_path, dependent_new) in dependents {
            let Ok(dependent_old) = edit::value_at_editor(&open.project, &target, &dependent_path)
            else {
                continue;
            };
            if dependent_old == dependent_new {
                continue;
            }
            commands.push(Command::SetValue {
                target: target.clone(),
                path: dependent_path.clone(),
                old: dependent_old,
                new: dependent_new,
            });
            changed_paths.push(dependent_path);
        }
        let command = if commands.len() == 1 {
            commands.pop().unwrap_or(Command::Composite(Vec::new()))
        } else {
            Command::Composite(commands)
        };
        self.execute_command(ui, key, command, coalesce)?;
        Ok(changed_paths)
    }

    /// Sets or clears a field's inline validation message, keeping any typed
    /// invalid text in its widget.
    fn set_record_field_error(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        path: &FieldPath,
        message: Option<String>,
    ) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(editor) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_mut())
        else {
            return;
        };
        record_editor::set_field_error(ui, editor, &project, path, message);
    }

    fn set_grid_cell_error(
        &mut self,
        doc: &DocKey,
        path: &FieldPath,
        row: usize,
        col: usize,
        text: String,
        message: String,
    ) {
        if let Some(editor) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_mut())
        {
            record_editor::set_grid_cell_error(editor, path, row, col, text, message);
        }
    }

    fn clear_grid_cell_error(&mut self, doc: &DocKey, path: &FieldPath, row: usize, col: usize) {
        if let Some(editor) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_mut())
        {
            record_editor::clear_grid_cell_error(editor, path, row, col);
        }
    }

    /// Applies a scalar field's value through the checked path, showing an inline
    /// error and keeping the typed text when it is refused.
    fn apply_field_value(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        path: FieldPath,
        new: Value,
        coalesce: bool,
    ) -> bool {
        match self.apply_new_value_checked(ui, doc, path.clone(), new, coalesce) {
            Ok(mut changed_paths) => {
                self.set_record_field_error(ui, doc, &path, None);
                if changed_paths.is_empty() {
                    changed_paths.push(path);
                }
                let target = self
                    .documents
                    .iter()
                    .find(|document| &document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .map(|editor| editor.target.clone());
                if let Some(target) = target {
                    self.note_targeted_refresh(TargetedRefresh::RecordField {
                        doc: doc.clone(),
                        target,
                        paths: changed_paths,
                    });
                }
                true
            }
            Err(message) => {
                let inline = message
                    .strip_prefix("Invalid value: ")
                    .unwrap_or(&message)
                    .to_owned();
                self.set_record_field_error(ui, doc, &path, Some(inline));
                status::set_message(ui, self.status, message);
                false
            }
        }
    }

    /// Commits the focused control's pending edit (spin box text, open grid
    /// cell, etc.) exactly as leaving it would, without moving focus, caret or
    /// selection, and processes the resulting message before a shortcut action
    /// continues. Returns false when the focused field still holds invalid text.
    /// Callers that save, build or export also call `block_save_if_invalid`.
    pub(crate) fn commit_focused_edit(&mut self, ui: &mut Ui<Msg>) -> bool {
        let committed = ui.commit_focused_edit();
        loop {
            let pending = ui.take_pending_messages();
            if pending.is_empty() {
                break;
            }
            for message in pending {
                self.update(message, ui);
            }
        }
        committed && self.focused_invalid_input(ui).is_none()
    }

    /// The focused field or grid cell holding invalid typed text, if any.
    fn focused_invalid_input(&self, ui: &Ui<Msg>) -> Option<FocusedInvalid> {
        let focused = ui.focused()?;
        for document in &self.documents {
            let Some(editor) = document.editor.as_ref() else {
                continue;
            };
            for (path, binding) in &editor.fields {
                if binding_focus_id(binding) == focused && editor.field_errors.contains_key(path) {
                    return Some(FocusedInvalid::Field {
                        doc: document.key.clone(),
                        path: path.clone(),
                        target: editor.target.clone(),
                    });
                }
            }
            for (path, grid) in &editor.grids {
                if grid.grid.id() != focused {
                    continue;
                }
                let errors = grid.errors.borrow();
                if errors.is_empty() {
                    continue;
                }
                let cell = ui[grid.grid]
                    .caret()
                    .filter(|cell| errors.contains_key(cell))
                    .or_else(|| errors.keys().next().copied());
                if let Some((row, col)) = cell {
                    let column_label = grid
                        .columns
                        .get(col)
                        .map(|column| column.label.clone())
                        .unwrap_or_else(|| "Cell".to_owned());
                    return Some(FocusedInvalid::GridCell {
                        doc: document.key.clone(),
                        path: path.clone(),
                        row,
                        col,
                        target: editor.target.clone(),
                        column_label,
                    });
                }
            }
        }
        None
    }

    /// Restores the focused invalid field to its stored valid text and returns a
    /// plain subject for the status bar ("HP of Goat").
    fn restore_focused_invalid_field(
        &mut self,
        ui: &mut Ui<Msg>,
        invalid: &FocusedInvalid,
    ) -> String {
        let project = self.open.as_ref().map(|open| open.project.clone());
        let project_ref = project.as_deref();
        match invalid {
            FocusedInvalid::Field { doc, path, target } => {
                self.set_record_field_error(ui, doc, path, None);
                self.refresh_field_for_doc(ui, doc, path);
                let field = crate::display::field_path_label(
                    project_ref.and_then(|project| project.schema(&target.table)),
                    path.as_str(),
                );
                let name = crate::display::record_name_opt(project_ref, &target.table, &target.key);
                format!("{field} of {name}")
            }
            FocusedInvalid::GridCell {
                doc,
                path,
                row,
                col,
                target,
                column_label,
            } => {
                self.clear_grid_cell_error(doc, path, *row, *col);
                self.refresh_grid_for_doc(ui, doc, path);
                let name = crate::display::record_name_opt(project_ref, &target.table, &target.key);
                format!("{column_label} of {name}")
            }
        }
    }

    /// Blocks saving, building and exporting while any open record form holds
    /// invalid input, activating that document and focusing its first invalid
    /// field or cell.
    pub(crate) fn block_save_if_invalid(&mut self, ui: &mut Ui<Msg>) -> bool {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return false;
        };
        let Some(index) = self.documents.iter().position(|document| {
            document
                .editor
                .as_ref()
                .is_some_and(record_editor::has_invalid_input)
        }) else {
            return false;
        };
        let panel = self.documents[index].panel;
        ui.activate_panel(panel);
        ui.relayout(self.form);
        if let Some(editor) = self.documents[index].editor.as_mut() {
            record_editor::focus_first_invalid(ui, editor, &project);
        }
        status::set_message(
            ui,
            self.status,
            "Fix the highlighted invalid value to continue",
        );
        true
    }

    /// Applies a project-wide command on the project undo stack, refreshing
    /// open documents and the tree afterwards.
    pub(crate) fn execute_project_command(
        &mut self,
        ui: &mut Ui<Msg>,
        command: Command,
    ) -> Result<Option<String>, String> {
        self.execute_project_command_coalesced(ui, command, false)
    }

    pub(crate) fn execute_project_command_coalesced(
        &mut self,
        ui: &mut Ui<Msg>,
        command: Command,
        coalesce: bool,
    ) -> Result<Option<String>, String> {
        let mut command = command;
        {
            let Some(open) = self.open.as_ref() else {
                return Err("No project open".to_owned());
            };
            command
                .validate(&open.project)
                .map_err(|error| format!("Invalid value: {error}"))?;
            command
                .capture_gfx_layers(&open.project)
                .map_err(|error| format!("Edit failed: {error}"))?;
        }
        let effects = command_effects(&command, true);
        let Some(applied) = self.edit_project(|project, refs| command.apply(project, refs)) else {
            return Err("No project open".to_owned());
        };
        applied.map_err(|error| format!("Edit failed: {error}"))?;
        self.project_undo.push(command, coalesce);
        let notice = self.apply_project_effects(ui, &effects);
        Ok(notice)
    }

    pub(crate) fn active_document_key(&self, ui: &Ui<Msg>) -> Option<DocKey> {
        let active = ui[self.dock].active_document_id().map(str::to_owned)?;
        self.documents
            .iter()
            .find(|document| document.open && document.key.panel_id() == active)
            .map(|document| document.key.clone())
    }

    /// The focused record editor's list grid, if any.
    pub(crate) fn focused_record_grid(&self, ui: &Ui<Msg>) -> Option<RecordGridContext> {
        let open = self.open.as_ref()?;
        for document in &self.documents {
            let Some(editor) = document.editor.as_ref() else {
                continue;
            };
            for (path, grid) in &editor.grids {
                if !ui.has_focus(grid.grid) {
                    continue;
                }
                let rows = match edit::value_at(&open.project, &editor.target, path) {
                    Ok(Value::List(rows)) => rows,
                    _ => Vec::new(),
                };
                return Some(RecordGridContext {
                    doc_key: document.key.clone(),
                    path: path.clone(),
                    grid: grid.grid,
                    target: editor.target.clone(),
                    rows,
                    columns: grid.columns.clone(),
                    item_fields: grid.item_fields.clone(),
                    fixed_len: grid.fixed_len,
                    schema_table: grid.schema_table.clone(),
                });
            }
        }
        None
    }

    fn focused_strings_grid(&self, ui: &Ui<Msg>) -> Option<StringsGridContext> {
        for document in &self.documents {
            let Some(strings) = document.strings.as_ref() else {
                continue;
            };
            if !ui.has_focus(strings.grid) {
                continue;
            }
            return Some(StringsGridContext {
                doc_key: document.key.clone(),
                grid: strings.grid,
                mode: strings.mode.clone(),
                visible: strings.visible.clone(),
                read_only: strings.read_only,
                indexed: strings.indexed,
            });
        }
        None
    }

    pub(crate) fn record_grid_selected_rows(
        &self,
        ui: &Ui<Msg>,
        ctx: &RecordGridContext,
    ) -> Option<(usize, usize)> {
        let ((r0, _), (r1, _)) = ui[ctx.grid].selection()?;
        if ctx.rows.is_empty() || r0 >= ctx.rows.len() {
            return None;
        }
        Some((r0, r1.min(ctx.rows.len() - 1)))
    }

    pub(crate) fn clear_grid_errors_for(&mut self, doc: &DocKey, path: &FieldPath) {
        if let Some(editor) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_mut())
        {
            record_editor::clear_grid_errors(editor, path);
        }
    }

    pub(crate) fn clear_grid_cell_error_for(
        &mut self,
        doc: &DocKey,
        path: &FieldPath,
        row: usize,
        col: usize,
    ) {
        if let Some(editor) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_mut())
        {
            record_editor::clear_grid_cell_error(editor, path, row, col);
        }
    }

    fn strings_grid_selected_visual(
        &self,
        ui: &Ui<Msg>,
        ctx: &StringsGridContext,
    ) -> Option<(usize, usize)> {
        let ((r0, _), (r1, _)) = ui[ctx.grid].selection()?;
        if ctx.visible.is_empty() || r0 >= ctx.visible.len() {
            return None;
        }
        Some((r0, r1.min(ctx.visible.len() - 1)))
    }

    fn strings_grid_copy(
        &mut self,
        ui: &mut Ui<Msg>,
        ctx: &StringsGridContext,
        r0: usize,
        r1: usize,
    ) -> bool {
        if r0 > r1 || r1 >= ctx.visible.len() || r1 >= ui[ctx.grid].rows() {
            return false;
        }
        let col_count = ui[ctx.grid].columns().len();
        let rows: Vec<Vec<String>> = (r0..=r1)
            .map(|row| {
                (0..col_count)
                    .map(|col| ui[ctx.grid].cell(row, col))
                    .collect()
            })
            .collect();
        let count = rows.len();
        let text = if matches!(
            ctx.mode,
            crate::strings_doc::StringsMode::Lines | crate::strings_doc::StringsMode::List { .. }
        ) && col_count == 2
        {
            rows.iter()
                .map(|row| row.get(1).cloned().unwrap_or_default())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            rows.iter()
                .map(|row| row.join("\t"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        ui.set_clipboard_text(text.clone());
        self.grid_clipboard = Some(GridClipboard::StringRows { rows, text });
        status::set_message(
            ui,
            self.status,
            format!("Copied {count} row{}", if count == 1 { "" } else { "s" }),
        );
        true
    }

    fn strings_grid_delete(
        &mut self,
        ui: &mut Ui<Msg>,
        ctx: &StringsGridContext,
        r0: usize,
        r1: usize,
    ) -> bool {
        if ctx.read_only {
            status::set_message(ui, self.status, "Delete is not available for this document");
            return false;
        }
        let mut actual: Vec<usize> = (r0..=r1)
            .filter_map(|row| ctx.visible.get(row).copied())
            .collect();
        if actual.is_empty() {
            return false;
        }
        actual.sort_unstable();
        actual.dedup();
        if ctx.indexed {
            self.clear_strings_rows(ui, ctx.doc_key.clone(), actual);
            return true;
        }
        if !matches!(
            ctx.mode,
            crate::strings_doc::StringsMode::Lines | crate::strings_doc::StringsMode::List { .. }
        ) {
            status::set_message(ui, self.status, "Delete is not available for this document");
            return false;
        }
        self.edit_strings_entries(
            ui,
            ctx.doc_key.clone(),
            false,
            move |entries, mode| {
                let label = if matches!(mode, crate::strings_doc::StringsMode::List { .. }) {
                    "word"
                } else {
                    "line"
                };
                let mut removed = 0usize;
                let mut next: Option<usize> = None;
                for index in actual.iter().rev() {
                    if *index < entries.len() {
                        entries.remove(*index);
                        removed += 1;
                        let candidate = (*index).min(entries.len().saturating_sub(1));
                        if !entries.is_empty() {
                            next = Some(match next {
                                Some(existing) => existing.min(candidate),
                                None => candidate,
                            });
                        }
                    }
                }
                if removed == 0 {
                    return Err(format!("Select a {label} to delete"));
                }
                Ok((
                    next,
                    format!(
                        "Deleted {removed} {label}{}",
                        if removed == 1 { "" } else { "s" }
                    ),
                ))
            },
            "Delete is not available for this document",
        );
        true
    }

    fn strings_grid_paste(&mut self, ui: &mut Ui<Msg>, ctx: &StringsGridContext) -> bool {
        if ctx.read_only {
            status::set_message(ui, self.status, "This generated file is read-only");
            return true;
        }
        let clipboard_text = ui.clipboard_text().to_owned();
        if clipboard_text.is_empty() {
            return false;
        }
        if ctx.indexed && matches!(ctx.mode, crate::strings_doc::StringsMode::Lines) {
            let lines: Vec<String> = match &self.grid_clipboard {
                Some(GridClipboard::StringRows { rows, text: copied })
                    if copied == &clipboard_text =>
                {
                    rows.iter()
                        .map(|row| row.get(1).cloned().unwrap_or_default())
                        .collect()
                }
                _ => external_clipboard_lines(&clipboard_text),
            };
            if lines.is_empty() {
                return true;
            }
            let Some((start_visual, _)) = self.strings_grid_selected_visual(ui, ctx) else {
                status::set_message(ui, self.status, "Select a line first");
                return true;
            };
            let count = lines.len();
            let target_rows: Vec<usize> = ctx
                .visible
                .iter()
                .skip(start_visual)
                .take(count)
                .copied()
                .collect();
            if target_rows.len() < count {
                status::set_message(
                    ui,
                    self.status,
                    "The pasted block does not fit: it would add lines and shift the line numbers. Use Add at End instead. Nothing was changed.",
                );
                return true;
            }
            let noun = if count == 1 { "" } else { "s" };
            let first_row = target_rows[0];
            self.edit_strings_entries(
                ui,
                ctx.doc_key.clone(),
                false,
                move |entries, _mode| {
                    let mut changed = false;
                    for (row_index, line) in target_rows.iter().zip(lines.iter()) {
                        let Some(slot) = entries.get_mut(*row_index) else {
                            return Err(
                                "The pasted block does not fit in the table, so nothing was changed."
                                    .to_owned(),
                            );
                        };
                        if *slot != *line {
                            *slot = line.clone();
                            changed = true;
                        }
                    }
                    if !changed {
                        return Err("The pasted text is the same as the selected lines".to_owned());
                    }
                    Ok((Some(first_row), format!("Pasted {count} line{noun}")))
                },
                "Paste is not available for this document",
            );
            return true;
        }
        if matches!(
            ctx.mode,
            crate::strings_doc::StringsMode::Lines | crate::strings_doc::StringsMode::List { .. }
        ) {
            let lines: Vec<String> = match &self.grid_clipboard {
                Some(GridClipboard::StringRows { rows, text: copied })
                    if copied == &clipboard_text =>
                {
                    rows.iter()
                        .map(|row| row.get(1).cloned().unwrap_or_default())
                        .collect()
                }
                _ => external_clipboard_lines(&clipboard_text),
            };
            if lines.is_empty() {
                return false;
            }
            let actual_selected = self
                .strings_grid_selected_visual(ui, ctx)
                .and_then(|(r0, _)| ctx.visible.get(r0).copied());
            let count = lines.len();
            self.edit_strings_entries(
                ui,
                ctx.doc_key.clone(),
                true,
                move |entries, mode| {
                    let label = if matches!(mode, crate::strings_doc::StringsMode::List { .. }) {
                        "word"
                    } else {
                        "line"
                    };
                    let at = actual_selected
                        .map(|index| (index + 1).min(entries.len()))
                        .unwrap_or(entries.len());
                    for (offset, line) in lines.iter().enumerate() {
                        entries.insert(at + offset, line.clone());
                    }
                    Ok((
                        Some(at.min(entries.len().saturating_sub(1))),
                        format!(
                            "Pasted {count} {label}{}",
                            if count == 1 { "" } else { "s" }
                        ),
                    ))
                },
                "Paste is not available for this document",
            );
            return true;
        }
        let Some(((_, c0), _)) = ui[ctx.grid].selection() else {
            status::set_message(ui, self.status, "Select a cell first");
            return true;
        };
        let Some((start_visual, _)) = self.strings_grid_selected_visual(ui, ctx) else {
            status::set_message(ui, self.status, "Select a cell first");
            return true;
        };
        let internal = matches!(
            &self.grid_clipboard,
            Some(GridClipboard::StringRows { text, .. }) if *text == clipboard_text
        );
        let (start_col, block) = if internal {
            let columns = ui[ctx.grid].columns().len();
            let editable = columns.saturating_sub(1);
            let rows = match &self.grid_clipboard {
                Some(GridClipboard::StringRows { rows, .. }) => rows,
                _ => unreachable!("checked internal clipboard"),
            };
            let block: Vec<Vec<String>> = rows
                .iter()
                .map(|row| {
                    (1..=editable)
                        .map(|col| row.get(col).cloned().unwrap_or_default())
                        .collect()
                })
                .collect();
            (1, block)
        } else {
            let block: Vec<Vec<String>> = external_clipboard_lines(&clipboard_text)
                .into_iter()
                .map(|line| line.split('\t').map(str::to_owned).collect())
                .collect();
            (c0.max(1), block)
        };
        let target_rows: Vec<usize> = ctx
            .visible
            .iter()
            .skip(start_visual)
            .take(block.len())
            .copied()
            .collect();
        if target_rows.len() < block.len() {
            status::set_message(
                ui,
                self.status,
                "The pasted block does not fit in the table, so nothing was changed.",
            );
            return true;
        }
        self.paste_strings_group_block(ui, ctx.doc_key.clone(), target_rows, start_col, block);
        true
    }

    fn handle_edit_clipboard(&mut self, ui: &mut Ui<Msg>, action: EditAction) {
        if ui.perform_edit_action(action) {
            self.refresh_commands(ui);
            return;
        }
        if action == EditAction::SelectAll && ui.focused_has_caret() {
            self.refresh_commands(ui);
            return;
        }
        if let Some(key) = self.active_document_key(ui)
            && matches!(key, DocKey::GuiScreen(_))
        {
            let tool = match action {
                EditAction::Cut => Some(crate::msg::GuiToolAction::Cut),
                EditAction::Copy => Some(crate::msg::GuiToolAction::Copy),
                EditAction::Paste => Some(crate::msg::GuiToolAction::Paste),
                EditAction::Delete => Some(crate::msg::GuiToolAction::Delete),
                EditAction::SelectAll => {
                    crate::gui_doc::select_all_parts(self, ui, &key);
                    self.refresh_commands(ui);
                    return;
                }
            };
            if let Some(action) = tool {
                crate::gui_doc::tool_action(self, ui, &key, action);
            }
            self.refresh_commands(ui);
            return;
        }
        if let Some(ctx) = self.focused_record_grid(ui) {
            if ui[ctx.grid].editing().is_some() {
                // Editing keys belong to the open cell editor; never run a
                // row command on the grid underneath it.
                self.refresh_commands(ui);
                return;
            }
            match action {
                EditAction::Copy => {
                    crate::editor::grid_ops::copy_selected_cells(self, ui, &ctx);
                }
                EditAction::Cut => {
                    crate::editor::grid_ops::cut_selected_rows(self, ui, &ctx);
                }
                EditAction::Paste => {
                    crate::editor::grid_ops::paste_from_clipboard(self, ui, &ctx);
                }
                EditAction::Delete => {
                    crate::editor::grid_ops::delete_selected_rows(self, ui, &ctx);
                }
                EditAction::SelectAll => {}
            }
            self.refresh_commands(ui);
            return;
        }
        if let Some(ctx) = self.focused_strings_grid(ui) {
            if ui[ctx.grid].editing().is_some() {
                self.refresh_commands(ui);
                return;
            }
            let selected = self.strings_grid_selected_visual(ui, &ctx);
            match action {
                EditAction::Copy => {
                    if let Some((r0, r1)) = selected {
                        self.strings_grid_copy(ui, &ctx, r0, r1);
                    }
                }
                EditAction::Cut => {
                    if let Some((r0, r1)) = selected {
                        let copied = self.strings_grid_copy(ui, &ctx, r0, r1);
                        if copied {
                            self.strings_grid_delete(ui, &ctx, r0, r1);
                        }
                    }
                }
                EditAction::Paste => {
                    self.strings_grid_paste(ui, &ctx);
                }
                EditAction::Delete => {
                    if let Some((r0, r1)) = selected {
                        self.strings_grid_delete(ui, &ctx, r0, r1);
                    }
                }
                EditAction::SelectAll => {}
            }
            self.refresh_commands(ui);
            return;
        }
        if let Some(doc @ DocKey::GfxPaint { .. }) = self.active_document_key(ui) {
            let paint_action = match action {
                EditAction::Cut => Some(PaintAction::CutSelection),
                EditAction::Copy => Some(PaintAction::CopySelection),
                EditAction::Paste => Some(PaintAction::Paste),
                EditAction::Delete => Some(PaintAction::DeleteSelection),
                EditAction::SelectAll => Some(PaintAction::SelectAll),
            };
            if let Some(paint_action) = paint_action {
                self.handle_paint_message(
                    ui,
                    PaintMsg::Action {
                        doc,
                        action: paint_action,
                    },
                );
            }
            self.refresh_commands(ui);
            return;
        }
        if let Some(doc @ DocKey::Gfx(_)) = self.active_document_key(ui) {
            let gfx_action = match action {
                EditAction::Copy => Some(crate::msg::GfxResourceAction::CopyPicture),
                EditAction::Paste => Some(crate::msg::GfxResourceAction::PastePicture),
                _ => None,
            };
            if let Some(gfx_action) = gfx_action {
                self.handle_gfx_resource_action(ui, &doc, gfx_action);
            }
            self.refresh_commands(ui);
            return;
        }
        let Some(doc @ DocKey::Map(_)) = self.active_document_key(ui) else {
            return;
        };
        let edit = match action {
            EditAction::Cut => crate::map_edit::MapEditMsg::CutSelection,
            EditAction::Copy => crate::map_edit::MapEditMsg::CopySelection,
            EditAction::Paste => crate::map_edit::MapEditMsg::PasteClipboard,
            EditAction::Delete => crate::map_edit::MapEditMsg::DeleteSelection,
            EditAction::SelectAll => crate::map_edit::MapEditMsg::SelectAll,
        };
        crate::map_edit::handle_edit(self, ui, &doc, edit);
        self.refresh_commands(ui);
    }

    fn handle_select_none(&mut self, ui: &mut Ui<Msg>) {
        if let Some(key) = self.active_document_key(ui)
            && matches!(key, DocKey::GuiScreen(_))
        {
            crate::gui_doc::select_part(self, ui, &key, None);
            self.refresh_commands(ui);
            return;
        }
        if let Some(ctx) = self.focused_record_grid(ui) {
            ui[ctx.grid].select(None);
        } else if let Some(ctx) = self.focused_strings_grid(ui) {
            ui[ctx.grid].select(None);
        } else if let Some(doc @ DocKey::GfxPaint { .. }) = self.active_document_key(ui) {
            self.handle_paint_message(
                ui,
                PaintMsg::Action {
                    doc,
                    action: PaintAction::ClearSelection,
                },
            );
        } else if let Some(doc @ DocKey::Map(_)) = self.active_document_key(ui) {
            crate::map_edit::handle_edit(
                self,
                ui,
                &doc,
                crate::map_edit::MapEditMsg::ClearSelection,
            );
        }
        self.refresh_commands(ui);
    }

    fn build_record_editor_on(
        &self,
        ui: &mut Ui<Msg>,
        root: Handle<Panel>,
        key: &DocKey,
        target: &RecordRef,
        project: &Project,
        refs: &RefIndex,
    ) -> record_editor::RecordEditor {
        let mut editor = record_editor::build_record_editor(
            ui,
            root,
            key,
            target,
            project,
            refs,
            self.ref_ui.service(),
            self.bitmaps.as_ref(),
        );
        if let Some(project_key) = self.current_project_key.as_deref() {
            let widths = self.settings.grid_columns_for(project_key);
            record_editor::apply_saved_grid_widths(ui, &mut editor, &widths);
        }
        editor
    }

    /// Moves a rebuilt document back to the document tab slot it occupied before
    /// its panel was replaced (a map key rename changes the stable panel id).
    fn place_rebuilt_document(
        &self,
        ui: &mut Ui<Msg>,
        group: usize,
        desired_order: &[String],
        desired_active: Option<&str>,
    ) {
        let Some(mut layout) = ui.dock_layout(self.dock) else {
            return;
        };
        let mut ordered: Vec<String> = desired_order
            .iter()
            .filter(|id| {
                layout
                    .panels
                    .iter()
                    .any(|panel| panel.document && !panel.closed && &panel.id == *id)
            })
            .cloned()
            .collect();
        let mut current: Vec<(String, u32)> = layout
            .panels
            .iter()
            .filter(|panel| panel.document && !panel.closed && panel.group as usize == group)
            .map(|panel| (panel.id.clone(), panel.order))
            .collect();
        current.sort_by_key(|(_, order)| *order);
        for (id, _) in current {
            if !ordered.contains(&id) {
                ordered.push(id);
            }
        }
        for (order, id) in ordered.iter().enumerate() {
            if let Some(panel) = layout
                .panels
                .iter_mut()
                .find(|panel| panel.document && !panel.closed && &panel.id == id)
            {
                panel.group = group as u32;
                panel.order = order as u32;
                if let Some(active) = desired_active {
                    panel.active = id == active;
                }
            }
        }
        ui.apply_dock_layout(self.dock, &layout);
    }

    fn rebuild_open_documents(&mut self, ui: &mut Ui<Msg>) {
        let record_keys: Vec<DocKey> = self
            .documents
            .iter()
            .filter(|document| document.editor.is_some())
            .map(|document| document.key.clone())
            .collect();
        for key in record_keys {
            let Some(index) = self.documents.iter().position(|doc| doc.key == key) else {
                continue;
            };
            let Some(old_editor) = self.documents[index].editor.take() else {
                continue;
            };
            let panel = self.documents[index].panel;
            let active_caption = old_editor.active_tab_base_caption();
            let caption = (!active_caption.is_empty()).then_some(active_caption);
            let old_scrolls: Vec<(String, Point)> = old_editor
                .tab_layouts
                .iter()
                .map(|tab| (tab.base_caption.clone(), ui[tab.scroll].position()))
                .collect();
            let old_memory: Vec<(String, record_editor::FocusMemory)> = old_editor
                .tab_layouts
                .iter()
                .enumerate()
                .filter_map(|(tab_index, tab)| {
                    old_editor
                        .tab_memory
                        .get(&tab_index)
                        .cloned()
                        .map(|memory| (tab.base_caption.clone(), memory))
                })
                .collect();
            let initial_focus_done = old_editor.initial_focus_done.get();
            let old_root = old_editor.root;
            drop(old_editor);
            ui.remove(old_root);
            let root = ui.add(
                panel,
                Panel::new().bevel_outer(Bevel::None).align(Align::Client),
            );
            let Some((target, project, refs)) = self.open.as_ref().and_then(|open| {
                record_target(&open.project, &key)
                    .map(|target| (target, Arc::clone(&open.project), Arc::clone(&open.refs)))
            }) else {
                // The record is gone: close its tab.
                self.documents.remove(index);
                ui.remove_panel(panel);
                continue;
            };
            let mut editor = self.build_record_editor_on(ui, root, &key, &target, &project, &refs);
            editor.initial_focus_done.set(initial_focus_done);
            for (tab_index, tab) in editor.tab_layouts.iter().enumerate() {
                let mut memory = old_memory
                    .iter()
                    .find(|(caption, _)| caption == &tab.base_caption)
                    .map(|(_, memory)| memory.clone())
                    .unwrap_or(record_editor::FocusMemory {
                        field: None,
                        cell: None,
                        caret: None,
                        scroll: Point::default(),
                        recorded: false,
                    });
                if let Some((_, position)) = old_scrolls
                    .iter()
                    .find(|(caption, _)| caption == &tab.base_caption)
                {
                    memory.scroll = *position;
                    memory.recorded = true;
                }
                editor.tab_memory.insert(tab_index, memory);
            }
            if let Some(caption) = caption {
                record_editor::select_tab_by_caption(ui, &mut editor, &project, &caption);
            }
            ui.relayout(self.form);
            let root_rect = ui.widget_rect(root).or_else(|| ui.widget_rect(panel));
            if let Some(rect) = root_rect.filter(|rect| rect.width > 40) {
                record_editor::layout_editor_in(ui, &mut editor, rect.width, Some(rect.height));
            }
            ui.relayout(self.form);
            for (caption, position) in &old_scrolls {
                if let Some(tab) = editor
                    .tab_layouts
                    .iter()
                    .find(|tab| &tab.base_caption == caption)
                {
                    ui[tab.scroll].scroll_to(*position);
                }
            }
            self.documents[index].editor = Some(editor);
        }

        let map_keys: Vec<DocKey> = self
            .documents
            .iter()
            .filter(|document| document.map.is_some())
            .map(|document| document.key.clone())
            .collect();
        for key in map_keys {
            let Some(index) = self.documents.iter().position(|doc| doc.key == key) else {
                continue;
            };
            let DocKey::Map(map_key) = key else {
                continue;
            };
            if !self
                .open
                .as_ref()
                .is_some_and(|open| open.project.map_documents.contains_key(&map_key))
            {
                let mut old = self.documents.remove(index);
                if let Some(map) = old.map.as_mut() {
                    map_doc::cancel_timers(ui, map);
                }
                ui.remove_panel(old.panel);
                continue;
            }
            let panel_matches =
                ui[self.documents[index].panel].panel_id() == self.documents[index].key.panel_id();
            if panel_matches {
                // Refresh the open map document in place: its camera, zoom,
                // active layer, tool, brush, selection, undo history and dirty
                // marker all stay untouched while its scene and layer list
                // follow the new project data.
                let Some(open) = self.open.as_ref() else {
                    continue;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    continue;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    continue;
                };
                let Some(state) = self.documents[index].map.as_mut() else {
                    continue;
                };
                let view = map_doc::view_state(state);
                if let Some(schema) = open.project.map_schema() {
                    crate::map_edit::layers::ensure_state(state, schema, &view, Some(map));
                    state.edit.ensure_defaults(&open.project, schema);
                    crate::map_edit::layers::refresh_rows(ui, state);
                }
                map_doc::refresh(ui, state, map, &open.project, source);
                continue;
            }
            // A map key rename changed the document's stable panel id, so the
            // tab has to be rebuilt; carry every bit of map and undo state over.
            let old_panel_id = self.documents[index].key.panel_id();
            let old_group = ui[self.dock].document_group_of(&old_panel_id);
            let old_order: Vec<String> = old_group
                .map(|group| {
                    ui[self.dock]
                        .document_group_order(group)
                        .into_iter()
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            let old_active = old_group.and_then(|group| {
                ui[self.dock]
                    .active_document_id_in_group(group)
                    .map(str::to_owned)
            });
            let mut old = self.documents.remove(index);
            let preview = old.preview;
            let pinned = old.pinned;
            let save_point = old.save_point;
            let save_cursor = old.save_cursor;
            let dirty = old.dirty;
            let mut undo = std::mem::take(&mut old.undo);
            let mut old_map = old.map.take();
            if let Some(map) = old_map.as_mut() {
                map_doc::cancel_timers(ui, map);
            }
            let view = old_map
                .as_ref()
                .map(map_doc::view_state)
                .unwrap_or_else(|| self.settings.map_view.clone());
            ui.remove_panel(old.panel);
            let built = {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    continue;
                };
                let thumbs = self.ref_ui.service();
                let (panel, mut map_doc) = map_doc::build_map_document_with_thumbs(
                    ui,
                    self.dock,
                    &map_key,
                    &open.project,
                    source,
                    None,
                    None,
                    &view,
                    thumbs,
                );
                if let Some(old_map) = old_map.as_ref() {
                    map_doc.adopt_state_from(old_map);
                }
                let mut document = Document::new(
                    DocKey::Map(map_key.clone()),
                    panel,
                    None,
                    Some(map_doc),
                    None,
                );
                document.undo = std::mem::take(&mut undo);
                document.save_point = save_point;
                document.save_cursor = save_cursor;
                document.dirty = dirty;
                document.preview = preview;
                document.pinned = pinned;
                ui.set_panel_dirty(panel, document.dirty);
                ui.set_panel_preview(panel, document.preview);
                ui.set_panel_tab_pinned(panel, document.pinned);
                document
            };
            let index = index.min(self.documents.len());
            self.documents.insert(index, built);
            if let Some(group) = old_group {
                let new_panel_id = DocKey::Map(map_key.clone()).panel_id();
                let desired_order: Vec<String> = old_order
                    .into_iter()
                    .map(|id| {
                        if id == old_panel_id {
                            new_panel_id.clone()
                        } else {
                            id
                        }
                    })
                    .collect();
                let desired_active = old_active.map(|id| {
                    if id == old_panel_id {
                        new_panel_id.clone()
                    } else {
                        id
                    }
                });
                self.place_rebuilt_document(ui, group, &desired_order, desired_active.as_deref());
            }
            if let Some(open) = self.open.as_ref()
                && let Some(source) = self.bitmaps.as_ref()
                && let Some(map) = open.project.map_documents.get(&map_key)
                && let Some(state) = self.documents[index].map.as_mut()
            {
                let view = map_doc::view_state(state);
                if let Some(schema) = open.project.map_schema() {
                    crate::map_edit::layers::ensure_state(state, schema, &view, Some(map));
                    state.edit.ensure_defaults(&open.project, schema);
                }
                crate::map_edit::layers::refresh_rows(ui, state);
                map_doc::refresh(ui, state, map, &open.project, source);
            }
        }

        let compare_keys: Vec<DocKey> = self
            .documents
            .iter()
            .filter(|document| document.compare.is_some())
            .map(|document| document.key.clone())
            .collect();
        for key in compare_keys {
            crate::compare_doc::refresh_compare_document(self, ui, &key);
        }
    }

    /// Applies graphics-only command effects: refresh the bitmap sources,
    /// thumbnails, tree captions and open graphics/sheet documents without
    /// rebuilding unrelated record or map documents (so their undo history and
    /// view state stay intact).
    pub(crate) fn apply_gfx_effects(
        &mut self,
        ui: &mut Ui<Msg>,
        effects: &[ProjectEffect],
    ) -> Option<String> {
        let tree_handle = self.project_tree;
        let mut changed_gfx_files: Vec<(String, Vec<u32>, bool)> = Vec::new();
        let mut note_change = |file: &str, id: u32, reloaded: bool| {
            if let Some(entry) = changed_gfx_files
                .iter_mut()
                .find(|(name, _, _)| name == file)
            {
                if !entry.1.contains(&id) {
                    entry.1.push(id);
                }
                entry.2 |= reloaded;
            } else {
                changed_gfx_files.push((file.to_owned(), vec![id], reloaded));
            }
        };
        for effect in effects {
            match effect {
                ProjectEffect::GfxChanged { file, changes } => {
                    for (id, png) in changes {
                        if let Some(source) = self.bitmaps.as_ref() {
                            source.set_png_bytes(file, *id, png.clone());
                        }
                        if let Some(thumbs) = self.ref_ui.service() {
                            thumbs.set_bitmap(file, *id, png.clone());
                        }
                        self.tree.set_gfx_bitmap(file, *id, png.clone());
                        self.tree.refresh_gfx_bitmap(ui, tree_handle, file, *id);
                        note_change(file, *id, false);
                    }
                }
                ProjectEffect::GfxReloaded { file, ids } => {
                    for id in ids {
                        if let Some(source) = self.bitmaps.as_ref() {
                            source.clear_png_bytes(file, *id);
                        }
                        if let Some(thumbs) = self.ref_ui.service() {
                            thumbs.clear_bitmap(file, *id);
                        }
                        self.tree.clear_gfx_bitmap(file, *id);
                        self.tree.refresh_gfx_bitmap(ui, tree_handle, file, *id);
                        note_change(file, *id, true);
                    }
                    for document in &mut self.documents {
                        if let DocKey::GfxPaint {
                            file: paint_file, ..
                        } = &document.key
                            && paint_file == file
                            && let Some(paint) = document.paint.as_mut()
                        {
                            paint.invalidate_thumbs();
                        }
                    }
                }
                _ => {}
            }
        }
        for (file, ids, reloaded) in changed_gfx_files {
            if reloaded {
                self.refresh_gfx_doc(ui, &DocKey::Gfx(file));
            } else {
                self.apply_gfx_changed_file(ui, &file, &ids);
            }
        }
        let notices = if self
            .open
            .as_ref()
            .is_some_and(|open| open.project.has_gfx_layer_notices())
        {
            self.edit_project(|project, _| project.take_gfx_layer_notices())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.log_gfx_layer_notices(ui, notices);
        self.schedule_validation(ui, None, false);
        None
    }

    /// Applies a changed-bitmap edit to open graphics documents: the library
    /// document updates only the affected entry (no entry-list or project-tree
    /// rebuild) and open sheet/paint documents reload their frames.
    fn apply_gfx_changed_file(&mut self, ui: &mut Ui<Msg>, file: &str, resources: &[u32]) {
        let Some((project, root)) = self.open.as_ref().map(|open| {
            (
                open.project.clone(),
                open.path.to_string_lossy().into_owned(),
            )
        }) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let App {
            documents, ref_ui, ..
        } = self;
        let thumbs = ref_ui.service();
        for document in documents.iter_mut() {
            match &document.key {
                DocKey::Gfx(doc_file) if doc_file == file => {
                    if let Some(gfx) = document.gfx.as_mut()
                        && !gfx_doc::apply_bitmaps_changed(
                            ui, gfx, &project, &source, thumbs, resources,
                        )
                    {
                        gfx_doc::reload_document(ui, gfx, &project, &source, thumbs);
                    }
                }
                DocKey::GfxSheet { file: doc_file, .. } if doc_file == file => {
                    if let Some(sheet) = document.sheet.as_mut() {
                        crate::gfx_sheet_doc::reload_sheet_document(ui, sheet, &project, &source);
                    }
                }
                DocKey::GfxPaint { file: doc_file, .. } if doc_file == file => {
                    if let Some(paint) = document.paint.as_mut() {
                        crate::gfx_paint_doc::reload_paint_document(
                            ui, paint, &project, &root, &source,
                        );
                    }
                }
                _ => {}
            }
        }
    }

    fn log_gfx_layer_notices(&mut self, ui: &mut Ui<Msg>, notices: Vec<(String, u32)>) {
        let mut seen = BTreeSet::new();
        let project = self.open.as_ref().map(|open| open.project.clone());
        for (file, entry_id) in notices {
            if !seen.insert((file.clone(), entry_id)) {
                continue;
            }
            let message =
                crate::display::gfx_layers_stale_message(project.as_deref(), &file, entry_id);
            self.log_output(ui, message.clone());
            status::set_message(ui, self.status, message);
        }
    }

    /// Applies document/tree refreshes after a project command was applied,
    /// reverted or redone. Returns a status notice when undo entries had to be
    /// dropped for a deleted record.
    pub(crate) fn apply_project_effects(
        &mut self,
        ui: &mut Ui<Msg>,
        effects: &[ProjectEffect],
    ) -> Option<String> {
        // Commands without document effects (new maps, graphics renames) still
        // change the tree, so only a pure description edit skips the refresh.
        let refresh_tree = effects.is_empty()
            || effects.iter().any(|effect| {
                !matches!(
                    effect,
                    ProjectEffect::SchemaChanged {
                        refresh_tree: false,
                        ..
                    }
                )
            });
        if effects
            .iter()
            .any(|effect| matches!(effect, ProjectEffect::SchemaChanged { .. }))
            && let Some(schema) = self
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema())
                .cloned()
            && let Some(source) = self.bitmaps.as_ref()
        {
            source.set_map_schema(schema);
        }
        let tree_had_focus = self.tree_or_filter_focused(ui);
        let mut active_key = self.active_document_key(ui);
        let mut notice: Option<String> = None;
        let mut changed_gfx_files: Vec<String> = Vec::new();
        let mut reopen_client_docs: Vec<DocKey> = Vec::new();
        for effect in effects {
            match effect {
                ProjectEffect::GfxChanged { file, changes } => {
                    for (id, png) in changes {
                        if let Some(source) = self.bitmaps.as_ref() {
                            source.set_png_bytes(file, *id, png.clone());
                        }
                        if let Some(thumbs) = self.ref_ui.service() {
                            thumbs.set_bitmap(file, *id, png.clone());
                        }
                        self.tree.set_gfx_bitmap(file, *id, png.clone());
                    }
                    if !changed_gfx_files.contains(file) {
                        changed_gfx_files.push(file.clone());
                    }
                }
                ProjectEffect::GfxReloaded { file, ids } => {
                    for id in ids {
                        if let Some(source) = self.bitmaps.as_ref() {
                            source.clear_png_bytes(file, *id);
                        }
                        if let Some(thumbs) = self.ref_ui.service() {
                            thumbs.clear_bitmap(file, *id);
                        }
                        self.tree.clear_gfx_bitmap(file, *id);
                    }
                    for document in &mut self.documents {
                        if let DocKey::GfxPaint {
                            file: paint_file, ..
                        } = &document.key
                            && paint_file == file
                            && let Some(paint) = document.paint.as_mut()
                        {
                            paint.invalidate_thumbs();
                        }
                    }
                    if !changed_gfx_files.contains(file) {
                        changed_gfx_files.push(file.clone());
                    }
                }
                ProjectEffect::RecordRenamed { table, old, new } => {
                    let remap_project = self.open.as_ref().map(|open| open.project.clone());
                    for document in &mut self.documents {
                        document
                            .undo
                            .remap_record(remap_project.as_deref(), table, old, new);
                        if let DocKey::Record {
                            table: doc_table,
                            key: doc_key,
                        } = &mut document.key
                            && doc_table == table
                            && doc_key == old
                        {
                            *doc_key = new.clone();
                        }
                    }
                    if let Some(DocKey::Record { table: at, key }) = &active_key
                        && at == table
                        && key == old
                    {
                        active_key = Some(DocKey::Record {
                            table: table.clone(),
                            key: new.clone(),
                        });
                    }
                    if table == "items" {
                        crate::outfit::item_record_renamed(self, ui, old, new);
                    }
                }
                ProjectEffect::RecordDeleted { table, key } => {
                    let remap_project = self.open.as_ref().map(|open| open.project.clone());
                    let mut total = 0usize;
                    for document in &mut self.documents {
                        let dropped = document.undo.drop_record(
                            table,
                            key,
                            &mut document.save_point,
                            &mut document.save_cursor,
                        );
                        if dropped > 0 {
                            total += dropped;
                            document.dirty = !document.undo.is_clean_at(document.save_point);
                            ui.set_panel_dirty(document.panel, document.dirty);
                        }
                    }
                    if total > 0 {
                        let noun = crate::display::table_singular_title_in(
                            remap_project.as_deref(),
                            table,
                        );
                        let name =
                            crate::display::record_name_opt(remap_project.as_deref(), table, key);
                        notice = Some(format!(
                            "Removed {total} undo step{} for deleted {noun} {name}",
                            if total == 1 { "" } else { "s" }
                        ));
                    }
                    if matches!(
                        &active_key,
                        Some(DocKey::Record { table: at, key: ak }) if at == table && ak == key
                    ) {
                        active_key = None;
                    }
                    let mut index = 0;
                    while index < self.documents.len() {
                        if self.documents[index].key
                            == (DocKey::Record {
                                table: table.clone(),
                                key: key.clone(),
                            })
                        {
                            let mut document = self.documents.remove(index);
                            if let Some(map) = document.map.as_mut() {
                                map_doc::cancel_timers(ui, map);
                            }
                            ui.remove_panel(document.panel);
                        } else {
                            index += 1;
                        }
                    }
                }
                ProjectEffect::MapRenamed { old, new } => {
                    let remap_project = self.open.as_ref().map(|open| open.project.clone());
                    for document in &mut self.documents {
                        document
                            .undo
                            .remap_record(remap_project.as_deref(), "maps", old, new);
                        if let DocKey::Map(key) = &mut document.key
                            && key == old
                        {
                            *key = new.clone();
                        }
                    }
                    if let Some(DocKey::Map(key)) = &active_key
                        && key == old
                    {
                        active_key = Some(DocKey::Map(new.clone()));
                    }
                }
                ProjectEffect::MapDeleted { key } => {
                    let remap_project = self.open.as_ref().map(|open| open.project.clone());
                    let mut total = 0usize;
                    for document in &mut self.documents {
                        let dropped = document.undo.drop_record(
                            "maps",
                            key,
                            &mut document.save_point,
                            &mut document.save_cursor,
                        );
                        if dropped > 0 {
                            total += dropped;
                            document.dirty = !document.undo.is_clean_at(document.save_point);
                            ui.set_panel_dirty(document.panel, document.dirty);
                        }
                    }
                    if total > 0 {
                        let name = remap_project
                            .as_deref()
                            .map(|project| crate::display::map_name(project, key))
                            .unwrap_or_else(|| eostudio_core::keys::plain_map_name(key));
                        notice = Some(format!(
                            "Removed {total} undo step{} for deleted map {name}",
                            if total == 1 { "" } else { "s" }
                        ));
                    }
                    if matches!(&active_key, Some(DocKey::Map(active)) if active == key) {
                        active_key = None;
                    }
                    let mut index = 0;
                    while index < self.documents.len() {
                        if self.documents[index].key == DocKey::Map(key.clone()) {
                            let mut document = self.documents.remove(index);
                            if let Some(map) = document.map.as_mut() {
                                map_doc::cancel_timers(ui, map);
                            }
                            ui.remove_panel(document.panel);
                        } else {
                            index += 1;
                        }
                    }
                }
                ProjectEffect::QuestRenamed { old, new } => {
                    for document in &mut self.documents {
                        if let DocKey::Quest(key) = &mut document.key
                            && key == old
                        {
                            *key = new.clone();
                        }
                        if let Some(quest) = document.quest.as_mut()
                            && &quest.key == old
                        {
                            quest.key = new.clone();
                        }
                    }
                    if let Some(DocKey::Quest(key)) = &active_key
                        && key == old
                    {
                        active_key = Some(DocKey::Quest(new.clone()));
                    }
                }
                ProjectEffect::QuestDeleted { key } => {
                    if matches!(&active_key, Some(DocKey::Quest(active)) if active == key) {
                        active_key = None;
                    }
                    let mut index = 0;
                    while index < self.documents.len() {
                        let matches_key = match &self.documents[index].key {
                            DocKey::Quest(quest_key) => quest_key == key,
                            _ => self.documents[index]
                                .quest
                                .as_ref()
                                .is_some_and(|quest| &quest.key == key),
                        };
                        if matches_key {
                            let document = self.documents.remove(index);
                            ui.remove_panel(document.panel);
                        } else {
                            index += 1;
                        }
                    }
                    if let Some(dialog) = self.quest_translate_dialog.take()
                        && &dialog.target == key
                    {
                        ui.close(dialog.form);
                    }
                }
                ProjectEffect::SchemaChanged {
                    table,
                    fields,
                    refresh,
                    ..
                } => {
                    let schema_exists = self
                        .open
                        .as_ref()
                        .is_some_and(|open| open.project.schemas.contains_key(table));
                    if !schema_exists {
                        let mut index = 0;
                        while index < self.documents.len() {
                            let remove = match &self.documents[index].key {
                                DocKey::Schema(schema_table) => schema_table == table,
                                DocKey::Record {
                                    table: record_table,
                                    ..
                                } => record_table == table,
                                _ => false,
                            };
                            if remove {
                                let document = self.documents.remove(index);
                                ui.remove_panel(document.panel);
                            } else {
                                index += 1;
                            }
                        }
                        if matches!(active_key, Some(DocKey::Schema(ref active)) if active == table)
                        {
                            active_key = None;
                        }
                        if let Some(DocKey::Record { table: active, .. }) = &active_key
                            && active == table
                        {
                            active_key = None;
                        }
                        continue;
                    }
                    let affected = self
                        .open
                        .as_ref()
                        .map(|open| schema_affected_tables(&open.project, table))
                        .unwrap_or_else(|| vec![table.clone()]);
                    let mut dropped_total = 0usize;
                    for document in &mut self.documents {
                        let Some(editor) = document.editor.as_ref() else {
                            continue;
                        };
                        let target_table = editor.target.table.clone();
                        if !affected.iter().any(|name| name == &target_table) {
                            continue;
                        }
                        let prefixes: Vec<Vec<String>> = if target_table == *table {
                            fields.iter().map(|path| path.segments().to_vec()).collect()
                        } else {
                            fields
                                .iter()
                                .map(|path| {
                                    let mut segments = vec![table.clone()];
                                    segments.extend(path.segments().iter().cloned());
                                    segments
                                })
                                .collect()
                        };
                        let dropped = document.undo.drop_schema_fields(
                            &target_table,
                            &prefixes,
                            &mut document.save_point,
                            &mut document.save_cursor,
                        );
                        if dropped > 0 {
                            dropped_total += dropped;
                            document.dirty = !document.undo.is_clean_at(document.save_point);
                            ui.set_panel_dirty(document.panel, document.dirty);
                        }
                    }
                    if dropped_total > 0 {
                        let message = format!(
                            "Removed {dropped_total} undo step{} for changed {} schema fields",
                            if dropped_total == 1 { "" } else { "s" },
                            crate::display::table_title_in(
                                self.open.as_ref().map(|open| open.project.as_ref()),
                                table,
                            )
                        );
                        notice = Some(message);
                    }
                    crate::schema_doc::clear_schema_problems(self, ui, table);
                    let schema_keys: Vec<DocKey> = self
                        .documents
                        .iter()
                        .filter(|document| document.key == DocKey::Schema(table.clone()))
                        .map(|document| document.key.clone())
                        .collect();
                    for key in schema_keys {
                        let had_error_markers = self
                            .documents
                            .iter_mut()
                            .find(|document| document.key == key)
                            .and_then(|document| document.schema_doc.as_mut())
                            .is_some_and(|state| {
                                let had = !state.schema_errors.is_empty()
                                    || !state.error_fields.is_empty()
                                    || !state.error_layouts.is_empty()
                                    || !state.error_groups.is_empty();
                                state.schema_errors.clear();
                                state.error_fields.clear();
                                state.error_layouts.clear();
                                state.error_groups.clear();
                                had
                            });
                        if had_error_markers || matches!(refresh, SchemaRefresh::Full) {
                            crate::schema_doc::refresh_schema_doc(self, ui, &key);
                        } else if matches!(refresh, SchemaRefresh::Description) {
                            crate::schema_doc::refresh_schema_doc_description(self, ui, &key);
                        } else if let SchemaRefresh::Field(path) = refresh {
                            crate::schema_doc::refresh_schema_doc_field(self, ui, &key, path);
                        }
                    }
                }
                ProjectEffect::ClientFilesChanged { deleted, renamed } => {
                    for (old_path, new_path) in renamed {
                        let Some(old_key) = crate::documents::client_document_key(old_path) else {
                            continue;
                        };
                        let Some(index) = self
                            .documents
                            .iter()
                            .position(|document| document.key == DocKey::Text(old_key.clone()))
                        else {
                            continue;
                        };
                        let document = self.documents.remove(index);
                        ui.remove_panel(document.panel);
                        if let Some(new_key) = crate::documents::client_document_key(new_path) {
                            reopen_client_docs.push(DocKey::Text(new_key));
                        }
                    }
                    for path in deleted {
                        let Some(key) = crate::documents::client_document_key(path) else {
                            continue;
                        };
                        if let Some(index) = self
                            .documents
                            .iter()
                            .position(|document| document.key == DocKey::Text(key.clone()))
                        {
                            let document = self.documents.remove(index);
                            ui.remove_panel(document.panel);
                        }
                        if matches!(active_key, Some(DocKey::Text(ref active)) if active == &key) {
                            active_key = None;
                        }
                    }
                }
            }
        }
        for key in reopen_client_docs {
            if !self.documents.iter().any(|document| document.key == key) {
                active_key = Some(key.clone());
                self.open_document(key, ui);
            }
        }
        if let Some(open) = self.open.as_ref() {
            let project = open.project.clone();
            crate::help_doc::refresh_all_client_documents(ui, &mut self.documents, &project);
        }

        for file in changed_gfx_files {
            self.refresh_gfx_doc(ui, &DocKey::Gfx(file));
        }
        self.rebuild_open_documents(ui);
        if let Some(key) = active_key.as_ref()
            && let Some(index) = self.documents.iter().position(|doc| &doc.key == key)
        {
            let panel = self.documents[index].panel;
            ui.activate_panel(panel);
        }
        if let Some(open) = self.open.as_ref() {
            if refresh_tree {
                let model = crate::shell::project_tree::build_model_for_app(
                    &open.project,
                    self.bitmaps.as_ref(),
                );
                self.tree.update_model(ui, &mut self.project_tree, model);
            }
            let panels: Vec<(Handle<DockPanel>, DocKey)> = self
                .documents
                .iter()
                // The loss report's title names the action that produced it.
                .filter(|document| document.key != DocKey::LossReport)
                .map(|document| (document.panel, document.key.clone()))
                .collect();
            for (panel, key) in panels {
                let title = document_title(Some(&open.project), &key);
                ui.set_panel_title(panel, title);
            }
        }
        let focused_document_panel = active_key.as_ref().and_then(|key| {
            self.documents
                .iter()
                .find(|document| &document.key == key)
                .map(|document| document.panel)
        });
        if tree_had_focus {
            ui.focus(self.project_tree);
            self.tree_focused.store(true, Ordering::Relaxed);
        } else if focused_document_panel.is_some_and(|panel| ui.contains_focus(panel)) {
            // A schema detail box (or another active document control) keeps
            // focus across its own refresh; never yank focus back to the grid.
        } else if let Some(key) = active_key.as_ref() {
            self.focus_document(ui, key);
        } else if let Some(key) = self
            .documents
            .iter()
            .find(|doc| doc.open)
            .map(|doc| doc.key.clone())
        {
            self.focus_document(ui, &key);
        }
        self.refresh_window_menu(ui);
        self.refresh_commands(ui);
        self.sync_caption(ui);
        let notices = self
            .edit_project(|project, _| project.take_gfx_layer_notices())
            .unwrap_or_default();
        self.log_gfx_layer_notices(ui, notices);
        self.schedule_validation(ui, None, false);
        notice
    }

    /// Refreshes an open graphics document from the current project model in
    /// place, preserving its filter, selection and scroll position.
    pub(crate) fn refresh_gfx_doc(&mut self, ui: &mut Ui<Msg>, key: &DocKey) {
        let Some((project, root)) = self.open.as_ref().map(|open| {
            (
                open.project.clone(),
                open.path.to_string_lossy().into_owned(),
            )
        }) else {
            return;
        };
        let Some(source) = self.bitmaps.clone() else {
            return;
        };
        let App {
            documents, ref_ui, ..
        } = self;
        let thumbs = ref_ui.service();
        match key {
            DocKey::Gfx(file) => {
                if let Some(gfx) = documents
                    .iter_mut()
                    .find(|document| &document.key == key)
                    .and_then(|document| document.gfx.as_mut())
                {
                    gfx_doc::reload_document(ui, gfx, &project, &source, thumbs);
                }
                for document in documents.iter_mut() {
                    match &document.key {
                        DocKey::GfxSheet { file: f, .. } if f == file => {
                            if let Some(sheet) = document.sheet.as_mut() {
                                crate::gfx_sheet_doc::reload_sheet_document(
                                    ui, sheet, &project, &source,
                                );
                            }
                        }
                        DocKey::GfxPaint { file: f, .. } if f == file => {
                            if let Some(paint) = document.paint.as_mut() {
                                crate::gfx_paint_doc::reload_paint_document(
                                    ui, paint, &project, &root, &source,
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
            DocKey::GfxSheet { .. } => {
                if let Some(sheet) = documents
                    .iter_mut()
                    .find(|document| &document.key == key)
                    .and_then(|document| document.sheet.as_mut())
                {
                    crate::gfx_sheet_doc::reload_sheet_document(ui, sheet, &project, &source);
                }
            }
            DocKey::GfxPaint { .. } => {
                if let Some(paint) = documents
                    .iter_mut()
                    .find(|document| &document.key == key)
                    .and_then(|document| document.paint.as_mut())
                {
                    crate::gfx_paint_doc::reload_paint_document(
                        ui, paint, &project, &root, &source,
                    );
                }
            }
            _ => {}
        }
    }

    pub(crate) fn refresh_after_selection(&mut self, ui: &mut Ui<Msg>, doc: &DocKey) {
        let service = self.ref_ui.service();
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(editor) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_mut())
        else {
            return;
        };
        record_editor::sync_nested_selection(ui, editor);
        record_editor::refresh_record_editor(ui, editor, &open.project, service);
    }

    fn nested_list_path(
        &self,
        doc: &DocKey,
        outer_path: &FieldPath,
        field_name: &str,
    ) -> Option<FieldPath> {
        let editor = self
            .documents
            .iter()
            .find(|document| &document.key == doc)?
            .editor
            .as_ref()?;
        record_editor::nested_grid_path(editor, outer_path, field_name)
    }

    /// Follows a reference link: opens the target in the preview tab.
    pub(crate) fn open_record_ref(&mut self, ui: &mut Ui<Msg>, table: &str, key: &Key) {
        self.open_record_ref_mode(ui, table, key, true);
    }

    /// Follows a reference as a persistent tab (map tile activation and other
    /// explicit opens such as created records).
    pub(crate) fn open_record_ref_persistent(&mut self, ui: &mut Ui<Msg>, table: &str, key: &Key) {
        self.open_record_ref_mode(ui, table, key, false);
    }

    fn open_record_ref_mode(&mut self, ui: &mut Ui<Msg>, table: &str, key: &Key, preview: bool) {
        let exists = self.open.as_ref().is_some_and(|open| match table {
            "maps" => open.project.map_documents.contains_key(key),
            "quests" => open.project.quests.contains_key(key),
            _ => open
                .project
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(key)),
        });
        if !exists {
            status::set_message(ui, self.status, "Reference target missing".to_owned());
            return;
        }
        match table {
            "maps" => {
                let key = key.clone();
                if preview {
                    self.open_map_at_preview(ui, &key, None);
                } else {
                    self.open_map_at(ui, &key, None);
                }
            }
            "quests" => {
                let key = key.clone();
                if preview {
                    self.open_quest_at_preview(ui, &key, None, None);
                } else {
                    self.open_quest_at(ui, &key, None, None);
                }
            }
            _ => {
                let doc = DocKey::Record {
                    table: table.to_owned(),
                    key: key.clone(),
                };
                if preview {
                    self.open_document_preview(doc, ui);
                } else {
                    self.open_document(doc, ui);
                }
            }
        }
    }

    fn handle_command_message(&mut self, ui: &mut Ui<Msg>, message: CommandMsg) {
        match message {
            CommandMsg::Apply {
                doc,
                command,
                coalesce,
            } => match self.execute_command(ui, &doc, command, coalesce) {
                Ok(()) => self.refresh_fields_for_doc(ui, &doc),
                Err(error) => status::set_message(ui, self.status, error),
            },
            #[cfg(test)]
            CommandMsg::ApplyProjectForTest { command, coalesce } => {
                match self.execute_project_command_coalesced(ui, command, coalesce) {
                    Ok(notice) => {
                        if let Some(message) = notice {
                            status::set_message(ui, self.status, message);
                        }
                    }
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
        }
    }

    fn handle_editor(&mut self, ui: &mut Ui<Msg>, message: EditorMsg) {
        match message {
            EditorMsg::Int { doc, path, value } => {
                let _ = self.apply_field_value(ui, &doc, path, Value::Int(value), false);
            }
            EditorMsg::IntText { doc, path, text } => match text.trim().parse::<i64>() {
                Ok(value) => {
                    let _ = self.apply_field_value(ui, &doc, path, Value::Int(value), false);
                }
                Err(_) => {
                    let message = format!("`{}` is not a whole number", text.trim());
                    self.set_record_field_error(ui, &doc, &path, Some(message.clone()));
                    status::set_message(ui, self.status, format!("Invalid value: {message}"));
                }
            },
            EditorMsg::SpinText { doc, path, text } => {
                if text.trim().parse::<i32>().is_ok() {
                    self.set_record_field_error(ui, &doc, &path, None);
                } else {
                    let message = format!("`{}` is not a whole number", text.trim());
                    self.set_record_field_error(ui, &doc, &path, Some(message.clone()));
                    status::set_message(ui, self.status, format!("Invalid value: {message}"));
                }
            }
            EditorMsg::CancelField { doc, path } => {
                self.set_record_field_error(ui, &doc, &path, None);
                self.refresh_field_for_doc(ui, &doc, &path);
            }
            EditorMsg::Str {
                doc,
                path,
                value,
                coalesce,
            } => {
                let _ = self.apply_field_value(ui, &doc, path, Value::Str(value), coalesce);
            }
            EditorMsg::Bool { doc, path, value } => {
                let _ = self.apply_field_value(ui, &doc, path, Value::Bool(value), false);
            }
            EditorMsg::Enum { doc, path, row } => {
                let Some(index) = self
                    .documents
                    .iter()
                    .position(|document| document.key == doc)
                else {
                    return;
                };
                let binding = self.documents[index]
                    .editor
                    .as_ref()
                    .and_then(|editor| editor.fields.get(&path));
                let (schema_table, enum_name) = match binding {
                    Some(FieldBinding::Enum {
                        schema_table,
                        enum_name,
                        ..
                    }) => (schema_table.clone(), enum_name.clone()),
                    _ => return,
                };
                if row == usize::MAX {
                    self.refresh_field_for_doc(ui, &doc, &path);
                    return;
                }
                let variant = self
                    .open
                    .as_ref()
                    .and_then(|open| open.project.schema(&schema_table))
                    .and_then(|schema| schema.enum_def(&enum_name))
                    .and_then(|definition| definition.values.keys().nth(row).cloned());
                match variant {
                    Some(variant) => {
                        let _ = self.apply_field_value(ui, &doc, path, Value::Enum(variant), false);
                    }
                    None => {
                        let message = "Choose one of the listed options.".to_owned();
                        self.set_record_field_error(ui, &doc, &path, Some(message.clone()));
                        status::set_message(ui, self.status, format!("Invalid value: {message}"));
                    }
                }
            }
            EditorMsg::Cell {
                doc,
                path,
                row,
                col,
                text,
            } => {
                let grid_info = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .and_then(|editor| editor.grids.get(&path))
                    .map(|grid| {
                        (
                            grid.columns.get(col).cloned(),
                            grid.schema_table.clone(),
                            grid.grid,
                        )
                    });
                let Some((Some(spec), schema_table, grid_handle)) = grid_info else {
                    return;
                };
                let refuse = |app: &mut Self, ui: &mut Ui<Msg>, text: &str, message: String| {
                    let inline = message
                        .strip_prefix("Invalid value: ")
                        .unwrap_or(&message)
                        .to_owned();
                    app.set_grid_cell_error(&doc, &path, row, col, text.to_owned(), inline);
                    let status_message = if message.starts_with("Invalid value: ") {
                        message
                    } else {
                        format!("Invalid value: {message}")
                    };
                    status::set_message(ui, app.status, status_message);
                    app.refresh_grid_for_doc(ui, &doc, &path);
                    if ui.has_focus(grid_handle) {
                        ui[grid_handle].select(Some((row, col)));
                        ui.focus(grid_handle);
                    }
                };
                if let Some(crate::editor::record::ComputedColumn::DropRatePercent { field }) =
                    &spec.computed
                {
                    let rate_path = path.clone().index(row).field(field);
                    match eostudio_core::drops::parse_percent_text(&text) {
                        Ok(rate) => {
                            match self.apply_new_value_checked(
                                ui,
                                &doc,
                                rate_path,
                                Value::Int(rate),
                                false,
                            ) {
                                Ok(_) => {
                                    self.clear_grid_cell_error(&doc, &path, row, col);
                                    self.refresh_fields_for_doc(ui, &doc);
                                    self.refresh_grid_for_doc(ui, &doc, &path);
                                }
                                Err(message) => refuse(self, ui, &text, message),
                            }
                        }
                        Err(reason) => refuse(self, ui, &text, reason),
                    }
                    return;
                }
                match parse_cell_value(&spec, &text) {
                    Ok(mut new) => {
                        if let (Value::Enum(label), FieldType::Enum { name }) = (&new, &spec.ty)
                            && let Some(schema) = self
                                .open
                                .as_ref()
                                .and_then(|open| open.project.schema(&schema_table))
                        {
                            match crate::display::enum_variant_from_label(schema, name, label) {
                                Some(variant) => new = Value::Enum(variant),
                                None => {
                                    refuse(
                                        self,
                                        ui,
                                        &text,
                                        "Choose one of the listed options.".to_owned(),
                                    );
                                    return;
                                }
                            }
                        }
                        match self.apply_grid_cell_checked(ui, &doc, &path, row, col, new, false) {
                            Ok(()) => {
                                self.clear_grid_cell_error(&doc, &path, row, col);
                                self.refresh_fields_for_doc(ui, &doc);
                                self.refresh_grid_for_doc(ui, &doc, &path);
                            }
                            Err(message) => {
                                refuse(self, ui, &text, message);
                            }
                        }
                    }
                    Err(reason) => {
                        refuse(self, ui, &text, reason);
                    }
                }
            }
            EditorMsg::SimulateDrops { doc, path } => {
                let result = {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    let Some(editor) = self
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.editor.as_ref())
                    else {
                        return;
                    };
                    record_editor::simulate_drops_for_grid(editor, &open.project, &path)
                };
                if let Some(result) = result {
                    self.refresh_grid_for_doc(ui, &doc, &path);
                    status::set_message(
                        ui,
                        self.status,
                        format!(
                            "Simulated {} kills: nothing dropped {:.2}%",
                            result.kills,
                            result.nothing_percent()
                        ),
                    );
                } else {
                    status::set_message(ui, self.status, "No drop grid to simulate".to_owned());
                }
            }
            EditorMsg::AddRow { doc, path } => {
                crate::editor::grid_ops::handle_add_row(self, ui, doc, path, false);
            }
            EditorMsg::KeyboardAddRow { doc, path } => {
                crate::editor::grid_ops::handle_add_row(self, ui, doc, path, true);
            }
            EditorMsg::RemoveRow { doc, path } => {
                crate::editor::grid_ops::handle_remove_row(self, ui, doc, path);
            }
            EditorMsg::MoveRow { doc, path, delta } => {
                crate::editor::grid_ops::handle_move_row(self, ui, doc, path, delta);
            }
            EditorMsg::DuplicateRow { doc, path } => {
                crate::editor::grid_ops::handle_duplicate_rows(self, ui, doc, path);
            }
            EditorMsg::InsertRow { doc, path } => {
                crate::editor::grid_ops::handle_insert_row(self, ui, doc, path);
            }
            EditorMsg::GridEscape {
                doc,
                path,
                row,
                col,
            } => {
                crate::editor::grid_ops::handle_grid_escape(self, ui, doc, path, row, col);
            }
            EditorMsg::GridPick {
                doc,
                path,
                row,
                col,
            } => {
                crate::editor::grid_ops::handle_grid_pick(self, ui, doc, path, row, col);
            }
            EditorMsg::GridOpen {
                doc,
                path,
                row,
                col,
            } => {
                crate::editor::grid_ops::handle_grid_open(self, ui, doc, path, row, col);
            }
            EditorMsg::GridColumnResized {
                doc,
                path,
                col,
                width,
            } => {
                crate::editor::grid_ops::handle_column_resized(self, ui, doc, path, col, width);
            }
            EditorMsg::GridColumnAutosize { doc, path, col } => {
                crate::editor::grid_ops::handle_column_autosize(self, ui, doc, path, col);
            }
            EditorMsg::GridPasteChoice { doc, issue, choice } => {
                crate::editor::grid_ops::handle_paste_choice(self, doc, issue, choice);
            }
            EditorMsg::GridPasteResult { doc, result } => {
                crate::editor::grid_ops::handle_paste_result(self, ui, doc, result);
            }
            EditorMsg::GridSelected { doc, path, row } => {
                crate::editor::grid_ops::finish_pending_row_for_selection(
                    self, ui, &doc, &path, row,
                );
                if let Some(editor) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_mut())
                {
                    record_editor::select_nested_row(editor, &path, row);
                }
                self.refresh_after_selection(ui, &doc);
                self.refresh_commands(ui);
            }
            EditorMsg::NestedAddRow {
                doc,
                outer_path,
                field_name,
            } => {
                if let Some(path) = self.nested_list_path(&doc, &outer_path, &field_name) {
                    crate::editor::grid_ops::handle_add_row(self, ui, doc, path, false);
                }
            }
            EditorMsg::NestedRemoveRow {
                doc,
                outer_path,
                field_name,
            } => {
                if let Some(path) = self.nested_list_path(&doc, &outer_path, &field_name) {
                    crate::editor::grid_ops::handle_remove_row(self, ui, doc, path);
                }
            }
            EditorMsg::NestedMoveRow {
                doc,
                outer_path,
                field_name,
                delta,
            } => {
                if let Some(path) = self.nested_list_path(&doc, &outer_path, &field_name) {
                    crate::editor::grid_ops::handle_move_row(self, ui, doc, path, delta);
                }
            }
            EditorMsg::OpenGfxPicker { doc, path } => {
                self.handle_gfx_message(ui, GfxMsg::OpenPicker { doc, path });
            }
            EditorMsg::BrowseGfx { doc, path } => {
                self.browse_gfx_field(ui, &doc, &path);
            }
            EditorMsg::TabSelected { doc, index } => {
                let table = match &doc {
                    DocKey::Record { table, .. } => Some(table.clone()),
                    _ => None,
                };
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(editor) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_mut())
                else {
                    return;
                };
                record_editor::select_tab(ui, editor, &open.project, index);
                if let Some(table) = table {
                    self.remembered_tabs
                        .insert(table, editor.active_tab_base_caption());
                    if let Some(key) = self.current_project_key.clone() {
                        let tabs = self.remembered_tabs.clone();
                        self.settings.set_tabs(&key, tabs);
                        self.save_settings(ui);
                    }
                }
            }
            EditorMsg::SectionTab { doc, tab, section } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                if let Some(editor) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_mut())
                {
                    record_editor::select_section_tab(ui, editor, &open.project, tab, section);
                }
            }
            EditorMsg::Resize { doc, width } => {
                let (width, height) = if width > 0 {
                    (width, None)
                } else {
                    // A record editor restored or built while its document tab is inactive
                    // is laid out while hidden; `widget_rect` reports nothing for hidden
                    // widgets, so take the shared document-content rect from any visible
                    // document panel instead of falling back to the design width.
                    let root = self
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.editor.as_ref())
                        .map(|editor| editor.root);
                    let rect = root.and_then(|root| ui.widget_rect(root)).or_else(|| {
                        self.documents
                            .iter()
                            .find_map(|document| ui.widget_rect(document.panel))
                    });
                    match rect.filter(|rect| rect.width > 40) {
                        Some(rect) => (rect.width, Some(rect.height)),
                        None => (850, None),
                    }
                };
                if let Some(editor) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_mut())
                {
                    record_editor::layout_editor_in(ui, editor, width, height);
                }
            }
            EditorMsg::FocusChanged { new } => {
                crate::editor::grid_ops::finish_pending_row_on_focus(self, ui, new);
                for document in &mut self.documents {
                    if document.editor.is_some()
                        || document
                            .map
                            .as_ref()
                            .is_some_and(|map| map.edit.editing.is_some())
                    {
                        document.undo.seal();
                    }
                }
                let tree = Some(self.project_tree.id());
                let filter = Some(self.tree.filter_edit_id());
                self.tree_focused.store(
                    new.is_some() && (new == tree || new == filter),
                    Ordering::Relaxed,
                );
                self.git_focused.store(
                    ui.contains_focus(self.git_panel) && self.git.repo_root.is_some(),
                    Ordering::Relaxed,
                );
                let quest = new.is_some_and(|id| {
                    self.documents.iter().any(|document| {
                        document
                            .quest
                            .as_ref()
                            .is_some_and(|quest| quest.memo.id() == id)
                    })
                });
                self.quest_focused.store(quest, Ordering::Relaxed);
                let try_it = new.is_some_and(|id| {
                    self.documents.iter().any(|document| {
                        document
                            .gui_try_it
                            .as_ref()
                            .is_some_and(|state| state.canvas.id() == id)
                    })
                });
                self.try_it_focused.store(try_it, Ordering::Relaxed);
                self.refresh_help_after_focus(ui, new);
                git_panel::focus_changed(self, ui, new);
                self.refresh_commands(ui);
            }
            EditorMsg::ToggleHelp { doc } => {
                if let Some(editor) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_mut())
                {
                    record_editor::toggle_help(ui, editor);
                }
            }
            EditorMsg::ShowOnMap {
                doc,
                map_path,
                x_path,
                y_path,
                master_list,
            } => {
                let resolved = {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    let Some(editor) = self
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.editor.as_ref())
                    else {
                        return;
                    };
                    let (map_path, x_path, y_path) =
                        crate::editor::coord_picker::resolve_master_paths(
                            editor,
                            master_list.as_ref(),
                            map_path,
                            x_path,
                            y_path,
                        );
                    let map_value = edit::value_at(&open.project, &editor.target, &map_path).ok();
                    let key = match map_value {
                        Some(Value::Ref(RefValue::Key(key))) => Some(key),
                        Some(Value::Int(id)) => u32::try_from(id).ok().and_then(|id| {
                            open.project
                                .lock
                                .table("maps")
                                .and_then(|lock| lock.key_of(id))
                                .cloned()
                        }),
                        _ => None,
                    };
                    let x = match edit::value_at(&open.project, &editor.target, &x_path) {
                        Ok(Value::Int(value)) => {
                            value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
                        }
                        _ => 0,
                    };
                    let y = match edit::value_at(&open.project, &editor.target, &y_path) {
                        Ok(Value::Int(value)) => {
                            value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
                        }
                        _ => 0,
                    };
                    key.map(|key| (key, x, y))
                };
                match resolved {
                    Some((key, x, y)) => self.open_map_at(ui, &key, Some((x, y))),
                    None => status::set_message(ui, self.status, "No map is set"),
                }
            }
            EditorMsg::PickOnMap {
                doc,
                map_path,
                x_path,
                y_path,
                master_list,
                x_bounds,
                y_bounds,
                refresh_path,
            } => {
                self.open_coord_picker_for(
                    ui,
                    EditorMsg::PickOnMap {
                        doc,
                        map_path,
                        x_path,
                        y_path,
                        master_list,
                        x_bounds,
                        y_bounds,
                        refresh_path,
                    },
                );
            }
            EditorMsg::GridContext {
                doc,
                path,
                row,
                col,
                point,
            } => {
                crate::editor::grid_ops::show_grid_menu(self, ui, doc, path, row, col, point);
            }
            EditorMsg::OpenRefList {
                doc,
                list_path,
                field_name,
                row,
            } => {
                let service = self.ref_ui.service();
                let owner = self.form;
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(editor) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_mut())
                else {
                    return;
                };
                let row = if row == usize::MAX {
                    editor
                        .master_details
                        .get(&list_path)
                        .map_or(usize::MAX, |detail| detail.selected_row.get())
                } else {
                    row
                };
                if !record_editor::open_ref_list_modal(
                    ui,
                    owner,
                    editor,
                    &open.project,
                    service,
                    &doc,
                    &list_path,
                    &field_name,
                    row,
                ) {
                    status::set_message(ui, self.status, "The slot dialog is already open");
                }
            }
            EditorMsg::RefListFilter { doc, text } => {
                if let Some(editor) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_mut())
                {
                    record_editor::filter_ref_list(ui, editor, text);
                }
            }
            EditorMsg::RefListToggle { doc, row, checked } => {
                let outcome = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_mut())
                    .map(|editor| record_editor::toggle_ref_list(ui, editor, row, checked));
                match outcome {
                    Some(Err(message)) => status::set_message(ui, self.status, message),
                    Some(Ok(())) => {
                        status::set_message(ui, self.status, String::new());
                    }
                    None => {}
                }
            }
            EditorMsg::RefListClear { doc } => {
                if let Some(editor) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_mut())
                {
                    record_editor::clear_ref_list(ui, editor);
                }
            }
            EditorMsg::RefListResult { doc, result } => {
                let outcome = {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    let Some(editor) = self
                        .documents
                        .iter_mut()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.editor.as_mut())
                    else {
                        return;
                    };
                    record_editor::finish_ref_list_modal(ui, editor, &open.project, result)
                };
                if let Some((command, list_path)) = outcome {
                    match self.execute_command(ui, &doc, command, false) {
                        Ok(()) => {
                            self.refresh_fields_for_doc(ui, &doc);
                            self.refresh_grid_for_doc(ui, &doc, &list_path);
                        }
                        Err(message) => status::set_message(ui, self.status, message),
                    }
                }
            }
            EditorMsg::OpenRef { doc, path } => {
                let resolved = {
                    let Some(open) = self.open.as_ref() else {
                        return;
                    };
                    self.documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.editor.as_ref())
                        .and_then(|editor| {
                            record_editor::ref_open_target(&open.project, editor, &path)
                        })
                };
                if let Some((table, key)) = resolved {
                    self.open_record_ref(ui, &table, &key);
                    return;
                }
                let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
                    return;
                };
                let Some(target) = record_target_for(&doc) else {
                    return;
                };
                let result = edit::reference_info(&project, &target, &path);
                match result {
                    Ok(Some(info)) => match info.value {
                        Value::Ref(RefValue::Key(key)) => match info.table {
                            Some(table) => self.open_record_ref(ui, &table, &key),
                            None => status::set_message(
                                ui,
                                self.status,
                                crate::display::no_reference_target_message(
                                    &project, &target, &path,
                                ),
                            ),
                        },
                        Value::Ref(RefValue::None) => {
                            status::set_message(ui, self.status, "No reference set");
                        }
                        Value::Ref(RefValue::Dangling(id)) => {
                            let message = if info.quest_behavior {
                                format!("{id} (no quest with this number)")
                            } else {
                                format!("That record no longer exists (number {id})")
                            };
                            status::set_message(ui, self.status, message);
                        }
                        _ => status::set_message(ui, self.status, "No reference set"),
                    },
                    Ok(None) => status::set_message(ui, self.status, "Not a reference field"),
                    Err(error) => {
                        status::set_message(ui, self.status, format!("Edit failed: {error}"));
                    }
                }
            }
            EditorMsg::AttachSource { doc } => {
                self.open_attach_picker(ui, doc);
            }
            EditorMsg::OpenSource { source, state } => match source {
                Source::Record { table, key } => self.open_record_ref(ui, &table, &key),
                Source::Attached {
                    owner_table,
                    owner_key,
                    ..
                } => self.open_record_ref(ui, &owner_table, &owner_key),
                Source::Map { key, site } => {
                    let tile = self.open.as_ref().and_then(|open| {
                        let map = open.project.map_documents.get(&key)?;
                        let schema = open.project.map_schema()?;
                        eostudio_core::map_model::entity_record_coord(
                            map,
                            schema,
                            &site.layer,
                            site.index,
                        )
                    });
                    self.open_map_at_preview(ui, &key, tile);
                }
                Source::Quest { key, .. } => {
                    self.open_quest_at_preview(ui, &key, None, state.as_deref());
                }
            },
        }
    }

    /// Opens a map document, or reactivates an existing one, optionally
    /// centring on a tile and highlighting it briefly.
    pub(crate) fn open_map_at(&mut self, ui: &mut Ui<Msg>, key: &Key, tile: Option<(i32, i32)>) {
        self.open_map_at_with_view_mode(ui, key, tile, false, None, None);
    }

    /// Opens a map in the preview tab (single-click navigation).
    pub(crate) fn open_map_at_preview(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &Key,
        tile: Option<(i32, i32)>,
    ) {
        self.open_map_at_with_view_mode(ui, key, tile, true, None, None);
    }

    /// Opens or reactivates a map for navigation from Problems or a reference:
    /// an already open map keeps its view unless the target tile is off-screen,
    /// in which case the map pans to centre it without changing zoom.
    pub(crate) fn reveal_map_at(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &Key,
        tile: Option<(i32, i32)>,
        preview: bool,
    ) {
        let exists = self
            .open
            .as_ref()
            .is_some_and(|open| open.project.map_documents.contains_key(key));
        if !exists {
            status::set_message(ui, self.status, "Map not found");
            return;
        }
        let doc_key = DocKey::Map(key.clone());
        if let Some(index) = self.documents.iter().position(|doc| doc.key == doc_key) {
            if !self.navigating_history && tile.is_some() {
                let mut extra = crate::map_edit::history::HistoryEntry::for_doc(doc_key.clone());
                extra.tile = tile;
                extra.view = self.settings.map_view.clone();
                crate::map_edit::history::record_navigation(self, ui, doc_key.clone(), Some(extra));
            }
            self.last_map_key = Some(key.clone());
            let panel = self.documents[index].panel;
            ui.activate_panel(panel);
            {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(map_doc) = document.map.as_mut() else {
                    return;
                };
                match tile {
                    Some(tile) => {
                        map_doc::reveal_tile(ui, map_doc, map, &open.project, source, tile);
                    }
                    None => map_doc::refresh_hover(ui, map_doc, map, &open.project, source),
                }
            }
            self.focus_document(ui, &doc_key);
            self.refresh_commands(ui);
            let title = document_title(
                self.open.as_ref().map(|open| open.project.as_ref()),
                &doc_key,
            );
            status::set_message(ui, self.status, format!("Opened {title}"));
            return;
        }
        if preview {
            self.open_map_at_preview(ui, key, tile);
        } else {
            self.open_map_at(ui, key, tile);
        }
    }

    /// Opens or reactivates a map, optionally restoring a history entry's view
    /// toggles and active layer.
    pub(crate) fn open_map_at_with_view(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &Key,
        tile: Option<(i32, i32)>,
        view: Option<&map_doc::MapViewState>,
        active_layer: Option<&crate::map_edit::layers::LayerId>,
    ) {
        self.open_map_at_with_view_mode(ui, key, tile, false, view, active_layer);
    }

    fn open_map_at_with_view_mode(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &Key,
        tile: Option<(i32, i32)>,
        preview: bool,
        view: Option<&map_doc::MapViewState>,
        active_layer: Option<&crate::map_edit::layers::LayerId>,
    ) {
        let exists = self
            .open
            .as_ref()
            .is_some_and(|open| open.project.map_documents.contains_key(key));
        if !exists {
            status::set_message(ui, self.status, "Map not found");
            return;
        }
        let doc_key = DocKey::Map(key.clone());
        if !self.navigating_history {
            let mut extra = crate::map_edit::history::HistoryEntry::for_doc(doc_key.clone());
            extra.tile = tile;
            extra.view = view
                .cloned()
                .unwrap_or_else(|| self.settings.map_view.clone());
            extra.active_layer = active_layer.cloned();
            let same_map_without_tile =
                tile.is_none() && self.active_document_key(ui).as_ref() == Some(&doc_key);
            if !same_map_without_tile {
                crate::map_edit::history::record_navigation(self, ui, doc_key.clone(), Some(extra));
            }
        }
        if let Some(index) = self.documents.iter().position(|doc| doc.key == doc_key) {
            if !preview {
                self.promote_preview_index(ui, index);
            }
            self.last_map_key = Some(key.clone());
            let panel = self.documents[index].panel;
            ui.activate_panel(panel);
            {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(map_doc) = document.map.as_mut() else {
                    return;
                };
                if let Some(view) = view {
                    map_doc::apply_view_state(ui, map_doc, map, &open.project, source, view);
                }
                if let Some(layer) = active_layer
                    && map_doc.layer_entries.iter().any(|entry| &entry.id == layer)
                {
                    map_doc.edit.active_layer = layer.clone();
                }
                if tile.is_some() {
                    map_doc::center_on(ui, map_doc, map, &open.project, source, tile);
                } else {
                    map_doc::refresh_hover(ui, map_doc, map, &open.project, source);
                }
            }
            if view.is_some() || active_layer.is_some() {
                self.refresh_map_after_change(ui, index, true);
            }
            self.focus_document(ui, &doc_key);
            self.refresh_commands(ui);
            let title = document_title(
                self.open.as_ref().map(|open| open.project.as_ref()),
                &doc_key,
            );
            status::set_message(ui, self.status, format!("Opened {title}"));
            return;
        }
        if preview {
            self.reserve_preview_tab(ui);
        }
        self.open_map_document(ui, key, tile, preview, view, active_layer);
    }

    fn open_map_document(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &Key,
        tile: Option<(i32, i32)>,
        preview: bool,
        view: Option<&map_doc::MapViewState>,
        active_layer: Option<&crate::map_edit::layers::LayerId>,
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        if !open.project.map_documents.contains_key(key) {
            status::set_message(ui, self.status, "Map not found");
            return;
        }
        let Some(source) = self.bitmaps.as_ref() else {
            status::set_message(ui, self.status, "Graphics source is not ready");
            return;
        };
        let doc_key = DocKey::Map(key.clone());
        self.last_map_key = Some(key.clone());
        let title = document_title(Some(&open.project), &doc_key);
        let initial_view = view
            .cloned()
            .unwrap_or_else(|| self.settings.map_view.clone());
        let thumbs = self.ref_ui.service();
        let (panel, mut map_doc) = map_doc::build_map_document_with_thumbs(
            ui,
            self.dock,
            key,
            &open.project,
            source,
            tile,
            tile,
            &initial_view,
            thumbs,
        );
        let mut layer_changed = false;
        if let Some(layer) = active_layer
            && map_doc.layer_entries.iter().any(|entry| &entry.id == layer)
        {
            map_doc.edit.active_layer = layer.clone();
            layer_changed = true;
        }
        map_doc.edit.apply_shared(&self.map_edit_shared);
        if let Some(schema) = open.project.map_schema() {
            map_doc.edit.ensure_defaults(&open.project, schema);
        }
        self.documents.push(Document::new(
            doc_key.clone(),
            panel,
            None,
            Some(map_doc),
            None,
        ));
        self.mark_document_preview(ui, &doc_key, preview);
        if layer_changed {
            let index = self.documents.len().saturating_sub(1);
            self.refresh_map_after_change(ui, index, true);
        }
        ui.activate_panel(panel);
        self.focus_document(ui, &doc_key);
        self.refresh_window_menu(ui);
        self.refresh_commands(ui);
        self.sync_caption(ui);
        status::set_message(ui, self.status, format!("Opened {title}"));
    }

    fn activate_map_tile(
        &mut self,
        ui: &mut Ui<Msg>,
        from_key: &Key,
        tile: (i32, i32),
        chosen_entry: Option<usize>,
    ) {
        let entries = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let Some(map) = open.project.map_documents.get(from_key) else {
                return;
            };
            map_doc::activation_entries(&open.project, map, tile)
        };
        if entries.is_empty() {
            return;
        }
        if let Some(index) = chosen_entry
            && let Some(entry) = entries.get(index)
        {
            let target = entry.target.clone();
            self.open_tile_target(ui, &target, Some(from_key));
            return;
        }
        if entries.len() == 1 {
            self.open_tile_target(ui, &entries[0].target, Some(from_key));
            return;
        }
        let doc_key = DocKey::Map(from_key.clone());
        let viewport = self
            .documents
            .iter()
            .find(|document| document.key == doc_key)
            .and_then(|document| document.map.as_ref())
            .map(|map| map.viewport);
        let Some(viewport) = viewport else {
            return;
        };
        self.map_pick_targets = entries.iter().map(|entry| entry.target.clone()).collect();
        self.map_pick_from = Some(from_key.clone());
        map_doc::open_activation_picker(ui, self.map_pick, viewport, &entries);
    }

    fn follow_warp(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, tile: (i32, i32)) {
        let DocKey::Map(map_key) = doc else {
            return;
        };
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(map_key) else {
            return;
        };
        let target = map_doc::activation_entries(&open.project, map, tile)
            .into_iter()
            .find(|entry| matches!(entry.target, map_doc::TileTarget::Map { .. }))
            .map(|entry| entry.target);
        if let Some(target) = target {
            self.open_tile_target(ui, &target, Some(map_key));
        }
    }

    fn open_tile_target(
        &mut self,
        ui: &mut Ui<Msg>,
        target: &map_doc::TileTarget,
        from_key: Option<&Key>,
    ) {
        match target {
            map_doc::TileTarget::Map { key, tile } => {
                if let Some(from_key) = from_key {
                    crate::map_edit::history::follow_warp(self, ui, from_key, key, *tile);
                } else {
                    self.open_map_at(ui, key, Some(*tile));
                }
            }
            map_doc::TileTarget::Npc(key) => {
                self.open_record_ref_persistent(ui, "npcs", key);
            }
            map_doc::TileTarget::Item(key) => {
                self.open_record_ref_persistent(ui, "items", key);
            }
        }
    }

    fn handle_map_message(&mut self, ui: &mut Ui<Msg>, message: MapMsg) {
        let message = match message {
            MapMsg::BrushShapeResult { form } => {
                if self
                    .brush_shape_dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.form == form)
                {
                    self.brush_shape_dialog = None;
                }
                return;
            }
            MapMsg::PaletteHint { hint, value } => {
                let changed = self
                    .palette_dock
                    .as_ref()
                    .is_some_and(|palette| palette.hovered != value || palette.hover_hint != hint);
                if let Some(palette) = self.palette_dock.as_mut()
                    && changed
                {
                    crate::map_edit::palette::set_hover(ui, palette, value, &hint);
                }
                self.set_status_hint(ui, &hint);
                return;
            }
            MapMsg::Edit { doc, edit } => {
                let activates_palette = matches!(
                    &edit,
                    crate::map_edit::MapEditMsg::SetActiveLayer(_)
                        | crate::map_edit::MapEditMsg::CopyLayer { .. }
                );
                crate::map_edit::handle_edit(self, ui, &doc, edit);
                if activates_palette {
                    self.request_palette_tab();
                }
                self.refresh_commands(ui);
                return;
            }
            MapMsg::FollowWarp { doc, tile } => {
                self.follow_warp(ui, &doc, tile);
                self.refresh_commands(ui);
                return;
            }
            MapMsg::WarpPictureRest { doc, token } => {
                crate::map_doc::handle_warp_picture_rest(self, ui, &doc, token);
                return;
            }
            MapMsg::WarpPictureReady { doc, key, image } => {
                crate::map_doc::handle_warp_picture_ready(self, ui, &doc, key, image);
                return;
            }
            MapMsg::SetOpacity { doc, spec, marker } => {
                let Some(index) = self
                    .documents
                    .iter()
                    .position(|document| document.key == doc)
                else {
                    return;
                };
                let Some(state) = self.documents[index].map.as_ref() else {
                    return;
                };
                let mut view = map_doc::view_state(state);
                if let Some(spec) = spec {
                    view.spec_opacity = spec.clamp(
                        eostudio_render::map::OPACITY_MIN,
                        eostudio_render::map::OPACITY_MAX,
                    );
                }
                if let Some(marker) = marker {
                    view.marker_opacity = marker.clamp(
                        eostudio_render::map::OPACITY_MIN,
                        eostudio_render::map::OPACITY_MAX,
                    );
                }
                self.apply_map_view_change(ui, view);
                self.refresh_commands(ui);
                return;
            }
            MapMsg::MinimapMouse { event } => {
                match event.kind {
                    bevel::MouseKind::Enter | bevel::MouseKind::Move => {
                        self.set_status_hint(ui, "Click or drag to move the map view")
                    }
                    bevel::MouseKind::Leave => self.clear_status_hint(ui),
                    _ => {}
                }
                crate::map_edit::minimap::handle_mouse(self, ui, event);
                self.refresh_commands(ui);
                return;
            }
            MapMsg::MinimapResize { size } => {
                if let Some(dock) = self.minimap_dock.as_mut() {
                    let size = (size.width.max(1), size.height.max(1));
                    if dock.size != size {
                        dock.size = size;
                        dock.last_signature = None;
                        dock.last_draw = None;
                        dock.pending_signature = None;
                    }
                }
                return;
            }
            MapMsg::MinimapTick => {
                if let Some(dock) = self.minimap_dock.as_mut() {
                    dock.timer = None;
                    dock.last_draw = None;
                }
                return;
            }
            other => other,
        };
        if let MapMsg::Mouse { doc, event } = &message
            && matches!(
                event.kind,
                bevel::MouseKind::Down(
                    bevel::MouseButton::Left
                        | bevel::MouseButton::Back
                        | bevel::MouseButton::Forward
                ) | bevel::MouseKind::Move
                    | bevel::MouseKind::Leave
                    | bevel::MouseKind::Up(bevel::MouseButton::Left)
            )
        {
            let eyedropper_pick =
                matches!(event.kind, bevel::MouseKind::Down(bevel::MouseButton::Left))
                    && self
                        .documents
                        .iter()
                        .find(|document| &document.key == doc)
                        .and_then(|document| document.map.as_ref())
                        .is_some_and(|map| {
                            map.edit.tool == crate::map_edit::tools::Tool::EyeDropper
                        });
            crate::map_edit::handle_mouse(self, ui, doc, *event);
            if eyedropper_pick {
                self.request_palette_tab();
            }
        }
        match message {
            MapMsg::PickActivation(row) => {
                if !self.map_edit_choices.is_empty() {
                    let choices = std::mem::take(&mut self.map_edit_choices);
                    self.map_pick_targets.clear();
                    self.map_pick_from = None;
                    ui.close_pick_list(self.map_pick);
                    if let Some(choice) = choices.get(row).cloned() {
                        crate::map_edit::entity_edit::apply_choice(self, ui, choice);
                    }
                    return;
                }
                let target = self.map_pick_targets.get(row).cloned();
                self.map_pick_targets.clear();
                let from_key = self.map_pick_from.take();
                ui.close_pick_list(self.map_pick);
                if let Some(target) = target {
                    self.open_tile_target(ui, &target, from_key.as_ref());
                }
                return;
            }
            MapMsg::PickCancel => {
                self.map_pick_targets.clear();
                self.map_pick_from = None;
                self.map_edit_choices.clear();
                ui.close_pick_list(self.map_pick);
                return;
            }
            MapMsg::EntityFilter { doc, text } => {
                self.map_entity_filter(ui, &doc, text);
                return;
            }
            MapMsg::EntityActivate { doc, node } => {
                self.map_entity_activate(ui, &doc, node);
                return;
            }
            MapMsg::EntityClick { doc, node } => {
                self.map_entity_click(ui, &doc, node);
                return;
            }
            MapMsg::EntityHover { doc, node } => {
                self.map_entity_hover(ui, &doc, node);
                return;
            }
            MapMsg::EntityOpen { doc, node } => {
                self.map_entity_open(ui, &doc, node);
                return;
            }
            MapMsg::LeadActivate { doc, row } => {
                properties::handle_lead_activate(self, ui, &doc, row);
                return;
            }
            MapMsg::CreateReturnWarp { doc, tile } => {
                crate::map_edit::warps::create_return_warp_request(self, ui, &doc, tile);
                return;
            }
            MapMsg::ReturnWarpResult { result } => {
                crate::map_edit::warps::handle_prompt_result(self, ui, result);
                return;
            }
            MapMsg::LandingMoveResult { result } => {
                crate::map_edit::warps::handle_landing_move_result(self, ui, result);
                return;
            }
            MapMsg::EntityExpand { doc, node } => {
                self.map_entity_expand(ui, &doc, node, true);
                return;
            }
            MapMsg::EntityCollapse { doc, node } => {
                self.map_entity_expand(ui, &doc, node, false);
                return;
            }
            MapMsg::HeaderEdit {
                doc,
                path,
                value,
                coalesce,
            } => {
                self.map_header_edit(ui, &doc, path, value, coalesce);
                return;
            }
            MapMsg::ResizeRequest { doc } => {
                let doc = self.current_map_key(ui).map(DocKey::Map).unwrap_or(doc);
                self.map_resize_request(ui, &doc);
                return;
            }
            MapMsg::ResizeResult {
                doc,
                width,
                height,
                anchor,
                result,
            } => {
                self.map_resize_dialog = None;
                if result == bevel::ModalResult::Ok {
                    self.apply_map_resize(ui, &doc, width, height, anchor);
                } else {
                    status::set_message(ui, self.status, "Resize canceled");
                    self.refresh_properties_dock(ui);
                }
                return;
            }
            MapMsg::ResizeAnchor { anchor, .. } => {
                if let Some(dock) = self.properties_dock.as_mut() {
                    dock.anchor = anchor;
                    self.refresh_properties_dock(ui);
                }
                return;
            }
            MapMsg::ResizeAnchorMove { dx, dy, .. } => {
                if let Some(dock) = self.properties_dock.as_mut() {
                    dock.anchor = dock.anchor.moved(dx, dy);
                    self.refresh_properties_dock(ui);
                }
                return;
            }
            _ => {}
        }
        let view_changed = matches!(
            &message,
            MapMsg::ToggleLayer { .. }
                | MapMsg::ToggleOverlays { .. }
                | MapMsg::ToggleAnimate { .. }
                | MapMsg::ToggleGrid { .. }
                | MapMsg::ToggleSpecs { .. }
                | MapMsg::ToggleWalkability { .. }
        );
        let doc = match &message {
            MapMsg::Mouse { doc, .. }
            | MapMsg::Key { doc, .. }
            | MapMsg::Resize { doc, .. }
            | MapMsg::Frame { doc, .. }
            | MapMsg::ToggleLayer { doc, .. }
            | MapMsg::ToggleOverlays { doc, .. }
            | MapMsg::ToggleAnimate { doc, .. }
            | MapMsg::ToggleGrid { doc, .. }
            | MapMsg::ToggleSpecs { doc, .. }
            | MapMsg::ToggleWalkability { doc, .. }
            | MapMsg::SetOpacity { doc, .. }
            | MapMsg::SetZoom { doc, .. }
            | MapMsg::ZoomIn { doc, .. }
            | MapMsg::ZoomOut { doc, .. }
            | MapMsg::ZoomActual { doc, .. }
            | MapMsg::CenterOn { doc, .. }
            | MapMsg::HighlightExpired { doc, .. }
            | MapMsg::Edit { doc, .. }
            | MapMsg::FollowWarp { doc, .. } => doc.clone(),
            MapMsg::PickActivation(_)
            | MapMsg::PickCancel
            | MapMsg::EntityFilter { .. }
            | MapMsg::EntityActivate { .. }
            | MapMsg::EntityClick { .. }
            | MapMsg::EntityHover { .. }
            | MapMsg::EntityOpen { .. }
            | MapMsg::LeadActivate { .. }
            | MapMsg::CreateReturnWarp { .. }
            | MapMsg::ReturnWarpResult { .. }
            | MapMsg::LandingMoveResult { .. }
            | MapMsg::WarpPictureRest { .. }
            | MapMsg::WarpPictureReady { .. }
            | MapMsg::EntityExpand { .. }
            | MapMsg::EntityCollapse { .. }
            | MapMsg::HeaderEdit { .. }
            | MapMsg::ResizeRequest { .. }
            | MapMsg::ResizeResult { .. }
            | MapMsg::ResizeAnchor { .. }
            | MapMsg::ResizeAnchorMove { .. }
            | MapMsg::DoorKeySelect { .. }
            | MapMsg::DoorKeyCell { .. }
            | MapMsg::DoorKeyAdd { .. }
            | MapMsg::DoorKeyRemove { .. }
            | MapMsg::BrushShapeResult { .. }
            | MapMsg::MinimapMouse { .. }
            | MapMsg::MinimapResize { .. }
            | MapMsg::MinimapTick
            | MapMsg::PaletteHint { .. } => return,
        };
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.key == doc)
        else {
            return;
        };
        let map_key = match &self.documents[index].key {
            DocKey::Map(key) => key.clone(),
            _ => return,
        };
        let mut frame_tick = false;
        let mut activation_entry = None;
        let map_mouse_event = match &message {
            MapMsg::Mouse { event, .. } => Some(event.kind),
            _ => None,
        };
        let activation = match message {
            MapMsg::PickActivation(_)
            | MapMsg::PickCancel
            | MapMsg::EntityFilter { .. }
            | MapMsg::EntityActivate { .. }
            | MapMsg::EntityClick { .. }
            | MapMsg::EntityHover { .. }
            | MapMsg::EntityOpen { .. }
            | MapMsg::LeadActivate { .. }
            | MapMsg::CreateReturnWarp { .. }
            | MapMsg::ReturnWarpResult { .. }
            | MapMsg::LandingMoveResult { .. }
            | MapMsg::WarpPictureRest { .. }
            | MapMsg::WarpPictureReady { .. }
            | MapMsg::EntityExpand { .. }
            | MapMsg::EntityCollapse { .. }
            | MapMsg::HeaderEdit { .. }
            | MapMsg::ResizeRequest { .. }
            | MapMsg::ResizeResult { .. }
            | MapMsg::ResizeAnchor { .. }
            | MapMsg::ResizeAnchorMove { .. }
            | MapMsg::DoorKeySelect { .. }
            | MapMsg::DoorKeyCell { .. }
            | MapMsg::DoorKeyAdd { .. }
            | MapMsg::DoorKeyRemove { .. }
            | MapMsg::BrushShapeResult { .. }
            | MapMsg::FollowWarp { .. }
            | MapMsg::MinimapMouse { .. }
            | MapMsg::MinimapResize { .. }
            | MapMsg::MinimapTick
            | MapMsg::PaletteHint { .. } => return,
            MapMsg::Mouse { event, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                let activation =
                    map_doc::handle_mouse(ui, state, map, &open.project, source, event);
                activation_entry = state.take_activation_entry();
                activation
            }
            MapMsg::Key { event, .. } => {
                let doc_key = DocKey::Map(map_key.clone());
                if crate::map_edit::handle_key(self, ui, &doc_key, &event) {
                    return;
                }
                let tool_shortcut = event.pressed
                    && !event.modifiers.ctrl
                    && !event.modifiers.alt
                    && !event.modifiers.logo
                    && matches!(
                        event.key,
                        bevel::Key::Char(ch)
                            if crate::map_edit::tools::Tool::from_shortcut(ch).is_some()
                    );
                if tool_shortcut {
                    self.finish_live_map_strokes(ui);
                }
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                let activation = map_doc::handle_key(ui, state, map, &open.project, source, &event);
                if tool_shortcut {
                    self.refresh_commands(ui);
                }
                activation
            }
            MapMsg::Resize { size, .. } => {
                // A hidden map tab must keep its camera/size for when it is
                // activated again; layout changes while another document is
                // active must not recentre it.
                let active = ui[self.dock].active_document_id().map(str::to_owned);
                let panel_id = self.documents[index].key.panel_id();
                if active.as_deref() != Some(panel_id.as_str()) {
                    return;
                }
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::handle_resize(ui, state, map, &open.project, source, size);
                None
            }
            MapMsg::Frame { since, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::handle_frame(ui, state, map, &open.project, source, since);
                frame_tick = true;
                None
            }
            MapMsg::ToggleLayer { layer, visible, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::set_layer_visible(ui, state, map, &open.project, source, layer, visible);
                None
            }
            MapMsg::ToggleOverlays { visible, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::set_editor_overlays(ui, state, map, &open.project, source, visible);
                None
            }
            MapMsg::ToggleAnimate { animate, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::set_animate(ui, state, map, &open.project, source, animate);
                None
            }
            MapMsg::SetZoom { zoom, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::set_zoom(ui, state, map, &open.project, source, zoom);
                None
            }
            MapMsg::ZoomIn { .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::zoom_in(ui, state, map, &open.project, source);
                None
            }
            MapMsg::ZoomOut { .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::zoom_out(ui, state, map, &open.project, source);
                None
            }
            MapMsg::ZoomActual { .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::zoom_actual(ui, state, map, &open.project, source);
                None
            }
            MapMsg::ToggleGrid { visible, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::set_iso_grid(ui, state, map, &open.project, source, visible);
                None
            }
            MapMsg::ToggleSpecs { visible, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::set_specs(ui, state, map, &open.project, source, visible);
                None
            }
            MapMsg::ToggleWalkability { visible, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::set_walkability(ui, state, map, &open.project, source, visible);
                None
            }
            MapMsg::CenterOn { tile, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::center_on(ui, state, map, &open.project, source, tile);
                None
            }
            MapMsg::HighlightExpired { token, .. } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(source) = self.bitmaps.as_ref() else {
                    return;
                };
                let Some(map) = open.project.map_documents.get(&map_key) else {
                    return;
                };
                let Some(document) = self.documents.get_mut(index) else {
                    return;
                };
                let Some(state) = document.map.as_mut() else {
                    return;
                };
                map_doc::expire_highlight(ui, state, map, &open.project, source, token);
                None
            }
            MapMsg::Edit { .. } | MapMsg::SetOpacity { .. } => None,
        };
        if frame_tick {
            self.update_map_palette_animation(ui, &map_key);
        }
        if view_changed
            && let Some(view) = self
                .documents
                .get(index)
                .and_then(|document| document.map.as_ref())
                .map(map_doc::view_state)
        {
            self.apply_map_view_change(ui, view);
        }
        if let Some(kind) = map_mouse_event
            && matches!(
                kind,
                bevel::MouseKind::Move | bevel::MouseKind::Enter | bevel::MouseKind::Leave
            )
        {
            let hint = self
                .documents
                .get(index)
                .and_then(|document| document.map.as_ref())
                .and_then(|map| map.pointer_hint());
            match hint {
                Some(hint) if !hint.is_empty() => self.set_status_hint(ui, &hint),
                _ => self.clear_status_hint(ui),
            }
        }
        if let Some(tile) = activation {
            self.activate_map_tile(ui, &map_key, tile, activation_entry);
        }
        self.refresh_commands(ui);
    }

    fn map_entity_filter(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, text: String) {
        let DocKey::Map(map_key) = doc else {
            return;
        };
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(map_key) else {
            return;
        };
        let Some(dock) = self.entity_list_dock.as_mut() else {
            return;
        };
        if dock.map_key != *map_key {
            return;
        }
        dock.filter_text = text;
        dock.selected_key = None;
        let thumbs = self.ref_ui.service();
        entity_list::refresh(ui, dock, &open.project, map, schema, thumbs);
    }

    fn map_entity_activate(
        &mut self,
        ui: &mut Ui<Msg>,
        _doc: &DocKey,
        node: Option<bevel::NodeId>,
    ) {
        let Some(dock) = self.entity_list_dock.as_mut() else {
            return;
        };
        let map_key = dock.map_key.clone();
        let tree = dock.tree;
        dock.selected_key = node.and_then(|node| ui[tree].key(node).map(str::to_owned));
        ui.activate_panel(dock.panel);
        if node.is_none() {
            return;
        }
        let Some(node_key) = dock.selected_key.clone() else {
            return;
        };
        // Arrow-key selection of a stack group row only selects it; clicking
        // the group row toggles it in map_entity_click.
        if node_key.starts_with("stack:") {
            return;
        }
        self.pick_entity_node(ui, &DocKey::Map(map_key), &node_key);
    }

    fn map_entity_hover(&mut self, ui: &mut Ui<Msg>, _doc: &DocKey, node: Option<bevel::NodeId>) {
        let Some(map_key) = self
            .entity_list_dock
            .as_ref()
            .map(|dock| dock.map_key.clone())
        else {
            return;
        };
        let Some(index) = self
            .documents
            .iter()
            .position(|document| matches!(&document.key, DocKey::Map(key) if key == &map_key))
        else {
            return;
        };
        let warped_index = node.and_then(|node| {
            let tree = self.entity_list_dock.as_ref()?.tree;
            let key = ui[tree].key(node)?;
            let (_, layer, record_index) = entity_list::parse_node_key(key)?;
            let schema = self.open.as_ref()?.project.map_schema()?;
            let def = schema.entity_layer(layer)?;
            (def.role.as_deref() == Some("warp")).then_some(record_index)
        });
        let changed = self.documents[index].map.as_mut().is_some_and(|map_doc| {
            let old = map_doc.hovered_entity_warp;
            map_doc.hovered_entity_warp = warped_index;
            old != warped_index
        });
        if changed {
            crate::map_edit::refresh_overlay_at(self, ui, index);
        }
    }

    fn map_entity_click(&mut self, ui: &mut Ui<Msg>, _doc: &DocKey, node: bevel::NodeId) {
        let Some(tree) = self.entity_list_dock.as_ref().map(|dock| dock.tree) else {
            return;
        };
        let Some(node_key) = ui[tree].key(node).map(str::to_owned) else {
            return;
        };
        let map_key = self
            .entity_list_dock
            .as_ref()
            .map(|dock| dock.map_key.clone());
        let Some(map_key) = map_key else {
            return;
        };
        let stack_group = node_key.starts_with("stack:");
        let expanded = self
            .entity_list_dock
            .as_ref()
            .is_some_and(|dock| dock.expanded.contains(&node_key));
        if let Some(dock) = self.entity_list_dock.as_mut() {
            dock.selected_key = Some(node_key.clone());
            ui.activate_panel(dock.panel);
        }
        let doc = DocKey::Map(map_key);
        if stack_group {
            self.map_entity_expand(ui, &doc, node, !expanded);
            return;
        }
        self.pick_entity_node(ui, &doc, &node_key);
    }

    /// Loads one Entity List row/member into the brush panel, scrolls and
    /// marks its tile, and keeps the list focused. Shared loader with the eye
    /// dropper and the context menu's Copy <layer>.
    fn pick_entity_node(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, node_key: &str) {
        let DocKey::Map(map_key) = doc else {
            return;
        };
        let (tile, layer_key, record_index) = {
            let Some(dock) = self.entity_list_dock.as_ref() else {
                return;
            };
            if dock.map_key != *map_key {
                return;
            }
            let Some(tile) = entity_list::target_for_key(dock, node_key) else {
                return;
            };
            let Some((_, layer, index)) = entity_list::parse_node_key(node_key) else {
                return;
            };
            (tile, layer.to_owned(), index)
        };
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.key == *doc)
        else {
            return;
        };
        {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let Some(source) = self.bitmaps.as_ref() else {
                return;
            };
            let Some(map) = open.project.map_documents.get(map_key) else {
                return;
            };
            let Some(state) = self.documents[index].map.as_mut() else {
                return;
            };
            map_doc::reveal_tile(ui, state, map, &open.project, source, tile);
        }
        let loaded = crate::map_edit::context_menu::load_layer_at(
            self,
            doc,
            tile,
            &crate::map_edit::layers::LayerId::Entity(layer_key),
            Some(record_index),
        );
        if loaded {
            self.refresh_map_after_change(ui, index, true);
        }
    }

    fn map_entity_open(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, node: bevel::NodeId) {
        let map_key = match doc {
            DocKey::Map(key) => key.clone(),
            _ => return,
        };
        let Some(dock) = self.entity_list_dock.as_ref() else {
            return;
        };
        let Some(target) = ui[dock.tree]
            .key(node)
            .and_then(|key| dock.open_targets.get(key).cloned())
        else {
            crate::shell::status::set_message(ui, self.status, "This entity has nothing to open");
            return;
        };
        match target {
            entity_list::EntityOpenTarget::Map { key, tile } => {
                let target = map_doc::TileTarget::Map { key, tile };
                self.open_tile_target(ui, &target, Some(&map_key));
            }
            entity_list::EntityOpenTarget::Record { table, key } => {
                self.open_record_ref_persistent(ui, &table, &key);
            }
        }
    }

    fn map_entity_expand(
        &mut self,
        ui: &mut Ui<Msg>,
        _doc: &DocKey,
        node: bevel::NodeId,
        expand: bool,
    ) {
        let Some(map_key) = self
            .entity_list_dock
            .as_ref()
            .map(|dock| dock.map_key.clone())
        else {
            return;
        };
        let Some(tree) = self.entity_list_dock.as_ref().map(|dock| dock.tree) else {
            return;
        };
        let Some(node_key) = ui[tree].key(node).map(str::to_owned) else {
            return;
        };
        if let Some(dock) = self.entity_list_dock.as_mut() {
            if expand {
                dock.expanded.insert(node_key);
            } else {
                dock.expanded.remove(&node_key);
            }
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(&map_key) else {
            return;
        };
        let thumbs = self.ref_ui.service();
        if let Some(dock) = self.entity_list_dock.as_mut() {
            entity_list::refresh(ui, dock, &open.project, map, schema, thumbs);
        }
    }

    fn refresh_properties_dock(&mut self, ui: &mut Ui<Msg>) {
        let Some(map_key) = self.current_map_key(ui) else {
            return;
        };
        let revision = self
            .open
            .as_ref()
            .map(|open| open.project.revision())
            .unwrap_or(0);
        let needs_rebuild = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let Some(schema) = open.project.map_schema() else {
                return;
            };
            let Some(map) = open.project.map_documents.get(&map_key) else {
                return;
            };
            let Some(dock) = self.properties_dock.as_mut() else {
                return;
            };
            if dock.map_key != map_key {
                return;
            }
            if properties::refresh(
                ui,
                dock,
                map,
                schema,
                &self.music_names,
                &open.project,
                &open.refs,
                self.bitmaps.as_ref(),
            ) {
                true
            } else {
                dock.revision = revision;
                false
            }
        };
        if needs_rebuild {
            self.rebuild_properties_dock(ui, &map_key, revision);
        }
    }

    /// Rebuilds Map Properties contents when its clipped-entities notice row
    /// appears or disappears. The DockPanel itself stays in place, preserving
    /// closed, hidden, auto-hidden, floating, dock side and tab order.
    fn rebuild_properties_dock(&mut self, ui: &mut Ui<Msg>, map_key: &Key, revision: u64) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(schema) = open.project.map_schema() else {
            return;
        };
        let Some(map) = open.project.map_documents.get(map_key) else {
            return;
        };
        let Some(dock) = self.properties_dock.as_mut() else {
            return;
        };
        if dock.map_key != *map_key {
            return;
        }
        let doc_key = DocKey::Map(map_key.clone());
        crate::map_edit::properties::rebuild_contents(
            ui,
            dock,
            &doc_key,
            &open.project,
            &open.refs,
            map,
            schema,
            &self.music_names,
            self.bitmaps.as_ref(),
        );
        dock.revision = revision;
    }

    pub(crate) fn map_header_edit(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        path: FieldPath,
        value: Value,
        coalesce: bool,
    ) {
        let DocKey::Map(map_key) = doc else {
            return;
        };
        let old = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            match edit::map_header_value_at(&open.project, map_key, &path) {
                Ok(old) => old,
                Err(error) => {
                    status::set_message(ui, self.status, format!("Edit failed: {error}"));
                    self.refresh_properties_dock(ui);
                    return;
                }
            }
        };
        if old == value {
            self.refresh_properties_dock(ui);
            return;
        }
        let command = Command::SetMapHeader {
            map: map_key.clone(),
            path,
            old,
            new: value,
        };
        if let Err(message) = self.execute_command(ui, doc, command, coalesce) {
            status::set_message(ui, self.status, message);
            self.refresh_properties_dock(ui);
        }
    }

    fn map_resize_request(&mut self, ui: &mut Ui<Msg>, doc: &DocKey) {
        let DocKey::Map(map_key) = doc else {
            return;
        };
        let Some((width_tiles, height_tiles, anchor)) =
            self.properties_dock.as_ref().and_then(|dock| {
                if dock.map_key != *map_key {
                    return None;
                }
                let size = dock.size.as_ref()?;
                Some((
                    ui[size.width].get_value(),
                    ui[size.height].get_value(),
                    dock.anchor,
                ))
            })
        else {
            return;
        };
        let (width, height) = (width_tiles - 1, height_tiles - 1);
        let plan = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            match edit::plan_map_resize(&open.project, &open.refs, map_key, width, height, anchor) {
                Ok(plan) => plan,
                Err(error) => {
                    status::set_message(ui, self.status, format!("Resize failed: {error}"));
                    self.refresh_properties_dock(ui);
                    return;
                }
            }
        };
        let has_removals = plan.has_removals();
        let Some(command) = plan.command else {
            status::set_message(ui, self.status, "Map size unchanged");
            self.refresh_properties_dock(ui);
            return;
        };
        if has_removals {
            let Some(schema) = self
                .open
                .as_ref()
                .and_then(|open| open.project.map_schema())
                .cloned()
            else {
                return;
            };
            self.map_resize_dialog = Some(properties::show_resize_confirm_dialog(
                ui,
                self.form,
                doc,
                width_tiles,
                height_tiles,
                anchor,
                &schema,
                &plan.summary,
            ));
            return;
        }
        self.commit_map_resize(
            ui,
            doc,
            width_tiles,
            height_tiles,
            command,
            plan.summary,
            plan.shift,
        );
    }

    fn apply_map_resize(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        width_tiles: i32,
        height_tiles: i32,
        anchor: edit::MapResizeAnchor,
    ) {
        let DocKey::Map(map_key) = doc else {
            return;
        };
        let (width, height) = (width_tiles - 1, height_tiles - 1);
        let plan = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            match edit::plan_map_resize(&open.project, &open.refs, map_key, width, height, anchor) {
                Ok(plan) => plan,
                Err(error) => {
                    status::set_message(ui, self.status, format!("Resize failed: {error}"));
                    self.refresh_properties_dock(ui);
                    return;
                }
            }
        };
        let Some(command) = plan.command else {
            status::set_message(ui, self.status, "Map size unchanged");
            self.refresh_properties_dock(ui);
            return;
        };
        self.commit_map_resize(
            ui,
            doc,
            width_tiles,
            height_tiles,
            command,
            plan.summary,
            plan.shift,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_map_resize(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        width: i32,
        height: i32,
        command: Command,
        summary: edit::MapResizeSummary,
        shift: (i32, i32),
    ) {
        if let Err(message) = self.execute_command(ui, doc, command, false) {
            status::set_message(ui, self.status, message);
            self.refresh_properties_dock(ui);
            return;
        }
        if let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == doc)
            && let Some(seq) = self.documents[index].undo.latest_applied_seq()
            && let Some(state) = self.documents[index].map.as_mut()
        {
            state.resize_shifts.insert(seq, shift);
        }
        self.apply_map_resize_view_shift(ui, doc, shift);
        let removed = self
            .open
            .as_ref()
            .and_then(|open| {
                let schema = open.project.map_schema()?;
                Some(properties::resize_removal_lines(schema, &summary))
            })
            .unwrap_or_default();
        let mut message = if removed.is_empty() {
            format!("Resized map to {width}\u{00d7}{height}")
        } else {
            format!(
                "Resized map to {width}\u{00d7}{height}; removed {}",
                removed.join(", ")
            )
        };
        for notice in properties::resize_edge_notices(&summary) {
            message.push_str("; ");
            message.push_str(&notice);
        }
        status::set_message(ui, self.status, message);
        self.schedule_validation(ui, None, false);
    }

    fn apply_map_resize_view_shift(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, shift: (i32, i32)) {
        let DocKey::Map(map_key) = doc else {
            return;
        };
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == doc)
        else {
            return;
        };
        let (width, height) = {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let Some(schema) = open.project.map_schema() else {
                return;
            };
            let Some(map) = open.project.map_documents.get(map_key) else {
                return;
            };
            (
                eostudio_core::map_model::map_width(map, schema),
                eostudio_core::map_model::map_height(map, schema),
            )
        };
        let Some(state) = self.documents[index].map.as_mut() else {
            return;
        };
        map_doc::shift_remembered_tiles(state, shift, width, height);
        self.refresh_map_document(ui, doc);
        self.refresh_map_after_change(ui, index, false);
    }

    fn handle_preview_message(&mut self, ui: &mut Ui<Msg>, message: PreviewMsg) {
        if let PreviewMsg::ItemOutfitOpen { doc } = &message {
            crate::outfit::open_outfit_dialog(self, ui, doc);
            return;
        }
        if let PreviewMsg::ItemOutfitDialogClosed { doc } = &message {
            crate::outfit::close_outfit_dialog(self, ui, doc);
            return;
        }
        if let PreviewMsg::ItemOutfitPick { doc, slot } = &message {
            crate::outfit::open_outfit_dialog_picker(self, ui, doc, *slot);
            return;
        }
        if let PreviewMsg::ItemOutfitPicked { doc, row } = &message {
            crate::outfit::pick_outfit_dialog_row(self, ui, doc, *row);
            return;
        }
        if let PreviewMsg::ItemOutfitPickCancelled { doc } = &message {
            crate::outfit::cancel_outfit_dialog_picker(self, ui, doc);
            return;
        }
        let outfit_changed = crate::outfit::preview_message_changes_outfit(&message);
        let doc = message.doc().clone();
        let Some(index) = self
            .documents
            .iter()
            .position(|document| document.key == doc)
        else {
            return;
        };
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(document) = self.documents.get(index) else {
            return;
        };
        let Some(editor) = document.editor.as_ref() else {
            return;
        };
        if let Some(curve) = editor.stat_curve.as_ref()
            && stat_curve::handle_preview_message(
                ui,
                curve,
                &editor.target.table,
                &editor.target.key,
                &open.project,
                &message,
            )
        {
            return;
        }
        let Some(preview) = editor.preview.as_ref() else {
            return;
        };
        preview::handle_preview_message(
            ui,
            &editor.target.table,
            &editor.target.key,
            preview,
            &open.project,
            &message,
        );
        if outfit_changed {
            crate::outfit::outfit_changed(self, ui);
        }
    }

    fn panel_handle(&self, kind: PanelKind) -> (Handle<DockPanel>, &'static str) {
        match kind {
            PanelKind::Project => (self.project_panel, dock::PROJECT_ID),
            PanelKind::Problems => (self.problems_panel, dock::PROBLEMS_ID),
            PanelKind::Output => (self.output_panel, dock::OUTPUT_ID),
            PanelKind::Find => (self.find_panel, dock::FIND_ID),
            PanelKind::Git => (self.git_panel, dock::GIT_ID),
        }
    }

    pub(crate) fn reset_layout(&mut self, ui: &mut Ui<Msg>) {
        let Some(layout) = self.default_layout_with_map_docks() else {
            ui.reset_dock_layout(self.dock);
            if self.git.repo_root.is_none() {
                ui.close_panel(self.git_panel);
            }
            let key = self.current_project_key.clone();
            self.settings.set_layout(key.as_deref(), None, None);
            self.settings.problems_dock_height = None;
            self.save_settings(ui);
            self.refresh_view_checks(ui);
            return;
        };
        self.last_default_bottom = layout.sizes.bottom;
        self.apply_layout_keep_documents(ui, layout);
        if self.git.repo_root.is_none() {
            ui.close_panel(self.git_panel);
        }
        let key = self.current_project_key.clone();
        self.settings.set_layout(key.as_deref(), None, None);
        self.settings.problems_dock_height = None;
        self.save_settings(ui);
        self.refresh_view_checks(ui);
        status::set_message(ui, self.status, "Layout reset");
    }

    /// Restores the remembered Problems dock height after a taller Find or Git
    /// panel was shown in the same bottom zone.
    fn restore_problems_height(&mut self, ui: &mut Ui<Msg>) {
        if self.problem_state.collapsed || self.open.is_none() {
            return;
        }
        let height = self
            .settings
            .problems_dock_height
            .unwrap_or_else(|| dock::default_bottom_height(ui, self.dock));
        dock::set_bottom_height(ui, self.dock, height);
    }

    /// Keeps saved dock zone sizes within a smaller window, then keeps the
    /// default bottom dock proportional to the window height (a smaller share
    /// at 1024x768, roomier at 1920x1080).
    fn handle_app_resize(&mut self, ui: &mut Ui<Msg>) {
        if let Some(rect) = ui.widget_rect(self.toolbar) {
            ui[self.help_button].set_bounds((rect.width - 32).max(0), 2, 24, 22);
        }
        let saved_size = self
            .settings
            .layout_with_size(self.current_project_key.as_deref())
            .and_then(|(_, size)| size);
        if let Some(mut layout) = ui.dock_layout(self.dock) {
            let before = layout.sizes;
            dock::limit_layout_to_host(ui, self.dock, &mut layout, saved_size);
            if layout.sizes != before {
                ui.apply_dock_layout(self.dock, &layout);
                if self.settings.problems_dock_height == Some(before.bottom) {
                    self.settings.problems_dock_height = Some(layout.sizes.bottom);
                }
            }
        }
        let next = dock::default_bottom_height(ui, self.dock);
        let old = self.last_default_bottom;
        if next == old {
            return;
        }
        self.last_default_bottom = next;
        if let Some(layout) = self.default_layout.as_mut()
            && layout.sizes.bottom == old
        {
            layout.sizes.bottom = next;
        }
        if let Some(mut layout) = ui.dock_layout(self.dock)
            && layout.sizes.bottom == old
        {
            layout.sizes.bottom = next;
            ui.apply_dock_layout(self.dock, &layout);
            if self.settings.problems_dock_height == Some(old) {
                self.settings.problems_dock_height = Some(next);
            }
        }
    }

    pub(crate) fn persist_layout(&mut self, ui: &mut Ui<Msg>) {
        if !self.problem_state.collapsed
            && let Some(layout) = self.saved_layout_normalized(ui)
        {
            let key = self.current_project_key.clone();
            let size = ui
                .widget_rect(self.dock)
                .map(|rect| (rect.width, rect.height));
            self.settings
                .set_layout(key.as_deref(), Some(layout.save()), size);
        }
        self.save_panel_columns(ui);
        self.save_settings(ui);
    }

    /// The current layout ready for saving: the Problems height is tracked only while
    /// Problems is the active bottom tab, so a temporary taller Find/Git panel never
    /// becomes the saved Problems height.
    fn saved_layout_normalized(&mut self, ui: &Ui<Msg>) -> Option<DockLayout> {
        let mut layout = self.current_layout_with_deferred(ui)?;
        let problems_active = ui[self.dock].is_panel_active(dock::PROBLEMS_ID) == Some(true)
            || self
                .map_auto_hidden_panels
                .iter()
                .any(|id| id == dock::PROBLEMS_ID);
        let problems_closed = ui[self.dock].is_panel_closed(dock::PROBLEMS_ID) == Some(true);
        if problems_active {
            self.settings.problems_dock_height = Some(layout.sizes.bottom);
        } else if !problems_closed {
            layout.sizes.bottom = self
                .settings
                .problems_dock_height
                .unwrap_or_else(|| dock::default_bottom_height(ui, self.dock));
        }
        // The temporary map-workspace auto-hide is not a user layout choice.
        for panel in &mut layout.panels {
            if panel.auto_hidden && self.map_auto_hidden_panels.contains(&panel.id) {
                panel.auto_hidden = false;
                if panel.id == crate::shell::dock::PROBLEMS_ID {
                    panel.active = true;
                }
            }
        }
        Some(layout)
    }

    /// Remembers user list column widths for this project: Git, Problems and Find.
    fn save_panel_columns(&mut self, ui: &mut Ui<Msg>) {
        let Some(key) = self.current_project_key.clone() else {
            return;
        };
        let mut columns = self
            .settings
            .project_columns
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let mut changed = false;
        for (panel, list) in [
            ("git", self.git.widgets.list),
            ("problems", self.problem_state.list),
            ("find", self.find.widgets.list),
        ] {
            let widths: Vec<i32> = ui[list]
                .columns()
                .iter()
                .map(|column| column.get_width())
                .collect();
            if widths.is_empty() || columns.get(panel) == Some(&widths) {
                continue;
            }
            columns.insert(panel.to_owned(), widths);
            changed = true;
        }
        if changed {
            self.settings.set_columns(&key, columns);
        }
    }

    /// Saves the current project's open documents, side-by-side groups, active tabs,
    /// pinned tabs and expanded tree sections in the in-memory settings (written by the
    /// normal settings saves).
    pub(crate) fn capture_workspace(&mut self, ui: &mut Ui<Msg>) {
        let Some(key) = self.current_project_key.clone() else {
            return;
        };
        let order0: Vec<String> = ui[self.dock]
            .document_group_order(0)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let order1: Vec<String> = ui[self.dock]
            .document_group_order(1)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let active_id = ui[self.dock].active_document_id().map(str::to_owned);
        let left_active_id = ui[self.dock]
            .active_document_id_in_group(0)
            .map(str::to_owned);
        let right_active_id = ui[self.dock]
            .active_document_id_in_group(1)
            .map(str::to_owned);
        // Only persistent tabs are restored: a preview tab is transient by design and is
        // not remembered in the saved workspace.
        let encode_id = |id: &str| -> Option<String> {
            self.documents
                .iter()
                .find(|document| {
                    document.open && !document.preview && document.key.panel_id() == id
                })
                .map(|document| encode_document_key(&document.key))
        };
        let left: Vec<String> = order0.iter().filter_map(|id| encode_id(id)).collect();
        let right: Vec<String> = order1.iter().filter_map(|id| encode_id(id)).collect();
        let mut documents = left;
        documents.extend(right.iter().cloned());
        let pinned: Vec<String> = documents
            .iter()
            .filter(|encoded| {
                decode_document_key(encoded).is_some_and(|key| {
                    self.documents.iter().any(|document| {
                        document.open && !document.preview && document.pinned && document.key == key
                    })
                })
            })
            .cloned()
            .collect();
        let active = active_id.as_deref().and_then(encode_id);
        let left_active = left_active_id.as_deref().and_then(encode_id);
        let right_active = right_active_id.as_deref().and_then(encode_id);
        let mut map_positions = BTreeMap::new();
        for document in &self.documents {
            if let (DocKey::Map(_), Some(map_state)) = (&document.key, document.map.as_ref()) {
                map_positions.insert(
                    encode_document_key(&document.key),
                    map_doc::map_position(map_state),
                );
            }
        }
        let workspace = ProjectWorkspace {
            documents,
            active,
            right_documents: right,
            left_active,
            right_active,
            pinned,
            tree_expanded: self.tree.expanded_sections(),
            map_positions,
        };
        self.settings.set_workspace(&key, workspace);
    }

    fn restore_workspace_documents(&mut self, ui: &mut Ui<Msg>, workspace: &ProjectWorkspace) {
        let project = self.open.as_ref().map(|open| open.project.clone());
        let mut opened = Vec::new();
        for encoded in workspace
            .documents
            .iter()
            .chain(workspace.right_documents.iter())
        {
            if opened.iter().any(|seen| seen == encoded) {
                continue;
            }
            opened.push(encoded.clone());
            let Some(key) = decode_document_key(encoded) else {
                continue;
            };
            let available = project
                .as_ref()
                .is_some_and(|project| document_key_available(project, &key));
            if !available {
                continue;
            }
            self.open_document(key, ui);
        }

        // Restore pinned tabs (pinning a tab moves it left in its group).
        for encoded in &workspace.pinned {
            let Some(index) = self.documents.iter().position(|document| {
                document.open && encode_document_key(&document.key) == *encoded
            }) else {
                continue;
            };
            self.documents[index].pinned = true;
            self.documents[index].preview = false;
            let panel = self.documents[index].panel;
            ui.set_panel_preview(panel, false);
            ui.set_panel_tab_pinned(panel, true);
        }

        let panel_id_for = |encoded: &str| -> Option<String> {
            self.documents
                .iter()
                .find(|document| {
                    document.open
                        && !document.preview
                        && encode_document_key(&document.key) == *encoded
                })
                .map(|document| document.key.panel_id())
        };
        let right_set: BTreeSet<String> = workspace.right_documents.iter().cloned().collect();
        let mut left_ids: Vec<String> = workspace
            .documents
            .iter()
            .filter(|encoded| !right_set.contains(*encoded))
            .filter_map(|encoded| panel_id_for(encoded))
            .collect();
        let mut right_ids: Vec<String> = workspace
            .right_documents
            .iter()
            .filter_map(|encoded| panel_id_for(encoded))
            .collect();
        // Canonical pinned-first order within each group.
        let pinned_ids: BTreeSet<String> = self
            .documents
            .iter()
            .filter(|document| document.open && document.pinned)
            .map(|document| document.key.panel_id())
            .collect();
        left_ids.sort_by_key(|id| !pinned_ids.contains(id));
        right_ids.sort_by_key(|id| !pinned_ids.contains(id));

        let active_key = workspace
            .active
            .as_deref()
            .or(workspace.left_active.as_deref())
            .or(workspace.right_active.as_deref())
            .and_then(|encoded| {
                self.documents
                    .iter()
                    .find(|document| {
                        document.open
                            && !document.preview
                            && encode_document_key(&document.key) == encoded
                    })
                    .map(|document| document.key.clone())
            });
        let active_encoded = active_key.as_ref().map(encode_document_key);

        if !left_ids.is_empty() && !right_ids.is_empty() {
            self.restore_workspace_split(
                ui,
                workspace,
                &left_ids,
                &right_ids,
                active_encoded.as_deref(),
            );
            // Sync every open document's widget flags with the restored state.
            let flags: Vec<(bevel::Handle<bevel::DockPanel>, bool, bool)> = self
                .documents
                .iter()
                .filter(|document| document.open)
                .map(|document| (document.panel, document.pinned, document.preview))
                .collect();
            for (panel, pinned, preview) in flags {
                ui.set_panel_preview(panel, preview);
                ui.set_panel_tab_pinned(panel, pinned);
            }
        }
        self.restore_workspace_map_positions(ui, workspace);
        if let Some(key) = active_key {
            self.activate_document(ui, &key);
        }
    }

    /// Restores saved map centres and zoom levels after workspace tabs reopen.
    fn restore_workspace_map_positions(&mut self, ui: &mut Ui<Msg>, workspace: &ProjectWorkspace) {
        if workspace.map_positions.is_empty() {
            return;
        }
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(source) = self.bitmaps.as_ref() else {
            return;
        };
        for document in &mut self.documents {
            let DocKey::Map(key) = &document.key else {
                continue;
            };
            let Some(position) = workspace
                .map_positions
                .get(&encode_document_key(&document.key))
            else {
                continue;
            };
            let Some(map) = project.map_documents.get(key) else {
                continue;
            };
            let Some(map_state) = document.map.as_mut() else {
                continue;
            };
            map_doc::restore_map_position(ui, map_state, map, &project, source, *position);
        }
    }

    /// Restores a saved side-by-side document split (tab order, active tab per group and
    /// splitter weight) while preserving the rest of the current dock arrangement.
    fn restore_workspace_split(
        &mut self,
        ui: &mut Ui<Msg>,
        workspace: &ProjectWorkspace,
        left_ids: &[String],
        right_ids: &[String],
        active_encoded: Option<&str>,
    ) {
        let Some(mut layout) = ui.dock_layout(self.dock) else {
            return;
        };
        let mut weights = [1, 1];
        for group in &layout.groups {
            if group.side == DockSide::Centre {
                let index = group.group as usize;
                if index < 2 {
                    weights[index] = group.weight.max(1);
                }
            }
        }
        let encoded_for_panel = |id: &str| -> Option<String> {
            self.documents
                .iter()
                .find(|document| document.open && document.key.panel_id() == id)
                .map(|document| encode_document_key(&document.key))
        };
        let active_group = if right_ids
            .iter()
            .filter_map(|id| encoded_for_panel(id))
            .any(|encoded| Some(encoded.as_str()) == active_encoded)
        {
            1
        } else {
            0
        };
        let left_active = workspace
            .left_active
            .as_deref()
            .and_then(|encoded| {
                left_ids
                    .iter()
                    .find(|id| encoded_for_panel(id).as_deref() == Some(encoded))
            })
            .cloned()
            .or_else(|| {
                (active_group == 0)
                    .then(|| active_encoded.map(str::to_owned))
                    .flatten()
            })
            .or_else(|| left_ids.first().cloned());
        let right_active = workspace
            .right_active
            .as_deref()
            .and_then(|encoded| {
                right_ids
                    .iter()
                    .find(|id| encoded_for_panel(id).as_deref() == Some(encoded))
            })
            .cloned()
            .or_else(|| {
                (active_group == 1)
                    .then(|| active_encoded.map(str::to_owned))
                    .flatten()
            })
            .or_else(|| right_ids.first().cloned());
        let mut placements: BTreeMap<String, (u32, u32, bool)> = BTreeMap::new();
        for (order, id) in left_ids.iter().enumerate() {
            placements.insert(
                id.clone(),
                (0, order as u32, Some(id.as_str()) == left_active.as_deref()),
            );
        }
        for (order, id) in right_ids.iter().enumerate() {
            placements.insert(
                id.clone(),
                (
                    1,
                    order as u32,
                    Some(id.as_str()) == right_active.as_deref(),
                ),
            );
        }
        for panel in &mut layout.panels {
            if let Some((group, order, active)) = placements.get(&panel.id).copied() {
                panel.document = true;
                panel.side = DockSide::Centre;
                panel.closed = false;
                panel.active = active;
                panel.group = group;
                panel.order = order;
                panel.floating = None;
                panel.auto_hidden = false;
                panel.pinned = self.documents.iter().any(|document| {
                    document.open && document.key.panel_id() == panel.id && document.pinned
                });
            }
        }
        layout.groups.retain(|group| group.side != DockSide::Centre);
        for (group, weight) in weights.iter().enumerate() {
            layout.groups.push(DockGroupLayout {
                side: DockSide::Centre,
                group: group as u32,
                weight: *weight,
                active: group == active_group,
            });
        }
        ui.apply_dock_layout(self.dock, &layout);
    }

    /// The live dock layout plus saved entries for lazily created panels (the
    /// map editor's docks) that are not currently registered on the host.
    fn current_layout_with_deferred(&self, ui: &Ui<Msg>) -> Option<DockLayout> {
        let mut layout = ui.dock_layout(self.dock)?;
        layout
            .panels
            .retain(|panel| panel.id != welcome::EMPTY_WORKSPACE_ID);
        const DEFERRED: [&str; 4] = [
            crate::map_edit::palette::PALETTE_PANEL_ID,
            crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID,
            crate::map_edit::properties::PROPERTIES_PANEL_ID,
            crate::map_edit::minimap::MINIMAP_PANEL_ID,
        ];
        let Some(key) = self.current_project_key.as_deref() else {
            return Some(layout);
        };
        let Some(previous) = self
            .settings
            .project_layouts
            .get(key)
            .and_then(|text| DockLayout::load(text).ok())
        else {
            return Some(layout);
        };
        let present: std::collections::BTreeSet<String> =
            layout.panels.iter().map(|panel| panel.id.clone()).collect();
        let mut added = false;
        for panel in &previous.panels {
            if DEFERRED.contains(&panel.id.as_str()) && !present.contains(&panel.id) {
                layout.panels.push(panel.clone());
                added = true;
            }
        }
        if added {
            for group in &previous.groups {
                if group.side != DockSide::Right {
                    continue;
                }
                if !layout
                    .groups
                    .iter()
                    .any(|current| current.side == group.side && current.group == group.group)
                {
                    layout.groups.push(group.clone());
                }
            }
        }
        Some(layout)
    }

    /// Applies changed map view toggles to every open map document and saves
    /// them in the user settings so new and navigated maps inherit them.
    pub(crate) fn apply_map_view_change(&mut self, ui: &mut Ui<Msg>, view: map_doc::MapViewState) {
        self.settings.map_view = view.clone();
        {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            let Some(source) = self.bitmaps.as_ref() else {
                return;
            };
            for document in &mut self.documents {
                let DocKey::Map(key) = &document.key else {
                    continue;
                };
                let Some(state) = document.map.as_mut() else {
                    continue;
                };
                let Some(map) = open.project.map_documents.get(key) else {
                    continue;
                };
                map_doc::apply_view_state(ui, state, map, &open.project, source, &view);
            }
        }
        self.save_settings(ui);
    }

    /// The project key used for per-project local dialog folders.
    pub(crate) fn dialog_project_key(&self) -> Option<String> {
        if let Some(key) = self.current_project_key.clone() {
            return Some(key);
        }
        self.open
            .as_ref()
            .map(|open| Settings::project_key(&open.path))
    }

    /// Initial folder for an import dialog: the project's last import
    /// folder, then the user's default import folder, then the project root.
    pub(crate) fn import_dialog_dir(&self) -> Option<String> {
        if let Some(key) = self.dialog_project_key()
            && let Some(folder) = self.settings.import_folder_for(&key)
        {
            return Some(folder);
        }
        let default = self.settings.default_import_folder.trim();
        if !default.is_empty() {
            return Some(default.to_owned());
        }
        self.open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
    }

    /// Initial folder for an export dialog: the project's last export
    /// folder, then the user's default export folder, then the project root.
    pub(crate) fn export_dialog_dir(&self) -> Option<String> {
        if let Some(key) = self.dialog_project_key()
            && let Some(folder) = self.settings.export_folder_for(&key)
        {
            return Some(folder);
        }
        let default = self.settings.default_export_folder.trim();
        if !default.is_empty() {
            return Some(default.to_owned());
        }
        self.open
            .as_ref()
            .map(|open| open.path.to_string_lossy().into_owned())
    }

    /// Remembers a chosen import file's folder (or a folder itself) for the
    /// current project.
    pub(crate) fn remember_import_folder(&mut self, ui: &mut Ui<Msg>, path: &str, is_folder: bool) {
        let Some(key) = self.dialog_project_key() else {
            return;
        };
        let folder = if is_folder {
            path.to_owned()
        } else {
            Path::new(path)
                .parent()
                .map(|parent| parent.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        if folder.trim().is_empty() {
            return;
        }
        if self.settings.import_folder_for(&key).as_deref() != Some(folder.as_str()) {
            self.settings.set_import_folder(&key, &folder);
            self.save_settings(ui);
        }
    }

    /// Remembers a chosen export file's folder (or a folder itself) for the
    /// current project.
    pub(crate) fn remember_export_folder(&mut self, ui: &mut Ui<Msg>, path: &str, is_folder: bool) {
        let Some(key) = self.dialog_project_key() else {
            return;
        };
        let folder = if is_folder {
            path.to_owned()
        } else {
            Path::new(path)
                .parent()
                .map(|parent| parent.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        if folder.trim().is_empty() {
            return;
        }
        if self.settings.export_folder_for(&key).as_deref() != Some(folder.as_str()) {
            self.settings.set_export_folder(&key, &folder);
            self.save_settings(ui);
        }
    }

    pub(crate) fn save_settings(&mut self, ui: &mut Ui<Msg>) {
        #[cfg(test)]
        {
            self.settings_save_count += 1;
        }
        let result = self.settings.save();
        if let Err(error) = result {
            self.log_output(ui, format!("Could not save settings: {error}"));
        }
    }

    fn exit_now(&mut self, ui: &mut Ui<Msg>, discard: bool) {
        if let Some(active) = self.save_state.active.as_mut() {
            push_waiting_action(&mut active.after, PendingAfterSave::Exit { discard });
            return;
        }
        crate::recovery::end_session(self, ui);
        self.pending_app_close = None;
        // A normal exit while an automatic load is still running is not a crash.
        self.settings.auto_open_in_progress = false;
        self.capture_workspace(ui);
        if !self.problem_state.collapsed
            && let Some(layout) = self.saved_layout_normalized(ui)
        {
            let key = self.current_project_key.clone();
            let size = ui
                .widget_rect(self.dock)
                .map(|rect| (rect.width, rect.height));
            self.settings
                .set_layout(key.as_deref(), Some(layout.save()), size);
        }
        if let Some(key) = self.current_project_key.clone() {
            let tabs = self.remembered_tabs.clone();
            self.settings.set_tabs(&key, tabs);
        }
        self.cancel_remaining_after_save_actions();
        self.save_panel_columns(ui);
        let result = self.settings.save();
        if let Err(error) = result {
            self.log_output(ui, format!("Could not save settings: {error}"));
        }
        ui.close(self.form);
    }

    pub(crate) fn log_output(&mut self, ui: &mut Ui<Msg>, line: String) {
        self.output_lines.push(line);
        dock::set_output_lines(ui, self.output, &self.output_lines);
    }

    /// Shows a short pointer hint in the status bar, saving the normal message to restore.
    pub(crate) fn set_status_hint(&mut self, ui: &mut Ui<Msg>, hint: &str) {
        if hint.is_empty() {
            self.clear_status_hint(ui);
            return;
        }
        if self.status_hint.as_deref() == Some(hint) {
            return;
        }
        let current = ui[self.status]
            .text(status::MESSAGE)
            .unwrap_or("")
            .to_owned();
        if let Some(previous) = &self.status_hint {
            if current != *previous {
                // A command changed the normal message while the pointer rested here.
                self.status_hint_saved = Some(current);
            }
        } else {
            self.status_hint_saved = Some(current);
        }
        self.status_hint = Some(hint.to_owned());
        status::set_message(ui, self.status, hint);
    }

    /// Restores the normal status message when the pointer leaves a drawing surface.
    pub(crate) fn clear_status_hint(&mut self, ui: &mut Ui<Msg>) {
        let Some(hint) = self.status_hint.take() else {
            return;
        };
        let current = ui[self.status]
            .text(status::MESSAGE)
            .unwrap_or("")
            .to_owned();
        if current == hint
            && let Some(saved) = self.status_hint_saved.take()
        {
            status::set_message(ui, self.status, saved);
        } else {
            self.status_hint_saved = None;
        }
    }

    pub(crate) fn refresh_recent_menu(&self, ui: &mut Ui<Msg>) {
        menus::update_recent_menu(ui, self.form, &self.settings.recent_projects);
    }

    pub(crate) fn refresh_window_menu(&mut self, ui: &mut Ui<Msg>) {
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let open_keys: Vec<DocKey> = self
            .documents
            .iter()
            .filter(|document| document.open)
            .map(|document| document.key.clone())
            .collect();
        let titles = crate::documents::document_titles(project, &open_keys);
        let documents: Vec<(DocKey, String)> = open_keys.into_iter().zip(titles).collect();
        for (key, title) in &documents {
            // The loss report's title names the action that produced it.
            if *key == DocKey::LossReport {
                continue;
            }
            if let Some(document) = self
                .documents
                .iter()
                .find(|document| document.open && &document.key == key)
            {
                ui.set_panel_title(document.panel, title.clone());
            }
        }
        menus::update_window_menu(ui, self.form, &documents);
        let count = documents.len();
        menus::set_document_commands(ui, self.form, count);
        let availability = self.command_availability(ui);
        menus::set_document_group_commands(
            ui,
            self.form,
            availability.document_split,
            availability.can_split_document,
            availability.can_move_document,
            availability.can_pin_tab,
            availability.can_unpin_tab,
        );
        self.sync_empty_workspace(ui);
    }

    fn active_open_document<'a>(&'a self, ui: &Ui<Msg>) -> Option<&'a Document> {
        let active = ui[self.dock].active_document_id().map(str::to_owned);
        active.as_deref().and_then(|id| {
            self.documents
                .iter()
                .find(|document| document.open && document.key.panel_id() == id)
        })
    }

    fn build_target_labels(&self) -> Vec<(String, String)> {
        self.open
            .as_ref()
            .map(|open| {
                eostudio_core::project::ordered_target_names(&open.project.manifest.targets)
                    .into_iter()
                    .filter_map(|name| {
                        open.project.manifest.targets.get(&name).map(|target| {
                            (name, crate::display::target_name(target.format).to_owned())
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn undo_redo_labels(&self, ui: &Ui<Msg>) -> (Option<String>, Option<String>) {
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let active_document = self.active_open_document(ui);
        let tree_focus = self.tree_or_filter_focused(ui);
        if tree_focus || active_document.is_none() {
            let parked_redo = if tree_focus {
                None
            } else {
                self.parked_gui_history
                    .iter()
                    .find_map(|(_, history, _)| history.redo_label().map(str::to_owned))
            };
            return (
                self.project_undo
                    .undo_command()
                    .map(|command| undo_action_label(project, command)),
                parked_redo.or_else(|| {
                    self.project_undo
                        .redo_command()
                        .map(|command| undo_action_label(project, command))
                }),
            );
        }
        let Some(index) = self.active_document_index(ui) else {
            return (None, None);
        };
        let document = &self.documents[index];
        let doc_key = document.key.clone();
        let mut labels = [None, None];
        for (slot, undo) in [(0, true), (1, false)] {
            let choice = self.undo_choice_for(undo, tree_focus, Some(index));
            labels[slot] = match choice {
                UndoChoice::Project => {
                    let affects =
                        |command: &Command| project_command_affects_doc(command, &doc_key);
                    if undo {
                        self.project_undo
                            .undo_candidate_matching(affects)
                            .map(|(command, _)| undo_action_label(project, command))
                    } else {
                        self.project_undo
                            .redo_candidate_matching(affects)
                            .map(|(command, _)| undo_action_label(project, command))
                    }
                }
                UndoChoice::Document => {
                    if matches!(
                        document.key,
                        DocKey::GuiScreen(_) | DocKey::GuiTheme | DocKey::GuiMessages
                    ) {
                        let (undo_label, redo_label) =
                            crate::gui_doc::history_labels(self, &doc_key);
                        if undo { undo_label } else { redo_label }
                    } else if let Some(quest) = document.quest.as_ref() {
                        crate::quest_doc::undo_label(quest, undo).map(str::to_owned)
                    } else if undo {
                        document
                            .undo
                            .undo_command()
                            .map(|command| undo_action_label(project, command))
                    } else {
                        document
                            .undo
                            .redo_command()
                            .map(|command| undo_action_label(project, command))
                    }
                }
            };
        }
        let [undo_label, redo_label] = labels;
        (undo_label, redo_label)
    }

    /// The live context used by the command palette, mirroring the menu enable
    /// state computed in `refresh_commands`.
    pub(crate) fn command_availability(
        &self,
        ui: &Ui<Msg>,
    ) -> crate::shell::commands::CommandAvailability {
        let has_project = self.open.is_some();
        let active_document = self.active_open_document(ui);
        let (undo, redo) = self.undo_redo_labels(ui);
        let targets = self.build_target_labels();
        let has_map = active_document
            .and_then(|document| document.map.as_ref())
            .is_some();
        let active_screen = active_document.is_some_and(|document| {
            matches!(document.key, DocKey::GuiScreen(_) | DocKey::GuiTryIt(_))
        });
        let has_selection = active_document
            .and_then(|document| document.map.as_ref())
            .is_some_and(|map| map.edit.selection.is_some());
        let has_map_paste = active_document
            .and_then(|document| document.map.as_ref())
            .is_some_and(|map| map.edit.paste_preview.is_some());
        let mut can_cut = ui.edit_action_enabled(EditAction::Cut);
        let mut can_copy = ui.edit_action_enabled(EditAction::Copy);
        let mut can_paste = ui.edit_action_enabled(EditAction::Paste);
        let mut can_delete = ui.edit_action_enabled(EditAction::Delete);
        let mut can_select_none = false;
        let clipboard_text = !ui.clipboard_text().is_empty() || ui.clipboard_has_text();
        if let Some(ctx) = self.focused_record_grid(ui) {
            let selected = self.record_grid_selected_rows(ui, &ctx);
            if selected.is_some() {
                can_copy = true;
                can_select_none = true;
                if ctx.fixed_len.is_none() {
                    can_cut = true;
                    can_delete = true;
                }
            }
            if clipboard_text && (ctx.rows.is_empty() || ui[ctx.grid].selection().is_some()) {
                can_paste = true;
            }
        } else if let Some(ctx) = self.focused_strings_grid(ui) {
            let selected = self.strings_grid_selected_visual(ui, &ctx);
            let editable = !ctx.read_only
                && (ctx.indexed
                    || matches!(
                        ctx.mode,
                        crate::strings_doc::StringsMode::Lines
                            | crate::strings_doc::StringsMode::List { .. }
                    ));
            if selected.is_some() {
                can_copy = true;
                can_select_none = true;
                if editable {
                    can_cut = true;
                    can_delete = true;
                }
            }
            if !ctx.read_only && clipboard_text && (editable || ui[ctx.grid].selection().is_some())
            {
                can_paste = true;
            }
        }
        if has_map && has_selection {
            can_cut = true;
            can_copy = true;
            can_delete = true;
            can_select_none = true;
        }
        if has_map && self.clipboard.is_some() {
            can_paste = true;
        }
        if let Some(paint) = active_document.and_then(|document| document.paint.as_ref()) {
            let has_paint_selection = paint.selection().is_some();
            if has_paint_selection {
                can_cut = true;
                can_copy = true;
                can_delete = true;
                can_select_none = true;
            } else if paint.layers.get(paint.selected).is_some() {
                can_copy = true;
            }
            if self.paint_clipboard.is_some() || ui.clipboard_has_image() {
                can_paste = true;
            }
        }
        if let Some(gfx) = active_document.and_then(|document| document.gfx.as_ref())
            && gfx
                .selected
                .and_then(|index| gfx.entries.get(index))
                .is_some()
        {
            can_copy = true;
            can_paste = true;
        }
        let document_count = self
            .documents
            .iter()
            .filter(|document| document.open)
            .count();
        let split = ui[self.dock].is_document_area_split();
        crate::shell::commands::CommandAvailability {
            has_project,
            document_count,
            can_undo: undo.is_some(),
            can_redo: redo.is_some(),
            active_map: has_map,
            active_screen,
            has_map_selection: has_selection,
            has_map_paste,
            has_clipboard: self.clipboard.is_some(),
            can_cut,
            can_copy,
            can_paste,
            can_delete,
            can_select_none,
            can_back: self.nav_history.can_back(),
            can_forward: self.nav_history.can_forward(),
            git_repo: has_project && self.git.repo_root.is_some(),
            has_build_targets: has_project && !targets.is_empty(),
            document_split: split,
            can_split_document: document_count > 1 && !split,
            can_move_document: document_count > 1 && active_document.is_some(),
            can_pin_tab: active_document.is_some_and(|document| !document.pinned),
            can_unpin_tab: active_document.is_some_and(|document| document.pinned),
        }
    }

    pub(crate) fn refresh_commands(&self, ui: &mut Ui<Msg>) {
        self.tree_focused.store(
            ui.has_focus(self.project_tree) || self.tree.filter_has_focus(ui),
            Ordering::Relaxed,
        );
        self.git_focused.store(
            ui.contains_focus(self.git_panel) && self.git.repo_root.is_some(),
            Ordering::Relaxed,
        );
        let has_project = self.open.is_some();
        menus::set_new_project_shortcut(ui, self.form, !has_project);
        menus::set_project_commands(ui, self.form, has_project);
        menus::set_git_commands(ui, self.form, has_project, self.git.repo_root.is_some());
        let targets = self.build_target_labels();
        menus::update_build_menu(ui, self.form, has_project, &targets);
        toolbar::set_enabled(ui, self.toolbar, has_project, !targets.is_empty());
        let active_document = self.active_open_document(ui);
        menus::set_gui_format_commands(
            ui,
            self.form,
            active_document.is_some_and(|document| matches!(document.key, DocKey::GuiScreen(_))),
        );
        let (undo_label, redo_label) = self.undo_redo_labels(ui);
        menus::set_edit_commands(ui, self.form, undo_label.is_some(), redo_label.is_some());
        menus::set_insert_reference_command(
            ui,
            self.form,
            active_document
                .and_then(|document| document.quest.as_ref())
                .is_some(),
        );
        set_edit_menu_captions(ui, self.form, undo_label.as_deref(), redo_label.as_deref());
        ui[self.toolbar].set_button_enabled(toolbar::UNDO, undo_label.is_some());
        ui[self.toolbar].set_button_enabled(toolbar::REDO, redo_label.is_some());
        let map_state = active_document
            .and_then(|document| document.map.as_ref())
            .map(|map| {
                (
                    map.show_iso_grid,
                    map.show_specs,
                    map.show_minimap,
                    map.show_walkability,
                )
            });
        menus::set_map_commands(ui, self.form, map_state.is_some());
        let (grid, specs, minimap, walkability) = map_state.unwrap_or((false, false, false, false));
        menus::set_map_view_checks(ui, self.form, grid, specs, minimap, walkability);
        menus::set_client_view_check(ui, self.form, self.settings.paint_client_view);
        let availability = self.command_availability(ui);
        menus::set_try_it_command(ui, self.form, availability.active_screen);
        menus::set_edit_selection_commands(
            ui,
            self.form,
            availability.can_cut,
            availability.can_copy,
            availability.can_paste,
            availability.can_delete,
            availability.can_select_none,
            availability.active_map,
            availability.has_map_selection || availability.has_map_paste,
        );
        menus::set_navigation_commands(
            ui,
            self.form,
            availability.can_back,
            availability.can_forward,
        );
        menus::set_document_group_commands(
            ui,
            self.form,
            availability.document_split,
            availability.can_split_document,
            availability.can_move_document,
            availability.can_pin_tab,
            availability.can_unpin_tab,
        );
        let active_map = active_document.and_then(|document| document.map.as_ref());
        toolbar::set_map_state(ui, self.toolbar, active_map);
        toolbar::set_navigation_state(
            ui,
            self.toolbar,
            has_project,
            availability.can_back,
            availability.can_forward,
        );
        toolbar::set_edit_actions(
            ui,
            self.toolbar,
            availability.can_cut,
            availability.can_copy,
            availability.can_paste,
            availability.can_delete,
        );
    }

    /// Builds the initial Client View state for a newly opened Paint document
    /// from the user's settings and per-project prefs.
    fn paint_client_init(&self) -> crate::gfx_paint_doc::PaintClientInit {
        use crate::client_view::{ClientView, ZOOM_MAX, ZOOM_MIN};
        let project_key = self
            .current_project_key
            .clone()
            .or_else(|| {
                self.open
                    .as_ref()
                    .map(|open| crate::settings::Settings::project_key(&open.path))
            })
            .unwrap_or_default();
        let prefs = self.settings.paint_client_for(&project_key);
        let mut view = ClientView::new();
        if let Some(grid) = prefs.grid {
            view.grid = grid;
        }
        if let Some(zoom) = prefs.zoom {
            view.zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        }
        view.place = prefs.place;
        crate::gfx_paint_doc::PaintClientInit {
            visible: self.settings.paint_client_view,
            split_permille: self.settings.paint_client_split.unwrap_or(500),
            view,
            show_body: self.settings.paint_show_body,
            body_strength: self.settings.paint_body_strength.clamp(10, 100),
            body_skin: self.settings.paint_body_skin.max(0),
            body_male: self.settings.paint_body_male,
        }
    }

    pub(crate) fn refresh_view_checks(&self, ui: &mut Ui<Msg>) {
        for (kind, id) in [
            (PanelKind::Project, dock::PROJECT_ID),
            (PanelKind::Problems, dock::PROBLEMS_ID),
            (PanelKind::Output, dock::OUTPUT_ID),
            (PanelKind::Find, dock::FIND_ID),
            (PanelKind::Git, dock::GIT_ID),
        ] {
            let closed = ui[self.dock].is_panel_closed(id).unwrap_or(true);
            menus::set_view_check(ui, self.form, kind, !closed);
        }
    }

    pub(crate) fn sync_caption(&self, ui: &mut Ui<Msg>) {
        let mut caption = String::from("EO Studio");
        if let Some(open) = &self.open {
            caption.push_str(" \u{2014} ");
            caption.push_str(&open.project.manifest.name);
        }
        if self
            .open
            .as_ref()
            .is_some_and(|open| open.project.is_dirty())
        {
            caption.push_str(" *");
        }
        ui.set_caption(self.form, caption);
    }
}

/// The tab title of the Palette / Properties dock for the active layer: the
/// layer's schema label (for example "Ground", "Specs" or "NPC Spawns").
fn map_layer_title(
    schema: &eostudio_core::schema::Schema,
    layer: &crate::map_edit::layers::LayerId,
) -> String {
    use crate::map_edit::layers::LayerId;
    let label = match layer {
        LayerId::Graphic(key) => schema.graphic_layer(key).map(|def| def.label.as_str()),
        LayerId::Grid(key) => schema.grid_layer(key).map(|def| def.label.as_str()),
        LayerId::Entity(key) => schema.entity_layer(key).map(|def| def.label.as_str()),
    };
    label
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| layer.key().to_owned())
}

fn set_edit_menu_captions(
    ui: &mut Ui<Msg>,
    form: FormId,
    undo_label: Option<&str>,
    redo_label: Option<&str>,
) {
    let Some(items) = ui
        .menu_mut(form)
        .and_then(|menu| menu.items_mut().get_mut(menus::bar::EDIT))
        .and_then(MenuItem::submenu_mut)
    else {
        return;
    };
    let caption = |prefix: &str, label: Option<&str>| match label {
        Some(label) => format!("{prefix} {}", menus::escape_mnemonic(label)),
        None => prefix.to_owned(),
    };
    if let Some(item) = items.items_mut().get_mut(menus::edit::UNDO) {
        *item = menus::edit_command_item(
            crate::shell::commands::CommandId::Undo,
            caption("&Undo", undo_label),
            undo_label.is_some(),
        );
    }
    if let Some(item) = items.items_mut().get_mut(menus::edit::REDO) {
        *item = menus::edit_command_item(
            crate::shell::commands::CommandId::Redo,
            caption("&Redo", redo_label),
            redo_label.is_some(),
        );
    }
}

fn record_target(project: &Project, key: &DocKey) -> Option<RecordRef> {
    let DocKey::Record { table, key } = key else {
        return None;
    };
    project.schema(table)?;
    let records = project.tables.get(table)?;
    records
        .contains_key(key)
        .then(|| RecordRef::new(table.clone(), key.clone()))
}

fn record_target_for(key: &DocKey) -> Option<RecordRef> {
    match key {
        DocKey::Record { table, key } => Some(RecordRef::new(table.clone(), key.clone())),
        _ => None,
    }
}

/// Drops exactly one trailing line break (`\n` or `\r\n`) from text pasted
/// from another program. Empty lines in the middle are kept.
fn strip_one_trailing_line_break(text: &str) -> &str {
    if let Some(stripped) = text.strip_suffix("\r\n") {
        stripped
    } else if let Some(stripped) = text.strip_suffix('\n') {
        stripped
    } else {
        text
    }
}

/// Splits external clipboard text into lines, ignoring one trailing line break.
fn external_clipboard_lines(text: &str) -> Vec<String> {
    strip_one_trailing_line_break(text)
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
        .collect()
}

fn parse_cell_value(spec: &GridColumnSpec, text: &str) -> Result<Value, String> {
    use eostudio_core::schema::FieldType;
    if spec.reference {
        return Err("reference cells are read-only".to_owned());
    }
    match &spec.ty {
        FieldType::Int { .. } => text
            .trim()
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| format!("`{}` is not a whole number", text.trim())),
        FieldType::String { .. } => {
            let clean: String = text
                .chars()
                .filter_map(|ch| match ch {
                    '\t' => Some(' '),
                    '\r' | '\n' => None,
                    other => Some(other),
                })
                .collect();
            Ok(Value::Str(clean))
        }
        FieldType::Bool => {
            let lower = text.trim().to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "true" | "yes" | "y" | "1" | "on" | "checked"
            ) {
                Ok(Value::Bool(true))
            } else if matches!(lower.as_str(), "false" | "no" | "n" | "0" | "off") {
                Ok(Value::Bool(false))
            } else {
                Err("Enter Yes or No.".to_owned())
            }
        }
        FieldType::Enum { name: _ } => {
            let trimmed = text.trim();
            if trimmed.starts_with("Unknown (") {
                Err("choose one of the listed options".to_owned())
            } else {
                Ok(Value::Enum(trimmed.to_owned()))
            }
        }
        FieldType::List { .. } | FieldType::Struct(_) => Err("this cell is read-only".to_owned()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProjectEffect {
    RecordRenamed {
        table: String,
        old: Key,
        new: Key,
    },
    RecordDeleted {
        table: String,
        key: Key,
    },
    MapRenamed {
        old: Key,
        new: Key,
    },
    MapDeleted {
        key: Key,
    },
    QuestRenamed {
        old: Key,
        new: Key,
    },
    QuestDeleted {
        key: Key,
    },
    SchemaChanged {
        table: String,
        fields: Vec<SchemaFieldPath>,
        /// False for metadata-only edits (description, hints, defaults) that
        /// leave every project tree row unchanged.
        refresh_tree: bool,
        /// The smallest schema-document refresh that shows the edit.
        refresh: SchemaRefresh,
    },
    GfxChanged {
        file: String,
        changes: Vec<(u32, Option<Vec<u8>>)>,
    },
    /// External disk reload: clear overrides and caches, then refresh docs.
    GfxReloaded {
        file: String,
        ids: Vec<u32>,
    },
    ClientFilesChanged {
        deleted: Vec<String>,
        renamed: Vec<(String, String)>,
    },
}

pub(crate) fn schema_affected_tables(project: &Project, table: &str) -> Vec<String> {
    let mut affected = vec![table.to_owned()];
    if let Some(schema) = project.schema(table) {
        if let Some(attachment) = &schema.attach_to {
            affected.push(attachment.table.clone());
        }
        for candidate in project.schemas.values() {
            if candidate
                .attach_to
                .as_ref()
                .is_some_and(|attachment| attachment.table == table)
            {
                affected.push(candidate.table.clone());
            }
        }
    }
    affected.sort();
    affected.dedup();
    affected
}

/// Whether `command` changes the record/map behind `document`. Used so Undo
/// in an open record document falls back to a project-wide edit (such as a
/// bulk edit) when the document's own history has nothing to undo.
fn project_command_touches_doc(command: &Command, document: &DocKey) -> bool {
    match command {
        Command::ImportProject { .. } => true,
        Command::SetValue { target, .. }
        | Command::InsertListItem { target, .. }
        | Command::RemoveListItem { target, .. }
        | Command::MoveListItem { target, .. }
        | Command::InsertAttachedRecord { target, .. }
        | Command::WithCreatedAttached { target, .. } => matches!(
            document,
            DocKey::Record { table, key } if table == &target.table && key == &target.key
        ),
        Command::SetQuestSource { key, .. } | Command::SetQuestMeta { key, .. } => {
            matches!(document, DocKey::Quest(quest) if quest == key)
        }
        Command::SetMapHeader { map, .. }
        | Command::SetMapEntity { map, .. }
        | Command::InsertMapEntity { map, .. }
        | Command::RemoveMapEntity { map, .. }
        | Command::SetMapGraphicTile { key: map, .. }
        | Command::SetMapGridTile { key: map, .. }
        | Command::SetMapEntities { key: map, .. }
        | Command::SetMapGraphicTiles { key: map, .. }
        | Command::SetMapGridTiles { key: map, .. }
        | Command::SetMapEntityTiles { key: map, .. } => {
            matches!(document, DocKey::Map(key) if key == map)
        }
        Command::Composite(commands) | Command::LinkNumbers { changes: commands } => commands
            .iter()
            .any(|command| project_command_touches_doc(command, document)),
        Command::WithLabel { command, .. } => project_command_touches_doc(command, document),
        _ => false,
    }
}

/// Whether `command` created the given document (so Undo in an otherwise
/// empty new document can remove it).
fn project_command_creates_doc(command: &Command, document: &DocKey) -> bool {
    match (command, document) {
        (
            Command::CreateRecord { table, key, .. },
            DocKey::Record {
                table: doc_table,
                key: doc_key,
            },
        ) => table == doc_table && key == doc_key,
        (Command::CreateMap { key, .. } | Command::DuplicateMap { key, .. }, DocKey::Map(doc))
        | (
            Command::CreateQuest { key, .. } | Command::DuplicateQuest { key, .. },
            DocKey::Quest(doc),
        ) => key == doc,
        (Command::Composite(commands), DocKey::Text(file)) => {
            let path = format!("client/{file}");
            commands.iter().any(|command| {
                matches!(
                    command,
                    Command::SetClientFile {
                        path: changed,
                        before: None,
                        after: Some(_),
                    } if changed == &path
                )
            })
        }
        (Command::WithLabel { command, .. }, document) => {
            project_command_creates_doc(command, document)
        }
        _ => false,
    }
}

/// Whether `command` affects the document behind `document`: edits a record,
/// map, schema, or tree action that changes that document.
fn project_command_affects_doc(command: &Command, document: &DocKey) -> bool {
    if project_command_touches_doc(command, document)
        || project_command_creates_doc(command, document)
    {
        return true;
    }
    match (command, document) {
        (
            Command::RenameKey { table, old, new },
            DocKey::Record {
                table: doc_table,
                key,
            },
        ) if table == doc_table => key == old || key == new,
        (Command::RenameMapKey { old, new }, DocKey::Map(key)) => key == old || key == new,
        (Command::RenameQuestKey { old, new }, DocKey::Quest(key)) => key == old || key == new,
        (Command::Schema(schema), DocKey::Schema(table)) => schema.table() == table,
        (Command::Schema(schema), DocKey::Record { table, .. }) => schema.table() == table,
        (
            Command::CreateSchema { table: changed, .. }
            | Command::DeleteSchema { table: changed, .. },
            DocKey::Schema(table),
        )
        | (
            Command::CreateSchema { table: changed, .. }
            | Command::DeleteSchema { table: changed, .. },
            DocKey::Record { table, .. },
        ) => changed == table,
        (
            Command::SetValue { target, .. }
            | Command::InsertListItem { target, .. }
            | Command::RemoveListItem { target, .. }
            | Command::MoveListItem { target, .. }
            | Command::InsertAttachedRecord { target, .. }
            | Command::WithCreatedAttached { target, .. },
            DocKey::Compare { table, left, right },
        ) => {
            target.table == *table
                && if target.table == "maps" {
                    false
                } else {
                    &target.key == left || &target.key == right
                }
        }
        (
            Command::SetMapHeader { map, .. }
            | Command::SetMapEntity { map, .. }
            | Command::InsertMapEntity { map, .. }
            | Command::RemoveMapEntity { map, .. },
            DocKey::Compare { table, left, right },
        ) if table == "maps" => map == left || map == right,
        (Command::Composite(commands), doc) | (Command::LinkNumbers { changes: commands }, doc) => {
            commands
                .iter()
                .any(|command| project_command_affects_doc(command, doc))
        }
        _ => false,
    }
}

fn map_layer_display_label(project: Option<&Project>, layer: &str) -> String {
    if let Some(schema) = project.and_then(|project| project.map_schema()) {
        if let Some(definition) = schema.graphic_layer(layer) {
            return definition.label.clone();
        }
        if let Some(definition) = schema.grid_layer(layer) {
            return definition.label.clone();
        }
        if let Some(definition) = schema.entity_layer(layer) {
            return crate::display::entity_layer_label(definition);
        }
    }
    crate::display::title_case_label(&layer.replace('_', " "))
}

/// Plain status-bar label for an undo/redo step, using display names and
/// schema field labels ("Change HP of Goat").
fn undo_action_label(project: Option<&Project>, command: &Command) -> String {
    let record_name = |table: &str, key: &Key| crate::display::record_name_opt(project, table, key);
    let field_name = |table: &str, path: &FieldPath| {
        let schema = project.and_then(|project| project.schema(table));
        crate::display::field_path_label(schema, path.as_str())
    };
    match command {
        Command::SetValue { target, path, .. } => {
            format!(
                "Change {} of {}",
                field_name(&target.table, path),
                record_name(&target.table, &target.key)
            )
        }
        Command::InsertListItem { target, path, .. } => {
            format!(
                "Add {} to {}",
                field_name(&target.table, path),
                record_name(&target.table, &target.key)
            )
        }
        Command::RemoveListItem { target, path, .. } => {
            format!(
                "Remove {} from {}",
                field_name(&target.table, path),
                record_name(&target.table, &target.key)
            )
        }
        Command::MoveListItem { target, path, .. } => {
            format!(
                "Move {} of {}",
                field_name(&target.table, path),
                record_name(&target.table, &target.key)
            )
        }
        Command::InsertAttachedRecord { target, .. } => {
            format!("Edit {}", record_name(&target.table, &target.key))
        }
        Command::WithCreatedAttached { command, .. } => undo_action_label(project, command),
        Command::SetFormula { field, .. } => {
            format!("Change {} formula", crate::display::formula_label(field))
        }
        Command::SetClientTables { .. } => "Change client drawing values".to_owned(),
        Command::SetGfxName {
            number: _,
            old,
            new,
        } => match new {
            Some(name) => format!("Rename graphics library to {name}"),
            None => match old {
                Some(name) => format!("Reset graphics library name from {name}"),
                None => "Rename graphics library".to_owned(),
            },
        },
        Command::SetGfxBitmap {
            file,
            id,
            before,
            after,
            ..
        } => {
            let entry_id = eostudio_core::gfx_lib::entry_id_for_resource(file, *id).unwrap_or(*id);
            let entry = crate::display::gfx_sheet_title(project, file, entry_id);
            match (before, after) {
                (None, Some(_)) => format!("Add {entry}"),
                (Some(_), None) => format!("Remove {entry}"),
                _ => format!("Replace {entry}"),
            }
        }
        Command::SetGfxFrame { file, entry_id, .. } => format!(
            "Paint {}",
            crate::display::gfx_sheet_title(project, file, *entry_id)
        ),
        Command::SetClientFile {
            path,
            before,
            after,
            ..
        } => {
            let relative = path.strip_prefix("client/").unwrap_or(path);
            let title = crate::display::client_file_title_in(project, relative);
            match (before, after) {
                (None, Some(_)) => format!("Create {title}"),
                (Some(_), None) => format!("Delete {title}"),
                _ => format!("Edit {title}"),
            }
        }
        Command::CreateRecord { table, key, .. } => format!(
            "Create {} {}",
            crate::display::table_singular_title_in(project, table),
            record_name(table, key)
        ),
        Command::DeleteRecord { table, key, .. } => format!(
            "Delete {} {}",
            crate::display::table_singular_title_in(project, table),
            record_name(table, key)
        ),
        Command::RenameKey { table, old, new } => {
            let key = if project
                .and_then(|project| project.tables.get(table))
                .is_some_and(|records| records.contains_key(new))
            {
                new
            } else {
                old
            };
            format!(
                "Rename {} {}",
                crate::display::table_singular_title_in(project, table),
                record_name(table, key)
            )
        }
        Command::CreateMap { key, .. } => format!("Create map {}", record_name("maps", key)),
        Command::DuplicateMap { key, .. } => {
            format!("Duplicate map {}", record_name("maps", key))
        }
        Command::DeleteMap { key, .. } => format!("Delete map {}", record_name("maps", key)),
        Command::RenameMapKey { old, .. } => format!("Rename map {}", record_name("maps", old)),
        Command::SetMapGraphicTile { key, layer, .. }
        | Command::SetMapGridTile { key, layer, .. }
        | Command::SetMapEntities { key, layer, .. }
        | Command::SetMapGraphicTiles { key, layer, .. }
        | Command::SetMapGridTiles { key, layer, .. }
        | Command::SetMapEntityTiles { key, layer, .. } => format!(
            "Paint {} on {}",
            map_layer_display_label(project, layer),
            record_name("maps", key)
        ),
        Command::SetMapHeader { map, path, .. } => format!(
            "Change {} of {}",
            field_name("maps", path),
            record_name("maps", map)
        ),
        Command::SetMapEntity {
            map, path, index, ..
        } => format!(
            "Change {} {} of {}",
            field_name("maps", path),
            index + 1,
            record_name("maps", map)
        ),
        Command::InsertMapEntity { map, index, .. } => {
            format!("Add entry {} to {}", index + 1, record_name("maps", map))
        }
        Command::RemoveMapEntity { map, index, .. } => {
            format!(
                "Remove entry {} from {}",
                index + 1,
                record_name("maps", map)
            )
        }
        Command::CreateQuest { key, .. } => format!("Create quest {}", record_name("quests", key)),
        Command::DuplicateQuest { key, .. } => {
            format!("Duplicate quest {}", record_name("quests", key))
        }
        Command::DeleteQuest { key, .. } => format!("Delete quest {}", record_name("quests", key)),
        Command::RenameQuestKey { old, .. } => {
            format!("Rename quest {}", record_name("quests", old))
        }
        Command::SetQuestSource { key, .. } => {
            format!("Translate quest {}", record_name("quests", key))
        }
        Command::SetQuestMeta { key, .. } => {
            format!("Edit quest metadata for {}", record_name("quests", key))
        }
        Command::Schema(command) => command.label(),
        Command::CreateSchema { table, .. } => format!(
            "Create {}",
            crate::display::table_singular_title_in(project, table)
        ),
        Command::DeleteSchema { table, .. } => {
            format!("Remove {}", crate::display::table_title_in(project, table))
        }
        Command::WithLabel { label, .. } => label.clone(),
        Command::LinkNumbers { .. } => "Link Records".to_owned(),
        Command::ImportProject { .. } => "Import".to_owned(),
        Command::Composite(commands) => {
            if let Some(Command::SetValue { target, path, .. }) = commands.first()
                && commands
                    .iter()
                    .all(|command| matches!(command, Command::SetValue { .. }))
            {
                let mut targets: BTreeSet<(String, Key)> = BTreeSet::new();
                for command in commands {
                    if let Command::SetValue { target, .. } = command {
                        targets.insert((target.table.clone(), target.key.clone()));
                    }
                }
                if targets.len() == 1
                    && let Some((table, key)) = targets.iter().next()
                {
                    return format!(
                        "Change {} of {}",
                        field_name(table, path),
                        record_name(table, key)
                    );
                }
                if targets.len() > 1 {
                    return format!(
                        "Change {} of {} {}",
                        field_name(&target.table, path),
                        targets.len(),
                        crate::display::table_title_in(project, &target.table)
                    );
                }
            }
            commands
                .first()
                .map(|command| undo_action_label(project, command))
                .unwrap_or_else(|| "Edit".to_owned())
        }
    }
}

/// Subject phrase for a guarded command skipped because a newer edit replaced
/// its field ("HP of Goat"), used in the "changed again later" status message.
fn undo_action_subject(project: Option<&Project>, command: &Command) -> String {
    let record_name = |table: &str, key: &Key| crate::display::record_name_opt(project, table, key);
    let field_name = |table: &str, path: &FieldPath| {
        let schema = project.and_then(|project| project.schema(table));
        crate::display::field_path_label(schema, path.as_str())
    };
    match command {
        Command::SetValue { target, path, .. } => format!(
            "{} of {}",
            field_name(&target.table, path),
            record_name(&target.table, &target.key)
        ),
        Command::WithCreatedAttached { command, .. } => undo_action_subject(project, command),
        Command::Composite(commands) => commands
            .iter()
            .find_map(|command| match command {
                Command::SetValue { target, path, .. } => Some(format!(
                    "{} of {}",
                    field_name(&target.table, path),
                    record_name(&target.table, &target.key)
                )),
                _ => None,
            })
            .unwrap_or_else(|| undo_action_label(project, command)),
        _ => undo_action_label(project, command),
    }
}

/// Wraps an edit to a missing attached record at index 0 with the command
/// that creates that record, so the first edit is one undo step.
fn wrap_missing_attached_creation(project: &Project, command: Command) -> Command {
    let Some((target, table)) = missing_attached_target(project, &command) else {
        return command;
    };
    let Some(record) = edit::default_attached_record(project, &target.table, &target.key, &table)
    else {
        return command;
    };
    Command::WithCreatedAttached {
        target,
        table,
        index: 0,
        record,
        command: Box::new(command),
    }
}

fn missing_attached_target(
    project: &Project,
    command: &Command,
) -> Option<(eostudio_core::edit::RecordRef, String)> {
    let check_path = |target: &eostudio_core::edit::RecordRef,
                      path: &FieldPath|
     -> Option<(eostudio_core::edit::RecordRef, String)> {
        let root = path.as_str().split(['.', '[']).next()?;
        let schema = project.schema(root)?;
        let attachment = schema.attach_to.as_ref()?;
        if attachment.table != target.table {
            return None;
        }
        if !path.as_str().starts_with(&format!("{root}[0]")) {
            return None;
        }
        let missing = project
            .attached
            .get(root)
            .and_then(|owners| owners.get(&target.key))
            .is_none_or(|records| records.is_empty());
        if !missing {
            return None;
        }
        Some((target.clone(), root.to_owned()))
    };
    match command {
        Command::SetValue { target, path, .. }
        | Command::InsertListItem { target, path, .. }
        | Command::RemoveListItem { target, path, .. }
        | Command::MoveListItem { target, path, .. } => check_path(target, path),
        Command::WithCreatedAttached { .. } | Command::InsertAttachedRecord { .. } => None,
        Command::WithLabel { command, .. } => missing_attached_target(project, command),
        Command::Composite(commands) | Command::LinkNumbers { changes: commands } => commands
            .iter()
            .find_map(|command| missing_attached_target(project, command)),
        _ => None,
    }
}

fn command_changes_record_set(command: &Command) -> bool {
    match command {
        Command::CreateRecord { .. }
        | Command::DeleteRecord { .. }
        | Command::CreateMap { .. }
        | Command::DuplicateMap { .. }
        | Command::DeleteMap { .. }
        | Command::CreateQuest { .. }
        | Command::DuplicateQuest { .. }
        | Command::DeleteQuest { .. }
        | Command::ImportProject { .. } => true,
        Command::WithLabel { command, .. } => command_changes_record_set(command),
        Command::Composite(commands) | Command::LinkNumbers { changes: commands } => {
            commands.iter().any(command_changes_record_set)
        }
        _ => false,
    }
}

fn command_effects(command: &Command, applying: bool) -> Vec<ProjectEffect> {
    match command {
        Command::WithLabel { command, .. } => command_effects(command, applying),
        Command::WithCreatedAttached { command, .. } => command_effects(command, applying),
        Command::ImportProject { .. } => Vec::new(),
        Command::InsertAttachedRecord { .. } => Vec::new(),
        Command::CreateRecord { table, key, .. } => {
            if applying {
                Vec::new()
            } else {
                vec![ProjectEffect::RecordDeleted {
                    table: table.clone(),
                    key: key.clone(),
                }]
            }
        }
        Command::DeleteRecord { table, key, .. } => {
            if applying {
                vec![ProjectEffect::RecordDeleted {
                    table: table.clone(),
                    key: key.clone(),
                }]
            } else {
                Vec::new()
            }
        }
        Command::RenameKey { table, old, new } => {
            let (from, to) = if applying { (old, new) } else { (new, old) };
            vec![ProjectEffect::RecordRenamed {
                table: table.clone(),
                old: from.clone(),
                new: to.clone(),
            }]
        }
        Command::CreateMap { key, .. } | Command::DuplicateMap { key, .. } => {
            if applying {
                Vec::new()
            } else {
                vec![ProjectEffect::MapDeleted { key: key.clone() }]
            }
        }
        Command::DeleteMap { key, .. } => {
            if applying {
                vec![ProjectEffect::MapDeleted { key: key.clone() }]
            } else {
                Vec::new()
            }
        }
        Command::RenameMapKey { old, new } => {
            let (from, to) = if applying { (old, new) } else { (new, old) };
            vec![ProjectEffect::MapRenamed {
                old: from.clone(),
                new: to.clone(),
            }]
        }
        Command::CreateQuest { key, .. } | Command::DuplicateQuest { key, .. } => {
            if applying {
                Vec::new()
            } else {
                vec![ProjectEffect::QuestDeleted { key: key.clone() }]
            }
        }
        Command::DeleteQuest { key, .. } => {
            if applying {
                vec![ProjectEffect::QuestDeleted { key: key.clone() }]
            } else {
                Vec::new()
            }
        }
        Command::RenameQuestKey { old, new } => {
            let (from, to) = if applying { (old, new) } else { (new, old) };
            vec![ProjectEffect::QuestRenamed {
                old: from.clone(),
                new: to.clone(),
            }]
        }
        Command::SetQuestSource { .. } | Command::SetQuestMeta { .. } => Vec::new(),
        Command::Schema(command) => vec![ProjectEffect::SchemaChanged {
            table: command.table().to_owned(),
            fields: command.touched_fields(),
            refresh_tree: !command.is_metadata_only(),
            refresh: command.refresh_kind(),
        }],
        Command::CreateSchema { table, .. } | Command::DeleteSchema { table, .. } => {
            vec![ProjectEffect::SchemaChanged {
                table: table.clone(),
                fields: Vec::new(),
                refresh_tree: true,
                refresh: eostudio_core::schema_edit::SchemaRefresh::Full,
            }]
        }
        Command::SetGfxBitmap {
            file,
            id,
            before,
            after,
            ..
        } => {
            let snapshot = if applying { after } else { before };
            vec![ProjectEffect::GfxChanged {
                file: file.clone(),
                changes: vec![(*id, snapshot.as_ref().map(|snapshot| snapshot.png.clone()))],
            }]
        }
        Command::SetGfxFrame {
            file,
            resource,
            bitmap_before,
            bitmap_after,
            ..
        } => {
            let snapshot = if applying {
                bitmap_after
            } else {
                bitmap_before
            };
            vec![ProjectEffect::GfxChanged {
                file: file.clone(),
                changes: vec![(
                    *resource,
                    snapshot.as_ref().map(|snapshot| snapshot.png.clone()),
                )],
            }]
        }
        Command::Composite(commands) | Command::LinkNumbers { changes: commands } => {
            let mut effects = Vec::new();
            let ordered: Vec<&Command> = if applying {
                commands.iter().collect()
            } else {
                commands.iter().rev().collect()
            };
            let mut deleted = Vec::new();
            let mut created = Vec::new();
            let mut changed = false;
            for command in ordered {
                if let Command::SetClientFile {
                    path,
                    before,
                    after,
                } = command
                {
                    let (before, after) = if applying {
                        (before.as_ref(), after.as_ref())
                    } else {
                        (after.as_ref(), before.as_ref())
                    };
                    let is_help_doc = path.starts_with("client/help/") && path.ends_with(".txt");
                    match (before, after) {
                        (Some(_), None) => {
                            if is_help_doc {
                                deleted.push(path.clone());
                            }
                            changed = true;
                        }
                        (None, Some(_)) => {
                            if is_help_doc {
                                created.push(path.clone());
                            }
                            changed = true;
                        }
                        (Some(_), Some(_)) => changed = true,
                        (None, None) => {}
                    }
                } else {
                    effects.extend(command_effects(command, applying));
                }
            }
            let mut renamed = Vec::new();
            if deleted.len() == 1 && created.len() == 1 {
                renamed.push((deleted.remove(0), created.remove(0)));
            }
            if changed || !deleted.is_empty() || !renamed.is_empty() {
                effects.push(ProjectEffect::ClientFilesChanged { deleted, renamed });
            }
            effects
        }
        Command::SetClientFile {
            path,
            before,
            after,
        } => {
            let (before, after) = if applying {
                (before.as_ref(), after.as_ref())
            } else {
                (after.as_ref(), before.as_ref())
            };
            match (before, after) {
                (Some(_), None) if path.starts_with("client/help/") && path.ends_with(".txt") => {
                    vec![ProjectEffect::ClientFilesChanged {
                        deleted: vec![path.clone()],
                        renamed: Vec::new(),
                    }]
                }
                (Some(_), Some(_)) => vec![ProjectEffect::ClientFilesChanged {
                    deleted: Vec::new(),
                    renamed: Vec::new(),
                }],
                _ => Vec::new(),
            }
        }
        Command::SetValue { .. }
        | Command::InsertListItem { .. }
        | Command::RemoveListItem { .. }
        | Command::MoveListItem { .. }
        | Command::SetMapHeader { .. }
        | Command::SetMapEntity { .. }
        | Command::InsertMapEntity { .. }
        | Command::RemoveMapEntity { .. }
        | Command::SetFormula { .. }
        | Command::SetClientTables { .. }
        | Command::SetGfxName { .. }
        | Command::SetMapGraphicTile { .. }
        | Command::SetMapGridTile { .. }
        | Command::SetMapEntities { .. }
        | Command::SetMapGraphicTiles { .. }
        | Command::SetMapGridTiles { .. }
        | Command::SetMapEntityTiles { .. } => Vec::new(),
    }
}

#[cfg(test)]
thread_local! {
    /// Per-thread startup path so app tests in parallel each open their own project.
    static TEST_STARTUP_PATH: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn set_startup_path_for_test(path: Option<PathBuf>) {
    TEST_STARTUP_PATH.with(|slot| *slot.borrow_mut() = path);
}

#[cfg(test)]
fn startup_path() -> Option<PathBuf> {
    TEST_STARTUP_PATH.with(|slot| slot.borrow_mut().take())
}

#[cfg(not(test))]
fn startup_path() -> Option<PathBuf> {
    std::env::args_os().nth(1).map(PathBuf::from)
}
