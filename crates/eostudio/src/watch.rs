//! External-change file watching and the changed-on-disk notice bar (M10 C).
//!
//! A `notify` recursive watcher runs on its own thread and sends debounced batches of
//! project-relative changed paths through bevel's thread-safe `Sender` to the UI thread.
//! Events under `.git/` and `.eostudio/` and access-only events are ignored. The studio's own
//! saves produce events too; the project records path → content hash plus a save generation at
//! save time, and the watcher ignores events whose disk content equals the last studio-written
//! content for that path regardless of the current model. Other changed files are external.
//! Dirty open documents (including model paths with unsaved edits) are held back: their external
//! paths stay pending behind a notice bar ("<document> changed on disk while you have unsaved
//! edits." with Reload / Keep mine buttons) until the user chooses, so an external edit never
//! silently discards unsaved studio edits.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender as ChannelSender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bevel::{Align, Bevel, Button, Handle, Label, Panel, Sender, Ui};
use eostudio_core::edit::UndoStack;
use eostudio_core::index::RefIndex;
use eostudio_core::project::{NativeFs, ReloadChange, ReloadReport};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::app::{App, ProjectEffect};
use crate::documents::{DocKey, Document, document_title};
use crate::msg::{FindMsg, Msg, WatchMsg};

/// Quiet period after the last event before a watcher batch is delivered.
const DEBOUNCE: Duration = Duration::from_millis(180);

type NotifyResult = notify::Result<notify::Event>;

enum WatchInput {
    Path(String),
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
            for path in event.paths {
                let Some(relative) = relative_to_root(&watched_root, &path) else {
                    continue;
                };
                if event_sender.send(WatchInput::Path(relative)).is_err() {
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
                    let WatchInput::Path(path) = first else {
                        break;
                    };
                    let mut pending = BTreeSet::new();
                    pending.insert(path);
                    loop {
                        match receiver.recv_timeout(DEBOUNCE) {
                            Ok(WatchInput::Path(path)) => {
                                pending.insert(path);
                            }
                            Ok(WatchInput::Stop) | Err(RecvTimeoutError::Disconnected) => {
                                return;
                            }
                            Err(RecvTimeoutError::Timeout) => break,
                        }
                    }
                    if !pending.is_empty() {
                        sender.send(Msg::Watch(WatchMsg::Changed {
                            paths: pending.into_iter().collect(),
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

fn relative_to_root(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in relative.components() {
        let part = component.as_os_str().to_string_lossy();
        match part.as_ref() {
            "" | "." => {}
            ".git" | ".eostudio" => return None,
            other => parts.push(other.to_owned()),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Handles to one document's changed-on-disk notice bar.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)] // button handles are exercised by tests
pub(crate) struct NoticeBar {
    pub(crate) panel: Handle<Panel>,
    pub(crate) label: Handle<Label>,
    pub(crate) reload: Handle<Button<Msg>>,
    pub(crate) keep: Handle<Button<Msg>>,
}

/// App-side watcher state: the watcher thread, pending external paths held for dirty
/// documents, and the notice bars attached to those documents.
#[derive(Default)]
pub(crate) struct WatchState {
    watcher: Option<ProjectWatcher>,
    /// External changed paths held for each dirty open document until the user chooses.
    pub(crate) pending: HashMap<DocKey, Vec<String>>,
    /// Notice bars by document key; stale handles are rebuilt after a document refresh.
    pub(crate) notices: HashMap<DocKey, NoticeBar>,
    /// Number of watcher batches that changed the model (own saves do not count).
    pub(crate) reload_count: u64,
    /// Number of debounced watcher batches delivered to the app.
    pub(crate) batch_count: u64,
}

impl WatchState {
    /// Whether the background file watcher is running.
    #[cfg(test)]
    pub(crate) fn is_watching(&self) -> bool {
        self.watcher.is_some()
    }

    /// Starts watching `root` for the open project, replacing any previous watcher.
    pub(crate) fn attach(&mut self, ui: &mut Ui<Msg>, root: &Path) {
        self.detach();
        self.reload_count = 0;
        self.batch_count = 0;
        match ProjectWatcher::start(root, ui.sender()) {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(error) => {
                ui.sender().send(Msg::Watch(WatchMsg::Unavailable(error)));
            }
        }
    }

    /// Stops watching (when the project closes) and forgets pending notices.
    pub(crate) fn detach(&mut self) {
        self.watcher = None;
        self.pending.clear();
        self.notices.clear();
    }

    /// Drops pending state for a closed document.
    pub(crate) fn document_closed(&mut self, key: &DocKey) {
        self.pending.remove(key);
        self.notices.remove(key);
    }

    /// The studio saved the project, overwriting any pending external versions.
    pub(crate) fn on_project_saved(&mut self, ui: &mut Ui<Msg>) {
        for (_, bar) in self.notices.drain() {
            if let Some(panel) = ui.get(bar.panel) {
                panel.set_visible(false);
            }
        }
        self.pending.clear();
    }
}

/// Routes one watcher/notice message from the app loop.
pub(crate) fn handle_watch_message(app: &mut App, ui: &mut Ui<Msg>, message: WatchMsg) {
    match message {
        WatchMsg::Changed { paths } => handle_changed(app, ui, paths),
        WatchMsg::Unavailable(error) => {
            app.log_output(ui, format!("File watching unavailable: {error}"));
        }
        WatchMsg::Reload(key) => handle_choice(app, ui, &key, true),
        WatchMsg::KeepMine(key) => handle_choice(app, ui, &key, false),
    }
}

fn document_owns_path(key: &DocKey, path: &str) -> bool {
    match key {
        DocKey::Record { table, key } => path == format!("{table}/{key}.toml"),
        DocKey::Map(key) => path == format!("maps/{key}.toml"),
        DocKey::Quest(key) => {
            let prefix = format!("quests/{key}.");
            path.starts_with(&prefix) && (path.ends_with(".oqf") || path.ends_with(".eqf"))
        }
        DocKey::Text(file) => path == format!("client/{file}"),
        DocKey::Schema(table) => path == format!("schema/{table}.toml"),
        DocKey::Formulas => path == "formulas.toml",
        DocKey::Gfx(file) | DocKey::GfxSheet { file, .. } => {
            path.starts_with(&format!("gfx/{file}/"))
        }
        DocKey::Simulator
        | DocKey::GitDiff { .. }
        | DocKey::GitHistory { .. }
        | DocKey::LossReport => false,
    }
}

fn dirty_documents_for_path(app: &App, path: &str) -> Vec<DocKey> {
    let model_has_edits = app
        .open
        .as_ref()
        .is_some_and(|open| open.project.has_unsaved_path(path));
    app.documents
        .iter()
        .filter(|document| {
            (document.dirty || model_has_edits) && document_owns_path(&document.key, path)
        })
        .map(|document| document.key.clone())
        .collect()
}

fn handle_changed(app: &mut App, ui: &mut Ui<Msg>, paths: Vec<String>) {
    app.watch.batch_count += 1;
    let (root, paths) = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        let root = open.path.to_string_lossy().into_owned();
        // Ignore delayed events from our own saves by comparing disk content with the
        // content hash recorded at save time, never with the (possibly undone) model.
        let external: Vec<String> = paths
            .into_iter()
            .filter(|path| !open.project.matches_saved_content(&NativeFs, &root, path))
            .collect();
        if external.is_empty() {
            return;
        }
        (root, external)
    };
    let mut reload_paths = Vec::new();
    let mut held = Vec::new();
    for path in paths {
        let owners = dirty_documents_for_path(app, &path);
        if owners.is_empty() {
            reload_paths.push(path);
            continue;
        }
        for key in owners {
            held.push((key, path.clone()));
        }
    }
    for (key, path) in held {
        let entry = app.watch.pending.entry(key.clone()).or_default();
        if !entry.contains(&path) {
            entry.push(path);
        }
        show_notice(app, ui, &key);
    }
    if reload_paths.is_empty() {
        return;
    }
    let Some(report) = app.edit_project(|project, refs| {
        let report = project.reload_changed(&NativeFs, &root, &reload_paths);
        if report.has_model_changes() {
            *refs = RefIndex::build(project);
        }
        report
    }) else {
        return;
    };
    apply_report(app, ui, report, &root);
}

fn handle_choice(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, reload: bool) {
    let paths = app.watch.pending.remove(key).unwrap_or_default();
    if !reload {
        hide_notice(app, ui, key);
        return;
    }
    hide_notice(app, ui, key);
    if let Some(index) = app
        .documents
        .iter()
        .position(|document| &document.key == key)
    {
        reset_document_for_reload(ui, &mut app.documents[index]);
    }
    if paths.is_empty() {
        // Nothing external is pending any more; just refresh the clean document.
        let effects: Vec<ProjectEffect> = Vec::new();
        app.apply_project_effects(ui, &effects);
        sync_notices(app, ui);
        return;
    }
    let Some(root) = app
        .open
        .as_ref()
        .map(|open| open.path.to_string_lossy().into_owned())
    else {
        return;
    };
    let Some(report) = app.edit_project(|project, refs| {
        let report = project.reload_changed_forced(&NativeFs, &root, &paths);
        if report.has_model_changes() {
            *refs = RefIndex::build(project);
        }
        report
    }) else {
        return;
    };
    apply_report(app, ui, report, &root);
}

/// Discards unsaved studio edits on one document so the external version can replace it.
fn reset_document_for_reload(ui: &mut Ui<Msg>, document: &mut Document) {
    if let Some(quest) = document.quest.as_mut() {
        quest.undo.clear();
        quest.redo.clear();
        quest.current = quest.saved.clone();
        ui[quest.memo].set_text(quest.saved.clone());
    }
    document.undo = UndoStack::new();
    document.save_point = document.undo.save_point();
    document.save_cursor = 0;
    document.dirty = false;
    let panel = document.panel;
    ui.set_panel_dirty(panel, false);
}

fn apply_report(app: &mut App, ui: &mut Ui<Msg>, report: ReloadReport, _root: &str) {
    for note in &report.notes {
        app.log_output(ui, note.clone());
    }
    for error in &report.errors {
        app.log_output(ui, format!("Reload failed: {error}"));
    }
    if let Some(error) = report.errors.first() {
        crate::shell::status::set_message(
            ui,
            app.status,
            format!("Reload failed: {}: {}", error.path, error.message),
        );
    }
    if !report.has_model_changes() {
        return;
    }
    app.watch.reload_count += 1;
    if !report.changes.is_empty() {
        let message = format!(
            "Reloaded {} external change(s) from disk",
            report.changes.len()
        );
        app.log_output(ui, message.clone());
        // `log_output` does not touch status; show the summary in the status bar too.
        crate::shell::status::set_message(ui, app.status, message);
    }
    if report.lock_repaired {
        crate::shell::status::set_message(ui, app.status, "Repaired conflicted ids.lock.toml");
        app.notify_lock_repaired(ui);
    }

    let mut effects = Vec::new();
    let mut deleted_client = Vec::new();
    let mut schema_tables = Vec::new();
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
            _ => {}
        }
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
    sync_notices(app, ui);
}

fn show_notice(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(panel) = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .map(|document| document.panel)
    else {
        app.watch.pending.remove(key);
        return;
    };
    let text = {
        let project = app.open.as_ref().map(|open| open.project.as_ref());
        let title = document_title(project, key);
        format!("{title} changed on disk while you have unsaved edits.")
    };
    if let Some(bar) = app.watch.notices.get(key).copied()
        && ui.get(bar.panel).is_some()
    {
        if let Some(label) = ui.get(bar.label) {
            label.set_caption(&text);
        }
        if let Some(panel) = ui.get(bar.panel) {
            panel.set_visible(true);
        }
        return;
    }
    let bar_panel = ui.add(
        panel,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Top)
            .bounds(0, 0, 0, 30),
    );
    let label = ui.add(bar_panel, Label::new(&text).bounds(8, 8, 460, 15));
    let keep = ui.add(
        bar_panel,
        Button::new("Keep mine")
            .align(Align::Right)
            .bounds(0, 0, 88, 30)
            .on_click(Msg::Watch(WatchMsg::KeepMine(key.clone()))),
    );
    let reload = ui.add(
        bar_panel,
        Button::new("Reload")
            .align(Align::Right)
            .bounds(0, 0, 64, 30)
            .on_click(Msg::Watch(WatchMsg::Reload(key.clone()))),
    );
    let bar = NoticeBar {
        panel: bar_panel,
        label,
        reload,
        keep,
    };
    app.watch.notices.insert(key.clone(), bar);
}

fn hide_notice(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    if let Some(bar) = app.watch.notices.get(key).copied()
        && let Some(panel) = ui.get(bar.panel)
    {
        panel.set_visible(false);
    }
}

/// Re-creates notice bars on current document panels after a document rebuild.
fn sync_notices(app: &mut App, ui: &mut Ui<Msg>) {
    let keys: Vec<DocKey> = app.watch.pending.keys().cloned().collect();
    for key in keys {
        if app.documents.iter().any(|document| document.key == key) {
            show_notice(app, ui, &key);
        } else {
            app.watch.pending.remove(&key);
        }
    }
}
