//! Command palette (Ctrl+P / Cmd+P): a VS Code-style quick-pick over the shared
//! command registry, opened with a filter edit and a fuzzy-ranked command list
//! showing each command's shortcut. Ctrl+, remains the separate Go to picker.

use std::time::Instant;

use bevel::{Point, Ui};

use crate::app::App;
use crate::documents::document_titles;
use crate::msg::{Msg, PaletteMsg};
use crate::shell::commands;

pub const PICK_WIDTH: i32 = 560;
pub use crate::shell::commands::{PaletteState, build_pick_list};

impl App {
    /// Opens the command palette over the current project state.
    pub(crate) fn open_palette(&mut self, ui: &mut Ui<Msg>) {
        let start = Instant::now();
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let keys: Vec<crate::documents::DocKey> = self
            .documents
            .iter()
            .filter(|document| document.open)
            .map(|document| document.key.clone())
            .collect();
        let titles = document_titles(project, &keys);
        let documents: Vec<(crate::documents::DocKey, String)> =
            keys.into_iter().zip(titles).collect();
        self.palette_state.specs =
            commands::palette_specs(project, &documents, &self.settings.recent_projects);
        self.palette_state.filter.clear();
        self.palette_state.shown = (0..self.palette_state.specs.len()).collect();
        commands::refresh_pick(ui, &mut self.palette_state);
        let (x, y) = match (ui.widget_rect(self.dock), ui.form_client_origin(self.form)) {
            (Some(dock), Some(origin)) => {
                let dock_x = dock.x - origin.x;
                let dock_y = dock.y - origin.y;
                (
                    (dock_x + (dock.width - PICK_WIDTH) / 2).max(8),
                    (dock_y + 36).max(8),
                )
            }
            _ => (80, 60),
        };
        let pick = self.palette_state.pick;
        ui.open_pick_list_at(pick, Point::new(x, y));
        self.palette_state.open = true;
        self.palette_state.last_filter_us = start.elapsed().as_micros();
    }

    pub(crate) fn handle_palette_message(&mut self, ui: &mut Ui<Msg>, message: PaletteMsg) {
        match message {
            PaletteMsg::Filter(text) => {
                let start = Instant::now();
                let shown = commands::filter_specs(&self.palette_state.specs, &text);
                self.palette_state.filter = text;
                self.palette_state.shown = shown;
                commands::refresh_pick(ui, &mut self.palette_state);
                self.palette_state.last_filter_us = start.elapsed().as_micros();
            }
            PaletteMsg::Pick(index) => {
                self.palette_state.open = false;
                let Some(&entry_index) = self.palette_state.shown.get(index) else {
                    return;
                };
                let Some(entry) = self.palette_state.specs.get(entry_index) else {
                    return;
                };
                let message = entry.action.message();
                self.handle_message(message, ui);
            }
            PaletteMsg::Cancel => {
                self.palette_state.open = false;
            }
        }
    }
}
