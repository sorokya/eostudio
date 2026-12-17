//! Browser-like Back/Forward history for followed warps (M7 D32, DESIGN §6.5).

use bevel::Ui;
use eostudio_core::keys::Key;

use crate::app::App;
use crate::msg::Msg;

/// One visited map location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub map: Key,
    /// Tile to centre on when revisiting, if one was recorded.
    pub tile: Option<(i32, i32)>,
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
}

/// Records a followed warp from `from_key` to `(to_key, tile)` and opens or
/// reuses the destination map tab centred on the destination tile.
pub fn follow_warp(
    app: &mut App,
    ui: &mut Ui<Msg>,
    from_key: &Key,
    to_key: &Key,
    tile: (i32, i32),
) {
    let from_tile = app
        .documents
        .iter()
        .find(|document| document.key == crate::documents::DocKey::Map(from_key.clone()))
        .and_then(|document| document.map.as_ref())
        .map(|map| map.center);
    app.nav_history.push(HistoryEntry {
        map: from_key.clone(),
        tile: from_tile,
    });
    app.nav_history.push(HistoryEntry {
        map: to_key.clone(),
        tile: Some(tile),
    });
    app.open_map_at(ui, to_key, Some(tile));
    app.refresh_commands(ui);
}

/// Navigates Back in the warp history. Returns whether it moved.
pub fn navigate_back(app: &mut App, ui: &mut Ui<Msg>) -> bool {
    let Some(entry) = app.nav_history.back() else {
        crate::shell::status::set_message(ui, app.status, "No map history back");
        return false;
    };
    app.open_map_at(ui, &entry.map, entry.tile);
    app.refresh_commands(ui);
    true
}

/// Navigates Forward in the warp history. Returns whether it moved.
pub fn navigate_forward(app: &mut App, ui: &mut Ui<Msg>) -> bool {
    let Some(entry) = app.nav_history.forward() else {
        crate::shell::status::set_message(ui, app.status, "No map history forward");
        return false;
    };
    app.open_map_at(ui, &entry.map, entry.tile);
    app.refresh_commands(ui);
    true
}
