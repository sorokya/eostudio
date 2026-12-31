//! Live record-editor previews (M4 A9).
//!
//! NPC records get an animated `ActorPreview` scene with direction, action and
//! animation controls; item records get their inventory icon and ground
//! graphic plus a default-appearance character wearing the item when it is
//! equipment; spell records get an animated `effect_preview_scene` with play
//! and loop controls. Every preview is a small bevel `Viewport` fed by a
//! `SceneViewport` over the app's shared `AppBitmapSource`.

use std::cell::{Cell, RefCell};

use bevel::{
    Anchors, Button, ComboBox, ComboStyle, GroupBox, Handle, Label, MouseKind, Panel, ScrollBox,
    Ui, Viewport,
};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{FieldType, PreviewPane, Role};
use eostudio_core::{gfx_ids, gfx_lib};
use eostudio_render::effects::{
    EffectAnchor, EffectLayer, effect_sprites, ground_item_sprites, inventory_icon,
    swing_effect_sprites,
};
use eostudio_render::gpu::SceneViewport;
use eostudio_render::{
    Appearance, BitmapRef, BitmapSource, Blend, Camera, CharacterAction, Clock, Direction,
    DollGraphic, EquipSlot, Equipment, Gender, IRect, NpcAction, Scene, Sprite, character_sprites,
    doll_from_item, npc_preview_sprites,
};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::record::GROUP_X;
use crate::iso_stage;
use crate::msg::{Msg, PreviewMsg, PreviewPart, PreviewViewport};
use crate::outfit::OutfitSettings;
use crate::preview_view::PreviewView;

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
    view_revision: u64,
    tables_generation: u64,
    graphic: i64,
    direction: Direction,
    action: NpcAction,
    frame: u8,
    animate: bool,
    tile: Option<BitmapRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ItemSceneKey {
    view_revision: u64,
    tables_generation: u64,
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
    view_revision: u64,
    tables_generation: u64,
    graphic: i64,
    tile: Option<BitmapRef>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InventorySceneKey {
    view_revision: u64,
    tables_generation: u64,
    graphic: i64,
    size: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SpellSceneKey {
    view_revision: u64,
    tables_generation: u64,
    graphic: i64,
    frame: u32,
}

/// The shared Client Drawing panel shown under a record preview.
#[derive(Debug, Clone)]
pub struct RecordClientDrawing {
    pub panel: crate::client_drawing::ClientDrawingPanel,
    pub top: Cell<i32>,
    pub height: Cell<i32>,
}

impl RecordClientDrawing {
    fn build(ui: &mut Ui<Msg>, scroll: Handle<ScrollBox>, doc_key: &DocKey, table: &str) -> Self {
        let (max_rows, with_grid) = match table {
            "npcs" => (7, false),
            "spells" => (6, false),
            _ => (3, false),
        };
        Self {
            panel: crate::client_drawing::build_panel(
                ui, scroll, doc_key, max_rows, with_grid, false, true,
            ),
            top: Cell::new(0),
            height: Cell::new(0),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn refresh(
        &self,
        ui: &mut Ui<Msg>,
        table: &str,
        key: &Key,
        project: &Project,
        source: &AppBitmapSource,
        base_top: i32,
        group_width: i32,
    ) {
        let target = crate::client_drawing::target_for_record(project, table, key);
        let height = crate::client_drawing::refresh_panel(
            ui,
            &self.panel,
            project,
            source,
            target.as_ref(),
            GROUP_X,
            base_top,
            group_width,
        );
        self.top.set(base_top);
        self.height.set(height);
    }

    fn place(&self, ui: &mut Ui<Msg>, base_top: i32, group_width: i32) {
        self.top.set(base_top);
        let height = self.height.get();
        if height > 0 {
            ui[self.panel.group].set_bounds(GROUP_X, base_top, group_width, height);
        }
    }

    fn extra(&self) -> i32 {
        let height = self.height.get();
        if height > 0 { height + 4 } else { 0 }
    }
}

/// Mutable state of an NPC preview.
#[derive(Debug, Clone)]
pub struct NpcPreviewState {
    pub direction: Direction,
    pub action: NpcAction,
    pub animate: bool,
    pub clock: Clock,
    pub graphic: i64,
    last_key: Option<NpcSceneKey>,
    view: PreviewView,
    view_revision: u64,
}

/// Mutable state of an item preview.
#[derive(Debug, Clone)]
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
    inventory_view: PreviewView,
    ground_view: PreviewView,
    character_view: PreviewView,
    view_revision: u64,
}

/// Mutable state of a spell preview.
#[derive(Debug, Clone)]
pub struct SpellPreviewState {
    pub playing: bool,
    pub looping: bool,
    pub clock: Clock,
    pub graphic: i64,
    last_key: Option<SpellSceneKey>,
    view: PreviewView,
    view_revision: u64,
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
    pub client_drawing: RecordClientDrawing,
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
    /// Pose controls and the Outfit... button below the preview group.
    pub controls_panel: Handle<Panel>,
    pub pose_label: Handle<Label>,
    pub pose_buttons: [Handle<Button<Msg>>; 5],
    /// Plain button opening the Preview Outfit dialog beside the preview.
    pub outfit_button: Handle<Button<Msg>>,
    pub state: RefCell<ItemPreviewState>,
    pub client_drawing: RecordClientDrawing,
    /// Width of the preview host the item preview was last laid out for.
    layout_host_width: Cell<i32>,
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
    pub client_drawing: RecordClientDrawing,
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
    let anchor = crate::gfx_preview::character_stage_anchor(stage.anchor);
    let mut sprites = character_sprites(
        appearance, equipment, direction, action, frame, anchor, source,
    );
    // `K/TMainForm.cpp:1850-1879`: the swing effect appears on attack frames 2+.
    if action == CharacterAction::Attack
        && frame >= 2
        && let Some(weapon) = equipment.weapon
    {
        sprites.extend(swing_effect_sprites(
            source,
            weapon.value,
            direction,
            anchor,
        ));
    }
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
#[cfg(test)]
pub(crate) fn spell_preview_frame_scene(
    graphic: i64,
    frame: u32,
    source: &AppBitmapSource,
    ground: Option<BitmapRef>,
) -> PreviewFrame {
    spell_preview_frame_scene_with_clock(graphic, frame, source, ground, None)
}

pub(crate) fn spell_preview_frame_scene_with_clock(
    graphic: i64,
    frame: u32,
    source: &AppBitmapSource,
    ground: Option<BitmapRef>,
    clock: Option<Clock>,
) -> PreviewFrame {
    let stage = iso_stage::iso_stage(
        source,
        ground,
        SPELL_PREVIEW_WIDTH as i32,
        SPELL_PREVIEW_HEIGHT as i32,
    );
    let tile_anchor = stage.anchor;
    let mut sprites = Vec::new();
    for layer in EffectLayer::ALL {
        let layer_sprites = match clock {
            Some(clock) => eostudio_render::effects::effect_sprites_with_clock(
                graphic,
                frame,
                EffectAnchor::Actor(tile_anchor),
                layer,
                source,
                clock,
            ),
            None => effect_sprites(
                graphic,
                frame,
                EffectAnchor::Actor(tile_anchor),
                layer,
                source,
            ),
        };
        if layer == EffectLayer::Behind {
            sprites.extend(layer_sprites);
            sprites.extend(character_sprites(
                Appearance::new(Gender::Female),
                Equipment::none(),
                Direction::Down,
                CharacterAction::Stand,
                0,
                crate::gfx_preview::character_stage_anchor(tile_anchor),
                source,
            ));
        } else {
            sprites.extend(layer_sprites);
        }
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
    view_part: PreviewViewport,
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
    let mouse_doc = doc.clone();
    builder = builder.on_mouse(move |event| match event.kind {
        MouseKind::Wheel(_)
        | MouseKind::HorizontalWheel(_)
        | MouseKind::WheelPixels { .. }
        | MouseKind::Zoom { .. } => Some(Msg::Preview(PreviewMsg::PreviewMouse {
            doc: mouse_doc.clone(),
            part: view_part,
            event,
        })),
        _ => None,
    });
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
const ITEM_APPEARANCE_HEIGHT: i32 = 25;
const ITEM_POSE_ROW_Y: i32 = 2;
const ITEM_POSE_BUTTON_STEP: i32 = 59;
const ITEM_POSE_BUTTON_WIDTH: i32 = 58;
const ITEM_OUTFIT_BUTTON_BOUNDS: (i32, i32, i32, i32) = (342, ITEM_POSE_ROW_Y, 78, 21);

fn item_pose_frame(action: CharacterAction) -> u8 {
    match action {
        CharacterAction::Ranged => 1,
        CharacterAction::Attack => 2,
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
pub(crate) fn hair_styles(project: &Project) -> Vec<u32> {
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
                PreviewViewport::Npc,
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
                    .with_accessible_name("Action")
                    .style(ComboStyle::DropDownList)
                    .items(["Stand", "Walk", "Attack"])
                    .with_selected(0)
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
            let client_drawing = RecordClientDrawing::build(ui, scroll, doc_key, table);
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
                    view: PreviewView::new(),
                    view_revision: 0,
                }),
                client_drawing,
                ground_tile,
                source: source.clone(),
            };
            let record_preview = RecordPreview::Npc(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            let height = record_preview.current_host_height();
            (Some(record_preview), y + height)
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
                PreviewViewport::Inventory,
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
                PreviewViewport::Ground,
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
                PreviewViewport::Character,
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

            // Pose controls and one plain Outfit... button: the preview
            // area keeps its old height; the button opens the Preview Outfit
            // dialog beside the preview.
            let controls_y = ITEM_PREVIEW_GROUP_HEIGHT + 2;
            let controls_panel = ui.add(
                group,
                Panel::new()
                    .bevel_outer(bevel::Bevel::None)
                    .anchors(Anchors::LEFT | Anchors::TOP)
                    .bounds(
                        0,
                        controls_y,
                        ITEM_PREVIEW_GROUP_WIDTH,
                        ITEM_APPEARANCE_HEIGHT,
                    ),
            );
            let pose_label = ui.add(
                controls_panel,
                Label::new("Pose:")
                    .show_accel_char(false)
                    .bounds(0, ITEM_POSE_ROW_Y + 3, 34, 14),
            );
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
                            .bounds(
                                38 + index as i32 * ITEM_POSE_BUTTON_STEP,
                                ITEM_POSE_ROW_Y,
                                ITEM_POSE_BUTTON_WIDTH,
                                21,
                            )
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
            let (outfit_x, outfit_y, outfit_w, outfit_h) = ITEM_OUTFIT_BUTTON_BOUNDS;
            let outfit_button = ui.add(
                controls_panel,
                Button::new("Outfit...")
                    .bounds(outfit_x, outfit_y, outfit_w, outfit_h)
                    .on_click(Msg::Preview(PreviewMsg::ItemOutfitOpen {
                        doc: doc_key.clone(),
                    })),
            );
            let project_outfit = source.project_outfit();
            let initial = item_preview_appearance(source, project, Some(record), &project_outfit);
            let client_drawing = RecordClientDrawing::build(ui, scroll, doc_key, table);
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
                pose_label,
                pose_buttons,
                outfit_button,
                client_drawing,
                layout_host_width: Cell::new(ITEM_PREVIEW_GROUP_WIDTH + 2 * GROUP_X),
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
                    inventory_view: PreviewView::new(),
                    ground_view: PreviewView::new(),
                    character_view: PreviewView::new(),
                    view_revision: 0,
                }),
                ground_tile,
                source: source.clone(),
            };
            let record_preview = RecordPreview::Item(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            let height = record_preview.current_host_height();
            (Some(record_preview), y + height)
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
                PreviewViewport::Spell,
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
            let client_drawing = RecordClientDrawing::build(ui, scroll, doc_key, table);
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
                    view: PreviewView::new(),
                    view_revision: 0,
                }),
                client_drawing,
                ground_tile,
                source: source.clone(),
            };
            let record_preview = RecordPreview::Spell(preview);
            refresh_preview(ui, table, key, &record_preview, project);
            let height = record_preview.current_host_height();
            (Some(record_preview), y + height)
        }
        _ => (None, y),
    }
}

fn npc_preview_frame(
    clock: Clock,
    tables: &eostudio_core::client_tables::ClientTables,
    graphic: i64,
    action: NpcAction,
    animate: bool,
) -> u8 {
    if !animate {
        return 0;
    }
    match action {
        NpcAction::Stand => {
            eostudio_render::npc_frame_for_with(clock, tables, graphic, NpcAction::Stand, 0)
                .unwrap_or(0)
        }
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
    let tables = preview.source.client_tables();
    let frame = npc_preview_frame(
        state.clock,
        &tables,
        state.graphic,
        state.action,
        state.animate,
    );
    let scene_key = NpcSceneKey {
        view_revision: state.view_revision,
        tables_generation: preview.source.client_tables_generation(),
        graphic: state.graphic,
        direction: state.direction,
        action: state.action,
        frame,
        animate: state.animate,
        tile: preview.ground_tile,
    };
    if state.last_key.as_ref() != Some(&scene_key) {
        let rendered = npc_preview_frame_scene(
            state.graphic,
            state.direction,
            state.action,
            frame,
            &preview.source,
            preview.ground_tile,
        );
        let camera = state.view.apply(rendered.camera);
        ui[preview.viewport]
            .renderer_mut()
            .set_scene(rendered.scene, camera);
        if ui[preview.viewport].is_animating() != state.animate {
            ui[preview.viewport].set_animating(state.animate);
        }
        sync_direction_buttons(ui, &preview.direction_buttons, state.direction);
        state.last_key = Some(scene_key);
    }
    drop(state);
    preview.client_drawing.refresh(
        ui,
        table,
        key,
        project,
        &preview.source,
        NPC_PREVIEW_GROUP_HEIGHT + 4,
        NPC_PREVIEW_GROUP_WIDTH,
    );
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

const ITEM_PREVIEW_ROW_GAP: i32 = 6;

/// Lays out an item preview inside `host_width`: one row with pictures and
/// Direction when it fits (wide editors), otherwise the pictures flow and wrap
/// with Direction below them and the Pose controls wrapping below the group.
/// Returns the content height the preview host needs.
fn layout_item_preview(ui: &mut Ui<Msg>, preview: &ItemPreview, host_width: i32) -> i32 {
    let (size, previews, has_equipment) = {
        let state = preview.state.borrow();
        (
            state.size,
            state.previews.clone(),
            state.equipment.is_some(),
        )
    };
    let show_inventory = previews.contains(&PreviewPane::Inventory);
    let show_ground = previews.contains(&PreviewPane::Ground);
    let show_character = previews.contains(&PreviewPane::Equipment) && has_equipment;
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

    let group_width = (host_width - 2 * GROUP_X).max(120);
    let left = 10;
    let right = (group_width - 10).max(left + 1);
    let mut x = left;
    let mut y = ITEM_PREVIEW_LABEL_Y;
    let mut row_h = 0;
    let mut place = |width: i32, height: i32| -> (i32, i32) {
        if x > left && x + width > right {
            y += row_h + ITEM_PREVIEW_ROW_GAP;
            x = left;
            row_h = 0;
        }
        let at = (x, y);
        x += width + ITEM_PREVIEW_GAP;
        row_h = row_h.max(height);
        at
    };
    let (inventory_w, inventory_h) = compact_inventory_display_viewport(size);
    let (ground_w, ground_h) = display_ground_viewport();
    let (character_w, character_h) = display_character_viewport();
    if show_inventory {
        let (px, py) = place(inventory_w, 14 + inventory_h);
        ui[preview.inventory_label].set_bounds(px, py, inventory_w, 14);
        ui[preview.icon_viewport].set_bounds(px, py + 14, inventory_w, inventory_h);
    }
    if show_ground {
        let (px, py) = place(ground_w, 14 + ground_h);
        ui[preview.ground_label].set_bounds(px, py, ground_w, 14);
        ui[preview.ground_viewport].set_bounds(px, py + 14, ground_w, ground_h);
    }
    if show_character {
        let (px, py) = place(character_w, 14 + character_h);
        ui[preview.character_label].set_bounds(px, py, character_w, 14);
        ui[preview.character_viewport].set_bounds(px, py + 14, character_w, character_h);
        // Direction sits after the pictures when the row has room, else below.
        if x > left && x + 96 <= right {
            let dx = x;
            let dy = y;
            ui[preview.direction_label].set_bounds(dx, dy, 56, 14);
            for (index, button) in preview.direction_buttons.iter().enumerate() {
                let col = index as i32 % 2;
                let row = index as i32 / 2;
                ui[*button].set_bounds(dx + col * 50, dy + 14 + row * 23, 46, 21);
            }
            row_h = row_h.max(58);
        } else {
            if row_h > 0 {
                y += row_h + ITEM_PREVIEW_ROW_GAP;
            }
            if right - left >= 256 {
                ui[preview.direction_label].set_bounds(left, y + 3, 56, 14);
                for (index, button) in preview.direction_buttons.iter().enumerate() {
                    ui[*button].set_bounds(left + 60 + index as i32 * 50, y, 46, 21);
                }
                row_h = 21;
            } else {
                ui[preview.direction_label].set_bounds(left, y, 56, 14);
                for (index, button) in preview.direction_buttons.iter().enumerate() {
                    let col = index as i32 % 2;
                    let row = index as i32 / 2;
                    ui[*button].set_bounds(left + col * 50, y + 14 + row * 23, 46, 21);
                }
                row_h = 58;
            }
        }
    }
    let content_bottom = if show_inventory || show_ground || show_character {
        y + row_h
    } else {
        ITEM_PREVIEW_LABEL_Y
    };
    let mut controls_bottom = content_bottom;
    if show_character {
        let controls_y = content_bottom + ITEM_PREVIEW_ROW_GAP;
        let panel_width = (group_width - 8).max(1);
        let mut cy = ITEM_POSE_ROW_Y;
        let mut prow = 0;
        ui[preview.pose_label].set_bounds(0, cy + 3, 34, 14);
        let mut cx = 38;
        for button in &preview.pose_buttons {
            if cx > 0 && cx + ITEM_POSE_BUTTON_WIDTH > panel_width {
                cy += prow + 4;
                cx = 0;
                prow = 0;
            }
            ui[*button].set_bounds(cx, cy, ITEM_POSE_BUTTON_WIDTH, 21);
            cx += ITEM_POSE_BUTTON_STEP;
            prow = prow.max(21);
        }
        let (outfit_w, outfit_h) = (78, 21);
        if cx > 0 && cx + outfit_w > panel_width {
            cy += prow + 4;
            cx = 0;
            prow = 0;
        }
        ui[preview.outfit_button].set_bounds(cx, cy, outfit_w, outfit_h);
        prow = prow.max(outfit_h);
        let panel_height = cy + prow + 2;
        ui[preview.controls_panel].set_bounds(4, controls_y, panel_width, panel_height);
        controls_bottom = controls_y + panel_height - 2;
    }
    let _ = x;
    let group_height = controls_bottom + 8;
    ui[preview.group].set_bounds(GROUP_X, 0, group_width, group_height);
    // The scroll box keeps a 2 px border around the group on every side.
    group_height + 4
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

pub(crate) fn item_preview_appearance(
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
    let previews = record
        .map(|record| project.item_previews(record))
        .unwrap_or_else(|| vec![PreviewPane::Inventory, PreviewPane::Ground]);
    {
        let mut state = preview.state.borrow_mut();
        state.graphic = graphic;
        state.size = size;
        state.equipment = own_equipment;
        state.gender = appearance.gender;
        state.appearance = appearance;
        state.previews = previews;
    }
    let host_width = preview.layout_host_width.get();
    let base_height = layout_item_preview(ui, preview, host_width);
    preview.client_drawing.refresh(
        ui,
        table,
        key,
        project,
        &preview.source,
        base_height,
        (host_width - 2 * GROUP_X).max(120),
    );
    let show_character = preview
        .state
        .borrow()
        .previews
        .contains(&PreviewPane::Equipment)
        && own_equipment.is_some();
    let mut state = preview.state.borrow_mut();
    let inventory_key = InventorySceneKey {
        view_revision: state.view_revision,
        tables_generation: preview.source.client_tables_generation(),
        graphic,
        size,
    };
    if show_character {
        sync_direction_buttons(ui, &preview.direction_buttons, state.direction);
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
        let camera = state.inventory_view.apply(rendered.camera);
        ui[preview.icon_viewport]
            .renderer_mut()
            .set_scene(rendered.scene, camera);
        state.last_inventory = Some(inventory_key);
    }
    let ground_key = IconSceneKey {
        view_revision: state.view_revision,
        tables_generation: preview.source.client_tables_generation(),
        graphic,
        tile: preview.ground_tile,
    };
    if state.last_ground.as_ref() != Some(&ground_key) {
        let rendered = item_ground_preview_frame(graphic, &preview.source, preview.ground_tile);
        let camera = state.ground_view.apply(rendered.camera);
        ui[preview.ground_viewport]
            .renderer_mut()
            .set_scene(rendered.scene, camera);
        state.last_ground = Some(ground_key);
    }
    let appearance = state.appearance;
    let action = state.action;
    let frame = item_pose_frame(action);
    let char_key = ItemSceneKey {
        view_revision: state.view_revision,
        tables_generation: preview.source.client_tables_generation(),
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
        let camera = state.character_view.apply(camera);
        ui[preview.character_viewport]
            .renderer_mut()
            .set_scene(scene, camera);
        state.last_character = Some(char_key);
    }
}

fn spell_frame_and_finished(
    tables: &eostudio_core::client_tables::ClientTables,
    graphic: i64,
    clock: Clock,
    looping: bool,
) -> (u32, bool) {
    if graphic <= 0 {
        return (0, false);
    }
    let Ok(effect_id) = u8::try_from(graphic - 1) else {
        return (0, false);
    };
    let Some(timing) = eostudio_render::effect_timing_with(tables, effect_id) else {
        return (0, false);
    };
    let frames = u64::from(timing.frames.max(1));
    let total = frames.saturating_mul(u64::from(timing.loops.max(1)));
    let passes = clock.animate_passes();
    let start = u64::from(eostudio_render::effect_preview_start_frame_with(
        tables, graphic,
    ));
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
    let tables = preview.source.client_tables();
    let (frame, finished) =
        spell_frame_and_finished(&tables, state.graphic, state.clock, state.looping);
    let scene_key = SpellSceneKey {
        view_revision: state.view_revision,
        tables_generation: preview.source.client_tables_generation(),
        graphic: state.graphic,
        frame,
    };
    if state.last_key.as_ref() != Some(&scene_key) {
        // Spell effects on a target follow the client's actor-effect draw:
        // the base layer is drawn behind the standing character, then the
        // half-blended and solid layers on top
        // (`eo-verity/client/game-0.3.29k/TMainForm.cpp:1760-1849,1956-1982`;
        // `docs/rendering/effects.md` §3.4-3.6).
        let rendered = spell_preview_frame_scene_with_clock(
            state.graphic,
            frame,
            &preview.source,
            preview.ground_tile,
            Some(state.clock),
        );
        let camera = state.view.apply(rendered.camera);
        ui[preview.viewport]
            .renderer_mut()
            .set_scene(rendered.scene, camera);
        state.last_key = Some(scene_key);
    }
    if finished && state.playing && !state.looping {
        state.playing = false;
        ui[preview.viewport].set_animating(false);
        ui[preview.play_button].set_checked(false);
    } else if ui[preview.viewport].is_animating() != state.playing {
        ui[preview.viewport].set_animating(state.playing);
    }
    drop(state);
    preview.client_drawing.refresh(
        ui,
        table,
        key,
        project,
        &preview.source,
        SPELL_PREVIEW_GROUP_HEIGHT + 4,
        SPELL_PREVIEW_GROUP_WIDTH,
    );
}

impl RecordPreview {
    fn client_drawing(&self) -> &RecordClientDrawing {
        match self {
            Self::Npc(preview) => &preview.client_drawing,
            Self::Item(preview) => &preview.client_drawing,
            Self::Spell(preview) => &preview.client_drawing,
        }
    }

    /// Content height of the ordinary preview without the Client Drawing
    /// section.
    pub fn base_host_height(&self) -> i32 {
        match self {
            Self::Npc(_) => NPC_PREVIEW_GROUP_HEIGHT + 4,
            Self::Item(preview) => preview.client_drawing.top.get(),
            Self::Spell(_) => SPELL_PREVIEW_GROUP_HEIGHT + 4,
        }
    }

    /// Current content height of the preview host, including the Client
    /// Drawing section when it is shown.
    fn current_host_height(&self) -> i32 {
        self.base_host_height() + self.client_drawing().extra()
    }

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

    /// Lays the preview out for a host of `host_width` pixels and returns the
    /// content height the host should give it.
    pub fn layout_at_width(&self, ui: &mut Ui<Msg>, host_width: i32) -> i32 {
        let (base, group_width) = match self {
            Self::Item(preview) => {
                preview.layout_host_width.set(host_width);
                let base = layout_item_preview(ui, preview, host_width);
                (base, (host_width - 2 * GROUP_X).max(120))
            }
            Self::Npc(_) => (NPC_PREVIEW_GROUP_HEIGHT + 4, NPC_PREVIEW_GROUP_WIDTH),
            Self::Spell(_) => (SPELL_PREVIEW_GROUP_HEIGHT + 4, SPELL_PREVIEW_GROUP_WIDTH),
        };
        self.client_drawing().place(ui, base, group_width);
        base + self.client_drawing().extra()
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
                    check_preview_control(
                        ui,
                        group,
                        margin,
                        "item pose controls",
                        preview.controls_panel,
                        violations,
                    );
                    check_inside_rect(
                        ui,
                        panel,
                        0,
                        "item pose label",
                        preview.pose_label,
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
                    check_inside_rect(
                        ui,
                        panel,
                        0,
                        "item outfit button",
                        preview.outfit_button,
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
                ui[npc.action_combo].set_selected(Some(match action {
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
        PreviewMsg::ItemOutfitPick { .. }
        | PreviewMsg::ItemOutfitOpen { .. }
        | PreviewMsg::ItemOutfitDialogClosed { .. }
        | PreviewMsg::ItemOutfitPicked { .. }
        | PreviewMsg::ItemOutfitPickCancelled { .. } => {}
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
        PreviewMsg::PreviewMouse { part, event, .. } => {
            let changed = match preview {
                RecordPreview::Npc(npc) => {
                    if *part != PreviewViewport::Npc {
                        return;
                    }
                    let mut state = npc.state.borrow_mut();
                    let changed =
                        state
                            .view
                            .handle(event.kind, event.modifiers, event.position, 100);
                    if changed {
                        state.view_revision = state.view_revision.wrapping_add(1);
                    }
                    changed
                }
                RecordPreview::Item(item) => {
                    let mut state = item.state.borrow_mut();
                    let view = match part {
                        PreviewViewport::Inventory => &mut state.inventory_view,
                        PreviewViewport::Ground => &mut state.ground_view,
                        PreviewViewport::Character => &mut state.character_view,
                        _ => return,
                    };
                    let changed = view.handle(event.kind, event.modifiers, event.position, 100);
                    if changed {
                        state.view_revision = state.view_revision.wrapping_add(1);
                    }
                    changed
                }
                RecordPreview::Spell(spell) => {
                    if *part != PreviewViewport::Spell {
                        return;
                    }
                    let mut state = spell.state.borrow_mut();
                    let changed =
                        state
                            .view
                            .handle(event.kind, event.modifiers, event.position, 100);
                    if changed {
                        state.view_revision = state.view_revision.wrapping_add(1);
                    }
                    changed
                }
            };
            if changed {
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
