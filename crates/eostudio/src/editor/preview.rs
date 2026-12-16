//! Live record-editor previews (M4 A9).
//!
//! NPC records get an animated `ActorPreview` scene with direction, action and
//! animation controls; item records get their inventory icon and ground
//! graphic plus a default-appearance character wearing the item when it is
//! equipment; spell records get an animated `effect_preview_scene` with play
//! and loop controls. Every preview is a small bevel `Viewport` fed by a
//! `SceneViewport` over the app's shared `AppBitmapSource`.

use std::cell::RefCell;

use bevel::{
    Anchors, Button, ComboBox, ComboStyle, GroupBox, Handle, Label, ScrollBox, Ui, Viewport,
};
use eostudio_core::gfx_ids;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{FieldType, Role};
use eostudio_render::effects::{effect_preview_scene, ground_item_sprites, inventory_icon};
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{
    ActorPreview, Appearance, BitmapRef, BitmapSource, Blend, Camera, CharacterAction, Clock,
    Direction, DollGraphic, EquipSlot, Equipment, Gender, IRect, Line, NpcAction, Scene, Sprite,
    doll_from_item, effect_timing, npc_frame_for,
};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::record::{GROUP_WIDTH, GROUP_X};
use crate::msg::{Msg, PreviewMsg, PreviewPart};

pub const NPC_PREVIEW_WIDTH: u32 = 150;
pub const NPC_PREVIEW_HEIGHT: u32 = 150;
/// Inventory panel background (`gfx002` resource 144, `PanelBackground_Inventory`,
/// `Gfx_interface.h:74`, loaded at `Gfxprotection.cpp:758-762`) is 485x119
/// (`Gfx_interface.cpp:203-206`, drawn at client `(102, 330)` by
/// `TMainForm.cpp:3171-3176`).
pub const ITEM_INVENTORY_PANEL: (i32, i32) = (485, 119);
/// Inventory grid cell size (`INVENTORY_CELL_SIZE 26`, `Ctrl_inventory.h:11-13`;
/// `Ctrl_inventory.cpp:751-770`).
pub const INVENTORY_CELL_SIZE: i32 = 26;
const ITEM_PREVIEW_GROUP_HEIGHT: i32 = 182;
const ITEM_PREVIEW_LABEL_Y: i32 = 22;
const ITEM_PREVIEW_VIEW_Y: i32 = 38;
const ITEM_PREVIEW_INVENTORY_X: i32 = 10;
const ITEM_PREVIEW_GROUND_X: i32 = 122;
const ITEM_PREVIEW_PILLOW_X: i32 = 270;
const ITEM_PREVIEW_CHARACTER_X: i32 = 390;
const ITEM_PREVIEW_DIRECTION_X: i32 = 548;
/// The inventory item grid origin relative to the panel at client `(102, 330)`:
/// item blits use `(26*grid_x + 114, 26*grid_y + 339)`
/// (`Gfx_interface.cpp:2481-2483`).
pub const INVENTORY_GRID_ORIGIN: (i32, i32) = (12, 9);
/// Map item slot/pillow resource in `gfx003` (`TileBitmap_ItemSlot = 100`,
/// `Gfxprotection.h:6`; `SLOT_GFX_FILE 3`, `Gfxprotection.h:142`).
pub const ITEM_SLOT_RESOURCE: u32 = 100;
/// Chest/trade/shop item center relative to the item-slot bitmap's top-left:
/// slot drawn at `(window_x + 18, window_y + 37*row + 50)`, item centered at
/// `(window_x + 40, window_y + 37*row + 58)` (`Gfx_game.cpp:1927-1945`,
/// `Gfx_game.cpp:821-840`, `Gfx_game.cpp:1728-1745`). Locker uses `(21, 8)`
/// (`Gfx_game.cpp:1016-1033`).
pub const ITEM_SLOT_ITEM_ANCHOR: (i32, i32) = (22, 8);
pub const ITEM_GROUND_VIEWPORT: (i32, i32) = (140, 96);
pub const ITEM_PILLOW_VIEWPORT: (i32, i32) = (112, 72);
pub const ITEM_CHARACTER_VIEWPORT: (i32, i32) = (150, 140);
pub const SPELL_PREVIEW_WIDTH: u32 = 220;
pub const SPELL_PREVIEW_HEIGHT: u32 = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
struct NpcSceneKey {
    graphic: i64,
    direction: Direction,
    action: NpcAction,
    frame: u8,
    animate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ItemSceneKey {
    graphic: i64,
    size: u8,
    equipment: Option<DollGraphic>,
    direction: Direction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IconSceneKey {
    graphic: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InventorySceneKey {
    graphic: i64,
    size: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SpellSceneKey {
    graphic: i64,
    frame: u32,
}

/// Mutable state of an NPC preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NpcPreviewState {
    pub direction: Direction,
    pub action: NpcAction,
    pub animate: bool,
    pub clock: Clock,
    pub graphic: i64,
    last_key: Option<NpcSceneKey>,
}

/// Mutable state of an item preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemPreviewState {
    pub direction: Direction,
    pub graphic: i64,
    /// Raw EIF `size` value (`ItemSize` 0..=7).
    pub size: u8,
    pub equipment: Option<DollGraphic>,
    last_inventory: Option<InventorySceneKey>,
    last_ground: Option<IconSceneKey>,
    last_pillow: Option<IconSceneKey>,
    last_character: Option<ItemSceneKey>,
}

/// Mutable state of a spell preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellPreviewState {
    pub playing: bool,
    pub looping: bool,
    pub clock: Clock,
    pub graphic: i64,
    last_key: Option<SpellSceneKey>,
}

#[derive(Debug, Clone)]
pub struct NpcPreview {
    pub viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub animate_button: Handle<Button<Msg>>,
    pub action_combo: Handle<ComboBox<Msg>>,
    pub state: RefCell<NpcPreviewState>,
    source: AppBitmapSource,
}

#[derive(Debug, Clone)]
pub struct ItemPreview {
    /// The client-style inventory grid with the item icon and its cell span.
    pub icon_viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub ground_viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub pillow_viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub character_viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub character_label: Handle<Label>,
    pub direction_label: Handle<Label>,
    pub direction_buttons: [Handle<Button<Msg>>; 4],
    pub state: RefCell<ItemPreviewState>,
    source: AppBitmapSource,
}

#[derive(Debug, Clone)]
pub struct SpellPreview {
    pub viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub play_button: Handle<Button<Msg>>,
    pub loop_button: Handle<Button<Msg>>,
    pub state: RefCell<SpellPreviewState>,
    source: AppBitmapSource,
}

#[derive(Debug, Clone)]
pub enum RecordPreview {
    Npc(NpcPreview),
    Item(ItemPreview),
    Spell(SpellPreview),
}

fn graphic_value(project: &Project, table: &str, record: &Record, gfx_file: &str) -> i64 {
    let Some(schema) = project.schema(table) else {
        return 0;
    };
    for field in &schema.fields {
        if field
            .roles
            .iter()
            .any(|role| matches!(role, Role::Graphic(Some(file)) if file == gfx_file))
            && let Some(Value::Int(value)) = record.get(&field.name)
        {
            return *value;
        }
    }
    0
}

fn record_for<'a>(project: &'a Project, table: &str, key: &Key) -> Option<&'a Record> {
    project.tables.get(table)?.get(key)
}

#[allow(clippy::too_many_arguments)]
fn add_viewport(
    ui: &mut Ui<Msg>,
    parent: Handle<GroupBox>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    doc: &DocKey,
    part: Option<PreviewPart>,
    source: &AppBitmapSource,
    animating: bool,
) -> Handle<Viewport<Msg, SceneViewport>> {
    let mut builder = Viewport::new(SceneViewport::new(source.clone()))
        .bounds(x, y, width, height)
        .animate(animating);
    if let Some(part) = part {
        let doc = doc.clone();
        builder = builder.on_frame(move |since| {
            Msg::Preview(PreviewMsg::Frame {
                doc: doc.clone(),
                part,
                since,
            })
        });
    }
    ui.add(parent, builder)
}

fn add_preview_group(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    y: i32,
    height: i32,
    caption: &str,
) -> Handle<GroupBox> {
    ui.add(
        scroll,
        GroupBox::new(caption)
            .anchors(Anchors::LEFT | Anchors::RIGHT)
            .bounds(GROUP_X, y, GROUP_WIDTH, height),
    )
}

/// Builds the preview group at the top of a record form, if the table has one.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_preview(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    doc_key: &DocKey,
    table: &str,
    key: &Key,
    project: &Project,
    record: &Record,
    source: Option<&AppBitmapSource>,
    y: i32,
) -> (Option<RecordPreview>, i32) {
    let Some(source) = source else {
        return (None, y);
    };
    match table {
        "npcs" => {
            let group = add_preview_group(ui, scroll, y, 182, "Preview");
            let viewport = add_viewport(
                ui,
                group,
                10,
                24,
                NPC_PREVIEW_WIDTH as i32,
                NPC_PREVIEW_HEIGHT as i32,
                doc_key,
                Some(PreviewPart::Npc),
                source,
                true,
            );
            ui.add(group, Label::new("Direction:").bounds(176, 26, 80, 14));
            for (index, direction) in Direction::ALL.iter().enumerate() {
                let caption = match direction {
                    Direction::Down => "Down",
                    Direction::Left => "Left",
                    Direction::Up => "Up",
                    Direction::Right => "Right",
                };
                ui.add(
                    group,
                    Button::new(caption)
                        .bounds(176 + index as i32 * 50, 42, 46, 21)
                        .on_click(Msg::Preview(PreviewMsg::NpcDirection {
                            doc: doc_key.clone(),
                            direction: *direction,
                        })),
                );
            }
            ui.add(group, Label::new("Action:").bounds(176, 72, 80, 14));
            let action_combo = ui.add(
                group,
                ComboBox::new()
                    .style(ComboStyle::DropDownList)
                    .items(["Stand", "Walk", "Attack"])
                    .selected(0)
                    .bounds(176, 88, 120, 21)
                    .on_change({
                        let doc = doc_key.clone();
                        move |row| {
                            let action = match row {
                                Some(1) => NpcAction::Walk,
                                Some(2) => NpcAction::Attack,
                                _ => NpcAction::Stand,
                            };
                            Msg::Preview(PreviewMsg::NpcAction {
                                doc: doc.clone(),
                                action,
                            })
                        }
                    }),
            );
            let animate_button = ui.add(
                group,
                Button::new("Animate")
                    .toggle(true)
                    .checked(true)
                    .bounds(176, 120, 72, 21)
                    .on_toggle({
                        let doc = doc_key.clone();
                        move |animate| {
                            Msg::Preview(PreviewMsg::NpcAnimate {
                                doc: doc.clone(),
                                animate,
                            })
                        }
                    }),
            );
            let graphic = graphic_value(project, "npcs", record, "gfx021");
            let preview = NpcPreview {
                viewport,
                animate_button,
                action_combo,
                state: RefCell::new(NpcPreviewState {
                    direction: Direction::Down,
                    action: NpcAction::Stand,
                    animate: true,
                    clock: Clock::default(),
                    graphic,
                    last_key: None,
                }),
                source: source.clone(),
            };
            let record_preview = RecordPreview::Npc(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            (Some(record_preview), y + 190)
        }
        "items" => {
            let group = add_preview_group(ui, scroll, y, ITEM_PREVIEW_GROUP_HEIGHT, "Preview");
            let size = item_size_value(project, record);
            let (inventory_w, inventory_h) = compact_inventory_viewport(size);
            ui.add(
                group,
                Label::new("Inventory").bounds(
                    ITEM_PREVIEW_INVENTORY_X,
                    ITEM_PREVIEW_LABEL_Y,
                    104,
                    14,
                ),
            );
            let icon_viewport = add_viewport(
                ui,
                group,
                ITEM_PREVIEW_INVENTORY_X,
                ITEM_PREVIEW_VIEW_Y,
                inventory_w,
                inventory_h,
                doc_key,
                None,
                source,
                false,
            );
            ui.add(
                group,
                Label::new("Ground (iso grid)").bounds(
                    ITEM_PREVIEW_GROUND_X,
                    ITEM_PREVIEW_LABEL_Y,
                    140,
                    14,
                ),
            );
            let ground_viewport = add_viewport(
                ui,
                group,
                ITEM_PREVIEW_GROUND_X,
                ITEM_PREVIEW_VIEW_Y,
                ITEM_GROUND_VIEWPORT.0,
                ITEM_GROUND_VIEWPORT.1,
                doc_key,
                None,
                source,
                false,
            );
            ui.add(
                group,
                Label::new("Pillow").bounds(ITEM_PREVIEW_PILLOW_X, ITEM_PREVIEW_LABEL_Y, 112, 14),
            );
            let pillow_viewport = add_viewport(
                ui,
                group,
                ITEM_PREVIEW_PILLOW_X,
                ITEM_PREVIEW_VIEW_Y,
                ITEM_PILLOW_VIEWPORT.0,
                ITEM_PILLOW_VIEWPORT.1,
                doc_key,
                None,
                source,
                false,
            );
            let character_label = ui.add(
                group,
                Label::new("Equipment").bounds(
                    ITEM_PREVIEW_CHARACTER_X,
                    ITEM_PREVIEW_LABEL_Y,
                    150,
                    14,
                ),
            );
            let character_viewport = add_viewport(
                ui,
                group,
                ITEM_PREVIEW_CHARACTER_X,
                ITEM_PREVIEW_VIEW_Y,
                ITEM_CHARACTER_VIEWPORT.0,
                ITEM_CHARACTER_VIEWPORT.1,
                doc_key,
                None,
                source,
                false,
            );
            let direction_label = ui.add(
                group,
                Label::new("Direction:").bounds(
                    ITEM_PREVIEW_DIRECTION_X,
                    ITEM_PREVIEW_LABEL_Y,
                    70,
                    14,
                ),
            );
            let mut buttons_vec = Vec::with_capacity(4);
            for (index, direction) in Direction::ALL.iter().enumerate() {
                let caption = match direction {
                    Direction::Down => "Down",
                    Direction::Left => "Left",
                    Direction::Up => "Up",
                    Direction::Right => "Right",
                };
                let button = ui.add(
                    group,
                    Button::new(caption)
                        .bounds(
                            ITEM_PREVIEW_DIRECTION_X,
                            ITEM_PREVIEW_VIEW_Y + index as i32 * 26,
                            70,
                            21,
                        )
                        .on_click(Msg::Preview(PreviewMsg::ItemDirection {
                            doc: doc_key.clone(),
                            direction: *direction,
                        })),
                );
                buttons_vec.push(button);
            }
            let direction_buttons: [Handle<Button<Msg>>; 4] = buttons_vec
                .try_into()
                .unwrap_or_else(|_| unreachable!("four direction buttons"));
            let graphic = graphic_value(project, "items", record, "gfx023");
            let equipment = project
                .schema("items")
                .and_then(|schema| doll_from_item(record, schema));
            let preview = ItemPreview {
                icon_viewport,
                ground_viewport,
                pillow_viewport,
                character_viewport,
                character_label,
                direction_label,
                direction_buttons,
                state: RefCell::new(ItemPreviewState {
                    direction: Direction::Down,
                    graphic,
                    size,
                    equipment,
                    last_inventory: None,
                    last_ground: None,
                    last_pillow: None,
                    last_character: None,
                }),
                source: source.clone(),
            };
            let record_preview = RecordPreview::Item(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            (Some(record_preview), y + 190)
        }
        "spells" => {
            let group = add_preview_group(ui, scroll, y, 236, "Effect preview");
            let viewport = add_viewport(
                ui,
                group,
                10,
                24,
                SPELL_PREVIEW_WIDTH as i32,
                SPELL_PREVIEW_HEIGHT as i32,
                doc_key,
                Some(PreviewPart::Spell),
                source,
                true,
            );
            let play_button = ui.add(
                group,
                Button::new("Play")
                    .toggle(true)
                    .checked(true)
                    .bounds(242, 28, 70, 21)
                    .on_toggle({
                        let doc = doc_key.clone();
                        move |playing| {
                            Msg::Preview(PreviewMsg::SpellPlay {
                                doc: doc.clone(),
                                playing,
                            })
                        }
                    }),
            );
            let loop_button = ui.add(
                group,
                Button::new("Loop")
                    .toggle(true)
                    .checked(true)
                    .bounds(242, 56, 70, 21)
                    .on_toggle({
                        let doc = doc_key.clone();
                        move |looping| {
                            Msg::Preview(PreviewMsg::SpellLoop {
                                doc: doc.clone(),
                                looping,
                            })
                        }
                    }),
            );
            let graphic = graphic_value(project, "spells", record, "gfx024");
            let preview = SpellPreview {
                viewport,
                play_button,
                loop_button,
                state: RefCell::new(SpellPreviewState {
                    playing: true,
                    looping: true,
                    clock: Clock::default(),
                    graphic,
                    last_key: None,
                }),
                source: source.clone(),
            };
            let record_preview = RecordPreview::Spell(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            (Some(record_preview), y + 244)
        }
        _ => (None, y),
    }
}

fn npc_preview_frame(clock: Clock, graphic: i64, action: NpcAction, animate: bool) -> u8 {
    if !animate {
        return 0;
    }
    match action {
        NpcAction::Stand => npc_frame_for(clock, graphic, NpcAction::Stand, 0).unwrap_or(0),
        NpcAction::Walk | NpcAction::Attack | NpcAction::AltAttack => {
            (clock.animate_passes() % 4) as u8
        }
    }
}

fn refresh_npc(ui: &mut Ui<Msg>, preview: &NpcPreview, table: &str, key: &Key, project: &Project) {
    let record = record_for(project, table, key);
    let graphic = record
        .map(|record| graphic_value(project, table, record, "gfx021"))
        .unwrap_or(0);
    let mut state = preview.state.borrow_mut();
    if state.graphic != graphic {
        state.graphic = graphic;
        state.clock = Clock::default();
    }
    let frame = npc_preview_frame(state.clock, state.graphic, state.action, state.animate);
    let scene_key = NpcSceneKey {
        graphic: state.graphic,
        direction: state.direction,
        action: state.action,
        frame,
        animate: state.animate,
    };
    if state.last_key.as_ref() == Some(&scene_key) {
        return;
    }
    let scene = ActorPreview::new(NPC_PREVIEW_WIDTH, NPC_PREVIEW_HEIGHT).npc_scene(
        state.graphic,
        state.direction,
        state.action,
        frame,
        None,
        &preview.source,
    );
    ui[preview.viewport]
        .renderer_mut()
        .set_scene(scene, Camera::identity());
    if ui[preview.viewport].is_animating() != state.animate {
        ui[preview.viewport].set_animating(state.animate);
    }
    state.last_key = Some(scene_key);
}

/// Raw EIF item `size` (`ItemSize` 0..=7) from the record's schema enum.
pub fn item_size_value(project: &Project, record: &Record) -> u8 {
    let Some(schema) = project.schema("items") else {
        return 0;
    };
    let Some(field) = schema.fields.iter().find(|field| field.name == "size") else {
        return 0;
    };
    match record.get(&field.name) {
        Some(Value::Enum(variant)) => {
            let FieldType::Enum { name } = &field.ty else {
                return 0;
            };
            schema
                .enum_def(name)
                .and_then(|definition| definition.values.get(variant))
                .copied()
                .filter(|value| (0..=7).contains(value))
                .unwrap_or(0) as u8
        }
        Some(Value::Int(value)) if (0..=7).contains(value) => *value as u8,
        _ => 0,
    }
}

/// Size of the compact inventory excerpt: the item's cell span plus one
/// cell of margin on each side, clamped to the gfx002 panel art.
pub fn compact_inventory_viewport(size: u8) -> (i32, i32) {
    let (cols, rows) = gfx_ids::item_grid_span(size);
    let width = (i32::from(cols) + 2) * INVENTORY_CELL_SIZE;
    let height = (i32::from(rows) + 2) * INVENTORY_CELL_SIZE;
    (
        width.min(ITEM_INVENTORY_PANEL.0),
        height.min(ITEM_INVENTORY_PANEL.1),
    )
}

/// Client-style inventory scene: the inventory panel background, a hover
/// highlight for each grid cell the item occupies, and the item icon at the
/// top-left of its first cell (`Gfx_interface.cpp:2431-2496`;
/// `docs/rendering/effects.md` §2.1-2.2).
pub fn inventory_scene(graphic: i64, size: u8, source: &AppBitmapSource) -> Scene {
    let mut scene = Scene::new();
    let panel = BitmapRef::new(2, 144);
    if source.size(panel).is_some() {
        scene.sprites.push(Sprite::new(panel, (0, 0)));
    }
    let (cols, rows) = gfx_ids::item_grid_span(size);
    let highlight = BitmapRef::new(2, 127);
    if source.size(highlight).is_some() {
        // `GetSlotHighlightRect(1)` is 23x23 at source top `23 + 163 = 186`
        // (`Gfx_interface.cpp:674-684`), blitted one pixel inside each cell
        // (`Gfx_interface.cpp:2464-2467`).
        let src_rect = Some(IRect::new(0, 186, 23, 23));
        for row in 0..rows {
            for col in 0..cols {
                let dst = (
                    INVENTORY_GRID_ORIGIN.0 + 1 + INVENTORY_CELL_SIZE * i32::from(col),
                    INVENTORY_GRID_ORIGIN.1 + INVENTORY_CELL_SIZE * i32::from(row),
                );
                scene.sprites.push(Sprite {
                    src: highlight,
                    src_rect,
                    dst,
                    flip_x: false,
                    blend: Blend::Keyed,
                });
            }
        }
    }
    if let Some((src, src_rect)) = inventory_icon(graphic)
        && source.size(src).is_some()
    {
        // Whole bitmap, top-left of the first cell, no centering or scaling
        // (`Gfx_interface.cpp:2481-2483`).
        scene.sprites.push(Sprite {
            src,
            src_rect,
            dst: INVENTORY_GRID_ORIGIN,
            flip_x: false,
            blend: Blend::Keyed,
        });
    }
    scene
}

/// Ground item preview on a small 2D iso grid with a real ground tile.
pub fn ground_scene(graphic: i64, source: &AppBitmapSource) -> Scene {
    let preview = ActorPreview::new(ITEM_GROUND_VIEWPORT.0 as u32, ITEM_GROUND_VIEWPORT.1 as u32);
    let anchor = preview.anchor;
    let mut sprites = Vec::new();
    // Draw a real ground tile (`g`, gfx003 resource `g + 100`,
    // `docs/rendering/map.md` §3.1); never the pillow (resource 100).
    let tile = (101..=110u32)
        .map(|id| BitmapRef::new(3, id))
        .find(|bitmap| source.size(*bitmap).is_some());
    if let Some(tile) = tile {
        sprites.push(Sprite::new(tile, anchor));
    }
    sprites.extend(ground_item_sprites(source, graphic, 1, false, anchor));
    let mut scene = preview.scene(sprites);
    // An iso grid around the centre tile: tile `(dx, dy)` has top-left
    // `anchor + (32*dx - 32*dy, 16*dx + 16*dy)` (`docs/rendering/map.md` §2.2).
    let color = [76, 96, 128];
    for dx in -1..=1 {
        for dy in -1..=1 {
            let x = anchor.0 + 32 * dx - 32 * dy;
            let y = anchor.1 + 16 * dx + 16 * dy;
            let corners = [(x + 32, y), (x + 64, y + 16), (x + 32, y + 32), (x, y + 16)];
            for edge in 0..4 {
                let start = corners[edge];
                let end = corners[(edge + 1) % 4];
                scene.lines.push(Line::new(start, end, color, 150));
            }
        }
    }
    scene
}

/// Locker/chest/trade "pillow" preview: the item's ground graphic centered on
/// `gfx003` resource 100 (`TileBitmap_ItemSlot`, `Gfxprotection.h:6`,
/// `SLOT_GFX_FILE 3`, `Gfxprotection.h:142`).
///
/// The client draws the slot at the row origin and the item centered at
/// `(slot_x + 22, slot_y + 8)` from the slot bitmap's top-left in chest, trade
/// and shop windows (`Gfx_game.cpp:821-840`, `Gfx_game.cpp:1927-1945`,
/// `Gfx_game.cpp:1728-1745`; locker uses 21,8, `Gfx_game.cpp:1016-1033`).
pub fn pillow_scene(graphic: i64, source: &AppBitmapSource) -> Scene {
    let mut scene = Scene::new();
    scene.clear = Some([30, 30, 38]);
    let center = (ITEM_PILLOW_VIEWPORT.0 / 2, ITEM_PILLOW_VIEWPORT.1 / 2);
    let pillow_origin = (
        center.0 - ITEM_SLOT_ITEM_ANCHOR.0,
        center.1 - ITEM_SLOT_ITEM_ANCHOR.1,
    );
    let pillow = BitmapRef::new(3, ITEM_SLOT_RESOURCE);
    if source.size(pillow).is_some() {
        scene.sprites.push(Sprite::new(pillow, pillow_origin));
    }
    // `ground_item_sprites` centers the item on `tile_anchor + (32, 16)`, so
    // pass the corresponding anchor to center the item on the pillow's client
    // item anchor (`pillow_origin + ITEM_SLOT_ITEM_ANCHOR` = `center`).
    let item_anchor = (center.0 - 32, center.1 - 16);
    scene
        .sprites
        .extend(ground_item_sprites(source, graphic, 1, false, item_anchor));
    scene
}

fn equipment_with(doll: DollGraphic) -> Equipment {
    let mut equipment = Equipment::none();
    match doll.slot {
        Some(EquipSlot::Weapon) => equipment.weapon = Some(doll),
        Some(EquipSlot::Shield) => equipment.shield = Some(doll),
        Some(EquipSlot::Armor) => equipment.armor = Some(doll),
        Some(EquipSlot::Hat) => equipment.hat = Some(doll),
        Some(EquipSlot::Boots) => equipment.boots = Some(doll),
        None => {}
    }
    equipment
}

fn refresh_item(
    ui: &mut Ui<Msg>,
    preview: &ItemPreview,
    table: &str,
    key: &Key,
    project: &Project,
) {
    let record = record_for(project, table, key);
    let graphic = record
        .map(|record| graphic_value(project, table, record, "gfx023"))
        .unwrap_or(0);
    let size = record
        .map(|record| item_size_value(project, record))
        .unwrap_or(0);
    let equipment = record.and_then(|record| {
        project
            .schema(table)
            .and_then(|schema| doll_from_item(record, schema))
    });
    let mut state = preview.state.borrow_mut();
    state.graphic = graphic;
    state.size = size;
    state.equipment = equipment;
    let inventory_key = InventorySceneKey { graphic, size };
    if state.last_inventory.as_ref() != Some(&inventory_key) {
        let scene = inventory_scene(graphic, size, &preview.source);
        let (width, height) = compact_inventory_viewport(size);
        ui[preview.icon_viewport].set_bounds(
            ITEM_PREVIEW_INVENTORY_X,
            ITEM_PREVIEW_VIEW_Y,
            width,
            height,
        );
        ui[preview.icon_viewport]
            .renderer_mut()
            .set_scene(scene, Camera::identity());
        state.last_inventory = Some(inventory_key);
    }
    let ground_key = IconSceneKey { graphic };
    if state.last_ground.as_ref() != Some(&ground_key) {
        let scene = ground_scene(graphic, &preview.source);
        ui[preview.ground_viewport]
            .renderer_mut()
            .set_scene(scene, Camera::identity());
        state.last_ground = Some(ground_key.clone());
    }
    if state.last_pillow.as_ref() != Some(&ground_key) {
        let scene = pillow_scene(graphic, &preview.source);
        ui[preview.pillow_viewport]
            .renderer_mut()
            .set_scene(scene, Camera::identity());
        state.last_pillow = Some(ground_key);
    }
    let visible = equipment.is_some();
    if ui[preview.character_viewport].is_visible() != visible {
        ui[preview.character_viewport].set_visible(visible);
        ui[preview.character_label].set_visible(visible);
        ui[preview.direction_label].set_visible(visible);
        for button in preview.direction_buttons {
            ui[button].set_visible(visible);
        }
    }
    let char_key = ItemSceneKey {
        graphic,
        size,
        equipment,
        direction: state.direction,
    };
    if state.last_character.as_ref() != Some(&char_key) {
        let scene = match equipment {
            Some(doll) => ActorPreview::new(
                ITEM_CHARACTER_VIEWPORT.0 as u32,
                ITEM_CHARACTER_VIEWPORT.1 as u32,
            )
            .character_scene(
                Appearance::new(Gender::Female),
                equipment_with(doll),
                state.direction,
                CharacterAction::Stand,
                0,
            ),
            None => Scene::new(),
        };
        ui[preview.character_viewport]
            .renderer_mut()
            .set_scene(scene, Camera::identity());
        state.last_character = Some(char_key);
    }
}

fn spell_frame_and_finished(graphic: i64, clock: Clock, looping: bool) -> (u32, bool) {
    if graphic <= 0 {
        return (0, false);
    }
    let Ok(effect_id) = u8::try_from(graphic - 1) else {
        return (0, false);
    };
    let Some(timing) = effect_timing(effect_id) else {
        return (0, false);
    };
    let frames = u64::from(timing.frames.max(1));
    let total = frames.saturating_mul(u64::from(timing.loops.max(1)));
    let passes = clock.animate_passes();
    if looping {
        ((passes % frames) as u32, false)
    } else if passes >= total {
        ((((total - 1) % frames) as u32), true)
    } else {
        ((passes % frames) as u32, false)
    }
}

fn refresh_spell(
    ui: &mut Ui<Msg>,
    preview: &SpellPreview,
    table: &str,
    key: &Key,
    project: &Project,
) {
    let record = record_for(project, table, key);
    let graphic = record
        .map(|record| graphic_value(project, table, record, "gfx024"))
        .unwrap_or(0);
    let mut state = preview.state.borrow_mut();
    if state.graphic != graphic {
        state.graphic = graphic;
        state.clock = Clock::default();
    }
    let (frame, finished) = spell_frame_and_finished(state.graphic, state.clock, state.looping);
    let scene_key = SpellSceneKey {
        graphic: state.graphic,
        frame,
    };
    if state.last_key.as_ref() != Some(&scene_key) {
        let scene = effect_preview_scene(
            state.graphic,
            frame,
            SPELL_PREVIEW_WIDTH,
            SPELL_PREVIEW_HEIGHT,
            &preview.source,
        );
        ui[preview.viewport]
            .renderer_mut()
            .set_scene(scene, Camera::identity());
        state.last_key = Some(scene_key);
    }
    if finished && state.playing && !state.looping {
        state.playing = false;
        ui[preview.viewport].set_animating(false);
        ui[preview.play_button].set_checked(false);
    } else if ui[preview.viewport].is_animating() != state.playing {
        ui[preview.viewport].set_animating(state.playing);
    }
}

/// Refreshes a preview from the current record model (after edits and undo/redo).
pub fn refresh_preview(
    ui: &mut Ui<Msg>,
    table: &str,
    key: &Key,
    preview: &RecordPreview,
    project: &Project,
) {
    match preview {
        RecordPreview::Npc(preview) => refresh_npc(ui, preview, table, key, project),
        RecordPreview::Item(preview) => refresh_item(ui, preview, table, key, project),
        RecordPreview::Spell(preview) => refresh_spell(ui, preview, table, key, project),
    }
}

/// Handles a preview control or animation-frame message for one record editor.
pub fn handle_preview_message(
    ui: &mut Ui<Msg>,
    table: &str,
    key: &Key,
    preview: &RecordPreview,
    project: &Project,
    message: &PreviewMsg,
) {
    match message {
        PreviewMsg::NpcDirection { direction, .. } => {
            if let RecordPreview::Npc(npc) = preview {
                npc.state.borrow_mut().direction = *direction;
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::NpcAction { action, .. } => {
            if let RecordPreview::Npc(npc) = preview {
                {
                    let mut state = npc.state.borrow_mut();
                    state.action = *action;
                    state.clock = Clock::default();
                }
                ui[npc.action_combo].select(Some(match action {
                    NpcAction::Walk => 1,
                    NpcAction::Attack | NpcAction::AltAttack => 2,
                    NpcAction::Stand => 0,
                }));
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::NpcAnimate { animate, .. } => {
            if let RecordPreview::Npc(npc) = preview {
                npc.state.borrow_mut().animate = *animate;
                ui[npc.animate_button].set_checked(*animate);
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::ItemDirection { direction, .. } => {
            if let RecordPreview::Item(item) = preview {
                item.state.borrow_mut().direction = *direction;
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::SpellPlay { playing, .. } => {
            if let RecordPreview::Spell(spell) = preview {
                {
                    let mut state = spell.state.borrow_mut();
                    state.playing = *playing;
                    if *playing {
                        state.clock = Clock::default();
                    }
                }
                ui[spell.play_button].set_checked(*playing);
                ui[spell.viewport].set_animating(*playing);
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::SpellLoop { looping, .. } => {
            if let RecordPreview::Spell(spell) = preview {
                spell.state.borrow_mut().looping = *looping;
                ui[spell.loop_button].set_checked(*looping);
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::Frame { part, since, .. } => match (part, preview) {
            (PreviewPart::Npc, RecordPreview::Npc(npc)) => {
                let animate = npc.state.borrow().animate;
                if !animate {
                    return;
                }
                npc.state.borrow_mut().clock.advance_elapsed(*since);
                refresh_preview(ui, table, key, preview, project);
            }
            (PreviewPart::Spell, RecordPreview::Spell(spell)) => {
                let playing = spell.state.borrow().playing;
                if !playing {
                    return;
                }
                spell.state.borrow_mut().clock.advance_elapsed(*since);
                refresh_preview(ui, table, key, preview, project);
            }
            _ => {}
        },
    }
}
