//! The standalone Combat Simulator document (M4.6 C1).
//!
//! Docked like the Formulas document, it hosts the shared simulator panel in
//! a responsive layout: an attacker column (class, level, stats, equipment),
//! a defender/mode/rounds column and the results grid and histogram below.
//! Its selections live in `App::sim_session` (`SimState`) so they persist for
//! the session and are prefilled from the project tree's "Simulate combat…".

use bevel::{Align, Anchors, Bevel, Canvas, DockHost, DockPanel, Handle, Panel, ScrollBox, Ui};
use eostudio_core::combat::{ClassInfo, ItemStats, NpcStats};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{Msg, SimMsg};
use crate::sim_panel::{
    self, SimMode, SimPanel, SimState, mid_level_npc, refresh_sim_panel, run_sim_panel,
    slot_for_item_type,
};

/// Widgets and layout size for one open Combat Simulator document.
#[derive(Debug)]
pub struct SimDoc {
    pub root: Handle<Panel>,
    pub scroll: Handle<ScrollBox>,
    pub sim: SimPanel,
    pub width: i32,
    pub height: i32,
}

/// Builds the Combat Simulator document and docks it in the centre area.
pub fn build_sim_document(
    ui: &mut Ui<Msg>,
    dock: Handle<DockHost<Msg>>,
    doc_key: &DocKey,
    project: &Project,
    state: SimState,
) -> (Handle<DockPanel>, SimDoc) {
    let title = "Combat Simulator";
    let panel_id = doc_key.panel_id();
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(dock, DockPanel::new(title).id(panel_id), content);
    let scroll = ui.add(
        root,
        ScrollBox::new().align(Align::Client).bounds(0, 0, 780, 560),
    );
    let mut sim = sim_panel::build_sim_document_panel(ui, scroll, doc_key.clone(), state);
    let initial_w = 776;
    let initial_h = 556;
    sim_panel::layout_sim_document(ui, &mut sim, initial_w, initial_h);
    refresh_sim_panel(ui, &mut sim, project);
    run_sim_panel(ui, &mut sim, project);
    let owner = doc_key.clone();
    ui.add(
        root,
        Canvas::new()
            .visible(false)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .bounds(0, 0, 1, 1)
            .on_resize(move |_size| {
                Msg::Sim(SimMsg::Resize {
                    owner: owner.clone(),
                })
            }),
    );
    let document = SimDoc {
        root,
        scroll,
        sim,
        width: initial_w,
        height: initial_h,
    };
    (panel, document)
}

/// Re-lays out the simulator document for the mounted scroll box's client size.
pub fn resize_sim_document(ui: &mut Ui<Msg>, document: &mut SimDoc) {
    let rect = ui
        .widget_rect(document.scroll)
        .or_else(|| ui.widget_rect(document.root));
    let (width, height) = rect
        .map(|rect| ((rect.width - 4).max(300), (rect.height - 4).max(200)))
        .unwrap_or((document.width, document.height));
    if width == document.width && height == document.height {
        return;
    }
    document.width = width;
    document.height = height;
    sim_panel::layout_sim_document(ui, &mut document.sim, width, height);
}

impl App {
    /// Opens or focuses the Combat Simulator prefilled from an NPC (as the
    /// defender) or an equipment item (equipped in its attacker slot).
    pub(crate) fn simulate_record(&mut self, ui: &mut Ui<Msg>, table: &str, key: &Key) {
        let Some(project) = self.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let mut state = self.sim_session.clone();
        let defaults = SimState::defaults_for_project(&project);
        if state
            .attacker_class
            .as_ref()
            .and_then(|class| ClassInfo::from_project(&project, class))
            .is_none()
        {
            state.attacker_class = defaults.attacker_class;
            state.base_stats = defaults.base_stats;
            if state.equipment.values().all(Option::is_none) {
                state.equipment = defaults.equipment;
            }
        }
        match table {
            "npcs" => {
                if !project
                    .tables
                    .get("npcs")
                    .is_some_and(|records| records.contains_key(key))
                {
                    return;
                }
                state.defender = Some(key.clone());
                state.mode = SimMode::PlayerMeleeNpc;
            }
            "items" => {
                let Some(record) = project
                    .tables
                    .get("items")
                    .and_then(|records| records.get(key))
                else {
                    return;
                };
                let stats = ItemStats::from_record(&project, Some(key.clone()), record);
                if let Some(slot) = slot_for_item_type(stats.item_type) {
                    state.equipment.insert(slot, Some(key.clone()));
                }
                state.mode = SimMode::PlayerMeleeNpc;
                if state
                    .defender
                    .as_ref()
                    .and_then(|npc| NpcStats::from_project(&project, npc))
                    .is_none()
                {
                    state.defender = mid_level_npc(&project);
                }
            }
            _ => return,
        }
        self.sim_session = state.clone();
        let already_open = self
            .documents
            .iter()
            .any(|document| document.key == DocKey::Simulator);
        self.open_document(DocKey::Simulator, ui);
        if already_open {
            let Some(document) = self
                .documents
                .iter_mut()
                .find(|document| document.key == DocKey::Simulator)
                .and_then(|document| document.sim_doc.as_mut())
            else {
                return;
            };
            document.sim.apply_state(&state);
            refresh_sim_panel(ui, &mut document.sim, &project);
            run_sim_panel(ui, &mut document.sim, &project);
            let state = document.sim.to_state();
            self.sim_session = state;
        }
    }
}
