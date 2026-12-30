//! External-change file watching and the Changed on Disk dialog (M10 C,
//! r2-files findings 2 and 3).
//!
//! A `notify` recursive watcher runs on its own thread and sends debounced
//! batches of project-relative changed paths through bevel's thread-safe
//! `Sender` to the UI thread. Events under `.git/` and `.eostudio/` and
//! access-only events are ignored. The studio's own saves produce events too;
//! the project records path → content hash at save time, and the watcher
//! ignores events whose disk content equals the studio's last written content
//! for that path regardless of the current model.
//!
//! Paths with no unsaved edits reload automatically (and their open documents
//! refresh, clearing undo only because content really changed). Paths with
//! unsaved edits — open tab or not — are never reloaded silently: they are
//! collected into one "Changed on Disk" dialog offering Keep Mine, Use Disk
//! and Show Diff per item and for all.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender as ChannelSender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bevel::{Sender, Ui};
use eostudio_core::edit::UndoStack;
use eostudio_core::index::RefIndex;
use eostudio_core::project::{Fs, NativeFs, ReloadChange, ReloadReport, hash_bytes};
use notify::event::ModifyKind;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::app::{App, ProjectEffect};
use crate::dialogs::changed_on_disk::{
    ChangedOnDiskDialog, ChangedOnDiskItem, ChangedOnDiskMode, DiffContent,
    refresh_changed_on_disk_dialog, show_changed_on_disk_dialog,
};
use crate::documents::DocKey;
use crate::msg::{FindMsg, Msg, WatchMsg};
use crate::shell::status;

/// Quiet period after the last event before a watcher batch is delivered.
const DEBOUNCE: Duration = Duration::from_millis(180);
/// Bounds for expanding a newly appeared folder into its files on the watcher thread.
const MAX_FOLDER_EXPAND_DEPTH: usize = 16;
const MAX_FOLDER_EXPAND_FILES: usize = 65_536;

type NotifyResult = notify::Result<notify::Event>;

enum WatchInput {
    /// A project-relative changed path; `expand_folder` is set for create and rename
    /// events, whose folder with files is often reported only as the folder on Linux.
    Path {
        path: String,
        expand_folder: bool,
    },
    Stop,
}

/// The background file watcher and its debouncing worker.
struct ProjectWatcher {
    _watch: RecommendedWatcher,
    input: ChannelSender<WatchInput>,
    worker: Option<JoinHandle<()>>,
}

impl ProjectWatcher {
    fn start(root: &Path, sender: Sender<Msg>) -> Result<Self, String> {
        let root = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let (input, receiver) = mpsc::channel::<WatchInput>();
        let event_sender = input.clone();
        let watched_root = root.clone();
        let handler = move |result: NotifyResult| {
            let Ok(event) = result else {
                return;
            };
            // Reads/opens produce Access events; only mutations are project changes.
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            let expand_folder = matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
            );
            for path in event.paths {
                let Some(relative) = relative_to_root(&watched_root, &path) else {
                    continue;
                };
                if event_sender
                    .send(WatchInput::Path {
                        path: relative,
                        expand_folder,
                    })
                    .is_err()
                {
                    break;
                }
            }
        };
        let mut watch = RecommendedWatcher::new(handler, notify::Config::default())
            .map_err(|error| error.to_string())?;
        watch
            .watch(&root, RecursiveMode::Recursive)
            .map_err(|error| error.to_string())?;
        let worker = thread::Builder::new()
            .name("eostudio watch".to_owned())
            .spawn(move || {
                while let Ok(first) = receiver.recv() {
                    let WatchInput::Path {
                        path,
                        expand_folder,
                    } = first
                    else {
                        break;
                    };
                    let mut pending = BTreeMap::<String, bool>::new();
                    pending.insert(path, expand_folder);
                    loop {
                        match receiver.recv_timeout(DEBOUNCE) {
                            Ok(WatchInput::Path {
                                path,
                                expand_folder,
                            }) => {
                                *pending.entry(path).or_default() |= expand_folder;
                            }
                            Ok(WatchInput::Stop) | Err(RecvTimeoutError::Disconnected) => {
                                return;
                            }
                            Err(RecvTimeoutError::Timeout) => break,
                        }
                    }
                    let mut paths = BTreeSet::new();
                    for (path, expand_folder) in pending {
                        if expand_folder && root.join(&path).is_dir() {
                            expand_folder_files(&root, &path, &mut paths);
                        } else {
                            paths.insert(path);
                        }
                    }
                    if !paths.is_empty() {
                        sender.send(Msg::Watch(WatchMsg::Changed {
                            paths: paths.into_iter().collect(),
                        }));
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            _watch: watch,
            input,
            worker: Some(worker),
        })
    }
}

impl Drop for ProjectWatcher {
    fn drop(&mut self) {
        let _ = self.input.send(WatchInput::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Adds the files below a newly appeared folder to `out`, bounded in depth and count.
/// Runs on the watcher's worker thread, never on the UI thread.
fn expand_folder_files(root: &Path, relative: &str, out: &mut BTreeSet<String>) {
    let mut stack = vec![(root.join(relative), 0usize)];
    let mut visited = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if depth > MAX_FOLDER_EXPAND_DEPTH || visited >= MAX_FOLDER_EXPAND_FILES {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if visited >= MAX_FOLDER_EXPAND_FILES {
                break;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            let Some(relative) = relative_to_root(root, &path) else {
                continue;
            };
            visited += 1;
            if file_type.is_dir() {
                stack.push((path, depth + 1));
            } else if file_type.is_file() {
                out.insert(relative);
            }
        }
    }
}

fn relative_to_root(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in relative.components() {
        let part = component.as_os_str().to_string_lossy();
        match part.as_ref() {
            "" | "." => {}
            ".git" | ".eostudio" => return None,
            other if eostudio_core::project::is_temp_file_name(other) => return None,
            other => parts.push(other.to_owned()),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// App-side watcher state.
#[derive(Default)]
pub(crate) struct WatchState {
    watcher: Option<ProjectWatcher>,
    /// External changed paths held for each dirty open document.
    pub(crate) pending: HashMap<DocKey, Vec<String>>,
    /// Number of watcher batches that changed the model (own saves do not count).
    pub(crate) reload_count: u64,
    /// Number of debounced watcher batches delivered to the app.
    pub(crate) batch_count: u64,
}

impl WatchState {
    #[cfg(test)]
    pub(crate) fn is_watching(&self) -> bool {
        self.watcher.is_some()
    }

    /// Starts watching `root` for the open project, replacing any previous watcher.
    pub(crate) fn attach(&mut self, ui: &mut Ui<Msg>, root: &Path) {
        self.detach();
        self.reload_count = 0;
        self.batch_count = 0;
        #[cfg(test)]
        if WATCHING_OFF.get() {
            return;
        }
        match ProjectWatcher::start(root, ui.sender()) {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(error) => {
                ui.sender().send(Msg::Watch(WatchMsg::Unavailable(error)));
            }
        }
    }

    /// Stops watching (when the project closes) and forgets pending paths.
    pub(crate) fn detach(&mut self) {
        self.watcher = None;
        self.pending.clear();
    }

    /// Drops pending state for a closed document.
    pub(crate) fn document_closed(&mut self, key: &DocKey) {
        self.pending.remove(key);
    }

    /// The studio saved the project, overwriting any pending external versions.
    pub(crate) fn on_project_saved(&mut self, _ui: &mut Ui<Msg>) {
        self.pending.clear();
    }
}

#[cfg(test)]
thread_local! {
    static WATCHING_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Opens projects without live file watching, for tests of what a save itself
/// detects: a late notice would put its own window over the prompt being tested.
#[cfg(test)]
pub(crate) fn set_watching_off_for_test(off: bool) {
    WATCHING_OFF.set(off);
}

/// Routes one watcher/dialog message from the app loop.
pub(crate) fn handle_watch_message(app: &mut App, ui: &mut Ui<Msg>, message: WatchMsg) {
    match message {
        WatchMsg::Changed { paths } => handle_changed(app, ui, paths),
        WatchMsg::Unavailable(error) => {
            app.log_output(ui, format!("File watching unavailable: {error}"));
        }
        WatchMsg::ChangedOnDiskSelect(row) => select_conflict(app, ui, row),
        WatchMsg::ChangedOnDiskKeep => keep_conflicts(app, ui, Some(selected_index(app))),
        WatchMsg::ChangedOnDiskUse => use_disk_conflicts(app, ui, Some(selected_index(app))),
        WatchMsg::ChangedOnDiskKeepAll => keep_conflicts(app, ui, None),
        WatchMsg::ChangedOnDiskUseAll => use_disk_conflicts(app, ui, None),
        WatchMsg::ChangedOnDiskShowDiff => show_conflict_diff(app, ui),
        WatchMsg::ChangedOnDiskCancel | WatchMsg::ChangedOnDiskClosed => cancel_dialog(app, ui),
    }
}

fn selected_index(app: &App) -> usize {
    app.changed_on_disk_dialog
        .as_ref()
        .map_or(0, |dialog| dialog.selected)
}

fn display_for_path(app: &App, path: &str) -> String {
    let project = app.open.as_ref().map(|open| open.project.as_ref());
    crate::display::changed_path_title(project, path)
}

fn disk_hash_for(app: &App, path: &str) -> Option<String> {
    let root = app.open.as_ref()?.path.to_string_lossy().into_owned();
    NativeFs
        .read(&format!("{root}/{path}"))
        .ok()
        .map(|bytes| hash_bytes(&bytes))
}

fn conflict_item(app: &App, path: &str, save: bool) -> ChangedOnDiskItem {
    ChangedOnDiskItem {
        path: path.to_owned(),
        display: display_for_path(app, path),
        reason: if save {
            "Changed on disk since it was opened.".to_owned()
        } else {
            "Changed on disk while you have unsaved edits.".to_owned()
        },
        disk_hash: disk_hash_for(app, path),
    }
}

fn heading_for(save: bool) -> &'static str {
    if save {
        "These items changed on disk since you opened them. Choose which version to keep before saving."
    } else {
        "These items have unsaved edits and also changed on disk. Choose which version to keep."
    }
}

/// Shows the Changed on Disk dialog for conflicts discovered by Save.
pub(crate) fn show_save_conflicts(app: &mut App, ui: &mut Ui<Msg>, paths: &[String]) {
    let items: Vec<ChangedOnDiskItem> = paths
        .iter()
        .map(|path| conflict_item(app, path, true))
        .collect();
    let dialog = show_changed_on_disk_dialog(
        ui,
        app.form,
        ChangedOnDiskMode::Save,
        heading_for(true),
        items,
    );
    app.changed_on_disk_dialog = Some(dialog);
}

fn add_external_conflicts(app: &mut App, ui: &mut Ui<Msg>, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    if let Some(dialog) = app.changed_on_disk_dialog.as_ref() {
        let save = dialog.is_save();
        let new_items: Vec<ChangedOnDiskItem> = paths
            .iter()
            .filter(|path| !dialog.items.iter().any(|item| &item.path == *path))
            .map(|path| conflict_item(app, path, save))
            .collect();
        if let Some(dialog) = app.changed_on_disk_dialog.as_mut() {
            dialog.items.extend(new_items);
            refresh_changed_on_disk_dialog(ui, dialog);
        }
        return;
    }
    let items = paths
        .iter()
        .map(|path| conflict_item(app, path, false))
        .collect();
    let dialog = show_changed_on_disk_dialog(
        ui,
        app.form,
        ChangedOnDiskMode::External,
        heading_for(false),
        items,
    );
    app.changed_on_disk_dialog = Some(dialog);
}

fn note_pending(app: &mut App, paths: &[String]) {
    let project = app.open.as_ref().map(|open| open.project.as_ref());
    for path in paths {
        for document in &app.documents {
            if crate::shell::git_reload::document_owns_path(project, &document.key, path) {
                let entry = app.watch.pending.entry(document.key.clone()).or_default();
                if !entry.contains(path) {
                    entry.push(path.clone());
                }
            }
        }
    }
}

fn forget_pending(app: &mut App, paths: &[String]) {
    for path in paths {
        for entry in app.watch.pending.values_mut() {
            entry.retain(|held| held != path);
        }
    }
    app.watch.pending.retain(|_, paths| !paths.is_empty());
}

fn handle_changed(app: &mut App, ui: &mut Ui<Msg>, paths: Vec<String>) {
    app.watch.batch_count += 1;
    let (root, paths) = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        let root = open.path.to_string_lossy().into_owned();
        let root_path = Path::new(&root);
        // Drop only paths whose disk bytes still match what the studio last loaded
        // or saved. Timestamps are never used, so replaced files with old write times
        // are still noticed while reads and time-only changes are ignored.
        // A folder that exists on disk is not a project file: Windows reports the folder
        // as changed whenever a file inside it is written, and reading it fails.
        let external: Vec<String> = paths
            .into_iter()
            .filter(|path| {
                let on_disk = root_path.join(path);
                !std::fs::metadata(&on_disk).is_ok_and(|metadata| metadata.is_dir())
            })
            .filter(|path| !open.project.matches_seen_content(&NativeFs, &root, path))
            .collect();
        if external.is_empty() {
            return;
        }
        (root, external)
    };
    // A stroke still being drawn is an unsaved edit like any other.
    app.finish_live_map_strokes(ui);
    let mut reload_paths = Vec::new();
    let mut conflicts = Vec::new();
    for path in paths {
        let owns_dirty = {
            let project = app.open.as_ref().map(|open| open.project.as_ref());
            app.documents.iter().any(|document| {
                document.dirty
                    && crate::shell::git_reload::document_owns_path(project, &document.key, &path)
            })
        };
        let unsaved = app
            .open
            .as_ref()
            .is_some_and(|open| open.project.has_unsaved_path(&path))
            || owns_dirty;
        if unsaved {
            conflicts.push(path);
        } else {
            reload_paths.push(path);
        }
    }
    if !reload_paths.is_empty() {
        let Some(report) = app.edit_project(|project, refs| {
            let report = project.reload_changed(&NativeFs, &root, &reload_paths);
            if report.has_model_changes() {
                *refs = RefIndex::build(project);
            }
            report
        }) else {
            return;
        };
        apply_report(app, ui, report);
    }
    if !conflicts.is_empty() {
        note_pending(app, &conflicts);
        add_external_conflicts(app, ui, conflicts);
    }
}

fn select_conflict(app: &mut App, ui: &mut Ui<Msg>, row: usize) {
    let show_diff_path = {
        let Some(dialog) = app.changed_on_disk_dialog.as_mut() else {
            return;
        };
        if dialog.items.is_empty() {
            return;
        }
        dialog.selected = row.min(dialog.items.len() - 1);
        dialog
            .showing_diff
            .then(|| dialog.items[dialog.selected].path.clone())
    };
    if let Some(path) = show_diff_path {
        let diff = conflict_diff_content(app, &path);
        if let Some(dialog) = app.changed_on_disk_dialog.as_mut() {
            dialog.diff_content = diff;
        }
    }
    if let Some(dialog) = app.changed_on_disk_dialog.as_mut() {
        refresh_changed_on_disk_dialog(ui, dialog);
    }
}

fn show_conflict_diff(app: &mut App, ui: &mut Ui<Msg>) {
    let path = {
        let Some(dialog) = app.changed_on_disk_dialog.as_mut() else {
            return;
        };
        let Some(item) = dialog.items.get(dialog.selected) else {
            return;
        };
        dialog.showing_diff = true;
        item.path.clone()
    };
    let diff = conflict_diff_content(app, &path);
    if let Some(dialog) = app.changed_on_disk_dialog.as_mut() {
        dialog.diff_content = diff;
        refresh_changed_on_disk_dialog(ui, dialog);
    }
}

fn cancel_dialog(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(dialog) = app.changed_on_disk_dialog.take() else {
        return;
    };
    let paths: Vec<String> = dialog.items.iter().map(|item| item.path.clone()).collect();
    forget_pending(app, &paths);
    ui.close(dialog.form);
    if dialog.is_save() {
        app.cancel_after_save();
        status::set_message(ui, app.status, "Save canceled");
    } else {
        app.cancel_remaining_after_save_actions();
        status::set_message(ui, app.status, "Kept your version");
    }
    app.refresh_commands(ui);
}

fn finish_dialog(app: &mut App, ui: &mut Ui<Msg>, dialog: ChangedOnDiskDialog) {
    let save = dialog.is_save();
    ui.close(dialog.form);
    if save {
        if !app.save_project(ui) {
            app.refresh_commands(ui);
        }
    } else {
        status::set_message(ui, app.status, "Kept your version");
        app.refresh_commands(ui);
    }
}

fn keep_conflicts(app: &mut App, ui: &mut Ui<Msg>, only: Option<usize>) {
    let Some(mut dialog) = app.changed_on_disk_dialog.take() else {
        return;
    };
    let chosen: BTreeSet<usize> = match only {
        Some(index) if index < dialog.items.len() => BTreeSet::from([index]),
        Some(_) => BTreeSet::new(),
        None => (0..dialog.items.len()).collect(),
    };
    let mut kept = Vec::new();
    let mut removed_paths = Vec::new();
    let mut accepted: Vec<(String, Option<String>)> = Vec::new();
    for (index, item) in dialog.items.drain(..).enumerate() {
        if chosen.contains(&index) {
            removed_paths.push(item.path.clone());
            accepted.push((item.path, item.disk_hash));
        } else {
            kept.push(item);
        }
    }
    if !accepted.is_empty() {
        app.edit_project(|project, _| {
            for (path, hash) in accepted {
                project.accept_disk_version(&path, hash);
            }
        });
    }
    forget_pending(app, &removed_paths);
    dialog.items = kept;
    dialog.selected = 0;
    if dialog.items.is_empty() {
        finish_dialog(app, ui, dialog);
    } else {
        refresh_changed_on_disk_dialog(ui, &mut dialog);
        app.changed_on_disk_dialog = Some(dialog);
    }
}

fn use_disk_conflicts(app: &mut App, ui: &mut Ui<Msg>, only: Option<usize>) {
    let Some(mut dialog) = app.changed_on_disk_dialog.take() else {
        return;
    };
    let chosen: BTreeSet<usize> = match only {
        Some(index) if index < dialog.items.len() => BTreeSet::from([index]),
        Some(_) => BTreeSet::new(),
        None => (0..dialog.items.len()).collect(),
    };
    if chosen.is_empty() {
        app.changed_on_disk_dialog = Some(dialog);
        return;
    }
    let chosen_paths: Vec<String> = chosen
        .iter()
        .filter_map(|index| dialog.items.get(*index).map(|item| item.path.clone()))
        .collect();
    let Some(root) = app
        .open
        .as_ref()
        .map(|open| open.path.to_string_lossy().into_owned())
    else {
        app.changed_on_disk_dialog = Some(dialog);
        return;
    };
    app.finish_live_map_strokes(ui);
    let Some(report) = app.edit_project(|project, refs| {
        let report = project.reload_changed_forced(&NativeFs, &root, &chosen_paths);
        if report.has_model_changes() {
            *refs = RefIndex::build(project);
        }
        report
    }) else {
        return;
    };
    let failed_messages: BTreeMap<String, String> = report
        .errors
        .iter()
        .map(|error| (error.path.replace('\\', "/"), error.message.clone()))
        .collect();
    let failed: BTreeSet<String> = failed_messages.keys().cloned().collect();
    let resolved_paths: Vec<String> = chosen_paths
        .iter()
        .filter(|path| !failed.contains(path.as_str()))
        .cloned()
        .collect();
    let failed_paths: Vec<String> = chosen_paths
        .iter()
        .filter(|path| failed.contains(path.as_str()))
        .cloned()
        .collect();
    apply_report(app, ui, report);
    forget_pending(app, &resolved_paths);
    if let Some(error) = failed_paths.first() {
        let name = dialog
            .items
            .iter()
            .find(|item| &item.path == error)
            .map(|item| item.display.clone())
            .unwrap_or_else(|| display_for_path(app, error));
        let message = failed_messages
            .get(error)
            .map(String::as_str)
            .unwrap_or("could not read the file");
        status::set_message(ui, app.status, format!("Reload failed: {name}: {message}"));
    }
    let mut kept = Vec::new();
    for (index, item) in dialog.items.drain(..).enumerate() {
        if chosen.contains(&index) && !failed.contains(&item.path) {
            continue;
        }
        kept.push(item);
    }
    dialog.items = kept;
    dialog.selected = 0;
    if dialog.items.is_empty() {
        finish_dialog(app, ui, dialog);
    } else {
        refresh_changed_on_disk_dialog(ui, &mut dialog);
        app.changed_on_disk_dialog = Some(dialog);
    }
}

/// Semantic diff preview for Show Diff: same Git semantic diff functions and
/// schema field labels/reference names, with Mine and On Disk as the columns.
fn conflict_diff_content(app: &App, path: &str) -> DiffContent {
    let Some(open) = app.open.as_ref() else {
        return DiffContent::Text("No project open.".to_owned());
    };
    let root = open.path.to_string_lossy().into_owned();
    let disk = NativeFs.read(&format!("{root}/{path}")).ok();
    let mine = {
        let mut clone = (*open.project).clone();
        let mem = eostudio_core::project::MemoryFs::new();
        clone
            .save(&mem, "")
            .ok()
            .and_then(|_| mem.snapshot().get(path).cloned())
    };
    if path.ends_with(".png") {
        return DiffContent::Text(image_diff_text(disk.as_deref(), mine.as_deref()));
    }
    match eostudio_git::semantic_file_diff(&open.project, path, mine.as_deref(), disk.as_deref()) {
        Ok(Some(file)) => match file.change {
            eostudio_git::FileChange::Record(diff) => {
                let Some(source) = app.bitmaps.as_ref() else {
                    return DiffContent::Text("No graphics source is loaded.".to_owned());
                };
                let rows = crate::git_diff_doc::record_diff_rows_for_bytes(
                    &open.project,
                    source,
                    &diff,
                    mine.as_deref(),
                    disk.as_deref(),
                );
                DiffContent::Table(
                    rows.into_iter()
                        .map(|row| {
                            let side = |cell: Option<crate::git_diff_doc::DiffCell>,
                                        missing: &str| {
                                match cell {
                                    Some(cell) if cell.image.is_some() => {
                                        format!("{} {}", row.label, cell.text)
                                    }
                                    Some(cell) => cell.text,
                                    None => missing.to_owned(),
                                }
                            };
                            (
                                row.label.clone(),
                                side(row.before, "(missing)"),
                                side(row.after, "(missing)"),
                            )
                        })
                        .collect(),
                )
            }
            eostudio_git::FileChange::Map(diff) => {
                DiffContent::Table(map_diff_rows(open.project.map_schema(), &diff))
            }
            eostudio_git::FileChange::Text(diff) => DiffContent::Text(format_text_diff(&diff)),
        },
        Ok(None) => DiffContent::Text("The versions are identical.".to_owned()),
        Err(error) => DiffContent::Text(format!("Could not compare the versions: {error}")),
    }
}

fn map_diff_rows(
    schema: Option<&eostudio_core::schema::Schema>,
    diff: &eostudio_git::MapDiff,
) -> Vec<(String, String, String)> {
    let mut rows = Vec::new();
    for change in &diff.header {
        rows.push((
            change.label.clone(),
            change.before.clone(),
            change.after.clone(),
        ));
    }
    let layer_label = |key: &str| {
        let Some(map) = schema.and_then(|schema| schema.map.as_ref()) else {
            return key.to_owned();
        };
        if let Some(layer) = map.graphic_layers.iter().find(|layer| layer.key == key) {
            return layer.label.clone();
        }
        if let Some(layer) = map.grid_layers.iter().find(|layer| layer.key == key) {
            return layer.label.clone();
        }
        key.to_owned()
    };
    for change in &diff.tiles {
        let value =
            |tile: Option<i32>| tile.map_or_else(|| "(empty)".to_owned(), |tile| tile.to_string());
        rows.push((
            format!(
                "{} ({}, {})",
                layer_label(&change.layer),
                change.x,
                change.y
            ),
            value(change.before),
            value(change.after),
        ));
    }
    for change in &diff.entities {
        let custom = |key: &str| {
            schema
                .and_then(|schema| schema.map.as_ref())
                .and_then(|map| map.entity_layers.iter().find(|layer| layer.key == key))
                .map(|layer| layer.label.clone())
                .unwrap_or_else(|| key.to_owned())
        };
        let kind = match &change.kind {
            eostudio_git::MapEntityKind::Spawn => "NPC spawn".to_owned(),
            eostudio_git::MapEntityKind::Item => "Item spawn".to_owned(),
            eostudio_git::MapEntityKind::Warp => "Warp".to_owned(),
            eostudio_git::MapEntityKind::Door => "Door".to_owned(),
            eostudio_git::MapEntityKind::Sign => "Sign".to_owned(),
            eostudio_git::MapEntityKind::Custom(key) => custom(key),
        };
        rows.push((
            format!("{kind} ({}, {})", change.x, change.y),
            change.before.clone().unwrap_or_else(|| "(none)".to_owned()),
            change.after.clone().unwrap_or_else(|| "(none)".to_owned()),
        ));
    }
    if rows.is_empty() {
        rows.push((
            "Map".to_owned(),
            "Same content".to_owned(),
            "Same content".to_owned(),
        ));
    }
    rows
}

fn format_text_diff(diff: &eostudio_git::TextDiff) -> String {
    let mut out = String::from("Mine is your version; On Disk is the file on disk.\n\n");
    if diff.hunks.is_empty() {
        out.push_str("No changed lines.");
        return out;
    }
    for hunk in &diff.hunks {
        for line in &hunk.lines {
            match line.kind {
                eostudio_git::TextLineKind::Context => {
                    out.push_str(&format!("Both: {}\n", line.text));
                }
                eostudio_git::TextLineKind::Removed => {
                    out.push_str(&format!("Mine: {}\n", line.text));
                }
                eostudio_git::TextLineKind::Added => {
                    out.push_str(&format!("On Disk: {}\n", line.text));
                }
            }
        }
    }
    out
}

fn image_diff_text(disk: Option<&[u8]>, mine: Option<&[u8]>) -> String {
    let describe = |label: &str, bytes: Option<&[u8]>| match bytes {
        None => format!("{label}: missing"),
        Some(bytes) => match eostudio_egf::png::decode_png(bytes) {
            Ok(image) => format!(
                "{label}: {} \u{00d7} {}, {} bytes",
                image.width,
                image.height,
                bytes.len()
            ),
            Err(_) => format!("{label}: {} bytes (not a readable PNG)", bytes.len()),
        },
    };
    format!(
        "The images differ.\n{}\n{}",
        describe("Mine", mine),
        describe("On Disk", disk)
    )
}

/// Applies a reload report: logs, clears undo only for documents whose content
/// really reloaded, updates caches and derived UI.
fn apply_report(app: &mut App, ui: &mut Ui<Msg>, report: ReloadReport) {
    for note in &report.notes {
        app.log_output(ui, note.clone());
    }
    for error in &report.errors {
        app.log_output(ui, format!("Reload failed: {}", error.path));
    }
    if let Some(error) = report.errors.first() {
        status::set_message(ui, app.status, format!("Reload failed: {}", error.message));
    }
    if !report.has_model_changes() {
        return;
    }
    app.watch.reload_count += 1;
    if let Some(open) = app.open.as_ref() {
        let model =
            crate::shell::project_tree::build_model_for_app(&open.project, app.bitmaps.as_ref());
        app.tree.update_model(ui, &mut app.project_tree, model);
    }
    if !report.changes.is_empty() {
        let message = format!(
            "Reloaded {} external change(s) from disk",
            report.changes.len()
        );
        app.log_output(ui, message.clone());
        crate::shell::status::set_message(ui, app.status, message);
    }
    if report.lock_repaired {
        crate::shell::status::set_message(ui, app.status, "Repaired conflicted ids.lock.toml");
        app.notify_lock_repaired(ui);
    }

    if !report.reloaded_paths.is_empty() {
        reset_documents_for_reload(app, ui, &report.reloaded_paths);
    }

    let mut effects = Vec::new();
    let mut deleted_client = Vec::new();
    let mut schema_tables = Vec::new();
    let mut gfx_reloads: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    for change in &report.changes {
        match change {
            ReloadChange::Record {
                table,
                key,
                removed: true,
            } => effects.push(ProjectEffect::RecordDeleted {
                table: table.clone(),
                key: key.clone(),
            }),
            ReloadChange::Map { key, removed: true } => {
                effects.push(ProjectEffect::MapDeleted { key: key.clone() })
            }
            ReloadChange::ClientFile {
                relative,
                removed: true,
            } => deleted_client.push(format!("client/{relative}")),
            ReloadChange::Quest { key, removed: true } => {
                if let Some(index) = app
                    .documents
                    .iter()
                    .position(|document| document.key == DocKey::Quest(key.clone()))
                {
                    let document = app.documents.remove(index);
                    ui.remove_panel(document.panel);
                }
            }
            ReloadChange::Schema { table } => schema_tables.push(table.clone()),
            ReloadChange::GfxBitmap { file, id, .. } => {
                gfx_reloads.entry(file.clone()).or_default().insert(*id);
            }
            ReloadChange::GfxMeta { file } => {
                let ids: Vec<u32> = app
                    .open
                    .as_ref()
                    .and_then(|open| open.project.graphics.files.get(file))
                    .map(|gfx| gfx.bitmaps.keys().copied().collect())
                    .unwrap_or_default();
                gfx_reloads.entry(file.clone()).or_default().extend(ids);
            }
            ReloadChange::GfxLayers { file, resource, .. } => {
                gfx_reloads
                    .entry(file.clone())
                    .or_default()
                    .insert(*resource);
            }
            _ => {}
        }
    }
    for (file, ids) in gfx_reloads {
        effects.push(ProjectEffect::GfxReloaded {
            file,
            ids: ids.into_iter().collect(),
        });
    }
    if !deleted_client.is_empty() {
        effects.push(ProjectEffect::ClientFilesChanged {
            deleted: deleted_client,
            renamed: Vec::new(),
        });
    }
    for table in schema_tables {
        effects.push(ProjectEffect::SchemaChanged {
            table,
            fields: Vec::new(),
            refresh_tree: true,
            refresh: eostudio_core::schema_edit::SchemaRefresh::Full,
        });
    }
    if let Some(bitmaps) = app.bitmaps.as_ref()
        && report
            .changes
            .iter()
            .any(|change| matches!(change, ReloadChange::Schema { table } if table == "maps"))
        && let Some(schema) = app
            .open
            .as_ref()
            .and_then(|open| open.project.map_schema())
            .cloned()
    {
        bitmaps.set_map_schema(schema);
    }
    app.apply_project_effects(ui, &effects);
    if report
        .changes
        .iter()
        .any(|change| matches!(change, ReloadChange::Formulas))
        && let Some(open) = app.open.as_ref()
    {
        let project = open.project.clone();
        for document in &mut app.documents {
            if document.key == DocKey::Formulas
                && let Some(formula) = document.formula.as_mut()
            {
                crate::formula_doc::refresh_formula_doc(ui, formula, &project);
            }
        }
    }
    let query = app.find.query.clone();
    app.handle_find(ui, FindMsg::QueryChanged(query));
    app.schedule_validation(ui, None, false);
    app.refresh_linkable_numbers_background(ui, true);
}

/// Clears undo and unsaved marks only for documents owning a path that was
/// actually reloaded from disk, and drops project-undo entries that targeted
/// reloaded records/maps.
fn reset_documents_for_reload(app: &mut App, ui: &mut Ui<Msg>, paths: &[String]) {
    if paths.is_empty() {
        return;
    }
    let project = app.open.as_ref().map(|open| open.project.clone());
    for document in &mut app.documents {
        if !paths.iter().any(|path| {
            crate::shell::git_reload::document_owns_path(project.as_deref(), &document.key, path)
        }) {
            continue;
        }
        if let DocKey::Quest(key) = &document.key
            && let (Some(project), Some(quest)) = (project.as_deref(), document.quest.as_mut())
        {
            crate::quest_doc::reset_for_reload(ui, quest, project, key);
        }
        document.undo = UndoStack::new();
        document.save_point = document.undo.save_point();
        document.save_cursor = 0;
        document.dirty = false;
        let panel = document.panel;
        ui.set_panel_dirty(panel, false);
    }
    let mut save_point = app.project_undo.save_point();
    let mut save_cursor = 0usize;
    for path in paths {
        let mapping = eostudio_git::map_path(path);
        match mapping.kind {
            eostudio_git::PathKind::Record => {
                if let (Some(table), Some(key)) = (mapping.table.clone(), mapping.record_key()) {
                    app.project_undo
                        .drop_record(&table, &key, &mut save_point, &mut save_cursor);
                }
            }
            eostudio_git::PathKind::Map => {
                if let Some(key) = mapping.record_key() {
                    app.project_undo
                        .drop_record("maps", &key, &mut save_point, &mut save_cursor);
                }
            }
            eostudio_git::PathKind::QuestMeta => {
                if let Some(key) = mapping.record_key() {
                    app.project_undo
                        .drop_quest_meta(&key, &mut save_point, &mut save_cursor);
                }
            }
            _ => {}
        }
    }
}
