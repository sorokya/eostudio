//! Shared Back/Forward navigation history for documents, records, quests and
//! maps (M7 D32, DESIGN §6.5, W6 S5).
//!
//! Each entry remembers a document and its location: the map view/tile/active
//! layer, a record field or grid cell, or a quest/text caret. Following a
//! reference link, opening a document or following a warp pushes an entry;
//! Back/Forward walk the same stack.

use bevel::Ui;
use eostudio_core::edit::FieldPath;
use eostudio_core::keys::Key;

use crate::app::App;
use crate::documents::DocKey;
use crate::map_doc::{self, MapViewState};
use crate::map_edit::layers::LayerId;
use crate::msg::Msg;
use crate::shell::status;

/// One navigable location visited in the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// The document or record location.
    pub key: DocKey,
    /// Map tile to centre on when revisiting, if one was recorded.
    pub tile: Option<(i32, i32)>,
    /// Layer visibility and view toggles for a map entry.
    pub view: MapViewState,
    /// Active layer when the entry was visited, if known.
    pub active_layer: Option<LayerId>,
    /// Focused record field, if any.
    pub field: Option<FieldPath>,
    /// Selected grid cell for a focused record grid.
    pub cell: Option<(usize, usize)>,
    /// Caret position in a quest or text memo.
    pub caret: Option<usize>,
}

impl HistoryEntry {
    pub fn for_doc(key: DocKey) -> Self {
        Self {
            key,
            tile: None,
            view: MapViewState::default(),
            active_layer: None,
            field: None,
            cell: None,
            caret: None,
        }
    }

    fn same_target(&self, other: &Self) -> bool {
        self.key == other.key
            && self.tile == other.tile
            && self.active_layer == other.active_layer
            && self.field == other.field
            && self.cell == other.cell
            && self.caret == other.caret
    }
}

/// A linear history with a cursor, like a browser tab's history.
#[derive(Debug, Clone, Default)]
pub struct NavigationHistory {
    entries: Vec<HistoryEntry>,
    index: usize,
}

impl NavigationHistory {
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(dead_code)]
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    #[allow(dead_code)]
    pub fn index(&self) -> usize {
        self.index
    }

    #[allow(dead_code)]
    pub fn current(&self) -> Option<&HistoryEntry> {
        self.entries.get(self.index)
    }

    pub fn can_back(&self) -> bool {
        !self.entries.is_empty() && self.index > 0
    }

    pub fn can_forward(&self) -> bool {
        self.index + 1 < self.entries.len()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index = 0;
    }

    /// Pushes a new entry, dropping the forward branch.
    pub fn push(&mut self, entry: HistoryEntry) {
        if self.entries.is_empty() {
            self.entries.push(entry);
            self.index = 0;
            return;
        }
        if self
            .entries
            .get(self.index)
            .is_some_and(|current| current.same_target(&entry))
            && self
                .entries
                .get(self.index)
                .is_some_and(|current| current.key == entry.key)
        {
            self.entries.truncate(self.index + 1);
            self.entries[self.index] = entry;
            return;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push(entry);
        self.index = self.entries.len().saturating_sub(1);
    }

    pub fn back(&mut self) -> Option<HistoryEntry> {
        if !self.can_back() {
            return None;
        }
        self.index -= 1;
        self.entries.get(self.index).cloned()
    }

    pub fn forward(&mut self) -> Option<HistoryEntry> {
        if !self.can_forward() {
            return None;
        }
        self.index += 1;
        self.entries.get(self.index).cloned()
    }

    /// Updates the current entry in place when it is the same document, or
    /// pushes it as a new location when the active document changed.
    fn remember(&mut self, live: HistoryEntry) {
        if self.entries.is_empty() {
            self.entries.push(live);
            self.index = 0;
            return;
        }
        if let Some(current) = self.entries.get_mut(self.index)
            && current.key == live.key
        {
            *current = live;
            return;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push(live);
        self.index = self.entries.len().saturating_sub(1);
    }
}

/// Captures the active document's live location for history.
fn capture_live(app: &App, ui: &Ui<Msg>) -> Option<HistoryEntry> {
    let key = app.active_document_key(ui)?;
    let document = app
        .documents
        .iter()
        .find(|document| document.open && document.key == key)?;
    let mut entry = HistoryEntry::for_doc(key.clone());
    if let Some(map) = document.map.as_ref() {
        entry.tile = Some(map.center);
        entry.view = map_doc::view_state(map);
        entry.active_layer = Some(map.edit.active_layer.clone());
    }
    if let Some(editor) = document.editor.as_ref() {
        let (field, cell) = crate::editor::record::focused_location(ui, editor);
        entry.field = field;
        entry.cell = cell;
    }
    if let Some(quest) = document.quest.as_ref()
        && ui.focused() == Some(quest.memo.id())
    {
        entry.caret = Some(ui[quest.memo].caret());
    }
    if let Some(text) = document.text.as_ref()
        && ui.focused() == Some(text.id())
    {
        entry.caret = Some(ui[*text].caret());
    }
    if let Some(help) = document.help.as_ref()
        && ui.focused() == Some(help.memo.id())
    {
        entry.caret = Some(ui[help.memo].caret());
    }
    Some(entry)
}

/// Remembers the active document's current location before moving away.
fn remember_live_location(app: &mut App, ui: &Ui<Msg>) {
    if let Some(live) = capture_live(app, ui) {
        app.nav_history.remember(live);
    }
}

/// Records a navigation to `target` before opening it (unless already
/// navigating history). `extra` carries target map view/tile/layer details.
pub(crate) fn record_navigation(
    app: &mut App,
    ui: &Ui<Msg>,
    target: DocKey,
    extra: Option<HistoryEntry>,
) {
    if app.navigating_history {
        return;
    }
    let live = capture_live(app, ui);
    if let Some(live) = live {
        app.nav_history.remember(live);
    }
    let entry = extra.unwrap_or_else(|| HistoryEntry::for_doc(target));
    let same_current = app
        .nav_history
        .current()
        .is_some_and(|current| current.same_target(&entry));
    if !same_current {
        app.nav_history.push(entry);
    }
}

/// The view toggles and active layer currently shown for `key`, if its map
/// document is open.
fn open_map_view(app: &App, key: &Key) -> Option<(MapViewState, LayerId)> {
    let doc_key = DocKey::Map(key.clone());
    app.documents
        .iter()
        .find(|document| document.key == doc_key)
        .and_then(|document| document.map.as_ref())
        .map(|map| (map_doc::view_state(map), map.edit.active_layer.clone()))
}

/// Records a followed warp from `from_key` to `(to_key, tile)`, carrying the
/// current view toggles and active layer into the destination map.
pub fn follow_warp(
    app: &mut App,
    ui: &mut Ui<Msg>,
    from_key: &Key,
    to_key: &Key,
    tile: (i32, i32),
) {
    let from_view = open_map_view(app, from_key);
    let (view, active_layer) = match from_view {
        Some((view, layer)) => (view, Some(layer)),
        None => (app.settings.map_view.clone(), None),
    };
    app.open_map_at_with_view(ui, to_key, Some(tile), Some(&view), active_layer.as_ref());
    app.refresh_commands(ui);
}

/// Restores one history entry and its remembered field/caret/map location.
fn restore_entry(app: &mut App, ui: &mut Ui<Msg>, entry: &HistoryEntry) {
    let previous = app.navigating_history;
    app.navigating_history = true;
    match &entry.key {
        DocKey::Map(key) => {
            let exists = app
                .open
                .as_ref()
                .is_some_and(|open| open.project.map_documents.contains_key(key));
            if exists {
                app.open_map_at_with_view(
                    ui,
                    key,
                    entry.tile,
                    Some(&entry.view),
                    entry.active_layer.as_ref(),
                );
            }
        }
        key => {
            app.open_document(key.clone(), ui);
        }
    }
    app.navigating_history = previous;
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(index) = app
        .documents
        .iter()
        .position(|document| document.open && document.key == entry.key)
    else {
        return;
    };
    let panel = app.documents[index].panel;
    ui.activate_panel(panel);
    ui.relayout(app.form);
    if let Some(editor) = app.documents[index].editor.as_mut() {
        crate::editor::record::restore_location(
            ui,
            editor,
            &project,
            entry.field.as_ref(),
            entry.cell,
        );
    } else if let Some(quest) = app.documents[index].quest.as_ref() {
        if let Some(caret) = entry.caret {
            ui[quest.memo].set_caret(caret);
        }
        if ui.focused() != Some(quest.memo.id()) {
            ui.focus(quest.memo);
        }
    } else if let Some(text) = app.documents[index].text {
        if let Some(caret) = entry.caret {
            ui[text].set_caret(caret);
        }
        if ui.focused() != Some(text.id()) {
            ui.focus(text);
        }
    } else if let Some(help) = app.documents[index].help.as_ref() {
        if let Some(caret) = entry.caret {
            ui[help.memo].set_caret(caret);
        }
        if ui.focused() != Some(help.memo.id()) {
            ui.focus(help.memo);
        }
    }
    app.refresh_commands(ui);
}

/// Navigates Back in the shared history. Returns whether it moved.
pub fn navigate_back(app: &mut App, ui: &mut Ui<Msg>) -> bool {
    remember_live_location(app, ui);
    let Some(entry) = app.nav_history.back() else {
        status::set_message(ui, app.status, "No history back");
        return false;
    };
    restore_entry(app, ui, &entry);
    app.refresh_commands(ui);
    true
}

/// Navigates Forward in the shared history. Returns whether it moved.
pub fn navigate_forward(app: &mut App, ui: &mut Ui<Msg>) -> bool {
    remember_live_location(app, ui);
    let Some(entry) = app.nav_history.forward() else {
        status::set_message(ui, app.status, "No history forward");
        return false;
    };
    restore_entry(app, ui, &entry);
    app.refresh_commands(ui);
    true
}
