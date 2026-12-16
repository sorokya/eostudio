//! Live record-editor previews (M4 A9).
//!
//! NPC records get an animated `ActorPreview` scene with direction, action and
//! animation controls; item records get their inventory icon and ground
//! graphic plus a default-appearance character wearing the item when it is
//! equipment; spell records get an animated `effect_preview_scene` with play
//! and loop controls. Every preview is a small bevel `Viewport` fed by a
//! `SceneViewport` over the app's shared `AppBitmapSource`.

use std::cell::RefCell;
use std::collections::BTreeMap;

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
    doll_from_item, effect_timing, npc_frame_for, npc_sprites,
};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::record::GROUP_X;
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
/// Width of the item preview group: its widest row (inventory, ground,
/// equipment and direction controls) fits with right and bottom margins.
pub const ITEM_PREVIEW_GROUP_WIDTH: i32 = 512;
/// Width of the NPC preview group: the direction/action controls end at x=372.
pub const NPC_PREVIEW_GROUP_WIDTH: i32 = 384;
/// Width of the spell preview group: the play/loop buttons end at x=312.
pub const SPELL_PREVIEW_GROUP_WIDTH: i32 = 324;
const ITEM_PREVIEW_GROUP_HEIGHT: i32 = 188;
const ITEM_PREVIEW_LABEL_Y: i32 = 22;
const ITEM_PREVIEW_VIEW_Y: i32 = 38;
const ITEM_PREVIEW_INVENTORY_X: i32 = 10;
const ITEM_PREVIEW_GAP: i32 = 8;
/// The inventory item grid origin relative to the panel at client `(102, 330)`:
/// item blits use `(26*grid_x + 114, 26*grid_y + 339)`
/// (`Gfx_interface.cpp:2481-2483`).
pub const INVENTORY_GRID_ORIGIN: (i32, i32) = (12, 9);
pub const ITEM_GROUND_VIEWPORT: (i32, i32) = (140, 96);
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
    tile: Option<BitmapRef>,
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
    tile: Option<BitmapRef>,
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
    pub group: Handle<GroupBox>,
    pub viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub direction_label: Handle<Label>,
    pub action_label: Handle<Label>,
    pub direction_buttons: [Handle<Button<Msg>>; 4],
    pub animate_button: Handle<Button<Msg>>,
    pub action_combo: Handle<ComboBox<Msg>>,
    pub state: RefCell<NpcPreviewState>,
    ground_tile: Option<BitmapRef>,
    source: AppBitmapSource,
}

#[derive(Debug, Clone)]
pub struct ItemPreview {
    pub group: Handle<GroupBox>,
    /// The client-style inventory grid with the item icon and its cell span.
    pub icon_viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub inventory_label: Handle<Label>,
    pub ground_viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub ground_label: Handle<Label>,
    pub character_viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub character_label: Handle<Label>,
    pub direction_label: Handle<Label>,
    pub direction_buttons: [Handle<Button<Msg>>; 4],
    pub state: RefCell<ItemPreviewState>,
    ground_tile: Option<BitmapRef>,
    source: AppBitmapSource,
}

#[derive(Debug, Clone)]
pub struct SpellPreview {
    pub group: Handle<GroupBox>,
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
    width: i32,
    height: i32,
    caption: &str,
) -> Handle<GroupBox> {
    ui.add(
        scroll,
        GroupBox::new(caption)
            .anchors(Anchors::LEFT | Anchors::TOP)
            .bounds(GROUP_X, y, width, height),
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
            const GROUP_HEIGHT: i32 = 184;
            let group = add_preview_group(
                ui,
                scroll,
                y,
                NPC_PREVIEW_GROUP_WIDTH,
                GROUP_HEIGHT,
                "Preview",
            );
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
            let direction_label = ui.add(group, Label::new("Direction:").bounds(176, 26, 80, 14));
            let mut buttons_vec = Vec::with_capacity(4);
            for (index, direction) in Direction::ALL.iter().enumerate() {
                let caption = match direction {
                    Direction::Down => "Down",
                    Direction::Left => "Left",
                    Direction::Up => "Up",
                    Direction::Right => "Right",
                };
                buttons_vec.push(
                    ui.add(
                        group,
                        Button::new(caption)
                            .bounds(176 + index as i32 * 50, 42, 46, 21)
                            .on_click(Msg::Preview(PreviewMsg::NpcDirection {
                                doc: doc_key.clone(),
                                direction: *direction,
                            })),
                    ),
                );
            }
            let direction_buttons: [Handle<Button<Msg>>; 4] = buttons_vec
                .try_into()
                .unwrap_or_else(|_| unreachable!("four direction buttons"));
            let action_label = ui.add(group, Label::new("Action:").bounds(176, 72, 80, 14));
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
            let ground_tile = preview_ground_tile(project, source);
            let preview = NpcPreview {
                group,
                viewport,
                direction_label,
                action_label,
                direction_buttons,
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
                ground_tile,
                source: source.clone(),
            };
            let record_preview = RecordPreview::Npc(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            (Some(record_preview), y + GROUP_HEIGHT + 4)
        }
        "items" => {
            let group = add_preview_group(
                ui,
                scroll,
                y,
                ITEM_PREVIEW_GROUP_WIDTH,
                ITEM_PREVIEW_GROUP_HEIGHT,
                "Preview",
            );
            let size = item_size_value(project, record);
            let (inventory_w, inventory_h) = compact_inventory_viewport(size);
            let (inventory_x, ground_x, character_x, direction_x) = item_preview_positions(size);
            let inventory_label = ui.add(
                group,
                Label::new("Inventory").bounds(inventory_x, ITEM_PREVIEW_LABEL_Y, inventory_w, 14),
            );
            let icon_viewport = add_viewport(
                ui,
                group,
                inventory_x,
                ITEM_PREVIEW_VIEW_Y,
                inventory_w,
                inventory_h,
                doc_key,
                None,
                source,
                false,
            );
            let ground_label = ui.add(
                group,
                Label::new("Ground (iso grid)").bounds(
                    ground_x,
                    ITEM_PREVIEW_LABEL_Y,
                    ITEM_GROUND_VIEWPORT.0,
                    14,
                ),
            );
            let ground_viewport = add_viewport(
                ui,
                group,
                ground_x,
                ITEM_PREVIEW_VIEW_Y,
                ITEM_GROUND_VIEWPORT.0,
                ITEM_GROUND_VIEWPORT.1,
                doc_key,
                None,
                source,
                false,
            );
            let character_label = ui.add(
                group,
                Label::new("Equipment").bounds(
                    character_x,
                    ITEM_PREVIEW_LABEL_Y,
                    ITEM_CHARACTER_VIEWPORT.0,
                    14,
                ),
            );
            let character_viewport = add_viewport(
                ui,
                group,
                character_x,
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
                Label::new("Direction:").bounds(direction_x, ITEM_PREVIEW_LABEL_Y, 70, 14),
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
                        .bounds(direction_x, ITEM_PREVIEW_VIEW_Y + index as i32 * 26, 70, 21)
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
            let ground_tile = preview_ground_tile(project, source);
            let preview = ItemPreview {
                group,
                icon_viewport,
                inventory_label,
                ground_viewport,
                ground_label,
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
                    last_character: None,
                }),
                ground_tile,
                source: source.clone(),
            };
            let record_preview = RecordPreview::Item(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            (Some(record_preview), y + ITEM_PREVIEW_GROUP_HEIGHT + 4)
        }
        "spells" => {
            let group = add_preview_group(
                ui,
                scroll,
                y,
                SPELL_PREVIEW_GROUP_WIDTH,
                236,
                "Effect preview",
            );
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
                group,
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
            (Some(record_preview), y + 240)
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
        tile: preview.ground_tile,
    };
    if state.last_key.as_ref() == Some(&scene_key) {
        return;
    }
    let preview_stage = ActorPreview::new(NPC_PREVIEW_WIDTH, NPC_PREVIEW_HEIGHT);
    let anchor = preview_stage.anchor;
    let mut sprites = Vec::new();
    if let Some(tile) = preview.ground_tile {
        sprites.push(Sprite::new(tile, anchor));
    }
    sprites.extend(npc_sprites(
        state.graphic,
        state.direction,
        state.action,
        frame,
        anchor,
        None,
        &preview.source,
    ));
    let mut scene = preview_stage.scene(sprites);
    scene.lines.extend(iso_grid_lines(anchor));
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

/// Left edge of the inventory, ground, equipment and direction controls for
/// an item of `size`, with a fixed gap between neighbours.
fn item_preview_positions(size: u8) -> (i32, i32, i32, i32) {
    let (inventory_w, _) = compact_inventory_viewport(size);
    let inventory_x = ITEM_PREVIEW_INVENTORY_X;
    let ground_x = inventory_x + inventory_w + ITEM_PREVIEW_GAP;
    let character_x = ground_x + ITEM_GROUND_VIEWPORT.0 + ITEM_PREVIEW_GAP;
    let direction_x = character_x + ITEM_CHARACTER_VIEWPORT.0 + ITEM_PREVIEW_GAP;
    (inventory_x, ground_x, character_x, direction_x)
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

/// Whether `tile` is a single 64x32 ground tile with visible (non-black)
/// pixels. Animated ground tiles are 256x32 four-frame sheets (`gfx003`
/// resource 555 for map graphic 455, for example), which must not be drawn
/// whole as one tile.
fn is_single_ground_tile(source: &AppBitmapSource, tile: BitmapRef) -> bool {
    if tile.gfx != 3 || tile.id == 100 || source.size(tile) != Some((64, 32)) {
        return false;
    }
    source.pixels(tile).is_some_and(|image| {
        image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
    })
}

/// Picks a real map ground tile for previews: the most common non-zero
/// single-frame graphic (64x32, not an animated 256x32 sheet) in the ground
/// layer of all project maps, mapped to gfx003 resource `g + 100`
/// (`docs/rendering/map.md` §3.1). Never returns the item-slot "pillow"
/// resource 100; falls back to the first present 64x32 tile 101..=110.
pub fn preview_ground_tile(project: &Project, source: &AppBitmapSource) -> Option<BitmapRef> {
    let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
    for map in project.maps.values() {
        let Some(layer) = map.graphic_layers.first() else {
            continue;
        };
        for row in &layer.rows {
            for tile in &row.tiles {
                if tile.graphic > 0 {
                    *counts.entry(tile.graphic).or_insert(0) += 1;
                }
            }
        }
    }
    let mut candidates: Vec<(i32, usize)> = counts.into_iter().collect();
    candidates.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    for (graphic, _) in candidates {
        let Ok(graphic) = u32::try_from(graphic) else {
            continue;
        };
        let Some(id) = graphic.checked_add(100) else {
            continue;
        };
        let tile = BitmapRef::new(3, id);
        if is_single_ground_tile(source, tile) {
            return Some(tile);
        }
    }
    (101..=110u32)
        .map(|id| BitmapRef::new(3, id))
        .find(|tile| is_single_ground_tile(source, *tile))
}

/// Iso grid lines around the centre tile: tile `(dx, dy)` has top-left
/// `anchor + (32*dx - 32*dy, 16*dx + 16*dy)` (`docs/rendering/map.md` §2.2).
pub fn iso_grid_lines(anchor: (i32, i32)) -> Vec<Line> {
    let color = [76, 96, 128];
    let mut lines = Vec::with_capacity(9 * 4);
    for dx in -1..=1 {
        for dy in -1..=1 {
            let x = anchor.0 + 32 * dx - 32 * dy;
            let y = anchor.1 + 16 * dx + 16 * dy;
            let corners = [(x + 32, y), (x + 64, y + 16), (x + 32, y + 32), (x, y + 16)];
            for edge in 0..4 {
                let start = corners[edge];
                let end = corners[(edge + 1) % 4];
                lines.push(Line::new(start, end, color, 150));
            }
        }
    }
    lines
}

/// Ground item preview on a small 2D iso grid with a real ground tile.
pub fn ground_scene(graphic: i64, tile: Option<BitmapRef>, source: &AppBitmapSource) -> Scene {
    let preview = ActorPreview::new(ITEM_GROUND_VIEWPORT.0 as u32, ITEM_GROUND_VIEWPORT.1 as u32);
    let anchor = preview.anchor;
    let mut sprites = Vec::new();
    if let Some(tile) = tile {
        sprites.push(Sprite::new(tile, anchor));
    }
    sprites.extend(ground_item_sprites(source, graphic, 1, false, anchor));
    let mut scene = preview.scene(sprites);
    scene.lines.extend(iso_grid_lines(anchor));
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
        let (inventory_x, ground_x, character_x, direction_x) = item_preview_positions(size);
        ui[preview.icon_viewport].set_bounds(inventory_x, ITEM_PREVIEW_VIEW_Y, width, height);
        ui[preview.inventory_label].set_bounds(inventory_x, ITEM_PREVIEW_LABEL_Y, width, 14);
        ui[preview.ground_label].set_bounds(
            ground_x,
            ITEM_PREVIEW_LABEL_Y,
            ITEM_GROUND_VIEWPORT.0,
            14,
        );
        ui[preview.ground_viewport].set_bounds(
            ground_x,
            ITEM_PREVIEW_VIEW_Y,
            ITEM_GROUND_VIEWPORT.0,
            ITEM_GROUND_VIEWPORT.1,
        );
        ui[preview.character_label].set_bounds(
            character_x,
            ITEM_PREVIEW_LABEL_Y,
            ITEM_CHARACTER_VIEWPORT.0,
            14,
        );
        ui[preview.character_viewport].set_bounds(
            character_x,
            ITEM_PREVIEW_VIEW_Y,
            ITEM_CHARACTER_VIEWPORT.0,
            ITEM_CHARACTER_VIEWPORT.1,
        );
        ui[preview.direction_label].set_bounds(direction_x, ITEM_PREVIEW_LABEL_Y, 70, 14);
        for (index, button) in preview.direction_buttons.iter().enumerate() {
            ui[*button].set_bounds(direction_x, ITEM_PREVIEW_VIEW_Y + index as i32 * 26, 70, 21);
        }
        ui[preview.icon_viewport]
            .renderer_mut()
            .set_scene(scene, Camera::identity());
        state.last_inventory = Some(inventory_key);
    }
    let ground_key = IconSceneKey {
        graphic,
        tile: preview.ground_tile,
    };
    if state.last_ground.as_ref() != Some(&ground_key) {
        let scene = ground_scene(graphic, preview.ground_tile, &preview.source);
        ui[preview.ground_viewport]
            .renderer_mut()
            .set_scene(scene, Camera::identity());
        state.last_ground = Some(ground_key);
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

impl RecordPreview {
    /// The preview group box in the record header.
    pub fn group(&self) -> Handle<GroupBox> {
        match self {
            Self::Npc(preview) => preview.group,
            Self::Item(preview) => preview.group,
            Self::Spell(preview) => preview.group,
        }
    }

    /// Width of the preview group for this table.
    pub fn group_width(&self) -> i32 {
        match self {
            Self::Npc(_) => NPC_PREVIEW_GROUP_WIDTH,
            Self::Item(_) => ITEM_PREVIEW_GROUP_WIDTH,
            Self::Spell(_) => SPELL_PREVIEW_GROUP_WIDTH,
        }
    }

    /// Width of the preview host scroll box (group plus its left/right margin).
    pub fn host_width(&self) -> i32 {
        self.group_width() + 2 * GROUP_X
    }

    /// Collects preview controls that lie outside their group's inner rect
    /// (inset by `margin`). Hidden controls (for example the equipment
    /// preview of a non-equipment item) are skipped.
    pub fn layout_violations(&self, ui: &Ui<Msg>, margin: i32, violations: &mut Vec<String>) {
        let Some(group) = ui.widget_rect(self.group()) else {
            return;
        };
        match self {
            Self::Npc(preview) => {
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "npc viewport",
                    preview.viewport,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "npc direction label",
                    preview.direction_label,
                    violations,
                );
                for (index, button) in preview.direction_buttons.iter().enumerate() {
                    check_preview_control(
                        ui,
                        group,
                        margin,
                        &format!("npc direction button {index}"),
                        *button,
                        violations,
                    );
                }
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "npc action label",
                    preview.action_label,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "npc action combo",
                    preview.action_combo,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "npc animate button",
                    preview.animate_button,
                    violations,
                );
            }
            Self::Item(preview) => {
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "item inventory label",
                    preview.inventory_label,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "item inventory viewport",
                    preview.icon_viewport,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "item ground label",
                    preview.ground_label,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "item ground viewport",
                    preview.ground_viewport,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "item equipment label",
                    preview.character_label,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "item equipment viewport",
                    preview.character_viewport,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "item direction label",
                    preview.direction_label,
                    violations,
                );
                for (index, button) in preview.direction_buttons.iter().enumerate() {
                    check_preview_control(
                        ui,
                        group,
                        margin,
                        &format!("item direction button {index}"),
                        *button,
                        violations,
                    );
                }
            }
            Self::Spell(preview) => {
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "spell viewport",
                    preview.viewport,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "spell play button",
                    preview.play_button,
                    violations,
                );
                check_preview_control(
                    ui,
                    group,
                    margin,
                    "spell loop button",
                    preview.loop_button,
                    violations,
                );
            }
        }
    }

    /// Reports preview labels whose text is wider than the label rectangle.
    pub fn readability_violations(&self, ui: &Ui<Msg>, violations: &mut Vec<String>) {
        let check = |name: &str, label: Handle<Label>, violations: &mut Vec<String>| {
            if let Some(rect) = ui.widget_rect(label) {
                let needed = ui.text_size(ui[label].caption(), false).width;
                if rect.width < needed {
                    violations.push(format!(
                        "preview {name} label is {} px, needs {needed}: {:?}",
                        rect.width, rect
                    ));
                }
            }
        };
        match self {
            Self::Npc(preview) => {
                check("npc direction", preview.direction_label, violations);
                check("npc action", preview.action_label, violations);
            }
            Self::Item(preview) => {
                check("item inventory", preview.inventory_label, violations);
                check("item ground", preview.ground_label, violations);
                check("item equipment", preview.character_label, violations);
                check("item direction", preview.direction_label, violations);
            }
            Self::Spell(_) => {}
        }
    }
}

fn check_preview_control<W: bevel::Widget<Msg>>(
    ui: &Ui<Msg>,
    group: bevel::Rect,
    margin: i32,
    name: &str,
    handle: Handle<W>,
    violations: &mut Vec<String>,
) {
    let Some(rect) = ui.widget_rect(handle) else {
        return;
    };
    let inner = bevel::Rect::new(
        group.x + margin,
        group.y + margin,
        group.width - 2 * margin,
        group.height - 2 * margin,
    );
    if rect.x < inner.x
        || rect.y < inner.y
        || rect.right() > inner.right()
        || rect.bottom() > inner.bottom()
    {
        violations.push(format!(
            "preview {name}: {rect:?} outside group inner {inner:?}"
        ));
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
