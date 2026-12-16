//! The Formulas document (M4.5 F6): formula list/editor with live sample
//! evaluation plus the combat simulator panel.

use std::collections::BTreeMap;

use bevel::{
    Button, Canvas, CheckBox, Color, ColorRole, Edit, Grid, GridColumn, GroupBox, Handle, Label,
    ListBox, Point, Rect, ScrollBox, SpinEdit, Ui,
};
use eostudio_core::combat::{
    self, Character, CharacterInput, ClassInfo, ItemStats, NpcStats, SimOptions, SimResult, Stats,
};
use eostudio_core::formula::{BorlandRng, Expr, Value as FormulaValue, Vars};
use eostudio_core::formulas::{self, FormulaField};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{FormulaMsg, FormulaPick, Msg};
use crate::shell::status;

const CONTENT_X: i32 = 6;
const LIST_W: i32 = 190;
const RIGHT_X: i32 = 204;
const RIGHT_W: i32 = 575;
const FORMULA_H: i32 = 160;
const SIM_Y: i32 = 168;
const SIM_H: i32 = 222;
const HIST_W: i32 = 274;
const HIST_H: i32 = 98;

/// Widgets and simulator state for one open Formulas document.
#[derive(Debug)]
pub struct FormulaDoc {
    #[allow(dead_code)]
    pub scroll: Handle<ScrollBox>,
    #[allow(dead_code)]
    pub list: Handle<ListBox<Msg>>,
    pub items: Vec<(FormulaField, String)>,
    pub selected: usize,
    pub expression_edit: Handle<Edit<Msg>>,
    pub error_label: Handle<Label>,
    pub doc_label: Handle<Label>,
    pub variables_grid: Handle<Grid<Msg>>,
    pub variable_names: Vec<String>,
    pub sample_inputs: BTreeMap<String, String>,
    pub result_label: Handle<Label>,
    #[allow(dead_code)]
    pub reset_button: Handle<Button<Msg>>,
    // Simulator widgets and state.
    pub class_button: Handle<Button<Msg>>,
    pub weapon_button: Handle<Button<Msg>>,
    pub armor_button: Handle<Button<Msg>>,
    pub defender_button: Handle<Button<Msg>>,
    pub level_spin: Handle<SpinEdit<Msg>>,
    pub auto_stats_check: Handle<CheckBox<Msg>>,
    pub base_stat_spins: Vec<Handle<SpinEdit<Msg>>>,
    pub rounds_spin: Handle<SpinEdit<Msg>>,
    pub seed_spin: Handle<SpinEdit<Msg>>,
    pub party_spin: Handle<SpinEdit<Msg>>,
    #[allow(dead_code)]
    pub run_button: Handle<Button<Msg>>,
    pub result_grid: Handle<Grid<Msg>>,
    pub histogram_canvas: Handle<Canvas<Msg>>,
    pub sim_error_label: Handle<Label>,
    pub attacker_class: Option<Key>,
    pub weapon: Option<Key>,
    pub armor: Option<Key>,
    pub defender: Option<Key>,
    pub level: i32,
    pub auto_stats: bool,
    pub base_stats: Stats,
    pub rounds: u32,
    pub seed: u32,
    pub party_members: u32,
    pub last_result: Option<SimResult>,
    pub last_sim_error: Option<String>,
}

/// Builds the Formulas document body into `scroll`.
pub fn build_formula_document(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    doc: DocKey,
    project: &Project,
) -> FormulaDoc {
    let items = project.formulas.items();
    let selected = items
        .iter()
        .position(|(field, _)| *field == FormulaField::Named("damage".to_owned()))
        .unwrap_or(0);

    ui.add(
        scroll,
        Label::new("Formulas and stat groups")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(CONTENT_X, 8, LIST_W, 16),
    );
    let captions: Vec<String> = items.iter().map(|(_, caption)| caption.clone()).collect();
    let list = ui.add(
        scroll,
        ListBox::new()
            .items(captions)
            .selected(selected)
            .bounds(CONTENT_X, 24, LIST_W, 380)
            .on_change({
                let doc = doc.clone();
                move |row| {
                    Msg::Formula(FormulaMsg::Select {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );

    let formula_group = ui.add(
        scroll,
        GroupBox::new("Formula").bounds(RIGHT_X, 8, RIGHT_W, FORMULA_H),
    );
    let expression_edit = ui.add(
        formula_group,
        Edit::new("").bounds(8, 4, 320, 21).on_change({
            let doc = doc.clone();
            move |text| {
                Msg::Formula(FormulaMsg::ExpressionChanged {
                    doc: doc.clone(),
                    text,
                })
            }
        }),
    );
    let error_label = ui.add(
        formula_group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(true)
            .text_color(ColorRole::ErrorText)
            .bounds(8, 27, 320, 24)
            .visible(false),
    );
    let doc_label = ui.add(
        formula_group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(8, 53, 320, 48),
    );
    let result_label = ui.add(
        formula_group,
        Label::new("Result:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(8, 104, 320, 16),
    );
    ui.add(
        formula_group,
        Label::new("Variables (edit sample values):")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(338, 2, 225, 13),
    );
    let variables_grid = ui.add(
        formula_group,
        Grid::new()
            .column(GridColumn::new("Variable").width(100).read_only())
            .column(GridColumn::new("Value").width(110))
            .row_select(false)
            .indicator(false)
            .row_height(18)
            .bounds(338, 17, 225, 99)
            .on_edit({
                let doc = doc.clone();
                move |row, _col, text| {
                    Msg::Formula(FormulaMsg::VariableEdited {
                        doc: doc.clone(),
                        row,
                        text,
                    })
                }
            }),
    );
    let reset_button = ui.add(
        formula_group,
        Button::new("Reset to default")
            .bounds(338, 118, 130, 21)
            .on_click(Msg::Formula(FormulaMsg::ResetDefault { doc: doc.clone() })),
    );

    // Initial simulator defaults: first available class, weapon, armor and fightable NPC.
    let attacker_class = first_record_key(project, "classes", |_, _| true);
    let weapon = first_record_key(project, "items", |project, record| {
        ItemStats::from_record(project, None, record).item_type == 10
    });
    let armor = first_record_key(project, "items", |project, record| {
        ItemStats::from_record(project, None, record).item_type == 12
    });
    let defender = first_record_key(project, "npcs", |project, record| {
        let npc_type = NpcStats::from_record(project, None, record).npc_type;
        (1..=5).contains(&npc_type)
    });
    let level = 10i32;
    let auto_stats = true;
    let base_stats = if let Some(key) = &attacker_class {
        ClassInfo::from_project(project, key)
            .map(|class| auto_base_stats(level, &class))
            .unwrap_or_default()
    } else {
        auto_base_stats(level, &ClassInfo::default())
    };

    let sim_group = ui.add(
        scroll,
        GroupBox::new("Simulator").bounds(RIGHT_X, SIM_Y, RIGHT_W, SIM_H),
    );
    let class_button = ui.add(
        sim_group,
        Button::new("Class: (none)")
            .bounds(8, 2, 268, 20)
            .on_click(Msg::Formula(FormulaMsg::Pick {
                doc: doc.clone(),
                pick: FormulaPick::Class,
            })),
    );
    let defender_button = ui.add(
        sim_group,
        Button::new("NPC: (none)")
            .bounds(284, 2, 268, 20)
            .on_click(Msg::Formula(FormulaMsg::Pick {
                doc: doc.clone(),
                pick: FormulaPick::Defender,
            })),
    );
    let weapon_button = ui.add(
        sim_group,
        Button::new("Weapon: (none)")
            .bounds(8, 24, 268, 20)
            .on_click(Msg::Formula(FormulaMsg::Pick {
                doc: doc.clone(),
                pick: FormulaPick::Weapon,
            })),
    );
    let armor_button = ui.add(
        sim_group,
        Button::new("Armour: (none)")
            .bounds(284, 24, 268, 20)
            .on_click(Msg::Formula(FormulaMsg::Pick {
                doc: doc.clone(),
                pick: FormulaPick::Armor,
            })),
    );
    ui.add(
        sim_group,
        Label::new("Level:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(8, 49, 34, 14),
    );
    let level_spin = ui.add(
        sim_group,
        SpinEdit::new()
            .range(0, 252)
            .value(level)
            .bounds(44, 46, 48, 21)
            .on_change({
                let doc = doc.clone();
                move |value| {
                    Msg::Formula(FormulaMsg::SimLevel {
                        doc: doc.clone(),
                        value,
                    })
                }
            }),
    );
    let auto_stats_check = ui.add(
        sim_group,
        CheckBox::new("Auto stats")
            .checked(auto_stats)
            .bounds(96, 48, 88, 17)
            .on_change({
                let doc = doc.clone();
                move |enabled| {
                    Msg::Formula(FormulaMsg::AutoStats {
                        doc: doc.clone(),
                        enabled,
                    })
                }
            }),
    );
    ui.add(
        sim_group,
        Label::new("Party:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(188, 49, 36, 14),
    );
    let party_spin = ui.add(
        sim_group,
        SpinEdit::new()
            .range(1, 10)
            .value(1)
            .bounds(226, 46, 40, 21)
            .on_change({
                let doc = doc.clone();
                move |value| {
                    Msg::Formula(FormulaMsg::SimParty {
                        doc: doc.clone(),
                        value,
                    })
                }
            }),
    );
    ui.add(
        sim_group,
        Label::new("Rounds:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(270, 49, 46, 14),
    );
    let rounds_spin = ui.add(
        sim_group,
        SpinEdit::new()
            .range(1, 500_000)
            .value(1000)
            .bounds(318, 46, 58, 21)
            .on_change({
                let doc = doc.clone();
                move |value| {
                    Msg::Formula(FormulaMsg::SimRounds {
                        doc: doc.clone(),
                        value,
                    })
                }
            }),
    );
    ui.add(
        sim_group,
        Label::new("Seed:")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(380, 49, 32, 14),
    );
    let seed_spin = ui.add(
        sim_group,
        SpinEdit::new()
            .range(0, i32::MAX)
            .value(12_345)
            .bounds(414, 46, 76, 21)
            .on_change({
                let doc = doc.clone();
                move |value| {
                    Msg::Formula(FormulaMsg::SimSeed {
                        doc: doc.clone(),
                        value,
                    })
                }
            }),
    );
    let stat_labels = ["STR", "INT", "WIS", "AGI", "CON", "CHA"];
    let mut base_stat_spins = Vec::new();
    for (index, label) in stat_labels.iter().enumerate() {
        let x = 8 + index as i32 * 72;
        ui.add(
            sim_group,
            Label::new(*label)
                .auto_size(false)
                .show_accel_char(false)
                .bounds(x, 73, 26, 14),
        );
        let spin = ui.add(
            sim_group,
            SpinEdit::new()
                .range(0, 64008)
                .value(stat_value(base_stats, index))
                .bounds(x + 26, 70, 44, 21)
                .on_change({
                    let doc = doc.clone();
                    move |value| {
                        Msg::Formula(FormulaMsg::BaseStat {
                            doc: doc.clone(),
                            index,
                            value,
                        })
                    }
                }),
        );
        base_stat_spins.push(spin);
    }
    let run_button = ui.add(
        sim_group,
        Button::new("Run")
            .bounds(496, 46, 68, 23)
            .on_click(Msg::Formula(FormulaMsg::Run { doc: doc.clone() })),
    );
    let sim_error_label = ui.add(
        sim_group,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .text_color(ColorRole::ErrorText)
            .bounds(8, 92, 552, 12)
            .visible(false),
    );
    let result_grid = ui.add(
        sim_group,
        Grid::new()
            .column(GridColumn::new("Result").width(118).read_only())
            .column(GridColumn::new("Value").width(136).read_only())
            .row_select(false)
            .indicator(false)
            .row_height(16)
            .bounds(8, 107, 278, 98),
    );
    let histogram_canvas = ui.add(
        sim_group,
        Canvas::new()
            .color(Color::rgb(0xffffff))
            .bounds(292, 107, HIST_W, HIST_H),
    );

    let mut document = FormulaDoc {
        scroll,
        list,
        items,
        selected,
        expression_edit,
        error_label,
        doc_label,
        variables_grid,
        variable_names: Vec::new(),
        sample_inputs: BTreeMap::new(),
        result_label,
        reset_button,
        class_button,
        weapon_button,
        armor_button,
        defender_button,
        level_spin,
        auto_stats_check,
        base_stat_spins,
        rounds_spin,
        seed_spin,
        party_spin,
        run_button,
        result_grid,
        histogram_canvas,
        sim_error_label,
        attacker_class,
        weapon,
        armor,
        defender,
        level,
        auto_stats,
        base_stats,
        rounds: 1000,
        seed: 12_345,
        party_members: 1,
        last_result: None,
        last_sim_error: None,
    };
    refresh_formula_doc(ui, &mut document, project);
    document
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

/// Deterministic "auto stats": distributes the 3 stat points per level among
/// the stats the class actually uses (round-robin, in stat order).
pub fn auto_base_stats(level: i32, class: &ClassInfo) -> Stats {
    let mut stats = Stats::default();
    let class_values = [
        class.stats.strength,
        class.stats.intelligence,
        class.stats.wisdom,
        class.stats.agility,
        class.stats.constitution,
        class.stats.charisma,
    ];
    let mut used: Vec<usize> = (0..6).filter(|i| class_values[*i] > 0).collect();
    if used.len() < 3 {
        used = (0..6).collect();
    }
    let points = (level.max(0) * 3) as usize;
    for point in 0..points {
        let index = used[point % used.len()];
        let value = stat_value(stats, index) + 1;
        set_stat_value(&mut stats, index, value);
    }
    stats
}

fn default_sample_text(name: &str) -> String {
    match formulas::sample_value(name) {
        Some(value) => value.to_string(),
        None => "0".to_owned(),
    }
}

fn parse_sample_value(text: &str) -> Result<FormulaValue, String> {
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("true") {
        return Ok(FormulaValue::Bool(true));
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return Ok(FormulaValue::Bool(false));
    }
    trimmed
        .parse::<f64>()
        .map(FormulaValue::Number)
        .map_err(|_| format!("`{trimmed}` is not a number or true/false"))
}

/// Refreshes the formula preview and simulator labels/results from the model.
pub fn refresh_formula_doc(ui: &mut Ui<Msg>, doc: &mut FormulaDoc, project: &Project) {
    if doc.items.is_empty() {
        doc.items = project.formulas.items();
    }
    if let Some((field, _)) = doc.items.get(doc.selected).cloned() {
        let expr = project.formulas.get(&field).unwrap_or("").to_owned();
        if ui[doc.expression_edit].text() != expr {
            ui[doc.expression_edit].set_text(expr.clone());
            ui[doc.expression_edit].select(0, 0);
        }
        let comment = project.formulas.doc(&field).unwrap_or("").to_owned();
        ui[doc.doc_label].set_caption(comment);
        match Expr::parse(&expr) {
            Err(error) => {
                doc.variable_names.clear();
                ui[doc.variables_grid].set_cells(Vec::<Vec<String>>::new());
                ui[doc.error_label].set_caption(format!("Parse error: {error}"));
                ui[doc.error_label].set_visible(true);
                ui[doc.result_label].set_caption("Result: \u{2014}");
            }
            Ok(parsed) => {
                doc.variable_names = parsed.variables();
                let cells: Vec<Vec<String>> = doc
                    .variable_names
                    .iter()
                    .map(|name| {
                        let value = doc
                            .sample_inputs
                            .entry(name.clone())
                            .or_insert_with(|| default_sample_text(name));
                        vec![name.clone(), value.clone()]
                    })
                    .collect();
                ui[doc.variables_grid].set_cells(cells);
                let mut vars = Vars::new();
                let mut sample_error = None;
                for name in &doc.variable_names {
                    let text = doc
                        .sample_inputs
                        .get(name)
                        .cloned()
                        .unwrap_or_else(|| default_sample_text(name));
                    match parse_sample_value(&text) {
                        Ok(value) => {
                            vars.insert(name.clone(), value);
                        }
                        Err(message) => {
                            sample_error = Some(format!("Sample `{name}`: {message}"));
                            break;
                        }
                    }
                }
                if let Some(message) = sample_error {
                    ui[doc.error_label].set_caption(message);
                    ui[doc.error_label].set_visible(true);
                    ui[doc.result_label].set_caption("Result: \u{2014}");
                } else {
                    let mut rng = BorlandRng::seeded(1);
                    match parsed.eval(&vars, &mut rng) {
                        Ok(value) => {
                            ui[doc.error_label].set_caption("");
                            ui[doc.error_label].set_visible(false);
                            ui[doc.result_label].set_caption(format!("Result: {value}"));
                        }
                        Err(error) => {
                            ui[doc.error_label].set_caption(format!("Evaluation error: {error}"));
                            ui[doc.error_label].set_visible(true);
                            ui[doc.result_label].set_caption("Result: \u{2014}");
                        }
                    }
                }
            }
        }
    }

    refresh_simulator_controls(ui, doc, project);
    refresh_simulator_result(ui, doc);
}

fn refresh_simulator_controls(ui: &mut Ui<Msg>, doc: &mut FormulaDoc, project: &Project) {
    let class_name = doc
        .attacker_class
        .as_ref()
        .and_then(|key| ClassInfo::from_project(project, key))
        .map(|class| display_name(&class.name, "Unnamed class"))
        .unwrap_or_else(|| "(none)".to_owned());
    ui[doc.class_button].set_caption(format!("Class: {class_name}"));
    let weapon_name = doc
        .weapon
        .as_ref()
        .and_then(|key| ItemStats::from_project(project, key))
        .map(|item| display_name(&item.name, "Unnamed item"))
        .unwrap_or_else(|| "(none)".to_owned());
    ui[doc.weapon_button].set_caption(format!("Weapon: {weapon_name}"));
    let armor_name = doc
        .armor
        .as_ref()
        .and_then(|key| ItemStats::from_project(project, key))
        .map(|item| display_name(&item.name, "Unnamed item"))
        .unwrap_or_else(|| "(none)".to_owned());
    ui[doc.armor_button].set_caption(format!("Armour: {armor_name}"));
    let defender_name = doc
        .defender
        .as_ref()
        .and_then(|key| NpcStats::from_project(project, key))
        .map(|npc| display_name(&npc.name, "Unnamed NPC"))
        .unwrap_or_else(|| "(none)".to_owned());
    ui[doc.defender_button].set_caption(format!("NPC: {defender_name}"));

    if doc.auto_stats {
        let class = doc
            .attacker_class
            .as_ref()
            .and_then(|key| ClassInfo::from_project(project, key))
            .unwrap_or_default();
        doc.base_stats = auto_base_stats(doc.level, &class);
    }
    if ui[doc.level_spin].get_value() != doc.level {
        ui[doc.level_spin].set_value(doc.level);
    }
    if ui[doc.auto_stats_check].is_checked() != doc.auto_stats {
        ui[doc.auto_stats_check].set_checked(doc.auto_stats);
    }
    for (index, spin) in doc.base_stat_spins.iter().enumerate() {
        let value = stat_value(doc.base_stats, index);
        if ui[*spin].get_value() != value {
            ui[*spin].set_value(value);
        }
        ui[*spin].set_enabled(!doc.auto_stats);
    }
    let rounds = doc.rounds.min(i32::MAX as u32) as i32;
    if ui[doc.rounds_spin].get_value() != rounds {
        ui[doc.rounds_spin].set_value(rounds);
    }
    let seed = doc.seed.min(i32::MAX as u32) as i32;
    if ui[doc.seed_spin].get_value() != seed {
        ui[doc.seed_spin].set_value(seed);
    }
    let party = doc.party_members.min(10) as i32;
    if ui[doc.party_spin].get_value() != party {
        ui[doc.party_spin].set_value(party);
    }
}

fn display_name(name: &str, fallback: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn refresh_simulator_result(ui: &mut Ui<Msg>, doc: &FormulaDoc) {
    if let Some(error) = &doc.last_sim_error {
        ui[doc.sim_error_label].set_caption(error.clone());
        ui[doc.sim_error_label].set_visible(true);
    } else {
        ui[doc.sim_error_label].set_caption("");
        ui[doc.sim_error_label].set_visible(false);
    }
    let Some(result) = &doc.last_result else {
        ui[doc.result_grid].set_cells(Vec::<Vec<String>>::new());
        draw_histogram(ui, doc.histogram_canvas, None);
        return;
    };
    let time = match result.time_to_kill_ms {
        Some(ms) => format!("{:.2} s", ms / 1000.0),
        None => "never".to_owned(),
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
            "Hits / time to kill".to_owned(),
            format!("{:.2} hits; {time}", result.expected_hits),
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
    ui[doc.result_grid].set_cells(rows);
    draw_histogram(ui, doc.histogram_canvas, Some(&result.histogram));
}

fn draw_histogram(
    ui: &mut Ui<Msg>,
    canvas: Handle<Canvas<Msg>>,
    histogram: Option<&BTreeMap<i32, u32>>,
) {
    let entries: Vec<(i32, u32)> = histogram
        .map(|histogram| {
            histogram
                .iter()
                .map(|(damage, count)| (*damage, *count))
                .collect()
        })
        .unwrap_or_default();
    ui[canvas].draw(move |d| {
        d.fill_rect(Rect::new(0, 0, HIST_W, HIST_H), Color::rgb(0xffffff));
        d.frame_rect(Rect::new(0, 0, HIST_W, HIST_H), Color::rgb(0x808080));
        d.text(
            Point::new(6, 4),
            "Damage histogram (attacks; 0 = miss)",
            Color::rgb(0x222222),
        );
        if entries.is_empty() {
            d.text(
                Point::new(12, 80),
                "Run the simulator to draw the histogram",
                Color::rgb(0x666666),
            );
            return;
        }
        let left = 12i32;
        let right = HIST_W - 8;
        let top = 16i32;
        let bottom = HIST_H - 18;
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

impl App {
    pub(crate) fn handle_formula_message(&mut self, ui: &mut Ui<Msg>, message: FormulaMsg) {
        match message {
            FormulaMsg::Select { doc, row } => {
                if let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                {
                    if row < formula_doc.items.len() {
                        formula_doc.selected = row;
                        ui[formula_doc.list].select(Some(row));
                    }
                    if let Some(open) = self.open.as_ref() {
                        refresh_formula_doc(ui, formula_doc, &open.project);
                    }
                }
            }
            FormulaMsg::ExpressionChanged { doc, text } => {
                let spec = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_ref())
                    .and_then(|formula_doc| formula_doc.items.get(formula_doc.selected).cloned());
                let Some((field, _)) = spec else {
                    return;
                };
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(old) = open.project.formulas.get(&field).map(str::to_owned) else {
                    return;
                };
                if old == text {
                    return;
                }
                let command = eostudio_core::edit::Command::SetFormula {
                    field,
                    old,
                    new: text,
                };
                match self.execute_command(ui, &doc, command, true) {
                    Ok(()) => self.refresh_formula_document(ui, &doc),
                    Err(error) => status::set_message(ui, self.status, error),
                }
            }
            FormulaMsg::ResetDefault { doc } => {
                let spec = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_ref())
                    .and_then(|formula_doc| formula_doc.items.get(formula_doc.selected).cloned());
                let Some((field, _)) = spec else {
                    return;
                };
                let Some(default) = formulas::Formulas::default_expr(&field) else {
                    return;
                };
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let Some(old) = open.project.formulas.get(&field).map(str::to_owned) else {
                    return;
                };
                if old != default {
                    let command = eostudio_core::edit::Command::SetFormula {
                        field,
                        old,
                        new: default,
                    };
                    match self.execute_command(ui, &doc, command, false) {
                        Ok(()) => self.refresh_formula_document(ui, &doc),
                        Err(error) => status::set_message(ui, self.status, error),
                    }
                } else {
                    self.refresh_formula_document(ui, &doc);
                }
            }
            FormulaMsg::VariableEdited { doc, row, text } => {
                if let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                    && let Some(name) = formula_doc.variable_names.get(row).cloned()
                {
                    formula_doc.sample_inputs.insert(name, text);
                    if let Some(open) = self.open.as_ref() {
                        refresh_formula_doc(ui, formula_doc, &open.project);
                    }
                }
            }
            FormulaMsg::Pick { doc, pick } => {
                self.open_formula_picker(ui, &doc, pick);
            }
            FormulaMsg::Picked { doc, pick, key } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let project = &open.project;
                let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                else {
                    return;
                };
                match pick {
                    FormulaPick::Class => {
                        formula_doc.attacker_class = key;
                        if formula_doc.auto_stats {
                            let class = formula_doc
                                .attacker_class
                                .as_ref()
                                .and_then(|key| ClassInfo::from_project(project, key))
                                .unwrap_or_default();
                            formula_doc.base_stats = auto_base_stats(formula_doc.level, &class);
                        }
                    }
                    FormulaPick::Weapon => formula_doc.weapon = key,
                    FormulaPick::Armor => formula_doc.armor = key,
                    FormulaPick::Defender => formula_doc.defender = key,
                }
                refresh_formula_doc(ui, formula_doc, project);
            }
            FormulaMsg::SimLevel { doc, value } => {
                if let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                {
                    formula_doc.level = value;
                    if let Some(open) = self.open.as_ref() {
                        refresh_formula_doc(ui, formula_doc, &open.project);
                    }
                }
            }
            FormulaMsg::AutoStats { doc, enabled } => {
                if let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                {
                    formula_doc.auto_stats = enabled;
                    if let Some(open) = self.open.as_ref() {
                        refresh_formula_doc(ui, formula_doc, &open.project);
                    }
                }
            }
            FormulaMsg::BaseStat { doc, index, value } => {
                if let Some(formula_doc) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.formula.as_mut())
                {
                    if index < 6 {
                        set_stat_value(&mut formula_doc.base_stats, index, value);
                        formula_doc.auto_stats = false;
                    }
                    if let Some(open) = self.open.as_ref() {
                        refresh_formula_doc(ui, formula_doc, &open.project);
                    }
                }
            }
            FormulaMsg::SimRounds { doc, value } => {
                self.update_formula_doc(ui, &doc, |formula_doc| {
                    formula_doc.rounds = value.max(1) as u32;
                });
            }
            FormulaMsg::SimSeed { doc, value } => {
                self.update_formula_doc(ui, &doc, |formula_doc| {
                    formula_doc.seed = value.max(0) as u32;
                });
            }
            FormulaMsg::SimParty { doc, value } => {
                self.update_formula_doc(ui, &doc, |formula_doc| {
                    formula_doc.party_members = value.clamp(1, 10) as u32;
                });
            }
            FormulaMsg::Run { doc } => {
                self.run_formula_simulator(ui, &doc);
            }
        }
    }

    fn refresh_formula_document(&mut self, ui: &mut Ui<Msg>, doc: &DocKey) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
        else {
            return;
        };
        let Some(formula_doc) = document.formula.as_mut() else {
            return;
        };
        refresh_formula_doc(ui, formula_doc, &open.project);
    }

    fn update_formula_doc(
        &mut self,
        ui: &mut Ui<Msg>,
        doc: &DocKey,
        update: impl FnOnce(&mut FormulaDoc),
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(document) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
        else {
            return;
        };
        let Some(formula_doc) = document.formula.as_mut() else {
            return;
        };
        update(formula_doc);
        refresh_formula_doc(ui, formula_doc, &open.project);
    }

    fn open_formula_picker(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, pick: FormulaPick) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(document) = self.documents.iter().find(|document| &document.key == doc) else {
            return;
        };
        let Some(formula_doc) = document.formula.as_ref() else {
            return;
        };
        let (button, table, current) = match pick {
            FormulaPick::Class => (
                formula_doc.class_button,
                "classes",
                formula_doc.attacker_class.clone(),
            ),
            FormulaPick::Weapon => (
                formula_doc.weapon_button,
                "items",
                formula_doc.weapon.clone(),
            ),
            FormulaPick::Armor => (formula_doc.armor_button, "items", formula_doc.armor.clone()),
            FormulaPick::Defender => (
                formula_doc.defender_button,
                "npcs",
                formula_doc.defender.clone(),
            ),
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
            doc.clone(),
            pick,
            table,
            current.as_ref(),
            anchor,
            None,
        );
    }

    fn run_formula_simulator(&mut self, ui: &mut Ui<Msg>, doc: &DocKey) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = &open.project;
        let Some(formula_doc) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.formula.as_mut())
        else {
            return;
        };
        let outcome: Result<SimResult, String> = (|| {
            let class_key = formula_doc
                .attacker_class
                .as_ref()
                .ok_or_else(|| "Pick an attacker class".to_owned())?;
            let class = ClassInfo::from_project(project, class_key)
                .ok_or_else(|| "The attacker class record is missing".to_owned())?;
            let mut equipment = Vec::new();
            if let Some(key) = &formula_doc.weapon
                && let Some(item) = ItemStats::from_project(project, key)
            {
                equipment.push(item);
            }
            if let Some(key) = &formula_doc.armor
                && let Some(item) = ItemStats::from_project(project, key)
            {
                equipment.push(item);
            }
            let character = Character::build(
                &project.formulas,
                CharacterInput {
                    class,
                    level: formula_doc.level,
                    base_stats: formula_doc.base_stats,
                    equipment,
                    direction: 0,
                    ..CharacterInput::default()
                },
            )
            .map_err(|error| error.to_string())?;
            let npc_key = formula_doc
                .defender
                .as_ref()
                .ok_or_else(|| "Pick a defender NPC".to_owned())?;
            let npc = NpcStats::from_project(project, npc_key)
                .ok_or_else(|| "The defender NPC record is missing".to_owned())?;
            let mut npc = npc;
            // The worked example's default: face away from the attacker unless
            // the target is at full HP, so the first-hit bonus is shown clearly.
            npc.facing = 1;
            combat::simulate_player_melee(
                &project.formulas,
                &character,
                &npc,
                formula_doc.rounds,
                formula_doc.seed,
                &SimOptions {
                    party_members: formula_doc.party_members,
                },
            )
            .map_err(|error| error.to_string())
        })();
        match outcome {
            Ok(result) => {
                formula_doc.last_result = Some(result);
                formula_doc.last_sim_error = None;
            }
            Err(error) => {
                formula_doc.last_sim_error = Some(error);
            }
        }
        refresh_formula_doc(ui, formula_doc, project);
    }
}
