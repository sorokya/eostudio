//! Read-only class derived-stat curve preview (M5 D).
//!
//! The class schema is found by roles (`stat_group` and `stats.*`), never by
//! table or field names (DESIGN.md D37). For each level the curve evaluates the
//! project's `formulas.toml` through [`Character::build`], using the class's
//! bonus stats plus a stat-point allocation:
//!
//! - **Unspent**: no stat points are spent (only the class's own stat bonus).
//! - **Even (main stats)**: 3 points per level from level 2 onward, assigned
//!   round-robin to the stats its stat group's formulas read — the documented
//!   simulator "Auto stats" rule (`docs/combat.md` §1.7).
//!
//! The four class-derived values come from the stat group's `damage`,
//! `accuracy`, `evade` and `armor` expressions; `hp`, `tp` and `sp` come from
//! the named formulas when the project defines them. The chart is drawn on a
//! bevel [`Canvas`] in the classic white-plot style with axes, grid, legend
//! and a hover readout.

use std::cell::{Cell, RefCell};

use bevel::{Canvas, Color, ComboBox, ComboStyle, Drawing, GroupBox, Handle, Point, Rect, Ui};
use eostudio_core::combat::{Character, CharacterInput, ClassInfo, Stats};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{Role, Schema, Stat};

use crate::documents::DocKey;
use crate::msg::{Msg, PreviewMsg};

/// Width of the curve group box inside the record header preview host.
pub const CURVE_GROUP_WIDTH: i32 = 392;
/// Height of the curve group box (compact enough that the field page keeps
/// usable height at 900x700).
pub const CURVE_GROUP_HEIGHT: i32 = 186;
const CANVAS_X: i32 = 8;
const CANVAS_Y: i32 = 26;
const CANVAS_WIDTH: i32 = CURVE_GROUP_WIDTH - 2 * CANVAS_X;
const CANVAS_HEIGHT: i32 = CURVE_GROUP_HEIGHT - CANVAS_Y - 8;

const LEFT_PLOT_LEFT: i32 = 34;
const LEFT_PLOT_RIGHT: i32 = 230;
const RIGHT_PLOT_LEFT: i32 = 264;
const RIGHT_PLOT_RIGHT: i32 = CANVAS_WIDTH - 8;
const PLOT_TOP: i32 = 44;
const PLOT_BOTTOM: i32 = CANVAS_HEIGHT - 15;

const ALLOCATION_LABELS: [&str; 2] = ["Unspent", "Even (main stats)"];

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

    fn value(&self, level: i32, series: Series) -> Option<i32> {
        let point = self.point(level)?;
        match series {
            Series::Damage => Some(point.damage),
            Series::Accuracy => Some(point.accuracy),
            Series::Evade => Some(point.evade),
            Series::Armor => Some(point.armor),
            Series::Hp => point.hp,
            Series::Tp => point.tp,
            Series::Sp => point.sp,
        }
    }
}

/// The preview state for one class record.
#[derive(Debug, Clone)]
pub struct StatCurve {
    pub group: Handle<GroupBox>,
    pub canvas: Handle<Canvas<Msg>>,
    pub allocation_combo: Handle<ComboBox<Msg>>,
    pub allocation: Cell<CurveAllocation>,
    pub hover_level: Cell<Option<i32>>,
    pub series: RefCell<CurveSeries>,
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
/// round-robin order documented for the simulator's Auto stats rule
/// (`docs/combat.md` §1.7; `sim_panel::auto_base_stats`):
/// 0 (Melee), 1 (Rogue) and 3 (Archer) raise STR/AGI/CON, 2 (Magic) raises
/// INT/WIS/AGI/CON, and any other group (Peasant/unknown) spreads over all
/// six stats.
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

/// Builds the curve group box in the record preview host.
pub fn build_curve(
    ui: &mut Ui<Msg>,
    parent: Handle<bevel::ScrollBox>,
    doc_key: &DocKey,
    table: &str,
    key: &Key,
    project: &Project,
) -> StatCurve {
    let group = ui.add(
        parent,
        GroupBox::new("Derived stats").bounds(8, 0, CURVE_GROUP_WIDTH, CURVE_GROUP_HEIGHT),
    );
    let allocation = CurveAllocation::default();
    let combo = ui.add(
        group,
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(ALLOCATION_LABELS)
            .selected(allocation.row())
            .hint("Stat points assumed for the curve")
            .bounds(206, 4, 176, 21)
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
    let mouse_doc = doc_key.clone();
    let canvas = ui.add(
        group,
        Canvas::new()
            .color(Color::rgb(0xffffff))
            .bounds(CANVAS_X, CANVAS_Y, CANVAS_WIDTH, CANVAS_HEIGHT)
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
    let curve = StatCurve {
        group,
        canvas,
        allocation_combo: combo,
        allocation: Cell::new(allocation),
        hover_level: Cell::new(None),
        series: RefCell::new(CurveSeries::default()),
    };
    refresh_curve(ui, &curve, table, key, project);
    curve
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
    *curve.series.borrow_mut() = series;
    let hover = curve.hover_level.get();
    if let Some(level) = hover {
        let max_level = curve.series.borrow().max_level;
        if level > max_level {
            curve.hover_level.set(Some(max_level.max(1)));
        }
    }
    redraw(ui, curve);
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
    if ui[curve.allocation_combo].selection() != Some(allocation.row()) {
        ui[curve.allocation_combo].select(Some(allocation.row()));
    }
    refresh_curve(ui, curve, table, key, project);
}

/// Updates the hovered level from a canvas-local x position and redraws.
pub fn set_hover_x(ui: &mut Ui<Msg>, curve: &StatCurve, x: Option<i32>) {
    let next = x.and_then(|x| {
        if !(LEFT_PLOT_LEFT..=LEFT_PLOT_RIGHT).contains(&x) {
            return None;
        }
        let max_level = curve.series.borrow().max_level.max(1);
        let fraction =
            f64::from(x - LEFT_PLOT_LEFT) / f64::from((LEFT_PLOT_RIGHT - LEFT_PLOT_LEFT).max(1));
        let level = 1 + (fraction * f64::from(max_level - 1)).round() as i32;
        Some(level.clamp(1, max_level))
    });
    if curve.hover_level.get() != next {
        curve.hover_level.set(next);
        redraw(ui, curve);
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

    fn color(self) -> Color {
        match self {
            Self::Damage => Color::rgb(0x2a5ca8),
            Self::Accuracy => Color::rgb(0x2f8a3f),
            Self::Evade => Color::rgb(0xd07020),
            Self::Armor => Color::rgb(0x8a3fa0),
            Self::Hp => Color::rgb(0xc03030),
            Self::Tp => Color::rgb(0x168a8a),
            Self::Sp => Color::rgb(0x555555),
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

fn draw_axes(d: &mut Drawing, left: i32, right: i32, max: i32, max_level: i32) {
    let axis = Color::rgb(0x777777);
    let grid = Color::rgb(0xdddddd);
    let label_color = Color::rgb(0x444444);
    d.line(
        Point::new(left, PLOT_TOP),
        Point::new(left, PLOT_BOTTOM),
        axis,
    );
    d.line(
        Point::new(left, PLOT_BOTTOM),
        Point::new(right, PLOT_BOTTOM),
        axis,
    );
    for step in 0..=4 {
        let fraction = step as f64 / 4.0;
        let y = PLOT_BOTTOM - (fraction * f64::from(PLOT_BOTTOM - PLOT_TOP)).round() as i32;
        if step > 0 {
            d.line(Point::new(left, y), Point::new(right, y), grid);
        }
        let value = f64::from(max) * fraction;
        let text = if max < 10 {
            format!("{value:.1}")
        } else {
            format!("{value:.0}")
        };
        d.text(Point::new(left - 32, y - 6), text, label_color);
    }
    for &level in &[1, max_level.max(1)] {
        let x = plot_x(level, max_level.max(1), left, right);
        let label = level.to_string();
        let tx = if level == 1 { x - 2 } else { x - 18 };
        d.text(Point::new(tx, PLOT_BOTTOM + 3), label, label_color);
    }
}

fn parseable_max(series: &CurveSeries, series_list: &[Series]) -> i32 {
    let max = series_list
        .iter()
        .flat_map(|kind| {
            series.points.iter().filter_map(move |point| match kind {
                Series::Damage => Some(point.damage),
                Series::Accuracy => Some(point.accuracy),
                Series::Evade => Some(point.evade),
                Series::Armor => Some(point.armor),
                Series::Hp => point.hp,
                Series::Tp => point.tp,
                Series::Sp => point.sp,
            })
        })
        .max()
        .unwrap_or(1);
    nice_max(max)
}

fn draw_plot(
    d: &mut Drawing,
    series: &CurveSeries,
    kinds: &[Series],
    left: i32,
    right: i32,
    max: i32,
    hover: Option<i32>,
) {
    for &kind in kinds {
        let mut previous: Option<(i32, i32)> = None;
        for point in &series.points {
            let value = match kind {
                Series::Damage => Some(point.damage),
                Series::Accuracy => Some(point.accuracy),
                Series::Evade => Some(point.evade),
                Series::Armor => Some(point.armor),
                Series::Hp => point.hp,
                Series::Tp => point.tp,
                Series::Sp => point.sp,
            };
            let Some(value) = value else {
                previous = None;
                continue;
            };
            let x = plot_x(point.level, series.max_level, left, right);
            let y = plot_y(value, max, PLOT_TOP, PLOT_BOTTOM);
            if let Some((px, py)) = previous {
                d.line(Point::new(px, py), Point::new(x, y), kind.color());
            }
            previous = Some((x, y));
        }
    }
    // Hover crosshair and point markers.
    if let Some(level) = hover {
        let x = plot_x(level, series.max_level, left, right);
        d.line(
            Point::new(x, PLOT_TOP),
            Point::new(x, PLOT_BOTTOM),
            Color::rgb(0x888888),
        );
        for &kind in kinds {
            let Some(value) = series.value(level, kind) else {
                continue;
            };
            let y = plot_y(value, max, PLOT_TOP, PLOT_BOTTOM);
            d.fill_rect(Rect::new(x - 1, y - 1, 3, 3), kind.color());
        }
    }
}

fn draw_canvas(
    d: &mut Drawing,
    series: &CurveSeries,
    allocation: CurveAllocation,
    hover: Option<i32>,
) {
    d.fill_rect(
        Rect::new(0, 0, CANVAS_WIDTH, CANVAS_HEIGHT),
        Color::rgb(0xffffff),
    );
    let kinds = visible_series(series);
    // Legend.
    let mut legend_x = 4;
    for &kind in &kinds {
        d.fill_rect(Rect::new(legend_x, 5, 8, 6), kind.color());
        d.text(
            Point::new(legend_x + 10, 2),
            kind.label(),
            Color::rgb(0x333333),
        );
        legend_x += 18 + kind.label().len() as i32 * 5 + 4;
    }
    // Readout.
    let text_color = Color::rgb(0x222222);
    let muted = Color::rgb(0x555555);
    if let Some(error) = &series.error {
        d.text(
            Point::new(8, PLOT_TOP + 20),
            error.clone(),
            Color::rgb(0xcc0000),
        );
        d.text(
            Point::new(8, PLOT_TOP + 36),
            allocation_note(series, allocation),
            muted,
        );
        return;
    }
    if let Some(level) = hover
        && let Some(point) = series.point(level)
    {
        d.text(
            Point::new(4, 16),
            format!(
                "Lv {level}: Dmg {}  Acc {}  Eva {}  Arm {}",
                point.damage, point.accuracy, point.evade, point.armor
            ),
            text_color,
        );
        let mut second = String::new();
        if let Some(hp) = point.hp {
            second.push_str(&format!("HP {hp}  "));
        }
        if let Some(tp) = point.tp {
            second.push_str(&format!("TP {tp}  "));
        }
        if let Some(sp) = point.sp {
            second.push_str(&format!("SP {sp}  "));
        }
        if !second.is_empty() {
            second.push_str("\u{2013}  ");
        }
        second.push_str(&allocation_note(series, allocation));
        d.text(Point::new(4, 28), second, muted);
    } else {
        d.text(
            Point::new(4, 16),
            "Hover the chart for a level readout",
            muted,
        );
        d.text(
            Point::new(4, 28),
            allocation_note(series, allocation),
            muted,
        );
    }

    let derived_kinds: Vec<Series> = kinds
        .iter()
        .copied()
        .filter(|kind| Series::DERIVED.contains(kind))
        .collect();
    let resource_kinds: Vec<Series> = kinds
        .iter()
        .copied()
        .filter(|kind| Series::RESOURCES.contains(kind))
        .collect();
    let derived_max = parseable_max(series, &derived_kinds);
    draw_axes(
        d,
        LEFT_PLOT_LEFT,
        LEFT_PLOT_RIGHT,
        derived_max,
        series.max_level,
    );
    draw_plot(
        d,
        series,
        &derived_kinds,
        LEFT_PLOT_LEFT,
        LEFT_PLOT_RIGHT,
        derived_max,
        hover,
    );
    if !resource_kinds.is_empty() {
        let resource_max = parseable_max(series, &resource_kinds);
        draw_axes(
            d,
            RIGHT_PLOT_LEFT,
            RIGHT_PLOT_RIGHT,
            resource_max,
            series.max_level,
        );
        draw_plot(
            d,
            series,
            &resource_kinds,
            RIGHT_PLOT_LEFT,
            RIGHT_PLOT_RIGHT,
            resource_max,
            hover,
        );
    }
}

fn redraw(ui: &mut Ui<Msg>, curve: &StatCurve) {
    let series = curve.series.borrow().clone();
    let allocation = curve.allocation.get();
    let hover = curve.hover_level.get();
    let canvas = curve.canvas;
    ui[canvas].draw(move |d| draw_canvas(d, &series, allocation, hover));
}
