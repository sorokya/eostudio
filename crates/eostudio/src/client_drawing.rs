//! Client Drawing editor widgets shared by graphics documents, record
//! previews and the Client Drawing document.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use bevel::{
    Align, Button, Canvas, CheckBox, ColorRole, ComboBox, ComboStyle, Grid, GridColumn, GroupBox,
    Handle, Label, LinkLabel, ListBox, PageControl, Panel, PickList, PickRow, ScrollBox, SpinEdit,
    TabSheet, TextColor, Ui, Viewport,
};
use eostudio_core::client_tables::{
    ClientConstant, ClientGroup, DIRECTION_KEYS, FieldValue, PlaceId, PoseAction, PoseGender,
    PoseSide, ScreenAction,
};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::Role;
use eostudio_render::CharacterAction;
use eostudio_render::Direction;
use eostudio_render::effects::HealthBarPose;
use eostudio_render::gpu::SceneViewport;

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::client_view::{
    self, ClientSubject, ClientToolbar, ClientView, ClientViewEvent, EffectTarget, LabelActor,
};
use crate::documents::{DocKey, Document};
use crate::msg::{ClientDrawingMsg, ClientViewAction, Msg};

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
    Int {
        min: i32,
        max: i32,
    },
    Bool,
    Choice(Vec<&'static str>),
    /// A graphics-library entry number, chosen with the shared graphic picker.
    Graphic {
        file: String,
        ground: bool,
        offset: i64,
    },
    /// A style number whose choices are shown as pictures.
    PictureChoice(PictureChoiceKind),
}

/// Which picture choice a panel field uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureChoiceKind {
    SwingEffect,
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

    fn graphic(field: &str, label: &str, file: &str, ground: bool, offset: i64) -> Self {
        Self {
            field: field.to_owned(),
            label: label.to_owned(),
            kind: FieldKind::Graphic {
                file: file.to_owned(),
                ground,
                offset,
            },
        }
    }

    fn picture_choice(field: &str, label: &str, kind: PictureChoiceKind) -> Self {
        Self {
            field: field.to_owned(),
            label: label.to_owned(),
            kind: FieldKind::PictureChoice(kind),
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
            FieldDef::picture_choice(
                "swing_effect",
                "Swing Effect",
                PictureChoiceKind::SwingEffect,
            ),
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
                ("kind", "Extra Part 1"),
                ("kind_late", "Extra Part 2"),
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
            FieldDef::graphic("graphic", "Picture", "gfx023", true, -1),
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
    /// Y value spinner of a compact paired X/Y row.
    pub spin_y: Option<Handle<SpinEdit<Msg>>>,
    pub axis_x: Option<Handle<Label>>,
    pub axis_y: Option<Handle<Label>>,
    pub pick: Option<Handle<LinkLabel<Msg>>>,
    /// Picture button for a graphics-library entry field.
    pub graphic: Option<Handle<Button<Msg>>>,
    /// Picture-choice button and its popup list.
    pub picture_choice: Option<Handle<Button<Msg>>>,
    pub picture_pick: Option<Handle<PickList<Msg>>>,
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
            .with_hint("Reset every value to the client default")
            .with_accessible_name("Reset all values to the client default")
            .bounds(232, 15, 78, 21)
            .on_click(Msg::ClientDrawing(ClientDrawingMsg::ResetAll {
                doc: doc.clone(),
            })),
    );
    let mut rows = Vec::with_capacity(max_rows);
    for _ in 0..max_rows {
        let label = ui.add(
            group,
            Label::new("")
                .show_accel_char(false)
                .auto_size(false)
                .bounds(0, 0, 100, 14),
        );
        let row_index = rows.len();
        let spin = ui.add(
            group,
            SpinEdit::new()
                .range(-512, 512)
                .with_value(0)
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
                .with_hint("Reset to client default")
                .bounds(0, 0, 46, 21)
                .on_click(Msg::ClientDrawing(ClientDrawingMsg::ResetField {
                    doc: doc.clone(),
                    row: row_index,
                })),
        );
        let graphic = ui.add(
            group,
            Button::new("")
                .with_hint("Choose a graphic")
                .bounds(0, 0, 48, 20)
                .visible(false)
                .on_click(Msg::ClientDrawing(ClientDrawingMsg::OpenGraphicPicker {
                    doc: doc.clone(),
                    row: row_index,
                })),
        );
        let picture_choice = ui.add(
            group,
            Button::new("")
                .with_hint("Choose a picture")
                .bounds(0, 0, 56, 20)
                .visible(false)
                .on_click(Msg::ClientDrawing(ClientDrawingMsg::OpenPictureChoice {
                    doc: doc.clone(),
                    row: row_index,
                })),
        );
        let picture_pick = ui.add(
            group,
            PickList::new()
                .image_size(32)
                .visible_rows(7)
                .width(200)
                .with_placeholder("Filter pictures")
                .on_pick({
                    let doc = doc.clone();
                    move |choice| {
                        Msg::ClientDrawing(ClientDrawingMsg::PickPictureChoice {
                            doc: doc.clone(),
                            row: row_index,
                            choice,
                        })
                    }
                }),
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
            spin_y: None,
            axis_x: None,
            axis_y: None,
            pick: None,
            graphic: Some(graphic),
            picture_choice: Some(picture_choice),
            picture_pick: Some(picture_pick),
        });
    }
    let grid = with_grid.then(|| {
        let mut builder = Grid::new()
            .with_accessible_name("Effect frame positions")
            .header(true)
            .row_select(false)
            .indicator(false)
            .with_row_height(16)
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
        builder = builder.column(GridColumn::new("Frame").with_width(44).read_only());
        if grid_wide {
            for title in &EFFECT_GRID_COLUMNS[1..] {
                builder = builder.column(GridColumn::new(*title).with_width(84));
            }
        } else {
            for title in &EFFECT_GRID_COLUMNS_NARROW[1..] {
                builder = builder.column(GridColumn::new(*title).with_width(51));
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

/// Builds the compact paired X/Y panel used by the Client Drawing document.
pub fn build_document_panel<P: bevel::Container>(
    ui: &mut Ui<Msg>,
    parent: Handle<P>,
    doc: &DocKey,
    max_rows: usize,
) -> ClientDrawingPanel {
    let group = ui.add(
        parent,
        GroupBox::new("Client Drawing").bounds(0, 0, 300, 160),
    );
    let hint = ui.add(
        group,
        Label::new("")
            .visible(false)
            .show_accel_char(false)
            .bounds(8, 17, 200, 14),
    );
    let reset_all = ui.add(
        group,
        Button::new("Reset All")
            .with_hint("Reset every value to the client default")
            .with_accessible_name("Reset all values to the client default")
            .bounds(220, 14, 72, 20)
            .on_click(Msg::ClientDrawing(ClientDrawingMsg::ResetDocumentAll {
                doc: doc.clone(),
            })),
    );
    let mut rows = Vec::with_capacity(max_rows);
    for _ in 0..max_rows {
        let row_index = rows.len();
        let label = ui.add(
            group,
            Label::new("")
                .show_accel_char(false)
                .auto_size(false)
                .bounds(0, 0, 100, 14),
        );
        let pick = ui.add(
            group,
            LinkLabel::new("")
                .auto_size(false)
                .with_accessible_name("Pick row")
                .bounds(0, 0, 100, 14)
                .on_click(Msg::ClientDrawing(ClientDrawingMsg::SelectDocumentRow {
                    doc: doc.clone(),
                    row: row_index,
                })),
        );
        let axis_x = ui.add(
            group,
            Label::new("X")
                .show_accel_char(false)
                .visible(false)
                .bounds(0, 0, 10, 14),
        );
        let axis_y = ui.add(
            group,
            Label::new("Y")
                .show_accel_char(false)
                .visible(false)
                .bounds(0, 0, 10, 14),
        );
        let spin = ui.add(
            group,
            SpinEdit::new()
                .range(-512, 512)
                .with_value(0)
                .bounds(0, 0, 48, 21)
                .on_change({
                    let doc = doc.clone();
                    move |value| {
                        Msg::ClientDrawing(ClientDrawingMsg::SetDocumentField {
                            doc: doc.clone(),
                            row: row_index,
                            axis: 0,
                            value: FieldValue::Int(i64::from(value)),
                        })
                    }
                }),
        );
        let spin_y = ui.add(
            group,
            SpinEdit::new()
                .range(-512, 512)
                .with_value(0)
                .bounds(0, 0, 48, 21)
                .on_change({
                    let doc = doc.clone();
                    move |value| {
                        Msg::ClientDrawing(ClientDrawingMsg::SetDocumentField {
                            doc: doc.clone(),
                            row: row_index,
                            axis: 1,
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
                        Msg::ClientDrawing(ClientDrawingMsg::SetDocumentField {
                            doc: doc.clone(),
                            row: row_index,
                            axis: 0,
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
                        Msg::ClientDrawing(ClientDrawingMsg::SetDocumentField {
                            doc: doc.clone(),
                            row: row_index,
                            axis: 0,
                            value: FieldValue::Int(i64::from(value.unwrap_or(0) as i32)),
                        })
                    }
                }),
        );
        let reset = ui.add(
            group,
            Button::new("Reset")
                .with_hint("Reset to client default")
                .bounds(0, 0, 42, 21)
                .on_click(Msg::ClientDrawing(ClientDrawingMsg::ResetDocumentRow {
                    doc: doc.clone(),
                    row: row_index,
                })),
        );
        let graphic = ui.add(
            group,
            Button::new("")
                .with_hint("Choose a graphic")
                .bounds(0, 0, 48, 20)
                .visible(false)
                .on_click(Msg::ClientDrawing(ClientDrawingMsg::OpenGraphicPicker {
                    doc: doc.clone(),
                    row: row_index,
                })),
        );
        let picture_choice = ui.add(
            group,
            Button::new("")
                .with_hint("Choose a picture")
                .bounds(0, 0, 56, 20)
                .visible(false)
                .on_click(Msg::ClientDrawing(ClientDrawingMsg::OpenPictureChoice {
                    doc: doc.clone(),
                    row: row_index,
                })),
        );
        let picture_pick = ui.add(
            group,
            PickList::new()
                .image_size(32)
                .visible_rows(7)
                .width(200)
                .with_placeholder("Filter pictures")
                .on_pick({
                    let doc = doc.clone();
                    move |choice| {
                        Msg::ClientDrawing(ClientDrawingMsg::PickPictureChoice {
                            doc: doc.clone(),
                            row: row_index,
                            choice,
                        })
                    }
                }),
        );
        for handle in [spin, spin_y] {
            ui[handle].set_visible(false);
        }
        ui[check].set_visible(false);
        ui[combo].set_visible(false);
        ui[reset].set_visible(false);
        rows.push(PanelRow {
            label,
            spin,
            check,
            combo,
            reset,
            field: RefCell::new(FieldDef::int("", "", 0, 0)),
            spin_y: Some(spin_y),
            axis_x: Some(axis_x),
            axis_y: Some(axis_y),
            pick: Some(pick),
            graphic: Some(graphic),
            picture_choice: Some(picture_choice),
            picture_pick: Some(picture_pick),
        });
    }
    ClientDrawingPanel {
        group,
        hint,
        reset_all,
        rows,
        grid: None,
        grid_wide: false,
        compact: true,
        height: Cell::new(160),
    }
}

/// One field in a compact document row.
#[derive(Debug, Clone)]
struct DocFieldDef {
    group: ClientGroup,
    key: String,
    field: String,
    kind: FieldKind,
}

/// One row of the compact document numbers block.
#[derive(Debug, Clone)]
struct DocRowDef {
    label: String,
    x: DocFieldDef,
    y: Option<DocFieldDef>,
}

fn rows_from_fields(
    group: ClientGroup,
    key: &str,
    defs: Vec<FieldDef>,
    pair_label: Option<&str>,
    single_label: Option<&str>,
) -> Vec<DocRowDef> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < defs.len() {
        let def = &defs[index];
        let pair_y = def
            .field
            .strip_suffix("_x")
            .map(|prefix| format!("{prefix}_y"))
            .or_else(|| (def.field == "x").then(|| "y".to_owned()));
        if let Some(expected_y) = pair_y
            && index + 1 < defs.len()
            && defs[index + 1].field == expected_y
        {
            let y = &defs[index + 1];
            let label = pair_label.map(str::to_owned).unwrap_or_else(|| {
                def.label
                    .strip_suffix(" X")
                    .unwrap_or(&def.label)
                    .to_owned()
            });
            out.push(DocRowDef {
                label,
                x: DocFieldDef {
                    group,
                    key: key.to_owned(),
                    field: def.field.clone(),
                    kind: def.kind.clone(),
                },
                y: Some(DocFieldDef {
                    group,
                    key: key.to_owned(),
                    field: y.field.clone(),
                    kind: y.kind.clone(),
                }),
            });
            index += 2;
            continue;
        }
        let label = if out.is_empty() {
            single_label.unwrap_or(&def.label).to_owned()
        } else {
            def.label.clone()
        };
        out.push(DocRowDef {
            label,
            x: DocFieldDef {
                group,
                key: key.to_owned(),
                field: def.field.clone(),
                kind: def.kind.clone(),
            },
            y: None,
        });
        index += 1;
    }
    out
}

fn screen_actions_for_pose(action: PoseAction) -> Vec<(ScreenAction, &'static str)> {
    match action {
        PoseAction::Stand => vec![(ScreenAction::Stand, "Whole Figure")],
        PoseAction::Walk => vec![
            (ScreenAction::WalkBase, "Whole Figure"),
            (ScreenAction::WalkStep, "Per Walk Step"),
        ],
        PoseAction::Attack1 => vec![(ScreenAction::Stand, "Whole Figure")],
        PoseAction::Attack2 => vec![(ScreenAction::MeleeAttack, "Whole Figure")],
        PoseAction::Ranged => vec![(ScreenAction::RangedAttack, "Whole Figure")],
        PoseAction::Cast => vec![(ScreenAction::Stand, "Whole Figure")],
        PoseAction::Chair => vec![(ScreenAction::SitChair, "Whole Figure")],
        PoseAction::Floor => vec![(ScreenAction::SitFloor, "Whole Figure")],
    }
}

fn document_rows(doc: &ClientDrawingDoc, project: &Project, tab: usize) -> Vec<DocRowDef> {
    let tab = tab.min(2);
    let rows = doc.rows.borrow();
    let Some(row) = rows
        .get(tab)
        .and_then(|rows| rows.get(doc.selected[tab].get()))
    else {
        return Vec::new();
    };
    match tab {
        0 => {
            let Some(action) = PoseAction::from_key(&row.key) else {
                return Vec::new();
            };
            let mut out = Vec::new();
            let direction = doc.pose_direction.get();
            let direction_key = DIRECTION_KEYS
                .get(direction.as_u8() as usize)
                .copied()
                .unwrap_or("down");
            for (screen, label) in screen_actions_for_pose(action) {
                let key = format!("{}.{}", screen.key(), direction_key);
                out.extend(rows_from_fields(
                    ClientGroup::Screen,
                    &key,
                    fields_for(ClientGroup::Screen, &key),
                    Some(label),
                    None,
                ));
            }
            let key = format!(
                "{}.{}.{}",
                action.key(),
                doc.pose_side.get().key(),
                doc.pose_gender.get().key()
            );
            out.extend(rows_from_fields(
                ClientGroup::Pose,
                &key,
                fields_for(ClientGroup::Pose, &key),
                None,
                None,
            ));
            out
        }
        1 => {
            if row.heading {
                return Vec::new();
            }
            let pair = |key: &str, label: &str| {
                rows_from_fields(
                    ClientGroup::Place,
                    key,
                    fields_for(ClientGroup::Place, key),
                    Some(label),
                    None,
                )
            };
            match row.position {
                PositionRowKind::NpcHealth => {
                    let mut out = pair(PlaceId::NpcHealth.key(), "Health Bar");
                    out.extend(pair(PlaceId::NpcHealthFill.key(), "Fill"));
                    out
                }
                PositionRowKind::NpcDamage => {
                    let mut out = pair(PlaceId::NpcDamageMiss.key(), "Miss");
                    out.extend(pair(PlaceId::NpcDamageDigits.key(), "Damage Digits"));
                    out
                }
                PositionRowKind::PlayerHealth => {
                    let key = match doc.position_pose.get() {
                        HealthBarPose::Normal => PlaceId::PlayerHealth.key(),
                        HealthBarPose::Floor => PlaceId::PlayerHealthFloor.key(),
                        HealthBarPose::Chair => PlaceId::PlayerHealthChair.key(),
                    };
                    let mut out = pair(key, "Health Bar");
                    out.extend(pair(PlaceId::PlayerHealthFill.key(), "Fill"));
                    out
                }
                PositionRowKind::PlayerDamage => {
                    let (miss, digits) = match doc.position_pose.get() {
                        HealthBarPose::Normal => (
                            PlaceId::PlayerDamageMiss.key(),
                            PlaceId::PlayerDamageDigits.key(),
                        ),
                        HealthBarPose::Floor => (
                            PlaceId::PlayerDamageFloorMiss.key(),
                            PlaceId::PlayerDamageFloorDigits.key(),
                        ),
                        HealthBarPose::Chair => (
                            PlaceId::PlayerDamageChairMiss.key(),
                            PlaceId::PlayerDamageChairDigits.key(),
                        ),
                    };
                    let mut out = pair(miss, "Miss");
                    out.extend(pair(digits, "Damage Digits"));
                    out
                }
                PositionRowKind::Item => {
                    let mut out = pair(PlaceId::ItemAnchor.key(), "Position");
                    out.extend(pair(PlaceId::ItemName.key(), "Name Tag"));
                    out
                }
                PositionRowKind::Swing => {
                    let mut out = pair(PlaceId::SwingAnchor.key(), "Position");
                    for (id, label) in [
                        (PlaceId::SwingDown, "Down"),
                        (PlaceId::SwingLeft, "Left"),
                        (PlaceId::SwingUp, "Up"),
                        (PlaceId::SwingRight, "Right"),
                    ] {
                        out.extend(pair(id.key(), label));
                    }
                    out
                }
                PositionRowKind::None => match row.group {
                    ClientGroup::Place => rows_from_fields(
                        ClientGroup::Place,
                        &row.key,
                        fields_for(ClientGroup::Place, &row.key),
                        Some(&row.label),
                        None,
                    ),
                    ClientGroup::Constant => rows_from_fields(
                        ClientGroup::Constant,
                        &row.key,
                        fields_for(ClientGroup::Constant, &row.key),
                        None,
                        Some(&row.label),
                    ),
                    _ => Vec::new(),
                },
            }
        }
        _ => {
            let _ = project;
            rows_from_fields(
                ClientGroup::Gold,
                &row.key,
                fields_for(ClientGroup::Gold, &row.key),
                None,
                None,
            )
        }
    }
}

fn gold_picture_resource(graphic: i32) -> Option<u32> {
    u32::try_from(i64::from(graphic).checked_mul(2)?.checked_add(101)?).ok()
}

fn gold_amount_label(min_amount: i64) -> String {
    let amount = usize::try_from(min_amount.max(0)).unwrap_or(0);
    format!("From {}", crate::display::grouped_number(amount))
}

fn crop_visible_image(image: bevel::Image) -> Option<bevel::Image> {
    let width = image.width() as i32;
    let height = image.height() as i32;
    let rgba = image.rgba();
    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = -1;
    let mut max_y = -1;
    for y in 0..height {
        for x in 0..width {
            let at = ((y * width + x) * 4) as usize;
            if rgba.get(at + 3).copied().unwrap_or(0) != 0 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if max_x < min_x || max_y < min_y {
        return None;
    }
    let crop_w = (max_x - min_x + 1) as u32;
    let crop_h = (max_y - min_y + 1) as u32;
    let mut pixels = Vec::with_capacity((crop_w * crop_h * 4) as usize);
    for y in min_y..=max_y {
        let start = ((y * width + min_x) * 4) as usize;
        let end = start + crop_w as usize * 4;
        pixels.extend_from_slice(rgba.get(start..end)?);
    }
    bevel::Image::from_rgba(crop_w, crop_h, pixels).ok()
}

fn gold_picture_image(
    source: &AppBitmapSource,
    graphic: i32,
    max_height: u32,
) -> Option<bevel::Image> {
    let resource = gold_picture_resource(graphic)?;
    let bitmap = eostudio_render::BitmapRef::new(23, resource);
    let image = crate::gfx_preview::bitmap_thumbnail(source, bitmap, None, None)?;
    let cropped = crop_visible_image(image)?;
    Some(eostudio::thumbs::fit_image_height(cropped, max_height))
}

fn picture_choice_count(kind: PictureChoiceKind) -> usize {
    match kind {
        PictureChoiceKind::SwingEffect => 9,
    }
}

fn picture_choice_value(kind: PictureChoiceKind, value: Option<FieldValue>) -> usize {
    value
        .and_then(FieldValue::as_i64)
        .unwrap_or(0)
        .clamp(0, picture_choice_count(kind).saturating_sub(1) as i64) as usize
}

fn picture_choice_label(kind: PictureChoiceKind, choice: usize) -> String {
    match kind {
        PictureChoiceKind::SwingEffect => format!("Swing {choice}"),
    }
}

fn picture_choice_hint(kind: PictureChoiceKind, choice: usize) -> String {
    match kind {
        PictureChoiceKind::SwingEffect => {
            format!("Swing Effect {choice} - click to choose a picture")
        }
    }
}

/// The picture for one `gfx002` resource 140 swing effect row
/// (`K/Gfx_interface.cpp:580-589`; `K/Sys_weaponmap.cpp:8-12`). Row 0 is a drawn
/// effect (weapons not listed use group 0), not none.
fn swing_effect_choice_image(
    source: &AppBitmapSource,
    project: &Project,
    choice: usize,
    max_height: u32,
) -> Option<bevel::Image> {
    let cell = project
        .client_tables
        .constant(ClientConstant::SwingCellSize);
    let cell = u32::try_from(cell)
        .ok()
        .filter(|cell| *cell > 0)
        .unwrap_or(58);
    let row = u32::try_from(choice).ok()?;
    let bitmap = eostudio_render::BitmapRef::new(2, 140);
    let image = crate::gfx_preview::bitmap_thumbnail(
        source,
        bitmap,
        Some((0, row.checked_mul(cell)?, cell, cell)),
        None,
    )?;
    let cropped = crop_visible_image(image)?;
    Some(eostudio::thumbs::fit_image_height(cropped, max_height))
}

fn graphic_field_image(
    source: &AppBitmapSource,
    file: &str,
    stored: i64,
    ground: bool,
    offset: i64,
    max_height: u32,
) -> Option<bevel::Image> {
    let image = if ground && file == eostudio_core::gfx_ids::GFX_ITEMS {
        let graphic = i32::try_from(stored).ok()?;
        return gold_picture_image(source, graphic, max_height);
    } else {
        let entry = stored.checked_sub(offset)?;
        crate::editor::record::graphic_field_thumbnail(source, file, entry)?
    };
    Some(eostudio::thumbs::fit_image_height(image, max_height))
}

fn refresh_gold_list(
    ui: &mut Ui<Msg>,
    doc: &ClientDrawingDoc,
    project: &Project,
    source: &AppBitmapSource,
) {
    let labels: Vec<String> = project
        .client_tables
        .gold
        .iter()
        .map(|pile| gold_amount_label(pile.min_amount))
        .collect();
    let images: Vec<Option<bevel::Image>> = project
        .client_tables
        .gold
        .iter()
        .map(|pile| gold_picture_image(source, pile.graphic, 24))
        .collect();
    ui[doc.lists[2]].set_items(labels.clone());
    ui[doc.lists[2]].set_row_images(images);
    let mut rows = doc.rows.borrow_mut();
    for (row, label) in rows[2].iter_mut().zip(labels) {
        row.label = label;
    }
}

/// Refreshes the compact paired numbers block for the document.
fn refresh_document_panel(
    ui: &mut Ui<Msg>,
    panel: &ClientDrawingPanel,
    project: &Project,
    source: &AppBitmapSource,
    defs: &[DocRowDef],
    selected_row: usize,
    width: i32,
) -> i32 {
    let width = width.max(220);
    if defs.is_empty() {
        ui[panel.group].set_visible(false);
        panel.height.set(0);
        return 0;
    }
    ui[panel.group].set_visible(true);
    let header_h = 30;
    let control_h = 20;
    let visible = defs.len().min(panel.rows.len());
    let row_heights: Vec<i32> = defs
        .iter()
        .take(visible)
        .map(|def| {
            if matches!(
                def.x.kind,
                FieldKind::Graphic { .. } | FieldKind::PictureChoice(_)
            ) {
                42
            } else {
                22
            }
        })
        .collect();
    let total_rows_h: i32 = row_heights.iter().sum();
    let reset_y = header_h + total_rows_h + 2;
    let height = reset_y + 20 + 4;
    ui[panel.group].set_bounds(4, 4, width, height);
    panel.height.set(height);
    ui[panel.hint].set_visible(false);
    ui[panel.reset_all].set_bounds(width - 8 - 72, reset_y, 72, 20);
    let tables = &project.client_tables;
    let mut any_changed = false;
    let mut ry = header_h;
    for (index, def) in defs.iter().take(visible).enumerate() {
        let row_h = row_heights.get(index).copied().unwrap_or(22);
        let changed_x = tables.field_changed(def.x.group, &def.x.key, &def.x.field);
        let changed_y = def
            .y
            .as_ref()
            .is_some_and(|y| tables.field_changed(y.group, &y.key, &y.field));
        let changed = changed_x || changed_y;
        any_changed |= changed;
        let row = &panel.rows[index];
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
        if ui[row.label].is_bold() != (index == selected_row) {
            ui[row.label].set_bold(index == selected_row);
        }
        ui[row.label].set_visible(true);
        ui[row.reset].set_visible(true);
        ui[row.reset].set_enabled(changed);
        let name = format!("{} Reset", def.label);
        if ui[row.reset].accessible_name() != Some(name.as_str()) {
            ui[row.reset].set_accessible_name(name);
        }
        let target_name = target_name(project, &Target::new(def.x.group, def.x.key.clone()));
        let paired_int = def.y.is_some() && matches!(def.x.kind, FieldKind::Int { .. });
        if paired_int {
            let y_def = def.y.as_ref().expect("paired y");
            let spin_w = 48;
            let axis_w = 10;
            let reset_w = 42;
            let controls_w = axis_w * 2 + spin_w * 2 + reset_w + 10;
            let label_w = (width - 16 - controls_w).clamp(54, 170);
            let label_x = 8;
            let axis_x_x = label_x + label_w + 4;
            let spin_x = axis_x_x + axis_w;
            let axis_y_x = spin_x + spin_w + 3;
            let spin_y_x = axis_y_x + axis_w;
            let reset_x = spin_y_x + spin_w + 4;
            ui[row.label].set_bounds(label_x, ry + 3, label_w, 14);
            if let Some(pick) = row.pick {
                ui[pick].set_visible(true);
                ui[pick].set_bounds(label_x, ry + 3, label_w, 14);
            }
            if let (Some(axis_x), Some(axis_y)) = (row.axis_x, row.axis_y) {
                ui[axis_x].set_visible(true);
                ui[axis_y].set_visible(true);
                ui[axis_x].set_bounds(axis_x_x, ry + 3, axis_w, 14);
                ui[axis_y].set_bounds(axis_y_x, ry + 3, axis_w, 14);
            }
            ui[row.spin].set_visible(true);
            ui[row.check].set_visible(false);
            ui[row.combo].set_visible(false);
            if let Some(graphic) = row.graphic {
                ui[graphic].set_visible(false);
            }
            ui[row.spin].set_bounds(spin_x, ry, spin_w, control_h);
            let FieldKind::Int { min, max } = def.x.kind else {
                unreachable!()
            };
            if ui[row.spin].min() != min || ui[row.spin].max() != max {
                ui[row.spin].set_range(min, max);
            }
            let value_x = tables
                .field_value(def.x.group, &def.x.key, &def.x.field)
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .clamp(i64::from(min), i64::from(max)) as i32;
            if ui[row.spin].value() != value_x {
                ui[row.spin].set_value(value_x);
            }
            let name_x = format!("{} X {target_name}", def.label);
            if ui[row.spin].accessible_name() != Some(name_x.as_str()) {
                ui[row.spin].set_accessible_name(name_x);
            }
            if let Some(spin_y) = row.spin_y {
                ui[spin_y].set_visible(true);
                ui[spin_y].set_bounds(spin_y_x, ry, spin_w, control_h);
                let FieldKind::Int { min, max } = y_def.kind else {
                    unreachable!()
                };
                if ui[spin_y].min() != min || ui[spin_y].max() != max {
                    ui[spin_y].set_range(min, max);
                }
                let value_y = tables
                    .field_value(y_def.group, &y_def.key, &y_def.field)
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
                    .clamp(i64::from(min), i64::from(max)) as i32;
                if ui[spin_y].value() != value_y {
                    ui[spin_y].set_value(value_y);
                }
                let name_y = format!("{} Y {target_name}", def.label);
                if ui[spin_y].accessible_name() != Some(name_y.as_str()) {
                    ui[spin_y].set_accessible_name(name_y);
                }
            }
            ui[row.reset].set_bounds(reset_x, ry, reset_w, control_h);
        } else {
            if let Some(spin_y) = row.spin_y {
                ui[spin_y].set_visible(false);
            }
            if let (Some(axis_x), Some(axis_y)) = (row.axis_x, row.axis_y) {
                ui[axis_x].set_visible(false);
                ui[axis_y].set_visible(false);
            }
            let control_w = match def.x.kind {
                FieldKind::Int { .. } | FieldKind::Bool => 58,
                FieldKind::Choice(_) => 104,
                FieldKind::Graphic { .. } | FieldKind::PictureChoice(_) => 56,
            };
            let reset_w = 42;
            let label_w = (width - 16 - control_w - reset_w - 10).clamp(60, 180);
            let label_y = ry + (row_h - 14) / 2;
            let control_y = if row_h > control_h {
                ry + (row_h - control_h) / 2
            } else {
                ry
            };
            ui[row.label].set_bounds(8, label_y, label_w, 14);
            if let Some(pick) = row.pick {
                ui[pick].set_visible(true);
                ui[pick].set_bounds(8, label_y, label_w, 14);
            }
            let control_x = 8 + label_w + 4;
            let reset_x = control_x + control_w + 4;
            ui[row.reset].set_bounds(reset_x, control_y, reset_w, control_h);
            let value = tables.field_value(def.x.group, &def.x.key, &def.x.field);
            let spin_name = format!("{} {target_name}", def.label);
            if let Some(graphic) = row.graphic {
                ui[graphic].set_visible(false);
            }
            if let Some(button) = row.picture_choice {
                ui[button].set_visible(false);
            }
            match &def.x.kind {
                FieldKind::Int { min, max } => {
                    ui[row.spin].set_visible(true);
                    ui[row.check].set_visible(false);
                    ui[row.combo].set_visible(false);
                    ui[row.spin].set_bounds(control_x, control_y, 58, control_h);
                    if ui[row.spin].min() != *min || ui[row.spin].max() != *max {
                        ui[row.spin].set_range(*min, *max);
                    }
                    let number = value
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0)
                        .clamp(i64::from(*min), i64::from(*max))
                        as i32;
                    if ui[row.spin].value() != number {
                        ui[row.spin].set_value(number);
                    }
                    if ui[row.spin].accessible_name() != Some(spin_name.as_str()) {
                        ui[row.spin].set_accessible_name(spin_name);
                    }
                }
                FieldKind::Bool => {
                    ui[row.spin].set_visible(false);
                    ui[row.check].set_visible(true);
                    ui[row.combo].set_visible(false);
                    ui[row.check].set_bounds(control_x, control_y + 1, 17, 17);
                    let checked = value.and_then(|v| v.as_bool()).unwrap_or(false);
                    if ui[row.check].is_checked() != checked {
                        ui[row.check].set_checked(checked);
                    }
                    let name = format!("{} {target_name}", def.label);
                    if ui[row.check].accessible_name() != Some(name.as_str()) {
                        ui[row.check].set_accessible_name(name);
                    }
                }
                FieldKind::Choice(labels) => {
                    ui[row.spin].set_visible(false);
                    ui[row.check].set_visible(false);
                    ui[row.combo].set_visible(true);
                    ui[row.combo].set_bounds(control_x, control_y, 104, control_h);
                    if ui[row.combo].len() != labels.len() {
                        ui[row.combo].set_items(labels.iter().copied());
                    }
                    let choice = value
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0)
                        .clamp(0, labels.len().saturating_sub(1) as i64)
                        as usize;
                    if ui[row.combo].selected() != Some(choice) {
                        ui[row.combo].set_selected(Some(choice));
                    }
                    let name = format!("{} {target_name}", def.label);
                    if ui[row.combo].accessible_name() != Some(name.as_str()) {
                        ui[row.combo].set_accessible_name(name);
                    }
                }
                FieldKind::Graphic {
                    file,
                    ground,
                    offset,
                } => {
                    ui[row.spin].set_visible(false);
                    ui[row.check].set_visible(false);
                    ui[row.combo].set_visible(false);
                    if let Some(graphic) = row.graphic {
                        ui[graphic].set_visible(true);
                        ui[graphic].set_bounds(control_x, ry + 1, 56, 40);
                        if ui[graphic].accessible_name() != Some(def.label.as_str()) {
                            ui[graphic].set_accessible_name(def.label.clone());
                        }
                        let hint = format!(
                            "{} graphic - click to choose a graphic",
                            project.gfx_display_name(file)
                        );
                        if ui[graphic].hint() != hint {
                            ui[graphic].set_hint(hint);
                        }
                        let stored = value.and_then(|v| v.as_i64()).unwrap_or(0);
                        let image = graphic_field_image(source, file, stored, *ground, *offset, 40);
                        ui[graphic].set_image(image);
                    }
                }
                FieldKind::PictureChoice(kind) => {
                    ui[row.spin].set_visible(false);
                    ui[row.check].set_visible(false);
                    ui[row.combo].set_visible(false);
                    if let Some(button) = row.picture_choice {
                        ui[button].set_visible(true);
                        ui[button].set_bounds(control_x, ry + 1, 56, 40);
                        let name = format!("{} {target_name}", def.label);
                        if ui[button].accessible_name() != Some(name.as_str()) {
                            ui[button].set_accessible_name(name);
                        }
                        let choice = picture_choice_value(*kind, value);
                        let hint = picture_choice_hint(*kind, choice);
                        if ui[button].hint() != hint {
                            ui[button].set_hint(hint);
                        }
                        let image = swing_effect_choice_image(source, project, choice, 36);
                        ui[button].set_image(image);
                    }
                }
            }
        }
        ry += row_h;
    }
    for row in panel.rows.iter().skip(visible) {
        ui[row.label].set_visible(false);
        if let Some(pick) = row.pick {
            ui[pick].set_visible(false);
        }
        ui[row.spin].set_visible(false);
        if let Some(spin_y) = row.spin_y {
            ui[spin_y].set_visible(false);
        }
        if let (Some(axis_x), Some(axis_y)) = (row.axis_x, row.axis_y) {
            ui[axis_x].set_visible(false);
            ui[axis_y].set_visible(false);
        }
        ui[row.check].set_visible(false);
        ui[row.combo].set_visible(false);
        if let Some(graphic) = row.graphic {
            ui[graphic].set_visible(false);
        }
        if let Some(button) = row.picture_choice {
            ui[button].set_visible(false);
        }
        ui[row.reset].set_visible(false);
    }
    ui[panel.reset_all].set_enabled(any_changed);
    height
}

/// Refreshes a panel for `target` and lays it out at `(x, y)` within a host
/// of `width` pixels, returning the group height used.
#[allow(clippy::too_many_arguments)]
pub fn refresh_panel(
    ui: &mut Ui<Msg>,
    panel: &ClientDrawingPanel,
    project: &Project,
    source: &AppBitmapSource,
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
    let row_heights: Vec<i32> = entries
        .iter()
        .take(visible_rows)
        .map(|def| match def.kind {
            FieldKind::Graphic { .. } | FieldKind::PictureChoice(_) if !panel.compact => 42,
            _ => row_h,
        })
        .collect();
    let line_heights: Vec<i32> = (0..table_rows)
        .map(|line| {
            (0..columns)
                .filter_map(|col| row_heights.get(line * columns + col).copied())
                .max()
                .unwrap_or(row_h)
        })
        .collect();
    let mut line_y = Vec::with_capacity(table_rows);
    let mut next_y = header_h;
    for line_h in &line_heights {
        line_y.push(next_y);
        next_y += *line_h;
    }
    let total_rows_h = next_y - header_h;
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
        116
    } else {
        0
    };
    let height = header_h + total_rows_h + if grid_h > 0 { grid_h + 4 } else { 0 } + 4;
    ui[panel.group].set_bounds(x, y, width, height);
    ui[panel.hint].set_bounds(8, 17, (content_w - 86).max(40), 14);
    ui[panel.reset_all].set_bounds(width - 8 - 78, 2, 78, 20);
    for (index, row) in panel.rows.iter().enumerate() {
        if index >= visible_rows {
            ui[row.label].set_visible(false);
            ui[row.spin].set_visible(false);
            ui[row.check].set_visible(false);
            ui[row.combo].set_visible(false);
            if let Some(graphic) = row.graphic {
                ui[graphic].set_visible(false);
            }
            if let Some(button) = row.picture_choice {
                ui[button].set_visible(false);
            }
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
        if ui[row.label].hint() != label_hint {
            ui[row.label].set_hint(label_hint);
        }
        let reset_w = 46;
        let control_w = match &def.kind {
            FieldKind::Int { .. } => 54,
            FieldKind::Bool => 17,
            FieldKind::Choice(_) => 100,
            FieldKind::Graphic { .. } => 48,
            FieldKind::PictureChoice(_) => 56,
        };
        let label_w = (row_w - control_w - reset_w - 10).clamp(30, 150);
        let control_x = label_w + 4;
        let reset_x = control_x + control_w + 2;
        let col = (index as i32) % columns_i32;
        let line = (index as i32) / columns_i32;
        let rx = 8 + col * (row_w + 8);
        let ry = line_y.get(line as usize).copied().unwrap_or(header_h);
        let line_h = line_heights.get(line as usize).copied().unwrap_or(row_h);
        let tall = line_h > row_h;
        let label_y = if tall { ry + (line_h - 14) / 2 } else { ry + 4 };
        let control_y = if tall {
            ry + (line_h - control_h) / 2
        } else {
            ry + 1
        };
        let reset_y = if tall { ry + (line_h - 20) / 2 } else { ry + 1 };
        ui[row.label].set_visible(true);
        ui[row.label].set_bounds(rx, label_y, label_w, 14);
        if let Some(graphic) = row.graphic {
            ui[graphic].set_visible(false);
        }
        if let Some(button) = row.picture_choice {
            ui[button].set_visible(false);
        }
        ui[row.reset].set_visible(true);
        ui[row.reset].set_bounds(rx + reset_x, reset_y, reset_w, 20);
        ui[row.reset].set_enabled(changed);
        let value = tables.field_value(target.group, &target.key, &def.field);
        let reset_name = format!("Reset {}", def.label);
        if ui[row.reset].accessible_name() != Some(reset_name.as_str()) {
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
                ui[row.spin].set_bounds(rx + control_x, control_y, 54, control_h);
                if ui[row.spin].value() != number {
                    ui[row.spin].set_value(number);
                }
                let name = format!("{} {}", def.label, target_name(project, target));
                if ui[row.spin].accessible_name() != Some(name.as_str()) {
                    ui[row.spin].set_accessible_name(name);
                }
            }
            FieldKind::Bool => {
                ui[row.spin].set_visible(false);
                ui[row.check].set_visible(true);
                ui[row.combo].set_visible(false);
                let checked = value.and_then(FieldValue::as_bool).unwrap_or(false);
                ui[row.check].set_bounds(
                    rx + control_x,
                    if tall { ry + (line_h - 17) / 2 } else { ry + 2 },
                    17,
                    17,
                );
                if ui[row.check].is_checked() != checked {
                    ui[row.check].set_checked(checked);
                }
                let name = format!("{} {}", def.label, target_name(project, target));
                if ui[row.check].accessible_name() != Some(name.as_str()) {
                    ui[row.check].set_accessible_name(name);
                }
            }
            FieldKind::Choice(labels) => {
                ui[row.spin].set_visible(false);
                ui[row.check].set_visible(false);
                ui[row.combo].set_visible(true);
                ui[row.combo].set_bounds(rx + control_x, control_y, 100, control_h);
                if def_changed || ui[row.combo].len() != labels.len() {
                    ui[row.combo].set_items(labels.iter().copied());
                }
                let choice = value
                    .and_then(FieldValue::as_i64)
                    .unwrap_or(0)
                    .clamp(0, labels.len().saturating_sub(1) as i64)
                    as usize;
                if ui[row.combo].selected() != Some(choice) {
                    ui[row.combo].set_selected(Some(choice));
                }
                let name = format!("{} {}", def.label, target_name(project, target));
                if ui[row.combo].accessible_name() != Some(name.as_str()) {
                    ui[row.combo].set_accessible_name(name);
                }
            }
            FieldKind::Graphic { .. } => {
                ui[row.spin].set_visible(false);
                ui[row.check].set_visible(false);
                ui[row.combo].set_visible(false);
                if let Some(graphic) = row.graphic {
                    ui[graphic].set_visible(true);
                    ui[graphic].set_bounds(rx + control_x, ry + 1, 48, control_h);
                    if ui[graphic].accessible_name() != Some(def.label.as_str()) {
                        ui[graphic].set_accessible_name(def.label.clone());
                    }
                }
            }
            FieldKind::PictureChoice(kind) => {
                ui[row.spin].set_visible(false);
                ui[row.check].set_visible(false);
                ui[row.combo].set_visible(false);
                if let Some(button) = row.picture_choice {
                    let button_h = if tall { 40 } else { control_h };
                    let button_y = if tall { ry + 1 } else { control_y };
                    let image_h = if tall {
                        36
                    } else {
                        control_h.saturating_sub(2) as u32
                    };
                    ui[button].set_visible(true);
                    ui[button].set_bounds(rx + control_x, button_y, 56, button_h);
                    let name = format!("{} {}", def.label, target_name(project, target));
                    if ui[button].accessible_name() != Some(name.as_str()) {
                        ui[button].set_accessible_name(name);
                    }
                    let choice = picture_choice_value(*kind, value);
                    let hint = picture_choice_hint(*kind, choice);
                    if ui[button].hint() != hint {
                        ui[button].set_hint(hint);
                    }
                    let image = swing_effect_choice_image(source, project, choice, image_h);
                    ui[button].set_image(image);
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
            let grid_top = header_h + total_rows_h + 2;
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
        ClientGroup::Pose => {
            return "Applies to this side and gender".to_owned();
        }
        ClientGroup::Screen => {
            return "Applies to this action and direction".to_owned();
        }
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

/// How a Positions list row's compact fields are grouped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionRowKind {
    None,
    NpcHealth,
    NpcDamage,
    PlayerHealth,
    PlayerDamage,
    Item,
    Swing,
}

/// A row in the Client Drawing document's list.
#[derive(Debug, Clone)]
pub struct DrawingRow {
    pub label: String,
    pub group: ClientGroup,
    pub key: String,
    pub heading: bool,
    pub position: PositionRowKind,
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
    pub export_buttons: [Handle<Button<Msg>>; 3],
    pub panel_scrolls: [Handle<ScrollBox>; 3],
    pub width: Cell<i32>,
    pub height: Cell<i32>,
    pub revision: Cell<u64>,
    pub client_state: ClientView,
    pub client_toolbar: Option<ClientToolbar<Msg>>,
    pub pose_side_label: Option<Handle<Label>>,
    pub pose_side_combo: Option<Handle<ComboBox<Msg>>>,
    pub pose_gender_label: Option<Handle<Label>>,
    pub pose_gender_combo: Option<Handle<ComboBox<Msg>>>,
    pub pose_side: Cell<PoseSide>,
    pub pose_gender: Cell<PoseGender>,
    pub position_pose_label: Option<Handle<Label>>,
    pub position_pose_combo: Option<Handle<ComboBox<Msg>>>,
    pub position_pose: Cell<HealthBarPose>,
    /// Direction shown in the view and used for the screen offsets.
    pub pose_direction: Cell<Direction>,
    /// Compact row picked in the numbers block.
    pub selected_document_row: Cell<usize>,
    /// Prefix of the pose layer whose numbers were last edited or clicked.
    pub selected_pose_layer: RefCell<Option<String>>,
}

pub const DRAWING_TABS: [&str; 3] = ["Character Poses", "Positions", "Gold"];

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
            .with_accessible_name("Client Drawing tabs")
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
    for action in PoseAction::ALL {
        rows[0].push(DrawingRow {
            label: action.label().to_owned(),
            group: ClientGroup::Pose,
            key: action.key().to_owned(),
            heading: false,
            position: PositionRowKind::None,
        });
    }
    let place_row = |label: &str, id: PlaceId, position: PositionRowKind| DrawingRow {
        label: label.to_owned(),
        group: ClientGroup::Place,
        key: id.key().to_owned(),
        heading: false,
        position,
    };
    let heading = |label: &str| DrawingRow {
        label: label.to_owned(),
        group: ClientGroup::Place,
        key: String::new(),
        heading: true,
        position: PositionRowKind::None,
    };
    rows[1].push(heading("NPCs"));
    rows[1].push(place_row(
        "Position",
        PlaceId::NpcAnchor,
        PositionRowKind::None,
    ));
    rows[1].push(place_row(
        "Name Tag",
        PlaceId::NpcName,
        PositionRowKind::None,
    ));
    rows[1].push(place_row(
        "Speech Balloon",
        PlaceId::NpcBalloon,
        PositionRowKind::None,
    ));
    rows[1].push(place_row(
        "Health Bar",
        PlaceId::NpcHealth,
        PositionRowKind::NpcHealth,
    ));
    rows[1].push(place_row(
        "Damage",
        PlaceId::NpcDamageMiss,
        PositionRowKind::NpcDamage,
    ));
    rows[1].push(heading("Characters"));
    rows[1].push(place_row(
        "Position",
        PlaceId::CharacterAnchor,
        PositionRowKind::None,
    ));
    rows[1].push(place_row(
        "Name Tag",
        PlaceId::PlayerName,
        PositionRowKind::None,
    ));
    rows[1].push(place_row(
        "Text Label",
        PlaceId::PlayerText,
        PositionRowKind::None,
    ));
    rows[1].push(place_row(
        "Speech Balloon",
        PlaceId::PlayerBalloon,
        PositionRowKind::None,
    ));
    rows[1].push(place_row(
        "Health Bar",
        PlaceId::PlayerHealth,
        PositionRowKind::PlayerHealth,
    ));
    rows[1].push(place_row(
        "Damage",
        PlaceId::PlayerDamageMiss,
        PositionRowKind::PlayerDamage,
    ));
    rows[1].push(place_row(
        "Emote",
        PlaceId::EmoteAnchor,
        PositionRowKind::None,
    ));
    rows[1].push(heading("Items and Effects"));
    rows[1].push(place_row(
        "Item",
        PlaceId::ItemAnchor,
        PositionRowKind::Item,
    ));
    rows[1].push(place_row(
        "Effect",
        PlaceId::EffectAnchor,
        PositionRowKind::None,
    ));
    rows[1].push(place_row(
        "Swing Effect",
        PlaceId::SwingAnchor,
        PositionRowKind::Swing,
    ));
    rows[1].push(heading("Sizes"));
    for constant in &project.client_tables.constants {
        rows[1].push(DrawingRow {
            label: constant.id.label().to_owned(),
            group: ClientGroup::Constant,
            key: constant.id.key().to_owned(),
            heading: false,
            position: PositionRowKind::None,
        });
    }
    for (index, pile) in project.client_tables.gold.iter().enumerate() {
        rows[2].push(DrawingRow {
            label: gold_amount_label(pile.min_amount),
            group: ClientGroup::Gold,
            key: (index + 1).to_string(),
            heading: false,
            position: PositionRowKind::None,
        });
    }
    let max_rows = [14usize, 8, 4];
    let mut lists_vec = Vec::new();
    let mut panels_vec = Vec::new();
    let mut exports_vec = Vec::new();
    let mut scrolls_vec = Vec::new();
    let mut pose_side_label = None;
    let mut pose_side_combo = None;
    let mut pose_gender_label = None;
    let mut pose_gender_combo = None;
    let mut position_pose_label = None;
    let mut position_pose_combo = None;
    for (tab, title) in DRAWING_TABS.iter().enumerate() {
        let sheet = ui.add(pages, TabSheet::new(*title));
        let captions: Vec<String> = rows[tab].iter().map(|row| row.label.clone()).collect();
        let headings: Vec<usize> = rows[tab]
            .iter()
            .enumerate()
            .filter(|(_, row)| row.heading)
            .map(|(index, _)| index)
            .collect();
        let indents: Vec<i32> = rows[tab]
            .iter()
            .map(|row| if row.heading { 0 } else { 12 })
            .collect();
        let list = ui.add(
            sheet,
            ListBox::new()
                .with_accessible_name(format!("{} rows", title))
                .items(captions)
                .headings(headings)
                .row_indents(indents)
                .row_height(if tab == 2 { 24 } else { 13 })
                .picture_column(if tab == 2 { 40 } else { 0 })
                .with_selected(0)
                .bounds(8, 8, 300, 150)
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
        let export = ui.add(
            sheet,
            Button::new("Export Client Drawing\u{2026}")
                .with_hint("Export these drawing values for a client build")
                .bounds(8, 162, 190, 23)
                .on_click(Msg::ClientDrawing(ClientDrawingMsg::ExportOpen)),
        );
        if tab == 0 {
            let side_label = ui.add(
                sheet,
                Label::new("Side:")
                    .show_accel_char(false)
                    .bounds(8, 200, 60, 14),
            );
            let doc = doc_key.clone();
            let side_combo = ui.add(
                sheet,
                ComboBox::new()
                    .with_accessible_name("Pose Side")
                    .style(ComboStyle::DropDownList)
                    .items(["Front", "Back"])
                    .with_selected(0)
                    .bounds(72, 196, 120, 21)
                    .on_change(move |row| {
                        Msg::ClientDrawing(ClientDrawingMsg::PoseSide {
                            doc: doc.clone(),
                            row: row.unwrap_or(0),
                        })
                    }),
            );
            let gender_label = ui.add(
                sheet,
                Label::new("Gender:")
                    .show_accel_char(false)
                    .bounds(8, 228, 60, 14),
            );
            let doc = doc_key.clone();
            let gender_combo = ui.add(
                sheet,
                ComboBox::new()
                    .with_accessible_name("Pose Gender")
                    .style(ComboStyle::DropDownList)
                    .items(["Female", "Male"])
                    .with_selected(0)
                    .bounds(72, 224, 120, 21)
                    .on_change(move |row| {
                        Msg::ClientDrawing(ClientDrawingMsg::PoseGender {
                            doc: doc.clone(),
                            row: row.unwrap_or(0),
                        })
                    }),
            );
            pose_side_label = Some(side_label);
            pose_side_combo = Some(side_combo);
            pose_gender_label = Some(gender_label);
            pose_gender_combo = Some(gender_combo);
        }
        if tab == 1 {
            let pose_label = ui.add(
                sheet,
                Label::new("Pose:")
                    .show_accel_char(false)
                    .bounds(8, 273, 60, 14),
            );
            let doc = doc_key.clone();
            let pose_combo = ui.add(
                sheet,
                ComboBox::new()
                    .with_accessible_name("Position Pose")
                    .style(ComboStyle::DropDownList)
                    .items(["Standing", "Floor", "Chair"])
                    .with_selected(0)
                    .bounds(72, 269, 150, 21)
                    .on_change(move |row| {
                        Msg::ClientDrawing(ClientDrawingMsg::PositionPose {
                            doc: doc.clone(),
                            row: row.unwrap_or(0),
                        })
                    }),
            );
            ui[pose_label].set_visible(false);
            ui[pose_combo].set_visible(false);
            position_pose_label = Some(pose_label);
            position_pose_combo = Some(pose_combo);
        }
        let panel_scroll = ui.add(sheet, ScrollBox::new().bounds(4, 250, 310, 240));
        let panel = build_document_panel(ui, panel_scroll, doc_key, max_rows[tab]);
        lists_vec.push(list);
        panels_vec.push(panel);
        exports_vec.push(export);
        scrolls_vec.push(panel_scroll);
    }
    let [list0, list1, list2]: [Handle<ListBox<Msg>>; 3] = lists_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("three drawing lists"));
    let [panel0, panel1, panel2]: [ClientDrawingPanel; 3] = panels_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("three drawing panels"));
    let [export0, export1, export2]: [Handle<Button<Msg>>; 3] = exports_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("three export buttons"));
    let [scroll0, scroll1, scroll2]: [Handle<ScrollBox>; 3] = scrolls_vec
        .try_into()
        .unwrap_or_else(|_| unreachable!("three panel scroll boxes"));
    let side = ui.add(
        root,
        Panel::new()
            .bevel_outer(bevel::Bevel::None)
            .bounds(660, 4, 300, 540),
    );
    let client_toolbar = {
        let doc = doc_key.clone();
        client_view::build_toolbar(
            ui,
            side,
            Arc::new(move |action| {
                Msg::ClientDrawing(ClientDrawingMsg::ClientAction {
                    doc: doc.clone(),
                    action,
                })
            }),
            None,
        )
    };
    let view_doc = doc_key.clone();
    let preview = client_view::build_viewport(
        ui,
        side,
        source.clone(),
        Arc::new(move |event| {
            Msg::ClientDrawing(ClientDrawingMsg::ClientEvent {
                doc: view_doc.clone(),
                event,
            })
        }),
    );
    let preview_hint = ui.add(
        side,
        Label::new("")
            .visible(false)
            .show_accel_char(false)
            .bounds(0, 0, 1, 1),
    );
    let mut doc = ClientDrawingDoc {
        pages,
        lists: [list0, list1, list2],
        panels: [panel0, panel1, panel2],
        rows: RefCell::new(rows),
        selected: [Cell::new(0), Cell::new(1), Cell::new(0)],
        active_tab: Cell::new(0),
        side,
        preview,
        preview_hint,
        export_button: export0,
        export_buttons: [export0, export1, export2],
        panel_scrolls: [scroll0, scroll1, scroll2],
        width: Cell::new(900),
        height: Cell::new(560),
        revision: Cell::new(u64::MAX),
        client_state: ClientView::new(),
        client_toolbar: Some(client_toolbar),
        pose_side_label,
        pose_side_combo,
        pose_gender_label,
        pose_gender_combo,
        pose_side: Cell::new(PoseSide::Front),
        pose_gender: Cell::new(PoseGender::Female),
        position_pose_label,
        position_pose_combo,
        position_pose: Cell::new(HealthBarPose::Normal),
        pose_direction: Cell::new(Direction::Down),
        selected_document_row: Cell::new(0),
        selected_pose_layer: RefCell::new(None),
    };
    layout_document(ui, &mut doc, 900, 560);
    refresh_document(ui, &mut doc, project, source);
    doc
}

/// Rebuilds the Client View toolbar icons after a light/dark icon change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, doc: &ClientDrawingDoc) {
    if let Some(ref toolbar) = doc.client_toolbar {
        client_view::refresh_toolbar_theme(ui, toolbar);
    }
}

/// Lays out the Client Drawing document for a host size.
pub fn layout_document(ui: &mut Ui<Msg>, doc: &mut ClientDrawingDoc, width: i32, height: i32) {
    doc.width.set(width);
    doc.height.set(height);
    let width = width.max(480);
    let height = height.max(360);
    let left_w = 336.min((width - 350).max(290));
    let pane_h = height - 8;
    let content_w = (left_w - 16).max(220);
    ui[doc.pages].set_bounds(4, 4, left_w, pane_h);
    let side_x = left_w + 8;
    let side_w = (width - left_w - 12).max(120);
    ui[doc.side].set_bounds(side_x, 4, side_w, pane_h);
    let sheet_h = (pane_h - 24).max(120);
    let export_y = (sheet_h - 8 - 23).max(0);
    let list_heights = [108, 230, 124];
    for tab in 0..3 {
        ui[doc.lists[tab]].set_bounds(8, 8, content_w, list_heights[tab]);
        ui[doc.export_buttons[tab]].set_bounds(8, export_y, content_w.min(190), 23);
    }
    let choices_y = 8 + list_heights[0] + 8;
    if let (Some(label), Some(combo)) = (doc.pose_side_label, doc.pose_side_combo) {
        ui[label].set_bounds(8, choices_y + 3, 60, 14);
        ui[combo].set_bounds(72, choices_y, 120, 21);
    }
    if let (Some(label), Some(combo)) = (doc.pose_gender_label, doc.pose_gender_combo) {
        ui[label].set_bounds(8, choices_y + 29, 60, 14);
        ui[combo].set_bounds(72, choices_y + 26, 120, 21);
    }
    let position_pose_y = 8 + list_heights[1] + 8;
    if let (Some(label), Some(combo)) = (doc.position_pose_label, doc.position_pose_combo) {
        ui[label].set_bounds(8, position_pose_y + 3, 60, 14);
        ui[combo].set_bounds(72, position_pose_y, 150, 21);
    }
    let numbers_bottom = export_y - 4;
    for tab in 0..3 {
        let panel_y = if tab == 0 {
            choices_y + 52
        } else if tab == 1 {
            position_pose_y + 26
        } else {
            8 + list_heights[2] + 8
        };
        let scroll_h = (numbers_bottom - panel_y).max(80);
        ui[doc.panel_scrolls[tab]].set_bounds(4, panel_y, left_w - 8, scroll_h);
    }
    let preview_w = (side_w - 16).max(120);
    if let Some(ref toolbar) = doc.client_toolbar {
        client_view::layout_toolbar(ui, toolbar, 8, 4, preview_w, false);
    }
    let view_y = 4 + client_view::CLIENT_TOOLBAR_HEIGHT + 4;
    let view_h = (pane_h - view_y - 4).max(80);
    ui[doc.preview].set_bounds(8, view_y, preview_w, view_h);
    doc.client_state.view_size = (preview_w.max(1), view_h.max(1));
    ui[doc.preview_hint].set_visible(false);
    ui[doc.preview_hint].set_bounds(0, 0, 1, 1);
}

/// Refreshes panel widgets, tab visibility and preview for the document.
pub fn refresh_document(
    ui: &mut Ui<Msg>,
    doc: &mut ClientDrawingDoc,
    project: &Project,
    source: &AppBitmapSource,
) {
    let width = doc.width.get().max(480);
    let left_w = 336.min((width - 350).max(290));
    let tab = doc.active_tab.get().min(2);
    if ui[doc.pages].selected_index() != tab {
        ui[doc.pages].set_selected_index(tab);
    }
    if doc.export_button != doc.export_buttons[tab] {
        doc.export_button = doc.export_buttons[tab];
    }
    if let Some(combo) = doc.pose_side_combo {
        let selected = match doc.pose_side.get() {
            PoseSide::Front => 0,
            PoseSide::Back => 1,
        };
        if ui[combo].selected() != Some(selected) {
            ui[combo].set_selected(Some(selected));
        }
    }
    if let Some(combo) = doc.pose_gender_combo {
        let selected = match doc.pose_gender.get() {
            PoseGender::Female => 0,
            PoseGender::Male => 1,
        };
        if ui[combo].selected() != Some(selected) {
            ui[combo].set_selected(Some(selected));
        }
    }
    let show_position_pose = if tab == 1 {
        let rows = doc.rows.borrow();
        rows[1].get(doc.selected[1].get()).is_some_and(|row| {
            matches!(
                row.position,
                PositionRowKind::PlayerHealth | PositionRowKind::PlayerDamage
            )
        })
    } else {
        false
    };
    if let Some(label) = doc.position_pose_label {
        ui[label].set_visible(show_position_pose);
    }
    if let Some(combo) = doc.position_pose_combo {
        ui[combo].set_visible(show_position_pose);
        let selected = match doc.position_pose.get() {
            HealthBarPose::Normal => 0,
            HealthBarPose::Floor => 1,
            HealthBarPose::Chair => 2,
        };
        if ui[combo].selected() != Some(selected) {
            ui[combo].set_selected(Some(selected));
        }
    }
    if doc.revision.get() != project.client_tables_generation() {
        refresh_gold_list(ui, doc, project, source);
    }
    let panel_w = (left_w - 42).max(200);
    for tab_index in 0..3 {
        let selected = doc.selected[tab_index].get();
        let has_row = doc
            .rows
            .borrow()
            .get(tab_index)
            .is_some_and(|rows| selected < rows.len());
        if has_row && ui[doc.lists[tab_index]].selected() != Some(selected) && tab_index == tab {
            ui[doc.lists[tab_index]].set_selected(Some(selected));
        }
        let defs = document_rows(doc, project, tab_index);
        refresh_document_panel(
            ui,
            &doc.panels[tab_index],
            project,
            source,
            &defs,
            doc.selected_document_row.get(),
            panel_w,
        );
    }
    ui[doc.preview_hint].set_visible(false);
    if let Some(subject) = client_subject_for(doc, project, source) {
        let outfit = source.project_outfit();
        let direction = match &subject {
            ClientSubject::Pose { direction, .. } => *direction,
            _ => Direction::Down,
        };
        doc.client_state.direction = direction;
        doc.client_state.direction_override = Some(direction);
        let pinned = if tab == 0 {
            let defs = document_rows(doc, project, 0);
            let whole = defs
                .get(doc.selected_document_row.get())
                .is_some_and(|row| row.label == "Whole Figure");
            if whole {
                doc.client_state
                    .pose_whole_figure_hit(project, source, &subject, &outfit)
            } else {
                doc.selected_pose_layer
                    .borrow()
                    .as_deref()
                    .and_then(|prefix| {
                        doc.client_state
                            .pose_layer_hit_by_prefix(project, source, &subject, &outfit, prefix)
                    })
            }
        } else {
            None
        };
        doc.client_state.set_pinned_offset(pinned);
        let update = doc
            .client_state
            .render_update(project, source, &subject, &outfit, None);
        client_view::apply_client_update(ui, doc.preview, update);
        if let Some(ref toolbar) = doc.client_toolbar {
            client_view::sync_toolbar(ui, toolbar, &doc.client_state);
        }
    }
    doc.revision.set(project.client_tables_generation());
}

fn target_for_tab(doc: &ClientDrawingDoc, tab: usize, _project: &Project) -> Option<Target> {
    let rows = doc.rows.borrow();
    let row = rows.get(tab)?.get(doc.selected[tab].get())?;
    if row.heading {
        return None;
    }
    if tab == 0 {
        let action = PoseAction::from_key(&row.key)?;
        Some(Target::new(
            ClientGroup::Pose,
            format!(
                "{}.{}.{}",
                action.key(),
                doc.pose_side.get().key(),
                doc.pose_gender.get().key()
            ),
        ))
    } else {
        Some(Target::new(row.group, row.key.clone()))
    }
}

/// The Client View subject for the Client Drawing document's active tab.
pub(crate) fn client_subject_for(
    doc: &ClientDrawingDoc,
    _project: &Project,
    _source: &AppBitmapSource,
) -> Option<ClientSubject> {
    let tab = doc.active_tab.get().min(2);
    let rows = doc.rows.borrow();
    match tab {
        0 => {
            let row = rows[0].get(doc.selected[0].get())?;
            let pose = PoseAction::from_key(&row.key)?;
            let side = doc.pose_side.get();
            let gender = doc.pose_gender.get();
            let direction = doc.pose_direction.get();
            let whole_figure = document_rows(doc, _project, 0)
                .get(doc.selected_document_row.get())
                .is_some_and(|row| row.label == "Whole Figure");
            let (action, frame) = match pose {
                PoseAction::Stand => (CharacterAction::Stand, 0),
                PoseAction::Walk => (CharacterAction::Walk, 2),
                PoseAction::Attack1 => (CharacterAction::Attack, 0),
                PoseAction::Attack2 => (CharacterAction::Attack, 2),
                PoseAction::Ranged => (CharacterAction::Ranged, 1),
                PoseAction::Cast => (CharacterAction::Cast, 0),
                PoseAction::Chair => (CharacterAction::SitChair, 0),
                PoseAction::Floor => (CharacterAction::SitFloor, 0),
            };
            Some(ClientSubject::Pose {
                pose,
                side,
                gender,
                direction,
                action,
                frame,
                whole_figure,
            })
        }
        1 => {
            let row = rows[1].get(doc.selected[1].get())?;
            if row.heading {
                return None;
            }
            let pose = match row.position {
                PositionRowKind::PlayerHealth | PositionRowKind::PlayerDamage => {
                    doc.position_pose.get()
                }
                _ => HealthBarPose::Normal,
            };
            let defs = document_rows(doc, _project, 1);
            let focus = defs
                .get(doc.selected_document_row.get())
                .and_then(|def| {
                    (def.x.group == ClientGroup::Place)
                        .then(|| PlaceId::from_key(&def.x.key))
                        .flatten()
                })
                .or_else(|| {
                    (row.group == ClientGroup::Place)
                        .then(|| PlaceId::from_key(&row.key))
                        .flatten()
                });
            if row.position == PositionRowKind::Item {
                return Some(ClientSubject::GroundItem { graphic: 1 });
            }
            if row.position == PositionRowKind::Swing {
                return Some(ClientSubject::Pose {
                    pose: PoseAction::Attack2,
                    side: PoseSide::Front,
                    gender: PoseGender::Female,
                    direction: Direction::Down,
                    action: CharacterAction::Attack,
                    frame: 2,
                    whole_figure: false,
                });
            }
            if focus == Some(PlaceId::EffectAnchor) {
                return Some(ClientSubject::Effect {
                    graphic: 13,
                    frame: 0,
                    direction: Direction::Down,
                    target: EffectTarget::Character,
                });
            }
            let actor = match focus {
                Some(
                    PlaceId::CharacterAnchor
                    | PlaceId::PlayerName
                    | PlaceId::PlayerText
                    | PlaceId::PlayerBalloon
                    | PlaceId::PlayerHealth
                    | PlaceId::PlayerHealthFloor
                    | PlaceId::PlayerHealthChair
                    | PlaceId::PlayerHealthFill
                    | PlaceId::PlayerDamageMiss
                    | PlaceId::PlayerDamageDigits
                    | PlaceId::PlayerDamageFloorMiss
                    | PlaceId::PlayerDamageFloorDigits
                    | PlaceId::PlayerDamageChairMiss
                    | PlaceId::PlayerDamageChairDigits
                    | PlaceId::EmoteAnchor,
                ) => LabelActor::Player,
                _ => LabelActor::Npc,
            };
            Some(ClientSubject::Labels { actor, pose, focus })
        }
        _ => Some(ClientSubject::GoldPiles {
            selected: Some(doc.selected[2].get()),
        }),
    }
}

/// The currently selected target in the Client Drawing document.
pub fn current_target(doc: &ClientDrawingDoc, project: &Project) -> Option<Target> {
    target_for_tab(doc, doc.active_tab.get().min(2), project)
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
                        .iter_mut()
                        .find(|d| d.key == doc)
                        .and_then(|d| d.client_drawing.as_mut())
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
                        let row = row.min(len - 1);
                        let heading = drawing.rows.borrow()[tab]
                            .get(row)
                            .is_some_and(|entry| entry.heading);
                        if !heading {
                            drawing.selected[tab].set(row);
                            drawing.selected_document_row.set(0);
                        }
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
            ClientDrawingMsg::OpenGraphicPicker { doc, row } => {
                self.open_client_drawing_graphic_picker(ui, &doc, row);
            }
            ClientDrawingMsg::OpenPictureChoice { doc, row } => {
                self.open_client_drawing_picture_choice(ui, &doc, row);
            }
            ClientDrawingMsg::PickPictureChoice { doc, row, choice } => {
                self.pick_client_drawing_picture_choice(ui, &doc, row, choice);
            }
            ClientDrawingMsg::SetDocumentField {
                doc,
                row,
                axis,
                value,
            } => {
                self.set_document_field(ui, &doc, row, axis, value);
            }
            ClientDrawingMsg::ResetDocumentRow { doc, row } => {
                self.reset_document_row(ui, &doc, row);
            }
            ClientDrawingMsg::ResetDocumentAll { doc } => {
                self.reset_document_all(ui, &doc);
            }
            ClientDrawingMsg::ResetOffset {
                doc,
                group,
                key,
                fields,
            } => {
                self.reset_client_offset(ui, &doc, group, &key, &fields);
            }
            ClientDrawingMsg::SelectDocumentRow { doc, row } => {
                let Some(open) = self.open.as_ref() else {
                    return;
                };
                let project = Arc::clone(&open.project);
                if let Some(drawing) = self
                    .documents
                    .iter_mut()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_mut())
                {
                    drawing.selected_document_row.set(row);
                    if drawing.active_tab.get().min(2) == 0 {
                        let defs = document_rows(drawing, &project, 0);
                        let prefix = defs.get(row).and_then(|def| {
                            if def.x.group == ClientGroup::Pose {
                                def.x.field.strip_suffix("_x").map(str::to_owned)
                            } else {
                                None
                            }
                        });
                        drawing.selected_pose_layer.replace(prefix);
                    }
                }
                self.refresh_client_drawing_doc(ui, &doc);
            }
            ClientDrawingMsg::PoseSide { doc, row } => {
                if let Some(drawing) = self
                    .documents
                    .iter_mut()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_mut())
                {
                    let side = if row == 1 {
                        PoseSide::Back
                    } else {
                        PoseSide::Front
                    };
                    drawing.pose_side.set(side);
                    drawing.pose_direction.set(if side == PoseSide::Back {
                        Direction::Left
                    } else {
                        Direction::Down
                    });
                }
                self.refresh_client_drawing_doc(ui, &doc);
            }
            ClientDrawingMsg::PoseGender { doc, row } => {
                if let Some(drawing) = self
                    .documents
                    .iter_mut()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_mut())
                {
                    drawing.pose_gender.set(if row == 1 {
                        PoseGender::Male
                    } else {
                        PoseGender::Female
                    });
                }
                self.refresh_client_drawing_doc(ui, &doc);
            }
            ClientDrawingMsg::PositionPose { doc, row } => {
                if let Some(drawing) = self
                    .documents
                    .iter_mut()
                    .find(|d| d.key == doc)
                    .and_then(|d| d.client_drawing.as_mut())
                {
                    drawing.position_pose.set(match row {
                        1 => HealthBarPose::Floor,
                        2 => HealthBarPose::Chair,
                        _ => HealthBarPose::Normal,
                    });
                }
                self.refresh_client_drawing_doc(ui, &doc);
            }
            ClientDrawingMsg::ClientEvent { doc, event } => {
                self.handle_client_drawing_client_event(ui, &doc, &event);
            }
            ClientDrawingMsg::ClientAction { doc, action } => {
                self.handle_client_drawing_client_action(ui, &doc, action);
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

    fn handle_client_drawing_client_event(
        &mut self,
        ui: &mut bevel::Ui<Msg>,
        doc: &DocKey,
        event: &ClientViewEvent,
    ) {
        let Some(index) = self.documents.iter().position(|d| &d.key == doc) else {
            return;
        };
        let (Some(project), Some(source)) = (
            self.open.as_ref().map(|open| open.project.clone()),
            self.bitmaps.as_ref().cloned(),
        ) else {
            return;
        };
        let Some(subject) = self.documents[index]
            .client_drawing
            .as_ref()
            .and_then(|drawing| client_subject_for(drawing, &project, &source))
        else {
            return;
        };
        let outfit = source.project_outfit();
        let mut edit_outcome = None;
        let mut changed = false;
        match event {
            ClientViewEvent::Resize { width, height } => {
                if let Some(drawing) = self.documents[index].client_drawing.as_mut() {
                    drawing.client_state.view_size = ((*width).max(1), (*height).max(1));
                    changed = true;
                }
            }
            ClientViewEvent::Frame { since } => {
                if let Some(drawing) = self.documents[index].client_drawing.as_mut()
                    && drawing.client_state.playing
                {
                    drawing.client_state.clock.advance_elapsed(*since);
                    changed = true;
                }
            }
            ClientViewEvent::Key(event) => {
                let cancel = self.documents[index]
                    .client_drawing
                    .as_mut()
                    .and_then(|drawing| drawing.client_state.cancel_edit_key(event));
                if let Some(cancel) = cancel {
                    edit_outcome = Some(cancel);
                    changed = true;
                } else if event.pressed && !event.modifiers.command() {
                    let state = &mut self.documents[index]
                        .client_drawing
                        .as_mut()
                        .expect("drawing doc")
                        .client_state;
                    match event.key {
                        bevel::Key::Char('+') | bevel::Key::Char('=')
                            if state.zoom_in(&project, None) =>
                        {
                            changed = true;
                        }
                        bevel::Key::Char('-') if state.zoom_out(&project, None) => {
                            changed = true;
                        }
                        bevel::Key::Char('0') if state.reset_zoom(&project) => {
                            changed = true;
                        }
                        _ => {}
                    }
                }
            }
            ClientViewEvent::Mouse(event) => {
                let outcome = {
                    let drawing = self.documents[index]
                        .client_drawing
                        .as_mut()
                        .expect("drawing doc");
                    drawing
                        .client_state
                        .handle_mouse_with(&project, &source, &subject, &outfit, true, event)
                };
                edit_outcome = outcome.edit.clone();
                changed = outcome.changed;
            }
        }
        let viewport = self.documents[index]
            .client_drawing
            .as_ref()
            .map(|drawing| drawing.preview);
        if let Some(viewport) = viewport {
            let cursor = self.documents[index]
                .client_drawing
                .as_ref()
                .map(|drawing| drawing.client_state.edit_cursor())
                .unwrap_or(bevel::Cursor::Arrow);
            ui[viewport].set_cursor(cursor);
        }
        let mut focus_field = None;
        let mut applied_edit = false;
        if let Some(edit) = edit_outcome {
            if let crate::client_view::ClientEditOutcome::DragStart(hit) = &edit
                && hit.group == ClientGroup::Pose
            {
                let prefix = hit
                    .fields
                    .first()
                    .and_then(|pair| pair.x_field.as_deref())
                    .and_then(|field| field.strip_suffix("_x"))
                    .unwrap_or("")
                    .to_owned();
                let defs = self.documents[index]
                    .client_drawing
                    .as_ref()
                    .map(|drawing| document_rows(drawing, &project, 0))
                    .unwrap_or_default();
                let selected_row = defs.iter().position(|def| {
                    def.x.group == ClientGroup::Pose
                        && def.x.field.strip_suffix("_x") == Some(prefix.as_str())
                });
                if let Some(drawing) = self.documents[index].client_drawing.as_mut() {
                    drawing.selected_pose_layer.replace(Some(prefix.clone()));
                    if let Some(row) = selected_row {
                        drawing.selected_document_row.set(row);
                    }
                }
                focus_field = selected_row.or_else(|| pose_layer_row_index(&prefix));
            }
            drop(subject);
            drop(project);
            drop(source);
            self.apply_client_edit_outcome(ui, doc, Some(edit));
            applied_edit = true;
        }
        if changed && !applied_edit {
            self.refresh_client_drawing_doc(ui, doc);
        }
        if let Some(row_index) = focus_field
            && let Some(drawing) = self.documents[index].client_drawing.as_ref()
            && let Some(row) = drawing.panels[0].rows.get(row_index)
        {
            ui.focus(row.spin);
        }
    }

    fn handle_client_drawing_client_action(
        &mut self,
        ui: &mut bevel::Ui<Msg>,
        doc: &DocKey,
        action: ClientViewAction,
    ) {
        if action == ClientViewAction::PickPlace {
            self.open_client_place_picker(ui, doc.clone());
            return;
        }
        let Some(index) = self.documents.iter().position(|d| &d.key == doc) else {
            return;
        };
        let (Some(project), Some(source)) = (
            self.open.as_ref().map(|open| open.project.clone()),
            self.bitmaps.as_ref().cloned(),
        ) else {
            return;
        };
        let subject = self.documents[index]
            .client_drawing
            .as_ref()
            .and_then(|drawing| client_subject_for(drawing, &project, &source));
        let outfit = source.project_outfit();
        let mut changed = false;
        let Some(drawing) = self.documents[index].client_drawing.as_mut() else {
            return;
        };
        match action {
            ClientViewAction::ZoomIn => changed = drawing.client_state.zoom_in(&project, None),
            ClientViewAction::ZoomOut => changed = drawing.client_state.zoom_out(&project, None),
            ClientViewAction::ResetZoom => changed = drawing.client_state.reset_zoom(&project),
            ClientViewAction::Grid(checked) => {
                if drawing.client_state.grid != checked {
                    drawing.client_state.grid = checked;
                    changed = true;
                }
            }
            ClientViewAction::Play(checked) => {
                if drawing.client_state.playing != checked {
                    drawing.client_state.playing = checked;
                    changed = true;
                }
            }
            ClientViewAction::Direction(direction) => {
                if drawing.active_tab.get() == 0 {
                    drawing.pose_direction.set(direction);
                    drawing.pose_side.set(if direction.is_front_side() {
                        PoseSide::Front
                    } else {
                        PoseSide::Back
                    });
                } else {
                    drawing.client_state.direction = direction;
                    drawing.client_state.direction_override = Some(direction);
                }
                changed = true;
            }
            ClientViewAction::RandomPlace => {
                changed = drawing.client_state.random_next_place(&project).is_some();
            }
            ClientViewAction::Fit => {
                changed = subject.as_ref().is_some_and(|subject| {
                    drawing
                        .client_state
                        .fit(&project, &source, subject, &outfit)
                });
            }
            ClientViewAction::NextLayer | ClientViewAction::PickPlace => {}
        }
        if changed {
            self.refresh_client_drawing_doc(ui, doc);
        }
    }

    fn client_drawing_field_def(
        &self,
        doc: &DocKey,
        row: usize,
    ) -> Option<(ClientGroup, String, FieldDef)> {
        let project = self.open.as_ref()?.project.as_ref();
        if *doc == DocKey::ClientDrawing {
            let drawing = self
                .documents
                .iter()
                .find(|document| &document.key == doc)
                .and_then(|document| document.client_drawing.as_ref())?;
            let defs = document_rows(drawing, project, drawing.active_tab.get().min(2));
            let def = defs.get(row)?;
            Some((
                def.x.group,
                def.x.key.clone(),
                FieldDef {
                    field: def.x.field.clone(),
                    label: def.label.clone(),
                    kind: def.x.kind.clone(),
                },
            ))
        } else {
            let gfx = self
                .documents
                .iter()
                .find(|document| &document.key == doc)
                .and_then(|document| document.gfx.as_ref())?;
            let target = target_for_gfx_document(gfx)?;
            let def = fields_for(target.group, &target.key).get(row)?.clone();
            Some((target.group, target.key, def))
        }
    }

    fn client_drawing_panel_row(&self, doc: &DocKey, row: usize) -> Option<PanelRow> {
        if *doc == DocKey::ClientDrawing {
            let drawing = self
                .documents
                .iter()
                .find(|document| &document.key == doc)
                .and_then(|document| document.client_drawing.as_ref())?;
            drawing.panels[drawing.active_tab.get().min(2)]
                .rows
                .get(row)
                .cloned()
        } else {
            self.documents
                .iter()
                .find(|document| &document.key == doc)
                .and_then(|document| document.gfx.as_ref())?
                .client_drawing
                .as_ref()?
                .rows
                .get(row)
                .cloned()
        }
    }

    fn open_client_drawing_picture_choice(
        &mut self,
        ui: &mut bevel::Ui<Msg>,
        doc: &DocKey,
        row: usize,
    ) {
        let Some((group, key, def)) = self.client_drawing_field_def(doc, row) else {
            return;
        };
        let FieldKind::PictureChoice(kind) = def.kind else {
            return;
        };
        let Some(panel_row) = self.client_drawing_panel_row(doc, row) else {
            return;
        };
        let (Some(button), Some(pick)) = (panel_row.picture_choice, panel_row.picture_pick) else {
            return;
        };
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let Some(source) = self.bitmaps.as_ref().cloned() else {
            return;
        };
        let current = picture_choice_value(
            kind,
            project.client_tables.field_value(group, &key, &def.field),
        );
        let rows: Vec<PickRow> = (0..picture_choice_count(kind))
            .map(|choice| {
                let mut pick_row = PickRow::new(picture_choice_label(kind, choice));
                if let Some(image) = swing_effect_choice_image(&source, &project, choice, 32) {
                    pick_row = pick_row.image(image);
                }
                pick_row
            })
            .collect();
        ui[pick].set_rows(rows);
        ui.open_pick_list_below(pick, button);
        ui[pick].set_selected(Some(current));
    }

    fn pick_client_drawing_picture_choice(
        &mut self,
        ui: &mut bevel::Ui<Msg>,
        doc: &DocKey,
        row: usize,
        choice: usize,
    ) {
        let Some((group, key, def)) = self.client_drawing_field_def(doc, row) else {
            return;
        };
        let FieldKind::PictureChoice(kind) = def.kind else {
            return;
        };
        if choice >= picture_choice_count(kind) {
            return;
        }
        self.apply_client_tables_value(
            ui,
            doc,
            group,
            &key,
            &def.field,
            FieldValue::Int(choice as i64),
        );
    }

    fn open_client_drawing_graphic_picker(
        &mut self,
        ui: &mut bevel::Ui<Msg>,
        doc: &DocKey,
        row: usize,
    ) {
        if self.gfx_picker.is_some() {
            crate::shell::status::set_message(ui, self.status, "A graphic picker is already open");
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let found = if *doc == DocKey::ClientDrawing {
            let drawing = self
                .documents
                .iter()
                .find(|document| &document.key == doc)
                .and_then(|document| document.client_drawing.as_ref());
            drawing.and_then(|drawing| {
                let defs = document_rows(drawing, &project, drawing.active_tab.get().min(2));
                defs.get(row).map(|def| {
                    (
                        def.x.group,
                        def.x.key.clone(),
                        def.x.field.clone(),
                        def.x.kind.clone(),
                    )
                })
            })
        } else {
            let gfx = self
                .documents
                .iter()
                .find(|document| &document.key == doc)
                .and_then(|document| document.gfx.as_ref());
            gfx.and_then(|gfx| {
                let target = target_for_gfx_document(gfx)?;
                let defs = fields_for(target.group, &target.key);
                defs.get(row).map(|def| {
                    (
                        target.group,
                        target.key.clone(),
                        def.field.clone(),
                        def.kind.clone(),
                    )
                })
            })
        };
        let Some((group, key, field, kind)) = found else {
            return;
        };
        let FieldKind::Graphic {
            file,
            ground,
            offset,
        } = kind
        else {
            return;
        };
        let picker = crate::editor::gfx_picker::open_client_tables_picker(
            ui,
            self.form,
            &project,
            self.bitmaps.as_ref(),
            self.ref_ui.service(),
            &mut self.gfx_usage_cache,
            doc.clone(),
            group,
            &key,
            &field,
            &file,
            ground,
            offset,
        );
        match picker {
            Some(picker) => self.gfx_picker = Some(picker),
            None => {
                crate::shell::status::set_message(
                    ui,
                    self.status,
                    "No graphics are available for this field's library",
                );
            }
        }
    }

    /// Applies one Client Drawing tables field value and refreshes the open views.
    pub(crate) fn apply_client_tables_value(
        &mut self,
        ui: &mut bevel::Ui<Msg>,
        doc: &DocKey,
        group: ClientGroup,
        key: &str,
        field: &str,
        value: FieldValue,
    ) -> bool {
        let Some(open) = self.open.as_ref() else {
            return false;
        };
        let project = Arc::clone(&open.project);
        let Some(index) = self
            .documents
            .iter()
            .position(|document| &document.key == doc)
        else {
            return false;
        };
        let before = project.client_tables.clone();
        let mut after = before.clone();
        if !after.set_field(group, key, field, value) {
            return false;
        }
        if let Some(document) = self.documents.get_mut(index) {
            document.last_client_tables_field = None;
        }
        let command = eostudio_core::edit::Command::SetClientTables { before, after };
        if let Err(error) = self.execute_command(ui, doc, command, false) {
            crate::shell::status::set_message(ui, self.status, error);
            return false;
        }
        self.refresh_after_client_tables_edit(ui);
        true
    }

    fn set_document_field(
        &mut self,
        ui: &mut bevel::Ui<Msg>,
        doc: &DocKey,
        row: usize,
        axis: u8,
        value: FieldValue,
    ) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let Some(index) = self.documents.iter().position(|d| &d.key == doc) else {
            return;
        };
        let defs = self
            .documents
            .get(index)
            .and_then(|document| document.client_drawing.as_ref())
            .map(|drawing| document_rows(drawing, &project, drawing.active_tab.get().min(2)))
            .unwrap_or_default();
        let Some(field) = defs.get(row).and_then(|def| {
            if axis == 0 {
                Some(def.x.clone())
            } else {
                def.y.clone()
            }
        }) else {
            return;
        };
        let before = project.client_tables.clone();
        let mut after = before.clone();
        if !after.set_field(field.group, &field.key, &field.field, value) {
            return;
        }
        let edit_key = Some((field.group, field.key.clone(), field.field.clone()));
        if field.group == ClientGroup::Pose
            && let Some((prefix, _)) = field.field.rsplit_once('_')
            && let Some(document) = self.documents.get_mut(index)
        {
            document
                .client_drawing
                .as_ref()
                .map(|drawing| drawing.selected_pose_layer.replace(Some(prefix.to_owned())));
        }
        if let Some(document) = self.documents.get_mut(index) {
            if document.last_client_tables_field != edit_key {
                document.undo.seal();
            }
            document.last_client_tables_field = edit_key;
        }
        let command = eostudio_core::edit::Command::SetClientTables { before, after };
        if let Err(error) = self.execute_command(ui, doc, command, true) {
            crate::shell::status::set_message(ui, self.status, error);
            return;
        }
        self.refresh_after_client_tables_edit(ui);
    }

    fn reset_document_row(&mut self, ui: &mut bevel::Ui<Msg>, doc: &DocKey, row: usize) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let Some(index) = self.documents.iter().position(|d| &d.key == doc) else {
            return;
        };
        let defs = self
            .documents
            .get(index)
            .and_then(|document| document.client_drawing.as_ref())
            .map(|drawing| document_rows(drawing, &project, drawing.active_tab.get().min(2)))
            .unwrap_or_default();
        let Some(def) = defs.get(row) else {
            return;
        };
        let before = project.client_tables.clone();
        let mut after = before.clone();
        let mut changed = after.reset_field(def.x.group, &def.x.key, &def.x.field);
        if let Some(y) = &def.y {
            changed |= after.reset_field(y.group, &y.key, &y.field);
        }
        if !changed {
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

    fn reset_document_all(&mut self, ui: &mut bevel::Ui<Msg>, doc: &DocKey) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let project = Arc::clone(&open.project);
        let Some(index) = self.documents.iter().position(|d| &d.key == doc) else {
            return;
        };
        let defs = self
            .documents
            .get(index)
            .and_then(|document| document.client_drawing.as_ref())
            .map(|drawing| document_rows(drawing, &project, drawing.active_tab.get().min(2)))
            .unwrap_or_default();
        let before = project.client_tables.clone();
        let mut after = before.clone();
        let mut changed = false;
        for def in &defs {
            changed |= after.reset_field(def.x.group, &def.x.key, &def.x.field);
            if let Some(y) = &def.y {
                changed |= after.reset_field(y.group, &y.key, &y.field);
            }
        }
        if !changed {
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
        if target_entry.group == ClientGroup::Pose
            && let Some((prefix, _)) = field.rsplit_once('_')
            && let Some(document) = self.documents.get_mut(index)
        {
            document
                .client_drawing
                .as_ref()
                .map(|drawing| drawing.selected_pose_layer.replace(Some(prefix.to_owned())));
        }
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
            .iter_mut()
            .find(|d| &d.key == doc)
            .and_then(|d| d.client_drawing.as_mut())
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

fn pose_layer_row_index(prefix: &str) -> Option<usize> {
    Some(match prefix {
        "hair" => 0,
        "body" => 1,
        "boots" => 2,
        "armor" => 3,
        "hat" => 4,
        "hand_shield" => 5,
        "back_item" => 6,
        "kind" => 7,
        "kind_late" => 8,
        _ => return None,
    })
}
