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
    Anchors, Button, ComboBox, ComboStyle, GroupBox, Handle, Label, Panel, ScrollBox, Ui, Viewport,
};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{FieldType, PreviewPane, Role};
use eostudio_core::{gfx_ids, gfx_lib};
use eostudio_render::effects::{
    EffectAnchor, EffectLayer, effect_preview_start_frame, effect_sprites, ground_item_sprites,
    inventory_icon,
};
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{
    Appearance, BitmapRef, BitmapSource, Blend, Camera, CharacterAction, Clock, Direction,
    DollGraphic, EquipSlot, Equipment, Gender, IRect, NpcAction, Scene, Sprite, character_sprites,
    doll_from_item, effect_timing, npc_frame_for, npc_preview_sprites,
};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::record::GROUP_X;
use crate::iso_stage;
use crate::msg::{Msg, PreviewMsg, PreviewPart};
use crate::outfit::{self, OutfitSettings, OutfitSlot};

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
pub const ITEM_PREVIEW_GROUP_WIDTH: i32 = 422;
/// Width of the compact NPC preview group.
pub const NPC_PREVIEW_GROUP_WIDTH: i32 = 330;
/// Width of the compact spell preview group.
pub const SPELL_PREVIEW_GROUP_WIDTH: i32 = 270;
const ITEM_PREVIEW_GROUP_HEIGHT: i32 = 128;
/// First content row below the group box caption band (the caption sits in
/// the top `line_height` pixels of the group box, so labels and viewports
/// start at 20 px to stay clear of it).
const PREVIEW_CONTENT_Y: i32 = 20;
const ITEM_PREVIEW_LABEL_Y: i32 = PREVIEW_CONTENT_Y;
const ITEM_PREVIEW_VIEW_Y: i32 = ITEM_PREVIEW_LABEL_Y + 14;
const ITEM_PREVIEW_INVENTORY_X: i32 = 10;
const ITEM_PREVIEW_GAP: i32 = 8;
const NPC_PREVIEW_GROUP_HEIGHT: i32 = 134;
const NPC_PREVIEW_VIEW: (i32, i32) = (110, 110);
const NPC_PREVIEW_VIEW_X: i32 = 10;
const NPC_PREVIEW_VIEW_Y: i32 = PREVIEW_CONTENT_Y;
const NPC_PREVIEW_LABEL_X: i32 = 126;
const NPC_PREVIEW_CONTROLS_X: i32 = 230;
const SPELL_PREVIEW_GROUP_HEIGHT: i32 = 134;
const SPELL_VIEW_TOP: i32 = PREVIEW_CONTENT_Y;
const SPELL_VIEW_SIZE: (i32, i32) = (180, 110);
/// Compact preview viewports crop native 1:1 pixel-art scenes around the
/// anchored actor/ground tile instead of scaling sprites down.
const PREVIEW_VIEW_HEIGHT_LIMIT: i32 = 90;
const ITEM_GROUND_DISPLAY: (i32, i32) = (100, 90);
const ITEM_CHARACTER_DISPLAY: (i32, i32) = (104, 90);
const ITEM_INVENTORY_DISPLAY_WIDTH: i32 = 78;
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
    equipment: Equipment,
    appearance: Appearance,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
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
    pub gender: Gender,
    /// Paperdoll appearance rendered on the equipment preview: gender,
    /// skin row, hair style and hair colour (`docs/rendering/actors.md` §2.1,
    /// `K/Sys_players.cpp:542-549`).
    pub appearance: Appearance,
    /// Selected pose (Stand, Walk, Attack, Chair Sit or Floor Sit).
    pub action: CharacterAction,
    pub previews: Vec<PreviewPane>,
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
    /// Appearance and pose controls below the preview group in the header.
    pub controls_panel: Handle<Panel>,
    pub gender_label: Handle<Label>,
    pub gender_combo: Handle<ComboBox<Msg>>,
    pub skin_label: Handle<Label>,
    pub skin_combo: Handle<ComboBox<Msg>>,
    pub hair_label: Handle<Label>,
    pub hair_combo: Handle<ComboBox<Msg>>,
    pub hair_colour_label: Handle<Label>,
    pub hair_colour_combo: Handle<ComboBox<Msg>>,
    /// The five equipment slot pickers (armour, hat, boots, weapon,
    /// shield/back), in `OutfitSlot::ALL` order.
    pub outfit_buttons: [Handle<Button<Msg>>; 5],
    pub outfit_clear: Handle<Button<Msg>>,
    pub pose_label: Handle<Label>,
    pub pose_buttons: [Handle<Button<Msg>>; 5],
    pub state: RefCell<ItemPreviewState>,
    ground_tile: Option<BitmapRef>,
    source: AppBitmapSource,
}

impl ItemPreview {
    /// The picker button for one outfit slot.
    pub fn outfit_button(&self, slot: OutfitSlot) -> Handle<Button<Msg>> {
        self.outfit_buttons[slot.index()]
    }
}

#[derive(Debug, Clone)]
pub struct SpellPreview {
    pub group: Handle<GroupBox>,
    pub viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub play_button: Handle<Button<Msg>>,
    pub loop_button: Handle<Button<Msg>>,
    pub state: RefCell<SpellPreviewState>,
    ground_tile: Option<BitmapRef>,
    source: AppBitmapSource,
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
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

fn preview_camera(offset_x: i32, offset_y: i32) -> Camera {
    Camera::with_zoom_percent(offset_x, offset_y, 100)
}

fn compact_inventory_display_viewport(size: u8) -> (i32, i32) {
    let (width, height) = compact_inventory_viewport(size);
    (
        width.min(ITEM_INVENTORY_DISPLAY_WIDTH),
        height.min(PREVIEW_VIEW_HEIGHT_LIMIT),
    )
}

fn display_ground_viewport() -> (i32, i32) {
    ITEM_GROUND_DISPLAY
}

fn display_character_viewport() -> (i32, i32) {
    ITEM_CHARACTER_DISPLAY
}

fn inventory_camera() -> Camera {
    preview_camera(0, 0)
}

fn ground_camera() -> Camera {
    let (display_w, _) = display_ground_viewport();
    preview_camera(((ITEM_GROUND_VIEWPORT.0 - display_w) / 2).max(0), 0)
}

fn character_camera() -> Camera {
    let (display_w, _) = display_character_viewport();
    preview_camera(((ITEM_CHARACTER_VIEWPORT.0 - display_w) / 2).max(0), 0)
}

fn npc_camera() -> Camera {
    preview_camera((NPC_PREVIEW_WIDTH as i32 - NPC_PREVIEW_VIEW.0) / 2, 10)
}

fn spell_camera() -> Camera {
    preview_camera((SPELL_PREVIEW_WIDTH as i32 - SPELL_VIEW_SIZE.0) / 2, 15)
}

/// View-space bounds of the given sprites (without background stage art).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SpriteBounds {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl SpriteBounds {
    pub(crate) fn width(self) -> f64 {
        self.max_x - self.min_x
    }

    pub(crate) fn height(self) -> f64 {
        self.max_y - self.min_y
    }
}

/// Bounds of the drawn pixels of `sprites` in scene view space.
pub(crate) fn sprite_bounds(sprites: &[Sprite], source: &AppBitmapSource) -> Option<SpriteBounds> {
    let mut bounds: Option<SpriteBounds> = None;
    for sprite in sprites {
        let (bitmap_w, bitmap_h) = match sprite.src_rect {
            Some(rect) if rect.width > 0 && rect.height > 0 => {
                (rect.width as f64, rect.height as f64)
            }
            Some(_) => continue,
            None => match source.size(sprite.src) {
                Some((w, h)) => (f64::from(w), f64::from(h)),
                None => continue,
            },
        };
        if bitmap_w <= 0.0 || bitmap_h <= 0.0 {
            continue;
        }
        let left = f64::from(sprite.dst.0);
        let top = f64::from(sprite.dst.1);
        let right = left + bitmap_w;
        let bottom = top + bitmap_h;
        bounds = Some(match bounds {
            None => SpriteBounds {
                min_x: left,
                min_y: top,
                max_x: right,
                max_y: bottom,
            },
            Some(current) => SpriteBounds {
                min_x: current.min_x.min(left),
                min_y: current.min_y.min(top),
                max_x: current.max_x.max(right),
                max_y: current.max_y.max(bottom),
            },
        });
    }
    bounds
}

/// Whether `bounds` lie inside a `view_w` × `view_h` viewport under `camera`.
pub(crate) fn bounds_fit_view(
    bounds: SpriteBounds,
    camera: Camera,
    view_w: i32,
    view_h: i32,
) -> bool {
    let scale = f64::from(camera.zoom_percent()) / 100.0;
    let left = (bounds.min_x - camera.x) * scale;
    let top = (bounds.min_y - camera.y) * scale;
    let right = (bounds.max_x - camera.x) * scale;
    let bottom = (bounds.max_y - camera.y) * scale;
    const EPS: f64 = 0.01;
    left >= -EPS
        && top >= -EPS
        && right <= f64::from(view_w) + EPS
        && bottom <= f64::from(view_h) + EPS
}

/// Keeps `default_camera` when the subject already fits; otherwise pans/zooms
/// out with nearest-neighbour integer percentages so the whole graphic fits.
pub(crate) fn fit_camera_to_sprites(
    sprites: &[Sprite],
    source: &AppBitmapSource,
    viewport: (i32, i32),
    default_camera: Camera,
) -> Camera {
    let Some(bounds) = sprite_bounds(sprites, source) else {
        return default_camera;
    };
    let (view_w, view_h) = (viewport.0.max(1), viewport.1.max(1));
    if bounds_fit_view(bounds, default_camera, view_w, view_h) {
        return default_camera;
    }
    let center_x = (bounds.min_x + bounds.max_x) / 2.0;
    let center_y = (bounds.min_y + bounds.max_y) / 2.0;
    // If it fits at 1:1, just centre it in the viewport.
    if bounds.width() <= f64::from(view_w) && bounds.height() <= f64::from(view_h) {
        let camera = Camera::at(
            center_x - f64::from(view_w) / 2.0,
            center_y - f64::from(view_h) / 2.0,
            100,
        );
        if bounds_fit_view(bounds, camera, view_w, view_h) {
            return camera;
        }
    }
    // Leave a one-pixel margin on each side when scaling down so nearest
    // sampling never clips an edge pixel.
    let available_w = (f64::from(view_w) - 2.0).max(1.0);
    let available_h = (f64::from(view_h) - 2.0).max(1.0);
    let zoom = ((available_w / bounds.width().max(1.0))
        .min(available_h / bounds.height().max(1.0))
        .min(1.0)
        * 100.0)
        .floor()
        .clamp(1.0, 100.0) as u16;
    let scale = f64::from(zoom) / 100.0;
    let camera = Camera::at(
        center_x - f64::from(view_w) / (2.0 * scale),
        center_y - f64::from(view_h) / (2.0 * scale),
        zoom,
    );
    if bounds_fit_view(bounds, camera, view_w, view_h) {
        return camera;
    }
    camera
}

/// A built preview scene with the camera that fits its subject graphic.
/// `view` and `subject` are read by the preview-fit regression test.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(crate) struct PreviewFrame {
    pub scene: Scene,
    pub camera: Camera,
    pub view: (i32, i32),
    /// Bounds of the foreground graphic the preview is fitted around.
    pub subject: Option<SpriteBounds>,
}

/// Builds an NPC preview frame and its fit camera.
pub(crate) fn npc_preview_frame_scene(
    graphic: i64,
    direction: Direction,
    action: NpcAction,
    frame: u8,
    source: &AppBitmapSource,
    ground: Option<BitmapRef>,
) -> PreviewFrame {
    let stage = iso_stage::iso_stage(
        source,
        ground,
        NPC_PREVIEW_WIDTH as i32,
        NPC_PREVIEW_HEIGHT as i32,
    );
    let sprites = npc_preview_sprites(
        graphic,
        direction,
        action,
        frame,
        stage.anchor,
        None,
        source,
    );
    let subject = sprite_bounds(&sprites, source);
    let view = NPC_PREVIEW_VIEW;
    let camera = fit_camera_to_sprites(&sprites, source, view, npc_camera());
    PreviewFrame {
        scene: iso_stage::with_sprites(stage, sprites),
        camera,
        view,
        subject,
    }
}

/// Builds the compact item inventory preview frame and its fit camera.
pub(crate) fn item_inventory_preview_frame(
    graphic: i64,
    size: u8,
    source: &AppBitmapSource,
) -> PreviewFrame {
    let view = compact_inventory_display_viewport(size);
    let subject_sprites: Vec<Sprite> = inventory_icon_sprite(graphic, source).into_iter().collect();
    let subject = sprite_bounds(&subject_sprites, source);
    let camera = fit_camera_to_sprites(&subject_sprites, source, view, inventory_camera());
    PreviewFrame {
        scene: inventory_scene(graphic, size, source),
        camera,
        view,
        subject,
    }
}

/// Builds the item ground-graphic preview frame and its fit camera.
pub(crate) fn item_ground_preview_frame(
    graphic: i64,
    source: &AppBitmapSource,
    ground: Option<BitmapRef>,
) -> PreviewFrame {
    let stage = iso_stage::iso_stage(
        source,
        ground,
        ITEM_GROUND_VIEWPORT.0,
        ITEM_GROUND_VIEWPORT.1,
    );
    let sprites = ground_item_sprites(source, graphic, 1, false, stage.anchor);
    let subject = sprite_bounds(&sprites, source);
    let view = display_ground_viewport();
    let camera = fit_camera_to_sprites(&sprites, source, view, ground_camera());
    PreviewFrame {
        scene: iso_stage::with_sprites(stage, sprites),
        camera,
        view,
        subject,
    }
}

/// Builds the item equipment preview frame and its fit camera for the chosen
/// paperdoll appearance, direction and pose. The gender selects the client's
/// gendered equipment library pair (`gfx011`/`gfx012` … `gfx019`/`gfx020`;
/// `eo-verity client/game-0.3.29k/Sys_players.cpp:470-510,542-549`); skin
/// rows are the gfx008 body sheets (12 in 0.3.29K, 7 in 0.0.28;
/// `client/game-0.3.29k/Gfx_global_sprites.cpp:115-274`,
/// `docs/rendering/actors.md` §2.1-2.2); hair is
/// `40*hair_style + 4*hair_color + 61` with style 0 bald and 101..=10000
/// valid (`client/game-0.3.29k/Sys_players.cpp:544-566`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn item_character_preview_frame_with(
    doll: DollGraphic,
    appearance: Appearance,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
    source: &AppBitmapSource,
    ground: Option<BitmapRef>,
) -> PreviewFrame {
    item_character_preview_frame_equipment(
        appearance,
        equipment_with(doll),
        direction,
        action,
        frame,
        source,
        ground,
    )
}

/// Builds the full-outfit equipment preview frame from the resolved equipment
/// layers. The layer order and per-graphic hair/hat/back rules live in the
/// renderer (`eostudio_render::actors::character`, client
/// `../eo-verity/client/game-0.3.29k/Sys_players.cpp:542-588`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn item_character_preview_frame_equipment(
    appearance: Appearance,
    equipment: Equipment,
    direction: Direction,
    action: CharacterAction,
    frame: u8,
    source: &AppBitmapSource,
    ground: Option<BitmapRef>,
) -> PreviewFrame {
    let stage = iso_stage::iso_stage(
        source,
        ground,
        ITEM_CHARACTER_VIEWPORT.0,
        ITEM_CHARACTER_VIEWPORT.1,
    );
    let sprites = character_sprites(
        appearance,
        equipment,
        direction,
        action,
        frame,
        crate::gfx_preview::character_stage_anchor(stage.anchor),
        source,
    );
    let subject = sprite_bounds(&sprites, source);
    let view = display_character_viewport();
    let camera = fit_camera_to_sprites(&sprites, source, view, character_camera());
    PreviewFrame {
        scene: iso_stage::with_sprites(stage, sprites),
        camera,
        view,
        subject,
    }
}

/// Builds the default standing item equipment preview frame (used by the
/// preview-coverage tests and legacy callers).
#[allow(dead_code)]
pub(crate) fn item_character_preview_frame(
    doll: DollGraphic,
    gender: Gender,
    direction: Direction,
    source: &AppBitmapSource,
    ground: Option<BitmapRef>,
) -> PreviewFrame {
    item_character_preview_frame_with(
        doll,
        Appearance::new(gender),
        direction,
        CharacterAction::Stand,
        0,
        source,
        ground,
    )
}

/// Builds the spell effect preview frame and its fit camera.
pub(crate) fn spell_preview_frame_scene(
    graphic: i64,
    frame: u32,
    source: &AppBitmapSource,
    ground: Option<BitmapRef>,
) -> PreviewFrame {
    let stage = iso_stage::iso_stage(
        source,
        ground,
        SPELL_PREVIEW_WIDTH as i32,
        SPELL_PREVIEW_HEIGHT as i32,
    );
    let tile_anchor = stage.anchor;
    let mut sprites = effect_sprites(
        graphic,
        frame,
        EffectAnchor::Actor(tile_anchor),
        EffectLayer::Behind,
        source,
    );
    sprites.extend(character_sprites(
        Appearance::new(Gender::Female),
        Equipment::none(),
        Direction::Down,
        CharacterAction::Stand,
        0,
        crate::gfx_preview::character_stage_anchor(tile_anchor),
        source,
    ));
    for layer in [EffectLayer::Blend, EffectLayer::Front] {
        sprites.extend(effect_sprites(
            graphic,
            frame,
            EffectAnchor::Actor(tile_anchor),
            layer,
            source,
        ));
    }
    let subject = sprite_bounds(&sprites, source);
    let view = SPELL_VIEW_SIZE;
    let camera = fit_camera_to_sprites(&sprites, source, view, spell_camera());
    PreviewFrame {
        scene: iso_stage::with_sprites(stage, sprites),
        camera,
        view,
        subject,
    }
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

const ITEM_POSE_LABELS: [&str; 5] = ["Stand", "Walk", "Attack", "Chair Sit", "Floor Sit"];
const ITEM_POSE_ACTIONS: [CharacterAction; 5] = [
    CharacterAction::Stand,
    CharacterAction::Walk,
    CharacterAction::Attack,
    CharacterAction::SitChair,
    CharacterAction::SitFloor,
];
const ITEM_APPEARANCE_HEIGHT: i32 = 96;
const ITEM_OUTFIT_ROW_ONE_Y: i32 = 25;
const ITEM_OUTFIT_ROW_TWO_Y: i32 = 50;
const ITEM_POSE_ROW_Y: i32 = 75;
/// Left edge, top, width and height of the five outfit picker buttons.
const ITEM_OUTFIT_BUTTONS: [(i32, i32, i32, i32); 5] = [
    (0, ITEM_OUTFIT_ROW_ONE_Y, 134, 21),
    (140, ITEM_OUTFIT_ROW_ONE_Y, 134, 21),
    (280, ITEM_OUTFIT_ROW_ONE_Y, 134, 21),
    (0, ITEM_OUTFIT_ROW_TWO_Y, 120, 21),
    (126, ITEM_OUTFIT_ROW_TWO_Y, 190, 21),
];
const ITEM_OUTFIT_CLEAR_BOUNDS: (i32, i32, i32, i32) = (322, ITEM_OUTFIT_ROW_TWO_Y, 92, 21);

fn item_pose_frame(action: CharacterAction) -> u8 {
    match action {
        CharacterAction::Ranged => 1,
        _ => 0,
    }
}

fn pose_index(action: CharacterAction) -> usize {
    ITEM_POSE_ACTIONS
        .iter()
        .position(|candidate| *candidate == action)
        .unwrap_or(0)
}

/// Hair style sheets present in the project's hair libraries (`gfx009`
/// male, `gfx010` female), or a small default when neither has entries.
fn hair_styles(project: &Project) -> Vec<u32> {
    let mut styles = Vec::new();
    for file in ["gfx009", "gfx010"] {
        let ids = project.gfx_ids(file);
        for entry in gfx_lib::group_entries(file, &ids) {
            if entry.id > 0 && !styles.contains(&entry.id) {
                styles.push(entry.id);
            }
        }
    }
    styles.sort_unstable();
    if styles.is_empty() {
        styles.extend(1..=20);
    }
    styles
}

fn sync_direction_buttons(
    ui: &mut Ui<Msg>,
    buttons: &[Handle<Button<Msg>>; 4],
    direction: Direction,
) {
    for (index, button) in buttons.iter().enumerate() {
        let checked = Direction::ALL.get(index).copied() == Some(direction);
        if ui[*button].is_checked() != checked {
            ui[*button].set_checked(checked);
        }
    }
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
            let group = add_preview_group(
                ui,
                scroll,
                y,
                NPC_PREVIEW_GROUP_WIDTH,
                NPC_PREVIEW_GROUP_HEIGHT,
                "Preview",
            );
            let viewport = add_viewport(
                ui,
                group,
                NPC_PREVIEW_VIEW_X,
                NPC_PREVIEW_VIEW_Y,
                NPC_PREVIEW_VIEW.0,
                NPC_PREVIEW_VIEW.1,
                doc_key,
                Some(PreviewPart::Npc),
                source,
                true,
            );
            let direction_label = ui.add(
                group,
                Label::new("Direction:").bounds(NPC_PREVIEW_LABEL_X, PREVIEW_CONTENT_Y, 72, 14),
            );
            let mut buttons_vec = Vec::with_capacity(4);
            for (index, direction) in Direction::ALL.iter().enumerate() {
                let caption = match direction {
                    Direction::Down => "Down",
                    Direction::Left => "Left",
                    Direction::Up => "Up",
                    Direction::Right => "Right",
                };
                let col = index as i32 % 2;
                let row = index as i32 / 2;
                buttons_vec.push(
                    ui.add(
                        group,
                        Button::new(caption)
                            .toggle(true)
                            .checked(*direction == Direction::Down)
                            .bounds(NPC_PREVIEW_LABEL_X + col * 50, 34 + row * 23, 46, 21)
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
            let action_label = ui.add(
                group,
                Label::new("Action:").bounds(NPC_PREVIEW_CONTROLS_X, PREVIEW_CONTENT_Y, 60, 14),
            );
            let action_combo = ui.add(
                group,
                ComboBox::new()
                    .accessible_name("Action")
                    .style(ComboStyle::DropDownList)
                    .items(["Stand", "Walk", "Attack"])
                    .selected(0)
                    .bounds(NPC_PREVIEW_CONTROLS_X, 34, 88, 21)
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
                    .bounds(NPC_PREVIEW_CONTROLS_X, 60, 72, 21)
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
            let ground_tile = iso_stage::ground_tile(project, source);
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
            (Some(record_preview), y + NPC_PREVIEW_GROUP_HEIGHT + 4)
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
            let previews = project.item_previews(record);
            let (inventory_w, inventory_h) = compact_inventory_display_viewport(size);
            let (ground_w, ground_h) = display_ground_viewport();
            let (character_w, character_h) = display_character_viewport();
            let (inventory_x, ground_x, character_x, direction_x) =
                item_preview_positions(size, &previews);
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
                Label::new("Ground").bounds(ground_x, ITEM_PREVIEW_LABEL_Y, ground_w, 14),
            );
            let ground_viewport = add_viewport(
                ui,
                group,
                ground_x,
                ITEM_PREVIEW_VIEW_Y,
                ground_w,
                ground_h,
                doc_key,
                None,
                source,
                false,
            );
            let character_label = ui.add(
                group,
                Label::new("Equipment").bounds(character_x, ITEM_PREVIEW_LABEL_Y, character_w, 14),
            );
            let character_viewport = add_viewport(
                ui,
                group,
                character_x,
                ITEM_PREVIEW_VIEW_Y,
                character_w,
                character_h,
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
                let col = index as i32 % 2;
                let row = index as i32 / 2;
                let button = ui.add(
                    group,
                    Button::new(caption)
                        .toggle(true)
                        .checked(*direction == Direction::Down)
                        .bounds(
                            direction_x + col * 50,
                            ITEM_PREVIEW_VIEW_Y + row * 23,
                            46,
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
            let equipment = item_doll(project, record);
            let ground_tile = iso_stage::ground_tile(project, source);

            // Appearance and pose controls below the preview: the client's
            // two genders, its available skin rows, hair style (0 = no hair)
            // and one of the 10 colours per style, then the stand, walk,
            // attack and chair/floor sit character poses
            // (`eo-verity client/game-0.3.29k/Sys_players.cpp:542-588`,
            // `docs/rendering/actors.md` §2.1-2.3).
            let controls_y = y + ITEM_PREVIEW_GROUP_HEIGHT + 2;
            let controls_panel = ui.add(
                scroll,
                Panel::new()
                    .bevel_outer(bevel::Bevel::None)
                    .anchors(Anchors::LEFT | Anchors::TOP)
                    .bounds(
                        GROUP_X,
                        controls_y,
                        ITEM_PREVIEW_GROUP_WIDTH,
                        ITEM_APPEARANCE_HEIGHT,
                    ),
            );
            let label = |ui: &mut Ui<Msg>, text: &str, x: i32, width: i32| {
                ui.add(
                    controls_panel,
                    Label::new(text)
                        .show_accel_char(false)
                        .bounds(x, 3, width, 14),
                )
            };
            let gender_label = label(ui, "Gender:", 0, 44);
            let gender_combo = ui.add(
                controls_panel,
                ComboBox::new()
                    .accessible_name("Preview gender")
                    .style(ComboStyle::DropDownList)
                    .items(["Female", "Male"])
                    .selected(0)
                    .bounds(44, 0, 58, 21)
                    .on_change({
                        let doc = doc_key.clone();
                        move |row| {
                            Msg::Preview(PreviewMsg::ItemGender {
                                doc: doc.clone(),
                                male: row == Some(1),
                            })
                        }
                    }),
            );
            let skin_label = label(ui, "Skin:", 106, 28);
            let skin_count = crate::gfx_preview::body_skins(source).max(1);
            let skin_items: Vec<String> = (1..=skin_count).map(|n| format!("Skin {n}")).collect();
            let skin_combo = ui.add(
                controls_panel,
                ComboBox::new()
                    .accessible_name("Preview skin")
                    .style(ComboStyle::DropDownList)
                    .items(skin_items)
                    .selected(0)
                    .bounds(134, 0, 64, 21)
                    .on_change({
                        let doc = doc_key.clone();
                        move |row| {
                            Msg::Preview(PreviewMsg::ItemSkin {
                                doc: doc.clone(),
                                skin: row.unwrap_or(0) as i64,
                            })
                        }
                    }),
            );
            let hair_label = label(ui, "Hair:", 202, 28);
            let styles = hair_styles(project);
            let mut hair_items = vec!["No Hair".to_owned()];
            hair_items.extend(styles.iter().map(|style| format!("Style {style}")));
            let hair_combo = ui.add(
                controls_panel,
                ComboBox::new()
                    .accessible_name("Preview hair style")
                    .style(ComboStyle::DropDownList)
                    .items(hair_items)
                    .selected(0)
                    .bounds(230, 0, 72, 21)
                    .on_change({
                        let doc = doc_key.clone();
                        let styles = styles.clone();
                        move |row| {
                            let style = row
                                .and_then(|row| row.checked_sub(1))
                                .and_then(|index| styles.get(index))
                                .copied()
                                .unwrap_or(0);
                            Msg::Preview(PreviewMsg::ItemHair {
                                doc: doc.clone(),
                                style: i64::from(style),
                            })
                        }
                    }),
            );
            let hair_colour_label = label(ui, "Colour:", 306, 44);
            let colour_items: Vec<String> = (1..=10).map(|n| n.to_string()).collect();
            let hair_colour_combo = ui.add(
                controls_panel,
                ComboBox::new()
                    .accessible_name("Preview hair colour")
                    .style(ComboStyle::DropDownList)
                    .items(colour_items)
                    .selected(0)
                    .bounds(350, 0, 56, 21)
                    .on_change({
                        let doc = doc_key.clone();
                        move |row| {
                            Msg::Preview(PreviewMsg::ItemHairColour {
                                doc: doc.clone(),
                                colour: row.unwrap_or(0) as i64,
                            })
                        }
                    }),
            );
            let mut outfit_vec = Vec::with_capacity(5);
            for slot in OutfitSlot::ALL {
                let (x, y, width, height) = ITEM_OUTFIT_BUTTONS[slot.index()];
                let caption = format!("{}: (none)", slot.label());
                outfit_vec.push(
                    ui.add(
                        controls_panel,
                        Button::new(caption)
                            .accessible_name(format!("Preview {}", slot.label()))
                            .bounds(x, y, width, height)
                            .on_click(Msg::Preview(PreviewMsg::ItemOutfitPick {
                                doc: doc_key.clone(),
                                slot,
                            })),
                    ),
                );
            }
            let outfit_buttons: [Handle<Button<Msg>>; 5] = outfit_vec
                .try_into()
                .unwrap_or_else(|_| unreachable!("five outfit buttons"));
            let (clear_x, clear_y, clear_w, clear_h) = ITEM_OUTFIT_CLEAR_BOUNDS;
            let outfit_clear = ui.add(
                controls_panel,
                Button::new("Clear")
                    .accessible_name("Clear outfit")
                    .bounds(clear_x, clear_y, clear_w, clear_h)
                    .on_click(Msg::Preview(PreviewMsg::ItemOutfitClear {
                        doc: doc_key.clone(),
                    })),
            );
            let pose_label = label(ui, "Pose:", 0, 34);
            ui[pose_label].set_bounds(0, ITEM_POSE_ROW_Y + 3, 34, 14);
            let mut pose_vec = Vec::with_capacity(5);
            for (index, (caption, action)) in ITEM_POSE_LABELS
                .iter()
                .zip(ITEM_POSE_ACTIONS.iter())
                .enumerate()
            {
                let action = *action;
                pose_vec.push(
                    ui.add(
                        controls_panel,
                        Button::new(*caption)
                            .toggle(true)
                            .checked(action == CharacterAction::Stand)
                            .bounds(38 + index as i32 * 76, ITEM_POSE_ROW_Y, 72, 21)
                            .on_click(Msg::Preview(PreviewMsg::ItemAction {
                                doc: doc_key.clone(),
                                action,
                            })),
                    ),
                );
            }
            let pose_buttons: [Handle<Button<Msg>>; 5] = pose_vec
                .try_into()
                .unwrap_or_else(|_| unreachable!("five pose buttons"));
            let project_outfit = source.project_outfit();
            let initial = item_preview_appearance(source, project, Some(record), &project_outfit);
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
                controls_panel,
                gender_label,
                gender_combo,
                skin_label,
                skin_combo,
                hair_label,
                hair_combo,
                hair_colour_label,
                hair_colour_combo,
                outfit_buttons,
                outfit_clear,
                pose_label,
                pose_buttons,
                state: RefCell::new(ItemPreviewState {
                    direction: Direction::Down,
                    graphic,
                    size,
                    equipment,
                    gender: initial.gender,
                    appearance: initial,
                    action: CharacterAction::Stand,
                    previews,
                    last_inventory: None,
                    last_ground: None,
                    last_character: None,
                }),
                ground_tile,
                source: source.clone(),
            };
            let record_preview = RecordPreview::Item(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            (
                Some(record_preview),
                // Leave four pixels for the scroll box border so the controls
                // fit without scroll bars.
                y + ITEM_PREVIEW_GROUP_HEIGHT + 2 + ITEM_APPEARANCE_HEIGHT + 4,
            )
        }
        "spells" => {
            let group = add_preview_group(
                ui,
                scroll,
                y,
                SPELL_PREVIEW_GROUP_WIDTH,
                SPELL_PREVIEW_GROUP_HEIGHT,
                "Effect Preview",
            );
            let viewport = add_viewport(
                ui,
                group,
                10,
                SPELL_VIEW_TOP,
                SPELL_VIEW_SIZE.0,
                SPELL_VIEW_SIZE.1,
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
                    .bounds(198, SPELL_VIEW_TOP, 60, 21)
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
                    .bounds(198, SPELL_VIEW_TOP + 26, 60, 21)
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
            let ground_tile = iso_stage::ground_tile(project, source);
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
                ground_tile,
                source: source.clone(),
            };
            let record_preview = RecordPreview::Spell(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            (Some(record_preview), y + SPELL_PREVIEW_GROUP_HEIGHT + 4)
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
    let rendered = npc_preview_frame_scene(
        state.graphic,
        state.direction,
        state.action,
        frame,
        &preview.source,
        preview.ground_tile,
    );
    ui[preview.viewport]
        .renderer_mut()
        .set_scene(rendered.scene, rendered.camera);
    if ui[preview.viewport].is_animating() != state.animate {
        ui[preview.viewport].set_animating(state.animate);
    }
    sync_direction_buttons(ui, &preview.direction_buttons, state.direction);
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
/// an item of `size`, with a fixed gap between neighbours. Hidden panes take
/// no space so the visible panes reflow left.
fn item_preview_positions(size: u8, previews: &[PreviewPane]) -> (i32, i32, i32, i32) {
    let (inventory_w, _) = compact_inventory_display_viewport(size);
    let (ground_w, _) = display_ground_viewport();
    let (character_w, _) = display_character_viewport();
    let mut x = ITEM_PREVIEW_INVENTORY_X;
    let inventory_x = x;
    if previews.contains(&PreviewPane::Inventory) {
        x += inventory_w + ITEM_PREVIEW_GAP;
    }
    let ground_x = x;
    if previews.contains(&PreviewPane::Ground) {
        x += ground_w + ITEM_PREVIEW_GAP;
    }
    let character_x = x;
    if previews.contains(&PreviewPane::Equipment) {
        x += character_w + ITEM_PREVIEW_GAP;
    }
    let direction_x = x;
    (inventory_x, ground_x, character_x, direction_x)
}

/// The doll graphic for an item record: the paperdoll library pair from the
/// item type's `paperdoll` attribute plus the worn graphic field from
/// `doll_field`.
pub(crate) fn item_doll(project: &Project, record: &Record) -> Option<DollGraphic> {
    let kind = project.item_paperdoll(record)?;
    let slot = EquipSlot::from_sheet_kind(kind)?;
    let schema = project.schema("items")?;
    doll_from_item(record, schema, slot)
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
    if let Some(sprite) = inventory_icon_sprite(graphic, source) {
        scene.sprites.push(sprite);
    }
    scene
}

/// The item inventory icon sprite, if its bitmap exists.
fn inventory_icon_sprite(graphic: i64, source: &AppBitmapSource) -> Option<Sprite> {
    let (src, src_rect) = inventory_icon(graphic)?;
    source.size(src)?;
    // Whole bitmap, top-left of the first cell, no centering or scaling
    // (`Gfx_interface.cpp:2481-2483`).
    Some(Sprite {
        src,
        src_rect,
        dst: INVENTORY_GRID_ORIGIN,
        flip_x: false,
        blend: Blend::Keyed,
    })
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

fn item_preview_appearance(
    source: &AppBitmapSource,
    project: &Project,
    record: Option<&Record>,
    outfit: &OutfitSettings,
) -> Appearance {
    let fallback = record
        .and_then(|record| project.item_gender(record))
        .map(|male| if male { Gender::Male } else { Gender::Female })
        .unwrap_or(Gender::Female);
    let appearance = outfit.appearance(fallback);
    let skins = i64::from(crate::gfx_preview::body_skins(source).max(1));
    Appearance {
        gender: appearance.gender,
        skin: appearance.skin.clamp(0, skins.saturating_sub(1)),
        hair_style: appearance.hair_style.max(0),
        hair_color: appearance.hair_color.clamp(0, 9),
    }
}

fn fit_button_caption(ui: &Ui<Msg>, text: &str, width: i32) -> String {
    let max_width = (width - 12).max(1);
    if ui.text_size(text, false).width <= max_width {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push('\u{2026}');
        if ui.text_size(&candidate, false).width > max_width {
            break;
        }
        out.push(ch);
    }
    out.push('\u{2026}');
    out
}

fn update_item_outfit_buttons(
    ui: &mut Ui<Msg>,
    preview: &ItemPreview,
    project: &Project,
    outfit: &OutfitSettings,
    own_slot: Option<OutfitSlot>,
) {
    for slot in OutfitSlot::ALL {
        let index = slot.index();
        let (_, _, width, _) = ITEM_OUTFIT_BUTTONS[index];
        let button = preview.outfit_buttons[index];
        let own = own_slot == Some(slot);
        let text = if own {
            format!("{}: this piece", slot.label())
        } else if let Some(key) = outfit.key(slot) {
            match outfit::item_display_name(project, slot, key) {
                Some(name) => format!("{}: {name}", slot.label()),
                None => format!("{}: missing item", slot.label()),
            }
        } else {
            format!("{}: (none)", slot.label())
        };
        let caption = fit_button_caption(ui, &text, width);
        if ui[button].caption() != caption {
            ui[button].set_caption(caption);
        }
        let enabled = !own;
        if ui[button].is_enabled() != enabled {
            ui[button].set_enabled(enabled);
        }
    }
    let clear_enabled = outfit != &OutfitSettings::default();
    if ui[preview.outfit_clear].is_enabled() != clear_enabled {
        ui[preview.outfit_clear].set_enabled(clear_enabled);
    }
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
    let outfit = preview.source.project_outfit();
    let appearance = item_preview_appearance(&preview.source, project, record, &outfit);
    let own_equipment = record.and_then(|record| item_doll(project, record));
    let equipment = outfit.equipment(project, own_equipment);
    let own_slot = own_equipment
        .and_then(|doll| doll.slot)
        .and_then(OutfitSlot::from_equip_slot);
    let previews = record
        .map(|record| project.item_previews(record))
        .unwrap_or_else(|| vec![PreviewPane::Inventory, PreviewPane::Ground]);
    let mut state = preview.state.borrow_mut();
    let layout_changed = state.previews != previews
        || state
            .last_inventory
            .as_ref()
            .is_none_or(|key| key.graphic != graphic || key.size != size);
    state.graphic = graphic;
    state.size = size;
    state.equipment = own_equipment;
    state.gender = appearance.gender;
    state.appearance = appearance;
    state.previews = previews.clone();
    let inventory_key = InventorySceneKey { graphic, size };
    let (width, height) = compact_inventory_display_viewport(size);
    let (ground_w, ground_h) = display_ground_viewport();
    let (character_w, character_h) = display_character_viewport();
    let (inventory_x, ground_x, character_x, direction_x) = item_preview_positions(size, &previews);
    if layout_changed {
        ui[preview.icon_viewport].set_bounds(inventory_x, ITEM_PREVIEW_VIEW_Y, width, height);
        ui[preview.inventory_label].set_bounds(inventory_x, ITEM_PREVIEW_LABEL_Y, width, 14);
        ui[preview.ground_label].set_bounds(ground_x, ITEM_PREVIEW_LABEL_Y, ground_w, 14);
        ui[preview.ground_viewport].set_bounds(ground_x, ITEM_PREVIEW_VIEW_Y, ground_w, ground_h);
        ui[preview.character_label].set_bounds(character_x, ITEM_PREVIEW_LABEL_Y, character_w, 14);
        ui[preview.character_viewport].set_bounds(
            character_x,
            ITEM_PREVIEW_VIEW_Y,
            character_w,
            character_h,
        );
        ui[preview.direction_label].set_bounds(direction_x, ITEM_PREVIEW_LABEL_Y, 56, 14);
        for (index, button) in preview.direction_buttons.iter().enumerate() {
            let col = index as i32 % 2;
            let row = index as i32 / 2;
            ui[*button].set_bounds(
                direction_x + col * 50,
                ITEM_PREVIEW_VIEW_Y + row * 23,
                46,
                21,
            );
        }
    }
    let show_inventory = previews.contains(&PreviewPane::Inventory);
    let show_ground = previews.contains(&PreviewPane::Ground);
    let show_character = previews.contains(&PreviewPane::Equipment) && own_equipment.is_some();
    if ui[preview.inventory_label].is_visible() != show_inventory {
        ui[preview.inventory_label].set_visible(show_inventory);
        ui[preview.icon_viewport].set_visible(show_inventory);
    }
    if ui[preview.ground_label].is_visible() != show_ground {
        ui[preview.ground_label].set_visible(show_ground);
        ui[preview.ground_viewport].set_visible(show_ground);
    }
    if ui[preview.character_viewport].is_visible() != show_character {
        ui[preview.character_viewport].set_visible(show_character);
        ui[preview.character_label].set_visible(show_character);
        ui[preview.direction_label].set_visible(show_character);
        for button in preview.direction_buttons {
            ui[button].set_visible(show_character);
        }
        ui[preview.controls_panel].set_visible(show_character);
    }
    if show_character {
        update_item_outfit_buttons(ui, preview, project, &outfit, own_slot);
        sync_direction_buttons(ui, &preview.direction_buttons, state.direction);
        let gender_row = if state.gender == Gender::Male { 1 } else { 0 };
        if ui[preview.gender_combo].selection() != Some(gender_row) {
            ui[preview.gender_combo].select(Some(gender_row));
        }
        let skin_row = usize::try_from(state.appearance.skin.max(0)).unwrap_or(0);
        let skin_row = skin_row.min(ui[preview.skin_combo].len().saturating_sub(1));
        if ui[preview.skin_combo].selection() != Some(skin_row) {
            ui[preview.skin_combo].select(Some(skin_row));
        }
        let styles = hair_styles(project);
        let hair_row = if state.appearance.hair_style <= 0 {
            0
        } else {
            styles
                .iter()
                .position(|style| i64::from(*style) == state.appearance.hair_style)
                .map_or(0, |index| index + 1)
        };
        if ui[preview.hair_combo].selection() != Some(hair_row) {
            ui[preview.hair_combo].select(Some(hair_row));
        }
        let colour_row = usize::try_from(state.appearance.hair_color.clamp(0, 9)).unwrap_or(0);
        if ui[preview.hair_colour_combo].selection() != Some(colour_row) {
            ui[preview.hair_colour_combo].select(Some(colour_row));
        }
        let pose = pose_index(state.action);
        for (index, button) in preview.pose_buttons.iter().enumerate() {
            let checked = index == pose;
            if ui[*button].is_checked() != checked {
                ui[*button].set_checked(checked);
            }
        }
    }
    if state.last_inventory.as_ref() != Some(&inventory_key) {
        let rendered = item_inventory_preview_frame(graphic, size, &preview.source);
        ui[preview.icon_viewport]
            .renderer_mut()
            .set_scene(rendered.scene, rendered.camera);
        state.last_inventory = Some(inventory_key);
    }
    let ground_key = IconSceneKey {
        graphic,
        tile: preview.ground_tile,
    };
    if state.last_ground.as_ref() != Some(&ground_key) {
        let rendered = item_ground_preview_frame(graphic, &preview.source, preview.ground_tile);
        ui[preview.ground_viewport]
            .renderer_mut()
            .set_scene(rendered.scene, rendered.camera);
        state.last_ground = Some(ground_key);
    }
    let appearance = state.appearance;
    let action = state.action;
    let frame = item_pose_frame(action);
    let char_key = ItemSceneKey {
        graphic,
        size,
        equipment,
        appearance,
        direction: state.direction,
        action,
        frame,
    };
    if state.last_character.as_ref() != Some(&char_key) {
        let (scene, camera) = if own_equipment.is_some() {
            let rendered = item_character_preview_frame_equipment(
                appearance,
                equipment,
                state.direction,
                action,
                frame,
                &preview.source,
                preview.ground_tile,
            );
            (rendered.scene, rendered.camera)
        } else {
            (Scene::new(), character_camera())
        };
        ui[preview.character_viewport]
            .renderer_mut()
            .set_scene(scene, camera);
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
    let start = u64::from(effect_preview_start_frame(graphic));
    let frame_passes = passes.saturating_add(start);
    if looping {
        ((frame_passes % frames) as u32, false)
    } else if passes >= total {
        (((start + total - 1) % frames) as u32, true)
    } else {
        ((frame_passes % frames) as u32, false)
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
        // Spell effects on a target follow the client's actor-effect draw:
        // the base layer is drawn behind the standing character, then the
        // half-blended and solid layers on top
        // (`eo-verity/client/game-0.3.29k/TMainForm.cpp:1760-1849,1956-1982`;
        // `docs/rendering/effects.md` §3.4-3.6).
        let rendered =
            spell_preview_frame_scene(state.graphic, frame, &preview.source, preview.ground_tile);
        ui[preview.viewport]
            .renderer_mut()
            .set_scene(rendered.scene, rendered.camera);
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
                if let Some(panel) = ui.widget_rect(preview.controls_panel)
                    && ui[preview.controls_panel].is_visible()
                {
                    let controls: [(&str, Handle<Label>); 5] = [
                        ("item gender label", preview.gender_label),
                        ("item skin label", preview.skin_label),
                        ("item hair label", preview.hair_label),
                        ("item hair colour label", preview.hair_colour_label),
                        ("item pose label", preview.pose_label),
                    ];
                    for (name, handle) in controls {
                        check_inside_rect(ui, panel, 0, name, handle, violations);
                    }
                    let combos: [(&str, Handle<ComboBox<Msg>>); 4] = [
                        ("item gender combo", preview.gender_combo),
                        ("item skin combo", preview.skin_combo),
                        ("item hair combo", preview.hair_combo),
                        ("item hair colour combo", preview.hair_colour_combo),
                    ];
                    for (name, handle) in combos {
                        check_inside_rect(ui, panel, 0, name, handle, violations);
                    }
                    for (index, button) in preview.outfit_buttons.iter().enumerate() {
                        check_inside_rect(
                            ui,
                            panel,
                            0,
                            &format!("item outfit button {index}"),
                            *button,
                            violations,
                        );
                    }
                    check_inside_rect(
                        ui,
                        panel,
                        0,
                        "item outfit clear button",
                        preview.outfit_clear,
                        violations,
                    );
                    for (index, button) in preview.pose_buttons.iter().enumerate() {
                        check_inside_rect(
                            ui,
                            panel,
                            0,
                            &format!("item pose button {index}"),
                            *button,
                            violations,
                        );
                    }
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
                check("item gender", preview.gender_label, violations);
                check("item skin", preview.skin_label, violations);
                check("item hair", preview.hair_label, violations);
                check("item hair colour", preview.hair_colour_label, violations);
                check("item pose", preview.pose_label, violations);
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
    // The group box paints its caption inside the top band of the frame, so
    // every preview control starts below the measured caption line.
    let caption_bottom = group.y + ui.text_size("0", false).height + 2;
    if rect.x < inner.x
        || rect.y < inner.y
        || rect.right() > inner.right()
        || rect.bottom() > inner.bottom()
    {
        violations.push(format!(
            "preview {name}: {rect:?} outside group inner {inner:?}"
        ));
    }
    if rect.y < caption_bottom {
        violations.push(format!(
            "preview {name}: {rect:?} overlaps the group caption band (ends at {caption_bottom})"
        ));
    }
}

fn check_inside_rect<W: bevel::Widget<Msg>>(
    ui: &Ui<Msg>,
    outer: bevel::Rect,
    margin: i32,
    name: &str,
    handle: Handle<W>,
    violations: &mut Vec<String>,
) {
    let Some(rect) = ui.widget_rect(handle) else {
        return;
    };
    let inner = bevel::Rect::new(
        outer.x + margin,
        outer.y + margin,
        outer.width - 2 * margin,
        outer.height - 2 * margin,
    );
    if rect.x < inner.x
        || rect.y < inner.y
        || rect.right() > inner.right()
        || rect.bottom() > inner.bottom()
    {
        violations.push(format!(
            "preview {name}: {rect:?} outside panel inner {inner:?}"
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
        PreviewMsg::ItemGender { male, .. } => {
            if let RecordPreview::Item(item) = preview {
                let mut outfit = item.source.project_outfit();
                outfit.male = Some(*male);
                item.source.set_project_outfit(outfit);
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::ItemSkin { skin, .. } => {
            if let RecordPreview::Item(item) = preview {
                let count = i64::from(crate::gfx_preview::body_skins(&item.source).max(1));
                let mut outfit = item.source.project_outfit();
                outfit.skin = (*skin).clamp(0, count - 1);
                item.source.set_project_outfit(outfit);
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::ItemHair { style, .. } => {
            if let RecordPreview::Item(item) = preview {
                let mut outfit = item.source.project_outfit();
                outfit.hair_style = (*style).max(0);
                item.source.set_project_outfit(outfit);
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::ItemHairColour { colour, .. } => {
            if let RecordPreview::Item(item) = preview {
                let mut outfit = item.source.project_outfit();
                outfit.hair_color = (*colour).clamp(0, 9);
                item.source.set_project_outfit(outfit);
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::ItemAction { action, .. } => {
            if let RecordPreview::Item(item) = preview {
                item.state.borrow_mut().action = *action;
                refresh_preview(ui, table, key, preview, project);
            }
        }
        PreviewMsg::ItemOutfitPick { .. } => {}
        PreviewMsg::ItemOutfitClear { .. } => {
            if let RecordPreview::Item(item) = preview {
                item.source.set_project_outfit(OutfitSettings::default());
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
        PreviewMsg::CurveAllocation { .. } | PreviewMsg::CurveHover { .. } => {}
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
