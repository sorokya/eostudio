//! Browser-like Back/Forward history for followed warps (M7 D32, DESIGN §6.5).
//!
//! Each entry remembers the map view toggles and active layer that were in
//! effect when that map was visited, so warp navigation carries them into the
//! destination map and Back/Forward restore the view of each history entry.

use bevel::Ui;
use eostudio_core::keys::Key;

use crate::app::App;
use crate::documents::DocKey;
use crate::map_doc::{self, MapViewState};
use crate::map_edit::layers::LayerId;
use crate::msg::Msg;

/// One visited map location and the editor view the user had there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub map: Key,
    /// Tile to centre on when revisiting, if one was recorded.
    pub tile: Option<(i32, i32)>,
    /// Layer visibility and view toggles for this entry.
    pub view: MapViewState,
    /// Active layer when the entry was visited, if known.
    pub active_layer: Option<LayerId>,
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
        if self.entries.get(self.index) == Some(&entry) {
            self.entries.truncate(self.index + 1);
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

    /// Refreshes the current entry with the map's latest view and active layer
    /// before moving away from it (so Forward/Back returns to what the user
    /// last saw there).
    fn remember_current(&mut self, map: &Key, view: MapViewState, active_layer: Option<LayerId>) {
        if let Some(entry) = self.entries.get_mut(self.index)
            && &entry.map == map
        {
            entry.view = view;
            entry.active_layer = active_layer;
        }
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
    let from_tile = app
        .documents
        .iter()
        .find(|document| document.key == DocKey::Map(from_key.clone()))
        .and_then(|document| document.map.as_ref())
        .map(|map| map.center);
    let (view, active_layer) = match from_view {
        Some((view, layer)) => (view, Some(layer)),
        None => (app.settings.map_view.clone(), None),
    };
    app.nav_history.push(HistoryEntry {
        map: from_key.clone(),
        tile: from_tile,
        view: view.clone(),
        active_layer: active_layer.clone(),
    });
    app.nav_history.push(HistoryEntry {
        map: to_key.clone(),
        tile: Some(tile),
        view: view.clone(),
        active_layer: active_layer.clone(),
    });
    app.open_map_at_with_view(ui, to_key, Some(tile), Some(&view), active_layer.as_ref());
    app.refresh_commands(ui);
}

/// Saves the active map document's current view into its history entry.
fn remember_active(app: &mut App, ui: &Ui<Msg>) {
    let Some(DocKey::Map(key)) = app.active_document_key(ui) else {
        return;
    };
    if let Some((view, layer)) = open_map_view(app, &key) {
        app.nav_history.remember_current(&key, view, Some(layer));
    }
}

/// Navigates Back in the warp history. Returns whether it moved.
pub fn navigate_back(app: &mut App, ui: &mut Ui<Msg>) -> bool {
    remember_active(app, ui);
    let Some(entry) = app.nav_history.back() else {
        crate::shell::status::set_message(ui, app.status, "No map history back");
        return false;
    };
    app.open_map_at_with_view(
        ui,
        &entry.map,
        entry.tile,
        Some(&entry.view),
        entry.active_layer.as_ref(),
    );
    app.refresh_commands(ui);
    true
}

/// Navigates Forward in the warp history. Returns whether it moved.
pub fn navigate_forward(app: &mut App, ui: &mut Ui<Msg>) -> bool {
    remember_active(app, ui);
    let Some(entry) = app.nav_history.forward() else {
        crate::shell::status::set_message(ui, app.status, "No map history forward");
        return false;
    };
    app.open_map_at_with_view(
        ui,
        &entry.map,
        entry.tile,
        Some(&entry.view),
        entry.active_layer.as_ref(),
    );
    app.refresh_commands(ui);
    true
}
