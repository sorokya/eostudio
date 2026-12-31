//! Read-only class derived-stat curve tab (M5 D).
//!
//! The class schema is found by roles (`stat_group` and `stats.*`), never by
//! table or field names (DESIGN.md D37). For each level the curve evaluates the
//! project's `formulas.toml` through [`Character::build`], using the class's
//! bonus stats plus a stat-point allocation:
//!
//! - **Unspent**: no stat points are spent (only the class's own stat bonus).
//! - **Even (main stats)**: 3 points per level from level 2 onward, assigned
//!   round-robin to the stats its stat group's formulas read — the auto stats
//!   rule (`docs/combat.md` §1.7).
//!
//! The four class-derived values come from the stat group's `damage`,
//! `accuracy`, `evade` and `armor` expressions; `hp`, `tp` and `sp` come from
//! the named formulas when the project defines them. The chart is drawn on a
//! bevel [`Canvas`] with a left axis for the derived stats and a right axis for
//! HP/TP/SP; the hover readout is a label below the chart so it can never
//! overlap the axis labels.

use std::cell::{Cell, RefCell};

use bevel::{Canvas, Color, ComboBox, ComboStyle, Drawing, Handle, Label, Point, Rect, Ui};
use eostudio_core::combat::{Character, CharacterInput, ClassInfo, Stats};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{Role, Schema, Stat};

use crate::app_colors::AppColors;
use crate::documents::DocKey;
use crate::msg::{Msg, PreviewMsg};

const ALLOCATION_LABELS: [&str; 2] = ["Unspent", "Even (main stats)"];
const LEFT_MARGIN: i32 = 54;
const RIGHT_MARGIN: i32 = 64;
const PLOT_TOP: i32 = 36;
const PLOT_BOTTOM_MARGIN: i32 = 18;
const INITIAL_CANVAS_WIDTH: i32 = 600;
const INITIAL_CANVAS_HEIGHT: i32 = 260;

/// Which default stat-point allocation the curve assumes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CurveAllocation {
    Unspent,
    #[default]
    Even,
}

impl CurveAllocation {
    pub fn from_row(row: usize) -> Self {
        match row {
            0 => Self::Unspent,
            _ => Self::Even,
        }
    }

    pub fn row(self) -> usize {
        match self {
            Self::Unspent => 0,
            Self::Even => 1,
        }
    }
}

/// One evaluated level point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CurvePoint {
    pub level: i32,
    pub damage: i32,
    pub accuracy: i32,
    pub evade: i32,
    pub armor: i32,
    pub hp: Option<i32>,
    pub tp: Option<i32>,
    pub sp: Option<i32>,
}

/// The evaluated curve for one class and allocation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CurveSeries {
    pub max_level: i32,
    pub points: Vec<CurvePoint>,
    pub main_stats: Vec<Stat>,
    pub show_hp: bool,
    pub show_tp: bool,
    pub show_sp: bool,
    pub error: Option<String>,
}

impl CurveSeries {
    pub fn point(&self, level: i32) -> Option<&CurvePoint> {
        if level < 1 || level > self.max_level {
            return None;
        }
        self.points.get((level - 1) as usize)
    }
}

/// The state and widgets of the Stat Curve tab.
#[derive(Debug, Clone)]
pub struct StatCurve {
    pub allocation_combo: Handle<ComboBox<Msg>>,
    pub allocation_label: Handle<Label>,
    pub canvas: Handle<Canvas<Msg>>,
    pub readout_label: Handle<Label>,
    pub allocation: Cell<CurveAllocation>,
    pub hover_level: Cell<Option<i32>>,
    pub series: RefCell<CurveSeries>,
    pub canvas_width: Cell<i32>,
    pub canvas_height: Cell<i32>,
}

/// Whether this schema describes a class-like record: it selects a stat group
/// and carries class stats through roles.
pub fn is_class_curve_schema(schema: &Schema) -> bool {
    let has_group = schema
        .fields
        .iter()
        .any(|field| field.role(&Role::StatGroup));
    let has_stat = schema
        .fields
        .iter()
        .any(|field| field.roles.iter().any(|role| matches!(role, Role::Stat(_))));
    has_group && has_stat
}

fn int_field_value(schema: &Schema, record: &Record, field_name: &str) -> i32 {
    match record.get(field_name) {
        Some(Value::Int(value)) => (*value).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        Some(Value::Bool(value)) => i32::from(*value),
        Some(Value::Enum(variant)) => {
            let Some(field) = schema.fields.iter().find(|field| field.name == field_name) else {
                return 0;
            };
            let eostudio_core::schema::FieldType::Enum { name } = &field.ty else {
                return 0;
            };
            schema
                .enum_def(name)
                .and_then(|definition| definition.value(variant))
                .unwrap_or(0) as i32
        }
        _ => 0,
    }
}

fn record_stat(schema: &Schema, record: &Record, wanted: Stat) -> i32 {
    let Some(field) = schema.fields.iter().find(|field| {
        field
            .roles_for(record)
            .iter()
            .any(|role| matches!(role, Role::Stat(stat) if *stat == wanted))
    }) else {
        return 0;
    };
    int_field_value(schema, record, &field.name)
}

fn class_info_from_roles(project: &Project, table: &str, record: &Record) -> Option<ClassInfo> {
    let schema = project.schema(table)?;
    let name = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .and_then(|field| match record.get(&field.name) {
            Some(Value::Str(name)) => Some(name.clone()),
            _ => None,
        })
        .unwrap_or_default();
    let stat_group_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::StatGroup))?;
    let stat_group = int_field_value(schema, record, &stat_group_field.name);
    let stats = Stats::new(
        record_stat(schema, record, Stat::Str),
        record_stat(schema, record, Stat::Intl),
        record_stat(schema, record, Stat::Wis),
        record_stat(schema, record, Stat::Agi),
        record_stat(schema, record, Stat::Con),
        record_stat(schema, record, Stat::Cha),
    );
    Some(ClassInfo {
        key: None,
        name,
        parent_type: 0,
        stat_group,
        stats,
    })
}

fn all_stats() -> Vec<Stat> {
    vec![
        Stat::Str,
        Stat::Intl,
        Stat::Wis,
        Stat::Agi,
        Stat::Con,
        Stat::Cha,
    ]
}

/// The stats each stat group's class-derived formulas raise, in the
/// round-robin order documented for the auto stats rule (`docs/combat.md`
/// §1.7): 0 (Melee), 1 (Rogue) and 3 (Archer) raise STR/AGI/CON, 2 (Magic)
/// raises INT/WIS/AGI/CON, and any other group (Peasant/unknown) spreads over
/// all six stats.
fn main_stats_for_group(stat_group: i32) -> Vec<Stat> {
    match stat_group {
        0 | 1 | 3 => vec![Stat::Str, Stat::Agi, Stat::Con],
        2 => vec![Stat::Intl, Stat::Wis, Stat::Agi, Stat::Con],
        _ => all_stats(),
    }
}

fn add_to_stat(stats: &mut Stats, stat: Stat) {
    match stat {
        Stat::Str => stats.strength += 1,
        Stat::Intl => stats.intelligence += 1,
        Stat::Wis => stats.wisdom += 1,
        Stat::Agi => stats.agility += 1,
        Stat::Con => stats.constitution += 1,
        Stat::Cha => stats.charisma += 1,
    }
}

/// Computes the curve for the record at `(table, key)`.
pub fn compute_curve(
    project: &Project,
    table: &str,
    key: &Key,
    allocation: CurveAllocation,
) -> CurveSeries {
    let Some(record) = project
        .tables
        .get(table)
        .and_then(|records| records.get(key))
    else {
        return CurveSeries {
            error: Some("The class record is missing".to_owned()),
            ..CurveSeries::default()
        };
    };
    let Some(class) = class_info_from_roles(project, table, record) else {
        return CurveSeries {
            error: Some("No stat group or stats fields in this schema".to_owned()),
            ..CurveSeries::default()
        };
    };
    let max_level = project.formulas.max_level.max(1);
    let main_stats = main_stats_for_group(class.stat_group);
    let show_hp = project.formulas.formulas.contains_key("hp");
    let show_tp = project.formulas.formulas.contains_key("tp");
    let show_sp = project.formulas.formulas.contains_key("sp");
    let mut series = CurveSeries {
        max_level,
        points: Vec::with_capacity(max_level as usize),
        main_stats: main_stats.clone(),
        show_hp,
        show_tp,
        show_sp,
        error: None,
    };
    for level in 1..=max_level {
        let mut base_stats = Stats::default();
        if allocation == CurveAllocation::Even {
            // Each level from 2 grants 3 stat points (docs/combat.md §1.7;
            // `../eo-verity/server/src/game/Players.cpp:1457-1478`).
            let points = 3 * (level - 1).max(0);
            for index in 0..points {
                let stat = main_stats[index as usize % main_stats.len().max(1)];
                add_to_stat(&mut base_stats, stat);
            }
        }
        let input = CharacterInput {
            class: class.clone(),
            level,
            base_stats,
            base_hp: 10,
            base_tp: 10,
            base_sp: 20,
            ..CharacterInput::default()
        };
        match Character::build(&project.formulas, input) {
            Ok(character) => series.points.push(CurvePoint {
                level,
                damage: character.class_damage,
                accuracy: character.class_accuracy,
                evade: character.class_evasion,
                armor: character.class_armor,
                hp: show_hp.then_some(character.max_hp),
                tp: show_tp.then_some(character.max_tp),
                sp: show_sp.then_some(character.max_sp),
            }),
            Err(error) => {
                series.error = Some(format!("Formula evaluation failed: {error}"));
                series.points.clear();
                break;
            }
        }
    }
    series
}

/// Builds the Stat Curve tab content inside the page container.
pub fn build_curve_tab(
    ui: &mut Ui<Msg>,
    parent: Handle<bevel::Panel>,
    doc_key: &DocKey,
    table: &str,
    key: &Key,
    project: &Project,
) -> StatCurve {
    ui.add(
        parent,
        Label::new("Stat Points:")
            .show_accel_char(false)
            .bounds(8, 8, 72, 14),
    );
    let allocation = CurveAllocation::default();
    let combo = ui.add(
        parent,
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(ALLOCATION_LABELS)
            .with_selected(allocation.row())
            .with_hint("Stat points assumed for the curve")
            .bounds(84, 4, 190, 21)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Preview(PreviewMsg::CurveAllocation {
                        doc: doc.clone(),
                        row: row.unwrap_or(1),
                    })
                }
            }),
    );
    let allocation_label = ui.add(
        parent,
        Label::new("")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(286, 8, 300, 14),
    );
    let mouse_doc = doc_key.clone();
    let canvas = ui.add(
        parent,
        Canvas::new()
            .color(AppColors::from_scheme(ui.scheme()).curve_background)
            .bounds(8, 32, INITIAL_CANVAS_WIDTH, INITIAL_CANVAS_HEIGHT)
            .on_mouse(move |event| {
                let doc = mouse_doc.clone();
                match event.kind {
                    bevel::MouseKind::Leave => {
                        Some(Msg::Preview(PreviewMsg::CurveHover { doc, x: None }))
                    }
                    bevel::MouseKind::Move
                    | bevel::MouseKind::Enter
                    | bevel::MouseKind::Down(_) => Some(Msg::Preview(PreviewMsg::CurveHover {
                        doc,
                        x: Some(event.position.x),
                    })),
                    _ => None,
                }
            }),
    );
    let readout_label = ui.add(
        parent,
        Label::new("")
            .show_accel_char(false)
            .bounds(8, 316, INITIAL_CANVAS_WIDTH, 16),
    );
    let curve = StatCurve {
        allocation_combo: combo,
        allocation_label,
        canvas,
        readout_label,
        allocation: Cell::new(allocation),
        hover_level: Cell::new(None),
        series: RefCell::new(CurveSeries::default()),
        canvas_width: Cell::new(INITIAL_CANVAS_WIDTH),
        canvas_height: Cell::new(INITIAL_CANVAS_HEIGHT),
    };
    refresh_curve(ui, &curve, table, key, project);
    curve
}

/// Positions the curve tab controls and chart inside the page container.
pub fn layout_curve_tab(
    ui: &mut Ui<Msg>,
    curve: &StatCurve,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) {
    let width = width.max(260);
    let height = height.max(140);
    ui[curve.allocation_combo].set_bounds(x + 84, y + 4, 190, 21);
    let alloc_x = x + 286;
    ui[curve.allocation_label].set_bounds(alloc_x, y + 8, (width - alloc_x + x - 8).max(80), 14);
    let canvas_y = y + 32;
    let readout_h = 18;
    let canvas_h = (height - 32 - readout_h - 6).max(80);
    let canvas_w = (width - 16).max(160);
    ui[curve.canvas].set_bounds(x + 8, canvas_y, canvas_w, canvas_h);
    ui[curve.readout_label].set_bounds(x + 8, canvas_y + canvas_h + 3, canvas_w, readout_h);
    let previous = (curve.canvas_width.get(), curve.canvas_height.get());
    curve.canvas_width.set(canvas_w);
    curve.canvas_height.set(canvas_h);
    if previous != (canvas_w, canvas_h) {
        redraw(ui, curve);
    }
}

/// Recomputes the series from the project model and redraws the chart.
pub fn refresh_curve(
    ui: &mut Ui<Msg>,
    curve: &StatCurve,
    table: &str,
    key: &Key,
    project: &Project,
) {
    let series = compute_curve(project, table, key, curve.allocation.get());
    let note = allocation_note(&series, curve.allocation.get());
    ui[curve.allocation_label].set_caption(note);
    *curve.series.borrow_mut() = series;
    let hover = curve.hover_level.get();
    if let Some(level) = hover {
        let max_level = curve.series.borrow().max_level;
        if level > max_level {
            curve.hover_level.set(Some(max_level.max(1)));
        }
    }
    redraw(ui, curve);
    update_readout(ui, curve);
}

/// Changes the assumed stat-point allocation and recomputes the curve.
pub fn set_allocation(
    ui: &mut Ui<Msg>,
    curve: &StatCurve,
    table: &str,
    key: &Key,
    project: &Project,
    row: usize,
) {
    let allocation = CurveAllocation::from_row(row);
    curve.allocation.set(allocation);
    if ui[curve.allocation_combo].selected() != Some(allocation.row()) {
        ui[curve.allocation_combo].set_selected(Some(allocation.row()));
    }
    refresh_curve(ui, curve, table, key, project);
}

/// Updates the hovered level from a canvas-local x position and redraws.
pub fn set_hover_x(ui: &mut Ui<Msg>, curve: &StatCurve, x: Option<i32>) {
    let width = curve.canvas_width.get();
    let plot_left = LEFT_MARGIN;
    let plot_right = (width - RIGHT_MARGIN).max(plot_left + 20);
    let next = x.and_then(|x| {
        if !(plot_left..=plot_right).contains(&x) {
            return None;
        }
        let max_level = curve.series.borrow().max_level.max(1);
        let fraction = f64::from(x - plot_left) / f64::from((plot_right - plot_left).max(1));
        let level = 1 + (fraction * f64::from(max_level - 1)).round() as i32;
        Some(level.clamp(1, max_level))
    });
    if curve.hover_level.get() != next {
        curve.hover_level.set(next);
        redraw(ui, curve);
        update_readout(ui, curve);
    }
}

/// Handles the curve's preview messages; returns whether it consumed one.
pub fn handle_preview_message(
    ui: &mut Ui<Msg>,
    curve: &StatCurve,
    table: &str,
    key: &Key,
    project: &Project,
    message: &PreviewMsg,
) -> bool {
    match message {
        PreviewMsg::CurveAllocation { row, .. } => {
            set_allocation(ui, curve, table, key, project, *row);
            true
        }
        PreviewMsg::CurveHover { x, .. } => {
            set_hover_x(ui, curve, *x);
            true
        }
        _ => false,
    }
}

fn update_readout(ui: &mut Ui<Msg>, curve: &StatCurve) {
    let series = curve.series.borrow();
    let caption = if let Some(error) = &series.error {
        error.clone()
    } else if let Some(level) = curve.hover_level.get()
        && let Some(point) = series.point(level)
    {
        let mut out = format!(
            "Lv {level}: Dmg {}  Acc {}  Eva {}  Arm {}",
            point.damage, point.accuracy, point.evade, point.armor
        );
        if let Some(hp) = point.hp {
            out.push_str(&format!("  |  HP {hp}"));
        }
        if let Some(tp) = point.tp {
            out.push_str(&format!("  TP {tp}"));
        }
        if let Some(sp) = point.sp {
            out.push_str(&format!("  SP {sp}"));
        }
        out
    } else {
        "Hover the chart for a level readout.".to_owned()
    };
    if ui[curve.readout_label].caption() != caption {
        ui[curve.readout_label].set_caption(caption);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Series {
    Damage,
    Accuracy,
    Evade,
    Armor,
    Hp,
    Tp,
    Sp,
}

impl Series {
    const DERIVED: [Self; 4] = [Self::Damage, Self::Accuracy, Self::Evade, Self::Armor];
    const RESOURCES: [Self; 3] = [Self::Hp, Self::Tp, Self::Sp];

    fn label(self) -> &'static str {
        match self {
            Self::Damage => "Dmg",
            Self::Accuracy => "Acc",
            Self::Evade => "Eva",
            Self::Armor => "Arm",
            Self::Hp => "HP",
            Self::Tp => "TP",
            Self::Sp => "SP",
        }
    }

    fn color(self, colors: &AppColors) -> Color {
        match self {
            Self::Damage => colors.curve_damage,
            Self::Accuracy => colors.curve_accuracy,
            Self::Evade => colors.curve_evade,
            Self::Armor => colors.curve_armor,
            Self::Hp => colors.curve_hp,
            Self::Tp => colors.curve_tp,
            Self::Sp => colors.curve_sp,
        }
    }

    fn is_resource(self) -> bool {
        Self::RESOURCES.contains(&self)
    }

    fn value(self, point: &CurvePoint) -> Option<i32> {
        match self {
            Self::Damage => Some(point.damage),
            Self::Accuracy => Some(point.accuracy),
            Self::Evade => Some(point.evade),
            Self::Armor => Some(point.armor),
            Self::Hp => point.hp,
            Self::Tp => point.tp,
            Self::Sp => point.sp,
        }
    }
}

fn stat_short(stat: Stat) -> &'static str {
    match stat {
        Stat::Str => "STR",
        Stat::Intl => "INT",
        Stat::Wis => "WIS",
        Stat::Agi => "AGI",
        Stat::Con => "CON",
        Stat::Cha => "CHA",
    }
}

fn visible_series(series: &CurveSeries) -> Vec<Series> {
    let mut out = Series::DERIVED.to_vec();
    if series.show_hp {
        out.push(Series::Hp);
    }
    if series.show_tp {
        out.push(Series::Tp);
    }
    if series.show_sp {
        out.push(Series::Sp);
    }
    out
}

fn allocation_note(series: &CurveSeries, allocation: CurveAllocation) -> String {
    match allocation {
        CurveAllocation::Unspent => "Unspent: no stat points spent".to_owned(),
        CurveAllocation::Even => {
            let names: Vec<&str> = series
                .main_stats
                .iter()
                .map(|stat| stat_short(*stat))
                .collect();
            format!("Even: 3 pts/lvl into {}", names.join(", "))
        }
    }
}

fn nice_max(max: i32) -> i32 {
    if max <= 1 {
        return 1;
    }
    let value = f64::from(max);
    let base = 10f64.powf(value.log10().floor());
    let normalized = value / base;
    let nice = if normalized <= 1.0 {
        1.0
    } else if normalized <= 2.0 {
        2.0
    } else if normalized <= 5.0 {
        5.0
    } else {
        10.0
    };
    (nice * base).ceil() as i32
}

fn plot_x(level: i32, max_level: i32, left: i32, right: i32) -> i32 {
    if max_level <= 1 {
        return left;
    }
    let fraction = f64::from(level - 1) / f64::from(max_level - 1);
    left + (fraction * f64::from(right - left)).round() as i32
}

fn plot_y(value: i32, max: i32, top: i32, bottom: i32) -> i32 {
    let fraction = if max <= 0 {
        0.0
    } else {
        (value as f64 / max as f64).clamp(0.0, 1.0)
    };
    bottom - (fraction * f64::from(bottom - top)).round() as i32
}

fn parseable_max(series: &CurveSeries, kinds: &[Series]) -> i32 {
    let max = kinds
        .iter()
        .flat_map(|kind| {
            series
                .points
                .iter()
                .filter_map(move |point| kind.value(point))
        })
        .max()
        .unwrap_or(1);
    nice_max(max)
}

fn format_axis_value(value: f64, max: i32) -> String {
    if max < 10 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_axes(
    d: &mut Drawing,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
    left_max: i32,
    right_max: i32,
    show_right: bool,
    max_level: i32,
    colors: &AppColors,
) {
    let axis = colors.curve_axis;
    let grid = colors.curve_grid;
    let label_color = colors.curve_label;
    d.line(Point::new(left, top), Point::new(left, bottom), axis);
    d.line(Point::new(right, top), Point::new(right, bottom), axis);
    d.line(Point::new(left, bottom), Point::new(right, bottom), axis);
    for step in 0..=4 {
        let fraction = step as f64 / 4.0;
        let y = bottom - (fraction * f64::from(bottom - top)).round() as i32;
        if step > 0 {
            d.line(Point::new(left, y), Point::new(right, y), grid);
        }
        let left_text = format_axis_value(f64::from(left_max) * fraction, left_max);
        let lx = (left - 8 - left_text.len() as i32 * 7).max(2);
        d.text(Point::new(lx, y - 6), left_text, label_color);
        if show_right {
            let right_text = format_axis_value(f64::from(right_max) * fraction, right_max);
            d.text(Point::new(right + 6, y - 6), right_text, label_color);
        }
    }
    let mut ticks = vec![1];
    for candidate in [100, 200] {
        if candidate < max_level {
            ticks.push(candidate);
        }
    }
    if max_level > 1 {
        ticks.push(max_level);
    }
    for &level in &ticks {
        let x = plot_x(level, max_level, left, right);
        if level != 1 && level != max_level {
            d.line(Point::new(x, top), Point::new(x, bottom), grid);
        }
        let label = level.to_string();
        let width = label.len() as i32 * 7;
        let tx = if level == max_level {
            x - width - 1
        } else if level == 1 {
            x + 1
        } else {
            x - width / 2
        };
        d.text(Point::new(tx, bottom + 4), label, label_color);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_plot(
    d: &mut Drawing,
    series: &CurveSeries,
    kinds: &[Series],
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
    left_max: i32,
    right_max: i32,
    hover: Option<i32>,
    colors: &AppColors,
) {
    for &kind in kinds {
        let max = if kind.is_resource() {
            right_max
        } else {
            left_max
        };
        let mut previous: Option<(i32, i32)> = None;
        for point in &series.points {
            let Some(value) = kind.value(point) else {
                previous = None;
                continue;
            };
            let x = plot_x(point.level, series.max_level, left, right);
            let y = plot_y(value, max, top, bottom);
            if let Some((px, py)) = previous {
                d.line(Point::new(px, py), Point::new(x, y), kind.color(colors));
            }
            previous = Some((x, y));
        }
    }
    if let Some(level) = hover {
        let x = plot_x(level, series.max_level, left, right);
        d.line(
            Point::new(x, top),
            Point::new(x, bottom),
            colors.curve_hover,
        );
        for &kind in kinds {
            let Some(value) = series.point(level).and_then(|point| kind.value(point)) else {
                continue;
            };
            let max = if kind.is_resource() {
                right_max
            } else {
                left_max
            };
            let y = plot_y(value, max, top, bottom);
            d.fill_rect(Rect::new(x - 1, y - 1, 3, 3), kind.color(colors));
        }
    }
}

fn draw_canvas(
    d: &mut Drawing,
    series: &CurveSeries,
    width: i32,
    height: i32,
    hover: Option<i32>,
    colors: &AppColors,
) {
    let width = width.max(120);
    let height = height.max(80);
    d.fill_rect(Rect::new(0, 0, width, height), colors.curve_background);
    let kinds = visible_series(series);
    let mut legend_x = 8;
    for &kind in &kinds {
        d.fill_rect(Rect::new(legend_x, 7, 8, 6), kind.color(colors));
        d.text(
            Point::new(legend_x + 10, 4),
            kind.label(),
            colors.curve_title,
        );
        legend_x += 18 + kind.label().len() as i32 * 7 + 6;
    }
    if let Some(error) = &series.error {
        d.text(
            Point::new(8, height / 2 - 6),
            error.clone(),
            colors.curve_error,
        );
        return;
    }
    let left = LEFT_MARGIN;
    let right = (width - RIGHT_MARGIN).max(left + 20);
    let top = PLOT_TOP;
    let bottom = (height - PLOT_BOTTOM_MARGIN).max(top + 20);
    let derived_kinds: Vec<Series> = kinds
        .iter()
        .copied()
        .filter(|kind| !kind.is_resource())
        .collect();
    let resource_kinds: Vec<Series> = kinds
        .iter()
        .copied()
        .filter(|kind| kind.is_resource())
        .collect();
    let left_max = parseable_max(series, &derived_kinds);
    let right_max = if resource_kinds.is_empty() {
        1
    } else {
        parseable_max(series, &resource_kinds)
    };
    let show_right = !resource_kinds.is_empty();
    // Axis captions above the plot, separate from the legend.
    d.text(
        Point::new(left, PLOT_TOP - 13),
        "Derived",
        colors.curve_title,
    );
    if show_right {
        let caption = "HP / TP / SP";
        let x = (right - caption.len() as i32 * 7).max(left + 40);
        d.text(Point::new(x, PLOT_TOP - 13), caption, colors.curve_title);
    }
    draw_axes(
        d,
        left,
        right,
        top,
        bottom,
        left_max,
        right_max,
        show_right,
        series.max_level,
        colors,
    );
    draw_plot(
        d,
        series,
        &derived_kinds,
        left,
        right,
        top,
        bottom,
        left_max,
        right_max,
        hover,
        colors,
    );
    if !resource_kinds.is_empty() {
        draw_plot(
            d,
            series,
            &resource_kinds,
            left,
            right,
            top,
            bottom,
            left_max,
            right_max,
            hover,
            colors,
        );
    }
}

fn redraw(ui: &mut Ui<Msg>, curve: &StatCurve) {
    let series = curve.series.borrow().clone();
    let hover = curve.hover_level.get();
    let width = curve.canvas_width.get();
    let height = curve.canvas_height.get();
    let canvas = curve.canvas;
    let colors = AppColors::from_scheme(ui.scheme());
    ui[canvas].set_color(Some(colors.curve_background));
    ui[canvas].draw(move |d| draw_canvas(d, &series, width, height, hover, &colors));
}

/// Redraws the stat curve after a theme or color scheme change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, curve: &StatCurve) {
    redraw(ui, curve);
}
