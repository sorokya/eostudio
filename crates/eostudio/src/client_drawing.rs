//! Client Drawing editor widgets shared by graphics documents, record
//! previews and the Client Drawing document.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use bevel::{
    Align, Button, Canvas, CheckBox, ColorRole, ComboBox, ComboStyle, Grid, GridColumn, GroupBox,
    Handle, Label, ListBox, PageControl, Panel, SpinEdit, TabSheet, TextColor, Ui, Viewport,
};
use eostudio_core::client_tables::{
    ClientGroup, FieldValue, PoseAction, PoseGender, PoseSide, ScreenAction,
};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::Role;
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{
    Appearance, Camera, CharacterAction, Direction, Equipment, Gender, Scene, character_sprites,
    npc_preview_sprites,
};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::{DocKey, Document};
use crate::msg::{ClientDrawingMsg, Msg};

/// One editable table entry target.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Target {
    pub group: ClientGroup,
    pub key: String,
}

impl Target {
    pub fn new(group: ClientGroup, key: impl Into<String>) -> Self {
        Self {
            group,
            key: key.into(),
        }
    }
}

/// The kind of editor control for one field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldKind {
    Int { min: i32, max: i32 },
    Bool,
    Choice(Vec<&'static str>),
}

/// One scalar field shown in a panel row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldDef {
    pub field: String,
    pub label: String,
    pub kind: FieldKind,
}

impl FieldDef {
    fn int(field: &str, label: &str, min: i32, max: i32) -> Self {
        Self {
            field: field.to_owned(),
            label: label.to_owned(),
            kind: FieldKind::Int { min, max },
        }
    }

    fn bool(field: &str, label: &str) -> Self {
        Self {
            field: field.to_owned(),
            label: label.to_owned(),
            kind: FieldKind::Bool,
        }
    }

    fn choice(field: &str, label: &str, choices: Vec<&'static str>) -> Self {
        Self {
            field: field.to_owned(),
            label: label.to_owned(),
            kind: FieldKind::Choice(choices),
        }
    }
}

/// The fields edited for one table entry, in panel-row order.
pub fn fields_for(group: ClientGroup, key: &str) -> Vec<FieldDef> {
    let _ = key;
    match group {
        ClientGroup::Npc => vec![
            FieldDef::int("x", "X (right)", -512, 512),
            FieldDef::int("y", "Y (down)", -512, 512),
            FieldDef::int("attack_x", "Attack X", -512, 512),
            FieldDef::int("attack_y", "Attack Y", -512, 512),
            FieldDef::int("name_height", "Name Height", 0, 512),
            FieldDef::bool("idle_animation", "Idle Animation"),
            FieldDef::bool("see_through", "See Through"),
        ],
        ClientGroup::Effect => vec![
            FieldDef::bool("behind", "Behind Layer"),
            FieldDef::bool("blend", "Blended Layer"),
            FieldDef::bool("front", "Front Layer"),
            FieldDef::int("frames", "Frames", 1, 240),
            FieldDef::int("loops", "Loops", 1, 240),
            FieldDef::bool("flicker", "Player Flicker"),
        ],
        ClientGroup::Weapon => vec![
            FieldDef::int("swing_effect", "Swing Effect", 0, 8),
            FieldDef::bool("ranged", "Ranged Weapon"),
            FieldDef::bool("instrument", "Played as Instrument"),
        ],
        ClientGroup::Hat => vec![FieldDef::choice(
            "hair",
            "Hair",
            vec!["Normal", "Over the Hat", "Hidden"],
        )],
        ClientGroup::Shield => vec![FieldDef::bool("on_back", "Worn on Back")],
        ClientGroup::Skin => vec![FieldDef::bool("extra_body_part", "Extra Body Part")],
        ClientGroup::Pose => {
            let mut fields = Vec::with_capacity(18);
            for (prefix, label) in [
                ("hair", "Hair"),
                ("body", "Body"),
                ("boots", "Boots"),
                ("armor", "Armor"),
                ("hat", "Hat"),
                ("hand_shield", "Hand Shield"),
                ("back_item", "Back Item"),
                ("kind", "Extra Part"),
                ("kind_late", "Extra Part Late"),
            ] {
                fields.push(FieldDef::int(
                    &format!("{prefix}_x"),
                    &format!("{label} X"),
                    -512,
                    512,
                ));
                fields.push(FieldDef::int(
                    &format!("{prefix}_y"),
                    &format!("{label} Y"),
                    -512,
                    512,
                ));
            }
            fields
        }
        ClientGroup::Screen | ClientGroup::Place => vec![
            FieldDef::int("x", "X (right)", -512, 512),
            FieldDef::int("y", "Y (down)", -512, 512),
        ],
        ClientGroup::Constant => vec![FieldDef::int("value", "Value", -100_000, 100_000)],
        ClientGroup::Gold => vec![
            FieldDef::int("min_amount", "From Amount", 0, 10_000_000),
            FieldDef::int("graphic", "Picture", 0, 240),
        ],
    }
}

/// The effect per-frame grid columns.
pub const EFFECT_GRID_COLUMNS: [&str; 5] =
    ["Frame", "Character X", "Character Y", "NPC X", "NPC Y"];
const EFFECT_GRID_COLUMNS_NARROW: [&str; 5] = ["Frame", "Char X", "Char Y", "NPC X", "NPC Y"];

/// The table field edited in an effect grid cell.
pub fn effect_grid_field(row: usize, col: usize) -> Option<String> {
    match col {
        1 => Some(format!("character_{row}_x")),
        2 => Some(format!("character_{row}_y")),
        3 => Some(format!("npc_{row}_x")),
        4 => Some(format!("npc_{row}_y")),
        _ => None,
    }
}

/// One row of scalar widgets in a panel.
#[derive(Debug, Clone)]
pub struct PanelRow {
    pub label: Handle<Label>,
    pub spin: Handle<SpinEdit<Msg>>,
    pub check: Handle<CheckBox<Msg>>,
    pub combo: Handle<ComboBox<Msg>>,
    pub reset: Handle<Button<Msg>>,
    pub field: RefCell<FieldDef>,
}

/// The Client Drawing panel widgets.
#[derive(Debug, Clone)]
pub struct ClientDrawingPanel {
    pub group: Handle<GroupBox>,
    pub hint: Handle<Label>,
    pub reset_all: Handle<Button<Msg>>,
    pub rows: Vec<PanelRow>,
    pub grid: Option<Handle<Grid<Msg>>>,
    pub grid_wide: bool,
    pub compact: bool,
    pub height: Cell<i32>,
}

/// Builds a Client Drawing group box inside `parent`.
pub fn build_panel<P: bevel::Container>(
    ui: &mut Ui<Msg>,
    parent: Handle<P>,
    doc: &DocKey,
    max_rows: usize,
    with_grid: bool,
    grid_wide: bool,
    compact: bool,
) -> ClientDrawingPanel {
    let group = ui.add(
        parent,
        GroupBox::new("Client Drawing").bounds(0, 0, 320, 160),
    );
    let hint = ui.add(
        group,
        Label::new("").show_accel_char(false).bounds(8, 19, 220, 14),
    );
    let reset_all = ui.add(
        group,
        Button::new("Reset All")
            .hint("Reset every value to the client default")
            .accessible_name("Reset all values to the client default")
            .bounds(232, 15, 78, 21)
            .on_click(Msg::ClientDrawing(ClientDrawingMsg::ResetAll {
                doc: doc.clone(),
            })),
    );
    let mut rows = Vec::with_capacity(max_rows);
    for _ in 0..max_rows {
        let label = ui.add(
            group,
            Label::new("").show_accel_char(false).bounds(0, 0, 100, 14),
        );
        let row_index = rows.len();
        let spin = ui.add(
            group,
            SpinEdit::new()
                .range(-512, 512)
                .value(0)
                .bounds(0, 0, 54, 21)
                .on_change({
                    let doc = doc.clone();
                    move |value| {
                        Msg::ClientDrawing(ClientDrawingMsg::SetField {
                            doc: doc.clone(),
                            row: row_index,
                            value: FieldValue::Int(i64::from(value)),
                        })
                    }
                }),
        );
        let check = ui.add(
            group,
            CheckBox::new("")
                .visible(false)
                .bounds(0, 0, 17, 17)
                .on_change({
                    let doc = doc.clone();
                    move |value| {
                        Msg::ClientDrawing(ClientDrawingMsg::SetField {
                            doc: doc.clone(),
                            row: row_index,
                            value: FieldValue::Bool(value),
                        })
                    }
                }),
        );
        let combo = ui.add(
            group,
            ComboBox::new()
                .visible(false)
                .style(ComboStyle::DropDownList)
                .bounds(0, 0, 100, 21)
                .on_change({
                    let doc = doc.clone();
                    move |value| {
                        Msg::ClientDrawing(ClientDrawingMsg::SetField {
                            doc: doc.clone(),
                            row: row_index,
                            value: FieldValue::Int(i64::from(value.unwrap_or(0) as i32)),
                        })
                    }
                }),
        );
        let reset = ui.add(
            group,
            Button::new("Reset")
                .hint("Reset to client default")
                .bounds(0, 0, 46, 21)
                .on_click(Msg::ClientDrawing(ClientDrawingMsg::ResetField {
                    doc: doc.clone(),
                    row: row_index,
                })),
        );
        ui[spin].set_visible(false);
        ui[reset].set_visible(false);
        rows.push(PanelRow {
            label,
            spin,
            check,
            combo,
            reset,
            field: RefCell::new(FieldDef::int("", "", 0, 0)),
        });
    }
    let grid = with_grid.then(|| {
        let mut builder = Grid::new()
            .accessible_name("Effect frame positions")
            .header(true)
            .row_select(false)
            .indicator(false)
            .row_height(16)
            .bounds(0, 0, if grid_wide { 388 } else { 252 }, 100)
            .on_edit({
                let doc = doc.clone();
                move |row, col, text| {
                    let cleaned = text.trim().trim_end_matches('*').trim();
                    match cleaned.parse::<i64>() {
                        Ok(value) if (1..=4).contains(&col) => {
                            Msg::ClientDrawing(ClientDrawingMsg::SetGridField {
                                doc: doc.clone(),
                                row,
                                col,
                                value,
                            })
                        }
                        _ => Msg::ClientDrawing(ClientDrawingMsg::Noop),
                    }
                }
            });
        builder = builder.column(GridColumn::new("Frame").width(44).read_only());
        if grid_wide {
            for title in &EFFECT_GRID_COLUMNS[1..] {
                builder = builder.column(GridColumn::new(*title).width(84));
            }
        } else {
            for title in &EFFECT_GRID_COLUMNS_NARROW[1..] {
                builder = builder.column(GridColumn::new(*title).width(51));
            }
        }
        ui.add(group, builder)
    });
    ClientDrawingPanel {
        group,
        hint,
        reset_all,
        rows,
        grid,
        grid_wide,
        compact,
        height: Cell::new(160),
    }
}

/// Refreshes a panel for `target` and lays it out at `(x, y)` within a host
/// of `width` pixels, returning the group height used.
pub fn refresh_panel(
    ui: &mut Ui<Msg>,
    panel: &ClientDrawingPanel,
    project: &Project,
    target: Option<&Target>,
    x: i32,
    y: i32,
    width: i32,
) -> i32 {
    let width = width.max(120);
    let Some(target) = target else {
        ui[panel.group].set_visible(false);
        panel.height.set(0);
        return 0;
    };
    if !ui[panel.group].is_visible() {
        ui[panel.group].set_visible(true);
    }
    let tables = &project.client_tables;
    let entries = fields_for(target.group, &target.key);
    let hint = used_by_hint(project, target);
    if ui[panel.hint].caption() != hint {
        ui[panel.hint].set_caption(hint);
    }
    let content_w = (width - 16).max(80);
    let header_h = if panel.compact { 32 } else { 34 };
    let row_h = if panel.compact { 20 } else { 22 };
    let control_h = if panel.compact { 19 } else { 20 };
    let visible_rows = entries.len().min(panel.rows.len());
    let max_cols = (((content_w + 8) / 200).clamp(1, 4)) as usize;
    let columns = max_cols.min(visible_rows.max(1));
    let columns_i32 = columns as i32;
    let row_w = ((content_w - 8 * (columns_i32 - 1)) / columns_i32).clamp(100, 330);
    let table_rows = visible_rows.div_ceil(columns);
    let frames = if target.group == ClientGroup::Effect {
        tables
            .field_value(target.group, &target.key, "frames")
            .and_then(FieldValue::as_i64)
            .and_then(|v| usize::try_from(v).ok())
            .unwrap_or(4)
    } else {
        0
    };
    let grid_h = if panel.grid.is_some() && target.group == ClientGroup::Effect {
        (frames as i32 * 16 + 25).clamp(116, 170)
    } else {
        0
    };
    let height = header_h + table_rows as i32 * row_h + if grid_h > 0 { grid_h + 4 } else { 0 } + 4;
    ui[panel.group].set_bounds(x, y, width, height);
    ui[panel.hint].set_bounds(8, 17, (content_w - 86).max(40), 14);
    ui[panel.reset_all].set_bounds(width - 8 - 78, 12, 78, 21);
    for (index, row) in panel.rows.iter().enumerate() {
        if index >= visible_rows {
            ui[row.label].set_visible(false);
            ui[row.spin].set_visible(false);
            ui[row.check].set_visible(false);
            ui[row.combo].set_visible(false);
            ui[row.reset].set_visible(false);
            continue;
        }
        let def = &entries[index];
        let def_changed = *row.field.borrow() != *def;
        if def_changed {
            *row.field.borrow_mut() = def.clone();
        }
        let changed = tables.field_changed(target.group, &target.key, &def.field);
        let caption = if changed {
            format!("{} *", def.label)
        } else {
            def.label.clone()
        };
        if ui[row.label].caption() != caption {
            ui[row.label].set_caption(caption);
        }
        ui[row.label].set_text_color(if changed {
            Some(TextColor::Role(ColorRole::Link))
        } else {
            None
        });
        let label_hint = if changed {
            "Changed from the client default"
        } else {
            ""
        };
        if ui[row.label].hint_text() != label_hint {
            ui[row.label].set_hint(label_hint);
        }
        let reset_w = 46;
        let control_w = match &def.kind {
            FieldKind::Int { .. } | FieldKind::Bool => 54,
            FieldKind::Choice(_) => 100,
        };
        let label_w = (row_w - control_w - reset_w - 10).clamp(30, 150);
        let control_x = label_w + 4;
        let reset_x = control_x + control_w + 2;
        let col = (index as i32) % columns_i32;
        let line = (index as i32) / columns_i32;
        let rx = 8 + col * (row_w + 8);
        let ry = header_h + line * row_h;
        ui[row.label].set_visible(true);
        ui[row.label].set_bounds(rx, ry + 4, label_w, 14);
        ui[row.reset].set_visible(true);
        ui[row.reset].set_bounds(rx + reset_x, ry + 1, reset_w, 20);
        ui[row.reset].set_enabled(changed);
        let value = tables.field_value(target.group, &target.key, &def.field);
        let reset_name = format!("Reset {}", def.label);
        if ui[row.reset].accessible_name_text() != Some(reset_name.as_str()) {
            ui[row.reset].set_accessible_name(reset_name);
        }
        match &def.kind {
            FieldKind::Int { min, max } => {
                ui[row.spin].set_visible(true);
                ui[row.check].set_visible(false);
                ui[row.combo].set_visible(false);
                if def_changed {
                    ui[row.spin].set_range(*min, *max);
                }
                let number = value
                    .and_then(FieldValue::as_i64)
                    .unwrap_or(0)
                    .clamp(i64::from(*min), i64::from(*max)) as i32;
                ui[row.spin].set_bounds(rx + control_x, ry + 1, 54, control_h);
                if ui[row.spin].get_value() != number {
                    ui[row.spin].set_value(number);
                }
                let name = format!("{} {}", def.label, target_name(project, target));
                if ui[row.spin].accessible_name_text() != Some(name.as_str()) {
                    ui[row.spin].set_accessible_name(name);
                }
            }
            FieldKind::Bool => {
                ui[row.spin].set_visible(false);
                ui[row.check].set_visible(true);
                ui[row.combo].set_visible(false);
                let checked = value.and_then(FieldValue::as_bool).unwrap_or(false);
                ui[row.check].set_bounds(rx + control_x, ry + 2, 17, 17);
                if ui[row.check].is_checked() != checked {
                    ui[row.check].set_checked(checked);
                }
                let name = format!("{} {}", def.label, target_name(project, target));
                if ui[row.check].accessible_name_text() != Some(name.as_str()) {
                    ui[row.check].set_accessible_name(name);
                }
            }
            FieldKind::Choice(labels) => {
                ui[row.spin].set_visible(false);
                ui[row.check].set_visible(false);
                ui[row.combo].set_visible(true);
                ui[row.combo].set_bounds(rx + control_x, ry + 1, 100, control_h);
                if def_changed || ui[row.combo].len() != labels.len() {
                    ui[row.combo].set_items(labels.iter().copied());
                }
                let choice = value
                    .and_then(FieldValue::as_i64)
                    .unwrap_or(0)
                    .clamp(0, labels.len().saturating_sub(1) as i64)
                    as usize;
                if ui[row.combo].selection() != Some(choice) {
                    ui[row.combo].select(Some(choice));
                }
                let name = format!("{} {}", def.label, target_name(project, target));
                if ui[row.combo].accessible_name_text() != Some(name.as_str()) {
                    ui[row.combo].set_accessible_name(name);
                }
            }
        }
    }
    if let Some(grid) = panel.grid {
        if target.group == ClientGroup::Effect {
            ui[grid].set_visible(true);
            let mut cells = Vec::with_capacity(frames);
            for frame in 0..frames {
                let mut row = vec![(frame + 1).to_string()];
                for col in 1..=4 {
                    let field = effect_grid_field(frame, col).unwrap_or_default();
                    let value = tables
                        .field_value(target.group, &target.key, &field)
                        .and_then(FieldValue::as_i64)
                        .unwrap_or(0);
                    let changed = tables.field_changed(target.group, &target.key, &field);
                    let text = if changed {
                        format!("{value} *")
                    } else {
                        value.to_string()
                    };
                    row.push(text);
                }
                cells.push(row);
            }
            ui[grid].set_cells(cells);
            for frame in 0..frames {
                for col in 1..=4 {
                    let field = effect_grid_field(frame, col).unwrap_or_default();
                    if tables.field_changed(target.group, &target.key, &field) {
                        ui[grid].set_cell_color(frame, col, Some(TextColor::Role(ColorRole::Link)));
                    }
                }
            }
            let grid_top = header_h + table_rows as i32 * row_h + 2;
            let grid_w = if panel.grid_wide {
                content_w
            } else {
                content_w.min(252)
            };
            ui[grid].set_bounds(8, grid_top, grid_w, grid_h);
        } else {
            ui[grid].set_visible(false);
        }
    }
    let height = height.max(60);
    panel.height.set(height);
    height
}

fn target_name(project: &Project, target: &Target) -> String {
    match target.group {
        ClientGroup::Npc => format!("NPC graphic {}", target.key),
        ClientGroup::Effect => format!("effect {}", target.key),
        ClientGroup::Weapon => format!("weapon graphic {}", target.key),
        ClientGroup::Hat => format!("hat graphic {}", target.key),
        ClientGroup::Shield => format!("shield graphic {}", target.key),
        ClientGroup::Skin => format!("skin {}", target.key),
        ClientGroup::Pose => format!("pose {}", target.key),
        ClientGroup::Screen => format!("character position {}", target.key),
        ClientGroup::Place | ClientGroup::Constant | ClientGroup::Gold => {
            let _ = project;
            target.key.clone()
        }
    }
}

/// A short factual hint naming how many records share a graphic.
pub fn used_by_hint(project: &Project, target: &Target) -> String {
    let count = match target.group {
        ClientGroup::Npc => project.tables.get("npcs").map_or(0, |records| {
            records
                .values()
                .filter(|record| {
                    graphic_field_value(project, "npcs", record, "gfx021")
                        == target.key.parse::<i64>().ok()
                })
                .count()
        }),
        ClientGroup::Effect => project.tables.get("spells").map_or(0, |records| {
            records
                .values()
                .filter(|record| {
                    graphic_field_value(project, "spells", record, "gfx024")
                        == target.key.parse::<i64>().ok()
                })
                .count()
        }),
        ClientGroup::Weapon | ClientGroup::Hat | ClientGroup::Shield => {
            let value = target.key.parse::<i64>().unwrap_or(0);
            project.tables.get("items").map_or(0, |records| {
                records
                    .values()
                    .filter(|record| item_doll_matches(project, record, target.group, value))
                    .count()
            })
        }
        ClientGroup::Skin => target.key.parse::<i64>().ok().map_or(0, |skin| {
            project.tables.get("items").map_or(0, |records| {
                records
                    .values()
                    .filter(|record| record.get("spec1") == Some(&Value::Int(skin)))
                    .count()
            })
        }),
        _ => 0,
    };
    let nouns = match target.group {
        ClientGroup::Npc => ("NPC", "NPCs"),
        ClientGroup::Effect => ("spell", "spells"),
        ClientGroup::Weapon | ClientGroup::Hat | ClientGroup::Shield | ClientGroup::Skin => {
            ("item", "items")
        }
        ClientGroup::Pose | ClientGroup::Screen => return "Shared by both genders".to_owned(),
        ClientGroup::Place | ClientGroup::Constant => {
            return "Changes apply everywhere it is used".to_owned();
        }
        ClientGroup::Gold => return "Used for gold on the ground".to_owned(),
    };
    format!(
        "Used by {count} {}",
        if count == 1 { nouns.0 } else { nouns.1 }
    )
}

fn graphic_field_value(
    project: &Project,
    table: &str,
    record: &Record,
    gfx_file: &str,
) -> Option<i64> {
    let schema = project.schema(table)?;
    for field in &schema.fields {
        if field
            .roles
            .iter()
            .any(|role| matches!(role, Role::Graphic(Some(file)) if file.as_str() == gfx_file))
            && let Some(Value::Int(value)) = record.get(&field.name)
        {
            return Some(*value);
        }
    }
    None
}

fn item_doll_matches(project: &Project, record: &Record, group: ClientGroup, value: i64) -> bool {
    let Some(kind) = project.item_paperdoll(record) else {
        return false;
    };
    let wanted = match group {
        ClientGroup::Weapon => eostudio_core::gfx_lib::SheetKind::Weapon,
        ClientGroup::Hat => eostudio_core::gfx_lib::SheetKind::Hat,
        ClientGroup::Shield => eostudio_core::gfx_lib::SheetKind::Shield,
        _ => return false,
    };
    if kind != wanted {
        return false;
    }
    project.item_doll_graphic(record) == Some(value)
}

/// The Client Drawing group kind edited in a graphics library document, with
/// its panel row limit and whether it shows the effect frame grid.
pub fn gfx_document_panel_spec(file: &str) -> Option<(ClientGroup, usize, bool)> {
    match file {
        "gfx021" => Some((ClientGroup::Npc, 7, false)),
        "gfx024" => Some((ClientGroup::Effect, 6, true)),
        "gfx017" | "gfx018" => Some((ClientGroup::Weapon, 3, false)),
        "gfx015" | "gfx016" => Some((ClientGroup::Hat, 1, false)),
        "gfx019" | "gfx020" => Some((ClientGroup::Shield, 1, false)),
        "gfx008" => Some((ClientGroup::Skin, 1, false)),
        _ => None,
    }
}

/// Resolves the editable graphic target for a graphics-library document.
pub fn target_for_gfx_document(document: &crate::gfx_doc::GfxDocument) -> Option<Target> {
    let entry = document
        .selected
        .and_then(|index| document.entries.get(index))?;
    if document.kind == crate::gfx_doc::GfxDocKind::Bodies && document.resources_mode {
        return None;
    }
    let (group, _, _) = gfx_document_panel_spec(&document.file)?;
    Some(Target::new(group, entry.id.to_string()))
}

/// Resolves the editable graphic target used by a record's preview.
pub fn target_for_record(project: &Project, table: &str, key: &Key) -> Option<Target> {
    let record = project.tables.get(table)?.get(key)?;
    match table {
        "npcs" => graphic_field_value(project, "npcs", record, "gfx021")
            .filter(|value| (1..=240).contains(value))
            .map(|value| Target::new(ClientGroup::Npc, value.to_string())),
        "spells" => graphic_field_value(project, "spells", record, "gfx024")
            .filter(|value| (1..=240).contains(value))
            .map(|value| Target::new(ClientGroup::Effect, value.to_string())),
        "items" => {
            let kind = project.item_paperdoll(record)?;
            let group = match kind {
                eostudio_core::gfx_lib::SheetKind::Weapon => ClientGroup::Weapon,
                eostudio_core::gfx_lib::SheetKind::Hat => ClientGroup::Hat,
                eostudio_core::gfx_lib::SheetKind::Shield => ClientGroup::Shield,
                _ => return None,
            };
            let value = project.item_doll_graphic(record)?;
            (1..=240)
                .contains(&value)
                .then(|| Target::new(group, value.to_string()))
        }
        _ => None,
    }
}

/// A row in the Client Drawing document's list.
#[derive(Debug, Clone)]
pub struct DrawingRow {
    pub label: String,
    pub group: ClientGroup,
    pub key: String,
}

/// The Client Drawing project document.
#[derive(Debug)]
pub struct ClientDrawingDoc {
    pub pages: Handle<PageControl<Msg>>,
    pub lists: [Handle<ListBox<Msg>>; 3],
    pub panels: [ClientDrawingPanel; 3],
    pub rows: RefCell<[Vec<DrawingRow>; 3]>,
    pub selected: [Cell<usize>; 3],
    pub active_tab: Cell<usize>,
    pub side: Handle<Panel>,
    pub preview: Handle<Viewport<Msg, SceneViewport>>,
    pub preview_hint: Handle<Label>,
    pub export_button: Handle<Button<Msg>>,
    pub width: Cell<i32>,
    pub height: Cell<i32>,
    pub revision: Cell<u64>,
}

pub const DRAWING_TABS: [&str; 3] = ["Character Poses", "Labels", "Gold"];

fn direction_word(index: u8) -> &'static str {
    match index {
        0 => "Down",
        1 => "Left",
        2 => "Up",
        3 => "Right",
        _ => "Down",
    }
}

fn screen_short_label(action: ScreenAction) -> &'static str {
    match action {
        ScreenAction::Stand => "Stand / Attack 0",
        ScreenAction::MeleeAttack => "Melee Attack 1-3",
        ScreenAction::RangedAttack => "Ranged Attack 1-2",
        ScreenAction::WalkBase => "Walk Start",
        ScreenAction::WalkStep => "Walk Step",
        ScreenAction::SitFloor => "Sit on Floor",
        ScreenAction::SitChair => "Sit on Chair",
    }
}

/// Builds the Client Drawing document into `root`.
pub fn build_document(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    doc_key: &DocKey,
    project: &Project,
    source: &AppBitmapSource,
) -> ClientDrawingDoc {
    ui.add(
        root,
        Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize({
                let doc = doc_key.clone();
                move |size| {
                    Msg::ClientDrawing(ClientDrawingMsg::Resize {
                        doc: doc.clone(),
                        width: size.width,
                        height: size.height,
                    })
                }
            }),
    );
    let pages = ui.add(
        root,
        PageControl::new()
            .ctrl_tab_pages(false)
            .accessible_name("Client Drawing tabs")
            .bounds(4, 4, 650, 540)
            .on_change({
                let doc = doc_key.clone();
                move |index| {
                    Msg::ClientDrawing(ClientDrawingMsg::Tab {
                        doc: doc.clone(),
                        tab: index,
                    })
                }
            }),
    );
    let mut rows: [Vec<DrawingRow>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for pose in &project.client_tables.poses {
        rows[0].push(DrawingRow {
            label: format!(
                "{} {} {}",
                pose.action.label(),
                match pose.side {
                    PoseSide::Front => "Front",
                    PoseSide::Back => "Back",
                },
                match pose.gender {
                    PoseGender::Female => "Female",
                    PoseGender::Male => "Male",
                }
            ),
            group: ClientGroup::Pose,
            key: format!(
                "{}.{}.{}",
                pose.action.key(),
                pose.side.key(),
                pose.gender.key()
            ),
        });
    }
    for row in &project.client_tables.screen {
        let direction = eostudio_core::client_tables::DIRECTION_KEYS
            .get(row.direction as usize)
            .copied()
            .unwrap_or("down");
        rows[0].push(DrawingRow {
            label: format!(
                "{} {}",
                screen_short_label(row.action),
                direction_word(row.direction)
            ),
            group: ClientGroup::Screen,
            key: format!("{}.{}", row.action.key(), direction),
        });
    }
    for place in &project.client_tables.places {
        rows[1].push(DrawingRow {
            label: place.id.label().to_owned(),
            group: ClientGroup::Place,
            key: place.id.key().to_owned(),
        });
    }
    for constant in &project.client_tables.constants {
        rows[1].push(DrawingRow {
            label: constant.id.label().to_owned(),
            group: ClientGroup::Constant,
            key: constant.id.key().to_owned(),
        });
    }
    for (index, _) in project.client_tables.gold.iter().enumerate() {
        rows[2].push(DrawingRow {
            label: format!("Gold Pile {}", index + 1),
            group: ClientGroup::Gold,
            key: (index + 1).to_string(),
        });
    }
    let max_rows = [18usize, 2, 2];
    let mut lists_vec = Vec::new();
    let mut panels_vec = Vec::new();
    for (tab, title) in DRAWING_TABS.iter().enumerate() {
        let sheet = ui.add(pages, TabSheet::new(*title));
        let captions: Vec<String> = rows[tab].iter().map(|row| row.label.clone()).collect();
        let list = ui.add(
            sheet,
            ListBox::new()
                .accessible_name(format!("{} rows", title))
                .items(captions)
                .selected(0)
                .bounds(8, 10, 170, 450)
                .on_change({
                    let doc = doc_key.clone();
                    move |row| {
                        Msg::ClientDrawing(ClientDrawingMsg::SelectRow {
                            doc: doc.clone(),
                            tab,
                            row: row.unwrap_or(0),
                        })
                    }
                }),
        );
        let panel = build_panel(ui, sheet, doc_key, max_rows[tab], false, false, false);
        lists_vec.push(list);
        panels_vec.push(panel);
    }
    let [list0, list1, list2]: [Handle<ListBox<Msg>>; 3] = lists_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("three drawing lists"));
    let [panel0, panel1, panel2]: [ClientDrawingPanel; 3] = panels_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("three drawing panels"));
    let side = ui.add(
        root,
        Panel::new()
            .bevel_outer(bevel::Bevel::None)
            .bounds(660, 4, 232, 540),
    );
    let preview = ui.add(
        side,
        Viewport::new(SceneViewport::new(source.clone()))
            .bounds(8, 12, 208, 200)
            .animate(false),
    );
    let preview_hint = ui.add(
        side,
        Label::new(
            "The original client has these built in.\nExport them for a client you build yourself.",
        )
        .show_accel_char(false)
        .word_wrap(true)
        .bounds(8, 222, 208, 44),
    );
    let export_button = ui.add(
        side,
        Button::new("Export Client Drawing\u{2026}")
            .hint("Export these drawing values for a client build")
            .bounds(8, 272, 190, 23)
            .on_click(Msg::ClientDrawing(ClientDrawingMsg::ExportOpen)),
    );
    let doc = ClientDrawingDoc {
        pages,
        lists: [list0, list1, list2],
        panels: [panel0, panel1, panel2],
        rows: RefCell::new(rows),
        selected: [Cell::new(0), Cell::new(0), Cell::new(0)],
        active_tab: Cell::new(0),
        side,
        preview,
        preview_hint,
        export_button,
        width: Cell::new(900),
        height: Cell::new(560),
        revision: Cell::new(u64::MAX),
    };
    layout_document(ui, &doc, 900, 560);
    refresh_document(ui, &doc, project, source);
    doc
}

/// Lays out the Client Drawing document for a host size.
pub fn layout_document(ui: &mut Ui<Msg>, doc: &ClientDrawingDoc, width: i32, height: i32) {
    doc.width.set(width);
    doc.height.set(height);
    let width = width.max(480);
    let height = height.max(360);
    let side_w = 232;
    let pages_w = (width - side_w - 8).max(300);
    ui[doc.pages].set_bounds(4, 4, pages_w, height - 8);
    ui[doc.side].set_bounds(width - side_w - 4, 4, side_w, height - 8);
    let list_w = 170;
    let list_h = (height - 64).max(120);
    let panel_x = 8 + list_w + 8;
    let panel_w = (pages_w - panel_x - 12).max(120);
    for tab in 0..3 {
        ui[doc.lists[tab]].set_bounds(8, 10, list_w, list_h);
        ui[doc.panels[tab].group].set_bounds(panel_x, 10, panel_w, 120);
    }
    let preview_w = (side_w - 24).max(120);
    ui[doc.preview].set_bounds(8, 12, preview_w, 200);
    ui[doc.preview_hint].set_bounds(8, 222, preview_w, 44);
    ui[doc.export_button].set_bounds(8, 272, (preview_w - 8).max(100), 23);
}

/// Refreshes panel widgets, tab visibility and preview for the document.
pub fn refresh_document(
    ui: &mut Ui<Msg>,
    doc: &ClientDrawingDoc,
    project: &Project,
    source: &AppBitmapSource,
) {
    let width = doc.width.get().max(480);
    let tab = doc.active_tab.get().min(2);
    if ui[doc.pages].active_page() != tab {
        ui[doc.pages].set_active_page(tab);
    }
    let label = format!("Active: {}", DRAWING_TABS[tab]);
    let _ = label;
    let pages_w = (width - 232 - 8).max(300);
    let panel_x = 8 + 170 + 8;
    let panel_w = (pages_w - panel_x - 12).max(120);
    let rows = doc.rows.borrow();
    for tab_index in 0..3 {
        let selected = doc.selected[tab_index].get();
        let target = rows[tab_index]
            .get(selected)
            .map(|row| Target::new(row.group, row.key.clone()));
        if target.is_some()
            && ui[doc.lists[tab_index]].selection() != Some(selected)
            && tab_index == tab
        {
            ui[doc.lists[tab_index]].select(Some(selected));
        }
        refresh_panel(
            ui,
            &doc.panels[tab_index],
            project,
            target.as_ref(),
            panel_x,
            10,
            panel_w,
        );
    }
    let target = rows[tab]
        .get(doc.selected[tab].get())
        .map(|row| Target::new(row.group, row.key.clone()));
    drop(rows);
    let scene = build_preview_scene(project, source, doc, target.as_ref());
    ui[doc.preview]
        .renderer_mut()
        .set_scene(scene, Camera::identity());
    doc.revision.set(project.client_tables_generation());
}

/// The currently selected target in the Client Drawing document.
pub fn current_target(doc: &ClientDrawingDoc, _project: &Project) -> Option<Target> {
    let tab = doc.active_tab.get().min(2);
    let rows = doc.rows.borrow();
    rows[tab]
        .get(doc.selected[tab].get())
        .map(|row| Target::new(row.group, row.key.clone()))
}

/// Target for an open document.
pub fn target_for_document(document: &Document, project: &Project) -> Option<Target> {
    match &document.key {
        DocKey::Gfx(_) => document.gfx.as_ref().and_then(target_for_gfx_document),
        DocKey::Record { table, key } => target_for_record(project, table, key),
        DocKey::ClientDrawing => document
            .client_drawing
            .as_ref()
            .and_then(|doc| current_target(doc, project)),
        _ => None,
    }
}

fn build_preview_scene(
    project: &Project,
    source: &AppBitmapSource,
    doc: &ClientDrawingDoc,
    target: Option<&Target>,
) -> Scene {
    let tab = doc.active_tab.get().min(2);
    let ground = crate::iso_stage::ground_tile(project, source);
    let stage = crate::iso_stage::iso_stage(source, ground, 208, 200);
    let anchor = stage.anchor;
    match tab {
        0 => {
            let (action, direction, frame, gender) = pose_preview_spec(doc, target, project);
            let appearance = Appearance::new(gender);
            let sprites = character_sprites(
                appearance,
                Equipment::none(),
                direction,
                action,
                frame,
                anchor,
                source,
            );
            crate::iso_stage::with_sprites(stage, sprites)
        }
        1 => {
            let mut sprites = npc_preview_sprites(
                1,
                Direction::Down,
                eostudio_render::NpcAction::Stand,
                0,
                anchor,
                None,
                source,
            );
            let table = &project.client_tables;
            let head = table.npc(1).map_or(0, |npc| npc.name_height);
            sprites.extend(eostudio_render::effects::health_bar_sprites(
                source,
                eostudio_render::effects::HealthBarTarget::Npc,
                eostudio_render::effects::HealthBarPose::Normal,
                anchor,
                50,
                0,
            ));
            let mut scene = crate::iso_stage::with_sprites(stage, sprites);
            let tag = eostudio_render::effects::npc_name_position(table, anchor, head, 54, 12);
            let balloon =
                eostudio_render::effects::npc_balloon_position(table, anchor, head, 56, 28);
            for (x, y, w, h, color) in [
                (tag.0, tag.1, 54, 12, [235, 235, 235]),
                (balloon.0, balloon.1, 56, 28, [255, 230, 140]),
            ] {
                for (start, end) in [
                    ((x, y), (x + w, y)),
                    ((x + w, y), (x + w, y + h)),
                    ((x + w, y + h), (x, y + h)),
                    ((x, y + h), (x, y)),
                ] {
                    scene
                        .lines
                        .push(eostudio_render::Line::new(start, end, color, 255));
                }
            }
            scene
        }
        _ => {
            let amount = target
                .and_then(|target| target.key.parse::<i64>().ok())
                .and_then(|index| {
                    let pile = index.checked_sub(1)?;
                    project.client_tables.gold.get(usize::try_from(pile).ok()?)
                })
                .map(|pile| pile.min_amount.max(1))
                .unwrap_or(1);
            let sprites =
                eostudio_render::effects::ground_item_sprites(source, 1, amount, true, anchor);
            crate::iso_stage::with_sprites(stage, sprites)
        }
    }
}

fn pose_preview_spec(
    _doc: &ClientDrawingDoc,
    target: Option<&Target>,
    project: &Project,
) -> (CharacterAction, Direction, u8, Gender) {
    let Some(target) = target else {
        return (CharacterAction::Stand, Direction::Down, 0, Gender::Female);
    };
    if target.group == ClientGroup::Screen
        && let Some(row) = project.client_tables.screen.iter().find(|row| {
            let dir = eostudio_core::client_tables::DIRECTION_KEYS
                .get(row.direction as usize)
                .copied()
                .unwrap_or("down");
            format!("{}.{}", row.action.key(), dir) == target.key
        })
    {
        let direction = match row.direction {
            1 => Direction::Left,
            2 => Direction::Up,
            3 => Direction::Right,
            _ => Direction::Down,
        };
        let action = match row.action {
            ScreenAction::Stand => CharacterAction::Stand,
            ScreenAction::MeleeAttack => CharacterAction::Attack,
            ScreenAction::RangedAttack => CharacterAction::Ranged,
            ScreenAction::WalkBase | ScreenAction::WalkStep => CharacterAction::Walk,
            ScreenAction::SitFloor => CharacterAction::SitFloor,
            ScreenAction::SitChair => CharacterAction::SitChair,
        };
        let frame = match row.action {
            ScreenAction::MeleeAttack | ScreenAction::RangedAttack => 1,
            ScreenAction::WalkBase | ScreenAction::WalkStep => 2,
            _ => 0,
        };
        return (action, direction, frame, Gender::Female);
    }
    if target.group == ClientGroup::Pose {
        let mut parts = target.key.split('.');
        let action = parts.next().and_then(PoseAction::from_key);
        let side = parts.next().and_then(PoseSide::from_key);
        let gender = parts.next().and_then(PoseGender::from_key);
        let direction = match side {
            Some(PoseSide::Back) => Direction::Left,
            _ => Direction::Down,
        };
        let (action, frame) = match action {
            Some(PoseAction::Walk) => (CharacterAction::Walk, 2),
            Some(PoseAction::Attack1) | Some(PoseAction::Attack2) => (CharacterAction::Attack, 1),
            Some(PoseAction::Ranged) => (CharacterAction::Ranged, 1),
            Some(PoseAction::Cast) => (CharacterAction::Cast, 0),
            Some(PoseAction::Chair) => (CharacterAction::SitChair, 0),
            Some(PoseAction::Floor) => (CharacterAction::SitFloor, 0),
            _ => (CharacterAction::Stand, 0),
        };
        let gender = match gender {
            Some(PoseGender::Male) => Gender::Male,
            _ => Gender::Female,
        };
        return (action, direction, frame, gender);
    }
    (CharacterAction::Stand, Direction::Down, 0, Gender::Female)
}

/// Handles one Client Drawing message in the app.
impl App {
    pub(crate) fn handle_client_drawing_message(
        &mut self,
        ui: &mut bevel::Ui<Msg>,
        msg: ClientDrawingMsg,
    ) {
        if self.handle_client_drawing_export_message(ui, msg.clone()) {
            return;
        }
        match msg {
            ClientDrawingMsg::Noop => {}
            ClientDrawingMsg::Resize { doc, width, height } => {
                let changed = if let Some(drawing) = self
                    .documents
                    .iter_mut()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_mut())
                {
                    let changed = drawing.width.get() != width || drawing.height.get() != height;
                    if changed {
                        drawing.width.set(width);
                        drawing.height.set(height);
                    }
                    changed
                } else {
                    false
                };
                if changed {
                    if let Some(drawing) = self
                        .documents
                        .iter()
                        .find(|d| d.key == doc)
                        .and_then(|d| d.client_drawing.as_ref())
                    {
                        layout_document(ui, drawing, width, height);
                    }
                    self.refresh_client_drawing_doc(ui, &doc);
                }
            }
            ClientDrawingMsg::Tab { doc, tab } => {
                if let Some(drawing) = self
                    .documents
                    .iter_mut()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_mut())
                {
                    drawing.active_tab.set(tab.min(2));
                }
                self.refresh_client_drawing_doc(ui, &doc);
            }
            ClientDrawingMsg::SelectRow { doc, tab, row } => {
                if let Some(drawing) = self
                    .documents
                    .iter_mut()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_mut())
                {
                    let tab = tab.min(2);
                    let len = drawing.rows.borrow()[tab].len();
                    if len > 0 {
                        drawing.selected[tab].set(row.min(len - 1));
                    }
                }
                self.refresh_client_drawing_doc(ui, &doc);
            }
            ClientDrawingMsg::SetField { doc, row, value } => {
                self.edit_client_tables_field(ui, &doc, Some((row, None)), value, true);
            }
            ClientDrawingMsg::SetGridField {
                doc,
                row,
                col,
                value,
            } => {
                self.edit_client_tables_field(
                    ui,
                    &doc,
                    Some((row, Some(col))),
                    FieldValue::Int(value),
                    false,
                );
            }
            ClientDrawingMsg::ResetField { doc, row } => {
                self.reset_client_drawing_field(ui, &doc, row);
            }
            ClientDrawingMsg::ResetAll { doc } => {
                self.reset_client_drawing_all(ui, &doc);
            }
            ClientDrawingMsg::ResetOffset {
                doc,
                group,
                key,
                fields,
            } => {
                self.reset_client_offset(ui, &doc, group, &key, &fields);
            }
            ClientDrawingMsg::ExportOpen
            | ClientDrawingMsg::ExportFormat(_)
            | ClientDrawingMsg::ExportOutput(_)
            | ClientDrawingMsg::ExportBrowse
            | ClientDrawingMsg::ExportCategory { .. }
            | ClientDrawingMsg::ExportChangedOnly(_)
            | ClientDrawingMsg::ExportStart
            | ClientDrawingMsg::ExportResult(_) => {}
        }
    }

    fn edit_client_tables_field(
        &mut self,
        ui: &mut bevel::Ui<Msg>,
        doc: &DocKey,
        target: Option<(usize, Option<usize>)>,
        value: FieldValue,
        coalesce: bool,
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let Some(index) = self.documents.iter().position(|d| &d.key == doc) else {
            return;
        };
        let Some(target_entry) = target_for_document(&self.documents[index], &project) else {
            return;
        };
        let field = match target {
            Some((row, None)) => fields_for(target_entry.group, &target_entry.key)
                .get(row)
                .map(|def| def.field.clone()),
            Some((row, Some(col))) => effect_grid_field(row, col),
            None => None,
        };
        let Some(field) = field else {
            return;
        };
        let before = project.client_tables.clone();
        let mut after = before.clone();
        if !after.set_field(target_entry.group, &target_entry.key, &field, value) {
            return;
        }
        let edit_key = Some((target_entry.group, target_entry.key.clone(), field.clone()));
        if let Some(document) = self.documents.get_mut(index) {
            if coalesce {
                if document.last_client_tables_field != edit_key {
                    document.undo.seal();
                }
                document.last_client_tables_field = edit_key;
            } else {
                document.last_client_tables_field = None;
            }
        }
        let command = eostudio_core::edit::Command::SetClientTables { before, after };
        if let Err(error) = self.execute_command(ui, doc, command, coalesce) {
            crate::shell::status::set_message(ui, self.status, error);
            return;
        }
        self.refresh_after_client_tables_edit(ui);
    }

    fn reset_client_drawing_field(&mut self, ui: &mut bevel::Ui<Msg>, doc: &DocKey, row: usize) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let Some(index) = self.documents.iter().position(|d| &d.key == doc) else {
            return;
        };
        let Some(target_entry) = target_for_document(&self.documents[index], &project) else {
            return;
        };
        let Some(field) = fields_for(target_entry.group, &target_entry.key)
            .get(row)
            .map(|def| def.field.clone())
        else {
            return;
        };
        let before = project.client_tables.clone();
        let mut after = before.clone();
        if !after.reset_field(target_entry.group, &target_entry.key, &field) {
            return;
        }
        if let Some(document) = self.documents.get_mut(index) {
            document.last_client_tables_field = None;
        }
        let command = eostudio_core::edit::Command::SetClientTables { before, after };
        if let Err(error) = self.execute_command(ui, doc, command, false) {
            crate::shell::status::set_message(ui, self.status, error);
            return;
        }
        self.refresh_after_client_tables_edit(ui);
    }

    fn reset_client_drawing_all(&mut self, ui: &mut bevel::Ui<Msg>, doc: &DocKey) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let Some(index) = self.documents.iter().position(|d| &d.key == doc) else {
            return;
        };
        let Some(target_entry) = target_for_document(&self.documents[index], &project) else {
            return;
        };
        let before = project.client_tables.clone();
        let mut after = before.clone();
        if !after.reset_entry(target_entry.group, &target_entry.key) {
            return;
        }
        if let Some(document) = self.documents.get_mut(index) {
            document.last_client_tables_field = None;
        }
        let command = eostudio_core::edit::Command::SetClientTables { before, after };
        if let Err(error) = self.execute_command(ui, doc, command, false) {
            crate::shell::status::set_message(ui, self.status, error);
            return;
        }
        self.refresh_after_client_tables_edit(ui);
    }

    pub(crate) fn refresh_client_drawing_doc(&mut self, ui: &mut bevel::Ui<Msg>, doc: &DocKey) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let Some(source) = self.bitmaps.as_ref().cloned() else {
            return;
        };
        if let Some(drawing) = self
            .documents
            .iter()
            .find(|d| &d.key == doc)
            .and_then(|d| d.client_drawing.as_ref())
        {
            refresh_document(ui, drawing, &project, &source);
        }
    }

    pub(crate) fn refresh_client_drawing_documents(&mut self, ui: &mut bevel::Ui<Msg>) {
        let keys: Vec<DocKey> = self
            .documents
            .iter()
            .filter(|document| document.client_drawing.is_some())
            .map(|document| document.key.clone())
            .collect();
        for key in keys {
            self.refresh_client_drawing_doc(ui, &key);
        }
    }

    /// Synchronises the shared drawing values and rebuilds every open preview
    /// after an edit.
    pub(crate) fn refresh_after_client_tables_edit(&mut self, ui: &mut bevel::Ui<Msg>) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let generation = open.project.client_tables_generation();
        let tables = open.project.client_tables.clone();
        if let Some(source) = self.bitmaps.as_ref() {
            source.set_client_tables(&tables);
        }
        self.bitmaps_tables_generation = generation;
        self.refresh_open_record_editors(ui);
        self.refresh_client_drawing_previews(ui);
        self.refresh_client_drawing_documents(ui);
        self.schedule_validation(ui, None, false);
        self.refresh_commands(ui);
    }
}
