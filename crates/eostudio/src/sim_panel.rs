//! Shared combat simulator panel (M4.5 F6/F6b).
//!
//! One widget group used by the Formulas document and by the NPC and item
//! editors. It hosts the four simulator modes (player melee vs NPC, NPC melee
//! vs player, attack spell vs NPC and heal on a player), attacker class/level/
//! stats/equipment, the NPC picker, rounds/seed/party controls, the results
//! table and the damage histogram. See [`auto_base_stats`] for the documented
//! "Auto stats" rule (also in `docs/combat.md` §1.7).

use std::collections::BTreeMap;

use bevel::{
    Button, Canvas, CheckBox, Color, ColorRole, ComboBox, ComboStyle, Container, Grid, GridColumn,
    GroupBox, Handle, Label, Point, Rect, SpinEdit, Ui,
};
use eostudio_core::combat::{
    self, Character, CharacterInput, ClassInfo, EquipSlot, HealResult, ItemStats, NpcStats,
    SimOptions, SimResult, SpellStats, Stats,
};
use eostudio_core::formulas::DEFAULT_MAX_LEVEL;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{FormulaPick, Msg, SimMsg};

/// Fixed inner width of the simulator controls (the group may be wider).
pub const SIM_INNER_WIDTH: i32 = 552;
/// Height of the simulator group, including the comparison line.
pub const SIM_PANEL_HEIGHT: i32 = 324;
/// A comfortable outer width for the simulator group box.
pub const SIM_GROUP_WIDTH: i32 = 568;

const HIST_W: i32 = 266;
const HIST_H: i32 = 100;
const RESULT_W: i32 = 262;
const RESULT_H: i32 = 100;
const SLOT_GAP: i32 = 4;

/// The four simulator modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimMode {
    PlayerMeleeNpc,
    NpcMeleePlayer,
    SpellNpc,
    Heal,
}

impl SimMode {
    pub const ALL: [Self; 4] = [
        Self::PlayerMeleeNpc,
        Self::NpcMeleePlayer,
        Self::SpellNpc,
        Self::Heal,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::PlayerMeleeNpc => "Player melee -> NPC",
            Self::NpcMeleePlayer => "NPC melee -> Player",
            Self::SpellNpc => "Spell -> NPC",
            Self::Heal => "Heal (spell -> player)",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0)
    }

    pub fn from_index(row: usize) -> Self {
        Self::ALL.get(row).copied().unwrap_or(Self::PlayerMeleeNpc)
    }
}

/// The remembered attacker/NPC/spell selection shared across editors for the
/// session. The App seeds it on project open and updates it on simulator edits.
#[derive(Debug, Clone)]
pub struct SimState {
    pub attacker_class: Option<Key>,
    pub equipment: BTreeMap<EquipSlot, Option<Key>>,
    pub defender: Option<Key>,
    pub spell: Option<Key>,
    pub mode: SimMode,
    pub level: i32,
    pub auto_stats: bool,
    pub base_stats: Stats,
    pub rounds: u32,
    pub seed: u32,
    pub party_members: u32,
}

impl Default for SimState {
    fn default() -> Self {
        Self {
            attacker_class: None,
            equipment: BTreeMap::new(),
            defender: None,
            spell: None,
            mode: SimMode::PlayerMeleeNpc,
            level: 10,
            auto_stats: true,
            base_stats: Stats::default(),
            rounds: 1000,
            seed: 12_345,
            party_members: 1,
        }
    }
}

impl SimState {
    /// Defaults from the project: first class, first weapon, first armour, level 10
    /// and auto stats on. The NPC is left unset so the item editor can pick the
    /// last-used or mid-level NPC.
    pub fn defaults_for_project(project: &Project) -> Self {
        let attacker_class = first_record_key(project, "classes", |_, _| true);
        let weapon = first_record_key(project, "items", |_, record| {
            ItemStats::from_record(project, None, record).item_type == 10
        });
        let armor = first_record_key(project, "items", |_, record| {
            ItemStats::from_record(project, None, record).item_type == 12
        });
        let mut equipment = BTreeMap::new();
        equipment.insert(EquipSlot::Weapon, weapon);
        equipment.insert(EquipSlot::Armor, armor);
        let level = project.formulas.clamp_level(10);
        let base_stats = if let Some(key) = &attacker_class {
            ClassInfo::from_project(project, key)
                .map(|class| auto_base_stats(level, &class))
                .unwrap_or_default()
        } else {
            auto_base_stats(level, &ClassInfo::default())
        };
        Self {
            attacker_class,
            equipment,
            defender: None,
            spell: None,
            mode: SimMode::PlayerMeleeNpc,
            level,
            auto_stats: true,
            base_stats,
            rounds: 1000,
            seed: 12_345,
            party_members: 1,
        }
    }

    /// Defaults for the standalone Formulas document: like project defaults but
    /// with the first fightable NPC chosen as the defender (preserving the F6
    /// document's worked-example default).
    pub fn formula_defaults(project: &Project) -> Self {
        let mut state = Self::defaults_for_project(project);
        state.defender = first_record_key(project, "npcs", |project, record| {
            project.npc_is_fightable(record)
        });
        state
    }
}

/// Extra options when building an item editor's panel.
#[derive(Debug, Clone, Default)]
pub struct SimPanelOptions {
    /// The item this panel compares with/without, in its slot.
    pub comparison_item: Option<(EquipSlot, Key)>,
}

/// The with/without item comparison stored on the item editor's panel.
#[derive(Debug, Clone)]
pub struct ComparisonResult {
    pub with: SimResult,
    pub without: SimResult,
}

/// Widgets and state of one simulator panel.
#[derive(Debug, Clone)]
pub struct SimPanel {
    #[allow(dead_code)]
    pub owner: DocKey,
    pub group: Handle<GroupBox>,
    pub attacker_label: Handle<Label>,
    pub defender_label: Handle<Label>,
    pub mode_label: Handle<Label>,
    pub results_label: Handle<Label>,
    pub class_button: Handle<Button<Msg>>,
    pub defender_button: Handle<Button<Msg>>,
    pub mode_combo: Handle<ComboBox<Msg>>,
    pub spell_button: Handle<Button<Msg>>,
    pub slot_buttons: Vec<(EquipSlot, Handle<Button<Msg>>)>,
    /// Compatibility alias for the weapon slot button (same handle).
    pub weapon_button: Handle<Button<Msg>>,
    /// Compatibility alias for the armour slot button (same handle).
    pub armor_button: Handle<Button<Msg>>,
    pub level_label: Handle<Label>,
    pub level_spin: Handle<SpinEdit<Msg>>,
    pub auto_stats_check: Handle<CheckBox<Msg>>,
    pub party_label: Handle<Label>,
    pub party_spin: Handle<SpinEdit<Msg>>,
    pub rounds_label: Handle<Label>,
    pub rounds_spin: Handle<SpinEdit<Msg>>,
    pub seed_label: Handle<Label>,
    pub seed_spin: Handle<SpinEdit<Msg>>,
    pub stat_labels: Vec<Handle<Label>>,
    pub base_stat_spins: Vec<Handle<SpinEdit<Msg>>>,
    #[allow(dead_code)]
    pub run_button: Handle<Button<Msg>>,
    pub result_grid: Handle<Grid<Msg>>,
    pub histogram_canvas: Handle<Canvas<Msg>>,
    pub histogram_w: i32,
    pub histogram_h: i32,
    /// Last size passed to `layout_sim_document`, so switching modes can
    /// reflow the results area without waiting for a resize.
    pub layout_width: i32,
    pub layout_height: i32,
    pub sim_error_label: Handle<Label>,
    pub comparison_label: Handle<Label>,
    pub attacker_class: Option<Key>,
    pub equipment: BTreeMap<EquipSlot, Option<Key>>,
    pub defender: Option<Key>,
    pub spell: Option<Key>,
    pub mode: SimMode,
    pub level: i32,
    pub auto_stats: bool,
    pub base_stats: Stats,
    pub rounds: u32,
    pub seed: u32,
    pub party_members: u32,
    pub comparison_item: Option<(EquipSlot, Key)>,
    pub last_result: Option<SimResult>,
    pub last_heal: Option<HealResult>,
    pub last_sim_error: Option<String>,
    pub comparison: Option<ComparisonResult>,
}

impl SimPanel {
    pub fn button_for_pick(&self, pick: FormulaPick) -> Handle<Button<Msg>> {
        match pick {
            FormulaPick::Class => self.class_button,
            FormulaPick::Defender => self.defender_button,
            FormulaPick::Spell => self.spell_button,
            FormulaPick::Weapon => self.weapon_button,
            FormulaPick::Armor => self.armor_button,
            FormulaPick::Slot(slot) => self
                .slot_buttons
                .iter()
                .find(|(candidate, _)| *candidate == slot)
                .map(|(_, button)| *button)
                .unwrap_or(self.weapon_button),
        }
    }

    pub fn current_for_pick(&self, pick: FormulaPick) -> Option<Key> {
        match pick {
            FormulaPick::Class => self.attacker_class.clone(),
            FormulaPick::Defender => self.defender.clone(),
            FormulaPick::Spell => self.spell.clone(),
            FormulaPick::Weapon => self.equipment.get(&EquipSlot::Weapon).cloned().flatten(),
            FormulaPick::Armor => self.equipment.get(&EquipSlot::Armor).cloned().flatten(),
            FormulaPick::Slot(slot) => self.equipment.get(&slot).cloned().flatten(),
        }
    }

    pub fn to_state(&self) -> SimState {
        SimState {
            attacker_class: self.attacker_class.clone(),
            equipment: self.equipment.clone(),
            defender: self.defender.clone(),
            spell: self.spell.clone(),
            mode: self.mode,
            level: self.level,
            auto_stats: self.auto_stats,
            base_stats: self.base_stats,
            rounds: self.rounds,
            seed: self.seed,
            party_members: self.party_members,
        }
    }

    /// Applies a remembered/prefilled session state to the panel and clears
    /// the previous result so the next refresh or run reflects it.
    pub fn apply_state(&mut self, state: &SimState) {
        self.attacker_class = state.attacker_class.clone();
        let mut equipment = BTreeMap::new();
        for slot in EquipSlot::ALL {
            equipment.insert(slot, state.equipment.get(&slot).cloned().flatten());
        }
        self.equipment = equipment;
        self.defender = state.defender.clone();
        self.spell = state.spell.clone();
        self.mode = state.mode;
        self.level = state.level;
        self.auto_stats = state.auto_stats;
        self.base_stats = state.base_stats;
        self.rounds = state.rounds;
        self.seed = state.seed;
        self.party_members = state.party_members;
        self.last_result = None;
        self.last_heal = None;
        self.last_sim_error = None;
        self.comparison = None;
    }
}

/// UI order of equipment slots in the simulator.
const SLOT_ORDER: [EquipSlot; 15] = [
    EquipSlot::Weapon,
    EquipSlot::Shield,
    EquipSlot::Armor,
    EquipSlot::Hat,
    EquipSlot::Boots,
    EquipSlot::Gloves,
    EquipSlot::Accessory,
    EquipSlot::Belt,
    EquipSlot::Necklace,
    EquipSlot::Ring1,
    EquipSlot::Ring2,
    EquipSlot::Armlet1,
    EquipSlot::Armlet2,
    EquipSlot::Bracer1,
    EquipSlot::Bracer2,
];

/// Maps an item record's item type to the equipment slot the simulator uses
/// initially (10..=21; duplicate slots use the first one).
pub fn slot_for_item_type(item_type: i32) -> Option<EquipSlot> {
    EquipSlot::ALL
        .iter()
        .copied()
        .find(|slot| slot.item_type() == item_type)
}

pub fn slot_caption(slot: EquipSlot) -> &'static str {
    match slot {
        EquipSlot::Armor => "Armour",
        other => other.label(),
    }
}

fn first_record_key(
    project: &Project,
    table: &str,
    predicate: impl Fn(&Project, &eostudio_core::record::Record) -> bool,
) -> Option<Key> {
    let records = project.tables.get(table)?;
    records
        .iter()
        .find(|(_, record)| predicate(project, record))
        .map(|(key, _)| key.clone())
}

/// Picks a mid-level fightable NPC: the candidate whose level is closest to the
/// median fightable level (ties by lower HP, then key). Falls back to the first
/// NPC record if the project has no fightable NPCs.
pub fn mid_level_npc(project: &Project) -> Option<Key> {
    let npcs = project.tables.get("npcs")?;
    let mut candidates: Vec<(Key, i32, i32)> = Vec::new();
    for (key, record) in npcs {
        if project.npc_is_fightable(record) {
            let npc = NpcStats::from_record(project, None, record);
            candidates.push((key.clone(), npc.level, npc.hp));
        }
    }
    if candidates.is_empty() {
        return npcs.keys().next().cloned();
    }
    let mut levels: Vec<i32> = candidates.iter().map(|(_, level, _)| *level).collect();
    levels.sort_unstable();
    let median = levels[levels.len() / 2];
    candidates.sort_by(|left, right| {
        (left.1 - median)
            .abs()
            .cmp(&(right.1 - median).abs())
            .then_with(|| left.2.cmp(&right.2))
            .then_with(|| left.0.as_str().cmp(right.0.as_str()))
    });
    candidates.into_iter().next().map(|(key, _, _)| key)
}

fn stat_value(stats: Stats, index: usize) -> i32 {
    match index {
        0 => stats.strength,
        1 => stats.intelligence,
        2 => stats.wisdom,
        3 => stats.agility,
        4 => stats.constitution,
        _ => stats.charisma,
    }
}

fn set_stat_value(stats: &mut Stats, index: usize, value: i32) {
    match index {
        0 => stats.strength = value,
        1 => stats.intelligence = value,
        2 => stats.wisdom = value,
        3 => stats.agility = value,
        4 => stats.constitution = value,
        _ => stats.charisma = value,
    }
}

fn increment_stat(stats: &mut Stats, index: usize) {
    let value = stat_value(*stats, index) + 1;
    set_stat_value(stats, index, value);
}

/// The main stats a class stat group raises, in round-robin order.
fn main_stats_for_group(stat_group: i32) -> &'static [usize] {
    // Order: damage stat, accuracy/evade stat, armour stat (combat.md §1.3).
    match stat_group {
        0 | 1 | 3 => &[0, 3, 4],  // STR, AGI, CON
        2 => &[1, 2, 3, 4],       // INT, WIS, AGI, CON
        _ => &[0, 1, 2, 3, 4, 5], // no group: all six in stat order
    }
}

/// Documented "Auto stats" rule (also written in `docs/combat.md` §1.7):
///
/// The six values are the class's base stats plus 3 stat points for each level
/// from 2 to `level` (so `3 * max(0, level - 1)` points; level 0 and 1 add none).
/// Points are assigned one at a time round-robin in the class stat group's main
/// stat order:
///
/// - groups 0 (Melee), 1 (Rogue) and 3 (Archer): STR, AGI, CON;
/// - group 2 (Magic): INT, WIS, AGI, CON;
/// - any other group (Peasant/unknown): STR, INT, WIS, AGI, CON, CHA.
///
/// The simulator displays these as the character's base stats and subtracts the
/// class's base contribution before calling [`Character::build`], because the
/// engine adds the class stats itself; the effective stats therefore equal the
/// displayed values (class base + distributed points) plus equipment bonuses.
pub fn auto_base_stats(level: i32, class: &ClassInfo) -> Stats {
    let mut stats = class.stats;
    let main_stats = main_stats_for_group(class.stat_group);
    let points = level.max(1).saturating_sub(1).saturating_mul(3) as usize;
    for point in 0..points {
        increment_stat(&mut stats, main_stats[point % main_stats.len()]);
    }
    stats
}

/// Builds the inline simulator panel as a `GroupBox` child of `parent`.
#[allow(dead_code, clippy::too_many_arguments)]
pub fn build_sim_panel<P: Container + 'static>(
    ui: &mut Ui<Msg>,
    parent: Handle<P>,
    owner: DocKey,
    x: i32,
    y: i32,
    width: i32,
    state: SimState,
    options: SimPanelOptions,
) -> SimPanel {
    let group = ui.add(
        parent,
        GroupBox::new("Simulator").bounds(x, y, width.max(SIM_GROUP_WIDTH), SIM_PANEL_HEIGHT),
    );
    add_sim_widgets(ui, group, owner, state, options)
}

/// Builds the simulator panel used by the standalone Combat Simulator
/// document; [`layout_sim_document`] positions its sections responsively.
pub fn build_sim_document_panel<P: Container + 'static>(
    ui: &mut Ui<Msg>,
    parent: Handle<P>,
    owner: DocKey,
    state: SimState,
) -> SimPanel {
    let group = ui.add(
        parent,
        GroupBox::new("Combat Simulator").bounds(0, 0, 780, 560),
    );
    let mut panel = add_sim_widgets(ui, group, owner, state, SimPanelOptions::default());
    layout_sim_document(ui, &mut panel, 780, 560);
    panel
}

fn add_sim_widgets(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    owner: DocKey,
    state: SimState,
    options: SimPanelOptions,
) -> SimPanel {
    let half = SIM_INNER_WIDTH / 2;
    let col1_x = 8;
    let col1_w = half - 12;
    let col2_x = half + 4;
    let col2_w = half - 12;

    let class_button = ui.add(
        group,
        Button::new("Class: (none)")
            .bounds(col1_x, 2, col1_w, 20)
            .on_click(Msg::Sim(SimMsg::Pick {
                owner: owner.clone(),
                pick: FormulaPick::Class,
            })),
    );
    let defender_button = ui.add(
        group,
        Button::new("NPC: (none)")
            .bounds(col2_x, 2, col2_w, 20)
            .on_click(Msg::Sim(SimMsg::Pick {
                owner: owner.clone(),
                pick: FormulaPick::Defender,
            })),
    );
    let mode_combo = ui.add(
        group,
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(SimMode::ALL.iter().map(|mode| mode.label()))
            .selected(state.mode.index())
            .bounds(col1_x, 24, col1_w, 21)
            .on_change({
                let owner = owner.clone();
                move |row| {
                    Msg::Sim(SimMsg::Mode {
                        owner: owner.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );
    let spell_button = ui.add(
        group,
        Button::new("Spell: (none)")
            .bounds(col2_x, 24, col2_w, 20)
            .on_click(Msg::Sim(SimMsg::Pick {
                owner: owner.clone(),
                pick: FormulaPick::Spell,
            })),
    );

    let slots_w = SIM_INNER_WIDTH - 16;
    let slot_w = (slots_w - SLOT_GAP * 3) / 4;
    let mut slot_buttons = Vec::new();
    let mut weapon_button = class_button;
    let mut armor_button = class_button;
    for (index, slot) in SLOT_ORDER.iter().copied().enumerate() {
        let col = index as i32 % 4;
        let row = index as i32 / 4;
        let button = ui.add(
            group,
            Button::new(format!("{}: (none)", slot_caption(slot)))
                .bounds(
                    col1_x + col * (slot_w + SLOT_GAP),
                    46 + row * 20,
                    slot_w,
                    20,
                )
                .on_click(Msg::Sim(SimMsg::Pick {
                    owner: owner.clone(),
                    pick: FormulaPick::Slot(slot),
                })),
        );
        if slot == EquipSlot::Weapon {
            weapon_button = button;
        }
        if slot == EquipSlot::Armor {
            armor_button = button;
        }
        slot_buttons.push((slot, button));
    }

    // Controls row: level, auto stats, party, rounds, seed and Run.
    let controls_y = 128;
    let level_label = ui.add(
        group,
        Label::new("Level:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(8, controls_y + 3, 34, 14),
    );
    let level_spin = ui.add(
        group,
        SpinEdit::new()
            .range(1, DEFAULT_MAX_LEVEL)
            .value(state.level.clamp(1, DEFAULT_MAX_LEVEL))
            .bounds(42, controls_y, 46, 21)
            .on_change({
                let owner = owner.clone();
                move |value| {
                    Msg::Sim(SimMsg::Level {
                        owner: owner.clone(),
                        value,
                    })
                }
            }),
    );
    let auto_stats_check = ui.add(
        group,
        CheckBox::new("Auto stats")
            .checked(state.auto_stats)
            .bounds(94, controls_y + 1, 88, 17)
            .on_change({
                let owner = owner.clone();
                move |enabled| {
                    Msg::Sim(SimMsg::AutoStats {
                        owner: owner.clone(),
                        enabled,
                    })
                }
            }),
    );
    let party_label = ui.add(
        group,
        Label::new("Party:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(188, controls_y + 3, 34, 14),
    );
    let party_spin = ui.add(
        group,
        SpinEdit::new()
            .range(1, 10)
            .value(state.party_members.clamp(1, 10) as i32)
            .bounds(224, controls_y, 40, 21)
            .on_change({
                let owner = owner.clone();
                move |value| {
                    Msg::Sim(SimMsg::Party {
                        owner: owner.clone(),
                        value,
                    })
                }
            }),
    );
    let rounds_label = ui.add(
        group,
        Label::new("Rounds:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(270, controls_y + 3, 44, 14),
    );
    let rounds_spin = ui.add(
        group,
        SpinEdit::new()
            .range(1, 500_000)
            .value(state.rounds.clamp(1, 500_000) as i32)
            .bounds(316, controls_y, 56, 21)
            .on_change({
                let owner = owner.clone();
                move |value| {
                    Msg::Sim(SimMsg::Rounds {
                        owner: owner.clone(),
                        value,
                    })
                }
            }),
    );
    let seed_label = ui.add(
        group,
        Label::new("Seed:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(378, controls_y + 3, 30, 14),
    );
    let seed_spin = ui.add(
        group,
        SpinEdit::new()
            .range(0, i32::MAX)
            .value(state.seed.min(i32::MAX as u32) as i32)
            .bounds(410, controls_y, 72, 21)
            .on_change({
                let owner = owner.clone();
                move |value| {
                    Msg::Sim(SimMsg::Seed {
                        owner: owner.clone(),
                        value,
                    })
                }
            }),
    );
    let run_button = ui.add(
        group,
        Button::new("Run")
            .bounds(488, controls_y, 56, 22)
            .on_click(Msg::Sim(SimMsg::Run {
                owner: owner.clone(),
            })),
    );

    let stat_names = ["STR", "INT", "WIS", "AGI", "CON", "CHA"];
    let mut stat_labels = Vec::new();
    let mut base_stat_spins = Vec::new();
    for (index, label) in stat_names.iter().enumerate() {
        let x = 8 + index as i32 * 90;
        let stat_label = ui.add(
            group,
            Label::new(*label)
                .auto_size(false)
                .show_accel_char(false)
                .bounds(x, 151, 24, 14),
        );
        stat_labels.push(stat_label);
        let spin = ui.add(
            group,
            SpinEdit::new()
                .range(0, 64008)
                .value(stat_value(state.base_stats, index).clamp(0, 64008))
                .enabled(!state.auto_stats)
                .bounds(x + 26, 148, 46, 21)
                .on_change({
                    let owner = owner.clone();
                    move |value| {
                        Msg::Sim(SimMsg::BaseStat {
                            owner: owner.clone(),
                            index,
                            value,
                        })
                    }
                }),
        );
        base_stat_spins.push(spin);
    }
    let sim_error_label = ui.add(
        group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .text_color(ColorRole::ErrorText)
            .bounds(8, 171, SIM_INNER_WIDTH - 16, 12)
            .visible(false),
    );
    let result_grid = ui.add(
        group,
        Grid::new()
            .column(GridColumn::new("Result").width(134).read_only())
            .column(GridColumn::new("Value").width(124).read_only())
            .row_select(false)
            .indicator(false)
            .row_height(16)
            .bounds(8, 185, RESULT_W, RESULT_H),
    );
    let histogram_canvas = ui.add(
        group,
        Canvas::new()
            .color(Color::rgb(0xffffff))
            .bounds(278, 185, HIST_W, HIST_H),
    );
    let comparison_label = ui.add(
        group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(8, 288, SIM_INNER_WIDTH - 16, 30)
            .visible(false),
    );

    let attacker_label = ui.add(
        group,
        Label::new("Attacker")
            .bold(true)
            .auto_size(false)
            .show_accel_char(false)
            .bounds(0, 0, 1, 16)
            .visible(false),
    );
    let defender_label = ui.add(
        group,
        Label::new("Defender")
            .bold(true)
            .auto_size(false)
            .show_accel_char(false)
            .bounds(0, 0, 1, 16)
            .visible(false),
    );
    let mode_label = ui.add(
        group,
        Label::new("Mode and rounds")
            .bold(true)
            .auto_size(false)
            .show_accel_char(false)
            .bounds(0, 0, 1, 16)
            .visible(false),
    );
    let results_label = ui.add(
        group,
        Label::new("Results")
            .bold(true)
            .auto_size(false)
            .show_accel_char(false)
            .bounds(0, 0, 1, 16)
            .visible(false),
    );

    let mut equipment = BTreeMap::new();
    for slot in EquipSlot::ALL {
        let value = state.equipment.get(&slot).cloned().flatten();
        equipment.insert(slot, value);
    }

    SimPanel {
        owner,
        group,
        attacker_label,
        defender_label,
        mode_label,
        results_label,
        class_button,
        defender_button,
        mode_combo,
        spell_button,
        slot_buttons,
        weapon_button,
        armor_button,
        level_label,
        level_spin,
        auto_stats_check,
        party_label,
        party_spin,
        rounds_label,
        rounds_spin,
        seed_label,
        seed_spin,
        stat_labels,
        base_stat_spins,
        run_button,
        result_grid,
        histogram_canvas,
        histogram_w: HIST_W,
        histogram_h: HIST_H,
        layout_width: 780,
        layout_height: 560,
        sim_error_label,
        comparison_label,
        attacker_class: state.attacker_class,
        equipment,
        defender: state.defender,
        spell: state.spell,
        mode: state.mode,
        level: state.level.clamp(1, DEFAULT_MAX_LEVEL),
        auto_stats: state.auto_stats,
        base_stats: state.base_stats,
        rounds: state.rounds,
        seed: state.seed,
        party_members: state.party_members,
        comparison_item: options.comparison_item,
        last_result: None,
        last_heal: None,
        last_sim_error: None,
        comparison: None,
    }
}

/// Positions the simulator's sections inside the standalone document: an
/// attacker column and a defender/mode/rounds column, with the results below
/// and tailored to the available width and height. Narrow documents stack the
/// columns and wrap the controls, and short documents scroll.
pub fn layout_sim_document(ui: &mut Ui<Msg>, panel: &mut SimPanel, width: i32, height: i32) {
    const MARGIN: i32 = 10;
    const TOP_MARGIN: i32 = 24;
    const GAP: i32 = 14;
    const HEADER_H: i32 = 16;
    const HEADER_STEP: i32 = 19;
    const ROW: i32 = 24;
    const MIN_RESULTS_H: i32 = 140;

    let avail_w = width.max(340);
    let avail_h = height.max(240);
    panel.layout_width = avail_w;
    panel.layout_height = avail_h;
    let inner_w = (avail_w - 2 * MARGIN).max(300);
    let inner_h = (avail_h - TOP_MARGIN - MARGIN).max(160);
    let two_cols = inner_w >= 560;
    let col_w = if two_cols {
        (inner_w - GAP) / 2
    } else {
        inner_w
    };
    let left_x = MARGIN;
    let mut left_y = TOP_MARGIN;
    let mut right_y = TOP_MARGIN;

    for label in [
        panel.attacker_label,
        panel.defender_label,
        panel.mode_label,
        panel.results_label,
    ] {
        ui[label].set_visible(true);
    }

    // Attacker column: class, level/stats, equipment slots.
    ui[panel.attacker_label].set_bounds(left_x, left_y, col_w, HEADER_H);
    left_y += HEADER_STEP;
    ui[panel.class_button].set_bounds(left_x, left_y, col_w, 22);
    left_y += 27;
    ui[panel.level_label].set_bounds(left_x, left_y + 3, 38, 14);
    ui[panel.level_spin].set_bounds(left_x + 42, left_y, 52, 21);
    ui[panel.auto_stats_check].set_bounds(left_x + 100, left_y + 1, (col_w - 100).max(70), 17);
    left_y += 27;
    let stat_cols = if col_w >= 270 {
        3
    } else if col_w >= 180 {
        2
    } else {
        1
    };
    let stat_rows = (6 + stat_cols - 1) / stat_cols;
    let stat_gap = 8;
    let stat_cell = (col_w - (stat_cols - 1) * stat_gap) / stat_cols;
    for index in 0..6 {
        let col = index as i32 % stat_cols;
        let row = index as i32 / stat_cols;
        let x = left_x + col * (stat_cell + stat_gap);
        let y = left_y + row * ROW;
        ui[panel.stat_labels[index]].set_bounds(x, y + 3, 26, 14);
        ui[panel.base_stat_spins[index]].set_bounds(x + 28, y, (stat_cell - 30).max(36), 21);
    }
    left_y += stat_rows * ROW + 2;

    let slot_cols = if col_w >= 200 { 2 } else { 1 };
    let slot_gap = 6;
    let slot_w = (col_w - (slot_cols - 1) * slot_gap) / slot_cols;
    let slot_buttons = panel.slot_buttons.clone();
    for (index, (_, button)) in slot_buttons.iter().enumerate() {
        let col = index as i32 % slot_cols;
        let row = index as i32 / slot_cols;
        ui[*button].set_bounds(
            left_x + col * (slot_w + slot_gap),
            left_y + row * ROW,
            slot_w.max(90),
            21,
        );
    }
    let slot_rows = (slot_buttons.len() as i32 + slot_cols - 1) / slot_cols;
    left_y += slot_rows * ROW;

    // Defender column: NPC, spell, mode, rounds and run controls.
    let right_x = if two_cols {
        MARGIN + col_w + GAP
    } else {
        MARGIN
    };
    if !two_cols {
        right_y = left_y + 10;
    }
    ui[panel.defender_label].set_bounds(right_x, right_y, col_w, HEADER_H);
    right_y += HEADER_STEP;
    ui[panel.defender_button].set_bounds(right_x, right_y, col_w, 22);
    right_y += 27;
    ui[panel.spell_button].set_bounds(right_x, right_y, col_w, 22);
    right_y += 31;
    ui[panel.mode_label].set_bounds(right_x, right_y, col_w, HEADER_H);
    right_y += HEADER_STEP;
    ui[panel.mode_combo].set_bounds(right_x, right_y, col_w, 21);
    right_y += 27;

    if col_w >= 360 {
        ui[panel.party_label].set_bounds(right_x, right_y + 3, 34, 14);
        ui[panel.party_spin].set_bounds(right_x + 36, right_y, 42, 21);
        ui[panel.rounds_label].set_bounds(right_x + 86, right_y + 3, 44, 14);
        ui[panel.rounds_spin].set_bounds(right_x + 132, right_y, 54, 21);
        ui[panel.seed_label].set_bounds(right_x + 194, right_y + 3, 30, 14);
        ui[panel.seed_spin].set_bounds(right_x + 226, right_y, 62, 21);
        ui[panel.run_button].set_bounds(right_x + col_w - 64, right_y, 64, 22);
        right_y += 28;
    } else {
        ui[panel.party_label].set_bounds(right_x, right_y + 3, 34, 14);
        ui[panel.party_spin].set_bounds(right_x + 36, right_y, 42, 21);
        let rounds_x = right_x + (col_w / 2).max(108);
        ui[panel.rounds_label].set_bounds(rounds_x, right_y + 3, 44, 14);
        ui[panel.rounds_spin].set_bounds(rounds_x + 46, right_y, 54, 21);
        right_y += ROW + 2;
        ui[panel.seed_label].set_bounds(right_x, right_y + 3, 30, 14);
        ui[panel.seed_spin].set_bounds(right_x + 34, right_y, 62, 21);
        ui[panel.run_button].set_bounds(right_x + col_w - 64, right_y, 64, 22);
        right_y += 28;
    }
    ui[panel.sim_error_label].set_bounds(right_x, right_y, col_w, 14);
    right_y += 16;
    let comparison_space = if panel.comparison_item.is_some() {
        38
    } else {
        0
    };
    ui[panel.comparison_label].set_bounds(right_x, right_y, col_w, 34);
    right_y += comparison_space;

    // Results section fills the remaining height (or a minimum that scrolls).
    let results_top = if two_cols {
        left_y.max(right_y) + 8
    } else {
        right_y + 8
    };
    ui[panel.results_label].set_bounds(MARGIN, results_top, inner_w, HEADER_H);
    let content_y = results_top + HEADER_STEP + 4;
    let viewport_bottom = TOP_MARGIN + inner_h;
    // Heal mode has no attack histogram, so the results grid takes the full
    // width and height instead of leaving an empty plot beside it.
    let show_histogram = panel.mode != SimMode::Heal;
    let two_results = show_histogram && inner_w >= 520;
    let results_h = if two_results || !show_histogram {
        (viewport_bottom - content_y).max(MIN_RESULTS_H)
    } else {
        MIN_RESULTS_H
    };
    let grid_w = if two_results {
        ((inner_w - GAP) * 46 / 100).max(230)
    } else {
        inner_w
    };
    let grid_border = ui.theme_metrics().field_border.max(0) * 2;
    let cells_w = (grid_w - grid_border).max(120);
    let result_labels = [
        "Result",
        "Value",
        "Hit chance",
        "Damage min/avg/max",
        "Hits / time to kill",
        "Hits / time to die",
        "Bonus rate / kills",
        "XP per kill",
        "Target HP",
        "Healed / over-heal",
        "TP cost",
        "Mode",
        "Target",
    ];
    let result_text_w = result_labels
        .iter()
        .map(|label| ui.text_size(label, false).width)
        .max()
        .unwrap_or(0);
    // Grid cells pad 4 px on each side; keep the label column fully readable
    // and let the value column take the rest of the list's client width.
    let result_col_w = (result_text_w + 12).clamp(96, (cells_w - 70).max(80));
    ui[panel.result_grid].set_column_width(0, result_col_w);
    ui[panel.result_grid].set_column_width(1, (cells_w - result_col_w).max(60));
    ui[panel.result_grid].set_bounds(MARGIN, content_y, grid_w, results_h);
    let hist_x = if two_results {
        MARGIN + grid_w + GAP
    } else {
        MARGIN
    };
    let hist_y = if two_results {
        content_y
    } else {
        content_y + results_h + GAP
    };
    let hist_w = if two_results {
        (inner_w - grid_w - GAP).max(180)
    } else {
        inner_w
    };
    ui[panel.histogram_canvas].set_bounds(hist_x, hist_y, hist_w, results_h);
    ui[panel.histogram_canvas].set_visible(show_histogram);
    panel.histogram_w = hist_w;
    panel.histogram_h = results_h;

    let needed_h = content_y
        + if two_results || !show_histogram {
            MIN_RESULTS_H
        } else {
            2 * MIN_RESULTS_H + GAP
        }
        + MARGIN;
    let group_h = avail_h.max(needed_h);
    ui[panel.group].set_bounds(0, 0, avail_w, group_h);
    refresh_sim_result(ui, panel);
}

fn display_name(name: &str, fallback: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Updates the panel's labels, controls, stats enablement, result grid and
/// histogram from the model and the stored simulation result.
pub fn refresh_sim_panel(ui: &mut Ui<Msg>, panel: &mut SimPanel, project: &Project) {
    let max_level = project.formulas.max_level.max(1);
    if ui[panel.level_spin].min() != 1 || ui[panel.level_spin].max() != max_level {
        ui[panel.level_spin].set_range(1, max_level);
    }
    panel.level = project.formulas.clamp_level(panel.level);
    let class_info = panel
        .attacker_class
        .as_ref()
        .and_then(|key| ClassInfo::from_project(project, key));
    let class_name = class_info
        .as_ref()
        .map(|class| display_name(&class.name, "Unnamed class"))
        .unwrap_or_else(|| "(none)".to_owned());
    ui[panel.class_button].set_caption(format!("Class: {class_name}"));

    if panel.auto_stats {
        // Class stats come from the schema's `stats.*` roles (ClassInfo::from_record),
        // so extra schema fields are ignored here.
        let class = class_info.unwrap_or_default();
        panel.base_stats = auto_base_stats(panel.level, &class);
    }

    let defender_name = panel
        .defender
        .as_ref()
        .and_then(|key| NpcStats::from_project(project, key))
        .map(|npc| display_name(&npc.name, "Unnamed NPC"))
        .unwrap_or_else(|| "(none)".to_owned());
    ui[panel.defender_button].set_caption(format!("NPC: {defender_name}"));
    let spell_name = panel
        .spell
        .as_ref()
        .and_then(|key| SpellStats::from_project(project, key))
        .map(|spell| display_name(&spell.name, "Unnamed spell"))
        .unwrap_or_else(|| "(none)".to_owned());
    ui[panel.spell_button].set_caption(format!("Spell: {spell_name}"));

    let slot_buttons = panel.slot_buttons.clone();
    for (slot, button) in &slot_buttons {
        let item_name = panel
            .equipment
            .get(slot)
            .and_then(|key| key.as_ref())
            .and_then(|key| ItemStats::from_project(project, key))
            .map(|item| display_name(&item.name, "Unnamed item"))
            .unwrap_or_else(|| "(none)".to_owned());
        ui[*button].set_caption(format!("{}: {item_name}", slot_caption(*slot)));
    }

    if ui[panel.mode_combo].selection() != Some(panel.mode.index()) {
        ui[panel.mode_combo].select(Some(panel.mode.index()));
    }
    if ui[panel.level_spin].get_value() != panel.level {
        ui[panel.level_spin].set_value(panel.level);
    }
    if ui[panel.auto_stats_check].is_checked() != panel.auto_stats {
        ui[panel.auto_stats_check].set_checked(panel.auto_stats);
    }
    for (index, spin) in panel.base_stat_spins.iter().enumerate() {
        let value = stat_value(panel.base_stats, index);
        if ui[*spin].get_value() != value {
            ui[*spin].set_value(value);
        }
        ui[*spin].set_enabled(!panel.auto_stats);
    }
    let rounds = panel.rounds.min(i32::MAX as u32) as i32;
    if ui[panel.rounds_spin].get_value() != rounds {
        ui[panel.rounds_spin].set_value(rounds);
    }
    let seed = panel.seed.min(i32::MAX as u32) as i32;
    if ui[panel.seed_spin].get_value() != seed {
        ui[panel.seed_spin].set_value(seed);
    }
    let party = panel.party_members.clamp(1, 10) as i32;
    if ui[panel.party_spin].get_value() != party {
        ui[panel.party_spin].set_value(party);
    }
    refresh_sim_result(ui, panel);
}

fn time_text(ms: Option<f64>) -> String {
    match ms {
        Some(ms) if ms.is_finite() => format!("{:.2} s", ms / 1000.0),
        _ => "never".to_owned(),
    }
}

fn refresh_sim_result(ui: &mut Ui<Msg>, panel: &SimPanel) {
    if let Some(error) = &panel.last_sim_error {
        ui[panel.sim_error_label].set_caption(error.clone());
        ui[panel.sim_error_label].set_visible(true);
    } else {
        ui[panel.sim_error_label].set_caption("");
        ui[panel.sim_error_label].set_visible(false);
    }

    if panel.comparison_item.is_some() {
        let text = match &panel.comparison {
            Some(comparison) => format!(
                "With item: damage avg {:.2}, hit {:.1}%, time to kill {}\nWithout item: damage avg {:.2}, hit {:.1}%, time to kill {}",
                comparison.with.damage_avg,
                comparison.with.hit_chance_analytic,
                time_text(comparison.with.time_to_kill_ms),
                comparison.without.damage_avg,
                comparison.without.hit_chance_analytic,
                time_text(comparison.without.time_to_kill_ms),
            ),
            None => "Run to compare this item with and without it.".to_owned(),
        };
        ui[panel.comparison_label].set_caption(text);
        ui[panel.comparison_label].set_visible(true);
    } else {
        ui[panel.comparison_label].set_caption("");
        ui[panel.comparison_label].set_visible(false);
    }

    let show_histogram = panel.mode != SimMode::Heal;
    if ui[panel.histogram_canvas].is_visible() != show_histogram {
        ui[panel.histogram_canvas].set_visible(show_histogram);
    }
    if let Some(heal) = &panel.last_heal {
        let rows = vec![
            vec![
                "Target HP".to_owned(),
                format!("{} -> {}", heal.hp_before, heal.hp_after),
            ],
            vec![
                "Healed / over-heal".to_owned(),
                format!("{} / {}", heal.healed, heal.over_heal),
            ],
            vec!["TP cost".to_owned(), heal.tp_cost.to_string()],
            vec!["Mode".to_owned(), panel.mode.label().to_owned()],
            vec!["Target".to_owned(), "Player (half HP)".to_owned()],
        ];
        ui[panel.result_grid].set_cells(rows);
        // Heal mode has no damage distribution; the histogram is hidden
        // above instead of showing the empty attack-mode prompt.
        return;
    }

    let Some(result) = &panel.last_result else {
        ui[panel.result_grid].set_cells(Vec::<Vec<String>>::new());
        if show_histogram {
            draw_histogram(
                ui,
                panel.histogram_canvas,
                panel.histogram_w,
                panel.histogram_h,
                None,
            );
        }
        return;
    };
    let time_label = match panel.mode {
        SimMode::NpcMeleePlayer => "Hits / time to die",
        _ => "Hits / time to kill",
    };
    let rows = vec![
        vec![
            "Hit chance".to_owned(),
            format!(
                "{:.1}% / {:.1}% obs",
                result.hit_chance_analytic, result.hit_chance_observed
            ),
        ],
        vec![
            "Damage min/avg/max".to_owned(),
            format!(
                "{} / {:.2} / {}",
                result.damage_min, result.damage_avg, result.damage_max
            ),
        ],
        vec![
            time_label.to_owned(),
            format!(
                "{:.2} hits; {}",
                result.expected_hits,
                time_text(result.time_to_kill_ms)
            ),
        ],
        vec![
            "Bonus rate / kills".to_owned(),
            format!(
                "{:.2}% ({}); {} kills",
                result.crit_rate * 100.0,
                result.crits,
                result.kills_observed
            ),
        ],
        vec![
            "XP per kill".to_owned(),
            format!(
                "{} (party {}: {})",
                result.exp_per_kill, result.party_members, result.exp_per_member
            ),
        ],
    ];
    ui[panel.result_grid].set_cells(rows);
    if show_histogram {
        draw_histogram(
            ui,
            panel.histogram_canvas,
            panel.histogram_w,
            panel.histogram_h,
            Some(&result.histogram),
        );
    }
}

fn draw_histogram(
    ui: &mut Ui<Msg>,
    canvas: Handle<Canvas<Msg>>,
    width: i32,
    height: i32,
    histogram: Option<&BTreeMap<i32, u32>>,
) {
    let width = width.max(120);
    let height = height.max(80);
    let entries: Vec<(i32, u32)> = histogram
        .map(|histogram| {
            histogram
                .iter()
                .map(|(damage, count)| (*damage, *count))
                .collect()
        })
        .unwrap_or_default();
    ui[canvas].draw(move |d| {
        d.fill_rect(Rect::new(0, 0, width, height), Color::rgb(0xffffff));
        d.frame_rect(Rect::new(0, 0, width, height), Color::rgb(0x808080));
        d.text(
            Point::new(6, 4),
            "Damage histogram (attacks; 0 = miss)",
            Color::rgb(0x222222),
        );
        if entries.is_empty() {
            d.text(
                Point::new(12, height - 20),
                "Run the simulator to draw the histogram",
                Color::rgb(0x666666),
            );
            return;
        }
        let left = 12i32;
        let right = width - 8;
        let top = 16i32;
        let bottom = height - 18;
        let max_count = entries
            .iter()
            .map(|(_, count)| *count)
            .max()
            .unwrap_or(1)
            .max(1);
        d.text(
            Point::new(left, top - 2),
            format!("max {max_count}"),
            Color::rgb(0x555555),
        );
        d.line(
            Point::new(left, top + 8),
            Point::new(left, bottom),
            Color::rgb(0x777777),
        );
        d.line(
            Point::new(left, bottom),
            Point::new(right, bottom),
            Color::rgb(0x777777),
        );
        let plot_w = (right - left).max(1) as f64;
        let plot_h = (bottom - (top + 10)).max(1) as f64;
        let count = entries.len() as f64;
        let slot_w = plot_w / count;
        for (index, (damage, hits)) in entries.iter().enumerate() {
            let x = left + (index as f64 * slot_w) as i32;
            let bar_w = ((slot_w - 1.0).floor() as i32).max(1);
            let bar_h = ((*hits as f64 / max_count as f64) * plot_h).round() as i32;
            let bar_h = if *hits > 0 { bar_h.max(1) } else { 0 };
            let y = bottom - bar_h;
            let color = if *damage == 0 {
                Color::rgb(0x888888)
            } else {
                Color::rgb(0x2a5ca8)
            };
            if bar_h > 0 {
                d.fill_rect(Rect::new(x, y, bar_w, bar_h), color);
            }
        }
        let step = ((entries.len() as f64 * 28.0 / plot_w).ceil() as usize).max(1);
        for (index, (damage, _)) in entries.iter().enumerate() {
            if index % step == 0 || index + 1 == entries.len() {
                let x = left + (index as f64 * slot_w) as i32;
                let label = if *damage == 0 {
                    "miss".to_owned()
                } else {
                    damage.to_string()
                };
                d.text(Point::new(x, bottom + 4), label, Color::rgb(0x333333));
            }
        }
    });
}

enum SimOutcome {
    Damage(SimResult),
    Heal(HealResult),
}

fn build_character(
    project: &Project,
    class_key: &Key,
    level: i32,
    base_stats: Stats,
    equipment: &BTreeMap<EquipSlot, Option<Key>>,
) -> Result<Character, String> {
    let class = ClassInfo::from_project(project, class_key)
        .ok_or_else(|| "The attacker class record is missing".to_owned())?;
    // The panel displays base stats with the class contribution included (the
    // auto stats rule starts from the class's base stats); Character::build
    // expects spent base points and adds the class stats itself.
    let spent = Stats::new(
        base_stats.strength - class.stats.strength,
        base_stats.intelligence - class.stats.intelligence,
        base_stats.wisdom - class.stats.wisdom,
        base_stats.agility - class.stats.agility,
        base_stats.constitution - class.stats.constitution,
        base_stats.charisma - class.stats.charisma,
    );
    let items: Vec<ItemStats> = equipment
        .values()
        .filter_map(|key| key.as_ref())
        .filter_map(|key| ItemStats::from_project(project, key))
        .collect();
    Character::build(
        &project.formulas,
        CharacterInput {
            class,
            level,
            base_stats: spent,
            equipment: items,
            direction: 0,
            ..CharacterInput::default()
        },
    )
    .map_err(|error| error.to_string())
}

fn simulate_with_equipment(
    panel: &SimPanel,
    project: &Project,
    equipment: &BTreeMap<EquipSlot, Option<Key>>,
) -> Result<SimOutcome, String> {
    let class_key = panel
        .attacker_class
        .as_ref()
        .ok_or_else(|| "Pick an attacker class".to_owned())?;
    let character = build_character(project, class_key, panel.level, panel.base_stats, equipment)?;
    let options = SimOptions {
        party_members: panel.party_members.clamp(1, 10),
    };
    match panel.mode {
        SimMode::PlayerMeleeNpc => {
            let npc_key = panel
                .defender
                .as_ref()
                .ok_or_else(|| "Pick a defender NPC".to_owned())?;
            let mut npc = NpcStats::from_project(project, npc_key)
                .ok_or_else(|| "The defender NPC record is missing".to_owned())?;
            // Face away from the attacker unless the target is at full HP, so
            // the first-hit bonus is shown clearly (kept from F6a's panel).
            npc.facing = 1;
            combat::simulate_player_melee(
                &project.formulas,
                &character,
                &npc,
                panel.rounds,
                panel.seed,
                &options,
            )
            .map(SimOutcome::Damage)
            .map_err(|error| error.to_string())
        }
        SimMode::NpcMeleePlayer => {
            let npc_key = panel
                .defender
                .as_ref()
                .ok_or_else(|| "Pick an attacker NPC".to_owned())?;
            let mut npc = NpcStats::from_project(project, npc_key)
                .ok_or_else(|| "The attacker NPC record is missing".to_owned())?;
            npc.facing = 1;
            combat::simulate_npc_melee(
                &project.formulas,
                &npc,
                &character,
                panel.rounds,
                panel.seed,
                &options,
            )
            .map(SimOutcome::Damage)
            .map_err(|error| error.to_string())
        }
        SimMode::SpellNpc => {
            let spell_key = panel
                .spell
                .as_ref()
                .ok_or_else(|| "Pick a spell".to_owned())?;
            let spell = SpellStats::from_project(project, spell_key)
                .ok_or_else(|| "The spell record is missing".to_owned())?;
            let npc_key = panel
                .defender
                .as_ref()
                .ok_or_else(|| "Pick a defender NPC".to_owned())?;
            let mut npc = NpcStats::from_project(project, npc_key)
                .ok_or_else(|| "The defender NPC record is missing".to_owned())?;
            npc.facing = 1;
            combat::simulate_player_spell(
                &project.formulas,
                &character,
                &spell,
                &npc,
                panel.rounds,
                panel.seed,
                &options,
            )
            .map(SimOutcome::Damage)
            .map_err(|error| error.to_string())
        }
        SimMode::Heal => {
            let spell_key = panel
                .spell
                .as_ref()
                .ok_or_else(|| "Pick a heal spell".to_owned())?;
            let spell = SpellStats::from_project(project, spell_key)
                .ok_or_else(|| "The spell record is missing".to_owned())?;
            let target_hp = (character.max_hp / 2).max(0);
            combat::simulate_heal(&project.formulas, &spell, target_hp, character.max_hp)
                .map(SimOutcome::Heal)
                .map_err(|error| error.to_string())
        }
    }
}

/// Runs the panel's current mode, stores the result (and item comparison) and
/// refreshes its controls and result widgets.
pub fn run_sim_panel(ui: &mut Ui<Msg>, panel: &mut SimPanel, project: &Project) {
    refresh_sim_panel(ui, panel, project);
    let equipment = panel.equipment.clone();
    let outcome = simulate_with_equipment(panel, project, &equipment);
    match outcome {
        Ok(SimOutcome::Damage(result)) => {
            panel.last_result = Some(result.clone());
            panel.last_heal = None;
            panel.last_sim_error = None;
            if let Some((slot, item_key)) = panel.comparison_item.clone()
                && panel.mode != SimMode::Heal
            {
                let mut without = panel.equipment.clone();
                if without.get(&slot).and_then(|value| value.as_ref()) == Some(&item_key) {
                    without.insert(slot, None);
                }
                for value in without.values_mut() {
                    if value.as_ref() == Some(&item_key) {
                        *value = None;
                    }
                }
                panel.comparison = match simulate_with_equipment(panel, project, &without) {
                    Ok(SimOutcome::Damage(base)) => Some(ComparisonResult {
                        with: result,
                        without: base,
                    }),
                    _ => None,
                };
            } else {
                panel.comparison = None;
            }
        }
        Ok(SimOutcome::Heal(heal)) => {
            panel.last_heal = Some(heal);
            panel.last_result = None;
            panel.last_sim_error = None;
            panel.comparison = None;
        }
        Err(error) => {
            panel.last_sim_error = Some(error);
            panel.last_result = None;
            panel.last_heal = None;
            panel.comparison = None;
        }
    }
    refresh_sim_panel(ui, panel, project);
}

impl App {
    fn sim_panel_ref(&self, owner: &DocKey) -> Option<&SimPanel> {
        let document = self
            .documents
            .iter()
            .find(|document| &document.key == owner)?;
        if let Some(sim_doc) = document.sim_doc.as_ref() {
            return Some(&sim_doc.sim);
        }
        None
    }

    fn remember_sim_panel(&mut self, owner: &DocKey) {
        if let Some(state) = self.sim_panel_ref(owner).map(SimPanel::to_state) {
            self.sim_session = state;
        }
    }

    pub(crate) fn handle_sim_message(&mut self, ui: &mut Ui<Msg>, message: SimMsg) {
        match message {
            SimMsg::Pick { owner, pick } => {
                self.open_sim_picker(ui, &owner, pick);
            }
            SimMsg::Picked { owner, pick, key } => {
                let Some(project) = self.open.as_ref().map(|open| &open.project) else {
                    return;
                };
                let Some(panel) = panel_mut(&mut self.documents, &owner) else {
                    return;
                };
                match pick {
                    FormulaPick::Class => panel.attacker_class = key,
                    FormulaPick::Defender => panel.defender = key,
                    FormulaPick::Spell => panel.spell = key,
                    FormulaPick::Weapon => {
                        panel.equipment.insert(EquipSlot::Weapon, key);
                    }
                    FormulaPick::Armor => {
                        panel.equipment.insert(EquipSlot::Armor, key);
                    }
                    FormulaPick::Slot(slot) => {
                        panel.equipment.insert(slot, key);
                    }
                }
                refresh_sim_panel(ui, panel, project);
                self.after_sim_change(ui, &owner);
            }
            SimMsg::Level { owner, value } => {
                self.update_sim_panel(ui, &owner, |panel| {
                    panel.level = value;
                });
                self.after_sim_change(ui, &owner);
            }
            SimMsg::AutoStats { owner, enabled } => {
                self.update_sim_panel(ui, &owner, |panel| {
                    panel.auto_stats = enabled;
                });
                self.after_sim_change(ui, &owner);
            }
            SimMsg::BaseStat {
                owner,
                index,
                value,
            } => {
                self.update_sim_panel(ui, &owner, |panel| {
                    if index < 6 {
                        set_stat_value(&mut panel.base_stats, index, value);
                        panel.auto_stats = false;
                    }
                });
                self.after_sim_change(ui, &owner);
            }
            SimMsg::Rounds { owner, value } => {
                self.update_sim_panel(ui, &owner, |panel| {
                    panel.rounds = value.max(1) as u32;
                });
                self.after_sim_change(ui, &owner);
            }
            SimMsg::Seed { owner, value } => {
                self.update_sim_panel(ui, &owner, |panel| {
                    panel.seed = value.max(0) as u32;
                });
                self.after_sim_change(ui, &owner);
            }
            SimMsg::Party { owner, value } => {
                self.update_sim_panel(ui, &owner, |panel| {
                    panel.party_members = value.clamp(1, 10) as u32;
                });
                self.after_sim_change(ui, &owner);
            }
            SimMsg::Mode { owner, row } => {
                self.update_sim_panel(ui, &owner, |panel| {
                    let mode = SimMode::from_index(row);
                    if panel.mode != mode {
                        panel.mode = mode;
                        panel.last_result = None;
                        panel.last_heal = None;
                        panel.last_sim_error = None;
                        panel.comparison = None;
                    }
                });
                if let Some(panel) = panel_mut(&mut self.documents, &owner) {
                    let width = panel.layout_width;
                    let height = panel.layout_height;
                    layout_sim_document(ui, panel, width, height);
                }
                self.after_sim_change(ui, &owner);
            }
            SimMsg::Run { owner } => {
                let Some(project) = self.open.as_ref().map(|open| &open.project) else {
                    return;
                };
                if let Some(panel) = panel_mut(&mut self.documents, &owner) {
                    run_sim_panel(ui, panel, project);
                }
                self.after_sim_change(ui, &owner);
            }
            SimMsg::Debounce => self.run_pending_sim_panels(ui),
            SimMsg::Resize { owner } => {
                if let Some(sim_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == owner)
                    .and_then(|document| document.sim_doc.as_mut())
                {
                    crate::sim_doc::resize_sim_document(ui, sim_doc);
                }
            }
        }
    }

    fn update_sim_panel(
        &mut self,
        ui: &mut Ui<Msg>,
        owner: &DocKey,
        update: impl FnOnce(&mut SimPanel),
    ) {
        let Some(project) = self.open.as_ref().map(|open| &open.project) else {
            return;
        };
        let Some(panel) = panel_mut(&mut self.documents, owner) else {
            return;
        };
        update(panel);
        refresh_sim_panel(ui, panel, project);
    }

    fn after_sim_change(&mut self, _ui: &mut Ui<Msg>, owner: &DocKey) {
        self.remember_sim_panel(owner);
        let _ = owner;
    }

    fn open_sim_picker(&mut self, ui: &mut Ui<Msg>, owner: &DocKey, pick: FormulaPick) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(panel) = self.sim_panel_ref(owner) else {
            return;
        };
        let button = panel.button_for_pick(pick);
        let current = panel.current_for_pick(pick);
        let table = match pick {
            FormulaPick::Class => "classes",
            FormulaPick::Defender => "npcs",
            FormulaPick::Spell => "spells",
            FormulaPick::Weapon | FormulaPick::Armor | FormulaPick::Slot(_) => "items",
        };
        // Spells' `type` is enum SkillType: 0 Heal, 1 Attack, 2 Bard, 3 Discover
        // (docs/fields.md:266). Only Heal and Attack are used by combat; the heal
        // mode lists Heal spells and the attack/spell mode lists Attack spells
        // (docs/combat.md §3.1).
        let spell_type = match pick {
            FormulaPick::Spell if panel.mode == SimMode::Heal => Some(0),
            FormulaPick::Spell => Some(1),
            _ => None,
        };
        // Equipment selectors list only items whose type fits the slot.
        let item_type = match pick {
            FormulaPick::Weapon => Some(EquipSlot::Weapon.item_type()),
            FormulaPick::Armor => Some(EquipSlot::Armor.item_type()),
            FormulaPick::Slot(slot) => Some(slot.item_type()),
            FormulaPick::Class | FormulaPick::Defender | FormulaPick::Spell => None,
        };
        let Some(rect) = ui.widget_rect(button) else {
            return;
        };
        let Some(origin) = ui.form_client_origin(self.form) else {
            return;
        };
        let anchor = rect.translate(Point::new(-origin.x, -origin.y));
        let picker = &mut self.ref_ui.picker;
        let service = self.ref_ui.service.as_ref();
        picker.open_formula(
            ui,
            &open.project,
            service,
            owner.clone(),
            pick,
            table,
            spell_type,
            item_type,
            current.as_ref(),
            anchor,
            None,
        );
    }

    /// Schedules a debounced simulator re-run for a document whose panel
    /// depends on project data that just changed (formula edits, etc.).
    pub(crate) fn schedule_sim_run(&mut self, ui: &mut Ui<Msg>, doc: &DocKey) {
        let has_sim = self.sim_panel_ref(doc).is_some();
        if !has_sim {
            return;
        }
        if !self.pending_sim_docs.contains(doc) {
            self.pending_sim_docs.push(doc.clone());
        }
        if let Some(timer) = self.sim_timer.take() {
            ui.kill_timer(timer);
        }
        self.sim_timer = Some(ui.set_timer(
            std::time::Duration::from_millis(150),
            Msg::Sim(SimMsg::Debounce),
        ));
    }

    fn run_pending_sim_panels(&mut self, ui: &mut Ui<Msg>) {
        self.sim_timer = None;
        let pending = std::mem::take(&mut self.pending_sim_docs);
        let Some(project) = self.open.as_ref().map(|open| &open.project) else {
            return;
        };
        for owner in pending {
            let Some(panel) = panel_mut(&mut self.documents, &owner) else {
                continue;
            };
            run_sim_panel(ui, panel, project);
            let state = panel.to_state();
            self.sim_session = state;
        }
    }
}

fn panel_mut<'a>(
    documents: &'a mut [crate::documents::Document],
    owner: &DocKey,
) -> Option<&'a mut SimPanel> {
    let document = documents
        .iter_mut()
        .find(|document| &document.key == owner)?;
    if let Some(sim_doc) = document.sim_doc.as_mut() {
        return Some(&mut sim_doc.sim);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_base_stats_matches_documented_rule() {
        // Group 0: STR, AGI, CON one point each per level.
        let melee = ClassInfo {
            name: "Melee".to_owned(),
            stat_group: 0,
            stats: Stats::new(5, 2, 2, 4, 3, 0),
            ..ClassInfo::default()
        };
        assert_eq!(auto_base_stats(0, &melee), Stats::new(5, 2, 2, 4, 3, 0));
        assert_eq!(auto_base_stats(1, &melee), Stats::new(5, 2, 2, 4, 3, 0));
        assert_eq!(auto_base_stats(2, &melee), Stats::new(6, 2, 2, 5, 4, 0));
        // Level 3: 6 points = two per main stat.
        assert_eq!(auto_base_stats(3, &melee), Stats::new(7, 2, 2, 6, 5, 0));

        // Group 2 (Magic): INT, WIS, AGI, CON round-robin; 3 points at level 2.
        let magic = ClassInfo {
            name: "Magic".to_owned(),
            stat_group: 2,
            stats: Stats::new(1, 2, 3, 4, 5, 6),
            ..ClassInfo::default()
        };
        assert_eq!(auto_base_stats(2, &magic), Stats::new(1, 3, 4, 5, 5, 6));
        // Six points at level 3 complete the cycle and wrap to INT and WIS.
        assert_eq!(auto_base_stats(3, &magic), Stats::new(1, 4, 5, 5, 6, 6));

        // Unknown/Peasant group: all six in stat order.
        let peasant = ClassInfo {
            name: "Peasant".to_owned(),
            stat_group: 4,
            stats: Stats::default(),
            ..ClassInfo::default()
        };
        assert_eq!(auto_base_stats(2, &peasant), Stats::new(1, 1, 1, 0, 0, 0));
    }
}
